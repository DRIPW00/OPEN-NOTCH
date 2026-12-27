//! Clipboard history: the last few things you copied: text, files, pictures. Kept in memory only
//! (gone when OpenNotch closes), and never anything an app marks private, as password
//! managers do. What you pin stays, saved for your account alone (store.rs). Off when the
//! Clipboard page is switched off in Settings > Tabs.

use super::*;
use field::Typed;
use std::sync::Arc;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::{DragQueryFileW, DROPFILES, HDROP};

/// Things kept, and rows shown at once.
const KEEP: usize = 20;
const ROWS: usize = 5;
const ROW_H: f32 = 32.0;
const HEAD_H: f32 = 40.0;
/// Pictures kept: so many, and none larger than this as it's copied.
const PICTURES: usize = 8;
const MAX_PICTURE: usize = 160 << 20;
/// Their small ones (Classic's), px.
const SMALL: u32 = 64;
/// A copied picture is ready (lparam: a Box<Copied>).
pub(crate) const WM_PICTURE: u32 = WM_APP + 45;
/// The window you came from has the keyboard again: paste.
pub(crate) const PASTE_TIMER: usize = 19;
/// Longer text isn't kept (characters): history is for snippets, not documents.
const MAX_TEXT: usize = 100_000;
/// Apps finish writing the clipboard in steps: read it this long after it changes.
pub(crate) const CLIP_TIMER: usize = 13;
pub(crate) const CLIP_DELAY_MS: u32 = 120;

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Clip {
    Text(String),
    Files(Vec<String>),
    Picture(Arc<Picture>),
}

/// A copied picture, as a PNG.
pub(crate) struct Picture {
    png: Vec<u8>,
    pub(crate) seen: pics::Seen,
    /// Tells it from others.
    code: u64,
}

impl Picture {
    fn clip(png: Vec<u8>, seen: pics::Seen) -> Clip {
        let code = look::fx_id(&png);
        Clip::Picture(Arc::new(Picture { png, seen, code }))
    }
}

impl PartialEq for Picture {
    fn eq(&self, o: &Picture) -> bool {
        self.code == o.code && self.seen.size == o.seen.size
    }
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:?} {:x}", self.seen.size, self.code)
    }
}

/// What a copied thing is.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    Text,
    Code,
    Link,
    Colour(u32),
    Picture,
    Files,
}

impl Kind {
    fn of(clip: &Clip) -> Kind {
        let text = match clip {
            Clip::Text(t) => t.trim(),
            Clip::Files(_) => return Kind::Files,
            Clip::Picture(_) => return Kind::Picture,
        };
        // Most things are longer than a colour or a link, so all of a long text isn't looked at.
        // (#123 is the number of something.)
        if let Some(hex) = text.strip_prefix('#').filter(|h| matches!(h.len(), 3 | 6) && h.bytes().all(|b| b.is_ascii_hexdigit()) && (h.len() == 6 || h.bytes().any(|b| b.is_ascii_alphabetic()))) {
            let all: String = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.into() };
            return u32::from_str_radix(&all, 16).map_or(Kind::Text, Kind::Colour);
        }
        let low = text.get(..8).unwrap_or(text).to_ascii_lowercase();
        if ["http://", "https://", "www."].iter().any(|b| low.starts_with(b)) && text.len() < 4000 && !text.contains(char::is_whitespace) {
            return Kind::Link;
        }
        // Code: of its first lines at least half are indented, or end as only code does.
        let lines: Vec<&str> = text.lines().take(40).filter(|l| !l.trim().is_empty()).collect();
        let like = lines.iter().filter(|l| l.starts_with("  ") || l.starts_with('\t') || l.trim_end().ends_with(['{', '}', ';', '(', ')'])).count();
        if lines.len() > 1 && like * 2 >= lines.len() { Kind::Code } else { Kind::Text }
    }
}

/// Something copied: from which app, and when (Unix time; 0 if it was pinned before that was kept).
#[derive(Clone, Debug)]
pub(crate) struct Copied {
    pub(crate) clip: Clip,
    pub(crate) from: String,
    pub(crate) at: i64,
    /// Worked out once: what it is, its one line, and a number of its own.
    pub(crate) kind: Kind,
    pub(crate) line: String,
    pub(crate) code: u64,
    /// How wide that line is, design px (rings.rs).
    pub(crate) wide: std::cell::OnceCell<f32>,
}

impl PartialEq for Copied {
    fn eq(&self, o: &Copied) -> bool {
        self.clip == o.clip
    }
}

/// What we copied ourselves.
const OURS: &str = "OpenNotch";

impl Copied {
    pub(crate) fn new(clip: Clip, from: String, at: i64) -> Copied {
        let kind = Kind::of(&clip);
        let line = match &clip {
            Clip::Text(t) if kind == Kind::Link => link(t).0.to_string(),
            Clip::Files(f) if f.len() > 1 => format!("{} files, {}", f.len(), shelf::file_name(&f[0])),
            clip => clip.line(),
        };
        let code = match &clip {
            Clip::Text(t) => look::fx_id(t),
            Clip::Files(f) => look::fx_id(f),
            Clip::Picture(p) => p.code,
        };
        Copied { clip, from, at, kind, line, code, wide: Default::default() }
    }
}

/// A link as its site and what's after that.
pub(crate) fn link(t: &str) -> (&str, &str) {
    let t = t.trim();
    let rest = t.split_once("://").map_or(t, |p| p.1);
    let (site, path) = rest.split_at(rest.find(['/', '?', '#']).unwrap_or(rest.len()));
    (site.strip_prefix("www.").unwrap_or(site), path.trim_matches('/'))
}

/// Which app has just copied: the one that owns the clipboard, or whose window you're in.
unsafe fn source(ours: HWND) -> String {
    let owner = GetClipboardOwner().ok().filter(|w| !w.is_invalid());
    if owner == Some(ours) {
        return OURS.into();
    }
    let name = |w: HWND| {
        let mut pid = 0;
        GetWindowThreadProcessId(w, Some(&mut pid));
        Some(privacy::name_of(pid)).filter(|n| pid != 0 && n != "Windows")
    };
    owner.and_then(name).or_else(|| name(GetForegroundWindow())).unwrap_or_default()
}

impl Clip {
    /// One line for the list.
    pub(crate) fn line(&self) -> String {
        match self {
            Clip::Text(t) => t.split_whitespace().take(40).collect::<Vec<_>>().join(" ").chars().take(160).collect(),
            Clip::Files(f) => match f.as_slice() {
                [one] => shelf::file_name(one),
                more => format!("{} files · {}", more.len(), more.first().map_or(String::new(), |p| shelf::file_name(p))),
            },
            Clip::Picture(p) => format!("Picture · {} × {}", p.seen.size.0, p.seen.size.1),
        }
    }
}

impl Clip {
    /// Is what's searched for in it? `low`: in lower case.
    pub(crate) fn has(&self, low: &str) -> bool {
        match self {
            Clip::Text(t) => t.to_lowercase().contains(low),
            Clip::Files(f) => f.iter().any(|f| f.to_lowercase().contains(low)),
            Clip::Picture(_) => "picture image screenshot".contains(low),
        }
    }
}

/// Pinned ones as they're saved: what it is, how long, and that. Before each, when it was copied and where: a kind of
/// its own, which versions before that read past.
fn packed(pins: &[Copied]) -> Vec<u8> {
    let part = |kind: u8, bytes: &[u8]| [&[kind][..], &(bytes.len() as u32).to_le_bytes(), bytes].concat();
    let one = |c: &Copied| {
        let what = match &c.clip {
            Clip::Text(t) => part(0, t.as_bytes()),
            Clip::Files(f) => part(1, f.join("\n").as_bytes()),
            Clip::Picture(p) => part(2, &p.png),
        };
        [part(3, format!("{}\n{}", c.at, c.from).as_bytes()), what].concat()
    };
    pins.iter().flat_map(one).collect()
}

fn unpacked(mut from: &[u8], picture: impl Fn(&[u8]) -> Option<Clip>) -> Vec<Copied> {
    let (mut out, mut about) = (Vec::new(), (0, String::new()));
    while let Some((head, rest)) = from.split_at_checked(5) {
        let Some((bytes, rest)) = rest.split_at_checked(u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize) else { break };
        let text = || String::from_utf8(bytes.to_vec()).ok();
        let clip = match head[0] {
            0 => text().map(Clip::Text),
            1 => text().map(|t| Clip::Files(t.lines().map(str::to_string).collect())),
            2 => picture(bytes),
            3 => {
                about = text().and_then(|t| t.split_once('\n').map(|(at, app)| (at.parse().unwrap_or(0), app.to_string()))).unwrap_or_default();
                None
            }
            _ => None,
        };
        out.extend(clip.map(|c| {
            let (at, app) = std::mem::take(&mut about);
            Copied::new(c, app, at)
        }));
        from = rest;
    }
    out
}

pub(crate) fn load_pins() -> Vec<Copied> {
    let Some(saved) = store::read(store::PINS) else { return Vec::new() };
    // SAFETY: plain COM calls; the notch's thread has COM.
    let pics = unsafe { pics::Pics::new() }.ok();
    unpacked(&saved, |png| unsafe { pics.as_ref()?.look(png, SMALL) }.map(|seen| Picture::clip(png.to_vec(), seen)))
}

/// `new` was copied: it goes to the top (moved there if it was already kept), oldest out. Copied again by us, it's still
/// from where it was.
pub(crate) fn remember(history: &[Copied], mut new: Copied) -> Vec<Copied> {
    if let Some(old) = history.iter().find(|c| **c == new && new.from == OURS) {
        new.from.clone_from(&old.from);
    }
    let mut pictures = 0;
    let fits = |c: &Copied| {
        pictures += (c.kind == Kind::Picture) as usize;
        c.kind != Kind::Picture || pictures <= PICTURES
    };
    std::iter::once(new.clone()).chain(history.iter().filter(|c| **c != new).cloned()).filter(fits).take(KEEP).collect()
}

/// Did the app that copied ask for it not to be remembered?
unsafe fn private() -> bool {
    let format = |name| RegisterClipboardFormatW(name);
    if [w!("ExcludeClipboardContentFromMonitorProcessing"), w!("Clipboard Viewer Ignore")].into_iter().any(|n| IsClipboardFormatAvailable(format(n)).is_ok()) {
        return true;
    }
    // "May this go in Windows' own history?": a DWORD, 0 = no.
    GetClipboardData(format(w!("CanIncludeInClipboardHistory"))).ok().is_some_and(|h| {
        let global = HGLOBAL(h.0);
        let p = GlobalLock(global) as *const u32;
        let no = !p.is_null() && GlobalSize(global) >= 4 && *p == 0;
        let _ = GlobalUnlock(global);
        no
    })
}

/// Up to its end mark, or all of it: not every app puts one.
fn until_end(wide: &[u16]) -> String {
    String::from_utf16_lossy(wide.split(|c| *c == 0).next().unwrap_or_default())
}

/// The text on the clipboard, which is open.
unsafe fn text() -> Option<String> {
    let global = HGLOBAL(GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?.0);
    let p = GlobalLock(global) as *const u16;
    let text = (!p.is_null()).then(|| until_end(std::slice::from_raw_parts(p, GlobalSize(global) / 2)));
    let _ = GlobalUnlock(global);
    text
}

/// The text on the clipboard, for pasting into a box.
pub(crate) unsafe fn clipboard_text(hwnd: HWND) -> Option<String> {
    OpenClipboard(Some(hwnd)).ok()?;
    let text = text();
    let _ = CloseClipboard();
    text
}

/// What's on the clipboard now, if it's something to keep. Err: another app has it open.
unsafe fn read(hwnd: HWND, pictures: bool) -> std::result::Result<Option<Copied>, ()> {
    let from = source(hwnd); // it reads a file: not while nobody else can copy
    OpenClipboard(Some(hwnd)).map_err(|_| ())?;
    let clip = if private() {
        None
    } else if let Ok(h) = GetClipboardData(CF_HDROP.0 as u32) {
        let drop = HDROP(h.0);
        let files: Vec<String> = (0..DragQueryFileW(drop, u32::MAX, None))
            .map(|i| {
                let mut path = vec![0u16; DragQueryFileW(drop, i, None) as usize + 1];
                let n = DragQueryFileW(drop, i, Some(&mut path));
                String::from_utf16_lossy(&path[..n as usize])
            })
            .collect();
        (!files.is_empty()).then_some(Clip::Files(files))
    } else {
        text().filter(|t| !t.trim().is_empty() && t.len() <= MAX_TEXT).map(Clip::Text)
    };
    if pictures && clip.is_none() && !private() && IsClipboardFormatAvailable(CF_DIB.0 as u32).is_ok() {
        if let Some(dib) = picture() {
            shrink(dib, from.clone(), hwnd);
        }
    }
    let _ = CloseClipboard();
    Ok(clip.map(|c| Copied::new(c, from, when::unix_now())))
}

/// `clip` as Windows wants it: the clipboard format and its bytes.
pub(crate) fn pack(clip: &Clip) -> (u16, Vec<u8>) {
    match clip {
        Clip::Text(t) => (CF_UNICODETEXT.0, t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()),
        Clip::Files(files) => {
            let head = DROPFILES { pFiles: std::mem::size_of::<DROPFILES>() as u32, fWide: true.into(), ..Default::default() };
            // SAFETY: DROPFILES is plain data; its bytes are copied.
            let head = unsafe { std::slice::from_raw_parts((&raw const head).cast::<u8>(), std::mem::size_of::<DROPFILES>()) };
            let names = files.iter().flat_map(|f| f.encode_utf16().chain([0])).chain([0]).flat_map(u16::to_le_bytes);
            (CF_HDROP.0, head.iter().copied().chain(names).collect())
        }
        // SAFETY: plain COM calls on a thread that has COM.
        Clip::Picture(p) => (CF_DIB.0, unsafe { pics::Pics::new().ok().and_then(|pics| pics.dib(&p.png)) }.unwrap_or_default()),
    }
}

/// Put `clip` back on the clipboard.
unsafe fn copy(hwnd: HWND, clip: &Clip) -> Result<()> {
    let (format, bytes) = pack(clip);
    if bytes.is_empty() {
        return Err(E_FAIL.into());
    }
    let global = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
    let p = GlobalLock(global) as *mut u8;
    if p.is_null() {
        return Err(windows::core::Error::from_thread());
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
    let _ = GlobalUnlock(global);
    let done = OpenClipboard(Some(hwnd)).and_then(|_| {
        let _ = EmptyClipboard();
        let done = SetClipboardData(format as u32, Some(HANDLE(global.0))); // Windows owns it now
        let _ = CloseClipboard();
        done.map(|_| ())
    });
    if done.is_err() {
        let _ = GlobalFree(Some(global));
    }
    done
}

/// Put text on the clipboard.
pub(crate) unsafe fn copy_text(hwnd: HWND, text: &str) -> bool {
    copy(hwnd, &Clip::Text(text.to_string())).is_ok()
}

/// The picture on the clipboard, which is open, as it was copied.
unsafe fn picture() -> Option<Vec<u8>> {
    let global = HGLOBAL(GetClipboardData(CF_DIB.0 as u32).ok()?.0);
    let (p, n) = (GlobalLock(global) as *const u8, GlobalSize(global));
    let bytes = (!p.is_null() && n <= MAX_PICTURE).then(|| std::slice::from_raw_parts(p, n).to_vec());
    let _ = GlobalUnlock(global);
    bytes
}

/// Make a PNG of it on a thread of its own: a large one takes a moment.
fn shrink(dib: Vec<u8>, from: String, tell: HWND) {
    let tell = tell.0 as isize;
    let _ = std::thread::Builder::new().name("picture".into()).spawn(move || unsafe {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Some((png, seen)) = pics::Pics::new().ok().and_then(|p| p.shrink(&dib, SMALL)) else { return };
        let clip = Box::into_raw(Box::new(Copied::new(Picture::clip(png, seen), from, when::unix_now())));
        if PostMessageW(Some(HWND(tell as *mut _)), WM_PICTURE, WPARAM(0), LPARAM(clip as isize)).is_err() {
            drop(Box::from_raw(clip));
        }
    });
}

impl App {
    fn clip_on(&self) -> bool {
        !self.prefs.hidden.contains(&Page::Clipboard)
    }

    /// WM_CLIPBOARDUPDATE: read it in a moment.
    pub(crate) unsafe fn clip_changed(&mut self) {
        if self.clip_on() {
            SetTimer(Some(self.hwnd), CLIP_TIMER, CLIP_DELAY_MS, None);
        }
    }

    pub(crate) unsafe fn take_clip(&mut self) {
        let _ = KillTimer(Some(self.hwnd), CLIP_TIMER);
        if !self.clip_on() {
            return;
        }
        match read(self.hwnd, self.fancy()) {
            Ok(Some(clip)) => self.keep_clip(clip),
            Ok(None) => {}
            Err(()) => {
                SetTimer(Some(self.hwnd), CLIP_TIMER, CLIP_DELAY_MS, None); // busy: try again
            }
        }
    }

    /// Something was copied. What's pinned is there already.
    pub(crate) unsafe fn keep_clip(&mut self, clip: Copied) {
        if !self.clip_on() || self.pins.contains(&clip) {
            return;
        }
        let before = self.page_kind();
        self.ring_new(|app| app.clips = remember(&app.clips, clip));
        self.after_shelf_change(before); // the page may have just appeared
    }

    /// Number `i` of them all: those pinned come first.
    pub(crate) fn clip_at(&self, i: usize) -> Option<&Copied> {
        self.pins.iter().chain(&self.clips).nth(i)
    }

    fn clip_count(&self) -> usize {
        self.pins.len() + self.clips.len()
    }

    /// Click on one: copy it again. After Windows+V, also put it where you were typing. On a ring one beside the middle
    /// comes there first.
    pub(crate) unsafe fn copy_clip(&mut self, i: usize) {
        if self.fancy() && self.ring_chosen() != Some(i) {
            return self.ring_to(i);
        }
        let Some(clip) = self.clip_at(i).cloned() else { return };
        if copy(self.hwnd, &clip.clip).is_ok() {
            if i >= self.pins.len() {
                self.keep_rings(|app| app.clips = remember(&app.clips, clip));
            }
            self.clip_scroll = 0;
            self.clip_done = true;
            if std::mem::take(&mut self.clip_paste) {
                self.unfocus(true);
                self.pinned = false;
                self.close_card();
                SetTimer(Some(self.hwnd), PASTE_TIMER, 90, None);
            }
        }
        self.redraw();
    }

    /// The window you were in is back: put it there.
    pub(crate) unsafe fn paste_clip(&mut self) {
        let _ = KillTimer(Some(self.hwnd), PASTE_TIMER);
        if GetForegroundWindow().0 as isize == self.focus_from {
            keys::paste();
        }
    }

    pub(crate) unsafe fn drop_clips(&mut self, one: Option<usize>) {
        let before = self.page_kind();
        self.keep_rings(|app| match one {
            Some(i) if i < app.pins.len() => {
                app.pins.remove(i);
                app.save_pins();
            }
            Some(i) if i < app.clip_count() => drop(app.clips.remove(i - app.pins.len())),
            Some(_) => {}
            None => app.clips.clear(), // what's pinned stays
        });
        self.clip_scroll = self.clip_scroll.min(self.clip_count().saturating_sub(ROWS));
        self.after_shelf_change(before);
        self.ring_moved();
    }

    /// Pin one, or let it go again. You stay on it: it's the first where it goes.
    pub(crate) unsafe fn pin_clip(&mut self, i: usize) {
        let Some(clip) = self.clip_at(i).cloned() else { return };
        let pinned = i < self.pins.len();
        self.keep_rings(|app| {
            if pinned {
                app.pins.remove(i);
                app.clips = remember(&app.clips, clip);
            } else {
                app.clips.remove(i - app.pins.len());
                app.pins.insert(0, clip);
            }
        });
        self.save_pins();
        self.rings_closed_up();
        self.ring_to(if pinned { self.pins.len() } else { 0 });
    }

    fn save_pins(&mut self) {
        let bytes = packed(&self.pins);
        let before = self.pins_saved.take();
        // Pictures make it large: not while you wait, and one after the other.
        self.pins_saved = std::thread::Builder::new().name("pins".into()).spawn(move || {
            if let Some(before) = before {
                let _ = before.join();
            }
            store::write(store::PINS, &bytes);
        }).ok();
    }

    /// Search, or be ready to.
    pub(crate) unsafe fn type_find(&mut self, ch: u32) {
        const CTRL_P: u32 = 0x10;
        if let (CTRL_P, Some(i)) = (ch, self.ring_chosen()) {
            return self.pin_clip(i);
        }
        let hwnd = self.hwnd;
        match self.clip_find.key(ch, || clipboard_text(hwnd)) {
            Typed::Enter => {
                if let Some(i) = self.ring_chosen() {
                    let paste = self.clip_paste;
                    self.copy_clip(i);
                    if !paste {
                        self.leave_box(true);
                    }
                }
                return;
            }
            Typed::Escape if !self.clip_find.text.is_empty() => self.clip_find.clear(),
            Typed::Escape => return self.leave_box(true),
            Typed::Changed => {}
            Typed::Nothing => return,
        }
        self.caret_on = true;
        self.rings_searched();
    }

    /// Classic's page.
    pub(crate) fn clip_page_h(&self) -> f32 {
        HEAD_H + self.clip_count().clamp(1, ROWS) as f32 * ROW_H + 24.0
    }

    /// Wheel over the list scrolls it (at its ends, the wheel changes page as usual).
    pub(crate) unsafe fn wheel_clips(&mut self, x: f32, y: f32, delta: i32) -> bool {
        if self.fancy() || !matches!(self.action_at(x, y), Some(Action::Clip(_) | Action::ClipRemove(_))) {
            return false;
        }
        let max = self.clip_count().saturating_sub(ROWS);
        let to = if delta > 0 { self.clip_scroll.saturating_sub(1) } else { (self.clip_scroll + 1).min(max) };
        let moved = to != self.clip_scroll;
        self.clip_scroll = to;
        self.redraw();
        moved
    }

    /// Classic's list. The new look has rings.rs.
    pub(crate) unsafe fn draw_clips(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let w_box = self.w_box();
        let ox = self.px_w as f32 / 2.0 - w_box / 2.0 * s;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| v * s;
        let fonts = &self.gfx.fonts;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let clear = Action::ClipClear;
        set(0xFFFFFF, 1.0);
        self.gfx.text(t, "Clipboard", &fonts.pill, rect(at(0.0), y(12.0), at(140.0), y(32.0)), brush);
        let cr = rect(at(w_box - 58.0), y(12.0), at(w_box), y(32.0));
        set(0xFFFFFF, 0.55 + 0.45 * self.hot(&clear));
        self.gfx.text(t, "Clear all", &fonts.time_right, cr, brush);
        hits.push((cr, clear));
        for (row, i) in (self.clip_scroll..self.clip_count()).take(ROWS).enumerate() {
            let Some(clip) = self.clip_at(i) else { continue };
            let top = HEAD_H + row as f32 * ROW_H;
            let r = rect(at(0.0), y(top), at(w_box), y(top + ROW_H - 4.0));
            let (pick, remove) = (Action::Clip(i), Action::ClipRemove(i));
            let hot = self.hot(&pick).max(self.hot(&remove));
            set(0xFFFFFF, 0.07 + 0.08 * hot);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(9.0), radiusY: y(9.0) }, brush);
            let done = i == self.pins.len() && self.clip_done;
            let (icon, colour) = match clip.kind {
                _ if done => (Icon::Check, CAMERA_GREEN),
                Kind::Files => (Icon::ArrowDown, WIFI_BLUE),
                _ => (Icon::Clip, 0xFFFFFF),
            };
            let mid = top + (ROW_H - 4.0) / 2.0;
            let mut words = 32.0;
            let shown = if let Clip::Picture(p) = &clip.clip { self.image(t, &p.seen.small, (24.0 * s).round() as u32) } else { None };
            if let Some(image) = shown.filter(|_| !done) {
                gfx::rounded_image(t, &image, at(5.0).round(), (y(mid) - 12.0 * s).round(), (24.0 * s).round(), 6.0 * s, alpha);
                words = 38.0;
            } else {
                set(colour, 0.9);
                self.gfx.icon(t, icon, at(16.0), y(mid), y(13.0), brush);
            }
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, &clip.clip.line(), &fonts.bubble_text, rect(at(words), y(top), at(w_box - 32.0), y(top + ROW_H - 4.0)), brush);
            // Remove, while the row is hovered. Listed first, so it wins over the row.
            let x = w_box - 15.0;
            if hot > 0.01 {
                set(0xFFFFFF, hot * (0.5 + 0.5 * self.hot(&remove)));
                self.gfx.icon(t, Icon::Close, at(x), y(mid), y(11.0), brush);
            }
            hits.push((rect(at(x - 13.0), y(top), at((x + 15.0).min(w_box)), y(top + ROW_H - 4.0)), remove));
            hits.push((r, pick));
        }
        hits
    }
}

#[cfg(test)]
#[path = "tests/clip.rs"]
pub(crate) mod tests;
