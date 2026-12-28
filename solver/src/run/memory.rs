//! A check before factorizing that the analysis will fit in memory.
//! The factor's size is known exactly once the equations are ordered; the rest is estimated
//! from the model's sizes. When the total is more than the free memory less a reserve, the analysis
//! stops with a message instead of filling the memory until the computer stops answering.
//!
//! The free memory is read from the system, or given ([`set_available`]: the command line's
//! `--memory`, and tests). [`set_force`] turns the stop off (`--force`).

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::Mutex;

pub use crate::numerics::resources::{available, free_for_usable, set_available, usable};
use crate::numerics::resources::{Resources, Setting, NOT_GIVEN};
use crate::Error;

/// The planner and combination-store settings for one run.
#[derive(Debug, Clone, Default)]
pub struct MemoryOptions {
    pub force: Setting<bool>,
    /// Zero lets the plan choose the batch size.
    pub batch: Setting<usize>,
    /// Bytes to keep, or the allowance worked out from free memory.
    pub part_store: Setting<Option<u64>>,
    /// Zero uses the normal piece size.
    pub fold_piece: Setting<usize>,
    /// Directory of the first spill, or the system temporary directory.
    pub spill_dir: Setting<Option<PathBuf>>,
    /// Case results the caller still holds while the next are made (the command line writes and frees each
    /// case on another thread: one); none unless given.
    pub results_held: Setting<usize>,
}

impl MemoryOptions {
    fn part_store(&self) -> Option<u64> {
        self.part_store
            .or_else(|| match PART_STORE.load(Relaxed) {
                NOT_GIVEN => None,
                bytes => Some(bytes),
            })
            .map(|bytes| bytes.min(NOT_GIVEN - 1))
    }
}

const GB: f64 = 1024.0 * 1024.0 * 1024.0;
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

impl MemoryOptions {
    pub(crate) fn fold_piece(&self) -> usize {
        match self.fold_piece.or_else(|| PIECE.load(Relaxed)) {
            0 => PIECE_DEFAULT,
            n => n,
        }
    }
}

/// The folder of the temporary file of the combinations' parts (`None`: the system's temporary folder).
pub fn set_spill_dir(dir: Option<PathBuf>) {
    *SPILL_DIR.lock().unwrap_or_else(|e| e.into_inner()) = dir;
}

impl MemoryOptions {
    pub(crate) fn spill_dir(&self) -> PathBuf {
        self.spill_dir
            .or_else(|| SPILL_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone())
            .unwrap_or_else(std::env::temp_dir)
    }
}

pub(crate) fn count_parts_written(bytes: u64) {
    PARTS_WRITTEN.fetch_add(bytes, Relaxed);
}

/// Bytes of combinations' parts written to temporary files so far in this process.
pub fn parts_written() -> u64 {
    PARTS_WRITTEN.load(Relaxed)
}

/// With `true` the analysis goes on even when the estimate says it will not fit.
pub fn set_force(on: bool) {
    FORCE.store(on, Relaxed);
}

/// Bytes of the combinations' parts a replay of the run (results worked out later) keeps in memory: as
/// given (`set_part_store`), else half of what may be used of the memory free now; the other half is for
/// the results on their way. The rest of the parts goes to the temporary file, as in a run.
pub(crate) fn replay_allowance(memory: &MemoryOptions, resources: Resources) -> u64 {
    memory.part_store().unwrap_or_else(|| {
        resources
            .available()
            .map_or(u64::MAX / 4, |free| usable(free) / 2)
    })
}

/// Bytes a case's recovery holds besides its results: a block of
/// elements at a time, what is worked out for each before it is summed or kept (an element's row sizes and
/// story terms, its results before they join the case's list), at most 2 kB an element, whatever the threads.
pub(crate) const RECOVERY_WORK: usize = crate::parallel::BLOCK * 2048;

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
    /// Nonlinear static cases (0: none).
    pub nonlinear: usize,
    /// Distinct static ends retained for cases after construction stages.
    pub stage_ends: usize,
    /// Largest combined allocation of creep histories and retained step results.
    pub timed: Option<TimeStorage>,
    /// Whether the run keeps a second copy of the frames and shells for its nonlinear static cases (the
    /// first-order ones with P-Delta from loads; those with a case's own geometric stiffness).
    pub first_order: bool,
}

#[derive(Clone, Debug)]
pub struct TimeStorage {
    pub case: String,
    pub frame_events: u64,
    pub saved: u64,
    /// Bytes of the elements' copies at their present modulus, with strength gain.
    pub copies: u64,
}
impl TimeStorage {
    pub(crate) fn bytes(&self, values: u64) -> u64 {
        self.frame_events
            .saturating_mul(48)
            .saturating_add(self.saved.saturating_mul(values).saturating_mul(80))
            .saturating_add(self.copies)
    }

    /// The end of a refusal's words, when a tenth or more of what the run needs is this memory.
    fn words(&self, values: u64, needed: u64) -> String {
        let bytes = self.bytes(values);
        if bytes < needed / 10 {
            return String::new();
        }
        let (case, gb) = (&self.case, bytes as f64 / GB);
        match self.saved {
            0 => format!(
                ". Staged case {case} takes {gb:.1} GB of it for its time steps: fewer time_steps take less"
            ),
            n => format!(
                ". Staged case {case} takes {gb:.1} GB of it for {n} saved step{}: use save_stages last to \
                 keep only its end",
                if n == 1 { "" } else { "s" }
            ),
        }
    }
}
impl Sizes {
    pub(crate) fn result_values(&self) -> usize {
        6 * self.joints + 9 * self.stations * self.frames + 8 * self.corners
    }
}

/// The most expensive stretch of independent direct histories.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Histories {
    pub at_once: usize,
    pub per_case: u64,
}

impl Histories {
    pub(crate) fn bytes(self) -> u64 {
        self.per_case.saturating_mul(self.at_once as u64)
    }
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
    pub histories: Histories,
    pub modal: u64,
    /// Working out the combinations with a maximum and a minimum: the frame of their results, a
    /// result's maximum and minimum, the pieces being worked on.
    pub combinations: u64,
    /// Their parts' values, all kept (the store keeps in memory what [`Need::part_allowance`] allows
    /// and writes the rest to a temporary file).
    pub parts: u64,
    /// A nonlinear static case besides the base and its factor: a tangent's factor and the work of making
    /// it, the tangent assembled for it, the case's vectors, the frames and shells kept first order (0
    /// without such cases).
    pub nonlinear: u64,
}

impl Need {
    pub fn of(s: &Sizes) -> Need {
        Self::of_with(s, &MemoryOptions::default())
    }

    fn of_with(s: &Sizes, memory: &MemoryOptions) -> Need {
        // Values in one case's results: displacements, frame stations, shell corner forces.
        let values = s.result_values();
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
            // ... and those the caller still holds (being freed while the next is made).
            cases: (s.batch * loaded
                + 160 * values
                + 80 * values * memory.results_held.or_else(|| 0)
                + RECOVERY_WORK) as u64,
            histories: Histories::default(),
            // The iteration's blocks of vectors, and the shapes kept.
            modal: (8 * s.equations * 7 * vectors + 80 * s.modes * s.joints) as u64,
            // The frame of the results of each layout, a combination's maximum and minimum, its two
            // results handed on (each a copy of the frame), the pieces being worked on.
            combinations: if s.levels == 0 {
                0
            } else {
                ((80 * s.layouts + 16 + 160) * values
                    + 32 * memory.fold_piece().min(values) * s.levels) as u64
            },
            parts: (8 * values * s.parts) as u64,
            nonlinear: if s.nonlinear == 0 {
                0
            } else {
                let ordinary = (8 * s.factor_entries
                    + s.work
                    + 16 * s.matrix_entries
                    + 8 * 8 * 6 * s.joints
                    // One additional factor and one view per retained end. Allow for
                    // both offsets, changed elements and the loads already in place.
                    + s.stage_ends * (8 * s.factor_entries + loaded + 2 * 48 * s.joints
                        + 3_500 * s.frames + 16_000 * s.shells)
                    + if s.first_order {
                        // A frame's two 12 x 12 matrices and its block, a shell's matrices and block.
                        3_500 * s.frames + 16_000 * s.shells
                    } else {
                        0
                    }) as u64;
                ordinary.saturating_add(s.timed.as_ref().map_or(0, |t| t.bytes(values as u64)))
            },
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

    /// A nonlinear static case: the base, the base factor and the tangent's factor with its work and the
    /// tangent, one case's results on their way, the combinations being worked out (0 without such cases).
    pub fn nonlinear_phase(&self) -> u64 {
        if self.nonlinear == 0 {
            0
        } else {
            (self.base + self.factor + self.cases + self.combinations)
                .saturating_add(self.nonlinear)
        }
    }

    /// The load cases: the base, the factor, the cases loaded together and the results on their way,
    /// the combinations being worked out; the parts' values come on top ([`Need::total`]).
    pub fn cases_phase(&self) -> u64 {
        (self.base + self.factor + self.cases + self.combinations)
            .saturating_add(self.histories.bytes())
    }

    /// The most memory of a phase besides the parts' values (they are held during the cases only).
    pub fn fixed(&self) -> u64 {
        self.factorizing()
            .max(self.modal_phase())
            .max(self.cases_phase())
            .max(self.nonlinear_phase())
    }

    /// Bytes of the parts' values kept in memory: as given ([`set_part_store`]), else what may be used
    /// of the free memory less the rest of the analysis, or all when the free memory is not known.
    pub fn part_allowance(&self) -> u64 {
        self.allowance(available(), &MemoryOptions::default())
    }

    fn allowance(&self, free: Option<u64>, memory: &MemoryOptions) -> u64 {
        match memory.part_store() {
            None => free.map_or(u64::MAX, |free| {
                usable(free).saturating_sub(self.cases_phase())
            }),
            Some(bytes) => bytes,
        }
    }

    /// The memory still needed, with the parts' values that are kept in memory.
    pub fn total(&self) -> u64 {
        self.peak(self.part_allowance())
    }

    pub fn total_with(&self, memory: &MemoryOptions, resources: Resources) -> u64 {
        self.peak(self.allowance(resources.available(), memory))
    }

    fn peak(&self, allowance: u64) -> u64 {
        self.fixed()
            .max(self.cases_phase().saturating_add(self.parts.min(allowance)))
    }

    /// One line for the timing report.
    pub fn describe(&self, free: Option<u64>) -> String {
        self.describe_with(free, &MemoryOptions::default())
    }

    fn describe_with(&self, free: Option<u64>, memory: &MemoryOptions) -> String {
        let gb = |b: u64| b as f64 / GB;
        let kept = self.parts.min(self.allowance(free, memory));
        let histories = if self.histories.at_once == 0 {
            String::new()
        } else {
            format!(
                "\n  direct histories at peak: {} at once, {} bytes per case",
                self.histories.at_once, self.histories.per_case
            )
        };
        format!(
            "memory needed, GB: held before the factor {:.2}, factor {:.2}, factorizing work {:.2}, \
             cases {:.2}, modal {:.2}, combinations {:.2}, their parts {:.2} ({:.2} of it in memory, \
             the rest in a file)\n  by phase, GB: factorizing {:.2}, modal {:.2}, cases {:.2}; \
             {:.2} at most, {} free{histories}",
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
            gb(self.cases_phase().saturating_add(kept)),
            gb(self.peak(self.allowance(free, memory))),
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
    /// Preserve the serial damping budget even when the histories reduce the combination store.
    pub(crate) woodbury_limit: usize,
    pub(crate) history_limit: usize,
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
    plan_with(
        sizes,
        work,
        threads,
        batch,
        equations,
        available(),
        &MemoryOptions::default(),
        |_, _| Histories::default(),
    )
}

/// The order's numbers for the estimate: the factorization's operations, its largest front.
pub(crate) fn with_factor(mut e: Estimate, operations: f64, largest_front: usize) -> Estimate {
    e.operations = operations;
    e.largest_front = largest_front;
    e
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_with(
    sizes: &Sizes,
    work: impl Fn(usize) -> usize,
    threads: usize,
    batch: usize,
    equations: usize,
    free: Option<u64>,
    memory: &MemoryOptions,
    histories: impl Fn(usize, u64) -> Histories,
) -> Result<Estimate, Error> {
    let threads = threads.max(1);
    let given = memory.batch.or_else(|| BATCH.load(Relaxed));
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
    let damping = |need: Need| {
        let serial = Need {
            histories: Histories::default(),
            ..need
        };
        usize::try_from(serial.allowance(free, memory))
            .unwrap_or(usize::MAX)
            .max(64 << 20)
    };
    let need_of = |&(t, b): &(usize, usize)| {
        let mut s = sizes.clone();
        s.work = work(t);
        s.batch = b;
        let mut need = Need::of_with(&s, memory);
        need.histories = histories(damping(need), need.cases_phase());
        need
    };
    let made = |(t, b): (usize, usize), need: Need| Plan {
        threads: t,
        batch: b,
        part_allowance: need.allowance(free, memory),
        woodbury_limit: damping(need),
        history_limit: need.histories.at_once,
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
    if memory.force.or_else(|| FORCE.load(Relaxed)) {
        return Ok(estimate(smallest, need));
    }
    Err(Error::TooBigForMemory {
        stages: sizes.timed.as_ref().map_or_else(String::new, |t| {
            t.words(sizes.result_values() as u64, need.fixed())
        }),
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
        self.describe_with(&MemoryOptions::default())
    }

    pub fn describe_with(&self, memory: &MemoryOptions) -> String {
        let gb = |b: u64| b as f64 / GB;
        format!(
            "  factor: {:.2} GB, about {:.3e} operations, largest front {}\n{}\n  plan: factorizations on {} thread(s), {} case(s) solved together, combination parts \
             {:.2} GB in memory and {:.2} GB in a temporary file",
            gb(self.need.factor),
            self.operations,
            self.largest_front,
            self.need.describe_with(self.free, memory),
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
            nonlinear: 0,
            stage_ends: 0,
            timed: None,
            first_order: false,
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
        let run = |work: fn(usize) -> usize, free: u64| {
            plan_with(
                &s,
                work,
                8,
                32,
                600_000,
                Some(free),
                &MemoryOptions::default(),
                |_, _| Histories::default(),
            )
        };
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
        let e = plan_with(
            &s,
            work,
            8,
            32,
            600_000,
            None,
            &MemoryOptions::default(),
            |_, _| Histories::default(),
        )
        .unwrap();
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
        // The recovery's block of elements: 32 MB, the same on any number of threads.
        assert_eq!(RECOVERY_WORK, 16_384 * 2048);
        let without_cases = Need::of(&Sizes {
            batch: 0,
            ..s.clone()
        })
        .cases;
        assert_eq!(without_cases, 160 * 4_790_000 + RECOVERY_WORK as u64);
        // A case the caller still holds while the next is made: one more result as structures.
        let held = MemoryOptions {
            results_held: Setting::Value(1),
            ..MemoryOptions::default()
        };
        assert_eq!(Need::of_with(&s, &held).cases, n.cases + 80 * 4_790_000);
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
        assert_eq!(n.nonlinear_phase(), 0);
    }

    #[test]
    fn retained_stage_ends_each_hold_a_view_and_factor() {
        let s = Sizes {
            nonlinear: 1,
            ..sizes()
        };
        let base = Need::of(&s).nonlinear;
        let extra = |stage_ends| {
            Need::of(&Sizes {
                stage_ends,
                ..s.clone()
            })
            .nonlinear
                - base
        };
        assert!(extra(1) > 8 * s.factor_entries as u64);
        assert_eq!(extra(2), 2 * extra(1));
    }

    #[test]
    fn a_nonlinear_case_holds_a_tangent_factor_beside_the_base() {
        let s = Sizes {
            work: 2 << 30,
            batch: 32,
            nonlinear: 3,
            ..sizes()
        };
        let n = Need::of(&s);
        // The tangent's factor, its work, the tangent assembled, the case's vectors.
        assert_eq!(
            n.nonlinear,
            4_800_000_000 + (2 << 30) + 16 * 7_000_000 + 8 * 8 * 6 * 100_000
        );
        assert_eq!(
            n.nonlinear_phase(),
            n.base + n.factor + n.nonlinear + n.cases + n.combinations
        );
        assert_eq!(n.fixed(), n.nonlinear_phase());
        // Without nonlinear cases the plan's need is as before.
        let without = Need::of(&Sizes {
            nonlinear: 0,
            ..s.clone()
        });
        assert_eq!(without.nonlinear, 0);
        assert!(without.fixed() < n.fixed());
        // With P-Delta from loads the frames and shells are kept a second time, first order.
        let first = Need::of(&Sizes {
            first_order: true,
            ..s
        });
        assert_eq!(
            first.nonlinear,
            n.nonlinear + 3_500 * 10_000 + 16_000 * 100_000
        );
    }
}
