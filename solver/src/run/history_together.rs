//! Running direct history cases side by side: concurrency sizing from per-case memory and threads,
//! and per-case buffering with in-order release so results and notes match a one-at-a-time run
//! byte for byte.

use std::collections::BTreeMap;
use std::sync::{mpsc, Condvar, Mutex};

pub use crate::cases::history::direct::{
    HistoryRestart, HistoryRestartComponent, HistoryRestartCounters, HistoryRestartEnvelope,
    HistoryRestartFactor,
};
use crate::dof::NDF;
use crate::log::BufferedLog;
use crate::model::history::HistoryCase;
use crate::numerics::resources::{Resources, Setting, Share};
use crate::results::{CaseResults, HistoryColumn, StepRecord};
use crate::structure::Structure;
use crate::Error;

/// Streaming destination for direct history cases (S0b-b / R1-b).
/// The solver stays independent of `osab_engine`; the engine implements this over `RunWriter`.
pub trait HistorySink: Send + Sync {
    /// Only a run with a results folder retains case end points.
    fn end_points(&self) -> Option<crate::EndPoints<'_>> {
        None
    }

    /// Reserves a case folder (`cases/<n>`) in output order before dispatch, returning any
    /// matching restart point when resuming.
    fn begin(
        &self,
        id: &str,
        columns: &[HistoryColumn],
    ) -> Result<(Box<dyn HistoryCaseSink>, Option<HistoryRestart>), Error>;

    /// Publishes a completed streamed case's bounds in output order.
    fn finish(
        &self,
        stream: Box<dyn HistoryCaseSink>,
        max: CaseResults,
        min: CaseResults,
    ) -> Result<(), Error>;
}

/// Per-case streaming handle owned by a single direct history worker.
pub trait HistoryCaseSink: Send {
    /// Streams one output sample row, its monitor values, and an optional immediate snapshot.
    fn sample(
        &mut self,
        row: StepRecord,
        values: &[f64],
        snapshot: Option<CaseResults>,
    ) -> Result<(), Error>;

    /// Marks and appends deferred snapshots (when peak snapshots were requested) in step order.
    fn snapshots(&mut self, snapshots: BTreeMap<usize, CaseResults>) -> Result<(), Error>;

    /// Writes a restart point when due or when Stop is requested. Returns `Ok(true)` if Stop
    /// was requested (after writing the point) and the case should stop cleanly.
    fn checkpoint(&mut self, build: &mut dyn FnMut() -> HistoryRestart) -> Result<bool, Error>;

    /// Number of sample rows already written to this stream (including rows kept before resume).
    fn saved_rows(&self) -> usize;

    /// Downcast hook so the matching [`HistorySink::finish`] can recover its concrete stream.
    fn into_any(self: Box<Self>) -> Box<dyn std::any::Any + Send>;
}

/// Timed on one model of many fibers (664,507 factor entries): one thread took 410 s
/// against 485 s on 16 in one case and 736 s against 831 s in another. Leave the
/// run's thread count unchanged for larger factors at and above the cut.
const HISTORY_THREAD_CUT: usize = 1_000_000;
const MAX_THREADS_PER_SIDE_BY_SIDE_CASE: usize = 1;

pub(crate) fn history_threads(entries: usize, threads: usize) -> usize {
    if entries < HISTORY_THREAD_CUT {
        1
    } else {
        threads
    }
}

/// Sizes of one direct history case, used to estimate the peak memory it holds while running and
/// while waiting to be handed on in case order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DirectCaseSizes {
    /// Active equations (`structure.map.n_eq`).
    pub(crate) equations: usize,
    /// Joints in the analysis model.
    pub(crate) joints: usize,
    /// Total frame output stations across all frames.
    pub(crate) stations: usize,
    /// Total shell corners across all shells, simplified walls, and simplified slabs.
    pub(crate) corners: usize,
    /// Entries in the lower triangle of the stiffness matrix (`pattern.entries()`).
    pub(crate) matrix_entries: usize,
    /// Entries in the sparse factor (`pattern.factor_entries()`).
    pub(crate) factor_entries: usize,
    /// Factorization scratch bytes for a side-by-side case.
    pub(crate) factor_work: usize,
    /// Whether the case is nonlinear (holds law states, trial sets, and nonlinear base matrices).
    pub(crate) nonlinear: bool,
    /// Nonlinear components (`laws.components.len()`, zero for linear histories or models without laws).
    pub(crate) components: usize,
    /// Whether any nonlinear component has hysteretic memory (`laws.memory`).
    pub(crate) has_memory: bool,
    /// Number of modes included in modal damping (zero when the case has no modal damping).
    pub(crate) modal_damping_modes: usize,
    /// Memory budget for the direct Woodbury modal-damping factor in bytes.
    pub(crate) woodbury_limit: usize,
    /// Output samples kept (`case.steps.count + 1`).
    pub(crate) samples: usize,
    /// Monitors recorded at every output sample (`model.monitors.len()`).
    pub(crate) monitors: usize,
    /// Upper bound on kept snapshots (`at_peak_of.len() + times.len()`).
    pub(crate) snapshots: usize,
    /// Number of structural elements used to size per-case recovery scratch.
    pub(crate) elements: usize,
}

impl DirectCaseSizes {
    /// Reads one direct history case's sizes from the built `structure` and `case`.
    pub(crate) fn of(
        structure: &Structure<'_>,
        case: &HistoryCase,
        modal_damping_modes: usize,
        woodbury_limit: usize,
    ) -> Self {
        let model = structure.model;
        let stations: usize = structure.stations.iter().map(Vec::len).sum();
        let corners: usize = structure
            .shells
            .iter()
            .map(|sh| sh.nodes.len())
            .sum::<usize>()
            + 4 * structure.simplified_walls.len()
            + 4 * structure.simplified_slabs.len();
        let nonlinear = case.is_nonlinear();
        let (components, has_memory) = if nonlinear {
            structure
                .laws
                .as_ref()
                .map_or((0, false), |l| (l.components.len(), l.memory))
        } else {
            (0, false)
        };
        let snapshots = case
            .output
            .as_ref()
            .and_then(|o| o.snapshots.as_ref())
            .map_or(0, |s| s.at_peak_of.len() + s.times.len());
        let elements = structure.frames.len()
            + structure.shells.len()
            + structure.simplified_walls.len()
            + structure.simplified_slabs.len();
        Self {
            equations: structure.map.n_eq,
            joints: model.nodes.len(),
            stations,
            corners,
            matrix_entries: structure.map.pattern.entries(),
            factor_entries: structure.map.pattern.factor_entries(),
            factor_work: structure
                .map
                .pattern
                .work_bytes(MAX_THREADS_PER_SIDE_BY_SIDE_CASE),
            nonlinear,
            components,
            has_memory,
            modal_damping_modes: if case.uses_modal() {
                modal_damping_modes
            } else {
                0
            },
            woodbury_limit,
            samples: case.steps.count.saturating_add(1),
            monitors: model.monitors.len(),
            snapshots,
            elements,
        }
    }
}

/// Conservative peak memory estimate for one direct history case, by kind, in bytes, mirroring the
/// direct history's memory-by-kind breakdown (factor, modal damping, law states, results kept to
/// the end).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct DirectCaseMemory {
    /// Sparse factor, factorization scratch, and sparse matrices held by the stepper.
    pub(crate) factor: u64,
    /// Modal damping `U` matrix and (when within `woodbury_limit`) its Woodbury factor.
    pub(crate) modal_damping: u64,
    /// Committed law states, trial sets/slopes, and state vectors.
    pub(crate) law_states: u64,
    /// Step rows, monitor history, snapshots, running/finished envelopes, and recovery scratch.
    pub(crate) results: u64,
}

impl DirectCaseMemory {
    /// Conservative estimate of the bytes one direct history case holds at peak.
    pub(crate) fn of(s: &DirectCaseSizes) -> Self {
        let eq = s.equations as u64;
        let matrix_copies: u64 = if s.nonlinear { 4 } else { 3 };
        let factor = 8u64
            .saturating_mul(s.factor_entries as u64)
            .saturating_add(s.factor_work as u64)
            .saturating_add(
                matrix_copies
                    .saturating_mul(16)
                    .saturating_mul(s.matrix_entries as u64),
            );

        let modal_damping = if s.modal_damping_modes == 0 {
            0
        } else {
            let r = s.modal_damping_modes as u64;
            let nr = eq.saturating_mul(r);
            let u_bytes = 8u64.saturating_mul(nr.saturating_add(r));
            let need_w = 16u64.saturating_mul(nr);
            let w_bytes = if need_w <= s.woodbury_limit as u64 {
                8u64.saturating_mul(nr.saturating_add(r.saturating_mul(r)).saturating_add(r))
            } else {
                0
            };
            u_bytes.saturating_add(w_bytes)
        };

        let law_states = if s.nonlinear {
            let state_vecs = 8u64.saturating_mul(10).saturating_mul(eq);
            let n_comp = s.components as u64;
            // Conservative allowance for `Option<Memory>` plus heap-allocated kinematic sliders
            // (128 B/component) and `kept.d`, `comp_d`, `comp_force`, `comp_work`.
            let mem_slot = std::mem::size_of::<Option<crate::structure::hysteresis::Memory>>()
                as u64
                + if s.has_memory { 128 } else { 0 };
            let committed = n_comp
                .saturating_mul(mem_slot.saturating_add(4 * std::mem::size_of::<f64>() as u64));
            let slopes = if s.has_memory { n_comp } else { 0 };
            // Six trial sets alive at a time (branches and slopes).
            let trial = 6u64.saturating_mul(
                n_comp
                    .saturating_mul(std::mem::size_of::<u32>() as u64)
                    .saturating_add(slopes.saturating_mul(std::mem::size_of::<f64>() as u64)),
            );
            state_vecs.saturating_add(committed).saturating_add(trial)
        } else {
            8u64.saturating_mul(4).saturating_mul(eq)
        };

        let values = (NDF as u64)
            .saturating_mul(s.joints as u64)
            .saturating_add(9u64.saturating_mul(s.stations as u64))
            .saturating_add(8u64.saturating_mul(s.corners as u64));
        // Same per-value multiplier as `memory::Need` and the direct history's `case_bytes`.
        let case_bytes = 80u64.saturating_mul(values);
        let row_stride = (std::mem::size_of::<StepRecord>() as u64)
            .saturating_add(8u64.saturating_mul(s.monitors as u64));
        let rows = (s.samples as u64).saturating_mul(row_stride);
        let snapshots = (s.snapshots as u64).saturating_mul(case_bytes);
        // Template + running hi/lo values & governing steps + finished max & min waiting to hand on.
        let envelopes = 3u64
            .saturating_mul(case_bytes)
            .saturating_add(32u64.saturating_mul(values));
        let recovery_work = (s.elements.min(crate::parallel::BLOCK) as u64).saturating_mul(2048);
        let results = rows
            .saturating_add(snapshots)
            .saturating_add(envelopes)
            .saturating_add(recovery_work);

        Self {
            factor,
            modal_damping,
            law_states,
            results,
        }
    }

    pub(crate) fn total(&self) -> u64 {
        self.factor
            .saturating_add(self.modal_damping)
            .saturating_add(self.law_states)
            .saturating_add(self.results)
    }
}

/// Concurrency plan for a batch of direct history cases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct HistoryParallelPlan {
    /// Number of direct history cases run side by side (`>= 1`).
    pub(crate) side_by_side: usize,
    /// Threads given to each case (one when running side by side).
    pub(crate) threads_per_case: usize,
    /// Free-memory share passed to each case (`None` when running one at a time or free memory is unknown).
    pub(crate) free_share: Option<u64>,
}

impl HistoryParallelPlan {
    /// Builds the per-case [`Resources`] with this plan's thread and memory shares.
    /// When `side_by_side == 1`, returns `base` unchanged.
    pub(crate) fn case_resources(&self, base: Resources) -> Resources {
        if self.side_by_side <= 1 {
            return base;
        }
        let mut r = base;
        r.share = Setting::Value(Some(Share {
            threads: self.threads_per_case,
            free: self.free_share,
        }));
        r
    }

    /// The estimate already includes a direct factor if it fits the serial limit.
    /// Never switch to iteration because of the split. Active modes are a subset
    /// of the modes counted here, so their matrix needs at most this many bytes.
    pub(crate) fn damping_limit(&self, total: usize, equations: usize, modes: usize) -> usize {
        let need = equations.saturating_mul(modes).saturating_mul(16);
        self.woodbury_limit(total).max(need.min(total))
    }

    /// Per-case Woodbury memory budget when several cases may run side by side.
    pub(crate) fn woodbury_limit(&self, total_limit: usize) -> usize {
        if self.side_by_side <= 1 {
            total_limit
        } else {
            (total_limit / self.side_by_side).max(1)
        }
    }
}

/// Chooses how many direct history cases to run side by side and how many threads each case gets.
///
/// - `n_cases`: number of direct history cases in the batch.
/// - `case_bytes`: estimated peak bytes held by one case (largest across the batch).
/// - `available`: free physical memory in bytes (`None` when unknown).
/// - `threads`: the run's thread budget.
/// - `setting`: `0` = as memory allows, `1` = one at a time, `n` = at most `n`.
pub(crate) fn plan_side_by_side(
    n_cases: usize,
    case_bytes: u64,
    available: Option<u64>,
    threads: usize,
    setting: usize,
) -> HistoryParallelPlan {
    let threads = threads.max(1);
    if cfg!(target_arch = "wasm32") || n_cases <= 1 || threads <= 1 || setting == 1 {
        return HistoryParallelPlan {
            side_by_side: 1,
            threads_per_case: threads,
            free_share: None,
        };
    }

    let each = case_bytes.max(1);
    let side_by_side = match available {
        Some(free) => {
            let fit = (crate::memory::usable(free) / each) as usize;
            let capped = if setting == 0 { fit } else { fit.min(setting) };
            capped.min(n_cases).min(threads).max(1)
        }
        None => {
            if setting == 0 {
                1
            } else {
                setting.min(n_cases).min(threads).max(1)
            }
        }
    };

    if side_by_side <= 1 {
        return HistoryParallelPlan {
            side_by_side: 1,
            threads_per_case: threads,
            free_share: None,
        };
    }

    let threads_per_case = MAX_THREADS_PER_SIDE_BY_SIDE_CASE;
    let free_share = available.map(|free| {
        let share = crate::memory::usable(free) / side_by_side as u64;
        crate::memory::free_for_usable(share)
    });

    HistoryParallelPlan {
        side_by_side,
        threads_per_case,
        free_share,
    }
}

/// Plans side-by-side execution for a batch of direct history cases using the run's structure,
/// options, and Woodbury budget. Uses the largest per-case memory estimate across `cases`.
pub(crate) fn history_side_by_side(
    structure: &Structure<'_>,
    cases: &[&HistoryCase],
    modal_modes: impl Fn(&HistoryCase) -> usize,
    woodbury_limit: usize,
    setting: usize,
) -> HistoryParallelPlan {
    let max_case_bytes = cases
        .iter()
        .map(|case| {
            let sizes = DirectCaseSizes::of(structure, case, modal_modes(case), woodbury_limit);
            DirectCaseMemory::of(&sizes).total()
        })
        .max()
        .unwrap_or(0);
    let available = structure.resources.available();
    let mut plan = plan_side_by_side(
        cases.len(),
        max_case_bytes,
        available,
        structure.resources.threads(),
        setting,
    );
    if plan.side_by_side == 1 {
        plan.threads_per_case = history_threads(
            structure.map.pattern.factor_entries(),
            plan.threads_per_case,
        );
    }
    structure.log.line(|| {
        format!(
            "Direct histories: {} at once, {} threads each, {} bytes per case, {} free",
            plan.side_by_side,
            plan.threads_per_case,
            max_case_bytes,
            available.map_or_else(|| "unknown".into(), |b| format!("{b} bytes"))
        )
    });
    plan
}

/// A note buffered by a direct history case until the case is released in case order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum BufferedNote {
    /// Always appended to the run's notes.
    Always(String),
    /// Appended only if an identical note is not already in the run's notes (e.g. a once-per-run warning).
    Once(String),
}

/// Per-case buffer holding everything one direct history case produces while it runs, to be handed
/// to the run's real `Order`, `out`, `notes`, `RunLog`, and `--timing` phases in case order.
#[derive(Default)]
pub(crate) struct DirectCaseOutput {
    /// Results to hand to `out` in order (typically: head, snapshots, max, min).
    pub(crate) results: Vec<CaseResults>,
    /// Indices of `(max, min)` inside `results` to hand to [`crate::combine::Order::take_bounds`]
    /// before handing `results` to `out`.
    pub(crate) bounds: Option<(usize, usize)>,
    /// Streamed case handle and its `(max, min)` bounds, queued for in-order release.
    pub(crate) streamed: Option<(Box<dyn HistoryCaseSink>, CaseResults, CaseResults)>,
    /// Notes to append to `cases.notes` in case order.
    pub(crate) notes: Vec<BufferedNote>,
    /// Run-log entries emitted before handing `results` to `out` (summary, warnings, conditioning).
    pub(crate) pre_log: Vec<BufferedLog>,
    /// Run-log entries emitted after handing `results` to `out` (times, factor reasons, memory).
    pub(crate) post_log: Vec<BufferedLog>,
    /// Timing phases `(name, seconds)` recorded on the main thread when the case is released.
    pub(crate) phases: Vec<(String, f64)>,
}

impl DirectCaseOutput {
    /// Capture the worker's own notes, clock and end lines. A buffered direct runner hands on the
    /// head, its snapshots, then the two bounds; a streamed one hands `(stream, max, min)` to
    /// `deliver`.
    pub(crate) fn collect(
        log: &crate::log::RunLog,
        run: impl FnOnce(
            &mut Vec<String>,
            &mut crate::timing::Clock,
            &mut dyn FnMut(CaseResults) -> Result<(), Error>,
            &mut dyn FnMut(Box<dyn HistoryCaseSink>, CaseResults, CaseResults) -> Result<(), Error>,
        ) -> Result<(), Error>,
    ) -> Result<Self, Error> {
        use crate::structure::laws::PAST_C;
        let mut buf = Self::default();
        let mut notes = Vec::new();
        crate::timing::record();
        let (outcome, lines) = log.capture(|| {
            run(
                &mut notes,
                &mut crate::timing::Clock::new(),
                &mut |result| {
                    buf.results.push(result);
                    Ok(())
                },
                &mut |stream, max, min| {
                    buf.streamed = Some((stream, max, min));
                    Ok(())
                },
            )
        });
        let phases = crate::timing::take();
        outcome?;
        if buf.streamed.is_none() {
            let n = buf.results.len();
            buf.bounds = Some((n - 2, n - 1));
        }
        for note in notes {
            if note == PAST_C {
                buf.push_note_once(note);
            } else {
                buf.push_note(note);
            }
        }
        for line in lines {
            match line {
                BufferedLog::Phase(text) if text == PAST_C => {
                    buf.pre_log.push(BufferedLog::PhaseIfNoteNew(text))
                }
                BufferedLog::Line(_) => buf.post_log.push(line),
                _ => buf.pre_log.push(line),
            }
        }
        for line in phases {
            if let crate::timing::Line::Phase { name, seconds, .. } = line {
                buf.push_phase(name, seconds);
            }
        }
        Ok(buf)
    }

    #[cfg(test)]
    pub(crate) fn push_result(&mut self, result: CaseResults) {
        self.results.push(result);
    }

    /// Appends `max` and `min` to `results` and records their indices for `Order::take_bounds`.
    #[cfg(test)]
    pub(crate) fn push_bounds(&mut self, max: CaseResults, min: CaseResults) {
        let hi = self.results.len();
        self.results.push(max);
        let lo = self.results.len();
        self.results.push(min);
        self.bounds = Some((hi, lo));
    }

    pub(crate) fn push_note(&mut self, note: String) {
        self.notes.push(BufferedNote::Always(note));
    }

    /// Buffers a once-per-run note (emitted only on the first case in case order that raises it).
    pub(crate) fn push_note_once(&mut self, note: String) {
        self.notes.push(BufferedNote::Once(note));
    }

    pub(crate) fn push_phase(&mut self, name: impl Into<String>, seconds: f64) {
        self.phases.push((name.into(), seconds));
    }

    /// Hands this buffered case to the real combination order, output callback (or streaming sink),
    /// notes, run log, and `--timing` phase recorder, in the same sequence a one-at-a-time direct
    /// history uses.
    pub(crate) fn release_to(
        self,
        order: &mut crate::combine::Order<'_>,
        out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
        history_sink: Option<&dyn HistorySink>,
        notes: &mut Vec<String>,
        log: &crate::log::RunLog,
    ) -> Result<(), Error> {
        self.release_to_sinks(
            |max, min| order.take_bounds(max, min),
            out,
            history_sink,
            notes,
            log,
            crate::timing::phase,
        )
    }

    /// Underlying release into explicit sinks (used by [`DirectCaseOutput::release_to`] and tests).
    pub(crate) fn release_to_sinks(
        self,
        take_bounds: impl FnOnce(&CaseResults, &CaseResults) -> Result<(), Error>,
        out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
        history_sink: Option<&dyn HistorySink>,
        notes: &mut Vec<String>,
        log: &crate::log::RunLog,
        mut record_phase: impl FnMut(&str, f64),
    ) -> Result<(), Error> {
        for entry in self.pre_log {
            emit_log(log, entry, notes);
        }
        for note in self.notes {
            match note {
                BufferedNote::Always(text) => notes.push(text),
                BufferedNote::Once(text) => {
                    if !notes.iter().any(|existing| existing == &text) {
                        notes.push(text);
                    }
                }
            }
        }
        if let Some((stream, max, min)) = self.streamed {
            take_bounds(&max, &min)?;
            let sink = history_sink.expect("streamed case requires a history sink");
            sink.finish(stream, max, min)?;
        } else {
            if let Some((hi, lo)) = self.bounds {
                take_bounds(&self.results[hi], &self.results[lo])?;
            }
            for result in self.results {
                out(result)?;
            }
        }
        for entry in self.post_log {
            emit_log(log, entry, notes);
        }
        for (name, seconds) in self.phases {
            record_phase(&name, seconds);
        }
        Ok(())
    }
}

fn emit_log(log: &crate::log::RunLog, entry: BufferedLog, notes: &[String]) {
    match entry {
        BufferedLog::Phase(text) => log.phase(|| text),
        BufferedLog::PhaseIfNoteNew(text) => {
            if !notes.iter().any(|existing| existing == &text) {
                log.phase(|| text);
            }
        }
        BufferedLog::Line(text) => log.line(|| text),
        BufferedLog::Conditioning(text) => log.conditioning(|| text),
    }
}

/// Reorder queue that releases finished cases in strict index order `0..total`, each as soon as
/// every case before it has been released. If a case fails, every case before it is released first
/// and the first failing case's error stops the run, matching a one-at-a-time run.
pub(crate) struct InOrderRelease<T> {
    total: usize,
    next: usize,
    ready: BTreeMap<usize, Result<T, Error>>,
    stopped: bool,
}

impl<T> InOrderRelease<T> {
    pub(crate) fn new(total: usize) -> Self {
        Self {
            total,
            next: 0,
            ready: BTreeMap::new(),
            stopped: false,
        }
    }

    pub(crate) fn next(&self) -> usize {
        self.next
    }

    #[cfg(test)]
    pub(crate) fn pending(&self) -> usize {
        self.ready.len()
    }

    #[cfg(test)]
    pub(crate) fn is_stopped(&self) -> bool {
        self.stopped
    }

    pub(crate) fn is_done(&self) -> bool {
        self.next == self.total
    }

    /// Accepts case `index`'s completion and immediately releases every consecutive ready case
    /// starting at `self.next`. Returns how many cases were released on this call, or stops with
    /// the first error encountered in case order.
    pub(crate) fn push(
        &mut self,
        index: usize,
        outcome: Result<T, Error>,
        release: &mut dyn FnMut(usize, T) -> Result<(), Error>,
    ) -> Result<usize, Error> {
        if self.stopped || index < self.next || index >= self.total {
            return Ok(0);
        }
        self.ready.insert(index, outcome);
        let mut released = 0;
        while let Some(item) = self.ready.remove(&self.next) {
            let idx = self.next;
            self.next += 1;
            match item.and_then(|value| release(idx, value)) {
                Ok(()) => released += 1,
                Err(err) => {
                    self.stopped = true;
                    self.ready.clear();
                    return Err(err);
                }
            }
        }
        Ok(released)
    }
}

/// Runs `count` independent cases with at most `side_by_side` running or buffered at once, and
/// hands every finished case to `release` in strict index order `0..count`.
///
/// A case is started only while its index is fewer than `side_by_side` places ahead of the next
/// case to be released, bounding the memory held by waiting results. When a case fails, cases
/// before it still finish and release in order, no case after the earliest failure is started, and
/// the error returned is that of the first failing case in case order.
pub(crate) fn run_side_by_side<T: Send>(
    count: usize,
    side_by_side: usize,
    run_case: impl Fn(usize) -> Result<T, Error> + Sync,
    mut release: impl FnMut(usize, T) -> Result<(), Error>,
) -> Result<(), Error> {
    if count == 0 {
        return Ok(());
    }
    if cfg!(target_arch = "wasm32") || side_by_side <= 1 || count == 1 {
        for i in 0..count {
            let value = run_case(i)?;
            release(i, value)?;
        }
        return Ok(());
    }

    let n = side_by_side.min(count);
    struct Window {
        next: usize,
        released: usize,
        failed_at: Option<usize>,
        stop: bool,
    }
    struct StopGuard<'a> {
        window: &'a Mutex<Window>,
        wake: &'a Condvar,
    }
    impl Drop for StopGuard<'_> {
        fn drop(&mut self) {
            self.window.lock().unwrap_or_else(|e| e.into_inner()).stop = true;
            self.wake.notify_all();
        }
    }

    let window = Mutex::new(Window {
        next: 0,
        released: 0,
        failed_at: None,
        stop: false,
    });
    let wake = Condvar::new();

    std::thread::scope(|scope| {
        let _stop_on_exit = StopGuard {
            window: &window,
            wake: &wake,
        };
        let (tx, rx) = mpsc::channel::<(usize, Result<T, Error>)>();
        for _ in 0..n {
            let tx = tx.clone();
            let (window, wake, run_case) = (&window, &wake, &run_case);
            scope.spawn(move || loop {
                let i = {
                    let mut w = window.lock().unwrap_or_else(|e| e.into_inner());
                    loop {
                        let limit = w.failed_at.map_or(count, |f| f.min(count));
                        if w.stop || w.next >= limit {
                            return;
                        }
                        if w.next < w.released + n {
                            break;
                        }
                        w = wake.wait(w).unwrap_or_else(|e| e.into_inner());
                    }
                    let idx = w.next;
                    w.next += 1;
                    idx
                };
                let outcome = run_case(i);
                if outcome.is_err() {
                    let mut w = window.lock().unwrap_or_else(|e| e.into_inner());
                    w.failed_at = Some(w.failed_at.map_or(i, |prev| prev.min(i)));
                    wake.notify_all();
                }
                if tx.send((i, outcome)).is_err() {
                    return;
                }
            });
        }
        drop(tx);

        let mut queue = InOrderRelease::new(count);
        for (i, outcome) in rx.iter() {
            match queue.push(i, outcome, &mut release) {
                Ok(released_now) => {
                    if released_now > 0 {
                        let mut w = window.lock().unwrap_or_else(|e| e.into_inner());
                        w.released = queue.next();
                        wake.notify_all();
                    }
                }
                Err(err) => {
                    let mut w = window.lock().unwrap_or_else(|e| e.into_inner());
                    w.stop = true;
                    wake.notify_all();
                    return Err(err);
                }
            }
        }
        debug_assert!(queue.is_done(), "every case released in order");
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RunOptions;

    const MB: u64 = 1024 * 1024;
    const GB: u64 = 1024 * MB;

    fn model21_nonlinear_sizes(steps: usize, modal_modes: usize) -> DirectCaseSizes {
        DirectCaseSizes {
            equations: 5_555,
            joints: 3_685,
            stations: 1_480 * 5,
            corners: 920 * 4,
            matrix_entries: 200_000,
            factor_entries: 1_000_000,
            factor_work: 4 * MB as usize,
            nonlinear: true,
            components: 11_240,
            has_memory: true,
            modal_damping_modes: modal_modes,
            woodbury_limit: 64 * MB as usize,
            samples: steps + 1,
            monitors: 12,
            snapshots: 2,
            elements: 1_480 + 920,
        }
    }

    #[test]
    fn default_setting_sizes_independent_histories_on_native_builds() {
        let opts = RunOptions::default();
        assert_eq!(
            opts.history_side_by_side(),
            usize::from(cfg!(target_arch = "wasm32"))
        );
        let mut auto = RunOptions::default();
        auto.history_side_by_side = Setting::Value(0);
        assert_eq!(auto.history_side_by_side(), 0);
        let mut cap = RunOptions::default();
        cap.history_side_by_side = Setting::Value(4);
        assert_eq!(cap.history_side_by_side(), 4);
    }

    #[test]
    fn side_by_side_respects_single_case_single_thread_and_setting_one() {
        let free = Some(16 * GB);
        let case_bytes = 100 * MB;

        // Only one case -> 1 side by side, keeps all threads.
        let p = plan_side_by_side(1, case_bytes, free, 16, 0);
        assert_eq!(p.side_by_side, 1);
        assert_eq!(p.threads_per_case, 16);
        assert_eq!(p.free_share, None);

        // Zero cases -> 1 side by side.
        let p = plan_side_by_side(0, case_bytes, free, 16, 0);
        assert_eq!(p.side_by_side, 1);
        assert_eq!(p.threads_per_case, 16);

        // Only one thread -> 1 side by side.
        let p = plan_side_by_side(14, case_bytes, free, 1, 0);
        assert_eq!(p.side_by_side, 1);
        assert_eq!(p.threads_per_case, 1);
        assert_eq!(p.free_share, None);

        // Setting = 1 -> one at a time even with plenty of cases, threads, and memory.
        let p = plan_side_by_side(14, case_bytes, free, 16, 1);
        assert_eq!(p.side_by_side, 1);
        assert_eq!(p.threads_per_case, 16);
        assert_eq!(p.free_share, None);
    }

    #[test]
    fn side_by_side_count_and_threads_from_sizes_memory_and_threads() {
        // A model of many fibers: each case ~85-95 MB, well inside 8.8 GB free.
        let mem = DirectCaseMemory::of(&model21_nonlinear_sizes(10_000, 20));
        assert!(mem.factor > 0);
        assert!(mem.modal_damping > 0);
        assert!(mem.law_states > 0);
        assert!(mem.results > 0);
        assert!(
            mem.total() > 50 * MB && mem.total() < 200 * MB,
            "unexpected model-21 per-case estimate: {} MB",
            mem.total() / MB
        );

        // 14 cases on 16 threads with 8.8 GB free (usable 7.8 GB): all 14 run at once, 1 thread each.
        let p = plan_side_by_side(14, mem.total(), Some(8_800 * MB), 16, 0);
        assert_eq!(p.side_by_side, 14);
        assert_eq!(p.threads_per_case, 1);
        assert!(p.free_share.is_some());

        // Even at the conservative 0.37 GB upper bound from gate 2b, all 14 fit in 8.8 GB free.
        let p = plan_side_by_side(14, 370 * MB, Some(8_800 * MB), 16, 0);
        assert_eq!(p.side_by_side, 14);
        assert_eq!(p.threads_per_case, 1);

        // 14 cases on 8 threads -> capped at 8 (never more than threads), 1 thread each.
        let p = plan_side_by_side(14, mem.total(), Some(8_800 * MB), 8, 0);
        assert_eq!(p.side_by_side, 8);
        assert_eq!(p.threads_per_case, 1);

        // 4 cases on 16 threads -> never more than cases (4), one thread per case.
        let p = plan_side_by_side(4, mem.total(), Some(8_800 * MB), 16, 0);
        assert_eq!(p.side_by_side, 4);
        assert_eq!(p.threads_per_case, 1);

        // Setting = 6 ("at most 6") on 14 cases, 16 threads -> 6 at once, 1 thread each.
        let p = plan_side_by_side(14, mem.total(), Some(8_800 * MB), 16, 6);
        assert_eq!(p.side_by_side, 6);
        assert_eq!(p.threads_per_case, 1);

        // Tight memory: 3 GB free -> 2 GB usable; at 500 MB/case -> 4 cases fit, 1 thread each on 16 threads.
        let p = plan_side_by_side(14, 500 * MB, Some(3 * GB), 16, 0);
        assert_eq!(p.side_by_side, 4);
        assert_eq!(p.threads_per_case, 1);

        // Setting = 8 still respects memory limit of 4.
        let p = plan_side_by_side(14, 500 * MB, Some(3 * GB), 16, 8);
        assert_eq!(p.side_by_side, 4);
        assert_eq!(p.threads_per_case, 1);

        // Very tight memory: 1.2 GB free -> 0.2 GB usable; at 500 MB/case -> falls back to 1 at a time.
        let p = plan_side_by_side(14, 500 * MB, Some(1_200 * MB), 16, 0);
        assert_eq!(p.side_by_side, 1);
        assert_eq!(p.threads_per_case, 16);
        assert_eq!(p.free_share, None);

        // Unknown free memory: auto (0) stays at 1, explicit setting uses up to min(setting, cases, threads).
        let p = plan_side_by_side(14, 100 * MB, None, 16, 0);
        assert_eq!(p.side_by_side, 1);
        let p = plan_side_by_side(14, 100 * MB, None, 16, 4);
        assert_eq!(p.side_by_side, 4);
        assert_eq!(p.threads_per_case, 1);
        assert_eq!(p.free_share, None);
    }

    #[test]
    fn history_thread_cut_respects_the_run_cap() {
        for cap in [1, 2, 16] {
            assert_eq!(history_threads(999_999, cap), 1);
            assert_eq!(history_threads(1_000_000, cap), cap);
            assert_eq!(history_threads(1_000_001, cap), cap);
            assert_eq!(
                plan_side_by_side(2, 1, Some(8 * GB), cap, 0).threads_per_case,
                1
            );
        }
    }

    #[test]
    fn case_resources_applies_thread_and_memory_share() {
        let base = Resources {
            threads: Setting::Value(16),
            available: Setting::Value(Some(8 * GB)),
            ..Resources::default()
        };
        let p = plan_side_by_side(4, 200 * MB, Some(8 * GB), 16, 0);
        assert_eq!(p.side_by_side, 4);
        assert_eq!(p.threads_per_case, 1);
        let r = p.case_resources(base);
        assert_eq!(r.threads(), 1);
        assert_eq!(r.factor_threads(), 1);
        assert!(r.available().unwrap() < 8 * GB);
        assert_eq!(p.woodbury_limit(64 * MB as usize), 16 * MB as usize);

        // A factor needing 32 MiB still fits. One needing 80 MiB still uses iteration.
        assert_eq!(p.damping_limit(64 << 20, 1 << 16, 32), 32 << 20);
        assert_eq!(p.damping_limit(64 << 20, 1 << 16, 80), 64 << 20);
        let _limits = r.expose_limits();
        assert_eq!(Resources::default().threads(), 1);
        assert_eq!(Resources::default().factor_threads(), 1);
        assert_eq!(base.threads(), 1);
        assert_eq!(base.available(), r.available());
        drop(_limits);

        // When one at a time, base resources are unchanged.
        let one = plan_side_by_side(1, 200 * MB, Some(8 * GB), 16, 0);
        let r1 = one.case_resources(base);
        assert_eq!(r1.threads(), 16);
        assert_eq!(r1.available(), Some(8 * GB));
        assert_eq!(one.woodbury_limit(64 * MB as usize), 64 * MB as usize);
    }

    #[test]
    fn modal_damping_exceeding_woodbury_limit_omits_direct_factor() {
        let small_limit = model21_nonlinear_sizes(100, 20);
        let mut tiny_limit = small_limit;
        tiny_limit.woodbury_limit = 1024;
        let with_direct = DirectCaseMemory::of(&small_limit);
        let with_iter = DirectCaseMemory::of(&tiny_limit);
        assert!(with_direct.modal_damping > with_iter.modal_damping);
        assert!(with_iter.modal_damping > 0);
    }

    #[test]
    fn shared_direct_history_inputs_are_sync_and_buffer_is_send() {
        fn assert_sync<T: Sync>() {}
        fn assert_send<T: Send>() {}
        assert_sync::<Structure<'_>>();
        assert_sync::<crate::recovery::Recover<'_>>();
        assert_sync::<crate::cases::ContinuedHistory>();
        assert_sync::<crate::results::ModalResults>();
        assert_sync::<crate::cases::first_order::FirstOrder>();
        assert_sync::<crate::structure::blocks::Block>();
        assert_sync::<crate::log::RunLog>();
        assert_send::<crate::log::RunLog>();
        assert_send::<DirectCaseOutput>();
    }

    #[test]
    fn in_order_release_handles_shuffled_and_reversed_finishes() {
        // Reversed completion: 3, 2, 1, 0 -> nothing releases until 0 arrives, then 0..=3 release in order.
        let mut q = InOrderRelease::new(4);
        let mut released = Vec::new();
        assert_eq!(
            q.push(3, Ok("c3"), &mut |i, v| {
                released.push((i, v));
                Ok(())
            })
            .unwrap(),
            0
        );
        assert_eq!(
            q.push(2, Ok("c2"), &mut |i, v| {
                released.push((i, v));
                Ok(())
            })
            .unwrap(),
            0
        );
        assert_eq!(
            q.push(1, Ok("c1"), &mut |i, v| {
                released.push((i, v));
                Ok(())
            })
            .unwrap(),
            0
        );
        assert!(released.is_empty());
        assert_eq!(q.pending(), 3);
        assert_eq!(
            q.push(0, Ok("c0"), &mut |i, v| {
                released.push((i, v));
                Ok(())
            })
            .unwrap(),
            4
        );
        assert_eq!(released, vec![(0, "c0"), (1, "c1"), (2, "c2"), (3, "c3")]);
        assert!(q.is_done());
        assert_eq!(q.pending(), 0);

        // Shuffled incremental release: 2, 0, 4, 1, 3 -> 0 releases on 0, 1+2 release on 1, 3+4 on 3.
        let mut q = InOrderRelease::new(5);
        let mut released = Vec::new();
        assert_eq!(
            q.push(2, Ok(20), &mut |i, v| {
                released.push((i, v));
                Ok(())
            })
            .unwrap(),
            0
        );
        assert_eq!(
            q.push(0, Ok(0), &mut |i, v| {
                released.push((i, v));
                Ok(())
            })
            .unwrap(),
            1
        );
        assert_eq!(released, vec![(0, 0)]);
        assert_eq!(
            q.push(4, Ok(40), &mut |i, v| {
                released.push((i, v));
                Ok(())
            })
            .unwrap(),
            0
        );
        assert_eq!(
            q.push(1, Ok(10), &mut |i, v| {
                released.push((i, v));
                Ok(())
            })
            .unwrap(),
            2
        );
        assert_eq!(released, vec![(0, 0), (1, 10), (2, 20)]);
        assert_eq!(
            q.push(3, Ok(30), &mut |i, v| {
                released.push((i, v));
                Ok(())
            })
            .unwrap(),
            2
        );
        assert_eq!(released, vec![(0, 0), (1, 10), (2, 20), (3, 30), (4, 40)]);
        assert!(q.is_done());
    }

    #[test]
    fn in_order_release_stops_at_first_failing_case_after_earlier_cases() {
        // Case 3 fails first, then case 2 fails, then case 0 and case 1 succeed:
        // 0 and 1 must release in order, and the returned error must be case 2's (not case 3's).
        let mut q = InOrderRelease::new(4);
        let mut released = Vec::new();
        assert_eq!(
            q.push(
                3,
                Err(Error::Invalid("case 3 failed".into())),
                &mut |i, v: usize| {
                    released.push((i, v));
                    Ok(())
                }
            )
            .unwrap(),
            0
        );
        assert_eq!(
            q.push(
                2,
                Err(Error::Invalid("case 2 failed".into())),
                &mut |i, v: usize| {
                    released.push((i, v));
                    Ok(())
                }
            )
            .unwrap(),
            0
        );
        assert_eq!(
            q.push(0, Ok(100), &mut |i, v| {
                released.push((i, v));
                Ok(())
            })
            .unwrap(),
            1
        );
        assert_eq!(released, vec![(0, 100)]);
        let err = q
            .push(1, Ok(200), &mut |i, v| {
                released.push((i, v));
                Ok(())
            })
            .unwrap_err();
        assert_eq!(released, vec![(0, 100), (1, 200)]);
        assert!(q.is_stopped());
        assert_eq!(q.pending(), 0);
        assert!(matches!(err, Error::Invalid(m) if m == "case 2 failed"));
    }

    #[test]
    fn direct_case_output_matches_one_at_a_time_for_results_notes_log_and_phases() {
        use crate::log::RunLog;
        use crate::results::{Saved, Step};
        use std::sync::{Arc, Mutex};

        let make_case = |i: usize| -> DirectCaseOutput {
            let id = crate::Id(format!("EQ{i}"));
            let mut buf = DirectCaseOutput::default();
            buf.pre_log.push(BufferedLog::Phase(format!("summary {i}")));
            buf.pre_log
                .push(BufferedLog::PhaseIfNoteNew("Warning: once per run".into()));
            buf.pre_log
                .push(BufferedLog::Conditioning(format!("cond {i}")));
            buf.push_note(format!("note {i}"));
            buf.push_note_once("Warning: once per run".into());
            buf.push_note(format!("summary {i}"));
            let mut head = CaseResults::empty(id.clone(), None);
            head.saved = Some(Saved::History);
            buf.push_result(head);
            let mut max = CaseResults::empty(id.clone(), None);
            max.step = Some(Step::Max);
            max.saved = Some(Saved::Bounds { count: 10 });
            let mut min = CaseResults::empty(id, None);
            min.step = Some(Step::Min);
            min.saved = Some(Saved::Bounds { count: 10 });
            buf.push_bounds(max, min);
            buf.post_log.push(BufferedLog::Line(format!("  times {i}")));
            buf.push_phase("history: direct nonlinear", 0.5 + i as f64);
            buf
        };

        let run_with = |concurrency: usize| {
            let log_lines: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
            let sink_lines = log_lines.clone();
            let log = RunLog::new(Box::new(move |s| {
                // Strip leading wall-clock stamp `[     0.00 s] ` so sequential and parallel logs compare equal.
                let clean = s
                    .strip_prefix('[')
                    .and_then(|rest| rest.split_once("] "))
                    .map_or(s, |(_, body)| body);
                sink_lines.lock().unwrap().push(clean.to_string());
            }));
            let mut out_ids = Vec::new();
            let mut bound_ids = Vec::new();
            let mut notes = Vec::new();
            let mut phases = Vec::new();

            run_side_by_side(
                6,
                concurrency,
                |i| {
                    // Reverse finish times so higher-indexed cases finish first under concurrency.
                    if concurrency > 1 {
                        std::thread::sleep(std::time::Duration::from_millis(((6 - i) * 5) as u64));
                    }
                    Ok(make_case(i))
                },
                |_i, buf| {
                    buf.release_to_sinks(
                        |max, min| {
                            bound_ids.push((max.id.0.clone(), min.id.0.clone()));
                            Ok(())
                        },
                        &mut |r| {
                            out_ids.push((r.id.0, r.step));
                            Ok(())
                        },
                        None,
                        &mut notes,
                        &log,
                        |name, sec| phases.push((name.to_string(), sec.to_bits())),
                    )
                },
            )
            .unwrap();
            log.finish(&notes, None);
            let lines = log_lines
                .lock()
                .unwrap()
                .iter()
                .filter(|l| !l.starts_with("Run finished"))
                .cloned()
                .collect::<Vec<_>>();
            (out_ids, bound_ids, notes, phases, lines)
        };

        let seq = run_with(1);
        let par = run_with(4);
        assert_eq!(seq, par);
        // Once-per-run warning appears exactly once in notes (at case 0's position).
        assert_eq!(
            seq.2
                .iter()
                .filter(|n| n.as_str() == "Warning: once per run")
                .count(),
            1
        );
        assert_eq!(seq.2[1], "Warning: once per run");
    }

    #[test]
    fn run_side_by_side_stops_with_same_error_and_prefix_as_sequential() {
        let run = |concurrency: usize| {
            let mut released = Vec::new();
            let res = run_side_by_side(
                6,
                concurrency,
                |i| {
                    if concurrency > 1 {
                        // Make case 3 fail before case 0, 1, 2 finish; case 2 fails after case 3.
                        let delay_ms = match i {
                            0 => 30,
                            1 => 20,
                            2 => 10,
                            3 => 1,
                            _ => 5,
                        };
                        std::thread::sleep(std::time::Duration::from_millis(delay_ms));
                    }
                    if i == 2 {
                        Err(Error::Invalid("boom at 2".into()))
                    } else if i == 3 {
                        Err(Error::Invalid("boom at 3".into()))
                    } else {
                        Ok(i * 10)
                    }
                },
                |i, v| {
                    released.push((i, v));
                    Ok(())
                },
            );
            (released, res.unwrap_err().to_string())
        };

        let seq = run(1);
        let par = run(4);
        assert_eq!(seq, par);
        assert_eq!(seq.0, vec![(0, 0), (1, 10)]);
        assert!(seq.1.contains("boom at 2"), "{}", seq.1);
    }
}
