//! Mouse input: hover, clicks and actions, presses and drags (sliders, Settings rows), opening and closing the card, bar mode and the pointer checks, changing edge.

use super::*;

impl App {
    pub(crate) fn action_at(&self, x: f32, y: f32) -> Option<Action> {
        self.hits.iter().find(|(r, _)| contains(r, x, y)).map(|(_, a)| a.clone())
    }

    pub(crate) unsafe fn on_mouse_move(&mut self, x: f32, y: f32) {
        self.set_pointer(Some((x, y)));
        let action = self.action_at(x, y);
        if action != self.hover_action {
            self.set_hover_action(action);
            if !self.animating {
                let _ = self.render();
            }
        }
    }

    pub(crate) unsafe fn on_click(&mut self, x: f32, y: f32) {
        let pressed = self.pressed.take();
        if let Some(action) = self.action_at(x, y).filter(Action::clickable).and_then(|a| a.clicked(pressed)) {
            self.act(action, x);
        }
    }

    /// Do what a button stands for, in the notch or in Settings. `x`: where in the notch.
    pub(crate) unsafe fn act(&mut self, action: Action, x: f32) {
        match action {
            Action::PagePrev => return self.step_page(-1),
            Action::PageNext => return self.step_page(1),
            Action::PageDot(i) => return self.switch_page(i),
            Action::Mute => {
                self.audio.toggle_mute();
                self.sound.muted = !self.sound.muted;
                return self.redraw();
            }
            Action::Picker { input } => {
                self.sound = self.audio.state(); // freshest device list
                self.picker = if self.picker == Some(input) { None } else { Some(input) };
                return self.set_expanded(true); // the card grows/shrinks to fit the list
            }
            Action::Device { id, input } => {
                self.audio.set_default(&id, input);
                self.sound = self.audio.state();
                self.picker = None;
                return self.set_expanded(true);
            }
            Action::NetList { bt } => {
                self.close_password();
                self.net_list = if self.net_list == Some(bt) { None } else { Some(bt) };
                if bt {
                    self.bt.refresh();
                } else {
                    self.wifi.refresh_list();
                }
                return self.set_expanded(true);
            }
            Action::Pin => {
                self.pinned = !self.pinned;
                return self.redraw();
            }
            Action::OpenSettings if self.fancy() => {
                self.pinned = false;
                self.close_card();
                return self.toggle_prefs();
            }
            Action::OpenSettings => return self.show_settings(),
            Action::CloseSettings => {
                self.in_settings = false;
                self.page = 0;
                self.page_pos = Ease::new(0.0);
                self.update_stats_wanted();
                self.set_hover_action(None);
                return self.set_expanded(true);
            }
            Action::TabToggle(page) => {
                if page == Page::Clipboard && !self.prefs.hidden.contains(&page) {
                    let _ = KillTimer(Some(self.hwnd), clip::CLIP_TIMER);
                    self.drop_clips(None); // switched off: only what you pinned is kept
                }
                self.prefs.toggle(page);
                self.prefs.save();
                if page == Page::Claude {
                    self.update_ai(); // nobody is asked any more, and the closed notch says nothing of it
                    self.claude_resize();
                }
                self.update_key_catcher(); // Windows+V goes with the page
                self.todo_tick(); // and reminders with theirs
                return self.redraw();
            }
            Action::TabGrip(_) => return, // dragged, not clicked
            Action::SettingsTab(i) => {
                self.settings_tab = i;
                self.reorder = None;
                self.sync_rows(true);
                self.set_hover_action(None);
                return self.set_expanded(true);
            }
            Action::Startup => {
                self.startup = startup::set(!self.startup);
                self.first = startup::first();
                return self.redraw();
            }
            Action::StartFirst => {
                self.first = startup::set_first(!self.first);
                self.startup = startup::enabled();
                return self.redraw();
            }
            Action::Redesign => {
                self.prefs.redesigned = !self.prefs.redesigned;
                self.prefs.save();
                return self.update_desk();
            }
            Action::InBar(item) => {
                self.prefs.toggle_bar(item);
                self.prefs.save();
                self.update_key_catcher();
                self.refresh_bar();
                return self.redraw();
            }
            Action::Weather => {
                self.prefs.weather = !self.prefs.weather;
                self.prefs.save();
                self.update_weather();
                return self.redraw();
            }
            Action::CityBox => return, // typed in Settings
            Action::Rates => {
                self.prefs.rates = !self.prefs.rates;
                self.prefs.save();
                return self.redraw();
            }
            Action::Transparency => {
                quick::set_transparency(!quick::transparency());
                return self.prefs_changed();
            }
            Action::StartLook(look) => self.set_start_look(look),
            Action::OverviewLook(look) => self.set_overview(look),
            Action::ScreenTime => {
                self.prefs.screen_time = !self.prefs.screen_time;
                self.prefs.save();
                self.update_usage();
                if self.hovered {
                    self.set_expanded(true);
                }
                return self.redraw();
            }
            Action::Shortcut(i) => {
                match self.prefs.keys_off.iter().position(|k| *k == i) {
                    Some(at) => drop(self.prefs.keys_off.remove(at)),
                    None => self.prefs.keys_off.push(i),
                }
                self.prefs.save();
                self.update_key_catcher();
                return self.redraw();
            }
            Action::MiddleCloses => {
                self.prefs.middle_closes = !self.prefs.middle_closes;
                self.prefs.save();
                return self.prefs_changed();
            }
            Action::Ai(who) => {
                match self.prefs.ai.iter().position(|w| *w == who) {
                    Some(i) => drop(self.prefs.ai.remove(i)),
                    None => self.prefs.ai.push(who),
                }
                return self.ai_chosen();
            }
            Action::AiConnect(who) => {
                connect::toggle(who, self.hwnd);
                self.prefs_changed();
                return self.redraw();
            }
            Action::AiTabs(k) => {
                self.prefs.ai_one = k == 1;
                return self.ai_chosen();
            }
            Action::Peeks => {
                self.prefs.peeks = !self.prefs.peeks;
                self.prefs.save();
                return self.prefs_changed();
            }
            Action::BarHides => {
                self.prefs.bar_hides = !self.prefs.bar_hides;
                self.prefs.save();
                return self.update_hiding();
            }
            Action::DockHides => {
                self.prefs.dock_hides = !self.prefs.dock_hides;
                self.prefs.save();
                return self.update_hiding();
            }
            Action::DockStart => {
                self.prefs.dock_start = !self.prefs.dock_start;
                self.prefs.save();
                return self.dock_changed();
            }
            Action::Quit => return self.leave(),
            Action::Update => return update::click(self.hwnd),
            Action::EqStyle => {
                self.prefs.eq = (self.prefs.eq + 1) % settings::EQ_STYLES;
                self.prefs.save();
                return self.redraw();
            }
            Action::Fact => {
                self.fact = (self.fact + 1) % calendar::FACTS;
                return self.redraw();
            }
            Action::ReplaceFlyouts => {
                self.prefs.replace_flyouts = !self.prefs.replace_flyouts;
                self.prefs.save();
                self.update_key_catcher();
                return self.redraw();
            }
            Action::Lyrics => {
                self.prefs.lyrics = !self.prefs.lyrics;
                self.update_ear();
                self.prefs.save();
                self.update_lyrics();
                return self.redraw();
            }
            Action::Notes(k) => {
                self.prefs.notes_large = k == 1;
                self.prefs.save();
                self.settle_pop();
                return self.redraw();
            }
            Action::GameMode => {
                self.prefs.game_mode = !self.prefs.game_mode;
                self.prefs.save();
                self.update_rest();
                self.update_key_catcher();
                return self.redraw();
            }
            Action::MusicFull => {
                self.prefs.music_full = !self.prefs.music_full;
                self.prefs.save();
                self.set_bar_mode(self.covered && !self.hovered);
                self.check_covered();
                return self.redraw();
            }
            Action::NoteOpen(id) => return self.note_open(id),
            Action::NoteGone(id) => return self.note_gone(Some(id)),
            Action::NoteStack(id) => return self.note_stack(id),
            Action::NotesClear => return self.note_gone(None),
            Action::NotesAllow => return apps::show("ms-settings:privacy-notifications"),
            Action::Clip(i) => return self.copy_clip(i),
            Action::ClipPin(i) => return self.pin_clip(i),
            Action::ClipFind => return self.focus_on(field::Focus::Find),
            Action::ClipRemove(i) => return self.drop_clips(Some(i)),
            Action::ClipClear => return self.drop_clips(None),
            Action::TimerSet(_) | Action::TimerPart(_) | Action::TimerToggle | Action::TimerMore | Action::TimerStop => return self.on_timer(&action),
            Action::Toast | Action::ToastButton(_) | Action::ToastClose | Action::ToastField | Action::ToastSend => return self.on_pop(&action),
            Action::GoTodo => return self.show_page(Page::Todo),
            Action::TaskBox | Action::TaskTick(_) | Action::TaskGone(_) | Action::TaskClear => return self.on_todo(&action),
            Action::GrabText => return self.start_grab(grab::What::Text),
            Action::GrabColour => return self.start_grab(grab::What::Colour),
            Action::Mirror => return self.toggle_mirror(),
            Action::WallToggle => {
                self.prefs.wall.on = !self.prefs.wall.on;
                self.prefs.save();
                if self.prefs.wall.on {
                    let _ = windows::Win32::System::RemoteDesktop::WTSRegisterSessionNotification(self.hwnd, windows::Win32::System::RemoteDesktop::NOTIFY_FOR_THIS_SESSION);
                }
                self.wallpaper.sync(self.hwnd, &self.prefs.wall, self.prefs.wall.on);
                return self.prefs_changed();
            }
            Action::WallPickFile => {
                self.wallpaper.pick(self.hwnd, false);
                return self.prefs_changed();
            }
            Action::WallPickFolder => {
                self.wallpaper.pick(self.hwnd, true);
                return self.prefs_changed();
            }
            Action::WallClear => {
                self.prefs.wall.path.clear();
                self.prefs.wall.on = false;
                self.prefs.save();
                self.wallpaper.drop_preview();
                self.wallpaper.sync(self.hwnd, &self.prefs.wall, false);
                return self.prefs_changed();
            }
            Action::WallNext => {
                self.wallpaper.step(self.hwnd, &self.prefs.wall, 1);
                if self.prefs_view.as_ref().is_some_and(|v| v.on_wallpaper()) {
                    self.wallpaper.ensure_preview(self.hwnd);
                }
                return self.prefs_changed();
            }
            Action::WallPrev => {
                self.wallpaper.step(self.hwnd, &self.prefs.wall, -1);
                if self.prefs_view.as_ref().is_some_and(|v| v.on_wallpaper()) {
                    self.wallpaper.ensure_preview(self.hwnd);
                }
                return self.prefs_changed();
            }
            Action::WallFit(fit) => {
                self.prefs.wall.fit = fit.min(settings::WALL_FITS.len() - 1);
                self.prefs.save();
                if self.prefs.wall.on && self.wallpaper.active_is_video() {
                    // Instant live fit change without restarting the video from 0:00.
                    self.wallpaper.update_live_fit(&self.prefs.wall);
                } else {
                    self.wallpaper.sync(self.hwnd, &self.prefs.wall, true);
                }
                return self.prefs_changed();
            }
            Action::WallSyncLock => {
                self.prefs.wall.sync_lock = !self.prefs.wall.sync_lock;
                self.prefs.save();
                if self.prefs.wall.on && self.prefs.wall.sync_lock {
                    self.wallpaper.sync(self.hwnd, &self.prefs.wall, true);
                }
                return self.prefs_changed();
            }
            Action::WallInterval(i) => {
                self.prefs.wall.interval = i.min(settings::WALL_INTERVALS.len() - 1);
                self.prefs.save();
                self.wallpaper.update_timer(self.hwnd, &self.prefs.wall);
                return self.prefs_changed();
            }
            Action::WallShuffle => {
                self.prefs.wall.shuffle = !self.prefs.wall.shuffle;
                self.prefs.save();
                self.wallpaper.sync(self.hwnd, &self.prefs.wall, false);
                return self.prefs_changed();
            }
            Action::WallOnUnlock => {
                self.prefs.wall.on_unlock = !self.prefs.wall.on_unlock;
                self.prefs.save();
                return self.prefs_changed();
            }
            Action::WallPauseCovered => {
                self.prefs.wall.pause_covered = !self.prefs.wall.pause_covered;
                self.prefs.save();
                let saver = self.battery.as_ref().is_some_and(|b| b.saver);
                self.wallpaper.update_live_pause(&self.prefs.wall, self.covered || self.fullscreen, saver);
                return self.prefs_changed();
            }
            Action::WallPauseSaver => {
                self.prefs.wall.pause_saver = !self.prefs.wall.pause_saver;
                self.prefs.save();
                let saver = self.battery.as_ref().is_some_and(|b| b.saver);
                self.wallpaper.update_live_pause(&self.prefs.wall, self.covered || self.fullscreen, saver);
                return self.prefs_changed();
            }
            Action::WallMute => {
                self.prefs.wall.muted = !self.prefs.wall.muted;
                self.prefs.save();
                self.wallpaper.update_live_audio(&self.prefs.wall);
                return self.prefs_changed();
            }
            Action::WallLockSettings => return apps::show("ms-settings:lockscreen"),
            Action::WallSaver => {
                self.prefs.wall.saver = !self.prefs.wall.saver;
                if let Err(e) = screensaver::apply_system(&self.prefs.wall) {
                    self.prefs.wall.saver = !self.prefs.wall.saver;
                    self.wallpaper.error = Some(e);
                } else {
                    self.wallpaper.error = None;
                }
                self.prefs.save();
                return self.prefs_changed();
            }
            Action::WallSaverWait(i) => {
                self.prefs.wall.saver_wait = i.min(settings::SAVER_WAITS.len() - 1);
                self.prefs.save();
                if self.prefs.wall.saver {
                    let _ = screensaver::apply_system(&self.prefs.wall);
                }
                return self.prefs_changed();
            }
            Action::WallSaverLock => {
                self.prefs.wall.saver_lock = !self.prefs.wall.saver_lock;
                self.prefs.save();
                if self.prefs.wall.saver {
                    let _ = screensaver::apply_system(&self.prefs.wall);
                }
                return self.prefs_changed();
            }
            Action::WallSaverClock => {
                self.prefs.wall.saver_clock = !self.prefs.wall.saver_clock;
                self.prefs.save();
                return self.prefs_changed();
            }
            Action::WallSaverStart => {
                if !self.prefs.wall.saver {
                    self.prefs.wall.saver = true;
                    self.prefs.save();
                }
                if let Err(e) = screensaver::apply_system(&self.prefs.wall) {
                    self.wallpaper.error = Some(e);
                    return self.prefs_changed();
                }
                screensaver::trigger_now(self.prefs.wall.saver_lock);
                return;
            }
            Action::WallSkipCurtain => {
                let enable = !screensaver::skip_curtain_enabled();
                screensaver::set_skip_curtain_async(enable, self.hwnd);
                return;
            }
            Action::Layouts | Action::LayoutSave | Action::LayoutBring(_) | Action::LayoutGone(_) => return self.on_layout(&action),
            Action::Usage => {
                self.usage.open = !self.usage.open;
                self.usage_icons();
                return self.set_expanded(true);
            }
            Action::Mixer | Action::MicMute | Action::Awake | Action::Dark | Action::Lock | Action::ScreenOff | Action::Screenshot | Action::ShowDesktop => return self.on_quick(&action),
            Action::LyricsMore => {
                self.lyrics_tall = !self.lyrics_tall;
                return self.set_expanded(true);
            }
            Action::SongNudge(by) => {
                if let Some(song) = self.current().map(settings::song_code) {
                    self.prefs.nudge_song(&song, by);
                    self.prefs.save();
                }
                return self.redraw();
            }
            Action::LyricsNudge(by) => {
                let app = self.nudge_app().to_string();
                self.prefs.nudge(&app, by);
                self.prefs.save();
                return self.redraw();
            }
            Action::Forecast => {
                self.sky_open = !self.sky_shows();
                (self.cal, self.cal_day) = (None, None);
                self.fx_enter(false);
                return self.set_expanded(true);
            }
            Action::CalToggle => {
                self.cal = if self.cal.is_some() { None } else { Some(0) };
                self.sky_open = false;
                self.fx_enter(false);
                return self.set_expanded(true);
            }
            Action::CalMonth(by) => {
                self.cal = self.cal.map(|m| m + by);
                return self.redraw();
            }
            Action::CalToday => {
                (self.cal, self.cal_day) = (Some(0), None);
                return self.redraw();
            }
            Action::CalDay(y, m, d) => {
                let day = Some((y, m, d));
                self.cal_day = if self.cal_day == day { None } else { day };
                return self.redraw();
            }
            Action::Material(k) => {
                self.hold_look(k != self.prefs.material);
                self.prefs.material = k;
                if matches!(k, glass::ACRYLIC | glass::LIQUID) && behind::blind() {
                    behind::give_up(false); // it didn't work before: another try
                    self.prefs.glass.clear();
                }
                if k == glass::LIQUID && glass::no_liquid() {
                    self.prefs.liquid.clear();
                    glass::liquid_again();
                }
                self.prefs.save();
                self.follow_looks();
                return self.try_glass();
            }
            Action::Glass(k) => {
                let Some((_, clear, tuning)) = glass::GLASSES.get(k).copied() else { return };
                self.hold_look((clear, tuning) != (self.prefs.clear, self.prefs.tuning));
                (self.prefs.clear, self.prefs.tuning) = (clear, tuning);
                self.prefs.save();
                self.follow_looks();
                let _ = (self.draw_menu(), self.draw_start());
                return;
            }
            Action::Shape(k) => {
                self.hold_look(self.prefs.pill != (k == 1));
                self.prefs.pill = k == 1;
                self.prefs.save();
                if !self.fullscreen {
                    let _ = self.resize_surface(); // a pill needs a little more room
                    self.position_window();
                    let _ = self.render(); // or the old picture shows where the window is now
                }
                return self.follow_looks();
            }
            Action::Part(part) => return self.switch_part(part),
            Action::AiBars => {
                let on = self.prefs.ai_bars();
                for part in ai::ALL.map(|a| a.0.bar()) {
                    if self.prefs.has(part) == on {
                        self.switch_part(part);
                    }
                }
                return;
            }
            Action::Look(k) => {
                self.hold_look(self.prefs.classic != (k == 1));
                self.prefs.classic = k == 1;
                self.prefs.save();
                gfx::one_cut(self.prefs.classic);
                self.drop_drawing(); // with the fonts
                self.update_theme();
                self.follow_looks();
                self.update_banner();
                self.update_key_catcher();
                self.update_weather();
                self.update_ai();
                self.update_usage();
                self.shadow_key = (-1, -1);
                self.fx_enter(false);
                return self.set_expanded(self.hovered);
            }
            Action::AlwaysShow => {
                self.prefs.always_show = !self.prefs.always_show;
                self.prefs.save();
                self.set_bar_mode(self.covered && !self.hovered);
                self.check_covered();
                return self.redraw();
            }
            Action::FollowMotion => {
                self.prefs.follow_motion = !self.prefs.follow_motion;
                self.prefs.save();
                return self.redraw();
            }
            Action::Speed(k) => {
                self.prefs.speed = k;
                self.prefs.save();
                return self.redraw();
            }
            Action::PausedHide(k) => {
                self.prefs.paused_hide = k;
                self.prefs.save();
                self.update_ticker();
                return self.redraw();
            }
            Action::Edge(k) => {
                return self.set_edge(EDGES[k.min(EDGES.len() - 1)].1);
            }
            Action::OpenMode(k) => {
                self.prefs.open_mode = k;
                self.prefs.save();
                self.set_bar_mode(self.covered && !self.hovered);
                return self.redraw();
            }
            Action::DelayBox => {
                if self.delay_edit.is_none() {
                    self.delay_edit = Some(String::new()); // type a fresh value
                    self.take_keyboard();
                }
                return self.redraw();
            }
            Action::Radio { bt } => {
                let on = if bt { self.radio_state.bluetooth } else { self.radio_state.wifi };
                if let Some(on) = on {
                    self.radios.set(bt, !on);
                    self.radio_state = self.radios.state();
                }
                return self.set_expanded(true); // an open list may change size
            }
            Action::WifiRefresh => {
                if self.net_list == Some(true) {
                    self.bt.refresh();
                } else if !self.wifi_state.scanning {
                    self.wifi.scan();
                    self.wifi_state = self.wifi.state();
                }
                return self.redraw();
            }
            Action::Wifi(ssid) => {
                let Some(network) = self.wifi_state.networks.iter().find(|n| n.ssid == ssid).cloned() else { return };
                if network.connected || self.wifi_state.joining.is_some() {
                    return;
                }
                if network.profile.is_some() {
                    self.close_password();
                    self.wifi.connect(&network);
                    self.wifi_state = self.wifi.state();
                    return self.set_expanded(true);
                }
                match network.security {
                    wifi::Security::Open => {
                        self.close_password();
                        self.wifi.join(&network, "");
                        self.wifi_state = self.wifi.state();
                        return self.set_expanded(true);
                    }
                    wifi::Security::Password { .. } => {
                        // New network: type its password right here.
                        if self.pw_ssid.as_deref() == Some(ssid.as_str()) {
                            self.close_password();
                        } else {
                            self.open_password(&ssid);
                        }
                        return self.set_expanded(true);
                    }
                    wifi::Security::Unsupported => return, // the row explains on hover
                }
            }
            Action::PwField => return self.focus_password(),
            Action::PwShow => {
                self.pw_show = !self.pw_show;
                return self.redraw();
            }
            Action::PwJoin => return self.submit_password(),
            Action::ShelfClear => {
                self.shelf.clear();
                self.shelf_art.clear();
                self.shelf_scroll = 0;
                self.switch_page(0);
                return self.set_expanded(self.hovered);
            }
            Action::ShelfRemove(i) => {
                let before = self.page_kind();
                if i < self.shelf.len() {
                    let path = self.shelf.remove(i);
                    self.shelf_art.remove(&path);
                }
                self.after_shelf_change(before);
                return;
            }
            // Tiles are dragged (see on_press / WM_MOUSEMOVE), not clicked.
            Action::ShelfItem(_) => return,
            Action::Bt(address) => {
                let Some(device) = self.bt_state.devices.iter().find(|d| d.address == address).cloned() else { return };
                if self.bt_state.busy.is_some() {
                    return;
                }
                if device.kind == bluetooth::Kind::Audio {
                    self.bt.toggle(&device);
                    self.bt_state = self.bt.state();
                    return self.redraw();
                }
                // Mice, keyboards, phones… reconnect on their own (the row says so on hover).
                return;
            }
            // Sliders act on press (see on_press), not on release.
            Action::Volume { .. } | Action::Brightness { .. } | Action::AppVolume { .. } => return,
            // For the player showing, below.
            Action::Tab(_) | Action::PlayPause | Action::Next | Action::Previous | Action::Shuffle | Action::Repeat | Action::Seek { .. } | Action::LyricSeek(_) | Action::Privacy(_) => {}
        }
        let Some(id) = self.selected.clone() else { return };
        match action {
            Action::Tab(tab) => {
                self.selected = Some(tab);
                // Re-run selection + art upload with the sessions we already have. A copy, not
                // take(): with the list emptied the Music page would vanish for a moment and
                // the notch would jump to the next page.
                let sessions = self.sessions.clone();
                self.apply_snapshot(MediaSnapshot { sessions, system_current: None, notice: None });
                return;
            }
            Action::PlayPause => {
                // Flip the icon straight away; the app confirms a moment later.
                if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
                    s.position = s.position_now();
                    s.sampled_at = Instant::now();
                    s.blend = 0.0;
                    s.status = if s.status == Status::Playing { Status::Paused } else { Status::Playing };
                }
                self.media.send(Command::TogglePlayPause(id));
            }
            Action::Next => self.media.send(Command::Next(id)),
            Action::Previous => self.media.send(Command::Previous(id)),
            Action::Shuffle => self.media.send(Command::ToggleShuffle(id)),
            Action::Repeat => self.media.send(Command::CycleRepeat(id)),
            Action::Seek { .. } | Action::LyricSeek(_) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
                    let target = match action {
                        Action::LyricSeek(ms) => (ms as f64 / 1000.0 - self.prefs.lyrics_shift(s)).max(0.0),
                        Action::Seek { x0, x1 } => (((x - x0) / (x1 - x0)).clamp(0.0, 1.0) as f64) * s.duration,
                        _ => return,
                    };
                    s.position = target;
                    s.sampled_at = Instant::now();
                    s.blend = 0.0;
                    self.sought = Some((id.clone(), s.title.clone(), target, s.sampled_at));
                    self.media.send(Command::Seek(id, target));
                }
            }
            _ => {}
        }
        self.update_ticker();
        let _ = self.render();
    }

    /// Settings, on its first tab, in the open card.
    pub(crate) unsafe fn show_settings(&mut self) {
        self.close_password();
        self.picker = None;
        self.net_list = None;
        self.in_settings = true;
        self.settings_tab = TAB_GENERAL;
        self.startup = startup::enabled();
        self.first = startup::first();
        self.update_stats_wanted();
        self.sync_rows(true);
        self.set_hover_action(None);
        self.set_expanded(true);
    }

    pub(crate) unsafe fn redraw(&mut self) {
        self.stale = true;
        if !self.animating {
            let _ = self.render();
        }
    }

    /// Mouse button down: start dragging a slider.
    pub(crate) unsafe fn on_press(&mut self, x: f32, y: f32) {
        let action = self.action_at(x, y);
        self.pressed = action.clone();
        if self.delay_edit.is_some() && action != Some(Action::DelayBox) {
            self.end_delay_edit(true); // clicked elsewhere: keep what was typed
        }
        let Some(action) = action else { return };
        self.fx_press(Some(action.clone()));
        if let Action::ShelfItem(i) = action {
            self.shelf_press = Some((i, x, y));
            return;
        }
        if let Action::TabGrip(i) = action {
            let page = self.card_pages().get(i).copied();
            let top = self.row_y.iter().find(|(p, _)| Some(*p) == page).map_or(0.0, |(_, sp)| sp.value);
            self.grab_offset = y / self.dpi_scale - top;
            self.reorder = Some(i);
            SetCapture(self.hwnd);
            return self.redraw();
        }
        if matches!(action, Action::Volume { .. } | Action::Brightness { .. } | Action::AppVolume { .. }) {
            self.dragging = Some(action);
            SetCapture(self.hwnd);
            self.drag_to(x, y);
        }
    }

    pub(crate) unsafe fn drag_to(&mut self, x: f32, y: f32) {
        let along = |vertical: bool| if vertical { y } else { x };
        match self.dragging {
            Some(Action::Volume { x0, x1, vertical }) => {
                let v = ((along(vertical) - x0) / (x1 - x0)).clamp(0.0, 1.0);
                self.audio.set_volume(v);
                self.sound.volume = v;
                if v > 0.0 {
                    self.sound.muted = false;
                }
            }
            Some(Action::AppVolume { pid, x0, x1 }) => {
                let v = ((x - x0) / (x1 - x0)).clamp(0.0, 1.0);
                self.audio.set_app(pid, v);
                if let Some(app) = self.sound.apps.iter_mut().find(|a| a.pid == pid) {
                    app.volume = v;
                }
            }
            Some(Action::Brightness { x0, x1, vertical }) => {
                let level = (((along(vertical) - x0) / (x1 - x0)).clamp(0.0, 1.0) * 100.0).round() as u8;
                self.brightness.set(level);
                self.bright = Some(level);
            }
            _ => return,
        }
        self.redraw();
    }

    /// Point every Settings row's animation at its slot (`snap` = jump there now).
    /// The grabbed row is left alone: it follows the pointer.
    pub(crate) fn sync_rows(&mut self, snap: bool) {
        let order = self.card_pages();
        let grabbed = self.reorder.and_then(|i| order.get(i).copied());
        self.row_y.retain(|(p, _)| order.contains(p));
        for (k, page) in order.iter().enumerate() {
            let slot = SETTINGS_TOP + (k + 1) as f32 * SETTINGS_ROW;
            match self.row_y.iter_mut().find(|(p, _)| p == page) {
                Some((_, spring)) if snap => *spring = Spring::new(slot),
                Some((_, spring)) => {
                    if Some(*page) != grabbed {
                        spring.set_target(slot, ROW);
                    }
                }
                None => self.row_y.push((*page, Spring::new(slot))),
            }
        }
    }

    /// Reordering pages in Settings: the grabbed row follows the pointer; the others make
    /// room for it, gliding into their new places.
    pub(crate) unsafe fn reorder_to(&mut self, y: f32) {
        let Some(from) = self.reorder else { return };
        let pages = self.card_pages();
        let Some(page) = pages.get(from).copied() else { return };
        let n = pages.len();
        let first = SETTINGS_TOP + SETTINGS_ROW;
        let last = SETTINGS_TOP + n as f32 * SETTINGS_ROW;
        let top = (y / self.dpi_scale - self.grab_offset).clamp(first - 8.0, last + 8.0);
        if let Some((_, spring)) = self.row_y.iter_mut().find(|(p, _)| *p == page) {
            *spring = Spring::new(top);
        }
        // Its new slot: wherever its middle is.
        let middle = top + SETTINGS_ROW / 2.0;
        let to = (((middle - first) / SETTINGS_ROW).floor().max(0.0) as usize).min(n.saturating_sub(1));
        if to != from {
            // By their places among all pages, of which some aren't in this list.
            let place = |i: usize| self.prefs.order.iter().position(|p| *p == pages[i]).unwrap_or(0);
            let (from, among) = (place(from), place(to));
            self.prefs.reorder(from, among);
            self.reorder = Some(to);
            self.sync_rows(false);
        }
        self.start_animation();
        self.redraw();
    }

    /// Mouse button up: finish a drag. Returns true if a drag was in progress.
    pub(crate) unsafe fn end_drag(&mut self) -> bool {
        if self.reorder.take().is_some() {
            self.sync_rows(false); // the dropped row settles into its slot
            self.start_animation();
            self.prefs.save();
            let _ = ReleaseCapture();
            self.tracking = false;
            self.track_leave();
            self.redraw();
            return true;
        }
        if self.dragging.take().is_none() {
            return false;
        }
        let _ = ReleaseCapture();
        // If the pointer ended up outside the notch, Windows now tells us so it can close.
        self.tracking = false;
        self.track_leave();
        true
    }

    /// Ask Windows to tell us when the pointer leaves (once per entry).
    pub(crate) unsafe fn track_leave(&mut self) {
        if self.tracking {
            return;
        }
        dock_view::watch_leave(self.hwnd);
        self.tracking = true;
    }

    /// The pointer arrived: open the card on the page you were on last (Home if it's gone).
    pub(crate) unsafe fn open_card(&mut self) {
        self.set_bar_mode(false);
        self.hovered = true;
        self.hide_hud();
        self.page = self.pages().iter().position(|p| *p == self.prefs.last).unwrap_or(0);
        self.page_pos = Ease::new(self.page as f32);
        self.page_opened();
        self.wheel = 0;
        self.fx_enter(true);
        self.set_expanded(true);
        self.update_stats_wanted();
        self.settle_pop();
    }

    /// A page came on screen: read afresh what it shows.
    pub(crate) unsafe fn page_opened(&mut self) {
        match self.page_kind() {
            Page::Network => {
                self.wifi.refresh_list();
                self.bt.refresh();
            }
            Page::System => self.usage_icons(),
            Page::Notes => self.notes_shown(),
            Page::Clipboard => self.rings_opened(),
            Page::Controls => {
                self.dark = quick::dark_mode();
                self.audio.reload(); // the microphone may have been muted elsewhere
            }
            _ => {}
        }
    }

    /// Open the card on that page, or go there.
    pub(crate) unsafe fn show_page(&mut self, page: Page) {
        let Some(i) = self.pages().iter().position(|p| *p == page) else { return };
        if self.hovered {
            return self.slide_to(i, None);
        }
        self.prefs.last = page;
        self.open_card();
        self.track_leave();
    }

    /// Close the card (pointer gone, or unpinned with the pointer away).
    pub(crate) unsafe fn close_card(&mut self) {
        self.unfocus(GetForegroundWindow() == self.hwnd);
        self.key_at = None;
        self.clip_find.clear();
        self.clip_paste = false;
        self.close_password();
        self.end_delay_edit(true);
        self.in_settings = false;
        self.leaving = false;
        self.hovered = false;
        self.picker = None;
        self.net_list = None;
        (self.cal, self.cal_day, self.sky_open) = (None, None, false);
        self.mixer = false;
        (self.mirror, self.layouts_open) = (None, false);
        self.clip_done = false;
        self.update_stats_wanted();
        self.set_pointer(None);
        self.set_hover_action(None);
        self.set_expanded(false);
        self.set_bar_mode(self.covered);
        self.settle_pop();
        if self.peeking {
            SetTimer(Some(self.hwnd), HUD_TIMER, screen::PEEK_END_MS, None); // opened by key over a film
        }
        self.show_held_note();
    }

    /// Bar mode: the window lets every click through to the app underneath, and we watch
    /// the pointer with a timer instead.
    pub(crate) unsafe fn set_bar_mode(&mut self, on: bool) {
        // Always show: never the thin bar. Click to open: the bar takes clicks (and hovers,
        // through the normal mouse path), so it isn't see-through to the mouse.
        let on = on && !self.prefs.always_show && !self.prefs.click_opens() && !self.fullscreen && !self.music_holds() && !self.ai_shown_closed();
        self.dwell_since = None;
        if on == self.click_through {
            return;
        }
        self.click_through = on;
        let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
        let style = if on { style | WS_EX_TRANSPARENT.0 as isize } else { style & !(WS_EX_TRANSPARENT.0 as isize) };
        SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, style);
        if on {
            SetTimer(Some(self.hwnd), BAR_POLL_TIMER, BAR_POLL_MS, None);
        } else {
            let _ = KillTimer(Some(self.hwnd), BAR_POLL_TIMER);
        }
    }

    /// Is the pointer inside the notch's (target) shape right now?
    pub(crate) unsafe fn pointer_over_notch(&self) -> bool {
        let mut p = POINT::default();
        let mut win = RECT::default();
        if GetCursorPos(&mut p).is_err() || GetWindowRect(self.hwnd, &mut win).is_err() {
            return false;
        }
        if self.on_dock() {
            return self.on_piece(((p.x - win.left) as f32, (p.y - win.top) as f32));
        }
        let (canvas_w, canvas_h) = (self.px_w as f32, self.px_h as f32);
        let (a, d) = self.prefs.edge.to_edge((p.x - win.left) as f32, (p.y - win.top) as f32, canvas_w, canvas_h);
        let middle = self.prefs.edge.along_depth(canvas_w, canvas_h).0 / 2.0;
        let (along, depth) = self.shape_size(self.width.target.max(self.width.value), self.height.target.max(self.height.value));
        (a - middle).abs() <= along / 2.0 && d >= 0.0 && d <= depth + self.float() * self.dpi_scale
    }

    /// A point in the window → where it falls on the content as drawn (edge.rs).
    pub(crate) fn content_point(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let m = if self.in_end() { self.end_view() } else { self.view_for((self.width.value.max(1.0), self.height.value.max(1.0))) };
        (x - m.M31, y - m.M32)
    }

    /// Settings > Appearance > Position (or the tray menu): move the notch to another edge.
    pub(crate) unsafe fn set_edge(&mut self, edge: Edge) {
        if edge == self.prefs.edge {
            return;
        }
        self.prefs.edge = edge;
        self.prefs.save();
        // The pointer is no longer on the notch: close the card, and start the new edge at its
        // closed size instead of morphing the old card into it (a card bigger than the new
        // window showed as a hard-edged box until it shrank).
        self.pinned = false;
        self.close_card();
        let (w, h) = self.closed_size();
        self.width = Spring::new(w);
        self.height = Spring::new(h);
        if self.fullscreen {
            return; // surfaces are freed while hidden; leaving full screen rebuilds and places them
        }
        self.dock_changed(); // they may be one now, or not any more
        let _ = self.resize_surface(); // fails only if Windows is out of memory
        self.position_window();
        self.check_covered(); // a maximised window counts differently on the dock
        self.set_bar_mode(self.covered);
        let _ = self.render();
    }

    /// Bar mode: is the pointer on the bar? Open the notch once it has rested there long enough.
    pub(crate) unsafe fn poll_bar(&mut self) {
        let mut p = POINT::default();
        let mut win = RECT::default();
        if GetCursorPos(&mut p).is_err() || GetWindowRect(self.hwnd, &mut win).is_err() {
            return;
        }
        let s = self.dpi_scale;
        let (canvas_w, canvas_h) = (self.px_w as f32, self.px_h as f32);
        let (a, d) = self.prefs.edge.to_edge((p.x - win.left) as f32, (p.y - win.top) as f32, canvas_w, canvas_h);
        let middle = self.prefs.edge.along_depth(canvas_w, canvas_h).0 / 2.0;
        // A little deeper than the bar, so flicking the pointer to the screen edge finds it.
        let on_bar = (a - middle).abs() <= BAR.0 / 2.0 * s && d >= 0.0 && d <= (BAR.1 + 4.0) * s;
        match (on_bar, self.dwell_since) {
            (false, _) => self.dwell_since = None,
            (true, None) => {
                self.dwell_since = Some(Instant::now());
                self.make_ready();
            }
            (true, Some(since)) if since.elapsed() >= Duration::from_millis(self.prefs.hover_ms as u64) => {
                self.open_card();
                self.track_leave();
            }
            _ => {}
        }
    }
}
