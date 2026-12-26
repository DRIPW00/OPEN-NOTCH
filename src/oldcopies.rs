//! Copies of OpenNotch from before it had a setup: people downloaded the whole project from GitHub
//! and ran the program inside it. Setup finds them and, if asked to, puts them in the Recycle Bin.
//!
//! A program is one of them only if its SHA-256 is that of a version we published, and it takes
//! its folder along only if that's the downloaded project and nothing else. Somebody's own clone
//! of it (it has a .git) is never touched.

use super::*;
use std::path::{Path, PathBuf};
use windows::core::{implement, Interface, Ref, HSTRING};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_ALL, STGM_READ};
use windows::Win32::UI::Shell::*;

/// How deep in a folder to look: an unpacked ZIP is up to four down.
const DEEP: usize = 5;
/// Enough of it: somebody's folders can be endless.
const LOOK_FOR: Duration = Duration::from_secs(8);
/// None of our programs was as big as this.
const BIG: u64 = 8 << 20;
/// Everything there ever was in the project's folder, and what Windows adds.
const OURS: [&str; 10] = [".gitignore", "changelog.md", "cargo.lock", "cargo.toml", "readme.md", "assets", "build.rs", "release", "src", "desktop.ini"];

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Old {
    /// What goes: the project's folder, one program, its ZIP or a shortcut to it.
    pub(crate) path: PathBuf,
    /// Such as "1.05", "ZIP" or "Shortcut".
    pub(crate) what: String,
}

/// The program that's running now, whatever it's called.
pub(crate) unsafe fn running() -> Option<PathBuf> {
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    let mut pid = 0;
    GetWindowThreadProcessId(setup::notch_window()?, Some(&mut pid));
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let (mut name, mut size) = ([0u16; 1024], 1024);
    let done = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, windows::core::PWSTR(name.as_mut_ptr()), &mut size);
    let _ = CloseHandle(process);
    done.ok().map(|_| PathBuf::from(String::from_utf16_lossy(&name[..size as usize])))
}

unsafe fn known(id: &windows::core::GUID) -> Option<PathBuf> {
    SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok().and_then(|p| audio::take_string(p)).map(PathBuf::from)
}

/// All of them on this PC. Only reads.
pub(crate) unsafe fn all() -> Vec<Old> {
    let places: Vec<PathBuf> = [FOLDERID_Downloads, FOLDERID_Desktop, FOLDERID_Documents].iter().filter_map(|id| known(id)).collect();
    let programs: Vec<PathBuf> = running().into_iter().chain(startup::starts().map(PathBuf::from)).collect();
    // Never ourselves, nor what's installed.
    let keep: Vec<PathBuf> = std::env::current_exe().into_iter().chain(setup::home()).collect();
    let mut found = find(&places, &programs, &keep);
    let links: Vec<PathBuf> = [FOLDERID_Desktop, FOLDERID_Startup, FOLDERID_Programs].iter().filter_map(|id| known(id)).collect();
    // Start's own gets a new one in its place.
    found.extend(shortcuts(&links, &found, setup::shortcut().as_deref()));
    found
}

fn find(places: &[PathBuf], programs: &[PathBuf], keep: &[PathBuf]) -> Vec<Old> {
    let mut found: Vec<Old> = Vec::new();
    let mut add = |old: Option<Old>| {
        if let Some(old) = old.filter(|o| !keep.iter().any(|k| k.starts_with(&o.path))) {
            if !found.iter().any(|f| old.path.starts_with(&f.path)) {
                found.push(old);
            }
        }
    };
    for program in programs {
        add(program_at(program));
    }
    let until = Instant::now() + LOOK_FOR;
    let mut ahead: std::collections::VecDeque<(PathBuf, usize)> = places.iter().map(|p| (p.clone(), 0)).collect();
    while let Some((folder, deep)) = ahead.pop_front() {
        if Instant::now() > until {
            break;
        }
        let Ok(inside) = std::fs::read_dir(&folder) else { continue };
        let inside: Vec<_> = inside.flatten().collect();
        if inside.iter().any(|e| e.file_name() == ".git") {
            continue;
        }
        for entry in inside {
            if Instant::now() > until {
                break;
            }
            // A junction isn't a folder here: it would lead somewhere else, or round in circles.
            let Ok(kind) = entry.file_type() else { continue };
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if kind.is_dir() {
                if deep + 1 < DEEP && !matches!(name.as_str(), "node_modules" | "target" | "appdata") {
                    ahead.push_back((entry.path(), deep + 1));
                }
            } else if name.ends_with(".exe") && (name.starts_with("opennotch") || name.starts_with("dynamic")) {
                add(program_at(&entry.path()));
            } else if name.starts_with("open-notch") && name.ends_with(".zip") {
                // By its name first: opening one that's only in the cloud would fetch it.
                add(zip_at(&entry.path()));
            }
        }
    }
    found
}

/// The version of ours that `exe` is, and what to take with it.
fn program_at(exe: &Path) -> Option<Old> {
    if exe.ancestors().skip(1).any(|a| a.join(".git").exists()) || std::fs::metadata(exe).ok()?.len() > BIG {
        return None;
    }
    let version = update::published(&std::fs::read(exe).ok()?)?;
    Some(Old { path: project(exe).unwrap_or_else(|| exe.to_path_buf()), what: version.trim_start_matches("V-R").into() })
}

/// The downloaded project `exe` is in, if there's nothing else in it.
fn project(exe: &Path) -> Option<PathBuf> {
    let names = |folder: &Path| Some(std::fs::read_dir(folder).ok()?.flatten().map(|e| e.file_name().to_string_lossy().to_lowercase()).collect::<Vec<_>>());
    let release = exe.parent()?;
    let root = release.parent()?;
    let about = std::fs::read_to_string(root.join("Cargo.toml")).ok()?;
    let ours = ["name = \"opennotch\"", "name = \"dynamic-island\""].iter().any(|n| about.lines().any(|l| l.trim() == *n));
    let alone = names(release)?.len() == 1 && names(root)?.iter().all(|n| OURS.contains(&n.as_str()));
    if !ours || !alone || !release.file_name()?.eq_ignore_ascii_case("release") || !root.join("src").join("main.rs").exists() {
        return None;
    }
    // Windows unpacks a ZIP into a folder of the same name, with the project's folder in it.
    let outer = root.parent().filter(|p| p.file_name() == root.file_name() && names(p).is_some_and(|n| n.len() == 1));
    Some(outer.unwrap_or(root).to_path_buf())
}

/// GitHub's ZIP of the project, from before there was a setup. The names of what's in a ZIP are at
/// its end, as plain text.
fn zip_at(path: &Path) -> Option<Old> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let size = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(size.saturating_sub(64 << 10))).ok()?;
    let mut end = Vec::new();
    file.read_to_end(&mut end).ok()?;
    let has = |name: &str| end.windows(name.len()).any(|w| w == name.as_bytes());
    let program = has("/release/OpenNotch.exe") || has("/release/Dynamic Island.exe");
    (has("OPEN-NOTCH-") && program && has("/src/main.rs") && !has("/src/setup.rs")).then(|| Old { path: path.to_path_buf(), what: "ZIP".into() })
}

/// Shortcuts to any of `olds`: they'd lead nowhere. Not `but`.
unsafe fn shortcuts(places: &[PathBuf], olds: &[Old], but: Option<&Path>) -> Vec<Old> {
    let leads_to_one = |link: &Path| {
        let read = || -> Result<PathBuf> {
            let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_ALL)?;
            shell.cast::<IPersistFile>()?.Load(&HSTRING::from(link), STGM_READ)?;
            let mut to = [0u16; 1024];
            shell.GetPath(&mut to, std::ptr::null_mut(), 0)?;
            Ok(PathBuf::from(String::from_utf16_lossy(&to).trim_end_matches('\0')))
        };
        read().is_ok_and(|to| olds.iter().any(|o| to.starts_with(&o.path)))
    };
    let links = places.iter().filter_map(|p| std::fs::read_dir(p).ok()).flat_map(|d| d.flatten()).map(|e| e.path());
    links.filter(|l| but != Some(l.as_path()) && l.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) && leads_to_one(l)).map(|path| Old { path, what: "Shortcut".into() }).collect()
}

/// Put them in the Recycle Bin. How many are still there: one that can't go in the bin stays.
pub(crate) unsafe fn recycle(olds: &[Old]) -> usize {
    // What was closed a moment ago may take another to let go of its file.
    for _ in 0..12 {
        for old in olds.iter().filter(|o| o.path.exists()) {
            let _ = to_bin(&old.path);
        }
        if olds.iter().all(|o| !o.path.exists()) {
            return 0;
        }
        std::thread::sleep(Duration::from_millis(400));
    }
    olds.iter().filter(|o| o.path.exists()).count()
}

unsafe fn to_bin(path: &Path) -> Result<()> {
    let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL)?;
    work.SetOperationFlags(FOFX_RECYCLEONDELETE | FOFX_EARLYFAILURE | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI)?;
    let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
    let only: IFileOperationProgressSink = OnlyTheBin.into();
    work.DeleteItem(&item, &only)?;
    work.PerformOperations()
}

/// Windows deletes for good what the Recycle Bin can't take (it's off, or there's none on that
/// drive). It asks here before each: not that one, then.
#[implement(IFileOperationProgressSink)]
struct OnlyTheBin;

#[rustfmt::skip]
impl IFileOperationProgressSink_Impl for OnlyTheBin_Impl {
    fn PreDeleteItem(&self, flags: u32, _: Ref<IShellItem>) -> Result<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0 as u32 != 0 { Ok(()) } else { Err(E_ABORT.into()) }
    }
    fn StartOperations(&self) -> Result<()> { Ok(()) }
    fn FinishOperations(&self, _: windows::core::HRESULT) -> Result<()> { Ok(()) }
    fn PreRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostRenameItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: windows::core::HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn PreMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostMoveItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: windows::core::HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn PreCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostCopyItem(&self, _: u32, _: Ref<IShellItem>, _: Ref<IShellItem>, _: &PCWSTR, _: windows::core::HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn PostDeleteItem(&self, _: u32, _: Ref<IShellItem>, _: windows::core::HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn PreNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR) -> Result<()> { Ok(()) }
    fn PostNewItem(&self, _: u32, _: Ref<IShellItem>, _: &PCWSTR, _: &PCWSTR, _: u32, _: windows::core::HRESULT, _: Ref<IShellItem>) -> Result<()> { Ok(()) }
    fn UpdateProgress(&self, _: u32, _: u32) -> Result<()> { Ok(()) }
    fn ResetTimer(&self) -> Result<()> { Ok(()) }
    fn PauseTimer(&self) -> Result<()> { Ok(()) }
    fn ResumeTimer(&self) -> Result<()> { Ok(()) }
}

#[cfg(test)]
#[path = "tests/oldcopies.rs"]
mod tests;
