//! The month calendar on Home: pure date sums (no internet, nothing stored) and its grid.
//! Opened from Home's date; the arrows step through the months.

use super::*;

/// Rows of the grid are this tall, under a title row and a weekday row (design px).
const ROW_H: f32 = 22.0;
const HEAD_H: f32 = 48.0;
/// The open calendar's height: six weeks, so the card never changes size between months.
pub(crate) const CAL_H: f32 = HEAD_H + 6.0 * ROW_H + 8.0;

/// Days in a month (1–12).
pub(crate) fn days_in(year: i32, month: i32) -> i32 {
    match month {
        2 if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Weekday of a date, 0 = Sunday (Sakamoto's method).
pub(crate) fn weekday(year: i32, month: i32, day: i32) -> i32 {
    const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if month < 3 { year - 1 } else { year };
    (y + y / 4 - y / 100 + y / 400 + T[(month - 1) as usize] + day).rem_euclid(7)
}

/// `(year, month)` moved by `by` months.
pub(crate) fn shift_month(year: i32, month: i32, by: i32) -> (i32, i32) {
    let m = year * 12 + month - 1 + by;
    (m.div_euclid(12), m.rem_euclid(12) + 1)
}

/// The day `by` days from a date: (year, month, day).
pub(crate) fn shift_day(mut year: i32, mut month: i32, day: i32, by: i32) -> (i32, i32, i32) {
    let mut d = day + by;
    while d < 1 {
        (year, month) = shift_month(year, month, -1);
        d += days_in(year, month);
    }
    while d > days_in(year, month) {
        d -= days_in(year, month);
        (year, month) = shift_month(year, month, 1);
    }
    (year, month, d)
}

/// Days from 1 January of year 1 to a date.
pub(crate) fn day_number(year: i32, month: i32, day: i32) -> i32 {
    let y = year - 1;
    y * 365 + y / 4 - y / 100 + y / 400 + (1..month).map(|m| days_in(year, m)).sum::<i32>() + day
}

/// ISO week number: weeks start on Monday, and week 1 has the year's first Thursday.
pub(crate) fn week_number(year: i32, month: i32, day: i32) -> i32 {
    // The week belongs to the year its Thursday is in.
    let to_thursday = 4 - (weekday(year, month, day) + 6) % 7 - 1;
    let (y, m, d) = shift_day(year, month, day, to_thursday);
    (day_number(y, m, d) - day_number(y, 1, 1)) / 7 + 1
}

/// How far a day is from today: "today", "tomorrow", "in 5 days", "3 days ago".
pub(crate) fn away(today: (i32, i32, i32), day: (i32, i32, i32)) -> String {
    match day_number(day.0, day.1, day.2) - day_number(today.0, today.1, today.2) {
        0 => "today".to_string(),
        1 => "tomorrow".to_string(),
        -1 => "yesterday".to_string(),
        n if n > 0 => format!("in {n} days"),
        n => format!("{} days ago", -n),
    }
}

/// What Home's clock steps through: the date, then these.
pub(crate) const FACTS: usize = 4;

/// Fact `which` about today, in two parts (red, grey); None: the date.
pub(crate) fn fact(which: usize, (year, month, day): (i32, i32, i32), up_secs: u64) -> Option<(String, String)> {
    let of_year = day_number(year, month, day) - day_number(year, 1, 1) + 1;
    let length = 337 + days_in(year, 2);
    match which {
        1 => Some((format!("Week {}, ", week_number(year, month, day)), format!("day {of_year} of {length}"))),
        2 => Some((format!("{} days ", length - of_year), format!("left in {year}"))),
        3 => {
            let (d, h, m) = (up_secs / 86400, up_secs / 3600 % 24, up_secs / 60 % 60);
            Some(("PC on for ".to_string(), if d > 0 { format!("{d}d {h}h") } else { format!("{h}h {m}m") }))
        }
        _ => None,
    }
}

/// Column of a weekday (0 = Sunday) when weeks start on `first` (0 = Sunday).
pub(crate) fn column(weekday: i32, first: i32) -> i32 {
    (weekday - first).rem_euclid(7)
}

impl App {
    /// Extra height Home needs for the calendar.
    pub(crate) fn cal_h(&self) -> f32 {
        if self.cal.is_some() { CAL_H } else { 0.0 }
    }

    /// The month grid, `w_box` wide from `ox`, its title row at `top` (design px).
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_calendar(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, top: f32, ox: f32, w_box: f32, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let Some(offset) = self.cal else { return Vec::new() };
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let fonts = &self.gfx.fonts;
        let at = |x: f32| ox + x * s;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let now = sysinfo::now();
        let today = (now.wYear as i32, now.wMonth as i32, now.wDay as i32);
        let (year, month) = shift_month(today.0, today.1, offset);
        let first = sysinfo::first_weekday();
        let width = w_box.min(300.0);
        let x0 = (w_box - width) / 2.0;
        let col = width / 7.0;

        self.stagger(t, 3);
        set(0xFFFFFF, 1.0);
        // The title says about the day under the pointer, or the one picked; else the month.
        // Clicking it goes back to today.
        let over = match self.hover_action {
            Some(Action::CalDay(y, m, d)) if self.fancy() => Some((y, m, d)),
            _ => self.cal_day,
        };
        let title = match over {
            Some((y, m, d)) => format!("{d} {} · {} · week {}", sysinfo::month_name(y, m).chars().take(3).collect::<String>(), away(today, (y, m, d)), week_number(y, m, d)),
            None => format!("{} {year}", sysinfo::month_name(year, month)),
        };
        let title_r = rect(at(x0 + 8.0), top * s, at(x0 + width - 60.0), (top + 24.0) * s);
        self.gfx.text(t, &title, &fonts.pill, title_r, brush);
        if offset != 0 || self.cal_day.is_some() {
            hits.push((title_r, Action::CalToday));
        }
        for (action, x, icon) in [(Action::CalMonth(-1), x0 + width - 42.0, Icon::ChevronLeft), (Action::CalMonth(1), x0 + width - 14.0, Icon::ChevronRight)] {
            let (px, py) = (at(x), (top + 12.0) * s);
            set(0x2C2C2E, 0.4 + 0.6 * self.hot(&action));
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: px, Y: py }, radiusX: 11.0 * s, radiusY: 11.0 * s }, brush);
            set(0xFFFFFF, 1.0);
            self.gfx.icon(t, icon, px, py, 11.0 * s, brush);
            hits.push((rect(px - 13.0 * s, py - 13.0 * s, px + 13.0 * s, py + 13.0 * s), action));
        }
        for c in 0..7 {
            let x = x0 + c as f32 * col;
            set(0x6E6E73, 1.0);
            let name = sysinfo::weekday_letter((first + c) % 7);
            self.gfx.text(t, &name, &fonts.caption, rect(at(x), (top + 28.0) * s, at(x + col), (top + 42.0) * s), brush);
        }
        let start = column(weekday(year, month, 1), first);
        for day in 1..=days_in(year, month) {
            let slot = start + day - 1;
            self.stagger(t, 4 + (slot / 7) as usize);
            let x = x0 + (slot % 7) as f32 * col;
            let y = top + HEAD_H - 4.0 + (slot / 7) as f32 * ROW_H;
            let is_today = (year, month, day) == today;
            let action = Action::CalDay(year, month, day);
            let hot = if self.fancy() { self.hot(&action) } else { 0.0 };
            let outer = self.push_scale(t, 1.0 + 0.18 * hot, at(x + col / 2.0), (y + ROW_H / 2.0) * s);
            // The picked day keeps a ring.
            let ring = if self.cal_day == Some((year, month, day)) { 1.0 } else { 0.0 };
            let ring = self.fx_val(look::kept(("day", year, month, day)), ring, 0.0);
            if ring > 0.01 {
                set(DAY_RED, ring.min(1.0));
                let c = Vector2 { X: at(x + col / 2.0), Y: (y + ROW_H / 2.0) * s };
                t.DrawEllipse(&D2D1_ELLIPSE { point: c, radiusX: 11.0 * s, radiusY: 11.0 * s }, brush, 1.5 * s, None);
            }
            if is_today {
                set(DAY_RED, 1.0);
                let c = Vector2 { X: at(x + col / 2.0), Y: (y + ROW_H / 2.0) * s };
                t.FillEllipse(&D2D1_ELLIPSE { point: c, radiusX: 10.5 * s, radiusY: 10.5 * s }, brush);
            }
            let weekend = matches!((first + slot % 7) % 7, 0 | 6);
            set(if weekend && !is_today { look::mix(0x98989F, 0xFFFFFF, hot) } else { 0xFFFFFF }, 1.0);
            self.gfx.text(t, &day.to_string(), &fonts.label_center, rect(at(x), y * s, at(x + col), (y + ROW_H) * s), brush);
            t.SetTransform(&outer);
            hits.push((rect(at(x), y * s, at(x + col), (y + ROW_H) * s), action));
        }
        hits
    }

    /// The wheel over the open calendar steps through its months.
    pub(crate) unsafe fn wheel_cal(&mut self, x: f32, y: f32, delta: i32) -> bool {
        if !matches!(self.action_at(x, y), Some(Action::CalDay(..) | Action::CalMonth(_) | Action::CalToday)) {
            return false;
        }
        self.wheel += delta;
        if self.wheel.abs() >= SCROLL_STEP {
            self.cal = self.cal.map(|m| m - self.wheel.signum());
            self.wheel = 0;
            self.redraw();
        }
        true
    }
}

#[cfg(test)]
#[path = "tests/calendar.rs"]
mod tests;
