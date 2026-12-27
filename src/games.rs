//! Is the full-screen app in front a game? Over a video or a presentation our keys and pop-ups
//! go on working; in a game everything stays Windows', and we have no keyboard hook at all.

use std::sync::{Condvar, Mutex};

use windows::core::HSTRING;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};

/// Game mode: something is full screen and nothing of ours shows (`App::update_rest`).
static RESTS: (Mutex<bool>, Condvar) = (Mutex::new(false), Condvar::new());

pub(crate) fn rest(on: bool) {
    if let Ok(mut rests) = RESTS.0.lock() {
        *rests = on;
    }
    RESTS.1.notify_all();
}

pub(crate) fn resting() -> bool {
    RESTS.0.lock().is_ok_and(|r| *r)
}

/// For a thread that looks at something again and again: wait here until game mode is over.
pub(crate) fn wait() {
    if let Ok(rests) = RESTS.0.lock() {
        drop(RESTS.1.wait_while(rests, |r| *r));
    }
}

/// Windows' own list of games it has seen running.
const SEEN: &str = "System\\GameConfigStore\\Children";
/// Where shops put them.
const FOLDERS: [&str; 9] = ["\\steamapps\\common\\", "\\riot games\\", "\\epic games\\", "\\xboxgames\\", "\\ea games\\", "\\origin games\\", "\\ubisoft game launcher\\games\\", "\\gog galaxy\\games\\", "\\battle.net\\"];

/// By where its program is.
fn in_a_shop(path: &str) -> bool {
    let path = path.to_lowercase();
    FOLDERS.iter().any(|f| path.contains(f))
}

unsafe fn seen_by_windows(path: &str) -> bool {
    let mut root = HKEY::default();
    if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(SEEN), None, KEY_READ, &mut root).is_err() {
        return false;
    }
    let mut found = false;
    for i in 0..2000 {
        let mut name = [0u16; 128];
        let mut n = name.len() as u32;
        if RegEnumKeyExW(root, i, Some(windows::core::PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
            break;
        }
        let (mut exe, mut size) = ([0u16; 600], 1200);
        if RegGetValueW(root, windows::core::PCWSTR(name.as_ptr()), windows::core::w!("MatchedExeFullPath"), RRF_RT_REG_SZ, None, Some(exe.as_mut_ptr().cast()), Some(&mut size)).is_ok() {
            let exe = String::from_utf16_lossy(exe.split(|c| *c == 0).next().unwrap_or_default());
            if exe.eq_ignore_ascii_case(path) {
                found = true;
                break;
            }
        }
    }
    let _ = RegCloseKey(root);
    found
}

/// Is that program one, by where it is or by what Windows has seen?
pub(crate) fn known(path: &str) -> bool {
    // SAFETY: reads the registry.
    !path.is_empty() && (in_a_shop(path) || unsafe { seen_by_windows(path) })
}

/// `path`: the program in front, as far as it can be told.
pub(crate) fn is_game(path: Option<&str>) -> bool {
    // SAFETY: asks Windows, and reads the registry.
    unsafe {
        // A game that has the whole screen to itself, rather than a window as large as it.
        SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN) || path.is_some_and(|p| in_a_shop(p) || seen_by_windows(p))
    }
}

#[cfg(test)]
#[path = "tests/games.rs"]
mod tests;
