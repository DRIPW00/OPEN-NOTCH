//! The Claude page, the Claude status in the closed notch while the Claude app is focused,
//! and the 90% pop-up's level. The data comes from claude.rs.

use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

impl App {
    /// The Claude app is focused and there are numbers to show.
    pub(crate) fn claude_shown(&self) -> bool {
        self.claude_focus && (self.claude_usage.session.is_some() || self.claude_usage.weekly.is_some())
    }

    /// Closed while the Claude app is focused: "Claude" … [dots] 5h 42% ◔  7d 12% ◔
    pub(crate) unsafe fn draw_claude_closed(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let s = self.dpi_scale;
        let w = self.layout.0 * s;
        let cx = self.px_w as f32 / 2.0;
        let (left, right) = (cx - w / 2.0, cx + w / 2.0);
        let h = 32.0 * s;
        let fonts = &self.gfx.fonts;
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(CLAUDE_ORANGE, 1.0));
        self.gfx.text(t, "Claude", &fonts.clock, rect(left + 16.0 * s, 0.0, cx, h), brush);
        // Right to left: weekly, then session; each [label] [percent] [ring].
        let mut x = right - 15.0 * s;
        let (r, width) = (7.5 * s, 2.5 * s);
        for (label, window) in [("7d", self.claude_usage.weekly), ("5h", self.claude_usage.session)] {
            let used = window.map_or(0.0, |w| w.0);
            let ring_cx = x - r;
            self.brush.SetColor(&rgb(0x3A3A3C, 1.0));
            t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: ring_cx, Y: h / 2.0 }, radiusX: r, radiusY: r }, brush, width, None);
            self.brush.SetColor(&rgb(CLAUDE_ORANGE, 1.0));
            self.gfx.arc(t, ring_cx, h / 2.0, r, width, used, brush);
            x = ring_cx - r - 5.0 * s;
            let pct = window.map_or("–".to_string(), |w| format!("{}%", (w.0 * 100.0).round() as u32));
            let pw = self.gfx.measure(&pct, &fonts.marker);
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            self.gfx.text(t, &pct, &fonts.marker, rect(x - pw, 0.0, x + 1.0, h), brush);
            x -= pw + 4.0 * s;
            let lw = self.gfx.measure(label, &fonts.marker);
            self.brush.SetColor(&rgb(0x8E8E93, 1.0));
            self.gfx.text(t, label, &fonts.marker, rect(x - lw, 0.0, x + 1.0, h), brush);
            x -= lw + 12.0 * s;
        }
        self.draw_privacy_dots(t, brush, x + 6.0 * s, h / 2.0, alpha);
    }

    /// The same on a left/right edge (a tall pill): "5h", a ring, "42%", then the same for 7d,
    /// camera/mic dots at the bottom.
    pub(crate) unsafe fn draw_claude_closed_side(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let h = self.layout.1 * s;
        let col = |top: f32, bottom: f32| rect(cx - 22.0 * s, top * s, cx + 22.0 * s, bottom * s);
        let fonts = &self.gfx.fonts;
        let (r, width) = (9.0 * s, 3.0 * s);
        self.brush.SetOpacity(alpha);
        for (top, label, window) in [(8.0, "5h", self.claude_usage.session), (78.0, "7d", self.claude_usage.weekly)] {
            self.brush.SetColor(&rgb(0x8E8E93, 1.0));
            self.gfx.text(t, label, &fonts.caption, col(top, top + 13.0), brush);
            let ring_cy = (top + 29.0) * s;
            self.brush.SetColor(&rgb(0x3A3A3C, 1.0));
            t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: ring_cy }, radiusX: r, radiusY: r }, brush, width, None);
            self.brush.SetColor(&rgb(CLAUDE_ORANGE, 1.0));
            self.gfx.arc(t, cx, ring_cy, r, width, window.map_or(0.0, |w| w.0), brush);
            let pct = window.map_or("–".to_string(), |w| format!("{}%", (w.0 * 100.0).round() as u32));
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            self.gfx.text(t, &pct, &fonts.label_center, col(top + 42.0, top + 58.0), brush);
        }
        self.draw_privacy_dots_centred(t, brush, cx, h - 12.0 * s, alpha);
    }

    /// The fuller of the two Claude limits (0–1), for the 90% pop-up.
    pub(crate) fn claude_peak(&self) -> f32 {
        let u = &self.claude_usage;
        u.session.map_or(0.0, |w| w.0).max(u.weekly.map_or(0.0, |w| w.0))
    }

    /// Claude page: ✳ Claude [plan] … updated, then big Session and Weekly rings with a pace
    /// marker (how much of the window has passed), the reset time and how usage keeps pace.
    pub(crate) unsafe fn draw_claude(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let w_box = self.w_box();
        let ox = cx - w_box / 2.0 * s;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| v * s;
        let point = |x: f32, v: f32| Vector2 { X: at(x), Y: y(v) };
        let fonts = &self.gfx.fonts;
        let u = &self.claude_usage;
        let (now, offset) = (SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64), claude::local_offset());

        // Title: orange asterisk, "Claude", the plan in an orange tag; "3 min ago" on the right.
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(CLAUDE_ORANGE, 1.0));
        for k in 0..3 {
            let a = std::f32::consts::PI / 3.0 * k as f32 + std::f32::consts::FRAC_PI_2;
            let (dx, dy) = (a.cos() * 6.0, a.sin() * 6.0);
            t.DrawLine(point(10.0 - dx, 18.0 - dy), point(10.0 + dx, 18.0 + dy), brush, y(2.0), None);
        }
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.gfx.text(t, "Claude", &fonts.pill, rect(at(24.0), y(8.0), at(w_box), y(28.0)), brush);
        if !u.plan.is_empty() {
            let x = 24.0 + self.gfx.measure("Claude", &fonts.pill) / s + 8.0;
            let w = self.gfx.measure(&u.plan, &fonts.caption) / s + 14.0;
            let tag = rect(at(x), y(10.0), at(x + w), y(26.0));
            self.brush.SetColor(&rgb(CLAUDE_ORANGE, 1.0));
            self.brush.SetOpacity(alpha * 0.22);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: tag, radiusX: y(8.0), radiusY: y(8.0) }, brush);
            self.brush.SetOpacity(alpha);
            self.gfx.text(t, &u.plan, &fonts.caption, tag, brush);
        }
        self.brush.SetColor(&rgb(0x6E6E73, 1.0));
        self.gfx.text(t, &claude::ago_text(now, u.updated), &fonts.time_right, rect(at(w_box - 160.0), y(8.0), at(w_box - 6.0), y(28.0)), brush);

        let message = match u.state {
            claude::State::NoLogin => Some("Claude Code's sign-in has expired"),
            claude::State::Error => Some("Couldn't reach Claude"),
            claude::State::NoLimits => Some("No usage limits on this plan"),
            claude::State::Loading if u.session.is_none() => Some("Loading…"),
            _ => None,
        };
        // With no numbers yet, just the message in the middle.
        if u.session.is_none() && u.weekly.is_none() {
            self.brush.SetColor(&rgb(0x98989F, 1.0));
            self.gfx.text(t, message.unwrap_or("No usage yet"), &fonts.label_center, rect(at(0.0), y(78.0), at(w_box), y(98.0)), brush);
            if u.state == claude::State::NoLogin {
                self.brush.SetColor(&rgb(0x6E6E73, 1.0));
                let how = if self.prefs.edge.sideways() { "Run claude in a terminal" } else { "Run claude in a terminal and sign in. The Claude app's own sign-in is separate." };
                self.gfx.text(t, how, &fonts.small_center, rect(at(0.0), y(100.0), at(w_box), y(118.0)), brush);
            }
            return Vec::new();
        }
        // Old numbers fade while the latest poll failed; the failure shows under the rings.
        let fade = if message.is_some() { 0.5 } else { 1.0 };
        let col_w = w_box / 2.0;
        let (ring_cy, r, width) = (84.0, 38.0, 7.0);
        let windows = [("5-hour session", u.session, claude::SESSION_SECS), ("Weekly", u.weekly, claude::WEEK_SECS)];
        for (i, (label, window, len)) in windows.into_iter().enumerate() {
            let x = col_w * (i as f32 + 0.5);
            let pace = window.and_then(|(used, reset)| claude::pace(used, reset, len, now));
            self.stagger(t, 1 + 2 * i);
            let shown = window.map(|(used, _)| self.fx_fill(look::fx_id(("claude", i)), used));
            let hot = self.over(("claude", i), &rect(at(x - col_w / 2.0), y(34.0), at(x + col_w / 2.0), y(176.0)));
            let (r, width) = (r + 2.0 * hot, width + 2.0 * hot);
            self.brush.SetOpacity(alpha * fade);
            self.brush.SetColor(&rgb(0x2C2C2E, 1.0));
            t.DrawEllipse(&D2D1_ELLIPSE { point: point(x, ring_cy), radiusX: y(r), radiusY: y(r) }, brush, y(width), None);
            self.brush.SetColor(&rgb(CLAUDE_ORANGE, 1.0));
            if let Some(used) = shown {
                self.gfx.arc(t, at(x), y(ring_cy), y(r), y(width), used, brush);
            }
            // Pace marker: a white tick across the ring at how much of the window has passed.
            if let Some((elapsed, _)) = pace {
                let a = std::f32::consts::TAU * elapsed - std::f32::consts::FRAC_PI_2;
                let (c, sn) = (a.cos(), a.sin());
                let (r0, r1) = (r - width, r + width);
                self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
                t.DrawLine(point(x + c * r0, ring_cy + sn * r0), point(x + c * r1, ring_cy + sn * r1), brush, y(2.5), None);
            }
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            let text = shown.map_or("–".to_string(), |v| format!("{}%", (v * 100.0).round() as u32));
            self.gfx.text(t, &text, &fonts.ring_big, rect(at(x - r), y(ring_cy - 14.0), at(x + r), y(ring_cy + 14.0)), brush);
            self.stagger(t, 2 + 2 * i);
            self.brush.SetOpacity(alpha);
            self.gfx.text(t, label, &fonts.label_center, rect(at(x - col_w / 2.0), y(132.0), at(x + col_w / 2.0), y(146.0)), brush);
            let row = |top: f32| rect(at(x - col_w / 2.0 + 4.0), y(top), at(x + col_w / 2.0 - 4.0), y(top + 15.0));
            self.brush.SetColor(&rgb(0x98989F, 1.0));
            let detail = message.map_or_else(|| window.map_or(String::new(), |(_, reset)| claude::resets_text(now, reset, offset)), str::to_string);
            self.gfx.text(t, &detail, &fonts.small_center, row(146.0), brush);
            let (colour, words) = match pace.map(|p| p.1).filter(|_| message.is_none()) {
                Some(claude::Pace::Plenty) => (0x30D158, "Plenty left".to_string()),
                Some(claude::Pace::Steady) => (0x98989F, "On pace".to_string()),
                Some(claude::Pace::Ahead(p)) => {
                    let reset = window.map_or(0, |w| w.1);
                    (CLAUDE_ORANGE, format!("~{}% by {}", (p * 100.0).round() as u32, claude::clock_text(now, reset, offset)))
                }
                Some(claude::Pace::RunsOut(out)) => (0xFF453A, format!("Runs out ~{}", claude::clock_text(now, out, offset))),
                None => (0, String::new()),
            };
            self.brush.SetColor(&rgb(colour, 1.0));
            self.gfx.text(t, &words, &fonts.small_center, row(161.0), brush);
        }
        Vec::new()
    }

    /// Claude focus or its numbers changed: swap the bar / clock for the Claude status.
    pub(crate) unsafe fn claude_resize(&mut self) {
        if !self.hovered {
            self.set_bar_mode(self.covered);
            self.set_expanded(false);
        }
        self.redraw();
    }
}
