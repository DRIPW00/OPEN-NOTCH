//! The notch's sizes: closed / open / drop sizes, the card's width, how open it is, page lists and list heights, and the shape's size on its edge.

use super::*;

/// A pill floats this far from the screen's edge, design px...
pub(crate) const FLOAT: f32 = 6.0;
/// ...and in our top bar this far from the bar's own edges.
pub(crate) const INSET: f32 = 3.0;

impl App {
    /// The whole canvas, px: the open notch's window.
    pub(crate) fn canvas(&self) -> (i32, i32) {
        let more = if self.pill() { FLOAT } else { 0.0 };
        let (w, h) = if self.prefs.edge.sideways() { (CANVAS_H + more, CANVAS_W) } else { (CANVAS_W, CANVAS_H + more) };
        let (along, up) = self.dock_room(true);
        ((w * self.dpi_scale + along).round() as i32, (h * self.dpi_scale + up).round() as i32)
    }

    /// How large the window has to be for what's shown now, px: all of the canvas for the card,
    /// closed or with a pop-up only the middle of it.
    pub(crate) fn room(&self) -> (i32, i32) {
        let whole = self.canvas();
        if self.card_out || self.hovered || self.dropping || self.in_settings {
            return whole;
        }
        let (w, h) = self.closed_size();
        let (along, depth) = self.shape_size(w.max(self.width.value), h.max(self.height.value));
        let (aside, up) = self.dock_room(false);
        let (along, depth) = (along + aside, depth + up);
        let edge = self.prefs.edge;
        edge.along_depth_px(snug(edge.along_depth_px(whole), (along, depth), self.dpi_scale))
    }

    /// Settings > Appearance > Shape (the new look's).
    pub(crate) fn pill(&self) -> bool {
        self.fancy() && self.prefs.pill
    }

    /// How far in from the edge a pill's content is moved, design px. In the top bar it stays in
    /// line with the bar's own.
    pub(crate) fn float(&self) -> f32 {
        if !self.pill() || self.in_bar() { 0.0 } else { 2.0 + (FLOAT - 2.0) * self.off_bar() }
    }

    /// The shape as it is this frame, px: along its edge, in from it, and how far it's away from it.
    pub(crate) fn shape_now(&self) -> (f32, f32, f32) {
        if self.on_dock() {
            return self.shape_on_dock();
        }
        let (along, depth) = self.shape_size(self.width.value, self.height.value);
        if !self.pill() {
            return (along, depth, 0.0);
        }
        let s = self.dpi_scale;
        let inset = if self.in_bar() { INSET * s } else { 0.0 };
        let below = inset * (1.0 - ((depth / s - CLOSED.1) / 30.0).clamp(0.0, 1.0));
        (along, (depth - inset - below).max(1.0), self.float() * s + inset)
    }

    /// The shape's middle along the edge, px in the window.
    pub(crate) fn middle(&self) -> f32 {
        self.prefs.edge.along_depth(self.px_w as f32, self.px_h as f32).0 / 2.0 + if self.on_dock() { self.slide() } else { 0.0 }
    }

    /// From the shape's own canvas (hanging from the top) to the window.
    pub(crate) fn shape_at(&self) -> Matrix3x2 {
        Matrix3x2::translation(0.0, self.shape_now().2) * self.prefs.edge.shape_transform(self.px_w as f32, self.px_h as f32)
    }

    /// The open card's width: narrow on a left/right edge.
    pub(crate) fn card_w(&self) -> f32 {
        if self.side_strip() {
            strip::STRIP_W
        } else if self.tall() {
            self.tall_w()
        } else if self.prefs.edge.sideways() {
            self.side_card_w()
        } else if self.staged() {
            head::PAGE_W + 2.0 * head::PAD
        } else {
            CARD_W
        }
    }

    /// The side card's width: wider while a list is open on Network or Controls.
    pub(crate) fn side_card_w(&self) -> f32 {
        let list = !self.in_settings && matches!(self.page_kind(), Page::Network | Page::Controls);
        if list { SIDE_LIST_W } else { SIDE_CARD_W }
    }

    /// The pages' content width inside the card (design pixels).
    pub(crate) fn w_box(&self) -> f32 {
        if self.side_strip() {
            strip::STRIP_W - 16.0
        } else if self.tall() {
            head::TALL_W
        } else if self.prefs.edge.sideways() {
            self.side_card_w() - 2.0 * SIDE_PAD
        } else {
            CARD_W - 2.0 * MUSIC_PAD // as wide as head::PAGE_W
        }
    }

    /// Room for the lyric lines on the Music page, while the song has them.
    pub(crate) fn lyrics_h(&self) -> f32 {
        match self.lyric_lines() {
            Some(_) if self.lyrics_tall && self.staged() => LYRICS_TALL_H,
            Some(_) => LYRICS_H,
            None => 0.0,
        }
    }

    /// The closed notch's content box (across × down). On a side edge it's a tall pill, and
    /// the thin bar runs along the edge; the new-song pop-up slides out sideways as is.
    pub(crate) fn closed_size(&self) -> (f32, f32) {
        let (w, h) = self.closed_box();
        let toast = self.hud == Some(Hud::Toast);
        let (w, h) = if toast { self.pop_size() } else { (w, h) };
        // On the dock that's in its end, and nothing rises out of it.
        if self.on_dock() && h <= HUD.1 {
            return (self.width.target, onepiece::BEHIND);
        }
        if toast {
            return (w, h);
        }
        // Room for the timer beside the clock or the song.
        let idle = self.hud.is_none() && h > BAR.1 && !self.prefs.edge.sideways() && !self.ai_shown_closed();
        let w = if idle && self.fancy() && self.prefs.has(Part::Chip) { w + self.timer.chip_w() } else { w };
        // In the top bar everything closed is the bar's own height, so nothing hangs below it.
        (w, if self.in_bar() { h.min(desk::BAR_H) } else { h })
    }

    /// Is the notch sitting in our own top bar?
    pub(crate) fn in_bar(&self) -> bool {
        self.desk.is_some() && self.prefs.edge == Edge::Top && !self.prefs.no_bar()
    }

    /// Settings opens from the top bar: the notch needs no gear. Classic keeps its own.
    pub(crate) fn gear_in_bar(&self) -> bool {
        self.fancy() && self.desk.is_some() && self.prefs.has(Part::Bar)
    }

    /// How much of its shadow the notch shows: in the new look only the open card has one, and in
    /// Classic there's none while it's no taller than the top bar, or it'd fall on the windows
    /// below.
    pub(crate) fn halo(&self) -> f32 {
        if self.fancy() {
            return if self.prefs.has(Part::Shadow) { self.openness().clamp(0.0, 1.0) } else { 0.0 };
        }
        self.off_bar() * if self.in_bar() { below_bar(self.height.value) } else { 1.0 }
    }

    /// The next song's lyrics are being looked up, and the notch still has the width for the last
    /// one's: it keeps it for a moment, or it would shrink and grow again between two songs.
    fn awaits_lyrics(&self) -> bool {
        self.lyrics.is_none() && self.lyrics_asked.is_some() && self.lyrics_since.elapsed() < Duration::from_secs(4) && self.width.target >= LYRIC_CLOSED.0
    }

    fn closed_box(&self) -> (f32, f32) {
        let side = self.prefs.edge.sideways();
        if self.hud == Some(Hud::Track) {
            if side { SIDE_TRACK_HUD } else { TRACK_HUD }
        } else if self.hud == Some(Hud::Note) && self.tall() {
            (self.note.wide, toast::SIDE_SMALL.1)
        } else if self.hud.is_some() {
            if side { SIDE_CLOSED } else { HUD }
        } else if self.covered && !self.prefs.always_show && !self.music_holds() && !self.ai_shown_closed() {
            if side { (BAR.1, BAR.0) } else { BAR }
        } else if side {
            SIDE_CLOSED
        } else if self.fancy() && self.music && !self.ai_shown_closed() && (self.lyric_lines().is_some() || self.awaits_lyrics()) && self.current().is_some_and(|s| s.status == Status::Playing) {
            LYRIC_CLOSED // room for the line being sung
        } else if !self.shelf.is_empty() {
            (CLOSED.0 + SHELF_CLOSED_EXTRA, CLOSED.1)
        } else {
            CLOSED
        }
    }

    pub(crate) fn open_size(&self) -> (f32, f32) {
        if self.in_settings {
            return (self.card_w(), self.settings_height());
        }
        if self.side_strip() {
            return (strip::STRIP_W, strip::strip_height(self.page_kind()));
        }
        if self.tall() {
            return (self.tall_w(), self.tall_h(self.page_kind()));
        }
        if self.prefs.edge.sideways() {
            let h = match self.page_kind() {
                Page::Home => SIDE_HOME_H + self.cal_h(),
                Page::Music => SIDE_MUSIC_H + self.lyrics_h(),
                Page::Shelf => SIDE_SHELF_H,
                Page::Controls => SIDE_CONTROLS_H + self.device_list_height().map_or(0.0, |h| h + 8.0),
                Page::Network => SIDE_NET_H + self.net_list_height().map_or(0.0, |h| h + 8.0),
                Page::System => SIDE_SYSTEM_H,
                Page::Claude | Page::Codex | Page::Copilot | Page::Antigravity => CLAUDE_H,
                Page::Clipboard => self.clip_page_h(),
                Page::Timer | Page::Todo | Page::Notes => SIDE_HOME_H, // the new look's only
            };
            return (self.side_card_w(), h);
        }
        if self.staged() {
            return (self.card_w(), self.staged_h(self.page_kind()));
        }
        let h = match self.page_kind() {
            Page::Home => HOME_H + self.cal_h(),
            Page::Music => MUSIC_H + self.lyrics_h(),
            Page::Shelf => SHELF_H,
            Page::Controls => CONTROLS_H + self.device_list_height().map_or(0.0, |h| h + 8.0),
            Page::Network => NET_H + self.net_list_height().map_or(0.0, |h| h + 8.0),
            Page::System => SYSTEM_H,
            Page::Claude | Page::Codex | Page::Copilot | Page::Antigravity => CLAUDE_H,
            Page::Clipboard => self.clip_page_h(),
            Page::Timer | Page::Todo | Page::Notes => HOME_H, // the new look's only
        };
        (CARD_W, h)
    }

    /// Home, Music while an app has something loaded, then Controls.
    pub(crate) fn pages(&self) -> Vec<Page> {
        // Home first, then the rest in your order (Settings), skipping hidden ones and
        // Music / Shelf while they have nothing to show.
        let mut pages = vec![Page::Home];
        for &page in &self.prefs.order {
            let has_content = match page {
                Page::Music => self.has_media(),
                Page::Shelf => !self.shelf.is_empty(),
                Page::Claude => self.claude_present,
                Page::Clipboard => !self.clips.is_empty() || !self.pins.is_empty(),
                Page::Timer | Page::Todo | Page::Notes => self.fancy(),
                Page::Codex | Page::Copilot | Page::Antigravity => false, // beside Claude
                _ => true,
            };
            if self.prefs.hidden.contains(&page) {
                continue;
            }
            if page == Page::Claude && self.fancy() {
                pages.extend(self.ai_pages());
            } else if has_content {
                pages.push(page);
            }
        }
        pages
    }

    /// Rows in the open Wi-Fi / Bluetooth list (capped), and the list's height.
    pub(crate) fn net_rows(&self) -> Option<usize> {
        let bt = self.net_list?;
        let on = if bt { self.radio_state.bluetooth } else { self.radio_state.wifi }.unwrap_or(true);
        let n = match (on, bt) {
            (false, _) => 1, // just "… is off"
            (true, true) => self.bt_state.devices.len(),
            (true, false) => self.wifi_state.networks.len(),
        };
        Some(n.clamp(1, MAX_DEVICES))
    }

    pub(crate) fn net_list_height(&self) -> Option<f32> {
        Some(LIST_HEADER + self.net_rows()? as f32 * 34.0 + 8.0 + if self.password_row_shown() { PASSWORD_ROW } else { 0.0 })
    }

    /// Is the password row showing (its network is in the visible part of the list)?
    pub(crate) fn password_row_shown(&self) -> bool {
        self.net_list == Some(false)
            && self.radio_state.wifi != Some(false)
            && self.pw_ssid.as_ref().is_some_and(|ssid| self.wifi_state.networks.iter().take(MAX_DEVICES).any(|n| &n.ssid == ssid))
    }

    /// The System page samples CPU/GPU only while it's on screen.
    pub(crate) unsafe fn update_stats_wanted(&mut self) {
        self.in_use();
        self.update_ticker(); // another page may have nothing on it that moves
        self.stats.set_wanted(self.hovered && self.page_kind() == Page::System);
        self.update_notes();
        self.claude.set_fast(self.ai_focus == Some(ai::Who::Claude) || (self.hovered && self.page_kind() == Page::Claude));
        self.ai.set_fast(self.hovered && (matches!(self.page_kind(), Page::Codex | Page::Copilot | Page::Antigravity) || self.page_kind() == Page::Claude && self.ai_together()));
    }

    pub(crate) fn page_count(&self) -> usize {
        self.pages().len()
    }

    pub(crate) fn page_kind(&self) -> Page {
        let pages = self.pages();
        pages[self.page.min(pages.len() - 1)]
    }

    /// The open device list: which devices, and which one is the default.
    pub(crate) fn picker_devices(&self) -> Option<(bool, Vec<audio::Device>, Option<String>)> {
        let input = self.picker?;
        let (list, default) = if input {
            (&self.sound.inputs, &self.sound.default_input)
        } else {
            (&self.sound.outputs, &self.sound.default_output)
        };
        Some((input, list.iter().take(MAX_DEVICES).cloned().collect(), default.clone()))
    }

    /// Height of the open device list, if one is open.
    pub(crate) fn device_list_height(&self) -> Option<f32> {
        let (_, devices, _) = self.picker_devices()?;
        Some(12.0 + devices.len().max(1) as f32 * 34.0)
    }

    /// How open the notch is: 0 = closed, 1 = open. Measured against the shortest page, so
    /// sliding to a taller page never fades the content.
    pub(crate) fn openness(&self) -> f32 {
        if !self.card_out {
            return 0.0; // it's a pop-up that makes it this large
        }
        let closed = self.closed_size();
        if self.prefs.edge.sideways() {
            // The pill grows out from the side and along it: open once both are (nearly)
            // there. An axis that hardly changes counts as there already.
            let open = self.open_size();
            // By what every page has, or going to a taller one would fade it all for a moment.
            let open = if self.tall() { (open.0, self.column_h()) } else { open };
            let progress = |now: f32, from: f32, to: f32| if (to - from).abs() < 12.0 { 1.0 } else { (now - from) / (to - from) };
            return progress(self.width.value, closed.0, open.0).min(progress(self.height.value, closed.1, open.1));
        }
        (self.height.value - closed.1) / (SHORTEST_PAGE_H - closed.1).max(1.0)
    }

    /// Where content laid out for `layout` goes on this edge.
    pub(crate) fn view_for(&self, layout: (f32, f32)) -> Matrix3x2 {
        let s = self.dpi_scale;
        let (dx, dy) = self.prefs.edge.content_offset(self.px_w as f32, self.px_h as f32, layout.0 * s, layout.1 * s);
        let float = self.float() * s;
        match self.prefs.edge {
            Edge::Top => Matrix3x2::translation(dx, dy + float),
            Edge::Bottom if self.on_dock() => Matrix3x2::translation(dx + self.slide(), dy - self.shape_on_dock().2),
            Edge::Bottom => Matrix3x2::translation(dx, dy - float),
            Edge::Left => Matrix3x2::translation(dx + float + (self.aside() * s).round(), dy),
            Edge::Right => Matrix3x2::translation(dx - float + (self.aside() * s).round(), dy),
        }
    }

    pub(crate) fn drop_size(&self) -> (f32, f32) {
        if self.prefs.edge.sideways() { (SIDE_CARD_W, 180.0) } else { DROP }
    }

    /// The notch's size in pixels as (along its edge, in from its edge).
    pub(crate) fn shape_size(&self, w: f32, h: f32) -> (f32, f32) {
        let s = self.dpi_scale;
        self.prefs.edge.along_depth(w.max(1.0) * s, h.max(1.0) * s)
    }

    /// 0 on the thin bar, 1 once the notch is its closed size: the closed content and the
    /// shadow fade in between.
    pub(crate) fn off_bar(&self) -> f32 {
        if self.on_dock() {
            return 1.0;
        }
        let (_, depth) = self.prefs.edge.along_depth(self.width.value, self.height.value);
        let closed = if self.prefs.edge.sideways() { SIDE_CLOSED.0 } else { CLOSED.1 };
        ((depth - BAR.1) / (closed - BAR.1)).clamp(0.0, 1.0)
    }
}

/// The part of the canvas (along × depth) that a closed notch of this shape needs, with its
/// curves, its shadow and where its springs take it. As much is left out at one end as at the
/// other, so the middle stays on the same pixel; the depth stays odd or even for the same reason.
fn snug(whole: (i32, i32), shape: (f32, f32), s: f32) -> (i32, i32) {
    const AROUND: f32 = 24.0;
    let along = shape.0 + 2.0 * (SIDE_SHOULDER + AROUND) * s;
    let out = ((whole.0 as f32 - along) / 2.0).floor().max(0.0) as i32;
    let deep = whole.1.min((shape.1 + (FLOAT + AROUND) * s).ceil() as i32);
    (whole.0 - 2 * out, whole.1 - (whole.1 - deep) / 2 * 2)
}

/// 0 while the notch is no taller than the top bar, 1 from 24 px below it.
fn below_bar(height: f32) -> f32 {
    ((height - desk::BAR_H) / 24.0).clamp(0.0, 1.0)
}

#[cfg(test)]
#[path = "tests/sizes.rs"]
mod tests;
