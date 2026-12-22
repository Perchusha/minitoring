//! Power of AMD cards, from the ADL library that comes with their driver. Windows itself only knows
//! a share of the rated power, and AMD has no call that tells the rated power.
use crate::util::log;
use std::ffi::c_void;
use windows::core::{s, PCWSTR};
use windows::Win32::Foundation::{FreeLibrary, HMODULE};
use windows::Win32::System::LibraryLoader::*;

type Context = *mut c_void;
type Alloc = unsafe extern "system" fn(i32) -> *mut c_void;

/// `AdapterInfo` from AMD's adl_structures.h
#[repr(C)]
#[derive(Clone)]
struct AdapterInfo {
    size: i32,
    index: i32,
    udid: [u8; 256],
    bus: i32,
    device: i32,
    function: i32,
    vendor: i32,
    name: [u8; 256],
    display: [u8; 256],
    present: i32,
    exist: i32,
    driver_path: [u8; 256],
    driver_path_ext: [u8; 256],
    pnp: [u8; 256],
    os_display: i32,
}
/// `ADLPMLogDataOutput`: 256 pairs of (supported, value)
#[repr(C)]
struct Log {
    size: i32,
    sensors: [[i32; 2]; 256],
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Source {
    /// The whole card (RX 7000 and newer).
    Board,
    /// The chip with its memory (from Vega to RX 6000).
    Chip,
    /// The older call for cards before Vega.
    Overdrive6,
}

pub struct Amd {
    lib: HMODULE,
    cx: Context,
    card: i32,
    source: Source,
    log: Option<unsafe extern "C" fn(Context, i32, *mut Log) -> i32>,
    old: Option<unsafe extern "C" fn(Context, i32, i32, *mut i32) -> i32>,
}

unsafe extern "system" fn alloc(n: i32) -> *mut c_void {
    let size = n.max(1) as usize;
    std::alloc::alloc_zeroed(std::alloc::Layout::from_size_align_unchecked(size, 16)) as *mut c_void
}

impl Amd {
    /// `bus`: the PCI bus of the card, the same number Windows gives.
    pub fn open(bus: u32) -> Option<Self> {
        Self::open_from(windows::core::w!("atiadlxx.dll"), LOAD_LIBRARY_SEARCH_SYSTEM32, bus)
    }
    fn open_from(dll: PCWSTR, flags: LOAD_LIBRARY_FLAGS, bus: u32) -> Option<Self> {
        unsafe {
            let lib = LoadLibraryExW(dll, None, flags).ok()?;
            let r = Self::connect(lib, bus);
            if r.is_none() {
                let _ = FreeLibrary(lib);
            }
            log(&format!("amd power: {:?}", r.as_ref().map(|a| a.source)));
            r
        }
    }
    unsafe fn connect(lib: HMODULE, bus: u32) -> Option<Self> {
        macro_rules! find {
            ($name:literal) => {
                GetProcAddress(lib, s!($name)).map(|f| std::mem::transmute_copy(&f))
            };
        }
        let create: unsafe extern "C" fn(Alloc, i32, *mut Context) -> i32 = find!("ADL2_Main_Control_Create")?;
        let count: unsafe extern "C" fn(Context, *mut i32) -> i32 = find!("ADL2_Adapter_NumberOfAdapters_Get")?;
        let list: unsafe extern "C" fn(Context, *mut AdapterInfo, i32) -> i32 = find!("ADL2_Adapter_AdapterInfo_Get")?;
        let mut cx = std::ptr::null_mut();
        if create(alloc, 1, &mut cx) != 0 || cx.is_null() {
            return None;
        }
        let mut a = Self {
            lib,
            cx,
            card: 0,
            source: Source::Board,
            log: find!("ADL2_New_QueryPMLogData_Get"),
            old: find!("ADL2_Overdrive6_CurrentPower_Get"),
        };
        let mut n = 0;
        let mut cards: Vec<AdapterInfo> = Vec::new();
        if count(cx, &mut n) == 0 && (1..=250).contains(&n) {
            cards.resize_with(n as usize, || std::mem::zeroed());
            if list(cx, cards.as_mut_ptr(), n * size_of::<AdapterInfo>() as i32) != 0 {
                cards.clear();
            }
        }
        // a card is listed once per display output, and not every entry answers
        for c in cards.iter().filter(|c| c.bus == bus as i32) {
            a.card = c.index;
            for source in [Source::Board, Source::Chip, Source::Overdrive6] {
                a.source = source;
                if a.read().is_some_and(|w| w > 0.0) {
                    return Some(a);
                }
            }
        }
        a.close();
        None
    }
    pub fn read(&self) -> Option<f32> {
        const CHIP: usize = 23; // ADL_PMLOG_ASIC_POWER
        const BOARD: usize = 73; // ADL_PMLOG_BOARD_POWER
        let w = unsafe {
            if self.source == Source::Overdrive6 {
                let mut v = 0;
                ((self.old?)(self.cx, self.card, 0, &mut v) == 0).then_some(v as f32 / 256.0)?
            } else {
                let mut l = Log { size: size_of::<Log>() as i32, sensors: [[0; 2]; 256] };
                if (self.log?)(self.cx, self.card, &mut l) != 0 {
                    return None;
                }
                let [supported, value] = l.sensors[if self.source == Source::Board { BOARD } else { CHIP }];
                (supported != 0).then_some(value as f32)?
            }
        };
        (0.0..2000.0).contains(&w).then_some(w)
    }
    unsafe fn close(&mut self) {
        if let Some(f) = GetProcAddress(self.lib, s!("ADL2_Main_Control_Destroy")) {
            let destroy: unsafe extern "C" fn(Context) -> i32 = std::mem::transmute(f);
            destroy(self.cx);
        }
    }
}
impl Drop for Amd {
    fn drop(&mut self) {
        unsafe {
            self.close();
            let _ = FreeLibrary(self.lib);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::offset_of;

    /// Sizes and offsets as the C++ compiler gives them for AMD's own headers.
    #[test]
    fn layout_matches_amd_headers() {
        assert_eq!(size_of::<AdapterInfo>(), 1572);
        assert_eq!(
            (
                offset_of!(AdapterInfo, index),
                offset_of!(AdapterInfo, bus),
                offset_of!(AdapterInfo, present),
                offset_of!(AdapterInfo, os_display)
            ),
            (4, 264, 792, 1568)
        );
        assert_eq!((size_of::<Log>(), offset_of!(Log, sensors)), (2052, 4));
    }
    /// The real library, if there is one, asked about a card that isn't there.
    #[test]
    fn no_card_is_not_a_problem() {
        assert!(Amd::open(250).is_none());
    }
    /// Against a stand-in for AMD's library: MINITORING_FAKE_ADL=path cargo test -p minitoring -- --ignored
    #[test]
    #[ignore]
    fn stand_in_cards() {
        let dll = crate::util::wide(&std::env::var("MINITORING_FAKE_ADL").unwrap());
        let get = |bus| Amd::open_from(PCWSTR(dll.as_ptr()), LOAD_WITH_ALTERED_SEARCH_PATH, bus).map(|a| (a.source, a.read().unwrap()));
        assert_eq!(get(3), Some((Source::Board, 304.0)));
        assert_eq!(get(5), Some((Source::Chip, 187.0)));
        assert_eq!(get(7), Some((Source::Overdrive6, 142.5)));
        assert_eq!(get(9), None, "a card without any power sensor");
        assert_eq!(get(11), None, "no such card");
    }
}
