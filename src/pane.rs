//! What Alt+Tab's wall (wall.rs) and Windows+Tab's overview (overview.rs) are both made of: a window over
//! everything with what's behind it frosted, live pictures of windows on it, flat or bent round a
//! wall, and springs. Windows' own window manager draws and moves all of it (behind.rs has the calls):
//! it's told once where to go, and works out every frame by itself, however busy we are. So nothing
//! of it is in our memory, and no thread of ours draws.
//!
//! A picture of a window that's off the screen stays empty; one that's minimised has what was in it last.

use super::*;
use behind::{Frost, Maker};
use sheet::Sheet;
use windows::core::{Interface, HSTRING};
use windows::Foundation::{IReference, PropertyValue};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionBorderMode, CompositionObject, CompositionPropertySet, CompositionRoundedRectangleGeometry, ContainerVisual, ShapeVisual, SpriteVisual, Visual};
use windows::UI::Color;
use windows_numerics::{Matrix4x4, Vector3};

/// The wall, in widths of a card: how round it is, and how far away you are.
pub(crate) const ROUND: f32 = 1.667;
pub(crate) const AWAY: f32 = 3.293;
/// From one card to the next, and what of that is card.
pub(crate) const STEP: f32 = 36.5 / 180.0 * std::f32::consts::PI;
pub(crate) const WIDE: f32 = 1.0 / ROUND;
/// Cards are made this much larger than the one in the middle is, as those at the sides are nearer.
const SHARP: f32 = 1.5;
/// Each strip goes this far under the next, px: no line shows between them.
pub(crate) const UNDER: i32 = 2;
/// How dark the frosted glass is, and the cards at the sides.
const DIM: f32 = 0.32;
const SHADE: f32 = 0.45;
/// Dark shades are few, and as large and soft as in frosted glass each shows its edge: a grain this strong (of 255),
/// too fine to see, breaks them up. It's in tiles so large, px. (Also over the glass of all other windows: `fill_shape`.)
pub(crate) const GRAIN: u32 = 5;
pub(crate) const TILE: i32 = 256;

/// One tile of it, pixel after pixel.
pub(crate) fn grain() -> impl FnMut() -> u32 {
    grain_of(GRAIN)
}

/// The same this strong, of 255.
pub(crate) fn grain_of(most: u32) -> impl FnMut() -> u32 {
    let mut any = 0x2545_F491u32;
    move || {
        // Each colour by itself, and never more than what covers it.
        any ^= any << 13;
        any ^= any >> 17;
        any ^= any << 5;
        [0, 8, 16].iter().fold(most << 24, |p, at| p | (((any >> (at + 4)) % (most + 1)) << at))
    }
}

// ---- Where things are on a wall

/// A point of the wall, `t` round it (0: straight ahead): how far to the side, and how much smaller things
/// are there than right in front of you. `card`: how wide one is, px.
pub(crate) fn point(t: f32, card: f32) -> (f32, f32) {
    (ROUND * card * t.sin(), 1.0 - ROUND * (1.0 - t.cos()) / AWAY)
}

/// Where the strip of a card goes that's from `a` to `b` round the wall, for one straight ahead: `flat` is how
/// large it is as made, `card` how large a card is. In px from the middle, and towards you.
pub(crate) fn bent(a: f32, b: f32, flat: (f32, f32), card: (f32, f32)) -> Matrix4x4 {
    let r = ROUND * card.0;
    let spot = |t: f32| (r * t.sin(), r * (1.0 - t.cos()));
    let ((x0, z0), (x1, z1)) = (spot(a), spot(b));
    Matrix4x4 {
        M11: (x1 - x0) / flat.0, M12: 0.0, M13: (z1 - z0) / flat.0, M14: 0.0,
        M21: 0.0, M22: card.1 / flat.1, M23: 0.0, M24: 0.0,
        M31: 0.0, M32: 0.0, M33: 1.0, M34: 0.0,
        M41: x0, M42: -card.1 / 2.0, M43: z0, M44: 1.0,
    }
}

/// What's nearer is larger; the middle of the wall comes to `at`.
pub(crate) fn seen_from(at: (f32, f32), card: f32) -> Matrix4x4 {
    let d = -1.0 / (AWAY * card);
    Matrix4x4 {
        M11: 1.0, M12: 0.0, M13: 0.0, M14: 0.0,
        M21: 0.0, M22: 1.0, M23: 0.0, M24: 0.0,
        M31: at.0 * d, M32: at.1 * d, M33: 0.0, M34: d,
        M41: at.0, M42: at.1, M43: 0.0, M44: 1.0,
    }
}

/// So many cards away one is past the screen's side, if a card is `part` of the screen wide. They wait
/// there, however far it is to them, and what goes round changes sides there.
pub(crate) fn past(part: f32) -> f32 {
    let gone = |d: f32| {
        let (x, w) = point(d * STEP - WIDE / 2.0, part);
        w < 0.05 || x / w > 0.5
    };
    [2.0, 2.5, 3.0, 3.5].into_iter().find(|d| gone(*d)).unwrap_or(4.0)
}

/// So many places a wall has that goes round without an end: with few cards each is there more than once,
/// or one would jump from side to side in sight. One alone doesn't turn.
pub(crate) fn places(n: usize, past: f32) -> usize {
    if n < 2 { n } else { n * (2.0 * past / n as f32).ceil().max(1.0) as usize }
}

/// How many cards on from the middle that place is, the shorter way round. One alone is there wherever the
/// wall has turned to: the others may have been closed.
pub(crate) fn away(i: usize, pos: f32, places: usize) -> f32 {
    let (d, n) = (i as f32 - pos, places.max(1) as f32);
    d - n * (d / n).round()
}

/// The same as Windows works it out, each frame.
pub(crate) fn away_then(i: usize, places: usize) -> String {
    let d = format!("({:?} - s.pos)", i as f32);
    format!("({d} - {n:.1} * Round({d} / {n:.1}))", n = places.max(1) as f32)
}

/// What of a window goes where on its card, px. It fills it, less what sticks out: at the sides alike, and
/// at the bottom. A small one, or one of quite another shape, is in the middle of it, whole.
pub(crate) fn fitted((w, h): (f32, f32), (cw, ch): (f32, f32)) -> (RECT, RECT) {
    let r = |x: f32, y: f32, w: f32, h: f32| RECT { left: x.round() as i32, top: y.round() as i32, right: ((x + w).round() as i32).max(x.round() as i32 + 1), bottom: ((y + h).round() as i32).max(y.round() as i32 + 1) };
    let (w, h) = (w.max(1.0), h.max(1.0));
    let fill = (cw / w).max(ch / h);
    let (sw, sh) = (cw / fill, ch / fill);
    if fill <= 1.0 && sw * sh >= 0.6 * w * h {
        return (r((w - sw) / 2.0, 0.0, sw, sh), r(0.0, 0.0, cw, ch));
    }
    let k = (cw / w).min(ch / h).min(1.0);
    (r(0.0, 0.0, w, h), r((cw - w * k) / 2.0, (ch - h * k) / 2.0, w * k, h * k))
}

/// What of `from`, a window's part that goes `to` there on its card, is on the strip that's `wide` from `left` on,
/// and where on that. None: nothing.
pub(crate) fn piece(from: RECT, to: RECT, left: i32, wide: i32) -> Option<(RECT, RECT)> {
    let (a, b) = (to.left.max(left), to.right.min(left + wide));
    if a >= b {
        return None;
    }
    let k = (from.right - from.left) as f32 / (to.right - to.left) as f32;
    let x = |v: i32| from.left + ((v - to.left) as f32 * k).round() as i32;
    let first = x(a).min(from.right - 1);
    Some((RECT { left: first, right: x(b).clamp(first + 1, from.right), ..from }, RECT { left: a - left, right: b - left, ..to }))
}

// ---- On the screen

pub(crate) fn colour(a: u8, grey: u8) -> Color {
    Color { A: a, R: grey, G: grey, B: grey }
}

/// `what` of `it` is always `how`, whatever `state` (`s`) is by then.
pub(crate) fn follows<T: Interface>(maker: &Maker, state: &CompositionPropertySet, it: &T, what: &str, how: &str) -> Result<()> {
    let rule = maker.c.CreateExpressionAnimationWithExpression(&HSTRING::from(how))?;
    rule.SetReferenceParameter(&HSTRING::from("s"), state)?;
    it.cast::<CompositionObject>()?.StartAnimation(&HSTRING::from(what), &rule)
}

/// A window that's only drawn on, for a pane to show.
pub(crate) unsafe fn drawn_only(size: (i32, i32)) -> Result<Sheet> {
    let mut sheet = Sheet::new(w!("OpenNotchWallWords"), dock_view::strip_proc, WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?;
    let yes = windows::core::BOOL(1);
    DwmSetWindowAttribute(sheet.hwnd, DWMWA_CLOAK, (&raw const yes).cast(), 4)?;
    sheet.fit(size)?;
    let _ = ShowWindow(sheet.hwnd, SW_SHOWNA);
    Ok(sheet)
}

/// How large Windows' picture of it is.
pub(crate) unsafe fn size_of(pane: HWND, window: HWND) -> (f32, f32) {
    let Ok(thumb) = DwmRegisterThumbnail(pane, window) else { return (0.0, 0.0) };
    let size = DwmQueryThumbnailSourceSize(thumb).unwrap_or_default();
    let _ = DwmUnregisterThumbnail(thumb);
    (size.cx as f32, size.cy as f32)
}

/// A window that's still there so long after it was closed asks something.
pub(crate) const ASKS: Duration = Duration::from_millis(1200);

/// Tell a window to close, as its cross does. False if it can't be told: it runs as administrator.
pub(crate) unsafe fn shut(window: isize) -> bool {
    PostMessageW(Some(HWND(window as *mut _)), WM_SYSCOMMAND, WPARAM(SC_CLOSE as usize), LPARAM(0)).is_ok()
}

/// Is it still open? A Store app's window may only be put out of sight.
pub(crate) unsafe fn still_there(window: isize) -> bool {
    let (hwnd, mut cloaked) = (HWND(window as *mut _), 0u32);
    let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
    IsWindow(Some(hwnd)).as_bool() && IsWindowVisible(hwnd).as_bool() && cloaked == 0
}

/// A window's live picture, in one piece or as many as its card has strips: to be forgotten with this.
pub(crate) struct Picture(pub(crate) Vec<isize>);

impl Drop for Picture {
    fn drop(&mut self) {
        for number in self.0.drain(..) {
            // SAFETY: made with this, not used again.
            let _ = unsafe { DwmUnregisterThumbnail(number) };
        }
    }
}

/// Where a card is on a wall.
pub(crate) struct Bend<'a> {
    /// How many cards on from the middle, as Windows works it out (`away_then`).
    pub(crate) d: &'a str,
    pub(crate) past: f32,
    /// How far below the middle, px.
    pub(crate) row: f32,
    pub(crate) card: (f32, f32),
    /// So many strips it's made of. More than twelve can't be told from a curve.
    pub(crate) strips: usize,
}

pub(crate) struct Pane {
    pub(crate) hwnd: HWND,
    /// What everything's place follows: `on`, how much of it is there, and `pos`, where a wall is, in cards.
    pub(crate) state: CompositionPropertySet,
    /// What's on it, over the glass.
    pub(crate) all: ContainerVisual,
    /// The screen, and what of that is for windows.
    pub(crate) screen: RECT,
    pub(crate) work: RECT,
    /// How much faster than usual (Settings > Appearance).
    pub(crate) speed: f32,
    /// It covers all of the screen: the notch, the bar and the dock stay under it.
    whole: bool,
    _grain: Sheet,
    _frost: Option<Frost>,
    _target: DesktopWindowTarget,
    pub(crate) maker: Maker,
}

pub(crate) type Ring = (ShapeVisual, CompositionRoundedRectangleGeometry);

impl Drop for Pane {
    fn drop(&mut self) {
        // SAFETY: our own window, not used again.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
        if self.whole {
            window::hold_top(false);
        }
    }
}

impl App {
    /// On the notch's screen, all of it or only a `part`. Nothing can be seen of it yet. `keyboard`: it takes that;
    /// `fades`: what's on it does so with the glass.
    pub(crate) unsafe fn new_pane(&self, class: PCWSTR, proc: sheet::Proc, keyboard: bool, fades: bool, part: Option<RECT>) -> Result<Pane> {
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY), &mut info).ok()?;
        let m = part.unwrap_or(info.rcMonitor);
        let maker = Maker::new()?;
        let (c, instance) = (&maker.c, HINSTANCE::from(GetModuleHandleW(None)?));
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: class, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() }); // again: fails harmlessly
        let style = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOREDIRECTIONBITMAP | if keyboard { WINDOW_EX_STYLE(0) } else { WS_EX_NOACTIVATE };
        let hwnd = CreateWindowExW(style, class, w!("OpenNotch"), WS_POPUP, m.left, m.top, m.right - m.left, m.bottom - m.top, None, None, Some(instance), None)?;
        let made = || -> Result<_> {
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            behind::mark(hwnd);
            let target = c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)?;
            let state = c.CreatePropertySet()?;
            for name in ["pos", "on"] {
                state.InsertScalar(&HSTRING::from(name), 0.0)?;
            }
            // From the back: what's behind, frosted; how dark it is; and what's on it.
            let (root, back, all, dark) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateContainerVisual()?, c.CreateSpriteVisual()?);
            let size = Vector2 { X: (m.right - m.left) as f32, Y: (m.bottom - m.top) as f32 };
            for v in [root.cast::<Visual>()?, back.cast()?, all.cast()?, dark.cast()?] {
                v.SetSize(size)?;
            }
            let frost = Frost::new(&maker, hwnd, m).ok(); // without it it's only darker
            if let Some(frost) = &frost {
                // It's not quite solid, and what's behind the pane is sharp.
                let base = c.CreateSpriteVisual()?;
                base.SetSize(size)?;
                base.SetBrush(&c.CreateColorBrushWithColor(colour(255, 0))?)?;
                back.Children()?.InsertAtTop(&base)?;
                back.Children()?.InsertAtTop(&frost.visual()?)?;
            }
            let dim = if frost.is_some() { DIM } else { 0.9 };
            dark.SetBrush(&c.CreateColorBrushWithColor(colour((dim * 255.0) as u8, 0))?)?;
            back.Children()?.InsertAtTop(&dark)?;
            let grain = drawn_only((TILE, TILE))?;
            let mut next = self::grain();
            grain.dots(|_| next());
            grain.show(None, 1.0)?;
            let tile = c.CreateVisualSurface()?;
            tile.SetSourceVisual(&behind::drawn_on(&maker, grain.hwnd, rect(0.0, 0.0, TILE as f32, TILE as f32))?)?;
            tile.SetSourceSize(Vector2 { X: TILE as f32, Y: TILE as f32 })?;
            let grainy = c.CreateSurfaceBrushWithSurface(&tile)?;
            let (across, down) = ((m.right - m.left + TILE - 1) / TILE, (m.bottom - m.top + TILE - 1) / TILE);
            for i in 0..across * down {
                let v = c.CreateSpriteVisual()?;
                v.SetSize(Vector2 { X: TILE as f32, Y: TILE as f32 })?;
                v.SetOffset(Vector3 { X: (i % across * TILE) as f32, Y: (i / across * TILE) as f32, Z: 0.0 })?;
                v.SetBrush(&grainy)?;
                back.Children()?.InsertAtTop(&v)?;
            }
            root.Children()?.InsertAtTop(&back)?;
            root.Children()?.InsertAtTop(&all)?;
            follows(&maker, &state, if fades { &root } else { &back }, "Opacity", "Clamp(s.on, 0.0, 1.0)")?;
            if part.is_some() {
                // A card in its place, a little in from it.
                let (by, round) = (6.0 * self.dpi_scale, Vector2 { X: 10.0 * self.dpi_scale, Y: 10.0 * self.dpi_scale });
                root.SetClip(&c.CreateRectangleClipWithSidesAndRadius(by, by, size.X - by, size.Y - by, round, round, round, round)?)?;
            }
            target.SetRoot(&root)?;
            Ok((state, all, target, frost, grain))
        };
        match made() {
            Ok((state, all, target, frost, grain)) => {
                let whole = part.is_none();
                if whole {
                    window::hold_top(true);
                }
                Ok(Pane { hwnd, state, all, whole, screen: m, work: info.rcWork, speed: settings::SPEEDS[self.prefs.speed].1, _grain: grain, _frost: frost, _target: target, maker })
            }
            Err(e) => {
                let _ = DestroyWindow(hwnd);
                Err(e)
            }
        }
    }
}

impl Pane {
    pub(crate) fn size(&self) -> (f32, f32) {
        ((self.screen.right - self.screen.left) as f32, (self.screen.bottom - self.screen.top) as f32)
    }

    /// Here it is, over everything. `on` goes up from now.
    pub(crate) unsafe fn come(&self) -> Result<()> {
        self.maker.commit()?;
        let _ = ShowWindow(self.hwnd, SW_SHOWNA);
        let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        self.springs("on", 1.0, 0.0)
    }

    /// It goes: the pointer is for what's below it now. How long that takes, ms.
    pub(crate) unsafe fn go(&self) -> u32 {
        SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE) | WS_EX_TRANSPARENT.0 as isize);
        let _ = self.springs("on", 0.0, 0.0);
        (spring::WALL.response * 1400.0 / self.speed) as u32
    }

    /// How long a spring's period is, as Windows counts it: a turn by one radian, not all the way round.
    fn period(&self) -> windows::Foundation::TimeSpan {
        Duration::from_secs_f32(spring::WALL.response / std::f32::consts::TAU / self.speed).into()
    }

    /// Windows moves that of `state` there by itself, from where it is.
    pub(crate) fn springs(&self, what: &str, to: f32, speed: f32) -> Result<()> {
        self.spring_of(&self.state, what, to, speed)?;
        // SAFETY: only says that it may begin.
        unsafe { self.maker.commit() }
    }

    /// A white line round what's chosen; it can't be seen yet.
    pub(crate) unsafe fn new_ring(&self, thick: f32) -> Result<Ring> {
        let (c, (w, h)) = (&self.maker.c, self.size());
        let (shape, line) = (c.CreateShapeVisual()?, c.CreateRoundedRectangleGeometry()?);
        shape.SetSize(Vector2 { X: w, Y: h })?;
        let drawn = c.CreateSpriteShapeWithGeometry(&line)?;
        drawn.SetStrokeBrush(&c.CreateColorBrushWithColor(colour(255, 255))?)?;
        drawn.SetStrokeThickness(thick)?;
        shape.Shapes()?.Append(&drawn)?;
        shape.SetOpacity(0.0)?;
        Ok((shape, line))
    }

    /// It goes there, `by` px around it, or away.
    pub(crate) unsafe fn ring_round(&self, (shape, line): &Ring, to: Option<D2D_RECT_F>, by: f32, round: f32) -> Result<()> {
        let Some(r) = to else { return self.spring_of(shape, "Opacity", 0.0, 0.0) };
        line.SetCornerRadius(Vector2 { X: round, Y: round })?;
        let (at, size) = (Vector2 { X: r.left - by, Y: r.top - by }, Vector2 { X: r.right - r.left + 2.0 * by, Y: r.bottom - r.top + 2.0 * by });
        if shape.Opacity()? == 0.0 {
            line.SetOffset(at)?;
            line.SetSize(size)?;
            return shape.SetOpacity(1.0);
        }
        for (what, to) in [("Offset.X", at.X), ("Offset.Y", at.Y), ("Size.X", size.X), ("Size.Y", size.Y)] {
            self.spring_of(line, what, to, 0.0)?;
        }
        self.spring_of(shape, "Opacity", 1.0, 0.0)
    }

    /// The same for a number of anything on it, to begin with the next commit.
    pub(crate) fn spring_of<T: Interface>(&self, it: &T, what: &str, to: f32, speed: f32) -> Result<()> {
        let spring = self.maker.c.CreateSpringScalarAnimation()?;
        spring.SetFinalValue(&PropertyValue::CreateSingle(to)?.cast::<IReference<f32>>()?)?;
        spring.SetInitialVelocity(speed)?;
        spring.SetDampingRatio(spring::WALL.damping_fraction)?;
        spring.SetPeriod(self.period())?;
        it.cast::<CompositionObject>()?.StartAnimation(&HSTRING::from(what), &spring)
    }

    /// The live picture of `window` as a card on a wall, on `within`: what turns, and what's on that, for names.
    pub(crate) unsafe fn bent_card(&self, within: &ContainerVisual, window: HWND, how: &Bend) -> Result<(Picture, ContainerVisual)> {
        let (c, n, d) = (&self.maker.c, how.strips, how.d);
        let strip = ((how.card.0 * SHARP / n as f32).round() as i32, (how.card.1 * SHARP).round() as i32);
        let flat = ((strip.0 * n as i32) as f32, strip.1 as f32);
        let (from, to) = fitted(size_of(self.hwnd, window), flat);
        let (paper, shade) = (c.CreateColorBrushWithColor(colour(255, 0x1C))?, c.CreateColorBrush()?);
        let darker = c.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("ColorLerp(none, most, Clamp(Abs{d} - 1.0, 0.0, 1.0))")))?;
        darker.SetReferenceParameter(&HSTRING::from("s"), &self.state)?;
        darker.SetColorParameter(&HSTRING::from("none"), colour(0, 0))?;
        darker.SetColorParameter(&HSTRING::from("most"), colour((SHADE * 255.0) as u8, 0))?;
        shade.StartAnimation(&HSTRING::from("Color"), &darker)?;
        // Each strip stays where it is on its card, and that turns about the middle of the wall.
        let (turns, card) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        turns.SetRotationAxis(Vector3 { X: 0.0, Y: 1.0, Z: 0.0 })?;
        turns.SetCenterPoint(Vector3 { X: 0.0, Y: 0.0, Z: ROUND * how.card.0 })?;
        follows(&self.maker, &self.state, &turns, "RotationAngle", &format!("{:?} * Clamp({d}, {:?}, {:?})", -STEP, -how.past, how.past))?;
        card.SetOffset(Vector3 { X: 0.0, Y: how.row, Z: 0.0 })?;
        turns.Children()?.InsertAtTop(&card)?;
        let all = card.Children()?;
        // On the strip that's the `j`th.
        let bend = |v: &Visual, j: usize, wide: i32| -> Result<()> {
            v.SetSize(Vector2 { X: wide as f32, Y: flat.1 })?;
            let at = |j: usize| WIDE * (j as f32 / n as f32 - 0.5);
            v.SetTransformMatrix(bent(at(j), at(j + 1), (strip.0 as f32, flat.1), how.card))?;
            if j == 0 || j + 1 == n {
                let round = |on: bool| if on { Vector2 { X: flat.0 * 0.05, Y: flat.0 * 0.05 } } else { Vector2::default() };
                let (l, r) = (round(j == 0), round(j > 0));
                v.SetClip(&c.CreateRectangleClipWithSidesAndRadius(0.0, 0.0, wide as f32, flat.1, l, r, r, l)?)?;
            }
            all.InsertAtTop(v)
        };
        let filled = |brush, j: usize, wide: i32| -> Result<SpriteVisual> {
            let v = c.CreateSpriteVisual()?;
            v.SetBrush(brush)?;
            bend(&v.cast()?, j, wide)?;
            Ok(v)
        };
        let wide = |j: usize| strip.0 + if j + 1 < n { UNDER } else { 0 };
        // Each strip has its own piece of the live picture. (All of it on a surface that every strip shows its
        // part of would be simpler, but Windows draws that anew for each: 64 frames a second then, not 170.)
        let mut picture = Picture(Vec::new());
        let mut pieces = Vec::new();
        for j in 0..n {
            let Some((part, at)) = piece(from, to, strip.0 * j as i32, wide(j)) else { continue };
            // One that can't be shown is an empty card with its name.
            if let Ok((shows, number)) = behind::picture(&self.maker, self.hwnd, window, part, (at.right - at.left, at.bottom - at.top)) {
                picture.0.push(number);
                shows.SetOffset(Vector3 { X: at.left as f32, Y: at.top as f32, Z: 0.0 })?;
                pieces.push((j, shows));
            }
        }
        // First all of the card, then all of the picture, then all of what darkens it: strip by strip, lines
        // would show between them, as edges are soft.
        if pieces.len() < n || to != (RECT { left: 0, top: 0, right: flat.0 as i32, bottom: strip.1 }) {
            for j in 0..n {
                filled(&paper, j, wide(j))?;
            }
        }
        for (j, shows) in pieces {
            let v = c.CreateContainerVisual()?;
            v.Children()?.InsertAtTop(&shows)?;
            bend(&v.cast()?, j, wide(j))?;
        }
        for j in 0..n {
            // It lets through what's below, so none may go under another, nor may their edges be soft.
            filled(&shade, j, strip.0)?.SetBorderMode(CompositionBorderMode::Hard)?;
        }
        within.Children()?.InsertAtTop(&turns)?;
        Ok((picture, card))
    }
}

#[cfg(test)]
#[path = "tests/pane.rs"]
mod tests;
