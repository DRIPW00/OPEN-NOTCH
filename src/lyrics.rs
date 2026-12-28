//! Synced lyrics from LRCLIB (lrclib.net), a free community library. Off by default
//! (Settings > Music > Synced lyrics). One to five requests per song (request), a moment after it starts,
//! with its title, artist, album and length. Kept in memory for the song playing only; nothing is
//! written to disk. No retries: a song LRCLIB doesn't know (or a refused request) just has
//! no lyrics until it plays again.
//!
//! Songs with word timing (`hasWordSync`) come with a "lyricsfile" (YAML) giving every word's
//! start; the rest have line timing only (LRC), and their lines light up whole.

use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted with LPARAM = Box<Reply> (take it back with `Box::from_raw`).
pub const WM_LYRICS: u32 = WM_APP + 18;

/// One sung line. Times in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub start: f64,
    /// When the singing stops (word-timed songs only).
    pub end: Option<f64>,
    pub text: String,
    /// (start, word with its trailing space). Empty for line-timed songs.
    pub words: Vec<(f64, String)>,
}

impl Line {
    /// No words: an intro or an instrumental break.
    pub fn is_break(&self) -> bool {
        self.text.chars().all(|c| c.is_whitespace() || "♪♫♬♩*".contains(c))
    }
}

/// A silence this long between lines is a break of its own, s.
const BREAK_S: f64 = 4.0;

/// `lines` with a wordless line in every long gap: the intro, and wherever a line is known to
/// end well before the next one starts.
pub(crate) fn with_breaks(lines: Lines) -> Lines {
    let gap = |start: f64, end: f64| (end - start >= BREAK_S).then(|| Line { start, end: Some(end), text: String::new(), words: Vec::new() });
    let mut out: Lines = lines.first().filter(|l| !l.is_break()).and_then(|l| gap(0.0, l.start)).into_iter().collect();
    for (i, line) in lines.iter().enumerate() {
        out.push(line.clone());
        if let (Some(end), Some(next)) = (line.end.filter(|_| !line.is_break()), lines.get(i + 1).filter(|n| !n.is_break())) {
            out.extend(gap(end, next.start));
        }
    }
    out
}

/// `lines` as they came, without the breaks `with_breaks` put in (Classic).
pub(crate) fn without_breaks(lines: &Lines) -> Lines {
    lines.iter().filter(|l| !(l.text.is_empty() && l.words.is_empty() && l.end.is_some())).cloned().collect()
}

/// Sorted by start. Empty = no synced lyrics.
pub type Lines = Vec<Line>;

pub struct Reply {
    /// The song this answers (App::lyrics_key).
    pub key: String,
    pub lines: Lines,
    /// The song length it was asked with (a stale one is asked again).
    pub duration: f64,
}

/// Ask LRCLIB for a song's lyrics on a background thread; the answer is posted to `notify`.
pub fn fetch(notify: HWND, key: String, title: String, artist: String, album: String, duration: f64) {
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
    static LATEST: AtomicU32 = AtomicU32::new(0);
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(()); // LRCLIB wants one request at a time
    let notify = notify.0 as isize;
    let mine = LATEST.fetch_add(1, Relaxed) + 1;
    std::thread::spawn(move || {
        // Skipping through songs, or a length that comes just after the title: only ask for the last.
        std::thread::sleep(std::time::Duration::from_millis(250));
        let _turn = TURN.lock();
        if LATEST.load(Relaxed) != mine {
            return;
        }
        let post = |lines: Lines| {
            let boxed = Box::into_raw(Box::new(Reply { key: key.clone(), lines, duration }));
            // SAFETY: the box goes to the UI thread, or comes back here if the post fails.
            unsafe {
                if PostMessageW(Some(HWND(notify as *mut _)), WM_LYRICS, WPARAM(0), LPARAM(boxed as isize)).is_err() {
                    drop(Box::from_raw(boxed));
                }
            }
        };
        post(request(&title, &artist, &album, duration, &post).unwrap_or_default());
    });
}

/// The song's lines: from its own album, then by its exact names, then plainer ones, then
/// without duration (fast single-track fallback for outro/mastering length differences), then
/// from LRCLIB's search. Lines that will do go to `early` while it looks for better ones: by
/// names alone LRCLIB gives its oldest record within 2 s, whatever its length or timing. None
/// if it can't be reached or refuses, and then it isn't asked again.
fn request(title: &str, artist: &str, album: &str, duration: f64, early: &dyn Fn(Lines)) -> Option<Lines> {
    // LRCLIB asks for a pause between requests.
    let pause = || std::thread::sleep(std::time::Duration::from_millis(300));
    let (plain, by) = plain_names(title, artist);
    let mut found = (Vec::new(), 0.0);
    if !album.trim().is_empty() {
        found = ask(title, artist, album, duration)?;
    }
    let release = !found.0.is_empty();
    if !release {
        if !album.trim().is_empty() {
            pause();
        }
        found = ask(title, artist, "", duration)?;
    }
    if found.0.is_empty() && (plain != title || by != artist) {
        pause();
        found = ask(plain, by, "", duration)?;
    }
    // Fast single-record fallback without duration: handles outro/fade differences (>2 s)
    // without downloading a 200 KB /api/search response first.
    if found.0.is_empty() && duration >= 1.0 {
        pause();
        let loose = ask(plain, by, "", 0.0)?;
        if !loose.0.is_empty() && (loose.1 <= 0.0 || (loose.1 - duration).abs() <= EXACT_VERSION_S) {
            found = loose;
        }
    }
    let (lines, length) = found;
    // Another pressing of a song can start up to a second sooner: look for one of this length.
    let near = release || (duration >= 1.0 && (length - duration).abs() <= NEAR_S);
    if !lines.is_empty() && (duration < 1.0 || (near && by_word(&lines))) {
        return Some(lines); // without its length there's no telling the versions apart
    }
    if !lines.is_empty() {
        early(lines.clone());
    }
    // The right release without word timing: only change it for the same thing with.
    let better = |new: &Lines| lines.is_empty() || !near || (by_word(new) && agree(&lines, new));
    // Try structured track+artist, then combined full-text (keeps artist in top 20), then title-only.
    let named = format!("track_name={}&artist_name={}", encode(plain), encode(by));
    let both = format!("q={}", encode(&format!("{plain} {by}")));
    let alone = format!("q={}", encode(&search_words(title)));
    let have_both = !plain.is_empty() && !by.is_empty();
    for (q, fits) in [(named, have_both), (both, lines.is_empty() && have_both), (alone, lines.is_empty())] {
        if !fits {
            continue;
        }
        pause();
        let answer = get(&format!("/api/search?{q}"));
        let Some((200, body)) = answer else { return (!lines.is_empty()).then_some(lines) };
        let within = if duration < 1.0 { f64::INFINITY } else if lines.is_empty() { SAME_VERSION_S } else { NEAR_S };
        let found = closest(&body, title, artist, duration, within, !near && !lines.is_empty(), &better);
        if !found.is_empty() {
            return Some(found);
        }
    }
    Some(lines)
}

fn by_word(lines: &Lines) -> bool {
    lines.iter().any(|l| !l.words.is_empty())
}

/// Two files time a song alike: they share half of the lines `a` has once, and 2 in 3 of those
/// start within half a second. (Files often split their lines differently.)
pub(crate) fn agree(a: &Lines, b: &Lines) -> bool {
    let once = |lines: &Lines| {
        let mut starts: std::collections::HashMap<String, Option<f64>> = std::collections::HashMap::new();
        for l in lines.iter().filter(|l| !l.is_break()) {
            starts.entry(words(&l.text).concat()).and_modify(|s| *s = None).or_insert(Some(l.start));
        }
        starts.into_iter().filter_map(|(text, s)| Some((text, s?))).collect::<std::collections::HashMap<_, _>>()
    };
    let (a, b) = (once(a), once(b));
    let apart: Vec<f64> = a.iter().filter_map(|(text, s)| Some((b.get(text)? - s).abs())).collect();
    let same = apart.iter().filter(|d| **d <= 0.5).count();
    same > 0 && apart.len() * 2 >= a.len() && same * 3 >= apart.len() * 2
}

/// A search result this much longer or shorter is another version, timed differently, s.
const SAME_VERSION_S: f64 = 10.0;
/// Exact title + artist matches (no version-word mismatch) allow a wider outro/fade difference, s.
const EXACT_VERSION_S: f64 = 30.0;
/// LRCLIB's lengths are mostly whole seconds: within this it's the same one.
const NEAR_S: f64 = 0.75;

/// The lines of the search result that is this song in this version, or none: wrong lyrics are
/// worse than no lyrics. `within`: how far its length may be off, s; `full_name`: extras like
/// "(feat. ...)" have to be the same too; `good` has the last word.
pub(crate) fn closest(json: &str, title: &str, artist: &str, duration: f64, within: f64, full_name: bool, good: &dyn Fn(&Lines) -> bool) -> Lines {
    let plain_w = words(plain_names(title, artist).0).concat();
    let mut fits: Vec<(bool, bool, bool, f64, &str)> = json
        .split("{\"id\":") // the quotes inside a string are escaped, so this only starts a result
        .skip(1)
        .filter_map(|song| {
            let (name, by) = (string_field(song, "trackName")?, string_field(song, "artistName")?);
            let off = if duration < 1.0 {
                0.0
            } else {
                (super::claude::field(song, "duration")?.parse::<f64>().ok()? - duration).abs()
            };
            let other_name = words(&name) != words(title);
            let exact_title = !plain_w.is_empty() && words(plain_names(&name, &by).0).concat() == plain_w;
            let limit = if exact_title && within >= SAME_VERSION_S { within.max(EXACT_VERSION_S) } else { within };
            let fits = off <= limit && !(full_name && other_name);
            let album = string_field(song, "albumName").unwrap_or_default();
            (fits && same_song(title, artist, &name, &by, &album)).then(|| (other_name, off > NEAR_S, super::claude::field(song, "hasWordSync") != Some("true"), off, song))
        })
        .collect();
    // Its full name first, then its very length, then word timing.
    fits.sort_by(|a, b| (a.0, a.1, a.2).cmp(&(b.0, b.1, b.2)).then(a.3.total_cmp(&b.3)));
    fits.iter().map(|f| from_reply(f.4)).find(|lines| !lines.is_empty() && good(lines)).unwrap_or_default()
}

/// Words that make another version of a song.
const VERSIONS: [&str; 14] = ["remix", "live", "sped", "slowed", "reverb", "nightcore", "karaoke", "instrumental", "acoustic", "cover", "demo", "unplugged", "lofi", "8d"];

/// Split a multi-artist credit ("A, B & C feat. D") into individual artist names.
fn split_artists(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = s.as_bytes();
    let low = s.to_ascii_lowercase();
    let mut i = 0;
    while i < bytes.len() {
        let rest = &s[i..];
        let low_rest = &low[i..];
        let sep_len = if [",", "&", ";", "/"].iter().any(|p| rest.starts_with(p)) {
            Some(1)
        } else if ["×", "•", "·"].iter().find_map(|p| rest.starts_with(p).then_some(p.len())).is_some() {
            ["×", "•", "·"].iter().find_map(|p| rest.starts_with(p).then_some(p.len()))
        } else {
            [" feat. ", " feat ", " ft. ", " ft ", " featuring ", " x ", " with "].iter().find_map(|p| low_rest.starts_with(p).then_some(p.len()))
        };
        if let Some(len) = sep_len {
            let part = s[start..i].trim();
            if !part.is_empty() {
                out.push(part);
            }
            i += len;
            start = i;
        } else {
            i += rest.chars().next().map_or(1, char::len_utf8);
        }
    }
    let tail = s[start..].trim();
    if !tail.is_empty() {
        out.push(tail);
    }
    out
}

/// Is a result (`name`, `by`, `album`) the song a player calls `title` by `artist`? The title
/// has to be the same and one of its artists, or its album, named by the player too. A video's
/// title often has more in it ("Kesariya - Brahmastra | Ranbir Kapoor | Arijit Singh"): there
/// the rest of it has to name them.
pub(crate) fn same_song(title: &str, artist: &str, name: &str, by: &str, album: &str) -> bool {
    let (shown, all) = (words(title), words(name));
    if VERSIONS.iter().any(|v| shown.iter().any(|w| w == v) != all.iter().any(|w| w == v)) {
        return false;
    }
    let (plain, who) = plain_names(title, artist);
    let song = words(plain_names(name, by).0);
    if song.is_empty() {
        return false;
    }
    let same = song.concat() == words(plain).concat();
    let mut rest = shown.clone();
    match find(&shown, &song) {
        Some(at) => drop(rest.drain(at..at + song.len())),
        None if !same => return false,
        None => {}
    }
    if !same && find(&shown, &words(who)).is_some() {
        return false; // the player names both, and it's another title
    }
    let from = name.split_once("From ").map_or("", |(_, film)| film);
    let player_artists = split_artists(artist);
    let named = |s: &str| {
        let w = words(s);
        w.concat().chars().count() >= 2
            && (find(&rest, &w).is_some()
                || (same && (find(&words(artist), &w).is_some() || player_artists.iter().any(|pa| alike(s, pa)))))
    };
    let film = |s: &str| words(s).concat().chars().count() >= 4 && find(&rest, &words(s)).is_some();
    split_artists(by).into_iter().any(named) || named(by) || (same && alike(by, who)) || film(album) || film(from)
}

/// Where `part` is in `all`, word for word.
fn find(all: &[String], part: &[String]) -> Option<usize> {
    if part.is_empty() { None } else { all.windows(part.len()).position(|w| w == part) }
}

/// One artist's name is in the other: "TheWeeknd" and "The Weeknd", "Queen Official" and "Queen".
fn alike(a: &str, b: &str) -> bool {
    let (a, b) = (words(a).concat(), words(b).concat());
    a.chars().count().min(b.chars().count()) >= 3 && (a.contains(&b) || b.contains(&a)) || (!a.is_empty() && a == b)
}

/// The words of a name in lower case, without accents or apostrophes: "Don't" is "dont".
pub(crate) fn words(s: &str) -> Vec<String> {
    use windows::Win32::Globalization::{NormalizationKD, NormalizeString};
    let wide: Vec<u16> = s.encode_utf16().collect();
    let mut out = vec![0u16; wide.len() * 18 + 1]; // the most it can grow
    // SAFETY: both buffers outlive the call, which is told their lengths.
    let n = if wide.is_empty() { 0 } else { unsafe { NormalizeString(NormalizationKD, &wide, Some(&mut out)) } };
    let apart = if n > 0 { String::from_utf16_lossy(&out[..n as usize]) } else { s.to_string() };
    let kept: String = apart.chars().filter(|c| !('\u{300}'..='\u{36F}').contains(c) && !"'’‘`".contains(*c)).flat_map(char::to_lowercase).collect();
    // Vowel signs and the like belong to their letter in Indian scripts.
    kept.split(|c: char| !(c.is_alphanumeric() || ('\u{900}'..='\u{DFF}').contains(&c) || ('\u{3099}'..='\u{309A}').contains(&c))).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// What to search a video's title for: up to its first "|", without the words that only say
/// what kind of video it is.
pub(crate) fn search_words(title: &str) -> String {
    const EXTRA: [&str; 17] = ["official", "full", "video", "audio", "song", "songs", "music", "lyrics", "lyric", "lyrical", "with", "hd", "4k", "hq", "visualizer", "remastered", "mv"];
    let all = words(plain_title(title).split(['|', '｜']).next().unwrap_or(title));
    let kept: Vec<&str> = all.iter().map(String::as_str).filter(|w| !EXTRA.contains(w)).collect();
    if kept.is_empty() { all.join(" ") } else { kept.join(" ") }
}

/// A song's plain title and artist, also from a video's: "The Weeknd - Blinding Lights
/// (Official Video)" by "TheWeekndVEVO" is "Blinding Lights" by "The Weeknd".
pub(crate) fn plain_names<'a>(title: &'a str, artist: &'a str) -> (&'a str, &'a str) {
    let artist = artist.trim();
    let artist = artist.strip_suffix(" - Topic").or(artist.strip_suffix("VEVO")).unwrap_or(artist);
    // YOASOBI「アイドル」
    if let Some((who, (song, _))) = title.split_once('「').and_then(|(who, r)| Some((who.trim(), r.split_once('」')?))) {
        if !song.is_empty() && !who.is_empty() && (artist.is_empty() || alike(who, artist)) {
            return (song.trim(), who);
        }
    }
    let title = plain_title(title);
    let split = [" - ", " – ", " — "].iter().find_map(|dash| title.split_once(dash));
    match split {
        Some((who, song)) if !song.trim().is_empty() && (artist.is_empty() || alike(first_artist(who), artist)) => (song.trim(), first_artist(who)),
        Some((song, who)) if !song.trim().is_empty() && !artist.is_empty() && alike(first_artist(who), artist) => (song.trim(), first_artist(who)),
        _ => (title, first_artist(artist)),
    }
}

/// "BedRock (feat. Lloyd) [2011 Remaster]" -> "BedRock"; "Song - 2011 Remaster" -> "Song".
pub(crate) fn plain_title(title: &str) -> &str {
    const TAGS: [&str; 25] = [
        "feat", "ft.", "with ", "from ", "remaster", "version", "edit", "mix", "live", "deluxe", "bonus",
        "explicit", "clean", "official", "lyric", "audio", "video", "visuali", "soundtrack", "mono", "stereo",
        "single", "album", "original", "ost",
    ];
    let low = title.to_ascii_lowercase(); // same byte length for ASCII markers
    // Parenthetical/bracketed extras: "(2011 Remaster)", "(Taylor's Version)", "(feat. ...)", "[Official Video]"
    let mut bracket: Option<usize> = None;
    for (open, close) in [('(', ')'), ('[', ']')] {
        let mut from = 0;
        while let Some(rel) = low[from..].find(open) {
            let at = from + rel;
            let end = low[at + 1..].find(close).map_or(low.len(), |c| at + 1 + c);
            let inside = &low[at + 1..end];
            if TAGS.iter().any(|t| inside.contains(t)) {
                bracket = Some(bracket.map_or(at, |b| b.min(at)));
                break;
            }
            from = (end + 1).min(low.len());
        }
    }
    let inline = [" feat. ", " feat ", " ft. "].iter().filter_map(|m| low.find(m)).min();
    let dash = [" - ", " – ", " — "]
        .iter()
        .filter_map(|sep| low.rfind(sep))
        .filter(|&at| ["remaster", "version", "edit", "mix", "live", "single", "mono", "stereo", "from ", "radio", "explicit", "clean", "deluxe", "bonus", "original", "soundtrack"].iter().any(|w| low[at..].contains(w)))
        .min();
    let end = [bracket, inline, dash].into_iter().flatten().min().unwrap_or(title.len());
    let plain = title[..end].trim();
    if plain.is_empty() { title } else { plain }
}

/// "Young Money, Lloyd & Gudda" -> "Young Money"
pub(crate) fn first_artist(artist: &str) -> &str {
    split_artists(artist).into_iter().next().unwrap_or(artist)
}

/// The lines under these exact names, and the length of the song they're for.
fn ask(title: &str, artist: &str, album: &str, duration: f64) -> Option<(Lines, f64)> {
    if title.trim().is_empty() || artist.trim().is_empty() {
        return Some((Vec::new(), 0.0)); // LRCLIB needs both
    }
    let mut path = format!("/api/get?track_name={}&artist_name={}", encode(title), encode(artist));
    if !album.is_empty() {
        path += &format!("&album_name={}", encode(album));
    }
    // Its accepted range; the length makes the match exact (±2 s).
    if (1.0..=3600.0).contains(&duration) {
        path += &format!("&duration={}", duration.round() as u32);
    }
    match get(&path)? {
        (200, body) => Some((from_reply(&body), super::claude::field(&body, "duration").and_then(|d| d.parse().ok()).unwrap_or(duration))),
        (429 | 503, _) => None,
        _ => Some((Vec::new(), 0.0)),
    }
}

fn get(path: &str) -> Option<(u32, String)> {
    use std::time::{Duration, Instant};
    static WAIT: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    if WAIT.lock().ok()?.is_some_and(|until| Instant::now() < until) {
        return None;
    }
    // LRCLIB asks every app to name itself, with a link.
    let headers = format!("User-Agent: OpenNotch {} (https://github.com/DRIPW00/OPEN-NOTCH)\r\n", super::ABOUT_VERSION);
    let (status, body, wait) = super::claude::https_wait("GET", "lrclib.net", path, &headers, "")?;
    if let Some(secs) = hold_off(status, wait) {
        // And a little longer, by chance, so that not everyone comes back at once.
        let more = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.subsec_millis() % 300);
        *WAIT.lock().ok()? = Some(Instant::now() + Duration::from_secs(secs as u64).mul_f64(1.0 + more as f64 / 1000.0));
    }
    Some((status, body))
}

/// How long to leave LRCLIB alone after this answer, s: what it says, which its rules ask every
/// app to keep to.
pub(crate) fn hold_off(status: u32, wait: Option<u32>) -> Option<u32> {
    matches!(status, 429 | 503).then(|| wait.unwrap_or(60).clamp(1, 3600))
}

/// The best lines in an /api/get reply: word-timed if it has them, else line-timed.
pub(crate) fn from_reply(json: &str) -> Lines {
    if super::claude::field(json, "hasWordSync") == Some("true") {
        let words = parse_lyricsfile(&string_field(json, "lyricsfile").unwrap_or_default());
        if !words.is_empty() {
            return with_breaks(words);
        }
    }
    with_breaks(parse_lrc(&string_field(json, "syncedLyrics").unwrap_or_default()))
}

/// Percent-encode a query value (everything but unreserved characters).
pub(crate) fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// A JSON string value (`"key": "…"`), unescaped; None if absent, null or not a string.
pub(crate) fn string_field(json: &str, key: &str) -> Option<String> {
    let after = &json[json.find(&format!("\"{key}\""))? + key.len() + 2..];
    unescape(after.trim_start().strip_prefix(':')?.trim_start().strip_prefix('"')?)
}

/// The text up to the closing quote, with JSON escapes undone (YAML's double quotes use the
/// same ones). None if it never ends.
fn unescape(after_quote: &str) -> Option<String> {
    let mut out = String::new();
    let mut chars = after_quote.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                'r' => out.push('\r'),
                'b' | 'f' => {}
                'u' => {
                    let first = hex4(&mut chars)?;
                    let code = if (0xD800..0xDC00).contains(&first) {
                        // A surrogate pair (an emoji): two \u escapes in a row
                        if chars.next()? != '\\' || chars.next()? != 'u' {
                            return None;
                        }
                        let low = hex4(&mut chars)?;
                        0x10000 + ((first as u32 - 0xD800) << 10) + (low as u32).wrapping_sub(0xDC00)
                    } else {
                        first as u32
                    };
                    out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                }
                other => out.push(other), // \" \\ \/
            },
            _ => out.push(c),
        }
    }
    None
}

/// The 4 hex digits after "\u".
fn hex4(chars: &mut std::str::Chars) -> Option<u16> {
    u16::from_str_radix(&chars.take(4).collect::<String>(), 16).ok()
}

/// LRC text ("[01:02.50] words", several stamps per line allowed, plus optional Enhanced LRC
/// inline word timestamps "<01:02.50>word") into sorted timed lines. Tag lines like "[ar: …]" are skipped.
pub(crate) fn parse_lrc(text: &str) -> Lines {
    let mut lines = Vec::new();
    for raw in text.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(tag) = rest.strip_prefix('[') {
            let Some(end) = tag.find(']') else { break };
            match stamp(&tag[..end]) {
                Some(t) => stamps.push(t),
                None => break,
            }
            rest = tag[end + 1..].trim_start();
        }
        let body = rest.trim();
        for t in stamps {
            let (plain, words) = parse_enhanced_words(body, t);
            lines.push(Line { start: t, end: None, text: plain, words });
        }
    }
    lines.sort_by(|a, b| a.start.total_cmp(&b.start));
    lines
}

/// Parse Enhanced LRC inline word tags (`<mm:ss.xx>word ...`) if present; otherwise return `(body, [])`.
fn parse_enhanced_words(body: &str, line_start: f64) -> (String, Vec<(f64, String)>) {
    if !body.contains('<') {
        return (body.to_string(), Vec::new());
    }
    let mut words: Vec<(f64, String)> = Vec::new();
    let mut plain = String::new();
    let mut rest = body;
    let mut cur_t = line_start;
    let mut saw_tag = false;
    while let Some(lt) = rest.find('<') {
        let before = &rest[..lt];
        if !before.is_empty() {
            plain.push_str(before);
            if saw_tag || !before.trim().is_empty() {
                words.push((cur_t, before.to_string()));
            }
        }
        let after = &rest[lt + 1..];
        let Some(gt) = after.find('>') else {
            plain.push_str(&rest[lt..]);
            if saw_tag {
                words.push((cur_t, rest[lt..].to_string()));
            }
            rest = "";
            break;
        };
        if let Some(t) = stamp(&after[..gt]) {
            saw_tag = true;
            cur_t = t;
            rest = &after[gt + 1..];
        } else {
            let chunk = &rest[lt..lt + 1 + gt + 1];
            plain.push_str(chunk);
            if saw_tag {
                words.push((cur_t, chunk.to_string()));
            }
            rest = &after[gt + 1..];
        }
    }
    if !rest.is_empty() {
        plain.push_str(rest);
        if saw_tag {
            words.push((cur_t, rest.to_string()));
        }
    }
    if !saw_tag {
        return (body.to_string(), Vec::new());
    }
    words.retain(|(_, w)| !w.is_empty());
    (plain.trim().to_string(), words)
}

/// "mm:ss.xx" (or "mm:ss") → seconds.
fn stamp(tag: &str) -> Option<f64> {
    let (m, s) = tag.split_once(':')?;
    let (m, s) = (m.trim().parse::<u32>().ok()?, s.trim().parse::<f64>().ok()?);
    (s >= 0.0).then_some(m as f64 * 60.0 + s)
}

/// LRCLIB's lyricsfile (the `lines:` list of its YAML) into word-timed lines:
///
/// ```text
/// lines:
/// - text: I take my drama straight
///   start_ms: 11300
///   end_ms: 14950
///   words:
///   - text: 'I '
///     start_ms: 11300
/// ```
/// Only that shape is read; anything else in the file is skipped.
pub(crate) fn parse_lyricsfile(yaml: &str) -> Lines {
    let mut lines: Lines = Vec::new();
    let mut in_lines = false;
    for raw in yaml.lines() {
        let indent = raw.len() - raw.trim_start().len();
        let item = raw.trim_start();
        if indent == 0 && !item.starts_with('-') {
            in_lines = item.trim_end() == "lines:"; // a top-level key: in or out of the list
            continue;
        }
        if !in_lines {
            continue;
        }
        let (dash, kv) = match item.strip_prefix("- ") {
            Some(rest) => (true, rest),
            None => (false, item),
        };
        let Some((key, value)) = kv.split_once(':') else { continue };
        let value = scalar(value.trim());
        let ms = || value.parse::<f64>().ok().map(|v| v / 1000.0);
        match (indent, dash, key.trim()) {
            (0, true, "text") => lines.push(Line { start: 0.0, end: None, text: value, words: Vec::new() }),
            (2, false, "start_ms") => {
                if let (Some(line), Some(t)) = (lines.last_mut(), ms()) {
                    line.start = t;
                }
            }
            (2, false, "end_ms") => {
                if let Some(line) = lines.last_mut() {
                    line.end = ms();
                }
            }
            (2, true, "text") => {
                if let Some(line) = lines.last_mut() {
                    line.words.push((f64::NAN, value));
                }
            }
            (4, false, "start_ms") => {
                if let (Some(word), Some(t)) = (lines.last_mut().and_then(|l| l.words.last_mut()), ms()) {
                    word.0 = t;
                }
            }
            _ => {}
        }
    }
    for line in &mut lines {
        line.words.retain(|(t, _)| t.is_finite()); // a word without a start can't be timed
    }
    lines.retain(|l| !l.text.is_empty() || !l.words.is_empty());
    lines.sort_by(|a, b| a.start.total_cmp(&b.start));
    lines
}

/// A YAML scalar: 'single' ('' = '), "double" (escapes) or plain.
fn scalar(v: &str) -> String {
    if let Some(inner) = v.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        inner.replace("''", "'")
    } else if let Some(rest) = v.strip_prefix('"') {
        unescape(rest).unwrap_or_default()
    } else {
        v.to_string()
    }
}

/// The line playing at `position` seconds: its index, or None before the first line.
pub(crate) fn line_at(lines: &Lines, position: f64) -> Option<usize> {
    lines.partition_point(|l| l.start <= position).checked_sub(1)
}

/// The line to show in the middle at `position`, and when it got there: a line arrives when
/// the one before it finishes (word-timed songs know that) or else when it starts, so a
/// finished line doesn't hang on through the pause before the next one. None before the first.
pub(crate) fn shown_at(lines: &Lines, position: f64) -> Option<(usize, f64)> {
    let arrives = |k: usize| match k.checked_sub(1).and_then(|p| lines[p].end) {
        Some(end) => end.min(lines[k].start),
        None => lines[k].start,
    };
    let k = (0..lines.len()).take_while(|&k| arrives(k) <= position).last()?;
    Some((k, arrives(k)))
}

/// How far the singing is through a word-timed line: the word being sung and how much of it
/// (0–1), or None before its first word. `next_start` is the next line's start, used when the
/// line has no end of its own.
pub(crate) fn word_at(line: &Line, next_start: Option<f64>, position: f64) -> Option<(usize, f32)> {
    let i = line.words.partition_point(|(t, _)| *t <= position).checked_sub(1)?;
    let start = line.words[i].0;
    // A word lasts until the next word starts; the last one until the line ends.
    let end = line.words.get(i + 1).map(|w| w.0).or(line.end).or(next_start).unwrap_or(start + 0.5);
    let part = if end > start { ((position - start) / (end - start)).clamp(0.0, 1.0) } else { 1.0 };
    Some((i, part as f32))
}

#[cfg(test)]
#[path = "tests/lyrics.rs"]
mod tests;
