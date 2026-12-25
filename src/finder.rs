//! Your files by name, for Start's search: Windows' own search index, asked through ADO, which
//! is part of Windows, by a copy of OpenNotch that ends as Start closes (helper.rs). On a thread that
//! lives while Start is open and only ever looks for the last thing typed.

use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

use windows::core::{w, Result, BSTR, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

use crate::helper::{self, Helper};
use crate::pics::{Pic, Pics};

const MOST: i32 = 6;
const ENGLISH: u32 = 0x409;

#[derive(Clone)]
pub(crate) struct Found {
    pub(crate) name: String,
    pub(crate) path: String,
    pub(crate) pic: Option<Arc<Pic>>,
}

pub(crate) struct Finder {
    ask: Sender<String>,
    /// What was looked for last, and what there was.
    found: Arc<Mutex<(String, Vec<Found>)>>,
}

impl Finder {
    /// `tell` gets `msg` when there's an answer.
    pub(crate) fn start(tell: HWND, msg: u32) -> Finder {
        let (ask, asked) = channel::<String>();
        let found = Arc::new(Mutex::new(Default::default()));
        let (ours, tell) = (found.clone(), tell.0 as isize);
        let _ = std::thread::Builder::new().name("files".into()).spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            {
                // Not before something is typed: the first letter alone finds nothing yet.
                let mut helper = Helper::default();
                while let Ok(mut typed) = asked.recv() {
                    while let Ok(newer) = asked.try_recv() {
                        typed = newer;
                    }
                    let [files] = helper.ask('Q', &typed);
                    let files = unpacked(&files).unwrap_or_default();
                    if let Ok(mut found) = ours.lock() {
                        *found = (typed, files);
                    }
                    let _ = PostMessageW(Some(HWND(tell as *mut _)), msg, WPARAM(0), LPARAM(0));
                }
            }
            CoUninitialize();
        });
        Finder { ask, found }
    }

    pub(crate) fn look(&self, typed: &str) {
        let _ = self.ask.send(typed.to_string());
    }

    /// The files found for `typed`; none while the last answer is still about something else.
    pub(crate) fn found(&self, typed: &str) -> Vec<Found> {
        self.found.lock().ok().filter(|f| f.0 == typed).map(|f| f.1.clone()).unwrap_or_default()
    }
}

/// Windows' index, asked by the copy itself.
pub(crate) struct Index(Option<IDispatch>);

impl Index {
    pub(crate) unsafe fn new() -> Index {
        Index(connect().ok())
    }

    /// The files found for what's typed: name, path and picture of each.
    pub(crate) unsafe fn answer(&self, typed: &str, pics: &Pics) -> Vec<u8> {
        let files = self.0.as_ref().and_then(|i| look(i, typed).ok()).unwrap_or_default();
        helper::joined(files.into_iter().flat_map(|f| {
            let pic = crate::apps::picture_of(pics, &f.path);
            [f.name.into(), f.path.into(), helper::packed(pic.as_ref())]
        }))
    }
}

fn unpacked(b: &[u8]) -> Option<Vec<Found>> {
    let text = |t: &[u8]| String::from_utf8_lossy(t).into_owned();
    Some(helper::parts(b)?.as_chunks().0.iter().map(|[name, path, pic]| Found { name: text(name), path: text(path), pic: helper::unpacked(pic.to_vec()) }).collect())
}

/// The question for the index: files whose names have words starting with each word typed,
/// newest first. None: nothing to look for. Only letters and digits get into it.
fn question(typed: &str) -> Option<String> {
    let words: Vec<String> = typed.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| format!("\"{w}*\"")).collect();
    if words.is_empty() || typed.trim().chars().count() < 2 {
        return None;
    }
    let words = words.join(" AND ");
    Some(format!("SELECT TOP {MOST} System.ItemNameDisplay, System.ItemPathDisplay FROM SystemIndex WHERE SCOPE='file:' AND CONTAINS(System.FileName, '{words}') AND System.FileExtension <> '.lnk' ORDER BY System.DateModified DESC"))
}

/// Rows of "name, tab, path".
fn rows(text: &str) -> Vec<Found> {
    text.lines().filter_map(|l| l.split_once('\t')).filter(|(_, path)| !path.is_empty()).map(|(name, path)| Found { name: name.to_string(), path: path.to_string(), pic: None }).collect()
}

/// Call something on an object by its name.
unsafe fn call(on: &IDispatch, name: &str, how: DISPATCH_FLAGS, mut args: Vec<VARIANT>) -> Result<VARIANT> {
    let name = HSTRING::from(name);
    let mut id = 0;
    on.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(name.as_ptr()), 1, ENGLISH, &mut id)?;
    args.reverse();
    let args = DISPPARAMS { rgvarg: args.as_mut_ptr(), cArgs: args.len() as u32, ..Default::default() };
    let mut answer = VARIANT::default();
    on.Invoke(id, &GUID::zeroed(), ENGLISH, how, &args, Some(&mut answer), None, None)?;
    Ok(answer)
}

unsafe fn connect() -> Result<IDispatch> {
    let index: IDispatch = CoCreateInstance(&CLSIDFromProgID(w!("ADODB.Connection"))?, None, CLSCTX_INPROC_SERVER)?;
    call(&index, "Open", DISPATCH_METHOD, vec!["Provider=Search.CollatorDSO;Extended Properties='Application=Windows'".into()])?;
    Ok(index)
}

unsafe fn look(index: &IDispatch, typed: &str) -> Result<Vec<Found>> {
    let Some(question) = question(typed) else { return Ok(Vec::new()) };
    let found = IDispatch::try_from(&call(index, "Execute", DISPATCH_METHOD, vec![question.as_str().into()])?)?;
    if bool::try_from(&call(&found, "EOF", DISPATCH_PROPERTYGET, vec![])?)? {
        return Ok(Vec::new());
    }
    // 2: as text, with what goes between columns and rows.
    let text = call(&found, "GetString", DISPATCH_METHOD, vec![2i32.into(), MOST.into(), "\t".into(), "\n".into(), "".into()])?;
    Ok(rows(&BSTR::try_from(&text)?.to_string()))
}

#[cfg(test)]
#[path = "tests/finder.rs"]
mod tests;
