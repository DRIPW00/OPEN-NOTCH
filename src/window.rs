//! The notch's windows: startup, the window procedure, staying on top, and full-screen detection (the message loop and drawing surface are in frame.rs).

use super::*;
use windows::Win32::System::DataExchange::AddClipboardFormatListener;

thread_local! {
    /// A window of ours is over everything (grab.rs): the notch and the bar stay under it.
    static HOLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    pub(crate) static APP: RefCell<Option<App>> = const { RefCell::new(None) };
    pub(crate) static NOTCH_HWND: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
    pub(crate) static SHADOW_HWND: std::cell::Cell<isize> = const { std::cell::Cell::new(0) };
}

/// Put the notch back at the very top of the always-on-top windows, without moving,
/// resizing or activating it.
pub(crate) unsafe fn stay_on_top(hwnd: HWND) {
    // While the look changes each window lies under a still of it, and has to stay there.
    if HOLD.with(|h| h.get()) || glass::holding() {
        return;
    }
    let _ = SetWindowPos(
        hwnd,
        Some(overlay().unwrap_or(HWND_TOPMOST)), // right under it, if there's one
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING,
    );
    // The shadow sits directly below the notch, then our top bar and the dock, each over its strip.
    let mut above = glass::below(hwnd).unwrap_or(hwnd);
    let [bar, under, dock, strip] = desk::WINDOWS.with(|w| w.get());
    for below in [SHADOW_HWND.with(|h| h.get()), bar, under, dock, strip] {
        if below == 0 {
            continue;
        }
        let _ = SetWindowPos(
            HWND(below as *mut _),
            Some(above),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_NOSENDCHANGING,
        );
        above = HWND(below as *mut _);
        above = glass::below(above).unwrap_or(above);
    }
}

/// Windows' own screenshot tools: while a part of the screen is chosen they're over all of it, and
/// what's of ours has to stay below, wherever the version they are says it belongs.
const SNIPS: [&str; 3] = ["\\snippingtool.exe", "\\screenclippinghost.exe", "\\screensketch.exe"];

unsafe fn snips(window: HWND) -> bool {
    let mut pid = 0;
    GetWindowThreadProcessId(window, Some(&mut pid));
    privacy::process_path(pid).is_some_and(|p| {
        let p = p.to_lowercase();
        SNIPS.iter().any(|s| p.ends_with(s))
    })
}

/// Something that's meant to lie over everything is in use, like NVIDIA's overlay: always on top,
/// not on the taskbar, and as large as the screen (give or take a pixel). Or Windows+Shift+S.
pub(crate) unsafe fn overlay() -> Option<HWND> {
    let front = GetForegroundWindow();
    let style = WINDOW_EX_STYLE(GetWindowLongPtrW(front, GWL_EXSTYLE) as u32);
    let mut pid = 0;
    GetWindowThreadProcessId(front, Some(&mut pid));
    if front.is_invalid() || pid == std::process::id() || !style.contains(WS_EX_TOPMOST) {
        return None;
    }
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let mut r = RECT::default();
    let known = GetMonitorInfoW(MonitorFromWindow(front, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() && GetWindowRect(front, &mut r).is_ok();
    (known && spans(r, info.rcMonitor) && (style.contains(WS_EX_TOOLWINDOW) || snips(front))).then_some(front)
}

/// Does it cover all of the screen, but for a line at its edges?
fn spans(r: RECT, screen: RECT) -> bool {
    r.left <= screen.left + 2 && r.top <= screen.top + 2 && r.right >= screen.right - 2 && r.bottom >= screen.bottom - 2
}

pub(crate) fn hold_top(on: bool) {
    HOLD.with(|h| h.set(on));
}

/// The shadow window does nothing itself.
pub(crate) extern "system" fn shadow_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

/// Called by Windows whenever another app comes to the front.
pub(crate) unsafe extern "system" fn on_foreground_changed(
    _hook: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    behind::stir();
    if event == EVENT_SYSTEM_FOREGROUND {
        wall::note(window);
    }
    desk::note_minimised(window, event == EVENT_SYSTEM_MINIMIZESTART);
    let raw = NOTCH_HWND.with(|h| h.get());
    if raw != 0 {
        stay_on_top(HWND(raw as *mut _));
        let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_CHECK_COVER, WPARAM(0), LPARAM(0));
    }
}

/// Called by Windows when a window moves/resizes or is minimised/restored. Only the
/// active window matters (did it just go full screen / maximised?).
pub(crate) unsafe extern "system" fn on_window_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    const OBJID_WINDOW: i32 = 0;
    if object != OBJID_WINDOW || hwnd != GetForegroundWindow() {
        return;
    }
    let raw = NOTCH_HWND.with(|h| h.get());
    if raw != 0 {
        let _ = PostMessageW(Some(HWND(raw as *mut _)), WM_CHECK_COVER, WPARAM(0), LPARAM(0));
    }
}

/// Is the active window full screen or maximised on the notch's monitor?
/// (The desktop and taskbar don't count.)
pub(crate) unsafe fn app_covers_screen(notch: HWND) -> Cover {
    let fg = GetForegroundWindow();
    if fg.is_invalid() || fg == notch || !IsWindowVisible(fg).as_bool() || IsIconic(fg).as_bool() {
        return Cover::None;
    }
    let mut fg_pid = 0u32;
    GetWindowThreadProcessId(fg, Some(&mut fg_pid));
    if fg_pid == std::process::id() {
        return Cover::None;
    }
    let mut class = [0u16; 64];
    let len = GetClassNameW(fg, &mut class).max(0) as usize;
    let class = String::from_utf16_lossy(&class[..len]);
    if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "OpenNotchLiveWallpaper") {
        return Cover::None;
    }
    let monitor = MonitorFromWindow(notch, MONITOR_DEFAULTTOPRIMARY);
    if MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) != monitor {
        return Cover::None;
    }
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let mut r = RECT::default();
    if !GetMonitorInfoW(monitor, &mut info).as_bool() || GetWindowRect(fg, &mut r).is_err() {
        return Cover::None;
    }
    cover_kind(r, info.rcMonitor, IsZoomed(fg).as_bool(), framed(GetWindowLongW(fg, GWL_STYLE) as u32))
}

pub(crate) fn run() -> Result<()> {
    unsafe {
        // Only one copy at a time: if it's already running, quietly exit.
        let only_one = CreateMutexW(None, true, w!("Local\\OpenNotch"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        // Up to R1.03 the app was "Dynamic Island", with another lock name. Close a copy of
        // it that's still running (e.g. started with Windows), or the two notches stack.
        if let Ok(old) = FindWindowW(w!("DynamicIslandWindow"), PCWSTR::null()) {
            let _ = PostMessageW(Some(old), WM_CLOSE, WPARAM(0), LPARAM(0));
        }

        // Crisp rendering on high-DPI screens, per monitor.
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        update::begin();
        setup::note_version();

        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class_name = w!("OpenNotchWindow");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: instance,
            lpszClassName: class_name,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 {
            return Err(windows::core::Error::from_thread());
        }

        // Layered = per-pixel alpha, Topmost = above other windows,
        // ToolWindow = hidden from taskbar and Alt+Tab, NoActivate = never steals focus.
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name,
            w!("OpenNotch"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance),
            None,
        )?;

        NOTCH_HWND.with(|h| h.set(hwnd.0 as isize)); // before anything is drawn: what the glass sees is told to it

        // Drag and drop (the file shelf) needs OLE on this thread.
        let _ = windows::Win32::System::Ole::OleInitialize(None);

        // "Launch at startup" keeps working if this folder was moved. (Needs COM, for the task.)
        startup::refresh_path();
        // Whatever happens, the taskbar and Windows' pop-ups are given back.
        std::panic::set_hook(Box::new(|_| {
            dock::emergency();
            banner::restore();
            osd::restore();
            winstart::restore();
            wallpaper::restore_system();
            screensaver::restore_system();
        }));

        // The notch's soft shadow lives in its own window just below it, which lets every
        // click through (so the shadow never blocks what's under it).
        let shadow_class = w!("OpenNotchShadow");
        let shadow_wc = WNDCLASSW { lpfnWndProc: Some(shadow_proc), hInstance: instance, lpszClassName: shadow_class, ..Default::default() };
        RegisterClassW(&shadow_wc);
        let shadow = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            shadow_class,
            w!("OpenNotch shadow"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(instance),
            None,
        )
        .unwrap_or_default();
        SHADOW_HWND.with(|h| h.set(shadow.0 as isize));

        let app = App::new(hwnd, shadow)?;
        APP.with(|a| *a.borrow_mut() = Some(app));
        // Apply Windows screensaver timing/registration and wallpaper settings *before* showing
        // the OpenNotch UI so the desktop, lock screen, and screensaver are ready first.
        with_app(|app| {
            if app.prefs.wall.saver {
                if let Err(e) = screensaver::apply_system(&app.prefs.wall) {
                    app.wallpaper.error = Some(e);
                }
            } else {
                screensaver::restore_system();
            }
            if app.prefs.wall.on {
                let _ = windows::Win32::System::RemoteDesktop::WTSRegisterSessionNotification(hwnd, windows::Win32::System::RemoteDesktop::NOTIFY_FOR_THIS_SESSION);
            }
            app.wallpaper.boot(hwnd, &app.prefs.wall);
        });
        with_app(|app| {
            app.position_window();
            app.refresh_display_info();
            app.come_in();
            let _ = app.render();
        });

        let _ = ShowWindow(shadow, SW_SHOWNOACTIVATE);
        glass::show_window(hwnd, SW_SHOWNOACTIVATE);
        stay_on_top(hwnd);

        // Stay above other always-on-top windows: re-assert whenever the active app changes,
        // plus a cheap check every 2 seconds as a backup.
        let _hook = SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(on_foreground_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        // Full-screen / maximised check: when the active window resizes or is minimised.
        let _hook_move = SetWinEventHook(
            EVENT_OBJECT_LOCATIONCHANGE,
            EVENT_OBJECT_LOCATIONCHANGE,
            None,
            Some(on_window_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let _hook_min = SetWinEventHook(
            EVENT_SYSTEM_MINIMIZESTART,
            EVENT_SYSTEM_MINIMIZEEND,
            None,
            Some(on_foreground_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
        );
        let _ = PostMessageW(Some(hwnd), WM_CHECK_COVER, WPARAM(0), LPARAM(0));
        SetTimer(Some(hwnd), TOPMOST_TIMER, 2000, None);

        // Clock updates exactly on the minute; camera/mic changes are pushed by Windows.
        SetTimer(Some(hwnd), CLOCK_TIMER, sysinfo::ms_to_next_minute(), None);
        let privacy_info = privacy::start(hwnd);
        shelf::register(hwnd, shelf::DropTarget::new(|event| with_app(|app| app.on_drop_event(event)).unwrap_or(false)));
        brightness::watch(hwnd); // brightness changes arrive as WM_POWERBROADCAST
        downloads::watch(hwnd);
        let _ = AddClipboardFormatListener(hwnd); // clipboard history (clip.rs)
        with_app(|app| app.privacy_info = Some(privacy_info));

        // Tray icon with a Quit menu. If the taskbar isn't available, carry on without it.
        let _tray = tray::Tray::create(instance, hwnd).ok();
        // Should a copy have been killed together with the one on guard: Windows' Start is back.
        if with_app(|app| app.desk.is_none()).unwrap_or(false) {
            winstart::restore();
        }
        osd::restore_any(); // and so is the volume pop-up
        // Volume and Caps Lock keys, on a hook thread of its own (keys.rs).
        keys::start(hwnd);
        watchdog::start(hwnd); // reports the window stalling (watchdog.rs)
        with_app(|app| {
            app.update_key_catcher();
            app.update_desk();
            app.update_banner();
            app.update_weather();
            app.update_ai();
            app.update_usage();
            if app.prefs.has(Part::Updates) {
                update::seek(hwnd);
            }
        });

        run_message_loop();

        helper::end_all(); // or a thread of ours might wait for an answer
        with_app(|app| {
            app.glass_works();
            app.mind_hiding(false);
        });
        APP.with(|a| a.borrow_mut().take()); // drop resources before exit
        glass::end();
        dock::end_guard();
        let _ = CloseHandle(only_one); // an update starts the next one now
        Ok(())
    }
}

/// Run `f` on the app state, if it exists and isn't already borrowed.
pub(crate) fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.try_borrow_mut().ok()?.as_mut().map(f))
}

pub(crate) fn mouse_pos(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as u16 as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as u16 as i16 as f32;
    (x, y)
}

/// A mouse message's window point, mapped onto the content as drawn (edge.rs).
fn content_pos(lparam: LPARAM) -> (f32, f32) {
    let p = mouse_pos(lparam);
    with_app(|app| app.content_point(p)).unwrap_or(p)
}

pub(crate) extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            // Never take keyboard focus when clicked.
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),

            WM_MOUSEMOVE => {
                let (x, y) = content_pos(lparam);
                // Dragging a shelf file out: start Windows' drag outside the app borrow (its
                // drag loop calls back into this window).
                if let Some(paths) = with_app(|app| app.shelf_drag_start(x, y)).flatten() {
                    shelf::drag_out(hwnd, &paths);
                    with_app(|app| app.shelf_drag_done());
                    return LRESULT(0);
                }
                with_app(|app| {
                    if app.dragging.is_some() {
                        app.drag_to(x, y);
                        return;
                    }
                    if app.reorder.is_some() {
                        app.reorder_to(y);
                        return;
                    }
                    let arrives = !app.tracking;
                    app.track_leave();
                    if app.leaving {
                        // Came back in time: stay open.
                        app.leaving = false;
                        let _ = KillTimer(Some(hwnd), LEAVE_TIMER);
                    }
                    if app.pop_closed() {
                        return app.point_pop(Some((x, y)));
                    }
                    if !app.hovered {
                        if app.click_through {
                            return; // bar mode: the poll timer decides
                        }
                        if arrives {
                            app.make_ready();
                        }
                        if !app.prefs.hover_opens() {
                            return; // Open on: Click
                        }
                        // Settings > Behaviour > Hover delay: open only if it's still here then.
                        if !app.hover_pending {
                            app.hover_pending = true;
                            SetTimer(Some(hwnd), HOVER_TIMER, app.prefs.hover_ms, None);
                        }
                        return;
                    }
                    app.on_mouse_move(x, y);
                });
                LRESULT(0)
            }

            WM_KEYDOWN => {
                // Held down, Delete would take one entry after the other.
                if wparam.0 as u16 != VK_DELETE.0 || lparam.0 & 1 << 30 == 0 {
                    with_app(|app| app.card_key(VIRTUAL_KEY(wparam.0 as u16)));
                }
                LRESULT(0)
            }

            WM_CHAR => {
                with_app(|app| app.on_char(wparam.0 as u32));
                LRESULT(0)
            }

            // The password field lost the keyboard (you clicked another window).
            WM_KILLFOCUS => {
                with_app(|app| {
                    app.blur_password();
                    app.blur_pop(false);
                    app.unfocus(false);
                    app.end_delay_edit(true);
                });
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == CARET_TIMER => {
                with_app(|app| {
                    app.caret_on = !app.caret_on;
                    app.redraw();
                });
                LRESULT(0)
            }

            shelf::WM_SHELF_THUMB => {
                with_app(|app| app.take_thumbnails());
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == EDGE_TIMER => {
                with_app(|app| app.poll_edges());
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == BAR_POLL_TIMER => {
                with_app(|app| app.poll_bar());
                LRESULT(0)
            }

            WM_MOUSELEAVE if banner::touching() => {
                with_app(|app| app.tracking = false); // it's under our own doing, for a blink
                LRESULT(0)
            }
            // Did it leave meanwhile? Then we're told so now.
            banner::WM_TOUCHED => {
                banner::touched();
                with_app(|app| {
                    app.tracking = false;
                    app.track_leave();
                });
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == toast::KEEP_TIMER => {
                with_app(|app| app.keep_pop());
                LRESULT(0)
            }

            WM_MOUSELEAVE => {
                with_app(|app| {
                    app.tracking = false;
                    if app.hover_pending {
                        // Left before the hover delay ran out: don't open.
                        app.hover_pending = false;
                        let _ = KillTimer(Some(hwnd), HOVER_TIMER);
                    }
                    if app.pop_closed() {
                        return app.point_pop(None);
                    }
                    if app.dragging.is_some() || app.reorder.is_some() || !app.hovered {
                        return; // still dragging a slider or a row (the pointer may wander off)
                    }
                    app.set_pointer(None);
                    app.set_hover_action(None);
                    app.redraw();
                    if app.pinned || app.typing() {
                        return; // pinned, or typing a password: stay open
                    }
                    // Don't close straight away: a pointer that slips off for a moment
                    // shouldn't snap the notch shut. LEAVE_TIMER closes it.
                    app.leaving = true;
                    SetTimer(Some(hwnd), LEAVE_TIMER, LEAVE_MS, None);
                });
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == HOVER_TIMER => {
                let _ = KillTimer(Some(hwnd), HOVER_TIMER);
                with_app(|app| {
                    let pending = std::mem::take(&mut app.hover_pending);
                    if pending && !app.hovered && !app.click_through && app.pointer_over_notch() {
                        app.open_card();
                        app.track_leave();
                    }
                });
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == LEAVE_TIMER => {
                let _ = KillTimer(Some(hwnd), LEAVE_TIMER);
                with_app(|app| {
                    if !app.leaving || app.pinned || app.typing() {
                        app.leaving = false;
                        return;
                    }
                    if app.pointer_over_notch() {
                        // Still over it (e.g. it just opened from the bar under a pointer that
                        // hasn't moved): keep it open and check again shortly.
                        app.tracking = false;
                        app.track_leave();
                        SetTimer(Some(hwnd), LEAVE_TIMER, LEAVE_MS, None);
                        return;
                    }
                    app.leaving = false;
                    app.close_card();
                });
                LRESULT(0)
            }

            WM_CHECK_COVER => {
                with_app(|app| app.check_covered());
                LRESULT(0)
            }

            // Scroll (wheel or touchpad, vertical or sideways) switches pages.
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16 as i32;
                // Over a slider, the wheel changes its value instead.
                let (sx, sy) = mouse_pos(lparam);
                let mut point = POINT { x: sx as i32, y: sy as i32 };
                let _ = ScreenToClient(hwnd, &mut point);
                let handled = with_app(|app| {
                    let (x, y) = app.content_point((point.x as f32, point.y as f32));
                    (msg == WM_MOUSEWHEEL && app.wheel_slider(x, y, delta)) || app.wheel_shelf(x, y, delta) || app.fancy() && app.wheel_rings(x, y, if msg == WM_MOUSEWHEEL { delta } else { -delta }) || (msg == WM_MOUSEWHEEL && (app.wheel_clips(x, y, delta) || app.wheel_cal(x, y, delta) || app.wheel_todo(x, y, delta) || app.wheel_notes(x, y, delta) || app.wheel_timer(x, y, delta)))
                })
                .unwrap_or(false);
                if !handled {
                    // Wheel down / swipe right = next page.
                    let delta = if msg == WM_MOUSEWHEEL { -delta } else { delta };
                    with_app(|app| app.on_scroll(delta));
                }
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == BUBBLE_TIMER => {
                with_app(|app| app.show_bubble());
                LRESULT(0)
            }

            WM_LBUTTONDOWN => {
                let (x, y) = content_pos(lparam);
                with_app(|app| {
                    app.pressed = None;
                    if !app.hovered && app.prefs.click_opens() && !app.pop_closed() {
                        // Open on: Click / Both — open now, no hover delay.
                        app.hover_pending = false;
                        let _ = KillTimer(Some(hwnd), HOVER_TIMER);
                        app.open_card();
                        app.track_leave();
                        return;
                    }
                    app.on_press(x, y);
                });
                LRESULT(0)
            }

            WM_LBUTTONUP => {
                let (x, y) = content_pos(lparam);
                with_app(|app| {
                    app.shelf_press = None;
                    app.fx_press(None);
                    if !app.end_drag() {
                        app.on_click(x, y);
                    }
                });
                LRESULT(0)
            }

            watchdog::WM_PING => {
                watchdog::pong(lparam.0 as u64);
                LRESULT(0)
            }

            WM_CLIPBOARDUPDATE => {
                with_app(|app| app.clip_changed());
                LRESULT(0)
            }
            clip::WM_PICTURE => {
                // SAFETY: clip.rs posts a Box<Copied> it gave up; we take it back once.
                let clip = *Box::from_raw(lparam.0 as *mut clip::Copied);
                with_app(|app| app.keep_clip(clip));
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == rings::RING_TIMER => {
                with_app(|app| app.ring_stays());
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == clip::PASTE_TIMER => {
                with_app(|app| app.paste_clip());
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == clip::CLIP_TIMER => {
                with_app(|app| app.take_clip());
                LRESULT(0)
            }

            keys::WM_START_KEY => {
                with_app(|app| {
                    app.close_overview(true); // you're in the window from before again
                    match wparam.0 {
                        2 => app.notes_key(),
                        n if n >= keys::SHORTCUT => app.on_shortcut(n - keys::SHORTCUT),
                        n => app.toggle_start(n == 1),
                    }
                });
                LRESULT(0)
            }

            keys::WM_WALL_KEY => {
                with_app(|app| match wparam.0 {
                    keys::WALL_GO => app.wall_go(),
                    keys::WALL_BACK => app.wall_back(),
                    keys::WALL_SHUT => app.wall_shut(),
                    what => app.wall_turn(lparam.0 as i32, what == keys::WALL_AGAIN),
                });
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == wall::WALL_TIMER => {
                with_app(|app| app.wall_tick());
                LRESULT(0)
            }

            keys::WM_OVERVIEW_KEY => {
                with_app(|app| match wparam.0 {
                    2 => app.overview_moved(lparam.0),
                    n => app.toggle_overview(n == 1),
                });
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == assist::ASSIST_TIMER => {
                with_app(|app| app.assist_tick());
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == overview::OVER_TIMER => {
                with_app(|app| app.overview_tick());
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == wall::GOING_TIMER => {
                with_app(|app| app.wall_goes_on());
                LRESULT(0)
            }

            WM_HOTKEY => {
                with_app(|app| app.on_shortcut(0));
                LRESULT(0)
            }

            keys::WM_CAPS_KEY => {
                with_app(|app| app.caps_changed());
                LRESULT(0)
            }

            downloads::WM_DOWNLOAD => {
                // SAFETY: downloads.rs posts a Box<String> it gave up; we take it back once.
                let name = *Box::from_raw(lparam.0 as *mut String);
                with_app(|app| app.download_done(&name));
                LRESULT(0)
            }

            audio::WM_AUDIO_UPDATE => {
                with_app(|app| {
                    let rows = app.app_rows();
                    let output = app.sound.default_output.take();
                    let outputs = app.sound.outputs.len();
                    app.sound = app.audio.state();
                    if app.sound.outputs.len() != outputs && app.net_list == Some(true) {
                        app.bt.reread(); // a headphone came or went by itself
                    }
                    if app.sound.default_output != output {
                        app.meter.get_mut().rebind();
                        if output.is_some() && !app.hovered {
                            app.output_changed();
                        }
                    }
                    if app.hovered && app.app_rows() != rows {
                        app.set_expanded(true); // the app list grew or shrank
                    }
                    if lparam.0 == 1 {
                        app.osd_told(true);
                    }
                    if lparam.0 == 1 && app.dragging.is_none() {
                        app.show_hud(Hud::Volume);
                    }
                    app.redraw();
                });
                LRESULT(0)
            }

            brightness::WM_BRIGHTNESS_READY => {
                with_app(|app| {
                    if wparam.0 == usize::MAX {
                        app.bright_supported = false;
                    } else if app.bright.is_none() {
                        app.bright = Some(wparam.0.min(100) as u8);
                    }
                    app.redraw();
                });
                LRESULT(0)
            }

            wifi::WM_WIFI_UPDATE => {
                with_app(|app| {
                    let old_rows = (app.net_rows(), app.password_row_shown());
                    app.wifi_state = app.wifi.state();
                    // Joined: the password row is done.
                    let joined = app.pw_ssid.as_ref().is_some_and(|ssid| app.wifi_state.networks.iter().any(|n| n.connected && &n.ssid == ssid));
                    if joined {
                        app.close_password();
                    }
                    // Join failed: clear the field so the error shows in it ("check the password").
                    let failed = app.wifi_state.joining.is_none()
                        && app.wifi_state.error.as_ref().is_some_and(|(ssid, _)| app.pw_ssid.as_ref() == Some(ssid));
                    if failed && !app.pw_focus {
                        app.pw_text.clear();
                    }
                    if app.hovered && (app.net_rows(), app.password_row_shown()) != old_rows {
                        app.set_expanded(true); // list grew/shrank
                    }
                    app.redraw();
                });
                LRESULT(0)
            }

            bluetooth::WM_BLUETOOTH_UPDATE => {
                with_app(|app| {
                    let old_rows = app.net_rows();
                    app.bt_state = app.bt.state();
                    app.low_devices();
                    if app.hovered && app.net_rows() != old_rows {
                        app.set_expanded(true);
                    }
                    app.redraw();
                });
                LRESULT(0)
            }

            radios::WM_RADIO_UPDATE => {
                with_app(|app| {
                    let old_rows = app.net_rows();
                    app.radio_state = app.radios.state();
                    if app.hovered && app.net_rows() != old_rows {
                        app.set_expanded(true);
                    }
                    // Networks/devices appear or vanish with the radio.
                    app.wifi.refresh_list();
                    app.bt.refresh();
                    app.redraw();
                });
                LRESULT(0)
            }

            // Something was plugged in or out: Windows tells every window.
            WM_DEVICECHANGE => {
                with_app(|app| app.radios.look());
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }

            // Windows' colours, or its transparency.
            WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED => {
                look::see_motion();
                with_app(|app| app.follow_looks());
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }

            tray::WM_LEAVE => {
                with_app(|app| app.leave());
                LRESULT(0)
            }

            behind::WM_BEHIND if wparam.0 == 2 => {
                if glass::renew() {
                    with_app(|app| app.keep_going());
                }
                LRESULT(0)
            }

            behind::WM_BEHIND if wparam.0 == 3 => {
                behind::seen();
                // While something moves each frame ends with that by itself.
                if !with_app(|app| app.animating).unwrap_or(false) && glass::pour() {
                    with_app(|app| app.keep_going());
                }
                LRESULT(0)
            }

            behind::WM_BEHIND if wparam.0 == 4 => {
                if glass::gpu_came() {
                    with_app(|app| {
                        app.redraw();
                        app.redraw_desk();
                        app.prefs_changed();
                    });
                }
                LRESULT(0)
            }

            behind::WM_BEHIND => {
                if wparam.0 == 0 {
                    glass::go_blind();
                } else {
                    glass::again();
                }
                with_app(|app| {
                    app.update_key_catcher(); // the wall is made with the same calls
                    app.follow_looks();
                });
                LRESULT(0)
            }

            // Windows' window manager has started again.
            WM_DWMCOMPOSITIONCHANGED => {
                let _ = PostMessageW(Some(hwnd), behind::WM_BEHIND, WPARAM(1), LPARAM(0));
                LRESULT(0)
            }

            osd::WM_OSD => {
                with_app(|app| app.on_osd(wparam.0 as u32));
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == osd::OSD_TIMER => {
                with_app(|app| app.judge_osd());
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == look::GLASS_TIMER => {
                with_app(|app| app.glass_works());
                LRESULT(0)
            }

            update::WM_UPDATE => {
                if update::state() == update::State::Swapped {
                    PostQuitMessage(0); // main starts the new one
                }
                with_app(|app| {
                    app.redraw();
                    app.refresh_bar();
                    app.prefs_changed();
                });
                LRESULT(0)
            }

            claude::WM_CLAUDE_UPDATE => {
                with_app(|app| {
                    let signed_in = claude::present() && app.prefs.ai_wanted().contains(&ai::Who::Claude);
                    if signed_in != app.claude_present {
                        let before = app.page_kind();
                        app.claude_present = signed_in;
                        app.after_shelf_change(before); // the page came or went
                    }
                    let was_shown = app.ai_shown_closed();
                    app.claude_usage = app.claude.get();
                    if claude::should_warn(&app.claude_usage, &mut app.claude_warned) && app.prefs.has(Part::Limits) {
                        app.show_hud(Hud::Claude);
                    }
                    if app.ai_shown_closed() != was_shown {
                        app.claude_resize(); // first numbers turn the bar into the status
                    } else if app.ai_focus == Some(ai::Who::Claude) || (app.hovered && app.page_kind() == Page::Claude) {
                        app.redraw();
                    }
                });
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == rest::DRAW_TIMER => {
                with_app(|app| app.drawn());
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == rest::REST_TIMER => {
                with_app(|app| app.rest());
                LRESULT(0)
            }

            winstart::WM_THEIRS => {
                with_app(|app| app.on_theirs());
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == winstart::THEIRS_TIMER => {
                with_app(|app| app.theirs_tick());
                LRESULT(0)
            }

            ai::WM_AI => {
                with_app(|app| app.on_ai());
                LRESULT(0)
            }

            notes_view::WM_NOTES => {
                with_app(|app| app.on_notes());
                LRESULT(0)
            }

            connect::WM_CONNECT => {
                with_app(|app| app.on_connect(wparam.0, lparam.0 == 1));
                LRESULT(0)
            }

            stats::WM_STATS_UPDATE => {
                with_app(|app| {
                    let drives = app.drives().len();
                    app.sys = app.stats.get();
                    if app.hovered && app.page_kind() == Page::System {
                        if app.drives().len() != drives {
                            app.set_expanded(true); // one came or went
                        }
                        app.redraw();
                    }
                });
                LRESULT(0)
            }

            ear::WM_HEARD => {
                // SAFETY: ear.rs posts a Box<Heard> it gave up; we take it back once.
                let heard = *Box::from_raw(lparam.0 as *mut ear::Heard);
                with_app(|app| app.on_heard(heard));
                LRESULT(0)
            }

            lyrics::WM_LYRICS => {
                // SAFETY: lyrics.rs posts a Box<Reply> it gave up; we take it back once.
                let reply = *Box::from_raw(lparam.0 as *mut lyrics::Reply);
                with_app(|app| app.on_lyrics(reply));
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == PAUSED_TIMER => {
                let _ = KillTimer(Some(hwnd), PAUSED_TIMER);
                with_app(|app| {
                    app.update_ticker();
                    app.redraw();
                });
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == LANG_TIMER => {
                let _ = KillTimer(Some(hwnd), LANG_TIMER);
                with_app(|app| app.refresh_bar());
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == tiles::DRAG_TIMER => {
                with_app(|app| app.drag_tick());
                LRESULT(0)
            }
            tiles::WM_DRAG => {
                with_app(|app| app.on_drag(wparam.0 == 1, HWND(lparam.0 as *mut _)));
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == STRIP_TIMER => {
                with_app(|app| app.watch_tick());
                LRESULT(0)
            }
            banner::WM_TOAST => {
                with_app(|app| app.on_toasts());
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == grab::GRAB_TIMER => {
                with_app(|app| app.open_grab());
                LRESULT(0)
            }
            grab::WM_READ => {
                // SAFETY: grab.rs posts a Box<Read> it gave up; we take it back once.
                let text = *Box::from_raw(lparam.0 as *mut grab::Read);
                with_app(|app| app.on_read(text));
                LRESULT(0)
            }
            mirror::WM_MIRROR => {
                with_app(|app| app.on_mirror());
                LRESULT(0)
            }
            wallpaper::WM_WALLPAPER => {
                with_app(|app| {
                    let changed = app.wallpaper.drain(hwnd, &mut app.prefs.wall);
                    app.wallpaper.refresh_system_flags();
                    if changed {
                        app.prefs.save();
                        if app.prefs.wall.on {
                            let _ = windows::Win32::System::RemoteDesktop::WTSRegisterSessionNotification(hwnd, windows::Win32::System::RemoteDesktop::NOTIFY_FOR_THIS_SESSION);
                        }
                    }
                    if app.prefs_view.as_ref().is_some_and(|v| v.on_wallpaper()) {
                        app.wallpaper.ensure_preview(hwnd);
                    }
                    app.prefs_changed();
                });
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == wallpaper::WALLPAPER_TIMER => {
                with_app(|app| {
                    // Defer automatic slideshow advance while a full-screen game/video is active.
                    if !(app.prefs.game_mode && app.fullscreen) {
                        app.wallpaper.step(hwnd, &app.prefs.wall, 1);
                        if app.prefs_view.as_ref().is_some_and(|v| v.on_wallpaper()) {
                            app.wallpaper.ensure_preview(hwnd);
                        }
                        app.prefs_changed();
                    }
                });
                LRESULT(0)
            }
            layouts::WM_LAYOUT => {
                with_app(|app| app.layout_done(wparam.0, lparam.0 as usize));
                LRESULT(0)
            }
            online::WM_WEATHER => {
                with_app(|app| app.on_weather());
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == todo::TODO_TIMER => {
                with_app(|app| app.todo_tick());
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == toast::REST_TIMER => {
                let _ = KillTimer(Some(hwnd), toast::REST_TIMER);
                with_app(|app| app.open_pop());
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == toast::POP_TIMER => {
                with_app(|app| app.next_pop());
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == HUD_TIMER => {
                with_app(|app| app.hide_hud());
                LRESULT(0)
            }

            // Hand cursor over buttons.
            WM_SETCURSOR => {
                let over_button = with_app(|app| app.hover_action.as_ref().is_some_and(Action::clickable)).unwrap_or(false);
                if over_button {
                    if let Ok(cursor) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(Some(cursor));
                        return LRESULT(1);
                    }
                }
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }

            WM_MEDIA_UPDATE => {
                with_app(|app| {
                    if let Some(snapshot) = app.media.take_snapshot() {
                        app.apply_snapshot(snapshot);
                    }
                });
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == NOTICE_TIMER => {
                let _ = KillTimer(Some(hwnd), NOTICE_TIMER);
                with_app(|app| {
                    app.notice = None;
                    if !app.animating {
                        let _ = app.render();
                    }
                });
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == timer::TIMER_TIMER => {
                with_app(|app| app.timer_tick());
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == CLOCK_TIMER => {
                with_app(|app| {
                    app.clock = sysinfo::clock();
                    app.battery_changed(); // also redraws
                    app.refresh_bar();
                });
                // Re-aim at the start of the next minute (timers drift slightly).
                SetTimer(Some(hwnd), CLOCK_TIMER, sysinfo::ms_to_next_minute(), None);
                LRESULT(0)
            }

            WM_POWERBROADCAST => {
                match wparam.0 as u32 {
                    PBT_APMSUSPEND => with_app(|app| app.usage_shut(usage::ASLEEP, true)),
                    PBT_APMRESUMEAUTOMATIC | PBT_APMRESUMESUSPEND => with_app(|app| {
                        app.usage_shut(usage::ASLEEP, false);
                        app.wallpaper.restart_live(hwnd, &app.prefs.wall);
                    }),
                    _ => None,
                };
                if let Some(dark) = usage::went_dark(wparam, lparam) {
                    with_app(|app| app.usage_shut(usage::DARK, dark));
                } else if let Some(level) = brightness::parse(wparam, lparam) {
                    with_app(|app| app.on_brightness(level));
                } else if wparam.0 == PBT_APMPOWERSTATUSCHANGE {
                    with_app(|app| {
                        app.battery_changed();
                        app.refresh_bar();
                    });
                }
                LRESULT(1)
            }

            privacy::WM_PRIVACY_UPDATE => {
                with_app(|app| {
                    app.privacy = wparam.0 as u8;
                    if !app.animating {
                        let _ = app.render();
                    }
                });
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == usage::USAGE_TIMER => {
                with_app(|app| app.usage_beat());
                LRESULT(0)
            }

            WM_WTSSESSION_CHANGE => {
                match wparam.0 as u32 {
                    WTS_SESSION_LOCK | WTS_SESSION_LOGOFF | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT => with_app(|app| {
                        app.usage_shut(usage::LOCKED, true);
                        app.wallpaper.on_lock(&app.prefs.wall);
                    }),
                    WTS_SESSION_UNLOCK | WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT => with_app(|app| {
                        app.usage_shut(usage::LOCKED, false);
                        app.wallpaper.on_unlock(hwnd, &app.prefs.wall);
                        app.prefs_changed();
                    }),
                    _ => None,
                };
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == TOPMOST_TIMER => {
                stay_on_top(hwnd);
                with_app(|app| {
                    app.check_covered(); // backup for the window-event hooks
                    app.mirror_tick();
                });
                LRESULT(0)
            }

            WM_TIMER if wparam.0 == TICK_TIMER => {
                with_app(|app| {
                    app.update_ticker(); // lyrics on screen or not: 15 or 33 ms
                    if !app.animating {
                        let _ = app.tick_music();
                    }
                });
                LRESULT(0)
            }

            // Tray menu > Position.
            keys::WM_VOLUME_KEY => {
                if let Some(key) = keys::VolumeKey::from_wparam(wparam.0) {
                    with_app(|app| app.volume_key(key));
                }
                LRESULT(0)
            }

            tray::WM_OPEN_SETTINGS => {
                with_app(|app| app.toggle_prefs());
                LRESULT(0)
            }

            tray::WM_SET_EDGE => {
                with_app(|app| app.set_edge(EDGES[wparam.0.min(EDGES.len() - 1)].1));
                LRESULT(0)
            }

            WM_DPICHANGED => {
                let dpi = (wparam.0 & 0xFFFF) as u32;
                with_app(|app| app.on_dpi_changed(dpi));
                LRESULT(0)
            }

            // Resolution, refresh rate or monitor layout changed: re-centre and re-sync.
            WM_DISPLAYCHANGE => {
                with_app(|app| {
                    app.place_bar(false);
                    app.position_window();
                    app.refresh_display_info();
                    app.wallpaper.on_display_change();
                    let _ = app.render();
                });
                LRESULT(0)
            }

            // Windows is closing: this may be all we hear.
            WM_ENDSESSION if wparam.0 != 0 => {
                with_app(|app| {
                    app.wallpaper.stop_live();
                    wallpaper::restore_system();
                    screensaver::restore_system();
                    app.save_rest();
                });
                LRESULT(0)
            }

            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }

            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
#[path = "tests/window.rs"]
mod tests;
