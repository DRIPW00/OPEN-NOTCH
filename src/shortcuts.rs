//! Shortcut keys: what each does, and going about the open card with the keyboard. keys.rs
//! catches them; Settings > General switches them off one by one. In the new look only.

use super::*;
use field::Focus;

/// (its name and what it does, for Settings), in the order of keys::COMBOS.
pub(crate) const SHORTCUTS: [(&str, &str); 7] = [
    ("Windows + Alt + Space", "Open the notch; the arrow keys go about it, Enter presses, Esc closes"),
    ("Windows + Alt + T", "Add a task"),
    ("Windows + Alt + C", "Copy text from the screen"),
    ("Windows + Alt + P", "Pick a colour from the screen"),
    ("Windows + Alt + M", "Microphone on or off"),
    ("Windows + V", "The Clipboard page, in place of Windows' list: Enter pastes"),
    ("Windows + Alt + L", "Lock with the live lock screen"),
];
/// Holding an arrow on a slider goes this far each time.
const STEP: f32 = 0.02;

impl App {
    /// Which of them keys.rs takes now: bit by bit.
    pub(crate) fn shortcuts_on(&self) -> u32 {
        if !self.fancy() {
            return 0;
        }
        let clips = !self.prefs.hidden.contains(&Page::Clipboard);
        (0..SHORTCUTS.len()).filter(|i| !self.prefs.keys_off.contains(i) && (*i != 5 || clips)).fold(0, |all, i| all | 1 << i)
    }

    pub(crate) unsafe fn on_shortcut(&mut self, which: usize) {
        match which {
            0 if self.focus.is_some() => self.leave_box(true),
            0 => self.open_by_key(None, Focus::Card),
            1 if self.prefs.hidden.contains(&Page::Todo) => self.show_reply(Icon::Todo, 0x8E8E93, "To-do is switched off in Settings".into(), "Off"),
            1 => self.open_by_key(Some(Page::Todo), Focus::Task),
            2 => self.start_grab(grab::What::Text),
            3 => self.start_grab(grab::What::Colour),
            4 => {
                self.switch_mic();
                let (icon, colour, said) = if self.sound.mic_muted { (Icon::MicOff, DAY_RED, "Microphone off") } else { (Icon::Mic, CAMERA_GREEN, "Microphone on") };
                self.show_reply(icon, colour, said.into(), if self.sound.mic_muted { "Off" } else { "On" });
                self.redraw();
            }
            5 if !self.pages().contains(&Page::Clipboard) => self.show_reply(Icon::Clip, 0x8E8E93, "Nothing copied yet".into(), "Empty"),
            5 => {
                self.open_by_key(Some(Page::Clipboard), Focus::Find);
                self.clip_paste = self.focus.is_some();
                self.ring_moved();
            }
            6 => {
                if self.prefs.wall.saver {
                    screensaver::trigger_now(true);
                } else {
                    let _ = windows::Win32::System::Shutdown::LockWorkStation();
                }
            }
            _ => {}
        }
    }

    /// Open the card and give it the keyboard.
    unsafe fn open_by_key(&mut self, page: Option<Page>, focus: Focus) {
        if self.covered_whole() {
            self.come_over();
        }
        if self.fullscreen {
            return;
        }
        // The window you were in gets the keyboard back first: that's where it returns to.
        self.close_start(true);
        self.close_menu(true);
        match page {
            Some(page) => self.show_page(page),
            None if !self.hovered => {
                self.open_card();
                self.track_leave();
            }
            None => {}
        }
        keys::nudge(); // so Windows lets us have the keyboard
        self.focus_on(focus);
    }

    /// Let go of the keyboard. `close`: the card closes too unless it's pinned, also under a resting
    /// pointer: the mirror would leave the camera on.
    pub(crate) unsafe fn leave_box(&mut self, close: bool) {
        self.unfocus(true);
        self.key_at = None;
        self.set_hover_action(None);
        if close && self.hovered && !self.pinned {
            self.close_card();
        }
        self.redraw();
    }

    /// A letter while the card has the keyboard and no box does.
    pub(crate) unsafe fn type_card(&mut self, ch: u32) {
        match ch {
            0x1B => self.leave_box(true),
            0x0D => {
                if let Some((action, r)) = self.key_place() {
                    self.act(action, (r.left + r.right) / 2.0);
                }
            }
            // Digits on the Timer page set it.
            0x30..=0x39 if self.page_kind() == Page::Timer && !self.timer.on() => {
                self.act(Action::TimerPart(60), 0.0);
                self.type_timer(ch);
            }
            0x20 if self.has_media() => self.act(Action::PlayPause, 0.0),
            _ => {}
        }
    }

    fn key_place(&self) -> Option<(Action, D2D_RECT_F)> {
        let at = self.key_at.as_ref()?;
        self.hits.iter().find(|(_, a)| a == at).map(|(r, a)| (a.clone(), *r))
    }

    /// The arrow keys: along a slider, to the next button, or to the next page.
    pub(crate) unsafe fn card_key(&mut self, key: VIRTUAL_KEY) {
        if let (VK_DELETE, Some(Focus::Find), "", Some(i)) = (key, self.focus, self.clip_find.text.as_str(), self.ring_chosen()) {
            return self.drop_clips(Some(i));
        }
        let (dx, dy) = match key {
            VK_LEFT => (-1, 0),
            VK_RIGHT => (1, 0),
            VK_UP => (0, -1),
            VK_DOWN => (0, 1),
            VK_TAB => (1, 0),
            _ => return,
        };
        let on_rings = self.page_kind() == Page::Clipboard && (self.focus == Some(Focus::Find) || matches!(self.key_at, Some(Action::Clip(_))));
        if on_rings && self.ring_step(dx, dy) {
            return;
        }
        match self.focus {
            Some(Focus::Card) => {}
            Some(Focus::Timer) => {
                if self.timer_key(dx, dy) {
                    return;
                }
                self.focus = Some(Focus::Card); // on from its last wheel
            }
            // Down out of a box: about the page it's on.
            Some(Focus::Task) if dy > 0 => self.focus = Some(Focus::Card),
            _ => return,
        }
        if let Some((action, r)) = self.key_place() {
            let way = if matches!(action, Action::Volume { vertical: true, .. } | Action::Brightness { vertical: true, .. }) { -dy } else { dx };
            if matches!(action, Action::Volume { .. } | Action::Brightness { .. }) && way != 0 && key != VK_TAB {
                self.wheel_slider((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0, (way as f32 * 120.0 * STEP / 0.02) as i32);
                return;
            }
        }
        // Only what can be pressed, and not the tabs: left and right go there from anywhere.
        let there: Vec<(D2D_RECT_F, Action)> = self.hits.iter().filter(|(_, a)| a.clickable() && !matches!(a, Action::PageDot(_) | Action::PagePrev | Action::PageNext)).cloned().collect();
        let at: Vec<_> = there.iter().map(|(r, _)| (r.left, r.top, r.right - r.left, r.bottom - r.top)).collect();
        let on = self.key_at.as_ref().and_then(|a| there.iter().position(|(_, b)| a == b));
        let to = match on {
            None if dy > 0 && !at.is_empty() => Some((0..at.len()).min_by(|a, b| (at[*a].1 + at[*a].0 * 0.01).total_cmp(&(at[*b].1 + at[*b].0 * 0.01))).unwrap_or(0)),
            Some(on) => beside(&at, on, (dx, dy)),
            _ => None,
        };
        match to {
            Some(i) => {
                let action = there[i].1.clone();
                self.key_at = Some(action.clone());
                self.set_hover_action(Some(action));
                self.redraw();
            }
            None if dy < 0 => {
                self.key_at = None;
                self.set_hover_action(None);
                self.redraw();
            }
            None if dx != 0 => self.step_page(dx),
            None => {}
        }
    }
}

/// The nearest place that way from number `on`: (left, top, width, height) each.
fn beside(at: &[(f32, f32, f32, f32)], on: usize, (dx, dy): (i32, i32)) -> Option<usize> {
    let mid = |r: &(f32, f32, f32, f32)| (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
    let from = at[on];
    let score = |r: &(f32, f32, f32, f32)| {
        let ((x, y), (fx, fy)) = (mid(r), mid(&from));
        // How far that way, and how much to the side of it (nothing while they overlap).
        let (ahead, aside) = if dx != 0 { ((x - fx) * dx as f32, (y - fy).abs()) } else { ((y - fy) * dy as f32, (r.0 - (from.0 + from.2)).max(from.0 - (r.0 + r.2)).max(0.0) + (r.0 - from.0).abs() * 0.05) };
        let reach = if dx != 0 { from.3.max(r.3) * 0.6 } else { f32::MAX };
        (ahead > 1.0 && aside <= reach).then_some(ahead + aside * 3.0)
    };
    (0..at.len()).filter(|i| *i != on).filter_map(|i| Some((i, score(&at[i])?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|b| b.0)
}

#[cfg(test)]
#[path = "tests/shortcuts.rs"]
mod tests;
