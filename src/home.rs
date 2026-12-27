//! The closed notch and the Home view: clock, now playing, privacy dots and bubble, and the volume/brightness pill.

use super::*;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

impl App {
    /// Battery ring colour: green charging, red low, yellow battery saver, else white.
    pub(crate) fn battery_colour(b: &sysinfo::Battery) -> u32 {
        if b.charging {
            0x30D158
        } else if b.percent <= 20 {
            0xFF453A
        } else if b.saver {
            0xFFD60A
        } else {
            0xFFFFFF
        }
    }

    /// Camera/mic indicators to show, camera first: (colour, icon, flag).
    pub(crate) fn privacy_colours(&self) -> Vec<(u32, Icon, u8)> {
        let mut v = Vec::new();
        if !self.prefs.has(Part::Dots) {
            return v;
        }
        if self.privacy & privacy::CAMERA != 0 {
            v.push((CAMERA_GREEN, Icon::Camera, privacy::CAMERA));
        }
        if self.privacy & privacy::MIC != 0 {
            v.push((MIC_ORANGE, Icon::Mic, privacy::MIC));
        }
        v
    }

    /// The small bubble under a hovered camera/mic indicator: "Microphone · Discord, …".
    pub(crate) unsafe fn draw_privacy_bubble(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, flag: u8, anchor: &D2D_RECT_F, pop: f32, fade: f32) {
        let s = self.dpi_scale;
        let (title, colour) = if flag == privacy::CAMERA { ("Camera", CAMERA_GREEN) } else { ("Microphone", MIC_ORANGE) };
        let apps = self.privacy_info.as_ref().map(|p| p.users(flag)).unwrap_or_default();
        let names = if apps.is_empty() { "In use".to_string() } else { apps.join(", ") };
        let title_text = format!("{title}  \u{00B7}  ");

        let fonts = &self.gfx.fonts;
        let title_w = self.gfx.measure(&title_text, &fonts.bubble_title);
        let names_w = self.gfx.measure(&names, &fonts.bubble_text);
        let (pad_x, height, arrow) = (11.0 * s, 28.0 * s, 6.0 * s);
        let tall = self.tall();
        let max_w = if tall { (self.card_w() - head::HEAD - 16.0) * s } else { self.px_w as f32 - 16.0 * s };
        let width = (pad_x * 2.0 + title_w + names_w + 1.0).min(max_w);

        // Below the card (above it at the bottom edge, where the card opens upward), centred
        // on the indicator, kept inside the window.
        let up = self.prefs.edge == Edge::Bottom;
        let anchor_x = (anchor.left + anchor.right) / 2.0;
        let top = if up { -(8.0 * s + arrow + height) } else { self.layout.1 * s + 8.0 * s + arrow };
        let dx = self.view.M31; // where the content sits across the window (side edges)
        let left = (anchor_x - width / 2.0).clamp(8.0 * s - dx, self.px_w as f32 - 8.0 * s - width - dx);
        // The arrow's tip (at the card) and its base (on the bubble).
        let (tip, base) = if up { (top + height + arrow, top + height - 0.5) } else { (top - arrow, top + 0.5) };
        let point = |x: f32, y: f32| Vector2 { X: x, Y: y };
        let mut corners = [point(anchor_x - arrow, base), point(anchor_x, tip), point(anchor_x + arrow, base)];
        let (mut left, mut top, mut from) = (left, top, point(0.0, if up { 10.0 } else { -10.0 } * s));
        if tall {
            // The signs are in the column there: beside theirs, over the page.
            let (tip, way) = if self.prefs.edge == Edge::Left { (anchor.right, 1.0) } else { (anchor.left, -1.0) };
            let (mid, base) = ((anchor.top + anchor.bottom) / 2.0, tip + (arrow + 0.5) * way);
            (left, top, from) = (if way > 0.0 { tip + arrow } else { tip - arrow - width }, mid - height / 2.0, point(-10.0 * s * way, 0.0));
            corners = [point(base, mid - arrow), point(tip, mid), point(base, mid + arrow)];
        }
        let body = D2D1_ROUNDED_RECT { rect: rect(left, top, left + width, top + height), radiusX: 9.0 * s, radiusY: 9.0 * s };

        // Pop: grow from 85% and slide out from under the notch, fading in.
        let k = 0.85 + 0.15 * pop;
        let (at, off) = (corners[1], 1.0 - pop);
        t.SetTransform(&(Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: at.X - k * at.X + off * from.X, M32: at.Y - k * at.Y + off * from.Y } * self.view));
        let alpha = pop.clamp(0.0, 1.0) * fade;
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(0x1C1C1E, 1.0));
        t.FillRoundedRectangle(&body, brush);
        // Little arrow pointing at the indicator.
        if let Ok(geometry) = self.factory.CreatePathGeometry() {
            if let Ok(sink) = geometry.Open() {
                sink.BeginFigure(corners[0], D2D1_FIGURE_BEGIN_FILLED);
                sink.AddLines(&corners[1..]);
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                if sink.Close().is_ok() {
                    t.FillGeometry(&geometry, brush, None);
                }
            }
        }
        self.brush.SetColor(&rgb(0x3A3A3C, 1.0));
        t.DrawRoundedRectangle(&body, brush, 1.0 * s, None);

        self.brush.SetColor(&rgb(colour, 1.0));
        self.gfx.text(t, &title_text, &fonts.bubble_title, rect(left + pad_x, top, left + pad_x + title_w + 1.0, top + height), brush);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.gfx.text(t, &names, &fonts.bubble_text, rect(left + pad_x + title_w, top, left + width - pad_x, top + height), brush);
        t.SetTransform(&self.view);
    }

    /// Small coloured dots for camera/mic, ending at `right_x` (right to left).
    pub(crate) unsafe fn draw_privacy_dots(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, right_x: f32, cy: f32, alpha: f32) {
        let s = self.dpi_scale;
        let dots = self.privacy_colours();
        for (i, (colour, _, _)) in dots.iter().rev().enumerate() {
            self.brush.SetColor(&rgb(*colour, 1.0));
            self.brush.SetOpacity(alpha);
            let x = right_x - 3.5 * s - i as f32 * 11.0 * s;
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: cy }, radiusX: 3.5 * s, radiusY: 3.5 * s }, brush);
        }
    }

    /// Closed, nothing playing (design 6A): "9:41 THU 26" on the left; camera/mic dots and
    /// the battery ring on the right.
    /// Closed, no slider showing: the clock, or (while music plays) now playing, cross-faded.
    pub(crate) unsafe fn draw_idle_closed(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let side = self.prefs.edge.sideways();
        if let Some(who) = self.ai_closed() {
            return if side { self.draw_ai_closed_side(who, t, brush, alpha) } else { self.draw_ai_closed(who, t, brush, alpha) };
        }
        let mix = self.music_mix.value.clamp(0.0, 1.0);
        // One goes up and out, the other comes from below (new look).
        let far = if self.fancy() { 13.0 * self.dpi_scale } else { 0.0 };
        if mix < 0.999 {
            let a = alpha * (1.0 - mix);
            let was = desk::shifted(t, -far * mix);
            if side { self.draw_clock_closed_side(t, brush, a) } else { self.draw_clock_closed(t, brush, a) }
            t.SetTransform(&was);
        }
        if mix > 0.001 {
            let a = alpha * mix;
            let was = desk::shifted(t, far * (1.0 - mix));
            if side { self.draw_now_playing_closed_side(t, brush, a) } else { self.draw_now_playing_closed(t, brush, a) }
            t.SetTransform(&was);
        }
    }

    /// Closed on a left/right edge (a tall pill): hours over minutes, the day, camera/mic
    /// dots, the battery ring at the bottom.
    pub(crate) unsafe fn draw_clock_closed_side(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let h = self.layout.1 * s;
        let col = |top: f32, bottom: f32| rect(cx - 22.0 * s, top * s, cx + 22.0 * s, bottom * s);
        let fonts = &self.gfx.fonts;
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        let (hours, minutes) = self.clock.short.split_once(':').unwrap_or((self.clock.short.as_str(), ""));
        self.gfx.text(t, hours, &fonts.ring_big, col(10.0, 34.0), brush);
        self.gfx.text(t, minutes, &fonts.ring_big, col(32.0, 56.0), brush);
        self.brush.SetColor(&rgb(DAY_RED, 1.0));
        self.gfx.text(t, &self.clock.weekday_short, &fonts.caption, col(62.0, 75.0), brush);
        self.gfx.text(t, &self.clock.day, &fonts.label_center, col(75.0, 90.0), brush);
        // Files on the shelf: up to three overlapping mini thumbnails under the day.
        if !self.shelf.is_empty() {
            let size = 14.0 * s;
            let shown = self.shelf.len().min(3) as f32;
            let mut tx = cx - (size + (shown - 1.0) * 9.0 * s) / 2.0;
            let ty = 96.0 * s;
            for path in self.shelf.iter().rev().take(3) {
                let border = 1.5 * s;
                self.brush.SetColor(&rgb(0x000000, 1.0));
                self.brush.SetOpacity(alpha);
                let outer = rect(tx - border, ty - border, tx + size + border, ty + size + border);
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: outer, radiusX: 5.0 * s, radiusY: 5.0 * s }, brush);
                self.draw_file_thumb(t, brush, path, tx, ty, size, 3.5 * s, alpha);
                tx += 9.0 * s;
            }
        }
        let ring_cy = h - 21.0 * s;
        if let Some(b) = &self.battery {
            let (r, width) = (8.5 * s, 2.75 * s);
            self.brush.SetColor(&rgb(0x3A3A3C, 1.0));
            t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: ring_cy }, radiusX: r, radiusY: r }, brush, width, None);
            self.brush.SetColor(&rgb(Self::battery_colour(b), 1.0));
            self.gfx.arc(t, cx, ring_cy, r, width, b.percent as f32 / 100.0, brush);
        }
        self.draw_privacy_dots_centred(t, brush, cx, ring_cy - 24.0 * s, alpha);
    }

    /// Closed on a left/right edge while music plays: album art on top, the time, camera/mic dots,
    /// the waveform at the bottom. Classic has the song's title there, running down the pill.
    pub(crate) unsafe fn draw_now_playing_closed_side(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let Some(session) = self.current() else { return };
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let h = self.layout.1 * s;
        // In a pill it's round, in the middle of the pill's end.
        let (top, size, round) = if self.pill() { let (x, d) = head::nested(SIDE_CLOSED.0); (x, d, d / 2.0) } else { (8.0, 28.0, 7.0) };
        self.draw_art(t, brush, session, cx - size / 2.0 * s, top * s, size * s, round * s, alpha, false);
        // The title, turned to read top to bottom between the art and the dots (down to the
        // waveform when no camera/mic dots need the room).
        let dots = !self.privacy_colours().is_empty();
        let (top, bottom) = ((top + size + 6.0) * s, h - if dots { 50.0 } else { 36.0 } * s);
        if self.fancy() {
            let (mid, half) = ((top + bottom) / 2.0, 22.0 * s);
            let (hours, minutes) = self.clock.short.split_once(':').unwrap_or((self.clock.short.as_str(), ""));
            self.brush.SetOpacity(alpha * ((bottom - top) / (50.0 * s)).clamp(0.0, 1.0));
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            self.gfx.text(t, hours, &self.gfx.fonts.ring_big, rect(cx - half, mid - 23.0 * s, cx + half, mid + s), brush);
            self.gfx.text(t, minutes, &self.gfx.fonts.ring_big, rect(cx - half, mid - s, cx + half, mid + 23.0 * s), brush);
        } else if bottom - top > 20.0 * s {
            let mid = (top + bottom) / 2.0;
            let half = (bottom - top) / 2.0;
            let mut outer = Matrix3x2::identity();
            t.GetTransform(&mut outer);
            t.SetTransform(&(Matrix3x2::rotation_around(90.0, Vector2 { X: cx, Y: mid }) * outer));
            self.brush.SetOpacity(alpha);
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            self.gfx.text(t, &session.title, &self.gfx.fonts.time, rect(cx - half, mid - 8.0 * s, cx + half, mid + 8.0 * s), brush);
            t.SetTransform(&outer);
        }
        self.draw_privacy_dots_centred(t, brush, cx, h - 42.0 * s, alpha);
        let wave_w = WAVE_BARS as f32 * 4.5 * s;
        self.draw_waveform(t, brush, cx + wave_w / 2.0, h - 24.0 * s, 2.5 * s, 2.0 * s, 16.0 * s, alpha);
    }

    /// The new-song pop-up on a left/right edge: a small tall card, art on top, the song
    /// centred under it, time left and the waveform at the bottom.
    unsafe fn draw_track_hud_side(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let Some(session) = self.current() else { return };
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let (w, h) = (self.layout.0 * s, self.layout.1 * s);
        let (left, right) = (cx - w / 2.0, cx + w / 2.0);
        let size = (w - 32.0 * s).max(0.0);
        self.draw_art(t, brush, session, cx - size / 2.0, 14.0 * s, size, 12.0 * s, alpha, true);
        let fonts = &self.gfx.fonts;
        let text_top = 14.0 * s + size + 8.0 * s;
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.centred_text(&session.title, &fonts.pill, left + 12.0 * s, right - 12.0 * s, text_top, text_top + 18.0 * s, t, brush);
        self.brush.SetColor(&rgb(0xA1A1AA, 1.0));
        self.centred_text(&session.artist, &fonts.artist, left + 12.0 * s, right - 12.0 * s, text_top + 18.0 * s, text_top + 36.0 * s, t, brush);
        if session.duration > 0.0 {
            self.gfx.text(t, &time_left(session.position_now(), session.duration), &fonts.time, rect(left + 16.0 * s, h - 32.0 * s, cx, h - 12.0 * s), brush);
        }
        self.draw_waveform(t, brush, right - 16.0 * s, h - 22.0 * s, 2.5 * s, 2.0 * s, 14.0 * s, alpha);
    }

    /// `text` centred between `x0` and `x1` (left-aligned fonts, so measured first).
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn centred_text(&self, text: &str, font: &IDWriteTextFormat, x0: f32, x1: f32, top: f32, bottom: f32, t: &ID2D1RenderTarget, brush: &ID2D1Brush) {
        let w = (self.gfx.measure(text, font) + 1.0).min(x1 - x0);
        let x = (x0 + x1 - w) / 2.0;
        self.gfx.text(t, text, font, rect(x, top, x + w, bottom), brush);
    }

    /// Home, open on a left/right edge (the narrow card): the time big and centred, the
    /// date under it, camera/mic in use, then the battery ring with its % and status.
    unsafe fn draw_idle_open_side(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let w_box = self.w_box();
        let ox = cx - w_box / 2.0 * s;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| v * s;
        let fonts = &self.gfx.fonts;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };

        // Time with its small AM/PM, centred as one.
        let time_w = self.gfx.measure(&self.clock.short, &fonts.clock_big) / s;
        let marker_w = if self.clock.marker.is_empty() { 0.0 } else { 5.0 + self.gfx.measure(&self.clock.marker, &fonts.marker) / s };
        let x = (w_box - time_w - marker_w) / 2.0;
        set(0xFFFFFF, 1.0);
        self.gfx.text(t, &self.clock.short, &fonts.clock_big, rect(at(x), y(16.0), at(x + time_w + 1.0), y(56.0)), brush);
        if !self.clock.marker.is_empty() {
            set(0x98989F, 1.0);
            self.gfx.text(t, &self.clock.marker, &fonts.marker, rect(at(x + time_w + 5.0), y(32.0), at(x + time_w + marker_w + 1.0), y(50.0)), brush);
        }
        // "Thursday, November": red day, grey month, centred as one.
        let day = format!("{}, ", self.clock.weekday);
        let (day_w, month_w) = (self.gfx.measure(&day, &fonts.date_day) / s, self.gfx.measure(&self.clock.month, &fonts.date) / s);
        let x = (w_box - day_w - month_w) / 2.0;
        set(DAY_RED, 1.0);
        self.gfx.text(t, &day, &fonts.date_day, rect(at(x), y(56.0), at(x + day_w + 1.0), y(74.0)), brush);
        set(0x98989F, 1.0);
        self.gfx.text(t, &self.clock.month, &fonts.date, rect(at(x + day_w), y(56.0), at(x + day_w + month_w + 1.0), y(74.0)), brush);
        hits.push((rect(at(0.0), y(54.0), at(w_box), y(76.0)), Action::CalToggle));
        hits.extend(self.draw_calendar(t, brush, SIDE_HOME_H - 24.0, ox, w_box, alpha));

        // Camera / mic in use: centred circles with an "IN USE" caption.
        let items = self.privacy_colours();
        if !items.is_empty() {
            let (size, gap, cy) = (32.0, 8.0, 104.0);
            let total = items.len() as f32 * size + (items.len() - 1) as f32 * gap;
            let mut x = w_box / 2.0 - total / 2.0 + size / 2.0;
            for (colour, icon, flag) in items {
                let action = Action::Privacy(flag);
                let hovered = self.hover_action.as_ref() == Some(&action);
                set(colour, if hovered { 0.28 } else { 0.16 });
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(x), Y: y(cy) }, radiusX: y(size / 2.0), radiusY: y(size / 2.0) }, brush);
                hits.push((rect(at(x - size / 2.0), y(cy - size / 2.0), at(x + size / 2.0), y(cy + size / 2.0)), action));
                set(colour, 1.0);
                self.gfx.icon(t, icon, at(x), y(cy), y(16.0), brush);
                x += size + gap;
            }
            set(0x6E6E73, 1.0);
            self.gfx.text(t, "IN USE", &fonts.caption, rect(at(w_box / 2.0 - 40.0), y(cy + 20.0), at(w_box / 2.0 + 40.0), y(cy + 34.0)), brush);
        }

        // Battery: ring, then "84%" over its status, centred as a group. No battery (a
        // desktop): the waveform there instead.
        let mid = 176.0;
        if let Some(b) = &self.battery {
            let colour = Self::battery_colour(b);
            let (r, width) = (22.0, 4.5);
            let status = battery_status(b);
            let percent = format!("{}%", b.percent);
            let text_w = (self.gfx.measure(&percent, &fonts.battery_big).max(self.gfx.measure(&status, &fonts.battery_status))) / s;
            let group = 2.0 * r + 14.0 + text_w;
            let ring_x = w_box / 2.0 - group / 2.0 + r;
            set(0x3A3A3C, 1.0);
            t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(ring_x), Y: y(mid) }, radiusX: y(r), radiusY: y(r) }, brush, y(width), None);
            set(colour, 1.0);
            self.gfx.arc(t, at(ring_x), y(mid), y(r), y(width), b.percent as f32 / 100.0, brush);
            if b.charging {
                self.gfx.icon(t, Icon::Bolt, at(ring_x), y(mid), y(16.0), brush);
            }
            // battery_big / battery_status are right-aligned: give them a box that ends at the group's end.
            let text_right = ring_x + r + 14.0 + text_w;
            self.gfx.text(t, &percent, &fonts.battery_big, rect(at(text_right - text_w - 2.0), y(mid - 17.0), at(text_right), y(mid + 5.0)), brush);
            set(0x98989F, 1.0);
            self.gfx.text(t, &status, &fonts.battery_status, rect(at(text_right - text_w - 2.0), y(mid + 4.0), at(text_right), y(mid + 18.0)), brush);
            self.draw_open_waveform(t, brush, at(w_box), y(mid), alpha);
        } else {
            let wave_w = WAVE_BARS as f32 * 5.5;
            self.draw_open_waveform(t, brush, at(w_box / 2.0 + wave_w / 2.0), y(mid), alpha);
        }
        hits
    }

    /// The camera/mic dots, centred on `cx`.
    pub(crate) unsafe fn draw_privacy_dots_centred(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, cx: f32, cy: f32, alpha: f32) {
        let n = self.privacy_colours().len() as f32;
        // Dots are 7 px wide, 11 px apart: the row is (n - 1) * 11 + 7 wide.
        let row = ((n - 1.0).max(0.0) * 11.0 + 7.0) * self.dpi_scale;
        self.draw_privacy_dots(t, brush, cx + row / 2.0, cy, alpha);
    }

    /// How thick a closed pill is.
    fn closed_depth(&self) -> f32 {
        CLOSED.1 - if self.in_bar() { 2.0 * sizes::INSET } else { 0.0 }
    }

    /// The closed notch's album art: how far in from the left, how large, and its corners. In a
    /// pill it's round, in the middle of the pill's own end.
    pub(crate) fn closed_art(&self) -> (f32, f32, f32) {
        if !self.pill() || self.on_dock() {
            return (12.0, 22.0, if self.pill() { 11.0 } else { 6.0 }); // there the end isn't its own
        }
        let (x, size) = head::nested(self.closed_depth());
        (x, size, size / 2.0)
    }

    /// Closed while music plays, as the iPhone: album art on the left, a waveform in the
    /// album's colour on the right (camera/mic dots stay, just left of it).
    pub(crate) unsafe fn draw_now_playing_closed(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let Some(session) = self.current() else { return };
        let s = self.dpi_scale;
        let w = self.layout.0 * s;
        let cx = self.px_w as f32 / 2.0;
        let left = cx - w / 2.0;
        let h = 32.0 * s;
        let (art_x, art, round) = self.closed_art();
        let size = art * s;
        let flying = self.hero().is_some(); // the art and title are drawn by draw_hero
        if !flying {
            self.draw_art(t, brush, session, left + art_x * s, (h - size) / 2.0, size, round * s, alpha, false);
        }
        self.draw_closed_wave(t, brush, alpha);
        let (wave_right, _, wave_w, _) = self.closed_wave();
        let dots_right = wave_right - wave_w - 8.0 * s;
        let dots_right = dots_right - self.draw_timer_chip(t, brush, dots_right, h / 2.0, alpha);
        self.draw_privacy_dots(t, brush, dots_right, h / 2.0, alpha);
        // The song between the art and the waveform: title, then the artist if there's room.
        let dots_w = self.privacy_colours().len() as f32 * 11.0 * s;
        let (text_left, text_right) = (left + (art_x + art + 8.0) * s, dots_right - dots_w - 6.0 * s);
        if flying || text_right - text_left < 20.0 * s {
            return; // the notch is mid-animation and too narrow for text
        }
        let fonts = &self.gfx.fonts;
        if let (true, Some((up_for, words))) = (self.fancy(), self.lyric_now()) {
            // The line being sung, rising into place as it changes.
            let p = 1.0 - (1.0 - (up_for / 0.3).clamp(0.0, 1.0) as f32).powi(3);
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            self.brush.SetOpacity(alpha * p);
            let dy = (1.0 - p) * 10.0 * s;
            self.gfx.text(t, words, &fonts.closed_song, rect(text_left, dy, text_right, h + dy), brush);
            return;
        }
        let song = |title: &str, artist: &str, dy: f32, alpha: f32| {
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            self.brush.SetOpacity(alpha);
            self.gfx.text(t, title, &fonts.closed_song, rect(text_left, dy, text_right, h + dy), brush);
            let artist_left = text_left + self.gfx.measure(title, &fonts.closed_song) + 6.0 * s;
            if !artist.is_empty() && text_right - artist_left > 30.0 * s {
                self.brush.SetColor(&rgb(0x8E8E93, 1.0));
                self.gfx.text(t, artist, &fonts.closed_song, rect(artist_left, dy, text_right, h + dy), brush);
            }
        };
        // The song before goes up and out as this one comes from below.
        let new = (self.song_in.value / 100.0).clamp(0.0, 1.0);
        if new < 0.99 {
            song(&self.song_was.0, &self.song_was.1, -13.0 * new * s, alpha * (1.0 - new));
        }
        song(&session.title, &session.artist, 13.0 * (1.0 - new) * s, alpha * new);
    }

    /// Where its waveform is: the right end, the middle, and how wide and tall, px.
    pub(crate) fn closed_wave(&self) -> (f32, f32, f32, f32) {
        let s = self.dpi_scale;
        let right = self.px_w as f32 / 2.0 + self.layout.0 * s / 2.0;
        // Without it what's beside it goes to the end.
        let wide = if self.prefs.has(Part::Wave) { WAVE_BARS as f32 * 4.5 } else { -8.0 };
        (right - if self.pill() { 13.0 } else { 14.0 } * s, 32.0 * s / 2.0, wide * s, 16.0 * s)
    }

    pub(crate) unsafe fn draw_closed_wave(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        if self.by_hand || !self.prefs.has(Part::Wave) {
            return; // `put_bars` does it, once the rest is there
        }
        let (s, (right, cy, _, tall)) = (self.dpi_scale, self.closed_wave());
        self.draw_waveform(t, brush, right, cy, 2.5 * s, 2.0 * s, tall, alpha);
    }

    /// The new-song pop-up: [art] title / artist … time left, waveform.
    pub(crate) unsafe fn draw_track_hud(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        if self.prefs.edge.sideways() {
            return self.draw_track_hud_side(t, brush, alpha);
        }
        let Some(session) = self.current() else { return };
        let s = self.dpi_scale;
        let w = self.layout.0 * s;
        let h = self.layout.1 * s;
        let cx = self.px_w as f32 / 2.0;
        let (left, right) = (cx - w / 2.0, cx + w / 2.0);
        let size = (h - 16.0 * s).max(0.0);
        self.draw_art(t, brush, session, left + 10.0 * s, 8.0 * s, size, 8.0 * s, alpha, true);
        let text_left = left + 10.0 * s + size + 10.0 * s;
        let text_right = right - 62.0 * s;
        let fonts = &self.gfx.fonts;
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.gfx.text(t, &session.title, &fonts.title, rect(text_left, 8.0 * s, text_right, h / 2.0 + 2.0 * s), brush);
        self.brush.SetColor(&rgb(0xA1A1AA, 1.0));
        self.gfx.text(t, &session.artist, &fonts.artist, rect(text_left, h / 2.0, text_right, h - 8.0 * s), brush);
        if session.duration > 0.0 {
            self.gfx.text(t, &time_left(session.position_now(), session.duration), &fonts.time_right, rect(right - 60.0 * s, 8.0 * s, right - 14.0 * s, h / 2.0), brush);
        }
        self.draw_waveform(t, brush, right - 14.0 * s, h * 0.7, 2.5 * s, 2.0 * s, 14.0 * s, alpha);
    }

    /// Closed, nothing loaded: [time] [day] [shelf files] … [dots][battery].
    pub(crate) unsafe fn draw_clock_closed(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let s = self.dpi_scale;
        let w = self.layout.0 * s;
        let cx = self.px_w as f32 / 2.0;
        let (left, right) = (cx - w / 2.0, cx + w / 2.0);
        let h = 32.0 * s;

        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.brush.SetOpacity(alpha);
        let x = left + 16.0 * s;
        self.gfx.text(t, &self.clock.short, &self.gfx.fonts.clock, rect(x, 0.0, cx + 40.0 * s, h), brush);
        let time_w = self.gfx.measure(&self.clock.short, &self.gfx.fonts.clock);
        self.brush.SetColor(&rgb(DAY_RED, 1.0));
        let day = format!("{} {}", self.clock.weekday_short, self.clock.day);
        self.gfx.text(t, &day, &self.gfx.fonts.clock_day, rect(x + time_w + 8.0 * s, 0.0, cx + 60.0 * s, h), brush);

        // Files on the shelf: up to three overlapping mini thumbnails after the day.
        if !self.shelf.is_empty() {
            let day_w = self.gfx.measure(&day, &self.gfx.fonts.clock_day);
            let mut tx = x + time_w + 8.0 * s + day_w + 10.0 * s;
            let size = 18.0 * s;
            for path in self.shelf.iter().rev().take(3) {
                let border = 2.0 * s;
                self.brush.SetColor(&rgb(0x000000, 1.0));
                self.brush.SetOpacity(alpha);
                let outer = rect(tx - border, h / 2.0 - size / 2.0 - border, tx + size + border, h / 2.0 + size / 2.0 + border);
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: outer, radiusX: 6.0 * s, radiusY: 6.0 * s }, brush);
                self.draw_file_thumb(t, brush, path, tx, h / 2.0 - size / 2.0, size, 4.0 * s, alpha);
                tx += size - 6.0 * s;
            }
        }

        let mut dots_right = right - 15.0 * s;
        if let Some(b) = &self.battery {
            let (r, width) = (8.5 * s, 2.75 * s);
            // In a pill, in the middle of its end.
            let ring_cx = right - if self.pill() { self.closed_depth() / 2.0 * s } else { 15.0 * s + r };
            self.brush.SetColor(&rgb(0x3A3A3C, 1.0));
            t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: ring_cx, Y: h / 2.0 }, radiusX: r, radiusY: r }, brush, width, None);
            self.brush.SetColor(&rgb(Self::battery_colour(b), 1.0));
            self.gfx.arc(t, ring_cx, h / 2.0, r, width, b.percent as f32 / 100.0, brush);
            dots_right = ring_cx - r - 10.0 * s;
        }
        dots_right -= self.draw_timer_chip(t, brush, dots_right, h / 2.0, alpha);
        self.draw_privacy_dots(t, brush, dots_right, h / 2.0, alpha);
    }

    /// Open, nothing playing (design 6A + the red bar from 6D):
    /// [red bar][calendar tile: THU / 26][9:41 AM / Thursday, November] … [camera/mic, centred]
    /// … [84% / Charging][battery ring with bolt].
    pub(crate) unsafe fn draw_idle_open(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        if self.prefs.edge.sideways() {
            return self.draw_idle_open_side(t, brush, alpha);
        }
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let ox = cx - OPEN_IDLE.0 / 2.0 * s;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| v * s;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let mid = OPEN_IDLE.1 / 2.0; // vertical centre of the card

        // Red accent bar
        set(DAY_RED, 1.0);
        let bar = D2D1_ROUNDED_RECT { rect: rect(at(20.0), y(mid - 27.0), at(23.0), y(mid + 27.0)), radiusX: y(1.5), radiusY: y(1.5) };
        t.FillRoundedRectangle(&bar, brush);

        // Calendar tile: red weekday over the day number
        let (tile_x, tile) = (37.0, 54.0);
        set(0x1C1C1E, 1.0);
        let r = D2D1_ROUNDED_RECT { rect: rect(at(tile_x), y(mid - tile / 2.0), at(tile_x + tile), y(mid + tile / 2.0)), radiusX: y(14.0), radiusY: y(14.0) };
        t.FillRoundedRectangle(&r, brush);
        set(DAY_RED, 1.0);
        self.gfx.text(t, &self.clock.weekday_short, &self.gfx.fonts.tile_day, rect(at(tile_x), y(mid - 22.0), at(tile_x + tile), y(mid - 8.0)), brush);
        set(0xFFFFFF, 1.0);
        self.gfx.text(t, &self.clock.day, &self.gfx.fonts.tile_number, rect(at(tile_x), y(mid - 9.0), at(tile_x + tile), y(mid + 21.0)), brush);
        hits.push((rect(at(tile_x), y(mid - tile / 2.0), at(tile_x + tile), y(mid + tile / 2.0)), Action::CalToggle));
        hits.extend(self.draw_calendar(t, brush, HOME_H - 16.0, ox, OPEN_IDLE.0, alpha));

        // Time (with a small AM/PM) and "Thursday, November"
        let text_x = tile_x + tile + 14.0;
        set(0xFFFFFF, 1.0);
        self.gfx.text(t, &self.clock.short, &self.gfx.fonts.clock_big, rect(at(text_x), y(mid - 28.0), at(240.0), y(mid + 10.0)), brush);
        if !self.clock.marker.is_empty() {
            let time_w = self.gfx.measure(&self.clock.short, &self.gfx.fonts.clock_big) / s;
            set(0x98989F, 1.0);
            self.gfx.text(t, &self.clock.marker, &self.gfx.fonts.marker, rect(at(text_x + time_w + 5.0), y(mid - 12.0), at(250.0), y(mid + 6.0)), brush);
        }
        let day = format!("{},", self.clock.weekday);
        set(DAY_RED, 1.0);
        self.gfx.text(t, &day, &self.gfx.fonts.date_day, rect(at(text_x), y(mid + 9.0), at(250.0), y(mid + 27.0)), brush);
        let day_w = self.gfx.measure(&format!("{day} "), &self.gfx.fonts.date_day) / s;
        set(0x98989F, 1.0);
        self.gfx.text(t, &self.clock.month, &self.gfx.fonts.date, rect(at(text_x + day_w), y(mid + 9.0), at(250.0), y(mid + 27.0)), brush);

        // Camera / mic: always centred, with an "IN USE" caption.
        let items = self.privacy_colours();
        if !items.is_empty() {
            let (size, gap, cy) = (32.0, 8.0, mid - 8.0);
            let total = items.len() as f32 * size + (items.len() - 1) as f32 * gap;
            let mut x = OPEN_IDLE.0 / 2.0 - total / 2.0 + size / 2.0;
            for (colour, icon, flag) in items {
                let action = Action::Privacy(flag);
                let hovered = self.hover_action.as_ref() == Some(&action);
                set(colour, if hovered { 0.28 } else { 0.16 });
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(x), Y: y(cy) }, radiusX: y(size / 2.0), radiusY: y(size / 2.0) }, brush);
                hits.push((rect(at(x - size / 2.0), y(cy - size / 2.0), at(x + size / 2.0), y(cy + size / 2.0)), action));
                set(colour, 1.0);
                self.gfx.icon(t, icon, at(x), y(cy), y(16.0), brush);
                x += size + gap;
            }
            set(0x6E6E73, 1.0);
            let half = OPEN_IDLE.0 / 2.0;
            self.gfx.text(t, "IN USE", &self.gfx.fonts.caption, rect(at(half - 40.0), y(cy + 20.0), at(half + 40.0), y(cy + 34.0)), brush);
        }

        // Battery (design 6): "84%" and a status line beside a ring with a charging bolt.
        if let Some(b) = &self.battery {
            let colour = Self::battery_colour(b);
            let (r, width) = (24.0, 4.5);
            let ring_x = OPEN_IDLE.0 - 24.0 - r - width / 2.0;
            set(0x3A3A3C, 1.0);
            t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(ring_x), Y: y(mid) }, radiusX: y(r), radiusY: y(r) }, brush, y(width), None);
            set(colour, 1.0);
            self.gfx.arc(t, at(ring_x), y(mid), y(r), y(width), b.percent as f32 / 100.0, brush);
            if b.charging {
                self.gfx.icon(t, Icon::Bolt, at(ring_x), y(mid), y(16.0), brush);
            }
            let text_right = ring_x - r - width / 2.0 - 12.0;
            self.gfx.text(t, &format!("{}%", b.percent), &self.gfx.fonts.battery_big, rect(at(text_right - 90.0), y(mid - 17.0), at(text_right), y(mid + 5.0)), brush);
            let status = if b.charging {
                "Charging".to_string()
            } else if b.saver {
                "Battery saver".to_string()
            } else if let Some(secs) = b.seconds_left {
                let (h, m) = (secs / 3600, (secs / 60) % 60);
                if h > 0 { format!("{h}h {m}m left") } else { format!("{m}m left") }
            } else {
                "On battery".to_string()
            };
            set(0x98989F, 1.0);
            self.gfx.text(t, &status, &self.gfx.fonts.battery_status, rect(at(text_right - 110.0), y(mid + 4.0), at(text_right), y(mid + 18.0)), brush);

            // Waveform just left of the battery text.
            let text_w = (self.gfx.measure(&format!("{}%", b.percent), &self.gfx.fonts.battery_big)
                .max(self.gfx.measure(&status, &self.gfx.fonts.battery_status)))
                / s;
            self.draw_open_waveform(t, brush, at(text_right - text_w - 16.0), y(mid), alpha);
        } else {
            // No battery (desktop PC): the waveform takes the battery's place.
            self.draw_open_waveform(t, brush, at(OPEN_IDLE.0 - 24.0), y(mid), alpha);
        }
        hits
    }

    /// Closed: always the Home view, with now playing while music is loaded.
    /// After a volume/brightness key press the clock crossfades into a slider for a moment.
    pub(crate) unsafe fn draw_closed(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let mix = self.hud_mix.value.clamp(0.0, 1.0);
        let far = if self.fancy() { 13.0 * self.dpi_scale } else { 0.0 };
        if mix < 0.999 && !(self.on_dock() && self.raised()) {
            let was = desk::shifted(t, -far * mix);
            self.draw_idle_closed(t, brush, alpha * (1.0 - mix));
            t.SetTransform(&was);
        }
        if mix > 0.001 {
            let was = desk::shifted(t, far * (1.0 - mix));
            if self.hud_kind == Hud::Toast {
                hits = self.draw_pop_closed(t, brush, alpha * mix);
            } else if self.hud_kind == Hud::Track {
                self.draw_track_hud(t, brush, alpha * mix);
            } else if self.hud_kind == Hud::Note {
                self.draw_note(t, brush, alpha * mix);
            } else {
                self.draw_hud(t, brush, alpha * mix);
            }
            t.SetTransform(&was);
        }
        hits
    }

    /// Volume (0–1) and brightness (0–1) as the sliders show them.
    pub(crate) fn level(&self, hud: Hud) -> f32 {
        match hud {
            Hud::Volume => self.sound.volume,
            Hud::Brightness => self.bright.unwrap_or(0) as f32 / 100.0,
            Hud::Track | Hud::Note | Hud::Toast => 0.0,
            Hud::Claude => self.claude_peak(),
        }
    }

    /// A fat rounded slider: dark track, white/yellow fill, icon (and label) on top. The
    /// icon and label are white over the track and black over the fill.
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_pill(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, r: D2D_RECT_F, level: f32, fill: u32, icon: Icon, label: &str, value: &str, alpha: f32) {
        let s = self.dpi_scale;
        let id = (label, icon == Icon::Sun);
        let level = if label.is_empty() { self.fx_grip(look::kept(id), level, level) } else { self.fx_grip(look::fx_id(id), level, 0.0) };
        // Swells a little under the pointer (new look, Controls).
        let hot = match label {
            "Volume" => self.hot_where(|a| matches!(a, Action::Volume { .. })),
            "Brightness" => self.hot_where(|a| matches!(a, Action::Brightness { .. })),
            _ => 0.0,
        } * 2.0 * s;
        let r = rect(r.left - hot, r.top - hot, r.right + hot, r.bottom + hot);
        let h = r.bottom - r.top;
        let shape = D2D1_ROUNDED_RECT { rect: r, radiusX: h / 2.0, radiusY: h / 2.0 };
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(0x2C2C2E, 1.0));
        t.FillRoundedRectangle(&shape, brush);
        let fill_x = r.left + (r.right - r.left) * level.clamp(0.0, 1.0);

        let icon_size = (h * 0.36).clamp(12.0 * s, 17.0 * s);
        let icon_x = r.left + h * 0.42 + icon_size / 2.0 - 4.0 * s;
        let text_x = icon_x + icon_size / 2.0 + 8.0 * s;
        let content = |colour: u32| {
            self.brush.SetColor(&rgb(colour, 1.0));
            self.gfx.icon(t, icon, icon_x, (r.top + r.bottom) / 2.0, icon_size, brush);
            if !label.is_empty() {
                self.gfx.text(t, label, &self.gfx.fonts.pill, rect(text_x, r.top, r.right - h / 2.0, r.bottom), brush);
            }
            if !value.is_empty() {
                self.brush.SetOpacity(alpha * 0.75);
                self.gfx.text(t, value, &self.gfx.fonts.time_right, rect(text_x, r.top, r.right - h * 0.4, r.bottom), brush);
                self.brush.SetOpacity(alpha);
            }
        };
        content(0xFFFFFF);
        if fill_x > r.left {
            // The filled part: the same pill clipped to the level, then the icon/label in black.
            t.PushAxisAlignedClip(&rect(r.left, r.top, fill_x, r.bottom), D2D1_ANTIALIAS_MODE_ALIASED);
            self.brush.SetColor(&rgb(fill, 1.0));
            t.FillRoundedRectangle(&shape, brush);
            content(0x000000);
            t.PopAxisAlignedClip();
        }
    }

    /// The closed notch's slider: [pill with icon] 62%
    pub(crate) unsafe fn draw_hud(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let s = self.dpi_scale;
        let w = self.layout.0 * s;
        let h = self.layout.1.min(HUD.1) * s;
        let cx = self.px_w as f32 / 2.0;
        let (left, right) = (cx - w / 2.0, cx + w / 2.0);
        let kind = self.hud_kind;
        let level = self.level(kind);
        let (fill, icon) = self.hud_look(kind);
        if self.prefs.edge.sideways() {
            return self.draw_hud_side(t, brush, level, fill, icon, alpha);
        }
        let pill_h = 22.0 * s;
        let pill = rect(left + 10.0 * s, (h - pill_h) / 2.0, right - 50.0 * s, (h + pill_h) / 2.0);
        self.draw_pill(t, brush, pill, level, fill, icon, "", "", alpha);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.brush.SetOpacity(alpha);
        let text = format!("{}%", (level * 100.0).round() as u32);
        self.gfx.text(t, &text, &self.gfx.fonts.percent, rect(right - 48.0 * s, 0.0, right - 12.0 * s, h), brush);
    }

    /// The slider's colour and icon.
    fn hud_look(&self, kind: Hud) -> (u32, Icon) {
        match kind {
            Hud::Volume if self.sound.muted => (0x8E8E93, Icon::Mute),
            Hud::Volume => (0xFFFFFF, Icon::Speaker),
            Hud::Brightness | Hud::Track => (BRIGHT_YELLOW, Icon::Sun),
            Hud::Claude => (CLAUDE_ORANGE, Icon::Bolt),
            Hud::Note | Hud::Toast => (self.note.colour, self.note.icon),
        }
    }

    /// A note pop-up: [icon] text. On a side edge: the icon over a short word.
    unsafe fn draw_note(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let (w, h) = (self.layout.0 * s, self.layout.1 * s);
        let note = &self.note;
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(note.colour, 1.0));
        if self.prefs.edge.sideways() && !self.fancy() {
            self.gfx.icon(t, note.icon, cx, h / 2.0 - 12.0 * s, 16.0 * s, brush);
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            self.centred_text(&note.short, &self.gfx.fonts.ring_value, cx - w / 2.0, cx + w / 2.0, h / 2.0 + 2.0 * s, h / 2.0 + 20.0 * s, t, brush);
            return;
        }
        let left = cx - w / 2.0;
        self.gfx.icon(t, note.icon, left + 26.0 * s, h / 2.0, 16.0 * s, brush);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.gfx.text(t, &note.text, &self.gfx.fonts.pill, rect(left + 44.0 * s, 0.0, cx + w / 2.0 - 14.0 * s, h), brush);
    }

    /// The slider on a left/right edge: icon on top, a tall pill filling from the bottom,
    /// the percentage underneath.
    unsafe fn draw_hud_side(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, level: f32, fill: u32, icon: Icon, alpha: f32) {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let h = self.layout.1 * s;
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.gfx.icon(t, icon, cx, 17.0 * s, 14.0 * s, brush);
        let (half, r) = (9.0 * s, 9.0 * s);
        let (top, bottom) = (32.0 * s, (h - 32.0 * s).max(32.0 * s));
        self.brush.SetColor(&rgb(0x3A3A3C, 1.0));
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(cx - half, top, cx + half, bottom), radiusX: r, radiusY: r }, brush);
        let filled = (bottom - top) * level.clamp(0.0, 1.0);
        if filled > 0.5 {
            let r = r.min(filled / 2.0);
            self.brush.SetColor(&rgb(fill, 1.0));
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(cx - half, bottom - filled, cx + half, bottom), radiusX: r, radiusY: r }, brush);
        }
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        let text = format!("{}%", (level * 100.0).round() as u32);
        self.gfx.text(t, &text, &self.gfx.fonts.ring_value, rect(cx - 22.0 * s, h - 28.0 * s, cx + 22.0 * s, h - 10.0 * s), brush);
    }
}

/// "Charging", "2h 10m left"…
pub(crate) fn battery_status(b: &sysinfo::Battery) -> String {
    if b.charging {
        "Charging".to_string()
    } else if b.saver {
        "Battery saver".to_string()
    } else if let Some(secs) = b.seconds_left {
        let (h, m) = (secs / 3600, (secs / 60) % 60);
        if h > 0 { format!("{h}h {m}m left") } else { format!("{m}m left") }
    } else {
        "On battery".to_string()
    }
}

