//! What a frame is made of, noted down before any of it is drawn: only where that differs from the frame before is it drawn
//! again, and handed to Windows. So a row that lights up costs that row and not the window it's in, and what's drawn anew
//! just to be sure costs next to nothing. Every page is drawn as if it were all of it, each time.
//!
//! Why that gives the same picture: each thing that's drawn has a number (`Op::key`), made of all that its pixels depend on:
//! what it is, its colour, where it is, and what it's cut by. Things that are in both frames, in the same order, are left
//! alone; the boxes around all others are what's drawn again, with everything that reaches into them. Outside of those boxes
//! both frames are the same things in the same order. What it takes:
//! - A box is never too small (`note`), rather a pixel too large.
//! - The same address is the same thing: `LAST` holds on to all that was drawn, so no address is used again meanwhile; and
//!   whatever is changed in place gets a brush of its own (mirror.rs).
//! - Things made anew for each frame would never be the same: outlines and brushes are kept by what they're made of
//!   (`path`, `brush`).
//! - Pixels that somebody else changed are said so (`forget`, `App::spoiled`).

use super::*;
use ground::{Ground, Still};
use std::cell::Cell;
use std::rc::Rc;
use windows::core::Interface;
use windows::Win32::Graphics::DirectWrite::IDWriteTextLayout;
use windows_numerics::Matrix4x4;

/// What it's drawn with, as it was then: the brushes themselves go on to the next thing.
#[derive(Clone)]
enum Ink {
    Plain(D2D1_COLOR_F, f32),
    Of(ID2D1Brush, f32, Matrix3x2),
    /// Drawn at once: as it is.
    Now(ID2D1Brush),
}

enum What {
    Ground(Rc<Ground>),
    /// That part of it, and how much of it is left, of 255.
    Still(Rc<Still>, RECT, u8),
    Box(D2D_RECT_F, Ink),
    BoxLine(D2D_RECT_F, Ink, f32),
    Round(D2D1_ROUNDED_RECT, Ink),
    RoundLine(D2D1_ROUNDED_RECT, Ink, f32, Option<ID2D1StrokeStyle>),
    Oval(D2D1_ELLIPSE, Ink),
    OvalLine(D2D1_ELLIPSE, Ink, f32, Option<ID2D1StrokeStyle>),
    Line([Vector2; 2], Ink, f32),
    Shape(ID2D1Geometry, Ink),
    ShapeLine(ID2D1Geometry, Ink, f32, Option<ID2D1StrokeStyle>),
    Text(Vector2, IDWriteTextLayout, Ink, D2D1_DRAW_TEXT_OPTIONS),
    Picture(ID2D1Bitmap, D2D_RECT_F, f32, D2D1_BITMAP_INTERPOLATION_MODE, Option<D2D_RECT_F>),
    Tilted(ID2D1Bitmap, D2D_RECT_F, f32, D2D1_INTERPOLATION_MODE, D2D_RECT_F, Option<Matrix4x4>),
    Clip(D2D_RECT_F, D2D1_ANTIALIAS_MODE),
    Unclip,
    Layer(Box<Layer>),
    Unlayer,
}

/// `D2D1_LAYER_PARAMETERS`, holding on to its outline. (No brush: none of ours has one.)
struct Layer {
    within: D2D_RECT_F,
    mask: Option<ID2D1Geometry>,
    soft: D2D1_ANTIALIAS_MODE,
    turn: Matrix3x2,
    opacity: f32,
    how: D2D1_LAYER_OPTIONS,
}

struct Op {
    key: u64,
    /// The pixels it can touch.
    within: RECT,
    at: Matrix3x2,
    what: What,
}

/// A number made of others: another one in any place gives another.
#[derive(Clone, Copy)]
pub(crate) struct Key(pub(crate) u64);

impl Key {
    pub(crate) fn new(kind: u64) -> Key {
        Key(0x9E37_79B9_7F4A_7C15).n(kind)
    }

    pub(crate) fn n(self, v: u64) -> Key {
        let k = (self.0 ^ v).wrapping_mul(0xFF51_AFD7_ED55_8CCD);
        Key(k ^ k >> 33)
    }

    pub(crate) fn f(self, all: &[f32]) -> Key {
        all.iter().fold(self, |k, v| k.n(v.to_bits() as u64))
    }

    pub(crate) fn of(self, what: &impl Interface) -> Key {
        self.n(what.as_raw() as u64)
    }

    fn rect(self, r: &D2D_RECT_F) -> Key {
        self.f(&[r.left, r.top, r.right, r.bottom])
    }

    fn turn(self, m: &Matrix3x2) -> Key {
        self.f(&[m.M11, m.M12, m.M21, m.M22, m.M31, m.M32])
    }

    fn ink(self, ink: &Ink) -> Key {
        match ink {
            Ink::Plain(c, o) => self.n(1).f(&[c.r, c.g, c.b, c.a, *o]),
            Ink::Of(b, o, m) => self.n(2).of(b).f(&[*o]).turn(m),
            Ink::Now(b) => self.of(b),
        }
    }

    fn maybe(self, what: &Option<impl Interface>) -> Key {
        what.as_ref().map_or(self.n(0), |w| self.of(w))
    }
}

/// What everything that's drawn now is cut by.
#[derive(Clone, Copy)]
struct Within {
    key: u64,
    seen: RECT,
}

struct Notes {
    ops: Vec<Op>,
    within: Vec<Within>,
    /// The brush all plain colours are drawn with.
    plain: Option<ID2D1SolidColorBrush>,
}

/// What the pages are drawn on: it takes the same calls as Direct2D's.
pub(crate) struct Canvas {
    raw: ID2D1RenderTarget,
    at: Cell<Matrix3x2>,
    /// None: everything is drawn at once.
    notes: Option<RefCell<Notes>>,
}

thread_local! {
    /// What was last drawn on each window of ours.
    static LAST: RefCell<HashMap<isize, Frame>> = RefCell::default();
    static KEPT: RefCell<Kept> = RefCell::default();
}

/// Outlines and brushes, by what they're made of, and when each was last wanted.
#[derive(Default)]
struct Kept {
    paths: HashMap<u64, (ID2D1Geometry, u32)>,
    brushes: HashMap<u64, (ID2D1Brush, u32)>,
    /// How large a line along an outline is.
    lines: HashMap<u64, ((ID2D1Geometry, D2D_RECT_F), u32)>,
    /// The last wanted is at the end.
    grounds: Vec<Rc<Ground>>,
    now: u32,
}

/// So many are kept, and as many as were wanted last.
const MOST: usize = 96;
/// The bar's two, the dock's, the notch's and what's open; and so many pixels in all of them.
const MOST_GROUNDS: usize = 12;
const MOST_PX: usize = 1_300_000;

fn wanted<T: Clone>(all: &mut HashMap<u64, (T, u32)>, now: &mut u32, key: Key) -> Option<T> {
    *now = now.wrapping_add(1);
    let kept = all.get_mut(&key.0)?;
    kept.1 = *now;
    Some(kept.0.clone())
}

fn keep<T: Clone>(all: &mut HashMap<u64, (T, u32)>, now: u32, key: Key, new: &T) {
    if all.len() >= MOST {
        all.retain(|_, kept| now.wrapping_sub(kept.1) < MOST as u32);
    }
    all.insert(key.0, (new.clone(), now));
}

fn with<R>(f: impl FnOnce(&mut Kept) -> R) -> R {
    KEPT.with(|k| f(&mut k.borrow_mut()))
}

/// The outline that's made of what's in `key`; made only if there's none.
pub(crate) fn path<T: Interface>(key: Key, make: impl FnOnce() -> Result<T>) -> Result<T> {
    if let Some(there) = with(|k| wanted(&mut k.paths, &mut k.now, key)) {
        return there.cast();
    }
    let new = make()?;
    let all = new.cast()?;
    with(|k| keep(&mut k.paths, k.now, key, &all));
    Ok(new)
}

/// The same for a brush: as it was made, whatever was drawn with it since.
pub(crate) unsafe fn brush<T: Interface>(key: Key, (opacity, turn): (f32, Matrix3x2), make: impl FnOnce() -> Result<T>) -> Result<T> {
    let all = match with(|k| wanted(&mut k.brushes, &mut k.now, key)) {
        Some(there) => there,
        None => {
            let new: ID2D1Brush = make()?.cast()?;
            with(|k| keep(&mut k.brushes, k.now, key, &new));
            new
        }
    };
    all.SetOpacity(opacity);
    all.SetTransform(&turn);
    all.cast()
}

/// What a panel is made of (ground.rs), by all it's made of. Some hold on to as many pixels as a window has.
pub(crate) fn ground(key: Key, make: impl FnOnce() -> Ground) -> Rc<Ground> {
    if let Some(there) = with(|k| {
        let i = k.grounds.iter().position(|g| g.key == key.0)?;
        let one = k.grounds.remove(i);
        k.grounds.push(one.clone());
        Some(one)
    }) {
        return there;
    }
    let new = Rc::new(make());
    with(|k| {
        while k.grounds.len() >= MOST_GROUNDS || k.grounds.iter().map(|g| g.held()).sum::<usize>() > MOST_PX {
            k.grounds.remove(0);
        }
        k.grounds.push(new.clone());
    });
    new
}

/// Its pixels aren't what was drawn last any more, or it's gone.
pub(crate) fn forget(window: HWND) {
    let was = LAST.with(|l| l.borrow_mut().remove(&(window.0 as isize)));
    drop(was);
}

/// All that's drawn with goes.
pub(crate) fn forget_all() {
    let _ = (LAST.take(), KEPT.take());
}

const EMPTY: RECT = RECT { left: 0, top: 0, right: 0, bottom: 0 };

fn empty(r: &RECT) -> bool {
    r.left >= r.right || r.top >= r.bottom
}

fn both(a: &RECT, b: &RECT) -> RECT {
    let r = RECT { left: a.left.max(b.left), top: a.top.max(b.top), right: a.right.min(b.right), bottom: a.bottom.min(b.bottom) };
    if empty(&r) { EMPTY } else { r }
}

/// The box around both.
pub(crate) fn around(a: &RECT, b: &RECT) -> RECT {
    if empty(a) {
        return *b;
    }
    if empty(b) {
        return *a;
    }
    RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) }
}

/// So much further than a part of a window it's drawn: where Direct2D cuts through an outline its edge comes out softer, and
/// that mustn't be in what's taken of it.
const ROUND: i32 = 4;

fn more(r: &RECT, by: i32) -> RECT {
    RECT { left: r.left - by, top: r.top - by, right: r.right + by, bottom: r.bottom + by }
}

fn area(r: &RECT) -> i64 {
    if empty(r) { 0 } else { (r.right - r.left) as i64 * (r.bottom - r.top) as i64 }
}

/// The pixels a box can touch once it's turned: soft edges reach one further.
fn touched(r: &D2D_RECT_F, m: &Matrix3x2) -> RECT {
    let to = |x: f32, y: f32| (x * m.M11 + y * m.M21 + m.M31, x * m.M12 + y * m.M22 + m.M32);
    let all = [to(r.left, r.top), to(r.right, r.top), to(r.left, r.bottom), to(r.right, r.bottom)];
    let least = |of: fn(&(f32, f32)) -> f32| all.iter().map(of).fold(f32::MAX, f32::min);
    let most = |of: fn(&(f32, f32)) -> f32| all.iter().map(of).fold(f32::MIN, f32::max);
    // (As whole numbers they end at the largest there are.)
    let px = |v: f32| v.clamp(-1e6, 1e6) as i32;
    RECT { left: px(least(|p| p.0).floor()) - 1, top: px(least(|p| p.1).floor()) - 1, right: px(most(|p| p.0).ceil()) + 1, bottom: px(most(|p| p.1).ceil()) + 1 }
}

fn wider(r: &D2D_RECT_F, by: f32) -> D2D_RECT_F {
    rect(r.left.min(r.right) - by, r.top.min(r.bottom) - by, r.left.max(r.right) + by, r.top.max(r.bottom) + by)
}

impl Ink {
    unsafe fn ready(&self, plain: Option<&ID2D1SolidColorBrush>) -> ID2D1Brush {
        match self {
            Ink::Plain(colour, opacity) => {
                let plain = plain.expect("a plain colour was noted with it");
                plain.SetColor(colour);
                plain.SetOpacity(*opacity);
                plain.clone().into()
            }
            Ink::Of(brush, opacity, turn) => {
                brush.SetOpacity(*opacity);
                brush.SetTransform(turn);
                brush.clone()
            }
            Ink::Now(brush) => brush.clone(),
        }
    }
}

impl What {
    /// `at`: how it's turned; `part`: no more than that of the surface is wanted.
    unsafe fn draw(&self, t: &ID2D1RenderTarget, plain: Option<&ID2D1SolidColorBrush>, at: &Matrix3x2, part: Option<&RECT>) {
        match self {
            What::Ground(g) => g.draw(t, plain, at, part),
            What::Still(still, r, much) => {
                let r = part.map_or(*r, |p| both(p, r));
                let mut px = vec![0u32; area(&r) as usize];
                px.chunks_exact_mut((r.right - r.left).max(1) as usize).zip(r.top..).for_each(|(row, y)| still.row(r.left, y, *much, row));
                if let Ok(picture) = gfx::picture(t, px.as_ptr().cast(), (r.right - r.left) as u32, (r.bottom - r.top) as u32) {
                    t.DrawBitmap(&picture, Some(&rect(r.left as f32, r.top as f32, r.right as f32, r.bottom as f32)), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
                }
            }
            What::Box(r, ink) => t.FillRectangle(r, &ink.ready(plain)),
            What::BoxLine(r, ink, w) => t.DrawRectangle(r, &ink.ready(plain), *w, None),
            What::Round(r, ink) => t.FillRoundedRectangle(r, &ink.ready(plain)),
            What::RoundLine(r, ink, w, style) => t.DrawRoundedRectangle(r, &ink.ready(plain), *w, style.as_ref()),
            What::Oval(e, ink) => t.FillEllipse(e, &ink.ready(plain)),
            What::OvalLine(e, ink, w, style) => t.DrawEllipse(e, &ink.ready(plain), *w, style.as_ref()),
            What::Line([a, b], ink, w) => t.DrawLine(*a, *b, &ink.ready(plain), *w, None),
            What::Shape(g, ink) => t.FillGeometry(g, &ink.ready(plain), None),
            What::ShapeLine(g, ink, w, style) => t.DrawGeometry(g, &ink.ready(plain), *w, style.as_ref()),
            What::Text(at, layout, ink, how) => t.DrawTextLayout(*at, layout, &ink.ready(plain), *how),
            What::Picture(b, to, opacity, how, from) => t.DrawBitmap(b, Some(to), *opacity, *how, from.as_ref().map(|r| r as *const _)),
            What::Tilted(b, to, opacity, how, from, eye) => {
                if let Ok(dc) = t.cast::<ID2D1DeviceContext>() {
                    dc.DrawBitmap(b, Some(to), *opacity, *how, Some(from), eye.as_ref().map(|m| m as *const _));
                }
            }
            What::Clip(r, how) => t.PushAxisAlignedClip(r, *how),
            What::Unclip => t.PopAxisAlignedClip(),
            What::Layer(l) => {
                let how = D2D1_LAYER_PARAMETERS { contentBounds: l.within, geometricMask: std::mem::ManuallyDrop::new(l.mask.clone()), maskAntialiasMode: l.soft, maskTransform: l.turn, opacity: l.opacity, opacityBrush: std::mem::ManuallyDrop::new(None), layerOptions: l.how };
                t.PushLayer(&how, None::<&ID2D1Layer>);
                drop(std::mem::ManuallyDrop::into_inner(how.geometricMask));
            }
            What::Unlayer => t.PopLayer(),
        }
    }
}

// None of them is copied to where it's called, or there'd be some hundred of each in the exe.
#[allow(non_snake_case)] // Direct2D's own names
impl Canvas {
    /// All that's drawn on it is drawn at once.
    #[cfg(test)]
    pub(crate) fn at_once(raw: &ID2D1RenderTarget) -> Canvas {
        Canvas { raw: raw.clone(), at: Cell::new(Matrix3x2::identity()), notes: None }
    }

    /// It's only noted, for a surface this large.
    pub(crate) fn noting(raw: &ID2D1RenderTarget, size: (i32, i32)) -> Canvas {
        let all = Within { key: 0, seen: RECT { left: 0, top: 0, right: size.0, bottom: size.1 } };
        Canvas { raw: raw.clone(), at: Cell::new(Matrix3x2::identity()), notes: Some(RefCell::new(Notes { ops: Vec::with_capacity(256), within: vec![all], plain: None })) }
    }

    /// Direct2D's own, to make things with. What's drawn on it goes past the notes.
    pub(crate) fn raw(&self) -> &ID2D1RenderTarget {
        &self.raw
    }

    pub(crate) unsafe fn SetTransform(&self, m: *const Matrix3x2) {
        // SAFETY: a reference at every call.
        self.at.set(*m);
        if self.notes.is_none() {
            self.raw.SetTransform(m);
        }
    }

    pub(crate) fn GetTransform(&self, m: &mut Matrix3x2) {
        *m = self.at.get();
    }

    /// The brush as it is now.
    #[inline(never)]
    unsafe fn ink(&self, brush: &ID2D1Brush) -> Ink {
        let Some(notes) = &self.notes else { return Ink::Now(brush.clone()) };
        let mut notes = notes.borrow_mut();
        let known = notes.plain.as_ref().filter(|p| p.as_raw() == brush.as_raw());
        if let Some(plain) = known {
            return Ink::Plain(plain.GetColor(), plain.GetOpacity());
        }
        if let Ok(plain) = brush.cast::<ID2D1SolidColorBrush>() {
            let ink = Ink::Plain(plain.GetColor(), plain.GetOpacity());
            notes.plain = Some(plain);
            return ink;
        }
        let mut turn = Matrix3x2::identity();
        brush.GetTransform(&mut turn);
        Ink::Of(brush.clone(), brush.GetOpacity(), turn)
    }

    /// Something is drawn: `key` is made of all that's in it, and it's all in the box `local`, before it's turned.
    #[inline(never)]
    unsafe fn put(&self, key: Key, local: &D2D_RECT_F, what: What) {
        let Some(notes) = &self.notes else { return what.draw(&self.raw, None, &self.at.get(), None) };
        let mut notes = notes.borrow_mut();
        let (at, on) = (self.at.get(), *notes.within.last().expect("the surface"));
        let within = both(&touched(local, &at), &on.seen);
        let opens = matches!(what, What::Clip(..) | What::Layer(..));
        if empty(&within) && !opens {
            return; // nobody can see it
        }
        let key = key.turn(&at).n(on.key).0;
        if opens {
            notes.within.push(Within { key, seen: within });
        }
        if !empty(&within) {
            notes.ops.push(Op { key, within, at, what });
        }
    }

    /// The last clip or layer ends.
    #[inline(never)]
    unsafe fn end(&self, what: What) {
        let Some(notes) = &self.notes else { return what.draw(&self.raw, None, &self.at.get(), None) };
        let mut notes = notes.borrow_mut();
        let Some(ended) = (notes.within.len() > 1).then(|| notes.within.pop()).flatten() else { return };
        if !empty(&ended.seen) {
            notes.ops.push(Op { key: Key::new(99).n(ended.key).0, within: ended.seen, at: self.at.get(), what });
        }
    }

    /// A panel, in the box `r`, with nothing on it yet. (`brush` is the one for plain colours.)
    #[inline(never)]
    pub(crate) unsafe fn lay(&self, ground: Rc<Ground>, r: &D2D_RECT_F, brush: &ID2D1Brush) {
        let _ = self.ink(brush);
        let within = if self.notes.is_some() { ground.shape.GetBounds(None).unwrap_or(*r) } else { *r };
        self.put(Key::new(15).n(ground.key), &whole(&within, 0.0), What::Ground(ground));
    }

    /// That part of a still, where it is on it, with so much left of it, of 255, and the rest black. Only where nothing is turned.
    #[inline(never)]
    pub(crate) unsafe fn still(&self, still: &Rc<Still>, r: &RECT, much: u8) {
        let box_ = rect(r.left as f32, r.top as f32, r.right as f32, r.bottom as f32);
        self.put(Key::new(16).n(Rc::as_ptr(still) as u64).rect(&box_).n(much as u64), &box_, What::Still(still.clone(), *r, much));
    }

    #[inline(never)]
    pub(crate) unsafe fn FillRectangle(&self, r: &D2D_RECT_F, brush: &ID2D1Brush) {
        let ink = self.ink(brush);
        self.put(Key::new(1).rect(r).ink(&ink), &wider(r, 0.0), What::Box(*r, ink));
    }

    #[inline(never)]
    pub(crate) unsafe fn DrawRectangle(&self, r: &D2D_RECT_F, brush: &ID2D1Brush, w: f32, _: Option<&ID2D1StrokeStyle>) {
        let ink = self.ink(brush);
        self.put(Key::new(2).rect(r).f(&[w]).ink(&ink), &wider(r, w), What::BoxLine(*r, ink, w));
    }

    #[inline(never)]
    pub(crate) unsafe fn FillRoundedRectangle(&self, r: &D2D1_ROUNDED_RECT, brush: &ID2D1Brush) {
        let ink = self.ink(brush);
        self.put(Key::new(3).rect(&r.rect).f(&[r.radiusX, r.radiusY]).ink(&ink), &wider(&r.rect, 0.0), What::Round(*r, ink));
    }

    #[inline(never)]
    pub(crate) unsafe fn DrawRoundedRectangle(&self, r: &D2D1_ROUNDED_RECT, brush: &ID2D1Brush, w: f32, style: Option<&ID2D1StrokeStyle>) {
        let (ink, style) = (self.ink(brush), style.cloned());
        self.put(Key::new(4).rect(&r.rect).f(&[r.radiusX, r.radiusY, w]).maybe(&style).ink(&ink), &wider(&r.rect, w), What::RoundLine(*r, ink, w, style));
    }

    #[inline(never)]
    pub(crate) unsafe fn FillEllipse(&self, e: &D2D1_ELLIPSE, brush: &ID2D1Brush) {
        let ink = self.ink(brush);
        self.put(Key::new(5).f(&[e.point.X, e.point.Y, e.radiusX, e.radiusY]).ink(&ink), &round_it(e, 0.0), What::Oval(*e, ink));
    }

    #[inline(never)]
    pub(crate) unsafe fn DrawEllipse(&self, e: &D2D1_ELLIPSE, brush: &ID2D1Brush, w: f32, style: Option<&ID2D1StrokeStyle>) {
        let (ink, style) = (self.ink(brush), style.cloned());
        self.put(Key::new(6).f(&[e.point.X, e.point.Y, e.radiusX, e.radiusY, w]).maybe(&style).ink(&ink), &round_it(e, w), What::OvalLine(*e, ink, w, style));
    }

    #[inline(never)]
    pub(crate) unsafe fn DrawLine(&self, a: Vector2, b: Vector2, brush: &ID2D1Brush, w: f32, _: Option<&ID2D1StrokeStyle>) {
        let ink = self.ink(brush);
        self.put(Key::new(7).f(&[a.X, a.Y, b.X, b.Y, w]).ink(&ink), &wider(&rect(a.X, a.Y, b.X, b.Y), w), What::Line([a, b], ink, w));
    }

    #[inline(never)]
    pub(crate) unsafe fn FillGeometry(&self, g: &ID2D1Geometry, brush: &ID2D1Brush, _: Option<&ID2D1Brush>) {
        let ink = self.ink(brush);
        let within = if self.notes.is_some() { g.GetBounds(None).unwrap_or(EVERYWHERE) } else { EVERYWHERE };
        self.put(Key::new(8).of(g).ink(&ink), &whole(&within, 0.0), What::Shape(g.clone(), ink));
    }

    #[inline(never)]
    pub(crate) unsafe fn DrawGeometry(&self, g: &ID2D1Geometry, brush: &ID2D1Brush, w: f32, style: Option<&ID2D1StrokeStyle>) {
        let (ink, style) = (self.ink(brush), style.cloned());
        let within = if self.notes.is_some() { line_box(g, w, style.as_ref()) } else { EVERYWHERE };
        self.put(Key::new(9).of(g).f(&[w]).maybe(&style).ink(&ink), &whole(&within, 1.0), What::ShapeLine(g.clone(), ink, w, style));
    }

    #[inline(never)]
    pub(crate) unsafe fn DrawTextLayout(&self, at: Vector2, layout: &IDWriteTextLayout, brush: &ID2D1Brush, how: D2D1_DRAW_TEXT_OPTIONS) {
        let ink = self.ink(brush);
        let mut within = EVERYWHERE;
        if self.notes.is_some() {
            if how.contains(D2D1_DRAW_TEXT_OPTIONS_CLIP) {
                within = rect(at.X, at.Y, at.X + layout.GetMaxWidth(), at.Y + layout.GetMaxHeight());
            } else if let Ok(o) = layout.GetOverhangMetrics() {
                // How far its ink goes past the box it was laid out in, on each side; less than nothing if it's further in.
                within = rect(at.X - o.left, at.Y - o.top, at.X + layout.GetMaxWidth() + o.right, at.Y + layout.GetMaxHeight() + o.bottom);
            }
        }
        self.put(Key::new(10).of(layout).f(&[at.X, at.Y]).n(how.0 as u64).ink(&ink), &wider(&within, 1.0), What::Text(at, layout.clone(), ink, how));
    }

    #[inline(never)]
    pub(crate) unsafe fn DrawBitmap(&self, b: &ID2D1Bitmap, to: &D2D_RECT_F, opacity: f32, how: D2D1_BITMAP_INTERPOLATION_MODE, from: Option<&D2D_RECT_F>) {
        let key = Key::new(11).of(b).rect(to).f(&[opacity]).n(how.0 as u64);
        self.put(from.map_or(key, |r| key.rect(r)), &wider(to, 0.0), What::Picture(b.clone(), *to, opacity, how, from.copied()));
    }

    /// The same, seen from a side.
    #[inline(never)]
    pub(crate) unsafe fn tilted(&self, b: &ID2D1Bitmap, to: &D2D_RECT_F, opacity: f32, how: D2D1_INTERPOLATION_MODE, from: &D2D_RECT_F, eye: Option<&Matrix4x4>) {
        let key = Key::new(12).of(b).rect(to).f(&[opacity]).n(how.0 as u64).rect(from);
        let Some(m) = eye else { return self.put(key, &wider(to, 0.0), What::Tilted(b.clone(), *to, opacity, how, *from, None)) };
        let key = key.f(&[m.M11, m.M12, m.M13, m.M14, m.M21, m.M22, m.M23, m.M24, m.M31, m.M32, m.M33, m.M34, m.M41, m.M42, m.M43, m.M44]);
        // Where its corners come to be; none may be behind the eye.
        let corners = [(to.left, to.top), (to.right, to.top), (to.left, to.bottom), (to.right, to.bottom)].map(|(x, y)| {
            let w = x * m.M14 + y * m.M24 + m.M44;
            (w > 0.01).then(|| ((x * m.M11 + y * m.M21 + m.M41) / w, (x * m.M12 + y * m.M22 + m.M42) / w))
        });
        let within = corners.iter().try_fold(None, |r: Option<D2D_RECT_F>, c| {
            let (x, y) = (*c)?;
            Some(Some(r.map_or(rect(x, y, x, y), |r| rect(r.left.min(x), r.top.min(y), r.right.max(x), r.bottom.max(y)))))
        });
        self.put(key, &wider(&within.flatten().unwrap_or(EVERYWHERE), 1.0), What::Tilted(b.clone(), *to, opacity, how, *from, Some(*m)));
    }

    #[inline(never)]
    pub(crate) unsafe fn PushAxisAlignedClip(&self, r: &D2D_RECT_F, how: D2D1_ANTIALIAS_MODE) {
        self.put(Key::new(13).rect(r).n(how.0 as u64), &wider(r, 0.0), What::Clip(*r, how));
    }

    pub(crate) unsafe fn PopAxisAlignedClip(&self) {
        self.end(What::Unclip);
    }

    #[inline(never)]
    pub(crate) unsafe fn PushLayer(&self, l: &D2D1_LAYER_PARAMETERS, _: Option<&ID2D1Layer>) {
        let layer = Layer { within: l.contentBounds, mask: (*l.geometricMask).clone(), soft: l.maskAntialiasMode, turn: l.maskTransform, opacity: l.opacity, how: l.layerOptions };
        let key = Key::new(14).rect(&layer.within).maybe(&layer.mask).n(layer.soft.0 as u64).turn(&layer.turn).f(&[layer.opacity]).n(layer.how.0 as u64);
        self.put(key, &whole(&layer.within, 1.0), What::Layer(Box::new(layer)));
    }

    pub(crate) unsafe fn PopLayer(&self) {
        self.end(What::Unlayer);
    }
}

/// For tests that time what's drawn at once.
#[cfg(test)]
#[allow(non_snake_case)]
impl Canvas {
    pub(crate) unsafe fn BeginDraw(&self) {
        self.raw.BeginDraw();
    }

    pub(crate) unsafe fn Clear(&self, colour: Option<*const D2D1_COLOR_F>) {
        self.raw.Clear(colour);
    }

    pub(crate) unsafe fn EndDraw(&self, a: Option<*mut u64>, b: Option<*mut u64>) -> Result<()> {
        self.raw.EndDraw(a, b)
    }
}

/// The box around a line along that outline. (Of the outline alone `GetBounds` leaves out what isn't closed.) It takes a while to
/// work out, so it's kept, with the outline.
unsafe fn line_box(g: &ID2D1Geometry, w: f32, style: Option<&ID2D1StrokeStyle>) -> D2D_RECT_F {
    let key = Key::new(70).of(g).f(&[w]);
    if let Some(there) = with(|k| wanted(&mut k.lines, &mut k.now, key)) {
        return there.1;
    }
    const EXACT: f32 = 0.25;
    let within = g.GetWidenedBounds(w, style, None, EXACT).unwrap_or(EVERYWHERE);
    with(|k| keep(&mut k.lines, k.now, key, &(g.clone(), within)));
    within
}

const EVERYWHERE: D2D_RECT_F = D2D_RECT_F { left: -1e6, top: -1e6, right: 1e6, bottom: 1e6 };

fn round_it(e: &D2D1_ELLIPSE, more: f32) -> D2D_RECT_F {
    let (x, y) = (e.radiusX.abs() + more, e.radiusY.abs() + more);
    rect(e.point.X - x, e.point.Y - y, e.point.X + x, e.point.Y + y)
}

/// A box Direct2D gave: with nothing in it, it's turned inside out; and it may have no end.
fn whole(r: &D2D_RECT_F, by: f32) -> D2D_RECT_F {
    if r.left > r.right || r.top > r.bottom {
        return D2D_RECT_F::default();
    }
    wider(r, by)
}

/// A frame that's all noted.
pub(crate) struct Frame {
    ops: Vec<Op>,
    plain: Option<ID2D1SolidColorBrush>,
    size: RECT,
}

/// The things that aren't in both frames, in the same order: the pixels they can touch.
fn differ(was: &[Op], now: &[Op]) -> Vec<RECT> {
    let begin = was.iter().zip(now).take_while(|(a, b)| a.key == b.key).count();
    let (was, now) = (&was[begin..], &now[begin..]);
    let end = was.iter().rev().zip(now.iter().rev()).take_while(|(a, b)| a.key == b.key).count();
    let (was, now) = (&was[..was.len() - end], &now[..now.len() - end]);
    let mut out = Vec::new();
    // As many as can be matched, in order. With very many it's a guess that's no worse than drawing too much.
    const FAR: usize = 90_000;
    if was.len() * now.len() <= FAR {
        let wide = now.len() + 1;
        let mut best = vec![0u16; (was.len() + 1) * wide];
        for i in (0..was.len()).rev() {
            for j in (0..now.len()).rev() {
                best[i * wide + j] = if was[i].key == now[j].key { best[(i + 1) * wide + j + 1] + 1 } else { best[(i + 1) * wide + j].max(best[i * wide + j + 1]) };
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < was.len() && j < now.len() {
            if was[i].key == now[j].key {
                (i, j) = (i + 1, j + 1);
            } else if best[(i + 1) * wide + j] >= best[i * wide + j + 1] {
                out.push(was[i].within);
                i += 1;
            } else {
                out.push(now[j].within);
                j += 1;
            }
        }
        out.extend(was[i..].iter().chain(&now[j..]).map(|o| o.within));
    } else {
        out.extend(was.iter().chain(now).map(|o| o.within));
    }
    out
}

/// As few boxes as makes sense, none of them over another, nor what's drawn around them: each is drawn by itself.
fn few(all: impl IntoIterator<Item = RECT>, size: &RECT) -> Vec<RECT> {
    const MOST: usize = 4;
    /// Two are one if that adds no more than so many pixels: a box more costs about as much.
    const WORTH: i64 = 12_000;
    let mut out: Vec<RECT> = Vec::new();
    for new in all {
        let mut new = both(&new, size);
        if empty(&new) || out.iter().any(|r| both(r, &new) == new) {
            continue;
        }
        // It may take in others, and with them reach the next.
        while let Some(i) = out.iter().position(|r| !empty(&both(&more(r, 2 * ROUND), &new)) || area(&around(r, &new)) <= area(r) + area(&new) + WORTH) {
            new = around(&out.swap_remove(i), &new);
        }
        out.push(new);
        if out.len() > MOST {
            // The two that lose least by it.
            let pairs = (0..out.len()).flat_map(|i| (0..i).map(move |j| (i, j)));
            let (i, j) = pairs.min_by_key(|(i, j)| area(&around(&out[*i], &out[*j])) - area(&out[*i]) - area(&out[*j])).expect("there are some");
            let one = around(&out[i], &out[j]);
            out.swap_remove(i); // the later one first
            out.swap_remove(j);
            out = few(out.into_iter().chain([one]), size);
        }
    }
    out
}

impl Canvas {
    /// All of it is noted: what's to be drawn of it?
    pub(crate) fn done(self) -> Frame {
        let notes = self.notes.expect("only what's noted is a frame").into_inner();
        Frame { ops: notes.ops, plain: notes.plain, size: notes.within[0].seen }
    }
}

impl Frame {
    /// Where it differs from what was drawn last on that window, and wherever `spoiled` says so. All of it if nothing was.
    pub(crate) fn changes(&self, window: HWND, spoiled: &[RECT]) -> Vec<RECT> {
        let found = LAST.with(|l| l.borrow().get(&(window.0 as isize)).map(|was| differ(&was.ops, &self.ops)));
        let Some(found) = found else { return vec![self.size] };
        let out = few(found.into_iter().chain(spoiled.iter().copied()), &self.size);
        // Nearly all of it: then it's all of it, in one go.
        if out.iter().map(area).sum::<i64>() * 10 > area(&self.size) * 8 { vec![self.size] } else { out }
    }

    /// Draw these parts of it into a window's pixels, `wide` in a row, and remember it as what's there. On an error nothing is
    /// known of them.
    pub(crate) unsafe fn draw(self, window: HWND, target: &ID2D1DeviceContext, to: (*mut u32, i32), parts: &[RECT]) -> Result<()> {
        forget(window);
        if !parts.is_empty() {
            self.draw_to(target, to, parts, true)?;
        }
        LAST.with(|l| l.borrow_mut().insert(window.0 as isize, self));
        Ok(())
    }

    /// The panel that all else is on, if it can be laid under that by hand.
    fn panel(&self) -> Option<Panel<'_>> {
        let i = self.ops.iter().position(|o| matches!(o.what, What::Ground(_)))?;
        let (What::Ground(ground), at) = (&self.ops[i].what, self.ops[i].at) else { return None };
        // What's on it is in a layer of its own, cut to the same shape, right after it.
        let on = self.ops.get(i + 1)?;
        let What::Layer(l) = &on.what else { return None };
        if l.mask.as_ref()?.as_raw() != ground.shape.as_raw() || l.opacity != 1.0 || l.turn * on.at != at {
            return None;
        }
        let mut deep = 0;
        let end = i + 1 + self.ops[i + 1..].iter().position(|o| {
            deep += match o.what { What::Clip(..) | What::Layer(..) => 1, What::Unclip | What::Unlayer => -1, _ => 0 };
            deep == 0
        })?;
        let (x, y) = ground::moved(&at)?;
        let r = ground.within.inside();
        let inside = both(&both(&RECT { left: r.left + x, top: r.top + y, right: r.right + x, bottom: r.bottom + y }, &on.within), &self.size);
        // Else its corners would be in each other's way.
        let least = LEAST + 2 * ground.within.deep()[0].max(ground.within.deep()[1]);
        (inside.right - inside.left > least && inside.bottom - inside.top > least).then_some(Panel { ground, moved: (x, y), inside, from: i + 2, end })
    }

    /// The stills it begins with, if the first is all of it.
    fn stills(&self) -> &[Op] {
        let n = self.ops.iter().take_while(|o| matches!(o.what, What::Still(..)) && o.at == Matrix3x2::identity()).count();
        if n > 0 && matches!(&self.ops[0].what, What::Still(_, r, _) if *r == self.size) { &self.ops[..n] } else { &[] }
    }

    /// `by_hand`: what's on a panel is laid over it here, and not by Direct2D.
    unsafe fn draw_to(&self, target: &ID2D1DeviceContext, to: (*mut u32, i32), parts: &[RECT], by_hand: bool) -> Result<()> {
        // As the pages left it: some set only its colour, or only how solid it is.
        let was = self.plain.as_ref().map(|p| (p.GetColor(), p.GetOpacity()));
        // What's on the panel; its corners; and what's around it between those. In turns, as what's drawn around each would be
        // in the way of the next.
        let (mut on, mut corners, mut around) = (Vec::new(), Vec::new(), Vec::new());
        let panel = self.panel().filter(|_| by_hand);
        // Stills under everything else, the first as large as the window: they're put there as they are, and only what's on them is
        // drawn, with what there is of them under it.
        let stills = if by_hand { self.stills() } else { &[] };
        let _ = GdiFlush(); // GDI may still be reading what's written to
        // SAFETY: all parts are on the window, `to` has its pixels.
        let line = |part: &RECT, y: i32| std::slice::from_raw_parts_mut(to.0.add((y * to.1 + part.left) as usize), (part.right - part.left) as usize);
        for part in parts {
            if !stills.is_empty() {
                for (still, r, much) in stills.iter().filter_map(|o| if let What::Still(s, r, much) = &o.what { Some((s, both(r, part), *much)) } else { None }) {
                    (r.top..r.bottom).for_each(|y| still.row(r.left, y, much, line(&r, y)));
                }
                corners.extend(few(self.ops[stills.len()..].iter().map(|o| both(&o.within, part)), &self.size));
                continue;
            }
            let clear = panel.as_ref().filter(|p| self.ops[..p.from - 2].iter().chain(&self.ops[p.end + 1..]).all(|o| empty(&both(&o.within, &more(part, ROUND)))));
            let mid = clear.map_or(EMPTY, |p| both(part, &p.inside));
            let Some(p) = clear.filter(|_| !empty(&mid)) else {
                corners.push(*part);
                continue;
            };
            on.push(mid);
            let i = &p.inside;
            let [above, below] = p.ground.within.deep();
            let (left, right) = (RECT { right: i.left + above.max(below), ..*part }, RECT { left: i.right - above.max(below), ..*part });
            let (top, bottom) = (RECT { bottom: i.top + above, ..*part }, RECT { top: i.bottom - below, ..*part });
            corners.extend([both(&left, &top), both(&right, &top), both(&left, &bottom), both(&right, &bottom)].iter().map(|r| both(r, part)).filter(|r| !empty(r)));
            let (across, down) = (RECT { left: left.right, right: right.left, ..*part }, RECT { top: top.bottom, bottom: bottom.top, ..*part });
            around.extend([both(&across, &RECT { bottom: i.top, ..*part }), both(&across, &RECT { top: i.bottom, ..*part }), both(&down, &RECT { right: i.left, ..*part }), both(&down, &RECT { left: i.right, ..*part })].iter().map(|r| both(r, part)).filter(|r| !empty(r)));
        }
        let panel = panel.filter(|_| !on.is_empty());
        let within = panel.as_ref().map_or(0..0, |p| p.from..p.end);
        let turns: [(&[RECT], &[Op]); 3] = [(&on, &self.ops[within]), (&corners, &self.ops), (&around, &self.ops)];
        // The pixels of a row of `on` that the panel covers for sure: where they begin in it, and how many.
        let covered = |p: &Panel, part: &RECT, y: i32| {
            let by = p.ground.within.inset(y - p.moved.1);
            let (left, right) = ((p.inside.left + by).max(part.left), (p.inside.right - by).min(part.right));
            (left < right).then(|| ((left - part.left) as usize, (right - left) as usize))
        };
        if turns.iter().all(|t| t.0.is_empty()) {
            return Ok(());
        }
        frame::onto(target, (self.size.right, self.size.bottom), &turns.map(|t| t.0), |i, t| self.draw_parts(t, turns[i].0, turns[i].1), || {
            let Some(p) = &panel else { return };
            p.ground.wanted(on.iter().map(area).sum());
            for (part, y) in on.iter().flat_map(|part| (part.top..part.bottom).map(move |y| (part, y))) {
                let Some((from, n)) = covered(p, part, y) else { continue };
                let (x, y0) = (part.left + from as i32 - p.moved.0, y - p.moved.1);
                if p.ground.kept(x, y0, n).is_none() {
                    p.ground.put_together(x, y0, &mut line(part, y)[from..from + n]);
                }
            }
        }, |turn, i, y, px| {
            let (part, to) = (&turns[turn].0[i], line(&turns[turn].0[i], y));
            let Some(p) = panel.as_ref().filter(|_| turn == 0) else { return to.copy_from_slice(px) };
            let Some((from, n)) = covered(p, part, y) else { return };
            let (to, px) = (&mut to[from..from + n], &px[from..from + n]);
            match p.ground.kept(part.left + from as i32 - p.moved.0, y - p.moved.1, n) {
                Some(ground) => ground::over_into(to, ground, px),
                None => ground::over(to, px),
            }
        })?;
        if let (Some(plain), Some((colour, opacity))) = (&self.plain, was) {
            plain.SetColor(&colour);
            plain.SetOpacity(opacity);
        }
        Ok(())
    }

    /// Draw `ops` on each of these parts, from empty.
    unsafe fn draw_parts(&self, t: &ID2D1RenderTarget, parts: &[RECT], ops: &[Op]) {
        for part in parts {
            t.SetTransform(&Matrix3x2::identity());
            let all = *part == self.size;
            let part = both(&more(part, ROUND), &self.size);
            if !all {
                t.PushAxisAlignedClip(&rect(part.left as f32, part.top as f32, part.right as f32, part.bottom as f32), D2D1_ANTIALIAS_MODE_ALIASED);
            }
            t.Clear(Some(&D2D1_COLOR_F::default()));
            let mut at = Matrix3x2::identity();
            for op in ops.iter().filter(|op| all || !empty(&both(&op.within, &part))) {
                if op.at != at {
                    at = op.at;
                    t.SetTransform(&at);
                }
                op.what.draw(t, self.plain.as_ref(), &at, Some(&part));
            }
            if !all {
                t.PopAxisAlignedClip();
            }
        }
    }
}

/// The panel everything else is on.
struct Panel<'a> {
    ground: &'a Ground,
    /// Where it is on the surface.
    moved: (i32, i32),
    /// Its box there, without the edges.
    inside: RECT,
    /// What's on it: these ones.
    from: usize,
    end: usize,
}

/// One that has no more than this between its corners, px, is drawn like everything else.
const LEAST: i32 = 32;

/// In debug builds (and in tests that ask for it): is what was drawn, in parts and laid over by hand, what Direct2D would
/// have made of all of it?
#[cfg(any(test, debug_assertions))]
pub(crate) mod check {
    use super::*;

    thread_local! {
        pub(crate) static ON: Cell<bool> = const { Cell::new(!cfg!(test)) };
    }

    /// `px` are the pixels of a window, `w` x `h`; `then` does what else is done to them once they're drawn.
    pub(crate) unsafe fn compare(window: HWND, target: &ID2D1DeviceContext, parts: &[RECT], (w, h): (i32, i32), px: *mut u32, then: impl FnOnce(&mut [u32])) {
        if !ON.get() {
            return;
        }
        let now = std::slice::from_raw_parts_mut(px, (w * h) as usize);
        let some = now.to_vec();
        LAST.with(|l| {
            let l = l.borrow();
            let frame = l.get(&(window.0 as isize)).expect("just drawn");
            frame.draw_to(target, (px, w), &[frame.size], false).expect("drawn before");
        });
        then(now);
        let wrong: Vec<usize> = (0..some.len()).filter(|i| some[*i] != now[*i]).collect();
        if let (Some(first), Some(last)) = (wrong.first(), wrong.last()) {
            let mut class = [0u16; 40];
            let n = GetClassNameW(window, &mut class) as usize;
            let at = |i: usize| (i as i32 % w, i as i32 / w);
            panic!("{}: {} pixels are others, from {:?} to {:?}, the first {:08x} instead of {:08x}; drawn {parts:?}", String::from_utf16_lossy(&class[..n]), wrong.len(), at(*first), at(*last), some[*first], now[*first]);
        }
    }
}

#[cfg(test)]
#[path = "tests/canvas.rs"]
mod tests;
