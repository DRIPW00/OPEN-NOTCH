//! Now playing on the notch: which app's music is shown, the closed notch's music state
//! (paused timeout, new-song pop-up) and song times.

use super::*;

/// The new-song pop-up: true when `now` (the shown song, only while it plays) is a song not
/// announced before. Pausing doesn't forget it, so the same song resuming stays quiet.
pub(crate) fn announce(last: &mut Option<String>, now: Option<String>) -> bool {
    match now {
        Some(song) if last.as_ref() != Some(&song) => {
            *last = Some(song);
            true
        }
        _ => false,
    }
}

/// Settings > Paused music: paused this long, the closed notch goes back to the clock.
pub(crate) fn paused_out(paused_for: Option<Duration>, limit_secs: Option<u32>) -> bool {
    matches!((paused_for, limit_secs), (Some(d), Some(limit)) if d >= Duration::from_secs(limit as u64))
}

/// Where a whole-seconds player (see Session::coarse) really is. A report of `reported`
/// (already moved on by its age) means somewhere in reported..reported + 1, and each report
/// lags a little more than the last, so snapping to it would run up to a second late. Keep
/// our own running estimate while it fits that window (pulled to its edge when just outside);
/// after a seek or resume, start three quarters in: until the first skipped second pins it
/// down, better a touch early than late (lyrics). A song just starting ("0") is exact.
pub(crate) fn refine_position(estimate: Option<f64>, reported: f64) -> f64 {
    match estimate {
        Some(e) if (reported - 1.0..=reported + 1.25).contains(&e) => e.clamp(reported, reported + 1.0),
        None if reported < 1.0 => reported,
        _ => reported + 0.75,
    }
}

/// Time left in the song, as music apps show it: "-2:30".
pub(crate) fn time_left(position: f64, duration: f64) -> String {
    format!("-{}", format_time(duration - position))
}

/// Which media session the notch shows (and sends commands to). The one you picked stays
/// until it stops or goes away: a new app starting to play, or Windows' "current" app
/// changing, doesn't switch it (the source tabs show those). With none, it picks what's
/// playing (Windows' current first), else what's paused.
pub(crate) fn pick_source(selected: Option<&str>, sessions: &[(&str, Status)], system: Option<&str>) -> Option<String> {
    let is = |id: &str, ok: &dyn Fn(Status) -> bool| sessions.iter().any(|(s, st)| *s == id && ok(*st));
    let live = |st: Status| st != Status::Stopped;
    let playing = |st: Status| st == Status::Playing;
    if let Some(id) = selected.filter(|id| is(id, &live)) {
        return Some(id.to_string());
    }
    let first = |ok: &dyn Fn(Status) -> bool| sessions.iter().find(|(_, st)| ok(*st)).map(|(id, _)| *id);
    system
        .filter(|id| is(id, &playing))
        .or_else(|| first(&playing))
        .or(system.filter(|id| is(id, &live)))
        .or_else(|| first(&live))
        .map(str::to_string)
}

pub(crate) fn format_time(secs: f64) -> String {
    let secs = secs.max(0.0) as u64;
    let (h, m, s) = (secs / 3600, (secs / 60) % 60, secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

impl App {

    pub(crate) fn current(&self) -> Option<&Session> {
        let id = self.selected.as_ref()?;
        self.sessions.iter().find(|s| &s.id == id)
    }

    pub(crate) fn has_media(&self) -> bool {
        self.current().is_some_and(|s| s.status != Status::Stopped)
    }

    /// Tabs: the shown session first, then every other app with media loaded (greyed out),
    /// playing ones before paused ones.
    pub(crate) fn tabs(&self) -> Vec<&Session> {
        let mut tabs: Vec<&Session> = self.current().into_iter().collect();
        let others = |status: Status| {
            self.sessions
                .iter()
                .filter(move |s| s.status == status && Some(&s.id) != self.selected.as_ref())
        };
        tabs.extend(others(Status::Playing));
        tabs.extend(others(Status::Paused));
        tabs
    }

    /// A new picture of what's playing arrived from media.rs. Which session it shows: see pick_source.
    pub(crate) unsafe fn apply_snapshot(&mut self, snapshot: MediaSnapshot) {
        let had_media = self.has_media();
        let page_before = self.page_kind();
        if let Some(notice) = snapshot.notice {
            self.notice = Some(notice);
            SetTimer(Some(self.hwnd), NOTICE_TIMER, NOTICE_MS, None);
        }
        let mut sessions = snapshot.sessions;
        for s in sessions.iter_mut().filter(|s| s.coarse && s.status == Status::Playing) {
            // Same song still playing: our running estimate, else none (refine_position guesses).
            // Compared at the moment this report was read, not now: the report waited in the
            // queue a little, and comparing across that gap would push the clock ahead.
            let estimate = self.sessions.iter().find(|o| o.id == s.id && o.title == s.title && o.status == Status::Playing).map(|o| o.position_at(s.sampled_at));
            let target = refine_position(estimate, s.position);
            // A small correction glides in (see Session::blend); a seek or new song jumps.
            s.blend = estimate.map(|e| e - target).filter(|b| b.abs() < 1.5).unwrap_or(0.0);
            s.position = target;
            if s.duration > 0.0 {
                s.position = s.position.min(s.duration);
            }
        }
        self.sessions = sessions;

        let ids: Vec<(&str, Status)> = self.sessions.iter().map(|s| (s.id.as_str(), s.status)).collect();
        self.selected = pick_source(self.selected.as_deref(), &ids, snapshot.system_current.as_deref());

        // Upload album art for the shown session; forget art no longer needed.
        let wanted = self.current().and_then(|s| s.art.clone());
        self.art.retain(|key, _| wanted.as_ref().is_some_and(|a| a.key == *key));
        if let Some(art) = wanted {
            if !self.art.contains_key(&art.key) {
                let t: ID2D1RenderTarget = self.target.clone().into();
                if let (Ok(big), Ok(small)) = (
                    gfx::bitmap(&t, &art.big, art.big_size),
                    gfx::bitmap(&t, &art.small, art.small_size),
                ) {
                    self.art.insert(art.key, (big, small));
                }
            }
        }


        // The Music page comes and goes with media: stay on the same page if it still exists.
        match self.pages().iter().position(|p| *p == page_before) {
            Some(i) => {
                if i != self.page {
                    self.page = i;
                    self.page_pos = Ease::new(i as f32);
                }
                if had_media != self.has_media() {
                    self.set_expanded(self.hovered);
                }
            }
            None => self.switch_page(0), // the Music page went away
        }
        // New-song pop-up on the closed notch (not for the song already playing at launch).
        let now = self.current().filter(|s| s.status == Status::Playing).map(|s| format!("{}\n{}\n{}", s.id, s.title, s.artist));
        if announce(&mut self.last_song, now) && self.media_seen {
            self.show_hud(Hud::Track);
        }
        self.media_seen = true;
        self.update_lyrics();
        self.update_ticker();
        let _ = self.render();
    }

    /// The shown song's key for lyrics (None while lyrics are off or nothing is loaded).
    fn lyrics_song(&self) -> Option<String> {
        let s = self.current().filter(|s| self.prefs.lyrics && s.status != Status::Stopped)?;
        Some(format!("{}
{}
{}", s.id, s.title, s.artist))
    }

    /// A new song (or lyrics turned on/off): forget the old lines and ask for the new ones
    /// straight away.
    pub(crate) unsafe fn update_lyrics(&mut self) {
        let song = self.lyrics_song();
        if song == self.lyrics_asked {
            return;
        }
        self.lyrics = None;
        self.lyrics_asked = song.clone();
        if let (Some(key), Some(s)) = (song, self.current()) {
            // The length may still be the last song's for a moment: on_lyrics asks again if so.
            lyrics::fetch(self.hwnd, key, s.title.clone(), s.artist.clone(), s.duration);
        }
        self.resize_music();
    }

    /// LRCLIB answered: keep the lines if that song is still the one shown.
    pub(crate) unsafe fn on_lyrics(&mut self, reply: lyrics::Reply) {
        if Some(&reply.key) != self.lyrics_asked.as_ref() {
            return;
        }
        // Nothing found, and the song's length has changed since we asked (it was still the
        // last song's): ask again with the right one.
        if let Some(s) = self.current().filter(|s| reply.lines.is_empty() && s.duration > 0.0 && (s.duration - reply.duration).abs() > 2.0) {
            return lyrics::fetch(self.hwnd, reply.key, s.title.clone(), s.artist.clone(), s.duration);
        }
        self.lyrics = Some((reply.key, reply.lines));
        self.resize_music();
    }

    /// The current song's timed lines, when there are any.
    pub(crate) fn lyric_lines(&self) -> Option<&lyrics::Lines> {
        self.lyrics.as_ref().map(|(_, lines)| lines).filter(|l| !l.is_empty())
    }

    /// Music keeps the notch full size over maximised apps (Settings > Full size with music).
    pub(crate) fn music_holds(&self) -> bool {
        self.music && self.prefs.music_full
    }

    /// Lyrics are moving on screen: the Music page is open with a song playing that has them.
    /// The music timer then runs at LYRICS_TICK_MS (smooth slide and word fill).
    pub(crate) fn lyrics_live(&self) -> bool {
        self.hovered
            && self.page_kind() == Page::Music
            && self.lyric_lines().is_some()
            && self.current().is_some_and(|s| s.status == Status::Playing)
    }

    /// Lyrics came or went: the Music page's height changes if it's open.
    unsafe fn resize_music(&mut self) {
        if self.hovered && self.page_kind() == Page::Music {
            self.set_expanded(true);
        }
        self.redraw();
    }

    /// Redraw on a timer while music plays: waveform when closed, progress bar when open.
    pub(crate) unsafe fn update_ticker(&mut self) {
        let playing = self.current().is_some_and(|s| s.status == Status::Playing);
        // Paused music stays on the closed notch for Settings > Paused music's time, then the
        // clock comes back (the Music page stays, so it can be resumed).
        let paused = self.current().filter(|s| s.status == Status::Paused).map(|s| s.id.clone());
        match (&paused, &self.paused_since) {
            (Some(id), Some((since_id, _))) if id == since_id => {}
            (Some(id), _) => self.paused_since = Some((id.clone(), Instant::now())),
            (None, _) => self.paused_since = None,
        }
        let limit = settings::PAUSED_HIDE[self.prefs.paused_hide].1;
        let paused_for = self.paused_since.as_ref().map(|(_, at)| at.elapsed());
        let timed_out = paused_out(paused_for, limit);
        match (paused_for, limit) {
            (Some(d), Some(secs)) if !timed_out => {
                let left = Duration::from_secs(secs as u64).saturating_sub(d).as_millis() as u32 + 50;
                SetTimer(Some(self.hwnd), PAUSED_TIMER, left, None);
            }
            _ => {
                let _ = KillTimer(Some(self.hwnd), PAUSED_TIMER);
            }
        }
        // The closed notch cross-fades between the clock and now playing.
        let loaded = self.current().is_some_and(|s| s.status != Status::Stopped) && !timed_out;
        let mix = if loaded { 1.0 } else { 0.0 };
        // Music playing or paused: never the thin bar (re-checked when that changes).
        if loaded != self.music {
            self.music = loaded;
            if self.covered && !self.hovered {
                self.set_bar_mode(true);
                self.set_expanded(false); // music set first, so this doesn't loop back here
            }
        }
        if self.music_mix.target != mix {
            self.music_mix.set_target(mix, spring::ROW);
            self.start_animation();
        }
        // ~30 fps while music plays: the waveform is visible closed and on every open page
        // (the progress bar rides along).
        // ~64 fps while lyrics move on screen: Windows timers fire on a 15.6 ms grid, so 15 ms
        // ticks evenly (33 ms alternates 31/47 ms and looks jagged). Not the screen-refresh
        // loop: on a 170 Hz screen that drew 170 frames a second for ~60% of a core.
        let ms = if !playing { 0 } else if self.lyrics_live() { LYRICS_TICK_MS } else { 33 };
        if ms != self.tick_ms {
            self.tick_ms = ms;
            if ms == 0 {
                let _ = KillTimer(Some(self.hwnd), TICK_TIMER);
            } else {
                SetTimer(Some(self.hwnd), TICK_TIMER, ms, None);
            }
        }
    }

}

#[cfg(test)]
#[path = "tests/music.rs"]
mod tests;
