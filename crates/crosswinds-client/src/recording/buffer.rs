use std::{
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

const GIB: u64 = 1024 * 1024 * 1024;
pub(super) const MAX_BYTES: u64 = 16 * GIB;
const HEADROOM: u64 = GIB / 2;

#[derive(Default)]
pub(super) struct Budget {
    reserved: Arc<AtomicU64>,
    memory: Option<MemorySample>,
}

struct MemorySample {
    probe: MemoryProbe,
    checked: Instant,
    ceiling: u64,
}

impl MemorySample {
    fn refresh(&mut self, used: u64) {
        let available = self.probe.available();
        self.ceiling = memory_ceiling(used, available);
        self.checked = Instant::now();
    }
}

pub(super) struct Reservation {
    reserved: Arc<AtomicU64>,
    pub bytes: u64,
}

impl Drop for Reservation {
    fn drop(&mut self) {
        self.reserved.fetch_sub(self.bytes, Relaxed);
    }
}

impl Budget {
    pub fn reserve(&mut self, bytes: u64) -> Result<Reservation, String> {
        let used = self.reserved.load(Relaxed);
        let memory = self.memory.get_or_insert_with(|| {
            let mut memory = MemorySample {
                probe: MemoryProbe::new(),
                checked: Instant::now(),
                ceiling: 0,
            };
            memory.refresh(used);
            memory
        });
        if memory.checked.elapsed() >= Duration::from_secs(1) {
            memory.refresh(used);
        }
        reserve(&self.reserved, bytes, memory.ceiling)
    }
}

fn memory_ceiling(used: u64, available: u64) -> u64 {
    let additional = available.saturating_sub(HEADROOM);
    MAX_BYTES.min(used.saturating_add(additional - additional / 4))
}

fn reserve(reserved: &Arc<AtomicU64>, bytes: u64, limit: u64) -> Result<Reservation, String> {
    let used = reserved.load(Relaxed);
    if bytes > limit.saturating_sub(used) {
        return Err(format!(
            "recording buffer is full ({} MiB reserved, {} MiB limit)",
            used >> 20,
            limit >> 20,
        ));
    }
    // The client is the sole producer. Workers can only release reservations.
    reserved.fetch_add(bytes, Relaxed);
    Ok(Reservation {
        reserved: reserved.clone(),
        bytes,
    })
}

#[cfg(windows)]
struct MemoryProbe;

#[cfg(windows)]
impl MemoryProbe {
    fn new() -> Self {
        Self
    }

    fn available(&mut self) -> u64 {
        // MEMORYSTATUSEX from sysinfoapi.h. Query RAM and the remaining commit
        // allowance together so a large buffer cannot overwhelm the page file.
        #[repr(C)]
        #[derive(Default)]
        struct MemoryStatus {
            length: u32,
            load: u32,
            total_phys: u64,
            avail_phys: u64,
            total_page_file: u64,
            avail_page_file: u64,
            total_virtual: u64,
            avail_virtual: u64,
            avail_extended_virtual: u64,
        }

        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
        }

        let mut status = MemoryStatus {
            length: std::mem::size_of::<MemoryStatus>() as u32,
            ..Default::default()
        };
        // The initialized structure has the layout and size required by the API.
        if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
            return 0;
        }
        status.avail_phys.min(status.avail_page_file)
    }
}

#[cfg(not(windows))]
struct MemoryProbe(sysinfo::System);

#[cfg(not(windows))]
impl MemoryProbe {
    fn new() -> Self {
        Self(sysinfo::System::new())
    }

    fn available(&mut self) -> u64 {
        self.0
            .refresh_memory_specifics(sysinfo::MemoryRefreshKind::nothing().with_ram());
        self.0.available_memory()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buffer_allows_gigabytes_and_releases_capacity() {
        let used = Arc::new(AtomicU64::new(0));
        let first = reserve(&used, 8 * GIB, memory_ceiling(0, 64 * GIB)).unwrap();
        let second = reserve(&used, 8 * GIB, memory_ceiling(0, 64 * GIB)).unwrap();
        assert!(reserve(&used, 1, MAX_BYTES).is_err());
        drop(first);
        assert_eq!(used.load(Relaxed), 8 * GIB);
        assert!(reserve(&used, GIB, memory_ceiling(8 * GIB, HEADROOM)).is_err());
        drop(second);
        assert!(reserve(&used, GIB, GIB).is_ok());
        assert!(reserve(&used, GIB + 1, GIB).is_err());
    }

    #[test]
    fn concurrent_clips_share_the_actual_memory_ceiling() {
        let mut budget = Budget {
            reserved: Arc::new(AtomicU64::new(0)),
            memory: Some(MemorySample {
                probe: MemoryProbe::new(),
                checked: Instant::now() + Duration::from_secs(60),
                ceiling: 100,
            }),
        };
        let first_clip = budget.reserve(40).unwrap();
        let second_clip = budget.reserve(40).unwrap();
        let more_from_first = budget.reserve(20).unwrap();
        assert!(budget.reserve(1).is_err());
        drop(second_clip);
        assert!(budget.reserve(40).is_ok());
        drop((first_clip, more_from_first));
    }
}
