//! Clipboard history: the last few things you copied, text or files. Kept in memory only
//! (gone when OpenNotch closes), and never anything an app marks private, as password
//! managers do. Off when the Clipboard page is switched off in Settings > Pages.

use super::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::System::Ole::{CF_HDROP, CF_UNICODETEXT};
use windows::Win32::UI::Shell::{DragQueryFileW, DROPFILES, HDROP};

/// Things kept, and rows shown at once.
const KEEP: usize = 20;
const ROWS: usize = 5;
const ROW_H: f32 = 32.0;
const HEAD_H: f32 = 40.0;
/// Longer text isn't kept (characters): history is for snippets, not documents.
const MAX_TEXT: usize = 100_000;
/// Apps finish writing the clipboard in steps: read it this long after it changes.
pub(crate) const CLIP_TIMER: usize = 13;
pub(crate) const CLIP_DELAY_MS: u32 = 120;

#[derive(Clone, PartialEq, Debug)]
pub(crate) enum Clip {
    Text(String),
    Files(Vec<String>),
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
        }
    }
}

/// `clip` copied: it goes to the top (moved there if it was already kept), oldest out.
pub(crate) fn remember(history: &[Clip], clip: Clip) -> Vec<Clip> {
    std::iter::once(clip.clone()).chain(history.iter().filter(|c| **c != clip).cloned()).take(KEEP).collect()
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

/// The text on the clipboard, for pasting a Wi-Fi password.
pub(crate) unsafe fn clipboard_text(hwnd: HWND) -> Option<String> {
    OpenClipboard(Some(hwnd)).ok()?;
    let text = text();
    let _ = CloseClipboard();
    text
}

/// What's on the clipboard now, if it's something to keep. Err: another app has it open.
unsafe fn read(hwnd: HWND) -> std::result::Result<Option<Clip>, ()> {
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
    }
}

/// Put `clip` back on the clipboard.
unsafe fn copy(hwnd: HWND, clip: &Clip) -> Result<()> {
    let (format, bytes) = pack(clip);
    let global = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
    let p = GlobalLock(global) as *mut u8;
    if p.is_null() {
        return Err(windows::core::Error::from_thread());
    }
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), p, bytes.len());
    let _ = GlobalUnlock(global);
    OpenClipboard(Some(hwnd))?;
    let _ = EmptyClipboard();
    let done = SetClipboardData(format as u32, Some(HANDLE(global.0))); // Windows owns it now
    let _ = CloseClipboard();
    done.map(|_| ())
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
        match read(self.hwnd) {
            Ok(Some(clip)) => {
                let before = self.page_kind();
                self.clips = remember(&self.clips, clip);
                self.after_shelf_change(before); // the page may have just appeared
            }
            Ok(None) => {}
            Err(()) => {
                SetTimer(Some(self.hwnd), CLIP_TIMER, CLIP_DELAY_MS, None); // busy: try again
            }
        }
    }

    /// Click on a row: copy it again.
    pub(crate) unsafe fn copy_clip(&mut self, i: usize) {
        let Some(clip) = self.clips.get(i).cloned() else { return };
        if copy(self.hwnd, &clip).is_ok() {
            self.clips = remember(&self.clips, clip);
            self.clip_scroll = 0;
            self.clip_done = true;
        }
        self.redraw();
    }

    pub(crate) unsafe fn drop_clips(&mut self, one: Option<usize>) {
        let before = self.page_kind();
        match one {
            Some(i) if i < self.clips.len() => {
                self.clips.remove(i);
            }
            Some(_) => {}
            None => self.clips.clear(),
        }
        self.clip_done = false;
        self.clip_scroll = self.clip_scroll.min(self.clips.len().saturating_sub(ROWS));
        self.after_shelf_change(before);
    }

    pub(crate) fn clip_page_h(&self) -> f32 {
        HEAD_H + self.clips.len().clamp(1, ROWS) as f32 * ROW_H + 24.0
    }

    /// Wheel over the list scrolls it (at its ends, the wheel changes page as usual).
    pub(crate) unsafe fn wheel_clips(&mut self, x: f32, y: f32, delta: i32) -> bool {
        if !matches!(self.action_at(x, y), Some(Action::Clip(_) | Action::ClipRemove(_))) {
            return false;
        }
        let max = self.clips.len().saturating_sub(ROWS);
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
        self.stagger(t, 0);
        set(0xFFFFFF, 1.0);
        self.gfx.text(t, "Clipboard", &fonts.pill, rect(at(0.0), y(12.0), at(140.0), y(32.0)), brush);
        let clear = Action::ClipClear;
        let cr = rect(at(w_box - 58.0), y(12.0), at(w_box), y(32.0));
        set(0xFFFFFF, 0.55 + 0.45 * self.hot(&clear));
        self.gfx.text(t, "Clear all", &fonts.time_right, cr, brush);
        hits.push((cr, clear));
        for (row, (i, clip)) in self.clips.iter().enumerate().skip(self.clip_scroll).take(ROWS).enumerate() {
            self.stagger(t, 1 + row);
            let top = HEAD_H + row as f32 * ROW_H;
            let r = rect(at(0.0), y(top), at(w_box), y(top + ROW_H - 4.0));
            let (pick, remove) = (Action::Clip(i), Action::ClipRemove(i));
            let hot = self.hot(&pick).max(self.hot(&remove));
            set(0xFFFFFF, 0.07 + 0.08 * hot);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(9.0), radiusY: y(9.0) }, brush);
            let done = i == 0 && self.clip_done;
            let (icon, colour) = match clip {
                _ if done => (Icon::Check, CAMERA_GREEN),
                Clip::Text(_) => (Icon::Clip, 0xFFFFFF),
                Clip::Files(_) => (Icon::ArrowDown, WIFI_BLUE),
            };
            let mid = top + (ROW_H - 4.0) / 2.0;
            set(colour, 0.9);
            self.gfx.icon(t, icon, at(16.0), y(mid), y(13.0), brush);
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, &clip.line(), &fonts.bubble_text, rect(at(32.0), y(top), at(w_box - 32.0), y(top + ROW_H - 4.0)), brush);
            // Remove, while the row is hovered. Listed first, so it wins over the row.
            let x = w_box - 15.0;
            let xr = rect(at(x - 13.0), y(top), at(w_box), y(top + ROW_H - 4.0));
            if hot > 0.01 {
                set(0xFFFFFF, hot * (0.5 + 0.5 * self.hot(&remove)));
                self.gfx.icon(t, Icon::Close, at(x), y(mid), y(11.0), brush);
            }
            hits.push((xr, remove));
            hits.push((r, pick));
        }
        hits
    }
}

#[cfg(test)]
#[path = "tests/clip.rs"]
mod tests;
