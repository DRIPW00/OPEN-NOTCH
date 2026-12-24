//! Hears when Apple Music starts and stops, for the lyrics: its reports are up to two seconds
//! behind its sound (songclock.rs). It reads one number, the volume meter Windows keeps for
//! that app; nothing is recorded. One thread, asleep unless lyrics are on and Apple Music is
//! the player.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::core::Interface;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted with LPARAM = Box<Heard> (take it back with `Box::from_raw`).
pub const WM_HEARD: u32 = WM_APP + 20;

/// Sound began, or stopped, at `at`.
pub struct Heard {
    pub sound: bool,
    pub at: Instant,
}

/// The processes Apple Music plays from.
const PLAYERS: [&str; 2] = ["amplibraryagent.exe", "applemusic.exe"];
const EVERY: Duration = Duration::from_millis(6);
/// New songs can open new audio sessions: look for them this often.
const LOOK: Duration = Duration::from_millis(400);
const LINGER: Duration = Duration::from_secs(1);
/// Quieter than this is silence; it counts as a stop after GAP.
const QUIET: f32 = 1e-5;
const GAP: Duration = Duration::from_millis(30);

pub struct Ear {
    wanted: Arc<AtomicBool>,
    /// It has found Apple Music's sound and heard something from it.
    works: Arc<AtomicBool>,
    wake: Sender<()>,
}

/// Turns meter readings into starts and stops.
pub(crate) struct Edges {
    sounding: bool,
    last_loud: Instant,
}

impl Edges {
    pub(crate) fn new(now: Instant) -> Edges {
        Edges { sounding: false, last_loud: now }
    }

    /// A reading at `now`: what it means, if anything.
    pub(crate) fn read(&mut self, level: f32, now: Instant) -> Option<Heard> {
        if level > QUIET {
            self.last_loud = now;
            return (!std::mem::replace(&mut self.sounding, true)).then_some(Heard { sound: true, at: now });
        }
        if self.sounding && now.duration_since(self.last_loud) >= GAP {
            self.sounding = false;
            return Some(Heard { sound: false, at: self.last_loud });
        }
        None
    }
}

impl Ear {
    pub fn start(notify: HWND) -> Ear {
        let (wanted, works) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (wake, wakeup) = channel();
        let (w, k, notify) = (wanted.clone(), works.clone(), notify.0 as isize);
        let _ = std::thread::Builder::new().name("ear".into()).spawn(move || unsafe { run(w, k, wakeup, notify) });
        Ear { wanted, works, wake }
    }

    pub fn set_wanted(&self, wanted: bool) {
        if self.wanted.swap(wanted, Ordering::SeqCst) != wanted && wanted {
            let _ = self.wake.send(());
        }
    }

    pub fn works(&self) -> bool {
        self.works.load(Ordering::SeqCst)
    }
}

unsafe fn run(wanted: Arc<AtomicBool>, works: Arc<AtomicBool>, wakeup: Receiver<()>, notify: isize) {
    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    loop {
        if !wanted.load(Ordering::SeqCst) {
            if wakeup.recv().is_err() {
                return;
            }
            continue;
        }
        let mut edges = Edges::new(Instant::now());
        let (mut meters, mut looked) = (meters(), Instant::now());
        // Paused: stay a moment longer, to hear exactly where the sound stops.
        let mut asked = Instant::now();
        while wanted.load(Ordering::SeqCst) || (edges.sounding && asked.elapsed() < LINGER) {
            let now = Instant::now();
            if wanted.load(Ordering::SeqCst) {
                asked = now;
            }
            if looked.elapsed() > LOOK {
                (meters, looked) = (self::meters(), now);
            }
            let level = meters.iter().filter_map(|m| m.GetPeakValue().ok()).fold(0.0, f32::max);
            if level > QUIET {
                works.store(true, Ordering::SeqCst);
            }
            if let Some(heard) = edges.read(level, now) {
                let boxed = Box::into_raw(Box::new(heard));
                if PostMessageW(Some(HWND(notify as *mut _)), WM_HEARD, WPARAM(0), LPARAM(boxed as isize)).is_err() {
                    drop(Box::from_raw(boxed));
                }
            }
            std::thread::sleep(EVERY);
        }
    }
}

/// The volume meters of Apple Music's audio sessions on the default output.
unsafe fn meters() -> Vec<IAudioMeterInformation> {
    let sessions = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
        .and_then(|d| d.GetDefaultAudioEndpoint(eRender, eConsole))
        .and_then(|d| d.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None))
        .and_then(|m| m.GetSessionEnumerator());
    let Ok(sessions) = sessions else { return Vec::new() };
    (0..sessions.GetCount().unwrap_or(0))
        .filter_map(|i| {
            let control: IAudioSessionControl2 = sessions.GetSession(i).ok()?.cast().ok()?;
            let exe = crate::privacy::exe_of(control.GetProcessId().ok()?)?;
            PLAYERS.contains(&exe.as_str()).then(|| control.cast().ok())?
        })
        .collect()
}

#[cfg(test)]
#[path = "tests/ear.rs"]
mod tests;
