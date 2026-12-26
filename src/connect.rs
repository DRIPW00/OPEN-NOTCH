//! Setting up an AI tool with one click, for its limits (ai.rs, claude.rs): its maker's own command
//! line tool is installed if it isn't there, by Windows' own installer (winget), which checks what
//! it fetched; then that tool signs you in. All of it runs unseen but for the maker's page in your
//! browser: passwords are for that alone, and what comes of it is kept by the tool, as ever.
//!
//! Whether it worked is seen by looking, not by what a tool says as it ends.

use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Registry::{RegGetValueW, HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

use crate::ai::{self, Who};

/// It has got further (to the notch). WPARAM: whose, by its place in ai::ALL; LPARAM 1: it's done.
pub(crate) const WM_CONNECT: u32 = WM_APP + 54;
const NO_WINDOW: u32 = 0x0800_0000;
/// Some of the tools are 200 MB.
const FETCH: Duration = Duration::from_secs(20 * 60);
/// GitHub's codes run out after a quarter of an hour.
const SIGN_IN: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Step {
    /// The tool is being installed.
    Getting,
    /// It's your turn, in the browser; with a code to enter there.
    Browser(Option<String>),
    Failed(&'static str),
}

struct Tool {
    /// As Windows' installer knows it, and what else it has to be told.
    package: &'static str,
    more: &'static [&'static str],
    /// Its program: from there, from its maker's setup, or from npm.
    files: &'static [&'static str],
    sign_in: &'static [&'static str],
}

fn tool(who: Who) -> Tool {
    match who {
        Who::Claude => Tool { package: "Anthropic.ClaudeCode", more: &[], files: &["claude.exe", "claude.cmd"], sign_in: &["auth", "login", "--claudeai"] },
        // Where it keeps the sign-in can be set; we look in its file.
        Who::Codex => Tool { package: "OpenAI.Codex", more: &[], files: &["codex.exe", "codex.cmd"], sign_in: &["-c", "cli_auth_credentials_store=file", "login"] },
        // The zip is for you alone; the other one wants an administrator.
        Who::Copilot => Tool { package: "GitHub.cli", more: &["--installer-type", "zip"], files: &["gh.exe"], sign_in: &["auth", "login", "--hostname", "github.com", "--web", "--skip-ssh-key"] },
        Who::Antigravity => Tool { package: "Google.AntigravityCLI", more: &[], files: &["agy.exe"], sign_in: &["login"] },
    }
}

// ---- Finding it

/// PATH as it is now: ours is from when we started, and doesn't have what was installed since.
fn path_now() -> String {
    if cfg!(test) {
        return std::env::var("PATH").unwrap_or_default(); // a test never gets at the real tools
    }
    let read = |root: HKEY, key: PCWSTR| {
        let mut size = 0u32;
        // SAFETY: first asked how long it is, then read into that much.
        unsafe {
            RegGetValueW(root, key, w!("Path"), RRF_RT_REG_SZ, None, None, Some(&mut size)).ok().ok()?;
            let mut text = vec![0u16; size as usize / 2 + 1];
            size = text.len() as u32 * 2;
            RegGetValueW(root, key, w!("Path"), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
            Some(String::from_utf16_lossy(text.split(|c| *c == 0).next().unwrap_or_default()))
        }
    };
    let all = [std::env::var("PATH").ok(), read(HKEY_CURRENT_USER, w!("Environment")), read(HKEY_LOCAL_MACHINE, w!("SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment"))];
    all.into_iter().flatten().collect::<Vec<_>>().join(";")
}

/// The folders in PATH. Not by `split_paths`: a single stray quote mark, which some installers
/// leave there, makes it take all that follows for one folder.
pub(crate) fn folders(path: &str) -> Vec<PathBuf> {
    path.split(';').map(|p| PathBuf::from(p.trim().trim_matches('"'))).filter(|p| p.is_absolute()).collect()
}

/// A tool's program, by its full path: by its name alone, one that lies beside our exe would run
/// instead.
pub(crate) fn find(who: Who) -> Option<PathBuf> {
    let base = |var: &str, rest: &str| Some(PathBuf::from(std::env::var_os(var)?).join(rest));
    let mut places = folders(&path_now());
    // Aliases of apps: the Claude app's is called like the tool.
    places.retain(|p| !p.ends_with(r"Microsoft\WindowsApps"));
    // Where their own setups put them; and winget, which doesn't always add it to PATH.
    places.extend([base("USERPROFILE", r".local\bin"), base("LOCALAPPDATA", r"agy\bin"), base("LOCALAPPDATA", r"Microsoft\WinGet\Links")].into_iter().flatten());
    let packages = base("LOCALAPPDATA", r"Microsoft\WinGet\Packages");
    find_in(&tool(who), &places, packages.as_deref())
}

fn find_in(tool: &Tool, places: &[PathBuf], packages: Option<&Path>) -> Option<PathBuf> {
    let there = tool.files.iter().find_map(|f| places.iter().map(|p| p.join(f)).find(|p| p.is_file()));
    there.or_else(|| {
        let entries = |p: &Path| std::fs::read_dir(p).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
        let named = |p: &Path, ok: &dyn Fn(&str) -> bool| p.file_name().is_some_and(|n| ok(&n.to_string_lossy().to_lowercase()));
        let ours = format!("{}_", tool.package.to_lowercase());
        let folder = entries(packages?).into_iter().find(|p| named(p, &|n| n.starts_with(&ours)))?;
        // In it or in its bin folder; Codex's has the kind of PC in its name.
        let stem = tool.files[0].trim_end_matches(".exe");
        let mut files = entries(&folder);
        files.extend(entries(&folder.join("bin")));
        files.into_iter().find(|p| p.is_file() && named(p, &|n| n == tool.files[0] || n.starts_with(&format!("{stem}-")) && n.ends_with("-pc-windows-msvc.exe")))
    })
}

/// Windows' own installer. It's an alias, not a file one could read.
fn winget() -> Option<PathBuf> {
    let at = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\WindowsApps\winget.exe");
    std::fs::symlink_metadata(&at).is_ok().then_some(at)
}

// ---- Doing it

struct Going {
    who: Who,
    step: Step,
    stop: Arc<AtomicBool>,
}

static GOING: Mutex<Vec<Going>> = Mutex::new(Vec::new());

fn going<R>(f: impl FnOnce(&mut Vec<Going>) -> R) -> R {
    f(&mut GOING.lock().unwrap_or_else(|e| e.into_inner()))
}

/// How far it is, or why it didn't work. None: nothing was begun, or it's done.
pub(crate) fn step(who: Who) -> Option<Step> {
    going(|all| all.iter().find(|g| g.who == who).map(|g| g.step.clone()))
}

/// Set it up, or give up doing so if that's going on.
pub(crate) fn toggle(who: Who, notch: HWND) {
    let stop = Arc::new(AtomicBool::new(false));
    let begin = going(|all| {
        if let Some(g) = all.iter().find(|g| g.who == who && !matches!(g.step, Step::Failed(_))) {
            g.stop.store(true, SeqCst);
            return false;
        }
        all.retain(|g| g.who != who);
        all.push(Going { who, step: if find(who).is_some() { Step::Browser(None) } else { Step::Getting }, stop: stop.clone() });
        true
    });
    let notch = notch.0 as isize;
    let tell = move |done: bool| {
        let i = ai::ALL.iter().position(|a| a.0 == who).unwrap_or(0);
        // SAFETY: a plain message; a window that's gone just fails.
        let _ = unsafe { PostMessageW(Some(HWND(notch as *mut _)), WM_CONNECT, WPARAM(i), LPARAM(done as isize)) };
    };
    if !begin {
        return;
    }
    let work = move || {
        let say = |step: Step| {
            going(|all| all.iter_mut().filter(|g| g.who == who).for_each(|g| g.step = step.clone()));
            tell(false);
        };
        let done = set_up(who, &stop, &say);
        match done {
            Err(why) if !stop.load(SeqCst) => say(Step::Failed(why)),
            _ => {
                going(|all| all.retain(|g| g.who != who));
                tell(done.is_ok());
            }
        }
    };
    if std::thread::Builder::new().name("connect".into()).spawn(work).is_err() {
        going(|all| all.retain(|g| g.who != who));
    }
}

/// We're quitting: none of the tools is left waiting for a sign-in.
pub(crate) fn stop_all() {
    going(|all| {
        all.retain(|g| !matches!(g.step, Step::Failed(_)));
        all.iter().for_each(|g| g.stop.store(true, SeqCst));
    });
    let since = Instant::now();
    while going(|all| !all.is_empty()) && since.elapsed() < Duration::from_millis(400) {
        std::thread::sleep(Duration::from_millis(10));
    }
}

const NO_INSTALLER: &str = "Windows' app installer is missing";
const NOT_FETCHED: &str = "Couldn't get it. Are you online?";
const NOT_FOUND: &str = "It was installed, but can't be found";
const NOT_FINISHED: &str = "The sign-in wasn't finished";

fn set_up(who: Who, stop: &AtomicBool, say: &dyn Fn(Step)) -> Result<(), &'static str> {
    let program = match find(who) {
        Some(p) => p,
        None => {
            say(Step::Getting);
            fetch(&tool(who), &winget().ok_or(NO_INSTALLER)?, stop)?;
            find(who).ok_or(NOT_FOUND)?
        }
    };
    // Google's says so itself. One in a file may be there and refused all the same: that's why we're
    // here, as a new one would have been noticed.
    if who == Who::Antigravity && ai::signed_in_now(who) {
        return Ok(());
    }
    say(Step::Browser(None));
    let before = ai::mark(who);
    let ended = sign_in(&tool(who), &program, stop, say)?;
    if ai::signed_in_now(who) && (ended == 0 || ai::mark(who) != before) { Ok(()) } else { Err(NOT_FINISHED) }
}

fn fetch(tool: &Tool, winget: &Path, stop: &AtomicBool) -> Result<(), &'static str> {
    /// There's nothing newer than what is here.
    const ALREADY: i32 = 0x8A15_002B_u32 as i32;
    let mut get = Command::new(winget);
    get.args(["install", "--id", tool.package, "--exact", "--source", "winget", "--silent", "--accept-package-agreements", "--accept-source-agreements", "--disable-interactivity"]).args(tool.more);
    match run(&mut get, stop, FETCH, |_| {}) {
        Some(0 | ALREADY) => Ok(()),
        _ => Err(NOT_FETCHED),
    }
}

fn sign_in(tool: &Tool, program: &Path, stop: &AtomicBool, say: &dyn Fn(Step)) -> Result<i32, &'static str> {
    let mut login = Command::new(program);
    login.args(tool.sign_in).current_dir(program.with_file_name("")).env("AGY_CLI_DISABLE_AUTO_UPDATE", "true");
    let mut code = None;
    let ended = run(&mut login, stop, SIGN_IN, |said| {
        if code.is_none() {
            code = one_time(said);
            if code.is_some() {
                say(Step::Browser(code.clone()));
            }
        }
    });
    ended.ok_or(NOT_FINISHED)
}

/// Runs a tool unseen until it ends, and tells `heard` all it has said so far. None: it didn't
/// start, took too long, or it was stopped. It isn't one of helper.rs's, which end with us all at
/// once: the browser it opens would end too.
fn run(tool: &mut Command, stop: &AtomicBool, patience: Duration, mut heard: impl FnMut(&str)) -> Option<i32> {
    let one = crate::helper::starting()?;
    let mut child = tool.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(NO_WINDOW).spawn().ok()?;
    drop(one);
    let (to, from) = channel();
    let ends: [Option<Box<dyn Read + Send>>; 2] = [child.stdout.take().map(|o| Box::new(o) as _), child.stderr.take().map(|e| Box::new(e) as _)];
    for mut end in ends.into_iter().flatten() {
        let to = to.clone();
        // It ends with the tool.
        let _ = std::thread::Builder::new().name("connect".into()).spawn(move || {
            let mut piece = [0u8; 1024];
            while let Ok(n @ 1..) = end.read(&mut piece) {
                if to.send(piece[..n].to_vec()).is_err() {
                    break;
                }
            }
        });
    }
    let (since, mut all) = (Instant::now(), Vec::new());
    loop {
        if let Ok(piece) = from.recv_timeout(Duration::from_millis(40)) {
            // An installer draws bars for minutes.
            if all.len() < 64 * 1024 {
                all.extend(piece);
                heard(&String::from_utf8_lossy(&all));
            }
        }
        if let Ok(Some(done)) = child.try_wait() {
            return done.code();
        }
        if stop.load(SeqCst) || since.elapsed() > patience {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
    }
}

/// GitHub's code, like AB12-CD34, in what its tool says.
fn one_time(said: &str) -> Option<String> {
    let half = |t: &str| t.len() == 4 && t.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit());
    said.lines().filter(|l| l.contains("code")).flat_map(|l| l.split(|c: char| !c.is_ascii_alphanumeric() && c != '-')).find(|t| t.split_once('-').is_some_and(|(a, b)| half(a) && half(b))).map(str::to_string)
}

#[cfg(test)]
#[path = "tests/connect.rs"]
pub(crate) mod tests;
