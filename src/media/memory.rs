//! Memory of a graphics card, to decide whether one more decoder fits. Every kind of card
//! says it in its own way; `None` = unknown.

use std::ffi::{CStr, CString, c_char, c_int, c_uint, c_void};
use std::path::Path;
use std::sync::OnceLock;

use crate::media::hwdecode::Api;

const MB: u64 = 1024 * 1024;
/// Left free on a card with its own memory: for the window, the export and the other programs.
const CARD_RESERVE: u64 = 512 * MB;
/// The same when the card uses the computer's memory, which everything else needs too.
const SHARED_RESERVE: u64 = 1536 * MB;
/// AMD cards built into the processor have a small part of their own, and take the rest from the
/// computer's memory: below this size theirs does not count.
const SMALLEST_OWN: u64 = 2048 * MB;

/// Memory that a card can use, in bytes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Memory {
    pub free: u64,
    pub total: u64,
    /// It is the computer's memory, not the card's own.
    pub shared: bool,
}

impl Memory {
    /// Whether `need` bytes fit, leaving some for the rest.
    pub fn has_room(self, need: u64) -> bool {
        let reserve = if self.shared { SHARED_RESERVE } else { CARD_RESERVE };
        self.free >= need.saturating_add(reserve)
    }
}

/// Memory of the card at this PCI address.
pub fn of(api: Api, card: Option<&str>) -> Option<Memory> {
    match api {
        Api::Nvidia => of_nvidia(card?),
        Api::Vaapi => card.and_then(|c| of_amd(&Path::new("/sys/bus/pci/devices").join(c))).or_else(of_computer),
    }
}

/// Memory of an AMD card (its driver writes it in these files), if it has enough of its own.
fn of_amd(device: &Path) -> Option<Memory> {
    let read = |name: &str| std::fs::read_to_string(device.join(name)).ok()?.trim().parse::<u64>().ok();
    let total = read("mem_info_vram_total")?;
    let free = total.saturating_sub(read("mem_info_vram_used")?);
    (total >= SMALLEST_OWN).then_some(Memory { free, total, shared: false })
}

fn of_computer() -> Option<Memory> {
    parse_meminfo(&std::fs::read_to_string("/proc/meminfo").ok()?)
}

fn parse_meminfo(text: &str) -> Option<Memory> {
    let read = |name: &str| {
        let line = text.lines().find_map(|l| l.strip_prefix(name))?;
        Some(line.trim().strip_suffix("kB")?.trim().parse::<u64>().ok()? * 1024)
    };
    Some(Memory { free: read("MemAvailable:")?, total: read("MemTotal:")?, shared: true })
}

/// `nvmlMemory_t`.
#[repr(C)]
#[derive(Default)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

/// The functions used of NVML, the library that comes with NVIDIA's driver. Opened while the app
/// runs, because most computers do not have it. They all return 0 when they succeed.
struct Nvml {
    handle_by_pci: HandleByPci,
    memory_info: MemoryInfo,
}

type HandleByPci = unsafe extern "C" fn(*const c_char, *mut *mut c_void) -> c_uint;
type MemoryInfo = unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> c_uint;

fn nvml() -> Option<&'static Nvml> {
    static NVML: OnceLock<Option<Nvml>> = OnceLock::new();
    NVML.get_or_init(open_nvml).as_ref()
}

fn open_nvml() -> Option<Nvml> {
    const FLAGS: c_int = libc::RTLD_NOW | libc::RTLD_LOCAL;
    // SAFETY: plain C calls with NUL-terminated names. The library is never closed, so its
    // functions stay valid; their types are those of nvml.h.
    unsafe {
        let library = libc::dlopen(c"libnvidia-ml.so.1".as_ptr(), FLAGS);
        if library.is_null() {
            return None;
        }
        let find = |name: &CStr| Some(libc::dlsym(library, name.as_ptr())).filter(|f| !f.is_null());
        let init = find(c"nvmlInit_v2")?;
        let handle_by_pci = find(c"nvmlDeviceGetHandleByPciBusId_v2")?;
        let memory_info = find(c"nvmlDeviceGetMemoryInfo")?;
        let init: unsafe extern "C" fn() -> c_uint = std::mem::transmute(init);
        if init() != 0 {
            return None;
        }
        Some(Nvml {
            handle_by_pci: std::mem::transmute::<*mut c_void, HandleByPci>(handle_by_pci),
            memory_info: std::mem::transmute::<*mut c_void, MemoryInfo>(memory_info),
        })
    }
}

fn of_nvidia(card: &str) -> Option<Memory> {
    let (nvml, card) = (nvml()?, CString::new(card).ok()?);
    let (mut handle, mut memory) = (std::ptr::null_mut(), NvmlMemory::default());
    // SAFETY: valid pointers for the whole calls; the handle is used only if it was given.
    let ok = unsafe { (nvml.handle_by_pci)(card.as_ptr(), &mut handle) == 0 && (nvml.memory_info)(handle, &mut memory) == 0 };
    ok.then_some(Memory { free: memory.free, total: memory.total, shared: false })
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn leaves_some_for_the_rest() {
        let memory = |free: u64, shared| Memory { free: free * MB, total: 4096 * MB, shared };
        assert!(memory(1000, false).has_room(450 * MB));
        assert!(!memory(900, false).has_room(450 * MB));
        // the same amount is little when it is the memory of the whole computer
        assert!(!memory(1000, true).has_room(450 * MB));
        assert!(memory(2000, true).has_room(450 * MB));
    }

    #[test]
    fn reads_the_available_memory() {
        let text = "MemTotal:       32000000 kB\nMemFree:         1000000 kB\nMemAvailable:   20000000 kB\n";
        assert_eq!(parse_meminfo(text), Some(Memory { free: 20_000_000 * 1024, total: 32_000_000 * 1024, shared: true }));
        assert_eq!(parse_meminfo("MemTotal: 1 kB\n"), None);
    }

    /// An AMD card with its own memory, and one built into the processor.
    #[test]
    fn reads_the_memory_of_amd_cards() {
        let folder = std::env::temp_dir().join(format!("gyrex-amd-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(of_amd(&folder), None, "not an AMD card");
        std::fs::write(folder.join("mem_info_vram_total"), format!("{}\n", 8192 * MB)).unwrap();
        std::fs::write(folder.join("mem_info_vram_used"), format!("{}\n", 1192 * MB)).unwrap();
        assert_eq!(of_amd(&folder), Some(Memory { free: 7000 * MB, total: 8192 * MB, shared: false }));
        std::fs::write(folder.join("mem_info_vram_total"), format!("{}\n", 512 * MB)).unwrap();
        assert_eq!(of_amd(&folder), None, "too little of its own");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
