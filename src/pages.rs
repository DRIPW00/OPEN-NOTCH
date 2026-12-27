//! The pages of the open card (Controls, Music, Shelf, Network, System, Claude) and sliding between them.

use super::*;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

/// Where page `i` sits relative to the slide position `pos`, in pages, with the pages in a
/// ring of `count`: the shortest way round, in (-count/2, count/2].
pub(crate) fn ring_offset(i: usize, pos: f32, count: usize) -> f32 {
    if count == 0 {
        return 0.0;
    }
    let n = count as f32;
    let d = (i as f32 - pos).rem_euclid(n);
    if d > n / 2.0 { d - n } else { d }
}

impl App {
    /// Controls page (design H7): Volume and Brightness pills, then the Output and Input
    /// pickers and mute; an open picker lists its devices below.
    pub(crate) unsafe fn draw_controls(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let w_box = self.w_box();
        let ox = cx - w_box / 2.0 * s;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| v * s;
        let mut hits: Vec<(D2D_RECT_F, Action)> = Vec::new();
        let hovered = |a: &Action| self.hover_action.as_ref() == Some(a);
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };

        // ---- Sliders: side by side, or stacked on the narrow side card.
        let side = self.prefs.edge.sideways();
        let gap = if self.fancy() { head::GAP } else { 16.0 };
        let pill_w = if side { w_box } else { (w_box - gap) / 2.0 };
        let (top, bottom) = (14.0, 58.0);
        self.stagger(t, 0);
        let vol = rect(at(0.0), y(top), at(pill_w), y(bottom));
        let (vol_fill, vol_icon) = if self.sound.muted { (0x8E8E93, Icon::Mute) } else { (0xFFFFFF, Icon::Speaker) };
        let vol_text = if self.sound.muted { "Muted".to_string() } else { format!("{}%", (self.sound.volume * 100.0).round() as u32) };
        // The new look has the numbers in the sliders, and the rest that much higher.
        let new = self.fancy();
        self.draw_pill(t, brush, vol, self.sound.volume, vol_fill, vol_icon, "Volume", if new { &vol_text } else { "" }, alpha);
        hits.push((vol, Action::Volume { x0: vol.left, x1: vol.right, vertical: false }));
        set(0x98989F, if new { 0.0 } else { 1.0 });
        self.gfx.text(t, &vol_text, &self.gfx.fonts.time, rect(at(8.0), y(61.0), at(pill_w), y(76.0)), brush);

        let less = if new { 28.0 - head::GAP } else { 0.0 };
        let (bx, bdy) = if side { (0.0, 72.0 - less) } else { (pill_w + gap, 0.0) }; // second slider
        let bri = rect(at(bx), y(top + bdy), at(w_box), y(bottom + bdy));
        let bri_text = rect(at(bx + 8.0), y(61.0 + bdy), at(w_box), y(76.0 + bdy));
        self.stagger(t, 1);
        if self.bright_supported {
            let text = self.bright.map_or("…".to_string(), |b| format!("{b}%"));
            self.draw_pill(t, brush, bri, self.level(Hud::Brightness), BRIGHT_YELLOW, Icon::Sun, "Brightness", if new { &text } else { "" }, alpha);
            hits.push((bri, Action::Brightness { x0: bri.left, x1: bri.right, vertical: false }));
            set(0x98989F, if new { 0.0 } else { 1.0 });
            self.gfx.text(t, &text, &self.gfx.fonts.time, bri_text, brush);
        } else {
            self.draw_pill(t, brush, bri, 0.0, BRIGHT_YELLOW, Icon::Sun, "Brightness", if new { "Not on this display" } else { "" }, alpha * 0.4);
            set(0x6E6E73, if new { 0.0 } else { 1.0 });
            self.gfx.text(t, "Not adjustable on this display", &self.gfx.fonts.time, bri_text, brush);
        }

        // ---- Output / Input pickers and mute (stacked on the side card, mute beside Input)
        let up = if side { 2.0 * less } else { less };
        let (row_top, row_bottom) = if side { (158.0 - up, 194.0 - up) } else { (86.0 - up, 122.0 - up) };
        self.stagger(t, 2);
        let mut picker = |x: f32, dy: f32, picker_w: f32, input: bool, name: String| {
            let (row_top, row_bottom) = (row_top + dy, row_bottom + dy);
            let r = rect(at(x), y(row_top), at(x + picker_w), y(row_bottom));
            let action = Action::Picker { input };
            let open = self.picker == Some(input);
            set(if open { 0x2C2C2E } else { look::mix(0x1C1C1E, 0x2C2C2E, self.hot(&action)) }, 1.0);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(18.0), radiusY: y(18.0) }, brush);
            let icon = if input { Icon::Mic } else { device_icon(&name) };
            set(0xFFFFFF, 1.0);
            self.gfx.icon(t, icon, at(x + 20.0), y((row_top + row_bottom) / 2.0), y(15.0), brush);
            set(0x6E6E73, 1.0);
            let (what, font) = match (input, new) {
                (true, true) => ("Input", &self.gfx.fonts.time),
                (false, true) => ("Output", &self.gfx.fonts.time),
                (true, _) => ("INPUT", &self.gfx.fonts.kind),
                _ => ("OUTPUT", &self.gfx.fonts.kind),
            };
            self.gfx.text(t, what, font, rect(at(x + 36.0), y(row_top + 3.0), at(x + picker_w - 28.0), y(row_top + 16.0)), brush);
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, &name, &self.gfx.fonts.bubble_text, rect(at(x + 36.0), y(row_top + 14.0), at(x + picker_w - 28.0), y(row_bottom - 3.0)), brush);
            set(0x98989F, 1.0);
            self.gfx.icon(t, Icon::ChevronDown, at(x + picker_w - 16.0), y((row_top + row_bottom) / 2.0), y(12.0), brush);
            hits.push((r, action));
        };
        if side {
            picker(0.0, 0.0, w_box, false, self.sound.output_name());
            picker(0.0, 44.0, w_box - 46.0, true, self.sound.input_name());
        } else {
            // Up to the round button at the end.
            let each = if self.staged() { (w_box - 36.0 - 2.0 * head::GAP) / 2.0 } else { 230.0 };
            picker(0.0, 0.0, each, false, self.sound.output_name());
            picker(each + 8.0, 0.0, each, true, self.sound.input_name());
        }
        let row_bottom = if side { row_bottom + 44.0 } else { row_bottom };

        self.stagger(t, 3);
        let mute = Action::Mute;
        let (mx, my) = (w_box - 18.0, row_bottom - 18.0);
        let muted = self.sound.muted;
        set(if muted { 0xFFFFFF } else { look::mix(0x1C1C1E, 0x2C2C2E, self.hot(&mute)) }, 1.0);
        t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(mx), Y: y(my) }, radiusX: y(18.0), radiusY: y(18.0) }, brush);
        set(if muted { 0x000000 } else { 0xFFFFFF }, 1.0);
        self.gfx.icon(t, Icon::Mute, at(mx), y(my), y(16.0), brush);
        hits.push((rect(at(mx - 18.0), y(my - 18.0), at(mx + 18.0), y(my + 18.0)), mute));

        hits.extend(self.draw_quick(t, brush, row_bottom + 8.0, ox, w_box, alpha));

        // ---- Open device list
        if let (Some((input, devices, default)), Some(list_h)) = (self.picker_devices(), self.device_list_height()) {
            let list_top = row_bottom + 8.0;
            set(0x111113, 1.0);
            let panel = rect(at(0.0), y(list_top), at(w_box), y(list_top + list_h));
            let round = if new { head::TILE } else { 14.0 };
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: panel, radiusX: y(round), radiusY: y(round) }, brush);
            if devices.is_empty() {
                set(0x6E6E73, 1.0);
                let none = if input { "No microphones found" } else { "No output devices found" };
                self.gfx.text(t, none, &self.gfx.fonts.bubble_text, rect(at(16.0), y(list_top + 6.0), at(w_box), y(list_top + 40.0)), brush);
            }
            for (i, device) in devices.iter().enumerate() {
                self.stagger(t, look::LISTED + i);
                let row_y = list_top + 6.0 + i as f32 * 34.0;
                let r = rect(at(6.0), y(row_y), at(w_box - 6.0), y(row_y + 34.0));
                let action = Action::Device { id: device.id.clone(), input };
                let current = default.as_deref() == Some(device.id.as_str());
                if current || hovered(&action) {
                    set(look::mix(0x1C1C1E, 0x2C2C2E, self.hot(&action)), 1.0);
                    t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(10.0), radiusY: y(10.0) }, brush);
                }
                let mid = row_y + 17.0;
                set(0xFFFFFF, 1.0);
                let icon = if input { Icon::Mic } else { device_icon(&device.name) };
                self.gfx.icon(t, icon, at(24.0), y(mid), y(14.0), brush);
                self.gfx.text(t, &device.name, &self.gfx.fonts.bubble_text, rect(at(42.0), y(row_y), at(w_box - 40.0), y(row_y + 34.0)), brush);
                if current {
                    set(CAMERA_GREEN, 1.0);
                    self.gfx.icon(t, Icon::Check, at(w_box - 24.0), y(mid), y(14.0), brush);
                }
                hits.push((r, action));
            }
        }
        hits
    }

    /// Album art in a rounded square, or a music-note placeholder.
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_art(
        &self,
        t: &ID2D1RenderTarget,
        brush: &ID2D1Brush,
        session: &Session,
        x: f32,
        y: f32,
        size: f32,
        radius: f32,
        alpha: f32,
        big: bool,
    ) {
        // A new song's comes up to its size.
        let new = (self.song_in.value / 100.0).clamp(0.0, 1.0);
        let less = size * 0.22 * (1.0 - new);
        let (x, y, size, alpha) = (x + less / 2.0, y + less / 2.0, size - less, alpha * (0.25 + 0.75 * new));
        let image = session
            .art
            .as_ref()
            .and_then(|a| self.art.get(&a.key))
            .map(|(b, small)| if big { b } else { small });
        if let Some(image) = image {
            gfx::rounded_image(t, image, x, y, size, radius, alpha);
        } else {
            self.brush.SetColor(&rgb(0x27272A, 1.0));
            self.brush.SetOpacity(alpha);
            let r = D2D1_ROUNDED_RECT { rect: rect(x, y, x + size, y + size), radiusX: radius, radiusY: radius };
            t.FillRoundedRectangle(&r, brush);
            self.brush.SetColor(&rgb(0x71717A, 1.0));
            self.gfx.icon(t, Icon::Note, x + size / 2.0, y + size / 2.0, size * 0.5, brush);
        }
    }

    /// The open card: the pages side by side, slid to `page_pos`, plus the side click
    /// strips and the page dots at the bottom.
    pub(crate) unsafe fn draw_pages(&mut self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let card_w = self.card_w() * s;
        let side = self.prefs.edge.sideways();
        let pos = self.page_pos.value;
        let pages = self.pages();
        let count = pages.len();
        let mut hits = Vec::new();

        self.note_list((self.layouts_open, self.usage.open, self.picker, self.net_list, self.mixer, self.cal.is_some(), self.sky_open, self.lyrics_tall));
        if self.in_settings {
            hits.extend(self.draw_settings(t, brush, alpha));
        }
        let count = if self.in_settings { 0 } else { count };
        // Pages slide sideways, or up and down along a side edge.
        let extent = if self.side_strip() {
            pages.iter().map(|p| strip::strip_height(*p)).fold(self.layout.1, f32::max) * s
        } else if side {
            self.layout.1 * s
        } else {
            card_w
        };
        for (i, page) in pages.iter().enumerate().take(count) {
            let off = self.page_off(i, count);
            let offset = off * extent;
            if offset.abs() >= extent {
                continue; // off-screen
            }
            let shift = if side { Matrix3x2::translation(0.0, offset) } else { Matrix3x2::translation(offset, 0.0) };
            let (mut base, mut alpha) = (shift * self.view, alpha);
            if self.fancy() {
                // A short glide and a cross-fade; the page's items follow it in (`stagger`).
                let (fade, moved) = look::crossing(off);
                if fade <= 0.0 {
                    continue;
                }
                let moved = moved * s;
                base = (if side { Matrix3x2::translation(0.0, moved) } else { Matrix3x2::translation(moved, 0.0) }) * self.view;
                alpha *= fade;
            }
            self.set_leaving(i != self.page);
            let down = self.page_down(*page) * s;
            base = Matrix3x2::translation(0.0, down) * base;
            t.SetTransform(&base);
            self.set_base(base, down);
            let page_hits = if self.side_strip() {
                self.draw_strip_page(*page, t, brush, alpha)
            } else { match page {
                Page::Home if self.fancy() => self.draw_home_new(t, brush, alpha),
                Page::Music if self.fancy() => self.draw_music_new(t, brush, alpha),
                Page::Home => self.draw_idle_open(t, brush, alpha),
                Page::Music => self.draw_music(t, brush, alpha),
                Page::Shelf => self.draw_shelf(t, brush, alpha),
                Page::Controls if self.mirror.is_some() && self.staged() => self.draw_mirror(t, brush, alpha),
                Page::Controls => self.draw_controls(t, brush, alpha),
                Page::Network => self.draw_network(t, brush, alpha),
                Page::System => self.draw_system(t, brush, alpha),
                Page::Claude if self.ai_together() => self.draw_ai(t, brush, alpha),
                Page::Claude => self.draw_limits(ai::Who::Claude, t, brush, alpha),
                Page::Codex => self.draw_limits(ai::Who::Codex, t, brush, alpha),
                Page::Copilot => self.draw_limits(ai::Who::Copilot, t, brush, alpha),
                Page::Antigravity => self.draw_limits(ai::Who::Antigravity, t, brush, alpha),
                Page::Clipboard if self.fancy() => self.draw_rings(t, brush, alpha),
                Page::Clipboard => self.draw_clips(t, brush, alpha),
                Page::Timer => self.draw_timer(t, brush, alpha),
                Page::Todo => self.draw_todo(t, brush, alpha),
                Page::Notes => self.draw_notes(t, brush, alpha),
            } };
            if off.abs() < 0.001 {
                // Only the settled page is clickable.
                hits.extend(page_hits.into_iter().map(|(r, a)| (rect(r.left, r.top + down, r.right, r.bottom + down), a)));
            }
        }
        self.set_leaving(false);
        t.SetTransform(&self.view);
        self.set_base(self.view, 0.0);
        if self.fancy() && !self.in_settings {
            self.draw_head(t, brush, alpha, &pages, &mut hits);
            hits.extend(self.draw_pop_open(t, brush, alpha));
            if alpha > 0.9 && self.hovered {
                self.hits = hits;
            }
            return;
        }
        if self.side_strip() {
            self.draw_strip_chrome(t, brush, alpha, count, pos, &mut hits);
            if alpha > 0.9 && self.hovered {
                self.hits = hits;
            }
            return;
        }

        // Pin, in the card's top-right corner (above the right-hand page strip).
        {
            let (px, py) = (cx + card_w / 2.0 - 13.0 * s, 13.0 * s);
            let pin = Action::Pin;
            let hot = self.hot(&pin);
            // Outline pin (grey, white on hover); solid white pin while pinned.
            self.brush.SetColor(&rgb(if self.pinned { 0xFFFFFF } else { look::mix(0x636366, 0xFFFFFF, hot) }, 1.0));
            self.brush.SetOpacity(alpha);
            let icon = if self.pinned { Icon::PinSolid } else { Icon::Pin };
            let outer = self.push_scale(t, self.give(&pin), px, py);
            self.gfx.icon(t, icon, px, py, 13.0 * s, brush);
            t.SetTransform(&outer);
            // Listed first, so it wins over the page strip underneath it.
            hits.insert(0, (rect(px - 12.0 * s, 0.0, px + 12.0 * s, py + 12.0 * s), pin));
        }

        // Gear, in the top-left corner, on Home only (fades with the slide).
        let home_at = ring_offset(0, pos, count.max(1));
        // With our top bar the gear is there.
        let home_near = if self.in_settings || self.gear_in_bar() { 0.0 } else { (1.0 - home_at.abs()).clamp(0.0, 1.0) };
        if home_near > 0.01 {
            // Inset past the left page strip, so reaching for it never switches pages.
            let inset = if side { 22.0 } else { SIDE + 22.0 };
            let (gx, gy) = (cx - card_w / 2.0 + inset * s, 15.0 * s);
            let gear = Action::OpenSettings;
            let hot = self.hot(&gear);
            self.brush.SetColor(&rgb(look::mix(0x636366, 0xFFFFFF, hot), 1.0));
            self.brush.SetOpacity(alpha * home_near);
            self.gfx.icon(t, Icon::Gear, gx, gy, 13.0 * s, brush);
            t.SetTransform(&self.view);
            if self.update_waits() {
                self.draw_dot(t, brush, (gx + 5.5 * s, gy - 5.5 * s), home_near);
            }
            if home_at.abs() < 0.001 {
                hits.insert(0, (rect(gx - 12.0 * s, 0.0, gx + 12.0 * s, gy + 12.0 * s), gear));
            }
        }

        if count > 1 {
            let h = self.layout.1 * s;
            let (left, right) = (cx - card_w / 2.0, cx + card_w / 2.0);
            let set = |hex: u32, a: f32| {
                self.brush.SetColor(&rgb(hex, 1.0));
                self.brush.SetOpacity(a * alpha);
            };
            // Page dots: the current page is a wider white pill (follows the slide).
            let (dot, wide, gap) = (5.0 * s, 16.0 * s, 6.0 * s);
            let widths: Vec<f32> = (0..count).map(|i| dot + (wide - dot) * (1.0 - ring_offset(i, pos, count).abs()).clamp(0.0, 1.0)).collect();
            let total: f32 = widths.iter().sum::<f32>() + gap * (count - 1) as f32;
            // Side strips with a faint chevron; brighter when hovered. The narrow side card
            // keeps its width: the chevrons sit either side of the dots instead.
            let strips = if side {
                let (top, mid) = (h - 22.0 * s, h - 10.0 * s);
                let (l, r) = (cx - total / 2.0 - 14.0 * s, cx + total / 2.0 + 14.0 * s);
                // Up / down, as the pages slide along the edge (the down chevron, flipped for up).
                [
                    (Action::PagePrev, rect(l - 18.0 * s, top, l + 10.0 * s, h), Icon::ChevronDown, mid),
                    (Action::PageNext, rect(r - 10.0 * s, top, r + 18.0 * s, h), Icon::ChevronDown, mid),
                ]
            } else {
                [
                    (Action::PagePrev, rect(left, 0.0, left + SIDE * s, h), Icon::ChevronLeft, h / 2.0),
                    (Action::PageNext, rect(right - SIDE * s, 0.0, right, h), Icon::ChevronRight, h / 2.0),
                ]
            };
            for (action, r, icon, cy) in strips {
                let hot = self.hot(&action);
                set(look::mix(0x636366, 0xFFFFFF, hot), 0.8 + 0.2 * hot);
                let mut ix = (r.left + r.right) / 2.0;
                if self.fancy() && !side {
                    // Leans the way it goes.
                    ix += 3.0 * s * hot * if action == Action::PagePrev { -1.0 } else { 1.0 };
                }
                if side && action == Action::PagePrev {
                    t.SetTransform(&(Matrix3x2::rotation_around(180.0, Vector2 { X: ix, Y: cy }) * self.view));
                }
                self.gfx.icon(t, icon, ix, cy, if side { 11.0 } else { 14.0 } * s, brush);
                t.SetTransform(&self.view);
                hits.push((r, action));
            }
            let mut x = cx - total / 2.0;
            let y = h - 10.0 * s;
            for (i, w) in widths.iter().enumerate() {
                let near = (1.0 - ring_offset(i, pos, count).abs()).clamp(0.0, 1.0);
                set(if near > 0.5 { 0xFFFFFF } else { 0x636366 }, 1.0);
                let mut tall = dot;
                if self.fancy() {
                    // Click a dot to go there; it swells under the pointer.
                    let action = Action::PageDot(i);
                    let hot = self.hot(&action);
                    tall += 3.0 * s * hot;
                    set(0xFFFFFF, (0.28 + 0.72 * near).max(0.85 * hot));
                    hits.insert(0, (rect(x - gap / 2.0, y - 9.0 * s, x + w + gap / 2.0, h), action));
                }
                let grow = (tall - dot) / 2.0;
                let r = D2D1_ROUNDED_RECT { rect: rect(x - grow, y - tall / 2.0, x + w + grow, y + tall / 2.0), radiusX: tall / 2.0, radiusY: tall / 2.0 };
                t.FillRoundedRectangle(&r, brush);
                x += w + gap;
            }
        }

        if alpha > 0.9 && self.hovered {
            self.hits = hits;
        }
    }

    /// Music page: source tabs, art + song + seek bar, then the controls (from the design).
    pub(crate) unsafe fn draw_music(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;

        let Some(session) = self.current().filter(|s| s.status != Status::Stopped).cloned() else {
            return Vec::new();
        };
        // Content box: the full card width minus the side strips and a margin.
        // Everything below is in design pixels × s from its top-left.
        let w_box = self.w_box();
        let ox = cx - w_box / 2.0 * s;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| v * s;
        let mut hits: Vec<(D2D_RECT_F, Action)> = Vec::new();
        let hovered = |a: &Action| self.hover_action.as_ref() == Some(a);
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };

        // ---- Tabs: the shown app, plus other apps that are playing (greyed out). Those that
        // don't fit are summed up in a "+N" pill that opens the first of them.
        let tabs = self.tabs();
        let font_of = |active: bool| if active { &self.gfx.fonts.tab_active } else { &self.gfx.fonts.tab };
        let widths: Vec<f32> = tabs.iter().enumerate().map(|(i, tab)| 32.0 + self.gfx.measure(&tab.app_name, font_of(i == 0)) / s + 6.0).collect();
        let shown = fit_tabs(&widths, w_box + 6.0, MORE_TABS_W);
        let mut tab_x = 0.0;
        for (i, tab) in tabs.iter().take(shown).enumerate() {
            let active = i == 0;
            let font = font_of(active);
            let tab_w = widths[i] - 6.0;
            let r = rect(at(tab_x), y(14.0), at(tab_x + tab_w), y(40.0));
            let action = Action::Tab(tab.id.clone());
            let bg = if active { 0xFFFFFF } else { look::mix(0x1C1C1F, 0x2A2A2E, self.hot(&action)) };
            set(bg, 1.0);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(13.0), radiusY: y(13.0) }, brush);
            // Green dot = this app is playing right now, whether or not it's the selected tab.
            let dot = if tab.status == Status::Playing { 0x22C55E } else { 0x71717A };
            set(dot, 1.0);
            let dot_c = Vector2 { X: at(tab_x + 13.0), Y: y(27.0) };
            t.FillEllipse(&D2D1_ELLIPSE { point: dot_c, radiusX: y(3.0), radiusY: y(3.0) }, brush);
            set(if active { 0x000000 } else { 0xA1A1AA }, 1.0);
            self.gfx.text(t, &tab.app_name, font, rect(at(tab_x + 22.0), y(14.0), at(tab_x + tab_w), y(40.0)), brush);
            if !active {
                hits.push((r, action));
            }
            tab_x += tab_w + 6.0;
        }
        if let Some(first_hidden) = tabs.get(shown) {
            let r = rect(at(tab_x), y(14.0), at(tab_x + MORE_TABS_W - 6.0), y(40.0));
            let action = Action::Tab(first_hidden.id.clone());
            set(look::mix(0x1C1C1F, 0x2A2A2E, self.hot(&action)), 1.0);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(13.0), radiusY: y(13.0) }, brush);
            set(0xA1A1AA, 1.0);
            let more = format!("+{}", tabs.len() - shown);
            let text_w = self.gfx.measure(&more, &self.gfx.fonts.tab) / s;
            let left = tab_x + (MORE_TABS_W - 6.0 - text_w) / 2.0;
            self.gfx.text(t, &more, &self.gfx.fonts.tab, rect(at(left), y(14.0), at(tab_x + MORE_TABS_W), y(40.0)), brush);
            hits.push((r, action));
        }

        // ---- Art, title, artist. Side card: big art centred on top, the text centred under it.
        let side = self.prefs.edge.sideways();
        let line = |text: &str, font: &IDWriteTextFormat, top: f32, bottom: f32| {
            if side {
                let w = (self.gfx.measure(text, font) / s + 1.0).min(w_box);
                let x = (w_box - w) / 2.0;
                self.gfx.text(t, text, font, rect(at(x), y(top), at(x + w), y(bottom)), brush);
            } else {
                self.gfx.text(t, text, font, rect(at(84.0), y(top), at(w_box - 40.0), y(bottom)), brush);
            }
        };
        let (title_y, sub_y) = if side { (190.0, 213.0) } else { (54.0, 77.0) };
        if side {
            let art = 128.0;
            self.draw_art(t, brush, &session, at((w_box - art) / 2.0), y(52.0), y(art), y(18.0), alpha, true);
            self.draw_open_waveform(t, brush, at(w_box), y(116.0), alpha);
        } else {
            self.draw_art(t, brush, &session, at(0.0), y(52.0), y(68.0), y(14.0), alpha, true);
            // Waveform on the right, above the end of the progress bar; text stops short of it.
            self.draw_open_waveform(t, brush, at(w_box), y(86.0), alpha);
        }
        set(0xFFFFFF, 1.0);
        line(&session.title, &self.gfx.fonts.title, title_y, title_y + 22.0);
        match &self.notice {
            Some(notice) => {
                set(0xFBBF24, 1.0); // amber: a short notice instead of the artist
                line(notice, &self.gfx.fonts.time, sub_y, sub_y + 18.0);
            }
            None => {
                set(0xA1A1AA, 1.0);
                line(&session.artist, &self.gfx.fonts.artist, sub_y, sub_y + 18.0);
            }
        }

        // ---- Seek bar with elapsed time and time left. Live streams have no length: no bar.
        if session.duration > 0.0 {
            let position = session.position_now();
            let progress = (position / session.duration).clamp(0.0, 1.0) as f32;
            // Side card: a full-width bar with the times under its ends.
            let (bar_x0, bar_x1, bar_y) = if side { (0.0, w_box, 248.0) } else { (128.0, w_box - 48.0, 112.0) };
            let (elapsed_r, left_r) = if side {
                (rect(at(0.0), y(256.0), at(60.0), y(272.0)), rect(at(w_box - 60.0), y(256.0), at(w_box), y(272.0)))
            } else {
                (rect(at(84.0), y(104.0), at(124.0), y(120.0)), rect(at(w_box - 44.0), y(104.0), at(w_box), y(120.0)))
            };
            set(0xA1A1AA, 1.0);
            self.gfx.text(t, &format_time(position), &self.gfx.fonts.time, elapsed_r, brush);
            self.gfx.text(t, &time_left(position, session.duration), &self.gfx.fonts.time_right, left_r, brush);
            set(0x3F3F46, 1.0);
            let track = rect(at(bar_x0), y(bar_y - 2.0), at(bar_x1), y(bar_y + 2.0));
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: track, radiusX: y(2.0), radiusY: y(2.0) }, brush);
            let fill_x = bar_x0 + (bar_x1 - bar_x0) * progress;
            set(0xFFFFFF, 1.0);
            if progress > 0.0 {
                let fill = rect(at(bar_x0), y(bar_y - 2.0), at(fill_x), y(bar_y + 2.0));
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: fill, radiusX: y(2.0), radiusY: y(2.0) }, brush);
            }
            // Knob, as in the design. Draggable only if the app allows seeking.
            let seek = Action::Seek { x0: at(bar_x0), x1: at(bar_x1) };
            let knob = if session.can_seek && hovered(&seek) { 6.0 } else { 5.0 };
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(fill_x), Y: y(bar_y) }, radiusX: y(knob), radiusY: y(knob) }, brush);
            if session.can_seek {
                hits.push((rect(at(bar_x0 - 6.0), y(bar_y - 9.0), at(bar_x1 + 6.0), y(bar_y + 9.0)), seek));
            }
        }

        // ---- Controls: shuffle, previous, play/pause, next, repeat
        let cy = if side { 304.0 } else { 154.0 };
        // Five controls spread evenly across the content box.
        let col = |f: f32| w_box * f;
        let (x_shuffle, x_prev, x_play, x_next, x_repeat) = if side { (col(0.08), col(0.29), col(0.5), col(0.71), col(0.92)) } else { (col(0.09), col(0.3), col(0.5), col(0.7), col(0.91)) };
        let play_r = if side { 20.0 } else { 22.0 };
        let mut button = |x: f32, size: f32, icon: Icon, icon_size: f32, action: Action, enabled: bool, on: Option<bool>| {
            let r = rect(at(x - size / 2.0), y(cy - size / 2.0), at(x + size / 2.0), y(cy + size / 2.0));
            if enabled && hovered(&action) {
                set(0xFFFFFF, 0.12);
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(x), Y: y(cy) }, radiusX: y(size / 2.0), radiusY: y(size / 2.0) }, brush);
            }
            let (colour, a) = match (enabled, on) {
                (false, _) => (0xFFFFFF, 0.3),
                (true, Some(false)) => (0xA1A1AA, 1.0), // shuffle/repeat off
                _ => (0xFFFFFF, 1.0),
            };
            set(colour, a);
            self.gfx.icon(t, icon, at(x), y(cy), y(icon_size), brush);
            if on == Some(true) {
                // Small dot under an active shuffle/repeat, like Apple's players.
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(x), Y: y(cy + 13.0) }, radiusX: y(1.5), radiusY: y(1.5) }, brush);
            }
            if enabled {
                hits.push((r, action));
            }
        };
        // Shuffle/repeat only for apps that report them to Windows (no dead buttons).
        if let Some(on) = session.shuffle {
            button(x_shuffle, 34.0, Icon::Shuffle, 16.0, Action::Shuffle, true, Some(on));
        }
        let skip = if side { 32.0 } else { 36.0 };
        button(x_prev, skip, Icon::Previous, 20.0, Action::Previous, session.can_prev, None);
        button(x_next, skip, Icon::Next, 20.0, Action::Next, session.can_next, None);
        if let Some(mode) = session.repeat {
            button(x_repeat, 34.0, Icon::Repeat, 16.0, Action::Repeat, true, Some(mode != Repeat::Off));
        }
        if session.repeat == Some(Repeat::One) {
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, "1", &self.gfx.fonts.badge, rect(at(x_repeat - 4.0), y(cy - 4.0), at(x_repeat + 4.0), y(cy + 4.0)), brush);
        }

        // Play/pause: white circle, black icon.
        let pp = Action::PlayPause;
        set(look::mix(0xFFFFFF, 0xE4E4E7, self.hot(&pp)), if session.can_play_pause { 1.0 } else { 0.3 });
        t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(x_play), Y: y(cy) }, radiusX: y(play_r), radiusY: y(play_r) }, brush);
        set(0x000000, 1.0);
        let icon = if session.status == Status::Playing { Icon::Pause } else { Icon::Play };
        self.gfx.icon(t, icon, at(x_play), y(cy), y(20.0), brush);
        if session.can_play_pause {
            hits.push((rect(at(x_play - play_r), y(cy - play_r), at(x_play + play_r), y(cy + play_r)), pp));
        }

        // ---- Synced lyrics under the controls (lyrics_view.rs).
        if let Some(lines) = self.lyric_lines() {
            let lyric_hits = self.draw_lyrics(t, brush, lines, self.lyrics_position(&session), cy + 28.0, at(0.0), w_box, alpha);
            hits.extend(lyric_hits);
        }
        hits
    }

    /// A file's thumbnail in a rounded square (dark tile behind icons; the extension if
    /// there's no preview yet).
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_file_thumb(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, path: &str, x: f32, y: f32, size: f32, radius: f32, alpha: f32) {
        self.brush.SetColor(&rgb(0x1C1C1E, 1.0));
        self.brush.SetOpacity(alpha);
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(x, y, x + size, y + size), radiusX: radius, radiusY: radius }, brush);
        if let Some(image) = self.shelf_art.get(path).and_then(|p| self.image(t, p, p.size)) {
            gfx::rounded_image(t, &image, x, y, size, radius, alpha);
        } else if size > 24.0 * self.dpi_scale {
            let ext = std::path::Path::new(path).extension().map(|e| e.to_string_lossy().to_uppercase()).unwrap_or_default();
            self.brush.SetColor(&rgb(0x98989F, 1.0));
            self.gfx.text(t, &ext, &self.gfx.fonts.label_center, rect(x, y, x + size, y + size), brush);
        }
    }

    /// Files dragged over the notch: a dashed drop zone (design S1).
    pub(crate) unsafe fn draw_drop_zone(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let w = self.layout.0 * s;
        let h = self.layout.1 * s;
        let zone = rect(cx - w / 2.0 + 24.0 * s, 18.0 * s, cx + w / 2.0 - 24.0 * s, (h - 18.0 * s).max(19.0 * s));
        self.brush.SetOpacity(alpha * 0.12);
        self.brush.SetColor(&rgb(SHELF_BLUE, 1.0));
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: zone, radiusX: 18.0 * s, radiusY: 18.0 * s }, brush);
        self.brush.SetOpacity(alpha);
        self.gfx.dashed_round_rect(t, zone, 18.0 * s, 2.0 * s, brush);
        let mid = (zone.top + zone.bottom) / 2.0;
        self.gfx.icon(t, Icon::ArrowDown, cx, mid - 22.0 * s, 22.0 * s, brush);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.gfx.text(t, "Drop to keep on the shelf", &self.gfx.fonts.ring_value, rect(zone.left, mid - 6.0 * s, zone.right, mid + 12.0 * s), brush);
        self.brush.SetColor(&rgb(0x98989F, 1.0));
        self.gfx.text(t, if self.tall() { "Drag it back out any time" } else { "Drag it back out whenever you need it" }, &self.gfx.fonts.small_center, rect(zone.left, mid + 12.0 * s, zone.right, mid + 28.0 * s), brush);
    }

    /// Shelf page (design S1): "SHELF · N FILES" + Clear all, then a row of file tiles and
    /// a dashed slot inviting more drops.
    pub(crate) unsafe fn draw_shelf(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let w_box = self.w_box();
        let ox = cx - w_box / 2.0 * s;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| v * s;
        let mut hits: Vec<(D2D_RECT_F, Action)> = Vec::new();
        let hovered = |a: &Action| self.hover_action.as_ref() == Some(a);
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };

        let n = self.shelf.len();
        set(0x6E6E73, 1.0);
        if self.fancy() {
            set(0xFFFFFF, 1.0);
            let title = if n == 1 { "1 file".to_string() } else { format!("{n} files") };
            self.gfx.text(t, &title, &self.gfx.fonts.pill, rect(at(0.0), y(12.0), at(300.0), y(30.0)), brush);
        } else {
            let title = if n == 1 { "SHELF · 1 FILE".to_string() } else { format!("SHELF · {n} FILES") };
            self.gfx.text(t, &title, &self.gfx.fonts.kind, rect(at(0.0), y(12.0), at(300.0), y(30.0)), brush);
        }
        let clear = Action::ShelfClear;
        set(look::mix(0x98989F, 0xFFFFFF, self.hot(&clear)), 1.0);
        self.gfx.text(t, "Clear all", &self.gfx.fonts.time_right, rect(at(w_box - 90.0), y(12.0), at(w_box), y(30.0)), brush);
        let clear_w = self.gfx.measure("Clear all", &self.gfx.fonts.time_right) / s;
        self.gfx.icon(t, Icon::Close, at(w_box - clear_w - 9.0), y(21.0), y(10.0), brush);
        hits.push((rect(at(w_box - clear_w - 18.0), y(10.0), at(w_box), y(32.0)), clear));

        // Tiles: 80 wide, 12 apart; the thumbnail is 56 square, the name under it, in one row.
        // Down the narrow side card: one file per row, a small thumbnail with its name beside it.
        let side = self.prefs.edge.sideways();
        let (tile_w, gap, thumb) = if side { (w_box, 8.0, 40.0) } else { (80.0, 12.0, 56.0) };
        let slot_at = |slot: usize| if side { (0.0, 38.0 + slot as f32 * (thumb + gap)) } else { (slot as f32 * (tile_w + gap), 38.0) };
        let start = self.shelf_scroll.min(n.saturating_sub(SHELF_TILES));
        for (slot, (i, path)) in self.shelf.iter().enumerate().skip(start).take(SHELF_TILES).enumerate() {
            let (x, top) = slot_at(slot);
            let tx = if side { x } else { x + (tile_w - thumb) / 2.0 };
            let item = Action::ShelfItem(i);
            let remove = Action::ShelfRemove(i);
            let hot = hovered(&item) || hovered(&remove);
            // The file under the pointer lifts a little.
            let lift = 1.0 + 0.06 * self.hot(&item).max(self.hot(&remove)) * if self.fancy() { 1.0 } else { 0.0 };
            let outer = self.push_scale(t, lift, at(tx + thumb / 2.0), y(top + thumb / 2.0));
            self.draw_file_thumb(t, brush, path, at(tx), y(top), y(thumb), y(12.0), alpha);
            if hot {
                set(0xFFFFFF, 0.25);
                t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(at(tx), y(top), at(tx + thumb), y(top + thumb)), radiusX: y(12.0), radiusY: y(12.0) }, brush, y(1.5), None);
                // Remove button on the thumbnail's corner.
                let (rx, ry) = (tx + thumb - 2.0, top + 2.0);
                set(look::mix(0x3A3A3C, 0x636366, self.hot(&remove)), 1.0);
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(rx), Y: y(ry) }, radiusX: y(9.0), radiusY: y(9.0) }, brush);
                set(0xFFFFFF, 1.0);
                self.gfx.icon(t, Icon::Close, at(rx), y(ry), y(9.0), brush);
                hits.push((rect(at(rx - 10.0), y(ry - 10.0), at(rx + 10.0), y(ry + 10.0)), remove));
            }
            t.SetTransform(&outer);
            set(0xFFFFFF, 1.0);
            if side {
                self.gfx.text(t, &shelf::file_name(path), &self.gfx.fonts.bubble_text, rect(at(thumb + 10.0), y(top), at(w_box), y(top + thumb)), brush);
                hits.push((rect(at(0.0), y(top), at(w_box), y(top + thumb)), item));
            } else {
                self.gfx.text(t, &shelf::file_name(path), &self.gfx.fonts.small_center, rect(at(x), y(top + thumb + 4.0), at(x + tile_w), y(top + thumb + 20.0)), brush);
                hits.push((rect(at(x), y(top), at(x + tile_w), y(top + thumb + 20.0)), item));
            }
        }
        // Drop hint (or how many more there are, if the row scrolls).
        let (slot_x, top) = slot_at(SHELF_TILES);
        let slot_x = if side { slot_x } else { slot_x + (tile_w - thumb) / 2.0 };
        if side {
            set(0x6E6E73, 1.0);
            let more = n.saturating_sub(start + SHELF_TILES);
            let words = if more > 0 { format!("{more} more") } else { "Drop files here".to_string() };
            self.gfx.text(t, &words, &self.gfx.fonts.bubble_text, rect(at(thumb + 10.0), y(top), at(w_box), y(top + thumb)), brush);
        }
        let hint = rect(at(slot_x), y(top), at(slot_x + thumb), y(top + thumb));
        set(0x3A3A3C, 1.0);
        self.gfx.dashed_round_rect(t, hint, y(12.0), y(1.5), brush);
        let more = n.saturating_sub(start + SHELF_TILES);
        if more > 0 {
            set(0x98989F, 1.0);
            self.gfx.text(t, &format!("+{more}"), &self.gfx.fonts.ring_value, hint, brush);
        } else {
            set(0x6E6E73, 1.0);
            self.gfx.icon(t, Icon::ArrowDown, at(slot_x + thumb / 2.0), y(top + thumb / 2.0), y(16.0), brush);
        }
        hits
    }

    /// System page: CPU, RAM, GPU and SSD rings (like the battery ring), with details below.
    pub(crate) unsafe fn draw_system(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let w_box = self.w_box();
        let ox = cx - w_box / 2.0 * s;
        let at = |x: f32| ox + x * s;
        let gb = |bytes: u64| bytes as f64 / 1024f64.powi(3);
        let sys = &self.sys;

        let ram = (sys.ram_total > 0).then(|| sys.ram_used as f32 / sys.ram_total as f32);
        let ssd_used = (sys.disk_total > 0).then(|| 1.0 - sys.disk_free as f32 / sys.disk_total as f32);
        let ssd = self.drive_label();
        let columns: [(&str, u32, Option<f32>, String); 4] = [
            ("CPU", CPU_PINK, sys.cpu, if sys.cpu_name.is_empty() { "Processor".to_string() } else { sys.cpu_name.clone() }),
            ("RAM", RAM_LIME, ram, if sys.ram_total > 0 { format!("{:.1} / {:.0} GB", gb(sys.ram_used), gb(sys.ram_total)) } else { String::new() }),
            ("GPU", GPU_PURPLE, sys.gpu, if sys.gpu_name.is_empty() { "Graphics".to_string() } else { sys.gpu_name.clone() }),
            (&ssd, SSD_CYAN, ssd_used, if sys.disk_total > 0 { format!("{:.0} GB free", gb(sys.disk_free)) } else { String::new() }),
        ];
        // Four across, or two in the tall card; one per row down Classic's: ring, then name and detail.
        if self.prefs.edge.sideways() && !self.fancy() {
            let (r, width) = (20.0, 4.5);
            for (i, (label, colour, value, detail)) in columns.iter().enumerate() {
                let mid = 42.0 + i as f32 * 56.0;
                self.stagger(t, i);
                let value = &value.map(|v| self.fx_fill(look::fx_id(("sys", i)), v));
                let (x, y) = (at(r + 2.0), mid * s);
                let hot = self.over(("ring", i), &rect(at(0.0), (mid - 27.0) * s, at(w_box), (mid + 27.0) * s));
                let (r, width) = (r + 1.5 * hot, width + 1.5 * hot);
                self.brush.SetOpacity(alpha);
                self.brush.SetColor(&rgb(0x2C2C2E, 1.0));
                t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r * s, radiusY: r * s }, brush, width * s, None);
                self.brush.SetColor(&rgb(*colour, 1.0));
                if let Some(v) = value {
                    self.gfx.arc(t, x, y, r * s, width * s, *v, brush);
                }
                self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
                let text = value.map_or("–".to_string(), |v| format!("{}%", (v * 100.0).round() as u32));
                self.gfx.text(t, &text, &self.gfx.fonts.caption, rect(x - r * s, y - 8.0 * s, x + r * s, y + 8.0 * s), brush);
                let text_x = 2.0 * r + 14.0;
                self.brush.SetColor(&rgb(*colour, 1.0));
                self.gfx.text(t, label, &self.gfx.fonts.pill, rect(at(text_x), (mid - 18.0) * s, at(w_box), mid * s), brush);
                self.brush.SetColor(&rgb(0x98989F, 1.0));
                self.gfx.text(t, detail, &self.gfx.fonts.time, rect(at(text_x), mid * s, at(w_box), (mid + 16.0) * s), brush);
            }
            return Vec::new();
        }
        let tiles = self.fancy();
        let across = if self.tall() { 2 } else { 4 };
        let (col_w, gap) = if tiles { ((w_box - (across - 1) as f32 * head::GAP) / across as f32, head::GAP) } else { (w_box / 4.0, 0.0) };
        let (r, width) = (25.0, 5.0);
        for (i, (label, colour, value, detail)) in columns.iter().enumerate() {
            let x = (col_w + gap) * (i % across) as f32 + col_w / 2.0;
            let y = |v: f32| (v + (i / across) as f32 * (108.0 + head::GAP)) * s;
            self.stagger(t, i);
            let value = &value.map(|v| self.fx_fill(look::fx_id(("sys", i)), v));
            let all = rect(at(x - col_w / 2.0), y(8.0), at(x + col_w / 2.0), y(116.0));
            let hot = self.over(("ring", i), &all);
            if tiles {
                self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
                self.brush.SetOpacity((0.06 + 0.05 * hot) * alpha);
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: all, radiusX: head::TILE * s, radiusY: head::TILE * s }, brush);
            }
            let (r, width) = (r + 3.0 * hot, width + 2.0 * hot);
            self.brush.SetOpacity(alpha);
            self.brush.SetColor(&rgb(0x2C2C2E, 1.0));
            t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(x), Y: y(44.0) }, radiusX: r * s, radiusY: r * s }, brush, width * s, None);
            self.brush.SetColor(&rgb(*colour, 1.0));
            if let Some(v) = value {
                self.gfx.arc(t, at(x), y(44.0), r * s, width * s, *v, brush);
            }
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            let text = value.map_or("–".to_string(), |v| format!("{}%", (v * 100.0).round() as u32));
            self.gfx.text(t, &text, &self.gfx.fonts.ring_value, rect(at(x - r), y(34.0), at(x + r), y(54.0)), brush);
            self.brush.SetColor(&rgb(*colour, 1.0));
            self.gfx.text(t, label, &self.gfx.fonts.label_center, rect(at(x - col_w / 2.0), y(78.0), at(x + col_w / 2.0), y(92.0)), brush);
            self.brush.SetColor(&rgb(0x98989F, 1.0));
            self.gfx.text(t, detail, &self.gfx.fonts.small_center, rect(at(x - col_w / 2.0 + 8.0), y(92.0), at(x + col_w / 2.0 - 8.0), y(107.0)), brush);
        }
        if !tiles {
            return Vec::new();
        }
        let below = (108.0 + head::GAP) * (4 / across) as f32 + 8.0;
        self.draw_drives(t, brush, below, alpha);
        self.draw_usage(t, brush, below + self.drives_h(), alpha)
    }

    /// The drives beside the one Windows is on, as many as there's room for. Classic has only that one.
    pub(crate) fn drives(&self) -> &[stats::Drive] {
        let most = if !self.fancy() || !self.prefs.has(Part::Drives) { 0 } else if self.prefs.edge.sideways() { 6 } else { 10 };
        &self.sys.drives[..self.sys.drives.len().min(most)]
    }

    /// What the Windows drive is called: with others below it, its letter.
    pub(crate) fn drive_label(&self) -> String {
        if self.drives().is_empty() { "SSD".into() } else { format!("{}:", self.sys.letter) }
    }

    /// The box with the other drives, and the space over it.
    pub(crate) fn drives_h(&self) -> f32 {
        match self.drives().len() {
            0 => 0.0,
            n => head::GAP + n as f32 * DRIVE_H + 2.0 * DRIVE_PAD,
        }
    }

    /// One row each: letter, name, how full it is, and what's free. In line with the screen time's.
    unsafe fn draw_drives(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, top: f32, alpha: f32) {
        if self.drives().is_empty() {
            return;
        }
        let (s, w_box) = (self.dpi_scale, self.w_box());
        let ox = self.px_w as f32 / 2.0 - w_box / 2.0 * s;
        let (at, y) = (|x: f32| ox + x * s, |v: f32| (top + v) * s);
        let fonts = &self.gfx.fonts;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let round = |r: D2D_RECT_F, by: f32| t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: by * s, radiusY: by * s }, brush);
        self.stagger(t, 4);
        let whole = rect(at(0.0), y(0.0), at(w_box), y(self.drives_h() - head::GAP));
        set(0xFFFFFF, 0.06 + 0.05 * self.over("drives", &whole));
        round(whole, head::TILE);
        for (i, d) in self.drives().iter().enumerate() {
            let row = DRIVE_PAD + i as f32 * DRIVE_H;
            let mid = row + DRIVE_H / 2.0;
            set(SSD_CYAN, 1.0);
            self.gfx.text(t, &format!("{}:", d.letter), &fonts.pill, rect(at(17.0), y(row), at(46.0), y(row + DRIVE_H)), brush);
            set(0xFFFFFF, 1.0);
            // The bar's between the two, or in the tall card under them.
            let (name_end, x0, x1, bar, thick) = if self.tall() { (w_box - 92.0, 48.0, w_box - 14.0, row + DRIVE_H - 3.0, 1.5) } else { (200.0, 210.0, w_box - 104.0, mid, 3.0) };
            self.gfx.text(t, &d.name, &fonts.bubble_text, rect(at(48.0), y(row), at(name_end), y(row + DRIVE_H)), brush);
            set(0xFFFFFF, 0.1);
            round(rect(at(x0), y(bar - thick), at(x1), y(bar + thick)), thick);
            let used = self.fx_val(look::fx_id(("drive", d.letter)), d.used(), 0.0).clamp(0.02, 1.0);
            set(SSD_CYAN, 1.0);
            round(rect(at(x0), y(bar - thick), at(x0 + (x1 - x0) * used), y(bar + thick)), thick);
            set(0x98989F, 1.0);
            self.gfx.text(t, &format!("{} free", stats::room(d.free)), &fonts.time_right, rect(at(w_box - 104.0), y(row), at(w_box - 14.0), y(row + DRIVE_H)), brush);
        }
    }

    /// Slide to another page (wraps around), resizing the card to fit it.
    pub(crate) unsafe fn switch_page(&mut self, page: usize) {
        let count = self.page_count();
        self.slide_to(page % count.max(1), None);
    }

    /// One page forward (+1) or back (-1). The pages are a ring: forward from the last
    /// page slides on to Home, back from Home slides on to the last page.
    pub(crate) unsafe fn step_page(&mut self, dir: i32) {
        let count = self.page_count().max(1);
        let page = (self.page as i32 + dir).rem_euclid(count as i32) as usize;
        self.slide_to(page, Some(dir));
    }

    /// How many pages `i` is from the middle. From one tab to another further off it's straight there: the
    /// one that's left stands in for the new one's neighbour, and those between don't flash by.
    pub(crate) fn page_off(&self, i: usize, count: usize) -> f32 {
        let i = match self.jumped.filter(|_| !self.page_pos.is_settled()) {
            Some((from, beside)) if i == from => beside,
            Some((_, beside)) if i == beside => return count as f32,
            _ => i,
        };
        ring_offset(i, self.page_pos.value, count)
    }

    /// Slide to `page`, `dir` pages along the ring (or the shorter way round if None).
    pub(crate) unsafe fn slide_to(&mut self, page: usize, dir: Option<i32>) {
        let count = self.page_count();
        if page == self.page && ring_offset(page, self.page_pos.target, count).abs() < 0.001 {
            return;
        }
        let step = dir.unwrap_or_else(|| ring_offset(page, self.page_pos.target, count).round() as i32);
        self.jumped = None;
        if self.fancy() && step.abs() > 1 {
            let beside = page as i32 - step.signum();
            self.jumped = Some((self.page, beside.rem_euclid(count as i32) as usize));
            self.page_pos = Ease::new(beside as f32);
        }
        self.page = page;
        self.key_at = None;
        if self.focus.is_some_and(|f| f != field::Focus::Card) {
            self.focus = Some(field::Focus::Card); // its box is on the page that's left
        }
        self.picker = None;
        self.net_list = None;
        (self.cal, self.cal_day, self.sky_open) = (None, None, false);
        self.mixer = false;
        (self.mirror, self.layouts_open) = (None, false);
        self.clip_done = false;
        self.close_password();
        self.update_stats_wanted();
        self.page_opened();
        self.fx_turn(step);
        let to = if self.jumped.is_some() { page as f32 } else { self.page_pos.target + step as f32 };
        if self.fancy() { self.page_pos.glide(to) } else { self.page_pos.set_target(to) }
        self.last_page_switch = Instant::now();
        if self.prefs.last != self.page_kind() {
            self.prefs.last = self.page_kind();
            self.prefs.save();
        }
        self.hits.clear();
        self.set_hover_action(None);
        if self.hovered {
            self.set_expanded(true); // new height for this page
        } else {
            self.start_animation();
        }
    }
}

/// A row of the System page's other drives, and the space over and under them.
const DRIVE_H: f32 = 27.0;
const DRIVE_PAD: f32 = 8.0;

/// Width of the "+N" pill for source tabs that don't fit, gap included (design pixels).
const MORE_TABS_W: f32 = 36.0;

/// How many source tabs fit in `avail` (each width includes its gap), keeping room for the
/// "+N" pill while some are left over. The shown tab (the first) always stays.
fn fit_tabs(widths: &[f32], avail: f32, more_w: f32) -> usize {
    let mut x = 0.0;
    for (i, w) in widths.iter().enumerate() {
        let need = if i + 1 < widths.len() { w + more_w } else { *w };
        if i > 0 && x + need > avail {
            return i;
        }
        x += w;
    }
    widths.len()
}

#[cfg(test)]
#[path = "tests/pages.rs"]
mod tests;
