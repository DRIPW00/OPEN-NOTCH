//! How the PC's sound moves the new look: the beat (Windows' own peak meter for the default
//! output) and the waveform's bars, each following its own part of the sound (spectrum.rs).
//! Only read for frames that draw them; nothing is recorded.

use super::*;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

/// Readings kept: each bar shows a slightly older one, so a beat travels along the bars.
const KEEP: usize = 24;
/// Time between readings, s.
const EVERY_S: f32 = 0.014;
/// Silent this long while a song plays (casting, exclusive output): use the drawn motion.
const SILENT_S: f32 = 1.5;

pub(crate) struct Meter {
    info: Option<IAudioMeterInformation>,
    tried: bool,
    levels: [f32; KEEP],
    /// The loudest lately: quiet songs still fill the bars.
    top: f32,
    last: Instant,
    heard: Instant,
    spectrum: spectrum::Spectrum,
    /// Each part of the sound as its bar shows it: height, and how fast it's falling.
    bars: [(f32, f32); WAVE_BARS],
    /// The bars show the parts; false: they can't be heard, so they show the loudness.
    parts: bool,
}

/// A bar on its way to `to`: it leaps up and falls like something dropped.
pub(crate) fn drop_bar((shown, speed): (f32, f32), to: f32, dt: f32) -> (f32, f32) {
    if to >= shown {
        return (shown + (to - shown) * (1.0 - (-dt / 0.018).exp()), 0.0);
    }
    let speed = speed + 9.0 * dt;
    ((shown - speed * dt).max(to), speed)
}

/// The next shown level: jumps up with a beat, falls back gently. `raw` against the loudest
/// lately (`top`), returned updated.
pub(crate) fn next_level(shown: f32, raw: f32, top: f32, dt: f32) -> (f32, f32) {
    let top = (top * (1.0 - 0.12 * dt)).max(raw).max(0.02);
    let level = (raw / top).clamp(0.0, 1.0).powf(1.6);
    let k = if level > shown { 0.7 } else { 1.0 - (-dt / 0.11).exp() };
    (shown + (level - shown) * k, top)
}

impl Meter {
    pub(crate) fn new() -> Meter {
        let long_ago = Instant::now() - Duration::from_secs(60);
        Meter { info: None, tried: false, levels: [0.0; KEEP], top: 0.3, last: Instant::now(), heard: long_ago, spectrum: spectrum::Spectrum::start(), bars: [(0.0, 0.0); WAVE_BARS], parts: false }
    }

    /// The default output changed: find its meter again.
    pub(crate) fn rebind(&mut self) {
        self.info = None;
        self.tried = false;
        self.spectrum.rebind();
    }

    fn read(&mut self) {
        let dt = self.last.elapsed().as_secs_f32();
        if dt < EVERY_S {
            return;
        }
        self.last = Instant::now();
        let parts = self.spectrum.read();
        // Without hearing the sound itself: Windows' own meter, which takes 0.2 ms to ask.
        if parts.is_none() && !self.tried {
            self.tried = true;
            // SAFETY: plain COM calls on the UI thread, which has COM set up (run()).
            self.info = unsafe {
                CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
                    .and_then(|d| d.GetDefaultAudioEndpoint(eRender, eConsole))
                    .and_then(|d| d.Activate(CLSCTX_ALL, None))
                    .ok()
            };
        }
        let raw = parts.map(|p| p.1).or_else(|| unsafe { self.info.as_ref()?.GetPeakValue().ok() }).unwrap_or(0.0);
        if raw > 0.0005 {
            self.heard = Instant::now();
        }
        let (level, top) = next_level(self.levels[0], raw, self.top, dt.min(0.1));
        self.levels.rotate_right(1);
        self.levels[0] = level;
        self.top = top;
        self.parts = parts.is_some();
        for (bar, to) in self.bars.iter_mut().zip(parts.unwrap_or_default().0) {
            *bar = drop_bar(*bar, to, dt.min(0.1));
        }
    }

    fn live(&self) -> bool {
        self.heard.elapsed().as_secs_f32() < SILENT_S
    }
}

impl App {
    fn hears(&self) -> bool {
        self.fancy() && self.current().is_some_and(|s| s.status == Status::Playing) && {
            let mut meter = self.meter.borrow_mut();
            meter.read();
            meter.live()
        }
    }

    /// The beat, 0–1: how loud it is right now (0 in Classic, while paused or silent).
    pub(crate) fn beat(&self) -> f32 {
        if self.hears() { self.meter.borrow().levels[0] } else { 0.0 }
    }

    /// Waveform bar `i` from the real sound, 0–1; None: draw the invented motion instead.
    pub(crate) fn heard_bar(&self, i: usize) -> Option<f32> {
        const ENVELOPE: [f32; WAVE_BARS] = [0.55, 0.8, 1.0, 0.92, 0.72, 0.5];
        // From the middle out: the centre bars show now, the outer ones a moment ago.
        const AGO: [usize; WAVE_BARS] = [7, 4, 0, 1, 5, 9];
        // Bass in the middle, treble at the ends.
        const PART: [usize; WAVE_BARS] = [4, 2, 0, 1, 3, 5];
        if !self.hears() {
            return None;
        }
        let meter = self.meter.borrow();
        if meter.parts {
            return Some(0.1 + 0.9 * meter.bars[PART[i]].0);
        }
        drop(meter);
        Some((0.14 + 0.86 * ENVELOPE[i] * self.meter.borrow().levels[AGO[i]]).min(1.0))
    }
}

#[cfg(test)]
#[path = "tests/meter.rs"]
mod tests;
