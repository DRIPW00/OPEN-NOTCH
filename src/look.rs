//! The new look's motion toolkit: springs for values, hover and press, staggered entrances,
//! and the highlight that glides between buttons. Drawing code asks for a value's animated state (`fx_val`, `hot`,
//! `stagger`…) and everything moving is stepped in one place (`Fx::step`, from `tick`).
//! With Settings > Appearance > Style on Classic these return the plain end values, so the original
//! interface draws exactly as it always did.

use super::*;

pub(crate) const GLASS_TIMER: usize = 27;
use spring::SpringConfig;
use std::hash::{Hash, Hasher};

/// A value following its target: rings, sliders, colours.
const FOLLOW: SpringConfig = SpringConfig { response: 0.5, damping_fraction: 1.0 };
/// Sliders under the hand, and volume key steps.
const GRIP: SpringConfig = SpringConfig { response: 0.13, damping_fraction: 1.0 };
/// Hover and press: quick, no wobble.
pub(crate) const TOUCH: SpringConfig = spring::TOUCH;
/// The highlight gliding between buttons.
const GLIDE: SpringConfig = spring::MOVE;
/// The card in the new look: the width leads and the height follows a little, so it pours open.
pub(crate) const POUR_W: SpringConfig = spring::APPEAR;
pub(crate) const POUR_H: SpringConfig = SpringConfig { response: 0.42, damping_fraction: 0.88 };
/// On a left or right edge: hardly any overshoot, as the tallest strip nearly fills its canvas.
pub(crate) const POUR_SIDE: SpringConfig = SpringConfig { response: 0.4, damping_fraction: 0.95 };
/// Springs settle at 0.02 (made for pixels): 0–1 values are kept ×100 so they land smoothly.
const SCALE: f32 = 100.0;
/// Values kept before the ones not drawn for UNSEEN frames are forgotten.
const MANY: usize = 160;
const UNSEEN: u32 = 900;
/// Entrance: each item starts this long after the one before, and takes this long.
pub(crate) const STAGGER_S: f32 = 0.022;
pub(crate) const ENTER_S: f32 = 0.3;
/// Items from this one on are a list's: they also come in when it opens.
pub(crate) const LISTED: usize = 10;
/// Everything has entered by now (12 items).
const ENTER_DONE_S: f32 = ENTER_S + 12.0 * STAGGER_S;
/// How far items travel in, design px.
const ENTER_PX: f32 = 18.0;
/// Changing pages: a page glides this far as it fades, design px...
const CROSS_PX: f32 = 46.0;
/// ...and is gone this far through: just past half way, so the words of the two pages never
/// mix.
const CROSS_FADE: f32 = 0.6;
/// Everything the new look animates beyond the notch's own springs.
pub(crate) struct Fx {
    /// Each value's spring, and the frame it was last drawn in.
    values: HashMap<u64, (Spring, u32)>,
    frame: u32,
    hover: Vec<(Action, Spring)>,
    press: Option<(Action, Spring)>,
    /// Seconds since the card opened or the page changed.
    entered: f32,
    /// ...and it was the card opening.
    opened: bool,
    /// A drawing asked for a value that now has to move: run the frame loop.
    wake: bool,
    /// Seconds since a list on the page opened, and which it was.
    list: f32,
    list_of: u64,
    /// Which way the page changed: 1 forward, -1 back.
    dir: f32,
    /// The page being drawn is on its way out: it stays as it was.
    leaving: bool,
    /// The highlight behind the hovered button: its box, and how visible it is.
    glide: [Spring; 4],
    glide_on: Spring,
    /// The transform of the page being drawn; `stagger` moves items on top of it.
    base: Matrix3x2,
    /// How much lower that page is than it's laid out, px (`over` compares with the pointer).
    down: f32,
}

impl Fx {
    pub(crate) fn new() -> Fx {
        Fx { values: HashMap::new(), frame: 0, hover: Vec::new(), press: None, entered: ENTER_DONE_S, opened: false, wake: false, list: ENTER_DONE_S, list_of: 0, dir: 1.0, leaving: false, glide: std::array::from_fn(|_| Spring::new(0.0)), glide_on: Spring::new(0.0), base: Matrix3x2::identity(), down: 0.0 }
    }

    pub(crate) fn step(&mut self, dt: f32) {
        self.entered = (self.entered + dt).min(ENTER_DONE_S);
        self.list = (self.list + dt).min(ENTER_DONE_S);
        self.values.values_mut().for_each(|(s, _)| s.step(dt));
        self.glide.iter_mut().chain([&mut self.glide_on]).for_each(|s| s.step(dt));
        // Songs and lines gone by leave values behind: forget those not drawn for a while.
        self.frame = self.frame.wrapping_add(1);
        if self.values.len() > MANY {
            let now = self.frame;
            self.values.retain(|_, (_, seen)| now.wrapping_sub(*seen) < UNSEEN);
        }
        self.hover.iter_mut().for_each(|(_, s)| s.step(dt));
        self.hover.retain(|(_, s)| !(s.is_settled() && s.target == 0.0));
        if let Some((_, s)) = &mut self.press {
            s.step(dt);
            if s.is_settled() && s.target == 0.0 {
                self.press = None;
            }
        }
    }

    /// Things are still coming in.
    pub(crate) fn enters(&self) -> bool {
        self.entered < ENTER_DONE_S || self.list < ENTER_DONE_S
    }

    pub(crate) fn settled(&self) -> bool {
        self.entered >= ENTER_DONE_S
            && self.list >= ENTER_DONE_S
            && self.values.values().all(|(s, _)| s.is_settled())
            && self.hover.iter().all(|(_, s)| s.is_settled())
            && self.glide.iter().chain([&self.glide_on]).all(Spring::is_settled)
            && self.press.as_ref().is_none_or(|(_, s)| s.is_settled())
    }

    /// Where `id` is now on its way to `target` (0–1 scale). First seen, it starts at `from`.
    fn value(&mut self, id: u64, target: f32, from: f32) -> f32 {
        self.follow(id, target, from, FOLLOW)
    }

    fn follow(&mut self, id: u64, target: f32, from: f32, config: SpringConfig) -> f32 {
        if self.leaving {
            return self.values.get(&id).map_or(target, |(s, _)| s.value / SCALE);
        }
        let (spring, seen) = self.values.entry(id).or_insert_with(|| (Spring::new(from * SCALE), 0));
        *seen = self.frame;
        if (spring.target - target * SCALE).abs() > 0.001 {
            spring.set_target(target * SCALE, config);
            self.wake = true;
        }
        spring.value / SCALE
    }

    /// The pointer is on `action` now (None: on nothing).
    pub(crate) fn hover_to(&mut self, action: Option<&Action>) {
        for (a, s) in &mut self.hover {
            s.set_target(if Some(&*a) == action { SCALE } else { 0.0 }, TOUCH);
        }
        if let Some(action) = action.filter(|a| !self.hover.iter().any(|(b, _)| b == *a)) {
            let mut s = Spring::new(0.0);
            s.set_target(SCALE, TOUCH);
            self.hover.push((action.clone(), s));
        }
    }

    pub(crate) fn press(&mut self, action: Option<Action>) {
        match (action, &mut self.press) {
            (Some(a), _) => {
                let mut s = Spring::new(0.0);
                s.set_target(SCALE, TOUCH);
                self.press = Some((a, s));
            }
            (None, Some((_, s))) => s.set_target(0.0, TOUCH),
            _ => {}
        }
    }

    /// The highlight goes to `to` (left, top, right, bottom). It glides there from another
    /// button, or fades in in place.
    pub(crate) fn glide_to(&mut self, to: Option<[f32; 4]>) {
        let on = if to.is_some() { SCALE } else { 0.0 };
        if let Some(to) = to {
            let appear = self.glide_on.target == 0.0 && self.glide_on.value < SCALE * 0.15;
            for (s, v) in self.glide.iter_mut().zip(to) {
                if appear {
                    *s = Spring::new(v);
                } else if (s.target - v).abs() > 0.1 {
                    s.set_target(v, GLIDE);
                    self.wake = true;
                }
            }
        }
        if self.glide_on.target != on {
            self.glide_on.set_target(on, TOUCH);
            self.wake = true;
        }
    }

    /// The window's left side is `x` px further left: the highlight stays where it is.
    pub(crate) fn shift(&mut self, x: f32) {
        for i in [0, 2] {
            self.glide[i].value += x;
            self.glide[i].target += x;
        }
    }

    /// The card is still coming in after opening.
    pub(crate) fn opening(&self) -> bool {
        self.opened && self.entered < ENTER_DONE_S
    }

    /// The card opened or the page changed: items come in again, rings fill from empty.
    pub(crate) fn enter(&mut self, opened: bool) {
        self.opened = opened;
        self.entered = 0.0;
        self.values.retain(|id, _| *id & KEEP != 0);
    }
}

/// Values with this bit survive a page change (colours, the clock's digits…).
const KEEP: u64 = 1 << 63;

/// An id for `fx_val`. Ids from `kept` don't start over when a page comes in.
pub(crate) fn fx_id(what: impl Hash) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    what.hash(&mut h);
    h.finish() & !KEEP
}

pub(crate) fn kept(what: impl Hash) -> u64 {
    fx_id(what) | KEEP
}

/// How far in an item is, `t` seconds after its turn: 0 → 1, braking gently into place.
pub(crate) fn enter_curve(t: f32) -> f32 {
    1.0 - (1.0 - (t / ENTER_S).clamp(0.0, 1.0)).powi(4)
}

/// A page `off` pages from the middle while changing pages: how visible it is, and how far
/// it's moved (design px).
pub(crate) fn crossing(off: f32) -> (f32, f32) {
    let x = (1.0 - off.abs() / CROSS_FADE).clamp(0.0, 1.0);
    (x * x * (3.0 - 2.0 * x), off * CROSS_PX)
}

/// The frame's length to animate by: refreshes come evenly, the clock reading them doesn't
/// quite, so a time close to a whole number of refreshes is that many.
pub(crate) fn even_dt(dt: f32, hz: f32) -> f32 {
    let n = (dt * hz).round().max(1.0);
    if (dt * hz - n).abs() < 0.25 { n / hz } else { dt }
}

/// Of the numbers that are `digit` on a ring of `n`, the closest to `was`.
fn nearest(was: f32, digit: f32, n: f32) -> f32 {
    digit + ((was - digit) / n).round() * n
}

/// The same hue, its strongest channel at least this bright.
pub(crate) fn readable(c: [f32; 3]) -> [f32; 3] {
    let most = c[0].max(c[1]).max(c[2]);
    if most < 0.02 { [0.82; 3] } else { c.map(|v| v * (0.82 / most).max(1.0)) }
}

/// Words and icons on a button that fills with white, `lit` of the way. They turn at once, half
/// way: fading along they would be as grey as the button for a moment, and gone.
pub(crate) fn on_white(lit: f32) -> u32 {
    if lit > 0.45 { 0x000000 } else { 0xFFFFFF }
}

/// A colour between two 0xRRGGBB colours.
pub(crate) fn mix(a: u32, b: u32, k: f32) -> u32 {
    let ch = |c: u32, shift: u32| ((c >> shift) & 0xFF) as f32;
    [16, 8, 0].iter().fold(0, |out, &sh| out | (((ch(a, sh) + (ch(b, sh) - ch(a, sh)) * k.clamp(0.0, 1.0)).round() as u32) << sh))
}

/// A colour's neighbour on the colour wheel, for the waveform (channels turned
/// 45 degrees round, away from green), so one accent gives two tones: orange with
/// pink, blue with violet.
pub(crate) fn neighbour(c: [f32; 3]) -> [f32; 3] {
    let (max, min) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
    let d = max - min;
    if d < 0.02 {
        return c; // grey has no neighbours
    }
    let h = if max == c[0] { (c[1] - c[2]) / d } else if max == c[1] { 2.0 + (c[2] - c[0]) / d } else { 4.0 + (c[0] - c[1]) / d };
    let h = (h + if h < 1.5 { -0.75 } else { 0.75 }).rem_euclid(6.0);
    // Back from hue (in sixths of the wheel) with the same strength and lightness.
    [0.0f32, 4.0, 2.0].map(|shift| min + d * (((h + shift).rem_euclid(6.0) - 3.0).abs() - 1.0).clamp(0.0, 1.0))
}

/// Windows' own "Animation effects" are off.
static STILL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// Then everything is where it goes at once: this much faster, nothing is seen of the way there.
const AT_ONCE: f32 = 14.0;

/// Ask Windows, at first and whenever a setting of its changes.
pub(crate) unsafe fn see_motion() {
    let mut on = windows::core::BOOL(1);
    if SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).is_ok() {
        STILL.store(!on.as_bool(), std::sync::atomic::Ordering::Relaxed);
    }
}

impl App {
    /// How much faster than usual everything moves (Settings > Appearance > Motion).
    pub(crate) fn pace(&self) -> f32 {
        if self.prefs.follow_motion && self.fancy() && STILL.load(std::sync::atomic::Ordering::Relaxed) { AT_ONCE } else { settings::SPEEDS[self.prefs.speed].1 }
    }

    /// The new look is on (Settings > Appearance > Style).
    pub(crate) fn fancy(&self) -> bool {
        !self.prefs.classic
    }

    /// `target`, animated: the value to draw this frame. Starts from `from` when it appears.
    pub(crate) fn fx_val(&self, id: u64, target: f32, from: f32) -> f32 {
        if self.fancy() { self.fx.borrow_mut().value(id, target, from) } else { target }
    }

    /// Something isn't drawn yet: another frame.
    pub(crate) fn fx_again(&self) {
        self.fx.borrow_mut().wake = true;
    }

    /// The same by a spring of your choice.
    pub(crate) fn fx_to(&self, id: u64, target: f32, from: f32, by: SpringConfig) -> f32 {
        if self.fancy() { self.fx.borrow_mut().follow(id, target, from, by) } else { target }
    }

    /// The same for something that lights up where it is.
    pub(crate) fn fx_lit(&self, id: u64, on: bool) -> f32 {
        let to = if on { 1.0 } else { 0.0 };
        if self.fancy() { self.fx.borrow_mut().follow(id, to, to, TOUCH).clamp(0.0, 1.0) } else { to }
    }

    /// A digit rolling to the next by the shorter way: from 9 on to 0, and back.
    pub(crate) fn fx_digit(&self, id: u64, digit: f32) -> f32 {
        self.fx_ring(id, digit, 10.0)
    }

    /// The same for a ring of `n` numbers: from the last on to 0, and back.
    pub(crate) fn fx_ring(&self, id: u64, number: f32, n: f32) -> f32 {
        let was = self.fx.borrow().values.get(&id).map_or(number, |(s, _)| s.target / SCALE * 10.0);
        self.fx_val(id, nearest(was, number, n) / 10.0, number / 10.0) * 10.0
    }

    /// A ring filling as its page comes in. After that it just shows the value: readings that
    /// change every second would otherwise keep the frame loop running all the time.
    pub(crate) fn fx_fill(&self, id: u64, target: f32) -> f32 {
        if !self.fancy() {
            return target;
        }
        let mut fx = self.fx.borrow_mut();
        if fx.entered < ENTER_DONE_S && !fx.leaving { fx.value(id, target, 0.0) } else { target }
    }

    /// Like fx_val for something held or stepped by hand (sliders): it keeps up closely.
    pub(crate) fn fx_grip(&self, id: u64, target: f32, from: f32) -> f32 {
        if self.fancy() { self.fx.borrow_mut().follow(id, target, from, GRIP) } else { target }
    }

    /// How hovered `action` is: 0–1, eased (Classic: 0 or 1).
    pub(crate) fn hot(&self, action: &Action) -> f32 {
        if !self.fancy() {
            return if self.hover_action.as_ref() == Some(action) { 1.0 } else { 0.0 };
        }
        self.fx.borrow().hover.iter().find(|(a, _)| a == action).map_or(0.0, |(_, s)| (s.value / SCALE).max(0.0))
    }

    /// Like `hot`, for a button whose action carries where it is (sliders).
    pub(crate) fn hot_where(&self, which: impl Fn(&Action) -> bool) -> f32 {
        if !self.fancy() {
            return 0.0;
        }
        self.fx.borrow().hover.iter().filter(|(a, _)| which(a)).map(|(_, s)| s.value / SCALE).fold(0.0, f32::max)
    }

    /// The pointer over something that isn't a button (art, rings): 0–1, eased. New look only.
    pub(crate) fn over(&self, what: impl Hash, r: &D2D_RECT_F) -> f32 {
        let on = self.pointer.is_some_and(|(x, y)| contains(r, x, y - self.fx.borrow().down));
        if self.fancy() { self.fx.borrow_mut().follow(kept(("over", fx_id(what))), if on { 1.0 } else { 0.0 }, 0.0, TOUCH).clamp(0.0, 1.0) } else { 0.0 }
    }

    /// The pointer's place on the open card, or None once it's gone.
    pub(crate) fn set_pointer(&mut self, to: Option<(f32, f32)>) {
        if self.pointer != to {
            self.pointer = to;
            if self.fancy() {
                self.start_animation();
            }
        }
    }

    /// The page about to be drawn is on its way out (it keeps its place and its values).
    pub(crate) fn set_leaving(&self, leaving: bool) {
        self.fx.borrow_mut().leaving = leaving;
    }

    /// The highlight behind whatever button is under the pointer.
    pub(crate) unsafe fn draw_glide(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let fx = self.fx.borrow();
        let on = fx.glide_on.value / SCALE;
        if !self.fancy() || on < 0.01 {
            return;
        }
        let out = 2.0 * self.dpi_scale;
        let [l, top, rt, b] = [0, 1, 2, 3].map(|i| fx.glide[i].value);
        let radius = ((b - top) / 2.0 + out).min(16.0 * self.dpi_scale);
        // A square one is a round button: all the way round.
        let radius = if (rt - l) < (b - top) * 1.15 { (b - top) / 2.0 + out } else { radius };
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.brush.SetOpacity(0.13 * on * alpha);
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(l - out, top - out, rt + out, b + out), radiusX: radius, radiusY: radius }, brush);
    }

    /// After a frame: send the highlight to the hovered button's place.
    pub(crate) fn aim_glide(&mut self) {
        if !self.fancy() || (self.hits.is_empty() && self.hover_action.is_some()) {
            return;
        }
        let action = self.hover_action.as_ref().filter(|a| a.glides());
        let to = action.and_then(|a| self.hits.iter().find(|(_, b)| a == b)).map(|(r, _)| [r.left, r.top, r.right, r.bottom]);
        self.fx.get_mut().glide_to(to);
    }

    /// What's open on the page: another list than before comes in row by row.
    pub(crate) fn note_list(&self, which: impl Hash) {
        let (id, mut fx) = (fx_id(which), self.fx.borrow_mut());
        if self.fancy() && fx.list_of != id {
            fx.list_of = id;
            fx.list = 0.0;
            fx.wake = true;
        }
    }

    /// Row `i` of that list rises into place. Returns the transform to put back.
    pub(crate) unsafe fn rise(&self, t: &ID2D1RenderTarget, i: usize) -> Matrix3x2 {
        let k = if self.fancy() { enter_curve(self.fx.borrow().list - i as f32 * STAGGER_S) } else { 1.0 };
        desk::shifted(t, (1.0 - k) * ENTER_PX * self.dpi_scale)
    }

    /// A switch sliding over (Classic: as it is).
    pub(crate) fn slid(&self, what: impl Hash, on: bool) -> f32 {
        let to = on as u8 as f32;
        self.fx_val(kept(("switch", fx_id(what))), to, to).clamp(0.0, 1.0)
    }

    /// A button's size this frame: grows a little under the pointer, gives when pressed.
    pub(crate) fn give(&self, action: &Action) -> f32 {
        if !self.fancy() {
            return 1.0;
        }
        let pressed = self.fx.borrow().press.as_ref().filter(|(a, _)| a == action).map_or(0.0, |(_, s)| s.value / SCALE);
        1.0 + 0.08 * self.hot(action) - 0.16 * pressed
    }

    /// The page about to be drawn sits at `base`, `down` px lower than it's laid out: entrances
    /// move on top of it.
    pub(crate) fn set_base(&self, base: Matrix3x2, down: f32) {
        let mut fx = self.fx.borrow_mut();
        (fx.base, fx.down) = (base, down);
    }

    /// What follows on this page goes `by` px further down than it's laid out.
    pub(crate) unsafe fn lower(&self, t: &ID2D1RenderTarget, by: f32) {
        let mut fx = self.fx.borrow_mut();
        fx.base = Matrix3x2::translation(0.0, by) * fx.base;
        fx.down += by;
        t.SetTransform(&fx.base);
    }

    /// Draw what follows as item `i` of the page's entrance: it rises into place a moment
    /// after item i - 1. (Hit boxes stay at their final places.) Returns how far in it is.
    pub(crate) unsafe fn stagger(&self, t: &ID2D1RenderTarget, i: usize) -> f32 {
        if !self.fancy() {
            return 1.0;
        }
        let fx = self.fx.borrow();
        if fx.leaving {
            t.SetTransform(&fx.base);
            return 1.0;
        }
        let p = enter_curve(fx.entered - i.min(LISTED) as f32 * STAGGER_S);
        let p = if i >= LISTED { p.min(enter_curve(fx.list - (i - LISTED) as f32 * STAGGER_S)) } else { p };
        let away = (1.0 - p) * ENTER_PX * self.dpi_scale;
        if !fx.opened && i < LISTED {
            // Following the page in, from the side it comes from.
            let along = away * fx.dir;
            let (dx, dy) = if self.prefs.edge.sideways() { (0.0, along) } else { (along, 0.0) };
            t.SetTransform(&(Matrix3x2::translation(dx, dy) * fx.base));
            return p;
        }
        // From the open side of the notch: up from below, or from inside the screen.
        let shift = match self.prefs.edge {
            Edge::Top => (0.0, away),
            Edge::Bottom => (0.0, -away),
            Edge::Left => (away, 0.0),
            Edge::Right => (-away, 0.0),
        };
        t.SetTransform(&(Matrix3x2::translation(shift.0, shift.1) * fx.base));
        p
    }

    /// Draw what follows scaled by `k` around a point, on top of the current transform.
    /// Returns the transform to put back.
    pub(crate) unsafe fn push_scale(&self, t: &ID2D1RenderTarget, k: f32, x: f32, y: f32) -> Matrix3x2 {
        let mut outer = Matrix3x2::identity();
        t.GetTransform(&mut outer);
        if (k - 1.0).abs() > 0.0005 {
            t.SetTransform(&(Matrix3x2::scale_around(k, k, Vector2 { X: x, Y: y }) * outer));
        }
        outer
    }

    /// The page changed, or (`opened`) the card opened.
    pub(crate) fn fx_enter(&mut self, opened: bool) {
        if self.fancy() {
            self.fx.borrow_mut().enter(opened);
            self.start_animation();
        }
    }

    /// The page is changing, forward or back.
    pub(crate) fn fx_turn(&mut self, step: i32) {
        self.fx.get_mut().dir = if step < 0 { -1.0 } else { 1.0 };
        self.fx_enter(false);
    }

    pub(crate) fn fx_hover(&mut self) {
        if self.fancy() {
            self.fx.borrow_mut().hover_to(self.hover_action.as_ref());
            self.start_animation();
        }
    }

    pub(crate) fn fx_press(&mut self, action: Option<Action>) {
        if self.fancy() {
            self.fx.borrow_mut().press(action);
            self.start_animation();
        }
    }

    /// After a frame: a value it drew has a new target, so keep drawing until it's there.
    pub(crate) fn fx_wake(&mut self) {
        if std::mem::take(&mut self.fx.get_mut().wake) {
            self.start_animation();
        }
    }

    /// The card's colour: the album's while music is loaded, else the page's own.
    pub(crate) fn accent(&self) -> [f32; 3] {
        if let Some(s) = self.current().filter(|s| self.prefs.has(Part::Colours) && s.status != Status::Stopped) {
            return s.art.as_ref().map_or([0.95, 0.65, 0.25], |a| if self.fancy() { a.bright } else { a.accent });
        }
        let hex: u32 = if self.in_settings {
            0x8E8E93
        } else {
            match self.page_kind() {
                Page::Home => 0x5E5CE6,
                Page::Music => 0xF2A640,
                Page::Shelf | Page::Network => WIFI_BLUE,
                Page::Controls => 0xFF9F0A,
                Page::System => CPU_PINK,
                Page::Claude => CLAUDE_ORANGE,
                Page::Codex => ai::Who::Codex.about().1,
                Page::Copilot => ai::Who::Copilot.about().1,
                Page::Antigravity => ai::Who::Antigravity.about().1,
                Page::Clipboard => 0x30B0C7,
                Page::Timer => timer::COLOUR,
                Page::Todo => todo::COLOUR,
                Page::Notes => DAY_RED,
            }
        };
        [((hex >> 16) & 0xFF) as f32 / 255.0, ((hex >> 8) & 0xFF) as f32 / 255.0, (hex & 0xFF) as f32 / 255.0]
    }

    /// Acrylic is made with calls Windows gives no promise about (behind.rs). So on each version of
    /// Windows it's on trial first: if we ended in the middle of that, we start in black. Choosing
    /// it again is another try.
    pub(crate) unsafe fn try_glass(&mut self) {
        if glass::on() {
            self.try_calls();
        }
        let trying = on_this_windows().1;
        if glass::liquid() && self.prefs.liquid != trying {
            self.prefs.liquid = trying;
            self.prefs.save();
            SetTimer(Some(self.hwnd), GLASS_TIMER, 4000, None);
        }
    }

    /// Something is about to use them (the wall, too: wall.rs): on trial, unless they're known to work
    /// or it's on already.
    pub(crate) unsafe fn try_calls(&mut self) {
        let (known, trying) = on_this_windows();
        if self.prefs.glass != known && self.prefs.glass != trying {
            self.prefs.glass = trying;
            self.prefs.save();
            SetTimer(Some(self.hwnd), GLASS_TIMER, 4000, None);
        }
    }

    /// As we start: were they still on trial when we ended? Then that's what ended us.
    pub(crate) unsafe fn judge_calls(&mut self) {
        if self.prefs.glass == on_this_windows().1 {
            glass::go_blind();
        }
        if self.prefs.liquid == on_this_windows().1 {
            glass::no_more_liquid();
        }
    }

    /// It has been there for a while, or we're ending as we should: it works here.
    pub(crate) unsafe fn glass_works(&mut self) {
        let _ = KillTimer(Some(self.hwnd), GLASS_TIMER);
        if let Some(now) = self.prefs.glass.strip_prefix('?').filter(|_| !behind::blind()) {
            self.prefs.glass = now.to_string();
            self.prefs.save();
        }
        if let Some(now) = self.prefs.liquid.strip_prefix('?').filter(|_| !behind::blind() && !glass::no_liquid()) {
            self.prefs.liquid = now.to_string();
            self.prefs.save();
        }
    }

    /// Before another look is chosen: what's on the screen stays until the new one is ready.
    pub(crate) unsafe fn hold_look(&mut self, changes: bool) {
        if changes && !self.fullscreen {
            glass::hold_still();
            self.start_animation();
        }
    }

    /// The material, as set now; draw everything in it.
    pub(crate) unsafe fn follow_looks(&mut self) {
        glass::set_clear(self.prefs.clear);
        gfx::one_cut(self.prefs.classic);
        shadow::soften(self.prefs.soft_corners && self.fancy());
        glass::tune(self.prefs.tuning);
        self.follow_shadows();
        glass::choose(if self.fancy() { self.prefs.material } else { 0 });
        self.redraw();
        self.redraw_desk();
        self.prefs_changed();
        stay_on_top(self.hwnd);
    }

    /// The accent as it is this frame (it drifts from one colour to the next).
    pub(crate) fn accent_now(&self) -> D2D1_COLOR_F {
        let c = self.accent();
        let ch = |i: usize| self.fx_val(kept(("accent", i)), c[i], c[i]).clamp(0.0, 1.0);
        D2D1_COLOR_F { r: ch(0), g: ch(1), b: ch(2), a: 1.0 }
    }
}

/// What the settings say if such calls work on this version of Windows, and while they're on trial.
fn on_this_windows() -> (String, String) {
    let (build, more) = sysinfo::windows_build();
    (format!("{build}.{more}"), format!("?{build}.{more}"))
}

#[cfg(test)]
#[path = "tests/look.rs"]
mod tests;
