//! Settings > What's new: what this version brings, for everyone. A few plain words each, as you'd say
//! them to a child (user, 27 Dec 2026); the long story is in CHANGELOG.md. New ones go at the top of
//! theirs, and with a new version all of it starts afresh.

/// (what, and a little more)
pub(crate) const NEW: [(&str, &str); 15] = [
    ("Start is tidy", "Only your apps. No manuals, no uninstallers"),
    ("Start has layouts", "Icons, List, Groups or Two sides. You pick"),
    ("New apps say New", "They're in Start with the apps you use most"),
    ("What's new", "This page. It tells you what changed"),
    ("The new desktop is on", "Our own bar, dock and Start. You can turn it off in General"),
    ("Limits for more AI apps", "Codex, Copilot and Antigravity, not only Claude"),
    ("The dock and the notch are one", "Put the notch at the bottom to see it"),
    ("The sides look better", "Put the notch on the left or the right"),
    ("Drag a window to the top", "A bar shows where it can go"),
    ("Your own window layouts", "Draw them in Settings, under Windows"),
    ("Reminders that come back", "Type: gym every monday 6pm"),
    ("More weather", "Click the weather to see the next days"),
    ("The dock can grow", "Make it taller or longer"),
    ("A dot when there's an update", "It's on the gear"),
    ("Screen time counts better", "It's still in testing, so it's off at first"),
];

pub(crate) const FIXED: [(&str, &str); 9] = [
    ("No more flicker", "When menus and messages open"),
    ("Smooth on the dock", "The notch opens and closes in one move"),
    ("Every app has its icon in the dock", "Some were missing"),
    ("A click on an app opens the app", "Sometimes it opened a menu"),
    ("The right message opens", "When you click one of many"),
    ("No more cut off words", "On the left and the right"),
    ("The right window shines through", "Settings showed the wrong one behind it"),
    ("The dock works with a hidden taskbar", "It was gone before"),
    ("Safer updates", "If a new version breaks, the old one comes back"),
];
