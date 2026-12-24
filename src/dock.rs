//! The taskbar behind our dock (dock_view.rs draws it). Windows' own taskbar stays where it is,
//! invisible and out of the pointer's way, and its app buttons stay the real thing: a thread
//! here asks Windows where they are and what they say (UI Automation), when the app in front
//! changes and every few seconds. Nothing in Windows' settings changes.
//!
//! It's given back when this is switched off or OpenNotch closes. A crash or a kill can't do
//! that, so a second copy of OpenNotch does nothing but wait for this one to end (`guarding`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::core::{w, Interface, Result, BOOL, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, GetWindowRgnBox, MonitorFromWindow, SetWindowRgn, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, RGN_ERROR};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::{IShellItem, IShellItem2, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::audio::take_string;
use crate::pics::{Pic, Pics};

/// With nothing going on, look this often.
const IDLE: Duration = Duration::from_secs(3);
/// Make sure this often that Explorer hasn't brought its taskbar back.
const HOLD: Duration = Duration::from_millis(300);
/// After something happened: straight away, and as the buttons slide into place.
const LOOKS_MS: [u64; 5] = [0, 150, 400, 1000, 1900];
/// Windows' previews come up, some more than once, within this many looks, 60 ms apart.
const TIDY_LOOKS: usize = 18;
/// How we're started to look after the taskbar: with this and the number of the copy to watch.
const GUARD: &str = "--guard-taskbar";
/// All but clear.
const CLEAR: u8 = 1;
/// The button for the apps that don't fit.
pub(crate) const MORE: &str = "more";

const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
const LINK_TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xB9B4B3FC_2B51_4A42_B5D8_324146AFCF25), pid: 2 };

/// The taskbar we've hidden (0: none), for putting it back if we crash.
static HIDDEN: AtomicIsize = AtomicIsize::new(0);

/// The dock hides: windows may use the space the invisible taskbar takes.
static WIDE: AtomicBool = AtomicBool::new(false);

/// Let maximised windows reach the screen's bottom, or keep them above the taskbar again.
pub(crate) unsafe fn widen(on: bool) {
    let was = WIDE.swap(on, Ordering::SeqCst);
    if on || was {
        fit_windows(on);
    }
}

/// Set where maximised windows end, unless that's so already. Nobody is told: Explorer would put
/// it back at once. It does so by itself now and then, so this is called again and again.
/// (With the taskbar on auto-hide, which would do the same, Explorer doesn't list its apps.)
unsafe fn fit_windows(wide: bool) {
    let Some(bar) = taskbar() else { return };
    let screen = MonitorFromWindow(bar, MONITOR_DEFAULTTOPRIMARY);
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let mut r = RECT::default();
    if !GetMonitorInfoW(screen, &mut info).as_bool() || GetWindowRect(bar, &mut r).is_err() || r.bottom < info.rcMonitor.bottom {
        return; // not at the bottom
    }
    let (from, to) = (info.rcWork.bottom, if wide { info.rcMonitor.bottom } else { r.top });
    if from == to {
        return;
    }
    let mut area = RECT { bottom: to, ..info.rcWork };
    if SystemParametersInfoW(SPI_SETWORKAREA, 0, Some((&mut area as *mut RECT).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_err() {
        return;
    }
    // Those already maximised don't notice.
    for w in open_windows().iter().map(|w| HWND(w.hwnd as *mut _)).filter(|h| IsZoomed(*h).as_bool() && MonitorFromWindow(*h, MONITOR_DEFAULTTOPRIMARY) == screen) {
        let mut r = RECT::default();
        if GetWindowRect(w, &mut r).is_ok() {
            if let Some(bottom) = stretched(r.bottom, from, to) {
                let _ = SetWindowPos(w, None, r.left, r.top, r.right - r.left, bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            }
        }
    }
}

/// Where a maximised window should end now that all of them do at `to`, not `from`. They reach a
/// little past it with their borders; one that ends elsewhere is left alone.
fn stretched(bottom: i32, from: i32, to: i32) -> Option<i32> {
    ((bottom - from).abs() <= 24).then_some(bottom + to - from)
}

/// One app on the taskbar.
#[derive(Clone, Default)]
pub(crate) struct Button {
    /// The app's ID (its AppUserModelID, or its path).
    pub(crate) id: String,
    pub(crate) name: String,
    /// On the screen, px.
    pub(crate) rect: RECT,
    pub(crate) running: u32,
    /// It has something new to show.
    pub(crate) badge: bool,
    /// Its windows, always in the same order, with their titles.
    pub(crate) windows: Vec<(isize, String)>,
    pub(crate) pic: Option<Arc<Pic>>,
    /// What starts it. Empty: only Windows' own menu does.
    pub(crate) starts: String,
    /// Its program, if known.
    pub(crate) target: Option<String>,
}

impl PartialEq for Button {
    fn eq(&self, o: &Button) -> bool {
        let rest = |b: &Button| (b.pic.is_some(), b.running, b.badge, b.rect);
        self.id == o.id && self.name == o.name && self.windows == o.windows && rest(self) == rest(o)
    }
}

/// What the taskbar holds now. No buttons: it's in use as it is, and there's no dock.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct Taskbar {
    pub(crate) rect: RECT,
    pub(crate) buttons: Vec<Button>,
}

enum Say {
    Look,
    /// Open Windows' own menu of that app's button; of the "more apps" one, its list.
    Menu(String),
    /// That menu closed.
    Tidy,
    Stop,
}

pub(crate) struct Dock {
    say: Sender<Say>,
    thread: Option<JoinHandle<()>>,
    pub(crate) now: Arc<Mutex<Taskbar>>,
    guard: Option<std::process::Child>,
}

impl Dock {
    /// `tell` gets `msg` whenever something on the taskbar changes.
    pub(crate) fn start(tell: HWND, msg: u32) -> Dock {
        let (say, said) = channel();
        let now = Arc::new(Mutex::new(Taskbar::default()));
        let (ours, tell) = (now.clone(), tell.0 as isize);
        let told = move || {
            // SAFETY: a plain message; a window that's gone just fails.
            let _ = unsafe { PostMessageW(Some(HWND(tell as *mut _)), msg, WPARAM(0), LPARAM(0)) };
        };
        let thread = std::thread::Builder::new().name("dock".into()).spawn(move || unsafe { run(said, &ours, told) }).ok();
        let guard = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args([GUARD, &std::process::id().to_string()]).spawn()).ok();
        Dock { say, thread, now, guard }
    }

    /// An app may have opened or closed.
    pub(crate) fn look(&self) {
        let _ = self.say.send(Say::Look);
    }

    /// Windows' menu closed, and the taskbar shows the app's previews as if you were on it.
    pub(crate) fn tidy(&self) {
        let _ = self.say.send(Say::Tidy);
    }

    /// Open Windows' own menu for an app: its recent files, pin, close.
    pub(crate) fn menu(&self, id: &str) {
        let _ = self.say.send(Say::Menu(id.to_string()));
    }
}

impl Drop for Dock {
    fn drop(&mut self) {
        let _ = self.say.send(Say::Stop);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join(); // it puts the taskbar back first
        }
        if let Some(mut guard) = self.guard.take() {
            let _ = guard.kill();
            let _ = guard.wait();
        }
    }
}

/// We're crashing: give the taskbar back.
pub(crate) fn emergency() {
    let bar = HIDDEN.swap(0, Ordering::SeqCst);
    if bar != 0 {
        // SAFETY: plain calls; a window that's gone just fails.
        unsafe { give_back(HWND(bar as *mut _)) };
    }
}

/// Were we started only to look after the taskbar? Then do so until the other copy ends.
pub(crate) fn guarding() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(GUARD) {
        return false;
    }
    let Some(pid) = args.next().and_then(|p| p.parse().ok()) else { return true };
    // SAFETY: waits for a process, then plain calls on the taskbar's window.
    unsafe {
        if let Ok(other) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(other, INFINITE);
            let _ = CloseHandle(other);
            if let Some(bar) = taskbar().filter(|b| is_changed(*b)) {
                give_back(bar);
            }
            fit_windows(false);
        }
    }
    true
}

unsafe fn style(bar: HWND) -> WINDOW_EX_STYLE {
    WINDOW_EX_STYLE(GetWindowLongPtrW(bar, GWL_EXSTYLE) as u32)
}

/// Can't it be seen, by what Windows says of its opacity? Explorer resets that as it starts: it
/// then reads 0, but isn't in use.
fn unseen(flags: LAYERED_WINDOW_ATTRIBUTES_FLAGS, alpha: u8) -> bool {
    flags.contains(LWA_ALPHA) && alpha <= CLEAR
}

/// Have we changed it? Only we let the pointer through it, so that must never stay behind.
unsafe fn is_changed(bar: HWND) -> bool {
    style(bar).contains(WS_EX_TRANSPARENT)
}

unsafe fn hide(bar: HWND) {
    let want = style(bar) | WS_EX_TRANSPARENT | WS_EX_LAYERED;
    if style(bar) != want {
        SetWindowLongPtrW(bar, GWL_EXSTYLE, want.0 as isize);
    }
    let (mut alpha, mut flags) = (255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
    if GetLayeredWindowAttributes(bar, None, Some(&mut alpha), Some(&mut flags)).is_err() || !unseen(flags, alpha) {
        let _ = SetLayeredWindowAttributes(bar, COLORREF(0), CLEAR, LWA_ALPHA);
    }
    HIDDEN.store(bar.0 as isize, Ordering::SeqCst);
}

unsafe fn give_back(bar: HWND) {
    let _ = SetLayeredWindowAttributes(bar, COLORREF(0), 255, LWA_ALPHA);
    SetWindowLongPtrW(bar, GWL_EXSTYLE, (style(bar) & !(WS_EX_LAYERED | WS_EX_TRANSPARENT)).0 as isize);
    HIDDEN.store(0, Ordering::SeqCst);
}

/// Windows' own taskbar, not a window of the same name: ours (tray_host.rs), or another copy's,
/// which would pass our messages straight back.
pub(crate) unsafe fn taskbar() -> Option<HWND> {
    let mut explorer = 0;
    GetWindowThreadProcessId(GetShellWindow(), Some(&mut explorer));
    let mut after = None;
    loop {
        let found = FindWindowExW(None, after, w!("Shell_TrayWnd"), PCWSTR::null()).ok().filter(|h| !h.is_invalid())?;
        let mut pid = 0;
        GetWindowThreadProcessId(found, Some(&mut pid));
        if pid == explorer || explorer == 0 && pid != std::process::id() {
            return Some(found);
        }
        after = Some(found);
    }
}

/// Windows' own window previews. Alt+Tab and Task View are windows of the same kind and size, but
/// have the keyboard.
unsafe fn previews() -> Option<HWND> {
    let mut after = None;
    loop {
        let found = FindWindowExW(None, after, w!("XamlExplorerHostIslandWindow"), PCWSTR::null()).ok().filter(|h| !h.is_invalid())?;
        if IsWindowVisible(found).as_bool() && GetForegroundWindow() != found {
            return Some(found);
        }
        after = Some(found);
    }
}

/// "Automatically hide the taskbar" is on: it has to notice the pointer itself, so it's left alone.
unsafe fn hides_itself() -> bool {
    let mut data = [0u8; 128];
    let mut size = data.len() as u32;
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StuckRects3");
    RegGetValueW(HKEY_CURRENT_USER, key, w!("Settings"), RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr().cast()), Some(&mut size)).is_ok() && data[8] & 1 != 0
}

unsafe fn run(said: Receiver<Say>, now: &Mutex<Taskbar>, tell: impl Fn()) {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let mut finder: Option<Finder> = None;
    let mut due: Vec<Instant> = LOOKS_MS.map(|ms| Instant::now() + Duration::from_millis(ms)).to_vec();
    let mut looked = Instant::now();
    loop {
        let t = Instant::now();
        let wait = due.iter().min().map_or(HOLD, |d| d.saturating_duration_since(t)).min(HOLD);
        match said.recv_timeout(wait) {
            Ok(Say::Stop) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(Say::Look) => due = LOOKS_MS.map(|ms| Instant::now() + Duration::from_millis(ms)).to_vec(),
            Ok(Say::Menu(id)) => {
                if let (Some(finder), Some(bar)) = (&finder, taskbar()) {
                    let _ = finder.menu(bar, &id);
                }
            }
            Ok(Say::Tidy) => {
                for _ in 0..TIDY_LOOKS {
                    std::thread::sleep(Duration::from_millis(60));
                    if let Some(previews) = previews() {
                        // Windows shows them again by itself when it has reason to.
                        let _ = ShowWindowAsync(previews, SW_HIDE);
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
        let t = Instant::now();
        if due.iter().all(|d| *d > t) && looked.elapsed() < IDLE {
            if let Some(bar) = taskbar().filter(|b| b.0 as isize == HIDDEN.load(Ordering::SeqCst)) {
                hide(bar);
                if WIDE.load(Ordering::SeqCst) {
                    fit_windows(true);
                }
            }
            continue;
        }
        looked = t;
        due.retain(|d| *d > t);
        if finder.is_none() {
            finder = Finder::new().ok();
        }
        // None: Explorer is restarting, or busy; what we know stays.
        let (Some(finder), Some(bar)) = (&mut finder, taskbar()) else { continue };
        let found = if hides_itself() { Some(Taskbar::default()) } else { finder.look(bar) };
        let Some(found) = found else { continue };
        let empty = found.buttons.is_empty();
        let changed = now.lock().is_ok_and(|mut was| {
            let changed = *was != found;
            *was = found;
            changed
        });
        if changed {
            tell();
        }
        if !empty {
            hide(bar);
        } else if is_changed(bar) {
            give_back(bar);
        }
    }
    if let Some(bar) = taskbar().filter(|b| is_changed(*b)) {
        give_back(bar);
    }
}

/// What doesn't change about an app.
#[derive(Clone, Default)]
struct Facts {
    name: Option<String>,
    /// The program behind its shortcut.
    target: Option<String>,
    pic: Option<Arc<Pic>>,
    starts: String,
}

/// Finds the taskbar's buttons.
struct Finder {
    uia: IUIAutomation,
    all: IUIAutomationCondition,
    /// What to fetch with them, in one go.
    want: IUIAutomationCacheRequest,
    pics: Pics,
    facts: HashMap<String, Facts>,
}

impl Finder {
    unsafe fn new() -> Result<Finder> {
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let want = uia.CreateCacheRequest()?;
        for p in [UIA_ClassNamePropertyId, UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_NamePropertyId, UIA_HelpTextPropertyId] {
            want.AddProperty(p)?;
        }
        Ok(Finder { all: uia.CreateTrueCondition()?, uia, want, pics: Pics::new()?, facts: HashMap::new() })
    }

    unsafe fn look(&mut self, bar: HWND) -> Option<Taskbar> {
        // A smaller outline is from a version that trimmed the taskbar, cut short.
        if GetWindowRgnBox(bar, &mut RECT::default()) != RGN_ERROR {
            SetWindowRgn(bar, None, true);
        }
        let mut rect = RECT::default();
        let _ = GetWindowRect(bar, &mut rect);
        let mut buttons = self.buttons(bar).ok()?;
        let open = open_windows();
        for b in &mut buttons {
            if b.id == MORE {
                continue;
            }
            let facts = match self.facts.get(&b.id) {
                Some(f) if f.pic.is_some() => f.clone(),
                _ => {
                    let f = self.facts(&b.id, &open);
                    self.facts.insert(b.id.clone(), f.clone());
                    f
                }
            };
            let said = std::mem::take(&mut b.name);
            (b.name, b.running) = read_name(&said, facts.name.as_deref());
            (b.pic, b.starts, b.target) = (facts.pic, facts.starts, facts.target.clone());
            if b.running > 0 {
                let target = facts.target.as_deref();
                b.windows = open.iter().filter(|w| belongs(&b.id, &b.name, target, w)).map(|w| (w.hwnd, w.title.clone())).collect();
                if b.windows.is_empty() {
                    // A name of its own for its shortcut only: the program's file has to do.
                    b.windows = open.iter().filter(|w| alike(&b.name, w)).map(|w| (w.hwnd, w.title.clone())).collect();
                }
                b.windows.sort_by_key(|w| w.0); // not changing places as you switch
            }
        }
        Some(Taskbar { rect, buttons })
    }

    unsafe fn buttons(&self, bar: HWND) -> Result<Vec<Button>> {
        let found = self.uia.ElementFromHandle(bar)?.FindAllBuildCache(TreeScope_Descendants, &self.all, &self.want)?;
        let mut out = Vec::new();
        for i in 0..found.Length()? {
            let e = found.GetElement(i)?;
            let rect = e.CachedBoundingRectangle()?;
            if let Some(id) = app_id(&e.CachedClassName()?.to_string(), &e.CachedAutomationId()?.to_string()).filter(|_| rect.right > rect.left) {
                out.push(Button { id, name: e.CachedName()?.to_string(), rect, badge: e.CachedHelpText().is_ok_and(|h| !h.is_empty()), ..Default::default() });
            }
        }
        Ok(out)
    }

    unsafe fn menu(&self, bar: HWND, id: &str) -> Result<()> {
        let found = self.uia.ElementFromHandle(bar)?.FindAllBuildCache(TreeScope_Descendants, &self.all, &self.want)?;
        for i in 0..found.Length()? {
            let e = found.GetElement(i)?;
            if app_id(&e.CachedClassName()?.to_string(), &e.CachedAutomationId()?.to_string()).as_deref() != Some(id) {
                continue;
            }
            if id == MORE {
                return e.GetCurrentPattern(UIA_InvokePatternId)?.cast::<IUIAutomationInvokePattern>()?.Invoke();
            }
            return e.cast::<IUIAutomationElement3>()?.ShowContextMenu();
        }
        Ok(())
    }

    /// An app's name, program and picture, from Windows' list of apps, else from its file, else
    /// from its window.
    unsafe fn facts(&self, id: &str, open: &[Open]) -> Facts {
        let item = |path: &str| SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(path), None).ok();
        let path = crate::apps::real_path(id);
        let listed = item(&format!("shell:AppsFolder\\{id}"));
        let mut facts = Facts {
            name: listed.as_ref().and_then(|i| take_string(i.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?)),
            target: path.clone().or_else(|| take_string(listed.as_ref()?.cast::<IShellItem2>().ok()?.GetString(&LINK_TARGET).ok()?)),
            pic: None,
            starts: if listed.is_some() { format!("shell:AppsFolder\\{id}") } else { path.clone().unwrap_or_default() },
        };
        facts.pic = listed.or_else(|| item(path.as_deref()?)).and_then(|i| crate::apps::picture(&self.pics, &i)).map(Arc::new);
        if facts.pic.is_none() {
            let window = open.iter().find(|w| belongs(id, "", facts.target.as_deref(), w)).map(|w| HWND(w.hwnd as *mut _));
            facts.pic = window.and_then(|h| {
                let mut icon = 0usize;
                SendMessageTimeoutW(h, WM_GETICON, WPARAM(ICON_BIG as usize), LPARAM(0), SMTO_ABORTIFHUNG, 100, Some(&mut icon));
                let icon = if icon != 0 { icon } else { GetClassLongPtrW(h, GCLP_HICON) };
                (icon != 0).then(|| self.pics.icon(HICON(icon as *mut _))).flatten().map(Arc::new)
            });
        }
        facts
    }
}

/// The app a taskbar element is for, if it's an app's button (or the "more apps" one), not
/// Start, search or the clock's side.
fn app_id(class: &str, id: &str) -> Option<String> {
    if class.contains("TaskListButton") {
        return Some(id.trim_start_matches("Appid:").trim().to_string()).filter(|id| !id.is_empty());
    }
    (id.contains("Overflow") && !class.contains("SystemTray")).then(|| MORE.to_string())
}

/// A button says "Apple Music - 1 running window pinned", in Windows' language: the app's name,
/// and how many of its windows are open. `name` is the app's own, if known.
fn read_name(said: &str, name: Option<&str>) -> (String, u32) {
    let rest = name.and_then(|n| said.strip_prefix(n));
    let (name, rest) = match (name, rest) {
        (Some(n), Some(rest)) => (n.to_string(), rest),
        _ => match said.rsplit_once(" - ") {
            Some((n, rest)) if rest.contains(|c: char| c.is_ascii_digit()) => (n.to_string(), rest),
            _ => (name.unwrap_or(said).to_string(), ""),
        },
    };
    let digits: String = rest.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit()).collect();
    (name, digits.parse().unwrap_or(0))
}

/// A window you could switch to.
#[derive(Default)]
struct Open {
    hwnd: isize,
    title: String,
    /// The app it says it belongs to, or its package's.
    app: String,
    path: String,
}

/// Is it one of this app's? `target`: the program behind the app's shortcut.
fn belongs(id: &str, name: &str, target: Option<&str>, w: &Open) -> bool {
    if !w.app.is_empty() {
        return w.app.eq_ignore_ascii_case(id);
    }
    let path = w.path.to_lowercase();
    if id.eq_ignore_ascii_case("Microsoft.Windows.Explorer") {
        return path.ends_with("\\explorer.exe");
    }
    let Some(target) = target.map(str::to_lowercase) else { return false };
    if path == target {
        return true;
    }
    // Starters and updaters sit beside the real program, or above it.
    let folder = target.rfind('\\').map_or("", |i| &target[..=i]);
    folder.matches('\\').count() > 2 && path.starts_with(folder) && alike(name, w)
}

/// The program's file is called like the app: "opera.exe" and "Opera GX Browser".
fn alike(name: &str, w: &Open) -> bool {
    let stem = w.path.rsplit('\\').next().unwrap_or("").to_lowercase();
    let stem = stem.trim_end_matches(".exe");
    let squeezed: String = name.to_lowercase().split_whitespace().collect();
    w.app.is_empty() && stem.len() > 2 && (squeezed.contains(stem) || !squeezed.is_empty() && stem.contains(&squeezed))
}

/// The front-most window that isn't minimised.
pub(crate) unsafe fn top_window() -> Option<HWND> {
    open_windows().iter().map(|w| HWND(w.hwnd as *mut _)).find(|h| !IsIconic(*h).as_bool())
}

/// The windows Alt+Tab would show, in front first.
unsafe fn open_windows() -> Vec<Open> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        let out = &mut *(out.0 as *mut Vec<Open>);
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
        let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        let listed = ex.contains(WS_EX_APPWINDOW) || !owned && !ex.contains(WS_EX_TOOLWINDOW);
        let mut title = [0u16; 200];
        let n = GetWindowTextW(h, &mut title).max(0) as usize;
        if !IsWindowVisible(h).as_bool() || cloaked != 0 || !listed || n == 0 {
            return true.into();
        }
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        let mut app = SHGetPropertyStoreForWindow::<IPropertyStore>(h).and_then(|s| s.GetValue(&APP_ID)).map(|v| v.to_string()).unwrap_or_default();
        if app.is_empty() {
            if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
                let mut id = [0u16; 300];
                let mut len = id.len() as u32;
                if GetApplicationUserModelId(p, &mut len, Some(PWSTR(id.as_mut_ptr()))).is_ok() && len > 0 {
                    app = String::from_utf16_lossy(&id[..len as usize - 1]);
                }
                let _ = CloseHandle(p);
            }
        }
        out.push(Open { hwnd: h.0 as isize, title: String::from_utf16_lossy(&title[..n]), app, path: crate::privacy::process_path(pid).unwrap_or_default() });
        true.into()
    }
    let mut out = Vec::new();
    let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut Vec<Open> as isize));
    out
}

#[cfg(test)]
#[path = "tests/dock.rs"]
mod tests;
