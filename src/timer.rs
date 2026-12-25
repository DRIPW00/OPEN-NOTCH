//! The timer: a page to set it on, to the second (type it, or turn the wheel over it), what's left
//! of it on the closed notch while it runs, and a sound and a word when it's over. In the new look
//! only.

use super::*;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};

pub(crate) const TIMER_TIMER: usize = 16;
pub(crate) const SIDE_TIMER_H: f32 = 268.0;
/// The closed notch is this much wider while it runs.
pub(crate) const CHIP_W: f32 = 56.0;
/// Minutes to choose from.
const CHOICES: [u32; 6] = [1, 3, 5, 10, 25, 60];
const MINUTE: Duration = Duration::from_secs(60);
const MOST: Duration = Duration::from_secs(9 * 3600 + 59 * 60 + 59);
pub(crate) const COLOUR: u32 = 0xFF9F0A;

#[derive(Clone, Copy, PartialEq, Debug)]
enum How {
    Off,
    /// Until then.
    Runs(Instant),
    /// With this much left.
    Paused(Duration),
}

#[derive(Debug)]
pub(crate) struct Timer {
    /// What it was set to last.
    whole: Duration,
    how: How,
    /// The digits typed so far, while its time has the keyboard: they fill it from the right.
    typed: String,
}

/// "130" is 1:30, "90" a minute and a half, "10000" an hour.
fn typed_time(digits: &str) -> Duration {
    let n: u64 = digits.parse().unwrap_or(0);
    Duration::from_secs(n / 10_000 * 3600 + n / 100 % 100 * 60 + n % 100).min(MOST)
}

/// The digits as they fill it: "0:01", "1:30", "1:00:00".
fn typed_words(digits: &str) -> String {
    let n: u64 = digits.parse().unwrap_or(0);
    let (h, m, s) = (n / 10_000, n / 100 % 100, n % 100);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

impl Timer {
    /// `secs`: what it was set to last time.
    pub(crate) fn new(secs: u32) -> Timer {
        Timer { whole: Duration::from_secs(secs as u64), how: How::Off, typed: String::new() }
    }

    /// So many seconds more or less, while it's off.
    fn turn(&mut self, by: i64) {
        let to = (self.whole.as_secs() as i64 + by).clamp(1, MOST.as_secs() as i64);
        self.whole = Duration::from_secs(to as u64);
    }

    /// Running, or paused.
    pub(crate) fn on(&self) -> bool {
        self.how != How::Off
    }

    fn runs(&self) -> bool {
        matches!(self.how, How::Runs(_))
    }

    fn left(&self, now: Instant) -> Duration {
        match self.how {
            How::Off => self.whole,
            How::Runs(end) => end.saturating_duration_since(now),
            How::Paused(left) => left,
        }
    }

    /// How much of it is left, 1 to 0.
    fn part(&self, now: Instant) -> f32 {
        (self.left(now).as_secs_f32() / self.whole.as_secs_f32().max(1.0)).clamp(0.0, 1.0)
    }

    fn start(&mut self, whole: Duration, now: Instant) {
        *self = Timer { whole, how: How::Runs(now + whole), typed: String::new() };
    }

    /// Start, pause or go on.
    fn toggle(&mut self, now: Instant) {
        self.how = match self.how {
            How::Off => How::Runs(now + self.whole),
            How::Runs(_) => How::Paused(self.left(now)),
            How::Paused(left) => How::Runs(now + left),
        };
    }

    fn more(&mut self, now: Instant) {
        let left = (self.left(now) + MINUTE).min(MOST);
        self.whole = self.whole.max(left);
        match &mut self.how {
            How::Off => {}
            How::Runs(end) => *end = now + left,
            How::Paused(was) => *was = left,
        }
    }

    /// It ran out: it's off again. True once.
    fn over(&mut self, now: Instant) -> bool {
        let over = matches!(self.how, How::Runs(end) if end <= now);
        if over {
            self.how = How::Off;
        }
        over
    }

    /// Until its words change, ms.
    fn next(&self, now: Instant) -> Option<u32> {
        self.runs().then(|| (self.left(now).as_millis() as u32).wrapping_sub(1) % 1000 + 1)
    }
}

/// "4:59", "1:00:00". A second that has begun counts, so it starts on what it was set to and ends
/// as it reaches nothing.
fn words(left: Duration) -> String {
    let secs = left.as_millis().div_ceil(1000) as u64;
    let (h, m, s) = (secs / 3600, secs / 60 % 60, secs % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

impl App {
    /// Its buttons.
    pub(crate) unsafe fn on_timer(&mut self, action: &Action) {
        let now = Instant::now();
        if matches!(action, Action::TimerPart(_)) {
            self.timer.typed.clear();
            return self.focus_on(field::Focus::Timer);
        }
        let typed = self.typed_timer();
        if self.focus == Some(field::Focus::Timer) {
            self.leave_box(false);
        }
        let fresh = matches!(action, Action::TimerSet(_)) || typed.is_some() || !self.timer.on();
        match action {
            Action::TimerSet(minutes) => self.timer.start(*minutes * MINUTE, now),
            Action::TimerToggle => match typed {
                Some(whole) => self.timer.start(whole, now),
                None => self.timer.toggle(now),
            },
            Action::TimerMore => self.timer.more(now),
            _ => self.timer.how = How::Off,
        }
        match action {
            Action::TimerMore => {} // only for this once
            Action::TimerSet(_) | Action::TimerToggle if fresh => self.keep_timer(),
            Action::TimerToggle => {}
            _ => self.timer.whole = Duration::from_secs(self.prefs.timer as u64),
        }
        self.timer_tick();
    }

    /// What's typed on it, if that's a time.
    fn typed_timer(&self) -> Option<Duration> {
        (self.focus == Some(field::Focus::Timer)).then(|| typed_time(&self.timer.typed)).filter(|t| !t.is_zero())
    }

    /// Next time it's set to the same.
    fn keep_timer(&mut self) {
        let secs = self.timer.whole.as_secs() as u32;
        if self.prefs.timer != secs {
            self.prefs.timer = secs;
            self.prefs.save();
        }
    }

    /// A key while its time has the keyboard. Enter starts it.
    pub(crate) unsafe fn type_timer(&mut self, ch: u32) {
        match ch {
            0x08 => drop(self.timer.typed.pop()),
            0x0D => {
                // Nothing typed: the time that's there.
                self.timer.start(self.typed_timer().unwrap_or(self.timer.whole), Instant::now());
                self.keep_timer();
                self.timer_tick();
                return self.leave_box(true);
            }
            0x1B => return self.leave_box(true),
            c => {
                if let Some(c) = char::from_u32(c).filter(|c| c.is_ascii_digit() && self.timer.typed.len() < 5 && (*c != '0' || !self.timer.typed.is_empty())) {
                    self.timer.typed.push(c);
                }
            }
        }
        self.caret_on = true;
        self.redraw();
    }

    /// The wheel over the hours, minutes or seconds of a timer that's off changes them.
    pub(crate) unsafe fn wheel_timer(&mut self, x: f32, y: f32, delta: i32) -> bool {
        let Some(Action::TimerPart(unit)) = self.action_at(x, y) else { return false };
        if self.focus == Some(field::Focus::Timer) {
            if let Some(typed) = self.typed_timer() {
                self.timer.whole = typed;
            }
            self.leave_box(false);
        }
        self.wheel += delta; // a touchpad's come in small pieces
        self.timer.turn((self.wheel / 120) as i64 * unit as i64);
        self.wheel %= 120;
        self.redraw();
        true
    }

    /// A second went by, or something about it changed.
    pub(crate) unsafe fn timer_tick(&mut self) {
        let now = Instant::now();
        if self.timer.over(now) {
            self.timer.whole = Duration::from_secs(self.prefs.timer as u64);
            let _ = PlaySoundW(w!("Notification.Looping.Alarm"), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT);
            self.show_note(Icon::Bell, COLOUR, "Time's up".to_string(), "Time's up");
        }
        match self.timer.next(now) {
            Some(ms) => drop(SetTimer(Some(self.hwnd), TIMER_TIMER, ms, None)),
            None => drop(KillTimer(Some(self.hwnd), TIMER_TIMER)),
        }
        self.redraw();
    }

    /// The closed notch's: a small ring and what's left, ending at `right`. How wide it is, px.
    pub(crate) unsafe fn draw_timer_chip(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, right: f32, mid: f32, alpha: f32) -> f32 {
        if !self.timer.on() || !self.fancy() {
            return 0.0;
        }
        let s = self.dpi_scale;
        let now = Instant::now();
        let text = words(self.timer.left(now));
        let font = &self.gfx.fonts.ring_value;
        let wide = self.rolling_width(&text, font); // all digits as wide: it doesn't shake
        let r = 6.0 * s;
        let alpha = alpha * if self.timer.runs() { 1.0 } else { 0.5 };
        let x = right - wide - 7.0 * s - r;
        let ink = |a: f32| {
            self.brush.SetColor(&rgb(COLOUR, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        ink(0.28);
        t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: mid }, radiusX: r, radiusY: r }, brush, 2.4 * s, None);
        ink(1.0);
        self.gfx.arc(t, x, mid, r, 2.4 * s, self.timer.part(now), brush);
        self.gfx.text(t, &text, font, rect(right - wide - 4.0 * s, mid - 10.0 * s, right + 4.0 * s, mid + 10.0 * s), brush);
        wide + 7.0 * s + 2.0 * r + 10.0 * s
    }

    /// The page: a ring around the button that starts and pauses it, what's left, and the times to
    /// choose from, or a minute more and an end to it.
    pub(crate) unsafe fn draw_timer(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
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
        let side = self.prefs.edge.sideways();
        let now = Instant::now();
        let (on, runs, left) = (self.timer.on(), self.timer.runs(), self.timer.left(now));
        let typing = !on && self.focus == Some(field::Focus::Timer);

        // The ring, and the button in it.
        self.stagger(t, 0);
        let (cx, cy, r) = if side { (w_box / 2.0, 50.0, 30.0) } else { (34.0, 54.0, 30.0) };
        let toggle = Action::TimerToggle;
        let hot = self.hot(&toggle);
        set(COLOUR, 0.2);
        t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(cx), Y: y(cy) }, radiusX: y(r), radiusY: y(r) }, brush, y(5.0), None);
        set(COLOUR, 1.0);
        self.gfx.arc(t, at(cx), y(cy), y(r), y(5.0 + hot), self.fx_fill(look::fx_id("timer"), self.timer.part(now)), brush);
        let outer = self.push_scale(t, self.give(&toggle), at(cx), y(cy));
        set(0xFFFFFF, 0.1 + 0.1 * hot);
        t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(cx), Y: y(cy) }, radiusX: y(20.0), radiusY: y(20.0) }, brush);
        set(0xFFFFFF, 1.0);
        self.gfx.icon(t, if runs { Icon::Pause } else { Icon::Play }, at(cx) + if runs { 0.0 } else { y(1.0) }, y(cy), y(16.0), brush);
        t.SetTransform(&outer);
        hits.push((rect(at(cx - r), y(cy - r), at(cx + r), y(cy + r)), toggle));

        // What's left, its digits rolling, and when that is.
        self.stagger(t, 1);
        let text = if typing && !self.timer.typed.is_empty() { typed_words(&self.timer.typed) } else { words(left) };
        let font = if side || text.len() > 5 { &fonts.clock_big } else { &fonts.clock_huge };
        let (top, bottom) = if side { (90.0, 126.0) } else { (24.0, 78.0) };
        let wide = self.rolling_width(&text, font) / s;
        let x = if side { (w_box - wide) / 2.0 } else { 86.0 };
        // Off, each part of it lights up under the pointer: the wheel changes that one.
        if !on {
            let mut from = x;
            let parts: Vec<&str> = text.split(':').collect();
            for (i, part) in parts.iter().enumerate() {
                let action = Action::TimerPart(60u32.pow((parts.len() - 1 - i) as u32));
                let w = self.rolling_width(part, font) / s;
                let r = rect(at(from - 3.0), y(top + if side { 2.0 } else { 5.0 }), at(from + w + 3.0), y(bottom - if side { 2.0 } else { 5.0 }));
                set(0xFFFFFF, if typing { 0.0 } else { 0.12 * self.hot(&action) });
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(8.0), radiusY: y(8.0) }, brush);
                hits.push((r, action));
                from += w + self.rolling_width(":", font) / s;
            }
        }
        // What's there before the first digit is what it stays if you type none.
        set(0xFFFFFF, if typing && self.timer.typed.is_empty() { 0.4 } else { 1.0 });
        let fade = if typing && self.timer.typed.is_empty() { 0.4 } else { 1.0 };
        self.draw_rolling(t, brush, "timer", &text, font, at(x), y(top), y(bottom), alpha * fade);
        if typing && self.caret_on {
            set(COLOUR, 1.0);
            let (cx, mid) = (at(x + wide + 3.0), y((top + bottom) / 2.0));
            let half = y(if side { 11.0 } else { 17.0 });
            t.FillRectangle(&rect(cx, mid - half, cx + y(2.0), mid + half), brush);
        }
        let under = match (runs, on) {
            (true, _) => format!("Ends at {}", sysinfo::time_in(left)),
            (_, true) => "Paused".to_string(),
            _ if typing => "Enter starts it".to_string(),
            _ if side => "Click it to type".to_string(),
            _ => "Click it to type, or scroll over it".to_string(),
        };
        set(0x98989F, 1.0);
        if side {
            let w = self.gfx.measure(&under, &fonts.time).min(w_box * s);
            self.gfx.text(t, &under, &fonts.time, rect(at(w_box / 2.0) - w / 2.0, y(126.0), at(w_box / 2.0) + w / 2.0 + 2.0, y(144.0)), brush);
        } else {
            self.gfx.text(t, &under, &fonts.date, rect(at(87.0), y(76.0), at(300.0), y(94.0)), brush);
        }

        let mut button = |i: usize, r: D2D_RECT_F, label: &str, action: Action| {
            self.stagger(t, 2 + i);
            let hot = self.hot(&action);
            let outer = self.push_scale(t, 1.0 + (self.give(&action) - 1.0) * 0.6, (r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
            set(0xFFFFFF, 0.09 + 0.1 * hot);
            let radius = (r.bottom - r.top) / 2.0;
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, brush);
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, label, &fonts.ring_value, r, brush);
            t.SetTransform(&outer);
            hits.push((r, action));
        };
        if on {
            let (w, h, gap) = (if side { (w_box - 8.0) / 2.0 } else { 88.0 }, 38.0, 8.0);
            let (x, top) = if side { (0.0, 168.0) } else { (w_box - 2.0 * w - gap, 35.0) };
            button(0, rect(at(x), y(top), at(x + w), y(top + h)), "+1 min", Action::TimerMore);
            button(1, rect(at(x + w + gap), y(top), at(x + 2.0 * w + gap), y(top + h)), "Stop", Action::TimerStop);
        } else {
            let (cols, w, h, gap) = if side { (3, 56.0, 34.0, 8.0) } else { (6, 38.0, 38.0, 6.0) };
            let from = if side { (0.0, 158.0) } else { (w_box - 6.0 * w - 5.0 * gap, 35.0) };
            for (i, minutes) in CHOICES.into_iter().enumerate() {
                let (x, top) = (from.0 + (i % cols) as f32 * (w + gap), from.1 + (i / cols) as f32 * (h + gap));
                button(i, rect(at(x), y(top), at(x + w), y(top + h)), &minutes.to_string(), Action::TimerSet(minutes));
            }
        }
        hits
    }
}

#[cfg(test)]
#[path = "tests/timer.rs"]
mod tests;
