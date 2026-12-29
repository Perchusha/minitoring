//! CPU and GPU readings. Each source is opened once; one that is missing simply gives `None`.
use crate::util::{log, wide};
use minitoring_core::{
    config::Metrics,
    overlay::{Readings, Unit},
    status::{Status, Why},
};
use std::ffi::c_void;
use windows::core::{s, GUID, PCSTR, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::SystemInformation::{GetLocalTime, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::DeviceIoControl;

unsafe fn proc<T: Copy>(m: HMODULE, name: PCSTR) -> Option<T> {
    GetProcAddress(m, name).map(|f| std::mem::transmute_copy(&f))
}

// ---- CPU load ----

#[derive(Default)]
struct CpuLoad {
    idle: u64,
    total: u64,
}
impl CpuLoad {
    fn read(&mut self) -> Option<f32> {
        let (mut i, mut k, mut u) = Default::default();
        unsafe { GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u)).ok()? };
        let n = |f: FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        let (idle, total) = (n(i), n(k) + n(u)); // kernel time includes idle
        let (di, dt) = (idle - self.idle, total - self.total);
        let first = self.total == 0;
        (self.idle, self.total) = (idle, total);
        (!first && dt > 0).then_some((100.0 * (1.0 - di as f64 / dt as f64)) as f32)
    }
}

/// Load of the busiest core. A game often waits for one core while the average looks low.
#[derive(Default)]
struct Cores(Vec<(i64, i64)>); // (idle, total) of each
impl Cores {
    fn read(&mut self) -> Option<f32> {
        const TIMES: i32 = 8;
        #[repr(C)]
        #[derive(Clone, Copy, Default)]
        struct Times {
            idle: i64,
            kernel: i64, // includes idle
            user: i64,
            other: [i64; 3],
        }
        let mut t = [Times::default(); 64];
        let mut size = 0;
        if unsafe { NtQuerySystemInformation(TIMES, t.as_mut_ptr() as *mut c_void, size_of_val(&t) as u32, &mut size) } != 0 {
            return None;
        }
        let new: Vec<_> = t[..size as usize / size_of::<Times>()].iter().map(|t| (t.idle, t.kernel + t.user)).collect();
        let old = std::mem::replace(&mut self.0, new);
        if old.len() != self.0.len() {
            return None;
        }
        let load = |(a, b): (&(i64, i64), &(i64, i64))| (b.1 > a.1).then(|| 100.0 * (1.0 - (b.0 - a.0) as f32 / (b.1 - a.1) as f32));
        old.iter().zip(&self.0).filter_map(load).reduce(f32::max).map(|v| v.clamp(0.0, 100.0))
    }
}

const GB: f32 = 1073741824.0;
fn memory_in_use() -> Option<f32> {
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    unsafe { GlobalMemoryStatusEx(&mut m).ok()? };
    Some((m.ullTotalPhys - m.ullAvailPhys) as f32 / GB)
}

// ---- CPU watts: Windows' energy meter, no driver of ours needed ----

struct Energy {
    dev: HANDLE,
    channel: usize,
    count: usize,
    last: Option<(u64, u64)>,
}
impl Energy {
    fn open() -> Option<Self> {
        const CLASS: GUID = GUID::from_u128(0x45BD8344_7ED6_49CF_A440_C276C933B053);
        unsafe {
            let mut len = 0;
            if CM_Get_Device_Interface_List_SizeW(&mut len, &CLASS, PCWSTR::null(), CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
                return None;
            }
            let mut buf = vec![0u16; len as usize];
            if CM_Get_Device_Interface_ListW(&CLASS, PCWSTR::null(), &mut buf, CM_GET_DEVICE_INTERFACE_LIST_PRESENT) != CR_SUCCESS {
                return None;
            }
            buf.split(|&c| c == 0).filter(|p| !p.is_empty()).find_map(|p| {
                let path: Vec<u16> = p.iter().copied().chain([0]).collect();
                let dev = CreateFileW(
                    PCWSTR(path.as_ptr()),
                    GENERIC_READ.0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    None,
                    OPEN_EXISTING,
                    Default::default(),
                    None,
                )
                .ok()?;
                let found = Self::package_channel(dev);
                if found.is_none() {
                    let _ = CloseHandle(dev);
                }
                found.map(|(channel, count)| Energy { dev, channel, count, last: None })
            })
        }
    }
    unsafe fn ask(dev: HANDLE, code: u32, out: &mut [u8]) -> Option<usize> {
        let mut n = 0;
        DeviceIoControl(dev, code, None, 0, Some(out.as_mut_ptr() as *mut c_void), out.len() as u32, Some(&mut n), None).ok()?;
        Some(n as usize)
    }
    /// Which channel is the whole processor, and how many channels there are.
    unsafe fn package_channel(dev: HANDLE) -> Option<(usize, usize)> {
        let mut v = [0u8; 2];
        Self::ask(dev, 0x224000, &mut v)?;
        if u16::from_le_bytes(v) != 2 {
            return None;
        }
        let mut size = [0u8; 4];
        Self::ask(dev, 0x224004, &mut size)?;
        let mut m = vec![0u8; u32::from_le_bytes(size) as usize];
        Self::ask(dev, 0x224008, &mut m)?;
        let u16_at = |i: usize| m.get(i..i + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
        let count = u16_at(66)? as usize;
        let mut at = 68;
        let mut found = None;
        for i in 0..count {
            let len = u16_at(at + 4)? as usize;
            let name: Vec<u16> = m.get(at + 6..at + 6 + len)?.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
            if String::from_utf16_lossy(&name).trim_end_matches('\0').ends_with("_PKG") {
                found.get_or_insert(i);
            }
            at += 6 + len;
        }
        Some((found?, count))
    }
    fn read(&mut self) -> Option<f32> {
        let mut b = vec![0u8; self.count * 16];
        unsafe { Self::ask(self.dev, 0x22400C, &mut b)? };
        let at = |i: usize| u64::from_le_bytes(b[i..i + 8].try_into().unwrap());
        let now = (at(self.channel * 16), at(self.channel * 16 + 8));
        let last = self.last.replace(now)?;
        let (de, dt) = (now.0.checked_sub(last.0)?, now.1.checked_sub(last.1)?);
        // picowatt-hours over 100 ns ticks
        (dt > 0).then_some((de as f64 * 3600e-12 / (dt as f64 * 1e-7)) as f32).filter(|w| *w < 2000.0)
    }
}

// ---- CPU temperature: needs the PawnIO driver ----

type Execute = unsafe extern "system" fn(HANDLE, PCSTR, *const u64, usize, *mut u64, usize, *mut usize) -> i32;

struct CpuTemp {
    dev: HANDLE,
    exec: Execute,
    close: Option<unsafe extern "system" fn(HANDLE) -> i32>,
    pci: Option<HANDLE>,
    kind: Kind,
}
impl Drop for CpuTemp {
    fn drop(&mut self) {
        unsafe {
            if let Some(close) = self.close {
                close(self.dev);
            }
            if let Some(m) = self.pci {
                let _ = CloseHandle(m);
            }
        }
    }
}
enum Kind {
    Ryzen,
    Intel { max: f32 },
}
static AMD: &[u8] = include_bytes!("../../../assets/pawnio/AMDFamily17.bin");
static INTEL: &[u8] = include_bytes!("../../../assets/pawnio/IntelMSR.bin");

fn cpu_is_ryzen_or_intel() -> Option<bool> {
    use std::arch::x86_64::__cpuid;
    #[allow(unused_unsafe)]
    let (v, f) = unsafe { (__cpuid(0), __cpuid(1).eax) };
    let family = ((f >> 8) & 15) + if (f >> 8) & 15 == 15 { (f >> 20) & 255 } else { 0 };
    match v.ebx {
        0x6874_7541 if family >= 0x17 => Some(true), // "Auth"enticAMD
        0x756E_6547 => Some(false),                  // "Genu"ineIntel
        _ => None,
    }
}

const UNKNOWN_CPU: &str = "unknown processor";
const NO_PAWNIO: &str = "PawnIO is not installed";

impl CpuTemp {
    fn open() -> Result<Self, String> {
        let ryzen = cpu_is_ryzen_or_intel().ok_or(UNKNOWN_CPU)?;
        unsafe {
            let dir = minitoring_win::system::program_files().ok_or("no Program Files")?;
            let dll = wide(&dir.join("PawnIO\\PawnIOLib.dll").to_string_lossy());
            let m = LoadLibraryExW(PCWSTR(dll.as_ptr()), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|_| NO_PAWNIO)?;
            let open: unsafe extern "system" fn(*mut HANDLE) -> i32 = proc(m, s!("pawnio_open")).ok_or("pawnio_open")?;
            let load: unsafe extern "system" fn(HANDLE, *const u8, usize) -> i32 = proc(m, s!("pawnio_load")).ok_or("pawnio_load")?;
            let exec: Execute = proc(m, s!("pawnio_execute")).ok_or("pawnio_execute")?;
            let mut dev = HANDLE::default();
            let hr = open(&mut dev);
            if hr < 0 {
                return Err(format!("PawnIO open 0x{hr:08x}"));
            }
            // the agreed name every monitoring program uses to take turns on this register
            let pci = CreateMutexW(None, false, windows::core::w!("Global\\Access_PCI")).ok();
            let mut t = CpuTemp { dev, exec, close: proc(m, s!("pawnio_close")), pci, kind: Kind::Ryzen };
            let blob = if ryzen { AMD } else { INTEL };
            let hr = load(dev, blob.as_ptr(), blob.len());
            if hr < 0 {
                return Err(format!("PawnIO module 0x{hr:08x}"));
            }
            if !ryzen {
                let max = t.call(s!("ioctl_read_msr"), 0x1A2).ok_or("no TjMax")? >> 16 & 255;
                t.kind = Kind::Intel { max: max as f32 };
            }
            // the first reading may fail while another program holds the register, the next one will do
            Ok(t)
        }
    }
    unsafe fn call(&self, name: PCSTR, arg: u64) -> Option<u64> {
        let (mut out, mut n) = (0u64, 0usize);
        ((self.exec)(self.dev, name, &arg, 1, &mut out, 1, &mut n) >= 0 && n == 1).then_some(out)
    }
    fn read(&self) -> Option<f32> {
        unsafe {
            match self.kind {
                Kind::Ryzen => {
                    if let Some(m) = self.pci {
                        let w = WaitForSingleObject(m, 20);
                        if w != WAIT_OBJECT_0 && w != WAIT_ABANDONED {
                            return None;
                        }
                    }
                    let v = self.call(s!("ioctl_read_smn"), 0x59800);
                    if let Some(m) = self.pci {
                        let _ = ReleaseMutex(m);
                    }
                    let v = v? as u32;
                    let shifted = v & (1 << 19) != 0 || v >> 16 & 3 == 3;
                    Some((v >> 21) as f32 * 0.125 - if shifted { 49.0 } else { 0.0 })
                }
                Kind::Intel { max } => {
                    let v = self.call(s!("ioctl_read_msr"), 0x1B1)?;
                    Some(max - (v >> 16 & 127) as f32)
                }
            }
        }
        .filter(|t| (1.0..130.0).contains(t))
    }
}

// ---- GPU: the same source as Task Manager, works with any card and loads nothing ----

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Adapter {
    handle: u32,
    luid: [u32; 2],
    sources: u32,
    flag: i32,
}
#[repr(C)]
struct AdapterList {
    count: u32,
    list: *mut Adapter,
}
#[repr(C)]
struct AdapterQuery {
    handle: u32,
    kind: i32,
    data: *mut c_void,
    size: u32,
}
#[repr(C)]
#[derive(Default)]
struct PerfData {
    index: u32,
    clocks_and_bandwidth: [u64; 5],
    fan_rpm: u32,
    /// tenths of a percent of the card's rated power
    power: u32,
    /// tenths of a degree
    temperature: u32,
    power_state: u8,
}
#[repr(C)]
struct Statistics {
    kind: i32,
    luid: [u32; 2],
    process: *mut c_void,
    result: [u64; 97],
    /// number of the engine or memory segment that is asked about
    index: u64,
}
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtQuerySystemInformation(class: i32, data: *mut c_void, size: u32, needed: *mut u32) -> i32;
}
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn D3DKMTEnumAdapters2(l: *mut AdapterList) -> i32;
    fn D3DKMTQueryAdapterInfo(q: *const AdapterQuery) -> i32;
    fn D3DKMTQueryStatistics(s: *mut Statistics) -> i32;
    fn D3DKMTCloseAdapter(handle: *const u32) -> i32;
}

const ADAPTER: i32 = 0;
const SEGMENT: i32 = 3;
const ENGINE: i32 = 5;

struct Gpu {
    a: Adapter,
    last: Option<(u64, f64)>,
    power: Option<Power>,
    /// The segments that are the card's own memory.
    own_memory: Vec<u64>,
}
/// Where the watts come from; found out when a view first asks for them.
enum Power {
    /// NVIDIA: the share that Windows reports, times the rated power.
    ShareOf(f32),
    Amd(crate::amd::Amd),
    Missing,
}
impl Power {
    fn find(handle: u32) -> Self {
        const ADDRESS: i32 = 6;
        const DEVICE_IDS: i32 = 31;
        let vendor = unsafe { Gpu::info::<[u32; 7]>(handle, DEVICE_IDS) }.map_or(0, |d| d[1]);
        let found = match vendor {
            0x10DE => ask_rated().map(Power::ShareOf),
            0x1002 => unsafe { Gpu::info::<[u32; 3]>(handle, ADDRESS) }.and_then(|a| crate::amd::Amd::open(a[0])).map(Power::Amd),
            _ => None,
        };
        found.unwrap_or(Power::Missing)
    }
}
impl Gpu {
    unsafe fn info<T: Default>(handle: u32, kind: i32) -> Option<T> {
        let mut data = T::default();
        let q = AdapterQuery { handle, kind, data: &mut data as *mut T as *mut c_void, size: size_of::<T>() as u32 };
        (D3DKMTQueryAdapterInfo(&q) == 0).then_some(data)
    }
    fn perf(&self) -> Option<PerfData> {
        const PERF_DATA: i32 = 62;
        unsafe { Self::info(self.a.handle, PERF_DATA) }
    }
    /// Picks the card with the most memory of its own: the gaming one in a laptop with two.
    fn open() -> Option<Self> {
        const SEGMENT_SIZE: i32 = 3;
        unsafe {
            let mut all = [Adapter::default(); 16];
            let mut l = AdapterList { count: 16, list: all.as_mut_ptr() };
            if D3DKMTEnumAdapters2(&mut l) != 0 {
                return None;
            }
            let all = &all[..l.count as usize];
            let memory = |a: &Adapter| Self::info::<[u64; 3]>(a.handle, SEGMENT_SIZE).map_or(0, |m| m[0]);
            let best = all.iter().copied().max_by_key(memory)?;
            for a in all.iter().filter(|a| a.handle != best.handle) {
                D3DKMTCloseAdapter(&a.handle);
            }
            let mut g = Self { a: best, last: None, power: None, own_memory: Vec::new() };
            g.busy()?; // nothing for the software adapter of a computer without a graphics driver
            let segments = g.ask(ADAPTER, 0).map_or(0, |r| r[0] as u32 as u64);
            let shared = |r: &[u64; 97]| r[5] as u32 != 0; // the part that is ordinary system memory
            g.own_memory = (0..segments.min(32)).filter(|&i| g.ask(SEGMENT, i).is_some_and(|r| !shared(&r))).collect();
            Some(g)
        }
    }
    fn ask(&self, kind: i32, index: u64) -> Option<[u64; 97]> {
        let mut s = Statistics { kind, luid: self.a.luid, process: std::ptr::null_mut(), result: [0; 97], index };
        (unsafe { D3DKMTQueryStatistics(&mut s) } == 0).then_some(s.result)
    }
    /// How long the 3D engine has worked in total, in ticks of 100 ns.
    fn busy(&mut self) -> Option<u64> {
        self.ask(ENGINE, 0).map(|r| r[0])
    }
    /// The card's own memory in use, by all programs together.
    fn memory(&self) -> Option<f32> {
        if self.own_memory.is_empty() {
            return None;
        }
        let bytes = self.own_memory.iter().map(|&i| self.ask(SEGMENT, i).map(|r| r[2])).sum::<Option<u64>>()?;
        Some(bytes as f32 / GB)
    }
    fn clock(&self) -> Option<f32> {
        const ENGINE_PERF: i32 = 61;
        let hz = unsafe { Self::info::<[u64; 7]>(self.a.handle, ENGINE_PERF) }?[1];
        (hz > 0).then_some(hz as f32 / 1e6)
    }
    /// `load`: the one to show again if it was measured just now. Nothing at all: the card has to be opened again.
    fn read(&mut self, m: &Metrics, load: Option<f32>) -> Option<Unit> {
        let perf = if m.temp || m.power { Some(self.perf()?) } else { None };
        let mut u = Unit::default();
        if let Some(p) = &perf {
            u.temp = (m.temp && p.temperature > 0).then_some(p.temperature as f32 / 10.0);
            if m.power {
                let handle = self.a.handle;
                u.power = match self.power.get_or_insert_with(|| Power::find(handle)) {
                    Power::ShareOf(rated) => Some(*rated * p.power as f32 / 1000.0),
                    Power::Amd(a) => a.read(),
                    Power::Missing => None,
                };
            }
        }
        let busy = self.busy()?;
        if m.load && load.is_some() {
            u.load = load;
        } else if m.load {
            let t = crate::util::now();
            if let Some((b0, t0)) = self.last.replace((busy, t)) {
                u.load = Some((busy.saturating_sub(b0) as f64 / 1e7 / (t - t0).max(1e-3) * 100.0).min(100.0) as f32);
            }
        }
        Some(u)
    }
}
impl Drop for Gpu {
    fn drop(&mut self) {
        unsafe { D3DKMTCloseAdapter(&self.a.handle) };
    }
}

/// Windows gives power as a share of the card's rated power. The rated power itself is asked from
/// NVIDIA's library once, in a short-lived copy of this program: loaded here, it would take 23 MB for good.
pub const RATED_ARG: &str = "--gpu-rated-power";
fn ask_rated() -> Option<f32> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new(std::env::current_exe().ok()?).arg(RATED_ARG).creation_flags(CREATE_NO_WINDOW.0).output().ok()?;
    let w = out.status.code().filter(|c| (1000..10_000_000).contains(c)).map(|mw| mw as f32 / 1000.0);
    log(&format!("gpu rated power: {w:?} W"));
    w
}
/// The other side of `ask_rated`: milliwatts, handed back as the exit code.
pub fn rated_mw() -> Option<i32> {
    type Ask = unsafe extern "C" fn(*mut c_void, *mut u32) -> i32;
    unsafe {
        let m = LoadLibraryExW(windows::core::w!("nvml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let init: unsafe extern "C" fn() -> i32 = proc(m, s!("nvmlInit_v2"))?;
        let by_index: unsafe extern "C" fn(u32, *mut *mut c_void) -> i32 = proc(m, s!("nvmlDeviceGetHandleByIndex_v2"))?;
        let limit: Ask = proc(m, s!("nvmlDeviceGetPowerManagementDefaultLimit"))?;
        let (mut dev, mut mw) = (std::ptr::null_mut(), 0);
        (init() == 0 && by_index(0, &mut dev) == 0 && limit(dev, &mut mw) == 0).then_some(mw as i32)
    }
}

pub struct Sensors {
    load: CpuLoad,
    cores: Cores,
    energy: Option<Energy>,
    temp: Option<CpuTemp>,
    /// Why there is no processor temperature.
    temp_why: Option<Why>,
    gpu: Option<Gpu>,
    ticks: u32,
    /// The last readings and their time.
    last: (Readings, f64),
}
impl Sensors {
    pub fn open() -> Self {
        let temp = CpuTemp::open();
        let (energy, gpu) = (Energy::open(), Gpu::open());
        log(&format!(
            "cpu watts: {}, cpu temperature: {}, gpu: {}",
            energy.is_some(),
            temp.as_ref().err().map_or("yes", |e| e),
            gpu.is_some()
        ));
        let temp_why = temp.as_ref().err().map(|e| match e.as_str() {
            UNKNOWN_CPU => Why::Hardware,
            // the driver is there, but it only answers a program with the rights of an administrator
            e if e != NO_PAWNIO && !crate::task::elevated() => Why::Rights,
            _ => Why::Driver,
        });
        Self {
            load: CpuLoad::default(),
            cores: Cores::default(),
            energy,
            temp: temp.ok(),
            temp_why,
            gpu,
            ticks: 0,
            last: (Readings::default(), 0.0),
        }
    }
    /// Writes into `s` what this computer doesn't tell. The watts of the graphics card are only known
    /// once a view has asked for them; until then what was found out the last time is kept.
    pub fn describe(&self, s: &mut Status) {
        s.cpu_temp = self.temp_why;
        s.cpu_power = self.energy.is_none().then_some(Why::Hardware);
        s.gpu = self.gpu.is_none().then_some(Why::Hardware);
        match self.gpu.as_ref().and_then(|g| g.power.as_ref()) {
            Some(Power::Missing) => s.gpu_power = Some(Why::Hardware),
            Some(_) => s.gpu_power = None,
            None => {}
        }
    }
    /// Only asks for what the current view shows.
    pub fn read(&mut self, m: &Metrics) -> Readings {
        // Loads and watts are averages since the last look. Right after it, when a setting was changed,
        // there is nothing to average yet and the last ones still hold.
        let now = crate::util::now();
        let last = if now - self.last.1 < 0.25 { self.last.0 } else { Readings::default() };
        let mut r = Readings {
            cpu: Unit {
                temp: self.temp.as_ref().filter(|_| m.temp).and_then(|t| t.read()),
                load: if m.load { last.cpu.load.or_else(|| self.load.read()) } else { None },
                power: self.energy.as_mut().filter(|_| m.power).and_then(|e| last.cpu.power.or_else(|| e.read())),
            },
            core: if m.core { last.core.or_else(|| self.cores.read()) } else { None },
            ram: if m.ram { memory_in_use() } else { None },
            time: m.time.then(|| unsafe { GetLocalTime() }).map(|t| (t.wHour as u8, t.wMinute as u8)),
            ..Default::default()
        };
        self.ticks += 1;
        if self.gpu.is_none() && self.ticks.is_multiple_of(10) {
            self.gpu = Gpu::open(); // the driver was updated or restarted
        }
        if let Some(g) = &mut self.gpu {
            match g.read(m, last.gpu.load) {
                Some(u) => {
                    r.gpu = u;
                    r.vram = if m.vram { g.memory() } else { None };
                    r.clock = if m.clock { g.clock() } else { None };
                }
                None => self.gpu = None,
            }
        }
        self.last = (r, if last == Readings::default() { now } else { self.last.1 });
        r
    }
}
