//! Clock, date and battery, formatted the way Windows is set up (12/24-hour, language).

use windows::core::{w, PCWSTR};

use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::GetLocalTime;

pub struct Clock {
    /// "1:08" (no AM/PM)
    pub short: String,
    /// "AM" / "PM", or empty on a 24-hour clock.
    pub marker: String,
    /// "Thursday"
    pub weekday: String,
    /// "THU"
    pub weekday_short: String,
    /// "26"
    pub day: String,
    /// "November"
    pub month: String,
}

#[derive(Clone, Copy, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
    pub saver: bool,
    /// Windows' estimate of time left on battery, in seconds (not while charging).
    pub seconds_left: Option<u32>,
}

pub fn now() -> SYSTEMTIME {
    unsafe { GetLocalTime() }
}

/// How long Windows has been running.
pub fn uptime_secs() -> u64 {
    unsafe { windows::Win32::System::SystemInformation::GetTickCount64() / 1000 }
}

/// What time it will be after `wait`, as Windows writes it.
pub fn time_in(wait: std::time::Duration) -> String {
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToFileTime};
    let (from, mut file, mut to) = (now(), Default::default(), SYSTEMTIME::default());
    unsafe {
        if SystemTimeToFileTime(&from, &mut file).is_err() {
            return String::new();
        }
        let ticks = ((file.dwHighDateTime as u64) << 32 | file.dwLowDateTime as u64) + (wait.as_nanos() / 100) as u64;
        (file.dwHighDateTime, file.dwLowDateTime) = ((ticks >> 32) as u32, ticks as u32);
        let _ = FileTimeToSystemTime(&file, &mut to);
        time_of(&to)
    }
}

/// That time of day, as Windows writes it.
pub fn time_of(t: &SYSTEMTIME) -> String {
    let mut buffer = [0u16; 64];
    // SAFETY: fills the buffer it's given.
    let n = unsafe { GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(t), PCWSTR::null(), Some(&mut buffer)) };
    text(&buffer, n)
}

/// A date in Windows' words, by one of its patterns.
pub fn date_of(t: &SYSTEMTIME, pattern: PCWSTR) -> String {
    let mut buffer = [0u16; 64];
    // SAFETY: fills the buffer it's given.
    let n = unsafe { GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), Some(t), pattern, Some(&mut buffer), PCWSTR::null()) };
    text(&buffer, n)
}

/// Milliseconds until the next minute starts (plus a little margin).
pub fn ms_to_next_minute() -> u32 {
    let t = now();
    (60_000 - (t.wSecond as u32 * 1000 + t.wMilliseconds as u32)).max(1) + 30
}

pub fn clock() -> Clock {
    let t = now();
    unsafe {
        let time = |flags: TIME_FORMAT_FLAGS| {
            let mut buffer = [0u16; 64];
            let n = GetTimeFormatEx(PCWSTR::null(), flags, Some(&t), PCWSTR::null(), Some(&mut buffer));
            text(&buffer, n)
        };
        // An explicit "tt" gives AM/PM even on a 24-hour clock, so ask only if the format uses it.
        let marker = {
            let mut format = [0u16; 80];
            let n = GetLocaleInfoEx(PCWSTR::null(), LOCALE_STIMEFORMAT, Some(&mut format));
            if text(&format, n).contains('t') {
                let mut buffer = [0u16; 16];
                let n = GetTimeFormatEx(PCWSTR::null(), TIME_FORMAT_FLAGS(0), Some(&t), w!("tt"), Some(&mut buffer));
                text(&buffer, n)
            } else {
                String::new()
            }
        };
        let date = |format: PCWSTR| {
            let mut buffer = [0u16; 64];
            let n = GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), Some(&t), format, Some(&mut buffer), PCWSTR::null());
            text(&buffer, n)
        };
        Clock {
            short: time(TIME_NOSECONDS | TIME_NOTIMEMARKER).trim().to_string(),
            marker: marker.trim().to_string(),
            weekday: date(w!("dddd")),
            weekday_short: date(w!("ddd")).trim_end_matches('.').to_uppercase(),
            day: date(w!("d")),
            month: date(w!("MMMM")),
        }
    }
}

fn text(buffer: &[u16], written: i32) -> String {
    // `written` includes the terminating null.
    let len = (written.max(1) as usize - 1).min(buffer.len());
    String::from_utf16_lossy(&buffer[..len])
}

/// None on PCs without a battery.
pub fn battery() -> Option<Battery> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status).ok()? };
    // 128 = no battery, 255 = unknown.
    if status.BatteryFlag & 128 != 0 || status.BatteryFlag == 255 || status.BatteryLifePercent > 100 {
        return None;
    }
    Some(Battery {
        percent: status.BatteryLifePercent,
        charging: status.ACLineStatus == 1,
        saver: status.SystemStatusFlag == 1,
        // u32::MAX means "unknown" (e.g. while charging or just after unplugging).
        seconds_left: (status.ACLineStatus != 1 && status.BatteryLifeTime != u32::MAX && status.BatteryLifeTime > 0)
            .then_some(status.BatteryLifeTime),
    })
}

/// Is Windows set up for a country that measures in miles and Fahrenheit?
pub fn uses_fahrenheit() -> bool {
    let mut buffer = [0u16; 4];
    // SAFETY: fills the buffer it's given.
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_IMEASURE, Some(&mut buffer)) };
    text(&buffer, n) == "1"
}

/// The first Windows 11. OpenNotch isn't for older ones.
pub const WINDOWS_11: u32 = 22_000;

/// Which Windows this is: 26100, and how far it's updated.
pub fn windows_build() -> (u32, u32) {
    use windows::Win32::System::Registry::*;
    const HERE: PCWSTR = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let (mut build, mut long, mut more, mut four) = ([0u16; 16], 32u32, 0u32, 4u32);
    // SAFETY: each is read into what's as large as it's said to be.
    unsafe {
        let _ = RegGetValueW(HKEY_LOCAL_MACHINE, HERE, w!("CurrentBuildNumber"), RRF_RT_REG_SZ, None, Some(build.as_mut_ptr().cast()), Some(&mut long));
        let _ = RegGetValueW(HKEY_LOCAL_MACHINE, HERE, w!("UBR"), RRF_RT_REG_DWORD, None, Some((&raw mut more).cast()), Some(&mut four));
    }
    (String::from_utf16_lossy(build.split(|c| *c == 0).next().unwrap_or_default()).parse().unwrap_or(0), more)
}

/// How times and dates are written here: with am and pm, and with the month first.
pub fn writes() -> (bool, bool) {
    let ask = |what| {
        let mut buffer = [0u16; 80];
        // SAFETY: fills the buffer it's given.
        let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), what, Some(&mut buffer)) };
        text(&buffer, n)
    };
    (ask(LOCALE_STIMEFORMAT).contains('t'), ask(LOCALE_SSHORTDATE).to_lowercase().starts_with('m'))
}

/// Windows' first day of the week, 0 = Sunday.
pub fn first_weekday() -> i32 {
    let mut buffer = [0u16; 4];
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_IFIRSTDAYOFWEEK, Some(&mut buffer)) };
    // Windows counts from Monday = 0.
    text(&buffer, n).parse::<i32>().map_or(0, |d| (d + 1) % 7)
}

/// A date formatted in Windows' language.
fn date_text(year: i32, month: i32, day: i32, format: PCWSTR) -> String {
    let date = SYSTEMTIME { wYear: year as u16, wMonth: month as u16, wDay: day as u16, ..Default::default() };
    let mut buffer = [0u16; 64];
    let n = unsafe { GetDateFormatEx(PCWSTR::null(), ENUM_DATE_FORMATS_FLAGS(0), Some(&date), format, Some(&mut buffer), PCWSTR::null()) };
    text(&buffer, n)
}

/// "Thu"
pub fn weekday_short(t: &SYSTEMTIME) -> String {
    date_text(t.wYear as i32, t.wMonth as i32, t.wDay as i32, w!("ddd"))
}

/// "December"
pub fn month_name(year: i32, month: i32) -> String {
    date_text(year, month, 1, w!("MMMM"))
}

/// A weekday's first letter (0 = Sunday).
pub fn weekday_letter(day: i32) -> String {
    // 2 January 2000 was a Sunday.
    date_text(2000, 1, 2 + day, w!("ddd")).chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default()
}
