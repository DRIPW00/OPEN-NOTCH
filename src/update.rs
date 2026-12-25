//! A newer OpenNotch, when you ask for it (Settings > About): the version out now and its
//! SHA-256 come from release/latest.txt in the repository; the program itself is checked against
//! that before it takes this one's place. Nothing is looked up unless you click. Setup gets
//! earlier versions the same way, checked against the list built into it (versions.txt).

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use windows::Win32::Foundation::*;
use windows::Win32::Security::Cryptography::{BCryptHash, BCRYPT_SHA256_ALG_HANDLE};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted to the notch when `state` changes.
pub const WM_UPDATE: u32 = WM_APP + 22;

const HOST: &str = "github.com";
/// Files as they were at a tag, or are on main.
const RAW: &str = "/DRIPW00/OPEN-NOTCH/raw";
/// No version is anywhere near this large.
const MOST: usize = 64 << 20;

/// A version that's out, and what its program must add up to.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Release {
    pub(crate) version: String,
    hash: [u8; 32],
    /// The program's name then, as it goes in an address.
    file: String,
}

/// Every version before this one, newest first.
pub(crate) fn earlier() -> Vec<Release> {
    include_str!("versions.txt").lines().filter_map(read).collect()
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum State {
    Idle,
    Looking,
    Latest,
    Found(Release),
    /// Per cent.
    Loading(u32),
    /// The new one is in place: it starts as this one ends.
    Swapped,
    Failed(&'static str),
}

static STATE: Mutex<State> = Mutex::new(State::Idle);

/// Which published version a program is.
pub(crate) fn published(bytes: &[u8]) -> Option<String> {
    /// On GitHub for a day, between two versions.
    const UNLISTED: &str = "V-R1.03 550866e8854b1a3de23e3d151eebc315db2f6f42a4e11d0335a0d6b5f17b7d41";
    let hash = sha256(bytes)?;
    earlier().into_iter().chain(read(UNLISTED)).find(|r| r.hash == hash).map(|r| r.version)
}

pub(crate) fn state() -> State {
    STATE.lock().map_or(State::Idle, |s| s.clone())
}

/// What Settings says about it, and what its button does now, if anything.
pub(crate) fn words(state: &State) -> (String, Option<&'static str>) {
    match state {
        State::Idle => ("Asks GitHub, only when you click".into(), Some("Check for updates")),
        State::Looking => ("Looking…".into(), None),
        State::Latest => ("You have the latest version".into(), Some("Check again")),
        State::Found(r) => (format!("{} is out", r.version), Some("Update and restart")),
        State::Loading(done) => (format!("Downloading, {done}%"), None),
        State::Swapped => ("Restarting…".into(), None),
        State::Failed(why) => (why.to_string(), Some("Try again")),
    }
}

/// The button: look for a newer version, or get the one found.
pub(crate) fn click(notify: HWND) {
    let notify = notify.0 as isize;
    let tell = move |state: State| {
        let new = STATE.lock().is_ok_and(|mut s| std::mem::replace(&mut *s, state.clone()) != state);
        if new {
            // SAFETY: a plain message; a window that's gone just fails.
            let _ = unsafe { PostMessageW(Some(HWND(notify as *mut _)), WM_UPDATE, WPARAM(0), LPARAM(0)) };
        }
    };
    match state() {
        State::Looking | State::Loading(_) | State::Swapped => {}
        State::Found(release) => {
            tell(State::Loading(0));
            std::thread::spawn(move || tell(get(&release, &|done| tell(State::Loading(done))).map_or_else(State::Failed, |_| State::Swapped)));
        }
        _ => {
            tell(State::Looking);
            std::thread::spawn(move || tell(look()));
        }
    }
}

fn look() -> State {
    match crate::claude::https("GET", HOST, &format!("{RAW}/main/release/latest.txt"), "", "") {
        Some((200, text)) => match read(&text) {
            Some(r) if newer(&r.version, crate::ABOUT_VERSION) => State::Found(r),
            Some(_) => State::Latest,
            None => State::Failed("GitHub's answer made no sense"),
        },
        Some(_) => State::Failed("Nothing about updates there right now"),
        None => State::Failed("Couldn't reach GitHub"),
    }
}

/// "V-R1.08 <SHA-256>", and the file's name if it had another.
fn read(text: &str) -> Option<Release> {
    let mut words = text.split_whitespace();
    let (version, hex) = (words.next()?, words.next()?);
    numbers(version)?;
    let mut hash = [0; 32];
    if hex.len() != 64 || !hex.is_ascii() {
        return None;
    }
    for (i, b) in hash.iter_mut().enumerate() {
        *b = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
    }
    let file = words.next().unwrap_or("OpenNotch.exe");
    let plain = file.ends_with(".exe") && file.bytes().all(|b| b.is_ascii_alphanumeric() || b"%.".contains(&b)) && !file.contains("..");
    plain.then(|| Release { version: version.to_string(), hash, file: file.to_string() })
}

/// "V-R1.08" is 1, 8. Only that shape: it goes into the download's address.
fn numbers(version: &str) -> Option<Vec<u32>> {
    let digits = |n: &str| n.bytes().all(|b| b.is_ascii_digit()).then(|| n.parse().ok())?;
    version.strip_prefix("V-R")?.split('.').map(digits).collect()
}

fn newer(there: &str, here: &str) -> bool {
    numbers(there) > numbers(here)
}

fn sha256(bytes: &[u8]) -> Option<[u8; 32]> {
    let mut hash = [0; 32];
    // SAFETY: Windows is given both buffers' lengths.
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut hash) }.is_ok().then_some(hash)
}

/// Download it, check it, and put it in this one's place.
fn get(release: &Release, tell: &dyn Fn(u32)) -> Result<(), &'static str> {
    let bytes = download(release, tell)?;
    std::env::current_exe().and_then(|exe| swap(&exe, &bytes)).map_err(|_| "Can't write to OpenNotch's folder")
}

/// That version's program, if it's the one that was published. `tell` hears per cent.
pub(crate) fn download(release: &Release, tell: &dyn Fn(u32)) -> Result<Vec<u8>, &'static str> {
    let path = format!("{RAW}/{}/release/{}", release.version, release.file);
    let (status, bytes, _) = crate::claude::https_bytes("GET", HOST, &path, "", "", MOST, &mut |done, of| tell((done as u64 * 100).checked_div(of as u64).unwrap_or(0).min(100) as u32)).ok_or("The download stopped. Nothing has changed")?;
    if status != 200 {
        return Err("Couldn't download it. Nothing has changed");
    }
    if sha256(&bytes) != Some(release.hash) {
        return Err("The download was damaged. Nothing has changed");
    }
    Ok(bytes)
}

fn beside(exe: &Path, end: &str) -> PathBuf {
    let mut p = exe.as_os_str().to_owned();
    p.push(end);
    p.into()
}

/// Put `bytes` in `exe`'s place. It may be running: Windows lets it be renamed, not replaced.
/// If anything fails, the one that was there stays.
pub(crate) fn swap(exe: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let (new, old) = (beside(exe, ".new"), beside(exe, ".old"));
    let done = std::fs::File::create(&new).and_then(|mut f| f.write_all(bytes).and_then(|_| f.sync_all())).and_then(|_| {
        let _ = std::fs::remove_file(&old);
        let was = exe.exists();
        if was {
            std::fs::rename(exe, &old)?;
        }
        std::fs::rename(&new, exe).inspect_err(|_| {
            if was {
                let _ = std::fs::rename(&old, exe);
            }
        })
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    done
}

/// Remove the version before this one, once it has ended.
pub(crate) fn tidy() {
    let Ok(old) = std::env::current_exe().map(|exe| beside(&exe, ".old")) else { return };
    if old.exists() {
        std::thread::spawn(move || {
            for _ in 0..10 {
                if std::fs::remove_file(&old).is_ok() {
                    return;
                }
                std::thread::sleep(std::time::Duration::from_secs(1));
            }
        });
    }
}

/// This one has ended and let go of everything: start the new one, if it was updated.
pub(crate) fn restart() {
    if state() == State::Swapped {
        let _ = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).spawn());
    }
}

#[cfg(test)]
#[path = "tests/update.rs"]
mod tests;
