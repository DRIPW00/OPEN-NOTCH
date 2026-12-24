//! The installed apps, for Start (start.rs), and turning the PC off: Windows' own list (shell:AppsFolder, what Start
//! shows), read on a thread, names first and pictures after.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::{w, Interface, HSTRING};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::DeleteObject;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, ASFW_ANY, PostMessageW, SHOW_WINDOW_CMD, SW_HIDE, SW_SHOWNORMAL};

use crate::audio::take_string;
use crate::gfx::Icon;
use crate::pics::{Pic, Pics};

/// Big enough for the dock's icons when they swell.
pub(crate) const PIC_PX: i32 = 48;
/// Tell the menu after this many pictures.
const TELL_EVERY: usize = 12;

#[derive(Clone)]
pub(crate) struct InstalledApp {
    pub(crate) name: String,
    /// What Windows starts it by (its AppUserModelID).
    pub(crate) id: String,
    pub(crate) pic: Option<Arc<Pic>>,
}

pub(crate) type Apps = Arc<Mutex<Vec<InstalledApp>>>;

/// Read the list anew. `tell` gets `msg` whenever there's more to show.
pub(crate) fn load(apps: &Apps, tell: HWND, msg: u32) {
    let (apps, tell) = (apps.clone(), tell.0 as isize);
    let _ = std::thread::Builder::new().name("apps".into()).spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let done = || {
            let _ = PostMessageW(Some(HWND(tell as *mut _)), msg, WPARAM(0), LPARAM(0));
        };
        let old = apps.lock().map(|a| a.clone()).unwrap_or_default();
        let mut found = list().unwrap_or_default();
        found.sort_by_cached_key(|(app, _)| app.name.to_lowercase());
        let (mut list, items): (Vec<_>, Vec<_>) = found.into_iter().unzip();
        for app in &mut list {
            app.pic = old.iter().find(|o| o.id == app.id).and_then(|o| o.pic.clone());
        }
        let missing: Vec<usize> = (0..list.len()).filter(|i| list[*i].pic.is_none()).collect();
        if let Ok(mut apps) = apps.lock() {
            *apps = list;
        }
        done();
        if let Ok(pics) = Pics::new() {
            for (n, i) in missing.into_iter().enumerate() {
                let pic = picture(&pics, &items[i]).map(Arc::new);
                if let Some(app) = apps.lock().ok().as_mut().and_then(|a| a.get_mut(i)) {
                    app.pic = pic;
                }
                if n % TELL_EVERY == TELL_EVERY - 1 {
                    done();
                }
            }
            done();
        }
        drop(items);
        CoUninitialize();
    });
}

unsafe fn list() -> windows::core::Result<Vec<(InstalledApp, IShellItem)>> {
    let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
    let all: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
    let mut out = Vec::new();
    loop {
        let mut next = [None];
        let mut n = 0;
        if all.Next(&mut next, Some(&mut n)).is_err() || n == 0 {
            return Ok(out);
        }
        let Some(item) = next[0].take() else { continue };
        let said = |what| take_string(item.GetDisplayName(what).ok()?);
        if let (Some(name), Some(id)) = (said(SIGDN_NORMALDISPLAY), said(SIGDN_PARENTRELATIVEPARSING)) {
            out.push((InstalledApp { name, id, pic: None }, item));
        }
    }
}

/// A path that may start with a known folder's ID, "{6D809377-…}\\App\\app.exe", in full.
pub(crate) unsafe fn real_path(id: &str) -> Option<String> {
    let Some(end) = id.find('}').filter(|_| id.starts_with('{')) else { return id.contains(":\\").then(|| id.to_string()) };
    let folder = crate::missing::guid(&id[..=end])?;
    Some(take_string(SHGetKnownFolderPath(&folder, KF_FLAG_DEFAULT, None).ok()?)? + &id[end + 1..])
}

pub(crate) unsafe fn picture(pics: &Pics, item: &IShellItem) -> Option<Pic> {
    let bitmap = item.cast::<IShellItemImageFactory>().ok()?.GetImage(SIZE { cx: PIC_PX, cy: PIC_PX }, SIIGBF_ICONONLY).ok()?;
    let pic = pics.bitmap(bitmap);
    let _ = DeleteObject(bitmap.into());
    pic
}

/// Start a program without making the notch wait for it.
pub(crate) fn run(what: &str, with: &str, folder: &str, how: SHOW_WINDOW_CMD) {
    // What starts may come to the front: the click was meant for it.
    // SAFETY: a plain call; it's refused if the last click wasn't on us.
    let _ = unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    let [what, with, folder] = [what, with, folder].map(HSTRING::from);
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteW(None, w!("open"), &what, &with, &folder, how);
        CoUninitialize();
    });
}

/// Open a file, a folder or one of Windows' settings pages ("ms-settings:display").
pub(crate) fn show(what: &str) {
    run(what, "", "", SW_SHOWNORMAL);
}

/// Start an installed app.
pub(crate) fn start(id: &str) {
    show(&format!("shell:AppsFolder\\{id}"));
}

/// One of Windows' own programs, by its full path: by its name alone, a program of that name in
/// the folder we were started from would run instead.
fn system_tool(name: &str) -> String {
    let mut folder = [0u16; 260];
    // SAFETY: fills the buffer, whose length it's given.
    let n = unsafe { windows::Win32::System::SystemInformation::GetSystemDirectoryW(Some(&mut folder)) } as usize;
    format!("{}\\{name}", String::from_utf16_lossy(&folder[..n.min(folder.len())]))
}

/// The bar's power menu, and Start's.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Power {
    Lock,
    Sleep,
    SignOut,
    Restart,
    ShutDown,
}

pub(crate) const POWER: [(Power, Icon, &str); 5] = [
    (Power::Lock, Icon::Lock, "Lock"),
    (Power::Sleep, Icon::Moon, "Sleep"),
    (Power::SignOut, Icon::SignOut, "Sign out"),
    (Power::Restart, Icon::Refresh, "Restart"),
    (Power::ShutDown, Icon::Power, "Shut down"),
];

impl Power {
    /// It closes your apps, so it's asked twice.
    pub(crate) fn asks(self) -> bool {
        matches!(self, Power::SignOut | Power::Restart | Power::ShutDown)
    }

    /// Do it. Apps with unsaved work can still stop the last three, as from Windows' Start.
    pub(crate) fn go(self) {
        let shutdown = |how| run(&system_tool("shutdown.exe"), how, "", SW_HIDE);
        match self {
            // SAFETY: plain calls without arguments that could be wrong.
            Power::Lock => drop(unsafe { windows::Win32::System::Shutdown::LockWorkStation() }),
            Power::Sleep => drop(std::thread::spawn(|| unsafe { windows::Win32::System::Power::SetSuspendState(false, false, false) })),
            Power::SignOut => shutdown("/l"),
            Power::Restart => shutdown("/r /t 0"),
            Power::ShutDown => shutdown("/s /t 0"),
        }
    }
}

/// What was clicked once and has to be clicked again to happen, and when that was.
#[derive(Default)]
pub(crate) struct Asked(Option<(Power, Instant)>);

impl Asked {
    pub(crate) fn is(&self, what: Power) -> bool {
        self.0.is_some_and(|a| a.0 == what)
    }

    /// `what` is clicked at `now`: may it go ahead? Not on the second half of a double click
    /// (`double`: how long one takes at most).
    pub(crate) fn go_ahead(&mut self, what: Power, now: Instant, double: Duration) -> bool {
        match self.0 {
            _ if !what.asks() => true,
            Some((asked, at)) if asked == what => now.saturating_duration_since(at) >= double,
            _ => {
                self.0 = Some((what, now));
                false
            }
        }
    }
}

/// How long a double click takes at most, as set in Windows.
pub(crate) fn double_click() -> Duration {
    // SAFETY: a plain call.
    Duration::from_millis(unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() } as u64)
}

/// The apps matching what's typed, best first: names that start with it, then a word in the
/// name, initials ("vsc"), and anywhere. Nothing typed: all, without the uninstallers.
pub(crate) fn find(names: &[&str], typed: &str) -> Vec<usize> {
    let typed = typed.trim().to_lowercase();
    if typed.is_empty() {
        return (0..names.len()).filter(|i| !names[*i].to_lowercase().starts_with("uninstall")).collect();
    }
    let rank = |name: &str| {
        let name = name.to_lowercase();
        let words = || name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty());
        if name.starts_with(&typed) {
            Some(0)
        } else if name.match_indices(&typed).any(|(i, _)| !name[..i].ends_with(char::is_alphanumeric)) {
            Some(1)
        } else if words().filter_map(|w| w.chars().next()).collect::<String>().starts_with(&typed) {
            Some(2)
        } else {
            name.contains(&typed).then_some(3)
        }
    };
    let mut found: Vec<(u8, usize)> = names.iter().enumerate().filter_map(|(i, n)| Some((rank(n)?, i))).collect();
    found.sort();
    found.into_iter().map(|(_, i)| i).collect()
}

#[cfg(test)]
#[path = "tests/apps.rs"]
mod tests;
