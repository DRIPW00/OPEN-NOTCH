//! Windows' virtual desktops, for the strip in the overview (overview.rs). What's known of them is little: a
//! program may ask on which one a window is, and no more. So the list of them is read from where
//! Explorer keeps it, and going to one or making one is done by Windows' own shortcuts (keys.rs).
//!
//! Only moving a window to another one takes a call Windows doesn't document (`move_to`). Microsoft has
//! changed those within a version of Windows before, and then a call at that place does something else:
//! so it's only for versions it was seen on, something harmless is asked first, and what came of it is
//! checked by the official way.

use std::ffi::c_void;

use windows::core::{interface, w, IUnknown, IUnknown_Vtbl, Interface, Result, BOOL, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWM_CLOAKED_SHELL};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, IServiceProvider, CLSCTX_ALL, CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, REG_ROUTINE_FLAGS, RRF_RT_REG_BINARY, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
use windows::Win32::UI::WindowsAndMessaging::*;

const KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops");
/// Versions of Windows on which `move_to` was seen to work.
const KNOWN: std::ops::RangeInclusive<u32> = 26_100..=26_300;

const SHELL: GUID = GUID::from_u128(0xC2F03A33_21F5_47FA_B4BB_156362A2F239);
const MANAGER: GUID = GUID::from_u128(0xC5E0CDCA_7B6E_41B2_9FC4_D93975CC467B);

/// The first of its methods; the others aren't used, so not named rightly.
#[interface("53F5CA0B-158F-4124-900C-057158060B27")]
unsafe trait IManager: IUnknown {
    unsafe fn count(&self, n: *mut u32) -> HRESULT;
    unsafe fn move_view(&self, view: *mut c_void, desk: *mut c_void) -> HRESULT;
    unsafe fn can_move(&self, view: *mut c_void, can: *mut i32) -> HRESULT;
    unsafe fn current(&self, desk: *mut *mut c_void) -> HRESULT;
    unsafe fn all(&self, desks: *mut *mut c_void) -> HRESULT;
    unsafe fn beside(&self, desk: *mut c_void, way: i32, other: *mut *mut c_void) -> HRESULT;
    unsafe fn switch(&self, desk: *mut c_void) -> HRESULT;
    unsafe fn switch_with(&self, desk: *mut c_void) -> HRESULT;
    unsafe fn create(&self, desk: *mut *mut c_void) -> HRESULT;
    unsafe fn reorder(&self, desk: *mut c_void, to: i32) -> HRESULT;
    unsafe fn remove(&self, desk: *mut c_void, instead: *mut c_void) -> HRESULT;
    unsafe fn find(&self, id: *const GUID, desk: *mut *mut c_void) -> HRESULT;
}

#[interface("1841C6D7-4F9D-42C0-AF41-8747538F10E5")]
unsafe trait IViews: IUnknown {
    unsafe fn all(&self, views: *mut *mut c_void) -> HRESULT;
    unsafe fn by_z(&self, views: *mut *mut c_void) -> HRESULT;
    unsafe fn of_app(&self, id: PCWSTR, views: *mut *mut c_void) -> HRESULT;
    unsafe fn of_window(&self, window: HWND, view: *mut *mut c_void) -> HRESULT;
}

/// The desktops there are, in their order.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Desks {
    /// None: there has never been more than one, and Explorer hasn't written anything down.
    pub(crate) ids: Vec<Option<GUID>>,
    pub(crate) names: Vec<String>,
    /// Which you're on.
    pub(crate) now: usize,
}

unsafe fn value(key: &HSTRING, name: PCWSTR, kind: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let mut size = 0;
    RegGetValueW(HKEY_CURRENT_USER, key, name, kind, None, None, Some(&mut size)).ok().ok()?;
    let mut data = vec![0u8; size as usize];
    RegGetValueW(HKEY_CURRENT_USER, key, name, kind, None, Some(data.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
    data.truncate(size as usize);
    Some(data)
}

/// IDs one after the other, as they're in memory.
fn ids(data: &[u8]) -> Vec<GUID> {
    let one = |d: &[u8]| GUID::from_values(u32::from_le_bytes([d[0], d[1], d[2], d[3]]), u16::from_le_bytes([d[4], d[5]]), u16::from_le_bytes([d[6], d[7]]), [d[8], d[9], d[10], d[11], d[12], d[13], d[14], d[15]]);
    data.chunks_exact(16).map(one).collect()
}

fn in_order(all: &[u8], now: &[u8], name: impl Fn(&GUID) -> Option<String>) -> Desks {
    let (all, now) = (ids(all), ids(now).first().copied());
    if all.is_empty() {
        return Desks { ids: vec![None], names: vec!["Desktop 1".into()], now: 0 };
    }
    let names = all.iter().enumerate().map(|(i, id)| name(id).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("Desktop {}", i + 1))).collect();
    Desks { names, now: all.iter().position(|id| Some(*id) == now).unwrap_or(0), ids: all.into_iter().map(Some).collect() }
}

pub(crate) unsafe fn read() -> Desks {
    let key = HSTRING::from_wide(KEY.as_wide());
    let of = |name| value(&key, name, RRF_RT_REG_BINARY).unwrap_or_default();
    in_order(&of(w!("VirtualDesktopIDs")), &of(w!("CurrentVirtualDesktop")), |id| {
        let text = value(&HSTRING::from(format!("{key}\\Desktops\\{{{id:?}}}")), w!("Name"), RRF_RT_REG_SZ)?;
        let wide: Vec<u16> = text.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        Some(String::from_utf16_lossy(&wide))
    })
}

/// Does Windows show Xbox mode in its own overview? Not every PC has it.
pub(crate) unsafe fn xbox() -> bool {
    let key = HSTRING::from("Software\\Microsoft\\Windows\\CurrentVersion\\GamingConfiguration");
    value(&key, w!("ShowOnDesktopSwitcher"), RRF_RT_REG_DWORD).is_some_and(|v| v.first() == Some(&1))
}

/// On which desktop it is. That can take some ms.
unsafe fn desk_of(manager: &IVirtualDesktopManager, window: HWND) -> Option<GUID> {
    manager.GetWindowDesktopId(window).ok().filter(|id| *id != GUID::zeroed())
}

/// The windows on the other desktops, the topmost first: which desktop, which window, and where.
pub(crate) unsafe fn elsewhere(desks: &Desks) -> Vec<(usize, HWND, RECT)> {
    unsafe extern "system" fn each(hwnd: HWND, out: LPARAM) -> BOOL {
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        let ex = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
        let owned = GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid());
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let listed = ex.contains(WS_EX_APPWINDOW) || !owned && !ex.contains(WS_EX_TOOLWINDOW);
        if cloaked == DWM_CLOAKED_SHELL && listed && pid != std::process::id() && IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && GetWindowTextLengthW(hwnd) > 0 {
            (*(out.0 as *mut Vec<HWND>)).push(hwnd);
        }
        true.into()
    }
    if desks.ids.len() < 2 {
        return Vec::new();
    }
    let mut all: Vec<HWND> = Vec::new();
    let _ = EnumWindows(Some(each), LPARAM(&raw mut all as isize));
    let Ok(manager) = CoCreateInstance::<_, IVirtualDesktopManager>(&VirtualDesktopManager, None, CLSCTX_ALL) else { return Vec::new() };
    all.into_iter()
        .filter_map(|window| {
            let id = desk_of(&manager, window)?;
            let mut r = RECT::default();
            GetWindowRect(window, &mut r).ok()?;
            Some((desks.ids.iter().position(|d| *d == Some(id)).filter(|i| *i != desks.now)?, window, r))
        })
        .collect()
}

/// Can windows be moved here?
pub(crate) fn can_move() -> bool {
    KNOWN.contains(&crate::sysinfo::windows_build().0)
}

/// Move a window, also another program's, to that desktop, or to a new one. True if it's there now. For a
/// thread of its own: Explorer has to answer.
pub(crate) unsafe fn move_to(window: isize, desk: Option<GUID>, desks: usize) -> bool {
    let window = HWND(window as *mut _);
    let begun = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
    let done = (|| -> Result<bool> {
        let shell: IServiceProvider = CoCreateInstance(&SHELL, None, CLSCTX_LOCAL_SERVER)?;
        let manager: IManager = shell.QueryService(&MANAGER)?;
        let views: IViews = shell.QueryService(&IViews::IID)?;
        // Is it what we take it for? It has to count as many as there are, and know that one.
        let (mut n, mut to) = (0, std::ptr::null_mut());
        manager.count(&mut n).ok()?;
        if n as usize != desks {
            return Ok(false);
        }
        let mut view = std::ptr::null_mut();
        views.of_window(window, &mut view).ok()?;
        let view = (!view.is_null()).then(|| IUnknown::from_raw(view)).ok_or(E_FAIL)?;
        match &desk {
            Some(desk) => manager.find(desk, &mut to).ok()?,
            None => manager.create(&mut to).ok()?, // last, so that none is made for nothing
        }
        let to = (!to.is_null()).then(|| IUnknown::from_raw(to)).ok_or(E_FAIL)?;
        let official: IVirtualDesktopManager = CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL)?;
        let before = desk_of(&official, window);
        manager.move_view(view.as_raw(), to.as_raw()).ok()?;
        let after = desk_of(&official, window);
        Ok(desk.map_or(after != before, |d| after == Some(d)))
    })();
    if begun {
        CoUninitialize();
    }
    done.unwrap_or(false)
}

#[cfg(test)]
#[path = "tests/desks.rs"]
mod tests;
