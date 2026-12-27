//! Settings, in a window of its own that takes shape in the middle of the screen, like Start.
//! The gear in the top bar opens it (in the notch while there's no bar, and in the tray icon's
//! menu). It stays open until it's closed, can be dragged about, and other windows may cover it.
//! What its controls do is in input.rs, as for the notch's own buttons. Classic keeps its card
//! in the notch (settings_card.rs).

use super::*;
use ai::Who;
use settings::{Place, BAR_ITEMS, CLEAR_MAX, PARTS};
use sheet::{Body, Glide, Pour, Sheet};
use spring::MOVE;
use std::collections::HashMap;

const W: f32 = 760.0;
const H: f32 = 600.0;
const SIDEBAR: f32 = 196.0;
const PAD: f32 = 18.0;
const RADIUS: f32 = 24.0;
const TOP: f32 = 64.0;
const ROW: f32 = 46.0;
const GAP: f32 = 6.0;
/// The pages' rows are a little lower: all of them have to be there, to be dragged about.
const PAGE_ROW: f32 = 43.0;
const PAGE_GAP: f32 = 5.0;
const CONTROL_W: f32 = 230.0;
const CONTROL_H: f32 = 28.0;
const TAB_H: f32 = 29.0;
const TAB_GAP: f32 = 3.0;
/// Around it, for the moment it's a little larger than itself.
const MARGIN: f32 = 20.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    General,
    Looks,
    Motion,
    Music,
    PopUps,
    Notch,
    Controls,
    Pages,
    Bar,
    Dock,
    Tiles,
    Ai,
    Extras,
    Keys,
    News,
    About,
}

const TABS: [(Tab, &str, Icon); 16] = [
    (Tab::General, "General", Icon::Gear),
    (Tab::Looks, "Appearance", Icon::Palette),
    (Tab::Motion, "Opening", Icon::Bolt),
    (Tab::Music, "Music", Icon::Note),
    (Tab::PopUps, "Pop-ups", Icon::Bell),
    (Tab::Notch, "On the notch", Icon::Clock),
    (Tab::Controls, "Controls", Icon::Mixer),
    (Tab::Pages, "Pages", Icon::Clip),
    (Tab::Bar, "Top bar", Icon::ChevronDown),
    (Tab::Dock, "Dock and Start", Icon::Apps),
    (Tab::Tiles, "Windows", Icon::Layout),
    (Tab::Ai, "AI", Icon::Star),
    (Tab::Extras, "Extras", Icon::Globe),
    (Tab::Keys, "Shortcuts", Icon::Keyboard),
    (Tab::News, "What's new", Icon::Refresh),
    (Tab::About, "About", Icon::Info),
];

/// What a place in the window does.
#[derive(Clone, PartialEq)]
enum Spot {
    Tab(Tab),
    Close,
    Do(Action),
    /// A slider: drag it.
    Slide(Slide),
    /// One of your own layouts, or the place for another; a part of the one that's shown large, which is
    /// split; a line between two, which is dragged; and to begin it again, or take it away.
    Own(usize),
    Part(usize),
    Edge(tiles::Line),
    Fresh,
    Gone,
}

/// What a slider is for.
#[derive(Clone, Copy, PartialEq)]
enum Slide {
    Clear,
    DockHeight,
    DockLength,
    TileGap,
}

/// A row's control.
enum Control {
    Switch(bool, Action),
    /// The choices, the chosen one, and what choosing does.
    Pills(Vec<&'static str>, usize, fn(usize) -> Action),
    /// ‹ value ›
    Steps(String, [Option<Action>; 2]),
    /// A box to type in, wide or narrow: what's in it, what it says while it's empty, and whose
    /// it is.
    Text(String, &'static str, Action),
    /// A slider: what for, how far it is of how far it goes, and what that says.
    Slider(Slide, u32, u32, String),
    /// A button; none while there's nothing to do.
    Button(Option<&'static str>, Action),
    /// Only a word, in its colour.
    Tag(&'static str, u32),
}

struct Row {
    name: String,
    note: std::borrow::Cow<'static, str>,
    control: Control,
}

pub(crate) struct PrefsView {
    pub(crate) sheet: Sheet,
    at: (i32, i32),
    pour: Pour,
    front: HWND,
    tab: Tab,
    /// The sidebar's highlight, and each switch and pill on its way.
    tab_at: Spring,
    slides: HashMap<String, Spring>,
    glide: Glide,
    hover: Option<Spot>,
    /// What the button went down on.
    pressed: Option<Spot>,
    spots: Vec<(D2D_RECT_F, Spot)>,
    /// The window being dragged: where the pointer took hold of it.
    held: Option<(i32, i32)>,
    /// A page being moved: its place in the order, and how far into its row the pointer is.
    moved: Option<(usize, f32)>,
    /// The slider being dragged: its ends, px.
    slid: Option<(Slide, (f32, f32))>,
    /// How far down the rows are, design px; more of them than fit are scrolled.
    scroll: Spring,
    /// Which of your own layouts is shown large, and where; and a line of it being dragged: how it all was
    /// before, and where the line is now.
    own: usize,
    canvas: D2D_RECT_F,
    edge: Option<(tiles::Line, Vec<tiles::Zone>, u16)>,
    /// The screen's width by its height.
    wide: f32,
    /// The hover delay as it's typed.
    typed: Option<(Action, field::Field)>,
}

fn tabs(redesigned: bool) -> Vec<(Tab, &'static str, Icon)> {
    TABS.into_iter().filter(|t| redesigned || !matches!(t.0, Tab::Bar | Tab::Dock | Tab::Tiles)).collect()
}

/// How far a slider goes. The dock's length has a place before its shortest: as long as its apps.
fn most_of(what: Slide) -> u32 {
    match what {
        Slide::Clear => CLEAR_MAX,
        Slide::TileGap => tiles::MOST_GAP,
        Slide::DockHeight => onepiece::HEIGHTS.end() - onepiece::HEIGHTS.start(),
        Slide::DockLength => onepiece::LENGTHS.end() - onepiece::LENGTHS.start() + 1,
    }
}

/// What a click does: it has to end where it began.
fn clicked(pressed: Option<Spot>, over: &Option<Spot>) -> Option<Spot> {
    pressed.filter(|p| over.as_ref() == Some(p))
}

fn row_top(i: usize) -> f32 {
    TOP + i as f32 * (ROW + GAP)
}

fn page_top(i: usize) -> f32 {
    TOP + i as f32 * (PAGE_ROW + PAGE_GAP)
}

/// How far `rows` of them can be scrolled.
fn most(rows: usize) -> f32 {
    (row_top(rows) - GAP + PAD - H).max(0.0)
}

/// Where a slider between `l` and `r` that goes to `most` is with the pointer at `x`.
fn slid_to(x: f32, (l, r): (f32, f32), most: u32) -> u32 {
    ((x - l) / (r - l).max(1.0) * most as f32).round().clamp(0.0, most as f32) as u32
}

/// The place in the order a page is over, `top` being its row's. Home is always first.
fn place_of(top: f32, count: usize) -> usize {
    ((top - page_top(1) + (PAGE_ROW + PAGE_GAP) / 2.0) / (PAGE_ROW + PAGE_GAP)).floor().clamp(0.0, count.max(1) as f32 - 1.0) as usize
}

impl App {
    /// The gear: open Settings, bring it to the front, or close it if it's there already.
    pub(crate) unsafe fn toggle_prefs(&mut self) {
        if let Some(view) = &mut self.prefs_view {
            let (hwnd, front) = (view.sheet.hwnd, GetForegroundWindow());
            if view.pour.closing() {
                view.pour.back();
                let _ = SetWindowPos(hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            } else if front == hwnd {
                return self.close_prefs(true);
            } else {
                view.front = front;
                if covered(hwnd) {
                    // Nobody has it before them: it opens like one that wasn't there.
                    view.pour = Pour::new();
                }
            }
            let _ = self.draw_prefs();
            keys::nudge();
            let _ = SetForegroundWindow(hwnd);
            return self.start_afresh();
        }
        self.close_menu(false);
        self.close_start(false);
        self.startup = startup::enabled();
        self.first = startup::first();
        let Ok(view) = self.new_prefs() else { return };
        let hwnd = view.sheet.hwnd;
        self.prefs_view = Some(view);
        self.in_use();
        let _ = self.draw_prefs();
        glass::show_window(hwnd, SW_SHOWNA);
        keys::nudge();
        let _ = SetForegroundWindow(hwnd);
        self.start_afresh();
    }

    pub(crate) unsafe fn new_prefs(&self) -> Result<PrefsView> {
        let s = self.dpi_scale;
        let mut sheet = Sheet::new(w!("OpenNotchSettings"), prefs_proc, WINDOW_EX_STYLE(0))?;
        // A window among others, not always on top.
        SetWindowPos(sheet.hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)?;
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY), &mut info);
        let m = info.rcMonitor;
        let size = (((W + 2.0 * MARGIN) * s) as i32, ((H + 2.0 * MARGIN) * s) as i32);
        sheet.fit(size)?;
        Ok(PrefsView {
            sheet,
            at: ((m.left + m.right - size.0) / 2, (m.top + m.bottom - size.1) / 2),
            pour: Pour::new(),
            front: GetForegroundWindow(),
            tab: Tab::General,
            tab_at: Spring::new(0.0),
            slides: HashMap::new(),
            glide: Glide::new(),
            hover: None,
            pressed: None,
            spots: Vec::new(),
            held: None,
            moved: None,
            slid: None,
            scroll: Spring::new(0.0),
            own: 0,
            canvas: D2D_RECT_F::default(),
            edge: None,
            wide: (m.right - m.left) as f32 / (m.bottom - m.top).max(1) as f32,
            typed: None,
        })
    }

    pub(crate) unsafe fn close_prefs(&mut self, back: bool) {
        self.end_typed(true);
        let Some(view) = self.prefs_view.as_mut().filter(|v| !v.pour.closing()) else { return };
        view.pour.close();
        // The window you go back to would cover it while it closes.
        let _ = SetWindowPos(view.sheet.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        if back && !view.front.is_invalid() && IsWindowVisible(view.front).as_bool() && !IsIconic(view.front).as_bool() {
            let _ = SetForegroundWindow(view.front);
        }
        self.start_afresh();
    }

    /// What it shows may have changed.
    pub(crate) unsafe fn prefs_changed(&mut self) {
        if self.prefs_view.is_some() {
            let _ = self.draw_prefs();
            self.start_animation();
        }
    }

    pub(crate) unsafe fn step_prefs(&mut self, dt: f32) -> bool {
        let Some(view) = &mut self.prefs_view else { return false };
        let gliding = view.glide.step(dt);
        let still = view.tab_at.is_settled() && view.scroll.is_settled() && view.slides.values().all(Spring::is_settled);
        if !view.pour.step(dt) && still && !gliding {
            return false;
        }
        view.tab_at.step(dt);
        view.scroll.step(dt);
        view.slides.values_mut().for_each(|s| s.step(dt));
        if view.pour.gone() {
            self.prefs_view = None;
            self.in_use();
            self.check_covered();
            return false;
        }
        let _ = self.draw_prefs();
        true
    }

    /// Settings, on the tab with what's online.
    pub(crate) unsafe fn show_extras(&mut self) {
        if self.prefs_view.is_none() {
            self.toggle_prefs();
        }
        if let Some(view) = &mut self.prefs_view {
            view.tab = Tab::Extras;
        }
        self.prefs_changed();
    }

    /// The rows of a tab. Pages are drawn by themselves.
    fn prefs_rows(&self, tab: Tab) -> Vec<Row> {
        let switch = |name: &str, note: &'static str, on, action| Row { name: name.to_string(), note: note.into(), control: Control::Switch(on, action) };
        let pills = |name: &str, note: &'static str, names: &[&'static str], chosen, choose| Row { name: name.to_string(), note: note.into(), control: Control::Pills(names.to_vec(), chosen, choose) };
        let p = &self.prefs;
        let part = |part: Part| PARTS.iter().find(|q| q.0 == part).map(|q| switch(q.3, q.4, p.has(part), Action::Part(part)));
        let parts = |place: Place| PARTS.iter().filter(move |q| q.2 == place).map(|q| switch(q.3, q.4, p.has(q.0), Action::Part(q.0)));
        match tab {
            // Classic has these in one list; here what's about music has its own tab.
            Tab::General | Tab::Music => {
                let about_music = |a: &Action| matches!(a, Action::Lyrics | Action::MusicFull);
                let there = |a: &Action| about_music(a) == (tab == Tab::Music) && (*a != Action::ReplaceFlyouts || p.classic); // the new look's pop-ups have a tab
                let rows = self.general_rows().into_iter().filter(|r| there(&r.0));
                let mut rows: Vec<Row> = rows.map(|(action, name, note, on)| switch(name, note, on, action)).collect();
                if tab == Tab::Music {
                    let (title, now, steps) = self.song_nudge();
                    rows.push(pills("Paused music", "Back to the clock after", &settings::PAUSED_HIDE.map(|(name, _)| name), p.paused_hide, Action::PausedHide));
                    rows.push(Row { name: "Lyrics timing".into(), note: format!("For {}, by ear", self.nudge_app()).into(), control: Control::Steps(settings::nudge_text(p.nudge_for(self.nudge_app())), [Some(Action::LyricsNudge(-1)), Some(Action::LyricsNudge(1))]) });
                    rows.push(Row { name: "This song's lyrics".into(), note: title.into(), control: Control::Steps(now, steps) });
                }
                rows
            }
            Tab::Looks => {
                let edge = EDGES.iter().position(|(_, e, _)| *e == p.edge).unwrap_or(0);
                let mut rows = vec![pills("Look", "New and animated, or the original", &settings::LOOKS, p.classic as usize, Action::Look)];
                if self.fancy() {
                    let made_of = if p.material != 0 && behind::blind() { "This Windows can't show Acrylic, so it's black" } else { "What the notch, bar and dock are made of" };
                    rows.push(pills("Material", made_of, &glass::MATERIALS, p.material, Action::Material));
                    if p.material != 0 {
                        rows.push(Row { name: "Transparency".into(), note: "How much shows through".into(), control: Control::Slider(Slide::Clear, p.clear, CLEAR_MAX, format!("{}%", p.clear)) });
                    }
                    rows.push(switch("Windows' transparency effects", "For all of Windows: its Start, taskbar and menus. Acrylic here works either way", quick::transparency(), Action::Transparency));
                    rows.push(pills("Shape", "Joined to the screen's edge, or floating", &settings::SHAPES, p.pill as usize, Action::Shape));
                    rows.extend(parts(Place::Looks));
                }
                rows.push(pills("Position", "The screen edge the notch is on", &EDGES.map(|(name, ..)| name), edge, Action::Edge));
                rows
            }
            Tab::Motion => {
                let speed = |by: i32| (0..settings::SPEEDS.len() as i32).contains(&(p.speed as i32 + by)).then_some(Action::Speed((p.speed as i32 + by) as usize));
                vec![
                    pills("Open on", "What opens the notch", &settings::OPEN_MODES, p.open_mode, Action::OpenMode),
                    Row { name: "Hover delay".into(), note: "0.15 to 1.5 seconds, before it opens".into(), control: Control::Text(format!("{} s", settings::delay_text(p.hover_ms)), "", Action::DelayBox) },
                    Row { name: "Animation speed".into(), note: "How fast everything moves".into(), control: Control::Steps(settings::SPEEDS[p.speed].0.to_string(), [speed(-1), speed(1)]) },
                ]
            }
            Tab::PopUps => {
                let mut rows: Vec<Row> = parts(Place::PopUps).collect();
                rows.insert(1, switch("Volume", "The notch's slider instead of Windows'", p.replace_flyouts, Action::ReplaceFlyouts));
                if p.has(Part::Notes) {
                    rows.insert(1, pills("How they come", "Point at one for all of it and its buttons", &settings::NOTES, p.notes_large as usize, Action::Notes));
                }
                rows
            }
            Tab::Notch => {
                // An AI service's limits can only be there while it has a tab.
                let without = |a: &Action| ai::ALL.iter().any(|w| *a == Action::Part(w.0.bar()) && !p.ai_wanted().contains(&w.0));
                parts(Place::Closed).filter(|r| !matches!(&r.control, Control::Switch(_, a) if without(a))).chain(parts(Place::Home)).collect()
            }
            Tab::News => {
                let row = |tag, colour| move |(name, note): &(&str, &'static str)| Row { name: name.to_string(), note: (*note).into(), control: Control::Tag(tag, colour) };
                news::NEW.iter().map(row("New", CAMERA_GREEN)).chain(news::FIXED.iter().map(row("Fixed", WIFI_BLUE))).collect()
            }
            Tab::Controls => parts(Place::Controls).collect(),
            Tab::Bar => part(Part::Bar).into_iter().chain([switch("Hide the top bar", "It comes out when the pointer reaches the top edge", p.bar_hides, Action::BarHides)]).chain(BAR_ITEMS.iter().map(|(item, _, name, note)| switch(name, note, p.bar.contains(item), Action::InBar(*item)))).collect(),
            Tab::Dock => {
                let mut rows: Vec<Row> = [Part::Dock, Part::Start, Part::Tidy, Part::Often, Part::Previews, Part::Strips].into_iter().filter_map(part).collect();
                rows.splice(1..1, [
                    switch("Hide the dock", if p.their_hiding == dock::Hides::Held { "Windows' taskbar hides too; that's off while the dock is here" } else { "It comes out when the pointer reaches the bottom edge" }, p.dock_hides, Action::DockHides),
                    switch("Show the whole window", "Rest on a window's picture to see the window itself", p.peeks, Action::Peeks),
                    switch("Middle click closes", "An app, or one window in its preview; Shift opens another", p.middle_closes, Action::MiddleCloses),
                ]);
                // How Start looks is under its switch, and gone with it.
                let tidy = rows.iter().position(|r| matches!(r.control, Control::Switch(_, Action::Part(Part::Tidy)))).unwrap_or(0);
                if p.has(Part::Start) {
                    rows.insert(tidy, pills("Start layout", "Or click its name in Start", &start::LOOKS, p.start_look, Action::StartLook));
                } else {
                    rows.drain(tidy..tidy + 2);
                }
                if p.has(Part::Dock) && p.has(Part::Start) {
                    rows.insert(2, switch("Start button", "In the dock, left of the apps", p.dock_start, Action::DockStart));
                }
                if p.has(Part::Dock) {
                    let h = if p.dock_h > 0 { p.dock_h } else { onepiece::USUAL as u32 };
                    let says = |v: u32, unit: &str, none: &str| if v == 0 { none.to_string() } else { format!("{v}{unit}") };
                    let size = |name: &str, note: &'static str, control| Row { name: name.into(), note: note.into(), control };
                    rows.splice(1..1, [
                        size("Height", "The icons grow with it", Control::Slider(Slide::DockHeight, h - onepiece::HEIGHTS.start(), most_of(Slide::DockHeight), says(p.dock_h, " px", "Usual"))),
                        size("Length", "The apps share the room there is", Control::Slider(Slide::DockLength, if p.dock_len == 0 { 0 } else { p.dock_len - onepiece::LENGTHS.start() + 1 }, most_of(Slide::DockLength), says(p.dock_len, "%", "Auto"))),
                    ]);
                }
                rows
            }
            Tab::Tiles => part(Part::Tiles).into_iter().chain([Row { name: "Gap".into(), note: "Between windows, and around them".into(), control: Control::Slider(Slide::TileGap, p.tile_gap, tiles::MOST_GAP, if p.tile_gap == 0 { "None".into() } else { format!("{} px", p.tile_gap) }) }]).collect(),
            Tab::Ai => {
                let mut rows = vec![pills("Show them on", "A tab for each, or all on one", &["Own tabs", "One tab"], p.ai_one as usize, Action::AiTabs)];
                for (who, name, note) in [
                    (Who::Claude, "Claude", "With Claude Code's sign-in. Asks anthropic.com every few minutes"),
                    (Who::Codex, "Codex (ChatGPT)", "With Codex's sign-in. Asks chatgpt.com every few minutes"),
                    (Who::Copilot, "GitHub Copilot", "With GitHub's own sign-in. Asks github.com every few minutes"),
                    (Who::Antigravity, "Google Antigravity", "Through Google's own tool. Asks Google a few times an hour"),
                ] {
                    rows.push(switch(name, note, p.ai.contains(&who), Action::Ai(who)));
                    // One that's on and can't be asked yet: what's missing is a click away.
                    if let Some(offer) = self.ai_offer(who).filter(|_| p.ai.contains(&who)) {
                        rows.push(Row { name: offer.title, note: offer.note.into(), control: Control::Button(Some(offer.button), Action::AiConnect(who)) });
                    }
                }
                rows
            }
            Tab::Extras => {
                let search = self.online.as_ref().map(|o| o.search()).unwrap_or_default();
                let city = match search {
                    online::Search::Asking => "Looking for it",
                    online::Search::Nowhere => "No place of that name was found",
                    online::Search::Failed => "Couldn't look it up: no connection",
                    _ => "Enter asks open-meteo.com for the weather",
                };
                let rows = vec![
                    switch("Weather on Home", if p.city.is_none() { "Needs the internet, and your city below" } else { "From open-meteo.com, which is told the city's rough position every 30 min" }, p.weather, Action::Weather),
                    Row { name: "City".into(), note: city.into(), control: Control::Text(p.city.as_ref().map(|c| c.name.clone()).unwrap_or_default(), "Your city", Action::CityBox) },
                    switch("Currency rates in search", "20 usd in eur: daily rates from frankfurter.dev, asked for when you need them", p.rates, Action::Rates),
                    switch("Screen time (in testing)", "How long each app is open. Its times may still be off. Kept on this PC, for 14 days", p.screen_time, Action::ScreenTime),
                ];
                rows.into_iter().chain(parts(Place::Extras)).collect()
            }
            Tab::Keys => shortcuts::SHORTCUTS.iter().enumerate().map(|(i, (name, note))| switch(name, note, !p.keys_off.contains(&i), Action::Shortcut(i))).collect(),
            Tab::About => {
                let (note, does) = update::words(&update::state());
                let mut rows = vec![
                    Row { name: "OpenNotch for Windows".into(), note: format!("Version {ABOUT_VERSION} · Made by {ABOUT_AUTHOR}").into(), control: Control::Button(Some("Quit OpenNotch"), Action::Quit) },
                    Row { name: "Updates".into(), note: note.into(), control: Control::Button(does, Action::Update) },
                ];
                rows.extend(parts(Place::About));
                rows
            }
            Tab::Pages => Vec::new(),
        }
    }

    pub(crate) unsafe fn draw_prefs(&mut self) -> Result<()> {
        let Some(mut view) = self.prefs_view.take() else { return Ok(()) };
        let drawn = self.paint_prefs(&mut view);
        self.prefs_view = Some(view);
        drawn
    }

    unsafe fn paint_prefs(&self, view: &mut PrefsView) -> Result<()> {
        let s = self.dpi_scale;
        let fonts = &self.gfx.fonts;
        let y = |v: f32| v * s;
        let (ox, oy) = (MARGIN * s, MARGIN * s);
        let tabs = tabs(self.prefs.redesigned);
        if !tabs.iter().any(|t| t.0 == view.tab) {
            view.tab = Tab::General; // the desktop was just switched off
        }
        let at_tab = tabs.iter().position(|t| t.0 == view.tab).unwrap_or(0);
        view.tab_at.set_target(at_tab as f32 * 100.0, MOVE);
        let rows = self.prefs_rows(view.tab);
        // Where things slide to: a switch's knob, the chosen pill.
        for row in &rows {
            let to = match &row.control {
                Control::Switch(on, _) => *on as u8 as f32 * 100.0,
                Control::Pills(_, chosen, _) => *chosen as f32 * 100.0,
                _ => continue,
            };
            view.slides.entry(format!("{:?} {}", view.tab, row.name)).or_insert_with(|| Spring::new(to)).set_target(to, MOVE);
        }
        let order: Vec<Page> = std::iter::once(Page::Home).chain(self.prefs.order.iter().copied()).collect();
        for (i, page) in order.iter().enumerate() {
            let on = !self.prefs.hidden.contains(page) as u8 as f32 * 100.0;
            view.slides.entry(settings::name(*page).to_string()).or_insert_with(|| Spring::new(on)).set_target(on, MOVE);
            let place = view.slides.entry(format!("at {}", settings::name(*page))).or_insert_with(|| Spring::new(page_top(i)));
            if view.moved.is_none_or(|m| m.0 + 1 != i) {
                place.set_target(page_top(i), MOVE);
            }
        }
        let slide = |name: &str| view.slides.get(name).map_or(0.0, |v| v.value);
        let row_at = |name: &str| slide(&format!("{:?} {name}", view.tab));
        let far = most(rows.len());
        if view.scroll.target > far {
            view.scroll.set_target(far, MOVE); // fewer of them than there were
        }
        let down = view.scroll.value;
        let mut spots: Vec<(D2D_RECT_F, Spot)> = Vec::new();
        let (left, right) = (SIDEBAR + PAD, W - PAD);
        let r = view.pour.unfold(rect(ox, oy, ox + y(W), oy + y(H)));
        let body = Body { r, top: y(RADIUS), bottom: y(RADIUS), up: None };
        // The frame around the tabs stays while they change.
        let frame = view.pour.frame();
        self.on_sheet(&view.sheet, |t, brush| self.draw_body(t, brush, &body, || {
            t.SetTransform(&Matrix3x2::translation(ox, oy));
            self.arriving(t, (frame, 0.0), || {
            // The sidebar.
            self.ink(0xFFFFFF, 1.0);
            self.gfx.text(t, "Settings", &fonts.title, rect(y(PAD + 8.0), y(PAD), y(SIDEBAR), y(PAD + 28.0)), brush);
            let tab_top = |i: f32| TOP + i * (TAB_H + TAB_GAP);
            let lit = tab_top(view.tab_at.value / 100.0);
            self.ink(0xFFFFFF, 0.14);
            self.round_box(t, brush, rect(y(PAD - 4.0), y(lit), y(SIDEBAR - 6.0), y(lit + TAB_H)), 11.0);
            for (i, (tab, name, icon)) in tabs.iter().enumerate() {
                let r = rect(y(PAD - 4.0), y(tab_top(i as f32)), y(SIDEBAR - 6.0), y(tab_top(i as f32) + TAB_H));
                let on = *tab == view.tab || view.hover == Some(Spot::Tab(*tab));
                self.ink(0xFFFFFF, if on { 1.0 } else { 0.6 });
                self.gfx.icon(t, *icon, y(PAD + 14.0), (r.top + r.bottom) / 2.0, y(14.0), brush);
                self.gfx.text(t, name, &fonts.pill, rect(y(PAD + 32.0), r.top, r.right, r.bottom), brush);
                spots.push((r, Spot::Tab(*tab)));
            }
            self.ink(0xFFFFFF, 0.1);
            t.FillRectangle(&rect(y(SIDEBAR), y(PAD), y(SIDEBAR) + s, y(H - PAD)), brush);

            // The tab, and the button that closes it all.
            self.ink(0xFFFFFF, 1.0);
            self.gfx.text(t, tabs[at_tab].1, &fonts.title, rect(y(left), y(PAD), y(right - 40.0), y(PAD + 28.0)), brush);
            let close = rect(y(right - 28.0), y(PAD), y(right), y(PAD + 28.0));
            let hot = view.hover == Some(Spot::Close);
            self.ink(if hot { DAY_RED } else { 0xFFFFFF }, if hot { 0.95 } else { 0.1 });
            self.round_box(t, brush, close, 14.0);
            self.ink(0xFFFFFF, 0.95);
            self.gfx.icon(t, Icon::Close, (close.left + close.right) / 2.0, (close.top + close.bottom) / 2.0, y(10.0), brush);
            spots.push((close, Spot::Close));
            });

            // One row after another comes in from a little lower.
            let enter = |i: usize| view.pour.row(i).0;
            let lower = |i: usize| view.pour.row(i).1;
            let row_box = |top: f32| rect(y(left), y(top), y(right), y(top + ROW));
            let paper = |top: f32, a: f32| {
                self.ink(0xFFFFFF, 0.06 * a);
                self.round_box(t, brush, row_box(top), 12.0);
            };
            let words = |name: &str, note: &str, x: f32, top: f32, a: f32| {
                self.ink(0xFFFFFF, 0.95 * a);
                self.gfx.text(t, name, &fonts.pill, rect(y(x), y(top + 5.0), y(right - CONTROL_W), y(top + 25.0)), brush);
                self.ink(0xFFFFFF, 0.45 * a);
                self.gfx.text(t, note, &fonts.time, rect(y(x), y(top + 23.0), y(right - 60.0), y(top + 41.0)), brush);
            };
            // The rows, cut off where the title is and at the end.
            let ends = (TOP - 4.0, H - 6.0);
            let above = spots.len();
            t.PushAxisAlignedClip(&rect(y(SIDEBAR + 2.0), y(ends.0), y(W), y(ends.1)), D2D1_ANTIALIAS_MODE_ALIASED);
            if far > 0.0 {
                let (all, seen) = (ends.1 - ends.0 - 8.0, (H - TOP) / (H - TOP + far));
                let from = ends.0 + 4.0 + all * (1.0 - seen) * (down / far).clamp(0.0, 1.0);
                self.ink(0xFFFFFF, 0.2 * frame);
                self.round_box(t, brush, rect(y(W - 9.0), y(from), y(W - 6.0), y(from + all * seen)), 1.5);
            }
            for (i, row) in rows.iter().enumerate() {
                let a = enter(i);
                let still = row_top(i) - down;
                let top = still + lower(i);
                if still > H || still + ROW < 0.0 {
                    continue;
                }
                paper(top, a);
                if i == 0 || row_top(i - 1) - down + ROW < 0.0 {
                    self.draw_lit(t, brush, &view.glide, 12.0);
                }
                words(&row.name, &row.note, left + 14.0, top, a);
                let control = rect(y(right - 12.0 - CONTROL_W), y(top + (ROW - CONTROL_H) / 2.0), y(right - 12.0), y(top + (ROW + CONTROL_H) / 2.0));
                match &row.control {
                    Control::Switch(_, action) => {
                        sheet::switch(t, &self.brush, s, right - 12.0, top + ROW / 2.0, row_at(&row.name) / 100.0, a);
                        spots.push((row_box(still), Spot::Do(action.clone())));
                    }
                    Control::Pills(names, chosen, choose) => {
                        self.ink(0xFFFFFF, 0.08 * a);
                        self.round_box(t, brush, control, 9.0);
                        let wide = (control.right - control.left) / names.len() as f32;
                        let pill = |k: f32| rect(control.left + k * wide + y(2.0), control.top + y(2.0), control.left + (k + 1.0) * wide - y(2.0), control.bottom - y(2.0));
                        self.ink(0xFFFFFF, 0.22 * a);
                        self.round_box(t, brush, pill(row_at(&row.name) / 100.0), 7.0);
                        for (n, name) in names.iter().enumerate() {
                            let spot = Spot::Do(choose(n));
                            let on = n == *chosen || view.hover.as_ref() == Some(&spot);
                            self.ink(0xFFFFFF, a * if on { 1.0 } else { 0.6 });
                            self.gfx.text(t, name, &fonts.small_center, pill(n as f32), brush);
                            if n != *chosen {
                                spots.push((pill(n as f32), spot));
                            }
                        }
                    }
                    Control::Steps(value, steps) => {
                        self.ink(0xFFFFFF, 0.08 * a);
                        self.round_box(t, brush, control, 9.0);
                        self.ink(0xFFFFFF, 0.95 * a);
                        self.gfx.text(t, value, &fonts.ring_value, control, brush);
                        let ends = [rect(control.left, control.top, control.left + y(30.0), control.bottom), rect(control.right - y(30.0), control.top, control.right, control.bottom)];
                        for ((r, step), icon) in ends.into_iter().zip(steps).zip([Icon::ChevronLeft, Icon::ChevronRight]) {
                            let spot = step.clone().map(Spot::Do);
                            if spot.is_some() && view.hover == spot {
                                self.ink(0xFFFFFF, 0.2 * a);
                                self.round_box(t, brush, r, 9.0);
                            }
                            self.ink(0xFFFFFF, a * if spot.is_some() { 0.95 } else { 0.25 });
                            self.gfx.icon(t, icon, (r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0, y(12.0), brush);
                            spots.extend(spot.map(|spot| (r, spot)));
                        }
                    }
                    Control::Text(value, hint, action) => {
                        let spot = Spot::Do(action.clone());
                        let typed = view.typed.as_ref().filter(|t| t.0 == *action);
                        self.ink(0xFFFFFF, a * if typed.is_some() || view.hover.as_ref() == Some(&spot) { 0.16 } else { 0.08 });
                        self.round_box(t, brush, control, 9.0);
                        if let Some((_, field)) = typed {
                            self.brush.SetColor(&self.accent_now());
                            self.brush.SetOpacity(a);
                            let radius = 9.0 * s;
                            t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: control, radiusX: radius, radiusY: radius }, brush, 1.5 * s, None);
                            self.draw_box(t, brush, rect(control.left + 12.0 * s, control.top, control.right - 12.0 * s, control.bottom), field, hint, Some(true), a);
                        } else {
                            self.ink(0xFFFFFF, a * if value.is_empty() { 0.45 } else { 0.95 });
                            self.gfx.text(t, if value.is_empty() { hint } else { value }, &fonts.ring_value, control, brush);
                        }
                        spots.push((control, spot));
                    }
                    Control::Slider(what, at, most, says) => {
                        let (l, r) = (control.left + y(10.0), control.right - y(52.0));
                        let (mid, on) = ((control.top + control.bottom) / 2.0, view.slid.is_some_and(|s| s.0 == *what) || view.hover == Some(Spot::Slide(*what)));
                        let x = l + (r - l) * *at as f32 / *most as f32;
                        self.ink(0xFFFFFF, 0.14 * a);
                        self.round_box(t, brush, rect(l, mid - y(2.5), r, mid + y(2.5)), 2.5);
                        self.ink(0xFFFFFF, 0.95 * a);
                        self.round_box(t, brush, rect(l, mid - y(2.5), x, mid + y(2.5)), 2.5);
                        let knob = y(if on { 8.5 } else { 7.5 });
                        t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: mid }, radiusX: knob, radiusY: knob }, brush);
                        self.gfx.text(t, says, &fonts.time_right, rect(r + y(8.0), mid - y(10.0), control.right, mid + y(10.0)), brush);
                        spots.push((rect(l - y(9.0), control.top, r + y(9.0), control.bottom), Spot::Slide(*what)));
                    }
                    Control::Button(None, _) => {}
                    Control::Tag(word, colour) => {
                        self.ink(*colour, 0.95 * a);
                        self.gfx.text(t, word, &fonts.time_right, rect(control.left, control.top, control.right - y(4.0), control.bottom), brush);
                    }
                    Control::Button(Some(label), action) => {
                        let r = rect(control.right - y(150.0), control.top, control.right, control.bottom);
                        let spot = Spot::Do(action.clone());
                        let hot = view.hover.as_ref() == Some(&spot);
                        let quit = hot && *action == Action::Quit;
                        self.ink(if quit { DAY_RED } else { 0xFFFFFF }, a * if quit { 0.95 } else if hot { 0.24 } else { 0.12 });
                        self.round_box(t, brush, r, 14.0);
                        self.ink(0xFFFFFF, 0.95 * a);
                        self.gfx.text(t, label, &fonts.ring_value, r, brush);
                        spots.push((r, spot));
                    }
                }
            }

            t.PopAxisAlignedClip();
            // Only what can be seen of them can be clicked.
            let (first, last) = (y(ends.0), y(ends.1));
            for (r, _) in &mut spots[above..] {
                (r.top, r.bottom) = (r.top.max(first), r.bottom.min(last));
            }
            spots.retain(|(r, _)| r.bottom > r.top);

            if view.tab == Tab::Tiles && self.prefs.has(Part::Tiles) {
                let own = &self.prefs.own_tiles;
                let top = row_top(rows.len()) + 8.0;
                self.arriving(t, view.pour.row(2), || {
                    words("Your own layouts", "Click a part to split it. Drag a line to move it, or right over a part to take that away", left + 2.0, top - 6.0, 1.0);
                });
                let parts = |zones: &[tiles::Zone], b: &D2D_RECT_F, space: f32, round: f32, a: &dyn Fn(usize) -> f32| for (i, z) in zones.iter().enumerate() {
                    self.ink(0xFFFFFF, a(i));
                    self.round_box(t, brush, tiles::part_box(b, z, y(space)), round);
                };
                const SLOT: (f32, f32) = (112.0, 63.0);
                for i in 0..(own.len() + 1).min(tiles::MOST_OWN) {
                    let at = top + 48.0 + i as f32 * (SLOT.1 + GAP + 4.0);
                    let b = rect(y(left), y(at), y(left + SLOT.0), y(at + SLOT.1));
                    let hot = view.hover == Some(Spot::Own(i));
                    self.arriving(t, view.pour.row(3 + i), || match own.get(i) {
                        Some(zones) => parts(zones, &b, 3.0, 5.0, &|_| if i == view.own { 0.5 } else if hot { 0.28 } else { 0.16 }),
                        None => {
                            self.ink(0xFFFFFF, if hot { 0.16 } else { 0.07 });
                            self.round_box(t, brush, b, 9.0);
                            self.ink(0xFFFFFF, if hot { 1.0 } else { 0.6 });
                            self.gfx.icon(t, Icon::Plus, (b.left + b.right) / 2.0, (b.top + b.bottom) / 2.0, y(13.0), brush);
                        }
                    });
                    spots.push((b, Spot::Own(i)));
                }
                if let Some(zones) = own.get(view.own) {
                    let room = right - left - SLOT.0 - 16.0;
                    let (w, h) = if room / view.wide > 270.0 { (270.0 * view.wide, 270.0) } else { (room, room / view.wide) };
                    let (x, at) = (right - (room + w) / 2.0, top + 48.0);
                    let b = rect(y(x), y(at), y(x + w), y(at + h));
                    let held = view.edge.as_ref().map(|e| tiles::Line { at: e.2, ..e.0 });
                    let lit = held.or(match view.hover { Some(Spot::Edge(l)) => Some(l), _ => None });
                    self.arriving(t, view.pour.row(4), || {
                        parts(zones, &b, 6.0, 8.0, &|i| if view.hover == Some(Spot::Part(i)) { 0.22 } else { 0.12 });
                        if let Some(l) = lit {
                            let on = |v: u16, from: f32, to: f32| from + (to - from) * v as f32 / 1000.0;
                            let r = if l.upright { rect(on(l.at, b.left, b.right) - y(1.5), on(l.from, b.top, b.bottom) + y(6.0), on(l.at, b.left, b.right) + y(1.5), on(l.to, b.top, b.bottom) - y(6.0)) } else { rect(on(l.from, b.left, b.right) + y(6.0), on(l.at, b.top, b.bottom) - y(1.5), on(l.to, b.left, b.right) - y(6.0), on(l.at, b.top, b.bottom) + y(1.5)) };
                            self.ink(0xFFFFFF, 0.95);
                            self.round_box(t, brush, r, 1.5);
                        }
                    });
                    // Lines first: they're over the parts.
                    for z in zones {
                        let mid = |a: u16, b: u16| (a as f32 + b as f32) / 2.0;
                        for (p, upright) in [((z[2] as f32, mid(z[1], z[3])), true), ((mid(z[0], z[2]), z[3] as f32), false)] {
                            let Some(l) = tiles::line_at(zones, p, (1.0, 1.0)).filter(|l| l.upright == upright) else { continue };
                            let c = tiles::part_box(&b, z, 0.0);
                            let r = if upright { rect(c.right - y(7.0), c.top, c.right + y(7.0), c.bottom) } else { rect(c.left, c.bottom - y(7.0), c.right, c.bottom + y(7.0)) };
                            spots.push((r, Spot::Edge(l)));
                        }
                    }
                    spots.extend(zones.iter().enumerate().map(|(i, z)| (tiles::part_box(&b, z, 0.0), Spot::Part(i))));
                    view.canvas = rect(b.left + ox, b.top + oy, b.right + ox, b.bottom + oy);
                    for (i, (label, spot)) in [("Start again", Spot::Fresh), ("Remove", Spot::Gone)].into_iter().enumerate() {
                        let end = right - (1 - i) as f32 * 124.0;
                        let r = rect(y(end - 116.0), y(at + h + 10.0), y(end), y(at + h + 10.0 + CONTROL_H));
                        let hot = view.hover.as_ref() == Some(&spot);
                        self.arriving(t, view.pour.row(5), || {
                            self.ink(0xFFFFFF, if hot { 0.24 } else { 0.12 });
                            self.round_box(t, brush, r, 14.0);
                            self.ink(0xFFFFFF, 0.95);
                            self.gfx.text(t, label, &fonts.ring_value, r, brush);
                        });
                        spots.push((r, spot));
                    }
                }
            }
            if view.tab == Tab::Pages {
                // The one being moved is drawn last, over the others.
                let held = view.moved.map(|m| m.0 + 1);
                let mut drawn: Vec<usize> = (0..order.len()).collect();
                drawn.sort_by_key(|i| Some(*i) == held);
                for i in drawn {
                    let (page, a) = (order[i], enter(i));
                    let name = settings::name(page);
                    let top = slide(&format!("at {name}")) + lower(i);
                    if held == Some(i) {
                        self.ink(0x2C2C2E, 1.0);
                        self.round_box(t, brush, rect(y(left - 4.0), y(top - 1.0), y(right + 4.0), y(top + PAGE_ROW + 1.0)), 13.0);
                    } else {
                        self.ink(0xFFFFFF, 0.06 * a);
                        self.round_box(t, brush, rect(y(left), y(top), y(right), y(top + PAGE_ROW)), 12.0);
                    }
                    let grip = Spot::Do(Action::TabGrip(i.wrapping_sub(1)));
                    if i > 0 {
                        self.ink(0xFFFFFF, a * if held == Some(i) || view.hover.as_ref() == Some(&grip) { 1.0 } else { 0.45 });
                        self.gfx.icon(t, Icon::Grip, y(left + 18.0), y(top + PAGE_ROW / 2.0), y(15.0), brush);
                    }
                    let note = match page {
                        Page::Home => "Always first",
                        Page::Music => "Shows while something is playing",
                        Page::Shelf => "Shows when it holds files",
                        Page::Claude | Page::Codex | Page::Copilot | Page::Antigravity => "Claude, and what else is on in Settings > AI",
                        Page::Clipboard => "Shows once you copy something",
                        Page::Timer => "Counts down on the closed notch too",
                        Page::Todo => "Tasks, with reminders for those with a time",
                        Page::Notes => "What's waiting in Windows' notification centre",
                        Page::Controls => "Volume, brightness, devices",
                        Page::Network => "Wi-Fi and Bluetooth",
                        Page::System => "CPU, RAM, GPU and drives",
                    };
                    words(if page == Page::Claude { "AI usage" } else { name }, note, left + 38.0, top, a * if self.prefs.hidden.contains(&page) { 0.5 } else { 1.0 });
                    sheet::switch(t, &self.brush, s, right - 12.0, top + PAGE_ROW / 2.0, slide(name) / 100.0, a * if page == Page::Home { 0.35 } else { 1.0 });
                    if i > 0 {
                        spots.push((rect(y(right - 64.0), y(page_top(i)), y(right), y(page_top(i) + PAGE_ROW)), Spot::Do(Action::TabToggle(page))));
                        spots.push((rect(y(left), y(page_top(i)), y(right - 64.0), y(page_top(i) + PAGE_ROW)), grip));
                    }
                }
            }
            t.SetTransform(&Matrix3x2::identity());
        }))?;
        // From the window's corner, not the panel's.
        for (r, _) in &mut spots {
            *r = rect(r.left + ox, r.top + oy, r.right + ox, r.bottom + oy);
        }
        view.spots = spots;
        view.sheet.show(Some(view.at), 1.0)
    }

    unsafe fn prefs_move(&mut self, at: Option<(f32, f32)>) {
        let s = self.dpi_scale;
        let Some(view) = &mut self.prefs_view else { return };
        if let Some((hx, hy)) = view.held {
            // Where the pointer was as this was said: a place in the window, which moves.
            let Some((x, y)) = at else { return };
            let to = (view.at.0 + x as i32 - hx, view.at.1 + y as i32 - hy);
            if to != view.at {
                view.at = to;
                glass::move_window(view.sheet.hwnd, to);
            }
            return;
        }
        if let (Some((line, before, _)), Some((x, py))) = (&view.edge, at) {
            let (line, c) = (*line, view.canvas);
            let to = if line.upright { (x - c.left) / (c.right - c.left) } else { (py - c.top) / (c.bottom - c.top) } * 1000.0;
            let (zones, now) = tiles::moved(before, &line, to);
            if let (Some(edge), Some(own)) = (&mut view.edge, self.prefs.own_tiles.get_mut(view.own)) {
                (edge.2, *own) = (now, zones);
            }
            return self.prefs_changed();
        }
        if let (Some((what, ends)), Some((x, _))) = (view.slid, at) {
            return self.slider_to(what, slid_to(x, ends, most_of(what)));
        }
        if let (Some((from, grab)), Some((_, py))) = (view.moved, at) {
            let count = self.prefs.order.len();
            let top = (py / s - MARGIN - grab).clamp(page_top(1) - 6.0, page_top(count) + 6.0);
            if (top - page_top(from + 1)).abs() > 4.0 {
                view.pressed = None; // dragged, so it's no click
            }
            let to = place_of(top, count);
            if let Some(page) = self.prefs.order.get(from) {
                view.slides.insert(format!("at {}", settings::name(*page)), Spring::new(top));
            }
            if to != from {
                self.prefs.reorder(from, to);
                view.moved = Some((to, grab));
            }
            return self.prefs_changed();
        }
        let found = at.and_then(|(x, y)| view.spots.iter().find(|(r, _)| contains(r, x, y)).cloned());
        let to = found.as_ref().map(|f| f.1.clone());
        if to == view.hover {
            return;
        }
        // The highlight goes behind whole rows with a switch.
        let row = found.filter(|(r, s)| matches!(s, Spot::Do(_)) && r.right - r.left > (W - SIDEBAR - 2.0 * PAD - 2.0) * self.dpi_scale).map(|f| f.0);
        view.glide.to(row.map(|r| rect(r.left - MARGIN * s, r.top - MARGIN * s, r.right - MARGIN * s, r.bottom - MARGIN * s)));
        view.hover = to;
        self.prefs_changed();
    }

    unsafe fn prefs_down(&mut self, x: f32, y: f32) {
        self.prefs_move(Some((x, y)));
        let s = self.dpi_scale;
        let Some(view) = &mut self.prefs_view else { return };
        view.pressed = view.hover.clone();
        view.glide.press(true);
        match view.hover {
            Some(Spot::Do(Action::TabGrip(i))) => {
                view.moved = Some((i, y / s - MARGIN - page_top(i + 1)));
                SetCapture(view.sheet.hwnd);
            }
            Some(Spot::Slide(what)) => {
                let of = 9.0 * s;
                view.slid = view.spots.iter().find(|p| p.1 == Spot::Slide(what)).map(|(r, _)| (what, (r.left + of, r.right - of)));
                SetCapture(view.sheet.hwnd);
                self.prefs_move(Some((x, y)));
            }
            Some(Spot::Edge(line)) => {
                view.edge = self.prefs.own_tiles.get(view.own).map(|zones| (line, zones.clone(), line.at));
                SetCapture(view.sheet.hwnd);
                self.prefs_changed();
            }
            // By any place that does nothing else.
            None => {
                view.held = Some((x as i32, y as i32));
                SetCapture(view.sheet.hwnd);
            }
            _ => {}
        }
        if self.prefs_view.as_ref().is_some_and(|v| v.typed.as_ref().is_some_and(|t| v.hover != Some(Spot::Do(t.0.clone())))) {
            self.end_typed(true);
        }
    }

    unsafe fn prefs_up(&mut self, x: f32, y: f32) {
        let Some(view) = &mut self.prefs_view else { return };
        view.glide.press(false);
        if view.held.take().is_some() {
            let _ = ReleaseCapture();
            return;
        }
        if let Some((line, _, at)) = view.edge.take() {
            let _ = ReleaseCapture();
            view.pressed = None;
            if let Some(own) = self.prefs.own_tiles.get_mut(view.own) {
                *own = tiles::tidy(own, &line, at);
            }
            self.prefs.save();
            return self.prefs_changed();
        }
        let clicked_row = view.moved.filter(|_| view.pressed.take().is_some()).and_then(|m| self.prefs.order.get(m.0).copied());
        if view.moved.take().is_some() | view.slid.take().is_some() {
            let _ = ReleaseCapture();
            if let Some(page) = clicked_row {
                self.act(Action::TabToggle(page), x); // not dragged anywhere: all of the row is its switch
            }
            self.prefs.save();
            return self.prefs_changed();
        }
        self.prefs_move(Some((x, y)));
        let Some(view) = self.prefs_view.as_mut().filter(|v| !v.pour.closing()) else { return };
        match clicked(view.pressed.take(), &view.hover) {
            Some(Spot::Tab(tab)) if tab != view.tab => {
                view.tab = tab;
                view.scroll = Spring::new(0.0);
                view.pour.again();
                view.glide.to(None);
            }
            Some(Spot::Close) => return self.close_prefs(true),
            Some(Spot::Do(action @ (Action::DelayBox | Action::CityBox))) => {
                view.typed.get_or_insert_with(|| (action, Default::default()));
            }
            Some(Spot::Do(action)) => self.act(action, x),
            Some(spot @ (Spot::Own(_) | Spot::Part(_) | Spot::Fresh | Spot::Gone)) => {
                let (own, wide) = (&mut self.prefs.own_tiles, view.wide);
                match spot {
                    Spot::Own(i) => {
                        if i >= own.len() {
                            own.push(vec![tiles::ALL]);
                        }
                        view.own = i;
                    }
                    Spot::Part(i) => own[view.own] = tiles::split(&own[view.own], i, wide),
                    Spot::Fresh => own[view.own] = vec![tiles::ALL],
                    _ => {
                        own.remove(view.own);
                        view.own = view.own.min(own.len().saturating_sub(1));
                    }
                }
                self.prefs.save();
            }
            _ => {}
        }
        self.prefs_changed();
    }

    /// A slider was dragged there.
    unsafe fn slider_to(&mut self, what: Slide, to: u32) {
        let usual = self.desk.as_ref().map_or(0, |_| onepiece::USUAL as u32);
        let (h, len) = (self.prefs.dock_h, self.prefs.dock_len);
        match what {
            Slide::Clear => return self.set_clear(to),
            Slide::TileGap => {
                self.prefs.tile_gap = to;
                return self.prefs_changed();
            }
            // As tall as the taskbar is the usual, and stays so if that changes.
            Slide::DockHeight => self.prefs.dock_h = Some(onepiece::HEIGHTS.start() + to).filter(|h| *h != usual).unwrap_or(0),
            Slide::DockLength => self.prefs.dock_len = if to == 0 { 0 } else { onepiece::LENGTHS.start() + to - 1 },
        }
        if (h, len) != (self.prefs.dock_h, self.prefs.dock_len) {
            self.dock_changed();
            self.watch_windows(); // the strip is as tall as the dock
            self.prefs_changed();
        }
    }

    /// The transparency, as it's dragged: all that's glass is drawn in it at once.
    unsafe fn set_clear(&mut self, to: u32) {
        if self.prefs.clear != to {
            self.prefs.clear = to;
            self.follow_looks();
            let _ = (self.draw_menu(), self.draw_start());
        }
    }

    unsafe fn prefs_wheel(&mut self, delta: i32) {
        let Some(tab) = self.prefs_view.as_ref().map(|v| v.tab) else { return };
        let far = most(self.prefs_rows(tab).len());
        let Some(view) = self.prefs_view.as_mut().filter(|_| far > 0.0) else { return };
        view.scroll.set_target((view.scroll.target - delta as f32 / 120.0 * (ROW + GAP)).clamp(0.0, far), MOVE);
        // The rows move under a pointer that doesn't.
        view.glide.to(None);
        view.hover = None;
        self.start_animation();
    }

    /// Settings: a part of ours goes on or off.
    pub(crate) unsafe fn switch_part(&mut self, part: Part) {
        if part == Part::Awake && self.awake {
            self.on_quick(&Action::Awake); // it wouldn't be there to be ended
        }
        self.prefs.toggle_part(part);
        self.prefs.save();
        match part {
            Part::Notes => self.update_banner(),
            Part::Colours => self.update_theme(),
            Part::Shadow => {
                self.follow_shadows();
                let _ = (self.draw_menu(), self.draw_start());
            }
            Part::Mixer => self.mixer = false,
            Part::Layouts => self.layouts_open = false,
            Part::Mirror if self.mirror.is_some() => self.toggle_mirror(),
            Part::Calendar => (self.cal, self.cal_day) = (None, None),
            Part::Bar | Part::Dock | Part::Start | Part::Strips => self.update_parts(),
            Part::Tiles => self.update_tiles(),
            Part::Updates if self.prefs.has(part) => update::seek(self.hwnd),
            _ => {}
        }
        self.update_ticker();
        self.set_expanded(self.hovered);
        self.follow_looks();
    }

    /// Done typing: keep the hover delay if it's a number, look for the city.
    unsafe fn end_typed(&mut self, keep: bool) {
        let Some((what, field)) = self.prefs_view.as_mut().and_then(|v| v.typed.take()) else { return };
        if keep && what == Action::CityBox {
            // Nothing typed: it stays as it was. Clicked by mistake, most likely.
            if !field.blank() {
                self.find_city(&field.text);
            }
        } else if let Some(ms) = settings::parse_delay(&field.text).filter(|_| keep) {
            self.prefs.hover_ms = ms;
            self.prefs.save();
        }
        self.prefs_changed();
    }

    unsafe fn prefs_type(&mut self, c: u32) {
        let hwnd = self.hwnd;
        let Some((what, field)) = self.prefs_view.as_mut().and_then(|v| v.typed.as_mut()) else {
            if c == 0x1B {
                self.close_prefs(true);
            }
            return;
        };
        let was = field.clone();
        match field.key(c, || clip::clipboard_text(hwnd)) {
            field::Typed::Enter => return self.end_typed(true),
            field::Typed::Escape => return self.end_typed(false),
            _ => {}
        }
        // The delay is a short number; a city's name isn't that long either.
        let number = |t: &str| t.len() <= 5 && t.chars().all(|c| c == '.' || c.is_ascii_digit());
        if *what == Action::DelayBox && !number(&field.text) || field.text.chars().count() > 80 {
            *field = was;
        }
        self.prefs_changed();
    }
}

/// Do other windows lie over most of it?
unsafe fn covered(hwnd: HWND) -> bool {
    let mut r = RECT::default();
    if GetWindowRect(hwnd, &mut r).is_err() {
        return false;
    }
    let at = |i: i32, of: i32| of * (i * 2 + 1) / 8;
    let seen = (0..16).filter(|i| {
        let p = POINT { x: r.left + at(i % 4, r.right - r.left), y: r.top + at(i / 4, r.bottom - r.top) };
        GetAncestor(WindowFromPoint(p), GA_ROOT) == hwnd
    });
    seen.count() < 8
}

extern "system" fn prefs_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let (x, y) = window::mouse_pos(lparam);
        match msg {
            WM_MOUSEMOVE => {
                dock_view::watch_leave(hwnd);
                window::with_app(|app| app.prefs_move(Some((x, y))));
            }
            WM_MOUSELEAVE => {
                window::with_app(|app| app.prefs_move(None));
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                window::with_app(|app| app.prefs_down(x, y));
            }
            WM_LBUTTONUP => {
                window::with_app(|app| app.prefs_up(x, y));
            }
            WM_MOUSEWHEEL => {
                window::with_app(|app| app.prefs_wheel((wparam.0 >> 16) as u16 as i16 as i32));
            }
            WM_CHAR => {
                window::with_app(|app| app.prefs_type(wparam.0 as u32));
            }
            WM_CLOSE => {
                window::with_app(|app| app.close_prefs(true));
            }
            // A window among others goes up and down between them, and its glass with it: all that's dark
            // here is in that.
            WM_WINDOWPOSCHANGED => {
                if !(*(lparam.0 as *const WINDOWPOS)).flags.contains(SWP_NOZORDER) {
                    glass::below(hwnd);
                }
                return DefWindowProcW(hwnd, msg, wparam, lparam);
            }
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
#[path = "tests/prefs_view.rs"]
mod tests;
