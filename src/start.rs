//! Start and search, in one window that takes shape in the middle of the screen. The Windows
//! key opens it with your pinned apps and all the others; Windows+S with the search field
//! alone. What's typed finds apps, Windows' settings and files. Only with the redesigned
//! desktop on: otherwise both keys are Windows' own (keys.rs). What there is to show is laid out in one of
//! four ways (`LOOKS`, `lay_out`), tidied by what sorting.rs says of each app. Under the best match among the apps
//! is what else can be done with it: its own tasks and recent files, and what Windows offers.

use super::*;
use apps::{Asked, Power, POWER};
use finder::Finder;
use jump::{Jump, Pick, Verb};
use menu::WM_MENU;
use sheet::{Body, Clicks, Glide, Pour, Sheet};
use spring::MOVE;
use std::sync::Arc;

const W: f32 = 640.0;
const H: f32 = 600.0;
const PAD: f32 = 16.0;
const FIELD_H: f32 = 44.0;
const TOP: f32 = PAD + FIELD_H + 10.0;
const FOOT: f32 = 58.0;
const RADIUS: f32 = 24.0;
const COLS: usize = 6;
const CELL_H: f32 = 86.0;
const ICON: f32 = 40.0;
const HEAD: f32 = 30.0;
const ROW: f32 = 46.0;
/// An app or a folder in a list, and the letter over them.
const LINE_H: f32 = 38.0;
const LETTER_H: f32 = 26.0;
/// Groups: how many boxes beside each other, the space between them, their first line and their icons.
const BOXES: usize = 3;
const BETWEEN: f32 = 10.0;
const TITLE_H: f32 = 32.0;
const SPOT_H: f32 = 56.0;
const SPOTS: usize = 4;
/// Two sides: how wide the list is, and how many pins there are in a row.
const LEFT: f32 = 236.0;
const SIDE_COLS: usize = 4;
/// Icons on a folder.
const MINIS: usize = 4;
/// An app you've used for less than this isn't one you use often, s.
const USED: u32 = 60;
/// What can be done with the best match: two in a row, this tall and this far in.
const DEED_H: f32 = 34.0;
const DEED_IN: f32 = 44.0;
/// Its own tasks and files among them, at most.
const OWN: usize = 6;
/// Results of each kind.
const APPS: usize = 5;
const PAGES: usize = 4;

/// Windows' settings pages: name, address, other words for it.
const SETTINGS: [(&str, &str, &str); 40] = [
    ("Display", "display", "screen resolution brightness scale monitor hdr"),
    ("Night light", "nightlight", "blue warm screen"),
    ("Sound", "sound", "audio speaker volume microphone output input"),
    ("Notifications", "notifications", "do not disturb alerts"),
    ("Focus", "quiethours", "do not disturb concentrate"),
    ("Power and battery", "powersleep", "sleep energy screen off"),
    ("Storage", "storagesense", "disk space clean up"),
    ("Multitasking", "multitasking", "snap windows alt tab desktops"),
    ("About this PC", "about", "device name specifications windows version rename"),
    ("Clipboard", "clipboard", "history copy paste"),
    ("Remote Desktop", "remotedesktop", ""),
    ("Bluetooth and devices", "bluetooth", "headphones pair connect"),
    ("Printers and scanners", "printers", ""),
    ("Mouse", "mousetouchpad", "pointer speed scroll"),
    ("Touchpad", "devices-touchpad", "gestures"),
    ("Typing", "typing", "keyboard autocorrect"),
    ("USB", "usb", ""),
    ("Network and internet", "network-status", "connection"),
    ("Wi-Fi", "network-wifi", "wireless wlan"),
    ("Ethernet", "network-ethernet", "cable lan"),
    ("VPN", "network-vpn", ""),
    ("Mobile hotspot", "network-mobilehotspot", "share internet tethering"),
    ("Proxy", "network-proxy", ""),
    ("Background", "personalization-background", "wallpaper desktop picture"),
    ("Colours", "colors", "colors dark light mode accent theme"),
    ("Themes", "themes", ""),
    ("Lock screen", "lockscreen", "screen saver"),
    ("Taskbar", "taskbar", ""),
    ("Fonts", "fonts", ""),
    ("Installed apps", "appsfeatures", "uninstall remove programs"),
    ("Default apps", "defaultapps", "browser file types"),
    ("Startup apps", "startupapps", "autostart boot"),
    ("Your info", "yourinfo", "account picture"),
    ("Sign-in options", "signinoptions", "password pin fingerprint face hello"),
    ("Date and time", "dateandtime", "clock time zone"),
    ("Language and region", "regionlanguage", "keyboard layout"),
    ("Game Mode", "gaming-gamemode", "games"),
    ("Accessibility", "easeofaccess", "magnifier narrator contrast"),
    ("Privacy and security", "privacy", "camera microphone location permissions"),
    ("Windows Update", "windowsupdate", "updates"),
];

/// How it's laid out with nothing typed (Settings > Dock, Start menu, or a click on its name in Start).
pub(crate) const LOOKS: [&str; 4] = ["Icons", "List", "Groups", "Split"];

/// What Start shows, and how.
#[derive(Clone, Default)]
pub(crate) struct Show {
    pub(crate) pins: Vec<String>,
    /// Which of `LOOKS`.
    pub(crate) look: usize,
    /// Without manuals and the like, and what belongs together in a folder.
    pub(crate) tidy: bool,
    /// With a row of new apps and those used most.
    pub(crate) often: bool,
}

#[derive(Clone, PartialEq, Debug)]
enum What {
    App(usize),
    /// Several, to be opened: its name and what's in it.
    Folder(String, Vec<usize>),
    /// Out of the folder that's open.
    Back(String),
}

/// Left, top, width and height.
type Place = (f32, f32, f32, f32);

/// All of it with nothing typed, in its place.
#[derive(Default)]
struct Laid {
    /// (what, where, does it stay there while the rest is scrolled?)
    things: Vec<(What, Place, bool)>,
    heads: Vec<Head>,
    /// Behind groups.
    boxes: Vec<Place>,
    long: f32,
    /// How many aren't there because they're no apps.
    left_out: usize,
}

#[derive(Clone, PartialEq, Debug)]
struct Head {
    at: (f32, f32),
    text: String,
    still: bool,
    /// The one with the layout's name at its other end.
    look: bool,
}

#[derive(Clone, PartialEq, Debug)]
enum Want {
    App(String),
    /// Start's own: open a folder or a group, or leave it.
    Folder(String),
    Back,
    /// Something else to do with an app.
    Deed(String, Deed),
    Page(String),
    File(String),
    /// An answer, to be copied; None: there's none yet, or a reason why.
    Answer(Option<String>),
    /// Settings > Start menu, where currency rates are switched on.
    Extras,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Deed {
    Own(usize),
    Verb(Verb),
    PinStart,
    PinDock,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Spot {
    Entry(usize),
    Power(Power),
    /// The next layout.
    Look,
}

/// Something to open: a cell of the grid, or a row of the results.
struct Entry {
    want: Want,
    name: String,
    detail: String,
    pic: Option<Arc<pics::Pic>>,
    icon: Option<Icon>,
    /// Where it is, before scrolling: left, top, width, height. Its height says what it looks like.
    at: (f32, f32, f32, f32),
    /// It isn't scrolled.
    still: bool,
    /// Just installed, or there's one in it that is.
    new: bool,
    /// A folder's: the first of its apps.
    minis: Vec<(String, Option<Arc<pics::Pic>>)>,
}

pub(crate) struct Start {
    sheet: Sheet,
    at: (i32, i32),
    /// Windows+S: the field alone, until something is typed.
    search: bool,
    pour: Pour,
    /// The window you were in, to go back to.
    front: HWND,
    typed: String,
    entries: Vec<Entry>,
    heads: Vec<Head>,
    boxes: Vec<(f32, f32, f32, f32)>,
    /// The folder or group that's open, and how far what's shown now has come in since it changed.
    inside: Option<String>,
    turn: Spring,
    /// Where you were before you went into it: how far down, and on what.
    before: Option<(f32, usize)>,
    /// How tall all of it is, and how far it's scrolled.
    long: f32,
    scroll: Spring,
    tall: Spring,
    on: usize,
    glide: Glide,
    hover: Option<Spot>,
    /// Where the pointer was last, on the sheet.
    pointer: (f32, f32),
    sure: Asked,
    /// The app that Uninstall was chosen once for.
    unsure: Asked<String>,
    clicks: Clicks,
    /// What the button went down on: the list may change before it's let go.
    pressed: Option<Want>,
    /// The best match, and what there is about it once it's been read.
    best: Option<(String, Jump, Option<jump::Found>)>,
    /// Said for a moment at the bottom.
    note: Option<&'static str>,
    spots: Vec<(D2D_RECT_F, Spot)>,
    files: Finder,
    user: String,
    /// Your picture in Windows.
    face: Option<pics::Pic>,
    /// Over a full-screen app: its lowest line, as it was.
    _floor: Option<Sheet>,
}

/// The picture of your Windows account.
unsafe fn face() -> Option<pics::Pic> {
    use windows::Win32::Security::{GetTokenInformation, TokenUser, SID, TOKEN_QUERY, TOKEN_USER};
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    let mut token = HANDLE::default();
    OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
    let mut data = [0u64; 32]; // as aligned as TOKEN_USER has to be
    let mut size = 0;
    let got = GetTokenInformation(token, TokenUser, Some(data.as_mut_ptr().cast()), 256, &mut size);
    let _ = CloseHandle(token);
    got.ok()?;
    // SAFETY: Windows filled it with a TOKEN_USER, whose SID points into the same bytes.
    let sid = (*data.as_ptr().cast::<TOKEN_USER>()).User.Sid.0.cast::<SID>();
    let parts = std::slice::from_raw_parts((&raw const (*sid).SubAuthority).cast::<u32>(), (*sid).SubAuthorityCount as usize);
    let who = parts.iter().fold(format!("S-1-{}", (*sid).IdentifierAuthority.Value[5]), |all, p| format!("{all}-{p}"));
    let key = windows::core::HSTRING::from(format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AccountPicture\\Users\\{who}"));
    let (mut path, mut size) = ([0u16; 512], 1024);
    RegGetValueW(HKEY_LOCAL_MACHINE, &key, w!("Image96"), RRF_RT_REG_SZ, None, Some(path.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
    let path = String::from_utf16_lossy(path.split(|c| *c == 0).next()?);
    pics::Pics::new().ok()?.png(&std::fs::read(path).ok()?)
}

/// The settings pages matching what's typed, best first.
fn find_pages(typed: &str) -> Vec<usize> {
    let names: Vec<&str> = SETTINGS.iter().map(|p| p.0).collect();
    let mut found = apps::find(&names, typed);
    let typed = typed.trim().to_lowercase();
    let words = |i: &usize| SETTINGS[*i].2.split(' ').any(|w| w.starts_with(&typed));
    let more: Vec<usize> = (0..SETTINGS.len()).filter(|i| !typed.is_empty() && !found.contains(i)).filter(words).collect();
    found.extend(more);
    found
}

/// The entry an arrow key leads to from `on`: the nearest one that way.
fn step(at: &[(f32, f32, f32, f32)], on: usize, (dx, dy): (i32, i32)) -> usize {
    let Some(from) = at.get(on) else { return 0 };
    if dy == 0 {
        // The nearest beside it; at the end of a row the next, or the one before.
        let beside = |a: &(f32, f32, f32, f32)| (a.0 - from.0) * dx as f32 > 1.0 && a.1 < from.1 + from.3 - 1.0 && a.1 + a.3 > from.1 + 1.0;
        let far = |a: &(f32, f32, f32, f32)| ((a.0 - from.0).abs(), (a.1 + a.3 / 2.0 - from.1 - from.3 / 2.0).abs());
        let near = (0..at.len()).filter(|i| beside(&at[*i])).min_by(|a, b| far(&at[*a]).partial_cmp(&far(&at[*b])).unwrap_or(std::cmp::Ordering::Equal));
        return near.unwrap_or((on as i32 + dx).clamp(0, at.len() as i32 - 1) as usize);
    }
    let further = |a: &(f32, f32, f32, f32)| (a.1 - from.1) * dy as f32;
    let row = at.iter().map(further).filter(|d| *d > 1.0).fold(f32::MAX, f32::min);
    let near = |a: &(f32, f32, f32, f32)| (a.0 - from.0).abs();
    (0..at.len()).filter(|i| (further(&at[*i]) - row).abs() < 1.0).min_by(|a, b| near(&at[*a]).total_cmp(&near(&at[*b]))).unwrap_or(on)
}

/// Places for `list`, a row each from `top` on, and where they end. What can be done with an app
/// goes two in a row under it.
fn rows(list: &mut [Entry], mut top: f32) -> f32 {
    let wide = (W - 2.0 * PAD - DEED_IN) / 2.0;
    let mut second = false;
    for i in 0..list.len() {
        if matches!(list[i].want, Want::Deed(..)) {
            list[i].at = (PAD + DEED_IN + if second { wide } else { 0.0 }, top, wide, DEED_H);
            let more = matches!(list.get(i + 1).map(|e| &e.want), Some(Want::Deed(..)));
            if second || !more {
                top += DEED_H + if more { 0.0 } else { 6.0 };
            }
            second = !second && more;
        } else {
            list[i].at = (PAD, top, W - 2.0 * PAD, ROW);
            top += ROW;
        }
    }
    top
}

/// Cells of the grid from `top` on, and where it ends.
fn grid(n: usize, top: f32) -> (Vec<(f32, f32, f32, f32)>, f32) {
    cells(n, (PAD, top), W - 2.0 * PAD, COLS, CELL_H)
}

/// `n` places `cols` in a row, from `(left, top)` on, `wide` in all, and where they end.
fn cells(n: usize, (left, top): (f32, f32), wide: f32, cols: usize, h: f32) -> (Vec<(f32, f32, f32, f32)>, f32) {
    let w = wide / cols as f32;
    ((0..n).map(|i| (left + (i % cols) as f32 * w, top + (i / cols) as f32 * h, w, h)).collect(), top + n.div_ceil(cols) as f32 * h)
}

/// The apps that are shown, and in how many cases something isn't an app.
fn shown(all: &[apps::InstalledApp], show: &Show) -> (Vec<usize>, usize) {
    let names: Vec<&str> = all.iter().map(|a| a.name.as_str()).collect();
    if !show.tidy {
        return (apps::find(&names, ""), 0);
    }
    let there: Vec<usize> = (0..all.len()).filter(|i| !all[*i].sort.aside).collect();
    let less = all.len() - there.len();
    (there, less)
}

/// By name, those of one folder as one. A folder with a single app in it is that app, as in Windows' Start.
fn things(all: &[apps::InstalledApp], there: &[usize], tidy: bool) -> Vec<What> {
    let mut out: Vec<(String, What)> = Vec::new();
    for i in there {
        let folder = &all[*i].sort.folder;
        let mates = || there.iter().copied().filter(|j| all[*j].sort.folder == *folder);
        if !tidy || folder.is_empty() || mates().count() < 2 {
            out.push((all[*i].name.to_lowercase(), What::App(*i)));
        } else if mates().next() == Some(*i) {
            out.push((folder.to_lowercase(), What::Folder(folder.clone(), mates().collect())));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.into_iter().map(|o| o.1).collect()
}

/// New apps, then those you use most; not the ones that are pinned right above.
fn often(all: &[apps::InstalledApp], there: &[usize], pinned: &[usize]) -> Vec<usize> {
    let sort = |i: &usize| &all[*i].sort;
    let mut some: Vec<usize> = there.iter().copied().filter(|i| !pinned.contains(i) && (sort(i).new || sort(i).used >= USED)).collect();
    some.sort_by_key(|i| (!sort(i).new, std::cmp::Reverse(sort(i).used)));
    // One or two would look lost.
    if some.len() < 3 && !some.iter().any(|i| sort(i).new) { Vec::new() } else { some }
}

fn called<'a>(all: &'a [apps::InstalledApp], what: &'a What) -> &'a str {
    match what {
        What::App(i) => &all[*i].name,
        What::Folder(name, _) | What::Back(name) => name,
    }
}

/// What Start shows with nothing typed, all in its place. `inside`: the folder or group that's open.
fn lay_out(all: &[apps::InstalledApp], show: &Show, inside: Option<&str>) -> Laid {
    let mut laid = Laid::default();
    let (there, less) = shown(all, show);
    let wide = W - 2.0 * PAD;
    let head = |text: &str, at, still, look| Head { at, text: text.into(), still, look };
    let groups = || sorting::GROUPS.iter().enumerate().map(|(g, name)| (*name, there.iter().copied().filter(|i| all[*i].sort.group == g).collect::<Vec<_>>())).filter(|g| !g.1.is_empty());
    if let Some(name) = inside {
        let mut within: Vec<usize> = groups().find(|g| show.look == 2 && g.0 == name).map(|g| g.1).unwrap_or_default();
        if within.is_empty() {
            within = there.iter().copied().filter(|i| all[*i].sort.folder == name).collect();
        }
        let (cells, end) = grid(within.len(), ROW + 6.0);
        laid.things = [(What::Back(name.into()), (PAD, 0.0, wide, ROW), false)].into_iter().chain(within.into_iter().map(What::App).zip(cells).map(|(w, at)| (w, at, false))).collect();
        laid.long = end + 6.0;
        return laid;
    }
    let pinned: Vec<usize> = show.pins.iter().filter_map(|id| all.iter().position(|a| a.id.eq_ignore_ascii_case(id))).collect();
    let often = if show.often { often(all, &there, &pinned) } else { Vec::new() };
    let says = |shown: &[usize]| match shown.iter().filter(|i| all[**i].sort.new).count() {
        0 => "Often used",
        n if n == shown.len() => "New",
        _ => "New and often used",
    };
    let mut top = 0.0;
    if show.look == 3 {
        // They stay beside the list; the ones there's no room for are in it all the same.
        let left = PAD + LEFT + 16.0;
        let rows = ((H - FOOT - TOP - HEAD) / CELL_H) as usize;
        laid.heads.push(head("Pinned", (left + 8.0, 0.0), true, false));
        let (places, end) = cells(pinned.len().min(rows * SIDE_COLS), (left, HEAD), W - PAD - left, SIDE_COLS, CELL_H);
        laid.things.extend(pinned.iter().map(|i| What::App(*i)).zip(places).map(|(w, at)| (w, at, true)));
        // Under them, if there's room for it.
        let often = &often[..often.len().min(SIDE_COLS)];
        if !often.is_empty() && end + 6.0 + HEAD + CELL_H <= H - FOOT - TOP {
            laid.heads.push(head(says(often), (left + 8.0, end + 6.0), true, false));
            let (places, _) = cells(often.len(), (left, end + 6.0 + HEAD), W - PAD - left, SIDE_COLS, CELL_H);
            laid.things.extend(often.iter().map(|i| What::App(*i)).zip(places).map(|(w, at)| (w, at, true)));
        }
    } else if !pinned.is_empty() {
        laid.heads.push(head("Pinned", (PAD + 8.0, 0.0), false, false));
        let (cells, end) = grid(pinned.len(), HEAD);
        laid.things.extend(pinned.iter().map(|i| What::App(*i)).zip(cells).map(|(w, at)| (w, at, false)));
        top = end + 6.0;
    }
    if show.look != 3 && !often.is_empty() {
        let often = &often[..often.len().min(COLS)];
        laid.heads.push(head(says(often), (PAD + 8.0, top), false, false));
        let (cells, end) = grid(often.len(), top + HEAD);
        laid.things.extend(often.iter().map(|i| What::App(*i)).zip(cells).map(|(w, at)| (w, at, false)));
        top = end + 6.0;
    }
    if there.is_empty() {
        laid.long = top;
        return laid;
    }
    laid.heads.push(head(if show.look == 2 { "Groups" } else { "All apps" }, (PAD + 8.0, top), false, true));
    top += HEAD;
    match show.look {
        2 => {
            let w = (wide - (BOXES - 1) as f32 * BETWEEN) / BOXES as f32;
            let h = TITLE_H + SPOT_H + 8.0;
            let n = groups().count();
            for (k, (name, mut within)) in groups().enumerate() {
                let (x, y) = (PAD + (k % BOXES) as f32 * (w + BETWEEN), top + (k / BOXES) as f32 * (h + BETWEEN));
                laid.boxes.push((x, y, w, h));
                laid.things.push((What::Folder(name.into(), within.clone()), (x, y, w, TITLE_H), false));
                // Those you've pinned first, then those that stand by themselves: you know them.
                within.sort_by_key(|i| (!pinned.contains(i), !all[*i].sort.folder.is_empty()));
                let (spots, _) = cells(SPOTS, (x + 6.0, y + TITLE_H), w - 12.0, SPOTS, SPOT_H);
                let alone = if within.len() > SPOTS { SPOTS - 1 } else { within.len() };
                laid.things.extend(within[..alone].iter().zip(&spots).map(|(i, at)| (What::App(*i), *at, false)));
                if within.len() > SPOTS {
                    laid.things.push((What::Folder(name.into(), within.split_off(alone)), spots[alone], false));
                }
            }
            top += n.div_ceil(BOXES) as f32 * (h + BETWEEN);
        }
        1 | 3 => {
            let (wide, cols) = if show.look == 1 { (wide, 2) } else { (LEFT, 1) };
            let list = things(all, &there, show.tidy);
            let letter = |w: &What| called(all, w).chars().next().filter(|c| c.is_alphabetic()).map_or("#".to_string(), |c| c.to_uppercase().collect());
            for some in list.chunk_by(|a, b| letter(a) == letter(b)) {
                laid.heads.push(head(&letter(&some[0]), (PAD + 8.0, top), false, false));
                let (cells, end) = cells(some.len(), (PAD, top + LETTER_H), wide, cols, LINE_H);
                laid.things.extend(some.iter().cloned().zip(cells).map(|(w, at)| (w, at, false)));
                top = end + 4.0;
            }
        }
        _ => {
            let list = things(all, &there, show.tidy);
            let (cells, end) = grid(list.len(), top);
            laid.things.extend(list.into_iter().zip(cells).map(|(w, at)| (w, at, false)));
            top = end;
        }
    }
    laid.left_out = less;
    laid.long = top + if less > 0 { HEAD } else { 0.0 } + 6.0;
    laid
}

/// Those of them you see before scrolling.
pub(crate) fn first_view(all: &[apps::InstalledApp], show: &Show) -> Vec<usize> {
    let seen = lay_out(all, show, None).things.into_iter().filter(|t| t.1 .1 < H - FOOT - TOP);
    seen.flat_map(|t| match t.0 {
        What::App(i) => vec![i],
        What::Folder(_, within) if t.1 .3 != TITLE_H => within.into_iter().take(MINIS).collect(),
        _ => Vec::new(),
    }).collect()
}

impl App {
    /// The Windows key (or Windows+S, `search`): open it, or close it if it's open.
    pub(crate) unsafe fn toggle_start(&mut self, search: bool) {
        if let Some(start) = self.start.as_ref().filter(|s| !s.pour.closing()) {
            if start.search == search || !search {
                return self.close_start(true);
            }
            return; // Start is a search already
        }
        self.close_menu(false);
        self.peek.want(None);
        let front = self.start_over();
        if let Some(start) = &mut self.start {
            start.back(search, front); // it was closing
        } else {
            if self.desk.is_none() {
                return;
            }
            let Ok(start) = self.new_start(search, front) else { return };
            self.start = Some(start);
        }
        let Some(hwnd) = self.start.as_ref().map(|s| s.sheet.hwnd) else { return };
        self.in_use();
        if let Some(desk) = &self.desk {
            apps::load(&desk.apps, self.show(), true, desk.sheet.hwnd, WM_MENU);
            winsettings::load(desk.sheet.hwnd, WM_MENU);
        }
        self.fill_start(true);
        let _ = self.draw_start();
        glass::show_window(hwnd, SW_SHOWNA);
        // Windows lets the program that sent the last input take the keyboard.
        keys::nudge();
        let _ = SetForegroundWindow(hwnd);
        if self.covered_whole() && self.over_full != Some(true) {
            self.show_over(); // the bar and the dock are there already if it only turned round
        }
        self.start_afresh();
    }

    /// The app you're in. Windows' taskbar isn't one, nor its box of icons: then it's the one before.
    pub(crate) unsafe fn front_app(&self) -> HWND {
        let front = self.front_window();
        self.desk.as_ref().filter(|_| missing::theirs(front)).map_or(front, |d| HWND(d.front.0 as *mut _))
    }

    /// The window in front, or the one Start is open over.
    pub(crate) unsafe fn front_window(&self) -> HWND {
        let front = GetForegroundWindow();
        self.start.as_ref().filter(|s| s.sheet.hwnd == front).map_or(front, |s| s.front)
    }

    /// The window Start opens over, to go back to.
    unsafe fn start_over(&self) -> HWND {
        let front = GetForegroundWindow();
        let ours = self.start.as_ref().is_some_and(|s| s.sheet.hwnd == front);
        if !ours && !missing::theirs(front) && !winstart::is(front) {
            return front;
        }
        if let Some(start) = &self.start {
            return start.front;
        }
        HWND(if self.covered_whole() { self.full_app } else { self.desk.as_ref().map_or(0, |d| d.front.0) } as *mut _)
    }

    unsafe fn new_start(&self, search: bool, front: HWND) -> Result<Start> {
        let s = self.dpi_scale;
        let mut sheet = Sheet::new(w!("OpenNotchStart"), start_proc, WINDOW_EX_STYLE(0))?;
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTOPRIMARY), &mut info);
        let m = info.rcMonitor;
        // Room around it for the moment it's a little larger than itself.
        let size = (((W + 40.0) * s) as i32, ((H + 40.0) * s) as i32);
        sheet.fit(size)?;
        Ok(Start {
            at: ((m.left + m.right - size.0) / 2, (m.top + m.bottom - size.1) / 2),
            sheet,
            search,
            pour: Pour::new(),
            front,
            typed: String::new(),
            entries: Vec::new(),
            heads: Vec::new(),
            boxes: Vec::new(),
            inside: None,
            turn: Spring::new(100.0),
            before: None,
            long: 0.0,
            scroll: Spring::new(0.0),
            tall: Spring::new(if search { TOP + 34.0 } else { H }),
            on: 0,
            glide: Glide::new(),
            hover: None,
            pointer: (0.0, 0.0),
            sure: Asked::default(),
            unsure: Asked::default(),
            pressed: None,
            clicks: Clicks::default(),
            best: None,
            note: None,
            spots: Vec::new(),
            _floor: if self.covered_whole() && !self.game { self.floor(m).ok() } else { None },
            files: Finder::start(self.desk.as_ref().map(|d| d.sheet.hwnd).unwrap_or_default(), WM_MENU),
            user: std::env::var("USERNAME").unwrap_or_default(),
            face: face(),
        })
    }

    /// Browsers and apps made like them make their full-screen window a line shorter while another
    /// one has the keyboard, and the desktop shows below. Keep what was on that line there.
    unsafe fn floor(&self, m: RECT) -> Result<Sheet> {
        let line = desk::part_of_screen(m.left, m.bottom - 1, m.right - m.left, 1).ok_or(E_FAIL)?;
        let mut sheet = Sheet::new(w!("OpenNotchFloor"), floor_proc, WS_EX_NOACTIVATE | WS_EX_TRANSPARENT)?;
        sheet.fit((m.right - m.left, 1))?;
        self.on_sheet(&sheet, |t, brush| {
            let mut x = 0;
            for run in line.chunk_by(|a, b| a == b) {
                self.ink(run[0] & 0xFF_FFFF, 1.0);
                t.FillRectangle(&rect(x as f32, 0.0, (x + run.len()) as f32, 1.0), brush);
                x += run.len();
            }
        })?;
        sheet.show(Some((m.left, m.bottom - 1)), 1.0)?;
        glass::show_window(sheet.hwnd, SW_SHOWNOACTIVATE);
        Ok(sheet)
    }

    /// Go back to a dot. `back`: return to the window you were in.
    pub(crate) unsafe fn close_start(&mut self, back: bool) {
        let Some(start) = self.start.as_mut().filter(|s| !s.pour.closing()) else { return };
        start.pour.close();
        if back && !start.front.is_invalid() {
            let _ = SetForegroundWindow(start.front);
        }
        self.start_afresh();
    }

    /// The apps or the files found changed.
    pub(crate) unsafe fn start_changed(&mut self) {
        if self.start.is_some() {
            self.fill_start(false);
            let _ = self.draw_start();
        }
    }

    /// Your pins, or until you change them the apps on the taskbar.
    pub(crate) fn pins(&self) -> Vec<String> {
        self.prefs.pins.clone().unwrap_or_else(|| self.desk.as_ref().map(|d| d.dock.ids()).unwrap_or_default())
    }

    /// What Start shows with nothing typed, and how.
    pub(crate) fn show(&self) -> Show {
        Show { pins: self.pins(), look: self.prefs.start_look, tidy: self.prefs.has(Part::Tidy), often: self.prefs.has(Part::Often) }
    }

    /// Another layout.
    pub(crate) unsafe fn set_start_look(&mut self, look: usize) {
        self.prefs.start_look = look % LOOKS.len();
        self.prefs.save();
        self.start_turns(None);
        self.prefs_changed();
    }

    /// Into a folder or group, out of it, or on to another layout: what's shown now comes in anew.
    unsafe fn start_turns(&mut self, inside: Option<String>) {
        let Some(start) = &mut self.start else { return };
        // Back to where you were; or in it, on the first after the way back.
        let into = inside.is_some();
        let was = std::mem::replace(&mut start.before, into.then_some((start.scroll.target, start.on)));
        let (scroll, on) = if into { (0.0, 1) } else { was.unwrap_or_default() };
        start.inside = inside;
        start.turn = Spring::new(0.0);
        start.turn.set_target(100.0, MOVE);
        self.fill_start(true);
        if let Some(start) = &mut self.start {
            start.scroll = Spring::new(scroll);
            start.on = on.min(start.entries.len().saturating_sub(1));
            start.aim();
            start.hurry();
        }
        let _ = self.draw_start();
    }

    /// Lay out what there is to show. `fresh`: for something newly typed, from its top.
    unsafe fn fill_start(&mut self, fresh: bool) {
        let show = self.show();
        let pins = &show.pins;
        // What's chosen stays so when something comes in above it.
        let chosen = self.start.as_ref().filter(|_| !fresh).and_then(|s| s.entries.get(s.on)).map(|e| e.want.clone());
        let Some(desk) = &self.desk else { return };
        let Some(start) = &mut self.start else { return };
        let all = desk.apps.lock().map(|a| a.clone()).unwrap_or_default();
        let names: Vec<&str> = all.iter().map(|a| a.name.as_str()).collect();
        let pic = |i: usize| all[i].pic.clone().or_else(|| desk.dock.button(&all[i].id)?.pic.clone());
        let app = |i: usize, at| an_app(&all[i], pic(i), at);
        (start.entries, start.heads, start.boxes) = Default::default();
        let mut top = 0.0;
        if start.typed.trim().is_empty() {
            if !start.search {
                top = start.put(lay_out(&all, &show, start.inside.as_deref()), &all, &pic);
            }
        } else {
            start.inside = None;
            let mut put = |head: &'static str, mut list: Vec<Entry>| {
                if list.is_empty() {
                    return;
                }
                start.heads.push(Head { at: (PAD + 8.0, top), text: head.into(), still: false, look: false });
                top = rows(&mut list, top + HEAD) + 6.0;
                start.entries.extend(list);
            };
            let none = (0.0, 0.0, 0.0, 0.0);
            // What it comes to, before anything else: Enter copies it.
            let answer = |name: String, detail: String, want| Entry { want, name, detail, pic: None, icon: None, at: none, still: false, new: false, minis: Vec::new() };
            let found = answers::answer(&start.typed, when::unix_now()).map(|a| answer(a.say, format!("{}  ·  Enter copies it", a.how), Want::Answer(Some(a.copy))));
            let found = found.or_else(|| {
                let money = answers::money(&start.typed)?;
                if !self.prefs.rates {
                    return Some(answer("Currency rates are off".into(), "Turn them on in Settings".into(), Want::Extras));
                }
                Some(match online::convert(&money, desk.sheet.hwnd, WM_MENU) {
                    online::Rate::Is(a) => answer(a.say, format!("{}  ·  Enter copies it", a.how), Want::Answer(Some(a.copy))),
                    online::Rate::Asking => answer("One moment".into(), "Asking for today's rate".into(), Want::Answer(None)),
                    online::Rate::Failed => answer("No rate right now".into(), "Couldn't reach frankfurter.dev".into(), Want::Answer(None)),
                    online::Rate::Unknown => answer("No rate for that".into(), "The bank's list doesn't have it".into(), Want::Answer(None)),
                })
            });
            put("Answer", found.into_iter().collect());
            let mut found = apps::find(&names, &start.typed);
            found.sort_by_key(|i| all[*i].sort.aside); // an app before its manual
            let mut found: Vec<Entry> = found.into_iter().take(APPS).map(|i| app(i, none)).collect();
            match found.first().map(|e| e.want.clone()) {
                Some(Want::App(id)) => {
                    if start.best.as_ref().is_none_or(|b| b.0 != id) {
                        start.best = Some((id.clone(), Jump::start(&id, None, true, Some((desk.sheet.hwnd, WM_MENU))), None));
                    }
                    if let Some((_, jump, known @ None)) = &mut start.best {
                        *known = jump.ready();
                    }
                    if let Some((_, _, Some(known))) = &start.best {
                        let pinned = pins.iter().any(|p| p.eq_ignore_ascii_case(&id));
                        found.splice(1..1, deeds(&id, known, pinned, desk.dock.button(&id).is_some_and(|b| b.pinned)));
                    }
                }
                _ => start.best = None,
            }
            put("Apps", found);
            let page = |(name, page): (&str, &str)| Entry { want: Want::Page(page.to_string()), name: name.to_string(), detail: "Windows settings".into(), pic: None, icon: None, at: none, still: false, new: false, minis: Vec::new() };
            let index = winsettings::all();
            // Until Windows' own index has been read, or without one: the most usual pages.
            let found: Vec<_> = if index.is_empty() {
                find_pages(&start.typed).into_iter().take(PAGES).map(|i| (SETTINGS[i].0, SETTINGS[i].1)).collect()
            } else {
                winsettings::find(&index, &start.typed).into_iter().take(PAGES).map(|i| (index[i].name, index[i].page)).collect()
            };
            put("Settings", found.into_iter().map(page).collect());
            let file = |f: finder::Found| Entry { detail: f.path.rsplit_once('\\').map(|(folder, _)| folder.to_string()).unwrap_or_default(), want: Want::File(f.path), name: f.name, pic: f.pic, icon: None, at: none, still: false, new: false, minis: Vec::new() };
            put("Files", start.files.found(&start.typed).into_iter().map(file).collect());
        }
        start.long = top;
        if start.search {
            start.tall.set_target(if start.typed.trim().is_empty() { TOP + 34.0 } else { (TOP + top.max(ROW) + 8.0).min(H) }, MOVE);
        }
        if fresh {
            start.on = 0;
            start.scroll.set_target(0.0, MOVE);
        }
        // An app may be there twice, pinned and among all: the one you were on, if it still is.
        if let Some(c) = chosen.filter(|c| start.entries.get(start.on).is_none_or(|e| e.want != *c)) {
            start.on = start.entries.iter().position(|e| e.want == c).unwrap_or(start.on);
        }
        start.on = start.on.min(start.entries.len().saturating_sub(1));
        start.aim();
        start.hurry();
        self.start_animation();
    }

    /// Step its appearing, scrolling and highlight. True while something moves.
    pub(crate) unsafe fn step_start(&mut self, dt: f32) -> bool {
        let Some(start) = &mut self.start else { return false };
        let gliding = start.glide.step(dt);
        if !start.pour.step(dt) && start.scroll.is_settled() && start.tall.is_settled() && start.turn.is_settled() && !gliding {
            return false;
        }
        for spring in [&mut start.scroll, &mut start.tall, &mut start.turn] {
            spring.step(dt);
        }
        if start.pour.gone() {
            self.start = None;
            self.in_use();
            self.check_covered(); // which looked away while it was open
            self.leave_over();
            return self.over_full.is_some();
        }
        let _ = self.draw_start();
        true
    }

    pub(crate) unsafe fn draw_start(&mut self) -> Result<()> {
        let Some(mut start) = self.start.take() else { return Ok(()) };
        gfx::moves(start.pour.moves() || !start.scroll.is_settled());
        let drawn = self.paint_start(&mut start);
        gfx::moves(false);
        self.start = Some(start);
        drawn
    }

    unsafe fn paint_start(&self, start: &mut Start) -> Result<()> {
        let s = self.dpi_scale;
        let fonts = &self.gfx.fonts;
        let (sw, sh) = (start.sheet.size.0 as f32, start.sheet.size.1 as f32);
        let (ox, oy) = ((sw - W * s) / 2.0, (sh - H * s) / 2.0);
        let y = |v: f32| v * s;
        let tall = start.tall.value;
        let bottom = start.bottom();
        let mut spots = Vec::new();
        let r = start.pour.unfold(rect(ox, oy, ox + y(W), oy + y(tall)));
        let body = Body { r, top: y(RADIUS), bottom: y(RADIUS), up: None };
        let row = |i: usize| start.pour.row(i);
        self.on_sheet(&start.sheet, |t, brush| self.draw_body(t, brush, &body, || {
            // Everything below is drawn from the panel's own corner.
            let whole = Matrix3x2::translation(ox, oy);
            t.SetTransform(&whole);
            self.arriving(t, (row(0).0, -row(0).1), rect(0.0, 0.0, y(W), y(TOP)), || {
            // The field.
            self.ink(0xFFFFFF, 0.09);
            self.round_box(t, brush, rect(y(PAD), y(PAD), y(W - PAD), y(PAD + FIELD_H)), 14.0);
            self.ink(0xFFFFFF, 0.7);
            self.gfx.icon(t, Icon::Search, y(PAD + 22.0), y(PAD + FIELD_H / 2.0), y(17.0), brush);
            let field = rect(y(PAD + 42.0), y(PAD), y(W - PAD - 12.0), y(PAD + FIELD_H - 1.0));
            if start.typed.is_empty() {
                self.ink(0xFFFFFF, 0.45);
                self.gfx.text(t, "Search, or work something out: 18% of 240", &fonts.title, rect(field.left + y(5.0), field.top, field.right, field.bottom), brush);
            } else {
                self.ink(0xFFFFFF, 1.0);
                self.gfx.text(t, &start.typed, &fonts.title, field, brush);
            }
            let caret = field.left + self.gfx.measure(&start.typed, &fonts.title) + s;
            if caret < field.right {
                self.brush.SetColor(&self.accent_now());
                self.brush.SetOpacity(1.0);
                self.round_box(t, brush, rect(caret, y(PAD + 13.0), caret + 2.0 * s, y(PAD + FIELD_H - 13.0)), 1.0);
            }
            });

            // The apps, or what was found, under it.
            let scroll = start.scroll.value;
            t.PushAxisAlignedClip(&rect(0.0, y(TOP), y(W), y(bottom.min(tall - 4.0)).max(y(TOP))), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let shift = y(TOP - scroll);
            let moved = |m: &Matrix3x2, dy: f32| Matrix3x2 { M32: m.M32 + dy * m.M22, ..*m };
            t.SetTransform(&moved(&whole, shift));
            // After a turn each comes in a little later than the one before it, as when it opens.
            let turned = |n: usize| ((start.turn.value / 100.0) * 1.5 - 0.04 * n.min(12) as f32).clamp(0.0, 1.0);
            self.arriving(t, (row(1).0 * turned(0), 0.0), rect(0.0, y(scroll), y(W), y(scroll + bottom - TOP)), || {
                for (x, top, w, h) in &start.boxes {
                    self.ink(0xFFFFFF, 0.06);
                    self.round_box(t, brush, rect(y(*x), y(*top), y(x + w), y(top + h)), 14.0);
                }
                self.draw_lit(t, brush, &start.glide, 14.0);
                for head in &start.heads {
                    let (x, top) = (head.at.0, head.at.1 + if head.still { scroll } else { 0.0 });
                    let (font, deep) = if head.text.chars().count() == 1 { (&fonts.pill, LETTER_H) } else if head.at.1 > 0.0 && head.text.len() > 40 { (&fonts.time, HEAD) } else { (&fonts.pill, HEAD) };
                    self.ink(0xFFFFFF, if deep == HEAD && head.text.len() > 40 { 0.4 } else { 0.55 });
                    self.gfx.text(t, &head.text, font, rect(y(x), y(top), y(W - PAD), y(top + deep)), brush);
                    if head.look {
                        let on = start.hover == Some(Spot::Look);
                        self.ink(0xFFFFFF, if on { 1.0 } else { 0.55 });
                        self.gfx.text(t, &format!("Layout: {}", LOOKS[self.prefs.start_look]), &fonts.time_right, rect(y(W - PAD - 190.0), y(top), y(W - PAD - 24.0), y(top + HEAD)), brush);
                        self.gfx.icon(t, Icon::ChevronRight, y(W - PAD - 14.0), y(top + HEAD / 2.0), y(11.0), brush);
                        let at = TOP + top - scroll;
                        if at >= TOP - 4.0 && at + HEAD <= bottom {
                            spots.push((rect(ox + y(W - PAD - 150.0), oy + y(at), ox + y(W - PAD), oy + y(at + HEAD)), Spot::Look));
                        }
                    }
                }
            });
            let view = (scroll - CELL_H, scroll + bottom - TOP);
            let mut seen = 0;
            for (i, e) in start.entries.iter().enumerate() {
                let (x, top, w, h) = e.at;
                let top = if e.still { top + scroll } else { top };
                if top < view.0 || top > view.1 {
                    continue;
                }
                // From the first corner to the last when it opens.
                let grid = h == CELL_H;
                let nth = match h {
                    CELL_H => seen / COLS + seen % COLS,
                    // A group's all at once, and lines by how far down they are.
                    TITLE_H | SPOT_H => ((top - scroll).max(0.0) / (TITLE_H + SPOT_H + 8.0 + BETWEEN) + (x - PAD) / (W / BOXES as f32)) as usize,
                    LINE_H => ((top - scroll).max(0.0) / LINE_H) as usize,
                    _ => seen,
                };
                let (enter, dy) = row(1 + nth);
                let come = turned(nth);
                let (enter, dy) = (enter * come, dy + (1.0 - come) * 14.0);
                seen += 1;
                let deed = h == DEED_H;
                let (cx, cy, size) = if grid { (x + w / 2.0, top + 12.0 + ICON / 2.0, ICON) } else if h == SPOT_H { (x + w / 2.0, top + h / 2.0, 34.0) } else if deed { (x + 18.0, top + h / 2.0, 18.0) } else if h == LINE_H { (x + 22.0, top + h / 2.0, 22.0) } else { (x + 26.0, top + h / 2.0, 26.0) };
                // The chosen one stands out a little.
                let chosen = if i == start.on { start.glide.strength() } else { 0.0 };
                let rest = y(size).round();
                let half = (rest * (0.55 + 0.45 * enter) + (rest * 0.1).round() * chosen) / 2.0;
                let mid = (y(cx), y(cy + dy));
                let r = rect(mid.0 - half, mid.1 - half, mid.0 + half, mid.1 + half);
                let cy = cy + dy;
                if h == TITLE_H {
                    // Only its words, below.
                } else if matches!(e.want, Want::Folder(_)) {
                    self.ink(0xFFFFFF, 0.1 * enter);
                    self.round_box(t, brush, r, size * 0.28);
                    // Two by two, on whole pixels.
                    let (small, step) = ((rest * 0.36).round(), (rest * 0.42).round());
                    let first = ((r.left + r.right - step - small) / 2.0, (r.top + r.bottom - step - small) / 2.0);
                    for (k, (_, pic)) in e.minis.iter().enumerate() {
                        let (l, u) = ((first.0 + (k % 2) as f32 * step).round(), (first.1 + (k / 2) as f32 * step).round());
                        self.draw_pic(t, brush, pic.as_deref(), "", rect(l, u, l + small, u + small), enter);
                    }
                } else if let Some(icon) = e.icon {
                    self.ink(0xFFFFFF, 0.75 * enter);
                    self.gfx.icon(t, icon, y(cx), y(cy), y(15.0), brush);
                } else if matches!(e.want, Want::Page(_) | Want::Answer(_) | Want::Extras) {
                    self.ink(0xFFFFFF, 0.9 * enter);
                    self.gfx.icon(t, if matches!(e.want, Want::Answer(_)) { Icon::Equals } else { Icon::Gear }, y(cx), y(cy), y(19.0), brush);
                } else {
                    self.draw_pic(t, brush, e.pic.as_deref(), &e.name, r, enter);
                }
                if e.new && matches!(h, CELL_H | SPOT_H) {
                    // On its picture's corner.
                    let wide = self.gfx.measure("New", &fonts.caption) + y(9.0);
                    let r = rect((r.right + y(9.0) - wide).round(), (r.top - y(3.0)).round(), (r.right + y(9.0)).round(), (r.top + y(11.0)).round());
                    self.ink(CAMERA_GREEN, enter);
                    self.round_box(t, brush, r, 7.0);
                    self.ink(0x000000, 0.9 * enter);
                    self.gfx.text(t, "New", &fonts.caption, r, brush);
                } else if e.new && h == LINE_H {
                    self.ink(CAMERA_GREEN, 0.95 * enter);
                    self.gfx.text(t, "New", &fonts.time_right, rect(y(x), y(top + dy), y(x + w - if e.minis.is_empty() { 8.0 } else { 50.0 }), y(top + dy + h)), brush);
                }
                self.ink(0xFFFFFF, 0.92 * enter);
                if h == SPOT_H {
                    // Its name is said at the bottom, once it's pointed at.
                } else if h == TITLE_H {
                    self.gfx.text(t, &e.name, &fonts.pill, rect(y(x + 12.0), y(top + 2.0), y(x + w - 40.0), y(top + h)), brush);
                    self.ink(0xFFFFFF, 0.45 * enter);
                    self.gfx.text(t, &e.detail, &fonts.time_right, rect(y(x + w - 60.0), y(top + 2.0), y(x + w - 26.0), y(top + h)), brush);
                    self.gfx.icon(t, Icon::ChevronRight, y(x + w - 16.0), y(top + h / 2.0 + 1.0), y(10.0), brush);
                } else if h == LINE_H {
                    let folder = matches!(e.want, Want::Folder(_));
                    self.gfx.text(t, &e.name, &fonts.bubble_text, rect(y(x + 42.0), y(top + dy), y(x + w - if folder { 48.0 } else { 8.0 } - if e.new { 32.0 } else { 0.0 }), y(top + dy + h)), brush);
                    if folder {
                        self.ink(0xFFFFFF, 0.45 * enter);
                        self.gfx.text(t, &e.detail, &fonts.time_right, rect(y(x + w - 60.0), y(top + dy), y(x + w - 26.0), y(top + dy + h)), brush);
                        self.gfx.icon(t, Icon::ChevronRight, y(x + w - 16.0), y(top + dy + h / 2.0), y(10.0), brush);
                    }
                } else if grid {
                    self.gfx.text(t, &e.name, &fonts.small_center, rect(y(x + 5.0), y(top + 58.0), y(x + w - 5.0), y(top + 78.0)), brush);
                } else if deed {
                    let sure = matches!(&e.want, Want::Deed(id, Deed::Verb(Verb::Uninstall)) if start.unsure.is(id));
                    self.gfx.text(t, if sure { "Again to uninstall" } else { &e.name }, &fonts.bubble_text, rect(y(x + 36.0), y(top), y(x + w - 10.0), y(top + h)), brush);
                } else {
                    let name = self.gfx.measure(&e.name, &fonts.pill) / s;
                    self.gfx.text(t, &e.name, &fonts.pill, rect(y(x + 50.0), y(top), y(x + w - 12.0), y(top + h)), brush);
                    self.ink(0xFFFFFF, 0.4 * enter);
                    let from = x + 50.0 + name + 12.0;
                    if from < x + w - 60.0 {
                        self.gfx.text(t, &e.detail, &fonts.time, rect(y(from), y(top), y(x + w - 12.0), y(top + h)), brush);
                    }
                }
                let on_screen = (TOP + top - scroll, TOP + top - scroll + h);
                let r = rect(ox + y(x), oy + y(on_screen.0.max(TOP)), ox + y(x + w), oy + y(on_screen.1.min(bottom)));
                if r.bottom > r.top {
                    spots.push((r, Spot::Entry(i)));
                }
            }
            t.SetTransform(&whole);
            t.PopAxisAlignedClip();
            let typed = !start.typed.trim().is_empty();
            if start.entries.is_empty() && (typed || !start.search) {
                self.ink(0xFFFFFF, 0.45);
                let none = if typed { "Nothing by that name" } else { "Loading apps…" };
                self.gfx.text(t, none, &fonts.bubble_text, rect(y(PAD + 8.0), y(TOP), y(W - PAD), y(TOP + ROW)), brush);
            }
            if start.search && !typed && tall > TOP + 20.0 {
                self.ink(0xFFFFFF, 0.4);
                self.gfx.text(t, "Start typing. Enter opens what's chosen, Esc closes.", &fonts.time, rect(y(PAD + 8.0), y(TOP - 4.0), y(W - PAD), y(TOP + 22.0)), brush);
            }
            // Where you are in it.
            let room = bottom - TOP;
            if start.long > room && tall >= bottom {
                let bar = (room * room / start.long).max(28.0);
                let from = TOP + (room - bar) * (scroll / (start.long - room)).clamp(0.0, 1.0);
                self.ink(0xFFFFFF, 0.25);
                self.round_box(t, brush, rect(y(W - 7.0), y(from), y(W - 4.0), y(from + bar)), 1.5);
            }

            // Below: who you are, and turning the PC off.
            if !start.search {
                self.arriving(t, row(5), rect(0.0, y(H - FOOT), y(W), y(H)), || {
                let mid = H - FOOT / 2.0 - 2.0;
                self.ink(0xFFFFFF, 0.1);
                t.FillRectangle(&rect(y(PAD), y(H - FOOT), y(W - PAD), y(H - FOOT) + s), brush);
                let face = rect(y(PAD + 4.0), y(mid - 16.0), y(PAD + 36.0), y(mid + 16.0));
                if let Some(image) = start.face.as_ref().and_then(|p| self.image(t, p, y(32.0).round() as u32)) {
                    gfx::rounded_image(t, &image, face.left, face.top, y(32.0), y(16.0), 1.0);
                } else {
                    self.brush.SetColor(&self.accent_now());
                    self.brush.SetOpacity(0.9);
                    self.round_box(t, brush, face, 16.0);
                    self.ink(0x000000, 0.85);
                    let first: String = start.user.chars().take(1).flat_map(char::to_uppercase).collect();
                    self.gfx.text(t, &first, &fonts.ring_value, face, brush);
                }
                // In a group an app has no name beside it.
                let nameless = |i: usize| start.entries.get(i).filter(|e| e.at.3 == SPOT_H && start.note.is_none()).map(|e| e.name.as_str());
                let hint = start.note.or(match start.hover { Some(Spot::Entry(i)) => nameless(i), _ => nameless(start.on).filter(|_| start.glide.strength() > 0.5) }).unwrap_or("Right-click an app for more");
                self.ink(0xFFFFFF, 0.92);
                self.gfx.text(t, &start.user, &fonts.pill, rect(y(PAD + 46.0), y(mid - 17.0), y(300.0), y(mid + 1.0)), brush);
                self.ink(0xFFFFFF, 0.45);
                self.gfx.text(t, hint, &fonts.time, rect(y(PAD + 46.0), y(mid - 1.0), y(330.0), y(mid + 16.0)), brush);
                let mut x = W - PAD - 36.0;
                let buttons = POWER.iter().rev().map(|(what, icon, name)| (Spot::Power(*what), *icon, *name));
                let mut said = None;
                for (spot, icon, name) in buttons {
                    let r = rect(y(x), y(mid - 17.0), y(x + 34.0), y(mid + 17.0));
                    let sure = matches!(&spot, Spot::Power(p) if start.sure.is(p));
                    let on = start.hover == Some(spot);
                    self.ink(if sure { DAY_RED } else { 0xFFFFFF }, if sure { 0.95 } else if on { 0.2 } else { 0.08 });
                    self.round_box(t, brush, r, 17.0);
                    self.ink(0xFFFFFF, 0.95);
                    self.gfx.icon(t, icon, y(x + 17.0), y(mid), y(if on { 16.0 } else { 15.0 }), brush);
                    if on {
                        said = Some(if sure { "Click again" } else { name });
                    }
                    spots.push((rect(ox + r.left, oy + r.top, ox + r.right, oy + r.bottom), spot));
                    x -= 40.0;
                }
                if let Some(said) = said {
                    self.ink(0xFFFFFF, 0.7);
                    self.gfx.text(t, said, &fonts.time_right, rect(y(330.0), y(mid - 17.0), y(x + 30.0), y(mid + 17.0)), brush);
                }
                });
            }
            t.SetTransform(&Matrix3x2::identity());
        }))?;
        start.spots = spots;
        start.sheet.show(Some(start.at), 1.0)
    }

    unsafe fn start_hover(&mut self, at: Option<(f32, f32)>) {
        let Some(start) = &mut self.start else { return };
        start.pointer = at.unwrap_or(start.pointer);
        let to = at.and_then(|(x, y)| start.spots.iter().find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)).map(|s| s.1);
        if to == start.hover {
            return;
        }
        (start.sure, start.unsure) = Default::default(); // it was about the one the pointer left
        start.hover = to;
        if let Some(Spot::Entry(i)) = to {
            start.on = i;
            start.aim();
        }
        self.start_animation();
        let _ = self.draw_start();
    }

    unsafe fn start_click(&mut self, msg: u32) {
        let Some(start) = &mut self.start else { return };
        if !start.clicks.is_click(msg) {
            start.pressed = match start.hover {
                Some(Spot::Entry(i)) => start.entries.get(i).map(|e| e.want.clone()),
                _ => None,
            };
            return;
        }
        let right = msg == WM_RBUTTONUP;
        let on = |hover: Option<Spot>| hover.and_then(|h| if let Spot::Entry(i) = h { start.entries.get(i).map(|e| e.want.clone()) } else { None });
        if !right && start.pressed.take() != on(start.hover) {
            return;
        }
        match start.hover.filter(|_| !start.pour.closing()) {
            Some(Spot::Entry(i)) if right => {
                let Some((Want::App(id), name, pic)) = start.entries.get(i).map(|e| (e.want.clone(), e.name.clone(), e.pic.clone())) else { return };
                let (hwnd, at) = (start.sheet.hwnd, (start.at.0 as f32 + start.pointer.0, start.at.1 as f32 + start.pointer.1));
                // Its windows and the rest, if it's in the dock.
                let known = self.desk.as_ref().and_then(|d| d.dock.button(&id)).cloned();
                let app = known.unwrap_or_else(|| dock::Button { starts: format!("shell:AppsFolder\\{id}"), id, name, pic, ..Default::default() });
                self.choose_menu(app, hwnd, at);
            }
            _ if right => {}
            Some(Spot::Entry(i)) => self.start_open(i),
            Some(Spot::Look) => self.set_start_look(self.prefs.start_look + 1),
            Some(Spot::Power(what)) if what.asks() && !start.sure.go_ahead(what, Instant::now(), apps::double_click()) => {
                let _ = self.draw_start();
            }
            Some(Spot::Power(what)) => {
                self.close_start(true);
                what.go();
            }
            None => {}
        }
    }

    pub(crate) fn pinned_in_start(&self, id: &str) -> bool {
        self.pins().iter().any(|p| p.eq_ignore_ascii_case(id))
    }

    pub(crate) unsafe fn toggle_pin(&mut self, id: String) {
        let mut pins = self.pins();
        let there = pins.iter().position(|p| p.eq_ignore_ascii_case(&id));
        match there {
            Some(i) => drop(pins.remove(i)),
            None => pins.push(id),
        }
        self.prefs.pins = Some(pins);
        self.prefs.save();
        if let Some(start) = &mut self.start {
            start.note = Some(if there.is_some() { "Unpinned" } else { "Pinned" });
        }
        self.fill_start(false);
        let _ = self.draw_start();
    }

    unsafe fn start_open(&mut self, i: usize) {
        let Some((want, name)) = self.start.as_ref().and_then(|s| s.entries.get(i)).map(|e| (e.want.clone(), e.name.clone())) else { return };
        match &want {
            Want::Answer(None) => return,
            Want::Folder(name) => return self.start_turns(Some(name.clone())),
            Want::Back => return self.start_turns(None),
            // Start stays open for these two.
            Want::Deed(id, Deed::PinStart) => return self.toggle_pin(id.clone()),
            Want::Deed(id, Deed::PinDock) => {
                let on = !self.docked(id);
                return self.dock_pin(id, on); // the dock says when it's done
            }
            // Windows may do it without another word.
            Want::Deed(id, Deed::Verb(Verb::Uninstall)) if self.start.as_mut().is_some_and(|s| !s.unsure.go_ahead(id.clone(), Instant::now(), apps::double_click())) => {
                let _ = self.draw_start();
                return;
            }
            Want::Deed(_, deed) => {
                if let Some((_, jump, _)) = self.start.as_ref().and_then(|s| s.best.as_ref()) {
                    match deed {
                        Deed::Own(i) => jump.open(Pick::Line(*i)),
                        Deed::Verb(verb) => jump.open(Pick::Verb(*verb)),
                        _ => {}
                    }
                }
            }
            _ => {}
        }
        // An answer is for where you were.
        self.close_start(matches!(want, Want::Answer(_)));
        match want {
            Want::Answer(text) => {
                if text.is_some_and(|t| clip::copy_text(self.hwnd, &t)) {
                    self.show_note(Icon::Check, CAMERA_GREEN, format!("Copied {name}"), "Copied");
                }
            }
            Want::Extras => self.show_rates(),
            Want::Deed(..) | Want::Folder(_) | Want::Back => {}
            Want::App(id) => {
                apps::start(&id);
                self.dock_hop(&id);
            }
            Want::Page(page) => apps::show(&format!("ms-settings:{page}")),
            Want::File(path) => apps::show(&path),
        }
    }

    unsafe fn start_key(&mut self, key: VIRTUAL_KEY) {
        let Some(start) = self.start.as_mut().filter(|s| !s.pour.closing()) else { return };
        let by = match key {
            VK_ESCAPE if !start.typed.is_empty() => {
                start.typed.clear();
                return self.fill_start(true);
            }
            VK_ESCAPE if start.inside.is_some() => return self.start_turns(None),
            VK_ESCAPE => return self.close_start(true),
            VK_RETURN => {
                let on = start.on;
                return self.start_open(on);
            }
            VK_UP => (0, -1),
            VK_DOWN => (0, 1),
            VK_LEFT => (-1, 0),
            VK_RIGHT => (1, 0),
            _ => return,
        };
        let by_hand = start.scroll.target;
        let at: Vec<_> = start.entries.iter().map(|e| if e.still { (e.at.0, e.at.1 + by_hand, e.at.2, e.at.3) } else { e.at }).collect();
        start.on = step(&at, start.on, by);
        // Bring it into view.
        if let Some((_, top, _, h)) = at.get(start.on).filter(|_| !start.entries[start.on].still) {
            let room = start.bottom() - TOP;
            let to = start.scroll.target.clamp((top + h - room).max(0.0), if start.on < COLS { 0.0f32.max(top + h - room) } else { (top - HEAD).max(0.0) }.max((top + h - room).max(0.0)));
            start.scroll.set_target(to, MOVE);
            start.hurry();
        }
        start.aim();
        self.start_animation();
    }

    unsafe fn start_wheel(&mut self, delta: i32) {
        let Some(start) = &mut self.start else { return };
        let most = (start.long - (start.bottom() - TOP)).max(0.0);
        let to = (start.scroll.target - delta as f32 / 120.0 * CELL_H).clamp(0.0, most);
        start.scroll.set_target(to, MOVE);
        start.hurry();
        start.aim(); // what's lit may be beside the list, and stay
        self.start_animation();
    }

    unsafe fn start_type(&mut self, c: char) {
        let Some(start) = self.start.as_mut().filter(|s| !s.pour.closing()) else { return };
        match c {
            '\u{8}' if start.typed.pop().is_some() => {}
            '\u{8}' if start.inside.is_some() => return self.start_turns(None),
            c if !c.is_control() && start.typed.chars().count() < 60 && !(c == ' ' && start.typed.is_empty()) => start.typed.push(c),
            _ => return,
        }
        start.note = None;
        self.choosing = None;
        start.files.look(&start.typed);
        self.fill_start(true);
        let _ = self.draw_start();
    }
}

/// What can be done with an app besides opening it.
fn deeds(id: &str, known: &jump::Found, in_start: bool, docked: bool) -> Vec<Entry> {
    let one = |deed, icon, name: &str| Entry { want: Want::Deed(id.to_string(), deed), name: name.to_string(), detail: String::new(), pic: None, icon: Some(icon), at: (0.0, 0.0, 0.0, 0.0), still: false, new: false, minis: Vec::new() };
    let verb = |v: Verb| known.verbs.contains(&v).then(|| one(Deed::Verb(v), menu::verb_name(v).0, menu::verb_name(v).1));
    let mut out: Vec<Entry> = known.lines.iter().filter_map(|l| Some(Entry { pic: l.pic.clone(), icon: l.pic.is_none().then_some(Icon::ChevronRight), ..one(Deed::Own(l.at?), Icon::Clip, &l.name) })).take(OWN).collect();
    out.extend([Verb::Admin, Verb::Folder].into_iter().filter_map(verb));
    out.push(one(Deed::PinStart, if in_start { Icon::PinSolid } else { Icon::Pin }, if in_start { "Unpin from Start" } else { "Pin to Start" }));
    out.push(one(Deed::PinDock, if docked { Icon::PinSolid } else { Icon::Pin }, if docked { "Unpin from dock" } else { "Pin to dock" }));
    out.extend(verb(Verb::Uninstall));
    out
}

fn an_app(app: &apps::InstalledApp, pic: Option<Arc<pics::Pic>>, at: (f32, f32, f32, f32)) -> Entry {
    Entry { want: Want::App(app.id.clone()), name: app.name.clone(), detail: String::new(), pic, icon: None, at, still: false, new: app.sort.new, minis: Vec::new() }
}

impl Start {
    /// Everything with nothing typed, as it was laid out, and how tall that is.
    fn put(&mut self, laid: Laid, all: &[apps::InstalledApp], pic: &dyn Fn(usize) -> Option<Arc<pics::Pic>>) -> f32 {
        self.entries = laid.things.into_iter().map(|(what, at, still)| match what {
            What::App(i) => Entry { still, ..an_app(&all[i], pic(i), at) },
            What::Folder(name, within) => {
                let minis = within.iter().take(MINIS).map(|i| (all[*i].id.clone(), pic(*i))).collect();
                Entry { want: Want::Folder(name.clone()), name, detail: within.len().to_string(), pic: None, icon: None, at, still, new: within.iter().any(|i| all[*i].sort.new), minis }
            }
            What::Back(name) => Entry { want: Want::Back, name, detail: "Esc goes back".into(), pic: None, icon: Some(Icon::ChevronLeft), at, still, new: false, minis: Vec::new() },
        }).collect();
        (self.heads, self.boxes) = (laid.heads, laid.boxes);
        if laid.left_out > 0 {
            let text = format!("{} manuals, websites and uninstallers aren't here. Type their name to find them.", laid.left_out);
            self.heads.push(Head { at: (PAD + 8.0, laid.long - HEAD - 2.0), text, still: false, look: false });
        }
        laid.long
    }

    /// Opened again while it was closing: it turns round where it is, as empty as a new one. It may have
    /// been Start and be a search now, or the other way.
    fn back(&mut self, search: bool, front: HWND) {
        self.pour.back();
        (self.search, self.front) = (search, front);
        self.typed.clear();
        (self.best, self.note, self.hover, self.pressed) = (None, None, None, None);
        (self.inside, self.turn, self.before) = (None, Spring::new(100.0), None);
        (self.sure, self.unsure) = (Asked::default(), Asked::default());
        self.scroll = Spring::new(0.0);
        self.tall.set_target(if search { TOP + 34.0 } else { H }, MOVE);
    }

    /// Where the scrolling part ends.
    fn bottom(&self) -> f32 {
        if self.search { H - 8.0 } else { H - FOOT }
    }

    /// Pictures that aren't there yet: first those you're looking at.
    fn hurry(&self) {
        let (from, to) = (self.scroll.target, self.scroll.target + self.bottom() - TOP);
        let seen = self.entries.iter().filter(|e| e.still || e.at.1 < to && e.at.1 + e.at.3 > from);
        apps::sooner(seen.flat_map(|e| match &e.want {
            Want::App(id) if e.pic.is_none() => vec![id.clone()],
            _ => e.minis.iter().filter(|m| m.1.is_none()).map(|m| m.0.clone()).collect(),
        }).collect());
    }

    /// Send the highlight to the chosen one.
    fn aim(&mut self) {
        // The text height in px was scaled when it was laid out; the highlight is scaled here.
        let s = (self.sheet.size.0 as f32) / (W + 40.0);
        let down = self.scroll.target;
        self.glide.to(self.entries.get(self.on).map(|e| {
            let (x, y, w, h) = e.at;
            let y = if e.still { y + down } else { y };
            rect(x * s, y * s, (x + w) * s, (y + h) * s)
        }));
    }

    /// You've gone to another window, neither this one nor the one it was opened over.
    /// On its way out.
    pub(crate) fn closing(&self) -> bool {
        self.pour.closing()
    }

    pub(crate) fn sheet_hwnd(&self) -> HWND {
        self.sheet.hwnd
    }

    pub(crate) unsafe fn left_for(&self, now: HWND) -> bool {
        !now.is_invalid() && now != self.sheet.hwnd && now != self.front && !missing::theirs(now)
    }
}

extern "system" fn floor_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows' own answer to everything.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

extern "system" fn start_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_MOUSEMOVE => {
                dock_view::watch_leave(hwnd);
                window::with_app(|app| app.start_hover(Some(window::mouse_pos(lparam))));
            }
            WM_MOUSELEAVE => {
                window::with_app(|app| app.start_hover(None));
            }
            WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONUP | WM_LBUTTONDBLCLK => {
                window::with_app(|app| {
                    app.start_hover(Some(window::mouse_pos(lparam)));
                    if let Some(start) = &mut app.start {
                        start.glide.press(matches!(msg, WM_LBUTTONDOWN | WM_LBUTTONDBLCLK));
                    }
                    app.start_animation();
                    app.start_click(msg);
                });
            }
            WM_MOUSEWHEEL => {
                window::with_app(|app| app.start_wheel((wparam.0 >> 16) as u16 as i16 as i32));
            }
            WM_KEYDOWN => {
                window::with_app(|app| app.start_key(VIRTUAL_KEY(wparam.0 as u16)));
            }
            WM_CHAR => {
                if let Some(c) = char::from_u32(wparam.0 as u32) {
                    window::with_app(|app| app.start_type(c));
                }
            }
            // You clicked somewhere else.
            WM_ACTIVATE if wparam.0 & 0xFFFF == 0 => {
                window::with_app(|app| {
                    // ...but not when its own menu opened, or Windows' Start is just closing: Windows
                    // then gives the keyboard to the window from before, and we take it back.
                    let menu = app.menu.as_ref().is_some_and(|m| m.kind == menu::Kind::Choose && !m.closing());
                    if !menu && app.theirs.is_none() && app.start.as_ref().is_some_and(|s| s.sheet.hwnd == hwnd) {
                        app.close_start(false);
                    }
                });
            }
            _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
        }
        LRESULT(0)
    }
}

impl crate::App {
    /// Nothing of ours has been open for a while: only what the closed notch, bar and dock need stays.
    pub(crate) unsafe fn rest_start(&mut self) {
        apps::leave();
        // The names stay, and the pictures it opens with; those the dock has too are only there once.
        let show = self.show();
        let dock = self.desk.as_ref().map(|d| &d.dock);
        if let Some(mut all) = self.desk.as_ref().and_then(|d| d.apps.lock().ok()) {
            let first = first_view(&all, &show);
            for (i, app) in all.iter_mut().enumerate() {
                let theirs = || dock.and_then(|d| d.button(&app.id)?.pic.clone());
                app.pic = if first.contains(&i) { theirs().or(app.pic.take()) } else { None };
            }
        }
        self.pics.borrow_mut().retain(|(id, _), _| dock.is_some_and(|d| d.shows(*id)));
    }
}

#[cfg(test)]
#[path = "tests/start.rs"]
mod tests;
