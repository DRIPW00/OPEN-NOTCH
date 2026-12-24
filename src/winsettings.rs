//! Windows' own index of its settings, for Start's search: every setting by the name and the
//! other words it has in Windows' language. Read once, on a thread, when search first opens.

use std::sync::OnceLock;

use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub(crate) struct Setting {
    pub(crate) name: String,
    /// Other words for it, in lower case, with ";" between them.
    words: String,
    /// Its address after "ms-settings:".
    pub(crate) page: String,
}

static ALL: OnceLock<Vec<Setting>> = OnceLock::new();

/// Empty until it has been read, or if Windows has none.
pub(crate) fn all() -> &'static [Setting] {
    ALL.get().map_or(&[], |a| a)
}

/// Read it, if that hasn't been done. `tell` gets `msg` when it's there.
pub(crate) fn load(tell: HWND, msg: u32) {
    static ONCE: std::sync::Once = std::sync::Once::new();
    let tell = tell.0 as isize;
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("settings".into()).spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let _ = ALL.set(read().unwrap_or_default());
            let _ = PostMessageW(Some(HWND(tell as *mut _)), msg, WPARAM(0), LPARAM(0));
        });
    });
}

/// What's between `<name>` and the next tag.
fn field<'a>(entry: &'a str, name: &str) -> Option<&'a str> {
    let from = entry.find(&format!("<{name}>"))? + name.len() + 2;
    Some(entry[from..].split('<').next()?.trim()).filter(|t| !t.is_empty())
}

/// The entries of an index file with an address: (name, other words, address), the texts still
/// as Windows' names for them.
fn entries(xml: &str) -> impl Iterator<Item = (&str, Option<&str>, &str)> {
    xml.split("<SearchableContent").skip(1).filter_map(|e| {
        let page = field(e, "PolicyIds")?.split(';').map(str::trim).find(|p| !p.is_empty())?;
        Some((field(e, "Description")?, field(e, "HighKeywords"), page))
    })
}

unsafe fn read() -> Option<Vec<Setting>> {
    let folder = std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join(r"ImmersiveControlPanel\Settings");
    // Several files say much the same; the one with the most addresses is enough.
    let files = std::fs::read_dir(folder).ok()?.flatten().filter_map(|f| std::fs::read_to_string(f.path()).ok());
    let xml = files.max_by_key(|x| x.matches("<PolicyIds>").count())?;
    let mut out: Vec<Setting> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (name, words, page) in entries(&xml) {
        let Some(name) = crate::jump::resolved(name) else { continue };
        if seen.insert((name.to_lowercase(), page.to_string())) {
            let words = words.and_then(|w| crate::jump::resolved(w)).unwrap_or_default().to_lowercase();
            out.push(Setting { name, words, page: page.to_string() });
        }
    }
    Some(out)
}

/// The settings matching what's typed, best first: by name, then by their other words.
pub(crate) fn find(all: &[Setting], typed: &str) -> Vec<usize> {
    let names: Vec<&str> = all.iter().map(|s| s.name.as_str()).collect();
    let mut found = crate::apps::find(&names, typed);
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return Vec::new();
    }
    // The whole of it, then its beginning, then the beginning of a word in it.
    let how = |s: &Setting| s.words.split(';').map(str::trim).filter_map(|w| if w == typed { Some(0) } else if w.starts_with(&typed) { Some(1) } else { w.split(' ').any(|w| w.starts_with(&typed)).then_some(2) }).min();
    let known: std::collections::HashSet<usize> = found.iter().copied().collect();
    let mut more: Vec<(i32, usize)> = (0..all.len()).filter(|i| !known.contains(i)).filter_map(|i| Some((how(&all[i])?, i))).collect();
    more.sort();
    found.extend(more.into_iter().map(|m| m.1));
    found
}

#[cfg(test)]
#[path = "tests/winsettings.rs"]
mod tests;
