//! The notch's soft shadow: a per-pixel CPU shader painted into the shadow window.

use super::*;

/// The notch's outline in pixels: a box hanging from the top edge, centred at `cx`,
/// `w` wide and `h` tall, with round bottom corners of radius `r`. Its top corners flare
/// out into the screen edge over `shoulder` pixels. With a `top` it's a box of its own from there
/// down to `h`, round at all four corners.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Outline {
    pub(crate) cx: f32,
    pub(crate) w: f32,
    pub(crate) h: f32,
    pub(crate) r: f32,
    pub(crate) shoulder: f32,
    pub(crate) top: Option<f32>,
}

/// Settings > Appearance > Corners: they begin further out and bend gently at first, as a continuous curve, instead of going
/// from straight to round at once. In the new look only, and on the thread that draws.
pub(crate) fn soften(on: bool) {
    SOFT.set(on);
}

thread_local! {
    static SOFT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// How a corner of ours goes. Everything that draws one, cuts one out or measures from one asks here, so they agree.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Corner {
    /// So far from the corner the sides stop being straight.
    pub(crate) reach: f32,
    /// How round it is: |x|^power + |y|^power. 2 is a circle.
    pub(crate) power: f32,
    /// How far along the sides its curve (a cubic one) leans, as a part of `reach`.
    pub(crate) lean: f32,
}

/// A corner of radius `r` with this much `room` for it on both sides.
pub(crate) fn corner(r: f32, room: f32) -> Corner {
    /// A continuous one of the same size to the eye goes this much further, with this power: nowhere more than a pixel
    /// from the circle at the card's size.
    const FURTHER: f32 = 1.28;
    const POWER: f32 = 2.5;
    let round = Corner { reach: r, power: 2.0, lean: BEZIER_CIRCLE };
    if r <= 0.0 || room <= r || !SOFT.get() {
        return round;
    }
    let reach = (r * FURTHER).min(room);
    let power = 2.0 + (POWER - 2.0) * ((reach / r - 1.0) / (FURTHER - 1.0)).min(1.0);
    // It goes through the same point half way round.
    Corner { reach, power, lean: (8.0 * 0.5f32.powf(1.0 / power) - 4.0) / 3.0 }
}

/// `v` to the power of 0.4, a few times as fast as `powf`: a shadow asks for thousands in a frame. From a guess by the number's
/// own exponent, made exact in two steps.
fn two_fifths(v: f32) -> f32 {
    if v <= 1e-12 {
        return 0.0;
    }
    let (mut y, w) = (f32::from_bits((v.to_bits() as f32 * 0.4 + 0.6 * 1_064_866_805.0) as u32), v * v);
    for _ in 0..2 {
        let y4 = (y * y) * (y * y);
        y -= (y4 * y - w) / (5.0 * y4);
    }
    y
}

impl Corner {
    /// How far a place is from its curve, where both sides have ended: `x` and `y` from where they did, both more than 0.
    fn distance(&self, x: f32, y: f32) -> f32 {
        if self.power <= 2.0 {
            return length(x, y) - self.reach;
        }
        // The curve's own measure, made even by how fast it grows there: right to a twentieth of a pixel.
        let usual = self.power == 2.5;
        let (a, b) = if usual { (x * x.sqrt(), y * y.sqrt()) } else { (x.powf(self.power - 1.0), y.powf(self.power - 1.0)) };
        let sum = a * x + b * y;
        let far = if usual { two_fifths(sum) } else { sum.powf(1.0 / self.power) };
        (far - self.reach) * sum / (far * length(a, b)).max(1e-6)
    }
}

impl Outline {
    /// Its round corners, the bottom ones or all four.
    pub(crate) fn corner(&self) -> Corner {
        corner(self.r, (self.w / 2.0).min(self.top.map_or(self.h - self.shoulder, |t| (self.h - t) / 2.0)))
    }

    /// The pixels its shadow and itself can be on. `up`: it stands on the bottom of a sheet this tall.
    pub(crate) fn shaded(&self, up: Option<f32>, look: &ShadowLook) -> RECT {
        let by = look.reach() + self.shoulder + 1.0;
        let (top, bottom) = (self.top.unwrap_or(0.0) - by, self.h + by);
        let (top, bottom) = up.map_or((top, bottom), |tall| (tall - bottom, tall - top));
        RECT { left: (self.cx - self.w / 2.0 - by).floor() as i32, top: top.floor() as i32, right: (self.cx + self.w / 2.0 + by).ceil() as i32, bottom: bottom.ceil() as i32 }
    }

    /// Signed distance from (x, y) to the outline: > 0 outside, < 0 inside, so the shadow
    /// hugs the shape the same distance all the way round: round bottom corners, and the
    /// curve where each top corner flares out into the screen edge.
    pub(crate) fn distance(&self, x: f32, y: f32) -> f32 {
        self.distance_by(&self.corner(), x, y)
    }

    /// The same, given its `corner`: that takes longer to work out than all the rest.
    #[inline]
    fn distance_by(&self, round: &Corner, x: f32, y: f32) -> f32 {
        let ax = (x - self.cx).abs(); // the shape is mirror-symmetric
        let half = self.w / 2.0;
        // The body: a box hanging from the top, round bottom corners.
        let r = round.reach;
        let qx = ax - (half - r);
        let qy = self.top.map_or(y - (self.h - r), |top| (y - (top + self.h) / 2.0).abs() - ((self.h - top) / 2.0 - r));
        let body = if qx > 0.0 && qy > 0.0 { round.distance(qx, qy) } else { qx.max(qy) - r };
        if self.shoulder <= 0.0 {
            return body;
        }
        // The flare: a concave quarter round of radius `shoulder`, centred at
        // (half + shoulder, shoulder), from the side up to its tip at the screen edge.
        let sh = self.shoulder;
        let (px, py) = (ax - half - sh, y - sh);
        if py > 0.0 {
            body // below the flare: the straight side
        } else if px <= 0.0 {
            body.min(sh - length(px, py)) // facing the curve: straight out from its centre
        } else {
            body.min(length(px, py + sh)) // beyond it: the tip is nearest
        }
    }
}

/// The complementary error function, to within 1.5e-7 (Abramowitz & Stegun 7.1.26).
pub(crate) fn erfc(x: f32) -> f32 {
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let poly = t * (0.254_829_6 + t * (-0.284_496_7 + t * (1.421_413_7 + t * (-1.453_152_1 + t * 1.061_405_4))));
    let e = poly * (-x * x).exp();
    if x >= 0.0 { e } else { 2.0 - e }
}

pub(crate) fn length(x: f32, y: f32) -> f32 {
    (x * x + y * y).sqrt()
}

/// How the shadow looks, in pixels: blur width, darkness at the edge, shift down.
pub(crate) struct ShadowLook {
    sigma: f32,
    peak: f32,
    drop: f32,
    /// A second, close one where something lies on what's below it: how far it's blurred and how dark it is.
    close: (f32, f32),
    /// The canvas begins this many pixels further along than the whole one: the grain stays put.
    from: usize,
}

impl ShadowLook {
    /// The shader: opacity at `d` pixels outside the (shifted) outline. The notch's shape
    /// blurred by a Gaussian of width `sigma`, as a real soft shadow (and CSS box-shadow):
    /// half strength right at the edge, so the notch's own edge stays crisp, smoothly
    /// darker underneath and lighter outside, gone (under 1/255) by about 3 sigma.
    fn alpha(&self, d: f32) -> f32 {
        let one = |sigma: f32, peak: f32| if peak > 0.0 { peak * 0.5 * erfc(d / (sigma * std::f32::consts::SQRT_2)) } else { 0.0 };
        let (far, close) = (one(self.sigma, self.peak), one(self.close.0, self.close.1));
        far + close * (1.0 - far) // one over the other
    }

    /// How far from the edge the shadow can show.
    fn reach(&self) -> f32 {
        3.5 * self.sigma + self.drop
    }
}

/// Paint the shadow into premultiplied BGRA pixels (black, so only alpha is set). Runs the
/// shader for every pixel in the thin band around the outline; the notch window covers
/// the rest. Each pixel gets a fixed random offset under one 8-bit step before rounding
/// (dithering), so the fade has no visible bands.
/// Returns how many rows (from the edge) it painted; the rest are clear.
pub(crate) fn paint_shadow(pixels: &mut [u32], width: usize, height: usize, notch: &Outline, look: &ShadowLook) -> usize {
    pixels.fill(0);
    if look.peak <= 0.0 || notch.w <= 0.0 {
        return 0;
    }
    const INSIDE: f32 = 2.0; // a little under the notch's anti-aliased rim, so no gap shows
    let reach = look.reach();
    let side = notch.w / 2.0 + notch.shoulder + reach; // the flare tips stick out past the sides
    let x0 = (notch.cx - side).floor().max(0.0) as usize;
    let x1 = ((notch.cx + side).ceil() as usize).min(width);
    let y1 = ((notch.h + reach).ceil() as usize).min(height);
    // Columns well inside the notch, skipped on the rows above its bottom corners.
    let skip0 = (notch.cx - notch.w / 2.0 + INSIDE).ceil().max(0.0) as usize;
    let skip1 = (notch.cx + notch.w / 2.0 - INSIDE).floor().max(0.0) as usize;
    let curve = notch.corner();
    for y in 0..y1 {
        // Shadow all the way up to the screen edge, so the flared top corners have it too.
        // The downward shift eases to nothing at the top: shifted there, the shadow pulled
        // away from the flare's curve and pooled past its tip.
        let ease = ((y as f32 + 0.5) / (notch.shoulder + 2.0 * look.sigma)).clamp(0.0, 1.0);
        let drop = look.drop * ease * ease * (3.0 - 2.0 * ease);
        let fy = y as f32 + 0.5 - drop;
        let straight = (y as f32 + 0.5) < notch.h - notch.r; // above the real bottom corners
        let mut x = x0;
        while x < x1 {
            if straight && x >= skip0 && x < skip1 {
                x = skip1;
                continue;
            }
            // d is measured from the outline shifted down by `drop`: a pixel just inside the
            // real bottom edge is `drop` further in, so allow for it (or the rim shows through).
            let d = notch.distance_by(&curve, x as f32 + 0.5, fy);
            if d > -(INSIDE + drop) {
                let a = look.alpha(d) * 255.0 + dither(x + look.from, y);
                pixels[y * width + x] = (a.clamp(0.0, 255.0) as u32) << 24;
            }
            x += 1;
        }
    }
    y1
}

thread_local! {
    static ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Do the new look's panels have one?
pub(crate) fn on() -> bool {
    ON.get()
}

/// The new look's: under what's open, softer and further down than Classic's, `on` of the way
/// there. It fits in the room there is around a panel.
pub(crate) fn soft(s: f32, on: f32) -> ShadowLook {
    let on = on.clamp(0.0, 1.0);
    ShadowLook { sigma: 5.0 * s, peak: 0.44 * on, drop: 3.0 * s, close: (2.0 * s, 0.15 * on), from: 0 }
}

/// Lay a shadow around a shape that's drawn on these pixels. `up`: the shape stands on the bottom
/// of a sheet this tall. `glass`: it's to stay clear of the shape's soft edge, which something
/// below shows through. Only on this `part` of them.
pub(crate) fn cast(pixels: &mut [u32], width: usize, shape: &Outline, up: Option<f32>, look: &ShadowLook, glass: bool, part: &RECT) {
    if look.peak <= 0.0 || shape.w <= 0.0 || width == 0 {
        return;
    }
    // Worked out once, a quarter of a pixel apart: there are a hundred thousand pixels to do.
    const STEPS: f32 = 4.0;
    let reach = look.reach();
    let least = |v: i32| v.max(0) as usize;
    let side = shape.w / 2.0 + shape.shoulder + reach;
    let (x0, x1) = (((shape.cx - side).floor().max(0.0) as usize).max(least(part.left)), ((shape.cx + side).ceil().max(0.0) as usize).min(width).min(least(part.right)));
    let deep = shape.corner().reach.max(1.0) + 1.0;
    let (within, top) = (|x: i32| (x as f32 - shape.cx).abs() < shape.w / 2.0 - deep, shape.top.map_or(shape.shoulder, |t| t + deep));
    let turned = |y: i32| up.map_or(y as f32, |tall| tall - y as f32);
    let down = |y: i32| turned(y) > top + 1.0 && turned(y) < shape.h - deep - 1.0;
    if x0 >= x1 || within(part.left) && within(part.right) && down(part.top) && down(part.bottom) {
        return; // all of that is the shape's own
    }
    let fade: Vec<f32> = (0..(2.0 * reach * STEPS) as usize + 2).map(|i| look.alpha(i as f32 / STEPS - reach) * 255.0).collect();
    let at = |d: f32| {
        let x = ((d + reach) * STEPS).clamp(0.0, (fade.len() - 2) as f32);
        let i = x as usize;
        fade[i] + (fade[i + 1] - fade[i]) * (x - i as f32)
    };
    let (skip0, skip1) = ((shape.cx - shape.w / 2.0 + 2.0).ceil().max(0.0) as usize, (shape.cx + shape.w / 2.0 - 2.0).floor().max(0.0) as usize);
    let turn = |y: f32| up.map_or(y, |tall| tall - y);
    // How dark it is there, `there` being the row as the shadow has it, moved down.
    let curve = shape.corner();
    let ink = |x: usize, here: f32, there: f32| {
        let fx = x as f32 + 0.5;
        let out = shape.distance_by(&curve, fx, here) + 0.5; // 0: the pixel is all the shape's own
        if out <= 0.0 { -1.0 } else { at(shape.distance_by(&curve, fx, there)) * if glass { out.min(1.0) } else { 1.0 } }
    };
    // Between the round corners a row beside it is like the next, and above and below it each
    // pixel like its neighbour: only the corners are worked out one by one.
    let r = curve.reach;
    let round = r.max(1.0) + 1.0;
    let (low, high) = (shape.top.map_or(shape.shoulder, |t| t + r) + 1.0, shape.h - r - 1.0);
    let (flat0, flat1) = ((shape.cx - shape.w / 2.0 + round).ceil().max(0.0) as usize, (shape.cx + shape.w / 2.0 - round).floor().max(0.0) as usize);
    let mut sides: Vec<f32> = Vec::new();
    // It's the same on both sides: a pixel's twin there, if it falls on a pixel.
    let twin = (2.0 * shape.cx).fract() == 0.0;
    let twin = |x: usize| if twin { (2.0 * shape.cx) as i64 - 1 - x as i64 } else { -1 };
    let mut left: Vec<f32> = vec![0.0; x1 - x0];
    for (y, row) in pixels.chunks_exact_mut(width).enumerate().take(least(part.bottom)).skip(least(part.top)) {
        let mid = y as f32 + 0.5;
        let here = turn(mid);
        if here > shape.h + reach || here < shape.top.unwrap_or(0.0) - reach {
            continue;
        }
        // Where it flares out into an edge the shadow begins as wide as the shape.
        let ease = if shape.top.is_some() { 1.0 } else { (here / (shape.shoulder + 2.0 * look.sigma)).clamp(0.0, 1.0) };
        let there = turn(mid - look.drop * ease * ease * (3.0 - 2.0 * ease));
        // Rows between the round corners are only its own in the middle.
        let straight = here < shape.h - r && here > shape.top.map_or(0.0, |t| t + r);
        let same = here > low && here < high && there > low && there < high;
        if same && sides.is_empty() {
            sides = (x0..x1).map(|x| if x >= skip0 && x < skip1 { -1.0 } else { ink(x, here, there) }).collect();
        }
        let flat = if straight || flat0 >= flat1 { -1.0 } else { ink((flat0 + flat1) / 2, here, there) };
        let mut put = |x: usize, a: f32| {
            if a > 0.0 {
                let p = row[x];
                let own = p >> 24;
                let a = (own as f32 + (255 - own) as f32 * a / 255.0 + dither(x + look.from, y)) as u32;
                row[x] = p & 0xFF_FFFF | a.clamp(own, 255) << 24;
            }
        };
        let mut x = x0;
        while x < x1 {
            if straight && x >= skip0 && x < skip1 {
                x = skip1;
                continue;
            }
            if !straight && x == flat0 && flat < 0.0 && flat0 < flat1 {
                x = flat1; // all its own
                continue;
            }
            put(x, if same {
                sides[x - x0]
            } else if !straight && x >= flat0 && x < flat1 {
                flat
            } else {
                let t = twin(x);
                let a = if t >= x0 as i64 && t < x as i64 && !(t as usize >= flat0 && (t as usize) < flat1) { left[t as usize - x0] } else { ink(x, here, there) };
                left[x - x0] = a;
                a
            });
            x += 1;
        }
    }
}

/// A fixed pseudo-random value in [0, 1) for each pixel (a hash, so it doesn't flicker).
pub(crate) fn dither(x: usize, y: usize) -> f32 {
    let mut n = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    n ^= n >> 15;
    n = n.wrapping_mul(0x2C1B_3C6D);
    n ^= n >> 12;
    (n & 0xFFFF) as f32 / 65536.0
}

impl App {
    /// Settings > Appearance > Shadows.
    pub(crate) fn follow_shadows(&mut self) {
        ON.set(self.fancy() && self.prefs.has(Part::Shadow));
        self.shadow_key = (-1, -1);
    }

    /// The soft shadow under the notch, drawn into the click-through shadow window. Only
    /// redrawn when the notch's size changes (not for every waveform frame).
    pub(crate) unsafe fn render_shadow(&mut self, later: bool) {
        if self.shadow_hwnd.is_invalid() {
            return;
        }
        // The new look has one only under the open card: else it's cleared once, and nothing kept.
        let fancy = self.fancy();
        let none = fancy && self.halo() <= 0.0;
        let key = if none { (0, 0) } else { ((self.width.value * 2.0).round() as i32, (self.height.value * 2.0).round() as i32) };
        if key == self.shadow_key {
            return;
        }
        if none || self.shadow_bits.is_null() {
            let Ok((bitmap, bits)) = pixels(self.shadow_dc, if none { (1, 1) } else { (self.px_w, self.px_h) }) else { return };
            if !self.shadow_bitmap.is_invalid() {
                let _ = DeleteObject(self.shadow_bitmap.into());
            }
            (self.shadow_bitmap, self.shadow_bits) = (bitmap, bits);
        }
        self.shadow_key = key;
        if none {
            self.show_shadow(SIZE { cx: 1, cy: 1 }, false);
            self.shadow_bits = std::ptr::null_mut(); // too small to paint one on
            return;
        }
        let s = self.dpi_scale;
        let (win_w, win_h) = (self.px_w as usize, self.px_h as usize);
        let _ = GdiFlush(); // GDI may still be using the bitmap
        let window = std::slice::from_raw_parts_mut(self.shadow_bits, win_w * win_h);
        // Painted hanging from the top of an (along × depth) canvas, then turned for the edge.
        let edge = self.prefs.edge;
        let (along, depth) = edge.along_depth(win_w as f32, win_h as f32);
        let (width, height) = (along as usize, depth as usize);
        let mut canvas = std::mem::take(&mut self.shadow_canvas);
        let pixels: &mut [u32] = if edge == Edge::Top {
            window
        } else {
            canvas.resize(width * height, 0);
            &mut canvas
        };
        // No shadow on the thin bar; full shadow once the notch is its normal size. A little
        // deeper and softer when open.
        let strength = self.halo();
        let open = self.openness().clamp(0.0, 1.0);
        let (w, h) = self.shape_size(self.width.value, self.height.value);
        let notch = Outline {
            cx: width as f32 / 2.0,
            w,
            h,
            r: self.corner_radius(),
            shoulder: (self.shoulder() * s).min(h / 2.0),
            top: None,
        };
        let look = ShadowLook {
            sigma: (3.0 + 1.5 * open) * s,
            peak: (0.62 + 0.08 * open) * strength,
            drop: (1.0 + 1.5 * open) * s,
            close: (1.0, 0.0),
            from: (edge.along_depth_px(self.canvas()).0 as usize).saturating_sub(width) / 2,
        };
        let rows = if fancy {
            pixels.fill(0);
            let (along, depth, gap) = self.shape_now();
            // On the dock it falls from the dock's upper edge on, not over the apps.
            let gap = gap - self.deck();
            let notch = Outline { cx: self.middle(), w: along, h: gap + depth, r: notch.r, top: self.pill().then_some(gap), shoulder: (self.shoulder() * s).min(depth / 2.0) };
            cast(pixels, width, &notch, None, &ShadowLook { from: look.from, ..soft(s, strength) }, false, &RECT { left: 0, top: 0, right: width as i32, bottom: height as i32 });
            height
        } else {
            paint_shadow(pixels, width, height, &notch, &look)
        };
        if edge != Edge::Top {
            // Turn just the painted band (the rest of the canvas is clear).
            let window = std::slice::from_raw_parts_mut(self.shadow_bits, win_w * win_h);
            window.fill(0);
            let up = self.deck() as usize;
            for (i, &p) in canvas[..rows * width].iter().enumerate() {
                if p != 0 && i / width + up < height {
                    let (x, y) = edge.pixel(i % width, i / width + up, win_w, win_h);
                    window[y * win_w + x] = p;
                }
            }
        }
        self.shadow_canvas = canvas;
        self.show_shadow(SIZE { cx: self.px_w, cy: self.px_h }, later);
    }

    /// Its pixels on the screen, where the notch's window is; or a frame `later`.
    unsafe fn show_shadow(&self, size: SIZE, later: bool) {
        let mut r = RECT::default();
        let _ = GetWindowRect(self.hwnd, &mut r);
        glass::shadow(self.shadow_hwnd, glass::Layer { to: Some(POINT { x: r.left, y: r.top }), pixels: Some((self.shadow_dc, size, RECT { left: 0, top: 0, right: size.cx, bottom: size.cy })), alpha: 255 }, later);
    }
}

/// The notch's window has another size, or the look changed: its shadow is painted on a new bitmap.
pub(crate) fn drop_pixels(app: &mut App) {
    app.shadow_bits = std::ptr::null_mut();
    app.shadow_key = (-1, -1);
    app.shadow_canvas = Vec::new();
}

#[cfg(test)]
#[path = "tests/shadow.rs"]
mod tests;
