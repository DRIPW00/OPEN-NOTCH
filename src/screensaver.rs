//! Live lock screen via Windows' native screensaver (`.scr`) contract.
//!
//! Because Windows 11 isolates `LogonUI.exe` / `LockApp.exe` on a secure desktop where third-party
//! video renderers cannot run without dangerous SYSTEM-level DLL injection, OpenNotch installs a
//! copy of itself as `%APPDATA%\OpenNotch\OpenNotchSaver.scr` and registers it in
//! `HKCU\Control Panel\Desktop` (no admin rights required) with `ScreenSaverIsSecure = 1`.
//!
//! When idle (or triggered via "Start now" / `SC_SCREENSAVE`), Windows launches
//! `OpenNotchSaver.scr /s`, playing the synced live video (or static wallpaper) full-screen with
//! an optional sleek lock-screen clock overlay. Any mouse move or key press dismisses it directly
//! into the native Windows Hello / PIN sign-in screen.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::core::{implement, w, Interface, Result, BSTR, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::Storage::FileSystem::GetShortPathNameW;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{CreateMutexW, WaitForSingleObject, INFINITE};
use windows::Win32::UI::HiDpi::{
    GetDpiForMonitor, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
    MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_RETURN, VK_SPACE};
use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Matrix3x2;

use crate::settings;
use crate::sysinfo;
use crate::wallpaper;
use crate::wallpaper_live::{fit_transform, list_monitors, path_to_url, virtual_bounds};

const DESKTOP_KEY: PCWSTR = w!("Control Panel\\Desktop");
const POLICY_KEY: PCWSTR = w!("SOFTWARE\\Policies\\Microsoft\\Windows\\Personalization");
const SAVER_NAME: &str = "OpenNotchSaver.scr";
const WM_ME_EVENT: u32 = WM_APP + 1;
const CLOCK_TIMER: usize = 1;
const CURSOR_TIMER: usize = 2;
/// Ignore clicks / keys for a brief moment right after launching.
const GRACE_MS: u64 = 350;
/// Hide the mouse cursor after this many ms of stillness on the live lock screen.
const CURSOR_HIDE_MS: u32 = 2500;

fn saver_path() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("APPDATA")?).join("OpenNotch");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join(SAVER_NAME))
}

fn backup_path() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("APPDATA")?).join("OpenNotch");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir.join("screensaver_backup.ini"))
}

/// Snapshots Windows' current screensaver registry settings once (before OpenNotch modifies them)
/// so they can be restored cleanly when Live lock screen is turned off or OpenNotch quits.
unsafe fn backup_if_needed() {
    let Some(bp) = backup_path() else { return };
    if bp.exists() {
        return;
    }
    let exe = read_reg_sz(w!("SCRNSAVE.EXE")).unwrap_or_default();
    // Don't overwrite a missing backup with our own .scr if a prior run crashed.
    let exe = if exe.to_ascii_lowercase().ends_with(&SAVER_NAME.to_ascii_lowercase()) {
        String::new()
    } else {
        exe
    };
    let active = read_reg_sz(w!("ScreenSaveActive"));
    let timeout = read_reg_sz(w!("ScreenSaveTimeOut"));
    let secure = read_reg_sz(w!("ScreenSaverIsSecure"));
    let mut text = String::new();
    if !exe.is_empty() {
        text.push_str(&format!("exe={exe}\n"));
    }
    if let Some(v) = active {
        text.push_str(&format!("active={v}\n"));
    }
    if let Some(v) = timeout {
        text.push_str(&format!("timeout={v}\n"));
    }
    if let Some(v) = secure {
        text.push_str(&format!("secure={v}\n"));
    }
    let _ = std::fs::write(bp, text);
}

/// Restores Windows' original screensaver settings (exe, active, timeout, secure) from backup.
pub(crate) fn restore_system() {
    unsafe {
        if let Some(bp) = backup_path() {
            if let Ok(text) = std::fs::read_to_string(&bp) {
                let mut exe: Option<String> = None;
                let mut active: Option<String> = None;
                let mut timeout: Option<String> = None;
                let mut secure: Option<String> = None;
                for line in text.lines() {
                    let Some((k, v)) = line.split_once('=') else { continue };
                    match k.trim() {
                        "exe" => exe = Some(v.to_string()),
                        "active" => active = Some(v.to_string()),
                        "timeout" => timeout = Some(v.to_string()),
                        "secure" => secure = Some(v.to_string()),
                        _ => {}
                    }
                }
                match exe.as_deref().filter(|s| !s.is_empty()) {
                    Some(v) => set_reg_sz(w!("SCRNSAVE.EXE"), v),
                    None => {
                        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, DESKTOP_KEY, w!("SCRNSAVE.EXE"));
                    }
                }
                match active.as_deref() {
                    Some(v) => set_reg_sz(w!("ScreenSaveActive"), v),
                    None => {
                        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, DESKTOP_KEY, w!("ScreenSaveActive"));
                    }
                }
                match timeout.as_deref() {
                    Some(v) => set_reg_sz(w!("ScreenSaveTimeOut"), v),
                    None => {
                        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, DESKTOP_KEY, w!("ScreenSaveTimeOut"));
                    }
                }
                match secure.as_deref() {
                    Some(v) => set_reg_sz(w!("ScreenSaverIsSecure"), v),
                    None => {
                        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, DESKTOP_KEY, w!("ScreenSaverIsSecure"));
                    }
                }
                if let Some(secs) = timeout.as_deref().and_then(|s| s.parse::<u32>().ok()) {
                    let _ = SystemParametersInfoW(
                        SPI_SETSCREENSAVETIMEOUT,
                        secs,
                        None,
                        SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
                    );
                }
                let on = if exe.as_deref().is_some_and(|s| !s.is_empty()) && active.as_deref() == Some("1") { 1 } else { 0 };
                let _ = SystemParametersInfoW(
                    SPI_SETSCREENSAVEACTIVE,
                    on,
                    None,
                    SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
                );
                let _ = std::fs::remove_file(bp);
                return;
            }
        }
        // Fallback when no backup exists: only clean up if SCRNSAVE.EXE points to ours.
        if current_registered().is_some_and(|p| p.to_ascii_lowercase().ends_with(&SAVER_NAME.to_ascii_lowercase())) {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, DESKTOP_KEY, w!("SCRNSAVE.EXE"));
            set_reg_sz(w!("ScreenSaveActive"), "0");
            let _ = SystemParametersInfoW(
                SPI_SETSCREENSAVEACTIVE,
                0,
                None,
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            );
        }
    }
}

/// Registers or unregisters `OpenNotchSaver.scr` in HKCU without admin rights.
pub(crate) fn apply_system(prefs: &settings::Wallpaper) -> std::result::Result<(), String> {
    let scr = saver_path().ok_or_else(|| "Could not resolve AppData folder.".to_string())?;
    unsafe {
        if prefs.saver {
            backup_if_needed();
            sync_binary(&scr)?;
            let reg_path = short_or_full(&scr);
            let wait_secs = settings::SAVER_WAITS.get(prefs.saver_wait).map_or(300, |w| w.1);
            set_reg_sz(w!("SCRNSAVE.EXE"), &reg_path);
            set_reg_sz(w!("ScreenSaveActive"), "1");
            set_reg_sz(w!("ScreenSaveTimeOut"), &wait_secs.to_string());
            set_reg_sz(w!("ScreenSaverIsSecure"), if prefs.saver_lock { "1" } else { "0" });
            let _ = SystemParametersInfoW(
                SPI_SETSCREENSAVETIMEOUT,
                wait_secs,
                None,
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            );
            let _ = SystemParametersInfoW(
                SPI_SETSCREENSAVEACTIVE,
                1,
                None,
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            );
        } else {
            restore_system();
        }
    }
    Ok(())
}

/// Launches the live lock screen immediately (without relying on `SC_SCREENSAVE` on a
/// `WS_EX_NOACTIVATE` window, which Windows ignores). If `lock_on_exit` is true, locks the
/// workstation via `LockWorkStation()` *before* closing the full-screen window so the transition
/// to the Windows Hello / PIN sign-in screen is completely seamless with zero desktop flash.
pub(crate) fn trigger_now(lock_on_exit: bool) {
    let exe = saver_path()
        .filter(|p| p.exists())
        .or_else(|| std::env::current_exe().ok());
    let Some(exe) = exe else { return };
    std::thread::spawn(move || {
        // Brief delay so releasing the mouse click / shortcut key doesn't immediately dismiss it.
        std::thread::sleep(Duration::from_millis(120));
        let mut cmd = std::process::Command::new(exe);
        cmd.arg("/s");
        if lock_on_exit {
            cmd.arg("--lock");
        }
        let _ = cmd.spawn();
    });
}

/// True if our live lock screen is enabled in settings (used by Power::Lock in the top bar).
pub(crate) fn enabled_in_prefs() -> bool {
    settings::Prefs::load().wall.saver
}

/// True if Windows is configured (`HKLM\...\Personalization\NoLockScreen = 1`) to skip its
/// decorative lock curtain and go directly to the PIN / password sign-in prompt.
pub(crate) fn skip_curtain_enabled() -> bool {
    let mut val = 0u32;
    let mut size = 4u32;
    let res = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            POLICY_KEY,
            w!("NoLockScreen"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut val).cast()),
            Some(&mut size),
        )
    };
    res.is_ok() && val != 0
}

/// Toggles `HKLM\...\Personalization\NoLockScreen` using a single explicit UAC prompt via `reg.exe`,
/// then notifies `notify_hwnd` with `WM_WALLPAPER` so Settings updates immediately.
pub(crate) fn set_skip_curtain_async(enable: bool, notify_hwnd: HWND) {
    let raw = notify_hwnd.0 as isize;
    std::thread::spawn(move || {
        let args = if enable {
            w!("add \"HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\Personalization\" /v NoLockScreen /t REG_DWORD /d 1 /f")
        } else {
            w!("delete \"HKLM\\SOFTWARE\\Policies\\Microsoft\\Windows\\Personalization\" /v NoLockScreen /f")
        };
        unsafe {
            let mut info = SHELLEXECUTEINFOW {
                cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
                fMask: SEE_MASK_NOCLOSEPROCESS,
                lpVerb: w!("runas"),
                lpFile: w!("reg.exe"),
                lpParameters: args,
                nShow: SW_HIDE.0,
                ..Default::default()
            };
            if ShellExecuteExW(&mut info).is_ok() && !info.hProcess.is_invalid() {
                let _ = WaitForSingleObject(info.hProcess, INFINITE);
                let _ = CloseHandle(info.hProcess);
            }
            let _ = PostMessageW(Some(HWND(raw as *mut _)), wallpaper::WM_WALLPAPER, WPARAM(0), LPARAM(0));
        }
    });
}

fn sync_binary(dst: &Path) -> std::result::Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("Could not locate OpenNotch exe ({e})."))?;
    if exe.eq_ignore_ascii_case(dst) {
        return Ok(());
    }
    let needs_copy = match (std::fs::metadata(&exe), std::fs::metadata(dst)) {
        (Ok(a), Ok(b)) => a.len() != b.len() || a.modified().ok() != b.modified().ok(),
        _ => true,
    };
    if needs_copy {
        if let Err(e) = std::fs::copy(&exe, dst) {
            if !dst.exists() {
                return Err(format!("Could not install screensaver binary ({e})."));
            }
        }
    }
    Ok(())
}

trait PathEqIgnoreCase {
    fn eq_ignore_ascii_case(&self, other: &Path) -> bool;
}

impl PathEqIgnoreCase for Path {
    fn eq_ignore_ascii_case(&self, other: &Path) -> bool {
        self.to_string_lossy().eq_ignore_ascii_case(&other.to_string_lossy())
    }
}

unsafe fn short_or_full(path: &Path) -> String {
    let full = path.to_string_lossy().into_owned();
    let wide = HSTRING::from(&full);
    let mut buf = [0u16; 320];
    let n = GetShortPathNameW(&wide, Some(&mut buf)) as usize;
    if n > 0 && n < buf.len() {
        String::from_utf16_lossy(&buf[..n])
    } else {
        full
    }
}

unsafe fn set_reg_sz(name: PCWSTR, val: &str) {
    let mut wide: Vec<u16> = val.encode_utf16().chain(std::iter::once(0)).collect();
    let _ = RegSetKeyValueW(
        HKEY_CURRENT_USER,
        DESKTOP_KEY,
        name,
        REG_SZ.0,
        Some(wide.as_mut_ptr().cast()),
        (wide.len() * 2) as u32,
    );
}

unsafe fn read_reg_sz(name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut size = (buf.len() * 2) as u32;
    let res = RegGetValueW(
        HKEY_CURRENT_USER,
        DESKTOP_KEY,
        name,
        RRF_RT_REG_SZ,
        None,
        Some(buf.as_mut_ptr().cast()),
        Some(&mut size),
    );
    if res.is_err() || size < 2 {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1);
    Some(String::from_utf16_lossy(&buf[..len]))
}

unsafe fn current_registered() -> Option<String> {
    read_reg_sz(w!("SCRNSAVE.EXE"))
}

// -----------------------------------------------------------------------------
// Entry point when Windows launches OpenNotchSaver.scr (/s, /p, /c)
// -----------------------------------------------------------------------------

pub(crate) fn run_if_saver() -> bool {
    let is_scr = std::env::current_exe()
        .ok()
        .and_then(|p| p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("scr")))
        .unwrap_or(false);
    let args: Vec<String> = std::env::args().skip(1).collect();
    let first = args.first().map(|s| s.to_ascii_lowercase());
    let lock_on_exit = args.iter().any(|a| a.eq_ignore_ascii_case("--lock"));

    match first.as_deref() {
        Some("/s") | Some("-s") => {
            run_fullscreen(lock_on_exit);
            true
        }
        Some(a) if a.starts_with("/p") || a.starts_with("-p") => {
            let hwnd_str = a.split_once(':').map(|(_, v)| v).or_else(|| args.get(1).map(String::as_str));
            if let Some(raw) = hwnd_str.and_then(|s| s.trim().parse::<isize>().ok()) {
                run_preview(HWND(raw as *mut _));
            }
            true
        }
        Some(a) if a.starts_with("/c") || a.starts_with("-c") => {
            open_config();
            true
        }
        None if is_scr => {
            open_config();
            true
        }
        _ => false,
    }
}

fn open_config() {
    unsafe {
        if let Ok(notch) = FindWindowW(w!("OpenNotchWindow"), PCWSTR::null()) {
            if !notch.is_invalid() {
                let _ = PostMessageW(Some(notch), crate::tray::WM_OPEN_SETTINGS, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Resolves the active local wallpaper file for the screensaver to display.
fn resolve_media(prefs: &settings::Wallpaper) -> Option<PathBuf> {
    if let Some(cur) = wallpaper::read_current_file() {
        if wallpaper::kind_of(&cur).is_some() {
            return Some(cur);
        }
    }
    if prefs.path.trim().is_empty() {
        return None;
    }
    let p = PathBuf::from(&prefs.path);
    if p.is_file() && wallpaper::kind_of(&p).is_some() {
        return Some(p);
    }
    if p.is_dir() {
        return wallpaper::scan_folder(&p).into_iter().next();
    }
    None
}

// -----------------------------------------------------------------------------
// Tiny preview inside classic Windows Screen Saver Settings dialog (/p <HWND>)
// -----------------------------------------------------------------------------

fn run_preview(parent: HWND) {
    unsafe {
        let Ok(inst) = GetModuleHandleW(None) else { return };
        let class = w!("OpenNotchSaverPreview");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(preview_proc),
            hInstance: inst.into(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let mut r = RECT::default();
        if GetClientRect(parent, &mut r).is_err() {
            return;
        }
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!(""),
            WS_CHILD | WS_VISIBLE,
            0,
            0,
            r.right - r.left,
            r.bottom - r.top,
            Some(parent),
            None,
            Some(inst.into()),
            None,
        ) else {
            return;
        };
        let _ = hwnd;
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

extern "system" fn preview_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

// -----------------------------------------------------------------------------
// Full-screen Live Lock Screen (/s)
// -----------------------------------------------------------------------------

#[implement(IMFMediaEngineNotify)]
struct SaverNotify(isize);

impl IMFMediaEngineNotify_Impl for SaverNotify_Impl {
    fn EventNotify(&self, event: u32, param1: usize, _param2: u32) -> Result<()> {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.0 as *mut _)), WM_ME_EVENT, WPARAM(event as usize), LPARAM(param1 as isize));
        }
        Ok(())
    }
}

struct VideoPlayer {
    dcomp: IDCompositionDevice,
    _target: IDCompositionTarget,
    root: IDCompositionVisual,
    engine: IMFMediaEngine,
    engine_ex: IMFMediaEngineEx,
    surface: Option<windows::core::IUnknown>,
    bounds: (i32, i32, i32, i32),
    video_size: (u32, u32),
    swap_size: (u32, u32),
    fit: usize,
    ready: bool,
}

impl VideoPlayer {
    unsafe fn handle_event(&mut self, event: u32) {
        match MF_MEDIA_ENGINE_EVENT(event as i32) {
            MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA | MF_MEDIA_ENGINE_EVENT_FORMATCHANGE => {
                let (mut vw, mut vh) = (0u32, 0u32);
                if self.engine.GetNativeVideoSize(Some(&mut vw), Some(&mut vh)).is_ok() && vw > 0 && vh > 0 {
                    self.video_size = (vw, vh);
                    self.update_swapchain();
                }
            }
            MF_MEDIA_ENGINE_EVENT_CANPLAY | MF_MEDIA_ENGINE_EVENT_FIRSTFRAMEREADY => {
                if self.video_size.0 == 0 {
                    let (mut vw, mut vh) = (0u32, 0u32);
                    if self.engine.GetNativeVideoSize(Some(&mut vw), Some(&mut vh)).is_ok() && vw > 0 && vh > 0 {
                        self.video_size = (vw, vh);
                    }
                }
                if !self.ready || self.surface.is_none() {
                    self.ready = true;
                    self.update_swapchain();
                }
                let _ = self.engine.Play();
            }
            MF_MEDIA_ENGINE_EVENT_ENDED => {
                let _ = self.engine.SetCurrentTime(0.0);
                let _ = self.engine.Play();
            }
            _ => {}
        }
    }

    unsafe fn update_swapchain(&mut self) {
        let (vw, vh) = self.video_size;
        if vw == 0 || vh == 0 {
            return;
        }
        let monitors = list_monitors(self.bounds);
        let max_w = monitors.iter().map(|m| (m.right - m.left).max(1) as u32).max().unwrap_or(1920);
        let max_h = monitors.iter().map(|m| (m.bottom - m.top).max(1) as u32).max().unwrap_or(1080);
        let scale = (max_w as f32 / vw as f32).min(max_h as f32 / vh as f32).min(1.0);
        let sw = ((vw as f32 * scale).round() as u32).max(2);
        let sh = ((vh as f32 * scale).round() as u32).max(2);
        self.swap_size = (sw, sh);

        let dst = RECT { left: 0, top: 0, right: sw as i32, bottom: sh as i32 };
        let black = MFARGB { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbAlpha: 255 };
        if self.engine_ex.UpdateVideoStream(None, Some(&dst), Some(&black)).is_ok() {
            if let Ok(handle) = self.engine_ex.GetVideoSwapchainHandle() {
                if !handle.is_invalid() {
                    if let Ok(surf) = self.dcomp.CreateSurfaceFromHandle(handle) {
                        self.surface = Some(surf);
                    }
                    let _ = CloseHandle(handle);
                }
            }
        }
        self.rebuild_visuals();
    }

    unsafe fn rebuild_visuals(&mut self) {
        let Some(surf) = self.surface.as_ref() else { return };
        let (sw, sh) = self.swap_size;
        if sw == 0 || sh == 0 {
            return;
        }
        let _ = self.root.RemoveAllVisuals();
        let targets: Vec<RECT> = if self.fit == 4 {
            vec![RECT { left: 0, top: 0, right: self.bounds.2, bottom: self.bounds.3 }]
        } else {
            list_monitors(self.bounds)
        };
        for m in targets {
            let mw = (m.right - m.left).max(1) as f32;
            let mh = (m.bottom - m.top).max(1) as f32;
            let Ok(container) = self.dcomp.CreateVisual() else { continue };
            let _ = container.SetOffsetX2(m.left as f32);
            let _ = container.SetOffsetY2(m.top as f32);
            let _ = container.SetClip2(&D2D_RECT_F { left: 0.0, top: 0.0, right: mw, bottom: mh });

            let Ok(vis) = self.dcomp.CreateVisual() else { continue };
            let _ = vis.SetContent(surf);
            let _ = vis.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR);

            let (sx, sy, ox, oy) = fit_transform(sw as f32, sh as f32, mw, mh, self.fit);
            let mat = Matrix3x2 { M11: sx, M12: 0.0, M21: 0.0, M22: sy, M31: ox, M32: oy };
            let _ = vis.SetTransform2(&mat);

            let _ = container.AddVisual(&vis, false, None);
            let _ = self.root.AddVisual(&container, false, None);
        }
        let _ = self.dcomp.Commit();
    }
}

struct SaverState {
    started: Instant,
    video: Option<VideoPlayer>,
    static_bmp: Option<(HBITMAP, i32, i32)>,
    clock_hwnd: Option<HWND>,
    clock_scale: f32,
    clock_pos: (i32, i32, i32, i32),
    /// Screen coordinates of the clickable "Sign in" / "Unlock" pill button.
    btn_rect: RECT,
    btn_hover: bool,
    show_clock: bool,
    require_lock: bool,
    cursor_shown: bool,
}

thread_local! {
    static SAVER: RefCell<Option<SaverState>> = const { RefCell::new(None) };
}

fn run_fullscreen(lock_on_exit: bool) {
    unsafe {
        // Prevent multiple stacked live lock screen instances if triggered twice rapidly.
        let Ok(only_one) = CreateMutexW(None, true, w!("Local\\OpenNotchSaver")) else { return };
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = CloseHandle(only_one);
            return;
        }

        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let mf_ok = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).is_ok();

        let prefs = settings::Prefs::load();
        let wall = &prefs.wall;
        let require_lock = lock_on_exit || wall.saver_lock;
        let media = resolve_media(wall);
        let bounds = virtual_bounds();

        let Ok(inst) = GetModuleHandleW(None) else {
            if mf_ok { let _ = MFShutdown(); }
            CoUninitialize();
            let _ = CloseHandle(only_one);
            return;
        };

        let class = w!("OpenNotchLiveSaver");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(saver_proc),
            hInstance: inst.into(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);

        let is_vid = media.as_deref().is_some_and(wallpaper::is_video);
        // WS_EX_TOOLWINDOW keeps it off Alt+Tab/taskbar and tells OpenNotch's `overlay()`
        // to stay underneath our full-screen live lock screen.
        let ex_style = if is_vid {
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP
        } else {
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW
        };
        let Ok(hwnd) = CreateWindowExW(
            ex_style,
            class,
            w!("OpenNotch Live Lock Screen"),
            WS_POPUP | WS_VISIBLE,
            bounds.0,
            bounds.1,
            bounds.2,
            bounds.3,
            None,
            None,
            Some(inst.into()),
            None,
        ) else {
            if mf_ok { let _ = MFShutdown(); }
            CoUninitialize();
            let _ = CloseHandle(only_one);
            return;
        };

        // Initialize hardware-accelerated video or static image fallback (video source is loaded
        // *after* SAVER is stored so WM_ME_EVENT notifications can never be dropped).
        let mut video = None;
        let mut video_url: Option<String> = None;
        let mut static_bmp = None;
        if let Some(path) = media.as_ref() {
            if is_vid && mf_ok {
                if let Ok(vp) = init_video_player(hwnd, bounds, wall.fit, wall.muted, wall.volume) {
                    video = Some(vp);
                    video_url = Some(path_to_url(&path.to_string_lossy()));
                }
            }
            if video.is_none() {
                let img = if is_vid {
                    wallpaper::poster_path().filter(|p| p.exists()).unwrap_or_else(|| path.clone())
                } else {
                    path.clone()
                };
                static_bmp = decode_static_dib(&img, bounds, wall.fit);
            }
        }

        // Always create the transparent primary-monitor overlay for the Sign in button
        // (and optional sleek clock & date).
        let (clock_hwnd, clock_scale, clock_pos, btn_rect) = create_clock_overlay(inst.into(), hwnd);

        SAVER.with(|s| {
            *s.borrow_mut() = Some(SaverState {
                started: Instant::now(),
                video,
                static_bmp,
                clock_hwnd,
                clock_scale,
                clock_pos,
                btn_rect,
                btn_hover: false,
                show_clock: wall.saver_clock,
                require_lock,
                cursor_shown: false,
            });
        });

        // Start loading video now that SAVER is ready to receive WM_ME_EVENT.
        if let Some(url) = video_url {
            SAVER.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    if let Some(v) = &st.video {
                        let _ = v.engine.SetSource(&BSTR::from(&url));
                        let _ = v.engine.Load();
                    }
                }
            });
        }

        let _ = SetForegroundWindow(hwnd);
        if let Some(ch) = clock_hwnd {
            render_clock_overlay(ch, clock_scale, clock_pos, wall.saver_clock, require_lock, false);
            let _ = ShowWindow(ch, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(ch, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            if wall.saver_clock {
                SetTimer(Some(hwnd), CLOCK_TIMER, sysinfo::ms_to_next_minute(), None);
            }
        }

        let _ = ShowCursor(false);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        // Call LockWorkStation() *while* our full-screen live window is still covering the screen
        // so Windows transitions directly into the sign-in screen with zero flash of the desktop.
        if lock_on_exit {
            let _ = windows::Win32::System::Shutdown::LockWorkStation();
            std::thread::sleep(Duration::from_millis(200));
        }

        let _ = ShowCursor(true);
        SAVER.with(|s| {
            if let Some(st) = s.borrow_mut().take() {
                if let Some(v) = st.video {
                    let _ = v.engine.Shutdown();
                }
                if let Some((bmp, ..)) = st.static_bmp {
                    let _ = DeleteObject(bmp.into());
                }
                if let Some(ch) = st.clock_hwnd {
                    let _ = DestroyWindow(ch);
                }
            }
        });
        let _ = DestroyWindow(hwnd);
        if mf_ok {
            let _ = MFShutdown();
        }
        CoUninitialize();
        let _ = CloseHandle(only_one);
    }
}

unsafe fn init_video_player(
    hwnd: HWND,
    bounds: (i32, i32, i32, i32),
    fit: usize,
    muted: bool,
    volume: u32,
) -> Result<VideoPlayer> {
    let mut d3d_dev = None;
    D3D11CreateDevice(
        None,
        D3D_DRIVER_TYPE_HARDWARE,
        HMODULE::default(),
        D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT,
        None,
        D3D11_SDK_VERSION,
        Some(&mut d3d_dev),
        None,
        None,
    )?;
    let d3d_dev = d3d_dev.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
    if let Ok(mt) = d3d_dev.cast::<ID3D11Multithread>() {
        let _ = mt.SetMultithreadProtected(true);
    }

    let mut reset_token = 0u32;
    let mut dxgi_mgr = None;
    MFCreateDXGIDeviceManager(&mut reset_token, &mut dxgi_mgr)?;
    let dxgi_mgr = dxgi_mgr.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
    dxgi_mgr.ResetDevice(&d3d_dev, reset_token)?;

    let dxgi_dev: IDXGIDevice = d3d_dev.cast()?;
    let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi_dev)?;
    let target = dcomp.CreateTargetForHwnd(hwnd, true)?;
    let root = dcomp.CreateVisual()?;
    target.SetRoot(&root)?;
    dcomp.Commit()?;

    let mut attrs = None;
    MFCreateAttributes(&mut attrs, 4)?;
    let attrs = attrs.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
    let notify: IMFMediaEngineNotify = SaverNotify(hwnd.0 as isize).into();
    attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
    attrs.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &dxgi_mgr)?;
    attrs.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;

    let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
    let engine = factory.CreateInstance(0, &attrs)?;
    let engine_ex: IMFMediaEngineEx = engine.cast()?;
    engine_ex.EnableWindowlessSwapchainMode(true)?;
    let _ = engine.SetLoop(true);
    let _ = engine.SetMuted(muted);
    let _ = engine.SetVolume(volume.min(100) as f64 / 100.0);
    let _ = engine.SetAutoPlay(true);

    Ok(VideoPlayer {
        dcomp,
        _target: target,
        root,
        engine,
        engine_ex,
        surface: None,
        bounds,
        video_size: (0, 0),
        swap_size: (0, 0),
        fit,
        ready: false,
    })
}

/// Decodes a static wallpaper into an HBITMAP sized to the virtual desktop for static-image screensaver fallback.
unsafe fn decode_static_dib(path: &Path, bounds: (i32, i32, i32, i32), fit: usize) -> Option<(HBITMAP, i32, i32)> {
    let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
    let frame = wic
        .CreateDecoderFromFilename(&HSTRING::from(path.to_string_lossy().as_ref()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
        .ok()?
        .GetFrame(0)
        .ok()?;
    let (mut fw, mut fh) = (0u32, 0u32);
    frame.GetSize(&mut fw, &mut fh).ok()?;
    let (tw, th) = (bounds.2.max(1) as u32, bounds.3.max(1) as u32);
    let (sx, sy, ox, oy) = fit_transform(fw.max(1) as f32, fh.max(1) as f32, tw as f32, th as f32, fit);
    let sw = ((fw as f32 * sx).round() as u32).max(1);
    let sh = ((fh as f32 * sy).round() as u32).max(1);
    let scaler = wic.CreateBitmapScaler().ok()?;
    scaler.Initialize(&frame, sw, sh, WICBitmapInterpolationModeFant).ok()?;
    let conv = wic.CreateFormatConverter().ok()?;
    conv.Initialize(&scaler, &GUID_WICPixelFormat32bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
    let mut src_px = vec![0u8; (sw * sh * 4) as usize];
    conv.CopyPixels(std::ptr::null(), sw * 4, &mut src_px).ok()?;

    let dc = CreateCompatibleDC(None);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: tw as i32,
            biHeight: -(th as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
    let _ = DeleteDC(dc);
    let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (tw * th * 4) as usize);
    dst.fill(0);
    let (ox, oy) = (ox.round() as i32, oy.round() as i32);
    for y in 0..sh as i32 {
        let dy = y + oy;
        if dy < 0 || dy >= th as i32 {
            continue;
        }
        let x0 = (-ox).max(0);
        let x1 = (sw as i32).min(tw as i32 - ox);
        if x1 <= x0 {
            continue;
        }
        let count = (x1 - x0) as usize * 4;
        let src_off = (y as usize * sw as usize + x0 as usize) * 4;
        let dst_off = (dy as usize * tw as usize + (x0 + ox) as usize) * 4;
        dst[dst_off..dst_off + count].copy_from_slice(&src_px[src_off..src_off + count]);
    }
    Some((bmp, tw as i32, th as i32))
}

/// Creates a transparent topmost overlay on the primary monitor for the sleek lock screen clock
/// and clickable "Sign in" / "Unlock" pill button. Returns `(hwnd, scale, overlay_rect, button_screen_rect)`.
unsafe fn create_clock_overlay(inst: HINSTANCE, owner: HWND) -> (Option<HWND>, f32, (i32, i32, i32, i32), RECT) {
    let class = w!("OpenNotchSaverClock");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(clock_proc),
        hInstance: inst,
        lpszClassName: class,
        ..Default::default()
    };
    RegisterClassW(&wc);

    let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(mon, &mut info);
    let (mut dx, mut dy) = (96u32, 96u32);
    let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
    let s = dx as f32 / 96.0;

    let mw = info.rcMonitor.right - info.rcMonitor.left;
    let mh = info.rcMonitor.bottom - info.rcMonitor.top;
    let w = (540.0 * s).round().min(mw as f32) as i32;
    let h = mh;
    let x = info.rcMonitor.left + (mw - w) / 2;
    let y = info.rcMonitor.top;

    // Exact screen-space bounds of the bottom-center pill button.
    let bw = (156.0 * s).round() as i32;
    let bh = (44.0 * s).round() as i32;
    let bx = x + (w - bw) / 2;
    let by = y + h - (96.0 * s).round() as i32;
    let btn_rect = RECT { left: bx, top: by, right: bx + bw, bottom: by + bh };

    let hwnd = CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
        class,
        w!(""),
        WS_POPUP,
        x,
        y,
        w,
        h,
        Some(owner),
        None,
        Some(inst),
        None,
    )
    .ok();
    (hwnd, s, (x, y, w, h), btn_rect)
}

/// Renders the optional macOS-style date & clock plus the clickable "Sign in" pill button.
unsafe fn render_clock_overlay(hwnd: HWND, s: f32, (x, y, w, h): (i32, i32, i32, i32), show_clock: bool, require_lock: bool, btn_hover: bool) {
    if w <= 0 || h <= 0 {
        return;
    }
    let dc = CreateCompatibleDC(None);
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let Ok(bmp) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
        let _ = DeleteDC(dc);
        return;
    };
    let old = SelectObject(dc, bmp.into());
    std::ptr::write_bytes(bits, 0, (w * h * 4) as usize);

    let drawn = (|| -> Result<()> {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            ..Default::default()
        };
        let rt: ID2D1DCRenderTarget = factory.CreateDCRenderTarget(&props)?;
        rt.BindDC(dc, &RECT { left: 0, top: 0, right: w, bottom: h })?;

        let mk_font = |size: f32, weight: DWRITE_FONT_WEIGHT| -> Result<IDWriteTextFormat> {
            let f = dwrite.CreateTextFormat(
                w!("Segoe UI Variable Display"),
                None,
                weight,
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                size * s,
                w!(""),
            )?;
            f.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)?;
            f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
            Ok(f)
        };
        let date_fmt = mk_font(22.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;
        let time_fmt = mk_font(96.0, DWRITE_FONT_WEIGHT_BOLD)?;
        let btn_fmt = mk_font(15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD)?;

        let white = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: 0.96 }, None)?;
        let shadow = rt.CreateSolidColorBrush(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.42 }, None)?;
        let pill_bg = rt.CreateSolidColorBrush(
            &D2D1_COLOR_F { r: 0.08, g: 0.08, b: 0.10, a: if btn_hover { 0.78 } else { 0.52 } },
            None,
        )?;
        let pill_border = rt.CreateSolidColorBrush(
            &D2D1_COLOR_F { r: 1.0, g: 1.0, b: 1.0, a: if btn_hover { 0.48 } else { 0.24 } },
            None,
        )?;

        let draw_shadowed = |text: &str, fmt: &IDWriteTextFormat, r: D2D_RECT_F, fg: &ID2D1SolidColorBrush| {
            let wide: Vec<u16> = text.encode_utf16().collect();
            for (dx, dy) in [(0.0, 2.0), (0.0, 4.0), (1.5, 2.5), (-1.5, 2.5)] {
                let sr = D2D_RECT_F {
                    left: r.left + dx * s,
                    top: r.top + dy * s,
                    right: r.right + dx * s,
                    bottom: r.bottom + dy * s,
                };
                rt.DrawText(&wide, fmt, &sr, &shadow, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
            }
            rt.DrawText(&wide, fmt, &r, fg, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
        };

        rt.BeginDraw();
        rt.Clear(Some(&D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 0.0 }));

        let wf = w as f32;
        if show_clock {
            let clk = sysinfo::clock();
            let date_str = format!("{}, {} {}", clk.weekday, clk.month, clk.day);
            let time_str = if clk.marker.is_empty() {
                clk.short
            } else {
                format!("{} {}", clk.short, clk.marker)
            };
            let top_pad = (h as f32 * 0.10).max(56.0 * s);
            draw_shadowed(&date_str, &date_fmt, D2D_RECT_F { left: 0.0, top: top_pad, right: wf, bottom: top_pad + 34.0 * s }, &white);
            draw_shadowed(&time_str, &time_fmt, D2D_RECT_F { left: 0.0, top: top_pad + 28.0 * s, right: wf, bottom: top_pad + 148.0 * s }, &white);
        }

        // Sleek frosted-glass pill button at bottom-center ("Sign in" / "Unlock").
        let bw = 156.0 * s;
        let bh = 44.0 * s;
        let bx = (wf - bw) * 0.5;
        let by = h as f32 - 96.0 * s;
        let br = D2D_RECT_F { left: bx, top: by, right: bx + bw, bottom: by + bh };
        let rr = D2D1_ROUNDED_RECT { rect: br, radiusX: bh * 0.5, radiusY: bh * 0.5 };
        rt.FillRoundedRectangle(&rr, &pill_bg);
        rt.DrawRoundedRectangle(&rr, &pill_border, 1.2 * s, None);
        let label = if require_lock { "Sign in" } else { "Unlock" };
        let wide: Vec<u16> = label.encode_utf16().collect();
        rt.DrawText(&wide, &btn_fmt, &br, &white, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);

        rt.EndDraw(None, None)?;
        Ok(())
    })();

    if drawn.is_ok() {
        let to = POINT { x, y };
        let size = SIZE { cx: w, cy: h };
        let src = POINT::default();
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let _ = UpdateLayeredWindow(hwnd, None, Some(&to), Some(&size), Some(dc), Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
    }

    SelectObject(dc, old);
    let _ = DeleteObject(bmp.into());
    let _ = DeleteDC(dc);
}

extern "system" fn clock_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

extern "system" fn saver_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_ME_EVENT => {
                SAVER.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        if let Some(v) = &mut st.video {
                            v.handle_event(wparam.0 as u32);
                        }
                    }
                });
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == CLOCK_TIMER => {
                SAVER.with(|s| {
                    if let Some(st) = s.borrow().as_ref() {
                        if let Some(ch) = st.clock_hwnd {
                            render_clock_overlay(ch, st.clock_scale, st.clock_pos, st.show_clock, st.require_lock, st.btn_hover);
                        }
                    }
                });
                SetTimer(Some(hwnd), CLOCK_TIMER, sysinfo::ms_to_next_minute(), None);
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == CURSOR_TIMER => {
                let _ = KillTimer(Some(hwnd), CURSOR_TIMER);
                SAVER.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        if st.cursor_shown {
                            st.cursor_shown = false;
                            let _ = ShowCursor(false);
                        }
                    }
                });
                LRESULT(0)
            }
            WM_PAINT => {
                let mut ps = PAINTSTRUCT::default();
                let hdc = BeginPaint(hwnd, &mut ps);
                SAVER.with(|s| {
                    if let Some(st) = s.borrow().as_ref() {
                        if let Some((bmp, w, h)) = st.static_bmp {
                            let mem = CreateCompatibleDC(Some(hdc));
                            let old = SelectObject(mem, bmp.into());
                            let _ = BitBlt(hdc, 0, 0, w, h, Some(mem), 0, 0, SRCCOPY);
                            SelectObject(mem, old);
                            let _ = DeleteDC(mem);
                        }
                    }
                });
                let _ = EndPaint(hwnd, &ps);
                LRESULT(0)
            }
            WM_SETCURSOR => {
                let (shown, hover) = SAVER.with(|s| {
                    s.borrow().as_ref().map_or((false, false), |st| (st.cursor_shown, st.btn_hover))
                });
                if !shown {
                    SetCursor(None);
                } else if let Ok(c) = LoadCursorW(None, if hover { IDC_HAND } else { IDC_ARROW }) {
                    SetCursor(Some(c));
                }
                LRESULT(1)
            }
            WM_MOUSEMOVE => {
                // Mouse movement reveals the cursor and highlights the Sign in button — never dismisses.
                let mut pt = POINT::default();
                if GetCursorPos(&mut pt).is_ok() {
                    SAVER.with(|s| {
                        if let Some(st) = s.borrow_mut().as_mut() {
                            if !st.cursor_shown {
                                st.cursor_shown = true;
                                let _ = ShowCursor(true);
                            }
                            let over = pt.x >= st.btn_rect.left
                                && pt.x <= st.btn_rect.right
                                && pt.y >= st.btn_rect.top
                                && pt.y <= st.btn_rect.bottom;
                            if over != st.btn_hover {
                                st.btn_hover = over;
                                if let Some(ch) = st.clock_hwnd {
                                    render_clock_overlay(ch, st.clock_scale, st.clock_pos, st.show_clock, st.require_lock, st.btn_hover);
                                }
                            }
                        }
                    });
                    SetTimer(Some(hwnd), CURSOR_TIMER, CURSOR_HIDE_MS, None);
                }
                LRESULT(0)
            }
            WM_LBUTTONDOWN => {
                // Button-only dismiss: only clicking inside the "Sign in" / "Unlock" pill exits.
                let mut pt = POINT::default();
                let hit = GetCursorPos(&mut pt).is_ok()
                    && SAVER.with(|s| {
                        s.borrow().as_ref().is_some_and(|st| {
                            st.started.elapsed() >= Duration::from_millis(GRACE_MS)
                                && pt.x >= st.btn_rect.left
                                && pt.x <= st.btn_rect.right
                                && pt.y >= st.btn_rect.top
                                && pt.y <= st.btn_rect.bottom
                        })
                    });
                if hit {
                    PostQuitMessage(0);
                }
                LRESULT(0)
            }
            WM_KEYDOWN => {
                let vk = VIRTUAL_KEY(wparam.0 as u16);
                let trigger = (vk == VK_RETURN || vk == VK_SPACE)
                    && SAVER.with(|s| {
                        s.borrow().as_ref().is_some_and(|st| st.started.elapsed() >= Duration::from_millis(GRACE_MS))
                    });
                if trigger {
                    PostQuitMessage(0);
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}
