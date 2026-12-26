//! The open notch on a left or right edge: a strip down the edge, one column of round items
//! (rings with an icon or label inside, the value under it). Settings and the device / Wi-Fi
//! lists need room, so for those the strip widens into the tall side card (pages.rs).

use super::*;
use crate::pages::ring_offset;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

/// The strip's width (design pixels).
pub(crate) const STRIP_W: f32 = 92.0;
/// Room at the bottom for the page dots and up/down arrows.
const STRIP_BOTTOM: f32 = 44.0;
/// Rings and round buttons.
const RING_R: f32 = 24.0;
const RING_W: f32 = 5.0;
const BUTTON_R: f32 = 19.0;
/// One of the other drives on System: its letter and what's free, and how full it is below.
const DRIVE_H: f32 = 30.0;
/// Extra height on Controls for the new look's quick toggles.
pub(crate) const QUICK_ROWS: f32 = 54.0;
/// Entrance (look.rs): things this far apart down the strip come in one after the other.
const ITEM_PX: f32 = 58.0;

/// Each page's column on the strip, page arrows included (design pixels).
pub(crate) fn strip_height(page: Page) -> f32 {
    match page {
        Page::Home => 446.0,
        Page::Music => 430.0,
        Page::Controls => 592.0,
        Page::Shelf => 590.0,
        Page::Network => 322.0,
        Page::System | Page::Claude | Page::Codex | Page::Copilot | Page::Antigravity | Page::Clipboard | Page::Timer | Page::Todo | Page::Notes => 470.0,
    }
}

impl App {
    /// A page's column on the strip in the current look.
    pub(crate) fn strip_h(&self, page: Page) -> f32 {
        strip_height(page) + match page {
            Page::Controls if self.fancy() => QUICK_ROWS,
            Page::System if !self.drives().is_empty() => self.drives().len() as f32 * DRIVE_H + 6.0,
            _ => 0.0,
        }
    }

    /// Curve where the notch meets its edge: bigger on a side edge, so the strip flows out of it.
    pub(crate) fn shoulder(&self) -> f32 {
        if self.pill() { 0.0 } else if self.prefs.edge.sideways() { SIDE_SHOULDER } else { SHOULDER }
    }

    /// Is the open notch the strip right now (a side edge, nothing that needs room)?
    pub(crate) fn side_strip(&self) -> bool {
        self.prefs.edge.sideways()
            && !self.in_settings
            && match self.page_kind() {
                Page::Home => self.cal.is_none(), // the month needs the wider side card
                Page::Controls => self.picker.is_none() && !self.mixer,
                Page::Music => self.lyric_lines().is_none(), // lyrics need the wider side card
                Page::Network => self.net_list.is_none(),
                Page::Claude | Page::Codex | Page::Copilot | Page::Antigravity | Page::Clipboard | Page::Timer | Page::Todo | Page::Notes => false,
                _ => true,
            }
    }

    /// One page's column. Everything is centred on the strip.
    pub(crate) unsafe fn draw_strip_page(&self, page: Page, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        match page {
            Page::Home => self.strip_home(t, brush, alpha),
            Page::Music => self.strip_music(t, brush, alpha),
            Page::Controls => self.strip_controls(t, brush, alpha),
            Page::Shelf => self.strip_shelf(t, brush, alpha),
            Page::Network => self.strip_network(t, brush, alpha),
            Page::System | Page::Claude | Page::Codex | Page::Copilot | Page::Antigravity | Page::Clipboard | Page::Timer | Page::Todo | Page::Notes => self.strip_system(t, brush, alpha),
        }
    }

    /// A line of text centred on the strip, `top`..`bottom` (design pixels).
    unsafe fn strip_text(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, text: &str, font: &IDWriteTextFormat, top: f32, bottom: f32) {
        let (s, cx) = (self.dpi_scale, self.px_w as f32 / 2.0);
        self.stagger(t, (top / ITEM_PX) as usize);
        self.centred_text(text, font, cx - (STRIP_W / 2.0 - 6.0) * s, cx + (STRIP_W / 2.0 - 6.0) * s, top * s, bottom * s, t, brush);
    }

    /// A round button, icon in the middle (lighter when hovered). No action: shown, not clickable.
    #[allow(clippy::too_many_arguments)]
    unsafe fn strip_button(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, cy: f32, icon: Icon, fill: u32, icon_colour: u32, action: Option<Action>, alpha: f32, hits: &mut Vec<(D2D_RECT_F, Action)>) {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        self.stagger(t, (cy / ITEM_PX) as usize);
        let r = BUTTON_R * action.as_ref().map_or(1.0, |a| self.give(a));
        let hot = action.is_some() && self.hover_action == action;
        self.brush.SetOpacity(alpha * if hot { 0.85 } else { 1.0 });
        self.brush.SetColor(&rgb(if hot && fill == 0x1C1C1E { 0x2C2C2E } else { fill }, 1.0));
        t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy * s }, radiusX: r * s, radiusY: r * s }, brush);
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(icon_colour, 1.0));
        self.gfx.icon(t, icon, cx, cy * s, 17.0 * s, brush);
        if let Some(action) = action {
            hits.push((rect(cx - (r + 6.0) * s, (cy - r - 3.0) * s, cx + (r + 6.0) * s, (cy + r + 3.0) * s), action));
        }
    }

    /// A ring with something inside (an icon, or a label in `colour`), the value under it.
    #[allow(clippy::too_many_arguments)]
    unsafe fn strip_ring(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, cy: f32, value: Option<f32>, colour: u32, inside: std::result::Result<Icon, &str>, under: &str, alpha: f32) {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let hot = self.over(("strip", cy as i32), &rect(cx - 40.0 * s, (cy - RING_R - 4.0) * s, cx + 40.0 * s, (cy + RING_R + 25.0) * s));
        let (r, width) = ((RING_R + 1.5 * hot) * s, (RING_W + 1.5 * hot) * s);
        self.stagger(t, (cy / ITEM_PX) as usize);
        let value = value.map(|v| self.fx_fill(look::fx_id(("strip", cy as i32)), v));
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(0x2C2C2E, 1.0));
        t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy * s }, radiusX: r, radiusY: r }, brush, width, None);
        self.brush.SetColor(&rgb(colour, 1.0));
        if let Some(v) = value {
            self.gfx.arc(t, cx, cy * s, r, width, v, brush);
        }
        match inside {
            Ok(icon) => self.gfx.icon(t, icon, cx, cy * s, 18.0 * s, brush),
            Err(label) => self.gfx.text(t, label, &self.gfx.fonts.label_center, rect(cx - r, (cy - 8.0) * s, cx + r, (cy + 8.0) * s), brush),
        }
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.strip_text(t, brush, under, &self.gfx.fonts.ring_value, cy + RING_R + 7.0, cy + RING_R + 25.0);
    }

    /// Home: hours over minutes (big) and AM/PM, the weekday, date and month, the battery ring
    /// with its % and status, the waveform while music plays, camera/mic in use.
    unsafe fn strip_home(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let fonts = &self.gfx.fonts;
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        let (hours, minutes) = self.clock.short.split_once(':').unwrap_or((self.clock.short.as_str(), ""));
        self.strip_text(t, brush, hours, &fonts.clock_big, 20.0, 60.0);
        self.strip_text(t, brush, minutes, &fonts.clock_big, 56.0, 96.0);
        self.brush.SetColor(&rgb(0x98989F, 1.0));
        self.strip_text(t, brush, &self.clock.marker, &fonts.marker, 94.0, 110.0);
        self.brush.SetColor(&rgb(DAY_RED, 1.0));
        self.strip_text(t, brush, &self.clock.weekday_short, &fonts.date_day, 114.0, 130.0);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.strip_text(t, brush, &self.clock.day, &fonts.tile_number, 128.0, 158.0);
        self.brush.SetColor(&rgb(0x98989F, 1.0));
        self.strip_text(t, brush, &self.clock.month, &fonts.date, 158.0, 174.0);
        let half = (STRIP_W / 2.0 - 8.0) * s;
        hits.push((rect(cx - half, 112.0 * s, cx + half, 176.0 * s), Action::CalToggle));
        if let Some(b) = &self.battery {
            let inside = if b.charging { Ok(Icon::Bolt) } else { Err("") };
            self.strip_ring(t, brush, 214.0, Some(b.percent as f32 / 100.0), Self::battery_colour(b), inside, &format!("{}%", b.percent), alpha);
            let status = if b.charging {
                "Charging".to_string()
            } else if b.saver {
                "Saver".to_string()
            } else if let Some(secs) = b.seconds_left {
                let (h, m) = (secs / 3600, (secs / 60) % 60);
                if h > 0 { format!("{h}h {m}m") } else { format!("{m}m left") }
            } else {
                "On battery".to_string()
            };
            self.brush.SetColor(&rgb(0x98989F, 1.0));
            self.strip_text(t, brush, &status, &fonts.small_center, 262.0, 276.0);
        }
        let wave_w = WAVE_BARS as f32 * 4.5 * s;
        self.draw_open_waveform(t, brush, cx + wave_w / 2.0, 300.0 * s, alpha);
        // Camera / mic in use: round badges (hover one to see who), "IN USE" under them.
        let items = self.privacy_colours();
        if !items.is_empty() {
            let (size, gap, cy) = (28.0, 6.0, 334.0);
            let total = items.len() as f32 * size + (items.len() - 1) as f32 * gap;
            let mut x = -total / 2.0 + size / 2.0;
            for (colour, icon, flag) in items {
                let action = Action::Privacy(flag);
                let hot = self.hover_action.as_ref() == Some(&action);
                let (px, py) = (cx + x * s, cy * s);
                self.brush.SetColor(&rgb(colour, 1.0));
                self.brush.SetOpacity(alpha * if hot { 0.28 } else { 0.16 });
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: px, Y: py }, radiusX: size / 2.0 * s, radiusY: size / 2.0 * s }, brush);
                self.brush.SetOpacity(alpha);
                self.gfx.icon(t, icon, px, py, 15.0 * s, brush);
                hits.push((rect(px - size / 2.0 * s, py - size / 2.0 * s, px + size / 2.0 * s, py + size / 2.0 * s), action));
                x += size + gap;
            }
            self.brush.SetColor(&rgb(0x6E6E73, 1.0));
            self.strip_text(t, brush, "IN USE", &fonts.caption, 352.0, 364.0);
        }
        hits
    }

    /// Music: the app (tap to switch apps), art, title and artist, a seek bar with its times,
    /// play/pause, previous and next, shuffle and repeat (when the app has them).
    unsafe fn strip_music(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let Some(session) = self.current().filter(|s| s.status != Status::Stopped).cloned() else { return hits };
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let fonts = &self.gfx.fonts;
        let half = STRIP_W / 2.0 - 8.0;
        // The app: green dot while playing; with more apps loaded, a tap switches to the next.
        let tabs = self.tabs();
        let name = if tabs.len() > 1 { format!("{} ›", session.app_name) } else { session.app_name.clone() };
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(if session.status == Status::Playing { 0x22C55E } else { 0xA1A1AA }, 1.0));
        self.strip_text(t, brush, &name, &fonts.caption, 20.0, 34.0);
        if let Some(next) = tabs.get(1) {
            hits.push((rect(cx - half * s, 16.0 * s, cx + half * s, 38.0 * s), Action::Tab(next.id.clone())));
        }
        let art = 68.0;
        self.draw_art(t, brush, &session, cx - art / 2.0 * s, 42.0 * s, art * s, 14.0 * s, alpha, true);
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.strip_text(t, brush, &session.title, &fonts.pill, 116.0, 134.0);
        match &self.notice {
            Some(notice) => {
                self.brush.SetColor(&rgb(0xFBBF24, 1.0));
                self.strip_text(t, brush, notice, &fonts.small_center, 134.0, 150.0);
            }
            None => {
                self.brush.SetColor(&rgb(0xA1A1AA, 1.0));
                self.strip_text(t, brush, &session.artist, &fonts.small_center, 134.0, 150.0);
            }
        }
        // Seek bar (live streams have no length: no bar), the times under its ends.
        if session.duration > 0.0 {
            let position = session.position_now();
            let progress = (position / session.duration).clamp(0.0, 1.0) as f32;
            let (x0, x1, y) = (cx - half * s, cx + half * s, 162.0 * s);
            self.brush.SetColor(&rgb(0x3F3F46, 1.0));
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(x0, y - 2.0 * s, x1, y + 2.0 * s), radiusX: 2.0 * s, radiusY: 2.0 * s }, brush);
            let fill_x = x0 + (x1 - x0) * progress;
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            if progress > 0.0 {
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(x0, y - 2.0 * s, fill_x, y + 2.0 * s), radiusX: 2.0 * s, radiusY: 2.0 * s }, brush);
            }
            let seek = Action::Seek { x0, x1 };
            let knob = if session.can_seek && self.hover_action.as_ref() == Some(&seek) { 5.0 } else { 4.0 };
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: fill_x, Y: y }, radiusX: knob * s, radiusY: knob * s }, brush);
            if session.can_seek {
                hits.push((rect(x0 - 4.0 * s, y - 9.0 * s, x1 + 4.0 * s, y + 9.0 * s), seek));
            }
            self.brush.SetColor(&rgb(0xA1A1AA, 1.0));
            self.gfx.text(t, &format_time(position), &fonts.kind, rect(x0, 168.0 * s, cx, 180.0 * s), brush);
            let left = time_left(position, session.duration);
            let left_w = self.gfx.measure(&left, &fonts.kind) + 1.0;
            self.gfx.text(t, &left, &fonts.kind, rect(x1 - left_w, 168.0 * s, x1, 180.0 * s), brush);
        }
        // Play/pause: white circle, black icon; then previous and next.
        let icon = if session.status == Status::Playing { Icon::Pause } else { Icon::Play };
        let pp = session.can_play_pause.then_some(Action::PlayPause);
        self.strip_button(t, brush, 212.0, icon, 0xFFFFFF, 0x000000, pp, alpha * if session.can_play_pause { 1.0 } else { 0.3 }, &mut hits);
        for (cy, icon, action, enabled) in [(258.0, Icon::Previous, Action::Previous, session.can_prev), (300.0, Icon::Next, Action::Next, session.can_next)] {
            self.strip_button(t, brush, cy, icon, 0x1C1C1E, 0xFFFFFF, enabled.then_some(action), alpha * if enabled { 1.0 } else { 0.3 }, &mut hits);
        }
        // Shuffle and repeat, side by side, only for apps that report them (dot = on).
        let pair = [(session.shuffle.map(|on| (Icon::Shuffle, Action::Shuffle, on)), -18.0), (session.repeat.map(|m| (Icon::Repeat, Action::Repeat, m != Repeat::Off)), 18.0)];
        for (item, dx) in pair {
            let Some((icon, action, on)) = item else { continue };
            let (x, y) = (cx + dx * s, 342.0 * s);
            let hot = self.hover_action.as_ref() == Some(&action);
            if hot {
                self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
                self.brush.SetOpacity(alpha * 0.12);
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: 15.0 * s, radiusY: 15.0 * s }, brush);
            }
            self.brush.SetOpacity(alpha);
            self.brush.SetColor(&rgb(if on { 0xFFFFFF } else { 0xA1A1AA }, 1.0));
            self.gfx.icon(t, icon, x, y, 15.0 * s, brush);
            if on {
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y + 12.0 * s }, radiusX: 1.5 * s, radiusY: 1.5 * s }, brush);
            }
            if action == Action::Repeat && session.repeat == Some(Repeat::One) {
                self.gfx.text(t, "1", &fonts.badge, rect(x - 4.0 * s, y - 4.0 * s, x + 4.0 * s, y + 4.0 * s), brush);
            }
            hits.push((rect(x - 16.0 * s, y - 16.0 * s, x + 16.0 * s, y + 16.0 * s), action));
        }
        hits
    }

    /// Controls: tall volume and brightness sliders (drag up and down), then mute, output and
    /// input buttons. A picker opens its device list in the wider side card.
    unsafe fn strip_controls(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let muted = self.sound.muted;
        let sliders = [
            (26.0, self.sound.volume, if muted { 0x8E8E93 } else { 0xFFFFFF }, if muted { Icon::Mute } else { Icon::Speaker }, true),
            (198.0, self.level(Hud::Brightness), BRIGHT_YELLOW, Icon::Sun, self.bright_supported),
        ];
        for (i, (top, level, fill, icon, enabled)) in sliders.into_iter().enumerate() {
            let a = alpha * if enabled { 1.0 } else { 0.4 };
            let bottom = top + 110.0;
            let (half, r) = (15.0 * s, 15.0 * s);
            self.brush.SetOpacity(a);
            self.brush.SetColor(&rgb(0x2C2C2E, 1.0));
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(cx - half, top * s, cx + half, bottom * s), radiusX: r, radiusY: r }, brush);
            let filled = (bottom - top) * s * level.clamp(0.0, 1.0);
            if filled > 0.5 {
                let r = r.min(filled / 2.0);
                self.brush.SetColor(&rgb(fill, 1.0));
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(cx - half, bottom * s - filled, cx + half, bottom * s), radiusX: r, radiusY: r }, brush);
            }
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            self.gfx.icon(t, icon, cx, (bottom + 18.0) * s, 16.0 * s, brush);
            let text = if i == 0 && muted { "Muted".to_string() } else { format!("{}%", (level * 100.0).round() as u32) };
            self.brush.SetColor(&rgb(0x98989F, 1.0));
            self.strip_text(t, brush, &text, &self.gfx.fonts.ring_value, bottom + 30.0, bottom + 48.0);
            if enabled {
                // Drag up and down: x0 → x1 runs bottom → top.
                let (x0, x1) = (bottom * s, top * s);
                let action = if i == 0 { Action::Volume { x0, x1, vertical: true } } else { Action::Brightness { x0, x1, vertical: true } };
                hits.push((rect(cx - 24.0 * s, top * s, cx + 24.0 * s, bottom * s), action));
            }
        }
        let (fill, icon_colour) = if muted { (0xFFFFFF, 0x000000) } else { (0x1C1C1E, 0xFFFFFF) };
        self.strip_button(t, brush, 384.0, Icon::Mute, fill, icon_colour, Some(Action::Mute), alpha, &mut hits);
        // Output and input, each with its device's name under it.
        let output = self.sound.output_name();
        self.strip_button(t, brush, 432.0, device_icon(&output), 0x1C1C1E, 0xFFFFFF, Some(Action::Picker { input: false }), alpha, &mut hits);
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(0x98989F, 1.0));
        self.strip_text(t, brush, &output, &self.gfx.fonts.caption, 454.0, 467.0);
        let input = self.sound.input_name();
        self.strip_button(t, brush, 494.0, Icon::Mic, 0x1C1C1E, 0xFFFFFF, Some(Action::Picker { input: true }), alpha, &mut hits);
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(0x98989F, 1.0));
        self.strip_text(t, brush, &input, &self.gfx.fonts.caption, 516.0, 529.0);
        if self.fancy() {
            // The quick toggles, two by two (the app list opens in the side card).
            for (i, (action, icon, _, on)) in self.quick_items().into_iter().take(4).enumerate() {
                self.stagger(t, 9 + i / 2);
                let (x, y) = (cx + if i % 2 == 0 { -17.0 } else { 17.0 } * s, (551.0 + (i / 2) as f32 * 31.0) * s);
                let r = 13.5 * s * self.give(&action);
                let lit = self.fx_lit(look::kept(("strip-quick", i)), on);
                self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
                self.brush.SetOpacity(alpha * (0.1 + 0.08 * self.hot(&action) + 0.8 * lit));
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r }, brush);
                self.brush.SetOpacity(alpha);
                self.brush.SetColor(&rgb(look::on_white(lit), 1.0));
                self.gfx.icon(t, icon, x, y, 13.0 * s, brush);
                hits.push((rect(x - 15.0 * s, y - 15.0 * s, x + 15.0 * s, y + 15.0 * s), action));
            }
        }
        hits
    }

    /// Shelf: a clear-all button, then the files' thumbnails down the strip and a drop slot.
    unsafe fn strip_shelf(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let hovered = |a: &Action| self.hover_action.as_ref() == Some(a);
        let clear = Action::ShelfClear;
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(look::mix(0x1C1C1E, 0x3A3A3C, self.hot(&clear)), 1.0));
        t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: 38.0 * s }, radiusX: 13.0 * s, radiusY: 13.0 * s }, brush);
        self.brush.SetColor(&rgb(0x98989F, 1.0));
        self.gfx.icon(t, Icon::Close, cx, 38.0 * s, 11.0 * s, brush);
        hits.push((rect(cx - 17.0 * s, 22.0 * s, cx + 17.0 * s, 54.0 * s), clear));
        let n = self.shelf.len();
        self.brush.SetColor(&rgb(0x6E6E73, 1.0));
        self.strip_text(t, brush, &if n == 1 { "1 FILE".to_string() } else { format!("{n} FILES") }, &self.gfx.fonts.kind, 56.0, 68.0);

        let (thumb, step, first) = (56.0, 80.0, 76.0);
        let start = self.shelf_scroll.min(n.saturating_sub(SHELF_TILES));
        let x = cx - thumb / 2.0 * s;
        for (slot, (i, path)) in self.shelf.iter().enumerate().skip(start).take(SHELF_TILES).enumerate() {
            let top = first + slot as f32 * step;
            let (item, remove) = (Action::ShelfItem(i), Action::ShelfRemove(i));
            self.draw_file_thumb(t, brush, path, x, top * s, thumb * s, 12.0 * s, alpha);
            if hovered(&item) || hovered(&remove) {
                self.brush.SetOpacity(alpha * 0.25);
                self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
                t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(x, top * s, x + thumb * s, (top + thumb) * s), radiusX: 12.0 * s, radiusY: 12.0 * s }, brush, 1.5 * s, None);
                let (rx, ry) = (x + (thumb - 2.0) * s, (top + 2.0) * s);
                self.brush.SetOpacity(alpha);
                self.brush.SetColor(&rgb(look::mix(0x3A3A3C, 0x636366, self.hot(&remove)), 1.0));
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: rx, Y: ry }, radiusX: 9.0 * s, radiusY: 9.0 * s }, brush);
                self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
                self.gfx.icon(t, Icon::Close, rx, ry, 9.0 * s, brush);
                hits.push((rect(rx - 10.0 * s, ry - 10.0 * s, rx + 10.0 * s, ry + 10.0 * s), remove));
            }
            self.brush.SetOpacity(alpha);
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            self.strip_text(t, brush, &shelf::file_name(path), &self.gfx.fonts.caption, top + thumb + 3.0, top + thumb + 16.0);
            hits.push((rect(x, top * s, x + thumb * s, (top + thumb + 16.0) * s), item));
        }
        // Drop slot (or how many more files there are).
        let top = first + SHELF_TILES as f32 * step;
        let slot = rect(x, top * s, x + thumb * s, (top + thumb) * s);
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(0x3A3A3C, 1.0));
        self.gfx.dashed_round_rect(t, slot, 12.0 * s, 1.5 * s, brush);
        let more = n.saturating_sub(start + SHELF_TILES);
        if more > 0 {
            self.brush.SetColor(&rgb(0x98989F, 1.0));
            self.gfx.text(t, &format!("+{more}"), &self.gfx.fonts.ring_value, slot, brush);
        } else {
            self.brush.SetColor(&rgb(0x6E6E73, 1.0));
            self.gfx.icon(t, Icon::ArrowDown, cx, (top + thumb / 2.0) * s, 16.0 * s, brush);
        }
        hits
    }

    /// Network: Wi-Fi and Bluetooth as round switches (blue when on), each with a button
    /// under it that opens its list in the wider side card.
    unsafe fn strip_network(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let wifi_on = self.radio_state.wifi.unwrap_or(self.wifi_state.available);
        let bt_on = self.radio_state.bluetooth.unwrap_or(self.bt_state.available);
        let wifi_sub = if !wifi_on || !self.wifi_state.available {
            "Off".to_string()
        } else if let Some(j) = &self.wifi_state.joining {
            format!("Joining {j}…")
        } else {
            self.wifi_state.connected().map_or("Not connected".to_string(), |n| n.ssid.clone())
        };
        let connected: Vec<&bluetooth::Device> = self.bt_state.devices.iter().filter(|d| d.connected).collect();
        let bt_sub = if !bt_on || !self.bt_state.available {
            "Off".to_string()
        } else {
            match connected.len() {
                0 => "Not connected".to_string(),
                1 => connected[0].name.clone(),
                n => format!("{n} devices"),
            }
        };
        let items = [
            (54.0, false, Icon::Wifi, "Wi-Fi", wifi_sub, wifi_on, self.radio_state.wifi.is_some()),
            (184.0, true, Icon::Bluetooth, "Bluetooth", bt_sub, bt_on, self.radio_state.bluetooth.is_some()),
        ];
        for (cy, bt, icon, name, sub, on, switchable) in items {
            // The round switch (just opens the list where Windows won't let us switch it).
            let action = if switchable { Action::Radio { bt } } else { Action::NetList { bt } };
            let hot = self.hover_action.as_ref() == Some(&action);
            let r = RING_R;
            self.brush.SetOpacity(alpha * if hot { 0.85 } else { 1.0 });
            self.brush.SetColor(&rgb(if on { WIFI_BLUE } else { 0x3A3A3C }, 1.0));
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy * s }, radiusX: r * s, radiusY: r * s }, brush);
            self.brush.SetOpacity(alpha);
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            self.draw_net_icon(t, icon, on, cx, cy * s, 22.0 * s, brush);
            hits.push((rect(cx - (r + 4.0) * s, (cy - r - 4.0) * s, cx + (r + 4.0) * s, (cy + r + 4.0) * s), action));
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            self.strip_text(t, brush, name, &self.gfx.fonts.small_center, cy + r + 6.0, cy + r + 22.0);
            self.brush.SetColor(&rgb(0x98989F, 1.0));
            self.strip_text(t, brush, &sub, &self.gfx.fonts.caption, cy + r + 22.0, cy + r + 35.0);
            // List button.
            let list = Action::NetList { bt };
            let ly = cy + r + 50.0;
            self.brush.SetColor(&rgb(if self.hover_action.as_ref() == Some(&list) { 0xFFFFFF } else { 0x6E6E73 }, 1.0));
            self.gfx.icon(t, Icon::ChevronDown, cx, ly * s, 13.0 * s, brush);
            hits.push((rect(cx - 20.0 * s, (ly - 12.0) * s, cx + 20.0 * s, (ly + 12.0) * s), list));
        }
        hits
    }

    /// System: CPU, RAM, GPU and SSD rings down the strip, the % under each.
    unsafe fn strip_system(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let sys = &self.sys;
        let ram = (sys.ram_total > 0).then(|| sys.ram_used as f32 / sys.ram_total as f32);
        let ssd = (sys.disk_total > 0).then(|| 1.0 - sys.disk_free as f32 / sys.disk_total as f32);
        let gb = |bytes: u64| bytes as f64 / 1024f64.powi(3);
        let label = self.drive_label();
        let rings = [
            ("CPU", CPU_PINK, sys.cpu, sys.cpu_name.clone()),
            ("RAM", RAM_LIME, ram, if sys.ram_total > 0 { format!("{:.1} / {:.0} GB", gb(sys.ram_used), gb(sys.ram_total)) } else { String::new() }),
            ("GPU", GPU_PURPLE, sys.gpu, sys.gpu_name.clone()),
            (label.as_str(), SSD_CYAN, ssd, if sys.disk_total > 0 { format!("{:.0} GB free", gb(sys.disk_free)) } else { String::new() }),
        ];
        for (i, (label, colour, value, detail)) in rings.into_iter().enumerate() {
            let cy = 52.0 + i as f32 * 100.0;
            let under = value.map_or("–".to_string(), |v| format!("{}%", (v * 100.0).round() as u32));
            self.strip_ring(t, brush, cy, value, colour, Err(label), &under, alpha);
            self.brush.SetColor(&rgb(0x98989F, 1.0));
            self.strip_text(t, brush, &detail, &self.gfx.fonts.caption, cy + RING_R + 25.0, cy + RING_R + 38.0);
        }
        let (s, cx, half) = (self.dpi_scale, self.px_w as f32 / 2.0, STRIP_W / 2.0 - 12.0);
        for (i, d) in self.drives().iter().enumerate() {
            let top = 352.0 + RING_R + 48.0 + i as f32 * DRIVE_H;
            self.stagger(t, 7 + i);
            let line = rect(cx - half * s, top * s, cx + half * s, (top + 14.0) * s);
            let bar = |to: f32| t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(cx - half * s, (top + 17.0) * s, cx + (to * 2.0 - 1.0) * half * s, (top + 21.0) * s), radiusX: 2.0 * s, radiusY: 2.0 * s }, brush);
            self.brush.SetOpacity(alpha);
            self.brush.SetColor(&rgb(SSD_CYAN, 1.0));
            self.gfx.text(t, &format!("{}:", d.letter), &self.gfx.fonts.time, line, brush);
            self.brush.SetColor(&rgb(0x98989F, 1.0));
            self.gfx.text(t, &stats::room(d.free), &self.gfx.fonts.time_right, line, brush);
            self.brush.SetColor(&rgb(0x2C2C2E, 1.0));
            bar(1.0);
            self.brush.SetColor(&rgb(SSD_CYAN, 1.0));
            bar(self.fx_val(look::fx_id(("drive", d.letter)), d.used(), 0.0).clamp(0.04, 1.0));
        }
        Vec::new()
    }

    /// The strip's frame: the pin on top; at the bottom the page dots and up/down arrows,
    /// and on Home the settings button above them.
    pub(crate) unsafe fn draw_strip_chrome(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32, count: usize, pos: f32, hits: &mut Vec<(D2D_RECT_F, Action)>) {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let h = self.layout.1 * s;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        // Pin, in the top corner away from the edge.
        let pin = Action::Pin;
        let px = cx + (STRIP_W / 2.0 - 16.0) * s * if self.prefs.edge == Edge::Left { 1.0 } else { -1.0 };
        set(if self.pinned { 0xFFFFFF } else { look::mix(0x636366, 0xFFFFFF, self.hot(&pin)) }, 1.0);
        self.gfx.icon(t, if self.pinned { Icon::PinSolid } else { Icon::Pin }, px, 14.0 * s, 12.0 * s, brush);
        hits.insert(0, (rect(px - 13.0 * s, 0.0, px + 13.0 * s, 26.0 * s), pin));

        // Settings, on Home (fades with the slide).
        let home_near = (1.0 - ring_offset(0, pos, count.max(1)).abs()).clamp(0.0, 1.0);
        if home_near > 0.01 && !self.gear_in_bar() {
            let gear = Action::OpenSettings;
            let cy = h - 68.0 * s;
            set(look::mix(0x1C1C1E, 0x3A3A3C, self.hot(&gear)), home_near);
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: 17.0 * s, radiusY: 17.0 * s }, brush);
            set(0xFFFFFF, home_near);
            self.gfx.icon(t, Icon::Gear, cx, cy, 16.0 * s, brush);
            if self.update_waits() {
                self.draw_dot(t, brush, (cx + 6.0 * s, cy - 6.0 * s), home_near);
            }
            if home_near > 0.999 {
                hits.insert(0, (rect(cx - 20.0 * s, cy - 20.0 * s, cx + 20.0 * s, cy + 20.0 * s), gear));
            }
        }
        if count < 2 {
            return;
        }
        // Page dots: the current page a wider pill. More than eight are smaller, to fit.
        let k = ((STRIP_W - 8.0) / (count as f32 * 10.0 + 4.0)).min(1.0) * s;
        let (dot, wide, gap) = (5.0 * k, 14.0 * k, 5.0 * k);
        let widths: Vec<f32> = (0..count).map(|i| dot + (wide - dot) * (1.0 - ring_offset(i, pos, count).abs()).clamp(0.0, 1.0)).collect();
        let total: f32 = widths.iter().sum::<f32>() + gap * (count - 1) as f32;
        let (mut x, y) = (cx - total / 2.0, h - (STRIP_BOTTOM - 8.0) * s);
        for (i, w) in widths.iter().enumerate() {
            let near = (1.0 - ring_offset(i, pos, count).abs()).clamp(0.0, 1.0);
            set(if near > 0.5 { 0xFFFFFF } else { 0x636366 }, 1.0);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(x, y - dot / 2.0, x + w, y + dot / 2.0), radiusX: dot / 2.0, radiusY: dot / 2.0 }, brush);
            x += w + gap;
        }
        // Up / down (the down chevron, flipped for up), as the pages slide along the edge.
        let cy = h - 15.0 * s;
        for (action, dx) in [(Action::PagePrev, -16.0), (Action::PageNext, 16.0)] {
            let ix = cx + dx * s;
            let hot = self.hot(&action);
            set(look::mix(0x636366, 0xFFFFFF, hot), 0.8 + 0.2 * hot);
            if action == Action::PagePrev {
                t.SetTransform(&(Matrix3x2::rotation_around(180.0, Vector2 { X: ix, Y: cy }) * self.view));
            }
            self.gfx.icon(t, Icon::ChevronDown, ix, cy, 13.0 * s, brush);
            t.SetTransform(&self.view);
            hits.push((rect(ix - 15.0 * s, cy - 12.0 * s, ix + 15.0 * s, cy + 12.0 * s), action));
        }
    }
}

#[cfg(test)]
#[path = "tests/strip.rs"]
mod tests;
