//! A check before factorizing that the analysis will fit in memory (docs/phases/MEMORY_DESIGN.md,
//! Part C). The factor's size is known exactly once the equations are ordered; the rest is estimated
//! from the model's sizes. When the total is more than the free memory less a reserve, the analysis
//! stops with a message instead of filling the memory until the computer stops answering.
//!
//! The free memory is read from the system, or given ([`set_available`]: the command line's
//! `--memory`, and tests). [`set_force`] turns the stop off (`--force`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

use crate::Error;

const GB: f64 = 1024.0 * 1024.0 * 1024.0;
const NOT_GIVEN: u64 = u64::MAX;

static GIVEN: AtomicU64 = AtomicU64::new(NOT_GIVEN);
static FORCE: AtomicBool = AtomicBool::new(false);

static PART_STORE: AtomicU64 = AtomicU64::new(NOT_GIVEN);
static PIECE: AtomicUsize = AtomicUsize::new(0);
static SPILL_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
static PARTS_WRITTEN: AtomicU64 = AtomicU64::new(0);
static BATCH: AtomicUsize = AtomicUsize::new(0);

/// Gives how many cases are solved together (`None`: as the plan chooses). Results do not depend on it.
pub fn set_batch(cases: Option<usize>) {
    BATCH.store(cases.unwrap_or(0), Relaxed);
}

/// Values of the parts of a combination worked out at a time.
const PIECE_DEFAULT: usize = 1 << 20;

/// Gives how many bytes of the combinations' parts may be kept in memory (the rest goes to a
/// temporary file) instead of what is left of the free memory after the rest of the analysis
/// (`None`: work it out again).
pub fn set_part_store(bytes: Option<u64>) {
    // `NOT_GIVEN` is the largest value: a given allowance stops one short of it (still "everything").
    PART_STORE.store(bytes.map_or(NOT_GIVEN, |b| b.min(NOT_GIVEN - 1)), Relaxed);
}

/// Gives how many values of a combination are worked out at a time (`0`: the default, about a
/// million). Results do not depend on it.
pub fn set_fold_piece(values: usize) {
    PIECE.store(values, Relaxed);
}

pub(crate) fn fold_piece() -> usize {
    match PIECE.load(Relaxed) {
        0 => PIECE_DEFAULT,
        n => n,
    }
}

/// The folder of the temporary file of the combinations' parts (`None`: the system's temporary folder).
pub fn set_spill_dir(dir: Option<PathBuf>) {
    *SPILL_DIR.lock().unwrap_or_else(|e| e.into_inner()) = dir;
}

pub(crate) fn spill_dir() -> PathBuf {
    SPILL_DIR
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .unwrap_or_else(std::env::temp_dir)
}

pub(crate) fn count_parts_written(bytes: u64) {
    PARTS_WRITTEN.fetch_add(bytes, Relaxed);
}

/// Bytes of combinations' parts written to temporary files so far in this process.
pub fn parts_written() -> u64 {
    PARTS_WRITTEN.load(Relaxed)
}

/// Gives the free memory in bytes instead of asking the system (`None`: ask the system again).
pub fn set_available(bytes: Option<u64>) {
    GIVEN.store(bytes.map_or(NOT_GIVEN, |b| b.min(NOT_GIVEN - 1)), Relaxed);
}

/// With `true` the analysis goes on even when the estimate says it will not fit.
pub fn set_force(on: bool) {
    FORCE.store(on, Relaxed);
}

thread_local! {
    /// The free memory an analysis on this thread plans with instead of the whole (`NOT_GIVEN`: none): its
    /// share when several analyses run side by side.
    static SHARE: std::cell::Cell<u64> = const { std::cell::Cell::new(NOT_GIVEN) };
}

/// Analyses on this thread plan with `bytes` of free memory until the guard is dropped.
pub(crate) fn share_free(bytes: u64) -> Share {
    Share(SHARE.with(|s| s.replace(bytes.min(NOT_GIVEN - 1))))
}

/// Puts the earlier share back when dropped.
pub(crate) struct Share(u64);

impl Drop for Share {
    fn drop(&mut self) {
        SHARE.with(|s| s.set(self.0));
    }
}

/// The free memory of which [`usable`] gives `u` (at least): a share's free memory.
pub(crate) fn free_for_usable(u: u64) -> u64 {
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
    let share = SHARE.with(|s| s.get());
    if share != NOT_GIVEN {
        return Some(share);
    }
    match GIVEN.load(Relaxed) {
        NOT_GIVEN => system_free(),
        bytes => Some(bytes),
    }
}

/// Bytes of the combinations' parts a replay of the run (results worked out later) keeps in memory: as
/// given (`set_part_store`), else half of what may be used of the memory free now; the other half is for
/// the results on their way. The rest of the parts goes to the temporary file, as in a run.
pub(crate) fn replay_allowance() -> u64 {
    match PART_STORE.load(Relaxed) {
        NOT_GIVEN => available().map_or(u64::MAX / 4, |free| usable(free) / 2),
        bytes => bytes,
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

/// The model's sizes the estimate is made from.
#[derive(Debug, Clone)]
pub struct Sizes {
    pub equations: usize,
    pub joints: usize,
    pub frames: usize,
    pub shells: usize,
    /// Shell corners in all.
    pub corners: usize,
    /// Stations along a frame.
    pub stations: usize,
    /// Entries of the factor, and the bytes its fronts and update matrices take at most.
    pub factor_entries: usize,
    pub work: usize,
    /// Cases solved together.
    pub batch: usize,
    /// Modes asked for (0: no modal case).
    pub modes: usize,
    /// Combinations with a maximum and a minimum: the deepest nesting of such combinations (0: none),
    /// their station layouts, and the part vectors their store can hold (each load case or one-valued
    /// combination once per layout it is wanted at).
    pub levels: usize,
    pub layouts: usize,
    pub parts: usize,
    /// Entries of the stiffness matrix's lower triangle.
    pub matrix_entries: usize,
}

/// The memory an analysis still needs when its equations are ordered, by part, in bytes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Need {
    /// Held before the factor is made, for the whole run: the model, the elements' stiffness matrices
    /// and what their forces are worked out from, the stiffness matrix.
    pub base: u64,
    pub factor: u64,
    pub work: u64,
    pub cases: u64,
    pub modal: u64,
    /// Working out the combinations with a maximum and a minimum: the frame of their results, a
    /// result's maximum and minimum, the pieces being worked on.
    pub combinations: u64,
    /// Their parts' values, all kept (the store keeps in memory what [`Need::part_allowance`] allows
    /// and writes the rest to a temporary file).
    pub parts: u64,
}

impl Need {
    pub fn of(s: &Sizes) -> Need {
        // Values in one case's results: displacements, frame stations, shell corner forces.
        let values = 6 * s.joints + 9 * s.stations * s.frames + 8 * s.corners;
        // A case's loads and right-hand side; the results on their way, as structures (about ten
        // times their numbers; two at a time: one being worked out, one being handed on).
        let loaded = 8 * s.equations + 48 * s.joints + 96 * s.frames + 216 * s.shells;
        let vectors = if s.modes == 0 {
            0
        } else {
            (2 * s.modes).min(s.modes + 8)
        };
        Need {
            // Per shell element, frame element and joint: measured on two large models (about 19 kB
            // per four-corner shell); the matrix: a value and a row number per entry.
            base: (19_000 * s.shells + 2_500 * s.frames + 2_000 * s.joints + 16 * s.matrix_entries)
                as u64,
            factor: 8 * s.factor_entries as u64,
            work: s.work as u64,
            cases: (s.batch * loaded + 160 * values) as u64,
            // The iteration's blocks of vectors, and the shapes kept.
            modal: (8 * s.equations * 7 * vectors + 80 * s.modes * s.joints) as u64,
            // The frame of the results of each layout, a combination's maximum and minimum, its two
            // results handed on (each a copy of the frame), the pieces being worked on.
            combinations: if s.levels == 0 {
                0
            } else {
                ((80 * s.layouts + 16 + 160) * values + 32 * fold_piece().min(values) * s.levels)
                    as u64
            },
            parts: (8 * values * s.parts) as u64,
        }
    }

    /// Factorizing: the base, the factor being made and the fronts and update matrices.
    pub fn factorizing(&self) -> u64 {
        self.base + self.factor + self.work
    }

    /// The modal case: the base, the factor, the iteration's vectors, and the work of the count of the
    /// eigenvalues below a shift (a factorization whose factor is not kept).
    pub fn modal_phase(&self) -> u64 {
        if self.modal == 0 {
            0
        } else {
            self.base + self.factor + self.modal + self.work
        }
    }

    /// The load cases: the base, the factor, the cases loaded together and the results on their way,
    /// the combinations being worked out; the parts' values come on top ([`Need::total`]).
    pub fn cases_phase(&self) -> u64 {
        self.base + self.factor + self.cases + self.combinations
    }

    /// The most memory of a phase besides the parts' values (they are held during the cases only).
    pub fn fixed(&self) -> u64 {
        self.factorizing()
            .max(self.modal_phase())
            .max(self.cases_phase())
    }

    /// Bytes of the parts' values kept in memory: as given ([`set_part_store`]), else what may be used
    /// of the free memory less the rest of the analysis, or all when the free memory is not known.
    pub fn part_allowance(&self) -> u64 {
        self.allowance(available())
    }

    fn allowance(&self, free: Option<u64>) -> u64 {
        match PART_STORE.load(Relaxed) {
            NOT_GIVEN => free.map_or(u64::MAX, |free| {
                usable(free).saturating_sub(self.cases_phase())
            }),
            bytes => bytes,
        }
    }

    /// The memory still needed, with the parts' values that are kept in memory.
    pub fn total(&self) -> u64 {
        self.peak(self.part_allowance())
    }

    fn peak(&self, allowance: u64) -> u64 {
        self.fixed()
            .max(self.cases_phase() + self.parts.min(allowance))
    }

    /// One line for the timing report.
    pub fn describe(&self, free: Option<u64>) -> String {
        let gb = |b: u64| b as f64 / GB;
        let kept = self.parts.min(self.allowance(free));
        format!(
            "memory needed, GB: held before the factor {:.2}, factor {:.2}, factorizing work {:.2}, \
             cases {:.2}, modal {:.2}, combinations {:.2}, their parts {:.2} ({:.2} of it in memory, \
             the rest in a file)\n  by phase, GB: factorizing {:.2}, modal {:.2}, cases {:.2}; \
             {:.2} at most, {} free",
            gb(self.base),
            gb(self.factor),
            gb(self.work),
            gb(self.cases),
            gb(self.modal),
            gb(self.combinations),
            gb(self.parts),
            gb(kept),
            gb(self.factorizing()),
            gb(self.modal_phase()),
            gb(self.cases_phase() + kept),
            gb(self.peak(self.allowance(free))),
            free.map_or("unknown".to_string(), |f| format!("{:.2}", gb(f)))
        )
    }
}

/// How a run uses the memory: the threads of its factorizations, the cases solved together, and the
/// bytes of the combinations' parts kept in memory (the rest goes to a temporary file). None of them
/// changes a result.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Plan {
    pub threads: usize,
    pub batch: usize,
    pub part_allowance: u64,
}

/// The plan chosen for a run, what it needs, and what would have been fastest.
#[derive(Debug, Clone)]
pub struct Estimate {
    /// The factorization: multiplications and additions (about), and its largest front.
    pub operations: f64,
    pub largest_front: usize,
    pub plan: Plan,
    pub need: Need,
    pub fastest: Plan,
    pub free: Option<u64>,
    pub equations: usize,
}

/// Chooses the fastest plan that fits in what may be used of the free memory. First the
/// combinations' parts go to a temporary file as far as needed (the allowance is what the rest leaves),
/// then fewer cases are solved together (halved down to one; each costs another pass over the factor,
/// little next to a factorization), then the factorizations get fewer threads (halved down to one;
/// each thread keeps fronts of its own), each time with the most cases together that fit. The need of a
/// plan is its largest phase ([`Need::fixed`]): factorizing, the modal case, or the load cases. `work(t)`: the factorization's work in bytes on `t` threads;
/// `threads` and `batch`: the fastest plan's. When nothing fits, the run stops with
/// `too_big_for_memory` and the smallest plan's need, or (forced) goes on with the smallest plan.
/// When the free memory is not known, the fastest plan is taken.
pub fn plan(
    sizes: &Sizes,
    work: impl Fn(usize) -> usize,
    threads: usize,
    batch: usize,
    equations: usize,
) -> Result<Estimate, Error> {
    plan_with(sizes, work, threads, batch, equations, available())
}

/// The order's numbers for the estimate: the factorization's operations, its largest front.
pub(crate) fn with_factor(mut e: Estimate, operations: f64, largest_front: usize) -> Estimate {
    e.operations = operations;
    e.largest_front = largest_front;
    e
}

fn plan_with(
    sizes: &Sizes,
    work: impl Fn(usize) -> usize,
    threads: usize,
    batch: usize,
    equations: usize,
    free: Option<u64>,
) -> Result<Estimate, Error> {
    let threads = threads.max(1);
    let given = BATCH.load(Relaxed);
    let batch = if given > 0 { given } else { batch.max(1) };
    // Halved down to one.
    let halves = |from: usize| {
        let mut v = vec![from];
        while *v.last().expect("one") > 1 {
            v.push(v.last().expect("one") / 2);
        }
        v
    };
    let batches = if given > 0 {
        vec![batch]
    } else {
        halves(batch)
    };
    let tries: Vec<(usize, usize)> = halves(threads)
        .into_iter()
        .flat_map(|t| batches.iter().map(move |&b| (t, b)))
        .collect();
    let need_of = |&(t, b): &(usize, usize)| {
        let mut s = sizes.clone();
        s.work = work(t);
        s.batch = b;
        Need::of(&s)
    };
    let made = |(t, b): (usize, usize), need: Need| Plan {
        threads: t,
        batch: b,
        part_allowance: need.allowance(free),
    };
    let first = need_of(&tries[0]);
    let fastest = made(tries[0], first);
    let estimate = |at: (usize, usize), need: Need| Estimate {
        operations: 0.0,
        largest_front: 0,
        plan: made(at, need),
        need,
        fastest,
        free,
        equations,
    };
    let Some(free) = free else {
        return Ok(estimate(tries[0], first));
    };
    for at in &tries {
        let need = need_of(at);
        if need.fixed() <= usable(free) {
            return Ok(estimate(*at, need));
        }
    }
    let smallest = *tries.last().expect("a plan");
    let need = need_of(&smallest);
    if FORCE.load(Relaxed) {
        return Ok(estimate(smallest, need));
    }
    Err(Error::TooBigForMemory {
        needed: need.fixed() as f64 / GB,
        free: free as f64 / GB,
        factor: need.factor as f64 / GB,
        combinations: need.combinations as f64 / GB,
        equations,
    })
}

impl Estimate {
    /// The parts' bytes expected to go to the temporary file.
    pub fn parts_in_file(&self) -> u64 {
        self.need.parts.saturating_sub(self.plan.part_allowance)
    }

    /// Lines for the timing report and `osab mesh --estimate`.
    pub fn describe(&self) -> String {
        let gb = |b: u64| b as f64 / GB;
        format!(
            "  factor: {:.2} GB, about {:.3e} operations, largest front {}\n{}\n  plan: factorizations on {} thread(s), {} case(s) solved together, combination parts \
             {:.2} GB in memory and {:.2} GB in a temporary file",
            gb(self.need.factor),
            self.operations,
            self.largest_front,
            self.need.describe(self.free),
            self.plan.threads,
            self.plan.batch,
            gb(self.need.parts.min(self.plan.part_allowance)),
            gb(self.parts_in_file())
        )
    }

    /// A message for the run when the memory changed how it is made (fewer threads or cases at a time
    /// than the fastest plan, or parts in a file).
    pub fn note(&self) -> Option<String> {
        let gb = |b: u64| b as f64 / GB;
        let mut what = Vec::new();
        if self.plan.batch < self.fastest.batch {
            what.push(format!("cases solved {} at a time", self.plan.batch));
        }
        if self.plan.threads < self.fastest.threads {
            what.push(format!(
                "the stiffness factorized on {} thread(s) instead of {}",
                self.plan.threads, self.fastest.threads
            ));
        }
        if self.parts_in_file() > 0 {
            let bytes = self.parts_in_file();
            let size = if bytes >= 100 << 20 {
                format!("{:.1} GB", gb(bytes))
            } else {
                format!("{} MB", bytes.div_ceil(1 << 20))
            };
            what.push(format!(
                "about {size} of the combinations' parts kept in a temporary file"
            ));
        }
        if what.is_empty() {
            return None;
        }
        let free = self
            .free
            .map_or(String::new(), |f| format!(" ({:.1} GB free)", gb(f)));
        Some(format!(
            "Memory{free}: {}; the results are the same, the run takes longer",
            what.join("; ")
        ))
    }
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
        let _share = share_free(5 << 30);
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

    fn sizes() -> Sizes {
        Sizes {
            equations: 600_000,
            joints: 100_000,
            frames: 10_000,
            shells: 100_000,
            corners: 400_000,
            stations: 11,
            factor_entries: 600_000_000,
            work: 0,
            batch: 0,
            modes: 0,
            levels: 2,
            layouts: 1,
            parts: 85,
            matrix_entries: 7_000_000,
        }
    }

    /// Made-up work: 1 GB on one thread, 1 GB more per thread.
    fn work(t: usize) -> usize {
        t << 30
    }

    #[test]
    fn the_plan_is_the_fastest_that_fits_and_lowers_its_knobs_in_order() {
        // Little factorizing work: the load cases are the largest phase.
        let light = |t: usize| t << 27;
        let s = sizes();
        let need = |work: fn(usize) -> usize, t: usize, b: usize| {
            let mut x = s.clone();
            x.work = work(t);
            x.batch = b;
            Need::of(&x)
        };
        let run =
            |work: fn(usize) -> usize, free: u64| plan_with(&s, work, 8, 32, 600_000, Some(free));
        let free = |bytes: u64| bytes + (bytes / 9).max(1 << 30) + 1;
        // Room for everything: the fastest plan, all parts in memory, no message.
        let e = run(light, 64 << 30).unwrap();
        assert_eq!((e.plan.threads, e.plan.batch), (8, 32));
        assert_eq!(e.plan, e.fastest);
        assert_eq!(e.parts_in_file(), 0);
        assert!(e.note().is_none());
        // Room for the fastest plan's phases only: the parts go to the file first.
        let e = run(light, free(need(light, 8, 32).fixed())).unwrap();
        assert_eq!((e.plan.threads, e.plan.batch), (8, 32));
        assert!(e.parts_in_file() > 0);
        assert!(e.note().unwrap().contains("temporary file"));
        // Less: fewer cases at a time.
        let e = run(light, free(need(light, 8, 4).fixed())).unwrap();
        assert_eq!((e.plan.threads, e.plan.batch), (8, 4));
        assert!(e.note().unwrap().contains("4 at a time"));
        // Much factorizing work: fewer threads, then again the most cases at a time that fit.
        assert!(need(work, 8, 1).factorizing() > need(work, 8, 1).cases_phase());
        let target = need(work, 2, 16).fixed();
        assert!(need(work, 2, 32).fixed() > target && need(work, 4, 1).fixed() > target);
        let e = run(work, free(target)).unwrap();
        assert_eq!((e.plan.threads, e.plan.batch), (2, 16));
        assert!(e.note().unwrap().contains("on 2 thread(s) instead of 8"));
        // Less than the smallest plan needs: stopped with that plan's need.
        let smallest = need(work, 1, 1).fixed();
        match run(work, free(smallest) - (1 << 20)) {
            Err(Error::TooBigForMemory { needed, .. }) => {
                assert!((needed - smallest as f64 / GB).abs() < 1e-9)
            }
            other => panic!("{other:?}"),
        }
        // Free memory not known: the fastest plan.
        let e = plan_with(&s, work, 8, 32, 600_000, None).unwrap();
        assert_eq!((e.plan.threads, e.plan.batch), (8, 32));
    }

    #[test]
    fn the_need_is_the_largest_phase() {
        let s = Sizes {
            work: 2 << 30,
            batch: 32,
            modes: 12,
            ..sizes()
        };
        let n = Need::of(&s);
        assert_eq!(n.factor, 4_800_000_000);
        // Measured per element: 19 kB a shell, 2.5 kB a frame, 2 kB a joint, 16 bytes a matrix entry.
        assert_eq!(
            n.base,
            19_000 * 100_000 + 2_500 * 10_000 + 2_000 * 100_000 + 16 * 7_000_000
        );
        assert_eq!(n.factorizing(), n.base + n.factor + n.work);
        assert_eq!(n.modal_phase(), n.base + n.factor + n.modal + n.work);
        assert_eq!(
            n.cases_phase(),
            n.base + n.factor + n.cases + n.combinations
        );
        assert_eq!(
            n.fixed(),
            n.factorizing().max(n.modal_phase()).max(n.cases_phase())
        );
        // 85 part vectors of a result of 4.79 million values: 3.3 GB if all kept in memory.
        assert_eq!(n.parts, 8 * 4_790_000 * 85);
        // One layout's frame, the maximum and minimum, two results handed on, two levels of pieces.
        assert_eq!(
            n.combinations,
            (80 + 16 + 160) * 4_790_000 + 32 * PIECE_DEFAULT as u64 * 2
        );
        set_part_store(Some(1 << 30));
        assert_eq!(n.total(), n.fixed().max(n.cases_phase() + (1 << 30)));
        set_part_store(Some(u64::MAX));
        assert_eq!(n.total(), n.fixed().max(n.cases_phase() + n.parts));
        set_part_store(None);
        assert!(n.describe(Some(17 << 30)).contains("17.00 free"));
    }
}
