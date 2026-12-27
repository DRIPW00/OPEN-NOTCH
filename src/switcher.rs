//! Windows' own Alt+Tab, where our wall (wall.rs) stands in for it. keys.rs catches the keys before
//! Windows does, but not while a window that runs as administrator is in front (Task Manager): then
//! Windows' own opens, as nobody else can have that shortcut (RegisterHotKey refuses it). So it opens
//! unseen, and the wall in its place.
//!
//! Seen on 27 Dec 2026: it's a window of Explorer's that stays, cloaked in between. Task View's
//! (Windows+Tab) is another of the same kind, so they're only ever made clear while Alt is down. Some
//! 30 ms before it shows, Explorer comes to the front with an empty window. It has the keyboard then, so
//! keys.rs hears it all again and keeps Tab from it. Esc closes it, and the window from before is
//! back in front; one Esc isn't always enough (`App::wall_goes_on`).

use super::*;
use std::sync::atomic::{AtomicIsize, Ordering};

/// Explorer's empty window that comes to the front first.
const FIRST: PCWSTR = w!("ForegroundStaging");
/// What the thread of the one we want is called.
const THREAD: &str = "MultitaskingView";

unsafe fn has_class(hwnd: HWND, class: PCWSTR) -> bool {
    let mut is = [0u16; 40];
    let n = GetClassNameW(hwnd, &mut is).max(0) as usize;
    is[..n] == *class.as_wide()
}

/// Is it that window, or Task View's?
pub(crate) unsafe fn is(hwnd: HWND) -> bool {
    if hwnd.is_invalid() || !has_class(hwnd, osd::CLASS) {
        return false;
    }
    let (mut pid, mut shell) = (0, 0);
    let thread = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    GetWindowThreadProcessId(GetShellWindow(), Some(&mut shell));
    pid == shell && osd::thread_name(thread).starts_with(THREAD)
}

/// Alt+Tab's window, once it has been cloaked or shown again: Task View's never is.
static SWITCHER: AtomicIsize = AtomicIsize::new(0);

/// Is it Windows' own overview? Alt+Tab's leaves the taskbar free, and has Alt held down.
unsafe fn is_task_view(hwnd: HWND) -> bool {
    if hwnd.0 as isize == SWITCHER.load(Ordering::SeqCst) {
        return false;
    }
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let mut r = RECT::default();
    is(hwnd) && GetAsyncKeyState(VK_MENU.0 as i32) >= 0 && GetWindowRect(hwnd, &mut r).is_ok() && GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() && r == info.rcMonitor
}

/// Is it in front, or about to be? It may be hidden already.
pub(crate) unsafe fn in_front() -> bool {
    let front = GetForegroundWindow();
    is(front) || has_class(front, FIRST)
}

/// Is it open? Nobody else may bring a window to the front then.
pub(crate) unsafe fn is_open() -> bool {
    in_front() && IsWindowVisible(GetForegroundWindow()).as_bool()
}

unsafe fn each(what: unsafe fn(HWND)) {
    let mut after = None;
    while let Some(hwnd) = FindWindowExW(None, after, osd::CLASS, PCWSTR::null()).ok().filter(|h| !h.is_invalid()) {
        if is(hwnd) {
            what(hwnd);
        }
        after = Some(hwnd);
    }
}

/// It can be seen. That, and `winstart::veil`, take no time once `make_ready` has been here.
unsafe fn seen(hwnd: HWND) {
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
}

/// So that it can be made clear at once: changing its style would wait for Explorer. Without our wall it's
/// as it always is.
pub(crate) unsafe fn make_ready() {
    if keys::tab_is_ours() {
        each(|hwnd| {
            winstart::veil(hwnd);
            seen(hwnd);
        });
    } else {
        each(winstart::unveil);
    }
}

/// As it always is: for a crash, the copy on guard, and as we end.
pub(crate) fn restore() {
    // SAFETY: plain calls; a window that's gone just fails.
    unsafe { each(winstart::unveil) };
}

/// Is it Alt+Tab that opens it, and is that ours? Not Windows+Tab, nor Ctrl+Alt+Tab, which stays open.
unsafe fn for_us() -> bool {
    let held = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
    keys::tab_is_ours() && held(VK_MENU) && !held(VK_CONTROL) && !held(VK_LWIN) && !held(VK_RWIN)
}

/// Something came to the front (on winstart.rs's thread).
pub(crate) unsafe extern "system" fn on_front(_: HWINEVENTHOOK, _: u32, hwnd: HWND, _: i32, _: i32, _: u32, _: u32) {
    if has_class(hwnd, FIRST) && for_us() {
        each(winstart::veil); // if it wasn't for that, it's undone as one of them opens or closes
    } else if keys::overview_is_ours() && is_task_view(hwnd) {
        // It's in front some 15 ms before it can be seen, and a new window each time.
        winstart::veil(hwnd);
        keys::hold(overview::HOLD_MS);
        let _ = PostMessageW(Some(winstart::notch()), keys::WM_OVERVIEW_KEY, WPARAM(1), LPARAM(0));
    }
}

/// `hwnd`, one of them, opened or closed.
pub(crate) unsafe fn on_cloak(hwnd: HWND, open: bool, notch: HWND) {
    SWITCHER.store(hwnd.0 as isize, Ordering::SeqCst);
    let say = |what: usize, by: isize| {
        let _ = PostMessageW(Some(notch), keys::WM_WALL_KEY, WPARAM(what), LPARAM(by));
    };
    if open && for_us() {
        winstart::veil(hwnd);
        if keys::theirs_open(true) {
            say(keys::WALL_TURN, if GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 { -1 } else { 1 });
        }
        return;
    }
    each(seen);
    if keys::theirs_open(false) {
        say(keys::WALL_BACK, 0); // it closed by itself
    }
}
