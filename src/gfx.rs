//! Drawing helpers for the notch: icons (vector, from SVG path data), text and album art.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::hash_map::{Entry, HashMap};
use std::hash::{Hash, Hasher};

use windows::core::{w, Interface, Result};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use crate::canvas::{self, Canvas, Key};
use windows_numerics::{Matrix3x2, Vector2};

pub fn rgb(hex: u32, alpha: f32) -> D2D1_COLOR_F {
    if let Some(faint) = crate::glass::patch(hex) {
        let [r, g, b] = crate::theme::tinted();
        return D2D1_COLOR_F { r, g, b, a: alpha * faint };
    }
    if crate::theme::on() {
        if let Some([r, g, b]) = crate::theme::instead(hex) {
            return D2D1_COLOR_F { r, g, b, a: alpha };
        }
    }
    D2D1_COLOR_F {
        r: ((hex >> 16) & 0xFF) as f32 / 255.0,
        g: ((hex >> 8) & 0xFF) as f32 / 255.0,
        b: (hex & 0xFF) as f32 / 255.0,
        a: alpha,
    }
}

thread_local! {
    static MOVES: Cell<bool> = const { Cell::new(false) };
}

/// What's drawn from here on is on its way somewhere (or it isn't any more). Direct2D puts words on whole rows of pixels,
/// which makes them sharp at rest and jump from row to row as they move.
pub fn moves(on: bool) {
    MOVES.set(on);
}

/// How words are laid on: exactly where they are while they move.
pub fn laid() -> D2D1_DRAW_TEXT_OPTIONS {
    if MOVES.get() { D2D1_DRAW_TEXT_OPTIONS_NO_SNAP } else { D2D1_DRAW_TEXT_OPTIONS_NONE }
}

/// Classic has one cut of Windows' font for all sizes, as it always had. (Before anything is drawn with: `frame::drawing`.)
static ONE_CUT: AtomicBool = AtomicBool::new(false);

pub fn one_cut(on: bool) {
    ONE_CUT.store(on, Ordering::Relaxed);
}

/// Is it one that has colours of its own, or makes the one before it?
fn is_emoji(c: char) -> bool {
    matches!(c as u32, 0x1F000..=0x1FBFF | 0x2300..=0x23FF | 0x2600..=0x27BF | 0x2B00..=0x2BFF | 0xFE0F)
}

pub fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F { left, top, right, bottom }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    Previous,
    Next,
    Play,
    Pause,
    Shuffle,
    Repeat,
    Note,
    Mic,
    Camera,
    Bolt,
    ChevronLeft,
    ChevronRight,
    Speaker,
    Mute,
    Sun,
    Headphones,
    ChevronDown,
    Check,
    Wifi,
    WifiPart(u32),
    Bluetooth,
    Refresh,
    Lock,
    Pin,
    PinSolid,
    ArrowDown,
    Close,
    Gear,
    Grip,
    CapsLock,
    Moon,
    Cup,
    Mixer,
    MicOff,
    Clip,
    Power,
    SignOut,
    Search,
    Apps,
    Info,
    Bell,
    Palette,
    Home,
    Chip,
    Tray,
    Clock,
    Star,
    Send,
    Todo,
    Pad,
    Plus,
    Cloud,
    Rain,
    Snow,
    Fog,
    Storm,
    Dropper,
    Scan,
    Layout,
    Keyboard,
    Globe,
    Equals,
    Face,
    Shield,
    Folder,
    Trash,
    Code,
    Pilot,
    Arch,
    /// Settings' pages.
    Half,
    Drop,
    Stack,
    Gauge,
    TopBar,
    DockBar,
    Panes,
    Wallpaper,
}

/// Icons as 24×24 SVG-style paths (same shapes as the design).
/// `true` = filled, `false` = drawn as a 2px line.
const ICONS: [(Icon, bool, &str); 80] = [
    (Icon::Wallpaper, false, "M3.5 5 H20.5 V19 H3.5 Z M4.5 16.5 L9.5 11.5 L13.5 15.5 L16 13 L19.5 16.5 M15.5 7.8 A1.3 1.3 0 1 1 15.5 10.4 A1.3 1.3 0 1 1 15.5 7.8 Z"),
    (Icon::Half, false, "M12 3 A9 9 0 1 1 12 21 A9 9 0 1 1 12 3 Z M12 3 V21 M14.2 3.8 V20.2 M16.4 5 V19 M18.6 7 V17"),
    (Icon::Drop, false, "M3 5 H7 A2 2 0 0 1 9 7 A2.5 2.5 0 0 0 11.5 9.5 H12.5 A2.5 2.5 0 0 0 15 7 A2 2 0 0 1 17 5 H21 M12 14 V20.5 M9 17.5 L12 20.5 L15 17.5"),
    (Icon::Stack, false, "M4 9 H20 V20 H4 Z M6.5 5 H17.5"),
    (Icon::Gauge, false, "M4.6 17.5 A8.6 8.6 0 1 1 19.4 17.5 M12 14 L15.8 9.5"),
    (Icon::TopBar, false, "M3.5 5 H20.5 V19 H3.5 Z M3.5 9.5 H20.5"),
    (Icon::DockBar, false, "M3.5 5 H20.5 V19 H3.5 Z M8.5 15 H15.5"),
    (Icon::Panes, false, "M3.5 9 H15 V20.5 H3.5 Z M8.5 4 H20.5 V15.5"),
    (Icon::Shield, false, "M12 3 L19 5.8 V11.5 A9.5 9.5 0 0 1 12 20.8 A9.5 9.5 0 0 1 5 11.5 V5.8 Z"),
    (Icon::Folder, false, "M3.5 7 A1.8 1.8 0 0 1 5.3 5.2 H9.2 L11.4 7.6 H18.7 A1.8 1.8 0 0 1 20.5 9.4 V17 A1.8 1.8 0 0 1 18.7 18.8 H5.3 A1.8 1.8 0 0 1 3.5 17 Z"),
    (Icon::Trash, false, "M4.5 7 H19.5 M9.5 7 V4.5 H14.5 V7 M6.5 7 L7.4 19.5 H16.6 L17.5 7 M10.2 10.5 V16 M13.8 10.5 V16"),
    (Icon::Code, false, "M5 7 L10 12 L5 17 M12.5 17.5 H19"),
    (Icon::Pilot, false, "M4 13.5 A8 7.5 0 0 1 20 13.5 V16.2 A9.5 6 0 0 1 4 16.2 Z M9.2 13 V15.6 M14.8 13 V15.6"),
    (Icon::Arch, false, "M3.5 20 A22.8 22.8 0 0 0 8.4 7 A3.65 3.65 0 0 1 15.6 7 A22.8 22.8 0 0 0 20.5 20 A14 14 0 0 1 15.4 15.6 A4.2 4.2 0 0 0 8.6 15.6 A14 14 0 0 1 3.5 20 Z"),
    (Icon::Face, false, "M12 3 A9 9 0 1 1 12 21 A9 9 0 1 1 12 3 Z M9 9.5 V10 M15 9.5 V10 M8 14 A4.8 4.8 0 0 0 16 14"),
    (Icon::Equals, false, "M6 9.5 H18 M6 14.5 H18"),
    (Icon::Todo, false, "M3.5 6.5 L5.5 8.5 L8.5 4.5 M12 6.5 H21 M3.5 16.5 L5.5 18.5 L8.5 14.5 M12 16.5 H21"),
    (Icon::Plus, false, "M12 5 V19 M5 12 H19"),
    (Icon::Pad, false, "M8 6 H16 A5 5 0 0 1 20.9 10 L21.9 15.5 A2.6 2.6 0 0 1 17.4 17.6 L15.5 15 H8.5 L6.6 17.6 A2.6 2.6 0 0 1 2.1 15.5 L3.1 10 A5 5 0 0 1 8 6 Z M8 9 V12 M6.5 10.5 H9.5 M15 11.5 V11.6 M17.5 9.5 V9.6"),
    (Icon::Cloud, false, "M7 18 H17 A4 4 0 0 0 17.6 10.1 A6 6 0 0 0 6.2 9.6 A4.3 4.3 0 0 0 7 18 Z"),
    (Icon::Rain, false, "M7 14 H17 A3.7 3.7 0 0 0 17.5 6.8 A5.8 5.8 0 0 0 6.4 6.4 A3.9 3.9 0 0 0 7 14 Z M8.5 17.5 L7.5 20.5 M12.5 17.5 L11.5 20.5 M16.5 17.5 L15.5 20.5"),
    (Icon::Snow, false, "M7 14 H17 A3.7 3.7 0 0 0 17.5 6.8 A5.8 5.8 0 0 0 6.4 6.4 A3.9 3.9 0 0 0 7 14 Z M8 18 V18.1 M12 20 V20.1 M16 18 V18.1"),
    (Icon::Fog, false, "M7 13 H17 A3.7 3.7 0 0 0 17.5 5.8 A5.8 5.8 0 0 0 6.4 5.4 A3.9 3.9 0 0 0 7 13 Z M5 17 H19 M8 20.5 H16"),
    (Icon::Storm, false, "M7 14 H17 A3.7 3.7 0 0 0 17.5 6.8 A5.8 5.8 0 0 0 6.4 6.4 A3.9 3.9 0 0 0 7 14 Z M12.5 15 L10 18.5 H13.5 L11.5 22"),
    (Icon::Dropper, false, "M20.5 3.5 A2.6 2.6 0 0 0 16.8 3.5 L13.5 6.8 L17.2 10.5 L20.5 7.2 A2.6 2.6 0 0 0 20.5 3.5 M12 5.5 L18.5 12 M14 7.5 L5 16.5 V19 H7.5 L16.5 10"),
    (Icon::Scan, false, "M4 8 V4 H8 M16 4 H20 V8 M20 16 V20 H16 M8 20 H4 V16 M8 9 H16 M8 12 H16 M8 15 H13"),
    (Icon::Layout, false, "M4 5 H20 V19 H4 Z M12 5 V19 M12 12 H20"),
    (Icon::Keyboard, false, "M3 7 H21 V17 H3 Z M7 10.5 V10.6 M12 10.5 V10.6 M17 10.5 V10.6 M8 14 H16"),
    (Icon::Globe, false, "M12 3 A9 9 0 1 1 12 21 A9 9 0 1 1 12 3 Z M3 12 H21 M12 3 A13 13 0 0 1 12 21 M12 3 A13 13 0 0 0 12 21"),
    (Icon::Home, false, "M4 11 L12 4 L20 11 V20 H14.5 V14.5 H9.5 V20 H4 Z"),
    (Icon::Chip, false, "M7 7 H17 V17 H7 Z M10 3 V7 M14 3 V7 M10 17 V21 M14 17 V21 M3 10 H7 M3 14 H7 M17 10 H21 M17 14 H21"),
    (Icon::Tray, false, "M4 13 L6.5 5 H17.5 L20 13 V19 H4 Z M4 13 H9 A3 3 0 0 0 15 13 H20"),
    (Icon::Clock, false, "M12 3 A9 9 0 1 1 12 21 A9 9 0 1 1 12 3 Z M12 7 V12 L15.5 14"),
    (Icon::Star, false, "M12 3.5 V20.5 M4.6 7.75 L19.4 16.25 M19.4 7.75 L4.6 16.25"),
    (Icon::Send, false, "M12 20 V5 M6 11 L12 5 L18 11"),
    (Icon::Bell, false, "M6 16 V11 A6 6 0 0 1 18 11 V16 L20 18.5 H4 L6 16 M10 21.5 H14 M12 3 V5"),
    (Icon::Palette, false, "M12 3 A9 9 0 1 0 12 21 A2 2 0 0 0 13.5 17.6 A2 2 0 0 1 15 14.5 H17.5 A3.5 3.5 0 0 0 21 11 A9 8 0 0 0 12 3 M7.5 11.5 V11.6 M10 7.5 V7.6 M14.5 7.5 V7.6"),
    (Icon::Info, false, "M12 3 A9 9 0 1 1 12 21 A9 9 0 1 1 12 3 Z M12 11 V16.5 M12 7.4 V7.8"),
    (Icon::Previous, true, "M19 20 L9 12 L19 4 Z M4 4 H6.5 V20 H4 Z"),
    (Icon::Next, true, "M5 4 L15 12 L5 20 Z M17.5 4 H20 V20 H17.5 Z"),
    (Icon::Play, true, "M7 4 L20 12 L7 20 Z"),
    (Icon::Pause, true, "M6 4 H10 V20 H6 Z M14 4 H18 V20 H14 Z"),
    (Icon::Shuffle, false, "M16 3 H21 V8 M4 20 L21 3 M21 16 V21 H16 M15 15 L21 21 M4 4 L9 9"),
    (
        Icon::Repeat,
        false,
        "M17 1 L21 5 L17 9 M3 11 V9 A4 4 0 0 1 7 5 H21 M7 23 L3 19 L7 15 M21 13 V15 A4 4 0 0 1 17 19 H3",
    ),
    (
        Icon::Note,
        false,
        "M9 18 V5 L21 3 V16 M9 18 A3 3 0 1 1 3 18 A3 3 0 1 1 9 18 M21 16 A3 3 0 1 1 15 16 A3 3 0 1 1 21 16",
    ),
    (
        Icon::Mic,
        false,
        "M12 2 A3 3 0 0 0 9 5 V12 A3 3 0 0 0 15 12 V5 A3 3 0 0 0 12 2 Z M19 10 V12 A7 7 0 0 1 5 12 V10 M12 19 V22",
    ),
    (Icon::Bolt, true, "M13 2 L4 14 H11 L10 22 L20 10 H13 Z"),
    (Icon::ChevronLeft, false, "M15 5 L8 12 L15 19"),
    (Icon::ChevronRight, false, "M9 5 L16 12 L9 19"),
    (
        Icon::Camera,
        false,
        "M16 10 L22 6 V18 L16 14 M4 6 H14 A2 2 0 0 1 16 8 V16 A2 2 0 0 1 14 18 H4 A2 2 0 0 1 2 16 V8 A2 2 0 0 1 4 6 Z",
    ),
    (Icon::Speaker, false, "M11 5 L6 9 H2 V15 H6 L11 19 Z M15.5 8.5 A5 5 0 0 1 15.5 15.5 M19 5 A10 10 0 0 1 19 19"),
    (Icon::Mute, false, "M11 5 L6 9 H2 V15 H6 L11 19 Z M22 9 L16 15 M16 9 L22 15"),
    (
        Icon::Sun,
        false,
        "M12 8 A4 4 0 1 1 12 16 A4 4 0 1 1 12 8 Z M12 2 V4 M12 20 V22 M4.9 4.9 L6.3 6.3 M17.7 17.7 L19.1 19.1 M2 12 H4 M20 12 H22 M4.9 19.1 L6.3 17.7 M17.7 6.3 L19.1 4.9",
    ),
    (
        Icon::Headphones,
        false,
        "M3 18 V12 A9 9 0 0 1 21 12 V18 M21 19 A2 2 0 0 1 19 21 H18 V15 H21 Z M3 19 A2 2 0 0 0 5 21 H6 V15 H3 Z",
    ),
    (Icon::ChevronDown, false, "M6 9 L12 15 L18 9"),
    (Icon::Check, false, "M20 6 L9 17 L4 12"),
    (
        Icon::Wifi,
        false,
        "M2 9 A15 15 0 0 1 22 9 M5.5 12.5 A10 10 0 0 1 18.5 12.5 M8.8 16 A5 5 0 0 1 15.2 16 M11.9 19.5 L12.1 19.5",
    ),
    // The same in parts, from the dot outwards.
    (Icon::WifiPart(0), false, "M11.9 19.5 L12.1 19.5"),
    (Icon::WifiPart(1), false, "M8.8 16 A5 5 0 0 1 15.2 16"),
    (Icon::WifiPart(2), false, "M5.5 12.5 A10 10 0 0 1 18.5 12.5"),
    (Icon::WifiPart(3), false, "M2 9 A15 15 0 0 1 22 9"),
    (Icon::Bluetooth, false, "M7 7 L17 17 L12 22 V2 L17 7 L7 17"),
    (Icon::Refresh, false, "M21 12 A9 9 0 1 1 18.4 5.6 M21 3 V9 H15"),
    (Icon::Lock, false, "M8 11 V7 A4 4 0 0 1 16 7 V11 M5 11 H19 V21 H5 Z"),
    (Icon::Pin, false, "M8 3 H16 M9.5 3 V10 L6.5 14 H17.5 L14.5 10 V3 M12 14 V21"),
    // Same pin, filled in (shown while pinned).
    (Icon::PinSolid, true, "M7 2 H17 V4 H15.5 V9.6 L18.8 15 H5.2 L8.5 9.6 V4 H7 Z M11 15 H13 V22 H11 Z"),
    (Icon::ArrowDown, false, "M12 4 V15 M7 10 L12 15 L17 10 M5 20 H19"),
    (Icon::Close, false, "M6 6 L18 18 M18 6 L6 18"),
    (
        Icon::Gear,
        false,
        "M22.4 10.5 L22.4 13.5 L19.7 14.0 L18.9 16.1 L20.4 18.3 L18.3 20.4 L16.1 18.9 L14.0 19.7 L13.5 22.4 L10.5 22.4 L10.0 19.7 L7.9 18.9 L5.7 20.4 L3.6 18.3 L5.1 16.1 L4.3 14.0 L1.6 13.5 L1.6 10.5 L4.3 10.0 L5.1 7.9 L3.6 5.7 L5.7 3.6 L7.9 5.1 L10.0 4.3 L10.5 1.6 L13.5 1.6 L14.0 4.3 L16.1 5.1 L18.3 3.6 L20.4 5.7 L18.9 7.9 L19.7 10.0 Z M12 8.5 A3.5 3.5 0 1 1 12 15.5 A3.5 3.5 0 1 1 12 8.5 Z",
    ),
    // Drag handle (two columns of three dots, as short strokes)
    (Icon::Grip, false, "M9 6 L9 6.1 M15 6 L15 6.1 M9 12 L9 12.1 M15 12 L15 12.1 M9 18 L9 18.1 M15 18 L15 18.1"),
    // Caps Lock: an outlined up arrow over a bar.
    (Icon::CapsLock, false, "M12 3.5 L20 12 H15.5 V16 H8.5 V12 H4 Z M8.5 20 H15.5"),
    (Icon::Moon, false, "M20 14.5 A8.5 8.5 0 1 1 9.5 4 A7 7 0 0 0 20 14.5 Z"),
    (Icon::Cup, false, "M4 9 H16 V14 A5 5 0 0 1 11 19 H9 A5 5 0 0 1 4 14 Z M16 10 H18 A2.5 2.5 0 0 1 18 15 H16 M8 3 V6 M12 3 V6"),
    (Icon::Mixer, false, "M6 4 V9 M6 13 V20 M12 4 V5 M12 9 V20 M18 4 V13 M18 17 V20 M4 11 H8 M10 7 H14 M16 15 H20"),
    (Icon::MicOff, false, "M12 2 A3 3 0 0 0 9 5 V12 A3 3 0 0 0 15 12 V5 A3 3 0 0 0 12 2 Z M19 10 V12 A7 7 0 0 1 5 12 V10 M12 19 V22 M4 4 L20 20"),
    (Icon::Clip, false, "M9 3.5 H15 V7 H9 Z M9 5 H6 V21 H18 V5 H15"),
    (Icon::Power, false, "M12 3 V12 M7 6.8 A8 8 0 1 0 17 6.8"),
    (Icon::SignOut, false, "M13 4 H5 V20 H13 M10 12 H21 M17 8 L21 12 L17 16"),
    (Icon::Search, false, "M10.5 4 A6.5 6.5 0 1 1 10.5 17 A6.5 6.5 0 1 1 10.5 4 Z M15.3 15.3 L20.5 20.5"),
    (Icon::Apps, false, "M4 4 H10 V10 H4 Z M14 4 H20 V10 H14 Z M4 14 H10 V20 H4 Z M14 14 H20 V20 H14 Z"),
];

pub struct Fonts {
    pub title: IDWriteTextFormat,
    pub artist: IDWriteTextFormat,
    /// The song on the closed notch while music plays.
    pub closed_song: IDWriteTextFormat,
    pub tab: IDWriteTextFormat,
    pub tab_active: IDWriteTextFormat,
    pub time: IDWriteTextFormat,
    pub time_right: IDWriteTextFormat,
    pub badge: IDWriteTextFormat,
    pub clock: IDWriteTextFormat,
    pub clock_day: IDWriteTextFormat,
    pub clock_big: IDWriteTextFormat,
    /// The new look's Home clock.
    pub clock_huge: IDWriteTextFormat,
    pub marker: IDWriteTextFormat,
    pub date: IDWriteTextFormat,
    pub date_day: IDWriteTextFormat,
    pub tile_day: IDWriteTextFormat,
    pub tile_number: IDWriteTextFormat,
    pub battery_big: IDWriteTextFormat,
    pub battery_status: IDWriteTextFormat,
    pub caption: IDWriteTextFormat,
    pub bubble_title: IDWriteTextFormat,
    pub bubble_text: IDWriteTextFormat,
    /// Controls page / volume HUD
    pub pill: IDWriteTextFormat,
    /// The lyric line being sung.
    pub lyric: IDWriteTextFormat,
    pub percent: IDWriteTextFormat,
    pub kind: IDWriteTextFormat,
    /// System page
    pub ring_value: IDWriteTextFormat,
    /// Claude page
    pub ring_big: IDWriteTextFormat,
    pub label_center: IDWriteTextFormat,
    pub small_center: IDWriteTextFormat,
    /// Settings: a page's name, a row's, its choices, and what a slider says.
    pub heading: IDWriteTextFormat,
    pub body: IDWriteTextFormat,
    pub choice: IDWriteTextFormat,
    pub value: IDWriteTextFormat,
    /// Copied code.
    pub code: IDWriteTextFormat,
}

/// A text, its font, and its size and colour.
type Line = (String, usize, [u32; 6]);

pub struct Gfx {
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    pub fonts: Fonts,
    icons: Vec<(Icon, bool, ID2D1PathGeometry)>,
    round: ID2D1StrokeStyle,
    dashed: ID2D1StrokeStyle,
    /// Texts as they were laid out: by what they say, in which font, and how much room they have.
    texts: RefCell<HashMap<u64, IDWriteTextLayout>>,
    /// Lines with emoji in them, drawn.
    lines: RefCell<HashMap<Line, ID2D1Bitmap>>,
    /// How wide texts are: by what they say, in which font.
    widths: RefCell<HashMap<u64, f32>>,
}

impl Gfx {
    pub unsafe fn new(factory: &ID2D1Factory, scale: f32) -> Result<Gfx> {
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let fonts = make_fonts(&dwrite, scale)?;
        let mut icons = Vec::new();
        for (icon, filled, d) in ICONS {
            icons.push((icon, filled, svg_path(factory, d, filled)?));
        }
        let round = factory.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                dashStyle: D2D1_DASH_STYLE_SOLID,
                dashOffset: 0.0,
            },
            None,
        )?;
        let dashed = factory.CreateStrokeStyle(
            &D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND,
                endCap: D2D1_CAP_STYLE_ROUND,
                dashCap: D2D1_CAP_STYLE_ROUND,
                lineJoin: D2D1_LINE_JOIN_ROUND,
                miterLimit: 10.0,
                dashStyle: D2D1_DASH_STYLE_CUSTOM,
                dashOffset: 0.0,
            },
            Some(&[3.0, 2.5]),
        )?;
        Ok(Gfx { factory: factory.clone(), dwrite, fonts, icons, round, dashed, texts: Default::default(), lines: Default::default(), widths: Default::default() })
    }

    /// Draw an icon centred at (cx, cy), `size` px across.
    pub unsafe fn icon(&self, target: &Canvas, icon: Icon, cx: f32, cy: f32, size: f32, brush: &ID2D1Brush) {
        let Some((_, filled, geometry)) = self.icons.iter().find(|(i, _, _)| *i == icon) else { return };
        // Icon placement, on top of whatever transform is active (e.g. a page sliding).
        let k = size / 24.0;
        let (tx, ty) = (cx - size / 2.0, cy - size / 2.0);
        let mut outer = Matrix3x2::identity();
        target.GetTransform(&mut outer);
        let m = Matrix3x2 {
            M11: k * outer.M11,
            M12: k * outer.M12,
            M21: k * outer.M21,
            M22: k * outer.M22,
            M31: tx * outer.M11 + ty * outer.M21 + outer.M31,
            M32: tx * outer.M12 + ty * outer.M22 + outer.M32,
        };
        target.SetTransform(&m);
        if *filled {
            target.FillGeometry(geometry, brush, None);
        } else {
            target.DrawGeometry(geometry, brush, 2.0, Some(&self.round));
        }
        target.SetTransform(&outer);
    }

    /// The Wi-Fi icon with `lit` of its four parts bright and the rest dim.
    pub unsafe fn wifi(&self, target: &Canvas, lit: u32, cx: f32, cy: f32, size: f32, brush: &ID2D1Brush) {
        let full = brush.GetOpacity();
        for part in 0..4 {
            brush.SetOpacity(if part < lit { full } else { full * 0.28 });
            self.icon(target, Icon::WifiPart(part), cx, cy, size, brush);
        }
        brush.SetOpacity(full);
    }

    /// A line through `points` with round ends and joints.
    pub unsafe fn polyline(&self, target: &Canvas, start: Vector2, points: &[Vector2], width: f32, brush: &ID2D1Brush) {
        let key = points.iter().fold(Key::new(20).f(&[start.X, start.Y]), |k, p| k.f(&[p.X, p.Y]));
        let line = canvas::path(key, || {
            let geometry = self.factory.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            sink.BeginFigure(start, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddLines(points);
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close().map(|_| geometry)
        });
        if let Ok(line) = line {
            target.DrawGeometry(&line, brush, width, Some(&self.round));
        }
    }

    /// A closed shape through `points`: filled, or a line so wide.
    pub unsafe fn shape(&self, target: &Canvas, points: &[Vector2], width: Option<f32>, brush: &ID2D1Brush) {
        let [start, rest @ ..] = points else { return };
        let shape = canvas::path(points.iter().fold(Key::new(21), |k, p| k.f(&[p.X, p.Y])), || {
            let geometry = self.factory.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            sink.BeginFigure(*start, D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(rest);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close().map(|_| geometry)
        });
        if let Ok(shape) = shape {
            match width {
                Some(w) => target.DrawGeometry(&shape, brush, w, Some(&self.round)),
                None => target.FillGeometry(&shape, brush, None),
            }
        }
    }

    /// A dashed rounded outline (drop zones).
    pub unsafe fn dashed_round_rect(&self, target: &Canvas, r: D2D_RECT_F, radius: f32, width: f32, brush: &ID2D1Brush) {
        let shape = D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
        target.DrawRoundedRectangle(&shape, brush, width, Some(&self.dashed));
    }

    /// A ring progress arc around (cx, cy), starting at 12 o'clock and going clockwise.
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn arc(&self, target: &Canvas, cx: f32, cy: f32, r: f32, width: f32, fraction: f32, brush: &ID2D1Brush) {
        let fraction = fraction.clamp(0.0, 1.0);
        if fraction <= 0.001 {
            return;
        }
        if fraction >= 0.999 {
            let e = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: r, radiusY: r };
            target.DrawEllipse(&e, brush, width, Some(&self.round));
            return;
        }
        let angle = std::f32::consts::TAU * fraction - std::f32::consts::FRAC_PI_2;
        let arc = canvas::path(Key::new(22).f(&[cx, cy, r, fraction]), || {
            let geometry = self.factory.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            sink.BeginFigure(Vector2 { X: cx, Y: cy - r }, D2D1_FIGURE_BEGIN_HOLLOW);
            sink.AddArc(&D2D1_ARC_SEGMENT {
                point: Vector2 { X: cx + r * angle.cos(), Y: cy + r * angle.sin() },
                size: D2D_SIZE_F { width: r, height: r },
                rotationAngle: 0.0,
                sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                arcSize: if fraction > 0.5 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
            });
            sink.EndFigure(D2D1_FIGURE_END_OPEN);
            sink.Close().map(|_| geometry)
        });
        if let Ok(arc) = arc {
            target.DrawGeometry(&arc, brush, width, Some(&self.round));
        }
    }

    pub unsafe fn text(&self, target: &Canvas, text: &str, format: &IDWriteTextFormat, r: D2D_RECT_F, brush: &ID2D1Brush) {
        /// So many are kept. A page has some forty.
        const MOST: usize = 400;
        // Laid out anew each time (DrawText), a text takes four times as long as one that's kept.
        let (w, h) = ((r.right - r.left).max(0.0), (r.bottom - r.top).max(0.0));
        let mut key = std::collections::hash_map::DefaultHasher::new();
        (text, format.as_raw() as usize, w.to_bits(), h.to_bits()).hash(&mut key);
        let mut all = self.texts.borrow_mut();
        if all.len() >= MOST {
            all.clear();
        }
        let layout = match all.entry(key.finish()) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => {
                let wide: Vec<u16> = text.encode_utf16().collect();
                let Ok(layout) = self.dwrite.CreateTextLayout(&wide, format, w, h) else { return };
                e.insert(layout)
            }
        };
        target.DrawTextLayout(Vector2 { X: r.left, Y: r.top }, &*layout, brush, D2D1_DRAW_TEXT_OPTIONS_CLIP | laid());
    }

    /// Like `text`, for what people write: emoji in their colours. Drawing one of those takes
    /// milliseconds, so such a line is drawn once and kept as a picture.
    pub unsafe fn rich(&self, target: &Canvas, text: &str, format: &IDWriteTextFormat, r: D2D_RECT_F, brush: &ID2D1Brush) {
        /// So many are kept.
        const MOST: usize = 48;
        if !text.chars().any(is_emoji) {
            return self.text(target, text, format, r, brush);
        }
        let Ok(ink) = brush.cast::<ID2D1SolidColorBrush>().map(|b| b.GetColor()) else { return };
        let (w, h) = ((r.right - r.left).ceil().max(1.0), (r.bottom - r.top).ceil().max(1.0));
        let key = (text.to_string(), format.as_raw() as usize, [w, h, ink.r, ink.g, ink.b, ink.a].map(f32::to_bits));
        let mut lines = self.lines.borrow_mut();
        if lines.len() >= MOST && !lines.contains_key(&key) {
            lines.clear();
        }
        let line = match lines.entry(key) {
            Entry::Occupied(e) => e.into_mut(),
            Entry::Vacant(e) => {
                let draw = || -> Result<ID2D1Bitmap> {
                    let on = target.raw().CreateCompatibleRenderTarget(Some(&D2D_SIZE_F { width: w, height: h }), None, None, D2D1_COMPATIBLE_RENDER_TARGET_OPTIONS_NONE)?;
                    on.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                    let ink = on.CreateSolidColorBrush(&ink, None)?;
                    let wide: Vec<u16> = text.encode_utf16().collect();
                    on.BeginDraw();
                    on.Clear(None);
                    on.DrawText(&wide, format, &rect(0.0, 0.0, w, h), &ink, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL);
                    on.EndDraw(None, None)?;
                    on.GetBitmap()
                };
                let Ok(line) = draw() else { return self.text(target, text, format, r, brush) };
                e.insert(line)
            }
        };
        let (x, y) = (r.left.round(), r.top.round());
        target.DrawBitmap(&*line, &rect(x, y, x + w, y + h), brush.GetOpacity(), D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
    }

    /// One line of text laid out once, to draw and measure many times (no wrapping).
    pub unsafe fn layout(&self, text: &str, format: &IDWriteTextFormat, height: f32) -> Option<IDWriteTextLayout> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        self.dwrite.CreateTextLayout(&wide, format, 10_000.0, height).ok()
    }

    /// A text over several lines, as much of it as goes in that box.
    pub unsafe fn para(&self, text: &str, format: &IDWriteTextFormat, w: f32, h: f32) -> Option<IDWriteTextLayout> {
        /// More isn't seen in any of ours.
        const MOST: usize = 900;
        let wide: Vec<u16> = text.encode_utf16().take(MOST).collect();
        let layout = self.dwrite.CreateTextLayout(&wide, format, w, h).ok()?;
        layout.SetWordWrapping(DWRITE_WORD_WRAPPING_EMERGENCY_BREAK).ok()?;
        layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR).ok()?;
        Some(layout)
    }

    /// Width a piece of text needs, in px.
    pub unsafe fn measure(&self, text: &str, format: &IDWriteTextFormat) -> f32 {
        /// So many are kept: the clock alone makes another each minute.
        const MOST: usize = 500;
        let mut key = std::collections::hash_map::DefaultHasher::new();
        (text, format.as_raw() as usize).hash(&mut key);
        let key = key.finish();
        if let Some(there) = self.widths.borrow().get(&key) {
            return *there;
        }
        let wide = self.measured(text, format);
        let mut all = self.widths.borrow_mut();
        if all.len() >= MOST {
            all.clear();
        }
        all.insert(key, wide);
        wide
    }

    unsafe fn measured(&self, text: &str, format: &IDWriteTextFormat) -> f32 {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let Ok(layout) = self.dwrite.CreateTextLayout(&wide, format, 10_000.0, 1_000.0) else { return 0.0 };
        let mut metrics = DWRITE_TEXT_METRICS::default();
        if layout.GetMetrics(&mut metrics).is_ok() {
            metrics.widthIncludingTrailingWhitespace
        } else {
            0.0
        }
    }
}

/// Upload premultiplied BGRA pixels as a Direct2D bitmap.
pub unsafe fn bitmap(target: &ID2D1RenderTarget, pixels: &[u8], size: u32) -> Result<ID2D1Bitmap> {
    target.CreateBitmap(
        D2D_SIZE_U { width: size, height: size },
        Some(pixels.as_ptr() as *const _),
        size * 4,
        &D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        },
    )
}

/// A picture without transparency, its rows one after another: blue, green, red and nothing.
pub unsafe fn picture(target: &ID2D1RenderTarget, pixels: *const core::ffi::c_void, w: u32, h: u32) -> Result<ID2D1Bitmap> {
    let how = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0 };
    target.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(pixels), w * 4, &how)
}

/// Draw a square bitmap into a rounded square.
pub unsafe fn rounded_image(target: &Canvas, image: &ID2D1Bitmap, x: f32, y: f32, size: f32, radius: f32, opacity: f32) {
    let source = image.GetPixelSize().width.max(1) as f32;
    let k = size / source;
    let how = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
    let place = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x, M32: y };
    let Ok(brush) = canvas::brush(Key::new(30).of(image), (opacity, place), || target.raw().CreateBitmapBrush(image, Some(&how), None)) else { return };
    let r = D2D1_ROUNDED_RECT { rect: rect(x, y, x + size, y + size), radiusX: radius, radiusY: radius };
    target.FillRoundedRectangle(&r, &brush);
}

/// Up to here, and from there on, design px.
const SMALL: f32 = 10.0;
const LARGE: f32 = 18.0;

unsafe fn make_fonts(dwrite: &IDWriteFactory, s: f32) -> Result<Fonts> {
    let make_in = |family: windows::core::PCWSTR, size: f32, weight: DWRITE_FONT_WEIGHT, align: DWRITE_TEXT_ALIGNMENT| -> Result<IDWriteTextFormat> {
        let format = dwrite.CreateTextFormat(
            family,
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size * s,
            w!("en-us"),
        )?;
        format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        format.SetTextAlignment(align)?;
        format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        // Long titles end in "…" instead of being cut mid-letter.
        let sign = dwrite.CreateEllipsisTrimmingSign(&format)?;
        let trimming = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
        format.SetTrimming(&trimming, &sign)?;
        Ok(format)
    };
    // Windows' font has three cuts: open and sturdy for small print, fine and close for headings, and one between.
    let one = ONE_CUT.load(Ordering::Relaxed);
    let cut = |size: f32| if one || size > SMALL && size < LARGE { w!("Segoe UI Variable Text") } else if size <= SMALL { w!("Segoe UI Variable Small") } else { w!("Segoe UI Variable Display") };
    let make = |size, weight, align| make_in(cut(size), size, weight, align);
    let leading = DWRITE_TEXT_ALIGNMENT_LEADING;
    Ok(Fonts {
        title: make(15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, leading)?,
        artist: make(13.0, DWRITE_FONT_WEIGHT_NORMAL, leading)?,
        closed_song: make(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, leading)?,
        tab: make(11.0, DWRITE_FONT_WEIGHT_MEDIUM, leading)?,
        tab_active: make(11.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, leading)?,
        time: make(11.0, DWRITE_FONT_WEIGHT_NORMAL, leading)?,
        time_right: make(11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
        badge: make(8.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER)?,
        clock: make(15.0, DWRITE_FONT_WEIGHT_BOLD, leading)?,
        clock_day: make(15.0, DWRITE_FONT_WEIGHT_BOLD, leading)?,
        clock_big: make(34.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, leading)?,
        clock_huge: make(48.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, leading)?,
        marker: make(13.0, DWRITE_FONT_WEIGHT_MEDIUM, leading)?,
        date: make(13.0, DWRITE_FONT_WEIGHT_NORMAL, leading)?,
        date_day: make(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, leading)?,
        tile_day: make(11.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER)?,
        tile_number: make(25.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER)?,
        battery_big: make(18.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
        battery_status: make(11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
        caption: make(10.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER)?,
        bubble_title: make(11.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, leading)?,
        bubble_text: make(12.0, DWRITE_FONT_WEIGHT_NORMAL, leading)?,
        pill: make(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, leading)?,
        lyric: make(19.0, DWRITE_FONT_WEIGHT_BOLD, leading)?,
        percent: make(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
        kind: make(9.0, DWRITE_FONT_WEIGHT_BOLD, leading)?,
        ring_value: make(13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER)?,
        ring_big: make(19.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER)?,
        label_center: make(11.0, DWRITE_FONT_WEIGHT_BOLD, DWRITE_TEXT_ALIGNMENT_CENTER)?,
        small_center: make(11.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER)?,
        heading: make(20.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, leading)?,
        body: make(14.0, DWRITE_FONT_WEIGHT_NORMAL, leading)?,
        choice: make(13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_CENTER)?,
        value: make(13.0, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_TEXT_ALIGNMENT_TRAILING)?,
        code: make_in(w!("Cascadia Mono"), 11.5, DWRITE_FONT_WEIGHT_SEMI_LIGHT, leading)?,
    })
}

/// Split SVG path data into commands and numbers. Commands may touch their first number
/// ("M19 20"), as is normal in SVG.
fn tokenize(d: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut number = String::new();
    for c in d.chars() {
        if c.is_ascii_alphabetic() {
            if !number.is_empty() {
                tokens.push(std::mem::take(&mut number));
            }
            tokens.push(c.to_string());
        } else if c.is_whitespace() || c == ',' {
            if !number.is_empty() {
                tokens.push(std::mem::take(&mut number));
            }
        } else {
            number.push(c);
        }
    }
    if !number.is_empty() {
        tokens.push(number);
    }
    tokens
}

/// Build a Direct2D path from a small subset of SVG path syntax:
/// absolute M, L, H, V, A and Z.
unsafe fn svg_path(factory: &ID2D1Factory, d: &str, filled: bool) -> Result<ID2D1PathGeometry> {
    let geometry = factory.CreatePathGeometry()?;
    let sink = geometry.Open()?;
    let begin = if filled { D2D1_FIGURE_BEGIN_FILLED } else { D2D1_FIGURE_BEGIN_HOLLOW };

    let tokens = tokenize(d);
    let mut tokens = tokens.iter().map(|t| t.as_str());
    let mut open = false;
    let (mut x, mut y) = (0.0f32, 0.0f32);
    while let Some(command) = tokens.next() {
        let mut num = || tokens.next().and_then(|t| t.parse::<f32>().ok()).unwrap_or(0.0);
        match command {
            "M" => {
                if open {
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                }
                x = num();
                y = num();
                sink.BeginFigure(Vector2 { X: x, Y: y }, begin);
                open = true;
            }
            "L" => {
                x = num();
                y = num();
                sink.AddLine(Vector2 { X: x, Y: y });
            }
            "H" => {
                x = num();
                sink.AddLine(Vector2 { X: x, Y: y });
            }
            "V" => {
                y = num();
                sink.AddLine(Vector2 { X: x, Y: y });
            }
            "A" => {
                let (rx, ry, rotation, large, sweep) = (num(), num(), num(), num(), num());
                x = num();
                y = num();
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: Vector2 { X: x, Y: y },
                    size: D2D_SIZE_F { width: rx, height: ry },
                    rotationAngle: rotation,
                    sweepDirection: if sweep != 0.0 { D2D1_SWEEP_DIRECTION_CLOCKWISE } else { D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE },
                    arcSize: if large != 0.0 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                });
            }
            "Z" if open => {
                sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                open = false;
            }
            _ => {}
        }
    }
    if open {
        sink.EndFigure(D2D1_FIGURE_END_OPEN);
    }
    sink.Close()?;
    Ok(geometry)
}

impl crate::App {
    /// Nothing has been open or drawn for a while: what's drawn with goes, and room on the window
    /// that isn't needed. Windows keeps showing the last picture.
    pub(crate) unsafe fn rest_drawing(&mut self) {
        if self.animating || self.grab.is_some() {
            return self.rest_later();
        }
        let size = self.room();
        if size != (self.px_w, self.px_h) && self.fit_surface(size).is_ok() && crate::glass::on() {
            self.redraw(); // the glass goes by where things are on the window
        }
        self.drop_drawing();
    }
}

#[cfg(test)]
#[path = "tests/gfx.rs"]
mod tests;
