//! Your notifications, for the top bar's bell and the notch's tab (notes_view.rs): the ones waiting in Windows' notification centre,
//! read through Windows' own listener. A program that isn't from the Store gets no word of new
//! ones, so while the bell is there, or the card is open, it looks every few seconds at which numbers are in Windows'
//! records (banner.rs). Only when those change is the listener asked, by a copy of us (helper.rs):
//! it takes more than a megabyte that never comes back. Nothing is kept or sent.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus as Access};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};

use crate::helper::Helper;
use crate::pics::Pic;

const EVERY: Duration = Duration::from_secs(3);
const LATEST: Duration = Duration::from_secs(600);

#[derive(Clone)]
pub(crate) struct Note {
    pub(crate) id: u32,
    /// Its app's name, and what starts it.
    pub(crate) app: String,
    pub(crate) app_id: String,
    pub(crate) title: String,
    pub(crate) text: String,
    /// Unix seconds.
    pub(crate) at: i64,
    pub(crate) pic: Option<Arc<Pic>>,
    /// Who it's from, and whether that picture is round.
    pub(crate) face: Option<(Arc<Pic>, bool)>,
}

/// Newest first. None: Windows doesn't let us read them.
type List = Option<Vec<Note>>;

enum Say {
    Look,
    Remove(Vec<u32>),
}

pub(crate) struct Notes {
    list: Arc<Mutex<List>>,
    wanted: Arc<AtomicBool>,
    /// Its thread, once it was wanted for the first time.
    say: Option<Sender<Say>>,
    tell: (isize, u32),
}

impl Notes {
    /// `tell` gets `msg` when the list changes.
    pub(crate) fn new(tell: HWND, msg: u32) -> Notes {
        Notes { list: Arc::new(Mutex::new(Some(Vec::new()))), wanted: Default::default(), say: None, tell: (tell.0 as isize, msg) }
    }

    fn start(&self) -> Sender<Say> {
        let (say, said) = channel();
        let (ours, on, (tell, msg)) = (self.list.clone(), self.wanted.clone(), self.tell);
        let _ = std::thread::Builder::new().name("notes".into()).spawn(move || {
            // SAFETY: COM for this thread, and plain messages.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            let mut reader = Reader::new();
            loop {
                let said = if on.load(Ordering::SeqCst) { said.recv_timeout(EVERY) } else { said.recv().map_err(|_| RecvTimeoutError::Disconnected) };
                match said {
                    Err(RecvTimeoutError::Disconnected) => return,
                    Ok(Say::Remove(ids)) => {
                        for id in ids {
                            reader.helper.take_away(id);
                            reader.gone.insert(id);
                        }
                    }
                    Ok(Say::Look) | Err(RecvTimeoutError::Timeout) => {}
                }
                let old = ours.lock().map(|l| l.clone()).unwrap_or_default();
                let new = reader.read(&old);
                reader.helper = Helper::default();
                if let Some(mut new) = new {
                    if let Ok(mut l) = ours.lock() {
                        // What you took away while we read stays away.
                        if let (Some(new), Some(old), Some(l)) = (&mut new, &old, &*l) {
                            new.retain(|n| l.iter().any(|k| k.id == n.id) || !old.iter().any(|o| o.id == n.id));
                        }
                        *l = new;
                    }
                    let _ = unsafe { PostMessageW(Some(HWND(tell as *mut _)), msg, WPARAM(0), LPARAM(0)) };
                }
            }
        });
        say
    }

    fn say(&self, what: Say) {
        if let Some(say) = &self.say {
            let _ = say.send(what);
        }
    }

    pub(crate) fn list(&self) -> List {
        self.list.lock().map(|l| l.clone()).unwrap_or_default()
    }

    /// Something new came: look now.
    pub(crate) fn look(&self) {
        if self.wanted.load(Ordering::SeqCst) {
            self.say(Say::Look);
        }
    }

    /// When the newest came; 0: there are none.
    pub(crate) fn newest(&self) -> i64 {
        self.list.lock().ok().and_then(|l| l.as_ref()?.first().map(|n| n.at)).unwrap_or(0)
    }

    /// Look only while someone may see it.
    pub(crate) fn set_wanted(&mut self, wanted: bool) {
        if self.wanted.swap(wanted, Ordering::SeqCst) != wanted && wanted {
            if self.say.is_none() {
                self.say = Some(self.start());
            }
            self.say(Say::Look);
        }
    }

    /// Take these away: from ours at once, and Windows follows.
    pub(crate) fn remove(&self, ids: Vec<u32>) {
        if let Ok(mut l) = self.list.lock() {
            l.iter_mut().for_each(|l| l.retain(|n| !ids.contains(&n.id)));
        }
        self.say(Say::Remove(ids));
    }
}

/// What the notifications there depend on: their numbers in Windows' records, and whether we may
/// read them.
type Sign = (Vec<i64>, [String; 2]);

/// What Windows' settings say of reading them: for all programs, and for those like ours.
fn access() -> [String; 2] {
    let said = |key: PCWSTR| {
        let (mut text, mut size) = ([0u16; 16], 32);
        // SAFETY: only read, into a buffer whose size it's given.
        let _ = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("Value"), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) };
        String::from_utf16_lossy(&text)
    };
    [said(w!("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\userNotificationListener")), said(w!("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\userNotificationListener\\NonPackaged"))]
}

/// We may read them already: nobody is asked.
pub(crate) fn allowed() -> bool {
    access().iter().all(|a| a.trim_end_matches('\0') == "Allow")
}

/// None: the records can't be read.
fn sign() -> Option<Sign> {
    Some((crate::banner::listed()?, access()))
}

struct Reader {
    /// While the list is read.
    helper: Helper,
    sign: Option<Sign>,
    /// The listener has said just what's in the records: no need to ask before they change.
    /// Otherwise it's asked again then, each time a little later.
    agreed: bool,
    again: Instant,
    wait: Duration,
    /// By app.
    pics: HashMap<String, Option<Arc<Pic>>>,
    /// Taken away by you: they don't come back, however long Windows still has them.
    gone: HashSet<u32>,
}

impl Reader {
    fn new() -> Reader {
        Reader { helper: Helper::default(), sign: None, agreed: false, again: Instant::now(), wait: EVERY, pics: HashMap::new(), gone: HashSet::new() }
    }

    /// Is there anything to ask the listener?
    fn due(&mut self, sign: &Option<Sign>, now: Instant) -> bool {
        if sign.is_none() || *sign != self.sign {
            (self.sign, self.agreed, self.wait) = (sign.clone(), false, EVERY);
            return true;
        }
        !self.agreed && now >= self.again
    }

    /// The list now, if it isn't the one we have.
    fn read(&mut self, old: &List) -> Option<List> {
        let (sign, now) = (sign(), Instant::now());
        if !self.due(&sign, now) {
            return None;
        }
        (self.again, self.wait) = (now + self.wait, (self.wait * 2).min(LATEST));
        if sign.is_none() {
            self.helper = Helper::here(); // a copy every few seconds would be worse
        }
        let all = match self.helper.notes()? {
            Told::Notes(all) => all,
            Told::No => {
                self.agreed = true;
                return old.is_some().then_some(None);
            }
            Told::Ask => {
                let _ = UserNotificationListener::Current().and_then(|l| l.RequestAccessAsync()).and_then(|op| op.join()); // Windows asks you
                return None;
            }
        };
        let there: Vec<u32> = all.iter().map(|n| n.id).collect();
        self.agreed = sign.is_some_and(|s| s.0.len() == there.len() && s.0.iter().all(|id| there.contains(&(*id as u32))));
        self.gone.retain(|id| there.contains(id)); // Windows may use a number again
        let mut ids: Vec<u32> = there.into_iter().filter(|id| !self.gone.contains(id)).collect();
        let shown = ids.clone();
        let mut had: Vec<u32> = old.iter().flatten().map(|n| n.id).collect();
        ids.sort_unstable();
        had.sort_unstable();
        if ids == had && old.is_some() {
            return None;
        }
        let known = |id| old.iter().flatten().find(|n| n.id == id).cloned();
        let mut list: Vec<Note> = all.into_iter().filter(|n| shown.contains(&n.id)).map(|n| known(n.id).unwrap_or_else(|| self.pictured(n))).collect();
        list.sort_by_key(|n| std::cmp::Reverse((n.at, n.id)));
        Some(Some(list))
    }

    fn pictured(&mut self, n: Note) -> Note {
        let pic = self.pics.get(&n.app_id).cloned().unwrap_or_else(|| {
            let pic = self.helper.picture(&format!("shell:AppsFolder\\{}", n.app_id));
            if !self.helper.silent() {
                self.pics.insert(n.app_id.clone(), pic.clone());
            }
            pic
        });
        Note { pic, face: self.helper.face(n.id), ..n }
    }
}

// ---- In the copy

/// What the listener says.
pub(crate) enum Told {
    Notes(Vec<Note>),
    /// We may not read them.
    No,
    /// You haven't been asked yet.
    Ask,
}

/// `what` on a thread as the listener likes it.
fn listener<T: Send>(what: impl FnOnce(UserNotificationListener) -> Option<T> + Send) -> Option<T> {
    std::thread::scope(|s| {
        s.spawn(|| {
            // SAFETY: COM for this thread.
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            what(UserNotificationListener::Current().ok()?)
        }).join().ok().flatten()
    })
}

/// All there are, without their pictures, a line each. Nothing: it didn't work.
pub(crate) fn tell() -> String {
    listener(|l| match l.GetAccessStatus() {
        Ok(Access::Unspecified) => Some("ask\n".to_string()),
        Ok(Access::Denied) => Some("no\n".to_string()),
        _ => {
            let all = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|op| op.join()).ok()?;
            Some(all.into_iter().filter_map(|n| line(&n)).fold("yes\n".to_string(), |all, l| all + &l + "\n"))
        }
    }).unwrap_or_default()
}

pub(crate) fn heard(text: &str) -> Option<Told> {
    let mut lines = text.lines();
    Some(match lines.next()? {
        "ask" => Told::Ask,
        "no" => Told::No,
        _ => Told::Notes(lines.filter_map(|l| {
            let [id, at, app_id, app, title, text] = l.split('\t').map(String::from).collect::<Vec<_>>().try_into().ok()?;
            Some(Note { id: id.parse().ok()?, at: at.parse().ok()?, app_id, app, title, text, pic: None, face: None })
        }).collect()),
    })
}

/// Windows' own "clear all" leaves them there for a program like ours, so it's one by one.
pub(crate) fn take_away(id: u32) {
    listener(|l| l.RemoveNotification(id).ok());
}

fn line(n: &UserNotification) -> Option<String> {
    let info = n.AppInfo().ok();
    let app = info.as_ref().and_then(|a| a.DisplayInfo().and_then(|d| d.DisplayName()).ok()).map(|s| s.to_string()).unwrap_or_default();
    let app_id = info.and_then(|a| a.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default();
    let words = n.Notification().and_then(|n| n.Visual()).and_then(|v| v.GetBinding(&KnownNotificationBindings::ToastGeneric()?)).and_then(|b| b.GetTextElements());
    let mut lines = words.into_iter().flatten().filter_map(|t| t.Text().ok()).map(|t| one_line(&t.to_string()));
    let title = lines.next().unwrap_or_default();
    let text = lines.filter(|l| !l.is_empty()).collect::<Vec<_>>().join(" · ");
    // 100 ns since 1601.
    let at = n.CreationTime().map(|t| t.UniversalTime / 10_000_000 - 11_644_473_600).unwrap_or(0);
    Some(format!("{}\t{at}\t{}\t{}\t{title}\t{text}", n.Id().ok()?, one_line(&app_id), one_line(&app)))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The list as it's shown: of each app its newest, with how many more are under it; of the one
/// that's `open`, all. By their places in `all`, which is newest first.
pub(crate) fn stacked(all: &[Note], open: Option<&str>) -> Vec<(usize, usize)> {
    let mut rows: Vec<(usize, usize)> = Vec::new();
    for (i, n) in all.iter().enumerate() {
        if all[..i].iter().any(|b| b.app_id == n.app_id) {
            continue; // under its newest already
        }
        let more = || (i + 1..all.len()).filter(|k| all[*k].app_id == n.app_id);
        if open == Some(n.app_id.as_str()) {
            rows.extend(std::iter::once(i).chain(more()).map(|k| (k, 0)));
        } else {
            rows.push((i, more().count()));
        }
    }
    rows
}

/// "now", "5 min", "3 h", "2 d".
pub(crate) fn ago(now: i64, at: i64) -> String {
    match (now - at).max(0) {
        s if s < 60 => "now".into(),
        s if s < 3600 => format!("{} min", s / 60),
        s if s < 86_400 => format!("{} h", s / 3600),
        s => format!("{} d", s / 86_400),
    }
}

#[cfg(test)]
#[path = "tests/notes.rs"]
mod tests;
