//! Wallpaper changer for desktop and synced lock screen (static images, folder slideshows, and
//! hardware-accelerated live videos).
//!
//! All heavy Shell COM, WinRT, and Media Foundation work runs in short-lived copies of OpenNotch
//! (or `--wall-live` while a live video is playing), attached to our Job Object so the main
//! process stays light and clean when idle.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{SystemTime, UNIX_EPOCH};

use windows::core::{w, HSTRING, PCWSTR};
use windows::Storage::StorageFile;
use windows::System::UserProfile::LockScreen;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED,
};
use windows::Win32::System::Registry::*;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    DesktopWallpaper, FileOpenDialog, IDesktopWallpaper, IFileOpenDialog, DESKTOP_WALLPAPER_POSITION,
    DWPOS_CENTER, DWPOS_FILL, DWPOS_FIT, DWPOS_SPAN, DWPOS_STRETCH, FOS_FILEMUSTEXIST,
    FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    PostMessageW, SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETDESKWALLPAPER,
    WM_APP,
};

use crate::helper::{self, Process};
use crate::settings;

/// Posted to the main notch window when a picker, apply job, preview, or live player has news.
pub(crate) const WM_WALLPAPER: u32 = WM_APP + 59;
/// Slideshow interval timer ID (unique across all timers).
pub(crate) const WALLPAPER_TIMER: usize = 37;

/// Subprocess command-line flags.
const PICK_FILE: &str = "--wall-pick-file";
const PICK_FOLDER: &str = "--wall-pick-folder";
const APPLY: &str = "--wall-apply";
pub(crate) const LIVE: &str = "--wall-live";

/// Preview thumbnail size in Settings (16:9).
pub(crate) const PREVIEW_W: u32 = 320;
pub(crate) const PREVIEW_H: u32 = 180;

const IMAGE_EXTS: &[&str] = &["jpg", "jpeg", "png", "bmp", "webp", "gif", "heic", "avif", "jfif"];
const VIDEO_EXTS: &[&str] = &["mp4", "m4v", "mov", "wmv", "webm", "mkv", "avi"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Image,
    Video,
}

pub(crate) fn kind_of(path: &Path) -> Option<Kind> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    if IMAGE_EXTS.contains(&ext.as_str()) {
        Some(Kind::Image)
    } else if VIDEO_EXTS.contains(&ext.as_str()) {
        Some(Kind::Video)
    } else {
        None
    }
}

pub(crate) fn is_video(path: &Path) -> bool {
    kind_of(path) == Some(Kind::Video)
}

/// Supported image and video files in a folder (non-recursive), sorted by name.
pub(crate) fn scan_folder(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && kind_of(p).is_some())
        .collect();
    files.sort_by(|a, b| {
        let an = a.file_name().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
        let bn = b.file_name().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
        an.cmp(&bn)
    });
    files
}

/// Cache directory in `%APPDATA%\OpenNotch` for video poster / transcoded lock-screen frames.
fn cache_dir() -> Option<PathBuf> {
    let dir = PathBuf::from(std::env::var_os("APPDATA")?).join("OpenNotch");
    let _ = std::fs::create_dir_all(&dir);
    Some(dir)
}

pub(crate) fn poster_path() -> Option<PathBuf> {
    Some(cache_dir()?.join("wallpaper_poster.jpg"))
}

pub(crate) fn current_file_path() -> Option<PathBuf> {
    Some(cache_dir()?.join("wallpaper_current.txt"))
}

fn applied_stamp_path() -> Option<PathBuf> {
    Some(cache_dir()?.join("wallpaper_applied.txt"))
}

fn backup_path() -> Option<PathBuf> {
    Some(cache_dir()?.join("wallpaper_backup.ini"))
}

unsafe fn read_hkcu_sz(subkey: PCWSTR, name: PCWSTR) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut size = (buf.len() * 2) as u32;
    let res = RegGetValueW(
        HKEY_CURRENT_USER,
        subkey,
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

unsafe fn set_hkcu_dword(subkey: PCWSTR, name: PCWSTR, val: u32) {
    let _ = RegSetKeyValueW(
        HKEY_CURRENT_USER,
        subkey,
        name,
        REG_DWORD.0,
        Some((&raw const val).cast()),
        4,
    );
}

/// Snapshots Windows' current desktop wallpaper, style, and lock-screen Spotlight/image state
/// once before OpenNotch changes them, so everything restores cleanly on toggle-off or app exit.
pub(crate) fn backup_if_needed() {
    let Some(bp) = backup_path() else { return };
    if bp.exists() {
        return;
    }
    unsafe {
        let desktop_key = w!("Control Panel\\Desktop");
        let mut wall = read_hkcu_sz(desktop_key, w!("WallPaper")).unwrap_or_default();
        // Don't record our own cached poster as the original Windows wallpaper.
        if poster_path().is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(&wall)) {
            wall.clear();
        }
        let style = read_hkcu_sz(desktop_key, w!("WallpaperStyle")).unwrap_or_else(|| "10".into());
        let tile = read_hkcu_sz(desktop_key, w!("TileWallpaper")).unwrap_or_else(|| "0".into());
        let spotlight = spotlight_active();
        let lock_img = read_hkcu_sz(
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Lock Screen\\Creative"),
            w!("LandscapeAssetPath"),
        )
        .filter(|p| Path::new(p).is_file())
        .unwrap_or_default();

        let text = format!(
            "desktop={wall}\nstyle={style}\ntile={tile}\nspotlight={}\nlock={lock_img}\n",
            spotlight as u8
        );
        let _ = std::fs::write(bp, text);
    }
}

/// Restores Windows' original desktop wallpaper, style, and lock-screen state from backup.
/// Fast and synchronous (uses SystemParametersInfoW + registry directly so it completes cleanly
/// during app shutdown with zero UAC prompts).
pub(crate) fn restore_system() {
    let Some(bp) = backup_path() else { return };
    let Ok(text) = std::fs::read_to_string(&bp) else { return };

    let mut desktop = String::new();
    let mut style = String::from("10");
    let mut tile = String::from("0");
    let mut spotlight = false;
    let mut lock_img = String::new();

    for line in text.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        match k.trim() {
            "desktop" => desktop = v.to_string(),
            "style" => style = v.to_string(),
            "tile" => tile = v.to_string(),
            "spotlight" => spotlight = v.trim() == "1",
            "lock" => lock_img = v.to_string(),
            _ => {}
        }
    }

    unsafe {
        set_reg_sz(w!("Control Panel\\Desktop"), w!("WallpaperStyle"), &style);
        set_reg_sz(w!("Control Panel\\Desktop"), w!("TileWallpaper"), &tile);
        if !desktop.is_empty() && Path::new(&desktop).is_file() {
            let mut buf: Vec<u16> = desktop.encode_utf16().chain(std::iter::once(0)).collect();
            let _ = SystemParametersInfoW(
                SPI_SETDESKWALLPAPER,
                0,
                Some(buf.as_mut_ptr().cast()),
                SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
            );
        }
        if spotlight {
            set_hkcu_dword(
                w!("Software\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager"),
                w!("RotatingLockScreenEnabled"),
                1,
            );
        } else if !lock_img.is_empty() && Path::new(&lock_img).is_file() {
            // Restore previous lock screen image on a short-lived worker thread so the UI thread
            // never blocks or loads WinRT DLLs into the main process's STA thread.
            let img = PathBuf::from(lock_img);
            let h = std::thread::spawn(move || {
                let _ = apply_lock_screen(&img);
            });
            // Wait briefly so shutdown completes cleanly without hanging.
            let start = std::time::Instant::now();
            while !h.is_finished() && start.elapsed() < std::time::Duration::from_millis(600) {
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        }
    }

    let _ = std::fs::remove_file(bp);
    if let Some(st) = applied_stamp_path() {
        let _ = std::fs::remove_file(st);
    }
}

fn stamp_for(path: &Path, fit: usize, sync_lock: bool) -> String {
    let (len, mtime) = std::fs::metadata(path)
        .map(|m| {
            let secs = m
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_secs());
            (m.len(), secs)
        })
        .unwrap_or((0, 0));
    format!("{fit}\t{}\t{len}\t{mtime}\t{}", sync_lock as u8, path.to_string_lossy())
}

fn stamp_matches(path: &Path, fit: usize, sync_lock: bool) -> bool {
    let Some(f) = applied_stamp_path() else { return false };
    let Ok(saved) = std::fs::read_to_string(f) else { return false };
    saved.trim() == stamp_for(path, fit, sync_lock)
}

fn write_stamp(path: &Path, fit: usize, sync_lock: bool) {
    if let Some(f) = applied_stamp_path() {
        let _ = std::fs::write(f, stamp_for(path, fit, sync_lock));
    }
}

pub(crate) fn read_current_file() -> Option<PathBuf> {
    let text = std::fs::read_to_string(current_file_path()?).ok()?;
    let p = PathBuf::from(text.trim());
    p.is_file().then_some(p)
}

fn write_current_file(path: &Path) {
    if let Some(f) = current_file_path() {
        let _ = std::fs::write(f, path.to_string_lossy().as_bytes());
    }
}

fn lock_cache_path() -> Option<PathBuf> {
    Some(cache_dir()?.join("wallpaper_lock.jpg"))
}

/// Is Windows Spotlight currently enabled for the lock screen?
pub(crate) fn spotlight_active() -> bool {
    let mut val = 0u32;
    let mut size = 4u32;
    // SAFETY: reading a DWORD value from HKCU.
    let res = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\ContentDeliveryManager"),
            w!("RotatingLockScreenEnabled"),
            RRF_RT_REG_DWORD,
            None,
            Some((&raw mut val).cast()),
            Some(&mut size),
        )
    };
    res.is_ok() && val != 0
}

/// Is a Group Policy locking the lock screen image?
pub(crate) fn lock_policy_blocked() -> bool {
    let mut size = 0u32;
    // SAFETY: probing whether a REG_SZ policy exists in HKLM.
    let res = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Policies\\Microsoft\\Windows\\Personalization"),
            w!("LockScreenImage"),
            RRF_RT_REG_SZ,
            None,
            None,
            Some(&mut size),
        )
    };
    res.is_ok() && size > 2
}

// -----------------------------------------------------------------------------
// Subprocess entry point (runs in a short-lived or --wall-live copy of OpenNotch)
// -----------------------------------------------------------------------------

pub(crate) fn helping() -> bool {
    let Some(arg) = std::env::args().nth(1) else { return false };
    match arg.as_str() {
        PICK_FILE => {
            run_picker(false);
            true
        }
        PICK_FOLDER => {
            run_picker(true);
            true
        }
        APPLY => {
            run_apply_helper();
            true
        }
        LIVE => {
            crate::wallpaper_live::run();
            true
        }
        _ => false,
    }
}

/// Native Windows file/folder dialog, isolated in a short-lived subprocess so shell extensions
/// never remain loaded in the main process.
fn run_picker(folder: bool) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let picked = pick_dialog(folder);
        if let Some(path) = picked {
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "{path}");
            let _ = out.flush();
        }
        CoUninitialize();
    }
}

unsafe fn pick_dialog(folder: bool) -> Option<String> {
    let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
    let mut opts = dialog.GetOptions().ok()?;
    opts |= FOS_FORCEFILESYSTEM | FOS_NOCHANGEDIR;
    if folder {
        opts |= FOS_PICKFOLDERS;
        let _ = dialog.SetTitle(w!("Choose wallpaper folder"));
    } else {
        opts |= FOS_FILEMUSTEXIST;
        let _ = dialog.SetTitle(w!("Choose wallpaper image or video"));
        let specs = [
            COMDLG_FILTERSPEC {
                pszName: w!("Wallpapers (Images & Videos)"),
                pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.gif;*.heic;*.avif;*.mp4;*.m4v;*.mov;*.wmv;*.webm;*.mkv;*.avi"),
            },
            COMDLG_FILTERSPEC {
                pszName: w!("Images"),
                pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.webp;*.gif;*.heic;*.avif"),
            },
            COMDLG_FILTERSPEC {
                pszName: w!("Live Videos"),
                pszSpec: w!("*.mp4;*.m4v;*.mov;*.wmv;*.webm;*.mkv;*.avi"),
            },
            COMDLG_FILTERSPEC { pszName: w!("All files"), pszSpec: w!("*.*") },
        ];
        let _ = dialog.SetFileTypes(&specs);
    }
    dialog.SetOptions(opts).ok()?;
    if dialog.Show(None).is_err() {
        return None;
    }
    let item = dialog.GetResult().ok()?;
    let raw = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
    let text = raw.to_string().ok();
    CoTaskMemFree(Some(raw.0.cast()));
    text
}

/// Applies desktop wallpaper (`IDesktopWallpaper`) and/or synced lock screen (`LockScreen`),
/// extracting a video poster frame when needed. Protocol on stdin:
/// `<fit>\t<sync_lock>\t<is_video>\t<path>\n`
/// Writes a single status line to stdout: `ok\t<poster_path>` or `err\t<message>`.
fn run_apply_helper() {
    let mut line = String::new();
    if std::io::stdin().lock().read_line(&mut line).is_err() {
        return;
    }
    let parts: Vec<&str> = line.trim_end_matches(['\r', '\n']).splitn(4, '\t').collect();
    if parts.len() < 4 {
        return;
    }
    let fit: usize = parts[0].parse().unwrap_or(0);
    let sync_lock = parts[1] == "1";
    let video = parts[2] == "1";
    let src_path = PathBuf::from(parts[3]);

    let result = apply_in_helper(&src_path, fit, sync_lock, video);
    let mut out = std::io::stdout().lock();
    match result {
        Ok(image_used) => {
            let _ = writeln!(out, "ok\t{}", image_used.display());
        }
        Err(msg) => {
            let _ = writeln!(out, "err\t{}", msg.replace(['\r', '\n', '\t'], " "));
        }
    }
    let _ = out.flush();
}

fn apply_in_helper(src: &Path, fit: usize, sync_lock: bool, video: bool) -> std::result::Result<PathBuf, String> {
    if !src.exists() {
        return Err("File not found.".into());
    }
    // SAFETY: helper subprocess owns its own COM / WinRT lifetime.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    // For videos, extract a clean poster frame to use as static desktop fallback + lock screen.
    let static_image = if video {
        let poster = poster_path().ok_or_else(|| "Cannot locate cache folder.".to_string())?;
        extract_video_poster(src, &poster)?;
        poster
    } else {
        src.to_path_buf()
    };

    // 1. Desktop wallpaper (all monitors synced via IDesktopWallpaper, fallback to SystemParametersInfoW).
    apply_desktop(&static_image, fit)?;

    // 2. Synced Lock Screen via WinRT LockScreen::SetImageFileAsync (no admin required).
    if sync_lock {
        if let Err(e) = apply_lock_screen(&static_image) {
            unsafe { CoUninitialize() };
            return Err(format!("Desktop updated, but lock screen failed: {e}"));
        }
    }

    unsafe { CoUninitialize() };
    Ok(static_image)
}

fn desktop_position(fit: usize) -> DESKTOP_WALLPAPER_POSITION {
    match fit {
        0 => DWPOS_FILL,
        1 => DWPOS_FIT,
        2 => DWPOS_STRETCH,
        3 => DWPOS_CENTER,
        4 => DWPOS_SPAN,
        _ => DWPOS_FILL,
    }
}

fn apply_desktop(image: &Path, fit: usize) -> std::result::Result<(), String> {
    let path_str = image.to_string_lossy();
    let wide = HSTRING::from(path_str.as_ref());
    // SAFETY: COM initialized on this thread.
    unsafe {
        if let Ok(dw) = CoCreateInstance::<_, IDesktopWallpaper>(&DesktopWallpaper, None, CLSCTX_INPROC_SERVER) {
            let _ = dw.SetPosition(desktop_position(fit));
            // Passing null monitor ID sets the same wallpaper across all monitors (synced).
            if dw.SetWallpaper(PCWSTR::null(), &wide).is_ok() {
                return Ok(());
            }
        }
        // Fallback: legacy SystemParametersInfoW + registry style.
        let (style, tile) = match fit {
            0 => ("10", "0"), // Fill
            1 => ("6", "0"),  // Fit
            2 => ("2", "0"),  // Stretch
            3 => ("0", "0"),  // Center
            4 => ("22", "0"), // Span
            _ => ("10", "0"),
        };
        set_reg_sz(w!("Control Panel\\Desktop"), w!("WallpaperStyle"), style);
        set_reg_sz(w!("Control Panel\\Desktop"), w!("TileWallpaper"), tile);
        let mut buf: Vec<u16> = path_str.encode_utf16().chain(std::iter::once(0)).collect();
        SystemParametersInfoW(
            SPI_SETDESKWALLPAPER,
            0,
            Some(buf.as_mut_ptr().cast()),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .map_err(|e| format!("Could not set desktop wallpaper ({e})."))
    }
}

unsafe fn set_reg_sz(subkey: PCWSTR, name: PCWSTR, val: &str) {
    let mut wide: Vec<u16> = val.encode_utf16().chain(std::iter::once(0)).collect();
    let _ = RegSetKeyValueW(
        HKEY_CURRENT_USER,
        subkey,
        name,
        REG_SZ.0,
        Some(wide.as_mut_ptr().cast()),
        (wide.len() * 2) as u32,
    );
}

/// Applies a static image to the Windows Lock Screen using WinRT `LockScreen::SetImageFileAsync`.
/// Transcodes non-JPEG/PNG formats (e.g. WebP/HEIC/BMP) to a cached JPEG first for maximum compatibility.
fn apply_lock_screen(image: &Path) -> std::result::Result<(), String> {
    let ext = image.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
    let lock_file = if matches!(ext.as_str(), "jpg" | "jpeg" | "png") {
        image.to_path_buf()
    } else {
        let out = lock_cache_path().ok_or_else(|| "Cannot locate cache folder.".to_string())?;
        transcode_to_jpeg(image, &out)?;
        out
    };

    // WinRT async calls are most reliable on a clean MTA thread.
    let lock_str = lock_file.to_string_lossy().into_owned();
    std::thread::spawn(move || -> std::result::Result<(), String> {
        unsafe {
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
        }
        let res = (|| -> windows::core::Result<()> {
            let sf = StorageFile::GetFileFromPathAsync(&HSTRING::from(&lock_str))?.join()?;
            LockScreen::SetImageFileAsync(&sf)?.join()?;
            Ok(())
        })();
        unsafe {
            RoUninitialize();
        }
        res.map_err(|e| e.message())
    })
    .join()
    .map_err(|_| "Lock screen worker panicked.".to_string())?
}

/// Decodes any WIC-supported image and saves it as a high-quality JPEG.
fn transcode_to_jpeg(src: &Path, dst: &Path) -> std::result::Result<(), String> {
    unsafe {
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("WIC unavailable ({e})"))?;
        let decoder = wic
            .CreateDecoderFromFilename(&HSTRING::from(src.to_string_lossy().as_ref()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .map_err(|e| format!("Could not read image ({e})"))?;
        let frame = decoder.GetFrame(0).map_err(|e| format!("Could not decode frame ({e})"))?;
        let conv = wic.CreateFormatConverter().map_err(|e| format!("WIC converter failed ({e})"))?;
        conv.Initialize(&frame, &GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
            .map_err(|e| format!("WIC pixel conversion failed ({e})"))?;
        save_wic_jpeg(&wic, &conv.into(), dst)
    }
}

unsafe fn save_wic_jpeg(wic: &IWICImagingFactory, source: &IWICBitmapSource, dst: &Path) -> std::result::Result<(), String> {
    let mut tmp = dst.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp_path = PathBuf::from(tmp);
    let stream = wic.CreateStream().map_err(|e| format!("WIC stream failed ({e})"))?;
    stream
        .InitializeFromFilename(&HSTRING::from(tmp_path.to_string_lossy().as_ref()), GENERIC_WRITE.0)
        .map_err(|e| format!("Could not open cache file ({e})"))?;
    let encoder = wic.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null()).map_err(|e| format!("JPEG encoder failed ({e})"))?;
    encoder.Initialize(&stream, WICBitmapEncoderNoCache).map_err(|e| format!("Encoder init failed ({e})"))?;
    let mut frame = None;
    encoder.CreateNewFrame(&mut frame, std::ptr::null_mut()).map_err(|e| format!("Create frame failed ({e})"))?;
    let frame = frame.ok_or_else(|| "No encoder frame.".to_string())?;
    frame.Initialize(None).map_err(|e| format!("Frame init failed ({e})"))?;
    frame.WriteSource(source, std::ptr::null()).map_err(|e| format!("Write frame failed ({e})"))?;
    frame.Commit().map_err(|e| format!("Frame commit failed ({e})"))?;
    encoder.Commit().map_err(|e| format!("Encoder commit failed ({e})"))?;
    drop(frame);
    drop(encoder);
    drop(stream);
    std::fs::rename(&tmp_path, dst).map_err(|e| format!("Could not save image ({e})"))?;
    Ok(())
}

/// Extracts a clean poster frame from a local video using Media Foundation `IMFSourceReader`
/// and saves it as a JPEG via WIC.
fn extract_video_poster(video: &Path, dst: &Path) -> std::result::Result<(), String> {
    let video_str = video.to_string_lossy().into_owned();
    let dst_buf = dst.to_path_buf();
    // Run on a clean MTA thread so Media Foundation COM apartment matches.
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let res = extract_video_poster_inner(&video_str, &dst_buf);
        CoUninitialize();
        res
    })
    .join()
    .map_err(|_| "Poster extraction panicked.".to_string())?
}

unsafe fn extract_video_poster_inner(video: &str, dst: &Path) -> std::result::Result<(), String> {
    MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET).map_err(|e| format!("Media Foundation init failed ({e})"))?;
    let res = (|| -> std::result::Result<(), String> {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 2).map_err(|e| format!("MF attributes failed ({e})"))?;
        let attrs = attrs.ok_or_else(|| "Missing MF attributes.".to_string())?;
        let _ = attrs.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1);

        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(video), &attrs)
            .map_err(|e| format!("Could not open video ({e})"))?;

        // Request decoded 32-bit RGB frames.
        let out_type = MFCreateMediaType().map_err(|e| format!("MF media type failed ({e})"))?;
        out_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| e.message())?;
        out_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).map_err(|e| e.message())?;
        let stream_idx = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        reader
            .SetCurrentMediaType(stream_idx, None, &out_type)
            .map_err(|e| format!("Unsupported video codec ({e})"))?;

        // Read actual negotiated dimensions and stride.
        let current = reader.GetCurrentMediaType(stream_idx).map_err(|e| e.message())?;
        let size = current.GetUINT64(&MF_MT_FRAME_SIZE).map_err(|e| e.message())?;
        let w = (size >> 32) as u32;
        let h = (size & 0xFFFF_FFFF) as u32;
        if w == 0 || h == 0 {
            return Err("Video has invalid dimensions.".into());
        }
        let default_stride = current.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).unwrap_or((w * 4) as i32);

        // Grab a non-black frame (try up to 12 frames so fade-ins from black still yield a nice poster).
        let mut best: Option<Vec<u8>> = None;
        for i in 0..12 {
            let mut flags = 0u32;
            let mut sample = None;
            if reader.ReadSample(stream_idx, 0, None, Some(&mut flags), None, Some(&mut sample)).is_err() {
                break;
            }
            if (flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32) != 0 {
                break;
            }
            if let Some(sample) = sample {
                if let Ok(buf) = sample.ConvertToContiguousBuffer() {
                    let mut ptr = std::ptr::null_mut();
                    let mut len = 0u32;
                    if buf.Lock(&mut ptr, None, Some(&mut len)).is_ok() {
                        let bytes = std::slice::from_raw_parts(ptr, len as usize);
                        let mut upright = Vec::with_capacity((w * h * 4) as usize);
                        let row_bytes = (w * 4) as usize;
                        let stride = default_stride.unsigned_abs() as usize;
                        if stride >= row_bytes && bytes.len() >= stride * h as usize {
                            if default_stride >= 0 {
                                for y in 0..h as usize {
                                    upright.extend_from_slice(&bytes[y * stride..y * stride + row_bytes]);
                                }
                            } else {
                                for y in (0..h as usize).rev() {
                                    upright.extend_from_slice(&bytes[y * stride..y * stride + row_bytes]);
                                }
                            }
                            let bright = sample_brightness(&upright);
                            best = Some(upright);
                            let _ = buf.Unlock();
                            if bright > 12 || i >= 10 {
                                break;
                            }
                            continue;
                        }
                        let _ = buf.Unlock();
                    }
                }
            }
        }
        let px = best.ok_or_else(|| "Could not decode a frame from this video.".to_string())?;

        // Encode BGRA buffer to JPEG via WIC.
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
            .map_err(|e| format!("WIC unavailable ({e})"))?;
        let bmp = wic
            .CreateBitmapFromMemory(w, h, &GUID_WICPixelFormat32bppBGR, w * 4, &px)
            .map_err(|e| format!("WIC bitmap failed ({e})"))?;
        let conv = wic.CreateFormatConverter().map_err(|e| e.message())?;
        conv.Initialize(&bmp, &GUID_WICPixelFormat24bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
            .map_err(|e| e.message())?;
        save_wic_jpeg(&wic, &conv.into(), dst)
    })();
    let _ = MFShutdown();
    res
}

fn sample_brightness(bgra: &[u8]) -> u32 {
    if bgra.len() < 4 {
        return 0;
    }
    let step = (bgra.len() / 4 / 256).max(1) * 4;
    let (mut sum, mut count) = (0u64, 0u64);
    let mut i = 0;
    while i + 3 < bgra.len() {
        sum += (bgra[i] as u64 + bgra[i + 1] as u64 + bgra[i + 2] as u64) / 3;
        count += 1;
        i += step;
    }
    (sum / count.max(1)) as u32
}

// -----------------------------------------------------------------------------
// Main-process Wallpaper Manager (lightweight coordinator)
// -----------------------------------------------------------------------------

/// Decoded preview thumbnail kept only while Settings > Wallpaper is open.
pub(crate) struct Preview {
    pub(crate) key: String,
    pub(crate) w: u32,
    pub(crate) h: u32,
    pub(crate) px: Vec<u8>,
    pub(crate) id: u64,
}

enum Event {
    Picked(Option<String>),
    Applied { path: String, ok: bool, msg: String, poster: Option<String> },
    PreviewReady(Option<Preview>),
    LiveStatus(Option<String>),
}

struct LiveProc {
    process: Process,
    to: std::io::PipeWriter,
    path: String,
    fit: usize,
    muted: bool,
    volume: u32,
    paused: bool,
}

impl Drop for LiveProc {
    fn drop(&mut self) {
        let _ = writeln!(self.to, "quit");
        let _ = self.to.flush();
        // Give --wall-live a brief chance to shut down Media Foundation & destroy its window cleanly.
        unsafe {
            let _ = windows::Win32::System::Threading::WaitForSingleObject(self.process.handle(), 150);
        }
        let _ = self.process.kill();
    }
}

pub(crate) struct WallManager {
    tx: Sender<Event>,
    rx: Receiver<Event>,
    /// Currently active media file (either the single chosen file or the current slideshow item).
    pub(crate) active: Option<PathBuf>,
    /// Folder slideshow items (empty when source is a single file).
    pub(crate) items: Vec<PathBuf>,
    order: Vec<usize>,
    pos: usize,
    /// Last configured source path we synced against.
    source: String,
    last_shuffle: bool,
    pub(crate) picking: bool,
    pub(crate) applying: bool,
    pub(crate) error: Option<String>,
    pub(crate) live_notice: Option<String>,
    pub(crate) spotlight: bool,
    pub(crate) policy_locked: bool,
    pub(crate) skip_curtain: bool,
    pub(crate) preview: Option<Preview>,
    preview_loading: Option<String>,
    live: Option<LiveProc>,
    locked: bool,
    covered: bool,
    saver: bool,
}

impl WallManager {
    pub(crate) fn new() -> WallManager {
        let (tx, rx) = channel();
        WallManager {
            tx,
            rx,
            active: None,
            items: Vec::new(),
            order: Vec::new(),
            pos: 0,
            source: String::new(),
            last_shuffle: false,
            picking: false,
            applying: false,
            error: None,
            live_notice: None,
            spotlight: spotlight_active(),
            policy_locked: lock_policy_blocked(),
            skip_curtain: crate::screensaver::skip_curtain_enabled(),
            preview: None,
            preview_loading: None,
            live: None,
            locked: false,
            covered: false,
            saver: false,
        }
    }

    pub(crate) fn refresh_system_flags(&mut self) {
        self.spotlight = spotlight_active();
        self.policy_locked = lock_policy_blocked();
        self.skip_curtain = crate::screensaver::skip_curtain_enabled();
    }

    pub(crate) fn is_folder(&self) -> bool {
        !self.source.is_empty() && Path::new(&self.source).is_dir()
    }

    pub(crate) fn active_is_video(&self) -> bool {
        self.active.as_deref().is_some_and(is_video)
    }

    /// Applies Windows wallpaper & live video at app startup *before* showing the OpenNotch UI.
    /// Reuses already-applied video posters on warm starts for instant zero-flicker startup, and
    /// applies synchronously on cold/changed starts so desktop + lock screen are ready before the
    /// notch opens.
    pub(crate) fn boot(&mut self, hwnd: HWND, prefs: &settings::Wallpaper) {
        self.sync_source(prefs);
        if !prefs.on || prefs.path.trim().is_empty() {
            // If a prior session crashed with a backup still on disk, restore Windows cleanly now.
            restore_system();
            self.update_timer(hwnd, prefs);
            return;
        }
        backup_if_needed();
        // For folders, resume the previously active item if it is still in the folder.
        if !self.items.is_empty() {
            if let Some(prev) = read_current_file() {
                if let Some(item_idx) = self.items.iter().position(|p| p == &prev) {
                    if let Some(ord_pos) = self.order.iter().position(|&i| i == item_idx) {
                        self.pos = ord_pos;
                        self.active = Some(prev);
                    }
                }
            }
        }
        let Some(path) = self.active.clone() else {
            self.update_timer(hwnd, prefs);
            return;
        };
        let video = is_video(&path);
        let path_str = path.to_string_lossy().into_owned();
        write_current_file(&path);

        let already_applied = stamp_matches(&path, prefs.fit, prefs.sync_lock)
            && (!video || poster_path().is_some_and(|p| p.exists()));

        if already_applied {
            if video {
                self.start_or_update_live(hwnd, &path_str, prefs);
            }
        } else {
            // Apply synchronously before the UI appears so Windows wallpaper & lock screen are set first.
            match run_apply_subprocess(&path_str, prefs.fit, prefs.sync_lock, video) {
                Event::Applied { ok: true, .. } => {
                    self.error = None;
                    write_stamp(&path, prefs.fit, prefs.sync_lock);
                }
                Event::Applied { ok: false, msg, .. } if !msg.is_empty() => {
                    self.error = Some(msg);
                }
                _ => {}
            }
            if video {
                self.start_or_update_live(hwnd, &path_str, prefs);
            }
        }
        self.update_live_pause(prefs, self.covered, self.saver);
        self.update_timer(hwnd, prefs);
    }

    /// Reconciles runtime state, slideshow list, timer, and live player with `prefs`.
    pub(crate) fn sync(&mut self, hwnd: HWND, prefs: &settings::Wallpaper, force_apply: bool) {
        if !prefs.on || prefs.path.trim().is_empty() {
            self.stop_live();
            restore_system();
            self.error = None;
            self.live_notice = None;
            // Still scan source for Settings display if path is set.
            self.sync_source(prefs);
            self.update_timer(hwnd, prefs);
            return;
        }

        let source_changed = self.sync_source(prefs);
        if source_changed || force_apply || self.active.is_none() {
            self.apply_current(hwnd, prefs);
        } else if let Some(live) = &mut self.live {
            if live.fit != prefs.fit {
                live.fit = prefs.fit;
                let _ = writeln!(live.to, "fit {}", prefs.fit);
                let _ = live.to.flush();
            }
            if live.muted != prefs.muted || live.volume != prefs.volume {
                live.muted = prefs.muted;
                live.volume = prefs.volume;
                let _ = writeln!(live.to, "audio {} {}", prefs.muted as u8, prefs.volume);
                let _ = live.to.flush();
            }
        }
        self.update_live_pause(prefs, self.covered, self.saver);
        self.update_timer(hwnd, prefs);
    }

    fn sync_source(&mut self, prefs: &settings::Wallpaper) -> bool {
        let changed = self.source != prefs.path;
        let shuffle_changed = self.last_shuffle != prefs.shuffle;
        if !changed && !shuffle_changed {
            return false;
        }
        self.source = prefs.path.clone();
        self.last_shuffle = prefs.shuffle;
        if prefs.path.trim().is_empty() {
            self.items.clear();
            self.order.clear();
            self.pos = 0;
            self.active = None;
            return true;
        }
        let p = Path::new(&prefs.path);
        if p.is_dir() {
            let items = scan_folder(p);
            self.items = items;
            self.order = (0..self.items.len()).collect();
            if prefs.shuffle {
                shuffle_indices(&mut self.order);
            }
            self.pos = 0;
            self.active = self.order.first().and_then(|&i| self.items.get(i)).cloned();
        } else if p.is_file() {
            self.items.clear();
            self.order.clear();
            self.pos = 0;
            self.active = kind_of(p).map(|_| p.to_path_buf());
        } else {
            self.items.clear();
            self.order.clear();
            self.pos = 0;
            self.active = None;
        }
        true
    }

    pub(crate) fn update_timer(&self, hwnd: HWND, prefs: &settings::Wallpaper) {
        use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer};
        // SAFETY: standard timer calls on our own window.
        unsafe {
            let _ = KillTimer(Some(hwnd), WALLPAPER_TIMER);
            if prefs.on && self.items.len() > 1 {
                if let Some(secs) = settings::WALL_INTERVALS.get(prefs.interval).and_then(|i| i.1) {
                    let ms = secs.saturating_mul(1000).min(u32::MAX / 2);
                    SetTimer(Some(hwnd), WALLPAPER_TIMER, ms, None);
                }
            }
        }
    }

    /// Advances (or goes back) in a folder slideshow.
    pub(crate) fn step(&mut self, hwnd: HWND, prefs: &settings::Wallpaper, delta: isize) {
        if self.items.is_empty() {
            return;
        }
        if self.order.len() != self.items.len() {
            self.order = (0..self.items.len()).collect();
            if prefs.shuffle {
                shuffle_indices(&mut self.order);
            }
        }
        let len = self.order.len() as isize;
        let next = (self.pos as isize + delta).rem_euclid(len) as usize;
        if next == 0 && delta > 0 && prefs.shuffle && self.order.len() > 2 {
            shuffle_indices(&mut self.order);
        }
        self.pos = next;
        self.active = self.order.get(self.pos).and_then(|&i| self.items.get(i)).cloned();
        if prefs.on {
            self.apply_current(hwnd, prefs);
            self.update_timer(hwnd, prefs);
        } else {
            self.preview = None;
            self.preview_loading = None;
        }
    }

    /// Applies the active wallpaper (static image or live video + synced lock screen).
    pub(crate) fn apply_current(&mut self, hwnd: HWND, prefs: &settings::Wallpaper) {
        let Some(path) = self.active.clone() else {
            self.stop_live();
            if !prefs.path.is_empty() {
                self.error = Some(if Path::new(&prefs.path).is_dir() {
                    "No supported images or videos found in this folder.".into()
                } else {
                    "File not found or unsupported format.".into()
                });
            }
            return;
        };
        let video = is_video(&path);
        let path_str = path.to_string_lossy().into_owned();
        backup_if_needed();
        write_current_file(&path);
        self.applying = true;
        self.error = None;

        // For static images, stop any live player immediately.
        // For live videos, let --wall-apply finish setting the static poster & lock screen FIRST
        // (so Explorer's IDesktopWallpaper fade transition cannot bury our live window), then
        // start/load --wall-live in Event::Applied!
        if !video {
            self.stop_live();
            self.live_notice = None;
        }

        // Run static desktop (+ poster extraction if video) + lock screen sync in a short-lived helper.
        let tx = self.tx.clone();
        let raw_hwnd = hwnd.0 as isize;
        let fit = prefs.fit;
        let sync_lock = prefs.sync_lock;
        std::thread::spawn(move || {
            let ev = run_apply_subprocess(&path_str, fit, sync_lock, video);
            let _ = tx.send(ev);
            unsafe {
                let _ = PostMessageW(Some(HWND(raw_hwnd as *mut _)), WM_WALLPAPER, WPARAM(0), LPARAM(0));
            }
        });
    }

    fn start_or_update_live(&mut self, hwnd: HWND, path: &str, prefs: &settings::Wallpaper) {
        if let Some(live) = &mut self.live {
            live.path = path.to_string();
            live.fit = prefs.fit;
            live.muted = prefs.muted;
            live.volume = prefs.volume;
            let cmd = format!("load {} {} {} {}\n", prefs.fit, prefs.muted as u8, prefs.volume, path);
            if live.to.write_all(cmd.as_bytes()).and_then(|_| live.to.flush()).is_ok() {
                return;
            }
            self.live = None;
        }

        let Some((process, mut to, from)) = helper::copy_of_us(LIVE) else {
            self.live_notice = Some("Could not start live wallpaper player.".into());
            return;
        };
        let cmd = format!("load {} {} {} {}\n", prefs.fit, prefs.muted as u8, prefs.volume, path);
        let _ = to.write_all(cmd.as_bytes()).and_then(|_| to.flush());

        let tx = self.tx.clone();
        let raw_hwnd = hwnd.0 as isize;
        std::thread::spawn(move || {
            for line in BufReader::new(from).lines().map_while(std::result::Result::ok) {
                let notice = if line == "no-icons" {
                    Some("Desktop icons are hidden; Windows 11 24H2 may hide live wallpapers behind the desktop.".into())
                } else if let Some(err) = line.strip_prefix("error ") {
                    Some(err.to_string())
                } else if line == "playing" || line == "attached" {
                    None
                } else {
                    continue;
                };
                let _ = tx.send(Event::LiveStatus(notice));
                unsafe {
                    let _ = PostMessageW(Some(HWND(raw_hwnd as *mut _)), WM_WALLPAPER, WPARAM(0), LPARAM(0));
                }
            }
        });

        self.live = Some(LiveProc {
            process,
            to,
            path: path.to_string(),
            fit: prefs.fit,
            muted: prefs.muted,
            volume: prefs.volume,
            paused: false,
        });
    }

    pub(crate) fn stop_live(&mut self) {
        self.live = None;
    }

    pub(crate) fn update_live_pause(&mut self, prefs: &settings::Wallpaper, covered: bool, saver: bool) {
        self.covered = covered;
        self.saver = saver;
        let should_pause = self.locked
            || (prefs.pause_covered && covered)
            || (prefs.pause_saver && saver);
        if let Some(live) = &mut self.live {
            if live.paused != should_pause {
                live.paused = should_pause;
                let _ = writeln!(live.to, "{}", if should_pause { "pause" } else { "resume" });
                let _ = live.to.flush();
            }
        }
    }

    pub(crate) fn update_live_fit(&mut self, prefs: &settings::Wallpaper) {
        if let Some(live) = &mut self.live {
            live.fit = prefs.fit;
            let _ = writeln!(live.to, "fit {}", prefs.fit);
            let _ = live.to.flush();
        }
    }

    pub(crate) fn update_live_audio(&mut self, prefs: &settings::Wallpaper) {
        if let Some(live) = &mut self.live {
            live.muted = prefs.muted;
            live.volume = prefs.volume;
            let _ = writeln!(live.to, "audio {} {}", prefs.muted as u8, prefs.volume);
            let _ = live.to.flush();
        }
    }

    pub(crate) fn on_lock(&mut self, prefs: &settings::Wallpaper) {
        self.locked = true;
        self.update_live_pause(prefs, self.covered, self.saver);
    }

    pub(crate) fn on_unlock(&mut self, hwnd: HWND, prefs: &settings::Wallpaper) {
        self.locked = false;
        if prefs.on && prefs.on_unlock && self.items.len() > 1 {
            self.step(hwnd, prefs, 1);
        } else if prefs.on && self.active_is_video() {
            // Recreate --wall-live cleanly on the unlocked desktop session so D3D11/DComp
            // swapchains never stay frozen after a Winlogon secure-desktop switch.
            self.restart_live(hwnd, prefs);
        } else {
            self.update_live_pause(prefs, self.covered, self.saver);
        }
    }

    pub(crate) fn restart_live(&mut self, hwnd: HWND, prefs: &settings::Wallpaper) {
        if !prefs.on {
            return;
        }
        let Some(path) = self.active.clone() else { return };
        if !is_video(&path) {
            return;
        }
        let path_str = path.to_string_lossy().into_owned();
        self.stop_live();
        self.start_or_update_live(hwnd, &path_str, prefs);
        self.update_live_pause(prefs, self.covered, self.saver);
    }

    pub(crate) fn on_display_change(&mut self) {
        if let Some(live) = &mut self.live {
            let _ = writeln!(live.to, "resize");
            let _ = live.to.flush();
        }
    }

    /// Opens the native file or folder picker in an isolated subprocess.
    pub(crate) fn pick(&mut self, hwnd: HWND, folder: bool) {
        if self.picking {
            return;
        }
        self.picking = true;
        let tx = self.tx.clone();
        let raw_hwnd = hwnd.0 as isize;
        let flag = if folder { PICK_FOLDER } else { PICK_FILE };
        std::thread::spawn(move || {
            let picked = helper::copy_of_us(flag).and_then(|(mut proc, _to, from)| {
                let mut line = String::new();
                let _ = BufReader::new(from).read_line(&mut line);
                let _ = proc.kill();
                let trimmed = line.trim().to_string();
                (!trimmed.is_empty()).then_some(trimmed)
            });
            let _ = tx.send(Event::Picked(picked));
            unsafe {
                let _ = PostMessageW(Some(HWND(raw_hwnd as *mut _)), WM_WALLPAPER, WPARAM(0), LPARAM(0));
            }
        });
    }

    /// Loads a 320x180 preview thumbnail lazily on a background thread (only while Settings is open).
    pub(crate) fn ensure_preview(&mut self, hwnd: HWND) {
        let Some(active) = self.active.as_ref() else {
            self.preview = None;
            self.preview_loading = None;
            return;
        };
        let key = active.to_string_lossy().into_owned();
        if self.preview.as_ref().is_some_and(|p| p.key == key) || self.preview_loading.as_deref() == Some(key.as_str()) {
            return;
        }
        let img_path = if is_video(active) {
            let Some(poster) = poster_path().filter(|p| p.exists()) else { return };
            poster
        } else {
            active.clone()
        };
        self.preview_loading = Some(key.clone());
        let tx = self.tx.clone();
        let raw_hwnd = hwnd.0 as isize;
        std::thread::spawn(move || {
            let prev = decode_preview(&img_path, key);
            let _ = tx.send(Event::PreviewReady(prev));
            unsafe {
                let _ = PostMessageW(Some(HWND(raw_hwnd as *mut _)), WM_WALLPAPER, WPARAM(0), LPARAM(0));
            }
        });
    }

    pub(crate) fn drop_preview(&mut self) {
        self.preview = None;
        self.preview_loading = None;
    }

    /// Drains worker messages. Returns `true` if `prefs` changed (and needs saving).
    pub(crate) fn drain(&mut self, hwnd: HWND, prefs: &mut settings::Wallpaper) -> bool {
        let mut prefs_changed = false;
        while let Ok(ev) = self.rx.try_recv() {
            match ev {
                Event::Picked(picked) => {
                    self.picking = false;
                    if let Some(path) = picked {
                        prefs.path = path;
                        prefs.on = true;
                        prefs_changed = true;
                        self.preview = None;
                        self.preview_loading = None;
                        self.sync(hwnd, prefs, true);
                    }
                }
                Event::Applied { path, ok, msg, poster } => {
                    self.applying = false;
                    if self.active.as_ref().is_some_and(|a| a.to_string_lossy() == path) {
                        if ok {
                            self.error = None;
                            write_stamp(Path::new(&path), prefs.fit, prefs.sync_lock);
                            if poster.is_some() {
                                self.preview = None;
                                self.preview_loading = None;
                            }
                        } else if !msg.is_empty() {
                            self.error = Some(msg);
                        }
                        // Now that IDesktopWallpaper::SetWallpaper has finished, start or load
                        // the live video player cleanly on top of the static poster.
                        if prefs.on && self.active_is_video() {
                            self.start_or_update_live(hwnd, &path, prefs);
                            self.update_live_pause(prefs, self.covered, self.saver);
                        }
                    } else if !ok && !msg.is_empty() {
                        self.error = Some(msg);
                    }
                }
                Event::PreviewReady(prev) => {
                    self.preview_loading = None;
                    if let Some(p) = prev {
                        if self.active.as_ref().is_some_and(|a| a.to_string_lossy() == p.key) {
                            self.preview = Some(p);
                        }
                    }
                }
                Event::LiveStatus(notice) => {
                    self.live_notice = notice;
                }
            }
        }
        prefs_changed
    }

    /// Short display label of the currently active file.
    pub(crate) fn active_name(&self) -> String {
        self.active
            .as_ref()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .unwrap_or("None")
            .to_string()
    }
}

fn run_apply_subprocess(path: &str, fit: usize, sync_lock: bool, video: bool) -> Event {
    let Some((mut proc, mut to, from)) = helper::copy_of_us(APPLY) else {
        return Event::Applied { path: path.into(), ok: false, msg: "Could not start wallpaper helper.".into(), poster: None };
    };
    let req = format!("{fit}\t{}\t{}\t{path}\n", sync_lock as u8, video as u8);
    if to.write_all(req.as_bytes()).and_then(|_| to.flush()).is_err() {
        let _ = proc.kill();
        return Event::Applied { path: path.into(), ok: false, msg: "Could not send wallpaper request.".into(), poster: None };
    }
    drop(to);
    let mut line = String::new();
    let _ = BufReader::new(from).read_line(&mut line);
    let _ = proc.kill();
    let line = line.trim_end_matches(['\r', '\n']);
    if let Some(poster) = line.strip_prefix("ok\t") {
        Event::Applied { path: path.into(), ok: true, msg: String::new(), poster: Some(poster.to_string()) }
    } else if let Some(err) = line.strip_prefix("err\t") {
        Event::Applied { path: path.into(), ok: false, msg: err.to_string(), poster: None }
    } else {
        Event::Applied { path: path.into(), ok: false, msg: "Wallpaper helper did not respond.".into(), poster: None }
    }
}

fn decode_preview(image: &Path, key: String) -> Option<Preview> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let res = (|| -> Option<Preview> {
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
            let frame = wic
                .CreateDecoderFromFilename(&HSTRING::from(image.to_string_lossy().as_ref()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
                .ok()?
                .GetFrame(0)
                .ok()?;
            let (mut fw, mut fh) = (0, 0);
            frame.GetSize(&mut fw, &mut fh).ok()?;
            let [w, h, fw, fh] = [PREVIEW_W, PREVIEW_H, fw.max(1), fh.max(1)].map(u64::from);
            // Cover crop into 320x180.
            let (tw, th) = if w * fh >= h * fw {
                (w, (fh * w / fw).clamp(h, 8 * h))
            } else {
                ((fw * h / fh).clamp(w, 8 * w), h)
            };
            let scaler = wic.CreateBitmapScaler().ok()?;
            scaler.Initialize(&frame, tw as u32, th as u32, WICBitmapInterpolationModeFant).ok()?;
            let clipper = wic.CreateBitmapClipper().ok()?;
            clipper
                .Initialize(&scaler, &WICRect { X: (tw - w) as i32 / 2, Y: (th - h) as i32 / 2, Width: w as i32, Height: h as i32 })
                .ok()?;
            let conv = wic.CreateFormatConverter().ok()?;
            conv.Initialize(&clipper, &GUID_WICPixelFormat32bppBGR, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
            let mut px = vec![0u8; (PREVIEW_W * PREVIEW_H * 4) as usize];
            conv.CopyPixels(std::ptr::null(), PREVIEW_W * 4, &mut px).ok()?;
            Some(Preview { key, w: PREVIEW_W, h: PREVIEW_H, px, id: NEXT.fetch_add(1, Ordering::Relaxed) })
        })();
        CoUninitialize();
        res
    }
}

/// Simple Fisher-Yates shuffle seeded from current time (no external crate needed).
fn shuffle_indices(list: &mut [usize]) {
    if list.len() < 2 {
        return;
    }
    let mut state = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E37_79B9_7F4A_7C15)
        ^ 0xA076_1D64_78BD_642F;
    for i in (1..list.len()).rev() {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let j = ((state >> 33) as usize) % (i + 1);
        list.swap(i, j);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_images_and_videos() {
        assert_eq!(kind_of(Path::new("photo.JPG")), Some(Kind::Image));
        assert_eq!(kind_of(Path::new("art.webp")), Some(Kind::Image));
        assert_eq!(kind_of(Path::new("loop.mp4")), Some(Kind::Video));
        assert_eq!(kind_of(Path::new("scene.WEBM")), Some(Kind::Video));
        assert_eq!(kind_of(Path::new("notes.txt")), None);
        assert_eq!(kind_of(Path::new("no_ext")), None);
    }

    #[test]
    fn settings_round_trip() {
        let mut prefs = settings::Prefs::default();
        prefs.wall = settings::Wallpaper {
            on: true,
            path: r"C:\Users\me\Pictures\My Wallpapers\city night.mp4".into(),
            fit: 1,
            sync_lock: false,
            interval: 4,
            shuffle: true,
            on_unlock: true,
            pause_covered: false,
            pause_saver: false,
            muted: false,
            volume: 60,
        };
        let raw = format!(
            "wall_on=1\nwall_path={}\nwall_fit=1\nwall_lock=0\nwall_every=4\nwall_shuffle=1\nwall_unlock=1\nwall_pause_covered=0\nwall_pause_saver=0\nwall_muted=0\nwall_vol=60\n",
            prefs.wall.path
        );
        let parsed = settings::Prefs::parse(&raw);
        assert_eq!(parsed.wall, prefs.wall);
    }
}
