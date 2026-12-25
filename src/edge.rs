//! Which screen edge the notch sits on. The content is always drawn upright, laid out on a
//! canvas as if the notch hung from the top edge; these mappings put it on the real window.
//! - Top: as drawn. Bottom: the content moves down to the edge (the card opens upward) and
//!   the shape and shadow flip.
//! - Left / right: the content box sits against that edge, centred along it, still upright
//!   (the open card slides out sideways). Only the shape and shadow turn 90°, so the notch
//!   hugs the side edge. The closed notch there uses tall layouts (home.rs).
//!
//! Sizes: the notch's springs are the content box (`box_w` across, `box_h` down). Along the
//! edge / in from the edge that's (box_w, box_h) at the top and bottom, (box_h, box_w) on
//! the sides.

use windows::Win32::Foundation::RECT;
use windows_numerics::Matrix3x2;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Edge {
    #[default]
    Top,
    Bottom,
    Left,
    Right,
}

/// The choices, in Settings and tray order: (label, edge, settings.ini key).
pub const EDGES: [(&str, Edge, &str); 4] = [("Top", Edge::Top, "top"), ("Bottom", Edge::Bottom, "bottom"), ("Left", Edge::Left, "left"), ("Right", Edge::Right, "right")];

impl Edge {
    pub fn key(self) -> &'static str {
        EDGES.iter().find(|e| e.1 == self).map_or("top", |e| e.2)
    }

    pub fn from_key(text: &str) -> Option<Edge> {
        EDGES.iter().find(|e| e.2 == text.trim()).map(|e| e.1)
    }

    pub fn sideways(self) -> bool {
        matches!(self, Edge::Left | Edge::Right)
    }

    /// (along the edge, in from the edge) for a content box or a window/canvas size.
    pub fn along_depth(self, w: f32, h: f32) -> (f32, f32) {
        if self.sideways() { (h, w) } else { (w, h) }
    }

    /// The same in whole pixels; and back.
    pub fn along_depth_px(self, (w, h): (i32, i32)) -> (i32, i32) {
        if self.sideways() { (h, w) } else { (w, h) }
    }

    /// The shape is built as if hanging from the top of an (along × depth) canvas; this puts
    /// it on the `w`×`h` window.
    pub fn shape_transform(self, w: f32, h: f32) -> Matrix3x2 {
        let m = |m11, m12, m21, m22, m31, m32| Matrix3x2 { M11: m11, M12: m12, M21: m21, M22: m22, M31: m31, M32: m32 };
        match self {
            Edge::Top => Matrix3x2::identity(),
            Edge::Bottom => m(1.0, 0.0, 0.0, -1.0, 0.0, h), // (x, h - y)
            Edge::Left => m(0.0, 1.0, 1.0, 0.0, 0.0, 0.0),  // (y, x)
            Edge::Right => m(0.0, 1.0, -1.0, 0.0, w, 0.0),  // (w - y, x)
        }
    }

    /// Where the content (drawn upright, centred across a `w`×`h` canvas, from y = 0) goes in
    /// the window, for a `box_w`×`box_h` content box: just moved, never turned.
    pub fn content_offset(self, w: f32, h: f32, box_w: f32, box_h: f32) -> (f32, f32) {
        let down = (h - box_h) / 2.0; // centred along a side edge
        match self {
            Edge::Top => (0.0, 0.0),
            Edge::Bottom => (0.0, h - box_h),
            Edge::Left => (box_w / 2.0 - w / 2.0, down),
            Edge::Right => (w / 2.0 - box_w / 2.0, down),
        }
    }

    /// A window point → (along the edge, in from the edge), on the shape's canvas.
    pub fn to_edge(self, x: f32, y: f32, w: f32, h: f32) -> (f32, f32) {
        match self {
            Edge::Top => (x, y),
            Edge::Bottom => (x, h - y),
            Edge::Left => (y, x),
            Edge::Right => (y, w - x),
        }
    }

    /// Where shape-canvas pixel (along, depth) lands in a window `win_w` pixels wide and
    /// `win_h` tall (the shadow is turned pixel by pixel).
    pub fn pixel(self, along: usize, depth: usize, win_w: usize, win_h: usize) -> (usize, usize) {
        match self {
            Edge::Top => (along, depth),
            Edge::Bottom => (along, win_h - 1 - depth),
            Edge::Left => (depth, along),
            Edge::Right => (win_w - 1 - depth, along),
        }
    }

    /// The window's top-left corner: against this edge of the work area (so it sits beside
    /// a taskbar on that edge, not over it), centred along the monitor.
    pub fn place(self, monitor: RECT, work: RECT, win_w: i32, win_h: i32) -> (i32, i32) {
        let centre_x = monitor.left + (monitor.right - monitor.left - win_w) / 2;
        let centre_y = monitor.top + (monitor.bottom - monitor.top - win_h) / 2;
        match self {
            Edge::Top => (centre_x, work.top),
            Edge::Bottom => (centre_x, work.bottom - win_h),
            Edge::Left => (work.left, centre_y),
            Edge::Right => (work.right - win_w, centre_y),
        }
    }
}

#[cfg(test)]
#[path = "tests/edge.rs"]
mod tests;
