//! Settings, in a window of its own that takes shape in the middle of the screen, like Start.
//! The gear in the top bar opens it (in the notch while there's no bar, and in the tray icon's
//! menu). It stays open until it's closed, can be dragged about, and other windows may cover it.
//! What its controls do is in input.rs, as for the notch's own buttons. Classic keeps its card
//! in the notch (settings_card.rs).

use super::*;
use settings::BAR_ITEMS;
use sheet::{Glide, Sheet};
use look::{ENTER_S, STAGGER_S};
use spring::{APPEAR, MOVE, VANISH};
use std::collections::HashMap;

const W: f32 = 760.0;
const H: f32 = 560.0;
const SIDEBAR: f32 = 196.0;
const PAD: f32 = 18.0;
const RADIUS: f32 = 24.0;
const TOP: f32 = 64.0;
const ROW: f32 = 46.0;
const GAP: f32 = 6.0;
const CONTROL_W: f32 = 230.0;
const CONTROL_H: f32 = 28.0;
const TAB_H: f32 = 38.0;
/// Around it, for the moment it's a little larger than itself.
const MARGIN: f32 = 20.0;
const SMALL: f32 = 0.6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    General,
    Motion,
    Pages,
    Bar,
    Dock,
    About,
}

const TABS: [(Tab, &str, Icon); 6] = [
    (Tab::General, "General", Icon::Gear),
    (Tab::Motion, "Motion", Icon::Play),
    (Tab::Pages, "Pages", Icon::Clip),
    (Tab::Bar, "Top bar", Icon::ChevronDown),
    (Tab::Dock, "Dock", Icon::Apps),
    (Tab::About, "About", Icon::Info),
];

/// What a place in the window does.
#[derive(Clone, PartialEq)]
enum Spot {
    Tab(Tab),
    Close,
    Do(Action),
}

/// A row's control.
enum Control {
    Switch(bool, Action),
    /// The choices, the chosen one, and what choosing does.
    Pills(Vec<&'static str>, usize, fn(usize) -> Action),
    /// ‹ value ›
    Steps(String, [Option<Action>; 2]),
    /// The hover delay, typed.
    Delay,
}

struct Row {
    name: String,
    note: std::borrow::Cow<'static, str>,
    control: Control,
}

pub(crate) struct PrefsView {
    pub(crate) sheet: Sheet,
    at: (i32, i32),
    open: Spring,
    closing: bool,
    /// Since the tab was opened, s.
    age: f32,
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
    /// The hover delay as it's typed.
    typed: Option<String>,
}

fn tabs(redesigned: bool) -> Vec<(Tab, &'static str, Icon)> {
    TABS.into_iter().filter(|t| redesigned || !matches!(t.0, Tab::Bar | Tab::Dock)).collect()
}

/// What a click does: it has to end where it began.
fn clicked(pressed: Option<Spot>, over: &Option<Spot>) -> Option<Spot> {
    pressed.filter(|p| over.as_ref() == Some(p))
}

fn row_top(i: usize) -> f32 {
    TOP + i as f32 * (ROW + GAP)
}

/// The place in the order a page is over, `top` being its row's. Home is always first.
fn place_of(top: f32, count: usize) -> usize {
    ((top - row_top(1) + (ROW + GAP) / 2.0) / (ROW + GAP)).floor().clamp(0.0, count.max(1) as f32 - 1.0) as usize
}

impl App {
    /// The gear: open Settings, bring it to the front, or close it if it's there already.
    pub(crate) unsafe fn toggle_prefs(&mut self) {
        if let Some(view) = self.prefs_view.as_ref().filter(|v| !v.closing) {
            if GetForegroundWindow() == view.sheet.hwnd {
                return self.close_prefs(true);
            }
            keys::nudge();
            let _ = SetForegroundWindow(view.sheet.hwnd);
            return;
        }
        self.close_menu(false);
        self.close_start(false);
        self.startup = startup::enabled();
        self.first = startup::first();
        self.follow_mods();
        let Ok(view) = self.new_prefs() else { return };
        let hwnd = view.sheet.hwnd;
        self.prefs_view = Some(view);
        let _ = self.draw_prefs();
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        keys::nudge();
        let _ = SetForegroundWindow(hwnd);
        self.start_animation();
    }

    unsafe fn new_prefs(&self) -> Result<PrefsView> {
        let s = self.dpi_scale;
        let mut sheet = Sheet::new(w!("OpenNotchSettings"), prefs_proc, WINDOW_EX_STYLE(0))?;
        // A window among others, not always on top.
        SetWindowPos(sheet.hwnd, Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE)?;
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY), &mut info);
        let m = info.rcMonitor;
        let size = (((W + 2.0 * MARGIN) * s) as i32, ((H + 2.0 * MARGIN) * s) as i32);
        sheet.fit(size)?;
        let mut open = Spring::new(0.0);
        open.set_target(100.0, APPEAR);
        Ok(PrefsView {
            sheet,
            at: ((m.left + m.right - size.0) / 2, (m.top + m.bottom - size.1) / 2),
            open,
            closing: false,
            age: 0.0,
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
            typed: None,
        })
    }

    pub(crate) unsafe fn close_prefs(&mut self, back: bool) {
        self.end_typed(true);
        let Some(view) = self.prefs_view.as_mut().filter(|v| !v.closing) else { return };
        view.closing = true;
        view.open.set_target(0.0, VANISH);
        if back && !view.front.is_invalid() && IsWindowVisible(view.front).as_bool() && !IsIconic(view.front).as_bool() {
            let _ = SetForegroundWindow(view.front);
        }
        self.start_animation();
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
        let entered = ENTER_S + STAGGER_S * 12.0;
        let still = view.open.is_settled() && view.tab_at.is_settled() && view.age > entered && view.slides.values().all(Spring::is_settled);
        if still && !gliding && !view.closing {
            return false;
        }
        view.age += dt;
        view.open.step(dt);
        view.tab_at.step(dt);
        view.slides.values_mut().for_each(|s| s.step(dt));
        if view.closing && (view.open.is_settled() || view.open.value < 2.0) {
            self.prefs_view = None;
            self.check_covered();
            return false;
        }
        let _ = self.draw_prefs();
        true
    }

    /// The rows of a tab. Pages and About are drawn by themselves.
    fn prefs_rows(&self, tab: Tab) -> Vec<Row> {
        let switch = |name: &str, note: &'static str, on, action| Row { name: name.to_string(), note: note.into(), control: Control::Switch(on, action) };
        let p = &self.prefs;
        match tab {
            Tab::General => {
                let mut rows: Vec<Row> = self.general_rows().into_iter().map(|(action, name, note, on)| switch(name, note, on, action)).collect();
                let edge = EDGES.iter().position(|(_, e, _)| *e == p.edge).unwrap_or(0);
                rows.push(Row { name: "Paused music".into(), note: "Back to the clock after".into(), control: Control::Pills(settings::PAUSED_HIDE.map(|(name, _)| name).to_vec(), p.paused_hide, Action::PausedHide) });
                rows.push(Row { name: "Position".into(), note: "The screen edge the notch is on".into(), control: Control::Pills(EDGES.map(|(name, ..)| name).to_vec(), edge, Action::Edge) });
                rows
            }
            Tab::Motion => {
                let speed = |by: i32| (0..settings::SPEEDS.len() as i32).contains(&(p.speed as i32 + by)).then_some(Action::Speed((p.speed as i32 + by) as usize));
                vec![
                    Row { name: "Animation speed".into(), note: "How fast everything moves".into(), control: Control::Steps(settings::SPEEDS[p.speed].0.to_string(), [speed(-1), speed(1)]) },
                    Row { name: "Hover delay".into(), note: "0.15 to 1.5 seconds, before the notch opens".into(), control: Control::Delay },
                    Row { name: "Open on".into(), note: "What opens the notch".into(), control: Control::Pills(settings::OPEN_MODES.to_vec(), p.open_mode, Action::OpenMode) },
                    Row { name: "Look".into(), note: "New and animated, or the original".into(), control: Control::Pills(settings::LOOKS.to_vec(), p.classic as usize, Action::Look) },
                    Row { name: "Lyrics timing".into(), note: format!("For {}, by ear", self.nudge_app()).into(), control: Control::Steps(settings::nudge_text(p.nudge_for(self.nudge_app())), [Some(Action::LyricsNudge(-1)), Some(Action::LyricsNudge(1))]) },
                    {
                        let (title, now, steps) = self.song_nudge();
                        Row { name: "This song's lyrics".into(), note: title.into(), control: Control::Steps(now, steps) }
                    },
                ]
            }
            Tab::Bar => std::iter::once(switch("Hide the top bar", "It comes out when the pointer reaches the top edge", p.bar_hides, Action::BarHides)).chain(BAR_ITEMS.iter().map(|(item, _, name, note)| switch(name, note, p.bar.contains(item), Action::InBar(*item)))).collect(),
            Tab::Dock => {
                let mut rows = vec![switch("Hide the dock", "It comes out when the pointer reaches the bottom edge", p.dock_hides, Action::DockHides)];
                if let Some(mods) = self.desk.as_ref().map(|d| &d.dock.mods).filter(|_| self.has_windhawk) {
                    let note = match mods.names[..] {
                        [] if p.windhawk => "The dock follows its taskbar mods; none is on",
                        [] => "Let the dock follow its taskbar mods",
                        [one] => one,
                        _ => "Several of its taskbar mods are in use",
                    };
                    rows.push(switch("Windhawk mods", note, p.windhawk, Action::Windhawk));
                }
                rows
            }
            Tab::Pages | Tab::About => Vec::new(),
        }
    }

    unsafe fn draw_prefs(&mut self) -> Result<()> {
        let Some(mut view) = self.prefs_view.take() else { return Ok(()) };
        let drawn = self.paint_prefs(&mut view);
        self.prefs_view = Some(view);
        drawn
    }

    unsafe fn paint_prefs(&self, view: &mut PrefsView) -> Result<()> {
        let s = self.dpi_scale;
        let fonts = &self.gfx.fonts;
        let y = |v: f32| v * s;
        let k = view.open.value / 100.0;
        let grow = SMALL + (1.0 - SMALL) * k;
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
            view.slides.entry(row.name.clone()).or_insert_with(|| Spring::new(to)).set_target(to, MOVE);
        }
        let order: Vec<Page> = std::iter::once(Page::Home).chain(self.prefs.order.iter().copied()).collect();
        for (i, page) in order.iter().enumerate() {
            let on = !self.prefs.hidden.contains(page) as u8 as f32 * 100.0;
            view.slides.entry(settings::name(*page).to_string()).or_insert_with(|| Spring::new(on)).set_target(on, MOVE);
            let place = view.slides.entry(format!("at {}", settings::name(*page))).or_insert_with(|| Spring::new(row_top(i)));
            if view.moved.is_none_or(|m| m.0 + 1 != i) {
                place.set_target(row_top(i), MOVE);
            }
        }
        let slide = |name: &str| view.slides.get(name).map_or(0.0, |v| v.value);
        let mut spots: Vec<(D2D_RECT_F, Spot)> = Vec::new();
        let (left, right) = (SIDEBAR + PAD, W - PAD);
        self.on_sheet(&view.sheet, |t, brush| {
            let mid = Vector2 { X: y(W / 2.0), Y: y(H / 2.0) };
            let whole = Matrix3x2 { M11: grow, M12: 0.0, M21: 0.0, M22: grow, M31: ox + mid.X * (1.0 - grow), M32: oy + mid.Y * (1.0 - grow) };
            t.SetTransform(&whole);
            self.draw_panel(t, brush, rect(0.0, 0.0, y(W), y(H)), RADIUS);

            // The sidebar.
            self.ink(0xFFFFFF, 1.0);
            self.gfx.text(t, "Settings", &fonts.title, rect(y(PAD + 8.0), y(PAD), y(SIDEBAR), y(PAD + 28.0)), brush);
            let tab_top = |i: f32| TOP + i * (TAB_H + 4.0);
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

            // One row after another comes in from a little lower.
            let enter = |i: usize| {
                let e = ((view.age - i as f32 * STAGGER_S) / ENTER_S).clamp(0.0, 1.0);
                1.0 - (1.0 - e).powi(3)
            };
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
            for (i, row) in rows.iter().enumerate() {
                let a = enter(i);
                let top = row_top(i) + (1.0 - a) * 14.0;
                paper(top, a);
                if i == 0 {
                    self.draw_lit(t, brush, &view.glide, 12.0);
                }
                words(&row.name, &row.note, left + 14.0, top, a);
                let control = rect(y(right - 12.0 - CONTROL_W), y(top + (ROW - CONTROL_H) / 2.0), y(right - 12.0), y(top + (ROW + CONTROL_H) / 2.0));
                match &row.control {
                    Control::Switch(_, action) => {
                        self.prefs_switch(t, brush, right - 12.0, top + ROW / 2.0, slide(&row.name) / 100.0, a);
                        spots.push((row_box(row_top(i)), Spot::Do(action.clone())));
                    }
                    Control::Pills(names, chosen, choose) => {
                        self.ink(0xFFFFFF, 0.08 * a);
                        self.round_box(t, brush, control, 9.0);
                        let wide = (control.right - control.left) / names.len() as f32;
                        let pill = |k: f32| rect(control.left + k * wide + y(2.0), control.top + y(2.0), control.left + (k + 1.0) * wide - y(2.0), control.bottom - y(2.0));
                        self.ink(0xFFFFFF, 0.22 * a);
                        self.round_box(t, brush, pill(slide(&row.name) / 100.0), 7.0);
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
                    Control::Delay => {
                        let spot = Spot::Do(Action::DelayBox);
                        let typing = view.typed.is_some();
                        self.ink(0xFFFFFF, a * if typing || view.hover.as_ref() == Some(&spot) { 0.16 } else { 0.08 });
                        self.round_box(t, brush, control, 9.0);
                        if typing {
                            self.brush.SetColor(&self.accent_now());
                            self.brush.SetOpacity(a);
                            let radius = 9.0 * s;
                            t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: control, radiusX: radius, radiusY: radius }, brush, 1.5 * s, None);
                        }
                        let number = view.typed.clone().unwrap_or_else(|| settings::delay_text(self.prefs.hover_ms));
                        self.ink(0xFFFFFF, 0.95 * a);
                        self.gfx.text(t, &format!("{number}{} s", if typing { "|" } else { "" }), &fonts.ring_value, control, brush);
                        spots.push((control, spot));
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
                    let top = slide(&format!("at {name}")) + (1.0 - a) * 14.0;
                    if held == Some(i) {
                        self.ink(0x2C2C2E, 1.0);
                        self.round_box(t, brush, rect(y(left - 4.0), y(top - 1.0), y(right + 4.0), y(top + ROW + 1.0)), 13.0);
                    } else {
                        paper(top, a);
                    }
                    let grip = Spot::Do(Action::TabGrip(i.wrapping_sub(1)));
                    if i > 0 {
                        self.ink(0xFFFFFF, a * if held == Some(i) || view.hover.as_ref() == Some(&grip) { 1.0 } else { 0.45 });
                        self.gfx.icon(t, Icon::Grip, y(left + 18.0), y(top + ROW / 2.0), y(15.0), brush);
                    }
                    let note = match page {
                        Page::Home => "Always first",
                        Page::Music => "Shows while something is playing",
                        Page::Shelf => "Shows when it holds files",
                        Page::Claude => "Shows when Claude Code is signed in",
                        Page::Clipboard => "Shows once you copy something",
                        Page::Controls => "Volume, brightness, devices",
                        Page::Network => "Wi-Fi and Bluetooth",
                        Page::System => "CPU, RAM, GPU and disk",
                    };
                    words(name, note, left + 38.0, top, a * if self.prefs.hidden.contains(&page) { 0.5 } else { 1.0 });
                    self.prefs_switch(t, brush, right - 12.0, top + ROW / 2.0, slide(name) / 100.0, a * if page == Page::Home { 0.35 } else { 1.0 });
                    if i > 0 {
                        spots.push((rect(y(right - 64.0), y(row_top(i)), y(right), y(row_top(i) + ROW)), Spot::Do(Action::TabToggle(page))));
                        spots.push((rect(y(left), y(row_top(i)), y(right - 64.0), y(row_top(i) + ROW)), grip));
                    }
                }
            }

            if view.tab == Tab::About {
                self.ink(0xFFFFFF, 0.95);
                self.gfx.text(t, "OpenNotch for Windows", &fonts.title, rect(y(left), y(TOP), y(right), y(TOP + 28.0)), brush);
                self.ink(0xFFFFFF, 0.5);
                self.gfx.text(t, &format!("Version {ABOUT_VERSION} · Made by {ABOUT_AUTHOR}"), &fonts.time, rect(y(left), y(TOP + 28.0), y(right), y(TOP + 48.0)), brush);
                let r = rect(y(left), y(TOP + 66.0), y(left + 150.0), y(TOP + 98.0));
                let spot = Spot::Do(Action::Quit);
                let hot = view.hover.as_ref() == Some(&spot);
                self.ink(if hot { DAY_RED } else { 0xFFFFFF }, if hot { 0.95 } else { 0.12 });
                self.round_box(t, brush, r, 16.0);
                self.ink(0xFFFFFF, 0.95);
                self.gfx.text(t, "Quit OpenNotch", &fonts.ring_value, r, brush);
                spots.push((r, spot));
            }
        })?;
        // From the window's corner, not the panel's.
        for (r, _) in &mut spots {
            *r = rect(r.left + ox, r.top + oy, r.right + ox, r.bottom + oy);
        }
        view.spots = spots;
        view.sheet.show(Some(view.at), (k * 1.4).min(1.0))
    }

    /// A switch ending at `x`; `k`: how far its knob has slid.
    unsafe fn prefs_switch(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, x: f32, cy: f32, k: f32, alpha: f32) {
        let s = self.dpi_scale;
        let k = k.clamp(0.0, 1.0);
        let track = rect((x - 40.0) * s, (cy - 12.0) * s, x * s, (cy + 12.0) * s);
        self.ink(look::mix(0x48484A, CAMERA_GREEN, k), alpha);
        self.round_box(t, brush, track, 12.0);
        // The knob stretches on its way.
        let (knob, wide) = (x - 28.0 + 16.0 * k, 9.5 + 12.0 * k * (1.0 - k));
        self.ink(0xFFFFFF, alpha);
        self.round_box(t, brush, rect((knob - wide) * s, (cy - 9.5) * s, (knob + wide) * s, (cy + 9.5) * s), 9.5);
    }

    unsafe fn prefs_move(&mut self, at: Option<(f32, f32)>) {
        let s = self.dpi_scale;
        let Some(view) = &mut self.prefs_view else { return };
        if let Some((hx, hy)) = view.held {
            let mut p = POINT::default();
            let _ = GetCursorPos(&mut p);
            view.at = (p.x - hx, p.y - hy);
            let _ = SetWindowPos(view.sheet.hwnd, None, view.at.0, view.at.1, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            return;
        }
        if let (Some((from, grab)), Some((_, py))) = (view.moved, at) {
            let count = self.prefs.order.len();
            let top = (py / s - MARGIN - grab).clamp(row_top(1) - 6.0, row_top(count) + 6.0);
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
        match view.hover {
            Some(Spot::Do(Action::TabGrip(i))) => {
                view.moved = Some((i, y / s - MARGIN - row_top(i + 1)));
                SetCapture(view.sheet.hwnd);
            }
            // By any place that does nothing else.
            None => {
                view.held = Some((x as i32, y as i32));
                SetCapture(view.sheet.hwnd);
            }
            _ => {}
        }
        if self.prefs_view.as_ref().is_some_and(|v| v.typed.is_some() && v.hover != Some(Spot::Do(Action::DelayBox))) {
            self.end_typed(true);
        }
    }

    unsafe fn prefs_up(&mut self, x: f32, y: f32) {
        let Some(view) = &mut self.prefs_view else { return };
        if view.held.take().is_some() {
            let _ = ReleaseCapture();
            return;
        }
        if view.moved.take().is_some() {
            let _ = ReleaseCapture();
            self.prefs.save();
            return self.prefs_changed();
        }
        self.prefs_move(Some((x, y)));
        let Some(view) = self.prefs_view.as_mut().filter(|v| !v.closing) else { return };
        match clicked(view.pressed.take(), &view.hover) {
            Some(Spot::Tab(tab)) if tab != view.tab => {
                (view.tab, view.age) = (tab, 0.0);
                view.glide.to(None);
            }
            Some(Spot::Close) => return self.close_prefs(true),
            Some(Spot::Do(Action::DelayBox)) => {
                view.typed.get_or_insert_with(String::new);
            }
            Some(Spot::Do(action)) => self.act(action, x),
            _ => {}
        }
        self.prefs_changed();
    }

    /// Done typing the hover delay: keep it if it's a number.
    unsafe fn end_typed(&mut self, keep: bool) {
        let Some(typed) = self.prefs_view.as_mut().and_then(|v| v.typed.take()) else { return };
        if let Some(ms) = settings::parse_delay(&typed).filter(|_| keep) {
            self.prefs.hover_ms = ms;
            self.prefs.save();
        }
        self.prefs_changed();
    }

    unsafe fn prefs_type(&mut self, c: char) {
        let Some(typed) = self.prefs_view.as_mut().and_then(|v| v.typed.as_mut()) else {
            if c == '\u{1b}' {
                self.close_prefs(true);
            }
            return;
        };
        match c {
            '\u{8}' => drop(typed.pop()),
            '\r' => return self.end_typed(true),
            '\u{1b}' => return self.end_typed(false),
            c if (c == '.' || c.is_ascii_digit()) && typed.len() < 5 => typed.push(c),
            _ => {}
        }
        self.prefs_changed();
    }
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
            WM_CHAR => {
                if let Some(c) = char::from_u32(wparam.0 as u32) {
                    window::with_app(|app| app.prefs_type(c));
                }
            }
            WM_CLOSE => {
                window::with_app(|app| app.close_prefs(true));
            }
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
#[path = "tests/prefs_view.rs"]
mod tests;
