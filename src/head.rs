//! The new look's layout, the same for a notch and a pill: one row that stays where it is, by the
//! screen's edge, with a tab for each page, and the page beyond it. On a left or right edge the row is
//! a column and the page is tall (user, 27 Dec 2026): every page has the same width there, all of it
//! is upright, and nothing changes its layout while you go from one to another.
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
/// The same on a left or right edge.
pub(crate) const TALL_W: f32 = 268.0;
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
        Page::Notes => Icon::Bell,
    }
}


/// How wide a tab without its name is, with `n` of them, the widest `name` and so many buttons at the
/// other end of a row this `wide`.
fn tab_w(n: usize, name: f32, others: usize, wide: f32) -> f32 {
    let room = wide - 2.0 * IN - others as f32 * (TAB + 2.0) - TAB - name - 8.0;
    (room / n.saturating_sub(1).max(1) as f32 - 2.0).clamp(18.0, TAB)
}

/// A closed pill's art or its ring at the other end: how far from the pill's end, and how large,
/// to go round the same centre as the end does. `depth`: the pill's own.
pub(crate) fn nested(depth: f32) -> (f32, f32) {
    let gap = 4.0;
    (gap, depth - 2.0 * gap)
}

impl App {
    /// The new look on a left or right edge.
    pub(crate) fn tall(&self) -> bool {
        self.fancy() && self.prefs.edge.sideways()
    }

    /// The open card there: the tabs, the page, and the space at its other side.
    pub(crate) fn tall_w(&self) -> f32 {
        HEAD + TALL_W + PAD
    }

    /// Buttons at the other end of the tabs: the pin, the gear if there's no bar with one, camera and
    /// microphone while they're in use.
    fn others(&self) -> usize {
        1 + !self.gear_in_bar() as usize + self.privacy_colours().len()
    }

    /// How long the column of tabs is. It's in the middle of the card, which stays where it is: so the
    /// tabs do too, however tall a page is.
    pub(crate) fn column_h(&self) -> f32 {
        2.0 * IN + self.page_count() as f32 * (TAB + 2.0) + 6.0 + self.others() as f32 * (TAB + 2.0)
    }

    pub(crate) fn tall_h(&self, page: Page) -> f32 {
        self.column_h().max(self.page_box(page).1 + 2.0 * PAD)
    }

    /// How far the page is moved to the side to make room for the tabs, design px. What's on the
    /// closed notch isn't: by the time it changes neither of them can be seen.
    pub(crate) fn aside(&self) -> f32 {
        if !self.tall() || self.openness() < 0.45 || self.drop_mix.value > 0.5 {
            return 0.0;
        }
        (HEAD - PAD) / 2.0 * if self.prefs.edge == Edge::Left { 1.0 } else { -1.0 }
    }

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
        if self.tall() {
            return match page {
                Page::Home => (0.0, self.home_top() + self.home_row() + self.cal_h()),
                Page::Music => (0.0, stage::TALL_MUSIC_H + self.lyrics_h()),
                Page::Controls if self.picker.is_some() => (14.0, 184.0 + list(self.device_list_height())),
                Page::Controls => (14.0, 196.0 + self.quick_h()),
                Page::Network => (14.0, 120.0 + list(self.net_list_height())),
                Page::System => (8.0, 216.0 + GAP + self.drives_h() + self.usage_h()),
                Page::Timer => (17.0, 217.0),
                Page::Todo => (PAD, self.todo_h()),
                Page::Notes => (PAD, self.notes_h()),
                Page::Shelf => (12.0, 314.0),
                Page::Claude if self.ai_together() => (PAD, self.ai_h()),
                Page::Claude | Page::Codex | Page::Copilot | Page::Antigravity => (8.0, 168.0),
                Page::Clipboard => (8.0, self.clip_page_h() - 36.0),
            };
        }
        match page {
            Page::Home => (0.0, stage::NEW_HOME_H + self.home_row() + self.cal_h()),
            Page::Music => (0.0, stage::NEW_MUSIC_H + self.lyrics_h()),
            Page::Controls if self.mirror.is_some() => (0.0, self.mirror_h()),
            Page::Controls if self.picker.is_some() => (14.0, 88.0 + list(self.device_list_height())),
            Page::Controls => (14.0, 100.0 + self.quick_h()),
            Page::Network => (14.0, 56.0 + list(self.net_list_height())),
            Page::System => (8.0, 108.0 + self.drives_h() + self.usage_h()),
            Page::Timer => (18.0, 77.0),
            Page::Todo => (0.0, self.todo_h()),
            Page::Notes => (0.0, self.notes_h()),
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
        let (from, h) = self.page_box(page);
        if self.tall() {
            return ((self.layout.1 - h) / 2.0).round() - from;
        }
        if !self.staged() {
            return 0.0;
        }
        // Beside the tabs also while the card isn't as large yet: it's uncovered, and doesn't run over them.
        (if self.prefs.edge == Edge::Bottom { self.layout.1 - HEAD - h } else { HEAD }) - from
    }

    /// The row: a tab for each page, the one showing with its name; at the other end camera and
    /// microphone while they're in use, the gear (if there's no bar with one), and the pin. Or the
    /// column, which has no room for names.
    pub(crate) unsafe fn draw_head(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32, pages: &[Page], hits: &mut Vec<(D2D_RECT_F, Action)>) {
        let s = self.dpi_scale;
        let (left, w) = (self.px_w as f32 / 2.0 - self.card_w() / 2.0 * s, self.card_w());
        let tall = self.tall();
        let (left, w) = if tall { ((self.layout.1 - self.column_h()) / 2.0 * s, self.column_h()) } else { (left, w) };
        let at = |x: f32| left + x * s;
        // Across from there: the middle of the row, or of the column.
        let mid = match self.prefs.edge {
            Edge::Top => MID * s,
            Edge::Bottom => (self.layout.1 - MID) * s,
            edge => self.px_w as f32 / 2.0 - (self.aside() + (self.card_w() / 2.0 - MID) * if edge == Edge::Left { 1.0 } else { -1.0 }) * s,
        };
        let point = |a: f32| if tall { (mid, a) } else { (a, mid) };
        let span = |a: f32, b: f32, half: f32| if tall { rect(mid - half, a, mid + half, b) } else { rect(a, mid - half, b, mid + half) };
        let half = TAB / 2.0 * s;
        let font = &self.gfx.fonts.tab_active;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let round = |l: f32, r: f32| D2D1_ROUNDED_RECT { rect: span(l, r, half), radiusX: half, radiusY: half };

        // How much each is the one showing, and so how wide.
        let near: Vec<f32> = (0..pages.len()).map(|i| (1.0 - self.page_off(i, pages.len()).abs()).clamp(0.0, 1.0)).collect();
        let names: Vec<f32> = pages.iter().map(|p| self.gfx.measure(self.word(*p), font) / s + 5.0).collect();
        // With many tabs they stand closer: the buttons at the other end keep their room.
        let tab = if tall { TAB } else { tab_w(pages.len(), names.iter().fold(0.0, |a, b| b.max(a)), self.others(), w) };
        let mut x = IN;
        let mut places = Vec::with_capacity(pages.len());
        for (near, name) in near.iter().zip(&names) {
            let wide = if tall { TAB } else { tab + (name + 6.0 + TAB - tab) * near };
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
            let (cx, cy) = point(at(x + (tab + (TAB - tab) * near) / 2.0 + if tall { 0.0 } else { 1.5 * near }));
            let outer = self.push_scale(t, self.give(&action), cx, cy);
            set(0xFFFFFF, 0.55 + 0.45 * near.max(hot));
            self.gfx.icon(t, icon(*page), cx, cy, 15.0 * s, brush);
            // Something came since you last looked.
            let news = if *page == Page::Notes { self.fx_val(kept("news"), if self.news() { 1.0 } else { 0.0 }, 0.0) } else { 0.0 };
            if news > 0.01 {
                set(DAY_RED, news.min(1.0));
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx + 6.5 * s, Y: cy - 6.5 * s }, radiusX: 3.2 * news * s, radiusY: 3.2 * news * s }, brush);
            }
            t.SetTransform(&outer);
            if near > 0.3 && !tall {
                set(0xFFFFFF, (near - 0.3) / 0.7);
                let x0 = at(x + TAB - 0.5);
                self.gfx.text(t, self.word(*page), font, rect(x0, mid - half, x0 + (names[i] + 4.0) * s, mid + half), brush);
            }
            hits.push((span(at(x - 1.0), at(x + wide + 1.0), half + 3.0 * s), action));
        }

        // From the other end.
        let mut x = w - IN - TAB / 2.0;
        let mut button = |icon: Icon, action: Action, on: bool, turn: f32| {
            let hot = self.hot(&action);
            let (cx, cy) = point(at(x));
            let outer = self.push_scale(t, self.give(&action), cx, cy);
            if turn != 0.0 {
                let mut now = Matrix3x2::identity();
                t.GetTransform(&mut now);
                t.SetTransform(&(Matrix3x2::rotation_around(turn * hot, Vector2 { X: cx, Y: cy }) * now));
            }
            set(0xFFFFFF, if on { 1.0 } else { 0.5 + 0.5 * hot });
            self.gfx.icon(t, icon, cx, cy, 14.0 * s, brush);
            t.SetTransform(&outer);
            hits.push((rect(cx - half, cy - half, cx + half, cy + half), action));
            x -= TAB;
        };
        button(if self.pinned { Icon::PinSolid } else { Icon::Pin }, Action::Pin, self.pinned, 0.0);
        if !self.gear_in_bar() {
            button(Icon::Gear, Action::OpenSettings, false, 90.0);
            if self.update_waits() {
                let (cx, cy) = point(at(x + TAB));
                self.draw_dot(t, brush, (cx + 5.5 * s, cy - 5.5 * s), 1.0);
            }
        }
        for (i, (colour, icon, flag)) in self.privacy_colours().into_iter().rev().enumerate() {
            let action = Action::Privacy(flag);
            let (cx, cy) = point(at(x - 2.0 - i as f32 * (TAB + 2.0)));
            let come = self.fx_val(kept(("in use", flag)), 1.0, 0.0).clamp(0.0, 1.0);
            set(colour, (0.18 + 0.12 * self.hot(&action)) * come);
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: 13.0 * s, radiusY: 13.0 * s }, brush);
            set(colour, come);
            self.gfx.icon(t, icon, cx, cy, 14.0 * s, brush);
            hits.push((rect(cx - 13.0 * s, cy - 13.0 * s, cx + 13.0 * s, cy + 13.0 * s), action));
        }
    }
}

#[cfg(test)]
#[path = "tests/head.rs"]
mod tests;
