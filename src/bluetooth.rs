//! Bluetooth devices for the Network page.
//!
//! - Lists the devices paired with this PC and which are connected (Windows' Bluetooth API).
//! - Connects / disconnects Bluetooth audio devices (headphones, earbuds, speakers): their
//!   Windows audio drivers accept a "reconnect" / "disconnect" request, since Windows has no
//!   public "connect this device" call. The drivers are asked directly, not through the
//!   device's sound output: Windows may not have made one until the device connects.
//! - Other devices (mice, keyboards, phones) connect on their own; clicking one does nothing.
//! - Shows how full their batteries are, for those that tell Windows.

use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::{w, GUID, HSTRING, PCWSTR};
use windows::Win32::Devices::Bluetooth::*;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::{DEVPKEY_Device_ContainerId, DEVPKEY_Device_FriendlyName, DEVPROPTYPE};
use windows::Win32::Foundation::*;
use windows::Win32::Media::KernelStreaming::{IOCTL_KS_PROPERTY, KSCATEGORY_AUDIO, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0, KSPROPERTY_TYPE_GET};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted to the notch window when the list changes.
pub const WM_BLUETOOTH_UPDATE: u32 = WM_APP + 9;

/// Seconds a device gets to connect: Windows alone needs up to 13 to give up on one that's
/// off. It's asked again halfway, for one that was just being switched on.
const PATIENCE: u32 = 16;
/// How often batteries are looked at.
const LEVELS: Duration = Duration::from_secs(300);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Audio,
    Input,
    Phone,
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub name: String,
    pub connected: bool,
    pub kind: Kind,
    pub address: u64,
    /// Percent, for those that say.
    pub battery: Option<u8>,
}

#[derive(Clone, Default)]
pub struct State {
    /// False if Bluetooth is off or missing.
    pub available: bool,
    pub devices: Vec<Device>,
    /// Address of the device we're connecting / disconnecting.
    pub busy: Option<u64>,
    /// (device address, what was asked: connect or disconnect) after a request that failed.
    pub failed: Option<(u64, bool)>,
}

impl State {
    /// What to say about a failed request, until the device gets there after all.
    pub fn error(&self, device: &Device) -> Option<&'static str> {
        let (address, connect) = self.failed?;
        (address == device.address && device.connected != connect).then_some(if connect { "Couldn't connect. Is it switched on?" } else { "Couldn't disconnect" })
    }
}

enum Command {
    List,
    Toggle(Device),
}

pub struct Bluetooth {
    state: Arc<Mutex<State>>,
    commands: Sender<Command>,
}

impl Bluetooth {
    pub fn start(notify: HWND) -> Bluetooth {
        let state = Arc::new(Mutex::new(State::default()));
        let (tx, rx) = channel();
        let shared = state.clone();
        let notify = notify.0 as isize;
        let _ = std::thread::Builder::new().name("bluetooth".into()).spawn(move || unsafe { run(shared, rx, notify) });
        let bt = Bluetooth { state, commands: tx };
        bt.refresh();
        bt
    }

    pub fn state(&self) -> State {
        self.state.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Re-read the list, and forget an old error.
    pub fn refresh(&self) {
        if let Ok(mut s) = self.state.lock() {
            s.failed = None;
        }
        self.reread();
    }

    pub fn reread(&self) {
        let _ = self.commands.send(Command::List);
    }

    /// Connect (or disconnect, if connected) an audio device.
    pub fn toggle(&self, device: &Device) {
        if let Ok(mut s) = self.state.lock() {
            s.busy = Some(device.address);
            s.failed = None;
        }
        let _ = self.commands.send(Command::Toggle(device.clone()));
    }
}

unsafe fn run(state: Arc<Mutex<State>>, commands: Receiver<Command>, notify: isize) {
    let post = || {
        let _ = PostMessageW(Some(HWND(notify as *mut _)), WM_BLUETOOTH_UPDATE, WPARAM(0), LPARAM(0));
    };
    let update = |state: &Arc<Mutex<State>>| {
        let devices = paired();
        if let Ok(mut s) = state.lock() {
            s.available = devices.is_some();
            s.devices = devices.unwrap_or_default();
        }
        post();
    };
    loop {
        let command = match commands.recv_timeout(LEVELS) {
            Ok(command) => command,
            // Only the batteries are looked at by themselves; nobody is told if they're as they were.
            Err(RecvTimeoutError::Timeout) => {
                let before = state.lock().map(|s| s.devices.clone()).unwrap_or_default();
                if before.iter().any(|d| d.battery.is_some()) && paired().is_some_and(|now| now != before) {
                    update(&state);
                }
                continue;
            }
            Err(RecvTimeoutError::Disconnected) => return,
        };
        match command {
            Command::List => update(&state),
            Command::Toggle(device) => {
                let connect = !device.connected;
                let mut asked = request(device.address, &device.name, connect);
                let mut done = false;
                for second in 1..=PATIENCE {
                    if !asked || done {
                        break;
                    }
                    std::thread::sleep(Duration::from_secs(1));
                    update(&state);
                    done = state.lock().is_ok_and(|s| s.devices.iter().any(|d| d.address == device.address && d.connected == connect));
                    if !done && second == PATIENCE / 2 {
                        asked = request(device.address, &device.name, connect);
                    }
                }
                if let Ok(mut s) = state.lock() {
                    s.busy = None;
                    s.failed = (!done).then_some((device.address, connect));
                }
                update(&state);
            }
        }
    }
}

/// Paired devices, connected first. None if Bluetooth is off / missing.
unsafe fn paired() -> Option<Vec<Device>> {
    let params = BLUETOOTH_DEVICE_SEARCH_PARAMS {
        dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_SEARCH_PARAMS>() as u32,
        fReturnAuthenticated: true.into(),
        fReturnRemembered: true.into(),
        fReturnUnknown: false.into(),
        fReturnConnected: true.into(),
        fIssueInquiry: false.into(),
        cTimeoutMultiplier: 0,
        hRadio: HANDLE::default(),
    };
    let mut info = BLUETOOTH_DEVICE_INFO { dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() };
    let mut out = Vec::new();
    let find = match BluetoothFindFirstDevice(&params, &mut info) {
        Ok(find) => find,
        // No devices is fine; no radio means Bluetooth is off or missing.
        Err(e) if e.code() == ERROR_NO_MORE_ITEMS.to_hresult() => {
            add_known(&mut out);
            return Some(out);
        }
        Err(_) => return None,
    };
    loop {
        let len = info.szName.iter().position(|&c| c == 0).unwrap_or(info.szName.len());
        let name = String::from_utf16_lossy(&info.szName[..len]);
        add(&mut out, Device { name, connected: info.fConnected.as_bool(), kind: kind(info.ulClassofDevice), address: info.Address.Anonymous.ullLong, battery: None });
        info = BLUETOOTH_DEVICE_INFO { dwSize: std::mem::size_of::<BLUETOOTH_DEVICE_INFO>() as u32, ..Default::default() };
        if BluetoothFindNextDevice(find, &mut info).is_err() {
            break;
        }
    }
    let _ = BluetoothFindDeviceClose(find);
    add_known(&mut out);
    out.sort_by(|a, b| b.connected.cmp(&a.connected).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    Some(out)
}

/// DEVPKEY_Bluetooth_Battery: what Windows' own settings show.
const BATTERY: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5), pid: 2 };
/// DEVPKEY_Device_... "is connected", which low-energy devices have.
const CONNECTED: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x83DA6326_97A6_4088_9453_A1923F573B29), pid: 15 };

/// The Bluetooth address in the name Windows has for a device, or for a part of one.
fn address_in(id: &str) -> Option<u64> {
    let low = id.to_lowercase();
    let part = |p: &str| (p.len() == 12 && p.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u64::from_str_radix(p, 16).ok()).flatten().filter(|a| *a != 0);
    low.split(['\\', '&', '_', '#']).rev().find_map(part)
}

/// Windows' names for the devices of one kind that are there.
unsafe fn device_ids(kind: PCWSTR) -> Vec<String> {
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    let mut len = 0;
    if CM_Get_Device_ID_List_SizeW(&mut len, kind, flags) != CR_SUCCESS {
        return Vec::new();
    }
    let mut ids = vec![0u16; len as usize];
    if CM_Get_Device_ID_ListW(kind, &mut ids, flags) != CR_SUCCESS {
        return Vec::new();
    }
    ids.split(|c| *c == 0).filter(|i| !i.is_empty()).map(String::from_utf16_lossy).collect()
}

/// What Windows knows besides: low-energy devices (most mice and controllers), which the list
/// above leaves out, and how full the batteries are of those that say.
unsafe fn add_known(list: &mut Vec<Device>) {
    let mut levels: Vec<(u64, u8)> = Vec::new();
    for kind in [w!("BTHLE"), w!("BTHLEDEVICE"), w!("BTHENUM"), w!("BTHHFENUM")] {
        for id in device_ids(kind) {
            let Some(address) = address_in(&id) else { continue };
            let mut device = 0;
            if CM_Locate_DevNodeW(&mut device, &HSTRING::from(id.as_str()), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS {
                continue;
            }
            if let [level @ 0..=100] = property(device, &BATTERY)[..] {
                levels.push((address, level));
            }
            // The device itself, not one of its services.
            if id.to_lowercase().starts_with("bthle\\dev_") {
                let name: Vec<u16> = property(device, &DEVPKEY_Device_FriendlyName).as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0).collect();
                let connected = property(device, &CONNECTED).first().is_some_and(|b| *b != 0);
                add(list, Device { name: String::from_utf16_lossy(&name), connected, kind: Kind::Other, address, battery: None });
            }
        }
    }
    for device in list {
        device.battery = levels.iter().find(|l| l.0 == device.address).map(|l| l.1);
    }
}

/// Each device once, by its address: two headphones can have the same name.
fn add(list: &mut Vec<Device>, device: Device) {
    if !device.name.is_empty() && !list.iter().any(|d| d.address == device.address) {
        list.push(device);
    }
}

/// The "major device class" in a Bluetooth class-of-device number.
fn kind(class: u32) -> Kind {
    match (class >> 8) & 0x1F {
        0x04 => Kind::Audio,
        0x05 => Kind::Input,
        0x02 => Kind::Phone,
        _ => Kind::Other,
    }
}

/// One Bluetooth audio driver Windows has loaded: stereo or hands-free.
struct Driver {
    /// Its device path, lower case. Stereo ones have the device's address in it.
    path: String,
    /// Windows' id for the physical device: the same for all of one headphone's drivers.
    container: Option<GUID>,
    name: String,
}

/// Which of `drivers` belong to the device: the ones with its address, and the others of the
/// same physical device. A headset with hands-free only is found by its name.
fn drivers_of(drivers: &[Driver], address: u64, name: &str) -> Vec<usize> {
    let address = format!("{address:012x}");
    let container = drivers.iter().find(|d| d.path.contains(&address)).and_then(|d| d.container);
    let mine = |d: &Driver| match container {
        Some(_) => d.container == container,
        None => d.path.contains(&address) || names_match(&d.name, name),
    };
    (0..drivers.len()).filter(|&i| mine(&drivers[i])).collect()
}

/// A property of a device Windows knows, as raw bytes.
unsafe fn property(device: u32, key: &DEVPROPKEY) -> Vec<u8> {
    let (mut kind, mut size) = (DEVPROPTYPE::default(), 0u32);
    let _ = CM_Get_DevNode_PropertyW(device, key, &mut kind, None, &mut size, 0);
    let mut bytes = vec![0u8; size as usize];
    if size == 0 || CM_Get_DevNode_PropertyW(device, key, &mut kind, Some(bytes.as_mut_ptr()), &mut size, 0) != CR_SUCCESS {
        return Vec::new();
    }
    bytes
}

/// The Bluetooth audio drivers that are loaded. They stay loaded while a device is paired,
/// connected or not (unlike its sound output, which some devices only have once connected).
unsafe fn drivers() -> Vec<Driver> {
    let mut len = 0;
    if CM_Get_Device_Interface_List_SizeW(&mut len, &KSCATEGORY_AUDIO, None, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
        return Vec::new();
    }
    let mut paths = vec![0u16; len as usize];
    if CM_Get_Device_Interface_ListW(&KSCATEGORY_AUDIO, None, &mut paths, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
        return Vec::new();
    }
    let paths = paths.split(|&c| c == 0).map(|p| String::from_utf16_lossy(p).to_lowercase());
    paths.filter(|p| p.contains("bthenum") || p.contains("bthhfenum")).map(|path| {
        // The path is "\\?\<device id, # for \>#{interface}\name".
        let id = path.trim_start_matches("\\\\?\\").split("#{6994ad04").next().unwrap_or_default().replace('#', "\\");
        let mut device = 0;
        let found = CM_Locate_DevNodeW(&mut device, &HSTRING::from(id), CM_LOCATE_DEVNODE_NORMAL) == CR_SUCCESS;
        let read = |key| if found { property(device, key) } else { Vec::new() };
        let container = <[u8; 16]>::try_from(read(&DEVPKEY_Device_ContainerId)).ok().map(|b| {
            GUID::from_values(u32::from_le_bytes([b[0], b[1], b[2], b[3]]), u16::from_le_bytes([b[4], b[5]]), u16::from_le_bytes([b[6], b[7]]), [b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]])
        });
        let name: Vec<u16> = read(&DEVPKEY_Device_FriendlyName).as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&c| c != 0).collect();
        Driver { path, container, name: String::from_utf16_lossy(&name) }
    }).collect()
}

/// Ask a device's audio drivers to connect or disconnect it. False if none took the request.
/// True only means they'll try: whether it worked shows in the device list.
unsafe fn request(address: u64, name: &str, connect: bool) -> bool {
    // KSPROPSETID_BtAudio: KSPROPERTY_ONESHOT_RECONNECT = 0, KSPROPERTY_ONESHOT_DISCONNECT = 1
    const BT_AUDIO: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
    let property = KSIDENTIFIER {
        Anonymous: KSIDENTIFIER_0 {
            Anonymous: KSIDENTIFIER_0_0 { Set: BT_AUDIO, Id: if connect { 0 } else { 1 }, Flags: KSPROPERTY_TYPE_GET },
        },
    };
    let drivers = drivers();
    let mut taken = false;
    for i in drivers_of(&drivers, address, name) {
        let path = HSTRING::from(drivers[i].path.as_str());
        let access = GENERIC_READ.0 | GENERIC_WRITE.0;
        let Ok(driver) = CreateFileW(&path, access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) else { continue };
        let mut returned = 0;
        let size = std::mem::size_of::<KSIDENTIFIER>() as u32;
        taken |= DeviceIoControl(driver, IOCTL_KS_PROPERTY, Some(&property as *const _ as *const _), size, None, 0, Some(&mut returned), None).is_ok();
        let _ = CloseHandle(driver);
    }
    taken
}

/// "AirPods Pro" matches drivers named "AirPods Pro", "AirPods Pro Stereo", "AirPods Pro Hands-Free",
/// but not "AirPods Pro 2 Stereo" (a different device).
fn names_match(filter: &str, device: &str) -> bool {
    let (f, d) = (filter.to_lowercase(), device.to_lowercase());
    f == d || f.strip_prefix(&d).and_then(|rest| rest.strip_prefix(' ')).is_some_and(|rest| rest.starts_with("stereo") || rest.starts_with("hands-free"))
}

#[cfg(test)]
#[path = "tests/bluetooth.rs"]
mod tests;
