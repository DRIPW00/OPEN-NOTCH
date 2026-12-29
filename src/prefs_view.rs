//! Settings, in a window of its own that takes shape in the middle of the screen, like Start.
//! The gear in the top bar opens it (in the notch while there's no bar, and in the tray icon's
//! menu). It stays open until it's closed, can be dragged about, and other windows may cover it.
//! What's in it, and where, is in prefs_rows.rs; what its controls do is in input.rs, as for the notch's
//! own buttons. Classic keeps its card in the notch (settings_card.rs).

use super::*;
use prefs_rows::*;
use sheet::{Body, Glide, Pour, Sheet};
use spring::MOVE;
use std::collections::HashMap;

const W: f32 = 880.0;
const H: f32 = 600.0;
const RADIUS: f32 = 22.0;
/// Around it, for the moment it's a little larger than itself.
const MARGIN: f32 = 20.0;
/// The pages' names: how far they go, from where, and how tall each is.
const SIDEBAR: f32 = 212.0;
const NAV: f32 = 10.0;
const NAV_TOP: f32 = 58.0;
const NAV_H: f32 = 32.0;
/// A page: its sides, where it begins below its name, and what's free below it.
const LEFT: f32 = SIDEBAR + 28.0;
const RIGHT: f32 = W - 28.0;
const HEAD: f32 = 60.0;
const FROM: f32 = HEAD + 4.0;
const BELOW: f32 = 24.0;
/// In a box: from its sides, and how much further what depends on something else is.
const PAD: f32 = 16.0;
const IN: f32 = 20.0;
const CONTROL_H: f32 = 28.0;
/// Something that was found.
const FOUND_H: f32 = 52.0;
/// The layouts of your own: a line about them, their pictures, and the most of the one that's being made.
const OWN_HEAD: f32 = 34.0;
const OWN: (f32, f32) = (112.0, 63.0);
const OWN_MOST: f32 = 240.0;
/// A row that was looked for is lit up for so long.
const FLASH_S: f32 = 1.6;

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
    /// Open the list of that row; and a choice in the one that's open.
    List(String),
    Choose(Action),
    /// The options of a tab.
    More(Page),
    Find,
    /// Something that was found.
    Go(usize),
}

pub(crate) struct PrefsView {
    pub(crate) sheet: Sheet,
    /// Where it's going to be with the next frame, and where the window is.
    at: (i32, i32),
    placed: (i32, i32),
    /// Something about it has changed: it's drawn with the next frame, however often that was so before.
    stale: bool,
    pour: Pour,
    front: HWND,
    tab: Tab,
    /// The sidebar's highlight, design px; and each switch, choice, fold and part of the little screen on its way.
    tab_at: Spring,
    slides: HashMap<String, Spring>,
    glide: Glide,
    hover: Option<Spot>,
    /// What the button went down on.
    pressed: Option<Spot>,
    /// What can be clicked, the topmost first, and whether it's lit up as a whole.
    spots: Vec<(D2D_RECT_F, Spot, bool)>,
    /// The window being dragged: where the pointer took hold of it.
    held: Option<(i32, i32)>,
    /// A page being moved: its place in the order, and how far into its row the pointer is.
    moved: Option<(usize, f32)>,
    /// The slider being dragged: its ends, px.
    slid: Option<(Slide, (f32, f32))>,
    /// How far down the page is, design px, and how far it goes.
    scroll: Spring,
    far: f32,
    /// Which of your own layouts is shown large, and where; and a line of it being dragged: how it all was
    /// before, and where the line is now.
    own: usize,
    canvas: D2D_RECT_F,
    edge: Option<(tiles::Line, Vec<tiles::Zone>, u16)>,
    /// The screen's width by its height.
    wide: f32,
    /// The city as it's typed.
    typed: Option<(Action, field::Field)>,
    /// The row whose list is open, and the tab whose options are.
    list: Option<String>,
    more: Option<Page>,
    /// What's looked for, whether that has the keyboard, and what was found.
    query: field::Field,
    finds: bool,
    found: Vec<Found>,
    /// A row to bring into sight, and one that's lit up for a moment as it was looked for.
    show: Option<String>,
    /// ... with how much longer, s.
    flash: Option<(String, f32)>,
    /// Cached Direct2D bitmap of the current wallpaper preview, keyed by `Preview::id`.
    wall_bmp: RefCell<Option<(u64, ID2D1Bitmap)>>,
}

/// What sliders were dragged for since the last frame: how glass looks, or how large the dock is.
#[derive(Default)]
pub(crate) struct Dragged {
    glass: bool,
    dock: bool,
    wall_audio: bool,
}

impl PrefsView {
    pub(crate) fn on_wallpaper(&self) -> bool {
        self.tab == Tab::Wallpaper
    }
}

/// What's on the page that's shown, and where it is (`aim_prefs`).
struct Aimed {
    tabs: Vec<&'static (Tab, &'static str, Icon, u32, &'static str)>,
    at_tab: usize,
    tops: Vec<f32>,
    heads: Vec<(&'static str, f32)>,
    groups: Vec<Group>,
    laid: Laid,
    far: f32,
    /// Is the little screen there, and its parts.
    little: bool,
    mini_at: [f32; mini::PARTS],
    /// How tall the layouts of your own are, and the large one of them.
    own_h: f32,
    big: (f32, f32),
}

/// What a click does: it has to end where it began.
fn clicked(pressed: Option<Spot>, over: &Option<Spot>) -> Option<Spot> {
    pressed.filter(|p| over.as_ref() == Some(p))
}

/// Where the pages' names are, and the headings over them. The last one, About, is at the bottom.
fn nav(tabs: &[&(Tab, &'static str, Icon, u32, &'static str)]) -> (Vec<f32>, Vec<(&'static str, f32)>) {
    let (mut y, mut under, mut tops, mut heads) = (NAV_TOP, "", Vec::new(), Vec::new());
    for t in tabs {
        if t.0 == Tab::About {
            tops.push(H - 12.0 - NAV_H);
            continue;
        }
        if t.4 != under {
            under = t.4;
            heads.push((under, y + 14.0));
            y += 34.0;
        }
        tops.push(y);
        y += NAV_H;
    }
    (tops, heads)
}

/// Where the row of a tab of the notch is; Home is always the first.
fn page_top(i: usize) -> f32 {
    FROM + i as f32 * PAGE_H
}

/// The place in the order a page is over, `top` being its row's.
fn place_of(top: f32, count: usize) -> usize {
    ((top - page_top(1) + PAGE_H / 2.0) / PAGE_H).floor().clamp(0.0, count.max(1) as f32 - 1.0) as usize
}

/// Where a slider between `l` and `r` that goes to `most` is with the pointer at `x`.
fn slid_to(x: f32, (l, r): (f32, f32), most: u32) -> u32 {
    ((x - l) / (r - l).max(1.0) * most as f32).round().clamp(0.0, most as f32) as u32
}

/// How large the layout that's being made is on the page.
fn canvas(wide: f32) -> (f32, f32) {
    let room = RIGHT - LEFT - 2.0 * PAD;
    if room / wide > OWN_MOST { (OWN_MOST * wide, OWN_MOST) } else { (room, room / wide) }
}

/// So far down, so that what's from `top` to `bottom` can be seen, moving as little as it takes.
fn shown_at(down: f32, (top, bottom): (f32, f32), far: f32) -> f32 {
    let (first, last) = (top - FROM - 12.0, bottom + BELOW - H);
    (if down > first { first } else if down < last { last.min(first) } else { down }).clamp(0.0, far)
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
            placed: (0, 0),
            stale: false,
            pour: Pour::new(),
            front: GetForegroundWindow(),
            tab: Tab::General,
            tab_at: Spring::new(NAV_TOP),
            slides: HashMap::new(),
            glide: Glide::new(),
            hover: None,
            pressed: None,
            spots: Vec::new(),
            held: None,
            moved: None,
            slid: None,
            scroll: Spring::new(0.0),
            far: 0.0,
            own: 0,
            canvas: D2D_RECT_F::default(),
            edge: None,
            wide: (m.right - m.left) as f32 / (m.bottom - m.top).max(1) as f32,
            typed: None,
            list: None,
            more: None,
            query: Default::default(),
            finds: false,
            found: Vec::new(),
            show: None,
            flash: None,
            wall_bmp: RefCell::new(None),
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
        if let Some(view) = &mut self.prefs_view {
            view.stale = true;
            self.start_animation();
        }
    }

    /// A click goes by where things are now.
    unsafe fn prefs_fresh(&mut self) {
        if self.prefs_view.as_ref().is_some_and(|v| v.stale) {
            let _ = self.draw_prefs();
        }
    }

    pub(crate) unsafe fn step_prefs(&mut self, dt: f32) -> bool {
        if self.prefs_view.as_ref().is_some_and(|v| v.stale) {
            // It goes on its way with this frame, not the next.
            if let Some(mut view) = self.prefs_view.take() {
                self.aim_prefs(&mut view);
                self.prefs_view = Some(view);
            }
        }
        let Some(view) = &mut self.prefs_view else { return false };
        let gliding = view.glide.step(dt);
        let still = view.tab_at.is_settled() && view.scroll.is_settled() && view.flash.is_none() && view.slides.values().all(Spring::is_settled);
        if !view.pour.step(dt) && still && !gliding && !view.stale {
            // It's being dragged, and that's all.
            let moves = view.at != view.placed;
            if moves {
                view.placed = view.at;
                glass::move_window(view.sheet.hwnd, view.at);
            }
            return moves;
        }
        view.tab_at.step(dt);
        view.scroll.step(dt);
        view.slides.values_mut().for_each(|s| s.step(dt));
        view.flash = view.flash.take().map(|(row, left)| (row, left - dt)).filter(|f| f.1 > 0.0);
        if view.pour.gone() {
            self.prefs_view = None;
            self.wallpaper.drop_preview();
            self.in_use();
            self.check_covered();
            return false;
        }
        let _ = self.draw_prefs();
        true
    }

    /// Settings, where currency rates are switched on: Start's search asks for it.
    pub(crate) unsafe fn show_rates(&mut self) {
        if self.prefs_view.is_none() {
            self.toggle_prefs();
        }
        self.prefs_go(Tab::Start, "Currency conversion in search".into());
    }

    /// To that row of that page.
    unsafe fn prefs_go(&mut self, tab: Tab, row: String) {
        // Among the options of one of the notch's tabs: they're opened.
        let mut last = None;
        let more = self.prefs_rows(tab, None).iter().flat_map(|g| &g.rows).find_map(|r| {
            if let Control::Page(page, ..) = r.control {
                last = Some(page);
            }
            (r.name == row && r.sub).then_some(last)
        });
        let Some(view) = &mut self.prefs_view else { return };
        turn_to(view, tab);
        view.more = more.flatten();
        (view.show, view.flash) = (Some(row.clone()), Some((row, FLASH_S)));
        if tab == Tab::Wallpaper {
            self.wallpaper.refresh_system_flags();
            self.wallpaper.ensure_preview(self.hwnd);
        }
        self.prefs_changed();
    }

    pub(crate) unsafe fn draw_prefs(&mut self) -> Result<()> {
        let Some(mut view) = self.prefs_view.take() else { return Ok(()) };
        (view.stale, view.placed) = (false, view.at);
        gfx::moves(view.pour.moves() || !view.scroll.is_settled());
        let drawn = self.paint_prefs(&mut view);
        gfx::moves(false);
        self.prefs_view = Some(view);
        drawn
    }

    /// How wide a row's control is, design px, with what's said beside it.
    unsafe fn control_wide(&self, row: &Row) -> f32 {
        let (s, fonts) = (self.dpi_scale, &self.gfx.fonts);
        let widest = |names: &[&str], font| names.iter().map(|n| self.gfx.measure(n, font) / s).fold(0.0, f32::max).ceil();
        let side = match row.side {
            Side::Nothing => 0.0,
            Side::Keys(keys) => widest(&[keys], &fonts.value) + PAD,
            Side::Lamps => 156.0 + PAD,
        };
        side + match &row.control {
            Control::Switch(..) => 40.0,
            Control::Pills(names, ..) => names.len() as f32 * choice_wide(widest(names, &fonts.choice)) + 4.0,
            Control::Menu(names, ..) => (widest(names, &fonts.artist) + 46.0).max(110.0),
            Control::Steps(..) => 150.0,
            Control::Text(..) => 180.0,
            Control::Slider(..) => 250.0,
            Control::Button(Some(word), _) => widest(&[word], &fonts.choice) + 28.0,
            Control::Page(_, _, options) => if *options { 40.0 + 88.0 } else { 40.0 },
            Control::Button(None, _) | Control::Checks(_) | Control::Looks(_) | Control::Own | Control::News | Control::WallPreview => 0.0,
        }
    }

    /// Where everything on it is going, by what the settings say now; and with that what's on the page.
    unsafe fn aim_prefs(&self, view: &mut PrefsView) -> Aimed {
        let tabs = tabs(self.prefs.redesigned);
        if !tabs.iter().any(|t| t.0 == view.tab) {
            view.tab = Tab::General; // the desktop was just switched off
        }
        let at_tab = tabs.iter().position(|t| t.0 == view.tab).unwrap_or(0);
        let (tops, heads) = nav(&tabs);
        view.tab_at.set_target(tops[at_tab], MOVE);
        let finding = !view.query.blank();
        let groups = if finding { Vec::new() } else { self.prefs_rows(view.tab, view.more) };
        // Where things slide to: a switch's knob, the chosen one, what folds, and what's on the little screen.
        let go = |slides: &mut HashMap<String, Spring>, key: String, to: f32| slides.entry(key).or_insert_with(|| Spring::new(to)).set_target(to, MOVE);
        let key = |what: &str, name: &str| format!("{what} {:?} {name}", view.tab);
        for row in groups.iter().flat_map(|g| &g.rows) {
            match &row.control {
                Control::Switch(on, _) | Control::Page(_, on, _) => go(&mut view.slides, key("on", &row.name), *on as u8 as f32 * 100.0),
                Control::Pills(_, chosen, _) => go(&mut view.slides, key("on", &row.name), *chosen as f32 * 100.0),
                Control::Checks(all) => all.iter().flat_map(|c| &c.1).for_each(|(name, on, _)| go(&mut view.slides, key("on", name), *on as u8 as f32 * 100.0)),
                _ => {}
            }
            if row.sub {
                go(&mut view.slides, key("fold", &row.name), row.open as u8 as f32 * 100.0);
            }
        }
        let little = !finding && matches!(view.tab, Tab::Look | Tab::Bar | Tab::Dock);
        let mut mini_at = mini::parts(&self.prefs, RIGHT - LEFT, behind::blind());
        if little {
            for (i, at) in mini_at.iter_mut().enumerate() {
                go(&mut view.slides, format!("mini {i}"), *at);
                *at = view.slides[&format!("mini {i}")].value;
            }
        }
        let slide = |what: &str, name: &str| view.slides.get(&key(what, name)).map_or(0.0, |v| v.value / 100.0);
        let fold = |row: &Row| slide("fold", &row.name).clamp(0.0, 1.0);
        let from = FROM + if little { mini::TALL + 16.0 } else { 0.0 };
        let made = self.prefs.own_tiles.get(view.own).filter(|_| self.prefs.has(Part::Tiles));
        let big = canvas(view.wide);
        let own_h = OWN_HEAD + OWN.1 + PAD + if made.is_some() { big.1 + 12.0 + CONTROL_H + 12.0 } else { 0.0 };
        let laid = lay_out(&groups, from, own_h, &fold);
        let last = |laid: &Laid| (if finding { FROM + view.found.len() as f32 * FOUND_H } else { laid.end } + BELOW - H).max(0.0);
        let far = last(&laid);
        // A row that's asked for is brought into sight, where it will be once all has folded.
        if let Some(name) = view.show.take() {
            let still = lay_out(&groups, from, own_h, &|r| r.open as u8 as f32);
            let rows: Vec<&Row> = groups.iter().flat_map(|g| &g.rows).collect();
            // One that's folded away is under the one it depends on.
            let at = rows.iter().position(|r| r.name == name).and_then(|i| (0..=i).rev().find(|i| !rows[*i].sub || rows[*i].open));
            if let Some(i) = at {
                let (top, tall) = still.rows[i];
                view.scroll.set_target(shown_at(view.scroll.target, (top, top + tall), last(&still)), MOVE);
                if let Some(flash) = &mut view.flash {
                    flash.0 = rows[i].name.clone();
                }
            }
        }
        if view.scroll.target > far && view.slides.iter().all(|s| !s.0.starts_with("fold") || s.1.is_settled()) {
            view.scroll.set_target(far, MOVE); // less of it than there was
        }
        view.far = far;
        Aimed { tabs, at_tab, tops, heads, groups, laid, far, little, mini_at, own_h, big }
    }

    unsafe fn paint_prefs(&self, view: &mut PrefsView) -> Result<()> {
        let s = self.dpi_scale;
        let fonts = &self.gfx.fonts;
        let y = |v: f32| v * s;
        let (ox, oy) = (MARGIN * s, MARGIN * s);
        let Aimed { tabs, at_tab, tops, heads, groups, laid, far, little, mini_at, own_h, big } = self.aim_prefs(view);
        let finding = !view.query.blank();
        let key = |what: &str, name: &str| format!("{what} {:?} {name}", view.tab);
        let slide = |what: &str, name: &str| view.slides.get(&key(what, name)).map_or(0.0, |v| v.value / 100.0);
        let fold = |row: &Row| slide("fold", &row.name).clamp(0.0, 1.0);
        let made = self.prefs.own_tiles.get(view.own).filter(|_| self.prefs.has(Part::Tiles));
        let down = view.scroll.value;
        let mut spots: Vec<(D2D_RECT_F, Spot, bool)> = Vec::new();
        let mut large = view.canvas;
        // The list that's open: where its button is, the choices, and the chosen one.
        let mut list: Option<(D2D_RECT_F, &[&'static str], usize, fn(usize) -> Action)> = None;
        let held = view.moved.map(|m| m.0 + 1);
        let hot = |spot: &Spot| view.hover.as_ref() == Some(spot);
        let r = view.pour.unfold(rect(ox, oy, ox + y(W), oy + y(H)));
        let body = Body { r, top: y(RADIUS), bottom: y(RADIUS), up: None };
        // The frame around the pages stays while they change.
        let frame = view.pour.frame();
        self.on_sheet(&view.sheet, |t, brush| self.draw_body(t, brush, &body, || {
            t.SetTransform(&Matrix3x2::translation(ox, oy));
            self.arriving(t, (frame, 0.0), rect(0.0, 0.0, y(W), y(H)), || {
                self.draw_nav(t, brush, view, &tabs, &tops, &heads, &mut spots);
                // The page's name, and the button that closes it all.
                self.ink(0xFFFFFF, 1.0);
                self.gfx.text(t, if finding { "Search results" } else { tabs[at_tab].1 }, &fonts.heading, rect(y(LEFT), y(14.0), y(RIGHT - 40.0), y(46.0)), brush);
                let close = rect(y(W - 48.0), y(14.0), y(W - 16.0), y(46.0));
                let on = hot(&Spot::Close);
                if on {
                    self.ink(DAY_RED, 0.95);
                    self.round_box(t, brush, close, 8.0);
                }
                self.ink(0xFFFFFF, if on { 1.0 } else { 0.7 });
                self.gfx.icon(t, Icon::Close, (close.left + close.right) / 2.0, (close.top + close.bottom) / 2.0, y(13.0), brush);
                spots.push((close, Spot::Close, false));
            });

            // The page, cut off below its name and at the end.
            let ends = (HEAD, H - 2.0);
            let above = spots.len();
            t.PushAxisAlignedClip(&rect(y(SIDEBAR + 2.0), y(ends.0), y(W), y(ends.1)), D2D1_ANTIALIAS_MODE_ALIASED);
            if far > 0.0 {
                let (all, seen) = (ends.1 - ends.0 - 24.0, (H - HEAD) / (H - HEAD + far));
                let from = ends.0 + 4.0 + all * (1.0 - seen) * (down / far).clamp(0.0, 1.0);
                self.ink(0xFFFFFF, 0.2 * frame);
                self.round_box(t, brush, rect(y(W - 12.0), y(from), y(W - 9.0), y(from + all * seen)), 1.5);
            }
            let paper = |top: f32, bottom: f32| {
                let b = rect(y(LEFT), y(top), y(RIGHT), y(bottom));
                self.ink(0xFFFFFF, 0.07);
                self.round_box(t, brush, b, 12.0);
                // What's under the pointer, cut to the box it's in.
                t.PushAxisAlignedClip(&b, D2D1_ANTIALIAS_MODE_ALIASED);
                self.draw_lit(t, brush, &view.glide, 9.0);
                t.PopAxisAlignedClip();
            };
            let line = |top: f32| {
                self.ink(0xFFFFFF, 0.07);
                t.FillRectangle(&rect(y(LEFT), y(top), y(RIGHT), y(top) + s.round().max(1.0)), brush);
            };
            let flashes = |name: &str, top: f32, bottom: f32| if let Some((_, k)) = view.flash.as_ref().filter(|f| f.0 == name) {
                self.ink(0xFFFFFF, 0.16 * (k / 0.5).clamp(0.0, 1.0));
                self.round_box(t, brush, rect(y(LEFT + 4.0), y(top + 4.0), y(RIGHT - 4.0), y(bottom - 4.0)), 9.0);
            };
            if finding {
                self.arriving(t, view.pour.row(0), rect(y(SIDEBAR), y(HEAD), y(W), y(H)), || {
                    if view.found.is_empty() {
                        self.ink(0xFFFFFF, 0.6);
                        self.gfx.text(t, &format!("No settings match \u{201C}{}\u{201D}.", view.query.text.trim()), &fonts.body, rect(y(LEFT), y(FROM), y(RIGHT), y(FROM + 24.0)), brush);
                        return;
                    }
                    paper(FROM - down, FROM - down + view.found.len() as f32 * FOUND_H);
                    for (i, found) in view.found.iter().enumerate() {
                        let top = FROM - down + i as f32 * FOUND_H;
                        if top > H || top + FOUND_H < HEAD {
                            continue;
                        }
                        if i > 0 {
                            line(top);
                        }
                        self.words(t, brush, (LEFT + PAD, RIGHT - PAD), (top, FOUND_H), &found.name, &found.place, 1.0);
                        spots.push((rect(y(LEFT), y(top), y(RIGHT), y(top + FOUND_H)), Spot::Go(i), true));
                    }
                });
            }
            if little {
                let screen = rect(y(LEFT), y(FROM - down), y(RIGHT), y(FROM - down + mini::TALL));
                self.arriving(t, view.pour.row(0), screen, || self.draw_mini(t, brush, screen, mini_at));
            }
            let mut n = 0;
            for (g, group) in groups.iter().enumerate() {
                let (title, top, bottom) = laid.boxes[g];
                let first = n;
                n += group.rows.len();
                if title - down > H || bottom - down < HEAD {
                    continue;
                }
                self.arriving(t, view.pour.row(g + little as usize), rect(y(LEFT), y(title - down), y(RIGHT), y(bottom - down)), || {
                    self.ink(0xFFFFFF, 0.8);
                    self.gfx.text(t, group.title, &fonts.pill, rect(y(LEFT), y(title - down), y(RIGHT), y(title - down + 18.0)), brush);
                    paper(top - down, bottom - down);
                    // The tab being moved is drawn last, over the others.
                    let mut order: Vec<usize> = (0..group.rows.len()).collect();
                    order.sort_by_key(|i| held.is_some_and(|h| matches!(group.rows[*i].control, Control::Page(..)) && nth_page(&group.rows, *i) == h));
                    for i in order {
                        let (row, (at, tall)) = (&group.rows[i], laid.rows[first + i]);
                        let top = at - down;
                        if tall < 1.0 || top > H || top + tall < HEAD {
                            continue;
                        }
                        if i > 0 && !row.sub {
                            line(top);
                        }
                        flashes(&row.name, top, top + tall);
                        let there = if row.sub { fold(row) } else { 1.0 };
                        // While it folds it's cut to what there is of it.
                        let folds = there < 0.999;
                        if folds {
                            t.PushAxisAlignedClip(&rect(y(LEFT), y(top), y(RIGHT), y(top + tall)), D2D1_ANTIALIAS_MODE_ALIASED);
                        }
                        let can = !row.off && (!row.sub || row.open && there > 0.6);
                        let before = spots.len();
                        let a = there * if row.off { 0.4 } else { 1.0 };
                        let whole = if folds { prefs_rows::tall(row, own_h) } else { tall };
                        match &row.control {
                            Control::Page(page, on, options) => {
                                let shift = view.slides.get(&format!("shift {}", settings::name(*page))).map_or(0.0, |s| s.value);
                                let index = nth_page(&group.rows, i);
                                self.draw_page_row(t, brush, view, row, (*page, *on, *options), (index, held == Some(index)), top + shift, slide("on", &row.name), &mut spots, top);
                            }
                            Control::Own => large = self.draw_own(t, brush, view, row, made, big, top, a, &mut spots),
                            _ => {
                                if let Some(open) = self.draw_row(t, brush, view, row, top, whole, a, &|what| slide("on", what), &mut spots) {
                                    list = Some(open);
                                }
                            }
                        }
                        if !can {
                            spots.truncate(before);
                        }
                        if folds {
                            t.PopAxisAlignedClip();
                        }
                    }
                });
            }
            t.PopAxisAlignedClip();
            // Only what can be seen of them can be clicked.
            let (first, last) = (y(ends.0), y(ends.1));
            for (r, ..) in &mut spots[above..] {
                (r.top, r.bottom) = (r.top.max(first), r.bottom.min(last));
            }
            spots.retain(|(r, ..)| r.bottom > r.top);
            if let Some((from, names, chosen, choose)) = list {
                let mut items = self.draw_list(t, brush, view, from, names, chosen, choose);
                items.append(&mut spots); // it's over everything else
                spots = items;
            }
            t.SetTransform(&Matrix3x2::identity());
        }))?;
        // From the window's corner, not the panel's.
        for (r, ..) in &mut spots {
            *r = rect(r.left + ox, r.top + oy, r.right + ox, r.bottom + oy);
        }
        view.spots = spots;
        view.canvas = large;
        view.sheet.show(Some(view.at), 1.0)
    }

    /// The box to search in, and the pages' names.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_nav(&self, t: &Canvas, brush: &ID2D1Brush, view: &PrefsView, tabs: &[&(Tab, &'static str, Icon, u32, &'static str)], tops: &[f32], heads: &[(&'static str, f32)], spots: &mut Vec<(D2D_RECT_F, Spot, bool)>) {
        let (s, fonts) = (self.dpi_scale, &self.gfx.fonts);
        let y = |v: f32| v * s;
        let (left, right) = (NAV, SIDEBAR - NAV);
        let find = rect(y(left), y(16.0), y(right), y(48.0));
        self.ink(0xFFFFFF, if view.finds || view.hover == Some(Spot::Find) { 0.14 } else { 0.09 });
        self.round_box(t, brush, find, 8.0);
        self.ink(0xFFFFFF, 0.6);
        self.gfx.icon(t, Icon::Search, y(left + 17.0), y(32.0), y(13.0), brush);
        self.draw_box(t, brush, rect(y(left + 32.0), find.top, y(right - 10.0), find.bottom), &view.query, "Search", Some(view.finds), 1.0);
        spots.push((find, Spot::Find, false));
        self.ink(0xFFFFFF, 0.55);
        for (name, top) in heads {
            self.gfx.text(t, name, &fonts.bubble_text, rect(y(left + 10.0), y(*top), y(right), y(top + 16.0)), brush);
        }
        if view.query.blank() {
            let lit = view.tab_at.value;
            self.ink(0xFFFFFF, 0.14);
            self.round_box(t, brush, rect(y(left), y(lit), y(right), y(lit + NAV_H)), 8.0);
        }
        for ((tab, name, icon, colour, _), top) in tabs.iter().zip(tops) {
            let (r, mid) = (rect(y(left), y(*top), y(right), y(top + NAV_H)), y(top + NAV_H / 2.0));
            let spot = Spot::Tab(*tab);
            let on = *tab == view.tab && view.query.blank();
            if !on && view.hover.as_ref() == Some(&spot) {
                self.ink(0xFFFFFF, 0.07);
                self.round_box(t, brush, r, 8.0);
            }
            let x = y(left + 19.0);
            self.ink(*colour, 1.0);
            self.round_box(t, brush, rect(x - y(11.0), mid - y(11.0), x + y(11.0), mid + y(11.0)), 6.0);
            self.ink(0xFFFFFF, 1.0);
            self.gfx.icon(t, *icon, x, mid, y(13.0), brush);
            self.ink(0xFFFFFF, if on { 1.0 } else { 0.82 });
            self.gfx.text(t, name, &fonts.body, rect(y(left + 40.0), r.top, r.right, r.bottom), brush);
            spots.push((r, spot, false));
        }
        self.ink(0xFFFFFF, 0.1);
        t.FillRectangle(&rect(y(SIDEBAR), y(16.0), y(SIDEBAR) + s, y(H - 16.0)), brush);
    }

    /// A name and what's said about it, in the middle of a row.
    #[allow(clippy::too_many_arguments)]
    unsafe fn words(&self, t: &Canvas, brush: &ID2D1Brush, (left, right): (f32, f32), (top, tall): (f32, f32), name: &str, note: &str, a: f32) {
        let (s, fonts, mid) = (self.dpi_scale, &self.gfx.fonts, top + tall / 2.0);
        let line = |from: f32, to: f32| rect(left * s, (mid + from) * s, right * s, (mid + to) * s);
        self.ink(0xFFFFFF, 0.93 * a);
        self.gfx.rich(t, name, &fonts.body, if note.is_empty() { line(-11.0, 11.0) } else { line(-19.0, 1.0) }, brush);
        self.ink(0xFFFFFF, 0.55 * a);
        self.gfx.rich(t, note, &fonts.bubble_text, line(1.0, 18.0), brush);
    }

    /// Any row but a tab's and your own layouts. The list it has, if that's the one that's open.
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    unsafe fn draw_row<'a>(&self, t: &Canvas, brush: &ID2D1Brush, view: &PrefsView, row: &'a Row, top: f32, tall: f32, a: f32, on: &dyn Fn(&str) -> f32, spots: &mut Vec<(D2D_RECT_F, Spot, bool)>) -> Option<(D2D_RECT_F, &'a [&'static str], usize, fn(usize) -> Action)> {
        let (s, fonts) = (self.dpi_scale, &self.gfx.fonts);
        let y = |v: f32| v * s;
        let hot = |spot: &Spot| view.hover.as_ref() == Some(spot);
        let (left, right, mid) = (LEFT + PAD + if row.sub { IN } else { 0.0 }, RIGHT - PAD, top + tall / 2.0);
        let wide = self.control_wide(row);
        let control = rect(y(right - wide), y(mid - CONTROL_H / 2.0), y(right), y(mid + CONTROL_H / 2.0));
        if !matches!(row.control, Control::Checks(_) | Control::Looks(_) | Control::News | Control::WallPreview) {
            self.words(t, brush, (left, right - wide - if wide > 0.0 { PAD } else { 0.0 }), (top, tall), &row.name, &row.note, a);
        }
        match row.side {
            Side::Nothing => {}
            Side::Keys(keys) => {
                self.ink(0xFFFFFF, 0.7 * a);
                self.gfx.text(t, keys, &fonts.value, rect(control.left - y(8.0), control.top, y(right - 40.0 - PAD), control.bottom), brush);
            }
            Side::Lamps => for (x, colour, name) in [(0.0, CAMERA_GREEN, "Camera"), (66.0, MIC_ORANGE, "Microphone")] {
                let x = control.left + y(x);
                self.ink(colour, a);
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x + y(4.0), Y: y(mid) }, radiusX: y(3.5), radiusY: y(3.5) }, brush);
                self.ink(0xFFFFFF, 0.7 * a);
                self.gfx.text(t, name, &fonts.bubble_text, rect(x + y(13.0), control.top, x + y(100.0), control.bottom), brush);
            },
        }
        match &row.control {
            Control::Switch(_, action) => {
                sheet::switch(t, &self.brush, s, right, mid, on(&row.name), a);
                spots.push((rect(y(LEFT), y(top), y(RIGHT), y(top + tall)), Spot::Do(action.clone()), true));
            }
            Control::Pills(names, chosen, choose) => {
                self.ink(0xFFFFFF, 0.1 * a);
                self.round_box(t, brush, control, 8.0);
                let one = (control.right - control.left - y(4.0)) / names.len() as f32;
                let pill = |k: f32| rect(control.left + y(2.0) + k * one, control.top + y(2.0), control.left + y(2.0) + (k + 1.0) * one, control.bottom - y(2.0));
                self.ink(0xFFFFFF, 0.24 * a);
                self.round_box(t, brush, pill(on(&row.name)), 6.0);
                for (n, name) in names.iter().enumerate() {
                    let spot = Spot::Do(choose(n));
                    self.ink(0xFFFFFF, a * if n == *chosen || hot(&spot) { 1.0 } else { 0.68 });
                    self.gfx.text(t, name, &fonts.choice, pill(n as f32), brush);
                    if n != *chosen {
                        spots.push((pill(n as f32), spot, false));
                    }
                }
            }
            Control::Menu(names, chosen, choose) => {
                let spot = Spot::List(row.name.clone());
                let open = view.list.as_ref() == Some(&row.name);
                self.ink(0xFFFFFF, a * if open || hot(&spot) { 0.18 } else { 0.1 });
                self.round_box(t, brush, control, 8.0);
                self.ink(0xFFFFFF, 0.93 * a);
                self.gfx.text(t, names.get(*chosen).copied().unwrap_or_default(), &fonts.artist, rect(control.left + y(12.0), control.top, control.right - y(24.0), control.bottom), brush);
                self.ink(0xFFFFFF, 0.6 * a);
                self.gfx.icon(t, Icon::ChevronDown, control.right - y(16.0), y(mid), y(11.0), brush);
                spots.push((control, spot, false));
                return open.then_some((control, names, *chosen, *choose));
            }
            Control::Steps(value, steps) => {
                self.ink(0xFFFFFF, 0.1 * a);
                self.round_box(t, brush, control, 8.0);
                self.ink(0xFFFFFF, 0.93 * a);
                self.gfx.text(t, value, &fonts.choice, control, brush);
                let ends = [rect(control.left, control.top, control.left + y(30.0), control.bottom), rect(control.right - y(30.0), control.top, control.right, control.bottom)];
                for ((r, step), icon) in ends.into_iter().zip(steps).zip([Icon::ChevronLeft, Icon::ChevronRight]) {
                    let spot = step.clone().map(Spot::Do);
                    if spot.as_ref().is_some_and(hot) {
                        self.ink(0xFFFFFF, 0.16 * a);
                        self.round_box(t, brush, r, 8.0);
                    }
                    self.ink(0xFFFFFF, a * if spot.is_some() { 0.9 } else { 0.25 });
                    self.gfx.icon(t, icon, (r.left + r.right) / 2.0, y(mid), y(11.0), brush);
                    spots.extend(spot.map(|spot| (r, spot, false)));
                }
            }
            Control::Text(value, hint, action) => {
                let spot = Spot::Do(action.clone());
                let typed = view.typed.as_ref().filter(|t| t.0 == *action);
                self.ink(0xFFFFFF, a * if typed.is_some() || hot(&spot) { 0.18 } else { 0.1 });
                self.round_box(t, brush, control, 8.0);
                let mut shown = field::Field::default();
                shown.text.push_str(value);
                let inner = rect(control.left + y(10.0), control.top, control.right - y(10.0), control.bottom);
                self.draw_box(t, brush, inner, typed.map_or(&shown, |t| &t.1), hint, Some(typed.is_some()), a);
                spots.push((control, spot, false));
            }
            Control::Slider(what, at, most, says) => {
                let (l, r) = (control.left + y(10.0), control.right - y(60.0));
                let on = view.slid.is_some_and(|s| s.0 == *what) || hot(&Spot::Slide(*what));
                let x = l + (r - l) * *at as f32 / (*most).max(1) as f32;
                self.ink(0xFFFFFF, 0.18 * a);
                self.round_box(t, brush, rect(l, y(mid - 2.0), r, y(mid + 2.0)), 2.0);
                self.ink(0xFFFFFF, 0.93 * a);
                self.round_box(t, brush, rect(l, y(mid - 2.0), x, y(mid + 2.0)), 2.0);
                let knob = y(if on { 8.0 } else { 7.0 });
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y(mid) }, radiusX: knob, radiusY: knob }, brush);
                self.ink(0xFFFFFF, 0.75 * a);
                self.gfx.text(t, says, &fonts.value, rect(r + y(8.0), control.top, control.right, control.bottom), brush);
                spots.push((rect(l - y(9.0), control.top, r + y(9.0), control.bottom), Spot::Slide(*what), false));
            }
            Control::Button(None, _) => {}
            Control::Button(Some(word), action) => {
                let spot = Spot::Do(action.clone());
                let red = hot(&spot) && *action == Action::Quit;
                self.ink(if red { DAY_RED } else { 0xFFFFFF }, a * if red { 0.95 } else if hot(&spot) { 0.2 } else { 0.12 });
                self.round_box(t, brush, control, 8.0);
                self.ink(0xFFFFFF, 0.95 * a);
                self.gfx.text(t, word, &fonts.choice, control, brush);
                spots.push((control, spot, false));
            }
            Control::Checks(all) => {
                let (one, mut at) = ((right - left + 8.0) / COLUMNS as f32, top + 8.0);
                for (i, (title, items)) in all.iter().enumerate() {
                    at += if i > 0 { 8.0 } else { 0.0 };
                    if !title.is_empty() {
                        self.ink(0xFFFFFF, 0.55 * a);
                        self.gfx.text(t, title, &fonts.bubble_text, rect(y(left), y(at + 2.0), y(right), y(at + 18.0)), brush);
                        at += CHECKS_HEAD;
                    }
                    for (n, (name, _, action)) in items.iter().enumerate() {
                        let (x, top) = (left - 8.0 + (n % COLUMNS) as f32 * one, at + (n / COLUMNS) as f32 * CHECK_H);
                        let (cell, spot) = (rect(y(x), y(top), y(x + one - 4.0), y(top + CHECK_H)), Spot::Do(action.clone()));
                        if hot(&spot) {
                            self.ink(0xFFFFFF, 0.08 * a);
                            self.round_box(t, brush, cell, 7.0);
                        }
                        let (k, mid) = (on(name).clamp(0.0, 1.0), top + CHECK_H / 2.0);
                        let b = rect(y(x + 8.0), y(mid - 8.0), y(x + 24.0), y(mid + 8.0));
                        self.ink(0xFFFFFF, 0.45 * (1.0 - k) * a);
                        t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(b.left + y(0.75), b.top + y(0.75), b.right - y(0.75), b.bottom - y(0.75)), radiusX: y(3.5), radiusY: y(3.5) }, brush, y(1.5), None);
                        self.ink(0xFFFFFF, k * a);
                        self.round_box(t, brush, b, 4.0);
                        self.ink(0x000000, k * a);
                        self.gfx.icon(t, Icon::Check, (b.left + b.right) / 2.0, (b.top + b.bottom) / 2.0, y(11.0), brush);
                        self.ink(0xFFFFFF, 0.93 * a);
                        self.gfx.text(t, name, &fonts.body, rect(y(x + 34.0), cell.top, cell.right, cell.bottom), brush);
                        spots.push((cell, spot, false));
                    }
                    at += items.len().div_ceil(COLUMNS) as f32 * CHECK_H;
                }
            }
            Control::Looks(chosen) => {
                let one = (right - left - 36.0) / 4.0;
                for (i, name) in start::LOOKS.iter().enumerate() {
                    let (x, spot, on) = (left + i as f32 * (one + 12.0), Spot::Do(Action::StartLook(i)), i == *chosen);
                    let b = rect(y(x), y(top + 16.0), y(x + one), y(top + 88.0));
                    self.ink(0xFFFFFF, a * if hot(&spot) { 0.12 } else { 0.07 });
                    self.round_box(t, brush, b, 8.0);
                    self.ink(0xFFFFFF, a * if on { 0.6 } else { 0.36 });
                    for [l, top, w, h] in PICTURES[i] {
                        let at = |k: f32| b.left + (b.right - b.left) * k / 100.0;
                        self.round_box(t, brush, rect(at(*l), b.top + y(*top), at(l + w), b.top + y(top + h)), 2.0);
                    }
                    if on {
                        self.ink(0xFFFFFF, a);
                        t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(b.left - y(3.0), b.top - y(3.0), b.right + y(3.0), b.bottom + y(3.0)), radiusX: y(11.0), radiusY: y(11.0) }, brush, y(2.0), None);
                    }
                    self.ink(0xFFFFFF, a * if on { 1.0 } else { 0.7 });
                    self.gfx.text(t, name, &fonts.choice, rect(b.left, y(top + 95.0), b.right, y(top + 113.0)), brush);
                    spots.push((rect(b.left, b.top, b.right, y(top + 116.0)), spot, false));
                }
            }
            Control::News => {
                let all = news::NEW.iter().map(|n| ("New", CAMERA_GREEN, n)).chain(news::FIXED.iter().map(|n| ("Fixed", WIFI_BLUE, n)));
                for (i, (tag, colour, text)) in all.enumerate() {
                    let at = top + 8.0 + i as f32 * NEWS_H;
                    self.ink(colour, 0.95 * a);
                    self.gfx.text(t, tag, &fonts.pill, rect(y(left), y(at), y(left + NEWS_TAG), y(at + NEWS_H)), brush);
                    self.ink(0xFFFFFF, 0.85 * a);
                    self.gfx.text(t, text, &fonts.artist, rect(y(left + NEWS_TAG), y(at), y(right), y(at + NEWS_H)), brush);
                }
            }
            Control::WallPreview => {
                self.draw_wall_preview(t, brush, view, top, tall, a);
            }
            Control::Own | Control::Page(..) => {}
        }
        None
    }

    /// A tab of the notch, `top` as it's drawn and `rests` where it will be: all of it is its switch, unless it's dragged.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_page_row(&self, t: &Canvas, brush: &ID2D1Brush, view: &PrefsView, row: &Row, (page, on, options): (Page, bool, bool), (index, held): (usize, bool), top: f32, k: f32, spots: &mut Vec<(D2D_RECT_F, Spot, bool)>, rests: f32) {
        let s = self.dpi_scale;
        let y = |v: f32| v * s;
        if held {
            // Over the others, so nothing may show through.
            let b = rect(y(LEFT + 3.0), y(top + 1.0), y(RIGHT - 3.0), y(top + PAGE_H - 1.0));
            self.ink(0x000000, 1.0);
            self.round_box(t, brush, b, 10.0);
            self.ink(0xFFFFFF, 0.18);
            self.round_box(t, brush, b, 10.0);
        }
        let (mid, home) = (top + PAGE_H / 2.0, page == Page::Home);
        let grip = Spot::Do(Action::TabGrip(index.wrapping_sub(1)));
        if !home {
            self.ink(0xFFFFFF, if held || view.hover.as_ref() == Some(&grip) { 0.9 } else { 0.35 });
            self.gfx.icon(t, Icon::Grip, y(LEFT + 15.0), y(mid), y(14.0), brush);
        }
        let wide = self.control_wide(row);
        self.words(t, brush, (LEFT + PAD + IN, RIGHT - PAD - wide - PAD), (top, PAGE_H), &row.name, &row.note, if on { 1.0 } else { 0.5 });
        if options {
            let spot = Spot::More(page);
            let b = rect(y(RIGHT - PAD - 40.0 - 14.0 - 78.0), y(mid - 14.0), y(RIGHT - PAD - 40.0 - 14.0), y(mid + 14.0));
            let hot = view.hover.as_ref() == Some(&spot);
            if hot {
                self.ink(0xFFFFFF, 0.12);
                self.round_box(t, brush, b, 7.0);
            }
            self.ink(0xFFFFFF, if hot { 1.0 } else { 0.7 });
            self.gfx.text(t, "Options", &self.gfx.fonts.artist, rect(b.left + y(8.0), b.top, b.right, b.bottom), brush);
            self.gfx.icon(t, if view.more == Some(page) { Icon::ChevronDown } else { Icon::ChevronRight }, b.right - y(13.0), y(mid), y(10.0), brush);
            spots.push((rect(b.left, y(rests + 8.0), b.right, y(rests + PAGE_H - 8.0)), spot, false));
        }
        if !home {
            sheet::switch(t, &self.brush, s, RIGHT - PAD, mid, k, 1.0);
            spots.push((rect(y(RIGHT - 64.0), y(rests), y(RIGHT), y(rests + PAGE_H)), Spot::Do(Action::TabToggle(page)), false));
            spots.push((rect(y(LEFT), y(rests), y(RIGHT - 64.0), y(rests + PAGE_H)), grip, false));
        }
    }

    /// Preview card on Settings > Wallpaper: 16:9 thumbnail + status + error/notice.
    unsafe fn draw_wall_preview(&self, t: &Canvas, brush: &ID2D1Brush, view: &PrefsView, top: f32, tall: f32, a: f32) {
        let (s, fonts) = (self.dpi_scale, &self.gfx.fonts);
        let y = |v: f32| v * s;
        let left = LEFT + PAD;
        let right = RIGHT - PAD;
        let (pw, ph) = (204.0, 114.0);
        let py = top + (tall - ph) / 2.0;
        let box_r = rect(y(left), y(py), y(left + pw), y(py + ph));

        // Frame background
        self.ink(0x000000, 0.35 * a);
        self.round_box(t, brush, box_r, 10.0);

        if let Some(prev) = self.wallpaper.preview.as_ref() {
            let mut cached = view.wall_bmp.borrow_mut();
            if cached.as_ref().is_none_or(|(id, _)| *id != prev.id) {
                *cached = gfx::picture(t.raw(), prev.px.as_ptr().cast(), prev.w, prev.h).ok().map(|b| (prev.id, b));
            }
            if let Some((_, bmp)) = cached.as_ref() {
                let how = D2D1_BITMAP_BRUSH_PROPERTIES {
                    extendModeX: D2D1_EXTEND_MODE_CLAMP,
                    extendModeY: D2D1_EXTEND_MODE_CLAMP,
                    interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                };
                let sx = (box_r.right - box_r.left) / prev.w.max(1) as f32;
                let sy = (box_r.bottom - box_r.top) / prev.h.max(1) as f32;
                let place = Matrix3x2 { M11: sx, M12: 0.0, M21: 0.0, M22: sy, M31: box_r.left, M32: box_r.top };
                if let Ok(bbrush) = t.raw().CreateBitmapBrush(bmp, Some(&how), None) {
                    bbrush.SetOpacity(a);
                    bbrush.SetTransform(&place);
                    t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: box_r, radiusX: y(10.0), radiusY: y(10.0) }, &bbrush);
                }
            }
        } else {
            *view.wall_bmp.borrow_mut() = None;
            self.ink(0xFFFFFF, 0.35 * a);
            self.gfx.icon(t, Icon::Wallpaper, (box_r.left + box_r.right) / 2.0, (box_r.top + box_r.bottom) / 2.0, y(26.0), brush);
        }

        // Subtle border around preview
        self.ink(0xFFFFFF, 0.14 * a);
        t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: box_r, radiusX: y(10.0), radiusY: y(10.0) }, brush, y(1.0), None);

        // Live video pill badge on preview
        if self.wallpaper.active_is_video() {
            let badge = rect(box_r.left + y(8.0), box_r.top + y(8.0), box_r.left + y(76.0), box_r.top + y(26.0));
            self.ink(0x000000, 0.65 * a);
            self.round_box(t, brush, badge, 6.0);
            self.ink(0x30D158, a);
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: badge.left + y(9.0), Y: (badge.top + badge.bottom) / 2.0 }, radiusX: y(3.0), radiusY: y(3.0) }, brush);
            self.ink(0xFFFFFF, 0.95 * a);
            self.gfx.text(t, "Live", &fonts.bubble_text, rect(badge.left + y(17.0), badge.top, badge.right - y(4.0), badge.bottom), brush);
        }

        // Info column on the right
        let tx = left + pw + 18.0;
        let title = if self.prefs.wall.path.is_empty() {
            "No wallpaper selected".to_string()
        } else {
            self.wallpaper.active_name()
        };
        self.ink(0xFFFFFF, 0.95 * a);
        self.gfx.text(t, &title, &fonts.pill, rect(y(tx), y(py + 6.0), y(right), y(py + 28.0)), brush);

        let state = if self.wallpaper.applying {
            "Applying wallpaper…".to_string()
        } else if !self.prefs.wall.on {
            if self.prefs.wall.path.is_empty() {
                "Pick a local image, video, or folder below to get started.".to_string()
            } else {
                "Wallpaper changer is off.".to_string()
            }
        } else {
            let target = if self.prefs.wall.sync_lock { "Desktop & Lock screen (synced)" } else { "Desktop only" };
            let kind = if self.wallpaper.active_is_video() { "Live video" } else { "Static image" };
            let fit = settings::WALL_FITS.get(self.prefs.wall.fit).copied().unwrap_or("Fill");
            format!("{kind} · {target} · {fit}")
        };
        self.ink(0xFFFFFF, 0.62 * a);
        self.gfx.text(t, &state, &fonts.bubble_text, rect(y(tx), y(py + 32.0), y(right), y(py + 68.0)), brush);

        if let Some(err) = self.wallpaper.error.as_deref().or(self.wallpaper.live_notice.as_deref()) {
            self.ink(MIC_ORANGE, 0.95 * a);
            self.gfx.text(t, err, &fonts.bubble_text, rect(y(tx), y(py + 70.0), y(right), y(py + ph)), brush);
        } else if self.wallpaper.is_folder() {
            let count = self.wallpaper.items.len();
            let every = settings::WALL_INTERVALS.get(self.prefs.wall.interval).map_or("Manual", |i| i.0);
            let detail = format!("Folder slideshow · {count} {} · {every}", if count == 1 { "item" } else { "items" });
            self.ink(0xFFFFFF, 0.45 * a);
            self.gfx.text(t, &detail, &fonts.bubble_text, rect(y(tx), y(py + 70.0), y(right), y(py + ph)), brush);
        }
    }

    /// The window layouts of your own, and the one that's being made. Where that is in the window, px.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_own(&self, t: &Canvas, brush: &ID2D1Brush, view: &PrefsView, row: &Row, made: Option<&Vec<tiles::Zone>>, big: (f32, f32), top: f32, a: f32, spots: &mut Vec<(D2D_RECT_F, Spot, bool)>) -> D2D_RECT_F {
        let (s, own) = (self.dpi_scale, &self.prefs.own_tiles);
        let y = |v: f32| v * s;
        let left = LEFT + PAD;
        self.ink(0xFFFFFF, 0.55 * a);
        self.gfx.text(t, &row.note, &self.gfx.fonts.bubble_text, rect(y(left), y(top + 10.0), y(RIGHT - PAD), y(top + 27.0)), brush);
        let parts = |zones: &[tiles::Zone], b: &D2D_RECT_F, space: f32, round: f32, shade: &dyn Fn(usize) -> f32| for (i, z) in zones.iter().enumerate() {
            self.ink(0xFFFFFF, shade(i) * a);
            self.round_box(t, brush, tiles::part_box(b, z, y(space)), round);
        };
        for i in 0..(own.len() + 1).min(tiles::MOST_OWN) {
            let x = left + i as f32 * (OWN.0 + 12.0);
            let b = rect(y(x), y(top + OWN_HEAD), y(x + OWN.0), y(top + OWN_HEAD + OWN.1));
            let hot = view.hover == Some(Spot::Own(i));
            match own.get(i) {
                Some(zones) => parts(zones, &b, 3.0, 5.0, &|_| if i == view.own { 0.5 } else if hot { 0.28 } else { 0.18 }),
                None => {
                    self.ink(0xFFFFFF, a * if hot { 0.14 } else { 0.07 });
                    self.round_box(t, brush, b, 8.0);
                    self.ink(0xFFFFFF, a * if hot { 1.0 } else { 0.6 });
                    self.gfx.icon(t, Icon::Plus, (b.left + b.right) / 2.0, (b.top + b.bottom) / 2.0, y(13.0), brush);
                }
            }
            spots.push((b, Spot::Own(i), false));
        }
        let Some(zones) = made else { return view.canvas };
        let at = top + OWN_HEAD + OWN.1 + PAD;
        let b = rect(y(left), y(at), y(left + big.0), y(at + big.1));
        let held = view.edge.as_ref().map(|e| tiles::Line { at: e.2, ..e.0 });
        let lit = held.or(match view.hover { Some(Spot::Edge(l)) => Some(l), _ => None });
        parts(zones, &b, 6.0, 8.0, &|i| if view.hover == Some(Spot::Part(i)) { 0.22 } else { 0.12 });
        if let Some(l) = lit {
            let on = |v: u16, from: f32, to: f32| from + (to - from) * v as f32 / 1000.0;
            let r = if l.upright { rect(on(l.at, b.left, b.right) - y(1.5), on(l.from, b.top, b.bottom) + y(6.0), on(l.at, b.left, b.right) + y(1.5), on(l.to, b.top, b.bottom) - y(6.0)) } else { rect(on(l.from, b.left, b.right) + y(6.0), on(l.at, b.top, b.bottom) - y(1.5), on(l.to, b.left, b.right) - y(6.0), on(l.at, b.top, b.bottom) + y(1.5)) };
            self.ink(0xFFFFFF, 0.95);
            self.round_box(t, brush, r, 1.5);
        }
        // Lines first: they're over the parts.
        for z in zones {
            let mid = |a: u16, b: u16| (a as f32 + b as f32) / 2.0;
            for (p, upright) in [((z[2] as f32, mid(z[1], z[3])), true), ((mid(z[0], z[2]), z[3] as f32), false)] {
                let Some(l) = tiles::line_at(zones, p, (1.0, 1.0)).filter(|l| l.upright == upright) else { continue };
                let c = tiles::part_box(&b, z, 0.0);
                let r = if upright { rect(c.right - y(7.0), c.top, c.right + y(7.0), c.bottom) } else { rect(c.left, c.bottom - y(7.0), c.right, c.bottom + y(7.0)) };
                spots.push((r, Spot::Edge(l), false));
            }
        }
        spots.extend(zones.iter().enumerate().map(|(i, z)| (tiles::part_box(&b, z, 0.0), Spot::Part(i), false)));
        for (i, (word, spot)) in [("Reset", Spot::Fresh), ("Remove", Spot::Gone)].into_iter().enumerate() {
            let (x, top) = (left + i as f32 * 92.0, at + big.1 + 12.0);
            let r = rect(y(x), y(top), y(x + 84.0), y(top + CONTROL_H));
            self.ink(0xFFFFFF, a * if view.hover.as_ref() == Some(&spot) { 0.2 } else { 0.12 });
            self.round_box(t, brush, r, 8.0);
            self.ink(0xFFFFFF, 0.95 * a);
            self.gfx.text(t, word, &self.gfx.fonts.choice, r, brush);
            spots.push((r, spot, false));
        }
        rect(b.left + MARGIN * s, b.top + MARGIN * s, b.right + MARGIN * s, b.bottom + MARGIN * s)
    }

    /// The choices of the list that's open, below its button or above it: what can be clicked there.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_list(&self, t: &Canvas, brush: &ID2D1Brush, view: &PrefsView, from: D2D_RECT_F, names: &[&'static str], chosen: usize, choose: fn(usize) -> Action) -> Vec<(D2D_RECT_F, Spot, bool)> {
        const ITEM: f32 = 28.0;
        let (s, fonts) = (self.dpi_scale, &self.gfx.fonts);
        let y = |v: f32| v * s;
        let wide = names.iter().map(|n| self.gfx.measure(n, &fonts.artist)).fold(0.0, f32::max) + y(56.0);
        let (wide, tall) = (wide.max(from.right - from.left), y(names.len() as f32 * ITEM + 8.0));
        let below = from.bottom + y(4.0) + tall <= y(H - 8.0);
        let top = if below { from.bottom + y(4.0) } else { from.top - y(4.0) - tall };
        let b = rect(from.right - wide, top, from.right, top + tall);
        let k = view.slides.get("list").map_or(1.0, |v| (v.value / 100.0).clamp(0.0, 1.0));
        let mut items = Vec::new();
        self.arriving(t, (k, (1.0 - k) * if below { -6.0 } else { 6.0 }), b, || {
            // Solid: what's under it isn't to be read through it.
            self.ink(0x000000, 1.0);
            self.round_box(t, brush, b, 10.0);
            self.ink(0xFFFFFF, 0.17);
            self.round_box(t, brush, b, 10.0);
            for (i, name) in names.iter().enumerate() {
                let r = rect(b.left + y(4.0), b.top + y(4.0 + i as f32 * ITEM), b.right - y(4.0), b.top + y(4.0 + (i + 1) as f32 * ITEM));
                let spot = Spot::Choose(choose(i));
                if view.hover.as_ref() == Some(&spot) {
                    self.ink(0xFFFFFF, 0.16);
                    self.round_box(t, brush, r, 7.0);
                }
                self.ink(0xFFFFFF, 0.95);
                self.gfx.text(t, name, &fonts.artist, rect(r.left + y(10.0), r.top, r.right, r.bottom), brush);
                if i == chosen {
                    self.gfx.icon(t, Icon::Check, r.right - y(15.0), (r.top + r.bottom) / 2.0, y(12.0), brush);
                }
                items.push((r, spot, false));
            }
        });
        items
    }

    unsafe fn prefs_move(&mut self, at: Option<(f32, f32)>) {
        let s = self.dpi_scale;
        let Some(view) = &mut self.prefs_view else { return };
        if let Some((hx, hy)) = view.held {
            // Where the pointer was as this was said: a place in the window, which moves.
            let Some((x, y)) = at else { return };
            let to = (view.placed.0 + x as i32 - hx, view.placed.1 + y as i32 - hy);
            if to != view.at {
                view.at = to;
                self.keep_going(); // there with the next frame: a mouse says a thousand times a second where it is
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
            return self.drag_page(from, grab, py);
        }
        let open = view.list.is_some();
        // While a list is open nothing under it is there.
        let found = at.and_then(|(x, y)| view.spots.iter().find(|(r, spot, _)| contains(r, x, y) && (!open || matches!(spot, Spot::Choose(_)))).cloned());
        let to = found.as_ref().map(|f| f.1.clone());
        if to == view.hover {
            return;
        }
        // A whole row is lit up, a little in from its box.
        let (row, by) = (found.filter(|f| f.2).map(|f| f.0), 4.0 * s);
        view.glide.to(row.map(|r| rect(r.left - MARGIN * s + by, r.top - MARGIN * s + by, r.right - MARGIN * s - by, r.bottom - MARGIN * s - by)));
        view.hover = to;
        self.prefs_changed();
    }

    /// A tab of the notch is dragged by `grab` px into its row; the pointer is at `py` in the window.
    unsafe fn drag_page(&mut self, from: usize, grab: f32, py: f32) {
        let (s, count) = (self.dpi_scale, self.prefs.order.len());
        let Some(view) = &mut self.prefs_view else { return };
        let top = (py / s - MARGIN - grab).clamp(page_top(1) - 6.0, page_top(count) + 6.0);
        if (top - page_top(from + 1)).abs() > 4.0 {
            view.pressed = None; // dragged, so it's no click
        }
        let to = place_of(top, count);
        let shift = |page: Page| format!("shift {}", settings::name(page));
        if to != from {
            // Those it goes past make room from where they are.
            for i in from.min(to)..=from.max(to) {
                if let Some(page) = self.prefs.order.get(i).copied().filter(|_| i != from) {
                    let was = view.slides.get(&shift(page)).map_or(0.0, |v| v.value);
                    let mut spring = Spring::new(was + if to > from { PAGE_H } else { -PAGE_H });
                    spring.set_target(0.0, MOVE);
                    view.slides.insert(shift(page), spring);
                }
            }
            self.prefs.reorder(from, to);
            view.moved = Some((to, grab));
        }
        if let Some(page) = self.prefs.order.get(to) {
            view.slides.insert(shift(*page), Spring::new(top - page_top(to + 1)));
        }
        self.prefs_changed();
    }

    unsafe fn prefs_down(&mut self, x: f32, y: f32) {
        self.prefs_fresh();
        self.prefs_move(Some((x, y)));
        let s = self.dpi_scale;
        let Some(view) = &mut self.prefs_view else { return };
        if view.list.is_some() && !matches!(view.hover, Some(Spot::Choose(_))) {
            // Beside a list that's open: that only closes it.
            (view.list, view.pressed) = (None, None);
            self.prefs_move(Some((x, y)));
            return self.prefs_changed();
        }
        view.pressed = view.hover.clone();
        view.finds = view.hover == Some(Spot::Find) || view.finds && !view.query.blank();
        view.glide.press(true);
        match view.hover {
            Some(Spot::Do(Action::TabGrip(i))) => {
                // The others are all as tall as each other then.
                if view.more.take().is_some() {
                    view.slides.retain(|k, _| !k.starts_with("fold"));
                }
                view.scroll = Spring::new(0.0);
                view.moved = Some((i, (y / s - MARGIN - page_top(i + 1)).clamp(0.0, PAGE_H)));
                SetCapture(view.sheet.hwnd);
            }
            Some(Spot::Slide(what)) => {
                let of = 9.0 * s;
                view.slid = view.spots.iter().find(|p| p.1 == Spot::Slide(what)).map(|(r, ..)| (what, (r.left + of, r.right - of)));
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
        self.prefs_fresh();
        let Some(view) = &mut self.prefs_view else { return };
        view.glide.press(false);
        if view.held.take().is_some() {
            let _ = ReleaseCapture();
            return self.prefs_changed(); // the box to search in may have lost the keyboard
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
        if let Some(page) = view.moved.and_then(|m| self.prefs.order.get(m.0)) {
            if let Some(shift) = view.slides.get_mut(&format!("shift {}", settings::name(*page))) {
                shift.set_target(0.0, MOVE);
            }
        }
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
            Some(Spot::Tab(tab)) => {
                if tab != view.tab || !view.query.blank() {
                    turn_to(view, tab);
                    if tab == Tab::Wallpaper {
                        self.wallpaper.refresh_system_flags();
                        self.wallpaper.ensure_preview(self.hwnd);
                    } else {
                        self.wallpaper.drop_preview();
                    }
                }
            }
            Some(Spot::Close) => return self.close_prefs(true),
            Some(Spot::Do(Action::CityBox)) => {
                let empty = field::Field::default;
                view.typed.get_or_insert_with(|| (Action::CityBox, empty()));
                view.finds = false;
            }
            Some(Spot::Do(action)) => self.act(action, x),
            Some(Spot::List(row)) => {
                view.list = Some(row);
                let mut comes = Spring::new(0.0);
                comes.set_target(100.0, spring::APPEAR);
                view.slides.insert("list".into(), comes);
                view.glide.to(None);
            }
            Some(Spot::Choose(action)) => {
                (view.list, view.hover) = (None, None);
                self.act(action, x);
            }
            Some(Spot::More(page)) => view.more = if view.more == Some(page) { None } else { Some(page) },
            Some(Spot::Go(i)) => {
                if let Some((tab, row)) = view.found.get(i).map(|f| (f.tab, f.row.clone())) {
                    return self.prefs_go(tab, row);
                }
            }
            Some(spot @ (Spot::Own(_) | Spot::Part(_) | Spot::Fresh | Spot::Gone)) => {
                let (own, wide) = (&mut self.prefs.own_tiles, view.wide);
                match spot {
                    Spot::Own(i) => {
                        if i >= own.len() {
                            own.push(vec![tiles::ALL]);
                        }
                        view.own = i;
                        view.show = Some("Custom layouts".into());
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
            Slide::Blur => return self.set_glass(|t| &mut t.blur, to),
            Slide::Vivid => return self.set_glass(|t| &mut t.vivid, to),
            Slide::Grain => return self.set_glass(|t| &mut t.grain, to),
            Slide::Bend => return self.set_glass(|t| &mut t.bend, to),
            Slide::Shine => return self.set_glass(|t| &mut t.shine, to),
            Slide::Delay => {
                self.prefs.hover_ms = settings::HOVER_MIN_MS + to * DELAY_STEP;
                return self.prefs_changed();
            }
            // As tall as the taskbar is the usual, and stays so if that changes.
            Slide::DockHeight => self.prefs.dock_h = Some(onepiece::HEIGHTS.start() + to).filter(|h| *h != usual).unwrap_or(0),
            Slide::DockLength => self.prefs.dock_len = if to == 0 { 0 } else { onepiece::LENGTHS.start() + to - 1 },
            Slide::WallVolume => {
                let to = to.min(100);
                if self.prefs.wall.volume != to {
                    self.prefs.wall.volume = to;
                    self.dragged.wall_audio = true;
                    self.keep_going();
                }
                return self.prefs_changed();
            }
        }
        if (h, len) != (self.prefs.dock_h, self.prefs.dock_len) {
            self.dragged.dock = true;
            self.keep_going();
        }
    }

    /// The transparency, as it's dragged: all that's glass is drawn in it at once.
    unsafe fn set_clear(&mut self, to: u32) {
        if std::mem::replace(&mut self.prefs.clear, to) != to {
            self.dragged.glass = true;
            self.keep_going();
        }
    }

    /// The same for the rest of how glass looks.
    unsafe fn set_glass(&mut self, what: fn(&mut glass::Tuning) -> &mut u32, to: u32) {
        if std::mem::replace(what(&mut self.prefs.tuning), to) != to {
            self.dragged.glass = true;
            self.keep_going();
        }
    }

    /// With the next frame: everything a slider changes, once, however many steps it went meanwhile.
    pub(crate) unsafe fn follow_sliders(&mut self) {
        let Dragged { glass, dock, wall_audio } = std::mem::take(&mut self.dragged);
        if glass {
            self.follow_looks();
            let _ = (self.draw_menu(), self.draw_start());
        }
        if dock {
            self.dock_changed();
            self.watch_windows(); // the strip is as tall as the dock
            self.prefs_changed();
        }
        if wall_audio {
            self.wallpaper.update_live_audio(&self.prefs.wall);
        }
    }

    unsafe fn prefs_wheel(&mut self, delta: i32) {
        // Not while something is dragged: it would slip away from under the pointer.
        let Some(view) = self.prefs_view.as_mut().filter(|v| v.far > 0.0 && v.held.is_none() && v.moved.is_none() && v.slid.is_none() && v.edge.is_none()) else { return };
        view.scroll.set_target((view.scroll.target - delta as f32 / 120.0 * 60.0).clamp(0.0, view.far), MOVE);
        // The rows move under a pointer that doesn't.
        view.glide.to(None);
        (view.hover, view.list) = (None, None);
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
            Part::Wall | Part::Overview => {
                if self.prefs.has(part) && behind::blind() {
                    behind::give_up(false); // it didn't work before: another try
                    self.prefs.glass.clear();
                    self.prefs.save();
                }
                self.update_key_catcher();
            }
            Part::Updates if self.prefs.has(part) => update::seek(self.hwnd),
            _ => {}
        }
        self.update_ticker();
        self.set_expanded(self.hovered);
        self.follow_looks();
    }

    /// Done typing a city: look for it.
    unsafe fn end_typed(&mut self, keep: bool) {
        let Some((_, field)) = self.prefs_view.as_mut().and_then(|v| v.typed.take()) else { return };
        // Nothing typed: it stays as it was. Clicked by mistake, most likely.
        if keep && !field.blank() {
            self.find_city(&field.text);
        }
        self.prefs_changed();
    }

    /// A key: for the city if that's being typed, else to look for a setting. Esc goes back one thing at a time.
    unsafe fn prefs_type(&mut self, c: u32) {
        /// Neither what's looked for nor a city's name is longer.
        const MOST: usize = 60;
        const ESC: u32 = 0x1B;
        let hwnd = self.hwnd;
        let Some(view) = self.prefs_view.as_mut().filter(|v| !v.pour.closing()) else { return };
        if view.list.take().is_some() && c == ESC {
            return self.prefs_changed();
        }
        if let Some((_, field)) = &mut view.typed {
            let was = field.clone();
            match field.key(c, || clip::clipboard_text(hwnd)) {
                field::Typed::Enter => return self.end_typed(true),
                field::Typed::Escape => return self.end_typed(false),
                _ => {}
            }
            if field.text.chars().count() > MOST {
                *field = was;
            }
            return self.prefs_changed();
        }
        if c == ESC && view.query.blank() {
            return self.close_prefs(true);
        }
        if view.query.blank() && !view.finds && (c <= 0x20 && c != 0x16) {
            return; // a space, Enter or the like doesn't begin it
        }
        let was = view.query.clone();
        match view.query.key(c, || clip::clipboard_text(hwnd)) {
            field::Typed::Enter => {
                if let Some((tab, row)) = view.found.first().map(|f| (f.tab, f.row.clone())) {
                    self.prefs_go(tab, row);
                }
                return;
            }
            field::Typed::Escape => view.query = Default::default(),
            _ => {}
        }
        if view.query.text.chars().count() > MOST {
            view.query = was;
        }
        (view.finds, view.hover) = (true, None);
        (view.scroll, view.far) = (Spring::new(0.0), 0.0);
        view.glide.to(None);
        self.find_again();
        self.prefs_changed();
    }

    /// What's looked for was changed. Not with each frame: it takes a look at the sign-ins of the AI tools.
    unsafe fn find_again(&mut self) {
        let Some(query) = self.prefs_view.as_ref().map(|v| v.query.text.clone()) else { return };
        let found = self.find_rows(&query);
        if let Some(view) = &mut self.prefs_view {
            view.found = found;
        }
    }
}

/// Another page, from its top; what was looked for is done with.
fn turn_to(view: &mut PrefsView, tab: Tab) {
    (view.tab, view.scroll) = (tab, Spring::new(0.0));
    (view.query, view.found, view.finds) = (Default::default(), Vec::new(), false);
    (view.list, view.more, view.hover) = (None, None, None);
    // What folds there is as it is, not on its way.
    view.slides.retain(|k, _| !k.starts_with("fold"));
    view.pour.again();
    view.glide.to(None);
}

/// Which of the notch's tabs row `i` is, Home being 0.
fn nth_page(rows: &[Row], i: usize) -> usize {
    rows[..i].iter().filter(|r| matches!(r.control, Control::Page(..))).count()
}

/// How wide each of some choices side by side is, by the widest.
fn choice_wide(widest: f32) -> f32 {
    (widest + 26.0).max(72.0)
}

/// Before a line of the release notes, for "New" or "Fixed".
const NEWS_TAG: f32 = 50.0;

/// What Start's layouts look like: boxes, by left and width in hundredths of the picture and top and height in design px.
const PICTURES: [&[[f32; 4]]; start::LOOKS.len()] = [
    &[[14.0, 16.0, 12.0, 14.0], [34.0, 16.0, 12.0, 14.0], [54.0, 16.0, 12.0, 14.0], [74.0, 16.0, 12.0, 14.0], [14.0, 42.0, 12.0, 14.0], [34.0, 42.0, 12.0, 14.0], [54.0, 42.0, 12.0, 14.0], [74.0, 42.0, 12.0, 14.0]],
    &[[14.0, 14.0, 72.0, 6.0], [14.0, 26.0, 72.0, 6.0], [14.0, 38.0, 72.0, 6.0], [14.0, 50.0, 44.0, 6.0]],
    &[[14.0, 12.0, 34.0, 21.0], [52.0, 12.0, 34.0, 21.0], [14.0, 39.0, 34.0, 21.0], [52.0, 39.0, 34.0, 21.0]],
    &[[14.0, 12.0, 24.0, 48.0], [44.0, 12.0, 42.0, 10.0], [44.0, 31.0, 42.0, 10.0], [44.0, 50.0, 42.0, 10.0]],
];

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
