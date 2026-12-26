//! Frame pacing and the drawing surface: the message loop (idle until something happens,
//! one frame per screen refresh while animating), waiting for the monitor's refresh, and the
//! Direct2D target the notch draws on.

use super::*;
use super::window::with_app;
use std::cell::{Cell, LazyCell};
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

/// Direct2D, its surface and its brush. Direct2D keeps what it needed for the largest thing it
/// drew until all that came from its factory is gone: some 6 MB after the card. So they're made as
/// one of them is first used, and go together, with the fonts and icons (`App::drop_drawing`).
#[derive(Clone)]
struct Kit {
    factory: ID2D1Factory,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
}

thread_local! {
    static KIT: RefCell<Option<Kit>> = const { RefCell::new(None) };
    /// Which surface was last bound to what: a DC, the bitmap in it, and which part.
    static BOUND: Cell<([isize; 3], [i32; 4])> = const { Cell::new(NOTHING) };
}

const NOTHING: ([isize; 3], [i32; 4]) = ([0; 3], [0; 4]);

/// Draw on this part of `dc` next. Binding is what costs most in a small frame (0.2 to 0.5 ms), so
/// it's only done if it isn't bound to just that already.
pub(crate) unsafe fn bind(target: &ID2D1DCRenderTarget, dc: HDC, part: &RECT) -> Result<()> {
    let now = ([target.as_raw() as isize, dc.0 as isize, GetCurrentObject(dc, OBJ_BITMAP).0 as isize], [part.left, part.top, part.right, part.bottom]);
    if BOUND.get() != now {
        BOUND.set(NOTHING);
        target.BindDC(dc, part)?;
        BOUND.set(now);
    }
    Ok(())
}

/// A bitmap was let go of, or something went wrong: another may get its number.
pub(crate) fn unbind() {
    BOUND.set(NOTHING);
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
pub(crate) fn drawing(scale: f32) -> (Made<ID2D1Factory>, Made<ID2D1DCRenderTarget>, Made<ID2D1SolidColorBrush>, Made<Gfx>) {
    KIT.with(|k| k.borrow_mut().take());
    unbind();
    let gfx = move || unsafe { Gfx::new(&kit().factory, scale) }.expect("DirectWrite");
    (Made::new(Box::new(|| kit().factory)), Made::new(Box::new(|| kit().target)), Made::new(Box::new(|| kit().brush)), Made::new(Box::new(gfx)))
}

/// The Direct2D drawing surface. We draw on the CPU ("software"): for one small shape
/// it's faster than drawing on the GPU and copying the result back every frame, it works
/// the same on every machine, and it can't be lost when the graphics driver resets.
pub(crate) unsafe fn create_render_target(
    factory: &ID2D1Factory,
) -> Result<(ID2D1DCRenderTarget, ID2D1SolidColorBrush)> {
    let props = D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: 96.0, // we do our own DPI scaling
        dpiY: 96.0,
        ..Default::default()
    };
    let target = factory.CreateDCRenderTarget(&props)?;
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
