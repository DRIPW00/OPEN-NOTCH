//! What drops down from the top bar (desk.rs): the tray icons, the keyboard languages, and
//! turning the PC off; and what pops up from an app in the dock (jump.rs). One small window for all. It takes the keyboard while it's open,
//! and closes on Esc, on a click anywhere else, and when something in it is chosen.

use super::*;
use apps::{Asked, Power, POWER};
use dock::Button;
use jump::Jump;
use sheet::{Clicks, Glide, Sheet};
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Tray,
    Lang,
    Power,
    /// An app in the dock.
    App,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    /// Which of the icons shown.
    Tray(usize),
    Lang(isize),
    Power(Power),
    /// One of the app's own lines.
    Jump(usize),
    /// Start the app, or another one of it.
    Start,
    /// Close all its windows.
    Close,
    /// Windows' own menu.
    Windows,
}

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

pub(crate) struct Menu {
    pub(crate) kind: Kind,
    sheet: Sheet,
    at: (i32, i32),
    /// 0 to 100: it unrolls from the bar and fades out.
    open: Spring,
    closing: bool,
    glide: Glide,
    /// The window you were in, to go back to.
    front: HWND,
    hover: Option<Act>,
    /// Something that closes your apps, clicked once.
    sure: Asked,
    clicks: Clicks,
    icons: Vec<TrayIcon>,
    rows: Vec<Row>,
    /// The app it's for, and what reads its lines.
    app: Option<(Button, Jump)>,
    spots: Vec<(D2D_RECT_F, Act)>,
}

/// The tray's size, unscaled, for that many icons.
fn tray_size(n: usize) -> (f32, f32) {
    let cols = n.clamp(4, COLS);
    (PAD * 2.0 + CELL * cols as f32, PAD * 2.0 + CELL * n.div_ceil(cols).max(1) as f32 + NAME_H)
}

/// The lines for an app in the dock: its own, then what goes for every app.
fn app_rows(app: &Button, own: Vec<jump::Line>) -> Vec<Row> {
    let mut rows: Vec<Row> = own.into_iter().map(|l| Row { act: l.at.map(Act::Jump), icon: None, pic: l.pic.or_else(|| app.pic.clone()), name: l.name }).collect();
    if !rows.is_empty() {
        rows.push(Row { act: None, icon: None, pic: None, name: app.name.to_uppercase() });
    }
    if !app.starts.is_empty() {
        rows.push(Row { pic: app.pic.clone(), ..Row::new(Act::Start, None, if app.running > 0 { "Open another" } else { "Open" }) });
    }
    match app.windows.len() {
        0 => {}
        1 => rows.push(Row::new(Act::Close, Some(Icon::Close), "Close")),
        n => rows.push(Row::new(Act::Close, Some(Icon::Close), &format!("Close all {n} windows"))),
    }
    rows.push(Row::new(Act::Windows, Some(Icon::Apps), "Pin, unpin and more"));
    rows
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
        let was = self.menu.as_ref().filter(|m| !m.closing).map(|m| (m.kind, m.front));
        if was.is_some_and(|(k, _)| k == kind) {
            return self.close_menu(true);
        }
        let front = was.map_or_else(|| self.front_app(), |(_, front)| front);
        self.show_menu(kind, front, None, x0, x1);
    }

    /// The dock's menu for an app, over its icon: `x` on the screen.
    pub(crate) unsafe fn app_menu(&mut self, app: Button, x: f32) {
        let was = self.menu.as_ref().filter(|m| !m.closing).map(|m| (m.app.as_ref().map(|a| a.0.id.clone()), m.front));
        if was.as_ref().is_some_and(|(id, _)| id.as_ref() == Some(&app.id)) {
            return self.close_menu(true);
        }
        let front = was.map_or_else(|| self.front_app(), |(_, front)| front);
        let jump = Jump::start(&app.id, app.target.clone());
        self.show_menu(Kind::App, front, Some((app, jump)), x, x);
    }

    unsafe fn show_menu(&mut self, kind: Kind, front: HWND, app: Option<(Button, Jump)>, x0: f32, x1: f32) {
        self.menu = None;
        self.close_start(false); // it doesn't hear that it's no longer in front: we're busy
        let Ok(menu) = self.new_menu(kind, front, app, x0, x1) else { return };
        let hwnd = menu.sheet.hwnd;
        self.menu = Some(menu);
        if let Some(desk) = self.desk.as_ref().filter(|_| kind == Kind::Tray) {
            desk.tray.look(); // an app may have come since that never says so
        }
        let _ = self.draw_menu();
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        keys::nudge();
        let _ = SetForegroundWindow(hwnd);
        self.start_animation();
    }

    unsafe fn new_menu(&self, kind: Kind, front: HWND, app: Option<(Button, Jump)>, x0: f32, x1: f32) -> Result<Menu> {
        let desk = self.desk.as_ref().ok_or(E_FAIL)?;
        let mut open = Spring::new(0.0);
        open.set_target(100.0, spring::APPEAR);
        let mut menu = Menu {
            kind,
            sheet: Sheet::new(w!("OpenNotchMenu"), menu_proc, WINDOW_EX_STYLE(0))?,
            at: (0, 0),
            open,
            closing: false,
            glide: Glide::new(),
            front,
            hover: None,
            sure: Asked::default(),
            clicks: Clicks::default(),
            icons: if kind == Kind::Tray { desk.tray.icons() } else { Vec::new() },
            rows: match &app {
                Some((app, jump)) => app_rows(app, jump.lines()),
                None => self.menu_rows(kind, front),
            },
            app,
            spots: Vec::new(),
        };
        // Under what was clicked, inside the screen.
        let mut bar = RECT::default();
        GetWindowRect(desk.sheet.hwnd, &mut bar)?;
        self.fit_menu(&mut menu)?;
        let (edge, w) = ((6.0 * self.dpi_scale) as i32, menu.sheet.size.0);
        let middle = bar.left + ((x0 + x1) / 2.0) as i32 - w / 2;
        let inside = |middle: i32| middle.min(bar.right - w - edge).max(bar.left + edge);
        menu.at = match kind {
            // Over the icon, which stands a little above the dock.
            Kind::App => (inside(x0 as i32 - w / 2), desk.dock.bar.top - 2 * edge - menu.sheet.size.1),
            _ => (inside(middle), bar.bottom + edge),
        };
        Ok(menu)
    }

    unsafe fn menu_rows(&self, kind: Kind, front: HWND) -> Vec<Row> {
        match kind {
            Kind::Lang => {
                let now = desk::layout_of(front);
                languages().into_iter().map(|(id, name)| Row::new(Act::Lang(id), (id == now).then_some(Icon::Check), &name)).collect()
            }
            Kind::Power => POWER.iter().map(|(what, icon, name)| Row::new(Act::Power(*what), Some(*icon), name)).collect(),
            Kind::Tray | Kind::App => Vec::new(),
        }
    }

    /// Give the menu a canvas for what's in it.
    unsafe fn fit_menu(&self, menu: &mut Menu) -> Result<()> {
        let (w, h) = match menu.kind {
            Kind::Tray => tray_size(menu.icons.len()),
            kind => {
                let wide = match kind {
                    Kind::Lang => 250.0,
                    Kind::App => 264.0,
                    _ => 216.0,
                };
                (wide, PAD * 2.0 + menu.rows.iter().map(Row::height).sum::<f32>())
            }
        };
        let right = menu.at.0 + menu.sheet.size.0;
        let was = menu.sheet.size.0;
        menu.sheet.fit(((w * self.dpi_scale).ceil() as i32, (h * self.dpi_scale).ceil() as i32))?;
        if was != 0 {
            menu.at.0 = right - menu.sheet.size.0; // a column more or less: it stays in its corner
        }
        Ok(())
    }

    /// Fade it out. `back`: return to the window you were in.
    pub(crate) unsafe fn close_menu(&mut self, back: bool) {
        let Some(menu) = self.menu.as_mut().filter(|m| !m.closing) else { return };
        menu.closing = true;
        menu.open.set_target(0.0, spring::VANISH);
        if back && !menu.front.is_invalid() {
            let _ = SetForegroundWindow(menu.front);
        }
        self.start_animation();
    }

    /// The tray icons changed.
    pub(crate) unsafe fn menu_changed(&mut self) {
        let Some(mut menu) = self.menu.take() else { return };
        if let (Kind::Tray, Some(desk)) = (menu.kind, &self.desk) {
            menu.icons = desk.tray.icons();
            let _ = self.fit_menu(&mut menu);
        }
        self.menu = Some(menu);
        let _ = self.draw_menu();
    }

    /// Step its opening, closing and highlight. True while it's moving.
    pub(crate) unsafe fn step_menu(&mut self, dt: f32) -> bool {
        let Some(menu) = &mut self.menu else { return false };
        let gliding = menu.glide.step(dt);
        if menu.open.is_settled() && !menu.closing && !gliding {
            return false;
        }
        menu.open.step(dt);
        if menu.closing && (menu.open.is_settled() || menu.open.value < 2.0) {
            self.menu = None;
            self.check_covered(); // which looked away while it was open
            self.leave_over();
            return self.over_full.is_some();
        }
        let _ = self.draw_menu();
        true
    }

    unsafe fn draw_menu(&mut self) -> Result<()> {
        let Some(mut menu) = self.menu.take() else { return Ok(()) };
        let drawn = self.paint_menu(&mut menu);
        self.menu = Some(menu);
        drawn
    }

    unsafe fn paint_menu(&self, menu: &mut Menu) -> Result<()> {
        let s = self.dpi_scale;
        let y = |v: f32| v * s;
        let (w, h) = (menu.sheet.size.0 as f32 / s, menu.sheet.size.1 as f32 / s);
        let fonts = &self.gfx.fonts;
        let mut spots = Vec::new();
        let k = menu.open.value / 100.0;
        self.on_sheet(&menu.sheet, |t, brush| {
            // It grows out of the bar: from its top edge, a little past its size and back.
            let grow = (0.8 + 0.2 * k).min(1.0);
            let from = if menu.kind == Kind::App { y(h) * (1.0 - grow) } else { 0.0 }; // the dock is below
            t.SetTransform(&Matrix3x2 { M11: grow, M12: 0.0, M21: 0.0, M22: grow, M31: y(w) * (1.0 - grow) / 2.0, M32: from });
            self.draw_panel(t, brush, rect(0.0, 0.0, y(w), y(h)), RADIUS);
            self.draw_lit(t, brush, &menu.glide, 10.0);
            match menu.kind {
                Kind::Tray => {
                    let cols = ((w - 2.0 * PAD) / CELL).round().max(1.0) as usize;
                    let lit = (menu.glide.strength(), &menu.hover);
                    for (i, icon) in menu.icons.iter().enumerate() {
                        let (x, top) = (PAD + (i % cols) as f32 * CELL, PAD + (i / cols) as f32 * CELL);
                        let act = Act::Tray(i);
                        // The one under the pointer swells.
                        let size = if *lit.1 == Some(act) { 20.0 + 4.0 * lit.0 } else { 20.0 };
                        let at = rect(y(x + (CELL - size) / 2.0), y(top + (CELL - size) / 2.0), y(x + (CELL + size) / 2.0), y(top + (CELL + size) / 2.0));
                        self.draw_pic(t, brush, icon.pic.as_deref(), &icon.tip, at, 1.0);
                        spots.push((rect(y(x + 2.0), y(top + 2.0), y(x + CELL - 2.0), y(top + CELL - 2.0)), act));
                    }
                    let name = match menu.hover {
                        Some(Act::Tray(i)) => menu.icons.get(i).map(|i| i.tip.split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default(),
                        _ if menu.icons.is_empty() => "No tray icons".to_string(),
                        _ => String::new(),
                    };
                    self.ink(0xFFFFFF, 0.7);
                    self.gfx.text(t, &name, &fonts.caption, rect(y(PAD + 6.0), y(h - PAD - NAME_H + 4.0), y(w - PAD - 4.0), y(h - PAD + 2.0)), brush);
                }
                _ => {
                    let mut top = PAD;
                    for row in &menu.rows {
                        let r = rect(y(PAD), y(top), y(w - PAD), y(top + row.height()));
                        let middle = top + row.height() / 2.0;
                        top += row.height();
                        let Some(act) = row.act else {
                            self.ink(0xFFFFFF, 0.45);
                            self.gfx.text(t, &row.name, &fonts.kind, rect(y(PAD + 10.0), r.top, r.right, r.bottom), brush);
                            continue;
                        };
                        let sure = matches!(act, Act::Power(p) if menu.sure.is(p));
                        if sure {
                            self.ink(DAY_RED, 0.9);
                            self.round_box(t, brush, r, 10.0);
                        }
                        self.ink(0xFFFFFF, 0.95);
                        if let Some(icon) = row.icon {
                            self.gfx.icon(t, icon, y(PAD + 18.0), y(middle), y(14.0), brush);
                        } else if let Some(pic) = &row.pic {
                            self.draw_pic(t, brush, Some(pic), "", rect(y(PAD + 9.0), y(middle - 9.0), y(PAD + 27.0), y(middle + 9.0)), 1.0);
                        }
                        self.ink(0xFFFFFF, 0.95);
                        let name = if sure { "Click again to confirm" } else { &row.name };
                        self.gfx.text(t, name, &fonts.bubble_text, rect(y(PAD + 36.0), r.top, y(w - PAD - 6.0), r.bottom), brush);
                        spots.push((r, act));
                    }
                }
            }
        })?;
        menu.spots = spots;
        menu.sheet.show(Some(menu.at), k)
    }

    unsafe fn menu_hover(&mut self, at: Option<(f32, f32)>) {
        let Some(menu) = &mut self.menu else { return };
        let to = at.and_then(|(x, y)| menu.spots.iter().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)).copied();
        let act = to.map(|t| t.1);
        if act == menu.hover {
            return;
        }
        menu.sure = Asked::default(); // it was about the one the pointer left
        menu.hover = act;
        menu.glide.to(to.map(|t| t.0));
        self.start_animation();
    }

    unsafe fn menu_click(&mut self, msg: u32) {
        let Some(menu) = &mut self.menu else { return };
        let (right, double) = (msg == WM_RBUTTONUP, msg == WM_LBUTTONDBLCLK);
        if !menu.clicks.is_click(msg) && !double {
            return;
        }
        let Some(act) = menu.hover.filter(|_| !menu.closing) else { return };
        let front = menu.front;
        match act {
            // Stays open for a double click; the app's own window or menu takes over from it.
            Act::Tray(i) => {
                if let (Some(icon), Some(desk)) = (menu.icons.get(i), &self.desk) {
                    desk.tray.click(icon, right, double);
                }
            }
            _ if right || double => {}
            Act::Lang(id) => {
                self.close_menu(true);
                let _ = PostMessageW(Some(front), WM_INPUTLANGCHANGEREQUEST, WPARAM(0), LPARAM(id));
                SetTimer(Some(self.hwnd), LANG_TIMER, 200, None);
            }
            Act::Power(what) if !menu.sure.go_ahead(what, Instant::now(), apps::double_click()) => {
                let _ = self.draw_menu();
            }
            Act::Power(what) => {
                self.close_menu(true);
                what.go();
            }
            Act::Jump(_) | Act::Start | Act::Close | Act::Windows => {
                let Some((app, jump)) = menu.app.take() else { return };
                self.close_menu(matches!(act, Act::Close | Act::Windows));
                match act {
                    Act::Jump(i) => jump.open(i),
                    Act::Start => self.dock_start(&app),
                    Act::Close => self.dock_close(&app),
                    _ => self.dock_windows_menu(&app.id),
                }
            }
        }
    }
}

extern "system" fn menu_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEMOVE => {
                dock_view::watch_leave(hwnd);
                window::with_app(|app| app.menu_hover(Some(window::mouse_pos(lparam))));
            }
            WM_MOUSELEAVE => {
                window::with_app(|app| app.menu_hover(None));
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_LBUTTONDBLCLK => {
                window::with_app(|app| {
                    app.menu_hover(Some(window::mouse_pos(lparam)));
                    app.menu_click(msg);
                });
            }
            WM_KEYDOWN if VIRTUAL_KEY(wparam.0 as u16) == VK_ESCAPE => {
                window::with_app(|app| app.close_menu(true));
            }
            // You clicked somewhere else.
            WM_ACTIVATE if wparam.0 & 0xFFFF == 0 => {
                window::with_app(|app| {
                    if app.menu.as_ref().is_some_and(|m| m.sheet.hwnd == hwnd) {
                        app.close_menu(false);
                    }
                });
            }
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        LRESULT(0)
    }
}

impl Menu {
    /// You've gone to another window, neither the menu nor the one it was opened over.
    pub(crate) fn left_for(&self, now: HWND) -> bool {
        !now.is_invalid() && now != self.sheet.hwnd && now != self.front
    }
}

#[cfg(test)]
#[path = "tests/menu.rs"]
mod tests;
