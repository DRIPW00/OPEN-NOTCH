//! Start and search, in one window that takes shape in the middle of the screen. The Windows
//! key opens it with your pinned apps and all the others; Windows+S with the search field
//! alone. What's typed finds apps, Windows' settings and files. Only with the redesigned
//! desktop on: otherwise both keys are Windows' own (keys.rs).

use super::*;
use apps::{Asked, Power, POWER};
use finder::Finder;
use menu::WM_MENU;
use sheet::{Clicks, Glide, Sheet};
use look::{ENTER_S, STAGGER_S};
use spring::{APPEAR, MOVE, VANISH};
use std::sync::Arc;

const W: f32 = 640.0;
const H: f32 = 600.0;
const PAD: f32 = 16.0;
const FIELD_H: f32 = 44.0;
const TOP: f32 = PAD + FIELD_H + 10.0;
const FOOT: f32 = 58.0;
const RADIUS: f32 = 24.0;
const COLS: usize = 6;
const CELL_H: f32 = 86.0;
const ICON: f32 = 40.0;
const HEAD: f32 = 30.0;
const ROW: f32 = 46.0;
/// Results of each kind.
const APPS: usize = 5;
const PAGES: usize = 4;
/// It comes from this much of its size.
const SMALL: f32 = 0.6;
const ENTERED_S: f32 = ENTER_S + STAGGER_S * 30.0;

/// Windows' settings pages: name, address, other words for it.
const SETTINGS: [(&str, &str, &str); 40] = [
    ("Display", "display", "screen resolution brightness scale monitor hdr"),
    ("Night light", "nightlight", "blue warm screen"),
    ("Sound", "sound", "audio speaker volume microphone output input"),
    ("Notifications", "notifications", "do not disturb alerts"),
    ("Focus", "quiethours", "do not disturb concentrate"),
    ("Power and battery", "powersleep", "sleep energy screen off"),
    ("Storage", "storagesense", "disk space clean up"),
    ("Multitasking", "multitasking", "snap windows alt tab desktops"),
    ("About this PC", "about", "device name specifications windows version rename"),
    ("Clipboard", "clipboard", "history copy paste"),
    ("Remote Desktop", "remotedesktop", ""),
    ("Bluetooth and devices", "bluetooth", "headphones pair connect"),
    ("Printers and scanners", "printers", ""),
    ("Mouse", "mousetouchpad", "pointer speed scroll"),
    ("Touchpad", "devices-touchpad", "gestures"),
    ("Typing", "typing", "keyboard autocorrect"),
    ("USB", "usb", ""),
    ("Network and internet", "network-status", "connection"),
    ("Wi-Fi", "network-wifi", "wireless wlan"),
    ("Ethernet", "network-ethernet", "cable lan"),
    ("VPN", "network-vpn", ""),
    ("Mobile hotspot", "network-mobilehotspot", "share internet tethering"),
    ("Proxy", "network-proxy", ""),
    ("Background", "personalization-background", "wallpaper desktop picture"),
    ("Colours", "colors", "colors dark light mode accent theme"),
    ("Themes", "themes", ""),
    ("Lock screen", "lockscreen", "screen saver"),
    ("Taskbar", "taskbar", ""),
    ("Fonts", "fonts", ""),
    ("Installed apps", "appsfeatures", "uninstall remove programs"),
    ("Default apps", "defaultapps", "browser file types"),
    ("Startup apps", "startupapps", "autostart boot"),
    ("Your info", "yourinfo", "account picture"),
    ("Sign-in options", "signinoptions", "password pin fingerprint face hello"),
    ("Date and time", "dateandtime", "clock time zone"),
    ("Language and region", "regionlanguage", "keyboard layout"),
    ("Game Mode", "gaming-gamemode", "games"),
    ("Accessibility", "easeofaccess", "magnifier narrator contrast"),
    ("Privacy and security", "privacy", "camera microphone location permissions"),
    ("Windows Update", "windowsupdate", "updates"),
];

#[derive(Clone, PartialEq, Debug)]
enum Want {
    App(String),
    Page(String),
    File(String),
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Entry(usize),
    Power(Power),
}

/// Something to open: a cell of the grid, or a row of the results.
struct Entry {
    want: Want,
    name: String,
    detail: String,
    pic: Option<Arc<pics::Pic>>,
    /// Where it is, before scrolling: left, top, width, height.
    at: (f32, f32, f32, f32),
}

pub(crate) struct Start {
    sheet: Sheet,
    at: (i32, i32),
    /// Windows+S: the field alone, until something is typed.
    search: bool,
    open: Spring,
    closing: bool,
    age: f32,
    /// The window you were in, to go back to.
    front: HWND,
    typed: String,
    entries: Vec<Entry>,
    heads: Vec<(f32, &'static str)>,
    /// How tall all of it is, and how far it's scrolled.
    long: f32,
    scroll: Spring,
    tall: Spring,
    on: usize,
    glide: Glide,
    hover: Option<Spot>,
    sure: Asked,
    clicks: Clicks,
    /// Said for a moment at the bottom.
    note: Option<&'static str>,
    spots: Vec<(D2D_RECT_F, Spot)>,
    files: Finder,
    user: String,
    /// Over a full-screen app: its lowest line, as it was.
    _floor: Option<Sheet>,
}

/// The settings pages matching what's typed, best first.
fn find_pages(typed: &str) -> Vec<usize> {
    let names: Vec<&str> = SETTINGS.iter().map(|p| p.0).collect();
    let mut found = apps::find(&names, typed);
    let typed = typed.trim().to_lowercase();
    let words = |i: &usize| SETTINGS[*i].2.split(' ').any(|w| w.starts_with(&typed));
    let more: Vec<usize> = (0..SETTINGS.len()).filter(|i| !typed.is_empty() && !found.contains(i)).filter(words).collect();
    found.extend(more);
    found
}

/// The entry an arrow key leads to from `on`: the nearest one that way.
fn step(at: &[(f32, f32, f32, f32)], on: usize, (dx, dy): (i32, i32)) -> usize {
    let Some(from) = at.get(on) else { return 0 };
    if dy == 0 {
        return (on as i32 + dx).clamp(0, at.len() as i32 - 1) as usize;
    }
    let further = |a: &(f32, f32, f32, f32)| (a.1 - from.1) * dy as f32;
    let row = at.iter().map(further).filter(|d| *d > 1.0).fold(f32::MAX, f32::min);
    let near = |a: &(f32, f32, f32, f32)| (a.0 - from.0).abs();
    (0..at.len()).filter(|i| (further(&at[*i]) - row).abs() < 1.0).min_by(|a, b| near(&at[*a]).total_cmp(&near(&at[*b]))).unwrap_or(on)
}

/// Cells of the grid from `top` on, and where it ends.
fn grid(n: usize, top: f32) -> (Vec<(f32, f32, f32, f32)>, f32) {
    let w = (W - 2.0 * PAD) / COLS as f32;
    let cell = |i: usize| (PAD + (i % COLS) as f32 * w, top + (i / COLS) as f32 * CELL_H, w, CELL_H);
    ((0..n).map(cell).collect(), top + n.div_ceil(COLS) as f32 * CELL_H)
}

impl App {
    /// The Windows key (or Windows+S, `search`): open it, or close it if it's open.
    pub(crate) unsafe fn toggle_start(&mut self, search: bool) {
        if let Some(start) = self.start.as_ref().filter(|s| !s.closing) {
            if start.search == search || !search {
                return self.close_start(true);
            }
            return; // Start is a search already
        }
        self.menu = None;
        self.start = None;
        let Ok(start) = self.new_start(search) else { return };
        let hwnd = start.sheet.hwnd;
        self.start = Some(start);
        if let Some(desk) = &self.desk {
            apps::load(&desk.apps, desk.sheet.hwnd, WM_MENU);
            winsettings::load(desk.sheet.hwnd, WM_MENU);
        }
        self.fill_start(true);
        let _ = self.draw_start();
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        // Windows lets the program that sent the last input take the keyboard.
        keys::nudge();
        let _ = SetForegroundWindow(hwnd);
        if self.covered_whole() {
            self.show_over();
        }
        self.start_animation();
    }

    /// The window in front, or the one Start is open over.
    pub(crate) unsafe fn front_app(&self) -> HWND {
        let front = GetForegroundWindow();
        self.start.as_ref().filter(|s| s.sheet.hwnd == front).map_or(front, |s| s.front)
    }

    unsafe fn new_start(&self, search: bool) -> Result<Start> {
        let desk = self.desk.as_ref().ok_or(E_FAIL)?;
        let s = self.dpi_scale;
        let mut sheet = Sheet::new(w!("OpenNotchStart"), start_proc, WINDOW_EX_STYLE(0))?;
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY), &mut info);
        let m = info.rcMonitor;
        // Room around it for the moment it's a little larger than itself.
        let size = (((W + 40.0) * s) as i32, ((H + 40.0) * s) as i32);
        sheet.fit(size)?;
        let mut open = Spring::new(0.0);
        open.set_target(100.0, APPEAR);
        Ok(Start {
            at: ((m.left + m.right - size.0) / 2, (m.top + m.bottom - size.1) / 2),
            sheet,
            search,
            open,
            closing: false,
            age: 0.0,
            front: Some(GetForegroundWindow()).filter(|f| dock::taskbar() != Some(*f)).unwrap_or(HWND(desk.front.0 as *mut _)),
            typed: String::new(),
            entries: Vec::new(),
            heads: Vec::new(),
            long: 0.0,
            scroll: Spring::new(0.0),
            tall: Spring::new(if search { TOP + 34.0 } else { H }),
            on: 0,
            glide: Glide::new(),
            hover: None,
            sure: Asked::default(),
            clicks: Clicks::default(),
            note: None,
            spots: Vec::new(),
            _floor: if self.covered_whole() { self.floor(m).ok() } else { None },
            files: Finder::start(desk.sheet.hwnd, WM_MENU),
            user: std::env::var("USERNAME").unwrap_or_default(),
        })
    }

    /// Browsers and apps made like them make their full-screen window a line shorter while another
    /// one has the keyboard, and the desktop shows below. Keep what was on that line there.
    unsafe fn floor(&self, m: RECT) -> Result<Sheet> {
        let line = desk::line_of_screen(m.left, m.bottom - 1, m.right - m.left).ok_or(E_FAIL)?;
        let mut sheet = Sheet::new(w!("OpenNotchFloor"), floor_proc, WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?;
        sheet.fit((m.right - m.left, 1))?;
        self.on_sheet(&sheet, |t, brush| {
            let mut x = 0;
            for run in line.chunk_by(|a, b| a == b) {
                self.ink(run[0] & 0xFF_FFFF, 1.0);
                t.FillRectangle(&rect(x as f32, 0.0, (x + run.len()) as f32, 1.0), brush);
                x += run.len();
            }
        })?;
        sheet.show(Some((m.left, m.bottom - 1)), 1.0)?;
        let _ = ShowWindow(sheet.hwnd, SW_SHOWNOACTIVATE);
        Ok(sheet)
    }

    /// Go back to a dot. `back`: return to the window you were in.
    pub(crate) unsafe fn close_start(&mut self, back: bool) {
        let Some(start) = self.start.as_mut().filter(|s| !s.closing) else { return };
        start.closing = true;
        start.open.set_target(0.0, VANISH);
        if back && !start.front.is_invalid() {
            let _ = SetForegroundWindow(start.front);
        }
        self.start_animation();
    }

    /// The apps or the files found changed.
    pub(crate) unsafe fn start_changed(&mut self) {
        if self.start.is_some() {
            self.fill_start(false);
            let _ = self.draw_start();
        }
    }

    /// Your pins, or until you change them the apps on the taskbar.
    fn pins(&self) -> Vec<String> {
        self.prefs.pins.clone().unwrap_or_else(|| self.desk.as_ref().map(|d| d.dock.ids()).unwrap_or_default())
    }

    /// Lay out what there is to show. `fresh`: for something newly typed, from its top.
    unsafe fn fill_start(&mut self, fresh: bool) {
        let pins = self.pins();
        let Some(desk) = &self.desk else { return };
        let Some(start) = &mut self.start else { return };
        let all = desk.apps.lock().map(|a| a.clone()).unwrap_or_default();
        let names: Vec<&str> = all.iter().map(|a| a.name.as_str()).collect();
        let app = |i: usize, at| Entry { want: Want::App(all[i].id.clone()), name: all[i].name.clone(), detail: String::new(), pic: all[i].pic.clone(), at };
        (start.entries, start.heads) = (Vec::new(), Vec::new());
        let mut top = 0.0;
        if start.typed.trim().is_empty() {
            if !start.search {
                let pinned: Vec<usize> = pins.iter().filter_map(|id| all.iter().position(|a| a.id.eq_ignore_ascii_case(id))).collect();
                for (head, list) in [("PINNED", pinned), ("ALL APPS", apps::find(&names, ""))] {
                    if list.is_empty() {
                        continue;
                    }
                    start.heads.push((top, head));
                    let (cells, end) = grid(list.len(), top + HEAD);
                    start.entries.extend(list.into_iter().zip(cells).map(|(i, at)| app(i, at)));
                    top = end + 6.0;
                }
            }
        } else {
            let mut put = |head: &'static str, list: Vec<Entry>| {
                if list.is_empty() {
                    return;
                }
                start.heads.push((top, head));
                top += HEAD;
                for mut e in list {
                    e.at = (PAD, top, W - 2.0 * PAD, ROW);
                    top += ROW;
                    start.entries.push(e);
                }
                top += 6.0;
            };
            let none = (0.0, 0.0, 0.0, 0.0);
            put("APPS", apps::find(&names, &start.typed).into_iter().take(APPS).map(|i| app(i, none)).collect());
            let page = |(name, page): (&str, &str)| Entry { want: Want::Page(page.to_string()), name: name.to_string(), detail: "Windows settings".into(), pic: None, at: none };
            let index = winsettings::all();
            // Until Windows' own index has been read, or without one: the most usual pages.
            let found: Vec<_> = if index.is_empty() {
                find_pages(&start.typed).into_iter().take(PAGES).map(|i| (SETTINGS[i].0, SETTINGS[i].1)).collect()
            } else {
                winsettings::find(index, &start.typed).into_iter().take(PAGES).map(|i| (index[i].name.as_str(), index[i].page.as_str())).collect()
            };
            put("SETTINGS", found.into_iter().map(page).collect());
            let file = |f: finder::Found| Entry { detail: f.path.rsplit_once('\\').map(|(folder, _)| folder.to_string()).unwrap_or_default(), want: Want::File(f.path), name: f.name, pic: f.pic, at: none };
            put("FILES", start.files.found(&start.typed).into_iter().map(file).collect());
        }
        start.long = top;
        if start.search {
            start.tall.set_target(if start.typed.trim().is_empty() { TOP + 34.0 } else { (TOP + top.max(ROW) + 8.0).min(H) }, MOVE);
        }
        if fresh {
            start.on = 0;
            start.scroll.set_target(0.0, MOVE);
        }
        start.on = start.on.min(start.entries.len().saturating_sub(1));
        start.aim();
        self.start_animation();
    }

    /// Step its appearing, scrolling and highlight. True while something moves.
    pub(crate) unsafe fn step_start(&mut self, dt: f32) -> bool {
        let Some(start) = &mut self.start else { return false };
        let gliding = start.glide.step(dt);
        if start.open.is_settled() && start.scroll.is_settled() && start.tall.is_settled() && start.age > ENTERED_S && !gliding && !start.closing {
            return false;
        }
        start.age += dt;
        for spring in [&mut start.open, &mut start.scroll, &mut start.tall] {
            spring.step(dt);
        }
        if start.closing && (start.open.is_settled() || start.open.value < 2.0) {
            self.start = None;
            self.check_covered(); // which looked away while it was open
            self.leave_over();
            return self.over_full.is_some();
        }
        let _ = self.draw_start();
        true
    }

    unsafe fn draw_start(&mut self) -> Result<()> {
        let Some(mut start) = self.start.take() else { return Ok(()) };
        let drawn = self.paint_start(&mut start);
        self.start = Some(start);
        drawn
    }

    unsafe fn paint_start(&self, start: &mut Start) -> Result<()> {
        let s = self.dpi_scale;
        let fonts = &self.gfx.fonts;
        let k = start.open.value / 100.0;
        let grow = SMALL + (1.0 - SMALL) * k;
        let (sw, sh) = (start.sheet.size.0 as f32, start.sheet.size.1 as f32);
        let (ox, oy) = ((sw - W * s) / 2.0, (sh - H * s) / 2.0);
        let y = |v: f32| v * s;
        let tall = start.tall.value;
        let bottom = start.bottom();
        let mut spots = Vec::new();
        self.on_sheet(&start.sheet, |t, brush| {
            // Everything below is drawn from the panel's own corner, and grows from the middle.
            let mid = Vector2 { X: W * s / 2.0, Y: if start.search { y(TOP / 2.0) } else { H * s / 2.0 } };
            let whole = Matrix3x2 { M11: grow, M12: 0.0, M21: 0.0, M22: grow, M31: ox + mid.X * (1.0 - grow), M32: oy + mid.Y * (1.0 - grow) };
            t.SetTransform(&whole);
            self.draw_panel(t, brush, rect(0.0, 0.0, y(W), y(tall)), RADIUS);

            // The field.
            self.ink(0xFFFFFF, 0.09);
            self.round_box(t, brush, rect(y(PAD), y(PAD), y(W - PAD), y(PAD + FIELD_H)), 14.0);
            self.ink(0xFFFFFF, 0.7);
            self.gfx.icon(t, Icon::Search, y(PAD + 22.0), y(PAD + FIELD_H / 2.0), y(17.0), brush);
            let field = rect(y(PAD + 42.0), y(PAD), y(W - PAD - 12.0), y(PAD + FIELD_H - 1.0));
            if start.typed.is_empty() {
                self.ink(0xFFFFFF, 0.45);
                self.gfx.text(t, "Search apps, settings and files", &fonts.title, rect(field.left + y(5.0), field.top, field.right, field.bottom), brush);
            } else {
                self.ink(0xFFFFFF, 1.0);
                self.gfx.text(t, &start.typed, &fonts.title, field, brush);
            }
            let caret = field.left + self.gfx.measure(&start.typed, &fonts.title) + s;
            if caret < field.right {
                self.brush.SetColor(&self.accent_now());
                self.brush.SetOpacity(1.0);
                self.round_box(t, brush, rect(caret, y(PAD + 13.0), caret + 2.0 * s, y(PAD + FIELD_H - 13.0)), 1.0);
            }

            // The apps, or what was found, under it.
            let scroll = start.scroll.value;
            t.PushAxisAlignedClip(&rect(0.0, y(TOP), y(W), y(bottom.min(tall - 4.0)).max(y(TOP))), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let shift = y(TOP - scroll);
            let moved = |m: &Matrix3x2, dy: f32| Matrix3x2 { M32: m.M32 + dy * m.M22, ..*m };
            t.SetTransform(&moved(&whole, shift));
            self.draw_lit(t, brush, &start.glide, 14.0);
            for (top, head) in &start.heads {
                self.ink(0xFFFFFF, 0.45);
                self.gfx.text(t, head, &fonts.kind, rect(y(PAD + 8.0), y(*top), y(W - PAD), y(top + HEAD)), brush);
            }
            let view = (scroll - CELL_H, scroll + bottom - TOP);
            let mut seen = 0;
            for (i, e) in start.entries.iter().enumerate() {
                let (x, top, w, h) = e.at;
                if top < view.0 || top > view.1 {
                    continue;
                }
                // One after another when it opens.
                let enter = ((start.age - seen as f32 * STAGGER_S) / ENTER_S).clamp(0.0, 1.0);
                let enter = 1.0 - (1.0 - enter).powi(3);
                seen += 1;
                let grid = h == CELL_H;
                let (cx, cy, size) = if grid { (x + w / 2.0, top + 12.0 + ICON / 2.0, ICON) } else { (x + 26.0, top + h / 2.0, 26.0) };
                let size = size * (0.55 + 0.45 * enter);
                let r = rect(y(cx - size / 2.0), y(cy - size / 2.0), y(cx + size / 2.0), y(cy + size / 2.0));
                if matches!(e.want, Want::Page(_)) {
                    self.ink(0xFFFFFF, 0.9 * enter);
                    self.gfx.icon(t, Icon::Gear, y(cx), y(cy), y(19.0), brush);
                } else {
                    self.draw_pic(t, brush, e.pic.as_deref(), &e.name, r, enter);
                }
                self.ink(0xFFFFFF, 0.92 * enter);
                if grid {
                    self.gfx.text(t, &e.name, &fonts.small_center, rect(y(x + 5.0), y(top + 58.0), y(x + w - 5.0), y(top + 78.0)), brush);
                } else {
                    let name = self.gfx.measure(&e.name, &fonts.pill) / s;
                    self.gfx.text(t, &e.name, &fonts.pill, rect(y(x + 50.0), y(top), y(x + w - 12.0), y(top + h)), brush);
                    self.ink(0xFFFFFF, 0.4 * enter);
                    let from = x + 50.0 + name + 12.0;
                    if from < x + w - 60.0 {
                        self.gfx.text(t, &e.detail, &fonts.time, rect(y(from), y(top), y(x + w - 12.0), y(top + h)), brush);
                    }
                }
                let on_screen = (TOP + top - scroll, TOP + top - scroll + h);
                let r = rect(ox + y(x), oy + y(on_screen.0.max(TOP)), ox + y(x + w), oy + y(on_screen.1.min(bottom)));
                if r.bottom > r.top {
                    spots.push((r, Spot::Entry(i)));
                }
            }
            t.SetTransform(&whole);
            t.PopAxisAlignedClip();
            let typed = !start.typed.trim().is_empty();
            if start.entries.is_empty() && (typed || !start.search) {
                self.ink(0xFFFFFF, 0.45);
                let none = if typed { "Nothing by that name" } else { "Loading apps…" };
                self.gfx.text(t, none, &fonts.bubble_text, rect(y(PAD + 8.0), y(TOP), y(W - PAD), y(TOP + ROW)), brush);
            }
            if start.search && !typed && tall > TOP + 20.0 {
                self.ink(0xFFFFFF, 0.4);
                self.gfx.text(t, "Start typing. Enter opens what's chosen, Esc closes.", &fonts.time, rect(y(PAD + 8.0), y(TOP - 4.0), y(W - PAD), y(TOP + 22.0)), brush);
            }
            // Where you are in it.
            let room = bottom - TOP;
            if start.long > room && tall >= bottom {
                let bar = (room * room / start.long).max(28.0);
                let from = TOP + (room - bar) * (scroll / (start.long - room)).clamp(0.0, 1.0);
                self.ink(0xFFFFFF, 0.25);
                self.round_box(t, brush, rect(y(W - 7.0), y(from), y(W - 4.0), y(from + bar)), 1.5);
            }

            // Below: who you are, and turning the PC off.
            if !start.search {
                let mid = H - FOOT / 2.0 - 2.0;
                self.ink(0xFFFFFF, 0.1);
                t.FillRectangle(&rect(y(PAD), y(H - FOOT), y(W - PAD), y(H - FOOT) + s), brush);
                let face = rect(y(PAD + 4.0), y(mid - 14.0), y(PAD + 32.0), y(mid + 14.0));
                self.brush.SetColor(&self.accent_now());
                self.brush.SetOpacity(0.9);
                self.round_box(t, brush, face, 14.0);
                self.ink(0x000000, 0.85);
                let first: String = start.user.chars().take(1).flat_map(char::to_uppercase).collect();
                self.gfx.text(t, &first, &fonts.ring_value, face, brush);
                let hint = start.note.unwrap_or("Right-click an app to pin or unpin it");
                self.ink(0xFFFFFF, 0.92);
                self.gfx.text(t, &start.user, &fonts.pill, rect(y(PAD + 42.0), y(mid - 17.0), y(300.0), y(mid + 1.0)), brush);
                self.ink(0xFFFFFF, 0.45);
                self.gfx.text(t, hint, &fonts.time, rect(y(PAD + 42.0), y(mid - 1.0), y(330.0), y(mid + 16.0)), brush);
                let mut x = W - PAD - 36.0;
                let buttons = POWER.iter().rev().map(|(what, icon, name)| (Spot::Power(*what), *icon, *name));
                let mut said = None;
                for (spot, icon, name) in buttons {
                    let r = rect(y(x), y(mid - 17.0), y(x + 34.0), y(mid + 17.0));
                    let sure = matches!(spot, Spot::Power(p) if start.sure.is(p));
                    let on = start.hover == Some(spot);
                    self.ink(if sure { DAY_RED } else { 0xFFFFFF }, if sure { 0.95 } else if on { 0.2 } else { 0.08 });
                    self.round_box(t, brush, r, 17.0);
                    self.ink(0xFFFFFF, 0.95);
                    self.gfx.icon(t, icon, y(x + 17.0), y(mid), y(if on { 16.0 } else { 15.0 }), brush);
                    if on {
                        said = Some(if sure { "Click again" } else { name });
                    }
                    spots.push((rect(ox + r.left, oy + r.top, ox + r.right, oy + r.bottom), spot));
                    x -= 40.0;
                }
                if let Some(said) = said {
                    self.ink(0xFFFFFF, 0.7);
                    self.gfx.text(t, said, &fonts.time_right, rect(y(330.0), y(mid - 17.0), y(x + 30.0), y(mid + 17.0)), brush);
                }
            }
        })?;
        start.spots = spots;
        start.sheet.show(Some(start.at), (k * 1.4).min(1.0))
    }

    unsafe fn start_hover(&mut self, at: Option<(f32, f32)>) {
        let Some(start) = &mut self.start else { return };
        let to = at.and_then(|(x, y)| start.spots.iter().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)).map(|s| s.1);
        if to == start.hover {
            return;
        }
        start.sure = Asked::default(); // it was about the one the pointer left
        start.hover = to;
        if let Some(Spot::Entry(i)) = to {
            start.on = i;
            start.aim();
        }
        self.start_animation();
        let _ = self.draw_start();
    }

    unsafe fn start_click(&mut self, msg: u32) {
        let Some(start) = &mut self.start else { return };
        if !start.clicks.is_click(msg) {
            return;
        }
        let right = msg == WM_RBUTTONUP;
        match start.hover.filter(|_| !start.closing) {
            Some(Spot::Entry(i)) if right => {
                if let Some(Want::App(id)) = start.entries.get(i).map(|e| e.want.clone()) {
                    self.toggle_pin(id);
                }
            }
            _ if right => {}
            Some(Spot::Entry(i)) => self.start_open(i),
            Some(Spot::Power(what)) if !start.sure.go_ahead(what, Instant::now(), apps::double_click()) => {
                let _ = self.draw_start();
            }
            Some(Spot::Power(what)) => {
                self.close_start(true);
                what.go();
            }
            None => {}
        }
    }

    unsafe fn toggle_pin(&mut self, id: String) {
        let mut pins = self.pins();
        let there = pins.iter().position(|p| p.eq_ignore_ascii_case(&id));
        match there {
            Some(i) => drop(pins.remove(i)),
            None => pins.push(id),
        }
        self.prefs.pins = Some(pins);
        self.prefs.save();
        if let Some(start) = &mut self.start {
            start.note = Some(if there.is_some() { "Unpinned" } else { "Pinned" });
        }
        self.fill_start(false);
        let _ = self.draw_start();
    }

    unsafe fn start_open(&mut self, i: usize) {
        let Some(want) = self.start.as_ref().and_then(|s| s.entries.get(i)).map(|e| e.want.clone()) else { return };
        self.close_start(false);
        match want {
            Want::App(id) => apps::start(&id),
            Want::Page(page) => apps::show(&format!("ms-settings:{page}")),
            Want::File(path) => apps::show(&path),
        }
    }

    unsafe fn start_key(&mut self, key: VIRTUAL_KEY) {
        let Some(start) = self.start.as_mut().filter(|s| !s.closing) else { return };
        let by = match key {
            VK_ESCAPE if !start.typed.is_empty() => {
                start.typed.clear();
                return self.fill_start(true);
            }
            VK_ESCAPE => return self.close_start(true),
            VK_RETURN => {
                let on = start.on;
                return self.start_open(on);
            }
            VK_UP => (0, -1),
            VK_DOWN => (0, 1),
            VK_LEFT => (-1, 0),
            VK_RIGHT => (1, 0),
            _ => return,
        };
        let at: Vec<_> = start.entries.iter().map(|e| e.at).collect();
        start.on = step(&at, start.on, by);
        // Bring it into view.
        if let Some((_, top, _, h)) = at.get(start.on) {
            let room = start.bottom() - TOP;
            let to = start.scroll.target.clamp((top + h - room).max(0.0), if start.on < COLS { 0.0f32.max(top + h - room) } else { (top - HEAD).max(0.0) }.max((top + h - room).max(0.0)));
            start.scroll.set_target(to, MOVE);
        }
        start.aim();
        self.start_animation();
    }

    unsafe fn start_wheel(&mut self, delta: i32) {
        let Some(start) = &mut self.start else { return };
        let most = (start.long - (start.bottom() - TOP)).max(0.0);
        let to = (start.scroll.target - delta as f32 / 120.0 * CELL_H).clamp(0.0, most);
        start.scroll.set_target(to, MOVE);
        self.start_animation();
    }

    unsafe fn start_type(&mut self, c: char) {
        let Some(start) = self.start.as_mut().filter(|s| !s.closing) else { return };
        match c {
            '\u{8}' if start.typed.pop().is_some() => {}
            c if !c.is_control() && start.typed.chars().count() < 60 && !(c == ' ' && start.typed.is_empty()) => start.typed.push(c),
            _ => return,
        }
        start.note = None;
        start.files.look(&start.typed);
        self.fill_start(true);
        let _ = self.draw_start();
    }
}

impl Start {
    /// Where the scrolling part ends.
    fn bottom(&self) -> f32 {
        if self.search { H - 8.0 } else { H - FOOT }
    }

    /// Send the highlight to the chosen one.
    fn aim(&mut self) {
        // The text height in px was scaled when it was laid out; the highlight is scaled here.
        let s = (self.sheet.size.0 as f32) / (W + 40.0);
        self.glide.to(self.entries.get(self.on).map(|e| {
            let (x, y, w, h) = e.at;
            rect(x * s, y * s, (x + w) * s, (y + h) * s)
        }));
    }

    /// You've gone to another window, neither this one nor the one it was opened over.
    pub(crate) unsafe fn left_for(&self, now: HWND) -> bool {
        !now.is_invalid() && now != self.sheet.hwnd && now != self.front && dock::taskbar() != Some(now)
    }
}

extern "system" fn floor_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows' own answer to everything.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

extern "system" fn start_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEMOVE => {
                dock_view::watch_leave(hwnd);
                window::with_app(|app| app.start_hover(Some(window::mouse_pos(lparam))));
            }
            WM_MOUSELEAVE => {
                window::with_app(|app| app.start_hover(None));
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_LBUTTONDBLCLK => {
                window::with_app(|app| {
                    app.start_hover(Some(window::mouse_pos(lparam)));
                    app.start_click(msg);
                });
            }
            WM_MOUSEWHEEL => {
                window::with_app(|app| app.start_wheel((wparam.0 >> 16) as u16 as i16 as i32));
            }
            WM_KEYDOWN => {
                window::with_app(|app| app.start_key(VIRTUAL_KEY(wparam.0 as u16)));
            }
            WM_CHAR => {
                if let Some(c) = char::from_u32(wparam.0 as u32) {
                    window::with_app(|app| app.start_type(c));
                }
            }
            // You clicked somewhere else.
            WM_ACTIVATE if wparam.0 & 0xFFFF == 0 => {
                window::with_app(|app| {
                    if app.start.as_ref().is_some_and(|s| s.sheet.hwnd == hwnd) {
                        app.close_start(false);
                    }
                });
            }
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
#[path = "tests/start.rs"]
mod tests;
