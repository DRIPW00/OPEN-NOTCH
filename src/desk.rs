//! The redesigned desktop (Settings > General): the top bar here, its menus (menu.rs), the dock
//! (dock.rs, dock_view.rs), and Start with search (start.rs).
//!
//! The bar is no bar: two pieces shaped like the notch, in the screen's top corners, with the
//! wallpaper between them. They hold what Settings > Top bar says. The strip they hang in is ours,
//! so windows start below it; over a maximised window it takes on that window's colour, which
//! then seems to reach up around the notch.

use super::*;
use dock_view::DockView;
use menu::{Kind, WM_MENU};
use settings::BarItem;
use sheet::{Colours, Hiding, Sheet, Tone, STOPS};
use std::collections::HashMap;
use tray_host::TrayHost;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyboardLayout, GetKeyboardLayoutList};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABE_TOP, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, ABN_POSCHANGED, APPBARDATA};

/// As tall as the closed notch.
pub(crate) const BAR_H: f32 = 32.0;
const WM_APPBAR: u32 = WM_APP + 40;
/// A window that opens or comes back takes this long to slide into place...
const ARRIVE: Duration = Duration::from_millis(200);
/// ...and one that was there all along only to be drawn in front.
const DRAWN: Duration = Duration::from_millis(50);
/// After a window opens, goes or comes to the front, look at the strips' edges this often, this long.
const WATCH_MS: u32 = 45;
const WATCH: Duration = Duration::from_millis(1300);
/// Colours that never stay the same (a video at the edge) are taken as they are after this many looks.
const RESTLESS: u8 = 6;
/// A window that was minimised is left in front if there's no other: go to the desktop then.
const GONE: Duration = Duration::from_millis(140);
/// Look at the maximised window's colour at most this often.
const TONE_EVERY: Duration = Duration::from_millis(900);
/// A piece growing or shrinking with what's in it.
const FLOW: spring::SpringConfig = spring::MOVE;
/// Between a piece's end and what's in it.
const END: f32 = 12.0;

thread_local! {
    /// Sent when Explorer restarts: it has forgotten our strip of the screen.
    static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// The bar's window, the dock's and the strip's behind it, to keep on top.
    pub(crate) static WINDOWS: std::cell::Cell<[isize; 4]> = const { std::cell::Cell::new([0; 4]) };
    /// The window being minimised: it's as good as gone, though Windows still counts it.
    static LEAVING: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

/// What the bar shows; it's drawn again only when this changes.
#[derive(Clone, PartialEq, Default)]
struct Shown {
    items: Vec<BarItem>,
    app: String,
    lang: Option<String>,
    clock: String,
    battery: Option<(u8, bool)>,
    /// A notification you haven't seen.
    news: bool,
}

pub(crate) struct Desk {
    pub(crate) sheet: Sheet,
    /// The strip it's in, with `tone` on it: below it, as the dock's is, or it would hide what its
    /// pieces are made of. It takes the clicks beside them.
    strip: Sheet,
    shown: Option<Shown>,
    pub(crate) hits: Vec<(f32, f32, BarItem)>,
    hover: Option<BarItem>,
    /// Each item's highlight, by its number.
    glow: [Spring; settings::BAR_ITEMS.len() + 1],
    /// The one that's pressed gives.
    pressed: Option<BarItem>,
    press: Spring,
    /// How far the left and right piece reach in, px.
    reach: [Spring; 2],
    /// The name of the app you were in, on its way out; how far that is, to 100.
    name_was: String,
    name: Spring,
    /// The tray's arrow, turned over while its menu is open; the bell's dot; how long ago the
    /// bell started to ring, s; and how much longer the clock's digits may be rolling.
    arrow: Spring,
    dot: Spring,
    ring: Option<f32>,
    rolling: f32,
    /// The strip's colour.
    pub(crate) tone: Tone,
    tracking: bool,
    /// The maximised window the strips are next to, when its colours can be taken, and whether
    /// they have been.
    below: isize,
    ready: Instant,
    taken: bool,
    /// Until when the edges are watched, what the last look saw there, and how many there were.
    watch: Instant,
    saw: [Option<Colours>; 2],
    /// ...and what its two edges looked like.
    edges: [Seen; 2],
    looks: u8,
    /// The maximised windows there were, and the colours of those seen before (top, bottom):
    /// theirs show at once when they come back.
    there: Vec<isize>,
    known: HashMap<isize, [Colours; 2]>,
    /// Since when a minimised window has been in front.
    gone: Option<Instant>,
    /// Settings > Top bar > Hide automatically.
    pub(crate) hiding: Hiding,
    /// All of it as it's out, and what can be clicked on it: there while it comes or goes.
    slid: Option<(sheet::Kept, Vec<(f32, f32, BarItem)>)>,
    /// Our strip of the screen is taken.
    strip_taken: bool,

    /// The window in front and its app's name.
    pub(crate) front: (isize, String),
    pub(crate) dock: DockView,
    pub(crate) tray: TrayHost,
    pub(crate) apps: apps::Apps,
    /// Windows' own Start, kept out of sight.
    pub(crate) theirs: winstart::Theirs,
    /// Windows' taskbar, to know when Explorer has made a new one.
    taskbar: Option<isize>,
}

impl Drop for Desk {
    fn drop(&mut self) {
        // SAFETY: our own strip of the screen, given back once.
        unsafe {
            WINDOWS.with(|h| h.set([0; 4]));
            self.tray.aside(|| SHAppBarMessage(ABM_REMOVE, &mut strip(self.sheet.hwnd)));
            dock::widen(false);
            dock::stand(0);
        }
    }
}

impl Desk {
    /// Whatever is maximised, take its colours anew.
    pub(crate) fn look_again(&mut self) {
        self.below = -1;
    }
}

/// The bell rings this long, and the clock's digits are done rolling after this.
const RING_S: f32 = 1.5;
const ROLL_S: f32 = 0.9;

/// How far a ringing bell has swung, degrees, `t` seconds in: less each time.
fn swing(t: f32) -> f32 {
    24.0 * (t * 15.0).sin() * (-2.6 * t).exp() * (1.0 - t / RING_S).max(0.0)
}

/// What follows is drawn this much lower, px. Returns the transform to put back.
pub(crate) unsafe fn shifted(t: &ID2D1RenderTarget, dy: f32) -> Matrix3x2 {
    let mut was = Matrix3x2::identity();
    t.GetTransform(&mut was);
    t.SetTransform(&(Matrix3x2::translation(0.0, dy) * was));
    was
}

fn strip(hwnd: HWND) -> APPBARDATA {
    APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: hwnd, uCallbackMessage: WM_APPBAR, uEdge: ABE_TOP, ..Default::default() }
}

/// The keyboard layout a window types with.
pub(crate) unsafe fn layout_of(front: HWND) -> isize {
    GetKeyboardLayout(GetWindowThreadProcessId(front, None)).0 as isize
}

/// The keyboard language of the window in front ("EN"), if there's more than one to choose.
unsafe fn language(front: HWND) -> Option<String> {
    if GetKeyboardLayoutList(None) < 2 {
        return None;
    }
    let id = layout_of(front) as u32 & 0xFFFF;
    let mut buffer = [0u16; 16];
    let n = windows::Win32::Globalization::GetLocaleInfoW(id, windows::Win32::Globalization::LOCALE_SISO639LANGNAME, Some(&mut buffer));
    (n > 1).then(|| String::from_utf16_lossy(&buffer[..n as usize - 1]).to_uppercase())
}

/// "Thu 24 Dec  14:05"
fn date_and_time(c: &sysinfo::Clock) -> String {
    let short = |s: &str| s.chars().take(3).collect::<String>();
    let marker = if c.marker.is_empty() { String::new() } else { format!(" {}", c.marker) };
    format!("{} {} {}  {}{marker}", short(&c.weekday), c.day, short(&c.month), c.short)
}

/// A window is being minimised, or came back or to the front.
pub(crate) fn note_minimised(window: HWND, going: bool) {
    let window = window.0 as isize;
    LEAVING.with(|l| {
        if going {
            l.set(window);
        } else if l.get() == window {
            l.set(0);
        }
    });
}

/// How long until a window that just became the maximised one is in its place. The strips must not
/// be there before it.
fn arrival(was_there: bool, slides: bool) -> Duration {
    if was_there || !slides { DRAWN } else { ARRIVE }
}

/// Do windows slide as they open and close, or has that been switched off in Windows?
unsafe fn windows_slide() -> bool {
    let mut info = ANIMATIONINFO { cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 1 };
    let _ = SystemParametersInfoW(SPI_GETANIMATION, info.cbSize, Some((&mut info as *mut ANIMATIONINFO).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    info.iMinAnimate != 0
}

/// The colour there's most of among these pixels: much the same ones count as one, and it's the
/// middle of those. `was`: the one before, which stays unless another has clearly more.
fn main_colour(px: &[u32], was: Option<[f32; 3]>) -> Option<[f32; 3]> {
    /// Cells this wide, of 256 a channel; a cell and those right beside it are one colour.
    const CELL: i32 = 16;
    const CLEARLY: f32 = 1.25;
    let cell = |c: [i32; 3]| c.map(|v| v / CELL);
    let mut cells: HashMap<[i32; 3], (u32, [u64; 3])> = HashMap::new();
    for p in px {
        let c = [16, 8, 0].map(|shift| (p >> shift & 0xFF) as i32);
        let e = cells.entry(cell(c)).or_default();
        e.0 += 1;
        (0..3).for_each(|i| e.1[i] += c[i] as u64);
    }
    let around = |at: [i32; 3]| {
        let near = cells.iter().filter(|(c, _)| (0..3).all(|i| (c[i] - at[i]).abs() <= 1));
        near.fold((0u32, [0u64; 3]), |a, (_, b)| (a.0 + b.0, std::array::from_fn(|i| a.1[i] + b.1[i])))
    };
    // The same for the same pixels: a map has no order of its own.
    let best = cells.keys().map(|c| (around(*c).0, cells[c].0, *c)).max()?;
    let before = was.map(|w| cell(w.map(|v| (v * 255.0) as i32))).map(around).filter(|b| b.0 as f32 * CLEARLY >= best.0 as f32);
    let (n, sum) = before.unwrap_or_else(|| around(best.2));
    // Two looks have to agree (`follow_windows`), and a caret blinks.
    Some(sum.map(|v| ((v as f32 / n.max(1) as f32 / 4.0).round() * 4.0 / 255.0).min(1.0)))
}

/// The maximised windows on that screen, the front-most first, whatever smaller ones are over them;
/// and whether there's any window on it at all, or only the desktop.
unsafe fn windows_on(screen: HMONITOR) -> (Vec<isize>, bool) {
    let leaving = LEAVING.with(|l| l.get());
    let (mut found, mut any) = (Vec::new(), false);
    let mut next = GetTopWindow(None).ok();
    while let Some(h) = next.filter(|h| !h.is_invalid()) {
        let zoomed = IsZoomed(h).as_bool();
        if h.0 as isize != leaving && (zoomed || !any && is_app(h)) && IsWindowVisible(h).as_bool() && MonitorFromWindow(h, MONITOR_DEFAULTTONULL) == screen {
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&mut cloaked as *mut u32).cast(), 4);
            if cloaked == 0 {
                any = true;
                if zoomed {
                    found.push(h.0 as isize);
                }
            }
        }
        next = GetWindow(h, GW_HWNDNEXT).ok();
    }
    (found, any)
}

/// A window you'd call open: one with a title that Alt+Tab shows, not minimised, nor the desktop.
unsafe fn is_app(h: HWND) -> bool {
    let style = WINDOW_EX_STYLE(GetWindowLongPtrW(h, GWL_EXSTYLE) as u32);
    let owned = GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid());
    let listed = style.contains(WS_EX_APPWINDOW) || !owned && !style.contains(WS_EX_TOOLWINDOW);
    listed && !IsIconic(h).as_bool() && h != GetShellWindow() && GetWindowTextLengthW(h) > 0
}

fn colour(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|shift| ((c >> shift) & 0xFF) as f32 / 255.0)
}

/// The middle colour of each part of a window's edge, as far as it could be seen, and what came of it.
type Seen = ([Option<[f32; 3]>; STOPS], Colours);
const UNSEEN: Seen = ([None; STOPS], [[0.0; 3]; STOPS]);

/// The colours of `window` along line `y` of the screen, for the strip `bar` next to it. `was`: what the
/// strip has now; `seen`: the last look at this window's edge.
unsafe fn colours_along(window: HWND, bar: RECT, y: i32, was: &Colours, seen: &mut Seen) -> Option<Colours> {
    let w = bar.right - bar.left;
    let line = part_of_screen(bar.left, y, w, 1)?;
    let part = w as usize / STOPS;
    // The notch, a menu or another window may be over some of it.
    let clear = |x: i32| GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) == window;
    let shown: [bool; STOPS] = std::array::from_fn(|i| {
        let x = bar.left + (i * part) as i32;
        clear(x + 1) && clear(x + part as i32 / 2) && clear(x + part as i32 - 2)
    });
    chosen(&line, &shown, was, seen)
}

/// Shades of one colour as they run along the edge, or the main one if there are several. None: too much
/// is over it to tell.
fn chosen(line: &[u32], shown: &[bool; STOPS], was: &Colours, seen: &mut Seen) -> Option<Colours> {
    let part = line.len() / STOPS;
    let parts: [Option<[f32; 3]>; STOPS] = std::array::from_fn(|i| {
        let px = &line[i * part..(i + 1) * part];
        shown[i].then(|| std::array::from_fn(|c| sheet::median(px.iter().map(|p| colour(*p)[c]).collect())))
    });
    // What can be seen of it is as it was: that something covers the rest is no reason for another colour.
    let same = |a: &[f32; 3], b: &[f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 0.02);
    let as_it_was = parts.iter().zip(&seen.0).all(|(now, was)| now.as_ref().is_none_or(|now| was.as_ref().is_some_and(|was| same(now, was))));
    if as_it_was && shown.contains(&true) {
        return Some(seen.1);
    }
    let found = sheet::smooth(&parts).or_else(|| {
        let clear: Vec<u32> = (0..STOPS).filter(|i| shown[*i]).flat_map(|i| line[i * part..(i + 1) * part].iter().copied()).collect();
        (clear.len() * 4 > line.len()).then(|| main_colour(&clear, Some(was[STOPS / 2]))).flatten().map(|c| [c; STOPS])
    });
    if let Some(found) = found {
        seen.0.iter_mut().zip(parts).for_each(|(k, now)| *k = now.or(*k));
        seen.1 = found;
    }
    found
}

/// A part of what's on the screen.
pub(crate) unsafe fn part_of_screen(x: i32, y: i32, w: i32, h: i32) -> Option<Vec<u32>> {
    let (screen, dc) = (GetDC(None), CreateCompatibleDC(None));
    let info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    let mut bits = std::ptr::null_mut();
    let mut part = None;
    if let Ok(bitmap) = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0) {
        let old = SelectObject(dc, bitmap.into());
        if BitBlt(dc, 0, 0, w, h, Some(screen), x, y, SRCCOPY).is_ok() {
            let _ = GdiFlush();
            // SAFETY: the bitmap made above, this large.
            part = Some(std::slice::from_raw_parts(bits as *const u32, (w * h) as usize).to_vec());
        }
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
    }
    let _ = DeleteDC(dc);
    ReleaseDC(None, screen);
    part
}

impl App {
    /// Switch the redesigned desktop on or off to match the setting.
    pub(crate) unsafe fn update_desk(&mut self) {
        if self.prefs.redesigned == self.desk.is_some() {
            return;
        }
        (self.menu, self.menu_was) = (None, None);
        self.start = None;
        if self.desk.is_some() {
            self.mind_hiding(false);
        }
        apps::leave(); // it fills the list of the desk that goes
        self.desk = if self.prefs.redesigned { self.new_desk().ok() } else { None };
        self.update_key_catcher();
        self.update_tiles();
        if self.desk.is_some() {
            dock::stand_in(self.prefs.has(Part::Dock));
            self.place_bar(true);
            self.update_hiding();
            self.mind_hiding(self.prefs.has(Part::Dock));
        }
        if let Some(desk) = &self.desk {
            // Not before the strip is ours: taking it needs the tray window out of the way, and
            // an app that answers in that moment would be missed.
            desk.tray.ask();
            apps::load(&desk.apps, self.show(), false, desk.sheet.hwnd, WM_MENU);
        }
        self.position_window();
        self.covered = !self.covered; // look again: maximised apps count differently now
        self.check_covered();
        self.redraw();
    }

    unsafe fn new_desk(&self) -> Result<Desk> {
        let sheet = Sheet::new(w!("OpenNotchBar"), bar_proc, WS_EX_NOACTIVATE)?;
        let below = Sheet::new(w!("OpenNotchBarStrip"), dock_view::strip_proc, WS_EX_NOACTIVATE)?;
        TASKBAR_CREATED.with(|m| m.set(RegisterWindowMessageW(w!("TaskbarCreated"))));
        let dock = DockView::new(sheet.hwnd, self.prefs.dock.clone())?;
        WINDOWS.with(|w| w.set([sheet.hwnd, below.hwnd, dock.sheet.hwnd, dock.strip.hwnd].map(|h| h.0 as isize)));
        Ok(Desk {
            shown: None,
            hits: Vec::new(),
            hover: None,
            glow: std::array::from_fn(|_| Spring::new(0.0)),
            pressed: None,
            press: Spring::new(0.0),
            reach: std::array::from_fn(|_| Spring::new(0.0)),
            name_was: String::new(),
            name: Spring::new(100.0),
            arrow: Spring::new(0.0),
            dot: Spring::new(0.0),
            ring: None,
            rolling: 0.0,
            tone: Tone::new(),
            tracking: false,
            below: 0,
            ready: Instant::now(),
            taken: false,
            watch: Instant::now(),
            saw: [None; 2],
            edges: [UNSEEN; 2],
            looks: 0,
            there: Vec::new(),
            known: HashMap::new(),
            gone: None,
            hiding: Hiding::coming(),
            slid: None,
            strip_taken: false,

            front: (0, String::new()),
            dock,
            tray: TrayHost::start(sheet.hwnd, WM_MENU),
            apps: apps::Apps::default(),
            theirs: winstart::Theirs::start(HWND(window::NOTCH_HWND.with(|h| h.get()) as *mut _)),
            taskbar: dock::taskbar().map(|h| h.0 as isize),
            sheet,
            strip: below,
        })
    }

    /// Take the strip along the top of the notch's screen. `fresh`: ask Windows for it anew.
    pub(crate) unsafe fn place_bar(&mut self, fresh: bool) {
        let Some(desk) = &mut self.desk else { return };
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY), &mut info);
        let m = info.rcMonitor;
        let h = (BAR_H * self.dpi_scale).round() as i32;
        let mut data = strip(desk.sheet.hwnd);
        // A bar that hides leaves the whole screen to the windows.
        let keep = !self.prefs.no_bar();
        desk.tray.aside(|| {
            if !keep {
                if desk.strip_taken {
                    SHAppBarMessage(ABM_REMOVE, &mut data);
                }
                return;
            }
            if fresh || !desk.strip_taken {
                SHAppBarMessage(ABM_NEW, &mut data);
            }
            data.rc = RECT { bottom: m.top + h, ..m };
            SHAppBarMessage(ABM_QUERYPOS, &mut data);
            data.rc = RECT { bottom: m.top + h, ..m }; // ours is the very top, whatever else is there
            SHAppBarMessage(ABM_SETPOS, &mut data);
        });
        desk.strip_taken = keep;
        for part in [&mut desk.sheet, &mut desk.strip] {
            if part.fit((m.right - m.left, h)).is_err() {
                return;
            }
            let _ = SetWindowPos(part.hwnd, None, m.left, m.top, part.size.0, h, SWP_NOACTIVATE | SWP_NOZORDER);
        }
        desk.shown = None;
        desk.dock.look();
        let _ = self.draw_bar_strip();
        self.refresh_bar();
        self.show_bar(!self.covered_whole());
    }

    /// There's a newer version, and you want to hear of it.
    pub(crate) fn update_waits(&self) -> bool {
        self.prefs.has(Part::Updates) && update::found()
    }

    /// Something new behind an icon; `k`: how far it has popped up.
    pub(crate) unsafe fn draw_dot(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, (x, y): (f32, f32), k: f32) {
        if k > 0.02 {
            let r = 3.2 * k * self.dpi_scale;
            self.brush.SetColor(&self.accent_now());
            self.brush.SetOpacity(1.0);
            t.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: r, radiusY: r }, brush);
        }
    }

    /// Windows' "Automatically hide the taskbar" gives way to our dock, which hides instead, and is
    /// put back when that goes. `dock`: it's there.
    pub(crate) unsafe fn mind_hiding(&mut self, dock: bool) {
        let (was, Some(desk)) = (self.prefs.their_hiding, &self.desk) else { return };
        if dock && was != dock::Hides::On && !dock::tucked() {
            return; // nothing to ask for: each time apps' icons may go past us
        }
        let (switch, now) = dock::mind(dock, dock && desk.tray.aside(|| dock::hides_itself()), was);
        if let Some(on) = switch {
            desk.tray.aside(|| dock::set_hides(on));
        }
        if now == was {
            return;
        }
        self.prefs.their_hiding = now;
        self.prefs.dock_hides |= was == dock::Hides::Off && now == dock::Hides::Held;
        self.prefs.save();
        if dock {
            self.update_hiding();
            self.prefs_changed();
        }
    }

    /// Match the taskbar and the bar to whether they hide.
    pub(crate) unsafe fn update_hiding(&mut self) {
        let Some(desk) = &mut self.desk else { return };
        let hide = self.prefs.dock_hides && self.prefs.has(Part::Dock);
        desk.dock.hides = hide;
        desk.known.clear(); // windows end elsewhere now
        desk.look_again();
        self.place_bar(false);
        dock::widen(hide);
        if let Some(desk) = &mut self.desk {
            for (hiding, hides) in [(&mut desk.hiding, self.prefs.bar_hides), (&mut desk.dock.hiding, hide)] {
                if !hides && hiding.hidden() {
                    hiding.slide(true);
                }
            }
        }
        self.watch_edges();
        self.set_bar_mode(self.covered && !self.hovered);
        self.covered = !self.covered;
        self.check_covered();
        self.start_animation();
    }

    /// The bar, the dock or Start was switched on or off. Without the dock Windows' own taskbar is
    /// there again, and without Start its Windows key.
    pub(crate) unsafe fn update_parts(&mut self) {
        dock::stand_in(self.prefs.has(Part::Dock));
        if self.desk.is_none() {
            return;
        }
        self.mind_hiding(self.prefs.has(Part::Dock));
        self.close_menu(false);
        self.close_start(false);
        self.update_key_catcher();
        self.update_hiding();
        if let Some(desk) = &mut self.desk {
            desk.shown = None;
            desk.dock.look();
        }
        self.dock_changed(); // its Start button goes with Start
        self.position_window();
        self.check_covered(); // on the dock the notch isn't a thin bar
        self.refresh_bar();
        self.redraw();
    }

    /// Hidden behind full-screen apps, like the notch.
    pub(crate) unsafe fn show_bar(&mut self, on: bool) {
        if !on {
            self.close_menu(false);
            self.close_start(false);
            self.peek.want(None);
        }
        if let Some(desk) = &self.desk {
            for (sheet, part) in [(&desk.sheet, Part::Bar), (&desk.strip, Part::Bar), (&desk.dock.strip, Part::Dock), (&desk.dock.sheet, Part::Dock)] {
                glass::show_window(sheet.hwnd, if on && self.prefs.has(part) { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
            if on {
                stay_on_top(self.hwnd);
            }
        }
    }

    /// Something happened to the windows: keep an eye on them until they're in place.
    pub(crate) unsafe fn watch_windows(&mut self) {
        if let Some(desk) = &mut self.desk {
            desk.watch = Instant::now() + WATCH;
            SetTimer(Some(self.hwnd), STRIP_TIMER, WATCH_MS, None);
        }
    }

    /// One look of that watch.
    pub(crate) unsafe fn watch_tick(&mut self) {
        if self.fullscreen || self.desk.as_ref().is_none_or(|d| Instant::now() >= d.watch) {
            let _ = KillTimer(Some(self.hwnd), STRIP_TIMER);
        }
        if !self.fullscreen && self.follow_windows() {
            self.start_animation();
        }
    }

    /// The window in front was minimised, and Windows has nothing to put in its place: go to the
    /// desktop, or the keyboard and our strips stay with something that can't be seen.
    unsafe fn leave_minimised(&mut self, front: HWND) -> bool {
        let minimised = !front.is_invalid() && IsIconic(front).as_bool();
        let Some(desk) = &mut self.desk else { return false };
        if !minimised {
            desk.gone = None;
            return false;
        }
        let since = *desk.gone.get_or_insert_with(Instant::now);
        if since.elapsed() < GONE {
            // Windows may still be about to choose the next window itself.
            SetTimer(Some(self.hwnd), LANG_TIMER, GONE.as_millis() as u32 + 15, None);
            return true;
        }
        desk.gone = None;
        dock_view::switch_to(dock::top_window().unwrap_or_else(|| GetShellWindow()));
        true
    }

    /// The strips: clear, or the colours of the maximised window next to them. True while they
    /// change.
    unsafe fn follow_windows(&mut self) -> bool {
        let (all, any) = windows_on(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY));
        // Nor is there over a full-screen app: that shows between them.
        let over = self.over_full.is_some();
        let dark = self.wall.is_some() || self.overview.is_some(); // Alt+Tab's wall or the overview is over the windows: those aren't their colours
        let (bar_hides, dock_hides) = (self.prefs.no_bar() || over, self.prefs.no_dock() || over);
        let Some(desk) = &mut self.desk else { return false };
        // The bar and the dock come out over an empty desktop, and go again when something opens.
        let came = std::mem::replace(&mut desk.dock.alone, !any) == any && (bar_hides || dock_hides);
        // Behind something that hides there is no strip to fill, nor one to leave behind.
        let plain = !self.prefs.has(Part::Strips);
        let (bar_hides, dock_hides) = (bar_hides || plain, dock_hides || plain);
        if bar_hides {
            desk.tone.clear();
        }
        if dock_hides {
            desk.dock.tone.clear();
        }
        let mut fill = |top: Option<Colours>, bottom: Option<Colours>| {
            desk.tone.follow(top.filter(|_| !bar_hides));
            desk.dock.tone.follow(bottom.filter(|_| !dock_hides));
        };
        let below = all.first().copied().unwrap_or(0);
        let now = Instant::now();
        if below != desk.below {
            let was_there = desk.there.contains(&below);
            (desk.below, desk.taken, desk.saw, desk.looks) = (below, false, [None; 2], 0);
            desk.edges = [UNSEEN; 2];
            desk.ready = now + arrival(was_there, windows_slide());
            if below == 0 {
                fill(None, None);
            } else if let Some([top, bottom]) = desk.known.get(&below).filter(|_| was_there) {
                fill(Some(*top), Some(*bottom)); // as it was: checked again when it's in place
            }
            self.watch_windows();
            let Some(desk) = &mut self.desk else { return false };
            desk.there = all;
            return came || !desk.tone.is_settled() || !desk.dock.tone.is_settled();
        }
        desk.there = all;
        let due = !desk.taken || now < desk.watch || desk.tone.due(!bar_hides, TONE_EVERY) || desk.dock.tone.due(!dock_hides, TONE_EVERY);
        if below != 0 && now >= desk.ready && due && !dark {
            let mut bar = RECT::default();
            let _ = GetWindowRect(desk.sheet.hwnd, &mut bar);
            let (window, dock) = (HWND(below as *mut _), desk.dock.bar);
            // With too much over it to tell, what it was stays.
            let [above, under] = &mut desk.edges;
            let sees = [colours_along(window, bar, bar.bottom + 2, desk.tone.colours(), above), colours_along(window, dock, dock.top - 3, desk.dock.tone.colours(), under)];
            if desk.looks == 0 {
                // It has landed: as it was when last seen, until these looks say otherwise.
                if let Some([top, bottom]) = desk.known.get(&below) {
                    desk.tone.follow((!bar_hides).then_some(*top));
                    desk.dock.tone.follow((!dock_hides).then_some(*bottom));
                }
            }
            desk.looks = desk.looks.saturating_add(1);
            // While windows slide about, what's at the edge may belong to another: two looks in a
            // row have to agree. Only that is remembered.
            let sure = |i: usize| sees[i].filter(|c| desk.taken && now >= desk.watch || desk.saw[i] == Some(*c) || desk.looks > RESTLESS);
            let [top, bottom] = [sure(0), sure(1)];
            desk.saw = sees;
            if top.is_some() || bottom.is_some() {
                let was = [*desk.tone.colours(), *desk.dock.tone.colours()];
                if let Some(top) = top.filter(|_| !bar_hides) {
                    desk.tone.follow(Some(top));
                }
                if let Some(bottom) = bottom.filter(|_| !dock_hides) {
                    desk.dock.tone.follow(Some(bottom));
                }
                if let (Some(top), Some(bottom)) = (top, bottom) {
                    desk.taken = true;
                    if desk.known.len() > 40 {
                        desk.known.clear();
                    }
                    desk.known.insert(below, [top, bottom]);
                } else if desk.looks > RESTLESS {
                    desk.taken = true; // one of them can't be seen: the other will do
                    desk.known.insert(below, [top.unwrap_or(was[0]), bottom.unwrap_or(was[1])]);
                }
            }
            (desk.tone.seen, desk.dock.tone.seen) = (Some(now), Some(now));
        }
        came || !desk.tone.is_settled() || !desk.dock.tone.is_settled()
    }

    /// Something the bar shows may have changed: draw it again if so.
    pub(crate) unsafe fn refresh_bar(&mut self) {
        if self.desk.is_none() || self.fullscreen {
            return;
        }
        if self.follow_windows() {
            self.start_animation();
        }
        let front = self.front_window();
        if self.leave_minimised(front) {
            return;
        }
        self.update_notes();
        let mut items = self.prefs.bar.clone();
        if !self.prefs.has(Part::Start) {
            items.retain(|i| !matches!(i, BarItem::Start | BarItem::Search));
        }
        let clock = if items.contains(&BarItem::Clock) { date_and_time(&self.clock) } else { String::new() };
        let battery = self.battery.map(|b| (b.percent, b.charging));
        let Some(desk) = &mut self.desk else { return };
        let mut other = false;
        match desk.dock.in_menu(front, self.prefs.has(Part::Dock) && !missing::busy()) {
            Some(true) => {
                let was = HWND(desk.front.0 as *mut _);
                let there = IsWindowVisible(was).as_bool() && !IsIconic(was).as_bool();
                // With no window left it's the desktop's turn.
                dock_view::switch_to(if there { was } else { dock::top_window().unwrap_or_else(|| GetShellWindow()) });
                return;
            }
            Some(false) => return, // you're still in the app you were in
            None => {}
        }
        // After one of its menus the taskbar itself is in front: that's no app.
        if desk.front.0 != front.0 as isize && !front.is_invalid() && !missing::theirs(front) && !winstart::is(front) && !switcher::is(front) {
            let mut pid = 0;
            GetWindowThreadProcessId(front, Some(&mut pid));
            if pid != std::process::id() {
                let mut name = privacy::name_of(pid);
                if front == GetShellWindow() {
                    name = "Desktop".into();
                } else if name.starts_with("Application Frame") {
                    // A Store app's frame: the window's title is the app's name.
                    let mut title = [0u16; 80];
                    let n = GetWindowTextW(front, &mut title).max(0) as usize;
                    name = String::from_utf16_lossy(&title[..n]);
                }
                desk.front = (front.0 as isize, name);
                desk.dock.look();
                other = true;
            } else if desk.shown.as_ref().is_some_and(|s| s.items == items) {
                return; // our own menu: keep naming the app you were in
            }
        }
        if other {
            desk.dock.front = desk.front.0;
        }
        // The dock's name for it is Windows' own; a program's file may say something else.
        if let Some(name) = desk.dock.dock.name_of(desk.front.0) {
            desk.front.1 = name;
        }
        let bell = items.contains(&BarItem::Bell) && self.prefs.has(Part::Bar);
        let shown = Shown { news: bell && self.notes.newest() > self.notes_seen, app: desk.front.1.clone(), lang: if items.contains(&BarItem::Lang) { language(front) } else { None }, clock, battery, items };
        let changed = desk.shown.as_ref() != Some(&shown);
        if changed {
            if let Some(was) = desk.shown.replace(shown.clone()) {
                if was.app != shown.app {
                    desk.name_was = was.app;
                    desk.name = Spring::new(0.0);
                    desk.name.set_target(100.0, spring::MOVE);
                }
                if was.clock != shown.clock {
                    desk.rolling = ROLL_S;
                }
                if shown.news && !was.news {
                    desk.ring = Some(0.0);
                }
            }
            desk.dot.set_target(if shown.news { 100.0 } else { 0.0 }, if shown.news { spring::APPEAR } else { spring::VANISH });
            let _ = self.draw_bar();
        }
        if changed {
            self.start_animation();
        }
        if other {
            let _ = self.draw_dock();
        }
    }

    /// Step the highlights, the pieces' ends and the strip's colour. True while any is moving.
    pub(crate) unsafe fn step_bar(&mut self, dt: f32) -> bool {
        let Some(desk) = &mut self.desk else { return false };
        let open = self.menu.as_ref().is_some_and(|m| m.kind == Kind::Tray && !m.closing());
        let all = |d: &Desk| d.glow.iter().chain(&d.reach).chain([&d.press, &d.name, &d.arrow, &d.dot]).all(Spring::is_settled) && d.ring.is_none() && d.rolling <= 0.0;
        desk.arrow.set_target(if open { 100.0 } else { 0.0 }, spring::MOVE);
        let hiding = desk.hiding.step(dt);
        if self.over_full == Some(false) && desk.hiding.gone() {
            self.end_over();
            return false;
        }
        let Some(desk) = &mut self.desk else { return false };
        let fading = desk.tone.step(dt);
        if fading {
            let _ = self.draw_bar_strip();
        }
        let Some(desk) = &mut self.desk else { return false };
        if !fading {
            desk.strip.rest();
        }
        if all(desk) && !hiding {
            desk.slid = None;
            desk.sheet.rest();
            return fading;
        }
        if all(desk) {
            // It only comes or goes: it's drawn once, and the same is laid on higher or lower.
            if self.desk.as_ref().is_some_and(|d| d.slid.is_none()) {
                let _ = self.draw_bar_as(true);
            }
            if let Some(desk) = &mut self.desk {
                if let Some((kept, hits)) = &desk.slid {
                    let up = (desk.hiding.away() * (desk.sheet.size.1 as f32 + 2.0)).round() as i32;
                    let _ = desk.sheet.slide(kept, up);
                    desk.hits = if desk.hiding.hidden() { Vec::new() } else { hits.clone() };
                    return true;
                }
            }
        }
        let Some(desk) = &mut self.desk else { return false };
        desk.glow.iter_mut().chain(&mut desk.reach).chain([&mut desk.press, &mut desk.name, &mut desk.arrow, &mut desk.dot]).for_each(|g| g.step(dt));
        desk.ring = desk.ring.map(|t| t + dt).filter(|t| *t < RING_S);
        desk.rolling -= dt;
        let moving = !all(desk) || hiding;
        let _ = self.draw_bar();
        if let Some(desk) = self.desk.as_ref().filter(|_| !moving) {
            desk.sheet.rest();
        }
        moving || fading
    }

    unsafe fn draw_bar_strip(&self) -> Result<()> {
        let Some(desk) = &self.desk else { return Ok(()) };
        self.on_sheet(&desk.strip, |t, brush| self.draw_tone(t, brush, &desk.tone, desk.strip.size))?;
        desk.strip.show(None, 1.0)
    }

    /// Draw both anew, as they are.
    pub(crate) unsafe fn redraw_desk(&mut self) {
        let _ = self.draw_bar();
        let _ = self.draw_dock();
    }

    unsafe fn draw_bar(&mut self) -> Result<()> {
        self.draw_bar_as(false)
    }

    /// `whole`: as it is once it's all there, wherever it is now, and not shown.
    unsafe fn draw_bar_as(&mut self, whole: bool) -> Result<()> {
        let Some(mut desk) = self.desk.take() else { return Ok(()) };
        let drawn = self.paint_bar(&mut desk, whole);
        self.desk = Some(desk);
        drawn
    }

    unsafe fn paint_bar(&self, desk: &mut Desk, whole: bool) -> Result<()> {
        desk.slid = None;
        let Some(shown) = desk.shown.clone() else { return Ok(()) };
        let (w, h) = (desk.sheet.size.0 as f32, desk.sheet.size.1 as f32);
        let s = self.dpi_scale;
        let fonts = &self.gfx.fonts;
        let has = |i: BarItem| shown.items.contains(&i);
        let glow = |i: BarItem| (desk.glow[i as usize].value / 100.0).clamp(0.0, 1.0);
        // The left piece from its corner: (item, width). Then the right one, from its own.
        let measure = |text: &str, font| self.gfx.measure(text, font) / s;
        let button = 30.0;
        let mut left = Vec::new();
        if has(BarItem::Start) {
            left.push((BarItem::Start, button));
        }
        if has(BarItem::App) && !shown.app.is_empty() {
            left.push((BarItem::App, measure(&shown.app, &fonts.pill).min(w / 2.0 / s - 270.0).max(0.0) + 14.0));
        }
        let mut right = Vec::new();
        if has(BarItem::Power) {
            right.push((BarItem::Power, button));
        }
        right.push((BarItem::Settings, button));
        if has(BarItem::Clock) {
            right.push((BarItem::Clock, measure(&shown.clock, &fonts.pill) + 16.0));
        }
        let charge = shown.battery.map(|(percent, _)| format!("{percent}%"));
        if let Some(charge) = charge.as_ref().filter(|_| has(BarItem::Battery)) {
            right.push((BarItem::Battery, measure(charge, &fonts.pill) + 30.0));
        }
        if let Some(lang) = &shown.lang {
            right.push((BarItem::Lang, measure(lang, &fonts.ring_value) + 16.0));
        }
        if has(BarItem::Search) {
            right.push((BarItem::Search, button));
        }
        if has(BarItem::Bell) {
            right.push((BarItem::Bell, button));
        }
        if has(BarItem::Tray) {
            right.push((BarItem::Tray, button));
        }
        let first = desk.reach[0].value == 0.0 && desk.reach[1].value == 0.0;
        for (reach, row) in desk.reach.iter_mut().zip([&left, &right]) {
            let to = if row.is_empty() { 0.0 } else { (row.iter().map(|i| i.1).sum::<f32>() + END + 4.0) * s };
            if first {
                *reach = Spring::new(to);
            }
            reach.set_target(to, FLOW);
        }
        let ends = [desk.reach[0].value.max(0.0), w - desk.reach[1].value.max(0.0)];
        let mut hits = Vec::new();
        self.on_sheet(&desk.sheet, |t, brush| {
            t.SetTransform(&Matrix3x2::translation(0.0, if whole { 0.0 } else { -desk.hiding.away() * (h + 2.0) }));
            if ends[0] > 1.0 {
                self.draw_island(t, brush, (0.0, ends[0]), h, (false, true), None);
            }
            if ends[1] < w - 1.0 {
                self.draw_island(t, brush, (ends[1], w), h, (true, false), None);
            }
            let mid = h / 2.0;
            let mut put = |item: BarItem, x0: f32, x1: f32| {
                let on = glow(item);
                let clickable = !matches!(item, BarItem::App | BarItem::Clock | BarItem::Battery);
                if clickable {
                    if on > 0.01 {
                        self.ink(0xFFFFFF, 0.16 * on);
                        self.round_box(t, brush, rect(x0 + 1.0 * s, 3.0 * s, x1 - 1.0 * s, h - 4.0 * s), 9.0);
                    }
                    // The one in the corner goes on to the screen's edge, where a pointer that's thrown there ends.
                    hits.push((if x0 <= 6.0 * s { 0.0 } else { x0 }, if x1 >= w - 6.0 * s { w } else { x1 }, item));
                }
                self.ink(0xFFFFFF, 0.88 + 0.12 * on);
                // Each icon does its own thing under the pointer, and gives when it's pressed.
                let give = 1.0 - if desk.pressed == Some(item) { 0.2 * (desk.press.value / 100.0).clamp(0.0, 1.0) } else { 0.0 };
                let icon = |i: Icon, size: f32, degrees: f32| self.turned(t, ((x0 + x1) / 2.0, mid), degrees, give * (1.0 + 0.13 * on), || self.gfx.icon(t, i, (x0 + x1) / 2.0, mid, size * s, brush));
                let words = |text: &str, x: f32| self.gfx.text(t, text, &fonts.pill, rect(x, 0.0, x1, h - s), brush);
                match item {
                    BarItem::Start => icon(Icon::Apps, 14.0, 90.0 * on),
                    BarItem::Search => icon(Icon::Search, 14.0, -16.0 * on),
                    BarItem::Tray => icon(Icon::ChevronDown, 13.0, 1.8 * desk.arrow.value),
                    BarItem::Bell => {
                        icon(Icon::Bell, 14.0, desk.ring.map_or(10.0 * on, swing));
                        self.draw_dot(t, brush, ((x0 + x1) / 2.0 + 5.5 * s, mid - 5.5 * s), (desk.dot.value / 100.0).max(0.0));
                    }
                    BarItem::Power => icon(Icon::Power, 14.0, 0.0),
                    BarItem::Settings => {
                        icon(Icon::Gear, 14.0, 60.0 * on);
                        self.draw_dot(t, brush, ((x0 + x1) / 2.0 + 5.5 * s, mid - 5.5 * s), self.update_waits() as u8 as f32);
                    }
                    BarItem::App => {
                        // The name before goes up and out, this one comes from below.
                        let k = (desk.name.value / 100.0).clamp(0.0, 1.0);
                        let was = shifted(t, -14.0 * k * s);
                        if k < 0.99 {
                            self.ink(0xFFFFFF, 0.88 * (1.0 - k));
                            self.gfx.text(t, &desk.name_was, &fonts.pill, rect(x0 + 5.0 * s, 0.0, x0 + 400.0 * s, h - s), brush);
                        }
                        t.SetTransform(&was);
                        let was = shifted(t, 14.0 * (1.0 - k) * s);
                        self.ink(0xFFFFFF, 0.88 * k);
                        words(&shown.app, x0 + 5.0 * s);
                        t.SetTransform(&was);
                    }
                    // Digit by digit only while they roll: they're all as wide as each other.
                    BarItem::Clock if desk.rolling <= 0.0 => words(&shown.clock, x0 + 8.0 * s),
                    BarItem::Clock => {
                        self.draw_rolling(t, brush, "bar", &shown.clock, &fonts.pill, x0 + 8.0 * s, 0.0, h - s, 0.88);
                    }
                    BarItem::Lang => self.gfx.text(t, shown.lang.as_deref().unwrap_or_default(), &fonts.ring_value, rect(x0, 0.0, x1, h - s), brush),
                    BarItem::Battery => {
                        let (percent, charging) = shown.battery.unwrap_or_default();
                        if charging {
                            self.ink(CAMERA_GREEN, 1.0);
                        } else if percent <= 20 {
                            self.ink(DAY_RED, 1.0);
                        }
                        self.gfx.icon(t, Icon::Bolt, x0 + 12.0 * s, mid, 11.0 * s, brush);
                        self.ink(0xFFFFFF, 0.9);
                        words(charge.as_deref().unwrap_or_default(), x0 + 21.0 * s);
                    }
                }
            };
            // Nothing past the pieces' ends while they grow or shrink.
            t.PushAxisAlignedClip(&rect(0.0, 0.0, ends[0], h), D2D1_ANTIALIAS_MODE_ALIASED);
            let mut x = 6.0 * s;
            for (item, width) in left {
                put(item, x, x + width * s);
                x += width * s;
            }
            t.PopAxisAlignedClip();
            t.PushAxisAlignedClip(&rect(ends[1], 0.0, w, h), D2D1_ANTIALIAS_MODE_ALIASED);
            let mut x = w - 6.0 * s;
            for (item, width) in right {
                put(item, x - width * s, x);
                x -= width * s;
            }
            t.PopAxisAlignedClip();
        })?;
        if whole {
            desk.slid = desk.sheet.keep().map(|kept| (kept, hits));
            return Ok(());
        }
        if desk.hiding.hidden() {
            hits.clear();
        }
        desk.hits = hits;
        desk.sheet.show(None, 1.0)
    }

    /// Look where the pointer is for as long as the bar or the dock hides.
    pub(crate) unsafe fn watch_edges(&self) {
        let hides = self.prefs.bar_hides && self.prefs.has(Part::Bar) || self.prefs.dock_hides && self.prefs.has(Part::Dock);
        if self.desk.is_some() && hides && !self.fullscreen {
            SetTimer(Some(self.hwnd), EDGE_TIMER, BAR_POLL_MS, None);
        } else {
            let _ = KillTimer(Some(self.hwnd), EDGE_TIMER);
        }
    }

    /// Bring the bar or the dock out when the pointer rests at its edge, and let it go when it has left,
    /// as `poll_bar` does for the notch. What hides lets everything through, so the edge and the
    /// buttons of the window there stay in reach.
    pub(crate) unsafe fn poll_edges(&mut self) {
        let mut p = POINT::default();
        if self.over_full.is_some() || self.quitting.is_some() || GetCursorPos(&mut p).is_err() {
            return;
        }
        // Not while something is dragged there, like a window to the top of the screen.
        let drags = [VK_LBUTTON, VK_RBUTTON].iter().any(|k| GetAsyncKeyState(k.0 as i32) < 0);
        let (delay, now, s) = (Duration::from_millis(self.prefs.hover_ms as u64), Instant::now(), self.dpi_scale);
        let on_notch = self.pointer_over_notch();
        let menu = self.menu.as_ref().filter(|m| !m.closing()).map(|m| m.kind);
        let mut moves = false;
        // The open card stands on it, and the volume is shown in it.
        let notch = self.on_dock() && (self.hovered || self.card_out || self.hud.is_some() || self.raised());
        if self.prefs.bar_hides && self.prefs.has(Part::Bar) {
            let open = self.hovered;
            let Some(desk) = &mut self.desk else { return };
            let mut r = RECT::default();
            let _ = GetWindowRect(desk.sheet.hwnd, &mut r);
            let ends = (r.left + desk.reach[0].target.ceil() as i32, r.right - desk.reach[1].target.ceil() as i32);
            let hidden = desk.hiding.hidden();
            let there = on_bar(p, r, ends, hidden) && !(hidden && (on_notch || drags));
            let keep = bar_stays(menu.is_some_and(|m| m != Kind::App), hidden, open || drags, desk.dock.alone);
            moves |= desk.hiding.point(there, keep, delay, now);
            // It came out under a pointer that hasn't moved since, which nobody tells it of.
            let x = (p.x - r.left) as f32;
            let item = if there && !hidden { desk.hits.iter().find(|h| x >= h.0 && x < h.1).map(|h| h.2) } else { None };
            if !hidden && desk.hover != item {
                self.bar_hover(item);
            }
        }
        if let Some(desk) = &mut self.desk {
            moves |= desk.dock.point(p, drags, menu == Some(Kind::App) || notch, delay, now, s);
        }
        if moves {
            self.start_animation();
        }
    }

    unsafe fn bar_hover(&mut self, to: Option<BarItem>) {
        let Some(desk) = &mut self.desk else { return };
        if desk.hover != to {
            desk.hover = to;
            for (i, g) in desk.glow.iter_mut().enumerate() {
                g.set_target(if to.is_some_and(|t| t as usize == i) { 100.0 } else { 0.0 }, look::TOUCH);
            }
            self.start_animation();
        }
    }

    unsafe fn bar_press(&mut self, x: Option<f32>) {
        let Some(desk) = &mut self.desk else { return };
        if let Some(x) = x {
            desk.pressed = desk.hits.iter().find(|(a, b, _)| x >= *a && x < *b).map(|h| h.2);
        }
        desk.press.set_target(if x.is_some() { 100.0 } else { 0.0 }, look::TOUCH);
        self.start_animation();
    }

    /// The button came up at `x`: a click if it went down on the same item.
    unsafe fn bar_click(&mut self, x: f32) {
        self.bar_press(None);
        let pressed = self.desk.as_ref().and_then(|d| d.pressed);
        let Some((x0, x1, item)) = self.desk.as_ref().and_then(|d| d.hits.iter().find(|(a, b, _)| x >= *a && x < *b).copied()).filter(|h| Some(h.2) == pressed) else { return };
        match item {
            BarItem::Start => self.toggle_start(false),
            BarItem::Search => self.toggle_start(true),
            BarItem::Tray => self.toggle_menu(Kind::Tray, x0, x1),
            BarItem::Bell => self.toggle_menu(Kind::Notes, x0, x1),
            BarItem::Lang => self.toggle_menu(Kind::Lang, x0, x1),
            BarItem::Power => self.toggle_menu(Kind::Power, x0, x1),
            BarItem::Settings => self.toggle_prefs(),
            BarItem::App | BarItem::Clock | BarItem::Battery => {}
        }
    }
}

/// So far from the edge, px, the pointer still is at it.
pub(crate) const EDGE: i32 = 2;

/// Is the bar out wherever the pointer is? While one of its menus is open; while it's `used`, once it's out; and
/// over an empty desktop (`alone`), as the dock: there's no window to make way for.
fn bar_stays(menu: bool, hidden: bool, used: bool, alone: bool) -> bool {
    menu || alone || !hidden && used
}

/// Is the pointer where the bar comes out, all along the top of its screen `r`? What brought it out keeps
/// it there; so do its pieces, which reach in to `ends`, and a little below them, as with the notch's line.
fn on_bar(p: POINT, r: RECT, ends: (i32, i32), hidden: bool) -> bool {
    if p.x < r.left || p.x >= r.right || p.y < r.top {
        return false;
    }
    p.y < r.top + EDGE || !hidden && p.y < r.bottom + 4 && (p.x < ends.0 || p.x >= ends.1)
}

extern "system" fn bar_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_MOUSEMOVE => {
                let (x, _) = window::mouse_pos(lparam);
                window::with_app(|app| {
                    let item = app.desk.as_ref().and_then(|d| d.hits.iter().find(|(a, b, _)| x >= *a && x < *b).map(|h| h.2));
                    app.bar_hover(item);
                    if let Some(desk) = app.desk.as_mut().filter(|d| !d.tracking) {
                        desk.tracking = dock_view::watch_leave(hwnd);
                    }
                });
                return LRESULT(0);
            }
            WM_MOUSELEAVE => {
                window::with_app(|app| {
                    if let Some(desk) = &mut app.desk {
                        desk.tracking = false;
                    }
                    app.bar_hover(None);
                });
                return LRESULT(0);
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                window::with_app(|app| app.bar_press(Some(window::mouse_pos(lparam).0)));
                return LRESULT(0);
            }
            WM_LBUTTONUP => {
                window::with_app(|app| app.bar_click(window::mouse_pos(lparam).0));
                return LRESULT(0);
            }
            WM_MENU => {
                window::with_app(|app| {
                    app.menu_changed();
                    if wparam.0 == tray_host::ICONS {
                        return;
                    }
                    app.refresh_bar();
                    app.start_changed();
                    app.choose_ready();
                });
                return LRESULT(0);
            }
            dock_view::WM_DOCK => {
                window::with_app(|app| {
                    app.dock_changed();
                    app.refresh_bar(); // it may know now what the app in front is called
                });
                return LRESULT(0);
            }
            // Another bar or the taskbar moved: claim our strip again.
            WM_APPBAR if wparam.0 as u32 == ABN_POSCHANGED => {
                window::with_app(|app| app.place_bar(false));
                return LRESULT(0);
            }
            _ if msg != 0 && msg == TASKBAR_CREATED.with(|m| m.get()) => {
                window::with_app(|app| {
                    let now = dock::taskbar().map(|h| h.0 as isize);
                    // We say this ourselves too, to hear every tray icon (tray_host.rs).
                    if let Some(desk) = app.desk.as_mut().filter(|d| d.taskbar != now) {
                        desk.taskbar = now;
                        app.place_bar(true);
                    }
                });
                return LRESULT(0);
            }
            _ => {}
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

impl crate::App {
    /// Nothing of ours has been open for a while: only what the closed notch, bar and dock need stays.
    pub(crate) unsafe fn rest_desk(&mut self) {
        // Icons in the sizes they were drawn at: those still needed are made again when they're drawn.
        self.pics.borrow_mut().clear();
    }
}

#[cfg(test)]
#[path = "tests/desk.rs"]
mod tests;
