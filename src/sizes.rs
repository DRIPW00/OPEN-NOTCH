//! The notch's sizes: closed / open / drop sizes, the card's width, how open it is, page lists and list heights, and the shape's size on its edge.

use super::*;

impl App {
    /// The open card's width: narrow on a left/right edge.
    pub(crate) fn card_w(&self) -> f32 {
        if self.side_strip() {
            strip::STRIP_W
        } else if self.prefs.edge.sideways() {
            self.side_card_w()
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
        } else if self.prefs.edge.sideways() {
            self.side_card_w() - 2.0 * SIDE_PAD
        } else {
            CARD_W - 2.0 * MUSIC_PAD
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
        // In the top bar everything closed is the bar's own height, so nothing hangs below it.
        (w, if self.in_bar() { h.min(desk::BAR_H) } else { h })
    }

    /// Is the notch sitting in our own top bar?
    pub(crate) fn in_bar(&self) -> bool {
        self.desk.is_some() && self.prefs.edge == Edge::Top && !self.prefs.bar_hides
    }

    /// Settings opens from the top bar: the notch needs no gear. Classic keeps its own.
    pub(crate) fn gear_in_bar(&self) -> bool {
        self.fancy() && self.desk.is_some()
    }

    /// How much of its shadow the notch shows: none in the new look, and in Classic none while
    /// it's no taller than the top bar, or it'd fall on the windows below.
    pub(crate) fn halo(&self) -> f32 {
        if self.fancy() {
            return 0.0;
        }
        self.off_bar() * if self.in_bar() { below_bar(self.height.value) } else { 1.0 }
    }

    fn closed_box(&self) -> (f32, f32) {
        let side = self.prefs.edge.sideways();
        if self.hud == Some(Hud::Track) {
            if side { SIDE_TRACK_HUD } else { TRACK_HUD }
        } else if self.hud.is_some() {
            if side { SIDE_CLOSED } else { HUD }
        } else if self.covered && !self.prefs.always_show && !self.music_holds() && !self.claude_shown() {
            if side { (BAR.1, BAR.0) } else { BAR }
        } else if side {
            SIDE_CLOSED
        } else if self.fancy() && self.music && !self.claude_shown() && self.lyric_lines().is_some() {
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
            return (strip::STRIP_W, self.strip_h(self.page_kind()));
        }
        if self.prefs.edge.sideways() {
            let h = match self.page_kind() {
                Page::Home => SIDE_HOME_H + self.cal_h(),
                Page::Music => SIDE_MUSIC_H + self.lyrics_h(),
                Page::Shelf => SIDE_SHELF_H,
                Page::Controls => SIDE_CONTROLS_H + self.quick_h() + self.device_list_height().map_or(0.0, |h| h + 8.0),
                Page::Network => SIDE_NET_H + self.net_list_height().map_or(0.0, |h| h + 8.0),
                Page::System => SIDE_SYSTEM_H,
                Page::Claude => CLAUDE_H,
                Page::Clipboard => self.clip_page_h(),
            };
            return (self.side_card_w(), h);
        }
        let h = match self.page_kind() {
            Page::Home => self.cal_h() + if self.staged() { stage::NEW_HOME_H } else { HOME_H },
            Page::Music => self.lyrics_h() + if self.staged() { stage::NEW_MUSIC_H } else { MUSIC_H },
            Page::Shelf => SHELF_H,
            Page::Controls => CONTROLS_H + self.quick_h() + self.device_list_height().map_or(0.0, |h| h + 8.0),
            Page::Network => NET_H + self.net_list_height().map_or(0.0, |h| h + 8.0),
            Page::System => SYSTEM_H,
            Page::Claude => CLAUDE_H,
            Page::Clipboard => self.clip_page_h(),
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
                Page::Clipboard => !self.clips.is_empty(),
                _ => true,
            };
            if has_content && !self.prefs.hidden.contains(&page) {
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
    pub(crate) fn update_stats_wanted(&self) {
        self.stats.set_wanted(self.hovered && self.page_kind() == Page::System);
        self.claude.set_fast(self.claude_focus || (self.hovered && self.page_kind() == Page::Claude));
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
        let closed = self.closed_size();
        if self.prefs.edge.sideways() {
            // The pill grows out from the side and along it: open once both are (nearly)
            // there. An axis that hardly changes counts as there already.
            let open = self.open_size();
            let progress = |now: f32, from: f32, to: f32| if (to - from).abs() < 12.0 { 1.0 } else { (now - from) / (to - from) };
            return progress(self.width.value, closed.0, open.0).min(progress(self.height.value, closed.1, open.1));
        }
        (self.height.value - closed.1) / (SHORTEST_PAGE_H - closed.1).max(1.0)
    }

    /// Where content laid out for `layout` goes on this edge.
    pub(crate) fn view_for(&self, layout: (f32, f32)) -> Matrix3x2 {
        let s = self.dpi_scale;
        let (dx, dy) = self.prefs.edge.content_offset(self.px_w as f32, self.px_h as f32, layout.0 * s, layout.1 * s);
        Matrix3x2::translation(dx, dy)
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
        let (_, depth) = self.prefs.edge.along_depth(self.width.value, self.height.value);
        let closed = if self.prefs.edge.sideways() { SIDE_CLOSED.0 } else { CLOSED.1 };
        ((depth - BAR.1) / (closed - BAR.1)).clamp(0.0, 1.0)
    }
}

/// 0 while the notch is no taller than the top bar, 1 from 24 px below it.
fn below_bar(height: f32) -> f32 {
    ((height - desk::BAR_H) / 24.0).clamp(0.0, 1.0)
}

#[cfg(test)]
#[path = "tests/sizes.rs"]
mod tests;
