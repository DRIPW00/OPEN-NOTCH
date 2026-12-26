//! Start and search, in one window that takes shape in the middle of the screen. The Windows
//! key opens it with your pinned apps and all the others; Windows+S with the search field
//! alone. What's typed finds apps, Windows' settings and files. Only with the redesigned
//! desktop on: otherwise both keys are Windows' own (keys.rs). Under the best match among the apps
//! is what else can be done with it: its own tasks and recent files, and what Windows offers.

use super::*;
use apps::{Asked, Power, POWER};
use finder::Finder;
use jump::{Jump, Pick, Verb};
use menu::WM_MENU;
use sheet::{Body, Clicks, Glide, Pour, Sheet};
use spring::MOVE;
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
/// What can be done with the best match: two in a row, this tall and this far in.
const DEED_H: f32 = 34.0;
const DEED_IN: f32 = 44.0;
/// Its own tasks and files among them, at most.
const OWN: usize = 6;
/// Results of each kind.
const APPS: usize = 5;
const PAGES: usize = 4;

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
    /// Something else to do with an app.
    Deed(String, Deed),
    Page(String),
    File(String),
    /// An answer, to be copied; None: there's none yet, or a reason why.
    Answer(Option<String>),
    /// Settings > Extras, where currency rates are switched on.
    Extras,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Deed {
    Own(usize),
    Verb(Verb),
    PinStart,
    PinDock,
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
    icon: Option<Icon>,
    /// Where it is, before scrolling: left, top, width, height.
    at: (f32, f32, f32, f32),
}

pub(crate) struct Start {
    sheet: Sheet,
    at: (i32, i32),
    /// Windows+S: the field alone, until something is typed.
    search: bool,
    pour: Pour,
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
    /// Where the pointer was last, on the sheet.
    pointer: (f32, f32),
    sure: Asked,
    /// The app that Uninstall was chosen once for.
    unsure: Asked<String>,
    clicks: Clicks,
    /// What the button went down on: the list may change before it's let go.
    pressed: Option<Want>,
    /// The best match, and what there is about it once it's been read.
    best: Option<(String, Jump, Option<jump::Found>)>,
    /// Said for a moment at the bottom.
    note: Option<&'static str>,
    spots: Vec<(D2D_RECT_F, Spot)>,
    files: Finder,
    user: String,
    /// Your picture in Windows.
    face: Option<pics::Pic>,
    /// Over a full-screen app: its lowest line, as it was.
    _floor: Option<Sheet>,
}

/// The picture of your Windows account.
unsafe fn face() -> Option<pics::Pic> {
    use windows::Win32::Security::{GetTokenInformation, TokenUser, SID, TOKEN_QUERY, TOKEN_USER};
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut token = HANDLE::default();
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
    let mut data = [0u64; 32]; // as aligned as TOKEN_USER has to be
    let mut size = 0;
    let got = GetTokenInformation(token, TokenUser, Some(data.as_mut_ptr().cast()), 256, &mut size);
    let _ = CloseHandle(token);
    got.ok()?;
    // SAFETY: Windows filled it with a TOKEN_USER, whose SID points into the same bytes.
    let sid = (*data.as_ptr().cast::<TOKEN_USER>()).User.Sid.0.cast::<SID>();
    let parts = std::slice::from_raw_parts((&raw const (*sid).SubAuthority).cast::<u32>(), (*sid).SubAuthorityCount as usize);
    let who = parts.iter().fold(format!("S-1-{}", (*sid).IdentifierAuthority.Value[5]), |all, p| format!("{all}-{p}"));
    let key = windows::core::HSTRING::from(format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AccountPicture\\Users\\{who}"));
    let (mut path, mut size) = ([0u16; 512], 1024);
    RegGetValueW(HKEY_LOCAL_MACHINE, &key, w!("Image96"), RRF_RT_REG_SZ, None, Some(path.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
    let path = String::from_utf16_lossy(path.split(|c| *c == 0).next()?);
    pics::Pics::new().ok()?.png(&std::fs::read(path).ok()?)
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

/// Places for `list`, a row each from `top` on, and where they end. What can be done with an app
/// goes two in a row under it.
fn rows(list: &mut [Entry], mut top: f32) -> f32 {
    let wide = (W - 2.0 * PAD - DEED_IN) / 2.0;
    let mut second = false;
    for i in 0..list.len() {
        if matches!(list[i].want, Want::Deed(..)) {
            list[i].at = (PAD + DEED_IN + if second { wide } else { 0.0 }, top, wide, DEED_H);
            let more = matches!(list.get(i + 1).map(|e| &e.want), Some(Want::Deed(..)));
            if second || !more {
                top += DEED_H + if more { 0.0 } else { 6.0 };
            }
            second = !second && more;
        } else {
            list[i].at = (PAD, top, W - 2.0 * PAD, ROW);
            top += ROW;
        }
    }
    top
}

/// Cells of the grid from `top` on, and where it ends.
fn grid(n: usize, top: f32) -> (Vec<(f32, f32, f32, f32)>, f32) {
    let w = (W - 2.0 * PAD) / COLS as f32;
    let cell = |i: usize| (PAD + (i % COLS) as f32 * w, top + (i / COLS) as f32 * CELL_H, w, CELL_H);
    ((0..n).map(cell).collect(), top + n.div_ceil(COLS) as f32 * CELL_H)
}

/// What Start shows with nothing typed.
fn listed(all: &[apps::InstalledApp], pins: &[String]) -> [(&'static str, Vec<usize>); 2] {
    let names: Vec<&str> = all.iter().map(|a| a.name.as_str()).collect();
    let pinned = pins.iter().filter_map(|id| all.iter().position(|a| a.id.eq_ignore_ascii_case(id))).collect();
    [("Pinned", pinned), ("All apps", apps::find(&names, ""))]
}

/// Those of them you see before scrolling.
pub(crate) fn first_view(all: &[apps::InstalledApp], pins: &[String]) -> Vec<usize> {
    let (mut top, mut out) = (0.0, Vec::new());
    for (_, list) in listed(all, pins).into_iter().filter(|l| !l.1.is_empty()) {
        let (cells, end) = grid(list.len(), top + HEAD);
        out.extend(list.into_iter().zip(cells).filter(|(_, at)| at.1 < H - FOOT - TOP).map(|(i, _)| i));
        top = end + 6.0;
    }
    out
}

impl App {
    /// The Windows key (or Windows+S, `search`): open it, or close it if it's open.
    pub(crate) unsafe fn toggle_start(&mut self, search: bool) {
        if let Some(start) = self.start.as_ref().filter(|s| !s.pour.closing()) {
            if start.search == search || !search {
                return self.close_start(true);
            }
            return; // Start is a search already
        }
        self.close_menu(false);
        self.peek.want(None);
        let front = self.start_over();
        if let Some(start) = &mut self.start {
            start.back(search, front); // it was closing
        } else {
            let Ok(start) = self.new_start(search, front) else { return };
            self.start = Some(start);
        }
        let Some(hwnd) = self.start.as_ref().map(|s| s.sheet.hwnd) else { return };
        self.in_use();
        if let Some(desk) = &self.desk {
            apps::load(&desk.apps, self.pins(), true, desk.sheet.hwnd, WM_MENU);
            winsettings::load(desk.sheet.hwnd, WM_MENU);
        }
        self.fill_start(true);
        let _ = self.draw_start();
        glass::show_window(hwnd, SW_SHOWNA);
        // Windows lets the program that sent the last input take the keyboard.
        keys::nudge();
        let _ = SetForegroundWindow(hwnd);
        if self.covered_whole() && self.over_full != Some(true) {
            self.show_over(); // the bar and the dock are there already if it only turned round
        }
        self.start_afresh();
    }

    /// The app you're in. Windows' taskbar isn't one, nor its box of icons: then it's the one before.
    pub(crate) unsafe fn front_app(&self) -> HWND {
        let front = self.front_window();
        self.desk.as_ref().filter(|_| missing::theirs(front)).map_or(front, |d| HWND(d.front.0 as *mut _))
    }

    /// The window in front, or the one Start is open over.
    pub(crate) unsafe fn front_window(&self) -> HWND {
        let front = GetForegroundWindow();
        self.start.as_ref().filter(|s| s.sheet.hwnd == front).map_or(front, |s| s.front)
    }

    /// The window Start opens over, to go back to.
    unsafe fn start_over(&self) -> HWND {
        let front = GetForegroundWindow();
        let ours = self.start.as_ref().is_some_and(|s| s.sheet.hwnd == front);
        if !ours && !missing::theirs(front) && !winstart::is(front) {
            return front;
        }
        if let Some(start) = &self.start {
            return start.front;
        }
        HWND(if self.covered_whole() { self.full_app } else { self.desk.as_ref().map_or(0, |d| d.front.0) } as *mut _)
    }

    unsafe fn new_start(&self, search: bool, front: HWND) -> Result<Start> {
        let desk = self.desk.as_ref().ok_or(E_FAIL)?;
        let s = self.dpi_scale;
        let mut sheet = Sheet::new(w!("OpenNotchStart"), start_proc, WINDOW_EX_STYLE(0))?;
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY), &mut info);
        let m = info.rcMonitor;
        // Room around it for the moment it's a little larger than itself.
        let size = (((W + 40.0) * s) as i32, ((H + 40.0) * s) as i32);
        sheet.fit(size)?;
        Ok(Start {
            at: ((m.left + m.right - size.0) / 2, (m.top + m.bottom - size.1) / 2),
            sheet,
            search,
            pour: Pour::new(),
            front,
            typed: String::new(),
            entries: Vec::new(),
            heads: Vec::new(),
            long: 0.0,
            scroll: Spring::new(0.0),
            tall: Spring::new(if search { TOP + 34.0 } else { H }),
            on: 0,
            glide: Glide::new(),
            hover: None,
            pointer: (0.0, 0.0),
            sure: Asked::default(),
            unsure: Asked::default(),
            pressed: None,
            clicks: Clicks::default(),
            best: None,
            note: None,
            spots: Vec::new(),
            _floor: if self.covered_whole() && !self.game { self.floor(m).ok() } else { None },
            files: Finder::start(desk.sheet.hwnd, WM_MENU),
            user: std::env::var("USERNAME").unwrap_or_default(),
            face: face(),
        })
    }

    /// Browsers and apps made like them make their full-screen window a line shorter while another
    /// one has the keyboard, and the desktop shows below. Keep what was on that line there.
    unsafe fn floor(&self, m: RECT) -> Result<Sheet> {
        let line = desk::part_of_screen(m.left, m.bottom - 1, m.right - m.left, 1).ok_or(E_FAIL)?;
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
        glass::show_window(sheet.hwnd, SW_SHOWNOACTIVATE);
        Ok(sheet)
    }

    /// Go back to a dot. `back`: return to the window you were in.
    pub(crate) unsafe fn close_start(&mut self, back: bool) {
        let Some(start) = self.start.as_mut().filter(|s| !s.pour.closing()) else { return };
        start.pour.close();
        if back && !start.front.is_invalid() {
            let _ = SetForegroundWindow(start.front);
        }
        self.start_afresh();
    }

    /// The apps or the files found changed.
    pub(crate) unsafe fn start_changed(&mut self) {
        if self.start.is_some() {
            self.fill_start(false);
            let _ = self.draw_start();
        }
    }

    /// Your pins, or until you change them the apps on the taskbar.
    pub(crate) fn pins(&self) -> Vec<String> {
        self.prefs.pins.clone().unwrap_or_else(|| self.desk.as_ref().map(|d| d.dock.ids()).unwrap_or_default())
    }

    /// Lay out what there is to show. `fresh`: for something newly typed, from its top.
    unsafe fn fill_start(&mut self, fresh: bool) {
        let pins = self.pins();
        // What's chosen stays so when something comes in above it.
        let chosen = self.start.as_ref().filter(|_| !fresh).and_then(|s| s.entries.get(s.on)).map(|e| e.want.clone());
        let Some(desk) = &self.desk else { return };
        let Some(start) = &mut self.start else { return };
        let all = desk.apps.lock().map(|a| a.clone()).unwrap_or_default();
        let names: Vec<&str> = all.iter().map(|a| a.name.as_str()).collect();
        let app = |i: usize, at| Entry { want: Want::App(all[i].id.clone()), name: all[i].name.clone(), detail: String::new(), pic: all[i].pic.clone().or_else(|| desk.dock.button(&all[i].id)?.pic.clone()), icon: None, at };
        (start.entries, start.heads) = (Vec::new(), Vec::new());
        let mut top = 0.0;
        if start.typed.trim().is_empty() {
            if !start.search {
                for (head, list) in listed(&all, &pins) {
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
            let mut put = |head: &'static str, mut list: Vec<Entry>| {
                if list.is_empty() {
                    return;
                }
                start.heads.push((top, head));
                top = rows(&mut list, top + HEAD) + 6.0;
                start.entries.extend(list);
            };
            let none = (0.0, 0.0, 0.0, 0.0);
            // What it comes to, before anything else: Enter copies it.
            let answer = |name: String, detail: String, want| Entry { want, name, detail, pic: None, icon: None, at: none };
            let found = answers::answer(&start.typed, when::unix_now()).map(|a| answer(a.say, format!("{}  ·  Enter copies it", a.how), Want::Answer(Some(a.copy))));
            let found = found.or_else(|| {
                let money = answers::money(&start.typed)?;
                if !self.prefs.rates {
                    return Some(answer("Currency rates are off".into(), "Turn them on in Settings".into(), Want::Extras));
                }
                Some(match online::convert(&money, desk.sheet.hwnd, WM_MENU) {
                    online::Rate::Is(a) => answer(a.say, format!("{}  ·  Enter copies it", a.how), Want::Answer(Some(a.copy))),
                    online::Rate::Asking => answer("One moment".into(), "Asking for today's rate".into(), Want::Answer(None)),
                    online::Rate::Failed => answer("No rate right now".into(), "Couldn't reach frankfurter.dev".into(), Want::Answer(None)),
                    online::Rate::Unknown => answer("No rate for that".into(), "The bank's list doesn't have it".into(), Want::Answer(None)),
                })
            });
            put("Answer", found.into_iter().collect());
            let mut found: Vec<Entry> = apps::find(&names, &start.typed).into_iter().take(APPS).map(|i| app(i, none)).collect();
            match found.first().map(|e| e.want.clone()) {
                Some(Want::App(id)) => {
                    if start.best.as_ref().is_none_or(|b| b.0 != id) {
                        start.best = Some((id.clone(), Jump::start(&id, None, true, Some((desk.sheet.hwnd, WM_MENU))), None));
                    }
                    if let Some((_, jump, known @ None)) = &mut start.best {
                        *known = jump.ready();
                    }
                    if let Some((_, _, Some(known))) = &start.best {
                        let pinned = pins.iter().any(|p| p.eq_ignore_ascii_case(&id));
                        found.splice(1..1, deeds(&id, known, pinned, desk.dock.button(&id).is_some_and(|b| b.pinned)));
                    }
                }
                _ => start.best = None,
            }
            put("Apps", found);
            let page = |(name, page): (&str, &str)| Entry { want: Want::Page(page.to_string()), name: name.to_string(), detail: "Windows settings".into(), pic: None, icon: None, at: none };
            let index = winsettings::all();
            // Until Windows' own index has been read, or without one: the most usual pages.
            let found: Vec<_> = if index.is_empty() {
                find_pages(&start.typed).into_iter().take(PAGES).map(|i| (SETTINGS[i].0, SETTINGS[i].1)).collect()
            } else {
                winsettings::find(&index, &start.typed).into_iter().take(PAGES).map(|i| (index[i].name, index[i].page)).collect()
            };
            put("Settings", found.into_iter().map(page).collect());
            let file = |f: finder::Found| Entry { detail: f.path.rsplit_once('\\').map(|(folder, _)| folder.to_string()).unwrap_or_default(), want: Want::File(f.path), name: f.name, pic: f.pic, icon: None, at: none };
            put("Files", start.files.found(&start.typed).into_iter().map(file).collect());
        }
        start.long = top;
        if start.search {
            start.tall.set_target(if start.typed.trim().is_empty() { TOP + 34.0 } else { (TOP + top.max(ROW) + 8.0).min(H) }, MOVE);
        }
        if fresh {
            start.on = 0;
            start.scroll.set_target(0.0, MOVE);
        }
        // An app may be there twice, pinned and among all: the one you were on, if it still is.
        if let Some(c) = chosen.filter(|c| start.entries.get(start.on).is_none_or(|e| e.want != *c)) {
            start.on = start.entries.iter().position(|e| e.want == c).unwrap_or(start.on);
        }
        start.on = start.on.min(start.entries.len().saturating_sub(1));
        start.aim();
        start.hurry();
        self.start_animation();
    }

    /// Step its appearing, scrolling and highlight. True while something moves.
    pub(crate) unsafe fn step_start(&mut self, dt: f32) -> bool {
        let Some(start) = &mut self.start else { return false };
        let gliding = start.glide.step(dt);
        if !start.pour.step(dt) && start.scroll.is_settled() && start.tall.is_settled() && !gliding {
            return false;
        }
        for spring in [&mut start.scroll, &mut start.tall] {
            spring.step(dt);
        }
        if start.pour.gone() {
            self.start = None;
            self.in_use();
            self.check_covered(); // which looked away while it was open
            self.leave_over();
            return self.over_full.is_some();
        }
        let _ = self.draw_start();
        true
    }

    pub(crate) unsafe fn draw_start(&mut self) -> Result<()> {
        let Some(mut start) = self.start.take() else { return Ok(()) };
        let drawn = self.paint_start(&mut start);
        self.start = Some(start);
        drawn
    }

    unsafe fn paint_start(&self, start: &mut Start) -> Result<()> {
        let s = self.dpi_scale;
        let fonts = &self.gfx.fonts;
        let (sw, sh) = (start.sheet.size.0 as f32, start.sheet.size.1 as f32);
        let (ox, oy) = ((sw - W * s) / 2.0, (sh - H * s) / 2.0);
        let y = |v: f32| v * s;
        let tall = start.tall.value;
        let bottom = start.bottom();
        let mut spots = Vec::new();
        let r = start.pour.unfold(rect(ox, oy, ox + y(W), oy + y(tall)));
        let body = Body { r, top: y(RADIUS), bottom: y(RADIUS), up: None };
        let row = |i: usize| start.pour.row(i);
        self.on_sheet(&start.sheet, |t, brush| self.draw_body(t, brush, &body, || {
            // Everything below is drawn from the panel's own corner.
            let whole = Matrix3x2::translation(ox, oy);
            t.SetTransform(&whole);
            self.arriving(t, (row(0).0, -row(0).1), || {
            // The field.
            self.ink(0xFFFFFF, 0.09);
            self.round_box(t, brush, rect(y(PAD), y(PAD), y(W - PAD), y(PAD + FIELD_H)), 14.0);
            self.ink(0xFFFFFF, 0.7);
            self.gfx.icon(t, Icon::Search, y(PAD + 22.0), y(PAD + FIELD_H / 2.0), y(17.0), brush);
            let field = rect(y(PAD + 42.0), y(PAD), y(W - PAD - 12.0), y(PAD + FIELD_H - 1.0));
            if start.typed.is_empty() {
                self.ink(0xFFFFFF, 0.45);
                self.gfx.text(t, "Search, or work something out: 18% of 240", &fonts.title, rect(field.left + y(5.0), field.top, field.right, field.bottom), brush);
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
            });

            // The apps, or what was found, under it.
            let scroll = start.scroll.value;
            t.PushAxisAlignedClip(&rect(0.0, y(TOP), y(W), y(bottom.min(tall - 4.0)).max(y(TOP))), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let shift = y(TOP - scroll);
            let moved = |m: &Matrix3x2, dy: f32| Matrix3x2 { M32: m.M32 + dy * m.M22, ..*m };
            t.SetTransform(&moved(&whole, shift));
            self.arriving(t, (row(1).0, 0.0), || {
                self.draw_lit(t, brush, &start.glide, 14.0);
                for (top, head) in &start.heads {
                    self.ink(0xFFFFFF, 0.55);
                    self.gfx.text(t, head, &fonts.pill, rect(y(PAD + 8.0), y(*top), y(W - PAD), y(top + HEAD)), brush);
                }
            });
            let view = (scroll - CELL_H, scroll + bottom - TOP);
            let mut seen = 0;
            for (i, e) in start.entries.iter().enumerate() {
                let (x, top, w, h) = e.at;
                if top < view.0 || top > view.1 {
                    continue;
                }
                // From the first corner to the last when it opens.
                let grid = h == CELL_H;
                let (enter, dy) = row(1 + if grid { seen / COLS + seen % COLS } else { seen });
                seen += 1;
                let deed = h == DEED_H;
                let (cx, cy, size) = if grid { (x + w / 2.0, top + 12.0 + ICON / 2.0, ICON) } else if deed { (x + 18.0, top + h / 2.0, 18.0) } else { (x + 26.0, top + h / 2.0, 26.0) };
                // The chosen one stands out a little.
                let chosen = if i == start.on { start.glide.strength() } else { 0.0 };
                let rest = y(size).round();
                let half = (rest * (0.55 + 0.45 * enter) + (rest * 0.1).round() * chosen) / 2.0;
                let mid = (y(cx), y(cy + dy));
                let r = rect(mid.0 - half, mid.1 - half, mid.0 + half, mid.1 + half);
                let cy = cy + dy;
                if let Some(icon) = e.icon {
                    self.ink(0xFFFFFF, 0.75 * enter);
                    self.gfx.icon(t, icon, y(cx), y(cy), y(15.0), brush);
                } else if matches!(e.want, Want::Page(_) | Want::Answer(_) | Want::Extras) {
                    self.ink(0xFFFFFF, 0.9 * enter);
                    self.gfx.icon(t, if matches!(e.want, Want::Answer(_)) { Icon::Equals } else { Icon::Gear }, y(cx), y(cy), y(19.0), brush);
                } else {
                    self.draw_pic(t, brush, e.pic.as_deref(), &e.name, r, enter);
                }
                self.ink(0xFFFFFF, 0.92 * enter);
                if grid {
                    self.gfx.text(t, &e.name, &fonts.small_center, rect(y(x + 5.0), y(top + 58.0), y(x + w - 5.0), y(top + 78.0)), brush);
                } else if deed {
                    let sure = matches!(&e.want, Want::Deed(id, Deed::Verb(Verb::Uninstall)) if start.unsure.is(id));
                    self.gfx.text(t, if sure { "Again to uninstall" } else { &e.name }, &fonts.bubble_text, rect(y(x + 36.0), y(top), y(x + w - 10.0), y(top + h)), brush);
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
                self.arriving(t, row(5), || {
                let mid = H - FOOT / 2.0 - 2.0;
                self.ink(0xFFFFFF, 0.1);
                t.FillRectangle(&rect(y(PAD), y(H - FOOT), y(W - PAD), y(H - FOOT) + s), brush);
                let face = rect(y(PAD + 4.0), y(mid - 16.0), y(PAD + 36.0), y(mid + 16.0));
                if let Some(image) = start.face.as_ref().and_then(|p| self.image(t, p, y(32.0).round() as u32)) {
                    gfx::rounded_image(t, &image, face.left, face.top, y(32.0), y(16.0), 1.0);
                } else {
                    self.brush.SetColor(&self.accent_now());
                    self.brush.SetOpacity(0.9);
                    self.round_box(t, brush, face, 16.0);
                    self.ink(0x000000, 0.85);
                    let first: String = start.user.chars().take(1).flat_map(char::to_uppercase).collect();
                    self.gfx.text(t, &first, &fonts.ring_value, face, brush);
                }
                let hint = start.note.unwrap_or("Right-click an app for more");
                self.ink(0xFFFFFF, 0.92);
                self.gfx.text(t, &start.user, &fonts.pill, rect(y(PAD + 46.0), y(mid - 17.0), y(300.0), y(mid + 1.0)), brush);
                self.ink(0xFFFFFF, 0.45);
                self.gfx.text(t, hint, &fonts.time, rect(y(PAD + 46.0), y(mid - 1.0), y(330.0), y(mid + 16.0)), brush);
                let mut x = W - PAD - 36.0;
                let buttons = POWER.iter().rev().map(|(what, icon, name)| (Spot::Power(*what), *icon, *name));
                let mut said = None;
                for (spot, icon, name) in buttons {
                    let r = rect(y(x), y(mid - 17.0), y(x + 34.0), y(mid + 17.0));
                    let sure = matches!(&spot, Spot::Power(p) if start.sure.is(p));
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
                });
            }
            t.SetTransform(&Matrix3x2::identity());
        }))?;
        start.spots = spots;
        start.sheet.show(Some(start.at), 1.0)
    }

    unsafe fn start_hover(&mut self, at: Option<(f32, f32)>) {
        let Some(start) = &mut self.start else { return };
        start.pointer = at.unwrap_or(start.pointer);
        let to = at.and_then(|(x, y)| start.spots.iter().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)).map(|s| s.1);
        if to == start.hover {
            return;
        }
        (start.sure, start.unsure) = Default::default(); // it was about the one the pointer left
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
            start.pressed = match start.hover {
                Some(Spot::Entry(i)) => start.entries.get(i).map(|e| e.want.clone()),
                _ => None,
            };
            return;
        }
        let right = msg == WM_RBUTTONUP;
        let on = |hover: Option<Spot>| hover.and_then(|h| if let Spot::Entry(i) = h { start.entries.get(i).map(|e| e.want.clone()) } else { None });
        if !right && start.pressed.take() != on(start.hover) {
            return;
        }
        match start.hover.filter(|_| !start.pour.closing()) {
            Some(Spot::Entry(i)) if right => {
                let Some((Want::App(id), name, pic)) = start.entries.get(i).map(|e| (e.want.clone(), e.name.clone(), e.pic.clone())) else { return };
                let (hwnd, at) = (start.sheet.hwnd, (start.at.0 as f32 + start.pointer.0, start.at.1 as f32 + start.pointer.1));
                // Its windows and the rest, if it's in the dock.
                let known = self.desk.as_ref().and_then(|d| d.dock.button(&id)).cloned();
                let app = known.unwrap_or_else(|| dock::Button { starts: format!("shell:AppsFolder\\{id}"), id, name, pic, ..Default::default() });
                self.choose_menu(app, hwnd, at);
            }
            _ if right => {}
            Some(Spot::Entry(i)) => self.start_open(i),
            Some(Spot::Power(what)) if what.asks() && !start.sure.go_ahead(what, Instant::now(), apps::double_click()) => {
                let _ = self.draw_start();
            }
            Some(Spot::Power(what)) => {
                self.close_start(true);
                what.go();
            }
            None => {}
        }
    }

    pub(crate) fn pinned_in_start(&self, id: &str) -> bool {
        self.pins().iter().any(|p| p.eq_ignore_ascii_case(id))
    }

    pub(crate) unsafe fn toggle_pin(&mut self, id: String) {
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
        let Some((want, name)) = self.start.as_ref().and_then(|s| s.entries.get(i)).map(|e| (e.want.clone(), e.name.clone())) else { return };
        match &want {
            Want::Answer(None) => return,
            // Start stays open for these two.
            Want::Deed(id, Deed::PinStart) => return self.toggle_pin(id.clone()),
            Want::Deed(id, Deed::PinDock) => {
                let on = !self.docked(id);
                return self.dock_pin(id, on); // the dock says when it's done
            }
            // Windows may do it without another word.
            Want::Deed(id, Deed::Verb(Verb::Uninstall)) if self.start.as_mut().is_some_and(|s| !s.unsure.go_ahead(id.clone(), Instant::now(), apps::double_click())) => {
                let _ = self.draw_start();
                return;
            }
            Want::Deed(_, deed) => {
                if let Some((_, jump, _)) = self.start.as_ref().and_then(|s| s.best.as_ref()) {
                    match deed {
                        Deed::Own(i) => jump.open(Pick::Line(*i)),
                        Deed::Verb(verb) => jump.open(Pick::Verb(*verb)),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        // An answer is for where you were.
        self.close_start(matches!(want, Want::Answer(_)));
        match want {
            Want::Answer(text) => {
                if text.is_some_and(|t| clip::copy_text(self.hwnd, &t)) {
                    self.show_note(Icon::Check, CAMERA_GREEN, format!("Copied {name}"), "Copied");
                }
            }
            Want::Extras => self.show_extras(),
            Want::Deed(..) => {}
            Want::App(id) => {
                apps::start(&id);
                self.dock_hop(&id);
            }
            Want::Page(page) => apps::show(&format!("ms-settings:{page}")),
            Want::File(path) => apps::show(&path),
        }
    }

    unsafe fn start_key(&mut self, key: VIRTUAL_KEY) {
        let Some(start) = self.start.as_mut().filter(|s| !s.pour.closing()) else { return };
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
            start.hurry();
        }
        start.aim();
        self.start_animation();
    }

    unsafe fn start_wheel(&mut self, delta: i32) {
        let Some(start) = &mut self.start else { return };
        let most = (start.long - (start.bottom() - TOP)).max(0.0);
        let to = (start.scroll.target - delta as f32 / 120.0 * CELL_H).clamp(0.0, most);
        start.scroll.set_target(to, MOVE);
        start.hurry();
        self.start_animation();
    }

    unsafe fn start_type(&mut self, c: char) {
        let Some(start) = self.start.as_mut().filter(|s| !s.pour.closing()) else { return };
        match c {
            '\u{8}' if start.typed.pop().is_some() => {}
            c if !c.is_control() && start.typed.chars().count() < 60 && !(c == ' ' && start.typed.is_empty()) => start.typed.push(c),
            _ => return,
        }
        start.note = None;
        self.choosing = None;
        start.files.look(&start.typed);
        self.fill_start(true);
        let _ = self.draw_start();
    }
}

/// What can be done with an app besides opening it.
fn deeds(id: &str, known: &jump::Found, in_start: bool, docked: bool) -> Vec<Entry> {
    let one = |deed, icon, name: &str| Entry { want: Want::Deed(id.to_string(), deed), name: name.to_string(), detail: String::new(), pic: None, icon: Some(icon), at: (0.0, 0.0, 0.0, 0.0) };
    let verb = |v: Verb| known.verbs.contains(&v).then(|| one(Deed::Verb(v), menu::verb_name(v).0, menu::verb_name(v).1));
    let mut out: Vec<Entry> = known.lines.iter().filter_map(|l| Some(Entry { pic: l.pic.clone(), icon: l.pic.is_none().then_some(Icon::ChevronRight), ..one(Deed::Own(l.at?), Icon::Clip, &l.name) })).take(OWN).collect();
    out.extend([Verb::Admin, Verb::Folder].into_iter().filter_map(verb));
    out.push(one(Deed::PinStart, if in_start { Icon::PinSolid } else { Icon::Pin }, if in_start { "Unpin from Start" } else { "Pin to Start" }));
    out.push(one(Deed::PinDock, if docked { Icon::PinSolid } else { Icon::Pin }, if docked { "Unpin from dock" } else { "Pin to dock" }));
    out.extend(verb(Verb::Uninstall));
    out
}

impl Start {
    /// Opened again while it was closing: it turns round where it is, as empty as a new one. It may have
    /// been Start and be a search now, or the other way.
    fn back(&mut self, search: bool, front: HWND) {
        self.pour.back();
        (self.search, self.front) = (search, front);
        self.typed.clear();
        (self.best, self.note, self.hover, self.pressed) = (None, None, None, None);
        (self.sure, self.unsure) = (Asked::default(), Asked::default());
        self.scroll = Spring::new(0.0);
        self.tall.set_target(if search { TOP + 34.0 } else { H }, MOVE);
    }

    /// Where the scrolling part ends.
    fn bottom(&self) -> f32 {
        if self.search { H - 8.0 } else { H - FOOT }
    }

    /// Pictures that aren't there yet: first those you're looking at.
    fn hurry(&self) {
        let (from, to) = (self.scroll.target, self.scroll.target + self.bottom() - TOP);
        let seen = self.entries.iter().filter(|e| e.pic.is_none() && e.at.1 < to && e.at.1 + e.at.3 > from);
        apps::sooner(seen.filter_map(|e| if let Want::App(id) = &e.want { Some(id.clone()) } else { None }).collect());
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
    /// On its way out.
    pub(crate) fn closing(&self) -> bool {
        self.pour.closing()
    }

    pub(crate) fn sheet_hwnd(&self) -> HWND {
        self.sheet.hwnd
    }

    pub(crate) unsafe fn left_for(&self, now: HWND) -> bool {
        !now.is_invalid() && now != self.sheet.hwnd && now != self.front && !missing::theirs(now)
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
                    if let Some(start) = &mut app.start {
                        start.glide.press(matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK));
                    }
                    app.start_animation();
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
                    // ...but not when its own menu opened, or Windows' Start is just closing: Windows
                    // then gives the keyboard to the window from before, and we take it back.
                    let menu = app.menu.as_ref().is_some_and(|m| m.kind == menu::Kind::Choose && !m.closing());
                    if !menu && app.theirs.is_none() && app.start.as_ref().is_some_and(|s| s.sheet.hwnd == hwnd) {
                        app.close_start(false);
                    }
                });
            }
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        LRESULT(0)
    }
}

impl crate::App {
    /// Nothing of ours has been open for a while: only what the closed notch, bar and dock need stays.
    pub(crate) unsafe fn rest_start(&mut self) {
        apps::leave();
        // The names stay, and the pictures it opens with; those the dock has too are only there once.
        let pins = self.pins();
        let dock = self.desk.as_ref().map(|d| &d.dock);
        if let Some(mut all) = self.desk.as_ref().and_then(|d| d.apps.lock().ok()) {
            let first = first_view(&all, &pins);
            for (i, app) in all.iter_mut().enumerate() {
                let theirs = || dock.and_then(|d| d.button(&app.id)?.pic.clone());
                app.pic = if first.contains(&i) { theirs().or(app.pic.take()) } else { None };
            }
        }
        self.pics.borrow_mut().retain(|(id, _), _| dock.is_some_and(|d| d.shows(*id)));
    }
}

#[cfg(test)]
#[path = "tests/start.rs"]
mod tests;
