//! Everything clickable (or hoverable) on the open card. `input.rs` carries them out.

use super::Page;
use crate::settings::Part;

/// Something clickable in the open card.
#[derive(Clone, PartialEq)]
pub(crate) enum Action {
    Tab(String),
    Previous,
    PlayPause,
    Next,
    Shuffle,
    Repeat,
    Seek { x0: f32, x1: f32 },
    /// Hovering the camera (privacy::CAMERA) or mic (privacy::MIC) indicator: show who's using it.
    Privacy(u8),
    /// The click strips at the card's left / right edges.
    PagePrev,
    PageNext,
    /// A page dot: go to that page.
    PageDot(usize),
    /// Controls page: the sliders (press and drag), mute, the device pickers and their rows.
    /// A slider from x0 to x1 (left → right; bottom → top when `vertical`).
    Volume { x0: f32, x1: f32, vertical: bool },
    Brightness { x0: f32, x1: f32, vertical: bool },
    Mute,
    Picker { input: bool },
    Device { id: String, input: bool },
    /// Network page: open/close the Wi-Fi (bt = false) or Bluetooth list; rescan; pick one.
    NetList { bt: bool },
    WifiRefresh,
    Wifi(String),
    /// By its address: two can have the same name.
    Bt(u64),
    /// The on/off switch on the Wi-Fi (bt = false) or Bluetooth tile.
    Radio { bt: bool },
    /// The pin in the card's top-right corner: keeps the notch open.
    Pin,
    /// Shelf page: a file tile (press and drag it out), its remove button, "Clear all".
    ShelfItem(usize),
    ShelfRemove(usize),
    ShelfClear,
    /// Wi-Fi password row: the text field, show/hide, Join.
    PwField,
    PwShow,
    PwJoin,
    /// The gear on Home (opens Settings) and Settings' Done button.
    OpenSettings,
    CloseSettings,
    SettingsTab(usize),
    Startup,
    AlwaysShow,
    /// Settings > Notifications > Volume.
    ReplaceFlyouts,
    Lyrics,
    MusicFull,
    GameMode,
    /// Settings > Notifications > Display: index into NOTES.
    Notes(usize),
    /// Settings > General > OpenNotch desktop, Start before other apps; About > Quit.
    Redesign,
    /// Settings > Top bar: show or hide something in the top bar.
    InBar(crate::settings::BarItem),
    /// Settings > Top bar, Dock: they hide until the pointer comes to their edge.
    BarHides,
    DockHides,
    /// ...and a Start button in it.
    DockStart,
    /// Settings > Tabs > Home: the weather and its city; Start menu: currency rates; General: screen time.
    Weather,
    CityBox,
    Rates,
    ScreenTime,
    /// Settings > Dock, Start menu: how Start is laid out.
    StartLook(usize),
    OverviewLook(usize),
    /// Windows' own setting, for all of it.
    Transparency,
    /// Settings > General: one of them, by its place in shortcuts::SHORTCUTS.
    Shortcut(usize),
    /// Settings > Dock: a middle click closes.
    MiddleCloses,
    StartFirst,
    Quit,
    /// Settings > About: look for a newer version, or get it.
    Update,
    /// Home: open or close the month calendar; step its month.
    CalToggle,
    /// Home: the next hours and days of the weather, or not any more.
    Forecast,
    CalMonth(i32),
    /// Back to this month; pick a day (year, month, day).
    CalToday,
    CalDay(i32, i32, i32),
    /// Home's clock: the next thing to show under it.
    Fact,
    /// Music's waveform: the next style.
    EqStyle,
    /// Notifications: open one, away with it, an app's others; away with all; let us read them.
    NoteOpen(u32),
    NoteGone(u32),
    NoteStack(u32),
    NotesClear,
    NotesAllow,
    /// Clipboard page: copy a row again, forget it, forget them all.
    Clip(usize),
    ClipRemove(usize),
    ClipPin(usize),
    ClipFind,
    ClipClear,
    /// Controls' quick row (quick.rs), and an app's volume slider in its list.
    Mixer,
    MicMute,
    Awake,
    Dark,
    Lock,
    ScreenOff,
    Screenshot,
    ShowDesktop,
    /// Settings > AI usage: show one or stop; a tab each (0) or one for all (1).
    Ai(crate::ai::Who),
    AiTabs(usize),
    /// Their limits in place of the clock: all of them, or none.
    AiBars,
    /// Set one of them up, or sign in to it (connect.rs); while that goes on, give it up.
    AiConnect(crate::ai::Who),
    /// Settings > Dock: resting on a window's picture shows the window.
    Peeks,
    /// Copy text off the screen, pick a colour there, the camera mirror.
    GrabText,
    GrabColour,
    Mirror,
    /// Window layouts: the list, keep the windows as they are, put one back, forget it.
    Layouts,
    LayoutSave,
    LayoutBring(usize),
    LayoutGone(usize),
    /// The System page's screen time: the list.
    Usage,
    AppVolume { pid: u32, x0: f32, x1: f32 },
    /// A notification popping up: itself, one of its buttons, its cross, the box to answer in
    /// and the button that sends it.
    Toast,
    ToastButton(usize),
    ToastClose,
    ToastField,
    ToastSend,
    /// To-do: its box, a task's circle and its cross, and away with those done.
    TaskBox,
    TaskTick(u32),
    TaskGone(u32),
    TaskClear,
    /// Home's box with the next task.
    GoTodo,
    /// Timer page: start one of so many minutes; start, pause or go on; a minute more; end it.
    TimerSet(u32),
    /// Its time while it's off: the part that counts so many seconds (1, 60, 3600).
    TimerPart(u32),
    TimerToggle,
    TimerMore,
    TimerStop,
    /// Lyrics a tenth of a second sooner (+1) or later (-1).
    LyricsNudge(i32),
    /// The same for the song showing.
    SongNudge(i32),
    /// Go to a lyric line (its start, ms); show more lines, or fewer.
    LyricSeek(u32),
    LyricsMore,
    /// Settings > Appearance > Style: index into LOOKS.
    Look(usize),
    /// Settings > Appearance: index into MATERIALS, SHAPES.
    Material(usize),
    /// ...and into GLASSES: all of the glass in one go.
    Glass(usize),
    Shape(usize),
    /// Settings: a part of ours, on or off.
    Part(Part),
    /// Settings > Appearance > Motion: whether Windows' own setting counts.
    FollowMotion,
    /// Settings > Appearance > Animation speed option.
    Speed(usize),
    /// Settings > Music > Hide when paused option (index into PAUSED_HIDE).
    PausedHide(usize),
    /// Settings > Behaviour > Hover delay box (click to type in it).
    DelayBox,
    /// Settings > Behaviour > Open on: Hover / Click / Both.
    OpenMode(usize),
    /// Settings > Appearance > Position: index into EDGES.
    Edge(usize),
    /// Settings: a page's show/hide switch, and its drag handle (press and drag to reorder).
    TabToggle(Page),
    TabGrip(usize),
    /// Settings > Wallpaper: enable, pick file/folder, clear, slideshow next/prev, fit, lock sync, live options.
    WallToggle,
    WallPickFile,
    WallPickFolder,
    WallClear,
    WallNext,
    WallPrev,
    WallFit(usize),
    WallSyncLock,
    WallInterval(usize),
    WallShuffle,
    WallOnUnlock,
    WallPauseCovered,
    WallPauseSaver,
    WallMute,
    WallLockSettings,
    WallSaver,
    WallSaverWait(usize),
    WallSaverLock,
    WallSaverClock,
    WallSaverStart,
    WallSkipCurtain,
}

impl Action {
    /// The part a button is, if it can be switched off.
    pub(crate) fn part(&self) -> Option<Part> {
        Some(match self {
            Action::CalToggle => Part::Calendar,
            Action::Forecast => Part::Forecast,
            Action::Fact => Part::Facts,
            Action::Mixer => Part::Mixer,
            Action::MicMute => Part::Mic,
            Action::Awake => Part::Awake,
            Action::Dark => Part::Dark,
            Action::Lock => Part::Lock,
            Action::ScreenOff => Part::ScreenOff,
            Action::Screenshot => Part::Shot,
            Action::ShowDesktop => Part::Desktop,
            Action::GrabText => Part::GrabText,
            Action::GrabColour => Part::GrabColour,
            Action::Mirror => Part::Mirror,
            Action::Layouts => Part::Layouts,
            _ => return None,
        })
    }

    /// The gliding highlight stops here. Sliders, page arrows and lines of lyrics have their own.
    pub(crate) fn glides(&self) -> bool {
        !matches!(self, Action::Privacy(_) | Action::Tab(_) | Action::PagePrev | Action::PageNext | Action::PageDot(_) | Action::Seek { .. } | Action::Volume { .. } | Action::Brightness { .. } | Action::AppVolume { .. } | Action::LyricSeek(_) | Action::ShelfItem(_) | Action::ShelfRemove(_) | Action::EqStyle | Action::Fact | Action::TimerSet(_) | Action::TimerPart(_) | Action::TimerToggle | Action::TimerMore | Action::TimerStop | Action::Toast | Action::ToastButton(_) | Action::ToastClose | Action::ToastField | Action::ToastSend | Action::TaskTick(_) | Action::TaskGone(_) | Action::TaskClear | Action::TaskBox | Action::NoteOpen(_) | Action::NoteGone(_) | Action::NoteStack(_) | Action::NotesClear | Action::NotesAllow | Action::Clip(_) | Action::ClipRemove(_) | Action::ClipPin(_) | Action::ClipFind | Action::ClipClear)
    }

    /// What a click does that went down on `pressed` and came up here: nothing if that was
    /// something else. The seek bar and the lyrics can move in between: it counts as the same bar,
    /// and as the line it went down on.
    pub(crate) fn clicked(self, pressed: Option<Action>) -> Option<Action> {
        match (pressed?, self) {
            (Action::Seek { .. }, here @ Action::Seek { .. }) => Some(here),
            (line @ Action::LyricSeek(_), Action::LyricSeek(_)) => Some(line),
            (pressed, here) => (pressed == here).then_some(here),
        }
    }

    /// Buttons you can click (hand cursor); the privacy indicators are hover-only.
    pub(crate) fn clickable(&self) -> bool {
        !matches!(self, Action::Privacy(_))
    }
}

#[cfg(test)]
#[path = "tests/action.rs"]
mod tests;
