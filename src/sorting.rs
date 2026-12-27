//! What's what among the installed apps, for Start (start.rs). Windows' list (apps.rs) is every shortcut in
//! its two Start menu folders, everyone's and yours, one for each app ID, and every Store app: some 200
//! entries on a PC like the user's, where one in four is a manual, a website or an uninstaller. What Windows'
//! own Start makes of it (read off it on 27 Dec 2026: 109 lines out of 222 apps):
//! - A folder with one app in it isn't shown as one. Folders in folders count as the outer one.
//! - Its own tools (Administrative Tools, Accessories, System Tools, PowerShell) aren't in the list: they're
//!   behind "Windows Tools", which opens a window. Here they're a folder like the others.
//! - Groups come from a table on the PC, by app ID or package: `TABLE`, packed. It knows Store apps and
//!   hardly any others, so most end up in "Other". What it doesn't know goes by `KNOWN` here.
//! - Nothing is left out for being a manual: that's ours (user, 27 Dec 2026: "a bit off a mess").

use std::collections::{HashMap, HashSet};

use windows::Win32::Storage::Compression::{CloseDecompressor, CreateDecompressor, Decompress, COMPRESS_ALGORITHM_LZMS};

/// The groups, as Start lists them.
pub(crate) const GROUPS: [&str; 10] = ["Games", "Chat", "Music and video", "Pictures", "Internet", "Work", "Coding", "Tools", "Windows", "Other"];
const GAMES: usize = 0;
const CHAT: usize = 1;
const MEDIA: usize = 2;
const PICTURES: usize = 3;
const INTERNET: usize = 4;
const WORK: usize = 5;
const CODING: usize = 6;
const TOOLS: usize = 7;
const WINDOWS: usize = 8;
pub(crate) const OTHER: usize = 9;

/// The numbers in Windows' table: what each is was found by what's in it.
fn of_theirs(number: u32) -> usize {
    match number {
        1 | 30 => WINDOWS,
        2 => INTERNET,
        3 => GAMES,
        5 | 6 | 9 => TOOLS,
        7 | 23 => PICTURES,
        8 => CHAT,
        13 | 20 => WORK,
        15 => CODING,
        16 | 17 => MEDIA,
        _ => OTHER, // travel, health, food, shopping…
    }
}

/// Programs that aren't in it, by the beginning of their name or their program's, letters and digits only.
const KNOWN: [(usize, &str); 9] = [
    (GAMES, "steam epicgames riotclient valorant eaapp eadesktop ealauncher battlenet ubisoftconnect goggalaxy roblox minecraft bloxstrap robloxplayer playnite prismlauncher modrinth curseforge sklauncher heroic itch wemod wandwemod"),
    (CHAT, "discord telegram signal slack whatsapp skype teamspeak element messenger viber wechat line"),
    (MEDIA, "vlc vlcmedia spotify obs obsstudio obs64 mpchc foobar2000 winamp aimp mpv musicbee itunes stremio plex kodi audacity flstudio reaper ableton equalizerapo"),
    (PICTURES, "capcut photoshop illustrator afterfx premiere blender gimp krita inkscape figma canva davinciresolve paintdotnet lightroom affinity wallpaperengine sharex"),
    (INTERNET, "googlechrome chrome firefox opera brave vivaldi arc zen librewolf torbrowser freedownloadmanager qbittorrent utorrent anydesk teamviewer tailscale cloudflare localsend nordvpn protonvpn mullvad filezilla winscp putty pageant psftp"),
    (WORK, "notion obsidian libreoffice acrobat adobeacrobat foxit sumatrapdf thunderbird todoist evernote claude chatgpt zoom"),
    (CODING, "code visualstudio cursor windsurf idea pycharm webstorm clion rider androidstudio eclipse sublimetext notepad git gitbash gitcmd gitgui github python idle idea64 nodejs docker postman opencode antigravity godot unity oraclevirtualbox virtualbox vmware gcfscape codex windowskits java"),
    (TOOLS, "winrar 7zip wiztree windirstat cpuz gpuz hwinfo hwmonitor crystaldisk msiafterburner rivatuner nvidia amdsoftware amdinstall razer logitech ghub icue rainmeter windhawk powertoys everything autohotkey revo ccleaner malwarebytes winhance hp omen"),
    (WINDOWS, "windowstools controlpanel fileexplorer registryeditor windowssecurity windowsbackup getstarted"),
];

/// The folders with Windows' own tools. They're one in Start.
const THEIRS: [&str; 6] = ["accessories", "accessibility", "administrative tools", "system tools", "windows powershell", "maintenance"];
pub(crate) const TOOLS_FOLDER: &str = "Windows tools";

/// The outer folder a shortcut is in, below "Programs"; empty: none.
pub(crate) fn folder(shortcut: &str) -> String {
    let below = shortcut.to_lowercase().rfind("\\start menu\\programs\\").and_then(|i| shortcut.get(i + 21..)).unwrap_or_default();
    let Some((outer, _)) = below.split_once('\\') else {
        // "Windows Tools", which opens a folder window with half of them.
        return if below.eq_ignore_ascii_case("Administrative Tools.lnk") { TOOLS_FOLDER.into() } else { String::new() };
    };
    let lower = outer.to_lowercase();
    if THEIRS.contains(&lower.as_str()) {
        return TOOLS_FOLDER.into();
    }
    if lower == "startup" { String::new() } else { outer.into() }
}

fn program(target: &str) -> String {
    let name = target.rsplit(['\\', '/']).next().unwrap_or_default().to_lowercase();
    name.strip_suffix(".exe").unwrap_or(&name).to_string()
}

/// Not an app: a manual, a website, an uninstaller, a helper that nobody starts by hand. It's found by
/// typing, but isn't in the way before that. Never a Store app, and never Windows' own. When in doubt it's an
/// app: one too many does less harm than a missing one ("Google Docs", "Data Recovery", "Driver Updater").
/// Windows had rules like these for its earlier Starts, by a program's name or a word in the shortcut's; those
/// by program and by file work in every language, the words only in English.
pub(crate) fn aside(name: &str, id: &str, target: &str, with: impl Fn() -> String, folder: &str) -> bool {
    if target.is_empty() && !id.contains("://") || folder == TOOLS_FOLDER {
        return false;
    }
    let web = |s: &str| ["http://", "https://"].iter().any(|w| s.to_lowercase().starts_with(w));
    if web(id) || web(target) {
        return true;
    }
    let file = target.rsplit('\\').next().unwrap_or_default().to_lowercase();
    if file.rsplit_once('.').is_some_and(|(_, e)| ["txt", "pdf", "chm", "hlp", "htm", "html", "rtf", "doc", "docx", "md", "ini", "xml", "url"].contains(&e)) {
        return true;
    }
    // Uninstallers as Windows' own list has them, less setup.exe and install.exe: the first is Visual Studio's
    // Installer, for one. unins000, uninstall64…
    let program = file.strip_suffix(".exe").unwrap_or(&file).trim_end_matches(|c: char| c.is_ascii_digit());
    match program {
        "unins" | "uninst" | "uninstal" | "uninstall" | "uninstaller" | "unwise" | "isuninst" | "isun" | "iun" | "st5unst" | "desinstalar" | "desinstalador" | "eauninstall" => return true,
        // What shows a manual.
        "hh" | "winhlp" => return true,
        "msiexec" => return with().to_lowercase().contains("/x"),
        "notepad" | "wordpad" | "write" if !with().trim().is_empty() => return true,
        _ => {}
    }
    let name = name.to_lowercase();
    if name == "uninstall tool" {
        return false; // which is an app
    }
    ["uninstall", "setup - ", "readme", "read me", "about ", "visit ", "check for "].iter().any(|w| name.starts_with(w))
        || ["samples", "setup", "more..."].contains(&name.as_str())
        || name.starts_with("sample ") && name.ends_with(" apps")
        || [" help", " manual", " manuals", " documentation", " faq", " license", " website", " web site", " reference", " tutorial", " samples", " error reporter", " uninstall"].iter().any(|w| name.ends_with(w))
        || ["module docs", "manuals (", "release notes", "what is new", "what's new", "bug report", "user manual", "license (", "documentation for ", "(online)", "install additional"].iter().any(|w| name.contains(w))
}

/// Which of `GROUPS` it's in. `theirs`: Windows' number for it, if it has one.
pub(crate) fn group(name: &str, target: &str, folder: &str, theirs: Option<u32>, game: impl FnOnce() -> bool) -> usize {
    if folder == TOOLS_FOLDER {
        return WINDOWS;
    }
    let known = |s: &str| {
        let s: String = s.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
        // A short one has to be all of it, or "ea" is in everything.
        KNOWN.iter().find(|k| k.1.split(' ').any(|w| if w.len() < 5 { s == w } else { s.starts_with(w) })).map(|k| k.0)
    };
    match theirs.map(of_theirs).filter(|g| *g != OTHER) {
        Some(g) => g,
        None => known(name).or_else(|| known(&program(target))).or_else(|| known(folder)).unwrap_or_else(|| if game() { GAMES } else { OTHER }),
    }
}

const TABLE: &str = "\\SystemApps\\MicrosoftWindows.Client.Core_cw5n1h2txyewy\\StartMenu\\Assets\\AllAppCategoryMappings";

/// Windows' numbers for those `wanted` (app IDs and package families, in small letters). None where it
/// hasn't the table, or has it in another way: then nothing is known.
pub(crate) fn theirs(wanted: &HashSet<String>) -> HashMap<String, u32> {
    let path = std::env::var("windir").unwrap_or_default() + TABLE;
    let Ok(packed) = std::fs::read(&path).or_else(|_| std::fs::read(path + ".json")) else { return HashMap::new() };
    let plain = if packed.first() == Some(&b'{') { Some(packed) } else { unpacked(&packed) };
    plain.map(|p| numbers(&p, wanted)).unwrap_or_default()
}

/// 4.5 MB of text on 27 Dec 2026, and it doesn't say how much it will be.
fn unpacked(packed: &[u8]) -> Option<Vec<u8>> {
    let mut out: Vec<u8> = Vec::with_capacity(48 << 20); // only what's written to is really taken
    let mut n = 0;
    // SAFETY: Windows writes at most as much as there's room for, and says how much that was.
    unsafe {
        let mut with = Default::default();
        CreateDecompressor(COMPRESS_ALGORITHM_LZMS, None, &mut with).ok()?;
        let done = Decompress(with, Some(packed.as_ptr().cast()), packed.len(), Some(out.as_mut_ptr().cast()), out.capacity(), Some(&mut n));
        let _ = CloseDecompressor(with);
        done.ok()?;
        out.set_len(n.min(out.capacity()));
    }
    Some(out)
}

/// {"3": ["package_family", "app.id"], "8": …}
fn numbers(json: &[u8], wanted: &HashSet<String>) -> HashMap<String, u32> {
    let (mut found, mut number, mut i) = (HashMap::new(), 0, 0);
    while let Some(from) = json[i..].iter().position(|b| *b == b'"').map(|p| i + p + 1) {
        let mut to = from;
        while to < json.len() && json[to] != b'"' {
            to += if json[to] == b'\\' { 2 } else { 1 };
        }
        let Some(text) = json.get(from..to).and_then(|t| std::str::from_utf8(t).ok()) else { break };
        i = to + 1;
        if json.get(i) == Some(&b':') {
            number = text.parse().unwrap_or(0);
        } else if wanted.contains(text) {
            found.insert(text.to_string(), number);
        }
        if i >= json.len() {
            break;
        }
    }
    found
}

#[cfg(test)]
#[path = "tests/sorting.rs"]
mod tests;
