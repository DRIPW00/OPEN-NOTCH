//! The taskbar behind our dock (dock_view.rs draws it). Windows' own taskbar stays where it is,
//! invisible and out of the pointer's way, and its app buttons stay the real thing: a thread
//! here asks Windows where they are and what they say (UI Automation), when the app in front
//! changes and every few seconds. Nothing in Windows' settings changes.
//!
//! It's given back when this is switched off or OpenNotch closes. A crash or a kill can't do
//! that, so a second copy of OpenNotch does nothing but wait for this one to end (`guarding`).

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::core::{w, IUnknown, IUnknown_Vtbl, Interface, Result, BOOL, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, GetWindowRgnBox, MonitorFromWindow, SetWindowRgn, MONITORINFO, MONITOR_DEFAULTTOPRIMARY, RGN_ERROR};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{IEnumFullIDList, SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::audio::take_string;
use crate::helper::{Facts, Helper};
use crate::pics::{Pic, Pics};

/// With nothing going on, look this often.
const IDLE: Duration = Duration::from_secs(3);
/// Make sure this often that Explorer hasn't brought its taskbar back.
const HOLD: Duration = Duration::from_millis(300);
/// In game mode only that the taskbar stays out of sight.
const HOLD_AT_REST: Duration = Duration::from_secs(2);
/// After something happened: straight away, and as the buttons slide into place.
const LOOKS_MS: [u64; 5] = [0, 150, 400, 1000, 1900];
/// An app without a picture is asked for it again after this long, then twice as long, and so on.
const RETRY: Duration = Duration::from_millis(400);
/// Windows' previews come up, some more than once, within this many looks, 60 ms apart.
const TIDY_LOOKS: usize = 18;
/// How we're started to look after the taskbar: with this and the number of the copy to watch.
const GUARD: &str = "--guard-taskbar";
/// All but clear.
const CLEAR: u8 = 1;
/// The button for the apps that don't fit.
pub(crate) const MORE: &str = "more";
/// Our own Start button.
pub(crate) const START: &str = "start";

const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
/// What knows the pins of Windows' taskbar. Not documented; Chrome and Firefox use it as well.
const TASKBAND_PIN: GUID = GUID::from_u128(0x90AA3A4E_1CBA_4233_B8BB_535773D48449);

#[windows_core::interface("0DD79AE2-D156-45D4-9EEB-3B549769E940")]
unsafe trait IPinnedList3: IUnknown {
    fn enum_objects(&self, all: *mut *mut c_void) -> HRESULT;
    fn get_pinnable_info(&self, item: *mut c_void, how: i32, a: *mut *mut c_void, b: *mut *mut c_void, name: *mut PWSTR, can: *mut i32) -> HRESULT;
    fn is_pinnable(&self, item: *mut c_void, how: i32) -> HRESULT;
    fn resolve(&self, window: *mut c_void, how: u32, item: *const ITEMIDLIST, to: *mut *mut ITEMIDLIST) -> HRESULT;
    fn legacy_modify(&self, from: *const ITEMIDLIST, to: *const ITEMIDLIST) -> HRESULT;
    fn get_change_count(&self, n: *mut u32) -> HRESULT;
    fn is_pinned(&self, item: *const ITEMIDLIST) -> HRESULT;
    fn get_pinned_item(&self, item: *const ITEMIDLIST, to: *mut *mut ITEMIDLIST) -> HRESULT;
    fn app_id_of(&self, item: *const ITEMIDLIST, id: *mut PWSTR) -> HRESULT;
}

/// What Windows' taskbar itself asks which button a window goes under. Not documented either.
const APP_RESOLVER: GUID = GUID::from_u128(0x660B90C8_73A9_4B58_8CAE_355B7F55341B);

#[windows_core::interface("DE25675A-72DE-44B4-9373-05170450C140")]
unsafe trait IApplicationResolver: IUnknown {
    fn id_for_shortcut(&self, item: *mut c_void, id: *mut PWSTR) -> HRESULT;
    fn id_for_shortcut_object(&self, link: *mut c_void, item: *mut c_void, id: *mut PWSTR) -> HRESULT;
    fn id_for_window(&self, window: HWND, id: *mut PWSTR, no_pins: *mut BOOL, its_own: *mut BOOL, embedded: *mut BOOL) -> HRESULT;
}

/// The taskbar we've hidden (0: none), for putting it back if we crash.
static HIDDEN: AtomicIsize = AtomicIsize::new(0);
/// Ours is in its place (Settings > Dock, Start menu); without it Windows' own can be seen.
static WANT: AtomicBool = AtomicBool::new(true);

pub(crate) fn stand_in(on: bool) {
    WANT.store(on, Ordering::SeqCst);
}

/// The dock hides: windows may use the space the invisible taskbar takes.
static WIDE: AtomicBool = AtomicBool::new(false);

/// Let maximised windows reach the screen's bottom, or keep them above the taskbar again.
pub(crate) unsafe fn widen(on: bool) {
    let was = WIDE.swap(on, Ordering::SeqCst);
    if on || was {
        fit_windows();
    }
}

/// Our dock is this tall, px, and not as the taskbar; 0: as that.
static TALL: AtomicI32 = AtomicI32::new(0);
/// Where we had windows end last, from the screen's top; 0: nowhere yet.
static ENDS: AtomicI32 = AtomicI32::new(0);

/// Keep maximised windows above a dock that isn't as tall as the taskbar.
pub(crate) unsafe fn stand(tall: i32) {
    if TALL.swap(tall, Ordering::SeqCst) != tall {
        fit_windows();
    }
}

/// Where windows should end, with the taskbar's top and the screen's bottom there.
fn ends_at(taskbar: i32, screen: i32, wide: bool, tall: i32) -> i32 {
    if wide { screen } else if tall > 0 { screen - tall } else { taskbar }
}

/// Set where maximised windows end, unless that's so already. Nobody is told: Explorer would put
/// it back at once. It does so by itself now and then, so this is called again and again.
/// (With the taskbar on auto-hide, which would do the same, Explorer doesn't list its apps.)
unsafe fn fit_windows() {
    let Some(bar) = taskbar() else { return };
    let screen = MonitorFromWindow(bar, MONITOR_DEFAULTTOPRIMARY);
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let mut r = RECT::default();
    if !GetMonitorInfoW(screen, &mut info).as_bool() || GetWindowRect(bar, &mut r).is_err() || r.bottom < info.rcMonitor.bottom {
        return; // not at the bottom
    }
    let (from, to) = (info.rcWork.bottom, ends_at(r.top, info.rcMonitor.bottom, WIDE.load(Ordering::SeqCst), TALL.load(Ordering::SeqCst)));
    // Somewhere else: another program keeps room for itself there.
    if from == to || from != r.top && from != info.rcMonitor.bottom && from != ENDS.load(Ordering::SeqCst) {
        return;
    }
    let mut area = RECT { bottom: to, ..info.rcWork };
    if SystemParametersInfoW(SPI_SETWORKAREA, 0, Some((&mut area as *mut RECT).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_err() {
        return;
    }
    ENDS.store(to, Ordering::SeqCst);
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
    /// It stays in the dock when it isn't running.
    pub(crate) pinned: bool,
    /// What starts it. Empty: only Windows' own menu does.
    pub(crate) starts: String,
    /// Its program, if known.
    pub(crate) target: Option<String>,
}

impl PartialEq for Button {
    fn eq(&self, o: &Button) -> bool {
        let rest = |b: &Button| (b.pic.is_some(), b.running, b.badge, b.pinned, b.rect);
        self.id == o.id && self.name == o.name && self.windows == o.windows && rest(self) == rest(o)
    }
}

/// What you pinned to our dock (`more`) and took off it (`fewer`), by ID. Windows' own taskbar
/// isn't changed: since 24H2 it says yes to programs that pin something, and does nothing.
#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct Pins {
    pub(crate) more: Vec<String>,
    pub(crate) fewer: Vec<String>,
}

impl Pins {
    pub(crate) fn set(&mut self, id: &str, on: bool) {
        self.more.retain(|p| !p.eq_ignore_ascii_case(id));
        self.fewer.retain(|p| !p.eq_ignore_ascii_case(id));
        if on { &mut self.more } else { &mut self.fewer }.push(id.to_string());
    }
}

fn has(list: &[String], id: &str) -> bool {
    list.iter().any(|p| p.eq_ignore_ascii_case(id))
}

/// From one button to the next. Some may be wider, with their names on them.
fn step(buttons: &[Button]) -> i32 {
    let wide = buttons[0].rect.right - buttons[0].rect.left;
    buttons.windows(2).map(|w| w[1].rect.left - w[0].rect.left).filter(|d| *d > 0).min().unwrap_or(wide)
}

/// ...with our Start button before them. Windows' own is there, so there's room.
pub(crate) fn with_start(mut buttons: Vec<Button>) -> Vec<Button> {
    if let Some(first) = buttons.first().map(|b| b.rect) {
        let rect = RECT { left: first.left - step(&buttons), right: first.left, ..first };
        buttons.insert(0, Button { id: START.into(), name: "Start".into(), rect, ..Default::default() });
    }
    buttons
}

/// The dock's own order: what Windows has pinned, less what you took off, then what you pinned
/// (`mine`, ready made), then the others that run. The same places as Windows' while you've
/// changed nothing.
fn arrange(found: Vec<Button>, mine: Vec<Button>, fewer: &[String]) -> Vec<Button> {
    if found.is_empty() || mine.is_empty() && !found.iter().any(|b| b.pinned && has(fewer, &b.id)) {
        return found;
    }
    let (first, wide, step) = (found[0].rect, found[0].rect.right - found[0].rect.left, step(&found));
    let (theirs, others): (Vec<Button>, Vec<Button>) = found.into_iter().partition(|b| b.pinned);
    let mine: Vec<Button> = mine.into_iter().filter(|m| !theirs.iter().any(|t| t.id.eq_ignore_ascii_case(&m.id))).collect();
    let mut out: Vec<Button> = Vec::new();
    for mut b in theirs {
        b.pinned = !has(fewer, &b.id);
        if b.pinned || b.running > 0 {
            out.push(b);
        }
    }
    let mut others = others;
    for m in mine {
        // It runs: then Windows has a button for it already.
        let mut b = others.iter().position(|o| o.id.eq_ignore_ascii_case(&m.id)).map_or(m, |i| others.remove(i));
        b.pinned = true;
        out.push(b);
    }
    out.extend(others);
    for (i, b) in out.iter_mut().enumerate() {
        let left = first.left + i as i32 * step;
        b.rect = RECT { left, right: left + wide, ..first };
    }
    out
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
    pins: Arc<Mutex<Pins>>,
    say: Sender<Say>,
    thread: Option<JoinHandle<()>>,
    pub(crate) now: Arc<Mutex<Taskbar>>,
}

impl Dock {
    /// `tell` gets `msg` whenever something on the taskbar changes.
    pub(crate) fn start(tell: HWND, msg: u32, pins: Pins) -> Dock {
        let (say, said) = channel();
        let now = Arc::new(Mutex::new(Taskbar::default()));
        let pins = Arc::new(Mutex::new(pins));
        let (ours, theirs, tell) = (now.clone(), pins.clone(), tell.0 as isize);
        let told = move || {
            // SAFETY: a plain message; a window that's gone just fails.
            let _ = unsafe { PostMessageW(Some(HWND(tell as *mut _)), msg, WPARAM(0), LPARAM(0)) };
        };
        keep_guard();
        let thread = std::thread::Builder::new().name("dock".into()).spawn(move || unsafe { run(said, &ours, &theirs, told) }).ok();
        Dock { pins, say, thread, now }
    }

    /// You pinned something, or took it off.
    pub(crate) fn set_pins(&self, to: &Pins) {
        if let Ok(mut pins) = self.pins.lock() {
            *pins = to.clone();
        }
        self.look();
    }

    /// An app may have opened or closed.
    pub(crate) fn look(&self) {
        let _ = self.say.send(Say::Look);
    }

    /// What Windows calls the app this window is from, once the dock has it.
    pub(crate) fn name_of(&self, window: isize) -> Option<String> {
        self.now.lock().ok()?.buttons.iter().find(|b| b.windows.iter().any(|w| w.0 == window)).map(|b| b.name.clone()).filter(|n| !n.is_empty())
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
            let _ = crate::helper::without(|| thread.join()); // it puts the taskbar back first
        }
    }
}

/// The copy that looks after what's Windows' while we have it hidden.
static WATCHING: Mutex<Option<std::process::Child>> = Mutex::new(None);

pub(crate) fn keep_guard() {
    if let Ok(mut guard) = WATCHING.lock() {
        if guard.is_none() {
            let Some(_one) = crate::helper::starting() else { return };
            *guard = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).args([GUARD, &std::process::id().to_string()]).spawn()).ok();
        }
    }
}

/// Everything has been given back.
pub(crate) fn end_guard() {
    if let Some(mut guard) = WATCHING.lock().ok().and_then(|mut g| g.take()) {
        let _ = guard.kill();
        let _ = guard.wait();
    }
}

/// We're crashing: give the taskbar back.
pub(crate) fn emergency() {
    crate::missing::restore();
    crate::tiles::restore();
    let bar = HIDDEN.swap(0, Ordering::SeqCst);
    if bar != 0 {
        // SAFETY: plain calls; a window that's gone just fails.
        unsafe { give_back(HWND(bar as *mut _)) };
    }
}

/// Were we started only to look after the taskbar? Then do so until the other copy ends. Or only to
/// answer its questions (helper.rs)?
pub(crate) fn guarding() -> bool {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some(GUARD) => {}
        Some(crate::helper::LOOK_UP) => {
            crate::helper::serve();
            return true;
        }
        _ => return false,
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
            let prefs = crate::settings::Prefs::load();
            if prefs.dock_h > 0 {
                let screen = GetSystemMetrics(SM_CYSCREEN);
                ENDS.store(screen - (prefs.dock_h as f32 * windows::Win32::UI::HiDpi::GetDpiForSystem() as f32 / 96.0).round() as i32, Ordering::SeqCst);
            }
            fit_windows();
            if prefs.their_hiding == Hides::Held {
                set_hides(true);
            }
            crate::banner::restore_any();
            crate::osd::restore_any();
            crate::winstart::restore();
            crate::missing::restore();
            crate::tiles::restore();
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

/// Windows' own "Automatically hide the taskbar", as it stands with us. While that's on Explorer
/// doesn't list the taskbar's apps, so there could be no dock: ours hides in its place.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Hides {
    #[default]
    Off,
    /// You have it on, and so it is.
    On,
    /// You have it on, and we've switched it off for as long as our dock is there.
    Held,
}

/// What to switch it to, and how it stands then. `dock`: ours is there; `on`: it's on now.
pub(crate) fn mind(dock: bool, on: bool, was: Hides) -> (Option<bool>, Hides) {
    match (dock, on, was) {
        (true, true, _) => (Some(false), Hides::Held),
        (true, false, Hides::On) => (None, Hides::Off), // you've switched it off meanwhile
        (false, _, Hides::Held) => (Some(true), Hides::On),
        _ => (None, was),
    }
}

/// Is it on? Asked of the taskbar: what the registry says may be from long ago. Not through a tray
/// window of ours (`TrayHost::aside`), nor often.
pub(crate) unsafe fn hides_itself() -> bool {
    let mut data = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, ..Default::default() };
    SHAppBarMessage(ABM_GETSTATE, &mut data) as u32 & ABS_AUTOHIDE != 0
}

/// Switch it, as Windows' own setting does; the same goes for asking.
pub(crate) unsafe fn set_hides(on: bool) {
    let state = if on { ABS_AUTOHIDE } else { ABS_ALWAYSONTOP };
    let mut data = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, lParam: LPARAM(state as isize), ..Default::default() };
    SHAppBarMessage(ABM_SETSTATE, &mut data);
}

/// Has the taskbar gone below the screen's edge, but for a line? Then it hides itself.
pub(crate) unsafe fn tucked() -> bool {
    let Some(bar) = taskbar() else { return false };
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let mut r = RECT::default();
    GetMonitorInfoW(MonitorFromWindow(bar, MONITOR_DEFAULTTOPRIMARY), &mut info).as_bool() && GetWindowRect(bar, &mut r).is_ok() && is_tucked(r, info.rcMonitor)
}

fn is_tucked(bar: RECT, screen: RECT) -> bool {
    bar.bottom - bar.top > 0 && screen.bottom - bar.top < (bar.bottom - bar.top) / 3
}

unsafe fn run(said: Receiver<Say>, now: &Mutex<Taskbar>, pins: &Mutex<Pins>, tell: impl Fn()) {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    let mut finder: Option<Finder> = None;
    let mut due: Vec<Instant> = LOOKS_MS.map(|ms| Instant::now() + Duration::from_millis(ms)).to_vec();
    let mut looked = Instant::now();
    loop {
        let t = Instant::now();
        let resting = crate::games::resting();
        let hold = if resting { HOLD_AT_REST } else { HOLD };
        let wait = due.iter().min().map_or(hold, |d| d.saturating_duration_since(t)).min(hold);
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
        if due.iter().all(|d| *d > t) && (resting || looked.elapsed() < IDLE) {
            if let Some(bar) = taskbar().filter(|b| b.0 as isize == HIDDEN.load(Ordering::SeqCst)) {
                hide(bar);
                if WIDE.load(Ordering::SeqCst) || TALL.load(Ordering::SeqCst) > 0 {
                    fit_windows();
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
        let away = tucked();
        let found = if away {
            finder.helper = Helper::default();
            Some(Taskbar::default())
        } else {
            finder.look(bar, &pins.lock().map(|p| p.clone()).unwrap_or_default())
        };
        let Some(found) = found else { continue };
        let empty = found.buttons.is_empty();
        let changed = now.lock().is_ok_and(|mut was| {
            let changed = *was != found;
            *was = found;
            changed
        });
        // The notch's thread does something about that (`mind_hiding`).
        if changed || away && WANT.load(Ordering::SeqCst) {
            tell();
        }
        if !empty && WANT.load(Ordering::SeqCst) {
            hide(bar);
        } else if is_changed(bar) {
            give_back(bar);
        }
    }
    if let Some(bar) = taskbar().filter(|b| is_changed(*b)) {
        give_back(bar);
    }
}

/// What doesn't change about an app; without a picture it's asked again then, a little later each time.
struct Known {
    facts: Facts,
    again: Instant,
    wait: Duration,
}

/// Finds the taskbar's buttons.
struct Finder {
    uia: IUIAutomation,
    all: IUIAutomationCondition,
    /// What to fetch with them, in one go.
    want: IUIAutomationCacheRequest,
    pics: Pics,
    /// None: this Windows hasn't got it. Then it goes by programs and names.
    resolver: Option<IApplicationResolver>,
    /// For one look at a time.
    helper: Helper,
    facts: HashMap<String, Known>,
    /// What Windows has pinned, and the count of changes when that was read.
    pinned: Option<(u32, Vec<String>)>,
}

impl Finder {
    unsafe fn new() -> Result<Finder> {
        let mut helper = Helper::default();
        helper.warm(); // there will be questions, once we've found the buttons
        let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
        let want = uia.CreateCacheRequest()?;
        for p in [UIA_ClassNamePropertyId, UIA_AutomationIdPropertyId, UIA_BoundingRectanglePropertyId, UIA_NamePropertyId, UIA_HelpTextPropertyId] {
            want.AddProperty(p)?;
        }
        Ok(Finder { all: uia.CreateTrueCondition()?, uia, want, pics: Pics::new()?, resolver: CoCreateInstance(&APP_RESOLVER, None, CLSCTX_INPROC_SERVER).ok(), helper, facts: HashMap::new(), pinned: None })
    }

    /// The open windows, and whose button each is under: those with a title, or those without.
    unsafe fn windows(&self, titled: bool) -> Vec<Open> {
        let mut open: Vec<Open> = every().into_iter().filter(|w| w.1.is_empty() != titled).map(|w| whose(w)).collect();
        if let Some(resolver) = &self.resolver {
            for w in &mut open {
                let (mut id, mut no) = (PWSTR::null(), [BOOL(0); 3]);
                let [a, b, c] = &mut no;
                if resolver.id_for_window(HWND(w.hwnd as *mut _), &mut id, a, b, c).is_ok() {
                    w.button = take_string(id).unwrap_or_default();
                }
            }
        }
        open
    }

    /// What's true of an app; its picture may come later. `said`: by its button, `buttons`: as in `windows_of`.
    unsafe fn known(&mut self, id: &str, said: &str, open: &[Open], buttons: &[String]) -> Facts {
        let now = Instant::now();
        let wait = match self.facts.get(id) {
            Some(k) if k.facts.pic.is_some() && !k.facts.starts.is_empty() || now < k.again => return k.facts.clone(),
            Some(k) => k.wait * 2,
            None => RETRY,
        };
        let facts = self.facts(id, said, open, buttons);
        self.facts.insert(id.to_string(), Known { facts: facts.clone(), again: now + wait, wait });
        facts
    }

    /// The apps pinned to Windows' taskbar, read again only when it counts a change. If it doesn't
    /// say: none, and those that are there without running count as pinned.
    unsafe fn windows_pins(&mut self) -> Vec<String> {
        let (mut count, mut size) = (0u32, 4u32);
        let _ = RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Taskband"), w!("FavoritesChanges"), RRF_RT_REG_DWORD, None, Some((&raw mut count).cast()), Some(&mut size));
        if self.pinned.as_ref().is_none_or(|p| p.0 != count) {
            // Only a thread that's an apartment of its own is given this one; ours isn't.
            let read = std::thread::spawn(|| {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let found = taskbar_pins();
                CoUninitialize();
                found
            });
            self.pinned = read.join().ok().flatten().map(|pins| (count, pins));
        }
        self.pinned.as_ref().map(|p| p.1.clone()).unwrap_or_default()
    }

    unsafe fn look(&mut self, bar: HWND, pins: &Pins) -> Option<Taskbar> {
        // A smaller outline is from a version that trimmed the taskbar, cut short.
        if GetWindowRgnBox(bar, &mut RECT::default()) != RGN_ERROR {
            SetWindowRgn(bar, None, true);
        }
        let mut rect = RECT::default();
        let _ = GetWindowRect(bar, &mut rect);
        let mut buttons = self.buttons(bar).ok()?;
        let open = self.windows(true);
        let mut untitled = None; // most of the time nobody asks
        let ids: Vec<String> = buttons.iter().map(|b| b.id.clone()).collect();
        let theirs = self.windows_pins();
        for b in &mut buttons {
            if b.id == MORE {
                continue;
            }
            let facts = self.known(&b.id, &b.name, &open, &ids);
            let said = std::mem::take(&mut b.name);
            (b.name, b.running) = read_name(&said, facts.name.as_deref());
            (b.pic, b.starts, b.target) = (facts.pic, facts.starts, facts.target.clone());
            if b.running > 0 {
                b.windows = windows_of(&b.id, &b.name, facts.target.as_deref(), &open, &ids).into_iter().map(|w| (w.hwnd, w.title.clone())).collect();
                if b.windows.len() < b.running as usize {
                    b.windows.extend(nameless(&b.id, &b.name, b.running as usize - b.windows.len(), untitled.get_or_insert_with(|| self.windows(false))));
                }
                b.windows.sort_by_key(|w| w.0); // not changing places as you switch
            }
            b.pinned = b.running == 0 || has(&theirs, &b.id);
        }
        let mut mine = Vec::new();
        for id in &pins.more {
            let f = self.known(id, "", &open, &[]);
            if !f.starts.is_empty() {
                let name = f.name.unwrap_or_default();
                // Its windows too: it may run while its button is among those that don't fit.
                let mut windows: Vec<_> = windows_of(id, &name, f.target.as_deref(), &open, &[]).into_iter().map(|w| (w.hwnd, w.title.clone())).collect();
                windows.sort_by_key(|w| w.0);
                mine.push(Button { id: id.clone(), running: windows.len() as _, windows, name, pic: f.pic, starts: f.starts, target: f.target, pinned: true, ..Default::default() });
            }
        }
        self.helper = Helper::default(); // it has said all there is
        Some(Taskbar { rect, buttons: arrange(buttons, mine, &pins.fewer) })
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
    /// from its window and the program that's from: not all are on that list.
    unsafe fn facts(&mut self, id: &str, said: &str, open: &[Open], buttons: &[String]) -> Facts {
        let mut facts = self.helper.app(id);
        let name = facts.name.clone().unwrap_or_else(|| read_name(said, None).0);
        let Some(w) = windows_of(id, &name, facts.target.as_deref(), open, buttons).into_iter().next() else { return facts };
        if facts.starts.is_empty() && !self.helper.silent() {
            (facts.starts, facts.target) = (w.path.clone(), Some(w.path.clone()).filter(|p| !p.is_empty()));
        }
        if facts.pic.is_none() {
            let h = HWND(w.hwnd as *mut _);
            facts.pic = {
                let mut icon = 0usize;
                SendMessageTimeoutW(h, WM_GETICON, WPARAM(ICON_BIG as usize), LPARAM(0), SMTO_ABORTIFHUNG, 100, Some(&mut icon));
                let icon = if icon != 0 { icon } else { GetClassLongPtrW(h, GCLP_HICON) };
                (icon != 0).then(|| self.pics.icon(HICON(icon as *mut _))).flatten().map(Arc::new)
            };
            facts.pic = facts.pic.or_else(|| self.helper.picture(&w.path));
        }
        facts
    }
}

/// What's pinned to Windows' taskbar, by app ID.
unsafe fn taskbar_pins() -> Option<Vec<String>> {
    let list: IPinnedList3 = CoCreateInstance(&TASKBAND_PIN, None, CLSCTX_INPROC_SERVER).ok()?;
    let mut all = std::ptr::null_mut();
    list.enum_objects(&mut all).ok().ok()?;
    let all = (!all.is_null()).then(|| IEnumFullIDList::from_raw(all))?;
    let mut out = Vec::new();
    loop {
        let (mut one, mut n) = ([std::ptr::null_mut()], 0);
        if all.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
            return Some(out);
        }
        let mut id = PWSTR::null();
        if list.app_id_of(one[0], &mut id).is_ok() {
            out.extend(take_string(id));
        }
        CoTaskMemFree(Some(one[0].cast()));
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
pub(crate) struct Open {
    pub(crate) hwnd: isize,
    pub(crate) title: String,
    /// The app it says it belongs to, or its package's.
    pub(crate) app: String,
    pub(crate) path: String,
    /// The ID of its button on Windows' taskbar. Only the dock asks for it (`Finder::windows`).
    pub(crate) button: String,
}

/// An app's windows: those Windows has under its button. Only if there are none, those that look
/// like its own and aren't under another of the `buttons` (none: a pin of yours, which has no name
/// to go by that's surely the program's).
fn windows_of<'a>(id: &str, name: &str, target: Option<&str>, open: &'a [Open], buttons: &[String]) -> Vec<&'a Open> {
    let which = |is: &dyn Fn(&Open) -> bool| open.iter().filter(|w| is(w)).collect::<Vec<_>>();
    let free = |w: &Open| !buttons.iter().any(|b| w.button.eq_ignore_ascii_case(b));
    let mut found = which(&|w| w.button.eq_ignore_ascii_case(id));
    if found.is_empty() {
        found = which(&|w| free(w) && belongs(id, name, target, w));
    }
    if found.is_empty() && !buttons.is_empty() {
        // A name of its own for its shortcut only: the program's file has to do.
        found = which(&|w| free(w) && alike(name, w));
    }
    found
}

/// Some of an app's windows have no title. Windows' button says how many there are, so as many of the
/// `untitled` under it are taken as are `missing`, by the app's name; the others are helpers.
fn nameless(id: &str, name: &str, missing: usize, untitled: &[Open]) -> Vec<(isize, String)> {
    untitled.iter().filter(|w| w.button.eq_ignore_ascii_case(id)).take(missing).map(|w| (w.hwnd, name.to_string())).collect()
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

/// The program's file is called like the app: "opera.exe" and "Opera GX Browser". Spaces don't count.
fn alike(name: &str, w: &Open) -> bool {
    let squeeze = |s: &str| s.to_lowercase().split_whitespace().collect::<String>();
    let (stem, squeezed) = (squeeze(w.path.rsplit('\\').next().unwrap_or("")), squeeze(name));
    let stem = stem.trim_end_matches(".exe");
    w.app.is_empty() && stem.len() > 2 && (squeezed.contains(stem) || !squeezed.is_empty() && stem.contains(&squeezed))
}

/// The front-most window that isn't minimised.
pub(crate) unsafe fn top_window() -> Option<HWND> {
    open_windows().iter().map(|w| HWND(w.hwnd as *mut _)).find(|h| !IsIconic(*h).as_bool())
}

/// The app a window says it belongs to, or its package's.
unsafe fn app_of(h: HWND, pid: u32) -> String {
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
    app
}

/// Whose window that is, if it's an app's and not ours or the desktop.
pub(crate) unsafe fn who(h: HWND) -> Option<Open> {
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    let mut class = [0u16; 32];
    let n = GetClassNameW(h, &mut class).max(0) as usize;
    if pid == std::process::id() || matches!(String::from_utf16_lossy(&class[..n]).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd") {
        return None;
    }
    let mut title = [0u16; 200];
    let n = GetWindowTextW(h, &mut title).max(0) as usize;
    let path = crate::privacy::process_path(pid)?;
    Some(Open { hwnd: h.0 as isize, title: String::from_utf16_lossy(&title[..n]), app: app_of(h, pid), path, ..Default::default() })
}

/// The windows Alt+Tab would show, in front first, and their titles.
pub(crate) unsafe fn listed() -> Vec<(HWND, String)> {
    every().into_iter().filter(|w| !w.1.is_empty()).collect()
}

/// ...with those that have none. Most of them are nobody's business: whether one is a window you'd call
/// that, only Windows' taskbar knows (`nameless`).
pub(crate) unsafe fn every() -> Vec<(HWND, String)> {
    unsafe extern "system" fn each(h: HWND, out: LPARAM) -> BOOL {
        let out = &mut *(out.0 as *mut Vec<(HWND, String)>);
        let mut pid = 0;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // Ours aren't listed. Nor asked for their names: as we close, the thread they're on waits
        // for this one, and neither would ever go on.
        if pid == std::process::id() {
            return true.into();
        }
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
        let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
        let listed = ex.contains(WS_EX_APPWINDOW) || !owned && !ex.contains(WS_EX_TOOLWINDOW);
        if !listed || cloaked != 0 || !IsWindowVisible(h).as_bool() {
            return true.into();
        }
        let mut title = [0u16; 200];
        let n = GetWindowTextW(h, &mut title).max(0) as usize;
        out.push((h, String::from_utf16_lossy(&title[..n])));
        true.into()
    }
    let mut out = Vec::new();
    let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut Vec<(HWND, String)> as isize));
    out
}

/// ...and whose they are, which takes longer.
pub(crate) unsafe fn open_windows() -> Vec<Open> {
    listed().into_iter().map(|w| whose(w)).collect()
}

unsafe fn whose((h, title): (HWND, String)) -> Open {
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    Open { hwnd: h.0 as isize, title, app: app_of(h, pid), path: crate::privacy::process_path(pid).unwrap_or_default(), ..Default::default() }
}

#[cfg(test)]
#[path = "tests/dock.rs"]
mod tests;
