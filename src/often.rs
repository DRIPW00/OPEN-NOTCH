//! Which apps are new and which you use most, for Start. Windows keeps count itself: how often an app came
//! to the front and for how long (UserAssist, by the same IDs as its list of apps; written for its own Start,
//! kept on this PC). It counts what's started from ours too, only not when that was. So:
//! - Most used goes by that time, but what was before this week counts half, the week before that a quarter…:
//!   else what you did last year would stay there for ever.
//! - Many shortcuts open a starter, and what you then use is another program beside or below it, counted under
//!   its path (the app used most of all had 17 minutes of 1387 under its ID): `Uses::of` puts them together.
//! - New is an app that wasn't there before, for a week or until it was in front once. That's remembered here,
//!   as nothing on the PC says it: shortcuts are made anew by updates (found on 27 Dec 2026: a browser that had
//!   been there for months had one four days old). An installer's own mark for what isn't to be shown as new is
//!   no help either: Office has it on Word and Excel.

use std::collections::HashMap;

use windows::core::{w, PWSTR};
use windows::Win32::System::Registry::{RegCloseKey, RegEnumValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ};

use crate::apps::InstalledApp;

const WEEK: i64 = 7 * 86_400;

/// How long something was in front in all, ms, and whether it ever was: by app ID, and by program, both in
/// small letters.
#[derive(Default)]
pub(crate) struct Uses {
    ids: HashMap<String, (u32, bool)>,
    programs: HashMap<String, (u32, bool)>,
}

impl Uses {
    /// An app's. `target`: its program. `alone`: no other app is in that one's folder; else nobody knows whose
    /// the time was.
    pub(crate) fn of(&self, id: &str, target: &str, alone: bool) -> (u32, bool) {
        let mine = self.ids.get(&id.to_lowercase()).copied().unwrap_or_default();
        let Some(folder) = folder_of(target).filter(|_| alone) else { return mine };
        // The ID may be a program's path itself: that's one count, not two.
        // SAFETY: asks where a known folder is.
        let own = unsafe { crate::apps::real_path(id) }.unwrap_or_default().to_lowercase();
        let more = self.programs.iter().filter(|p| p.0.starts_with(&folder) && *p.0 != own);
        more.fold(mine, |(ms, was), (_, p)| (ms.saturating_add(p.0), was || p.1))
    }
}

/// In small letters, with its last "\\". None for one that isn't an app's own, like a drive.
pub(crate) fn folder_of(program: &str) -> Option<String> {
    program.rfind('\\').map(|i| program[..=i].to_lowercase()).filter(|f| f.matches('\\').count() > 1)
}

pub(crate) fn uses() -> Uses {
    let mut found = Uses::default();
    let mut key = HKEY::default();
    // SAFETY: reads the registry into buffers whose size it's told.
    unsafe {
        let apps = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\UserAssist\\{CEBFF5CD-ACE2-4F4F-9178-9926F41749EA}\\Count");
        if RegOpenKeyExW(HKEY_CURRENT_USER, apps, None, KEY_READ, &mut key).is_err() {
            return found;
        }
        for i in 0..20_000 {
            let (mut name, mut data) = ([0u16; 1024], [0u8; 72]);
            let (mut n, mut size) = (name.len() as u32, data.len() as u32);
            let done = RegEnumValueW(key, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, Some(data.as_mut_ptr()), Some(&mut size));
            if done == windows::Win32::Foundation::ERROR_NO_MORE_ITEMS {
                break;
            }
            if done.is_ok() && size >= 16 {
                let name = plain(&String::from_utf16_lossy(&name[..n as usize]));
                if let Some(program) = crate::apps::real_path(&name) {
                    found.programs.insert(program.to_lowercase(), count(&data));
                }
                found.ids.insert(name, count(&data));
            }
        }
        let _ = RegCloseKey(key);
    }
    found
}

/// Windows writes the names with each letter 13 further on.
fn plain(name: &str) -> String {
    let turn = |c: char| if c.is_ascii_lowercase() { ((c as u8 - b'a' + 13) % 26 + b'a') as char } else { c };
    name.to_ascii_lowercase().chars().map(turn).collect::<String>().to_lowercase()
}

/// …, times started, times in front, ms in front, …
fn count(data: &[u8; 72]) -> (u32, bool) {
    let at = |i: usize| u32::from_le_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]);
    (at(12), at(4) > 0 || at(8) > 0)
}

/// What's remembered of an app: since when it's known (Unix time; 0: from the start), what it had before this
/// week (halved each time), and Windows' count as the week began.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Was {
    since: i64,
    before: u32,
    count: u32,
}

/// All apps there ever were, by a hash of their IDs.
#[derive(Default, PartialEq, Debug)]
pub(crate) struct Known {
    week: i64,
    all: HashMap<u64, Was>,
}

/// The same from one version to the next, as it's written to a file.
fn hash(id: &str) -> u64 {
    id.to_lowercase().bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3))
}

impl Known {
    pub(crate) fn parse(text: &str) -> Known {
        let mut known = Known::default();
        for line in text.lines() {
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["W", week] => known.week = week.parse().unwrap_or(0),
                [id, since, before, count] => {
                    if let (Ok(id), Ok(since), Ok(before), Ok(count)) = (u64::from_str_radix(id, 16), since.parse(), before.parse(), count.parse()) {
                        known.all.insert(id, Was { since, before, count });
                    }
                }
                _ => {}
            }
        }
        known
    }

    pub(crate) fn text(&self) -> String {
        let lines = self.all.iter().map(|(id, w)| format!("{id:x}\t{}\t{}\t{}\n", w.since, w.before, w.count));
        std::iter::once(format!("W\t{}\n", self.week)).chain(lines).collect()
    }

    /// Of what Windows says of each app (`used`: its count, `new`: never in front) to what Start goes by:
    /// `used`, s, as it weighs now, and whether it's `new`. True if there's something to write down.
    pub(crate) fn weigh(&mut self, apps: &mut [InstalledApp], now: i64) -> bool {
        let first = self.all.is_empty();
        let turn = !first && !(0..WEEK).contains(&(now - self.week));
        let mut changed = first || turn;
        for app in apps {
            let (count, sort) = (app.sort.used, &mut app.sort);
            let was = self.all.entry(hash(&app.id)).or_insert_with(|| {
                changed = true;
                // All there is so far counts as before; for the first time everything is known.
                Was { since: if first { 0 } else { now }, before: count, count }
            });
            // Windows cuts its count itself at times (one was half of what it had been an hour before), or it
            // was cleared: it goes on from there.
            if count < was.count {
                (was.count, changed) = (count, true);
            }
            let ms = was.before.saturating_add(count - was.count);
            sort.used = ms / 1000;
            sort.new &= (0..WEEK).contains(&(now - was.since));
            if turn {
                (was.before, was.count) = (ms / 2, count);
            }
        }
        if first || turn {
            self.week = now;
        }
        changed
    }
}

#[cfg(test)]
#[path = "tests/often.rs"]
mod tests;
