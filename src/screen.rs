//! Full screen and maximised apps (hide / thin bar), the wheel on sliders and the shelf, the volume keys, the slider pop-up (HUD) and brightness changes.

use super::*;

impl App {
    /// Is a full-screen or maximised app in front, on the notch's monitor? If that changed,
    /// shrink to the thin bar (or grow back).
    /// A full-screen app came to the front (or left): hide the notch and its shadow, and
    /// free their screen-sized pixel buffers while hidden; bring them back after.
    pub(crate) unsafe fn set_fullscreen(&mut self, full: bool) {
        self.fullscreen = full;
        self.update_key_catcher(); // hidden: the volume keys go to Windows (its pop-up shows)
        if full {
            self.pinned = false;
            self.close_card();
            self.hide_hud();
            self.set_bar_mode(false);
            let _ = ShowWindow(self.shadow_hwnd, SW_HIDE);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
            self.free_surfaces();
        } else {
            let _ = self.resize_surface(); // fails only if Windows is out of memory
            self.position_window(); // the edge may have changed meanwhile (tray menu)
            let _ = ShowWindow(self.shadow_hwnd, SW_SHOWNOACTIVATE);
            let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            stay_on_top(self.hwnd);
            self.redraw();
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
        self.shadow_key = (-1, -1);
    }

    pub(crate) unsafe fn check_covered(&mut self) {
        let cover = app_covers_screen(self.hwnd);
        let full = cover == Cover::FullScreen && !self.prefs.always_show;
        if full != self.fullscreen {
            self.set_fullscreen(full);
        }
        let focus = self.claude_present && claude::is_claude_window(GetForegroundWindow());
        if focus != self.claude_focus {
            self.claude_focus = focus;
            self.update_stats_wanted();
            self.claude_resize();
        }
        let covered = cover != Cover::None;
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
    pub(crate) fn update_key_catcher(&self) {
        keys::attach(!self.fullscreen); // no keyboard hook at all while a game or video is full screen
        keys::set_active(self.prefs.replace_flyouts && !self.fullscreen);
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
        self.hud = Some(kind);
        self.hud_kind = kind;
        self.hud_mix.set_target(1.0, EXPAND);
        let ms = if matches!(kind, Hud::Track | Hud::Claude) { TRACK_HUD_MS } else { HUD_MS };
        SetTimer(Some(self.hwnd), HUD_TIMER, ms, None);
        self.set_expanded(false);
    }

    pub(crate) unsafe fn hide_hud(&mut self) {
        let _ = KillTimer(Some(self.hwnd), HUD_TIMER);
        if self.hud.take().is_some() {
            self.hud_mix.set_target(0.0, COLLAPSE);
            self.set_expanded(self.hovered);
        }
    }

    /// A short pop-up on the closed notch: icon, text, and a short word for a side edge.
    pub(crate) unsafe fn show_note(&mut self, icon: Icon, colour: u32, text: String, short: &str) {
        if self.fullscreen {
            return; // the notch is hidden
        }
        self.note = Note { icon, colour, text, short: short.to_string() };
        if self.hovered {
            // The open card has no room for it: show it when the notch closes.
            self.note_held = Some(Instant::now());
            return;
        }
        self.show_hud(Hud::Note);
        self.redraw();
    }

    /// The notch just closed: show a pop-up that came while it was open, if it's still recent.
    pub(crate) unsafe fn show_held_note(&mut self) {
        if self.note_held.take().is_some_and(|at| at.elapsed() < HELD_NOTE_FOR) && !self.fullscreen {
            self.show_hud(Hud::Note);
        }
    }

    /// Caps Lock was released: show whether it's now on or off.
    pub(crate) unsafe fn caps_changed(&mut self) {
        let on = GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0;
        let (colour, word) = if on { (CAMERA_GREEN, "On") } else { (0x8E8E93, "Off") };
        self.show_note(Icon::CapsLock, colour, format!("Caps Lock {word}"), word);
    }

    /// Battery or charger changed: pop up when the charger is plugged in or pulled out.
    pub(crate) unsafe fn battery_changed(&mut self) {
        let was = self.battery.as_ref().map(|b| b.charging);
        self.battery = sysinfo::battery();
        match (&self.battery, was) {
            (Some(b), Some(was)) if b.charging != was => {
                let (colour, state) = if b.charging { (CAMERA_GREEN, "Charging") } else { (0x8E8E93, "On battery") };
                let percent = format!("{}%", b.percent);
                self.show_note(Icon::Bolt, colour, format!("{state} · {percent}"), &percent);
            }
            _ => self.redraw(),
        }
    }

    /// A download finished in the Downloads folder.
    pub(crate) unsafe fn download_done(&mut self, name: &str) {
        self.show_note(Icon::ArrowDown, WIFI_BLUE, format!("Downloaded · {name}"), "Done");
    }

    /// A brightness level arrived from Windows (key press, Action Center, our own slider).
    pub(crate) unsafe fn on_brightness(&mut self, level: u8) {
        let changed = self.bright.is_some_and(|old| old != level);
        self.bright = Some(level);
        if changed && self.dragging.is_none() {
            self.show_hud(Hud::Brightness);
        }
        self.redraw();
    }
}
