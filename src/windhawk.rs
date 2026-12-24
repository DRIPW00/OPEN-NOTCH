//! Windhawk (windhawk.net) changes Windows' taskbar with mods. Our dock stands in its place, so
//! it does what those mods would: a middle click that closes, bigger icons, the zoom under the
//! pointer. Only read, from Windhawk's own settings in the registry; mods that dress up
//! Windows' taskbar, Start or Explorer have nothing to do here, and go on working there.

use windows::core::HSTRING;
use windows::Win32::System::Registry::*;

const ROOT: &str = "SOFTWARE\\Windhawk";
const CLICK: &str = "taskbar-button-click";
const SIZE: &str = "taskbar-icon-size";
const ZOOM: &str = "taskbar-dock-animation";
/// Windows' own icon size, which the mod's is measured against.
const USUAL_ICON: f32 = 24.0;

/// What a middle click does to an app with several windows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Several {
    CloseAll,
    CloseFront,
    Nothing,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Closing {
    pub(crate) several: Several,
    /// Ctrl, Alt: held together, they end the program at once.
    end: (bool, bool),
}

/// What a middle click means.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Middle {
    /// Another window of the app, as Windows does it.
    Start,
    Close(Several),
    End,
}

/// What the mods in use ask of the dock.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Mods {
    pub(crate) closing: Option<Closing>,
    /// Icons are this many times their usual size.
    pub(crate) size: f32,
    /// How much bigger the one under the pointer gets, if a mod says.
    pub(crate) zoom: Option<f32>,
    /// Apps hop as they start.
    pub(crate) hops: bool,
    /// The mods followed, as Settings names them.
    pub(crate) names: Vec<&'static str>,
}

impl Default for Mods {
    fn default() -> Mods {
        Mods { closing: None, size: 1.0, zoom: None, hops: true, names: Vec::new() }
    }
}

impl Mods {
    /// A middle click on an app with `windows` open, with these keys held.
    pub(crate) fn middle(&self, windows: usize, ctrl: bool, alt: bool, shift: bool) -> Middle {
        match self.closing {
            Some(c) if windows > 0 && !shift => {
                // Ending is only for one window: which of several would be a guess.
                if windows == 1 && (ctrl || alt) && c.end == (ctrl, alt) { Middle::End } else { Middle::Close(c.several) }
            }
            _ => Middle::Start,
        }
    }
}

/// From Windhawk's settings: `get` has a mod's value by name, numbers as text.
fn follow(get: impl Fn(&str, &str) -> Option<String>) -> Mods {
    let used = |m: &str| get(m, "Disabled").is_some_and(|d| d == "0");
    let number = |m: &str, name: &str| get(m, &format!("Settings\\{name}")).and_then(|v| v.parse::<f32>().ok());
    let mut mods = Mods::default();
    if used(CLICK) {
        let several = match get(CLICK, "Settings\\multipleItemsBehavior").as_deref() {
            Some("closeForeground") => Several::CloseFront,
            Some("none") => Several::Nothing,
            _ => Several::CloseAll,
        };
        let key = |name: &str| number(CLICK, &format!("keysToEndTask.{name}")).unwrap_or(0.0) != 0.0;
        mods.closing = Some(Closing { several, end: (key("Ctrl"), key("Alt")) });
        mods.names.push("Middle click to close");
    }
    if used(SIZE) {
        mods.size = number(SIZE, "IconSize").map_or(1.0, |v| (v / USUAL_ICON).clamp(0.6, 2.0));
        mods.names.push("Icon size");
    }
    if used(ZOOM) {
        mods.zoom = number(ZOOM, "MaxScale").map(|v| (v / 100.0 - 1.0).clamp(0.0, 1.0));
        mods.hops = number(ZOOM, "DisableBounce").unwrap_or(0.0) == 0.0;
        mods.names.push("Dock animation");
    }
    mods
}

/// A value under Windhawk's key: `path` ends with its name.
unsafe fn value(path: &str) -> Option<String> {
    let (key, name) = path.rsplit_once('\\')?;
    let (key, name) = (HSTRING::from(format!("{ROOT}\\{key}")), HSTRING::from(name));
    let (mut kind, mut data, mut size) = (REG_VALUE_TYPE::default(), [0u16; 512], 1024);
    RegGetValueW(HKEY_LOCAL_MACHINE, &key, &name, RRF_RT_REG_DWORD | RRF_RT_REG_SZ, Some(&mut kind), Some(data.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
    if kind == REG_DWORD {
        return Some((data[0] as u32 | (data[1] as u32) << 16).to_string());
    }
    Some(String::from_utf16_lossy(data.split(|c| *c == 0).next()?))
}

/// Is Windhawk on this PC?
pub(crate) fn here() -> bool {
    // SAFETY: opens a key to see whether it's there.
    unsafe {
        let mut open = HKEY::default();
        let there = RegOpenKeyExW(HKEY_LOCAL_MACHINE, &HSTRING::from(format!("{ROOT}\\Engine")), None, KEY_READ, &mut open).is_ok();
        let _ = RegCloseKey(open);
        there
    }
}

/// What its mods ask of the dock now.
pub(crate) fn read() -> Mods {
    // SAFETY: reads the registry.
    unsafe {
        // In safe mode Windhawk runs none of them.
        if value("Settings\\SafeMode").is_some_and(|v| v == "1") {
            return Mods::default();
        }
        follow(|m, name| value(&format!("Engine\\Mods\\{m}\\{name}")))
    }
}

#[cfg(test)]
#[path = "tests/windhawk.rs"]
mod tests;
