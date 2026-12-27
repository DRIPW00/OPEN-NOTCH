//! Screen time: how long each app was open while you were there, today and the days before, on the
//! System page. (The user, 26 Dec 2026: all open apps count, not only the one in front.)
//! Counted only once it's switched on (Settings > General), and kept on this PC only, for two
//! weeks: apps and minutes, never what was in them.
//!
//! Open is what has a window, minimised or not; what only sits in the tray has none. Those that are
//! open together are a `Session`, until one comes or goes, the PC is locked or it goes to sleep. The
//! day's total is the time you were there, not theirs added up. (The user, 27 Dec 2026: twenty minutes
//! for a whole evening makes no sense.) So:
//! - A day goes from four to four, and a night that's still going on belongs to the evening before.
//! - Each sign of you counts for five minutes: the mouse or keyboard, or something that plays or keeps
//!   the screen on, like a film or a call. Reading is being there. After that you're away until your next.
//! - Nothing counts while the PC is locked or asleep, or its screen is off.
//! - What went by while OpenNotch was closed isn't known, so it's said, not guessed.
//!
//! Off until it's switched on, and marked as in testing (user, 27 Dec 2026).

use super::*;
use std::sync::Arc;
use windows::Win32::System::Power::{CallNtPowerInformation, SystemExecutionState, ES_DISPLAY_REQUIRED};
use windows::Win32::System::RemoteDesktop::{WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION};
use windows::Win32::System::SystemInformation::GetTickCount;

pub(crate) const USAGE_TIMER: usize = 26;
const BEAT_MS: u32 = 5_000;
/// A sign of you counts for so long, s; less than this after one you're back.
const STAYS: f64 = 300.0;
const BACK: f64 = 5.0;
/// When a day begins, s; but not while you're still at it, without a pause as long as this, up to noon.
const DAWN: f64 = 4.0 * 3600.0;
const PAUSE: f64 = 3600.0;
const NOON: f64 = 12.0 * 3600.0;
/// Closed for less than this isn't worth a word, s.
const SHORT: f64 = 300.0;
/// No beat for this long, s: the PC slept, or the clock was set.
const GAP: f64 = 20.0;
const KEEP: usize = 14;
const SAVE: Duration = Duration::from_secs(300);
/// Apps in the list.
const ROWS: usize = 5;
pub(crate) const TILE_H: f32 = 52.0;
const ROW_H: f32 = 27.0;
const COLOUR: u32 = 0x64D2FF;

#[derive(Clone, PartialEq, Debug)]
struct Use {
    /// The app's ID, or its program.
    key: String,
    name: String,
    secs: f32,
}

#[derive(Clone, PartialEq, Debug)]
struct Day {
    /// Counted from the first day of year 1.
    day: i64,
    /// With any app open, s.
    total: f32,
    /// The PC was on, but OpenNotch wasn't there to count, s.
    missed: f32,
    apps: Vec<Use>,
}

/// An app: its ID or program, and its name.
type Known = (String, String);

/// The apps open for a while, each once. Times are local, in seconds, as for the days.
#[derive(Clone, PartialEq, Debug)]
struct Session {
    apps: Vec<Known>,
    start: f64,
    end: f64,
}

/// Follows what's open and whether you're there. It has no clock of its own: it's told.
#[derive(Default, Debug)]
struct Tracker {
    /// What's open, also while you're away.
    apps: Vec<Known>,
    /// None while you're away, or nothing is open.
    open: Option<Session>,
    away: bool,
    /// Why nothing counts just now: `LOCKED`, `ASLEEP`, `DARK`.
    shut: u8,
    /// When something last played or kept the screen on, and the last beat.
    kept: f64,
    beat: f64,
}

pub(crate) const LOCKED: u8 = 1;
pub(crate) const ASLEEP: u8 = 2;
/// The screen is off.
pub(crate) const DARK: u8 = 4;

impl Tracker {
    /// These are open now. What's returned is over, or as far as it goes.
    fn opened(&mut self, now: f64, mut apps: Vec<Known>) -> Option<Session> {
        apps.sort();
        apps.dedup_by(|a, b| a.0 == b.0);
        if apps == self.apps {
            return None;
        }
        let over = self.end(now);
        self.apps = apps;
        self.begin(now);
        over
    }

    fn begin(&mut self, from: f64) {
        if !self.away && self.shut == 0 && !self.apps.is_empty() {
            self.open = Some(Session { apps: self.apps.clone(), start: from, end: from });
        }
    }

    /// The session ends at `at`, but never before it began.
    fn end(&mut self, at: f64) -> Option<Session> {
        self.open.take().map(|s| Session { end: at.max(s.start), ..s })
    }

    /// Every five seconds: nothing was touched for `idle` seconds, and something `keeps` you here.
    fn beat(&mut self, now: f64, idle: f64, keeps: bool) -> Option<Session> {
        let last = std::mem::replace(&mut self.beat, now);
        if last > 0.0 && !(0.0..GAP).contains(&(now - last)) {
            // Nobody told us that it slept: what was open, was so until the last beat.
            let over = self.end(last);
            self.kept = 0.0;
            self.begin(now);
            return over;
        }
        if keeps {
            self.kept = now;
        }
        let there = (now - idle).max(self.kept).min(now); // the last sign of you
        if self.away {
            if now - there < BACK {
                self.away = false;
                self.begin(there);
            }
            return None;
        }
        if now - there >= STAYS {
            self.away = true;
            return self.end(there + STAYS);
        }
        let s = self.open.as_mut()?;
        let done = Session { end: now.max(s.start), ..s.clone() };
        s.start = done.end;
        Some(done)
    }

    /// Locked, put to sleep or its screen off, or that's over. One of them is enough.
    fn shut(&mut self, now: f64, why: u8, on: bool) -> Option<Session> {
        let was = self.shut;
        self.shut = if on { was | why } else { was & !why };
        if (was == 0) == (self.shut == 0) {
            return None;
        }
        self.beat = 0.0; // however long it takes
        if on {
            return self.end(now);
        }
        (self.away, self.kept) = (false, 0.0);
        self.begin(now);
        None
    }
}

const DAY_S: f64 = when::DAY as f64;

#[derive(Default)]
pub(crate) struct Usage {
    /// Today last.
    days: Vec<Day>,
    now: Tracker,
    /// The windows there are: whose each is, is looked up once. None: nobody's that counts.
    windows: HashMap<isize, Option<Known>>,
    on: bool,
    saved: Option<Instant>,
    /// The day that was counted last, until when, and how long the PC had been awake when OpenNotch last ran.
    last: Option<(i64, f64, f64)>,
    /// The list is open.
    pub(crate) open: bool,
    icons: HashMap<String, Option<Arc<pics::Pic>>>,
}

/// Its lines are for earlier versions too: they read past what they don't know.
fn text(days: &[Day], last: Option<(i64, f64, f64)>) -> String {
    let clean = |t: &str| t.replace(['\t', '\n', '\r'], " ");
    let missed = |d: &Day| if d.missed > 0.0 { format!("M\t{}\n", d.missed.round() as u32) } else { String::new() };
    let until = last.map_or(String::new(), |(day, until, awake)| format!("E\t{day}\t{until:.0}\t{awake:.0}\n"));
    until + &days.iter().map(|d| format!("D\t{}\t{}\n{}{}", d.day, d.total.round() as u32, missed(d), d.apps.iter().map(|a| format!("{}\t{}\t{}\n", a.secs.round() as u32, clean(&a.key), clean(&a.name))).collect::<String>())).collect::<String>()
}

fn parse(text: &str) -> Vec<Day> {
    let mut days: Vec<Day> = Vec::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(a), Some(b)) = (parts.next(), parts.next()) else { continue };
        if let ("D", Ok(day)) = (a, b.parse()) {
            // Up to 1.08 only the app in front counted, and the total was all of them.
            days.push(Day { day, total: parts.next().and_then(|t| t.parse::<u32>().ok()).map_or(f32::NAN, |t| t as f32), missed: 0.0, apps: Vec::new() });
        } else if let (Some(day), "M", Ok(secs)) = (days.last_mut(), a, b.parse::<u32>()) {
            day.missed = secs as f32;
        } else if let (Some(day), Ok(secs), Some(name)) = (days.last_mut(), a.parse::<u32>(), parts.next()) {
            day.apps.push(Use { key: b.to_string(), name: name.to_string(), secs: secs as f32 });
        }
    }
    for day in days.iter_mut().filter(|d| d.total.is_nan()) {
        day.total = day.apps.iter().map(|a| a.secs).sum();
    }
    days
}

fn parse_last(text: &str) -> Option<(i64, f64, f64)> {
    let mut parts = text.lines().next()?.strip_prefix("E\t")?.split('\t');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

impl Usage {
    pub(crate) fn load() -> Usage {
        let kept = store::read_text(store::TIMES);
        let mut usage = Usage { days: parse(&kept), last: parse_last(&kept), ..Default::default() };
        // Also once it's switched off: nothing older stays.
        if usage.forget_old(usage.day_of(local_now())) {
            store::write(store::TIMES, text(&usage.days, usage.last).as_bytes());
        }
        usage
    }

    pub(crate) fn save(&mut self) {
        if self.saved.is_some() {
            self.here(awake());
            store::write(store::TIMES, text(&self.days, self.last).as_bytes());
        }
    }

    /// OpenNotch runs, also while you're away and nothing is counted: that isn't missed.
    fn here(&mut self, awake: f64) {
        if let Some(last) = &mut self.last {
            last.2 = awake;
        }
    }

    /// Only the last KEEP days stay. True if some were older.
    fn forget_old(&mut self, today: i64) -> bool {
        let before = self.days.len();
        self.days.retain(|d| d.day > today - KEEP as i64);
        self.days.len() < before
    }

    /// The day that time belongs to.
    fn day_of(&self, t: f64) -> i64 {
        let day = ((t - DAWN) / DAY_S).floor();
        match self.last {
            Some((was, until, _)) if was as f64 == day - 1.0 && t - until < PAUSE && t - day * DAY_S < NOON => was,
            _ => day as i64,
        }
    }

    /// It comes a few seconds at a time, so all of it goes to the day it began on. More at once is a
    /// sleep nobody told us of.
    fn count(&mut self, s: Option<Session>) {
        let Some(s) = s.filter(|s| s.end > s.start) else { return };
        let (day, end) = (self.day_of(s.start), s.end.min(s.start + GAP));
        self.add(day, &s.apps, (end - s.start) as f32);
        self.last = Some((day, end, awake()));
    }

    /// It begins to count again at `now`, the PC having been `awake` for so long. How much was missed since?
    fn resume(&mut self, now: f64, awake: f64) {
        let Some((_, until, then)) = self.last else { return };
        // Less than it was: it has started anew since.
        let gap = (if awake >= then { awake - then } else { awake }).min(now - until);
        if gap >= SHORT {
            let day = self.day_of(now);
            let gap = gap.min(now - day as f64 * DAY_S - DAWN); // the rest was on days gone by
            self.today(day).missed += gap as f32;
            self.last = Some((day, now, awake)); // once
        }
    }

    fn today(&mut self, day: i64) -> &mut Day {
        if self.days.last().is_none_or(|d| d.day != day) {
            self.days.push(Day { day, total: 0.0, missed: 0.0, apps: Vec::new() });
            self.forget_old(day);
        }
        self.days.last_mut().expect("one was just put there")
    }

    /// `secs` more with those apps open, that day.
    fn add(&mut self, day: i64, apps: &[Known], secs: f32) {
        let day = self.today(day);
        day.total += secs;
        for (key, name) in apps {
            match day.apps.iter_mut().find(|a| a.key == *key) {
                Some(a) => a.secs += secs,
                None => day.apps.push(Use { key: key.clone(), name: name.clone(), secs }),
            }
        }
    }

    fn total(&self, day: i64) -> f32 {
        self.days.iter().find(|d| d.day == day).map_or(0.0, |d| d.total)
    }

    fn missed(&self, day: i64) -> f32 {
        self.days.iter().find(|d| d.day == day).map_or(0.0, |d| d.missed)
    }

    /// Today's, the most used first.
    fn top(&self, day: i64) -> Vec<&Use> {
        let mut apps: Vec<&Use> = self.days.iter().find(|d| d.day == day).map(|d| d.apps.iter().collect()).unwrap_or_default();
        apps.sort_by(|a, b| b.secs.total_cmp(&a.secs));
        apps
    }
}

/// "2 h 14 min", "45 min", "under a minute".
fn long(secs: f32) -> String {
    match secs as u32 / 60 {
        0 => "under a minute".into(),
        m if m < 60 => format!("{m} min"),
        m if m % 60 == 0 => format!("{} h", m / 60),
        m => format!("{} h {} min", m / 60, m % 60),
    }
}

/// What an app is called: as Windows lists it, else by its program, else by its window.
pub(crate) unsafe fn label(app: &str, path: &str, title: &str) -> String {
    let listed = (!app.is_empty()).then(|| apps::name_of(app)).flatten();
    listed.or_else(|| privacy::file_description(path).filter(|d| !d.trim().is_empty())).or_else(|| path.rsplit('\\').next().map(|f| f.trim_end_matches(".exe").to_string()).filter(|f| !f.is_empty())).unwrap_or_else(|| title.to_string())
}

/// The program Windows shows while it's locked.
pub(crate) fn is_lock(path: &str) -> bool {
    path.to_lowercase().ends_with("\\lockapp.exe")
}

/// How long the PC has been on without its sleep, s; from its last real start.
fn awake() -> f64 {
    let mut time = 0u64;
    // SAFETY: writes one number.
    let _ = unsafe { windows::Win32::System::WindowsProgramming::QueryUnbiasedInterruptTime(&mut time) };
    time as f64 / 1e7
}

fn local_now() -> f64 {
    let t = sysinfo::now();
    when::from_system(&t) as f64 + t.wMilliseconds as f64 / 1000.0
}

/// How long nobody has touched the mouse or keyboard, s.
unsafe fn idle() -> f64 {
    let mut input = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    if GetLastInputInfo(&mut input).as_bool() { GetTickCount().wrapping_sub(input.dwTime) as f64 / 1000.0 } else { 0.0 }
}

/// Has a program asked Windows to keep the screen on, as for a film or a call?
unsafe fn screen_held() -> bool {
    let mut state = 0u32;
    CallNtPowerInformation(SystemExecutionState, None, 0, Some((&raw mut state).cast()), 4).is_ok() && state & ES_DISPLAY_REQUIRED.0 != 0
}

const DISPLAY: windows::core::GUID = windows::core::GUID::from_u128(0x6fe69556_704a_47a0_8f24_c28d936fda47); // GUID_CONSOLE_DISPLAY_STATE

/// From now on Windows says when the screen goes off and on. It says at once how it is.
unsafe fn screen_state(hwnd: HWND) {
    use windows::Win32::System::Power::RegisterPowerSettingNotification;
    static ASKED: std::sync::Once = std::sync::Once::new();
    ASKED.call_once(|| {
        let _ = RegisterPowerSettingNotification(HANDLE(hwnd.0), &DISPLAY, DEVICE_NOTIFY_WINDOW_HANDLE);
    });
}

/// Is that message about the screen? Then: is it off?
pub(crate) unsafe fn went_dark(wparam: WPARAM, lparam: LPARAM) -> Option<bool> {
    use windows::Win32::System::Power::POWERBROADCAST_SETTING;
    if wparam.0 as u32 != PBT_POWERSETTINGCHANGE || lparam.0 == 0 {
        return None;
    }
    // SAFETY: that message comes with one of these.
    let said = &*(lparam.0 as *const POWERBROADCAST_SETTING);
    (said.PowerSetting == DISPLAY && said.DataLength >= 4).then(|| said.Data[0] == 0)
}

impl App {
    /// Settings > General > Screen time, or the look, may have changed.
    pub(crate) unsafe fn update_usage(&mut self) {
        let on = self.prefs.screen_time && self.fancy();
        if self.usage.on == on {
            return;
        }
        self.usage.on = on;
        if on {
            let _ = WTSRegisterSessionNotification(self.hwnd, NOTIFY_FOR_THIS_SESSION); // again: fails harmlessly
            (self.usage.now, self.usage.windows) = Default::default();
            self.usage.resume(local_now(), awake());
            screen_state(self.hwnd);
            SetTimer(Some(self.hwnd), USAGE_TIMER, BEAT_MS, None);
            self.usage_open();
        } else {
            let _ = KillTimer(Some(self.hwnd), USAGE_TIMER);
            let over = self.usage.now.end(local_now());
            self.usage.count(over);
            self.usage.last = None; // off isn't closed: nothing is missed
            self.usage.save();
        }
    }

    /// See which apps are open. A window's title is only for one without a name of its own.
    unsafe fn usage_open(&mut self) {
        let mut there = dock::listed();
        there.extend(self.untitled().into_iter().map(|h| (h, String::new())));
        let windows = &mut self.usage.windows;
        windows.retain(|h, _| there.iter().any(|t| t.0 .0 as isize == *h));
        for (h, title) in there {
            windows.entry(h.0 as isize).or_insert_with(|| {
                let w = dock::who(h)?;
                let name = label(&w.app, &w.path, &title);
                Some((if w.app.is_empty() { w.path } else { w.app }, name))
            });
        }
        let apps = windows.values().flatten().cloned().collect();
        let over = self.usage.now.opened(local_now(), apps);
        self.usage.count(over);
    }

    /// Every five seconds.
    pub(crate) unsafe fn usage_beat(&mut self) {
        if !self.usage.on {
            return;
        }
        self.usage_open();
        let idle = idle();
        // Only asked once it matters. Our own Keep awake says nothing about you.
        let keeps = idle >= BACK && (audio::sounding() || !self.awake && screen_held());
        let more = self.usage.now.beat(local_now(), idle, keeps);
        self.usage.count(more);
        let saved = *self.usage.saved.get_or_insert_with(Instant::now);
        if saved.elapsed() > SAVE {
            self.usage.save();
            self.usage.saved = Some(Instant::now());
        }
    }

    /// The PC is locked, asleep, dark or in other hands; or it's yours again.
    pub(crate) unsafe fn usage_shut(&mut self, why: u8, on: bool) {
        if !self.usage.on {
            return;
        }
        let over = self.usage.now.shut(local_now(), why, on);
        self.usage.count(over);
        if on {
            self.usage.saved.get_or_insert_with(Instant::now);
            self.usage.save(); // it may not come back from it
        } else {
            self.usage_open();
        }
    }

    /// We're closing.
    pub(crate) unsafe fn usage_end(&mut self) {
        let over = self.usage.now.end(local_now());
        self.usage.count(over);
        self.usage.save();
    }

    /// Icons for those it shows.
    pub(crate) unsafe fn usage_icons(&mut self) {
        let keys: Vec<String> = self.usage.top(self.usage.day_of(local_now())).iter().take(ROWS).map(|u| u.key.clone()).filter(|k| !self.usage.icons.contains_key(k)).collect();
        if let (false, Ok(pics)) = (keys.is_empty(), pics::Pics::new()) {
            for key in keys {
                let pic = if key.contains(":\\") { apps::picture_of(&pics, &key) } else { apps::picture_of(&pics, &format!("shell:AppsFolder\\{key}")) };
                self.usage.icons.insert(key, pic.map(Arc::new));
            }
        }
    }

    /// The tile under the System page's rings, and the list when it's open. With the space over it.
    pub(crate) fn usage_h(&self) -> f32 {
        let day = self.usage.day_of(local_now());
        let rows = self.usage.top(day).len().clamp(1, ROWS) as f32 + (self.usage.missed(day) > 0.0) as u8 as f32;
        head::GAP + TILE_H + if self.usage.open && self.prefs.screen_time { rows * ROW_H + 10.0 } else { 0.0 }
    }

    pub(crate) unsafe fn draw_usage(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, top: f32, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let w_box = self.w_box();
        let ox = self.px_w as f32 / 2.0 - w_box / 2.0 * s;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| (top + v) * s;
        let fonts = &self.gfx.fonts;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let round = |r: D2D_RECT_F, by: f32| t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: by * s, radiusY: by * s }, brush);
        let on = self.prefs.screen_time;
        let action = if on { Action::Usage } else { Action::ScreenTime };
        self.stagger(t, 4);
        let whole = rect(at(0.0), y(0.0), at(w_box), y(self.usage_h() - head::GAP));
        set(0xFFFFFF, 0.06 + 0.05 * self.hot(&action));
        round(whole, head::TILE);
        let mid = TILE_H / 2.0;
        set(COLOUR, 1.0);
        self.gfx.icon(t, Icon::Clock, at(26.0), y(mid), 18.0 * s, brush);
        let end = w_box - if on { 122.0 } else { 94.0 };
        let words = |one: &str, two: &str| {
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, one, &fonts.pill, rect(at(48.0), y(mid - 18.0), at(end), y(mid)), brush);
            set(0x98989F, 1.0);
            self.gfx.text(t, two, &fonts.time, rect(at(48.0), y(mid), at(end), y(mid + 16.0)), brush);
        };
        if !on {
            words("Screen time", if self.tall() { "In testing" } else { "In testing. See how long your apps are open; it stays on this PC." });
            let r = rect(at(w_box - 88.0), y(mid - 14.0), at(w_box - 12.0), y(mid + 14.0));
            set(0xFFFFFF, 0.14 + 0.1 * self.hot(&action));
            round(r, 14.0);
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, "Turn on", &fonts.ring_value, r, brush);
            hits.push((whole, action));
            return hits;
        }
        let day = self.usage.day_of(local_now());
        let spent = long(self.usage.total(day));
        let missed = self.usage.missed(day);
        if self.tall() {
            words(&spent, "Today, in testing");
        } else {
            words(&format!("{spent} today"), &if missed > 0.0 { format!("Screen time, in testing  \u{b7}  {} not counted", long(missed)) } else { "Screen time, in testing".into() });
        }
        // The last seven days, today's lit.
        let week: Vec<f32> = (0..7).map(|i| self.usage.total(day - 6 + i)).collect();
        let most = week.iter().copied().fold(3600.0, f32::max);
        for (i, secs) in week.iter().enumerate() {
            let x = w_box - 118.0 + i as f32 * 12.0;
            let tall = self.fx_val(look::fx_id(("week", i)), (secs / most).clamp(0.0, 1.0), 0.0) * 26.0;
            set(if i == 6 { COLOUR } else { 0xFFFFFF }, if i == 6 { 1.0 } else { 0.25 });
            round(rect(at(x), y(mid + 13.0 - tall.max(3.0)), at(x + 7.0), y(mid + 13.0)), 2.5);
        }
        let turn = self.fx_val(look::kept("usage"), if self.usage.open { 1.0 } else { 0.0 }, 0.0);
        let c = Vector2 { X: at(w_box - 18.0), Y: y(mid) };
        let outer = self.push_scale(t, 1.0, c.X, c.Y);
        t.SetTransform(&(Matrix3x2::rotation_around(180.0 * turn, c) * outer));
        set(0x98989F, 1.0);
        self.gfx.icon(t, Icon::ChevronDown, c.X, c.Y, 11.0 * s, brush);
        t.SetTransform(&outer);
        hits.push((rect(at(0.0), y(0.0), at(w_box), y(TILE_H)), action));
        if self.usage.open {
            let apps = self.usage.top(day);
            let first = apps.first().map_or(1.0, |a| a.secs.max(1.0));
            if apps.is_empty() {
                set(0x98989F, 1.0);
                self.gfx.text(t, "It has only just started counting", &fonts.small_center, rect(at(0.0), y(TILE_H), at(w_box), y(TILE_H + ROW_H)), brush);
            }
            for (i, a) in apps.into_iter().take(ROWS).enumerate() {
                self.stagger(t, look::LISTED + i);
                let row = TILE_H + i as f32 * ROW_H;
                let mid = row + ROW_H / 2.0;
                let half = (9.0 * s).round();
                let (px, py) = (at(26.0).round(), y(mid).round());
                self.draw_pic(t, brush, self.usage.icons.get(&a.key).and_then(|p| p.as_deref()), &a.name, rect(px - half, py - half, px + half, py + half), alpha);
                set(0xFFFFFF, 1.0);
                // The bar's between the two, or in the tall card under them, as the drives'.
                let (name_end, x0, x1, bar, thick) = if self.tall() { (w_box - 92.0, 48.0, w_box - 14.0, row + ROW_H - 3.0, 1.5) } else { (200.0, 210.0, w_box - 104.0, mid, 3.0) };
                self.gfx.text(t, &a.name, &fonts.bubble_text, rect(at(48.0), y(row), at(name_end), y(row + ROW_H)), brush);
                set(0xFFFFFF, 0.1);
                round(rect(at(x0), y(bar - thick), at(x1), y(bar + thick)), thick);
                let part = self.fx_val(look::fx_id(("use", &a.key)), a.secs / first, 0.0).clamp(0.02, 1.0);
                set(COLOUR, 1.0);
                round(rect(at(x0), y(bar - thick), at(x0 + (x1 - x0) * part), y(bar + thick)), thick);
                set(0x98989F, 1.0);
                self.gfx.text(t, &long(a.secs), &fonts.time_right, rect(at(w_box - 104.0), y(row), at(w_box - 14.0), y(row + ROW_H)), brush);
            }
            if missed > 0.0 {
                let row = self.usage_h() - head::GAP - ROW_H - 4.0;
                set(0x98989F, 1.0);
                self.gfx.text(t, &format!("Not counted: {} with OpenNotch closed", long(missed)), &fonts.small_center, rect(at(8.0), y(row), at(w_box - 8.0), y(row + ROW_H)), brush);
            }
        }
        hits
    }
}

#[cfg(test)]
#[path = "tests/usage.rs"]
pub(crate) mod tests;
