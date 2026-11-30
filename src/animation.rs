//! The notch's motion: growing and shrinking (set_expanded), the frame loop (tick), page scrolling, hover and the privacy bubble, DPI changes.

use super::*;

impl App {
    pub(crate) unsafe fn set_expanded(&mut self, expanded: bool) {
        let ((w, h), config) = if self.dropping {
            (self.drop_size(), EXPAND)
        } else if expanded {
            (self.open_size(), EXPAND)
        } else {
            (self.closed_size(), COLLAPSE)
        };
        self.width.set_target(w, config);
        self.height.set_target(h, config);
        self.start_animation();
        self.update_ticker();
    }

    /// The message loop sees this and draws one frame per refresh until everything settles.
    pub(crate) fn start_animation(&mut self) {
        if !self.animating {
            self.animating = true;
            self.last_frame = None;
        }
    }

    /// Mouse wheel / touchpad on the open notch: one page per step.
    pub(crate) unsafe fn on_scroll(&mut self, delta: i32) {
        if !self.hovered || self.in_settings || self.page_count() < 2 {
            return;
        }
        // Ignore the tail of a fling right after a switch.
        if self.last_page_switch.elapsed() < Duration::from_millis(350) {
            self.wheel = 0;
            return;
        }
        self.wheel += delta;
        if self.wheel.abs() >= SCROLL_STEP {
            let dir = if self.wheel > 0 { 1 } else { -1 };
            self.wheel = 0;
            self.step_page(dir);
        }
    }

    /// Hover target changed: handles the camera/mic bubble's delay and animation.
    pub(crate) unsafe fn set_hover_action(&mut self, action: Option<Action>) {
        if action == self.hover_action {
            return;
        }
        self.hover_action = action.clone();
        match action {
            Some(Action::Privacy(flag)) => {
                if let Some(r) = self.hits.iter().find(|(_, a)| a == &Action::Privacy(flag)).map(|(r, _)| *r) {
                    self.bubble_anchor = r;
                }
                if self.bubble.target > 0.5 {
                    self.bubble_flag = Some(flag); // already showing: just switch
                } else {
                    self.bubble_pending = Some(flag);
                    SetTimer(Some(self.hwnd), BUBBLE_TIMER, BUBBLE_DELAY_MS, None);
                }
            }
            _ => {
                let _ = KillTimer(Some(self.hwnd), BUBBLE_TIMER);
                self.bubble_pending = None;
                if self.bubble.target > 0.0 {
                    self.bubble.set_target(0.0, POP_OUT);
                    self.start_animation();
                }
            }
        }
    }

    /// The hover delay passed while still on the indicator: pop the bubble.
    pub(crate) unsafe fn show_bubble(&mut self) {
        let _ = KillTimer(Some(self.hwnd), BUBBLE_TIMER);
        if let Some(flag) = self.bubble_pending.take() {
            if self.hover_action == Some(Action::Privacy(flag)) {
                self.bubble_flag = Some(flag);
                self.bubble.set_target(1.0, POP_IN);
                self.start_animation();
            }
        }
    }

    /// Draw one animation frame. Called once per screen refresh while animating.
    pub(crate) unsafe fn tick(&mut self) {
        let now = Instant::now();
        // First frame of an animation: assume one refresh has passed, so it starts moving
        // straight away. Cap long gaps (e.g. after a hitch) so nothing jumps.
        let dt = match self.last_frame {
            Some(previous) => (now - previous).as_secs_f32().min(0.05),
            None => 1.0 / self.refresh_hz,
        };
        self.last_frame = Some(now);
        let dt = dt * settings::SPEEDS[self.prefs.speed].1; // Settings > Motion > Animation speed

        self.width.step(dt);
        self.height.step(dt);
        self.page_pos.step(dt);
        self.bubble.step(dt);
        self.hud_mix.step(dt);
        self.music_mix.step(dt);
        self.drop_mix.step(dt);
        for (_, row) in self.row_y.iter_mut() {
            row.step(dt);
        }
        let _ = self.render();

        if self.width.is_settled()
            && self.height.is_settled()
            && self.page_pos.is_settled()
            && self.bubble.is_settled()
            && self.hud_mix.is_settled()
            && self.music_mix.is_settled()
            && self.drop_mix.is_settled()
            && self.row_y.iter().all(|(_, r)| r.is_settled())
        {
            if self.bubble.target == 0.0 {
                self.bubble_flag = None;
            }
            // Slid round the ring past the end: same place, back in 0..count.
            if self.page_pos.value != self.page as f32 {
                self.page_pos = Ease::new(self.page as f32);
            }
            self.animating = false;
        }
    }

    pub(crate) unsafe fn on_dpi_changed(&mut self, dpi: u32) {
        self.dpi_scale = dpi as f32 / 96.0;
        let _ = self.gfx.set_scale(self.dpi_scale);
        let _ = self.resize_surface();
        self.position_window();
        self.refresh_display_info();
        let _ = self.render();
    }
}
