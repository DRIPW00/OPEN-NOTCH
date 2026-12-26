//! Freeze watchdog: reports when the notch's window stops answering for a second or more.
//! A thread posts the window a ping every half second (never a second one before the first
//! is answered); the window answers when it gets to it, and how late that was is the stall.
//! Reported to Windows' debug output (DebugView and debuggers show it); nothing goes to disk,
//! so OpenNotch still writes only settings.ini. Stalls of 1.5 s or more are always caught,
//! shorter ones from 1 s often.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::System::Diagnostics::Debug::OutputDebugStringW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted to the notch; LPARAM = GetTickCount64 when sent. Answer with `pong`.
pub const WM_PING: u32 = WM_APP + 19;
const EVERY: Duration = Duration::from_millis(500);
/// Answering this late counts as a stall.
const STALL_MS: u64 = 1000;

/// A ping is out and not answered yet.
static PENDING: AtomicBool = AtomicBool::new(false);

/// Start pinging `notch` (call once). Only in builds for finding out why: nobody else reads it.
pub fn start(notch: HWND) {
    if !cfg!(debug_assertions) {
        return;
    }
    let notch = notch.0 as isize;
    std::thread::spawn(move || loop {
        std::thread::sleep(EVERY);
        crate::games::wait();
        if !PENDING.swap(true, Ordering::SeqCst) {
            // SAFETY: plain message post.
            let sent = unsafe { GetTickCount64() };
            if unsafe { PostMessageW(Some(HWND(notch as *mut _)), WM_PING, WPARAM(0), LPARAM(sent as isize)) }.is_err() {
                PENDING.store(false, Ordering::SeqCst);
            }
        }
    });
}

/// The notch got a ping sent at `sent` (GetTickCount64): report it if it waited too long.
pub fn pong(sent: u64) {
    PENDING.store(false, Ordering::SeqCst);
    if let Some(line) = stall_report(unsafe { GetTickCount64() }.saturating_sub(sent)) {
        unsafe { OutputDebugStringW(&HSTRING::from(line)) };
    }
}

/// The debug line for a ping answered `late_ms` late, if that's a stall.
pub(crate) fn stall_report(late_ms: u64) -> Option<String> {
    (late_ms >= STALL_MS).then(|| format!("OpenNotch: the window didn't answer for {late_ms} ms\n"))
}

#[cfg(test)]
#[path = "tests/watchdog.rs"]
mod tests;
