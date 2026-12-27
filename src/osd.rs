//! Windows' own pop-up for the volume, the brightness and the like, while the notch shows its slider
//! instead (Settings > Notifications > Volume). The volume keys never get that far (keys.rs), but the
//! buttons on earphones and speakers do: they aren't keys, Windows is told the volume itself.
//!
//! It's one small window of Explorer's for all of them, made at its first use and only hidden in
//! between. It's kept clear, and what's on it can't be read, so the notch goes by what it was told: a
//! change of the volume comes some 12 ms before the pop-up. One that nothing was told about (airplane
//! mode, say) is shown after all, a moment later.
//!
//! Windows 11 before 22H2 still has Windows 10's window for it, which is told by what's in it.

use std::sync::atomic::{AtomicIsize, Ordering::SeqCst};
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::System::Threading::{GetThreadDescription, OpenThread, THREAD_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};

use super::*;

/// Something happened to it (to the notch; WPARAM = the event).
pub(crate) const WM_OSD: u32 = WM_APP + 52;
/// It came up: whose is it?
pub(crate) const OSD_TIMER: usize = 29;
/// By then it has its size, and we've been told of what it's about.
const JUDGE_MS: u32 = 100;
/// It's about a change this long ago at most. The first time, Explorer has to make it.
const TOLD: Duration = Duration::from_secs(1);

pub(crate) const CLASS: PCWSTR = w!("XamlExplorerHostIslandWindow");
const OLD_CLASS: PCWSTR = w!("NativeHWNDHost");
/// The first Windows with the new one.
const NEW_SINCE: u32 = 22_621;

/// The class it has on this Windows.
fn class_of(build: u32) -> PCWSTR {
    if (1..NEW_SINCE).contains(&build) { OLD_CLASS } else { CLASS }
}

/// The one we've made clear, for giving it back if we crash.
static HIDDEN: AtomicIsize = AtomicIsize::new(0);

pub(crate) unsafe fn thread_name(thread: u32) -> String {
    let Ok(open) = OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, thread) else { return String::new() };
    let name = GetThreadDescription(open);
    let _ = CloseHandle(open);
    let Ok(name) = name else { return String::new() };
    let text = name.to_string().unwrap_or_default();
    let _ = LocalFree(Some(HLOCAL(name.0.cast())));
    text
}

/// Is it that window? Alt+Tab's and the snap layouts' are of the same class; only its thread tells.
unsafe fn is_it(hwnd: HWND, shell: u32) -> bool {
    let (mut pid, mut class, want) = (0, [0u16; 40], class_of(sysinfo::windows_build().0));
    let n = GetClassNameW(hwnd, &mut class).max(0) as usize;
    if class[..n] != *want.as_wide() {
        return false;
    }
    let thread = GetWindowThreadProcessId(hwnd, Some(&mut pid));
    // By its letters: the same text may be at two places in the program.
    let its_own = || if want.as_wide() == OLD_CLASS.as_wide() { FindWindowExW(Some(hwnd), None, w!("DirectUIHWND"), PCWSTR::null()).is_ok_and(|h| !h.is_invalid()) } else { thread_name(thread).starts_with("HardwareConfirmator") };
    thread != 0 && pid == shell && its_own()
}

unsafe fn find(shell: u32) -> Option<HWND> {
    let mut after = None;
    while let Some(hwnd) = FindWindowExW(None, after, class_of(sysinfo::windows_build().0), PCWSTR::null()).ok().filter(|h| !h.is_invalid()) {
        if is_it(hwnd, shell) {
            return Some(hwnd);
        }
        after = Some(hwnd);
    }
    None
}

/// Explorer, the one with the taskbar.
unsafe fn shell() -> u32 {
    let mut pid = 0;
    if let Some(bar) = dock::taskbar() {
        GetWindowThreadProcessId(bar, Some(&mut pid));
    }
    pid
}

/// It's as it always is: for a crash.
pub(crate) fn restore() {
    let hwnd = HWND(HIDDEN.swap(0, SeqCst) as *mut _);
    if !hwnd.is_invalid() {
        // SAFETY: plain calls; a window that's gone just fails.
        unsafe { winstart::unveil(hwnd) };
    }
}

/// The same for who doesn't know which it was: the copy on guard, and we as we start.
pub(crate) unsafe fn restore_any() {
    if let Some(hwnd) = find(shell()) {
        winstart::unveil(hwnd);
    }
}

/// Is it about something the notch shows itself? `told`: how long ago the last change was. At its
/// end the volume doesn't change any more, but the pop-up comes all the same.
fn is_ours(told: Option<Duration>, at_end: bool, like_volume: bool) -> bool {
    told.is_some_and(|t| t < TOLD) || at_end && like_volume
}

unsafe fn size(hwnd: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    let _ = GetWindowRect(hwnd, &mut r);
    (r.right - r.left, r.bottom - r.top)
}

pub(crate) struct Osd {
    hwnd: HWND,
    hook: HWINEVENTHOOK,
    /// The last change the notch showed: when, and was it the volume?
    told: Option<(Instant, bool)>,
    /// How large it is when it's about the volume.
    volume: Option<(i32, i32)>,
}

impl Osd {
    fn new() -> Osd {
        Osd { hwnd: HWND::default(), hook: HWINEVENTHOOK::default(), told: None, volume: None }
    }

    /// Know the window and listen to its thread alone. `coming`: it's about to be there, so if there's
    /// none yet, listen for it being made.
    unsafe fn look(&mut self, shell: u32, coming: bool) {
        if !self.hwnd.is_invalid() && is_it(self.hwnd, shell) {
            return;
        }
        self.unhook();
        self.hwnd = find(shell).unwrap_or_default();
        if !self.hwnd.is_invalid() {
            let thread = GetWindowThreadProcessId(self.hwnd, None);
            self.hook = SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_LOCATIONCHANGE, None, Some(on_event), shell, thread, WINEVENT_OUTOFCONTEXT);
            self.veil();
        } else if coming && shell != 0 {
            self.hook = SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_CREATE, None, Some(on_event), shell, 0, WINEVENT_OUTOFCONTEXT);
        }
    }

    unsafe fn veil(&self) {
        if !self.hwnd.is_invalid() {
            HIDDEN.store(self.hwnd.0 as isize, SeqCst);
            winstart::veil(self.hwnd);
        }
    }

    unsafe fn unhook(&mut self) {
        let hook = std::mem::take(&mut self.hook);
        if !hook.is_invalid() {
            let _ = UnhookWinEvent(hook);
        }
    }
}

impl Drop for Osd {
    fn drop(&mut self) {
        // SAFETY: our own hook.
        unsafe { self.unhook() };
        restore();
    }
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object != 0 || !matches!(event, EVENT_OBJECT_CREATE | EVENT_OBJECT_SHOW | EVENT_OBJECT_HIDE | EVENT_OBJECT_LOCATIONCHANGE) {
        return;
    }
    let mut pid = 0;
    let known = hwnd.0 as isize == HIDDEN.load(SeqCst);
    if known || event == EVENT_OBJECT_CREATE && GetWindowThreadProcessId(hwnd, Some(&mut pid)) != 0 && is_it(hwnd, pid) {
        let notch = HWND(window::NOTCH_HWND.with(|h| h.get()) as *mut _);
        let _ = PostMessageW(Some(notch), WM_OSD, WPARAM(event as usize), LPARAM(0));
    }
}

impl App {
    /// The notch's slider stands in for Windows' pop-up now, or not.
    pub(crate) unsafe fn update_osd(&mut self, on: bool) {
        if !on {
            self.osd = None;
        } else if self.osd.is_none() {
            dock::keep_guard();
            let mut osd = Osd::new();
            osd.look(shell(), false);
            self.osd = Some(osd);
        }
    }

    /// The volume or the brightness was changed elsewhere, and the notch shows it.
    pub(crate) unsafe fn osd_told(&mut self, volume: bool) {
        if let Some(osd) = &mut self.osd {
            osd.told = Some((Instant::now(), volume));
            osd.look(shell(), true);
            osd.veil(); // it may be up for something else
        }
    }

    pub(crate) unsafe fn on_osd(&mut self, event: u32) {
        let Some(osd) = &mut self.osd else { return };
        match event {
            EVENT_OBJECT_CREATE => osd.look(shell(), true),
            EVENT_OBJECT_HIDE => osd.veil(), // for the next time
            _ if IsWindowVisible(osd.hwnd).as_bool() => {
                SetTimer(Some(self.hwnd), OSD_TIMER, JUDGE_MS, None);
            }
            _ => {}
        }
    }

    pub(crate) unsafe fn judge_osd(&mut self) {
        let _ = KillTimer(Some(self.hwnd), OSD_TIMER);
        let at_end = !(0.005..0.995).contains(&self.sound.volume);
        let Some(osd) = self.osd.as_mut().filter(|o| IsWindowVisible(o.hwnd).as_bool()) else { return };
        let (now, told) = (size(osd.hwnd), osd.told.map(|t| t.0.elapsed()));
        if !is_ours(told, at_end, osd.volume == Some(now)) {
            return winstart::unveil(osd.hwnd);
        }
        if told.is_some_and(|t| t < TOLD) {
            if osd.told.is_some_and(|t| t.1) {
                osd.volume = Some(now);
            }
        } else {
            self.show_hud(Hud::Volume);
            self.redraw();
        }
    }
}

#[cfg(test)]
#[path = "tests/osd.rs"]
mod tests;
