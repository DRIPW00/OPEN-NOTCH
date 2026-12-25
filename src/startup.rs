//! "Launch at startup": a value under HKCU\...\Run, the same place Task Manager's Startup
//! apps list reads. The registry is the only record of it, so the switch always shows the
//! real state, including when it was turned off in Task Manager (StartupApproved).
//!
//! "Start before other apps" uses a sign-in task instead: Windows runs those as you sign in,
//! while everything on the Startup apps list waits for the desktop and then queues. Only one
//! of the two exists at a time.

use windows::core::{w, Result, BSTR, PCWSTR};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::*;
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Variant::VARIANT;

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const APPROVED: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run");
const NAME: PCWSTR = w!("OpenNotch");
/// The Run value's name up to R1.03, when the app was called Dynamic Island.
const OLD_NAME: PCWSTR = w!("Dynamic Island");

/// The sign-in task's name, in Task Scheduler's top folder.
const TASK: &str = "OpenNotch";

/// Starts with Windows: the sign-in task, or our Run value if Task Manager hasn't disabled it.
pub fn enabled() -> bool {
    let listed = |name| unsafe { read(RUN, name).is_some() && read(APPROVED, name).is_none_or(|data| approved(&data)) };
    first() || listed(NAME) || listed(OLD_NAME)
}

/// Turn it on or off. Returns the state afterwards (what the switch should show).
pub fn set(on: bool) -> bool {
    unsafe {
        if on {
            if let Some(exe) = exe() {
                write(&command(&exe));
                // Clear a "disabled" left by Task Manager, or the Run value would be ignored.
                delete(APPROVED, NAME);
            }
        } else {
            delete(RUN, NAME);
            let _ = remove_task();
        }
    }
    enabled()
}

/// Setup: `exe` is the one that starts with Windows from now on, in the way it did; or none is.
pub fn take_over(exe: &str, on: bool) {
    unsafe {
        delete(RUN, OLD_NAME); // or the notch would take it for its own, on or off
        delete(APPROVED, OLD_NAME);
        if !on {
            set(false);
        } else if first() {
            let _ = add_task(exe);
        } else {
            write(&command(exe));
            delete(APPROVED, NAME);
        }
    }
}

/// `exe` is being removed: don't start it with Windows. Another copy that does is left alone.
pub fn forget(exe: &str) {
    unsafe {
        if read(RUN, NAME).is_some_and(|run| text(&run).eq_ignore_ascii_case(&command(exe))) {
            delete(RUN, NAME);
        }
        if task().and_then(|t| t.Xml()).ok().and_then(|x| task_exe(&x.to_string())).is_some_and(|run| run.eq_ignore_ascii_case(exe)) {
            let _ = remove_task();
        }
    }
}

/// The programs that start with Windows as OpenNotch.
pub fn starts() -> impl Iterator<Item = String> {
    unsafe {
        let listed = [NAME, OLD_NAME].map(|name| read(RUN, name).map(|run| text(&run).trim().trim_matches('"').to_string()));
        let task = task().and_then(|t| t.Xml()).ok().and_then(|x| task_exe(&x.to_string()));
        listed.into_iter().chain([task]).flatten()
    }
}

/// Starts ahead of the other startup apps: the sign-in task exists and is on.
pub fn first() -> bool {
    unsafe { task().is_ok_and(|t| t.Enabled().is_ok_and(|e| e.as_bool())) }
}

/// Turn that on or off (off: it still starts with Windows, in the queue). Returns the state
/// afterwards.
pub fn set_first(on: bool) -> bool {
    unsafe {
        if on {
            if exe().is_some_and(|exe| add_task(&exe).is_ok()) {
                delete(RUN, NAME);
            }
        } else if remove_task().is_ok() {
            set(true);
        }
    }
    first()
}

unsafe fn folder() -> Result<ITaskFolder> {
    let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
    let none = VARIANT::default();
    service.Connect(&none, &none, &none, &none)?;
    service.GetFolder(&BSTR::from("\\"))
}

unsafe fn task() -> Result<IRegisteredTask> {
    folder()?.GetTask(&BSTR::from(TASK))
}

unsafe fn add_task(exe: &str) -> Result<()> {
    let user = format!("{}\\{}", std::env::var("USERDOMAIN").unwrap_or_default(), std::env::var("USERNAME").unwrap_or_default());
    let none = VARIANT::default();
    folder()?.RegisterTask(&BSTR::from(TASK), &BSTR::from(task_xml(&user, exe)), TASK_CREATE_OR_UPDATE.0, &none, &none, TASK_LOGON_INTERACTIVE_TOKEN, &none).map(|_| ())
}

unsafe fn remove_task() -> Result<()> {
    folder()?.DeleteTask(&BSTR::from(TASK), 0)
}

/// Run `exe` as `user` signs in: on battery too, never stopped, at normal priority (tasks get
/// a low one by default).
fn task_xml(user: &str, exe: &str) -> String {
    let safe = |t: &str| t.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;");
    let (user, exe) = (safe(user), safe(exe));
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-16\"?><Task version=\"1.2\" xmlns=\"http://schemas.microsoft.com/windows/2004/02/mit/task\">\
<RegistrationInfo><Description>Starts OpenNotch as you sign in, before other startup apps.</Description></RegistrationInfo>\
<Triggers><LogonTrigger><Enabled>true</Enabled><UserId>{user}</UserId></LogonTrigger></Triggers>\
<Principals><Principal id=\"Me\"><UserId>{user}</UserId><LogonType>InteractiveToken</LogonType><RunLevel>LeastPrivilege</RunLevel></Principal></Principals>\
<Settings><MultipleInstancesPolicy>IgnoreNew</MultipleInstancesPolicy><DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries><ExecutionTimeLimit>PT0S</ExecutionTimeLimit><Priority>4</Priority></Settings>\
<Actions Context=\"Me\"><Exec><Command>{exe}</Command></Exec></Actions></Task>"
    )
}

/// The exe a task's XML runs.
fn task_exe(xml: &str) -> Option<String> {
    let path = xml.split_once("<Command>")?.1.split_once("</Command>")?.0;
    Some(path.replace("&quot;", "").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&").trim_matches('"').to_string())
}

/// If it's on but points at an exe that no longer exists (the folder was moved), point it
/// here. A second copy run from elsewhere doesn't take it over. Also moves an entry left
/// under the old name to the new one, keeping it on or off as it was.
pub fn refresh_path() {
    let Some(exe) = exe() else { return };
    unsafe {
        if read(RUN, OLD_NAME).is_some() {
            if read(APPROVED, OLD_NAME).is_none_or(|data| approved(&data)) {
                write(&command(&exe));
            }
            delete(RUN, OLD_NAME);
            delete(APPROVED, OLD_NAME);
        }
        // The sign-in task follows the exe too, and does the starting on its own.
        if let Ok(task) = task() {
            if task.Xml().ok().and_then(|x| task_exe(&x.to_string())).is_some_and(|run| stale(&run)) {
                let _ = add_task(&exe);
            }
            if first() {
                delete(RUN, NAME);
            }
        }
        if let Some(data) = read(RUN, NAME) {
            if stale(&text(&data)) {
                write(&command(&exe));
            }
        }
    }
}

/// The Run value names an exe that isn't there any more.
fn stale(run: &str) -> bool {
    !std::path::Path::new(run.trim().trim_matches('"')).exists()
}

fn exe() -> Option<String> {
    std::env::current_exe().ok().map(|p| p.to_string_lossy().into_owned())
}

/// The Run value: the exe's path in quotes (paths can have spaces).
fn command(exe: &str) -> String {
    format!("\"{exe}\"")
}

/// StartupApproved data: the first byte's low bit set means "disabled in Task Manager".
fn approved(data: &[u8]) -> bool {
    data.first().is_none_or(|b| b & 1 == 0)
}

/// UTF-16LE registry string bytes -> String (without the trailing NUL).
pub(crate) fn text(data: &[u8]) -> String {
    let wide: Vec<u16> = data.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect();
    String::from_utf16_lossy(&wide).trim_end_matches('\0').to_string()
}

pub(crate) unsafe fn read(key: PCWSTR, name: PCWSTR) -> Option<Vec<u8>> {
    let mut size = 0u32;
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_BINARY;
    if RegGetValueW(HKEY_CURRENT_USER, key, name, flags, None, None, Some(&mut size)).is_err() {
        return None;
    }
    let mut data = vec![0u8; size as usize];
    RegGetValueW(HKEY_CURRENT_USER, key, name, flags, None, Some(data.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
    data.truncate(size as usize);
    Some(data)
}

unsafe fn write(value: &str) {
    write_text(RUN, NAME, value);
}

/// Note a text in the registry, for this user.
pub(crate) unsafe fn write_text(key: PCWSTR, name: PCWSTR, value: &str) {
    let wide: Vec<u16> = value.encode_utf16().chain(Some(0)).collect();
    let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2);
    let _ = RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_SZ.0, Some(bytes.as_ptr().cast()), bytes.len() as u32);
}

unsafe fn delete(key: PCWSTR, name: PCWSTR) {
    let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, key, name);
}

#[cfg(test)]
#[path = "tests/startup.rs"]
mod tests;
