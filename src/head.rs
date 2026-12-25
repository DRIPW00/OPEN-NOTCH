//! The new look's layout, the same for a notch and a pill (top and bottom edges): one row that
//! stays where it is, by the screen's edge, with a tab for each page, and the page beyond it.
//! Nothing leans on the screen's edge or sits in a corner: what's in a card is `PAD` from its
//! sides, and its boxes' corners (`TILE`) go round the same centres as the card's (`ROUND`).

use super::*;
use look::kept;

/// Around everything in the card, design px.
pub(crate) const PAD: f32 = 14.0;
/// The row of tabs, with the space under it.
pub(crate) const HEAD: f32 = 46.0;
/// Corners: a box's on the page, and the card's.
pub(crate) const TILE: f32 = 20.0;
pub(crate) const ROUND: f32 = TILE + PAD;
/// What's on the page is this wide, and between two boxes there's this much.
pub(crate) const PAGE_W: f32 = 540.0;
pub(crate) const GAP: f32 = 8.0;
/// Tabs and the buttons at the other end are this large, and this far from the card's side.
const TAB: f32 = 30.0;
const IN: f32 = 9.0;
/// The middle of the row, from the screen's side.
const MID: f32 = 23.0;

fn icon(page: Page) -> Icon {
    match page {
        Page::Home => Icon::Home,
        Page::Music => Icon::Note,
        Page::Shelf => Icon::Tray,
        Page::Controls => Icon::Mixer,
        Page::Network => Icon::Wifi,
        Page::System => Icon::Chip,
        Page::Claude => Icon::Star,
        Page::Codex => Icon::Code,
        Page::Copilot => Icon::Pilot,
        Page::Antigravity => Icon::Arch,
        Page::Clipboard => Icon::Clip,
        Page::Timer => Icon::Clock,
        Page::Todo => Icon::Todo,
    }
}


/// A closed pill's art or its ring at the other end: how far from the pill's end, and how large,
/// to go round the same centre as the end does. `depth`: the pill's own.
pub(crate) fn nested(depth: f32) -> (f32, f32) {
    let gap = 4.0;
    (gap, depth - 2.0 * gap)
}

impl App {
    /// A page's name on its tab.
    fn word(&self, page: Page) -> &'static str {
        match page {
            Page::Shelf => "Shelf",
            Page::Claude if self.ai_together() => "AI usage",
            page => settings::name(page),
        }
    }

    /// Where on its own drawing a page begins, and how tall it is from there.
    fn page_box(&self, page: Page) -> (f32, f32) {
        let list = |h: Option<f32>| h.map_or(0.0, |h| h + GAP);
        match page {
            Page::Home => (0.0, stage::NEW_HOME_H + self.home_row() + self.cal_h()),
            Page::Music => (0.0, stage::NEW_MUSIC_H + self.lyrics_h()),
            Page::Controls if self.mirror.is_some() => (0.0, self.mirror_h()),
            Page::Controls if self.picker.is_some() => (14.0, 88.0 + list(self.device_list_height())),
            Page::Controls => (14.0, 100.0 + self.quick_h()),
            Page::Network => (14.0, 56.0 + list(self.net_list_height())),
            Page::System => (8.0, 108.0 + self.usage_h()),
            Page::Timer => (18.0, 77.0),
            Page::Todo => (0.0, self.todo_h()),
            Page::Shelf => (12.0, 102.0),
            Page::Claude if self.ai_together() => (0.0, self.ai_h()),
            Page::Claude | Page::Codex | Page::Copilot | Page::Antigravity => (8.0, 168.0),
            Page::Clipboard => (8.0, self.clip_page_h() - 36.0),
        }
    }

    /// The open card's height with this page in it.
    pub(crate) fn staged_h(&self, page: Page) -> f32 {
        self.page_h(page) + self.pop_row()
    }

    /// The same without a pop-up on it.
    pub(crate) fn page_h(&self, page: Page) -> f32 {
        HEAD + self.page_box(page).1 + PAD
    }

    /// How much lower a page is drawn than it's laid out. The tabs are at the screen's side.
    pub(crate) fn page_down(&self, page: Page) -> f32 {
        if !self.staged() {
            return 0.0;
        }
        (if self.prefs.edge == Edge::Bottom { PAD + self.pop_row() } else { HEAD }) - self.page_box(page).0
    }

    /// The row: a tab for each page, the one showing with its name; at the other end camera and
    /// microphone while they're in use, the gear (if there's no bar with one), and the pin.
    pub(crate) unsafe fn draw_head(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32, pages: &[Page], hits: &mut Vec<(D2D_RECT_F, Action)>) {
        let s = self.dpi_scale;
        let (left, w) = (self.px_w as f32 / 2.0 - self.card_w() / 2.0 * s, self.card_w());
        let at = |x: f32| left + x * s;
        let mid = if self.prefs.edge == Edge::Bottom { self.layout.1 - MID } else { MID } * s;
        let half = TAB / 2.0 * s;
        let font = &self.gfx.fonts.tab_active;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let round = |l: f32, r: f32| D2D1_ROUNDED_RECT { rect: rect(l, mid - half, r, mid + half), radiusX: half, radiusY: half };

        // How much each is the one showing, and so how wide.
        let near: Vec<f32> = (0..pages.len()).map(|i| (1.0 - pages::ring_offset(i, self.page_pos.value, pages.len()).abs()).clamp(0.0, 1.0)).collect();
        let names: Vec<f32> = pages.iter().map(|p| self.gfx.measure(self.word(*p), font) / s + 5.0).collect();
        let mut x = IN;
        let mut places = Vec::with_capacity(pages.len());
        for (near, name) in near.iter().zip(&names) {
            let wide = TAB + (name + 6.0) * near;
            places.push((x, wide));
            x += wide + 2.0;
        }
        // One lit box behind the page's own, going over to the next as pages change.
        for ((x, wide), near) in places.iter().zip(&near) {
            if *near > 0.01 {
                set(0xFFFFFF, 0.14 * near);
                t.FillRoundedRectangle(&round(at(*x), at(x + wide)), brush);
            }
        }
        for (i, page) in pages.iter().enumerate() {
            let ((x, wide), near) = (places[i], near[i]);
            let action = Action::PageDot(i);
            let hot = self.hot(&action);
            set(0xFFFFFF, 0.08 * hot * (1.0 - near));
            t.FillRoundedRectangle(&round(at(x), at(x + wide)), brush);
            let cx = at(x + TAB / 2.0 + 1.5 * near);
            let outer = self.push_scale(t, self.give(&action), cx, mid);
            set(0xFFFFFF, 0.55 + 0.45 * near.max(hot));
            self.gfx.icon(t, icon(*page), cx, mid, 15.0 * s, brush);
            t.SetTransform(&outer);
            if near > 0.3 {
                set(0xFFFFFF, (near - 0.3) / 0.7);
                let x0 = at(x + TAB - 0.5);
                self.gfx.text(t, self.word(*page), font, rect(x0, mid - half, x0 + (names[i] + 4.0) * s, mid + half), brush);
            }
            hits.push((rect(at(x - 1.0), mid - half - 3.0 * s, at(x + wide + 1.0), mid + half + 3.0 * s), action));
        }

        // From the other end.
        let mut x = w - IN - TAB / 2.0;
        let mut button = |icon: Icon, action: Action, on: bool, turn: f32| {
            let hot = self.hot(&action);
            let cx = at(x);
            let outer = self.push_scale(t, self.give(&action), cx, mid);
            if turn != 0.0 {
                let mut now = Matrix3x2::identity();
                t.GetTransform(&mut now);
                t.SetTransform(&(Matrix3x2::rotation_around(turn * hot, Vector2 { X: cx, Y: mid }) * now));
            }
            set(0xFFFFFF, if on { 1.0 } else { 0.5 + 0.5 * hot });
            self.gfx.icon(t, icon, cx, mid, 14.0 * s, brush);
            t.SetTransform(&outer);
            hits.push((rect(cx - half, mid - half, cx + half, mid + half), action));
            x -= TAB;
        };
        button(if self.pinned { Icon::PinSolid } else { Icon::Pin }, Action::Pin, self.pinned, 0.0);
        if !self.gear_in_bar() {
            button(Icon::Gear, Action::OpenSettings, false, 90.0);
        }
        for (i, (colour, icon, flag)) in self.privacy_colours().into_iter().rev().enumerate() {
            let action = Action::Privacy(flag);
            let cx = at(x - 2.0 - i as f32 * (TAB + 2.0));
            let come = self.fx_val(kept(("in use", flag)), 1.0, 0.0).clamp(0.0, 1.0);
            set(colour, (0.18 + 0.12 * self.hot(&action)) * come);
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: mid }, radiusX: 13.0 * s, radiusY: 13.0 * s }, brush);
            set(colour, come);
            self.gfx.icon(t, icon, cx, mid, 14.0 * s, brush);
            hits.push((rect(cx - 13.0 * s, mid - 13.0 * s, cx + 13.0 * s, mid + 13.0 * s), action));
        }
    }
}

#[cfg(test)]
#[path = "tests/head.rs"]
mod tests;
