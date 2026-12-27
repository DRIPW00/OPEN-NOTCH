//! Alt+Tab (Settings > Window management > Alt + Tab): your windows as live pictures on a wall that curves around
//! you, the chosen one in the middle with its name below. keys.rs catches the keys; switcher.rs is for
//! where it can't. After an idea from reactbits.dev (user, 27 Dec 2026).
//!
//! What it's made of is in pane.rs: Windows draws and moves all of it.
//!
//! Without the redesigned desktop, over games and where these calls don't work, Windows' own Alt+Tab opens.

use super::*;
use pane::*;
use sheet::Sheet;
use windows::core::HSTRING;
use windows::UI::Composition::ContainerVisual;
use windows_numerics::Vector3;

/// It shows, Alt is looked at, or it's gone.
pub(crate) const WALL_TIMER: usize = 32;
/// Windows' own switcher has to close before we can switch.
pub(crate) const GOING_TIMER: usize = 33;
const GOING_MS: u32 = 10;
/// So often at most.
const GOES: u32 = 40;
/// The window has to be in front for so many looks: Windows' own takes that back once more, unseen, if one of its
/// windows was closed.
const HOLDS: u32 = 6;
/// Right after yours, our first Esc doesn't close it (why isn't known); one a little later does: after so many looks.
const ESC_AGAIN: u32 = 4;
/// Is Alt still down? It may go up where we don't hear of it: on the lock screen, say.
const LOOK_MS: u32 = 100;
/// The same while a window closes.
const SHUT_MS: u32 = 30;
/// Let go sooner, and it only switches: nothing flashes up.
const TAP_MS: u32 = 50;

/// So wide is a card, of the screen: the wall goes past both its sides then.
const CARD: f32 = 0.22;
/// A card is so many strips.
const STRIPS: usize = 12;
/// It comes in from this much smaller, and goes this much larger.
const FROM: f32 = 0.94;
const TO: f32 = 1.06;
/// Below the cards, design px: the name, the title, and how many there are.
const NAME: f32 = 34.0;
const TITLE: f32 = 60.0;
const COUNT: f32 = 110.0;
const BUTTON: f32 = 16.0;
/// Half a line's height.
const LINE: f32 = 14.0;
/// Of the buttons, from the middle.
const BESIDE: f32 = 62.0;

#[cfg(test)]
thread_local! {
    /// Windows made up for the pictures.
    pub(crate) static LIST: std::cell::RefCell<Option<Vec<Card>>> = const { std::cell::RefCell::new(None) };
}

/// A window on it.
#[cfg_attr(test, derive(Clone))]
pub(crate) struct Card {
    pub(crate) window: isize,
    pub(crate) name: String,
    pub(crate) title: String,
}

pub(crate) struct Wall {
    cards: Vec<Card>,
    /// You're in the first of them now; else on the desktop.
    inside: bool,
    /// The one that's chosen. It goes on counting as the wall goes round.
    to: i32,
    /// Where the first of them is. That changes as windows are closed, so that the wall needn't move for it.
    base: i32,
    /// Windows that were told to close, and when.
    closing: Vec<(isize, Instant)>,
    /// How many have, and how far from the middle the last one was: the others close up from there.
    gaps: (usize, i32),
    /// Where the wall is, in hundredths of a card, as Windows moves it: for the pointer.
    pos: Spring,
    since: Instant,
    /// It's on its way out.
    leaves: bool,
    hover: Option<Spot>,
    shown: Option<Shown>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Card(usize),
    /// A button: so many windows on.
    Turn(i32),
}

/// What there is of it on the screen.
struct Shown {
    /// By place: with few windows each has more than one.
    pictures: Vec<Option<Picture>>,
    /// What the cards are on, and that with the names.
    cards: ContainerVisual,
    all: ContainerVisual,
    /// The names, one below the other, and how many there are. Only drawn on: the pane shows them.
    _names: Sheet,
    count: Sheet,
    /// The middle of the wall on the screen, px, and how large a card is there.
    middle: (f32, f32),
    card: (f32, f32),
    pane: Pane,
}

// ---- Where things are

/// What's there, `x` and `y` px from the middle of the wall: which place.
fn spot_at((x, y): (f32, f32), card: (f32, f32), pos: f32, places: usize, s: f32) -> Option<Spot> {
    let below = y - card.1 / 2.0 - COUNT * s;
    if let Some(by) = [-1, 1].into_iter().find(|by| (x - *by as f32 * BESIDE * s).hypot(below) <= (BUTTON + 4.0) * s) {
        return Some(Spot::Turn(by));
    }
    (0..places).find(|i| {
        let middle = away(*i, pos, places) * STEP;
        let edge = |t: f32| point(t.clamp(-1.57, 1.57), card.0);
        let ((x0, w0), (x1, w1)) = (edge(middle - WIDE / 2.0), edge(middle + WIDE / 2.0));
        let (x0, x1) = (x0 / w0, x1 / w1);
        let along = (x - x0) / (x1 - x0).max(1.0);
        (0.0..=1.0).contains(&along) && y.abs() <= card.1 / 2.0 / (w0 + (w1 - w0) * along)
    }).map(Spot::Card)
}

/// How far place `i` is from the middle, for Windows to work out. While a gap closes, all beyond it are still one
/// further out; each gap has a number of its own in `state`, as one that's still moving can't be set anew.
fn along(i: usize, places: usize, (n, at): (usize, i32)) -> String {
    let d = away_then(i, places);
    match n {
        0 => d,
        _ if at >= 0 => format!("({d} + s.gap{n} * Clamp({d} + {:?}, 0.0, 1.0))", 1.0 - at as f32),
        _ => format!("({d} - s.gap{n} * Clamp({:?} - {d}, 0.0, 1.0))", 1.0 + at as f32),
    }
}

// ---- Which windows

thread_local! {
    /// Those you were in, the last one first. By how they lie over each other alone, one that's always on
    /// top would come before the one you were in last.
    static LAST: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}

/// A window came to the front.
pub(crate) unsafe fn note(window: HWND) {
    let window = window.0 as isize;
    LAST.with(|l| {
        let mut l = l.borrow_mut();
        l.retain(|w| *w != window);
        l.insert(0, window);
        l.truncate(64);
    });
}

/// The one of them a window is, or belongs to: a dialog isn't on the wall itself.
unsafe fn one_of(there: &[(isize, String)], window: isize) -> isize {
    if there.iter().any(|w| w.0 == window) { window } else { GetAncestor(HWND(window as *mut _), GA_ROOTOWNER).0 as isize }
}

/// `front` first, then as you were in them, then as they lie.
fn in_order(mut there: Vec<(isize, String)>, front: isize, last: &[isize]) -> Vec<(isize, String)> {
    there.sort_by_key(|(w, _)| if *w == front { 0 } else { last.iter().position(|l| l == w).map_or(usize::MAX, |i| i + 1) });
    there
}

impl App {
    /// All of them, and whether the first is the one you're in.
    pub(crate) unsafe fn cards(&self) -> (Vec<Card>, bool) {
        #[cfg(test)]
        if let Some(list) = LIST.with(|l| l.borrow().clone()) {
            return (list, true);
        }
        let untitled = self.untitled();
        let there: Vec<_> = dock::every().into_iter().filter(|w| !w.1.is_empty() || untitled.contains(&w.0)).map(|w| (w.0 .0 as isize, w.1)).collect();
        let last: Vec<isize> = LAST.with(|l| l.borrow().iter().map(|w| one_of(&there, *w)).collect());
        // Windows' own switcher is in front of the one you're in.
        let before = || last.iter().find(|l| there.iter().any(|w| w.0 == **l)).copied().unwrap_or_default();
        let front = if switcher::in_front() { before() } else { one_of(&there, GetForegroundWindow().0 as isize) };
        let there = in_order(there, front, &last);
        let inside = there.first().is_some_and(|w| w.0 == front);
        let cards = there.into_iter().map(|(window, title)| {
            let name = self.desk.as_ref().and_then(|d| d.dock.dock.name_of(window)).unwrap_or_else(|| {
                let mut pid = 0;
                GetWindowThreadProcessId(HWND(window as *mut _), Some(&mut pid));
                privacy::name_of(pid)
            });
            // A Store app's frame: its title is the app's name.
            let name = if name.starts_with("Application Frame") && !title.is_empty() { title.clone() } else { name };
            Card { window, title: if title == name { String::new() } else { title }, name }
        }).collect();
        (cards, inside)
    }

    /// Alt+Tab, or an arrow key: so many windows on. `again`: the key is held down.
    pub(crate) unsafe fn wall_turn(&mut self, by: i32, again: bool) {
        if self.wall.as_ref().is_some_and(|w| w.leaves) {
            self.wall_gone();
        }
        if let Some(wall) = &mut self.wall {
            // Held, it goes on as fast as it can be followed.
            if !again || (wall.now() - wall.to as f32).abs() < 0.35 {
                wall.go_to(wall.to + by);
                self.write_count();
            }
            return;
        }
        if again || self.desk.is_none() {
            return;
        }
        self.going = None; // you're off again already
        self.close_overview(true);
        self.close_assist(false);
        self.close_grab();
        self.close_menu(true);
        self.close_start(true); // the window you were in is in front again
        self.peek.want(None);
        let (cards, inside) = self.cards();
        if cards.is_empty() {
            keys::close_theirs();
            return;
        }
        // From the desktop the first is the one you were in last.
        let to = if cards.len() < 2 { 0 } else if inside { by } else { by.min(0) };
        self.wall = Some(Wall { cards, inside, to, base: 0, closing: Vec::new(), gaps: (0, 0), pos: Spring::new(to as f32 * 100.0), since: Instant::now(), leaves: false, hover: None, shown: None });
        SetTimer(Some(self.hwnd), WALL_TIMER, TAP_MS, None);
    }

    /// Switch to the one in the middle.
    pub(crate) unsafe fn wall_go(&mut self) {
        let Some(wall) = self.wall.as_ref().filter(|w| !w.leaves) else { return };
        let going = |w: isize| wall.closing.iter().any(|c| c.0 == w && c.1.elapsed() < ASKS);
        let window = wall.cards[wall.chosen()].window;
        // One that's just closing: you stay where you are, or go to the one from before if it's that.
        let (window, large) = match wall.cards.iter().map(|c| c.window).find(|w| !going(*w)) {
            _ if !going(window) => (window, TO),
            Some(stays) if wall.inside => (stays, FROM),
            _ => return self.wall_back(),
        };
        let window = HWND(window as *mut _);
        self.wall_leaves(large);
        // What it asks you is in front of it, and has to be answered first.
        let asks = GetLastActivePopup(window);
        let window = if IsWindowVisible(asks).as_bool() { asks } else { window };
        if switcher::is_open() {
            self.goes_to(window.0 as isize);
        } else {
            dock_view::switch_to(window);
        }
    }

    /// Close the one in the middle; it stays on the wall until it has gone. One that asks something first stays,
    /// and letting go leads to what it asks.
    pub(crate) unsafe fn wall_shut(&mut self) {
        let Some(wall) = self.wall.as_mut().filter(|w| !w.leaves) else { return };
        let window = wall.cards[wall.chosen()].window;
        if !wall.closing.iter().any(|c| c.0 == window) && shut(window) {
            wall.closing.push((window, Instant::now()));
            SetTimer(Some(self.hwnd), WALL_TIMER, SHUT_MS, None);
        }
    }

    /// It has gone: the others close up.
    unsafe fn wall_without(&mut self, window: isize) {
        let Some(mut wall) = self.wall.take() else { return };
        wall.without(window);
        let left = !wall.cards.is_empty();
        if left {
            let _ = self.refill(&mut wall);
        }
        self.wall = Some(wall);
        if left {
            self.write_count();
        } else {
            self.wall_back();
        }
    }

    /// The wall with the cards there are now, in place of those before.
    unsafe fn refill(&self, wall: &mut Wall) -> Result<()> {
        let Some(shown) = &wall.shown else { return Ok(()) };
        let gap = format!("gap{}", wall.gaps.0);
        shown.pane.state.InsertScalar(&HSTRING::from(gap.as_str()), 1.0)?;
        let (all, cards, names) = self.new_cards(&shown.pane, wall, shown.middle, shown.card)?;
        let Some(shown) = &mut wall.shown else { return Ok(()) };
        let was = (std::mem::take(&mut shown.pictures), std::mem::replace(&mut shown._names, names), std::mem::replace(&mut shown.all, all));
        shown.cards = cards;
        wall.bring()?;
        let Some(shown) = &wall.shown else { return Ok(()) };
        shown.pane.all.Children()?.Remove(&was.2)?;
        shown.pane.springs(&gap, 0.0, 0.0) // and all of it shows at once; what was there before goes after that
    }

    /// Has it closed by now?
    pub(crate) unsafe fn wall_goes_on(&mut self) {
        let Some((window, looks, held)) = self.going.take() else {
            let _ = KillTimer(Some(self.hwnd), GOING_TIMER);
            return;
        };
        let open = switcher::is_open();
        if held > 0 && !switcher::in_front() && GetForegroundWindow().0 as isize != window {
            return; // you went somewhere else meanwhile: the next look ends it
        }
        let there = !open && (window == 0 || GetForegroundWindow().0 as isize == window && !IsIconic(HWND(window as *mut _)).as_bool());
        if open && looks % ESC_AGAIN == ESC_AGAIN - 1 {
            keys::esc();
        } else if !open && !there {
            dock_view::switch_to(HWND(window as *mut _));
        }
        let held = if there { held + 1 } else { 0 };
        if held < HOLDS && looks < GOES {
            self.going = Some((window, looks + 1, held));
        }
    }

    /// Stay where you are.
    pub(crate) unsafe fn wall_back(&mut self) {
        let from = self.wall.as_ref().filter(|w| w.inside).map_or(0, |w| w.cards[0].window);
        if self.wall_leaves(FROM) {
            self.goes_to(from);
        }
    }

    /// As soon as Windows' own switcher has closed: nobody else can switch before. 0: only see to it that it does.
    unsafe fn goes_to(&mut self, window: isize) {
        self.going = Some((window, 0, 0));
        SetTimer(Some(self.hwnd), GOING_TIMER, GOING_MS, None);
    }

    /// `large`: how large it is in the end. True if it was in place of Windows' own, which closes as well.
    unsafe fn wall_leaves(&mut self, large: f32) -> bool {
        let theirs = keys::close_theirs();
        let _ = KillTimer(Some(self.hwnd), WALL_TIMER);
        let Some(wall) = self.wall.as_mut().filter(|w| !w.leaves) else { return theirs };
        let Some(shown) = &wall.shown else {
            self.wall = None;
            return theirs;
        };
        wall.leaves = true;
        let _ = shown.pane.state.InsertScalar(&HSTRING::from("from"), large);
        SetTimer(Some(self.hwnd), WALL_TIMER, shown.pane.go(), None);
        theirs
    }

    /// Nothing of it is left.
    unsafe fn wall_gone(&mut self) {
        let _ = KillTimer(Some(self.hwnd), WALL_TIMER);
        if self.wall.take().is_some_and(|w| w.shown.is_some()) {
            stay_on_top(self.hwnd);
            self.check_covered();
            self.watch_windows(); // the bar and the dock didn't look at their colours meanwhile
        }
    }

    /// It's time to show it, or for it to be gone; or is Alt still down?
    pub(crate) unsafe fn wall_tick(&mut self) {
        let Some(wall) = &self.wall else { return self.wall_gone() };
        if wall.leaves {
            return self.wall_gone();
        }
        if GetAsyncKeyState(VK_MENU.0 as i32) >= 0 {
            return self.wall_back();
        }
        if wall.shown.is_none() {
            SetTimer(Some(self.hwnd), WALL_TIMER, LOOK_MS, None);
            if self.show_wall().is_err() {
                // Windows' own from now on, until something changes.
                keys::take_tab(false);
                self.wall_back();
            }
            return;
        }
        for window in wall.closing.iter().map(|c| c.0).filter(|w| !still_there(*w)).collect::<Vec<_>>() {
            self.wall_without(window);
        }
        if self.wall.as_ref().is_some_and(|w| !w.leaves && w.closing.is_empty()) {
            SetTimer(Some(self.hwnd), WALL_TIMER, LOOK_MS, None);
        }
    }

    unsafe fn show_wall(&mut self) -> Result<()> {
        self.try_calls();
        let Some(mut wall) = self.wall.take() else { return Ok(()) };
        let shown = self.new_wall(&wall);
        let done = shown.and_then(|shown| {
            wall.shown = Some(shown);
            wall.bring()?;
            wall.shown.as_ref().map_or(Ok(()), |s| s.pane.come())
        });
        self.wall = Some(wall);
        self.write_count();
        done
    }

    /// Nothing can be seen of it yet.
    unsafe fn new_wall(&self, wall: &Wall) -> Result<Shown> {
        let s = self.dpi_scale;
        let pane = self.new_pane(w!("OpenNotchWall"), wall_proc, false, true, None)?;
        let ((w, h), work) = (pane.size(), pane.work);
        let shape = (work.right - work.left) as f32 / (work.bottom - work.top).max(1) as f32;
        let wide = (w * CARD).round();
        let card = (wide, (wide / shape.clamp(1.2, 2.0)).round());
        let middle = ((w / 2.0).round(), (h / 2.0 - 36.0 * s).round());
        let (maker, state, all) = (&pane.maker, &pane.state, &pane.all);
        state.InsertScalar(&HSTRING::from("pos"), wall.to as f32)?;
        state.InsertScalar(&HSTRING::from("from"), FROM)?;
        // It grows as it comes.
        all.SetCenterPoint(Vector3 { X: middle.0, Y: middle.1, Z: 0.0 })?;
        follows(maker, state, all, "Scale", "Vector3(s.from + (1.0 - s.from) * s.on, s.from + (1.0 - s.from) * s.on, 1.0)")?;
        let room = ((BESIDE + BUTTON + 4.0) * 2.0 * s, (BUTTON + 4.0) * 2.0 * s);
        let count = drawn_only((room.0 as i32, room.1 as i32))?;
        count.show(None, 1.0).ok();
        let shows = behind::drawn_on(maker, count.hwnd, rect(0.0, 0.0, room.0, room.1))?;
        let below = (middle.1 + card.1 / 2.0).round();
        shows.SetOffset(Vector3 { X: (middle.0 - room.0 / 2.0).round(), Y: (below + COUNT * s - room.1 / 2.0).round(), Z: 0.0 })?;
        all.Children()?.InsertAtTop(&shows)?;
        let (all, cards, names) = self.new_cards(&pane, wall, middle, card)?;
        Ok(Shown { pictures: Vec::new(), cards, all, _names: names, count, middle, card, pane })
    }

    /// What the cards and their names are on, that for the cards alone, and the names as they're drawn.
    unsafe fn new_cards(&self, pane: &Pane, wall: &Wall, middle: (f32, f32), card: (f32, f32)) -> Result<(ContainerVisual, ContainerVisual, Sheet)> {
        let s = self.dpi_scale;
        let (c, maker, state) = (&pane.maker.c, &pane.maker, &pane.state);
        let (all, cards) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        cards.SetTransformMatrix(seen_from(middle, card.0))?;
        all.Children()?.InsertAtTop(&cards)?;
        // The names go along below their cards.
        let row = ((TITLE + LINE - NAME + LINE) * s).ceil();
        let (across, below) = ((card.0 * 0.96).round(), (middle.1 + card.1 / 2.0).round());
        let (n, places) = (wall.cards.len(), wall.places());
        let names = drawn_only((across as i32, row as i32 * n as i32))?;
        self.write_names(&names, &wall.cards, row)?;
        names.show(None, 1.0)?;
        names.rest(); // Windows has them now
        for i in 0..places {
            let top = row * wall.card_at(i) as f32;
            let (one, name) = (c.CreateContainerVisual()?, behind::drawn_on(maker, names.hwnd, rect(0.0, top, across, top + row))?);
            name.SetOffset(Vector3 { X: -across / 2.0, Y: below + (NAME - LINE) * s, Z: 0.0 })?;
            one.Children()?.InsertAtTop(&name)?;
            let (d, r) = (along(i, places, wall.gaps), ROUND * card.0);
            let t = format!("({d} * {STEP:?})");
            follows(maker, state, &one, "Offset.X", &format!("{:?} + {r:?} * Sin{t} / (1.0 - {:?} * (1.0 - Cos{t}))", middle.0, ROUND / AWAY))?;
            follows(maker, state, &one, "Opacity", &format!("Clamp((0.8 - Abs{d}) / 0.4, 0.0, 1.0)"))?;
            all.Children()?.InsertAtTop(&one)?;
        }
        pane.all.Children()?.InsertAtBottom(&all)?;
        Ok((all, cards, names))
    }

    /// Each window's name and title, one below the other, `row` px for each.
    unsafe fn write_names(&self, on: &Sheet, cards: &[Card], row: f32) -> Result<()> {
        let (s, fonts, most) = (self.dpi_scale, &self.gfx.fonts, on.size.0 as f32);
        self.on_sheet(on, |t, brush| {
            for (i, card) in cards.iter().enumerate() {
                let top = row * i as f32 - (NAME - LINE) * s;
                let line = |text: &str, font, y: f32| {
                    let wide = (self.gfx.measure(text, font) + 2.0).min(most);
                    self.gfx.rich(t, text, font, rect((most - wide) / 2.0, top + (y - LINE) * s, (most + wide) / 2.0, top + (y + LINE) * s), brush);
                };
                self.ink(0xFFFFFF, 1.0);
                line(&card.name, &fonts.lyric, NAME);
                self.ink(0xFFFFFF, 0.62);
                line(&card.title, &fonts.artist, TITLE);
            }
        })
    }

    /// Which one it is of how many, and the buttons beside that.
    unsafe fn write_count(&self) {
        let Some((wall, shown)) = self.wall.as_ref().and_then(|w| Some((w, w.shown.as_ref()?))) else { return };
        let (s, fonts, n) = (self.dpi_scale, &self.gfx.fonts, wall.cards.len());
        let (middle, y) = (shown.count.size.0 as f32 / 2.0, shown.count.size.1 as f32 / 2.0);
        let done = self.on_sheet(&shown.count, |t, brush| {
            for (by, icon) in [(-1, Icon::ChevronLeft), (1, Icon::ChevronRight)] {
                let (x, r) = (middle + by as f32 * BESIDE * s, BUTTON * s);
                let hot = wall.hover == Some(Spot::Turn(by));
                self.ink(0xFFFFFF, if hot { 0.28 } else { 0.14 });
                self.round_box(t, brush, rect(x - r, y - r, x + r, y + r), BUTTON);
                self.ink(0xFFFFFF, 0.95);
                self.gfx.icon(t, icon, x, y, 12.0 * s, brush);
            }
            let (now, of) = (format!("{:02}", wall.chosen() + 1), format!(" / {n:02}"));
            let (a, b) = (self.gfx.measure(&now, &fonts.pill), self.gfx.measure(&of, &fonts.artist));
            let left = middle - (a + b) / 2.0;
            let line = |x: f32, wide: f32| rect(x, y - LINE * s, x + wide + 4.0 * s, y + LINE * s);
            self.ink(0xFFFFFF, 1.0);
            self.gfx.text(t, &now, &fonts.pill, line(left, a), brush);
            self.ink(0xFFFFFF, 0.6);
            self.gfx.text(t, &of, &fonts.artist, line(left + a, b), brush);
        });
        let _ = done.and_then(|_| shown.count.show(None, 1.0)).and_then(|_| shown.pane.maker.commit());
    }

    unsafe fn wall_point(&mut self, x: f32, y: f32) {
        let s = self.dpi_scale;
        let Some(wall) = &mut self.wall else { return };
        let spot = wall.spot(x, y, s).filter(|s| matches!(s, Spot::Turn(_)));
        if spot != wall.hover {
            wall.hover = spot;
            self.write_count();
        }
    }

    unsafe fn wall_click(&mut self, x: f32, y: f32) {
        let s = self.dpi_scale;
        let Some(wall) = self.wall.as_mut().filter(|w| !w.leaves) else { return };
        match wall.spot(x, y, s) {
            Some(Spot::Card(i)) => {
                wall.go_to(wall.to + away(i, wall.to as f32, wall.places()).round() as i32);
                self.wall_go();
            }
            Some(Spot::Turn(by)) => self.wall_turn(by, false),
            None => self.wall_back(),
        }
    }
}

impl Wall {
    /// Which of them is in the middle, or on its way there.
    fn chosen(&self) -> usize {
        (self.to - self.base).rem_euclid(self.cards.len().max(1) as i32) as usize
    }

    /// Which one is at that place.
    fn card_at(&self, place: usize) -> usize {
        (place as i32 - self.base).rem_euclid(self.cards.len().max(1) as i32) as usize
    }

    /// That window is gone. The wall stays where it is: the next one is in the middle now if it was that one.
    fn without(&mut self, window: isize) {
        self.closing.retain(|c| c.0 != window);
        let Some(i) = self.cards.iter().position(|c| c.window == window) else { return };
        let (n, chosen) = (self.cards.len() as i32, self.chosen());
        let at = (i as i32 - chosen as i32 + n / 2).rem_euclid(n) - n / 2; // the nearer way round
        self.cards.remove(i);
        self.inside &= i > 0;
        let now = if i < chosen { chosen - 1 } else { chosen % self.cards.len().max(1) };
        (self.base, self.gaps) = (self.to - now as i32, (self.gaps.0 + 1, at));
    }

    fn places(&self) -> usize {
        places(self.cards.len(), past(CARD))
    }

    /// Where it is now, in cards.
    fn now(&mut self) -> f32 {
        let speed = self.shown.as_ref().map_or(1.0, |s| s.pane.speed);
        self.pos.step(std::mem::replace(&mut self.since, Instant::now()).elapsed().as_secs_f32().min(2.0) * speed);
        self.pos.value / 100.0
    }

    unsafe fn go_to(&mut self, to: i32) {
        self.now();
        if self.cards.len() < 2 {
            return;
        }
        self.to = to;
        self.pos.set_target(to as f32 * 100.0, spring::WALL);
        let _ = self.bring(); // one that can't be shown is missing on the wall
        if let Some(shown) = &self.shown {
            let _ = shown.pane.springs("pos", to as f32, self.pos.velocity() / 100.0 * shown.pane.speed);
        }
    }

    /// Have the cards made that are in sight there, or on the way.
    unsafe fn bring(&mut self) -> Result<()> {
        let (places, now, to) = (self.places(), self.pos.value / 100.0, self.to as f32);
        let windows: Vec<isize> = (0..places).map(|i| self.cards[self.card_at(i)].window).collect();
        let Some(shown) = &mut self.shown else { return Ok(()) };
        shown.pictures.resize_with(places, || None);
        for i in 0..places {
            if shown.pictures[i].is_none() && [now, to].iter().any(|at| away(i, *at, places).abs() <= past(CARD) + 0.5) {
                let window = HWND(windows[i] as *mut _);
                let how = Bend { d: &along(i, places, self.gaps), past: past(CARD), row: 0.0, card: shown.card, strips: STRIPS };
                shown.pictures[i] = Some(shown.pane.bent_card(&shown.cards, window, &how)?.0);
            }
        }
        Ok(())
    }

    fn spot(&mut self, x: f32, y: f32, s: f32) -> Option<Spot> {
        let (now, places) = (self.now(), self.places());
        let shown = self.shown.as_ref()?;
        spot_at((x - shown.middle.0, y - shown.middle.1), shown.card, now, places, s)
    }
}

extern "system" fn wall_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let (x, y) = window::mouse_pos(lparam);
        match msg {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => drop(window::with_app(|app| app.wall_point(x, y))),
            WM_LBUTTONUP => drop(window::with_app(|app| app.wall_click(x, y))),
            WM_MOUSEWHEEL => {
                // A touchpad sends many small steps: they turn it as a held key does.
                let by = (wparam.0 >> 16) as i16;
                window::with_app(|app| app.wall_turn(-(by.signum() as i32), (by as i32).abs() < WHEEL_DELTA as i32));
            }
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
#[path = "tests/wall.rs"]
pub(crate) mod tests;
