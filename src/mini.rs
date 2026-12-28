//! The little screen on top of Settings' pages about how things look: the notch, the top bar and the dock on it as
//! they're set, so that a change can be seen at once. Drawn with plain shapes each time; nothing of it is kept.

use super::*;
use settings::{BarItem, Prefs};
use windows::core::Interface;

/// How tall it is, design px.
pub(crate) const TALL: f32 = 132.0;
const ROUND: f32 = 12.0;
/// How round the pieces are, and the dock; and how far a pill is from the edge.
const PIECE: f32 = 9.0;
const DOCK: f32 = 12.0;
const FLOAT: f32 = 5.0;
const BAR: f32 = 19.0;
const APPS: [u32; 8] = [0x61A3E6, 0xD58B4B, 0x59B47D, 0xDF7F78, 0xB08ADA, 0x00B5B5, 0xC1983A, 0xD67EA9];

/// What glides as it changes, by its place in `parts`: the notch, the bar's two pieces and the dock, each as left, top,
/// right and bottom; how solid they are; and how much of the notch and of the desktop is there, 0 to 100.
pub(crate) const PARTS: usize = 19;

/// What's in a piece of the bar: its icons and words, and how wide they are.
fn in_bar(p: &Prefs) -> [Vec<(Option<Icon>, &'static str, f32)>; 2] {
    let has = |item: BarItem| p.bar.contains(&item);
    let (icon, word) = (|i, w| (Some(i), "", w), |t, w| (None, t, w));
    let left = [(BarItem::Start, icon(Icon::Apps, 12.0)), (BarItem::App, word("Files", 26.0)), (BarItem::Search, icon(Icon::Search, 12.0))];
    let right = [(BarItem::Tray, word("•••", 17.0)), (BarItem::Bell, icon(Icon::Bell, 12.0)), (BarItem::Lang, word("EN", 14.0)), (BarItem::Battery, word("82%", 22.0)), (BarItem::Clock, word("10:02", 28.0)), (BarItem::Power, icon(Icon::Power, 12.0))];
    let of = |all: &[(BarItem, (Option<Icon>, &'static str, f32))]| all.iter().filter(|i| has(i.0)).map(|i| i.1).collect::<Vec<_>>();
    let mut right = of(&right);
    right.push(icon(Icon::Gear, 12.0));
    [of(&left), right]
}

fn wide(items: &[(Option<Icon>, &'static str, f32)]) -> f32 {
    if items.is_empty() { 0.0 } else { 22.0 + items.iter().map(|i| i.2).sum::<f32>() + 7.0 * (items.len() - 1) as f32 }
}

/// The dock's icons, and whether the clock is at its end: with the notch on the bottom edge they're one.
fn in_dock(p: &Prefs) -> (usize, f32, bool) {
    let tall = if p.dock_h > 0 { p.dock_h as f32 } else { onepiece::USUAL };
    (APPS.len() + (p.dock_start && p.has(Part::Start)) as usize, tall * 0.5, p.redesigned && !p.classic && p.edge == Edge::Bottom && p.has(Part::Dock) && !p.dock_hides)
}

/// Where all of it is on a screen `w` wide. What's joined to an edge reaches a little past it: there it isn't round.
pub(crate) fn parts(p: &Prefs, w: f32, blind: bool) -> [f32; PARTS] {
    let pill = p.pill && !p.classic;
    let (gap, past) = if pill { (FLOAT, 0.0) } else { (0.0, PIECE) };
    let (icons, tall, joined) = in_dock(p);
    let notch = match p.edge {
        Edge::Top => [w / 2.0 - 62.0, gap - past, w / 2.0 + 62.0, gap + BAR],
        Edge::Bottom => [w / 2.0 - 62.0, TALL - gap - BAR, w / 2.0 + 62.0, TALL - gap + past],
        Edge::Left => [gap - past, TALL / 2.0 - 34.0, gap + 22.0, TALL / 2.0 + 34.0],
        Edge::Right => [w - gap - 22.0, TALL / 2.0 - 34.0, w - gap + past, TALL / 2.0 + 34.0],
    };
    // Hidden, the bar and the dock are just past their edge.
    let up = if !p.has(Part::Bar) { -40.0 } else if p.bar_hides { 3.0 - BAR } else { gap };
    let down = if !p.has(Part::Dock) { tall + 6.0 } else if p.dock_hides { tall - 3.0 } else { 0.0 };
    let [left, right] = in_bar(p).map(|i| wide(&i));
    let icon = tall * 0.62;
    let mut long = if p.dock_len == 0 { icons as f32 * (icon + 7.0) + 13.0 } else { w * p.dock_len as f32 / 100.0 };
    if joined && p.dock_len == 0 {
        long += 44.0;
    }
    let (top, end) = (TALL - gap - tall + down, if pill { TALL - gap + down } else { TALL + DOCK + down });
    let solid = if matches!(p.material, glass::ACRYLIC | glass::LIQUID) && !blind && !p.classic { 100.0 - p.clear as f32 * 0.8 } else { 100.0 };
    let desk = if p.redesigned { 100.0 } else { 0.0 };
    let [a, b, c, d] = notch;
    [a, b, c, d, gap - past, up - past, gap + left, up + BAR, w - gap - right, up - past, w - gap + past, up + BAR, (w - long) / 2.0, top, (w + long) / 2.0, end, solid, if joined { 0.0 } else { 100.0 }, desk]
}

impl App {
    /// The picture in `r`, px, with everything where `at` says, design px.
    pub(crate) unsafe fn draw_mini(&self, t: &Canvas, brush: &ID2D1Brush, r: D2D_RECT_F, at: [f32; PARTS]) {
        let (s, fonts, p) = (self.dpi_scale, &self.gfx.fonts, &self.prefs);
        let edge = canvas::path(Key::new(42).f(&[r.left, r.top, r.right, r.bottom, s]), || self.factory.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: r, radiusX: ROUND * s, radiusY: ROUND * s }));
        let Ok(edge) = edge else { return };
        let layer = D2D1_LAYER_PARAMETERS {
            contentBounds: r,
            geometricMask: std::mem::ManuallyDrop::new(edge.cast().ok()),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            ..Default::default()
        };
        t.PushLayer(&layer, None::<&ID2D1Layer>);
        drop(std::mem::ManuallyDrop::into_inner(layer.geometricMask));
        let on = |[a, b, c, d]: [f32; 4]| rect(r.left + a * s, r.top + b * s, r.left + c * s, r.top + d * s);
        let of = |i: usize| on([at[i], at[i + 1], at[i + 2], at[i + 3]]);
        // The part of a piece that's on the screen.
        let seen = |b: D2D_RECT_F| rect(b.left.max(r.left), b.top.max(r.top), b.right.min(r.right), b.bottom.min(r.bottom));
        let ink = |hex: u32, a: f32| {
            // Not `rgb`: these are a picture's own colours, whatever the window is made of.
            self.brush.SetColor(&D2D1_COLOR_F { r: (hex >> 16 & 0xFF) as f32 / 255.0, g: (hex >> 8 & 0xFF) as f32 / 255.0, b: (hex & 0xFF) as f32 / 255.0, a: 1.0 });
            self.brush.SetOpacity(a);
        };
        ink(0x3E6285, 1.0);
        t.FillRectangle(&r, brush);
        let w = (r.right - r.left) / s;
        for (left, top, wide, paper, head) in [(0.19, 34.0, 0.48, 0xDFE2E5, 0xC8CCD1), (0.54, 58.0, 0.33, 0xCFD4D9, 0xBCC2C8)] {
            let b = on([w * left, top, w * (left + wide), TALL + 20.0]);
            ink(paper, 1.0);
            self.round_box(t, brush, b, 6.0);
            t.PushAxisAlignedClip(&rect(b.left, b.top, b.right, b.top + 14.0 * s), D2D1_ANTIALIAS_MODE_ALIASED);
            ink(head, 1.0);
            self.round_box(t, brush, b, 6.0);
            t.PopAxisAlignedClip();
        }
        let (solid, alone, desk) = (at[16] / 100.0, at[17] / 100.0, at[18] / 100.0);
        if desk > 0.01 {
            for (i, items) in in_bar(p).iter().enumerate() {
                let b = of(4 + 4 * i);
                if items.is_empty() || b.bottom <= r.top {
                    continue;
                }
                ink(0x000000, solid * desk);
                self.round_box(t, brush, b, PIECE);
                let mid = b.bottom - BAR / 2.0 * s;
                let mut x = if i == 0 { b.left.max(r.left) } else { b.right.min(r.right) - wide(items) * s } + 11.0 * s;
                ink(0xFFFFFF, 0.95 * desk);
                for (icon, word, wide) in items {
                    match icon {
                        Some(icon) => self.gfx.icon(t, *icon, x + wide / 2.0 * s, mid, 11.0 * s, brush),
                        None => self.gfx.text(t, word, &fonts.time, rect(x, mid - 8.0 * s, x + (wide + 6.0) * s, mid + 8.0 * s), brush),
                    }
                    x += (wide + 7.0) * s;
                }
            }
            let b = of(12);
            let (n, tall, joined) = in_dock(p);
            if b.top < r.bottom {
                ink(0x000000, solid * desk);
                self.round_box(t, brush, b, DOCK);
                let (size, clock) = (tall * 0.62, if joined { 44.0 } else { 0.0 });
                let all = n as f32 * (size + 7.0) - 7.0;
                let (mut x, mid) = ((b.left + b.right - (all + clock) * s) / 2.0, b.top + tall / 2.0 * s);
                for hex in (n > APPS.len()).then_some(0x8D959E).into_iter().chain(APPS) {
                    ink(hex, desk);
                    self.round_box(t, brush, rect(x, mid - size / 2.0 * s, x + size * s, mid + size / 2.0 * s), size * 0.26);
                    x += (size + 7.0) * s;
                }
                if joined {
                    ink(0xFFFFFF, 0.95 * desk);
                    self.gfx.text(t, "10:02", &fonts.time, rect(x + 5.0 * s, mid - 8.0 * s, x + 44.0 * s, mid + 8.0 * s), brush);
                }
            }
        }
        if alone > 0.01 {
            let b = of(0);
            ink(0x000000, solid * alone);
            self.round_box(t, brush, b, PIECE);
            ink(0xFFFFFF, 0.95 * alone);
            let b = seen(b);
            let mid = (b.top + b.bottom) / 2.0;
            if p.edge.sideways() {
                for (text, by) in [("10", -7.0), ("02", 7.0)] {
                    self.gfx.text(t, text, &fonts.small_center, rect(b.left, mid + (by - 8.0) * s, b.right, mid + (by + 8.0) * s), brush);
                }
            } else {
                self.gfx.text(t, "10:02", &fonts.small_center, b, brush);
            }
        }
        t.PopLayer();
    }
}

#[cfg(test)]
#[path = "tests/mini.rs"]
mod tests;
