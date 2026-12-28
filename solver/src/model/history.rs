//! Time functions, ground motions, record sets, history cases and buckling cases (file format 3).
//! The run never reads a file: a function that names a record file gets its
//! values from the engine's loader before the run.

use crate::model::cases::{Control, Geometry, Iterations};
use crate::model::spectrum::Accel;
use crate::model::{is_one, is_zero, one, CaseStiffness, Id, LoadCase, PatternLoad};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A function of time: equal steps from 0 (`dt`, `values`), points (time, value), a record file beside the
/// model (`file`, read with `skip`, `columns`, `dt` and `count`; `values` or `points` then hold the copy last
/// read, filled by the loader), or a sine wave (`sine`, sampled). No unit: the load that uses it gives one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct TimeFunction {
    pub id: Id,
    /// The step of `values` (and of a record file's `"values"` columns).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dt: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<f64>,
    /// (time, value); times never go back (a jump: two points at one time).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub points: Vec<[f64; 2]>,
    /// A record file: a path relative to the model file's folder, forward slashes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Header lines left out of the record file.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub skip: usize,
    /// What the record file's numbers are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Columns>,
    /// The record file's values read at most (missing: all).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
    /// A sine wave, sampled into points ([`Sine::points`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sine: Option<Sine>,
}

/// A sine wave: A sin(2 pi (t - start) / T + phase) from `start` for `cycles` periods, 0 before (and its last value
/// held after, as every function's); its amplitude rising straight from 0 over the first `ramp_cycles` periods.
/// Sampled every T / `steps_per_cycle` (8 at least), straight between the samples: it plays as values at that step.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Sine {
    /// T (s), above 0.
    #[serde(default = "half")]
    pub period: f64,
    #[serde(default = "one")]
    pub amplitude: f64,
    /// Periods, above 0 (a fraction ends the wave part way: its last sample there).
    #[serde(default = "ten")]
    pub cycles: f64,
    #[serde(default = "sixteen")]
    pub steps_per_cycle: usize,
    /// Degrees.
    #[serde(default)]
    pub phase: f64,
    /// Periods of the straight rise of the amplitude (0: none).
    #[serde(default)]
    pub ramp_cycles: f64,
    /// The time it starts (s).
    #[serde(default)]
    pub start: f64,
}

fn half() -> f64 {
    0.5
}
fn ten() -> f64 {
    10.0
}
fn sixteen() -> usize {
    16
}

impl Default for Sine {
    fn default() -> Self {
        Sine {
            period: half(),
            amplitude: 1.0,
            cycles: ten(),
            steps_per_cycle: sixteen(),
            phase: 0.0,
            ramp_cycles: 0.0,
            start: 0.0,
        }
    }
}

impl Sine {
    /// The step of its samples: T / steps per cycle.
    pub fn step(&self) -> f64 {
        self.period / self.steps_per_cycle as f64
    }

    /// Its samples (time, value): start + j T / n for j = 0, 1, ... up to the end start + cycles T (the last one
    /// there, a shorter step when cycles n is not whole). The phase of sample j is 2 pi j / n exactly (no time
    /// rounding), so a whole number of cycles from phase 0 ends at 0.
    pub fn points(&self) -> Vec<[f64; 2]> {
        let n = self.steps_per_cycle as f64;
        let steps = self.cycles * n;
        let whole = (steps - 1e-9).ceil().max(1.0) as usize;
        let phase = self.phase.to_radians();
        let value = |j: f64| {
            let ramp = if self.ramp_cycles > 0.0 {
                (j / (self.ramp_cycles * n)).min(1.0)
            } else {
                1.0
            };
            self.amplitude * ramp * (2.0 * std::f64::consts::PI * j / n + phase).sin()
        };
        (0..=whole)
            .map(|k| {
                let j = (k as f64).min(steps);
                [self.start + j * self.period / n, value(j)]
            })
            .collect()
    }
}

fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}

/// What a record file's numbers are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Columns {
    /// Values at equal steps `dt` from 0.
    Values,
    /// Pairs: a time, then its value.
    TimeValue,
}

/// A ground motion: a horizontal pair of functions (`h2` may be missing: one component), in the model's
/// acceleration unit times `unit`, times the pair's factor `scale` (the scaling tool writes it).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroundMotion {
    pub id: Id,
    pub h1: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h2: Option<Id>,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub unit: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub scale: f64,
}

/// A record set: the scaling tool's and the app's settings for a set of ground motions. The run never reads it
/// and it changes no result; its results are the `mean` combination it names.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordSet {
    pub id: Id,
    pub motions: Vec<Id>,
    pub target: Target,
    #[serde(default)]
    pub spectrum: PairSpectrum,
    #[serde(default = "five_percent")]
    pub damping: f64,
    /// The period range the set's mean is checked over (s).
    pub periods: [f64; 2],
    #[serde(default = "ninety_percent")]
    pub ratio: f64,
    /// The combination that is this set's result.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mean: Option<Id>,
}

fn five_percent() -> f64 {
    0.05
}

fn ninety_percent() -> f64 {
    0.9
}

/// The target spectrum of a record set: a spectrum function of the model times `scale`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Target {
    pub function: Id,
    #[serde(default = "one")]
    pub scale: f64,
}

/// How a pair's spectrum is made from its two components.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum PairSpectrum {
    /// The largest response over every direction in plan.
    #[default]
    MaximumDirection,
    /// The square root of the sum of the squares of the two components' spectra.
    Srss,
}

/// A history case: a linear modal history (`"modal"`) or a direct-integration history (`"direct"`, file format 5).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryCase {
    pub id: Id,
    #[serde(rename = "type")]
    pub kind: HistoryType,
    /// For direct integration or modal history: whether nonlinear laws act (`false` or missing: linear, every law at its effective stiffness).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonlinear: Option<bool>,
    /// For a nonlinear modal history: integration method (`"fast"` or missing).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    /// For direct integration: a nonlinear static case whose end state, loads and memory the history starts from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continue_from: Option<Id>,
    /// For direct integration: the mass source used (an id of `mass_sources`); missing = the model's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass_source: Option<Id>,
    /// The modal case whose modes it uses; missing = the first modal case (for a modal history, or when a direct history uses modal damping).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal: Option<Id>,
    /// For direct integration: geometric stiffness setting (`"none"` or `"p-delta"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<Geometry>,
    pub loads: Vec<HistoryLoad>,
    pub steps: OutputSteps,
    /// For direct integration: time-integration method and parameters (missing: Newmark average acceleration).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub integration: Option<Integration>,
    /// For direct integration: largest and smallest substep sizes (missing `max`: `steps.dt`; missing `min`: `max / 128`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub substeps: Option<Substeps>,
    /// For direct integration: relative equilibrium tolerance (missing: `1e-5`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<f64>,
    /// For a nonlinear direct history: how long a factor lives (missing: `"exact"`, today's policy).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub factor: Option<FactorPolicy>,
    /// For a nonlinear direct history: the iterations of a substep (part C3, not built yet).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iterations: Option<Iterations>,
    /// For a nonlinear direct history: the line search on the work of the unbalance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line_search: Option<LineSearch>,
    /// For a nonlinear direct history: what a substep that finds no balance at the smallest size does (missing:
    /// `"stop"`, today's behaviour).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_no_balance: Option<OnNoBalance>,
    /// For a nonlinear direct history that continues another history: what its functions' values at its start do
    /// (missing: `"balanced"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_value: Option<FirstValue>,
    #[serde(default, skip_serializing_if = "HistoryStart::is_rest")]
    pub start: HistoryStart,
    /// Missing: a constant ratio of 0.05 in every mode for a modal history; no damping for a direct history.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub damping: Option<HistoryDamping>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub output: Option<HistoryOutput>,
    /// Any other field: unknown names, refused.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

/// The kind of a history case.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HistoryType {
    /// Each mode of its modal case integrated exactly.
    Modal,
    /// Step-by-step direct integration of the equations of motion.
    Direct,
}

/// Time-integration scheme for direct integration.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "lowercase")]
pub enum Integration {
    /// Newmark average acceleration (defaults: gamma = 0.5, beta = 0.25).
    Newmark {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        gamma: Option<f64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        beta: Option<f64>,
    },
    /// Hilber-Hughes-Taylor alpha method (`-1/3 <= alpha <= 0`; gamma = 0.5 - alpha, beta = (1 - alpha)^2 / 4).
    Hht {
        #[serde(default)]
        alpha: f64,
    },
}

impl Integration {
    /// Returns `(gamma, beta, weight)` where `weight` is `1` for Newmark and `1 - alpha` for HHT.
    pub fn parameters(self) -> (f64, f64, f64) {
        match self {
            Integration::Newmark { gamma, beta } => {
                (gamma.unwrap_or(0.5), beta.unwrap_or(0.25), 1.0)
            }
            Integration::Hht { alpha } => {
                let gamma = 0.5 - alpha;
                let beta = 0.25 * (1.0 - alpha) * (1.0 - alpha);
                (gamma, beta, 1.0 - alpha)
            }
        }
    }
}

/// Substep bounds for direct integration.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Substeps {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
}

/// How long a nonlinear direct history keeps a factor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FactorPolicy {
    /// A new factor whenever the set of branches or a slope changes (today's policy).
    Exact,
    /// The last factor kept while the unbalance falls fast enough (part K0, not built yet).
    Kept,
}

#[derive(Deserialize)]
struct LineSearchFields {
    trials: Option<Control<i64>>,
    tolerance: Option<Control<f64>>,
    #[serde(flatten)]
    other: BTreeMap<String, serde_json::Value>,
}

impl From<LineSearchFields> for LineSearch {
    fn from(mut fields: LineSearchFields) -> Self {
        Self {
            trials: fields
                .trials
                .and_then(|v| v.read("trials", &mut fields.other)),
            tolerance: fields
                .tolerance
                .and_then(|v| v.read("tolerance", &mut fields.other)),
            other: fields.other,
        }
    }
}

/// A nonlinear direct history's line search. `trials` caps all trials including kinks (default 38).
/// Stop when the absolute work along the correction falls to `tolerance` times its starting
/// magnitude (strictly between 0 and 1; missing defaults to 0.1). `"off"` is refused.
/// Read as written, so the check names a malformed value or an unknown key.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "LineSearchFields")]
pub struct LineSearch {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trials: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<f64>,
    /// Invalid words or unknown names, checked on validation.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

/// What a nonlinear direct history does when a substep finds no balance at the smallest size: `"stop"` (the case
/// ends, today's behaviour; missing means the same), or carry on (part C7, not built yet). `"stop"` is written as
/// the word only.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    untagged,
    expecting = "on_no_balance is \"stop\" or {\"action\": \"carry\", \"limit\": a number, \"in_a_row\": a whole number}"
)]
pub enum OnNoBalance {
    Stop(NoBalanceStop),
    Carry(NoBalanceCarry),
}

/// The word `"stop"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoBalanceStop {
    Stop,
}

/// The word `"carry"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NoBalanceAction {
    Carry,
}

/// Carry on (part C7): at the smallest substep the best iterate is accepted when its unbalance is under `limit`
/// (above 0), and the case stops after `in_a_row` (1 or more) such substeps in a row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NoBalanceCarry {
    pub action: NoBalanceAction,
    pub limit: f64,
    pub in_a_row: i64,
    /// Any other field: unknown names, refused.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

/// Stiffness for Rayleigh damping of wall fibers and fiber-frame hinges in nonlinear direct histories.
/// A written value applies to both. Linear histories always use elastic stiffness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FiberDamping {
    Initial,
    Tangent,
}

/// How mesh-made frame hinges contribute to Rayleigh stiffness-proportional damping.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HingeDamping {
    Undamped,
    #[default]
    Initial,
    /// Condense the initial bending stiffness across both outer joints of the member.
    Member,
}

impl HingeDamping {
    pub fn is_initial(v: &Option<Self>) -> bool {
        matches!(v, None | Some(Self::Initial))
    }
    pub fn is_undamped(v: &Option<Self>) -> bool {
        matches!(v, Some(Self::Undamped))
    }
}

/// Rayleigh (mass- and stiffness-proportional) damping for direct integration, reusing [`Proportional`].
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RayleighDamping {
    #[serde(flatten)]
    pub proportional: Proportional,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_ratios: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<usize>,
    /// Missing uses initial stiffness for wall fibers and tangent stiffness for fiber-frame hinges.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fibers: Option<FiberDamping>,
    #[serde(default, skip_serializing_if = "HingeDamping::is_initial")]
    pub hinges: Option<HingeDamping>,
}

/// One load of a history case: a ground motion (`motion`, turned by `angle`), one ground acceleration
/// (`dir` X, Y or Z, as a spectrum load, with `function` and `scale`), or a load pattern times a function.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct HistoryLoad {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<Accel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub function: Option<Id>,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub scale: f64,
    /// Degrees about Z from the global axes (X and Y, and a motion's pair).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
    /// The load is `scale x f((t - arrival) / time_factor)`.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub arrival: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub time_factor: f64,
    /// A pattern load's loads, written here by `Model::with_patterns` (the mesh step then treats them like a
    /// load case's). Not for input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loads: Option<Box<LoadCase>>,
}

/// The output grid: `count` steps of `dt`, `count + 1` samples from t = 0.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct OutputSteps {
    pub count: usize,
    pub dt: f64,
}

/// What the functions of a history that continues another history do with their values at its start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FirstValue {
    /// The structure is taken as balanced under them: only the change from them acts.
    Balanced,
    /// They act from the start, as written.
    Applied,
}

/// How a history case starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HistoryStart {
    /// At rest (written by leaving the field out).
    #[default]
    Rest,
    /// In the state it ends in: the response repeats with the case's duration.
    Periodic,
}

impl HistoryStart {
    pub fn is_rest(&self) -> bool {
        *self == HistoryStart::Rest
    }
}

/// A history case's damping: by mode (`modal`), and Rayleigh (`rayleigh`) for direct integration.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HistoryDamping {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal: Option<ModalDamping>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rayleigh: Option<RayleighDamping>,
    /// Any other field: refused.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

/// Damping ratios by mode: exactly one of a constant `ratio`, straight lines against the period or the
/// frequency (`by_period`, `by_frequency`: (s or Hz, ratio), ends held), or proportional; then `overrides`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ModalDamping {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_period: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub by_frequency: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proportional: Option<Proportional>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub overrides: Vec<ModeRatio>,
    /// Direct integration only: cyclic frequency cap (Hz); modes strictly above this frequency receive no modal damping.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_frequency: Option<f64>,
}

/// Damping proportional to the mass and the stiffness: the ratio of a mode of circular frequency w is
/// mass / (2 w) + stiffness w / 2; given directly (`mass` in 1/s, `stiffness` in s), or by two `ratios` at two
/// `periods` or two `frequencies` (Hz).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Proportional {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stiffness: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub periods: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frequencies: Option<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratios: Option<[f64; 2]>,
}

/// One mode's own damping ratio (modes numbered from 1).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ModeRatio {
    pub mode: usize,
    pub ratio: f64,
}

/// What a history case keeps besides its histories and its maximum and minimum.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct HistoryOutput {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshots: Option<Snapshots>,
    /// For direct integration: result kinds kept in envelopes (`"primary"`, `"frames"`, `"shells"`, `"stories"`, `"piers"`, `"components"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub envelopes: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub histories: Option<serde_json::Value>,
}

impl HistoryCase {
    /// Direct integration permits seven halvings of the maximum unless a minimum is given.
    pub fn substep_bounds(&self) -> (f64, f64) {
        let max = self.substeps.and_then(|s| s.max).unwrap_or(self.steps.dt);
        let min = self.substeps.and_then(|s| s.min).unwrap_or(max / 128.0);
        (min, max)
    }

    /// Whether this history case runs nonlinearly (direct integration with `nonlinear: true`).
    pub fn is_nonlinear(&self) -> bool {
        self.kind == HistoryType::Direct && self.nonlinear == Some(true)
    }

    /// Whether this history case uses the fast modal method (modal history with `nonlinear: true`).
    pub fn is_fast(&self) -> bool {
        self.kind == HistoryType::Modal && self.nonlinear == Some(true)
    }

    /// Whether it continues another history case (not a static case, and not from rest).
    pub fn continues_history(&self, model: &super::Model) -> bool {
        self.continue_from
            .as_ref()
            .is_some_and(|id| model.history_cases.iter().any(|h| &h.id == id))
    }

    /// Whether its functions' values at its start are taken as balanced there, so that only the change from them
    /// acts: where it continues another history, unless `first_value` is `"applied"`.
    pub fn balances_first_value(&self, model: &super::Model) -> bool {
        self.first_value != Some(FirstValue::Applied) && self.continues_history(model)
    }

    /// Whether this history case needs a modal case (always for modal histories; for direct histories when
    /// `modal`, `damping.modal`, or `damping.rayleigh.period_ratios` is given).
    pub fn uses_modal(&self) -> bool {
        self.kind == HistoryType::Modal
            || self.modal.is_some()
            || self.damping.as_ref().is_some_and(|d| {
                d.modal.is_some()
                    || d.rayleigh
                        .as_ref()
                        .is_some_and(|r| r.period_ratios.is_some())
            })
    }
}

/// The steps whose displacements are kept: at the peak of each named monitor, and at the given times (the
/// nearest sample).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshots {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub at_peak_of: Vec<Id>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub times: Vec<f64>,
}

/// A buckling case: the factors on its loads at which the structure buckles, on its start stiffness (the
/// model's, the unstressed one, or the end tangent of the nonlinear static case named).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BucklingCase {
    pub id: Id,
    pub loads: Vec<PatternLoad>,
    #[serde(default = "six")]
    pub modes: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stiffness_from: Option<Id>,
    #[serde(default, skip_serializing_if = "CaseStiffness::is_model")]
    pub stiffness: CaseStiffness,
    /// Its patterns' loads times their factors, written here by `Model::with_patterns` (the mesh step then
    /// treats them like a load case's). Not for input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded: Option<Box<LoadCase>>,
}

fn six() -> usize {
    6
}
