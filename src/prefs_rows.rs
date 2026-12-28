//! What there is in Settings: its pages, what's on them, in which order and words, where that goes, and how
//! it's found. How it looks and what the mouse does with it is in prefs_view.rs.
//!
//! The design is the user's choice (27 Dec 2026: "refine A and unslop it, write professional"): each thing in one
//! place, by what it's about, with everything about music under Music and so on; plain technical words, no more
//! notes than needed. Classic's card (settings_card.rs) has texts of its own.

use super::*;
use ai::Who;
use settings::{BarItem, BAR_ITEMS, CLEAR_MAX, PARTS};
use std::borrow::Cow;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tab {
    General,
    Look,
    Open,
    Pages,
    Notes,
    Music,
    Ai,
    Bar,
    Dock,
    Start,
    Windows,
    About,
}

/// (page, its name, its icon and that one's colour, the heading it's under). The colours are as light and as
/// strong as each other, so that none is louder.
pub(crate) const TABS: [(Tab, &str, Icon, u32, &str); 12] = [
    (Tab::General, "General", Icon::Mixer, 0x6D727A, ""),
    (Tab::Look, "Appearance", Icon::Half, 0x7974C7, ""),
    (Tab::Open, "Behaviour", Icon::Drop, 0x3E84C8, "Notch"),
    (Tab::Pages, "Tabs", Icon::Stack, 0x009697, "Notch"),
    (Tab::Notes, "Notifications", Icon::Bell, 0xC05F59, "Notch"),
    (Tab::Music, "Music", Icon::Note, 0xB95E84, "Notch"),
    (Tab::Ai, "AI usage", Icon::Gauge, 0xBA6734, "Notch"),
    (Tab::Bar, "Top bar", Icon::TopBar, 0x5B7DCB, "Desktop"),
    (Tab::Dock, "Dock", Icon::DockBar, 0x926BBC, "Desktop"),
    (Tab::Start, "Start menu", Icon::Apps, 0x0B8BC0, "Desktop"),
    (Tab::Windows, "Window management", Icon::Panes, 0x32965E, "Desktop"),
    (Tab::About, "About", Icon::Info, 0x6D727A, ""),
];

/// Without the redesigned desktop there's nothing to set for it.
pub(crate) fn tabs(redesigned: bool) -> Vec<&'static (Tab, &'static str, Icon, u32, &'static str)> {
    TABS.iter().filter(|t| redesigned || t.4 != "Desktop").collect()
}

/// What a slider is for.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Slide {
    Clear,
    Blur,
    Vivid,
    Grain,
    Bend,
    Shine,
    Delay,
    DockHeight,
    DockLength,
}

/// The hover delay goes by so much, ms.
pub(crate) const DELAY_STEP: u32 = 50;

/// How far a slider goes. The dock's length has a place before its shortest: as long as its apps.
pub(crate) fn most_of(what: Slide) -> u32 {
    match what {
        Slide::Clear => CLEAR_MAX,
        Slide::Blur | Slide::Vivid | Slide::Grain | Slide::Bend | Slide::Shine => 100,
        Slide::Delay => (settings::HOVER_MAX_MS - settings::HOVER_MIN_MS) / DELAY_STEP,
        Slide::DockHeight => onepiece::HEIGHTS.end() - onepiece::HEIGHTS.start(),
        Slide::DockLength => onepiece::LENGTHS.end() - onepiece::LENGTHS.start() + 1,
    }
}

/// Some check boxes under a heading, which may be empty: each with its name, whether it's on, and what it does.
type Checks = (&'static str, Vec<(&'static str, bool, Action)>);

/// A row's control.
pub(crate) enum Control {
    Switch(bool, Action),
    /// The choices side by side, the chosen one, and what choosing does; the same in a list that opens.
    Pills(Vec<&'static str>, usize, fn(usize) -> Action),
    Menu(Vec<&'static str>, usize, fn(usize) -> Action),
    /// ‹ value ›
    Steps(String, [Option<Action>; 2]),
    /// A box to type in: what's in it, what it says while it's empty, and whose it is.
    Text(String, &'static str, Action),
    /// A slider: what for, how far it is of how far it goes, and what that says.
    Slider(Slide, u32, u32, String),
    /// A button; none while there's nothing to do.
    Button(Option<&'static str>, Action),
    Checks(Vec<Checks>),
    /// Start's layouts, as pictures.
    Looks(usize),
    /// The window layouts of your own, and the one that's being made.
    Own,
    /// What this version brings.
    News,
    /// A tab of the notch: which, whether it's there, and whether it has options below it.
    Page(Page, bool, bool),
}

/// What's said beside a switch.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Side {
    Nothing,
    Keys(&'static str),
    /// The camera's and the microphone's dot.
    Lamps,
}

pub(crate) struct Row {
    pub(crate) name: String,
    pub(crate) note: Cow<'static, str>,
    pub(crate) control: Control,
    pub(crate) side: Side,
    /// It depends on the one above it that doesn't, and is a little further in; it's only there while it's `open`.
    pub(crate) sub: bool,
    pub(crate) open: bool,
    /// What it's a part of is switched off: it's seen, but does nothing.
    pub(crate) off: bool,
    /// Other words it's found by.
    words: &'static str,
}

impl Row {
    fn new(name: impl Into<String>, note: impl Into<Cow<'static, str>>, control: Control) -> Row {
        Row { name: name.into(), note: note.into(), control, side: Side::Nothing, sub: false, open: true, off: false, words: "" }
    }

    fn under(self, open: bool) -> Row {
        Row { sub: true, open, ..self }
    }

    fn with(self, on: bool) -> Row {
        Row { off: !on, ..self }
    }

    fn beside(self, side: Side) -> Row {
        Row { side, ..self }
    }

    fn words(self, words: &'static str) -> Row {
        Row { words, ..self }
    }
}

/// Rows in one box, and what's over it.
pub(crate) struct Group {
    pub(crate) title: &'static str,
    pub(crate) rows: Vec<Row>,
}

/// The names in this window of what's only a number in the settings; Classic and the file have their own.
const LOOKS: [&str; 2] = ["Modern", "Classic"];
const CORNERS: [&str; 2] = ["Round", "Continuous"];
const SPEEDS: [&str; settings::SPEEDS.len()] = ["Slow (0.7×)", "Normal", "Fast (1.4×)", "Very fast (2×)", "3×", "5×", "10×"];
const PAUSED: [&str; settings::PAUSED_HIDE.len()] = ["Never", "After 10 seconds", "After 30 seconds", "After 1 minute", "After 5 minutes"];
/// By their place in `shortcuts::SHORTCUTS`.
const KEYS: [(&str, &str); shortcuts::SHORTCUTS.len()] = [
    ("Open the notch", "Win + Alt + Space"),
    ("Add a task", "Win + Alt + T"),
    ("Copy text from the screen", "Win + Alt + C"),
    ("Pick a colour from the screen", "Win + Alt + P"),
    ("Mute or unmute the microphone", "Win + Alt + M"),
    ("Open clipboard history", "Win + V"),
];

/// What other parts say of themselves, as all is said here: with a full stop.
fn sentence(text: String) -> String {
    if text.ends_with(|c: char| c.is_alphanumeric()) { text + "." } else { text }
}

fn switch(name: &'static str, note: &'static str, on: bool, action: Action) -> Row {
    Row::new(name, note, Control::Switch(on, action))
}

impl App {
    /// All that's on a page. `more`: whose options are open, on the page with the notch's tabs.
    pub(crate) fn prefs_rows(&self, tab: Tab, more: Option<Page>) -> Vec<Group> {
        let p = &self.prefs;
        let part = |part: Part| {
            let (.., name, note) = PARTS.iter().find(|q| q.0 == part).copied().unwrap_or(PARTS[0]);
            switch(name, note, p.has(part), Action::Part(part))
        };
        let checks = |parts: &[Part]| parts.iter().map(|q| (PARTS.iter().find(|p| p.0 == *q).map_or("", |p| p.3), p.has(*q), Action::Part(*q))).collect::<Vec<_>>();
        let pills = |name: &'static str, note: &'static str, names: &[&'static str], chosen, choose| Row::new(name, note, Control::Pills(names.to_vec(), chosen, choose));
        let menu = |name: &'static str, note: &'static str, names: &[&'static str], chosen, choose| Row::new(name, note, Control::Menu(names.to_vec(), chosen, choose));
        let slider = |name: &'static str, what, at, says: String| Row::new(name, "", Control::Slider(what, at, most_of(what), says));
        let group = |title, rows| Group { title, rows };
        match tab {
            Tab::General => vec![
                group("Startup", vec![
                    switch("Start with Windows", "", self.startup, Action::Startup).words("autostart launch login boot"),
                    switch("Start before other apps", "Runs as a logon task instead of a startup app.", self.first, Action::StartFirst).under(self.startup || self.first),
                ]),
                group("Desktop", vec![switch("OpenNotch desktop", "Replaces the Windows taskbar, Start menu, Alt + Tab and Task View.", p.redesigned, Action::Redesign).words("redesigned bar dock shell")]),
                group("Full screen", vec![
                    switch("Game mode", "Pauses OpenNotch while an app is full screen.", p.game_mode, Action::GameMode).words("performance fps video"),
                    switch("Keep the notch visible", "Shows the notch at full size over full-screen and maximised apps.", p.always_show, Action::AlwaysShow).words("always show"),
                ]),
                group("Keyboard shortcuts", KEYS.iter().enumerate().map(|(i, (name, keys))| switch(name, "", !p.keys_off.contains(&i), Action::Shortcut(i)).beside(Side::Keys(keys)).words("hotkey")).collect()),
                group("Activity", vec![switch("Screen time (beta)", "Records how long each app is open. Stored on this PC for 14 days.", p.screen_time, Action::ScreenTime).words("usage hours")]),
            ],
            Tab::Look => {
                let edge = EDGES.iter().position(|(_, e, _)| *e == p.edge).unwrap_or(0);
                let mut notch = vec![pills("Position", "", &EDGES.map(|(name, ..)| name), edge, Action::Edge).words("edge side screen"), pills("Style", "", &LOOKS, p.classic as usize, Action::Look).words("look new design")];
                if !self.fancy() {
                    return vec![group("Notch", notch), group("Motion", vec![menu("Animation speed", "", &SPEEDS, p.speed, Action::Speed)])];
                }
                notch.insert(0, pills("Shape", "", &settings::SHAPES, p.pill as usize, Action::Shape));
                notch.insert(1, pills("Corners", "", &CORNERS, p.soft_corners as usize, Action::Corners).words("round continuous curve squircle"));
                let glassy = matches!(p.material, glass::ACRYLIC | glass::LIQUID);
                let made_of = if glassy && behind::blind() {
                    "Glass isn't supported by this version of Windows. Black is used."
                } else if p.material == glass::LIQUID && glass::spares() {
                    "Acrylic is used while battery saver is on."
                } else if p.material == glass::LIQUID && glass::no_liquid() {
                    "Liquid isn't available on this PC. Acrylic is used."
                } else {
                    "Applies to the notch, top bar and dock."
                };
                let mut whole: Vec<&'static str> = glass::GLASSES.iter().map(|g| g.0).collect();
                let which = glass::GLASSES.iter().position(|g| (g.1, g.2) == (p.clear, p.tuning)).unwrap_or(whole.len());
                if which == whole.len() {
                    whole.push("Custom");
                }
                let t = p.tuning;
                let set = |name: &'static str, what: Slide, v: u32, words: &'static str| slider(name, what, v, format!("{v}%")).words(words);
                let mut colours = vec![part(Part::Shadow)];
                if p.redesigned {
                    colours.insert(0, part(Part::Strips).words("theme accent"));
                }
                vec![
                    group("Notch", notch),
                    group("Surface", vec![
                        pills("Material", made_of, &glass::MATERIALS, p.material, Action::Material).words("glass blur"),
                        pills("Glass", "", &whole, which, Action::Glass).under(glassy).words("preset clear frosted dense"),
                        set("Transparency", Slide::Clear, p.clear, "glass opacity see through").under(glassy),
                        set("Blur", Slide::Blur, t.blur, "glass frost").under(glassy),
                        set("Saturation", Slide::Vivid, t.vivid, "glass colour vivid").under(glassy),
                        set("Grain", Slide::Grain, t.grain, "glass noise texture").under(glassy),
                        set("Refraction", Slide::Bend, t.bend, "liquid glass bend lens edge").under(glassy && p.material == glass::LIQUID),
                        set("Edge light", Slide::Shine, t.shine, "liquid glass shine highlight").under(glassy && p.material == glass::LIQUID),
                        switch("Windows transparency effects", "System setting for the Windows Start menu, taskbar and menus.", quick::transparency(), Action::Transparency),
                    ]),
                    group("Colour and shadow", colours),
                    group("Motion", vec![
                        menu("Animation speed", "", &SPEEDS, p.speed, Action::Speed),
                        switch("Follow Windows animation effects", "When they are off in Windows, OpenNotch changes without motion.", p.follow_motion, Action::FollowMotion).words("reduce motion accessibility"),
                    ]),
                ]
            }
            Tab::Open => {
                // The bar and the dock wait as long when they hide.
                let waits = !p.click_opens() || p.bar_hides || p.dock_hides;
                vec![
                    group("Opening", vec![
                        pills("Open on", "", &settings::OPEN_MODES, p.open_mode, Action::OpenMode).words("hover click pointer"),
                        slider("Hover delay", Slide::Delay, p.hover_ms.saturating_sub(settings::HOVER_MIN_MS) / DELAY_STEP, format!("{} s", settings::delay_text(p.hover_ms))).under(waits),
                    ]),
                    group("Closed notch", vec![part(Part::Dots).beside(Side::Lamps).words("privacy dots"), part(Part::Chip)]),
                    group("Clock", vec![part(Part::Calendar).words("date"), part(Part::Facts).words("today")]),
                ]
            }
            Tab::Pages => {
                let mut rows = Vec::new();
                for page in std::iter::once(Page::Home).chain(p.order.iter().copied()) {
                    let note = match page {
                        Page::Home => "Always first",
                        Page::Music => "During playback",
                        Page::Shelf => "While it contains files",
                        Page::Controls => "Volume, brightness and quick actions",
                        Page::Network => "Wi-Fi and Bluetooth",
                        Page::System => "CPU, memory, GPU and storage",
                        Page::Claude | Page::Codex | Page::Copilot | Page::Antigravity => "Limits of your AI services",
                        Page::Clipboard => "Clipboard history",
                        Page::Timer => "Countdown timer",
                        Page::Todo => "Tasks and reminders",
                        Page::Notes => "Windows notification centre",
                    };
                    let open = more == Some(page);
                    let options = match page {
                        Page::Home => {
                            let city = match self.online.as_ref().map(|o| o.search()).unwrap_or_default() {
                                online::Search::Asking => "Searching…",
                                online::Search::Nowhere => "No matching place found.",
                                online::Search::Failed => "Search failed. Check the internet connection.",
                                _ => "Press Enter to search.",
                            };
                            let name = p.city.as_ref().map(|c| c.name.clone()).unwrap_or_default();
                            let from = if p.city.is_none() { "Provided by open-meteo.com. Requires a location." } else { "Provided by open-meteo.com, which receives the approximate location." };
                            vec![
                                switch("Weather", from, p.weather, Action::Weather).under(open).words("temperature rain"),
                                Row::new("Location", city, Control::Text(name, "City", Action::CityBox)).under(open).words("weather city"),
                                part(Part::Forecast).under(open).words("weather"),
                            ]
                        }
                        Page::Controls => {
                            let all = [Part::Mixer, Part::Mic, Part::Awake, Part::Dark, Part::Lock, Part::ScreenOff, Part::Shot, Part::Desktop, Part::GrabText, Part::GrabColour, Part::Mirror, Part::Layouts];
                            vec![Row::new("Quick actions", "", Control::Checks(vec![("Quick actions", checks(&all))])).under(open).words("buttons")]
                        }
                        Page::System => vec![part(Part::Drives).under(open).words("disk partition")],
                        _ => Vec::new(),
                    };
                    rows.push(Row::new(if page == Page::Claude { "AI usage" } else { settings::name(page) }, note, Control::Page(page, !p.hidden.contains(&page), !options.is_empty())).words("tab page"));
                    rows.extend(options);
                }
                vec![group("", rows)]
            }
            Tab::Notes => vec![
                group("Replace Windows pop-ups", vec![
                    part(Part::Notes).words("toast banner messages"),
                    pills("Display", "", &settings::NOTES, p.notes_large as usize, Action::Notes).under(p.has(Part::Notes)),
                    switch("Volume", "", p.replace_flyouts, Action::ReplaceFlyouts).words("sound flyout"),
                    part(Part::Brightness).words("flyout"),
                ]),
                group("Alerts", vec![Row::new("Alerts", "", Control::Checks(vec![("", checks(&[Part::Caps, Part::Battery, Part::Device, Part::Download]))])).words("messages")]),
            ],
            Tab::Music => {
                let (title, now, steps) = self.song_nudge();
                let mut playing = vec![part(Part::Song).words("song pop-up")];
                if self.fancy() {
                    playing.push(part(Part::Colours).words("theme accent cover"));
                }
                vec![
                    group("Closed notch", vec![
                        part(Part::Wave).words("equalizer bars"),
                        switch("Full size during playback", "Also over maximised apps.", p.music_full, Action::MusicFull),
                        menu("Hide when paused", "", &PAUSED, p.paused_hide, Action::PausedHide),
                    ]),
                    group("Now playing", playing),
                    group("Lyrics", vec![
                        switch("Synced lyrics", "Retrieved from lrclib.net.", p.lyrics, Action::Lyrics).words("words karaoke"),
                        Row::new("Timing", format!("Applies to {}.", self.nudge_app()), Control::Steps(settings::nudge_text(p.nudge_for(self.nudge_app())), [Some(Action::LyricsNudge(-1)), Some(Action::LyricsNudge(1))])).under(p.lyrics).words("sync delay offset"),
                        Row::new("Timing for this track", title, Control::Steps(now, steps)).under(p.lyrics).words("sync delay offset"),
                    ]),
                ]
            }
            Tab::Ai => {
                let mut services = Vec::new();
                for (who, name, note) in [
                    (Who::Claude, "Claude", "Uses the sign-in of Claude Code. Queries anthropic.com every few minutes."),
                    (Who::Codex, "Codex", "Uses the sign-in of Codex. Queries chatgpt.com every few minutes."),
                    (Who::Copilot, "GitHub Copilot", "Uses the sign-in of GitHub CLI. Queries github.com every few minutes."),
                    (Who::Antigravity, "Google Antigravity", "Uses Google's own tool. Queries Google a few times per hour."),
                ] {
                    let on = p.ai.contains(&who);
                    services.push(switch(name, note, on, Action::Ai(who)).words("limits usage"));
                    // One that's on and can't be asked yet: what's missing is a click away.
                    if let Some(offer) = self.ai_offer(who).filter(|_| on) {
                        services.push(Row::new(offer.title, sentence(offer.note), Control::Button(Some(offer.button), Action::AiConnect(who))).under(true).words("sign in account"));
                    }
                }
                let mut shows = vec![pills("Tabs", "", &["Separate", "Combined"], p.ai_one as usize, Action::AiTabs)];
                // The limits can only be there while there's a tab for them.
                if !p.ai_wanted().is_empty() {
                    shows.push(switch("Show usage in the closed notch", "Replaces the clock while the app of that service is active.", p.ai_bars(), Action::AiBars));
                }
                shows.push(part(Part::Limits));
                vec![group("Services", services), group("Display", shows)]
            }
            Tab::Bar => {
                let items = |items: &[BarItem]| items.iter().map(|i| (BAR_ITEMS.iter().find(|b| b.0 == *i).map_or("", |b| b.2), p.bar.contains(i), Action::InBar(*i))).collect::<Vec<_>>();
                let sides = vec![("Left", items(&[BarItem::App, BarItem::Start, BarItem::Search])), ("Right", items(&[BarItem::Tray, BarItem::Bell, BarItem::Lang, BarItem::Battery, BarItem::Clock, BarItem::Power]))];
                vec![
                    group("", vec![part(Part::Bar), switch("Hide automatically", "Appears at the top edge, or when no window is open.", p.bar_hides, Action::BarHides).under(p.has(Part::Bar)).words("autohide")]),
                    group("Items", vec![Row::new("Items", "", Control::Checks(sides)).with(p.has(Part::Bar)).words("menu bar")]),
                ]
            }
            Tab::Dock => {
                let on = p.has(Part::Dock);
                let hides = if p.their_hiding == dock::Hides::Held { "The Windows taskbar setting is paused while the dock is shown." } else { "Appears at the bottom edge, or when no window is open." };
                let says = |v: u32, unit: &str, none: &str| if v == 0 { none.to_string() } else { format!("{v}{unit}") };
                let h = if p.dock_h > 0 { p.dock_h } else { onepiece::USUAL as u32 };
                let mut apps = vec![part(Part::Previews).with(on).words("thumbnails"), switch("Full-size preview", "When you point at a thumbnail.", p.peeks, Action::Peeks).with(on).under(on && p.has(Part::Previews)).words("peek"), switch("Close windows with a middle click", "Shift + middle click opens a new window.", p.middle_closes, Action::MiddleCloses).with(on)];
                if on && p.has(Part::Start) {
                    apps.insert(0, switch("Start button", "", p.dock_start, Action::DockStart));
                }
                vec![
                    group("", vec![part(Part::Dock).words("taskbar"), switch("Hide automatically", hides, p.dock_hides, Action::DockHides).under(on).words("autohide taskbar")]),
                    group("Size", vec![
                        slider("Height", Slide::DockHeight, h.saturating_sub(*onepiece::HEIGHTS.start()), says(p.dock_h, " px", "Default")).with(on),
                        slider("Length", Slide::DockLength, if p.dock_len == 0 { 0 } else { p.dock_len - onepiece::LENGTHS.start() + 1 }, says(p.dock_len, "%", "Auto")).with(on).words("width"),
                    ]),
                    group("Apps", apps),
                ]
            }
            Tab::Start => {
                let on = p.has(Part::Start);
                vec![
                    group("", vec![part(Part::Start).words("search")]),
                    group("Layout", vec![Row::new("Layout", "", Control::Looks(p.start_look)).with(on).words("icons list groups split")]),
                    group("Content", vec![part(Part::Tidy).with(on), part(Part::Often).with(on).words("recent"), switch("Currency conversion in search", "Daily rates from frankfurter.dev, requested only when needed.", p.rates, Action::Rates).with(on).words("exchange money")]),
                ]
            }
            Tab::Windows => {
                let on = p.has(Part::Tiles);
                vec![
                    group("Switching", vec![part(Part::Wall).words("app switcher"), part(Part::Overview).words("task view virtual desktops"), pills("Layout", "", &overview::LOOKS, p.overview, Action::OverviewLook).under(p.has(Part::Overview)).words("panorama spread")]),
                    group("Snapping", vec![part(Part::Tiles).words("snap zones"), part(Part::Fill).under(on).words("snap assist")]),
                    group("Custom layouts", vec![Row::new("Custom layouts", "Shown in the layout bar. Click an area to split it. Drag a line to move it, or over an area to remove it.", Control::Own).with(on).words("zones")]),
                ]
            }
            Tab::About => {
                let state = update::state();
                let (note, does) = update::words(&state);
                let note = if state == update::State::Idle { "Checks GitHub for a newer version.".into() } else { sentence(note) };
                vec![
                    group("", vec![
                        Row::new("OpenNotch for Windows", format!("Version {}. Made by {ABOUT_AUTHOR}.", ABOUT_VERSION.trim_start_matches("V-")), Control::Button(None, Action::Update)),
                        Row::new("Updates", note, Control::Button(does, Action::Update)).words("version"),
                        part(Part::Updates),
                    ]),
                    group("Release notes", vec![Row::new("Release notes", "", Control::News).words("changelog what's new")]),
                    group("", vec![Row::new("Quit OpenNotch", "", Control::Button(Some("Quit"), Action::Quit)).words("exit close")]),
                ]
            }
        }
    }

    /// What has all of these words in its name, its note, or where it is; by its name first.
    pub(crate) fn find_rows(&self, query: &str) -> Vec<Found> {
        let words: Vec<String> = query.to_lowercase().split_whitespace().map(String::from).collect();
        if words.is_empty() {
            return Vec::new();
        }
        let has = |text: &str| {
            let text = text.to_lowercase();
            words.iter().all(|w| text.contains(w))
        };
        let mut found = Vec::new();
        for (tab, on, ..) in tabs(self.prefs.redesigned) {
            for group in self.prefs_rows(*tab, None) {
                for row in &group.rows {
                    let mut add = |name: &str, under: &str| {
                        if has(&[name, &row.note, group.title, under, on, row.words].join(" ")) {
                            let place = [*on, group.title, under].into_iter().filter(|p| !p.is_empty() && *p != name).collect::<Vec<_>>().join(" › ");
                            found.push(Found { name: name.to_string(), place, tab: *tab, row: row.name.clone() });
                        }
                    };
                    match &row.control {
                        Control::Checks(all) => all.iter().for_each(|(title, items)| items.iter().for_each(|i| add(i.0, title))),
                        _ => add(&row.name, ""),
                    }
                }
            }
        }
        found.sort_by_key(|f| !has(&f.name));
        found
    }
}

/// A setting that was looked for: its name, where it is, and the row it's in there.
pub(crate) struct Found {
    pub(crate) name: String,
    pub(crate) place: String,
    pub(crate) tab: Tab,
    pub(crate) row: String,
}

// ---- Where they go, design px

pub(crate) const COLUMNS: usize = 3;
/// A line of check boxes; the heading over some.
pub(crate) const CHECK_H: f32 = 32.0;
pub(crate) const CHECKS_HEAD: f32 = 22.0;
/// A tab of the notch: all of them fit without scrolling, to be dragged about.
pub(crate) const PAGE_H: f32 = 45.0;
pub(crate) const NEWS_H: f32 = 25.0;
/// A heading, and between a box and the next heading.
pub(crate) const TITLE_H: f32 = 26.0;
const APART: f32 = 22.0;

/// How tall a row is with all of it there. `own`: how tall your own layouts are.
pub(crate) fn tall(row: &Row, own: f32) -> f32 {
    let noted = !row.note.is_empty();
    match &row.control {
        Control::Checks(all) => 16.0 + all.iter().map(|(title, items)| if title.is_empty() { 0.0 } else { CHECKS_HEAD } + items.len().div_ceil(COLUMNS) as f32 * CHECK_H).sum::<f32>() + 8.0 * (all.len() - 1) as f32,
        Control::Looks(_) => 128.0,
        Control::Own => own,
        Control::News => 16.0 + (news::NEW.len() + news::FIXED.len()) as f32 * NEWS_H,
        Control::Page(..) => PAGE_H,
        _ if row.sub => if noted { 50.0 } else { 40.0 },
        _ => if noted { 54.0 } else { 44.0 },
    }
}

/// Where everything on a page is: each row's top and how tall it is now, one after the other through all groups; each
/// group's heading, and its box from where to where; and the end.
pub(crate) struct Laid {
    pub(crate) rows: Vec<(f32, f32)>,
    pub(crate) boxes: Vec<(f32, f32, f32)>,
    pub(crate) end: f32,
}

/// `fold`: how much of a row that depends on another is there, 0 to 1.
pub(crate) fn lay_out(groups: &[Group], from: f32, own: f32, fold: &dyn Fn(&Row) -> f32) -> Laid {
    let mut laid = Laid { rows: Vec::new(), boxes: Vec::new(), end: from };
    for (i, group) in groups.iter().enumerate() {
        let title = laid.end + if i > 0 { APART } else { 0.0 };
        let top = title + if group.title.is_empty() { 0.0 } else { TITLE_H };
        let mut y = top;
        for row in &group.rows {
            let h = tall(row, own) * if row.sub { fold(row) } else { 1.0 };
            laid.rows.push((y, h));
            y += h;
        }
        laid.boxes.push((title, top, y));
        laid.end = y;
    }
    laid
}

#[cfg(test)]
#[path = "tests/prefs_rows.rs"]
mod tests;
