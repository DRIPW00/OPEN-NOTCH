//! The tray icons, for the top bar's dropdown. Apps put an icon in the tray by sending a message
//! to the window named "Shell_TrayWnd", the taskbar. While the redesigned desktop is on, a hidden
//! window of ours has that name too and sits in front: it notes each message and passes it on to
//! the real taskbar, whose answer goes back to the app. So Windows' own tray stays complete, and
//! goes on by itself the moment OpenNotch closes or is killed.
//!
//! Every other program that looks for the taskbar finds ours first, too. So it has to be as good as
//! the real one: it has the same properties and place, passes on what's asked of it, and can't be
//! shown, focused or closed by anybody else.
//!
//! Some apps never say it again. Windows keeps a record of every icon it has shown, so those are
//! looked up there (missing.rs) and shown too.
//!
//! It runs on a thread of its own: a busy notch must never hold up another app's icon.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::SHDefExtractIconW;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::dock::taskbar;
use crate::helper::Helper;
use crate::missing;
use crate::pics::{Pic, Pics};

/// How often to check that we're still in front of the taskbar.
const FRONT_MS: u32 = 1000;
/// Said with the message that something changed: it's only about icons, which show in the tray's
/// menu. Some apps change theirs every second.
pub(crate) const ICONS: usize = 1;
/// ... and while a taskbar that has just started doesn't have all of its own yet.
const SOON_MS: u32 = 100;
/// Our window's timers: stay in front; ask every app for its icon; look for the missing ones.
const FRONT: usize = 1;
const ASK: usize = 2;
const MISSING: usize = 3;
/// ... and see which tray icons their apps have larger.
const SHARPEN: usize = 4;
const SHARPEN_MS: u32 = 40;
/// Time for the apps to answer before looking for the missing ones.
const ANSWER_MS: u32 = 2500;
/// Apps are asked once we've been in front of the taskbar this long. As the bar takes its place we
/// step aside a few times (`aside`), and what an app says just then goes past us.
const QUIET_MS: u64 = 500;
/// So often it's waited for that, and so often they're asked again if it came to that after all.
const WAITS: u8 = 6;
const AGAIN: u8 = 2;
/// As long as Windows itself waits for the taskbar.
const PASS_ON_MS: u32 = 4000;

/// What Windows and programs read from the taskbar's window. The first is where its buttons are:
/// without it ITaskbarList fails, and WPF programs with a taskbar button of their own crash as they
/// start. The next three are for GetDpiForShellUIComponent.
const PROPERTIES: [PCWSTR; 7] = [w!("TaskbandHWND"), w!("TaskbarDPI_NotificationArea"), w!("TaskbarDPI_Deskband"), w!("TaskbarDPI_AllTaskbars"), w!("TaskbarMonitor"), w!("IsAutoHideEnabled"), w!("IsExplorerShuttingDown")];
/// With WM_CLOSE: it's from us.
const END: usize = 0x4F4E;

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

/// An app's words for "add this icon" as "change it".
fn as_change(add: &[u8]) -> Option<Vec<u8>> {
    let mut change = add.to_vec();
    change.get_mut(4..8)?.copy_from_slice(&MODIFY.to_le_bytes());
    Some(change)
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

    pub(crate) fn window(&self) -> HWND {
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
    /// The large icons of what's in the tray, by path (and number): most apps hand Windows a tiny
    /// one.
    large: std::cell::RefCell<HashMap<String, Option<Arc<Pic>>>>,
    /// Told (window, message) when an icon changed.
    tell: (isize, u32),
}

/// How far we are with asking every app for its icon.
#[derive(Clone, Copy, Default)]
struct Asking {
    waits: u8,
    again: u8,
    /// When they were asked, in Windows' ms; 0: they weren't, or all is said.
    at: u64,
}

impl Asking {
    /// Is it time to ask? `past`: when icons may last have gone past us.
    fn ready(&mut self, now: u64, past: u64) -> bool {
        let ready = now.saturating_sub(past) >= QUIET_MS || self.waits >= WAITS;
        (self.waits, self.at) = if ready { (0, now) } else { (self.waits + 1, 0) };
        ready
    }

    /// They've had time to answer. Did some of that go past us, and do we ask again?
    fn missed(&mut self, past: u64) -> bool {
        let at = std::mem::take(&mut self.at);
        let missed = at != 0 && past >= at && self.again < AGAIN;
        self.again = if missed { self.again + 1 } else { 0 };
        missed
    }
}

/// When icons may last have gone past us, to the taskbar itself.
static PAST_US: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static HOST: std::cell::RefCell<Option<Host>> = const { std::cell::RefCell::new(None) };
    static ASKING: std::cell::Cell<Asking> = const { std::cell::Cell::new(Asking { waits: 0, again: 0, at: 0 }) };
}

/// Do something with how far the asking is.
fn asking(f: impl FnOnce(&mut Asking) -> bool) -> bool {
    let mut a = ASKING.get();
    let said = f(&mut a);
    ASKING.set(a);
    said
}

pub(crate) struct TrayHost {
    icons: Arc<Mutex<Vec<TrayIcon>>>,
    hwnd: isize,
    thread: Option<JoinHandle<()>>,
}

impl Host {
    /// The very same icon, but large, if it's from a file: Windows knows which.
    unsafe fn whole(&self, icon: HICON) -> Option<Arc<Pic>> {
        let mut about = ICONINFOEXW { cbSize: std::mem::size_of::<ICONINFOEXW>() as u32, ..Default::default() };
        if !GetIconInfoExW(icon, &mut about).as_bool() {
            return None;
        }
        let _ = DeleteObject(about.hbmColor.into());
        let _ = DeleteObject(about.hbmMask.into());
        if about.wResID == 0 || about.szModName[0] == 0 {
            return None;
        }
        let number = about.wResID as i32;
        let key = format!("{},{number}", String::from_utf16_lossy(&about.szModName).trim_end_matches('\0'));
        self.large.borrow_mut().entry(key).or_insert_with(|| {
            let mut large = HICON::default();
            // Below zero: by its number, not by how many come before it.
            let found = SHDefExtractIconW(PCWSTR(about.szModName.as_ptr()), -number, 0, Some(&mut large), None, crate::apps::pic_px() as u32) == S_OK;
            let pic = found.then(|| self.pics.as_ref()?.icon(large)).flatten().map(Arc::new);
            if !large.is_invalid() {
                let _ = DestroyIcon(large);
            }
            pic
        }).clone()
    }

    /// The same picture as `small`, but larger, if its program has it. `load`: also if that has to
    /// be read first; no app is waiting for us.
    unsafe fn larger(&self, window: HWND, small: &Pic, load: Option<&mut Helper>) -> Option<Arc<Pic>> {
        let mut pid = 0;
        GetWindowThreadProcessId(window, Some(&mut pid));
        let path = crate::privacy::process_path(pid)?;
        let mut all = self.large.borrow_mut();
        if let Some(helper) = load.filter(|_| !all.contains_key(&path)) {
            let big = helper.picture(&path);
            if !helper.silent() {
                all.insert(path.clone(), big);
            }
        }
        all.get(&path)?.clone().filter(|big| small.is_small(big))
    }

    /// Look at them all. True if one got better.
    unsafe fn sharpen(&self) -> bool {
        let now: Vec<(HWND, Arc<Pic>)> = self.icons.lock().map(|i| i.iter().filter(|i| !i.recorded).filter_map(|i| Some((i.window(), i.pic.clone()?))).collect()).unwrap_or_default();
        let mut helper = Helper::default();
        let better: Vec<(u64, Arc<Pic>)> = now.iter().filter_map(|(window, small)| Some((small.id, self.larger(*window, small, Some(&mut helper))?))).collect();
        if let Ok(mut icons) = self.icons.lock() {
            for icon in icons.iter_mut() {
                if let Some((_, big)) = better.iter().find(|(id, _)| icon.pic.as_ref().is_some_and(|p| p.id == *id)) {
                    icon.pic = Some(big.clone());
                }
            }
        }
        !better.is_empty()
    }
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
                HOST.with(|h| *h.borrow_mut() = Some(Host { pics: Pics::new().ok(), icons: host_icons, large: Default::default(), tell }));
                let hwnd = create();
                let _ = ready.send(hwnd.map_or(0, |h| h.0 as isize));
                if hwnd.is_none() {
                    return;
                }
                let mut msg = MSG::default();
                loop {
                    if GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        DispatchMessageW(&msg);
                    } else if msg.hwnd.is_invalid() {
                        break; // our own end
                    } else if let Some(bar) = taskbar() {
                        let _ = PostMessageW(Some(bar), WM_QUIT, msg.wParam, msg.lParam); // somebody's, for Explorer
                    }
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
            let _ = stay_in_front(host);
        }
        answer
    }

    /// Pass a click on to the icon's app, which may open its window or menu. `menu`: where it was
    /// clicked. True if that loses the keyboard to Windows' tray.
    pub(crate) unsafe fn click(&self, icon: &TrayIcon, right: bool, double: bool, menu: HWND, notch: HWND) -> bool {
        if icon.recorded || icon.callback == 0 {
            missing::click(icon, if right { missing::Click::Right } else if double { missing::Click::Double } else { missing::Click::Left }, menu, notch);
            return true;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(icon.window(), Some(&mut pid));
        let _ = AllowSetForegroundWindow(pid);
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        for (a, b) in click_messages(icon.version, icon.id, right, double, (p.x, p.y)) {
            let _ = PostMessageW(Some(icon.window()), icon.callback, WPARAM(a as usize), LPARAM(b as i32 as isize));
        }
        false
    }
}

impl Drop for TrayHost {
    fn drop(&mut self) {
        if self.hwnd != 0 {
            // SAFETY: our own window; it closes itself on its thread.
            let _ = unsafe { PostMessageW(Some(HWND(self.hwnd as *mut _)), WM_CLOSE, WPARAM(END), LPARAM(0)) };
        }
        if let Some(thread) = self.thread.take() {
            let _ = crate::helper::without(|| thread.join());
        }
    }
}

unsafe fn create() -> Option<HWND> {
    let instance: HINSTANCE = GetModuleHandleW(None).ok()?.into();
    let class = w!("Shell_TrayWnd");
    let wc = WNDCLASSW { lpfnWndProc: Some(host_proc), hInstance: instance, lpszClassName: class, ..Default::default() };
    RegisterClassW(&wc); // again after switching off and on: fails harmlessly
    // Never shown; and if another program shows "the taskbar", layered as it is there's nothing to
    // see or click. Not on top yet, so behind the taskbar until it has all that programs look for.
    let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None).ok()?;
    // Sandboxed apps may send to the taskbar too.
    let _ = ChangeWindowMessageFilterEx(hwnd, WM_COPYDATA, MSGFLT_ALLOW, None);
    check(hwnd);
    Some(hwnd)
}

/// See that all is as it should be, and when to look again.
unsafe fn check(hwnd: HWND) {
    let wait = if stay_in_front(hwnd) { FRONT_MS } else { SOON_MS };
    SetTimer(Some(hwnd), FRONT, wait, None);
}

/// Give our window what the real taskbar's has, and its place. False if that has no buttons: no
/// Explorer, or one that has just started.
unsafe fn be_like(hwnd: HWND, bar: Option<HWND>) -> bool {
    for name in PROPERTIES {
        let real = bar.map(|b| GetPropW(b, name)).unwrap_or_default();
        if real.is_invalid() {
            let _ = RemovePropW(hwnd, name); // that of an Explorer that's gone
        } else if GetPropW(hwnd, name) != real {
            let _ = SetPropW(hwnd, name, Some(real));
        }
    }
    let (mut is, mut r) = (RECT::default(), RECT::default());
    if bar.is_some_and(|b| GetWindowRect(b, &mut r).is_ok()) && GetWindowRect(hwnd, &mut is).is_ok() && is != r {
        let _ = SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSENDCHANGING);
    }
    IsWindow(Some(HWND(GetPropW(hwnd, PROPERTIES[0]).0))).as_bool()
}

/// Apps find the first window with the name: keep ours in front of the taskbar. False if the
/// taskbar isn't complete yet.
unsafe fn stay_in_front(hwnd: HWND) -> bool {
    let complete = be_like(hwnd, taskbar());
    if FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).is_ok_and(|first| first != hwnd) {
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOSENDCHANGING);
        PAST_US.store(GetTickCount64(), SeqCst);
    }
    complete
}

/// What Explorer says to all windows once its taskbar is there. We say it too (ASK).
fn taskbar_created() -> u32 {
    static SAID: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    // SAFETY: only looks up a number by its name.
    *SAID.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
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
    let _ = PostMessageW(Some(HWND(tell.0 as *mut _)), tell.1, WPARAM(ICONS), LPARAM(0));
}

unsafe fn pass_on(msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let mut answer = 0usize;
    if let Some(bar) = taskbar() {
        // What opens may come to the front: the sender let "the taskbar" do that, which was us. Not
        // for WM_COPYDATA, which opens nothing: only one program has that right at a time, and an
        // app you've just clicked (`click`) asks where its icon is before it uses it for its menu.
        if msg != WM_COPYDATA {
            let mut pid = 0;
            GetWindowThreadProcessId(bar, Some(&mut pid));
            let _ = AllowSetForegroundWindow(pid);
        }
        // Nobody waits for an answer. Not so for WM_COPYDATA, also if it's from this very thread, which
        // counts as no message at all: that's missing.rs asking where an icon is.
        if msg != WM_COPYDATA && !InSendMessage().as_bool() {
            let _ = PostMessageW(Some(bar), msg, wparam, lparam);
            return LRESULT(0);
        }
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
                let mut answer = pass_on(msg, wparam, lparam);
                // We ask apps to put their icons back, but the taskbar still has them and refuses.
                // Told so, many don't go on to say how they want to be clicked.
                if let Some(mut again) = note.as_ref().filter(|n| n.what == ADD && answer.0 == 0).and_then(|_| as_change(std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize))) {
                    let data = COPYDATASTRUCT { lpData: again.as_mut_ptr().cast(), ..*data };
                    answer = pass_on(msg, wparam, LPARAM(&data as *const _ as isize));
                }
                if let Some(note) = note {
                    HOST.with(|h| {
                        let Ok(host) = h.try_borrow() else { return };
                        let Some(host) = host.as_ref() else { return };
                        // The app may delete its icon once we've answered: copy the picture now.
                        let icon = HICON(note.icon as i32 as isize as *mut _);
                        let pic = if note.flags & HAS_ICON != 0 && !icon.is_invalid() { host.pics.as_ref().and_then(|p| p.icon(icon)).map(Arc::new) } else { None };
                        // The app is waiting: for now only what's known already.
                        let window = HWND(note.hwnd as i32 as isize as *mut _);
                        let pic = pic.map(|p| host.whole(icon).or_else(|| host.larger(window, &p, None)).unwrap_or(p));
                        if pic.is_some() {
                            SetTimer(Some(hwnd), SHARPEN, SHARPEN_MS, None);
                        }
                        if let Ok(mut icons) = host.icons.lock() {
                            note_down(&mut icons, &note, pic, answer.0 != 0);
                            if icons.iter().any(|i| i.pic.is_none() && i.is(note.hwnd, note.id, None)) {
                                SetTimer(Some(hwnd), MISSING, ANSWER_MS, None);
                            }
                        }
                        let _ = PostMessageW(Some(HWND(host.tell.0 as *mut _)), host.tell.1, WPARAM(ICONS), LPARAM(0));
                    });
                }
                answer
            }
            WM_TIMER => {
                match wparam.0 {
                    ASK => {
                        check(hwnd);
                        if !asking(|a| a.ready(GetTickCount64(), PAST_US.load(SeqCst))) {
                            SetTimer(Some(hwnd), ASK, QUIET_MS as u32, None);
                            return LRESULT(0);
                        }
                        let _ = KillTimer(Some(hwnd), ASK);
                        let created = taskbar_created();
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
                        if asking(|a| a.missed(PAST_US.load(SeqCst))) {
                            SetTimer(Some(hwnd), ASK, QUIET_MS as u32, None);
                        }
                    }
                    SHARPEN => {
                        let _ = KillTimer(Some(hwnd), SHARPEN);
                        HOST.with(|h| {
                            let Ok(host) = h.try_borrow() else { return };
                            if let Some(host) = host.as_ref().filter(|h| h.sharpen()) {
                                let _ = PostMessageW(Some(HWND(host.tell.0 as *mut _)), host.tell.1, WPARAM(ICONS), LPARAM(0));
                            }
                        });
                    }
                    _ => check(hwnd),
                }
                LRESULT(0)
            }
            WM_DESTROY => {
                be_like(hwnd, None);
                PostQuitMessage(0);
                LRESULT(0)
            }
            // A new taskbar, or only us asking for icons: looking does no harm, and says nothing.
            _ if msg == taskbar_created() => {
                check(hwnd);
                // It was in front of us for a moment: icons put back then went past us.
                SetTimer(Some(hwnd), MISSING, ANSWER_MS * 2, None);
                LRESULT(0)
            }
            // Not into Explorer: it would ask whether to shut down, for a program that closes ours.
            WM_CLOSE if wparam.0 != END => LRESULT(0),
            // Explorer itself puts "the taskbar" in front now and then.
            WM_SETFOCUS => {
                if let Some(bar) = taskbar() {
                    let _ = SetForegroundWindow(bar);
                }
                LRESULT(0)
            }
            // "Show the desktop", "Run", "cascade windows", as scripts ask for them; Start.
            WM_COMMAND | WM_HOTKEY => pass_on(msg, wparam, lparam),
            WM_SYSCOMMAND if wparam.0 as u32 & 0xFFF0 == SC_TASKLIST => pass_on(msg, wparam, lparam),
            // The taskbar's private messages.
            _ if (WM_USER..0xC000).contains(&msg) => pass_on(msg, wparam, lparam),
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
#[path = "tests/tray_host.rs"]
mod tests;
