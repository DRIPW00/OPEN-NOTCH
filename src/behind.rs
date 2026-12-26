//! What's behind our windows, for the glass (glass.rs): a live picture of the desktop and the
//! windows over it, which Windows' own window manager keeps in our panes. It blurs and tones it
//! there too, on the graphics card, so none of it is in our memory and we needn't draw it again.
//!
//! It's what Windows' Task View is made with. There's no header for it: all is asked for by name
//! or number, and if any of it isn't there or fails, there's black instead of glass (`blind`).
//! Found by trying, 26 Dec 2026:
//! - A picture has to be told what to show once before its pane's first commit, or it stays empty.
//! - What's painted behind it is live. What's moved, opened or closed there shows only once it's
//!   told again: 1.5 ms, all but 0.1 of it waiting, so a thread of its own does that (`watch`).
//! - It keeps the size it was made with, whatever it's told; it can be moved.
//! - Every window is in it that isn't named, also those over the pane, and those made clear, like
//!   Windows' taskbar under our dock, as if they weren't. The desktop never is, and lies under it
//!   as a picture of its own.
//! - Windows' documented ways (CreateHostBackdropBrush, DWMWA_SYSTEMBACKDROP_TYPE) are black or
//!   plain grey for windows that never come to the front, whatever Transparency effects says.

use super::*;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use windows::core::{implement, interface, s, IUnknown, IUnknown_Vtbl, Interface, BOOL, GUID, HRESULT, PCSTR};
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{Compositor, ContainerVisual, SpriteVisual, Visual};

/// Posted to the notch. WPARAM 0: there can't be any glass; 1: all of it has to be made again.
pub(crate) const WM_BEHIND: u32 = WM_APP + 23;

/// While windows move, and for a while after, ms; and in between, for what nobody told us of.
const QUICK: u32 = 15;
const AFTER: Duration = Duration::from_millis(500);
const SLOW: u32 = 320;
/// In game mode, with nothing of ours to be seen, it only waits to be stirred.
const ASLEEP: u32 = 60_000;

/// The blur, px; a picture goes this much further than what it's for, as the blur reaches there.
const BLUR: f32 = 21.0;
const AROUND: i32 = 64;
/// This much further if its window is on the move.
const AHEAD: i32 = 200;
/// Bright places are held back, so white words can be read over them: `v / (1 + v)`. Then colours
/// this much stronger.
const VIVID: f32 = 2.27;
const LIGHT: [f32; 3] = [0.21, 0.72, 0.07];

// ---- Windows' calls

/// Windows' compositor in the form that takes such a picture; the public one doesn't. The first three
/// are those of every such object.
#[interface("22118adf-23f1-4801-bcfa-66cbf48cc51b")]
unsafe trait IBridge: IUnknown {
    unsafe fn ids(&self) -> HRESULT;
    unsafe fn class(&self) -> HRESULT;
    unsafe fn trust(&self) -> HRESULT;
    unsafe fn compositor(&self, device: *mut c_void, told: *mut c_void, iid: *const GUID, out: *mut *mut c_void) -> HRESULT;
}

/// It says when there's something to commit. We know.
#[interface("9bb59fc9-3326-4c32-bf06-d6b415ac2bc5")]
unsafe trait ITold: IUnknown {
    unsafe fn dirty(&self) -> HRESULT;
    unsafe fn deferred(&self, on: u8) -> HRESULT;
}

#[implement(ITold)]
struct Told;

impl ITold_Impl for Told_Impl {
    unsafe fn dirty(&self) -> HRESULT {
        S_OK
    }
    unsafe fn deferred(&self, _: u8) -> HRESULT {
        S_OK
    }
}

#[repr(C)]
struct Attribute {
    what: u32,
    data: *mut c_void,
    size: u32,
}
/// WCA_EXCLUDED_FROM_LIVEPREVIEW: without it a window gets no picture.
const NOT_IN_PREVIEWS: u32 = 13;
/// DWM_TNP_ENABLE3D
const DEEP: u32 = 0x400_0000;

#[derive(Clone, Copy)]
struct Calls {
    many: unsafe extern "system" fn(HWND, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT,
    /// A Windows before 11 has no last argument here, and doesn't mind it.
    tell: unsafe extern "system" fn(isize, *const HWND, u32, *const HWND, u32, *const RECT, *const SIZE, u32) -> HRESULT,
    one: unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT,
    mark: unsafe extern "system" fn(HWND, *mut Attribute) -> BOOL,
}

/// # Safety
/// `F` has to be what Windows has there.
unsafe fn as_it_is<F: Copy>(call: unsafe extern "system" fn() -> isize) -> F {
    const { assert!(std::mem::size_of::<F>() == std::mem::size_of::<usize>()) };
    std::mem::transmute_copy(&call)
}

fn calls() -> Option<Calls> {
    static CALLS: OnceLock<Option<Calls>> = OnceLock::new();
    *CALLS.get_or_init(|| {
        if sysinfo::windows_build().0 < sysinfo::WINDOWS_11 {
            return None;
        }
        // SAFETY: each is what Windows has under that name or number since Windows 11.
        unsafe {
            let dll = |name| LoadLibraryExW(name, None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok();
            let (dwm, user) = (dll(w!("dwmapi.dll"))?, dll(w!("user32.dll"))?);
            let number = |n: usize| GetProcAddress(dwm, PCSTR(n as *const u8));
            Some(Calls {
                many: as_it_is(number(163)?),
                tell: as_it_is(number(164)?),
                one: as_it_is(number(147)?),
                mark: as_it_is(GetProcAddress(user, s!("SetWindowCompositionAttribute"))?),
            })
        }
    })
}

/// Windows doesn't let us: everything is black instead.
static BLIND: AtomicBool = AtomicBool::new(false);

pub(crate) fn blind() -> bool {
    BLIND.load(Relaxed)
}

/// It can't be shown here (or can be tried again). True if that was known.
pub(crate) fn give_up(blind: bool) -> bool {
    BLIND.swap(blind, Relaxed) == blind
}

// ---- A pane's picture

/// What all panes are made with.
pub(crate) struct Maker {
    pub(crate) c: Compositor,
    device: IDCompositionDesktopDevice,
    _told: ITold,
}

impl Maker {
    pub(crate) unsafe fn new() -> Result<Maker> {
        calls().ok_or(E_NOTIMPL)?;
        let bridge = windows::core::factory::<Compositor, IBridge>()?;
        let (told, mut raw) = (ITold::from(Told), std::ptr::null_mut());
        bridge.compositor(std::ptr::null_mut(), told.as_raw(), &IDCompositionDesktopDevice::IID, &mut raw).ok()?;
        let device = IDCompositionDesktopDevice::from_raw(raw);
        Ok(Maker { c: device.cast()?, device, _told: told })
    }

    /// Nothing changes on the screen before this.
    pub(crate) unsafe fn commit(&self) -> Result<()> {
        self.device.Commit()
    }

    /// Hold bright places back, make colours stronger, blur.
    unsafe fn frost(&self) -> Result<IDCompositionGaussianBlurEffect> {
        let of = self.device.cast::<IDCompositionDevice3>()?;
        let table: Vec<f32> = (0..=16).map(|i| calm(i as f32 / 16.0)).collect();
        let held = of.CreateTableTransferEffect()?;
        held.SetRedTable(&table)?;
        held.SetGreenTable(&table)?;
        held.SetBlueTable(&table)?;
        let vivid = of.CreateColorMatrixEffect()?;
        for (from, row) in stronger().iter().enumerate() {
            for (to, v) in row.iter().enumerate() {
                vivid.SetMatrixElement2(from as i32, to as i32, *v)?;
            }
        }
        vivid.SetMatrixElement2(3, 3, 1.0)?;
        vivid.SetClampOutput(true)?;
        vivid.SetInput(0, &held, 0)?;
        let blur = of.CreateGaussianBlurEffect()?;
        blur.SetStandardDeviation2(BLUR)?;
        blur.SetBorderMode(windows::Win32::Graphics::Direct2D::Common::D2D1_BORDER_MODE_HARD)?; // no dark rim at the screen's edge
        blur.SetInput(0, &vivid, 0)?;
        Ok(blur)
    }
}

fn calm(v: f32) -> f32 {
    v / (1.0 + v)
}

/// What of red, green and blue (rows) goes into each of them.
fn stronger() -> [[f32; 3]; 3] {
    std::array::from_fn(|from| std::array::from_fn(|to| LIGHT[from] * (1.0 - VIVID) + if from == to { VIVID } else { 0.0 }))
}

/// A live picture of part of the screen: the windows, and the desktop under them.
struct Layers {
    all: IDCompositionVisual2,
    windows: isize,
    desktop: isize,
    /// Which part.
    of: RECT,
}

impl Drop for Layers {
    fn drop(&mut self) {
        for picture in [self.windows, self.desktop] {
            if picture != 0 {
                // SAFETY: made with this, not used again.
                let _ = unsafe { DwmUnregisterThumbnail(picture) };
            }
        }
    }
}

impl Layers {
    unsafe fn new(maker: &Maker, pane: HWND, window: HWND, of: RECT) -> Result<Layers> {
        let calls = calls().ok_or(E_NOTIMPL)?;
        let (mut raw, mut windows) = (std::ptr::null_mut(), 0);
        (calls.many)(pane, maker.device.as_raw(), &mut raw, &mut windows).ok()?;
        let front = IUnknown::from_raw(raw).cast::<IDCompositionVisual2>()?;
        let mut new = Layers { all: maker.device.CreateVisual()?.cast()?, windows, desktop: 0, of };
        tell(&calls, windows, &over(&stack(), pane, window), of).ok()?;
        new.all.AddVisual(&front, true, None)?;
        // Without Explorer there's no desktop.
        let (shell, mut raw) = (GetShellWindow(), std::ptr::null_mut());
        if !shell.is_invalid() && (calls.one)(pane, shell, 2, &desktop_part(shell, of), maker.device.as_raw(), &mut raw, &mut new.desktop).is_ok() {
            new.all.AddVisual(&IUnknown::from_raw(raw).cast::<IDCompositionVisual2>()?, false, &front)?;
        }
        new.all.SetEffect(&maker.frost()?)?;
        Ok(new)
    }
}

/// A pane's picture, with black over it.
pub(crate) struct View {
    pane: HWND,
    /// All of it: cut to shape, and as solid as the window over it.
    pub(crate) root: ContainerVisual,
    pub(crate) dark: SpriteVisual,
    layers: Layers,
    /// Where the pane was last.
    was: RECT,
    _target: DesktopWindowTarget,
}

impl Drop for View {
    fn drop(&mut self) {
        if let Ok(mut all) = SEEN.lock() {
            all.0.retain(|s| s.pane != self.pane.0 as isize);
        }
    }
}

impl View {
    /// For `pane`, right behind our `window`, which is at `place`.
    pub(crate) unsafe fn new(maker: &Maker, pane: HWND, window: HWND, place: RECT) -> Result<View> {
        let mut yes = BOOL(1);
        let _ = (calls().ok_or(E_NOTIMPL)?.mark)(pane, &mut Attribute { what: NOT_IN_PREVIEWS, data: (&raw mut yes).cast(), size: 4 });
        let layers = Layers::new(maker, pane, window, part(place, screen_of(place), AROUND))?;
        let target = maker.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(pane, false)?;
        let (root, dark) = (maker.c.CreateContainerVisual()?, maker.c.CreateSpriteVisual()?);
        dark.SetBrush(&maker.c.CreateColorBrushWithColor(windows::UI::Color { A: 255, R: 0, G: 0, B: 0 })?)?;
        let all = root.Children()?;
        all.InsertAtTop(&layers.all.cast::<Visual>()?)?;
        all.InsertAtTop(&dark)?;
        target.SetRoot(&root)?;
        let view = View { pane, root, dark, layers, was: place, _target: target };
        view.watched(window);
        view.aim(place)?;
        Ok(view)
    }

    unsafe fn watched(&self, window: HWND) {
        NOTCH.store(window::NOTCH_HWND.with(|h| h.get()), Relaxed);
        let start = {
            let Ok(mut all) = SEEN.lock() else { return };
            let new = Seen { pane: self.pane.0 as isize, window: window.0 as isize, picture: self.layers.windows, of: self.layers.of };
            match all.0.iter_mut().find(|s| s.pane == new.pane) {
                Some(old) => *old = new,
                None => all.0.push(new),
            }
            !std::mem::replace(&mut all.1, true)
        };
        // SAFETY: nothing but messages and Windows' own calls.
        if start && std::thread::Builder::new().name("behind".into()).spawn(|| unsafe { watch() }).is_err() {
            SEEN.lock().map(|mut s| s.1 = false).unwrap_or_default();
        }
        stir();
    }

    /// `window` has been moved up or down: what's behind it now is seen at once. `watch` would only
    /// tell it later, and until then what was behind it before shows, which may be covered now.
    pub(crate) unsafe fn look(&self, window: HWND) {
        if let Some(calls) = calls() {
            let _ = tell(&calls, self.layers.windows, &over(&stack(), self.pane, window), self.layers.of);
        }
    }

    unsafe fn aim(&self, place: RECT) -> Result<()> {
        self.layers.all.SetOffsetX2((self.layers.of.left - place.left) as f32)?;
        self.layers.all.SetOffsetY2((self.layers.of.top - place.top) as f32)
    }

    /// The pane goes to `place`.
    pub(crate) unsafe fn follow(&mut self, maker: &Maker, window: HWND, place: RECT) -> Result<()> {
        let screen = screen_of(place);
        let need = part(place, screen, AROUND);
        if !holds(self.layers.of, need) {
            let moves = size(place) == size(self.was) && place != self.was;
            let new = next(self.layers.of, need, screen, moves);
            if size(new) == size(self.layers.of) {
                tell(&calls().ok_or(E_NOTIMPL)?, self.layers.windows, &over(&stack(), self.pane, window), new).ok()?;
                if self.layers.desktop != 0 {
                    let _ = DwmUpdateThumbnailProperties(self.layers.desktop, &desktop_part(GetShellWindow(), new));
                }
                self.layers.of = new;
            } else {
                let layers = Layers::new(maker, self.pane, window, new)?;
                let all = self.root.Children()?;
                all.InsertAtBottom(&layers.all.cast::<Visual>()?)?;
                all.Remove(&self.layers.all.cast::<Visual>()?)?;
                self.layers = layers;
            }
            self.watched(window);
        }
        self.was = place;
        self.aim(place)
    }
}

fn size(r: RECT) -> (i32, i32) {
    (r.right - r.left, r.bottom - r.top)
}

/// Which part of the `screen` to show once `now` doesn't hold all there's `need` for: as large a one
/// if that will do, as making another takes longer. For a window that `moves`, more than it needs
/// now, or each step would take another.
fn next(now: RECT, need: RECT, screen: RECT, moves: bool) -> RECT {
    let more = if moves { AHEAD } else { 0 };
    let side = |now: i32, a: i32, b: i32, from: i32, to: i32| {
        let n = if b - a <= now && (!moves || now >= (b - a + more).min(to - from)) { now } else { b - a + 2 * more }.min(to - from);
        let a = (a - (n - (b - a)) / 2).clamp(from, to - n);
        (a, a + n)
    };
    let (w, h) = size(now);
    let (x, y) = (side(w, need.left, need.right, screen.left, screen.right), side(h, need.top, need.bottom, screen.top, screen.bottom));
    RECT { left: x.0, top: y.0, right: x.1, bottom: y.1 }
}

/// The screen a window is on, or all of them if it's on two.
unsafe fn screen_of(place: RECT) -> RECT {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let known = GetMonitorInfoW(MonitorFromRect(&place, MONITOR_DEFAULTTONEAREST), &mut info).as_bool();
    if known && holds(info.rcMonitor, place) {
        return info.rcMonitor;
    }
    let [x, y, w, h] = [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| GetSystemMetrics(m));
    RECT { left: x, top: y, right: x + w, bottom: y + h }
}

fn holds(all: RECT, one: RECT) -> bool {
    all.left <= one.left && all.top <= one.top && all.right >= one.right && all.bottom >= one.bottom
}

/// `place` and `more` on every side of it, as far as there's a screen; never nothing.
fn part(place: RECT, screen: RECT, more: i32) -> RECT {
    let side = |a: i32, b: i32, from: i32, to: i32| {
        let a = (a - more).clamp(from, to - 1);
        (a, (b + more).clamp(a + 1, to))
    };
    let (x, y) = (side(place.left, place.right, screen.left, screen.right), side(place.top, place.bottom, screen.top, screen.bottom));
    RECT { left: x.0, top: y.0, right: x.1, bottom: y.1 }
}

/// That part of the desktop's window.
unsafe fn desktop_part(shell: HWND, of: RECT) -> DWM_THUMBNAIL_PROPERTIES {
    let mut d = RECT::default();
    let _ = GetWindowRect(shell, &mut d);
    DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY | DEEP,
        rcDestination: RECT { left: 0, top: 0, right: of.right - of.left, bottom: of.bottom - of.top },
        rcSource: RECT { left: of.left - d.left, top: of.top - d.top, right: of.right - d.left, bottom: of.bottom - d.top },
        opacity: 255,
        fVisible: true.into(),
        fSourceClientAreaOnly: false.into(),
    }
}

unsafe fn tell(calls: &Calls, picture: isize, without: &[HWND], of: RECT) -> HRESULT {
    let size = SIZE { cx: of.right - of.left, cy: of.bottom - of.top };
    (calls.tell)(picture, std::ptr::null(), 0, without.as_ptr(), without.len() as u32, &of, &size, 1)
}

// ---- What moves back there

/// A window that's shown, where, and whether it has been made too clear to see.
type Placed = (isize, (i32, i32, i32, i32), bool);

/// All of them, the topmost first.
unsafe fn stack() -> Vec<Placed> {
    extern "system" fn each(hwnd: HWND, out: LPARAM) -> BOOL {
        // SAFETY: `out` is the list below, there for the whole call.
        unsafe {
            if IsWindowVisible(hwnd).as_bool() {
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                let (mut alpha, mut how) = (255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
                let layered = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32).contains(WS_EX_LAYERED);
                let clear = layered && GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut how)).is_ok() && how.contains(LWA_ALPHA) && alpha < 8;
                (*(out.0 as *mut Vec<Placed>)).push((hwnd.0 as isize, (r.left, r.top, r.right, r.bottom), clear));
            }
        }
        true.into()
    }
    let mut all: Vec<Placed> = Vec::new();
    let _ = EnumWindows(Some(each), LPARAM(&raw mut all as isize));
    all
}

/// What may not be in the picture behind `window`: itself, its pane, all that's over them, and what
/// nobody can see.
fn over(stack: &[Placed], pane: HWND, window: HWND) -> Vec<HWND> {
    let (pane, window) = (pane.0 as isize, window.0 as isize);
    let last = stack.iter().rposition(|w| w.0 == pane || w.0 == window).map_or(0, |i| i + 1);
    let more = stack.iter().enumerate().filter(|(i, w)| (*i < last || w.2) && w.0 != pane && w.0 != window).map(|(_, w)| w.0);
    [pane, window].into_iter().chain(more).map(|w| HWND(w as *mut _)).collect()
}

#[derive(Clone, Copy, PartialEq)]
struct Seen {
    pane: isize,
    window: isize,
    picture: isize,
    of: RECT,
}

/// The pictures there are, and whether the thread is.
static SEEN: Mutex<(Vec<Seen>, bool)> = Mutex::new((Vec::new(), false));
static THREAD: AtomicU32 = AtomicU32::new(0);
/// Who hears that all has to be made again.
static NOTCH: AtomicIsize = AtomicIsize::new(0);

/// Something moved: look now.
pub(crate) fn stir() {
    let thread = THREAD.load(Relaxed);
    if thread != 0 {
        // SAFETY: a message without anything in it, to a thread of ours.
        let _ = unsafe { PostThreadMessageW(thread, WM_BEHIND, WPARAM(0), LPARAM(0)) };
    }
}

/// Tell Windows again whenever a window behind the glass isn't where it was.
unsafe fn watch() {
    let mut msg = MSG::default();
    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // so messages can be posted to it
    THREAD.store(GetCurrentThreadId(), Relaxed);
    let Some(calls) = calls() else { return };
    let (mut last, mut quick, shell) = ((Vec::new(), Vec::new()), Instant::now() + AFTER, GetShellWindow());
    let mut again = false;
    loop {
        let seen = {
            let Ok(mut all) = SEEN.lock() else { return };
            if all.0.is_empty() {
                // Under the lock: whoever makes one from now on starts another thread.
                all.1 = false;
                THREAD.store(0, Relaxed);
                return;
            }
            all.0.clone()
        };
        let shown: Vec<Seen> = seen.into_iter().filter(|s| IsWindowVisible(HWND(s.pane as *mut _)).as_bool()).collect();
        if !shown.is_empty() {
            let now = (stack(), shown);
            if now != last {
                for s in &now.1 {
                    let _ = tell(&calls, s.picture, &over(&now.0, HWND(s.pane as *mut _), HWND(s.window as *mut _)), s.of);
                }
                (last, quick) = (now, Instant::now() + AFTER);
            }
            // Another Explorer has another desktop.
            let there = GetShellWindow();
            if !again && !there.is_invalid() && there != shell {
                again = true;
                let _ = PostMessageW(Some(HWND(NOTCH.load(Relaxed) as *mut _)), WM_BEHIND, WPARAM(1), LPARAM(0));
            }
        }
        let wait = if last.1.is_empty() && games::resting() { ASLEEP } else if Instant::now() < quick { QUICK } else { SLOW };
        MsgWaitForMultipleObjectsEx(None, wait, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            if msg.message == WM_BEHIND {
                quick = Instant::now() + AFTER;
            }
            DispatchMessageW(&msg);
        }
    }
}

#[cfg(test)]
#[path = "tests/behind.rs"]
mod tests;
