//! Notifications popping up in the notch, instead of in Windows' corner (banner.rs has them). It
//! grows to hold one: who it's from, what it says, its buttons, and a box to answer in. Under
//! the pointer it shows all of a long message and stays as long as you like. While the card is
//! open only a call or a reminder is on it; the rest waits on its tab (notes_view.rs). Unless Settings says otherwise it's only a line in the notch at
//! first: the app, who it's from and as much of the message as fits; the rest comes when the
//! pointer rests on it. A call is large at once. In the new look only.

use super::*;
use banner::{Press, Toast, Tone};

pub(crate) const POP_TIMER: usize = 17;
/// The pointer has rested on a small one.
pub(crate) const REST_TIMER: usize = 25;
/// The pointer is on one: see that Windows' own stays up too.
pub(crate) const KEEP_TIMER: usize = 30;
const KEEP_MS: u32 = 250;
/// Windows' own goes after some 6 s, and 10 s after it was last pointed at. So it is at once, and then
/// every so often; a little later over a button, as a click in that moment is one on all of it.
const KEEP: [Duration; 2] = [Duration::from_millis(4000), Duration::from_millis(5200)];
/// But not for ever: a pointer that was left there would keep the PC from going to sleep.
const KEPT_MOST: u32 = 15;
/// A small one is as wide as what it says, within these; on a left or right edge, so large.
const SMALL_W: (f32, f32) = (CLOSED.0, 380.0);
pub(crate) const SIDE_SMALL: (f32, f32) = (220.0, 48.0);
/// The row for it on the open card.
const ROW_H: f32 = 36.0;
/// Its icon, and where its words begin.
const ICON: f32 = 18.0;
const LINE_X: f32 = 14.0 + ICON + 8.0;
/// Closed, the notch is this wide with one in it; on a left or right edge, this wide.
const WIDE: f32 = 408.0;
const SIDE_WIDE: f32 = 320.0;
/// Around it, and between its picture and the words.
const IN: f32 = head::PAD;
const FACE: f32 = 44.0;
const TEXT_X: f32 = FACE + 12.0;
/// Its lines: the app, the title, and each of the message.
const APP_H: f32 = 15.0;
const TITLE_H: f32 = 20.0;
const LINE_H: f32 = 16.0;
/// So many of the message, and under the pointer.
const LINES: usize = 2;
const MOST_LINES: usize = 8;
const BUTTON_H: f32 = 34.0;
const PROGRESS_H: f32 = 14.0;
/// The next one waits until this one has been up so long.
const EACH: Duration = Duration::from_millis(2600);
/// Windows' own is up a little longer than this. One that's gone sooner (its app took it back)
/// is still there long enough to read.
const LEAST: Duration = Duration::from_millis(3500);
/// Windows' own would be gone by then, had we not kept it.
const OWN: Duration = Duration::from_millis(6400);
/// After the pointer leaves one that Windows has put away already, or would have.
const AFTER: Duration = Duration::from_millis(900);

/// The one showing.
pub(crate) struct Pop {
    now: Toast,
    /// The message in lines, for the width it has.
    lines: Vec<String>,
    lines_for: f32,
    /// How wide it is as a line.
    small_w: f32,
    /// False once it's on its way out: it's still drawn.
    pub(crate) on: bool,
    /// Windows has it up as well.
    live: bool,
    since: Instant,
    /// The pointer is on it.
    held: bool,
    /// When Windows' own was last pointed at, and how often.
    kept: (Option<Instant>, u32),
    /// What you're answering, and whether the keyboard is ours for that.
    words: field::Field,
    pub(crate) typing: bool,
    /// The window you were in before.
    before: isize,
}

impl Pop {
    fn new(now: Toast) -> Pop {
        Pop { now, lines: Vec::new(), lines_for: 0.0, small_w: SMALL_W.0, on: true, live: true, since: Instant::now(), held: false, kept: (None, 0), words: Default::default(), typing: false, before: 0 }
    }

    /// The window you were in before you began to answer it.
    pub(crate) fn typed_from(&self) -> Option<isize> {
        self.typing.then_some(self.before)
    }

    /// Only a line, as long as nobody wants more of it. A call has to be answered: never.
    fn small(&self) -> bool {
        !self.held && !self.typing && (!self.now.stays || self.now.sign.is_some())
    }

    /// The pointer left it. It isn't up for longer only because we kept Windows' own.
    fn left(&mut self) {
        self.live &= self.now.stays || self.since.elapsed() < OWN;
        if !self.live {
            self.since = Instant::now() - LEAST + AFTER;
        }
    }

    /// Its message on one line; for a download, how far it is.
    fn line(&self) -> String {
        match &self.now.progress {
            Some((_, words)) if !words.is_empty() => words.clone(),
            _ => self.now.text.split_whitespace().collect::<Vec<_>>().join(" "),
        }
    }

    fn shown(&self) -> usize {
        self.lines.len().min(if self.held || self.typing { MOST_LINES } else { LINES })
    }

    /// The buttons in their row: not the one that sends what's in the box, which is beside that.
    fn row(&self) -> impl Iterator<Item = (usize, &Press)> {
        let sends = self.now.reply.as_ref().and(self.now.sends);
        self.now.buttons.iter().enumerate().filter(move |(i, b)| Some(*i) != sends && !b.label.is_empty())
    }

    /// How tall what's in it is.
    fn height(&self) -> f32 {
        let words = APP_H + TITLE_H + self.shown() as f32 * LINE_H;
        let more = |there: bool, h: f32| if there { h } else { 0.0 };
        words.max(FACE) + more(self.now.progress.is_some(), PROGRESS_H) + more(self.now.reply.is_some(), 10.0 + BUTTON_H) + more(self.row().next().is_some(), if self.now.reply.is_some() { head::GAP } else { 10.0 } + BUTTON_H)
    }
}

/// Is it time to point at Windows' own again? Never in the middle of a click.
fn due(since: Option<Duration>, on_button: bool, pressed: bool) -> bool {
    !pressed && since.is_none_or(|s| s >= KEEP[on_button as usize])
}

/// `text` in lines that `fits` says fit, at most `most`: the last takes what's left, for the
/// drawing to cut.
fn lines(text: &str, most: usize, fits: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let (mut start, mut end) = (0, 0);
        for word in part.split_whitespace() {
            let at = word.as_ptr() as usize - part.as_ptr() as usize;
            if end > start && !fits(&part[start..at + word.len()]) {
                if out.len() + 1 >= most {
                    break;
                }
                out.push(part[start..end].to_string());
                start = at;
            }
            end = at + word.len();
        }
        if out.len() + 1 >= most {
            out.push(part[start..].to_string());
            break;
        }
        out.push(part[start..end].to_string());
    }
    out
}

impl App {
    /// Take over Windows' pop-ups, or give them back: while the notch can show them, and Settings >
    /// General > Replace Windows pop-ups is on.
    pub(crate) unsafe fn update_banner(&mut self) {
        let on = self.fancy() && self.prefs.has(Part::Notes);
        if on && self.banner.is_none() {
            dock::keep_guard();
            self.banner = Some(banner::Banner::start(self.hwnd));
        }
        if let Some(banner) = &self.banner {
            banner.hide(on);
        }
        if !on || self.fullscreen {
            // Over a film, without game mode, Windows' own go on. Over a game they go: they're in the list, and one that's
            // still up after it comes again, like a call.
            let film = on && !self.quiet();
            if !film {
                self.known.clear();
                self.waiting.retain(|w| w.sign.is_some()); // ours don't come from Windows
            }
            if self.fullscreen || self.pop_own().is_none() {
                if let Some(pop) = self.pop.as_ref().filter(|p| p.on && (film || p.now.sign.is_some())) {
                    self.waiting.insert(0, pop.now.clone());
                }
                self.end_pop();
            }
            if film && self.up_next().is_some() {
                self.peek(true);
            }
        }
        if !self.fullscreen {
            self.todo_tick();
            self.on_toasts(); // a call that came during a game is still there
            self.next_pop();
        }
    }

    /// Which of those waiting is next: Windows' own first. Ours wait until a film is over.
    pub(crate) fn up_next(&self) -> Option<usize> {
        let theirs = self.waiting.iter().position(|w| w.sign.is_none());
        theirs.or_else(|| (!self.covered_whole() && !self.waiting.is_empty()).then_some(0))
    }

    /// The number of the one showing, if it's one of ours.
    pub(crate) fn pop_own(&self) -> Option<u32> {
        self.pop.as_ref().filter(|p| p.on && p.now.sign.is_some()).map(|p| p.now.id)
    }

    /// One is up, in the closed notch or on the open card.
    pub(crate) fn popping(&self) -> bool {
        self.pop.as_ref().is_some_and(|p| p.on)
    }

    /// ...in the closed notch, where the pointer is on it and doesn't open the card.
    pub(crate) fn pop_closed(&self) -> bool {
        !self.hovered && self.popping() && self.hud == Some(Hud::Toast)
    }

    /// Something popped up, changed or went.
    pub(crate) unsafe fn on_toasts(&mut self) {
        let Some(up) = self.banner.as_ref().map(|b| b.up()) else { return };
        self.notes.look(); // the list has it, or no longer
        if !self.fancy() || !self.prefs.has(Part::Notes) {
            return; // Windows shows them
        }
        if self.covered_whole() && self.quiet() {
            return; // nothing over a game, nor in game mode: they're in the list
        }
        let mut gone = false;
        if let Some(pop) = self.pop.as_mut().filter(|p| p.on && p.now.sign.is_none()) {
            match up.iter().find(|t| t.id == pop.now.id) {
                Some(new) if *new != pop.now => {
                    pop.now = new.clone();
                    pop.lines_for = 0.0;
                }
                Some(_) => {}
                None => gone = std::mem::replace(&mut pop.live, false),
            }
            if gone && pop.now.stays {
                pop.since -= LEAST; // answered elsewhere, or they hung up
            }
        }
        self.waiting.retain(|w| w.sign.is_some() || up.iter().any(|t| t.id == w.id) || !w.stays);
        self.known.retain(|id| up.iter().any(|t| t.id == *id));
        for new in up.into_iter().rev() {
            if !self.known.contains(&new.id) {
                self.known.push(new.id);
                self.waiting.push(new);
                self.peek(true); // over a film the notch comes out for it
            }
        }
        self.next_pop();
    }

    /// Show the next one if there is one and this one has had its time; else see to it that this
    /// one goes when it should.
    pub(crate) unsafe fn next_pop(&mut self) {
        let _ = KillTimer(Some(self.hwnd), POP_TIMER);
        if self.fullscreen {
            return; // they wait
        }
        if let Some(pop) = self.pop.as_ref().filter(|p| p.on) {
            if pop.held || pop.typing {
                return;
            }
            // One of ours makes room for Windows' and comes back after it.
            let aside = pop.now.sign.is_some() && self.waiting.iter().any(|w| w.sign.is_none());
            let least = if !pop.live { LEAST } else if aside || self.up_next().is_some() && !pop.now.stays { EACH } else { return self.settle_pop() };
            let left = least.saturating_sub(pop.since.elapsed());
            if !left.is_zero() {
                SetTimer(Some(self.hwnd), POP_TIMER, left.as_millis() as u32 + 1, None);
                return self.settle_pop();
            }
            if aside {
                self.waiting.push(pop.now.clone());
            }
        }
        let Some(first) = self.up_next() else { return self.end_pop() };
        self.pop = Some(Pop::new(self.waiting.remove(first)));
        self.settle_pop();
        if self.up_next().is_some() {
            SetTimer(Some(self.hwnd), POP_TIMER, EACH.as_millis() as u32, None);
        }
    }

    /// Give it its room, in the closed notch or on the open card.
    pub(crate) unsafe fn settle_pop(&mut self) {
        if !self.popping() {
            return;
        }
        self.keep_pop();
        let w = self.pop_w();
        if let Some(pop) = &mut self.pop {
            if pop.lines_for != w {
                let room = (w - TEXT_X - 26.0 - if pop.now.image.is_some() { FACE + 10.0 } else { 0.0 }) * self.dpi_scale;
                let (gfx, font) = (&self.gfx, &self.gfx.fonts.bubble_text);
                pop.lines = lines(&pop.now.text, MOST_LINES, |l| gfx.measure(l, font) <= room);
                pop.lines_for = w;
            }
            let (gfx, font) = (&self.gfx, &self.gfx.fonts.closed_song);
            let words = (gfx.measure(&pop.now.title, font) + gfx.measure(&pop.line(), font)) / self.dpi_scale;
            pop.small_w = (LINE_X + words + 6.0 + 18.0).clamp(SMALL_W.0, SMALL_W.1).ceil();
        }
        if self.hovered {
            self.set_expanded(true);
        } else {
            self.show_hud(Hud::Toast);
            self.set_bar_mode(false); // so it can be clicked
        }
        self.redraw();
    }

    /// Away with it.
    pub(crate) unsafe fn end_pop(&mut self) {
        let Some(pop) = self.pop.as_mut().filter(|p| p.on) else { return };
        pop.on = false;
        let (typing, before) = (std::mem::take(&mut pop.typing), pop.before);
        if typing {
            self.release_keyboard();
            let _ = SetForegroundWindow(HWND(before as *mut _));
        }
        if !self.hovered {
            self.hits.clear();
            self.set_hover_action(None);
            self.set_pointer(None);
        }
        if self.hud == Some(Hud::Toast) {
            self.hide_hud();
        } else {
            self.set_expanded(self.hovered);
        }
        if !self.hovered {
            self.set_bar_mode(self.covered);
        }
        if !self.fullscreen && self.up_next().is_some() {
            SetTimer(Some(self.hwnd), POP_TIMER, 350, None); // the next one
        }
    }

    /// The pointer moved on one in the closed notch (None: it left).
    pub(crate) unsafe fn point_pop(&mut self, at: Option<(f32, f32)>) {
        if self.pop_small() {
            // Not at once: the pointer may only be on its way past.
            match at {
                Some(_) if self.pointer.is_none() => drop(SetTimer(Some(self.hwnd), REST_TIMER, self.prefs.hover_ms, None)),
                Some(_) => {}
                None => drop(KillTimer(Some(self.hwnd), REST_TIMER)),
            }
            match at {
                Some((x, y)) => self.on_mouse_move(x, y),
                None => {
                    self.set_pointer(None);
                    self.set_hover_action(None);
                }
            }
            return;
        }
        let Some(pop) = &mut self.pop else { return };
        let held = at.is_some();
        if std::mem::replace(&mut pop.held, held) != held {
            if !held {
                pop.left();
            }
            self.settle_pop(); // it opens up to the whole message, or folds again
            self.next_pop();
        }
        match at {
            Some((x, y)) => self.on_mouse_move(x, y),
            None => {
                self.set_pointer(None);
                self.set_hover_action(None);
            }
        }
    }

    /// It shows as a line now.
    fn pop_small(&self) -> bool {
        !self.prefs.notes_large && self.pop.as_ref().is_some_and(Pop::small)
    }

    /// The pointer has rested on the line in the closed notch: all of it.
    pub(crate) unsafe fn open_pop(&mut self) {
        if self.pop_closed() && self.pop_small() && self.pointer.is_some() {
            if let Some(pop) = &mut self.pop {
                pop.held = true;
            }
            self.settle_pop();
            self.next_pop();
        }
    }

    /// The same on the open card, where the pointer only has to be on its row.
    pub(crate) unsafe fn hold_pop(&mut self) {
        if !self.hovered || self.prefs.notes_large {
            return;
        }
        let on = matches!(self.hover_action, Some(Action::Toast | Action::ToastButton(_) | Action::ToastSend | Action::ToastField | Action::ToastClose));
        if let Some(pop) = self.pop.as_mut().filter(|p| p.on && p.held != on) {
            pop.held = on;
            if !on {
                pop.left();
            }
            self.settle_pop();
            self.next_pop();
        }
    }

    /// Its buttons.
    pub(crate) unsafe fn on_pop(&mut self, action: &Action) {
        let Some(pop) = self.pop.as_mut().filter(|p| p.on) else { return };
        let id = pop.now.id;
        if pop.now.sign.is_some() {
            pop.held = false;
            return self.on_reminder(id, action);
        }
        let now = pop.now.clone();
        let press = |button: Option<usize>, words: String| {
            if let Some(banner) = &self.banner {
                banner.press(&now, button, words);
            }
        };
        match action {
            Action::Toast => press(None, String::new()),
            Action::ToastButton(i) => press(Some(*i), pop.words.text.trim().to_string()),
            Action::ToastSend => {
                if pop.words.blank() {
                    return;
                }
                press(pop.now.sends, pop.words.text.trim().to_string());
            }
            Action::ToastField => {
                if !pop.typing {
                    pop.typing = true;
                    pop.before = GetForegroundWindow().0 as isize;
                    self.take_keyboard();
                    self.settle_pop();
                }
                return;
            }
            _ => {
                if let Some(banner) = &self.banner {
                    banner.dismiss(id);
                }
            }
        }
        if let Some(pop) = &mut self.pop {
            pop.held = false;
        }
        self.end_pop();
    }

    /// A key typed in its box.
    pub(crate) unsafe fn type_pop(&mut self, ch: u32) {
        let hwnd = self.hwnd;
        let Some(pop) = self.pop.as_mut().filter(|p| p.on && p.typing) else { return };
        match pop.words.key(ch, || clip::clipboard_text(hwnd)) {
            field::Typed::Enter => return self.on_pop(&Action::ToastSend),
            field::Typed::Escape => return self.blur_pop(true),
            _ => {}
        }
        self.caret_on = true;
        self.redraw();
    }

    /// The box let go of the keyboard. `back`: to the window you were in.
    pub(crate) unsafe fn blur_pop(&mut self, back: bool) {
        let Some(pop) = self.pop.as_mut().filter(|p| p.typing) else { return };
        pop.typing = false;
        let before = pop.before;
        self.release_keyboard();
        if back {
            let _ = SetForegroundWindow(HWND(before as *mut _));
        }
        self.settle_pop();
        self.next_pop();
    }

    /// While the pointer is on it, or you're answering it: a click has to reach its app, and most
    /// only hear of one on Windows' own (banner.rs, `touch`).
    pub(crate) unsafe fn keep_pop(&mut self) {
        let _ = KillTimer(Some(self.hwnd), KEEP_TIMER);
        let on_button = matches!(self.hover_action, Some(Action::ToastButton(_) | Action::ToastSend | Action::ToastClose));
        let Some(pop) = self.pop.as_mut().filter(|p| p.on && p.live && (p.held || p.typing) && !p.now.stays && p.now.sign.is_none() && p.kept.1 < KEPT_MOST) else { return };
        if due(pop.kept.0.map(|t| t.elapsed()), on_button, GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0) {
            pop.kept = (Some(Instant::now()), pop.kept.1 + 1);
            if let Some(banner) = &self.banner {
                banner.keep();
            }
        }
        SetTimer(Some(self.hwnd), KEEP_TIMER, KEEP_MS, None);
    }

    /// How wide what's in it is.
    fn pop_w(&self) -> f32 {
        if self.hovered { self.w_box() - 2.0 * 12.0 } else { (if self.prefs.edge.sideways() { SIDE_WIDE } else { WIDE }) - 2.0 * IN }
    }

    /// The closed notch's size with one in it.
    pub(crate) fn pop_size(&self) -> (f32, f32) {
        if self.pop_small() {
            // As tall as the closed notch is anyway.
            return if self.prefs.edge.sideways() { SIDE_SMALL } else { (self.line_w(), CLOSED.1) };
        }
        let h = self.pop.as_ref().map_or(FACE, Pop::height);
        (if self.prefs.edge.sideways() { SIDE_WIDE } else { WIDE }, h + 2.0 * IN + self.pop_inset())
    }

    /// How wide it is as a line. On the dock it has the notch's end of it.
    fn line_w(&self) -> f32 {
        if self.on_dock() { self.end_w() } else { self.pop.as_ref().map_or(SMALL_W.0, |p| p.small_w) }
    }

    /// A pill in the top bar begins this much lower.
    fn pop_inset(&self) -> f32 {
        if self.pill() && self.in_bar() { sizes::INSET } else { 0.0 }
    }

    /// How much taller the open card is for one.
    pub(crate) fn pop_row(&self) -> f32 {
        match &self.pop {
            // Only what has to be answered now: a call, a reminder. The rest is on its own tab, and here
            // for as long as it's up if the card is closed.
            Some(pop) if pop.on && pop.now.stays && self.hovered && self.staged() => {
                let row = if self.pop_small() { ROW_H } else { pop.height() + 2.0 * 12.0 } + head::GAP;
                // On a very tall page there's no room for it: it waits until the card closes.
                if self.page_h(self.page_kind()) + row > CANVAS_H - 8.0 { 0.0 } else { row }
            }
            _ => 0.0,
        }
    }

    /// In the closed notch.
    pub(crate) unsafe fn draw_pop_closed(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let s = self.dpi_scale;
        let w = self.pop_size().0;
        let (left, h) = (self.px_w as f32 / 2.0 - w / 2.0 * s, self.layout.1);
        // From the line to all of it, and back.
        let whole = self.fx_val(look::kept("pop whole"), if self.pop_small() { 0.0 } else { 1.0 }, if self.pop_small() { 0.0 } else { 1.0 }).clamp(0.0, 1.0);
        // One after the other: their words would lie over each other.
        let (line, all) = ((1.0 - whole / 0.35).clamp(0.0, 1.0), ((whole - 0.35) / 0.65).clamp(0.0, 1.0));
        let mut hits = Vec::new();
        if all > 0.01 {
            let (size, at) = (WIDE.max(w), self.px_w as f32 / 2.0);
            let x = if self.prefs.edge.sideways() { left } else { at - size / 2.0 * s };
            hits = self.draw_pop(t, brush, x + IN * s, (IN + self.pop_inset()) * s, alpha * all);
        }
        if self.pop_small() {
            hits.clear();
        }
        if line > 0.01 {
            let line_w = if self.prefs.edge.sideways() { SIDE_SMALL.0 } else { self.line_w() };
            let x = self.px_w as f32 / 2.0 - line_w / 2.0 * s;
            let tall = if self.prefs.edge.sideways() { SIDE_SMALL.1 } else { CLOSED.1 };
            self.draw_pop_line(t, brush, rect(x, 0.0, x + line_w * s, tall * s), alpha * line);
        }
        hits.push((rect(left, 0.0, left + w * s, h * s), Action::Toast));
        hits
    }

    /// As a box on the open card, at the end away from the tabs.
    pub(crate) unsafe fn draw_pop_open(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let (row, s) = (self.pop_row(), self.dpi_scale);
        if row <= 0.0 {
            return Vec::new();
        }
        let h = row - head::GAP;
        let top = if self.prefs.edge == Edge::Bottom { head::PAD } else { self.open_size().1 - head::PAD - h };
        let left = self.px_w as f32 / 2.0 - self.w_box() / 2.0 * s;
        let r = rect(left, top * s, left + self.w_box() * s, (top + h) * s);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.brush.SetOpacity((0.09 + 0.05 * self.hot(&Action::Toast)) * alpha);
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: head::TILE * s, radiusY: head::TILE * s }, brush);
        let mut hits = if self.pop_small() {
            self.draw_pop_line(t, brush, r, alpha);
            Vec::new()
        } else {
            self.draw_pop(t, brush, left + 12.0 * s, (top + 12.0) * s, alpha)
        };
        hits.push((r, Action::Toast));
        hits
    }

    /// As a line in `r`: the app's icon, who it's from, and as much of what it says as fits. On two
    /// lines where there's the room.
    unsafe fn draw_pop_line(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, r: D2D_RECT_F, alpha: f32) {
        let Some(pop) = &self.pop else { return };
        let (now, s) = (&pop.now, self.dpi_scale);
        let font = &self.gfx.fonts.closed_song;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a);
        };
        // Each comes up into its place as the one before goes.
        let new = self.fx_val(look::kept(("pop", now.id)), 1.0, 0.0).clamp(0.0, 1.0);
        let was = desk::shifted(t, (1.0 - new) * 12.0 * s);
        let alpha = alpha * new;
        let mid = (r.top + r.bottom) / 2.0;
        let icon = rect(r.left + 14.0 * s, mid - ICON / 2.0 * s, r.left + (14.0 + ICON) * s, mid + ICON / 2.0 * s);
        match now.sign {
            Some((sign, colour)) => {
                set(colour, alpha);
                self.gfx.icon(t, sign, (icon.left + icon.right) / 2.0, mid, 16.0 * s, brush);
            }
            None => self.draw_pic(t, brush, now.pic.as_deref().or(now.face.as_deref()), &now.app, icon, alpha),
        }
        let (left, mut right) = (r.left + LINE_X * s, r.right - 14.0 * s);
        if !self.waiting.is_empty() {
            let more = format!("+{}", self.waiting.len());
            set(0x98989F, alpha);
            self.gfx.text(t, &more, &self.gfx.fonts.time_right, rect(right - 30.0 * s, r.top, right, r.bottom), brush);
            right -= self.gfx.measure(&more, &self.gfx.fonts.time_right) + 8.0 * s;
        }
        let (title, line) = (if now.title.is_empty() { &now.app } else { &now.title }, pop.line());
        if r.bottom - r.top > 44.0 * s {
            set(0xFFFFFF, alpha);
            self.gfx.rich(t, title, font, rect(left, mid - 19.0 * s, right, mid - 1.0 * s), brush);
            set(0xA1A1AA, alpha);
            self.gfx.rich(t, &line, font, rect(left, mid + 0.0 * s, right, mid + 18.0 * s), brush);
        } else {
            // A long name leaves the message at least half.
            let name = self.gfx.measure(title, font) + 1.0;
            let name = if line.is_empty() { name } else { name.min((right - left) * 0.5) };
            set(0xFFFFFF, alpha);
            self.gfx.rich(t, title, font, rect(left, r.top, (left + name).min(right), r.bottom), brush);
            let from = left + name + 6.0 * s;
            if right - from > 16.0 * s {
                set(0xA1A1AA, alpha);
                self.gfx.rich(t, &line, font, rect(from, r.top, right, r.bottom), brush);
            }
        }
        t.SetTransform(&was);
    }

    /// Who a notification is from, with the app's icon in the corner; or that alone.
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_who(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, face: Option<&(std::sync::Arc<pics::Pic>, bool)>, app: Option<&pics::Pic>, name: &str, r: D2D_RECT_F, alpha: f32) {
        let Some((face, round)) = face else { return self.draw_pic(t, brush, app, name, r, alpha) };
        let px = (r.right - r.left).round();
        let Some(image) = self.image(t, face, px as u32) else { return };
        gfx::rounded_image(t, &image, r.left.round(), r.top.round(), px, px * if *round { 0.5 } else { 0.27 }, alpha);
        if app.is_some() {
            let (size, edge) = ((px * 0.41).round(), (px * 0.045).round().max(1.0));
            let (x, y) = ((r.right + px * 0.07 - size).round(), (r.bottom + px * 0.07 - size).round());
            self.brush.SetColor(&rgb(0x000000, 1.0));
            self.brush.SetOpacity(alpha);
            let ring = rect(x - edge, y - edge, x + size + edge, y + size + edge);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: ring, radiusX: size * 0.33, radiusY: size * 0.33 }, brush);
            self.draw_pic(t, brush, app, name, rect(x, y, x + size, y + size), alpha);
        }
    }

    /// What's in it, from a corner.
    unsafe fn draw_pop(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, x0: f32, y0: f32, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let Some(pop) = &self.pop else { return hits };
        let (now, s, w) = (&pop.now, self.dpi_scale, pop.lines_for);
        let fonts = &self.gfx.fonts;
        // Each comes up into its place as the one before goes.
        let new = self.fx_val(look::kept(("pop", now.id)), 1.0, 0.0).clamp(0.0, 1.0);
        let was = desk::shifted(t, (1.0 - new) * 12.0 * s);
        let alpha = alpha * new;
        let at = |x: f32, y: f32| (x0 + x * s, y0 + y * s);
        let place = |l: f32, top: f32, r: f32, b: f32| rect(at(l, 0.0).0, at(0.0, top).1, at(r, 0.0).0, at(0.0, b).1);
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let round = |r: D2D_RECT_F, by: f32| t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: by * s, radiusY: by * s }, brush);

        // Who it's from, with the app in the corner; or the app alone.
        let big = |pic: &pics::Pic, x: f32, y: f32, size: f32, by: f32| {
            let px = (size * s).round();
            if let Some(image) = self.image(t, pic, px as u32) {
                let (x, y) = at(x, y);
                gfx::rounded_image(t, &image, x.round(), y.round(), px, by * s, alpha);
            }
        };
        let whole = place(0.0, 0.0, FACE, FACE);
        let face = now.face.as_ref().map(|f| (f.clone(), now.round));
        // An icon alone is as large as it looks next to one with a face.
        let r = if face.is_some() { whole } else { place(3.0, 3.0, FACE - 3.0, FACE - 3.0) };
        if let Some((icon, colour)) = now.sign {
            let mid = at(FACE / 2.0, FACE / 2.0);
            set(colour, 0.2);
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: mid.0, Y: mid.1 }, radiusX: FACE / 2.0 * s, radiusY: FACE / 2.0 * s }, brush);
            set(colour, 1.0);
            self.gfx.icon(t, icon, mid.0, mid.1, 20.0 * s, brush);
        } else {
            self.draw_who(t, brush, face.as_ref(), now.pic.as_deref(), &now.app, r, alpha);
        }
        // A picture in it, on the right.
        let right = if let Some(image) = &now.image {
            big(image, w - FACE, 0.0, FACE, 12.0);
            w - FACE - 10.0
        } else {
            w
        };

        // The app; at the end how many are waiting, or a cross under the pointer.
        let close = Action::ToastClose;
        let on = self.hot(&Action::Toast).max(self.hot(&close)).max(self.fx_val(look::kept("pop held"), if pop.held { 1.0 } else { 0.0 }, 0.0));
        set(0x98989F, 1.0);
        self.gfx.text(t, &now.app, &fonts.tab, place(TEXT_X, 0.0, right - 26.0, APP_H), brush);
        if !self.waiting.is_empty() {
            set(0x98989F, 1.0 - on.min(1.0));
            self.gfx.text(t, &format!("+{}", self.waiting.len()), &fonts.time_right, place(right - 40.0, 0.0, right, APP_H), brush);
        }
        let mid = at(right - 9.0, 8.0);
        let outer = self.push_scale(t, self.give(&close), mid.0, mid.1);
        set(0xFFFFFF, (0.10 + 0.14 * self.hot(&close)) * on.min(1.0));
        t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: mid.0, Y: mid.1 }, radiusX: 10.0 * s, radiusY: 10.0 * s }, brush);
        set(0xFFFFFF, on.min(1.0));
        self.gfx.icon(t, Icon::Close, mid.0, mid.1, 9.0 * s, brush);
        t.SetTransform(&outer);
        hits.push((place(right - 24.0, -6.0, right + 6.0, 23.0), close));

        // What it says.
        let mut y = APP_H;
        set(0xFFFFFF, 1.0);
        self.gfx.rich(t, &now.title, &fonts.pill, place(TEXT_X, y, right, y + TITLE_H), brush);
        y += TITLE_H;
        for (i, line) in pop.lines.iter().take(pop.shown()).enumerate() {
            // The rest of a long one comes in line by line.
            let k = if i < LINES { 1.0 } else { self.fx_val(look::kept(("pop line", now.id, i)), 1.0, 0.0).clamp(0.0, 1.0) };
            set(0xD0D0D6, k);
            // The last one that fits says that there's more.
            let whole = if i + 1 == pop.shown() && pop.shown() < pop.lines.len() { format!("{line} {}", pop.lines[i + 1]) } else { line.clone() };
            self.gfx.rich(t, &whole, &fonts.bubble_text, place(TEXT_X, y, right, y + LINE_H), brush);
            y += LINE_H;
        }
        y = y.max(FACE);

        if let Some((part, words)) = &now.progress {
            let bar = |to: f32| place(TEXT_X, y + 6.0, TEXT_X + (w - TEXT_X) * to, y + 10.0);
            let words_w = if words.is_empty() { 0.0 } else { self.gfx.measure(words, &fonts.time) / s + 10.0 };
            set(0xFFFFFF, 0.16);
            round(place(TEXT_X + words_w, y + 6.0, w, y + 10.0), 2.0);
            set(0x98989F, 1.0);
            self.gfx.text(t, words, &fonts.time, place(TEXT_X, y, w, y + 16.0), brush);
            let part = self.fx_val(look::kept(("pop part", now.id)), part.unwrap_or(0.0), 0.0).clamp(0.0, 1.0);
            let full = bar(1.0);
            set(0xFFFFFF, 1.0);
            let from = full.left + words_w * s;
            round(rect(from, full.top, from + (full.right - from) * part, full.bottom), 2.0);
            y += PROGRESS_H;
        }

        // A box to answer in, its button at the end of it.
        if let Some(hint) = &now.reply {
            y += 10.0;
            let r = place(0.0, y, w, y + BUTTON_H);
            let (field, send) = (Action::ToastField, Action::ToastSend);
            set(0xFFFFFF, 0.09 + 0.05 * self.hot(&field) + if pop.typing { 0.05 } else { 0.0 });
            round(r, BUTTON_H / 2.0);
            self.draw_field(t, brush, rect(r.left + 14.0 * s, r.top, r.right - (BUTTON_H + 6.0) * s, r.bottom), &pop.words, if hint.is_empty() { "Reply" } else { hint }, pop.typing, alpha);
            let ready = self.fx_val(look::kept("pop ready"), if pop.words.blank() { 0.0 } else { 1.0 }, 0.0).clamp(0.0, 1.0);
            let c = Vector2 { X: r.right - BUTTON_H / 2.0 * s, Y: (r.top + r.bottom) / 2.0 };
            let outer = self.push_scale(t, self.give(&send), c.X, c.Y);
            set(look::mix(0x3A3A3C, WIFI_BLUE, ready), 0.4 + 0.6 * ready);
            t.FillEllipse(&D2D1_ELLIPSE { point: c, radiusX: 13.0 * s, radiusY: 13.0 * s }, brush);
            set(0xFFFFFF, 0.5 + 0.5 * ready);
            self.gfx.icon(t, Icon::Send, c.X, c.Y, 13.0 * s, brush);
            t.SetTransform(&outer);
            hits.push((rect(r.right - (BUTTON_H + 2.0) * s, r.top, r.right, r.bottom), send));
            hits.push((r, field));
            y += BUTTON_H;
        }

        // The other buttons, sharing the row.
        let row: Vec<(usize, &Press)> = pop.row().collect();
        if !row.is_empty() {
            y += if now.reply.is_some() { head::GAP } else { 10.0 };
            let each = (w - head::GAP * (row.len() - 1) as f32) / row.len() as f32;
            for (k, (i, button)) in row.into_iter().enumerate() {
                let action = Action::ToastButton(i);
                let x = k as f32 * (each + head::GAP);
                let r = place(x, y, x + each, y + BUTTON_H);
                let hot = self.hot(&action);
                let outer = self.push_scale(t, 1.0 + (self.give(&action) - 1.0) * 0.5, (r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
                match button.tone {
                    Tone::Plain => set(0xFFFFFF, 0.10 + 0.09 * hot),
                    Tone::Good => set(CAMERA_GREEN, 0.85 + 0.15 * hot),
                    Tone::Bad => set(DAY_RED, 0.85 + 0.15 * hot),
                }
                round(r, BUTTON_H / 2.0);
                set(0xFFFFFF, 1.0);
                self.centred_text(&button.label, &fonts.tab_active, r.left + 8.0 * s, r.right - 8.0 * s, r.top, r.bottom, t, brush);
                t.SetTransform(&outer);
                hits.push((r, action));
            }
        }
        t.SetTransform(&was);
        hits
    }
}

#[cfg(test)]
#[path = "tests/toast.rs"]
mod tests;
