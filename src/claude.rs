//! Claude usage for the Claude page: how much of the session (5-hour) and weekly limits is used.
//!
//! Uses the sign-in Claude Code saves in %USERPROFILE%\.claude\.credentials.json and asks
//! api.anthropic.com, the same way Claude Code's /usage does. When the token has expired we
//! refresh it and write the new pair back (refresh tokens rotate, so Claude Code needs it too).
//! A background thread polls every 30 s while the page is open or the Claude app is focused,
//! every 5 minutes otherwise (for the 90% pop-up). When Anthropic rate-limits us it keeps the
//! numbers it last fetched itself and tries again a minute later. It never reads stored copies.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// The Claude feature is switched off for now: the usage endpoint kept answering 429 (rate
/// limited) for this sign-in. Off = no page, no closed-notch status, no pop-up, and no network
/// requests at all. Flip to true to bring it back.
pub const ENABLED: bool = true;

/// Posted to the notch window after each poll.
pub const WM_CLAUDE_UPDATE: u32 = WM_APP + 13;

const CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum State {
    #[default]
    Loading,
    Ok,
    /// No usable Claude Code sign-in.
    NoLogin,
    /// Network or server trouble; the last good numbers stay.
    Error,
    /// Signed in, but the account has no session or weekly limits to show.
    NoLimits,
}

#[derive(Clone, Default, Debug, PartialEq)]
pub struct Usage {
    /// (used 0–1, resets at in Unix seconds; 0 when unknown)
    pub session: Option<(f32, i64)>,
    pub weekly: Option<(f32, i64)>,
    pub state: State,
    /// "Pro", "Max 5x"… from Claude Code's sign-in; empty when unknown.
    pub plan: String,
    /// Unix seconds of the last good reply (0 before the first).
    pub updated: i64,
}

pub struct Monitor {
    usage: Arc<Mutex<Usage>>,
    fast: Arc<AtomicBool>,
    wake: Sender<()>,
}

impl Monitor {
    pub fn start(notify: HWND) -> Monitor {
        let usage = Arc::new(Mutex::new(Usage::default()));
        let fast = Arc::new(AtomicBool::new(false));
        let (wake, wakeup) = channel();
        let (u, f) = (usage.clone(), fast.clone());
        let notify = notify.0 as isize;
        if ENABLED {
            let _ = std::thread::Builder::new().name("claude".into()).spawn(move || run(u, f, wakeup, notify));
        }
        Monitor { usage, fast, wake }
    }

    pub fn get(&self) -> Usage {
        self.usage.lock().map(|u| u.clone()).unwrap_or_default()
    }

    /// Poll more often while the Claude page shows (and right away when it opens).
    pub fn set_fast(&self, fast: bool) {
        if self.fast.swap(fast, Ordering::SeqCst) != fast && fast {
            let _ = self.wake.send(());
        }
    }
}

/// Is this window the Claude desktop app (claude.exe)?
pub fn is_claude_window(hwnd: HWND) -> bool {
    use windows::core::PWSTR;
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(process);
        ok && is_claude_exe(&String::from_utf16_lossy(&buf[..len as usize]))
    }
}

pub(crate) fn is_claude_exe(path: &str) -> bool {
    path.rsplit(['\\', '/']).next().is_some_and(|name| name.eq_ignore_ascii_case("claude.exe"))
}

/// Claude Code is signed in with a Claude account on this PC (the page hides otherwise;
/// API-key sign-ins have no plan limits to show).
pub fn present() -> bool {
    ENABLED && creds_path().and_then(|p| std::fs::read_to_string(p).ok()).is_some_and(|t| t.contains("\"claudeAiOauth\""))
}

fn creds_path() -> Option<PathBuf> {
    Some(Path::new(&std::env::var_os("USERPROFILE")?).join(".claude").join(".credentials.json"))
}

fn run(usage: Arc<Mutex<Usage>>, fast: Arc<AtomicBool>, wakeup: Receiver<()>, notify: isize) {
    let mut last: Option<Instant> = None;
    let mut strikes = 0; // rate-limited replies in a row
    loop {
        let period = poll_every(fast.load(Ordering::SeqCst), strikes);
        // Opening the page again soon after a poll doesn't poll again (nor while backing off).
        if last.is_none_or(|l| l.elapsed() >= poll_every(true, strikes)) {
            let old = usage.lock().map(|u| u.clone()).unwrap_or_default();
            let (new, limited) = poll(&old);
            strikes = if limited { (strikes + 1).min(4) } else { 0 };
            last = Some(Instant::now());
            if let Ok(mut u) = usage.lock() {
                *u = new;
            }
            unsafe {
                let _ = PostMessageW(Some(HWND(notify as *mut _)), WM_CLAUDE_UPDATE, WPARAM(0), LPARAM(0));
            }
        }
        let wait = period.saturating_sub(last.map_or(Duration::ZERO, |l| l.elapsed()));
        match wakeup.recv_timeout(wait) {
            Ok(()) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// Time between polls: 3 min while the page is open or the Claude app is focused, 10 min
/// otherwise. After a rate-limited reply: 15 min, doubling for each one in a row, at most an
/// hour. (Polling every 30-60 s got the sign-in refused for 25+ minutes on 2026-11-29: Claude
/// Code checks the same address, and the limit is shared.)
pub(crate) fn poll_every(fast: bool, strikes: u32) -> Duration {
    if strikes > 0 {
        return Duration::from_secs(((15 * 60u64) << (strikes - 1).min(2)).min(60 * 60));
    }
    Duration::from_secs(if fast { 3 * 60 } else { 10 * 60 })
}

fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

/// One round, plus the plan name from the sign-in; true when Anthropic rate-limited us
/// (our last numbers then stay as they were, not shown as a failure).
fn poll(old: &Usage) -> (Usage, bool) {
    // Rate-limited: keep the numbers we fetched ourselves.
    let (mut usage, limited) = fetch(old).map_or_else(|| (old.clone(), true), |usage| (usage, false));
    if let Some(text) = creds_path().and_then(|p| std::fs::read_to_string(p).ok()) {
        if let Some(at) = text.find("\"claudeAiOauth\"") {
            let o = &text[at..];
            usage.plan = plan_name(field(o, "subscriptionType").unwrap_or(""), field(o, "rateLimitTier").unwrap_or(""));
        }
    }
    let now = now_ms() / 1000;
    (usage.session, usage.weekly) = (expire(usage.session, now), expire(usage.weekly, now));
    (usage, limited)
}

/// A window whose reset time has passed starts again from 0% (kept numbers can outlive it).
pub(crate) fn expire(window: Window, now: i64) -> Window {
    window.map(|(used, reset)| if reset > 0 && reset <= now { (0.0, 0) } else { (used, reset) })
}

/// "pro" → "Pro"; "max" with a "…_20x" tier → "Max 20x".
pub(crate) fn plan_name(kind: &str, tier: &str) -> String {
    let mut name: String = kind.chars().take(1).flat_map(char::to_uppercase).chain(kind.chars().skip(1)).collect();
    if let Some(x) = tier.rsplit('_').next().filter(|t| t.ends_with('x') && t[..t.len() - 1].parse::<u32>().is_ok()) {
        name = format!("{name} {x}");
    }
    name
}

/// Token (refreshed if needed), then the usage request. None when rate-limited (429).
fn fetch(old: &Usage) -> Option<Usage> {
    let keep = |state| Some(Usage { state, ..old.clone() });
    let Some(path) = creds_path() else { return keep(State::NoLogin) };
    let Ok(text) = std::fs::read_to_string(&path) else { return keep(State::NoLogin) };
    let Some((token, refresh, expires)) = oauth(&text) else { return keep(State::NoLogin) };
    let mut token = token.to_string();
    let mut refreshed = false;
    if expires <= now_ms() + 60_000 {
        match refresh_token(&path, refresh) {
            Ok(t) => (token, refreshed) = (t, true),
            Err(state) => return keep(state),
        }
    }
    loop {
        let auth = format!("Authorization: Bearer {token}\r\nanthropic-beta: oauth-2025-04-20\r\n");
        match https("GET", "api.anthropic.com", "/api/oauth/usage", &auth, "") {
            Some((200, body)) => {
                let (session, weekly) = parse_usage(&body);
                if session.is_none() && weekly.is_none() {
                    // A real reply without limit windows (not an error page): nothing to track.
                    let state = if body.contains("\"five_hour\"") || body.contains("\"seven_day\"") { State::NoLimits } else { State::Error };
                    return Some(Usage { session: None, weekly: None, state, plan: old.plan.clone(), updated: now_ms() / 1000 });
                }
                return Some(Usage { session, weekly, state: State::Ok, plan: old.plan.clone(), updated: now_ms() / 1000 });
            }
            // Revoked early, or Claude Code rotated it under us: refresh once and retry.
            Some((401, _)) if !refreshed => {
                let Some(text) = std::fs::read_to_string(&path).ok() else { return keep(State::NoLogin) };
                let Some((_, refresh, _)) = oauth(&text) else { return keep(State::NoLogin) };
                match refresh_token(&path, refresh) {
                    Ok(t) => (token, refreshed) = (t, true),
                    Err(state) => return keep(state),
                }
            }
            Some((401, _)) => return keep(State::NoLogin),
            Some((429, _)) => return None,
            _ => return keep(State::Error),
        }
    }
}

/// (access token, refresh token, expires at in ms) from the credentials file.
fn oauth(text: &str) -> Option<(&str, &str, i64)> {
    let o = &text[text.find("\"claudeAiOauth\"")?..];
    Some((field(o, "accessToken")?, field(o, "refreshToken")?, field(o, "expiresAt")?.parse().ok()?))
}

/// Swap the old token for a new pair and save it for Claude Code too.
fn refresh_token(path: &Path, refresh: &str) -> Result<String, State> {
    let body = format!(r#"{{"grant_type":"refresh_token","refresh_token":"{refresh}","client_id":"{CLIENT_ID}"}}"#);
    let (status, reply) = https("POST", "platform.claude.com", "/v1/oauth/token", "Content-Type: application/json\r\n", &body).ok_or(State::Error)?;
    if status == 400 || status == 401 {
        return Err(State::NoLogin); // refresh token is dead: sign in to Claude Code again
    }
    if status != 200 {
        return Err(State::Error);
    }
    let access = field(&reply, "access_token").ok_or(State::Error)?;
    let new_refresh = field(&reply, "refresh_token").unwrap_or(refresh);
    let expires_in: i64 = field(&reply, "expires_in").and_then(|v| v.parse().ok()).unwrap_or(3600);
    let expires = now_ms() + expires_in * 1000;
    // Re-read right before writing: if Claude Code refreshed meanwhile, its file wins.
    let text = std::fs::read_to_string(path).map_err(|_| State::Error)?;
    let Some((_, current, _)) = oauth(&text) else { return Err(State::NoLogin) };
    if current != refresh {
        return Ok(access.to_string());
    }
    let updated = update_creds(&text, access, new_refresh, expires).ok_or(State::Error)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, updated).map_err(|_| State::Error)?;
    std::fs::rename(&tmp, path).map_err(|_| State::Error)?;
    Ok(access.to_string())
}

/// The credentials text with only claudeAiOauth's three values replaced.
fn update_creds(text: &str, access: &str, refresh: &str, expires: i64) -> Option<String> {
    let start = text.find("\"claudeAiOauth\"")?;
    let mut out = text.to_string();
    for (key, value) in [("accessToken", access.to_string()), ("refreshToken", refresh.to_string()), ("expiresAt", expires.to_string())] {
        let (at, len) = value_span(&out[start..], key)?;
        out.replace_range(start + at..start + at + len, &value);
    }
    Some(out)
}

/// Where `"key": value` keeps its value inside `json` (byte offset, length; strings without quotes).
fn value_span(json: &str, key: &str) -> Option<(usize, usize)> {
    let k = json.find(&format!("\"{key}\""))? + key.len() + 2;
    let rest = &json[k..];
    let colon = rest.find(|c: char| !c.is_whitespace())?;
    if !rest[colon..].starts_with(':') {
        return None;
    }
    let after = &rest[colon + 1..];
    let skip = after.find(|c: char| !c.is_whitespace())?;
    let start = k + colon + 1 + skip;
    let v = &json[start..];
    if let Some(s) = v.strip_prefix('"') {
        Some((start + 1, s.find('"')?))
    } else {
        Some((start, v.find(|c: char| c == ',' || c == '}' || c == ']' || c.is_whitespace()).unwrap_or(v.len())))
    }
}

/// A plain value from flat JSON: the first `"key": value`; None for null.
pub(crate) fn field<'a>(json: &'a str, key: &str) -> Option<&'a str> {
    let (at, len) = value_span(json, key)?;
    let v = &json[at..at + len];
    (v != "null").then_some(v)
}

/// One limit window: (used 0–1, resets at in Unix seconds), None when absent.
type Window = Option<(f32, i64)>;

/// The session and weekly windows from a usage reply.
pub(crate) fn parse_usage(json: &str) -> (Window, Window) {
    (window(json, "five_hour"), window(json, "seven_day"))
}

fn window(json: &str, key: &str) -> Window {
    let (at, _) = value_span(json, key)?;
    let o = json[at..].strip_prefix('{')?; // null: no data for this window
    let o = &o[..o.find('}')?];
    let used: f32 = field(o, "utilization")?.parse().ok()?;
    let reset = field(o, "resets_at").and_then(iso_secs).unwrap_or(0);
    Some(((used / 100.0).clamp(0.0, 1.0), reset))
}

/// "2025-11-29T14:00:00.123+00:00" (or …Z) → Unix seconds.
pub(crate) fn iso_secs(s: &str) -> Option<i64> {
    let num = |r: std::ops::Range<usize>| s.get(r)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, sec) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let mut rest = s.get(19..)?;
    if let Some(r) = rest.strip_prefix('.') {
        rest = r.trim_start_matches(|c: char| c.is_ascii_digit());
    }
    let offset = match rest.as_bytes().first() {
        None | Some(b'Z') => 0,
        Some(&sign) => {
            let (oh, om) = (rest.get(1..3)?.parse::<i64>().ok()?, rest.get(4..6)?.parse::<i64>().ok()?);
            (oh * 3600 + om * 60) * if sign == b'-' { -1 } else { 1 }
        }
    };
    Some(civil(y, mo, d) + h * 3600 + mi * 60 + sec - offset)
}

/// Unix seconds at midnight of a date (Howard Hinnant's days_from_civil).
fn civil(y: i64, mo: i64, d: i64) -> i64 {
    let y = if mo <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (mo + if mo > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    (era * 146097 + doe - 719468) * 86400
}

/// Seconds the local clock is ahead of UTC (for "resets Mon 14:00").
pub fn local_offset() -> i64 {
    use windows::Win32::System::SystemInformation::{GetLocalTime, GetSystemTime};
    let secs = |t: windows::Win32::Foundation::SYSTEMTIME| civil(t.wYear as i64, t.wMonth as i64, t.wDay as i64) + t.wHour as i64 * 3600 + t.wMinute as i64 * 60;
    let (local, utc) = unsafe { (GetLocalTime(), GetSystemTime()) };
    secs(local) - secs(utc)
}

/// A small HTTPS request; (status, body) or None when the network fails.
pub(crate) fn https(method: &str, host: &str, path: &str, headers: &str, body: &str) -> Option<(u32, String)> {
    unsafe {
        let session = WinHttpOpen(w!("OpenNotch"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if session.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(session, 10_000, 10_000, 10_000, 15_000);
        let result = (|| {
            let connect = WinHttpConnect(session, &HSTRING::from(host), 443, 0);
            if connect.is_null() {
                return None;
            }
            let request = WinHttpOpenRequest(connect, &HSTRING::from(method), &HSTRING::from(path), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE);
            let out = (!request.is_null()).then(|| send(request, headers, body)).flatten();
            if !request.is_null() {
                let _ = WinHttpCloseHandle(request);
            }
            let _ = WinHttpCloseHandle(connect);
            out
        })();
        let _ = WinHttpCloseHandle(session);
        result
    }
}

unsafe fn send(request: *mut core::ffi::c_void, headers: &str, body: &str) -> Option<(u32, String)> {
    let headers: Vec<u16> = headers.encode_utf16().collect();
    let data = body.as_bytes();
    let ptr = (!data.is_empty()).then_some(data.as_ptr() as *const core::ffi::c_void);
    WinHttpSendRequest(request, Some(&headers), ptr, data.len() as u32, data.len() as u32, 0).ok()?;
    WinHttpReceiveResponse(request, std::ptr::null_mut()).ok()?;
    let (mut status, mut size) = (0u32, 4u32);
    WinHttpQueryHeaders(request, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut u32 as *mut _), &mut size, std::ptr::null_mut()).ok()?;
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let mut read = 0u32;
        WinHttpReadData(request, chunk.as_mut_ptr() as *mut _, chunk.len() as u32, &mut read).ok()?;
        if read == 0 || bytes.len() > 1 << 20 {
            break;
        }
        bytes.extend_from_slice(&chunk[..read as usize]);
    }
    Some((status, String::from_utf8_lossy(&bytes).into_owned()))
}

/// Window lengths, for the pace marker.
pub const SESSION_SECS: i64 = 5 * 3600;
pub const WEEK_SECS: i64 = 7 * 86_400;

/// A local time: "22:10" within the next day, else "Sat 18:30".
pub(crate) fn clock_text(now: i64, at: i64, local_offset: i64) -> String {
    let local = at + local_offset;
    let mins = local.rem_euclid(86_400) / 60;
    let time = format!("{:02}:{:02}", mins / 60, mins % 60);
    if at - now < 86_400 {
        return time;
    }
    let day = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][local.div_euclid(86_400).rem_euclid(7) as usize];
    format!("{day} {time}")
}

/// "22:10 · in 4 h 25 min", or "Sat 18:30 · in 6 d 0 h".
pub(crate) fn resets_text(now: i64, at: i64, local_offset: i64) -> String {
    if at <= 0 {
        return String::new();
    }
    let left = (at - now).max(0);
    let span = if left < 3600 {
        format!("{} min", (left + 59) / 60)
    } else if left < 86_400 {
        format!("{} h {} min", left / 3600, left % 3600 / 60)
    } else {
        format!("{} d {} h", left / 86_400, left % 86_400 / 3600)
    };
    format!("{} · in {span}", clock_text(now, at, local_offset))
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Pace {
    /// Using well under the time that has passed.
    Plenty,
    Steady,
    /// Running ahead: at this rate the window ends this full (0.8–1).
    Ahead(f32),
    /// At this rate the limit is hit at this time, before the reset.
    RunsOut(i64),
}

/// How far through the window we are (0–1, for the marker) and how usage keeps up with it.
pub(crate) fn pace(used: f32, reset: i64, len: i64, now: i64) -> Option<(f32, Pace)> {
    if reset <= 0 {
        return None;
    }
    let start = reset - len;
    let elapsed = ((now - start) as f32 / len as f32).clamp(0.0, 1.0);
    // Straight-line projection: how full the window ends at the rate so far.
    let projected = if elapsed > 0.0 { used / elapsed } else { 0.0 };
    let pace = if used <= elapsed * 0.5 {
        Pace::Plenty
    } else if elapsed < 0.05 || projected <= 0.8 {
        Pace::Steady // too early to project, or comfortably under
    } else if projected < 1.0 {
        Pace::Ahead(projected)
    } else {
        Pace::RunsOut(start + ((now - start) as f64 / used as f64) as i64)
    };
    Some((elapsed, pace))
}

/// "3 min ago" for the last good update; empty before the first.
pub(crate) fn ago_text(now: i64, updated: i64) -> String {
    if updated <= 0 {
        return String::new();
    }
    match (now - updated).max(0) {
        d if d < 60 => "just now".to_string(),
        d if d < 3600 => format!("{} min ago", d / 60),
        d => format!("{} h ago", d / 3600),
    }
}

/// Reset times a pop-up was already shown for; true when one should show now.
pub(crate) fn should_warn(usage: &Usage, warned: &mut (i64, i64)) -> bool {
    let mut warn = false;
    for (window, seen) in [(usage.session, &mut warned.0), (usage.weekly, &mut warned.1)] {
        if let Some((used, reset)) = window {
            if used >= 0.9 && *seen != reset {
                *seen = reset;
                warn = true;
            }
        }
    }
    warn
}

#[cfg(test)]
#[path = "tests/claude.rs"]
mod tests;
