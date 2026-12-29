// OpenNotch for Windows.
//
// How it works:
// - One borderless, always-on-top "layered" window sits at the centre of a screen edge (top by
//   default; Settings > Appearance > Position), drawn as a MacBook-style notch flush with it.
//   Content is always upright; edge.rs places it and turns the shape for the chosen edge.
// - We draw with Direct2D (anti-aliased) into an off-screen bitmap, then hand that bitmap to
//   Windows with UpdateLayeredWindow. Fully transparent pixels let mouse clicks pass straight
//   through to whatever is underneath.
// - Idle (nothing playing): the time and a battery ring, plus a green camera / orange mic
//   dot while an app uses them. Hovered: big time, the day (red) and date, the battery %.
// - Now Playing: media.rs reads every app's media session (Apple Music, Spotify, browsers...).
//   Closed, the notch shows the album art and a live waveform; hovered, it opens into a card
//   with source tabs, the song, a seek bar and controls.
// - While the notch moves we draw one frame per refresh of its monitor (60/120/144/240 Hz...).
//   While music plays we redraw the waveform at 30 fps (closed) or the progress bar at 4 fps
//   (open). Otherwise nothing is drawn and the app just waits (~0% CPU).
// - Stays above other always-on-top windows (re-asserted when the active app changes).
// - Controls (a third page): volume and brightness sliders, the audio output and input
//   devices, and mute. Pressing a volume or brightness key briefly shows a slider in the
//   closed notch.
// - Network (Wi-Fi networks, Bluetooth devices) and System (CPU, RAM, GPU, SSD) pages.
// - File shelf: drop files on the notch to keep them; drag them back out from the Shelf page.
// - A pin (top-right of the open card) keeps it open. While an app is full screen or
//   maximised the notch shrinks to a thin bar; resting the pointer on it for 0.75 s opens it.
// - Settings (gear on Home): show/hide and reorder the pages; saved between runs.
// - Quit from the tray icon by the clock. (Clicking the notch never closes it.)

// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod action;
mod animation;
mod ai;
mod assist;
mod apps;
mod audio;
mod bluetooth;
mod brightness;
mod calendar;
mod canvas;
mod ear;
mod edge;
mod frame;
mod claude;
mod connect;
mod claude_view;
mod clip;
mod desk;
mod desks;
mod helper;
mod dock;
mod dock_view;
mod downloads;
mod finder;
mod forecast;
mod games;
mod gfx;
mod glass;
mod grab;
mod ground;
mod head;
mod late;
mod layouts;
mod mirror;
mod usage;
mod keys;
mod look;
mod liquid;
mod lyrics;
mod lyrics_view;
mod media;
mod mini;
mod menu;
mod meter;
mod jump;
mod missing;
mod prefs_rows;
mod prefs_view;
mod rings;
mod rest;
mod music;
mod notes;
mod notes_view;
mod osd;
mod online;
mod network_page;
mod news;
mod pics;
mod privacy;
mod quick;
mod radios;
mod retry;
mod answers;
mod banner;
mod field;
mod store;
mod shortcuts;
mod when;
mod behind;
mod often;
mod oldcopies;
mod sheet;
mod tiles;
mod timer;
mod toast;
mod todo;
mod shelf;
mod strip;
mod songclock;
mod sorting;
mod spectrum;
mod spring;
mod startup;
mod stage;
mod start;
mod winsettings;
mod stats;
mod settings;
mod settings_card;
mod setup;
mod shadow;
mod onepiece;
mod pages;
mod peek;
mod watchdog;
mod waveform;
mod window;
mod home;
mod input;
mod render;
mod screen;
mod shelf_ui;
mod theme;
mod sizes;
mod sysinfo;
mod tray;
mod tray_host;
mod typing;
mod update;
mod overview;
mod pane;
mod switcher;
mod wall;
mod wallpaper;
mod wallpaper_live;
mod screensaver;
mod wifi;
mod winstart;

use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{Duration, Instant};

use action::Action;
use canvas::{Canvas, Key};
use edge::{Edge, EDGES};
use gfx::{rect, rgb, Gfx, Icon};
use media::{Command, Media, MediaSnapshot, Repeat, Session, Status, WM_MEDIA_UPDATE};
use music::{format_time, time_left};
use settings::Part;
use waveform::WAVE_BARS;
use frame::{create_render_target, Made, find_dxgi_output, monitor_refresh_hz, run_message_loop};
use window::{app_covers_screen, stay_on_top};
use spring::{Ease, Spring, COLLAPSE, EXPAND, POP_IN, POP_OUT, ROW};
use windows::core::{w, Result, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::{Matrix3x2, Vector2};

// ---- Layout, in logical pixels (scaled by the monitor's DPI) ----
const CANVAS_W: f32 = 700.0; // the open notch's window: big enough for the open card + spring overshoot
const CANVAS_H: f32 = 440.0; // tall enough for Settings and for Controls with a list open

// Notch sizes (width, height). Flush with the top edge of the screen.
const CLOSED: (f32, f32) = (270.0, 32.0); // closed: always the Home view (time, day, battery)
/// Closed while a song with lyrics is loaded (new look).
const LYRIC_CLOSED: (f32, f32) = (390.0, 32.0);
/// The open card: one width for every page, so switching pages only slides the content.
const CARD_W: f32 = 604.0;
const HOME_H: f32 = 112.0; // Home page (clock card, design 6A) incl. the page dots
const MUSIC_H: f32 = 198.0; // Music page incl. the page dots
const CONTROLS_H: f32 = 160.0; // Controls page incl. the page dots (device list adds more)
/// Closed notch while the volume / brightness slider shows (after a key press).
const HUD: (f32, f32) = (290.0, 36.0);
/// Closed notch while the new-song pop-up shows.
const TRACK_HUD: (f32, f32) = (340.0, 56.0);
/// The thin bar the notch shrinks to while an app is full screen or maximised.
const BAR: (f32, f32) = (180.0, 6.0);
/// On a left or right edge: the closed notch and the volume/brightness slider are a tall
/// pill (content box, design pixels: across × down).
const SIDE_CLOSED: (f32, f32) = (44.0, 170.0);
/// On a left or right edge the open card is narrow and tall: every page has a tall layout.
const SIDE_CARD_W: f32 = 216.0;
/// The side card while a Wi-Fi / Bluetooth or device list is open: wider, so names are readable.
const SIDE_LIST_W: f32 = 300.0;
/// Side card: margin from the card edge to its content (no side strips there).
const SIDE_PAD: f32 = 16.0;
const SIDE_HOME_H: f32 = 236.0;
const SIDE_MUSIC_H: f32 = 344.0;
const SIDE_CONTROLS_H: f32 = 276.0; // a device list adds more
const SIDE_NET_H: f32 = 172.0; // a list adds more
const SIDE_SYSTEM_H: f32 = 268.0;
const SIDE_SHELF_H: f32 = 356.0;
/// Side edges: the new-song pop-up is a small tall card (art on top).
const SIDE_TRACK_HUD: (f32, f32) = (150.0, 222.0);
/// Most devices listed in a picker (keeps the card on screen).
const MAX_DEVICES: usize = 6;
const NET_H: f32 = 100.0; // Network page incl. the page dots (a list adds more)
const SYSTEM_H: f32 = 128.0; // System page incl. the page dots
const CLAUDE_H: f32 = 196.0; // Claude page incl. the page dots
const SHELF_H: f32 = 136.0; // Shelf page incl. the page dots
/// Settings: header, one row per page, then About.
const SETTINGS_ROW: f32 = 36.0;
const SETTINGS_TOP: f32 = 92.0; // first page row (Pages tab)
const SETTINGS_CONTENT: f32 = 76.0; // first row of the other tabs
/// Settings is split into these tabs (a segmented control under the title).
const SETTINGS_TABS: [&str; 4] = ["General", "Motion", "Pages", "About"];
const TAB_GENERAL: usize = 0;
const TAB_MOTION: usize = 1;
const TAB_PAGES: usize = 2;
/// Shown under About in Settings.
const ABOUT_VERSION: &str = "V-R2.3";
const ABOUT_AUTHOR: &str = "DRIPWOO";
/// The notch while files are dragged over it (the drop zone).
const DROP: (f32, f32) = (CARD_W, 140.0);
/// Extra closed width while the shelf holds files (room for their mini thumbnails).
const SHELF_CLOSED_EXTRA: f32 = 54.0;
/// Shelf tiles visible at once (the last slot is the drop hint).
const SHELF_TILES: usize = 5;
/// The password row under a Wi-Fi network being joined.
const PASSWORD_ROW: f32 = 46.0;
const SHELF_BLUE: u32 = 0x0A84FF;
/// Header row (title + refresh) above a Wi-Fi / Bluetooth list.
const LIST_HEADER: f32 = 30.0;
/// The shortest page. How "open" the notch is (content fade-in, clicks enabled) is measured
/// against it, so every page counts as fully open once the notch reaches its own height.
const SHORTEST_PAGE_H: f32 = if NET_H < HOME_H { NET_H } else { HOME_H };
/// Music page: margin from the card edge to its content (side strip + 20px).
const MUSIC_PAD: f32 = 32.0;
/// Home page layout box inside the card (centred).
const OPEN_IDLE: (f32, f32) = (580.0, 104.0);
/// Click strips at the card's left/right edges that switch pages.
const SIDE: f32 = 24.0;
const SHOULDER: f32 = 8.0; // outward curve where the notch meets the top edge
const SIDE_SHOULDER: f32 = 22.0; // bigger on a left/right edge, so the strip flows out of it
const MIN_CORNER: f32 = 10.0; // bottom corner radius when closed...
const MAX_CORNER: f32 = 26.0; // ...and when open
const BEZIER_CIRCLE: f32 = 0.552_284_8; // makes cubic curves trace a true quarter-circle

// Defined in the large Win32_UI_Controls module; declared here to keep the build lean.
const WM_MOUSELEAVE: u32 = 0x02A3;
/// Redraw timer for the waveform / progress bar while music plays.
const TICK_TIMER: usize = 1;
/// Clears a short notice in the card.
const NOTICE_TIMER: usize = 2;
/// Backup check that keeps the notch above other always-on-top windows.
const TOPMOST_TIMER: usize = 3;
const NOTICE_MS: u32 = 3000;
/// Fires at the start of every minute to update the clock (and battery).
const CLOCK_TIMER: usize = 4;
/// WM_POWERBROADCAST: battery level or charger changed.
const PBT_APMPOWERSTATUSCHANGE: usize = 0xA;

// Colours
const CAMERA_GREEN: u32 = 0x30D158;
const MIC_ORANGE: u32 = 0xFF9F0A;
const DAY_RED: u32 = 0xFF453A;
const BRIGHT_YELLOW: u32 = 0xFFD60A;

/// Hides the volume / brightness slider in the closed notch after a key press.
const HUD_TIMER: usize = 6;
const HUD_MS: u32 = 1600;
const TRACK_HUD_MS: u32 = 3000;
/// Re-checks paused music when Settings > Music > Hide when paused's time is up.
const PAUSED_TIMER: usize = 11;
/// A pop-up that came while the notch was open still shows when it closes within this.
const HELD_NOTE_FOR: Duration = Duration::from_secs(10);
/// The music timer while lyrics move on screen (see update_ticker).
const LYRICS_TICK_MS: u32 = 15;
const WAVE_TICK_MS: u32 = 30;
/// Extra Music page height for the lyrics block (line before, line sung, next line).
/// ...and in the tall view.
const LYRICS_TALL_H: f32 = 224.0;
const LYRICS_H: f32 = 96.0; // room for a two-row middle line between its neighbours
/// When the pointer leaves the open notch, wait this long before closing (it may come back).
const LEAVE_TIMER: usize = 7;
const LEAVE_MS: u32 = 450;
/// Hover delay (Settings > Behaviour): opens the card if the pointer is still there.
const HOVER_TIMER: usize = 10;
/// In bar mode (full-screen app) the bar lets clicks through, so we can't see the pointer
/// arrive; instead we check where it is every 100 ms. Resting on the bar for 0.75 s opens it.
const BAR_POLL_TIMER: usize = 8;
const BAR_POLL_MS: u32 = 100;
/// The same for the top bar and the dock while they hide (`poll_edges`).
const EDGE_TIMER: usize = 28;
/// Posted (by the window-event hooks) to re-check whether an app covers the screen.
const WM_CHECK_COVER: u32 = WM_APP + 11;
/// Re-reads the keyboard language after the bar switched it.
const LANG_TIMER: usize = 14; // 13 is clip.rs's
/// Watches the windows' edges for the strips, after something happened to them (desk.rs).
const STRIP_TIMER: usize = 15;
/// Blinks the caret in the Wi-Fi password field.
const CARET_TIMER: usize = 9;

const WIFI_BLUE: u32 = 0x0A84FF;
// System page ring colours
const CPU_PINK: u32 = 0xFF375F;
const CLAUDE_ORANGE: u32 = 0xD97757;
const RAM_LIME: u32 = 0xA3E635;
const GPU_PURPLE: u32 = 0xBF5AF2;
const SSD_CYAN: u32 = 0x32ADE6;

/// The camera/mic bubble waits this long before popping up (no flicker on a quick pass).
const BUBBLE_TIMER: usize = 5;
const BUBBLE_DELAY_MS: u32 = 350;

const WM_MOUSEHWHEEL: u32 = 0x020E;
/// Wheel/touchpad distance that switches one page (120 = one wheel notch).
const SCROLL_STEP: i32 = 60;

/// The pages of the open card, left to right.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Music,
    Shelf,
    Controls,
    Network,
    System,
    /// Claude's limits; with "one tab" in Settings > AI usage, everyone's.
    Claude,
    Codex,
    Copilot,
    Antigravity,
    Clipboard,
    Timer,
    Todo,
    /// Your notifications.
    Notes,
}

/// What the closed notch's slider shows after a key press.
#[derive(Clone, Copy, PartialEq)]
enum Hud {
    Volume,
    Brightness,
    /// A new song started: art, title, artist and time left for a moment.
    Track,
    /// A Claude limit passed 90%.
    Claude,
    /// A notification (toast.rs).
    Toast,
    /// A short message with an icon: Caps Lock, charger, download finished (see `Note`).
    Note,
}

/// What a `Hud::Note` pop-up shows: icon, its colour, the text, and a short word for the
/// narrow side-edge notch.
#[derive(Clone, PartialEq)]
struct Note {
    icon: Icon,
    colour: u32,
    text: String,
    short: String,
    /// Its width on a side edge in the new look, where it slides out as a line.
    wide: f32,
}

struct App {
    hwnd: HWND,
    dpi_scale: f32,
    // What it's drawn with: made as it's used, let go of at rest (frame.rs)
    factory: Made<ID2D1Factory>,
    target: Made<ID2D1DeviceContext>,
    brush: Made<ID2D1SolidColorBrush>,
    gfx: Made<Gfx>,
    mem_dc: HDC,
    bitmap: HBITMAP,
    /// Its pixels (BGRA, rows from the top down).
    bits: *mut u32,
    /// What's under the closed notch's waveform, as long as `painted` is what's there.
    under: Option<waveform::Under>,
    /// That waveform is drawn by `put_bars`.
    by_hand: bool,
    /// How much of it the last frame drew on: its size then, and so many rows from the top.
    drawn: (i32, i32, i32),
    /// All of it was drawn at this size, with this line of the song on it: a frame may add to that
    /// (`tick_music`).
    painted: Option<(i32, i32, Option<u64>)>,
    /// Where the notch's pixels aren't what was drawn last (canvas.rs): the waveform alone goes past that.
    spoiled: Option<RECT>,
    px_w: i32,
    px_h: i32,
    /// Where the content goes for the notch's edge in the frame being drawn (edge.rs), so
    /// page slides and the privacy bubble can add their own transforms on top.
    view: Matrix3x2,
    /// The content box (design pixels) the frame lays its content out for: the notch's
    /// current (animated) size, so the content rides with the shape like a drawer.
    layout: (f32, f32),
    // Frame timing for the monitor the notch is on
    refresh_hz: f32,
    /// That monitor's DXGI output, used to wait for its vertical blank (its exact refresh).
    vblank_output: Option<IDXGIOutput>,
    // Animation state
    width: Spring,
    height: Spring,
    /// Time of the previous frame; None means the next frame is the first of an animation.
    last_frame: Option<Instant>,
    animating: bool,
    hovered: bool,
    /// The cover's colours, for everything (theme.rs).
    theme: theme::Theme,
    /// The new look's animations (look.rs).
    fx: RefCell<look::Fx>,
    /// The sound's level, for the waveform (meter.rs).
    meter: RefCell<meter::Meter>,
    /// The redesigned desktop: the bar along the top and the dock (desk.rs), while it's on.
    desk: Option<desk::Desk>,
    /// What's dropped down from its top bar.
    menu: Option<menu::Menu>,
    timer: timer::Timer,
    /// Something on the notch changed: draw it in the next frame, also if nothing of it moves.
    stale: bool,
    /// Icons as Direct2D has them, by their number and size, and when each was last drawn (in
    /// frames).
    pics: RefCell<HashMap<(u64, u32), (ID2D1Bitmap, u32)>>,
    frames: u32,
    /// The song shown before, on its way out (title, artist); how far the new one is in, to 100.
    song_was: (String, String),
    song_in: Spring,
    /// Since when everything is going back into the screen's edges; then we end.
    quitting: Option<Instant>,
    /// The one open before it, on its way back.
    menu_was: Option<menu::Menu>,
    choosing: Option<menu::Choosing>,
    /// Windows' own Start is open: so often has it been looked at since, and when to press Esc.
    theirs: Option<(u32, u32)>,
    /// Start, or search (start.rs), while it's open.
    start: Option<start::Start>,
    /// Settings (prefs_view.rs), while it's open.
    prefs_view: Option<prefs_view::PrefsView>,
    dragged: prefs_view::Dragged,
    /// The day picked in the calendar: (year, month, day).
    cal_day: Option<(i32, i32, i32)>,
    /// What Home shows under the time: 0 the date, then calendar::facts.
    fact: usize,
    /// Starts ahead of other startup apps (read when Settings opens).
    first: bool,
    /// Home's calendar: the month shown, counted from this one (None: closed).
    cal: Option<i32>,
    /// ...and the next hours and days of its weather (forecast.rs).
    sky_open: bool,
    /// Clipboard history (clip.rs), newest first; first row shown; the top row was just copied.
    clips: Vec<clip::Copied>,
    clip_scroll: usize,
    clip_done: bool,
    /// ...and as rings, in the new look (rings.rs).
    rings: rings::Rings,
    /// Quick row (quick.rs): app volumes open, keeping the PC awake, Windows in dark mode.
    mixer: bool,
    awake: bool,
    dark: bool,
    // Now Playing
    media: Media,
    sessions: Vec<Session>,
    /// The session the notch is showing (see `apply_snapshot` for how it's chosen).
    selected: Option<String>,
    /// Album art uploaded to Direct2D: art key -> (big, small).
    art: HashMap<u64, (ID2D1Bitmap, ID2D1Bitmap)>,
    started: Instant,
    tick_ms: u32,
    // Mouse
    hits: Vec<(D2D_RECT_F, Action)>,
    hover_action: Option<Action>,
    /// What the mouse button went down on: only letting go of that one is a click.
    pressed: Option<Action>,
    /// The pointer on the open card, in the content's pixels.
    pointer: Option<(f32, f32)>,
    /// A short message shown in place of the artist, e.g. "Apple Music doesn't let…".
    notice: Option<String>,
    // Idle info
    clock: sysinfo::Clock,
    battery: Option<sysinfo::Battery>,
    /// privacy::CAMERA | privacy::MIC while an app uses them.
    privacy: u8,
    /// Which apps use the camera/mic (filled by privacy.rs).
    privacy_info: Option<std::sync::Arc<privacy::Shared>>,
    // Pages (0 = Home, 1 = Music when something is loaded)
    page: usize,
    /// Animated page position: 0.0 = Home, 1.0 = Music; drives the slide.
    page_pos: Ease,
    /// The page that was left for one further off, and the one whose place it has meanwhile (`page_off`).
    jumped: Option<(usize, usize)>,
    wheel: i32,
    last_page_switch: Instant,
    // Camera/mic bubble
    bubble: Spring,
    bubble_flag: Option<u8>,
    bubble_pending: Option<u8>,
    bubble_anchor: D2D_RECT_F,
    // Controls page
    audio: audio::Audio,
    sound: audio::State,
    brightness: brightness::Brightness,
    /// Built-in display brightness 0–100; None until known.
    bright: Option<u8>,
    /// False when the display's brightness can't be set (desktop monitor).
    bright_supported: bool,
    /// Which device list is open: Some(false) = outputs, Some(true) = inputs.
    picker: Option<bool>,
    /// The slider being dragged.
    dragging: Option<Action>,
    // Volume / brightness slider in the closed notch
    hud: Option<Hud>,
    /// Windows' pop-ups, the one we show, those waiting, and the numbers of all that are up.
    banner: Option<banner::Banner>,
    osd: Option<osd::Osd>,
    /// Windows dragged to the top or a side (tiles.rs).
    tiles: Option<tiles::Tiles>,
    /// Alt+Tab.
    /// The curved Alt+Tab wall.
    wall: Option<wall::Wall>,
    /// Desktop & synced lock screen wallpaper changer (static + live video).
    wallpaper: wallpaper::WallManager,
    /// Windows+Tab.
    overview: Option<overview::Overview>,
    /// Windows for what's left of a layout (assist.rs).
    assist: Option<assist::Assist>,
    /// The window to go to once Windows' own switcher has closed, and how often we've looked.
    going: Option<(isize, u32, u32)>,
    pop: Option<toast::Pop>,
    waiting: Vec<banner::Toast>,
    known: Vec<u32>,
    /// What has the keyboard while the notch has it, and the window you were in before.
    focus: Option<field::Focus>,
    /// The window shown while you rest on its picture over the dock.
    peek: peek::Peek,
    /// Writes the pinned copies; joined before we go.
    pins_saved: Option<std::thread::JoinHandle<()>>,
    focus_from: isize,
    /// The button on the card the arrow keys are on.
    key_at: Option<Action>,
    todo: todo::Todo,
    notes: notes::Notes,
    notes_page: notes_view::NotesPage,
    /// When the newest notification came that you've seen.
    notes_seen: i64,
    online: Option<online::Online>,
    /// Picking something off the screen, and what's to be picked next.
    grab: Option<grab::Grab>,
    grab_what: grab::What,
    mirror: Option<mirror::Mirror>,
    layouts: Vec<layouts::Layout>,
    layouts_open: bool,
    usage: usage::Usage,
    /// Devices you've been told are running low, by address.
    told_low: HashMap<u64, u8>,
    /// Copied things that stay, what's searched for among them, and whether the chosen one is
    /// also pasted (Windows+V).
    pins: Vec<clip::Copied>,
    clip_find: field::Field,
    clip_paste: bool,
    /// The card is open, or hasn't quite closed yet.
    card_out: bool,
    hud_kind: Hud,
    /// What a `Hud::Note` pop-up shows.
    note: Note,
    /// A note came while the notch was open (when): shown when it closes (show_held_note).
    note_held: Option<Instant>,
    /// 0 = clock, 1 = slider (crossfade).
    hud_mix: Spring,
    /// Closed notch: 0 = clock, 1 = now playing (album art + waveform), while music plays.
    music_mix: Spring,
    /// Music is playing or paused (keeps the notch out of the thin bar).
    music: bool,
    /// Hears Apple Music start and stop (ear.rs).
    ear: ear::Ear,
    ears: songclock::Ears,
    /// When a song played to its end, until the next one's title arrives.
    ended: Option<Instant>,
    /// Where we last sent a player, until it reports back: (session, title, seconds, when).
    sought: Option<(String, String, f64, Instant)>,
    /// Clocks for players that report whole seconds, by session (songclock.rs).
    clocks: HashMap<String, songclock::SongClock>,
    /// How precisely each player reports its position (music::only_whole).
    whole: HashMap<String, Option<f64>>,
    /// The Music page shows the tall lyrics view (new look, top and bottom).
    lyrics_tall: bool,
    /// Synced lyrics: (song key, lines) for the song playing; empty lines = none found.
    lyrics: Option<(String, lyrics::Lines)>,
    /// The song lyrics were last asked for (asked the moment it starts).
    lyrics_asked: Option<String>,
    /// The length it was last asked with, how many times, and when the song came up (ask_lyrics).
    lyrics_len: Option<f64>,
    lyrics_tries: u8,
    lyrics_since: Instant,
    /// Lyric lines laid out once (lyrics_view.rs): key "height|text" -> (layout, width px).
    lyric_layouts: RefCell<HashMap<String, (windows::Win32::Graphics::DirectWrite::IDWriteTextLayout, f32)>>,
    /// The song the new-song pop-up last announced (see `announce`).
    last_song: Option<String>,
    /// The first media snapshot sets `last_song` without a pop-up (no pop-up at launch).
    media_seen: bool,
    /// The shown source and since when it has been paused (Settings > Music > Hide when paused).
    paused_since: Option<(String, Instant)>,
    /// The pointer left the open notch; it closes when LEAVE_TIMER fires unless it returns.
    leaving: bool,
    /// Windows is watching for the pointer leaving (TrackMouseEvent is armed).
    tracking: bool,
    /// The pointer arrived and the hover delay is running (HOVER_TIMER).
    hover_pending: bool,
    /// Typing in the hover delay box: what's typed so far (None = not editing).
    delay_edit: Option<String>,
    /// Pinned open: doesn't close when the pointer leaves.
    pinned: bool,
    /// A full-screen or maximised app is in front: shrink to a thin bar.
    covered: bool,
    /// A full-screen app is in front: the notch is hidden, its drawing surfaces freed.
    fullscreen: bool,
    /// The full-screen window in front, and whether it's a game: then everything is Windows'.
    full_app: isize,
    game: bool,
    /// Game mode, now: something is full screen and nothing of ours shows, so nothing works
    /// either (`update_rest`).
    rests: bool,
    /// Shown for a moment over a full-screen app: a key changed the volume or the brightness.
    peeking: bool,
    /// The bar and the dock are shown over a full-screen app, with Start: true. On their way
    /// out again: false.
    over_full: Option<bool>,
    /// When the pointer arrived on the bar (it opens after the hover delay).
    dwell_since: Option<Instant>,
    /// The window lets clicks through (bar mode).
    click_through: bool,
    // Network page
    wifi: wifi::Wifi,
    wifi_state: wifi::State,
    bt: bluetooth::Bluetooth,
    bt_state: bluetooth::State,
    /// Which list is open: Some(false) = Wi-Fi, Some(true) = Bluetooth.
    net_list: Option<bool>,
    radios: radios::Radios,
    radio_state: radios::State,
    // System page
    stats: stats::Monitor,
    sys: stats::Stats,
    /// Other AI tools' limits, and those you've been told are nearly full (by when they start over).
    ai: ai::Monitor,
    ai_warned: HashMap<(ai::Who, String), i64>,
    claude: claude::Monitor,
    claude_usage: claude::Usage,
    /// Claude Code is signed in on this PC (checked at start).
    claude_present: bool,
    /// The Claude app is the focused window: the closed notch shows Claude usage, not the bar.
    ai_focus: Option<ai::Who>,
    /// Reset times the 90% pop-up already showed for (session, weekly).
    claude_warned: (i64, i64),
    // File shelf
    shelf: Vec<String>,
    /// Their small pictures.
    shelf_art: HashMap<String, pics::Pic>,
    thumbs: shelf::Thumbs,
    /// Files are being dragged over the notch.
    dropping: bool,
    /// 0 = normal, 1 = drop zone (crossfade).
    drop_mix: Spring,
    /// Pressed on a shelf tile at (x, y): dragging far enough starts a drag out.
    shelf_press: Option<(usize, f32, f32)>,
    /// We're dragging a file out (ignore our own drop zone).
    dragging_out: bool,
    /// First visible shelf tile (scroll).
    shelf_scroll: usize,
    // Wi-Fi password field
    /// The network whose password row is open.
    pw_ssid: Option<String>,
    pw_text: String,
    pw_show: bool,
    /// The field has the keyboard (the notch window is active while typing).
    pw_focus: bool,
    caret_on: bool,
    // Settings
    prefs: settings::Prefs,
    /// The Settings view is showing (instead of the pages).
    in_settings: bool,
    /// Which Settings tab is shown (SETTINGS_TABS).
    settings_tab: usize,
    /// "Launch at startup", as the registry says (read when Settings opens).
    startup: bool,
    /// Reordering: the row being dragged (index into prefs.order).
    reorder: Option<usize>,
    /// Each Settings row's animated top (design pixels), so rows glide into new places.
    row_y: Vec<(Page, Spring)>,
    /// Where on the grabbed row the pointer holds it (design pixels from its top).
    grab_offset: f32,
    // Shadow under the notch (a separate click-through window)
    shadow_hwnd: HWND,
    shadow_dc: HDC,
    shadow_bitmap: HBITMAP,
    /// The shadow bitmap's pixels (BGRA, top-down rows), written by paint_shadow.
    shadow_bits: *mut u32,
    /// Notch size the shadow was last drawn for (redrawn only when it changes).
    shadow_key: (i32, i32),
    /// The shadow laid out on the shape's canvas, before it's turned for the edge.
    shadow_canvas: Vec<u32>,
}

/// What the window in front does to the notch's screen.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Cover {
    None,
    /// Maximised: the taskbar still shows. The notch shrinks to the thin bar.
    Maximized,
    /// Full screen (a game, a video, F11): covers the whole monitor. The notch hides.
    FullScreen,
}

/// Full screen = covers the whole monitor and isn't an ordinary maximised window (one that's
/// `framed` can cover it all when the bar and the dock, or the taskbar, hide).
fn cover_kind(window: RECT, monitor: RECT, zoomed: bool, framed: bool) -> Cover {
    let covers = window.left <= monitor.left && window.top <= monitor.top && window.right >= monitor.right && window.bottom >= monitor.bottom;
    if covers && !(zoomed && framed) {
        Cover::FullScreen
    } else if zoomed || covers {
        Cover::Maximized
    } else {
        Cover::None
    }
}

/// Has it a title bar or a border to size it by? Apps that draw their own title bar (ChatGPT) only have the
/// border; what goes full screen takes off both.
fn framed(style: u32) -> bool {
    style & WS_CAPTION.0 == WS_CAPTION.0 || style & WS_THICKFRAME.0 != 0
}

fn contains(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

impl App {
    unsafe fn new(hwnd: HWND, shadow: HWND) -> Result<Self> {
        let dpi_scale = GetDpiForWindow(hwnd) as f32 / 96.0;
        let (factory, target, brush, gfx) = frame::drawing(dpi_scale);

        let prefs = settings::Prefs::load();
        let mut app = App {
            hwnd,
            dpi_scale,
            factory,
            target,
            brush,
            gfx,
            mem_dc: CreateCompatibleDC(None),
            bitmap: HBITMAP::default(),
            bits: std::ptr::null_mut(),
            under: None,
            by_hand: false,
            drawn: (0, 0, 0),
            painted: None,
            spoiled: None,
            px_w: 0,
            px_h: 0,
            view: Matrix3x2::identity(),
            layout: (1.0, 1.0),
            refresh_hz: 60.0,
            vblank_output: None,
            width: Spring::new(CLOSED.0),
            height: Spring::new(CLOSED.1),
            last_frame: None,
            animating: false,
            hovered: false,
            theme: theme::Theme::new(),
            fx: RefCell::new(look::Fx::new()),
            meter: RefCell::new(meter::Meter::new()),
            desk: None,
            menu: None,
            timer: timer::Timer::new(prefs.timer),
            stale: true,
            pics: RefCell::default(),
            frames: 0,
            song_was: Default::default(),
            song_in: Spring::new(100.0),
            quitting: None,
            menu_was: None,
            choosing: None,
            theirs: None,
            start: None,
            prefs_view: None,
            dragged: Default::default(),
            cal_day: None,
            fact: 0,
            first: false,
            cal: None,
            sky_open: false,
            clips: Vec::new(),
            clip_scroll: 0,
            clip_done: false,
            rings: Default::default(),
            mixer: false,
            awake: false,
            dark: false,
            media: Media::start(hwnd),
            sessions: Vec::new(),
            selected: None,
            art: HashMap::new(),
            started: Instant::now(),
            tick_ms: 0,
            hits: Vec::new(),
            hover_action: None,
            pressed: None,
            pointer: None,
            notice: None,
            clock: sysinfo::clock(),
            battery: sysinfo::battery(),
            privacy: 0,
            privacy_info: None,
            page: 0,
            page_pos: Ease::new(0.0),
            jumped: None,
            wheel: 0,
            last_page_switch: Instant::now(),
            bubble: Spring::new(0.0),
            bubble_flag: None,
            bubble_pending: None,
            bubble_anchor: D2D_RECT_F::default(),
            audio: audio::Audio::start(hwnd),
            sound: audio::State::default(),
            brightness: brightness::Brightness::new(hwnd),
            bright: None,
            bright_supported: true,
            picker: None,
            dragging: None,
            hud: None,
            banner: None,
            osd: None,
            tiles: None,
            wall: None,
            wallpaper: wallpaper::WallManager::new(),
            overview: None,
            assist: None,
            going: None,
            pop: None,
            waiting: Vec::new(),
            known: Vec::new(),
            focus: None,
            pins_saved: None,
            peek: Default::default(),
            focus_from: 0,
            key_at: None,
            todo: todo::Todo::load(),
            notes: notes::Notes::new(hwnd, notes_view::WM_NOTES),
            notes_page: notes_view::NotesPage::new(Some(Vec::new())),
            notes_seen: when::unix_now(),
            online: None,
            grab: None,
            grab_what: grab::What::Text,
            mirror: None,
            layouts: layouts::load(),
            layouts_open: false,
            usage: usage::Usage::load(),
            told_low: HashMap::new(),
            pins: clip::load_pins(),
            clip_find: Default::default(),
            clip_paste: false,
            card_out: false,
            hud_kind: Hud::Volume,
            note: Note { icon: Icon::Check, colour: 0xFFFFFF, text: String::new(), short: String::new(), wide: 0.0 },
            note_held: None,
            hud_mix: Spring::new(0.0),
            music_mix: Spring::new(0.0),
            music: false,
            ear: ear::Ear::start(hwnd),
            ears: Default::default(),
            ended: None,
            sought: None,
            clocks: HashMap::new(),
            whole: HashMap::new(),
            lyrics_tall: false,
            lyrics: None,
            lyrics_asked: None,
            lyrics_len: None,
            lyrics_tries: 0,
            lyrics_since: Instant::now(),
            lyric_layouts: RefCell::new(HashMap::new()),
            last_song: None,
            media_seen: false,
            paused_since: None,
            leaving: false,
            tracking: false,
            hover_pending: false,
            delay_edit: None,
            pinned: false,
            covered: false,
            fullscreen: false,
            full_app: 0,
            game: false,
            rests: false,
            peeking: false,
            over_full: None,
            dwell_since: None,
            click_through: false,
            wifi: wifi::Wifi::start(hwnd),
            wifi_state: wifi::State::default(),
            bt: bluetooth::Bluetooth::start(hwnd),
            bt_state: bluetooth::State::default(),
            net_list: None,
            radios: radios::Radios::start(hwnd),
            radio_state: radios::State::default(),
            stats: stats::Monitor::new(hwnd),
            sys: stats::Stats::default(),
            ai: ai::Monitor::default(),
            ai_warned: HashMap::new(),
            claude: claude::Monitor::start(hwnd, prefs.ai_wanted().contains(&ai::Who::Claude)),
            claude_usage: claude::Usage::default(),
            claude_present: claude::present() && prefs.ai_wanted().contains(&ai::Who::Claude),
            claude_warned: (0, 0),
            ai_focus: None,
            shelf: Vec::new(),
            shelf_art: HashMap::new(),
            thumbs: shelf::Thumbs::new(hwnd),
            dropping: false,
            drop_mix: Spring::new(0.0),
            shelf_press: None,
            dragging_out: false,
            shelf_scroll: 0,
            pw_ssid: None,
            pw_text: String::new(),
            pw_show: false,
            pw_focus: false,
            caret_on: true,
            prefs,
            in_settings: false,
            settings_tab: TAB_GENERAL,
            startup: false,
            reorder: None,
            row_y: Vec::new(),
            grab_offset: 0.0,
            shadow_hwnd: shadow,
            shadow_dc: CreateCompatibleDC(None),
            shadow_bitmap: HBITMAP::default(),
            shadow_bits: std::ptr::null_mut(),
            shadow_key: (-1, -1),
            shadow_canvas: Vec::new(),
        };
        glass::set_clear(app.prefs.clear);
        gfx::one_cut(app.prefs.classic);
        look::see_motion();
        glass::tune(app.prefs.tuning);
        glass::spare(app.battery.as_ref().is_some_and(|b| b.saver));
        glass::choose(if app.fancy() { app.prefs.material } else { 0 });
        app.judge_calls();
        app.try_glass();
        app.follow_shadows();
        dock::stand_in(app.prefs.has(Part::Dock));
        app.resize_surface()?;
        Ok(app)
    }

    /// (Re)create the off-screen bitmap at the current DPI.
    unsafe fn resize_surface(&mut self) -> Result<()> {
        apps::set_scale(self.dpi_scale);
        let size = self.room();
        let (bitmap, bits) = pixels(self.mem_dc, size)?;
        (self.bits, self.painted) = (bits, None);
        canvas::forget(self.hwnd);
        (self.px_w, self.px_h) = size;
        if !self.bitmap.is_invalid() {
            let _ = DeleteObject(self.bitmap.into());
        }
        self.bitmap = bitmap;
        shadow::drop_pixels(self);
        Ok(())
    }

    /// The pointer came to the closed notch: the card may open in a moment, so what that's drawn
    /// with and on is made now.
    pub(crate) unsafe fn make_ready(&mut self) {
        let whole = self.canvas();
        if whole != (self.px_w, self.px_h) && !self.fullscreen && self.fit_surface(whole).is_ok() {
            self.redraw();
            self.rest_later();
        }
    }

    /// Give the window this size: larger before something larger comes, smaller again only once
    /// all is still. What's on the screen stays where it is: its pixels go along, and Windows gets
    /// them with the window's new place, in one go.
    pub(crate) unsafe fn fit_surface(&mut self, size: (i32, i32)) -> Result<()> {
        let was = (self.px_w, self.px_h);
        if self.fullscreen || size == was {
            return Ok(());
        }
        let mut place = RECT::default();
        GetWindowRect(self.hwnd, &mut place)?;
        let old = CreateCompatibleDC(None);
        let made = pixels(self.mem_dc, size);
        if let Ok((bitmap, bits)) = made {
            (self.bits, self.painted) = (bits, None);
            canvas::forget(self.hwnd);
            // Against its edge and in the middle of it, as the window is on the screen.
            let within = RECT { left: 0, top: 0, right: size.0, bottom: size.1 };
            let (x, y) = self.prefs.edge.place(within, within, was.0, was.1);
            let none = SelectObject(old, self.bitmap.into());
            let _ = BitBlt(self.mem_dc, x, y, was.0, was.1, Some(old), 0, 0, SRCCOPY);
            SelectObject(old, none);
            let _ = DeleteObject(self.bitmap.into());
            self.bitmap = bitmap;
            (self.px_w, self.px_h) = size;
            shadow::drop_pixels(self);
            self.shift(((size.0 - was.0) / 2) as f32);
            let (to, size) = (POINT { x: place.left - x, y: place.top - y }, SIZE { cx: size.0, cy: size.1 });
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            let _ = UpdateLayeredWindow(self.hwnd, None, Some(&to), Some(&size), Some(self.mem_dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA);
        }
        let _ = DeleteDC(old);
        made.map(|_| ())
    }

    /// The window grew by twice `x` px: what was found on it before is this much further right.
    fn shift(&mut self, x: f32) {
        for r in self.hits.iter_mut().map(|(r, _)| r).chain([&mut self.bubble_anchor]) {
            (r.left, r.right) = (r.left + x, r.right + x);
        }
        if let Some(at) = &mut self.pointer {
            at.0 += x;
        }
        self.fx.get_mut().shift(x);
    }

    /// Put the window at the centre of its edge of the monitor it's on.
    unsafe fn position_window(&mut self) {
        let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(monitor, &mut info);
        // Over a film nothing's left of the taskbar and our bar: it comes out of the screen's own edge.
        let mut work = if self.covered_whole() { info.rcMonitor } else { info.rcWork };
        if self.desk.is_some() && self.prefs.has(Part::Bar) {
            work.top = info.rcMonitor.top; // in our own bar, not under it
        }
        let (x, y) = match self.end_middle() {
            Some((mid, bottom)) => (mid - self.px_w / 2, bottom - self.px_h),
            None => self.prefs.edge.place(info.rcMonitor, work, self.px_w, self.px_h),
        };
        let _ = SetWindowPos(
            self.hwnd,
            Some(window::overlay().unwrap_or(HWND_TOPMOST)),
            x,
            y,
            self.px_w,
            self.px_h,
            SWP_NOACTIVATE,
        );
        if !self.shadow_hwnd.is_invalid() {
            let _ = SetWindowPos(self.shadow_hwnd, Some(self.hwnd), x, y, self.px_w, self.px_h, SWP_NOACTIVATE);
        }
        self.shadow_key = (-1, -1);
    }

    /// Look up the refresh rate and vblank source of the monitor the notch is on.
    /// Called at start-up and whenever displays change.
    unsafe fn refresh_display_info(&mut self) {
        let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY);
        self.refresh_hz = monitor_refresh_hz(monitor).unwrap_or(60.0);
        self.vblank_output = find_dxgi_output(monitor);
    }

    // ---------------------------------------------------------------- drawing
}

/// A bitmap of its own for `dc`, empty, and its pixels (BGRA, rows from the top down).
unsafe fn pixels(dc: HDC, size: (i32, i32)) -> Result<(HBITMAP, *mut u32)> {
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: size.0, biHeight: -size.1, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
        ..Default::default()
    };
    let mut bits = std::ptr::null_mut();
    let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
    SelectObject(dc, bitmap.into());
    Ok((bitmap, bits.cast()))
}

/// Headphones icon for headphones/headsets/earbuds, a speaker for everything else.
fn device_icon(name: &str) -> Icon {
    let n = name.to_lowercase();
    if ["headphone", "headset", "airpods", "buds", "earphone"].iter().any(|k| n.contains(k)) {
        Icon::Headphones
    } else {
        Icon::Speaker
    }
}

impl App {
    /// We're closing, or Windows is: what isn't on disk yet.
    pub(crate) fn save_rest(&mut self) {
        // SAFETY: only asks the time.
        unsafe { self.usage_end() };
        if let Some(pins) = self.pins_saved.take() {
            let _ = pins.join();
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.wallpaper.stop_live();
        wallpaper::restore_system();
        screensaver::restore_system();
        connect::stop_all();
        self.save_rest();
        unsafe {
            self.drop_drawing();
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.mem_dc);
            let _ = DeleteObject(self.shadow_bitmap.into());
            let _ = DeleteDC(self.shadow_dc);
        }
    }
}

fn main() -> Result<()> {
    // Launched by Windows as OpenNotchSaver.scr (/s, /p, /c)?
    if screensaver::run_if_saver() {
        return Ok(());
    }
    // Started by ourselves for one job, in memory of its own that goes with it?
    if dock::guarding() || claude::asked() || mirror::helping() || wallpaper::helping() {
        return Ok(());
    }
    if setup::run()? {
        return Ok(());
    }
    window::run()?;
    update::restart();
    Ok(())
}

#[cfg(test)]
#[path = "tests/main.rs"]
mod tests;
