//! Volume keys, caught before Windows sees them, so the notch's slider replaces Windows' own
//! volume pop-up (Settings > General > Replace Windows pop-ups).
//!
//! A low-level keyboard hook on the UI thread. It only checks the key and posts a message to
//! the notch: no work in the hook, so typing never slows. Every other key goes on untouched.
//! While the switch is off, or a full-screen app hides the notch, the keys go to Windows.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};

use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{VIRTUAL_KEY, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Posted to the notch for a volume key press (WPARAM = VolumeKey as usize).
pub const WM_VOLUME_KEY: u32 = WM_APP + 15;

/// Take the volume keys right now (switch on and the notch showing).
static TAKE: AtomicBool = AtomicBool::new(false);
static NOTCH: AtomicIsize = AtomicIsize::new(0);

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

/// Start catching the volume keys for `notch` (call once, from the UI thread).
pub unsafe fn install(notch: HWND) -> Option<HHOOK> {
    NOTCH.store(notch.0 as isize, Ordering::SeqCst);
    let module = GetModuleHandleW(None).ok()?;
    SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), Some(module.into()), 0).ok()
}

/// Take the keys (switch on, notch showing) or let Windows have them.
pub fn set_active(on: bool) {
    TAKE.store(on, Ordering::SeqCst);
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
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
