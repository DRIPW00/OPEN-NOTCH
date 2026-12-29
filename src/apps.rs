//! The installed apps, for Start (start.rs), and turning the PC off: Windows' own list (shell:AppsFolder, what Start
//! shows). Another copy of OpenNotch reads it (helper.rs), and stays only while Start does.

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, Weak};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use windows::core::{w, Interface, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Variant::{VARENUM, VT_UI1, VT_VECTOR};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, PostMessageW, ASFW_ANY, SHOW_WINDOW_CMD, SW_HIDE, SW_SHOWNORMAL};

use crate::audio::take_string;
use crate::gfx::Icon;
use crate::helper::Helper;
use crate::jump;
use crate::often;
use crate::sorting;
use crate::start::Show;
use crate::store;
use crate::when;
use crate::pics::{Pic, Pics};

/// Big enough for the dock's icons when they swell.
static PIC_PX: AtomicI32 = AtomicI32::new(48);

/// The largest any is drawn is about this much, on a screen of that scale.
pub(crate) fn set_scale(s: f32) {
    PIC_PX.store(((48.0 * s).round() as i32).clamp(48, 192), Ordering::Relaxed);
}

#[derive(Clone)]
pub(crate) struct InstalledApp {
    pub(crate) name: String,
    /// What Windows starts it by (its AppUserModelID).
    pub(crate) id: String,
    pub(crate) sort: Sort,
    pub(crate) pic: Option<Arc<Pic>>,
}

/// Where it goes in Start (sorting.rs).
#[derive(Clone, Default, PartialEq, Debug)]
pub(crate) struct Sort {
    /// The folder it's in, if any.
    pub(crate) folder: String,
    /// Which of `sorting::GROUPS`.
    pub(crate) group: usize,
    /// Not an app, but a manual, a website, an uninstaller.
    pub(crate) aside: bool,
    /// How much you use it, s, and whether it has just been installed (often.rs).
    pub(crate) used: u32,
    pub(crate) new: bool,
}

impl InstalledApp {
    /// A line of the copy's answer.
    pub(crate) fn line(&self) -> String {
        let s = &self.sort;
        format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\n", self.id, self.name, s.folder, s.group, s.aside as u8, s.used, s.new as u8)
    }

    fn from_line(line: &str) -> Option<InstalledApp> {
        let [id, name, folder, group, aside, used, new] = line.split('\t').collect::<Vec<_>>()[..] else { return None };
        let group = group.parse().ok().filter(|g| *g < sorting::GROUPS.len()).unwrap_or(sorting::OTHER);
        Some(InstalledApp { name: name.into(), id: id.into(), sort: Sort { folder: folder.into(), group, aside: aside == "1", used: used.parse().unwrap_or(0), new: new == "1" }, pic: None })
    }
}

pub(crate) type Apps = Arc<Mutex<Vec<InstalledApp>>>;

/// Tell about new pictures after this many.
const TELL_EVERY: usize = 12;

/// What Start wants from the copy that reads the list.
enum Ask {
    /// The list again.
    List,
    /// These pictures before the others.
    Sooner(Vec<String>),
    /// What can be done with an app: its ID and program. Not if nobody wants to know any more.
    Offers(String, Option<String>, Weak<()>, Sender<jump::Found>),
}

/// While Start is open, and a moment longer.
static ASK: Mutex<Option<Sender<Ask>>> = Mutex::new(None);

/// Read the list anew, names first and pictures after, beginning with those Start shows first.
/// `tell` gets `msg` whenever there's more to show. `open`: for Start, with all the pictures and
/// whatever else it asks until `leave`; otherwise only what it will show first.
pub(crate) fn load(apps: &Apps, show: Show, open: bool, tell: HWND, msg: u32) {
    let mut asked = None;
    if open {
        let Ok(mut ask) = ASK.lock() else { return };
        if ask.as_ref().is_some_and(|a| a.send(Ask::List).is_ok()) {
            return; // the last one is still there
        }
        let (to, from) = channel();
        (*ask, asked) = (Some(to), Some(from));
    }
    let (apps, tell) = (apps.clone(), tell.0 as isize);
    let _ = std::thread::Builder::new().name("apps".into()).spawn(move || {
        // SAFETY: COM for this thread, should it have to look itself; and a plain message.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        read(&apps, &show, asked, || {
            let _ = unsafe { PostMessageW(Some(HWND(tell as *mut _)), msg, WPARAM(0), LPARAM(0)) };
        });
        // SAFETY: what COM gave is gone.
        unsafe { CoUninitialize() };
    });
}

/// Start has been closed for a while: the copy may go.
pub(crate) fn leave() {
    if let Ok(mut ask) = ASK.lock() {
        *ask = None;
    }
}

/// These apps are on the screen without their pictures.
pub(crate) fn sooner(ids: Vec<String>) {
    if let Some(ask) = ASK.lock().ok().as_ref().and_then(|a| a.as_ref()).filter(|_| !ids.is_empty()) {
        let _ = ask.send(Ask::Sooner(ids));
    }
}

/// What can be done with an app, from the copy. None: there's none, or it can't say.
pub(crate) fn offers(id: &str, target: Option<String>, wanted: Weak<()>) -> Option<jump::Found> {
    let (to, from) = channel();
    ASK.lock().ok()?.as_ref()?.send(Ask::Offers(id.to_string(), target, wanted, to)).ok()?;
    from.recv().ok()
}

fn read(apps: &Apps, show: &Show, asked: Option<Receiver<Ask>>, done: impl Fn()) {
    let mut helper = Helper::default();
    // Pictures still to get: their places in the copy's list, and whose.
    let mut todo: VecDeque<(usize, String)> = VecDeque::new();
    // How many of the first ones somebody is waiting for.
    let mut hurry = 0usize;
    let mut next = Some(Ask::List);
    loop {
        match next.take() {
            Some(Ask::List) => {
                todo = names(apps, show, asked.is_some(), &mut helper);
                done();
            }
            Some(Ask::Sooner(ids)) => {
                let (first, rest): (VecDeque<_>, VecDeque<_>) = todo.into_iter().partition(|t| ids.contains(&t.1));
                hurry = first.len();
                todo = first.into_iter().chain(rest).collect();
            }
            Some(Ask::Offers(id, target, wanted, to)) => {
                let [found] = if wanted.strong_count() > 0 { helper.ask('J', &format!("{id}\t{}", target.unwrap_or_default())) } else { [jump::nothing()] };
                // Without an answer they look themselves.
                if let Some(found) = jump::unpacked(&found) {
                    let _ = to.send(found);
                }
            }
            None => {
                if let Some((i, id)) = todo.pop_front() {
                    let pic = helper.picture(&format!("shell:AppsFolder\\{id}"));
                    // The list may have been read again meanwhile.
                    if let Some(app) = apps.lock().ok().as_mut().and_then(|a| a.get_mut(i)).filter(|a| a.id == id) {
                        app.pic = pic;
                    }
                    let waited = hurry > 0;
                    hurry = hurry.saturating_sub(1);
                    if hurry == 0 && (waited || todo.len().is_multiple_of(TELL_EVERY)) {
                        done();
                    }
                }
            }
        }
        next = match &asked {
            None if todo.is_empty() => return,
            None => None,
            Some(a) if todo.is_empty() => match a.recv() {
                Ok(ask) => Some(ask),
                Err(_) => return,
            },
            Some(a) => match a.try_recv() {
                Ok(ask) => Some(ask),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return,
            },
        };
    }
}

/// The names, and which pictures are missing.
fn names(apps: &Apps, show: &Show, all: bool, helper: &mut Helper) -> VecDeque<(usize, String)> {
    // With how much each is used only if you want to see that.
    let what = if show.often { "uses" } else { "" };
    let [mut list] = helper.ask('L', what);
    if list.is_empty() {
        [list] = helper.ask('L', what); // from another copy
    }
    let mut found: Vec<InstalledApp> = String::from_utf8_lossy(&list).lines().filter_map(InstalledApp::from_line).collect();
    if !show.often {
        store::write(store::APPS, b""); // nor is what was remembered kept
    } else if !found.is_empty() {
        let mut known = often::Known::parse(&store::read_text(store::APPS));
        if known.weigh(&mut found, when::unix_now()) {
            store::write(store::APPS, known.text().as_bytes());
        }
    }
    let Ok(mut apps) = apps.lock() else { return VecDeque::new() };
    // No answer: what we know stays.
    if found.is_empty() {
        return VecDeque::new();
    }
    let old = std::mem::take(&mut *apps);
    *apps = found.into_iter().map(|a| InstalledApp { pic: old.iter().find(|o| o.id == a.id).and_then(|o| o.pic.clone()), ..a }).collect();
    let mut order = crate::start::first_view(&apps, show);
    if all {
        order.extend(0..apps.len());
    }
    let mut had = vec![false; apps.len()];
    order.into_iter().filter(|i| !std::mem::replace(&mut had[*i], true) && apps[*i].pic.is_none()).map(|i| (i, apps[i].id.clone())).collect()
}

/// Windows' list, with what a picture of each is made from. Only for the copy that looks it up (helper.rs).
pub(crate) unsafe fn list() -> windows::core::Result<Vec<(InstalledApp, IShellItem)>> {
    let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
    let all: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
    let mut out = Vec::new();
    loop {
        let mut next = [None];
        let mut n = 0;
        if all.Next(&mut next, Some(&mut n)).is_err() || n == 0 {
            return Ok(out);
        }
        let Some(item) = next[0].take() else { continue };
        let said = |what| take_string(item.GetDisplayName(what).ok()?);
        if let (Some(name), Some(id)) = (said(SIGDN_NORMALDISPLAY), said(SIGDN_PARENTRELATIVEPARSING)) {
            out.push((InstalledApp { name, id, sort: Sort::default(), pic: None }, item));
        }
    }
}

const LINK_ARGUMENTS: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x436F2667_14E2_4FEB_B30A_146C53B5B674), pid: 100 };

/// The same by name, each with where it goes in Start; `often`: and how much it's used. Only for the copy.
pub(crate) unsafe fn sorted(often: bool) -> windows::core::Result<Vec<InstalledApp>> {
    let mut found = list()?;
    found.sort_by_cached_key(|(app, _)| app.name.to_lowercase());
    // An app's own ID, or what comes before the "!" in a Store app's.
    let key = |id: &str| id.split('!').next().unwrap_or(id).to_lowercase();
    let theirs = sorting::theirs(&found.iter().map(|(a, _)| key(&a.id)).collect());
    let uses = often.then(often::uses);
    // First what each is, then how much it's used: for that it matters which others are apps.
    let mut all: Vec<(InstalledApp, String)> = found.into_iter().map(|(app, item)| {
        let target = target_of(&item).unwrap_or_default();
        let folder = shortcut_of(&item).map(|s| sorting::folder(&s)).unwrap_or_default();
        let group = sorting::group(&app.name, &target, &folder, theirs.get(&key(&app.id)).copied(), || crate::games::known(&target));
        let with = || item.cast::<IShellItem2>().ok().and_then(|i| take_string(i.GetString(&LINK_ARGUMENTS).ok()?)).unwrap_or_default();
        let aside = sorting::aside(&app.name, &app.id, &target, with, &folder);
        (InstalledApp { sort: Sort { aside, group, folder, ..Default::default() }, ..app }, target)
    }).collect();
    if let Some(uses) = uses {
        let apps: Vec<String> = all.iter().filter(|a| !a.0.sort.aside).map(|a| a.1.to_lowercase()).collect();
        for (app, target) in &mut all {
            let near = often::folder_of(target).map_or(0, |f| apps.iter().filter(|t| t.starts_with(&f)).count());
            let (used, was) = uses.of(&app.id, target, near == 1 && !app.sort.aside);
            (app.sort.used, app.sort.new) = (used, !was);
        }
    }
    Ok(all.into_iter().map(|a| a.0).collect())
}

/// The shortcut Windows has chosen for an app.
unsafe fn shortcut_of(app: &IShellItem) -> Option<String> {
    const BEST_SHORTCUT: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 10 };
    let kept = app.cast::<IShellItem2>().ok()?.GetProperty(&BEST_SHORTCUT).ok()?;
    let is = &kept.Anonymous.Anonymous;
    const BYTES: VARENUM = VARENUM(VT_VECTOR.0 | VT_UI1.0);
    // SAFETY: bytes are what it says it has: an item's place in the shell, which is a list of its own.
    if is.vt != BYTES || is.Anonymous.caub.cElems < 2 {
        return None;
    }
    let mut path = [0u16; 260];
    SHGetPathFromIDListW(is.Anonymous.caub.pElems.cast(), &mut path).ok().ok()?;
    Some(String::from_utf16_lossy(path.split(|c| *c == 0).next()?))
}

/// A path that may start with a known folder's ID, "{6D809377-…}\\App\\app.exe", in full.
pub(crate) unsafe fn real_path(id: &str) -> Option<String> {
    let Some(end) = id.find('}').filter(|_| id.starts_with('{')) else { return id.contains(":\\").then(|| id.to_string()) };
    let folder = crate::missing::guid(&id[..=end])?;
    Some(take_string(SHGetKnownFolderPath(&folder, KF_FLAG_DEFAULT, None).ok()?)? + &id[end + 1..])
}

/// The program behind an app's shortcut.
pub(crate) unsafe fn target_of(app: &IShellItem) -> Option<String> {
    const LINK_TARGET: PROPERTYKEY = PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xB9B4B3FC_2B51_4A42_B5D8_324146AFCF25), pid: 2 };
    take_string(app.cast::<IShellItem2>().ok()?.GetString(&LINK_TARGET).ok()?)
}

/// How large to ask for icons, px.
pub(crate) fn pic_px() -> i32 {
    PIC_PX.load(Ordering::Relaxed)
}

pub(crate) unsafe fn picture(pics: &Pics, item: &IShellItem) -> Option<Pic> {
    let px = pic_px();
    let bitmap = item.cast::<IShellItemImageFactory>().ok()?.GetImage(SIZE { cx: px, cy: px }, SIIGBF_ICONONLY).ok()?;
    let pic = pics.bitmap(bitmap);
    let _ = DeleteObject(bitmap.into());
    pic
}

/// An installed app's name, by its ID.
pub(crate) unsafe fn name_of(id: &str) -> Option<String> {
    let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(format!("shell:AppsFolder\\{id}")), None).ok()?;
    crate::audio::take_string(item.GetDisplayName(windows::Win32::UI::Shell::SIGDN_NORMALDISPLAY).ok()?)
}

/// The icon of the program at `path`.
pub(crate) unsafe fn picture_of(pics: &Pics, path: &str) -> Option<Pic> {
    picture(pics, &SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(path), None).ok()?)
}

/// Start a program without making the notch wait for it.
pub(crate) fn run(what: &str, with: &str, folder: &str, how: SHOW_WINDOW_CMD) {
    // What starts may come to the front: the click was meant for it.
    // SAFETY: a plain call; it's refused if the last click wasn't on us.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    let [what, with, folder] = [what, with, folder].map(HSTRING::from);
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteW(None, w!("open"), &what, &with, &folder, how);
        CoUninitialize();
    });
}

/// Open a file, a folder or one of Windows' settings pages ("ms-settings:display").
pub(crate) fn show(what: &str) {
    run(what, "", "", SW_SHOWNORMAL);
}

/// Start an installed app.
pub(crate) fn start(id: &str) {
    show(&format!("shell:AppsFolder\\{id}"));
}

/// One of Windows' own programs, by its full path: by its name alone, a program of that name in
/// the folder we were started from would run instead.
pub(crate) fn system_tool(name: &str) -> String {
    let mut folder = [0u16; 260];
    // SAFETY: fills the buffer, whose length it's given.
    let n = unsafe { windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut folder)) } as usize;
    format!("{}\\{name}", String::from_utf16_lossy(&folder[..n.min(folder.len())]))
}

/// The bar's power menu, and Start's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Power {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

pub(crate) const POWER: [(Power, Icon, &str); 5] = [
    (Power::Lock, Icon::Lock, "Lock"),
    (Power::Sleep, Icon::Moon, "Sleep"),
    (Power::SignOut, Icon::SignOut, "Sign out"),
    (Power::Restart, Icon::Refresh, "Restart"),
    (Power::ShutDown, Icon::Power, "Shut down"),
];

impl Power {
    /// It closes your apps, so it's asked twice.
    pub(crate) fn asks(self) -> bool {
        matches!(self, Power::SignOut | Power::Restart | Power::ShutDown)
    }

    /// Do it. Apps with unsaved work can still stop the last three, as from Windows' Start.
    pub(crate) fn go(self) {
        let shutdown = |how| run(&system_tool("shutdown.exe"), how, "", SW_HIDE);
        match self {
            // SAFETY: plain calls without arguments that could be wrong.
            Power::Lock => {
                if crate::screensaver::enabled_in_prefs() {
                    crate::screensaver::trigger_now(true);
                } else {
                    drop(unsafe { windows::Win32::System::Shutdown::LockWorkStation() });
                }
            }
            Power::Sleep => drop(std::thread::spawn(|| unsafe { windows::Win32::System::Power::SetSuspendState(false, false, false) })),
            Power::SignOut => shutdown("/l"),
            Power::Restart => shutdown("/r /t 0"),
            Power::ShutDown => shutdown("/s /t 0"),
        }
    }
}

/// What was clicked once and has to be clicked again to happen, and when that was.
pub(crate) struct Asked<T = Power>(Option<(T, Instant)>);

impl<T> Default for Asked<T> {
    fn default() -> Self {
        Asked(None)
    }
}

impl<T: PartialEq> Asked<T> {
    pub(crate) fn is(&self, what: &T) -> bool {
        self.0.as_ref().is_some_and(|a| a.0 == *what)
    }

    /// `what` is clicked at `now`: may it go ahead? Not on the second half of a double click
    /// (`double`: how long one takes at most).
    pub(crate) fn go_ahead(&mut self, what: T, now: Instant, double: Duration) -> bool {
        match &self.0 {
            Some((asked, at)) if *asked == what => now.saturating_duration_since(*at) >= double,
            _ => {
                self.0 = Some((what, now));
                false
            }
        }
    }
}

/// How long a double click takes at most, as set in Windows.
pub(crate) fn double_click() -> Duration {
    // SAFETY: a plain call.
    Duration::from_millis(unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() } as u64)
}

/// The apps matching what's typed, best first: names that start with it, then a word in the
/// name, initials ("vsc"), and anywhere. Nothing typed: all, without the uninstallers.
pub(crate) fn find(names: &[&str], typed: &str) -> Vec<usize> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return (0..names.len()).filter(|i| !names[*i].to_lowercase().starts_with("uninstall")).collect();
    }
    let rank = |name: &str| {
        let name = name.to_lowercase();
        let words = || name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
        if name.starts_with(&typed) {
            Some(0)
        } else if name.match_indices(&typed).any(|(i, _)| !name[..i].ends_with(char::is_alphanumeric)) {
            Some(1)
        } else if words().filter_map(|w| w.chars().next()).collect::<String>().starts_with(&typed) {
            Some(2)
        } else {
            name.contains(&typed).then_some(3)
        }
    };
    let mut found: Vec<(u8, usize)> = names.iter().enumerate().filter_map(|(i, n)| Some((rank(n)?, i))).collect();
    found.sort();
    found.into_iter().map(|(_, i)| i).collect()
}

#[cfg(test)]
#[path = "tests/apps.rs"]
mod tests;
