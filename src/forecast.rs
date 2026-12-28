//! More weather on Home (user, 26 Dec 2026): a click on its weather opens the next hours and days, in
//! place of Home's second row. Now and the hours are on the left, the days on the right, or under each
//! other in the tall card. It's all in the one answer that's asked for anyway (online.rs).

use super::*;
use look::fx_id;
use online::{Day, Hour, Sky, Weather};
use windows::Win32::Graphics::Direct2D::Common::*;

const HOURS: usize = 6;
const DAYS: usize = 9;
const ROW_H: f32 = 24.0;
/// The three boxes.
const NOW_H: f32 = 132.0;
const HOURS_H: f32 = 92.0;
const DAYS_H: f32 = DAYS as f32 * ROW_H + 16.0;

/// The hours from this one on.
fn hours(w: &Weather, now: i64) -> Vec<Hour> {
    w.hours.iter().filter(|h| h.at + 3600 > now).take(HOURS).copied().collect()
}

/// The days after today, as it's there.
fn days(w: &Weather, now: i64) -> Vec<Day> {
    let day = |at: i64| (at + w.offset).div_euclid(86_400);
    w.days.iter().filter(|d| day(d.at) > day(now)).take(DAYS).copied().collect()
}

/// The coldest and the warmest of them, never the same.
fn scale(days: &[Day]) -> (f32, f32) {
    let low = days.iter().map(|d| d.low).fold(f32::MAX, f32::min);
    (low, days.iter().map(|d| d.high).fold(low + 1.0, f32::max))
}

/// What so many degrees look like: violet in hard frost, blue, green, yellow, red in the heat. They have
/// a meaning, so they stay as they are whatever the song's colours.
fn warmth(c: f32) -> [f32; 3] {
    const STOPS: [(f32, u32); 6] = [(-12.0, 0x7D7AFF), (0.0, 0x64D2FF), (11.0, 0x4CD9A0), (19.0, 0xFFD60A), (27.0, 0xFF9F0A), (36.0, 0xFF453A)];
    let parts = |hex: u32| [16, 8, 0].map(|s| (hex >> s & 0xFF) as f32 / 255.0);
    let after = STOPS.iter().position(|s| s.0 > c).unwrap_or(STOPS.len());
    let (a, b) = (STOPS[after.saturating_sub(1)], STOPS[after.min(STOPS.len() - 1)]);
    let k = if a.0 == b.0 { 0.0 } else { (c - a.0) / (b.0 - a.0) };
    let (from, to) = (parts(a.1), parts(b.1));
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * k)
}

/// The date and time at such a Unix time, moved by a place's `offset`.
fn there(at: i64) -> SYSTEMTIME {
    when::system(when::local(1970, 1, 1, at))
}

/// "15:00", or "3 PM" where that's how it's said.
fn hour_text(at: i64) -> String {
    let text = sysinfo::time_of(&there(at));
    if text.contains(' ') { text.trim_start_matches('0').replace(":00 ", " ") } else { text }
}

impl App {
    /// It can be opened: the weather is here, with what's to come.
    pub(crate) fn has_forecast(&self) -> bool {
        self.fancy() && self.prefs.has(Part::Forecast) && self.weather_now().is_some_and(|w| !days(&w, when::unix_now()).is_empty())
    }

    pub(crate) fn weather_now(&self) -> Option<Weather> {
        match self.online.as_ref().filter(|_| self.prefs.weather && self.prefs.city.is_some())?.sky() {
            Sky::Here(w) => Some(w),
            _ => None,
        }
    }

    pub(crate) fn sky_shows(&self) -> bool {
        self.sky_open && self.has_forecast()
    }

    /// How tall it is, with the space over it.
    pub(crate) fn sky_h(&self) -> f32 {
        head::GAP + if self.tall() { NOW_H + HOURS_H + DAYS_H + 2.0 * head::GAP } else { DAYS_H }
    }

    /// From `top` on, `w_box` wide from `ox`.
    pub(crate) unsafe fn draw_forecast(&self, t: &Canvas, brush: &ID2D1Brush, top: f32, ox: f32, w_box: f32, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let (Some(w), Some(city)) = (self.weather_now(), &self.prefs.city) else { return Vec::new() };
        let (s, now) = (self.dpi_scale, when::unix_now());
        let fonts = &self.gfx.fonts;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let tall = self.tall();
        let wide = if tall { w_box } else { (w_box - head::GAP) / 2.0 };
        let place = |x: f32, y: f32, h: f32| rect(ox + x * s, (top + y) * s, ox + (x + wide) * s, (top + y + h) * s);
        let tile = |r: &D2D_RECT_F, a: f32| {
            set(0xFFFFFF, a);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: *r, radiusX: head::TILE * s, radiusY: head::TILE * s }, brush);
        };
        // A place in a box, from its corner.
        let within = |r: &D2D_RECT_F, x0: f32, y0: f32, x1: f32, y1: f32| rect(r.left + x0 * s, r.top + y0 * s, r.left + x1 * s, r.top + y1 * s);

        // Now. A click closes it all again.
        self.stagger(t, 3);
        let close = Action::Forecast;
        let r = place(0.0, 0.0, NOW_H);
        tile(&r, 0.06 + 0.05 * self.hot(&close));
        set(0xFFFFFF, 1.0);
        self.gfx.text(t, &city.name, &fonts.pill, within(&r, 16.0, 11.0, wide - 16.0, 29.0), brush);
        self.gfx.text(t, &online::degrees(w.now), &fonts.clock_huge, within(&r, 14.0, 26.0, wide - 60.0, 84.0), brush);
        let (icon, colour) = w.icon();
        set(colour, 1.0);
        self.gfx.icon(t, icon, r.right - 38.0 * s, r.top + 55.0 * s, 34.0 * s, brush);
        set(0xFFFFFF, 1.0);
        self.gfx.text(t, w.words(), &fonts.pill, within(&r, 16.0, 86.0, wide - 16.0, 104.0), brush);
        set(0x98989F, 1.0);
        let rain = w.rain.filter(|r| *r >= 10).map(|r| format!("  ·  Rain {r}%")).unwrap_or_default();
        self.gfx.text(t, &format!("H {}  L {}{rain}", online::degrees(w.high), online::degrees(w.low)), &fonts.time, within(&r, 16.0, 104.0, wide - 16.0, 120.0), brush);
        let hits = vec![(r, close)];

        self.stagger(t, 4);
        let r = place(0.0, NOW_H + head::GAP, HOURS_H);
        tile(&r, 0.06);
        let each = (wide - 12.0) / HOURS as f32;
        for (i, h) in hours(&w, now).iter().enumerate() {
            let x = 6.0 + i as f32 * each;
            set(if h.at <= now { 0xFFFFFF } else { 0x98989F }, 1.0);
            let when = if h.at <= now { "Now".to_string() } else { hour_text(h.at + w.offset) };
            self.gfx.text(t, &when, &fonts.caption, within(&r, x, 12.0, x + each, 26.0), brush);
            let (icon, colour) = online::picture(h.code, h.day);
            set(colour, 1.0);
            self.gfx.icon(t, icon, r.left + (x + each / 2.0) * s, r.top + 44.0 * s, 18.0 * s, brush);
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, &online::degrees(h.now), &fonts.ring_value, within(&r, x, 62.0, x + each, 80.0), brush);
        }

        let r = if tall { place(0.0, NOW_H + HOURS_H + 2.0 * head::GAP, DAYS_H) } else { place(wide + head::GAP, 0.0, DAYS_H) };
        self.stagger(t, 5);
        tile(&r, 0.06);
        let days = days(&w, now);
        let (low, high) = scale(&days);
        let (x0, x1) = (124.0, wide - 48.0);
        for (i, d) in days.iter().enumerate() {
            self.stagger(t, 5 + i / 3);
            let y = 8.0 + i as f32 * ROW_H;
            let line = |a: f32, b: f32| within(&r, a, y, b, y + ROW_H);
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, &sysinfo::weekday_short(&there(d.at + w.offset)), &fonts.bubble_text, line(16.0, 58.0), brush);
            let (icon, colour) = online::picture(d.code, true);
            set(colour, 1.0);
            self.gfx.icon(t, icon, r.left + 70.0 * s, r.top + (y + ROW_H / 2.0) * s, 15.0 * s, brush);
            set(0x98989F, 1.0);
            self.gfx.text(t, &online::degrees(d.low), &fonts.time_right, line(84.0, 116.0), brush);
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, &online::degrees(d.high), &fonts.time_right, line(wide - 44.0, wide - 14.0), brush);
            // From its lowest to its highest, on one scale for all of them.
            let bar = |a: f32, b: f32| D2D1_ROUNDED_RECT { rect: within(&r, a, y + ROW_H / 2.0 - 2.0, b, y + ROW_H / 2.0 + 2.0), radiusX: 2.0 * s, radiusY: 2.0 * s };
            set(0xFFFFFF, 0.1);
            t.FillRoundedRectangle(&bar(x0, x1), brush);
            let at = |c: f32| x0 + (x1 - x0) * (c - low) / (high - low);
            let (a, b) = (at(d.low), at(d.high).max(at(d.low) + 4.0));
            let grown = self.fx_fill(fx_id(("day", i)), 1.0);
            // The colours are those of the degrees, also in between: yellow isn't blue mixed with red.
            let stops: Vec<D2D1_GRADIENT_STOP> = (0..=4).map(|k| {
                let k = k as f32 / 4.0;
                let [r, g, b] = warmth(d.low + (d.high - d.low) * k);
                D2D1_GRADIENT_STOP { position: k, color: D2D1_COLOR_F { r, g, b, a: 1.0 } }
            }).collect();
            let across = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: r.left + a * s, Y: 0.0 }, endPoint: Vector2 { X: r.left + b * s, Y: 0.0 } };
            let key = stops.iter().fold(Key::new(62).f(&[across.startPoint.X, across.endPoint.X]), |k, s| k.f(&[s.color.r, s.color.g, s.color.b]));
            let paint = canvas::brush::<ID2D1LinearGradientBrush>(key, (alpha, Matrix3x2::identity()), || t.raw().CreateLinearGradientBrush(&across, None, &t.raw().CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?));
            if let Ok(paint) = paint {
                t.FillRoundedRectangle(&bar(a, a + (b - a) * grown), &paint);
            }
        }
        hits
    }
}

#[cfg(test)]
#[path = "tests/forecast.rs"]
mod tests;
