//! Claude usage for the Claude page: how much of the session (5-hour) and weekly limits is used.
//!
//! Uses the sign-in Claude Code saves in %USERPROFILE%\.claude\.credentials.json and asks
//! api.anthropic.com, the same way Claude Code's /usage does. When the token has expired we
//! refresh it and write the new pair back (refresh tokens rotate, so Claude Code needs it too).
//! A background thread polls every 3 minutes while the page is open or the Claude app is focused,
//! every 10 otherwise (for the 90% pop-up). When Anthropic rate-limits us it keeps the numbers it
//! last fetched itself and waits 15 minutes to an hour (`poll_every`). It never reads stored copies.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Networking::WinHttp::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// The Claude feature. Off = no page, no closed-notch status, no pop-up, and no network requests
/// at all (it was off for a while when the usage endpoint kept answering 429, rate limited).
pub const ENABLED: bool = true;

/// Posted to the notch window after each poll.
pub const WM_CLAUDE_UPDATE: u32 = WM_APP + 13;

const CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e";

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum State {
    #[default]
    Loading,
    Ok,
    /// No usable Claude Code sign-in (the Claude app's own is a separate one).
    NoLogin,
    /// Network or server trouble; the last good numbers stay.
    Error,
    /// Signed in, but the account has no session or weekly limits to show.
    NoLimits,
    /// Asked too often before there were any numbers: it's asked again later.
    Busy,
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
    /// Settings > AI.
    on: Arc<AtomicBool>,
    /// Game mode: nothing is asked until it's over.
    rests: Arc<AtomicBool>,
    /// True: only if its time has come.
    wake: Sender<bool>,
}

impl Monitor {
    pub fn start(notify: HWND, on: bool) -> Monitor {
        let on = Arc::new(AtomicBool::new(on));
        let usage = Arc::new(Mutex::new(Usage::default()));
        let fast = Arc::new(AtomicBool::new(false));
        let (wake, wakeup) = channel();
        let rests = Arc::new(AtomicBool::new(false));
        let (u, f, o, r) = (usage.clone(), fast.clone(), on.clone(), rests.clone());
        let notify = notify.0 as isize;
        if ENABLED {
            let _ = std::thread::Builder::new().name("claude".into()).spawn(move || run(u, f, o, r, wakeup, notify));
        }
        Monitor { usage, fast, on, rests, wake }
    }

    pub fn get(&self) -> Usage {
        self.usage.lock().map(|u| u.clone()).unwrap_or_default()
    }

    /// Switched off, nothing is asked.
    pub fn set_on(&self, on: bool) {
        if self.on.swap(on, Ordering::SeqCst) != on && on {
            let _ = self.wake.send(false);
        }
    }

    #[cfg(test)]
    pub(crate) fn is_on(&self) -> bool {
        self.on.load(Ordering::SeqCst)
    }

    /// After it, it's asked again when it would have been anyway: game mode can come and go often.
    pub fn rest(&self, on: bool) {
        self.rests.store(on, Ordering::SeqCst);
        if !on {
            let _ = self.wake.send(true);
        }
    }

    /// There's a new sign-in: ask with it now.
    pub fn again(&self) {
        if let Ok(mut u) = self.usage.lock() {
            u.state = State::Loading;
        }
        let _ = self.wake.send(false);
    }

    /// Poll more often while the Claude page shows (and right away when it opens).
    pub fn set_fast(&self, fast: bool) {
        if self.fast.swap(fast, Ordering::SeqCst) != fast && fast {
            let _ = self.wake.send(false);
        }
    }
}

/// Is this window the Claude desktop app (claude.exe)?
pub fn is_claude_window(hwnd: HWND) -> bool {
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

pub(crate) fn creds_path() -> Option<PathBuf> {
    Some(Path::new(&std::env::var_os("USERPROFILE")?).join(".claude").join(".credentials.json"))
}

fn run(usage: Arc<Mutex<Usage>>, fast: Arc<AtomicBool>, on: Arc<AtomicBool>, rests: Arc<AtomicBool>, wakeup: Receiver<bool>, notify: isize) {
    let Some(path) = creds_path() else { return };
    let mut account = Account { path, unsaved: None, used: None };
    let mut last: Option<Instant> = None;
    let mut strikes = 0; // rate-limited replies in a row
    // The sign-in that was refused (Some(None): there was none). The same one isn't tried again
    // and again, and a new one is noticed at once, also one that came during the poll.
    let mut refused: Option<Option<SignIn>> = None;
    let mut calm = false;
    loop {
        let period = poll_every(fast.load(Ordering::SeqCst), strikes);
        // Opening the page again soon after a poll doesn't poll again (nor while backing off).
        let early = calm && last.is_some_and(|l| l.elapsed() < period);
        if on.load(Ordering::SeqCst) && !rests.load(Ordering::SeqCst) && !early && due(last.map(|l| l.elapsed()), refused.as_ref().map(|r| *r == account.sign_in()), strikes) {
            let old = usage.lock().map(|u| u.clone()).unwrap_or_default();
            let (new, limited) = poll(&old, &mut account);
            strikes = if limited { (strikes + 1).min(4) } else { 0 };
            last = Some(Instant::now());
            refused = (new.state == State::NoLogin).then(|| account.used.clone());
            if let Ok(mut u) = usage.lock() {
                *u = new;
            }
            unsafe {
                let _ = PostMessageW(Some(HWND(notify as *mut _)), WM_CLAUDE_UPDATE, WPARAM(0), LPARAM(0));
            }
        }
        let wait = if !on.load(Ordering::SeqCst) || rests.load(Ordering::SeqCst) { Duration::from_secs(60 * 60) } else if refused.is_some() { SIGN_IN_LOOK } else { period.saturating_sub(last.map_or(Duration::ZERO, |l| l.elapsed())) };
        let until = Instant::now() + wait;
        loop {
            account.save(); // if it couldn't be before
            let left = until.saturating_duration_since(Instant::now());
            let nap = if account.unsaved.is_some() { left.min(SIGN_IN_LOOK) } else { left };
            match wakeup.recv_timeout(nap) {
                Err(RecvTimeoutError::Timeout) if nap < left => {} // only woke to save
                Ok(woken) => {
                    calm = woken;
                    break;
                }
                Err(RecvTimeoutError::Timeout) => {
                    calm = false;
                    break;
                }
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
}

/// Waiting for a new sign-in, or to save one, look at the file this often.
const SIGN_IN_LOOK: Duration = Duration::from_secs(5);

/// Is it time to ask? `last`: since the last time. `refused`: the sign-in was, and it's still
/// that one; that's tried once an hour, in case the refusal was a mistake.
fn due(last: Option<Duration>, refused: Option<bool>, strikes: u32) -> bool {
    match (last, refused) {
        (None, _) | (_, Some(false)) => true,
        (Some(last), Some(true)) => last >= Duration::from_secs(60 * 60),
        (Some(last), None) => last >= poll_every(true, strikes),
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
fn poll(old: &Usage, account: &mut Account) -> (Usage, bool) {
    // Rate-limited: keep the numbers we fetched ourselves.
    let (mut usage, limited) = fetch(old, account, &https).map_or_else(|| (old.clone(), true), |usage| (usage, false));
    if limited && usage.updated == 0 {
        usage.state = State::Busy; // or it'd say that it's loading, for a quarter of an hour
    }
    if let Ok(text) = std::fs::read_to_string(&account.path) {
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

/// How a request is sent: `https`.
type Ask<'a> = &'a dyn Fn(&str, &str, &str, &str, &str) -> Option<(u32, String)>;

/// Token (refreshed if needed), then the usage request. None when rate-limited (429).
fn fetch(old: &Usage, account: &mut Account, ask: Ask) -> Option<Usage> {
    let keep = |state| Some(Usage { state, ..old.clone() });
    account.used = account.sign_in();
    let Some(mut now) = account.used.clone() else { return keep(State::NoLogin) };
    let mut again = false;
    if now.expires <= now_ms() + 60_000 {
        match account.renew(&now, ask) {
            Ok(new) => (now, again) = (new, true),
            Err(state) => return keep(state),
        }
    }
    loop {
        let auth = format!("Authorization: Bearer {}\r\nanthropic-beta: oauth-2025-04-20\r\n", now.access);
        match ask("GET", "api.anthropic.com", "/api/oauth/usage", &auth, "") {
            Some((200, body)) => {
                let (session, weekly) = parse_usage(&body);
                if session.is_none() && weekly.is_none() {
                    // A real reply without limit windows (not an error page): nothing to track.
                    let state = if body.contains("\"five_hour\"") || body.contains("\"seven_day\"") { State::NoLimits } else { State::Error };
                    return Some(Usage { session: None, weekly: None, state, plan: old.plan.clone(), updated: now_ms() / 1000 });
                }
                return Some(Usage { session, weekly, state: State::Ok, plan: old.plan.clone(), updated: now_ms() / 1000 });
            }
            // Claude Code renewed it under us, or it was revoked early: retry once with the new one.
            Some((401, _)) if !again => match account.newer(&now).map_or_else(|| account.renew(&now, ask), Ok) {
                Ok(new) => (now, again) = (new, true),
                Err(state) => return keep(state),
            },
            Some((401, _)) => return keep(State::NoLogin),
            Some((429, _)) => return None,
            _ => return keep(State::Error),
        }
    }
}

/// Claude Code's sign-in: its tokens, and when the access token expires (ms).
#[derive(Clone, PartialEq)]
struct SignIn {
    access: String,
    refresh: String,
    expires: i64,
}

fn oauth(text: &str) -> Option<SignIn> {
    let o = &text[text.find("\"claudeAiOauth\"")?..];
    Some(SignIn { access: field(o, "accessToken")?.into(), refresh: field(o, "refreshToken")?.into(), expires: field(o, "expiresAt")?.parse().ok()? })
}

/// A renewed sign-in the file doesn't have yet. The one it replaces no longer works, so this
/// must not get lost.
struct Unsaved {
    /// The refresh token it replaces.
    old: String,
    new: SignIn,
    /// When the new refresh token ends, if that was said (ms).
    ends: Option<i64>,
}

struct Account {
    path: PathBuf,
    unsaved: Option<Unsaved>,
    /// What was last tried.
    used: Option<SignIn>,
}

impl Account {
    /// The sign-in to use: the file's, or the one renewed from it that couldn't be saved.
    fn sign_in(&self) -> Option<SignIn> {
        let file = oauth(&std::fs::read_to_string(&self.path).ok()?)?;
        Some(self.unsaved.as_ref().filter(|u| u.old == file.refresh).map_or(file, |u| u.new.clone()))
    }

    /// The sign-in, if it's another one than `than` by now and still good.
    fn newer(&mut self, than: &SignIn) -> Option<SignIn> {
        let now = self.sign_in().filter(|s| s != than && s.expires > now_ms() + 60_000)?;
        self.used = Some(now.clone());
        Some(now)
    }

    /// Swap `was` for a new pair and save it for Claude Code too.
    fn renew(&mut self, was: &SignIn, ask: Ask) -> Result<SignIn, State> {
        let body = format!(r#"{{"grant_type":"refresh_token","refresh_token":"{}","client_id":"{CLIENT_ID}"}}"#, was.refresh);
        let (status, reply) = ask("POST", "platform.claude.com", "/v1/oauth/token", "Content-Type: application/json\r\n", &body).ok_or(State::Error)?;
        if status == 400 || status == 401 {
            // Claude Code was first, or the refresh token is dead: sign in to Claude Code again.
            return self.newer(was).ok_or(State::NoLogin);
        }
        if status != 200 {
            return Err(State::Error);
        }
        let secs = |key| field(&reply, key).and_then(|v| v.parse::<i64>().ok());
        let new = SignIn {
            access: field(&reply, "access_token").ok_or(State::Error)?.into(),
            refresh: field(&reply, "refresh_token").unwrap_or(&was.refresh).into(),
            expires: now_ms() + secs("expires_in").unwrap_or(3600) * 1000,
        };
        // Claude Code also notes how long the new refresh token lasts; the old one's date would
        // make it look dead too early.
        let ends = secs("refresh_token_expires_in").map(|lasts| now_ms() + lasts * 1000);
        // Renewed again before the first could be saved: the file still has the one before that.
        let old = self.unsaved.take().filter(|u| u.new.refresh == was.refresh).map_or(was.refresh.clone(), |u| u.old);
        self.unsaved = Some(Unsaved { old, new: new.clone(), ends });
        self.used = Some(new.clone());
        self.save();
        Ok(new)
    }

    /// Put a renewed sign-in in the file, unless Claude Code has saved another one meanwhile:
    /// then that wins. If it can't be written, it's kept for the next try.
    fn save(&mut self) {
        let Some(u) = &self.unsaved else { return };
        let Ok(text) = std::fs::read_to_string(&self.path) else { return };
        let Some(file) = oauth(&text) else { return };
        if file.refresh == u.old {
            let Some(mut updated) = update_creds(&text, &u.new.access, &u.new.refresh, u.new.expires) else { return };
            if let Some(ends) = u.ends {
                set_refresh_end(&mut updated, ends);
            }
            if crate::settings::replace_file(&self.path, &updated).is_err() {
                return;
            }
        }
        self.unsaved = None;
    }
}

/// Note when the refresh token ends, where the file has a place for it.
fn set_refresh_end(text: &mut String, at: i64) {
    let Some(start) = text.find("\"claudeAiOauth\"") else { return };
    let end = text[start..].find('}').map_or(text.len(), |e| start + e);
    if let Some((from, len)) = value_span(&text[start..end], "refreshTokenExpiresAt") {
        text.replace_range(start + from..start + from + len, &at.to_string());
    }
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

/// Seconds the local clock (or `zone`'s) is ahead of UTC at `at`: clocks may change before a reset.
pub(crate) fn local_offset(at: i64, zone: Option<&windows::Win32::System::Time::DYNAMIC_TIME_ZONE_INFORMATION>) -> i64 {
    crate::when::local_of(at, zone) - crate::when::local(1970, 1, 1, 0) - at
}

/// A small HTTPS request; (status, body) or None when the network fails.
pub(crate) fn https(method: &str, host: &str, path: &str, headers: &str, body: &str) -> Option<(u32, String)> {
    https_wait(method, host, path, headers, body).map(|(status, body, _)| (status, body))
}

/// The same, and the seconds the server says to wait before asking again (Retry-After).
pub(crate) fn https_wait(method: &str, host: &str, path: &str, headers: &str, body: &str) -> Option<(u32, String, Option<u32>)> {
    // A renewal is asked for here: a copy would go on when we're closed, use up the old sign-in and
    // have nobody to give the new one to. If no copy can be started, nothing was asked: then we do it.
    let copied = if method == "GET" { by_copy(&[method, host, path, headers, body].join("\0")) } else { None };
    let answer = copied.unwrap_or_else(|| https_bytes(method, host, path, headers, body, MOST, &mut |_, _| {}));
    answer.map(|(status, bytes, wait)| (status, String::from_utf8_lossy(&bytes).into_owned(), wait))
}

type Answer = (u32, Vec<u8>, Option<u32>);

/// What a copy of ours is started with that only asks (`asked`).
const ASK: &str = "--ask";
/// An answer is read this far, or a little further.
const MOST: usize = 1 << 20;
/// Before what's in the shared memory: the status (0: no answer), the wait (MAX: not said) and
/// the length.
const HEAD: usize = 12;
const SHARED: usize = HEAD + MOST + 8192;

/// Memory shared with that copy: the question, then the answer in its place.
struct Shared {
    handle: HANDLE,
    at: MEMORY_MAPPED_VIEW_ADDRESS,
}

impl Shared {
    unsafe fn open(handle: HANDLE) -> Option<Shared> {
        let at = MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, SHARED);
        let shared = Shared { handle, at };
        (!at.Value.is_null()).then_some(shared)
    }

    fn all(&mut self) -> &mut [u8] {
        // SAFETY: it's that large, and never used by both at once.
        unsafe { std::slice::from_raw_parts_mut(self.at.Value.cast(), SHARED) }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        // SAFETY: both are ours.
        unsafe {
            let _ = UnmapViewOfFile(self.at);
            let _ = CloseHandle(self.handle);
        }
    }
}

fn put(to: &mut [u8], status: u32, wait: Option<u32>, bytes: &[u8]) {
    let bytes = &bytes[..bytes.len().min(to.len() - HEAD)];
    to[HEAD..HEAD + bytes.len()].copy_from_slice(bytes);
    for (i, v) in [status, wait.unwrap_or(u32::MAX), bytes.len() as u32].into_iter().enumerate() {
        to[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
}

fn get(from: &[u8]) -> Answer {
    let [status, wait, len] = [0, 4, 8].map(|i| u32::from_le_bytes([from[i], from[i + 1], from[i + 2], from[i + 3]]));
    let len = (len as usize).min(from.len() - HEAD);
    (status, from[HEAD..HEAD + len].to_vec(), (wait != u32::MAX).then_some(wait))
}

/// Ask through a copy of ourselves that ends with it: what Windows loads for one request (20 DLLs,
/// 1.5 MB, 230 handles) stays for as long as a program runs. None: it couldn't be started.
fn by_copy(ask: &str) -> Option<Option<Answer>> {
    if cfg!(test) || ask.len() > MOST {
        return None;
    }
    let exe = std::env::current_exe().ok()?;
    // SAFETY: plain calls; the copy takes the memory's handle out of this process by itself.
    unsafe {
        let mut shared = Shared::open(CreateFileMappingW(INVALID_HANDLE_VALUE, None, PAGE_READWRITE, 0, SHARED as u32, PCWSTR::null()).ok()?)?;
        put(shared.all(), 0, None, ask.as_bytes());
        let mut line: Vec<u16> = format!("\"{}\" {ASK} {} {}\0", exe.display(), std::process::id(), shared.handle.0 as usize).encode_utf16().collect();
        // Or the pointer turns busy, as it does when a program starts.
        let start = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, dwFlags: STARTF_FORCEOFFFEEDBACK, ..Default::default() };
        let mut copy = PROCESS_INFORMATION::default();
        let Some(one) = crate::helper::starting() else { return Some(None) };
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, Default::default(), None, None, &start, &mut copy).ok()?;
        crate::helper::ends_with_us(copy.hProcess);
        drop(one);
        let _ = CloseHandle(copy.hThread);
        WaitForSingleObject(copy.hProcess, 120_000);
        let _ = CloseHandle(copy.hProcess);
        Some(Some(get(shared.all())).filter(|a| a.0 != 0))
    }
}

/// Were we started only to ask? Then do so, and end.
pub(crate) fn asked() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(ASK) {
        return false;
    }
    let mut number = || args.next()?.parse::<usize>().ok();
    let (Some(pid), Some(handle)) = (number(), number()) else { return true };
    // SAFETY: the handle is one that the copy that started us keeps open until we've ended.
    unsafe {
        let Ok(other) = OpenProcess(PROCESS_DUP_HANDLE, false, pid as u32) else { return true };
        let mut ours = HANDLE::default();
        let taken = DuplicateHandle(other, HANDLE(handle as *mut _), GetCurrentProcess(), &mut ours, 0, false, DUPLICATE_SAME_ACCESS);
        let _ = CloseHandle(other);
        let Some(mut shared) = taken.ok().and_then(|_| Shared::open(ours)) else { return true };
        let ask = String::from_utf8_lossy(&get(shared.all()).1).into_owned();
        if let [method, host, path, headers, body] = ask.splitn(5, '\0').collect::<Vec<_>>()[..] {
            if let Some((status, bytes, wait)) = https_bytes(method, host, path, headers, body, MOST, &mut |_, _| {}) {
                put(shared.all(), status, wait, &bytes);
            }
        }
    }
    true
}

/// The same for a file, of `most` bytes or so. `seen` hears how much of it is here, and of how
/// much (0: not said).
pub(crate) fn https_bytes(method: &str, host: &str, path: &str, headers: &str, body: &str, most: usize, seen: &mut dyn FnMut(usize, u32)) -> Option<Answer> {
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
            let out = (!request.is_null()).then(|| send(request, headers, body, most, seen)).flatten();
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

unsafe fn send(request: *mut core::ffi::c_void, headers: &str, body: &str, most: usize, seen: &mut dyn FnMut(usize, u32)) -> Option<Answer> {
    let headers: Vec<u16> = headers.encode_utf16().collect();
    let data = body.as_bytes();
    let ptr = (!data.is_empty()).then_some(data.as_ptr() as *const core::ffi::c_void);
    // None at all, not an empty list: WinHTTP reads what it's given, whatever its length.
    WinHttpSendRequest(request, (!headers.is_empty()).then_some(&headers[..]), ptr, data.len() as u32, data.len() as u32, 0).ok()?;
    WinHttpReceiveResponse(request, std::ptr::null_mut()).ok()?;
    let (mut status, mut size) = (0u32, 4u32);
    WinHttpQueryHeaders(request, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut u32 as *mut _), &mut size, std::ptr::null_mut()).ok()?;
    let (mut wait, mut size) = (0u32, 4u32);
    let wait = WinHttpQueryHeaders(request, WINHTTP_QUERY_RETRY_AFTER | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut wait as *mut u32 as *mut _), &mut size, std::ptr::null_mut()).is_ok().then_some(wait);
    let (mut length, mut size) = (0u32, 4u32);
    let _ = WinHttpQueryHeaders(request, WINHTTP_QUERY_CONTENT_LENGTH | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut length as *mut u32 as *mut _), &mut size, std::ptr::null_mut());
    let mut bytes = Vec::new();
    let mut chunk = [0u8; 4096];
    loop {
        let mut read = 0u32;
        WinHttpReadData(request, chunk.as_mut_ptr() as *mut _, chunk.len() as u32, &mut read).ok()?;
        if read == 0 || bytes.len() > most {
            break;
        }
        bytes.extend_from_slice(&chunk[..read as usize]);
        seen(bytes.len(), length);
    }
    Some((status, bytes, wait))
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
            // The same one can be said to end a little sooner or later each time.
            if used >= 0.9 && (*seen - reset).abs() > 600 {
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
