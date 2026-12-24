//! Your notch settings: which pages show and in what order, the last page you were on, and
//! the options in Settings. Saved to a small text file (%APPDATA%\OpenNotch\settings.ini)
//! so they survive restarts.

use crate::edge::Edge;
use crate::Page;

/// Every page you can arrange (Home is always first and always on). Claude only while the
/// feature is switched on (claude::ENABLED).
const ALL: &[Page] = if crate::claude::ENABLED {
    &[Page::Music, Page::Shelf, Page::Controls, Page::Network, Page::System, Page::Clipboard, Page::Claude]
} else {
    &[Page::Music, Page::Shelf, Page::Controls, Page::Network, Page::System]
};

#[derive(Clone, Debug, PartialEq)]
pub struct Prefs {
    /// Page order after Home.
    pub order: Vec<Page>,
    pub hidden: Vec<Page>,
    /// The page you were on last: the card opens there.
    pub last: Page,
    /// "Always show": never shrink to the thin bar over full-screen or maximised apps.
    pub always_show: bool,
    /// Animation speed: index into SPEEDS.
    pub speed: usize,
    /// How long the pointer rests on the notch (or the full-screen bar) before it opens, ms.
    pub hover_ms: u32,
    /// What opens the notch: index into OPEN_MODES.
    pub open_mode: usize,
    /// How long paused music stays on the closed notch: index into PAUSED_HIDE.
    pub paused_hide: usize,
    /// Settings > General > Replace Windows pop-ups: the notch's slider instead of Windows'.
    pub replace_flyouts: bool,
    /// Settings > General > Synced lyrics (asks lrclib.net; off until you turn it on).
    pub lyrics: bool,
    /// Settings > General > Full size with music: music keeps the notch out of the thin bar
    /// over maximised apps (on by default).
    pub music_full: bool,
    /// Settings > Motion > Look: the original interface instead of the new, animated one.
    pub classic: bool,
    /// Settings > General > Redesigned desktop: our own top bar, dock, Start and search.
    /// ("mac" in the file, from its first name.)
    pub redesigned: bool,
    /// Settings > Bar: what the top bar shows.
    pub bar: Vec<BarItem>,
    /// The top bar, and the dock, come out only when the pointer reaches their edge.
    pub bar_hides: bool,
    pub dock_hides: bool,
    /// The apps pinned in Start, by ID; until you change them, those on the taskbar.
    pub pins: Option<Vec<String>>,
    /// The dock follows Windhawk's taskbar mods.
    pub windhawk: bool,
    /// The waveform's style in the new look: 0 bars, 1 dots, 2 a line.
    pub eq: usize,
    /// Lyrics sooner (+) or later (-) than each player says, by its name, in tenths of a second.
    pub nudges: Vec<(String, i32)>,
    /// The same for single songs, by song_code.
    pub song_nudges: Vec<(String, i32)>,
    /// The screen edge the notch sits on.
    pub edge: Edge,
}

/// Paused music goes back to the clock after: (label, seconds; None = never).
pub const PAUSED_HIDE: [(&str, Option<u32>); 5] = [("Never", None), ("10 s", Some(10)), ("30 s", Some(30)), ("1 min", Some(60)), ("5 min", Some(300))];
const PAUSED_HIDE_DEFAULT: usize = 2;

/// Animation speed choices: (label, how much faster than normal time runs).
pub const SPEEDS: [(&str, f32); 7] = [
    ("Slow", 0.7),
    ("Normal", 1.0),
    ("Fast", 1.4),
    ("Faster", 2.0),
    ("Gotta go faster", 3.0),
    ("Faster faster fasterrrr", 5.0),
    ("Wally West", 10.0),
];
/// Lyrics timing goes this many tenths of a second either way.
const NUDGE_MAX: i32 = 30;
/// The player Lyrics timing is for when none is open.
pub const NUDGE_APP: &str = "Apple Music";
/// The interface: the new animated one, or the original.
pub const LOOKS: [&str; 2] = ["New", "Classic"];
/// Waveform styles (click it on the Music page).
pub const EQ_STYLES: usize = 3;
/// What opens the notch: resting the pointer on it, clicking it, or either.
pub const OPEN_MODES: [&str; 3] = ["Hover", "Click", "Both"];
const OPEN_HOVER: usize = 0;
const OPEN_CLICK: usize = 1;

/// The hover delay you can type: 0.15–1.5 s.
pub const HOVER_MIN_MS: u32 = 150;
pub const HOVER_MAX_MS: u32 = 1500;

/// A typed hover delay in seconds ("0.4", ".75", "1") -> milliseconds, kept within
/// 0.15–1.5 s. None if it isn't a number (the old value stays).
pub fn parse_delay(text: &str) -> Option<u32> {
    let secs: f32 = text.trim().trim_end_matches('s').trim().parse().ok()?;
    if !secs.is_finite() {
        return None;
    }
    Some(((secs * 1000.0).round() as i64).clamp(HOVER_MIN_MS as i64, HOVER_MAX_MS as i64) as u32)
}

/// Milliseconds as the box shows them: "0.3", "0.75", "1.5".
pub fn delay_text(ms: u32) -> String {
    let text = format!("{:.3}", ms as f32 / 1000.0);
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

/// A choice index from the file; anything unreadable or out of range is the default.
fn choice(v: &str, count: usize, default: usize) -> usize {
    v.trim().parse::<usize>().ok().filter(|i| *i < count).unwrap_or(default)
}

/// Something the top bar can show.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum BarItem {
    App,
    Start,
    Search,
    Tray,
    Lang,
    Battery,
    Clock,
    Power,
    /// Always there.
    Settings,
}

/// (item, name in the file, label, note), as listed in Settings.
pub const BAR_ITEMS: [(BarItem, &str, &str, &str); 8] = [
    (BarItem::App, "app", "App name", "The app you're in"),
    (BarItem::Start, "start", "Start button", "The Windows key opens it too"),
    (BarItem::Search, "search", "Search", "Windows key + S opens it too"),
    (BarItem::Tray, "tray", "Tray icons", "Every icon from Windows' own tray"),
    (BarItem::Lang, "lang", "Keyboard language", "Shows when you have more than one"),
    (BarItem::Battery, "battery", "Battery", "On laptops"),
    (BarItem::Clock, "clock", "Date and time", "The closed notch shows the time too"),
    (BarItem::Power, "power", "Power", "Lock, sleep, sign out, restart, shut down"),
];
/// What the notch doesn't have already.
const BAR_USUAL: [BarItem; 3] = [BarItem::App, BarItem::Tray, BarItem::Power];

impl Prefs {
    /// Show something in the top bar, or stop.
    pub fn toggle_bar(&mut self, item: BarItem) {
        match self.bar.iter().position(|b| *b == item) {
            Some(i) => drop(self.bar.remove(i)),
            None => self.bar.push(item),
        }
    }
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs { order: ALL.to_vec(), hidden: Vec::new(), last: Page::Home, always_show: false, speed: 1, hover_ms: 300, open_mode: OPEN_HOVER, paused_hide: PAUSED_HIDE_DEFAULT, edge: Edge::Top, replace_flyouts: true, lyrics: false, music_full: true, classic: false, redesigned: false, bar: BAR_USUAL.to_vec(), bar_hides: false, dock_hides: false, pins: None, windhawk: true, eq: 0, nudges: Vec::new(), song_nudges: Vec::new() }
    }
}

pub fn name(page: Page) -> &'static str {
    match page {
        Page::Home => "Home",
        Page::Music => "Music",
        Page::Shelf => "File shelf",
        Page::Controls => "Controls",
        Page::Network => "Network",
        Page::System => "System",
        Page::Claude => "Claude",
        Page::Clipboard => "Clipboard",
    }
}

fn key(page: Page) -> &'static str {
    match page {
        Page::Home => "home",
        Page::Music => "music",
        Page::Shelf => "shelf",
        Page::Controls => "controls",
        Page::Network => "network",
        Page::System => "system",
        Page::Claude => "claude",
        Page::Clipboard => "clipboard",
    }
}

fn from_key(text: &str) -> Option<Page> {
    ALL.iter().copied().find(|p| key(*p) == text.trim())
}

fn path() -> Option<std::path::PathBuf> {
    Some(settings_in(std::path::Path::new(&std::env::var_os("APPDATA")?)))
}

/// <base>\OpenNotch\settings.ini. Up to R1.03 the app was called Dynamic Island and saved to
/// <base>\DynamicIsland: copy that file over once so nobody loses their settings.
fn settings_in(base: &std::path::Path) -> std::path::PathBuf {
    let new = base.join("OpenNotch").join("settings.ini");
    let old = base.join("DynamicIsland").join("settings.ini");
    if !new.exists() && old.exists() {
        let _ = std::fs::create_dir_all(base.join("OpenNotch"));
        let _ = std::fs::copy(&old, &new);
    }
    new
}

/// Write a file all or nothing: a crash or a full disk leaves the one that was there.
pub(crate) fn replace_file(path: &std::path::Path, text: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let done = std::fs::File::create(&tmp)
        .and_then(|mut f| f.write_all(text.as_bytes()).and_then(|_| f.sync_all()))
        .and_then(|_| std::fs::rename(&tmp, path));
    if done.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    done
}

/// "On time", "0.2 s sooner", "0.3 s later"
pub fn nudge_text(nudge: i32) -> String {
    let by = nudge.abs() as f32 / 10.0;
    match nudge {
        0 => "On time".to_string(),
        n if n > 0 => format!("{by:.1} s sooner"),
        _ => format!("{by:.1} s later"),
    }
}

fn steps(list: &[(String, i32)], key: &str) -> i32 {
    list.iter().find(|n| n.0 == key).map_or(0, |n| n.1)
}

fn step(list: &mut Vec<(String, i32)>, key: &str, by: i32) {
    let to = steps(list, key).saturating_add(by).clamp(-NUDGE_MAX, NUDGE_MAX);
    list.retain(|n| n.0 != key);
    if to != 0 {
        list.push((key.to_string(), to));
    }
}

/// A song as a number (FNV-1a), so what you listen to can't be read from the settings file.
pub fn song_code(s: &crate::media::Session) -> String {
    let hash = |text: &str| text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
    format!("{:016x}", hash(&format!("{}\n{}", s.title, s.artist)))
}

impl Prefs {
    pub fn load() -> Prefs {
        path().and_then(|p| std::fs::read_to_string(p).ok()).map(|text| Prefs::parse(&text)).unwrap_or_default()
    }

    fn parse(text: &str) -> Prefs {
        let mut prefs = Prefs { order: Vec::new(), ..Prefs::default() };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let pages: Vec<Page> = v.split(',').filter_map(from_key).collect();
            match k.trim() {
                "order" => prefs.order = pages,
                "hidden" => prefs.hidden = pages,
                "last" => prefs.last = pages.first().copied().unwrap_or(Page::Home),
                "always_show" => prefs.always_show = v.trim() == "1",
                "speed" => prefs.speed = choice(v, SPEEDS.len(), 1),
                "hover_ms" => {
                    if let Ok(ms) = v.trim().parse::<u32>() {
                        prefs.hover_ms = ms.clamp(HOVER_MIN_MS, HOVER_MAX_MS);
                    }
                }
                "open" => prefs.open_mode = choice(v, OPEN_MODES.len(), OPEN_HOVER),
                "paused_hide" => prefs.paused_hide = choice(v, PAUSED_HIDE.len(), PAUSED_HIDE_DEFAULT),
                "flyouts" => prefs.replace_flyouts = v.trim() != "0",
                "lyrics" => prefs.lyrics = v.trim() == "1",
                "music_full" => prefs.music_full = v.trim() != "0",
                "lyrics_nudge" => {
                    // "Apple Music:3|Spotify:-2"; it used to be one number, for Apple Music.
                    for one in v.split('|') {
                        let (app, by) = one.rsplit_once(':').unwrap_or((NUDGE_APP, one));
                        prefs.nudge(app.trim(), by.trim().parse().unwrap_or(0));
                    }
                }
                "song_nudges" => {
                    for (song, by) in v.split('|').filter_map(|one| one.split_once(':')) {
                        prefs.nudge_song(song.trim(), by.trim().parse().unwrap_or(0));
                    }
                }
                "windhawk" => prefs.windhawk = v.trim() != "0",
                "bar_hides" => prefs.bar_hides = v.trim() == "1",
                "dock_hides" => prefs.dock_hides = v.trim() == "1",
                "mac" => prefs.redesigned = v.trim() == "1",
                "bar" => prefs.bar = BAR_ITEMS.iter().filter(|b| v.split(',').any(|k| k.trim() == b.1)).map(|b| b.0).collect(),
                "pins" => prefs.pins = Some(v.split('|').map(str::trim).filter(|id| !id.is_empty()).map(str::to_string).collect()),
                "eq" => prefs.eq = choice(v, EQ_STYLES, 0),
                "look" => prefs.classic = v.trim() == "classic",
                "edge" => prefs.edge = Edge::from_key(v).unwrap_or_default(),
                _ => {}
            }
        }
        // Keep the order valid: no repeats, and any page missing from it goes at the end.
        let mut order: Vec<Page> = Vec::new();
        for p in prefs.order.into_iter().chain(ALL.iter().copied()) {
            if !order.contains(&p) {
                order.push(p);
            }
        }
        prefs.order = order;
        prefs
    }

    pub fn nudge_for(&self, app: &str) -> i32 {
        steps(&self.nudges, app)
    }

    pub fn nudge(&mut self, app: &str, by: i32) {
        step(&mut self.nudges, app, by);
    }

    pub fn nudge_song(&mut self, song: &str, by: i32) {
        step(&mut self.song_nudges, song, by);
    }

    /// How much sooner a song's lyrics go than its player says, s: the player's part and its own.
    pub fn lyrics_shift(&self, s: &crate::media::Session) -> f64 {
        (self.nudge_for(&s.app_name) + self.song_nudge(s)) as f64 * 0.1
    }

    pub fn song_nudge(&self, s: &crate::media::Session) -> i32 {
        steps(&self.song_nudges, &song_code(s))
    }

    pub fn save(&self) {
        let Some(path) = path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = replace_file(&path, &self.text());
    }

    fn text(&self) -> String {
        let list = |pages: &[Page]| pages.iter().map(|p| key(*p)).collect::<Vec<_>>().join(",");
        let bar = BAR_ITEMS.iter().filter(|b| self.bar.contains(&b.0)).map(|b| b.1).collect::<Vec<_>>().join(",");
        let pins = self.pins.as_ref().map(|p| format!("pins={}\n", p.join("|"))).unwrap_or_default() + if self.windhawk { "" } else { "windhawk=0\n" };
        let songs = self.song_nudges.iter().map(|(song, by)| format!("{song}:{by}")).collect::<Vec<_>>().join("|");
        let pins = pins + &if songs.is_empty() { songs } else { format!("song_nudges={songs}\n") };
        let text = format!(
            "order={}\nhidden={}\nlast={}\nalways_show={}\nspeed={}\nhover_ms={}\nopen={}\npaused_hide={}\nedge={}\nflyouts={}\nlyrics={}\nmusic_full={}\nlook={}\nlyrics_nudge={}\nmac={}\neq={}\nbar={bar}\n",
            list(&self.order),
            list(&self.hidden),
            key(self.last),
            self.always_show as u8,
            self.speed,
            self.hover_ms,
            self.open_mode,
            self.paused_hide,
            self.edge.key(),
            self.replace_flyouts as u8,
            self.lyrics as u8,
            self.music_full as u8,
            if self.classic { "classic" } else { "new" },
            self.nudges.iter().map(|(app, by)| format!("{app}:{by}")).collect::<Vec<_>>().join("|"),
            self.redesigned as u8,
            self.eq
        );
        text + &pins + &[(self.bar_hides, "bar_hides"), (self.dock_hides, "dock_hides")].iter().filter(|o| o.0).map(|o| format!("{}=1\n", o.1)).collect::<String>()
    }

    /// Resting the pointer on the notch opens it (Hover or Both).
    pub fn hover_opens(&self) -> bool {
        self.open_mode != OPEN_CLICK
    }

    /// Clicking the notch opens it (Click or Both).
    pub fn click_opens(&self) -> bool {
        self.open_mode != OPEN_HOVER
    }

    pub fn toggle(&mut self, page: Page) {
        if self.hidden.contains(&page) {
            self.hidden.retain(|p| *p != page);
        } else {
            self.hidden.push(page);
        }
    }

    /// Move the page at `from` to position `to`.
    pub fn reorder(&mut self, from: usize, to: usize) {
        if from < self.order.len() && to < self.order.len() && from != to {
            let page = self.order.remove(from);
            self.order.insert(to, page);
        }
    }
}

#[cfg(test)]
#[path = "tests/settings.rs"]
mod tests;
