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
    system: sysinfo::System,
    checked: Instant,
    ceiling: u64,
}

impl MemorySample {
    fn refresh(&mut self, used: u64) {
        self.system
            .refresh_memory_specifics(sysinfo::MemoryRefreshKind::nothing().with_ram());
        let available = self.system.available_memory().min(available_commit());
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
    pub fn limit_for(&self, planned_bytes: Option<u64>) -> u64 {
        planned_bytes.map_or(MAX_BYTES, |bytes| {
            MAX_BYTES.min(self.reserved.load(Relaxed).saturating_add(bytes))
        })
    }

    pub fn reserve(&mut self, bytes: u64, clip_limit: u64) -> Result<Reservation, String> {
        let used = self.reserved.load(Relaxed);
        let memory = self.memory.get_or_insert_with(|| {
            let mut memory = MemorySample {
                system: sysinfo::System::new(),
                checked: Instant::now(),
                ceiling: 0,
            };
            memory.refresh(used);
            memory
        });
        if memory.checked.elapsed() >= Duration::from_secs(1) {
            memory.refresh(used);
        }
        reserve(&self.reserved, bytes, memory.ceiling.min(clip_limit))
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
fn available_commit() -> u64 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // The status structure is initialized with the size required by the API.
    if unsafe { GlobalMemoryStatusEx(&mut status) } == 0 {
        return u64::MAX;
    }
    status.ullAvailPageFile
}

#[cfg(not(windows))]
fn available_commit() -> u64 {
    u64::MAX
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
}
