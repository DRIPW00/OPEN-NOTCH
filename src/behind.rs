//! What's behind each of our windows, softened, for the glass (glass.rs). Windows' magnifier takes
//! the pictures, in a program of its own (eye.rs): it can leave windows out, so ours aren't in
//! them. A thread here asks for one after the other, as each waits for the screen: 30 a second
//! while something moves back there, down to 3 while nothing does, none of a window that's hidden.
//! The pictures stay in memory, only the last of each. While nobody wants any, neither the thread
//! nor the helper is there.

use super::*;
use eye::{CANT, HEAD, NEW, WAIT};
use std::io::{PipeReader, PipeWriter, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use windows::Win32::System::Threading::GetCurrentThreadId;

/// Posted to the notch: WPARAM = the window with a new picture behind it; 0: there can't be any.
pub(crate) const WM_BEHIND: u32 = WM_APP + 23;

/// Between pictures, ms: while it changes, and the longest while it doesn't.
const QUICK: f32 = 33.0;
const SLOW: f32 = 320.0;
/// It works this small a part of the time at most: on a slow PC, or behind a large window, there
/// are fewer.
const SHARE: f32 = 1.0 / 14.0;
/// While its window moves or grows, though.
const RUSH: Duration = Duration::from_millis(14);
/// Nobody has wanted pictures for this long: the helper goes.
const LINGER: Duration = Duration::from_secs(2);
/// One that holds more than it needs any more is replaced, once the next has had this long to get
/// ready.
const WARM: Duration = Duration::from_secs(1);
/// A helper that ends sooner than this after it was started didn't work...
const SHORT: Duration = Duration::from_secs(30);
/// ...and after so many of those in a row there's no more glass.
const TRIES: u32 = 4;

/// How a material sees what's behind it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Look {
    /// One point of the picture for so many pixels each way...
    pub(crate) fold: usize,
    /// ...then each is the middle of so many on every side of it, twice over.
    pub(crate) blur: usize,
    /// Colours this much stronger.
    pub(crate) vivid: f32,
    /// Bright places held back, so white words can be read over them.
    pub(crate) calm: f32,
}

/// A picture of part of the screen.
pub(crate) struct Picture {
    /// Its place on the screen.
    pub(crate) at: (i32, i32),
    fold: f32,
    size: (usize, usize),
    /// `pack`ed.
    points: Vec<[u8; 4]>,
}

/// Red, green and blue, to 1, in ten bits each: finer than the screen, and a third of the room.
pub(crate) fn pack(c: [f32; 3]) -> [u8; 4] {
    let [r, g, b] = c.map(|v| (v * 1023.0 + 0.5) as u32);
    (r | g << 10 | b << 20).to_le_bytes()
}

fn one(p: [u8; 4], c: usize) -> f32 {
    (u32::from_le_bytes(p) >> (10 * c) & 1023) as f32 * (1.0 / 1023.0)
}

/// A row somewhere between two of one picture's, and those two, unpacked.
#[derive(Default)]
pub(crate) struct Line {
    now: Vec<[f32; 3]>,
    near: [(Option<usize>, Vec<[f32; 3]>); 2],
}

impl Picture {
    /// `area` pixels large.
    pub(crate) fn new(at: (i32, i32), area: (usize, usize), fold: usize, points: Vec<[u8; 4]>) -> Picture {
        Picture { at, fold: fold as f32, size: (area.0.div_ceil(fold), area.1.div_ceil(fold)), points }
    }

    /// Between which of `n` points a place is, and how far from the first to the next.
    fn between(&self, v: f32, n: usize) -> (usize, f32) {
        let v = (v / self.fold - 0.5).clamp(0.0, (n - 1) as f32);
        let i = (v as usize).min(n.saturating_sub(2));
        (i, v - i as f32)
    }

    /// The points across it at a height on the screen, for `along`.
    pub(crate) fn row(&self, y: f32, line: &mut Line) {
        let (j, k) = self.between(y - self.at.1 as f32, self.size.1);
        if line.near[0].0 != Some(j) {
            line.near.swap(0, 1); // on the way down, the lower one is the upper one next
        }
        for (near, j) in line.near.iter_mut().zip([j, (j + 1).min(self.size.1 - 1)]) {
            if near.0 != Some(j) {
                near.0 = Some(j);
                near.1.clear();
                near.1.extend(self.points[j * self.size.0..][..self.size.0].iter().map(|p| [one(*p, 0), one(*p, 1), one(*p, 2)]));
            }
        }
        line.now.clear();
        line.now.extend(line.near[0].1.iter().zip(&line.near[1].1).map(|(a, b)| [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k]));
    }

    /// The colour at `x` on the screen, on a row.
    pub(crate) fn along(&self, line: &Line, x: f32) -> [f32; 3] {
        let line = &line.now;
        let (i, k) = self.between(x - self.at.0 as f32, line.len());
        let (a, b) = (line[i], line[(i + 1).min(line.len() - 1)]);
        [a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k, a[2] + (b[2] - a[2]) * k]
    }

    /// How much red (0), green or blue there is at a place on the screen; past its edges, as much
    /// as at the edge.
    pub(crate) fn part(&self, c: usize, x: f32, y: f32) -> f32 {
        let ((i, fx), (j, fy)) = (self.between(x - self.at.0 as f32, self.size.0), self.between(y - self.at.1 as f32, self.size.1));
        let (right, down) = ((self.size.0 > 1) as usize, if self.size.1 > 1 { self.size.0 } else { 0 });
        let a = j * self.size.0 + i;
        let (p, q, r, s) = (one(self.points[a], c), one(self.points[a + right], c), one(self.points[a + down], c), one(self.points[a + down + right], c));
        let (top, low) = (p + (q - p) * fx, r + (s - r) * fx);
        top + (low - top) * fy
    }
}

/// A window that wants to know.
#[derive(Clone, Copy, PartialEq)]
struct Want {
    window: isize,
    /// Its pane: what's of ours from here down is part of the picture.
    pane: isize,
    area: RECT,
    look: Look,
}

/// And whether the thread is there.
static WANTS: Mutex<(Vec<Want>, bool)> = Mutex::new((Vec::new(), false));
static PICTURES: Mutex<Vec<(isize, Arc<Picture>)>> = Mutex::new(Vec::new());
static THREAD: AtomicU32 = AtomicU32::new(0);
static ENDING: AtomicBool = AtomicBool::new(false);
/// There has been a picture: if there's none now, it may be the lock screen.
static PROVEN: AtomicBool = AtomicBool::new(false);
/// Windows doesn't let us: the glass shows the wallpaper instead.
static BLIND: AtomicBool = AtomicBool::new(false);

pub(crate) fn blind() -> bool {
    BLIND.load(Relaxed)
}

/// From now on, pictures of `area` for `window`, whose pane is `pane`.
pub(crate) fn want(window: HWND, pane: HWND, area: RECT, look: Look) {
    let new = Want { window: window.0 as isize, pane: pane.0 as isize, area, look };
    let start = {
        let Ok(mut wants) = WANTS.lock() else { return };
        match wants.0.iter_mut().find(|w| w.window == new.window) {
            Some(old) if *old == new => return,
            Some(old) => *old = new,
            None => wants.0.push(new),
        }
        !std::mem::replace(&mut wants.1, true)
    };
    if start {
        let notch = window::NOTCH_HWND.with(|h| h.get());
        if std::thread::Builder::new().name("behind".into()).spawn(move || unsafe { watch(notch) }).is_err() {
            WANTS.lock().map(|mut w| w.1 = false).unwrap_or_default();
        }
    }
    stir();
}

/// Something moved: look now.
pub(crate) fn stir() {
    let thread = THREAD.load(Relaxed);
    if thread != 0 {
        // SAFETY: a message without anything in it, to a thread of ours.
        let _ = unsafe { PostThreadMessageW(thread, WM_BEHIND, WPARAM(0), LPARAM(0)) };
    }
}

/// We're closing. The helper would notice by itself; this way it's gone at once.
pub(crate) fn end() {
    ENDING.store(true, Relaxed);
    stir();
}

pub(crate) fn forget(window: HWND) {
    let key = window.0 as isize;
    if let Ok(mut wants) = WANTS.lock() {
        wants.0.retain(|w| w.window != key);
    }
    if let Ok(mut pictures) = PICTURES.lock() {
        pictures.retain(|p| p.0 != key);
    }
}

pub(crate) fn picture(window: HWND) -> Option<Arc<Picture>> {
    PICTURES.lock().ok()?.iter().find(|p| p.0 == window.0 as isize).map(|p| p.1.clone())
}

// ---- The helper

/// One look, as the helper is asked for it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Ask {
    pub(crate) pane: isize,
    pub(crate) area: RECT,
    pub(crate) look: Look,
    /// The number of the picture there is, or 0: if it's the same again, it isn't sent.
    pub(crate) last: u64,
}

impl Ask {
    pub(crate) const BYTES: usize = 11 * 4;

    pub(crate) fn size(&self) -> (usize, usize) {
        ((self.area.right - self.area.left) as usize, (self.area.bottom - self.area.top) as usize)
    }

    fn bytes(&self) -> [u8; Self::BYTES] {
        let (a, l) = (self.area, self.look);
        // A window's number fits in 32 bits, by Windows' promise.
        let all = [self.pane as i32, a.left, a.top, a.right, a.bottom, l.fold as i32, l.blur as i32, l.vivid.to_bits() as i32, l.calm.to_bits() as i32, self.last as i32, (self.last >> 32) as i32];
        let mut to = [0; Self::BYTES];
        to.as_chunks_mut::<4>().0.iter_mut().zip(all).for_each(|(t, v)| *t = v.to_le_bytes());
        to
    }

    /// None: that's no question of ours.
    pub(crate) fn read(from: &[u8; Self::BYTES]) -> Option<Ask> {
        let v: Vec<i32> = from.as_chunks::<4>().0.iter().map(|b| i32::from_le_bytes(*b)).collect();
        let area = RECT { left: v[1], top: v[2], right: v[3], bottom: v[4] };
        let (w, h) = (area.right.checked_sub(area.left)?, area.bottom.checked_sub(area.top)?);
        let fine = (1..=1 << 15).contains(&w) && (1..=1 << 15).contains(&h) && (1..=64).contains(&v[5]) && (0..=64).contains(&v[6]);
        fine.then(|| Ask {
            pane: v[0] as isize,
            area,
            look: Look { fold: v[5] as usize, blur: v[6] as usize, vivid: f32::from_bits(v[7] as u32), calm: f32::from_bits(v[8] as u32) },
            last: v[9] as u32 as u64 | (v[10] as u32 as u64) << 32,
        })
    }
}

struct Answer {
    /// One of eye.rs's.
    kind: u8,
    /// It holds more than it needs.
    worn: bool,
    /// How long the picture took, µs, its number and its points.
    took: u32,
    mark: u64,
    points: Vec<[u8; 4]>,
}

/// Our end of a helper. It ends with this.
struct Helper {
    process: crate::helper::Process,
    to: PipeWriter,
    from: PipeReader,
    since: Instant,
}

impl Helper {
    fn start() -> std::io::Result<Helper> {
        let (process, to, from) = crate::helper::copy_of_us(&format!("{} {}", eye::LOOK, std::process::id())).ok_or(std::io::ErrorKind::BrokenPipe)?;
        Ok(Helper { process, to, from, since: Instant::now() })
    }

    fn look(&mut self, ask: &Ask) -> std::io::Result<Answer> {
        self.to.write_all(&ask.bytes())?;
        self.answer(ask)
    }

    fn answer(&mut self, ask: &Ask) -> std::io::Result<Answer> {
        let mut head = [0; HEAD];
        self.from.read_exact(&mut head)?;
        let part = |i: usize| u32::from_le_bytes([head[i], head[i + 1], head[i + 2], head[i + 3]]);
        let mut points = Vec::new();
        if head[0] == NEW {
            let ((w, h), fold) = (ask.size(), ask.look.fold);
            points = vec![[0; 4]; w.div_ceil(fold) * h.div_ceil(fold)];
            self.from.read_exact(points.as_flattened_mut())?;
        }
        Ok(Answer { kind: head[0], worn: head[1] != 0, took: part(4), mark: part(8) as u64 | (part(12) as u64) << 32, points })
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.process.kill();
    }
}

/// How long to wait before the next helper, when this many in a row didn't work. None: give up.
fn next_try(failed: u32) -> Option<Duration> {
    (failed < TRIES).then(|| Duration::from_secs(failed.saturating_sub(1) as u64 * 2))
}

// ---- The thread

/// What the thread knows of a window that wants pictures.
struct Watched {
    want: Want,
    last: u64,
    next: Instant,
    gap: f32,
}

unsafe fn watch(notch: isize) {
    let tell = |what: isize| {
        let _ = PostMessageW(Some(HWND(notch as *mut _)), WM_BEHIND, WPARAM(what as usize), LPARAM(0));
    };
    let mut msg = MSG::default();
    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // so messages can be posted to it
    THREAD.store(GetCurrentThreadId(), Relaxed);
    let mut all: Vec<Watched> = Vec::new();
    let (mut helper, mut next): (Option<Helper>, Option<(Helper, Ask)>) = (None, None);
    let (mut failed, mut again, mut used, mut renew) = (0, Instant::now(), Instant::now(), Instant::now());
    let mut fine = true;
    while fine && !ENDING.load(Relaxed) {
        let now = Instant::now();
        let wants = {
            let Ok(mut wants) = WANTS.lock() else { break };
            if wants.0.is_empty() && used.elapsed() > LINGER {
                // Under the lock: whoever wants something from now on starts another.
                wants.1 = false;
                THREAD.store(0, Relaxed);
                return;
            }
            wants.0.clone()
        };
        all.retain(|w| wants.iter().any(|n| n.window == w.want.window));
        for want in wants {
            if let Some(w) = all.iter_mut().find(|w| w.want.window == want.window) {
                if w.want != want {
                    (w.want, w.gap, w.next, w.last) = (want, QUICK, now.min(w.next), 0);
                }
            } else {
                all.push(Watched { want, last: 0, next: now, gap: QUICK });
            }
        }
        let shown = |w: &Watched| IsWindowVisible(HWND(w.want.window as *mut _)).as_bool();
        if all.iter().any(shown) {
            used = now;
        } else if used.elapsed() > LINGER {
            (helper, next) = (None, None); // a full-screen game, say
        }
        if next.as_ref().is_some_and(|n| n.0.since.elapsed() > WARM) {
            if let Some((mut new, asked)) = next.take() {
                if new.answer(&asked).is_ok() {
                    helper = Some(new);
                } else {
                    renew = now + SHORT;
                }
            }
        }
        for w in all.iter_mut().filter(|w| w.next <= now) {
            if !shown(w) {
                w.next = now + Duration::from_millis(SLOW as u64);
                continue;
            }
            if helper.is_none() {
                if now < again {
                    w.next = again;
                    continue;
                }
                helper = Helper::start().ok();
            }
            let area = w.want.area;
            let ask = Ask { pane: w.want.pane, area, look: w.want.look, last: w.last };
            let Some(Answer { kind, worn, took, mark, points }) = helper.as_mut().and_then(|h| h.look(&ask).ok()) else {
                // It's gone. The pictures there are stay until there's another.
                failed = if helper.take().is_some_and(|h| h.since.elapsed() > SHORT) { 1 } else { failed + 1 };
                next = None;
                match next_try(failed) {
                    Some(wait) => (again, w.next) = (now + wait, now + wait),
                    None => fine = false,
                }
                break;
            };
            if kind == CANT {
                fine = PROVEN.load(Relaxed); // if it never worked, it won't
                w.next = now + Duration::from_millis(SLOW as u64);
                continue;
            }
            PROVEN.store(true, Relaxed);
            if worn && next.is_none() && now >= renew {
                next = Helper::start().and_then(|mut h| h.to.write_all(&ask.bytes()).map(|_| (h, ask))).ok();
            }
            if kind == WAIT {
                w.next = now + RUSH; // the picture there is will do until then
                continue;
            }
            let new = kind == NEW;
            if new {
                w.last = mark;
                let picture = Arc::new(Picture::new((area.left, area.top), ask.size(), ask.look.fold, points));
                // Not if it was forgotten meanwhile: it would stay for good.
                let wants = WANTS.lock();
                if wants.is_ok_and(|n| {
                    let wanted = n.0.iter().any(|n| n.window == w.want.window && n.look == w.want.look);
                    if let (true, Ok(mut pictures)) = (wanted, PICTURES.lock()) {
                        pictures.retain(|p| p.0 != w.want.window);
                        pictures.push((w.want.window, picture));
                    }
                    wanted
                }) {
                    tell(w.want.window);
                }
            }
            w.gap = if new { QUICK.max(took as f32 / 1000.0 / SHARE) } else { (w.gap * 1.4).min(SLOW) };
            w.next = now + Duration::from_millis(w.gap as u64);
        }
        let soonest = all.iter().map(|w| w.next.saturating_duration_since(Instant::now())).min().unwrap_or(LINGER);
        MsgWaitForMultipleObjectsEx(None, soonest.as_millis() as u32 + 1, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
        let mut stirred = false;
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            stirred |= msg.message == WM_BEHIND;
            DispatchMessageW(&msg);
        }
        if stirred {
            let soon = Instant::now().max(now + RUSH);
            for w in &mut all {
                w.next = w.next.min(soon);
            }
            std::thread::sleep(soon.saturating_duration_since(Instant::now()));
        }
    }
    if !fine {
        BLIND.store(true, Relaxed);
        tell(0);
    }
}

#[cfg(test)]
#[path = "tests/behind.rs"]
mod tests;
