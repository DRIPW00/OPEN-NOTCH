//! The Clipboard page in the new look: a ring for each kind of thing you copied, lying on its side (user, 28 Dec 2026:
//! "can we combine drum and lanes? but horizontally"; the design is H in SESSION CONTEXTS/Clipboard designs.html). Left
//! and right spin the ring you're in, up and down go to another; that one opens up, the others stay slim, and each
//! remembers where you left it. What's kept, and how it's copied and pasted, is in clip.rs; Classic has its list there.
//!
//! Direct2D only turns things in the plane. A tile that has turned away is a shape through the points the eye sees
//! (`Eye::see`), and what's on it a picture, drawn once and laid on by the same matrix: the device context behind our
//! target takes one with perspective. The one in the middle at rest is laid on pixel by pixel, so it's sharp.

use super::*;
use clip::{Clip, Copied, Kind};
use look::kept;
use spring::MOVE;
use std::cell::Cell;
use windows::core::Interface;
use windows::Win32::Graphics::DirectWrite::{IDWriteTextFormat, DWRITE_MEASURING_MODE_NATURAL, DWRITE_TEXT_METRICS};
use windows_numerics::Matrix4x4;

/// You've stayed on one for a moment: a long text shows more of itself.
pub(crate) const RING_TIMER: usize = 36;
const STAY_MS: u32 = 600;

const NAMES: [&str; 4] = ["Pinned", "Text", "Images", "Links, files"];
/// Design px: the search and the buttons, a slim ring, the open one, and that with a long text.
const TOOLS: f32 = 32.0;
const SLIM: f32 = 32.0;
const OPEN: f32 = 112.0;
const MOST: f32 = 232.0;
const GAP: f32 = 8.0;
/// Room for a ring's name: beside it, or over it on the tall card.
const NAME_W: f32 = 80.0;
const NAME_H: f32 = 18.0;
/// Where the rings begin on the page.
const TOP: f32 = 8.0 + TOOLS + GAP;
/// How far away the eye is, and how far round a tile can still be seen: on the wide card, where they'd lie over each
/// other further on, and on the tall one.
const FAR: f32 = 1100.0;
const EDGE: (f32, f32) = (1.2, 1.32);
/// Around a text in its tile.
const IN: (f32, f32) = (15.0, 13.0);
const SLIM_ROUND: f32 = 11.0;
/// How solid a tile is, and the words on a slim one beside the middle.
const GROUND: f32 = 0.085;
const WORDS: f32 = 0.68;

/// Which ring is open, and which entry is in the middle of each.
#[derive(Default)]
pub(crate) struct Rings {
    /// None: the one with what was copied last.
    on: Option<usize>,
    /// Counted on without an end: from the last to the first is one further.
    at: [i32; 4],
    /// Another number, and they're where they are without moving there.
    fresh: u32,
    /// One was taken out: the others close up by this much, design px. (With a number of its own.)
    gap: (u32, f32),
    /// How tall the open one is, now that you've stayed on a long text. 0: as usual.
    tall: f32,
    /// What the wheel has turned that isn't a whole step yet.
    wheel: i32,
    /// A tile's picture was made in this frame: the next one waits for the next frame.
    made: Cell<bool>,
}

/// One entry as it stands on its ring.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Tile {
    /// Which of the ring's.
    j: usize,
    /// How far round it is, and how wide, design px.
    angle: f32,
    w: f32,
    alpha: f32,
    /// 1 in the middle, 0 from the next place on.
    near: f32,
}

/// Entries so wide on a ring with that radius, with number `pos` in the middle; `gap`: those right of it are that much
/// further away. It goes round: what comes to the end on one side fades there while it comes on the other, and at rest
/// each is there once. `edge`: how far round they can be seen.
fn around(widths: &[f32], pos: f32, r: f32, gap: f32, edge: f32) -> Vec<Tile> {
    /// Part of a step it takes to change sides.
    const FADE: f32 = 0.4;
    let n = widths.len();
    if n == 0 {
        return Vec::new();
    }
    let mut all = 0.0;
    let mids: Vec<f32> = widths.iter().map(|w| (all + w / 2.0, all += w + GAP).0).collect();
    let (i, part) = ((pos.floor() as i64).rem_euclid(n as i64) as usize, pos - pos.floor());
    let middle = mids[i] + part * ((widths[i] + widths[(i + 1) % n]) / 2.0 + GAP);
    let here = i as f32 + part;
    let mut out = Vec::new();
    for turn in if n == 1 { 0..=0 } else { -1..=1 } {
        for j in 0..n {
            let (step, half) = (j as f32 - here + (turn * n as i32) as f32, n as f32 / 2.0);
            let ends = if n == 1 { 1.0 } else { ((half + FADE - step) / FADE).min((step + half) / FADE).clamp(0.0, 1.0) };
            let away = mids[j] - middle + turn as f32 * all + if step > -0.5 { gap } else { 0.0 };
            let angle = away / r;
            let alpha = ends * ((edge - angle.abs()) / 0.14).clamp(0.0, 1.0) * angle.cos().max(0.15);
            if alpha > 0.01 {
                out.push(Tile { j, angle, w: widths[j], alpha, near: (1.0 - step.abs()).max(0.0) });
            }
        }
    }
    out.sort_by(|a, b| b.near.total_cmp(&a.near));
    out
}

/// A tile on its ring as the eye sees it, px. Its own middle is at (0, 0).
struct Eye(Matrix4x4);

impl Eye {
    /// `middle` of the ring, and how high the eye is.
    fn new(angle: f32, r: f32, far: f32, middle: (f32, f32), eye_y: f32) -> Eye {
        let (sin, cos) = angle.sin_cos();
        let k = 1.0 + r * (1.0 - cos) / far;
        Eye(Matrix4x4 {
            M11: cos + middle.0 * sin / far, M12: eye_y * sin / far, M13: 0.0, M14: sin / far,
            M21: 0.0, M22: 1.0, M23: 0.0, M24: 0.0,
            M31: 0.0, M32: 0.0, M33: 1.0, M34: 0.0,
            M41: middle.0 * k + r * sin, M42: eye_y * k + middle.1 - eye_y, M43: 0.0, M44: k,
        })
    }

    fn see(&self, x: f32, y: f32) -> Vector2 {
        let m = &self.0;
        let k = x * m.M14 + y * m.M24 + m.M44;
        Vector2 { X: (x * m.M11 + y * m.M21 + m.M41) / k, Y: (x * m.M12 + y * m.M22 + m.M42) / k }
    }

    /// The outline of a tile that large, with round corners.
    fn outline(&self, (w, h): (f32, f32), round: f32) -> Vec<Vector2> {
        const PARTS: usize = 6;
        let (x, y) = (w / 2.0 - round, h / 2.0 - round);
        [(x, -y, -1.0), (x, y, 0.0), (-x, y, 1.0), (-x, -y, 2.0)].into_iter().flat_map(|(x, y, from)| {
            (0..=PARTS).map(move |i| {
                let (sin, cos) = ((from + i as f32 / PARTS as f32) * std::f32::consts::FRAC_PI_2).sin_cos();
                self.see(x + round * cos, y + round * sin)
            })
        }).collect()
    }
}

/// A copied colour as it is: not one of ours that follows the cover.
fn plain(hex: u32) -> D2D1_COLOR_F {
    let [r, g, b] = [16, 8, 0].map(|s| (hex >> s & 0xFF) as f32 / 255.0);
    D2D1_COLOR_F { r, g, b, a: 1.0 }
}

fn between(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

impl App {
    // ---- What's on them

    /// Which ring an entry is on: what's pinned has its own.
    fn ring_of(&self, i: usize) -> usize {
        match self.clip_at(i).map(|c| c.kind) {
            _ if i < self.pins.len() => 0,
            Some(Kind::Picture | Kind::Colour(_)) => 2,
            Some(Kind::Link | Kind::Files) => 3,
            _ => 1,
        }
    }

    /// The numbers of those on each ring: all, or what's searched for.
    fn ring_rows(&self) -> [Vec<usize>; 4] {
        let low = self.clip_find.text.trim().to_lowercase();
        let mut rows: [Vec<usize>; 4] = Default::default();
        for (i, c) in self.pins.iter().chain(&self.clips).enumerate() {
            if low.is_empty() || c.clip.has(&low) {
                rows[self.ring_of(i)].push(i);
            }
        }
        rows
    }

    /// The rings there are: an empty one has no room, but one without a match keeps it.
    fn rings_there(&self) -> [bool; 4] {
        let mut there = [false; 4];
        (0..self.pins.len() + self.clips.len()).for_each(|i| there[self.ring_of(i)] = true);
        there
    }

    fn ring_on(&self, rows: &[Vec<usize>; 4]) -> usize {
        let last = || rows.iter().flatten().filter(|i| **i >= self.pins.len()).min().map(|i| self.ring_of(*i));
        self.rings.on.filter(|k| !rows[*k].is_empty()).or_else(last).unwrap_or(0)
    }

    /// The one in the middle of a ring.
    fn ring_mid(&self, rows: &[Vec<usize>; 4], k: usize) -> Option<usize> {
        let n = rows[k].len();
        (n > 0).then(|| rows[k][self.rings.at[k].rem_euclid(n as i32) as usize])
    }

    /// The one you're on.
    pub(crate) fn ring_chosen(&self) -> Option<usize> {
        let rows = self.ring_rows();
        self.ring_mid(&rows, self.ring_on(&rows))
    }

    // ---- Going about

    /// The page has come up.
    pub(crate) unsafe fn rings_opened(&mut self) {
        self.rings = Rings { fresh: self.rings.fresh + 1, gap: (self.rings.gap.0, 0.0), ..Default::default() };
        self.ring_moved();
    }

    /// Another one is in the middle.
    pub(crate) unsafe fn ring_moved(&mut self) {
        self.clip_done = false;
        self.rings.tall = 0.0;
        self.ring_keys(self.focus == Some(field::Focus::Find));
        SetTimer(Some(self.hwnd), RING_TIMER, STAY_MS, None);
        if self.hovered && self.page_kind() == Page::Clipboard {
            self.set_expanded(true);
        }
        self.redraw();
    }

    /// The keyboard is on the one in the middle: from now on (`search`: its box has it), or as before.
    fn ring_keys(&mut self, search: bool) {
        if search || matches!(self.key_at, Some(Action::Clip(_))) {
            self.key_at = self.ring_chosen().map(Action::Clip);
        }
    }

    /// Something was copied. You stay on the one you've gone to; if you haven't yet, the newest shows.
    pub(crate) unsafe fn ring_new(&mut self, change: impl FnOnce(&mut App)) {
        let was = self.ring_chosen().and_then(|i| self.clip_at(i)).map(|c| c.code);
        if self.rings.on.is_none() && self.rings.at == [0; 4] { change(self) } else { self.keep_rings(change) }
        if self.ring_chosen().and_then(|i| self.clip_at(i)).map(|c| c.code) != was {
            self.rings.tall = 0.0;
        }
        self.ring_keys(false);
    }

    /// ...and has been for a moment.
    pub(crate) unsafe fn ring_stays(&mut self) {
        let _ = KillTimer(Some(self.hwnd), RING_TIMER);
        let Some(c) = self.ring_chosen().and_then(|i| self.clip_at(i)) else { return };
        let tall = self.ring_needs(c);
        if self.hovered && self.fancy() && self.page_kind() == Page::Clipboard && tall > OPEN + 4.0 {
            self.rings.tall = tall;
            self.set_expanded(true);
            self.redraw();
        }
    }

    /// Spin the ring, or go to another. False if there's nothing that way.
    pub(crate) unsafe fn ring_step(&mut self, dx: i32, dy: i32) -> bool {
        let rows = self.ring_rows();
        let on = self.ring_on(&rows);
        if dx != 0 {
            if rows[on].len() < 2 {
                return false;
            }
            self.rings.at[on] += dx;
            self.rings.on = Some(on);
        } else {
            let mut k = on as i32 + dy;
            while (0..4).contains(&k) && rows[k as usize].is_empty() {
                k += dy;
            }
            if !(0..4).contains(&k) {
                return false;
            }
            self.rings.on = Some(k as usize);
        }
        self.ring_moved();
        true
    }

    /// That entry into the middle, by the shorter way.
    pub(crate) unsafe fn ring_to(&mut self, i: usize) {
        let (rows, k) = (self.ring_rows(), self.ring_of(i));
        let Some(j) = rows[k].iter().position(|r| *r == i) else { return };
        let (n, at) = (rows[k].len() as i32, self.rings.at[k]);
        let ahead = (j as i32 - at).rem_euclid(n);
        self.rings.at[k] = at + if ahead * 2 > n { ahead - n } else { ahead };
        self.rings.on = Some(k);
        self.ring_moved();
    }

    /// Something is searched for: what's found last is in front.
    pub(crate) unsafe fn rings_searched(&mut self) {
        (self.rings.on, self.rings.at) = (None, [0; 4]);
        self.rings.fresh += 1;
        self.ring_moved();
    }

    /// The entries change: each ring stays on the one it's on. If that's gone, the next takes its place.
    pub(crate) unsafe fn keep_rings(&mut self, change: impl FnOnce(&mut App)) {
        let rows = self.ring_rows();
        let on = self.ring_on(&rows);
        let were: [Option<Copied>; 4] = std::array::from_fn(|k| self.ring_mid(&rows, k).and_then(|i| self.clip_at(i)).cloned());
        let wide = were[on].as_ref().map_or(0.0, |c| self.ring_w(c, true) + GAP);
        change(self);
        let now = self.ring_rows();
        for k in 0..4 {
            let n = now[k].len() as i32;
            let place = were[k].as_ref().and_then(|c| now[k].iter().position(|i| self.clip_at(*i) == Some(c)));
            if place.is_none() && k == on && n > 0 {
                self.rings.gap = (self.rings.gap.0 + 1, wide);
            }
            self.rings.at[k] = place.map_or(if n > 0 { self.rings.at[k].rem_euclid(rows[k].len().max(1) as i32) % n } else { 0 }, |j| j as i32);
        }
        self.rings.on = Some(on);
        self.rings.fresh += 1;
    }

    /// Nothing has to close up: you went along with the one that's gone from there.
    pub(crate) fn rings_closed_up(&mut self) {
        self.rings.gap = (self.rings.gap.0 + 1, 0.0);
    }

    /// The wheel over the rings spins the open one. False: it's not over them, or there's nothing to spin.
    pub(crate) unsafe fn wheel_rings(&mut self, x: f32, y: f32, delta: i32) -> bool {
        let (s, half) = (self.dpi_scale, self.w_box() / 2.0);
        let top = self.page_down(Page::Clipboard) + TOP;
        let rows = if self.tall() { 2.0 } else { 1.0 } * (TOOLS + GAP); // of buttons, over and under them
        let there = rect(self.px_w as f32 / 2.0 - half * s, top * s, self.px_w as f32 / 2.0 + half * s, (top + self.rings_h() - rows) * s);
        if !self.hovered || self.page_kind() != Page::Clipboard || !contains(&there, x, y) {
            return false;
        }
        let rows = self.ring_rows();
        if rows[self.ring_on(&rows)].len() < 2 {
            return false;
        }
        self.rings.wheel += delta;
        let steps = self.rings.wheel / 120;
        self.rings.wheel -= steps * 120;
        if steps != 0 {
            self.ring_step(-steps, 0);
        }
        true
    }

    // ---- How large

    fn ring_h(&self) -> f32 {
        self.rings.tall.max(OPEN)
    }

    /// All of the page.
    pub(crate) fn rings_h(&self) -> f32 {
        let n = self.rings_there().iter().filter(|t| **t).count().max(1) as f32;
        let names = if self.tall() { n * NAME_H + GAP + TOOLS } else { 0.0 };
        TOOLS + GAP + self.ring_h() + (n - 1.0) * (SLIM + GAP) + names
    }

    /// How wide an entry's tile is, design px.
    fn ring_w(&self, c: &Copied, open: bool) -> f32 {
        let tall = self.tall();
        let line = || *c.wide.get_or_init(|| unsafe { self.gfx.measure(&c.line, &self.gfx.fonts.bubble_text) } / self.dpi_scale);
        let most = if tall { 230.0 } else { 256.0 };
        match (&c.clip, c.kind) {
            (Clip::Picture(p), _) => (if open { OPEN } else { SLIM }) * p.seen.view.w as f32 / p.seen.view.h as f32,
            (_, Kind::Colour(_)) => if open { 130.0 } else { 48.0 },
            _ if !open => (line() + 26.0).clamp(76.0, if tall { 156.0 } else { 196.0 }),
            (_, Kind::Text) => (line() * 1.2 + 2.0 * IN.0).clamp(150.0, most),
            _ => most,
        }
    }

    /// How tall the open tile has to be for all of its text.
    fn ring_needs(&self, c: &Copied) -> f32 {
        let (Clip::Text(text), Kind::Text | Kind::Code) = (&c.clip, c.kind) else { return OPEN };
        let wide = (self.ring_w(c, true) - 2.0 * IN.0) * self.dpi_scale;
        let mut m = DWRITE_TEXT_METRICS::default();
        // SAFETY: only measured.
        let known = unsafe { self.gfx.para(text, self.ring_font(c.kind), wide, 1e4).is_some_and(|l| l.GetMetrics(&mut m).is_ok()) };
        if known { (m.height / self.dpi_scale + 2.0 * IN.1).clamp(OPEN, MOST).ceil() } else { OPEN }
    }

    fn ring_font(&self, kind: Kind) -> &IDWriteTextFormat {
        if kind == Kind::Code { &self.gfx.fonts.code } else { &self.gfx.fonts.body }
    }

    // ---- Drawing

    /// What's on a tile, as a picture: drawn once, and gone with all that's drawn with (rest.rs). `ground`: with the tile
    /// itself. Making one takes a millisecond or two, so it's one a frame; none means not yet.
    unsafe fn ring_face(&self, t: &ID2D1RenderTarget, c: &Copied, open: bool, ground: bool, (w, h): (f32, f32)) -> Option<ID2D1Bitmap> {
        let (s, fonts) = (self.dpi_scale, &self.gfx.fonts);
        let id = kept(("clip", c.code, open, ground, w as u32, h as u32));
        if !self.pics.borrow().contains_key(&(id, 0)) && self.rings.made.replace(true) {
            self.fx_again();
            return None;
        }
        self.kept(id, 0, || {
            let on = t.CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width: w, height: h }), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE).ok()?;
            on.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let ink = on.CreateSolidColorBrush(&plain(0xFFFFFF), None).ok()?;
            on.BeginDraw();
            on.Clear(None);
            let write = |text: &str, font: &IDWriteTextFormat, r: D2D_RECT_F, a: f32| {
                ink.SetOpacity(a);
                if let Some(l) = self.gfx.para(text, font, (r.right - r.left).max(1.0), (r.bottom - r.top).max(1.0)) {
                    on.DrawTextLayout(Vector2 { X: r.left, Y: r.top }, &l, &ink, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
                }
            };
            let (left, top, right, bottom) = (IN.0 * s, IN.1 * s, w - IN.0 * s, h - IN.1 * s);
            let round = if open { head::TILE } else { SLIM_ROUND } * s;
            let all = D2D1_ROUNDED_RECT { rect: rect(0.0, 0.0, w, h), radiusX: round, radiusY: round };
            if ground {
                ink.SetOpacity(if open { GROUND } else { GROUND / WORDS });
                on.FillRoundedRectangle(&all, &ink);
                ink.SetOpacity(1.0);
            }
            match (&c.clip, c.kind) {
                (Clip::Picture(p), _) => {
                    let v = &p.seen.view;
                    let picture = gfx::picture(&on, v.px.as_ptr().cast(), v.w, v.h).ok()?;
                    let how = D2D1_BITMAP_BRUSH_PROPERTIES1 { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC };
                    let place = D2D1_BRUSH_PROPERTIES { opacity: 1.0, transform: Matrix3x2::scale(w / v.w as f32, h / v.h as f32) };
                    let paint = on.cast::<ID2D1DeviceContext>().ok()?.CreateBitmapBrush(&picture, Some(&how), Some(&place)).ok()?;
                    on.FillRoundedRectangle(&all, &paint);
                }
                (_, Kind::Colour(hex)) => {
                    ink.SetColor(&plain(hex));
                    on.FillRoundedRectangle(&all, &ink);
                    ink.SetColor(&plain(if theme::light(from_hex(hex)) > 0.4 { 0x000000 } else { 0xFFFFFF }));
                    if open {
                        write(&c.line, &fonts.title, rect(left, bottom - 20.0 * s, right, h), 1.0);
                    }
                }
                _ if !open => {
                    let r = rect(12.0 * s, 0.0, w - 10.0 * s, h);
                    let wide: Vec<u16> = c.line.encode_utf16().collect();
                    on.DrawText(&wide, &fonts.bubble_text, &r, &ink, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL);
                }
                (Clip::Text(text), Kind::Link) => {
                    write(&c.line, &fonts.title, rect(left, top, right, top + 21.0 * s), 1.0);
                    write(clip::link(text).1, &fonts.artist, rect(left, top + 24.0 * s, right, bottom), 0.72);
                }
                (Clip::Text(text), kind) => write(text.trim_end(), self.ring_font(kind), rect(left, top, right, bottom), 1.0),
                (Clip::Files(files), _) => {
                    // A sheet with what kind of file it is, and its name.
                    let paper = rect(left, top + 2.0 * s, left + 30.0 * s, top + 40.0 * s);
                    ink.SetOpacity(0.92);
                    on.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: paper, radiusX: 5.0 * s, radiusY: 5.0 * s }, &ink);
                    let name = shelf::file_name(&files[0]);
                    let kind = name.rsplit_once('.').map_or(String::new(), |n| n.1.to_uppercase());
                    ink.SetColor(&plain(0x1C1C1C));
                    let wide: Vec<u16> = kind.encode_utf16().take(4).collect();
                    on.DrawText(&wide, &fonts.badge, &rect(paper.left, paper.top + 18.0 * s, paper.right, paper.bottom), &ink, D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL);
                    ink.SetColor(&plain(0xFFFFFF));
                    let x = paper.right + 12.0 * s;
                    write(&name, &fonts.pill, rect(x, top, right, top + 36.0 * s), 1.0);
                    if files.len() > 1 {
                        write(&format!("and {} more", files.len() - 1), &fonts.bubble_text, rect(x, top + 38.0 * s, right, bottom), 0.72);
                    }
                }
            }
            on.EndDraw(None, None).ok()?;
            on.GetBitmap().ok()
        })
    }

    pub(crate) unsafe fn draw_rings(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        self.rings.made.set(false);
        let (s, w_box, tall) = (self.dpi_scale, self.w_box(), self.tall());
        let ox = self.px_w as f32 / 2.0 - w_box / 2.0 * s;
        let (at, y) = (|x: f32| ox + x * s, |v: f32| v * s);
        let fonts = &self.gfx.fonts;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let (rows, there) = (self.ring_rows(), self.rings_there());
        let on = self.ring_on(&rows);
        let chosen = self.ring_mid(&rows, on);
        let page_h = self.rings_h();

        // The box to search in, and away with what isn't pinned.
        self.stagger(t, 0);
        let pill = |r: D2D_RECT_F| t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(16.0), radiusY: y(16.0) }, brush);
        let (find, clear) = (Action::ClipFind, Action::ClipClear);
        let find_w = if tall { w_box - if self.clips.is_empty() { 0.0 } else { 40.0 } } else { 180.0 };
        let r = rect(at(0.0), y(8.0), at(find_w), y(40.0));
        let typing = self.focus == Some(field::Focus::Find);
        set(0xFFFFFF, 0.09 + 0.04 * self.hot(&find) + if typing { 0.05 } else { 0.0 });
        pill(r);
        set(0xFFFFFF, 0.6);
        self.gfx.icon(t, Icon::Search, at(17.0), y(24.0), y(12.0), brush);
        self.draw_field(t, brush, rect(at(32.0), r.top, r.right - 12.0 * s, r.bottom), &self.clip_find, "Search", typing, alpha);
        hits.push((r, find));
        let mut button = |action: Action, icon: Icon, x: f32, mid: f32, back: f32| {
            let (hot, half) = (self.hot(&action), 14.0 * self.give(&action));
            set(0xFFFFFF, back + 0.1 * hot);
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(x), Y: y(mid) }, radiusX: half * s, radiusY: half * s }, brush);
            set(0xFFFFFF, 0.7 + 0.3 * hot);
            self.gfx.icon(t, icon, at(x), y(mid), y(13.0), brush);
            hits.push((rect(at(x - 15.0), y(mid - 15.0), at(x + 15.0), y(mid + 15.0)), action));
        };
        if !self.clips.is_empty() {
            button(clear, Icon::Trash, find_w + 24.0, 24.0, 0.0);
        }

        // Which one you're on: where it's from, and what can be done with it.
        let mid = if tall { 8.0 + page_h - 16.0 } else { 24.0 };
        if let Some((i, c)) = chosen.and_then(|i| Some((i, self.clip_at(i)?))) {
            let copy = Action::Clip(i);
            let pinned = i < self.pins.len();
            button(Action::ClipRemove(i), Icon::Close, w_box - 64.0 - 22.0, mid, 0.1);
            button(Action::ClipPin(i), if pinned { Icon::PinSolid } else { Icon::Pin }, w_box - 64.0 - 54.0, mid, 0.1);
            let r = rect(at(w_box - 64.0), y(mid - 14.0), at(w_box), y(mid + 14.0));
            set(0xFFFFFF, 0.88 + 0.12 * self.hot(&copy));
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(14.0), radiusY: y(14.0) }, brush);
            set(0x000000, 1.0);
            self.gfx.text(t, if self.clip_done { "Copied" } else if self.clip_paste { "Paste" } else { "Copy" }, &fonts.label_center, r, brush);
            hits.push((r, copy));
            let about = match &c.clip {
                Clip::Picture(p) => format!("{} × {}", p.seen.size.0, p.seen.size.1),
                Clip::Files(f) if f.len() > 1 => format!("{} files", f.len()),
                _ => String::new(),
            };
            let facts = [about, c.from.clone(), claude::ago_text(when::unix_now(), c.at)].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join(", ");
            let left = if tall { 4.0 } else { find_w + if self.clips.is_empty() { 14.0 } else { 46.0 } };
            set(0xFFFFFF, 0.6);
            self.gfx.text(t, &facts, &fonts.time, rect(at(left), y(mid - 14.0), at(w_box - 64.0 - 74.0), y(mid + 14.0)), brush);
        }

        let Ok(dc) = t.cast::<ID2D1DeviceContext>() else { return hits };
        let left = if tall { 0.0 } else { NAME_W };
        let (middle, r) = ((left + w_box) / 2.0, (w_box - left) * 0.54);
        let full = self.fx_to(kept("ring full"), self.ring_h() / 100.0, self.ring_h() / 100.0, MOVE) * 100.0;
        let eye_y = y(TOP + (page_h - TOOLS - GAP) / 2.0);
        let none = rows.iter().all(Vec::is_empty);
        let gap = self.fx_to(kept(("ring gap", self.rings.gap.0)), 0.0, self.rings.gap.1 / 100.0, MOVE) * 100.0;
        let (mut top, mut tiles) = (TOP, Vec::new());
        for k in (0..4).filter(|k| there[*k] && !none) {
            let open = self.fx_to(kept(("ring open", k)), (on == k) as u8 as f32, (on == k) as u8 as f32, MOVE);
            let h = between(SLIM, full, open).max(8.0);
            self.stagger(t, 1 + k);
            set(0xFFFFFF, if rows[k].is_empty() { 0.25 } else { between(0.6, 1.0, open.clamp(0.0, 1.0)) });
            let name = if tall { rect(at(4.0), y(top), at(w_box), y(top + NAME_H)) } else { rect(at(3.0), y(top), at(NAME_W), y(top + h)) };
            self.gfx.text(t, NAMES[k], if on == k { &fonts.bubble_title } else { &fonts.bubble_text }, name, brush);
            top += if tall { NAME_H } else { 0.0 };

            let pos = self.fx_to(kept(("ring at", k, self.rings.fresh)), self.rings.at[k] as f32, self.rings.at[k] as f32, MOVE);
            let widths: Vec<f32> = rows[k].iter().filter_map(|i| self.clip_at(*i)).map(|c| between(self.ring_w(c, false), self.ring_w(c, true), open)).collect();
            let o = open.clamp(0.0, 1.0);
            for tile in around(&widths, pos, r, if on == k { gap } else { 0.0 }, if tall { EDGE.1 } else { EDGE.0 }) {
                let i = rows[k][tile.j];
                let Some(c) = self.clip_at(i) else { continue };
                let pick = Action::Clip(i);
                let size = ((tile.w * s).round(), (h * s).round());
                // At rest in the middle it's on whole pixels.
                let flat = tile.angle.abs() < 0.0015;
                let (cx, cy) = (at(middle), y(top + h / 2.0));
                let (cx, cy) = if flat { ((cx - size.0 / 2.0).round() + size.0 / 2.0, (cy - size.1 / 2.0).round() + size.1 / 2.0) } else { (cx, cy) };
                let eye = Eye::new(if flat { 0.0 } else { tile.angle }, r * s, FAR * s, (cx, cy), if tall { cy } else { eye_y }); // over the names there
                let round = between(SLIM_ROUND, head::TILE, o) * s;
                let hot = self.hot(&pick);
                let fill = |by: f32, width: Option<f32>| {
                    let (size, round) = ((size.0 - 2.0 * by, size.1 - 2.0 * by), round - by);
                    if flat {
                        let shape = D2D1_ROUNDED_RECT { rect: rect(cx - size.0 / 2.0, cy - size.1 / 2.0, cx + size.0 / 2.0, cy + size.1 / 2.0), radiusX: round, radiusY: round };
                        match width {
                            Some(w) => t.DrawRoundedRectangle(&shape, brush, w, None),
                            None => t.FillRoundedRectangle(&shape, brush),
                        }
                    } else {
                        self.gfx.shape(t, &eye.outline(size, round), width, brush);
                    }
                };
                // Pictures and colours fill their tile; words begin at its corner, and what goes past it isn't there.
                let painted = matches!(c.kind, Kind::Picture | Kind::Colour(_));
                let lay = |shown: &ID2D1Bitmap, face: (f32, f32), a: f32| {
                    let part = if painted { face } else { (face.0.min(size.0), face.1.min(size.1)) };
                    let (l, up) = (-size.0 / 2.0, -size.1 / 2.0);
                    let to = if painted { rect(l, up, -l, -up) } else { rect(l, up, l + part.0, up + part.1) };
                    let from = rect(0.0, 0.0, part.0, part.1);
                    let a = a * tile.alpha * alpha;
                    if flat {
                        dc.DrawBitmap(shown, Some(&rect(to.left + cx, to.top + cy, to.right + cx, to.bottom + cy)), a, D2D1_INTERPOLATION_MODE_LINEAR, Some(&from), None);
                    } else {
                        // Smooth where it's narrow. (The anisotropic one looks no better and takes 0.3 ms each.)
                        dc.DrawBitmap(shown, Some(&to), a, D2D1_INTERPOLATION_MODE_MULTI_SAMPLE_LINEAR, Some(&from), Some(&eye.0));
                    }
                };
                let words = between(WORDS, 1.0, tile.near);
                let face = |whole: bool| {
                    let h = if !whole { SLIM } else if chosen == Some(i) && !painted { self.ring_h() } else { OPEN };
                    ((self.ring_w(c, whole) * s).round(), (h * s).round())
                };
                // While its ring is open or slim it's one picture with its ground, in between two on a ground that grows.
                let (whole, lit) = (o > 0.5, 0.085 * o * tile.near + 0.05 * hot);
                let one = if painted || o > 0.001 && o < 0.999 || face(whole) != size { None } else { self.ring_face(t, c, whole, true, size) };
                if let Some(shown) = one {
                    lay(&shown, size, if whole { 1.0 } else { words });
                    if lit > 0.004 {
                        set(0xFFFFFF, lit * tile.alpha);
                        fill(0.0, None);
                    }
                } else {
                    if !painted {
                        set(0xFFFFFF, (GROUND + lit) * tile.alpha);
                        fill(0.0, None);
                    }
                    for (whole, a) in [(false, if painted { (o < 1.0) as u8 as f32 } else { (1.0 - o).powi(2) * words }), (true, if painted { o } else { o * o })] {
                        if a >= 0.01 {
                            if let Some(shown) = self.ring_face(t, c, whole, false, face(whole)) {
                                lay(&shown, face(whole), a);
                            }
                        }
                    }
                }
                if o * tile.near > 0.02 {
                    set(0xFFFFFF, 0.95 * o * tile.near * tile.alpha);
                    fill(s, Some(2.0 * s));
                }
                let (hw, hh) = (size.0 / 2.0, size.1 / 2.0);
                let corners = [(-hw, -hh), (hw, -hh), (hw, hh), (-hw, hh)].map(|(x, y)| eye.see(x, y));
                let side = |of: fn(f32, f32) -> f32, v: fn(&Vector2) -> f32| corners.iter().map(v).reduce(of).unwrap_or_default();
                if tile.alpha > 0.1 {
                    tiles.push((tile.near, (rect(side(f32::min, |p| p.X), side(f32::min, |p| p.Y), side(f32::max, |p| p.X), side(f32::max, |p| p.Y)), pick)));
                }
            }
            top += h + GAP;
        }
        if none {
            self.stagger(t, 1);
            set(0xFFFFFF, 0.6);
            self.gfx.text(t, "No results", &fonts.small_center, rect(at(left), y(TOP), at(w_box), y(8.0 + page_h - if tall { TOOLS } else { 0.0 })), brush);
        }
        // Where two boxes meet, the one nearer to the middle has it.
        tiles.sort_by(|a, b| b.0.total_cmp(&a.0));
        hits.extend(tiles.into_iter().map(|t| t.1));
        hits
    }
}

fn from_hex(hex: u32) -> [f32; 3] {
    let c = plain(hex);
    [c.r, c.g, c.b]
}

#[cfg(test)]
#[path = "tests/rings.rs"]
mod tests;
