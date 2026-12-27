//! Resting on a window's picture over the dock shows the window itself, as large as it is and
//! where it is, with everything else behind it darker. It's Windows' live picture of it on a
//! window of ours that lets the pointer through, below the dock: nothing is moved or switched to.

use super::*;
use sheet::Sheet;
use windows::Win32::Graphics::Dwm::*;

/// Rest on it this long first, so passing over it does nothing.
const REST_S: f32 = 0.22;
/// How dark the rest gets.
const DIM: f32 = 0.55;
/// It comes in from this much smaller.
const FROM: f32 = 0.95;

/// A window being shown, or on its way out.
struct Seen {
    thumb: isize,
    window: isize,
    /// On our sheet.
    at: D2D_RECT_F,
    on: Spring,
}

#[derive(Default)]
pub(crate) struct Peek {
    /// What the pointer is on, and how much longer it has to stay there.
    want: Option<(isize, f32)>,
    sheet: Option<Sheet>,
    at: (i32, i32),
    seen: Vec<Seen>,
    dim: Option<Spring>,
}

impl Drop for Peek {
    fn drop(&mut self) {
        for one in self.seen.drain(..) {
            // SAFETY: registered by us, and forgotten here.
            let _ = unsafe { DwmUnregisterThumbnail(one.thumb) };
        }
    }
}

/// Where a window is, or would be if it weren't minimised, from `corner` on.
pub(crate) unsafe fn place(window: HWND, screen: &MONITORINFO) -> Option<D2D_RECT_F> {
    let mut r = RECT::default();
    if IsIconic(window).as_bool() {
        let mut how = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(window, &mut how).ok()?;
        r = how.rcNormalPosition;
        if how.flags.contains(WPF_RESTORETOMAXIMIZED) {
            r = screen.rcWork;
        } else {
            // It's counted from the work area's corner.
            let (x, y) = (screen.rcWork.left - screen.rcMonitor.left, screen.rcWork.top - screen.rcMonitor.top);
            r = RECT { left: r.left + x, top: r.top + y, right: r.right + x, bottom: r.bottom + y };
        }
    } else {
        GetWindowRect(window, &mut r).ok()?;
    }
    Some(on_screen(r, screen.rcMonitor))
}

/// `r` on a sheet over all of `screen`. One that's on another screen comes to the middle of this.
fn on_screen(r: RECT, screen: RECT) -> D2D_RECT_F {
    let (w, h) = ((r.right - r.left) as f32, (r.bottom - r.top) as f32);
    let (x, y) = ((r.left - screen.left) as f32, (r.top - screen.top) as f32);
    let (sw, sh) = ((screen.right - screen.left) as f32, (screen.bottom - screen.top) as f32);
    if x < sw - 40.0 && y < sh - 40.0 && x + w > 40.0 && y + h > 40.0 {
        return rect(x, y, x + w, y + h);
    }
    let k = (sw * 0.9 / w.max(1.0)).min(sh * 0.9 / h.max(1.0)).min(1.0);
    rect((sw - w * k) / 2.0, (sh - h * k) / 2.0, (sw + w * k) / 2.0, (sh + h * k) / 2.0)
}

impl Peek {
    /// The pointer is on that window's picture now, or on none.
    pub(crate) fn want(&mut self, window: Option<isize>) {
        match window {
            Some(w) if self.want.is_some_and(|(is, _)| is == w) || self.showing() == Some(w) => {}
            // From one to the next there's no waiting.
            Some(w) => self.want = Some((w, if self.showing().is_some() { 0.0 } else { REST_S })),
            None => {
                self.want = None;
                self.hide_all();
            }
        }
    }

    fn showing(&self) -> Option<isize> {
        self.seen.iter().find(|s| s.on.target > 0.0).map(|s| s.window)
    }

    fn hide_all(&mut self) {
        for one in self.seen.iter_mut().filter(|s| s.on.target > 0.0) {
            one.on.set_target(0.0, spring::VANISH);
        }
        if let Some(dim) = &mut self.dim {
            dim.set_target(0.0, spring::VANISH);
        }
    }
}

impl App {
    unsafe fn peek_at(&mut self, window: isize) -> Result<()> {
        let mut screen = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY), &mut screen).ok()?;
        let m = screen.rcMonitor;
        let at = place(HWND(window as *mut _), &screen).ok_or(E_FAIL)?;
        if self.peek.sheet.is_none() {
            let mut sheet = Sheet::new(w!("OpenNotchPeek"), dock_view::strip_proc, WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?;
            sheet.fit((m.right - m.left, m.bottom - m.top))?;
            self.on_sheet(&sheet, |t, brush| {
                self.ink(0x000000, DIM);
                t.FillRectangle(&rect(0.0, 0.0, sheet.size.0 as f32, sheet.size.1 as f32), brush);
            })?;
            sheet.show(Some((m.left, m.top)), 0.0)?;
            sheet.rest(); // as large as the screen, and from now on it only fades
            // Right below the dock, the bar and the notch.
            if let Some(desk) = &self.desk {
                let below = glass::below(desk.dock.strip.hwnd).unwrap_or(desk.dock.strip.hwnd);
                let _ = SetWindowPos(sheet.hwnd, Some(below), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            self.peek.at = (m.left, m.top);
            self.peek.sheet = Some(sheet);
        }
        let Some(sheet) = &self.peek.sheet else { return Ok(()) };
        let thumb = DwmRegisterThumbnail(sheet.hwnd, HWND(window as *mut _))?;
        for one in self.peek.seen.iter_mut() {
            one.on.set_target(0.0, spring::VANISH);
        }
        let mut on = Spring::new(0.0);
        on.set_target(100.0, spring::APPEAR);
        self.peek.seen.push(Seen { thumb, window, at, on });
        self.peek.dim.get_or_insert_with(|| Spring::new(0.0)).set_target(100.0, spring::APPEAR);
        Ok(())
    }

    /// True while something about it moves, or is about to.
    pub(crate) unsafe fn step_peek(&mut self, dt: f32) -> bool {
        if let Some((window, left)) = self.peek.want {
            self.peek.want = Some((window, left - dt));
            if left <= dt {
                self.peek.want = None;
                let _ = self.peek_at(window); // a window that can't be shown isn't
            }
        }
        let peek = &mut self.peek;
        let Some(dim) = &mut peek.dim else { return peek.want.is_some() };
        let moving = !dim.is_settled() || peek.seen.iter().any(|s| !s.on.is_settled());
        if !moving {
            return peek.want.is_some();
        }
        dim.step(dt);
        for one in &mut peek.seen {
            one.on.step(dt);
            let on = (one.on.value / 100.0).clamp(0.0, 1.0);
            let k = (1.0 - (FROM + (1.0 - FROM) * on)) / 2.0;
            let (dx, dy) = ((one.at.right - one.at.left) * k, (one.at.bottom - one.at.top) * k);
            let to = RECT { left: (one.at.left + dx).round() as i32, top: (one.at.top + dy).round() as i32, right: (one.at.right - dx).round() as i32, bottom: (one.at.bottom - dy).round() as i32 };
            let how = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_OPACITY, rcDestination: to, opacity: (on * 255.0) as u8, fVisible: true.into(), ..Default::default() };
            let _ = DwmUpdateThumbnailProperties(one.thumb, &how);
        }
        let gone = |s: &Seen| s.on.target == 0.0 && s.on.value < 1.0;
        for one in peek.seen.iter().filter(|s| gone(s)) {
            let _ = DwmUnregisterThumbnail(one.thumb);
        }
        peek.seen.retain(|s| !gone(s));
        if peek.seen.is_empty() && dim.target == 0.0 && dim.value < 1.0 {
            (peek.sheet, peek.dim) = (None, None);
            return peek.want.is_some();
        }
        if let Some(sheet) = &peek.sheet {
            let _ = sheet.show(Some(peek.at), dim.value / 100.0);
        }
        true
    }
}

#[cfg(test)]
#[path = "tests/peek.rs"]
mod tests;
