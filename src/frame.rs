//! Frame pacing and the drawing surface: the message loop (idle until something happens,
//! one frame per screen refresh while animating), waiting for the monitor's refresh, and the
//! Direct2D target the notch draws on.

use super::*;
use super::window::with_app;
use std::cell::LazyCell;
use windows::core::Interface;

/// Above this refresh rate every second refresh still looks smooth, if that's needed.
const FAST_HZ: f32 = 120.0;

/// Draw only every second refresh? `share` is how much of a refresh drawing takes lately.
/// Frames that would miss some refreshes look worse than evenly spaced ones at half the rate.
/// It takes more to start than to stop, so it doesn't switch back and forth.
pub(crate) fn halve(share: f32, hz: f32, halved: bool) -> bool {
    hz > FAST_HZ && share > if halved { 0.6 } else { 0.8 }
}

/// The main loop.
/// - Idle: sleep inside GetMessageW until something happens (0% CPU).
/// - Animating: handle waiting messages, draw a frame, then block until the next refresh
///   of the monitor the notch is on. One frame per refresh, whatever the refresh rate.
pub(crate) unsafe fn run_message_loop() {
    let mut msg = MSG::default();
    // Drawing time, as a share of one refresh (smoothed), and whether that's too much.
    let (mut share, mut halved) = (0.5f32, false);
    loop {
        let animating = with_app(|app| app.animating).unwrap_or(false);

        if animating {
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                if msg.message == WM_QUIT {
                    return;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let frame_start = Instant::now();
            with_app(|app| app.tick());
            let hz = with_app(|app| app.refresh_hz).unwrap_or(60.0);
            share += (frame_start.elapsed().as_secs_f32() * hz - share) * 0.1;
            halved = halve(share, hz, halved) && with_app(|app| app.fancy()).unwrap_or(false);
            wait_for_next_refresh(frame_start);
            if halved {
                wait_for_next_refresh(Instant::now());
            }
        } else {
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                return; // WM_QUIT
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Block until the monitor's next refresh.
pub(crate) unsafe fn wait_for_next_refresh(frame_start: Instant) {
    let (output, refresh_hz) =
        with_app(|app| (app.vblank_output.clone(), app.refresh_hz)).unwrap_or((None, 60.0));

    // Best: wait for this exact monitor's vertical blank. Works with any refresh rate,
    // mixed-refresh multi-monitor setups, and laptops that change refresh rate on the fly.
    let synced = match output {
        Some(output) if output.WaitForVBlank().is_ok() => true,
        Some(_) => {
            // Monitor unplugged or driver reset: stop using it until displays change.
            with_app(|app| app.vblank_output = None);
            false
        }
        None => false,
    };
    // Fallback: wait for the desktop compositor's next frame.
    let synced = synced || DwmFlush().is_ok();

    // Safety net: some setups (VMs, Remote Desktop) return from these waits instantly.
    // Never let that turn into a CPU-burning loop.
    let frame_time = Duration::from_secs_f32(1.0 / refresh_hz);
    if !synced || frame_start.elapsed() < Duration::from_millis(1) {
        std::thread::sleep(frame_time.saturating_sub(frame_start.elapsed()));
    }
}

/// Find the DXGI output (graphics-card connector) driving `monitor`. Searches every
/// graphics card, so it also works on laptops with both integrated and dedicated GPUs.
pub(crate) unsafe fn find_dxgi_output(monitor: HMONITOR) -> Option<IDXGIOutput> {
    let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
    let mut adapter_index = 0;
    while let Ok(adapter) = factory.EnumAdapters1(adapter_index) {
        let mut output_index = 0;
        while let Ok(output) = adapter.EnumOutputs(output_index) {
            if output.GetDesc().is_ok_and(|desc| desc.Monitor == monitor) {
                return Some(output);
            }
            output_index += 1;
        }
        adapter_index += 1;
    }
    None
}

/// The monitor's current refresh rate in Hz, as Windows reports it.
pub(crate) unsafe fn monitor_refresh_hz(monitor: HMONITOR) -> Option<f32> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if !GetMonitorInfoW(monitor, &mut info as *mut _ as *mut MONITORINFO).as_bool() {
        return None;
    }
    let mut mode = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
    if !EnumDisplaySettingsW(PCWSTR(info.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut mode)
        .as_bool()
    {
        return None;
    }
    // 0 and 1 mean "hardware default"; treat anything implausible as unknown.
    let hz = mode.dmDisplayFrequency;
    (hz >= 20).then_some(hz as f32)
}

/// Made as it's first used.
pub(crate) type Made<T> = LazyCell<T, Box<dyn FnOnce() -> T>>;

/// Direct2D, what draws, and its brush. Direct2D keeps what it needed for the largest thing it
/// drew until all that came from its factory is gone: some 6 MB after the card. So they're made as
/// one of them is first used, and go together, with the fonts and icons (`App::drop_drawing`).
#[derive(Clone)]
struct Kit {
    factory: ID2D1Factory,
    target: ID2D1DeviceContext,
    brush: ID2D1SolidColorBrush,
}

/// What's drawn on, and the same as it can be read. Windows share them (`room`): a window's own pixels are elsewhere, and only
/// get what's new.
struct Surface {
    of: usize,
    size: (i32, i32),
    on: ID2D1Bitmap1,
    read: ID2D1Bitmap1,
}

thread_local! {
    static KIT: RefCell<Option<Kit>> = const { RefCell::new(None) };
    static SURFACES: RefCell<Vec<Surface>> = const { RefCell::new(Vec::new()) };
}

/// Which of the surfaces there are is for something of this size, and how large it has to be: one that fits, or one that's made
/// larger, unless that takes more than another one would. (The bar is as wide as the screen, Settings half as tall.)
fn room(all: &[(i32, i32)], size: (i32, i32)) -> (Option<usize>, (i32, i32)) {
    let area = |s: (i32, i32)| s.0 as i64 * s.1 as i64;
    let both = |s: (i32, i32)| (s.0.max(size.0), s.1.max(size.1));
    let more = |i: &usize| area(both(all[*i])) - area(all[*i]);
    match (0..all.len()).min_by_key(more).filter(|i| more(i) <= area(size)) {
        Some(i) => (Some(i), both(all[i])),
        None => (None, size),
    }
}

fn pixel_format() -> D2D1_PIXEL_FORMAT {
    D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }
}

/// Draw on a surface of at least that `size`, in turns: in each `draw` says what's on these parts of it. What came of them is
/// taken before the next turn, so one may draw over what's beside another's parts. It's all handed over first, `meanwhile`
/// is done while it's being drawn on another thread, and then `take` gets the pixels: which turn, which of its parts, a row
/// of the surface, and what's in it.
pub(crate) unsafe fn onto(target: &ID2D1DeviceContext, size: (i32, i32), turns: &[&[RECT]], mut draw: impl FnMut(usize, &ID2D1RenderTarget), meanwhile: impl FnOnce(), mut take: impl FnMut(usize, usize, i32, &[u32])) -> Result<()> {
    SURFACES.with(|s| {
        let mut all = s.borrow_mut();
        let of = target.as_raw() as usize;
        all.retain(|s| s.of == of);
        let (i, size) = room(&all.iter().map(|s| s.size).collect::<Vec<_>>(), size);
        let i = i.filter(|i| all[*i].size == size).map_or_else(|| {
            target.SetTarget(None);
            if let Some(i) = i {
                all.remove(i); // first: both at once are large
            }
            let make = |options| target.CreateBitmap(D2D_SIZE_U { width: size.0 as u32, height: size.1 as u32 }, None, 0, &D2D1_BITMAP_PROPERTIES1 { pixelFormat: pixel_format(), dpiX: 96.0, dpiY: 96.0, bitmapOptions: options, colorContext: std::mem::ManuallyDrop::new(None) });
            all.push(Surface { of, size, on: make(D2D1_BITMAP_OPTIONS_TARGET)?, read: make(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)? });
            Result::Ok(all.len() - 1)
        }, Ok)?;
        let s = &all[i];
        target.SetTarget(&s.on);
        for (i, parts) in turns.iter().enumerate().filter(|t| !t.1.is_empty()) {
            target.BeginDraw();
            draw(i, target);
            target.EndDraw(None, None)?;
            for p in *parts {
                let from = D2D_RECT_U { left: p.left as u32, top: p.top as u32, right: p.right as u32, bottom: p.bottom as u32 };
                s.read.CopyFromBitmap(Some(&D2D_POINT_2U { x: from.left, y: from.top }), &s.on, Some(&from))?;
            }
        }
        meanwhile();
        let read = s.read.Map(D2D1_MAP_OPTIONS_READ)?;
        for (turn, i, p) in turns.iter().enumerate().flat_map(|(turn, parts)| parts.iter().enumerate().map(move |(i, p)| (turn, i, p))) {
            for y in p.top..p.bottom {
                // SAFETY: the parts are within `size`, which it has room for.
                let from = read.bits.add(y as usize * read.pitch as usize).cast::<u32>().add(p.left as usize);
                take(turn, i, y, std::slice::from_raw_parts(from, (p.right - p.left) as usize));
            }
        }
        s.read.Unmap()
    })
}

fn kit() -> Kit {
    let make = || unsafe {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let (target, brush) = create_render_target(&factory)?;
        rest::drew();
        Result::Ok(Kit { factory, target, brush })
    };
    KIT.with(|k| k.borrow_mut().get_or_insert_with(|| make().expect("Direct2D")).clone())
}

/// Is there anything to let go of?
pub(crate) fn drawing_kept() -> bool {
    KIT.with(|k| k.borrow().is_some())
}

/// All that's drawn with, none of it made yet; what there was is no longer kept here.
pub(crate) fn drawing(scale: f32) -> (Made<ID2D1Factory>, Made<ID2D1DeviceContext>, Made<ID2D1SolidColorBrush>, Made<Gfx>) {
    KIT.with(|k| k.borrow_mut().take());
    drop(SURFACES.take());
    canvas::forget_all();
    ground::rest();
    let gfx = move || unsafe { Gfx::new(&kit().factory, scale) }.expect("DirectWrite");
    (Made::new(Box::new(|| kit().factory)), Made::new(Box::new(|| kit().target)), Made::new(Box::new(|| kit().brush)), Made::new(Box::new(gfx)))
}

/// What draws for us: Windows' own renderer on the processor ("WARP"). For small shapes it's as fast as the graphics card with
/// the result copied back every frame, it works the same on every machine, and can't be lost when a driver resets. On this
/// thread alone: left to itself it hands every bit of a frame out to as many threads as there are processors, and waking those
/// took more than the drawing (the same pixels for 10 instead of 18 million cycles; a row of a window for 1.5 instead of 3.7).
/// That's why it's a device of our own: Direct2D's surface for a DC has one that can't be told so.
pub(crate) unsafe fn create_render_target(factory: &ID2D1Factory) -> Result<(ID2D1DeviceContext, ID2D1SolidColorBrush)> {
    use windows::Win32::Graphics::{Direct3D::*, Direct3D11::*};
    let mut device = None;
    let alone = D3D11_CREATE_DEVICE_SINGLETHREADED | D3D11_CREATE_DEVICE_PREVENT_INTERNAL_THREADING_OPTIMIZATIONS;
    D3D11CreateDevice(None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | alone, Some(&[D3D_FEATURE_LEVEL_11_0]), D3D11_SDK_VERSION, Some(&mut device), None, None)?;
    let device: IDXGIDevice = device.ok_or(E_FAIL)?.cast()?;
    let target = factory.cast::<ID2D1Factory1>()?.CreateDevice(&device)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
    target.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
    // Grayscale text: ClearType needs an opaque background, and ours is see-through.
    target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
    let black = D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: 1.0 };
    let brush = target.CreateSolidColorBrush(&black, None)?;
    Ok((target, brush))
}

#[cfg(test)]
#[path = "tests/frame.rs"]
mod tests;
