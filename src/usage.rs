//! Screen time: how long each app was in front, today and the days before, on the System page.
//! Counted only once it's switched on (Settings > Extras), and kept on this PC only, for two
//! weeks: apps and minutes, never what was in them.

use super::*;
use std::sync::Arc;
use windows::Win32::System::SystemInformation::GetTickCount;

/// Without mouse or keyboard for so long you're away, unless there's sound.
const AWAY_MS: u32 = 120_000;
/// A longer step than this: the PC slept.
const GAP: f32 = 10.0;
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
    apps: Vec<Use>,
}

#[derive(Default)]
pub(crate) struct Usage {
    /// Today last.
    days: Vec<Day>,
    /// The window in front, and its app: looked up once.
    front: (isize, Option<(String, String)>),
    last: Option<Instant>,
    saved: Option<Instant>,
    /// The list is open.
    pub(crate) open: bool,
    icons: HashMap<String, Option<Arc<pics::Pic>>>,
}

fn text(days: &[Day]) -> String {
    let clean = |t: &str| t.replace(['\t', '\n', '\r'], " ");
    days.iter().map(|d| format!("D\t{}\n{}", d.day, d.apps.iter().map(|a| format!("{}\t{}\t{}\n", a.secs.round() as u32, clean(&a.key), clean(&a.name))).collect::<String>())).collect()
}

fn parse(text: &str) -> Vec<Day> {
    let mut days: Vec<Day> = Vec::new();
    for line in text.lines() {
        let mut parts = line.splitn(3, '\t');
        let (Some(a), Some(b)) = (parts.next(), parts.next()) else { continue };
        if let ("D", Ok(day)) = (a, b.parse()) {
            days.push(Day { day, apps: Vec::new() });
        } else if let (Some(day), Ok(secs), Some(name)) = (days.last_mut(), a.parse::<u32>(), parts.next()) {
            day.apps.push(Use { key: b.to_string(), name: name.to_string(), secs: secs as f32 });
        }
    }
    days
}

impl Usage {
    pub(crate) fn load() -> Usage {
        let mut usage = Usage { days: parse(&store::read_text(store::TIMES)), ..Default::default() };
        // Also once it's switched off: nothing older stays.
        if usage.forget_old(today()) {
            store::write(store::TIMES, text(&usage.days).as_bytes());
        }
        usage
    }

    pub(crate) fn save(&self) {
        if self.saved.is_some() {
            store::write(store::TIMES, text(&self.days).as_bytes());
        }
    }

    /// Only the last KEEP days stay. True if some were older.
    fn forget_old(&mut self, today: i64) -> bool {
        let before = self.days.len();
        self.days.retain(|d| d.day > today - KEEP as i64);
        self.days.len() < before
    }

    /// `secs` more of that app, today.
    fn add(&mut self, today: i64, (key, name): &(String, String), secs: f32) {
        if self.days.last().is_none_or(|d| d.day != today) {
            self.days.push(Day { day: today, apps: Vec::new() });
            self.forget_old(today);
        }
        let Some(day) = self.days.last_mut() else { return };
        match day.apps.iter_mut().find(|a| a.key == *key) {
            Some(a) => a.secs += secs,
            None => day.apps.push(Use { key: key.clone(), name: name.clone(), secs }),
        }
    }

    fn total(&self, day: i64) -> f32 {
        self.days.iter().find(|d| d.day == day).map_or(0.0, |d| d.apps.iter().map(|a| a.secs).sum())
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

fn today() -> i64 {
    when::from_system(&sysinfo::now()).div_euclid(when::DAY)
}

impl App {
    /// Every two seconds: that much more for the app in front, unless you're away.
    pub(crate) unsafe fn usage_tick(&mut self) {
        if !self.prefs.screen_time || !self.fancy() {
            self.usage.last = None;
            return;
        }
        let step = self.usage.last.replace(Instant::now()).map_or(0.0, |l| l.elapsed().as_secs_f32());
        if step <= 0.0 || step > GAP {
            return;
        }
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return; // locked
        }
        if self.usage.front.0 != hwnd.0 as isize {
            let who = dock::who(hwnd).filter(|w| !is_lock(&w.path));
            self.usage.front = (hwnd.0 as isize, who.map(|w| (if w.app.is_empty() { w.path.clone() } else { w.app.clone() }, label(&w.app, &w.path, &w.title))));
        }
        let Some(app) = self.usage.front.1.clone() else { return };
        let mut input = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        let idle = if GetLastInputInfo(&mut input).as_bool() { GetTickCount().wrapping_sub(input.dwTime) } else { 0 };
        if idle > AWAY_MS && !audio::sounding() {
            return;
        }
        self.usage.add(today(), &app, step);
        let saved = *self.usage.saved.get_or_insert_with(Instant::now);
        if saved.elapsed() > SAVE {
            self.usage.save();
            self.usage.saved = Some(Instant::now());
        }
    }

    /// Icons for those it shows.
    pub(crate) unsafe fn usage_icons(&mut self) {
        let keys: Vec<String> = self.usage.top(today()).iter().take(ROWS).map(|u| u.key.clone()).filter(|k| !self.usage.icons.contains_key(k)).collect();
        if let (false, Ok(pics)) = (keys.is_empty(), pics::Pics::new()) {
            for key in keys {
                let pic = if key.contains(":\\") { apps::picture_of(&pics, &key) } else { apps::picture_of(&pics, &format!("shell:AppsFolder\\{key}")) };
                self.usage.icons.insert(key, pic.map(Arc::new));
            }
        }
    }

    /// The tile under the System page's rings, and the list when it's open. With the space over it.
    pub(crate) fn usage_h(&self) -> f32 {
        let rows = self.usage.top(today()).len().clamp(1, ROWS) as f32;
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
        let words = |one: &str, two: &str| {
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, one, &fonts.pill, rect(at(48.0), y(mid - 18.0), at(w_box - 130.0), y(mid)), brush);
            set(0x98989F, 1.0);
            self.gfx.text(t, two, &fonts.time, rect(at(48.0), y(mid), at(w_box - 130.0), y(mid + 16.0)), brush);
        };
        if !on {
            words("Screen time", "See how long you use each app. It stays on this PC.");
            let r = rect(at(w_box - 88.0), y(mid - 14.0), at(w_box - 12.0), y(mid + 14.0));
            set(0xFFFFFF, 0.14 + 0.1 * self.hot(&action));
            round(r, 14.0);
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, "Turn on", &fonts.ring_value, r, brush);
            hits.push((whole, action));
            return hits;
        }
        let day = today();
        words(&format!("{} today", long(self.usage.total(day))), "Screen time");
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
                self.gfx.text(t, &a.name, &fonts.bubble_text, rect(at(48.0), y(row), at(200.0), y(row + ROW_H)), brush);
                let (x0, x1) = (210.0, w_box - 104.0);
                set(0xFFFFFF, 0.1);
                round(rect(at(x0), y(mid - 3.0), at(x1), y(mid + 3.0)), 3.0);
                let part = self.fx_val(look::fx_id(("use", &a.key)), a.secs / first, 0.0).clamp(0.02, 1.0);
                set(COLOUR, 1.0);
                round(rect(at(x0), y(mid - 3.0), at(x0 + (x1 - x0) * part), y(mid + 3.0)), 3.0);
                set(0x98989F, 1.0);
                self.gfx.text(t, &long(a.secs), &fonts.time_right, rect(at(x1), y(row), at(w_box - 14.0), y(row + ROW_H)), brush);
            }
        }
        hits
    }
}

#[cfg(test)]
#[path = "tests/usage.rs"]
mod tests;
