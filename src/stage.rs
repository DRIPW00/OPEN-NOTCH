//! The new look's own pages: Home (rolling clock, the week, the battery) and Music (art and title that
//! fly out of the closed notch, a wave for a seek bar). In the tall card of a side edge the same things
//! are under each other.

use super::*;
use look::{fx_id, kept, mix};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

/// How tall what's on them is (head.rs has the row above).
pub(crate) const NEW_HOME_H: f32 = 84.0;
pub(crate) const NEW_MUSIC_H: f32 = 128.0;
/// In the tall card the cover is as wide as the page, and the rest is under it.
const UNDER: f32 = head::TALL_W + 14.0;
pub(crate) const TALL_MUSIC_H: f32 = UNDER + NEW_MUSIC_H;
/// Home's second row.
const ROW_H: f32 = 52.0;
/// Music: the art's place in the content box, and where the text starts (design px).
const ART: f32 = 128.0;
const TEXT_X: f32 = 146.0;
/// The middle of the title's line, the seek bar's, and the buttons'.
const TITLE_Y: f32 = 29.0;
const SEEK_Y: f32 = 72.0;
const BUTTONS_Y: f32 = 107.0;
/// The wave: distance between crests, and its height each way (design px).
const WAVE_LEN: f32 = 24.0;
const WAVE_AMP: f32 = 3.2;

/// Which digits show while one rolls to the next: `(digit, how far off its line, opacity)`
/// for a rolling value `v` (2.3 = mostly 2, 3 coming in).
pub(crate) fn rolling(v: f32) -> [(u32, f32, f32); 2] {
    let low = v.floor();
    [low, low + 1.0].map(|n| {
        let off = n - v;
        ((n as i32).rem_euclid(10) as u32, off, (1.0 - off.abs()).clamp(0.0, 1.0))
    })
}

/// How far the closed notch's art and title have flown to their places on the page.
fn flight(openness: f32) -> f32 {
    let x = openness.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

impl App {
    /// The new look's wide card, on the top and bottom edges.
    pub(crate) fn staged(&self) -> bool {
        self.fancy() && !self.prefs.edge.sideways()
    }

    /// Opening onto (or closing from) Music: the song's art and title fly between the closed
    /// notch and the page. How far along they are, or None when they're sitting still.
    pub(crate) fn hero(&self) -> Option<f32> {
        // Against this page's real size (openness counts from the shortest page).
        let (closed, full) = (self.closed_size(), self.open_size());
        let along = |now: f32, from: f32, to: f32| (now - from) / (to - from).max(1.0);
        let open = along(self.width.value, closed.0, full.0).min(along(self.height.value, closed.1, full.1));
        let flying = self.staged()
            && !self.on_dock() // it stays in the dock under the card
            && !self.in_settings
            && self.hud.is_none()
            && self.hud_mix.value < 0.01
            && self.drop_mix.value < 0.01
            && self.music_mix.value > 0.99
            && !self.ai_shown_closed()
            && self.page_pos.is_settled()
            && self.page_kind() == Page::Music
            && open > 0.02
            && open < 0.985;
        flying.then(|| flight(open))
    }

    /// The art and title mid-flight, over both the fading closed notch and the page.
    pub(crate) unsafe fn draw_hero(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, k: f32) {
        let Some(session) = self.current().cloned() else { return };
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let closed_left = cx - self.layout.0 * s / 2.0;
        let ox = cx - self.w_box() / 2.0 * s;
        let (art_x, art, round) = self.closed_art();
        let down = self.page_down(Page::Music);
        let size = lerp(art, ART, k) * s;
        let x = lerp(closed_left + art_x * s, ox, k);
        let y = lerp((32.0 - art) / 2.0, down, k) * s;
        self.draw_art(t, brush, &session, x, y, size, lerp(round, head::TILE, k) * s, 1.0, k > 0.3);
        // The title grows from the closed size to the page's.
        let scale = lerp(13.0 / 19.0, 1.0, k);
        let left = lerp(closed_left + (art_x + art + 8.0) * s, ox + TEXT_X * s, k);
        let mid = lerp(16.0, down + TITLE_Y, k) * s;
        let right = lerp(closed_left + self.layout.0 * s - 60.0 * s, ox + (self.w_box() - 40.0) * s, k);
        let outer = self.push_scale(t, scale, left, mid);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.brush.SetOpacity(1.0);
        self.gfx.text(t, &session.title, &self.gfx.fonts.lyric, rect(left, mid - 14.0 * s, left + ((right - left) / scale).max(1.0), mid + 14.0 * s), brush);
        t.SetTransform(&outer);
    }

    /// How wide draw_rolling draws `text`, px.
    pub(crate) unsafe fn rolling_width(&self, text: &str, font: &IDWriteTextFormat) -> f32 {
        if !self.fancy() {
            return self.gfx.measure(text, font);
        }
        let digit = self.gfx.measure("0", font);
        text.chars().map(|c| if c.is_ascii_digit() { digit } else { self.gfx.measure(&c.to_string(), font) }).sum()
    }

    /// `text` with its digits rolling to new values (the clock). `slot` keeps clocks apart.
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_rolling(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, slot: &str, text: &str, font: &IDWriteTextFormat, x: f32, top: f32, bottom: f32, alpha: f32) {
        if !self.fancy() {
            let w = self.gfx.measure(text, font) + 1.0;
            return self.gfx.text(t, text, font, rect(x, top, x + w, bottom), brush);
        }
        let digit_w = self.gfx.measure("0", font);
        let line = (bottom - top) * 0.62;
        let n = text.chars().count();
        let mut x = x;
        for (i, c) in text.chars().enumerate() {
            let one = c.to_string();
            let Some(d) = c.to_digit(10) else {
                self.brush.SetOpacity(alpha);
                let w = self.gfx.measure(&one, font);
                self.gfx.text(t, &one, font, rect(x, top, x + w + 2.0, bottom), brush);
                x += w;
                continue;
            };
            // Counted from the right, so 9:59 → 10:00 keeps its places.
            let v = self.fx_digit(kept((slot, n - i)), d as f32);
            for (digit, off, a) in rolling(v) {
                if a > 0.01 {
                    self.brush.SetOpacity(alpha * a);
                    let w = self.gfx.measure(&digit.to_string(), font);
                    let gx = x + (digit_w - w) / 2.0;
                    self.gfx.text(t, &digit.to_string(), font, rect(gx, top + off * line, gx + w + 2.0, bottom + off * line), brush);
                }
            }
            x += digit_w;
        }
        self.brush.SetOpacity(alpha);
    }

    /// Home: the time (digits roll as it changes) over the date, this week with today lit (tap
    /// it for the month), camera/mic in use, and the battery.
    pub(crate) unsafe fn draw_home_new(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let w_box = self.w_box();
        let ox = self.px_w as f32 / 2.0 - w_box / 2.0 * s;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| v * s;
        let fonts = &self.gfx.fonts;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };

        let tile = |r: &D2D_RECT_F, a: f32| {
            set(0xFFFFFF, a);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: *r, radiusX: y(head::TILE), radiusY: y(head::TILE) }, brush);
        };

        const BATTERY_W: f32 = 84.0;
        let tall = self.tall();
        let date_end = if tall && self.battery.is_some() { w_box - BATTERY_W - head::GAP } else { 208.0 };
        // The time, then the date under it.
        self.stagger(t, 0);
        set(0xFFFFFF, 1.0);
        let clock = Action::Fact;
        let outer = self.push_scale(t, self.give(&clock) - 0.04 * self.hot(&clock), at(4.0), y(40.0));
        self.draw_rolling(t, brush, "home", &self.clock.short, &fonts.clock_huge, at(4.0), y(1.0), y(55.0), alpha);
        t.SetTransform(&outer);
        let digits = self.clock.short.chars().filter(char::is_ascii_digit).count() as f32;
        let rest: String = self.clock.short.chars().filter(|c| !c.is_ascii_digit()).collect();
        let time_w = (digits * self.gfx.measure("0", &fonts.clock_huge) + self.gfx.measure(&rest, &fonts.clock_huge)) / s;
        set(0x98989F, 1.0);
        self.gfx.text(t, &self.clock.marker, &fonts.marker, rect(at(time_w + 10.0), y(29.0), at(time_w + 44.0), y(47.0)), brush);
        hits.push((rect(at(0.0), y(3.0), at(time_w + 36.0), y(78.0)), clock));
        self.stagger(t, 1);
        let now = sysinfo::now();
        // A click on the time turns the date into something else about today.
        let (day, rest) = match calendar::fact(self.fact, (now.wYear as i32, now.wMonth as i32, now.wDay as i32), sysinfo::uptime_secs()) {
            Some(fact) => fact,
            None => (format!("{}, ", self.clock.weekday), format!("{} {}", self.clock.day, self.clock.month)),
        };
        set(DAY_RED, 1.0);
        self.gfx.text(t, &day, &fonts.date_day, rect(at(5.0), y(56.0), at(date_end), y(74.0)), brush);
        let day_w = self.gfx.measure(&day, &fonts.date_day) / s;
        set(0x98989F, 1.0);
        self.gfx.text(t, &rest, &fonts.date, rect(at(5.0 + day_w), y(56.0), at(date_end), y(74.0)), brush);

        // From the right: the battery, if there is one, and this week (or that is under both). A tap
        // opens the month.
        let first = sysinfo::first_weekday();
        let today_col = calendar::column(now.wDayOfWeek as i32, first);
        let side = 7.0;
        let col = if tall { (w_box - 2.0 * side) / 7.0 } else { 32.0 };
        let week_w = 7.0 * col + 2.0 * side;
        let week_x = w_box - week_w - if self.battery.is_some() && !tall { BATTERY_W + head::GAP } else { 0.0 };
        let week = |v: f32| y(v + if tall { NEW_HOME_H + head::GAP } else { 0.0 });
        let toggle = Action::CalToggle;
        let hot = self.hot(&toggle);
        let shown = if tall && self.sky_shows() { 0 } else { 7 };
        let panel = rect(at(week_x), week(0.0), at(week_x + week_w), week(NEW_HOME_H));
        self.stagger(t, 2);
        let open = if self.cal.is_some() { 1.0 } else { 0.0 };
        if shown > 0 {
            tile(&panel, 0.06 + 0.05 * hot + 0.03 * open);
            hits.push((panel, toggle));
        }
        for c in 0..shown {
            let (_, _, day) = calendar::shift_day(now.wYear as i32, now.wMonth as i32, now.wDay as i32, c - today_col);
            let x = week_x + side + (c as f32 + 0.5) * col;
            let is_today = c == today_col;
            // The day under the pointer lifts.
            let lift = self.over(("week", c), &rect(at(x - col / 2.0), week(8.0), at(x + col / 2.0), week(76.0)));
            let outer = self.push_scale(t, 1.0 + 0.22 * lift, at(x), week(44.0));
            if is_today {
                let grow = self.fx_val(fx_id("today"), 1.0, 0.0);
                set(DAY_RED, 1.0);
                let r = 14.0 * grow;
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(x), Y: week(51.0) }, radiusX: y(r), radiusY: y(r) }, brush);
            }
            set(if is_today { 0xFFFFFF } else { look::mix(0x7C7C82, 0xFFFFFF, lift) }, 1.0);
            let letter = sysinfo::weekday_letter((first + c) % 7);
            self.gfx.text(t, &letter, &fonts.caption, rect(at(x - 14.0), week(16.0), at(x + 14.0), week(30.0)), brush);
            set(0xFFFFFF, if is_today { 1.0 } else { 0.75 + 0.25 * lift });
            self.gfx.text(t, &day.to_string(), &fonts.ring_value, rect(at(x - 15.0), week(41.0), at(x + 15.0), week(61.0)), brush);
            t.SetTransform(&outer);
        }

        // Battery: a ring that fills as the page comes in.
        if let Some(b) = &self.battery {
            self.stagger(t, 4);
            let r = rect(at(w_box - BATTERY_W), y(0.0), at(w_box), y(NEW_HOME_H));
            let (cx, cy) = (at(w_box - BATTERY_W / 2.0), y(33.0));
            let colour = Self::battery_colour(b);
            // Under the pointer the ring thickens and the number says how long is left.
            let hot = self.over("battery", &r);
            tile(&r, 0.06 + 0.05 * hot);
            let thick = 4.5 + 1.5 * hot;
            set(0xFFFFFF, 0.12);
            t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: y(18.0), radiusY: y(18.0) }, brush, y(thick), None);
            set(colour, 1.0);
            let level = self.fx_fill(fx_id("battery"), b.percent as f32 / 100.0);
            self.gfx.arc(t, cx, cy, y(18.0), y(thick), level, brush);
            if b.charging {
                self.gfx.icon(t, Icon::Bolt, cx, cy, y(14.0), brush);
            }
            let words = |dy: f32| rect(r.left + y(2.0), y(58.0 + dy), r.right - y(2.0), y(76.0 + dy));
            set(0xFFFFFF, 1.0 - hot);
            self.gfx.text(t, &format!("{}%", (level * 100.0).round() as u32), &fonts.ring_value, words(0.0), brush);
            set(0xFFFFFF, hot);
            self.gfx.text(t, &home::battery_status(b), &fonts.small_center, words(1.0), brush);
        }
        let row = self.home_row();
        if self.sky_shows() {
            hits.extend(self.draw_forecast(t, brush, self.home_top() + head::GAP, ox, w_box, alpha));
        } else if row > 0.0 {
            hits.extend(self.draw_home_row(t, brush, ox, w_box, alpha));
        }
        hits.extend(self.draw_calendar(t, brush, self.home_top() + row + 10.0, ox, w_box, alpha));
        hits
    }

    /// How tall Home's first row is; in the tall card the week is a row of its own.
    pub(crate) fn home_top(&self) -> f32 {
        if self.tall() && !self.sky_shows() { 2.0 * NEW_HOME_H + head::GAP } else { NEW_HOME_H }
    }

    /// Home's second row: the weather, if it's on, and the next thing to do. Its height, with the
    /// space over it; 0 without either. In the tall card they're under each other. All of the weather
    /// takes their place, and the week's in the tall card.
    pub(crate) fn home_row(&self) -> f32 {
        if self.sky_shows() {
            return self.sky_h();
        }
        let task = self.todo.next().is_some() && !self.prefs.hidden.contains(&Page::Todo);
        let n = (self.prefs.weather && self.prefs.city.is_some()) as usize + task as usize;
        (if self.tall() { n } else { n.min(1) }) as f32 * (head::GAP + ROW_H)
    }

    unsafe fn draw_home_row(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, ox: f32, w_box: f32, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let fonts = &self.gfx.fonts;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let city = self.prefs.city.as_ref().filter(|_| self.prefs.weather);
        let task = self.todo.next().filter(|_| !self.prefs.hidden.contains(&Page::Todo));
        let tall = self.tall();
        let each = if city.is_some() && task.is_some() && !tall { (w_box - head::GAP) / 2.0 } else { w_box };
        let first = self.home_top() + head::GAP;
        let tile = |i: f32, a: f32| {
            let (x, top) = if tall { (0.0, (first + i * (ROW_H + head::GAP)) * s) } else { (i * (each + head::GAP), first * s) };
            let r = rect(ox + x * s, top, ox + (x + each) * s, top + ROW_H * s);
            set(0xFFFFFF, a);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: head::TILE * s, radiusY: head::TILE * s }, brush);
            r
        };
        // Two lines, one over the other.
        let words = |r: &D2D_RECT_F, from: f32, end: f32, one: &str, two: &str, colour: u32| {
            let mid = (r.top + r.bottom) / 2.0;
            set(0xFFFFFF, 1.0);
            self.gfx.rich(t, one, &fonts.pill, rect(r.left + from * s, mid - 18.0 * s, r.right - end * s, mid), brush);
            set(colour, 1.0);
            self.gfx.text(t, two, &fonts.time, rect(r.left + from * s, mid, r.right - end * s, mid + 16.0 * s), brush);
        };
        if let Some(city) = city {
            self.stagger(t, 3);
            let more = Action::Forecast;
            let opens = self.has_forecast();
            let hot = if opens { self.hot(&more) } else { 0.0 };
            let r = tile(0.0, 0.06 + 0.05 * hot);
            let mid = (r.top + r.bottom) / 2.0;
            if opens {
                set(0x98989F, 1.0);
                self.gfx.icon(t, Icon::ChevronDown, r.right - 18.0 * s, mid, 11.0 * s, brush);
                hits.push((r, more));
            }
            match self.online.as_ref().map(|o| o.sky()).unwrap_or_default() {
                online::Sky::Here(w) => {
                    let (icon, colour) = w.icon();
                    set(colour, 1.0);
                    self.gfx.icon(t, icon, r.left + 26.0 * s, mid, 22.0 * s, brush);
                    let now = online::degrees(w.now);
                    set(0xFFFFFF, 1.0);
                    self.gfx.text(t, &now, &fonts.lyric, rect(r.left + 48.0 * s, mid - 16.0 * s, r.right, mid + 16.0 * s), brush);
                    let from = 48.0 + self.gfx.measure(&now, &fonts.lyric) / s + 12.0;
                    let rain = w.rain.filter(|r| *r >= 10).map(|r| format!("  ·  Rain {r}%")).unwrap_or_default();
                    words(&r, from, 30.0, &format!("{} in {}", w.words(), city.name), &format!("{} to {}{rain}", online::degrees(w.low), online::degrees(w.high)), 0x98989F);
                }
                sky => {
                    set(0xFFFFFF, 0.5);
                    self.gfx.icon(t, Icon::Cloud, r.left + 26.0 * s, mid, 22.0 * s, brush);
                    let said = if sky == online::Sky::Failed { "Couldn't reach the weather service" } else { "Looking outside" };
                    words(&r, 50.0, 12.0, &city.name, said, 0x98989F);
                }
            }
        }
        if let Some(task) = task {
            self.stagger(t, 4);
            let action = Action::GoTodo;
            let r = tile(if city.is_some() { 1.0 } else { 0.0 }, 0.06 + 0.05 * self.hot(&action));
            let mid = (r.top + r.bottom) / 2.0;
            set(todo::COLOUR, 1.0);
            self.gfx.icon(t, Icon::Todo, r.left + 26.0 * s, mid, 18.0 * s, brush);
            let more = self.todo.open() - 1;
            let (when, late) = task.due.map_or((String::new(), false), |d| todo::due_text(d, when::unix_now()));
            let rest = if more > 0 { format!("{more} more") } else { String::new() };
            let two = [when, rest].into_iter().filter(|p| !p.is_empty()).collect::<Vec<_>>().join("  ·  ");
            words(&r, 48.0, 14.0, &task.text, if two.is_empty() { "Next to do" } else { &two }, if late { DAY_RED } else { 0x98989F });
            hits.push((r, action));
        }
        hits
    }

    /// The seek bar as a wave: it moves while the song plays and lies flat when paused.
    #[allow(clippy::too_many_arguments)]
    unsafe fn draw_wave_seek(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, x0: f32, x1: f32, cy: f32, progress: f32, playing: bool, alpha: f32, position: f64) {
        let s = self.dpi_scale;
        let knob_x = lerp(x0, x1, progress);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.brush.SetOpacity(0.18 * alpha);
        if x1 - knob_x > 10.0 * s {
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(knob_x + 8.0 * s, cy - 1.5 * s, x1, cy + 1.5 * s), radiusX: 1.5 * s, radiusY: 1.5 * s }, brush);
        }
        let amp = WAVE_AMP * s * self.fx_val(kept("wave"), if playing { 1.0 } else { 0.0 }, 0.0);
        let phase = (position * 2.4) as f32;
        let accent = self.accent_now();
        self.brush.SetColor(&accent);
        self.brush.SetOpacity(alpha);
        let len = knob_x - 6.0 * s - x0;
        if len > 1.0 {
            // Rises from flat at the start and settles into the knob.
            let at = |x: f32| {
                let ends = ((x - x0) / (14.0 * s)).min((x0 + len - x) / (14.0 * s)).clamp(0.0, 1.0);
                cy + amp * ends * ((x - x0) / (WAVE_LEN * s) * std::f32::consts::TAU - phase).sin()
            };
            let step = 3.0 * s;
            let points: Vec<Vector2> = (1..=(len / step) as usize).map(|i| x0 + i as f32 * step).chain([x0 + len]).map(|x| Vector2 { X: x, Y: at(x) }).collect();
            self.gfx.polyline(t, Vector2 { X: x0, Y: cy }, &points, 3.0 * s, brush);
        }
    }

    /// Music: big art, the song, the wave, the controls, and the lyrics under them.
    pub(crate) unsafe fn draw_music_new(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let Some(session) = self.current().filter(|s| s.status != Status::Stopped).cloned() else { return hits };
        let s = self.dpi_scale;
        let w_box = self.w_box();
        let ox = self.px_w as f32 / 2.0 - w_box / 2.0 * s;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| v * s;
        let fonts = &self.gfx.fonts;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let playing = session.status == Status::Playing;
        let flying = self.hero().is_some();
        // How large the art is, where the rest begins beside or under it, and how far apart its buttons are.
        let (art, from, low, apart) = if self.tall() { (w_box, 0.0, UNDER, 50.0) } else { (ART, TEXT_X, 0.0, 68.0) };
        // On screen since the card opened: it flew here (or was here), so it doesn't pop in.
        let landed = flying || self.fx.borrow().opening();

        // Art: breathes with the beat, pops in when the song changes, rests a little smaller
        // while paused. The flying copy draws it (and the title) while the card opens.
        if !flying {
            let key = session.art.as_ref().map_or(0, |a| a.key);
            let fresh = self.fx_val(kept(("art", key)), 1.0, if landed { 1.0 } else { 0.82 });
            let rest = self.fx_val(kept("art-rest"), if playing { 1.0 } else { 0.94 }, 1.0);
            // It leans towards the pointer.
            let over = self.over("art", &rect(at(0.0), y(0.0), at(art), y(art)));
            let k = fresh * rest * (1.0 + 0.018 * self.beat() + 0.05 * over);
            let outer = self.push_scale(t, k, at(art / 2.0), y(art / 2.0));
            self.draw_art(t, brush, &session, at(0.0), y(0.0), y(art), y(head::TILE), alpha, true);
            t.SetTransform(&outer);
        }

        self.lower(t, y(low));
        // App, title, artist. A new song's words slide in; the small print waits for the title
        // to fly past.
        self.stagger(t, 0);
        let arrived = self.hero().map_or(1.0, |k| ((k - 0.75) / 0.25).clamp(0.0, 1.0));
        let dot = if playing { 0x22C55E } else { 0x71717A };
        set(dot, arrived);
        t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(from + 3.0), Y: y(8.0) }, radiusX: y(3.0), radiusY: y(3.0) }, brush);
        set(0x98989F, arrived);
        self.gfx.text(t, &session.app_name, &fonts.tab, rect(at(from + 12.0), y(0.0), at(w_box.min(340.0)), y(16.0)), brush);
        // Other apps with music, straight after it: a click switches to one.
        let mut x = from + 12.0 + self.gfx.measure(&session.app_name, &fonts.tab) / s + 10.0;
        for tab in self.tabs().into_iter().skip(1).take(2) {
            let action = Action::Tab(tab.id.clone());
            let w = self.gfx.measure(&tab.app_name, &fonts.tab) / s + 18.0;
            if x + w > w_box {
                break;
            }
            let hot = self.hot(&action);
            let r = rect(at(x), y(-2.0), at(x + w), y(18.0));
            set(look::mix(0x1C1C1E, 0x3A3A3D, hot), arrived);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(10.0), radiusY: y(10.0) }, brush);
            set(look::mix(0xB4B4BB, 0xFFFFFF, hot), arrived);
            self.gfx.text(t, &tab.app_name, &fonts.tab, rect(at(x + 9.0), y(0.0), at(x + w), y(16.0)), brush);
            hits.push((r, action));
            x += w + 6.0;
        }
        let slide = 1.0 - self.fx_val(kept(("song", &session.title, &session.artist)), 1.0, if landed { 1.0 } else { 0.0 });
        let mut outer = Matrix3x2::identity();
        t.GetTransform(&mut outer);
        t.SetTransform(&(Matrix3x2::translation(slide * 26.0 * s, 0.0) * outer));
        let fade = (1.0 - slide).clamp(0.0, 1.0) * arrived;
        if !flying {
            set(0xFFFFFF, fade);
            self.gfx.text(t, &session.title, &fonts.lyric, rect(at(from), y(TITLE_Y - 14.0), at(w_box - 40.0), y(TITLE_Y + 14.0)), brush);
        }
        match &self.notice {
            Some(notice) => {
                set(0xFBBF24, 1.0);
                self.gfx.text(t, notice, &fonts.artist, rect(at(from), y(41.0), at(w_box - 40.0), y(61.0)), brush);
            }
            None => {
                set(0xB4B4BB, fade);
                self.gfx.text(t, &session.artist, &fonts.artist, rect(at(from), y(41.0), at(w_box - 40.0), y(61.0)), brush);
            }
        }
        t.SetTransform(&outer);
        // The waveform; a click changes its style, and it swells under the pointer.
        let (style, spot) = (Action::EqStyle, rect(at(w_box - 38.0), y(20.0), at(w_box + 5.0), y(56.0)));
        let outer = self.push_scale(t, self.give(&style) + 0.1 * self.hot(&style), at(w_box - 16.0), y(38.0));
        self.draw_open_waveform(t, brush, at(w_box), y(38.0), alpha);
        t.SetTransform(&outer);
        hits.push((spot, style));

        // The wave (live streams have no length: none), its times under the ends.
        self.stagger(t, 1);
        if session.duration > 0.0 {
            let position = session.position_now();
            let progress = (position / session.duration).clamp(0.0, 1.0) as f32;
            let seek = Action::Seek { x0: at(from), x1: at(w_box) };
            self.draw_wave_seek(t, brush, at(from), at(w_box), y(SEEK_Y), progress, playing, alpha, position);
            let r = 5.0 + 2.0 * if session.can_seek { self.hot(&seek) } else { 0.0 };
            set(0xFFFFFF, 1.0);
            let knob_x = lerp(at(from), at(w_box), progress);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(knob_x - y(2.0), y(SEEK_Y - r - 1.0), knob_x + y(2.0), y(SEEK_Y + r + 1.0)), radiusX: y(2.0), radiusY: y(2.0) }, brush);
            set(0x98989F, 1.0);
            self.gfx.text(t, &format_time(position), &fonts.time, rect(at(from), y(SEEK_Y + 9.0), at(from + 60.0), y(SEEK_Y + 23.0)), brush);
            self.gfx.text(t, &time_left(position, session.duration), &fonts.time_right, rect(at(w_box - 60.0), y(SEEK_Y + 9.0), at(w_box), y(SEEK_Y + 23.0)), brush);
            // Where a click would go: its time under the bar, a mark on it.
            let hot = if session.can_seek { self.hot(&seek) } else { 0.0 };
            if let Some((px, _)) = self.pointer.filter(|_| hot > 0.01) {
                let px = px.clamp(at(from), at(w_box));
                set(0xFFFFFF, 0.6 * hot);
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(px - y(1.0), y(SEEK_Y - 5.0), px + y(1.0), y(SEEK_Y + 5.0)), radiusX: y(1.0), radiusY: y(1.0) }, brush);
                let to = session.duration * ((px - at(from)) / (at(w_box) - at(from))) as f64;
                let lx = px.clamp(at(from + 60.0), at(w_box - 60.0));
                set(0xFFFFFF, hot);
                self.gfx.text(t, &format_time(to), &fonts.ring_value, rect(lx - y(30.0), y(SEEK_Y - 24.0), lx + y(30.0), y(SEEK_Y - 6.0)), brush);
            }
            if session.can_seek {
                hits.push((rect(at(from - 6.0), y(SEEK_Y - 10.0), at(w_box + 6.0), y(SEEK_Y + 10.0)), seek));
            }
        }

        // Controls.
        self.stagger(t, 2);
        let cy = BUTTONS_Y;
        let mid = (from + w_box) / 2.0;
        let mut button = |x: f32, icon: Icon, size: f32, action: Action, enabled: bool, on: bool| {
            let (px, py) = (at(x), y(cy));
            let outer = self.push_scale(t, self.give(&action), px, py);
            if on {
                self.brush.SetColor(&self.accent_now());
                self.brush.SetOpacity(alpha);
            } else {
                set(0xFFFFFF, if enabled { 1.0 } else { 0.3 });
            }
            self.gfx.icon(t, icon, px, py, y(size), brush);
            if action == Action::Repeat && session.repeat == Some(Repeat::One) {
                self.gfx.text(t, "1", &fonts.badge, rect(px - y(4.0), py - y(4.0), px + y(4.0), py + y(4.0)), brush);
            }
            t.SetTransform(&outer);
            if enabled {
                hits.push((rect(px - y(18.0), py - y(18.0), px + y(18.0), py + y(18.0)), action));
            }
        };
        if let Some(on) = session.shuffle {
            button(mid - 2.0 * apart, Icon::Shuffle, 16.0, Action::Shuffle, true, on);
        }
        button(mid - apart, Icon::Previous, 20.0, Action::Previous, session.can_prev, false);
        button(mid + apart, Icon::Next, 20.0, Action::Next, session.can_next, false);
        if let Some(mode) = session.repeat {
            button(mid + 2.0 * apart, Icon::Repeat, 16.0, Action::Repeat, true, mode != Repeat::Off);
        }
        // Play/pause: a circle while paused, squaring off as it plays; the icons swap by size.
        let pp = Action::PlayPause;
        let (px, py) = (at(mid), y(cy));
        let on = self.fx_val(kept("playing"), if playing { 1.0 } else { 0.0 }, if playing { 1.0 } else { 0.0 }).clamp(0.0, 1.0);
        let outer = self.push_scale(t, self.give(&pp), px, py);
        let (half_w, radius) = (y(lerp(21.0, 25.0, on)), y(lerp(21.0, 14.0, on)));
        let accent = self.accent_now();
        let tint = ((accent.r * 255.0) as u32) << 16 | ((accent.g * 255.0) as u32) << 8 | (accent.b * 255.0) as u32;
        set(mix(tint, 0xFFFFFF, 0.72), if session.can_play_pause { 1.0 } else { 0.3 });
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(px - half_w, py - y(21.0), px + half_w, py + y(21.0)), radiusX: radius, radiusY: radius }, brush);
        set(0x000000, 1.0);
        let (icon, k) = if on > 0.5 { (Icon::Pause, on * 2.0 - 1.0) } else { (Icon::Play, 1.0 - on * 2.0) };
        self.gfx.icon(t, icon, px, py, y(20.0 * lerp(0.4, 1.0, k)), brush);
        t.SetTransform(&outer);
        if session.can_play_pause {
            hits.push((rect(px - y(26.0), py - y(21.0), px + y(26.0), py + y(21.0)), pp));
        }

        if let Some(lines) = self.lyric_lines() {
            self.stagger(t, 3);
            hits.extend(self.draw_lyrics(t, brush, lines, self.lyrics_position(&session), NEW_MUSIC_H + 6.0, at(0.0), w_box, alpha));
        }
        if self.staged() && self.lyric_lines().is_some() {
            // More lines, or fewer: a chevron in the block's corner.
            let more = Action::LyricsMore;
            let (px, py) = (at(w_box - 8.0), y(BUTTONS_Y + 8.0));
            let turn = self.fx_val(kept("lyrics-more"), if self.lyrics_tall { 1.0 } else { 0.0 }, 0.0);
            let mut outer = Matrix3x2::identity();
            t.GetTransform(&mut outer);
            t.SetTransform(&(Matrix3x2::rotation_around(180.0 * turn, Vector2 { X: px, Y: py }) * outer));
            set(0xFFFFFF, 0.35 + 0.65 * self.hot(&more));
            self.gfx.icon(t, Icon::ChevronDown, px, py, y(13.0), brush);
            t.SetTransform(&outer);
            hits.insert(0, (rect(px - y(12.0), py - y(12.0), px + y(12.0), py + y(12.0)), more));
        }
        hits.iter_mut().for_each(|(r, _)| (r.top, r.bottom) = (r.top + y(low), r.bottom + y(low)));
        hits
    }
}

#[cfg(test)]
#[path = "tests/stage.rs"]
mod tests;
