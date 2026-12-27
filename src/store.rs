//! What OpenNotch keeps for you beside settings.ini: tasks, pinned copies, window layouts, screen
//! time. Encrypted by Windows for your account, so another one on this PC can't read them.

use std::path::{Path, PathBuf};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB};

use crate::settings;

pub(crate) const TASKS: &str = "tasks.dat";
pub(crate) const PINS: &str = "pins.dat";
pub(crate) const LAYOUTS: &str = "layouts.dat";
pub(crate) const TIMES: &str = "screentime.dat";
/// Which apps there are, and how much you use them (often.rs).
pub(crate) const APPS: &str = "apps.dat";
/// All of them, for setup to take away.
pub(crate) const ALL: [&str; 5] = [TASKS, PINS, LAYOUTS, TIMES, APPS];

fn path(name: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("APPDATA")?).join("OpenNotch").join(name))
}

/// `seal`: encrypt; else the way back. None if Windows can't, as with another account's.
fn turn(bytes: &[u8], seal: bool) -> Option<Vec<u8>> {
    let from = CRYPT_INTEGER_BLOB { cbData: u32::try_from(bytes.len()).ok()?, pbData: bytes.as_ptr().cast_mut() };
    let mut to = CRYPT_INTEGER_BLOB::default();
    // SAFETY: Windows reads `from` and hands over memory of its own, copied and given back.
    unsafe {
        if seal {
            CryptProtectData(&from, PCWSTR::null(), None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to).ok()?;
        } else {
            CryptUnprotectData(&from, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut to).ok()?;
        }
        let out = std::slice::from_raw_parts(to.pbData, to.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(to.pbData.cast())));
        Some(out)
    }
}

pub(crate) fn read(name: &str) -> Option<Vec<u8>> {
    read_at(&path(name)?)
}

fn read_at(path: &Path) -> Option<Vec<u8>> {
    let open = turn(&settings::read_file(path)?, false);
    if open.is_none() {
        settings::unread(path);
    }
    open
}

pub(crate) fn read_text(name: &str) -> String {
    read(name).and_then(|b| String::from_utf8(b).ok()).unwrap_or_default()
}

/// Nothing to keep: no file either.
pub(crate) fn write(name: &str, bytes: &[u8]) {
    if let Some(path) = path(name) {
        write_at(&path, bytes);
    }
}

fn write_at(path: &Path, bytes: &[u8]) {
    if bytes.is_empty() {
        if settings::put_aside(path) {
            let _ = std::fs::remove_file(path);
        }
        return;
    }
    if let (Some(folder), Some(sealed)) = (path.parent(), turn(bytes, true)) {
        let _ = std::fs::create_dir_all(folder);
        let _ = settings::replace_file(path, sealed);
    }
}

#[cfg(test)]
#[path = "tests/store.rs"]
mod tests;
