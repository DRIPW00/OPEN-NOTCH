//! Settings > About > Release notes: what this version brings, a line each, in the same technical words as the
//! rest of Settings (user, 27 Dec 2026: "write professional"); the long story is in CHANGELOG.md. New ones go at
//! the top of theirs, and with a new version all of it starts afresh.

pub(crate) const NEW: [&str; 7] = [
    "Appearance: Liquid, a glass material that refracts what is behind it.",
    "Appearance: Graphite, an opaque dark material with a fine grain.",
    "Appearance: presets and controls for blur, saturation and grain.",
    "Appearance: continuous corners.",
    "Appearance: motion follows the Windows animation effects setting.",
    "Text moves smoothly in animations.",
    "Lower processor use when Settings opens and the top bar or dock slides.",
];

pub(crate) const FIXED: [&str; 1] = [
    "The colours behind the top bar and dock could show stripes.",
];
