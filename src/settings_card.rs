//! Classic's Settings, a card in the notch: General, Motion, Pages and About tabs. The new look
//! has a window of its own (prefs_view.rs).

use super::*;
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

impl App {
    pub(crate) fn settings_height(&self) -> f32 {
        // The narrow side card puts the pill pickers and the speed selector on a line of
        // their own, under their label.
        let extra = |rows: f32| if self.prefs.edge.sideways() { rows * SETTINGS_ROW } else { 0.0 };
        match self.settings_tab {
            TAB_GENERAL => SETTINGS_CONTENT + (self.general_rows().len() + 2) as f32 * SETTINGS_ROW + extra(2.0) + 8.0,
            TAB_MOTION => SETTINGS_CONTENT + 6.0 * SETTINGS_ROW + extra(5.0) + 8.0,
            TAB_PAGES => SETTINGS_TOP + (self.card_pages().len() + 1) as f32 * SETTINGS_ROW + 8.0,
            _ => SETTINGS_CONTENT + self.about_h() + SETTINGS_ROW,
        }
    }

    /// The About tab, down to the switch at its end.
    fn about_h(&self) -> f32 {
        if self.prefs.edge.sideways() { 184.0 } else { 104.0 }
    }

    /// The pages it lists, in your order: those only the new look has aren't among them.
    pub(crate) fn card_pages(&self) -> Vec<Page> {
        self.prefs.order.iter().copied().filter(|p| !matches!(p, Page::Timer | Page::Todo | Page::Notes)).collect()
    }

    /// General tab rows: (switch action, label, note, on).
    pub(crate) fn general_rows(&self) -> Vec<(Action, &'static str, &'static str, bool)> {
        vec![
            (Action::Startup, "Launch at startup", "Start with Windows", self.startup),
            (Action::StartFirst, "Start before other apps", "Ahead of everything else that starts with Windows", self.first),
            (Action::AlwaysShow, "Always show", "Stay full size over full-screen and maximised apps", self.prefs.always_show),
            (Action::GameMode, "Game mode", "Pauses while a game or video is full screen", self.prefs.game_mode),
            (Action::ReplaceFlyouts, "Replace Windows pop-ups", if self.fancy() { "Volume and notifications show in the notch instead" } else { "The notch's slider instead of Windows' volume pop-up" }, self.prefs.replace_flyouts),
            (Action::MusicFull, "Full size with music", "Stay full size over maximised apps while music plays", self.prefs.music_full),
            (Action::Lyrics, "Synced lyrics", "Looks up the playing song on lrclib.net", self.prefs.lyrics),
            (Action::Redesign, "Redesigned desktop", "Our own bar, dock, Start and search", self.prefs.redesigned),
        ]
    }

    /// Rows with a switch each, from the top of the tab.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_switches(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, rows: Vec<(Action, &'static str, &'static str, bool)>, alpha: f32, ox: f32, w_box: f32) -> Vec<(D2D_RECT_F, Action)> {
        let s = self.dpi_scale;
        let mut hits = Vec::new();
        for (i, (action, label, note, on)) in rows.into_iter().enumerate() {
            let top = SETTINGS_CONTENT + i as f32 * SETTINGS_ROW;
            self.draw_setting_row(t, brush, top, label, note, self.hover_action.as_ref() == Some(&action), alpha, ox, w_box);
            self.draw_switch(t, brush, w_box - 48.0, top + (SETTINGS_ROW - 4.0) / 2.0, on, alpha, ox);
            hits.push((rect(ox, top * s, ox + w_box * s, (top + SETTINGS_ROW - 4.0) * s), action));
        }
        hits
    }

    /// Pill and tab labels: smaller on the slim side card, where the pills are narrow.
    fn pill_font(&self) -> &IDWriteTextFormat {
        if self.prefs.edge.sideways() { &self.gfx.fonts.small_center } else { &self.gfx.fonts.ring_value }
    }

    /// An iOS-style on/off switch (track `sw`×`sh` at x, centred on cy; design pixels).
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_switch(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, x: f32, cy: f32, on: bool, alpha: f32, ox: f32) {
        let s = self.dpi_scale;
        let (sw, sh) = (36.0, 22.0);
        let at = |v: f32| ox + v * s;
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(if on { CAMERA_GREEN } else { 0x48484A }, 1.0));
        let track = rect(at(x), (cy - sh / 2.0) * s, at(x + sw), (cy + sh / 2.0) * s);
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: track, radiusX: sh / 2.0 * s, radiusY: sh / 2.0 * s }, brush);
        let slide = if on { 1.0 } else { 0.0 };
        let slide = self.fx_val(look::kept(("switch", x as i32, cy as i32, self.in_settings, self.settings_tab)), slide, slide);
        let knob = x + sh / 2.0 + (sw - sh) * slide;
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        // The knob stretches as it crosses, and squeezes back to round.
        let squish = (4.0 * slide * (1.0 - slide)).clamp(0.0, 1.0);
        if squish < 0.01 {
            let r = (sh / 2.0 - 2.5) * s;
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(knob), Y: cy * s }, radiusX: r, radiusY: r }, brush);
            return;
        }
        let (rx, ry) = ((sh / 2.0 - 2.5 + 3.5 * squish) * s, (sh / 2.0 - 2.5 - 1.5 * squish) * s);
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(at(knob) - rx, cy * s - ry, at(knob) + rx, cy * s + ry), radiusX: ry, radiusY: ry }, brush);
    }

    /// Settings (replaces the pages while open): show/hide and reorder the pages, then About.
    pub(crate) unsafe fn draw_settings(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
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

        // Header: "Settings" … [Done]
        set(0xFFFFFF, 1.0);
        self.gfx.text(t, "Settings", &self.gfx.fonts.title, rect(at(0.0), y(10.0), at(300.0), y(34.0)), brush);
        let done = Action::CloseSettings;
        let dr = rect(at(w_box - 64.0), y(10.0), at(w_box), y(34.0));
        set(look::mix(0x2C2C2E, 0x3A3A3C, self.hot(&done)), 1.0);
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: dr, radiusX: y(12.0), radiusY: y(12.0) }, brush);
        set(0xFFFFFF, 1.0);
        self.gfx.text(t, "Done", &self.gfx.fonts.ring_value, dr, brush);
        hits.push((dr, done));
        // Tabs: a segmented control under the title.
        let seg = rect(at(0.0), y(42.0), at(w_box), y(66.0));
        set(0x1C1C1E, 1.0);
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: seg, radiusX: y(12.0), radiusY: y(12.0) }, brush);
        let tabs: Vec<(usize, &str)> = SETTINGS_TABS.into_iter().enumerate().collect();
        let seg_w = w_box / tabs.len() as f32;
        for (k, (i, name)) in tabs.into_iter().enumerate() {
            let r = rect(at(k as f32 * seg_w + 2.0), y(44.0), at((k + 1) as f32 * seg_w - 2.0), y(64.0));
            let action = Action::SettingsTab(i);
            if i == self.settings_tab || hovered(&action) {
                set(if i == self.settings_tab { 0x3A3A3C } else { 0x2C2C2E }, 1.0);
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(10.0), radiusY: y(10.0) }, brush);
            }
            set(0xFFFFFF, if i == self.settings_tab { 1.0 } else { 0.6 });
            self.gfx.text(t, name, self.pill_font(), r, brush);
            if i != self.settings_tab {
                hits.push((r, action));
            }
        }

        match self.settings_tab {
            TAB_GENERAL => {
                hits.extend(self.draw_switches(t, brush, self.general_rows(), alpha, ox, w_box));
                let side = self.prefs.edge.sideways();
                let step = SETTINGS_ROW * if side { 2.0 } else { 1.0 };
                let top = SETTINGS_CONTENT + self.general_rows().len() as f32 * SETTINGS_ROW;
                let paused = settings::PAUSED_HIDE.map(|(name, _)| name);
                hits.extend(self.draw_choices(t, brush, top, "Paused music", "Back to the clock after", &paused, self.prefs.paused_hide, Action::PausedHide, 56.0, alpha, ox, w_box));
                let at_edge = EDGES.iter().position(|(_, e, _)| *e == self.prefs.edge).unwrap_or(0);
                hits.extend(self.draw_choices(t, brush, top + step, "Position", "Screen edge", &EDGES.map(|(name, ..)| name), at_edge, Action::Edge, 66.0, alpha, ox, w_box));
                return hits;
            }
            TAB_MOTION => {
                // Animation speed: ‹ name › on the right, stepping through SPEEDS (on its own
                // line, full width, on the side card).
                let side = self.prefs.edge.sideways();
                let top = SETTINGS_CONTENT;
                self.draw_setting_row(t, brush, top, "Animation speed", "", false, alpha, ox, w_box);
                let step = |dir: i32| {
                    let next = self.prefs.speed as i32 + dir;
                    (0..settings::SPEEDS.len() as i32).contains(&next).then_some(Action::Speed(next as usize))
                };
                hits.extend(self.draw_stepper(t, brush, top, settings::SPEEDS[self.prefs.speed].0, [step(-1), step(1)], alpha, ox, w_box));

                // Hover delay: a box you type seconds into, "s" after it.
                let top = SETTINGS_CONTENT + SETTINGS_ROW + if side { SETTINGS_ROW } else { 0.0 };
                let action = Action::DelayBox;
                self.draw_setting_row(t, brush, top, "Hover delay", "0.15 – 1.5 seconds", false, alpha, ox, w_box);
                let box_left = if side { w_box - 76.0 } else { w_box - 96.0 }; // beside its label on the slim card
                let bx = rect(at(box_left), y(top + 5.0), at(w_box - 30.0), y(top + SETTINGS_ROW - 9.0));
                let editing = self.delay_edit.is_some();
                set(if editing || hovered(&action) { 0x2C2C2E } else { 0x000000 }, 1.0);
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: bx, radiusX: y(8.0), radiusY: y(8.0) }, brush);
                set(if editing { SHELF_BLUE } else { 0x48484A }, 1.0);
                t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: bx, radiusX: y(8.0), radiusY: y(8.0) }, brush, y(1.5), None);
                let shown = self.delay_edit.clone().unwrap_or_else(|| settings::delay_text(self.prefs.hover_ms));
                let text_x = box_left + 8.0;
                set(0xFFFFFF, 1.0);
                self.gfx.text(t, &shown, &self.gfx.fonts.bubble_text, rect(at(text_x), y(top), at(w_box - 34.0), y(top + SETTINGS_ROW - 4.0)), brush);
                if editing && self.caret_on {
                    let caret_x = text_x + self.gfx.measure(&shown, &self.gfx.fonts.bubble_text) / s + 1.0;
                    set(SHELF_BLUE, 1.0);
                    t.FillRectangle(&rect(at(caret_x), y(top + 10.0), at(caret_x + 1.5), y(top + SETTINGS_ROW - 14.0)), brush);
                }
                set(0x98989F, 1.0);
                self.gfx.text(t, "s", &self.gfx.fonts.bubble_text, rect(at(w_box - 22.0), y(top), at(w_box), y(top + SETTINGS_ROW - 4.0)), brush);
                hits.push((bx, action));

                // Open on: Hover / Click / Both, and Look: New / Classic.
                let top = SETTINGS_CONTENT + 2.0 * SETTINGS_ROW + if side { SETTINGS_ROW } else { 0.0 };
                hits.extend(self.draw_choices(t, brush, top, "Open on", "", &settings::OPEN_MODES, self.prefs.open_mode, Action::OpenMode, 62.0, alpha, ox, w_box));
                let top = top + SETTINGS_ROW * if side { 2.0 } else { 1.0 };
                hits.extend(self.draw_choices(t, brush, top, "Look", "New and animated, or the original", &settings::LOOKS, self.prefs.classic as usize, Action::Look, 72.0, alpha, ox, w_box));
                // Lyrics timing, for the player showing.
                let top = top + SETTINGS_ROW * if side { 2.0 } else { 1.0 };
                self.draw_setting_row(t, brush, top, "Lyrics timing", &format!("For {}, by ear", self.nudge_app()), false, alpha, ox, w_box);
                let nudge = settings::nudge_text(self.prefs.nudge_for(self.nudge_app()));
                hits.extend(self.draw_stepper(t, brush, top, &nudge, [Some(Action::LyricsNudge(-1)), Some(Action::LyricsNudge(1))], alpha, ox, w_box));
                let top = top + SETTINGS_ROW * if side { 2.0 } else { 1.0 };
                let (title, now, steps) = self.song_nudge();
                self.draw_setting_row(t, brush, top, "This song's lyrics", &title, false, alpha, ox, w_box);
                hits.extend(self.draw_stepper(t, brush, top, &now, steps, alpha, ox, w_box));
                return hits;
            }
            TAB_PAGES => {}
            _ => {
                let top = SETTINGS_CONTENT;
                set(0xFFFFFF, 1.0);
                self.gfx.text(t, "OpenNotch for Windows", &self.gfx.fonts.pill, rect(at(0.0), y(top), at(w_box), y(top + 22.0)), brush);
                set(0x98989F, 1.0);
                // One line, or two on the slim side card.
                if self.prefs.edge.sideways() {
                    self.gfx.text(t, &format!("Version {ABOUT_VERSION}"), &self.gfx.fonts.time, rect(at(0.0), y(top + 24.0), at(w_box), y(top + 40.0)), brush);
                    self.gfx.text(t, &format!("Made by {ABOUT_AUTHOR}"), &self.gfx.fonts.time, rect(at(0.0), y(top + 40.0), at(w_box), y(top + 56.0)), brush);
                } else {
                    let line = format!("Version {ABOUT_VERSION} · Made by {ABOUT_AUTHOR}");
                    self.gfx.text(t, &line, &self.gfx.fonts.time, rect(at(0.0), y(top + 24.0), at(w_box), y(top + 40.0)), brush);
                }
                let side = self.prefs.edge.sideways();
                let (bx, quit_y, look_y) = if side { (0.0, top + 70.0, top + 126.0) } else { (w_box - 144.0, top + 8.0, top + 46.0) };
                let (note, does) = update::words(&update::state());
                let note_y = if side { top + 106.0 } else { look_y + 6.0 };
                set(0x98989F, 1.0);
                self.gfx.text(t, &note, &self.gfx.fonts.time, rect(at(0.0), y(note_y), at(if side { w_box } else { bx - 8.0 }), y(note_y + 16.0)), brush);
                let buttons = [(Some("Quit OpenNotch"), Action::Quit, quit_y, DAY_RED), (does, Action::Update, look_y, 0x48484A)];
                for (label, action, by, lit) in buttons {
                    let Some(label) = label else { continue };
                    let r = rect(at(bx), y(by), at(bx + 144.0), y(by + 28.0));
                    set(look::mix(0x2C2C2E, lit, self.hot(&action)), 1.0);
                    t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(14.0), radiusY: y(14.0) }, brush);
                    set(0xFFFFFF, 1.0);
                    self.gfx.text(t, label, &self.gfx.fonts.ring_value, r, brush);
                    hits.push((r, action));
                }
                let (top, action) = (top + self.about_h() - 8.0, Action::Part(Part::Updates));
                self.draw_setting_row(t, brush, top, "Look for updates", if side { "Each time it starts" } else { "Asks GitHub each time OpenNotch starts" }, hovered(&action), alpha, ox, w_box);
                self.draw_switch(t, brush, w_box - 48.0, top + (SETTINGS_ROW - 4.0) / 2.0, self.prefs.has(Part::Updates), alpha, ox);
                hits.push((rect(ox, top * s, ox + w_box * s, (top + SETTINGS_ROW - 4.0) * s), action));
                return hits;
            }
        }
        set(0x6E6E73, 1.0);
        self.gfx.text(t, "DRAG A ROW TO REORDER", &self.gfx.fonts.kind, rect(at(0.0), y(SETTINGS_CONTENT), at(400.0), y(SETTINGS_TOP - 2.0)), brush);

        // Rows: Home (always on, always first), then your order. Each row is drawn at its
        // animated position; the grabbed row last, lifted above the others.
        let rows: Vec<Page> = std::iter::once(Page::Home).chain(self.card_pages()).collect();
        let switch_x = w_box - 48.0;
        let grabbed_page = self.reorder.and_then(|i| self.card_pages().get(i).copied());
        let mut draw_order: Vec<usize> = (0..rows.len()).collect();
        draw_order.sort_by_key(|&i| Some(rows[i]) == grabbed_page);
        for i in draw_order {
            let page = &rows[i];
            let slot = SETTINGS_TOP + i as f32 * SETTINGS_ROW;
            let top = self.row_y.iter().find(|(p, _)| p == page).map_or(slot, |(_, sp)| sp.value);
            let mid = top + (SETTINGS_ROW - 4.0) / 2.0;
            let r = rect(at(0.0), y(top), at(w_box), y(top + SETTINGS_ROW - 4.0));
            let order_index = i.checked_sub(1);
            let grabbed = order_index.is_some() && self.reorder == order_index;
            let grip = order_index.map(Action::TabGrip);
            let hot = grip.as_ref().is_some_and(&hovered);
            let r = if grabbed {
                // Lifted: a soft shadow under it, and a touch bigger.
                for k in 1..=4 {
                    let spread = k as f32 * 2.0;
                    set(0x000000, 0.12);
                    let shade = rect(at(-spread / 2.0), y(top + 3.0 - spread / 2.0), at(w_box + spread / 2.0), y(top + SETTINGS_ROW - 1.0 + spread / 2.0));
                    t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: shade, radiusX: y(10.0 + spread / 2.0), radiusY: y(10.0 + spread / 2.0) }, brush);
                }
                rect(at(-3.0), y(top - 1.5), at(w_box + 3.0), y(top + SETTINGS_ROW - 2.5))
            } else {
                r
            };
            set(if grabbed { 0x3A3A3C } else if hot { 0x2C2C2E } else { 0x1C1C1E }, 1.0);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(10.0), radiusY: y(10.0) }, brush);
            let on = !self.prefs.hidden.contains(page);
            if let Some(grip) = grip {
                set(if hot || grabbed { 0xFFFFFF } else { 0x6E6E73 }, 1.0);
                self.gfx.icon(t, Icon::Grip, at(16.0), y(mid), y(16.0), brush);
                hits.push((rect(at(0.0), y(top), at(switch_x - 8.0), y(top + SETTINGS_ROW - 4.0)), grip));
            }
            set(0xFFFFFF, if on { 1.0 } else { 0.45 });
            let name = settings::name(*page);
            self.gfx.text(t, name, &self.gfx.fonts.pill, rect(at(34.0), y(top), at(260.0), y(top + SETTINGS_ROW - 4.0)), brush);
            let note = match page {
                _ if self.prefs.edge.sideways() => "", // no room on the narrow side card
                Page::Home => "Always first",
                Page::Music => "Shows while something is playing",
                Page::Shelf => "Shows when it holds files",
                Page::Claude => "Shows when Claude Code is signed in",
                Page::Clipboard => "Shows once you copy something",
                _ => "",
            };
            let name_w = self.gfx.measure(name, &self.gfx.fonts.pill) / s;
            set(0x6E6E73, 1.0);
            self.gfx.text(t, note, &self.gfx.fonts.time, rect(at(34.0 + name_w + 10.0), y(top), at(switch_x - 10.0), y(top + SETTINGS_ROW - 4.0)), brush);
            self.draw_switch(t, brush, switch_x, mid, on, alpha * if *page == Page::Home { 0.4 } else { 1.0 }, ox);
            if *page != Page::Home {
                hits.insert(0, (rect(at(switch_x - 6.0), y(top), at(w_box), y(top + SETTINGS_ROW - 4.0)), Action::TabToggle(*page)));
            }
        }

        hits
    }

    /// ‹ value › on a row's right (on its own line, full width, on the side card). An arrow
    /// with nothing to do is dim.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_stepper(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, top: f32, value: &str, steps: [Option<Action>; 2], alpha: f32, ox: f32, w_box: f32) -> Vec<(D2D_RECT_F, Action)> {
        let s = self.dpi_scale;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let side = self.prefs.edge.sideways();
        let top = if side { top + SETTINGS_ROW } else { top };
        let (x0, x1) = if side { (0.0, w_box) } else { (w_box - 236.0, w_box - 6.0) };
        let row = |x0: f32, x1: f32| rect(ox + x0 * s, (top + 4.0) * s, ox + x1 * s, (top + SETTINGS_ROW - 8.0) * s);
        let fill = |r: D2D_RECT_F, radius: f32| t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius * s, radiusY: radius * s }, brush);
        let radius = 10.0;
        set(0x2C2C2E, 1.0);
        fill(row(x0, x1), radius);
        set(0xFFFFFF, 1.0);
        self.gfx.text(t, value, self.pill_font(), row(x0 + 30.0, x1 - 30.0), brush);
        let mut hits = Vec::new();
        for ((x, glyph), action) in [(x0, "‹"), (x1 - 30.0, "›")].into_iter().zip(steps) {
            let r = row(x, x + 30.0);
            let hot = action.as_ref().map_or(0.0, |a| self.hot(a));
            if hot > 0.0 {
                set(0x48484A, hot);
                fill(r, radius);
            }
            set(0xFFFFFF, if action.is_some() { 1.0 } else { 0.25 });
            self.gfx.text(t, glyph, &self.gfx.fonts.title, r, brush);
            hits.extend(action.map(|a| (r, a)));
        }
        hits
    }

    /// A Settings row with a choice of pills on its right (on their own line, full width, on
    /// the side card).
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_choices(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, top: f32, label: &str, note: &str, options: &[&str], chosen: usize, action: fn(usize) -> Action, pill_w: f32, alpha: f32, ox: f32, w_box: f32) -> Vec<(D2D_RECT_F, Action)> {
        let s = self.dpi_scale;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let side = self.prefs.edge.sideways();
        self.draw_setting_row(t, brush, top, label, note, false, alpha, ox, w_box);
        let top = if side { top + SETTINGS_ROW } else { top };
        let (pill_w, right) = if side { (w_box / options.len() as f32, 0.0) } else { (pill_w, 6.0) };
        let x0 = w_box - right - pill_w * options.len() as f32;
        let (gap, radius) = (5.0, 9.0);
        let pill = |k: f32| rect(ox + (x0 + k * pill_w + 2.0) * s, (top + gap) * s, ox + (x0 + (k + 1.0) * pill_w - 2.0) * s, (top + SETTINGS_ROW - 4.0 - gap) * s);
        let fill = |k: f32| t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: pill(k), radiusX: radius * s, radiusY: radius * s }, brush);
        set(0x48484A, 1.0);
        fill(chosen as f32);
        let mut hits = Vec::new();
        for (k, option) in options.iter().enumerate() {
            let action = action(k);
            let hot = if k == chosen { 0.0 } else { self.hot(&action) };
            if hot > 0.0 {
                set(0x2C2C2E, hot);
                fill(k as f32);
            }
            set(0xFFFFFF, if k == chosen { 1.0 } else { 0.55 });
            self.gfx.text(t, option, self.pill_font(), pill(k as f32), brush);
            if k != chosen {
                hits.push((pill(k as f32), action));
            }
        }
        hits
    }

    /// A Settings row's background, label and grey note (the control on the right is drawn
    /// by the caller).
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_setting_row(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, top: f32, label: &str, note: &str, hot: bool, alpha: f32, ox: f32, w_box: f32) {
        let s = self.dpi_scale;
        let at = |x: f32| ox + x * s;
        let set = |hex: u32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(alpha);
        };
        set(if hot { 0x2C2C2E } else { 0x1C1C1E });
        let r = rect(at(0.0), top * s, at(w_box), (top + SETTINGS_ROW - 4.0) * s);
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 10.0 * s, radiusY: 10.0 * s }, brush);
        set(0xFFFFFF);
        let text_r = |x0: f32, x1: f32| rect(at(x0), top * s, at(x1), (top + SETTINGS_ROW - 4.0) * s);
        self.gfx.text(t, label, &self.gfx.fonts.pill, text_r(14.0, 300.0), brush);
        if self.prefs.edge.sideways() {
            return; // no room for the grey note on the narrow side card
        }
        let label_w = self.gfx.measure(label, &self.gfx.fonts.pill) / s;
        set(0x6E6E73);
        self.gfx.text(t, note, &self.gfx.fonts.time, text_r(14.0 + label_w + 10.0, w_box - 60.0), brush);
    }
}
