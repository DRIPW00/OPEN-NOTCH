//! Most of Windows' DLLs load when something in them is first called (build.rs lists them). If one
//! isn't on this PC (Windows N has no Media Foundation), the calls into it fail like any other,
//! where without this they'd end the app.

use std::ffi::{c_char, c_void, CStr};

use windows::core::PCSTR;
use windows::Win32::Foundation::E_FAIL;
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, LoadLibraryExA, LOAD_LIBRARY_SEARCH_SYSTEM32};

/// In these, 0 says that it failed; in the others anything but 0 does.
const ZERO_FAILS: [&str; 7] = ["bluetoothapis.dll", "crypt32.dll", "magnification.dll", "powrprof.dll", "version.dll", "winhttp.dll", "winmm.dll"];

/// The start of Windows' DelayLoadInfo.
#[repr(C)]
struct Missing {
    size: u32,
    about: *const c_void,
    place: *const c_void,
    dll: *const c_char,
}

type Hook = unsafe extern "system" fn(u32, *const Missing) -> isize;
const LOADING: u32 = 1;
const NO_DLL: u32 = 3;
const NO_FUNCTION: u32 = 4;

/// The linker's helper finds these by their names.
#[used]
#[export_name = "__pfnDliNotifyHook2"]
static ON_LOAD: Option<Hook> = Some(on_load);

/// From Windows' own folder only: one beside the exe (in Downloads, say) may be anybody's. If it
/// isn't there, ours is as good as none (`on_missing`); without an answer the search would go on.
unsafe extern "system" fn on_load(what: u32, info: *const Missing) -> isize {
    if what != LOADING {
        return 0;
    }
    let dll = LoadLibraryExA(PCSTR((*info).dll.cast()), None, LOAD_LIBRARY_SEARCH_SYSTEM32);
    dll.or_else(|_| GetModuleHandleW(None)).map_or(0, |m| m.0 as isize)
}

#[used]
#[export_name = "__pfnDliFailureHook2"]
static ON_MISSING: Option<Hook> = Some(on_missing);

unsafe extern "system" fn on_missing(what: u32, info: *const Missing) -> isize {
    match what {
        // Any module will do: what's looked for isn't in ours, so it asks again, for the function.
        NO_DLL => GetModuleHandleW(None).map_or(0, |ours| ours.0 as isize),
        NO_FUNCTION if zero_fails(&CStr::from_ptr((*info).dll).to_string_lossy()) => zero as *const () as isize,
        NO_FUNCTION => failed as *const () as isize,
        _ => 0,
    }
}

fn zero_fails(dll: &str) -> bool {
    ZERO_FAILS.iter().any(|d| d.eq_ignore_ascii_case(dll))
}

extern "system" fn zero() -> isize {
    0
}

extern "system" fn failed() -> isize {
    E_FAIL.0 as isize
}

#[cfg(test)]
#[path = "tests/late.rs"]
mod tests;
