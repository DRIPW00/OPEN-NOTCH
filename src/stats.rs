//! CPU, RAM, GPU and SSD usage for the System page.
//!
//! A background thread samples once a second while the System page is open (`set_wanted(true)`),
//! and is gone the rest of the time: the performance counters alone take 4 MB.
//! - CPU: busy time since the last sample (GetSystemTimes).
//! - RAM: GlobalMemoryStatusEx.
//! - GPU: the "GPU Engine" performance counters (3D engine utilisation),
//!   per graphics card; we show the busiest card.
//! - SSD: free and total space on the Windows drive; and on the others, partitions and USB drives
//!   too, which are looked at less often. No network drives: one that isn't there keeps us waiting.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::{w, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, QueryDosDeviceW};
use windows::Win32::System::Diagnostics::Debug::{SetThreadErrorMode, SEM_FAILCRITICALERRORS};
use windows::Win32::System::Performance::*;
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

/// Posted to the notch window after each sample.
pub const WM_STATS_UPDATE: u32 = WM_APP + 7;

#[derive(Clone, Default)]
pub struct Stats {
    /// 0–1, None until two samples exist.
    pub cpu: Option<f32>,
    pub ram_used: u64,
    pub ram_total: u64,
    /// 0–1 for the busiest graphics card, and its name.
    pub gpu: Option<f32>,
    pub gpu_name: String,
    /// The Windows drive, and its letter.
    pub disk_free: u64,
    pub disk_total: u64,
    pub letter: char,
    /// The others, by letter.
    pub drives: Vec<Drive>,
    /// e.g. "Core i7-13650HX"
    pub cpu_name: String,
}

/// A drive or partition beside the one Windows is on.
#[derive(Clone, PartialEq, Debug)]
pub struct Drive {
    pub letter: char,
    pub name: String,
    pub free: u64,
    pub total: u64,
}

impl Drive {
    /// How full it is, 0 to 1.
    pub fn used(&self) -> f32 {
        1.0 - self.free as f32 / self.total.max(1) as f32
    }
}

/// The others are looked at every so many samples.
const DRIVES_EVERY: u32 = 10;

/// 320 GB, 1.8 TB; of little a decimal.
pub fn room(bytes: u64) -> String {
    let gb = bytes as f64 / 1024f64.powi(3);
    match gb {
        ..9.95 => format!("{gb:.1} GB"),
        ..999.5 => format!("{gb:.0} GB"),
        _ => format!("{:.1} TB", gb / 1024.0),
    }
}

/// Free and total bytes. None: nothing is in it, or it's locked.
unsafe fn space(letter: char) -> Option<(u64, u64)> {
    let (mut free, mut total) = (0u64, 0u64);
    GetDiskFreeSpaceExW(&HSTRING::from(format!("{letter}:\\")), None, Some(&mut total), Some(&mut free)).ok()?;
    (total > 0).then_some((free, total))
}

/// Every drive of this PC but `windows`.
unsafe fn others(windows: char) -> Vec<Drive> {
    const REMOVABLE: u32 = 2;
    const FIXED: u32 = 3;
    let there = GetLogicalDrives();
    ('A'..='Z').enumerate().filter(|(i, letter)| there >> i & 1 == 1 && *letter != windows).filter_map(|(_, letter)| {
        let root = HSTRING::from(format!("{letter}:\\"));
        let kind = GetDriveTypeW(&root);
        // A folder that was given a letter (subst) is on a drive that's here already.
        let mut target = [0u16; 300];
        let n = QueryDosDeviceW(&HSTRING::from(format!("{letter}:")), Some(&mut target)) as usize;
        if !matches!(kind, REMOVABLE | FIXED) || String::from_utf16_lossy(&target[..n]).starts_with("\\??\\") {
            return None;
        }
        let (free, total) = space(letter)?;
        let mut name = [0u16; 64];
        let _ = GetVolumeInformationW(&root, Some(&mut name), None, None, None, None);
        let name = String::from_utf16_lossy(name.split(|c| *c == 0).next().unwrap_or_default()).trim().to_string();
        let name = if !name.is_empty() { name } else if kind == REMOVABLE { "USB drive".into() } else { "Local disk".into() };
        Some(Drive { letter, name, free, total })
    }).collect()
}

pub struct Monitor {
    stats: Arc<Mutex<Stats>>,
    notify: isize,
    /// The thread that samples: it ends when this is dropped.
    on: Option<Sender<()>>,
}

impl Monitor {
    pub fn new(notify: HWND) -> Monitor {
        Monitor { stats: Default::default(), notify: notify.0 as isize, on: None }
    }

    pub fn get(&self) -> Stats {
        self.stats.lock().map(|s| s.clone()).unwrap_or_default()
    }

    /// Sample while the System page is showing.
    pub fn set_wanted(&mut self, wanted: bool) {
        if wanted == self.on.is_some() {
            return;
        }
        // Not the numbers of the last visit.
        if let (true, Ok(mut s)) = (wanted, self.stats.lock()) {
            (s.cpu, s.gpu) = (None, None);
        }
        self.on = wanted.then(|| {
            let (on, off) = channel();
            let (stats, notify) = (self.stats.clone(), self.notify);
            let _ = std::thread::Builder::new().name("stats".into()).spawn(move || unsafe { run(&stats, &off, notify) });
            on
        });
    }
}

fn filetime(f: FILETIME) -> u64 {
    ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64
}

unsafe fn run(stats: &Mutex<Stats>, off: &Receiver<()>, notify: isize) {
    let mut last_cpu: Option<(u64, u64)> = None; // (idle, total)
    let mut gpu: Option<Gpu> = None;
    let cpu_name = cpu_name();
    let windows = std::env::var("SystemDrive").ok().and_then(|d| d.chars().next()).unwrap_or('C').to_ascii_uppercase();
    let mut samples = 0;
    let _ = SetThreadErrorMode(SEM_FAILCRITICALERRORS, None); // no "insert a disk" for a card reader
    loop {
        // CPU
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        let mut cpu = None;
        if GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() {
            let (idle, total) = (filetime(idle), filetime(kernel) + filetime(user)); // kernel includes idle
            if let Some((last_idle, last_total)) = last_cpu {
                let (di, dt) = (idle.saturating_sub(last_idle), total.saturating_sub(last_total));
                if dt > 0 {
                    cpu = Some((1.0 - di as f32 / dt as f32).clamp(0.0, 1.0));
                }
            }
            last_cpu = Some((idle, total));
        }

        // RAM
        let mut memory = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        let _ = GlobalMemoryStatusEx(&mut memory);

        // SSD (the Windows drive)
        let (free, total) = space(windows).unwrap_or_default();

        let gpu_now = gpu.as_mut().map(|g| g.sample());

        if let Ok(mut s) = stats.lock() {
            if cpu.is_some() {
                s.cpu = cpu;
            }
            s.ram_total = memory.ullTotalPhys;
            s.ram_used = memory.ullTotalPhys.saturating_sub(memory.ullAvailPhys);
            s.disk_free = free;
            s.disk_total = total;
            s.letter = windows;
            if let Some((used, name)) = gpu_now {
                s.gpu = used;
                s.gpu_name = name.unwrap_or_default();
            }
            s.cpu_name = cpu_name.clone();
        }
        let _ = PostMessageW(Some(HWND(notify as *mut _)), WM_STATS_UPDATE, WPARAM(0), LPARAM(0));

        // The counters take a moment to open: the rest is on the page by then.
        if gpu.is_none() {
            gpu = Some(Gpu::new());
        }
        // So may a disk that's asleep.
        if samples % DRIVES_EVERY == 0 {
            let drives = others(windows);
            if let Ok(mut s) = stats.lock() {
                s.drives = drives;
            }
        }
        samples += 1;
        if off.recv_timeout(Duration::from_millis(if cpu.is_none() { 250 } else { 1000 })) != Err(RecvTimeoutError::Timeout) {
            return;
        }
    }
}

/// GPU utilisation from Windows' performance counters, plus card names from DXGI. The counters
/// are read directly: PDH, the usual way, loads the names of every counter there is and keeps
/// them for good (4 MB).
struct Gpu {
    query: HANDLE,
    /// How long each program has used each 3D engine by the last look, and when that was (100 ns).
    last: (HashMap<String, u64>, i64),
    /// (LUID text as it appears in counter names, card name)
    cards: Vec<(String, String)>,
}

impl Gpu {
    unsafe fn new() -> Gpu {
        // "Utilization Percentage", of every engine.
        #[repr(C)]
        struct Wanted {
            id: PERF_COUNTER_IDENTIFIER,
            instance: [u16; 4],
        }
        let mut query = HANDLE::default();
        if PerfOpenQueryHandle(PCWSTR::null(), &mut query) == 0 {
            if let Some(set) = counter_set("GPU Engine") {
                let size = std::mem::size_of::<Wanted>() as u32;
                let id = PERF_COUNTER_IDENTIFIER { CounterSetGuid: set, Size: size, CounterId: 2, InstanceId: u32::MAX, ..Default::default() };
                let mut wanted = Wanted { id, instance: ['*' as u16, 0, 0, 0] };
                PerfAddCounters(query, (&raw mut wanted).cast(), size);
            }
        }
        let mut gpu = Gpu { query, last: Default::default(), cards: cards() };
        gpu.last = gpu.look().unwrap_or_default(); // rates need a first sample
        gpu
    }

    unsafe fn look(&self) -> Option<(HashMap<String, u64>, i64)> {
        let mut size = 0;
        PerfQueryCounterData(self.query, None, 0, &mut size);
        // Programs come and go in between: some room for more. Whole u64s, as it has some.
        let mut block = vec![0u64; size as usize / 8 + 1024];
        let head = block.as_mut_ptr().cast::<PERF_DATA_HEADER>();
        if size == 0 || PerfQueryCounterData(self.query, Some(head), (block.len() * 8) as u32, &mut size) != 0 {
            return None;
        }
        let bytes = std::slice::from_raw_parts(block.as_ptr().cast::<u8>(), (size as usize).min(block.len() * 8));
        Some((engines(bytes)?, (*head).PerfTime100NSec))
    }

    /// (utilisation of the busiest card 0–1, its name)
    unsafe fn sample(&mut self) -> (Option<f32>, Option<String>) {
        let fallback = self.cards.first().map(|(_, n)| n.clone());
        let Some(now) = self.look() else { return (None, fallback) };
        let was = std::mem::replace(&mut self.last, now);
        let Some((luid, busiest)) = busiest(&was, &self.last) else { return (Some(0.0), fallback) };
        let name = self.cards.iter().find(|(l, _)| *l == luid).map(|(_, n)| n.clone()).or(fallback);
        (Some(busiest), name)
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: our own query, which nothing else uses.
        unsafe { PerfCloseQueryHandle(self.query) };
    }
}

/// Windows' id for a set of counters, by its English name.
unsafe fn counter_set(name: &str) -> Option<GUID> {
    let mut count = 0;
    PerfEnumerateCounterSet(PCWSTR::null(), None, &mut count);
    let mut sets = vec![GUID::default(); count as usize + 16];
    if PerfEnumerateCounterSet(PCWSTR::null(), Some(&mut sets), &mut count) != 0 {
        return None;
    }
    sets.truncate(count as usize);
    let wanted: Vec<u8> = name.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    sets.into_iter().find(|set| {
        let (mut text, mut size) = ([0u8; 1024], 0);
        PerfQueryCounterSetRegistrationInfo(PCWSTR::null(), set, PERF_REG_COUNTERSET_ENGLISH_NAME, 0, Some(&mut text), &mut size) == 0 && text.starts_with(&wanted)
    })
}

/// The 3D engines and how long each has been used, out of what Windows answers: a header, one for
/// the counter, how many there are, and for each its size and name and then its value.
fn engines(block: &[u8]) -> Option<HashMap<String, u64>> {
    let u32_at = |i: usize| block.get(i..i + 4)?.try_into().ok().map(u32::from_le_bytes);
    let mut at = std::mem::size_of::<PERF_DATA_HEADER>();
    if u32_at(at)? != 0 || u32_at(at + 4)? != PERF_MULTIPLE_INSTANCES.0 as u32 {
        return None;
    }
    at += std::mem::size_of::<PERF_COUNTER_HEADER>();
    let count = u32_at(at + 4)?;
    at += std::mem::size_of::<PERF_MULTI_INSTANCES>();
    let mut out = HashMap::new();
    for _ in 0..count {
        let size = u32_at(at)? as usize;
        let name: Vec<u16> = block.get(at + 8..at + size)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).collect();
        at += size;
        let value = block.get(at + 8..at + 16)?.try_into().ok().map(u64::from_le_bytes)?;
        at += u32_at(at + 4)?.max(8) as usize;
        let name = String::from_utf16_lossy(&name);
        if name.ends_with("engtype_3D") {
            out.insert(name, value);
        }
    }
    Some(out)
}

/// The card that worked most between two looks and how much (0–1): the sum of what its engines did
/// for each program ("…_luid_0x00000000_0x0000C2F1_phys_0_…"), like Task Manager.
fn busiest((was, then): &(HashMap<String, u64>, i64), (is, now): &(HashMap<String, u64>, i64)) -> Option<(String, f32)> {
    let mut per_card: HashMap<String, u64> = HashMap::new();
    for (name, value) in is {
        // One that wasn't there before says nothing yet.
        let Some(did) = was.get(name).and_then(|w| value.checked_sub(*w)) else { continue };
        let luid = name.split("_phys").next().and_then(|n| n.split("luid_").nth(1)).unwrap_or("").to_lowercase();
        *per_card.entry(luid).or_default() += did;
    }
    let (luid, did) = per_card.into_iter().max_by_key(|c| c.1)?;
    Some((luid, (did as f32 / (now - then).max(1) as f32).clamp(0.0, 1.0)))
}

/// Graphics cards (not Microsoft's software renderer), biggest video memory first.
unsafe fn cards() -> Vec<(String, String)> {
    let mut out: Vec<(usize, String, String)> = Vec::new();
    let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return Vec::new() };
    let mut i = 0;
    while let Ok(adapter) = factory.EnumAdapters1(i) {
        i += 1;
        let Ok(desc) = adapter.GetDesc1() else { continue };
        if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
            continue;
        }
        let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(desc.Description.len());
        let name = String::from_utf16_lossy(&desc.Description[..len]);
        let luid = format!("0x{:08x}_0x{:08x}", desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart).to_lowercase();
        out.push((desc.DedicatedVideoMemory, luid, short_gpu_name(&name)));
    }
    out.sort_by_key(|c| std::cmp::Reverse(c.0));
    out.into_iter().map(|(_, l, n)| (l, n)).collect()
}

/// The processor's name, from the registry, shortened (see `short_cpu_name`).
unsafe fn cpu_name() -> String {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let mut buffer = [0u16; 256];
    let mut size = (buffer.len() * 2) as u32;
    let found = RegGetValueW(
        HKEY_LOCAL_MACHINE,
        w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"),
        w!("ProcessorNameString"),
        RRF_RT_REG_SZ,
        None,
        Some(buffer.as_mut_ptr() as *mut _),
        Some(&mut size),
    );
    if found.is_err() {
        return String::new();
    }
    let len = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    short_cpu_name(&String::from_utf16_lossy(&buffer[..len]))
}

/// "13th Gen Intel(R) Core(TM) i7-13650HX" -> "Core i7-13650HX"
/// "AMD Ryzen 7 7840HS w/ Radeon 780M Graphics" -> "Ryzen 7 7840HS"
fn short_cpu_name(name: &str) -> String {
    let mut n = name.replace("(R)", "").replace("(TM)", "").replace("(tm)", "");
    // Drop everything before the brand line ("13th Gen Intel ", "AMD "). The earliest brand
    // wins: "Ryzen 5 5600X 6-Core Processor" also contains "Core".
    let brands = ["Core", "Ryzen", "Celeron", "Pentium", "Xeon", "Athlon", "Snapdragon", "Apple"];
    if let Some(i) = brands.iter().filter_map(|b| n.find(b)).min() {
        n = n[i..].to_string();
    }
    for cut in [" w/ ", " with ", " CPU", " @", " Processor", " Mobile", " Compute Engine"] {
        if let Some(i) = n.find(cut) {
            n.truncate(i);
        }
    }
    // "Ryzen 9 7950X 16-Core": the core count doesn't fit under the CPU ring.
    if let Some(i) = n.trim_end().rfind(' ').filter(|i| n.trim_end()[i + 1..].ends_with("-Core")) {
        n.truncate(i);
    }
    n.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// "NVIDIA GeForce RTX 4060 Laptop GPU" -> "RTX 4060 Laptop GPU"
fn short_gpu_name(name: &str) -> String {
    let mut n = name.trim().to_string();
    for prefix in ["NVIDIA GeForce ", "NVIDIA ", "AMD ", "Intel(R) "] {
        if let Some(rest) = n.strip_prefix(prefix) {
            n = rest.to_string();
            break;
        }
    }
    n.replace("(R)", "").replace("(TM)", "").trim().to_string()
}

#[cfg(test)]
#[path = "tests/stats.rs"]
mod tests;
