//! Controls' quick rows in the new look: Apps (a volume slider per app), microphone, keep
//! awake and Windows' dark mode; then lock, screen off, screenshot and show desktop; then text and
//! colours off the screen, the camera mirror and window layouts.

use super::*;
use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED};
use windows::Win32::System::Registry::*;

/// The row's height on the card, and the app list's rows.
pub(crate) const QUICK_H: f32 = 42.0;
/// With their numbers in them, each row of sliders takes this much less.
pub(crate) const SLIDER_LESS: f32 = 18.0;
const APP_ROW: f32 = 34.0;
pub(crate) const MAX_APPS: usize = 5;
const THEME: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");

/// One of Windows' colour settings; those that aren't there are on.
fn personal(name: PCWSTR) -> bool {
    let (mut on, mut size) = (1u32, 4u32);
    // SAFETY: a DWORD read into a DWORD.
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, THEME, name, RRF_RT_REG_DWORD, None, Some((&raw mut on).cast()), Some(&mut size)) };
    read.is_err() || on != 0
}

/// Windows' apps are in dark mode.
pub(crate) fn dark_mode() -> bool {
    !personal(w!("AppsUseLightTheme"))
}

/// Switch Windows (apps and taskbar) to dark or light.
fn set_dark_mode(dark: bool) {
    set_personal(&[w!("AppsUseLightTheme"), w!("SystemUsesLightTheme")], !dark);
}

/// Settings > Personalisation > Colours > Transparency effects.
pub(crate) fn transparency() -> bool {
    personal(w!("EnableTransparency"))
}

pub(crate) fn set_transparency(on: bool) {
    set_personal(&[w!("EnableTransparency")], on);
}

/// Change them, and tell the open windows.
fn set_personal(names: &[PCWSTR], on: bool) {
    let on = on as u32;
    // SAFETY: plain registry writes and a broadcast; the thread owns nothing.
    unsafe {
        for name in names {
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, THEME, *name, REG_DWORD.0, Some((&raw const on).cast()), 4);
        }
    }
    std::thread::spawn(|| unsafe {
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("ImmersiveColorSet").0 as isize), SMTO_ABORTIFHUNG, 200, None);
    });
}

/// Press Win + `key`.
fn win_key(key: VIRTUAL_KEY) {
    let press = |vk: VIRTUAL_KEY, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, ..Default::default() } },
    };
    let keys = [press(VK_LWIN, false), press(key, false), press(key, true), press(VK_LWIN, true)];
    // SAFETY: four well-formed key events.
    unsafe { SendInput(&keys, std::mem::size_of::<INPUT>() as i32) };
}

impl App {
    /// The app volumes list is open: its rows.
    pub(crate) fn app_rows(&self) -> Option<usize> {
        (self.mixer && self.fancy()).then(|| self.sound.apps.len().clamp(1, MAX_APPS))
    }

    /// Extra height on Controls: the quick row (it gives way to an open device list) and the
    /// app list under it.
    pub(crate) fn quick_h(&self) -> f32 {
        if !self.fancy() || self.picker.is_some() || self.quick_items().is_empty() {
            return 0.0;
        }
        // The page dots come as close under them as on the other pages.
        let list = self.app_rows().map_or(0.0, |n| n as f32 * APP_ROW + 16.0) + if self.layouts_open { self.layouts_h() + 8.0 } else { 0.0 };
        QUICK_H * self.quick_rows() as f32 - 12.0 + list
    }

    /// All but one row give way to an open list, and on the narrow side card.
    fn quick_rows(&self) -> usize {
        if self.app_rows().is_some() || self.layouts_open || self.prefs.edge.sideways() { 1 } else { self.quick_items().len().div_ceil(4) }
    }

    pub(crate) fn switch_mic(&mut self) {
        self.audio.toggle_mic();
        self.sound.mic_muted = !self.sound.mic_muted;
    }

    pub(crate) unsafe fn on_quick(&mut self, action: &Action) {
        match action {
            Action::Mixer => {
                self.mixer = !self.mixer;
                self.layouts_open = false;
                self.audio.read_apps();
                return self.set_expanded(true);
            }
            Action::MicMute => self.switch_mic(),
            Action::Awake => {
                self.awake = !self.awake;
                let keep = if self.awake { ES_DISPLAY_REQUIRED | ES_SYSTEM_REQUIRED } else { Default::default() };
                SetThreadExecutionState(ES_CONTINUOUS | keep); // Windows drops it when we close
            }
            Action::Lock => {
                let _ = windows::Win32::System::Shutdown::LockWorkStation();
            }
            // A moment later, so letting go of the mouse doesn't wake it again.
            Action::ScreenOff => {
                let hwnd = self.hwnd.0 as isize;
                std::thread::spawn(move || {
                    std::thread::sleep(Duration::from_millis(700));
                    let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2));
                });
            }
            // Windows' own: saved in Pictures > Screenshots, once the notch is out of the way.
            Action::Screenshot => {
                if !self.pinned {
                    self.close_card();
                }
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_millis(700));
                    win_key(VK_SNAPSHOT);
                });
                return;
            }
            Action::ShowDesktop => win_key(VK_D),
            Action::Dark => {
                self.dark = !self.dark;
                set_dark_mode(self.dark);
            }
            _ => {}
        }
        self.redraw();
    }

    /// The buttons that are switched on, the toggles first: (action, icon, label, on).
    pub(crate) fn quick_items(&self) -> Vec<(Action, Icon, &'static str, bool)> {
        let all = [
            (Action::Mixer, Icon::Mixer, "Apps", self.mixer),
            (Action::MicMute, if self.sound.mic_muted { Icon::MicOff } else { Icon::Mic }, if self.sound.mic_muted { "Mic off" } else { "Mic on" }, self.sound.mic_muted),
            (Action::Awake, Icon::Cup, "Keep awake", self.awake),
            (Action::Dark, Icon::Moon, "Dark mode", self.dark),
            (Action::Lock, Icon::Lock, "Lock", false),
            (Action::ScreenOff, Icon::Sun, "Screen off", false),
            (Action::Screenshot, Icon::Camera, "Screenshot", false),
            (Action::ShowDesktop, Icon::ArrowDown, "Desktop", false),
            (Action::GrabText, Icon::Scan, "Copy text", false),
            (Action::GrabColour, Icon::Dropper, "Pick colour", false),
            (Action::Mirror, Icon::Face, "Mirror", false),
            (Action::Layouts, Icon::Layout, "Layouts", self.layouts_open),
        ];
        all.into_iter().filter(|i| i.0.part().is_none_or(|p| self.prefs.has(p))).collect()
    }

    /// The quick row at `top` (design px), and the app list under it when it's open.
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn draw_quick(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, top: f32, ox: f32, w_box: f32, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        if !self.fancy() || self.picker.is_some() {
            return hits;
        }
        let s = self.dpi_scale;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| v * s;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let side = self.prefs.edge.sideways();
        let gap = 8.0;
        let w = (w_box - 3.0 * gap) / 4.0;
        let first = top;
        let items = self.quick_items();
        // With its list open only the row a button is in stays.
        let from = if self.layouts_open { items.iter().position(|i| i.0 == Action::Layouts).unwrap_or(0) / 4 * 4 } else { 0 };
        for (i, (action, icon, label, on)) in items.into_iter().skip(from).take(4 * self.quick_rows()).enumerate() {
            self.stagger(t, 3 + i);
            let top = first + (i / 4) as f32 * QUICK_H;
            let x = (i % 4) as f32 * (w + gap);
            let r = rect(at(x), y(top), at(x + w), y(top + 34.0));
            let outer = self.push_scale(t, 1.0 + (self.give(&action) - 1.0) * 0.5, (r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
            let lit = self.fx_lit(look::kept(("quick", std::mem::discriminant(&action))), on);
            set(0xFFFFFF, 0.08 + 0.07 * self.hot(&action) + 0.82 * lit);
            t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: y(17.0), radiusY: y(17.0) }, brush);
            set(look::on_white(lit), 1.0);
            if side {
                self.gfx.icon(t, icon, at(x + w / 2.0), y(top + 17.0), y(15.0), brush);
            } else {
                let label_w = self.gfx.measure(label, &self.gfx.fonts.tab_active) / s;
                let start = x + (w - label_w - 22.0) / 2.0;
                self.gfx.icon(t, icon, at(start + 7.0), y(top + 17.0), y(14.0), brush);
                self.gfx.text(t, label, &self.gfx.fonts.tab_active, rect(at(start + 21.0), y(top), at(x + w), y(top + 34.0)), brush);
            }
            t.SetTransform(&outer);
            hits.push((r, action));
        }
        if self.app_rows().is_some() {
            hits.extend(self.draw_apps(t, brush, top + QUICK_H, ox, w_box, alpha));
        }
        if self.layouts_open {
            hits.extend(self.draw_layouts(t, brush, top + QUICK_H, ox, w_box, alpha));
        }
        hits
    }

    /// Each app making sound, with its own volume.
    unsafe fn draw_apps(&self, t: &ID2D1RenderTarget, brush: &ID2D1Brush, top: f32, ox: f32, w_box: f32, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let mut hits = Vec::new();
        let s = self.dpi_scale;
        let at = |x: f32| ox + x * s;
        let y = |v: f32| v * s;
        let fonts = &self.gfx.fonts;
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let height = self.app_rows().unwrap_or(1) as f32 * APP_ROW + 8.0;
        self.stagger(t, 5);
        set(0xFFFFFF, 0.06);
        t.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(at(0.0), y(top), at(w_box), y(top + height)), radiusX: y(head::TILE), radiusY: y(head::TILE) }, brush);
        if self.sound.apps.is_empty() {
            set(0x98989F, 1.0);
            self.gfx.text(t, "No apps are playing sound", &fonts.bubble_text, rect(at(14.0), y(top), at(w_box), y(top + height)), brush);
        }
        // The name on the left; the slider takes the rest (more of it on the narrow card).
        let bar_x = if w_box < 300.0 { w_box * 0.46 } else { 210.0 };
        for (i, app) in self.sound.apps.iter().take(MAX_APPS).enumerate() {
            self.stagger(t, look::LISTED + i);
            let mid = top + 4.0 + (i as f32 + 0.5) * APP_ROW;
            set(0xFFFFFF, 1.0);
            self.gfx.text(t, &app.name, &fonts.bubble_text, rect(at(14.0), y(mid - 12.0), at(bar_x - 10.0), y(mid + 12.0)), brush);
            let (x0, x1) = (at(bar_x), at(w_box - 52.0));
            let level = self.fx_grip(look::fx_id(("app", app.pid)), app.volume, 0.0).clamp(0.0, 1.0);
            let action = Action::AppVolume { pid: app.pid, x0, x1 };
            let thick = y(4.0 + 2.0 * self.hot(&action));
            let bar = |x1: f32| D2D1_ROUNDED_RECT { rect: rect(x0, y(mid) - thick, x1, y(mid) + thick), radiusX: thick, radiusY: thick };
            set(0xFFFFFF, 0.14);
            t.FillRoundedRectangle(&bar(x1), brush);
            self.brush.SetColor(&self.accent_now());
            self.brush.SetOpacity(alpha);
            t.FillRoundedRectangle(&bar((x0 + (x1 - x0) * level).max(x0 + 2.0 * thick)), brush);
            set(0x98989F, 1.0);
            self.gfx.text(t, &format!("{}%", (app.volume * 100.0).round() as u32), &fonts.time_right, rect(at(w_box - 48.0), y(mid - 10.0), at(w_box - 12.0), y(mid + 10.0)), brush);
            hits.push((rect(x0 - y(6.0), y(mid - 14.0), x1 + y(6.0), y(mid + 14.0)), action));
        }
        hits
    }
}
