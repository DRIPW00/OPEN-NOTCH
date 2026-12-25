//! Things off the screen: text out of anything (drag a box over it and Windows' own text
//! recognition reads it, on this PC), and the colour of a pixel, seen through a magnifier. Both
//! work on a still of the screen, in a window over all of it.

use super::*;
use sheet::Sheet;
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

pub(crate) const GRAB_TIMER: usize = 20;
/// The text is read (lparam: a Box<Read>).
pub(crate) const WM_READ: u32 = WM_APP + 47;
/// The card takes this long to be out of the picture.
const CARD_GONE_MS: u32 = 420;
/// How dark the rest gets.
const DIM: f32 = 0.45;
/// The magnifier: so many pixels each way, each so large (design px).
const CELLS: i32 = 17;
const CELL: f32 = 9.0;
/// Below it: the colour and its numbers.
const LABEL: f32 = 40.0;
/// Smaller boxes are clicks that slipped, px.
const LEAST: i32 = 6;

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum What {
    Text,
    Colour,
}

/// What was read; Err: why not.
pub(crate) type Read = std::result::Result<String, &'static str>;

pub(crate) struct Grab {
    what: What,
    sheet: Sheet,
    at: (i32, i32),
    /// The screen as it was: blue, green, red, solid.
    still: Vec<u32>,
    picture: Option<ID2D1Bitmap>,
    pointer: (i32, i32),
    /// Where the box began.
    from: Option<(i32, i32)>,
    lit: Spring,
    stale: bool,
    /// Where what follows the pointer was drawn, and whether the words were at the bottom.
    drawn: Option<(Option<RECT>, bool)>,
    front: HWND,
}

/// The box between two points, inside `size`: left, top, width, height.
fn between(a: (i32, i32), b: (i32, i32), size: (i32, i32)) -> (i32, i32, i32, i32) {
    let side = |a: i32, b: i32, most: i32| (a.min(b).clamp(0, most), a.max(b).clamp(0, most));
    let (x, y) = (side(a.0, b.0, size.0), side(a.1, b.1, size.1));
    (x.0, y.0, x.1 - x.0, y.1 - y.0)
}

/// Both of them, and what's between.
fn both(a: Option<RECT>, b: Option<RECT>) -> Option<RECT> {
    match (a, b) {
        (Some(a), Some(b)) => Some(RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) }),
        (a, b) => a.or(b),
    }
}

/// That part of a picture `wide` pixels wide.
fn cut(px: &[u32], wide: i32, (x, y, w, h): (i32, i32, i32, i32)) -> Vec<u32> {
    (y..y + h).flat_map(|row| &px[(row * wide + x) as usize..(row * wide + x + w) as usize]).copied().collect()
}

/// Twice as large, smoothly.
fn doubled(px: &[u32], w: usize, h: usize) -> Vec<u32> {
    let get = |x: usize, y: usize| px[y.min(h - 1) * w + x.min(w - 1)];
    let mix = |a: u32, b: u32| ((a ^ b) & 0xFEFE_FEFE) / 2 + (a & b);
    let mut out = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for down in [0, y + 1] {
            for x in 0..w {
                let (a, b) = if down == 0 { (get(x, y), get(x + 1, y)) } else { (mix(get(x, y), get(x, down)), mix(get(x + 1, y), get(x + 1, down))) };
                out.extend([a, mix(a, b)]);
            }
        }
    }
    out
}

/// Windows' text recognition, in your languages.
fn read(px: Vec<u32>, w: i32, h: i32) -> Read {
    let most = OcrEngine::MaxImageDimension().unwrap_or(2600) as i32;
    // Four times as large, small letters are read without a slip; as far as it fits.
    let (mut px, mut w, mut h) = (px, w, h);
    for _ in 0..2 {
        if w.max(h) * 2 <= most && w as i64 * h as i64 * 4 <= 32_000_000 {
            (px, w, h) = (doubled(&px, w as usize, h as usize), w * 2, h * 2);
        }
    }
    if w.max(h) > most {
        return Err("That's too large to read at once");
    }
    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|_| "Windows can't read text in your language yet")?;
    let lines = || -> Result<Vec<String>> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(&px.iter().flat_map(|p| p.to_le_bytes()).collect::<Vec<u8>>())?;
        let picture = SoftwareBitmap::CreateCopyFromBuffer(&writer.DetachBuffer()?, BitmapPixelFormat::Bgra8, w, h)?;
        engine.RecognizeAsync(&picture)?.join()?.Lines()?.into_iter().map(|l| Ok(l.Text()?.to_string())).collect()
    };
    let text = lines().map_err(|_| "Windows couldn't read that")?.join("\r\n");
    if text.trim().is_empty() { Err("No text there") } else { Ok(text) }
}

impl App {
    /// Start picking: at once, or as soon as the card is out of the way.
    pub(crate) unsafe fn start_grab(&mut self, what: What) {
        if self.grab.is_some() || self.fullscreen && self.game {
            return;
        }
        self.close_start(true); // the window you were in is the one to go back to
        self.close_menu(true);
        self.grab_what = what;
        let wait = if self.hovered { CARD_GONE_MS } else { 10 };
        self.pinned = false;
        if self.hovered {
            self.close_card();
        }
        SetTimer(Some(self.hwnd), GRAB_TIMER, wait, None);
    }

    pub(crate) unsafe fn open_grab(&mut self) {
        let _ = KillTimer(Some(self.hwnd), GRAB_TIMER);
        if self.grab.is_some() {
            return;
        }
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
            return;
        }
        let r = info.rcMonitor;
        let (at, size) = ((r.left, r.top), (r.right - r.left, r.bottom - r.top));
        let Some(mut still) = desk::part_of_screen(at.0, at.1, size.0, size.1) else { return };
        still.iter_mut().for_each(|p| *p |= 0xFF00_0000); // solid
        let Ok(mut sheet) = Sheet::new(w!("OpenNotchGrab"), grab_proc, WINDOW_EX_STYLE(0)) else { return };
        if sheet.fit(size).is_err() {
            return;
        }
        let front = GetForegroundWindow();
        let hwnd = sheet.hwnd;
        let mut lit = Spring::new(0.0);
        lit.set_target(100.0, spring::APPEAR);
        self.grab = Some(Grab { what: self.grab_what, sheet, at, still, picture: None, pointer: (p.x - at.0, p.y - at.1), from: None, lit, stale: true, drawn: None, front });
        window::hold_top(true); // the notch and the bar stay under it
        self.draw_grab(true);
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        keys::nudge();
        let _ = SetForegroundWindow(hwnd);
        self.start_animation();
    }

    pub(crate) unsafe fn close_grab(&mut self) {
        let Some(grab) = self.grab.take() else { return };
        window::hold_top(false);
        let _ = SetForegroundWindow(grab.front);
        drop(grab);
        stay_on_top(self.hwnd);
        self.check_covered();
    }

    /// Step its coming in; draw it if something about it changed.
    pub(crate) unsafe fn step_grab(&mut self, dt: f32) -> bool {
        let Some(grab) = &mut self.grab else { return false };
        let moving = !grab.lit.is_settled();
        grab.lit.step(dt);
        if moving || std::mem::take(&mut grab.stale) {
            self.draw_grab(moving);
            return true;
        }
        false
    }

    /// The words are near the top; at the bottom if the pointer is up there.
    fn words_low(&self, grab: &Grab) -> bool {
        (grab.pointer.1 as f32) < 130.0 * self.dpi_scale
    }

    /// Where the magnifier goes, without its label and edge.
    fn glass_at(&self, grab: &Grab) -> D2D_RECT_F {
        let s = self.dpi_scale;
        let (w, h) = (grab.sheet.size.0 as f32, grab.sheet.size.1 as f32);
        let (px, py) = (grab.pointer.0 as f32, grab.pointer.1 as f32);
        let (side, label, away) = ((CELL * s).round() * CELLS as f32, LABEL * s, 22.0 * s);
        let x = if px + away + side + 8.0 * s > w { px - away - side } else { px + away }.round();
        let y = if py + away + side + label + 8.0 * s > h { py - away - side - label } else { py + away }.round();
        rect(x, y, x + side, y + side)
    }

    /// What follows the pointer: the box or the magnifier, with some room.
    fn grab_moves(&self, grab: &Grab) -> Option<RECT> {
        let (s, size) = (self.dpi_scale, grab.sheet.size);
        let r = if grab.what == What::Colour {
            let r = self.glass_at(grab);
            rect(r.left, r.top, r.right, r.bottom + LABEL * s)
        } else {
            let (x, y, w, h) = between(grab.from?, grab.pointer, size);
            rect(x as f32, y as f32, (x + w) as f32, (y + h) as f32)
        };
        let by = 8.0 * s;
        let r = RECT { left: ((r.left - by) as i32).clamp(0, size.0), top: ((r.top - by) as i32).clamp(0, size.1), right: ((r.right + by) as i32).clamp(0, size.0), bottom: ((r.bottom + by) as i32).clamp(0, size.1) };
        (r.right > r.left && r.bottom > r.top).then_some(r)
    }

    /// `whole`: all of the screen is another one; else only what follows the pointer, as all of it
    /// takes longer than a frame.
    unsafe fn draw_grab(&mut self, whole: bool) {
        let Some(mut grab) = self.grab.take() else { return };
        if grab.picture.is_none() {
            let t: ID2D1RenderTarget = self.target.clone().into();
            grab.picture = gfx::picture(&t, grab.still.as_ptr().cast(), grab.sheet.size.0 as u32, grab.sheet.size.1 as u32).ok();
        }
        let (moves, low) = (self.grab_moves(&grab), self.words_low(&grab));
        let part = grab.drawn.filter(|d| !whole && d.1 == low).map(|d| both(d.0, moves));
        let all = RECT { left: 0, top: 0, right: grab.sheet.size.0, bottom: grab.sheet.size.1 };
        let done = match part {
            Some(None) => Ok(()), // nothing on it moves
            Some(Some(part)) => self.paint_grab(&grab, &part).and_then(|_| grab.sheet.show_part(&part)),
            None => self.paint_grab(&grab, &all).and_then(|_| grab.sheet.show(Some(grab.at), 1.0)),
        };
        grab.drawn = Some((moves, low));
        if done.is_err() {
            (grab.picture, grab.drawn) = (None, None); // the drawing surface may be a new one
        }
        self.grab = Some(grab);
    }

    unsafe fn paint_grab(&self, grab: &Grab, part: &RECT) -> Result<()> {
        let s = self.dpi_scale;
        let fonts = &self.gfx.fonts;
        let (w, h) = (grab.sheet.size.0 as f32, grab.sheet.size.1 as f32);
        let lit = (grab.lit.value / 100.0).clamp(0.0, 1.0);
        let brush: ID2D1Brush = self.brush.clone().into();
        let brush = &brush;
        grab.sheet.paint_part(&self.target, part, |t| {
            let Some(picture) = &grab.picture else { return };
            let all = rect(0.0, 0.0, w, h);
            t.DrawBitmap(picture, Some(&all), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None);
            if grab.what == What::Text {
                self.ink(0x000000, DIM * lit);
                t.FillRectangle(&all, brush);
                if let Some(from) = grab.from {
                    let (x, y, bw, bh) = between(from, grab.pointer, grab.sheet.size);
                    let r = rect(x as f32, y as f32, (x + bw) as f32, (y + bh) as f32);
                    t.DrawBitmap(picture, Some(&r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR, Some(&r));
                    self.ink(0xFFFFFF, 0.95);
                    let (by, round) = (1.5 * s, 4.0 * s);
                    t.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(r.left - by, r.top - by, r.right + by, r.bottom + by), radiusX: round, radiusY: round }, brush, by, None);
                }
            }
            // What to do, near the top; out of the way of what's being picked.
            let words = if grab.what == What::Text { "Drag a box over the text  ·  Esc to cancel" } else { "Click a colour to copy it  ·  Esc to cancel" };
            let wide = self.gfx.measure(words, &fonts.pill) + 36.0 * s;
            let top = if self.words_low(grab) { h - 110.0 * s } else { 60.0 * s };
            let r = rect((w - wide) / 2.0, top, (w + wide) / 2.0, top + 38.0 * s);
            self.ink(0x000000, 0.88 * lit);
            self.round_box(t, brush, r, 19.0);
            self.ink(0xFFFFFF, lit);
            self.gfx.text(t, words, &fonts.pill, rect(r.left + 18.0 * s, r.top, r.right, r.bottom), brush);
            if grab.what == What::Colour {
                self.paint_glass(t, brush, grab, picture, lit);
            }
        })
    }

    /// The magnifier beside the pointer, and what colour that is.
    unsafe fn paint_glass(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, grab: &Grab, picture: &ID2D1Bitmap, lit: f32) {
        let s = self.dpi_scale;
        let (px, py) = (grab.pointer.0 as f32, grab.pointer.1 as f32);
        let (cell, label, edge) = ((CELL * s).round(), LABEL * s, 5.0 * s);
        let r = self.glass_at(grab);
        let (x, y) = (r.left, r.top);
        self.ink(0x000000, 0.92 * lit);
        self.round_box(t, brush, rect(r.left - edge, r.top - edge, r.right + edge, r.bottom + label), 20.0);
        let half = (CELLS / 2) as f32;
        let place = Matrix3x2 { M11: cell, M12: 0.0, M21: 0.0, M22: cell, M31: x - (px - half) * cell, M32: y - (py - half) * cell };
        let how = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR };
        let about = D2D1_BRUSH_PROPERTIES { opacity: lit, transform: place };
        if let Ok(large) = t.CreateBitmapBrush(picture, Some(&how), Some(&about)) {
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 15.0 * s, radiusY: 15.0 * s }, &large);
        }
        let (cx, cy) = (x + half * cell, y + half * cell);
        for (hex, by, wide) in [(0x000000, 1.5, 3.0), (0xFFFFFF, 0.5, 1.5)] {
            self.ink(hex, 0.9 * lit);
            t.DrawRectangle(&rect(cx - by * s, cy - by * s, cx + cell + by * s, cy + cell + by * s), brush, wide * s, None);
        }
        let Some(c) = grab.colour() else { return };
        self.ink(c, lit);
        self.round_box(t, brush, rect(x + 6.0 * s, r.bottom + 9.0 * s, x + 28.0 * s, r.bottom + 31.0 * s), 7.0);
        self.ink(0xFFFFFF, lit);
        self.gfx.text(t, &format!("#{c:06X}"), &self.gfx.fonts.pill, rect(x + 38.0 * s, r.bottom, r.right, r.bottom + label), brush);
        self.ink(0xFFFFFF, 0.55 * lit);
        self.gfx.text(t, &format!("{} {} {}", c >> 16 & 0xFF, c >> 8 & 0xFF, c & 0xFF), &self.gfx.fonts.time_right, rect(x, r.bottom, r.right - 6.0 * s, r.bottom + label), brush);
    }

    unsafe fn grab_move(&mut self, at: (i32, i32)) {
        let Some(grab) = &mut self.grab else { return };
        if grab.pointer != at {
            (grab.pointer, grab.stale) = (at, true);
            self.start_animation();
        }
    }

    unsafe fn grab_down(&mut self, at: (i32, i32)) {
        self.grab_move(at);
        let Some(grab) = &mut self.grab else { return };
        if grab.what == What::Colour {
            let colour = grab.colour();
            self.close_grab();
            if let Some(c) = colour {
                let text = format!("#{c:06X}");
                if clip::copy_text(self.hwnd, &text) {
                    // A dark one would hardly be seen on black.
                    let shown = if (c >> 16 & 0xFF).max(c >> 8 & 0xFF).max(c & 0xFF) < 0x60 { 0xFFFFFF } else { c };
                    self.show_reply(Icon::Dropper, shown, format!("Copied {text}"), "Copied");
                }
            }
            return;
        }
        (grab.from, grab.stale) = (Some(at), true);
        SetCapture(grab.sheet.hwnd);
        self.start_animation();
    }

    unsafe fn grab_up(&mut self, at: (i32, i32)) {
        let Some(grab) = &mut self.grab else { return };
        let Some(from) = grab.from.take() else { return };
        let _ = ReleaseCapture();
        let part = between(from, at, grab.sheet.size);
        if part.2 < LEAST || part.3 < LEAST {
            grab.stale = true;
            return self.start_animation(); // not a box yet: try again
        }
        let (px, tell) = (cut(&grab.still, grab.sheet.size.0, part), self.hwnd.0 as isize);
        self.close_grab();
        let _ = std::thread::Builder::new().name("read".into()).spawn(move || unsafe {
            use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
            let _ = RoInitialize(RO_INIT_MULTITHREADED);
            let text = Box::into_raw(Box::new(read(px, part.2, part.3)));
            if PostMessageW(Some(HWND(tell as *mut _)), WM_READ, WPARAM(0), LPARAM(text as isize)).is_err() {
                drop(Box::from_raw(text));
            }
        });
    }

    /// The text has been read.
    pub(crate) unsafe fn on_read(&mut self, text: Read) {
        match text {
            Ok(text) if clip::copy_text(self.hwnd, &text) => {
                let first: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
                self.show_reply(Icon::Check, CAMERA_GREEN, format!("Copied: {first}"), "Copied");
            }
            Ok(_) => self.show_reply(Icon::Scan, DAY_RED, "Another app is using the clipboard".into(), "Busy"),
            Err(why) => self.show_reply(Icon::Scan, 0x8E8E93, why.to_string(), "Nothing"),
        }
    }
}

impl Grab {
    /// The colour under the pointer, 0xRRGGBB.
    fn colour(&self) -> Option<u32> {
        let (x, y) = self.pointer;
        ((0..self.sheet.size.0).contains(&x) && (0..self.sheet.size.1).contains(&y)).then(|| self.still[(y * self.sheet.size.0 + x) as usize] & 0xFF_FFFF)
    }
}

extern "system" fn grab_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        let (x, y) = window::mouse_pos(lparam);
        let at = (x as i32, y as i32);
        match msg {
            WM_MOUSEMOVE => drop(window::with_app(|app| app.grab_move(at))),
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => drop(window::with_app(|app| app.grab_down(at))),
            WM_LBUTTONUP => drop(window::with_app(|app| app.grab_up(at))),
            WM_RBUTTONUP => drop(window::with_app(|app| app.close_grab())),
            WM_KEYDOWN => {
                let by = match VIRTUAL_KEY(wparam.0 as u16) {
                    VK_ESCAPE => return window::with_app(|app| app.close_grab()).map_or(LRESULT(0), |_| LRESULT(0)),
                    VK_LEFT => (-1, 0),
                    VK_RIGHT => (1, 0),
                    VK_UP => (0, -1),
                    VK_DOWN => (0, 1),
                    _ => return LRESULT(0),
                };
                // A pixel at a time.
                let mut p = POINT::default();
                if GetCursorPos(&mut p).is_ok() {
                    let _ = SetCursorPos(p.x + by.0, p.y + by.1);
                }
            }
            WM_SETCURSOR => {
                if let Ok(cross) = LoadCursorW(None, IDC_CROSS) {
                    SetCursor(Some(cross));
                }
                return LRESULT(1);
            }
            // You went to another window.
            WM_ACTIVATE if wparam.0 & 0xFFFF == 0 => drop(window::with_app(|app| app.close_grab())),
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
#[path = "tests/grab.rs"]
mod tests;
