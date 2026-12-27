//! Settings > About > Release notes: what this version brings, a line each, in the same technical words as the
//! rest of Settings (user, 27 Dec 2026: "write professional"); the long story is in CHANGELOG.md. New ones go at
//! the top of theirs, and with a new version all of it starts afresh.

pub(crate) const NEW: [&str; 8] = [
    "Settings: a new layout with search, fewer pages and a preview.",
    "Clipboard: a new layout with a ring for each kind of entry.",
    "Clipboard: shows the source app and the time of each entry.",
    "Windows + Tab: all windows and desktops, as Panorama or Spread.",
    "Alt + Tab: live previews of your windows on a curved wall.",
    "Alt + Tab: Delete closes the selected window.",
    "Layout bar: suggests open windows for the remaining areas.",
    "Layout bar: windows are placed edge to edge, without a gap.",
];

pub(crate) const FIXED: [&str; 4] = [
    "Bright elements in Settings shimmered through its Acrylic background.",
    "Colour gradients behind Acrylic showed visible bands.",
    "The notch, top bar and dock were hidden over some maximised apps.",
    "An automatically hidden top bar did not appear on the empty desktop.",
];
