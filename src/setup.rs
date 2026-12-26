//! Setup and removal. They're the app itself: called "OpenNotch-Setup.exe" it installs a copy for
//! you alone (no administrator rights), and with `--uninstall` it takes that away again. If there's
//! a newer version by now, it gets that one, as an old setup file would bring an old version back.
//! Its window is the notch: it drops from the top of the screen, asks, and shrinks into the real one.

use super::*;
use gfx::Gfx;
use oldcopies::Old;
use sheet::{ink, round_box, Sheet};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use windows::core::Interface;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::{OpenProcess, TerminateProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

const REMOVE: &str = "--uninstall";
/// Its place on Windows' list of installed apps.
const LISTED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\OpenNotch");
/// The work is done: LPARAM = Box<Finished>.
const WM_DONE: u32 = WM_APP + 1;
/// An earlier version is coming down: WPARAM per cent.
const WM_LOADED: u32 = WM_APP + 2;
/// The old copies on this PC: LPARAM = Box<Vec<Old>>.
const WM_FOUND: u32 = WM_APP + 3;
/// GitHub has said which version is the newest (`update::newest`).
const WM_NEWEST: u32 = WM_APP + 4;
/// Somebody who's quicker than that waits this long for it; then it's the version this file is.
const ANSWERS: Duration = Duration::from_secs(5);

const OPEN: (f32, f32) = (470.0, 264.0);
/// Removing asks one thing less.
const LESS: f32 = 52.0;
/// The questions before installing: this tall, and this much more for each old copy listed.
const QUESTION: f32 = 168.0;
const COPY: f32 = 24.0;
const COPIES: usize = 3;
const PAD: f32 = 26.0;
/// Around the notch: it swings a little past its size.
const ROOM: (f32, f32) = (60.0, 30.0);
/// "Installed" stays up this long.
const SAID_S: f32 = 0.9;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Job {
    Install,
    Remove,
}

/// What this copy was started for, if not to be the notch.
fn job(name: &str, first: Option<&str>) -> Option<Job> {
    if first == Some(REMOVE) {
        return Some(Job::Remove);
    }
    name.to_lowercase().contains("setup").then_some(Job::Install)
}

// ---- What it does

fn folder(var: &str, rest: &str) -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os(var)?).join(rest))
}

/// Where it's installed.
pub(crate) fn home() -> Option<PathBuf> {
    folder("LOCALAPPDATA", r"Programs\OpenNotch\OpenNotch.exe")
}

/// Setup itself, kept beside it: earlier versions can't remove themselves, and "Modify" in
/// Windows' list opens it to choose another version.
pub(crate) fn keeper(exe: &Path) -> PathBuf {
    exe.with_file_name("OpenNotch-Setup.exe")
}

pub(crate) fn shortcut() -> Option<PathBuf> {
    folder("APPDATA", r"Microsoft\Windows\Start Menu\Programs\OpenNotch.lnk")
}

/// The running notch, its shadow and the top bar, as far as they can be seen: they hang where the setup
/// does, so they're out of sight meanwhile.
unsafe fn hide_app() -> Vec<HWND> {
    let all = [w!("OpenNotchWindow"), w!("OpenNotchShadow"), w!("OpenNotchBar"), w!("DynamicIslandWindow"), w!("DynamicIslandShadow")].into_iter().filter_map(|class| FindWindowW(class, PCWSTR::null()).ok());
    all.filter(|h| IsWindowVisible(*h).as_bool()).inspect(|h| {
        let _ = ShowWindowAsync(*h, SW_HIDE);
    }).collect()
}

/// The running notch. Up to 1.03 it was called Dynamic Island.
pub(crate) unsafe fn notch_window() -> Option<HWND> {
    [w!("OpenNotchWindow"), w!("DynamicIslandWindow")].into_iter().find_map(|class| FindWindowW(class, PCWSTR::null()).ok())
}

/// Does this process have the notch on the screen?
pub(crate) unsafe fn notch_of(pid: u32) -> bool {
    let mut of = 0;
    notch_window().is_some_and(|h| {
        GetWindowThreadProcessId(h, Some(&mut of));
        of == pid && IsWindowVisible(h).as_bool()
    })
}

/// Close the notch that's running and wait for it to be gone; both, if an old one runs too.
unsafe fn close_app() -> std::result::Result<(), &'static str> {
    while let Some(notch) = notch_window() {
        let mut pid = 0;
        GetWindowThreadProcessId(notch, Some(&mut pid));
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE | PROCESS_TERMINATE, false, pid) else { return Err("Quit OpenNotch first, then try again") };
        let _ = PostMessageW(Some(notch), WM_CLOSE, WPARAM(0), LPARAM(0));
        let mut gone = WaitForSingleObject(process, 8_000) == WAIT_OBJECT_0;
        if !gone {
            // Up to 1.07 it could get stuck as it closed. The copy it leaves on guard gives the
            // taskbar back.
            let _ = TerminateProcess(process, 0);
            gone = WaitForSingleObject(process, 4_000) == WAIT_OBJECT_0;
        }
        let _ = CloseHandle(process);
        if !gone {
            return Err("Quit OpenNotch first, then try again");
        }
    }
    Ok(())
}

/// A version to install.
#[derive(Clone, PartialEq, Debug)]
enum Offer {
    /// The one this file is.
    This,
    /// A newer one, from GitHub.
    Newest(update::Release),
    Earlier(update::Release),
}

/// Which one is chosen, `pick` steps back from the newest.
fn offer(pick: usize, newest: Option<&update::Release>, earlier: &[update::Release]) -> Offer {
    match (pick.checked_sub(newest.is_some() as usize), newest) {
        (None, Some(newest)) => Offer::Newest(newest.clone()),
        (Some(back), _) if back > 0 => earlier.get(back - 1).cloned().map_or(Offer::This, Offer::Earlier),
        _ => Offer::This,
    }
}

impl Offer {
    fn version(&self) -> &str {
        match self {
            Offer::This => ABOUT_VERSION,
            Offer::Newest(r) | Offer::Earlier(r) => &r.version,
        }
    }

    /// What the button says. `there`: the version that's installed; Some(""): one that doesn't say.
    fn button(&self, there: Option<&str>) -> String {
        let (to, short) = (self.version(), short(self.version()));
        match there {
            None if *self == Offer::This => "Install".into(),
            None => format!("Install {short}"),
            Some(v) if update::newer(v, to) => format!("Go back to {short}"),
            Some(v) if v == to => "Install again".into(),
            Some(_) if *self == Offer::This => "Update".into(),
            Some(_) => format!("Update to {short}"),
        }
    }

    /// The line under "Version". `reached`: GitHub has said which is the newest.
    fn note(&self, there: Option<&str>, reached: bool) -> &'static str {
        match self {
            Offer::Earlier(_) => "Newer settings won't be kept",
            _ if there.is_some_and(|v| update::newer(v, self.version())) => "Older than the one you have",
            Offer::Newest(_) => "The newest one, from GitHub",
            Offer::This if !reached => "Couldn't look for a newer one",
            Offer::This => "Or go back to an earlier one",
        }
    }
}

fn short(version: &str) -> &str {
    version.trim_start_matches("V-R")
}

fn found_newer(answer: Option<&'static update::State>) -> Option<&'static update::Release> {
    if let Some(update::State::Found(r)) = answer { Some(r) } else { None }
}

/// How it went: the version that's there now, and how many old copies wouldn't go.
type Finished = std::result::Result<(String, usize), &'static str>;

/// Install that one. The version that's there now.
unsafe fn install(startup: bool, what: Offer, tell: &dyn Fn(u32)) -> std::result::Result<String, &'static str> {
    // Read, not copied: a copy would keep the mark of a file from the internet.
    let us = std::env::current_exe().map_err(|_| "Couldn't read the setup file")?;
    let ours = std::fs::read(&us).map_err(|_| "Couldn't read the setup file")?;
    let (what, bytes) = match &what {
        Offer::This => (what, None),
        Offer::Earlier(r) => (what.clone(), Some(update::download(r, tell)?)),
        Offer::Newest(r) => match update::download(r, tell) {
            Ok(bytes) => (what, Some(bytes)),
            // GitHub answered, but won't give it: this one will do, unless there's a newer one already.
            Err(why) if installed().is_some_and(|v| !update::newer(ABOUT_VERSION, &v)) => return Err(why),
            Err(_) => (Offer::This, None),
        },
    };
    let ran = oldcopies::running();
    let done = close_app().and_then(|_| put(startup, &what, bytes.as_deref().unwrap_or(&ours), &ours, &us));
    if done.is_err() && notch_window().is_none() {
        // Whatever ran before runs again.
        if let Some(exe) = ran {
            let _ = std::process::Command::new(&exe).current_dir(exe.parent().unwrap_or(&exe)).spawn();
        }
    }
    done.map(|_| what.version().to_string())
}

/// The version on Windows' list of installed apps, if it's there. "": it doesn't say.
unsafe fn installed() -> Option<String> {
    home().filter(|h| h.exists()).map(|_| startup::read(LISTED, w!("DisplayVersion")).map(|v| startup::text(&v)).unwrap_or_default())
}

/// `bytes` in its place, with all that belongs to it. `ours`: this setup, which is `us`.
unsafe fn put(startup: bool, what: &Offer, bytes: &[u8], ours: &[u8], us: &Path) -> std::result::Result<(), &'static str> {
    const CANT: &str = "Couldn't write to your apps folder";
    let exe = home().ok_or(CANT)?;
    exe.parent().map(std::fs::create_dir_all).transpose().map_err(|_| CANT)?;
    update::swap(&exe, bytes).map_err(|_| CANT)?;
    // The setup beside it is the newest there is; a version before setups can't remove itself.
    let newest = matches!(what, Offer::Newest(_));
    let mut setup = keeper(&exe);
    if newest || us != setup {
        let _ = update::swap(&setup, if newest { bytes } else { ours });
    }
    if !setup.exists() {
        setup = exe.clone(); // it's the same program, and removes itself as well
    }
    let (path, setup) = (exe.to_string_lossy(), setup.to_string_lossy());
    let _ = link(&exe);
    for (name, value) in [
        (w!("DisplayName"), "OpenNotch"),
        (w!("DisplayVersion"), what.version()),
        (w!("Publisher"), ABOUT_AUTHOR),
        (w!("DisplayIcon"), &path),
        (w!("UninstallString"), &format!("\"{setup}\" {REMOVE}")),
        (w!("ModifyPath"), &format!("\"{setup}\"")),
    ] {
        startup::write_text(LISTED, name, value);
    }
    let yes = 1u32;
    let _ = RegSetKeyValueW(HKEY_CURRENT_USER, LISTED, w!("NoRepair"), REG_DWORD.0, Some((&raw const yes).cast()), 4);
    startup::take_over(&path, startup);
    Ok(())
}

/// Start's shortcut.
unsafe fn link(exe: &Path) -> Result<()> {
    let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
    link.SetPath(&windows::core::HSTRING::from(exe))?;
    let at = shortcut().ok_or(E_FAIL)?;
    link.cast::<IPersistFile>()?.Save(&windows::core::HSTRING::from(at.as_path()), true)
}

unsafe fn remove(keep_settings: bool) -> std::result::Result<(), &'static str> {
    let exe = home().ok_or("Couldn't find OpenNotch")?;
    close_app()?;
    startup::forget(&exe.to_string_lossy());
    let _ = shortcut().map(std::fs::remove_file);
    let _ = RegDeleteTreeW(HKEY_CURRENT_USER, LISTED);
    if !keep_settings {
        if let Some(settings) = folder("APPDATA", r"OpenNotch\settings.ini") {
            for name in crate::store::ALL.into_iter().chain(["settings.ini"]) {
                let _ = std::fs::remove_file(settings.with_file_name(name));
                let _ = std::fs::remove_file(settings.with_file_name(format!("{name}.bak"))); // `settings::put_aside`
            }
            let _ = settings.parent().map(std::fs::remove_dir); // only if there's nothing else in it
        }
    }
    Ok(())
}

/// The installed program can't delete itself: Windows' command line does it, a moment after we've ended. The
/// folder goes only if it's empty.
fn last_words(exe: &Path) -> String {
    let folder = exe.parent().unwrap_or(exe).display();
    format!("/d /c \"ping -n 3 127.0.0.1 >nul & del /q \"{0}\" \"{0}.old\" \"{1}\" \"{1}.old\" & rmdir \"{folder}\"\"", exe.display(), keeper(exe).display())
}

fn vanish() {
    const NO_WINDOW: u32 = 0x0800_0000;
    if let Some(exe) = home() {
        let cmd = PathBuf::from(apps::system_tool("cmd.exe"));
        let _ = std::process::Command::new(&cmd).current_dir(cmd.parent().unwrap_or(&cmd)).raw_arg(last_words(&exe)).creation_flags(NO_WINDOW).spawn();
    }
}

/// The app was updated: Windows' list says so too, and the setup beside it is this one, if it's
/// this copy that's installed.
pub(crate) fn note_version() {
    let Some(exe) = home().filter(|h| std::env::current_exe().is_ok_and(|exe| exe == *h)) else { return };
    // SAFETY: reads and writes a text of our own key.
    unsafe {
        if startup::read(LISTED, w!("DisplayVersion")).is_some_and(|v| startup::text(&v) != ABOUT_VERSION) {
            startup::write_text(LISTED, w!("DisplayVersion"), ABOUT_VERSION);
            let _ = std::fs::read(&exe).and_then(|bytes| std::fs::write(keeper(&exe), bytes));
        }
    }
}

// ---- Its window

#[derive(Clone, Copy, PartialEq, Debug)]
enum Step {
    /// This Windows is too old for it.
    Unfit,
    /// Is this their first time?
    Before,
    /// It isn't: looking for the copies they have...
    Looking,
    /// ...and what to do with them.
    Copies,
    Ask,
    Working,
    Loading(u32),
    Done,
    Failed(&'static str),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Close,
    Switch,
    Go,
    Older,
    Newer,
    /// The two answers to a question.
    No,
    Yes,
}

struct View {
    job: Job,
    sheet: Sheet,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    factory: ID2D1Factory,
    gfx: Gfx,
    icon: Option<ID2D1Bitmap>,
    s: f32,
    /// The sheet's place on the screen.
    at: (i32, i32),
    width: Spring,
    height: Spring,
    /// What's in it, and the switch: 0 to 100.
    shown: Spring,
    knob: Spring,
    glow: [Spring; 7],
    /// Start with Windows, or keep the settings.
    on: bool,
    /// The versions before this one, and how many steps back from the newest is chosen.
    earlier: Vec<update::Release>,
    pick: usize,
    /// The version that's installed already ("": it doesn't say), and in the end the one that is now.
    there: Option<String>,
    /// Old copies on this PC, once looked for, and whether they're to go.
    olds: Option<Vec<Old>>,
    clear: bool,
    /// They said they've used it before.
    used: bool,
    /// Old copies that wouldn't go.
    stuck: usize,
    step: Step,
    /// Since the work was done, s.
    said: f32,
    leaving: bool,
    /// The running notch's windows, to show again.
    hidden: Vec<HWND>,
    hover: Option<Spot>,
    pressed: Option<Spot>,
    spots: Vec<(D2D_RECT_F, Spot)>,
}

thread_local! {
    static VIEW: RefCell<Option<View>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut View) -> R) -> Option<R> {
    VIEW.with(|v| v.try_borrow_mut().ok()?.as_mut().map(f))
}

/// Install or remove, if that's what we were started for. False: be the notch.
pub(crate) fn run() -> Result<bool> {
    let name = std::env::current_exe().ok().and_then(|e| Some(e.file_name()?.to_string_lossy().into_owned())).unwrap_or_default();
    let Some(job) = job(&name, std::env::args().nth(1).as_deref()) else { return Ok(false) };
    // SAFETY: one window on this thread, and a loop for it.
    unsafe {
        let _one = CreateMutexW(None, true, w!("Local\\OpenNotchSetup"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(true);
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let view = View::new(job)?;
        let hwnd = view.sheet.hwnd;
        VIEW.with(|v| *v.borrow_mut() = Some(view));
        with(|v| {
            v.hidden = hide_app();
            v.draw()
        });
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let hwnd = hwnd.0 as isize;
        if job == Job::Install && with(|v| v.step != Step::Unfit).unwrap_or(false) {
            std::thread::spawn(move || {
                update::ask_newest();
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_NEWEST, WPARAM(0), LPARAM(0));
            });
        }
        if with(|v| v.step == Step::Before).unwrap_or(false) {
            // Already while they read the question.
            std::thread::spawn(move || {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let found = Box::into_raw(Box::new(oldcopies::all()));
                if PostMessageW(Some(HWND(hwnd as *mut _)), WM_FOUND, WPARAM(0), LPARAM(found as isize)).is_err() {
                    drop(Box::from_raw(found));
                }
            });
        }
        let (mut msg, mut last) = (MSG::default(), Instant::now());
        while with(|v| !v.gone()).unwrap_or(false) {
            if with(|v| v.still()).unwrap_or(true) {
                if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    break;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                last = Instant::now();
                continue;
            }
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let dt = last.elapsed().as_secs_f32().min(0.05);
            last = Instant::now();
            with(|v| {
                v.step(dt);
                v.draw()
            });
            let _ = DwmFlush();
            std::thread::sleep(Duration::from_millis(4).saturating_sub(last.elapsed()));
        }
        if VIEW.with(|v| v.borrow_mut().take()).is_some_and(|v| v.job == Job::Remove && v.step == Step::Done) {
            vanish();
        }
        Ok(true)
    }
}

/// What it begins with. Removing it works on every Windows.
fn first_step(job: Job, again: bool, build: u32) -> Step {
    match job {
        Job::Install if (1..sysinfo::WINDOWS_11).contains(&build) => Step::Unfit,
        Job::Install if !again => Step::Before,
        _ => Step::Ask,
    }
}

/// How tall the notch is for a step, design px.
fn tall(job: Job, step: Step, copies: usize) -> f32 {
    match step {
        Step::Unfit | Step::Before | Step::Looking => QUESTION,
        Step::Copies => QUESTION + 6.0 + copies.min(COPIES) as f32 * COPY,
        _ if job == Job::Remove => OPEN.1 - LESS,
        _ => OPEN.1,
    }
}

/// A path as people know it: from their own folder on, and of a long one the end.
fn short_path(path: &Path) -> String {
    const FITS: usize = 52;
    let own = std::env::var_os("USERPROFILE").and_then(|p| path.strip_prefix(p).ok().map(Path::to_path_buf));
    let text = own.unwrap_or_else(|| path.to_path_buf()).display().to_string();
    match text.chars().count().checked_sub(FITS) {
        None | Some(0) => text,
        Some(more) => format!("…{}", text.chars().skip(more + 1).collect::<String>()),
    }
}

impl View {
    unsafe fn new(job: Job) -> Result<View> {
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let _ = GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTOPRIMARY), &mut info);
        let m = info.rcMonitor;
        let mut sheet = Sheet::new(w!("OpenNotchSetup"), proc, WS_EX_APPWINDOW)?;
        let _ = SetWindowPos(sheet.hwnd, None, m.left, m.top, 1, 1, SWP_NOZORDER | SWP_NOACTIVATE);
        let s = GetDpiForWindow(sheet.hwnd) as f32 / 96.0;
        let size = (((OPEN.0 + ROOM.0) * s) as i32, ((OPEN.1 + ROOM.1) * s) as i32);
        sheet.fit(size)?;
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let (target, brush) = create_render_target(&factory)?;
        let on = job == Job::Remove || startup::enabled();
        let there = installed();
        let step = first_step(job, there.is_some(), sysinfo::windows_build().0);
        let from = |v: f32, to: f32, how| {
            let mut spring = Spring::new(v);
            spring.set_target(to, how);
            spring
        };
        Ok(View {
            job,
            icon: picture(&target.clone().into(), (46.0 * s).round() as u32),
            gfx: Gfx::new(&factory, s)?,
            target,
            brush,
            factory,
            s,
            at: ((m.left + m.right - size.0) / 2, m.top),
            width: from(CLOSED.0, OPEN.0, look::POUR_W),
            height: from(1.0, tall(job, step, 0), look::POUR_H),
            shown: from(0.0, 100.0, spring::APPEAR),
            knob: Spring::new(if on { 100.0 } else { 0.0 }),
            glow: std::array::from_fn(|_| Spring::new(0.0)),
            on,
            earlier: update::earlier(),
            pick: 0,
            there,
            olds: None,
            clear: false,
            used: false,
            stuck: 0,
            step,
            said: 0.0,
            leaving: false,
            hidden: Vec::new(),
            hover: None,
            pressed: None,
            spots: Vec::new(),
            sheet,
        })
    }

    /// On to another question, with room for it.
    unsafe fn turn(&mut self, step: Step) {
        self.step = step;
        self.shown = Spring::new(0.0);
        self.shown.set_target(100.0, spring::APPEAR);
        self.height.set_target(tall(self.job, step, self.olds.as_ref().map_or(0, Vec::len)), spring::MOVE);
        self.pressed = None;
        self.hover(None);
    }

    fn offer(&self) -> Offer {
        offer(self.pick, found_newer(update::newest(Duration::ZERO)), &self.earlier)
    }

    /// The answer to "Used it before?" was yes, and the looking is done.
    unsafe fn found(&mut self) {
        if self.step == Step::Looking {
            if let Some(olds) = &self.olds {
                self.turn(if olds.is_empty() { Step::Ask } else { Step::Copies });
            }
        }
    }

    fn springs(&mut self) -> impl Iterator<Item = &mut Spring> {
        [&mut self.width, &mut self.height, &mut self.shown, &mut self.knob].into_iter().chain(&mut self.glow)
    }

    fn still(&mut self) -> bool {
        self.springs().all(|s| s.is_settled()) && self.step != Step::Done
    }

    /// Out of sight, or the real notch is there in its place.
    fn gone(&mut self) -> bool {
        self.leaving && self.height.is_settled() && self.width.is_settled()
    }

    unsafe fn step(&mut self, dt: f32) {
        self.springs().for_each(|s| s.step(dt));
        if self.step == Step::Done && !self.leaving {
            self.said += dt;
            if self.said > SAID_S {
                if let Some(exe) = home().filter(|_| self.job == Job::Install) {
                    if std::process::Command::new(&exe).current_dir(exe.parent().unwrap_or(&exe)).spawn().is_err() {
                        self.step = Step::Failed("It's installed, but Windows didn't let it start");
                        return self.draw();
                    }
                }
                self.leave();
            }
        }
    }

    /// Shrink into the notch it installed; back out of the screen if there's none.
    unsafe fn leave(&mut self) {
        self.leaving = true;
        for window in self.hidden.drain(..) {
            let _ = ShowWindowAsync(window, SW_SHOWNOACTIVATE); // still there if nothing was done
        }
        let installed = self.job == Job::Install && self.step == Step::Done;
        self.width.set_target(CLOSED.0, spring::VANISH);
        self.height.set_target(if installed { CLOSED.1 } else { 0.0 }, spring::VANISH);
        self.shown.set_target(0.0, spring::VANISH);
    }

    unsafe fn draw(&mut self) {
        let (s, k) = (self.s, (self.shown.value / 100.0).clamp(0.0, 1.0));
        let (w, h) = (self.width.value.max(1.0), self.height.value.max(0.0));
        let mid = self.sheet.size.0 as f32 / 2.0;
        let left = mid - OPEN.0 / 2.0 * s;
        let at = |x0: f32, y0: f32, x1: f32, y1: f32| rect(left + x0 * s, y0 * s, left + x1 * s, y1 * s);
        let open = ((h - CLOSED.1) / (OPEN.1 - CLOSED.1)).clamp(0.0, 1.0);
        let fonts = &self.gfx.fonts;
        let glow = |spot: Spot| (self.glow[spot as usize].value / 100.0).clamp(0.0, 1.0);
        let mut spots = Vec::new();
        let drawn = self.sheet.paint(&self.target, |t| {
            let brush: ID2D1Brush = self.brush.clone().into();
            let Ok(notch) = sheet::island(&self.factory, s, (mid - w / 2.0 * s, mid + w / 2.0 * s), h * s, MIN_CORNER + (MAX_CORNER - MIN_CORNER) * open, (true, true), None) else { return };
            ink(&self.brush, 0x000000, 1.0);
            t.FillGeometry(&notch, &brush, None);
            let layer = D2D1_LAYER_PARAMETERS {
                contentBounds: rect(0.0, 0.0, self.sheet.size.0 as f32, self.sheet.size.1 as f32),
                geometricMask: std::mem::ManuallyDrop::new(notch.cast().ok()),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: 1.0,
                ..Default::default()
            };
            t.PushLayer(&layer, None::<&ID2D1Layer>);
            drop(std::mem::ManuallyDrop::into_inner(layer.geometricMask));
            let say = |text: &str, font, r, hex: u32, a: f32| {
                ink(&self.brush, hex, a * k);
                self.gfx.text(t, text, font, r, &brush);
            };
            let install = self.job == Job::Install;
            let (x0, x1) = (PAD, OPEN.0 - PAD);

            // Who it is.
            if let Some(icon) = &self.icon {
                gfx::rounded_image(t, icon, (left + x0 * s).round(), (22.0 * s).round(), (46.0 * s).round(), 0.0, k);
            }
            say(if install { "OpenNotch" } else { "Remove OpenNotch?" }, &fonts.lyric, at(x0 + 60.0, 21.0, x1 - 30.0, 47.0), 0xFFFFFF, 1.0);
                        let under = if install { "A notch for Windows".to_string() } else { "Your files aren't touched".to_string() };
            say(&under, &fonts.artist, at(x0 + 60.0, 47.0, x1 - 30.0, 66.0), 0x98989F, 1.0);

            // What's asked comes up from below, each time.
            t.SetTransform(&Matrix3x2::translation(0.0, (1.0 - k) * 14.0 * s));
            // A question, with its two answers side by side: the left one changes nothing.
            let mut answers = |y: f32, no: &str, yes: &str, bad: bool| {
                let half = (x1 - x0 - 10.0) / 2.0;
                for (spot, x, label) in [(Spot::No, x0, no), (Spot::Yes, x0 + half + 10.0, yes)] {
                    let r = at(x, y, x + half, y + 36.0);
                    let red = bad && spot == Spot::Yes;
                    ink(&self.brush, if red { DAY_RED } else { 0xFFFFFF }, if red { 0.88 + 0.12 * glow(spot) } else { 0.12 + 0.1 * glow(spot) } * k);
                    round_box(t, &brush, r, 18.0 * s);
                    say(label, &fonts.ring_value, r, 0xFFFFFF, 1.0);
                    spots.push((r, spot));
                }
            };
            let olds = self.olds.as_deref().unwrap_or_default();
            let mut close_at = None;
            if self.step == Step::Unfit {
                say("OpenNotch needs Windows 11", &fonts.ring_big, at(x0, 88.0, x1, 112.0), 0xFFFFFF, 0.95);
                say("This PC has an older one. Nothing was installed or changed.", &fonts.small_center, at(x0, 116.0, x1, 134.0), 0x98989F, 1.0);
                close_at = Some(());
            } else if self.step == Step::Before {
                say("Have you used OpenNotch before?", &fonts.ring_big, at(x0, 82.0, x1, 106.0), 0xFFFFFF, 0.95);
                answers(116.0, "No, it's my first time", "Yes, I have", false);
                close_at = Some(());
            } else if self.step == Step::Looking {
                say("Looking for your old copies…", &fonts.ring_big, at(x0, 98.0, x1, 122.0), 0xFFFFFF, 0.95);
                close_at = Some(());
            } else if self.step == Step::Copies {
                say(if olds.len() == 1 { "Delete your old copy?" } else { "Delete your old copies?" }, &fonts.pill, at(x0, 78.0, x1, 98.0), 0xFFFFFF, 0.95);
                for (i, old) in olds.iter().take(COPIES).enumerate() {
                    let top = 100.0 + i as f32 * COPY;
                    let more = olds.len() - COPIES.min(olds.len());
                    let last = more > 0 && i == COPIES - 1;
                    ink(&self.brush, 0xFFFFFF, 0.07 * k);
                    round_box(t, &brush, at(x0, top, x1, top + COPY - 3.0), 7.0 * s);
                    let (path, what) = if last { (format!("and {} more", more + 1), String::new()) } else { (short_path(&old.path), old.what.clone()) };
                    say(&path, &fonts.time, at(x0 + 10.0, top + 1.0, x1 - 70.0, top + COPY - 4.0), 0xFFFFFF, 0.8);
                    say(&what, &fonts.time, at(x1 - 62.0, top + 1.0, x1 - 6.0, top + COPY - 4.0), 0xFFFFFF, 0.45);
                }
                let y = 100.0 + olds.len().min(COPIES) as f32 * COPY + 6.0;
                let (no, yes, note) = if olds.len() == 1 { ("Keep it", "Delete it", "It goes to the Recycle Bin. Your settings are kept.") } else { ("Keep them", "Delete them", "They go to the Recycle Bin. Your settings are kept.") };
                answers(y, no, yes, true);
                say(note, &fonts.small_center, at(x0, y + 41.0, x1, y + 57.0), 0x98989F, 1.0);
                close_at = Some(());
            } else if self.step == Step::Done {
                if self.stuck > 0 {
                    say("An old copy is in use and is still there", &fonts.small_center, at(x0, 176.0, x1, 194.0), 0xFBBF24, 1.0);
                }
                // The tick pops in: a little past its size, and back.
                let p = (self.said / 0.42).clamp(0.0, 1.0);
                let pop = 1.0 - (1.0 - p).powi(3) * (1.0 - 2.4 * p);
                ink(&self.brush, CAMERA_GREEN, k * (p * 3.0).min(1.0));
                self.gfx.icon(t, Icon::Check, mid, 122.0 * s, 34.0 * pop.max(0.0) * s, &brush);
                say(&if install { format!("Installed {}", short(self.there.as_deref().unwrap_or_default())) } else { "Removed".into() }, &fonts.ring_big, at(x0, 146.0, x1, 172.0), 0xFFFFFF, 1.0);
            } else {
                let idle = matches!(self.step, Step::Ask | Step::Failed(_));
                // The switch's row.
                let row = at(x0, 86.0, x1, 132.0);
                ink(&self.brush, 0xFFFFFF, (0.07 + 0.06 * glow(Spot::Switch)) * k);
                round_box(t, &brush, row, 12.0 * s);
                let (name, note) = if install { ("Start with Windows", "OpenNotch is there as soon as you sign in") } else { ("Keep my settings", "For when you come back") };
                say(name, &fonts.pill, at(x0 + 14.0, 91.0, x1 - 60.0, 111.0), 0xFFFFFF, 0.95);
                say(note, &fonts.time, at(x0 + 14.0, 109.0, x1 - 60.0, 127.0), 0xFFFFFF, 0.45);
                sheet::switch(t, &self.brush, s, left / s + x1 - 12.0, 109.0, self.knob.value / 100.0, k);
                // Which version: the newest, or back to an earlier one.
                let chosen = self.offer();
                let ends = [(Spot::Older, x1 - 154.0, Icon::ChevronLeft, self.pick < self.oldest()), (Spot::Newer, x1 - 38.0, Icon::ChevronRight, self.pick > 0)];
                if install {
                    ink(&self.brush, 0xFFFFFF, 0.07 * k);
                    round_box(t, &brush, at(x0, 138.0, x1, 184.0), 12.0 * s);
                    say("Version", &fonts.pill, at(x0 + 14.0, 143.0, x1 - 160.0, 163.0), 0xFFFFFF, 0.95);
                    let reached = !matches!(update::newest(Duration::ZERO), Some(update::State::Failed(_)));
                    say(chosen.note(self.there.as_deref(), reached), &fonts.time, at(x0 + 14.0, 161.0, x1 - 160.0, 179.0), 0xFFFFFF, 0.45);
                    say(short(chosen.version()), &fonts.ring_value, at(x1 - 126.0, 147.0, x1 - 38.0, 175.0), 0xFFFFFF, 0.95);
                    for (spot, x, icon, there) in ends {
                        let r = at(x, 147.0, x + 28.0, 175.0);
                        ink(&self.brush, 0xFFFFFF, (0.08 + 0.12 * glow(spot)) * k * if there { 1.0 } else { 0.5 });
                        round_box(t, &brush, r, 9.0 * s);
                        ink(&self.brush, 0xFFFFFF, k * if there { 0.95 } else { 0.25 });
                        self.gfx.icon(t, icon, (r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0, 12.0 * s, &brush);
                        if there && idle {
                            spots.push((r, spot));
                        }
                    }
                }
                // The button, and a line under it.
                let down = if install { LESS } else { 0.0 };
                let go = at(x0, 142.0 + down, x1, 178.0 + down);
                let (fill, words) = if install { (0xFFFFFF, 0x000000) } else { (DAY_RED, 0xFFFFFF) };
                ink(&self.brush, fill, k * if idle { 0.88 + 0.12 * glow(Spot::Go) } else { 0.3 });
                round_box(t, &brush, go, 18.0 * s);
                if let Step::Loading(done) = self.step {
                    // How much of it is here fills the button.
                    t.PushAxisAlignedClip(&rect(go.left, go.top, go.left + (go.right - go.left) * done as f32 / 100.0, go.bottom), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                    ink(&self.brush, fill, 0.6 * k);
                    round_box(t, &brush, go, 18.0 * s);
                    t.PopAxisAlignedClip();
                }
                let label = match (self.step, self.job) {
                    (Step::Loading(done), _) => format!("Downloading, {done}%"),
                    (Step::Working, Job::Install) => "Installing…".into(),
                    (Step::Working, _) => "Removing…".into(),
                    (_, Job::Remove) => "Remove".into(),
                    _ => chosen.button(self.there.as_deref()),
                };
                say(&label, &fonts.ring_value, go, words, 1.0);
                let (line, hex) = match self.step {
                    Step::Failed(why) => (why, 0xFBBF24),
                    _ if self.clear => (if olds.len() == 1 { "Your old copy goes to the Recycle Bin. Your settings are kept." } else { "Your old copies go to the Recycle Bin. Your settings are kept." }, 0x98989F),
                    _ if self.olds.as_ref().is_some_and(Vec::is_empty) && self.used => ("No old copies found. Your settings are kept.", 0x98989F),
                    _ if install => ("For you only. No administrator rights needed.", 0x6E6E73),
                    _ => ("", 0),
                };
                say(line, &fonts.small_center, at(x0, 183.0 + down, x1, 199.0 + down), hex, 1.0);
                if idle {
                    close_at = Some(());
                    spots.extend([(row, Spot::Switch), (go, Spot::Go)]);
                }
            }
            if close_at.is_some() {
                let close = at(OPEN.0 - 40.0, 14.0, OPEN.0 - 14.0, 40.0);
                ink(&self.brush, look::mix(0x2C2C2E, DAY_RED, glow(Spot::Close)), k);
                round_box(t, &brush, close, 13.0 * s);
                ink(&self.brush, 0xFFFFFF, 0.95 * k);
                self.gfx.icon(t, Icon::Close, (close.left + close.right) / 2.0, (close.top + close.bottom) / 2.0, 10.0 * s, &brush);
                spots.push((close, Spot::Close));
            }
            t.SetTransform(&Matrix3x2::identity());
            t.PopLayer();
        });
        self.spots = if self.leaving { Vec::new() } else { spots };
        if drawn.is_ok() {
            let _ = self.sheet.show(Some(self.at), 1.0);
        }
    }

    /// How many steps back the first version is.
    fn oldest(&self) -> usize {
        self.earlier.len() + found_newer(update::newest(Duration::ZERO)).is_some() as usize
    }

    fn hover(&mut self, at: Option<(f32, f32)>) {
        self.hover = at.and_then(|(x, y)| self.spots.iter().find(|(r, _)| contains(r, x, y))).map(|s| s.1);
        for (i, g) in self.glow.iter_mut().enumerate() {
            g.set_target(if self.hover.is_some_and(|h| h as usize == i) { 100.0 } else { 0.0 }, spring::TOUCH);
        }
    }

    unsafe fn act(&mut self, what: Spot) {
        if matches!(self.step, Step::Working | Step::Loading(_) | Step::Done) || self.leaving {
            return;
        }
        let asking = matches!(self.step, Step::Ask | Step::Failed(_));
        match what {
            Spot::Close => self.leave(),
            // Enter: the answer that deletes nothing.
            Spot::No | Spot::Yes | Spot::Go if !asking => match (self.step, what == Spot::Yes) {
                (Step::Before, true) => {
                    self.used = true;
                    self.turn(Step::Looking);
                    self.found();
                }
                (Step::Before, false) => self.turn(Step::Ask),
                (Step::Copies, yes) => {
                    self.clear = yes;
                    self.turn(Step::Ask);
                }
                _ => {}
            },
            _ if !asking => {}
            Spot::No | Spot::Yes => {}
            Spot::Switch => {
                self.on = !self.on;
                self.knob.set_target(if self.on { 100.0 } else { 0.0 }, spring::MOVE);
            }
            Spot::Older => self.pick = (self.pick + 1).min(self.oldest()),
            Spot::Newer => self.pick = self.pick.saturating_sub(1),
            Spot::Go => {
                let (what, first) = (self.offer(), self.pick == 0);
                self.step = if what == Offer::This { Step::Working } else { Step::Loading(0) };
                self.hover(None);
                let (job, on, hwnd) = (self.job, self.on, self.sheet.hwnd.0 as isize);
                let olds = self.olds.clone().filter(|_| self.clear).unwrap_or_default();
                std::thread::spawn(move || {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    let tell = |done: u32| {
                        let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_LOADED, WPARAM(done as usize), LPARAM(0));
                    };
                    let done: Finished = if job == Job::Install {
                        // Clicked before GitHub had said which is the newest?
                        let what = if what == Offer::This && first { offer(0, found_newer(update::newest(ANSWERS)), &[]) } else { what };
                        install(on, what, &tell).map(|now| (now, oldcopies::recycle(&olds)))
                    } else {
                        remove(on).map(|_| Default::default())
                    };
                    let done = Box::into_raw(Box::new(done));
                    if PostMessageW(Some(HWND(hwnd as *mut _)), WM_DONE, WPARAM(0), LPARAM(done as isize)).is_err() {
                        drop(Box::from_raw(done));
                    }
                });
            }
        }
        self.draw();
    }
}

/// The app's own icon.
unsafe fn picture(t: &ID2D1RenderTarget, size: u32) -> Option<ID2D1Bitmap> {
    let instance: HINSTANCE = GetModuleHandleW(None).ok()?.into();
    let icon = HICON(LoadImageW(Some(instance), PCWSTR(std::ptr::without_provenance(1)), IMAGE_ICON, 128, 128, LR_DEFAULTCOLOR).ok()?.0);
    let pic = pics::Pics::new().ok().and_then(|p| p.icon(icon));
    let _ = DestroyIcon(icon);
    pic.and_then(|p| gfx::bitmap(t, &p.at_size(size), size).ok())
}

extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: `lparam` of WM_DONE and WM_FOUND is a Box given up by its thread, taken back once.
    unsafe {
        let at = Some(window::mouse_pos(lparam));
        match msg {
            WM_MOUSEMOVE => {
                dock_view::watch_leave(hwnd);
                with(|v| v.hover(at));
            }
            WM_MOUSELEAVE => {
                with(|v| v.hover(None));
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                with(|v| {
                    v.hover(at);
                    v.pressed = v.hover;
                });
            }
            WM_LBUTTONUP => {
                with(|v| {
                    v.hover(at);
                    if let Some(what) = v.pressed.take().filter(|p| v.hover == Some(*p)) {
                        v.act(what);
                    }
                });
            }
            WM_KEYDOWN => match VIRTUAL_KEY(wparam.0 as u16) {
                VK_ESCAPE => drop(with(|v| v.act(Spot::Close))),
                VK_RETURN => drop(with(|v| v.act(Spot::Go))),
                VK_SPACE => drop(with(|v| v.act(Spot::Switch))),
                VK_LEFT => drop(with(|v| v.act(Spot::Older))),
                VK_RIGHT => drop(with(|v| v.act(Spot::Newer))),
                _ => {}
            },
            WM_CLOSE => {
                with(|v| v.act(Spot::Close));
            }
            WM_LOADED => {
                with(|v| {
                    v.step = Step::Loading(wparam.0 as u32);
                    v.draw()
                });
            }
            WM_DONE => {
                let done = *Box::from_raw(lparam.0 as *mut Finished);
                with(|v| {
                    v.step = match done {
                        Ok((now, stuck)) => {
                            (v.there, v.stuck) = (Some(now), stuck);
                            Step::Done
                        }
                        Err(why) => Step::Failed(why),
                    };
                    v.draw()
                });
            }
            WM_NEWEST => {
                with(|v| {
                    if v.pick > 0 && found_newer(update::newest(Duration::ZERO)).is_some() {
                        v.pick += 1; // the same one as before
                    }
                    v.draw()
                });
            }
            WM_FOUND => {
                let olds = *Box::from_raw(lparam.0 as *mut Vec<Old>);
                with(|v| {
                    v.olds = Some(olds);
                    v.found();
                    v.draw()
                });
            }
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
#[path = "tests/setup.rs"]
mod tests;
