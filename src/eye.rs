//! The helper that looks behind our windows for the glass (behind.rs): a copy of the program with
//! nothing in it but Windows' magnifier, which can leave windows out of its picture. It brings the
//! graphics driver with it, some 35 MB that are only given back when a program ends: so it's one
//! of its own, there only while there's glass to see through. It reads what to look at from its
//! input, answers on its output, and is gone as soon as that ends.

use super::*;
use behind::{Ask, Look};
use std::io::{Read, Write};
use std::sync::Mutex;
use windows::core::{s, BOOL};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
use windows::Win32::UI::Magnification::{MagImageScalingCallback, MAGIMAGEHEADER, MAGTRANSFORM, MW_FILTERMODE_EXCLUDE, WC_MAGNIFIERW};

/// How the helper is started: this, and whose windows to leave out.
pub(crate) const LOOK: &str = "--look-behind";
/// There's something in JOB.
const WM_LOOK: u32 = WM_APP + 1;
/// Longer than this for one look: it's stuck, and we end; another is started. The first brings the
/// graphics driver in, which can take a while as Windows starts.
const STUCK_MS: u32 = 2_000;
const FIRST_MS: u32 = 20_000;
/// A magnifier that was resized is given this long to see again. If it's black then, it is black.
const DAZED: Duration = Duration::from_millis(150);
/// A magnifier gets smaller this long after it had to be large. What that took Windows keeps until
/// the program ends: after this long, or so long without any use for one, we're worn.
const LINGER: Duration = Duration::from_secs(2);
const CALM: Duration = Duration::from_secs(10);

/// What an answer begins with: one of these and if we're worn, how long the picture took, µs, and
/// its `mark`.
pub(crate) const HEAD: usize = 16;
pub(crate) const CANT: u8 = 0;
/// Nothing yet: it was only just resized.
pub(crate) const WAIT: u8 = 1;
pub(crate) const SAME: u8 = 2;
/// The points follow.
pub(crate) const NEW: u8 = 3;

/// What to look at next, and then the answer.
static JOB: Mutex<(Option<Ask>, Vec<u8>)> = Mutex::new((None, Vec::new()));

/// Were we started only to look? Then do so until nobody asks any more.
pub(crate) fn helping() -> bool {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some(LOOK) {
        return false;
    }
    if let Some(pid) = args.next().and_then(|p| p.parse().ok()) {
        // SAFETY: windows and a magnifier of our own, on this thread.
        let _ = unsafe { help(pid) };
    }
    end()
}

/// With a magnifier still there a program crashes as it ends by itself. Windows cleans up.
fn end() -> ! {
    // SAFETY: our own process.
    let _ = unsafe { TerminateProcess(GetCurrentProcess(), 0) };
    std::process::abort()
}

unsafe fn help(pid: u32) -> Result<()> {
    // The pointer is a busy one until a program that starts has taken a message.
    let mut msg = MSG::default();
    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE); // so messages can be posted here
    if PostMessageW(None, WM_NULL, WPARAM(0), LPARAM(0)).is_ok() {
        let _ = GetMessageW(&mut msg, None, 0, 0);
    }
    let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let eyes = Eyes::new(pid)?;
    let host = eyes.host.0 as isize;
    EYES.with(|e| *e.borrow_mut() = Some(eyes));
    // Asked on a thread of its own: this one must always answer messages, or whoever sends one to
    // every window waits for us.
    std::thread::Builder::new().spawn(move || {
        let _ = serve(host);
        end()
    }).map_err(|_| E_FAIL)?;
    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
        DispatchMessageW(&msg);
    }
    Ok(())
}

fn serve(host: isize) -> std::io::Result<()> {
    let mut from = std::io::stdin().lock();
    let mut to = std::fs::File::from(std::os::windows::io::AsHandle::as_handle(&std::io::stdout()).try_clone_to_owned()?);
    let mut ask = [0; Ask::BYTES];
    let mut patience = FIRST_MS;
    loop {
        from.read_exact(&mut ask)?;
        let Some(ask) = Ask::read(&ask) else { return Ok(()) };
        if let Ok(mut job) = JOB.lock() {
            job.0 = Some(ask);
        }
        // SAFETY: a message without anything in it, to our own window.
        if unsafe { SendMessageTimeoutW(HWND(host as *mut _), WM_LOOK, WPARAM(0), LPARAM(0), SMTO_NORMAL, patience, None) }.0 == 0 {
            return Ok(());
        }
        patience = STUCK_MS;
        let answer = JOB.lock().map(|mut j| std::mem::take(&mut j.1)).unwrap_or_default();
        to.write_all(&answer)?;
    }
}

fn answer(kind: u8, took: Duration, mark: u64, points: &[[u8; 4]]) -> Vec<u8> {
    let mut all = Vec::with_capacity(HEAD + points.len() * 4);
    all.extend([kind, 0, 0, 0]);
    all.extend((took.as_micros() as u32).to_le_bytes());
    all.extend(mark.to_le_bytes());
    all.extend_from_slice(points.as_flattened());
    all
}

extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg != WM_LOOK {
        // SAFETY: Windows' own answer to everything else.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    if let Some(ask) = JOB.lock().ok().and_then(|mut j| j.0.take()) {
        // SAFETY: we're on the magnifier's thread.
        let seen = EYES.with(|e| e.try_borrow_mut().ok()?.as_mut().map(|e| unsafe { e.look(&ask) }));
        if let Ok(mut job) = JOB.lock() {
            job.1 = seen.unwrap_or_else(|| answer(CANT, Duration::ZERO, 0, &[]));
        }
    }
    LRESULT(1)
}

thread_local! {
    static EYES: RefCell<Option<Eyes>> = const { RefCell::new(None) };
    /// What the magnifier's next picture is for, and what came of it.
    static WANTED: RefCell<(Option<Ask>, Option<Vec<u8>>)> = const { RefCell::new((None, None)) };
}

/// The magnifier hands its picture over instead of showing it. It isn't copied: what's wanted of
/// it is softened right here.
unsafe extern "system" fn taken(_: HWND, from: *mut core::ffi::c_void, about: MAGIMAGEHEADER, _: *mut core::ffi::c_void, _: MAGIMAGEHEADER, _: RECT, _: RECT, _: HRGN) -> BOOL {
    let (w, h, stride) = (about.width as usize, about.height as usize, about.stride as usize);
    if from.is_null() || w == 0 || h == 0 || stride < w * 4 {
        return false.into();
    }
    // SAFETY: the header says how much there is.
    let all = std::slice::from_raw_parts(from as *const u8, stride * h);
    WANTED.with(|t| {
        if let Ok(mut t) = t.try_borrow_mut() {
            if let Some(ask) = t.0.take().filter(|a| a.size() .0 <= w && a.size().1 <= h) {
                t.1 = Some(made(all, stride, &ask));
            }
        }
    });
    true.into()
}

/// The answer for what the magnifier gave. All black is WAIT: `look` knows if it may be true.
fn made(raw: &[u8], stride: usize, ask: &Ask) -> Vec<u8> {
    let start = Instant::now();
    let (w, h) = ask.size();
    let (mark, black) = mark(raw, stride, w, h);
    if mark == ask.last {
        return answer(SAME, start.elapsed(), mark, &[]);
    }
    let points = soften(raw, stride, w, h, ask.look);
    answer(if black { WAIT } else { NEW }, start.elapsed(), mark, &points)
}

/// One number for all of a picture, to know it by, never 0; and whether it's black all over.
fn mark(raw: &[u8], stride: usize, w: usize, h: usize) -> (u64, bool) {
    let (mut mark, mut light) = (h as u64, 0);
    let mut add = |v: u64| {
        mark = (mark.rotate_left(5) ^ v).wrapping_mul(0x517C_C1B7_2722_0A95);
        light |= v & 0x00FF_FFFF_00FF_FFFF;
    };
    for row in raw.chunks(stride).take(h) {
        let (pairs, last) = row[..w * 4].as_chunks::<8>();
        pairs.iter().for_each(|p| add(u64::from_le_bytes(*p)));
        last.as_chunks::<4>().0.iter().for_each(|p| add(u32::from_le_bytes(*p) as u64));
    }
    (mark | 1, light == 0)
}

/// Fold, blur and tone what the magnifier took: `w` × `h` pixels of blue, green, red and nothing,
/// a row every `stride` bytes.
pub(crate) fn soften(raw: &[u8], stride: usize, w: usize, h: usize, look: Look) -> Vec<[u8; 4]> {
    let fold = look.fold;
    let size = (w.div_ceil(fold), h.div_ceil(fold));
    let mut points = Vec::with_capacity(size.0 * size.1);
    for j in 0..size.1 {
        for i in 0..size.0 {
            let (mut sum, mut n) = ([0u32; 3], 0);
            for y in j * fold..((j + 1) * fold).min(h) {
                for px in raw[y * stride + i * fold * 4..y * stride + ((i + 1) * fold).min(w) * 4].as_chunks::<4>().0 {
                    sum = [sum[0] + px[2] as u32, sum[1] + px[1] as u32, sum[2] + px[0] as u32];
                    n += 1;
                }
            }
            let c = sum.map(|v| v as f32 / (n * 255) as f32);
            let bright = 0.21 * c[0] + 0.72 * c[1] + 0.07 * c[2];
            let hold = 1.0 / (1.0 + look.calm * bright);
            points.push(c.map(|v| ((bright + (v - bright) * look.vivid) * hold).clamp(0.0, 1.0)));
        }
    }
    let mut line = Vec::new();
    for _ in 0..if look.blur > 0 { 2 } else { 0 } {
        for j in 0..size.1 {
            spread(&mut points, j * size.0, 1, size.0, look.blur, &mut line);
        }
        for i in 0..size.0 {
            spread(&mut points, i, size.0, size.1, look.blur, &mut line);
        }
    }
    points.into_iter().map(behind::pack).collect()
}

/// Each of `n` points, `step` apart, becomes the middle of those up to `r` away; the ends go on
/// past the edge.
fn spread(points: &mut [[f32; 3]], from: usize, step: usize, n: usize, r: usize, line: &mut Vec<[f32; 3]>) {
    line.clear();
    line.extend((0..n).map(|i| points[from + i * step]));
    let get = |i: isize| line[i.clamp(0, n as isize - 1) as usize];
    let r = r as isize;
    let mut sum = [0.0f32; 3];
    for i in -r..=r {
        let p = get(i);
        sum = std::array::from_fn(|c| sum[c] + p[c]);
    }
    let each = 1.0 / (2 * r + 1) as f32;
    for i in 0..n as isize {
        points[from + i as usize * step] = sum.map(|v| (v * each).clamp(0.0, 1.0));
        let (new, old) = (get(i + r + 1), get(i - r));
        sum = std::array::from_fn(|c| sum[c] + new[c] - old[c]);
    }
}

/// What we need of magnification.dll, asked for by name: among the program's imports, it and
/// Direct3D would be loaded into every copy of us.
struct Calls {
    source: unsafe extern "system" fn(HWND, RECT) -> BOOL,
    without: unsafe extern "system" fn(HWND, u32, i32, *mut HWND) -> BOOL,
    hand_over: unsafe extern "system" fn(HWND, MagImageScalingCallback) -> BOOL,
    transform: unsafe extern "system" fn(HWND, *mut MAGTRANSFORM) -> BOOL,
}

/// # Safety
/// `F` has to be what Windows' header says of `name`.
unsafe fn named<F: Copy>(dll: HMODULE, name: windows::core::PCSTR) -> Option<F> {
    const { assert!(std::mem::size_of::<F>() == std::mem::size_of::<usize>()) };
    GetProcAddress(dll, name).map(|f| std::mem::transmute_copy(&f))
}

impl Calls {
    unsafe fn load() -> Option<Calls> {
        let dll = LoadLibraryExW(w!("magnification.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let ready: unsafe extern "system" fn() -> BOOL = named(dll, s!("MagInitialize"))?;
        let calls = Calls {
            source: named(dll, s!("MagSetWindowSource"))?,
            without: named(dll, s!("MagSetWindowFilterList"))?,
            hand_over: named(dll, s!("MagSetImageScalingCallback"))?,
            transform: named(dll, s!("MagSetWindowTransform"))?,
        };
        ready().as_bool().then_some(calls)
    }
}

/// How large a magnifier is. It does for several windows, but is black for a moment each time that
/// changes, and takes room.
struct Frame {
    size: (i32, i32),
    /// The most it was asked for since then.
    asked: ((i32, i32), Instant),
    /// The largest it has been, and since when it has been much smaller.
    most: (i32, i32),
    calm: Option<Instant>,
}

/// Would `need` do with much less than `size`?
fn much_less(need: (i32, i32), size: (i32, i32)) -> bool {
    need.0 as i64 * need.1 as i64 * 4 <= size.0 as i64 * size.1 as i64 * 3
}

fn both(a: (i32, i32), b: (i32, i32)) -> (i32, i32) {
    (a.0.max(b.0), a.1.max(b.1))
}

impl Frame {
    fn new(now: Instant) -> Frame {
        Frame { size: (0, 0), asked: ((0, 0), now), most: (0, 0), calm: None }
    }

    /// Large enough for `need` at once; smaller when it has been much too large for a while.
    fn fit(&mut self, need: (i32, i32), now: Instant) -> (i32, i32) {
        self.asked.0 = both(self.asked.0, need);
        if both(need, self.size) != self.size {
            (self.size, self.asked) = (both(need, self.size), (need, now));
        } else if now.duration_since(self.asked.1) > LINGER {
            if much_less(self.asked.0, self.size) {
                self.size = self.asked.0;
            }
            self.asked = (need, now);
        }
        if much_less(self.size, self.most) {
            self.calm.get_or_insert(now);
        } else {
            (self.most, self.calm) = (both(self.size, self.most), None);
        }
        self.size
    }

    fn worn(&self, now: Instant) -> bool {
        self.calm.is_some_and(|c| now.duration_since(c) > CALM) || now.duration_since(self.asked.1) > CALM
    }
}

/// The magnifiers, in a window that's never shown: one for windows with nothing of ours behind
/// them, and one for the others, like the notch over the top bar. Leaving out other windows than
/// the time before takes a magnifier three times as long.
struct Eyes {
    calls: Calls,
    host: HWND,
    /// Whose windows may have to be left out.
    pid: u32,
    all: [Option<Eye>; 2],
}

struct Eye {
    glass: HWND,
    frame: Frame,
    size: (i32, i32),
    /// Since when it has been that large.
    since: Instant,
    source: RECT,
    without: Vec<isize>,
    /// Those of ours that aren't.
    let_in: Vec<isize>,
}

impl Eyes {
    unsafe fn new(pid: u32) -> Result<Eyes> {
        let calls = Calls::load().ok_or(E_FAIL)?;
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class = w!("OpenNotchEye");
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: class, ..Default::default() });
        let host = CreateWindowExW(WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, w!(""), WS_POPUP, 0, 0, 0, 0, None, None, Some(instance), None)?;
        Ok(Eyes { calls, host, pid, all: [None, None] })
    }

    unsafe fn look(&mut self, ask: &Ask) -> Vec<u8> {
        let ours = windows_of(self.pid);
        let through = !let_in(&ours, ask.pane, &ask.area, &[]).is_empty();
        let eye = &mut self.all[through as usize];
        if eye.is_none() {
            *eye = Eye::new(self.host).ok();
        }
        let mut seen = eye.as_mut().and_then(|e| e.take(&self.calls, ask, &ours)).unwrap_or_else(|| answer(CANT, Duration::ZERO, 0, &[]));
        let now = Instant::now();
        seen[1] = self.all.iter().flatten().any(|e| e.frame.worn(now)) as u8;
        seen
    }
}

impl Eye {
    unsafe fn new(host: HWND) -> Result<Eye> {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let glass = CreateWindowExW(WINDOW_EX_STYLE(0), WC_MAGNIFIERW, w!(""), WS_CHILD | WS_VISIBLE, 0, 0, 0, 0, Some(host), None, Some(instance), None)?;
        Ok(Eye { glass, frame: Frame::new(Instant::now()), size: (0, 0), since: Instant::now(), source: RECT::default(), without: Vec::new(), let_in: Vec::new() })
    }

    unsafe fn scale(&self, calls: &Calls, by: f32) -> BOOL {
        (calls.transform)(self.glass, &mut MAGTRANSFORM { v: [by, 0.0, 0.0, 0.0, by, 0.0, 0.0, 0.0, 1.0] })
    }

    /// None: it can't.
    unsafe fn take(&mut self, calls: &Calls, ask: &Ask, ours: &[Ours]) -> Option<Vec<u8>> {
        let (w, h) = ask.size();
        let size = self.frame.fit((w as i32, h as i32), Instant::now());
        if size != self.size {
            // One that's handing pictures over crashes if it's resized.
            let _ = (calls.hand_over)(self.glass, None);
            let _ = SetWindowPos(self.glass, None, 0, 0, size.0, size.1, SWP_NOZORDER | SWP_NOACTIVATE);
            (self.size, self.since) = ((0, 0), Instant::now());
            if !(calls.hand_over)(self.glass, Some(taken)).as_bool() {
                return None;
            }
            self.size = size;
        }
        // Its picture is always as large as it is itself: what's wanted is the corner at the top left.
        let at = ask.area;
        let source = RECT { left: at.left, top: at.top, right: at.left + self.size.0, bottom: at.top + self.size.1 };
        self.let_in = let_in(ours, ask.pane, &at, &self.let_in);
        let mut without: Vec<isize> = ours.iter().map(|w| w.window).filter(|w| !self.let_in.contains(w)).collect();
        without.sort_unstable();
        let moved = source != self.source;
        self.source = source;
        if without != self.without {
            let mut list: Vec<HWND> = without.iter().map(|w| HWND(*w as *mut _)).collect();
            if !(calls.without)(self.glass, MW_FILTERMODE_EXCLUDE.0, list.len() as i32, list.as_mut_ptr()).as_bool() {
                return None;
            }
            self.without = without;
            // Until it has to draw another way, it may go on leaving out those from before. So: one
            // look that's off by a fiftieth of a pixel at the far side of a screen, and back. By
            // any more, the next picture could still be the one that's off.
            let _ = self.scale(calls, 1.00001);
            let _ = (calls.source)(self.glass, source);
            let _ = self.scale(calls, 1.0);
        } else if moved {
            let _ = (calls.source)(self.glass, source); // its first picture may still be of the place before
        }
        WANTED.with(|t| *t.borrow_mut() = (Some(*ask), None));
        let fine = (calls.source)(self.glass, source).as_bool();
        let mut seen = WANTED.with(|t| std::mem::take(&mut *t.borrow_mut()).1).filter(|_| fine)?;
        if seen[0] == WAIT {
            if self.since.elapsed() < DAZED {
                seen.truncate(HEAD);
            } else {
                seen[0] = NEW;
            }
        }
        Some(seen)
    }
}

/// A window of ours.
struct Ours {
    window: isize,
    at: RECT,
    shown: bool,
}

/// The windows of a program from the top down, hidden ones too: they may be about to show.
unsafe fn windows_of(pid: u32) -> Vec<Ours> {
    struct Found(Vec<Ours>, u32);
    unsafe extern "system" fn each(hwnd: HWND, to: LPARAM) -> BOOL {
        // SAFETY: the `Found` below, for as long as EnumWindows runs.
        let found = &mut *(to.0 as *mut Found);
        let (mut pid, mut at) = (0, RECT::default());
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == found.1 && GetWindowRect(hwnd, &mut at).is_ok() {
            found.0.push(Ours { window: hwnd.0 as isize, at, shown: IsWindowVisible(hwnd).as_bool() });
        }
        true.into()
    }
    let mut found = Found(Vec::new(), pid);
    let _ = EnumWindows(Some(each), LPARAM(&raw mut found as isize));
    found.0
}

/// Which of our windows, from the top down, may be in a picture of `area`: of those in it, the
/// ones further down than `pane`. The others don't matter and stay as they were `before`, so one
/// list does for the notch over the top bar and for the dock over its strip.
fn let_in(ours: &[Ours], pane: isize, area: &RECT, before: &[isize]) -> Vec<isize> {
    let below = ours.iter().position(|w| w.window == pane).map_or(ours.len(), |i| i + 1);
    let meets = |r: &RECT| r.left < area.right && r.right > area.left && r.top < area.bottom && r.bottom > area.top;
    let may = |i: usize, w: &Ours| if w.shown && meets(&w.at) { i >= below } else { before.contains(&w.window) };
    ours.iter().enumerate().filter(|(i, w)| may(*i, w)).map(|(_, w)| w.window).collect()
}

#[cfg(test)]
#[path = "tests/eye.rs"]
mod tests;
