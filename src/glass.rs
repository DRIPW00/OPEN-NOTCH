//! What the new look's black shapes are made of (Settings > Appearance > Material). Black needs
//! nothing. For the others the black is only a tint, and right behind each of our windows is a
//! pane: a window that lets clicks through, cut to the same shapes. Mica is Windows' own blurred
//! wallpaper, drawn by Windows. Acrylic and liquid glass show what's really behind, blurred
//! (behind.rs); liquid glass also bends it at its edge, as a thick piece of glass would.

use super::*;
use behind::{Look, Picture};
use shadow::Outline;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use windows::core::{implement, Interface, Ref};
use windows::Graphics::{IGeometrySource2D, IGeometrySource2D_Impl};
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::System::WinRT::Graphics::Direct2D::{IGeometrySource2DInterop, IGeometrySource2DInterop_Impl};
use windows::Win32::System::WinRT::{CreateDispatcherQueueController, DispatcherQueueOptions, DQTAT_COM_NONE, DQTYPE_THREAD_CURRENT};
use windows::System::DispatcherQueueController;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionBrush, CompositionPath, Compositor, ContainerVisual, SpriteVisual};
use windows_numerics::{Matrix4x4, Vector2 as Size};

/// The choices, as Settings names them.
pub(crate) const MATERIALS: [&str; 4] = ["Black", "Mica", "Acrylic", "Liquid"];
const ACRYLIC: u8 = 2;
const LIQUID: u8 = 3;

static MATERIAL: AtomicU8 = AtomicU8::new(0);

/// Is there anything behind the black?
pub(crate) fn on() -> bool {
    MATERIAL.load(Relaxed) != 0
}

pub(crate) fn liquid() -> bool {
    MATERIAL.load(Relaxed) == LIQUID
}

/// Pictures of what's behind, if this material is made of them.
fn sees() -> Option<Look> {
    match MATERIAL.load(Relaxed) {
        _ if behind::blind() => None,
        ACRYLIC => Some(Look { fold: 4, blur: 6, vivid: 1.5, calm: 1.0 }),
        LIQUID => Some(Look { fold: 2, blur: 2, vivid: 1.3, calm: 0.9 }),
        _ => None,
    }
}

/// Windows itself cuts this material, to the outlines we draw.
pub(crate) fn keeps_outlines() -> bool {
    on() && sees().is_none()
}

/// How solid the black is; `large`: for a window full of words.
pub(crate) fn tint(large: bool) -> f32 {
    let (small, more) = match (MATERIAL.load(Relaxed), sees()) {
        (0, _) => return 1.0,
        (LIQUID, Some(_)) => (0.4, 0.2),
        (_, Some(_)) => (0.5, 0.1),
        _ => (0.8, 0.04), // the wallpaper
    };
    if large { small + more } else { small }
}

/// Follow the setting (`kind`: index into MATERIALS).
pub(crate) fn choose(kind: usize) {
    if MATERIAL.swap(kind as u8, Relaxed) != kind as u8 {
        PANES.with(|p| p.borrow_mut().all.clear()); // made anew as they're next drawn
    }
}

/// A shape's outline as numbers, to know how far from its edge a pixel is.
#[derive(Clone, Copy)]
pub(crate) struct Cut {
    pub(crate) outline: Outline,
    /// It stands on the bottom of a sheet this tall instead of hanging from the top.
    pub(crate) up: Option<f32>,
}

/// A shape drawn on one of our windows, for the pane behind it.
#[derive(Clone)]
pub(crate) struct Shape {
    /// Its outline, only for the material that's cut to it: it holds on to all of Direct2D.
    what: Option<ID2D1Geometry>,
    cut: Cut,
    /// Tells one outline from another: it's cut again only when this changes.
    pub(crate) key: [f32; 7],
    pub(crate) at: Matrix3x2,
    pub(crate) alpha: f32,
}

thread_local! {
    static PANES: RefCell<Panes> = RefCell::new(Panes::default());
    /// What was drawn on the sheet being drawn.
    static DRAWN: RefCell<Vec<Shape>> = const { RefCell::new(Vec::new()) };
}

/// A black shape was drawn on `t`.
pub(crate) unsafe fn drawn(t: &ID2D1RenderTarget, what: &ID2D1Geometry, cut: Cut, key: [f32; 7], alpha: f32) {
    if on() {
        let mut at = Matrix3x2::identity();
        t.GetTransform(&mut at);
        DRAWN.with(|d| d.borrow_mut().push(Shape { what: keeps_outlines().then(|| what.clone()), cut, key, at, alpha }));
    }
}

/// All of them since the last time.
pub(crate) fn take() -> Vec<Shape> {
    DRAWN.with(|d| std::mem::take(&mut *d.borrow_mut()))
}

#[implement(IGeometrySource2D, IGeometrySource2DInterop)]
struct Outline2D(ID2D1Geometry);

impl IGeometrySource2D_Impl for Outline2D_Impl {}

impl IGeometrySource2DInterop_Impl for Outline2D_Impl {
    fn GetGeometry(&self) -> Result<ID2D1Geometry> {
        Ok(self.0.clone())
    }
    fn TryGetGeometryUsingFactory(&self, _factory: Ref<ID2D1Factory>) -> Result<ID2D1Geometry> {
        Err(E_NOTIMPL.into())
    }
}

/// The part of a pane behind one shape.
struct Piece {
    sprite: SpriteVisual,
    key: [f32; 7],
}

/// What a pane shows.
enum Back {
    /// Windows' blurred wallpaper.
    Wall { _target: DesktopWindowTarget, root: ContainerVisual, pieces: Vec<Piece> },
    /// Our own pixels.
    /// ... with the area looked at, the one needed, and since when that has been the same.
    Seen { dc: HDC, bitmap: HBITMAP, bits: *mut u32, size: (i32, i32), area: RECT, need: RECT, since: Instant },
}

struct Pane {
    hwnd: HWND,
    behind: HWND,
    back: Back,
    place: (i32, i32, i32, i32),
    /// What it was last cut to, and how solid.
    shapes: Vec<Shape>,
    alpha: f32,
    /// What it shows: which picture, where, and cut to what.
    shown: Option<Showing>,
    /// That isn't on the screen yet.
    fresh: bool,
}

type Showing = (Arc<Picture>, (i32, i32, i32, i32), u32, Vec<([f32; 7], [f32; 6], f32)>);

impl Drop for Pane {
    fn drop(&mut self) {
        behind::forget(self.behind);
        // SAFETY: our own window and bitmap, not used again.
        unsafe {
            if let Back::Seen { dc, bitmap, .. } = self.back {
                let _ = DeleteDC(dc);
                let _ = DeleteObject(bitmap.into());
            }
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

#[derive(Default)]
struct Panes {
    /// Kept for as long as we run: the compositor works on this thread's queue.
    maker: Option<(Compositor, DispatcherQueueController)>,
    /// By the window each is behind.
    all: HashMap<isize, Pane>,
}

extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows' own answer to everything.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

impl Panes {
    unsafe fn compositor(&mut self) -> Result<Compositor> {
        if self.maker.is_none() {
            let queue = CreateDispatcherQueueController(DispatcherQueueOptions { dwSize: std::mem::size_of::<DispatcherQueueOptions>() as u32, threadType: DQTYPE_THREAD_CURRENT, apartmentType: DQTAT_COM_NONE })?;
            self.maker = Some((Compositor::new()?, queue));
        }
        self.maker.as_ref().map(|m| m.0.clone()).ok_or(E_FAIL.into())
    }

    unsafe fn pane(&mut self, behind: HWND) -> Result<Pane> {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("OpenNotchGlass");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: class, ..Default::default() }); // again: fails harmlessly
        let seen = sees().is_some();
        let kind = if seen { WINDOW_EX_STYLE(0) } else { WS_EX_NOREDIRECTIONBITMAP };
        let top = WINDOW_EX_STYLE(GetWindowLongPtrW(behind, GWL_EXSTYLE) as u32) & WS_EX_TOPMOST;
        let hwnd = CreateWindowExW(kind | WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | top, class, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance), None)?;
        let back = if seen {
            Back::Seen { dc: CreateCompatibleDC(None), bitmap: HBITMAP::default(), bits: std::ptr::null_mut(), size: (0, 0), area: RECT::default(), need: RECT::default(), since: Instant::now() }
        } else {
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
            let c = self.compositor()?;
            let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)?;
            let root = c.CreateContainerVisual()?;
            target.SetRoot(&root)?;
            Back::Wall { _target: target, root, pieces: Vec::new() }
        };
        Ok(Pane { hwnd, behind, back, place: (0, 0, 0, 0), shapes: Vec::new(), alpha: 1.0, shown: None, fresh: false })
    }

    /// Get the pane behind `window` ready for these shapes, with the window at `place`.
    unsafe fn ready(&mut self, window: HWND, shapes: &[Shape], alpha: f32, place: RECT) -> Result<()> {
        let key = window.0 as isize;
        if !on() {
            self.all.remove(&key);
            return Ok(());
        }
        if let std::collections::hash_map::Entry::Vacant(_) = self.all.entry(key) {
            let pane = self.pane(window)?;
            self.all.insert(key, pane);
        }
        let Some(pane) = self.all.get_mut(&key) else { return Ok(()) };
        (pane.shapes, pane.alpha) = (shapes.to_vec(), alpha);
        pane.see(place)
    }

    /// The window is there: now its pane.
    unsafe fn show(&mut self, window: HWND) -> Result<()> {
        let c = if on() && sees().is_none() { Some(self.compositor()?) } else { None };
        let Some(pane) = self.all.get_mut(&(window.0 as isize)) else { return Ok(()) };
        match c {
            Some(c) => pane.wall(&c)?,
            None => pane.present()?,
        }
        let visible = IsWindowVisible(window).as_bool();
        if visible != IsWindowVisible(pane.hwnd).as_bool() {
            let _ = ShowWindow(pane.hwnd, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
            keep_below(pane.hwnd, window);
        }
        Ok(())
    }
}

/// Liquid glass is this thick at its edge, design px, but never so much of its size...
const BEVEL: (f32, f32) = (26.0, 0.38);
/// ...and moves what's behind by up to so many times that.
const BEND: f32 = 1.7;
/// Red bends this much less, and blue more.
const SPLIT: f32 = 0.09;
/// A picture goes this much further than what it's for: blur and bend reach there. While its
/// window is dragged, further still, so there's something to show where it's going.
const AROUND: i32 = 40;
const AHEAD: i32 = 180;
/// Unchanged for this long, a pane is looked behind only as far as it needs.
const STILL: Duration = Duration::from_millis(400);

impl Pane {
    unsafe fn wall(&mut self, c: &Compositor) -> Result<()> {
        let Back::Wall { root, pieces, .. } = &mut self.back else { return Ok(()) };
        let mut r = RECT::default();
        GetWindowRect(self.behind, &mut r)?;
        while pieces.len() > self.shapes.len() {
            if let Some(piece) = pieces.pop() {
                root.Children()?.Remove(&piece.sprite)?;
            }
        }
        while pieces.len() < self.shapes.len() {
            let sprite = c.CreateSpriteVisual()?;
            let brush: CompositionBrush = c.TryCreateBlurredWallpaperBackdropBrush()?.cast()?;
            sprite.SetBrush(&brush)?;
            root.Children()?.InsertAtTop(&sprite)?;
            pieces.push(Piece { sprite, key: [f32::NAN; 7] });
        }
        for (piece, shape) in pieces.iter_mut().zip(&self.shapes) {
            piece.sprite.SetSize(Size { X: (r.right - r.left) as f32, Y: (r.bottom - r.top) as f32 })?;
            piece.sprite.SetOpacity((shape.alpha * self.alpha).clamp(0.0, 1.0))?;
            let m = &shape.at;
            piece.sprite.SetTransformMatrix(Matrix4x4 { M11: m.M11, M12: m.M12, M21: m.M21, M22: m.M22, M33: 1.0, M41: m.M31, M42: m.M32, M44: 1.0, ..Default::default() })?;
            if piece.key != shape.key {
                let Some(what) = shape.what.clone() else {
                    piece.sprite.SetOpacity(0.0)?; // it was drawn for another material
                    continue;
                };
                let source: IGeometrySource2D = Outline2D(what).into();
                let cut = c.CreatePathGeometryWithPath(&CompositionPath::Create(&source)?)?;
                piece.sprite.SetClip(&c.CreateGeometricClipWithGeometry(&cut)?)?;
                piece.key = shape.key;
            }
        }
        let place = (r.left, r.top, r.right - r.left, r.bottom - r.top);
        if place != self.place {
            self.place = place;
            let _ = SetWindowPos(self.hwnd, Some(self.behind), place.0, place.1, place.2, place.3, SWP_NOACTIVATE | SWP_NOOWNERZORDER);
        }
        Ok(())
    }

    /// Draw what's behind as it was last seen, for the window at `r`, and see to it that it's
    /// looked at. `present` puts it on the screen.
    unsafe fn see(&mut self, r: RECT) -> Result<()> {
        let Some(look) = sees() else { return Ok(()) };
        let Back::Seen { dc, bitmap, bits, size, area, need, since } = &mut self.back else { return Ok(()) };
        // The box around all the shapes, inside the window.
        let within = rect(0.0, 0.0, (r.right - r.left) as f32, (r.bottom - r.top) as f32);
        let mut b = (i32::MAX, i32::MAX, i32::MIN, i32::MIN);
        for one in self.shapes.iter().map(|s| s.bounds(&within)) {
            b = (b.0.min(one.0), b.1.min(one.1), b.2.max(one.2), b.3.max(one.3));
        }
        let (w, h) = (b.2.saturating_sub(b.0), b.3.saturating_sub(b.1));
        if w <= 0 || h <= 0 {
            (b, self.place) = ((0, 0, 1, 1), (0, 0, 0, 0));
        }
        let (w, h) = (w.max(1), h.max(1));
        let at = (r.left + b.0, r.top + b.1);
        let more = |r: RECT, by: i32| RECT { left: r.left - by, top: r.top - by, right: r.right + by, bottom: r.bottom + by };
        let now = more(RECT { left: at.0, top: at.1, right: at.0 + w, bottom: at.1 + h }, AROUND);
        let size_of = |r: &RECT| (r.right - r.left, r.bottom - r.top);
        let dragged = now != *need && size_of(&now) == size_of(need);
        if now != *need {
            (*need, *since) = (now, Instant::now());
        }
        let holds = area.left <= now.left && area.top <= now.top && area.right >= now.right && area.bottom >= now.bottom;
        let still = holds && since.elapsed() > STILL;
        if !holds {
            *area = more(r, if dragged { AHEAD } else { AROUND }); // all of the window, once
        } else if still {
            *area = now;
        }
        let [x, y, across, down] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| GetSystemMetrics(m));
        let part = if still {
            RECT { left: area.left.max(x), top: area.top.max(y), right: area.right.min(x + across), bottom: area.bottom.min(y + down) }
        } else {
            onto(*area, RECT { left: x, top: y, right: x + across, bottom: y + down })
        };
        if part.right > part.left && part.bottom > part.top {
            behind::want(self.behind, self.hwnd, part, look);
        }
        let Some(picture) = behind::picture(self.behind) else { return Ok(()) };
        // The same again: it's there already.
        let same = |now: &Showing, was: &Showing| Arc::ptr_eq(&now.0, &was.0) && (now.1, now.2, &now.3) == (was.1, was.2, &was.3);
        let cuts = self.shapes.iter().map(|s| (s.key, [s.at.M11, s.at.M12, s.at.M21, s.at.M22, s.at.M31, s.at.M32], s.alpha)).collect();
        let now = (picture.clone(), (at.0, at.1, w, h), self.alpha.to_bits(), cuts);
        if self.shown.as_ref().is_some_and(|was| same(&now, was)) {
            return Ok(());
        }
        self.shown = Some(now);
        self.fresh = true;
        // As large as it ever had to be, until it has rested at much less.
        let less = still && w * h * 4 < size.0 * size.1;
        if w > size.0 || h > size.1 || less {
            let new = if less { (w, h) } else { (w.max(size.0), h.max(size.1)) };
            let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: new.0, biHeight: -new.1, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
            let mut to = std::ptr::null_mut();
            let made = CreateDIBSection(Some(*dc), &info, DIB_RGB_COLORS, &mut to, None, 0)?;
            SelectObject(*dc, made.into());
            if !bitmap.is_invalid() {
                let _ = DeleteObject((*bitmap).into());
            }
            (*bitmap, *bits, *size) = (made, to.cast(), new);
        }
        let _ = GdiFlush();
        let wide = size.0 as usize;
        // SAFETY: the bitmap made above, this large.
        let pixels = std::slice::from_raw_parts_mut(*bits, wide * size.1 as usize);
        for row in pixels.chunks_exact_mut(wide).take(h as usize) {
            row[..w as usize].fill(0);
        }
        let s = GetDpiForWindow(self.behind).max(96) as f32 / 96.0;
        // A large pane in bands, each on a core of its own.
        let bands = if w * h > 60_000 { std::thread::available_parallelism().map_or(1, |n| n.get().clamp(1, 6)) } else { 1 };
        let tall = (h as usize).div_ceil(bands);
        let bends = if liquid() { s } else { 0.0 };
        let shapes: Vec<Slice> = self.shapes.iter().map(|s| Slice { cut: s.cut, at: s.at, alpha: s.alpha }).collect();
        let band = |i: usize, rows: &mut [u32]| {
            let from = (i * tall) as i32;
            let size = (w as usize, tall.min(h as usize - i * tall));
            for shape in &shapes {
                shape.paint(rows, wide, size, (b.0, b.1 + from), (at.0, at.1 + from), &picture, bends);
            }
        };
        std::thread::scope(|on| {
            let mut rows = pixels[..wide * h as usize].chunks_mut(wide * tall).enumerate();
            let first = rows.next();
            for (i, rows) in rows {
                let band = &band;
                on.spawn(move || band(i, rows));
            }
            if let Some((i, rows)) = first {
                band(i, rows);
            }
        });
        Ok(())
    }

    /// Put on the screen what `see` drew.
    unsafe fn present(&mut self) -> Result<()> {
        let (Back::Seen { dc, .. }, Some((_, (x, y, w, h), ..))) = (&self.back, &self.shown) else { return Ok(()) };
        if !std::mem::take(&mut self.fresh) {
            return Ok(());
        }
        let (to, size) = (POINT { x: *x, y: *y }, SIZE { cx: *w, cy: *h });
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (self.alpha.clamp(0.0, 1.0) * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        UpdateLayeredWindow(self.hwnd, None, Some(&to), Some(&size), Some(*dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA)
    }
}

/// `area` pushed onto the screen, as large as it is if it fits: the magnifier needs a moment each
/// time that changes.
fn onto(area: RECT, screen: RECT) -> RECT {
    let side = |a: i32, b: i32, from: i32, to: i32| {
        let n = (b - a).min(to - from);
        let a = a.clamp(from, to - n);
        (a, a + n)
    };
    let (x, y) = (side(area.left, area.right, screen.left, screen.right), side(area.top, area.bottom, screen.top, screen.bottom));
    RECT { left: x.0, top: y.0, right: x.1, bottom: y.1 }
}

/// What painting a shape needs of it, for any thread.
struct Slice {
    cut: Cut,
    at: Matrix3x2,
    alpha: f32,
}

impl Shape {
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

impl Slice {
    /// Fill it with the picture: into `pixels`, `size` of them from `from` on the window, which
    /// is `at` on the screen. `bends`: pixels to a design px, or 0: it doesn't.
    #[allow(clippy::too_many_arguments)]
    fn paint(&self, pixels: &mut [u32], wide: usize, size: (usize, usize), from: (i32, i32), at: (i32, i32), picture: &Picture, bends: f32) {
        let m = &self.at;
        let b = self.cut.bounds();
        let thin = (b.right - b.left).min(b.bottom - b.top);
        let bevel = (BEVEL.0 * bends).min(BEVEL.1 * thin);
        let deep = bevel + 10.0; // from here in it's plain glass, round corners or not
        let out = |x: f32, y: f32| {
            // From the window to the shape's own canvas: it's only ever moved, turned and flipped.
            let (dx, dy) = (x - m.M31, y - m.M32);
            self.cut.distance(dx * m.M11 + dy * m.M12, dx * m.M21 + dy * m.M22)
        };
        let inner = {
            let to = |x: f32, y: f32| (x * m.M11 + y * m.M21 + m.M31, x * m.M12 + y * m.M22 + m.M32);
            let (p, q) = (to(b.left, b.top), to(b.right, b.bottom));
            rect(p.0.min(q.0) + deep, p.1.min(q.1) + deep, p.0.max(q.0) - deep, p.1.max(q.1) - deep)
        };
        let mut line = behind::Line::default();
        for j in 0..size.1 {
            let y = (from.1 + j as i32) as f32 + 0.5;
            let sy = (at.1 + j as i32) as f32 + 0.5;
            picture.row(sy, &mut line);
            for i in 0..size.0 {
                let x = (from.0 + i as i32) as f32 + 0.5;
                let sx = (at.0 + i as i32) as f32 + 0.5;
                let (mut colour, mut cover) = ([0.0; 3], 1.0);
                if x > inner.left && x < inner.right && y > inner.top && y < inner.bottom {
                    colour = picture.along(&line, sx);
                } else {
                    let d = out(x, y);
                    cover = (0.5 - d).clamp(0.0, 1.0);
                    if cover <= 0.0 {
                        continue;
                    }
                    if bends > 0.0 && -d < bevel {
                        // Flat inside and ever steeper towards the edge, so what's back there is
                        // squeezed, and right at the edge turned over.
                        let up = 1.0 - (-d / bevel).clamp(0.0, 1.0);
                        let by = bevel * BEND * up * up;
                        let (nx, ny) = (out(x + 1.0, y) - d, out(x, y + 1.0) - d);
                        let n = by / shadow::length(nx, ny).max(0.01);
                        for (c, k) in [1.0 - SPLIT, 1.0, 1.0 + SPLIT].into_iter().enumerate() {
                            colour[c] = picture.part(c, sx - nx * n * k, sy - ny * n * k);
                        }
                    } else {
                        colour = picture.along(&line, sx);
                    }
                }
                let a = cover * self.alpha.clamp(0.0, 1.0);
                let [r, g, b] = colour.map(|v| (v * a * 255.0 + 0.5) as u32);
                pixels[j * wide + i] = ((a * 255.0 + 0.5) as u32) << 24 | r << 16 | g << 8 | b;
            }
        }
    }
}

impl Cut {
    fn distance(&self, x: f32, y: f32) -> f32 {
        self.outline.distance(x, self.up.map_or(y, |h| h - y))
    }

    /// The box it's in, on its own canvas.
    fn bounds(&self) -> D2D_RECT_F {
        let o = &self.outline;
        let (half, top) = (o.w / 2.0 + o.shoulder, o.top.unwrap_or(0.0));
        let (top, bottom) = self.up.map_or((top, o.h), |h| (h - o.h, h - top));
        rect(o.cx - half, top, o.cx + half, bottom)
    }
}

/// There's a new picture behind `window`.
pub(crate) unsafe fn refresh(window: HWND) {
    PANES.with(|p| {
        if let Some(pane) = p.try_borrow_mut().ok().as_mut().and_then(|p| p.all.get_mut(&(window.0 as isize))) {
            let mut r = RECT::default();
            if GetWindowRect(window, &mut r).is_ok() && pane.see(r).is_ok() {
                let _ = pane.present();
            }
        }
    });
}

/// We're closing.
pub(crate) fn end() {
    PANES.with(|p| p.borrow_mut().all.clear());
    behind::end();
}

/// There can't be pictures here: start over, with the wallpaper.
pub(crate) fn go_blind() {
    PANES.with(|p| p.borrow_mut().all.clear());
}

unsafe fn keep_below(pane: HWND, window: HWND) {
    let _ = SetWindowPos(pane, Some(window), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING);
}

/// `show` puts `window` at `place` (or leaves it there: None) with these shapes on it, as solid as
/// `alpha`. What's behind them is made ready first and shown right after, so the two never part.
pub(crate) unsafe fn follow(window: HWND, shapes: &[Shape], alpha: f32, at: Option<(i32, i32)>, size: (i32, i32), show: impl FnOnce() -> Result<()>) -> Result<()> {
    let (x, y) = at.unwrap_or_else(|| {
        let mut r = RECT::default();
        let _ = GetWindowRect(window, &mut r);
        (r.left, r.top)
    });
    let place = RECT { left: x, top: y, right: x + size.0, bottom: y + size.1 };
    let panes = |f: &mut dyn FnMut(&mut Panes) -> Result<()>| {
        PANES.with(|p| {
            if let Ok(mut p) = p.try_borrow_mut() {
                let _ = f(&mut p);
            }
        })
    };
    panes(&mut |p| p.ready(window, shapes, alpha, place));
    show()?;
    panes(&mut |p| p.show(window));
    Ok(())
}

/// Move `window` with what's behind it, in one go: one after the other, the screen could be drawn
/// in between, and the pane trail behind.
pub(crate) unsafe fn move_window(window: HWND, (x, y): (i32, i32)) {
    let mut r = RECT::default();
    let _ = GetWindowRect(window, &mut r);
    let (pane, shapes, alpha) = PANES.with(|p| p.try_borrow().ok().and_then(|p| p.all.get(&(window.0 as isize)).map(|p| (Some(p.hwnd), p.shapes.clone(), p.alpha)))).unwrap_or_default();
    let _ = follow(window, &shapes, alpha, Some((x, y)), (r.right - r.left, r.bottom - r.top), || {
        let how = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        let mut both = DeferWindowPos(BeginDeferWindowPos(2)?, window, None, x, y, 0, 0, how)?;
        if let Some(pane) = pane {
            let mut p = RECT::default();
            GetWindowRect(pane, &mut p)?;
            both = DeferWindowPos(both, pane, None, p.left + x - r.left, p.top + y - r.top, 0, 0, how)?;
        }
        EndDeferWindowPos(both)
    });
}

/// The pane behind `window`, put right below it again: `window` has just been moved up or down.
pub(crate) unsafe fn below(window: HWND) -> Option<HWND> {
    let pane = PANES.with(|p| p.try_borrow().ok()?.all.get(&(window.0 as isize)).map(|p| p.hwnd))?;
    keep_below(pane, window);
    Some(pane)
}

/// `window` is gone, and its pane with it.
pub(crate) fn forget(window: HWND) {
    PANES.with(|p| p.try_borrow_mut().ok().and_then(|mut p| p.all.remove(&(window.0 as isize))));
}

/// ShowWindow, for one of our windows and what's behind it.
pub(crate) unsafe fn show_window(window: HWND, how: SHOW_WINDOW_CMD) {
    let _ = ShowWindow(window, how);
    if let Some(pane) = below(window) {
        let _ = ShowWindow(pane, if how == SW_HIDE { SW_HIDE } else { SW_SHOWNOACTIVATE });
        keep_below(pane, window);
    }
}

/// Greys were picked for black. On glass a dark one is a lighter patch: white, as faint as it was
/// dark. One for words is white too, strong enough to read over whatever is behind.
pub(crate) fn patch(hex: u32) -> Option<f32> {
    let [r, g, b] = [16, 8, 0].map(|shift| (hex >> shift) & 0xFF);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    if !on() || most - least > 10 {
        return None;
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
