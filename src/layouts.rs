//! Window layouts: which windows are open and where, kept to be put back with one click. Apps
//! that aren't open are started. Nothing of what's in the windows is kept, only their app, title,
//! place and size.

use super::*;
use dock::{open_windows, Open};

/// It's done (wparam: how many windows wouldn't move, lparam: how many didn't come).
pub(crate) const WM_LAYOUT: u32 = WM_APP + 49;
/// So many are kept.
pub(crate) const MOST: usize = 5;
pub(crate) const ROW_H: f32 = 34.0;
/// An app that's started gets this long to open its window.
const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, PartialEq, Debug)]
enum How {
    Plain,
    Large,
    Small,
}

#[derive(Clone, PartialEq, Debug)]
struct Place {
    app: String,
    path: String,
    title: String,
    /// Left, top, right, bottom on the screen; of one that's maximised or minimised, where it
    /// goes back to.
    at: [i32; 4],
    how: How,
}

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Layout {
    pub(crate) name: String,
    /// The one in front first.
    windows: Vec<Place>,
}

impl Layout {
    pub(crate) fn count(&self) -> usize {
        self.windows.len()
    }
}

/// One a line: a layout's name, then its windows.
fn text(all: &[Layout]) -> String {
    let clean = |t: &str| t.replace(['\t', '\n', '\r'], " ");
    let window = |p: &Place| format!("W\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", clean(&p.app), clean(&p.path), clean(&p.title), p.at[0], p.at[1], p.at[2], p.at[3], p.how as u8);
    all.iter().map(|l| format!("L\t{}\n{}", clean(&l.name), l.windows.iter().map(window).collect::<String>())).collect()
}

fn parse(text: &str) -> Vec<Layout> {
    let mut out: Vec<Layout> = Vec::new();
    for line in text.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        match parts.as_slice() {
            ["L", name] => out.push(Layout { name: name.to_string(), windows: Vec::new() }),
            ["W", app, path, title, at @ .., how] => {
                let at: Vec<i32> = at.iter().filter_map(|v| v.parse().ok()).collect();
                if let (Some(layout), Ok(at)) = (out.last_mut(), <[i32; 4]>::try_from(at)) {
                    layout.windows.push(Place { app: app.to_string(), path: path.to_string(), title: title.to_string(), at, how: match *how { "1" => How::Large, "2" => How::Small, _ => How::Plain } });
                }
            }
            _ => {}
        }
    }
    out.retain(|l| !l.windows.is_empty());
    out
}

pub(crate) fn load() -> Vec<Layout> {
    parse(&store::read_text(store::LAYOUTS))
}

/// "Editor, Browser +2": what it's called.
fn named(apps: &[String]) -> String {
    let mut once: Vec<&String> = Vec::new();
    for a in apps {
        if !a.is_empty() && !once.contains(&a) {
            once.push(a);
        }
    }
    let first = once.iter().take(2).map(|a| a.as_str()).collect::<Vec<_>>().join(", ");
    if once.len() > 2 { format!("{first} +{}", once.len() - 2) } else { first }
}

/// Of the windows `open` that aren't `taken`, the one that belongs there: the same title, or any
/// of the same app.
fn fitting(p: &Place, open: &[Open], taken: &[isize]) -> Option<usize> {
    let same = |w: &Open| if p.app.is_empty() || w.app.is_empty() { !p.path.is_empty() && w.path.eq_ignore_ascii_case(&p.path) } else { w.app.eq_ignore_ascii_case(&p.app) };
    let free = || (0..open.len()).filter(|i| !taken.contains(&open[*i].hwnd) && same(&open[*i]));
    free().find(|i| open[*i].title == p.title).or_else(|| free().next())
}

unsafe fn place_of(w: &Open) -> Option<Place> {
    let hwnd = HWND(w.hwnd as *mut _);
    let mut is = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    GetWindowPlacement(hwnd, &mut is).ok()?;
    let how = if IsIconic(hwnd).as_bool() { How::Small } else if IsZoomed(hwnd).as_bool() { How::Large } else { How::Plain };
    let mut r = is.rcNormalPosition;
    if how == How::Plain {
        GetWindowRect(hwnd, &mut r).ok()?; // also right for one that's snapped to a side
    }
    Some(Place { app: w.app.clone(), path: w.path.clone(), title: w.title.clone(), at: [r.left, r.top, r.right, r.bottom], how })
}

/// Put a window there, in front of the others placed so far. False: Windows doesn't let us.
unsafe fn put(hwnd: HWND, p: &Place) -> bool {
    let [left, top, right, bottom] = p.at;
    let r = RECT { left, top, right, bottom };
    let screen = !MonitorFromRect(&r, MONITOR_DEFAULTTONULL).is_invalid();
    let mut ok = true;
    if p.how == How::Plain {
        if IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
        // Its screen is gone: it stays where Windows put it.
        let how = SWP_NOACTIVATE | if screen { SET_WINDOW_POS_FLAGS(0) } else { SWP_NOMOVE | SWP_NOSIZE };
        ok = SetWindowPos(hwnd, Some(HWND_TOP), left, top, right - left, bottom - top, how).is_ok();
        // Onto a screen of another scale it's resized by that: say it again.
        let mut now = RECT::default();
        if ok && screen && GetWindowRect(hwnd, &mut now).is_ok() && now != r {
            let _ = SetWindowPos(hwnd, None, left, top, right - left, bottom - top, SWP_NOACTIVATE | SWP_NOZORDER);
        }
    } else {
        let mut is = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        let _ = GetWindowPlacement(hwnd, &mut is);
        if screen {
            is.rcNormalPosition = r;
        }
        is.showCmd = if p.how == How::Large { SW_SHOWMAXIMIZED.0 } else { SW_SHOWMINNOACTIVE.0 } as u32;
        ok &= SetWindowPlacement(hwnd, &is).is_ok();
    }
    ok
}

/// Put them all back. How many wouldn't move, and how many didn't come.
unsafe fn bring(layout: &Layout, untitled: &[isize]) -> (usize, usize) {
    let (mut taken, mut stuck, mut missing) = (Vec::new(), 0, Vec::new());
    let mut open = open_windows();
    open.extend(untitled.iter().filter_map(|h| dock::who(HWND(*h as *mut _))));
    let mut front = None;
    for p in layout.windows.iter().rev() {
        match fitting(p, &open, &taken) {
            Some(i) => {
                let hwnd = HWND(open[i].hwnd as *mut _);
                taken.push(open[i].hwnd);
                stuck += !put(hwnd, p) as usize;
                front = Some(hwnd);
            }
            None => missing.push(p),
        }
    }
    // Each app once: many open the windows they had by themselves.
    let mut started: Vec<&str> = Vec::new();
    for p in &missing {
        let key = if p.app.is_empty() { &p.path } else { &p.app };
        let there = std::path::Path::new(&p.path).exists();
        if p.app.is_empty() && !there {
            continue; // it's gone, or was updated into another folder: it counts as one that didn't come
        }
        if !started.contains(&key.as_str()) || p.path.to_lowercase().ends_with("\\explorer.exe") {
            started.push(key);
            apps::show(&if p.app.contains('!') || !there { format!("shell:AppsFolder\\{}", p.app) } else { p.path.clone() });
        }
    }
    let since = Instant::now();
    while !missing.is_empty() && since.elapsed() < PATIENCE {
        std::thread::sleep(Duration::from_millis(400));
        let open = open_windows();
        let came: Vec<(usize, isize)> = missing.iter().enumerate().filter_map(|(k, p)| Some((k, open[fitting(p, &open, &taken)?].hwnd))).collect();
        for (k, hwnd) in came.into_iter().rev() {
            if taken.contains(&hwnd) {
                continue;
            }
            // Apps put their window where it was themselves, a moment after it's there.
            std::thread::sleep(Duration::from_millis(250));
            taken.push(hwnd);
            stuck += !put(HWND(hwnd as *mut _), missing.remove(k)) as usize;
        }
    }
    if let Some(front) = front.filter(|_| layout.windows.first().is_some_and(|p| p.how != How::Small)) {
        SwitchToThisWindow(front, true);
    }
    (stuck, missing.len())
}

impl App {
    /// Its buttons on Controls.
    pub(crate) unsafe fn on_layout(&mut self, action: &Action) {
        match action {
            Action::Layouts => {
                self.layouts_open = !self.layouts_open;
                self.mixer = false;
            }
            Action::LayoutSave => {
                let mut open = open_windows();
                open.extend(self.untitled().into_iter().filter_map(|h| dock::who(h)));
                let windows: Vec<Place> = open.iter().filter_map(|w| place_of(w)).collect();
                if windows.is_empty() {
                    self.show_note(Icon::Layout, 0x8E8E93, "No windows are open".into(), "None");
                    return;
                }
                let names: Vec<String> = open.iter().map(|w| usage::label(&w.app, &w.path, &w.title)).collect();
                self.layouts.insert(0, Layout { name: named(&names), windows });
                self.layouts.truncate(MOST);
                store::write(store::LAYOUTS, text(&self.layouts).as_bytes());
            }
            Action::LayoutGone(i) if *i < self.layouts.len() => {
                self.layouts.remove(*i);
                store::write(store::LAYOUTS, text(&self.layouts).as_bytes());
            }
            Action::LayoutBring(i) => {
                let Some(layout) = self.layouts.get(*i).cloned() else { return };
                let tell = self.hwnd.0 as isize;
                let untitled: Vec<isize> = self.untitled().iter().map(|h| h.0 as isize).collect();
                let _ = std::thread::Builder::new().name("layout".into()).spawn(move || unsafe {
                    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    let (stuck, missing) = bring(&layout, &untitled);
                    let _ = PostMessageW(Some(HWND(tell as *mut _)), WM_LAYOUT, WPARAM(stuck), LPARAM(missing as isize));
                });
                if !self.pinned {
                    self.close_card();
                }
                return;
            }
            _ => {}
        }
        self.set_expanded(true);
        self.redraw();
    }

    /// The windows are where they were.
    pub(crate) unsafe fn layout_done(&mut self, stuck: usize, missing: usize) {
        let windows = |n: usize| if n == 1 { "1 window".to_string() } else { format!("{n} windows") };
        match (stuck, missing) {
            (0, 0) => self.show_note(Icon::Layout, CAMERA_GREEN, "Your windows are back".into(), "Done"),
            (0, n) => self.show_note(Icon::Layout, BRIGHT_YELLOW, format!("{} didn't open", windows(n)), "Partly"),
            (n, _) => self.show_note(Icon::Layout, BRIGHT_YELLOW, format!("{} couldn't be moved", windows(n)), "Partly"),
        }
    }

    /// How tall the list is, 0 while it's closed.
    pub(crate) fn layouts_h(&self) -> f32 {
        if self.layouts_open { (self.layouts.len() + 1) as f32 * ROW_H + 8.0 } else { 0.0 }
    }

    /// The list under Controls' buttons: those kept, and a row to keep the windows as they are.
    pub(crate) unsafe fn draw_layouts(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, top: f32, ox: f32, w_box: f32, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| v * s;
        let fonts = &self.gfx.fonts;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        self.stagger(t, 5);
        set(0xFFFFFF, 0.06);
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(at(0.0), y(top), at(w_box), y(top + self.layouts_h())), radiusX: y(head::TILE), radiusY: y(head::TILE) }, brush);
        for i in 0..=self.layouts.len() {
            self.stagger(t, look::LISTED + i);
            let row = top + 4.0 + i as f32 * ROW_H;
            let r = rect(at(4.0), y(row), at(w_box - 4.0), y(row + ROW_H));
            let mid = row + ROW_H / 2.0;
            let words = rect(at(42.0), y(row), at(w_box - if self.tall() { 82.0 } else { 120.0 }), y(row + ROW_H));
            let Some(layout) = self.layouts.get(i) else {
                let action = Action::LayoutSave;
                set(0xFFFFFF, 0.6 + 0.4 * self.hot(&action));
                self.gfx.icon(t, Icon::Plus, at(24.0), y(mid), y(12.0), brush);
                self.gfx.text(t, "Save the windows as they are now", &fonts.bubble_text, rect(words.left, words.top, at(w_box - 12.0), words.bottom), brush);
                hits.push((r, action));
                break;
            };
            let (action, gone) = (Action::LayoutBring(i), Action::LayoutGone(i));
            let hot = self.hot(&action).max(self.hot(&gone));
            set(0xFFFFFF, 1.0);
            self.gfx.icon(t, Icon::Layout, at(24.0), y(mid), y(14.0), brush);
            self.gfx.text(t, &layout.name, &fonts.bubble_text, words, brush);
            set(0x98989F, 1.0 - hot);
            let n = layout.count();
            self.gfx.text(t, &if n == 1 { "1 window".into() } else { format!("{n} windows") }, &fonts.time_right, rect(at(w_box - 120.0), y(row), at(w_box - 18.0), y(row + ROW_H)), brush);
            set(0xFFFFFF, hot * (0.5 + 0.5 * self.hot(&gone)));
            self.gfx.icon(t, Icon::Close, at(w_box - 24.0), y(mid), y(10.0), brush);
            hits.push((rect(at(w_box - 42.0), y(row), at(w_box - 4.0), y(row + ROW_H)), gone));
            hits.push((r, action));
        }
        hits
    }
}

#[cfg(test)]
#[path = "tests/layouts.rs"]
pub(crate) mod tests;
