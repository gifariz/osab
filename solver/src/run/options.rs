//! Settings passed through one analysis and its nested runs.

pub use super::history_together::{
    HistoryCaseSink, HistoryRestart, HistoryRestartComponent, HistoryRestartCounters,
    HistoryRestartEnvelope, HistoryRestartFactor, HistorySink,
};
pub use super::memory::MemoryOptions;
pub use crate::numerics::resources::{Resources, Setting, Share};

#[derive(Clone, Default)]
pub struct RunOptions {
    /// Additional result kinds. Primary results are always made.
    pub at_run: Setting<Vec<Kind>>,
    pub orders: Setting<Option<Arc<OrderCache>>>,
    legacy: bool,
    pub resources: Resources,
    pub memory: MemoryOptions,
    /// Zero lets the memory estimate choose how many cracked cases to run together.
    pub cracked_side_by_side: Setting<usize>,
    /// Direct history cases to run side by side: 0 = as memory allows, 1 = one at a time, n = at most n.
    /// Defaults to automatic sizing on native builds, one at a time in the browser.
    pub history_side_by_side: Setting<usize>,
    /// Shared by the caller and all case workers. Checked at converged substeps.
    pub stop: Arc<std::sync::atomic::AtomicBool>,
    /// Minimum run time between points. Stop always requests a point.
    pub restart_every: Option<std::time::Duration>,
    /// Look for a matching restart point in the requested results folder.
    pub resume: bool,
    /// Optional streaming destination for direct history cases (None: buffered through `out`).
    pub history_sink: Option<Arc<dyn HistorySink>>,
    /// Where the run log goes (`crate::log`); the default writes none.
    pub log: crate::log::RunLog,
}
use crate::dof::{self, OrderCache};
use crate::later::Kind;
use crate::numerics::resources::LegacyLimits;
use std::sync::Arc;

pub(crate) const DEFAULT_HISTORY_SIDE_BY_SIDE: usize =
    if cfg!(target_arch = "wasm32") { 1 } else { 0 };

impl RunOptions {
    pub fn stop_requested(&self) -> bool {
        self.stop.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Options for the original entry points. Callbacks and nested calls see the enclosing settings.
    pub fn from_setters() -> Self {
        Self {
            legacy: true,
            ..Self::default()
        }
    }

    pub(crate) fn kinds(&self) -> Vec<Kind> {
        match &self.at_run {
            Setting::Live => at_run(),
            Setting::Value(kinds) => kinds_from(bits(kinds)),
        }
    }

    /// Options for a nested run with its own order cache and, on a worker, its share of resources.
    pub fn inner(&self, share: Option<Share>, orders: Option<Arc<OrderCache>>) -> Self {
        let mut inner = self.clone();
        inner.orders = Setting::Value(orders);
        inner.history_sink = None;
        if let Some(share) = share {
            inner.resources.share = Setting::Value(Some(share));
        }
        inner
    }

    /// Runs with every result kind selected.
    pub fn with_all_results<T>(&self, run: impl FnOnce(&Self) -> T) -> T {
        if self.legacy {
            // A case callback can observe and change the selection until this phase returns.
            let previous = at_run();
            reset_at_run();
            let value = run(self);
            set_at_run(&previous);
            value
        } else {
            let mut inner = self.clone();
            inner.at_run = Setting::Value(Kind::ALL.to_vec());
            run(&inner)
        }
    }

    /// Reuses one equation-order cache across the analyses of a case.
    pub fn case_orders(&self) -> (Self, Option<dof::ReuseOrders>) {
        let cache = Arc::new(OrderCache::default());
        let mut inner = self.inner(None, Some(cache.clone()));
        let guard = self.legacy.then(|| dof::use_orders(cache));
        if self.legacy {
            inner.orders = Setting::Live;
        }
        (inner, guard)
    }

    /// Runs a worker with its resource limits visible to legacy nested calls: public solver calls made inside
    /// the worker that take no options and read the thread's limits instead (set here, while `run` lasts, only
    /// for options made by [`RunOptions::from_setters`]).
    pub fn with_limits<T>(&self, run: impl FnOnce() -> T) -> T {
        let _limits = self.expose_limits(self.resources);
        run()
    }

    pub(crate) fn expose_limits(&self, resources: Resources) -> Option<LegacyLimits> {
        self.legacy.then(|| resources.expose_limits())
    }

    /// Effective side-by-side setting for direct history cases: `0` = as memory allows,
    /// `1` = one at a time, `n` = at most `n`.
    pub fn history_side_by_side(&self) -> usize {
        self.history_side_by_side
            .or_else(|| DEFAULT_HISTORY_SIDE_BY_SIDE)
    }
}

fn bits(kinds: &[Kind]) -> u8 {
    kinds.iter().fold(Kind::Primary.bit(), |b, k| b | k.bit())
}

impl Kind {
    fn bit(self) -> u8 {
        1 << self as u8
    }
}

thread_local! {
    static AT_RUN: std::cell::Cell<u8> = const { std::cell::Cell::new(0b1_1111) };
}

/// The kinds a run on this thread works out besides `primary` (always made): every kind unless set. The
/// others are left empty, to be worked out later when asked.
pub fn set_at_run(kinds: &[Kind]) {
    let bits = bits(kinds);
    AT_RUN.with(|c| c.set(bits));
}

/// Every kind again at the run (the default).
pub fn reset_at_run() {
    AT_RUN.with(|c| c.set(0b1_1111));
}

/// The kinds a run works out, as set on this thread.
pub fn at_run() -> Vec<Kind> {
    kinds_from(AT_RUN.with(|c| c.get()))
}

fn kinds_from(bits: u8) -> Vec<Kind> {
    Kind::ALL
        .into_iter()
        .filter(|k| bits & k.bit() != 0)
        .collect()
}
