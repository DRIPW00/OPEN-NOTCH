//! What an app offers in the dock's right-click menu: its own tasks ("New window") and the files
//! opened with it lately. Recent files come from Windows' document lists; what the app put
//! together itself from the file Windows keeps of it, whose layout isn't documented, so anything
//! unexpected in it only means a shorter menu. Read on a thread that stays until the menu closes; for
//! Start by the copy that knows the apps (apps.rs), as Windows loads a lot for it.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

use windows::core::{IUnknown, Interface, Result, GUID, HSTRING, PCSTR, PCWSTR, PSTR, PWSTR};
use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, PROPERTYKEY, WPARAM};
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::OleLoadFromStream;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, CreatePopupMenu, DestroyIcon, DestroyMenu, GetMenuItemCount, GetMenuItemID, PostMessageW, ASFW_ANY, HMENU, SW_SHOWNORMAL};

use crate::helper;
use crate::pics::{Pic, Pics};

/// Recent files, and tasks, at most.
const FILES: usize = 7;
const TASKS: usize = 7;
/// The menu waits this long for them.
const WAIT: Duration = Duration::from_millis(250);

const LINK_NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9), pid: 2 };
const SEPARATOR: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 6 };

/// What Windows' own menu of an app does, by the names it goes by there.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Verb {
    Admin,
    Folder,
    Uninstall,
}

impl Verb {
    pub(crate) const ALL: [(Verb, &str); 3] = [(Verb::Admin, "RunAs"), (Verb::Folder, "OpenFileLocation"), (Verb::Uninstall, "Uninstall")];
}

/// What there is to say about an app.
#[derive(Clone, Default)]
pub(crate) struct Found {
    pub(crate) lines: Vec<Line>,
    pub(crate) verbs: Vec<Verb>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Pick {
    Line(usize),
    Verb(Verb),
}

/// A line of the menu. `at`: which one to open; none for a heading.
#[derive(Clone)]
pub(crate) struct Line {
    pub(crate) name: String,
    pub(crate) pic: Option<Arc<Pic>>,
    pub(crate) at: Option<usize>,
}

pub(crate) struct Jump {
    open: Sender<Pick>,
    found: Receiver<Found>,
    /// Nobody wants to know any more once it's dropped.
    _wanted: Arc<()>,
}

enum Thing {
    File(IShellItem),
    Link(IShellLinkW),
}

impl Jump {
    /// `id`: the app; `target`: its program, if it's a plain one and known. `all`: also what
    /// Windows can do with it. `tell` gets that message once it's found.
    pub(crate) fn start(id: &str, target: Option<String>, all: bool, tell: Option<(HWND, u32)>) -> Jump {
        let (open, chosen) = channel::<Pick>();
        let (say, found) = channel();
        let (id, _wanted) = (id.to_string(), Arc::new(()));
        let wanted = Arc::downgrade(&_wanted);
        let tell = tell.map(|(hwnd, msg)| (hwnd.0 as isize, msg));
        let _ = std::thread::Builder::new().name("jump".into()).spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            {
                let told = all.then(|| crate::apps::offers(&id, target.clone(), wanted)).flatten();
                let mut here = told.is_none().then(|| Here::read(&id, target.clone(), all));
                let found = told.or_else(|| Some(here.as_ref()?.found())).unwrap_or_default();
                let lines = found.lines.clone();
                let _ = say.send(found);
                if let Some((hwnd, msg)) = tell {
                    let _ = PostMessageW(Some(HWND(hwnd as *mut _)), msg, WPARAM(0), LPARAM(0));
                }
                // The menu closing without a choice ends this.
                if let Ok(what) = chosen.recv() {
                    // What only the copy has read, we need ourselves now: Windows asks and starts
                    // things in front only for the program you clicked in.
                    let here = here.take().unwrap_or_else(|| Here::read(&id, target, matches!(what, Pick::Verb(_))));
                    match what {
                        Pick::Line(i) => {
                            let name = lines.iter().find(|l| l.at == Some(i)).map(|l| &l.name);
                            if let Some(thing) = here.lines.iter().find(|l| l.at == Some(i) && Some(&l.name) == name).or_else(|| here.lines.iter().find(|l| l.at.is_some() && Some(&l.name) == name)).and_then(|l| here.things.get(l.at?)) {
                                let _ = launch(thing, &id, here.target.as_deref());
                            }
                        }
                        Pick::Verb(verb) => {
                            if let Some(offers) = &here.offers {
                                offers.go(verb);
                            }
                        }
                    }
                }
            }
            CoUninitialize();
        });
        Jump { open, found, _wanted }
    }

    /// What there is to show. None in time: the menu does without.
    pub(crate) fn wait(&self) -> Found {
        self.found.recv_timeout(WAIT).unwrap_or_default()
    }

    /// The same without waiting: None until it's there.
    pub(crate) fn ready(&self) -> Option<Found> {
        self.found.try_recv().ok()
    }

    pub(crate) fn open(&self, what: Pick) {
        // What starts may come to the front: the click was meant for it.
        // SAFETY: a plain call; it's refused if the last click wasn't on us.
        let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
        let _ = self.open.send(what);
    }
}

/// An app's lines with what they open, and Windows' menu of it, read by this program itself.
struct Here {
    target: Option<String>,
    lines: Vec<Line>,
    things: Vec<Thing>,
    offers: Option<Offers>,
}

impl Here {
    unsafe fn read(id: &str, target: Option<String>, all: bool) -> Here {
        let app = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(format!("shell:AppsFolder\\{id}")), None).ok();
        let target = target.or_else(|| crate::apps::real_path(id)).or_else(|| crate::apps::target_of(app.as_ref()?));
        let (lines, things) = read(id, target.as_deref());
        Here { lines, things, offers: app.filter(|_| all).and_then(|a| Offers::of(&a).ok()), target }
    }

    unsafe fn found(&self) -> Found {
        Found { lines: self.lines.clone(), verbs: self.offers.as_ref().map(|o| o.verbs()).unwrap_or_default() }
    }
}

/// In the copy: what there is to say about an app, as bytes.
pub(crate) unsafe fn look(id: &str, target: Option<&str>) -> Vec<u8> {
    packed(&Here::read(id, target.map(str::to_string), true).found())
}

/// The verbs as bits, then of each line which one it opens, its name and its picture.
fn packed(found: &Found) -> Vec<u8> {
    let verbs: u8 = Verb::ALL.iter().enumerate().filter(|(_, v)| found.verbs.contains(&v.0)).map(|(i, _)| 1 << i).sum();
    let line = |l: &Line| [l.at.map(|at| at.to_string()).unwrap_or_default().into(), l.name.clone().into(), helper::packed(l.pic.as_deref())];
    helper::joined([vec![verbs]].into_iter().chain(found.lines.iter().flat_map(line)))
}

pub(crate) fn nothing() -> Vec<u8> {
    packed(&Found::default())
}

/// None: that's no answer.
pub(crate) fn unpacked(b: &[u8]) -> Option<Found> {
    let parts = helper::parts(b)?;
    let ([verbs], lines) = parts.split_first()? else { return None };
    let text = |t: &[u8]| String::from_utf8_lossy(t).into_owned();
    let line = |l: &[&[u8]; 3]| Line { at: text(l[0]).parse().ok(), name: text(l[1]), pic: helper::unpacked(l[2].to_vec()) };
    Some(Found { verbs: Verb::ALL.iter().enumerate().filter(|(i, _)| verbs & 1 << i != 0).map(|(_, v)| v.0).collect(), lines: lines.as_chunks().0.iter().map(line).collect() })
}

/// Windows' own menu of an app, never shown: only asked what's in it, and to do it.
struct Offers {
    menu: IContextMenu,
    popup: HMENU,
}

impl Drop for Offers {
    fn drop(&mut self) {
        // SAFETY: made by us, once.
        let _ = unsafe { DestroyMenu(self.popup) };
    }
}

impl Offers {
    unsafe fn of(app: &IShellItem) -> Result<Offers> {
        let menu: IContextMenu = app.BindToHandler(None, &BHID_SFUIObject)?;
        let offers = Offers { menu, popup: CreatePopupMenu()? };
        offers.menu.QueryContextMenu(offers.popup, 0, 1, 0x7FFF, CMF_NORMAL).ok()?;
        Ok(offers)
    }

    unsafe fn verbs(&self) -> Vec<Verb> {
        let names: Vec<String> = (0..GetMenuItemCount(Some(self.popup))).map(|i| GetMenuItemID(self.popup, i)).filter(|id| (1..0x7FFF).contains(id)).filter_map(|id| {
            let mut name = [0u16; 128];
            self.menu.GetCommandString(id as usize - 1, GCS_VERBW, None, PSTR(name.as_mut_ptr().cast()), name.len() as u32).ok()?;
            Some(String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0)?]))
        }).collect();
        Verb::ALL.iter().filter(|v| names.iter().any(|n| n.eq_ignore_ascii_case(v.1))).map(|v| v.0).collect()
    }

    unsafe fn go(&self, verb: Verb) {
        let name = Verb::ALL.iter().find(|v| v.0 == verb).map_or("", |v| v.1);
        let (plain, wide) = (std::ffi::CString::new(name).unwrap_or_default(), HSTRING::from(name));
        let how = CMINVOKECOMMANDINFOEX {
            cbSize: std::mem::size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: SEE_MASK_UNICODE | SEE_MASK_NOASYNC, // this thread ends right after
            lpVerb: PCSTR(plain.as_ptr().cast()),
            lpVerbW: PCWSTR(wide.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ..Default::default()
        };
        let _ = self.menu.InvokeCommand((&raw const how).cast());
    }
}

/// The name Windows gives an app's file: a checksum of its ID in capitals.
fn file_name(id: &str) -> String {
    let mut sum = u64::MAX;
    for b in id.to_uppercase().encode_utf16().flat_map(u16::to_le_bytes) {
        sum ^= b as u64;
        for _ in 0..8 {
            sum = sum >> 1 ^ if sum & 1 != 0 { 0x92C6_4265_D321_39A4 } else { 0 };
        }
    }
    format!("{sum:x}")
}

/// A part of the file an app's own list is in.
#[derive(Debug, PartialEq)]
enum Part {
    /// The app's own heading, and how many links follow.
    Own(String, u32),
    /// Windows' "recent" (true) or "frequent" files go here.
    Known(bool),
    Tasks(u32),
}

/// Reads the numbers and names of the file; the links in between are for Windows to read.
struct Reader<'a> {
    b: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn u32(&mut self) -> Option<u32> {
        let v = self.b.get(self.at..self.at + 4)?;
        self.at += 4;
        Some(u32::from_le_bytes(v.try_into().ok()?))
    }

    /// How many parts there are.
    fn begin(&mut self) -> Option<u32> {
        let version = self.u32()?;
        let n = self.u32()?;
        self.u32()?;
        (version == 2 && n < 100).then_some(n)
    }

    fn part(&mut self) -> Option<Part> {
        let links = |n: u32| (n < 1000).then_some(n);
        match self.u32()? {
            0 => {
                let n = u16::from_le_bytes(self.b.get(self.at..self.at + 2)?.try_into().ok()?) as usize;
                let text = self.b.get(self.at + 2..self.at + 2 + n * 2)?;
                self.at += 2 + n * 2;
                let wide: Vec<u16> = text.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
                Some(Part::Own(String::from_utf16_lossy(&wide), links(self.u32()?)?))
            }
            1 => Some(Part::Known(self.u32()? != 1)),
            2 => Some(Part::Tasks(links(self.u32()?)?)),
            _ => None,
        }
    }

    fn end(&mut self) -> Option<()> {
        (self.u32()? == 0xBABF_FBAB).then_some(())
    }
}

unsafe fn text(p: PWSTR) -> Option<String> {
    crate::audio::take_string(p).filter(|s| !s.is_empty())
}

/// "@{...}" and "@file,-12" are names kept elsewhere.
pub(crate) unsafe fn resolved(name: &str) -> Option<String> {
    if !name.starts_with('@') {
        return Some(name.to_string());
    }
    let mut out = [0u16; 4096];
    SHLoadIndirectString(&HSTRING::from(name), &mut out, None).ok()?;
    Some(String::from_utf16_lossy(&out[..out.iter().position(|c| *c == 0)?])).filter(|s| !s.is_empty())
}

struct List {
    lines: Vec<Line>,
    things: Vec<Thing>,
    pics: Option<Pics>,
}

impl List {
    fn head(&mut self, name: &str) {
        self.lines.push(Line { name: name.to_string(), pic: None, at: None });
    }

    unsafe fn file(&mut self, item: IShellItem) -> Option<()> {
        let name = text(item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?)?;
        let pic = self.pics.as_ref().and_then(|p| crate::apps::picture(p, &item)).map(Arc::new);
        self.push(name, pic, Thing::File(item));
        Some(())
    }

    unsafe fn link(&mut self, link: IShellLinkW) -> Option<()> {
        let store = link.cast::<IPropertyStore>().ok()?;
        if store.GetValue(&SEPARATOR).is_ok_and(|v| v.to_string() == "-1" || v.to_string().eq_ignore_ascii_case("true")) {
            return None;
        }
        let name = store.GetValue(&LINK_NAME).map(|v| v.to_string()).ok().filter(|n| !n.is_empty()).or_else(|| {
            let mut said = [0u16; 512];
            link.GetDescription(&mut said).ok()?;
            Some(String::from_utf16_lossy(&said[..said.iter().position(|c| *c == 0)?])).filter(|n| !n.is_empty())
        })?;
        let name = resolved(&name)?;
        let mut from = [0u16; 512];
        let mut index = 0;
        let mut icon = Default::default();
        let pic = (link.GetIconLocation(&mut from, &mut index).is_ok() && from[0] != 0 && SHDefExtractIconW(windows::core::PCWSTR(from.as_ptr()), index, 0, Some(&mut icon), None, crate::apps::pic_px() as u32).is_ok())
            .then(|| self.pics.as_ref()?.icon(icon))
            .flatten()
            .map(Arc::new);
        let _ = DestroyIcon(icon);
        self.push(name, pic, Thing::Link(link));
        Some(())
    }

    fn push(&mut self, name: String, pic: Option<Arc<Pic>>, thing: Thing) {
        self.lines.push(Line { name, pic, at: Some(self.things.len()) });
        self.things.push(thing);
    }

    /// The files Windows noted for the app.
    unsafe fn known(&mut self, id: &str, recent: bool) -> Result<()> {
        let list: IApplicationDocumentLists = CoCreateInstance(&ApplicationDocumentLists, None, CLSCTX_INPROC_SERVER)?;
        list.SetAppID(&HSTRING::from(id))?;
        let found: IObjectArray = list.GetList(if recent { ADLT_RECENT } else { ADLT_FREQUENT }, FILES as u32)?;
        let n = found.GetCount()?;
        if n > 0 {
            self.head(if recent { "Recent" } else { "Frequent" });
        }
        for i in 0..n {
            if let Ok(item) = found.GetAt::<IShellItem>(i) {
                self.file(item);
            } else if let Ok(link) = found.GetAt::<IShellLinkW>(i) {
                self.link(link);
            }
        }
        Ok(())
    }
}

/// Does an app's file start that program? Links have it in plain letters or in wide ones.
fn starts(own: &[u8], program: &str) -> bool {
    let own = own.to_ascii_lowercase();
    let plain = program.to_lowercase().into_bytes();
    let wide: Vec<u8> = program.to_lowercase().encode_utf16().flat_map(u16::to_le_bytes).collect();
    [plain, wide].iter().any(|p| !p.is_empty() && own.windows(p.len()).any(|w| w == &p[..]))
}

/// What the app put together itself.
fn own_file(id: &str, target: Option<&str>) -> Option<Vec<u8>> {
    let folder = std::path::PathBuf::from(std::env::var_os("APPDATA")?).join(r"Microsoft\Windows\Recent\CustomDestinations");
    if let Ok(own) = std::fs::read(folder.join(file_name(id) + ".customDestinations-ms")) {
        return Some(own);
    }
    // Some give themselves another ID as they run, which their shortcut doesn't know. A program
    // that several lists start (a browser's web apps) could be any of them.
    let program = target.filter(|t| t.contains('\\'))?;
    let mut all = std::fs::read_dir(folder).ok()?.flatten().filter_map(|f| std::fs::read(f.path()).ok()).filter(|own| starts(own, program));
    let own = all.next()?;
    all.next().is_none().then_some(own)
}

unsafe fn read(id: &str, target: Option<&str>) -> (Vec<Line>, Vec<Thing>) {
    let mut list = List { lines: Vec::new(), things: Vec::new(), pics: Pics::new().ok() };
    match own_file(id, target) {
        Some(own) => drop(read_own(&mut list, id, &own)),
        // Apps that say nothing get Windows' usual list.
        None => drop(list.known(id, true)),
    }
    // A heading with nothing under it.
    let lines = &list.lines;
    let keep: Vec<bool> = (0..lines.len()).map(|i| lines[i].at.is_some() || lines.get(i + 1).is_some_and(|l| l.at.is_some())).collect();
    let mut keep = keep.into_iter();
    list.lines.retain(|_| keep.next().unwrap_or(false));
    (list.lines, list.things)
}

unsafe fn read_own(list: &mut List, id: &str, own: &[u8]) -> Option<()> {
    let mut r = Reader { b: own, at: 0 };
    for _ in 0..r.begin()? {
        let part = r.part()?;
        let (n, most) = match part {
            Part::Known(recent) => {
                let _ = list.known(id, recent);
                (0, 0)
            }
            Part::Own(name, n) => {
                list.head(&resolved(&name).unwrap_or(name));
                (n, FILES)
            }
            Part::Tasks(n) => {
                list.head("Tasks");
                (n, TASKS)
            }
        };
        let before = list.things.len();
        for _ in 0..n {
            // The stream begins at the link, and says where it ended.
            let stream = SHCreateMemStream(Some(own.get(r.at..)?))?;
            let mut thing = std::ptr::null_mut();
            OleLoadFromStream(&stream, &IUnknown::IID, &mut thing).ok()?;
            let thing = IUnknown::from_raw(thing);
            let mut end = 0;
            stream.Seek(0, STREAM_SEEK_CUR, Some(&mut end)).ok()?;
            r.at += end as usize;
            if list.things.len() - before < most {
                if let Ok(link) = thing.cast::<IShellLinkW>() {
                    list.link(link);
                } else if let Ok(item) = thing.cast::<IShellItem>() {
                    list.file(item);
                }
            }
        }
        r.end()?;
    }
    Some(())
}

unsafe fn launch(thing: &Thing, id: &str, target: Option<&str>) -> Result<()> {
    let packaged = id.contains('!');
    let starter = || CoCreateInstance::<_, IApplicationActivationManager>(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER);
    match thing {
        Thing::File(item) => {
            if packaged {
                let files: IShellItemArray = SHCreateShellItemArrayFromShellItem(item)?;
                if starter()?.ActivateForFile(&HSTRING::from(id), &files, windows::core::w!("open")).is_ok() {
                    return Ok(());
                }
            }
            let path = text(item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING)?).ok_or(E_FAIL)?;
            match target.filter(|t| !packaged && t.to_lowercase().ends_with(".exe")) {
                Some(program) => crate::apps::run(program, &format!("\"{path}\""), "", SW_SHOWNORMAL),
                None => crate::apps::show(&path),
            }
        }
        Thing::Link(link) => {
            let (mut path, mut with, mut folder) = ([0u16; 1024], [0u16; 2048], [0u16; 1024]);
            let _ = link.GetPath(&mut path, std::ptr::null_mut(), 0);
            let _ = link.GetArguments(&mut with);
            let _ = link.GetWorkingDirectory(&mut folder);
            let [path, with, folder] = [&path[..], &with[..], &folder[..]].map(|t| String::from_utf16_lossy(&t[..t.iter().position(|c| *c == 0).unwrap_or(0)]));
            if path.is_empty() {
                // A Store app's task: its arguments are what counts.
                starter()?.ActivateApplication(&HSTRING::from(id), &HSTRING::from(with), AO_NONE)?;
            } else {
                crate::apps::run(&path, &with, &folder, SW_SHOWNORMAL);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/jump.rs"]
mod tests;
