//! Tray icons whose apps don't announce them again when asked (tray_host.rs). Windows records
//! every icon it has shown (NotifyIconSettings in the registry: the app, the icon's number and a
//! picture of it) and says whether one is in the tray right now.

use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::{w, Interface, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::{Shell_NotifyIconGetRect, NOTIFYICONIDENTIFIER};
use windows::Win32::UI::Input::KeyboardAndMouse::{SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEINPUT};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::helper::Helper;
use crate::pics::{Pic, Pics};
use crate::tray_host::TrayIcon;

const RECORDS: PCWSTR = w!("Control Panel\\NotifyIconSettings");

/// Windows' own icons, which are recorded without a name.
const WINDOWS: [(u128, &str); 2] = [
    (0x6DA68F06_00F1_4E6E_8158_7F1FFD4F9DB9, "Bluetooth Devices"),
    (0x7820AE78_23E3_4229_82C1_E41CB67D5B9C, "Safely Remove Hardware and Eject Media"),
];

/// One icon Windows has shown before.
struct Record {
    exe: String,
    id: Option<u32>,
    guid: Option<GUID>,
    tip: String,
    png: Vec<u8>,
}

unsafe fn value(key: HKEY, name: PCWSTR) -> Option<Vec<u8>> {
    let mut size = 0;
    RegGetValueW(key, None, name, RRF_RT_ANY, None, None, Some(&mut size)).ok().ok()?;
    let mut data = vec![0u8; size as usize];
    RegGetValueW(key, None, name, RRF_RT_ANY, None, Some(data.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
    data.truncate(size as usize);
    Some(data)
}

fn words(bytes: &[u8]) -> String {
    let wide: Vec<u16> = bytes.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).collect();
    String::from_utf16_lossy(&wide)
}

/// "{699E423D-73DA-42BA-B94E-881FF8672467}"
pub(crate) fn guid(text: &str) -> Option<GUID> {
    let hex: String = text.trim().strip_prefix('{')?.strip_suffix('}')?.split('-').collect();
    (hex.len() == 32).then(|| u128::from_str_radix(&hex, 16).ok().map(GUID::from_u128)).flatten()
}

/// A GUID as it lies in memory, which is how an app's message carries it.
fn bytes(g: &GUID) -> [u8; 16] {
    let mut b = [0; 16];
    b[..4].copy_from_slice(&g.data1.to_le_bytes());
    b[4..6].copy_from_slice(&g.data2.to_le_bytes());
    b[6..8].copy_from_slice(&g.data3.to_le_bytes());
    b[8..].copy_from_slice(&g.data4);
    b
}

unsafe fn records() -> Vec<Record> {
    let mut out = Vec::new();
    let mut root = HKEY::default();
    if RegOpenKeyExW(HKEY_CURRENT_USER, RECORDS, None, KEY_READ, &mut root).is_err() {
        return out;
    }
    for i in 0.. {
        let mut name = [0u16; 128];
        let mut n = name.len() as u32;
        if RegEnumKeyExW(root, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None).is_err() {
            break;
        }
        let mut key = HKEY::default();
        if RegOpenKeyExW(root, PCWSTR(name.as_ptr()), None, KEY_READ, &mut key).is_err() {
            continue;
        }
        if let Some(exe) = value(key, w!("ExecutablePath")) {
            out.push(Record {
                exe: words(&exe),
                id: value(key, w!("UID")).and_then(|v| Some(u32::from_le_bytes(v.get(..4)?.try_into().ok()?))),
                guid: value(key, w!("IconGuid")).and_then(|v| guid(&words(&v))),
                tip: value(key, w!("InitialTooltip")).map(|v| words(&v)).unwrap_or_default(),
                png: value(key, w!("IconSnapshot")).unwrap_or_default(),
            });
        }
        let _ = RegCloseKey(key);
    }
    let _ = RegCloseKey(root);
    out
}

/// "steam.exe" of a path, in lower case.
fn file(path: &str) -> String {
    path.rsplit('\\').next().unwrap_or(path).to_lowercase()
}

/// Every process: its number and file name.
unsafe fn processes() -> Vec<(u32, String)> {
    let mut out = Vec::new();
    let Ok(all) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
    let mut p = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    let mut more = Process32FirstW(all, &mut p).is_ok();
    while more {
        let name: Vec<u16> = p.szExeFile.iter().copied().take_while(|c| *c != 0).collect();
        out.push((p.th32ProcessID, String::from_utf16_lossy(&name).to_lowercase()));
        more = Process32NextW(all, &mut p).is_ok();
    }
    let _ = CloseHandle(all);
    out
}

/// Windows that exist only to get messages: no broadcast reaches them.
pub(crate) unsafe fn message_windows() -> Vec<HWND> {
    let mut out = Vec::new();
    let mut after = None;
    while let Ok(next) = FindWindowExW(Some(HWND_MESSAGE), after, PCWSTR::null(), PCWSTR::null()) {
        if next.is_invalid() || out.len() > 5000 {
            break;
        }
        out.push(next);
        after = Some(next);
    }
    out
}

unsafe fn windows() -> Vec<(u32, HWND)> {
    extern "system" fn each(hwnd: HWND, out: LPARAM) -> windows::core::BOOL {
        // SAFETY: `out` is the list below, alive for the whole call.
        unsafe { (*(out.0 as *mut Vec<HWND>)).push(hwnd) };
        true.into()
    }
    let mut all: Vec<HWND> = Vec::new();
    let _ = EnumWindows(Some(each), LPARAM(&mut all as *mut _ as isize));
    all.extend(message_windows());
    all.into_iter()
        .map(|h| {
            let mut pid = 0;
            GetWindowThreadProcessId(h, Some(&mut pid));
            (pid, h)
        })
        .collect()
}

/// Is it in the tray right now?
unsafe fn there(hwnd: HWND, id: u32, guid: GUID) -> bool {
    let icon = NOTIFYICONIDENTIFIER { cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: hwnd, uID: id, guidItem: guid };
    Shell_NotifyIconGetRect(&icon).is_ok()
}

/// The picture Windows kept, or the app's own.
unsafe fn picture(pics: &Pics, helper: &mut Helper, r: &Record) -> Option<Arc<Pic>> {
    let mut own = || helper.picture(&crate::apps::real_path(&r.exe)?);
    match pics.png(&r.png) {
        Some(small) => Some(own().filter(|big| small.is_small(big)).unwrap_or_else(|| Arc::new(small))),
        None => own(),
    }
}

/// The icons in Windows' tray that nobody `said` anything about.
pub(crate) unsafe fn find(said: &[TrayIcon], pics: &Pics) -> Vec<TrayIcon> {
    let running = processes();
    let windows = windows();
    let us = running.iter().find(|p| p.0 == std::process::id()).map(|p| p.1.clone()).unwrap_or_default();
    let mut out: Vec<TrayIcon> = Vec::new();
    let mut helper = Helper::default();
    for r in records() {
        let exe = file(&r.exe);
        if exe == us || !running.iter().any(|p| p.1 == exe) {
            continue;
        }
        let known = |hwnd: u32, id, guid| said.iter().any(|i| i.is(hwnd, id, guid)) || out.iter().any(|i| i.is(hwnd, id, guid));
        let at = if let Some(g) = r.guid {
            (!known(0, 0, Some(bytes(&g))) && there(HWND::default(), 0, g)).then_some((0, 0, Some(bytes(&g))))
        } else if let Some(id) = r.id {
            let theirs = windows.iter().filter(|(pid, _)| running.iter().any(|p| p.0 == *pid && p.1 == exe));
            theirs.map(|(_, h)| *h).find(|h| there(*h, id, GUID::zeroed())).map(|h| (h.0 as usize as u32, id, None)).filter(|(h, id, g)| !known(*h, *id, *g))
        } else {
            None
        };
        if let Some((hwnd, id, guid)) = at {
            let pic = picture(pics, &mut helper, &r);
            let tip = if let Some(name) = guid.and_then(|g| WINDOWS.iter().find(|w| bytes(&GUID::from_u128(w.0)) == g)) {
                name.1.to_string()
            } else if r.tip.is_empty() { crate::apps::real_path(&r.exe).and_then(|p| crate::privacy::file_description(&p)).unwrap_or_else(|| exe.trim_end_matches(".exe").to_string()) } else { r.tip };
            out.push(TrayIcon::from_record(hwnd, id, guid, tip, pic));
        }
    }
    out
}

/// The box with Windows' hidden icons.
const BOX: PCWSTR = w!("TopLevelWindowForOverflowXamlIsland");
/// An app has this long to open something, else the menu has the keyboard back. A second click
/// doesn't wait for it.
const OPENS: Duration = Duration::from_millis(1200);
/// One that's slower than that may still come to the front this long.
const SLOW: Duration = Duration::from_secs(5);
/// The box goes by itself once another window is in front; it can be seen again after that.
const GOES: Duration = Duration::from_secs(2);
/// Clicks on their way: Windows' box has the keyboard for a moment, which is no reason for our
/// menu to close.
static CLICKS: AtomicU32 = AtomicU32::new(0);
static ONE: Mutex<()> = Mutex::new(());

/// What the icon gets.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Click {
    Left,
    Right,
    Double,
}

pub(crate) fn busy() -> bool {
    CLICKS.load(SeqCst) > 0
}

/// Click an icon we only know from the records, in Windows' own tray: its "hidden icons" box is
/// opened for it, out of sight, as only Windows knows how that app wants to be told. `menu` is
/// ours, which the click was in; `notch` hears when it's over.
pub(crate) fn click(icon: &TrayIcon, how: Click, menu: HWND, notch: HWND) {
    let right = how == Click::Right;
    let (tip, app, menu, notch) = (icon.tip.clone(), icon.window().0 as isize, menu.0 as isize, notch.0 as isize);
    CLICKS.fetch_add(1, SeqCst);
    let mut at = POINT::default();
    // SAFETY: fills the point it's given.
    let _ = unsafe { GetCursorPos(&mut at) };
    let done = move || {
        CLICKS.fetch_sub(1, SeqCst);
        // SAFETY: a plain message; a window that's gone just fails.
        let _ = unsafe { PostMessageW(Some(HWND(notch as *mut _)), crate::WM_CHECK_COVER, WPARAM(0), LPARAM(0)) };
    };
    let work = move || unsafe {
        let one = ONE.lock();
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut pid = 0;
        GetWindowThreadProcessId(HWND(app as *mut _), Some(&mut pid));
        let before = shown_by(pid);
        let clicked = click_in_windows(&tip, how, pid, at).is_ok();
        let since = Instant::now();
        // Nothing opened: the keyboard isn't left with something that can't be seen.
        while CLICKS.load(SeqCst) == 1 && theirs(GetForegroundWindow()) {
            if !clicked || since.elapsed() > OPENS {
                crate::keys::nudge();
                let _ = SetForegroundWindow(HWND(menu as *mut _));
                break;
            }
            std::thread::sleep(Duration::from_millis(15));
        }
        done();
        let since = Instant::now();
        let there = || the_box().is_some_and(|b| IsWindowVisible(b).as_bool());
        while CLICKS.load(SeqCst) == 0 && since.elapsed() < GOES && there() {
            std::thread::sleep(Duration::from_millis(30));
        }
        if CLICKS.load(SeqCst) == 0 && !there() {
            restore();
        }
        // Windows doesn't let a slow one come to the front any more. Nothing else has happened since
        // the click, so its window is what that was for.
        while !right && CLICKS.load(SeqCst) == 0 && since.elapsed() < SLOW && GetForegroundWindow().0 as isize == menu {
            if let Some(new) = shown_by(pid).into_iter().find(|w| !before.contains(w)) {
                let _ = SetForegroundWindow(HWND(new as *mut _));
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        drop(one);
        // With the menu of an app that runs as administrator, Windows leaves the box where it is until
        // that's closed. It isn't to be seen before it has gone.
        while CLICKS.load(SeqCst) == 0 && there() {
            std::thread::sleep(Duration::from_millis(100));
        }
        if CLICKS.load(SeqCst) == 0 {
            restore();
        }
    };
    if std::thread::Builder::new().name("tray click".into()).spawn(work).is_err() {
        CLICKS.fetch_sub(1, SeqCst);
    }
}

/// The windows of that program you can see and type in.
unsafe fn shown_by(pid: u32) -> Vec<isize> {
    let real = |h: HWND| IsWindowVisible(h).as_bool() && !style(h).contains(WS_EX_NOACTIVATE) && {
        let mut r = RECT::default();
        GetWindowRect(h, &mut r).is_ok() && r.right - r.left > 1 && r.bottom - r.top > 1
    };
    windows().into_iter().filter(|w| pid != 0 && w.0 == pid && real(w.1)).map(|w| w.1 .0 as isize).collect()
}

unsafe fn the_box() -> Option<HWND> {
    FindWindowW(BOX, PCWSTR::null()).ok().filter(|b| !b.is_invalid())
}

/// The box, or the taskbar it's from: no app you could be in. The box can still be in front once
/// it's gone.
pub(crate) unsafe fn theirs(front: HWND) -> bool {
    !front.is_invalid() && (the_box() == Some(front) || crate::dock::taskbar() == Some(front))
}

unsafe fn style(hwnd: HWND) -> WINDOW_EX_STYLE {
    WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32)
}

unsafe fn veil() {
    if let Some(b) = the_box().filter(|b| !style(*b).contains(WS_EX_LAYERED)) {
        SetWindowLongPtrW(b, GWL_EXSTYLE, (style(b) | WS_EX_LAYERED).0 as isize);
        let _ = SetLayeredWindowAttributes(b, COLORREF(0), 0, LWA_ALPHA);
    }
}

/// The box can be seen again. Also for a crash, and for the copy on guard.
pub(crate) fn restore() {
    // SAFETY: plain calls; a window that's gone just fails.
    unsafe {
        if let Some(b) = the_box().filter(|b| style(*b).contains(WS_EX_LAYERED)) {
            let _ = SetLayeredWindowAttributes(b, COLORREF(0), 255, LWA_ALPHA);
            SetWindowLongPtrW(b, GWL_EXSTYLE, (style(b) & !WS_EX_LAYERED).0 as isize);
        }
    }
}

/// How far to move the box for its `icon` to be `at` the pointer; None if it isn't in the box.
fn way(icon: RECT, the_box: RECT, at: POINT) -> Option<(i32, i32)> {
    let (x, y) = ((icon.left + icon.right) / 2, (icon.top + icon.bottom) / 2);
    let inside = (the_box.left..the_box.right).contains(&x) && (the_box.top..the_box.bottom).contains(&y);
    inside.then_some((at.x - x, at.y - y))
}

/// Many apps open their menu where Windows says their icon is, which would be at the bottom of the
/// screen: have the box, out of sight, lie so that it's under the pointer.
/// False if it's not in the box.
unsafe fn bring(icon: &IUIAutomationElement, at: POINT) -> bool {
    let Some(b) = the_box().filter(|b| IsWindowVisible(*b).as_bool()) else { return false };
    let place = || icon.CurrentBoundingRectangle().unwrap_or_default();
    let since = Instant::now();
    let until = |done: &dyn Fn(RECT) -> bool| {
        while !done(place()) && since.elapsed() < Duration::from_millis(300) {
            std::thread::sleep(Duration::from_millis(3));
        }
    };
    // It's nowhere until the box has begun to slide in.
    until(&|p| p != RECT::default());
    let mut r = RECT::default();
    let _ = GetWindowRect(b, &mut r);
    let Some((x, y)) = way(place(), r, at) else { return false };
    let _ = SetWindowPos(b, None, r.left + x, r.top + y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
    // It still slides up, but not sideways.
    until(&|p| (p.left + p.right) / 2 == at.x);
    true
}

unsafe fn click_in_windows(tip: &str, how: Click, app: u32, at: POINT) -> windows::core::Result<()> {
    let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let bar = uia.ElementFromHandle(crate::dock::taskbar().ok_or(E_FAIL)?)?;
    let same = |a: &str| a.split_whitespace().eq(tip.split_whitespace());
    let all = uia.CreateTrueCondition()?;
    let icon_in = |root: &IUIAutomationElement| -> Option<IUIAutomationElement> {
        let found = root.FindAll(TreeScope_Descendants, &all).ok()?;
        (0..found.Length().ok()?).filter_map(|i| found.GetElement(i).ok()).find(|e| e.CurrentClassName().is_ok_and(|c| c.to_string().contains("SystemTray")) && e.CurrentName().is_ok_and(|n| same(&n.to_string())))
    };
    let in_box = || the_box().filter(|b| IsWindowVisible(*b).as_bool()).and_then(|b| uia.ElementFromHandle(b).ok()).and_then(|b| icon_in(&b));
    let mut icon = icon_in(&bar).or_else(in_box);
    if icon.is_none() {
        // The arrow is the one tray button that opens something. It closes what's open, too.
        let turn = || -> windows::core::Result<()> {
            let found = bar.FindAll(TreeScope_Descendants, &all)?;
            for i in 0..found.Length()? {
                let e = found.GetElement(i)?;
                if e.CurrentClassName()? == "SystemTray.NormalButton" && e.CurrentAutomationId()? == "SystemTrayIcon" {
                    return e.GetCurrentPattern(UIA_InvokePatternId)?.cast::<IUIAutomationInvokePattern>()?.Invoke();
                }
            }
            Err(E_FAIL.into())
        };
        for _ in 0..2 {
            veil();
            if !the_box().is_some_and(|b| IsWindowVisible(b).as_bool()) {
                turn()?;
            }
            let since = Instant::now();
            while icon.is_none() && since.elapsed() < Duration::from_millis(900) {
                veil(); // the first time it's only made now
                icon = in_box();
                std::thread::sleep(Duration::from_millis(8));
            }
            if icon.is_some() {
                break;
            }
        }
    }
    let icon = icon.ok_or(E_FAIL)?;
    let _ = AllowSetForegroundWindow(app);
    match how {
        Click::Right => {
            bring(&icon, at);
            icon.cast::<IUIAutomationElement3>()?.ShowContextMenu()
        }
        Click::Double if bring(&icon, at) && press_twice(at) => Ok(()),
        _ => icon.GetCurrentPattern(UIA_InvokePatternId)?.cast::<IUIAutomationInvokePattern>()?.Invoke(),
    }
}

/// Windows tells an app of a double click only if it's a real one: UI Automation knows no such thing.
/// The icon lies under the pointer now, so it's made there, over everything of ours. The box can't be
/// clicked while it's quite clear, so it's nearly that. False if the pointer has moved on.
unsafe fn press_twice(at: POINT) -> bool {
    let (Some(b), mut now) = (the_box(), POINT::default()) else { return false };
    let _ = SetLayeredWindowAttributes(b, COLORREF(0), 1, LWA_ALPHA);
    let _ = SetWindowPos(b, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    std::thread::sleep(Duration::from_millis(40));
    let there = GetCursorPos(&mut now).is_ok() && (now.x - at.x).abs() <= 8 && (now.y - at.y).abs() <= 8 && GetAncestor(WindowFromPoint(now), GA_ROOT) == b;
    if there {
        for down in [true, false, true, false] {
            let mouse = MOUSEINPUT { dwFlags: if down { MOUSEEVENTF_LEFTDOWN } else { MOUSEEVENTF_LEFTUP }, ..Default::default() };
            SendInput(&[INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: mouse } }], std::mem::size_of::<INPUT>() as i32);
            std::thread::sleep(Duration::from_millis(35));
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    let _ = SetLayeredWindowAttributes(b, COLORREF(0), 0, LWA_ALPHA);
    there
}

#[cfg(test)]
#[path = "tests/missing.rs"]
mod tests;
