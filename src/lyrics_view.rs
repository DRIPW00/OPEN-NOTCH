//! Synced lyrics on the Music page: a short scrolling list around the line being sung. The
//! sung line sits large in the middle, its words filling in white as they're sung; the line
//! before and the next one are smaller and dim. When the line changes they all slide up
//! together, the old line shrinking away and the new one growing into the middle. The slide
//! is timed by the song's position, so it pauses and seeks with the music. A line too long
//! for the width wraps onto two rows (broken at the space nearest its middle) instead of
//! shrinking; lines are spaced by how many rows they take.
//!
//! The new look adds a soft-edged fill, words that lift as they're sung, higher on held notes,
//! dots that count an intro or a break down, a taller view, and clicking a line to go there.

use super::*;
use look::mix;
use windows::Win32::Graphics::DirectWrite::{IDWriteTextLayout, DWRITE_HIT_TEST_METRICS, DWRITE_TEXT_METRICS};

/// How long the slide to the next line takes, in song seconds.
const SLIDE_S: f64 = 0.25;
/// Room per row (design px): one-row lines are this far apart, two-row lines take twice.
const ROW: f32 = 25.0;
/// The new look's fill has a soft edge this wide, and the word being sung rises this much at
/// most (design px).
const SOFT: f32 = 14.0;
const LIFT: f32 = 2.2;
/// A word held longer than this lifts higher, s.
const HELD_S: f64 = 0.9;
/// Size of the lines around the middle one, against the middle one.
const SMALL: f32 = 0.68;
/// Height of a lyric row's box (design px).
const LINE_H: f32 = 32.0;
/// Distance between the two rows of a wrapped line at full size (design px).
const WRAP_STEP: f32 = 23.0;
/// Rows fade out over this many design px before the block's top and bottom edges.
const EDGE_FADE: f32 = 8.0;
/// Colour of words not sung yet, and of sung words away from the middle.
const UNSUNG: u32 = 0x5A5A60;
const AWAY: u32 = 0x6E6E73;

/// How much of a line has been sung, in UTF-16 positions of the line's text.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Sung {
    None,
    All,
    /// The word at start..end is being sung, `part` (0–1) of the way through.
    Word { start: usize, end: usize, part: f32 },
}

/// One laid-out row of a line: where its text starts in the line and how long it is (UTF-16),
/// the layout and its width in px.
type Row = (usize, usize, (IDWriteTextLayout, f32));

/// Ease in and out (0–1).
fn smooth(x: f64) -> f32 {
    let x = x.clamp(0.0, 1.0) as f32;
    x * x * (3.0 - 2.0 * x)
}

/// Px sung of a row holding the line's positions `start .. start + len`; `x(i)` is the x of
/// position i within the row.
pub(crate) fn row_sung(sung: Sung, start: usize, len: usize, x: impl Fn(usize) -> f32) -> f32 {
    match sung {
        Sung::None => 0.0,
        Sung::All => f32::MAX,
        Sung::Word { end, .. } if end <= start => 0.0, // still on an earlier row: not here yet
        Sung::Word { start: w, .. } if w >= start + len => f32::MAX, // on a later row: this one's done
        Sung::Word { start: w, end, part } => {
            let (a, b) = (x(w.saturating_sub(start)), x(end.min(start + len) - start));
            a + (b - a) * part
        }
    }
}

/// How visible a row is `dist` design px from the middle of a block `half` px deep each way:
/// fully up to EDGE_FADE short of the edge, gone at the edge, so rows near it fade instead of
/// being cut through.
pub(crate) fn edge_fade(dist: f32, half: f32) -> f32 {
    ((half - 4.0 - dist) / EDGE_FADE).clamp(0.0, 1.0)
}

/// Where to break a too-long line: the space (byte index) whose x is nearest the middle of a
/// line `width` px wide. None without spaces.
pub(crate) fn split_point(spaces: &[(usize, f32)], width: f32) -> Option<usize> {
    spaces.iter().min_by(|a, b| (a.1 - width / 2.0).abs().total_cmp(&(b.1 - width / 2.0).abs())).map(|s| s.0)
}

impl App {
    /// The lyrics block (LYRICS_H tall), `top` in design pixels from the page top, across
    /// `ox`..`ox + w_box`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_lyrics(&self, t: &Canvas, brush: &ID2D1Brush, lines: &lyrics::Lines, position: f64, top: f32, ox: f32, w_box: f32, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let s = self.dpi_scale;
        let mut hits = Vec::new();
        let plain;
        let lines = if self.fancy() {
            lines
        } else {
            plain = lyrics::without_breaks(lines);
            &plain
        };
        // The tall view shows more lines either side.
        let block = self.lyrics_h();
        let half = block / 2.0;
        let reach = if block > LYRICS_H { 4.0 } else { 2.0 };
        let (x0, x1) = (ox, ox + w_box * s);
        let (cx, room) = ((x0 + x1) / 2.0, x1 - x0);
        let mid = (top + half) * s;
        let now = lyrics::line_at(lines, position);
        // Which line the middle slot holds; between two while sliding. The slide ends as the
        // line arrives (it's in place for its first word), so it's worked out SLIDE_S ahead.
        // Before the first line it waits a row below, with a note in the middle.
        let ahead = position + SLIDE_S;
        let shown = lyrics::shown_at(lines, ahead);
        let scroll = match shown {
            Some((k, arrived)) => k as f32 - 1.0 + smooth((ahead - arrived) / SLIDE_S),
            None => -1.0,
        };
        let m = scroll.floor() as i64;
        let f = scroll - m as f32;
        // The lines around the middle, laid out in rows.
        let span = reach as i64;
        let (lo, hi) = ((m - span + 1).max(0), (m + span + 1).min(lines.len() as i64 - 1));
        let laid: Vec<(i64, Vec<Row>)> = (lo..=hi)
            .filter_map(|k| {
                let line = &lines[k as usize];
                let text: String = if line.words.is_empty() { line.text.clone() } else { line.words.iter().map(|(_, w)| w.as_str()).collect() };
                let text = if text.trim().is_empty() { "♪".to_string() } else { text };
                let rows = self.lyric_rows(&text, room);
                (!rows.is_empty()).then_some((k, rows))
            })
            .collect();
        let rows_of = |k: i64| laid.iter().find(|(j, _)| *j == k).map_or(1.0, |(_, r)| r.len() as f32);
        // Centre-to-centre distance from line k to k + 1, and line k's centre against the middle.
        let gap = |k: i64| ROW * (rows_of(k) + rows_of(k + 1)) / 2.0;
        let offset = |k: i64| -> f32 {
            let from_m: f32 = if k >= m { (m..k).map(gap).sum() } else { -(k..m).map(gap).sum::<f32>() };
            from_m - f * gap(m)
        };

        let mut outer = Matrix3x2::identity();
        t.GetTransform(&mut outer);
        // Lines sliding out past the rows above and below are cut off at the block's edges.
        t.PushAxisAlignedClip(&rect(x0, (top - 2.0) * s, x1, (top + block) * s), D2D1_ANTIALIAS_MODE_ALIASED);
        if let (None, Some(note), false) = (shown, self.lyric_layout("♪"), self.fancy()) {
            self.draw_lyric_row(t, brush, &note, 0.0, cx, mid, 1.0, 1.0, room, alpha, &outer);
        }
        for (k, rows) in &laid {
            let d = *k as f32 - scroll; // -1 = the line above, 0 = the middle, +1 = the line below
            if d.abs() >= reach {
                continue;
            }
            let line = &lines[*k as usize];
            // Lines before the current one are all sung, the current one word by word (or all
            // at once without word timing).
            let sung = match now {
                Some(i) if (*k as usize) < i => Sung::All,
                Some(i) if *k as usize == i && !line.words.is_empty() => {
                    let next_start = lines.get(i + 1).map(|n| n.start);
                    match lyrics::word_at(line, next_start, position) {
                        Some((w, part)) => {
                            let start: usize = line.words[..w].iter().map(|(_, w)| w.encode_utf16().count()).sum();
                            Sung::Word { start, end: start + line.words[w].1.trim_end().encode_utf16().count(), part }
                        }
                        None => Sung::None,
                    }
                }
                Some(i) if *k as usize == i => Sung::All,
                _ => Sung::None,
            };
            let near = 1.0 - d.abs().min(1.0); // 1 in the middle, 0 a row away
            let fade = ((reach - d.abs()) / (reach - 1.0)).clamp(0.0, 1.0); // fading out from a row away
            let size = SMALL + (1.0 - SMALL) * near;
            // The line being sung is white wherever it is (even mid-slide); finished ones dim.
            let lit = if now == Some(*k as usize) { 1.0 } else { near };
            let cy = mid + offset(*k) * s;
            let count = rows.len() as f32;
            if self.fancy() && line.is_break() {
                let until = lines.get(*k as usize + 1).map_or(line.end.unwrap_or(line.start + 1.0), |n| n.start);
                self.draw_break(t, brush, ((position - line.start) / (until - line.start).max(0.1)).clamp(0.0, 1.0) as f32, position, cx, cy, size, alpha * fade * edge_fade((cy - mid).abs() / s, half));
                continue;
            }
            // Click a line to go there.
            let tall = count * ROW / 2.0;
            if self.fancy() && self.current().is_some_and(|c| c.can_seek) {
                hits.push((rect(x0, cy - tall * s, x1, cy + tall * s), Action::LyricSeek((line.start * 1000.0) as u32)));
            }
            let hot = if self.fancy() { self.hot(&Action::LyricSeek((line.start * 1000.0) as u32)) } else { 0.0 };
            let fade = fade + (1.0 - fade) * hot;
            // How long the word being sung lasts: held notes lift higher.
            let held = match (sung, now) {
                (Sung::Word { part, .. }, Some(i)) if self.fancy() => lyrics::word_at(line, lines.get(i + 1).map(|n| n.start), position).map_or(0.0, |(w, _)| {
                    let ends = line.words.get(w + 1).map(|n| n.0).or(line.end).unwrap_or(line.words[w].0);
                    let long = ((ends - line.words[w].0 - HELD_S) / 0.8).clamp(0.0, 1.0) as f32;
                    long * (part * std::f32::consts::PI).sin()
                }),
                _ => 0.0,
            };
            for (r, (start, len, row)) in rows.iter().enumerate() {
                let row_cy = cy + (r as f32 - (count - 1.0) / 2.0) * WRAP_STEP * size * s;
                let px = row_sung(sung, *start, *len, |i| x_at(&row.0, i));
                let edge = edge_fade((row_cy - mid).abs() / s, half);
                if self.fancy() {
                    let word = match sung {
                        Sung::Word { start: a, end: b, part } if a >= *start && a < start + len => Some((x_at(&row.0, a - start), x_at(&row.0, (b - start).min(*len)), part)),
                        _ => None,
                    };
                    let base = mix(UNSUNG, 0xFFFFFF, 0.45 * hot);
                    self.draw_lyric_soft(t, row, px, word, held, base, cx, row_cy, size, lit, room, alpha * fade * edge, &outer);
                } else {
                    self.draw_lyric_row(t, brush, row, px, cx, row_cy, size, lit, room, alpha * fade * edge, &outer);
                }
            }
        }
        t.PopAxisAlignedClip();
        hits
    }

    /// An intro or a break: three dots that fill one after the other until the singing comes
    /// (`k` 0-1), breathing with the song, and swell away at the end.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_break(&self, t: &Canvas, brush: &ID2D1Brush, k: f32, position: f64, cx: f32, cy: f32, size: f32, alpha: f32) {
        let s = self.dpi_scale * size;
        let breath = 1.0 + 0.10 * (position as f32 * 2.2).sin();
        let end = ((k - 0.94) / 0.06).clamp(0.0, 1.0);
        for i in 0..3 {
            let fill = (k * 3.0 / 0.94 - i as f32).clamp(0.0, 1.0);
            self.brush.SetColor(&rgb(mix(0x3A3A3E, 0xFFFFFF, fill), 1.0));
            self.brush.SetOpacity(alpha * (1.0 - end));
            let r = (3.6 + 1.4 * fill) * breath * (1.0 + 0.5 * end) * s;
            let x = cx + (i as f32 - 1.0) * 17.0 * s;
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: cy }, radiusX: r, radiusY: r }, brush);
        }
    }

    /// A row in the new look: the white runs in with a soft edge, the word being sung lifts a
    /// little and settles, a long-held one higher (`held` 0-1).
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_lyric_soft(&self, t: &Canvas, laid: &(IDWriteTextLayout, f32), sung: f32, word: Option<(f32, f32, f32)>, held: f32, base: u32, cx: f32, cy: f32, size: f32, near: f32, room: f32, alpha: f32, outer: &Matrix3x2) {
        let (layout, width) = laid;
        let k = size.min(room / width);
        let place = Matrix3x2::scale_around(k, k, Vector2 { X: cx, Y: cy }) * *outer;
        t.SetTransform(&place);
        let s = self.dpi_scale;
        let half_h = LINE_H / 2.0 * s;
        let origin = Vector2 { X: cx - width / 2.0, Y: cy - half_h };
        let white = mix(0xFFFFFF, AWAY, 1.0 - near);
        // White up to where the singing is, then fading to grey. A row that's all one or the
        // other needs no gradient, which costs more to draw.
        let front = origin.X + sung.min(width + SOFT * s);
        let fill: ID2D1Brush = if word.is_none() && (sung <= 0.0 || sung >= width + SOFT * s) {
            self.brush.SetColor(&rgb(if sung <= 0.0 { base } else { white }, 1.0));
            self.brush.SetOpacity(alpha);
            self.brush.clone().into()
        } else {
            let stop = |position: f32, hex: u32| D2D1_GRADIENT_STOP { position, color: rgb(hex, 1.0) };
            let from = if sung <= 0.0 { base } else { white };
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: front - SOFT * s * 0.6, Y: cy }, endPoint: Vector2 { X: front + SOFT * s * 0.4, Y: cy } };
            let (a, b) = (rgb(from, 1.0), rgb(base, 1.0));
            let key = Key::new(61).f(&[a.r, a.g, a.b, a.a, b.r, b.g, b.b, b.a, props.startPoint.X, props.endPoint.X, cy]);
            let fill = canvas::brush::<ID2D1LinearGradientBrush>(key, (alpha, Matrix3x2::identity()), || {
                let stops = t.raw().CreateGradientStopCollection(&[stop(0.0, from), stop(1.0, base)], D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
                t.raw().CreateLinearGradientBrush(&props, None, &stops)
            });
            let Ok(fill) = fill else { return };
            fill.into()
        };
        let Some((a, b, part)) = word else {
            return self.row_part(t, layout, origin, &fill, None, half_h, outer);
        };
        let (a, b) = (origin.X + a, origin.X + b);
        self.row_part(t, layout, origin, &fill, Some((origin.X - 20.0 * s, a)), half_h, &place);
        self.row_part(t, layout, origin, &fill, Some((b, origin.X + width + 20.0 * s)), half_h, &place);
        // Up quickly as the word begins, back down as it ends.
        let up = LIFT * (1.0 + 0.8 * held) * s * (part.clamp(0.0, 1.0).powf(0.6) * std::f32::consts::PI).sin();
        t.SetTransform(&(Matrix3x2::translation(0.0, -up) * place));
        self.row_part(t, layout, origin, &fill, Some((a, b)), half_h, outer);
    }

    /// The slice `x` of a laid-out row (None: all of it), then back to `outer`.
    #[allow(clippy::too_many_arguments)]
    unsafe fn row_part(&self, t: &Canvas, layout: &IDWriteTextLayout, origin: Vector2, brush: &ID2D1Brush, x: Option<(f32, f32)>, half_h: f32, outer: &Matrix3x2) {
        if let Some((a, b)) = x {
            t.PushAxisAlignedClip(&rect(a, origin.Y - 6.0, b, origin.Y + 2.0 * half_h + 6.0), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        t.DrawTextLayout(origin, layout, brush, gfx::laid());
        if x.is_some() {
            t.PopAxisAlignedClip();
        }
        t.SetTransform(outer);
    }

    /// One row (laid out, with its width) centred on (cx, cy) at `size` × the full lyric size
    /// (smaller still if it wouldn't fit `room`): grey, with its first `sung` px white.
    /// `near` = 1 in the middle, where sung words are white; away from it they dim.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_lyric_row(&self, t: &Canvas, brush: &ID2D1Brush, laid: &(IDWriteTextLayout, f32), sung: f32, cx: f32, cy: f32, size: f32, near: f32, room: f32, alpha: f32, outer: &Matrix3x2) {
        let (layout, width) = laid;
        let k = size.min(room / width);
        t.SetTransform(&(Matrix3x2::scale_around(k, k, Vector2 { X: cx, Y: cy }) * *outer));
        let half_h = LINE_H / 2.0 * self.dpi_scale;
        let origin = Vector2 { X: cx - width / 2.0, Y: cy - half_h };
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(UNSUNG, 1.0));
        t.DrawTextLayout(origin, layout, brush, gfx::laid());
        if sung > 0.0 {
            t.PushAxisAlignedClip(&rect(origin.X, origin.Y, origin.X + sung.min(*width), cy + half_h), D2D1_ANTIALIAS_MODE_ALIASED);
            self.brush.SetColor(&rgb(mix(0xFFFFFF, AWAY, 1.0 - near), 1.0));
            t.DrawTextLayout(origin, layout, brush, gfx::laid());
            t.PopAxisAlignedClip();
        }
        t.SetTransform(outer);
    }

    /// A line as one row, or two when it's wider than `room` at full size (broken at the space
    /// nearest its middle). Empty if it can't be laid out.
    unsafe fn lyric_rows(&self, text: &str, room: f32) -> Vec<Row> {
        let utf16 = |t: &str| t.encode_utf16().count();
        let Some(full) = self.lyric_layout(text) else { return Vec::new() };
        if full.1 <= room {
            return vec![(0, utf16(text), full)];
        }
        let mut spaces = Vec::new();
        let mut at = 0;
        for (byte, c) in text.char_indices() {
            if c == ' ' && byte > 0 && byte + 1 < text.len() {
                spaces.push((byte, x_at(&full.0, at)));
            }
            at += c.len_utf16();
        }
        let Some(split) = split_point(&spaces, full.1) else { return vec![(0, utf16(text), full)] };
        let (first, second) = (text[..split].trim_end(), &text[split + 1..]);
        match (self.lyric_layout(first), self.lyric_layout(second)) {
            (Some(a), Some(b)) => vec![(0, utf16(first), a), (utf16(&text[..=split]), utf16(second), b)],
            _ => vec![(0, utf16(text), full)],
        }
    }

    /// A lyric row laid out once and kept (laying text out every frame is what costs): the
    /// layout and its width in px. Emptied when it holds more than a song or two's lines.
    unsafe fn lyric_layout(&self, text: &str) -> Option<(IDWriteTextLayout, f32)> {
        let height = LINE_H * self.dpi_scale;
        let key = format!("{height}|{text}");
        if let Some(hit) = self.lyric_layouts.borrow().get(&key) {
            return Some(hit.clone());
        }
        let layout = self.gfx.layout(text, &self.gfx.fonts.lyric, height)?;
        let mut metrics = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut metrics).ok()?;
        let laid = (layout, metrics.widthIncludingTrailingWhitespace + 1.0);
        let mut cache = self.lyric_layouts.borrow_mut();
        if cache.len() > 300 {
            cache.clear();
        }
        cache.insert(key, laid.clone());
        Some(laid)
    }
}

/// The x of a UTF-16 position in a laid-out row.
unsafe fn x_at(layout: &IDWriteTextLayout, at: usize) -> f32 {
    let (mut x, mut y) = (0.0, 0.0);
    let mut metrics = DWRITE_HIT_TEST_METRICS::default();
    let _ = layout.HitTestTextPosition(at as u32, false, &mut x, &mut y, &mut metrics);
    x
}

#[cfg(test)]
#[path = "tests/lyrics_view.rs"]
mod tests;
