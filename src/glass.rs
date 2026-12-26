//! What the new look's black shapes are made of (Settings > Appearance > Material). Black needs
//! nothing. For Acrylic the black is only a tint, and right behind each of our windows is a pane: a
//! window that lets clicks through, cut to the same shapes, in which Windows' own window manager
//! shows what's really behind, blurred (behind.rs). Where it doesn't, all is black.

use super::*;
use behind::{Maker, View};
use shadow::Outline;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use windows::core::{implement, Interface, Ref};
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows_numerics::Vector3;
use windows::Win32::System::WinRT::Graphics::Direct2D::{IGeometrySource2DInterop, IGeometrySource2DInterop_Impl};
use windows::UI::Composition::CompositionPath;
/// The choices, as Settings names them.
pub(crate) const MATERIALS: [&str; 2] = ["Black", "Acrylic"];

static MATERIAL: AtomicU8 = AtomicU8::new(0);

/// How much of what's behind it lets through, %.
static CLEAR: AtomicU8 = AtomicU8::new(50);

/// Is there anything behind the black?
pub(crate) fn on() -> bool {
    MATERIAL.load(Relaxed) != 0 && !behind::blind()
}

/// Settings > Appearance > Transparency.
pub(crate) fn set_clear(percent: u32) {
    CLEAR.store(percent.min(settings::CLEAR_MAX) as u8, Relaxed);
}

/// How solid the black is that a window draws. On glass it's the pane that has it, or a bright
/// wallpaper would shine through at the edge: two soft edges over each other let more through
/// there than further in. What's left is too faint to see, but the pointer finds it.
pub(crate) fn tint() -> f32 {
    if on() { 1.0 / 255.0 } else { 1.0 }
}

/// How solid it is in all; `large`: for a window full of words.
fn shade(large: bool) -> f32 {
    if !on() {
        return 1.0;
    }
    (1.0 - CLEAR.load(Relaxed) as f32 / 100.0 + if large { 0.1 } else { 0.0 }).min(1.0)
}

/// How solid colours are that lie over it: they let less through than the black alone.
pub(crate) fn colour_over() -> f32 {
    if on() { 1.0 - CLEAR.load(Relaxed) as f32 / 100.0 * 0.8 } else { 1.0 }
}

/// Follow the setting (`kind`: index into MATERIALS).
pub(crate) fn choose(kind: usize) {
    MATERIAL.store(kind as u8, Relaxed);
}

/// A shape's outline as numbers, to know how far from its edge a pixel is.
#[derive(Clone, Copy)]
pub(crate) struct Cut {
    pub(crate) outline: Outline,
    /// It stands on the bottom of a sheet this tall instead of hanging from the top.
    pub(crate) up: Option<f32>,
    /// It ends where it hangs from: what's beyond is the dock, with glass of its own, or the taskbar.
    pub(crate) ends: bool,
}

/// A shape drawn on one of our windows, for the pane behind it.
#[derive(Clone)]
pub(crate) struct Shape {
    pub(crate) cut: Cut,
    /// Tells one outline from another: it's cut again only when this changes.
    pub(crate) key: [f32; 7],
    pub(crate) at: Matrix3x2,
    /// How much black there is over what's behind it.
    shade: f32,
    /// It lies over other things: a panel, which has a shadow (shadow.rs).
    pub(crate) casts: bool,
}

thread_local! {
    static PANES: RefCell<Panes> = RefCell::new(Panes::default());
    /// What was drawn on the sheet being drawn.
    static DRAWN: RefCell<Vec<Shape>> = const { RefCell::new(Vec::new()) };
    static GROWING: RefCell<Growing> = RefCell::default();
}

/// A black shape was drawn on `t`, as solid as `tint()`.
pub(crate) unsafe fn drawn(t: &ID2D1RenderTarget, cut: Cut, key: [f32; 7], large: bool) {
    let mut at = Matrix3x2::identity();
    t.GetTransform(&mut at);
    DRAWN.with(|d| d.borrow_mut().push(Shape { cut, key, at, shade: shade(large), casts: large }));
}

/// All of them since the last time.
pub(crate) fn take() -> Vec<Shape> {
    DRAWN.with(|d| std::mem::take(&mut *d.borrow_mut()))
}

struct Pane {
    hwnd: HWND,
    view: View,
    /// Where its window was last, and where the pane itself is. That only ever gets larger: moved and
    /// cut in two steps, it would be somewhere else for a moment in between.
    place: RECT,
    frame: RECT,
    /// What it was last cut to, and how solid.
    shapes: Vec<Shape>,
    alpha: f32,
    shown: Option<Showing>,
}

/// What a pane shows: cut to what, how solid and how black.
type Showing = (Vec<([f32; 7], [f32; 6])>, u32, u32);

impl Drop for Pane {
    fn drop(&mut self) {
        // SAFETY: our own window, not used again.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[derive(Default)]
struct Panes {
    /// There while there are panes, and what their outlines are drawn with.
    maker: Option<(Maker, ID2D1Factory)>,
    /// By the window each is behind.
    all: HashMap<isize, Pane>,
    /// What was drawn last on each window, whatever it's made of; for `Still`.
    cuts: HashMap<isize, Vec<Shape>>,
    stills: Stills,
}

/// While the look changes: each window as it was, right over it. A new material isn't there at
/// once, nor on every window at the same time, and until then there'd be nothing behind them.
#[derive(Default)]
struct Stills {
    all: Vec<Still>,
    since: Option<Instant>,
    /// How far they're gone, to 100, once all that's new is there.
    gone: Option<Spring>,
}

struct Still {
    hwnd: HWND,
    over: HWND,
    place: RECT,
    dc: HDC,
    bitmap: HBITMAP,
}

impl Drop for Still {
    fn drop(&mut self) {
        // SAFETY: our own window and bitmap, not used again.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

/// The compositor needs a frame or two to show what it was told.
const SETTLED: Duration = Duration::from_millis(60);
/// Panes that don't come aren't waited for any longer.
const PATIENCE: Duration = Duration::from_millis(900);

impl Still {
    /// `window` as it is on the screen now, only as far as our shapes on it go.
    unsafe fn of(window: HWND, shapes: &[Shape]) -> Option<Still> {
        let mut r = RECT::default();
        GetWindowRect(window, &mut r).ok()?;
        // No more than the box around them.
        let within = rect(0.0, 0.0, (r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let b = shapes.iter().map(|s| s.bounds(&within)).reduce(|a, b| (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3)))?;
        let (w, h) = (b.2 - b.0, b.3 - b.1);
        if w <= 0 || h <= 0 {
            return None;
        }
        let at = (r.left + b.0, r.top + b.1);
        let mut px = desk::part_of_screen(at.0, at.1, w, h)?;
        for (i, p) in px.iter_mut().enumerate() {
            let (x, y) = ((b.0 + i as i32 % w) as f32 + 0.5, (b.1 + i as i32 / w) as f32 + 0.5);
            let much = shapes.iter().map(|s| (0.5 - s.distance(x, y)).clamp(0.0, 1.0)).fold(0.0, f32::max);
            let part = |shift: u32| (((*p >> shift & 0xFF) as f32 * much + 0.5) as u32) << shift;
            *p = ((255.0 * much + 0.5) as u32) << 24 | part(16) | part(8) | part(0);
        }
        let (dc, info) = (CreateCompatibleDC(None), BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() });
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        SelectObject(dc, bitmap.into());
        // SAFETY: the bitmap made above, this large.
        std::ptr::copy_nonoverlapping(px.as_ptr(), bits.cast(), px.len());
        let top = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32) & WS_EX_TOPMOST;
        let hwnd = window_of_glass(top).ok()?;
        let still = Still { hwnd, over: window, place: r, dc, bitmap };
        let (to, size) = (POINT { x: at.0, y: at.1 }, SIZE { cx: w, cy: h });
        still.put(Some((&to, &size)), 1.0).ok()?;
        // Right over its window, and under what's over that.
        let above = GetWindow(window, GW_HWNDPREV).ok().filter(|a| !a.is_invalid()).unwrap_or(if top.0 != 0 { HWND_TOPMOST } else { HWND_TOP });
        let _ = SetWindowPos(hwnd, Some(above), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW);
        Some(still)
    }

    unsafe fn put(&self, at: Option<(&POINT, &SIZE)>, alpha: f32) -> Result<()> {
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        let from = POINT::default();
        UpdateLayeredWindow(self.hwnd, None, at.map(|a| a.0 as *const _), at.map(|a| a.1 as *const _), at.map(|_| self.dc), at.map(|_| &raw const from), COLORREF(0), Some(&blend), ULW_ALPHA)
    }

    /// Its window is where it was, and there.
    unsafe fn holds(&self) -> bool {
        let mut r = RECT::default();
        IsWindowVisible(self.over).as_bool() && GetWindowRect(self.over, &mut r).is_ok() && (r.left, r.top) == (self.place.left, self.place.top)
    }
}

/// The look is about to change: everything of ours stays as it is on the screen until the new one
/// is ready on all of it (`step`).
pub(crate) unsafe fn hold_still() {
    PANES.with(|p| {
        let Ok(mut p) = p.try_borrow_mut() else { return };
        // Changed again before it was through: what's on the screen now is a mixture, and stays that.
        let all = p.cuts.iter().filter(|(w, _)| IsWindowVisible(HWND(**w as *mut _)).as_bool()).filter_map(|(w, shapes)| Still::of(HWND(*w as *mut _), shapes)).collect();
        p.stills = Stills { all, since: Some(Instant::now()), gone: None };
    });
}

/// They're there.
pub(crate) fn holding() -> bool {
    PANES.with(|p| p.try_borrow().is_ok_and(|p| p.stills.since.is_some()))
}

/// One step of that. True while there's something to do.
pub(crate) unsafe fn step(dt: f32) -> bool {
    PANES.with(|p| {
        let Ok(mut p) = p.try_borrow_mut() else { return false };
        let p = &mut *p;
        let mut left = false;
        if let Some((maker, _)) = &p.maker {
            for pane in p.all.values_mut() {
                left |= pane.view.tidy(maker);
            }
        }
        let Some(since) = p.stills.since else { return left };
        p.stills.all.retain(|s| s.holds());
        let there = !on() || p.cuts.iter().all(|(w, shapes)| shapes.is_empty() || !IsWindowVisible(HWND(*w as *mut _)).as_bool() || p.all.contains_key(w));
        if p.stills.gone.is_none() && (there && since.elapsed() > SETTLED || since.elapsed() > PATIENCE) {
            let mut way = Spring::new(0.0);
            way.set_target(100.0, spring::MOVE);
            p.stills.gone = Some(way);
        }
        if let Some(way) = &mut p.stills.gone {
            way.step(dt);
            let (left, over) = (1.0 - way.value / 100.0, way.is_settled());
            for still in &p.stills.all {
                let _ = still.put(None, left);
            }
            if over {
                p.stills = Stills::default();
            }
        }
        if p.stills.all.is_empty() {
            p.stills = Stills::default();
        }
        left || p.stills.since.is_some()
    })
}

extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows' own answer to everything.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// A window that's only looked through, and lets clicks through.
unsafe fn window_of_glass(more: WINDOW_EX_STYLE) -> Result<HWND> {
    let instance: HINSTANCE = GetModuleHandleW(None)?.into();
    let class = w!("OpenNotchGlass");
    RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: class, ..Default::default() }); // again: fails harmlessly
    CreateWindowExW(more | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance), None)
}

/// The panes' shapes as Windows' compositor wants them.
#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct Drawn(ID2D1Geometry);

impl IGeometrySource2D_Impl for Drawn_Impl {}

impl IGeometrySource2DInterop_Impl for Drawn_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> {
        Ok(self.0.clone())
    }
    fn TryGetGeometryUsingFactory(&self, _: Ref<ID2D1Factory>) -> Result<ID2D1Geometry> {
        Err(E_NOTIMPL.into())
    }
}

impl Panes {
    /// Get the pane behind `window` ready for these shapes, with the window at `place`.
    unsafe fn ready(&mut self, window: HWND, shapes: &[Shape], alpha: f32, place: RECT) -> Result<()> {
        let key = window.0 as isize;
        self.cuts.insert(key, shapes.to_vec());
        if !on() {
            return Ok(()); // a pane there still is goes once the window is black (`show`)
        }
        if shapes.is_empty() && !self.all.contains_key(&key) {
            return Ok(()); // the strips behind the bar and the dock have none
        }
        if self.maker.is_none() {
            self.maker = Some((Maker::new()?, D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?));
        }
        let Some((maker, factory)) = &self.maker else { return Ok(()) };
        let pane = match self.all.entry(key) {
            std::collections::hash_map::Entry::Occupied(pane) => pane.into_mut(),
            std::collections::hash_map::Entry::Vacant(free) => {
                let top = WINDOW_EX_STYLE(GetWindowLongPtrW(window, GWL_EXSTYLE) as u32) & WS_EX_TOPMOST;
                let hwnd = window_of_glass(top | WS_EX_NOREDIRECTIONBITMAP)?;
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
                let view = View::new(maker, hwnd, window, place).inspect_err(|_| {
                    let _ = DestroyWindow(hwnd);
                })?;
                free.insert(Pane { hwnd, view, place: RECT::default(), frame: RECT::default(), shapes: Vec::new(), alpha: 1.0, shown: None })
            }
        };
        (pane.shapes, pane.alpha) = (shapes.to_vec(), alpha);
        pane.view.follow(maker, window, place)?;
        pane.cut(maker, factory, place)
    }

    /// All that `ready` changed is on the screen with the next frame. Before the window over it
    /// changes: what's drawn at once would be ahead otherwise.
    unsafe fn change(&mut self, window: HWND, place: RECT) -> Result<()> {
        let (Some((maker, _)), Some(pane)) = (&self.maker, self.all.get_mut(&(window.0 as isize))) else { return Ok(()) };
        if on() {
            pane.stretch(place)?;
            maker.commit()?;
        }
        Ok(())
    }

    /// The window is there: now its pane.
    unsafe fn show(&mut self, window: HWND, place: RECT) -> Result<()> {
        if !on() {
            self.all.remove(&(window.0 as isize));
            if self.all.is_empty() {
                self.maker = None; // nothing of it stays with Black
            }
            return Ok(());
        }
        let Some(pane) = self.all.get_mut(&(window.0 as isize)) else { return Ok(()) };
        pane.go(place)?;
        let visible = IsWindowVisible(window).as_bool();
        if visible != IsWindowVisible(pane.hwnd).as_bool() {
            put_below(pane.hwnd, window, visible);
        }
        Ok(())
    }
}

/// Where a pane is, and then has to be, when its window goes from `was` to `place`.
fn framed(frame: RECT, was: RECT, place: RECT) -> RECT {
    let same = (was.right - was.left, was.bottom - was.top) == (place.right - place.left, place.bottom - place.top);
    if same {
        let (x, y) = (place.left - was.left, place.top - was.top);
        return RECT { left: frame.left + x, top: frame.top + y, right: frame.right + x, bottom: frame.bottom + y };
    }
    if frame == RECT::default() {
        return place;
    }
    RECT { left: frame.left.min(place.left), top: frame.top.min(place.top), right: frame.right.max(place.right), bottom: frame.bottom.max(place.bottom) }
}

impl Pane {
    unsafe fn at(&self) -> Result<()> {
        let f = self.frame;
        SetWindowPos(self.hwnd, None, f.left, f.top, f.right - f.left, f.bottom - f.top, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER)
    }

    /// Large enough for `place`, and the shapes on it where that is.
    unsafe fn stretch(&mut self, place: RECT) -> Result<()> {
        let frame = framed(self.frame, self.place, place);
        if (frame.right - frame.left, frame.bottom - frame.top) != (self.frame.right - self.frame.left, self.frame.bottom - self.frame.top) {
            (self.frame, self.place) = (frame, place);
            self.at()?;
        }
        let same = (self.place.right - self.place.left, self.place.bottom - self.place.top) == (place.right - place.left, place.bottom - place.top);
        if !same {
            self.place = place; // it has its place in the frame; one that only moves goes with it (`go`)
        }
        self.view.root.SetOffset(Vector3 { X: (self.place.left - self.frame.left) as f32, Y: (self.place.top - self.frame.top) as f32, Z: 0.0 })
    }

    /// Along with its window.
    unsafe fn go(&mut self, place: RECT) -> Result<()> {
        if self.place != place {
            (self.frame, self.place) = (framed(self.frame, self.place, place), place);
            self.at()?;
        }
        Ok(())
    }

    /// Cut it to its shapes, for the window at `place`. The screen has that after `commit`.
    unsafe fn cut(&mut self, maker: &Maker, factory: &ID2D1Factory, place: RECT) -> Result<()> {
        let black = self.shapes.iter().map(|s| s.shade).fold(0.0, f32::max);
        let cuts = self.shapes.iter().map(|s| (s.key, [s.at.M11, s.at.M12, s.at.M21, s.at.M22, s.at.M31, s.at.M32])).collect();
        let now = (cuts, self.alpha.to_bits(), black.to_bits());
        let size = Vector2 { X: (place.right - place.left) as f32, Y: (place.bottom - place.top) as f32 };
        if self.view.root.Size()? != size {
            self.view.root.SetSize(size)?;
            self.view.dark.SetSize(size)?;
            self.view.base.SetSize(size)?;
        }
        if self.shown.as_ref() == Some(&now) {
            return Ok(());
        }
        if self.shown.as_ref().is_none_or(|was| was.0 != now.0) {
            let path = factory.CreatePathGeometry()?;
            let sink = path.Open()?;
            sink.SetFillMode(D2D1_FILL_MODE_WINDING);
            for shape in &self.shapes {
                shape.draw(&sink);
            }
            sink.Close()?;
            let source: IGeometrySource2D = Drawn(path.cast()?).into();
            let cut = maker.c.CreatePathGeometryWithPath(&CompositionPath::Create(&source)?)?;
            self.view.root.SetClip(&maker.c.CreateGeometricClipWithGeometry(&cut)?)?;
        }
        self.view.dark.SetOpacity(black)?;
        self.view.root.SetOpacity(if self.shapes.is_empty() { 0.0 } else { self.alpha.clamp(0.0, 1.0) })?;
        self.shown = Some(now);
        Ok(())
    }
}

impl Shape {
    /// How far a place on its window is from its edge: more than 0 is outside.
    fn distance(&self, x: f32, y: f32) -> f32 {
        // From the window to the shape's own canvas: it's only ever moved, turned and flipped.
        let (m, dx, dy) = (&self.at, x - self.at.M31, y - self.at.M32);
        self.cut.distance(dx * m.M11 + dy * m.M12, dx * m.M21 + dy * m.M22)
    }

    /// Its outline on its window, for the compositor.
    unsafe fn draw(&self, sink: &ID2D1GeometrySink) {
        let (o, m) = (&self.cut.outline, &self.at);
        let p = |x: f32, y: f32| {
            let y = if self.cut.ends { y.max(0.0) } else { y };
            let y = self.cut.up.map_or(y, |h| h - y);
            Vector2 { X: x * m.M11 + y * m.M21 + m.M31, Y: x * m.M12 + y * m.M22 + m.M32 }
        };
        let points = outline(o);
        sink.BeginFigure(p(points[0][0].0, points[0][0].1), D2D1_FIGURE_BEGIN_FILLED);
        for [_, a, b, end] in points {
            sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: p(a.0, a.1), point2: p(b.0, b.1), point3: p(end.0, end.1) });
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    }

    /// The pixels it can touch on its window: left, top, right, bottom.
    fn bounds(&self, within: &D2D_RECT_F) -> (i32, i32, i32, i32) {
        let b = self.cut.bounds();
        let m = &self.at;
        let to = |x: f32, y: f32| (x * m.M11 + y * m.M21 + m.M31, x * m.M12 + y * m.M22 + m.M32);
        let (p, q) = (to(b.left, b.top), to(b.right, b.bottom));
        let side = |a: f32, b: f32, lo: f32, hi: f32| (a.min(b).floor().clamp(lo, hi) as i32, a.max(b).ceil().clamp(lo, hi) as i32);
        let (x, y) = (side(p.0, q.0, within.left, within.right), side(p.1, q.1, within.top, within.bottom));
        (x.0, y.0, x.1, y.1)
    }

}

/// A shape that hangs from the top goes on up there: further than any window.
const UP: f32 = 4096.0;

/// The way around an outline, in pieces: from where, two points that bend it, to where. Bent, as
/// arcs couldn't be turned and flipped with the rest; they're a circle's to 1/4000 of its size.
fn outline(o: &Outline) -> Vec<[(f32, f32); 4]> {
    const K: f32 = 0.552_285;
    let half = o.w / 2.0;
    let (l, r, top) = (o.cx - half, o.cx + half, o.top.unwrap_or(-UP));
    let round = o.r.min(half).min((o.h - top) / 2.0).max(0.0);
    let mut all = Vec::with_capacity(12);
    let mut at = (l + if o.top.is_some() { round } else { 0.0 }, top);
    let mut go = |a: Option<((f32, f32), (f32, f32))>, to: (f32, f32)| {
        let (a, b) = a.unwrap_or((at, to));
        all.push([at, a, b, to]);
        at = to;
    };
    let k = round * (1.0 - K);
    if o.top.is_some() {
        go(None, (r - round, top));
        go(Some(((r - k, top), (r, top + k))), (r, top + round));
    } else {
        go(None, (r, top));
    }
    let s = o.shoulder.max(0.0);
    let flare = s * (1.0 - K);
    if s > 0.0 {
        go(None, (r, 0.0));
        go(None, (r + s, 0.0));
        go(Some(((r + flare, 0.0), (r, flare))), (r, s));
    }
    go(None, (r, o.h - round));
    go(Some(((r, o.h - k), (r - k, o.h))), (r - round, o.h));
    go(None, (l + round, o.h));
    go(Some(((l + k, o.h), (l, o.h - k))), (l, o.h - round));
    if s > 0.0 {
        go(None, (l, s));
        go(Some(((l, flare), (l - flare, 0.0))), (l - s, 0.0));
        go(None, (l, 0.0));
    }
    if o.top.is_some() {
        go(None, (l, top + round));
        go(Some(((l, top + k), (l + k, top))), (l + round, top));
    } else {
        go(None, (l, top));
    }
    all
}

impl Cut {
    fn distance(&self, x: f32, y: f32) -> f32 {
        let y = self.up.map_or(y, |h| h - y);
        self.outline.distance(x, y).max(if self.ends { -y } else { f32::MIN })
    }

    /// The box it's in, on its own canvas.
    fn bounds(&self) -> D2D_RECT_F {
        let o = &self.outline;
        let (half, top) = (o.w / 2.0 + o.shoulder, o.top.unwrap_or(0.0));
        let (top, bottom) = self.up.map_or((top, o.h), |h| (h - o.h, h - top));
        rect(o.cx - half, top, o.cx + half, bottom)
    }
}

/// Something behind one of them has changed (`behind::watch`). True if there's more to do (`step`).
pub(crate) unsafe fn renew() -> bool {
    PANES.with(|p| {
        let Ok(mut p) = p.try_borrow_mut() else { return false };
        let Panes { maker: Some((maker, _)), all, .. } = &mut *p else { return false };
        let mut some = false;
        for (window, pane) in all.iter_mut() {
            let window = HWND(*window as *mut _);
            some |= IsWindowVisible(pane.hwnd).as_bool() && pane.view.renew(maker, window).unwrap_or(false);
        }
        if some {
            let _ = maker.commit();
        }
        some
    })
}

/// Windows' window manager or its desktop has started again: all panes are made anew.
pub(crate) fn again() {
    PANES.with(|p| {
        let mut p = p.borrow_mut();
        p.all.clear();
        p.maker = None;
    });
}

/// We're closing.
pub(crate) fn end() {
    PANES.with(|p| {
        let mut p = p.borrow_mut();
        p.stills = Stills::default();
        p.all.clear();
        p.maker = None;
    });
}

/// There can't be glass here: all of it is black from now on.
pub(crate) fn go_blind() {
    behind::give_up(true);
    again();
}

unsafe fn keep_below(pane: HWND, window: HWND) {
    let _ = SetWindowPos(pane, Some(window), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING);
}

/// The same, and shown or hidden in one go: shown first, it would be in front for a moment.
unsafe fn put_below(pane: HWND, window: HWND, show: bool) {
    let _ = SetWindowPos(pane, Some(window), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | if show { SWP_SHOWWINDOW } else { SWP_HIDEWINDOW });
}

/// What a layered window gets: where it is, its pixels, and how solid it is. None: as it was.
#[derive(Clone, Copy)]
pub(crate) struct Layer {
    pub(crate) to: Option<POINT>,
    pub(crate) pixels: Option<(HDC, SIZE)>,
    pub(crate) alpha: u8,
}

impl Layer {
    unsafe fn put(&self, window: HWND) -> Result<()> {
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: self.alpha, AlphaFormat: AC_SRC_ALPHA as u8 };
        let (from, pixels) = (POINT::default(), self.pixels.as_ref());
        UpdateLayeredWindow(window, None, self.to.as_ref().map(|p| p as *const _), pixels.map(|p| &raw const p.1), pixels.map(|p| p.0), pixels.map(|_| &raw const from), COLORREF(0), Some(&blend), ULW_ALPHA)
    }
}

/// Windows shows a pane and the window over it as they come, at times in two frames. The pane may
/// be larger than its window for one, which hardly shows under the shadow, but never smaller: that's a
/// bright line around it. So what grows gets its pane now, and its own pixels as the next frame begins.
#[derive(Default)]
struct Growing {
    /// In a frame of an animation: there will be a next one.
    on: bool,
    all: Vec<(HWND, RECT, Layer)>,
}

/// A frame of an animation begins, and what the one before left is put on the screen; or it ends,
/// and no other comes (`on`: false).
pub(crate) unsafe fn frame(on: bool) {
    let left = GROWING.with(|g| {
        let mut g = g.borrow_mut();
        g.on = on;
        std::mem::take(&mut g.all)
    });
    for (window, place, layer) in left {
        let _ = layer.put(window);
        PANES.with(|p| p.try_borrow_mut().map(|mut p| p.show(window, place)).ok());
    }
}

/// How much of its window that covers, about.
fn area(shapes: &[Shape]) -> f32 {
    shapes.iter().map(|s| { let b = s.cut.bounds(); (b.right - b.left) * (b.bottom - b.top) }).sum()
}

/// `window` is to have these shapes, and larger than it has them: its pixels come a frame later.
pub(crate) unsafe fn grows(window: HWND, shapes: &[Shape]) -> bool {
    let was = PANES.with(|p| p.try_borrow().ok()?.all.get(&(window.0 as isize)).filter(|p| IsWindowVisible(p.hwnd).as_bool()).map(|p| area(&p.shapes)));
    GROWING.with(|g| g.borrow().on) && was.is_some_and(|was| area(shapes) > was)
}

/// The shadow of one that `grows` waits as well: with it larger than the glass there'd be that line too.
pub(crate) unsafe fn shadow(window: HWND, layer: Layer, later: bool) {
    GROWING.with(|g| g.borrow_mut().all.retain(|a| a.0 != window));
    if later {
        GROWING.with(|g| g.borrow_mut().all.push((window, RECT::default(), layer)));
    } else {
        let _ = layer.put(window);
    }
}

/// `window` gets this `layer`, with these shapes on it, as solid as `alpha`, and what's behind them.
pub(crate) unsafe fn layer(window: HWND, shapes: &[Shape], alpha: f32, layer: Layer, size: (i32, i32)) -> Result<()> {
    let at = layer.to.map(|p| (p.x, p.y));
    let grows = grows(window, shapes);
    GROWING.with(|g| g.borrow_mut().all.retain(|a| a.0 != window));
    follow(window, shapes, alpha, at, size, |place| {
        if grows {
            GROWING.with(|g| g.borrow_mut().all.push((window, place, layer)));
            return Ok(false);
        }
        layer.put(window).map(|_| true)
    })
}

/// `show` puts `window` at `place` (or leaves it there: None) with these shapes on it, as solid as
/// `alpha`. What's behind them is made ready first and shown right after, so the two never part; or
/// later, if it says so (false).
unsafe fn follow(window: HWND, shapes: &[Shape], alpha: f32, at: Option<(i32, i32)>, size: (i32, i32), show: impl FnOnce(RECT) -> Result<bool>) -> Result<()> {
    let (x, y) = at.unwrap_or_else(|| {
        let mut r = RECT::default();
        let _ = GetWindowRect(window, &mut r);
        (r.left, r.top)
    });
    let place = RECT { left: x, top: y, right: x + size.0, bottom: y + size.1 };
    let panes = |f: &mut dyn FnMut(&mut Panes) -> Result<()>| {
        PANES.with(|p| {
            if let Ok(mut p) = p.try_borrow_mut() {
                if f(&mut p).is_err() && !behind::give_up(true) {
                    let notch = window::NOTCH_HWND.with(|h| h.get());
                    let _ = PostMessageW(Some(HWND(notch as *mut _)), behind::WM_BEHIND, WPARAM(0), LPARAM(0)); // draw it all again
                }
            }
        })
    };
    panes(&mut |p| p.ready(window, shapes, alpha, place).and_then(|_| p.change(window, place)));
    if show(place)? {
        panes(&mut |p| p.show(window, place));
    }
    Ok(())
}

/// Move `window` with what's behind it, in one go: one after the other, the screen could be drawn
/// in between, and the pane trail behind.
pub(crate) unsafe fn move_window(window: HWND, (x, y): (i32, i32)) {
    let mut r = RECT::default();
    let _ = GetWindowRect(window, &mut r);
    let (pane, shapes, alpha) = PANES.with(|p| p.try_borrow().ok().and_then(|p| p.all.get(&(window.0 as isize)).map(|p| (Some(p.hwnd), p.shapes.clone(), p.alpha)))).unwrap_or_default();
    let _ = follow(window, &shapes, alpha, Some((x, y)), (r.right - r.left, r.bottom - r.top), |_| {
        let how = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        let mut both = DeferWindowPos(BeginDeferWindowPos(2)?, window, None, x, y, 0, 0, how)?;
        if let Some(pane) = pane {
            let mut p = RECT::default();
            GetWindowRect(pane, &mut p)?;
            both = DeferWindowPos(both, pane, None, p.left + x - r.left, p.top + y - r.top, 0, 0, how)?;
        }
        EndDeferWindowPos(both).map(|_| true)
    });
}

/// The pane behind `window`, put right below it again: `window` has just been moved up or down.
pub(crate) unsafe fn below(window: HWND) -> Option<HWND> {
    let pane = PANES.with(|p| p.try_borrow().ok()?.all.get(&(window.0 as isize)).map(|p| p.hwnd))?;
    keep_below(pane, window);
    PANES.with(|p| p.try_borrow_mut().ok()?.all.get_mut(&(window.0 as isize)).map(|p| p.view.look(window)));
    Some(pane)
}

/// `window` is gone, and its pane with it.
pub(crate) fn forget(window: HWND) {
    GROWING.with(|g| g.borrow_mut().all.retain(|a| a.0 != window));
    PANES.with(|p| p.try_borrow_mut().ok().and_then(|mut p| {
        p.cuts.remove(&(window.0 as isize));
        p.stills.all.retain(|s| s.over != window);
        p.all.remove(&(window.0 as isize))
    }));
}

/// ShowWindow, for one of our windows and what's behind it.
pub(crate) unsafe fn show_window(window: HWND, how: SHOW_WINDOW_CMD) {
    let _ = ShowWindow(window, how);
    if let Some(pane) = below(window) {
        put_below(pane, window, how != SW_HIDE);
        if how != SW_HIDE {
            behind::stir(); // it isn't looked behind while it's hidden
        }
    }
}

/// Greys were picked for black. On glass a dark one is a lighter patch: white, as faint as it was
/// dark. One for words is white too, strong enough to read over whatever is behind.
pub(crate) fn patch(hex: u32) -> Option<f32> {
    let [r, g, b] = [16, 8, 0].map(|shift| (hex >> shift) & 0xFF);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    if !on() && !theme::on() || most - least > 10 {
        return None;
    }
    if !on() {
        return (1..=0xB8).contains(&most).then(|| most as f32 / 255.0); // over black it's the grey itself
    }
    match most {
        1..=0x4B => Some(most as f32 / 255.0 * 0.8),
        0x4C..=0xB8 => Some(0.5 + (most - 0x4C) as f32 / 255.0),
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/glass.rs"]
mod tests;
