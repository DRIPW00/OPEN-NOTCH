//! What drops down from the top bar (desk.rs): the tray icons, the keyboard languages, and
//! turning the PC off; and what pops up from an app in the dock (jump.rs). One small window for all. It takes the keyboard while it's open,
//! and closes on Esc, on a click anywhere else, and when something in it is chosen.

use super::*;
use apps::{Asked, Power, POWER};
use dock::Button;
use jump::{Jump, Pick, Verb};
use sheet::{Body, Clicks, Glide, Pour, Sheet};
use std::sync::Arc;
use tray_host::TrayIcon;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayoutList, HKL};

/// The apps or the tray icons changed (to the bar's window).
pub(crate) const WM_MENU: u32 = WM_APP + 41;

const PAD: f32 = 8.0;
const ROW: f32 = 34.0;
const HEAD: f32 = 26.0;
const CELL: f32 = 44.0;
const COLS: usize = 5;
/// The name under the tray icons.
const NAME_H: f32 = 26.0;
const RADIUS: f32 = 16.0;
/// Around it on its sheet, for the moment it's a little larger than itself.
const ROOM: f32 = 18.0;
/// How far it ends up from the bar, or from the dock.
const LOOSE: f32 = 6.0;
const LOOSE_DOCK: f32 = 12.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Tray,
    Lang,
    Power,
    /// Your notifications.
    Notes,
    /// An app in the dock.
    App,
    /// An app in Start, which stays open behind it.
    Choose,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    /// Which of the icons shown.
    Tray(usize),
    Lang(isize),
    Power(Power),
    /// A notification, by its number: open its app, or forget it; and all of them.
    Note(u32),
    NoteGone(u32),
    NotesClear,
    /// Show the others of its app too, or put them away again.
    NoteMore(u32),
    /// One of the app's own lines.
    Jump(usize),
    /// Start the app, or another one of it.
    Start,
    /// Close all its windows.
    Close,
    /// Pin it to the dock, or to Start; or take it off.
    Pin(bool),
    PinStart(bool),
    /// What Windows can do with it.
    Verb(Verb),
}

/// Places to click, on the sheet.
type Spots = Vec<(D2D_RECT_F, Act)>;

/// A line of a menu that has lines.
struct Row {
    /// None: a heading.
    act: Option<Act>,
    icon: Option<Icon>,
    pic: Option<Arc<pics::Pic>>,
    name: String,
}

impl Row {
    fn new(act: Act, icon: Option<Icon>, name: &str) -> Row {
        Row { act: Some(act), icon, pic: None, name: name.to_string() }
    }

    fn height(&self) -> f32 {
        if self.act.is_some() { ROW } else { HEAD }
    }
}

/// An app that was right-clicked in Start, until it's known what can be done with it.
pub(crate) struct Choosing {
    app: Button,
    jump: Jump,
    start: HWND,
    at: (f32, f32),
}

pub(crate) struct Menu {
    pub(crate) kind: Kind,
    sheet: Sheet,
    at: (i32, i32),
    pour: Pour,
    /// Its size, design px; how tall is on its way to what's in it.
    wide: f32,
    tall: Spring,
    /// The edges of what it pours out of, on its sheet.
    from: (f32, f32),
    glide: Glide,
    /// The window you were in, to go back to.
    front: HWND,
    /// Windows' box of tray icons has had the keyboard since (missing.rs).
    lent: bool,
    hover: Option<Act>,
    pointer: Option<(f32, f32)>,
    /// Something that closes your apps, clicked once.
    sure: Asked,
    /// The app that Uninstall was clicked once for.
    unsure: Asked<String>,
    clicks: Clicks,
    icons: Vec<TrayIcon>,
    /// The tray has shown a name: it keeps the room for it.
    named: bool,
    notes: NotesView,
    rows: Vec<Row>,
    /// The app it's for, and what reads its lines.
    app: Option<(Button, Jump)>,
    spots: Vec<(D2D_RECT_F, Act)>,
}

/// The notifications as they're shown.
#[derive(Default)]
struct NotesView {
    /// None: Windows doesn't let us read them.
    all: Option<Vec<notes::Note>>,
    /// The app whose stack is open.
    open: Option<String>,
    /// Those from after this are new.
    seen: i64,
    /// How far each row is down the list, and how much of it is there (to 100).
    places: HashMap<u32, (Spring, Spring)>,
    /// On their way out.
    going: Vec<Going>,
    scroll: Option<Spring>,
}

struct Going {
    note: notes::Note,
    top: f32,
    /// How much of it is left, to 100, and how long until it goes.
    left: Spring,
    wait: f32,
    /// Taken away, not only put back in its stack.
    off: bool,
}

impl NotesView {
    fn rows(&self) -> Vec<(usize, usize)> {
        notes::stacked(self.all.as_deref().unwrap_or_default(), self.open.as_deref())
    }

    /// Show this list from now on: what's new comes in, what's gone slides out, the rest moves up.
    fn change(&mut self, all: Option<Vec<notes::Note>>) {
        let was = std::mem::replace(&mut self.all, all).unwrap_or_default();
        self.arrange(&was);
    }

    fn arrange(&mut self, was: &[notes::Note]) {
        let first = self.places.is_empty() && self.going.is_empty();
        let rows = self.rows();
        let all = self.all.as_deref().unwrap_or_default();
        let ids: Vec<u32> = rows.iter().map(|r| all[r.0].id).collect();
        let mut gone: Vec<(u32, f32)> = self.places.iter().filter(|p| !ids.contains(p.0)).map(|p| (*p.0, p.1 .0.value)).collect();
        gone.sort_by(|a, b| a.1.total_cmp(&b.1));
        for (i, (id, top)) in gone.into_iter().enumerate() {
            self.places.remove(&id);
            if let Some(note) = was.iter().find(|n| n.id == id) {
                let mut left = Spring::new(100.0);
                left.set_target(0.0, spring::VANISH);
                self.going.push(Going { note: note.clone(), top, left, wait: i.min(NOTES) as f32 * look::STAGGER_S, off: !all.iter().any(|n| n.id == id) });
            }
        }
        for (i, id) in ids.into_iter().enumerate() {
            let top = i as f32 * NOTE_H;
            let place = self.places.entry(id).or_insert_with(|| (Spring::new(if first { top } else { (top - NOTE_H).max(0.0) }), Spring::new(if first { 100.0 } else { 0.0 })));
            place.0.set_target(top, spring::MOVE);
            place.1.set_target(100.0, spring::APPEAR);
        }
        let most = self.most(rows.len());
        if let Some(scroll) = &mut self.scroll {
            scroll.set_target(scroll.target.min(most), spring::MOVE);
        }
    }

    /// How far it can be scrolled.
    fn most(&self, rows: usize) -> f32 {
        rows.saturating_sub(NOTES) as f32 * NOTE_H
    }

    fn wheel(&mut self, delta: i32) {
        let most = self.most(self.rows().len());
        let scroll = self.scroll.get_or_insert_with(|| Spring::new(0.0));
        scroll.set_target((scroll.target - delta as f32 / 120.0 * NOTE_H).clamp(0.0, most), spring::MOVE);
    }

    /// Those that go when this one does: a closed stack goes whole.
    fn with(&self, id: u32) -> Vec<u32> {
        let all = self.all.as_deref().unwrap_or_default();
        let Some(n) = all.iter().find(|n| n.id == id) else { return Vec::new() };
        if self.open.as_deref() == Some(n.app_id.as_str()) { vec![id] } else { all.iter().filter(|o| o.app_id == n.app_id).map(|o| o.id).collect() }
    }

    /// True while anything in it moves.
    fn step(&mut self, dt: f32) -> bool {
        let mut moving = !self.going.is_empty();
        for spring in self.places.values_mut().flat_map(|p| [&mut p.0, &mut p.1]).chain(&mut self.scroll) {
            moving |= !spring.is_settled();
            spring.step(dt);
        }
        for g in &mut self.going {
            if g.wait > 0.0 { g.wait -= dt } else { g.left.step(dt) }
        }
        self.going.retain(|g| g.left.value > 1.0);
        moving
    }
}

/// The notifications' list: this wide, each this tall, and no more of them at once.
const NOTES_W: f32 = 348.0;
const NOTE_H: f32 = 62.0;
const NOTES: usize = 7;
const NOTES_HEAD: f32 = 36.0;

fn notes_height(n: usize) -> f32 {
    PAD * 2.0 + NOTES_HEAD + NOTE_H * n.clamp(1, NOTES) as f32
}

/// The tray's size, unscaled, for that many icons.
/// Without the line for a name, which opens once there's one to show.
fn tray_size(n: usize) -> (f32, f32) {
    let cols = n.clamp(4, COLS);
    (PAD * 2.0 + CELL * cols as f32, PAD * 2.0 + CELL * n.div_ceil(cols).max(1) as f32)
}

/// How large a tray icon is drawn, px, when `most` is what's meant for it: one that's only a
/// little smaller as it is, because stretching would blur it.
fn tray_px(own: u32, most: f32) -> f32 {
    let (own, most) = (own as f32, most.round());
    if own < most && own >= 0.7 * most { own } else { most }
}

/// What Windows can do with an app, as it's called here.
pub(crate) fn verb_name(verb: Verb) -> (Icon, &'static str) {
    match verb {
        Verb::Admin => (Icon::Shield, "Run as administrator"),
        Verb::Folder => (Icon::Folder, "Open file location"),
        Verb::Uninstall => (Icon::Trash, "Uninstall"),
    }
}

/// The lines for an app: its own, then what goes for every app. `in_start`: it was clicked there,
/// and is pinned there or not.
fn app_rows(app: &Button, found: jump::Found, in_start: Option<bool>) -> Vec<Row> {
    let mut rows: Vec<Row> = found.lines.into_iter().map(|l| Row { act: l.at.map(Act::Jump), icon: None, pic: l.pic.or_else(|| app.pic.clone()), name: l.name }).collect();
    if !rows.is_empty() {
        rows.push(Row { act: None, icon: None, pic: None, name: app.name.clone() });
    }
    if !app.starts.is_empty() {
        rows.push(Row { pic: app.pic.clone(), ..Row::new(Act::Start, None, if app.running > 0 { "Open another" } else { "Open" }) });
    }
    let verb = |v: Verb| (in_start.is_some() && found.verbs.contains(&v)).then(|| Row::new(Act::Verb(v), Some(verb_name(v).0), verb_name(v).1));
    rows.extend([Verb::Admin, Verb::Folder].into_iter().filter_map(verb));
    if let Some(pinned) = in_start {
        rows.push(Row::new(Act::PinStart(!pinned), Some(Icon::Pin), if pinned { "Unpin from Start" } else { "Pin to Start" }));
    }
    // One we couldn't start again can't stay in the dock.
    if app.pinned || !app.starts.is_empty() {
        rows.push(Row::new(Act::Pin(!app.pinned), Some(if app.pinned { Icon::PinSolid } else { Icon::Pin }), if app.pinned { "Unpin from dock" } else { "Pin to dock" }));
    }
    rows.extend(verb(Verb::Uninstall));
    match app.windows.len() {
        0 => {}
        1 => rows.push(Row::new(Act::Close, Some(Icon::Close), "Close")),
        n => rows.push(Row::new(Act::Close, Some(Icon::Close), &format!("Close all {n} windows"))),
    }
    rows
}

/// Where a menu this tall goes for a click at `y`: below it, else above it, else as low as it can.
/// `room` of its height is only empty space at its end; `screen`: from the bar to the bottom.
fn beside(y: i32, tall: i32, room: i32, screen: (i32, i32)) -> i32 {
    let above = y - tall + room;
    if y + tall - room <= screen.1 {
        y
    } else if above >= screen.0 {
        above
    } else {
        (screen.1 - tall + room).max(screen.0)
    }
}

/// Every keyboard language, by name.
unsafe fn languages() -> Vec<(isize, String)> {
    let mut all = [HKL::default(); 16];
    let n = GetKeyboardLayoutList(Some(&mut all)).max(0) as usize;
    all[..n.min(16)]
        .iter()
        .map(|l| {
            let mut name = [0u16; 80];
            let id = l.0 as usize as u32 & 0xFFFF;
            let n = windows::Win32::Globalization::GetLocaleInfoW(id, windows::Win32::Globalization::LOCALE_SLOCALIZEDDISPLAYNAME, Some(&mut name));
            (l.0 as isize, String::from_utf16_lossy(&name[..(n.max(1) - 1) as usize]))
        })
        .collect()
}

impl App {
    /// A click on the bar: open that menu, or close it if it's the one that's open.
    pub(crate) unsafe fn toggle_menu(&mut self, kind: Kind, x0: f32, x1: f32) {
        let was = self.menu.as_ref().filter(|m| !m.pour.closing()).map(|m| (m.kind, m.front));
        if was.is_some_and(|(k, _)| k == kind) {
            return self.close_menu(true);
        }
        let front = was.map_or_else(|| self.front_app(), |(_, front)| front);
        self.show_menu(kind, front, None, (x0, x1, 0.0));
    }

    /// Windows+N: the notifications, out of the bell.
    pub(crate) unsafe fn notes_key(&mut self) {
        let Some(desk) = &self.desk else { return };
        let w = desk.sheet.size.0 as f32;
        // The bar may be out of sight.
        let (x0, x1) = desk.hits.iter().find(|h| h.2 == settings::BarItem::Bell).map_or((w - 60.0 * self.dpi_scale, w - 20.0 * self.dpi_scale), |h| (h.0, h.1));
        // Windows lets the program that sent the last input take the keyboard.
        keys::nudge();
        self.toggle_menu(Kind::Notes, x0, x1);
        if self.covered_whole() && self.menu.is_some() {
            self.show_over();
        }
    }

    /// The dock's menu for an app, over its icon: `x` on the screen.
    pub(crate) unsafe fn app_menu(&mut self, app: Button, x: f32) {
        let was = self.menu.as_ref().filter(|m| !m.pour.closing()).map(|m| (m.app.as_ref().map(|a| a.0.id.clone()), m.front));
        if was.as_ref().is_some_and(|(id, _)| id.as_ref() == Some(&app.id)) {
            return self.close_menu(true);
        }
        let front = was.map_or_else(|| self.front_app(), |(_, front)| front);
        let jump = Jump::start(&app.id, app.target.clone(), false, None);
        let half = 20.0 * self.dpi_scale;
        let found = jump.wait();
        self.show_menu(Kind::App, front, Some((app, jump, found)), (x - half, x + half, 0.0));
    }

    /// The same for an app in Start, at the pointer (on the screen).
    pub(crate) unsafe fn choose_menu(&mut self, app: Button, start: HWND, (x, y): (f32, f32)) {
        let Some(desk) = &self.desk else { return };
        // Windows takes some 0.3 s the first time: it opens once that's known (choose_ready).
        let jump = Jump::start(&app.id, app.target.clone(), true, Some((desk.sheet.hwnd, WM_MENU)));
        self.choosing = Some(Choosing { app, jump, start, at: (x, y) });
    }

    /// What can be done with the app you right-clicked in Start is known: show it, if Start is
    /// still there.
    pub(crate) unsafe fn choose_ready(&mut self) {
        if !self.start.as_ref().is_some_and(|s| !s.closing()) {
            self.choosing = None;
        }
        let Some(found) = self.choosing.as_ref().and_then(|c| c.jump.ready()) else { return };
        if let Some(Choosing { app, jump, start, at: (x, y) }) = self.choosing.take() {
            self.show_menu(Kind::Choose, start, Some((app, jump, found)), (x, x + 1.0, y));
        }
    }

    /// `at`: the ends of what it comes out of, and for one in Start how far down.
    unsafe fn show_menu(&mut self, kind: Kind, front: HWND, app: Option<(Button, Jump, jump::Found)>, at: (f32, f32, f32)) {
        self.peek.want(None);
        self.choosing = None;
        // The one that was open goes back while this one comes.
        if let Some(mut old) = self.menu.take() {
            old.pour.close();
            self.menu_was = Some(old);
        }
        if kind != Kind::Choose {
            self.close_start(false); // it doesn't hear that it's no longer in front: we're busy
        }
        let Ok(menu) = self.new_menu(kind, front, app, at) else { return };
        let hwnd = menu.sheet.hwnd;
        self.menu = Some(menu);
        self.in_use();
        if let Some(desk) = self.desk.as_ref().filter(|_| kind == Kind::Tray) {
            desk.tray.look(); // an app may have come since that never says so
        }
        if kind == Kind::Notes {
            self.notes_seen = self.notes_seen.max(self.notes.newest());
            self.refresh_bar();
        }
        let _ = self.draw_menu();
        glass::show_window(hwnd, SW_SHOWNA);
        keys::nudge();
        let _ = SetForegroundWindow(hwnd);
        self.start_afresh();
    }

    unsafe fn new_menu(&self, kind: Kind, front: HWND, app: Option<(Button, Jump, jump::Found)>, (x0, x1, down): (f32, f32, f32)) -> Result<Menu> {
        let desk = self.desk.as_ref().ok_or(E_FAIL)?;
        let mut notes = NotesView { seen: self.notes_seen, ..Default::default() };
        if kind == Kind::Notes {
            notes.change(self.notes.list());
        }
        let mut menu = Menu {
            kind,
            sheet: Sheet::new(w!("OpenNotchMenu"), menu_proc, WINDOW_EX_STYLE(0))?,
            at: (0, 0),
            pour: Pour::new(),
            wide: 0.0,
            tall: Spring::new(0.0),
            from: (0.0, 0.0),
            glide: Glide::new(),
            front,
            lent: false,
            hover: None,
            pointer: None,
            sure: Asked::default(),
            unsure: Asked::default(),
            clicks: Clicks::default(),
            icons: if kind == Kind::Tray { desk.tray.icons() } else { Vec::new() },
            named: false,
            notes,
            rows: match &app {
                Some((app, _, found)) => app_rows(app, found.clone(), (kind == Kind::Choose).then(|| self.pinned_in_start(&app.id))),
                None => self.menu_rows(kind, front),
            },
            app: app.map(|(app, jump, _)| (app, jump)),
            spots: Vec::new(),
        };
        // Under what was clicked, inside the screen.
        let mut bar = RECT::default();
        GetWindowRect(desk.sheet.hwnd, &mut bar)?;
        self.fit_menu(&mut menu)?;
        let s = self.dpi_scale;
        let (edge, room, w) = (6.0 * s, ROOM * s, menu.wide * s);
        // The dock says where on the screen, the bar where on itself.
        let (x0, x1) = if matches!(kind, Kind::App | Kind::Choose) { (x0, x1) } else { (x0 + bar.left as f32, x1 + bar.left as f32) };
        // One at the pointer goes to its right.
        let left = if kind == Kind::Choose { x0 } else { (x0 + x1 - w) / 2.0 }.min(bar.right as f32 - w - edge).max(bar.left as f32 + edge);
        menu.at.0 = (left - room) as i32;
        menu.at.1 = match kind {
            Kind::App => desk.dock.bar.top - menu.sheet.size.1,
            Kind::Choose => beside(down as i32, menu.sheet.size.1, (ROOM * s) as i32, (bar.bottom, desk.dock.bar.bottom)),
            _ => bar.bottom,
        };
        menu.from = (x0 - menu.at.0 as f32, x1 - menu.at.0 as f32);
        Ok(menu)
    }

    unsafe fn menu_rows(&self, kind: Kind, front: HWND) -> Vec<Row> {
        match kind {
            Kind::Lang => {
                let now = desk::layout_of(front);
                languages().into_iter().map(|(id, name)| Row::new(Act::Lang(id), (id == now).then_some(Icon::Check), &name)).collect()
            }
            Kind::Power => POWER.iter().map(|(what, icon, name)| Row::new(Act::Power(*what), Some(*icon), name)).collect(),
            _ => Vec::new(),
        }
    }

    /// Give the menu a size for what's in it, and a canvas for the most there can be.
    unsafe fn fit_menu(&self, menu: &mut Menu) -> Result<()> {
        let (w, h, most) = match menu.kind {
            Kind::Tray => {
                let (w, h) = tray_size(menu.icons.len());
                (w, h + if menu.named || menu.icons.is_empty() { NAME_H } else { 0.0 }, h + NAME_H)
            }
            Kind::Notes => (NOTES_W, notes_height(menu.notes.rows().len()), notes_height(NOTES)),
            kind => {
                let wide = match kind {
                    Kind::Lang => 250.0,
                    Kind::App | Kind::Choose => 264.0,
                    _ => 216.0,
                };
                let tall = PAD * 2.0 + menu.rows.iter().map(Row::height).sum::<f32>();
                (wide, tall, tall)
            }
        };
        if menu.wide == 0.0 {
            menu.tall = Spring::new(h);
        }
        menu.tall.set_target(h, spring::MOVE);
        menu.wide = w;
        let (right, was) = (menu.at.0 + menu.sheet.size.0, menu.sheet.size.0);
        let gap = if menu.kind == Kind::App { LOOSE_DOCK } else { LOOSE };
        let size = |v: f32| (v * self.dpi_scale).ceil() as i32;
        menu.sheet.fit((size(w + 2.0 * ROOM), size(most + gap + ROOM)))?;
        if was != 0 {
            // A column more or less: it stays in its corner.
            let by = right - menu.sheet.size.0 - menu.at.0;
            menu.at.0 += by;
            menu.from = (menu.from.0 - by as f32, menu.from.1 - by as f32);
        }
        Ok(())
    }

    /// Let it flow back. `back`: return to the window you were in.
    pub(crate) unsafe fn close_menu(&mut self, back: bool) {
        let Some(menu) = self.menu.as_mut().filter(|m| !m.pour.closing()) else { return };
        menu.pour.close();
        if back && !menu.front.is_invalid() {
            let _ = SetForegroundWindow(menu.front);
        }
        self.start_animation();
    }

    /// The tray icons or the notifications changed.
    pub(crate) unsafe fn menu_changed(&mut self) {
        let Some(mut menu) = self.menu.take() else { return };
        if let (Kind::Tray, Some(desk)) = (menu.kind, &self.desk) {
            menu.icons = desk.tray.icons();
            let _ = self.fit_menu(&mut menu);
        }
        if menu.kind == Kind::Notes {
            menu.notes.change(self.notes.list());
            self.notes_seen = self.notes_seen.max(self.notes.newest());
            let _ = self.fit_menu(&mut menu);
        }
        self.menu = Some(menu);
        let _ = self.draw_menu();
        self.start_animation();
    }

    /// Step its coming, going and highlight. True while it's moving.
    pub(crate) unsafe fn step_menu(&mut self, dt: f32) -> bool {
        // The one before, on its way back.
        if let Some(mut old) = self.menu_was.take() {
            old.pour.step(dt);
            if !old.pour.gone() && self.paint_menu(&mut old).is_ok() {
                self.menu_was = Some(old);
            }
        }
        let going = self.menu_was.is_some();
        let Some(menu) = &mut self.menu else { return going };
        let list = menu.notes.step(dt);
        let mut moving = menu.pour.step(dt) | menu.glide.step(dt) | list | !menu.tall.is_settled();
        menu.tall.step(dt);
        if menu.pour.gone() {
            self.menu = None;
            self.in_use();
            self.check_covered(); // which looked away while it was open
            self.leave_over();
            return going || self.over_full.is_some();
        }
        if moving {
            let _ = self.draw_menu();
        }
        if list {
            // Rows move under a pointer that doesn't.
            let at = self.menu.as_ref().and_then(|m| m.pointer);
            self.menu_hover(at);
            moving = true;
        }
        moving || going
    }

    pub(crate) unsafe fn draw_menu(&mut self) -> Result<()> {
        let Some(mut menu) = self.menu.take() else { return Ok(()) };
        gfx::moves(menu.pour.moves());
        let drawn = self.paint_menu(&mut menu);
        gfx::moves(false);
        self.menu = Some(menu);
        drawn
    }

    unsafe fn paint_menu(&self, menu: &mut Menu) -> Result<()> {
        let s = self.dpi_scale;
        let y = |v: f32| v * s;
        let (w, h) = (menu.wide, menu.tall.value);
        let up = menu.kind == Kind::App; // the dock is below
        let sheet = (menu.sheet.size.0 as f32, menu.sheet.size.1 as f32);
        let gap = y(if up { LOOSE_DOCK } else { LOOSE });
        // As if it hung from the top of its sheet, from the bar's lower edge.
        let loose = menu.pour.loose();
        let to = rect(y(ROOM), gap, y(ROOM + w), gap + y(h));
        let mut r = menu.pour.between(rect(menu.from.0, 0.0, menu.from.1, 0.0), to);
        r.top = gap * loose;
        r.bottom = r.bottom.max(r.top);
        // It hangs from the bar by the notch's own curves until it lets go; from a pill it can't.
        let held = if self.pill() || menu.kind == Kind::Choose { RADIUS } else { -SHOULDER };
        let body = Body { r, top: y(held + (RADIUS - held) * loose), bottom: y(RADIUS), up: up.then_some(sheet.1) };
        let aside = r.left - to.left; // what's in it comes along with its edge
        let origin = (y(ROOM), if up { sheet.1 - gap - y(h) } else { gap });
        let mut spots = Vec::new();
        self.on_sheet(&menu.sheet, |t, brush| {
            // Between it and what it's from: too faint to see, but the pointer and clicks go no
            // further. The title bar of a maximised window is right there.
            if menu.kind != Kind::Choose {
                self.ink(0x000000, 1.0 / 255.0);
                t.FillRectangle(&if up { rect(r.left, sheet.1 - r.top, r.right, sheet.1) } else { rect(r.left, 0.0, r.right, r.top) }, brush);
            }
            self.draw_body(t, brush, &body, || {
                if menu.kind == Kind::Choose {
                    // Start is right behind it, and glass doesn't blur windows of ours.
                    self.ink(0x000000, 0.8);
                    t.FillRectangle(&r, brush);
                }
                t.SetTransform(&Matrix3x2::translation(origin.0 + aside, origin.1));
                self.paint_inside(t, brush, menu, (w, h), &mut spots);
                t.SetTransform(&Matrix3x2::identity());
            });
        })?;
        for (r, _) in &mut spots {
            *r = rect(r.left + origin.0, r.top + origin.1, r.right + origin.0, r.bottom + origin.1);
        }
        menu.spots = spots;
        menu.sheet.show(Some(menu.at), 1.0)
    }

    unsafe fn paint_inside(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, menu: &Menu, (w, h): (f32, f32), spots: &mut Vec<(D2D_RECT_F, Act)>) {
        let s = self.dpi_scale;
        let y = |v: f32| v * s;
        let fonts = &self.gfx.fonts;
        // From the side it comes from.
        let row = |i: usize| {
            let (a, dy) = menu.pour.row(i);
            (a, if menu.kind == Kind::App { dy } else { -dy })
        };
        self.arriving(t, (row(0).0, 0.0), menu.glide.lit().map_or(rect(0.0, 0.0, y(w), y(h)), |g| g.0), || self.draw_lit(t, brush, &menu.glide, 10.0));
        match menu.kind {
            Kind::Tray => {
                let cols = ((w - 2.0 * PAD) / CELL).round().max(1.0) as usize;
                let lit = (menu.glide.strength(), &menu.hover);
                for (i, icon) in menu.icons.iter().enumerate() {
                    let (x, top) = (PAD + (i % cols) as f32 * CELL, PAD + (i / cols) as f32 * CELL);
                    let act = Act::Tray(i);
                    let (a, dy) = row(i / cols + i % cols);
                    // It pops up to its size, and the one under the pointer swells.
                    let rest = tray_px(icon.pic.as_ref().map_or(0, |p| p.size), y(20.0));
                    let swell = if *lit.1 == Some(act) { y(4.0).round() * lit.0 } else { 0.0 };
                    let half = (rest + swell) * (0.4 + 0.6 * a) / 2.0;
                    let mid = (y(x + CELL / 2.0), y(top + CELL / 2.0 + dy));
                    self.draw_pic(t, brush, icon.pic.as_deref(), &icon.tip, rect(mid.0 - half, mid.1 - half, mid.0 + half, mid.1 + half), a);
                    spots.push((rect(y(x + 2.0), y(top + 2.0), y(x + CELL - 2.0), y(top + CELL - 2.0)), act));
                }
                let (name, a) = match menu.hover {
                    Some(Act::Tray(i)) => (menu.icons.get(i).map(|i| i.tip.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default(), lit.0),
                    _ if menu.icons.is_empty() => ("No tray icons".to_string(), row(1).0),
                    _ => return,
                };
                self.ink(0xFFFFFF, 0.8 * a);
                let end = h - PAD;
                self.gfx.text(t, &name, &fonts.small_center, rect(y(PAD), y(end - NAME_H + 4.0), y(w - PAD), y(end + 2.0)), brush);
            }
            Kind::Notes => self.paint_notes(t, brush, menu, (w, h), spots),
            _ => {
                let mut top = PAD;
                for (i, line) in menu.rows.iter().enumerate() {
                    let r = rect(y(PAD), y(top), y(w - PAD), y(top + line.height()));
                    let middle = top + line.height() / 2.0;
                    top += line.height();
                    spots.extend(line.act.map(|act| (r, act)));
                    self.arriving(t, row(i), r, || {
                        let Some(act) = line.act else {
                            self.ink(0xFFFFFF, 0.5);
                            return self.gfx.text(t, &line.name, &fonts.time, rect(y(PAD + 10.0), r.top, r.right, r.bottom), brush);
                        };
                        let sure = match act {
                            Act::Power(p) => menu.sure.is(&p),
                            Act::Verb(Verb::Uninstall) => menu.app.as_ref().is_some_and(|a| menu.unsure.is(&a.0.id)),
                            _ => false,
                        };
                        if sure {
                            self.ink(DAY_RED, 0.9);
                            self.round_box(t, brush, r, 10.0);
                        }
                        // The icon leans towards the pointer.
                        let k = if menu.hover == Some(act) { menu.glide.strength() } else { 0.0 };
                        self.ink(0xFFFFFF, 0.8 + 0.2 * k);
                        if let Some(icon) = line.icon {
                            self.gfx.icon(t, icon, y(PAD + 18.0 + k), y(middle), y(14.0 + 2.0 * k), brush);
                        } else if let Some(pic) = &line.pic {
                            let half = (y(18.0).round() + y(2.0).round() * k) / 2.0;
                            let mid = (y(PAD + 18.0), y(middle));
                            self.draw_pic(t, brush, Some(pic), "", rect(mid.0 - half, mid.1 - half, mid.0 + half, mid.1 + half), 1.0);
                        }
                        let name = if sure { "Click again to confirm" } else { &line.name };
                        self.gfx.text(t, name, &fonts.bubble_text, rect(y(PAD + 36.0 + 2.0 * k), r.top, y(w - PAD - 6.0), r.bottom), brush);
                    });
                }
            }
        }
    }

    unsafe fn paint_notes(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, menu: &Menu, (w, h): (f32, f32), spots: &mut Vec<(D2D_RECT_F, Act)>) {
        let s = self.dpi_scale;
        let y = |v: f32| v * s;
        let fonts = &self.gfx.fonts;
        let view = &menu.notes;
        let all = view.all.as_deref().unwrap_or_default();
        let (seen, _) = menu.pour.row(0);
        self.arriving(t, (seen, 0.0), rect(0.0, y(PAD), y(w), y(PAD + NOTES_HEAD)), || {
            self.ink(0xFFFFFF, 0.95);
            self.gfx.text(t, "Notifications", &fonts.pill, rect(y(PAD + 10.0), y(PAD), y(200.0), y(PAD + NOTES_HEAD - 4.0)), brush);
            if !all.is_empty() {
                let clear = rect(y(w - PAD - 70.0), y(PAD + 4.0), y(w - PAD - 2.0), y(PAD + NOTES_HEAD - 6.0));
                self.ink(0xFFFFFF, if menu.hover == Some(Act::NotesClear) { 1.0 } else { 0.6 });
                self.gfx.text(t, "Clear all", &fonts.small_center, clear, brush);
                spots.push((clear, Act::NotesClear));
            }
        });
        let from = PAD + NOTES_HEAD;
        if all.is_empty() {
            // Once the last of them have left.
            let left = view.going.iter().map(|g| g.left.value / 100.0).fold(0.0, f32::max);
            self.arriving(t, (menu.pour.row(1).0 * (1.0 - left), 0.0), rect(0.0, y(from), y(w), y(from + 48.0)), || {
                let words = if view.all.is_some() { "You're all caught up" } else { "Allow it in Windows' Settings: Privacy, Notifications" };
                self.ink(0xFFFFFF, 0.5);
                self.gfx.icon(t, if view.all.is_some() { Icon::Check } else { Icon::Bell }, y(w / 2.0), y(from + 14.0), y(16.0), brush);
                self.gfx.text(t, words, &fonts.small_center, rect(y(PAD), y(from + 26.0), y(w - PAD), y(from + 46.0)), brush);
            });
        }
        let scroll = view.scroll.as_ref().map_or(0.0, |v| v.value);
        let end = h - PAD;
        t.PushAxisAlignedClip(&rect(0.0, y(from), y(w), y(end.max(from))), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        for g in &view.going {
            let left = (g.left.value / 100.0).clamp(0.0, 1.0);
            let aside = if g.off { (1.0 - left) * 90.0 } else { 0.0 };
            let top = from + g.top - scroll;
            self.arriving(t, (left, 0.0), rect(0.0, y(top), y(w + aside), y(top + NOTE_H + 12.0)), || self.paint_note(t, brush, menu, &g.note, 0, (aside, top, w), None));
        }
        for (i, (k, more)) in view.rows().into_iter().enumerate() {
            let n = &all[k];
            let Some((place, on)) = view.places.get(&n.id) else { continue };
            let top = from + place.value - scroll;
            if top > end || top < from - NOTE_H {
                continue;
            }
            let (a, dy) = menu.pour.row(1 + i.min(NOTES));
            self.arriving(t, (a * (on.value / 100.0).clamp(0.0, 1.0), -dy), rect(0.0, y(top), y(w), y(top + NOTE_H + 12.0)), || self.paint_note(t, brush, menu, n, more, (0.0, top, w), Some((spots, from, end))));
        }
        t.PopAxisAlignedClip();
        // Where you are in a longer list.
        let count = view.rows().len();
        if count > NOTES {
            let room = NOTES as f32 * NOTE_H - 4.0;
            let bar = room * NOTES as f32 / count as f32;
            let at = from + (room - bar) * (scroll / view.most(count)).clamp(0.0, 1.0);
            self.ink(0xFFFFFF, 0.25 * seen);
            self.round_box(t, brush, rect(y(w - 6.0), y(at), y(w - 3.0), y(at + bar)), 1.5);
        }
    }

    /// One of them, `x` to the side and `top` down; `more`: that many of its app are under it.
    /// `live`: where its places to click go, and what of the list can be seen.
    #[allow(clippy::too_many_arguments)]
    unsafe fn paint_note(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, menu: &Menu, n: &notes::Note, more: usize, (x, top, w): (f32, f32, f32), live: Option<(&mut Spots, f32, f32)>) {
        let s = self.dpi_scale;
        let y = |v: f32| v * s;
        let fonts = &self.gfx.fonts;
        let here = matches!(menu.hover, Some(Act::Note(id) | Act::NoteGone(id) | Act::NoteMore(id)) if id == n.id);
        let k = if here { menu.glide.strength() } else { 0.0 };
        let half = (y(30.0).round() + y(2.0).round() * k) / 2.0;
        let mid = (y(PAD + 25.0 + x), y(top + 30.0));
        self.draw_who(t, brush, n.face.as_ref(), n.pic.as_deref(), &n.app, rect(mid.0 - half, mid.1 - half, mid.0 + half, mid.1 + half), 1.0);
        let (x0, x1) = (PAD + 52.0 + x, w - PAD - 10.0 + x);
        // The dot of one you haven't seen.
        let mut from = x0;
        if n.at > menu.notes.seen {
            self.brush.SetColor(&self.accent_now());
            self.brush.SetOpacity(1.0);
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: y(x0 + 3.0), Y: y(top + 13.5) }, radiusX: y(3.0), radiusY: y(3.0) }, brush);
            from += 11.0;
        }
        self.ink(0xFFFFFF, 0.5);
        self.gfx.text(t, &n.app, &fonts.time, rect(y(from), y(top + 6.0), y(x1 - 50.0), y(top + 20.0)), brush);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
        let gone = rect(y(x1 - 17.0), y(top + 3.0), y(x1 + 5.0), y(top + 25.0));
        self.ink(0xFFFFFF, 0.5 * (1.0 - k));
        self.gfx.text(t, &notes::ago(now, n.at), &fonts.time_right, rect(y(x1 - 50.0), y(top + 6.0), y(x1), y(top + 20.0)), brush);
        if k > 0.0 {
            let hot = menu.hover == Some(Act::NoteGone(n.id));
            if hot {
                self.ink(0xFFFFFF, 0.16 * k);
                self.round_box(t, brush, gone, 11.0);
            }
            self.ink(0xFFFFFF, if hot { 1.0 } else { 0.6 } * k);
            self.gfx.icon(t, Icon::Close, (gone.left + gone.right) / 2.0, (gone.top + gone.bottom) / 2.0, y(10.0), brush);
        }
        // "3 more", or the way back.
        let open = menu.notes.open.as_deref() == Some(n.app_id.as_str());
        let mut same = menu.notes.all.iter().flatten().filter(|o| o.app_id == n.app_id);
        let first = open && same.next().is_some_and(|o| o.id == n.id) && same.next().is_some();
        let label = if more > 0 { format!("{more} more") } else if first { "Less".into() } else { String::new() };
        let mut end = x1;
        let mut chip = None;
        if !label.is_empty() {
            let wide = self.gfx.measure(&label, &fonts.small_center) / s + 16.0;
            let r = rect(y(x1 - wide + 4.0), y(top + 35.0), y(x1 + 4.0), y(top + 55.0));
            self.ink(0xFFFFFF, if menu.hover == Some(Act::NoteMore(n.id)) { 0.26 } else { 0.13 });
            self.round_box(t, brush, r, 10.0);
            self.ink(0xFFFFFF, 0.85);
            self.gfx.text(t, &label, &fonts.small_center, r, brush);
            end -= wide + 4.0;
            chip = Some(r);
        }
        self.ink(0xFFFFFF, 0.95);
        self.gfx.rich(t, if n.title.is_empty() { &n.app } else { &n.title }, &fonts.pill, rect(y(x0), y(top + 20.0), y(x1), y(top + 38.0)), brush);
        self.ink(0xFFFFFF, 0.6);
        self.gfx.rich(t, &n.text, &fonts.bubble_text, rect(y(x0), y(top + 37.0), y(end), y(top + 54.0)), brush);
        if let Some((spots, from, to)) = live {
            let seen = |r: D2D_RECT_F| rect(r.left, r.top.max(y(from)), r.right, r.bottom.min(y(to)));
            let whole = rect(y(PAD), y(top), y(w - PAD), y(top + NOTE_H - 2.0));
            // The cross also before it shows: the next one's is under a pointer that hasn't moved.
            let places = [Some((gone, Act::NoteGone(n.id))), chip.map(|r| (r, Act::NoteMore(n.id))), Some((whole, if more > 0 { Act::NoteMore(n.id) } else { Act::Note(n.id) }))];
            spots.extend(places.into_iter().flatten().map(|(r, act)| (seen(r), act)).filter(|(r, _)| r.bottom > r.top));
        }
    }

    unsafe fn menu_wheel(&mut self, delta: i32) {
        if let Some(menu) = self.menu.as_mut().filter(|m| m.kind == Kind::Notes) {
            menu.notes.wheel(delta);
            self.start_animation();
        }
    }

    /// The button went down on it, or came up.
    unsafe fn menu_press(&mut self, down: bool) {
        if let Some(menu) = &mut self.menu {
            menu.glide.press(down);
            self.start_animation();
        }
    }

    unsafe fn menu_hover(&mut self, at: Option<(f32, f32)>) {
        let Some(menu) = &mut self.menu else { return };
        menu.pointer = at;
        let to = at.and_then(|(x, y)| menu.spots.iter().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)).copied();
        let act = to.map(|t| t.1);
        // The whole row lights up, also behind its small buttons.
        let id = |a: Act| match a {
            Act::Note(id) | Act::NoteGone(id) | Act::NoteMore(id) => Some(id),
            _ => None,
        };
        let row = act.and_then(id).and_then(|n| menu.spots.iter().filter(|s| id(s.1) == Some(n)).max_by(|a, b| (a.0.right - a.0.left).total_cmp(&(b.0.right - b.0.left)))).map(|s| s.0).or(to.map(|t| t.0));
        let origin = (ROOM * self.dpi_scale, if menu.kind == Kind::App { menu.sheet.size.1 as f32 - (LOOSE_DOCK + menu.tall.value) * self.dpi_scale } else { LOOSE * self.dpi_scale });
        let lit = row.map(|r| rect(r.left - origin.0, r.top - origin.1, r.right - origin.0, r.bottom - origin.1));
        if act == menu.hover && (menu.kind != Kind::Notes || lit.is_none()) {
            return;
        }
        if act != menu.hover {
            (menu.sure, menu.unsure) = Default::default(); // it was about the one the pointer left
        }
        menu.hover = act;
        menu.glide.to(lit);
        if menu.kind == Kind::Tray && act.is_some() && !menu.named {
            // Room for its name.
            menu.named = true;
            if let Some(mut menu) = self.menu.take() {
                let _ = self.fit_menu(&mut menu);
                self.menu = Some(menu);
            }
        }
        self.start_animation();
    }

    unsafe fn menu_click(&mut self, msg: u32) {
        let Some(menu) = &mut self.menu else { return };
        let (right, double) = (msg == WM_RBUTTONUP, msg == WM_LBUTTONDBLCLK);
        if !menu.clicks.is_click(msg) && !double {
            return;
        }
        let Some(act) = menu.hover.filter(|_| !menu.pour.closing()) else { return };
        let front = menu.front;
        match act {
            // Stays open for a double click; the app's own window or menu takes over from it.
            Act::Tray(i) => {
                if let (Some(icon), Some(desk)) = (menu.icons.get(i), &self.desk) {
                    menu.lent |= desk.tray.click(icon, right, double, menu.sheet.hwnd, self.hwnd);
                }
            }
            _ if right || double => {}
            Act::Note(id) => {
                let Some(app) = menu.notes.all.iter().flatten().find(|n| n.id == id).map(|n| n.app_id.clone()) else { return };
                // Before it's gone from Windows' records.
                let opened = self.banner.as_ref().is_some_and(|b| b.open(id));
                self.notes.remove(vec![id]);
                self.close_menu(false);
                if !opened {
                    apps::start(&app);
                }
            }
            Act::NoteGone(_) | Act::NotesClear => {
                // What you can see in the list: one that comes in this moment stays.
                let ids = if let Act::NoteGone(id) = act { menu.notes.with(id) } else { menu.notes.all.iter().flatten().map(|n| n.id).collect() };
                self.notes.remove(ids);
                self.menu_changed();
            }
            Act::NoteMore(id) => {
                let app = menu.notes.all.iter().flatten().find(|n| n.id == id).map(|n| n.app_id.clone());
                menu.notes.open = if menu.notes.open == app { None } else { app };
                let was = menu.notes.all.clone().unwrap_or_default();
                menu.notes.arrange(&was);
                self.menu_changed();
            }
            Act::Lang(id) => {
                self.close_menu(true);
                let _ = PostMessageW(Some(front), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(id));
                SetTimer(Some(self.hwnd), LANG_TIMER, 200, None);
            }
            Act::Power(what) if what.asks() && !menu.sure.go_ahead(what, Instant::now(), apps::double_click()) => {
                let _ = self.draw_menu();
            }
            Act::Power(what) => {
                self.close_menu(true);
                what.go();
            }
            // Windows may do it without another word.
            Act::Verb(Verb::Uninstall) if menu.app.as_ref().is_some_and(|a| !menu.unsure.go_ahead(a.0.id.clone(), Instant::now(), apps::double_click())) => {
                let _ = self.draw_menu();
            }
            Act::Jump(_) | Act::Start | Act::Close | Act::Pin(_) | Act::PinStart(_) | Act::Verb(_) => {
                let Some((app, jump)) = menu.app.take() else { return };
                // Start stays for its pins, and goes for anything that opens.
                let (choose, pins) = (menu.kind == Kind::Choose, matches!(act, Act::Pin(_) | Act::PinStart(_)));
                self.close_menu(pins || act == Act::Close && !choose);
                if choose && !pins {
                    self.close_start(act == Act::Close);
                }
                match act {
                    Act::Jump(i) => jump.open(Pick::Line(i)),
                    Act::Verb(verb) => jump.open(Pick::Verb(verb)),
                    Act::Start => self.dock_start(&app),
                    Act::Close => self.dock_close(&app),
                    Act::PinStart(_) => self.toggle_pin(app.id),
                    Act::Pin(on) => self.dock_pin(&app.id, on),
                    _ => {}
                }
            }
        }
    }
}

/// The menu whose window this is, unless it's on its way out.
unsafe fn with_menu(hwnd: HWND, f: impl FnOnce(&mut App)) {
    window::with_app(|app| {
        if app.menu.as_ref().is_some_and(|m| m.sheet.hwnd == hwnd) {
            f(app);
        }
    });
}

extern "system" fn menu_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEMOVE => {
                dock_view::watch_leave(hwnd);
                with_menu(hwnd, |app| app.menu_hover(Some(window::mouse_pos(lparam))));
            }
            WM_MOUSELEAVE => with_menu(hwnd, |app| {
                app.menu_hover(None);
                app.menu_press(false);
            }),
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_LBUTTONDBLCLK => with_menu(hwnd, |app| {
                app.menu_hover(Some(window::mouse_pos(lparam)));
                app.menu_press(matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK));
                app.menu_click(msg);
            }),
            WM_MOUSEWHEEL => with_menu(hwnd, |app| app.menu_wheel((wparam.0 >> 16) as u16 as i16 as i32)),
            WM_KEYDOWN if VIRTUAL_KEY(wparam.0 as u16) == VK_ESCAPE => with_menu(hwnd, |app| app.close_menu(true)),
            // You clicked somewhere else.
            WM_ACTIVATE if wparam.0 & 0xFFFF == 0 && !missing::busy() => with_menu(hwnd, |app| {
                let choose = app.menu.as_ref().is_some_and(|m| m.kind == Kind::Choose && !m.closing());
                app.close_menu(false);
                // Not in Start, which it belongs to: that goes as well.
                if choose && app.start.as_ref().is_some_and(|s| s.sheet_hwnd().0 as isize != lparam.0) {
                    app.close_start(false);
                }
            }),
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        LRESULT(0)
    }
}

impl Menu {
    /// On its way out.
    pub(crate) fn closing(&self) -> bool {
        self.pour.closing()
    }

    /// You've gone to another window, neither the menu nor the one it was opened over.
    pub(crate) unsafe fn left_for(&self, now: HWND) -> bool {
        left(now, self.sheet.hwnd, self.front, self.lent) && !missing::theirs(now)
    }
}

/// As it opens, the window from before may still be in front. Not once the keyboard has been
/// elsewhere: then that window came back, as when you click the icon of the very app you're in.
fn left(now: HWND, menu: HWND, before: HWND, lent: bool) -> bool {
    !now.is_invalid() && now != menu && (lent || now != before)
}

#[cfg(test)]
#[path = "tests/menu.rs"]
mod tests;
