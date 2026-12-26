//! Clipboard history: the last few things you copied: text, files, pictures. Kept in memory only
//! (gone when OpenNotch closes), and never anything an app marks private, as password
//! managers do. What you pin stays, saved for your account alone (store.rs). Off when the
//! Clipboard page is switched off in Settings > Pages.

use super::*;
use field::{Focus, Typed};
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
/// With the box to search in (new look).
const FIND_H: f32 = 46.0;
/// Pictures kept: so many, and none larger than this as it's copied.
const PICTURES: usize = 8;
const MAX_PICTURE: usize = 160 << 20;
/// Their small ones, px.
const SMALL: u32 = 64;
/// A copied picture is ready (lparam: a Box<Clip>).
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
    size: (u32, u32),
    small: Arc<pics::Pic>,
    /// Tells it from others.
    code: u64,
}

impl Picture {
    fn clip(png: Vec<u8>, size: (u32, u32), small: pics::Pic) -> Clip {
        let code = look::fx_id(&png);
        Clip::Picture(Arc::new(Picture { png, size, small: Arc::new(small), code }))
    }
}

impl PartialEq for Picture {
    fn eq(&self, o: &Picture) -> bool {
        self.code == o.code && self.size == o.size
    }
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{:?} {:x}", self.size, self.code)
    }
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
            Clip::Picture(p) => format!("Picture · {} × {}", p.size.0, p.size.1),
        }
    }
}

impl Clip {
    /// Is what's searched for in it? `low`: in lower case.
    fn has(&self, low: &str) -> bool {
        match self {
            Clip::Text(t) => t.to_lowercase().contains(low),
            Clip::Files(f) => f.iter().any(|f| f.to_lowercase().contains(low)),
            Clip::Picture(_) => "picture image screenshot".contains(low),
        }
    }
}

/// Pinned ones as they're saved: what it is, how long, and that.
fn packed(pins: &[Clip]) -> Vec<u8> {
    let one = |c: &Clip| {
        let (kind, bytes) = match c {
            Clip::Text(t) => (0u8, t.as_bytes().to_vec()),
            Clip::Files(f) => (1, f.join("\n").into_bytes()),
            Clip::Picture(p) => (2, p.png.clone()),
        };
        [&[kind][..], &(bytes.len() as u32).to_le_bytes(), &bytes].concat()
    };
    pins.iter().flat_map(one).collect()
}

fn unpacked(mut from: &[u8], picture: impl Fn(&[u8]) -> Option<Clip>) -> Vec<Clip> {
    let mut out = Vec::new();
    while let Some((head, rest)) = from.split_at_checked(5) {
        let Some((bytes, rest)) = rest.split_at_checked(u32::from_le_bytes([head[1], head[2], head[3], head[4]]) as usize) else { break };
        let text = || String::from_utf8(bytes.to_vec()).ok();
        out.extend(match head[0] {
            0 => text().map(Clip::Text),
            1 => text().map(|t| Clip::Files(t.lines().map(str::to_string).collect())),
            2 => picture(bytes),
            _ => None,
        });
        from = rest;
    }
    out
}

pub(crate) fn load_pins() -> Vec<Clip> {
    let Some(saved) = store::read(store::PINS) else { return Vec::new() };
    // SAFETY: plain COM calls; the notch's thread has COM.
    let pics = unsafe { pics::Pics::new() }.ok();
    unpacked(&saved, |png| unsafe { pics.as_ref()?.look(png, SMALL) }.map(|(size, small)| Picture::clip(png.to_vec(), size, small)))
}

/// `clip` copied: it goes to the top (moved there if it was already kept), oldest out.
pub(crate) fn remember(history: &[Clip], clip: Clip) -> Vec<Clip> {
    let mut pictures = 0;
    let fits = |c: &Clip| {
        pictures += matches!(c, Clip::Picture(_)) as usize;
        !matches!(c, Clip::Picture(_)) || pictures <= PICTURES
    };
    std::iter::once(clip.clone()).chain(history.iter().filter(|c| **c != clip).cloned()).filter(fits).take(KEEP).collect()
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
unsafe fn read(hwnd: HWND, pictures: bool) -> std::result::Result<Option<Clip>, ()> {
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
            shrink(dib, hwnd);
        }
    }
    let _ = CloseClipboard();
    Ok(clip)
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
fn shrink(dib: Vec<u8>, tell: HWND) {
    let tell = tell.0 as isize;
    let _ = std::thread::Builder::new().name("picture".into()).spawn(move || unsafe {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let Some((png, size, small)) = pics::Pics::new().ok().and_then(|p| p.shrink(&dib, SMALL)) else { return };
        let clip = Box::into_raw(Box::new(Picture::clip(png, size, small)));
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
    pub(crate) unsafe fn keep_clip(&mut self, clip: Clip) {
        if !self.clip_on() || self.pins.contains(&clip) {
            return;
        }
        let before = self.page_kind();
        self.clips = remember(&self.clips, clip);
        self.after_shelf_change(before); // the page may have just appeared
    }

    /// Number `i` of them all: those pinned come first.
    fn clip_at(&self, i: usize) -> Option<&Clip> {
        self.pins.iter().chain(&self.clips).nth(i)
    }

    /// The numbers of those shown: all, or what's searched for.
    fn clip_rows(&self) -> Vec<usize> {
        let low = self.clip_find.text.trim().to_lowercase();
        self.pins.iter().chain(&self.clips).enumerate().filter(|(_, c)| low.is_empty() || c.has(&low)).map(|(i, _)| i).collect()
    }

    /// Click on a row: copy it again. After Windows+V, also put it where you were typing.
    pub(crate) unsafe fn copy_clip(&mut self, i: usize) {
        let Some(clip) = self.clip_at(i).cloned() else { return };
        if copy(self.hwnd, &clip).is_ok() {
            if i >= self.pins.len() {
                self.clips = remember(&self.clips, clip);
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
        match one {
            Some(i) if i < self.pins.len() => {
                self.pins.remove(i);
                self.save_pins();
            }
            Some(i) if i < self.pins.len() + self.clips.len() => drop(self.clips.remove(i - self.pins.len())),
            Some(_) => {}
            None => self.clips.clear(), // what's pinned stays
        }
        self.clip_done = false;
        self.clip_scroll = self.clip_scroll.min(self.clip_rows().len().saturating_sub(ROWS));
        self.after_shelf_change(before);
    }

    /// Pin one, or let it go again.
    pub(crate) unsafe fn pin_clip(&mut self, i: usize) {
        let Some(clip) = self.clip_at(i).cloned() else { return };
        if i < self.pins.len() {
            self.pins.remove(i);
            self.clips = remember(&self.clips, clip);
        } else {
            self.clips.remove(i - self.pins.len());
            self.pins.insert(0, clip);
        }
        self.clip_done = false;
        self.save_pins();
        self.redraw();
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
        let hwnd = self.hwnd;
        match self.clip_find.key(ch, || clipboard_text(hwnd)) {
            Typed::Enter => {
                let on = match self.key_at {
                    Some(Action::Clip(i)) => Some(i),
                    _ => self.clip_rows().first().copied(),
                };
                if let Some(i) = on {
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
        self.clip_scroll = 0;
        self.first_clip();
        self.set_expanded(true);
        self.caret_on = true;
        self.redraw();
    }

    /// The first row is the chosen one.
    pub(crate) unsafe fn first_clip(&mut self) {
        self.key_at = self.clip_rows().first().map(|i| Action::Clip(*i));
        self.set_hover_action(self.key_at.clone());
    }

    /// The arrow keys go through the rows.
    pub(crate) unsafe fn find_step(&mut self, by: i32) {
        let rows = self.clip_rows();
        let on = rows.iter().position(|i| self.key_at == Some(Action::Clip(*i)));
        let to = on.map_or(0, |on| (on as i32 + by).clamp(0, rows.len().max(1) as i32 - 1) as usize);
        let Some(i) = rows.get(to) else { return };
        self.clip_scroll = self.clip_scroll.clamp((to + 1).saturating_sub(ROWS), to);
        self.key_at = Some(Action::Clip(*i));
        self.set_hover_action(self.key_at.clone());
        self.redraw();
    }

    fn clip_head(&self) -> f32 {
        if self.fancy() { FIND_H } else { HEAD_H }
    }

    pub(crate) fn clip_page_h(&self) -> f32 {
        self.clip_head() + self.clip_rows().len().clamp(1, ROWS) as f32 * ROW_H + 24.0
    }

    /// Wheel over the list scrolls it (at its ends, the wheel changes page as usual).
    pub(crate) unsafe fn wheel_clips(&mut self, x: f32, y: f32, delta: i32) -> bool {
        if !matches!(self.action_at(x, y), Some(Action::Clip(_) | Action::ClipRemove(_) | Action::ClipPin(_))) {
            return false;
        }
        let max = self.clip_rows().len().saturating_sub(ROWS);
        let to = if delta > 0 { self.clip_scroll.saturating_sub(1) } else { (self.clip_scroll + 1).min(max) };
        let moved = to != self.clip_scroll;
        self.clip_scroll = to;
        self.redraw();
        moved
    }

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
        let (new, narrow) = (self.fancy(), w_box < 300.0);
        self.stagger(t, 0);
        let clear = Action::ClipClear;
        if new {
            // A box to search in; beside it, away with what isn't pinned.
            let (find, clear_w) = (Action::ClipFind, if narrow || self.clips.is_empty() { 0.0 } else { 80.0 });
            let r = rect(at(0.0), y(8.0), at(w_box - clear_w), y(40.0));
            let typing = self.focus == Some(Focus::Find);
            set(0xFFFFFF, 0.09 + 0.04 * self.hot(&find) + if typing { 0.05 } else { 0.0 });
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(16.0), radiusY: y(16.0) }, brush);
            set(0xFFFFFF, 0.6);
            self.gfx.icon(t, Icon::Search, at(17.0), y(24.0), y(12.0), brush);
            self.draw_field(t, brush, rect(at(32.0), r.top, r.right - 12.0 * s, r.bottom), &self.clip_find, if narrow { "Search" } else { "Search what you copied" }, typing, alpha);
            hits.push((r, find));
            if clear_w > 0.0 {
                let r = rect(at(w_box - clear_w + head::GAP), y(8.0), at(w_box), y(40.0));
                set(0xFFFFFF, 0.06 + 0.07 * self.hot(&clear));
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(16.0), radiusY: y(16.0) }, brush);
                set(0xFFFFFF, 0.7 + 0.3 * self.hot(&clear));
                self.gfx.text(t, "Clear all", &fonts.small_center, r, brush);
                hits.push((r, clear));
            }
        } else {
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, "Clipboard", &fonts.pill, rect(at(0.0), y(12.0), at(140.0), y(32.0)), brush);
            let cr = rect(at(w_box - 58.0), y(12.0), at(w_box), y(32.0));
            set(0xFFFFFF, 0.55 + 0.45 * self.hot(&clear));
            self.gfx.text(t, "Clear all", &fonts.time_right, cr, brush);
            hits.push((cr, clear));
        }
        let (head, rows) = (self.clip_head(), self.clip_rows());
        if rows.is_empty() {
            set(0x98989F, 1.0);
            self.gfx.text(t, "Nothing like that", &fonts.small_center, rect(at(0.0), y(head), at(w_box), y(head + ROW_H - 4.0)), brush);
        }
        for (row, i) in rows.into_iter().skip(self.clip_scroll).take(ROWS).enumerate() {
            let Some(clip) = self.clip_at(i) else { continue };
            self.stagger(t, 1 + row);
            let top = head + row as f32 * ROW_H;
            let r = rect(at(0.0), y(top), at(w_box), y(top + ROW_H - 4.0));
            let (pick, remove, pin) = (Action::Clip(i), Action::ClipRemove(i), Action::ClipPin(i));
            let pinned = i < self.pins.len();
            let hot = self.hot(&pick).max(self.hot(&remove)).max(if new { self.hot(&pin) } else { 0.0 });
            set(0xFFFFFF, 0.07 + 0.08 * hot);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(9.0), radiusY: y(9.0) }, brush);
            let done = i == self.pins.len() && self.clip_done;
            let (icon, colour) = match clip {
                _ if done => (Icon::Check, CAMERA_GREEN),
                Clip::Files(_) => (Icon::ArrowDown, WIFI_BLUE),
                _ => (Icon::Clip, 0xFFFFFF),
            };
            let mid = top + (ROW_H - 4.0) / 2.0;
            let mut words = 32.0;
            let shown = if let Clip::Picture(p) = clip { self.image(t, &p.small, (24.0 * s).round() as u32) } else { None };
            if let Some(image) = shown.filter(|_| !done) {
                gfx::rounded_image(t, &image, at(5.0).round(), (y(mid) - 12.0 * s).round(), (24.0 * s).round(), 6.0 * s, alpha);
                words = 38.0;
            } else {
                set(colour, 0.9);
                self.gfx.icon(t, icon, at(16.0), y(mid), y(13.0), brush);
            }
            set(0xFFFFFF, 1.0);
            // The tall card has the buttons' room only while they're there.
            let room = if !new { 32.0 } else if self.tall() && hot <= 0.01 && !pinned { 12.0 } else { 58.0 };
            let line = rect(at(words), y(top), at(w_box - room), y(top + ROW_H - 4.0));
            if new { self.gfx.rich(t, &clip.line(), &fonts.bubble_text, line, brush) } else { self.gfx.text(t, &clip.line(), &fonts.bubble_text, line, brush) }
            // Remove and pin, while the row is hovered. Listed first, so they win over the row.
            let place = |x: f32, half: f32| rect(at(x - half), y(top), at((x + half + 2.0).min(w_box)), y(top + ROW_H - 4.0));
            let x = w_box - 15.0;
            if hot > 0.01 {
                set(0xFFFFFF, hot * (0.5 + 0.5 * self.hot(&remove)));
                self.gfx.icon(t, Icon::Close, at(x), y(mid), y(11.0), brush);
            }
            if new && (pinned || hot > 0.01) {
                set(0xFFFFFF, if pinned { 0.9 } else { hot * (0.5 + 0.5 * self.hot(&pin)) });
                self.gfx.icon(t, if pinned { Icon::PinSolid } else { Icon::Pin }, at(x - 26.0), y(mid), y(12.0), brush);
            }
            hits.push((place(x, 13.0), remove));
            if new {
                hits.push((place(x - 26.0, 12.0), pin));
            }
            hits.push((r, pick));
        }
        hits
    }
}

#[cfg(test)]
#[path = "tests/clip.rs"]
mod tests;
