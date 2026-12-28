//! Drag a window to the top of the screen, and a bar with layouts comes out: let go over a part of
//! one, and the window goes there. Instead of Windows' own bar, with more layouts,
//! yours (Settings > Window management) and the windows you kept (layouts.rs). The sides, corners and the
//! very top work as Windows has them. What's left free is then offered to the other windows (assist.rs).
//!
//! Windows' bar goes with SPI_SETDOCKMOVING, which Windows looks at as a drag begins; the setting
//! made for it (EnableSnapBar) is only read as Explorer starts. It's never written down, so Windows is
//! as it was after signing in again; we give it back ourselves long before (`restore`).

use super::*;
use sheet::{Body, Glide, Pour, Sheet};
use std::collections::HashMap;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};

/// A window is being moved or sized (wparam: 1), or not any more (0). lparam: which.
pub(crate) const WM_DRAG: u32 = WM_APP + 56;
/// Where the pointer is, while one is: it's the other program that's told.
pub(crate) const DRAG_TIMER: usize = 31;
const DRAG_MS: u32 = 15;

/// A part of the screen, in thousandths of what's free of it: left, top, right, bottom.
pub(crate) type Zone = [u16; 4];
pub(crate) const ALL: Zone = [0, 0, 1000, 1000];
/// So many layouts of your own, each with so many parts, none thinner than this.
pub(crate) const MOST_OWN: usize = 3;
const MOST_PARTS: usize = 8;
const THIN: u16 = 80;

const LAYOUTS: [&[Zone]; 12] = [
    &[[0, 0, 500, 1000], [500, 0, 1000, 1000]],
    &[[0, 0, 667, 1000], [667, 0, 1000, 1000]],
    &[[0, 0, 333, 1000], [333, 0, 1000, 1000]],
    &[[0, 0, 333, 1000], [333, 0, 667, 1000], [667, 0, 1000, 1000]],
    &[[0, 0, 250, 1000], [250, 0, 750, 1000], [750, 0, 1000, 1000]],
    &[[0, 0, 500, 1000], [500, 0, 1000, 500], [500, 500, 1000, 1000]],
    &[[0, 0, 500, 500], [0, 500, 500, 1000], [500, 0, 1000, 1000]],
    &[[0, 0, 500, 500], [500, 0, 1000, 500], [0, 500, 500, 1000], [500, 500, 1000, 1000]],
    &[[0, 0, 667, 1000], [667, 0, 1000, 500], [667, 500, 1000, 1000]],
    &[[0, 0, 250, 1000], [250, 0, 500, 1000], [500, 0, 750, 1000], [750, 0, 1000, 1000]],
    &[[0, 0, 333, 500], [333, 0, 667, 500], [667, 0, 1000, 500], [0, 500, 333, 1000], [333, 500, 667, 1000], [667, 500, 1000, 1000]],
    &[ALL],
];

/// The bar, design px.
const CELL_W: f32 = 86.0;
const CELL_H: f32 = 50.0;
const BETWEEN: f32 = 10.0;
const PAD: f32 = 14.0;
const ACROSS: usize = 6;
const RADIUS: f32 = 22.0;
const MARGIN: f32 = 24.0;
/// It comes when the pointer is this close to it, and goes when it's this far.
const NEAR: f32 = 52.0;
const FAR: f32 = 44.0;

// ---- Zones

/// Where that part is on the screen.
fn place(z: Zone, work: RECT) -> RECT {
    let at = |from: i32, to: i32, v: u16| from + ((to - from) as i64 * v as i64 / 1000) as i32;
    RECT { left: at(work.left, work.right, z[0]), top: at(work.top, work.bottom, z[1]), right: at(work.left, work.right, z[2]), bottom: at(work.top, work.bottom, z[3]) }
}

/// What's left of a layout with that part taken, one after the other.
fn others(zones: &[Zone], taken: Zone, work: RECT) -> Vec<RECT> {
    zones.iter().filter(|z| **z != taken).map(|z| place(*z, work)).collect()
}

/// A part is taken if in the middle of each of its quarters there's a window that has its place: one as large as the part,
/// a larger one, or several. One that `new` lies over isn't in its place any more.
fn taken(part: RECT, new: &[RECT], at: impl Fn(POINT) -> Option<(isize, RECT)>) -> Option<Vec<isize>> {
    let (w, h) = (part.right - part.left, part.bottom - part.top);
    let over = |a: &RECT, b: &RECT| a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;
    [(1, 1), (3, 1), (1, 3), (3, 3)].into_iter().map(|(x, y)| {
        at(POINT { x: part.left + w * x / 4, y: part.top + h * y / 4 }).filter(|(_, r)| !new.iter().any(|n| over(n, r))).map(|w| w.0)
    }).collect()
}

/// The layout a part at the screen's side or corner is of: halves or quarters.
fn around(z: Zone) -> &'static [Zone] {
    if z == ALL { &[ALL] } else if z[3] - z[1] == 1000 { LAYOUTS[0] } else { LAYOUTS[7] }
}

/// On a screen that stands, side by side is one over the other.
fn turned(z: Zone) -> Zone {
    [z[1], z[0], z[3], z[2]]
}

/// At a side it's that half, near a corner that quarter, at the very top all of it. `work`: what's free
/// of the screen; Windows keeps the pointer in there while a window is moved, so our top bar isn't
/// reached. `open`: there's no other screen past the left, top and right edge.
fn at_edge(p: POINT, work: RECT, open: [bool; 3]) -> Option<Zone> {
    let part = (p.y - work.top) as f32 / (work.bottom - work.top).max(1) as f32;
    let (top, bottom) = if part < 0.15 { (0, 500) } else if part > 0.85 { (500, 1000) } else { (0, 1000) };
    if open[0] && p.x <= work.left {
        Some([0, top, 500, bottom])
    } else if open[2] && p.x >= work.right - 1 {
        Some([500, top, 1000, bottom])
    } else {
        (open[1] && p.y <= work.top).then_some(ALL)
    }
}

/// A line between parts: where it is, and from where to where it goes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Line {
    pub(crate) upright: bool,
    pub(crate) at: u16,
    pub(crate) from: u16,
    pub(crate) to: u16,
}

/// Which sides of a zone an upright line, or a level one, could be at; and what it reaches over.
fn sides(z: &Zone, upright: bool) -> ([u16; 2], [u16; 2]) {
    if upright { ([z[0], z[2]], [z[1], z[3]]) } else { ([z[1], z[3]], [z[0], z[2]]) }
}

impl Line {
    fn touches(&self, z: &Zone) -> bool {
        let (at, over) = sides(z, self.upright);
        at.contains(&self.at) && over[0] < self.to && self.from < over[1]
    }
}

/// The line at `p`, no further from it than `near` (across, down).
pub(crate) fn line_at(zones: &[Zone], p: (f32, f32), near: (f32, f32)) -> Option<Line> {
    let mut best: Option<(f32, Line)> = None;
    for upright in [true, false] {
        let (across, along, near) = if upright { (p.0, p.1, near.0) } else { (p.1, p.0, near.1) };
        for z in zones {
            let (at, over) = sides(z, upright);
            let off = (across - at[1] as f32).abs() / near;
            if at[1] < 1000 && off <= 1.0 && (over[0] as f32..=over[1] as f32).contains(&along) && best.is_none_or(|b| off < b.0) {
                best = Some((off, Line { upright, at: at[1], from: over[0], to: over[1] }));
            }
        }
    }
    // As long as what's on its two sides belongs together.
    let mut line = best?.1;
    loop {
        let was = line;
        for z in zones.iter().filter(|z| was.touches(z)) {
            let over = sides(z, line.upright).1;
            (line.from, line.to) = (line.from.min(over[0]), line.to.max(over[1]));
        }
        if was == line {
            return Some(line);
        }
    }
}

/// As far as it can go: to the next line on either side.
fn reach(zones: &[Zone], line: &Line) -> (u16, u16) {
    zones.iter().filter(|z| line.touches(z)).fold((0, 1000), |(lo, hi), z| {
        let at = sides(z, line.upright).0;
        if at[1] == line.at { (lo.max(at[0]), hi) } else { (lo, hi.min(at[1])) }
    })
}

/// With that line moved, and where it is then. It stops at a few places people like.
pub(crate) fn moved(zones: &[Zone], line: &Line, to: f32) -> (Vec<Zone>, u16) {
    let (lo, hi) = reach(zones, line);
    let to = [250.0, 333.0, 500.0, 667.0, 750.0].into_iter().find(|s| (s - to).abs() < 14.0).unwrap_or(to).clamp(lo as f32, hi as f32).round() as u16;
    (moved_to(zones, line, to), to)
}

/// Let go of: parts that have become too thin go, and the ones beside them take their place.
pub(crate) fn tidy(zones: &[Zone], line: &Line, at: u16) -> Vec<Zone> {
    let line = Line { at, ..*line };
    let (lo, hi) = reach(zones, &line);
    let to = if at - lo < THIN { lo } else if hi - at < THIN { hi } else { return zones.to_vec() };
    let mut all = moved_to(zones, &line, to);
    all.retain(|z| z[0] < z[2] && z[1] < z[3]);
    all
}

/// ...exactly there.
fn moved_to(zones: &[Zone], line: &Line, to: u16) -> Vec<Zone> {
    let (a, b) = if line.upright { (0, 2) } else { (1, 3) };
    zones.iter().map(|z| {
        let mut z = *z;
        if line.touches(&z) {
            if z[b] == line.at { z[b] = to } else { z[a] = to }
        }
        z
    }).collect()
}

/// That part as two, side by side if it's wider than it's tall. `wide`: the screen's width by its height.
pub(crate) fn split(zones: &[Zone], i: usize, wide: f32) -> Vec<Zone> {
    let mut all = zones.to_vec();
    let Some(z) = zones.get(i).copied().filter(|_| zones.len() < MOST_PARTS) else { return all };
    let (w, h) = (z[2] - z[0], z[3] - z[1]);
    let upright = w as f32 * wide >= h as f32;
    if if upright { w } else { h } < 2 * THIN {
        return all;
    }
    let (mut one, mut two) = (z, z);
    let (a, b, mid) = if upright { (0, 2, z[0] + w / 2) } else { (1, 3, z[1] + h / 2) };
    (one[b], two[a]) = (mid, mid);
    all.splice(i..=i, [one, two]);
    all
}

/// "0,0,500,1000;500,0,1000,1000|...", as it's kept in settings.ini.
pub(crate) fn text(own: &[Vec<Zone>]) -> String {
    let zone = |z: &Zone| z.map(|v| v.to_string()).join(",");
    own.iter().map(|l| l.iter().map(zone).collect::<Vec<_>>().join(";")).collect::<Vec<_>>().join("|")
}

pub(crate) fn parse(text: &str) -> Vec<Vec<Zone>> {
    let zone = |t: &str| -> Option<Zone> {
        let v: Vec<u16> = t.split(',').map(|n| n.trim().parse().ok()).collect::<Option<_>>()?;
        <Zone>::try_from(v).ok().filter(|z| z[0] < z[2] && z[1] < z[3] && z[2] <= 1000 && z[3] <= 1000)
    };
    text.split('|').filter_map(|l| l.split(';').map(zone).collect::<Option<Vec<_>>>()).filter(|l| (1..=MOST_PARTS).contains(&l.len())).take(MOST_OWN).collect()
}

// ---- Windows' own

fn on_desktop(name: PCWSTR) -> bool {
    let (mut text, mut size) = ([0u16; 8], 16u32);
    // SAFETY: reads into a buffer this large.
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Control Panel\\Desktop"), name, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) };
    read.is_err() || text[0] != b'0' as u16
}

/// Do windows go to the sides at all, by Windows' settings?
fn snaps() -> bool {
    on_desktop(w!("WindowArrangementActive")) && on_desktop(w!("DockMoving"))
}

unsafe fn windows_does(on: bool) {
    let mut now = 0i32;
    if SystemParametersInfoW(SPI_GETDOCKMOVING, 0, Some((&raw mut now).cast()), Default::default()).is_ok() && (now != 0) != on {
        let _ = SystemParametersInfoW(SPI_SETDOCKMOVING, on as u32, None, Default::default());
    }
}

/// Windows does it itself again, if it did: for when this is switched off, for a crash, and for the copy
/// on guard.
pub(crate) fn restore() {
    // SAFETY: a setting of Windows', as it's written down.
    unsafe { windows_does(on_desktop(w!("DockMoving"))) };
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, object: i32, _: i32, _: u32, _: u32) {
    if object == 0 {
        let notch = HWND(window::NOTCH_HWND.with(|h| h.get()) as *mut _);
        let _ = PostMessageW(Some(notch), WM_DRAG, WPARAM((event == EVENT_SYSTEM_MOVESIZESTART) as usize), LPARAM(hwnd.0 as isize));
    }
}

// ---- A drag

/// What the pointer is on.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    /// It goes there.
    Place(RECT),
    /// It's maximised.
    Whole(RECT),
    /// All windows kept in this layout come back.
    Kept(usize),
}

/// Width and height, px.
type Size = (i32, i32);

enum Cell {
    Parts(Vec<Zone>),
    Kept(usize),
}

struct Drag {
    hwnd: HWND,
    /// Where it was as it began, and when it was last looked at.
    first: RECT,
    last: RECT,
    /// It's moved, not sized.
    moves: bool,
    target: Option<Target>,
    /// What would be left of the layout then.
    rest: Vec<RECT>,
}

struct Bar {
    sheet: Sheet,
    screen: RECT,
    at: (i32, i32),
    /// How far below the screen's top it hangs, px.
    low: i32,
    pour: Pour,
    cells: Vec<Cell>,
    glide: Glide,
    over: Option<(usize, usize)>,
}

/// Shows where the window would go, right behind it.
struct Mark {
    hwnd: HWND,
    at: [Spring; 4],
    on: Spring,
}

impl Drop for Mark {
    fn drop(&mut self) {
        // SAFETY: our own window, not used again.
        let _ = unsafe { DestroyWindow(self.hwnd) };
    }
}

pub(crate) struct Tiles {
    hook: HWINEVENTHOOK,
    drag: Option<Drag>,
    bar: Option<Bar>,
    mark: Option<Mark>,
    /// Windows we put somewhere: how large they are there, and were before.
    sizes: HashMap<isize, (Size, Size)>,
}

impl Drop for Tiles {
    fn drop(&mut self) {
        // SAFETY: our own hook.
        let _ = unsafe { UnhookWinEvent(self.hook) };
        restore();
    }
}

impl Tiles {
    /// Put it there; `before`: how large it is again once it's taken away.
    unsafe fn settle(&mut self, hwnd: HWND, to: RECT, before: Size) {
        put(hwnd, to);
        let mut there = RECT::default();
        let _ = GetWindowRect(hwnd, &mut there);
        self.sizes.insert(hwnd.0 as isize, (size(&there), before));
    }

    /// The same for one that isn't being dragged, over all others.
    pub(crate) unsafe fn fill(&mut self, hwnd: HWND, to: RECT) {
        // One that was maximised and then minimised is maximised first.
        for _ in 0..2 {
            if IsZoomed(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            }
        }
        let mut now = RECT::default();
        let _ = GetWindowRect(hwnd, &mut now);
        let before = self.sizes.remove(&(hwnd.0 as isize)).filter(|s| s.0 == size(&now)).map_or(size(&now), |s| s.1);
        self.settle(hwnd, to, before);
        let _ = SetWindowPos(hwnd, Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }

    /// Those we placed before that fill this part between them: nobody else is to go there. `new`: the windows it's
    /// about now.
    pub(crate) unsafe fn taken_by(&self, part: RECT, new: &[isize]) -> Option<Vec<isize>> {
        let new: Vec<RECT> = new.iter().filter_map(|w| seen_at(HWND(*w as *mut _))).collect();
        taken(part, &new, |p| {
            let top = GetAncestor(WindowFromPoint(p), GA_ROOT);
            self.sizes.contains_key(&(top.0 as isize)).then(|| seen_at(top)).flatten().map(|r| (top.0 as isize, r))
        })
    }
}

/// Where a window can be seen: its frame reaches a little further.
unsafe fn seen_at(hwnd: HWND) -> Option<RECT> {
    let mut seen = RECT::default();
    DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut seen).cast(), std::mem::size_of::<RECT>() as u32).ok()?;
    Some(seen)
}

fn size(r: &RECT) -> Size {
    (r.right - r.left, r.bottom - r.top)
}

/// The box of a cell on the bar, design px from the bar's corner.
fn cell_box(i: usize) -> D2D_RECT_F {
    let (x, y) = (PAD + (i % ACROSS) as f32 * (CELL_W + BETWEEN), PAD + (i / ACROSS) as f32 * (CELL_H + BETWEEN));
    rect(x, y, x + CELL_W, y + CELL_H)
}

fn bar_size(cells: usize) -> (f32, f32) {
    let rows = cells.div_ceil(ACROSS) as f32;
    (2.0 * PAD + ACROSS as f32 * (CELL_W + BETWEEN) - BETWEEN, 2.0 * PAD + rows * (CELL_H + BETWEEN) - BETWEEN)
}

/// One of its parts in a box.
pub(crate) fn part_box(b: &D2D_RECT_F, z: &Zone, space: f32) -> D2D_RECT_F {
    let (w, h) = (b.right - b.left, b.bottom - b.top);
    let half = space / 2.0;
    rect(b.left + w * z[0] as f32 / 1000.0 + half, b.top + h * z[1] as f32 / 1000.0 + half, b.left + w * z[2] as f32 / 1000.0 - half, b.top + h * z[3] as f32 / 1000.0 - half)
}

/// The cell and its part there, design px from the bar's corner.
fn hit(cells: &[Cell], (x, y): (f32, f32)) -> Option<(usize, usize)> {
    let i = (0..cells.len()).find(|i| contains(&cell_box(*i), x, y))?;
    match &cells[i] {
        Cell::Parts(zones) => Some((i, zones.iter().position(|z| contains(&part_box(&cell_box(i), z, 0.0), x, y))?)),
        Cell::Kept(_) => Some((i, 0)),
    }
}

/// Put it there by what can be seen of it: its frame reaches a little further.
unsafe fn put(hwnd: HWND, to: RECT) {
    if IsZoomed(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    // Twice: on a screen of another scale it's resized by that, and its frame with it.
    for _ in 0..2 {
        let (mut all, mut seen) = (RECT::default(), RECT::default());
        if GetWindowRect(hwnd, &mut all).is_err() || DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut seen).cast(), std::mem::size_of::<RECT>() as u32).is_err() || seen == to {
            return;
        }
        let (left, top) = (to.left - (seen.left - all.left), to.top - (seen.top - all.top));
        let (right, bottom) = (to.right + (all.right - seen.right), to.bottom + (all.bottom - seen.bottom));
        let _ = SetWindowPos(hwnd, None, left, top, right - left, bottom - top, SWP_NOZORDER | SWP_NOACTIVATE);
    }
}

impl App {
    /// It's on with the redesigned desktop, until it's switched off.
    pub(crate) unsafe fn update_tiles(&mut self) {
        let on = self.desk.is_some() && self.prefs.has(Part::Tiles);
        if on == self.tiles.is_some() {
            return;
        }
        self.tiles = None;
        if on {
            dock::keep_guard();
            let hook = SetWinEventHook(EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
            self.tiles = Some(Tiles { hook, drag: None, bar: None, mark: None, sizes: HashMap::new() });
            windows_does(false);
        }
    }

    pub(crate) unsafe fn on_drag(&mut self, begins: bool, hwnd: HWND) {
        let Some(tiles) = &mut self.tiles else { return };
        if !begins {
            return self.drag_ends(hwnd);
        }
        // One that can't be sized goes nowhere, as with Windows.
        let sizes = WINDOW_STYLE(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32).contains(WS_THICKFRAME);
        let mut r = RECT::default();
        if sizes && GetWindowRect(hwnd, &mut r).is_ok() {
            tiles.drag = Some(Drag { hwnd, first: r, last: r, moves: false, target: None, rest: Vec::new() });
            SetTimer(Some(self.hwnd), DRAG_TIMER, DRAG_MS, None);
        }
    }

    unsafe fn drag_ends(&mut self, hwnd: HWND) {
        let _ = KillTimer(Some(self.hwnd), DRAG_TIMER);
        windows_does(false); // it may have been changed in Settings since
        let Some(tiles) = &mut self.tiles else { return };
        let Some(drag) = tiles.drag.take() else { return };
        if let Some(bar) = &mut tiles.bar {
            bar.pour.close();
        }
        if let Some(mark) = &mut tiles.mark {
            mark.on.set_target(0.0, spring::VANISH);
        }
        self.keep_going();
        let Some(tiles) = &mut self.tiles else { return };
        let mut now = RECT::default();
        // Back where it was: Esc was pressed.
        if !drag.moves || drag.hwnd != hwnd || GetWindowRect(hwnd, &mut now).is_err() || now == drag.first {
            return;
        }
        tiles.sizes.retain(|h, _| IsWindow(Some(HWND(*h as *mut _))).as_bool());
        let key = hwnd.0 as isize;
        let before = tiles.sizes.remove(&key).filter(|s| s.0 == size(&now)).map(|s| s.1);
        match drag.target {
            Some(Target::Place(to)) => {
                tiles.settle(hwnd, to, before.unwrap_or(size(&now)));
                self.offer_windows(hwnd, drag.rest);
            }
            Some(Target::Whole(_)) => {
                let _ = ShowWindow(hwnd, SW_MAXIMIZE);
            }
            Some(Target::Kept(i)) => self.on_layout(&Action::LayoutBring(i)),
            // Taken from its place: as large as it was before, still under the pointer.
            None => {
                let mut p = POINT::default();
                if let (Some((w, h)), Ok(())) = (before, GetCursorPos(&mut p)) {
                    let left = p.x - (p.x - now.left) * w / size(&now).0.max(1);
                    let _ = SetWindowPos(hwnd, None, left, now.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                }
            }
        }
    }

    /// Where's the pointer with it now?
    pub(crate) unsafe fn drag_tick(&mut self) {
        let s = self.dpi_scale;
        // Below the notch or the bar, if one is at the top there.
        let ours = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY);
        let low = if self.prefs.edge == Edge::Top || self.prefs.has(Part::Bar) { (desk::BAR_H * s).round() as i32 } else { 0 };
        let Some(drag) = self.tiles.as_mut().and_then(|t| t.drag.as_mut()) else {
            let _ = KillTimer(Some(self.hwnd), DRAG_TIMER);
            return;
        };
        let (mut p, mut r) = (POINT::default(), RECT::default());
        if GetCursorPos(&mut p).is_err() || GetWindowRect(drag.hwnd, &mut r).is_err() {
            return;
        }
        let was = std::mem::replace(&mut drag.last, r);
        // The same size somewhere else. (One that was maximised changes its size once first.)
        drag.moves |= size(&was) == size(&r) && was != r;
        if !drag.moves {
            return;
        }
        let hwnd = drag.hwnd;
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let here = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(here, &mut info);
        let (screen, work) = (info.rcMonitor, info.rcWork);
        let low = if here == ours { low } else { 0 };

        let bar = self.tiles.as_ref().and_then(|t| t.bar.as_ref()).filter(|b| !b.pour.closing());
        let near = match bar {
            Some(b) => b.screen == screen && p.y < b.at.1 + b.sheet.size.1 + ((FAR - MARGIN) * s) as i32,
            None => p.y < screen.top + low + (NEAR * s) as i32,
        };
        if near && bar.is_none() {
            self.open_tiles(screen, low);
        }
        let Some(tiles) = &mut self.tiles else { return };
        let (mut target, mut rest) = (None, Vec::new());
        if let Some(bar) = &mut tiles.bar {
            if !near {
                bar.pour.close();
            } else if !bar.pour.closing() {
                let (w, _) = bar_size(bar.cells.len());
                let left = (screen.left + screen.right) as f32 / 2.0 - w / 2.0 * s;
                let at = ((p.x as f32 - left) / s, (p.y - screen.top - bar.low) as f32 / s - LOOSE);
                bar.over = hit(&bar.cells, at);
                bar.glide.to(bar.over.map(|(i, k)| match &bar.cells[i] {
                    Cell::Parts(zones) => part_box(&cell_box(i), &zones[k], SPACE),
                    Cell::Kept(_) => cell_box(i),
                }));
                target = bar.over.map(|(i, k)| match &bar.cells[i] {
                    Cell::Parts(zones) if zones[k] == ALL => Target::Whole(work),
                    Cell::Parts(zones) => {
                        rest = others(zones, zones[k], work);
                        Target::Place(place(zones[k], work))
                    }
                    Cell::Kept(n) => Target::Kept(*n),
                });
            }
        }
        if target.is_none() && snaps() {
            let alone = |x: i32, y: i32| MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONULL).is_invalid();
            let open = [alone(screen.left - 1, p.y), alone(p.x, screen.top - 1), alone(screen.right, p.y)];
            target = at_edge(p, work, open).map(|z| {
                rest = others(around(z), z, work);
                if z == ALL { Target::Whole(work) } else { Target::Place(place(z, work)) }
            });
        }
        if let Some(drag) = &mut tiles.drag {
            (drag.target, drag.rest) = (target, rest);
        }
        let to = match target {
            Some(Target::Place(r) | Target::Whole(r)) => Some(r),
            _ => None,
        };
        if to.is_some() || tiles.mark.is_some() {
            self.show_mark(hwnd, to, r);
        }
        // Nothing moves until it's near an edge; and the notch itself doesn't.
        if self.tiles.as_ref().is_some_and(|t| t.bar.is_some() || t.mark.is_some()) {
            self.keep_going();
        }
    }

    unsafe fn open_tiles(&mut self, screen: RECT, low: i32) {
        if let Some(bar) = self.tiles.as_mut().and_then(|t| t.bar.as_mut()).filter(|b| b.screen == screen) {
            return bar.pour.back();
        }
        let stands = screen.bottom - screen.top > screen.right - screen.left;
        let turn = |zones: &[Zone]| zones.iter().map(|z| if stands { turned(*z) } else { *z }).collect();
        let mut cells: Vec<Cell> = LAYOUTS.iter().map(|l| Cell::Parts(turn(l))).collect();
        cells.extend(self.prefs.own_tiles.iter().map(|l| Cell::Parts(l.clone())));
        let left = 3 * ACROSS - cells.len();
        cells.extend((0..self.layouts.len()).take(left).map(Cell::Kept));
        let s = self.dpi_scale;
        let (w, h) = bar_size(cells.len());
        let Ok(mut sheet) = Sheet::new(w!("OpenNotchTiles"), dock_view::strip_proc, WS_EX_NOACTIVATE | WS_EX_TRANSPARENT) else { return };
        let size = (((w + 2.0 * MARGIN) * s) as i32, ((h + LOOSE + MARGIN) * s) as i32);
        if sheet.fit(size).is_err() {
            return;
        }
        let bar = Bar { at: ((screen.left + screen.right - size.0) / 2, screen.top + low), sheet, screen, low, pour: Pour::new(), cells, glide: Glide::new(), over: None };
        let hwnd = bar.sheet.hwnd;
        if let Some(tiles) = &mut self.tiles {
            tiles.bar = Some(bar);
        }
        self.in_use();
        let _ = self.draw_tiles();
        glass::show_window(hwnd, SW_SHOWNOACTIVATE);
        self.start_afresh();
    }

    /// The place it would go to: out of the window, and from one to the next.
    unsafe fn show_mark(&mut self, dragged: HWND, to: Option<RECT>, from: RECT) {
        let Some(tiles) = &mut self.tiles else { return };
        if tiles.mark.is_none() {
            let class = w!("OpenNotchMark");
            let Ok(module) = GetModuleHandleW(None) else { return };
            let instance: HINSTANCE = module.into();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(dock_view::strip_proc), hInstance: instance, lpszClassName: class, hbrBackground: HBRUSH(GetStockObject(WHITE_BRUSH).0), ..Default::default() }); // again: fails harmlessly
            let Ok(hwnd) = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance), None) else { return };
            let round = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const round).cast(), 4);
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
            tiles.mark = Some(Mark { hwnd, at: [from.left, from.top, from.right, from.bottom].map(|v| Spring::new(v as f32)), on: Spring::new(0.0) });
        }
        let Some(mark) = &mut tiles.mark else { return };
        if let Some(to) = to {
            for (spring, (v, from)) in mark.at.iter_mut().zip([(to.left, from.left), (to.top, from.top), (to.right, from.right), (to.bottom, from.bottom)]) {
                if mark.on.value < 1.0 {
                    *spring = Spring::new(from as f32);
                }
                spring.set_target(v as f32, spring::MOVE);
            }
            if mark.on.target == 0.0 {
                let _ = SetWindowPos(mark.hwnd, Some(dragged), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
        mark.on.set_target(if to.is_some() { 100.0 } else { 0.0 }, if to.is_some() { spring::TOUCH } else { spring::VANISH });
    }

    pub(crate) unsafe fn step_tiles(&mut self, dt: f32) -> bool {
        let Some(tiles) = &mut self.tiles else { return false };
        let mut moving = false;
        if let Some(mark) = &mut tiles.mark {
            moving |= !mark.on.is_settled() || !mark.at.iter().all(Spring::is_settled);
            mark.at.iter_mut().chain([&mut mark.on]).for_each(|s| s.step(dt));
            if moving {
                let [l, t, r, b] = [0, 1, 2, 3].map(|i| mark.at[i].value.round() as i32);
                let _ = SetWindowPos(mark.hwnd, None, l, t, (r - l).max(1), (b - t).max(1), SWP_NOZORDER | SWP_NOACTIVATE);
                let _ = SetLayeredWindowAttributes(mark.hwnd, COLORREF(0), (mark.on.value.clamp(0.0, 100.0) * 0.62) as u8, LWA_ALPHA);
            }
        }
        if tiles.mark.as_ref().is_some_and(|m| m.on.target == 0.0 && m.on.is_settled()) {
            tiles.mark = None;
        }
        let Some(bar) = &mut tiles.bar else { return moving };
        let mut draws = bar.pour.step(dt);
        draws |= bar.glide.step(dt);
        if bar.pour.gone() {
            glass::show_window(bar.sheet.hwnd, SW_HIDE);
            tiles.bar = None;
            return true;
        }
        if draws {
            let _ = self.draw_tiles();
        }
        moving | draws
    }

    unsafe fn draw_tiles(&mut self) -> Result<()> {
        let Some(bar) = self.tiles.as_mut().and_then(|t| t.bar.take()) else { return Ok(()) };
        let drawn = self.paint_tiles(&bar);
        if let Some(tiles) = &mut self.tiles {
            tiles.bar = Some(bar);
        }
        drawn
    }

    unsafe fn paint_tiles(&self, bar: &Bar) -> Result<()> {
        let s = self.dpi_scale;
        let y = |v: f32| v * s;
        let (w, h) = bar_size(bar.cells.len());
        let loose = bar.pour.loose();
        let to = rect(y(MARGIN), y(LOOSE), y(MARGIN + w), y(LOOSE + h));
        // Out of the notch's place in the middle.
        let half = CLOSED.0 / 2.0;
        let mut r = bar.pour.between(rect(y(MARGIN + w / 2.0 - half), 0.0, y(MARGIN + w / 2.0 + half), 0.0), to);
        r.top = y(LOOSE) * loose;
        r.bottom = r.bottom.max(r.top);
        let held = if self.pill() { RADIUS } else { -SHOULDER };
        let body = Body { r, top: y(held + (RADIUS - held) * loose), bottom: y(RADIUS), up: None };
        self.on_sheet(&bar.sheet, |t, brush| self.draw_body(t, brush, &body, || {
            t.SetTransform(&Matrix3x2::translation(y(MARGIN), y(LOOSE)));
            let scaled = |r: D2D_RECT_F| rect(y(r.left), y(r.top), y(r.right), y(r.bottom));
            for (i, cell) in bar.cells.iter().enumerate() {
                self.arriving(t, bar.pour.row(i / ACROSS * 2 + i % ACROSS / 2), scaled(cell_box(i)), || {
                    let b = cell_box(i);
                    let on = bar.over.is_some_and(|o| o.0 == i);
                    match cell {
                        Cell::Parts(zones) => for z in zones {
                            self.ink(0xFFFFFF, if on { 0.26 } else { 0.14 });
                            self.round_box(t, brush, scaled(part_box(&b, z, SPACE)), 5.0);
                        },
                        Cell::Kept(n) => {
                            self.ink(0xFFFFFF, if on { 0.2 } else { 0.08 });
                            self.round_box(t, brush, scaled(b), 9.0);
                            self.ink(0xFFFFFF, 0.9);
                            self.gfx.icon(t, Icon::Layout, y((b.left + b.right) / 2.0), y(b.top + 17.0), y(14.0), brush);
                            let name = self.layouts.get(*n).map_or("", |l| l.name.as_str());
                            self.gfx.text(t, name, &self.gfx.fonts.caption, rect(y(b.left + 6.0), y(b.top + 29.0), y(b.right - 6.0), y(b.top + 43.0)), brush);
                        }
                    }
                });
            }
            // The part under the pointer, sliding from one to the next.
            if let Some((r, on)) = bar.glide.lit().filter(|_| !bar.over.is_some_and(|o| matches!(bar.cells[o.0], Cell::Kept(_)))) {
                self.ink(0xFFFFFF, 0.9 * on * bar.pour.frame());
                self.round_box(t, brush, scaled(r), 5.0);
            }
            t.SetTransform(&Matrix3x2::identity());
        }))?;
        bar.sheet.show(Some(bar.at), 1.0)
    }
}

/// How far it is from what it came out of, once it has let go.
const LOOSE: f32 = 8.0;
/// Between the parts of a layout on it.
const SPACE: f32 = 3.0;

#[cfg(test)]
#[path = "tests/tiles.rs"]
pub(crate) mod tests;
