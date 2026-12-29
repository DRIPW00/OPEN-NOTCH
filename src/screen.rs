//! Full screen and maximised apps (hide / thin bar), the wheel on sliders and the shelf, the volume keys, the slider pop-up (HUD) and brightness changes.

use super::*;

/// Shown over a full-screen app, the notch takes this long to shrink back before it goes.
pub(crate) const PEEK_END_MS: u32 = 260;

impl App {
    /// Is a full-screen or maximised app in front, on the notch's monitor? If that changed,
    /// shrink to the thin bar (or grow back).
    /// A full-screen app came to the front (or left): hide the notch and its shadow, and
    /// free their screen-sized pixel buffers while hidden; bring them back after.
    pub(crate) unsafe fn set_fullscreen(&mut self, full: bool) {
        self.fullscreen = full;
        (self.peeking, self.over_full) = (false, None);
        self.update_key_catcher(); // in a game: the volume keys go to Windows (its pop-up shows)
        if full {
            self.update_rest();
            self.pinned = false;
            self.close_card();
            self.hide_hud();
            self.set_bar_mode(false);
            glass::show_window(self.shadow_hwnd, SW_HIDE);
            glass::show_window(self.hwnd, SW_HIDE);
            self.show_bar(false);
            self.free_surfaces();
        } else {
            let _ = self.resize_surface(); // fails only if Windows is out of memory
            self.position_window(); // the edge may have changed meanwhile (tray menu)
            self.update_rest(); // not before there's something to draw on
            self.come_in();
            let _ = self.render(); // first, or the picture from before shows
            glass::show_window(self.shadow_hwnd, SW_SHOWNOACTIVATE);
            glass::show_window(self.hwnd, SW_SHOWNOACTIVATE);
            stay_on_top(self.hwnd);
            self.redraw_desk(); // another song's colours, perhaps
            self.show_bar(true);
            self.redraw();
            self.low_devices();
        }
        self.watch_edges();
        self.update_banner();
    }

    /// A full-screen app is in front, even if we're showing something over it for a moment.
    pub(crate) fn covered_whole(&self) -> bool {
        self.fullscreen || self.peeking
    }

    /// Nothing comes out by itself over what's full screen: it's a game, or game mode is on.
    pub(crate) fn quiet(&self) -> bool {
        self.game || self.prefs.game_mode
    }

    /// Game mode begins or ends: everything that looks at something again and again stops while
    /// something is full screen and nothing of ours shows, and catches up after. What goes on: the
    /// look at what's in front, the timer, reminders, screen time, the tray and the taskbar.
    pub(crate) unsafe fn update_rest(&mut self) {
        let rests = self.fullscreen && self.prefs.game_mode;
        if self.rests == rests {
            return;
        }
        self.rests = rests;
        games::rest(rests);
        glass::pause(rests);
        self.update_ticker();
        self.update_ear();
        self.claude.rest(rests);
        self.ai.rest(rests);
        if let Some(online) = &self.online {
            online.rest(rests);
        }
        if let Some(desk) = &self.desk {
            if !rests {
                desk.dock.look();
            }
        }
        self.update_notes();
        self.timer_tick();
        if !rests {
            behind::stir();
            self.update_lyrics();
            if self.prefs.material == glass::LIQUID {
                self.redraw_desk(); // Liquid again
                self.redraw();
                self.prefs_changed();
            }
        } else {
            self.rest_later();
        }
    }

    /// Show the notch over a full-screen app for a moment (not over a game), or hide it again.
    pub(crate) unsafe fn peek(&mut self, on: bool) {
        if on && !self.game {
            self.come_over();
        } else if !on && self.peeking {
            (self.fullscreen, self.peeking) = (true, false);
            self.close_card();
            glass::show_window(self.hwnd, SW_HIDE);
            self.free_surfaces();
            self.update_rest();
        }
    }

    /// The same, also over a game: you asked for it.
    pub(crate) unsafe fn come_over(&mut self) {
        if !self.fullscreen {
            return;
        }
        (self.fullscreen, self.peeking) = (false, true);
        let _ = self.resize_surface();
        self.position_window();
        self.update_rest(); // not before there's something to draw on
        self.come_in();
        let _ = self.render();
        glass::show_window(self.hwnd, SW_SHOWNOACTIVATE);
        stay_on_top(self.hwnd);
    }

    /// Start opens over a full-screen app: the notch, the bar and the dock come with it, as
    /// Windows' taskbar does. Over a game Start comes alone.
    pub(crate) unsafe fn show_over(&mut self) {
        self.over_full = Some(true); // before the notch is placed: on the dock it's elsewhere
        let was = self.peeking;
        self.peek(true);
        if !self.peeking {
            self.over_full = None;
            return;
        }
        if was {
            let _ = self.resize_surface();
            self.position_window();
        }
        // The whole notch, not its thin line.
        self.covered = false;
        self.set_bar_mode(false);
        self.set_expanded(false);
        let Some(desk) = &mut self.desk else { return };
        // The app itself shows between them.
        (desk.tone, desk.dock.tone) = (sheet::Tone::new(), sheet::Tone::new());
        desk.hiding.slide(true);
        desk.dock.hiding.slide(true);
        self.refresh_bar();
        self.redraw_desk();
        if let Some(desk) = &self.desk {
            for (part, there) in [(&desk.sheet, Part::Bar), (&desk.dock.sheet, Part::Dock)] {
                if self.prefs.has(there) {
                    glass::show_window(part.hwnd, SW_SHOWNOACTIVATE);
                }
            }
        }
        stay_on_top(self.hwnd);
        self.start_animation();
    }

    /// Start or a menu has closed: they go again, unless there's another one open.
    pub(crate) unsafe fn leave_over(&mut self) {
        if self.over_full != Some(true) || self.start.is_some() || self.menu.is_some() {
            return;
        }
        self.over_full = Some(false);
        if let Some(desk) = &mut self.desk {
            desk.hiding.slide(false);
            desk.dock.hiding.slide(false);
        }
        self.start_animation();
    }

    /// They're out of sight: hide them, and the notch.
    pub(crate) unsafe fn end_over(&mut self) {
        self.over_full = None;
        self.peek(false);
        if let Some(desk) = &mut self.desk {
            for part in [&desk.sheet, &desk.dock.sheet] {
                glass::show_window(part.hwnd, SW_HIDE);
            }
            // Ready for when they're back for good.
            (desk.hiding, desk.dock.hiding) = (sheet::Hiding::new(), sheet::Hiding::new());
            desk.look_again();
        }
    }

    /// Swap both big pixel buffers for 1×1 ones (a DC must always hold a bitmap).
    pub(crate) unsafe fn free_surfaces(&mut self) {
        for (dc, bitmap) in [(self.mem_dc, &mut self.bitmap), (self.shadow_dc, &mut self.shadow_bitmap)] {
            let tiny = CreateCompatibleBitmap(dc, 1, 1);
            SelectObject(dc, tiny.into());
            if !bitmap.is_invalid() {
                let _ = DeleteObject((*bitmap).into());
            }
            *bitmap = tiny;
        }
        self.shadow_bits = std::ptr::null_mut();
        (self.bits, self.painted) = (std::ptr::null_mut(), None);
        canvas::forget(self.hwnd);
        self.shadow_key = (-1, -1);
    }

    pub(crate) unsafe fn check_covered(&mut self) {
        if self.grab.is_some() {
            return; // that's ours, over all of the screen
        }
        // Windows' Start: ours is taking its place, or it's open over a game. As it closes, the
        // window from before has the keyboard for a moment: ours hasn't been left for that.
        if self.theirs.is_some() || self.desk.is_some() && winstart::which(GetForegroundWindow()).is_some() {
            return;
        }
        self.assist_left();
        if let Some(menu) = &self.menu {
            // Our own menu is in front, so nothing has changed behind it; anything else closes it.
            if !missing::busy() && menu.left_for(GetForegroundWindow()) {
                self.close_menu(false);
            }
            return;
        }
        if let Some(start) = &self.start {
            if start.left_for(GetForegroundWindow()) {
                self.close_start(false);
            }
            return;
        }
        if self.peeking && GetForegroundWindow() == self.hwnd {
            return; // you're typing in the notch, over a film that's still there
        }
        if window::overlay().is_some() || self.wall.is_some() || self.overview.is_some() || self.assist.is_some() || switcher::is(GetForegroundWindow()) {
            return; // what's under it is as it was
        }
        let cover = app_covers_screen(self.hwnd);
        let full = cover == Cover::FullScreen && !self.prefs.always_show;
        let front = GetForegroundWindow().0 as isize;
        if full && self.full_app != front {
            self.full_app = front;
            let mut pid = 0;
            GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
            self.game = games::is_game(privacy::process_path(pid).as_deref());
            self.update_key_catcher();
        } else if !full {
            (self.full_app, self.game) = (0, false);
        }
        if full != self.covered_whole() {
            self.set_fullscreen(full);
        }
        let focus = self.ai_in_front(GetForegroundWindow());
        if focus != self.ai_focus {
            self.ai_focus = focus;
            self.update_stats_wanted();
            self.claude_resize();
        }
        // In our own bar the notch has its own strip: maximised apps start below it.
        let beside = cover == Cover::Maximized && (self.in_bar() || self.on_dock()) || self.over_full.is_some();
        let covered = cover != Cover::None && !beside;
        let saver = self.battery.as_ref().is_some_and(|b| b.saver);
        self.wallpaper.update_live_pause(&self.prefs.wall, cover != Cover::None, saver);
        self.refresh_bar();
        if covered != self.covered {
            self.covered = covered;
            if !self.hovered {
                self.set_bar_mode(covered);
                self.set_expanded(false);
            }
        }
    }

    /// Wheel over the shelf tiles scrolls them (when there are more than fit).
    pub(crate) unsafe fn wheel_shelf(&mut self, x: f32, y: f32, delta: i32) -> bool {
        if !matches!(self.action_at(x, y), Some(Action::ShelfItem(_) | Action::ShelfRemove(_))) || self.shelf.len() <= SHELF_TILES {
            return false;
        }
        let max = self.shelf.len() - SHELF_TILES;
        self.shelf_scroll = if delta > 0 { self.shelf_scroll.saturating_sub(1) } else { (self.shelf_scroll + 1).min(max) };
        self.redraw();
        true
    }

    /// Mouse wheel over a slider nudges it (2% per notch). Returns true if it did.
    pub(crate) unsafe fn wheel_slider(&mut self, x: f32, y: f32, delta: i32) -> bool {
        let step = delta as f32 / 120.0 * 0.02;
        match self.action_at(x, y) {
            Some(Action::Volume { .. }) => {
                let v = (self.sound.volume + step).clamp(0.0, 1.0);
                self.audio.set_volume(v);
                self.sound.volume = v;
            }
            Some(Action::Brightness { .. }) if self.bright.is_some() => {
                let level = (self.bright.unwrap_or(0) as f32 / 100.0 + step).clamp(0.0, 1.0);
                let level = (level * 100.0).round() as u8;
                self.brightness.set(level);
                self.bright = Some(level);
            }
            _ => return false,
        }
        self.redraw();
        true
    }

    /// Catch the volume keys while Replace Windows pop-ups is on and the notch is showing.
    pub(crate) fn update_key_catcher(&mut self) {
        let game = self.covered_whole() && self.game;
        keys::attach(!game); // no keyboard hook at all in a game
        let (desk, start) = (self.desk.is_some(), self.prefs.has(Part::Start));
        keys::take_start(desk && start, desk && self.prefs.has(Part::Bar) && self.prefs.bar.contains(&settings::BarItem::Bell), self.shortcuts_on());
        keys::take_overview(desk && self.prefs.has(Part::Overview) && !behind::blind());
        let news = keys::take_tab(desk && self.prefs.has(Part::Wall) && !behind::blind());
        keys::set_active(self.prefs.replace_flyouts && !game);
        if let Some(desk) = &self.desk {
            if news {
                desk.theirs.look_again();
            }
            // Without the hook it's how our Start opens in a game.
            desk.theirs.stand_in(start && (!game || self.prefs.game_mode));
        }
        // SAFETY: for our own window, on its thread; and plain calls on a window of Explorer's.
        unsafe {
            keys::hot_key(self.hwnd, game && self.prefs.game_mode && self.shortcuts_on() & 1 != 0);
            self.update_osd(self.prefs.replace_flyouts && !game); // for earphones and speakers
        }
    }

    /// A volume key, caught before Windows saw it: change the volume ourselves (Windows' 2%
    /// step) and show the notch's slider instead of Windows' pop-up.
    pub(crate) unsafe fn volume_key(&mut self, key: keys::VolumeKey) {
        match key {
            keys::VolumeKey::Mute => {
                self.audio.toggle_mute();
                self.sound.muted = !self.sound.muted;
            }
            keys::VolumeKey::Up | keys::VolumeKey::Down => {
                let v = keys::step(self.sound.volume, key == keys::VolumeKey::Up);
                self.audio.set_volume(v); // also unmutes, as Windows does
                self.sound.volume = v;
                if v > 0.0 {
                    self.sound.muted = false;
                }
            }
        }
        self.show_hud(Hud::Volume);
        self.redraw();
    }

    /// Volume or brightness changed from outside the notch (keys, taskbar…): show the
    /// slider in the closed notch for a moment.
    pub(crate) unsafe fn show_hud(&mut self, kind: Hud) {
        if self.hovered {
            return; // the open card already shows it
        }
        // A notification stays, but for the sliders.
        let slider = matches!(kind, Hud::Volume | Hud::Brightness);
        if self.popping() && !slider && kind != Hud::Toast {
            return;
        }
        if slider {
            self.peek(true);
        }
        self.hud = Some(kind);
        self.hud_kind = kind;
        self.hud_mix.set_target(1.0, self.coming());
        let ms = if matches!(kind, Hud::Track | Hud::Claude) { TRACK_HUD_MS } else { HUD_MS };
        if kind == Hud::Toast {
            let _ = KillTimer(Some(self.hwnd), HUD_TIMER); // toast.rs says when it goes
        } else {
            SetTimer(Some(self.hwnd), HUD_TIMER, ms, None);
        }
        self.set_expanded(false);
    }

    pub(crate) unsafe fn hide_hud(&mut self) {
        let _ = KillTimer(Some(self.hwnd), HUD_TIMER);
        if self.hud.take().is_some() {
            self.hud_mix.set_target(0.0, self.going());
            self.set_expanded(self.hovered);
            if self.popping() && !self.hovered && !self.fullscreen {
                return self.show_hud(Hud::Toast); // the slider was only in front of it
            }
            if self.peeking && self.up_next().is_none() {
                SetTimer(Some(self.hwnd), HUD_TIMER, PEEK_END_MS, None); // once it has shrunk back
            }
        } else if self.over_full.is_some() {
            // It stays with the bar and the dock.
        } else if self.peeking && self.hovered {
            SetTimer(Some(self.hwnd), HUD_TIMER, HUD_MS, None);
        } else {
            self.peek(false);
        }
    }

    /// A short pop-up on the closed notch: icon, text, and a short word for a side edge.
    pub(crate) unsafe fn show_note(&mut self, icon: Icon, colour: u32, text: String, short: &str) {
        if self.fullscreen {
            return; // the notch is hidden
        }
        let wide = (self.gfx.measure(&text, &self.gfx.fonts.pill) / self.dpi_scale + 62.0).clamp(140.0, 340.0).ceil();
        self.note = Note { icon, colour, text, short: short.to_string(), wide };
        if self.hovered {
            // The open card has no room for it: show it when the notch closes.
            self.note_held = Some(Instant::now());
            return;
        }
        self.show_hud(Hud::Note);
        self.redraw();
    }

    /// ...in answer to what you just did: also over a film.
    pub(crate) unsafe fn show_reply(&mut self, icon: Icon, colour: u32, text: String, short: &str) {
        self.peek(true);
        self.show_note(icon, colour, text, short);
    }

    /// The notch just closed: show a pop-up that came while it was open, if it's still recent.
    pub(crate) unsafe fn show_held_note(&mut self) {
        if self.note_held.take().is_some_and(|at| at.elapsed() < HELD_NOTE_FOR) && !self.fullscreen {
            self.show_hud(Hud::Note);
        }
    }

    /// Caps Lock was released: show whether it's now on or off.
    pub(crate) unsafe fn caps_changed(&mut self) {
        if !self.prefs.has(Part::Caps) {
            return;
        }
        let on = GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0;
        let (colour, word) = if on { (CAMERA_GREEN, "On") } else { (0x8E8E93, "Off") };
        self.show_note(Icon::CapsLock, colour, format!("Caps Lock {word}"), word);
    }

    /// Battery or charger changed: pop up when the charger is plugged in or pulled out.
    pub(crate) unsafe fn battery_changed(&mut self) {
        let before = self.battery;
        self.battery = sysinfo::battery();
        let saver = self.battery.as_ref().is_some_and(|b| b.saver);
        if glass::spare(saver) {
            self.follow_looks();
        }
        self.wallpaper.update_live_pause(&self.prefs.wall, self.covered || self.fullscreen, saver);
        match (&self.battery, before) {
            _ if !self.prefs.has(Part::Battery) => self.redraw(),
            (Some(b), Some(was)) if low_battery(was, *b) => {
                self.show_note(Icon::Bolt, DAY_RED, format!("Battery low · {}%", b.percent), &format!("{}%", b.percent));
            }
            (Some(b), Some(was)) if b.charging != was.charging => {
                let (colour, state) = if b.charging { (CAMERA_GREEN, "Charging") } else { (0x8E8E93, "On battery") };
                let percent = format!("{}%", b.percent);
                self.show_note(Icon::Bolt, colour, format!("{state} · {percent}"), &percent);
            }
            _ => self.redraw(),
        }
    }

    /// Sound moved to another device (headphones connected, a cable pulled).
    pub(crate) unsafe fn output_changed(&mut self) {
        let name = self.sound.output_name();
        if !self.prefs.has(Part::Device) {
            return;
        }
        self.show_note(device_icon(&name), 0xFFFFFF, name, "Sound");
    }

    /// A download finished in the Downloads folder.
    pub(crate) unsafe fn download_done(&mut self, name: &str) {
        if !self.prefs.has(Part::Download) {
            return;
        }
        self.show_note(Icon::ArrowDown, WIFI_BLUE, format!("Downloaded · {name}"), "Done");
    }

    /// A brightness level arrived from Windows (key press, Action Center, our own slider).
    pub(crate) unsafe fn on_brightness(&mut self, level: u8) {
        let changed = self.bright.is_some_and(|old| old != level);
        self.bright = Some(level);
        if changed && self.dragging.is_none() && self.prefs.has(Part::Brightness) {
            self.osd_told(false);
            self.show_hud(Hud::Brightness);
        }
        self.redraw();
    }
}

impl App {
    /// A headphone, mouse or controller is running low: say so once at 20% and once at 10%.
    pub(crate) unsafe fn low_devices(&mut self) {
        if self.fullscreen || !self.fancy() || !self.prefs.has(Part::Device) {
            return; // it waits; Classic has no such pop-up
        }
        let low: Vec<(u64, String, u8)> = self.bt_state.devices.iter().filter(|d| d.connected).filter_map(|d| Some((d.address, d.name.clone(), d.battery?))).collect();
        for (address, name, level) in low {
            let mark = [10, 20].into_iter().find(|m| level <= *m);
            match (mark, self.told_low.get(&address)) {
                (None, _) => drop(self.told_low.remove(&address)),
                (Some(mark), Some(told)) if *told <= mark => {}
                (Some(mark), _) => {
                    self.told_low.insert(address, mark);
                    self.show_note(Icon::Bolt, DAY_RED, format!("{name} · {level}%"), &format!("{level}%"));
                }
            }
        }
    }
}

/// The battery just dropped to 20% or 10% (or less) while running on it.
fn low_battery(was: sysinfo::Battery, now: sysinfo::Battery) -> bool {
    !now.charging && [20, 10].iter().any(|&mark| was.percent > mark && now.percent <= mark)
}

#[cfg(test)]
#[path = "tests/screen.rs"]
mod tests;
