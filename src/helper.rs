//! Names, programs and pictures of apps, looked up by another copy of OpenNotch that ends once it has
//! answered. Windows loads some forty libraries for them and keeps those, and what they've read, for
//! as long as the program that asked runs: 6 MB. Questions go to the copy as lines, and each answer
//! comes back in pieces, with its length before each. If no copy can be started we look ourselves.

use std::io::{BufRead, PipeReader, PipeWriter, Read, Write};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use windows::core::{HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, SetHandleInformation, HANDLE, HANDLE_FLAG_INHERIT};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::{IShellItem, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY};

use crate::apps;
use crate::audio::take_string;
use crate::pics::{Pic, Pics};

/// How the copy is started to answer.
pub(crate) const LOOK_UP: &str = "--look-up";
#[cfg(not(test))]
const HOW: &[&str] = &[LOOK_UP];
#[cfg(test)]
const HOW: &[&str] = &["helper::tests::the_copy", "--exact", "--ignored", "--nocapture"];
/// It says this once it's there; whatever comes before isn't from it.
const READY: &[u8] = b"\x01ready\x02";
/// One answer that takes longer than this never comes: the copy ends. Whole lists, and the first
/// look in Windows' index, may take long right after signing in, or on a slow PC.
const PATIENCE_S: u32 = 5;
const LISTS_S: u32 = 60;

// ---- All our copies

/// Above 0: we're quitting, or a part of us is. Nobody is asked then.
static OVER: AtomicU32 = AtomicU32::new(0);

/// Held while one is started, whatever it's for: a program started meanwhile would get its ends of
/// the pipes too, and keep them open when it has long gone. None: don't start it, we're quitting.
pub(crate) fn starting() -> Option<MutexGuard<'static, ()>> {
    static ONE: Mutex<()> = Mutex::new(());
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    (OVER.load(SeqCst) == 0).then_some(one)
}

/// What holds our copies together: they end with it, and it ends with us, however we do.
fn job() -> Option<HANDLE> {
    static JOB: OnceLock<Option<isize>> = OnceLock::new();
    let made = JOB.get_or_init(|| {
        let how = JOBOBJECT_EXTENDED_LIMIT_INFORMATION { BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION { LimitFlags: JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, ..Default::default() }, ..Default::default() };
        // SAFETY: plain calls; `how` outlives the one it's given to. It's never closed: Windows does that as we end.
        unsafe {
            let job = CreateJobObjectW(None, None).ok()?;
            SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const how).cast(), std::mem::size_of_val(&how) as u32).ok()?;
            Some(job.0 as isize)
        }
    });
    made.map(|j| HANDLE(j as *mut _))
}

/// This copy of ours is to end with us. (Not the one on guard: its work begins then.)
pub(crate) fn ends_with_us(copy: HANDLE) {
    if let Some(job) = job() {
        // SAFETY: both are open handles.
        let _ = unsafe { AssignProcessToJobObject(job, copy) };
    }
}

/// End them all now, and start no more: whoever waits for an answer doesn't get one.
pub(crate) fn end_all() {
    let half = starting(); // one that's only half started as we end would stay for good
    OVER.fetch_add(1, SeqCst);
    drop(half);
    if let Some(job) = job() {
        // SAFETY: our own job.
        let _ = unsafe { TerminateJobObject(job, 0) };
    }
}

/// What there is to know about an app.
#[derive(Clone, Default)]
pub(crate) struct Facts {
    pub(crate) name: Option<String>,
    /// The program behind its shortcut.
    pub(crate) target: Option<String>,
    /// What starts it, if it can be started.
    pub(crate) starts: String,
    pub(crate) pic: Option<Arc<Pic>>,
}

/// While a thread is waited for that may be waiting for an answer.
pub(crate) fn without<R>(wait: impl FnOnce() -> R) -> R {
    end_all();
    let done = wait();
    OVER.fetch_sub(1, SeqCst);
    done
}

/// A copy of us, started with `how`, and our ends of its input and output.
pub(crate) fn copy_of_us(how: &str) -> Option<(Process, PipeWriter, PipeReader)> {
    let _one = starting()?;
    let (stdin, to) = std::io::pipe().ok()?;
    let (from, stdout) = std::io::pipe().ok()?;
    let exe = std::env::current_exe().ok()?;
    let mut line: Vec<u16> = [34].into_iter().chain(exe.as_os_str().encode_wide()).chain([34, 32]).chain(how.encode_utf16()).chain([0]).collect();
    let [asks, answers] = [stdin.as_raw_handle(), stdout.as_raw_handle()].map(HANDLE);
    // std's Command would do, but for the busy pointer that Windows then shows.
    let how = STARTUPINFOW { cb: std::mem::size_of::<STARTUPINFOW>() as u32, dwFlags: STARTF_USESTDHANDLES | STARTF_FORCEOFFFEEDBACK, hStdInput: asks, hStdOutput: answers, ..Default::default() };
    let mut made = PROCESS_INFORMATION::default();
    // SAFETY: everything outlives the call, and the two handles it gives are ours.
    unsafe {
        SetHandleInformation(asks, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT).ok()?;
        SetHandleInformation(answers, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT).ok()?;
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, true, CREATE_NO_WINDOW, None, None, &how, &mut made).ok()?;
        let _ = CloseHandle(made.hThread);
        ends_with_us(made.hProcess);
        Some((OwnedHandle::from_raw_handle(made.hProcess.0).into(), to, from))
    }
}

// ---- Answering

/// Looks things up, in the copy or, without one, here. Needs COM on its thread.
struct Desk {
    pics: Pics,
    index: Option<crate::finder::Index>,
}

fn item(path: &str) -> Option<IShellItem> {
    // SAFETY: a plain call.
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None).ok() }
}

pub(crate) fn packed(pic: Option<&Pic>) -> Vec<u8> {
    pic.map(|p| [&p.size.to_le_bytes()[..], &p.px].concat()).unwrap_or_default()
}

pub(crate) fn unpacked(mut b: Vec<u8>) -> Option<Arc<Pic>> {
    let size = u32::from_le_bytes(b.get(..4)?.try_into().ok()?);
    b.drain(..4);
    b.shrink_to_fit();
    (size as usize * size as usize * 4 == b.len()).then(|| Arc::new(Pic::new(size, b)))
}

/// Several things as one piece: the length of each comes before it.
pub(crate) fn joined<T: AsRef<[u8]>>(parts: impl IntoIterator<Item = T>) -> Vec<u8> {
    parts.into_iter().flat_map(|p| [&(p.as_ref().len() as u32).to_le_bytes()[..], p.as_ref()].concat()).collect()
}

/// None if it's cut short.
pub(crate) fn parts(mut b: &[u8]) -> Option<Vec<&[u8]>> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let (n, rest) = b.split_first_chunk()?;
        let (part, rest) = rest.split_at_checked(u32::from_le_bytes(*n) as usize)?;
        out.push(part);
        b = rest;
    }
    Some(out)
}

impl Desk {
    fn new() -> Option<Desk> {
        // SAFETY: plain COM calls.
        Some(Desk { pics: unsafe { Pics::new() }.ok()?, index: None })
    }

    fn answer(&mut self, kind: char, about: &str) -> Vec<Vec<u8>> {
        // SAFETY: plain COM calls.
        unsafe {
            match kind {
                'A' => {
                    let path = apps::real_path(about);
                    let listed = item(&format!("shell:AppsFolder\\{about}"));
                    let name = listed.as_ref().and_then(|i| take_string(i.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?));
                    let target = path.clone().or_else(|| apps::target_of(listed.as_ref()?));
                    let starts = if listed.is_some() { format!("shell:AppsFolder\\{about}") } else { path.clone().unwrap_or_default() };
                    let pic = listed.or_else(|| item(path.as_deref()?)).and_then(|i| apps::picture(&self.pics, &i));
                    vec![name.unwrap_or_default().into(), target.unwrap_or_default().into(), starts.into(), packed(pic.as_ref())]
                }
                'P' => vec![packed(item(about).and_then(|i| apps::picture(&self.pics, &i)).as_ref())],
                'F' => {
                    let face = about.parse().ok().and_then(crate::banner::face_of);
                    vec![vec![face.as_ref().is_some_and(|f| f.1) as u8], packed(face.map(|f| f.0).as_ref())]
                }
                'N' => vec![crate::notes::tell().into()],
                'R' => {
                    if let Ok(id) = about.parse() {
                        crate::notes::take_away(id);
                    }
                    vec![Vec::new()]
                }
                // The installed apps.
                'L' => {
                    let mut found = apps::list().unwrap_or_default();
                    found.sort_by_cached_key(|(app, _)| app.name.to_lowercase());
                    vec![found.iter().map(|(a, _)| format!("{}\t{}\n", a.id, a.name)).collect::<String>().into()]
                }
                // What can be done with one: its ID and, if it's known, its program.
                'J' => about.split_once('\t').map(|(id, target)| vec![crate::jump::look(id, Some(target).filter(|t| !t.is_empty()))]).unwrap_or_default(),
                // Your files, by what's typed, and Windows' settings.
                'Q' => vec![self.index.get_or_insert_with(|| crate::finder::Index::new()).answer(about, &self.pics)],
                'S' => vec![crate::winsettings::read().unwrap_or_default().into()],
                _ => Vec::new(),
            }
        }
    }
}

/// We're the copy: answer until nobody asks any more.
pub(crate) fn serve() {
    /// Quarter seconds since the last question; 0: there's none.
    static BUSY: AtomicU32 = AtomicU32::new(0);
    static PATIENCE: AtomicU32 = AtomicU32::new(PATIENCE_S);
    std::thread::spawn(|| loop {
        std::thread::sleep(Duration::from_millis(250));
        if BUSY.load(SeqCst) > 0 && BUSY.fetch_add(1, SeqCst) > PATIENCE.load(SeqCst) * 4 {
            // SAFETY: ends us, whatever hangs.
            let _ = unsafe { TerminateProcess(GetCurrentProcess(), 1) };
        }
    });
    // SAFETY: COM for this thread, which ends with the process.
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let Some(mut desk) = Desk::new() else { return };
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(READY).and_then(|_| out.flush());
    for line in std::io::stdin().lock().lines().map_while(std::result::Result::ok) {
        let mut parts = line.splitn(3, '\t');
        let (Some(kind), Some(px), Some(about)) = (parts.next().and_then(|k| k.chars().next()), parts.next().and_then(|p| p.parse::<f32>().ok()), parts.next()) else { return };
        PATIENCE.store(if matches!(kind, 'L' | 'S' | 'Q') { LISTS_S } else { PATIENCE_S }, SeqCst);
        BUSY.store(1, SeqCst);
        apps::set_scale(px / 48.0);
        let all = joined(desk.answer(kind, about));
        BUSY.store(0, SeqCst);
        if out.write_all(&all).and_then(|_| out.flush()).is_err() {
            return; // the one who asked is gone
        }
    }
}

// ---- Asking

struct Copy {
    process: Process,
    to: PipeWriter,
    from: PipeReader,
}

pub(crate) struct Process(OwnedHandle);

impl From<OwnedHandle> for Process {
    fn from(process: OwnedHandle) -> Process {
        Process(process)
    }
}

impl Process {
    pub(crate) fn handle(&self) -> HANDLE {
        HANDLE(self.0.as_raw_handle())
    }

    pub(crate) fn kill(&mut self) -> windows::core::Result<()> {
        // SAFETY: our own handle of it.
        unsafe { TerminateProcess(self.handle(), 1) }
    }
}

impl Copy {
    fn start() -> Option<Copy> {
        let (process, to, from) = copy_of_us(&HOW.join(" "))?;
        Some(Copy { process, to, from })
    }

    /// Wait until it's there.
    fn ready(&mut self) -> Option<()> {
        let (mut last, mut one) = (Vec::new(), [0]);
        while !last.ends_with(READY) {
            self.from.read_exact(&mut one).ok()?;
            last.push(one[0]);
        }
        Some(())
    }

    fn piece(&mut self) -> Option<Vec<u8>> {
        let mut n = [0; 4];
        self.from.read_exact(&mut n).ok()?;
        let mut piece = vec![0; u32::from_le_bytes(n) as usize];
        self.from.read_exact(&mut piece).ok()?;
        Some(piece)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = self.process.kill();
        // SAFETY: our own handle of it.
        unsafe { WaitForSingleObject(self.process.handle(), 1000) };
    }
}

/// Starts the copy with the first question, and ends it when dropped: keep it for one round of
/// questions. For threads with COM, not for the notch's own: it waits for the answers.
#[derive(Default)]
pub(crate) struct Helper {
    copy: Option<Copy>,
    ready: bool,
    /// None could be started.
    alone: bool,
    here: Option<Desk>,
}

impl Helper {
    /// One that never starts a copy.
    pub(crate) fn here() -> Helper {
        Helper { alone: true, ..Default::default() }
    }

    /// Start the copy now: it takes a moment, and there will be questions.
    pub(crate) fn warm(&mut self) {
        if self.copy.is_none() && !self.alone {
            self.copy = Copy::start();
            self.alone = self.copy.is_none() && OVER.load(SeqCst) == 0;
            self.ready = false;
        }
    }

    /// Nothing at all if it doesn't answer (any more).
    pub(crate) fn ask<const N: usize>(&mut self, kind: char, about: &str) -> [Vec<u8>; N] {
        let none = || std::array::from_fn(|_| Vec::new());
        if about.contains(['\n', '\r']) {
            return none();
        }
        self.warm();
        if self.alone {
            self.here = self.here.take().or_else(Desk::new);
            return self.here.as_mut().and_then(|d| d.answer(kind, about).try_into().ok()).unwrap_or_else(none);
        }
        let Some(copy) = &mut self.copy else { return none() };
        let mut answer = || -> Option<[Vec<u8>; N]> {
            if !self.ready {
                copy.ready()?;
                self.ready = true;
            }
            copy.to.write_all(format!("{kind}\t{}\t{about}\n", apps::pic_px()).as_bytes()).ok()?;
            let mut all = none();
            for piece in &mut all {
                *piece = copy.piece()?;
            }
            Some(all)
        };
        let answer = answer();
        if answer.is_none() {
            self.copy = None; // the next question starts another
        }
        answer.unwrap_or_else(none)
    }

    /// The last question had no answer: it says nothing about what was asked.
    pub(crate) fn silent(&self) -> bool {
        !self.alone && self.copy.is_none()
    }

    /// An app, by its ID.
    pub(crate) fn app(&mut self, id: &str) -> Facts {
        let [name, target, starts, pic] = self.ask('A', id);
        let words = |b: Vec<u8>| String::from_utf8(b).unwrap_or_default();
        Facts { name: Some(words(name)).filter(|n| !n.is_empty()), target: Some(words(target)).filter(|t| !t.is_empty()), starts: words(starts), pic: unpacked(pic) }
    }

    /// The icon of a program or a file, or of anything Windows has a path for.
    pub(crate) fn picture(&mut self, path: &str) -> Option<Arc<Pic>> {
        let [pic] = self.ask('P', path);
        unpacked(pic)
    }

    /// Your notifications, without pictures.
    pub(crate) fn notes(&mut self) -> Option<crate::notes::Told> {
        let [all] = self.ask('N', "");
        crate::notes::heard(&String::from_utf8(all).ok()?)
    }

    /// Take a notification out of Windows' list.
    pub(crate) fn take_away(&mut self, id: u32) {
        let [_] = self.ask('R', &id.to_string());
    }

    /// Who a notification is from, and whether that picture is round.
    pub(crate) fn face(&mut self, id: u32) -> Option<(Arc<Pic>, bool)> {
        let [round, pic] = self.ask('F', &id.to_string());
        Some((unpacked(pic)?, round == [1]))
    }
}

#[cfg(test)]
#[path = "tests/helper.rs"]
mod tests;
