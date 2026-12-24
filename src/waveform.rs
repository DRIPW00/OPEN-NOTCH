//! The now-playing waveform bars (closed notch, Home and Music pages).

use super::*;

/// Bars in the closed now-playing waveform.
pub(crate) const WAVE_BARS: usize = 6;

/// Height of waveform bar `i` (0–1 of its full height) at `time` seconds: taller in the
/// middle, each bar moving at its own pace; low and still when paused.
pub(crate) fn wave_level(i: usize, time: f32, playing: bool) -> f32 {
    const ENVELOPE: [f32; WAVE_BARS] = [0.45, 0.75, 1.0, 0.85, 0.6, 0.4];
    const SPEEDS: [f32; WAVE_BARS] = [6.1, 8.3, 7.2, 9.4, 6.8, 7.9];
    const PHASES: [f32; WAVE_BARS] = [0.0, 2.1, 0.9, 3.3, 1.6, 2.7];
    if !playing {
        return 0.15;
    }
    ENVELOPE[i] * (0.35 + 0.65 * (0.5 + 0.5 * (time * SPEEDS[i] + PHASES[i]).sin()).powf(1.3))
}

impl App {
    /// The waveform inside the open card: grows from the closed notch's size to full size
    /// as the notch opens. `right`/`cy` in pixels.
    pub(crate) unsafe fn draw_open_waveform(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, right: f32, cy: f32, alpha: f32) {
        let s = self.dpi_scale;
        let o = self.openness().clamp(0.0, 1.0);
        let lerp = |a: f32, b: f32| (a + (b - a) * o) * s;
        let tall = if self.fancy() { 28.0 } else { 20.0 };
        self.draw_waveform(t, brush, right, cy, lerp(2.5, 3.0), lerp(2.0, 2.5), lerp(16.0, tall), alpha);
    }

    /// The waveform (as the iPhone's): WAVE_BARS bars in the album's colour, centred on
    /// `cy`, right edge at `right`. Moving while playing, low and still while paused, hidden
    /// when nothing is loaded.
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_waveform(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, right: f32, cy: f32, bar_w: f32, gap: f32, max_h: f32, alpha: f32) {
        let Some(session) = self.current().filter(|s| s.status != Status::Stopped) else { return };
        let accent = session.art.as_ref().map(|a| a.accent).unwrap_or([0.95, 0.65, 0.25]);
        self.brush.SetColor(&D2D1_COLOR_F { r: accent[0], g: accent[1], b: accent[2], a: 1.0 });
        self.brush.SetOpacity(alpha);
        let time = self.started.elapsed().as_secs_f32();
        let playing = session.status == Status::Playing;
        if self.fancy() {
            let levels = std::array::from_fn(|i| self.heard_bar(i).unwrap_or_else(|| wave_level(i, time, playing)));
            return self.draw_eq(t, right, cy, bar_w, gap, max_h, alpha, levels);
        }
        for i in 0..WAVE_BARS {
            let level = self.heard_bar(i).unwrap_or_else(|| wave_level(i, time, playing));
            let bar_h = (max_h * level).max(bar_w);
            let x = right - (WAVE_BARS - i) as f32 * (bar_w + gap) + gap;
            let r = D2D1_ROUNDED_RECT { rect: rect(x, cy - bar_h / 2.0, x + bar_w, cy + bar_h / 2.0), radiusX: bar_w / 2.0, radiusY: bar_w / 2.0 };
            t.FillRoundedRectangle(&r, brush);
        }
    }

    /// The new look's waveform: the album's two colours run across it and lighten towards the
    /// tips, and louder bars are brighter. As bars, dots or a line (`prefs.eq`).
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_eq(&self, t: &ID2D1RenderTarget, right: f32, cy: f32, bar_w: f32, gap: f32, max_h: f32, alpha: f32, levels: [f32; WAVE_BARS]) {
        let one = self.accent_now();
        let [low, mid, tip] = eq_colours([one.r, one.g, one.b]);
        let left = right - WAVE_BARS as f32 * (bar_w + gap) + gap;
        let stop = |position: f32, c: [f32; 3]| D2D1_GRADIENT_STOP { position, color: D2D1_COLOR_F { r: c[0], g: c[1], b: c[2], a: 1.0 } };
        // Corner to corner, so every bar has its own mix and changes along its height.
        let Ok(stops) = t.CreateGradientStopCollection(&[stop(0.0, low), stop(0.45, mid), stop(1.0, tip)], D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) else { return };
        let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: left, Y: cy + max_h * 0.5 }, endPoint: Vector2 { X: right, Y: cy - max_h * 0.5 } };
        let Ok(paint) = t.CreateLinearGradientBrush(&props, None, &stops) else { return };
        let x_of = |i: usize| left + i as f32 * (bar_w + gap);
        match self.prefs.eq {
            // Stacks of dots, lit from the middle out.
            1 => {
                let step = bar_w + 1.2 * self.dpi_scale;
                let half = ((max_h / 2.0) / step).floor() as i32;
                for (i, level) in levels.iter().enumerate() {
                    for k in -half..=half {
                        let lit = (level * (half as f32 + 1.0) - k.abs() as f32).clamp(0.0, 1.0);
                        paint.SetOpacity(alpha * (0.14 + 0.86 * lit));
                        let c = Vector2 { X: x_of(i) + bar_w / 2.0, Y: cy + k as f32 * step };
                        t.FillEllipse(&D2D1_ELLIPSE { point: c, radiusX: bar_w * 0.45, radiusY: bar_w * 0.45 }, &paint);
                    }
                }
            }
            // One line through the bars' tops, and its mirror image.
            2 => {
                const STEPS: usize = 5;
                for side in [-1.0f32, 1.0] {
                    paint.SetOpacity(alpha * if side < 0.0 { 1.0 } else { 0.45 });
                    let points: Vec<Vector2> = (0..=(WAVE_BARS - 1) * STEPS)
                        .map(|n| {
                            let (i, k) = ((n / STEPS).min(WAVE_BARS - 2), n as f32 / STEPS as f32);
                            let k = k - i as f32;
                            let ease = k * k * (3.0 - 2.0 * k);
                            let level = levels[i] + (levels[i + 1] - levels[i]) * ease;
                            Vector2 { X: x_of(0) + (i as f32 + k) * (bar_w + gap) + bar_w / 2.0, Y: cy + side * level * max_h / 2.0 }
                        })
                        .collect();
                    if let Ok(paint) = windows::core::Interface::cast::<ID2D1Brush>(&paint) {
                        self.gfx.polyline(t, points[0], &points[1..], 1.6 * self.dpi_scale, &paint);
                    }
                }
            }
            _ => {
                for (i, level) in levels.iter().enumerate() {
                    let h = (max_h * level).max(bar_w);
                    paint.SetOpacity(alpha * (0.6 + 0.4 * level));
                    let r = D2D1_ROUNDED_RECT { rect: rect(x_of(i), cy - h / 2.0, x_of(i) + bar_w, cy + h / 2.0), radiusX: bar_w / 2.0, radiusY: bar_w / 2.0 };
                    t.FillRoundedRectangle(&r, &paint);
                }
            }
        }
    }
}

/// The waveform's colours from its low corner to its high one: the accent's neighbour, the
/// accent, and a light tint of it. A grey accent still runs from dark to light.
fn eq_colours(accent: [f32; 3]) -> [[f32; 3]; 3] {
    let two = look::neighbour(accent);
    let low = if two == accent { accent.map(|c| c * 0.55) } else { two };
    [low, accent, accent.map(|c| c + (1.0 - c) * 0.7)]
}

#[cfg(test)]
#[path = "tests/waveform.rs"]
mod tests;
