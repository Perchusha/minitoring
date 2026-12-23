//! Counts the frames of the open games from Windows' own "present" events (ETW).
//! Nothing is loaded into the game. Needs administrator rights.
use crate::util::{qpc_freq, wide};
use std::sync::{Mutex, RwLock};
use windows::core::{GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, ERROR_WMI_INSTANCE_NOT_FOUND, WIN32_ERROR};
use windows::Win32::System::Diagnostics::Etw::*;

const DXGI: GUID = GUID::from_u128(0xCA11C036_0102_4A2D_A6AD_F03CFED5D3C9);
const D3D9: GUID = GUID::from_u128(0x783ACA0A_790E_4D7F_8451_AA850511C6B9);
const DXGKRNL: GUID = GUID::from_u128(0x802EC45A_1E99_4B83_9920_87C98277BA9D);
const NAME: &str = "MinitoringFrames";
/// Vulkan and OpenGL frames are only seen by the kernel, without a swap chain to tell them apart.
pub const KERNEL: u64 = 1;

/// Made-up frames have this instead of a process: they belong to every overlay.
pub const ANY: u32 = 0;

pub struct Frame {
    pub pid: u32,
    /// Its swap chain, or `KERNEL`.
    pub source: u64,
    /// In seconds.
    pub t: f64,
}

static TARGETS: RwLock<Vec<u32>> = RwLock::new(Vec::new());
static QUEUE: Mutex<Vec<(u32, u64, i64)>> = Mutex::new(Vec::new());

/// The processes whose frames count.
pub fn set_targets(pids: &[u32]) {
    if *TARGETS.read().unwrap() != pids {
        *TARGETS.write().unwrap() = pids.to_vec();
    }
}
/// Frames since the last call.
pub fn drain(out: &mut Vec<Frame>) {
    out.clear();
    out.extend(QUEUE.lock().unwrap().drain(..).map(|(pid, source, t)| Frame { pid, source, t: t as f64 / qpc_freq() }));
}

unsafe extern "system" fn on_event(rec: *mut EVENT_RECORD) {
    let r = &*rec;
    let h = &r.EventHeader;
    if !TARGETS.read().unwrap().contains(&h.ProcessId) {
        return;
    }
    let data = std::slice::from_raw_parts(r.UserData as *const u8, r.UserDataLength as usize);
    // the swap chain comes first, as a pointer of the size the game uses
    let pointer = if h.Flags as u32 & EVENT_HEADER_FLAG_32_BIT_HEADER != 0 { 4 } else { 8 };
    let number = |b: &[u8]| b.iter().rev().fold(0u64, |n, b| n << 8 | *b as u64);
    let chain = || data.get(..pointer).map_or(2, number).max(2);
    let key = if h.ProviderId == DXGI {
        const PRESENT_TEST: u64 = 1; // only asks whether the window is visible, shows nothing
        if data.get(pointer..pointer + 4).is_some_and(|b| number(b) & PRESENT_TEST != 0) {
            return;
        }
        chain()
    } else if h.ProviderId == D3D9 {
        chain()
    } else {
        KERNEL
    };
    let mut q = QUEUE.lock().unwrap();
    if q.len() < 20_000 {
        q.push((h.ProcessId, key, h.TimeStamp));
    }
}

#[repr(C)]
struct Props {
    p: EVENT_TRACE_PROPERTIES,
    name: [u16; 64],
}
impl Props {
    fn new() -> Self {
        let mut s: Props = unsafe { std::mem::zeroed() };
        s.p.Wnode.BufferSize = size_of::<Props>() as u32;
        s.p.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
        s.p.Wnode.ClientContext = 1; // timestamps from the performance counter
        s.p.BufferSize = 16;
        s.p.MinimumBuffers = 4;
        s.p.MaximumBuffers = 32;
        s.p.FlushTimer = 1;
        s.p.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_NO_PER_PROCESSOR_BUFFERING;
        s.p.LoggerNameOffset = std::mem::offset_of!(Props, name) as u32;
        s
    }
}

pub struct Session {
    handle: CONTROLTRACE_HANDLE,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn ok(e: WIN32_ERROR) -> windows::core::Result<()> {
    if e == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(e.to_hresult().into())
    }
}

impl Session {
    pub fn start() -> windows::core::Result<Self> {
        let name = wide(NAME);
        unsafe {
            // a session left over from a crash would block the new one
            let _ = ControlTraceW(CONTROLTRACE_HANDLE::default(), PCWSTR(name.as_ptr()), &mut Props::new().p, EVENT_TRACE_CONTROL_STOP);
            let mut handle = CONTROLTRACE_HANDLE::default();
            ok(StartTraceW(&mut handle, PCWSTR(name.as_ptr()), &mut Props::new().p))?;
            let mut s = Session { handle, thread: None };
            s.enable(&DXGI, &[42, 55], u64::MAX)?;
            s.enable(&D3D9, &[1], u64::MAX)?;
            const PRESENT: u64 = 0x800_0000;
            s.enable(&DXGKRNL, &[184], PRESENT)?;
            let mut log = EVENT_TRACE_LOGFILEW { LoggerName: PWSTR(name.as_ptr() as *mut _), ..Default::default() };
            log.Anonymous1.ProcessTraceMode =
                PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
            log.Anonymous2.EventRecordCallback = Some(on_event);
            let trace = OpenTraceW(&mut log);
            if trace.Value == u64::MAX {
                return Err(windows::core::Error::from_thread());
            }
            s.thread = std::thread::Builder::new()
                .stack_size(256 * 1024)
                .spawn(move || {
                    let _ = ProcessTrace(&[trace], None, None);
                    let _ = CloseTrace(trace);
                })
                .ok();
            Ok(s)
        }
    }
    /// The filter runs inside Windows, so events we don't need are never even written.
    unsafe fn enable(&self, provider: &GUID, ids: &[u16], keywords: u64) -> windows::core::Result<()> {
        #[repr(C)]
        struct Ids {
            filter_in: u8,
            reserved: u8,
            count: u16,
            ids: [u16; 4],
        }
        let mut f = Ids { filter_in: 1, reserved: 0, count: ids.len() as u16, ids: [0; 4] };
        f.ids[..ids.len()].copy_from_slice(ids);
        let mut desc =
            EVENT_FILTER_DESCRIPTOR { Ptr: &f as *const _ as u64, Size: 4 + 2 * ids.len() as u32, Type: EVENT_FILTER_TYPE_EVENT_ID };
        let params = ENABLE_TRACE_PARAMETERS {
            Version: ENABLE_TRACE_PARAMETERS_VERSION_2,
            EnableFilterDesc: &mut desc,
            FilterDescCount: 1,
            ..Default::default()
        };
        ok(EnableTraceEx2(
            self.handle,
            provider,
            EVENT_CONTROL_CODE_ENABLE_PROVIDER.0,
            TRACE_LEVEL_INFORMATION as u8,
            keywords,
            0,
            0,
            Some(&params),
        ))
    }
    /// Hands over what is waiting in the buffer now instead of once a second.
    /// False if the session is no longer there.
    pub fn flush(&self) -> bool {
        unsafe {
            ControlTraceW(self.handle, PCWSTR::null(), &mut Props::new().p, EVENT_TRACE_CONTROL_FLUSH) != ERROR_WMI_INSTANCE_NOT_FOUND
        }
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = unsafe { ControlTraceW(self.handle, PCWSTR::null(), &mut Props::new().p, EVENT_TRACE_CONTROL_STOP) };
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
