//! What the windows around the notch share (the top bar, its menus, the dock, Start): a
//! see-through window with its own pixels, the highlight that glides between their buttons,
//! and the notch's looks: black, curved where it meets the screen's edge, a soft coloured rim.

use super::*;
use spring::SpringConfig;
use windows::core::Interface;

pub(crate) type Proc = extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// The highlight behind buttons, following the pointer.
const GLIDE: SpringConfig = spring::MOVE;
/// How strong it is.
const LIT: f32 = 0.14;

/// The dock as a pill is this far from the screen's edge, design px, and what's in it moves with it.
pub(crate) const DOCK_FLOAT: f32 = 5.0;

/// A window whose pixels we draw ourselves; empty ones let clicks through.
pub(crate) struct Sheet {
    pub(crate) hwnd: HWND,
    dc: std::cell::Cell<HDC>,
    /// None while it rests.
    bitmap: std::cell::Cell<HBITMAP>,
    bits: std::cell::Cell<*mut u32>,
    pub(crate) size: (i32, i32),
    /// The black shapes on it, for what's behind them (glass.rs).
    shapes: RefCell<Vec<glass::Shape>>,
    /// The part of its pixels that Windows hasn't got yet.
    new: std::cell::Cell<RECT>,
    /// How the shadows on it were cast: anything else, and all of it is drawn again.
    cast: std::cell::Cell<Option<(u32, bool)>>,
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: our own window and bitmap, not used again.
        unsafe {
            glass::forget(self.hwnd);
            canvas::forget(self.hwnd);
            let _ = DestroyWindow(self.hwnd);
            let _ = DeleteDC(self.dc.get());
            let _ = DeleteObject(self.bitmap.get().into());
        }
    }
}

impl Sheet {
    /// `style` on top of what they all are: layered, always on top and not on the taskbar.
    pub(crate) unsafe fn new(class: PCWSTR, proc: Proc, style: WINDOW_EX_STYLE) -> Result<Sheet> {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        RegisterClassW(&wc); // again: fails harmlessly
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | style, class, w!("OpenNotch"), WS_POPUP, 0, 0, 1, 1, None, None, Some(instance), None)?;
        Ok(Sheet { hwnd, dc: CreateCompatibleDC(None).into(), bitmap: Default::default(), bits: std::ptr::null_mut::<u32>().into(), size: (0, 0), shapes: RefCell::default(), new: Default::default(), cast: Default::default() })
    }

    /// Make room for this many pixels.
    pub(crate) unsafe fn fit(&mut self, size: (i32, i32)) -> Result<()> {
        if size != self.size {
            self.make(size)?;
            self.size = size;
        }
        Ok(())
    }

    /// Its pixels are on the screen, where Windows keeps them: ours go until it's drawn again.
    pub(crate) unsafe fn rest(&self) {
        let bitmap = self.bitmap.take();
        if !bitmap.is_invalid() {
            let _ = DeleteDC(self.dc.replace(CreateCompatibleDC(None))); // first: it holds the bitmap
            let _ = DeleteObject(bitmap.into());
            canvas::forget(self.hwnd);
        }
    }

    /// All its pixels are others now, by another way than `paint`.
    fn all_new(&self) {
        canvas::forget(self.hwnd);
        self.new.set(self.all());
    }

    fn all(&self) -> RECT {
        RECT { left: 0, top: 0, right: self.size.0, bottom: self.size.1 }
    }

    unsafe fn make(&self, size: (i32, i32)) -> Result<()> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: size.0, biHeight: -size.1, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(self.dc.get()), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        SelectObject(self.dc.get(), bitmap.into());
        self.bits.set(bits.cast());
        let old = self.bitmap.replace(bitmap);
        canvas::forget(self.hwnd);
        self.new.set(RECT { left: 0, top: 0, right: size.0, bottom: size.1 });
        if !old.is_invalid() {
            let _ = DeleteObject(old.into());
        }
        Ok(())
    }

    /// Its pixels, to be set one by one: `each` says what's at a place.
    pub(crate) unsafe fn dots(&self, mut each: impl FnMut(usize) -> u32) {
        let _ = GdiFlush();
        if !self.bitmap.get().is_invalid() {
            // SAFETY: the bitmap that's there, this large.
            let pixels = std::slice::from_raw_parts_mut(self.bits.get(), self.size.0 as usize * self.size.1 as usize);
            pixels.iter_mut().enumerate().for_each(|(i, p)| *p = each(i));
            self.all_new();
        }
    }

    /// All that's on it, to be laid on it again somewhere else (`slide`).
    pub(crate) unsafe fn keep(&self) -> Option<Kept> {
        if self.bitmap.get().is_invalid() {
            return None;
        }
        let _ = GdiFlush();
        // SAFETY: the bitmap that's there, this large.
        let px = std::slice::from_raw_parts(self.bits.get(), self.size.0 as usize * self.size.1 as usize).to_vec();
        Some(Kept { px, size: self.size, shapes: self.shapes.borrow().clone() })
    }

    /// The same as it was kept, `up` px higher: what's past its upper edge isn't there.
    pub(crate) unsafe fn slide(&self, kept: &Kept, up: i32) -> Result<()> {
        if self.bitmap.get().is_invalid() {
            self.make(self.size)?;
        }
        let (w, h) = (self.size.0.max(0) as usize, self.size.1.max(0) as usize);
        let gone = (up.max(0) as usize).min(h) * w;
        let _ = GdiFlush();
        if kept.size == self.size {
            // SAFETY: the bitmap that's there, as large as what was kept.
            let px = std::slice::from_raw_parts_mut(self.bits.get(), w * h);
            px[..w * h - gone].copy_from_slice(&kept.px[gone..]);
            px[w * h - gone..].fill(0);
            self.all_new();
        }
        self.shapes.replace(kept.shapes.iter().map(|s| s.higher(up as f32)).collect());
        self.show(None, 1.0)
    }

    /// What's on it from now on, from empty. Only where that's another than it was is it drawn (canvas.rs).
    pub(crate) unsafe fn paint(&self, target: &ID2D1DeviceContext, draw: impl FnOnce(&Canvas)) -> Result<()> {
        rest::drew();
        if self.bitmap.get().is_invalid() {
            self.make(self.size)?;
        }
        let page = Canvas::noting(target, self.size);
        glass::take();
        draw(&page);
        self.lay_on(target, page.done(), glass::take())
    }

    /// (By itself, or there'd be as many of it as there are things to draw.)
    unsafe fn lay_on(&self, target: &ID2D1DeviceContext, frame: canvas::Frame, shapes: Vec<glass::Shape>) -> Result<()> {
        // A shadow reaches further than what casts it.
        let casts = |all: &[glass::Shape]| all.iter().filter(|s| s.casts).map(|s| (s.cut.outline, s.cut.up)).collect::<Vec<_>>();
        let (dpi, how) = (GetDpiForWindow(self.hwnd), shadow::on().then(glass::on));
        let how = how.map(|glass| (dpi, glass));
        if self.cast.replace(how) != how {
            canvas::forget(self.hwnd);
        }
        let (was, now) = (casts(&self.shapes.borrow()), casts(&shapes));
        self.shapes.replace(shapes);
        // Where one was that has moved, and where it is.
        let moved: Vec<RECT> = if how.is_none() || was == now { Vec::new() } else {
            let soft = shadow::soft(dpi as f32 / 96.0, 1.0);
            was.iter().filter(|s| !now.contains(s)).chain(now.iter().filter(|s| !was.contains(s))).map(|(o, up)| o.shaded(*up, &soft)).collect()
        };
        let parts = frame.changes(self.hwnd, &moved);
        frame.draw(self.hwnd, target, (self.pixels(), self.size.0), &parts)?;
        if let (Some((dpi, glass)), false) = (how, parts.is_empty()) {
            // SAFETY: the bitmap that was just drawn on, this large.
            let pixels = std::slice::from_raw_parts_mut(self.pixels(), self.size.0 as usize * self.size.1 as usize);
            self.shade(pixels, dpi, glass, &parts);
        }
        self.new.set(parts.iter().fold(self.new.get(), |all, part| canvas::around(&all, part)));
        #[cfg(any(test, debug_assertions))]
        canvas::check::compare(self.hwnd, target, &parts, self.size, self.pixels(), |px| if let Some((dpi, glass)) = how { self.shade(px, dpi, glass, &[self.all()]) });
        Ok(())
    }

    pub(crate) fn pixels(&self) -> *mut u32 {
        self.bits.get()
    }

    /// The shadows of what's on it, on those parts of its pixels.
    pub(crate) fn shade(&self, pixels: &mut [u32], dpi: u32, glass: bool, parts: &[RECT]) {
        let soft = shadow::soft(dpi as f32 / 96.0, 1.0);
        for shape in self.shapes.borrow().iter().filter(|s| s.casts) {
            for part in parts {
                shadow::cast(pixels, self.size.0 as usize, &shape.cut.outline, shape.cut.up, &soft, glass, part);
            }
        }
    }

    /// Put its pixels on the screen, moved to `at`, as solid as `alpha`.
    pub(crate) unsafe fn show(&self, at: Option<(i32, i32)>, alpha: f32) -> Result<()> {
        // While it rests it can still be moved or fade: it keeps the pixels it has. So it does if none are new.
        let new = self.new.replace(RECT::default());
        let pixels = (!self.bitmap.get().is_invalid() && new != RECT::default()).then_some((self.dc.get(), SIZE { cx: self.size.0, cy: self.size.1 }, new));
        let layer = glass::Layer { to: at.map(|(x, y)| POINT { x, y }), pixels, alpha: (alpha.clamp(0.0, 1.0) * 255.0) as u8 };
        glass::layer(self.hwnd, &self.shapes.borrow(), alpha, layer, self.size)
    }
}

/// What was on a sheet (`Sheet::keep`).
pub(crate) struct Kept {
    px: Vec<u32>,
    size: (i32, i32),
    shapes: Vec<glass::Shape>,
}

/// Tells the release that ends a double click from a click of its own.
#[derive(Default)]
pub(crate) struct Clicks(bool);

impl Clicks {
    /// Is this mouse message a click?
    pub(crate) fn is_click(&mut self, msg: u32) -> bool {
        match msg {
            WM_LBUTTONUP => !std::mem::take(&mut self.0),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                self.0 = msg == WM_LBUTTONDBLCLK;
                false
            }
            _ => true,
        }
    }
}

/// The highlight: it slides from button to button, and fades in and out at the ends.
pub(crate) struct Glide {
    at: [Spring; 4],
    on: Spring,
    /// It gives a little under a pressed button.
    press: Spring,
}

impl Glide {
    pub(crate) fn new() -> Glide {
        Glide { at: std::array::from_fn(|_| Spring::new(0.0)), on: Spring::new(0.0), press: Spring::new(0.0) }
    }

    pub(crate) fn to(&mut self, r: Option<D2D_RECT_F>) {
        if let Some(r) = r {
            let fresh = self.on.value < 2.0;
            for (spring, v) in self.at.iter_mut().zip([r.left, r.top, r.right, r.bottom]) {
                if fresh {
                    *spring = Spring::new(v);
                }
                spring.set_target(v, GLIDE);
            }
        }
        self.on.set_target(if r.is_some() { 100.0 } else { 0.0 }, look::TOUCH);
    }

    pub(crate) fn press(&mut self, down: bool) {
        self.press.set_target(if down { 100.0 } else { 0.0 }, look::TOUCH);
    }

    /// How lit it is, 0 to 1.
    pub(crate) fn strength(&self) -> f32 {
        (self.on.value / 100.0).clamp(0.0, 1.0)
    }

    /// Where it is and how strong, if it can be seen.
    pub(crate) fn lit(&self) -> Option<(D2D_RECT_F, f32)> {
        let [l, t, r, b] = [0, 1, 2, 3].map(|i| self.at[i].value);
        Some((rect(l, t, r, b), self.strength())).filter(|g| g.1 > 0.01)
    }

    /// True while it's moving.
    pub(crate) fn step(&mut self, dt: f32) -> bool {
        let moving = !self.on.is_settled() || !self.press.is_settled() || !self.at.iter().all(Spring::is_settled);
        self.at.iter_mut().chain([&mut self.on, &mut self.press]).for_each(|s| s.step(dt));
        moving
    }
}

/// Something at the screen's edge that hides until the pointer comes to that edge. It comes and goes as
/// the notch opens and closes: where the pointer is decides, not what it's told of (`poll_edges`).
pub(crate) struct Hiding {
    /// How far away it is, 0 to 100.
    at: Spring,
    /// Since when the pointer has been where it would come out, or go.
    since: Option<Instant>,
}

impl Hiding {
    pub(crate) fn new() -> Hiding {
        Hiding { at: Spring::new(0.0), since: None }
    }

    /// On its way in from the edge, for the first time.
    pub(crate) fn coming() -> Hiding {
        let mut at = Spring::new(100.0);
        at.set_target(0.0, spring::APPEAR);
        Hiding { at, since: None }
    }

    /// Come in from the edge, or go there now.
    pub(crate) fn slide(&mut self, on: bool) {
        self.since = None;
        if on && !self.hidden() {
            self.at = Spring::new(100.0);
        }
        self.turn(on);
    }

    fn turn(&mut self, on: bool) {
        self.at.set_target(if on { 0.0 } else { 100.0 }, if on { spring::APPEAR } else { spring::VANISH });
    }

    /// It has gone.
    pub(crate) fn gone(&self) -> bool {
        self.hidden() && self.at.is_settled()
    }

    /// 0: all there; 1: gone. Never past its place: it would come off the screen's edge.
    pub(crate) fn away(&self) -> f32 {
        (self.at.value / 100.0).clamp(0.0, 1.0)
    }

    /// Is it out of reach, but for its edge?
    pub(crate) fn hidden(&self) -> bool {
        self.at.target > 0.0
    }

    /// `there`: the pointer is at its edge or, once it's out, anywhere on it. It comes out after `delay`
    /// of that, and goes when the pointer has been elsewhere for as long as it takes the notch to
    /// close. `keep`: it's in use, or doesn't hide. True if it starts to move.
    pub(crate) fn point(&mut self, there: bool, keep: bool, delay: Duration, now: Instant) -> bool {
        let hidden = self.hidden();
        if (there || keep) != hidden {
            self.since = None;
            return false;
        }
        let rested = now.saturating_duration_since(*self.since.get_or_insert(now));
        let due = keep || rested >= if hidden { delay } else { Duration::from_millis(LEAVE_MS as u64) };
        if due {
            self.since = None;
            self.turn(hidden);
        }
        due
    }

    /// True while it moves.
    pub(crate) fn step(&mut self, dt: f32) -> bool {
        let moving = !self.at.is_settled();
        self.at.step(dt);
        moving
    }
}

/// Colours along a strip, evenly spaced: red, green, blue, each to 1.
pub(crate) const STOPS: usize = 24;
pub(crate) type Colours = [[f32; 3]; STOPS];

/// The strips the bar and the dock are in: clear, or the colours along the edge of the maximised
/// window next to them.
pub(crate) struct Tone {
    from: Colours,
    to: Colours,
    /// From the one to the other, to 100.
    mix: Spring,
    /// How solid, to 100.
    solid: Spring,
    /// When the window was last looked at.
    pub(crate) seen: Option<Instant>,
}

impl Tone {
    pub(crate) fn new() -> Tone {
        Tone { from: [[0.0; 3]; STOPS], to: [[0.0; 3]; STOPS], mix: Spring::new(100.0), solid: Spring::new(0.0), seen: None }
    }

    /// Is it time to look at the window again? With none below, only to clear the strip.
    pub(crate) fn due(&self, maximised: bool, every: Duration) -> bool {
        maximised != (self.solid.target > 0.0) || maximised && self.seen.is_none_or(|t| t.elapsed() > every)
    }

    /// The colours now.
    fn now(&self) -> Colours {
        let k = (self.mix.value / 100.0).clamp(0.0, 1.0);
        std::array::from_fn(|i| theme::turning(self.from[i], self.to[i], k))
    }

    /// The colours it's heading for, or has.
    pub(crate) fn colours(&self) -> &Colours {
        &self.to
    }

    pub(crate) fn follow(&mut self, colours: Option<Colours>) {
        if let Some(to) = colours {
            if self.solid.target == 0.0 {
                (self.from, self.to) = (to, to); // it fades in, in the right colours
            } else if to != self.to {
                self.from = self.now();
                self.to = to;
                self.mix = Spring::new(0.0);
                self.mix.set_target(100.0, spring::TOUCH);
            }
        }
        self.solid.set_target(if colours.is_some() { 100.0 } else { 0.0 }, spring::TOUCH);
        self.seen = Some(Instant::now());
    }

    /// There's nothing to fill, whatever is maximised.
    pub(crate) fn clear(&mut self) {
        if self.solid.target > 0.0 {
            self.follow(None);
        }
    }

    /// True while it's changing.
    pub(crate) fn step(&mut self, dt: f32) -> bool {
        let moving = !self.is_settled();
        self.mix.step(dt);
        self.solid.step(dt);
        moving
    }

    pub(crate) fn is_settled(&self) -> bool {
        self.mix.is_settled() && self.solid.is_settled()
    }
}

/// The colours of a window's edge, from the middle one of each part of it; `None`: something is
/// over that part. `None` for all of it unless they run smoothly into each other and are shades of
/// one colour: over an edge with separate things along it, such as a sidebar, or with several colours, a
/// plain strip looks better than a smear.
pub(crate) fn smooth(parts: &[Option<[f32; 3]>; STOPS]) -> Option<Colours> {
    /// The most a colour may change from one part to the next.
    const STEP: f32 = 0.1;
    let known: Vec<(usize, [f32; 3])> = parts.iter().enumerate().filter_map(|(i, c)| Some((i, (*c)?))).collect();
    if known.len() < STOPS / 2 {
        return None;
    }
    // A button or a word in one part: the middle one of it and its neighbours.
    let calm: Vec<(usize, [f32; 3])> = (0..known.len())
        .map(|i| {
            let near = &known[i.saturating_sub(1).min(known.len() - 3)..][..3];
            (known[i].0, std::array::from_fn(|c| median(near.iter().map(|n| n.1[c]).collect())))
        })
        .collect();
    if calm.windows(2).any(|w| (0..3).any(|c| (w[1].1[c] - w[0].1[c]).abs() > STEP * (w[1].0 - w[0].0) as f32)) {
        return None;
    }
    if !one_colour(&calm.iter().map(|c| c.1).collect::<Vec<_>>()) {
        return None;
    }
    // Hidden parts: between the ones beside them.
    Some(std::array::from_fn(|i| {
        let after = calm.iter().position(|k| k.0 >= i).unwrap_or(calm.len() - 1);
        let (b, a) = (calm[after], calm[after.saturating_sub(1)]);
        if b.0 <= i || a.0 >= i {
            return b.1;
        }
        let k = (i - a.0) as f32 / (b.0 - a.0) as f32;
        std::array::from_fn(|c| a.1[c] + (b.1[c] - a.1[c]) * k)
    }))
}

/// Are they shades of one? It may get lighter and darker, but not turn into another.
fn one_colour(all: &[[f32; 3]]) -> bool {
    const LIGHT: f32 = 0.4;
    const TINT: f32 = 0.12;
    let most = |of: &dyn Fn(&[f32; 3]) -> f32| {
        let (lo, hi) = all.iter().map(of).fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
        hi - lo
    };
    let grey = |c: &[f32; 3]| (c[0] + c[1] + c[2]) / 3.0;
    most(&grey) <= LIGHT && (0..3).all(|i| most(&|c| c[i] - grey(c)) <= TINT)
}

pub(crate) fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

/// The notch's shape from x0 to x1, hanging `depth` px from the top of the sheet, or, given
/// the sheet's height in `up`, standing on its bottom. `ends`: curve out at the left, right
/// (not where it reaches the screen's corner).
pub(crate) unsafe fn island(factory: &ID2D1Factory, s: f32, (x0, x1): (f32, f32), depth: f32, corner: f32, ends: (bool, bool), up: Option<f32>) -> Result<ID2D1PathGeometry> {
    let out = (SHOULDER * s).min(depth / 2.0);
    let corner = shadow::corner((corner * s).min(depth / 2.0), ((x1 - x0) / 2.0).min(depth - out));
    let (r, kr) = (corner.reach, corner.lean);
    let p = |x: f32, y: f32| Vector2 { X: x, Y: up.map_or(y, |h| h - y) };
    let key = Key::new(40).f(&[x0, x1, depth, out, r, kr, up.unwrap_or(-1.0), ends.0 as u8 as f32, ends.1 as u8 as f32]);
    canvas::path(key, || {
    let path = factory.CreatePathGeometry()?;
    let sink = path.Open()?;
    let k = BEZIER_CIRCLE;
    let curve = |a: Vector2, b: Vector2, c: Vector2| sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: a, point2: b, point3: c });
    if ends.0 {
        sink.BeginFigure(p(x0 - out, 0.0), D2D1_FIGURE_BEGIN_FILLED);
        curve(p(x0 - out + k * out, 0.0), p(x0, out - k * out), p(x0, out));
        sink.AddLine(p(x0, depth - r));
        curve(p(x0, depth - r + kr * r), p(x0 + r - kr * r, depth), p(x0 + r, depth));
    } else {
        sink.BeginFigure(p(x0, 0.0), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(p(x0, depth));
    }
    if ends.1 {
        sink.AddLine(p(x1 - r, depth));
        curve(p(x1 - r + kr * r, depth), p(x1, depth - r + kr * r), p(x1, depth - r));
        sink.AddLine(p(x1, out));
        curve(p(x1, out - k * out), p(x1 + out - k * out, 0.0), p(x1 + out, 0.0));
    } else {
        sink.AddLine(p(x1, depth));
        sink.AddLine(p(x1, 0.0));
    }
    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
    sink.Close()?;
    Ok(path)
    })
}

/// A box round at all four corners; all in px.
pub(crate) unsafe fn pill(factory: &ID2D1Factory, r: D2D_RECT_F, radius: f32) -> Result<ID2D1PathGeometry> {
    Body { r, top: radius, bottom: radius, up: None }.path(factory)
}

/// A panel's outline, px: a box with round corners. Its top ones can flare out instead (negative),
/// as the notch's do at the screen's edge: that's how a panel hangs from what it pours out of.
#[derive(Clone, Copy)]
pub(crate) struct Body {
    pub(crate) r: D2D_RECT_F,
    pub(crate) top: f32,
    pub(crate) bottom: f32,
    /// Upside down, on a sheet this tall: it stands on what's below it.
    pub(crate) up: Option<f32>,
}

impl Body {
    /// Its box as it's drawn, and how its corners are.
    fn within(&self) -> ground::Box_ {
        let r = &self.r;
        let most = ((r.right - r.left).min(r.bottom - r.top) / 2.0).max(0.0);
        let end = |v: f32| ground::End { deep: shadow::corner(v.abs().min(most), most).reach.max(v.abs().min(most)), round: v >= 0.0 };
        let ends = [end(self.top), end(self.bottom)];
        match self.up {
            None => ground::Box_ { r: *r, ends },
            Some(h) => ground::Box_ { r: rect(r.left, h - r.bottom, r.right, h - r.top), ends: [ends[1], ends[0]] },
        }
    }

    unsafe fn path(&self, factory: &ID2D1Factory) -> Result<ID2D1PathGeometry> {
        let r = &self.r;
        let most = ((r.right - r.left).min(r.bottom - r.top) / 2.0).max(0.0);
        let (a, b) = (self.top.clamp(-most, most), self.bottom.clamp(0.0, most));
        // All of them alike: the shadow and the glass know one kind (`cut`). What flares out is a quarter round.
        let room = if a >= 0.0 { most } else { ((r.right - r.left) / 2.0).min(r.bottom - r.top + a) };
        let (top, bottom) = (if a >= 0.0 { shadow::corner(a, room) } else { shadow::Corner { reach: a, power: 2.0, lean: BEZIER_CIRCLE } }, shadow::corner(b, room));
        let (a, b, k, kb) = (top.reach, bottom.reach, top.lean, bottom.lean);
        canvas::path(Key::new(41).f(&[r.left, r.top, r.right, r.bottom, a, b, k, kb, self.up.unwrap_or(-1.0)]), || {
        let path = factory.CreatePathGeometry()?;
        let sink = path.Open()?;
        let p = |x: f32, y: f32| Vector2 { X: x, Y: self.up.map_or(y, |h| h - y) };
        let turn = |a, b, c| sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: a, point2: b, point3: c });
        sink.BeginFigure(p(r.left + a, r.top), D2D1_FIGURE_BEGIN_FILLED);
        sink.AddLine(p(r.right - a, r.top));
        turn(p(r.right - a + a * k, r.top), p(r.right, r.top + a.abs() * (1.0 - k)), p(r.right, r.top + a.abs()));
        sink.AddLine(p(r.right, r.bottom - b));
        turn(p(r.right, r.bottom - b + b * kb), p(r.right - b + b * kb, r.bottom), p(r.right - b, r.bottom));
        sink.AddLine(p(r.left + b, r.bottom));
        turn(p(r.left + b - b * kb, r.bottom), p(r.left, r.bottom - b + b * kb), p(r.left, r.bottom - b));
        sink.AddLine(p(r.left, r.top + a.abs()));
        turn(p(r.left, r.top + a.abs() * (1.0 - k)), p(r.left + a - a * k, r.top), p(r.left + a, r.top));
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        sink.Close()?;
        Ok(path)
        })
    }

    fn cut(&self) -> glass::Cut {
        let r = &self.r;
        let most = ((r.right - r.left).min(r.bottom - r.top) / 2.0).max(0.0);
        let outline = shadow::Outline { cx: (r.left + r.right) / 2.0, w: r.right - r.left, h: r.bottom, r: self.bottom.min(most), shoulder: (-self.top).clamp(0.0, most), top: (self.top >= 0.0).then_some(r.top) };
        glass::Cut { outline, up: self.up, ends: false }
    }
}

/// How a panel comes and goes: it pours out of what was clicked, wide first and then down, and
/// is drunk up by it again.
pub(crate) struct Pour {
    across: Spring,
    down: Spring,
    /// Seconds since it came, and since it began to go.
    age: f32,
    going: Option<f32>,
}

/// What's in a panel starts to come in this long after the panel does...
const WAKE_S: f32 = 0.05;
/// ...each thing from this much lower, design px...
const RISE: f32 = 14.0;
/// ...and it's all gone this soon when the panel goes.
const DRAIN_S: f32 = 0.09;
const ALL_IN_S: f32 = WAKE_S + look::ENTER_S + 16.0 * look::STAGGER_S;
/// It lets go of what it hangs from between these parts of its way.
const LETS_GO: (f32, f32) = (0.5, 0.95);

impl Pour {
    pub(crate) fn new() -> Pour {
        let to = |how| {
            let mut spring = Spring::new(0.0);
            spring.set_target(100.0, how);
            spring
        };
        Pour { across: to(look::POUR_W), down: to(look::POUR_H), age: 0.0, going: None }
    }

    pub(crate) fn close(&mut self) {
        if self.going.is_none() {
            self.going = Some(0.0);
            self.down.set_target(0.0, spring::VANISH);
            self.across.set_target(0.0, spring::MOVE);
        }
    }

    /// Opened again before it had closed: it turns round where it is.
    pub(crate) fn back(&mut self) {
        if self.going.take().is_some() {
            self.across.set_target(100.0, look::POUR_W);
            self.down.set_target(100.0, look::POUR_H);
            self.again();
        }
    }

    pub(crate) fn closing(&self) -> bool {
        self.going.is_some()
    }

    /// Closed, and nothing of it left to see.
    pub(crate) fn gone(&self) -> bool {
        self.going.is_some() && self.down.value < 1.5
    }

    /// True while it, or what's in it, moves.
    pub(crate) fn step(&mut self, dt: f32) -> bool {
        let moving = self.moves();
        self.across.step(dt);
        self.down.step(dt);
        self.age += dt;
        self.going = self.going.map(|t| t + dt);
        moving
    }

    /// Is it, or what's in it, on its way?
    pub(crate) fn moves(&self) -> bool {
        !self.across.is_settled() || !self.down.is_settled() || self.age < ALL_IN_S
    }

    /// The tab was changed, say: what's in it comes in again.
    pub(crate) fn again(&mut self) {
        self.age = WAKE_S;
    }

    /// Its box on the way from `from` to `to`.
    pub(crate) fn between(&self, from: D2D_RECT_F, to: D2D_RECT_F) -> D2D_RECT_F {
        let (x, y) = (self.across.value / 100.0, self.down.value.max(0.0) / 100.0);
        let mix = |a: f32, b: f32, k: f32| a + (b - a) * k;
        rect(mix(from.left, to.left, x), mix(from.top, to.top, y), mix(from.right, to.right, x), mix(from.bottom, to.bottom, y))
    }

    /// Its box, taking shape out of a line in its own middle.
    pub(crate) fn unfold(&self, to: D2D_RECT_F) -> D2D_RECT_F {
        let (x, y, half) = ((to.left + to.right) / 2.0, (to.top + to.bottom) / 2.0, (to.right - to.left) * 0.12);
        self.between(rect(x - half, y, x + half, y), to)
    }

    /// How free it is of what it hangs from, 0 to 1.
    pub(crate) fn loose(&self) -> f32 {
        let x = ((self.down.value / 100.0 - LETS_GO.0) / (LETS_GO.1 - LETS_GO.0)).clamp(0.0, 1.0);
        x * x * (3.0 - 2.0 * x)
    }

    /// What stays when the rest changes: how visible.
    pub(crate) fn frame(&self) -> f32 {
        let stays = self.going.map_or(1.0, |t| (1.0 - t / DRAIN_S).clamp(0.0, 1.0));
        stays * ((self.down.value / 100.0 - 0.35) / 0.5).clamp(0.0, 1.0)
    }

    /// Thing `i` in it: how visible, and how much lower it is than its place (design px).
    pub(crate) fn row(&self, i: usize) -> (f32, f32) {
        let stays = self.going.map_or(1.0, |t| (1.0 - t / DRAIN_S).clamp(0.0, 1.0));
        let k = look::enter_curve(self.age - WAKE_S - i as f32 * look::STAGGER_S);
        (k * stays, (1.0 - k) * RISE)
    }
}

pub(crate) unsafe fn ink(brush: &ID2D1SolidColorBrush, hex: u32, a: f32) {
    brush.SetColor(&rgb(hex, 1.0));
    brush.SetOpacity(a);
}

/// A filled rounded box; `radius` in px.
pub(crate) unsafe fn round_box(t: &Canvas, brush: &ID2D1Brush, r: D2D_RECT_F, radius: f32) {
    let radius = radius.min((r.bottom - r.top) / 2.0);
    t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, brush);
}

/// A switch ending at `x`; `k`: how far its knob has slid.
pub(crate) unsafe fn switch(t: &Canvas, brush: &ID2D1SolidColorBrush, s: f32, x: f32, cy: f32, k: f32, alpha: f32) {
    let paint: ID2D1Brush = brush.clone().into();
    let k = k.clamp(0.0, 1.0);
    let track = rect((x - 40.0) * s, (cy - 12.0) * s, x * s, (cy + 12.0) * s);
    ink(brush, look::mix(0x48484A, CAMERA_GREEN, k), alpha);
    round_box(t, &paint, track, 12.0 * s);
    // The knob stretches on its way.
    let (knob, wide) = (x - 28.0 + 16.0 * k, 9.5 + 12.0 * k * (1.0 - k));
    ink(brush, 0xFFFFFF, alpha);
    round_box(t, &paint, rect((knob - wide) * s, (cy - 9.5) * s, (knob + wide) * s, (cy + 9.5) * s), 9.5 * s);
}

impl App {
    /// Fill a strip with its colours.
    pub(crate) unsafe fn draw_tone(&self, t: &Canvas, brush: &ID2D1Brush, tone: &Tone, size: (i32, i32)) {
        let solid = (tone.solid.value / 100.0).clamp(0.0, 1.0);
        if solid <= 0.0 {
            return;
        }
        let colours = tone.now();
        let colour = |[r, g, b]: [f32; 3]| D2D1_COLOR_F { r, g, b, a: 1.0 };
        let all = rect(0.0, 0.0, size.0 as f32, size.1 as f32);
        if colours.iter().all(|c| *c == colours[0]) {
            self.brush.SetColor(&colour(colours[0]));
            self.brush.SetOpacity(solid);
            t.FillRectangle(&all, brush);
            return;
        }
        let (w, h) = (size.0.max(1) as u32, size.1.max(1) as u32);
        let px = theme::along(&colours, w as usize, h as usize);
        if let Ok(image) = gfx::picture(t.raw(), px.as_ptr().cast(), w, h) {
            t.DrawBitmap(&image, &all, solid, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
        }
    }

    /// Draw on a sheet, from empty.
    pub(crate) unsafe fn on_sheet(&self, sheet: &Sheet, draw: impl FnOnce(&Canvas, &ID2D1Brush)) -> Result<()> {
        sheet.paint(&self.target, |t| draw(t, &self.brush.clone().into()))
    }

    pub(crate) unsafe fn ink(&self, hex: u32, a: f32) {
        ink(&self.brush, hex, a);
    }

    /// A filled rounded box; `radius` in design px.
    pub(crate) unsafe fn round_box(&self, t: &Canvas, brush: &ID2D1Brush, r: D2D_RECT_F, radius: f32) {
        round_box(t, brush, r, radius * self.dpi_scale);
    }

    pub(crate) unsafe fn draw_lit(&self, t: &Canvas, brush: &ID2D1Brush, glide: &Glide, radius: f32) {
        let on = glide.strength();
        if on > 0.01 {
            let [l, top, r, b] = [0, 1, 2, 3].map(|i| glide.at[i].value);
            let press = (glide.press.value / 100.0).clamp(0.0, 1.0);
            let give = 2.5 * press * self.dpi_scale;
            self.ink(0xFFFFFF, (LIT + 0.07 * press) * on);
            self.round_box(t, brush, rect(l + give, top + give, r - give, b - give), radius);
        }
    }

    /// A free-standing panel, in the notch's black.
    pub(crate) unsafe fn draw_panel(&self, t: &Canvas, brush: &ID2D1Brush, r: D2D_RECT_F, radius: f32) {
        self.draw_body(t, brush, &Body { r, top: radius * self.dpi_scale, bottom: radius * self.dpi_scale, up: None }, || {});
    }

    /// The same in any shape, with what's `inside` cut to it.
    pub(crate) unsafe fn draw_body(&self, t: &Canvas, brush: &ID2D1Brush, body: &Body, inside: impl FnOnce()) {
        let r = body.r;
        if r.right - r.left < 1.0 || r.bottom - r.top < 1.0 {
            return;
        }
        let Ok(path) = body.path(&self.factory) else { return };
        self.fill_shape(t, brush, &path.clone().into(), ground::Box_ { r, ends: body.within().ends });
        glass::drawn(t, body.cut(), [r.left, r.top, r.right, r.bottom, body.top, body.bottom, body.up.unwrap_or(0.0)], true);
        let place = |y: f32| body.up.map_or(y, |h| h - y);
        let (near, far) = (place(r.top), place(r.bottom));
        let out = (-body.top).max(0.0) + 2.0;
        let layer = D2D1_LAYER_PARAMETERS {
            contentBounds: rect(r.left - out, near.min(far) - 2.0, r.right + out, near.max(far) + 2.0),
            geometricMask: std::mem::ManuallyDrop::new(path.cast().ok()),
            maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            maskTransform: Matrix3x2::identity(),
            opacity: 1.0,
            ..Default::default()
        };
        t.PushLayer(&layer, None::<&ID2D1Layer>);
        drop(std::mem::ManuallyDrop::into_inner(layer.geometricMask));
        inside();
        t.PopLayer();
    }

    /// Draw something on its way in or out: `a` visible, and `dy` design px lower than its place. All of it is `within` that
    /// box (a little more is allowed for): Direct2D fades as much as it's told, and a whole window for each row took
    /// longer than what's in it.
    pub(crate) unsafe fn arriving(&self, t: &Canvas, (a, dy): (f32, f32), within: D2D_RECT_F, draw: impl FnOnce()) {
        if a <= 0.004 {
            return;
        }
        let mut was = Matrix3x2::identity();
        t.GetTransform(&mut was);
        let whole = a > 0.996;
        if !whole {
            let (more, low) = (10.0 * self.dpi_scale, dy * self.dpi_scale);
            let bounds = rect(within.left - more, within.top - more + low.min(0.0), within.right + more, within.bottom + more + low.max(0.0));
            #[cfg(test)]
            let bounds = if tests::WHOLE.get() { rect(-1e5, -1e5, 1e5, 1e5) } else { bounds };
            let layer = D2D1_LAYER_PARAMETERS { contentBounds: bounds, maskAntialiasMode: D2D1_ANTIALIAS_MODE_ALIASED, maskTransform: Matrix3x2::identity(), opacity: a, ..Default::default() };
            t.PushLayer(&layer, None::<&ID2D1Layer>);
        }
        t.SetTransform(&(Matrix3x2::translation(0.0, dy * self.dpi_scale) * was));
        draw();
        t.SetTransform(&was);
        if !whole {
            t.PopLayer();
        }
    }

    /// Draw something turned by `degrees` and `k` times its size around (x, y).
    pub(crate) unsafe fn turned(&self, t: &Canvas, (x, y): (f32, f32), degrees: f32, k: f32, draw: impl FnOnce()) {
        let mut was = Matrix3x2::identity();
        t.GetTransform(&mut was);
        let mid = Vector2 { X: x, Y: y };
        t.SetTransform(&(Matrix3x2::scale_around(k, k, mid) * Matrix3x2::rotation_around(degrees, mid) * was));
        draw();
        t.SetTransform(&was);
    }

    /// Where a piece of the bar, or the dock, is as a pill: clear of the screen's edges, and the
    /// dock's as far below its icons as above them.
    fn pill_box(&self, x: (f32, f32), depth: f32, ends: (bool, bool), up: Option<f32>) -> D2D_RECT_F {
        let s = self.dpi_scale;
        let gap = sizes::INSET * s;
        match up {
            Some(h) => rect(x.0, h - depth + s, x.1, h - DOCK_FLOAT * s),
            None => rect(if ends.0 { x.0 } else { x.0 + gap }, gap, if ends.1 { x.1 } else { x.1 - gap }, depth - gap),
        }
    }

    /// The notch's shape (`island`), or a pill, black.
    pub(crate) unsafe fn draw_island(&self, t: &Canvas, brush: &ID2D1Brush, x: (f32, f32), depth: f32, ends: (bool, bool), up: Option<f32>) {
        let whole = self.pill();
        let (top, bottom) = up.map_or((0.0, depth), |h| (h - depth, h));
        let r = if whole { self.pill_box(x, depth, ends, up) } else { rect(x.0, top, x.1, bottom) };
        if whole {
            // Between it and the screen's edge: too faint to see, but the pointer finds it.
            self.ink(0x000000, 1.0 / 255.0);
            t.FillRectangle(&rect(x.0, top, x.1, bottom), brush);
        }
        let path = if whole { pill(&self.factory, r, r.bottom) } else { island(&self.factory, self.dpi_scale, x, depth, MIN_CORNER, ends, up) };
        if let Ok(path) = path {
            // Round at the one end and flared out at the other, or round at both.
            let end = ground::End { deep: (r.bottom - r.top) / 2.0, round: true };
            self.fill_shape(t, brush, &path.clone().into(), ground::Box_ { r, ends: [end; 2] });
            let outline = if whole {
                let (tall, flat) = up.map_or((r.top, r.bottom), |h| (h - r.bottom, h - r.top));
                shadow::Outline { cx: (r.left + r.right) / 2.0, w: r.right - r.left, h: flat, r: (flat - tall) / 2.0, shoulder: 0.0, top: Some(tall) }
            } else {
                // An end in the screen's corner goes on past it.
                const PAST: f32 = 4000.0;
                let (l, r) = (if ends.0 { x.0 } else { x.0 - PAST }, if ends.1 { x.1 } else { x.1 + PAST });
                let round = |v: f32| (v * self.dpi_scale).min(depth / 2.0);
                shadow::Outline { cx: (l + r) / 2.0, w: r - l, h: depth, r: round(MIN_CORNER), shoulder: round(SHOULDER), top: None }
            };
            glass::drawn(t, glass::Cut { outline, up, ends: false }, [r.left, r.right, r.top, r.bottom, ends.0 as u8 as f32, ends.1 as u8 as f32, 1.0 + 2.0 * whole as u8 as f32], false);
        }
    }

    /// An icon as Direct2D draws it, `size` px large: made and handed over once, and kept while
    /// it's in use.
    pub(crate) unsafe fn image(&self, t: &Canvas, pic: &pics::Pic, size: u32) -> Option<ID2D1Bitmap> {
        self.kept(pic.id, size, || gfx::bitmap(t.raw(), &pic.at_size(size), size).ok())
    }

    /// What `make` drew, kept while it's in use. It may not ask for another one.
    pub(crate) unsafe fn kept(&self, id: u64, size: u32, make: impl FnOnce() -> Option<ID2D1Bitmap>) -> Option<ID2D1Bitmap> {
        /// Those not drawn for this many frames are let go, once there are many.
        const UNSEEN: u32 = 600;
        let mut all = self.pics.borrow_mut();
        if let Some((image, seen)) = all.get_mut(&(id, size)) {
            *seen = self.frames;
            return Some(image.clone());
        }
        if all.len() > 400 {
            all.retain(|_, (_, seen)| self.frames.wrapping_sub(*seen) < UNSEEN);
        }
        let image = make()?;
        all.insert((id, size), (image.clone(), self.frames));
        Some(image)
    }

    /// An icon from Windows, or its app's first letter while there's none. A whole number of
    /// pixels large, as it is at rest, it's put on whole pixels too: nothing blurs it then.
    pub(crate) unsafe fn draw_pic(&self, t: &Canvas, brush: &ID2D1Brush, pic: Option<&pics::Pic>, name: &str, r: D2D_RECT_F, alpha: f32) {
        /// While it grows or shrinks, sizes in between share a picture this much apart, px.
        const STEP: f32 = 8.0;
        let size = r.right - r.left;
        if size < 1.0 {
            return;
        }
        let (whole, mut at) = (size.round(), (r.left, r.top));
        if (size - whole).abs() < 0.01 {
            at = (at.0.round(), at.1.round());
        }
        if let Some(image) = pic.and_then(|p| self.image(t, p, if (size - whole).abs() < 0.01 { whole } else { (size / STEP).ceil() * STEP } as u32)) {
            return gfx::rounded_image(t, &image, at.0, at.1, size, 0.0, alpha);
        }
        self.ink(0x3A3A3C, alpha);
        self.round_box(t, brush, r, 8.0);
        self.ink(0xFFFFFF, 0.9 * alpha);
        let letter: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
        self.gfx.text(t, &letter, &self.gfx.fonts.ring_value, r, brush);
    }
}

#[cfg(test)]
#[path = "tests/sheet.rs"]
pub(crate) mod tests;
