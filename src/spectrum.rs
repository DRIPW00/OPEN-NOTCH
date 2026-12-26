//! What the PC's sound is made of right now, bass to treble, for the new look's waveform. A
//! thread listens to what's going to the default output and keeps six numbers: how loud each
//! part of the range is. The sound itself is never kept. It runs only while something draws
//! the waveform, and stops a second after.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

pub(crate) const BANDS: usize = 6;
/// The middle of each part, Hz: kick, bass, body, voice, bite, air.
const CENTRES: [f32; BANDS] = [65.0, 160.0, 420.0, 1100.0, 3000.0, 8000.0];
/// Quieter than this is nothing (it isn't stretched to fill a bar).
const FLOOR: f32 = 0.0015;
const EVERY: Duration = Duration::from_millis(10);
/// Nobody asked for this long: stop listening.
const IDLE: Duration = Duration::from_secs(1);
/// Couldn't listen (an exclusive or unusual output): try again after this.
const RETRY: Duration = Duration::from_secs(5);
/// Older than this, the numbers say nothing about now.
const FRESH: Duration = Duration::from_millis(250);

/// One number for each part of the range; two more fill it up to what the processor takes at once.
type Eight = [f32; 8];

/// Lets each part of the range through (standard band-pass biquads), all of them side by side.
struct Bands {
    b0: Eight,
    a1: Eight,
    a2: Eight,
    z1: Eight,
    z2: Eight,
}

impl Bands {
    fn new(rate: f32) -> Bands {
        let mut b = Bands { b0: [0.0; 8], a1: [0.0; 8], a2: [0.0; 8], z1: [0.0; 8], z2: [0.0; 8] };
        for (i, centre) in CENTRES.into_iter().enumerate() {
            let w = std::f32::consts::TAU * centre.min(rate * 0.45) / rate;
            let alpha = w.sin() / 2.0; // Q = 1: about an octave and a half wide
            let a0 = 1.0 + alpha;
            (b.b0[i], b.a1[i], b.a2[i]) = (alpha / a0, -2.0 * w.cos() / a0, (1.0 - alpha) / a0);
        }
        b
    }

    /// The strength of each part in `sound`: its squares added up.
    fn run(&mut self, sound: &[f32]) -> Eight {
        let (b0, a1, a2) = (self.b0, self.a1, self.a2);
        let (mut z1, mut z2, mut power) = (self.z1, self.z2, [0.0f32; 8]);
        for &x in sound {
            for i in 0..8 {
                let y = b0[i] * x + z1[i];
                z1[i] = z2[i] - a1[i] * y;
                z2[i] = -b0[i] * x - a2[i] * y;
                power[i] += y * y;
            }
        }
        (self.z1, self.z2) = (z1, z2);
        power
    }
}

pub(crate) struct Analyser {
    bands: Bands,
    /// The loudest each part has been lately: quiet songs and thin treble still fill a bar.
    tops: [f32; BANDS],
    rate: f32,
}

impl Analyser {
    pub(crate) fn new(rate: f32) -> Analyser {
        Analyser { bands: Bands::new(rate), tops: [0.02; BANDS], rate }
    }

    /// The next stretch of sound (one channel): each part's level, 0–1.
    pub(crate) fn feed(&mut self, sound: &[f32]) -> [f32; BANDS] {
        if sound.is_empty() {
            return [0.0; BANDS];
        }
        let secs = sound.len() as f32 / self.rate;
        let all = self.bands.run(sound);
        std::array::from_fn(|i| {
            let power = all[i];
            // Filters run on into denormals in silence, which are slow: start clean.
            if power < 1e-20 {
                (self.bands.z1[i], self.bands.z2[i]) = (0.0, 0.0);
            }
            let loud = (power / sound.len() as f32).sqrt();
            self.tops[i] = (self.tops[i] * (1.0 - 0.15 * secs).max(0.0)).max(loud).max(FLOOR);
            if loud < FLOOR { 0.0 } else { (loud / self.tops[i]).powf(1.4) }
        })
    }
}

/// How loud each part is, the loudest single moment, and when that was.
type Shared = Arc<Mutex<([f32; BANDS], f32, Option<Instant>)>>;

pub(crate) struct Spectrum {
    levels: Shared,
    asked: Arc<Mutex<Instant>>,
    running: Arc<AtomicBool>,
    /// The default output changed: listen to the new one.
    moved: Arc<AtomicBool>,
    wake: Sender<()>,
}

impl Spectrum {
    pub(crate) fn start() -> Spectrum {
        let (wake, wakeup) = channel();
        let it = Spectrum { levels: Default::default(), asked: Arc::new(Mutex::new(Instant::now())), running: Default::default(), moved: Default::default(), wake };
        let (levels, asked, running, moved) = (it.levels.clone(), it.asked.clone(), it.running.clone(), it.moved.clone());
        let _ = std::thread::Builder::new().name("spectrum".into()).spawn(move || run(levels, asked, running, moved, wakeup));
        it
    }

    /// Each part's level right now and the peak of it all, or None if it can't be heard. Asking keeps
    /// it listening.
    pub(crate) fn read(&self) -> Option<([f32; BANDS], f32)> {
        if let Ok(mut asked) = self.asked.lock() {
            *asked = Instant::now();
        }
        if !self.running.swap(true, Ordering::SeqCst) {
            let _ = self.wake.send(());
        }
        let (levels, peak, at) = *self.levels.lock().ok()?;
        at.filter(|at| at.elapsed() < FRESH).map(|_| (levels, peak))
    }

    pub(crate) fn rebind(&self) {
        self.moved.store(true, Ordering::SeqCst);
    }
}

fn run(levels: Shared, asked: Arc<Mutex<Instant>>, running: Arc<AtomicBool>, moved: Arc<AtomicBool>, wakeup: Receiver<()>) {
    // SAFETY: COM on this thread only; listen() keeps its objects to itself.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let wanted = || asked.lock().is_ok_and(|a| a.elapsed() < IDLE);
    while wakeup.recv().is_ok() {
        while wanted() {
            moved.store(false, Ordering::SeqCst);
            // SAFETY: as above.
            let ended = unsafe { listen(&levels, &|| wanted() && !moved.load(Ordering::SeqCst)) };
            if ended.is_err() {
                let until = Instant::now() + RETRY;
                while wanted() && Instant::now() < until && !moved.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
        running.store(false, Ordering::SeqCst);
    }
}

/// Listen to the default output while `on`. Err: it can't be, or it went away.
unsafe fn listen(levels: &Shared, on: &dyn Fn() -> bool) -> windows::core::Result<()> {
    let device = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)?.GetDefaultAudioEndpoint(eRender, eConsole)?;
    let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
    let format = client.GetMixFormat()?;
    let (channels, bits, rate) = ((*format).nChannels as usize, (*format).wBitsPerSample, (*format).nSamplesPerSec);
    let begun = client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 1_000_000, 0, format, None);
    CoTaskMemFree(Some(format as *const _));
    begun?;
    // Windows mixes in 32-bit floats; anything else isn't worth supporting here.
    if bits != 32 || channels == 0 {
        return Err(windows::Win32::Foundation::E_NOTIMPL.into());
    }
    let capture: IAudioCaptureClient = client.GetService()?;
    client.Start()?;
    let (mut analyser, mut mono) = (Analyser::new(rate as f32), Vec::new());
    while on() {
        std::thread::sleep(EVERY);
        mono.clear();
        let mut peak = 0.0f32;
        while capture.GetNextPacketSize()? > 0 {
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0u32, 0u32);
            capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                mono.resize(mono.len() + frames as usize, 0.0);
            } else {
                // SAFETY: Windows gave us `frames` frames of `channels` floats until ReleaseBuffer.
                let samples = std::slice::from_raw_parts(data as *const f32, frames as usize * channels);
                peak = samples.iter().fold(peak, |p, x| p.max(x.abs()));
                mono.extend(samples.chunks_exact(channels).map(|f| f.iter().sum::<f32>() / channels as f32));
            }
            capture.ReleaseBuffer(frames)?;
        }
        if !mono.is_empty() {
            let now = analyser.feed(&mono);
            if let Ok(mut l) = levels.lock() {
                *l = (now, peak, Some(Instant::now()));
            }
        }
    }
    client.Stop()
}

#[cfg(test)]
#[path = "tests/spectrum.rs"]
mod tests;
