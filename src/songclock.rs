//! Where a song really is, for players that only report whole seconds (Apple Music).
//!
//! Measured on 24 Dec 2026 by recording Apple Music's sound beside its reports (six songs):
//! - Playing normally it reports the second *before* the one it's in: at a report of 12 the
//!   song is somewhere from 13 to 14. The reports come 1.026 s apart, so each allows a slightly
//!   different second, and what they all allow narrows to nothing as the song plays.
//! - After a jump the song is at exactly the chosen second when its sound comes back.
//! - After a pause it goes on exactly where the sound stopped.
//! - A new song starts at its first sound, less whatever silence it opens with (0 to 0.8 s);
//!   rolling on from the song before, it starts as that one ends.
//!
//! So the clock runs on what's heard (ear.rs) and is narrowed by the reports. Without the ear
//! (muted, say) the reports alone still get there, only slower.

use std::time::{Duration, Instant};

/// Reports disagreeing with the clock by up to this much nudge it, just enough to agree; by
/// more, they win.
const JITTER: f64 = 0.6;
/// A new song opens with up to this much silence; until reports say more, count on SILENCE.
const OPENING: f64 = 0.8;
const SILENCE: f64 = 0.27;
/// Doubt about a song that rolled on from the one before.
const ROLLED: f64 = 0.1;
/// Reports this far apart are its steady ticks (s). Others come from events and say nothing.
const TICK: std::ops::Range<f64> = 0.93..1.13;
/// A jump's gap in the sound lasts about this long; without one heard after MISSED, it was too
/// short to hear.
const GAP: f64 = 0.12;
const MISSED: f64 = 0.35;
/// Sound stopping or starting this close to a pause, resume or jump belongs to it.
const NEAR: f64 = 0.7;

/// One report: the whole second, and when the player said it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Said {
    pub second: f64,
    pub at: Instant,
}

/// What the ear last heard. The player's reports can arrive before or after the sound they're
/// about, so both orders count.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Ears {
    pub works: bool,
    pub on: Option<Instant>,
    pub off: Option<Instant>,
}

impl Ears {
    fn sounding(&self) -> bool {
        self.on.is_some() && self.on > self.off
    }

    /// The sound that a report known at `now` is about, if it came before the report did.
    fn just_began(&self, now: Instant) -> Option<Instant> {
        self.on.filter(|&on| self.sounding() && between(on, now) < NEAR)
    }
}

/// Why the clock stands still until the next sound.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Wait {
    /// A new song hasn't been heard yet.
    Start,
    /// A jump or a resume: the sound comes back at the position the clock stands at.
    Sound,
}

#[derive(Clone, Debug)]
pub(crate) struct SongClock {
    /// The song this is for.
    pub key: String,
    /// The reports lag by this many whole seconds (Apple Music: 1).
    lag: f64,
    /// The song is somewhere in lo..=hi seconds at the moment `at`.
    lo: f64,
    hi: f64,
    at: Instant,
    playing: bool,
    wait: Option<Wait>,
    last: Said,
    /// Where the next sound within reach starts the clock: a new song, a jump or a resume, and
    /// when it was known.
    land: Option<((f64, f64), Instant)>,
    /// Only the opening silence is unknown so far: no report has narrowed it yet.
    fresh: bool,
}

/// What two ranges agree on. Slightly apart: the newer one's near edge. Far apart: just the
/// newer one.
pub(crate) fn agree(old: (f64, f64), new: (f64, f64)) -> (f64, f64) {
    let (lo, hi) = (old.0.max(new.0), old.1.min(new.1));
    if lo <= hi {
        (lo, hi)
    } else if lo - hi <= JITTER {
        let near = if new.0 > old.1 { new.0 } else { new.1 };
        (near, near)
    } else {
        new
    }
}

/// Seconds from `a` to `b`, negative if `b` came first.
fn between(a: Instant, b: Instant) -> f64 {
    if b >= a { (b - a).as_secs_f64() } else { -(a - b).as_secs_f64() }
}

impl SongClock {
    /// A song came up. `heard`: the ear works, so a song at its start waits for its sound.
    /// `rolled`: the song before just ended, and this one follows on.
    pub(crate) fn new(key: String, lag: f64, said: Said, playing: bool, now: Instant, ears: Ears, rolled: bool) -> SongClock {
        let mut c = SongClock { key, lag, lo: 0.0, hi: OPENING, at: said.at, playing, wait: None, last: said, land: None, fresh: true };
        if said.second >= 1.0 {
            // Joined part way in: a steady tick or the start of playing? Allow for both until
            // the next tick tells.
            (c.lo, c.hi, c.fresh) = (said.second, said.second + lag + 1.0, false);
        } else if rolled {
            (c.hi, c.fresh) = (ROLLED, false);
        } else if ears.works && playing {
            c.land(Wait::Start, now, ears);
        }
        c
    }

    /// The clock stands at the start of a song, a jump or a resume: run it from its sound,
    /// whether that's still to come or was heard already.
    fn land(&mut self, wait: Wait, now: Instant, ears: Ears) {
        self.land = Some(((self.lo, self.hi), now));
        match ears.just_began(now) {
            Some(on) => (self.at, self.wait) = (on, None),
            None => self.wait = Some(wait),
        }
    }

    /// The range at `t`.
    fn range(&self, t: Instant) -> (f64, f64) {
        let ran = if self.playing && self.wait.is_none() { between(self.at, t) } else { 0.0 };
        (self.lo + ran, self.hi + ran)
    }

    fn set(&mut self, range: (f64, f64), at: Instant) {
        (self.lo, self.hi, self.at) = (range.0.max(0.0), range.1.max(0.0), at);
    }

    /// The player said something (or the same again), known at `now`.
    pub(crate) fn report(&mut self, said: Said, playing: bool, now: Instant, ears: Ears) {
        let before = std::mem::replace(&mut self.last, said);
        if playing != self.playing {
            // Paused: where its sound stopped, if that has been heard already.
            let off = ears.off.filter(|&off| !playing && !ears.sounding() && between(off, now) < NEAR);
            let at = off.unwrap_or(now);
            self.set(self.range(at), at);
            (self.playing, self.wait, self.land) = (playing, None, None);
            if playing && ears.works {
                self.land(Wait::Sound, now, ears);
            }
            return;
        }
        let step = between(before.at, said.at);
        if step.abs() < 0.005 && before.second == said.second {
            return;
        }
        let ahead = said.second - before.second;
        if playing && TICK.contains(&step) && (ahead == 1.0 || ahead == 2.0) {
            let window = (said.second + self.lag, said.second + self.lag + 1.0);
            let range = if self.wait.is_some() { window } else { agree(self.range(said.at), window) };
            self.set(range, said.at);
            (self.wait, self.fresh, self.land) = (None, false, None);
        } else if self.wait != Some(Wait::Start) {
            let (lo, hi) = self.range(said.at);
            if said.second > hi + 1.5 || said.second < lo - 3.5 {
                // It jumped.
                self.set((said.second, said.second + 0.02), said.at);
                (self.fresh, self.wait, self.land) = (false, None, None);
                if playing && ears.works {
                    self.land(Wait::Sound, now, ears);
                }
            }
        }
    }

    /// The ear: sound began at `at`.
    pub(crate) fn sound(&mut self, at: Instant) {
        if let Some((range, known)) = self.land.take() {
            if self.wait.take().is_some() || between(known, at) < NEAR {
                self.set(range, at);
            }
        }
    }

    /// The ear: sound stopped at `at`. If the song has just been paused, this is where.
    pub(crate) fn silence(&mut self, at: Instant) {
        if !self.playing && between(at, self.at).abs() < NEAR {
            let off = between(self.at, at);
            self.set((self.lo + off, self.hi + off), at);
        }
    }

    /// Waiting for a sound that isn't coming: run anyway. A jump whose gap was too short to
    /// hear is still sounding, and has been running since it was known.
    pub(crate) fn give_up(&mut self, now: Instant, ears: Ears) {
        let Some((_, known)) = self.land.filter(|_| self.wait.is_some()) else { return };
        let missed = self.wait == Some(Wait::Sound) && ears.sounding();
        if between(known, now) > if missed { MISSED } else { 8.0 } {
            (self.wait, self.land) = (None, None);
            self.at = if missed { known + Duration::from_secs_f64(GAP) } else { now };
        }
    }

    /// The best estimate at `t`.
    pub(crate) fn position(&self, t: Instant) -> f64 {
        let (lo, hi) = self.range(t);
        if self.fresh { lo + SILENCE.min(hi - lo) } else { (lo + hi) / 2.0 }
    }

    /// Standing still until its sound is heard.
    pub(crate) fn waiting(&self) -> bool {
        self.wait.is_some()
    }
}

#[cfg(test)]
#[path = "tests/songclock.rs"]
mod tests;
