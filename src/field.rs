//! A box you type in: what's in it, what a key does to it, and how it looks. Tasks, the search on
//! the Clipboard page, answers to notifications and your city in Settings are all one of these.

use super::*;

#[derive(Default, Clone)]
pub(crate) struct Field {
    pub(crate) text: String,
    /// The first half of a character that comes in two.
    half: u32,
}

/// What a key meant.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Typed {
    Nothing,
    Changed,
    Enter,
    Escape,
}

/// So many characters fit in one.
const MOST: usize = 500;

impl Field {
    /// A WM_CHAR. `paste`: what's on the clipboard.
    pub(crate) fn key(&mut self, ch: u32, paste: impl FnOnce() -> Option<String>) -> Typed {
        let before = self.text.len();
        match ch {
            0x08 => drop(self.text.pop()),
            0x7F => {
                // Ctrl+Backspace: a word.
                let kept = self.text.trim_end();
                self.text.truncate(kept.char_indices().rev().find(|c| c.1.is_whitespace()).map_or(0, |(i, c)| i + c.len_utf8()));
            }
            0x0D => return Typed::Enter,
            0x1B => return Typed::Escape,
            0x16 => self.text.extend(paste().iter().flat_map(|t| t.trim().chars()).map(|c| if c.is_control() { ' ' } else { c })),
            0xD800..=0xDBFF => self.half = ch - 0xD800,
            0xDC00..=0xDFFF => self.text.extend(char::from_u32(0x10000 + (std::mem::take(&mut self.half) << 10) + ch - 0xDC00)),
            c if c >= 0x20 => self.text.extend(char::from_u32(c)),
            _ => {}
        }
        if let Some((end, _)) = self.text.char_indices().nth(MOST) {
            self.text.truncate(end);
        }
        if self.text.len() == before { Typed::Nothing } else { Typed::Changed }
    }

    pub(crate) fn clear(&mut self) {
        *self = Field::default();
    }

    pub(crate) fn blank(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// What has the keyboard while the notch has it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Focus {
    /// The card itself: arrow keys go about it.
    Card,
    /// To-do's box, the Clipboard page's.
    Task,
    Find,
    /// The time on the Timer page.
    Timer,
}

impl App {
    /// The words in a box and the caret after them, or `hint` while it's empty.
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_field(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, r: D2D_RECT_F, field: &Field, hint: &str, typing: bool, alpha: f32) {
        self.draw_box(t, brush, r, field, hint, typing.then_some(self.caret_on), alpha);
    }

    /// The same; `caret`: None while it hasn't the keyboard, else whether it's to be seen.
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_box(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, r: D2D_RECT_F, field: &Field, hint: &str, caret: Option<bool>, alpha: f32) {
        let s = self.dpi_scale;
        let font = &self.gfx.fonts.bubble_text;
        let set = |hex: u32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(alpha);
        };
        let wide = self.gfx.measure(&field.text, font);
        // A long text shows its end.
        let over = (wide - (r.right - r.left) + 3.0 * s).max(0.0);
        t.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_ALIASED);
        if field.text.is_empty() {
            set(0x98989F);
            self.gfx.text(t, hint, font, rect(r.left + if caret.is_some() { 4.0 * s } else { 0.0 }, r.top, r.right, r.bottom), brush);
        } else {
            set(0xFFFFFF);
            self.gfx.rich(t, &field.text, font, rect(r.left - over, r.top, r.left - over + wide + 4.0 * s, r.bottom), brush);
        }
        if caret == Some(true) {
            set(0xFFFFFF);
            let (x, mid) = (r.left + wide - over + s, (r.top + r.bottom) / 2.0);
            t.FillRectangle(&rect(x, mid - 8.0 * s, x + 1.5 * s, mid + 8.0 * s), brush);
        }
        t.PopAxisAlignedClip();
    }

    /// Give the keyboard to the card, or to a box on it.
    pub(crate) unsafe fn focus_on(&mut self, what: Focus) {
        if self.focus.is_none() {
            // A password or a reply being typed lets go of it first.
            let before = self.pop.as_ref().and_then(|p| p.typed_from());
            self.blur_password();
            self.blur_pop(false);
            self.focus_from = before.unwrap_or(GetForegroundWindow().0 as isize);
            self.take_keyboard();
        }
        self.focus = Some(what);
        self.caret_on = true;
        self.redraw();
    }

    /// Let go of it. `back`: to the window you were in.
    pub(crate) unsafe fn unfocus(&mut self, back: bool) {
        if self.focus.take().is_none() {
            return;
        }
        self.release_keyboard();
        if back {
            let _ = SetForegroundWindow(HWND(self.focus_from as *mut _));
        }
    }
}

#[cfg(test)]
#[path = "tests/field.rs"]
mod tests;
