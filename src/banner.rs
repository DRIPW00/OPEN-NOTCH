//! Windows' own notification pop-ups, while the notch shows them instead (toast.rs).
//!
//! Windows has one window for them all and only cloaks it in between. A thread here makes that
//! window invisible and lets the pointer through it, as dock.rs does with the taskbar, but
//! leaves it be otherwise: Windows still decides what pops up (do not disturb, each app's own
//! switch), plays the sound, and puts it in its list. What it says is read from there (UI
//! Automation), and its picture and what a click means from Windows' own records. A click on
//! ours is one on Windows' button, so it does what it always does, whatever kind of app it is.
//! Many apps (Discord) only hear of a click that way, and Windows' goes after some 6 s. So while the
//! pointer rests on ours, theirs lies under it for a blink now and then (`touch`): it stays as long
//! as it's pointed at. Once it has gone all the same, we tell the app ourselves (`activate`).
//!
//! Nothing in Windows' settings changes and nothing is kept or sent. It's given back when this is
//! switched off or OpenNotch closes, and by the copy on guard (dock.rs) if we crash.

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::SeqCst};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::core::{w, Interface, Result, BSTR, GUID, HSTRING, PCWSTR};
use windows::Data::Xml::Dom::{XmlDocument, XmlElement};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_MOVE, MOUSEINPUT};
use windows::Win32::UI::Notifications::{INotificationActivationCallback, NOTIFICATION_USER_INPUT_DATA};
use windows::Win32::UI::Shell::{ApplicationActivationManager, IApplicationActivationManager, IShellItem2, SHCreateItemFromParsingName, AO_NONE};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::helper::Helper;
use crate::pics::{Pic, Pics};

/// To the notch: what's popping up has changed.
pub(crate) const WM_TOAST: u32 = WM_APP + 44;
/// To the notch: the pointer is on it again, if it's still there (`touch`).
pub(crate) const WM_TOUCHED: u32 = WM_APP + 53;
/// To our thread: something was said; the window was shown or cloaked.
const WM_SAID: u32 = WM_APP + 1;
const WM_SEEN: u32 = WM_APP + 2;
/// While Windows' is up, look this often: more may come, and progress moves on.
const LOOK_MS: u32 = 120;
/// It's in Windows' records by then; if not, it's shown with the words alone.
const RECORDED: Duration = Duration::from_millis(450);
/// So many of the newest are looked through for the one that's up.
const NEWEST: i64 = 16;
/// Pictures of people and in messages are kept this large, px.
const FACE_PX: u32 = 96;

/// Who hears of a click.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum How {
    #[default]
    App,
    /// It's an address to open.
    Link,
    /// Windows does it itself (snooze, dismiss).
    Windows,
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub(crate) enum Tone {
    #[default]
    Plain,
    Good,
    Bad,
}

#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct Press {
    pub(crate) label: String,
    pub(crate) tone: Tone,
    args: String,
    how: How,
}

/// What a notification says and does, as its app wrote it.
#[derive(Clone, Default, PartialEq, Debug)]
struct Said {
    title: String,
    text: String,
    launch: String,
    how: How,
    buttons: Vec<Press>,
    /// The box to answer in: its name, and what it says while empty.
    reply: Option<(String, String)>,
    /// Which button sends what's in it.
    sends: Option<usize>,
    /// The picture of who it's from, and whether it's round; one in it.
    face: Option<(String, bool)>,
    image: Option<String>,
    /// A call, an alarm, a reminder: it stays until something is done about it.
    stays: bool,
}

/// One that's popping up.
#[derive(Clone, Default)]
pub(crate) struct Toast {
    /// Windows' number for it (one of ours if it isn't known).
    pub(crate) id: u32,
    pub(crate) app: String,
    /// Its ID, if known.
    pub(crate) app_id: String,
    pub(crate) title: String,
    pub(crate) text: String,
    pub(crate) pic: Option<Arc<Pic>>,
    pub(crate) face: Option<Arc<Pic>>,
    pub(crate) round: bool,
    pub(crate) image: Option<Arc<Pic>>,
    pub(crate) buttons: Vec<Press>,
    /// What the box to answer in says while it's empty, and which button sends it.
    pub(crate) reply: Option<String>,
    pub(crate) sends: Option<usize>,
    pub(crate) progress: Option<(Option<f32>, String)>,
    pub(crate) stays: bool,
    /// It's one of ours, not Windows': its sign, and the colour of that.
    pub(crate) sign: Option<(crate::gfx::Icon, u32)>,
}

impl Press {
    pub(crate) fn ours(label: &str, tone: Tone) -> Press {
        Press { label: label.into(), tone, ..Default::default() }
    }
}

impl PartialEq for Toast {
    fn eq(&self, o: &Toast) -> bool {
        let pics = |t: &Toast| (t.pic.is_some(), t.face.is_some(), t.image.is_some());
        self.id == o.id && self.title == o.title && self.text == o.text && self.buttons == o.buttons && self.progress == o.progress && pics(self) == pics(o)
    }
}

enum Say {
    Hide(bool),
    /// A click on it (None), or on one of its buttons, with what was typed; and whose it is.
    Press(u32, Option<usize>, String, String),
    /// The pointer rests on ours: it mustn't go.
    Keep,
    /// The same for one from the list.
    Open(Box<Record>),
    /// Away with it; it stays in the list.
    Dismiss(u32),
    Stop,
}

pub(crate) struct Banner {
    say: Sender<Say>,
    thread: Option<JoinHandle<()>>,
    id: u32,
    up: Arc<Mutex<Vec<Toast>>>,
}

/// The window we've hidden, for giving it back if we crash; and whether we should.
static HIDDEN: AtomicIsize = AtomicIsize::new(0);
static WANT: AtomicBool = AtomicBool::new(false);
static THREAD: AtomicU32 = AtomicU32::new(0);
/// Theirs is under the pointer for a blink: it hasn't left ours.
static TOUCHING: AtomicBool = AtomicBool::new(false);

pub(crate) fn touching() -> bool {
    TOUCHING.load(SeqCst)
}

pub(crate) fn touched() {
    TOUCHING.store(false, SeqCst);
}

impl Banner {
    /// `tell` gets WM_TOAST whenever something pops up, changes or goes.
    pub(crate) fn start(tell: HWND) -> Banner {
        let (say, said) = channel();
        let (ready, id) = channel();
        let up = Arc::new(Mutex::new(Vec::new()));
        let (ours, tell) = (up.clone(), tell.0 as isize);
        let thread = std::thread::Builder::new().name("banner".into()).spawn(move || unsafe {
            let mut msg = MSG::default();
            let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // so messages can be posted to it
            let id = GetCurrentThreadId();
            THREAD.store(id, SeqCst);
            let _ = ready.send(id);
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _ = run(said, &ours, HWND(tell as *mut _));
            restore();
        }).ok();
        Banner { say, id: id.recv().unwrap_or(0), thread, up }
    }

    fn say(&self, what: Say) {
        let _ = self.say.send(what);
        // SAFETY: a message without anything in it, to a thread of ours.
        let _ = unsafe { PostThreadMessageW(self.id, WM_SAID, WPARAM(0), LPARAM(0)) };
    }

    /// Windows' pop-ups can't be seen (true), or are as they always are.
    pub(crate) fn hide(&self, on: bool) {
        if WANT.swap(on, SeqCst) != on {
            self.say(Say::Hide(on));
        }
    }

    /// What Windows is showing now, or would be, newest first.
    pub(crate) fn up(&self) -> Vec<Toast> {
        self.up.lock().map(|u| u.clone()).unwrap_or_default()
    }

    /// Do what a click on a notification (or on its button) does. It may be an older one.
    pub(crate) fn press(&self, toast: &Toast, button: Option<usize>, typed: String) {
        // SAFETY: a plain call: the app may come to the front; the click was meant for it.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        self.say(Say::Press(toast.id, button, typed, toast.app_id.clone()));
    }

    /// Windows' own stays up some 10 s more.
    pub(crate) fn keep(&self) {
        self.say(Say::Keep);
    }

    /// Open what an older one is about. False: nobody knows.
    pub(crate) fn open(&self, id: u32) -> bool {
        // SAFETY: only reads; and the app may come to the front, as above.
        let Some(record) = (unsafe { records(Some(id)) }).and_then(|mut r| r.pop()) else { return false };
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        self.say(Say::Open(Box::new(record)));
        true
    }

    pub(crate) fn dismiss(&self, id: u32) {
        self.say(Say::Dismiss(id));
    }
}

impl Drop for Banner {
    fn drop(&mut self) {
        WANT.store(false, SeqCst);
        self.say(Say::Stop);
        if let Some(thread) = self.thread.take() {
            // It may be waiting for another app: give the window back ourselves then.
            let since = Instant::now();
            crate::helper::without(|| {
                while !thread.is_finished() && since.elapsed() < Duration::from_millis(600) {
                    std::thread::sleep(Duration::from_millis(5));
                }
            });
            restore();
        }
    }
}

// ---- Windows' window

fn text_of(read: impl Fn(&mut [u16]) -> i32) -> String {
    let mut text = [0u16; 260];
    let n = read(&mut text).clamp(0, 260) as usize;
    String::from_utf16_lossy(&text[..n])
}

/// Is it the shell's window for pop-ups? With none up it's a line at the bottom right, as wide as
/// they are. (Its title is in Windows' language.)
unsafe fn is_banner(hwnd: HWND) -> bool {
    if HIDDEN.load(SeqCst) == hwnd.0 as isize {
        return true;
    }
    if text_of(|t| GetClassNameW(hwnd, t)) != "Windows.UI.Core.CoreWindow" {
        return false;
    }
    let mut r = RECT::default();
    if GetWindowRect(hwnd, &mut r).is_err() || r.bottom != r.top || r.right - r.left < 200 {
        return false;
    }
    is_shells(hwnd)
}

/// One of the shell's windows, whatever is on it.
unsafe fn is_shells(hwnd: HWND) -> bool {
    let mut pid = 0;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    crate::privacy::process_path(pid).is_some_and(|p| p.to_lowercase().ends_with("\\shellexperiencehost.exe"))
}

unsafe fn find() -> Option<HWND> {
    let mut after = None;
    while let Ok(hwnd) = FindWindowExW(None, after, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) {
        if is_banner(hwnd) {
            return Some(hwnd);
        }
        after = Some(hwnd);
    }
    None
}

unsafe fn style(hwnd: HWND) -> WINDOW_EX_STYLE {
    WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32)
}

unsafe fn hide(hwnd: HWND) {
    let want = style(hwnd) | WS_EX_TRANSPARENT | WS_EX_LAYERED;
    if style(hwnd) != want {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want.0 as isize);
    }
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
    HIDDEN.store(hwnd.0 as isize, SeqCst);
}

/// Have Windows' own be pointed at: it lies under the pointer for a blink, to be felt but not seen,
/// and the pointer moves a little, or Windows doesn't notice. A click in this moment is one on it, as
/// it'd be on ours. Nothing else is told, and the window you're in stays in front.
unsafe fn touch(hwnd: HWND, tell: HWND) {
    let (mut r, mut p) = (RECT::default(), POINT::default());
    if GetWindowRect(hwnd, &mut r).is_err() || GetCursorPos(&mut p).is_err() {
        return;
    }
    let place = |x: i32, y: i32| drop(SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE));
    TOUCHING.store(true, SeqCst);
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA);
    place(p.x - (r.right - r.left) / 2, p.y - (r.bottom - r.top) / 2);
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (style(hwnd) & !WS_EX_TRANSPARENT).0 as isize);
    let jog = || for dx in [1, -1] {
        let step = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx, dwFlags: MOUSEEVENTF_MOVE, ..Default::default() } } };
        SendInput(&[step], std::mem::size_of::<INPUT>() as i32);
        std::thread::sleep(Duration::from_millis(12));
    };
    jog();
    jog();
    hide(hwnd);
    place(r.left, r.top);
    jog(); // or Windows still takes the pointer to be on theirs, and tells the notch that it left
    let _ = PostMessageW(Some(tell), WM_TOUCHED, WPARAM(0), LPARAM(0));
}

/// Windows' pop-ups can be seen again. Also for a crash.
pub(crate) fn restore() {
    let hwnd = HWND(HIDDEN.swap(0, SeqCst) as *mut _);
    if !hwnd.is_invalid() {
        // SAFETY: plain calls; a window that's gone just fails.
        unsafe { give_back(hwnd) };
    }
}

unsafe fn give_back(hwnd: HWND) {
    let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
    SetWindowLongPtrW(hwnd, GWL_EXSTYLE, (style(hwnd) & !(WS_EX_LAYERED | WS_EX_TRANSPARENT)).0 as isize);
}

/// The same for the copy on guard, which doesn't know which it was. Only we let the pointer
/// through it.
pub(crate) unsafe fn restore_any() {
    let mut after = None;
    while let Ok(hwnd) = FindWindowExW(None, after, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) {
        if style(hwnd).contains(WS_EX_TRANSPARENT | WS_EX_LAYERED) && is_shells(hwnd) {
            give_back(hwnd);
        }
        after = Some(hwnd);
    }
}

/// Windows says a window was uncloaked, or cloaked. It has 0.1 s until there's something on it.
unsafe extern "system" fn on_cloak(_: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == 0 && is_banner(hwnd) {
        if WANT.load(SeqCst) {
            hide(hwnd);
        }
        let _ = PostThreadMessageW(THREAD.load(SeqCst), WM_SEEN, WPARAM((event == EVENT_OBJECT_UNCLOAKED) as usize), LPARAM(hwnd.0 as isize));
    }
}

// ---- The thread

/// One as it's on Windows' window.
struct Seen {
    app: String,
    title: String,
    text: String,
    body: IUIAutomationElement,
    dismiss: Option<IUIAutomationElement>,
    buttons: Vec<(String, IUIAutomationElement)>,
    /// The one beside the box to answer in.
    beside: Option<(String, IUIAutomationElement)>,
    edit: Option<(String, IUIAutomationElement)>,
    /// How far something is, and the words around that.
    progress: Option<(Option<f32>, String)>,
}

impl Seen {
    /// Its buttons by name, the one beside the box first.
    fn all(&self) -> Vec<Press> {
        self.beside.iter().chain(&self.buttons).map(|b| Press { label: b.0.clone(), ..Default::default() }).collect()
    }

    /// Windows' button for ours number `i`, when number `sends` is the one beside the box.
    fn button(&self, i: usize, sends: Option<usize>) -> Option<&IUIAutomationElement> {
        match (&self.beside, sends) {
            (Some(b), Some(s)) if s == i => Some(&b.1),
            (Some(_), Some(s)) if s < i => self.buttons.get(i - 1).map(|b| &b.1),
            _ => self.buttons.get(i).map(|b| &b.1),
        }
    }
}

struct Reader {
    uia: IUIAutomation,
    all: IUIAutomationCondition,
    want: IUIAutomationCacheRequest,
    pics: Option<Pics>,
    /// While one is up.
    helper: Helper,
    /// By app: what it's called, and its icon.
    apps: HashMap<String, (String, Option<Arc<Pic>>)>,
    faces: HashMap<String, Option<Arc<Pic>>>,
    /// Those up, with what they're made of: a click goes there.
    up: Vec<(Toast, Seen)>,
    /// The last one in Windows' records: those waiting to pop up are in its list already.
    newest: u32,
    /// The window couldn't be read this time; so often in a row.
    blind: bool,
    missed: u32,
    /// Since when one has been up that isn't in Windows' records (yet).
    unknown: HashMap<(String, String), Instant>,
}

unsafe fn run(said: Receiver<Say>, ours: &Mutex<Vec<Toast>>, tell: HWND) -> Result<()> {
    let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let want = uia.CreateCacheRequest()?;
    for property in [UIA_ClassNamePropertyId, UIA_AutomationIdPropertyId, UIA_NamePropertyId, UIA_ControlTypePropertyId] {
        want.AddProperty(property)?;
    }
    let mut reader = Reader { all: uia.CreateTrueCondition()?, want, uia, pics: Pics::new().ok(), helper: Helper::default(), apps: HashMap::new(), faces: HashMap::new(), up: Vec::new(), newest: newest_record(), blind: false, missed: 0, unknown: HashMap::new() };
    let hook = SetWinEventHook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, None, Some(on_cloak), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
    let mut window: Option<HWND> = None;
    let mut timer = 0;
    let mut msg = MSG::default();
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        let mut look = false;
        let newest = reader.newest;
        match msg.message {
            WM_SAID => {
                while let Ok(what) = said.try_recv() {
                    match what {
                        Say::Hide(true) => {
                            // One may be up just now: then it isn't a line.
                            if let Some(hwnd) = find().or_else(|| reader.find_open()) {
                                hide(hwnd);
                                let mut cloaked = 0u32;
                                let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
                                if cloaked == 0 {
                                    let _ = PostThreadMessageW(GetCurrentThreadId(), WM_SEEN, WPARAM(1), LPARAM(hwnd.0 as isize));
                                }
                            }
                        }
                        Say::Hide(false) => restore(),
                        Say::Press(id, button, typed, app) => {
                            if !reader.press(id, button, &typed) {
                                match records(Some(id)).and_then(|mut r| r.pop()) {
                                    Some(r) => r.press(button, &typed),
                                    // The app took it back meanwhile: it can still be opened.
                                    None if button.is_none() && !app.is_empty() => open_app(&app, ""),
                                    None => {}
                                }
                            }
                        }
                        Say::Keep => {
                            if let Some(hwnd) = window.filter(|_| WANT.load(SeqCst)) {
                                touch(hwnd, tell);
                            }
                        }
                        Say::Open(r) => {
                            if !reader.press(r.id, None, "") {
                                r.press(None, "");
                            }
                        }
                        Say::Dismiss(id) => {
                            if let Some(dismiss) = reader.up.iter().find(|u| u.0.id == id).and_then(|u| u.1.dismiss.as_ref()) {
                                let _ = invoke(dismiss);
                            }
                        }
                        Say::Stop => {
                            let _ = UnhookWinEvent(hook);
                            return Ok(());
                        }
                    }
                }
                look = window.is_some();
            }
            WM_SEEN => {
                window = (msg.wParam.0 == 1).then_some(HWND(msg.lParam.0 as *mut _));
                look = true;
                if timer != 0 {
                    let _ = KillTimer(None, timer);
                }
                timer = if window.is_some() { SetTimer(None, 0, LOOK_MS, None) } else { 0 };
                if window.is_some() {
                    reader.helper.warm(); // it may be from an app we don't know yet
                }
            }
            WM_TIMER => look = true,
            _ => {
                DispatchMessageW(&msg);
            }
        }
        if !look {
            continue;
        }
        let now = match window {
            Some(hwnd) => match reader.look(hwnd) {
                Ok(up) => {
                    reader.missed = 0;
                    up
                }
                Err(_) => {
                    reader.missed += 1;
                    let was = ours.lock().map(|o| o.clone()).unwrap_or_default();
                    // Once or twice means nothing: it's as it was.
                    if reader.missed < 3 && !was.is_empty() { was } else { reader.unread() }
                }
            },
            None => {
                if std::mem::take(&mut reader.blind) {
                    reader.newest = newest_record().max(reader.newest);
                }
                reader.missed = 0;
                reader.up.clear();
                reader.unknown.clear();
                reader.helper = Helper::default();
                Vec::new()
            }
        };
        let changed = ours.lock().is_ok_and(|mut o| {
            let changed = *o != now;
            if changed {
                *o = now;
            }
            changed
        });
        if changed || reader.newest != newest {
            let _ = PostMessageW(Some(tell), WM_TOAST, WPARAM(0), LPARAM(0));
        }
    }
    Ok(())
}

unsafe fn invoke(e: &IUIAutomationElement) -> Result<()> {
    e.GetCurrentPattern(UIA_InvokePatternId)?.cast::<IUIAutomationInvokePattern>()?.Invoke()
}

impl Reader {
    /// What's on the window.
    unsafe fn seen(&self, hwnd: HWND) -> Result<Vec<Seen>> {
        let found = self.uia.ElementFromHandle(hwnd)?.FindAllBuildCache(TreeScope_Descendants, &self.all, &self.want)?;
        let mut out: Vec<Seen> = Vec::new();
        let mut loose = String::new();
        for i in 0..found.Length()? {
            let e = found.GetElement(i)?;
            let (class, id, name) = (e.CachedClassName()?.to_string(), e.CachedAutomationId()?.to_string(), one_line(&e.CachedName()?.to_string()));
            if class.contains("ToastView") {
                out.push(Seen { app: String::new(), title: String::new(), text: String::new(), body: e, dismiss: None, buttons: Vec::new(), beside: None, edit: None, progress: None });
                loose.clear();
                continue;
            }
            let Some(one) = out.last_mut() else { continue };
            match id.as_str() {
                "SenderName" => one.app = name,
                "Title" => one.title = name,
                "DismissButton" => one.dismiss = Some(e),
                "VerbButton" => one.buttons.push((name, e)),
                "BuddyButton" => one.beside = Some((name, e)),
                _ if id.starts_with("MessageText") => one.text = if one.text.is_empty() { name } else { format!("{} {name}", one.text) },
                "progressBar" => {
                    // Windows' records keep only what it was at first.
                    let bar = e.GetCurrentPattern(UIA_RangeValuePatternId).and_then(|p| p.cast::<IUIAutomationRangeValuePattern>());
                    let part = bar.and_then(|b| Ok((b.CurrentValue()? / b.CurrentMaximum()?.max(0.001)) as f32)).ok();
                    one.progress = Some((part.map(|p| p.clamp(0.0, 1.0)), std::mem::take(&mut loose)));
                }
                _ if e.CachedControlType()? == UIA_EditControlTypeId => one.edit = Some((name, e)),
                "" if e.CachedControlType()? == UIA_TextControlTypeId && !name.is_empty() => {
                    let to = one.progress.as_mut().map_or(&mut loose, |p| &mut p.1);
                    if !to.is_empty() {
                        to.push_str(" · ");
                    }
                    to.push_str(&name);
                }
                _ => {}
            }
        }
        Ok(out)
    }

    /// The window with one on it, if it wasn't known before that came up.
    unsafe fn find_open(&self) -> Option<HWND> {
        let mut after = None;
        while let Ok(hwnd) = FindWindowExW(None, after, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) {
            if is_shells(hwnd) && self.seen(hwnd).is_ok_and(|s| !s.is_empty()) {
                return Some(hwnd);
            }
            after = Some(hwnd);
        }
        None
    }

    /// Windows' window can't be read: what has come, by its records. Theirs stays out of sight,
    /// unless those can't be read either: better seen there than not at all.
    unsafe fn unread(&mut self) -> Vec<Toast> {
        self.blind = true;
        self.up.clear();
        let Some(all) = records(None) else {
            restore();
            return Vec::new();
        };
        if self.newest == 0 {
            self.newest = all.first().map_or(0, |r| r.id); // the first look there failed: these are old
        }
        let new: Vec<Record> = all.into_iter().filter(|r| r.id > self.newest).collect();
        new.iter().map(|r| self.toast(r, None)).collect()
    }

    unsafe fn look(&mut self, hwnd: HWND) -> Result<Vec<Toast>> {
        let seen = self.seen(hwnd)?;
        let records = if seen.is_empty() { Vec::new() } else { records(None).unwrap_or_default() };
        self.newest = records.first().map_or(self.newest, |r| r.id);
        let mut taken: Vec<u32> = Vec::new();
        let mut up = Vec::new();
        for one in seen {
            if one.title.is_empty() && one.text.is_empty() {
                continue; // it's still being put together
            }
            // The newest first; the same words are nearer than some of them, and the same app than another.
            let mut nearest: Option<(&Record, (bool, bool))> = None;
            for r in records.iter().filter(|r| !taken.contains(&r.id)) {
                let Some(whole) = same(&r.said, &one.title, &one.text) else { continue };
                let near = (!one.app.is_empty() && self.app(&r.app_id).0 == one.app, whole);
                if nearest.is_none_or(|n| near > n.1) {
                    nearest = Some((r, near));
                }
            }
            let record = nearest.map(|n| n.0);
            // Clicked, it's gone from the records before it has faded from the window.
            let before = self.up.iter().find(|(_, was)| (&was.app, &was.title, &was.text) == (&one.app, &one.title, &one.text)).map(|u| u.0.clone());
            let toast = match (record, before) {
                (Some(r), _) => {
                    taken.push(r.id);
                    self.toast(r, Some(&one))
                }
                (None, Some(toast)) => Toast { progress: one.progress.clone(), ..toast },
                (None, None) => {
                    let since = *self.unknown.entry((one.app.clone(), one.title.clone())).or_insert_with(Instant::now);
                    if since.elapsed() < RECORDED {
                        continue;
                    }
                    let id = crate::look::fx_id((&one.app, &one.title)) as u32 | 1 << 31;
                    Toast { id, app: one.app.clone(), title: one.title.clone(), text: one.text.clone(), buttons: one.all(), reply: one.edit.as_ref().map(|e| e.0.clone()), sends: one.edit.as_ref().and(Some(0)), progress: one.progress.clone(), ..Default::default() }
                }
            };
            up.push((toast, one));
        }
        self.up = up;
        if !self.up.is_empty() {
            self.helper = Helper::default();
        }
        Ok(self.up.iter().map(|u| u.0.clone()).collect())
    }

    /// `seen`: as it is on Windows' window, if that could be read.
    unsafe fn toast(&mut self, r: &Record, seen: Option<&Seen>) -> Toast {
        let (name, pic) = self.app(&r.app_id);
        let mut face = |src: Option<&String>| {
            let src = src?;
            let pics = self.pics.as_ref()?;
            self.faces.entry(src.clone()).or_insert_with(|| pics.file(&local(src, &r.app_id)?, FACE_PX).map(Arc::new)).clone()
        };
        let (who, image) = (face(r.said.face.as_ref().map(|f| &f.0)), face(r.said.image.as_ref()));
        let said = &r.said;
        let as_said = seen.is_none_or(|s| said.buttons.len() == s.buttons.len() + s.beside.is_some() as usize);
        let edit = seen.map_or(said.reply.as_ref().map(|r| r.1.clone()), |s| s.edit.as_ref().map(|e| said.reply.as_ref().map_or(e.0.clone(), |r| r.1.clone())));
        Toast {
            id: r.id,
            app: seen.map(|s| s.app.clone()).filter(|a| !a.is_empty()).unwrap_or(name),
            app_id: r.app_id.clone(),
            title: said.title.clone(),
            text: said.text.clone(),
            pic,
            face: who,
            round: said.face.as_ref().is_some_and(|f| f.1),
            image,
            // Those on the window are the ones that can be pressed.
            buttons: seen.filter(|_| !as_said).map_or(said.buttons.clone(), |s| s.all()),
            sends: edit.as_ref().and(said.sends.filter(|_| as_said).or(Some(0))),
            reply: edit,
            progress: seen.and_then(|s| s.progress.clone()),
            stays: said.stays,
            sign: None,
        }
    }

    unsafe fn app(&mut self, id: &str) -> (String, Option<Arc<Pic>>) {
        if let Some(known) = self.apps.get(id) {
            return known.clone();
        }
        let app = self.helper.app(id);
        let name = app.name.or_else(|| registered(id, w!("DisplayName"))).unwrap_or_default();
        let own = || self.pics.as_ref()?.file(&local(&registered(id, w!("IconUri"))?, id)?, FACE_PX).map(Arc::new);
        let known = (name, if app.starts.is_empty() { own() } else { app.pic });
        if !self.helper.silent() {
            self.apps.insert(id.to_string(), known.clone());
        }
        known
    }

    /// Press Windows' own button, if it's still there.
    unsafe fn press(&self, id: u32, button: Option<usize>, typed: &str) -> bool {
        self.up.iter().find(|u| u.0.id == id).is_some_and(|(toast, seen)| {
            if let (Some((_, edit)), false) = (&seen.edit, typed.is_empty()) {
                let set = edit.GetCurrentPattern(UIA_ValuePatternId).and_then(|p| p.cast::<IUIAutomationValuePattern>()).and_then(|v| v.SetValue(&BSTR::from(typed)));
                if set.is_err() {
                    return false; // never send it without the words
                }
            }
            match button {
                Some(i) => seen.button(i, toast.sends).is_some_and(|b| invoke(b).is_ok()),
                None => invoke(&seen.body).is_ok(),
            }
        })
    }
}

impl Record {
    /// Tell the app what was pressed, now that Windows' button is gone.
    unsafe fn press(&self, button: Option<usize>, typed: &str) {
        let (args, how) = match button.and_then(|i| self.said.buttons.get(i)) {
            Some(b) => (&b.args, b.how),
            None => (&self.said.launch, self.said.how),
        };
        let typed = self.said.reply.as_ref().filter(|_| !typed.is_empty()).map(|r| (r.0.as_str(), typed));
        if activate(&self.app_id, args, how, typed, &self.said.title).is_err() {
            open_app(&self.app_id, &self.said.title); // at least the app
        }
    }
}

fn bare(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Is that record of what's on the window? Then: is all of it the same, or only what there was room for?
fn same(said: &Said, title: &str, text: &str) -> Option<bool> {
    let (a, b) = (bare(&said.title), bare(title));
    let (all, part) = (bare(&said.text), bare(text));
    // Without a title Windows shows the first line of text in its place, or none.
    ((a == b || a.is_empty() || b.is_empty()) && (a == b || all.contains(&part))).then_some(a == b && all == part)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ---- Telling the app

/// Of an app's windows, the one that has it in its title who the notification is from; else the front one.
fn its_window<'a>(open: &'a [crate::dock::Open], id: &str, from: &str) -> Option<&'a crate::dock::Open> {
    let mine = || open.iter().filter(|w| w.app.eq_ignore_ascii_case(id));
    let from = bare(from).to_lowercase();
    mine().find(|w| from.chars().count() > 2 && bare(&w.title).to_lowercase().contains(&from)).or_else(|| mine().next())
}

/// An app that can't be told what was clicked: its window comes to the front, or it starts.
unsafe fn open_app(id: &str, from: &str) {
    match its_window(&crate::dock::open_windows(), id, from) {
        Some(w) => crate::dock_view::switch_to(HWND(w.hwnd as *mut _)),
        None => crate::apps::start(id),
    }
}

/// Who a package's manifest says is to be told of clicks on that `app`'s notifications.
fn in_manifest(text: &str, app: &str) -> Option<GUID> {
    let about = text.split("<Application ").skip(1).find(|a| a.split('>').next().is_some_and(|tag| tag.contains(&format!("Id=\"{app}\""))))?;
    let class = about.split_once("ToastActivatorCLSID=\"")?.1.split_once('"')?.0;
    crate::missing::guid(&format!("{{{}}}", class.trim_matches(['{', '}'])))
}

/// What a click on a notification means to its app: Windows would start or call it like this.
unsafe fn activate(app: &str, args: &str, how: How, typed: Option<(&str, &str)>, from: &str) -> Result<()> {
    match how {
        How::Windows => return Ok(()),
        How::Link => {
            if is_link(args) {
                crate::apps::show(args);
            }
            return Ok(());
        }
        How::App => {}
    }
    let id = HSTRING::from(app);
    let item = SHCreateItemFromParsingName::<_, _, IShellItem2>(&HSTRING::from(format!("shell:AppsFolder\\{app}")), None).ok();
    // System.AppUserModel.ToastActivatorCLSID, or where apps without a shortcut say it.
    let key = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 26 };
    let class = item.as_ref().and_then(|i| i.GetCLSID(&key).ok()).or_else(|| crate::missing::guid(&registered(app, w!("CustomActivator"))?));
    let class = class.or_else(|| {
        // System.AppUserModel.PackageInstallPath.
        let folder = item?.GetString(&PROPERTYKEY { pid: 15, ..key }).ok()?;
        let text = std::fs::read_to_string(format!("{}\\AppxManifest.xml", folder.to_string().ok()?));
        CoTaskMemFree(Some(folder.0.cast()));
        in_manifest(&text.ok()?, app.split_once('!')?.1)
    });
    if let Some(class) = class.filter(|c| *c != GUID::zeroed()) {
        return call(&class, &id, args, typed);
    }
    if app.contains('!') {
        let starter: IApplicationActivationManager = CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)?;
        let _ = CoAllowSetForegroundWindow(&starter, None);
        return starter.ActivateApplication(&id, &HSTRING::from(args), AO_NONE).map(|_| ());
    }
    open_app(app, from);
    Ok(())
}

unsafe fn call(class: &GUID, app: &HSTRING, args: &str, typed: Option<(&str, &str)>) -> Result<()> {
    let app_side: INotificationActivationCallback = CoCreateInstance(class, None, CLSCTX_LOCAL_SERVER)?;
    let _ = CoAllowSetForegroundWindow(&app_side, None);
    let (key, value) = typed.map(|(k, v)| (HSTRING::from(k), HSTRING::from(v))).unwrap_or_default();
    let data = [NOTIFICATION_USER_INPUT_DATA { Key: PCWSTR(key.as_ptr()), Value: PCWSTR(value.as_ptr()) }];
    app_side.Activate(app, &HSTRING::from(args), &data[..typed.is_some() as usize])
}

/// Only an address with a scheme (https:, whatsapp:), never a file or a program.
fn is_link(text: &str) -> bool {
    let Some((scheme, rest)) = text.split_once(':') else { return false };
    scheme.len() > 1 && !rest.is_empty() && scheme.starts_with(|c: char| c.is_ascii_alphabetic()) && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) && !["file", "shell", "search-ms", "ms-cxh"].contains(&scheme.to_lowercase().as_str())
}

/// What an app without a shortcut has told Windows about itself.
unsafe fn registered(app: &str, what: PCWSTR) -> Option<String> {
    let mut text = [0u16; 520];
    let mut size = std::mem::size_of_val(&text) as u32;
    let key = HSTRING::from(format!("Software\\Classes\\AppUserModelId\\{app}"));
    RegGetValueW(HKEY_CURRENT_USER, &key, what, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
    let text = String::from_utf16_lossy(&text[..(size as usize / 2).min(text.len())]);
    Some(text.trim_end_matches('\0').to_string()).filter(|t| !t.is_empty())
}

/// The file a notification's picture is in, on this PC only: nothing is fetched, and a network
/// folder isn't asked for one either.
fn local(src: &str, app: &str) -> Option<String> {
    let lower = src.to_lowercase();
    let path = if let Some(rest) = lower.strip_prefix("ms-appdata:///") {
        let (folder, _) = rest.split_once('/')?;
        let folder = match folder {
            "local" => "LocalState",
            "roaming" => "RoamingState",
            "temp" => "TempState",
            _ => return None,
        };
        let file = src.get("ms-appdata:///".len()..)?.split_once('/')?.1;
        format!("{}\\Packages\\{}\\{folder}\\{}", std::env::var("LOCALAPPDATA").ok()?, app.split('!').next()?, plain(file))
    } else if lower.starts_with("file:///") {
        plain(&src["file:///".len()..])
    } else {
        src.to_string()
    };
    let path = path.replace('/', "\\");
    let mut start = path.chars();
    let on_a_drive = start.next().is_some_and(|c| c.is_ascii_alphabetic()) && start.next() == Some(':') && start.next() == Some('\\');
    (on_a_drive && !path.contains("\\..\\")).then_some(path)
}

/// "%20" and the like as what they stand for.
fn plain(text: &str) -> String {
    let b = text.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let code = (b[i] == b'%').then(|| text.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
        out.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

// ---- Windows' records

/// One in Windows' records.
struct Record {
    id: u32,
    app_id: String,
    said: Said,
}

/// Read what an app wrote. `data`: values it gives by name.
fn read(xml: &str, data: &HashMap<String, String>) -> Result<Said> {
    let doc = XmlDocument::new()?;
    doc.LoadXml(&HSTRING::from(xml))?;
    let filled = |text: String| {
        let name = text.strip_prefix('{').and_then(|t| t.strip_suffix('}'));
        name.and_then(|n| data.get(n).cloned()).unwrap_or(text)
    };
    let all = |tag: &str| -> Result<Vec<XmlElement>> { Ok(doc.GetElementsByTagName(&HSTRING::from(tag))?.into_iter().filter_map(|n| n.cast().ok()).collect()) };
    let get = |e: &XmlElement, name: &str| e.GetAttribute(&HSTRING::from(name)).map(|v| filled(v.to_string())).unwrap_or_default();
    let how = |e: &XmlElement| match get(e, "activationType").to_lowercase().as_str() {
        "protocol" => How::Link,
        "system" => How::Windows,
        _ => How::App,
    };
    let root = doc.DocumentElement()?;
    let mut said = Said { launch: get(&root, "launch"), how: how(&root), stays: matches!(get(&root, "scenario").to_lowercase().as_str(), "incomingcall" | "alarm" | "reminder"), ..Default::default() };
    let mut lines: Vec<String> = Vec::new();
    for text in all("text")? {
        let words = filled(text.InnerText()?.to_string()).trim().to_string();
        if !words.is_empty() && get(&text, "placement") != "attribution" {
            lines.push(words);
        }
    }
    if !lines.is_empty() {
        said.title = one_line(&lines.remove(0));
    }
    said.text = lines.join("\n");
    for image in all("image")? {
        let src = get(&image, "src");
        match get(&image, "placement").to_lowercase().as_str() {
            _ if src.is_empty() => {}
            "applogooverride" => said.face = Some((src, get(&image, "hint-crop").eq_ignore_ascii_case("circle"))),
            _ => said.image = said.image.or(Some(src)),
        }
    }
    let inputs = all("input")?;
    let box_ = inputs.iter().find(|i| get(i, "type") == "text");
    said.reply = box_.map(|i| (get(i, "id"), get(i, "placeHolderContent")));
    for action in all("action")?.iter().filter(|a| !get(a, "placement").eq_ignore_ascii_case("contextMenu")) {
        if said.reply.as_ref().is_some_and(|r| r.0 == get(action, "hint-inputId") && !r.0.is_empty()) {
            said.sends = Some(said.buttons.len());
        }
        let tone = match get(action, "hint-buttonStyle").as_str() {
            "Success" => Tone::Good,
            "Critical" => Tone::Bad,
            _ => Tone::Plain,
        };
        said.buttons.push(Press { label: one_line(&get(action, "content")), tone, args: get(action, "arguments"), how: how(action) });
    }
    Ok(said)
}

// Windows has SQLite, under a name of its own.
#[link(name = "winsqlite3", kind = "raw-dylib")]
unsafe extern "system" {
    fn sqlite3_open_v2(file: *const u8, db: *mut *mut c_void, flags: i32, vfs: *const u8) -> i32;
    fn sqlite3_busy_timeout(db: *mut c_void, ms: i32) -> i32;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const u8, len: i32, to: *mut *mut c_void, rest: *mut *const u8) -> i32;
    fn sqlite3_bind_int64(q: *mut c_void, i: i32, v: i64) -> i32;
    fn sqlite3_step(q: *mut c_void) -> i32;
    fn sqlite3_column_int64(q: *mut c_void, i: i32) -> i64;
    fn sqlite3_column_blob(q: *mut c_void, i: i32) -> *const u8;
    fn sqlite3_column_bytes(q: *mut c_void, i: i32) -> i32;
    fn sqlite3_finalize(q: *mut c_void) -> i32;
    fn sqlite3_close_v2(db: *mut c_void) -> i32;
}

const READ_ONLY: i32 = 1;
const ROW: i32 = 100;

struct Db(*mut c_void);

impl Drop for Db {
    fn drop(&mut self) {
        // SAFETY: ours, closed once.
        unsafe { sqlite3_close_v2(self.0) };
    }
}

impl Db {
    unsafe fn open(path: &str) -> Option<Db> {
        let mut db = std::ptr::null_mut();
        let done = sqlite3_open_v2(format!("{path}\0").as_ptr(), &mut db, READ_ONLY, std::ptr::null());
        let db = Db(db); // it has to be closed even if this failed
        (done == 0).then(|| {
            sqlite3_busy_timeout(db.0, 40);
            db
        })
    }

    /// Each row of a question with one number in it.
    unsafe fn ask<T>(&self, sql: &str, with: i64, row: impl Fn(*mut c_void) -> T) -> Option<Vec<T>> {
        let mut q = std::ptr::null_mut();
        if sqlite3_prepare_v2(self.0, format!("{sql}\0").as_ptr(), -1, &mut q, std::ptr::null_mut()) != 0 {
            return None;
        }
        sqlite3_bind_int64(q, 1, with);
        let mut out = Vec::new();
        while sqlite3_step(q) == ROW {
            out.push(row(q));
        }
        sqlite3_finalize(q);
        Some(out)
    }
}

unsafe fn column(q: *mut c_void, i: i32) -> String {
    let (at, n) = (sqlite3_column_blob(q, i), sqlite3_column_bytes(q, i).max(0) as usize);
    if at.is_null() { String::new() } else { String::from_utf8_lossy(std::slice::from_raw_parts(at, n)).into_owned() }
}

unsafe fn database() -> Option<Db> {
    Db::open(&format!("{}\\Microsoft\\Windows\\Notifications\\wpndatabase.db", std::env::var("LOCALAPPDATA").ok()?))
}

/// The numbers of those that are still in Windows' list, by its records.
pub(crate) fn listed() -> Option<Vec<i64>> {
    // 100 ns since 1601.
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| (d.as_secs() as i64 + 11_644_473_600) * 10_000_000);
    // SAFETY: only read.
    unsafe { database()?.ask("select Id from Notification where Type='toast' and (ExpiryTime=0 or ExpiryTime>?1) order by Id", now, |q| sqlite3_column_int64(q, 0)) }
}

/// The newest there, or that one. Only read; what Windows is writing meanwhile isn't in it yet.
unsafe fn records(one: Option<u32>) -> Option<Vec<Record>> {
    let db = database()?;
    let which = if one.is_some() { "n.Id=?1" } else { "1" };
    let limit = if one.is_some() { "1" } else { "?1" };
    let sql = format!("select n.Id, h.PrimaryId, n.Payload from Notification n join NotificationHandler h on h.RecordId=n.HandlerId where n.Type='toast' and {which} order by n.ArrivalTime desc limit {limit}");
    let rows = db.ask(&sql, one.map_or(NEWEST, i64::from), |q| (sqlite3_column_int64(q, 0), column(q, 1), column(q, 2)))?;
    let mut out = Vec::new();
    for (id, app_id, xml) in rows {
        let data = if xml.contains('{') { db.ask("select Key, Value from NotificationData where NotificationId=?1", id, |q| (column(q, 0), column(q, 1)))?.into_iter().collect() } else { HashMap::new() };
        if let Ok(said) = read(&xml, &data) {
            out.push(Record { id: id as u32, app_id, said });
        }
    }
    Some(out)
}

/// The number of the last one in Windows' records.
unsafe fn newest_record() -> u32 {
    let newest = || {
        let db = database()?;
        db.ask("select n.Id from Notification n join NotificationHandler h on h.RecordId=n.HandlerId where n.Type='toast' order by n.ArrivalTime desc limit ?1", 1, |q| sqlite3_column_int64(q, 0))?.pop()
    };
    newest().map_or(0, |id| id as u32)
}

/// The picture of who a notification is from, if its app gave one, and whether it's round. Needs
/// COM on its thread.
pub(crate) fn face_of(id: u32) -> Option<(Pic, bool)> {
    // SAFETY: plain COM calls, and files that are only read.
    unsafe {
        let r = records(Some(id))?.pop()?;
        let (src, round) = r.said.face?;
        Some((Pics::new().ok()?.file(&local(&src, &r.app_id)?, FACE_PX)?, round))
    }
}

#[cfg(test)]
#[path = "tests/banner.rs"]
mod tests;
