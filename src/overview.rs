//! Windows+Tab (Settings > Window management > Windows + Tab): all windows of this desktop at once, live, and the
//! desktops there are, instead of Windows' own Task View (user, 27 Dec 2026: "build both ... ship with A as
//! default and B as an option"). It stays open when the keys are let go, and has the keyboard: typing
//! finds a window.
//!
//! Two looks. Panorama: rows of cards on Alt+Tab's wall, which turns once there are more than fit, and
//! goes round without an end. Spread: each window goes from where it is to a place of its own, and back
//! again; nothing covers anything. What both are made of is in pane.rs, the desktops are in desks.rs.
//!
//! keys.rs catches the keys; where it can't (over an administrator's window), and when Task View is opened
//! by three fingers or its button, Windows' own opens and ours goes in its place (switcher.rs).

use super::*;
use desks::Desks;
use pane::*;
use sheet::Sheet;
use wall::Card;
use windows::core::HSTRING;
use windows::Win32::Graphics::Dwm::*;
use windows::UI::Composition::{ContainerVisual, RectangleClip, Visual};
use windows_numerics::Vector3;

pub(crate) const LOOKS: [&str; 2] = ["Panorama", "Spread"];
const SPREAD: usize = 1;

pub(crate) const OVER_TIMER: usize = 34;
const LOOK_MS: u32 = 30;
/// Windows' own is closed by Esc, now and again until it has, and for so many looks at most.
const ESC_EVERY: u32 = 7;
const LOOKS_MOST: u32 = 45;
/// What's typed until ours has the keyboard is kept no longer, ms.
pub(crate) const HOLD_MS: u64 = 1400;

/// Everything is measured as on a screen of 1600 by 900.
const DRAWN: (f32, f32) = (1600.0, 900.0);
/// Panorama's cards by how many rows there are: how wide, of the screen, and what's between rows.
const PARTS: [f32; 3] = [0.29, 0.24, 0.17];
const BETWEEN: [f32; 3] = [0.0, 58.0, 48.0];
/// So many strips make each look bent; every one costs time.
const STRIPS: [usize; 3] = [12, 8, 6];
/// The middle of its wall, of the screen's height; more than so many columns don't fit.
const MIDDLE: f32 = 0.43;
const FIT: usize = 4;
/// The chosen one comes so far towards you.
const LIFT: f32 = 26.0;
const FROM: f32 = 0.94;
const TO: f32 = 1.06;
/// The strip: a desktop's picture is so tall; around, between, and below it for the name.
const TILE: f32 = 84.0;
const PAD: (f32, f32) = (22.0, 18.0);
const GAP: f32 = 16.0;
const APART: f32 = 14.0;
/// Names, design px: a line, and the widest there is.
const LINE: f32 = 26.0;
const LONG: f32 = 340.0;
const CLOSE: f32 = 36.0;
/// Further than this with the button down is dragging.
const DRAGS: f32 = 8.0;

/// A window in it.
struct One {
    card: Card,
    /// Where it is on this screen, px, or would be; and from the top, how many are over it.
    place: D2D_RECT_F,
    minimised: bool,
    z: usize,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Window(usize),
    Close(usize),
    Desk(usize),
    New,
    Xbox,
}

pub(crate) struct Overview {
    /// Panorama's wall, or Spread's tiles.
    view: View,
    /// As you were in them, the one you're in first.
    all: Vec<One>,
    inside: bool,
    /// What's typed, those that fit it, and which of these is chosen.
    typed: String,
    fit: Vec<usize>,
    on: usize,
    /// The window you were in.
    front: HWND,
    leaves: bool,
    /// Windows' own is on its way out, and we haven't got the keyboard yet: how often we've looked.
    theirs: Option<u32>,
    hover: Option<Spot>,
    /// Where the pointer was last: Windows says so again whenever a window comes under it.
    pointer: (f32, f32),
    pressed: Option<(Option<Spot>, (f32, f32))>,
    /// A window is being dragged, and over which desktop it is.
    drag: Option<(usize, Option<Spot>)>,
    /// Windows that were told to close, and when.
    closing: Vec<(isize, Instant)>,
    desks: Desks,
    strip: Strip,
    /// Each window's name twice: plain, and as it's chosen, with its title.
    names: Sheet,
    says: (Sheet, Visual),
    cross: (Sheet, Visual),
    /// Over the windows: fades with the glass, also where they don't.
    over: ContainerVisual,
    pane: Pane,
}

enum View {
    Panorama(Panorama),
    Spread(Spread),
}

struct Panorama {
    how: Rows,
    stage: ContainerVisual,
    _pictures: Vec<Picture>,
    /// Which of `fit`, and what moves of it.
    cards: Vec<(usize, ContainerVisual, [Visual; 2])>,
    to: i32,
    /// Where the wall is, in hundredths of a column, for the pointer.
    pos: Spring,
    since: Instant,
}

#[derive(Default)]
struct Spread {
    /// By window, as in `Overview::all`.
    tiles: Vec<Tile>,
    ring: Option<Ring>,
}

struct Tile {
    visual: ContainerVisual,
    clip: RectangleClip,
    _picture: Picture,
    /// The same as large as it stands there, and how large that is: the other, made smaller, loses thin lines.
    small: Option<(Visual, Picture, (i32, i32))>,
    window: HWND,
    label: ContainerVisual,
    names: [Visual; 2],
    /// How large it is as it is.
    size: (f32, f32),
    /// Where it stands, and in which row.
    at: Option<(D2D_RECT_F, usize)>,
}

/// The desktops, at the bottom in Panorama; in Spread the notch grows into it.
struct Strip {
    sheet: Sheet,
    all: ContainerVisual,
    minis: ContainerVisual,
    _pictures: Picture,
    at: (f32, f32),
    tiles: Vec<(Spot, D2D_RECT_F)>,
}

// ---- Where things are

/// How Panorama's cards stand.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Rows {
    rows: usize,
    cols: usize,
    card: (f32, f32),
    gap: f32,
    /// So many columns has the wall, each there more than once if it takes that to go round without an end.
    places: usize,
    past: f32,
    middle: (f32, f32),
}

fn rows_for(n: usize, (w, h): (f32, f32), shape: f32, u: f32) -> Rows {
    let rows = match n {
        0..=3 => 1,
        4..=6 => 2,
        _ => 3,
    };
    let (cols, gap) = (n.div_ceil(rows).max(1), BETWEEN[rows - 1] * u);
    // At the sides they're nearer, and so taller: they stay on the screen there. Those further out than the
    // ones beside the middle do only if the wall stands still.
    let far = if cols > FIT { 1.0 } else { (cols - 1) as f32 / 2.0 };
    let nearest = point(far * STEP + WIDE / 2.0, 1.0).1;
    let tallest = ((h * MIDDLE - 10.0 * u) * nearest - gap * (rows - 1) as f32 / 2.0) * 2.0 / rows as f32;
    let wide = (w * PARTS[rows - 1]).min(tallest * shape).round();
    let past = past(wide / w);
    Rows { rows, cols, card: (wide, (wide / shape).round()), gap, places: if cols > FIT { places(cols, past) } else { cols }, past, middle: ((w / 2.0).round(), (h * MIDDLE).round()) }
}

impl Rows {
    fn turns(&self) -> bool {
        self.cols > FIT
    }

    /// How far below the middle a card is: column by column, each about the middle.
    fn row(&self, i: usize, n: usize) -> f32 {
        let there = (n - i / self.rows * self.rows).min(self.rows);
        ((i % self.rows) as f32 - (there - 1) as f32 / 2.0) * (self.card.1 + self.gap)
    }

    /// From one card to the next: which, and how many columns on that is.
    fn step(&self, on: usize, n: usize, dx: i32, dy: i32) -> (usize, i32) {
        if n == 0 {
            return (0, 0);
        }
        let (col, row) = (on / self.rows, on % self.rows);
        let to = (col as i32 + dx).rem_euclid(self.cols as i32) as usize;
        let last = (n - 1).min(to * self.rows + self.rows - 1);
        ((to * self.rows + (row as i32 + dy).clamp(0, self.rows as i32 - 1) as usize).min(last), dx)
    }

    /// The one after it or before it, and how many columns on that is.
    fn next(&self, on: usize, n: usize, by: i32) -> (usize, i32) {
        let to = on as i32 + by;
        let round = to.div_euclid(n as i32);
        let to = to.rem_euclid(n as i32) as usize;
        (to, (to / self.rows) as i32 - (on / self.rows) as i32 + round * self.cols as i32)
    }

    /// Which card is there, `x` and `y` px from the middle of the wall.
    fn at(&self, (x, y): (f32, f32), pos: f32, n: usize) -> Option<usize> {
        (0..self.places).find_map(|p| {
            let middle = away(p, pos, self.places) * STEP;
            let edge = |t: f32| point(t.clamp(-1.57, 1.57), self.card.0);
            let ((x0, w0), (x1, w1)) = (edge(middle - WIDE / 2.0), edge(middle + WIDE / 2.0));
            let along = (x - x0 / w0) / (x1 / w1 - x0 / w0).max(1.0);
            if !(0.0..=1.0).contains(&along) {
                return None;
            }
            let y = y * (w0 + (w1 - w0) * along);
            let first = p % self.cols * self.rows;
            (first..(first + self.rows).min(n)).find(|i| (y - self.row(*i, n)).abs() <= self.card.1 / 2.0)
        })
    }

    /// A card's right upper corner, from the middle of the wall.
    fn corner(&self, i: usize, pos: f32, n: usize) -> (f32, f32) {
        let nearest = (0..self.places).filter(|p| p % self.cols == i / self.rows).map(|p| away(p, pos, self.places)).min_by(|a, b| a.abs().total_cmp(&b.abs())).unwrap_or(0.0);
        let (x, w) = point(nearest * STEP + WIDE / 2.0, self.card.0);
        (x / w, (self.row(i, n) - self.card.1 / 2.0) / w)
    }
}

/// Places for Spread's windows (how large each is, and where its middle): in rows, about where they were. Rows
/// are as tall as each other; in them a small window stays somewhat smaller than a large one.
pub(crate) fn spread(list: &[((f32, f32), (f32, f32))], area: D2D_RECT_F, name: f32, gap: f32) -> Vec<(D2D_RECT_F, usize)> {
    let n = list.len();
    let tallest = list.iter().map(|w| w.0 .1).fold(1.0, f32::max);
    let share = |i: usize| 0.74 + 0.26 * list[i].0 .1 / tallest;
    let slim = |i: usize| list[i].0 .0.max(1.0) / list[i].0 .1.max(1.0);
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let mut down: Vec<usize> = (0..n).collect();
    down.sort_by(|a, b| list[*a].1 .1.total_cmp(&list[*b].1 .1));
    let mut best: Option<(f32, Vec<Vec<usize>>)> = None;
    for count in 1..=n.min(4) {
        let mut from = 0;
        let rows: Vec<Vec<usize>> = (1..=count)
            .map(|r| {
                let to = (r * n + count / 2) / count;
                let mut row = down[from..to].to_vec();
                row.sort_by(|a, b| list[*a].1 .0.total_cmp(&list[*b].1 .0));
                from = to;
                row
            })
            .collect();
        let mut tall = (h - name * count as f32 - gap * (count - 1) as f32) / count as f32;
        for row in &rows {
            tall = tall.min((w - gap * row.len().saturating_sub(1) as f32) / row.iter().map(|i| share(*i) * slim(*i)).sum::<f32>().max(0.01));
        }
        // None gets nearly as large as it is: that it's an overview has to be seen.
        for i in 0..n {
            tall = tall.min(list[i].0 .1 * 0.66 / share(i));
        }
        if best.as_ref().is_none_or(|b| tall > b.0) {
            best = Some((tall, rows));
        }
    }
    let mut out = vec![(D2D_RECT_F::default(), 0); n];
    let Some((tall, rows)) = best else { return out };
    let mut y = area.top + (h - (tall + name + gap) * rows.len() as f32 + gap) / 2.0;
    for (r, row) in rows.iter().enumerate() {
        let wide = |i: usize| share(i) * tall * slim(i);
        let mut x = area.left + (w - row.iter().map(|i| wide(*i)).sum::<f32>() - gap * row.len().saturating_sub(1) as f32) / 2.0;
        for i in row {
            let (ww, hh) = (wide(*i), share(*i) * tall);
            out[*i] = (rect(x.round(), (y + (tall - hh) / 2.0).round(), (x + ww).round(), (y + (tall + hh) / 2.0).round()), r);
            x += ww + gap;
        }
        y += tall + name + gap;
    }
    out
}

/// From one of Spread's windows to the one beside, above or below it. Stays if there's none.
pub(crate) fn beside(at: &[(D2D_RECT_F, usize)], on: usize, dx: i32, dy: i32) -> usize {
    let Some(from) = at.get(on) else { return 0 };
    let middle = |r: &D2D_RECT_F| (r.left + r.right) / 2.0;
    let how_far = |i: &usize| {
        let (r, row) = &at[*i];
        let (x, y) = (middle(r) - middle(&from.0), *row as i32 - from.1 as i32);
        let there = if dx != 0 { y == 0 && x * dx as f32 > 0.0 } else { y * dy > 0 };
        there.then(|| if dx != 0 { x.abs() } else { y.abs() as f32 * 1e6 + x.abs() })
    };
    (0..at.len()).filter_map(|i| Some((i, how_far(&i)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map_or(on, |b| b.0)
}

/// The strip's tiles from its left upper corner on, and how large it is. `shape`: the screen's; `most`: no
/// wider than that.
fn tiles(desks: usize, xbox: bool, shape: f32, u: f32, below: f32, most: f32) -> ((f32, f32), Vec<(Spot, D2D_RECT_F)>) {
    let n = desks + 1 + xbox as usize;
    let wide = |u: f32| (2.0 * PAD.0 + n as f32 * TILE * shape + (n - 1) as f32 * GAP + if xbox { APART } else { 0.0 }) * u;
    let u = if wide(u) > most { u * most / wide(u) } else { u };
    let mut x = PAD.0 * u;
    let spots = (0..desks).map(Spot::Desk).chain([Spot::New]).chain(xbox.then_some(Spot::Xbox));
    let all = spots
        .map(|spot| {
            x += if spot == Spot::Xbox { APART * u } else { 0.0 };
            let r = rect(x.round(), (PAD.1 * u).round(), (x + TILE * shape * u).round(), ((PAD.1 + TILE) * u).round());
            x += (TILE * shape + GAP) * u;
            (spot, r)
        })
        .collect();
    ((wide(u).ceil(), ((PAD.1 + TILE + below) * u).ceil()), all)
}

fn within(r: &D2D_RECT_F, (x, y): (f32, f32)) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// Those that have what's typed in their name or title.
fn fitting<'a>(all: impl Iterator<Item = (&'a str, &'a str)>, typed: &str) -> Vec<usize> {
    let typed = typed.trim().to_lowercase();
    all.enumerate().filter(|(_, (name, title))| format!("{name} {title}").to_lowercase().contains(&typed)).map(|(i, _)| i).collect()
}

// ---- What it does

impl App {
    /// Windows+Tab: open it, or close it again. `theirs`: Windows' own has opened, and is to go.
    pub(crate) unsafe fn toggle_overview(&mut self, theirs: bool) {
        match &mut self.overview {
            Some(o) if !o.leaves && theirs => {
                o.theirs = Some(0);
                SetTimer(Some(self.hwnd), OVER_TIMER, LOOK_MS, None);
                return;
            }
            Some(o) if !o.leaves => {
                self.close_overview(true);
                return keys::let_go(true); // what's typed from now on is for that window
            }
            Some(_) => self.overview_gone(),
            None => {}
        }
        if self.desk.is_none() {
            keys::let_go(true);
            return theirs_again();
        }
        self.close_grab();
        self.close_menu(true);
        self.close_start(true); // the window you were in is in front again
        self.close_assist(true);
        self.wall_back();
        self.peek.want(None);
        self.try_calls();
        let made = self.new_overview(theirs);
        match made {
            Ok(o) => self.overview = Some(o),
            Err(_) => {
                keys::let_go(false);
                keys::take_overview(false); // Windows' own from now on, until something changes
                return theirs_again();
            }
        }
        self.in_use();
        if self.arrange(true).is_err() {
            self.overview_gone();
            keys::let_go(false);
            keys::take_overview(false);
            return theirs_again();
        }
        let Some(o) = &self.overview else { return };
        let _ = o.pane.come();
        if theirs {
            SetTimer(Some(self.hwnd), OVER_TIMER, LOOK_MS, None);
            self.overview_tick();
        } else {
            keys::nudge();
            let _ = SetForegroundWindow(o.pane.hwnd);
            keys::let_go(GetForegroundWindow() == o.pane.hwnd);
        }
    }

    unsafe fn new_overview(&self, theirs: bool) -> Result<Overview> {
        let s = self.dpi_scale;
        let look = self.prefs.overview.min(LOOKS.len() - 1);
        let (cards, inside) = self.cards();
        let front = if theirs { HWND(cards.first().filter(|_| inside).map_or(0, |c| c.window) as *mut _) } else { GetForegroundWindow() };
        let pane = self.new_pane(w!("OpenNotchOverview"), overview_proc, true, look != SPREAD, None)?;
        let lie: Vec<isize> = dock::every().into_iter().map(|w| w.0 .0 as isize).collect();
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY), &mut info);
        let all: Vec<One> = cards.into_iter().map(|card| {
            let window = HWND(card.window as *mut _);
            One { place: place_of(window, &pane, &info), minimised: IsIconic(window).as_bool(), z: lie.iter().position(|w| *w == card.window).unwrap_or(usize::MAX), card }
        }).collect();
        let (c, maker, u) = (&pane.maker.c, &pane.maker, unit(&pane));
        let over = c.CreateContainerVisual()?;
        let (w, h) = pane.size();
        if look != SPREAD {
            // It grows as it comes.
            pane.state.InsertScalar(&HSTRING::from("from"), FROM)?;
            pane.all.SetCenterPoint(Vector3 { X: w / 2.0, Y: h * MIDDLE, Z: 0.0 })?;
            follows(maker, &pane.state, &pane.all, "Scale", "Vector3(s.from + (1.0 - s.from) * s.on, s.from + (1.0 - s.from) * s.on, 1.0)")?;
        }
        let names = drawn_only(((LONG * s) as i32, ((LINE * s) as i32 * 2 * all.len() as i32).max(1)))?;
        let sheet = |size: (f32, f32)| -> Result<(Sheet, Visual)> {
            let sheet = drawn_only((size.0 as i32, size.1 as i32))?;
            let shows = behind::drawn_on(maker, sheet.hwnd, rect(0.0, 0.0, size.0, size.1))?;
            Ok((sheet, shows))
        };
        let says = sheet((640.0 * s, 44.0 * s))?;
        let cross = sheet(((CLOSE * u).ceil(), (CLOSE * u).ceil()))?;
        cross.1.SetOpacity(0.0)?;
        let desks = desks::read();
        let strip = self.new_strip(&pane, &desks, look == SPREAD)?;
        let view = if look == SPREAD { View::Spread(Spread::default()) } else { View::Panorama(Panorama { how: rows_for(0, (w, h), 1.6, u), stage: c.CreateContainerVisual()?, _pictures: Vec::new(), cards: Vec::new(), to: 0, pos: Spring::new(0.0), since: Instant::now() }) };
        for v in [&says.1, &cross.1] {
            over.Children()?.InsertAtTop(v)?;
        }
        over.Children()?.InsertAtBottom(&strip.all)?;
        if look == SPREAD {
            follows(maker, &pane.state, &over, "Opacity", "Clamp(s.on, 0.0, 1.0)")?;
        }
        let on = if inside && all.len() > 1 { 1 } else { 0 };
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let pointer = ((p.x - pane.screen.left) as f32, (p.y - pane.screen.top) as f32);
        let mut new = Overview { view, fit: (0..all.len()).collect(), all, inside, typed: String::new(), on, front, leaves: false, theirs: theirs.then_some(0), hover: None, pointer, pressed: None, drag: None, closing: Vec::new(), desks, strip, names, says, cross, over, pane };
        self.write_cross(&new, false);
        self.write_strip(&new);
        new.fill_strip()?;
        if let View::Spread(_) = new.view {
            new.make_tiles()?;
        }
        new.pane.all.Children()?.InsertAtTop(&new.over)?;
        Ok(new)
    }

    unsafe fn new_strip(&self, pane: &Pane, desks: &Desks, spread: bool) -> Result<Strip> {
        let ((w, h), u, c) = (pane.size(), unit(pane), &pane.maker.c);
        let (size, tiles) = tiles(desks.ids.len(), desks::xbox(), (w / h).clamp(1.2, 2.4), u, if spread { 40.0 } else { PAD.1 }, w * 0.92);
        let sheet = drawn_only((size.0 as i32, size.1 as i32))?;
        let (all, minis) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        all.SetSize(Vector2 { X: size.0, Y: size.1 })?;
        all.Children()?.InsertAtTop(&behind::drawn_on(&pane.maker, sheet.hwnd, rect(0.0, 0.0, size.0, size.1))?)?;
        all.Children()?.InsertAtTop(&minis)?;
        let at = (((w - size.0) / 2.0).round(), if spread { 0.0 } else { (h - size.1 - 26.0 * u).round() });
        all.SetOffset(Vector3 { X: at.0, Y: at.1, Z: 0.0 })?;
        if spread {
            // It grows out of the notch, if that's at the top, or out of the screen's edge.
            let notch = if self.prefs.edge == Edge::Top { (self.width.target * self.dpi_scale, self.height.target * self.dpi_scale) } else { (210.0 * u, 0.0) };
            let (side, round) = (((size.0 - notch.0) / 2.0).max(0.0), Vector2 { X: 26.0 * u, Y: 26.0 * u });
            let clip = c.CreateRectangleClipWithSidesAndRadius(0.0, 0.0, size.0, size.1, Vector2::default(), Vector2::default(), round, round)?;
            for (what, from, to) in [("Left", side, 0.0), ("Right", size.0 - side, size.0), ("Bottom", notch.1.min(size.1), size.1)] {
                follows(&pane.maker, &pane.state, &clip, what, &format!("{from:?} + {:?} * s.on", to - from))?;
            }
            all.SetClip(&clip)?;
        } else {
            follows(&pane.maker, &pane.state, &all, "Offset.Y", &format!("{:?} - {:?} * s.on", h, h - at.1))?;
        }
        Ok(Strip { sheet, all, minis, _pictures: Picture(Vec::new()), at, tiles })
    }

    /// The black behind the desktops, their names, and the two buttons.
    unsafe fn write_strip(&self, o: &Overview) {
        let (sheet, fonts, u) = (&o.strip.sheet, &self.gfx.fonts, unit(&o.pane));
        let (w, h) = (sheet.size.0 as f32, sheet.size.1 as f32);
        let over = o.drag.map_or(o.hover, |d| d.1);
        let drawn = self.on_sheet(sheet, |t, brush| {
            self.ink(0x000000, 1.0);
            sheet::round_box(t, brush, rect(0.0, if o.spreads() { -40.0 * u } else { 0.0 }, w, h), 28.0 * u);
            for (spot, r) in &o.strip.tiles {
                let hot = over == Some(*spot);
                let (round, by) = (10.0 * u, |n: f32| rect(r.left - n * u, r.top - n * u, r.right + n * u, r.bottom + n * u));
                if *spot == Spot::Desk(o.desks.now) || hot && matches!(spot, Spot::Desk(_)) {
                    self.ink(0xFFFFFF, if hot && *spot != Spot::Desk(o.desks.now) { 0.55 } else { 1.0 });
                    sheet::round_box(t, brush, by(5.0), round + 5.0 * u);
                    self.ink(0x000000, 1.0);
                    sheet::round_box(t, brush, by(2.5), round + 2.5 * u);
                }
                self.ink(0xFFFFFF, if hot { 0.24 } else { 0.13 });
                sheet::round_box(t, brush, *r, round);
                let (x, y) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
                self.ink(0xFFFFFF, 0.9);
                let name = match spot {
                    Spot::Desk(i) => o.desks.names[*i].as_str(),
                    Spot::New => {
                        self.gfx.icon(t, Icon::Plus, x, y, 26.0 * u, brush);
                        ""
                    }
                    _ => {
                        self.gfx.icon(t, Icon::Pad, x, y, 34.0 * u, brush);
                        "Xbox mode"
                    }
                };
                if o.spreads() {
                    self.ink(0xFFFFFF, 0.72);
                    self.gfx.rich(t, name, &fonts.small_center, rect(r.left, r.bottom + 6.0 * u, r.right, h - 6.0 * u), brush);
                }
            }
        });
        let _ = drawn.and_then(|_| sheet.show(None, 1.0));
    }

    /// Each window's names; `most`: how much room there is for them, px.
    unsafe fn write_overview_names(&self, o: &Overview, most: impl Fn(usize) -> f32) {
        let (s, fonts, w) = (self.dpi_scale, &self.gfx.fonts, o.names.size.0 as f32);
        let line = (LINE * s) as i32 as f32;
        let drawn = self.on_sheet(&o.names, |t, brush| {
            for (i, one) in o.all.iter().enumerate() {
                let most = most(i).min(w);
                let chosen = if one.card.title.is_empty() { one.card.name.clone() } else { format!("{}  ·  {}", one.card.name, one.card.title) };
                for (j, (text, font, ink)) in [(&one.card.name, &fonts.artist, 0.85), (&chosen, &fonts.pill, 1.0)].into_iter().enumerate() {
                    let (wide, top) = ((self.gfx.measure(text, font) + 2.0).min(most), line * (i * 2 + j) as f32);
                    self.ink(0xFFFFFF, ink);
                    self.gfx.rich(t, text, font, rect((w - wide) / 2.0, top, (w + wide) / 2.0, top + line), brush);
                }
            }
        });
        let _ = drawn.and_then(|_| o.names.show(None, 1.0));
    }

    unsafe fn write_cross(&self, o: &Overview, hot: bool) {
        let (size, u) = (o.cross.0.size.0 as f32, unit(&o.pane));
        let drawn = self.on_sheet(&o.cross.0, |t, brush| {
            self.ink(if hot { DAY_RED } else { 0x000000 }, 1.0);
            sheet::round_box(t, brush, rect(0.0, 0.0, size, size), size / 2.0);
            self.ink(0xFFFFFF, 1.0);
            self.gfx.icon(t, Icon::Close, size / 2.0, size / 2.0, 15.0 * u, brush);
        });
        let _ = drawn.and_then(|_| o.cross.0.show(None, 1.0));
    }

    /// What's typed, or that there's nothing to show.
    unsafe fn write_says(&self, o: &Overview) {
        let (s, u, fonts) = (self.dpi_scale, unit(&o.pane), &self.gfx.fonts);
        let ((w, h), size) = (o.pane.size(), (o.says.0.size.0 as f32, o.says.0.size.1 as f32));
        let none = o.fit.is_empty();
        let text = if none && o.typed.is_empty() { "No open windows here".to_string() } else if none { format!("Nothing called \u{201C}{}\u{201D}", o.typed) } else { o.typed.clone() };
        let drawn = self.on_sheet(&o.says.0, |t, brush| {
            if text.is_empty() {
                return;
            }
            let wide = (self.gfx.measure(&text, &fonts.title) + 2.0).min(size.0 - 44.0 * s);
            let r = rect((size.0 - wide) / 2.0, 0.0, (size.0 + wide) / 2.0, size.1);
            if !none {
                self.ink(0x000000, 1.0);
                sheet::round_box(t, brush, rect(r.left - 22.0 * s, 2.0 * s, r.right + 22.0 * s, size.1 - 2.0 * s), size.1 / 2.0);
            }
            self.ink(0xFFFFFF, 1.0);
            self.gfx.rich(t, &text, &fonts.title, r, brush);
        });
        let top = if none { h * 0.46 } else if o.spreads() { o.strip.sheet.size.1 as f32 + 10.0 * u } else { 24.0 * u };
        let _ = o.says.1.SetOffset(Vector3 { X: ((w - size.0) / 2.0).round(), Y: top.round(), Z: 0.0 });
        let _ = drawn.and_then(|_| o.says.0.show(None, 1.0));
    }

    /// Put everything where it belongs now: as it opens, and when there are other windows to show.
    unsafe fn arrange(&mut self, opens: bool) -> Result<()> {
        let Some(mut o) = self.overview.take() else { return Ok(()) };
        let (s, u, (w, h)) = (self.dpi_scale, unit(&o.pane), o.pane.size());
        self.write_says(&o);
        let put = if o.spreads() {
            let top = o.strip.sheet.size.1 as f32 + 30.0 * u + if o.typed.is_empty() { 0.0 } else { 40.0 * s };
            let many = o.fit.len() > 8;
            let list: Vec<_> = o.fit.iter().map(|i| {
                let (one, size) = (&o.all[*i], o.size_of_tile(*i));
                (size, ((one.place.left + one.place.right) / 2.0, (one.place.top + one.place.bottom) / 2.0))
            }).collect();
            let places = spread(&list, rect(64.0 * u, top, w - 64.0 * u, h - if many { 26.0 } else { 44.0 } * u), (LINE + 10.0) * s, if many { 24.0 } else { 34.0 } * u);
            let at = |i: usize| o.fit.iter().position(|f| *f == i).map(|p| places[p]);
            let wide: Vec<f32> = (0..o.all.len()).map(|i| at(i).map_or(0.0, |p| p.0.right - p.0.left + 20.0 * u)).collect();
            let at: Vec<_> = (0..o.all.len()).map(at).collect();
            self.write_overview_names(&o, |i| wide[i]);
            o.put_tiles(&at, opens)
        } else {
            let work = o.pane.work;
            let shape = ((work.right - work.left) as f32 / (work.bottom - work.top).max(1) as f32).clamp(1.2, 2.0);
            let how = rows_for(o.fit.len(), (w, h), shape, u);
            self.write_overview_names(&o, |_| how.card.0 * 1.04);
            o.put_cards(how)
        };
        let done = put.and_then(|_| o.choose()).and_then(|_| o.pane.maker.commit());
        self.overview = Some(o);
        self.overview_cross();
        done
    }

    /// Close it. `back`: to the window you were in.
    pub(crate) unsafe fn close_overview(&mut self, back: bool) {
        let Some(front) = self.overview.as_ref().filter(|o| !o.leaves).map(|o| o.front) else { return };
        self.overview_leaves(None);
        if back && IsWindow(Some(front)).as_bool() {
            let _ = SetForegroundWindow(front);
        }
    }

    unsafe fn overview_leaves(&mut self, chosen: Option<usize>) {
        let Some(o) = self.overview.as_mut().filter(|o| !o.leaves) else { return };
        if o.theirs.take().is_some() {
            keys::let_go(false);
            theirs_again();
        }
        o.leaves = true;
        let _ = o.pane.state.InsertScalar(&HSTRING::from("from"), if chosen.is_some() { TO } else { FROM });
        let _ = o.go_home(chosen);
        SetTimer(Some(self.hwnd), OVER_TIMER, o.pane.go(), None);
    }

    /// Nothing of it is left.
    unsafe fn overview_gone(&mut self) {
        let _ = KillTimer(Some(self.hwnd), OVER_TIMER);
        if self.overview.take().is_some() {
            stay_on_top(self.hwnd);
            self.in_use();
            self.check_covered();
            self.watch_windows(); // the bar and the dock didn't look at their colours meanwhile
        }
    }

    /// Go to that window.
    unsafe fn overview_go(&mut self, i: usize) {
        let Some(window) = self.overview.as_ref().filter(|o| !o.leaves).and_then(|o| o.all.get(i)).map(|o| HWND(o.card.window as *mut _)) else { return };
        self.overview_leaves(Some(i));
        // What it asks you is in front of it, and has to be answered first.
        let asks = GetLastActivePopup(window);
        dock_view::switch_to(if IsWindowVisible(asks).as_bool() { asks } else { window });
    }

    pub(crate) unsafe fn overview_tick(&mut self) {
        let Some(o) = &mut self.overview else { return self.overview_gone() };
        if o.leaves {
            return self.overview_gone();
        }
        let ours = o.pane.hwnd;
        if let Some(looks) = o.theirs {
            o.theirs = Some(looks + 1);
            if looks >= LOOKS_MOST {
                return self.close_overview(true); // better Windows' own than none
            }
            if switcher::is_open() {
                if looks % ESC_EVERY == 0 {
                    keys::escape();
                }
            } else if GetForegroundWindow() != ours {
                keys::nudge();
                let _ = SetForegroundWindow(ours);
            } else {
                o.theirs = None;
                keys::let_go(true);
            }
            return;
        }
        // Have those closed that were told to?
        let there = |w: isize| still_there(w);
        if let Some(asks) = o.closing.iter().find(|c| there(c.0) && c.1.elapsed() > ASKS).map(|c| c.0) {
            o.closing.clear();
            let i = o.all.iter().position(|a| a.card.window == asks);
            return i.map_or((), |i| self.overview_go(i));
        }
        let gone: Vec<isize> = o.closing.iter().map(|c| c.0).filter(|w| !there(*w)).collect();
        o.closing.retain(|c| there(c.0));
        if o.closing.is_empty() {
            let _ = KillTimer(Some(self.hwnd), OVER_TIMER);
        }
        for window in gone {
            self.overview_without(window);
        }
    }

    /// That window isn't here any more.
    unsafe fn overview_without(&mut self, window: isize) {
        let Some(o) = &mut self.overview else { return };
        let Some(i) = o.all.iter().position(|a| a.card.window == window) else { return };
        o.all.remove(i);
        if let View::Spread(v) = &mut o.view {
            let tile = v.tiles.remove(i);
            let _ = tile.visual.Parent().and_then(|p| p.Children()?.Remove(&tile.visual));
            let _ = tile.label.Parent().and_then(|p| p.Children()?.Remove(&tile.label));
        }
        (o.hover, o.drag, o.pressed) = (None, None, None);
        o.inside &= i > 0;
        let _ = o.fill_strip();
        self.overview_fit(false);
    }

    /// Those that fit what's typed. `typed`: that has changed, so the first of them is chosen.
    unsafe fn overview_fit(&mut self, typed: bool) {
        let Some(o) = &mut self.overview else { return };
        let was = o.fit.get(o.on).copied();
        o.fit = fitting(o.all.iter().map(|a| (a.card.name.as_str(), a.card.title.as_str())), &o.typed);
        let kept = was.filter(|_| !typed).and_then(|w| o.fit.iter().position(|f| *f == w));
        o.on = kept.unwrap_or(if typed { 0 } else { o.on.min(o.fit.len().saturating_sub(1)) });
        let _ = self.arrange(false);
    }

    unsafe fn overview_type(&mut self, c: char) {
        let Some(o) = self.overview.as_mut().filter(|o| !o.leaves) else { return };
        if !c.is_control() && !(c == ' ' && o.typed.is_empty()) && o.typed.chars().count() < 40 {
            o.typed.push(c);
            self.overview_fit(true);
        }
    }

    unsafe fn overview_key(&mut self, key: VIRTUAL_KEY) {
        let Some(o) = self.overview.as_mut().filter(|o| !o.leaves) else { return };
        let (dx, dy) = match key {
            VK_LEFT => (-1, 0),
            VK_RIGHT => (1, 0),
            VK_UP => (0, -1),
            VK_DOWN => (0, 1),
            VK_TAB => return self.overview_next(if GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 { -1 } else { 1 }),
            VK_RETURN => return o.fit.get(o.on).copied().map_or((), |i| self.overview_go(i)),
            VK_ESCAPE if o.typed.is_empty() => return self.close_overview(true),
            VK_ESCAPE => {
                o.typed.clear();
                return self.overview_fit(true);
            }
            VK_BACK => {
                if o.typed.pop().is_some() {
                    self.overview_fit(true);
                }
                return;
            }
            VK_DELETE => return o.fit.get(o.on).copied().map_or((), |i| self.overview_shut(i)),
            _ => return,
        };
        self.overview_step(dx, dy);
    }

    unsafe fn overview_step(&mut self, dx: i32, dy: i32) {
        let Some(o) = &mut self.overview else { return };
        let n = o.fit.len();
        match &mut o.view {
            View::Panorama(p) => {
                let (on, turn) = p.how.step(o.on, n, dx, dy);
                (o.on, p.to) = (on, p.to + turn);
            }
            View::Spread(v) => {
                let at: Vec<_> = o.fit.iter().filter_map(|i| v.tiles[*i].at).collect();
                o.on = beside(&at, o.on, dx, dy);
            }
        }
        self.overview_chosen();
    }

    unsafe fn overview_chosen(&mut self) {
        let Some(o) = &mut self.overview else { return };
        o.hover = None;
        let _ = o.choose();
        let _ = o.pane.maker.commit();
        self.overview_cross();
    }

    /// Tab: through all of them, one after the other.
    unsafe fn overview_next(&mut self, by: i32) {
        let Some(o) = &mut self.overview else { return };
        let n = o.fit.len();
        if n == 0 {
            return;
        }
        match &mut o.view {
            View::Panorama(p) => {
                let (on, turn) = p.how.next(o.on, n, by);
                (o.on, p.to) = (on, p.to + turn);
            }
            View::Spread(v) => {
                // As one reads.
                let at = |i: &usize| v.tiles[o.fit[*i]].at.map_or((0, 0), |(r, row)| (row, r.left as i32));
                let mut order: Vec<usize> = (0..n).collect();
                order.sort_by_key(at);
                let now = order.iter().position(|i| *i == o.on).unwrap_or(0);
                o.on = order[(now as i32 + by).rem_euclid(n as i32) as usize];
            }
        }
        self.overview_chosen();
    }

    /// Close a window: it stays here until it has gone.
    unsafe fn overview_shut(&mut self, i: usize) {
        let Some(o) = &mut self.overview else { return };
        let window = o.all[i].card.window;
        if shut(window) && !o.closing.iter().any(|c| c.0 == window) {
            o.closing.push((window, Instant::now()));
            SetTimer(Some(self.hwnd), OVER_TIMER, LOOK_MS, None);
        }
    }

    /// The cross is on the window the pointer is on.
    unsafe fn overview_cross(&mut self) {
        let Some(o) = &mut self.overview else { return };
        let i = match o.hover {
            Some(Spot::Window(i) | Spot::Close(i)) if o.drag.is_none() => Some(i),
            _ => None,
        };
        let at = i.and_then(|i| o.corner(i));
        if let Some(r) = at {
            let _ = o.cross.1.SetOffset(Vector3 { X: r.left, Y: r.top, Z: 0.0 });
        }
        let _ = o.cross.1.SetOpacity(if at.is_some() { 1.0 } else { 0.0 });
        let _ = o.pane.maker.commit();
    }

    /// The pointer moved, if it did: one that only rests there chooses nothing.
    unsafe fn overview_moves(&mut self, at: (f32, f32)) {
        if self.overview.as_mut().is_some_and(|o| std::mem::replace(&mut o.pointer, at) != at) {
            self.overview_point(at);
        }
    }

    unsafe fn overview_point(&mut self, at: (f32, f32)) {
        let Some(mut o) = self.overview.take() else { return };
        let was = (o.hover, o.drag.map(|d| d.1));
        if let Some((Some(Spot::Window(i)), from)) = o.pressed {
            if o.drag.is_none() && o.spreads() && desks::can_move() && (at.0 - from.0).hypot(at.1 - from.1) > DRAGS {
                o.drag = Some((i, None));
            }
        }
        if let Some((i, _)) = o.drag {
            let to = o.strip_spot(at).filter(|s| matches!(s, Spot::Desk(_) | Spot::New));
            o.drag = Some((i, to));
            let _ = o.drag_to(i, at, to.is_some());
        } else {
            o.hover = o.spot(at);
            // In Spread pointing at one chooses it; Panorama would turn away under the pointer.
            if let (Some(Spot::Window(i)), true) = (o.hover, o.spreads()) {
                if let Some(p) = o.fit.iter().position(|f| *f == i).filter(|p| *p != o.on) {
                    o.on = p;
                    let _ = o.choose();
                }
            }
        }
        if was != (o.hover, o.drag.map(|d| d.1)) {
            let hot = matches!(o.hover, Some(Spot::Close(_)));
            if hot != matches!(was.0, Some(Spot::Close(_))) {
                self.write_cross(&o, hot);
            }
            self.write_strip(&o);
        }
        self.overview = Some(o);
        self.overview_cross();
    }

    unsafe fn overview_press(&mut self, at: (f32, f32)) {
        self.overview_point(at);
        if let Some(o) = self.overview.as_mut().filter(|o| !o.leaves) {
            o.pressed = Some((o.spot(at), at));
            SetCapture(o.pane.hwnd);
        }
    }

    unsafe fn overview_release(&mut self, at: (f32, f32)) {
        let _ = ReleaseCapture();
        let Some(o) = self.overview.as_mut().filter(|o| !o.leaves) else { return };
        let Some((pressed, _)) = o.pressed.take() else { return };
        if let Some((i, to)) = o.drag.take() {
            let _ = o.put_under(i);
            let to = match to {
                Some(Spot::Desk(d)) if d != o.desks.now => Some(o.desks.ids[d]),
                Some(Spot::New) => Some(None),
                _ => None,
            };
            if let Some(to) = to {
                let (window, desks, tell) = (o.all[i].card.window, o.desks.ids.len(), self.hwnd.0 as isize);
                let _ = std::thread::Builder::new().name("desks".into()).spawn(move || unsafe {
                    let done = desks::move_to(window, to, desks);
                    let _ = PostMessageW(Some(HWND(tell as *mut _)), keys::WM_OVERVIEW_KEY, WPARAM(2), LPARAM(if done { window } else { 0 }));
                });
            }
            let _ = self.arrange(false); // back to its place, unless it goes
            return;
        }
        let spot = o.spot(at);
        if spot != pressed {
            return;
        }
        let now = o.desks.now as i32;
        match spot {
            Some(Spot::Window(i)) => self.overview_go(i),
            Some(Spot::Close(i)) => self.overview_shut(i),
            // Windows takes these from whoever is in front, and that's still us. You're somewhere else then.
            Some(Spot::Desk(d)) if d as i32 != now => {
                keys::go_desktops(d as i32 - now);
                self.close_overview(false);
            }
            Some(Spot::New) => {
                keys::new_desktop();
                self.close_overview(false);
            }
            Some(Spot::Xbox) => {
                keys::xbox_mode();
                self.close_overview(false);
            }
            Some(Spot::Desk(_)) | None => self.close_overview(true),
        }
    }

    /// Something else took the mouse: nothing is dragged any more.
    unsafe fn overview_drop(&mut self) {
        let Some(o) = &mut self.overview else { return };
        o.pressed = None;
        if let Some((i, _)) = o.drag.take() {
            let _ = o.put_under(i);
            let _ = self.arrange(false);
        }
    }

    /// A window went to another desktop, or didn't (0).
    pub(crate) unsafe fn overview_moved(&mut self, window: isize) {
        if window == 0 {
            return;
        }
        let Some(mut o) = self.overview.take() else { return };
        o.desks = desks::read();
        if let Ok(strip) = self.new_strip(&o.pane, &o.desks, o.spreads()) {
            let _ = o.over.Children().and_then(|c| {
                c.Remove(&o.strip.all)?;
                c.InsertAtBottom(&strip.all)
            });
            o.strip = strip;
            self.write_strip(&o);
        }
        self.overview = Some(o);
        self.overview_without(window);
    }

    /// Settings: which look it has.
    pub(crate) unsafe fn set_overview(&mut self, look: usize) {
        self.prefs.overview = look.min(LOOKS.len() - 1);
        self.prefs.save();
        self.prefs_changed();
    }
}

/// Windows' own can be seen again, if it's still there.
unsafe fn theirs_again() {
    let front = GetForegroundWindow();
    if switcher::is(front) {
        winstart::unveil(front);
    }
}

/// How large things are on this screen.
fn unit(pane: &Pane) -> f32 {
    let (w, h) = pane.size();
    (w / DRAWN.0).min(h / DRAWN.1)
}

/// Where a window can be seen on the pane, or would be if it weren't minimised.
unsafe fn place_of(window: HWND, pane: &Pane, info: &MONITORINFO) -> D2D_RECT_F {
    let mut r = RECT::default();
    if !IsIconic(window).as_bool() && DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), std::mem::size_of::<RECT>() as u32).is_ok() {
        let (x, y) = (pane.screen.left, pane.screen.top);
        return rect((r.left - x) as f32, (r.top - y) as f32, (r.right - x) as f32, (r.bottom - y) as f32);
    }
    peek::place(window, info).unwrap_or(rect(0.0, 0.0, 800.0, 500.0))
}

impl Overview {
    fn spreads(&self) -> bool {
        matches!(self.view, View::Spread(_))
    }

    fn size_of_tile(&self, i: usize) -> (f32, f32) {
        match &self.view {
            View::Spread(v) => v.tiles[i].size,
            _ => (1.0, 1.0),
        }
    }

    /// Both ways its name is written, the second for when it's chosen.
    unsafe fn name(&self, i: usize, s: f32) -> Result<(ContainerVisual, [Visual; 2])> {
        let (w, line) = (self.names.size.0 as f32, (LINE * s) as i32 as f32);
        let all = self.pane.maker.c.CreateContainerVisual()?;
        let one = |j: usize| -> Result<Visual> {
            let top = line * (i * 2 + j) as f32;
            let v = behind::drawn_on(&self.pane.maker, self.names.hwnd, rect(0.0, top, w, top + line))?;
            v.SetOffset(Vector3 { X: -w / 2.0, Y: 0.0, Z: 0.0 })?;
            v.SetOpacity(if j == 0 { 1.0 } else { 0.0 })?;
            all.Children()?.InsertAtTop(&v)?;
            Ok(v)
        };
        let both = [one(0)?, one(1)?];
        Ok((all, both))
    }

    /// Spread: every window's live picture, right over the window itself.
    unsafe fn make_tiles(&mut self) -> Result<()> {
        let s = GetDpiForWindow(self.pane.hwnd) as f32 / 96.0;
        let c = &self.pane.maker.c;
        let mut tiles = Vec::new();
        for (i, one) in self.all.iter().enumerate() {
            let window = HWND(one.card.window as *mut _);
            let size = Some(size_of(self.pane.hwnd, window)).filter(|s| s.0 >= 1.0 && s.1 >= 1.0).unwrap_or((800.0, 500.0));
            let whole = RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 };
            let visual = c.CreateContainerVisual()?;
            visual.SetSize(Vector2 { X: size.0, Y: size.1 })?;
            let mut picture = Picture(Vec::new());
            // One that can't be shown is an empty box with its name.
            if let Ok((shows, number)) = behind::picture(&self.pane.maker, self.pane.hwnd, window, whole, (whole.right, whole.bottom)) {
                picture.0.push(number);
                visual.Children()?.InsertAtTop(&shows)?;
            } else {
                let paper = c.CreateSpriteVisual()?;
                paper.SetSize(Vector2 { X: size.0, Y: size.1 })?;
                paper.SetBrush(&c.CreateColorBrushWithColor(colour(255, 0x1C))?)?;
                visual.Children()?.InsertAtTop(&paper)?;
            }
            let clip = c.CreateRectangleClipWithSides(0.0, 0.0, size.0, size.1)?;
            visual.SetClip(&clip)?;
            let (label, names) = self.name(i, s)?;
            self.over.Children()?.InsertAtTop(&label)?;
            let at = one.place;
            visual.SetOffset(Vector3 { X: at.left, Y: at.top, Z: 0.0 })?;
            visual.SetScale(Vector3 { X: (at.right - at.left) / size.0, Y: (at.bottom - at.top) / size.1, Z: 1.0 })?;
            tiles.push(Tile { visual, clip, _picture: picture, small: None, window, label, names, size, at: None });
        }
        // As they lie over each other, the topmost last.
        let mut order: Vec<usize> = (0..tiles.len()).collect();
        order.sort_by_key(|i| std::cmp::Reverse(self.all[*i].z));
        for i in order {
            self.pane.all.Children()?.InsertAtTop(&tiles[i].visual)?;
        }
        let ring = self.pane.new_ring(3.0 * unit(&self.pane))?;
        self.over.Children()?.InsertAtTop(&ring.0)?;
        self.over.Children()?.Remove(&self.cross.1)?;
        self.over.Children()?.InsertAtTop(&self.cross.1)?;
        self.view = View::Spread(Spread { tiles, ring: Some(ring) });
        Ok(())
    }

    /// Spread: each to its place, from wherever it is; those without one are gone.
    unsafe fn put_tiles(&mut self, at: &[Option<(D2D_RECT_F, usize)>], opens: bool) -> Result<()> {
        let u = unit(&self.pane);
        let View::Spread(view) = &mut self.view else { return Ok(()) };
        for ((tile, at), one) in view.tiles.iter_mut().zip(at).zip(&self.all) {
            let was = std::mem::replace(&mut tile.at, *at);
            let (visual, label) = (&tile.visual, &tile.label);
            let Some((r, _)) = at else {
                self.pane.spring_of(visual, "Opacity", 0.0, 0.0)?;
                self.pane.spring_of(label, "Opacity", 0.0, 0.0)?;
                continue;
            };
            let k = ((r.right - r.left) / tile.size.0, (r.bottom - r.top) / tile.size.1);
            let (x, y) = ((r.left + r.right) / 2.0, r.bottom + 8.0 * u);
            if opens && one.minimised {
                // It comes from nowhere: a little smaller, in its place.
                visual.SetOffset(Vector3 { X: r.left + (r.right - r.left) * 0.05, Y: r.top + (r.bottom - r.top) * 0.05, Z: 0.0 })?;
                visual.SetScale(Vector3 { X: k.0 * 0.9, Y: k.1 * 0.9, Z: 1.0 })?;
                visual.SetOpacity(0.0)?;
            }
            for (what, to) in [("Offset.X", r.left), ("Offset.Y", r.top), ("Scale.X", k.0), ("Scale.Y", k.1), ("Opacity", 1.0)] {
                if what != "Opacity" || !opens || one.minimised {
                    self.pane.spring_of(visual, what, to, 0.0)?;
                }
            }
            let round = 10.0 * u / k.0.max(0.01);
            // They only move one by one, by names that aren't written down anywhere.
            for corner in ["TopLeft", "TopRight", "BottomLeft", "BottomRight"] {
                for way in ["X", "Y"] {
                    follows(&self.pane.maker, &self.pane.state, &tile.clip, &format!("{corner}Radius{way}"), &format!("{round:?} * Clamp(s.on, 0.0, 1.0)"))?;
                }
            }
            let rests = ((r.right - r.left) as i32, (r.bottom - r.top) as i32);
            if tile.small.as_ref().is_none_or(|s| s.2 != rests) {
                let whole = RECT { left: 0, top: 0, right: tile.size.0 as i32, bottom: tile.size.1 as i32 };
                let new = behind::picture(&self.pane.maker, self.pane.hwnd, tile.window, whole, rests).ok().map(|(shows, number)| (shows, Picture(vec![number]), rests));
                if let Some((shows, ..)) = &new {
                    shows.SetScale(Vector3 { X: tile.size.0 / rests.0 as f32, Y: tile.size.1 / rests.1 as f32, Z: 1.0 })?;
                    follows(&self.pane.maker, &self.pane.state, shows, "Opacity", "Clamp(s.on * 4.0 - 2.8, 0.0, 1.0)")?;
                    visual.Children()?.InsertAtTop(shows)?;
                }
                if let Some((shows, ..)) = std::mem::replace(&mut tile.small, new) {
                    visual.Children()?.Remove(&shows)?;
                }
            }
            if was.is_none() {
                label.SetOffset(Vector3 { X: x, Y: y, Z: 0.0 })?;
            } else {
                self.pane.spring_of(label, "Offset.X", x, 0.0)?;
                self.pane.spring_of(label, "Offset.Y", y, 0.0)?;
            }
            self.pane.spring_of(label, "Opacity", 1.0, 0.0)?;
        }
        Ok(())
    }

    /// Panorama: the wall with those cards.
    unsafe fn put_cards(&mut self, how: Rows) -> Result<()> {
        let s = GetDpiForWindow(self.pane.hwnd) as f32 / 96.0;
        let (c, u, n) = (&self.pane.maker.c, unit(&self.pane), self.fit.len());
        let stage = c.CreateContainerVisual()?;
        stage.SetTransformMatrix(seen_from(how.middle, how.card.0))?;
        let (mut pictures, mut cards) = (Vec::new(), Vec::new());
        for p in 0..how.places {
            let first = p % how.cols * how.rows;
            for i in first..(first + how.rows).min(n) {
                let one = &self.all[self.fit[i]];
                let bend = Bend { d: &away_then(p, how.places), past: how.past, row: how.row(i, n), card: how.card, strips: STRIPS[how.rows - 1] };
                let (picture, card) = self.pane.bent_card(&stage, HWND(one.card.window as *mut _), &bend)?;
                let (label, names) = self.name(self.fit[i], s)?;
                label.SetOffset(Vector3 { X: 0.0, Y: how.card.1 / 2.0 + 8.0 * u, Z: 0.0 })?;
                card.Children()?.InsertAtTop(&label)?;
                pictures.push(picture);
                cards.push((i, card, names));
            }
        }
        // The chosen one in the middle, or all of them if they fit.
        let to = if how.turns() { (self.on / how.rows) as i32 } else { 0 };
        let pos = if how.turns() { to as f32 } else { (how.cols - 1) as f32 / 2.0 };
        self.pane.state.InsertScalar(&HSTRING::from("pos"), pos)?;
        let new = Panorama { how, stage, _pictures: pictures, cards, to, pos: Spring::new(pos * 100.0), since: Instant::now() };
        self.pane.all.Children()?.InsertAtBottom(&new.stage)?;
        if let View::Panorama(was) = std::mem::replace(&mut self.view, View::Panorama(new)) {
            let _ = self.pane.all.Children()?.Remove(&was.stage);
        }
        Ok(())
    }

    /// Show which one is chosen; Panorama turns to it.
    unsafe fn choose(&mut self) -> Result<()> {
        let u = unit(&self.pane);
        let chosen = self.fit.get(self.on).copied();
        let lit = |names: &[Visual; 2], on: bool| -> Result<()> {
            self.pane.spring_of(&names[0], "Opacity", if on { 0.0 } else { 1.0 }, 0.0)?;
            self.pane.spring_of(&names[1], "Opacity", if on { 1.0 } else { 0.0 }, 0.0)
        };
        match &mut self.view {
            View::Panorama(p) => {
                for (i, card, names) in &p.cards {
                    let on = *i == self.on;
                    self.pane.spring_of(card, "Offset.Z", if on { LIFT * u } else { 0.0 }, 0.0)?;
                    lit(names, on)?;
                }
                if p.how.turns() {
                    p.now(self.pane.speed);
                    p.pos.set_target(p.to as f32 * 100.0, spring::WALL);
                    self.pane.spring_of(&self.pane.state, "pos", p.to as f32, p.pos.velocity() / 100.0 * self.pane.speed)?;
                }
            }
            View::Spread(v) => {
                for (i, tile) in v.tiles.iter().enumerate() {
                    lit(&tile.names, chosen == Some(i))?;
                }
                let Some(ring) = &v.ring else { return Ok(()) };
                self.pane.ring_round(ring, chosen.and_then(|i| v.tiles[i].at).map(|a| a.0), 7.0 * u, 16.0 * u)?;
            }
        }
        Ok(())
    }

    /// As it closes: in Spread each window goes back to where it is, the chosen one over the others.
    unsafe fn go_home(&mut self, chosen: Option<usize>) -> Result<()> {
        let View::Spread(v) = &self.view else { return Ok(()) };
        for (i, (tile, one)) in v.tiles.iter().zip(&self.all).enumerate() {
            let r = one.place;
            if one.minimised {
                self.pane.spring_of(&tile.visual, "Opacity", 0.0, 0.0)?;
                continue;
            }
            for (what, to) in [("Offset.X", r.left), ("Offset.Y", r.top), ("Scale.X", (r.right - r.left) / tile.size.0), ("Scale.Y", (r.bottom - r.top) / tile.size.1), ("Opacity", 1.0)] {
                self.pane.spring_of(&tile.visual, what, to, 0.0)?;
            }
            if chosen == Some(i) {
                self.put_under(i)?;
            }
        }
        Ok(())
    }

    /// That window over all others, but under the strip and the names.
    unsafe fn put_under(&self, i: usize) -> Result<()> {
        let (View::Spread(v), all) = (&self.view, self.pane.all.Children()?) else { return Ok(()) };
        all.Remove(&v.tiles[i].visual)?;
        all.InsertBelow(&v.tiles[i].visual, &self.over)
    }

    /// The window goes along with the pointer, small once it's over the strip.
    unsafe fn drag_to(&mut self, i: usize, (x, y): (f32, f32), over: bool) -> Result<()> {
        let u = unit(&self.pane);
        let View::Spread(v) = &self.view else { return Ok(()) };
        let tile = &v.tiles[i];
        let wide = if over { 90.0 } else { 240.0 } * u;
        let k = (wide / tile.size.0).min(wide / tile.size.1);
        let all = self.pane.all.Children()?;
        all.Remove(&tile.visual)?;
        all.InsertAtTop(&tile.visual)?;
        // shortcut: a spring that's just ending overrules the first of these; the pointer's next move puts it right.
        for (what, is) in [("Offset.X", x - tile.size.0 * k / 2.0), ("Offset.Y", y - tile.size.1 * k / 2.0), ("Scale.X", k), ("Scale.Y", k)] {
            follows(&self.pane.maker, &self.pane.state, &tile.visual, what, &format!("{is:?}"))?;
        }
        self.pane.maker.commit()
    }

    /// Small live pictures of the desktops and what's on them, on the strip.
    unsafe fn fill_strip(&mut self) -> Result<()> {
        let (c, maker, (w, h)) = (&self.pane.maker.c, &self.pane.maker, self.pane.size());
        let all = self.strip.minis.Children()?;
        all.RemoveAll()?;
        let mut pictures = Picture(Vec::new());
        let mut lie: Vec<&One> = self.all.iter().filter(|o| !o.minimised).collect();
        lie.sort_by_key(|o| o.z);
        let mut windows: Vec<(usize, HWND, D2D_RECT_F)> = lie.iter().map(|o| (self.desks.now, HWND(o.card.window as *mut _), o.place)).collect();
        let (x, y) = (self.pane.screen.left, self.pane.screen.top);
        windows.extend(desks::elsewhere(&self.desks).into_iter().map(|(d, hwnd, r)| (d, hwnd, rect((r.left - x) as f32, (r.top - y) as f32, (r.right - x) as f32, (r.bottom - y) as f32))));
        let shell = GetShellWindow();
        let mut desktop = RECT::default();
        let _ = GetWindowRect(shell, &mut desktop);
        for (spot, r) in &self.strip.tiles {
            let Spot::Desk(d) = spot else { continue };
            let (tw, th) = (r.right - r.left, r.bottom - r.top);
            let tile = c.CreateContainerVisual()?;
            tile.SetSize(Vector2 { X: tw, Y: th })?;
            tile.SetOffset(Vector3 { X: r.left, Y: r.top, Z: 0.0 })?;
            let round = Vector2 { X: 10.0 * unit(&self.pane), Y: 10.0 * unit(&self.pane) };
            tile.SetClip(&c.CreateRectangleClipWithSidesAndRadius(0.0, 0.0, tw, th, round, round, round, round)?)?;
            // shortcut: the wallpaper of the desktop you're on for all of them; read each one's own once somebody has several.
            let from = RECT { left: x - desktop.left, top: y - desktop.top, right: x - desktop.left + w as i32, bottom: y - desktop.top + h as i32 };
            let here = windows.iter().filter(|o| o.0 == *d).take(12).collect::<Vec<_>>();
            let all_of_it = rect(0.0, 0.0, w, h);
            for (window, from, at) in std::iter::once((shell, Some(from), all_of_it)).chain(here.into_iter().rev().map(|o| (o.1, None, o.2))) {
                let size = size_of(self.pane.hwnd, window);
                let from = from.unwrap_or(RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 });
                let to = ((((at.right - at.left) / w * tw).round() as i32).max(1), (((at.bottom - at.top) / h * th).round() as i32).max(1));
                if let Ok((shows, number)) = behind::picture(maker, self.pane.hwnd, window, from, to) {
                    pictures.0.push(number);
                    shows.SetOffset(Vector3 { X: (at.left / w * tw).round(), Y: (at.top / h * th).round(), Z: 0.0 })?;
                    tile.Children()?.InsertAtTop(&shows)?;
                }
            }
            all.InsertAtTop(&tile)?;
        }
        self.strip._pictures = pictures;
        Ok(())
    }

    fn strip_spot(&self, (x, y): (f32, f32)) -> Option<Spot> {
        let at = (x - self.strip.at.0, y - self.strip.at.1);
        self.strip.tiles.iter().find(|t| within(&t.1, at)).map(|t| t.0)
    }

    /// Where the cross goes on that window.
    fn corner(&mut self, i: usize) -> Option<D2D_RECT_F> {
        let (speed, n, size) = (self.pane.speed, self.fit.len(), self.cross.0.size.0 as f32);
        let p = self.fit.iter().position(|f| *f == i)?;
        let (x, y) = match &mut self.view {
            View::Panorama(wall) => {
                let pos = wall.now(speed);
                if wall.how.turns() && (pos - wall.to as f32).abs() > 0.03 {
                    return None; // it's still on its way
                }
                let (x, y) = wall.how.corner(p, pos, n);
                (wall.how.middle.0 + x, wall.how.middle.1 + y)
            }
            View::Spread(v) => v.tiles[i].at.map(|a| (a.0.right, a.0.top))?,
        };
        let (left, top) = ((x - size * 0.62).round(), (y - size * 0.38).round());
        Some(rect(left, top, left + size, top + size))
    }

    /// What's there on the pane.
    fn spot(&mut self, at: (f32, f32)) -> Option<Spot> {
        if let Some(Spot::Window(i) | Spot::Close(i)) = self.hover {
            if self.corner(i).is_some_and(|r| within(&r, at)) {
                return Some(Spot::Close(i));
            }
        }
        if let Some(spot) = self.strip_spot(at) {
            return Some(spot);
        }
        let (speed, n) = (self.pane.speed, self.fit.len());
        match &mut self.view {
            View::Panorama(p) => {
                let pos = p.now(speed);
                p.how.at((at.0 - p.how.middle.0, at.1 - p.how.middle.1), pos, n).map(|i| Spot::Window(self.fit[i]))
            }
            View::Spread(v) => v.tiles.iter().position(|t| t.at.is_some_and(|a| within(&a.0, at))).map(Spot::Window),
        }
    }
}

impl Panorama {
    /// Where the wall is now, in columns.
    fn now(&mut self, speed: f32) -> f32 {
        self.pos.step(std::mem::replace(&mut self.since, Instant::now()).elapsed().as_secs_f32().min(2.0) * speed);
        self.pos.value / 100.0
    }
}

extern "system" fn overview_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let at = window::mouse_pos(lparam);
        match msg {
            WM_MOUSEMOVE => drop(window::with_app(|app| app.overview_moves(at))),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => drop(window::with_app(|app| app.overview_press(at))),
            WM_LBUTTONUP => drop(window::with_app(|app| app.overview_release(at))),
            WM_MBUTTONUP => {
                window::with_app(|app| {
                    if let Some(Spot::Window(i) | Spot::Close(i)) = app.overview.as_mut().filter(|o| !o.leaves).and_then(|o| o.spot(at)) {
                        app.overview_shut(i);
                    }
                });
            }
            // Not told of our own ReleaseCapture: the app is busy with that click then.
            WM_CAPTURECHANGED => drop(window::with_app(|app| app.overview_drop())),
            WM_MOUSEWHEEL => {
                // A touchpad sends many small steps.
                let by = (wparam.0 >> 16) as i16 as i32;
                window::with_app(|app| app.overview_wheel(by));
            }
            WM_KEYDOWN => drop(window::with_app(|app| app.overview_key(VIRTUAL_KEY(wparam.0 as u16)))),
            WM_CHAR => {
                if let Some(c) = char::from_u32(wparam.0 as u32) {
                    window::with_app(|app| app.overview_type(c));
                }
            }
            // You went somewhere else; but not while Windows' own is just closing.
            WM_ACTIVATE if wparam.0 & 0xFFFF == 0 => {
                window::with_app(|app| {
                    if app.overview.as_ref().is_some_and(|o| o.theirs.is_none() && o.pane.hwnd == hwnd) {
                        app.close_overview(false);
                    }
                });
            }
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        LRESULT(0)
    }
}

impl App {
    /// The wheel turns Panorama, a column each notch.
    unsafe fn overview_wheel(&mut self, by: i32) {
        thread_local! {
            static SO_FAR: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
        }
        let sum = SO_FAR.with(|s| s.get()) + by;
        SO_FAR.with(|s| s.set(sum % WHEEL_DELTA as i32));
        let notches = sum / WHEEL_DELTA as i32;
        if notches != 0 && self.overview.as_ref().is_some_and(|o| !o.leaves && !o.spreads()) {
            self.overview_step(-notches.signum(), 0);
        }
    }
}

#[cfg(test)]
#[path = "tests/overview.rs"]
mod tests;
