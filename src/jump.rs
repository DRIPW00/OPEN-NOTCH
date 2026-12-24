//! What an app offers in the dock's right-click menu: its own tasks ("New window") and the files
//! opened with it lately. Recent files come from Windows' document lists; what the app put
//! together itself from the file Windows keeps of it, whose layout isn't documented, so anything
//! unexpected in it only means a shorter menu. Read on a thread that stays until the menu closes.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

use windows::core::{IUnknown, Interface, Result, GUID, HSTRING, PWSTR};
use windows::Win32::Foundation::{E_FAIL, PROPERTYKEY};
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::OleLoadFromStream;
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, SW_SHOWNORMAL};

use crate::pics::{Pic, Pics};

/// Recent files, and tasks, at most.
const FILES: usize = 7;
const TASKS: usize = 7;
/// The menu waits this long for them.
const WAIT: Duration = Duration::from_millis(250);

const LINK_NAME: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xF29F85E0_4FF9_1068_AB91_08002B27B3D9), pid: 2 };
const SEPARATOR: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 6 };

/// A line of the menu. `at`: which one to open; none for a heading.
#[derive(Clone)]
pub(crate) struct Line {
    pub(crate) name: String,
    pub(crate) pic: Option<Arc<Pic>>,
    pub(crate) at: Option<usize>,
}

pub(crate) struct Jump {
    open: Sender<usize>,
    lines: Receiver<Vec<Line>>,
}

enum Thing {
    File(IShellItem),
    Link(IShellLinkW),
}

impl Jump {
    /// `id`: the app; `target`: its program, if it's a plain one.
    pub(crate) fn start(id: &str, target: Option<String>) -> Jump {
        let (open, chosen) = channel::<usize>();
        let (found, lines) = channel();
        let id = id.to_string();
        let _ = std::thread::Builder::new().name("jump".into()).spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            {
                let (lines, things) = read(&id, target.as_deref());
                let _ = found.send(lines);
                // The menu closing without a choice ends this.
                if let Some(thing) = chosen.recv().ok().and_then(|i| things.into_iter().nth(i)) {
                    let _ = launch(&thing, &id, target.as_deref());
                }
            }
            CoUninitialize();
        });
        Jump { open, lines }
    }

    /// What there is to show. None in time: the menu does without.
    pub(crate) fn lines(&self) -> Vec<Line> {
        self.lines.recv_timeout(WAIT).unwrap_or_default()
    }

    pub(crate) fn open(&self, i: usize) {
        let _ = self.open.send(i);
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
        let pic = (link.GetIconLocation(&mut from, &mut index).is_ok() && from[0] != 0 && SHDefExtractIconW(windows::core::PCWSTR(from.as_ptr()), index, 0, Some(&mut icon), None, 32).is_ok())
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
            self.head(if recent { "RECENT" } else { "FREQUENT" });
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
                list.head(&resolved(&name).unwrap_or(name).to_uppercase());
                (n, FILES)
            }
            Part::Tasks(n) => {
                list.head("TASKS");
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
