//! Free memory and numerical settings used by an analysis.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use crate::order::Method;

/// Follow the existing setter at each use, or use a choice local to one analysis.
#[derive(Debug, Clone, Copy, Default)]
pub enum Setting<T> {
    #[default]
    Live,
    Value(T),
}

impl<T: Clone> Setting<T> {
    pub(crate) fn or_else(&self, live: impl FnOnce() -> T) -> T {
        match self {
            Self::Live => live(),
            Self::Value(value) => value.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct Resources {
    /// A given byte budget, or the system query at each use.
    pub available: Setting<Option<u64>>,
    /// Worker count, including one thread per core when set to zero.
    pub threads: Setting<usize>,
    pub order: Setting<Method>,
    pub modal_locking: Setting<bool>,
    pub share: Setting<Option<Share>>,
    /// Maximum factorization threads. Zero uses the worker count.
    pub factor_cap: Setting<usize>,
}

pub(crate) const NOT_GIVEN: u64 = u64::MAX;

static GIVEN: AtomicU64 = AtomicU64::new(NOT_GIVEN);
/// Gives the free memory in bytes instead of asking the system (`None`: ask the system again).
pub fn set_available(bytes: Option<u64>) {
    GIVEN.store(bytes.map_or(NOT_GIVEN, |b| b.min(NOT_GIVEN - 1)), Relaxed);
}

/// The worker limits of a nested analysis. Unknown free memory keeps the outer budget.
#[derive(Debug, Copy, Clone)]
pub struct Share {
    pub threads: usize,
    pub free: Option<u64>,
}

#[derive(Copy, Clone, Default)]
struct Limits {
    share: Option<Share>,
    factor_cap: usize,
}

// Public numerical calls made from a legacy callback see the enclosing run's limits.
thread_local! {
    static LIMITS: std::cell::Cell<Limits> = const { std::cell::Cell::new(Limits { share: None, factor_cap: 0 }) };
}

pub(crate) struct LegacyLimits(Limits);

impl Drop for LegacyLimits {
    fn drop(&mut self) {
        LIMITS.set(self.0);
    }
}

impl Resources {
    pub(crate) fn share(&self) -> Option<Share> {
        self.share.or_else(|| LIMITS.get().share)
    }

    pub(crate) fn factor_cap(&self) -> usize {
        self.factor_cap.or_else(|| LIMITS.get().factor_cap)
    }

    pub(crate) fn expose_limits(&self) -> LegacyLimits {
        let limits = Limits {
            share: self.share(),
            factor_cap: self.factor_cap(),
        };
        LegacyLimits(LIMITS.replace(limits))
    }
}

/// The free memory of which [`usable`] gives `u` (at least): a share's free memory.
pub fn free_for_usable(u: u64) -> u64 {
    let f = (u as u128 * 10).div_ceil(9).min(NOT_GIVEN as u128 - 1) as u64;
    if f / 10 >= 1 << 30 {
        f
    } else {
        u.saturating_add(1 << 30)
    }
}

/// The free memory in bytes: this thread's share when several analyses run side by side, else as given,
/// else the system's free physical memory (not known on every system: then nothing is checked).
pub fn available() -> Option<u64> {
    Resources::default().available()
}

impl Resources {
    pub fn available(&self) -> Option<u64> {
        if let Some(free) = self.share().and_then(|s| s.free) {
            return Some(free.min(NOT_GIVEN - 1));
        }
        let given = self.available.or_else(|| match GIVEN.load(Relaxed) {
            NOT_GIVEN => None,
            bytes => Some(bytes),
        });
        match given {
            None => system_free(),
            Some(bytes) => Some(bytes.min(NOT_GIVEN - 1)),
        }
    }
}

/// What may be used of the free memory: all but a tenth of it, and at least 1 GB left.
pub fn usable(free: u64) -> u64 {
    free.saturating_sub((free / 10).max(1 << 30))
}

#[cfg(windows)]
fn system_free() -> Option<u64> {
    #[repr(C)]
    struct MemoryStatus {
        length: u32,
        memory_load: u32,
        total_physical: u64,
        available_physical: u64,
        total_page_file: u64,
        available_page_file: u64,
        total_virtual: u64,
        available_virtual: u64,
        available_extended_virtual: u64,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
    }
    let mut status = MemoryStatus {
        length: std::mem::size_of::<MemoryStatus>() as u32,
        memory_load: 0,
        total_physical: 0,
        available_physical: 0,
        total_page_file: 0,
        available_page_file: 0,
        total_virtual: 0,
        available_virtual: 0,
        available_extended_virtual: 0,
    };
    // The system fills the structure whose length is set; it reads nothing else.
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    (ok != 0).then_some(status.available_physical)
}

#[cfg(target_os = "linux")]
fn system_free() -> Option<u64> {
    let text = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = text.lines().find(|l| l.starts_with("MemAvailable:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb * 1024)
}

#[cfg(not(any(windows, target_os = "linux")))]
fn system_free() -> Option<u64> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_leaves_its_usable_part() {
        for u in [
            0u64,
            1 << 20,
            3 << 30,
            9 << 30,
            10 << 30,
            123_456_789_012,
            1 << 40,
        ] {
            let f = free_for_usable(u);
            assert!(
                usable(f) >= u && usable(f) - u < 16,
                "{u}: {f} {}",
                usable(f)
            );
        }
        // A share replaces the free memory on its thread only.
        let resources = Resources {
            share: Setting::Value(Some(Share {
                threads: 2,
                free: Some(5 << 30),
            })),
            ..Resources::default()
        };
        assert_eq!(resources.available(), Some(5 << 30));
        let _share = resources.expose_limits();
        assert_eq!(available(), Some(5 << 30));
        let other = std::thread::spawn(available).join().unwrap();
        assert_ne!(other, Some(5 << 30));
    }

    #[test]
    fn reserve_is_a_tenth_and_at_least_one_gb() {
        assert_eq!(usable(32 << 30), (32u64 << 30) - (32u64 << 30) / 10);
        assert_eq!(usable(4 << 30), 3 << 30);
        assert_eq!(usable(1 << 29), 0);
    }
}
