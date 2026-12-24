//! What the windows around the notch share (the top bar, its menus, the dock, Start): a
//! see-through window with its own pixels, the highlight that glides between their buttons,
//! and the notch's looks: black, curved where it meets the screen's edge, a soft coloured rim.

use super::*;
use spring::SpringConfig;

pub(crate) type Proc = extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// The highlight behind buttons, following the pointer.
const GLIDE: SpringConfig = spring::MOVE;
/// How strong it is.
const LIT: f32 = 0.14;
/// The rim: strokes just inside the edge (width, opacity), like the notch's own.
const RIM: [(f32, f32); 3] = [(1.0, 0.42), (3.5, 0.2), (7.5, 0.09)];

/// A window whose pixels we draw ourselves; empty ones let clicks through.
pub(crate) struct Sheet {
    pub(crate) hwnd: HWND,
    dc: HDC,
    bitmap: HBITMAP,
    pub(crate) size: (i32, i32),
}

impl Drop for Sheet {
    fn drop(&mut self) {
        // SAFETY: our own window and bitmap, not used again.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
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
        Ok(Sheet { hwnd, dc: CreateCompatibleDC(None), bitmap: HBITMAP::default(), size: (0, 0) })
    }

    /// Make room for this many pixels.
    pub(crate) unsafe fn fit(&mut self, size: (i32, i32)) -> Result<()> {
        if size == self.size {
            return Ok(());
        }
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: size.0, biHeight: -size.1, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(Some(self.dc), &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        SelectObject(self.dc, bitmap.into());
        if !self.bitmap.is_invalid() {
            let _ = DeleteObject(self.bitmap.into());
        }
        (self.bitmap, self.size) = (bitmap, size);
        Ok(())
    }

    /// Put its pixels on the screen, moved to `at`, as solid as `alpha`.
    pub(crate) unsafe fn show(&self, at: Option<(i32, i32)>, alpha: f32) -> Result<()> {
        let at = at.map(|(x, y)| POINT { x, y });
        let size = SIZE { cx: self.size.0, cy: self.size.1 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0) as u8, AlphaFormat: AC_SRC_ALPHA as u8 };
        UpdateLayeredWindow(self.hwnd, None, at.as_ref().map(|p| p as *const _), Some(&size), Some(self.dc), Some(&POINT::default()), COLORREF(0), Some(&blend), ULW_ALPHA)
    }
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
}

impl Glide {
    pub(crate) fn new() -> Glide {
        Glide { at: std::array::from_fn(|_| Spring::new(0.0)), on: Spring::new(0.0) }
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

    /// How lit it is, 0 to 1.
    pub(crate) fn strength(&self) -> f32 {
        (self.on.value / 100.0).clamp(0.0, 1.0)
    }

    /// True while it's moving.
    pub(crate) fn step(&mut self, dt: f32) -> bool {
        let moving = !self.on.is_settled() || !self.at.iter().all(Spring::is_settled);
        self.at.iter_mut().for_each(|s| s.step(dt));
        self.on.step(dt);
        moving
    }
}

/// Something at the screen's edge that hides until the pointer comes to that edge.
pub(crate) struct Hiding {
    /// How far away it is, 0 to 100.
    at: Spring,
    /// Seconds at the edge, or away from it.
    near: Option<f32>,
    idle: Option<f32>,
}

/// The pointer rests at the edge this long before what hides there comes out...
const EDGE_S: f32 = 0.12;
/// ...and this long elsewhere before it goes again.
const IDLE_S: f32 = 0.5;

impl Hiding {
    pub(crate) fn new() -> Hiding {
        Hiding { at: Spring::new(0.0), near: None, idle: None }
    }

    /// Come in from the edge, or go there now.
    pub(crate) fn slide(&mut self, on: bool) {
        (self.near, self.idle) = (None, None);
        if on && !self.hidden() {
            self.at = Spring::new(100.0);
        }
        self.at.set_target(if on { 0.0 } else { 100.0 }, if on { spring::APPEAR } else { spring::VANISH });
    }

    /// It has gone.
    pub(crate) fn gone(&self) -> bool {
        self.hidden() && self.at.is_settled()
    }

    /// 0: all there; 1: gone.
    pub(crate) fn away(&self) -> f32 {
        (self.at.value / 100.0).clamp(-0.1, 1.0)
    }

    /// Is it out of reach, but for its edge?
    pub(crate) fn hidden(&self) -> bool {
        self.at.target > 0.0
    }

    /// The pointer is at the edge, or left it.
    pub(crate) fn at_edge(&mut self, there: bool) {
        self.near = if there { self.near.or(Some(0.0)) } else { None };
    }

    /// `keep`: it's in use, or doesn't hide at all.
    pub(crate) fn follow(&mut self, keep: bool) {
        if keep {
            (self.idle, self.near) = (None, None);
            if self.at.target != 0.0 {
                self.at.set_target(0.0, spring::APPEAR);
            }
        } else if !self.hidden() {
            self.idle = self.idle.or(Some(0.0));
        }
    }

    /// True while it moves or waits.
    pub(crate) fn step(&mut self, dt: f32) -> bool {
        let moving = !self.at.is_settled() || self.near.is_some() || self.idle.is_some();
        self.at.step(dt);
        self.near = self.near.map(|t| t + dt);
        self.idle = self.idle.map(|t| t + dt);
        if self.near.is_some_and(|t| t >= EDGE_S) {
            self.near = None;
            self.at.set_target(0.0, spring::APPEAR);
            self.idle = Some(-0.6); // time to get from the edge to something in it
        }
        if self.idle.is_some_and(|t| t >= IDLE_S) {
            self.idle = None;
            self.at.set_target(100.0, spring::VANISH);
        }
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
        std::array::from_fn(|i| std::array::from_fn(|c| self.from[i][c] + (self.to[i][c] - self.from[i][c]) * k))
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
/// over that part. `None` for all of it unless they run smoothly into each other: over an edge
/// with separate things along it, such as a sidebar, a plain strip looks better than a smear.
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

pub(crate) fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v[v.len() / 2]
}

impl App {
    /// Fill a strip with its colours.
    pub(crate) unsafe fn draw_tone(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, tone: &Tone, size: (i32, i32)) {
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
        let stops: Vec<D2D1_GRADIENT_STOP> = colours.iter().enumerate().map(|(i, c)| D2D1_GRADIENT_STOP { position: (i as f32 + 0.5) / STOPS as f32, color: colour(*c) }).collect();
        let Ok(stops) = t.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
        let across = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: 0.0, Y: 0.0 }, endPoint: Vector2 { X: size.0 as f32, Y: 0.0 } };
        let Ok(paint) = t.CreateLinearGradientBrush(&across, None, &stops) else { return };
        paint.SetOpacity(solid);
        t.FillRectangle(&all, &paint);
    }

    /// Draw on a sheet, from empty.
    pub(crate) unsafe fn on_sheet(&self, sheet: &Sheet, draw: impl FnOnce(&ID2D1RenderTarget, &ID2D1Brush)) -> Result<()> {
        self.target.BindDC(sheet.dc, &RECT { left: 0, top: 0, right: sheet.size.0, bottom: sheet.size.1 })?;
        let t: ID2D1RenderTarget = self.target.clone().into();
        let brush: ID2D1Brush = self.brush.clone().into();
        t.BeginDraw();
        t.SetTransform(&Matrix3x2::identity());
        t.Clear(Some(&D2D1_COLOR_F::default()));
        draw(&t, &brush);
        t.EndDraw(None, None)
    }

    pub(crate) unsafe fn ink(&self, hex: u32, a: f32) {
        self.brush.SetColor(&rgb(hex, 1.0));
        self.brush.SetOpacity(a);
    }

    /// A filled rounded box; `radius` in design px.
    pub(crate) unsafe fn round_box(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, r: D2D_RECT_F, radius: f32) {
        let radius = (radius * self.dpi_scale).min((r.bottom - r.top) / 2.0);
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius }, brush);
    }

    pub(crate) unsafe fn draw_lit(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, glide: &Glide, radius: f32) {
        let on = glide.strength();
        if on > 0.01 {
            let [l, top, r, b] = [0, 1, 2, 3].map(|i| glide.at[i].value);
            self.ink(0xFFFFFF, LIT * on);
            self.round_box(t, brush, rect(l, top, r, b), radius);
        }
    }

    /// A free-standing panel: the notch's black with its coloured rim all the way round.
    pub(crate) unsafe fn draw_panel(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, r: D2D_RECT_F, radius: f32) {
        let s = self.dpi_scale;
        self.ink(0x000000, 1.0);
        self.round_box(t, brush, r, radius);
        let one = self.accent_now();
        let n = look::neighbour([one.r, one.g, one.b]);
        let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: one }, D2D1_GRADIENT_STOP { position: 1.0, color: D2D1_COLOR_F { r: n[0], g: n[1], b: n[2], a: 1.0 } }];
        let Ok(stops) = t.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: r.left, Y: r.top }, endPoint: Vector2 { X: r.right, Y: r.bottom } };
        let Ok(line) = t.CreateLinearGradientBrush(&props, None, &stops) else { return };
        for (width, a) in RIM {
            let inset = width * s / 2.0;
            line.SetOpacity(a);
            let radius = (radius * s - inset).max(0.0);
            t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(r.left + inset, r.top + inset, r.right - inset, r.bottom - inset), radiusX: radius, radiusY: radius }, &line, width * s, None);
        }
    }

    /// The notch's shape from x0 to x1, hanging `depth` px from the top of the sheet, or, given
    /// the sheet's height in `up`, standing on its bottom. `ends`: curve out at the left, right
    /// (not where it reaches the screen's corner).
    pub(crate) unsafe fn draw_island(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, (x0, x1): (f32, f32), depth: f32, ends: (bool, bool), up: Option<f32>) {
        let s = self.dpi_scale;
        let r = (MIN_CORNER * s).min(depth / 2.0);
        let out = SHOULDER * s;
        let p = |x: f32, y: f32| Vector2 { X: x, Y: up.map_or(y, |h| h - y) };
        let Ok(path) = self.factory.CreatePathGeometry() else { return };
        let Ok(sink) = path.Open() else { return };
        let k = BEZIER_CIRCLE;
        let curve = |a: Vector2, b: Vector2, c: Vector2| sink.AddBezier(&D2D1_BEZIER_SEGMENT { point1: a, point2: b, point3: c });
        if ends.0 {
            sink.BeginFigure(p(x0 - out, 0.0), D2D1_FIGURE_BEGIN_FILLED);
            curve(p(x0 - out + k * out, 0.0), p(x0, out - k * out), p(x0, out));
            sink.AddLine(p(x0, depth - r));
            curve(p(x0, depth - r + k * r), p(x0 + r - k * r, depth), p(x0 + r, depth));
        } else {
            sink.BeginFigure(p(x0, 0.0), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(p(x0, depth));
        }
        if ends.1 {
            sink.AddLine(p(x1 - r, depth));
            curve(p(x1 - r + k * r, depth), p(x1, depth - r + k * r), p(x1, depth - r));
            sink.AddLine(p(x1, out));
            curve(p(x1, out - k * out), p(x1 + out - k * out, 0.0), p(x1 + out, 0.0));
        } else {
            sink.AddLine(p(x1, depth));
            sink.AddLine(p(x1, 0.0));
        }
        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
        if sink.Close().is_ok() {
            self.ink(0x000000, 1.0);
            t.FillGeometry(&path, brush, None);
        }
    }

    /// An icon from Windows, or its app's first letter while there's none.
    pub(crate) unsafe fn draw_pic(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, pic: Option<&pics::Pic>, name: &str, r: D2D_RECT_F, alpha: f32) {
        let size = r.right - r.left;
        if let Some(image) = pic.and_then(|p| gfx::bitmap(t, &p.px, p.size).ok()) {
            return gfx::rounded_image(t, &image, r.left, r.top, size, 0.0, alpha);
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
mod tests;
