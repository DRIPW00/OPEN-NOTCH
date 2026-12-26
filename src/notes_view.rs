//! The tab with your notifications: what's waiting in Windows' notification centre (notes.rs), as the
//! bell in the top bar has it, for those without that too. One of an app's is shown, with how many
//! more are under it. A dot on the tab says that something came since you last looked. New look only;
//! Settings > Pages switches it off.

use super::*;
use notes::Note;

/// Its messages (to the notch): the list changed.
pub(crate) const WM_NOTES: u32 = WM_APP + 55;
const HEAD_H: f32 = 34.0;
const ROW_H: f32 = 60.0;
const TILE_H: f32 = 54.0;
/// So many at once.
const ROWS: usize = 5;

#[derive(Default)]
pub(crate) struct NotesPage {
    /// None: Windows doesn't let us read them.
    all: Option<Vec<Note>>,
    /// The app whose stack is open.
    open: Option<String>,
    scroll: usize,
    /// Those from after this were new as the page was opened.
    since: i64,
}

impl NotesPage {
    pub(crate) fn new(all: Option<Vec<Note>>) -> NotesPage {
        NotesPage { all, ..Default::default() }
    }

    fn rows(&self) -> Vec<(usize, usize)> {
        notes::stacked(self.all.as_deref().unwrap_or_default(), self.open.as_deref())
    }

    fn show(&mut self, all: Option<Vec<Note>>) {
        self.all = all;
        self.scroll = self.scroll.min(self.most());
    }

    fn most(&self) -> usize {
        self.rows().len().saturating_sub(ROWS)
    }

    fn app_of(&self, id: u32) -> Option<String> {
        self.all.iter().flatten().find(|n| n.id == id).map(|n| n.app_id.clone())
    }
}

impl App {
    /// The tab is there.
    fn notes_tab(&self) -> bool {
        self.fancy() && !self.prefs.hidden.contains(&Page::Notes)
    }

    fn notes_open(&self) -> bool {
        self.hovered && !self.in_settings && self.page_kind() == Page::Notes
    }

    /// Windows' list is only looked at while someone may see it: with the bell there, or the card open.
    /// Whether we may read it Windows asks you once, and only as you open the tab.
    pub(crate) fn update_notes(&mut self) {
        let bell = self.desk.is_some() && self.prefs.has(Part::Bar) && self.prefs.bar.contains(&settings::BarItem::Bell);
        let tab = self.hovered && self.notes_tab() && (self.notes_open() || notes::allowed());
        self.notes.set_wanted(!self.rests && (bell || tab));
    }

    /// Something came since you last looked at them.
    pub(crate) fn news(&self) -> bool {
        self.notes.newest() > self.notes_seen
    }

    /// The tab was opened.
    pub(crate) fn notes_shown(&mut self) {
        self.notes_page = NotesPage { since: self.notes_seen, ..NotesPage::new(self.notes.list()) };
        self.notes_seen = self.notes_seen.max(self.notes.newest());
    }

    /// The list changed.
    pub(crate) unsafe fn on_notes(&mut self) {
        self.notes_page.show(self.notes.list());
        if self.notes_open() {
            self.notes_seen = self.notes_seen.max(self.notes.newest());
            self.set_expanded(true);
        }
        self.menu_changed(); // the bell's
        if self.desk.is_some() {
            self.refresh_bar();
        }
        self.redraw();
    }

    /// Open what it's about, and away with it.
    pub(crate) unsafe fn note_open(&mut self, id: u32) {
        let Some(app) = self.notes_page.app_of(id) else { return };
        // Before it's gone from Windows' records.
        let opened = self.banner.as_ref().is_some_and(|b| b.open(id));
        self.notes.remove(vec![id]);
        self.pinned = false;
        self.close_card();
        if !opened {
            apps::start(&app);
        }
    }

    /// Away with one, with all of a closed stack, or with everything (None).
    pub(crate) unsafe fn note_gone(&mut self, id: Option<u32>) {
        let page = &self.notes_page;
        let all = page.all.iter().flatten();
        let ids = match id {
            None => all.map(|n| n.id).collect(),
            Some(id) if page.app_of(id) == page.open => vec![id],
            Some(id) => {
                let app = page.app_of(id);
                all.filter(|n| Some(&n.app_id) == app.as_ref()).map(|n| n.id).collect()
            }
        };
        self.notes.remove(ids);
        self.on_notes();
    }

    /// Open an app's stack, or close it.
    pub(crate) unsafe fn note_stack(&mut self, id: u32) {
        let app = self.notes_page.app_of(id);
        self.notes_page.open = if self.notes_page.open == app { None } else { app };
        self.on_notes();
    }

    pub(crate) fn notes_h(&self) -> f32 {
        match self.notes_page.rows().len() {
            0 => 96.0,
            n => HEAD_H + n.min(ROWS) as f32 * ROW_H - (ROW_H - TILE_H),
        }
    }

    /// The wheel over the list scrolls it; at its ends it changes page as usual.
    pub(crate) unsafe fn wheel_notes(&mut self, x: f32, y: f32, delta: i32) -> bool {
        if !matches!(self.action_at(x, y), Some(Action::NoteOpen(_) | Action::NoteGone(_) | Action::NoteStack(_))) {
            return false;
        }
        let page = &mut self.notes_page;
        let to = if delta > 0 { page.scroll.saturating_sub(1) } else { (page.scroll + 1).min(page.most()) };
        let moved = std::mem::replace(&mut page.scroll, to) != to;
        self.redraw();
        moved
    }

    pub(crate) unsafe fn draw_notes(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let w_box = self.w_box();
        let ox = self.px_w as f32 / 2.0 - w_box / 2.0 * s;
        let down = if self.prefs.edge.sideways() { head::PAD } else { 0.0 };
        let at = |x: f32| ox + x * s;
        let y = |v: f32| (down + v) * s;
        let fonts = &self.gfx.fonts;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let round = |r: D2D_RECT_F, by: f32| t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: by * s, radiusY: by * s }, brush);
        let (page, narrow) = (&self.notes_page, w_box < 300.0);
        let (all, rows) = (page.all.as_deref().unwrap_or_default(), page.rows());
        self.stagger(t, 0);
        if rows.is_empty() {
            set(0xFFFFFF, 0.5);
            let may = page.all.is_some();
            self.gfx.icon(t, if may { Icon::Check } else { Icon::Bell }, at(w_box / 2.0), y(26.0), 17.0 * s, brush);
            let words = match (may, narrow) {
                (true, _) => "You're all caught up",
                (_, true) => "Windows keeps them back",
                _ => "Windows doesn't let OpenNotch read them yet",
            };
            self.gfx.text(t, words, &fonts.small_center, rect(at(0.0), y(40.0), at(w_box), y(58.0)), brush);
            if !may {
                let allow = Action::NotesAllow;
                let r = rect(at(w_box / 2.0 - 50.0), y(64.0), at(w_box / 2.0 + 50.0), y(92.0));
                set(0xFFFFFF, 0.14 + 0.1 * self.hot(&allow));
                round(r, 14.0);
                set(0xFFFFFF, 1.0);
                self.gfx.text(t, "Allow it", &fonts.ring_value, r, brush);
                hits.push((r, allow));
            }
            return hits;
        }
        set(0xFFFFFF, 0.55);
        self.gfx.text(t, &format!("{} waiting", all.len()), &fonts.time, rect(at(6.0), y(0.0), at(w_box - 90.0), y(26.0)), brush);
        let (clear, r) = (Action::NotesClear, rect(at(w_box - 78.0), y(0.0), at(w_box), y(26.0)));
        set(0xFFFFFF, 0.06 + 0.07 * self.hot(&clear));
        round(r, 13.0);
        set(0xFFFFFF, 0.7 + 0.3 * self.hot(&clear));
        self.gfx.text(t, "Clear all", &fonts.small_center, r, brush);
        hits.push((r, clear));
        let now = when::unix_now();
        for (row, (i, more)) in rows.into_iter().skip(page.scroll).take(ROWS).enumerate() {
            let n = &all[i];
            self.stagger(t, 1 + row);
            // Those below a gone one move up into its place.
            let to = HEAD_H + row as f32 * ROW_H;
            let top = self.fx_val(look::kept(("note at", n.id)), to, to);
            let r = rect(at(0.0), y(top), at(w_box), y(top + TILE_H));
            let (open, gone, stack) = (Action::NoteOpen(n.id), Action::NoteGone(n.id), Action::NoteStack(n.id));
            let hot = self.hot(&open).max(self.hot(&gone)).max(self.hot(&stack));
            set(0xFFFFFF, 0.06 + 0.06 * hot);
            round(r, 14.0);
            let half = (if narrow { 11.0 } else { 16.0 } * s).round();
            let mid = (at(if narrow { 18.0 } else { 30.0 }).round(), y(top + TILE_H / 2.0).round());
            self.draw_who(t, brush, n.face.as_ref(), n.pic.as_deref(), &n.app, rect(mid.0 - half, mid.1 - half, mid.0 + half, mid.1 + half), alpha);
            let (x0, x1) = (if narrow { 36.0 } else { 60.0 }, w_box - 14.0);
            // The dot of a new one.
            let mut from = x0;
            if n.at > page.since {
                self.brush.SetColor(&self.accent_now());
                self.brush.SetOpacity(alpha);
                t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: at(x0 + 3.0), Y: y(top + 13.0) }, radiusX: 3.0 * s, radiusY: 3.0 * s }, brush);
                from += 11.0;
            }
            set(0xFFFFFF, 0.5);
            self.gfx.text(t, &n.app, &fonts.time, rect(at(from), y(top + 5.0), at(x1 - 44.0), y(top + 20.0)), brush);
            // When it came; under the pointer, away with it.
            set(0xFFFFFF, 0.5 * (1.0 - hot));
            self.gfx.text(t, &notes::ago(now, n.at), &fonts.time_right, rect(at(x1 - 50.0), y(top + 5.0), at(x1), y(top + 20.0)), brush);
            let cross = rect(at(x1 - 16.0), y(top + 2.0), at(x1 + 8.0), y(top + 24.0));
            set(0xFFFFFF, hot * (0.5 + 0.5 * self.hot(&gone)));
            self.gfx.icon(t, Icon::Close, at(x1 - 5.0), y(top + 12.5), 10.0 * s, brush);
            hits.push((cross, gone));
            // "3 more", or the way back.
            let mut same = all.iter().filter(|o| o.app_id == n.app_id);
            let first = page.open.as_deref() == Some(n.app_id.as_str()) && same.next().is_some_and(|o| o.id == n.id) && same.next().is_some();
            let mut end = x1;
            if more > 0 || first {
                let label = if first { "Less".to_string() } else if narrow { format!("+{more}") } else { format!("{more} more") };
                let wide = self.gfx.measure(&label, &fonts.small_center) / s + 16.0;
                let chip = rect(at(x1 - wide + 4.0), y(top + 30.0), at(x1 + 4.0), y(top + 49.0));
                set(0xFFFFFF, 0.13 + 0.13 * self.hot(&stack));
                round(chip, 9.5);
                set(0xFFFFFF, 0.85);
                self.gfx.text(t, &label, &fonts.small_center, chip, brush);
                hits.push((chip, stack.clone()));
                end -= wide + 4.0;
            }
            set(0xFFFFFF, 0.95);
            self.gfx.rich(t, if n.title.is_empty() { &n.app } else { &n.title }, &fonts.pill, rect(at(x0), y(top + 17.0), at(end), y(top + 35.0)), brush);
            set(0xFFFFFF, 0.6);
            self.gfx.rich(t, &n.text, &fonts.bubble_text, rect(at(x0), y(top + 33.0), at(end), y(top + 50.0)), brush);
            hits.push((r, if more > 0 { stack } else { open }));
        }
        // Where you are in a longer list.
        let most = page.most();
        if most > 0 {
            let (room, all) = (ROWS as f32 * ROW_H - 6.0, (most + ROWS) as f32);
            let bar = room * ROWS as f32 / all;
            let from = HEAD_H + (room - bar) * page.scroll as f32 / most as f32;
            set(0xFFFFFF, 0.25);
            round(rect(at(w_box + 4.0), y(from), at(w_box + 7.0), y(from + bar)), 1.5);
        }
        hits
    }
}

#[cfg(test)]
#[path = "tests/notes_view.rs"]
pub(crate) mod tests;
