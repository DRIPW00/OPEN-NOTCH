//! Days and times: between your clock and the world's, and out of what you type ("call mum
//! tomorrow 5pm"). Local time is counted in seconds from the first day of year 1.

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::*;

use crate::calendar::{day_number, days_in, weekday};

pub(crate) const DAY: i64 = 86_400;
const HOUR: i64 = 3600;
/// From 1601, in 100 ns, to 1970.
const EPOCH: i64 = 11_644_473_600;
/// A day without a time means this one.
const MORNING: i64 = 9 * HOUR;
const EVENING: i64 = 20 * HOUR;

pub(crate) fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

pub(crate) fn local(y: i32, m: i32, d: i32, secs: i64) -> i64 {
    day_number(y, m, d) as i64 * DAY + secs
}

/// The date of a local time.
pub(crate) fn date(at: i64) -> (i32, i32, i32) {
    let n = at.div_euclid(DAY) as i32;
    let mut y = (n as i64 * 400 / 146_097) as i32 + 1;
    while day_number(y, 1, 1) > n {
        y -= 1;
    }
    while day_number(y + 1, 1, 1) <= n {
        y += 1;
    }
    let m = (1..=12).rev().find(|m| day_number(y, *m, 1) <= n).unwrap_or(1);
    (y, m, n - day_number(y, m, 1) + 1)
}

pub(crate) fn system(at: i64) -> SYSTEMTIME {
    let ((y, m, d), secs) = (date(at), at.rem_euclid(DAY));
    SYSTEMTIME { wYear: y as u16, wMonth: m as u16, wDay: d as u16, wDayOfWeek: weekday(y, m, d) as u16, wHour: (secs / HOUR) as u16, wMinute: (secs / 60 % 60) as u16, wSecond: (secs % 60) as u16, wMilliseconds: 0 }
}

pub(crate) fn from_system(t: &SYSTEMTIME) -> i64 {
    local(t.wYear as i32, t.wMonth as i32, t.wDay as i32, t.wHour as i64 * HOUR + t.wMinute as i64 * 60 + t.wSecond as i64)
}

/// Local time (or `zone`'s) at a moment of the world's.
pub(crate) fn local_of(unix: i64, zone: Option<&DYNAMIC_TIME_ZONE_INFORMATION>) -> i64 {
    let ticks = ((unix + EPOCH) * 10_000_000) as u64;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut there) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    // SAFETY: plain sums of Windows'.
    unsafe {
        let _ = FileTimeToSystemTime(&file, &mut utc);
        let _ = SystemTimeToTzSpecificLocalTimeEx(zone.map(|z| z as *const _), &utc, &mut there);
    }
    from_system(&there)
}

/// ...and the way back.
pub(crate) fn unix_of(at: i64, zone: Option<&DYNAMIC_TIME_ZONE_INFORMATION>) -> i64 {
    let mut utc = SYSTEMTIME::default();
    // SAFETY: as above.
    unsafe {
        let _ = TzSpecificLocalTimeToSystemTimeEx(zone.map(|z| z as *const _), &system(at), &mut utc);
    }
    from_system(&utc) - local(1970, 1, 1, 0)
}

const DAYS: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
const MONTHS: [&str; 12] = ["january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november", "december"];

/// A name of `list`, whole or by its first letters. (whole)
fn named(word: &str, list: &[&str]) -> Option<(usize, bool)> {
    let at = list.iter().position(|n| *n == word || word.len() >= 3 && n.starts_with(word) && word.len() <= 4)?;
    Some((at, list[at] == word))
}

/// "5pm", "5:30 pm", "17:00", "noon": seconds into the day, and how many words it took.
pub(crate) fn clock(words: &[&str]) -> Option<(i64, usize)> {
    let word = words.first()?.to_lowercase();
    match word.as_str() {
        "noon" | "midday" => return Some((12 * HOUR, 1)),
        "midnight" => return Some((0, 1)),
        _ => {}
    }
    let half = |t: &str| match t {
        "am" | "a.m." => Some(0),
        "pm" | "p.m." => Some(12),
        _ => None,
    };
    let end = word.find(|c: char| !c.is_ascii_digit() && c != ':' && c != '.').unwrap_or(word.len());
    let (digits, tail) = (word[..end].trim_end_matches('.'), &word[end..]);
    let (add, used) = match half(tail) {
        Some(add) => (Some(add), 1),
        None if tail.is_empty() => match words.get(1).and_then(|w| half(&w.to_lowercase())) {
            Some(add) => (Some(add), 2),
            None => (None, 1),
        },
        None => return None,
    };
    let (h, m) = match digits.split_once([':', '.']) {
        Some((h, m)) if m.len() == 2 && (add.is_some() || digits.contains(':')) => (h, m.parse::<i64>().ok()?),
        None if add.is_some() => (digits, 0),
        _ => return None,
    };
    let h: i64 = h.parse().ok()?;
    let h = match add {
        Some(add) if (1..=12).contains(&h) => h % 12 + add,
        None if h < 24 => h,
        _ => return None,
    };
    (m < 60).then_some((h * HOUR + m * 60, used))
}

/// "25 dec", "Dec 25th": month and day.
fn month_day(a: &str, b: &str) -> Option<(i32, i32)> {
    let number = |t: &str| ["st", "nd", "rd", "th"].iter().find_map(|e| t.strip_suffix(e)).unwrap_or(t).parse::<i32>().ok();
    let (m, d) = match (named(a, &MONTHS), named(b, &MONTHS)) {
        (Some((m, _)), None) => (m, number(b)?),
        (None, Some((m, _))) => (m, number(a)?),
        _ => return None,
    };
    let m = m as i32 + 1;
    (1..=days_in(2024, m)).contains(&d).then_some((m, d))
}

/// What there is to do, and when, out of what was typed at `now` (local).
pub(crate) fn read(text: &str, now: i64) -> (String, Option<i64>) {
    let words: Vec<&str> = text.split_whitespace().collect();
    let low: Vec<String> = words.iter().map(|w| w.trim_end_matches([',', ';', '!', '?']).to_lowercase()).collect();
    let low: Vec<&str> = low.iter().map(String::as_str).collect();
    let mut used = vec![false; words.len()];
    let today = now.div_euclid(DAY);
    let (mut time, mut day, mut at) = (None, None, None);
    // "at 5", and "tonight": which half of the day is meant is known once all is read.
    let (mut hour, mut evening) = (None, false);
    // Also the little word before it.
    let take = |used: &mut Vec<bool>, i: usize, n: usize, before: &[&str]| {
        used[i..i + n].fill(true);
        if i > 0 && before.contains(&low[i - 1]) {
            used[i - 1] = true;
        }
    };
    for i in 0..low.len() {
        if used[i] {
            continue;
        }
        if at.is_none() && low[i] == "in" {
            // "in 20 min", "in 2h"
            let Some(first) = low.get(i + 1) else { continue };
            let end = first.find(|c: char| !c.is_ascii_digit()).unwrap_or(first.len());
            let (number, unit, n) = if *first == "a" || *first == "an" { ("1", low.get(i + 2).copied().unwrap_or(""), 3) } else if end == first.len() { (*first, low.get(i + 2).copied().unwrap_or(""), 3) } else { (&first[..end], &first[end..], 2) };
            let each = match unit {
                "m" | "min" | "mins" | "minute" | "minutes" => 60,
                "h" | "hr" | "hrs" | "hour" | "hours" => HOUR,
                "d" | "day" | "days" => DAY,
                "w" | "week" | "weeks" => 7 * DAY,
                _ => continue,
            };
            let Ok(number) = number.parse::<i64>() else { continue };
            if (1..=1000).contains(&number) {
                // Hours are counted in the world's time: clocks may change in between.
                at = Some(if each < DAY { local_of(unix_of(now, None) + number * each, None) } else { now + number * each });
                used[i..i + n].fill(true);
            }
            continue;
        }
        if time.is_none() && hour.is_none() {
            if let Some((secs, n)) = clock(&low[i..]) {
                time = Some(secs);
                take(&mut used, i, n, &["at", "by", "@"]);
                continue;
            }
            if low[i] == "at" {
                if let Some(h) = low.get(i + 1).and_then(|w| w.parse::<i64>().ok()).filter(|h| (1..=12).contains(h)) {
                    hour = Some(h);
                    used[i..i + 2].fill(true);
                    continue;
                }
            }
        }
        if day.is_none() {
            let before = ["on", "next", "this", "by"];
            match low[i] {
                "today" => day = Some(today),
                "tonight" => (day, evening) = (Some(today), true),
                "tomorrow" | "tmrw" | "tmr" => day = Some(today + 1),
                _ => {}
            }
            if day.is_some() {
                take(&mut used, i, 1, &before);
                continue;
            }
            if let Some((m, d)) = low.get(i + 1).and_then(|next| month_day(low[i], next)) {
                let (y, ..) = date(now);
                // The next year that has one: 29 February isn't in each.
                day = (y..y + 9).filter(|y| d <= days_in(*y, m)).map(|y| local(y, m, d, 0) / DAY).find(|n| *n >= today);
                take(&mut used, i, 2, &before);
                continue;
            }
            if let Some((name, whole)) = named(low[i], &DAYS) {
                // "sat" and "sun" are words too: only at the end, after "on", or before a time.
                let sure = whole || i + 1 == low.len() || i > 0 && before.contains(&low[i - 1]) || clock(&low[i + 1..]).is_some();
                if sure {
                    let (y, m, d) = date(now);
                    let ahead = (name as i64 - weekday(y, m, d) as i64).rem_euclid(7);
                    day = Some(today + if ahead == 0 { 7 } else { ahead });
                    take(&mut used, i, 1, &before);
                }
            }
        }
    }
    if let Some(h) = hour {
        let (am, pm) = (h % 12 * HOUR, h % 12 * HOUR + 12 * HOUR);
        // Today: the next one there is. Else what's likely: 1 to 7 are in the afternoon.
        let next = [am, pm].into_iter().find(|s| day.is_none_or(|d| d == today) && today * DAY + s > now);
        time = Some(if evening { if h < 5 || h == 12 { am } else { pm } } else { next.unwrap_or(if h < 8 || h == 12 { pm } else { am }) });
    }
    // "tonight at 1" is after midnight.
    let time = time.map(|t| if evening && t < 5 * HOUR { t + DAY } else { t });
    // No time given: this one, or in an hour if that has passed, but on that day.
    let some_time = |day: i64| (day * DAY + if evening { EVENING } else { MORNING }).max((now + HOUR).min(day * DAY + DAY - 60));
    let due = at.or(match (day, time) {
        (Some(day), Some(time)) => Some(day * DAY + time),
        (Some(day), None) => Some(some_time(day)),
        (None, Some(time)) => Some(today * DAY + time + if today * DAY + time <= now { DAY } else { 0 }),
        _ => None,
    });
    let rest = words.iter().zip(&used).filter(|w| !w.1).map(|w| *w.0).collect::<Vec<_>>().join(" ");
    let rest = rest.trim_end_matches([',', ';', '-']).trim().to_string();
    if due.is_some() && rest.is_empty() { ("Reminder".into(), due) } else { (rest, due) }
}

#[cfg(test)]
#[path = "tests/when.rs"]
mod tests;
