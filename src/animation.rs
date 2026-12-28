//! The notch's motion: growing and shrinking (set_expanded), the frame loop (tick), page scrolling, hover and the privacy bubble, DPI changes.

use super::*;
use spring::SpringConfig;

impl App {
    /// How the notch and what's in it come and go, in this look.
    pub(crate) fn coming(&self) -> SpringConfig {
        if self.fancy() { spring::APPEAR } else { EXPAND }
    }

    pub(crate) fn going(&self) -> SpringConfig {
        if self.fancy() { spring::VANISH } else { COLLAPSE }
    }

    pub(crate) unsafe fn set_expanded(&mut self, expanded: bool) {
        let ((w, h), config) = if self.dropping {
            (self.drop_size(), self.coming())
        } else if expanded {
            (self.open_size(), self.coming())
        } else {
            (self.closed_size(), self.going())
        };
        let (cw, ch) = if self.fancy() && (expanded || self.dropping) { if self.prefs.edge.sideways() { (look::POUR_SIDE, look::POUR_SIDE) } else { (look::POUR_W, look::POUR_H) } } else if self.fancy() && !self.prefs.edge.sideways() { (spring::MOVE, config) } else { (config, config) };
        self.card_out |= expanded || self.dropping;
        if self.on_dock() && self.height.value <= 0.0 && h > 0.0 {
            // From behind the dock's edge, as wide as it will be.
            (self.width, self.height) = (Spring::new(w), Spring::new(0.0));
        }
        self.width.set_target(w, cw);
        self.height.set_target(h, ch);
        let room = self.room();
        let _ = self.fit_surface((room.0.max(self.px_w), room.1.max(self.px_h))); // fails only if Windows is out of memory
        if room != (self.px_w, self.px_h) {
            self.rest_later(); // then it's made smaller
        }
        self.start_animation();
        self.update_ticker();
    }

    /// What's on the closed notch decides its size: whatever changed that, it's on its way to the
    /// right one by the next frame drawn. (It used to stay as wide as the last song's lyrics.)
    pub(crate) unsafe fn keep_size(&mut self) {
        let now = (self.width.target, self.height.target);
        if !self.hovered && !self.dropping && !self.in_settings && self.quitting.is_none() && now != self.closed_size() {
            self.set_expanded(false);
        }
        // Files on the shelf or a timer need more of the dock.
        if self.desk.as_ref().is_some_and(|d| self.on_dock() && (d.dock.end - self.end_w() * self.dpi_scale).abs() > 0.5) {
            self.dock_changed();
        }
    }

    /// Out of the screen's edge, to its place (new look).
    pub(crate) unsafe fn come_in(&mut self) {
        if !self.fancy() {
            return;
        }
        let side = self.prefs.edge.sideways();
        let (w, h) = self.closed_size();
        if self.on_dock() {
            self.height = Spring::new(h); // it's in the dock, and comes with it
            return;
        }
        (self.width, self.height) = if side { (Spring::new(0.0), Spring::new(h * 0.4)) } else { (Spring::new(w * 0.4), Spring::new(0.0)) };
        self.width.set_target(w, spring::APPEAR);
        self.height.set_target(h, spring::APPEAR);
        self.start_animation();
    }

    /// Quit: everything flows back into the edges it came from first.
    pub(crate) unsafe fn leave(&mut self) {
        if !self.fancy() || self.fullscreen || self.quitting.is_some() {
            return PostQuitMessage(0);
        }
        self.close_card();
        self.close_menu(false);
        self.close_start(false);
        self.close_prefs(false);
        self.quitting = Some(Instant::now());
        let side = self.prefs.edge.sideways();
        let (w, h) = self.closed_size();
        if !self.on_dock() {
            self.width.set_target(if side { 0.0 } else { w * 0.4 }, spring::VANISH);
            self.height.set_target(if side { h * 0.4 } else { 0.0 }, spring::VANISH);
        }
        if let Some(desk) = &mut self.desk {
            desk.hiding.slide(false);
            desk.dock.hiding.slide(false);
        }
        self.start_animation();
    }

    /// The message loop sees this and draws one frame per refresh until everything settles.
    pub(crate) fn start_animation(&mut self) {
        self.stale = true;
        if !self.animating {
            self.animating = true;
            self.last_frame = None;
            self.ready_drawing();
        }
    }

    /// The same for something that isn't drawn (`glass::step`): the notch stays as it is.
    pub(crate) fn keep_going(&mut self) {
        if !self.animating {
            self.animating = true;
            self.last_frame = None;
        }
    }

    /// Something opens or closes, and getting it ready took a moment: that's no time it moved in.
    pub(crate) fn start_afresh(&mut self) {
        self.start_animation();
        self.last_frame = None;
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
        self.fx_hover();
        self.hold_pop();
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

    /// The notch, or what's on it, is on its way somewhere. (Lights and colours that change don't count.)
    pub(crate) fn slides(&self) -> bool {
        let there = [&self.width, &self.height, &self.hud_mix, &self.music_mix, &self.drop_mix, &self.song_in].iter().all(|s| s.is_settled());
        !there || !self.page_pos.is_settled() || self.fx.borrow().enters()
    }

    /// Nothing on the notch is moving.
    fn still(&self) -> bool {
        self.width.is_settled()
            && self.height.is_settled()
            && self.page_pos.is_settled()
            && self.bubble.is_settled()
            && self.hud_mix.is_settled()
            && self.music_mix.is_settled()
            && self.drop_mix.is_settled()
            && self.song_in.is_settled()
            && self.row_y.iter().all(|(_, r)| r.is_settled())
            && self.fx.borrow().settled()
    }

    /// Draw one animation frame. Called once per screen refresh while animating.
    pub(crate) unsafe fn tick(&mut self) {
        glass::frame(true);
        let now = Instant::now();
        // First frame of an animation: assume one refresh has passed, so it starts moving
        // straight away. Cap long gaps (e.g. after a hitch) so nothing jumps.
        let dt = match self.last_frame {
            Some(previous) => look::even_dt((now - previous).as_secs_f32(), self.refresh_hz).min(0.05),
            None => 1.0 / self.refresh_hz,
        };
        let first = self.last_frame.replace(now).is_none();
        let dt = dt * self.pace();

        self.follow_sliders();
        let fading = self.step_theme(dt) | glass::step(dt);
        // Before the notch, whose end of it moves along.
        let dock = self.step_dock(dt);
        // Other windows are often all that moves.
        let draw = std::mem::take(&mut self.stale) || !self.still() || dock && self.on_dock();
        self.width.step(dt);
        self.height.step(dt);
        self.page_pos.step(dt);
        self.bubble.step(dt);
        self.hud_mix.step(dt);
        self.music_mix.step(dt);
        self.drop_mix.step(dt);
        self.song_in.step(dt);
        self.fx.get_mut().step(dt);
        for (_, row) in self.row_y.iter_mut() {
            row.step(dt);
        }
        if draw {
            gfx::moves(self.fancy() && self.slides());
            let _ = self.render();
            gfx::moves(false);
        }
        self.frames = self.frames.wrapping_add(1);
        let bar_moving = self.step_bar(dt) | dock | self.step_peek(dt) | self.step_menu(dt) | self.step_start(dt) | self.step_prefs(dt) | self.step_grab(dt) | self.step_tiles(dt);
        glass::pour();

        self.card_out &= self.hovered || self.dropping || self.in_settings || !(self.width.is_settled() && self.height.is_settled());
        if !bar_moving && !fading && !self.stale && self.still() {
            if self.bubble.target == 0.0 {
                self.bubble_flag = None;
            }
            // Slid round the ring past the end: same place, back in 0..count.
            if self.page_pos.value != self.page as f32 {
                self.page_pos = Ease::new(self.page as f32);
            }
            self.animating = false;
            glass::frame(false);
        }
        // After a rest the first frame takes longer: it moves on from here, not from before it.
        if first && now.elapsed().as_secs_f32() > 1.0 / self.refresh_hz {
            self.last_frame = Some(Instant::now());
        }
        // Gone, or something in it won't stop moving.
        if self.quitting.is_some_and(|since| !self.animating || since.elapsed() > Duration::from_millis(700)) {
            PostQuitMessage(0);
        }
    }

    pub(crate) unsafe fn on_dpi_changed(&mut self, dpi: u32) {
        self.dpi_scale = dpi as f32 / 96.0;
        self.drop_drawing(); // text sizes follow the scaling
        let _ = self.resize_surface();
        self.place_bar(false);
        self.position_window();
        self.refresh_display_info();
        let _ = self.render();
    }
}
