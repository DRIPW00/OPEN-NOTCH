//! "Downloaded" pop-up: watches the Downloads folder and tells the notch when a finished file
//! appears there. Browsers write to a temporary name (.crdownload, .part…) and rename it at
//! the end, so a new name that isn't one of those, or that was one, is a finished download.
//!
//! One thread, blocked in ReadDirectoryChangesW: no polling, nothing runs while idle.

use std::time::Duration;

use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted when a download finished; LPARAM = Box<String> with the file's name (take it back
/// with `Box::from_raw`).
pub const WM_DOWNLOAD: u32 = WM_APP + 17;

/// Names browsers and download tools use while a file is still coming in.
const PARTIAL: [&str; 7] = [".crdownload", ".part", ".partial", ".download", ".opdownload", ".tmp", ".!ut"];

/// True for a name that is a finished file, not a browser's half-downloaded one.
pub(crate) fn finished(name: &str) -> bool {
    let low = name.to_lowercase();
    !name.is_empty()
        && !name.contains('\\') // something inside a subfolder
        && !name.starts_with(['.', '~'])
        && !low.starts_with("unconfirmed ") // Chrome/Edge before you keep the file
        && !PARTIAL.iter().any(|ext| low.ends_with(ext))
}

/// Is `name` new, by what Windows says happened? A file under another name only if it was still
/// coming in under the `old` one: "film.mkv.part", or "film.mkv.!qB" becoming "film.mkv".
fn arrived(action: FILE_ACTION, name: &str, old: &mut String) -> bool {
    match action {
        FILE_ACTION_RENAMED_OLD_NAME => {
            *old = name.to_string();
            false
        }
        FILE_ACTION_RENAMED_NEW_NAME => {
            let old = std::mem::take(old);
            finished(name) && (!finished(&old) || old.starts_with(name))
        }
        FILE_ACTION_ADDED => finished(name),
        _ => false,
    }
}

/// Start watching (call once).
pub fn watch(notify: HWND) {
    let notify = notify.0 as isize;
    std::thread::spawn(move || unsafe { run(notify) });
}

unsafe fn run(notify: isize) {
    let Some(dir) = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok().and_then(|p| crate::audio::take_string(p)) else { return };
    let wide: Vec<u16> = dir.encode_utf16().chain([0]).collect();
    let Ok(handle) = CreateFileW(
        PCWSTR(wide.as_ptr()),
        FILE_LIST_DIRECTORY.0,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
        None,
        OPEN_EXISTING,
        FILE_FLAG_BACKUP_SEMANTICS,
        None,
    ) else {
        return;
    };
    // DWORD-aligned, as ReadDirectoryChangesW needs.
    let mut buf = vec![0u32; 4096];
    let mut old = String::new();
    loop {
        let mut got = 0u32;
        let ok = ReadDirectoryChangesW(handle, buf.as_mut_ptr() as *mut _, (buf.len() * 4) as u32, false, FILE_NOTIFY_CHANGE_FILE_NAME, Some(&mut got), None, None);
        if ok.is_err() {
            break;
        }
        if got == 0 {
            continue; // too many changes at once: the buffer overflowed, nothing to read
        }
        let mut names = Vec::new();
        let mut at = 0usize;
        loop {
            let info = &*((buf.as_ptr() as *const u8).add(at) as *const FILE_NOTIFY_INFORMATION);
            let name = String::from_utf16_lossy(std::slice::from_raw_parts(info.FileName.as_ptr(), info.FileNameLength as usize / 2));
            if arrived(info.Action, &name, &mut old) {
                names.push(name);
            }
            if info.NextEntryOffset == 0 {
                break;
            }
            at += info.NextEntryOffset as usize;
        }
        if names.is_empty() {
            continue;
        }
        // Firefox makes an empty placeholder under the final name when a download starts:
        // give real files a moment, then skip anything still empty or gone.
        std::thread::sleep(Duration::from_millis(500));
        for name in names {
            let full = format!("{dir}\\{name}");
            if std::fs::metadata(&full).is_ok_and(|m| m.is_file() && m.len() > 0) {
                let boxed = Box::into_raw(Box::new(name));
                if PostMessageW(Some(HWND(notify as *mut _)), WM_DOWNLOAD, WPARAM(0), LPARAM(boxed as isize)).is_err() {
                    drop(Box::from_raw(boxed));
                }
            }
        }
    }
    let _ = CloseHandle(handle);
}

#[cfg(test)]
#[path = "tests/downloads.rs"]
mod tests;
