//! The timer: a page to set it on, with a wheel each for its hours, minutes and seconds (scroll it,
//! or click it and type), what's left of it on the closed notch while it runs, and a sound and a word when it's over. In the new look
//! only.

use super::*;
use look::kept;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};

pub(crate) const TIMER_TIMER: usize = 16;
pub(crate) const SIDE_TIMER_H: f32 = 268.0;
/// The closed notch is this much wider while it runs.
const CHIP_W: f32 = 56.0;
/// ...and with hours on it, this much more.
const HOURS_W: f32 = 22.0;
/// Minutes to choose from.
const CHOICES: [u32; 6] = [1, 3, 5, 10, 25, 60];
const MINUTE: Duration = Duration::from_secs(60);
const MOST: Duration = Duration::from_secs(24 * 3600 - 1);
/// Not quite the microphone's orange: this one follows the theme.
pub(crate) const COLOUR: u32 = 0xFF9E0A;
/// Its wheels: how many seconds one step is, how many numbers there are, and the name.
const WHEELS: [(u32, u32, &str); 3] = [(3600, 24, "hours"), (60, 60, "min"), (1, 60, "sec")];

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
    /// The wheel that has the keyboard, while the page's focus is on them, and the digits typed on
    /// it so far.
    at: usize,
    typed: String,
}

impl Timer {
    /// `secs`: what it was set to last time.
    pub(crate) fn new(secs: u32) -> Timer {
        Timer { whole: Duration::from_secs(secs as u64), how: How::Off, at: 1, typed: String::new() }
    }

    /// What wheel `i` is on.
    fn number(&self, i: usize) -> u32 {
        let (unit, n, _) = WHEELS[i];
        self.whole.as_secs() as u32 / unit % n
    }

    fn set(&mut self, i: usize, to: u32) {
        let secs = self.whole.as_secs() as u32 - self.number(i) * WHEELS[i].0 + to * WHEELS[i].0;
        self.whole = Duration::from_secs(secs as u64);
    }

    /// Turn wheel `i`: round and round, and the others stay where they are.
    fn turn(&mut self, i: usize, by: i32) {
        self.typed.clear();
        self.set(i, (self.number(i) as i32 + by).rem_euclid(WHEELS[i].1 as i32) as u32);
    }

    /// A digit typed on the wheel that has the keyboard. Once no other can follow, it's the next
    /// one's turn.
    fn digit(&mut self, d: u32) {
        let n = WHEELS[self.at].1;
        self.typed.extend(char::from_digit(d, 10));
        self.set(self.at, self.typed.parse().unwrap_or(0).min(n - 1));
        if self.typed.len() > 1 || d * 10 >= n {
            self.typed.clear();
            self.at = (self.at + 1).min(WHEELS.len() - 1);
        }
    }

    /// Take back a digit, or what's on the wheel; from an empty one on to the one before.
    fn back(&mut self) {
        if self.number(self.at) == 0 && self.typed.is_empty() {
            self.at = self.at.saturating_sub(1);
        }
        self.typed.pop();
        self.set(self.at, self.typed.parse().unwrap_or(0));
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

    /// How much wider the closed notch is for it.
    pub(crate) fn chip_w(&self) -> f32 {
        if !self.on() { 0.0 } else if self.left(Instant::now()) > 60 * MINUTE { CHIP_W + HOURS_W } else { CHIP_W }
    }

    /// How much of it is left, 1 to 0.
    fn part(&self, now: Instant) -> f32 {
        (self.left(now).as_secs_f32() / self.whole.as_secs_f32().max(1.0)).clamp(0.0, 1.0)
    }

    fn start(&mut self, whole: Duration, now: Instant) {
        *self = Timer { whole, how: How::Runs(now + whole), at: self.at, typed: String::new() };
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
        if let Action::TimerPart(unit) = action {
            self.timer.typed.clear();
            self.timer.at = WHEELS.iter().position(|w| w.0 == *unit).unwrap_or(1);
            return self.focus_on(field::Focus::Timer);
        }
        if *action == Action::TimerToggle && !self.timer.on() && self.timer.whole.is_zero() {
            return; // nothing to count
        }
        if self.focus == Some(field::Focus::Timer) {
            self.leave_box(false);
        }
        let fresh = matches!(action, Action::TimerSet(_)) || !self.timer.on();
        match action {
            Action::TimerSet(minutes) => self.timer.start(*minutes * MINUTE, now),
            Action::TimerToggle => self.timer.toggle(now),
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
            0x08 => self.timer.back(),
            0x0D if self.timer.whole.is_zero() => return,
            0x0D => {
                self.timer.start(self.timer.whole, Instant::now());
                self.keep_timer();
                self.timer_tick();
                return self.leave_box(true);
            }
            0x1B => return self.leave_box(true),
            c => {
                if let Some(d) = char::from_u32(c).and_then(|c| c.to_digit(10)) {
                    self.timer.digit(d);
                }
            }
        }
        self.caret_on = true;
        self.redraw();
    }

    /// An arrow key or Tab while its wheels have the keyboard. False: past the last of them.
    pub(crate) unsafe fn timer_key(&mut self, dx: i32, dy: i32) -> bool {
        let at = self.timer.at as i32 + dx;
        if at >= WHEELS.len() as i32 {
            return false;
        }
        if dy != 0 {
            self.timer.turn(self.timer.at, -dy); // up is more
        }
        self.timer.typed.clear();
        self.timer.at = at.max(0) as usize;
        self.redraw();
        true
    }

    /// The mouse's wheel over one of the timer's.
    pub(crate) unsafe fn wheel_timer(&mut self, x: f32, y: f32, delta: i32) -> bool {
        let Some(Action::TimerPart(unit)) = self.action_at(x, y) else { return false };
        let Some(i) = WHEELS.iter().position(|w| w.0 == unit) else { return false };
        self.wheel += delta; // a touchpad's come in small pieces
        self.timer.turn(i, self.wheel / 120);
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
        // Out of sight only its end matters.
        let end = self.timer.left(now).as_millis() as u32 + 1;
        match self.timer.next(now).map(|ms| if self.rests { end } else { ms }) {
            Some(ms) => drop(SetTimer(Some(self.hwnd), TIMER_TIMER, ms, None)),
            None => drop(KillTimer(Some(self.hwnd), TIMER_TIMER)),
        }
        self.redraw();
    }

    /// The closed notch's: a small ring and what's left, ending at `right`. How wide it is, px.
    pub(crate) unsafe fn draw_timer_chip(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, right: f32, mid: f32, alpha: f32) -> f32 {
        if !self.timer.on() || !self.fancy() || !self.prefs.has(Part::Chip) {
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

    /// Wheel `i`'s number in the middle of `r`, and those it turns to above and below it.
    unsafe fn draw_wheel(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, i: usize, n: u32, r: &D2D_RECT_F, alpha: f32) {
        /// From one number to the next, design px.
        const LINE: f32 = 25.0;
        let line = LINE * self.dpi_scale;
        let v = self.fx_ring(kept(("wheel", i)), self.timer.number(i) as f32, n as f32);
        let mid = (r.top + r.bottom) / 2.0;
        t.PushAxisAlignedClip(r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        for k in v.floor() as i32 - 1..=v.floor() as i32 + 2 {
            // More is up, as the mouse's wheel turns it.
            let off = v - k as f32;
            let near = (1.0 - off.abs()).max(0.0);
            let a = 0.22 * (2.0 - off.abs()).clamp(0.0, 1.0) + 0.78 * near;
            if a > 0.01 {
                self.brush.SetOpacity(a * alpha);
                let y = mid + off * line;
                self.gfx.text(t, &format!("{:02}", k.rem_euclid(n as i32)), &self.gfx.fonts.tile_number, rect(r.left, y - line, r.right, y + line), brush);
            }
        }
        t.PopAxisAlignedClip();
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

        self.stagger(t, 1);
        if on {
            // What's left, its digits rolling, and when that is.
            let text = words(left);
            let font = if side || text.len() > 5 { &fonts.clock_big } else { &fonts.clock_huge };
            let (top, bottom) = if side { (90.0, 126.0) } else { (24.0, 78.0) };
            let x = if side { (w_box - self.rolling_width(&text, font) / s) / 2.0 } else { 86.0 };
            set(0xFFFFFF, 1.0);
            self.draw_rolling(t, brush, "timer", &text, font, at(x), y(top), y(bottom), alpha);
            let under = if runs { format!("Ends at {}", sysinfo::time_in(left)) } else { "Paused".to_string() };
            set(0x98989F, 1.0);
            if side {
                let w = self.gfx.measure(&under, &fonts.time).min(w_box * s);
                self.gfx.text(t, &under, &fonts.time, rect(at(w_box / 2.0) - w / 2.0, y(126.0), at(w_box / 2.0) + w / 2.0 + 2.0, y(144.0)), brush);
            } else {
                self.gfx.text(t, &under, &fonts.date, rect(at(87.0), y(76.0), at(300.0), y(94.0)), brush);
            }
        } else {
            let (from, top, bottom, gap) = if side { (0.0, 88.0, 136.0, 8.0) } else { (80.0, 18.0, 78.0, 6.0) };
            let w = if side { (w_box - 2.0 * gap) / 3.0 } else { 58.0 };
            for (i, (unit, n, name)) in WHEELS.into_iter().enumerate() {
                let action = Action::TimerPart(unit);
                let x = from + i as f32 * (w + gap);
                let r = rect(at(x), y(top), at(x + w), y(bottom));
                let lit = self.fx_lit(kept(("wheel lit", i)), typing && self.timer.at == i);
                set(0xFFFFFF, 0.07 + 0.06 * self.hot(&action) + 0.1 * lit);
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(14.0), radiusY: y(14.0) }, brush);
                self.draw_wheel(t, brush, i, n, &r, alpha);
                set(look::mix(0x98989F, COLOUR, lit), 1.0);
                self.gfx.text(t, name, &fonts.small_center, rect(r.left, r.bottom + y(1.0), r.right, r.bottom + y(17.0)), brush);
                hits.push((r, action));
            }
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
                button(i, rect(at(x), y(top), at(x + w), y(top + h)), &format!("{minutes}m"), Action::TimerSet(minutes));
            }
        }
        hits
    }
}

#[cfg(test)]
#[path = "tests/timer.rs"]
mod tests;
