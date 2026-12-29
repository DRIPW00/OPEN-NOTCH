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
    /// Settings > Notifications > Volume: the notch's slider instead of Windows'.
    pub replace_flyouts: bool,
    /// Settings > Notifications > Display: a large pop-up at once, instead of a line in the notch.
    pub notes_large: bool,
    /// Settings > Music > Synced lyrics (asks lrclib.net; off until you turn it on).
    pub lyrics: bool,
    /// Settings > Music > Full size during playback: music keeps the notch out of the thin bar
    /// over maximised apps (on by default).
    pub music_full: bool,
    /// Settings > General > Game mode: nothing works while something is full screen.
    pub game_mode: bool,
    /// Settings > Appearance > Style: the original interface instead of the new, animated one.
    pub classic: bool,
    /// Settings > Appearance > Material: index into glass::MATERIALS.
    pub material: usize,
    /// Settings > Appearance > Shape: a pill floating clear of the edge instead of a notch.
    pub pill: bool,
    /// Settings > Appearance > Motion: nothing moves while Windows' animation effects are off.
    pub follow_motion: bool,
    /// How much Acrylic lets through, %.
    pub clear: u32,
    /// Settings > Appearance: the rest of how glass looks.
    pub tuning: crate::glass::Tuning,
    /// The parts that are switched off.
    pub off: Vec<Part>,
    /// Settings > General > OpenNotch desktop: our own top bar, dock, Start and search.
    /// ("mac" in the file, from its first name.)
    pub redesigned: bool,
    /// Settings > Top bar: what the top bar shows.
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
    /// Layouts of your own (tiles.rs).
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
    /// Settings > Tabs > Home, and Start menu: the weather on Home, where, and currency rates in search. All off until
    /// you turn them on: they ask the internet (online.rs).
    pub weather: bool,
    pub city: Option<crate::online::Place>,
    pub rates: bool,
    /// Settings > General > Screen time: how long each app is used (usage.rs).
    pub screen_time: bool,
    /// Which of `start::LOOKS`.
    pub start_look: usize,
    /// Which of `overview::LOOKS`.
    pub overview: usize,
    /// The Windows on which Acrylic and Alt + Tab's wall work; "?" before it: they were being tried
    /// (look.rs, `try_calls`).
    pub glass: String,
    /// The same for Liquid, which hangs on the graphics driver too: it's tried anew at each start.
    pub liquid: String,
    /// Settings > General: those switched off, by their place in shortcuts::SHORTCUTS.
    pub keys_off: Vec<usize>,
    /// Settings > AI usage: whose limits are shown, and whether all of them are on one tab.
    pub ai: Vec<Who>,
    pub ai_one: bool,
    /// What the timer was set to last, s.
    pub timer: u32,
    /// The screen edge the notch sits on.
    pub edge: Edge,
    /// Settings > Wallpaper: desktop & synced lock screen (static images or live video).
    pub wall: Wallpaper,
}

/// Wallpaper changer settings (Settings > Wallpaper).
#[derive(Clone, Debug, PartialEq)]
pub struct Wallpaper {
    /// Whether OpenNotch manages the wallpaper.
    pub on: bool,
    /// Local image, video, or folder path.
    pub path: String,
    /// Index into `WALL_FITS`: Fill, Fit, Stretch, Center, Span.
    pub fit: usize,
    /// Sync desktop wallpaper (or video poster frame) to the Windows lock screen.
    pub sync_lock: bool,
    /// Slideshow interval when `path` is a folder (index into `WALL_INTERVALS`).
    pub interval: usize,
    /// Shuffle order for folder slideshows.
    pub shuffle: bool,
    /// Advance to the next item in the folder when unlocking Windows.
    pub on_unlock: bool,
    /// Live video: pause while a full-screen or maximised window covers the desktop.
    pub pause_covered: bool,
    /// Live video: pause while Windows battery saver is on.
    pub pause_saver: bool,
    /// Live video: mute audio (on by default).
    pub muted: bool,
    /// Live video: volume 0..=100 when unmuted.
    pub volume: u32,
    /// Live lock screen (Windows screensaver `.scr` mode).
    pub saver: bool,
    /// Idle wait before live lock screen starts (index into `SAVER_WAITS`).
    pub saver_wait: usize,
    /// Require Windows sign-in (PIN / Hello) when waking from the live lock screen.
    pub saver_lock: bool,
    /// Show sleek clock and date overlay on the live lock screen.
    pub saver_clock: bool,
}

impl Default for Wallpaper {
    fn default() -> Self {
        Wallpaper {
            on: false,
            path: String::new(),
            fit: 0,
            sync_lock: true,
            interval: 3,
            shuffle: false,
            on_unlock: false,
            pause_covered: true,
            pause_saver: true,
            muted: true,
            volume: 25,
            saver: false,
            saver_wait: 2,
            saver_lock: true,
            saver_clock: true,
        }
    }
}

/// Idle wait choices before the live lock screen starts: (label, seconds).
pub const SAVER_WAITS: [(&str, u32); 6] = [
    ("1 minute", 60),
    ("2 minutes", 120),
    ("5 minutes", 300),
    ("10 minutes", 600),
    ("15 minutes", 900),
    ("30 minutes", 1800),
];

/// How the wallpaper is fitted to the screen.
pub const WALL_FITS: [&str; 5] = ["Fill", "Fit", "Stretch", "Center", "Span"];
/// Folder slideshow intervals: (label, seconds; None = manual only).
pub const WALL_INTERVALS: [(&str, Option<u32>); 6] = [
    ("Manual", None),
    ("5 minutes", Some(5 * 60)),
    ("15 minutes", Some(15 * 60)),
    ("30 minutes", Some(30 * 60)),
    ("1 hour", Some(3600)),
    ("Daily", Some(24 * 3600)),
];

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
pub(crate) const CLEAR: u32 = 50;
/// Waveform styles (click it on the Music page).
pub const EQ_STYLES: usize = 3;
/// How a notification comes up: a line in the closed notch, or large, out of it.
pub const NOTES: [&str; 2] = ["Compact", "Expanded"];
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

/// (item, name in the file, label).
pub const BAR_ITEMS: [(BarItem, &str, &str); 9] = [
    (BarItem::App, "app", "App name"),
    (BarItem::Start, "start", "Start button"),
    (BarItem::Search, "search", "Search"),
    (BarItem::Tray, "tray", "Tray icons"),
    (BarItem::Bell, "bell", "Notifications"),
    (BarItem::Lang, "lang", "Input language"),
    (BarItem::Battery, "battery", "Battery"),
    (BarItem::Clock, "clock", "Date and time"),
    (BarItem::Power, "power", "Power"),
];
/// What can be switched off by itself, beside the pages, the shortcuts and what's in the bar. All of
/// it is on until you do.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Part {
    Notes, Song, Brightness, Caps, Battery, Device, Download, Limits,
    Colours, Shadow, Wave, Karaoke, Dots, Chip, ClaudeBar, CodexBar, CopilotBar, AntigravityBar, Calendar, Facts,
    Mixer, Mic, Awake, Dark, Lock, ScreenOff, Shot, Desktop, GrabText, GrabColour, Mirror, Layouts,
    Bar, Dock, Start, Tidy, Often, Previews, Strips, Tiles, Fill, Wall, Overview,
    Forecast, Drives,
    Updates,
}

/// (part, name in the file, whether Classic has it as well, label, note).
pub const PARTS: [(Part, &str, bool, &str, &str); 46] = [
    (Part::Notes, "notes", false, "Notifications", ""),
    (Part::Song, "song", false, "Announce new tracks", "Shows the cover, title and artist. Not available in the top bar."),
    (Part::Brightness, "brightness", false, "Brightness", ""),
    (Part::Caps, "caps", false, "Caps Lock", ""),
    (Part::Battery, "battery", false, "Charging and battery", ""),
    (Part::Device, "device", false, "Audio devices", ""),
    (Part::Download, "download", false, "Downloads", ""),
    (Part::Limits, "limits", false, "Alert at 90% usage", ""),
    (Part::Colours, "colours", false, "Album art colours", "Applies the colours of the cover to OpenNotch."),
    (Part::Shadow, "shadow", false, "Shadows", ""),
    (Part::Wave, "wave", false, "Waveform", ""),
    (Part::Karaoke, "karaoke", false, "Karaoke mode", "Word-by-word glow, highlighting and smooth scroll."),
    (Part::Dots, "dots", false, "Camera and microphone indicators", "Shown while an app uses the camera or the microphone."),
    (Part::Chip, "chip", false, "Running timer", "Shown next to the clock or the current track."),
    (Part::ClaudeBar, "claude_bar", false, "Claude", ""),
    (Part::CodexBar, "codex_bar", false, "Codex", ""),
    (Part::CopilotBar, "copilot_bar", false, "GitHub Copilot", ""),
    (Part::AntigravityBar, "antigravity_bar", false, "Google Antigravity", ""),
    (Part::Calendar, "calendar", false, "Calendar", "Opens when you click the date."),
    (Part::Facts, "facts", false, "Daily facts", "Open when you click the time."),
    (Part::Mixer, "mixer", false, "Volume mixer", ""),
    (Part::Mic, "mic", false, "Microphone", ""),
    (Part::Awake, "awake", false, "Keep awake", ""),
    (Part::Dark, "dark", false, "Dark mode", ""),
    (Part::Lock, "lock", false, "Lock", ""),
    (Part::ScreenOff, "screen_off", false, "Turn off display", ""),
    (Part::Shot, "shot", false, "Screenshot", ""),
    (Part::Desktop, "desktop", false, "Show desktop", ""),
    (Part::GrabText, "grab_text", false, "Copy text", ""),
    (Part::GrabColour, "grab_colour", false, "Colour picker", ""),
    (Part::Mirror, "mirror", false, "Camera mirror", ""),
    (Part::Layouts, "layouts", false, "Window layouts", ""),
    (Part::Bar, "bar", true, "Show top bar", ""),
    (Part::Dock, "dock", true, "Show dock", "When off, the Windows taskbar is shown."),
    (Part::Start, "start", true, "OpenNotch Start menu", "When off, the Windows key opens the Windows Start menu."),
    (Part::Tidy, "tidy", true, "Hide manuals and uninstallers", "Related shortcuts are grouped in folders."),
    (Part::Often, "often", true, "New and frequently used apps", ""),
    (Part::Previews, "previews", true, "Window previews", "Live thumbnails when you point at an app."),
    (Part::Strips, "strips", true, "Match window colours", "The top bar and dock take the colours of a maximised window."),
    (Part::Tiles, "tiles", true, "Layout bar", "Appears when you drag a window to the top of the screen."),
    (Part::Fill, "fill", true, "Suggest windows for free areas", "Offers your open windows for the remaining areas of a layout."),
    (Part::Overview, "overview", true, "Windows + Tab", "Replaces Task View."),
    (Part::Wall, "wall", true, "Alt + Tab", "Replaces the Windows app switcher."),
    (Part::Forecast, "forecast", false, "Hourly and daily forecast", ""),
    (Part::Drives, "drives", false, "Show all drives", "Includes drives other than the Windows drive."),
    (Part::Updates, "updates", true, "Check for updates automatically", "Runs at startup. Updates are installed only when you choose to."),
];

/// What the notch doesn't have already.
const BAR_USUAL: [BarItem; 4] = [BarItem::App, BarItem::Tray, BarItem::Bell, BarItem::Power];

/// A slider's place, half way unless it says otherwise.
fn percent(v: &str) -> u32 {
    v.trim().parse().unwrap_or(50).min(100)
}

impl Prefs {
    /// Is that part on? Classic, the original, has all it had; the desktop and updates are the same in both.
    pub fn has(&self, part: Part) -> bool {
        !self.off.contains(&part) || self.classic && PARTS.iter().any(|p| p.0 == part && !p.2)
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

    /// Whose limits are looked after: nobody's while their page is hidden (Settings > Tabs).
    pub fn ai_wanted(&self) -> &[Who] {
        if self.hidden.contains(&Page::Claude) { &[] } else { &self.ai }
    }

    /// Are limits shown in place of the clock, of any service with a tab? One switch in Settings for all.
    pub fn ai_bars(&self) -> bool {
        self.ai_wanted().iter().any(|w| self.has(w.bar()))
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
        Prefs { order: ALL.to_vec(), hidden: Vec::new(), last: Page::Home, always_show: false, speed: 1, hover_ms: 300, open_mode: OPEN_HOVER, paused_hide: PAUSED_HIDE_DEFAULT, edge: Edge::Top, replace_flyouts: true, notes_large: false, lyrics: false, music_full: true, game_mode: true, classic: false, material: 0, pill: false, follow_motion: true, clear: CLEAR, tuning: crate::glass::Tuning::USUAL, off: Vec::new(), redesigned: true, bar: BAR_USUAL.to_vec(), bar_hides: false, dock_hides: false, their_hiding: Default::default(), dock_start: false, dock_h: 0, dock_len: 0, own_tiles: Vec::new(), pins: None, dock: Default::default(), peeks: true, middle_closes: true, eq: 0, nudges: Vec::new(), song_nudges: Vec::new(), keys_off: Vec::new(), weather: false, city: None, rates: false, screen_time: false, start_look: 0, overview: 0, glass: String::new(), liquid: String::new(), ai: vec![Who::Claude], ai_one: false, timer: 300, wall: Wallpaper::default() }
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

    pub(crate) fn parse(text: &str) -> Prefs {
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
                "overview" => prefs.overview = choice(v, crate::overview::LOOKS.len(), 0),
                "glass" => prefs.glass = v.trim().to_string(),
                "liquid" => prefs.liquid = v.trim().to_string(),
                "keys_off" => prefs.keys_off = v.split(',').filter_map(|i| i.trim().parse().ok()).filter(|i| *i < crate::shortcuts::SHORTCUTS.len()).collect(),
                "middle_closes" => prefs.middle_closes = v.trim() != "0",
                "bar_hides" => prefs.bar_hides = v.trim() == "1",
                "dock_hides" => prefs.dock_hides = v.trim() == "1",
                "taskbar_hides" => prefs.their_hiding = match v.trim() { "on" => crate::dock::Hides::On, "held" => crate::dock::Hides::Held, _ => crate::dock::Hides::Off },
                "dock_start" => prefs.dock_start = v.trim() == "1",
                "dock_height" => prefs.dock_h = v.trim().parse().ok().filter(|h| crate::onepiece::HEIGHTS.contains(h)).unwrap_or(0),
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
                "material" => prefs.material = crate::glass::IN_FILE.iter().position(|n| *n == v.trim()).unwrap_or(matches!(v.trim(), "1" | "2" | "3") as usize),
                "motion" => prefs.follow_motion = v.trim() != "always",
                "blur" => prefs.tuning.blur = percent(v),
                "saturation" => prefs.tuning.vivid = percent(v),
                "grain" => prefs.tuning.grain = percent(v),
                "refraction" => prefs.tuning.bend = percent(v),
                "edge_light" => prefs.tuning.shine = percent(v),
                "clear" => prefs.clear = v.trim().parse().unwrap_or(CLEAR).min(CLEAR_MAX),
                "off" => prefs.off = PARTS.iter().filter(|p| v.split(',').any(|k| k.trim() == p.1)).map(|p| p.0).collect(),
                "shape" => prefs.pill = v.trim() == "pill",
                "look" => prefs.classic = v.trim() == "classic",
                "edge" => prefs.edge = Edge::from_key(v).unwrap_or_default(),
                "wall_on" => prefs.wall.on = v.trim() == "1",
                "wall_path" => prefs.wall.path = v.trim().to_string(),
                "wall_fit" => prefs.wall.fit = choice(v, WALL_FITS.len(), 0),
                "wall_lock" => prefs.wall.sync_lock = v.trim() != "0",
                "wall_every" => prefs.wall.interval = choice(v, WALL_INTERVALS.len(), 3),
                "wall_shuffle" => prefs.wall.shuffle = v.trim() == "1",
                "wall_unlock" => prefs.wall.on_unlock = v.trim() == "1",
                "wall_pause_covered" => prefs.wall.pause_covered = v.trim() != "0",
                "wall_pause_saver" => prefs.wall.pause_saver = v.trim() != "0",
                "wall_muted" => prefs.wall.muted = v.trim() != "0",
                "wall_vol" => prefs.wall.volume = v.trim().parse().unwrap_or(25).min(100),
                "wall_saver" => prefs.wall.saver = v.trim() == "1",
                "wall_saver_wait" => prefs.wall.saver_wait = choice(v, SAVER_WAITS.len(), 2),
                "wall_saver_lock" => prefs.wall.saver_lock = v.trim() != "0",
                "wall_saver_clock" => prefs.wall.saver_clock = v.trim() != "0",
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
        let looks = format!("material={}\nshape={}\nclear={}\noff={off}\n", crate::glass::IN_FILE[self.material.min(crate::glass::IN_FILE.len() - 1)], if self.pill { "pill" } else { "notch" }, self.clear);
        let t = self.tuning;
        let looks = looks + if self.follow_motion { "" } else { "motion=always\n" } + &[("blur", t.blur), ("saturation", t.vivid), ("grain", t.grain), ("refraction", t.bend), ("edge_light", t.shine)].iter().filter(|v| v.1 != 50).map(|v| format!("{}={}\n", v.0, v.1)).collect::<String>();
        let glass = if self.glass.is_empty() { String::new() } else { format!("glass={}\n", self.glass) };
        let glass = if self.liquid.is_empty() { glass } else { format!("{glass}liquid={}\n", self.liquid) };
        let theirs = match self.their_hiding { crate::dock::Hides::Off => "", crate::dock::Hides::On => "taskbar_hides=on\n", crate::dock::Hides::Held => "taskbar_hides=held\n" };
        let own = if self.own_tiles.is_empty() { String::new() } else { format!("own_tiles={}\n", crate::tiles::text(&self.own_tiles)) };
        let w = &self.wall;
        let mut wall = String::new();
        if w.on { wall.push_str("wall_on=1\n"); }
        if !w.path.is_empty() { wall.push_str(&format!("wall_path={}\n", w.path.replace(['\r', '\n'], ""))); }
        if w.fit != 0 { wall.push_str(&format!("wall_fit={}\n", w.fit)); }
        if !w.sync_lock { wall.push_str("wall_lock=0\n"); }
        if w.interval != 3 { wall.push_str(&format!("wall_every={}\n", w.interval)); }
        if w.shuffle { wall.push_str("wall_shuffle=1\n"); }
        if w.on_unlock { wall.push_str("wall_unlock=1\n"); }
        if !w.pause_covered { wall.push_str("wall_pause_covered=0\n"); }
        if !w.pause_saver { wall.push_str("wall_pause_saver=0\n"); }
        if !w.muted { wall.push_str("wall_muted=0\n"); }
        if w.volume != 25 { wall.push_str(&format!("wall_vol={}\n", w.volume)); }
        if w.saver { wall.push_str("wall_saver=1\n"); }
        if w.saver_wait != 2 { wall.push_str(&format!("wall_saver_wait={}\n", w.saver_wait)); }
        if !w.saver_lock { wall.push_str("wall_saver_lock=0\n"); }
        if !w.saver_clock { wall.push_str("wall_saver_clock=0\n"); }
        let size = [("dock_height", self.dock_h), ("dock_length", self.dock_len), ("start_look", self.start_look as u32), ("overview", self.overview as u32)].iter().filter(|v| v.1 > 0).map(|v| format!("{}={}\n", v.0, v.1)).collect::<String>();
        text + &looks + &glass + &pins + theirs + &size + &own + &wall + &[(self.bar_hides, "bar_hides"), (self.dock_hides, "dock_hides"), (self.dock_start, "dock_start"), (self.weather, "weather"), (self.rates, "rates"), (self.screen_time, "screen_time")].iter().filter(|o| o.0).map(|o| format!("{}=1\n", o.1)).collect::<String>()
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
