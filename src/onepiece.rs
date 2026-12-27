//! The bottom edge with our dock: dock and notch are one piece there (user, 26 Dec 2026). The dock
//! draws the whole shape. Its right end is the notch's, whose window lies over it and draws only what's
//! in it; what's taller than that, the open card or a pop-up, comes up from behind the dock's upper edge
//! and goes back there. It never turns into the closed notch, which stays in the dock all the while: so its
//! width doesn't move, and its sides keep off the dock's round corner (user, 27 Dec 2026).
//! How large the dock is and where its apps stand is here too (Settings > Dock, Start menu).

use super::*;
use dock_view::{ICON, MARGIN};
use std::ops::RangeInclusive;

/// The card's right side is this far in from the dock's end, so its curve still lands on the dock.
const INSET: f32 = 30.0;
/// It's this much narrower as it appears, and as wide as it gets once it's so tall.
const SPREADS: f32 = 24.0;
const SPREAD_BY: f32 = 90.0;
/// Closed it's this far below the dock's edge, so it's still moving as it goes behind that: coming to rest
/// there, the last of it would be seen melting away.
pub(crate) const BEHIND: f32 = -14.0;
/// The card is wider than the dock's end and keeps to its right: so much more window on both sides.
const ASIDE: f32 = 190.0;
/// The same for a pop-up.
const POP_ASIDE: f32 = 110.0;

/// Windows' taskbar is this tall, and its apps are this far apart, beside an icon of ours.
pub(crate) const USUAL: f32 = 48.0;
const PITCH: f32 = 44.0 / ICON;
/// Icons get no smaller than this, and no closer than that...
const SMALLEST: f32 = 16.0;
const CLOSEST: f32 = 4.0;
/// ...and with more room than they need, they part this much at most.
const LOOSEST: f32 = 1.6;

/// The dock's height, design px, and its length, % of the screen, as far as they can be set.
pub(crate) const HEIGHTS: RangeInclusive<u32> = 36..=84;
pub(crate) const LENGTHS: RangeInclusive<u32> = 30..=100;

/// What the dock has to fit in, px.
pub(crate) struct Room {
    pub(crate) s: f32,
    /// How tall it is.
    pub(crate) deep: f32,
    /// The screen's left and right.
    pub(crate) screen: (f32, f32),
    /// Where it begins if it isn't in the middle: the taskbar is aligned to the left.
    pub(crate) left: Option<f32>,
    /// How long it is to be; None: as long as its apps.
    pub(crate) long: Option<f32>,
    /// No shorter than this.
    pub(crate) least: f32,
    /// The notch's part of it, at its right end.
    pub(crate) end: f32,
}

/// Where its apps stand, how large they are, and where it ends.
#[derive(PartialEq, Debug)]
pub(crate) struct Plan {
    pub(crate) icon: f32,
    pub(crate) xs: Vec<f32>,
    pub(crate) ends: (f32, f32),
}

/// The largest icon in a dock that tall.
pub(crate) fn largest(deep: f32, s: f32) -> f32 {
    (deep * ICON / USUAL).min(deep - 12.0 * s).round()
}

/// The apps share the room there is: more of them, or a shorter dock, make them smaller; fewer, or a
/// longer one, larger, up to what its height allows. After that they part.
pub(crate) fn plan(apps: usize, room: &Room) -> Plan {
    let (s, n) = (room.s, apps.max(1) as f32);
    let most = largest(room.deep, s);
    let rest = 2.0 * MARGIN * s + room.end;
    let all = room.screen.1 - room.screen.0 - 16.0 * s;
    let long = room.long.unwrap_or(n * most * PITCH + rest).max(room.least).min(all);
    let inner = (long - rest).max(n * (SMALLEST + CLOSEST) * s);
    let step = (inner / n).min(most * PITCH * LOOSEST);
    let icon = (step / PITCH).round().clamp((SMALLEST * s).round().min(most), most);
    let left = room.left.unwrap_or((room.screen.0 + room.screen.1 - inner - rest) / 2.0).round();
    let first = left + MARGIN * s + (inner - step * n) / 2.0 + step / 2.0;
    Plan { icon, xs: (0..apps).map(|i| (first + step * i as f32).round()).collect(), ends: (left, (left + inner + rest).round()) }
}

/// How much narrower the shape is when so much of it is out, design px.
fn narrower(h: f32) -> f32 {
    let k = (h / SPREAD_BY).clamp(0.0, 1.0);
    SPREADS * (1.0 - k * k * (3.0 - 2.0 * k))
}

impl App {
    /// They're to be one: the new look, our dock, and the notch on the same edge.
    pub(crate) fn joins(&self) -> bool {
        self.fancy() && self.prefs.edge == Edge::Bottom && self.prefs.has(Part::Dock) && self.desk.is_some()
    }

    /// ...and they are: there is a dock. Over a full-screen film the notch comes out alone, unless the
    /// dock is called there as well (`show_over`).
    pub(crate) fn on_dock(&self) -> bool {
        self.joins() && (!self.covered_whole() || self.over_full.is_some()) && self.desk.as_ref().is_some_and(|d| d.dock.there())
    }

    /// The notch's part of the dock, design px. It's as wide with a song as without: the apps beside
    /// it would move each time one starts.
    pub(crate) fn end_w(&self) -> f32 {
        let files = if self.shelf.is_empty() { 0.0 } else { SHELF_CLOSED_EXTRA };
        CLOSED.0 + files + if self.prefs.has(Part::Chip) { self.timer.chip_w() } else { 0.0 }
    }

    /// The dock can't be shorter than what the open card stands on.
    pub(crate) fn least_dock(&self) -> f32 {
        head::PAGE_W + 2.0 * (head::PAD + INSET)
    }

    /// The dock's height, px; 0 if they aren't one.
    pub(crate) fn deck(&self) -> f32 {
        if self.on_dock() { self.desk.as_ref().map_or(0.0, |d| d.dock.deep()) } else { 0.0 }
    }

    /// More window for what's shown, along the edge and in from it, px.
    pub(crate) fn dock_room(&self, whole: bool) -> (f32, f32) {
        if !self.on_dock() {
            return (0.0, 0.0);
        }
        (2.0 * if whole { ASIDE } else { POP_ASIDE } * self.dpi_scale, self.deck())
    }

    /// Something is up over the dock that isn't the card: a new song, a large notification.
    pub(crate) fn raised(&self) -> bool {
        !self.card_out && (self.height.value > 0.0 || self.closed_size().1 > 0.0)
    }

    /// All there is to see of the notch is its end of the dock.
    pub(crate) fn in_end(&self) -> bool {
        self.on_dock() && !self.raised() && self.openness() <= 0.0
    }

    /// The shape over the dock: along, up, and how far that begins from the screen's edge.
    pub(crate) fn shape_on_dock(&self) -> (f32, f32, f32) {
        let (s, up) = (self.dpi_scale, self.height.value.max(0.0));
        let float = if self.pill() { sizes::FLOAT * (up / SPREAD_BY).min(1.0) * s } else { 0.0 };
        ((self.width.value - narrower(up)).max(1.0) * s, up * s, self.deck() + float)
    }

    /// The middle of the notch's window on the screen, px: that of its end of the dock.
    pub(crate) fn end_middle(&self) -> Option<(i32, i32)> {
        let d = self.desk.as_ref().filter(|_| self.on_dock()).map(|d| &d.dock)?;
        Some(((d.ends[1].target - d.end / 2.0).round() as i32, d.bar.bottom))
    }

    /// How far the shape's middle is from the window's, px: its right side keeps its place.
    pub(crate) fn slide(&self) -> f32 {
        let (Some((mid, _)), Some(desk)) = (self.end_middle(), &self.desk) else { return 0.0 };
        let s = self.dpi_scale;
        let off = desk.dock.ends[1].value - (INSET + self.width.value / 2.0) * s - mid as f32;
        if self.width.is_settled() && self.height.is_settled() && desk.dock.ends[1].is_settled() { off.round() } else { off }
    }

    /// Where the closed notch's content goes: its end of the dock, wherever that is just now.
    pub(crate) fn end_view(&self) -> Matrix3x2 {
        let (Some((mid, _)), Some(desk)) = (self.end_middle(), &self.desk) else { return Matrix3x2::identity() };
        let (d, s) = (&desk.dock, self.dpi_scale);
        let x = (d.ends[1].value - d.end / 2.0 - mid as f32).round();
        // In line with the icons beside it.
        let low = if self.pill() { sheet::DOCK_FLOAT / 2.0 * s } else { 0.0 };
        let y = self.px_h as f32 - d.deep() / 2.0 - low - CLOSED.1 / 2.0 * s + d.sunk(s);
        Matrix3x2::translation(x, y.round())
    }

    /// What's in the notch's end of the dock. What can be clicked in it.
    pub(crate) unsafe fn draw_end(&mut self, t: &ID2D1RenderTarget, brush: &ID2D1Brush) -> Vec<(D2D_RECT_F, Action)> {
        let raised = self.raised();
        let was = (self.layout, self.view);
        (self.layout, self.view) = ((self.end_w(), CLOSED.1), self.end_view());
        let (deck, s) = (self.deck(), self.dpi_scale);
        let (mid, half) = (self.px_w as f32 / 2.0 + self.view.M31, self.end_w() * s / 2.0);
        let sunk = self.desk.as_ref().map_or(0.0, |d| d.dock.sunk(s));
        let part = rect(mid - half, self.px_h as f32 - deck + sunk, mid + half, self.px_h as f32);
        t.SetTransform(&Matrix3x2::identity());
        // Too faint to see, but the pointer finds it.
        self.ink(0x000000, 1.0 / 255.0);
        t.FillRectangle(&part, brush);
        t.PushAxisAlignedClip(&part, D2D1_ANTIALIAS_MODE_ALIASED);
        t.SetTransform(&self.view);
        let hits = if raised {
            self.draw_idle_closed(t, brush, 1.0);
            Vec::new()
        } else {
            self.draw_closed(t, brush, 1.0)
        };
        t.SetTransform(&Matrix3x2::identity());
        t.PopAxisAlignedClip();
        if !self.in_end() {
            (self.layout, self.view) = was;
        }
        hits
    }

    /// Is this place on the notch, px in its window: its end of the dock, or what's up over it?
    pub(crate) fn on_piece(&self, (x, y): (f32, f32)) -> bool {
        let Some(desk) = &self.desk else { return false };
        let (h, s) = (self.px_h as f32, self.dpi_scale);
        let end = self.px_w as f32 / 2.0 + self.end_view().M31;
        if (x - end).abs() <= desk.dock.end / 2.0 && y >= h - desk.dock.deep() + desk.dock.sunk(s) {
            return true;
        }
        let (_, _, gap) = self.shape_on_dock();
        let (up, wide) = (self.height.value.max(self.height.target) * s, self.width.value.max(self.width.target) * s);
        up > 0.0 && (x - self.px_w as f32 / 2.0 - self.slide()).abs() <= wide / 2.0 && (h - gap - up..=h - self.deck()).contains(&y)
    }
}

#[cfg(test)]
#[path = "tests/onepiece.rs"]
mod tests;
