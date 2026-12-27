//! The page of Claude's limits, and of those of other AI tools (ai.rs); the Claude status in the closed notch while the Claude app is focused,
//! and the 90% pop-up's level. The data comes from claude.rs.

use super::*;
use ai::Who;
use connect::Step;

/// On the page with all of them: a box, and on the narrow side card a line for each limit in it.
const AI_BOX: f32 = 68.0;
const AI_LINE: f32 = 28.0;

fn ai_box(side: bool, limits: usize) -> f32 {
    if side { 36.0 + AI_LINE * limits.max(1) as f32 } else { AI_BOX }
}

/// A limit: its name, how much is used and when it starts over, and how long it runs.
type Ring = (String, Option<(f32, i64)>, i64);

/// What there is to show of one of them.
struct Shown {
    state: claude::State,
    plan: String,
    updated: i64,
    limits: Vec<Ring>,
}

impl Shown {
    /// What's wrong, if something is.
    fn message(&self, who: Who) -> Option<&'static str> {
        match (self.state, who) {
            (claude::State::NoLogin, Who::Claude) => Some("Claude Code's sign-in has expired"),
            (claude::State::Error, Who::Claude) => Some("Couldn't reach Claude"),
            (claude::State::Error, Who::Codex) => Some("Couldn't reach ChatGPT"),
            (claude::State::Error, Who::Copilot) => Some("Couldn't reach GitHub"),
            (claude::State::Error, Who::Antigravity) => Some("Couldn't reach Google"),
            (claude::State::NoLimits, _) => Some("No usage limits on this plan"),
            (claude::State::Loading, _) if self.limits.iter().all(|l| l.1.is_none()) => Some("Loading…"),
            (claude::State::Busy, _) => Some("Busy right now. This tries again by itself"),
            _ => None,
        }
    }
}

/// Only so many fit: the fullest, in their own order.
fn fullest(mut limits: Vec<Ring>, room: usize) -> Vec<Ring> {
    let used = |l: &Ring| l.1.map_or(0.0, |w| w.0);
    while limits.len() > room {
        // Of those as full as each other, the last.
        let least = (0..limits.len()).rev().min_by(|a, b| used(&limits[*a]).total_cmp(&used(&limits[*b]))).unwrap_or(0);
        limits.remove(least);
    }
    limits
}

/// What there's to do for one that can't be asked: a click, and what it does.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Offer {
    pub(crate) title: String,
    /// All of it, and in few words.
    pub(crate) note: String,
    short: String,
    pub(crate) button: &'static str,
}

/// `there`: its maker's tool is on this PC.
fn offer(who: Who, there: bool, step: Option<Step>) -> Offer {
    let name = who.about().0;
    let maker = match who {
        Who::Claude => "Anthropic",
        Who::Codex => "OpenAI",
        Who::Copilot => "GitHub",
        Who::Antigravity => "Google",
    };
    let say = |title: String, note: String, short: String, button| Offer { title, note, short, button };
    match step {
        Some(Step::Getting) => say(format!("Getting {maker}'s tool…"), "This can take a few minutes".into(), "A few minutes".into(), "Cancel"),
        Some(Step::Browser(None)) => say("Finish in your browser".into(), "Sign in there. This goes on by itself".into(), "Its page has opened".into(), "Cancel"),
        Some(Step::Browser(Some(code))) => say(format!("Paste {code} in your browser"), "The code is copied already".into(), "It's copied".into(), "Cancel"),
        Some(Step::Failed(why)) => say(format!("{name} isn't set up"), why.into(), why.into(), "Try again"),
        None if there => say(format!("Not signed in to {name}"), format!("Opens {maker}'s page in your browser"), "In your browser".into(), "Sign in"),
        None => say(format!("{name} isn't set up yet"), format!("Installs {maker}'s tool. Its terms apply"), format!("Gets {maker}'s tool"), "Set up"),
    }
}

/// For the closed notch: how long each of the limits runs, and it. Two at most, the fullest of those that
/// run as long as each other.
fn at_a_glance(limits: Vec<Ring>) -> Vec<(String, Option<(f32, i64)>)> {
    let runs = |len: i64| if len <= 0 { String::new() } else if len < 86_400 { format!("{}h", (len + 1800) / 3600) } else { format!("{}d", (len + 43_200) / 86_400) };
    let mut out: Vec<Ring> = Vec::new();
    for l in limits {
        match out.iter_mut().find(|o| runs(o.2) == runs(l.2)) {
            Some(o) if o.1.map_or(-1.0, |u| u.0) < l.1.map_or(-1.0, |u| u.0) => *o = l,
            Some(_) => {}
            None => out.push(l),
        }
    }
    fullest(out, 2).into_iter().map(|l| (runs(l.2), l.1)).collect()
}

impl App {
    /// Whose app is in front, of those that have a tab. It's looked at again and again: only a program's
    /// path is asked for, and only if there's a tab at all.
    pub(crate) unsafe fn ai_in_front(&self, front: HWND) -> Option<Who> {
        let shown = if self.prefs.ai_wanted().is_empty() { Vec::new() } else { self.ai_shown() };
        if shown.is_empty() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(front, Some(&mut pid));
        ai::whose_app(&privacy::process_path(pid)?).filter(|w| shown.contains(w))
    }

    /// Whose limits are on the closed notch in place of the clock: the one's whose app is in front, if
    /// there are numbers to show. However many of them are open, there's only one in front.
    pub(crate) fn ai_closed(&self) -> Option<Who> {
        self.ai_focus.filter(|w| self.prefs.has(w.bar()) && self.prefs.ai_wanted().contains(w) && self.shown(*w).limits.iter().any(|l| l.1.is_some()))
    }

    pub(crate) fn ai_shown_closed(&self) -> bool {
        self.ai_closed().is_some()
    }

    /// Closed while an AI app is in front: "Claude" … [dots] 5h 42% ◔  7d 12% ◔
    pub(crate) unsafe fn draw_ai_closed(&self, who: Who, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let s = self.dpi_scale;
        let w = self.layout.0 * s;
        let cx = self.px_w as f32 / 2.0;
        let (left, right) = (cx - w / 2.0, cx + w / 2.0);
        let h = 32.0 * s;
        let fonts = &self.gfx.fonts;
        let (name, colour, _) = who.about();
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(colour, 1.0));
        self.gfx.text(t, name, &fonts.clock, rect(left + 16.0 * s, 0.0, cx, h), brush);
        // Right to left: weekly, then session; each [label] [percent] [ring].
        let mut x = right - 15.0 * s;
        let (r, width) = (7.5 * s, 2.5 * s);
        let mut limits = at_a_glance(self.shown(who).limits);
        let said = |window: &Option<(f32, i64)>| window.map_or("–".to_string(), |w| format!("{}%", (w.0 * 100.0).round() as u32));
        // A long name, two full ones and the dots don't fit beside each other: then it's the fuller one. (Claude's do.)
        let takes = |l: &(String, Option<(f32, i64)>)| self.gfx.measure(&l.0, &fonts.marker) + self.gfx.measure(&said(&l.1), &fonts.marker) + 2.0 * r + 21.0 * s;
        let dots = self.privacy_colours().len() as f32 * 11.0 * s;
        if who != Who::Claude && limits.len() > 1 && 16.0 * s + self.gfx.measure(name, &fonts.clock) + dots + limits.iter().map(takes).sum::<f32>() + 15.0 * s > w {
            let used = |l: &(String, Option<(f32, i64)>)| l.1.map_or(-1.0, |u| u.0);
            let less = if used(&limits[0]) >= used(&limits[1]) { 1 } else { 0 };
            limits.remove(less);
        }
        for (label, window) in limits.into_iter().rev() {
            let label = label.as_str();
            let used = window.map_or(0.0, |w| w.0);
            let ring_cx = x - r;
            self.brush.SetColor(&rgb(0x3A3A3C, 1.0));
            t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: ring_cx, Y: h / 2.0 }, radiusX: r, radiusY: r }, brush, width, None);
            self.brush.SetColor(&rgb(colour, 1.0));
            self.gfx.arc(t, ring_cx, h / 2.0, r, width, used, brush);
            x = ring_cx - r - 5.0 * s;
            let pct = window.map_or("–".to_string(), |w| format!("{}%", (w.0 * 100.0).round() as u32));
            let pw = self.gfx.measure(&pct, &fonts.marker);
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            self.gfx.text(t, &pct, &fonts.marker, rect(x - pw, 0.0, x + 1.0, h), brush);
            x -= pw + 4.0 * s;
            let lw = self.gfx.measure(label, &fonts.marker);
            self.brush.SetColor(&rgb(0x8E8E93, 1.0));
            self.gfx.text(t, label, &fonts.marker, rect(x - lw, 0.0, x + 1.0, h), brush);
            x -= lw + 12.0 * s;
        }
        self.draw_privacy_dots(t, brush, x + 6.0 * s, h / 2.0, alpha);
    }

    /// The same on a left/right edge (a tall pill): "5h", a ring, "42%", then the same for 7d,
    /// camera/mic dots at the bottom.
    pub(crate) unsafe fn draw_ai_closed_side(&self, who: Who, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let h = self.layout.1 * s;
        let col = |top: f32, bottom: f32| rect(cx - 22.0 * s, top * s, cx + 22.0 * s, bottom * s);
        let fonts = &self.gfx.fonts;
        let (r, width) = (9.0 * s, 3.0 * s);
        self.brush.SetOpacity(alpha);
        for ((label, window), top) in at_a_glance(self.shown(who).limits).into_iter().zip([8.0, 78.0]) {
            self.brush.SetColor(&rgb(0x8E8E93, 1.0));
            self.gfx.text(t, &label, &fonts.caption, col(top, top + 13.0), brush);
            let ring_cy = (top + 29.0) * s;
            self.brush.SetColor(&rgb(0x3A3A3C, 1.0));
            t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: cx, Y: ring_cy }, radiusX: r, radiusY: r }, brush, width, None);
            self.brush.SetColor(&rgb(who.about().1, 1.0));
            self.gfx.arc(t, cx, ring_cy, r, width, window.map_or(0.0, |w| w.0), brush);
            let pct = window.map_or("–".to_string(), |w| format!("{}%", (w.0 * 100.0).round() as u32));
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            self.gfx.text(t, &pct, &fonts.label_center, col(top + 42.0, top + 58.0), brush);
        }
        self.draw_privacy_dots_centred(t, brush, cx, h - 12.0 * s, alpha);
    }

    /// The fuller of the two Claude limits (0–1), for the 90% pop-up.
    pub(crate) fn claude_peak(&self) -> f32 {
        let u = &self.claude_usage;
        u.session.map_or(0.0, |w| w.0).max(u.weekly.map_or(0.0, |w| w.0))
    }

    /// A provider's page: ✳ Claude [plan] … updated, then a big ring for each limit with a pace
    /// marker (how much of the window has passed), the reset time and how usage keeps pace.
    pub(crate) unsafe fn draw_limits(&self, who: Who, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let s = self.dpi_scale;
        let cx = self.px_w as f32 / 2.0;
        let w_box = self.w_box();
        let ox = cx - w_box / 2.0 * s;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| v * s;
        let point = |x: f32, v: f32| Vector2 { X: at(x), Y: y(v) };
        let fonts = &self.gfx.fonts;
        let mut u = self.shown(who);
        u.limits = fullest(u.limits, if self.prefs.edge.sideways() { 2 } else { 4 });
        let (name, colour, sign) = who.about();
        let now = when::unix_now();

        // Title: orange asterisk, "Claude", the plan in an orange tag; "3 min ago" on the right.
        self.brush.SetOpacity(alpha);
        self.brush.SetColor(&rgb(colour, 1.0));
        if who == Who::Claude {
            for k in 0..3 {
                let a = std::f32::consts::PI / 3.0 * k as f32 + std::f32::consts::FRAC_PI_2;
                let (dx, dy) = (a.cos() * 6.0, a.sin() * 6.0);
                t.DrawLine(point(10.0 - dx, 18.0 - dy), point(10.0 + dx, 18.0 + dy), brush, y(2.0), None);
            }
        } else {
            self.gfx.icon(t, sign, at(10.0), y(18.0), y(15.0), brush);
        }
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.gfx.text(t, name, &fonts.pill, rect(at(24.0), y(8.0), at(w_box), y(28.0)), brush);
        if !u.plan.is_empty() {
            let x = 24.0 + self.gfx.measure(name, &fonts.pill) / s + 8.0;
            let w = self.gfx.measure(&u.plan, &fonts.caption) / s + 14.0;
            let tag = rect(at(x), y(10.0), at(x + w), y(26.0));
            self.brush.SetColor(&rgb(colour, 1.0));
            self.brush.SetOpacity(alpha * 0.22);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: tag, radiusX: y(8.0), radiusY: y(8.0) }, brush);
            self.brush.SetOpacity(alpha);
            self.gfx.text(t, &u.plan, &fonts.caption, tag, brush);
        }
        self.brush.SetColor(&rgb(0x6E6E73, 1.0));
        self.gfx.text(t, &claude::ago_text(now, u.updated), &fonts.time_right, rect(at(w_box - 160.0), y(8.0), at(w_box - 6.0), y(28.0)), brush);

        // Not set up, or no longer signed in: what to do about it, in the middle.
        if let Some(offer) = self.ai_offer(who) {
            let place = |top: f32, tall: f32| rect(at(0.0), y(top), at(w_box), y(top + tall));
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            self.gfx.text(t, &offer.title, &fonts.label_center, place(68.0, 20.0), brush);
            self.brush.SetColor(&rgb(0x98989F, 1.0));
            self.gfx.text(t, if self.prefs.edge.sideways() { &offer.short } else { &offer.note }, &fonts.small_center, place(89.0, 18.0), brush);
            return vec![self.draw_offer(t, brush, rect(at(w_box / 2.0 - 56.0), y(118.0), at(w_box / 2.0 + 56.0), y(148.0)), who, offer.button, alpha)];
        }
        let message = u.message(who);
        // With no numbers yet, just the message in the middle.
        if u.limits.iter().all(|l| l.1.is_none()) {
            self.brush.SetColor(&rgb(0x98989F, 1.0));
            self.gfx.text(t, message.unwrap_or("No usage yet"), &fonts.label_center, rect(at(0.0), y(78.0), at(w_box), y(98.0)), brush);
            if u.state == claude::State::NoLogin {
                self.brush.SetColor(&rgb(0x6E6E73, 1.0));
                // Classic's page, as it was.
                let how = if self.prefs.edge.sideways() { "Run claude in a terminal" } else { "Run claude in a terminal and sign in. The Claude app's own sign-in is separate." };
                self.gfx.text(t, how, &fonts.small_center, rect(at(0.0), y(100.0), at(w_box), y(118.0)), brush);
            }
            return Vec::new();
        }
        // Old numbers fade while the latest poll failed; the failure shows under the rings.
        let fade = if message.is_some() { 0.5 } else { 1.0 };
        let col_w = w_box / u.limits.len() as f32;
        let (ring_cy, r, width) = (84.0, 38.0, 7.0);
        for (i, (label, window, len)) in u.limits.iter().enumerate() {
            let (window, len) = (*window, *len);
            let x = col_w * (i as f32 + 0.5);
            let pace = window.and_then(|(used, reset)| claude::pace(used, reset, len, now));
            self.stagger(t, 1 + 2 * i);
            let shown = window.map(|(used, _)| self.fx_fill(look::fx_id((who, i)), used));
            let hot = self.over((who, i), &rect(at(x - col_w / 2.0), y(34.0), at(x + col_w / 2.0), y(176.0)));
            let (r, width) = (r + 2.0 * hot, width + 2.0 * hot);
            self.brush.SetOpacity(alpha * fade);
            self.brush.SetColor(&rgb(0x2C2C2E, 1.0));
            t.DrawEllipse(&D2D1_ELLIPSE { point: point(x, ring_cy), radiusX: y(r), radiusY: y(r) }, brush, y(width), None);
            self.brush.SetColor(&rgb(colour, 1.0));
            if let Some(used) = shown {
                self.gfx.arc(t, at(x), y(ring_cy), y(r), y(width), used, brush);
            }
            // Pace marker: a white tick across the ring at how much of the window has passed.
            if let Some((elapsed, _)) = pace {
                let a = std::f32::consts::TAU * elapsed - std::f32::consts::FRAC_PI_2;
                let (c, sn) = (a.cos(), a.sin());
                let (r0, r1) = (r - width, r + width);
                self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
                t.DrawLine(point(x + c * r0, ring_cy + sn * r0), point(x + c * r1, ring_cy + sn * r1), brush, y(2.5), None);
            }
            self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
            let text = shown.map_or("–".to_string(), |v| format!("{}%", (v * 100.0).round() as u32));
            self.gfx.text(t, &text, &fonts.ring_big, rect(at(x - r), y(ring_cy - 14.0), at(x + r), y(ring_cy + 14.0)), brush);
            self.stagger(t, 2 + 2 * i);
            self.brush.SetOpacity(alpha);
            self.gfx.text(t, label, &fonts.label_center, rect(at(x - col_w / 2.0), y(132.0), at(x + col_w / 2.0), y(146.0)), brush);
            let row = |top: f32| rect(at(x - col_w / 2.0 + 4.0), y(top), at(x + col_w / 2.0 - 4.0), y(top + 15.0));
            self.brush.SetColor(&rgb(0x98989F, 1.0));
            let detail = message.map_or_else(|| window.map_or(String::new(), |(_, reset)| claude::resets_text(now, reset, claude::local_offset(reset, None))), str::to_string);
            self.gfx.text(t, &detail, &fonts.small_center, row(146.0), brush);
            let (hue, words) = match pace.map(|p| p.1).filter(|_| message.is_none()) {
                Some(claude::Pace::Plenty) => (0x30D158, "Plenty left".to_string()),
                Some(claude::Pace::Steady) => (0x98989F, "On pace".to_string()),
                Some(claude::Pace::Ahead(p)) => {
                    let reset = window.map_or(0, |w| w.1);
                    (colour, format!("~{}% by {}", (p * 100.0).round() as u32, claude::clock_text(now, reset, claude::local_offset(reset, None))))
                }
                Some(claude::Pace::RunsOut(out)) => (0xFF453A, format!("Runs out ~{}", claude::clock_text(now, out, claude::local_offset(out, None)))),
                None => (0, String::new()),
            };
            self.brush.SetColor(&rgb(hue, 1.0));
            self.gfx.text(t, &words, &fonts.small_center, row(161.0), brush);
        }
        Vec::new()
    }

    /// All of them on one page: a box each, with a small ring for each of its limits.
    pub(crate) unsafe fn draw_ai(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let s = self.dpi_scale;
        let w_box = self.w_box();
        let ox = self.px_w as f32 / 2.0 - w_box / 2.0 * s;
        let side = self.prefs.edge.sideways();
        let down = if side { head::PAD } else { 0.0 };
        let at = |x: f32| ox + x * s;
        let fonts = &self.gfx.fonts;
        let now = when::unix_now();
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let mut top = down;
        let mut hits = Vec::new();
        for (i, who) in self.ai_shown().into_iter().enumerate() {
            let y = |v: f32| (top + v) * s;
            let u = &self.shown(who);
            let offer = self.ai_offer(who);
            let (name, colour, sign) = who.about();
            let tall = ai_box(side, if offer.is_some() { 1 } else { u.limits.len() });
            self.stagger(t, i);
            let r = rect(at(0.0), y(0.0), at(w_box), y(tall));
            set(0xFFFFFF, 0.06 + 0.03 * self.over(("ai", who), &r));
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: head::TILE * s, radiusY: head::TILE * s }, brush);
            // Who, on what plan, and how old the numbers are.
            let mid = if side { 18.0 } else { tall / 2.0 };
            set(colour, 1.0);
            self.gfx.icon(t, sign, at(24.0), y(mid), 17.0 * s, brush);
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, name, &fonts.pill, if side { rect(at(42.0), y(8.0), at(w_box - 8.0), y(28.0)) } else { rect(at(46.0), y(mid - 19.0), at(170.0), y(mid + 1.0)) }, brush);
            let ago = claude::ago_text(now, u.updated);
            let about = [u.plan.as_str(), ago.as_str()].into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join("  ·  ");
            set(0x98989F, 1.0);
            if !side {
                self.gfx.text(t, &about, &fonts.time, rect(at(46.0), y(mid + 1.0), at(176.0), y(mid + 17.0)), brush);
            }
            if let Some(offer) = offer {
                let button = if side { rect(at(w_box - 72.0), y(7.0), at(w_box - 8.0), y(29.0)) } else { rect(at(w_box - 100.0), y(mid - 15.0), at(w_box - 14.0), y(mid + 15.0)) };
                let end = w_box - if side { 8.0 } else { 108.0 };
                if side {
                    self.gfx.text(t, if matches!(connect::step(who), Some(Step::Browser(Some(_)))) { &offer.title } else { &offer.short }, &fonts.time, rect(at(14.0), y(34.0), at(end), y(52.0)), brush);
                } else {
                    self.gfx.text(t, &offer.note, &fonts.time, rect(at(180.0), y(mid), at(end), y(mid + 16.0)), brush);
                    set(0xFFFFFF, 1.0);
                    self.gfx.text(t, &offer.title, &fonts.pill, rect(at(180.0), y(mid - 17.0), at(end), y(mid)), brush);
                }
                hits.push(self.draw_offer(t, brush, button, who, offer.button, alpha));
                top += tall + head::GAP;
                continue;
            }
            let message = u.message(who);
            // Beside each other their names need the room; at the side they're lines.
            let limits = if side { u.limits.clone() } else { fullest(u.limits.clone(), 2) };
            let known: Vec<_> = limits.iter().filter_map(|l| Some((&l.0, l.1?, l.2))).collect();
            if known.is_empty() {
                let place = if side { rect(at(14.0), y(28.0), at(w_box - 8.0), y(46.0)) } else { rect(at(180.0), y(mid - 9.0), at(w_box - 16.0), y(mid + 9.0)) };
                self.gfx.text(t, message.unwrap_or("No usage yet"), &fonts.time, place, brush);
                top += tall + head::GAP;
                continue;
            }
            let fade = if message.is_some() { 0.5 } else { 1.0 };
            let wide = (w_box - 180.0) / known.len() as f32;
            for (k, (label, (used, reset), len)) in known.into_iter().enumerate() {
                let shown = self.fx_fill(look::fx_id(("ai", who, k)), used);
                let percent = format!("{}%", (shown * 100.0).round() as u32);
                // Only what's worth a warning takes the place of the time it starts over.
                let (hue, words) = match (message, claude::pace(used, reset, len, now)) {
                    (Some(message), _) => (0x98989F, message.to_string()),
                    (_, Some((_, claude::Pace::RunsOut(out)))) => (0xFF453A, format!("Runs out ~{}", claude::clock_text(now, out, claude::local_offset(out, None)))),
                    _ if reset > 0 => (0x98989F, format!("Resets {}", claude::clock_text(now, reset, claude::local_offset(reset, None)))),
                    _ => (0x98989F, String::new()),
                };
                if side {
                    // A line and a bar under it.
                    let line = 30.0 + k as f32 * AI_LINE;
                    set(0xFFFFFF, 0.9 * fade);
                    self.gfx.text(t, label, &fonts.time, rect(at(14.0), y(line), at(w_box - 50.0), y(line + 14.0)), brush);
                    self.gfx.text(t, &percent, &fonts.time_right, rect(at(w_box - 60.0), y(line), at(w_box - 14.0), y(line + 14.0)), brush);
                    let bar = |to: f32| D2D1_ROUNDED_RECT { rect: rect(at(14.0), y(line + 17.0), at(14.0 + (w_box - 28.0) * to), y(line + 21.0)), radiusX: 2.0 * s, radiusY: 2.0 * s };
                    set(0xFFFFFF, 0.14);
                    t.FillRoundedRectangle(&bar(1.0), brush);
                    set(colour, fade);
                    t.FillRoundedRectangle(&bar(shown.clamp(0.02, 1.0)), brush);
                    continue;
                }
                let x = 180.0 + k as f32 * wide;
                let (cx, r) = (x + 22.0, 19.0);
                set(0xFFFFFF, 0.14);
                t.DrawEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(cx), Y: y(mid) }, radiusX: r * s, radiusY: r * s }, brush, 4.5 * s, None);
                set(colour, fade);
                self.gfx.arc(t, at(cx), y(mid), r * s, 4.5 * s, shown, brush);
                set(0xFFFFFF, fade);
                self.gfx.text(t, &percent, &fonts.caption, rect(at(cx - r), y(mid - 9.0), at(cx + r), y(mid + 9.0)), brush);
                self.gfx.text(t, label, &fonts.pill, rect(at(x + 52.0), y(mid - 17.0), at(x + wide), y(mid)), brush);
                set(hue, 1.0);
                self.gfx.text(t, &words, &fonts.time, rect(at(x + 52.0), y(mid), at(x + wide), y(mid + 16.0)), brush);
            }
            top += tall + head::GAP;
        }
        hits
    }

    unsafe fn draw_offer(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, r: D2D_RECT_F, who: Who, label: &str, alpha: f32) -> (D2D_RECT_F, Action) {
        let action = Action::AiConnect(who);
        let round = (r.bottom - r.top) / 2.0;
        self.brush.SetColor(&rgb(0xFFFFFF, 1.0));
        self.brush.SetOpacity((0.14 + 0.1 * self.hot(&action)) * alpha);
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: round, radiusY: round }, brush);
        self.brush.SetOpacity(alpha);
        self.gfx.text(t, label, &self.gfx.fonts.ring_value, r, brush);
        (r, action)
    }

    /// What there's to do before it can be asked; None: nothing. Classic has no such buttons.
    pub(crate) fn ai_offer(&self, who: Who) -> Option<Offer> {
        let step = connect::step(who);
        let out = if who == Who::Claude { !self.claude_present || self.claude_usage.state == claude::State::NoLogin } else { self.ai.get(who).state == claude::State::NoLogin };
        (self.fancy() && (out || step.is_some())).then(|| offer(who, ai::has_tool(who), step))
    }

    /// It got further, or it's done.
    pub(crate) unsafe fn on_connect(&mut self, i: usize, done: bool) {
        let Some(who) = ai::ALL.get(i).map(|a| a.0) else { return };
        if let Some(Step::Browser(Some(code))) = connect::step(who) {
            // GitHub's tool opens nothing by itself unless someone is at a terminal.
            clip::copy_text(self.hwnd, &code);
            apps::show("https://github.com/login/device");
        }
        if done {
            if who == Who::Claude {
                self.claude.again();
                self.claude_usage = self.claude.get();
                self.update_ai(); // its page is there now
            } else {
                self.ai.again(who);
            }
            let (name, colour, sign) = who.about();
            self.show_note(sign, colour, format!("Signed in to {name}"), "Signed in");
        }
        self.prefs_changed();
        if self.hovered {
            self.set_expanded(true);
        }
        self.redraw();
    }

    /// Those switched on that there's something to say about, in the order they're listed.
    fn ai_shown(&self) -> Vec<Who> {
        ai::ALL.iter().map(|a| a.0).filter(|w| self.prefs.ai.contains(w) && (*w != Who::Claude || self.claude_present)).collect()
    }

    /// The pages for them, where Claude's is in the order.
    pub(crate) fn ai_pages(&self) -> Vec<Page> {
        let shown = self.ai_shown();
        if self.ai_together() {
            return vec![Page::Claude];
        }
        shown.into_iter().map(|w| match w {
            Who::Claude => Page::Claude,
            Who::Codex => Page::Codex,
            Who::Copilot => Page::Copilot,
            Who::Antigravity => Page::Antigravity,
        }).collect()
    }

    /// All on one tab: there's more than one, and that's how you want them.
    pub(crate) fn ai_together(&self) -> bool {
        self.fancy() && self.prefs.ai_one && self.ai_shown().len() > 1
    }

    /// How tall the page with all of them is.
    pub(crate) fn ai_h(&self) -> f32 {
        let side = self.prefs.edge.sideways();
        self.ai_shown().into_iter().map(|w| ai_box(side, if self.ai_offer(w).is_some() { 1 } else { self.shown(w).limits.len() }) + head::GAP).sum::<f32>() - head::GAP
    }

    fn shown(&self, who: Who) -> Shown {
        if who == Who::Claude {
            let u = &self.claude_usage;
            let limits = vec![("5-hour session".to_string(), u.session, claude::SESSION_SECS), ("Weekly".to_string(), u.weekly, claude::WEEK_SECS)];
            return Shown { state: u.state, plan: u.plan.clone(), updated: u.updated, limits };
        }
        let u = self.ai.get(who);
        Shown { state: u.state, plan: u.plan, updated: u.updated, limits: u.limits.into_iter().map(|l| (l.name, Some((l.used, l.reset)), l.len)).collect() }
    }

    /// What's switched on in Settings > AI usage changed.
    pub(crate) unsafe fn ai_chosen(&mut self) {
        self.prefs.save();
        self.update_ai();
        self.prefs_changed();
        if self.hovered {
            self.set_expanded(true);
        }
        self.redraw();
    }

    pub(crate) unsafe fn update_ai(&mut self) {
        let before = self.page_kind();
        let on = self.prefs.ai_wanted().contains(&Who::Claude);
        self.claude.set_on(on);
        self.claude_present = on && claude::present();
        let who: &[Who] = if self.fancy() { self.prefs.ai_wanted() } else { &[] };
        self.ai.want(who, self.hwnd);
        self.ai_focus = self.ai_focus.filter(|w| self.ai_shown().contains(w));
        self.after_shelf_change(before); // pages came or went
        self.update_stats_wanted();
    }

    /// New numbers: draw them, and say so once if a limit is nearly used up.
    pub(crate) unsafe fn on_ai(&mut self) {
        if self.ai_focus.is_some_and(|w| w != Who::Claude) {
            self.claude_resize(); // the first of them take the clock's place
        }
        for who in self.prefs.ai.clone().into_iter().filter(|w| *w != Who::Claude) {
            let (name, colour, sign) = who.about();
            for l in self.ai.get(who).limits.into_iter().filter(|l| l.used >= 0.9) {
                if self.fullscreen || !self.prefs.has(Part::Limits) {
                    continue; // nobody would see it: next time
                }
                // The same one can be said to end a little sooner or later each time.
                if self.ai_warned.insert((who, l.name.clone()), l.reset).is_none_or(|was| (was - l.reset).abs() > 600) {
                    let percent = format!("{}%", (l.used * 100.0).round() as u32);
                    // Google's begin with a model's name, and can be too long: then it's that which is cut.
                    let text = if who == Who::Antigravity { format!("{name} {percent}: {}", l.name) } else { format!("{name}: {} {percent} used", l.name.to_lowercase()) };
                    self.show_note(sign, colour, text, &percent);
                }
            }
        }
        self.prefs_changed(); // one may have to be set up first
        if self.hovered && matches!(self.page_kind(), Page::Claude | Page::Codex | Page::Copilot | Page::Antigravity) {
            self.set_expanded(true); // there may be more or fewer of them
            self.redraw();
        }
    }

    /// Claude focus or its numbers changed: swap the bar / clock for the Claude status.
    pub(crate) unsafe fn claude_resize(&mut self) {
        if !self.hovered {
            self.set_bar_mode(self.covered);
            self.set_expanded(false);
        }
        self.redraw();
    }
}

#[cfg(test)]
#[path = "tests/claude_view.rs"]
mod tests;
