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
//! - Each time it's told, it's put together anew, and for a frame some or all of the windows aren't in
//!   it: what's covered shows, or nothing. So one that can be seen is never told anything. Once
//!   something in it has changed (`watch`), another is made under it, and it goes when that's there.
//! - Now and then it isn't there for a frame, whatever we do, mostly as its pane opens: what's right
//!   behind shows sharp and bright. So there's a plain colour under it, about what it would be.
//! - It has the windows that are named, or, if none are, all but those named the other way. With only
//!   those to show named, a window that isn't always on top was in its own glass (found 27 Dec 2026:
//!   Settings' switches had a green shimmer around them): so both are always named. Those made clear, like Windows' taskbar under our dock, would be in it as if they weren't. The
//!   desktop never is, and lies under it as a picture of its own.
//! - Windows' documented ways (CreateHostBackdropBrush, DWMWA_SYSTEMBACKDROP_TYPE) are black or
//!   plain grey for windows that never come to the front, whatever Transparency effects says.

use super::*;
use liquid::{Eyes, Gpu};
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

/// Posted to the notch. WPARAM 0: there can't be any glass; 1: all of it has to be made again; 2:
/// something behind it has changed; 3: there's another picture for Liquid; 4: the graphics card is ready for it.
pub(crate) const WM_BEHIND: u32 = WM_APP + 23;

/// A new picture is there after so long, at the latest.
const THERE: Duration = Duration::from_millis(50);

/// A picture that's quite solid would keep Windows from drawing the colour under it, also when the
/// picture isn't there.
const ALMOST: f32 = 0.99;

/// While windows move, and for a while after, ms; and in between, for what nobody told us of.
const QUICK: u32 = 15;
const AFTER: Duration = Duration::from_millis(500);
const SLOW: u32 = 320;
/// In game mode, with nothing of ours to be seen, it only waits to be stirred.
const ASLEEP: u32 = 60_000;

/// The blur, px, as it is unless it's set otherwise (`glass::blur`); a picture goes this much further than what it's
/// for, as the blur reaches there.
pub(crate) const BLUR: f32 = 21.0;
/// All of the screen needs more, or lines of text are left as stripes.
const BLUR_ALL: f32 = 56.0;
const AROUND: i32 = 64;
/// The notch opens faster than another picture comes: for Liquid there's one from the start that's enough for the open
/// card, design px across and away from the edge.
const OPENS: (f32, f32) = (260.0, 470.0);
/// This much further if its window is on the move.
const AHEAD: i32 = 200;
/// Bright places are held back, so white words can be read over them: `v / (1 + v)`. Then colours
/// this much stronger.
pub(crate) const VIVID: f32 = 2.27;
const LIGHT: [f32; 3] = [0.21, 0.72, 0.07];

/// How far a picture has to go beyond its window.
fn around() -> i32 {
    AROUND.max((3.0 * glass::blur()).ceil() as i32)
}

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
    unsafe fn frost(&self, blurred: f32, vivid_now: f32) -> Result<IDCompositionGaussianBlurEffect> {
        let of = self.device.cast::<IDCompositionDevice3>()?;
        let table: Vec<f32> = (0..=16).map(|i| calm(i as f32 / 16.0)).collect();
        let held = of.CreateTableTransferEffect()?;
        held.SetRedTable(&table)?;
        held.SetGreenTable(&table)?;
        held.SetBlueTable(&table)?;
        let vivid = of.CreateColorMatrixEffect()?;
        for (from, row) in stronger(vivid_now).iter().enumerate() {
            for (to, v) in row.iter().enumerate() {
                vivid.SetMatrixElement2(from as i32, to as i32, *v)?;
            }
        }
        vivid.SetMatrixElement2(3, 3, 1.0)?;
        vivid.SetClampOutput(true)?;
        vivid.SetInput(0, &held, 0)?;
        let blur = of.CreateGaussianBlurEffect()?;
        blur.SetStandardDeviation2(blurred)?;
        blur.SetBorderMode(windows::Win32::Graphics::Direct2D::Common::D2D1_BORDER_MODE_HARD)?; // no dark rim at the screen's edge
        blur.SetInput(0, &vivid, 0)?;
        Ok(blur)
    }
}

fn calm(v: f32) -> f32 {
    v / (1.0 + v)
}

/// A colour as `frost` makes it.
fn frosted(c: [f32; 3]) -> [f32; 3] {
    let (held, m) = (c.map(calm), stronger(glass::vivid()));
    std::array::from_fn(|to| (0..3).map(|from| held[from] * m[from][to]).sum::<f32>().clamp(0.0, 1.0))
}

/// What's on the screen there now, on the whole.
unsafe fn mean(of: RECT) -> Option<[f32; 3]> {
    const EACH: usize = 7; // enough of them
    let px = desk::part_of_screen(of.left, of.top, of.right - of.left, of.bottom - of.top)?;
    let some: Vec<u32> = px.into_iter().step_by(EACH).collect();
    Some([16, 8, 0].map(|shift| some.iter().map(|p| (p >> shift & 0xFF) as f32).sum::<f32>() / some.len().max(1) as f32 / 255.0))
}

/// What of red, green and blue (rows) goes into each of them.
fn stronger(vivid: f32) -> [[f32; 3]; 3] {
    std::array::from_fn(|from| std::array::from_fn(|to| LIGHT[from] * (1.0 - vivid) + if from == to { vivid } else { 0.0 }))
}

/// A live picture of part of the screen: the windows, and the desktop under them.
struct Layers {
    all: IDCompositionVisual2,
    windows: isize,
    desktop: isize,
    /// Which part.
    of: RECT,
    /// What it was told is there.
    told: Vec<Placed>,
    /// Liquid looks at it itself.
    eyes: Option<Eyes>,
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
    /// `gpu`: its picture is for Liquid as well.
    unsafe fn new(maker: &Maker, gpu: Option<&Gpu>, pane: HWND, window: HWND, of: RECT, blurred: f32, vivid: f32) -> Result<Layers> {
        let calls = calls().ok_or(E_NOTIMPL)?;
        let (mut raw, mut windows) = (std::ptr::null_mut(), 0);
        (calls.many)(pane, maker.device.as_raw(), &mut raw, &mut windows).ok()?;
        let front = IUnknown::from_raw(raw).cast::<IDCompositionVisual2>()?;
        let stack = stack();
        let told = under(&stack, pane, window, of, over_strip(window));
        let mut new = Layers { all: maker.device.CreateVisual()?.cast()?, windows, desktop: 0, of, told, eyes: None };
        tell(&calls, windows, &new.told, &stack, of).ok()?;
        // What's looked at has a size, and nothing done to it yet.
        let on = match gpu {
            Some(_) => {
                let eye: IDCompositionVisual2 = maker.device.CreateVisual()?.cast()?;
                eye.cast::<Visual>()?.SetSize(Vector2 { X: (of.right - of.left) as f32, Y: (of.bottom - of.top) as f32 })?;
                new.all.AddVisual(&eye, true, None)?;
                eye
            }
            None => new.all.clone(),
        };
        on.AddVisual(&front, true, None)?;
        // Without Explorer there's no desktop.
        let (shell, mut raw) = (GetShellWindow(), std::ptr::null_mut());
        if !shell.is_invalid() && (calls.one)(pane, shell, 2, &desktop_part(shell, of), maker.device.as_raw(), &mut raw, &mut new.desktop).is_ok() {
            on.AddVisual(&IUnknown::from_raw(raw).cast::<IDCompositionVisual2>()?, false, &front)?;
        }
        new.all.SetEffect(&maker.frost(blurred, vivid)?)?;
        if let Some(gpu) = gpu {
            new.eyes = Eyes::new(gpu, &on.cast()?, size(of), came).ok();
            glass::looked(new.eyes.is_some());
        }
        new.all.cast::<IDCompositionVisual3>()?.SetOpacity2(ALMOST)?;
        Ok(new)
    }
}

/// A live picture of one window, for wall.rs: `from` of it, `size` large. Its number is to be forgotten
/// (DwmUnregisterThumbnail) when it goes.
pub(crate) unsafe fn picture(maker: &Maker, on: HWND, window: HWND, from: RECT, size: (i32, i32)) -> Result<(Visual, isize)> {
    let how = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY | DEEP,
        rcDestination: RECT { left: 0, top: 0, right: size.0, bottom: size.1 },
        rcSource: from,
        opacity: 255,
        fVisible: true.into(),
        fSourceClientAreaOnly: false.into(),
    };
    let (mut raw, mut number) = (std::ptr::null_mut(), 0);
    (calls().ok_or(E_NOTIMPL)?.one)(on, window, 2, &how, maker.device.as_raw(), &mut raw, &mut number).ok()?;
    let around = maker.device.CreateVisual()?;
    around.AddVisual(&IUnknown::from_raw(raw).cast::<IDCompositionVisual2>()?, true, None)?;
    Ok((around.cast()?, number))
}

/// What a layered window of ours has drawn, to go on another as part of what's shown there: `part` of it.
/// The window itself is cloaked, and only there to be drawn on.
pub(crate) unsafe fn drawn_on(maker: &Maker, sheet: HWND, part: D2D_RECT_F) -> Result<Visual> {
    let (all, around) = (maker.device.CreateVisual()?, maker.device.CreateVisual()?);
    all.SetContent(&maker.device.CreateSurfaceFromHwnd(sheet)?)?;
    all.SetClip2(&part)?;
    all.SetOffsetX2(-part.left)?;
    all.SetOffsetY2(-part.top)?;
    around.AddVisual(&all, true, None)?;
    around.cast()
}

/// All that's behind `pane`, which isn't there yet, frosted.
pub(crate) struct Frost(Layers);

impl Frost {
    pub(crate) unsafe fn new(maker: &Maker, pane: HWND, of: RECT) -> Result<Frost> {
        Ok(Frost(Layers::new(maker, None, pane, pane, of, BLUR_ALL, VIVID)?))
    }

    pub(crate) fn visual(&self) -> Result<Visual> {
        self.0.all.cast()
    }
}

/// `pane` may have pictures on it.
pub(crate) unsafe fn mark(pane: HWND) {
    let mut yes = BOOL(1);
    if let Some(calls) = calls() {
        let _ = (calls.mark)(pane, &mut Attribute { what: NOT_IN_PREVIEWS, data: (&raw mut yes).cast(), size: 4 });
    }
}

/// A pane's picture, with black over it.
pub(crate) struct View {
    pane: HWND,
    /// All of it: cut to shape, and as solid as the window over it.
    pub(crate) root: ContainerVisual,
    pub(crate) dark: SpriteVisual,
    /// About the picture's colour, under it.
    pub(crate) base: SpriteVisual,
    layers: Layers,
    /// Those before it, over it until it's there.
    before: Vec<(Layers, Instant)>,
    /// Where the pane was last.
    was: RECT,
    /// Liquid, over all that.
    pub(crate) poured: Option<Poured>,
    _target: DesktopWindowTarget,
}

/// Our own glass, made of the picture instead of Windows' frost.
pub(crate) struct Poured {
    pub(crate) glass: liquid::Glass,
    over: IDCompositionVisual2,
    /// Which part of the screen it has a picture of, and the how manieth that is.
    pub(crate) of: RECT,
    pub(crate) nth: u32,
}

static CAME: AtomicBool = AtomicBool::new(false);

/// There's another picture. (On a thread of Windows'.)
fn came() {
    if !CAME.swap(true, Relaxed) {
        // SAFETY: a message without anything in it, to a window of ours.
        let _ = unsafe { PostMessageW(Some(HWND(NOTCH.load(Relaxed) as *mut _)), WM_BEHIND, WPARAM(3), LPARAM(0)) };
    }
}

/// They're being looked at now.
pub(crate) fn seen() {
    CAME.store(false, Relaxed);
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
    pub(crate) unsafe fn new(maker: &Maker, gpu: Option<&Gpu>, pane: HWND, window: HWND, place: RECT) -> Result<View> {
        mark(pane);
        NOTCH.store(window::NOTCH_HWND.with(|h| h.get()), Relaxed);
        let layers = Layers::new(maker, gpu, pane, window, roomy(window, place, gpu.is_some()), glass::blur(), glass::vivid())?;
        let target = maker.c.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(pane, false)?;
        let (root, dark) = (maker.c.CreateContainerVisual()?, maker.c.CreateSpriteVisual()?);
        dark.SetBrush(&maker.c.CreateColorBrushWithColor(windows::UI::Color { A: 255, R: 0, G: 0, B: 0 })?)?;
        // There's next to nothing on its window yet, so that's what will be behind it.
        let base = maker.c.CreateSpriteVisual()?;
        if let Some([r, g, b]) = mean(part(place, screen_of(place), 0)).map(|c| frosted(c).map(|v| (v * 255.0) as u8)) {
            base.SetBrush(&maker.c.CreateColorBrushWithColor(windows::UI::Color { A: 255, R: r, G: g, B: b })?)?;
        }
        let all = root.Children()?;
        all.InsertAtTop(&base)?;
        all.InsertAtTop(&layers.all.cast::<Visual>()?)?;
        all.InsertAtTop(&dark)?;
        target.SetRoot(&root)?;
        let view = View { pane, root, dark, base, layers, before: Vec::new(), was: place, poured: None, _target: target };
        view.watched(window);
        view.aim(place)?;
        Ok(view)
    }

    unsafe fn watched(&self, window: HWND) {
        NOTCH.store(window::NOTCH_HWND.with(|h| h.get()), Relaxed);
        let start = {
            let Ok(mut all) = SEEN.lock() else { return };
            let new = Seen { pane: self.pane.0 as isize, window: window.0 as isize, of: self.layers.of, strips: over_strip(window), told: self.layers.told.clone() };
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

    /// `window` has been moved up or down: what's behind it now is seen at once. What was behind it
    /// before may be covered now, so that isn't what stays until then.
    pub(crate) unsafe fn look(&mut self, window: HWND) {
        let (stack, of) = (stack(), self.layers.of);
        let now = under(&stack, self.pane, window, of, over_strip(window));
        if let Some(eyes) = self.layers.eyes.as_mut().filter(|_| now != self.layers.told) {
            eyes.wait();
        }
        if let Some(calls) = calls().filter(|_| now != self.layers.told) {
            let _ = tell(&calls, self.layers.windows, &now, &stack, of);
            self.layers.told = now;
            self.watched(window);
        }
    }

    /// Something behind it may have changed. True if it has, and another picture is on its way.
    pub(crate) unsafe fn renew(&mut self, maker: &Maker, window: HWND) -> Result<bool> {
        let of = self.layers.of;
        // Nobody sees Liquid's: it's told at once, and not looked at until it's all there again.
        if let Some(eyes) = &self.layers.eyes {
            if eyes.waits() {
                return Ok(false);
            }
            let was = self.layers.told.clone();
            self.look(window);
            return Ok(self.layers.told != was);
        }
        if !self.before.is_empty() || under(&stack(), self.pane, window, of, over_strip(window)) == self.layers.told {
            return Ok(false); // the next look sees it, once that's through
        }
        self.replace(maker, None, window, of)?;
        self.aim(self.was)?;
        Ok(true)
    }

    /// Another picture, of this part of the screen, under the one there is.
    unsafe fn replace(&mut self, maker: &Maker, gpu: Option<&Gpu>, window: HWND, of: RECT) -> Result<()> {
        let layers = Layers::new(maker, gpu, self.pane, window, of, glass::blur(), glass::vivid())?;
        self.root.Children()?.InsertAbove(&layers.all.cast::<Visual>()?, &self.base)?;
        self.before.push((std::mem::replace(&mut self.layers, layers), Instant::now()));
        self.watched(window);
        Ok(())
    }

    unsafe fn aim(&self, place: RECT) -> Result<()> {
        for layers in self.before.iter().map(|b| &b.0).chain([&self.layers]) {
            layers.all.SetOffsetX2((layers.of.left - place.left) as f32)?;
            layers.all.SetOffsetY2((layers.of.top - place.top) as f32)?;
        }
        Ok(())
    }

    /// Take away what isn't needed any more. True while there's some of it left.
    pub(crate) unsafe fn tidy(&mut self, maker: &Maker) -> bool {
        let (all, n) = (self.root.Children(), self.before.len());
        self.before.retain(|(layers, since)| {
            let stays = since.elapsed() < THERE;
            if let (false, Ok(all), Ok(old)) = (stays, &all, layers.all.cast::<Visual>()) {
                let _ = all.Remove(&old);
            }
            stays
        });
        if self.before.len() < n {
            let _ = maker.commit();
        }
        !self.before.is_empty() || self.layers.eyes.as_ref().is_some_and(Eyes::waits)
    }

    /// Liquid's next picture, if there's one. True if so.
    pub(crate) unsafe fn sees(&mut self, maker: &Maker, gpu: &Gpu) -> Result<bool> {
        let Some(picture) = self.layers.eyes.as_mut().and_then(|e| e.look()) else { return Ok(false) };
        if self.poured.is_none() {
            let (w, h) = size(self.was);
            let glass = liquid::Glass::new(gpu, (w.max(1) as u32, h.max(1) as u32))?;
            let over: IDCompositionVisual2 = maker.device.CreateVisual()?.cast()?;
            over.SetContent(glass.content())?;
            self.root.Children()?.InsertBelow(&over.cast::<Visual>()?, &self.dark)?;
            self.poured = Some(Poured { glass, over, of: self.layers.of, nth: 0 });
        }
        if let Some(p) = &mut self.poured {
            p.glass.see(gpu, &picture)?;
            (p.of, p.nth) = (self.layers.of, p.nth.wrapping_add(1));
            if p.nth == 1 {
                self.layers.all.SetEffect(None::<&IDCompositionEffect>)?; // it's covered: Windows needn't blur it any more
            }
        }
        Ok(true)
    }

    /// How closely it has to look.
    pub(crate) fn watch(&mut self, how: liquid::Watch) {
        if let Some(eyes) = &mut self.layers.eyes {
            eyes.watch(how);
        }
    }

    /// Only this part of the screen, and so many px around it, is of interest to Liquid.
    pub(crate) fn only(&mut self, part: RECT, more: i32) {
        let of = self.layers.of;
        if let Some(eyes) = &mut self.layers.eyes {
            eyes.only([part.left - more - of.left, part.top - more - of.top, part.right + more - of.left, part.bottom + more - of.top]);
        }
    }

    /// Does it look for Liquid?
    pub(crate) fn looks(&self) -> bool {
        self.layers.eyes.is_some()
    }

    /// The graphics card is ready: another picture, one that can be looked at.
    pub(crate) unsafe fn open_eyes(&mut self, maker: &Maker, gpu: &Gpu, window: HWND) -> Result<()> {
        self.replace(maker, Some(gpu), window, roomy(window, self.was, true))?;
        self.aim(self.was)
    }

    /// It can't be seen, or the card is gone: Windows' own frost again, which costs nothing hidden.
    pub(crate) unsafe fn close_eyes(&mut self, maker: &Maker) {
        if let (Some(p), Ok(all)) = (self.poured.take(), self.root.Children()) {
            let _ = p.over.cast::<Visual>().and_then(|v| all.Remove(&v));
        }
        self.layers.eyes = None;
        let _ = self.refrost(maker);
    }

    /// The blur or the colours were set otherwise.
    pub(crate) unsafe fn refrost(&self, maker: &Maker) -> Result<()> {
        if self.poured.is_none() {
            self.layers.all.SetEffect(&maker.frost(glass::blur(), glass::vivid())?)?;
        }
        Ok(())
    }

    /// The pane goes to `place`.
    pub(crate) unsafe fn follow(&mut self, maker: &Maker, gpu: Option<&Gpu>, window: HWND, place: RECT) -> Result<()> {
        let screen = screen_of(place);
        let need = part(place, screen, around());
        if !holds(self.layers.of, need) {
            let moves = size(place) == size(self.was) && place != self.was;
            self.replace(maker, gpu.filter(|_| self.looks()), window, next(self.layers.of, need, screen, moves))?;
        }
        self.was = place;
        self.aim(place)
    }
}

/// Which part of the screen a new picture has.
unsafe fn roomy(window: HWND, place: RECT, looks: bool) -> RECT {
    let screen = screen_of(place);
    let mut to = part(place, screen, around());
    if looks && window.0 as isize == NOTCH.load(Relaxed) {
        let s = GetDpiForWindow(window) as f32 / 96.0;
        let (x, y) = ((OPENS.0 * s) as i32, (OPENS.1 * s) as i32);
        let (x, y) = if size(place).0 >= size(place).1 { (x, y) } else { (y, x) }; // on a side it opens that way
        to = part(RECT { left: place.left - x, top: place.top - y, right: place.right + x, bottom: place.bottom + y }, screen, 0);
    }
    to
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
pub(crate) unsafe fn screen_of(place: RECT) -> RECT {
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

/// It's to show these windows, of all there are.
unsafe fn tell(calls: &Calls, picture: isize, these: &[Placed], all: &[Placed], of: RECT) -> HRESULT {
    let size = SIZE { cx: of.right - of.left, cy: of.bottom - of.top };
    let names = |of: &[Placed], these: &[Placed]| of.iter().filter(|w| these.iter().all(|t| t.0 != w.0)).map(|w| HWND(w.0 as *mut _)).collect::<Vec<_>>();
    // All others are named as well: or the window over the pane is in it, where it isn't one that's always on top, and
    // what's bright in it shimmers through.
    let (with, without) = (names(these, &[]), names(all, these));
    let list = |l: &[HWND]| if l.is_empty() { std::ptr::null() } else { l.as_ptr() };
    let say = |with: &[HWND], without: &[HWND]| (calls.tell)(picture, list(with), with.len() as u32, list(without), without.len() as u32, &of, &size, 1);
    let done = say(&with, &without);
    // Should a Windows not take both. (None to show would mean every one: then it's all but every one.)
    if done.is_err() && !with.is_empty() { say(&with, &[]) } else { done }
}

// ---- What moves back there

/// What a window is to what's over it.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Seen,
    /// The same, and nothing shines through it: it's maximised, and draws all of itself the plain way. Told apart for Liquid
    /// alone, which has work with each picture; Acrylic is as it was.
    Solid,
    /// The colours behind our bar or dock (`Desk::strip`): only those lie over them, and the notch.
    /// They come and go as a menu opens, which would make its picture anew right then.
    Strip,
    /// Nothing to look at: made too clear to see, kept off the screen by Windows, the desktop (a
    /// picture of its own), or one of ours that's always on top, and only ever beside the others.
    Nothing,
}

/// A window that's shown, where, and what it is.
type Placed = (isize, (i32, i32, i32, i32), Kind);

/// All of them, the topmost first.
unsafe fn stack() -> Vec<Placed> {
    extern "system" fn each(hwnd: HWND, out: LPARAM) -> BOOL {
        let solid = glass::liquid();
        // SAFETY: `out` is the list below, there for the whole call.
        unsafe {
            if IsWindowVisible(hwnd).as_bool() {
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                let (mut alpha, mut how) = (255, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
                let layered = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32).contains(WS_EX_LAYERED);
                let clear = layered && GetLayeredWindowAttributes(hwnd, None, Some(&mut alpha), Some(&mut how)).is_ok() && how.contains(LWA_ALPHA) && alpha < 8;
                let (mut cloaked, mut class) = (0u32, [0u16; 20]);
                let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
                let n = GetClassNameW(hwnd, &mut class).max(0) as usize;
                let one_of = |all: &[PCWSTR]| all.iter().any(|c| class[..n] == *c.as_wide());
                let kind = if clear || cloaked != 0 || one_of(&[w!("Progman"), w!("WorkerW"), w!("OpenNotchGlass"), w!("OpenNotchWindow"), w!("OpenNotchShadow"), w!("OpenNotchBar"), w!("OpenNotchDock"), w!("OpenNotchMenu")]) {
                    Kind::Nothing
                } else if one_of(&[w!("OpenNotchBarStrip"), w!("OpenNotchStrip")]) {
                    Kind::Strip
                } else if solid && !layered && IsZoomed(hwnd).as_bool() && !WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32).contains(WS_EX_NOREDIRECTIONBITMAP) {
                    Kind::Solid
                } else {
                    Kind::Seen
                };
                (*(out.0 as *mut Vec<Placed>)).push((hwnd.0 as isize, (r.left, r.top, r.right, r.bottom), kind));
            }
        }
        true.into()
    }
    let mut all: Vec<Placed> = Vec::new();
    let _ = EnumWindows(Some(each), LPARAM(&raw mut all as isize));
    all
}

/// Is it one of those that lie over a strip?
unsafe fn over_strip(window: HWND) -> bool {
    let mut class = [0u16; 20];
    let n = GetClassNameW(window, &mut class).max(0) as usize;
    [w!("OpenNotchBar"), w!("OpenNotchDock"), w!("OpenNotchWindow")].iter().any(|c| class[..n] == *c.as_wide())
}

/// What's in the picture behind `window` of this part of the screen: what's under it and its pane
/// there, and can be seen. Strips as well?
fn under(stack: &[Placed], pane: HWND, window: HWND, of: RECT, strips: bool) -> Vec<Placed> {
    let (pane, window) = (pane.0 as isize, window.0 as isize);
    let last = stack.iter().rposition(|w| w.0 == pane || w.0 == window).map_or(0, |i| i + 1);
    let there = |r: (i32, i32, i32, i32)| r.0 < of.right && r.2 > of.left && r.1 < of.bottom && r.3 > of.top;
    let all = |r: (i32, i32, i32, i32)| r.0 <= of.left && r.2 >= of.right && r.1 <= of.top && r.3 >= of.bottom;
    let mut seen: Vec<Placed> = Vec::new();
    for w in stack[last..].iter().filter(|w| (matches!(w.2, Kind::Seen | Kind::Solid) || strips && w.2 == Kind::Strip) && there(w.1)) {
        seen.push(*w);
        // What's under one that covers all of it can't be seen: a film there would have the picture made anew all the time.
        if w.2 == Kind::Solid && all(w.1) {
            break;
        }
    }
    seen
}

#[derive(Clone, PartialEq)]
struct Seen {
    pane: isize,
    window: isize,
    of: RECT,
    strips: bool,
    told: Vec<Placed>,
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

/// Say so whenever a window behind the glass isn't where it was.
unsafe fn watch() {
    let mut msg = MSG::default();
    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // so messages can be posted to it
    THREAD.store(GetCurrentThreadId(), Relaxed);
    let (mut last, mut quick, shell) = (Vec::new(), Instant::now() + AFTER, GetShellWindow());
    let mut again = false;
    loop {
        let (mut any, mut other) = (false, false);
        {
            let Ok(mut all) = SEEN.lock() else { return };
            if all.0.is_empty() {
                // Under the lock: whoever makes one from now on starts another thread.
                all.1 = false;
                THREAD.store(0, Relaxed);
                return;
            }
            let mut stacked = None;
            for s in all.0.iter().filter(|s| IsWindowVisible(HWND(s.pane as *mut _)).as_bool()) {
                any = true;
                other |= under(stacked.get_or_insert_with(|| stack()), HWND(s.pane as *mut _), HWND(s.window as *mut _), s.of, s.strips) != s.told;
            }
            if let Some(now) = stacked.filter(|now| *now != last) {
                (last, quick) = (now, Instant::now() + AFTER);
            }
        }
        if other {
            let _ = PostMessageW(Some(HWND(NOTCH.load(Relaxed) as *mut _)), WM_BEHIND, WPARAM(2), LPARAM(0));
        }
        if any {
            // Another Explorer has another desktop.
            let there = GetShellWindow();
            if !again && !there.is_invalid() && there != shell {
                again = true;
                let _ = PostMessageW(Some(HWND(NOTCH.load(Relaxed) as *mut _)), WM_BEHIND, WPARAM(1), LPARAM(0));
            }
        }
        let wait = if !any && games::resting() { ASLEEP } else if Instant::now() < quick { QUICK } else { SLOW };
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
