//! The new look's own pages for the top and bottom edges: Home (rolling clock, the week, the
//! battery) and Music (art and title that fly out of the closed notch, a wave for a seek bar).

use super::*;
use look::{fx_id, kept, mix};
use windows::Win32::Graphics::DirectWrite::IDWriteTextFormat;

pub(crate) const NEW_HOME_H: f32 = 124.0;
pub(crate) const NEW_MUSIC_H: f32 = 174.0;
/// Music: the art's place in the content box, and where the text starts (design px).
const ART_Y: f32 = 20.0;
const ART: f32 = 116.0;
const TEXT_X: f32 = 136.0;
/// The closed notch's art and title places (home.rs draw_now_playing_closed).
const CLOSED_ART: f32 = 22.0;
const CLOSED_ART_X: f32 = 12.0;
const CLOSED_TEXT_X: f32 = 42.0;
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
    /// Home and Music have their own pages in the new look on the top and bottom edges.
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
            && !self.in_settings
            && self.hud.is_none()
            && self.hud_mix.value < 0.01
            && self.drop_mix.value < 0.01
            && self.music_mix.value > 0.99
            && !self.claude_shown()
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
        let size = lerp(CLOSED_ART, ART, k) * s;
        let x = lerp(closed_left + CLOSED_ART_X * s, ox, k);
        let y = lerp((32.0 - CLOSED_ART) / 2.0, ART_Y, k) * s;
        self.draw_art(t, brush, &session, x, y, size, lerp(6.0, 24.0, k) * s, 1.0, k > 0.3);
        // The title grows from the closed size to the page's.
        let scale = lerp(13.0 / 19.0, 1.0, k);
        let left = lerp(closed_left + CLOSED_TEXT_X * s, ox + TEXT_X * s, k);
        let mid = lerp(16.0, 43.0, k) * s;
        let right = lerp(closed_left + self.layout.0 * s - 60.0 * s, ox + (self.w_box() - 40.0) * s, k);
        let outer = self.push_scale(t, scale, left, mid);
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.brush.SetOpacity(1.0);
        self.gfx.text(t, &session.title, &self.gfx.fonts.lyric, rect(left, mid - 14.0 * s, left + ((right - left) / scale).max(1.0), mid + 14.0 * s), brush);
        t.SetTransform(&outer);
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
            let v = self.fx_val(kept((slot, n - i)), d as f32 / 10.0, d as f32 / 10.0) * 10.0;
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

        // The time, then the date under it.
        self.stagger(t, 0);
        set(0xFFFFFF, 1.0);
        let clock = Action::Fact;
        let outer = self.push_scale(t, self.give(&clock) - 0.04 * self.hot(&clock), at(0.0), y(56.0));
        self.draw_rolling(t, brush, "home", &self.clock.short, &fonts.clock_huge, at(0.0), y(20.0), y(74.0), alpha);
        t.SetTransform(&outer);
        let digits = self.clock.short.chars().filter(char::is_ascii_digit).count() as f32;
        let rest: String = self.clock.short.chars().filter(|c| !c.is_ascii_digit()).collect();
        let time_w = (digits * self.gfx.measure("0", &fonts.clock_huge) + self.gfx.measure(&rest, &fonts.clock_huge)) / s;
        set(0x98989F, 1.0);
        self.gfx.text(t, &self.clock.marker, &fonts.marker, rect(at(time_w + 6.0), y(48.0), at(time_w + 40.0), y(66.0)), brush);
        hits.push((rect(at(0.0), y(22.0), at(time_w + 32.0), y(94.0)), clock));
        self.stagger(t, 1);
        let now = sysinfo::now();
        // A click on the time turns the date into something else about today.
        let (day, rest) = match calendar::fact(self.fact, (now.wYear as i32, now.wMonth as i32, now.wDay as i32), sysinfo::uptime_secs()) {
            Some(fact) => fact,
            None => (format!("{}, ", self.clock.weekday), format!("{} {}", self.clock.day, self.clock.month)),
        };
        set(DAY_RED, 1.0);
        self.gfx.text(t, &day, &fonts.date_day, rect(at(1.0), y(74.0), at(220.0), y(92.0)), brush);
        let day_w = self.gfx.measure(&day, &fonts.date_day) / s;
        set(0x98989F, 1.0);
        self.gfx.text(t, &rest, &fonts.date, rect(at(1.0 + day_w), y(74.0), at(206.0), y(92.0)), brush);

        // This week: a tap opens the month.
        let first = sysinfo::first_weekday();
        let today_col = calendar::column(now.wDayOfWeek as i32, first);
        let (week_x, col) = (214.0, 31.0);
        let toggle = Action::CalToggle;
        let hot = self.hot(&toggle);
        let panel = rect(at(week_x - 6.0), y(26.0), at(week_x + 7.0 * col + 6.0), y(86.0));
        self.stagger(t, 2);
        let open = if self.cal.is_some() { 1.0 } else { 0.0 };
        set(0xFFFFFF, 0.05 + 0.05 * hot + 0.03 * open);
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: panel, radiusX: y(18.0), radiusY: y(18.0) }, brush);
        hits.push((panel, toggle));
        for c in 0..7 {
            let (_, _, day) = calendar::shift_day(now.wYear as i32, now.wMonth as i32, now.wDay as i32, c - today_col);
            let x = week_x + (c as f32 + 0.5) * col;
            let is_today = c == today_col;
            // The day under the pointer lifts.
            let lift = self.over(("week", c), &rect(at(x - col / 2.0), y(26.0), at(x + col / 2.0), y(86.0)));
            let outer = self.push_scale(t, 1.0 + 0.22 * lift, at(x), y(60.0));
            if is_today {
                let grow = self.fx_val(fx_id("today"), 1.0, 0.0);
                set(DAY_RED, 1.0);
                let r = 13.0 * grow;
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(x), Y: y(65.0) }, radiusX: y(r), radiusY: y(r) }, brush);
            }
            set(if is_today { 0xFFFFFF } else { look::mix(0x7C7C82, 0xFFFFFF, lift) }, 1.0);
            let letter = sysinfo::weekday_letter((first + c) % 7);
            self.gfx.text(t, &letter, &fonts.caption, rect(at(x - 14.0), y(32.0), at(x + 14.0), y(46.0)), brush);
            set(0xFFFFFF, if is_today { 1.0 } else { 0.75 + 0.25 * lift });
            self.gfx.text(t, &day.to_string(), &fonts.ring_value, rect(at(x - 15.0), y(55.0), at(x + 15.0), y(75.0)), brush);
            t.SetTransform(&outer);
        }

        // Battery: a ring that fills as the page comes in.
        self.stagger(t, 4);
        let ring_x = w_box - 24.0;
        if let Some(b) = &self.battery {
            let colour = Self::battery_colour(b);
            // Under the pointer the ring thickens and the number says how long is left.
            let hot = self.over("battery", &rect(at(ring_x - 30.0), y(22.0), at(ring_x + 30.0), y(94.0)));
            let thick = 5.0 + 2.0 * hot;
            set(0xFFFFFF, 0.12);
            t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(ring_x), Y: y(49.0) }, radiusX: y(21.0), radiusY: y(21.0) }, brush, y(thick), None);
            set(colour, 1.0);
            let level = self.fx_fill(fx_id("battery"), b.percent as f32 / 100.0);
            self.gfx.arc(t, at(ring_x), y(49.0), y(21.0), y(thick), level, brush);
            if b.charging {
                self.gfx.icon(t, Icon::Bolt, at(ring_x), y(49.0), y(16.0), brush);
            }
            let text = format!("{}%", (level * 100.0).round() as u32);
            set(colour, 1.0 - hot);
            self.gfx.text(t, &text, &fonts.ring_value, rect(at(ring_x - 30.0), y(76.0), at(ring_x + 30.0), y(94.0)), brush);
            set(0xFFFFFF, hot);
            self.gfx.text(t, &home::battery_status(b), &fonts.small_center, rect(at(ring_x - 48.0), y(77.0), at(ring_x + 48.0), y(93.0)), brush);
        } else {
            self.draw_open_waveform(t, brush, at(w_box), y(49.0), alpha);
        }

        // Camera / mic in use, between the week and the battery.
        self.stagger(t, 3);
        let items = self.privacy_colours();
        let (size, gap) = (26.0, 6.0);
        let total = items.len() as f32 * (size + gap) - gap;
        for (i, (colour, icon, flag)) in items.into_iter().enumerate() {
            let action = Action::Privacy(flag);
            let (px, py) = (at(468.0), y(49.0 - total / 2.0 + size / 2.0 + i as f32 * (size + gap)));
            set(colour, 0.16 + 0.12 * self.hot(&action));
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: px, Y: py }, radiusX: y(size / 2.0), radiusY: y(size / 2.0) }, brush);
            set(colour, 1.0);
            self.gfx.icon(t, icon, px, py, y(14.0), brush);
            hits.push((rect(px - y(size / 2.0), py - y(size / 2.0), px + y(size / 2.0), py + y(size / 2.0)), action));
        }
        hits.extend(self.draw_calendar(t, brush, 104.0, ox, w_box, alpha));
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
        // On screen since the card opened: it flew here (or was here), so it doesn't pop in.
        let landed = flying || self.fx.borrow().opening();

        // Art: breathes with the beat, pops in when the song changes, rests a little smaller
        // while paused. The flying copy draws it (and the title) while the card opens.
        if !flying {
            let key = session.art.as_ref().map_or(0, |a| a.key);
            let fresh = self.fx_val(kept(("art", key)), 1.0, if landed { 1.0 } else { 0.82 });
            let rest = self.fx_val(kept("art-rest"), if playing { 1.0 } else { 0.94 }, 1.0);
            // It leans towards the pointer.
            let over = self.over("art", &rect(at(0.0), y(ART_Y), at(ART), y(ART_Y + ART)));
            let k = fresh * rest * (1.0 + 0.018 * self.beat() + 0.05 * over);
            let outer = self.push_scale(t, k, at(ART / 2.0), y(ART_Y + ART / 2.0));
            self.draw_art(t, brush, &session, at(0.0), y(ART_Y), y(ART), y(24.0), alpha, true);
            t.SetTransform(&outer);
        }

        // App, title, artist. A new song's words slide in; the small print waits for the title
        // to fly past.
        self.stagger(t, 0);
        let arrived = self.hero().map_or(1.0, |k| ((k - 0.75) / 0.25).clamp(0.0, 1.0));
        let dot = if playing { 0x22C55E } else { 0x71717A };
        set(dot, arrived);
        t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(TEXT_X + 3.0), Y: y(23.0) }, radiusX: y(3.0), radiusY: y(3.0) }, brush);
        set(0x98989F, arrived);
        self.gfx.text(t, &session.app_name, &fonts.tab, rect(at(TEXT_X + 12.0), y(15.0), at(330.0), y(31.0)), brush);
        // Other apps with music, straight after it: a click switches to one.
        let mut x = TEXT_X + 12.0 + self.gfx.measure(&session.app_name, &fonts.tab) / s + 10.0;
        for tab in self.tabs().into_iter().skip(1).take(2) {
            let action = Action::Tab(tab.id.clone());
            let w = self.gfx.measure(&tab.app_name, &fonts.tab) / s + 18.0;
            if x + w > w_box {
                break;
            }
            let hot = self.hot(&action);
            let r = rect(at(x), y(13.0), at(x + w), y(33.0));
            set(look::mix(0x1C1C1E, 0x3A3A3D, hot), arrived);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(10.0), radiusY: y(10.0) }, brush);
            set(look::mix(0xB4B4BB, 0xFFFFFF, hot), arrived);
            self.gfx.text(t, &tab.app_name, &fonts.tab, rect(at(x + 9.0), y(15.0), at(x + w), y(31.0)), brush);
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
            self.gfx.text(t, &session.title, &fonts.lyric, rect(at(TEXT_X), y(29.0), at(w_box - 40.0), y(57.0)), brush);
        }
        match &self.notice {
            Some(notice) => {
                set(0xFBBF24, 1.0);
                self.gfx.text(t, notice, &fonts.artist, rect(at(TEXT_X), y(55.0), at(w_box - 40.0), y(75.0)), brush);
            }
            None => {
                set(0xB4B4BB, fade);
                self.gfx.text(t, &session.artist, &fonts.artist, rect(at(TEXT_X), y(55.0), at(w_box - 40.0), y(75.0)), brush);
            }
        }
        t.SetTransform(&outer);
        // The waveform; a click changes its style, and it swells under the pointer.
        let (style, spot) = (Action::EqStyle, rect(at(w_box - 38.0), y(34.0), at(w_box + 5.0), y(70.0)));
        let outer = self.push_scale(t, self.give(&style) + 0.1 * self.hot(&style), at(w_box - 16.0), y(52.0));
        self.draw_open_waveform(t, brush, at(w_box), y(52.0), alpha);
        t.SetTransform(&outer);
        hits.push((spot, style));

        // The wave (live streams have no length: none), its times under the ends.
        self.stagger(t, 1);
        if session.duration > 0.0 {
            let position = session.position_now();
            let progress = (position / session.duration).clamp(0.0, 1.0) as f32;
            let seek = Action::Seek { x0: at(TEXT_X), x1: at(w_box) };
            self.draw_wave_seek(t, brush, at(TEXT_X), at(w_box), y(88.0), progress, playing, alpha, position);
            let r = 5.0 + 2.0 * if session.can_seek { self.hot(&seek) } else { 0.0 };
            set(0xFFFFFF, 1.0);
            let knob_x = lerp(at(TEXT_X), at(w_box), progress);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(knob_x - y(2.0), y(88.0 - r - 1.0), knob_x + y(2.0), y(88.0 + r + 1.0)), radiusX: y(2.0), radiusY: y(2.0) }, brush);
            set(0x98989F, 1.0);
            self.gfx.text(t, &format_time(position), &fonts.time, rect(at(TEXT_X), y(98.0), at(TEXT_X + 60.0), y(112.0)), brush);
            self.gfx.text(t, &time_left(position, session.duration), &fonts.time_right, rect(at(w_box - 60.0), y(98.0), at(w_box), y(112.0)), brush);
            // Where a click would go: its time under the bar, a mark on it.
            let hot = if session.can_seek { self.hot(&seek) } else { 0.0 };
            if let Some((px, _)) = self.pointer.filter(|_| hot > 0.01) {
                let px = px.clamp(at(TEXT_X), at(w_box));
                set(0xFFFFFF, 0.6 * hot);
                t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(px - y(1.0), y(83.0), px + y(1.0), y(93.0)), radiusX: y(1.0), radiusY: y(1.0) }, brush);
                let to = session.duration * ((px - at(TEXT_X)) / (at(w_box) - at(TEXT_X))) as f64;
                let lx = px.clamp(at(TEXT_X + 60.0), at(w_box - 60.0));
                set(0xFFFFFF, hot);
                self.gfx.text(t, &format_time(to), &fonts.ring_value, rect(lx - y(30.0), y(96.0), lx + y(30.0), y(114.0)), brush);
            }
            if session.can_seek {
                hits.push((rect(at(TEXT_X - 6.0), y(78.0), at(w_box + 6.0), y(98.0)), seek));
            }
        }

        // Controls.
        self.stagger(t, 2);
        let cy = 134.0;
        let mid = (TEXT_X + w_box) / 2.0;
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
            button(mid - 136.0, Icon::Shuffle, 16.0, Action::Shuffle, true, on);
        }
        button(mid - 68.0, Icon::Previous, 20.0, Action::Previous, session.can_prev, false);
        button(mid + 68.0, Icon::Next, 20.0, Action::Next, session.can_next, false);
        if let Some(mode) = session.repeat {
            button(mid + 136.0, Icon::Repeat, 16.0, Action::Repeat, true, mode != Repeat::Off);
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
            hits.extend(self.draw_lyrics(t, brush, lines, self.lyrics_position(&session), 158.0, at(0.0), w_box, alpha));
            // More lines, or fewer: a chevron in the block's corner.
            let more = Action::LyricsMore;
            let (px, py) = (at(w_box - 8.0), y(134.0));
            let turn = self.fx_val(kept("lyrics-more"), if self.lyrics_tall { 1.0 } else { 0.0 }, 0.0);
            let mut outer = Matrix3x2::identity();
            t.GetTransform(&mut outer);
            t.SetTransform(&(Matrix3x2::rotation_around(180.0 * turn, Vector2 { X: px, Y: py }) * outer));
            set(0xFFFFFF, 0.35 + 0.65 * self.hot(&more));
            self.gfx.icon(t, Icon::ChevronDown, px, py, y(13.0), brush);
            t.SetTransform(&outer);
            hits.insert(0, (rect(px - y(12.0), py - y(12.0), px + y(12.0), py + y(12.0)), more));
        }
        hits
    }
}

#[cfg(test)]
#[path = "tests/stage.rs"]
mod tests;
