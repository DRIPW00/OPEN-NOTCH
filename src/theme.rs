//! Settings > Music > Album art colours: while there's a song with a cover, everything of
//! ours is in the cover's colours. What was black runs from one of its two main colours to the
//! other, both deep enough to read white words on; boxes and buttons are a light tint of it, and
//! what has the page's own colour gets the cover's bright one. It fades from song to song, and
//! back to black. In the new look only.

use super::*;
use std::cell::Cell;

/// How much light the two may give off at most (of white's 1): white is 9 times as bright on the
/// first, and small print still 4.5 times.
const DEEP: [f32; 2] = [0.062, 0.022];

/// What everything is drawn in now.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Shades {
    /// 0: black, as without a theme; 1: all of it.
    on: f32,
    two: [[f32; 3]; 2],
    bright: [f32; 3],
}

const NONE: Shades = Shades { on: 0.0, two: [[0.0; 3]; 2], bright: [1.0; 3] };

thread_local! {
    static NOW: Cell<Shades> = const { Cell::new(NONE) };
    static FLOWN: Cell<f32> = const { Cell::new(0.0) };
}

pub(crate) fn on() -> bool {
    NOW.get().on > 0.0
}

fn between(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}

/// The same for a colour that turns into another over time: mixed as light, or the way there would be dull.
pub(crate) fn turning(a: [f32; 3], b: [f32; 3], k: f32) -> [f32; 3] {
    if a == b || k <= 0.0 { a } else if k >= 1.0 { b } else { between(a.map(to_light), b.map(to_light), k).map(from_light) }
}

/// Colours that only say whose page or dial it is follow the cover; those with a meaning (red, the
/// camera's green, the microphone's orange, a brand's) stay.
pub(crate) fn instead(hex: u32) -> Option<[f32; 3]> {
    let now = NOW.get();
    if now.on <= 0.0 || ![WIFI_BLUE, SHELF_BLUE, CPU_PINK, RAM_LIME, GPU_PURPLE, SSD_CYAN, timer::COLOUR, todo::COLOUR].contains(&hex) && prefs_rows::TABS.iter().all(|t| t.3 != hex) {
        return None;
    }
    Some(between([16, 8, 0].map(|s| (hex >> s & 0xFF) as f32 / 255.0), now.bright, now.on))
}

/// Graphite: from a little lighter to a little darker, as quiet as black.
const GRAPHITE: [[f32; 3]; 2] = [[0.142, 0.146, 0.155], [0.078, 0.080, 0.087]];

/// For Liquid: the colours that wander through it, and how far they have.
pub(crate) fn flows() -> ([[f32; 3]; 3], f32) {
    let now = NOW.get();
    ([now.two[0], now.two[1], now.bright.map(|v| v * 0.42)], FLOWN.get())
}

/// They go on while a song plays, `s` seconds. True if there are any.
pub(crate) fn flow(s: f32) -> bool {
    FLOWN.set((FLOWN.get() + s) % 6000.0);
    on()
}

/// What a grey turns into over the colours: this, as solid as the grey was light. Over black
/// that's the same grey, so nothing jumps as the theme comes.
pub(crate) fn tinted() -> [f32; 3] {
    let now = NOW.get();
    between([1.0; 3], now.bright, 0.3 * now.on)
}

/// How much light a colour gives off, white being 1.
pub(crate) fn light(c: [f32; 3]) -> f32 {
    0.2126 * to_light(c[0]) + 0.7152 * to_light(c[1]) + 0.0722 * to_light(c[2])
}

/// A little stronger, and no lighter than `most`.
fn deep(c: [f32; 3], most: f32) -> [f32; 3] {
    let grey = 0.21 * c[0] + 0.72 * c[1] + 0.07 * c[2];
    let mut c = c.map(|v| (grey + (v - grey) * 1.25).clamp(0.0, 1.0));
    for _ in 0..12 {
        let l = light(c);
        if l <= most {
            break;
        }
        c = c.map(|v| v * (most / l).powf(1.0 / 2.4));
    }
    c
}

/// The same colour, light enough to stand out on the deep ones.
fn lit(c: [f32; 3]) -> [f32; 3] {
    let c = look::readable(c);
    (0..=20).map(|k| between(c, [1.0; 3], k as f32 / 20.0)).find(|c| light(*c) >= 0.35).unwrap_or([1.0; 3])
}

/// A cover's two main colours, made deep, and the first of them bright. That's what most of it is;
/// the second is what's most unlike that. By sorting its pixels (blue, green, red, alpha) around a
/// few middles until those stay put.
pub(crate) fn colours_of(pixels: &[u8]) -> ([[f32; 3]; 2], [f32; 3]) {
    let all: Vec<[f32; 3]> = pixels.as_chunks::<4>().0.iter().map(|p| [p[2], p[1], p[0]].map(|v| v as f32 / 255.0)).collect();
    if all.is_empty() {
        return (NONE.two, NONE.bright);
    }
    let far = |a: [f32; 3], b: [f32; 3]| (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f32>();
    let seen: Vec<[f32; 3]> = all.iter().map(|c| as_seen(*c)).collect();
    // The first middle is any pixel; each other is the one furthest from those there are.
    let mut mids = vec![all.len() / 2];
    while mids.len() < 4 {
        let least = |p: usize| mids.iter().map(|m| far(seen[p], seen[*m])).fold(f32::MAX, f32::min);
        mids.push((0..all.len()).max_by(|a, b| least(*a).total_cmp(&least(*b))).unwrap_or(0));
    }
    let mut mids: Vec<[f32; 3]> = mids.into_iter().map(|i| all[i]).collect();
    let mut count = [0.0f32; 4];
    for _ in 0..8 {
        let mut sums = [[0.0f32; 3]; 4];
        count = [0.0; 4];
        let there: [[f32; 3]; 4] = std::array::from_fn(|i| as_seen(mids[i]));
        for (p, seen) in all.iter().zip(&seen) {
            let i = (0..4).min_by(|a, b| far(*seen, there[*a]).total_cmp(&far(*seen, there[*b]))).unwrap_or(0);
            count[i] += 1.0;
            (0..3).for_each(|c| sums[i][c] += p[c]);
        }
        for i in (0..4).filter(|i| count[*i] > 0.0) {
            mids[i] = sums[i].map(|v| v / count[i]);
        }
    }
    let strong = |c: [f32; 3]| c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2]);
    let best = |score: &dyn Fn(usize) -> f32| (0..4).max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(0);
    // A strong colour counts for more than a grey as large.
    let first = best(&|i| count[i] * (0.15 + strong(mids[i])));
    let second = best(&|i| if i == first { -1.0 } else { count[i].sqrt() * (0.1 + strong(mids[i])) * far(as_seen(mids[i]), as_seen(mids[first])).sqrt() });
    ([deep(mids[first], DEEP[0]), deep(mids[second], DEEP[1])], lit(mids[first]))
}

/// What a blend is of: how large, where its shape is in it, and its two colours.
type Blend = ((u32, u32), [u32; 4], [[u32; 3]; 2]);

thread_local! {
    /// The last few, or a still window would have it painted anew each time something on it changes.
    static BLENDS: RefCell<Vec<(Blend, Vec<u32>)>> = const { RefCell::new(Vec::new()) };
}

/// The grain, 0 to 255, over and over.
const TILE: usize = 128;
thread_local! {
    static GRAIN: Vec<u16> = (0..TILE * TILE).map(|i| (shadow::dither(i % TILE, i / TILE) * 256.0) as u16).collect();
}

/// Nothing is drawn for a while.
pub(crate) fn rest() {
    BLENDS.take();
}

/// One colour going over into the other, from the top left corner of a box (left, top, wide, tall)
/// to the bottom right. They're mixed as light, or the middle would be darker than both; and each
/// pixel is rounded by a grain of its own (`dither`), or so slow a change would show as stripes.
fn blend<R>(size: (u32, u32), at: [f32; 4], two: [[f32; 3]; 2], with: impl FnOnce(&[u32]) -> R) -> R {
    let key = (size, at.map(f32::to_bits), two.map(|c| c.map(f32::to_bits)));
    BLENDS.with(|b| {
        let mut all = b.borrow_mut();
        if let Some(i) = all.iter().position(|b| b.0 == key) {
            return with(&all[i].1);
        }
        // Every row is the same way from colour to colour, only begun a little further along. So
        // that's worked out once, in quarters of a pixel, 256 to a step of colour; and a frame has
        // time for a window full of them.
        const PARTS: usize = 4;
        let [left, top, wide, tall] = at;
        let whole = (wide * wide + tall * tall).max(1.0);
        let along = |x: f32, y: f32| ((x - left) * wide + (y - top) * tall) / whole;
        let per_row = tall / wide.max(1.0); // px
        let long = size.0 as usize + (size.1 as f32 * per_row) as usize + 2;
        let ends = two.map(|c| c.map(to_light));
        let way: [[Vec<u16>; 3]; PARTS] = std::array::from_fn(|part| {
            let mut to: [Vec<u16>; 3] = std::array::from_fn(|_| Vec::with_capacity(long));
            for i in 0..long {
                let k = along(i as f32 + 0.5 + part as f32 / PARTS as f32, 0.5).clamp(0.0, 1.0);
                let k = k * k * (3.0 - 2.0 * k); // no edge where it begins or ends
                for (c, to) in to.iter_mut().enumerate() {
                    let v = ends[0][c] + (ends[1][c] - ends[0][c]) * k;
                    to.push((from_light(v) * 255.0 * 256.0) as u16);
                }
            }
            to
        });
        let (w, h) = (size.0 as usize, size.1 as usize);
        let mut px = vec![0u32; w * h];
        GRAIN.with(|grain| {
            for (y, row) in px.chunks_exact_mut(w.max(1)).enumerate() {
                let from = (y as f32 * per_row * PARTS as f32).round() as usize;
                let [r, g, b] = &way[from % PARTS];
                let from = from / PARTS;
                let grain = &grain[y % TILE * TILE..][..TILE];
                for (i, row) in row.chunks_mut(TILE).enumerate() {
                    let from = from + i * TILE;
                    let n = row.len();
                    let (r, g, b, grain) = (&r[from..from + n], &g[from..from + n], &b[from..from + n], &grain[..n]);
                    for i in 0..n {
                        let one = |v: u16| ((v + grain[i]) >> 8) as u32; // 65280 and 255 is the most
                        row[i] = 0xFF00_0000 | one(r[i]) << 16 | one(g[i]) << 8 | one(b[i]);
                    }
                }
            }
        });
        if all.len() >= 3 {
            all.remove(0);
        }
        let done = with(&px);
        all.push((key, px));
        done
    })
}

fn from_light(v: f32) -> f32 {
    if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// A colour as the eye has it: how light, and how far to red or green and to yellow or blue. Two that look as unlike are as far
/// apart there, which red, green and blue don't do. (Björn Ottosson's OKLab, which is in the public domain.)
fn as_seen(c: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(to_light);
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s, 1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s, 0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s]
}

fn to_light(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// On its way from one song's colours to the next one's.
pub(crate) struct Theme {
    /// The cover they're from.
    of: Option<u64>,
    from: Shades,
    to: Shades,
    way: Spring,
    /// The card is on the move: the colours change once it's there.
    waits: bool,
}

impl Theme {
    pub(crate) fn new() -> Theme {
        NOW.set(NONE);
        Theme { of: None, from: NONE, to: NONE, way: Spring::new(100.0), waits: false }
    }

    /// True if there's somewhere to go.
    fn follow(&mut self, art: Option<&media::Art>) -> bool {
        let of = art.map(|a| a.key);
        if of == self.of {
            return false;
        }
        self.of = of;
        self.from = NOW.get();
        self.to = match art {
            Some(a) => Shades { on: 1.0, two: a.two, bright: a.bright },
            None => Shades { on: 0.0, ..self.from }, // out in the colours it has
        };
        if self.from.on <= 0.0 {
            self.from = Shades { on: 0.0, ..self.to }; // and in, in its own
        }
        self.way = Spring::new(0.0);
        self.way.set_target(100.0, spring::MOVE);
        true
    }

    /// True while the colours change.
    fn step(&mut self, dt: f32) -> bool {
        if self.way.is_settled() {
            return false;
        }
        self.way.step(dt);
        let (a, b, k) = (self.from, self.to, (self.way.value / 100.0).clamp(0.0, 1.0));
        NOW.set(if self.way.is_settled() { b } else { Shades { on: a.on + (b.on - a.on) * k, two: [0, 1].map(|i| turning(a.two[i], b.two[i], k)), bright: turning(a.bright, b.bright, k) } });
        true
    }
}

/// Colours along a strip, evenly spaced, as pixels: from middle to middle, each rounded by the grain, or so slow a change
/// shows as stripes.
pub(crate) fn along(colours: &[[f32; 3]], w: usize, h: usize) -> Vec<u32> {
    let n = colours.len();
    let mut px = vec![0xFF00_0000u32; w * h];
    let row: Vec<[u16; 3]> = (0..w).map(|x| {
        let at = ((x as f32 + 0.5) / w as f32 * n as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        let i = (at as usize).min(n.saturating_sub(2));
        between(colours[i], colours[(i + 1).min(n - 1)], at - i as f32).map(|v| (v.clamp(0.0, 1.0) * 255.0 * 256.0) as u16)
    }).collect();
    GRAIN.with(|grain| {
        for (y, line) in px.chunks_exact_mut(w.max(1)).enumerate() {
            let grain = &grain[y % TILE * TILE..][..TILE];
            for (x, (p, c)) in line.iter_mut().zip(&row).enumerate() {
                let one = |v: u16| ((v as u32 + grain[x % TILE] as u32) >> 8).min(255);
                *p = 0xFF00_0000 | one(c[0]) << 16 | one(c[1]) << 8 | one(c[2]);
            }
        }
    });
    px
}

impl App {
    /// The song, its cover or the setting may have changed.
    pub(crate) fn update_theme(&mut self) {
        let art = if self.fancy() && self.prefs.has(Part::Colours) && self.music { self.current().and_then(|s| s.art.clone()) } else { None };
        if self.theme.follow(art.as_deref()) {
            self.start_animation();
        }
    }

    /// One step of the fade: everything that's there is drawn anew.
    pub(crate) unsafe fn step_theme(&mut self, dt: f32) -> bool {
        // The accent alone drifts too, and the bar and the dock have it as well.
        let (to, now) = (self.accent(), self.accent_now());
        let drifts = [now.r, now.g, now.b].iter().zip(to).any(|(a, b)| (a - b).abs() > 0.002);
        // Each step takes two or three frames' time, and a song may come or go just as the card closes:
        // one after the other, or the card stutters.
        let moving = self.fancy() && self.card_out && !(self.width.is_settled() && self.height.is_settled());
        if moving && (drifts || !self.theme.way.is_settled()) {
            self.theme.waits = true;
        }
        if moving {
            return self.theme.waits;
        }
        if !self.theme.step(dt) && !drifts && !std::mem::take(&mut self.theme.waits) {
            return false;
        }
        self.theme.waits = false;
        self.stale = true;
        if !self.fullscreen {
            self.redraw_desk();
        }
        let _ = (self.draw_menu(), self.draw_start(), self.draw_prefs());
        true
    }

    /// Fill a shape of ours, whose box is `r`: black, or in the cover's colours.
    pub(crate) unsafe fn fill_shape(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, what: &ID2D1Geometry, r: &D2D_RECT_F) {
        self.ink(0x000000, glass::tint());
        // Liquid has its grain, and the colours, in itself.
        let liquid = glass::liquid();
        match (glass::on() && !liquid).then(|| self.grain(t)).flatten() {
            Some(grain) => t.FillGeometry(what, &grain, None),
            None => t.FillGeometry(what, brush, None),
        }
        if glass::graphite() {
            self.sweep(t, what, r, GRAPHITE, 1.0);
            if let Some(grain) = self.grain(t) {
                t.FillGeometry(what, &grain, None);
            }
        }
        let now = NOW.get();
        if now.on > 0.0 && !liquid {
            self.sweep(t, what, r, now.two, now.on * glass::colour_over());
        }
    }

    /// Fill it with one colour going over into another, so solid.
    unsafe fn sweep(&self, t: &ID2D1RenderTarget, what: &ID2D1Geometry, r: &D2D_RECT_F, two: [[f32; 3]; 2], solid: f32) {
        // Across it, and down as far as it's tall, from whole pixels: its grain stays where it is.
        let (x, y) = (r.left.floor(), r.top.floor());
        let size = ((r.right - x).ceil().max(1.0) as u32, (r.bottom - y).ceil().max(1.0) as u32);
        let box_ = [r.left - x, r.top - y, r.right - r.left, r.bottom - r.top];
        let Ok(image) = blend(size, box_, two, |px| gfx::picture(t, px.as_ptr().cast(), size.0, size.1)) else { return };
        let how = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR };
        let place = D2D1_BRUSH_PROPERTIES { opacity: solid, transform: Matrix3x2::translation(x, y) };
        let Ok(paint) = t.CreateBitmapBrush(&image, Some(&how), Some(&place)) else { return };
        t.FillGeometry(what, &paint, None);
    }
}

#[cfg(test)]
#[path = "tests/theme.rs"]
mod tests;
