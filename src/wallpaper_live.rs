//! Hardware-accelerated live video wallpaper player (`--wall-live` subprocess).
//!
//! Decodes video on the GPU via Media Foundation (`IMFMediaEngineEx` in windowless swapchain mode)
//! and composites it directly via DirectComposition (`IDCompositionDevice`) behind desktop icons,
//! with zero CPU pixel copies.
//!
//! Controlled over stdin by `wallpaper.rs`:
//! - `load <fit> <muted> <vol> <path>`
//! - `pause` / `resume`
//! - `audio <muted> <vol>`
//! - `fit <0..4>`
//! - `resize`
//! - `quit`

use std::cell::RefCell;
use std::io::{BufRead, Write};
use std::sync::mpsc::{channel, Receiver};

use windows::core::{implement, w, Interface, Result, BOOL, BSTR, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::D2D_RECT_F;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC, HMONITOR};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Matrix3x2;

const WM_CMD: u32 = WM_APP + 1;
const WM_ME_EVENT: u32 = WM_APP + 2;
const REATTACH_TIMER: usize = 1;
const HEALTH_TIMER: usize = 2;
const RESIZE_TIMER: usize = 3;

enum Cmd {
    Load { fit: usize, muted: bool, volume: u32, path: String },
    Pause,
    Resume,
    Audio { muted: bool, volume: u32 },
    Fit(usize),
    Reattach,
    Resize,
    Quit,
}

#[implement(IMFMediaEngineNotify)]
struct EngineNotify(isize);

impl IMFMediaEngineNotify_Impl for EngineNotify_Impl {
    fn EventNotify(&self, event: u32, param1: usize, _param2: u32) -> Result<()> {
        unsafe {
            let _ = PostMessageW(Some(HWND(self.0 as *mut _)), WM_ME_EVENT, WPARAM(event as usize), LPARAM(param1 as isize));
        }
        Ok(())
    }
}

struct LiveState {
    hwnd: HWND,
    taskbar_msg: u32,
    rx: Receiver<Cmd>,
    dcomp: IDCompositionDevice,
    _target: IDCompositionTarget,
    root: IDCompositionVisual,
    engine: IMFMediaEngine,
    engine_ex: IMFMediaEngineEx,
    surface: Option<windows::core::IUnknown>,
    /// Current desktop virtual bounds (x, y, w, h).
    bounds: (i32, i32, i32, i32),
    /// Native video dimensions once metadata is loaded.
    video_size: (u32, u32),
    /// Swapchain surface dimensions we requested from IMFMediaEngine.
    swap_size: (u32, u32),
    fit: usize,
    muted: bool,
    volume: u32,
    paused: bool,
    ready: bool,
    has_source: bool,
}

thread_local! {
    static STATE: RefCell<Option<LiveState>> = const { RefCell::new(None) };
}

fn say(line: &str) {
    let mut out = std::io::stdout().lock();
    let _ = writeln!(out, "{line}");
    let _ = out.flush();
}

pub(crate) fn run() {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).is_err() {
            say("error Media Foundation failed to start.");
            CoUninitialize();
            return;
        }

        if let Err(e) = run_loop() {
            say(&format!("error Live wallpaper failed: {e}"));
        }

        STATE.with(|s| *s.borrow_mut() = None);
        let _ = MFShutdown();
        CoUninitialize();
    }
}

unsafe fn run_loop() -> Result<()> {
    let instance: HINSTANCE = GetModuleHandleW(None)?.into();
    let class_name = w!("OpenNotchLiveWallpaper");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(live_proc),
        hInstance: instance,
        lpszClassName: class_name,
        ..Default::default()
    };
    RegisterClassW(&wc);

    let bounds = virtual_bounds();
    let hwnd = CreateWindowExW(
        WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT,
        class_name,
        w!("OpenNotch Live Wallpaper"),
        WS_POPUP,
        bounds.0,
        bounds.1,
        bounds.2,
        bounds.3,
        None,
        None,
        Some(instance),
        None,
    )?;

    // Initialize D3D11 + DXGI Device Manager + DirectComposition + MediaEngine BEFORE
    // SetParent(hwnd, progman): CreateTargetForHwnd requires a top-level window owned by our
    // process and fails if hwnd has already been reparented to explorer.exe's Progman.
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
    let notify: IMFMediaEngineNotify = EngineNotify(hwnd.0 as isize).into();
    attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
    attrs.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, &dxgi_mgr)?;
    attrs.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;

    let factory: IMFMediaEngineClassFactory = CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, CLSCTX_INPROC_SERVER)?;
    let engine = factory.CreateInstance(0, &attrs)?;
    let engine_ex: IMFMediaEngineEx = engine.cast()?;
    engine_ex.EnableWindowlessSwapchainMode(true)?;
    let _ = engine.SetLoop(true);
    let _ = engine.SetMuted(true);
    let _ = engine.SetAutoPlay(false);

    // Attach behind desktop icons AFTER CreateTargetForHwnd succeeded.
    let icons_visible = attach_to_desktop(hwnd, bounds);
    if !icons_visible {
        say("no-icons");
    } else {
        say("attached");
    }

    // Populate STATE *before* spawning the stdin reader thread so the initial `load` command
    // can never race ahead of STATE initialization.
    let (tx, rx) = channel();
    let taskbar_msg = RegisterWindowMessageW(w!("TaskbarCreated"));
    STATE.with(|s| {
        *s.borrow_mut() = Some(LiveState {
            hwnd,
            taskbar_msg,
            rx,
            dcomp,
            _target: target,
            root,
            engine,
            engine_ex,
            surface: None,
            bounds,
            video_size: (0, 0),
            swap_size: (0, 0),
            fit: 0,
            muted: true,
            volume: 25,
            paused: false,
            ready: false,
            has_source: false,
        });
    });

    // Spawn stdin reader thread to receive commands from the main OpenNotch process.
    let raw_hwnd = hwnd.0 as isize;
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines().map_while(std::result::Result::ok) {
            if let Some(cmd) = parse_cmd(&line) {
                let quit = matches!(cmd, Cmd::Quit);
                let _ = tx.send(cmd);
                let _ = PostMessageW(Some(HWND(raw_hwnd as *mut _)), WM_CMD, WPARAM(0), LPARAM(0));
                if quit {
                    return;
                }
            }
        }
        // Parent closed stdin: exit cleanly.
        let _ = tx.send(Cmd::Quit);
        let _ = PostMessageW(Some(HWND(raw_hwnd as *mut _)), WM_CMD, WPARAM(0), LPARAM(0));
    });

    // Periodic lightweight check (every 2s) to keep looping & Z-order intact if Explorer
    // finishes a wallpaper fade or Media Foundation stalls at loop boundary.
    SetTimer(Some(hwnd), HEALTH_TIMER, 2000, None);
    say("ready");

    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        let _ = TranslateMessage(&msg);
        DispatchMessageW(&msg);
    }

    STATE.with(|s| {
        if let Some(st) = s.borrow_mut().take() {
            let _ = st.engine.Shutdown();
        }
    });
    let _ = DestroyWindow(hwnd);
    Ok(())
}

fn parse_cmd(line: &str) -> Option<Cmd> {
    let line = line.trim();
    if line == "pause" {
        return Some(Cmd::Pause);
    }
    if line == "resume" {
        return Some(Cmd::Resume);
    }
    if line == "reattach" {
        return Some(Cmd::Reattach);
    }
    if line == "resize" {
        return Some(Cmd::Resize);
    }
    if line == "quit" {
        return Some(Cmd::Quit);
    }
    if let Some(rest) = line.strip_prefix("fit ") {
        return Some(Cmd::Fit(rest.trim().parse().unwrap_or(0)));
    }
    if let Some(rest) = line.strip_prefix("audio ") {
        let mut p = rest.split_whitespace();
        let muted = p.next()? != "0";
        let volume = p.next()?.parse().unwrap_or(25);
        return Some(Cmd::Audio { muted, volume });
    }
    if let Some(rest) = line.strip_prefix("load ") {
        let mut p = rest.splitn(4, ' ');
        let fit = p.next()?.parse().unwrap_or(0);
        let muted = p.next()? != "0";
        let volume = p.next()?.parse().unwrap_or(25);
        let path = p.next()?.to_string();
        return Some(Cmd::Load { fit, muted, volume, path });
    }
    None
}

impl LiveState {
    unsafe fn handle_commands(&mut self) {
        while let Ok(cmd) = self.rx.try_recv() {
            match cmd {
                Cmd::Load { fit, muted, volume, path } => {
                    self.fit = fit;
                    self.muted = muted;
                    self.volume = volume;
                    self.ready = false;
                    self.has_source = true;
                    self.surface = None;
                    self.video_size = (0, 0);
                    self.swap_size = (0, 0);
                    let _ = self.engine.SetMuted(muted);
                    let _ = self.engine.SetVolume(volume.min(100) as f64 / 100.0);
                    let _ = self.engine.SetLoop(true);
                    let url = path_to_url(&path);
                    let _ = self.engine.SetSource(&BSTR::from(&url));
                    let _ = self.engine.Load();
                }
                Cmd::Pause => {
                    self.paused = true;
                    if self.has_source {
                        let _ = self.engine.Pause();
                    }
                }
                Cmd::Resume => {
                    self.paused = false;
                    if self.has_source && self.ready {
                        let _ = self.engine.Play();
                    }
                }
                Cmd::Audio { muted, volume } => {
                    self.muted = muted;
                    self.volume = volume;
                    let _ = self.engine.SetMuted(muted);
                    let _ = self.engine.SetVolume(volume.min(100) as f64 / 100.0);
                }
                Cmd::Fit(fit) => {
                    self.fit = fit;
                    self.rebuild_visuals();
                }
                Cmd::Reattach => {
                    self.reattach_zorder();
                    // Re-assert once more after Explorer finishes any wallpaper fade animation.
                    let _ = SetTimer(Some(self.hwnd), REATTACH_TIMER, 700, None);
                }
                Cmd::Resize => {
                    self.resize_displays();
                    let _ = SetTimer(Some(self.hwnd), REATTACH_TIMER, 700, None);
                }
                Cmd::Quit => {
                    let _ = self.engine.Pause();
                    PostQuitMessage(0);
                }
            }
        }
    }

    unsafe fn handle_me_event(&mut self, event: u32, param1: usize) {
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
                if !self.ready {
                    self.ready = true;
                    self.update_swapchain();
                    if !self.paused {
                        let _ = self.engine.Play();
                    }
                    say("playing");
                } else if self.surface.is_none() {
                    self.update_swapchain();
                    if !self.paused && self.engine.IsPaused().as_bool() {
                        let _ = self.engine.Play();
                    }
                } else {
                    self.rebuild_visuals();
                    if !self.paused && self.engine.IsPaused().as_bool() {
                        let _ = self.engine.Play();
                    }
                }
            }
            MF_MEDIA_ENGINE_EVENT_ENDED => {
                // Explicit loop restart for MP4/WebM files whose timestamps ignore SetLoop(true).
                let _ = self.engine.SetCurrentTime(0.0);
                if !self.paused {
                    let _ = self.engine.Play();
                }
            }
            MF_MEDIA_ENGINE_EVENT_ERROR => {
                let msg = match param1 as u32 {
                    1 => "Video playback aborted.",
                    2 => "Could not read video file.",
                    3 => "Video decode error (codec may not be supported).",
                    4 => "Unsupported video format on this PC (install HEVC/AV1/WebM codec from Microsoft Store if needed).",
                    _ => "Could not play this video.",
                };
                say(&format!("error {msg}"));
            }
            _ => {}
        }
    }

    unsafe fn update_swapchain(&mut self) {
        let (vw, vh) = self.video_size;
        if vw == 0 || vh == 0 {
            return;
        }
        // Cap swapchain size to max monitor dimension while keeping native aspect ratio.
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

    /// Rebuilds the DirectComposition visual tree across all monitors using the single shared
    /// video swapchain surface (synced across every display with zero extra decode cost).
    unsafe fn rebuild_visuals(&mut self) {
        let Some(surf) = self.surface.as_ref() else { return };
        let (sw, sh) = self.swap_size;
        if sw == 0 || sh == 0 {
            return;
        }
        let _ = self.root.RemoveAllVisuals();

        // Fit == 4 (Span): stretch/cover across the entire virtual desktop as one surface.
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

            let Ok(video_vis) = self.dcomp.CreateVisual() else { continue };
            let _ = video_vis.SetContent(surf);
            let _ = video_vis.SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR);

            let (sx, sy, ox, oy) = fit_transform(sw as f32, sh as f32, mw, mh, self.fit);
            let mat = Matrix3x2 { M11: sx, M12: 0.0, M21: 0.0, M22: sy, M31: ox, M32: oy };
            let _ = video_vis.SetTransform2(&mat);

            let _ = container.AddVisual(&video_vis, false, None);
            let _ = self.root.AddVisual(&container, false, None);
        }
        let _ = self.dcomp.Commit();
    }

    /// Lightweight 2s watchdog: if playback shouldn't be paused and Media Engine stopped or
    /// Explorer slipped a WorkerW between SHELLDLL_DefView and our window, fix it cleanly.
    unsafe fn health_check(&mut self) {
        if self.has_source && self.ready && !self.paused {
            if self.engine.IsEnded().as_bool() {
                let _ = self.engine.SetCurrentTime(0.0);
                let _ = self.engine.Play();
            } else if self.engine.IsPaused().as_bool() {
                let _ = self.engine.Play();
            }
        }
        // Only re-assert Z-order if another sibling slipped right below SHELLDLL_DefView.
        if let Ok(progman) = FindWindowW(w!("Progman"), PCWSTR::null()) {
            if let Ok(def_view) = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), PCWSTR::null()) {
                let below_icons = GetWindow(def_view, GW_HWNDNEXT).ok();
                if below_icons != Some(self.hwnd) {
                    let _ = SetWindowPos(self.hwnd, Some(def_view), 0, 0, self.bounds.2, self.bounds.3, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                    let _ = self.dcomp.Commit();
                }
            }
        }
    }

    /// Re-asserts Z-order under desktop icons without resetting the active video swapchain.
    unsafe fn reattach_zorder(&mut self) {
        let icons = attach_to_desktop(self.hwnd, self.bounds);
        if !icons {
            say("no-icons");
        }
        let _ = self.dcomp.Commit();
    }

    /// Handles actual display resolution / monitor layout changes.
    unsafe fn resize_displays(&mut self) {
        let new_bounds = virtual_bounds();
        let changed = new_bounds != self.bounds;
        self.bounds = new_bounds;
        let icons = attach_to_desktop(self.hwnd, self.bounds);
        if !icons {
            say("no-icons");
        }
        if changed {
            self.update_swapchain();
        } else {
            self.rebuild_visuals();
        }
    }
}

/// Computes `(scale_x, scale_y, offset_x, offset_y)` for fitting a `(vw, vh)` surface into `(mw, mh)`.
pub(crate) fn fit_transform(vw: f32, vh: f32, mw: f32, mh: f32, fit: usize) -> (f32, f32, f32, f32) {
    match fit {
        // 0 = Fill (cover), 4 = Span (cover across virtual desktop)
        0 | 4 => {
            let s = (mw / vw).max(mh / vh);
            (s, s, (mw - vw * s) * 0.5, (mh - vh * s) * 0.5)
        }
        // 1 = Fit (contain)
        1 => {
            let s = (mw / vw).min(mh / vh);
            (s, s, (mw - vw * s) * 0.5, (mh - vh * s) * 0.5)
        }
        // 2 = Stretch
        2 => (mw / vw, mh / vh, 0.0, 0.0),
        // 3 = Center (1:1)
        3 => (1.0, 1.0, (mw - vw) * 0.5, (mh - vh) * 0.5),
        _ => {
            let s = (mw / vw).max(mh / vh);
            (s, s, (mw - vw * s) * 0.5, (mh - vh * s) * 0.5)
        }
    }
}

/// Converts a local Windows path into a `file:///` URL safe for `IMFMediaEngine::SetSource`.
pub(crate) fn path_to_url(path: &str) -> String {
    let norm = path.replace('\\', "/");
    let mut out = String::from("file:///");
    for b in norm.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'/' | b':' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub(crate) unsafe fn virtual_bounds() -> (i32, i32, i32, i32) {
    let x = GetSystemMetrics(SM_XVIRTUALSCREEN);
    let y = GetSystemMetrics(SM_YVIRTUALSCREEN);
    let w = GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1);
    let h = GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1);
    (x, y, w, h)
}

pub(crate) unsafe fn list_monitors(bounds: (i32, i32, i32, i32)) -> Vec<RECT> {
    let mut list: Vec<RECT> = Vec::new();
    unsafe extern "system" fn cb(_: HMONITOR, _: HDC, rc: *mut RECT, data: LPARAM) -> BOOL {
        if !rc.is_null() {
            let list = &mut *(data.0 as *mut Vec<RECT>);
            list.push(*rc);
        }
        BOOL(1)
    }
    let _ = EnumDisplayMonitors(None, None, Some(cb), LPARAM(&raw mut list as isize));
    if list.is_empty() {
        return vec![RECT { left: 0, top: 0, right: bounds.2, bottom: bounds.3 }];
    }
    // Convert screen coordinates to virtual-desktop window-local coordinates.
    for r in &mut list {
        r.left -= bounds.0;
        r.right -= bounds.0;
        r.top -= bounds.1;
        r.bottom -= bounds.1;
    }
    list
}

/// Attaches `hwnd` behind the desktop icons (`SHELLDLL_DefView`), handling both:
/// - Windows 11 24H2+ (where `SHELLDLL_DefView` is a direct child of `Progman`)
/// - Windows 10 / Windows 11 <= 23H2 (where `SHELLDLL_DefView` is inside a top-level `WorkerW`,
///   and a sibling `WorkerW` sits directly behind it).
///
/// Returns `true` if desktop icons appear visible.
unsafe fn attach_to_desktop(hwnd: HWND, bounds: (i32, i32, i32, i32)) -> bool {
    let Ok(progman) = FindWindowW(w!("Progman"), PCWSTR::null()) else { return true };
    let mut result = 0usize;
    let _ = SendMessageTimeoutW(progman, 0x052C, WPARAM(0xD), LPARAM(0x1), SMTO_NORMAL, 1000, Some(&mut result));

    // Check Win11 24H2+ layout: SHELLDLL_DefView directly inside Progman.
    if let Ok(def_view) = FindWindowExW(Some(progman), None, w!("SHELLDLL_DefView"), PCWSTR::null()) {
        let icons_visible = IsWindowVisible(def_view).as_bool();
        if GetParent(hwnd).ok() != Some(progman) {
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
            SetWindowLongPtrW(hwnd, GWL_STYLE, ((style & !WS_POPUP.0) | WS_CHILD.0) as isize);
            let _ = SetParent(hwnd, Some(progman));
        }
        let _ = SetWindowPos(hwnd, Some(def_view), 0, 0, bounds.2, bounds.3, SWP_NOACTIVATE | SWP_SHOWWINDOW);
        return icons_visible;
    }

    // Legacy Win10 / Win11 <= 23H2 layout: locate top-level WorkerW hosting SHELLDLL_DefView,
    // then parent to the WorkerW immediately after it.
    struct Search {
        worker: HWND,
        def_view: HWND,
    }
    let mut ctx = Search { worker: HWND::default(), def_view: HWND::default() };
    unsafe extern "system" fn find_worker(top: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Search);
        if let Ok(dv) = FindWindowExW(Some(top), None, w!("SHELLDLL_DefView"), PCWSTR::null()) {
            ctx.def_view = dv;
            if let Ok(w) = FindWindowExW(None, Some(top), w!("WorkerW"), PCWSTR::null()) {
                ctx.worker = w;
            }
            return BOOL(0);
        }
        BOOL(1)
    }
    let _ = EnumWindows(Some(find_worker), LPARAM(&raw mut ctx as isize));

    let parent = if !ctx.worker.is_invalid() { ctx.worker } else { progman };
    if GetParent(hwnd).ok() != Some(parent) {
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        SetWindowLongPtrW(hwnd, GWL_STYLE, ((style & !WS_POPUP.0) | WS_CHILD.0) as isize);
        let _ = SetParent(hwnd, Some(parent));
    }
    let _ = SetWindowPos(hwnd, None, 0, 0, bounds.2, bounds.3, SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW);
    ctx.def_view.is_invalid() || IsWindowVisible(ctx.def_view).as_bool()
}

extern "system" fn live_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        if msg == WM_CMD {
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.handle_commands();
                }
            });
            return LRESULT(0);
        }
        if msg == WM_ME_EVENT {
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.handle_me_event(wparam.0 as u32, lparam.0 as usize);
                }
            });
            return LRESULT(0);
        }
        if msg == WM_DISPLAYCHANGE {
            let _ = SetTimer(Some(hwnd), RESIZE_TIMER, 250, None);
            return LRESULT(0);
        }
        if msg == WM_TIMER && wparam.0 == RESIZE_TIMER {
            let _ = KillTimer(Some(hwnd), RESIZE_TIMER);
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.resize_displays();
                }
            });
            return LRESULT(0);
        }
        if msg == WM_TIMER && wparam.0 == REATTACH_TIMER {
            let _ = KillTimer(Some(hwnd), REATTACH_TIMER);
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.reattach_zorder();
                }
            });
            return LRESULT(0);
        }
        if msg == WM_TIMER && wparam.0 == HEALTH_TIMER {
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.health_check();
                }
            });
            return LRESULT(0);
        }
        let is_taskbar = STATE.with(|s| s.borrow().as_ref().is_some_and(|st| st.taskbar_msg != 0 && msg == st.taskbar_msg));
        if is_taskbar {
            // Explorer restarted: re-attach once Progman settles.
            let _ = SetTimer(Some(hwnd), REATTACH_TIMER, 600, None);
            return LRESULT(0);
        }
        if msg == WM_DESTROY {
            PostQuitMessage(0);
            return LRESULT(0);
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_local_paths_to_file_urls() {
        assert_eq!(path_to_url(r"C:\My Videos\rain #1.mp4"), "file:///C:/My%20Videos/rain%20%231.mp4");
    }

    #[test]
    fn computes_fit_transforms() {
        // 16:9 video into 4:3 screen: Fill scales by height and crops width.
        let (sx, sy, ox, oy) = fit_transform(1920.0, 1080.0, 1200.0, 900.0, 0);
        assert!((sx - sy).abs() < 1e-4);
        assert!((sy - 900.0 / 1080.0).abs() < 1e-4);
        assert!(ox < 0.0 && oy.abs() < 1e-3);

        // Fit scales by width and letterboxes height.
        let (sx, sy, ox, oy) = fit_transform(1920.0, 1080.0, 1200.0, 900.0, 1);
        assert!((sx - sy).abs() < 1e-4);
        assert!((sx - 1200.0 / 1920.0).abs() < 1e-4);
        assert!(ox.abs() < 1e-3 && oy > 0.0);

        // Stretch fills exact axes.
        let (sx, sy, ox, oy) = fit_transform(1920.0, 1080.0, 1200.0, 900.0, 2);
        assert!((sx - 1200.0 / 1920.0).abs() < 1e-4);
        assert!((sy - 900.0 / 1080.0).abs() < 1e-4);
        assert!(ox == 0.0 && oy == 0.0);
    }

    #[test]
    fn parses_live_commands() {
        assert!(matches!(parse_cmd("pause"), Some(Cmd::Pause)));
        assert!(matches!(parse_cmd("resume"), Some(Cmd::Resume)));
        assert!(matches!(parse_cmd("fit 2"), Some(Cmd::Fit(2))));
        assert!(matches!(parse_cmd("audio 0 75"), Some(Cmd::Audio { muted: false, volume: 75 })));
        match parse_cmd(r"load 0 1 25 C:\Users\me\my loop.mp4") {
            Some(Cmd::Load { fit: 0, muted: true, volume: 25, path }) => {
                assert_eq!(path, r"C:\Users\me\my loop.mp4");
            }
            _ => panic!("expected Load"),
        }
    }
}
