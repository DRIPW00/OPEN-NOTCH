//! Volume keys, caught before Windows sees them, so the notch's slider replaces Windows' own
//! volume pop-up (Settings > General > Replace Windows pop-ups).
//!
//! A low-level keyboard hook on a small thread of its own (not the UI thread, which waits on
//! each screen refresh while animating: keys pressed anywhere would wait with it, and Windows
//! drops a hook that answers too slowly). It only checks the key and posts a message to the
//! notch, so typing never slows. Every other key goes on untouched. While the switch is off
//! the volume keys go to Windows; while a game is full screen (games.rs) the hook is removed
//! altogether, so games run with no keyboard hook from us. Game mode asks Windows for
//! Windows+Alt+Space then (`hot_key`), and our Start opens by winstart.rs.
//!
//! It also tells the notch when Caps Lock is released (for its On/Off pop-up); that key is
//! never swallowed.
//!
//! With the redesigned desktop on, the Windows key alone and Windows+S open our Start and search
//! (start.rs), and Windows+N our notifications while the bell is in the bar. The shortcuts
//! of shortcuts.rs work with the bar or without. Windows still sees the key go down, so every other shortcut with it works; it
//! only must not take it for a press of the key alone, so another key is sent in between.

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicU64, Ordering};
use std::sync::Mutex;

use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Posted to the notch for a volume key press (WPARAM = VolumeKey as usize).
pub const WM_VOLUME_KEY: u32 = WM_APP + 15;
/// Posted to the notch when Caps Lock is released (its new state is set by then).
pub const WM_CAPS_KEY: u32 = WM_APP + 16;

/// Posted to the notch: the Windows key alone (WPARAM 0), Windows+S (1), Windows+N (2), or a
/// shortcut: SHORTCUT and its place in COMBOS.
pub const WM_START_KEY: u32 = WM_APP + 43;

pub const SHORTCUT: usize = 10;
/// The shortcuts (shortcuts.rs says what they do): a key with the Windows key, and Alt or not.
const COMBOS: [(VIRTUAL_KEY, bool); 6] = [(VK_SPACE, true), (VK_T, true), (VK_C, true), (VK_P, true), (VK_M, true), (VK_V, false)];
/// Which of them we take, bit by bit.
static SHORTCUTS: AtomicU32 = AtomicU32::new(0);

/// Take the Windows key and Windows+S (the redesigned desktop is on).
static START: AtomicBool = AtomicBool::new(false);
/// Windows+N too: our list of notifications is in the bar.
static NOTES: AtomicBool = AtomicBool::new(false);
/// A key that does nothing.
const NOTHING: VIRTUAL_KEY = VIRTUAL_KEY(0xE8);
/// Marks the key presses we send, so we don't take them for yours.
const OURS: usize = 0x4F4E_4F54;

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
    // Every key press on this PC waits for us, also when all of it is busy.
    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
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

/// Windows+Alt+Space without the hook, for a game: Windows itself tells the notch (WM_HOTKEY). If
/// another program has it, it stays theirs.
pub(crate) unsafe fn hot_key(notch: HWND, on: bool) {
    static ON: AtomicBool = AtomicBool::new(false);
    if ON.swap(on, Ordering::SeqCst) == on {
        return;
    }
    if on {
        let _ = RegisterHotKey(Some(notch), 1, MOD_WIN | MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32);
    } else {
        let _ = UnregisterHotKey(Some(notch), 1);
    }
}

/// Take the keys (switch on, notch showing) or let Windows have them.
pub fn set_active(on: bool) {
    TAKE.store(on, Ordering::SeqCst);
}

/// Our own Start is there for the Windows key.
pub fn take_start(on: bool, notes: bool, shortcuts: u32) {
    SHORTCUTS.store(shortcuts, Ordering::SeqCst);
    START.store(on, Ordering::SeqCst);
    NOTES.store(notes, Ordering::SeqCst);
}

unsafe fn send(keys: &[(VIRTUAL_KEY, bool)]) {
    let events: Vec<INPUT> = keys
        .iter()
        .map(|(vk, up)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: *vk, dwFlags: if *up { KEYEVENTF_KEYUP } else { Default::default() }, dwExtraInfo: OURS, ..Default::default() } },
        })
        .collect();
    SendInput(&events, std::mem::size_of::<INPUT>() as i32);
}

/// Ctrl+V, into the window in front.
pub(crate) unsafe fn paste() {
    send(&[(VK_CONTROL, false), (VK_V, false), (VK_V, true), (VK_CONTROL, true)]);
}

/// Press a key that does nothing: Windows then lets us bring a window of ours to the front.
pub(crate) unsafe fn nudge() {
    send(&[(NOTHING, false), (NOTHING, true)]);
}

/// Esc on its own: Ctrl or the Windows key may still be down from what opened Windows' Start.
pub(crate) unsafe fn escape() {
    let mut keys = vec![(NOTHING, false), (NOTHING, true)];
    let with = [VK_LWIN, VK_RWIN, VK_LCONTROL, VK_RCONTROL, VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU];
    keys.extend(with.into_iter().filter(|k| GetAsyncKeyState(k.0 as i32) < 0).map(|k| (k, true)));
    keys.extend([(VK_ESCAPE, false), (VK_ESCAPE, true)]);
    send(&keys);
}

/// Until then (GetTickCount64) what's typed is kept: our Start is there, but doesn't have the
/// keyboard yet (winstart.rs). It ends by itself, so that keys can never be held for good.
static HOLD: AtomicU64 = AtomicU64::new(0);
static HELD: Mutex<Vec<(VIRTUAL_KEY, bool)>> = Mutex::new(Vec::new());

pub(crate) unsafe fn hold(ms: u64) {
    if let Ok(mut held) = HELD.lock() {
        held.clear(); // nothing from another time is typed now
    }
    HOLD.store(GetTickCount64() + ms, Ordering::SeqCst);
}

/// Type it now, if our Start did get the keyboard: it's for nothing else.
pub(crate) unsafe fn let_go(into_ours: bool) {
    HOLD.store(0, Ordering::SeqCst);
    let held = HELD.lock().map(|mut h| std::mem::take(&mut *h)).unwrap_or_default();
    if into_ours && !held.is_empty() {
        send(&held);
    }
}

#[derive(Debug, PartialEq)]
enum Hold {
    /// As if nothing were held.
    Not,
    Keep,
    /// A key that's been down since before only repeats itself.
    Drop,
}

/// What to do with a key while they're held. One that went down before must come up again, or
/// Windows takes it for held down; the Windows key does what it always does.
fn hold_back(vk: VIRTUAL_KEY, up: bool, down_before: bool, held: &[(VIRTUAL_KEY, bool)]) -> Hold {
    match (matches!(vk, VK_LWIN | VK_RWIN), up) {
        (true, _) => Hold::Not,
        (_, true) if !held.contains(&(vk, false)) => Hold::Not,
        (_, false) if down_before => Hold::Drop,
        _ => Hold::Keep,
    }
}

/// Follows the Windows key.
#[derive(Default)]
pub(crate) struct WinKey {
    down: bool,
    /// Nothing else was pressed with it so far.
    alone: bool,
    /// A key was swallowed: so is its release.
    taken: Option<VIRTUAL_KEY>,
}

/// What to do about a key.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Do {
    /// Let Windows have it.
    Leave,
    /// Swallow it.
    Take,
    /// The Windows key went up alone: open Start.
    Start,
    /// Windows+S went down: open search.
    Search,
    /// Windows+N: the notifications.
    Notes,
    /// That one of COMBOS.
    Shortcut(usize),
}

/// What else is down: Windows+Shift+S is a screenshot.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum With {
    Nothing,
    /// Alt and nothing more.
    Alt,
    Other,
}

/// What we take now.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Wants {
    start: bool,
    notes: bool,
    shortcuts: u32,
}

impl WinKey {
    /// `held`: the Windows key was down until now. We don't see it go up on the lock screen, or over an app running
    /// as administrator.
    pub(crate) fn key(&mut self, vk: VIRTUAL_KEY, up: bool, with: With, held: bool, want: Wants) -> Do {
        self.down &= held;
        if matches!(vk, VK_LWIN | VK_RWIN) {
            let tap = up && self.down && self.alone && want.start;
            if !up && !self.down {
                self.alone = with == With::Nothing;
            }
            self.down = !up;
            return if tap { Do::Start } else { Do::Leave };
        }
        if up && self.taken == Some(vk) {
            self.taken = None;
            return Do::Take;
        }
        if up || !self.down {
            return Do::Leave;
        }
        self.alone = false;
        if vk == VK_L {
            self.down = false; // the PC locks
        }
        let ours = COMBOS.iter().position(|c| *c == (vk, with == With::Alt)).filter(|i| want.shortcuts & 1 << i != 0);
        let what = match (vk, ours) {
            _ if with == With::Other => return Do::Leave,
            (_, Some(i)) => Do::Shortcut(i),
            _ if with == With::Alt => return Do::Leave,
            (VK_S, _) if want.start => Do::Search,
            (VK_N, _) if want.notes => Do::Notes,
            _ => return Do::Leave,
        };
        // Held down it repeats.
        if self.taken.replace(vk) == Some(vk) { Do::Take } else { what }
    }
}

thread_local! {
    static WIN: std::cell::RefCell<WinKey> = std::cell::RefCell::new(WinKey::default());
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && GetTickCount64() < HOLD.load(Ordering::SeqCst) {
        let event = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if let Some(mut held) = HELD.lock().ok().filter(|_| event.dwExtraInfo != OURS) {
            let (vk, up) = (VIRTUAL_KEY(event.vkCode as u16), matches!(wparam.0 as u32, WM_KEYUP | WM_SYSKEYUP));
            match hold_back(vk, up, GetAsyncKeyState(vk.0 as i32) < 0, &held) {
                Hold::Not => {}
                Hold::Drop => return LRESULT(1),
                Hold::Keep => {
                    held.push((vk, up));
                    return LRESULT(1);
                }
            }
        }
    }
    if code == HC_ACTION as i32 {
        let event = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if event.vkCode == VK_CAPITAL.0 as u32 && matches!(wparam.0 as u32, WM_KEYUP | WM_SYSKEYUP) {
            let notch = HWND(NOTCH.load(Ordering::SeqCst) as *mut _);
            let _ = PostMessageW(Some(notch), WM_CAPS_KEY, WPARAM(0), LPARAM(0));
        }
    }
    let want = Wants { start: START.load(Ordering::SeqCst), notes: NOTES.load(Ordering::SeqCst), shortcuts: SHORTCUTS.load(Ordering::SeqCst) };
    if code == HC_ACTION as i32 && (want.start || want.notes || want.shortcuts != 0) {
        let event = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        if event.dwExtraInfo != OURS {
            let up = matches!(wparam.0 as u32, WM_KEYUP | WM_SYSKEYUP);
            let held = |k: VIRTUAL_KEY| GetAsyncKeyState(k.0 as i32) < 0;
            let vk = VIRTUAL_KEY(event.vkCode as u16);
            let with = if held(VK_SHIFT) || held(VK_CONTROL) { With::Other } else if held(VK_MENU) { With::Alt } else { With::Nothing };
            let what = WIN.with(|w| w.borrow_mut().key(vk, up, with, held(VK_LWIN) || held(VK_RWIN), want));
            let say = |search: usize| {
                let _ = PostMessageW(Some(HWND(NOTCH.load(Ordering::SeqCst) as *mut _)), WM_START_KEY, WPARAM(search), LPARAM(0));
            };
            match what {
                Do::Leave => {}
                Do::Take => return LRESULT(1),
                Do::Start => {
                    // Its release again, after a key that makes it not alone.
                    send(&[(NOTHING, false), (NOTHING, true), (vk, true)]);
                    say(0);
                    return LRESULT(1);
                }
                Do::Search | Do::Notes | Do::Shortcut(_) => {
                    send(&[(NOTHING, false), (NOTHING, true)]);
                    say(match what {
                        Do::Search => 1,
                        Do::Notes => 2,
                        Do::Shortcut(i) => SHORTCUT + i,
                        _ => 0,
                    });
                    return LRESULT(1);
                }
            }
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
