//! Synced lyrics from LRCLIB (lrclib.net), a free community library. Off by default
//! (Settings > General > Synced lyrics). One request per song, a moment after it starts,
//! with its title, artist and length. Kept in memory for the song playing only; nothing is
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
pub fn fetch(notify: HWND, key: String, title: String, artist: String, duration: f64) {
    let notify = notify.0 as isize;
    std::thread::spawn(move || {
        let lines = request(&title, &artist, duration).unwrap_or_default();
        let boxed = Box::into_raw(Box::new(Reply { key, lines, duration }));
        // SAFETY: the box goes to the UI thread, or comes back here if the post fails.
        unsafe {
            if PostMessageW(Some(HWND(notify as *mut _)), WM_LYRICS, WPARAM(0), LPARAM(boxed as isize)).is_err() {
                drop(Box::from_raw(boxed));
            }
        }
    });
}

fn request(title: &str, artist: &str, duration: f64) -> Option<Lines> {
    if title.trim().is_empty() || artist.trim().is_empty() {
        return None; // LRCLIB needs both
    }
    let mut path = format!("/api/get?track_name={}&artist_name={}", encode(title), encode(artist));
    // Its accepted range; the length makes the match exact (±2 s).
    if (1.0..=3600.0).contains(&duration) {
        path += &format!("&duration={}", duration.round() as u32);
    }
    // LRCLIB asks every app to name itself, with a link.
    let headers = format!("User-Agent: OpenNotch {} (https://github.com/DRIPW00/OPEN-NOTCH)\r\n", super::ABOUT_VERSION);
    let (status, body) = super::claude::https("GET", "lrclib.net", &path, &headers, "")?;
    (status == 200).then(|| from_reply(&body))
}

/// The best lines in an /api/get reply: word-timed if it has them, else line-timed.
pub(crate) fn from_reply(json: &str) -> Lines {
    if super::claude::field(json, "hasWordSync") == Some("true") {
        let words = parse_lyricsfile(&string_field(json, "lyricsfile").unwrap_or_default());
        if !words.is_empty() {
            return words;
        }
    }
    parse_lrc(&string_field(json, "syncedLyrics").unwrap_or_default())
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

/// LRC text ("[01:02.50] words", several stamps per line allowed) into sorted timed lines.
/// Tag lines like "[ar: …]" are skipped.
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
        for t in stamps {
            lines.push(Line { start: t, end: None, text: rest.trim().to_string(), words: Vec::new() });
        }
    }
    lines.sort_by(|a, b| a.start.total_cmp(&b.start));
    lines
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
