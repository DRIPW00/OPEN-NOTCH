//! Tray icons whose apps don't announce them again when asked (tray_host.rs). Windows records
//! every icon it has shown (NotifyIconSettings in the registry: the app, the icon's number and a
//! picture of it) and says whether one is in the tray right now.

use std::sync::Arc;

use windows::core::{w, Interface, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Shell::{Shell_NotifyIconGetRect, NOTIFYICONIDENTIFIER};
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

/// Click an icon we only know from the records, in Windows' own tray: its "hidden icons" box is
/// opened for it, as only Windows knows how that app wants to be told.
pub(crate) fn click(tip: String, right: bool) {
    let _ = std::thread::Builder::new().name("tray click".into()).spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let _ = click_in_windows(&tip, right);
    });
}

unsafe fn click_in_windows(tip: &str, right: bool) -> windows::core::Result<()> {
    let uia: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?;
    let bar = uia.ElementFromHandle(crate::dock::taskbar().ok_or(E_FAIL)?)?;
    let same = |a: &str| a.split_whitespace().eq(tip.split_whitespace());
    let all = uia.CreateTrueCondition()?;
    let icon_in = |root: &IUIAutomationElement| -> Option<IUIAutomationElement> {
        let found = root.FindAll(TreeScope_Descendants, &all).ok()?;
        (0..found.Length().ok()?).filter_map(|i| found.GetElement(i).ok()).find(|e| e.CurrentClassName().is_ok_and(|c| c.to_string().contains("SystemTray")) && e.CurrentName().is_ok_and(|n| same(&n.to_string())))
    };
    let mut icon = icon_in(&bar);
    if icon.is_none() {
        // The arrow is the one tray button that opens something.
        let open = || -> windows::core::Result<()> {
            let found = bar.FindAll(TreeScope_Descendants, &all)?;
            for i in 0..found.Length()? {
                let e = found.GetElement(i)?;
                if e.CurrentClassName()? == "SystemTray.NormalButton" && e.CurrentAutomationId()? == "SystemTrayIcon" {
                    return e.GetCurrentPattern(UIA_InvokePatternId)?.cast::<IUIAutomationInvokePattern>()?.Invoke();
                }
            }
            Err(E_FAIL.into())
        };
        open()?;
        for _ in 0..12 {
            std::thread::sleep(std::time::Duration::from_millis(80));
            if let Some(found) = FindWindowW(&HSTRING::from("TopLevelWindowForOverflowXamlIsland"), PCWSTR::null()).ok().and_then(|w| uia.ElementFromHandle(w).ok()).and_then(|b| icon_in(&b)) {
                icon = Some(found);
                break;
            }
        }
    }
    let icon = icon.ok_or(E_FAIL)?;
    if right {
        icon.cast::<IUIAutomationElement3>()?.ShowContextMenu()
    } else {
        icon.GetCurrentPattern(UIA_InvokePatternId)?.cast::<IUIAutomationInvokePattern>()?.Invoke()
    }
}

#[cfg(test)]
#[path = "tests/missing.rs"]
mod tests;
