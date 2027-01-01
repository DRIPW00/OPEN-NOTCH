//! Now playing on the notch: which app's music is shown, the closed notch's music state
//! (paused timeout, new-song pop-up) and song times.

use super::*;
use songclock::{Ears, Said, SongClock};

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

/// Settings > Music > Hide when paused: paused this long, the closed notch goes back to the clock.
pub(crate) fn paused_out(paused_for: Option<Duration>, limit_secs: Option<u32>) -> bool {
    matches!((paused_for, limit_secs), (Some(d), Some(limit)) if d >= Duration::from_secs(limit as u64))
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

/// The lyric currently active on the closed notch, with its timing context for karaoke sweep
/// and smooth scrolling.
pub(crate) struct ClosedLyric<'a> {
    pub line: &'a lyrics::Line,
    pub prev: Option<&'a lyrics::Line>,
    pub next_start: Option<f64>,
    pub position: f64,
    pub up_for: f64,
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
        let song = |app: &App| app.current().map(|s| (s.title.clone(), s.artist.clone())).unwrap_or_default();
        let was = song(self);
        let mut sessions = snapshot.sessions;
        for s in &mut sessions {
            self.place_song(s);
        }
        // Every few seconds it's looked whether anything was missed: mostly there's nothing to draw.
        let now = Instant::now();
        let same = self.media_seen && self.notice.is_none() && sessions.len() == self.sessions.len() && sessions.iter().zip(&self.sessions).all(|(a, b)| a.looks_like(b, now));
        let shown = self.selected.clone();
        let live: Vec<&str> = sessions.iter().map(|s| s.id.as_str()).collect();
        self.clocks.retain(|id, _| live.contains(&id.as_str()));
        self.whole.retain(|id, _| live.contains(&id.as_str()));
        self.sessions = sessions;
        self.update_ear();

        let ids: Vec<(&str, Status)> = self.sessions.iter().map(|s| (s.id.as_str(), s.status)).collect();
        self.selected = pick_source(self.selected.as_deref(), &ids, snapshot.system_current.as_deref());

        if self.fancy() && song(self) != was && !was.0.is_empty() {
            self.song_was = was;
            self.song_in = Spring::new(0.0);
            self.song_in.set_target(100.0, spring::MOVE);
            self.start_animation();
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
        // New-song pop-up on the closed notch (not for the song already playing at launch, nor
        // in the top bar, where it would hang over the window below).
        let now = self.current().filter(|s| s.status == Status::Playing).map(|s| format!("{}\n{}\n{}", s.id, s.title, s.artist));
        if announce(&mut self.last_song, now) && self.media_seen && !self.in_bar() && self.prefs.has(Part::Song) {
            self.show_hud(Hud::Track);
        }
        self.media_seen = true;
        self.update_lyrics();
        self.update_ticker();
        if !same || self.selected != shown {
            let _ = self.render();
        }
    }

    /// The shown song's key for lyrics (None while lyrics are off or nothing is loaded).
    fn lyrics_song(&self) -> Option<String> {
        let s = self.current().filter(|s| self.prefs.lyrics && s.status != Status::Stopped && !(s.held && s.duration <= 0.0))?;
        Some(format!("{}
{}
{}", s.id, s.title, s.artist))
    }

    /// A new song (or lyrics turned on/off): forget the old lines and ask for the new ones; ask
    /// again if the song turns out to have another length.
    pub(crate) unsafe fn update_lyrics(&mut self) {
        if self.rests {
            return; // `update_rest` comes back to it
        }
        let song = self.lyrics_song();
        if song != self.lyrics_asked {
            self.lyrics = None;
            self.lyric_layouts.get_mut().clear();
            self.lyrics_asked = song.clone();
            (self.lyrics_len, self.lyrics_tries, self.lyrics_since) = (None, 0, Instant::now());
            self.resize_music();
        }
        let (Some(key), Some(s)) = (song, self.current()) else { return };
        if ask_lyrics(self.lyrics_len, self.lyrics_tries, s.duration, self.lyrics_since.elapsed()) {
            let duration = s.duration;
            lyrics::fetch(self.hwnd, key, s.title.clone(), s.artist.clone(), s.album.clone(), duration);
            (self.lyrics_len, self.lyrics_tries) = (Some(duration), self.lyrics_tries + 1);
        }
    }

    /// LRCLIB answered: keep the lines if they're for the song shown, at the length last asked.
    pub(crate) unsafe fn on_lyrics(&mut self, reply: lyrics::Reply) {
        if Some(&reply.key) != self.lyrics_asked.as_ref() || self.lyrics_len != Some(reply.duration) {
            return;
        }
        self.lyrics = Some((reply.key, reply.lines));
        self.resize_music();
    }

    /// A player that reports whole seconds: work out where its song really is (songclock.rs).
    fn place_song(&mut self, s: &mut Session) {
        // Just sent somewhere: what it said before that no longer counts (some players take a
        // second or two to report the new place).
        if let Some((_, title, target, at)) = self.sought.as_ref().filter(|(id, ..)| *id == s.id) {
            if *title == s.title && sought_holds(s.said_at, *at, s.sampled_at) {
                let ran = if s.status == Status::Playing { s.sampled_at.saturating_duration_since(*at).as_secs_f64() } else { 0.0 };
                (s.position, s.blend) = (target + ran * s.rate, 0.0);
                return;
            }
            self.sought = None;
        }
        // "0" says nothing about the player's precision: go by what it did before.
        let apple = s.id.contains("AppleMusic");
        // A player that never says where it is: count from when its song came up. One that was
        // playing before we were can be anywhere, so it's held (and gets no lyrics).
        if !apple && s.duration <= 0.0 && s.position <= 0.0 {
            match self.sessions.iter().find(|o| o.id == s.id && o.title == s.title && o.artist == s.artist) {
                Some(old) => (s.position, s.held) = (old.position_at(s.sampled_at), old.held),
                None => s.held = !self.media_seen,
            }
            return;
        }
        let playing = s.status == Status::Playing;
        let age = s.sampled_at.saturating_duration_since(s.said_at).as_secs_f64();
        let second = (s.position - if playing { age * s.rate } else { 0.0 }).round();
        let coarse = match s.coarse {
            Some(whole) if !apple => only_whole(&mut self.whole, &s.id, whole, second),
            Some(whole) => whole,
            None => apple || self.clocks.contains_key(&s.id),
        };
        if !coarse || s.status == Status::Stopped {
            self.clocks.remove(&s.id);
            return;
        }
        s.rate = 1.0; // the clock runs at normal speed
        let said = Said { second, at: s.said_at };
        let ears = Ears { works: apple && self.ear.works(), ..self.ears };
        let key = format!("{}\n{}", s.title, s.artist);
        let old = self.sessions.iter().find(|o| o.id == s.id);
        match self.clocks.get_mut(&s.id).filter(|c| c.key == key) {
            Some(clock) => {
                // Back at 0 from its very end, before the next title arrives: it's rolling on.
                if playing && said.second < 1.0 && old.is_some_and(|o| at_end(clock.position(s.sampled_at), o.duration)) {
                    self.ended = Some(s.sampled_at);
                }
                clock.report(said, playing, s.sampled_at, ears)
            }
            None => {
                // Did the song before play to its end?
                let rolled = old.is_some_and(|o| o.status == Status::Playing && at_end(o.position_at(s.sampled_at), o.duration))
                    || self.ended.take().is_some_and(|t| s.sampled_at.saturating_duration_since(t) < Duration::from_secs(2));
                let lag = if apple { 1.0 } else { 0.0 };
                self.clocks.insert(s.id.clone(), SongClock::new(key, lag, said, playing, s.sampled_at, ears, rolled));
            }
        }
        let shown = old.filter(|o| o.title == s.title).map(|o| o.position_at(s.sampled_at));
        self.follow_clock(s, shown);
    }

    /// Put a session on its clock. A small correction from `shown` glides in (Session::blend); a
    /// jump or a new song doesn't.
    fn follow_clock(&self, s: &mut Session, shown: Option<f64>) {
        let Some(clock) = self.clocks.get(&s.id) else { return };
        let now = Instant::now();
        let position = clock.position(now);
        let position = if s.duration > 0.0 { position.min(s.duration) } else { position };
        let ran = if s.status == Status::Playing && !s.held { now.saturating_duration_since(s.sampled_at).as_secs_f64() } else { 0.0 };
        s.blend = shown.map(|e| e + ran - position).filter(|b| b.abs() < 1.5).unwrap_or(0.0);
        (s.position, s.sampled_at, s.held) = (position, now, clock.waiting());
    }

    /// Apple Music's sound started or stopped (ear.rs).
    pub(crate) unsafe fn on_heard(&mut self, heard: ear::Heard) {
        *(if heard.sound { &mut self.ears.on } else { &mut self.ears.off }) = Some(heard.at);
        let Some(i) = self.sessions.iter().position(|s| s.id.contains("AppleMusic")) else { return };
        let mut s = self.sessions[i].clone();
        let shown = s.position_now();
        let Some(clock) = self.clocks.get_mut(&s.id) else { return };
        if heard.sound { clock.sound(heard.at) } else { clock.silence(heard.at) }
        s.sampled_at = Instant::now();
        self.follow_clock(&mut s, Some(shown));
        self.sessions[i] = s;
        self.redraw();
    }

    /// A song waiting to be heard for too long (its sound is muted, say) runs anyway.
    pub(crate) fn unstick_clocks(&mut self) {
        let now = Instant::now();
        let stuck: Vec<String> = self.sessions.iter().filter(|s| s.held).map(|s| s.id.clone()).collect();
        for id in stuck {
            let Some(clock) = self.clocks.get_mut(&id) else { continue };
            clock.give_up(now, self.ears);
            if !clock.waiting() {
                if let Some(i) = self.sessions.iter().position(|s| s.id == id) {
                    let mut s = self.sessions[i].clone();
                    self.follow_clock(&mut s, None);
                    self.sessions[i] = s;
                }
            }
        }
    }

    /// Listen only while it helps: lyrics on, and Apple Music loaded and playing.
    pub(crate) fn update_ear(&self) {
        self.ear.set_wanted(!self.rests && self.prefs.lyrics && self.sessions.iter().any(|s| s.id.contains("AppleMusic") && s.status == Status::Playing));
    }

    /// The player Settings > Music > Timing is for: the one showing.
    pub(crate) fn nudge_app(&self) -> &str {
        self.current().map_or(settings::NUDGE_APP, |s| &s.app_name)
    }

    /// The row for the song showing: its title, how it's timed, and its buttons.
    pub(crate) fn song_nudge(&self) -> (String, String, [Option<Action>; 2]) {
        match self.current() {
            Some(s) => (s.title.clone(), settings::nudge_text(self.prefs.song_nudge(s)), [Some(Action::SongNudge(-1)), Some(Action::SongNudge(1))]),
            None => ("Play a song first".into(), settings::nudge_text(0), [None, None]),
        }
    }

    /// The song position the lyrics follow: your timing for its player and for the song on top.
    pub(crate) fn lyrics_position(&self, session: &Session) -> f64 {
        session.position_now() + self.prefs.lyrics_shift(session)
    }

    /// Closed-notch karaoke mode is active (Modern look + Settings > Music > Closed notch karaoke).
    pub(crate) fn closed_karaoke(&self) -> bool {
        self.fancy() && self.prefs.has(Part::Karaoke)
    }

    /// The lyric being sung now, for the closed notch: its line, timing context, and how long it
    /// has been up (s, by the song, so the music timer's own redraws are enough to animate it).
    pub(crate) fn closed_lyric(&self) -> Option<ClosedLyric<'_>> {
        let session = self.current().filter(|s| s.status == Status::Playing)?;
        let lines = self.lyric_lines()?;
        let position = self.lyrics_position(session);
        let i = lyrics::line_at(lines, position)?;
        let line = &lines[i];
        if line.is_break() {
            if !self.closed_karaoke() {
                return None;
            }
        } else if line.text.trim().is_empty() && line.words.is_empty() {
            return None;
        }
        let prev = i.checked_sub(1).map(|p| &lines[p]).filter(|l| !l.is_break() && (!l.text.trim().is_empty() || !l.words.is_empty()));
        let next_start = lines.get(i + 1).map(|n| n.start);
        Some(ClosedLyric { line, prev, next_start, position, up_for: position - line.start })
    }

    /// The current song's timed lines, when there are any.
    pub(crate) fn lyric_lines(&self) -> Option<&lyrics::Lines> {
        self.lyrics.as_ref().map(|(_, lines)| lines).filter(|l| !l.is_empty())
    }

    /// Music keeps the notch full size over maximised apps (Settings > Music > Full size during playback).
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

    /// The closed notch is showing a playing song that has synced lyrics.
    pub(crate) fn closed_lyrics_live(&self) -> bool {
        !self.hovered
            && self.fancy()
            && self.music
            && !self.ai_shown_closed()
            && !self.prefs.edge.sideways()
            && self.lyric_lines().is_some()
            && self.current().is_some_and(|s| s.status == Status::Playing)
    }

    /// Closed-notch karaoke active: tick at 64 fps for smooth word glow, lift, and horizontal scroll.
    pub(crate) fn closed_karaoke_fast(&self) -> bool {
        self.closed_lyrics_live() && self.closed_karaoke()
    }

    /// Lyrics came or went: the Music page's height changes if it's open.
    unsafe fn resize_music(&mut self) {
        if self.hovered && self.page_kind() == Page::Music {
            self.set_expanded(true);
        } else if !self.hovered {
            self.set_expanded(false); // the closed notch widens for the lyrics
        }
        self.update_ticker();
        self.redraw();
    }

    /// Redraw on a timer while music plays: waveform when closed, progress bar when open.
    pub(crate) unsafe fn update_ticker(&mut self) {
        let playing = self.current().is_some_and(|s| s.status == Status::Playing) && !self.rests;
        self.unstick_clocks();
        // Paused music stays on the closed notch for Settings > Music > Hide when paused's time, then the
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
        self.update_theme();
        if self.music_mix.target != mix {
            self.music_mix.set_target(mix, spring::ROW);
            self.start_animation();
        }
        // 32 fps while music plays: the waveform is visible closed and on the Music page
        // (the progress bar rides along).
        // ~64 fps while lyrics move on screen: Windows timers fire on a 15.6 ms grid, so 15 ms
        // ticks evenly, and so does 30 (33 ms alternates 31/47 ms and looks jagged). Not the screen-refresh
        // loop: on a 170 Hz screen that drew 170 frames a second for ~60% of a core.
        // An open page with nothing of the song on it would only be drawn the same again.
        let still = self.hovered && !self.in_settings && match self.page_kind() {
            Page::Music => false,
            Page::Home => self.staged(),
            _ => true,
        };
        // Nor has a closed notch without the waveform, unless there's a line being sung.
        let still = still || !self.hovered && !self.prefs.has(Part::Wave) && !self.closed_lyrics_live();
        let ms = if !playing || still { 0 } else if self.lyrics_live() || self.closed_karaoke_fast() { LYRICS_TICK_MS } else { WAVE_TICK_MS };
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

/// A song `position` seconds in is about to end, so the next one follows on from it.
pub(crate) fn at_end(position: f64, duration: f64) -> bool {
    duration > 0.0 && duration - position < 2.5
}

/// A jump asked for at `at` still stands at `now`: the player hasn't spoken since (`said`), and
/// it hasn't been silent so long that it must have ignored us.
pub(crate) fn sought_holds(said: Instant, at: Instant, now: Instant) -> bool {
    said <= at && now.saturating_duration_since(at) < Duration::from_secs(4)
}

/// Ask for lyrics now? `asked`: the length last asked with (None: not asked yet). `known`: the
/// song's length as the player says now. Titles can come before their length, or with the last
/// song's or an ad's, and the length is what tells a song's versions apart.
pub(crate) fn ask_lyrics(asked: Option<f64>, tries: u8, known: f64, waited: Duration) -> bool {
    match asked {
        None => known > 0.0 || waited >= Duration::from_secs(2), // some players never say it
        Some(length) => known > 0.0 && (known - length).abs() > 2.0 && tries < 5, // a live stream only gets longer
    }
}

/// Does this player report whole seconds only? One whole second proves nothing (an exact player
/// can be at 30.000), two different ones do, until it ever gives a fraction (kept as None).
pub(crate) fn only_whole(seen: &mut HashMap<String, Option<f64>>, id: &str, whole: bool, second: f64) -> bool {
    if !whole {
        seen.insert(id.to_string(), None);
        return false;
    }
    seen.entry(id.to_string()).or_insert(Some(second)).is_some_and(|first| first != second)
}

#[cfg(test)]
#[path = "tests/music.rs"]
mod tests;
