//! A window has its place in a layout (tiles.rs): the other open ones are offered for what's left of it, live, in one
//! free part after the other. A click puts one there; Esc, or a click anywhere else, and it's over. As Windows does
//! (user, 28 Dec 2026), whose own only comes when Windows itself did the placing. Settings > Window management >
//! Suggest windows for free areas.
//!
//! What it's made of is in pane.rs, how the windows are laid out is Spread's (overview.rs).

use super::*;
use overview::{beside, spread};
use pane::*;
use sheet::Sheet;
use wall::Card;
use windows::UI::Composition::ContainerVisual;
use windows_numerics::Vector3;

pub(crate) const ASSIST_TIMER: usize = 35;
/// More than so many in one part are too small to be told apart: those you used last.
const MOST: usize = 24;
/// Around them, between them, and a name below each, design px.
const AROUND: f32 = 30.0;
const GAP: f32 = 24.0;
const NAME: f32 = 26.0;
/// A name is no wider.
const LONG: f32 = 340.0;

struct Tile {
    window: isize,
    visual: ContainerVisual,
    /// Where it is on the pane, px, and in which row.
    at: (D2D_RECT_F, usize),
    _picture: Picture,
}

pub(crate) struct Assist {
    tiles: Vec<Tile>,
    /// The one the pointer or an arrow key is on.
    on: usize,
    pressed: Option<usize>,
    ring: Ring,
    /// Windows that have a place already, the last one last; and the free parts, this one first.
    placed: Vec<isize>,
    rest: Vec<RECT>,
    /// The part before this one, on its way out; or this one is.
    before: Option<Box<Assist>>,
    leaves: bool,
    _names: Sheet,
    pane: Pane,
}

/// Can we put it somewhere? It can be sized, it answers, and it doesn't run as administrator: Windows refuses even to
/// change nothing about those.
unsafe fn can_be_placed(window: isize) -> bool {
    let hwnd = HWND(window as *mut _);
    let nothing = SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSENDCHANGING | SWP_ASYNCWINDOWPOS;
    WINDOW_STYLE(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32).contains(WS_THICKFRAME) && !IsHungAppWindow(hwnd).as_bool() && SetWindowPos(hwnd, None, 0, 0, 0, 0, nothing).is_ok()
}

/// Where they go in a part that large, in their order: size and name.
fn lay_out(sizes: &[(f32, f32)], (w, h): (f32, f32), s: f32) -> Vec<(D2D_RECT_F, usize)> {
    // Spread's rows go by where the windows are: one after the other here.
    let list: Vec<_> = sizes.iter().enumerate().map(|(i, size)| (*size, (i as f32, i as f32))).collect();
    let by = AROUND.min(w / s * 0.08) * s;
    spread(&list, rect(by, by, w - by, h - by), NAME * s, GAP * s)
}

impl App {
    /// `window` has its place; what's left of the layout is for the others.
    pub(crate) unsafe fn offer_windows(&mut self, window: HWND, rest: Vec<RECT>) {
        self.close_assist(false);
        if !self.prefs.has(Part::Fill) || rest.is_empty() {
            return;
        }
        self.try_calls();
        if !behind::blind() {
            self.assist = None;
            self.next_part(vec![window.0 as isize], rest, None);
        }
    }

    /// The first of the free parts that isn't taken; without one, or without any window for it, it's over.
    unsafe fn next_part(&mut self, mut placed: Vec<isize>, mut rest: Vec<RECT>, before: Option<Box<Assist>>) {
        let new = placed.clone();
        rest.retain(|part| {
            let there = self.tiles.as_ref().and_then(|t| t.taken_by(*part, &new));
            let free = there.is_none();
            placed.splice(0..0, there.into_iter().flatten()); // those stay
            free
        });
        let mut cards = self.cards().0;
        cards.retain(|c| !placed.contains(&c.window) && can_be_placed(c.window));
        cards.truncate(MOST);
        let wait = before.as_ref().map(|b| b.pane.go());
        let next = rest.first().copied().filter(|_| !cards.is_empty()).and_then(|part| self.new_assist(part, &cards).ok());
        match next {
            Some((tiles, ring, names, pane)) => {
                let hwnd = pane.hwnd;
                let _ = pane.ring_round(&ring, tiles.first().map(|t| t.at.0), 5.0 * self.dpi_scale, 11.0 * self.dpi_scale);
                let _ = pane.come();
                self.assist = Some(Assist { tiles, on: 0, pressed: None, ring, placed, rest, before, leaves: false, _names: names, pane });
                self.in_use();
                keys::nudge();
                let _ = SetForegroundWindow(hwnd);
                stay_on_top(self.hwnd); // the notch may hang into it
            }
            None => {
                self.assist = before.map(|b| Assist { leaves: true, ..*b });
                // You're in the one that was placed last.
                if let Some(last) = placed.last().filter(|_| self.assist.is_some()) {
                    dock_view::switch_to(HWND(*last as *mut _));
                }
            }
        }
        if let Some(wait) = wait {
            SetTimer(Some(self.hwnd), ASSIST_TIMER, wait, None);
        }
    }

    /// Nothing can be seen of it yet.
    #[allow(clippy::type_complexity)]
    unsafe fn new_assist(&self, part: RECT, cards: &[Card]) -> Result<(Vec<Tile>, Ring, Sheet, Pane)> {
        let s = self.dpi_scale;
        let pane = self.new_pane(w!("OpenNotchAssist"), assist_proc, true, true, Some(part))?;
        let (c, maker) = (&pane.maker.c, &pane.maker);
        let sizes: Vec<_> = cards.iter().map(|w| Some(size_of(pane.hwnd, HWND(w.window as *mut _))).filter(|s| s.0 >= 1.0 && s.1 >= 1.0).unwrap_or((800.0, 500.0))).collect();
        let places = lay_out(&sizes, pane.size(), s);
        // What each is called, one below the other.
        let (wide, line) = ((LONG * s).ceil(), (NAME * s).ceil());
        let names = drawn_only((wide as i32, line as i32 * cards.len() as i32))?;
        self.on_sheet(&names, |t, brush| {
            for (i, (card, (at, _))) in cards.iter().zip(&places).enumerate() {
                let (text, font) = (if card.title.is_empty() { &card.name } else { &card.title }, &self.gfx.fonts.artist);
                let long = (self.gfx.measure(text, font) + 2.0).min(at.right - at.left + (GAP - 8.0) * s).min(wide);
                self.ink(0xFFFFFF, 0.92);
                self.gfx.rich(t, text, font, rect((wide - long) / 2.0, line * i as f32, (wide + long) / 2.0, line * (i + 1) as f32), brush);
            }
        })?;
        names.show(None, 1.0)?;
        let ring = pane.new_ring(2.0 * s)?;
        let mut tiles = Vec::new();
        for (i, ((card, size), at)) in cards.iter().zip(&sizes).zip(places).enumerate() {
            let (r, visual) = (at.0, c.CreateContainerVisual()?);
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            visual.SetSize(Vector2 { X: w, Y: h })?;
            visual.SetOffset(Vector3 { X: r.left, Y: r.top, Z: 0.0 })?;
            let (round, mut picture) = (Vector2 { X: 7.0 * s, Y: 7.0 * s }, Picture(Vec::new()));
            visual.SetClip(&c.CreateRectangleClipWithSidesAndRadius(0.0, 0.0, w, h, round, round, round, round)?)?;
            let whole = RECT { left: 0, top: 0, right: size.0 as i32, bottom: size.1 as i32 };
            if let Ok((shows, number)) = behind::picture(maker, pane.hwnd, HWND(card.window as *mut _), whole, (w as i32, h as i32)) {
                picture.0.push(number);
                visual.Children()?.InsertAtTop(&shows)?;
            }
            pane.all.Children()?.InsertAtTop(&visual)?;
            let label = behind::drawn_on(maker, names.hwnd, rect(0.0, line * i as f32, wide, line * (i + 1) as f32))?;
            label.SetOffset(Vector3 { X: ((r.left + r.right - wide) / 2.0).round(), Y: r.bottom + 5.0 * s, Z: 0.0 })?;
            pane.all.Children()?.InsertAtTop(&label)?;
            tiles.push(Tile { window: card.window, visual, at, _picture: picture });
        }
        pane.all.Children()?.InsertAtTop(&ring.0)?;
        Ok((tiles, ring, names, pane))
    }

    /// That one goes into this part, and the next part is up.
    unsafe fn assist_pick(&mut self, i: usize) {
        let Some(mut a) = self.assist.take_if(|a| !a.leaves && i < a.tiles.len()) else { return };
        let (tile, (w, h), part) = (&a.tiles[i], a.pane.size(), a.rest.remove(0));
        // It fills the part, and is what's seen as the pane goes.
        let _ = a.pane.all.Children().and_then(|all| {
            all.Remove(&tile.visual)?;
            all.InsertAtTop(&tile.visual)?;
            for (what, to) in [("Offset.X", 0.0), ("Offset.Y", 0.0), ("Scale.X", w / (tile.at.0.right - tile.at.0.left)), ("Scale.Y", h / (tile.at.0.bottom - tile.at.0.top))] {
                a.pane.spring_of(&tile.visual, what, to, 0.0)?;
            }
            a.pane.ring_round(&a.ring, None, 0.0, 0.0)?;
            a.pane.maker.commit()
        });
        if let Some(tiles) = &mut self.tiles {
            tiles.fill(HWND(tile.window as *mut _), part);
        }
        a.placed.push(tile.window);
        a.before = None;
        let (placed, rest) = (a.placed.clone(), std::mem::take(&mut a.rest));
        self.next_part(placed, rest, Some(Box::new(a)));
    }

    /// It's over. `back`: you're in the window that was placed last.
    pub(crate) unsafe fn close_assist(&mut self, back: bool) {
        let Some(a) = self.assist.as_mut().filter(|a| !a.leaves) else { return };
        a.leaves = true;
        let last = a.placed.last().copied();
        SetTimer(Some(self.hwnd), ASSIST_TIMER, a.pane.go(), None);
        if let Some(last) = last.filter(|_| back) {
            dock_view::switch_to(HWND(last as *mut _));
        }
    }

    /// Something else is in front: you went there. (Nothing is, for a moment, while one gives way to another.)
    pub(crate) unsafe fn assist_left(&mut self) {
        let front = GetForegroundWindow();
        if !front.is_invalid() && self.assist.as_ref().is_some_and(|a| a.pane.hwnd != front) {
            self.close_assist(false);
        }
    }

    /// What was on its way out has gone.
    pub(crate) unsafe fn assist_tick(&mut self) {
        let _ = KillTimer(Some(self.hwnd), ASSIST_TIMER);
        let Some(a) = &mut self.assist else { return };
        a.before = None;
        if a.leaves {
            self.assist = None;
            self.in_use();
            self.check_covered();
        }
    }

    unsafe fn assist_on(&mut self, i: usize) {
        let s = self.dpi_scale;
        if let Some(a) = self.assist.as_mut().filter(|a| !a.leaves && a.on != i && i < a.tiles.len()) {
            a.on = i;
            let _ = a.pane.ring_round(&a.ring, Some(a.tiles[i].at.0), 5.0 * s, 11.0 * s).and_then(|_| a.pane.maker.commit());
        }
    }

    fn assist_at(&self, x: f32, y: f32) -> Option<usize> {
        self.assist.as_ref()?.tiles.iter().position(|t| contains(&t.at.0, x, y))
    }

    unsafe fn assist_key(&mut self, key: VIRTUAL_KEY) {
        let Some(a) = self.assist.as_ref().filter(|a| !a.leaves) else { return };
        let (on, n) = (a.on, a.tiles.len());
        let at: Vec<_> = a.tiles.iter().map(|t| t.at).collect();
        let to = match key {
            VK_LEFT => beside(&at, on, -1, 0),
            VK_RIGHT => beside(&at, on, 1, 0),
            VK_UP => beside(&at, on, 0, -1),
            VK_DOWN => beside(&at, on, 0, 1),
            VK_TAB => (on + if GetAsyncKeyState(VK_SHIFT.0 as i32) < 0 { n - 1 } else { 1 }) % n.max(1),
            VK_RETURN | VK_SPACE => return self.assist_pick(on),
            VK_ESCAPE => return self.close_assist(true),
            _ => return,
        };
        self.assist_on(to);
    }
}

extern "system" fn assist_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let (x, y) = window::mouse_pos(lparam);
        let with = |f: &mut dyn FnMut(&mut App)| { window::with_app(f); };
        match msg {
            WM_MOUSEMOVE => with(&mut |app| if let Some(i) = app.assist_at(x, y) { app.assist_on(i) }),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => with(&mut |app| {
                let at = app.assist_at(x, y);
                if let Some(a) = &mut app.assist {
                    a.pressed = at;
                }
            }),
            WM_LBUTTONUP => with(&mut |app| {
                let (at, pressed) = (app.assist_at(x, y), app.assist.as_mut().and_then(|a| a.pressed.take()));
                match at {
                    Some(i) if pressed == at => app.assist_pick(i),
                    None if pressed.is_none() => app.close_assist(true), // beside them all
                    _ => {}
                }
            }),
            WM_KEYDOWN => with(&mut |app| app.assist_key(VIRTUAL_KEY(wparam.0 as u16))),
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
#[path = "tests/assist.rs"]
mod tests;
