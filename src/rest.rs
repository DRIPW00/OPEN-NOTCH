//! Nothing stays in memory that isn't in use. Each part is told what's open now (`needs_…`), and
//! once nothing of ours has been open for a moment, it lets go of what that took (`rest_…`).

use super::*;

pub(crate) const REST_TIMER: usize = 22;
/// Fires once nothing has been drawn for as long.
pub(crate) const DRAW_TIMER: usize = 23;
/// Opened again within this long, everything is still there.
const KEEP_MS: u32 = 4_000;

/// What of ours is on the screen beyond the closed notch, the bar and the dock.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub(crate) struct Open {
    /// The page on the open card.
    pub(crate) page: Option<Page>,
    /// Settings: its window, or Classic's card.
    pub(crate) settings: bool,
    pub(crate) start: bool,
    pub(crate) menu: bool,
    /// All windows at once (Windows+Tab), or those for the rest of a layout.
    pub(crate) overview: bool,
}

impl Open {
    pub(crate) fn nothing(&self) -> bool {
        *self == Open::default()
    }
}

impl App {
    pub(crate) fn open_now(&self) -> Open {
        Open {
            page: (self.hovered && !self.in_settings).then(|| self.page_kind()),
            settings: self.hovered && self.in_settings || self.prefs_view.is_some(),
            start: self.start.is_some(),
            menu: self.menu.is_some(),
            overview: self.overview.is_some() || self.assist.is_some(),
        }
    }

    /// Something of ours opened, closed or turned to another page.
    pub(crate) unsafe fn in_use(&mut self) {
        let open = self.open_now();
        self.needs_sound(open);
        self.needs_net(open);
        if open.nothing() {
            SetTimer(Some(self.hwnd), REST_TIMER, KEEP_MS, None);
        } else {
            let _ = KillTimer(Some(self.hwnd), REST_TIMER);
        }
    }

    /// Something is about to be of no use, or it can't be let go of just now: look again in a moment.
    pub(crate) unsafe fn rest_later(&self) {
        SetTimer(Some(self.hwnd), REST_TIMER, KEEP_MS, None);
    }

    /// Nothing was drawn for a while: the clock, say, was the last. (While music plays that never
    /// happens.)
    pub(crate) unsafe fn drawn(&mut self) {
        let _ = KillTimer(Some(self.hwnd), DRAW_TIMER);
        DREW.set(None);
        if self.open_now().nothing() && frame::drawing_kept() {
            self.rest_drawing();
            glass::rest();
            trim();
        }
    }

    /// Nothing has been open for a while.
    pub(crate) unsafe fn rest(&mut self) {
        let _ = KillTimer(Some(self.hwnd), REST_TIMER);
        if self.open_now().nothing() {
            self.rest_sound();
            self.rest_drawing();
            self.rest_start();
            self.rest_desk();
            glass::rest();
            trim();
        }
    }
}

/// Let go of the DLLs whose objects are all gone. Not at once, as another thread may just be
/// leaving one: those found unused now go the next time. What's freed on the heap goes back to
/// Windows by itself (build.rs, SegmentHeap).
unsafe fn trim() {
    const SURE_MS: u32 = 1_000;
    windows::Win32::System::Com::CoFreeUnusedLibrariesEx(SURE_MS, None);
}

thread_local! {
    static DREW: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
}

/// Something is being drawn on this thread: what that takes stays for a while.
pub(crate) fn drew() {
    /// Told Windows this lately, it needn't be told again with every frame.
    const LATELY: Duration = Duration::from_millis(300);
    let notch = window::NOTCH_HWND.with(|h| h.get());
    if notch != 0 && DREW.get().is_none_or(|t| t.elapsed() > LATELY) {
        DREW.set(Some(Instant::now()));
        // SAFETY: our own window; setting it again only puts it off.
        unsafe { SetTimer(Some(HWND(notch as *mut _)), DRAW_TIMER, KEEP_MS, None) };
    }
}


#[cfg(test)]
#[path = "tests/rest.rs"]
pub(crate) mod tests;
