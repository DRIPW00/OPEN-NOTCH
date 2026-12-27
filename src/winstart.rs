//! Windows' own Start, while ours stands in for it. keys.rs catches the Windows key before Windows
//! does, but not while a program that runs as administrator is in front: Windows tells a normal one
//! nothing of its keys. Its own Start opens then, as it does for Ctrl+Esc. So that's kept out of
//! sight, and ours opens in its place.
//!
//! It's two windows that open together, Start's and the one with the search box, which has the
//! keyboard. They're made clear beforehand, closed with Esc as they open, and given back when
//! OpenNotch closes, by the copy on guard if it's killed, in a game without game mode, and whenever
//! ours doesn't take over in time.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::SeqCst};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::*;

use super::*;

/// One of them opened (to the notch).
pub(crate) const WM_THEIRS: u32 = WM_APP + 51;
/// Until ours has the keyboard and theirs are closed, look every so often, and so many times.
pub(crate) const THEIRS_TIMER: usize = 21;
const LOOK_MS: u32 = 30;
const LOOKS: u32 = 30;
/// It may need Esc again: the first only empties the box if something was typed in it.
const ESC_AGAIN: u32 = 9;
/// What's typed is kept no longer than this, whatever happens.
const HOLD_MS: u64 = 1200;
/// To our thread: see to them again.
const WM_AGAIN: u32 = WM_APP + 1;

/// Start's window, and the search box's.
const THEIRS: [&str; 2] = ["\\startmenuexperiencehost.exe", "\\searchhost.exe"];
static KNOWN: [AtomicIsize; 2] = [AtomicIsize::new(0), AtomicIsize::new(0)];
/// Ours is in their place.
static WANT: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
static NOTCH: AtomicIsize = AtomicIsize::new(0);

fn by_path(path: &str) -> Option<usize> {
    let path = path.to_lowercase();
    THEIRS.iter().position(|t| path.ends_with(t))
}

/// Which of the two is it?
pub(crate) unsafe fn which(hwnd: HWND) -> Option<usize> {
    let mut class = [0u16; 40];
    let n = GetClassNameW(hwnd, &mut class).max(0) as usize;
    if String::from_utf16_lossy(&class[..n]) != "Windows.UI.Core.CoreWindow" {
        return None;
    }
    let is = hwnd.0 as isize;
    KNOWN.iter().position(|k| k.load(SeqCst) == is).or_else(|| {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let i = by_path(&privacy::process_path(pid)?)?;
        KNOWN[i].store(is, SeqCst);
        Some(i)
    })
}

/// Who's told.
pub(crate) fn notch() -> HWND {
    HWND(NOTCH.load(SeqCst) as *mut _)
}

/// Is that one of theirs, while ours stands in for it? Then it's no app you're in.
pub(crate) unsafe fn is(hwnd: HWND) -> bool {
    WANT.load(SeqCst) && which(hwnd).is_some()
}

unsafe fn is_open(i: usize) -> bool {
    uncloaked(HWND(KNOWN[i].load(SeqCst) as *mut _))
}

unsafe fn uncloaked(hwnd: HWND) -> bool {
    let mut cloaked = 1u32;
    IsWindow(Some(hwnd)).as_bool() && DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4).is_ok() && cloaked == 0
}

/// Changing a window's style waits for its program, which Windows may have put to sleep.
unsafe fn answers(hwnd: HWND) -> bool {
    SendMessageTimeoutW(hwnd, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 200, None).0 != 0
}

unsafe fn style(hwnd: HWND) -> WINDOW_EX_STYLE {
    WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32)
}

pub(crate) unsafe fn veil(hwnd: HWND) {
    if !style(hwnd).contains(WS_EX_LAYERED) {
        if !answers(hwnd) {
            return;
        }
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (style(hwnd) | WS_EX_LAYERED).0 as isize);
    }
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
}

/// One that's open now (over a game) stays as it is until it closes (`on_cloak`).
unsafe fn veil_closed(hwnd: HWND) {
    if !uncloaked(hwnd) {
        veil(hwnd);
    }
}

/// It can be seen again, also if its program is asleep; the rest is only tidying up.
pub(crate) unsafe fn unveil(hwnd: HWND) {
    if style(hwnd).contains(WS_EX_LAYERED) {
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
        if answers(hwnd) {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (style(hwnd) & !WS_EX_LAYERED).0 as isize);
        }
    }
}

unsafe fn each(what: unsafe fn(HWND)) {
    let mut after = None;
    while let Some(hwnd) = FindWindowExW(None, after, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()).ok().filter(|h| !h.is_invalid()) {
        if which(hwnd).is_some() {
            what(hwnd);
        }
        after = Some(hwnd);
    }
}

/// Windows' Start is as it always is: for a crash, and for the copy on guard.
pub(crate) fn restore() {
    WANT.store(false, SeqCst);
    // SAFETY: plain calls; a window that's gone just fails.
    unsafe { each(unveil) };
    switcher::restore();
}

pub(crate) struct Theirs(Option<JoinHandle<()>>);

impl Theirs {
    pub(crate) fn start(notch: HWND) -> Theirs {
        NOTCH.store(notch.0 as isize, SeqCst);
        Theirs(std::thread::Builder::new().name("winstart".into()).spawn(|| unsafe { run() }).ok())
    }

    /// Ours stands in for them now, or not: over a game without game mode Windows' own opens.
    pub(crate) fn stand_in(&self, on: bool) {
        if WANT.swap(on, SeqCst) != on {
            self.look_again();
        }
    }

    pub(crate) fn look_again(&self) {
        // SAFETY: a plain message; a thread that hasn't begun yet looks by itself.
        let _ = unsafe { PostThreadMessageW(THREAD.load(SeqCst), WM_AGAIN, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Theirs {
    fn drop(&mut self) {
        WANT.store(false, SeqCst);
        let since = Instant::now();
        while self.0.as_ref().is_some_and(|t| !t.is_finished()) && since.elapsed() < Duration::from_millis(900) {
            // SAFETY: as above. Again and again, as it may only just have begun.
            let _ = unsafe { PostThreadMessageW(THREAD.load(SeqCst), WM_QUIT, WPARAM(0), LPARAM(0)) };
            std::thread::sleep(Duration::from_millis(5));
        }
        THREAD.store(0, SeqCst);
        restore(); // if it couldn't
    }
}

unsafe fn run() {
    let mut msg = MSG::default();
    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // make the queue before posting can reach it
    THREAD.store(GetCurrentThreadId(), SeqCst);
    let hook = SetWinEventHook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, None, Some(on_cloak), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    let front = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(switcher::on_front), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    loop {
        switcher::make_ready();
        each(if WANT.load(SeqCst) { veil_closed } else { unveil });
        loop {
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = (UnhookWinEvent(hook), UnhookWinEvent(front));
                each(unveil);
                return;
            }
            if msg.message == WM_AGAIN {
                break;
            }
            DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn on_cloak(_: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == 0 && switcher::is(hwnd) {
        return switcher::on_cloak(hwnd, event == EVENT_OBJECT_UNCLOAKED, HWND(NOTCH.load(SeqCst) as *mut _));
    }
    if object != 0 || !is(hwnd) {
        return;
    }
    // Again each time: it may be a new one, or was given back while it was open.
    veil(hwnd);
    if event == EVENT_OBJECT_UNCLOAKED {
        let _ = PostMessageW(Some(HWND(NOTCH.load(SeqCst) as *mut _)), WM_THEIRS, WPARAM(0), LPARAM(0));
    }
}

impl App {
    /// Windows' Start or search opened. Which it is shows a moment later: Start has both.
    pub(crate) unsafe fn on_theirs(&mut self) {
        if self.theirs.is_none() && self.desk.is_some() && WANT.load(SeqCst) {
            self.theirs = Some((0, 0));
            keys::hold(HOLD_MS);
            SetTimer(Some(self.hwnd), THEIRS_TIMER, LOOK_MS, None);
        }
    }

    /// Open ours, close theirs and give ours the keyboard. Windows lets nobody take that from its
    /// Start while it's open, and Esc closes it: some 0.2 s. What's typed meanwhile is for ours.
    pub(crate) unsafe fn theirs_tick(&mut self) {
        let Some((looks, esc)) = self.theirs else { return };
        let (start, search) = (is_open(0), is_open(1));
        if looks == 0 && self.start.as_ref().is_none_or(|s| s.closing()) && WANT.load(SeqCst) && (start || search) {
            self.toggle_start(!start);
        }
        let ours = self.start.as_ref().filter(|s| !s.closing()).map(|s| s.sheet_hwnd());
        let (open, front) = (start || search, GetForegroundWindow());
        let settled = !open && ours.map_or(!is(front), |o| o == front);
        if settled || looks >= LOOKS || !WANT.load(SeqCst) {
            let _ = KillTimer(Some(self.hwnd), THEIRS_TIMER);
            self.theirs = None;
            if open {
                each(unveil); // better Windows' own than none; clear again once it has closed
                self.close_start(false);
            }
            return keys::let_go(ours.is_some_and(|o| o == front));
        }
        let press = is(front) && looks >= esc;
        if press {
            keys::escape();
        } else if let Some(ours) = ours.filter(|o| *o != front) {
            keys::nudge();
            let _ = SetForegroundWindow(ours);
        }
        self.theirs = Some((looks + 1, if press { looks + ESC_AGAIN } else { esc }));
    }
}

#[cfg(test)]
#[path = "tests/winstart.rs"]
mod tests;
