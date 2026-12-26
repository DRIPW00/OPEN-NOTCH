//! To-do: a page to type tasks on and tick them off, and reminders for those with a time, which
//! pop up in the notch until something is done about them (toast.rs). In the new look only.

use super::*;
use banner::{Press, Toast, Tone};
use field::{Field, Focus, Typed};
use when::Again;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC, SND_NODEFAULT};

pub(crate) const TODO_TIMER: usize = 18;
/// Not quite the camera's green: this one follows the theme.
pub(crate) const COLOUR: u32 = 0x31D158;
/// "Later" is this much, s.
const LATER: i64 = 600;
const BOX_H: f32 = 38.0;
const ROW_H: f32 = 36.0;
/// In the tall card the time is under the task.
const TALL_ROW_H: f32 = 46.0;
/// Rows seen at once; the wheel shows more.
const ROWS: usize = 5;
/// Our numbers for pop-ups: Windows' don't get there.
const OURS: u32 = 1 << 30;

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Task {
    id: u32,
    pub(crate) text: String,
    done: bool,
    /// Unix time.
    pub(crate) due: Option<i64>,
    /// You've been reminded, and saw it.
    told: bool,
    /// It has popped up since OpenNotch started; not kept, so one you never answered comes again.
    shown: bool,
    /// Done, it's there again for the next time.
    again: Option<Again>,
}

impl Task {
    /// Its next time after `now` and after the one it's at.
    fn next(&self, now: i64) -> Option<i64> {
        let after = when::local_of(self.due.unwrap_or(now).max(now), None);
        self.again.map(|a| when::unix_of(a.next(after), None))
    }

    /// Done, or not after all; one that comes again goes on to its next time.
    fn tick(&mut self) {
        match self.next(when::unix_now()).filter(|_| !self.done) {
            Some(next) => (self.due, self.told, self.shown) = (Some(next), false, false),
            None => self.done = !self.done,
        }
    }

    /// One you were reminded of but never did: once its next time has come it's about that.
    fn roll(&mut self, now: i64) {
        let (Some(again), Some(due)) = (self.again.filter(|_| self.told), self.due) else { return };
        let after = |at: i64| when::unix_of(again.next(when::local_of(at, None)), None);
        let mut last = due;
        while (last + 1..=now).contains(&after(last)) {
            last = after(last);
        }
        if last != due {
            (self.due, self.told, self.shown) = (Some(last), false, false);
        }
    }
}

#[derive(Default)]
pub(crate) struct Todo {
    tasks: Vec<Task>,
    pub(crate) field: Field,
    scroll: usize,
}

impl Todo {
    pub(crate) fn load() -> Todo {
        Todo { tasks: parse(&store::read_text(store::TASKS)), ..Default::default() }
    }

    fn save(&self) {
        store::write(store::TASKS, text(&self.tasks).as_bytes());
    }

    fn add(&mut self, typed: &str, now: i64) {
        let (text, due, again) = when::read_often(typed, when::local_of(now, None));
        if !text.is_empty() {
            let id = self.tasks.iter().map(|t| t.id).max().unwrap_or(0) % (OURS - 1) + 1;
            self.tasks.push(Task { id, text, done: false, due: due.map(|at| when::unix_of(at, None)), told: false, shown: false, again });
        }
    }

    /// The order they're shown in: what's due first, then the rest as they were added, then what's
    /// done.
    fn order(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.tasks.len()).collect();
        order.sort_by_key(|i| (self.tasks[*i].done, self.tasks[*i].due.unwrap_or(i64::MAX)));
        order
    }

    /// The next one there is to do.
    pub(crate) fn next(&self) -> Option<&Task> {
        self.order().first().map(|i| &self.tasks[*i]).filter(|t| !t.done)
    }

    pub(crate) fn open(&self) -> usize {
        self.tasks.iter().filter(|t| !t.done).count()
    }

    /// Those to be reminded of now, and when the next one after that is.
    fn ring(&mut self, now: i64) -> (Vec<Task>, Option<i64>) {
        let mut due = Vec::new();
        self.tasks.iter_mut().filter(|t| !t.done).for_each(|t| t.roll(now));
        let waits = |t: &Task| !t.done && !t.told && !t.shown;
        for t in self.tasks.iter_mut().filter(|t| waits(t) && t.due.is_some_and(|d| d <= now)) {
            t.shown = true;
            due.push(t.clone());
        }
        let at = |t: &Task| if waits(t) { t.due } else if t.told && !t.done { t.next(now) } else { None };
        (due, self.tasks.iter().filter_map(at).min())
    }

    fn most(&self) -> usize {
        self.tasks.len().saturating_sub(ROWS)
    }
}

/// One a line: done, reminded (and how often it comes again), when, and what.
fn text(tasks: &[Task]) -> String {
    tasks.iter().map(|t| format!("{}\t{}{}\t{}\t{}\n", t.done as u8, t.told as u8, t.again.map_or(String::new(), |a| format!(" {}", a.text())), t.due.unwrap_or(0), t.text.replace(['\n', '\t'], " "))).collect()
}

fn parse(text: &str) -> Vec<Task> {
    let one = |(i, line): (usize, &str)| {
        let mut parts = line.splitn(4, '\t');
        let (done, told, due) = (parts.next()? == "1", parts.next()?, parts.next()?.parse::<i64>().ok()?);
        let (told, again) = told.split_once(' ').map_or((told, None), |(told, again)| (told, Again::parse(again)));
        Some(Task { id: i as u32 + 1, text: parts.next()?.to_string(), done, due: Some(due).filter(|d| *d != 0), told: told == "1", shown: false, again })
    };
    text.lines().enumerate().filter_map(one).collect()
}

/// When it's due, in few words; and whether that has passed.
pub(crate) fn due_text(due: i64, now: i64) -> (String, bool) {
    if due <= now {
        let ago = notes::ago(now, due);
        return (if ago == "now" { ago } else { format!("{ago} ago") }, true);
    }
    let (at, here) = (when::local_of(due, None), when::local_of(now, None));
    let (time, t) = (sysinfo::time_of(&when::system(at)), when::system(at));
    let said = match at.div_euclid(when::DAY) - here.div_euclid(when::DAY) {
        0 => time,
        1 => format!("Tomorrow {time}"),
        2..=6 => format!("{} {time}", sysinfo::date_of(&t, w!("ddd"))),
        _ => format!("{} {time}", sysinfo::date_of(&t, w!("d MMM"))),
    };
    (said, false)
}

impl App {
    fn task(&mut self, id: u32) -> Option<&mut Task> {
        self.todo.tasks.iter_mut().find(|t| t.id == id)
    }

    /// Something about the tasks changed.
    unsafe fn todo_changed(&mut self) {
        self.todo.save();
        self.todo.scroll = self.todo.scroll.min(self.todo.most());
        self.todo_tick();
        if self.hovered {
            self.set_expanded(true);
        }
        self.redraw();
    }

    /// Its buttons.
    pub(crate) unsafe fn on_todo(&mut self, action: &Action) {
        match action {
            Action::TaskBox => return self.focus_on(Focus::Task),
            Action::TaskTick(id) => {
                if let Some(t) = self.task(*id) {
                    t.tick();
                }
            }
            Action::TaskGone(id) => self.todo.tasks.retain(|t| t.id != *id),
            _ => self.todo.tasks.retain(|t| !t.done),
        }
        self.todo_changed();
    }

    /// A key typed in its box.
    pub(crate) unsafe fn type_task(&mut self, ch: u32) {
        let hwnd = self.hwnd;
        match self.todo.field.key(ch, || clip::clipboard_text(hwnd)) {
            Typed::Enter if !self.todo.field.blank() => {
                let typed = std::mem::take(&mut self.todo.field).text;
                self.todo.add(typed.trim(), when::unix_now());
                self.todo.scroll = 0;
                self.todo_changed();
            }
            Typed::Escape if !self.todo.field.text.is_empty() => self.todo.field.clear(),
            Typed::Enter | Typed::Escape => return self.leave_box(true),
            _ => {}
        }
        self.caret_on = true;
        self.redraw();
    }

    /// Remind you of what's due, and come back for the next. While the notch is hidden they wait.
    pub(crate) unsafe fn todo_tick(&mut self) {
        let _ = KillTimer(Some(self.hwnd), TODO_TIMER);
        let off = !self.fancy() || self.prefs.hidden.contains(&Page::Todo);
        if off {
            self.todo.tasks.iter_mut().for_each(|t| t.shown = false); // for when it's back
        }
        // One that's done or gone needn't be on screen any more.
        let open = |id: u32| self.todo.tasks.iter().any(|t| t.id | OURS == id && !t.done && t.shown);
        self.waiting.retain(|w| w.sign.is_none() || open(w.id));
        if self.pop_own().is_some_and(|id| !open(id)) {
            self.end_pop();
        }
        if self.covered_whole() || off {
            return;
        }
        let now = when::unix_now();
        let (due, next) = self.todo.ring(now);
        if !due.is_empty() {
            let _ = PlaySoundW(w!("Notification.Reminder"), None, SND_ALIAS | SND_ASYNC | SND_NODEFAULT);
            for t in due {
                let late = t.due.map_or(String::new(), |d| if now - d < 90 { "It's time".into() } else { format!("It was due {}", due_text(d, now).0) });
                self.waiting.push(Toast { id: t.id | OURS, app: "To-do".into(), title: t.text, text: late, sign: Some((Icon::Todo, COLOUR)), buttons: vec![Press::ours("Later", Tone::Plain), Press::ours("Done", Tone::Good)], stays: true, ..Default::default() });
            }
            self.next_pop();
        }
        if let Some(next) = next {
            // Clocks are changed and PCs sleep: look again at least every ten minutes.
            SetTimer(Some(self.hwnd), TODO_TIMER, ((next - now).clamp(1, 600) * 1000) as u32, None);
        }
    }

    /// A button on a reminder.
    pub(crate) unsafe fn on_reminder(&mut self, id: u32, action: &Action) {
        let now = when::unix_now();
        if let Some(t) = self.task(id & !OURS) {
            match action {
                Action::ToastButton(0) => (t.due, t.shown) = (Some(now + LATER), false),
                Action::ToastButton(_) => t.tick(),
                _ => t.told = true,
            }
        }
        self.end_pop();
        self.todo_changed();
        if *action == Action::Toast {
            self.show_page(Page::Todo);
        }
    }

    fn task_h(&self) -> f32 {
        if self.tall() { TALL_ROW_H } else { ROW_H }
    }

    /// How tall the page is.
    pub(crate) fn todo_h(&self) -> f32 {
        BOX_H + head::GAP + self.todo.tasks.len().clamp(1, ROWS) as f32 * self.task_h() - 4.0 + if self.todo.tasks.len() > ROWS { 14.0 } else { 0.0 }
    }

    /// The wheel over the list scrolls it; at its ends it changes page as usual.
    pub(crate) unsafe fn wheel_todo(&mut self, x: f32, y: f32, delta: i32) -> bool {
        if !matches!(self.action_at(x, y), Some(Action::TaskTick(_) | Action::TaskGone(_))) {
            return false;
        }
        let to = if delta > 0 { self.todo.scroll.saturating_sub(1) } else { (self.todo.scroll + 1).min(self.todo.most()) };
        let moved = std::mem::replace(&mut self.todo.scroll, to) != to;
        self.redraw();
        moved
    }

    pub(crate) unsafe fn draw_todo(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let w_box = self.w_box();
        let ox = self.px_w as f32 / 2.0 - w_box / 2.0 * s;
        let down = if self.prefs.edge.sideways() { head::PAD } else { 0.0 };
        let at = |x: f32| ox + x * s;
        let y = |v: f32| (v + down) * s;
        let fonts = &self.gfx.fonts;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let round = |r: &D2D_RECT_F, by: f32| t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: *r, radiusX: by * s, radiusY: by * s }, brush);
        let (narrow, row_h) = (self.tall(), self.task_h());
        let now = when::unix_now();

        // The box, and when what's typed would be.
        self.stagger(t, 0);
        let typing = self.focus == Some(Focus::Task);
        let (field, done) = (Action::TaskBox, self.todo.tasks.iter().any(|t| t.done));
        let clear_w = if done && !narrow { 88.0 } else { 0.0 };
        let r = rect(at(0.0), y(0.0), at(w_box - clear_w), y(BOX_H));
        set(0xFFFFFF, 0.09 + 0.04 * self.hot(&field) + if typing { 0.05 } else { 0.0 });
        round(&r, BOX_H / 2.0);
        set(0xFFFFFF, 0.6);
        self.gfx.icon(t, Icon::Plus, at(19.0), y(BOX_H / 2.0), 13.0 * s, brush);
        let (_, due, again) = when::read_often(&self.todo.field.text, when::local_of(now, None));
        let when = due.map(|due| due_text(when::unix_of(due, None), now).0).filter(|_| !narrow);
        let sign = if again.is_some() { 15.0 } else { 0.0 }; // it comes again
        let when_w = when.as_ref().map_or(0.0, |w| self.gfx.measure(w, &fonts.time) / s + 18.0 + sign);
        let words = rect(at(34.0), r.top, r.right - (12.0 + when_w) * s, r.bottom);
        self.draw_field(t, brush, words, &self.todo.field, if narrow { "Add a task" } else { "Add a task, like: call mum tomorrow 5pm" }, typing, alpha);
        if let Some(when) = &when {
            let chip = rect(r.right - (when_w + 6.0) * s, r.top + 8.0 * s, r.right - 8.0 * s, r.bottom - 8.0 * s);
            set(COLOUR, 0.2);
            round(&chip, 11.0);
            set(COLOUR, 1.0);
            self.gfx.text(t, when, &fonts.small_center, rect(chip.left + sign * s, chip.top, chip.right, chip.bottom), brush);
            if again.is_some() {
                self.gfx.icon(t, Icon::Repeat, chip.left + 14.0 * s, (chip.top + chip.bottom) / 2.0, 10.0 * s, brush);
            }
        }
        hits.push((r, field));
        if clear_w > 0.0 {
            let clear = Action::TaskClear;
            let r = rect(at(w_box - clear_w + head::GAP), y(0.0), at(w_box), y(BOX_H));
            set(0xFFFFFF, 0.06 + 0.07 * self.hot(&clear));
            round(&r, BOX_H / 2.0);
            set(0xFFFFFF, 0.7 + 0.3 * self.hot(&clear));
            self.gfx.text(t, "Clear done", &fonts.small_center, r, brush);
            hits.push((r, clear));
        }

        let from = BOX_H + head::GAP;
        if self.todo.tasks.is_empty() {
            self.stagger(t, 1);
            set(0x98989F, 1.0);
            self.gfx.text(t, "Nothing to do. Enjoy it.", &fonts.small_center, rect(at(0.0), y(from), at(w_box), y(from + row_h - 4.0)), brush);
            return hits;
        }
        for (row, i) in self.todo.order().into_iter().skip(self.todo.scroll).take(ROWS).enumerate() {
            let one = &self.todo.tasks[i];
            self.stagger(t, 1 + row);
            let (top, h) = (from + row as f32 * row_h, row_h - 4.0);
            let r = rect(at(0.0), y(top), at(w_box), y(top + h));
            let (tick, gone) = (Action::TaskTick(one.id), Action::TaskGone(one.id));
            let hot = self.hot(&tick).max(self.hot(&gone));
            let k = self.fx_val(look::kept(("task", one.id)), one.done as u8 as f32, one.done as u8 as f32).clamp(0.0, 1.0);
            set(0xFFFFFF, (0.07 + 0.06 * hot) * (1.0 - 0.45 * k));
            round(&r, 12.0);
            // The circle fills, and the words are struck through as it does.
            let (cx, cy) = (at(19.0), y(top + h / 2.0));
            let circle = |by: f32| D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: by * s, radiusY: by * s };
            set(0xFFFFFF, (0.35 + 0.4 * self.hot(&tick)) * (1.0 - k));
            t.DrawEllipse(&circle(7.5), brush, 1.6 * s, None);
            if k > 0.01 {
                set(COLOUR, k);
                t.FillEllipse(&circle(8.5 * (0.4 + 0.6 * k)), brush);
                set(0x000000, k);
                self.gfx.icon(t, Icon::Check, cx, cy, 10.0 * k * s, brush);
            }
            let due = one.due.filter(|_| !one.done).map(|d| due_text(d, now));
            let sign = if one.again.is_some() { 15.0 } else { 0.0 };
            let due_w = due.as_ref().filter(|_| !narrow).map_or(0.0, |d| sign + self.gfx.measure(&d.0, &fonts.time) / s + 10.0);
            // One line, or the upper of two.
            let mid = top + h / 2.0 - if narrow && due.is_some() { 8.0 } else { 0.0 };
            let end = w_box - 30.0 - due_w;
            set(0xFFFFFF, 1.0 - 0.6 * k);
            self.gfx.rich(t, &one.text, &fonts.bubble_text, rect(at(36.0), y(mid - 12.0), at(end), y(mid + 12.0)), brush);
            if k > 0.01 {
                let wide = (self.gfx.measure(&one.text, &fonts.bubble_text)).min(at(end) - at(36.0));
                t.FillRectangle(&rect(at(36.0), cy, at(36.0) + wide * k, cy + s), brush);
            }
            if let Some((said, late)) = &due {
                set(if *late { DAY_RED } else { 0x98989F }, 1.0);
                let (x, under) = if narrow { (41.0, y(mid + 16.0)) } else { (end + 13.0, cy) };
                if one.again.is_some() {
                    self.gfx.icon(t, Icon::Repeat, at(x), under, 10.0 * s, brush);
                }
                if narrow {
                    self.gfx.text(t, said, &fonts.time, rect(at(36.0 + sign), under - 8.0 * s, at(end), under + 8.0 * s), brush);
                } else {
                    self.gfx.text(t, said, &fonts.time_right, rect(at(end), y(top), at(w_box - 30.0), y(top + h)), brush);
                }
            }
            // Take it away: listed first, so it wins over the row.
            let xr = rect(at(w_box - 30.0), y(top), at(w_box), y(top + h));
            if hot > 0.01 {
                set(0xFFFFFF, hot * (0.5 + 0.5 * self.hot(&gone)));
                self.gfx.icon(t, Icon::Close, at(w_box - 16.0), cy, 10.0 * s, brush);
            }
            hits.push((xr, gone));
            hits.push((r, tick));
        }
        let more = self.todo.tasks.len().saturating_sub(self.todo.scroll + ROWS);
        if self.todo.tasks.len() > ROWS {
            set(0x98989F, 1.0);
            let said = if more > 0 { format!("{more} more") } else { "That's all of them".into() };
            self.gfx.text(t, &said, &fonts.small_center, rect(at(0.0), y(from + ROWS as f32 * row_h - 4.0), at(w_box), y(from + ROWS as f32 * row_h + 12.0)), brush);
        }
        hits
    }
}

#[cfg(test)]
#[path = "tests/todo.rs"]
pub(crate) mod tests;
