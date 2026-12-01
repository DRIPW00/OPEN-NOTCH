//! Volume keys, caught before Windows sees them, so the notch's slider replaces Windows' own
//! volume pop-up (Settings > General > Replace Windows pop-ups).
//!
//! A low-level keyboard hook on a small thread of its own (not the UI thread, which waits on
//! each screen refresh while animating: keys pressed anywhere would wait with it, and Windows
//! drops a hook that answers too slowly). It only checks the key and posts a message to the
//! notch, so typing never slows. Every other key goes on untouched. While the switch is off
//! the volume keys go to Windows; while a full-screen app (a game, a video) is in front the
//! hook is removed altogether, so games run with no keyboard hook from us.
//!
//! It also tells the notch when Caps Lock is released (for its On/Off pop-up); that key is
//! never swallowed.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_CAPITAL, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Posted to the notch for a volume key press (WPARAM = VolumeKey as usize).
pub const WM_VOLUME_KEY: u32 = WM_APP + 15;
/// Posted to the notch when Caps Lock is released (its new state is set by then).
pub const WM_CAPS_KEY: u32 = WM_APP + 16;

/// Take the volume keys right now (switch on and the notch showing).
static TAKE: AtomicBool = AtomicBool::new(false);
static NOTCH: AtomicIsize = AtomicIsize::new(0);
/// The hook should be in place (false while a full-screen app is in front).
static ATTACH: AtomicBool = AtomicBool::new(true);
/// The hook thread's id, for nudging it when ATTACH changes (0 until it has started).
static THREAD: AtomicU32 = AtomicU32::new(0);
/// Posted to the hook thread: re-read ATTACH.
const WM_KEYS_ATTACH: u32 = WM_APP + 1;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VolumeKey {
    Up,
    Down,
    Mute,
}

impl VolumeKey {
    pub fn from_wparam(w: usize) -> Option<VolumeKey> {
        [VolumeKey::Up, VolumeKey::Down, VolumeKey::Mute].get(w).copied()
    }
}

/// The volume key a virtual-key code is, if any.
pub(crate) fn volume_key(vk: u32) -> Option<VolumeKey> {
    match VIRTUAL_KEY(vk as u16) {
        VK_VOLUME_UP => Some(VolumeKey::Up),
        VK_VOLUME_DOWN => Some(VolumeKey::Down),
        VK_VOLUME_MUTE => Some(VolumeKey::Mute),
        _ => None,
    }
}

/// One key press from `volume` (0–1): Windows' own 2% step, kept on its 2% grid.
pub(crate) fn step(volume: f32, up: bool) -> f32 {
    let notch = (volume.clamp(0.0, 1.0) * 50.0).round() + if up { 1.0 } else { -1.0 };
    notch.clamp(0.0, 50.0) / 50.0
}

/// Start the hook thread for `notch` (call once).
pub fn start(notch: HWND) {
    NOTCH.store(notch.0 as isize, Ordering::SeqCst);
    std::thread::spawn(|| unsafe { run() });
}

/// Put the hook in place, or remove it (a full-screen app is in front).
pub fn attach(on: bool) {
    if ATTACH.swap(on, Ordering::SeqCst) != on {
        // SAFETY: plain message post; if the thread hasn't started yet it reads ATTACH itself.
        unsafe {
            let _ = PostThreadMessageW(THREAD.load(Ordering::SeqCst), WM_KEYS_ATTACH, WPARAM(0), LPARAM(0));
        }
    }
}

/// The hook thread: hooks and unhooks as ATTACH says, and runs the message loop Windows
/// calls the hook from.
unsafe fn run() {
    let mut msg = MSG::default();
    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // make the queue before posting can reach it
    THREAD.store(GetCurrentThreadId(), Ordering::SeqCst);
    let module = GetModuleHandleW(None).ok();
    let mut hook: Option<HHOOK> = None;
    loop {
        // Read after THREAD is set: a change made before that is picked up here.
        match (ATTACH.load(Ordering::SeqCst), hook) {
            (true, None) => hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module.map(Into::into), 0).ok(),
            (false, Some(h)) => {
                let _ = UnhookWindowsHookEx(h);
                hook = None;
            }
            _ => {}
        }
        if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
            break;
        }
    }
}

/// Take the keys (switch on, notch showing) or let Windows have them.
pub fn set_active(on: bool) {
    TAKE.store(on, Ordering::SeqCst);
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let event = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if event.vkCode == VK_CAPITAL.0 as u32 && matches!(wparam.0 as u32, WM_KEYUP | WM_SYSKEYUP) {
            let notch = HWND(NOTCH.load(Ordering::SeqCst) as *mut _);
            let _ = PostMessageW(Some(notch), WM_CAPS_KEY, WPARAM(0), LPARAM(0));
        }
    }
    if code == HC_ACTION as i32 && TAKE.load(Ordering::SeqCst) {
        let event = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if let Some(key) = volume_key(event.vkCode) {
            if matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
                let notch = HWND(NOTCH.load(Ordering::SeqCst) as *mut _);
                let _ = PostMessageW(Some(notch), WM_VOLUME_KEY, WPARAM(key as usize), LPARAM(0));
            }
            return LRESULT(1); // Windows never sees it, so it shows no pop-up
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

#[cfg(test)]
#[path = "tests/keys.rs"]
mod tests;
