//! The camera mirror: yourself in the notch before a call. The camera is only on while you look:
//! leaving the page, closing the card or a full-screen app ends it. Its pictures stay in memory,
//! each replaced by the next.
//!
//! The camera is read by another copy of us (`helping`), which hands its pictures over a pipe and
//! ends with the mirror: Windows' camera libraries keep some 2 MB for as long as the program runs
//! that used them once.

use super::*;
use helper::Process;
use std::io::{PipeReader, PipeWriter, Read, Write};
use std::os::windows::io::AsHandle;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use windows::core::{implement, Ref, HRESULT};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};

/// There's a new picture, or it can't be had.
pub(crate) const WM_MIRROR: u32 = WM_APP + 48;
/// Design px: as wide as the page, 16 to 9.
pub(crate) const MIRROR_H: f32 = 304.0;
const STREAM: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;

/// How the copy with the camera is started.
const CAMERA: &str = "--mirror";
/// A camera that doesn't let go in this time is left to Windows: the copy ends itself.
const STUCK: Duration = Duration::from_secs(2);
/// Why there's no picture; the last also if nobody knows.
const WHY: [&str; 3] = ["No camera found", "Windows' privacy settings don't let apps use the camera", "The camera is switched off, or another app is using it"];

/// What the thread with the camera waits for. Asked for one by one and never waited for inside
/// Windows: a camera that stops sending pictures would keep us there, and itself on.
enum News {
    /// How it went, flags, and the picture.
    Came(HRESULT, u32, Option<IMFSample>),
    End,
}
// SAFETY: Windows sends them from its own threads in the apartment ours is in, too.
unsafe impl Send for News {}

#[implement(IMFSourceReaderCallback)]
struct Told(Sender<News>);

impl IMFSourceReaderCallback_Impl for Told_Impl {
    fn OnReadSample(&self, how: HRESULT, _: u32, flags: u32, _: i64, sample: Ref<IMFSample>) -> Result<()> {
        let _ = self.0.send(News::Came(how, flags, sample.cloned()));
        Ok(())
    }

    fn OnFlush(&self, _: u32) -> Result<()> {
        Ok(())
    }

    fn OnEvent(&self, _: u32, _: Ref<IMFMediaEvent>) -> Result<()> {
        Ok(())
    }
}

#[derive(Default)]
struct Shared {
    /// Blue, green, red and nothing; rows from the top.
    px: Vec<u8>,
    size: (u32, u32),
    /// So many have come.
    count: u32,
    failed: Option<&'static str>,
    /// Closed, the copy lets go of the camera; that's to happen at once if it's `over`.
    end: Option<PipeWriter>,
    over: bool,
}

/// A picture on the drawing surface, its size, and which one it is.
type Drawn = (ID2D1Bitmap, (u32, u32), u32);

pub(crate) struct Mirror {
    shared: Arc<Mutex<Shared>>,
    /// One is on its way to be drawn already.
    told: Arc<AtomicBool>,
    drawn: RefCell<Option<Drawn>>,
}

impl Drop for Mirror {
    fn drop(&mut self) {
        if let Ok(mut s) = self.shared.lock() {
            (s.end, s.over) = (None, true);
        }
    }
}

/// How well a camera's format suits: around 960 across, wide, and fast enough.
fn suits((w, h): (u32, u32), fps: f32) -> f32 {
    let wide = w as f32 / h.max(1) as f32;
    (w as f32 / 960.0).max(0.01).ln().abs() + (wide - 16.0 / 9.0).abs() + if fps < 20.0 { 3.0 } else { 0.0 }
}

/// A picture's rows from the top, `stride` bytes apart (below zero: from the bottom).
fn upright(from: &[u8], w: usize, h: usize, stride: i32, to: &mut Vec<u8>) {
    to.clear();
    let step = stride.unsigned_abs() as usize;
    for row in 0..h {
        let at = if stride < 0 { h - 1 - row } else { row } * step;
        to.extend_from_slice(from.get(at..at + w * 4).unwrap_or(&[]));
    }
}

/// The first camera there is, switched on.
unsafe fn camera() -> Result<(IMFActivate, IMFMediaSource)> {
    let mut which = None;
    MFCreateAttributes(&mut which, 1)?;
    let which = which.ok_or(E_FAIL)?;
    which.SetGUID(&MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE, &MF_DEVSOURCE_ATTRIBUTE_SOURCE_TYPE_VIDCAP_GUID)?;
    let (mut list, mut n) = (std::ptr::null_mut(), 0);
    MFEnumDeviceSources(&which, &mut list, &mut n)?;
    // SAFETY: Windows made this list of `n`; each is taken out of it once.
    let cameras: Vec<Option<IMFActivate>> = (0..n as usize).map(|i| std::ptr::read(list.add(i))).collect();
    CoTaskMemFree(Some(list.cast()));
    let camera = cameras.into_iter().flatten().next().ok_or(ERROR_NOT_FOUND.to_hresult())?;
    let source = camera.ActivateObject()?;
    Ok((camera, source))
}

unsafe fn run(shared: &Mutex<Shared>, say: Sender<News>, news: &Receiver<News>, tell: &dyn Fn()) -> Result<()> {
    MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
    let done = camera().and_then(|(camera, source)| {
        let done = show(&source, shared, say, news, tell);
        let _ = source.Shutdown(); // its light goes out
        let _ = camera.ShutdownObject();
        done
    });
    let _ = MFShutdown();
    done
}

/// Show what `source` sees, until there's an end to it.
unsafe fn show(source: &IMFMediaSource, shared: &Mutex<Shared>, say: Sender<News>, news: &Receiver<News>, tell: &dyn Fn()) -> Result<()> {
    let mut how = None;
    MFCreateAttributes(&mut how, 2)?;
    let how = how.ok_or(E_FAIL)?;
    how.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
    let told: IMFSourceReaderCallback = Told(say).into();
    how.SetUnknown(&MF_SOURCE_READER_ASYNC_CALLBACK, &told)?;
    let reader = MFCreateSourceReaderFromMediaSource(source, &how)?;
    let pair = |t: &IMFMediaType, key| t.GetUINT64(key).map(|v| ((v >> 32) as u32, v as u32)).unwrap_or((0, 1));
    let best = (0..).map_while(|i| reader.GetNativeMediaType(STREAM, i).ok()).min_by(|a, b| {
        let score = |t: &IMFMediaType| {
            let rate = pair(t, &MF_MT_FRAME_RATE);
            suits(pair(t, &MF_MT_FRAME_SIZE), rate.0 as f32 / rate.1.max(1) as f32)
        };
        score(a).total_cmp(&score(b))
    });
    if let Some(best) = &best {
        reader.SetCurrentMediaType(STREAM, None, best)?;
    }
    let want = MFCreateMediaType()?;
    want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
    reader.SetCurrentMediaType(STREAM, None, &want)?;
    let layout = || -> Result<(u32, u32, i32)> {
        let is = reader.GetCurrentMediaType(STREAM)?;
        let (w, h) = pair(&is, &MF_MT_FRAME_SIZE);
        if w == 0 || h == 0 || w > 8192 || h > 8192 {
            return Err(E_FAIL.into());
        }
        // Not said: as Windows lays such pictures out, which is from the bottom.
        let stride = is.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32).or_else(|_| MFGetStrideForBitmapInfoHeader(MFVideoFormat_RGB32.data1, w))?;
        Ok((w, h, stride))
    };
    let (mut w, mut h, mut stride) = layout()?;
    let mut px = Vec::new();
    loop {
        reader.ReadSample(STREAM, 0, None, None, None, None)?;
        let Ok(News::Came(how, flags, sample)) = news.recv() else { return Ok(()) };
        how.ok()?;
        if flags & (MF_SOURCE_READERF_ERROR.0 | MF_SOURCE_READERF_ENDOFSTREAM.0) as u32 != 0 {
            return Err(E_FAIL.into());
        }
        if flags & MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0 as u32 != 0 {
            (w, h, stride) = layout()?;
        }
        let Some(sample) = sample else { continue };
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut from, mut len) = (std::ptr::null_mut(), 0);
        buffer.Lock(&mut from, None, Some(&mut len))?;
        // SAFETY: as long as the buffer says, until Unlock.
        upright(std::slice::from_raw_parts(from, len as usize), w as usize, h as usize, stride, &mut px);
        let _ = buffer.Unlock();
        if px.len() != (w * h * 4) as usize {
            continue;
        }
        if let Ok(mut s) = shared.lock() {
            std::mem::swap(&mut s.px, &mut px);
            (s.size, s.count) = ((w, h), s.count.wrapping_add(1));
        }
        tell();
    }
}

/// Were we started only for the camera? Then show what it sees until nobody looks any more.
pub(crate) fn helping() -> bool {
    if std::env::args().nth(1).as_deref() != Some(CAMERA) {
        return false;
    }
    // SAFETY: a thread of our own, with COM.
    let _ = look(&|shared, say, news, tell| unsafe { run(shared, say, news, tell) });
    true
}

type Run<'a> = &'a dyn Fn(&Mutex<Shared>, Sender<News>, &Receiver<News>, &dyn Fn()) -> Result<()>;

/// In the copy: each picture goes to our output, its size first, until our input is closed. A
/// width of 0 says that there's no picture, and why.
fn look(run: Run) -> std::io::Result<()> {
    let to = std::fs::File::from(std::io::stdout().as_handle().try_clone_to_owned()?);
    let put = |size: (u32, u32), px: &[u8]| (&to).write_all(&[size.0.to_le_bytes(), size.1.to_le_bytes()].concat()).and_then(|_| (&to).write_all(px));
    let (end, news) = channel();
    let said = end.clone();
    std::thread::spawn(move || {
        let _ = std::io::stdin().read_to_end(&mut Vec::new());
        let _ = end.send(News::End);
        std::thread::sleep(STUCK);
        // SAFETY: ends us, whatever hangs.
        let _ = unsafe { TerminateProcess(GetCurrentProcess(), 1) };
    });
    // SAFETY: COM for this thread, which ends with the process.
    let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
    let shared = Mutex::default();
    let tell = || {
        if let Ok(s) = shared.lock() {
            let s: &Shared = &s;
            let _ = put(s.size, &s.px); // nobody there: our input is closed as well
        }
    };
    match run(&shared, said, &news, &tell) {
        Ok(()) => Ok(()),
        Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => put((0, 0), &[]),
        Err(e) if e.code() == E_ACCESSDENIED => put((0, 1), &[]),
        Err(_) => put((0, 2), &[]),
    }
}

/// Start the copy and take its pictures in until it ends. Why it did, of WHY.
fn watch(copy: Option<(Process, PipeWriter, PipeReader)>, shared: &Mutex<Shared>, say: &dyn Fn()) -> usize {
    let Some((_copy, end, from)) = copy else { return 2 };
    if let Ok(mut s) = shared.lock() {
        if s.over { drop(end) } else { s.end = Some(end) }
    }
    receive(from, shared, say).unwrap_or(2)
}

fn receive(mut from: impl Read, shared: &Mutex<Shared>, say: &dyn Fn()) -> Option<usize> {
    let (mut size, mut px) = ([[0; 4]; 2], Vec::new());
    loop {
        from.read_exact(size.as_flattened_mut()).ok()?;
        let (w, h) = (u32::from_le_bytes(size[0]), u32::from_le_bytes(size[1]));
        if w == 0 || w > 8192 || h > 8192 {
            return Some(h as usize).filter(|h| *h < WHY.len());
        }
        px.resize((w * h * 4) as usize, 0);
        from.read_exact(&mut px).ok()?;
        if let Ok(mut s) = shared.lock() {
            std::mem::swap(&mut s.px, &mut px);
            (s.size, s.count) = ((w, h), s.count.wrapping_add(1));
        }
        say();
    }
}

impl Mirror {
    fn start(tell: HWND) -> Mirror {
        let shared = Arc::new(Mutex::new(Shared::default()));
        let told = Arc::new(AtomicBool::new(false));
        let (ours, on, tell) = (shared.clone(), told.clone(), tell.0 as isize);
        let _ = std::thread::Builder::new().name("mirror".into()).spawn(move || {
            let say = || {
                if !on.swap(true, Ordering::SeqCst) {
                    // SAFETY: a message without anything in it.
                    let _ = unsafe { PostMessageW(Some(HWND(tell as *mut _)), WM_MIRROR, WPARAM(0), LPARAM(0)) };
                }
            };
            let why = watch(helper::copy_of_us(CAMERA), &ours, &say);
            if let Ok(mut s) = ours.lock() {
                s.failed = Some(WHY[why]);
            }
            say();
        });
        Mirror { shared, told, drawn: RefCell::new(None) }
    }

    /// The drawing surface is a new one: its picture has to be made again.
    pub(crate) fn forget(&self) {
        self.drawn.replace(None);
    }
}

impl App {
    pub(crate) unsafe fn toggle_mirror(&mut self) {
        self.mirror = if self.mirror.is_some() { None } else { Some(Mirror::start(self.hwnd)) };
        self.key_at = None;
        self.fx_enter(false);
        self.set_expanded(true);
    }

    /// Every two seconds: nobody looks into it while Windows is locked.
    pub(crate) unsafe fn mirror_tick(&mut self) {
        if self.mirror.is_some() && dock::who(GetForegroundWindow()).is_some_and(|w| usage::is_lock(&w.path)) {
            self.toggle_mirror();
        }
    }

    /// A picture came: draw it, unless something is drawn all the time anyway.
    pub(crate) unsafe fn on_mirror(&mut self) {
        let Some(mirror) = &self.mirror else { return };
        mirror.told.store(false, Ordering::SeqCst);
        self.stale = true;
        if !self.animating {
            let _ = self.render();
        }
    }

    pub(crate) unsafe fn draw_mirror(&self, t: &Canvas, brush: &ID2D1Brush, alpha: f32) -> Vec<(D2D_RECT_F, Action)> {
        let Some(mirror) = &self.mirror else { return Vec::new() };
        let s = self.dpi_scale;
        let (w_box, h) = (self.w_box(), self.mirror_h());
        let ox = self.px_w as f32 / 2.0 - w_box / 2.0 * s;
        let r = rect(ox, 0.0, ox + w_box * s, h * s);
        let set = |hex: u32, a: f32| {
            self.brush.SetColor(&rgb(hex, 1.0));
            self.brush.SetOpacity(a * alpha);
        };
        let round = |r: D2D_RECT_F, by: f32| D2D1_ROUNDED_RECT { rect: r, radiusX: by * s, radiusY: by * s };
        set(0xFFFFFF, 0.06);
        t.FillRoundedRectangle(&round(r, head::TILE), brush);
        let mut failed = None;
        let mut drawn = mirror.drawn.borrow_mut();
        if let Ok(shared) = mirror.shared.lock() {
            failed = shared.failed;
            // The same surface for each picture.
            let fits = drawn.as_ref().is_some_and(|d| d.1 == shared.size);
            if shared.count > 0 && !fits {
                *drawn = gfx::picture(t.raw(), shared.px.as_ptr().cast(), shared.size.0, shared.size.1).ok().map(|b| (b, shared.size, shared.count));
            } else if let Some(d) = drawn.as_mut().filter(|d| d.2 != shared.count) {
                let _ = d.0.CopyFromMemory(None, shared.px.as_ptr().cast(), shared.size.0 * 4);
                d.2 = shared.count;
            }
        }
        if let (Some((picture, (w, tall), _)), None) = (&*drawn, failed) {
            // As in a mirror, and as much of it as fills the box.
            let (w, tall) = (*w as f32, *tall as f32);
            let k = ((r.right - r.left) / w).max((r.bottom - r.top) / tall);
            let come = self.fx_val(look::fx_id("mirror"), 1.0, 0.0).clamp(0.0, 1.0);
            let how = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
            let place = Matrix3x2 { M11: -k, M12: 0.0, M21: 0.0, M22: k, M31: (r.left + r.right + w * k) / 2.0, M32: (r.top + r.bottom - tall * k) / 2.0 };
            // (A brush of its own each time: the picture is another in the same place.)
            if let Ok(live) = t.raw().CreateBitmapBrush(picture, Some(&how), Some(&D2D1_BRUSH_PROPERTIES { opacity: alpha * come, transform: place })) {
                t.FillRoundedRectangle(&round(r, head::TILE), &live);
            }
        } else {
            set(0xFFFFFF, 0.6);
            let mid = (r.top + r.bottom) / 2.0;
            self.gfx.icon(t, Icon::Face, (r.left + r.right) / 2.0, mid - 14.0 * s, 24.0 * s, brush);
            self.gfx.text(t, failed.unwrap_or("Waking the camera"), &self.gfx.fonts.small_center, rect(r.left + 8.0 * s, mid + 6.0 * s, r.right - 8.0 * s, mid + 26.0 * s), brush);
        }
        let close = Action::Mirror;
        let c = Vector2 { X: r.right - 22.0 * s, Y: r.top + 22.0 * s };
        let outer = self.push_scale(t, self.give(&close), c.X, c.Y);
        set(0x000000, 0.5 + 0.2 * self.hot(&close));
        t.FillEllipse(&D2D1_ELLIPSE { point: c, radiusX: 14.0 * s, radiusY: 14.0 * s }, brush);
        set(0xFFFFFF, 1.0);
        self.gfx.icon(t, Icon::Close, c.X, c.Y, 11.0 * s, brush);
        t.SetTransform(&outer);
        vec![(rect(c.X - 16.0 * s, c.Y - 16.0 * s, c.X + 16.0 * s, c.Y + 16.0 * s), close)]
    }

    /// As wide as the page, 16 to 9.
    pub(crate) fn mirror_h(&self) -> f32 {
        MIRROR_H * self.w_box() / head::PAGE_W
    }
}

#[cfg(test)]
#[path = "tests/mirror.rs"]
mod tests;
