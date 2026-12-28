//! What our panels are made of, under all that's on them: black, or the grain over glass, and the two colours of a cover
//! going over into each other. Direct2D draws it where it has to, at the edges. All the rest is put together here and laid
//! under what's on the panel (canvas.rs): filling a window with a picture, and a layer as large as the window for what's
//! on it, took Direct2D most of a frame. The pixels are the same to the last bit, as it rounds the way anybody would
//! (tests/ground.rs goes through all there are).

use super::*;
use std::arch::x86_64::*;
use std::cell::{Cell, OnceCell};
use std::rc::Rc;

pub(crate) enum Fill {
    /// One colour, so solid.
    Plain(D2D1_COLOR_F, f32),
    /// The grain, so strong.
    Grain(u32),
    /// Two colours, so solid.
    Sweep(Sweep, At),
}

/// How a shape is at one of its ends.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct End {
    /// So far from there it's as wide as its box again, px.
    pub(crate) deep: f32,
    /// Its corners are round; else they flare out, beyond the box.
    pub(crate) round: bool,
}

/// The box a shape is in, px, before it's turned, and how it is at its upper and lower end.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Box_ {
    pub(crate) r: D2D_RECT_F,
    pub(crate) ends: [End; 2],
}

impl Box_ {
    /// The pixels in it, without those at its edge.
    pub(crate) fn inside(&self) -> RECT {
        let r = &self.r;
        RECT { left: r.left.ceil() as i32 + 1, top: r.top.ceil() as i32 + 1, right: r.right.floor() as i32 - 1, bottom: r.bottom.floor() as i32 - 1 }
    }

    /// How deep its corners go, whole px, above and below.
    pub(crate) fn deep(&self) -> [i32; 2] {
        self.ends.map(|e| e.deep.ceil() as i32 + 2)
    }

    /// How much further in than `inside` the pixels of row `y` begin that it covers whatever its curve is like.
    pub(crate) fn inset(&self, y: i32) -> i32 {
        let from = [y as f32 - self.r.top, self.r.bottom - y as f32 - 1.0];
        let one = |(end, d): (&End, f32)| {
            if !end.round || d >= end.deep || end.deep <= 0.0 {
                return 0;
            }
            // By a circle: any other corner of ours is fuller than one this deep.
            let up = end.deep - d.max(0.0);
            (end.deep - (end.deep * end.deep - up * up).max(0.0).sqrt() + 1.0).ceil() as i32
        };
        self.ends.iter().zip(from).map(one).max().unwrap_or(0)
    }
}

pub(crate) struct Ground {
    pub(crate) key: u64,
    pub(crate) shape: ID2D1Geometry,
    pub(crate) within: Box_,
    fills: Vec<Fill>,
    /// How often it was put together, and all of it as it came out, once it's known to stay: else there'd be
    /// another for each frame of something that grows.
    used: Cell<u32>,
    made: OnceCell<Vec<u32>>,
}

/// One colour going over into the other, from the top left corner of a box (left, top, wide, tall)
/// to the bottom right. They're mixed as light, or the middle would be darker than both; and each
/// pixel is rounded by a grain of its own (`dither`), or so slow a change would show as stripes.
pub(crate) struct Sweep {
    /// Where it begins, whole px, and how large it is.
    at: (i32, i32),
    size: (u32, u32),
    box_: [f32; 4],
    two: [[f32; 3]; 2],
    way: OnceCell<[[Vec<u16>; 3]; PARTS]>,
}

/// Every row is the same way from colour to colour, only begun a little further along. So that's worked out once, in
/// quarters of a pixel, 256 to a step of colour; and a frame has time for a window full of them.
const PARTS: usize = 4;

impl Sweep {
    /// Across the box `r`, and down as far as it's tall, from whole pixels: its grain stays where it is.
    pub(crate) fn new(r: &D2D_RECT_F, two: [[f32; 3]; 2]) -> Sweep {
        let (x, y) = (r.left.floor(), r.top.floor());
        let size = ((r.right - x).ceil().max(1.0) as u32, (r.bottom - y).ceil().max(1.0) as u32);
        Sweep { at: (x as i32, y as i32), size, box_: [r.left - x, r.top - y, r.right - r.left, r.bottom - r.top], two, way: OnceCell::new() }
    }

    pub(crate) fn key(&self, key: Key) -> Key {
        key.n((self.size.0 as u64) << 32 | self.size.1 as u64).f(&[self.at.0 as f32, self.at.1 as f32]).f(&self.box_).f(&self.two[0]).f(&self.two[1])
    }

    fn per_row(&self) -> f32 {
        self.box_[3] / self.box_[2].max(1.0) // px
    }

    fn way(&self) -> &[[Vec<u16>; 3]; PARTS] {
        self.way.get_or_init(|| {
            let [left, top, wide, tall] = self.box_;
            let whole = (wide * wide + tall * tall).max(1.0);
            let along = |x: f32, y: f32| ((x - left) * wide + (y - top) * tall) / whole;
            let long = self.size.0 as usize + (self.size.1 as f32 * self.per_row()) as usize + 2;
            let ends = self.two.map(|c| c.map(theme::to_light));
            std::array::from_fn(|part| {
                let mut to: [Vec<u16>; 3] = std::array::from_fn(|_| Vec::with_capacity(long));
                for i in 0..long {
                    let k = along(i as f32 + 0.5 + part as f32 / PARTS as f32, 0.5).clamp(0.0, 1.0);
                    let k = k * k * (3.0 - 2.0 * k); // no edge where it begins or ends
                    for (c, to) in to.iter_mut().enumerate() {
                        let v = ends[0][c] + (ends[1][c] - ends[0][c]) * k;
                        to.push((theme::from_light(v) * 255.0 * 256.0) as u16);
                    }
                }
                to
            })
        })
    }

    /// Its pixels in row `y` from `x` on, both from where it begins.
    fn row(&self, x: usize, y: usize, to: &mut [u32]) {
        use theme::{GRAIN, TILE};
        let from = (y as f32 * self.per_row() * PARTS as f32).round() as usize;
        let [r, g, b] = &self.way()[from % PARTS];
        let from = from / PARTS + x;
        let n = to.len();
        let (r, g, b) = (&r[from..from + n], &g[from..from + n], &b[from..from + n]);
        GRAIN.with(|grain| {
            let grain = &grain[y % TILE * TILE..][..TILE];
            // Up to where the grain begins again, and from there on in whole tiles.
            let mut done = 0;
            while done < n {
                let at = (x + done) % TILE;
                let m = (TILE - at).min(n - done);
                let (to, grain) = (&mut to[done..done + m], &grain[at..at + m]);
                let (r, g, b) = (&r[done..done + m], &g[done..done + m], &b[done..done + m]);
                let one = |v: u16, i: usize| ((v + grain[i]) >> 8) as u32; // 65280 and 255 is the most
                let eights = m / 8 * 8;
                for i in (0..eights).step_by(8) {
                    // SAFETY: eight of each from `i` on; every PC with 64 bits has these instructions.
                    unsafe {
                        let of = |v: &[u16]| _mm_loadu_si128(v[i..i + 8].as_ptr().cast());
                        let more = of(grain);
                        let lit = |v: &[u16]| _mm_srli_epi16(_mm_add_epi16(of(v), more), 8);
                        let (gb, ar) = (_mm_or_si128(lit(b), _mm_slli_epi16(lit(g), 8)), _mm_or_si128(lit(r), _mm_set1_epi16(0xFF00u16 as i16)));
                        let to = to[i..i + 8].as_mut_ptr().cast::<__m128i>();
                        _mm_storeu_si128(to, _mm_unpacklo_epi16(gb, ar));
                        _mm_storeu_si128(to.add(1), _mm_unpackhi_epi16(gb, ar));
                    }
                }
                for i in eights..m {
                    to[i] = 0xFF00_0000 | one(r[i], i) << 16 | one(g[i], i) << 8 | one(b[i], i);
                }
                done += m;
            }
        });
    }

    /// As a picture: all of it, or only what's in `part`, px before it's turned. And where that begins.
    unsafe fn picture(&self, t: &ID2D1RenderTarget, part: Option<&RECT>) -> Result<(ID2D1Bitmap, (f32, f32))> {
        let (w, h) = (self.size.0 as i32, self.size.1 as i32);
        let (mut l, mut top, mut r, mut b) = (0, 0, w, h);
        if let Some(p) = part {
            // At its edges it goes on as it ends there.
            (l, top) = ((p.left - self.at.0).clamp(0, w - 1), (p.top - self.at.1).clamp(0, h - 1));
            (r, b) = ((p.right - self.at.0).clamp(l + 1, w), (p.bottom - self.at.1).clamp(top + 1, h));
        }
        let wide = (r - l) as usize;
        let mut px = vec![0u32; wide * (b - top) as usize];
        px.chunks_exact_mut(wide).zip(top..).for_each(|(row, y)| self.row(l as usize, y as usize, row));
        let picture = gfx::picture(t, px.as_ptr().cast(), wide as u32, (b - top) as u32)?;
        Ok((picture, ((self.at.0 + l) as f32, (self.at.1 + top) as f32)))
    }
}

thread_local! {
    /// The grain over glass (pane.rs), so strong, as pixels.
    static TILES: RefCell<Vec<(u32, Rc<Vec<u32>>)>> = const { RefCell::new(Vec::new()) };
}

fn tile(much: u32) -> Rc<Vec<u32>> {
    TILES.with(|t| {
        let mut all = t.borrow_mut();
        if let Some(there) = all.iter().find(|t| t.0 == much) {
            return there.1.clone();
        }
        let mut next = pane::grain_of(much);
        let new = Rc::new((0..pane::TILE * pane::TILE).map(|_| next()).collect::<Vec<u32>>());
        if all.len() > 1 {
            all.clear(); // the slider is being dragged
        }
        all.push((much, new.clone()));
        new
    })
}

/// Nothing is drawn for a while.
pub(crate) fn rest() {
    TILES.take();
}

/// One colour as a pixel, multiplied by how solid it is.
fn pixel(c: &D2D1_COLOR_F, opacity: f32) -> u32 {
    let a = c.a * opacity;
    let one = |v: f32| (v * a * 255.0 + 0.5) as u32;
    ((a * 255.0 + 0.5) as u32) << 24 | one(c.r) << 16 | one(c.g) << 8 | one(c.b)
}

/// Four pixels as sixteen numbers, with room to multiply.
#[inline(always)]
unsafe fn wide(p: __m128i) -> (__m128i, __m128i) {
    (_mm_unpacklo_epi8(p, _mm_setzero_si128()), _mm_unpackhi_epi8(p, _mm_setzero_si128()))
}

/// `d` parts of 255 of each `v`, to the nearest.
#[inline(always)]
unsafe fn part_of(v: __m128i, d: __m128i) -> __m128i {
    let x = _mm_add_epi16(_mm_mullo_epi16(v, d), _mm_set1_epi16(128));
    _mm_srli_epi16(_mm_add_epi16(x, _mm_srli_epi16(x, 8)), 8)
}

/// The same as (v * d * 257 + 32768) / 65536: of those half way between two, it takes the lower one from 129 on.
#[inline(always)]
unsafe fn part_of_as_filled(v: __m128i, d: __m128i) -> __m128i {
    let (x, by) = (_mm_mullo_epi16(v, d), _mm_set1_epi16(257));
    _mm_add_epi16(_mm_mulhi_epu16(x, by), _mm_srli_epi16(_mm_mullo_epi16(x, by), 15))
}

/// Go through both by fours; what's left at the end is filled up with nothing.
#[inline(always)]
fn by_fours(below: &mut [u32], above: &[u32], each: impl Fn(__m128i, __m128i) -> __m128i) {
    let n = below.len().min(above.len());
    let (mut b, mut a) = (below[..n].chunks_exact_mut(4), above[..n].chunks_exact(4));
    // SAFETY: four pixels each; every PC with 64 bits has these instructions.
    let one = |b: &mut [u32], a: &[u32]| unsafe { _mm_storeu_si128(b.as_mut_ptr().cast(), each(_mm_loadu_si128(b.as_ptr().cast()), _mm_loadu_si128(a.as_ptr().cast()))) };
    for (b, a) in (&mut b).zip(&mut a) {
        one(b, a);
    }
    let (b, a) = (b.into_remainder(), a.remainder());
    if !b.is_empty() {
        let (mut under, mut on) = ([0u32; 4], [0u32; 4]);
        under[..b.len()].copy_from_slice(b);
        on[..a.len()].copy_from_slice(a);
        one(&mut under, &on);
        b.copy_from_slice(&under[..b.len()]);
    }
}

/// `above`, multiplied by how solid it is, laid over what's in `below`.
pub(crate) fn over(below: &mut [u32], above: &[u32]) {
    by_fours(below, above, |b, a| laid(b, a));
}

/// The same, put into `to`.
pub(crate) fn over_into(to: &mut [u32], below: &[u32], above: &[u32]) {
    let n = to.len().min(below.len()).min(above.len());
    let whole = n / 4 * 4;
    for i in (0..whole).step_by(4) {
        // SAFETY: four pixels each from `i` on, which all have; every PC with 64 bits has these instructions.
        unsafe {
            let (b, a) = (_mm_loadu_si128(below[i..i + 4].as_ptr().cast()), _mm_loadu_si128(above[i..i + 4].as_ptr().cast()));
            _mm_storeu_si128(to[i..i + 4].as_mut_ptr().cast(), laid(b, a));
        }
    }
    to[whole..n].copy_from_slice(&below[whole..n]);
    over(&mut to[whole..n], &above[whole..n]);
}

/// Four pixels over four others.
#[inline(always)]
fn laid(b: __m128i, a: __m128i) -> __m128i {
    // SAFETY: every PC with 64 bits has these instructions.
    unsafe {
        if _mm_movemask_epi8(_mm_cmpeq_epi8(a, _mm_setzero_si128())) == 0xFFFF {
            return b; // nothing there
        }
        let ((b0, b1), (a0, a1)) = (wide(b), wide(a));
        // How solid each is, for all four of its numbers.
        let solid = |v| _mm_shufflehi_epi16::<0xFF>(_mm_shufflelo_epi16::<0xFF>(v));
        let less = |v| _mm_sub_epi16(_mm_set1_epi16(255), solid(v));
        _mm_add_epi8(a, _mm_packus_epi16(part_of(b0, less(a0)), part_of(b1, less(a1))))
    }
}

/// A picture that stands still, and is as large as the window it's on: the screen as it was (grab.rs).
pub(crate) struct Still {
    pub(crate) px: Vec<u32>,
    pub(crate) wide: i32,
}

impl Still {
    /// Its pixels in row `y` from `x` on, with only so much of 255 left of them, and the rest black.
    pub(crate) fn row(&self, x: i32, y: i32, much: u8, to: &mut [u32]) {
        let from = &self.px[(y * self.wide + x) as usize..][..to.len()];
        if much == 255 {
            return to.copy_from_slice(from);
        }
        by_fours(to, from, |_, a| {
            // SAFETY: as above.
            unsafe {
                let ((a0, a1), much) = (wide(a), _mm_set1_epi16(much as i16));
                _mm_or_si128(_mm_packus_epi16(part_of(a0, much), part_of(a1, much)), _mm_set1_epi32(0xFF00_0000u32 as i32))
            }
        });
    }
}

/// What's solid itself, at some opacity, as the renderer fills it into an outline: each number of its colour, and how much
/// is left of what's below. Every step of it counts, or some come out one off.
pub(crate) struct At {
    opacity: f32,
    of: Box<[u32; 256]>,
    less: i16,
}

impl At {
    pub(crate) fn new(opacity: f32) -> At {
        let step = |v: f32| (v / 255.0 * opacity * 255.0).round_ties_even() as u32;
        At { opacity, of: Box::new(std::array::from_fn(|v| step(v as f32))), less: 255 - step(255.0) as i16 }
    }

    /// Lay `above` over it.
    fn over(&self, below: &mut [u32], above: &mut [u32]) {
        for p in above.iter_mut() {
            let v = *p as usize;
            *p = self.of[v & 0xFF] | self.of[v >> 8 & 0xFF] << 8 | self.of[v >> 16 & 0xFF] << 16 | self.of[v >> 24] << 24;
        }
        by_fours(below, above, |b, a| {
            // SAFETY: as above.
            unsafe {
                let ((b0, b1), less) = (wide(b), _mm_set1_epi16(self.less));
                _mm_add_epi8(a, _mm_packus_epi16(part_of_as_filled(b0, less), part_of_as_filled(b1, less)))
            }
        });
    }
}

impl Ground {
    pub(crate) fn new(key: Key, shape: ID2D1Geometry, within: Box_, fills: Vec<Fill>) -> Ground {
        Ground { key: key.0, shape, within, fills, used: Cell::new(0), made: OnceCell::new() }
    }

    fn sweep(&self) -> Option<&Sweep> {
        self.fills.iter().find_map(|f| if let Fill::Sweep(s, _) = f { Some(s) } else { None })
    }

    /// Its pixels in row `y` from `x` on, px before it's turned, as they were kept: `n` of them, all within its box.
    pub(crate) fn kept(&self, x: i32, y: i32, n: usize) -> Option<&[u32]> {
        let (all, s) = (self.made.get()?, self.sweep()?);
        let from = ((y - s.at.1) as usize) * s.size.0 as usize + (x - s.at.0) as usize;
        all.get(from..from + n)
    }

    /// The same, worked out.
    pub(crate) fn put_together(&self, x: i32, y: i32, to: &mut [u32]) {
        let mut row: Vec<u32> = Vec::new();
        for (i, fill) in self.fills.iter().enumerate() {
            match fill {
                Fill::Plain(c, a) => to.fill(pixel(c, *a)), // always the first
                Fill::Grain(much) => {
                    let (tile, n) = (tile(*much), pane::TILE as usize);
                    let line = &tile[y.rem_euclid(pane::TILE) as usize * n..][..n];
                    let mut done = 0;
                    while done < to.len() {
                        let at = (x + done as i32).rem_euclid(pane::TILE) as usize;
                        let m = (n - at).min(to.len() - done);
                        if i == 0 {
                            to[done..done + m].copy_from_slice(&line[at..at + m]);
                        } else {
                            over(&mut to[done..done + m], &line[at..at + m]);
                        }
                        done += m;
                    }
                }
                Fill::Sweep(s, solid) => {
                    let (x, y) = ((x - s.at.0) as usize, (y - s.at.1) as usize);
                    if solid.opacity >= 1.0 {
                        s.row(x, y, to);
                    } else {
                        row.resize(to.len(), 0);
                        s.row(x, y, &mut row);
                        solid.over(to, &mut row);
                    }
                }
            }
        }
    }

    /// It's about to be laid under something as large as `px`. The third time it's worth keeping: it stays as it is.
    pub(crate) fn wanted(&self, px: i64) {
        const LARGE: i64 = 40_000;
        let Some(s) = self.sweep().filter(|_| px > LARGE && self.made.get().is_none()) else { return };
        self.used.set(self.used.get() + 1);
        if self.used.get() > 2 {
            let wide = s.size.0 as usize;
            let mut all = vec![0u32; wide * s.size.1 as usize];
            all.chunks_exact_mut(wide).zip(s.at.1..).for_each(|(row, y)| self.put_together(s.at.0, y, row));
            let _ = self.made.set(all);
        }
    }

    /// So many pixels it holds on to.
    pub(crate) fn held(&self) -> usize {
        self.made.get().map_or(0, Vec::len)
    }

    /// By Direct2D. Only what's in `part` of the surface will be seen, if it's said.
    pub(crate) unsafe fn draw(&self, t: &ID2D1RenderTarget, plain: Option<&ID2D1SolidColorBrush>, at: &Matrix3x2, part: Option<&RECT>) {
        let how = |mode| D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: mode, extendModeY: mode, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR };
        for fill in &self.fills {
            match fill {
                Fill::Plain(c, a) => if let Some(plain) = plain {
                    plain.SetColor(c);
                    plain.SetOpacity(*a);
                    t.FillGeometry(&self.shape, plain, None);
                },
                Fill::Grain(much) => {
                    let grain = canvas::brush::<ID2D1BitmapBrush>(Key::new(31).n(*much as u64), (1.0, Matrix3x2::identity()), || {
                        t.CreateBitmapBrush(&gfx::bitmap(t, bytemuck(&tile(*much)), pane::TILE as u32)?, Some(&how(D2D1_EXTEND_MODE_WRAP)), None)
                    });
                    if let Ok(grain) = grain {
                        t.FillGeometry(&self.shape, &grain, None);
                    }
                }
                Fill::Sweep(s, solid) => {
                    let there = part.filter(|_| moved(at).is_some()).map(|p| {
                        let (x, y) = moved(at).unwrap_or_default();
                        RECT { left: p.left - x, top: p.top - y, right: p.right - x, bottom: p.bottom - y }
                    });
                    let paint = s.picture(t, there.as_ref()).and_then(|(picture, (x, y))| t.CreateBitmapBrush(&picture, Some(&how(D2D1_EXTEND_MODE_CLAMP)), Some(&D2D1_BRUSH_PROPERTIES { opacity: solid.opacity, transform: Matrix3x2::translation(x, y) })));
                    if let Ok(paint) = paint {
                        t.FillGeometry(&self.shape, &paint, None);
                    }
                }
            }
        }
    }
}

fn bytemuck(px: &[u32]) -> &[u8] {
    // SAFETY: the same memory, and any bytes will do.
    unsafe { std::slice::from_raw_parts(px.as_ptr().cast(), std::mem::size_of_val(px)) }
}

/// So many whole pixels, if that's all it does.
pub(crate) fn moved(m: &Matrix3x2) -> Option<(i32, i32)> {
    let whole = (m.M11, m.M12, m.M21, m.M22) == (1.0, 0.0, 0.0, 1.0) && m.M31.fract() == 0.0 && m.M32.fract() == 0.0 && m.M31.abs().max(m.M32.abs()) < 1e6;
    whole.then_some((m.M31 as i32, m.M32 as i32))
}

impl App {
    /// Fill a shape of ours: black, or in the cover's colours.
    pub(crate) unsafe fn fill_shape(&self, t: &Canvas, brush: &ID2D1Brush, what: &ID2D1Geometry, within: Box_) {
        let r = &within.r;
        self.ink(0x000000, glass::tint());
        // Liquid has its grain, and the colours, in itself.
        let (liquid, much) = (glass::liquid(), (pane::GRAIN * self.prefs.tuning.grain).div_ceil(50).max(1)); // never none: the pointer finds it by that
        let mut fills = Vec::with_capacity(3);
        fills.push(if glass::on() && !liquid { Fill::Grain(much) } else { Fill::Plain(self.brush.GetColor(), self.brush.GetOpacity()) });
        if glass::graphite() {
            fills.extend([Fill::Sweep(Sweep::new(r, theme::GRAPHITE), At::new(1.0)), Fill::Grain(much)]);
        }
        if let Some((two, on)) = theme::cover().filter(|_| !liquid) {
            fills.push(Fill::Sweep(Sweep::new(r, two), At::new(on * glass::colour_over())));
        }
        let key = fills.iter().fold(Key::new(50).of(what).f(&[r.left, r.top, r.right, r.bottom]), |k, f| match f {
            Fill::Plain(c, a) => k.n(1).f(&[c.r, c.g, c.b, c.a, *a]),
            Fill::Grain(much) => k.n(2).n(*much as u64),
            Fill::Sweep(s, solid) => s.key(k.n(3).f(&[solid.opacity])),
        });
        t.lay(canvas::ground(key, || Ground::new(key, what.clone(), within, fills)), r, brush);
    }
}

#[cfg(test)]
#[path = "tests/ground.rs"]
pub(crate) mod tests;
