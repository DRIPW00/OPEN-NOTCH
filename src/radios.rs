//! Turning Wi-Fi and Bluetooth on and off, through Windows' radio controls (the same switches
//! as in Quick Settings). Windows tells us when either changes, wherever it was changed, and when
//! an adapter is plugged in or out.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Foundation::TypedEventHandler;
use windows::Win32::Foundation::*;
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted to the notch window when a radio turns on or off.
pub const WM_RADIO_UPDATE: u32 = WM_APP + 10;

/// Windows takes a moment to set up an adapter that was just plugged in.
const SETTLE: Duration = Duration::from_secs(1);

/// None = this PC has no such radio.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct State {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
}

enum Command {
    /// (Bluetooth, on)
    Set(bool, bool),
    /// One was turned on or off.
    Read,
    /// An adapter may have come or gone.
    Look,
}

pub struct Radios {
    state: Arc<Mutex<State>>,
    commands: Sender<Command>,
    /// A `Look` is on its way: Windows reports one adapter many times over.
    looking: Arc<AtomicBool>,
}

impl Radios {
    pub fn start(notify: HWND) -> Radios {
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, rx) = channel();
        let (looking, notify) = (Arc::new(AtomicBool::new(false)), notify.0 as isize);
        let (shared, told, sought) = (state.clone(), tx.clone(), looking.clone());
        let _ = std::thread::Builder::new().name("radios".into()).spawn(move || unsafe { run(shared, rx, told, sought, notify) });
        Radios { state, commands: tx, looking }
    }

    pub fn state(&self) -> State {
        self.state.lock().map(|s| *s).unwrap_or_default()
    }

    /// Something was plugged in or out.
    pub fn look(&self) {
        if !self.looking.swap(true, Ordering::SeqCst) {
            let _ = self.commands.send(Command::Look);
        }
    }

    /// Turn Wi-Fi (`bluetooth` = false) or Bluetooth on or off.
    pub fn set(&self, bluetooth: bool, on: bool) {
        if let Ok(mut s) = self.state.lock() {
            // Show the new position straight away; Windows confirms a moment later.
            let slot = if bluetooth { &mut s.bluetooth } else { &mut s.wifi };
            if slot.is_some() {
                *slot = Some(on);
            }
        }
        let _ = self.commands.send(Command::Set(bluetooth, on));
    }
}

/// A radio, whether it's Bluetooth's, and what to stop listening to it with.
type Found = (Radio, bool, Option<i64>);

/// Read the radios again. `tell`: also when nothing changed.
fn read(radios: &[Found], state: &Mutex<State>, notify: isize, tell: bool) {
    let on = |bt: bool| {
        let mine: Vec<&Radio> = radios.iter().filter(|r| r.1 == bt).map(|r| &r.0).collect();
        (!mine.is_empty()).then(|| mine.iter().any(|r| r.State().is_ok_and(|s| s == RadioState::On)))
    };
    let now = State { wifi: on(false), bluetooth: on(true) };
    let changed = state.lock().is_ok_and(|mut s| std::mem::replace(&mut *s, now) != now);
    if changed || tell {
        unsafe {
            let _ = PostMessageW(Some(HWND(notify as *mut _)), WM_RADIO_UPDATE, WPARAM(0), LPARAM(0));
        }
    }
}

/// The Wi-Fi and Bluetooth radios, each telling `told` when it's turned on or off.
fn find(told: &Sender<Command>) -> Option<Vec<Found>> {
    let list = Radio::GetRadiosAsync().and_then(|op| op.join()).ok()?;
    let ours = list.into_iter().filter_map(|radio| match radio.Kind() {
        Ok(RadioKind::WiFi) => Some((radio, false)),
        Ok(RadioKind::Bluetooth) => Some((radio, true)),
        _ => None,
    });
    Some(ours
        .map(|(radio, bt)| {
            let told = told.clone();
            let token = radio.StateChanged(&TypedEventHandler::new(move |_, _| {
                let _ = told.send(Command::Read);
                Ok(())
            }));
            (radio, bt, token.ok())
        })
        .collect())
}

unsafe fn run(state: Arc<Mutex<State>>, commands: Receiver<Command>, told: Sender<Command>, looking: Arc<AtomicBool>, notify: isize) {
    let _ = RoInitialize(RO_INIT_MULTITHREADED);
    let _ = Radio::RequestAccessAsync().and_then(|op| op.join());
    let mut radios = crate::retry::until_ready(|| find(&told));
    read(&radios, &state, notify, true);
    while let Ok(command) = commands.recv() {
        match command {
            Command::Read => read(&radios, &state, notify, true),
            Command::Set(bluetooth, on) => {
                let target = if on { RadioState::On } else { RadioState::Off };
                for (radio, ..) in radios.iter().filter(|r| r.1 == bluetooth) {
                    let _ = radio.SetStateAsync(target).and_then(|op| op.join());
                }
                read(&radios, &state, notify, true);
            }
            Command::Look => {
                std::thread::sleep(SETTLE);
                looking.store(false, Ordering::SeqCst); // what comes from here on is news again
                let now = crate::retry::until_ready(|| find(&told));
                for (radio, _, token) in std::mem::replace(&mut radios, now) {
                    let _ = token.map(|t| radio.RemoveStateChanged(t));
                }
                read(&radios, &state, notify, false);
            }
        }
    }
}
