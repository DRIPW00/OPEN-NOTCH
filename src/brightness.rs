//! Screen brightness of the built-in display (laptops), for the Controls page and the HUD.
//!
//! - Noticing changes: the moment the brightness changes (keys, Action Center,
//!   auto-brightness) Windows updates its brightness *setting* and tells us with a
//!   power-setting message. (The "current level" message only comes once the screen has faded
//!   to the new level, noticeably late, so it's just a backup.) No polling, no thread.
//! - Setting: through WMI's WmiSetBrightness (the standard way for built-in panels), on a
//!   background thread so dragging the slider never stutters. WMI takes half a megabyte and
//!   five threads, so it's only there while the slider moves. (Not all the time Controls is open:
//!   Windows loses some 15 KB with every connection.)
//! - Whether there's brightness to set at all: the display's driver says so for nothing, as
//!   Controls first opens. Only if it doesn't is WMI asked as well, once.
//!
//! External monitors usually aren't adjustable this way; if there's no built-in display the
//! Controls page shows brightness as unavailable.

use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;
use std::time::Duration;

use windows::core::{w, BSTR, GUID, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::Com::*;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Power::{RegisterPowerSettingNotification, POWERBROADCAST_SETTING};
use windows::Win32::System::Variant::*;
use windows::Win32::System::Wmi::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, DEVICE_NOTIFY_WINDOW_HANDLE, PBT_POWERSETTINGCHANGE, WM_APP};

/// Posted once the background thread knows whether brightness can be controlled.
/// WPARAM = current level 0–100, or usize::MAX if not supported.
pub const WM_BRIGHTNESS_READY: u32 = WM_APP + 5;

/// GUID_VIDEO_CURRENT_MONITOR_BRIGHTNESS: "the display's brightness changed, here's the level".
const CURRENT_BRIGHTNESS: GUID = GUID::from_u128(0x8ffee2c6_2d01_46be_adb9_398addc5b4ff);

/// GUID_DEVICE_POWER_POLICY_VIDEO_BRIGHTNESS: the brightness *setting* (what the keys and
/// the slider change), as opposed to the level the panel has faded to.
const SETTING_BRIGHTNESS: GUID = GUID::from_u128(0xaded5e82_b909_4619_9949_f5d71dac0bcb);

/// Ask Windows to tell `hwnd` about brightness changes (arrive as WM_POWERBROADCAST).
pub unsafe fn watch(hwnd: HWND) {
    // The setting changes the moment a key is pressed; the current level only after the
    // screen has faded to it. Listen to both (the second is a backup).
    let _ = RegisterPowerSettingNotification(HANDLE(hwnd.0), &SETTING_BRIGHTNESS, DEVICE_NOTIFY_WINDOW_HANDLE);
    let _ = RegisterPowerSettingNotification(HANDLE(hwnd.0), &CURRENT_BRIGHTNESS, DEVICE_NOTIFY_WINDOW_HANDLE);
}

/// If this WM_POWERBROADCAST is a brightness change, the new level (0–100).
pub unsafe fn parse(wparam: WPARAM, lparam: LPARAM) -> Option<u8> {
    if wparam.0 as u32 != PBT_POWERSETTINGCHANGE || lparam.0 == 0 {
        return None;
    }
    let setting = &*(lparam.0 as *const POWERBROADCAST_SETTING);
    if (setting.PowerSetting != CURRENT_BRIGHTNESS && setting.PowerSetting != SETTING_BRIGHTNESS) || setting.DataLength < 4 {
        return None;
    }
    let value = std::ptr::read_unaligned(setting.Data.as_ptr() as *const u32);
    Some(value.min(100) as u8)
}

/// The slider at rest for this long: let go of WMI.
const LINGER: Duration = Duration::from_secs(4);

pub struct Brightness {
    notify: isize,
    asked: bool,
    target: Arc<AtomicI32>,
    /// To the thread with WMI; nobody listens once that has ended.
    wake: Sender<()>,
}

impl Brightness {
    pub fn new(notify: HWND) -> Brightness {
        Brightness { notify: notify.0 as isize, asked: false, target: Arc::new(AtomicI32::new(-1)), wake: channel().0 }
    }

    /// Find out whether it can be controlled, the first time (WM_BRIGHTNESS_READY).
    pub fn ask(&mut self) {
        if !std::mem::replace(&mut self.asked, true) {
            let notify = self.notify;
            std::thread::spawn(move || unsafe {
                let level = driver_level().or_else(|| {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    let level = Wmi::connect().and_then(|w| w.current());
                    CoFreeUnusedLibrariesEx(1_000, None);
                    CoUninitialize();
                    level
                });
                let _ = PostMessageW(Some(HWND(notify as *mut _)), WM_BRIGHTNESS_READY, WPARAM(level.map_or(usize::MAX, usize::from)), LPARAM(0));
            });
        }
    }

    /// Set the brightness (0–100). Returns straight away.
    pub fn set(&mut self, level: u8) {
        self.target.store(level.min(100) as i32, Ordering::SeqCst);
        if self.wake.send(()).is_err() {
            self.connect();
        }
    }

    fn connect(&mut self) {
        let (wake, wakeup) = channel();
        self.wake = wake;
        let wanted = self.target.clone();
        let _ = std::thread::Builder::new().name("brightness".into()).spawn(move || unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            if let Some(wmi) = Wmi::connect() {
                serve(wakeup, &wanted, LINGER, |level| wmi.set(level));
            }
            CoFreeUnusedLibrariesEx(1_000, None);
            CoUninitialize();
        });
    }
}

/// Set what's asked for until it's quiet for `linger`; while dragging, only the latest.
fn serve(wakeup: Receiver<()>, wanted: &AtomicI32, linger: Duration, set: impl Fn(u8)) {
    let apply = || {
        let level = wanted.swap(-1, Ordering::SeqCst);
        if level >= 0 {
            set(level as u8);
        }
    };
    apply();
    while wakeup.recv_timeout(linger).is_ok() {
        while wakeup.try_recv().is_ok() {}
        apply();
    }
    // One that came just now: from here on `set` knows that nobody listens.
    drop(wakeup);
    apply();
}

/// The level (0–100), from the driver of a display that has levels to choose from. This only
/// reads: what's set this way passes Windows' own slider by.
unsafe fn driver_level() -> Option<u8> {
    const SUPPORTED: u32 = 0x0023_0494; // IOCTL_VIDEO_QUERY_SUPPORTED_BRIGHTNESS
    const CURRENT: u32 = 0x0023_0498; // IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS
    let lcd = CreateFileW(w!("\\\\.\\LCD"), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, Default::default(), None).ok()?;
    let (mut levels, mut now, mut n, mut m) = ([0u8; 256], [0u8; 3], 0, 0);
    let ask = |what, to: &mut [u8], n: &mut u32| DeviceIoControl(lcd, what, None, 0, Some(to.as_mut_ptr().cast()), to.len() as u32, Some(n), None).is_ok();
    let told = ask(SUPPORTED, &mut levels, &mut n) && ask(CURRENT, &mut now, &mut m);
    let _ = CloseHandle(lcd);
    // Which is in use (2: the one on battery), then those on mains and on battery.
    (told && n > 1 && m == 3).then(|| if now[0] == 2 { now[2] } else { now[1] }.min(100))
}

struct Wmi {
    services: IWbemServices,
}

impl Wmi {
    unsafe fn connect() -> Option<Wmi> {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER).ok()?;
        let empty = BSTR::new();
        let services = locator
            .ConnectServer(&BSTR::from("ROOT\\WMI"), &empty, &empty, &empty, 0, &empty, None)
            .ok()?;
        CoSetProxyBlanket(
            &services,
            10, // RPC_C_AUTHN_WINNT
            0,  // RPC_C_AUTHZ_NONE
            PCWSTR::null(),
            RPC_C_AUTHN_LEVEL_CALL,
            RPC_C_IMP_LEVEL_IMPERSONATE,
            None,
            EOAC_NONE,
        )
        .ok()?;
        Some(Wmi { services })
    }

    /// The first object a WQL query returns.
    unsafe fn first(&self, query: &str) -> Option<IWbemClassObject> {
        let found = self
            .services
            .ExecQuery(&BSTR::from("WQL"), &BSTR::from(query), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)
            .ok()?;
        let mut objects = [None];
        let mut returned = 0;
        let _ = found.Next(WBEM_INFINITE, &mut objects, &mut returned);
        objects[0].take()
    }

    /// Current brightness 0–100, or None if there's no adjustable built-in display.
    unsafe fn current(&self) -> Option<u8> {
        let object = self.first("SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE")?;
        read_level(&object, windows::core::w!("CurrentBrightness"))
    }

    /// WmiMonitorBrightnessMethods.WmiSetBrightness(Timeout = 0, Brightness = level)
    unsafe fn set(&self, level: u8) {
        let Some(instance) = self.first("SELECT * FROM WmiMonitorBrightnessMethods WHERE Active=TRUE") else { return };
        let mut path = VARIANT::default();
        if instance.Get(windows::core::w!("__PATH"), 0, &mut path, None, None).is_err() {
            return;
        }
        let path = {
            let inner = &path.Anonymous.Anonymous;
            let text = (inner.vt == VT_BSTR).then(|| (*inner.Anonymous.bstrVal).clone());
            let _ = VariantClear(&mut path);
            match text {
                Some(text) => text,
                None => return,
            }
        };

        let mut class = None;
        if self
            .services
            .GetObject(&BSTR::from("WmiMonitorBrightnessMethods"), WBEM_GENERIC_FLAG_TYPE(0), None, Some(&mut class), None)
            .is_err()
        {
            return;
        }
        let Some(class) = class else { return };
        let mut params = None;
        if class.GetMethod(windows::core::w!("WmiSetBrightness"), 0, &mut params, std::ptr::null_mut()).is_err() {
            return;
        }
        let Some(params) = params.and_then(|p| p.SpawnInstance(0).ok()) else { return };
        let _ = params.Put(windows::core::w!("Timeout"), 0, &variant_u32(0), 0);
        let _ = params.Put(windows::core::w!("Brightness"), 0, &variant_u8(level), 0);
        let _ = self.services.ExecMethod(&path, &BSTR::from("WmiSetBrightness"), WBEM_GENERIC_FLAG_TYPE(0), None, &params, None, None);
    }
}

/// A 0–100 number property of a WMI object.
unsafe fn read_level(object: &IWbemClassObject, name: PCWSTR) -> Option<u8> {
    let mut value = VARIANT::default();
    object.Get(name, 0, &mut value, None, None).ok()?;
    let inner = &value.Anonymous.Anonymous;
    let level = match inner.vt {
        VT_UI1 => Some(inner.Anonymous.bVal as u32),
        VT_I4 => Some(inner.Anonymous.lVal as u32),
        VT_UI4 => Some(inner.Anonymous.ulVal),
        _ => None,
    };
    let _ = VariantClear(&mut value);
    level.map(|l| l.min(100) as u8)
}

fn variant_u32(value: u32) -> VARIANT {
    let mut v = VARIANT::default();
    // SAFETY: setting the type tag and the matching union field together.
    unsafe {
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = VT_I4; // WMI wants uint32 sent as VT_I4
        inner.Anonymous.lVal = value as i32;
    }
    v
}

fn variant_u8(value: u8) -> VARIANT {
    let mut v = VARIANT::default();
    // SAFETY: as above.
    unsafe {
        let inner = &mut *v.Anonymous.Anonymous;
        inner.vt = VT_UI1;
        inner.Anonymous.bVal = value;
    }
    v
}

#[cfg(test)]
#[path = "tests/brightness.rs"]
mod tests;
