//! The tray icons, for the top bar's dropdown. Apps put an icon in the tray by sending a message
//! to the window named "Shell_TrayWnd", the taskbar. While the redesigned desktop is on, a hidden
//! window of ours has that name too and sits in front: it notes each message and passes it on to
//! the real taskbar, whose answer goes back to the app. So Windows' own tray stays complete, and
//! goes on by itself the moment OpenNotch closes or is killed.
//!
//! Some apps never say it again. Windows keeps a record of every icon it has shown, so those are
//! looked up there (missing.rs) and shown too.
//!
//! It runs on a thread of its own: a busy notch must never hold up another app's icon.

use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::dock::taskbar;
use crate::missing;
use crate::pics::{Pic, Pics};

/// How often to check that we're still in front of the taskbar.
const FRONT_MS: u32 = 1000;
/// Our window's timers: stay in front; ask every app for its icon; look for the missing ones.
const FRONT: usize = 1;
const ASK: usize = 2;
const MISSING: usize = 3;
/// Time for the apps to answer before looking for the missing ones.
const ANSWER_MS: u32 = 2500;
/// As long as Windows itself waits for the taskbar.
const PASS_ON_MS: u32 = 4000;

/// Windows' own icons for the volume, the network, the battery and notifications, announced when
/// Explorer starts. The notch has the first three, and Windows shows none of them in its list.
const WINDOWS_OWN: [u8; 4] = [0x73, 0x74, 0x75, 0x76];

/// Is it one of those? Their GUIDs differ in a single byte: 7820AE73-23E3-4229-82C1-E41CB67D5B9C.
fn windows_own(guid: [u8; 16]) -> bool {
    let rest = [0xAE, 0x20, 0x78, 0xE3, 0x23, 0x29, 0x42, 0x82, 0xC1, 0xE4, 0x1C, 0xB6, 0x7D, 0x5B, 0x9C];
    WINDOWS_OWN.contains(&guid[0]) && guid[1..] == rest
}

const MAGIC: u32 = 0x3475_3423;
const ADD: u32 = 0;
const MODIFY: u32 = 1;
const DELETE: u32 = 2;
const SETVERSION: u32 = 4;
const HAS_CALLBACK: u32 = 1;
const HAS_ICON: u32 = 2;
const HAS_TIP: u32 = 4;
const HAS_STATE: u32 = 8;
const HAS_GUID: u32 = 0x20;

/// What an app says about its icon: the message behind Shell_NotifyIcon.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Note {
    what: u32,
    hwnd: u32,
    id: u32,
    flags: u32,
    callback: u32,
    icon: u32,
    tip: String,
    hidden: bool,
    version: u32,
    guid: [u8; 16],
}

impl Note {
    /// The message is a 32-bit NOTIFYICONDATAW behind two numbers, whatever the app is.
    fn parse(b: &[u8]) -> Option<Note> {
        let u32_at = |at: usize| b.get(at..at + 4).map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]));
        if u32_at(0)? != MAGIC {
            return None;
        }
        let wide: Vec<u16> = b.get(32..288).unwrap_or_default().as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).collect();
        let mut guid = [0; 16];
        if let Some(g) = b.get(944..960) {
            guid.copy_from_slice(g);
        }
        Some(Note {
            what: u32_at(4)?,
            hwnd: u32_at(12)?,
            id: u32_at(16)?,
            flags: u32_at(20)?,
            callback: u32_at(24)?,
            icon: u32_at(28)?,
            tip: String::from_utf16_lossy(&wide),
            hidden: u32_at(288).unwrap_or(0) & u32_at(292).unwrap_or(0) & 1 != 0,
            version: u32_at(808).unwrap_or(0),
            guid,
        })
    }
}

#[derive(Clone, Default)]
pub(crate) struct TrayIcon {
    hwnd: u32,
    id: u32,
    guid: Option<[u8; 16]>,
    callback: u32,
    version: u32,
    hidden: bool,
    pub(crate) tip: String,
    pub(crate) pic: Option<Arc<Pic>>,
    /// Known from Windows' records only: clicks go through Windows' own tray.
    pub(crate) recorded: bool,
}

impl TrayIcon {
    pub(crate) fn from_record(hwnd: u32, id: u32, guid: Option<[u8; 16]>, tip: String, pic: Option<Arc<Pic>>) -> TrayIcon {
        TrayIcon { hwnd, id, guid, tip, pic, recorded: true, ..Default::default() }
    }

    /// Is this the icon with that ID, or of that window?
    pub(crate) fn is(&self, hwnd: u32, id: u32, guid: Option<[u8; 16]>) -> bool {
        if guid.is_some() { self.guid == guid } else { self.hwnd == hwnd && self.id == id }
    }

    fn window(&self) -> HWND {
        HWND(self.hwnd as i32 as isize as *mut _)
    }
}

/// Bring the list up to date. `taken`: the taskbar accepted the message.
fn note_down(icons: &mut Vec<TrayIcon>, n: &Note, pic: Option<Arc<Pic>>, taken: bool) {
    let guid = (n.flags & HAS_GUID != 0).then_some(n.guid);
    let at = icons.iter().position(|i| i.is(n.hwnd, n.id, guid));
    match n.what {
        DELETE => {
            if let Some(at) = at {
                icons.remove(at);
            }
        }
        SETVERSION => {
            if let Some(at) = at {
                icons[at].version = n.version;
            }
        }
        ADD | MODIFY => {
            let at = match at {
                Some(at) => at,
                // An app adding its icon again is refused by the taskbar, which still has it;
                // changes to one the taskbar doesn't know are nothing.
                None if n.what == ADD || taken => {
                    icons.push(TrayIcon { hwnd: n.hwnd, id: n.id, guid, ..Default::default() });
                    icons.len() - 1
                }
                None => return,
            };
            let i = &mut icons[at];
            if n.hwnd != 0 {
                (i.hwnd, i.id) = (n.hwnd, n.id);
            }
            if n.flags & HAS_CALLBACK != 0 {
                (i.callback, i.recorded) = (n.callback, false);
            }
            // Without one an app blinks its icon: the last picture stays.
            if pic.is_some() {
                i.pic = pic;
            }
            if n.flags & HAS_TIP != 0 {
                i.tip = n.tip.clone();
            }
            if n.flags & HAS_STATE != 0 {
                i.hidden = n.hidden;
            }
        }
        _ => {}
    }
}

/// The messages a click means to the icon's app: (wParam, lParam) for each.
fn click_messages(version: u32, id: u32, right: bool, double: bool, at: (i32, i32)) -> Vec<(u32, u32)> {
    let mut said = vec![WM_MOUSEMOVE];
    said.extend(match (right, double) {
        (true, _) => [WM_RBUTTONDOWN, WM_RBUTTONUP],
        (_, true) => [WM_LBUTTONDBLCLK, WM_LBUTTONUP],
        _ => [WM_LBUTTONDOWN, WM_LBUTTONUP],
    });
    if version >= 3 && !double {
        said.push(if right { WM_CONTEXTMENU } else { WM_USER }); // WM_USER: NIN_SELECT
    }
    let point = (at.0 as u32 & 0xFFFF) | (at.1 as u32) << 16;
    said.into_iter().map(|m| if version >= 4 { (point, m | id << 16) } else { (id, m) }).collect()
}

struct Host {
    pics: Option<Pics>,
    icons: Arc<Mutex<Vec<TrayIcon>>>,
    /// Told (window, message) when an icon changed.
    tell: (isize, u32),
}

thread_local! {
    static HOST: std::cell::RefCell<Option<Host>> = const { std::cell::RefCell::new(None) };
}

pub(crate) struct TrayHost {
    icons: Arc<Mutex<Vec<TrayIcon>>>,
    hwnd: isize,
    thread: Option<JoinHandle<()>>,
}

impl TrayHost {
    pub(crate) fn start(tell: HWND, msg: u32) -> TrayHost {
        let icons = Arc::new(Mutex::new(Vec::new()));
        let host_icons = icons.clone();
        let tell = (tell.0 as isize, msg);
        let (ready, hwnd) = channel();
        let thread = std::thread::Builder::new()
            .name("tray".into())
            .spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                HOST.with(|h| *h.borrow_mut() = Some(Host { pics: Pics::new().ok(), icons: host_icons, tell }));
                let hwnd = create();
                let _ = ready.send(hwnd.map_or(0, |h| h.0 as isize));
                if hwnd.is_none() {
                    return;
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    DispatchMessageW(&msg);
                }
            })
            .ok();
        TrayHost { icons, hwnd: hwnd.recv().unwrap_or(0), thread }
    }

    /// Have every app put its icon in the tray again, as after a restart of Explorer. Not while
    /// our own window is `aside`: what they say then goes past us.
    pub(crate) unsafe fn ask(&self) {
        self.post(ASK);
    }

    /// Look again for icons that were never announced.
    pub(crate) unsafe fn look(&self) {
        self.post(MISSING);
    }

    unsafe fn post(&self, timer: usize) {
        if self.hwnd != 0 {
            let _ = PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_TIMER, WPARAM(timer), LPARAM(0));
        }
    }

    /// The icons to show, oldest first, without those the notch makes unnecessary: Windows'
    /// own and ours.
    pub(crate) fn icons(&self) -> Vec<TrayIcon> {
        let Ok(mut icons) = self.icons.lock() else { return Vec::new() };
        // SAFETY: only asks whether a window still exists.
        icons.retain(|i| i.recorded || unsafe { IsWindow(Some(i.window())) }.as_bool());
        let ours = |i: &TrayIcon| {
            let mut pid = 0;
            // SAFETY: only asks whose window it is.
            unsafe { GetWindowThreadProcessId(i.window(), Some(&mut pid)) };
            pid == std::process::id()
        };
        icons.iter().filter(|i| !i.hidden && !i.guid.is_some_and(windows_own) && !ours(i)).cloned().collect()
    }

    /// Ask the real taskbar something. It can't answer when our own process's question about
    /// screen edges comes through our window, so that steps aside meanwhile.
    pub(crate) unsafe fn aside<R>(&self, ask: impl FnOnce() -> R) -> R {
        let host = HWND(self.hwnd as *mut _);
        if self.hwnd != 0 {
            let _ = SetWindowPos(host, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOSENDCHANGING);
        }
        let answer = ask();
        if self.hwnd != 0 {
            stay_in_front(host);
        }
        answer
    }

    /// Pass a click on to the icon's app, which may open its window or menu.
    pub(crate) unsafe fn click(&self, icon: &TrayIcon, right: bool, double: bool) {
        if icon.recorded || icon.callback == 0 {
            return missing::click(icon.tip.clone(), right);
        }
        let mut pid = 0;
        GetWindowThreadProcessId(icon.window(), Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        for (a, b) in click_messages(icon.version, icon.id, right, double, (p.x, p.y)) {
            let _ = PostMessageW(Some(icon.window()), icon.callback, WPARAM(a as usize), LPARAM(b as i32 as isize));
        }
    }
}

impl Drop for TrayHost {
    fn drop(&mut self) {
        if self.hwnd != 0 {
            // SAFETY: our own window; it closes itself on its thread.
            let _ = unsafe { PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

unsafe fn create() -> Option<HWND> {
    let instance: HINSTANCE = GetModuleHandleW(None).ok()?.into();
    let class = w!("Shell_TrayWnd");
    let wc = WNDCLASSW { lpfnWndProc: Some(host_proc), hInstance: instance, lpszClassName: class, ..Default::default() };
    RegisterClassW(&wc); // again after switching off and on: fails harmlessly
    // Never shown. In the taskbar's place, for apps that ask where the tray is.
    let mut r = RECT::default();
    if let Some(bar) = taskbar() {
        let _ = GetWindowRect(bar, &mut r);
    }
    let hwnd = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!(""), WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, Some(instance), None).ok()?;
    // Sandboxed apps may send to the taskbar too.
    let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
    SetTimer(Some(hwnd), FRONT, FRONT_MS, None);
    Some(hwnd)
}

/// Apps find the first window with the name: keep ours in front of the taskbar.
unsafe fn stay_in_front(hwnd: HWND) {
    if FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).is_ok_and(|first| first != hwnd) {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOSENDCHANGING);
    }
}

/// Put what the records say in the list, in place of what they said before.
fn add_found(icons: &mut Vec<TrayIcon>, found: Vec<TrayIcon>) {
    icons.retain(|i| !i.recorded);
    for f in found {
        let Some(i) = icons.iter_mut().find(|i| i.is(f.hwnd, f.id, f.guid)) else {
            icons.push(f);
            continue;
        };
        if i.pic.is_none() {
            i.pic = f.pic;
        }
        if i.tip.is_empty() {
            i.tip = f.tip;
        }
    }
}

/// Bring the icons that were never announced up to date with Windows' records.
unsafe fn add_missing() {
    let Some((icons, tell)) = HOST.with(|h| h.borrow().as_ref().map(|h| (h.icons.clone(), h.tell))) else { return };
    // One without a picture we heard of only in passing: it's looked up like the others.
    let said: Vec<TrayIcon> = icons.lock().map(|i| i.iter().filter(|i| !i.recorded && i.pic.is_some()).cloned().collect()).unwrap_or_default();
    // Asking Windows sends messages through our own window, so nothing may be held here.
    let Some(pics) = Pics::new().ok() else { return };
    let found = missing::find(&said, &pics);
    if let Ok(mut icons) = icons.lock() {
        add_found(&mut icons, found);
    }
    let _ = PostMessageW(Some(HWND(tell.0 as *mut _)), tell.1, WPARAM(0), LPARAM(0));
}

unsafe fn pass_on(msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let mut answer = 0usize;
    if let Some(bar) = taskbar() {
        SendMessageTimeoutW(bar, msg, wparam, lparam, SMTO_NORMAL, PASS_ON_MS, Some(&mut answer));
    }
    LRESULT(answer as isize)
}

extern "system" fn host_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_COPYDATA => {
                let data = &*(lparam.0 as *const COPYDATASTRUCT);
                // 1: about an icon. The rest (screen edges, icon places) is only passed on.
                let note = if data.dwData == 1 && !data.lpData.is_null() {
                    Note::parse(std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize))
                } else {
                    None
                };
                let answer = pass_on(msg, wparam, lparam);
                if let Some(note) = note {
                    HOST.with(|h| {
                        let Ok(host) = h.try_borrow() else { return };
                        let Some(host) = host.as_ref() else { return };
                        // The app may delete its icon once we've answered: copy the picture now.
                        let icon = HICON(note.icon as i32 as isize as *mut _);
                        let pic = if note.flags & HAS_ICON != 0 && !icon.is_invalid() { host.pics.as_ref().and_then(|p| p.icon(icon)).map(Arc::new) } else { None };
                        if let Ok(mut icons) = host.icons.lock() {
                            note_down(&mut icons, &note, pic, answer.0 != 0);
                            if icons.iter().any(|i| i.pic.is_none() && i.is(note.hwnd, note.id, None)) {
                                SetTimer(Some(hwnd), MISSING, ANSWER_MS, None);
                            }
                        }
                        let _ = PostMessageW(Some(HWND(host.tell.0 as *mut _)), host.tell.1, WPARAM(0), LPARAM(0));
                    });
                }
                answer
            }
            WM_TIMER => {
                match wparam.0 {
                    ASK => {
                        stay_in_front(hwnd);
                        let created = RegisterWindowMessageW(w!("TaskbarCreated"));
                        let _ = SendNotifyMessageW(HWND_BROADCAST, created, WPARAM(0), LPARAM(0));
                        // Windows made only for messages aren't told by that.
                        for window in missing::message_windows() {
                            let _ = SendNotifyMessageW(window, created, WPARAM(0), LPARAM(0));
                        }
                        SetTimer(Some(hwnd), MISSING, ANSWER_MS, None);
                    }
                    MISSING => {
                        let _ = KillTimer(Some(hwnd), MISSING);
                        add_missing();
                    }
                    _ => stay_in_front(hwnd),
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            // The taskbar's private messages.
            _ if (WM_USER..0xC000).contains(&msg) => pass_on(msg, wparam, lparam),
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
#[path = "tests/tray_host.rs"]
mod tests;
