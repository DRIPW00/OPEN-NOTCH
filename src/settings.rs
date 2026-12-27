//! Your notch settings: which pages show and in what order, the last page you were on, and
//! the options in Settings. Saved to a small text file (%APPDATA%\OpenNotch\settings.ini)
//! so they survive restarts.

use crate::ai::Who;
use crate::edge::Edge;
use crate::Page;

/// Every page you can arrange (Home is always first and always on). Claude only while the
/// feature is switched on (claude::ENABLED).
const ALL: &[Page] = if crate::claude::ENABLED {
    &[Page::Music, Page::Shelf, Page::Controls, Page::Network, Page::System, Page::Clipboard, Page::Claude, Page::Timer, Page::Todo, Page::Notes]
} else {
    &[Page::Music, Page::Shelf, Page::Controls, Page::Network, Page::System, Page::Timer, Page::Todo, Page::Notes]
};

/// These go where Claude's is, and with it.
const BESIDE: [Page; 3] = [Page::Codex, Page::Copilot, Page::Antigravity];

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
    /// Settings > General > Notifications: a large pop-up at once, instead of a line in the notch.
    pub notes_large: bool,
    /// Settings > General > Synced lyrics (asks lrclib.net; off until you turn it on).
    pub lyrics: bool,
    /// Settings > General > Full size with music: music keeps the notch out of the thin bar
    /// over maximised apps (on by default).
    pub music_full: bool,
    /// Settings > General > Game mode: nothing works while something is full screen.
    pub game_mode: bool,
    /// Settings > Motion > Look: the original interface instead of the new, animated one.
    pub classic: bool,
    /// Settings > Appearance > Material: index into glass::MATERIALS.
    pub material: usize,
    /// Settings > Appearance > Shape: a pill floating clear of the edge instead of a notch.
    pub pill: bool,
    /// How much Acrylic lets through, %.
    pub clear: u32,
    /// The parts that are switched off.
    pub off: Vec<Part>,
    /// Settings > General > Redesigned desktop: our own top bar, dock, Start and search.
    /// ("mac" in the file, from its first name.)
    pub redesigned: bool,
    /// Settings > Bar: what the top bar shows.
    pub bar: Vec<BarItem>,
    /// The top bar, and the dock, come out only when the pointer reaches their edge.
    pub bar_hides: bool,
    pub dock_hides: bool,
    /// Windows' own setting for that, which we may have switched off for the time being.
    pub their_hiding: crate::dock::Hides,
    /// A Start button in the dock, left of the apps.
    pub dock_start: bool,
    /// How tall the dock is, design px, and how long, % of the screen. 0: as the taskbar, and as its
    /// apps need.
    pub dock_h: u32,
    pub dock_len: u32,
    /// Between windows put into a layout, design px; and layouts of your own (tiles.rs).
    pub tile_gap: u32,
    pub own_tiles: Vec<Vec<crate::tiles::Zone>>,
    /// The apps pinned in Start, by ID; until you change them, those on the taskbar.
    pub pins: Option<Vec<String>>,
    /// Apps you pinned to the dock, and took off it, by ID: beside those Windows' taskbar has.
    pub dock: crate::dock::Pins,
    /// Resting on a window's picture in the dock shows the window itself.
    pub peeks: bool,
    /// A middle click on an app in the dock closes it; without this it opens another.
    pub middle_closes: bool,
    /// The waveform's style in the new look: 0 bars, 1 dots, 2 a line.
    pub eq: usize,
    /// Lyrics sooner (+) or later (-) than each player says, by its name, in tenths of a second.
    pub nudges: Vec<(String, i32)>,
    /// The same for single songs, by song_code.
    pub song_nudges: Vec<(String, i32)>,
    /// Settings > Extras: the weather on Home, where, and currency rates in search. All off until
    /// you turn them on: they ask the internet (online.rs).
    pub weather: bool,
    pub city: Option<crate::online::Place>,
    pub rates: bool,
    /// Settings > Extras: how long each app is used (usage.rs).
    pub screen_time: bool,
    /// Which of `start::LOOKS`.
    pub start_look: usize,
    /// The Windows on which Acrylic works; "?" before it: it was being tried (look.rs, `try_glass`).
    pub glass: String,
    /// Settings > Shortcuts: those switched off, by their place in shortcuts::SHORTCUTS.
    pub keys_off: Vec<usize>,
    /// Settings > AI: whose limits are shown, and whether all of them are on one tab.
    pub ai: Vec<Who>,
    pub ai_one: bool,
    /// What the timer was set to last, s.
    pub timer: u32,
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
/// What the notch, the top bar's pieces and the dock look like.
pub const SHAPES: [&str; 2] = ["Notch", "Pill"];
/// Acrylic lets this much through at most, %: a little black has to stay for the words.
pub const CLEAR_MAX: u32 = 90;
const CLEAR: u32 = 50;
/// Waveform styles (click it on the Music page).
pub const EQ_STYLES: usize = 3;
/// How a notification comes up: a line in the closed notch, or large, out of it.
pub const NOTES: [&str; 2] = ["In the notch", "Pop out"];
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
    /// Notifications.
    Bell,
    Lang,
    Battery,
    Clock,
    Power,
    /// Always there.
    Settings,
}

/// (item, name in the file, label, note), as listed in Settings.
pub const BAR_ITEMS: [(BarItem, &str, &str, &str); 9] = [
    (BarItem::App, "app", "App name", "The app you're in"),
    (BarItem::Start, "start", "Start button", "The Windows key opens it too"),
    (BarItem::Search, "search", "Search", "Windows key + S opens it too"),
    (BarItem::Tray, "tray", "Tray icons", "Every icon from Windows' own tray"),
    (BarItem::Bell, "bell", "Notifications", "What's waiting in Windows' notification centre"),
    (BarItem::Lang, "lang", "Keyboard language", "Shows when you have more than one"),
    (BarItem::Battery, "battery", "Battery", "On laptops"),
    (BarItem::Clock, "clock", "Date and time", "The closed notch shows the time too"),
    (BarItem::Power, "power", "Power", "Lock, sleep, sign out, restart, shut down"),
];
/// What can be switched off by itself, beside the pages, the shortcuts and what's in the bar. All of
/// it is on until you do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Notes, Song, Brightness, Caps, Battery, Device, Download, Limits,
    Colours, Shadow, Wave, Dots, Chip, ClaudeBar, CodexBar, CopilotBar, AntigravityBar, Calendar, Facts,
    Mixer, Mic, Awake, Dark, Lock, ScreenOff, Shot, Desktop, GrabText, GrabColour, Mirror, Layouts,
    Bar, Dock, Start, Tidy, Often, Previews, Strips, Tiles,
    Forecast, Drives,
    Updates,
}

/// Where in Settings a part is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place { PopUps, Looks, Closed, Home, Controls, Desk, Extras, About }

/// (part, name in the file, where it is, label, note), as listed in Settings.
pub const PARTS: [(Part, &str, Place, &str, &str); 42] = [
    (Part::Notes, "notes", Place::PopUps, "Notifications", "In the notch instead of Windows' own pop-ups"),
    (Part::Song, "song", Place::PopUps, "New song", "Its cover, title and artist as it starts; not in the top bar"),
    (Part::Brightness, "brightness", Place::PopUps, "Brightness", "The notch's slider as you change it"),
    (Part::Caps, "caps", Place::PopUps, "Caps Lock", "On or off, as you press it"),
    (Part::Battery, "battery", Place::PopUps, "Charger and battery", "Plugged in, pulled out, running low"),
    (Part::Device, "device", Place::PopUps, "Sound devices", "Where the sound goes now, and headphones running low"),
    (Part::Download, "download", Place::PopUps, "Downloads", "A file has arrived in your Downloads folder"),
    (Part::Limits, "limits", Place::PopUps, "AI limits", "One of them is 90% used"),
    (Part::Colours, "colours", Place::Looks, "Music colours", "Everything takes the colours of the cover while a song is on"),
    (Part::Shadow, "shadow", Place::Looks, "Soft shadows", "Under the open notch, menus, Start and Settings"),
    (Part::Wave, "wave", Place::Closed, "Waveform", "Moves with the music on the closed notch"),
    (Part::Dots, "dots", Place::Closed, "Camera and microphone dots", "Green and orange, while an app uses them"),
    (Part::Chip, "chip", Place::Closed, "Timer", "Counts down beside the clock or the song"),
    (Part::ClaudeBar, "claude_bar", Place::Closed, "Claude's limits", "In place of the clock while the Claude app is in front"),
    (Part::CodexBar, "codex_bar", Place::Closed, "Codex's limits", "In place of the clock while the Codex app is in front"),
    (Part::CopilotBar, "copilot_bar", Place::Closed, "Copilot's limits", "In place of the clock while VS Code or the Copilot app is in front"),
    (Part::AntigravityBar, "antigravity_bar", Place::Closed, "Antigravity's limits", "In place of the clock while Antigravity is in front"),
    (Part::Calendar, "calendar", Place::Home, "Calendar", "A click on the date opens it"),
    (Part::Facts, "facts", Place::Home, "Facts about today", "A click on the clock shows them"),
    (Part::Mixer, "mixer", Place::Controls, "Apps", "A volume for each app"),
    (Part::Mic, "mic", Place::Controls, "Microphone", "On or off"),
    (Part::Awake, "awake", Place::Controls, "Keep awake", "The screen stays on"),
    (Part::Dark, "dark", Place::Controls, "Dark mode", "Windows' dark or light colours"),
    (Part::Lock, "lock", Place::Controls, "Lock", "Locks the PC"),
    (Part::ScreenOff, "screen_off", Place::Controls, "Screen off", "Until you move the mouse"),
    (Part::Shot, "shot", Place::Controls, "Screenshot", "All of the screen, into Pictures > Screenshots"),
    (Part::Desktop, "desktop", Place::Controls, "Desktop", "Puts every window away, and back"),
    (Part::GrabText, "grab_text", Place::Controls, "Copy text", "From anything on the screen"),
    (Part::GrabColour, "grab_colour", Place::Controls, "Pick colour", "From anywhere on the screen"),
    (Part::Mirror, "mirror", Place::Controls, "Mirror", "Your camera"),
    (Part::Layouts, "layouts", Place::Controls, "Layouts", "Keeps your windows as they are, to put them back later"),
    (Part::Bar, "bar", Place::Desk, "Top bar", "Two pieces in the top corners"),
    (Part::Dock, "dock", Place::Desk, "Dock", "Without it Windows' own taskbar is back"),
    (Part::Start, "start", Place::Desk, "Start and search", "Without it the Windows key opens Windows' own"),
    (Part::Tidy, "tidy", Place::Desk, "Tidy Start", "Without manuals and uninstallers; what belongs together is in a folder"),
    (Part::Often, "often", Place::Desk, "New and often used", "A row in Start with new apps and those you use most"),
    (Part::Previews, "previews", Place::Desk, "Live pictures", "Of an app's windows, when you point at it in the dock"),
    (Part::Strips, "strips", Place::Desk, "Window colours", "The bar and the dock take those of a maximised window"),
    (Part::Tiles, "tiles", Place::Desk, "Layout bar", "Drag a window to the top and drop it on a part of a layout"),
    (Part::Forecast, "forecast", Place::Extras, "Forecast", "A click on Home's weather shows the next hours and days"),
    (Part::Drives, "drives", Place::Extras, "All drives", "Your other drives and partitions on the System page, if you have any"),
    (Part::Updates, "updates", Place::About, "Look for updates", "Asks GitHub each time OpenNotch starts. Nothing is installed by itself"),
];

/// What the notch doesn't have already.
const BAR_USUAL: [BarItem; 4] = [BarItem::App, BarItem::Tray, BarItem::Bell, BarItem::Power];

impl Prefs {
    /// Is that part on? Classic, the original, has all it had; the desktop and updates are the same in both.
    pub fn has(&self, part: Part) -> bool {
        !self.off.contains(&part) || self.classic && PARTS.iter().any(|p| p.0 == part && !matches!(p.2, Place::Desk | Place::About))
    }

    pub fn toggle_part(&mut self, part: Part) {
        match self.off.iter().position(|p| *p == part) {
            Some(i) => drop(self.off.remove(i)),
            None => self.off.push(part),
        }
    }

    /// The bar isn't always there: it hides, or is switched off.
    pub fn no_bar(&self) -> bool {
        self.bar_hides || !self.has(Part::Bar)
    }

    pub fn no_dock(&self) -> bool {
        self.dock_hides || !self.has(Part::Dock)
    }

    /// Whose limits are looked after: nobody's while their page is hidden (Settings > Pages).
    pub fn ai_wanted(&self) -> &[Who] {
        if self.hidden.contains(&Page::Claude) { &[] } else { &self.ai }
    }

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
        Prefs { order: ALL.to_vec(), hidden: Vec::new(), last: Page::Home, always_show: false, speed: 1, hover_ms: 300, open_mode: OPEN_HOVER, paused_hide: PAUSED_HIDE_DEFAULT, edge: Edge::Top, replace_flyouts: true, notes_large: false, lyrics: false, music_full: true, game_mode: true, classic: false, material: 0, pill: false, clear: CLEAR, off: Vec::new(), redesigned: true, bar: BAR_USUAL.to_vec(), bar_hides: false, dock_hides: false, their_hiding: Default::default(), dock_start: false, dock_h: 0, dock_len: 0, tile_gap: 0, own_tiles: Vec::new(), pins: None, dock: Default::default(), peeks: true, middle_closes: true, eq: 0, nudges: Vec::new(), song_nudges: Vec::new(), keys_off: Vec::new(), weather: false, city: None, rates: false, screen_time: false, start_look: 0, glass: String::new(), ai: vec![Who::Claude], ai_one: false, timer: 300 }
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
        Page::Codex => "Codex",
        Page::Copilot => "Copilot",
        Page::Antigravity => "Antigravity",
        Page::Clipboard => "Clipboard",
        Page::Timer => "Timer",
        Page::Todo => "To-do",
        Page::Notes => "Notifications",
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
        Page::Codex => "codex",
        Page::Copilot => "copilot",
        Page::Antigravity => "antigravity",
        Page::Clipboard => "clipboard",
        Page::Timer => "timer",
        Page::Todo => "todo",
        Page::Notes => "notifications",
    }
}

fn from_key(text: &str) -> Option<Page> {
    ALL.iter().copied().chain(BESIDE).find(|p| key(*p) == text.trim())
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

/// Files of ours that are there but couldn't be read: what's in them is still yours.
static UNREAD: std::sync::Mutex<Vec<std::path::PathBuf>> = std::sync::Mutex::new(Vec::new());

/// What's in a file of ours. Another program (a backup, a virus scanner) may hold it for a moment.
pub(crate) fn read_file(path: &std::path::Path) -> Option<Vec<u8>> {
    for wait in [20, 60, 120, 300, 0] {
        match std::fs::read(path) {
            Ok(bytes) => return Some(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return None,
            Err(_) => std::thread::sleep(std::time::Duration::from_millis(wait)),
        }
    }
    unread(path);
    None
}

/// It's there, but we don't know what it says.
pub(crate) fn unread(path: &std::path::Path) {
    if let Ok(mut unread) = UNREAD.lock() {
        unread.push(path.to_path_buf());
    }
}

/// Before a file is written over or removed: one we couldn't read is kept beside it as ".bak".
/// False if that can't be done now: then leave it alone.
pub(crate) fn put_aside(path: &std::path::Path) -> bool {
    let Ok(mut unread) = UNREAD.lock() else { return false };
    if !unread.iter().any(|p| p == path) {
        return true;
    }
    let mut aside = path.as_os_str().to_owned();
    aside.push(".bak");
    let done = std::fs::rename(path, aside).is_ok() || !path.exists();
    if done {
        unread.retain(|p| p != path);
    }
    done
}

/// Write a file all or nothing: a crash or a full disk leaves the one that was there.
pub(crate) fn replace_file(path: &std::path::Path, text: impl AsRef<[u8]>) -> std::io::Result<()> {
    use std::io::Write;
    if !put_aside(path) {
        return Err(std::io::ErrorKind::ResourceBusy.into());
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let done = std::fs::File::create(&tmp)
        .and_then(|mut f| f.write_all(text.as_ref()).and_then(|_| f.sync_all()))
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

/// Apps by ID: "a|b".
fn ids(v: &str) -> Vec<String> {
    v.split('|').map(str::trim).filter(|id| !id.is_empty()).map(str::to_string).collect()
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
        path().and_then(|p| read_file(&p)).map(|text| Prefs::parse(&String::from_utf8_lossy(&text))).unwrap_or_default()
    }

    fn parse(text: &str) -> Prefs {
        let mut prefs = Prefs { order: Vec::new(), ..Prefs::default() };
        for line in text.lines() {
            let Some((k, v)) = line.split_once('=') else { continue };
            let last = from_key(v);
            let pages: Vec<Page> = v.split(',').filter_map(from_key).filter(|p| !BESIDE.contains(p)).collect();
            match k.trim() {
                "order" => prefs.order = pages,
                "hidden" => prefs.hidden = pages,
                "last" => prefs.last = last.or(pages.first().copied()).unwrap_or(Page::Home),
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
                "notes" => prefs.notes_large = v.trim() == "large",
                "game_mode" => prefs.game_mode = v.trim() != "0",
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
                "ai" => prefs.ai = crate::ai::ALL.iter().filter(|a| v.split(',').any(|k| k.trim() == a.1)).map(|a| a.0).collect(),
                "ai_tabs" => prefs.ai_one = v.trim() == "one",
                "timer" => prefs.timer = v.trim().parse().ok().filter(|s| (1..86_400).contains(s)).unwrap_or(300),
                "weather" => prefs.weather = v.trim() == "1",
                "city" => prefs.city = crate::online::Place::parse(v),
                "rates" => prefs.rates = v.trim() == "1",
                "screen_time" => prefs.screen_time = v.trim() == "1",
                "start_look" => prefs.start_look = choice(v, crate::start::LOOKS.len(), 0),
                "glass" => prefs.glass = v.trim().to_string(),
                "keys_off" => prefs.keys_off = v.split(',').filter_map(|i| i.trim().parse().ok()).filter(|i| *i < crate::shortcuts::SHORTCUTS.len()).collect(),
                "middle_closes" => prefs.middle_closes = v.trim() != "0",
                "bar_hides" => prefs.bar_hides = v.trim() == "1",
                "dock_hides" => prefs.dock_hides = v.trim() == "1",
                "taskbar_hides" => prefs.their_hiding = match v.trim() { "on" => crate::dock::Hides::On, "held" => crate::dock::Hides::Held, _ => crate::dock::Hides::Off },
                "dock_start" => prefs.dock_start = v.trim() == "1",
                "dock_height" => prefs.dock_h = v.trim().parse().ok().filter(|h| crate::onepiece::HEIGHTS.contains(h)).unwrap_or(0),
                "tile_gap" => prefs.tile_gap = v.trim().parse().unwrap_or(0).min(crate::tiles::MOST_GAP),
                "own_tiles" => prefs.own_tiles = crate::tiles::parse(v),
                "dock_length" => prefs.dock_len = v.trim().parse().ok().filter(|l| crate::onepiece::LENGTHS.contains(l)).unwrap_or(0),
                // "mac" up to 2.0, when it was off at first: read no more, so it's on after the update (user, 27 Dec 2026).
                "desktop" => prefs.redesigned = v.trim() == "1",
                "bar" => prefs.bar = BAR_ITEMS.iter().filter(|b| v.split(',').any(|k| k.trim() == b.1)).map(|b| b.0).collect(),
                "pins" => prefs.pins = Some(ids(v)),
                "dock_more" => prefs.dock.more = ids(v),
                "dock_fewer" => prefs.dock.fewer = ids(v),
                "peeks" => prefs.peeks = v.trim() != "0",
                "eq" => prefs.eq = choice(v, EQ_STYLES, 0),
                // They were numbers: 1 was Mica, 3 Liquid glass. Acrylic is the nearest to both.
                "material" => prefs.material = matches!(v.trim(), "acrylic" | "1" | "2" | "3") as usize,
                "clear" => prefs.clear = v.trim().parse().unwrap_or(CLEAR).min(CLEAR_MAX),
                "off" => prefs.off = PARTS.iter().filter(|p| v.split(',').any(|k| k.trim() == p.1)).map(|p| p.0).collect(),
                "shape" => prefs.pill = v.trim() == "pill",
                "look" => prefs.classic = v.trim() == "classic",
                "edge" => prefs.edge = Edge::from_key(v).unwrap_or_default(),
                _ => {}
            }
        }
        // From before there was a bell: it's there until you take it out.
        if text.lines().any(|l| l.starts_with("bar=")) && !prefs.bar.is_empty() && !text.lines().any(|l| l.starts_with("material=")) {
            prefs.bar.push(BarItem::Bell);
        }
        // One switch was for the volume and notifications both.
        if !prefs.replace_flyouts && !text.lines().any(|l| l.starts_with("off=")) {
            prefs.off.push(Part::Notes);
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
        let _ = replace_file(&path, self.text());
    }

    fn text(&self) -> String {
        let list = |pages: &[Page]| pages.iter().map(|p| key(*p)).collect::<Vec<_>>().join(",");
        let bar = BAR_ITEMS.iter().filter(|b| self.bar.contains(&b.0)).map(|b| b.1).collect::<Vec<_>>().join(",");
        let pins = self.pins.as_ref().map(|p| format!("pins={}\n", p.join("|"))).unwrap_or_default() + if self.middle_closes { "" } else { "middle_closes=0\n" };
        let docked: String = [("dock_more", &self.dock.more), ("dock_fewer", &self.dock.fewer)].iter().filter(|d| !d.1.is_empty()).map(|d| format!("{}={}\n", d.0, d.1.join("|"))).collect();
        let pins = pins + &if self.timer == 300 { String::new() } else { format!("timer={}\n", self.timer) };
        let ai: Vec<&str> = crate::ai::ALL.iter().filter(|a| self.ai.contains(&a.0)).map(|a| a.1).collect();
        let pins = pins + &if ai == ["claude"] { String::new() } else { format!("ai={}\n", ai.join(",")) } + if self.ai_one { "ai_tabs=one\n" } else { "" };
        let pins = pins + &docked + if self.peeks { "" } else { "peeks=0\n" } + if self.game_mode { "" } else { "game_mode=0\n" } + if self.notes_large { "notes=large\n" } else { "" };
        let pins = pins + &self.city.as_ref().map(|c| format!("city={}\n", c.text())).unwrap_or_default();
        let off = self.keys_off.iter().map(usize::to_string).collect::<Vec<_>>().join(",");
        let pins = pins + &if off.is_empty() { off } else { format!("keys_off={off}\n") };
        let songs = self.song_nudges.iter().map(|(song, by)| format!("{song}:{by}")).collect::<Vec<_>>().join("|");
        let pins = pins + &if songs.is_empty() { songs } else { format!("song_nudges={songs}\n") };
        let text = format!(
            "order={}\nhidden={}\nlast={}\nalways_show={}\nspeed={}\nhover_ms={}\nopen={}\npaused_hide={}\nedge={}\nflyouts={}\nlyrics={}\nmusic_full={}\nlook={}\nlyrics_nudge={}\nmac={}\ndesktop={}\neq={}\nbar={bar}\n",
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
            self.redesigned as u8, // for an earlier version, should you go back to one
            self.redesigned as u8,
            self.eq
        );
        let off = PARTS.iter().filter(|p| self.off.contains(&p.0)).map(|p| p.1).collect::<Vec<_>>().join(",");
        let looks = format!("material={}\nshape={}\nclear={}\noff={off}\n", if self.material == 0 { "black" } else { "acrylic" }, if self.pill { "pill" } else { "notch" }, self.clear);
        let glass = if self.glass.is_empty() { String::new() } else { format!("glass={}\n", self.glass) };
        let theirs = match self.their_hiding { crate::dock::Hides::Off => "", crate::dock::Hides::On => "taskbar_hides=on\n", crate::dock::Hides::Held => "taskbar_hides=held\n" };
        let own = if self.own_tiles.is_empty() { String::new() } else { format!("own_tiles={}\n", crate::tiles::text(&self.own_tiles)) };
        let size = [("dock_height", self.dock_h), ("dock_length", self.dock_len), ("tile_gap", self.tile_gap), ("start_look", self.start_look as u32)].iter().filter(|v| v.1 > 0).map(|v| format!("{}={}\n", v.0, v.1)).collect::<String>();
        text + &looks + &glass + &pins + theirs + &size + &own + &[(self.bar_hides, "bar_hides"), (self.dock_hides, "dock_hides"), (self.dock_start, "dock_start"), (self.weather, "weather"), (self.rates, "rates"), (self.screen_time, "screen_time")].iter().filter(|o| o.0).map(|o| format!("{}=1\n", o.1)).collect::<String>()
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
