//! The dock: the taskbar's apps in the notch's shape, standing on the bottom of the screen.
//! Icons rise and swell under the pointer, and over them pops up the app's name and a live
//! picture of each of its windows. The right-click menu is ours too (menu.rs, jump.rs). Windows'
//! own, asked of the button that is still there, invisible, behind the icon, is only for apps
//! that run as administrator: those we can't close or minimise.

use super::*;
use dock::{Button, Dock, MORE, START};
use sheet::{Hiding, Sheet, Tone};
use spring::SpringConfig;
use windows::Win32::Graphics::Dwm::*;

/// Something on the taskbar changed (to the bar's window).
pub(crate) const WM_DOCK: u32 = WM_APP + 42;

pub(crate) const ICON: f32 = 27.0;
/// Under the pointer an icon is this much bigger, and this much higher.
const SWELL: f32 = 0.42;
const RISE: f32 = 13.0;
/// How far its neighbours follow.
const NEAR: [f32; 3] = [1.0, 0.42, 0.12];
/// Room above the dock for what pops up, and at its sides.
const ABOVE: f32 = 210.0;
const ASIDE: f32 = 220.0;
/// From the outermost buttons to the dock's ends.
pub(crate) const MARGIN: f32 = 7.0;
const GAP: f32 = 12.0;
const POP_PAD: f32 = 10.0;
const POP_TITLE: f32 = 26.0;
/// The largest picture of a window.
const THUMB: (f32, f32) = (190.0, 112.0);
/// With more windows than this they're shown smaller.
const FULL: usize = 4;
const MOST: usize = 10;
/// The pointer may cross from the icon to what popped up.
const LINGER_S: f32 = 0.22;
/// A starting app hops, at most this long.
const HOP_S: f32 = 0.52;
const HOPS_S: f32 = 5.0 * HOP_S;

/// As quick as anything the pointer touches, with a little life.
const LIFT: SpringConfig = SpringConfig { response: spring::TOUCH.response, damping_fraction: 0.74 };

/// An app in the dock, on its way to where and how it should be.
struct Tile {
    button: Button,
    x: Spring,
    /// 0 to 100: it grows in when it's new, after this long.
    grow: Spring,
    wait: f32,
    lift: Spring,
    /// The mark under it: 0 closed, 100 open, 200 in front.
    mark: Spring,
    hop: Option<f32>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Tile(usize),
    /// One of the windows shown, and its close button.
    Window(isize),
    Close(isize),
    /// The rest of what popped up.
    Pop,
}

/// What pops up over an icon.
struct Pop {
    /// Whose it is, and its windows as shown.
    id: String,
    windows: Vec<(isize, String)>,
    /// Middle, width and height.
    at: [Spring; 3],
    on: Spring,
    thumbs: Vec<(isize, (f32, f32))>,
}

pub(crate) struct DockView {
    pub(crate) sheet: Sheet,
    /// Behind it, as long as the taskbar: it takes on a maximised window's colour.
    pub(crate) strip: Sheet,
    pub(crate) tone: Tone,
    pub(crate) dock: Dock,
    /// Where the taskbar is.
    pub(crate) bar: RECT,
    /// How far our icons are from the taskbar's buttons, px.
    shift: i32,
    /// The sheet's top left on the screen.
    origin: (i32, i32),
    tiles: Vec<Tile>,
    /// Apps that have gone, shrinking away.
    going: Vec<Tile>,
    pub(crate) ends: [Spring; 2],
    /// How large the icons are at rest, px.
    icon: Spring,
    /// The notch's part of it, at its right end, px (onepiece.rs); 0: none.
    pub(crate) end: f32,
    hover: Option<Spot>,
    /// Seconds since the pointer left.
    left: Option<f32>,
    /// How far down the icon under the pointer is pressed, to 100.
    press: Spring,
    pop: Pop,
    /// The window in front.
    pub(crate) front: isize,
    /// Windows' menu for an app was asked for, and has opened.
    menu: (bool, bool),
    spots: Vec<(D2D_RECT_F, Spot)>,
    /// Settings > Dock > Hide automatically.
    pub(crate) hides: bool,
    /// No window is open: there's nothing to hide from.
    pub(crate) alone: bool,
    pub(crate) hiding: Hiding,
}

impl Drop for DockView {
    fn drop(&mut self) {
        self.pop.no_thumbs();
    }
}

impl Pop {
    fn no_thumbs(&mut self) {
        for (thumb, _) in self.thumbs.drain(..) {
            // SAFETY: registered by us, and forgotten here.
            let _ = unsafe { DwmUnregisterThumbnail(thumb) };
        }
    }
}

/// The largest size with the shape of `w` by `h` that fits, one of `n`.
fn fitted(w: i32, h: i32, n: usize) -> (f32, f32) {
    let room = (FULL as f32 / n.max(1) as f32).min(1.0);
    let most = (THUMB.0 * room, THUMB.1 * room);
    if w <= 0 || h <= 0 {
        return most;
    }
    let k = (most.0 / w as f32).min(most.1 / h as f32);
    ((w as f32 * k).max(60.0), (h as f32 * k).max(40.0))
}

/// A menu's (asked for, open), now that a menu or the taskbar is in front, or something else;
/// and whether to go back to the app.
fn follow_menu((asked, open): (bool, bool), menu: bool, taskbar: bool) -> ((bool, bool), bool) {
    match (asked, open) {
        (true, _) if menu => ((true, true), false),
        _ if taskbar && (!asked || open) => ((false, false), true),
        // On its way: the taskbar comes to the front first.
        (true, false) if taskbar => ((true, false), false),
        _ => ((false, false), false),
    }
}

/// The one after the window in front, round and round; the first if it's none of them.
fn next_window(windows: &[(isize, String)], front: isize) -> isize {
    let at = windows.iter().position(|w| w.0 == front).map_or(0, |i| (i + 1) % windows.len());
    windows[at].0
}

/// How far the dock is moved to stand in the middle: a centred taskbar's apps are a little off,
/// as its Start button counts too. One that's further off is on the left on purpose.
fn to_middle(apps: (i32, i32), bar: (i32, i32)) -> i32 {
    let off = (bar.0 + bar.1 - apps.0 - apps.1) / 2;
    if off.abs() * 8 < bar.1 - bar.0 { off } else { 0 }
}

/// How high tile `i` is lifted, 0 to 100, with the pointer over `over`.
fn lift(i: usize, over: Option<usize>) -> f32 {
    over.and_then(|o| NEAR.get(i.abs_diff(o))).copied().unwrap_or(0.0) * 100.0
}

/// A middle click on an app: does it close its `windows`, or start (another one of) it?
fn closes(on: bool, windows: usize, shift: bool) -> bool {
    on && windows > 0 && !shift
}

/// How high a starting app is in its hop, 0 to 1.
fn hop(t: f32) -> f32 {
    (t / HOP_S * std::f32::consts::PI).sin().abs() * (1.0 - t / HOPS_S).max(0.0)
}

impl DockView {
    pub(crate) unsafe fn new(tell: HWND, pins: dock::Pins) -> Result<DockView> {
        let zero = || Spring::new(0.0);
        Ok(DockView {
            sheet: Sheet::new(w!("OpenNotchDock"), dock_proc, WS_EX_NOACTIVATE)?,
            strip: Sheet::new(w!("OpenNotchStrip"), strip_proc, WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?,
            tone: Tone::new(),
            dock: Dock::start(tell, WM_DOCK, pins),
            bar: RECT::default(),
            shift: 0,
            origin: (0, 0),
            tiles: Vec::new(),
            going: Vec::new(),
            ends: [zero(), zero()],
            icon: zero(),
            end: 0.0,
            hover: None,
            left: None,
            press: zero(),
            pop: Pop { id: String::new(), windows: Vec::new(), at: [zero(), zero(), zero()], on: zero(), thumbs: Vec::new() },
            front: 0,
            menu: (false, false),
            spots: Vec::new(),
            hides: false,
            alone: false,
            hiding: Hiding::new(),
        })
    }

    pub(crate) fn look(&self) {
        self.dock.look();
    }

    /// Come out or go, with the pointer at `p` (desk.rs, `poll_edges`). True if it starts to move.
    pub(crate) fn point(&mut self, p: POINT, drags: bool, menu: bool, delay: Duration, now: Instant, s: f32) -> bool {
        if !self.hides {
            return false;
        }
        let (bar, hidden) = (self.bar, self.hiding.hidden());
        let ends = [&self.ends[0], &self.ends[1]].map(|e| e.target as i32);
        let from = if hidden { bar.bottom - desk::EDGE } else { bar.top - (6.0 * s) as i32 };
        let there = (from..bar.bottom).contains(&p.y) && (ends[0]..ends[1]).contains(&p.x) && !(hidden && drags);
        // A starting app hops where it can be seen.
        let used = self.hover.is_some() || self.left.is_some() || menu || self.alone || self.tiles.iter().any(|t| t.hop.is_some());
        self.hiding.point(there, used || !hidden && drags, delay, now)
    }

    /// Is what's in front now Windows' menu for one of our icons? `Some(true)`: it's the taskbar
    /// itself, as when that menu closes. If it's `unseen`, nobody means to type there.
    pub(crate) unsafe fn in_menu(&mut self, front: HWND, unseen: bool) -> Option<bool> {
        let mut class = [0u16; 40];
        let n = GetClassNameW(front, &mut class).max(0) as usize;
        let menu = String::from_utf16_lossy(&class[..n]) == "Windows.UI.Core.CoreWindow";
        let (now, back) = follow_menu(self.menu, menu, unseen && missing::theirs(front));
        if back && self.menu.1 {
            self.dock.tidy();
        }
        self.menu = now;
        if now.0 { Some(false) } else { back.then_some(true) }
    }

    /// Is there a dock at all?
    pub(crate) fn there(&self) -> bool {
        !self.tiles.is_empty()
    }

    /// How tall it is, px.
    pub(crate) fn deep(&self) -> f32 {
        (self.bar.bottom - self.bar.top) as f32
    }

    /// How far it's gone below the screen's edge, px.
    pub(crate) fn sunk(&self, s: f32) -> f32 {
        (self.hiding.away() * (self.deep() + 4.0 * s)).round()
    }

    /// The apps pinned to the taskbar, for a Start that has no pins yet.
    pub(crate) fn ids(&self) -> Vec<String> {
        self.tiles.iter().filter(|t| t.button.pinned && t.button.id != MORE).map(|t| t.button.id.clone()).collect()
    }

    /// Is this picture one of its icons?
    pub(crate) fn shows(&self, pic: u64) -> bool {
        self.tiles.iter().any(|t| t.button.pic.as_ref().is_some_and(|p| p.id == pic))
    }

    /// The app's button, if it's there.
    pub(crate) fn button(&self, id: &str) -> Option<&Button> {
        self.tiles.iter().map(|t| &t.button).find(|b| b.id.eq_ignore_ascii_case(id))
    }

    fn over(&self) -> Option<usize> {
        match self.hover {
            Some(Spot::Tile(i)) => Some(i),
            Some(_) => self.tiles.iter().position(|t| t.button.id == self.pop.id),
            None => None,
        }
    }

    fn moving(&self) -> bool {
        let still = self.going.is_empty() && self.press.is_settled() && self.tiles.iter().all(|t| t.hop.is_none() && t.wait <= 0.0 && [&t.x, &t.grow, &t.lift, &t.mark].into_iter().all(Spring::is_settled));
        !still || self.left.is_some() || !self.ends.iter().chain(&self.pop.at).chain([&self.pop.on, &self.icon]).all(Spring::is_settled)
    }
}

impl App {
    /// The taskbar changed: bring the dock up to date.
    pub(crate) unsafe fn dock_changed(&mut self) {
        let s = self.dpi_scale;
        let start = self.prefs.dock_start && self.prefs.has(Part::Start);
        let shows = self.prefs.has(Part::Dock);
        if shows {
            self.mind_hiding(true);
        }
        let (tall, long, was) = (self.prefs.dock_h, self.prefs.dock_len, self.end_middle());
        let (end, least) = if self.joins() { (self.end_w() * s, self.least_dock() * s) } else { (0.0, 0.0) };
        let Some(d) = self.desk.as_mut().map(|d| &mut d.dock) else { return };
        let Ok(mut now) = d.dock.now.lock().map(|n| n.clone()) else { return };
        if start {
            now.buttons = dock::with_start(now.buttons);
        }
        let fresh = d.tiles.is_empty();
        d.bar = now.rect;
        let ends = now.buttons.iter().map(|b| (b.rect.left, b.rect.right)).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        d.shift = ends.map_or(0, |ends| to_middle(ends, (now.rect.left, now.rect.right)));
        // As the taskbar has them, unless it's to be another size, or the notch is one with it.
        let deep = if tall > 0 { (tall as f32 * s).round() } else { (now.rect.bottom - now.rect.top) as f32 };
        d.bar.top = d.bar.bottom - deep as i32;
        dock::stand(if tall > 0 && shows { deep as i32 } else { 0 });
        d.end = if ends.is_some() { end } else { 0.0 };
        let screen = (now.rect.left as f32, now.rect.right as f32);
        let own = ends.filter(|_| tall > 0 || long > 0 || end > 0.0).map(|(left, right)| {
            let off = (now.rect.left + now.rect.right - left - right).abs() / 2;
            onepiece::plan(now.buttons.len(), &onepiece::Room {
                s,
                deep,
                screen,
                left: (off * 8 >= now.rect.right - now.rect.left).then_some(left as f32 - MARGIN * s),
                long: (long > 0).then(|| (screen.1 - screen.0) * long as f32 / 100.0),
                least: if end > 0.0 { least } else { 0.0 },
                end,
            })
        });
        let icon = own.as_ref().map_or(onepiece::largest(deep, s), |p| p.icon);
        if fresh {
            d.icon = Spring::new(icon);
        }
        d.icon.set_target(icon, spring::MOVE);
        let mut old = std::mem::take(&mut d.tiles);
        if fresh && ends.is_some() {
            d.hiding = Hiding::coming();
        }
        for (i, b) in now.buttons.into_iter().enumerate() {
            let x = own.as_ref().map_or((b.rect.left + b.rect.right) as f32 / 2.0 + d.shift as f32, |p| p.xs[i]);
            let mut tile = match old.iter().position(|t| t.button.id == b.id) {
                Some(i) => old.swap_remove(i),
                None => Tile { button: b.clone(), x: Spring::new(x), grow: Spring::new(0.0), wait: if fresh { 0.12 + i as f32 * 0.028 } else { 0.0 }, lift: Spring::new(0.0), mark: Spring::new(0.0), hop: None },
            };
            tile.x.set_target(x, spring::MOVE);
            tile.grow.set_target(100.0, spring::APPEAR);
            if b.running > tile.button.running {
                tile.hop = None; // it's here
            }
            tile.button = b;
            d.tiles.push(tile);
        }
        for mut tile in old {
            tile.grow.set_target(0.0, spring::VANISH);
            tile.lift.set_target(0.0, spring::VANISH);
            tile.hop = None;
            d.going.push(tile);
        }
        let ends = own.map(|p| p.ends).or(ends.map(|(a, b)| ((a + d.shift) as f32 - MARGIN * s, (b + d.shift) as f32 + MARGIN * s)));
        let Some((left, right)) = ends else {
            // No dock: Windows' taskbar is back in its place.
            for part in [&d.sheet, &d.strip] {
                glass::show_window(part.hwnd, SW_HIDE);
            }
            return;
        };
        for (end, to) in d.ends.iter_mut().zip([left, right]) {
            if fresh {
                *end = Spring::new(to);
            }
            end.set_target(to, spring::MOVE);
        }
        // Room for the dock as it is and as it will be, in steps so it's rarely made anew.
        let (a, b) = (d.ends[0].value.min(left), d.ends[1].value.max(right));
        let step = (64.0 * s) as i32;
        let x0 = ((a - ASIDE * s) as i32).div_euclid(step) * step;
        let x1 = ((b + ASIDE * s) as i32).div_euclid(step) * step + step;
        d.origin = (x0.max(d.bar.left), d.bar.top - (ABOVE * s) as i32);
        let size = (x1.min(d.bar.right) - d.origin.0, d.bar.bottom - d.origin.1);
        if d.sheet.fit(size).is_err() || d.strip.fit((d.bar.right - d.bar.left, d.bar.bottom - d.bar.top)).is_err() {
            return;
        }
        if matches!(d.hover, Some(Spot::Tile(i)) if i >= d.tiles.len()) {
            d.hover = None;
        }
        // The window whose picture you're on may just have closed.
        if matches!(d.hover, Some(Spot::Window(w) | Spot::Close(w)) if !IsWindow(Some(HWND(w as *mut _))).as_bool()) {
            self.peek.want(None);
        }
        // Another icon may be under the pointer now.
        let over = d.over();
        for (i, t) in d.tiles.iter_mut().enumerate() {
            t.lift.set_target(lift(i, over), LIFT);
        }
        let _ = self.draw_strip();
        let _ = self.draw_dock();
        self.start_changed(); // it says whether an app is in the dock
        if !self.covered_whole() && self.prefs.has(Part::Dock) {
            if let Some(desk) = &self.desk {
                for part in [&desk.dock.strip, &desk.dock.sheet] {
                    glass::show_window(part.hwnd, SW_SHOWNOACTIVATE);
                }
            }
            window::stay_on_top(self.hwnd);
        }
        // The notch stands on it, or did.
        if self.end_middle() != was && !self.fullscreen {
            if self.end_middle().is_some() != was.is_some() {
                if was.is_none() && !self.hovered {
                    self.height = Spring::new(self.closed_size().1); // all that was seen of it is in the dock now
                }
                let _ = self.resize_surface();
            }
            self.position_window();
            self.redraw();
        }
        self.start_animation();
    }

    /// Step everything in the dock. True while something moves.
    pub(crate) unsafe fn step_dock(&mut self, dt: f32) -> bool {
        let s = self.dpi_scale;
        let Some(d) = self.desk.as_mut().map(|d| &mut d.dock) else { return false };
        if d.tiles.is_empty() {
            return false;
        }
        let fading = d.tone.step(dt);
        if fading {
            let _ = self.draw_strip();
        } else {
            d.strip.rest();
        }
        let Some(d) = self.desk.as_mut().map(|d| &mut d.dock) else { return false };
        let hiding = d.hiding.step(dt);
        if !d.moving() {
            // Coming and going it's only somewhere else: nothing on it is another, so nothing is drawn.
            if hiding {
                let _ = d.sheet.show(Some((d.origin.0, d.origin.1 + d.sunk(s) as i32)), 1.0);
            }
            d.sheet.rest();
            return fading || hiding;
        }
        d.press.step(dt);
        d.going.iter_mut().flat_map(|t| [&mut t.grow, &mut t.lift]).for_each(|s| s.step(dt));
        d.going.retain(|t| t.grow.value > 3.0);
        for t in &mut d.tiles {
            for spring in [&mut t.x, &mut t.lift, &mut t.mark] {
                spring.step(dt);
            }
            if t.wait > 0.0 { t.wait -= dt } else { t.grow.step(dt) }
            t.hop = t.hop.map(|h| h + dt).filter(|h| *h < HOPS_S);
        }
        d.ends.iter_mut().chain(&mut d.pop.at).chain([&mut d.pop.on, &mut d.icon]).for_each(|s| s.step(dt));
        if d.pop.on.is_settled() && d.pop.on.value <= 0.0 {
            d.pop.no_thumbs();
            d.pop.id.clear();
        }
        d.left = d.left.map(|t| t + dt);
        let gone = d.left.is_some_and(|t| t > LINGER_S);
        if gone {
            d.left = None;
            self.dock_hover(None);
        }
        let _ = self.draw_dock();
        true
    }

    unsafe fn draw_strip(&self) -> Result<()> {
        let Some(d) = self.desk.as_ref().map(|d| &d.dock) else { return Ok(()) };
        self.on_sheet(&d.strip, |t, brush| self.draw_tone(t, brush, &d.tone, d.strip.size))?;
        d.strip.show(Some((d.bar.left, d.bar.top)), 1.0)
    }

    pub(crate) unsafe fn draw_dock(&mut self) -> Result<()> {
        let Some(mut desk) = self.desk.take() else { return Ok(()) };
        let drawn = self.paint_dock(&mut desk.dock);
        self.desk = Some(desk);
        drawn
    }

    unsafe fn paint_dock(&self, d: &mut DockView) -> Result<()> {
        if d.tiles.is_empty() || d.sheet.size.0 == 0 {
            return Ok(());
        }
        let s = self.dpi_scale;
        let h = d.sheet.size.1 as f32;
        let ox = d.origin.0 as f32;
        let deep = (d.bar.bottom - d.bar.top) as f32;
        let (x0, x1) = (d.ends[0].value - ox, d.ends[1].value - ox);
        let front = d.front;
        for t in &mut d.tiles {
            let here = t.button.windows.iter().any(|w| w.0 == front);
            t.mark.set_target(if here { 200.0 } else if t.button.running > 0 { 100.0 } else { 0.0 }, spring::MOVE);
        }
        let accent = self.accent_now();
        let mut spots = Vec::new();
        let pop = (d.pop.on.value / 100.0).clamp(0.0, 1.1);
        let mut thumbs = Vec::new();
        // Whole pixels at rest, small and swollen: that's when an icon is sharp.
        let icon = d.icon.value;
        let swollen = (icon * (1.0 + SWELL)).round();
        // Hidden, the whole of it is lower, out of the screen.
        let off = d.sunk(s);
        self.on_sheet(&d.sheet, |t, brush| {
            self.draw_island(t, brush, (x0, x1), deep, (true, true), Some(h));
            if d.end > 0.0 {
                let (x, half) = ((x1 - d.end).round(), 9.0 * s);
                let mid = h - deep / 2.0 - if self.pill() { sheet::DOCK_FLOAT / 2.0 * s } else { 0.0 };
                self.ink(0xFFFFFF, 0.14);
                t.FillRectangle(&rect(x, mid - half, x + s.round().max(1.0), mid + half), brush);
            }
            let face = |b: &Button, (cx, cy): (f32, f32), size: f32, alpha: f32| match b.id.as_str() {
                START => self.draw_start_icon(t, brush, (cx, cy), size, alpha),
                MORE => {
                    self.ink(0xFFFFFF, 0.9 * alpha);
                    self.gfx.icon(t, Icon::Apps, cx, cy, size * 0.62, brush);
                }
                _ => self.draw_pic(t, brush, b.pic.as_deref(), &b.name, rect(cx - size / 2.0, cy - size / 2.0, cx + size / 2.0, cy + size / 2.0), alpha),
            };
            for tile in &d.going {
                let k = (tile.grow.value / 100.0).clamp(0.0, 1.0);
                face(&tile.button, (tile.x.value - ox, h - deep / 2.0 - (2.0 + RISE * tile.lift.value / 100.0) * s), icon * k, k);
            }
            for (i, tile) in d.tiles.iter().enumerate() {
                let up = (tile.lift.value / 100.0).clamp(-0.2, 1.3);
                let grow = (tile.grow.value / 100.0).clamp(0.0, 1.2);
                let push = if d.hover == Some(Spot::Tile(i)) { 1.0 - 0.0016 * d.press.value } else { 1.0 };
                let size = (icon + (swollen - icon) * up) * grow * push;
                let jump = tile.hop.map_or(0.0, hop) * 16.0;
                let cx = tile.x.value - ox;
                let cy = h - deep / 2.0 - 2.0 * s - (RISE * up + jump) * s;
                let r = rect(cx - size / 2.0, cy - size / 2.0, cx + size / 2.0, cy + size / 2.0);
                face(&tile.button, (cx, cy), size, grow.min(1.0));
                if tile.button.badge {
                    let at = Vector2 { X: r.right - 1.0 * s, Y: r.top + 2.0 * s };
                    for (color, radius) in [(0x000000, 5.6), (DAY_RED, 4.1)] {
                        self.ink(color, 1.0);
                        t.FillEllipse(&D2D1_ELLIPSE { point: at, radiusX: radius * s, radiusY: radius * s }, brush);
                    }
                }
                let mark = tile.mark.value / 100.0;
                if mark > 0.02 {
                    // A dot for open, a line in the music's colour for the one in front.
                    let half = (2.0 * mark.min(1.0) + 5.0 * (mark - 1.0).max(0.0)) * s;
                    let y = h - if self.pill() { 4.5 + sheet::DOCK_FLOAT } else { 5.0 } * s;
                    self.ink(0xFFFFFF, 0.55);
                    if mark > 1.0 {
                        let k = (mark - 1.0).min(1.0);
                        let ch = |v: f32| 1.0 + (v - 1.0) * k;
                        self.brush.SetColor(&D2D1_COLOR_F { r: ch(accent.r), g: ch(accent.g), b: ch(accent.b), a: 1.0 });
                        self.brush.SetOpacity(0.55 + 0.45 * k);
                    }
                    self.round_box(t, brush, rect(cx - half, y - 2.0 * s, cx + half, y + 2.0 * s), 2.0);
                }
                let half = (tile.button.rect.right - tile.button.rect.left) as f32 / 2.0;
                spots.push((rect(cx - half, r.top.min(h - deep), cx + half, h), Spot::Tile(i)));
            }
            if pop > 0.02 {
                self.paint_pop(t, brush, d, pop, &mut spots, &mut thumbs);
            }
        })?;
        d.spots = spots;
        d.sheet.show(Some((d.origin.0, d.origin.1 + off as i32)), 1.0)?;
        for (thumb, r, shown) in thumbs {
            let to = RECT { left: r.left as i32, top: r.top as i32, right: r.right as i32, bottom: r.bottom as i32 };
            let how = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY, rcDestination: to, opacity: (shown * 255.0) as u8, fVisible: true.into(), ..Default::default() };
            let _ = DwmUpdateThumbnailProperties(thumb, &how);
        }
        Ok(())
    }

    /// Four squares, as large as an app's icon looks. Sharp at rest.
    unsafe fn draw_start_icon(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, (cx, cy): (f32, f32), size: f32, alpha: f32) {
        let whole = |v: f32| if (size - size.round()).abs() < 0.01 { v.round() } else { v };
        let (cx, cy, gap, side) = (whole(cx), whole(cy), whole(size * 0.037), whole(size * 0.335));
        self.ink(0xFFFFFF, 0.95 * alpha);
        for x in [cx - gap - side, cx + gap] {
            for y in [cy - gap - side, cy + gap] {
                sheet::round_box(t, brush, rect(x, y, x + side, y + side), size * 0.07);
            }
        }
    }

    /// What pops up: it grows out of the icon it's for.
    unsafe fn paint_pop(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, d: &DockView, on: f32, spots: &mut Vec<(D2D_RECT_F, Spot)>, thumbs: &mut Vec<(isize, D2D_RECT_F, f32)>) {
        let s = self.dpi_scale;
        let deep = (d.bar.bottom - d.bar.top) as f32;
        let [mid, w, ph] = [0, 1, 2].map(|i| d.pop.at[i].value);
        let grow = 0.7 + 0.3 * on;
        // Inside the screen, whatever icon it's for.
        let edge = 6.0 * s;
        let mid = (mid - d.origin.0 as f32).clamp(w * s / 2.0 + edge, (d.sheet.size.0 as f32 - w * s / 2.0 - edge).max(w * s / 2.0 + edge));
        let bottom = d.sheet.size.1 as f32 - deep - GAP * s;
        let r = rect(mid - w * s * grow / 2.0, bottom - ph * s * grow, mid + w * s * grow / 2.0, bottom);
        let shown = on.min(1.0);
        let layer = D2D1_LAYER_PARAMETERS {
            contentBounds: rect(r.left - 1.0, r.top - 1.0, r.right + 1.0, r.bottom + 1.0),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: shown,
            ..Default::default()
        };
        t.PushLayer(&layer, None::<&ID2D1Layer>);
        self.draw_panel(t, brush, r, if d.pop.windows.is_empty() { 11.0 } else { 16.0 });
        let fonts = &self.gfx.fonts;
        let name = d.tiles.iter().find(|t| t.button.id == d.pop.id).map_or("", |t| if t.button.id == MORE { "More apps" } else { &t.button.name });
        if d.pop.windows.is_empty() {
            self.ink(0xFFFFFF, 0.95);
            self.gfx.text(t, name, &fonts.ring_value, r, brush);
        }
        let mut x = r.left + POP_PAD * s * grow;
        for ((hwnd, title), (thumb, size)) in d.pop.windows.iter().zip(&d.pop.thumbs) {
            let (tw, th) = (size.0 * s * grow, size.1 * s * grow);
            let cell = rect(x - 5.0 * s, r.top + 4.0 * s, x + tw + 5.0 * s, r.bottom - 4.0 * s);
            let here = matches!(d.hover, Some(Spot::Window(w) | Spot::Close(w)) if w == *hwnd);
            if here {
                self.ink(0xFFFFFF, 0.13);
                self.round_box(t, brush, cell, 11.0);
            }
            self.ink(0xFFFFFF, if here { 1.0 } else { 0.8 });
            let close = rect(x + tw - 18.0 * s, r.top + 7.0 * s, x + tw + 1.0 * s, r.top + 26.0 * s);
            self.gfx.text(t, title, &fonts.bubble_title, rect(x, r.top + 5.0 * s, if here { close.left - 4.0 * s } else { x + tw }, r.top + 28.0 * s), brush);
            if here {
                if d.hover == Some(Spot::Close(*hwnd)) {
                    self.ink(DAY_RED, 1.0);
                    self.round_box(t, brush, close, 6.0);
                }
                self.ink(0xFFFFFF, 0.95);
                self.gfx.icon(t, Icon::Close, (close.left + close.right) / 2.0, (close.top + close.bottom) / 2.0, 9.0 * s, brush);
            }
            let top = r.bottom - POP_PAD * s * grow - th;
            thumbs.push((*thumb, rect(x, top, x + tw, top + th), shown));
            spots.push((close, Spot::Close(*hwnd)));
            spots.push((cell, Spot::Window(*hwnd)));
            x += tw + POP_PAD * s;
        }
        t.PopLayer();
        // With the gap below it, so the pointer gets across.
        spots.push((rect(r.left, r.top, r.right, bottom + GAP * s), Spot::Pop));
    }

    unsafe fn dock_hover(&mut self, to: Option<Spot>) {
        let Some(d) = self.desk.as_mut().map(|d| &mut d.dock) else { return };
        if d.hover == to {
            return;
        }
        if d.hover.is_none() {
            d.look(); // make sure it's all where the taskbar has it
        }
        let Some(d) = self.desk.as_mut().map(|d| &mut d.dock) else { return };
        d.hover = to;
        // The window itself, while you're on its picture; between two of them the last one stays.
        match to {
            Some(Spot::Window(w) | Spot::Close(w)) if self.prefs.peeks => self.peek.want(Some(w)),
            Some(Spot::Pop) => {}
            _ => self.peek.want(None),
        }
        let over = d.over();
        for (i, t) in d.tiles.iter_mut().enumerate() {
            t.lift.set_target(lift(i, over), LIFT);
        }
        match over {
            None => {
                d.press.set_target(0.0, look::TOUCH);
                d.pop.on.set_target(0.0, spring::VANISH);
            }
            Some(_) if self.menu.is_some() => {} // that's over the icons already
            Some(i) => self.pop_up(i),
        }
        self.start_animation();
    }

    /// Show what's to be shown over that icon.
    unsafe fn pop_up(&mut self, i: usize) {
        let s = self.dpi_scale;
        let live = self.prefs.has(Part::Previews);
        let Some(desk) = &mut self.desk else { return };
        let d = &mut desk.dock;
        let Some(tile) = d.tiles.get(i) else { return };
        let (id, name) = (tile.button.id.clone(), if tile.button.id == MORE { "More apps" } else { &tile.button.name }.to_string());
        let windows: Vec<(isize, String)> = tile.button.windows.iter().filter(|w| live && IsWindow(Some(HWND(w.0 as *mut _))).as_bool()).take(MOST).cloned().collect();
        let middle = tile.x.target;
        if d.pop.id != id || d.pop.windows != windows || d.pop.on.target == 0.0 {
            d.pop.no_thumbs();
            for (hwnd, _) in &windows {
                let Ok(thumb) = DwmRegisterThumbnail(d.sheet.hwnd, HWND(*hwnd as *mut _)) else { continue };
                let size = DwmQueryThumbnailSourceSize(thumb).unwrap_or_default();
                d.pop.thumbs.push((thumb, fitted(size.cx, size.cy, windows.len())));
            }
            // A window that can't be shown: the name alone.
            d.pop.windows = if d.pop.thumbs.len() == windows.len() { windows } else { Vec::new() };
            if d.pop.windows.is_empty() {
                d.pop.no_thumbs();
            }
            d.pop.id = id;
        }
        let (w, h) = if d.pop.windows.is_empty() {
            (self.gfx.measure(&name, &self.gfx.fonts.ring_value) / s + 26.0, 30.0)
        } else {
            let wide: f32 = d.pop.thumbs.iter().map(|t| t.1 .0).sum();
            let tall = d.pop.thumbs.iter().map(|t| t.1 .1).fold(0.0, f32::max);
            (wide + POP_PAD * (d.pop.thumbs.len() + 1) as f32, tall + POP_PAD + POP_TITLE + 4.0)
        };
        let fresh = d.pop.on.value < 5.0;
        for (spring, to) in d.pop.at.iter_mut().zip([middle, w, h]) {
            if fresh {
                *spring = Spring::new(to);
            }
            spring.set_target(to, spring::MOVE);
        }
        d.pop.on.set_target(100.0, spring::APPEAR);
    }

    unsafe fn dock_move(&mut self, x: f32, y: f32) {
        let Some(d) = self.desk.as_mut().map(|d| &mut d.dock) else { return };
        d.left = None;
        if d.hiding.hidden() {
            return; // on its way out
        }
        if self.card_out && self.on_dock() {
            return self.dock_hover(None); // names and pictures would come up over the card
        }
        let Some(d) = self.desk.as_mut().map(|d| &mut d.dock) else { return };
        // What popped up is over the icons, so it's asked first.
        let spot = d.spots.iter().rev().filter(|(_, s)| *s == Spot::Pop).chain(d.spots.iter()).filter(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom);
        let found: Vec<Spot> = spot.map(|s| s.1).collect();
        let best = [|s: &&Spot| matches!(s, Spot::Close(_)), |s: &&Spot| matches!(s, Spot::Window(_)), |s: &&Spot| matches!(s, Spot::Tile(_)), |_: &&Spot| true].into_iter().find_map(|kind| found.iter().find(kind)).copied();
        self.dock_hover(best);
    }

    /// Windows' own menu for an app we can't reach.
    pub(crate) unsafe fn dock_windows_menu(&mut self, id: &str) {
        if let Some(d) = self.desk.as_mut().map(|d| &mut d.dock) {
            d.menu = (true, false);
            d.dock.menu(id);
        }
    }

    /// Open windows without a title, as the dock knows them from Windows' taskbar.
    pub(crate) unsafe fn untitled(&self) -> Vec<HWND> {
        let all = self.desk.iter().flat_map(|d| &d.dock.tiles).flat_map(|t| &t.button.windows).map(|w| HWND(w.0 as *mut _));
        all.filter(|h| IsWindow(Some(*h)).as_bool() && GetWindowTextLengthW(*h) == 0).collect()
    }

    /// Is it in the dock for good?
    pub(crate) fn docked(&self, id: &str) -> bool {
        self.desk.as_ref().and_then(|d| d.dock.button(id)).is_some_and(|b| b.pinned)
    }

    /// Pin an app to the dock, or take it off. Windows' own taskbar stays as it is.
    pub(crate) unsafe fn dock_pin(&mut self, id: &str, on: bool) {
        self.prefs.dock.set(id, on);
        self.prefs.save();
        if let Some(desk) = &self.desk {
            desk.dock.dock.set_pins(&self.prefs.dock);
        }
    }

    /// Start an app, or another one of it.
    pub(crate) unsafe fn dock_start(&mut self, app: &Button) {
        apps::show(&app.starts);
        self.dock_hop(&app.id);
    }

    /// It's starting: it hops until it's here.
    pub(crate) unsafe fn dock_hop(&mut self, id: &str) {
        let Some(d) = self.desk.as_mut().map(|d| &mut d.dock) else { return };
        if let Some(tile) = d.tiles.iter_mut().find(|t| t.button.id.eq_ignore_ascii_case(id) && t.button.running == 0) {
            tile.hop = Some(0.0);
        }
        self.start_animation();
    }

    /// Close all of an app's windows.
    pub(crate) unsafe fn dock_close(&mut self, app: &Button) {
        for (w, _) in &app.windows {
            if PostMessageW(Some(HWND(*w as *mut _)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)).is_err() {
                return self.dock_windows_menu(&app.id); // it runs as administrator
            }
        }
        if let Some(desk) = &self.desk {
            desk.dock.look();
        }
    }

    /// `keys`: Ctrl, Shift. Ctrl goes through the app's windows one by one, Shift opens
    /// another, as on Windows' taskbar.
    unsafe fn dock_click(&mut self, x: f32, y: f32, button: u32, (ctrl, shift): (bool, bool)) {
        if button != WM_RBUTTONUP {
            self.close_menu(false);
        }
        self.dock_move(x, y);
        let Some(d) = self.desk.as_mut().map(|d| &mut d.dock) else { return };
        d.press.set_target(0.0, look::TOUCH);
        match d.hover {
            Some(Spot::Close(w)) | Some(Spot::Window(w)) if button == WM_MBUTTONUP || button == WM_LBUTTONUP && matches!(d.hover, Some(Spot::Close(_))) => {
                if PostMessageW(Some(HWND(w as *mut _)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)).is_err() {
                    d.menu = (true, false);
                    d.dock.menu(&d.pop.id);
                }
                d.look();
                self.dock_hover(None);
            }
            Some(Spot::Window(w)) if button == WM_LBUTTONUP => {
                switch_to(HWND(w as *mut _));
                self.dock_hover(None);
            }
            Some(Spot::Tile(i)) => {
                let Some(tile) = d.tiles.get_mut(i) else { return };
                let b = &tile.button;
                if b.id == START {
                    d.pop.on.set_target(0.0, spring::VANISH);
                    if button == WM_LBUTTONUP {
                        self.toggle_start(false);
                    }
                    return self.start_animation();
                }
                let front = GetAncestor(GetForegroundWindow(), GA_ROOTOWNER).0 as isize;
                let button = if button == WM_LBUTTONUP && shift { WM_MBUTTONUP } else { button };
                if button == WM_MBUTTONUP && b.id != MORE {
                    let app = b.clone();
                    d.pop.on.set_target(0.0, spring::VANISH);
                    if closes(self.prefs.middle_closes, app.windows.len(), shift) {
                        self.dock_close(&app);
                    } else if !app.starts.is_empty() {
                        self.dock_start(&app);
                    }
                    if let Some(desk) = &self.desk {
                        desk.dock.look();
                    }
                    return self.start_animation();
                }
                match (button, b.windows.as_slice()) {
                    (WM_LBUTTONUP, windows @ [_, _, ..]) if ctrl => {
                        switch_to(HWND(next_window(windows, front) as *mut _));
                        return;
                    }
                    (WM_RBUTTONUP, _) if b.id != MORE => {
                        let (app, x) = (b.clone(), tile.x.target);
                        d.pop.on.set_target(0.0, spring::VANISH);
                        self.start_animation();
                        return self.app_menu(app, x);
                    }
                    // They're up there to choose from.
                    (WM_LBUTTONUP, [_, _, ..]) => {
                        self.pop_up(i);
                        return self.start_animation();
                    }
                    (WM_LBUTTONUP, [(w, _)]) => {
                        let window = HWND(*w as *mut _);
                        // The one you're in goes away; a dialog of its counts as itself.
                        if front == *w && !IsIconic(window).as_bool() {
                            // An app running as administrator doesn't let us, and stays.
                            let _ = PostMessageW(Some(window), WM_SYSCOMMAND, WPARAM(SC_MINIMIZE as usize), LPARAM(0));
                        } else {
                            switch_to(window);
                        }
                    }
                    // Not running, or it has no window we know of.
                    (WM_LBUTTONUP, _) if !b.starts.is_empty() => {
                        let app = b.clone();
                        d.pop.on.set_target(0.0, spring::VANISH);
                        return self.dock_start(&app);
                    }
                    // The apps that don't fit; Windows shows those.
                    _ if b.id == MORE => {
                        d.menu = (true, false);
                        d.dock.menu(&b.id);
                    }
                    // Nothing's known of it yet: it's looked for again, below. A left click never opens a menu.
                    _ => {}
                }
                d.pop.on.set_target(0.0, spring::VANISH);
                d.look();
            }
            _ => {}
        }
        self.start_animation();
    }
}

pub(crate) extern "system" fn strip_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows' own answer to everything.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

pub(crate) unsafe fn switch_to(window: HWND) {
    keys::nudge(); // Windows lets whoever had the last input switch
    if IsIconic(window).as_bool() && !ShowWindowAsync(window, SW_RESTORE).as_bool() {
        SwitchToThisWindow(window, true); // it runs as administrator: as Alt+Tab does it
    }
    let _ = SetForegroundWindow(window);
}

/// Ask to be told when the pointer leaves. True if that will happen.
pub(crate) unsafe fn watch_leave(hwnd: HWND) -> bool {
    let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
    TrackMouseEvent(&mut tme).is_ok()
}

extern "system" fn dock_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let (x, y) = window::mouse_pos(lparam);
        match msg {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => {
                watch_leave(hwnd);
                window::with_app(|app| app.dock_move(x, y));
            }
            WM_MOUSELEAVE => {
                window::with_app(|app| {
                    if let Some(d) = app.desk.as_mut().map(|d| &mut d.dock) {
                        d.left = Some(0.0);
                    }
                    app.start_animation();
                });
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK | WM_MBUTTONDOWN => {
                window::with_app(|app| {
                    if let Some(d) = app.desk.as_mut().map(|d| &mut d.dock) {
                        d.press.set_target(100.0, look::TOUCH);
                    }
                    app.start_animation();
                });
            }
            WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
                window::with_app(|app| app.dock_click(x, y, msg, (wparam.0 & 8 != 0, wparam.0 & 4 != 0))); // MK_CONTROL, MK_SHIFT
            }
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
#[path = "tests/dock_view.rs"]
mod tests;
