//! Acceptance checks: usage ratios of links, frame hinges, and fiber walls,
//! story drifts, and residual drifts, per case and over record sets.
//!
//! Pure derived evaluation: takes the drawn model, the mesher's hinge-link map, and per-case results
//! gathered by the engine, and produces [`AcceptanceResults`]. Unknown to the solver.

use std::collections::{BTreeMap, HashMap, HashSet};

use osab_solver::model::acceptance::{FactorOn, ForceTarget};
use osab_solver::model::{
    AcceptanceAt, AcceptanceCheck, AcceptanceQuantity, AcceptanceStatistic, Area, AreaHinge,
    AreaSection, CapacityOver, FrameHinge, HingeBehaviour, HingeDirection, HingeEntry, HingeKind,
    HingeProperty, Id, LawKind, MaterialRule, Model, ResolvedFiberWall, RuleValue, StrainLimits,
    WallHingeAt,
};
use osab_solver::results::{ComponentValues, FiberExtreme, FiberWallValues, StoryDrift};
use serde::{Deserialize, Serialize};

/// A message: its `code` for a program, its text for a reader.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Remark {
    pub code: String,
    pub text: String,
}

impl Remark {
    pub fn new(code: &str, text: impl Into<String>) -> Self {
        Remark {
            code: code.into(),
            text: text.into(),
        }
    }
}

/// Resolved frame hinge target for a meshed `~hingeN` link.
#[derive(Debug, Clone)]
pub struct HingeTarget {
    pub frame: Id,
    pub hinge: usize,
    pub at: f64,
    pub property: Id,
    pub direction: String,
    /// Effective plastic-rotation limits by limit-state name (already scaled by yield rotation when
    /// `relative.rotation` is true).
    pub limits: BTreeMap<String, f64>,
}

/// Pier section forces at one story: `[P, V2, V3, T, M2, M3]` at top and bottom.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct PierForceData {
    pub story: String,
    pub pier: Id,
    pub top: [f64; 6],
    pub bottom: [f64; 6],
}

/// Link end forces at station 0: `[P, V2, V3, T, M2, M3]` (matching `U1..R3`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct LinkForceData {
    pub element: Id,
    pub forces: [f64; 6],
}

/// Frame station forces `[P, V2, V3, T, M2, M3]` per output station index, with member length
/// and each station's coordinate `x` along the member.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FrameForceData {
    pub element: Id,
    #[serde(default)]
    pub length: f64,
    #[serde(default)]
    pub station_x: Vec<f64>,
    pub stations: Vec<[f64; 6]>,
}

/// Summary of substeps carried without balance (`on_no_balance: "carry"`) during a direct history.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CarriedSubsteps {
    pub carried_substeps: usize,
    pub largest_unbalance: f64,
    pub energy_error: f64,
}

/// Parses C7 carried-substep warning notes from solver `Results.notes` or stored `summary.json`.
pub fn parse_carried_notes(notes: &[String]) -> HashMap<Id, CarriedSubsteps> {
    const PREFIX: &str = "Warning: history case ";
    const MID: &str = " substep(s) carried at the smallest substep without balance (on_no_balance \"carry\"), the largest relative unbalance ";
    const ENERGY: &str = "; energy error ";
    let mut out = HashMap::new();
    for note in notes {
        let Some(rest) = note.strip_prefix(PREFIX) else {
            continue;
        };
        let Some((left, right)) = rest.split_once(MID) else {
            continue;
        };
        let Some((case_id, count_s)) = left.rsplit_once(": ") else {
            continue;
        };
        let Ok(carried_substeps) = count_s.trim().parse::<usize>() else {
            continue;
        };
        if carried_substeps == 0 {
            continue;
        }
        let Some((unbal_s, after_unbal)) = right.split_once(ENERGY) else {
            continue;
        };
        let Ok(largest_unbalance) = unbal_s.trim().parse::<f64>() else {
            continue;
        };
        let err_s = after_unbal
            .split_once(" of an input of ")
            .map_or(after_unbal, |(a, _)| a);
        let Ok(energy_error) = err_s.trim().parse::<f64>() else {
            continue;
        };
        out.insert(
            Id(case_id.to_string()),
            CarriedSubsteps {
                carried_substeps,
                largest_unbalance,
                energy_error,
            },
        );
    }
    out
}

/// Per-case input data gathered by the engine from either a live `Results` or a `Stored` results folder.
#[derive(Debug, Clone, Default)]
pub struct CaseData {
    pub id: Id,
    pub is_combination: bool,
    /// True if the case completed (no `stopped` reason, and for a history case, reached its last step).
    pub finished: bool,
    /// For a case that did not finish: the last step number reached (when available).
    pub step_reached: Option<usize>,
    /// For a case that did not finish: the last time reached in seconds (for history cases).
    pub time_reached: Option<f64>,
    /// Optional stop reason from the solver.
    pub stopped: Option<String>,
    /// Summary of substeps carried without balance (`on_no_balance: "carry"`), when > 0.
    pub carried: Option<CarriedSubsteps>,
    /// Time per output step index (empty for static cases without time).
    pub step_times: Vec<f64>,
    /// Components from `Step::Max` (or the single step of a non-stepped case).
    pub components_max: Vec<ComponentValues>,
    /// Components from `Step::Min` (empty for a non-stepped case).
    pub components_min: Vec<ComponentValues>,
    /// Fiber wall values from `Step::Max` (or the single step of a non-stepped case).
    pub fiber_walls_max: Vec<FiberWallValues>,
    /// Fiber wall values from `Step::Min` (empty for a non-stepped case).
    pub fiber_walls_min: Vec<FiberWallValues>,
    /// Story drifts from `Step::Max` (or the single step of a non-stepped case).
    pub story_drifts_max: Vec<StoryDrift>,
    /// Story drifts from `Step::Min` (empty for a non-stepped case).
    pub story_drifts_min: Vec<StoryDrift>,
    /// Last-step snapshot story drifts for residual drift (`at: "end"`): `(step_number, time, story_drifts)`.
    pub end_story_drifts: Option<(usize, Option<f64>, Vec<StoryDrift>)>,
    /// Pier forces from `Step::Max` (or the single step of a non-stepped case).
    pub pier_forces_max: Vec<PierForceData>,
    /// Pier forces from `Step::Min` (empty for a non-stepped case).
    pub pier_forces_min: Vec<PierForceData>,
    /// Last-step snapshot pier forces (used for `F_g` when a continued case is a direct history).
    pub end_pier_forces: Option<Vec<PierForceData>>,
    /// Link forces from `Step::Max` (or the single step of a non-stepped case).
    pub link_forces_max: Vec<LinkForceData>,
    /// Link forces from `Step::Min` (empty for a non-stepped case).
    pub link_forces_min: Vec<LinkForceData>,
    /// Last-step snapshot link forces (used for `F_g` when a continued case is a direct history).
    pub end_link_forces: Option<Vec<LinkForceData>>,
    /// Frame station forces from `Step::Max` (or the single step of a non-stepped case).
    pub frame_forces_max: Vec<FrameForceData>,
    /// Frame station forces from `Step::Min` (empty for a non-stepped case).
    pub frame_forces_min: Vec<FrameForceData>,
    /// Last-step snapshot frame station forces (used for `F_g` when a continued case is a direct history).
    pub end_frame_forces: Option<Vec<FrameForceData>>,
}

/// Complete acceptance result for a model: named checks from `acceptance.checks`, unnamed per-case
/// component checks, status bands per record set referenced by a `components` check, and a top-level
/// summary when the model defines at least one acceptance check.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AcceptanceResults {
    /// Named checks from `model.acceptance.checks`, in the model's order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<CheckResult>,
    /// Per-case checks of every component (link direction or frame hinge) with limits, unnamed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<CaseAcceptance>,
    /// Component status bands per record set named by a `components` check's `over`.
    /// Omitted when the model has no `components` check.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bands: Vec<RecordSetBands>,
    /// Acceptance summary across all named checks, story drift profiles, and referenced records.
    /// Omitted when the model has no acceptance check.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<AcceptanceSummary>,
}

/// Top-level acceptance summary (A4): per-check counts and governing items, per-story drift profiles,
/// and per-record completion status.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct AcceptanceSummary {
    /// One summary row per check in `acceptance.checks`, in the model's order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub checks: Vec<CheckSummary>,
    /// Per-story drift profiles (set statistic and each record) for every `story_drift` check.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drift_profiles: Vec<DriftProfile>,
    /// Per-record completion status for every unique record referenced by `acceptance.checks`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<RecordSummary>,
}

/// Summary of one named acceptance check (and its limit state, when applicable).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckSummary {
    pub id: Id,
    pub quantity: AcceptanceQuantity,
    pub over: Id,
    pub statistic: AcceptanceStatistic,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<AcceptanceAt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_state: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force: Option<String>,
    pub status: CheckStatus,
    /// Only with `nothing_to_check`: why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Remark>,
    /// Number of evaluated rows in this check (0 when `did_not_finish` or `nothing_to_check`).
    pub total: usize,
    /// Number of rows with `usage_ratio > 1.0`.
    pub above_one: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub largest_ratio: Option<f64>,
    /// Governing row achieving `largest_ratio` (omitted when `did_not_finish` or no rows).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing: Option<GoverningItem>,
}

/// Governing component or target of an acceptance check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GoverningItem {
    /// Human-readable target identifier (e.g. `"Story1 X"`, `"L1 U1"`, `"F1 hinge 0 M3"`, `"W1 concrete -"`, `"pier P1 Story1 bottom V2"`).
    pub target: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hinge: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<Id>,
    pub demand: f64,
    pub usage_ratio: f64,
    pub governing_case: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_step: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_time: Option<f64>,
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<CarriedSubsteps>,
}

/// Story drift profile for one `story_drift` acceptance check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriftProfile {
    pub check: Id,
    pub over: Id,
    pub statistic: AcceptanceStatistic,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<AcceptanceAt>,
    pub limit: f64,
    pub status: CheckStatus,
    /// Per `(story, dir)` drift values: set statistic and each individual record.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stories: Vec<StoryDriftProfile>,
}

/// Set statistic and per-record drifts at one `(story, dir)` level.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StoryDriftProfile {
    pub story: String,
    pub dir: String,
    /// Set statistic (`mean` or `max` over records).
    pub demand: f64,
    pub usage_ratio: f64,
    pub governing_case: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_step: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_time: Option<f64>,
    /// Individual record drifts in the record set's item order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<RecordDriftValue>,
}

/// One record's scaled drift at a `(story, dir)` level.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordDriftValue {
    pub case: Id,
    pub demand: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time: Option<f64>,
}

/// Completion summary for one record referenced by `acceptance.checks`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordSummary {
    pub case: Id,
    pub finished: bool,
    pub status: CheckStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_reached: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_reached: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<CarriedSubsteps>,
}

/// Status bands for one record set referenced by one or more `components` checks.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordSetBands {
    /// Record-set (combination) id from `check.over`.
    pub over: Id,
    pub status: CheckStatus,
    /// Only with `nothing_to_check`: why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Remark>,
    /// Records in `over` that did not finish (non-empty iff `status == DidNotFinish`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unfinished: Vec<UnfinishedRecord>,
    /// Per-component status bands (empty when `status == DidNotFinish`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<ComponentBand>,
}

/// Status band reached by one component across a record set, per record and per set statistic.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComponentBand {
    pub kind: ComponentKind,
    /// Link id (for a link), frame id (for a frame hinge), or wall area id (for a fiber wall).
    pub element: Id,
    /// Hinge index on the frame (present only for a frame hinge).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hinge: Option<usize>,
    /// Hinge position on the frame clear length (present only for a frame hinge).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    /// Governing material id (present only for a fiber wall).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<Id>,
    pub direction: String,
    /// Sign of demand: `"+"` or `"-"` (present for a fiber wall, where tension and compression
    /// carry separate limits; omitted for links and frame hinges whose band is over both signs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign: Option<String>,
    /// Set-level band for each `statistic` used by `components` checks over this record set,
    /// in the order first used by `model.acceptance.checks`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub set: Vec<SetBand>,
    /// Per-record band reached, in the record set's item order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<RecordBand>,
}

/// Set-level status band for one statistic (`mean` or `max`) over a record set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SetBand {
    pub statistic: AcceptanceStatistic,
    /// Last limit state in `model.limit_states` order with `demand / limit >= 1.0`, or `None` if below all.
    pub band: Option<Id>,
    /// Aggregated demand (`mean` or `max` of per-record peak demands).
    pub demand: f64,
    /// Governing record (record with the largest peak demand).
    pub governing_case: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_step: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_time: Option<f64>,
    /// Governing fiber index (1-based; present only for a fiber wall when governing demand > 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fiber: Option<usize>,
    /// Governing fiber position along the wall axis about wall centre (fiber wall only, demand > 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
}

/// Per-record status band for one component in one record of a record set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecordBand {
    pub case: Id,
    /// Last limit state in `model.limit_states` order with `demand / limit >= 1.0`, or `None` if below all.
    pub band: Option<Id>,
    /// Scaled peak demand in this record.
    pub demand: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_step: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_time: Option<f64>,
    /// Governing fiber index (1-based; present only for a fiber wall when demand > 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fiber: Option<usize>,
    /// Governing fiber position along the wall axis about wall centre (fiber wall only, demand > 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
}

/// Outcome of a check or per-case evaluation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Ok,
    /// The records finished, but nothing in the model has a limit the check could compare: it says nothing about the
    /// structure.
    NothingToCheck,
    Stopped,
    DidNotFinish,
}

/// A record in a record set that did not finish.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UnfinishedRecord {
    pub case: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_reached: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_reached: Option<f64>,
    pub message: String,
}

/// Result of one named check from `model.acceptance.checks`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CheckResult {
    pub id: Id,
    pub quantity: AcceptanceQuantity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<AcceptanceAt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit_state: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub force: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gamma: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phi: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub factor_on: Option<FactorOn>,
    pub over: Id,
    pub statistic: AcceptanceStatistic,
    pub status: CheckStatus,
    /// Only with `nothing_to_check`: why.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<Remark>,
    /// Largest usage ratio across the check's rows (None when `did_not_finish` or `nothing_to_check`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub largest_ratio: Option<f64>,
    /// Count of rows with `usage_ratio > 1.0` (strictly above 1).
    pub above_one: usize,
    /// Records in `over` that did not finish (non-empty iff `status == DidNotFinish`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub unfinished: Vec<UnfinishedRecord>,
    /// Drift rows (for `quantity == StoryDrift`, empty when `did_not_finish`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub drifts: Vec<DriftRatio>,
    /// Component rows (for `quantity == Components`, empty when `did_not_finish`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<ComponentRatio>,
    /// Force-controlled rows (for `quantity == Force`, empty when `did_not_finish`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub forces: Vec<ForceRatio>,
}

/// Kind of target in a force-controlled acceptance check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForceTargetKind {
    Pier,
    Link,
    Frame,
}

/// Per-record force demand in one row of a force-controlled check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForceRecordDemand {
    pub case: Id,
    pub max: f64,
    pub min: f64,
    pub demand: f64,
    pub usage_ratio: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_step: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_time: Option<f64>,
}

/// One force-controlled acceptance row (pier at story, link direction, or frame station).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ForceRatio {
    pub kind: ForceTargetKind,
    /// Pier id, link id, or frame id.
    pub element: Id,
    /// Story id (present only for a pier).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub story: Option<String>,
    /// Cut location `"top"` or `"bottom"` (present only for a pier).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<AcceptanceAt>,
    /// Output station index (present only for a frame).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub station: Option<usize>,
    /// Station coordinate along the frame from end i (present for a frame when known).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub x: Option<f64>,
    /// Hinge library entry id (present only for `quantity: "capacity"` rows).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property: Option<Id>,
    /// Force name (`P`, `V2`, `V3`, `T`, `M2`, `M3`) or link direction (`U1`..`R3`).
    pub force: String,
    /// Gravity force `F_g` at the end of the continued case (signed).
    pub gravity: f64,
    /// Factored set demand (`mean` or `max` over records with `gamma` and `factor_on`).
    pub demand: f64,
    /// Nominal capacity `F_n`.
    pub capacity: f64,
    /// `demand / (phi * capacity)`.
    pub usage_ratio: f64,
    pub exceeds: bool,
    pub governing_case: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_step: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_time: Option<f64>,
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<CarriedSubsteps>,
    /// Per-record demands in the record set's item order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub records: Vec<ForceRecordDemand>,
}

/// One story-drift row (peak or residual) of a drift acceptance check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DriftRatio {
    pub story: String,
    pub dir: String,
    pub node: Id,
    pub demand: f64,
    pub limit: f64,
    pub usage_ratio: f64,
    pub exceeds: bool,
    pub governing_case: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_step: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_time: Option<f64>,
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<CarriedSubsteps>,
}

/// Whether a component row belongs to a plastic link, a frame hinge, or a fiber wall.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentKind {
    Link,
    Hinge,
    WallFiber,
}

/// One component acceptance row: per component, sign (`"+"` / `"-"`), and limit state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ComponentRatio {
    pub kind: ComponentKind,
    /// Link id (for a link), frame id (for a frame hinge), or wall area id (for a fiber wall).
    pub element: Id,
    /// Hinge index on the frame (present only for a frame hinge).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hinge: Option<usize>,
    /// Hinge position on the frame clear length (present only for a frame hinge).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<f64>,
    /// Governing fiber index (1-based, matching `fiber.<n>` in `components`; present only for a fiber wall when demand > 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fiber: Option<usize>,
    /// Governing fiber position along the wall horizontal axis about wall centre (present only for a fiber wall when demand > 0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub position: Option<f64>,
    /// Governing material id (present only for a fiber wall).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<Id>,
    pub direction: String,
    /// Sign of demand: `"+"` or `"-"`.
    pub sign: String,
    pub limit_state: Id,
    pub demand: f64,
    pub limit: f64,
    pub usage_ratio: f64,
    pub exceeds: bool,
    /// True for informational rows (concrete fiber tension): sets no status band and is excluded
    /// from `above_one`, `largest_ratio`, and governing summary counts.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub information: bool,
    pub governing_case: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_step: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing_time: Option<f64>,
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<CarriedSubsteps>,
}

/// Unnamed per-case component acceptance check (every component with limits).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseAcceptance {
    pub case: Id,
    pub status: CheckStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step_reached: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_reached: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(flatten, default, skip_serializing_if = "Option::is_none")]
    pub carried: Option<CarriedSubsteps>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub largest_ratio: Option<f64>,
    pub above_one: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<ComponentRatio>,
}

/// Whether `model` has any acceptance checks or component limits to evaluate.
pub fn has_acceptance_inputs(model: &Model) -> bool {
    if model
        .acceptance
        .as_ref()
        .is_some_and(|a| !a.checks.is_empty())
    {
        return true;
    }
    if model
        .link_properties
        .iter()
        .any(|p| p.nonlinear.values().any(|l| !l.limits.is_empty()))
    {
        return true;
    }
    if model.hinge_properties.iter().any(|p| !p.limits.is_empty()) {
        return true;
    }
    has_wall_fiber_limits(model)
}

fn wall_fiber_materials(
    model: &Model,
    area: &Area,
    section: &AreaSection,
) -> Vec<(&'static str, Id)> {
    let mut out: Vec<(&'static str, Id)> = Vec::new();
    let mut push_unique = |dir: &'static str, mat_id: &Id| {
        if !out.iter().any(|(d, id)| *d == dir && id == mat_id) {
            out.push((dir, mat_id.clone()));
        }
    };
    if area.reinforced(section) {
        let concrete_id = area
            .wall_reinforcement
            .as_ref()
            .and_then(|r| r.concrete.as_ref())
            .or_else(|| {
                section
                    .wall_reinforcement
                    .as_ref()
                    .and_then(|r| r.concrete.as_ref())
            });
        let steel_id = area
            .wall_reinforcement
            .as_ref()
            .and_then(|r| r.steel.as_ref())
            .or_else(|| {
                section
                    .wall_reinforcement
                    .as_ref()
                    .and_then(|r| r.steel.as_ref())
            });
        if let Some(id) = concrete_id {
            push_unique("concrete", id);
        }
        if let Some(id) = steel_id {
            push_unique("steel", id);
        }
        return out;
    }
    for h in model.effective_area_hinges(area, section) {
        let Some(entry) = model.hinge_entry(&h.property) else {
            continue;
        };
        if entry.kind() != HingeKind::FiberWall || entry.is_capacity() {
            continue;
        }
        let Ok(resolved) = model.resolve_fiber_wall_entry(entry, section) else {
            continue;
        };
        match resolved {
            ResolvedFiberWall::Even {
                concrete, steel, ..
            } => {
                push_unique("concrete", &concrete);
                push_unique("steel", &steel);
            }
            ResolvedFiberWall::Listed { fibers, .. } => {
                for f in &fibers {
                    let is_conc = model
                        .material(&f.material)
                        .and_then(|m| m.nonlinear.as_ref())
                        .is_some_and(|n| n.hysteresis == MaterialRule::Concrete);
                    push_unique(if is_conc { "concrete" } else { "steel" }, &f.material);
                }
            }
        }
    }
    out
}

fn has_wall_fiber_limits(model: &Model) -> bool {
    for area in &model.areas {
        let Some(section) = model.area_sections.iter().find(|s| s.id == area.section) else {
            continue;
        };
        for (_, mat_id) in wall_fiber_materials(model, area, section) {
            if model
                .material(&mat_id)
                .and_then(|m| m.nonlinear.as_ref())
                .and_then(|n| n.limits.as_ref())
                .is_some_and(|l| !l.is_empty())
            {
                return true;
            }
        }
    }
    false
}

/// Builds the resolved [`HingeTarget`] map from the drawn model and the mesher's `~hingeN -> (frame, idx)` map.
pub fn resolve_hinge_targets(
    model: &Model,
    hinge_links: &BTreeMap<Id, (Id, usize)>,
) -> BTreeMap<Id, HingeTarget> {
    let mut out = BTreeMap::new();
    for (link_id, (frame_id, hinge_idx)) in hinge_links {
        let Some(frame) = model.frames.iter().find(|f| f.id == *frame_id) else {
            continue;
        };
        let Some(assign) = frame.hinges.get(*hinge_idx) else {
            continue;
        };
        let Some(prop) = model
            .hinge_properties
            .iter()
            .find(|p| p.id == assign.property)
        else {
            continue;
        };
        let rot_scale = if prop.relative.rotation {
            prop.effective_yield_rotation(assign.yield_values)
                .unwrap_or(1.0)
        } else {
            1.0
        };
        let limits = prop
            .limits
            .iter()
            .map(|(k, &v)| (k.clone(), v * rot_scale))
            .collect();
        out.insert(
            link_id.clone(),
            HingeTarget {
                frame: frame_id.clone(),
                hinge: *hinge_idx,
                at: assign.at,
                property: prop.id.clone(),
                direction: prop.direction.link_direction().to_string(),
                limits,
            },
        );
    }
    out
}

/// Descriptor of a component (user plastic link direction, meshed frame hinge, or fiber wall
/// material) that has limits.
struct ComponentSpec {
    kind: ComponentKind,
    /// Analysis element id in `CaseResults.components` or `CaseResults.fiber_walls`
    /// (user link id, `~hingeN`, or wall area id).
    result_element: Id,
    /// Drawn element id (user link id, frame id, or wall area id).
    element: Id,
    hinge: Option<usize>,
    at: Option<f64>,
    material: Option<Id>,
    direction: String,
    /// True when this fiber-wall spec uses a material with `concrete` nonlinear hysteresis.
    concrete_hysteresis: bool,
    /// Positive-magnitude limits `(limit_state, pos_limit, neg_limit)` in `limit_states` order.
    limits: Vec<(Id, Option<f64>, Option<f64>)>,
}

impl ComponentSpec {
    fn is_information(&self, sign: &str) -> bool {
        self.kind == ComponentKind::WallFiber && self.concrete_hysteresis && sign == "+"
    }
}

fn collect_component_specs(
    model: &Model,
    hinge_targets: &BTreeMap<Id, HingeTarget>,
) -> Vec<ComponentSpec> {
    let ls_order: Vec<&Id> = model.limit_states.iter().map(|s| &s.id).collect();
    let ordered_limits = |map: &BTreeMap<String, f64>| -> Vec<(Id, Option<f64>, Option<f64>)> {
        let mut out = Vec::new();
        for ls in &ls_order {
            if let Some(&v) = map.get(ls.0.as_str()) {
                out.push(((*ls).clone(), Some(v), Some(v)));
            }
        }
        out
    };
    let ordered_strain_limits =
        |map: &BTreeMap<Id, StrainLimits>| -> Vec<(Id, Option<f64>, Option<f64>)> {
            let mut out = Vec::new();
            for ls in &ls_order {
                if let Some(lim) = map.get(*ls) {
                    let pos = lim.tension;
                    let neg = lim.compression.map(|c| -c);
                    if pos.is_some() || neg.is_some() {
                        out.push(((*ls).clone(), pos, neg));
                    }
                }
            }
            out
        };

    let mut specs = Vec::new();

    // 1. User plastic links with limits, in the model's link order.
    for link in &model.links {
        let Some(prop_id) = &link.property else {
            continue;
        };
        let Some(prop) = model.link_property(prop_id) else {
            continue;
        };
        for (dir, law) in &prop.nonlinear {
            if law.law != LawKind::Plastic || law.limits.is_empty() {
                continue;
            }
            let limits = ordered_limits(&law.limits);
            if limits.is_empty() {
                continue;
            }
            specs.push(ComponentSpec {
                kind: ComponentKind::Link,
                result_element: link.id.clone(),
                element: link.id.clone(),
                hinge: None,
                at: None,
                material: None,
                direction: dir.clone(),
                concrete_hysteresis: false,
                limits,
            });
        }
    }

    // 2. Frame hinges with limits, in frame and hinge order.
    let mut rev_hinges: HashMap<(&Id, usize), &Id> = HashMap::new();
    for (link_id, target) in hinge_targets {
        rev_hinges.insert((&target.frame, target.hinge), link_id);
    }
    for frame in &model.frames {
        for (idx, _assign) in frame.hinges.iter().enumerate() {
            let Some(&link_id) = rev_hinges.get(&(&frame.id, idx)) else {
                continue;
            };
            let Some(target) = hinge_targets.get(link_id) else {
                continue;
            };
            if target.limits.is_empty() {
                continue;
            }
            let limits = ordered_limits(&target.limits);
            if limits.is_empty() {
                continue;
            }
            specs.push(ComponentSpec {
                kind: ComponentKind::Hinge,
                result_element: link_id.clone(),
                element: target.frame.clone(),
                hinge: Some(target.hinge),
                at: Some(target.at),
                material: None,
                direction: target.direction.clone(),
                concrete_hysteresis: false,
                limits,
            });
        }
    }

    // 3. Reinforced fiber walls whose concrete or steel material defines strain limits, in area order.
    for area in &model.areas {
        let Some(section) = model.area_sections.iter().find(|s| s.id == area.section) else {
            continue;
        };
        for (dir, mat_id) in wall_fiber_materials(model, area, section) {
            let Some(nl_mat) = model.material(&mat_id).and_then(|m| m.nonlinear.as_ref()) else {
                continue;
            };
            let Some(limits_map) = nl_mat.limits.as_ref() else {
                continue;
            };
            if limits_map.is_empty() {
                continue;
            }
            let limits = ordered_strain_limits(limits_map);
            if limits.is_empty() {
                continue;
            }
            specs.push(ComponentSpec {
                kind: ComponentKind::WallFiber,
                result_element: area.id.clone(),
                element: area.id.clone(),
                hinge: None,
                at: None,
                material: Some(mat_id),
                direction: dir.to_string(),
                concrete_hysteresis: nl_mat.hysteresis == MaterialRule::Concrete,
                limits,
            });
        }
    }

    specs
}

fn unfinished_message(case: &Id, time_reached: Option<f64>, step_reached: Option<usize>) -> String {
    match (time_reached, step_reached) {
        (Some(t), _) => format!("Record {case} did not finish (at {t} s)."),
        (None, Some(s)) => format!("Case {case} did not finish (at step {s})."),
        (None, None) => format!("Case {case} did not finish."),
    }
}

fn stopped_case_message(
    case: &Id,
    time_reached: Option<f64>,
    step_reached: Option<usize>,
    reason: Option<&str>,
) -> String {
    let where_str = match (time_reached, step_reached) {
        (Some(t), Some(s)) => format!(" at step {s} ({t} s)"),
        (Some(t), None) => format!(" at {t} s"),
        (None, Some(s)) => format!(" at step {s}"),
        (None, None) => String::new(),
    };
    match reason {
        Some(r) if !r.is_empty() => format!("Case {case} stopped{where_str}: {r}"),
        _ => format!("Case {case} stopped{where_str}."),
    }
}

fn find_component<'a>(
    spec: &ComponentSpec,
    list: &'a [ComponentValues],
) -> Option<&'a ComponentValues> {
    list.iter()
        .find(|c| c.element == spec.result_element && c.direction == spec.direction)
}

/// Extracts `(pos_demand, pos_step, pos_fiber, neg_demand, neg_step, neg_fiber)` for one component
/// from a single case.
/// For a link, uses `deformation` (`steps[0]`); for a hinge, uses `plastic` (`steps[2]`);
/// for a fiber wall, uses extreme tension (`"+"`) and compression (`"-"`) strain of its material
/// (`concrete_tension` `steps[3]` / `concrete_compression` `steps[2]`, or `steel_tension` `steps[5]` /
/// `steel_compression` `steps[4]`), clearing `step` when the extreme fell between output samples.
#[allow(clippy::type_complexity)]
fn component_demands(
    spec: &ComponentSpec,
    case: &CaseData,
) -> (
    f64,
    Option<usize>,
    Option<FiberExtreme>,
    f64,
    Option<usize>,
    Option<FiberExtreme>,
) {
    if spec.kind == ComponentKind::WallFiber {
        let w_max = case
            .fiber_walls_max
            .iter()
            .find(|w| w.element == spec.result_element);
        let w_min = case
            .fiber_walls_min
            .iter()
            .find(|w| w.element == spec.result_element);
        let is_steel = spec.direction == "steel";
        let (ten_slot, cmp_slot) = if is_steel { (3, 2) } else { (1, 0) };
        let (v_ten, s_ten, g_ten) = match w_max.or(w_min) {
            Some(w) => {
                let v = if is_steel {
                    w.steel_tension
                } else {
                    w.concrete_tension
                };
                let between = w.between_steps.is_some_and(|b| b[ten_slot]);
                let s = if between {
                    None
                } else {
                    w.steps.map(|st| st[ten_slot + 2])
                };
                let g = w.governing.and_then(|gv| gv[ten_slot]);
                (v, s, g)
            }
            None => (0.0, None, None),
        };
        let (v_comp, s_comp, g_comp) = match w_min.or(w_max) {
            Some(w) => {
                let v = if is_steel {
                    w.steel_compression
                } else {
                    w.concrete_compression
                };
                let between = w.between_steps.is_some_and(|b| b[cmp_slot]);
                let s = if between {
                    None
                } else {
                    w.steps.map(|st| st[cmp_slot + 2])
                };
                let g = w.governing.and_then(|gv| gv[cmp_slot]);
                (v, s, g)
            }
            None => (0.0, None, None),
        };
        let pos = if v_ten > 0.0 { v_ten } else { 0.0 };
        let pos_step = if v_ten > 0.0 { s_ten } else { None };
        let pos_gov = if v_ten > 0.0 { g_ten } else { None };
        let neg = if v_comp < 0.0 { -v_comp } else { 0.0 };
        let neg_step = if v_comp < 0.0 { s_comp } else { None };
        let neg_gov = if v_comp < 0.0 { g_comp } else { None };
        return (pos, pos_step, pos_gov, neg, neg_step, neg_gov);
    }

    let val_and_step = |cv: &ComponentValues| match spec.kind {
        ComponentKind::Link => (cv.deformation, cv.steps.map(|s| s[0])),
        ComponentKind::Hinge => (cv.plastic, cv.steps.map(|s| s[2])),
        ComponentKind::WallFiber => unreachable!(),
    };

    let c_max = find_component(spec, &case.components_max);
    let c_min = find_component(spec, &case.components_min);

    match (c_max, c_min) {
        (Some(hi), Some(lo)) => {
            let (v_hi, s_hi) = val_and_step(hi);
            let (v_lo, s_lo) = val_and_step(lo);
            let pos = if v_hi > 0.0 { v_hi } else { 0.0 };
            let pos_step = if v_hi > 0.0 { s_hi } else { None };
            let neg = if v_lo < 0.0 { -v_lo } else { 0.0 };
            let neg_step = if v_lo < 0.0 { s_lo } else { None };
            (pos, pos_step, None, neg, neg_step, None)
        }
        (Some(only), None) => {
            let (v, s) = val_and_step(only);
            if v > 0.0 {
                (v, s, None, 0.0, None, None)
            } else if v < 0.0 {
                (0.0, None, None, -v, s, None)
            } else {
                (0.0, None, None, 0.0, None, None)
            }
        }
        (None, Some(only)) => {
            let (v, s) = val_and_step(only);
            if v > 0.0 {
                (v, s, None, 0.0, None, None)
            } else if v < 0.0 {
                (0.0, None, None, -v, s, None)
            } else {
                (0.0, None, None, 0.0, None, None)
            }
        }
        (None, None) => (0.0, None, None, 0.0, None, None),
    }
}

fn step_time(case: &CaseData, step: Option<usize>) -> Option<f64> {
    step.and_then(|k| case.step_times.get(k).copied())
}

/// A case also carries the loads of the case it continues (listed earlier): when that one did not reach its
/// end, this one counts as stopped too, although it reached its own end.
fn with_continued(model: &Model, mut cases: Vec<CaseData>) -> Vec<CaseData> {
    let statics = model
        .load_cases
        .iter()
        .filter_map(|c| Some((&c.id, c.nonlinear.as_ref()?.continue_from.as_ref()?)));
    let histories = model
        .history_cases
        .iter()
        .filter_map(|h| Some((&h.id, h.continue_from.as_ref()?)));
    for (id, before) in statics.chain(histories) {
        let Some(b) = cases.iter().find(|c| &c.id == before && !c.finished) else {
            continue;
        };
        let why = match &b.stopped {
            Some(r) if r.starts_with("it continues ") => r.clone(),
            Some(r) => format!("it continues {before}, which stopped ({r})"),
            None => format!("it continues {before}, which did not reach its end"),
        };
        if let Some(c) = cases.iter_mut().find(|c| &c.id == id && c.finished) {
            c.finished = false;
            c.stopped = Some(why);
        }
    }
    cases
}

/// Evaluates all named acceptance checks (`model.acceptance.checks`) and unnamed per-case component checks.
pub fn evaluate(
    model: &Model,
    hinge_targets: &BTreeMap<Id, HingeTarget>,
    cases: Vec<CaseData>,
) -> Result<AcceptanceResults, String> {
    let cases = with_continued(model, cases);
    let specs = collect_component_specs(model, hinge_targets);
    let case_map: HashMap<&Id, &CaseData> = cases.iter().map(|c| (&c.id, c)).collect();

    // 1. Named acceptance checks.
    let mut check_results = Vec::new();
    if let Some(acc) = &model.acceptance {
        for check in &acc.checks {
            check_results.push(evaluate_check(model, check, &specs, &case_map)?);
        }
    }

    // 2. Unnamed per-case component checks (for every non-combination case when any component has limits).
    // A case that stopped still reports ratios over the steps it reached, marked `stopped` with its reason.
    let mut case_results = Vec::new();
    if !specs.is_empty() {
        for case in &cases {
            if case.is_combination {
                continue;
            }
            if let Some(why) = osab_solver::results::combine::not_run_why(case.stopped.as_deref()) {
                case_results.push(CaseAcceptance {
                    case: case.id.clone(),
                    status: CheckStatus::Stopped,
                    step_reached: None,
                    time_reached: None,
                    message: Some(format!("Case {} was not run: {why}.", case.id)),
                    carried: case.carried,
                    largest_ratio: None,
                    above_one: 0,
                    components: Vec::new(),
                });
                continue;
            }
            let mut rows = Vec::new();
            for spec in &specs {
                let (pos, pos_step, pos_gov, neg, neg_step, neg_gov) =
                    component_demands(spec, case);
                for (sign, demand, step, gov) in
                    [("+", pos, pos_step, pos_gov), ("-", neg, neg_step, neg_gov)]
                {
                    let time = step_time(case, step);
                    for &(ref ls, pos_lim, neg_lim) in &spec.limits {
                        let Some(limit) = (if sign == "+" { pos_lim } else { neg_lim }) else {
                            continue;
                        };
                        let ratio = demand / limit;
                        rows.push(ComponentRatio {
                            kind: spec.kind,
                            element: spec.element.clone(),
                            hinge: spec.hinge,
                            at: spec.at,
                            fiber: gov.map(|g| g.fiber),
                            position: gov.map(|g| g.position),
                            material: spec.material.clone(),
                            direction: spec.direction.clone(),
                            sign: sign.to_string(),
                            limit_state: ls.clone(),
                            demand,
                            limit,
                            usage_ratio: ratio,
                            exceeds: ratio > 1.0,
                            information: spec.is_information(sign),
                            governing_case: case.id.clone(),
                            governing_step: step,
                            governing_time: time,
                            carried: case.carried,
                        });
                    }
                }
            }
            let largest_ratio = rows
                .iter()
                .filter(|r| !r.information)
                .map(|r| r.usage_ratio)
                .fold(None, |acc: Option<f64>, v| {
                    Some(acc.map_or(v, |a| a.max(v)))
                });
            let above_one = rows.iter().filter(|r| !r.information && r.exceeds).count();
            let (status, step_reached, time_reached, message) = if case.finished {
                // Rows for information alone compare nothing.
                let status = match largest_ratio {
                    Some(_) => CheckStatus::Ok,
                    None => CheckStatus::NothingToCheck,
                };
                (status, None, None, None)
            } else {
                (
                    CheckStatus::Stopped,
                    case.step_reached,
                    case.time_reached,
                    Some(stopped_case_message(
                        &case.id,
                        case.time_reached,
                        case.step_reached,
                        case.stopped.as_deref(),
                    )),
                )
            };
            case_results.push(CaseAcceptance {
                case: case.id.clone(),
                status,
                step_reached,
                time_reached,
                message,
                carried: case.carried,
                largest_ratio,
                above_one,
                components: rows,
            });
        }
    }

    // 3. Status bands per record set named by a `components` check's `over`.
    let bands = evaluate_bands(model, &specs, &case_map);

    // 4. Summary across all named checks, drift profiles, and referenced records.
    let summary = evaluate_summary(model, &check_results, &case_map);

    Ok(AcceptanceResults {
        checks: check_results,
        cases: case_results,
        bands,
        summary,
    })
}

fn record_drift_at(
    story: &str,
    dir: &str,
    is_end: bool,
    scale: f64,
    cd: &CaseData,
) -> (f64, Option<usize>, Option<f64>) {
    if is_end {
        if let Some((end_step, end_time, ref list)) = cd.end_story_drifts {
            if let Some(s) = list.iter().find(|x| x.story == story && x.dir == dir) {
                (scale * s.drift.abs(), Some(end_step), end_time)
            } else {
                (0.0, Some(end_step), end_time)
            }
        } else {
            (0.0, None, None)
        }
    } else {
        let hi = cd
            .story_drifts_max
            .iter()
            .find(|x| x.story == story && x.dir == dir);
        let lo = cd
            .story_drifts_min
            .iter()
            .find(|x| x.story == story && x.dir == dir);
        match (hi, lo) {
            (Some(a), Some(b)) => (scale * a.drift.max(b.drift), None, None),
            (Some(a), None) => (scale * a.drift, None, None),
            (None, Some(b)) => (scale * b.drift, None, None),
            (None, None) => (0.0, None, None),
        }
    }
}

fn governing_for_check(chk: &CheckResult) -> Option<GoverningItem> {
    if chk.status != CheckStatus::Ok {
        return None;
    }
    match chk.quantity {
        AcceptanceQuantity::StoryDrift => {
            let best = chk
                .drifts
                .iter()
                .fold(None, |acc: Option<&DriftRatio>, r| {
                    if acc.is_none_or(|a| r.usage_ratio > a.usage_ratio) {
                        Some(r)
                    } else {
                        acc
                    }
                })?;
            Some(GoverningItem {
                target: format!("{} {}", best.story, best.dir),
                element: Some(best.node.clone()),
                story: Some(best.story.clone()),
                direction: Some(best.dir.clone()),
                sign: None,
                hinge: None,
                material: None,
                demand: best.demand,
                usage_ratio: best.usage_ratio,
                governing_case: best.governing_case.clone(),
                governing_step: best.governing_step,
                governing_time: best.governing_time,
                carried: best.carried,
            })
        }
        AcceptanceQuantity::Components => {
            let best = chk.components.iter().filter(|r| !r.information).fold(
                None,
                |acc: Option<&ComponentRatio>, r| {
                    if acc.is_none_or(|a| r.usage_ratio > a.usage_ratio) {
                        Some(r)
                    } else {
                        acc
                    }
                },
            )?;
            let target = match best.kind {
                ComponentKind::Link => {
                    format!("{} {} ({})", best.element, best.direction, best.sign)
                }
                ComponentKind::Hinge => format!(
                    "{} hinge {} {} ({})",
                    best.element,
                    best.hinge.unwrap_or(0),
                    best.direction,
                    best.sign
                ),
                ComponentKind::WallFiber => {
                    format!("{} {} ({})", best.element, best.direction, best.sign)
                }
            };
            Some(GoverningItem {
                target,
                element: Some(best.element.clone()),
                story: None,
                direction: Some(best.direction.clone()),
                sign: Some(best.sign.clone()),
                hinge: best.hinge,
                material: best.material.clone(),
                demand: best.demand,
                usage_ratio: best.usage_ratio,
                governing_case: best.governing_case.clone(),
                governing_step: best.governing_step,
                governing_time: best.governing_time,
                carried: best.carried,
            })
        }
        AcceptanceQuantity::Force | AcceptanceQuantity::Capacity => {
            let best = chk
                .forces
                .iter()
                .fold(None, |acc: Option<&ForceRatio>, r| {
                    if acc.is_none_or(|a| r.usage_ratio > a.usage_ratio) {
                        Some(r)
                    } else {
                        acc
                    }
                })?;
            let target = match best.kind {
                ForceTargetKind::Pier => {
                    let at_s = match best.at.unwrap_or(AcceptanceAt::Bottom) {
                        AcceptanceAt::Top => "top",
                        AcceptanceAt::Bottom => "bottom",
                        AcceptanceAt::End => "end",
                    };
                    format!(
                        "pier {} {} {} {}",
                        best.element,
                        best.story.as_deref().unwrap_or(""),
                        at_s,
                        best.force
                    )
                }
                ForceTargetKind::Link => format!("link {} {}", best.element, best.force),
                ForceTargetKind::Frame => format!(
                    "frame {} station {} {}",
                    best.element,
                    best.station.unwrap_or(0),
                    best.force
                ),
            };
            Some(GoverningItem {
                target,
                element: Some(best.element.clone()),
                story: best.story.clone(),
                direction: Some(best.force.clone()),
                sign: None,
                hinge: None,
                material: None,
                demand: best.demand,
                usage_ratio: best.usage_ratio,
                governing_case: best.governing_case.clone(),
                governing_step: best.governing_step,
                governing_time: best.governing_time,
                carried: best.carried,
            })
        }
    }
}

fn evaluate_summary(
    model: &Model,
    check_results: &[CheckResult],
    case_map: &HashMap<&Id, &CaseData>,
) -> Option<AcceptanceSummary> {
    if check_results.is_empty() {
        return None;
    }

    let mut checks = Vec::with_capacity(check_results.len());
    let mut drift_profiles = Vec::new();
    let mut seen_records: Vec<Id> = Vec::new();
    let mut records = Vec::new();

    for chk in check_results {
        let total = match chk.quantity {
            AcceptanceQuantity::StoryDrift => chk.drifts.len(),
            AcceptanceQuantity::Components => {
                chk.components.iter().filter(|r| !r.information).count()
            }
            AcceptanceQuantity::Force | AcceptanceQuantity::Capacity => chk.forces.len(),
        };
        checks.push(CheckSummary {
            id: chk.id.clone(),
            quantity: chk.quantity,
            over: chk.over.clone(),
            statistic: chk.statistic,
            at: chk.at,
            limit_state: chk.limit_state.clone(),
            force: chk.force.clone(),
            status: chk.status,
            why: chk.why.clone(),
            total,
            above_one: chk.above_one,
            largest_ratio: chk.largest_ratio,
            governing: governing_for_check(chk),
        });

        let combo = model.load_combinations.iter().find(|c| c.id == chk.over);

        // Collect per-story drift profiles for every story_drift check.
        if chk.quantity == AcceptanceQuantity::StoryDrift {
            let is_end = chk.at == Some(AcceptanceAt::End);
            let mut stories = Vec::with_capacity(chk.drifts.len());
            if chk.status == CheckStatus::Ok {
                let rec_items: Vec<(f64, &CaseData)> = combo
                    .map(|c| {
                        c.items
                            .iter()
                            .filter_map(|item| {
                                let cid = item.case.as_ref().or(item.combo.as_ref())?;
                                let &cd = case_map.get(cid)?;
                                Some((item.scale.abs(), cd))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                for d in &chk.drifts {
                    let per_rec = rec_items
                        .iter()
                        .map(|&(scale, cd)| {
                            let (demand, step, time) =
                                record_drift_at(&d.story, &d.dir, is_end, scale, cd);
                            RecordDriftValue {
                                case: cd.id.clone(),
                                demand,
                                step,
                                time,
                            }
                        })
                        .collect();
                    stories.push(StoryDriftProfile {
                        story: d.story.clone(),
                        dir: d.dir.clone(),
                        demand: d.demand,
                        usage_ratio: d.usage_ratio,
                        governing_case: d.governing_case.clone(),
                        governing_step: d.governing_step,
                        governing_time: d.governing_time,
                        records: per_rec,
                    });
                }
            }
            drift_profiles.push(DriftProfile {
                check: chk.id.clone(),
                over: chk.over.clone(),
                statistic: chk.statistic,
                at: chk.at,
                limit: chk.limit.unwrap_or(1.0),
                status: chk.status,
                stories,
            });
        }

        // Collect unique referenced records in order of first appearance.
        if let Some(combo) = combo {
            for item in &combo.items {
                let Some(case_id) = item.case.as_ref().or(item.combo.as_ref()) else {
                    continue;
                };
                if seen_records.contains(case_id) {
                    continue;
                }
                seen_records.push(case_id.clone());
                if let Some(&cd) = case_map.get(case_id) {
                    if cd.finished {
                        records.push(RecordSummary {
                            case: cd.id.clone(),
                            finished: true,
                            status: CheckStatus::Ok,
                            step_reached: None,
                            time_reached: None,
                            message: None,
                            carried: cd.carried,
                        });
                    } else {
                        records.push(RecordSummary {
                            case: cd.id.clone(),
                            finished: false,
                            status: CheckStatus::DidNotFinish,
                            step_reached: cd.step_reached,
                            time_reached: cd.time_reached,
                            message: Some(unfinished_message(
                                &cd.id,
                                cd.time_reached,
                                cd.step_reached,
                            )),
                            carried: cd.carried,
                        });
                    }
                } else {
                    records.push(RecordSummary {
                        case: case_id.clone(),
                        finished: false,
                        status: CheckStatus::DidNotFinish,
                        step_reached: None,
                        time_reached: None,
                        message: Some(unfinished_message(case_id, None, None)),
                        carried: None,
                    });
                }
            }
        }
    }

    Some(AcceptanceSummary {
        checks,
        drift_profiles,
        records,
    })
}

/// Returns the last limit state in `limits` (already in `model.limit_states` order) whose usage
/// ratio `demand / limit` is at least `1.0`, or `None` when below every defined limit.
fn band_for_demand(demand: f64, limits: &[(Id, f64)]) -> Option<Id> {
    let mut reached: Option<Id> = None;
    for (ls, limit) in limits {
        if demand / limit >= 1.0 {
            reached = Some(ls.clone());
        }
    }
    reached
}

fn evaluate_bands(
    model: &Model,
    specs: &[ComponentSpec],
    case_map: &HashMap<&Id, &CaseData>,
) -> Vec<RecordSetBands> {
    let Some(acc) = &model.acceptance else {
        return Vec::new();
    };
    // Collect unique record sets (`over`) referenced by `components` checks, preserving order,
    // along with each distinct `statistic` used by those checks on that record set.
    let mut sets: Vec<(Id, Vec<AcceptanceStatistic>)> = Vec::new();
    for check in &acc.checks {
        if check.quantity != AcceptanceQuantity::Components {
            continue;
        }
        if let Some((_, stats)) = sets.iter_mut().find(|(over, _)| *over == check.over) {
            if !stats.contains(&check.statistic) {
                stats.push(check.statistic);
            }
        } else {
            sets.push((check.over.clone(), vec![check.statistic]));
        }
    }
    if sets.is_empty() {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(sets.len());
    for (over, stats) in sets {
        let combo = model.load_combinations.iter().find(|c| c.id == over);
        let mut records: Vec<(f64, &CaseData)> = Vec::new();
        let mut unfinished = Vec::new();
        if let Some(combo) = combo {
            for item in &combo.items {
                let Some(case_id) = item.case.as_ref().or(item.combo.as_ref()) else {
                    continue;
                };
                if let Some(&cd) = case_map.get(case_id) {
                    if !cd.finished {
                        unfinished.push(UnfinishedRecord {
                            case: cd.id.clone(),
                            step_reached: cd.step_reached,
                            time_reached: cd.time_reached,
                            message: unfinished_message(&cd.id, cd.time_reached, cd.step_reached),
                        });
                    } else {
                        records.push((item.scale.abs(), cd));
                    }
                } else {
                    unfinished.push(UnfinishedRecord {
                        case: case_id.clone(),
                        step_reached: None,
                        time_reached: None,
                        message: unfinished_message(case_id, None, None),
                    });
                }
            }
        }

        if !unfinished.is_empty() {
            out.push(RecordSetBands {
                over,
                status: CheckStatus::DidNotFinish,
                why: None,
                unfinished,
                components: Vec::new(),
            });
            continue;
        }

        let mut components = Vec::new();
        if !records.is_empty() {
            let n = records.len() as f64;
            for spec in specs {
                if spec.kind == ComponentKind::WallFiber {
                    for sign in ["+", "-"] {
                        if spec.is_information(sign) {
                            continue;
                        }
                        let limits: Vec<(Id, f64)> = spec
                            .limits
                            .iter()
                            .filter_map(|(ls, pos, neg)| {
                                let lim = if sign == "+" { *pos } else { *neg }?;
                                Some((ls.clone(), lim))
                            })
                            .collect();
                        if limits.is_empty() {
                            continue;
                        }
                        let mut rec_bands = Vec::with_capacity(records.len());
                        let mut sum = 0.0;
                        let mut best_val = f64::NEG_INFINITY;
                        let mut best_case = Id::default();
                        let mut best_step = None;
                        let mut best_time = None;
                        let mut best_gov: Option<FiberExtreme> = None;

                        for &(scale, cd) in &records {
                            let (pos, pos_step, pos_gov, neg, neg_step, neg_gov) =
                                component_demands(spec, cd);
                            let (raw, step, gov) = if sign == "+" {
                                (pos, pos_step, pos_gov)
                            } else {
                                (neg, neg_step, neg_gov)
                            };
                            let val = scale * raw;
                            let time = step_time(cd, step);
                            rec_bands.push(RecordBand {
                                case: cd.id.clone(),
                                band: band_for_demand(val, &limits),
                                demand: val,
                                governing_step: step,
                                governing_time: time,
                                fiber: gov.map(|g| g.fiber),
                                position: gov.map(|g| g.position),
                            });
                            sum += val;
                            if val > best_val {
                                best_val = val;
                                best_case = cd.id.clone();
                                best_step = step;
                                best_time = time;
                                best_gov = gov;
                            }
                        }

                        let set_bands = stats
                            .iter()
                            .map(|&stat| {
                                let demand = match stat {
                                    AcceptanceStatistic::Mean => sum / n,
                                    AcceptanceStatistic::Max => best_val.max(0.0),
                                };
                                SetBand {
                                    statistic: stat,
                                    band: band_for_demand(demand, &limits),
                                    demand,
                                    governing_case: best_case.clone(),
                                    governing_step: best_step,
                                    governing_time: best_time,
                                    fiber: best_gov.map(|g| g.fiber),
                                    position: best_gov.map(|g| g.position),
                                }
                            })
                            .collect();

                        components.push(ComponentBand {
                            kind: spec.kind,
                            element: spec.element.clone(),
                            hinge: None,
                            at: None,
                            material: spec.material.clone(),
                            direction: spec.direction.clone(),
                            sign: Some(sign.to_string()),
                            set: set_bands,
                            records: rec_bands,
                        });
                    }
                } else {
                    // Link or frame hinge: symmetric limits across "+" and "-", peak over both signs.
                    let limits: Vec<(Id, f64)> = spec
                        .limits
                        .iter()
                        .filter_map(|(ls, pos, neg)| {
                            let lim = pos.or(*neg)?;
                            Some((ls.clone(), lim))
                        })
                        .collect();
                    if limits.is_empty() {
                        continue;
                    }
                    let mut rec_bands = Vec::with_capacity(records.len());
                    let mut sum = 0.0;
                    let mut best_val = f64::NEG_INFINITY;
                    let mut best_case = Id::default();
                    let mut best_step = None;
                    let mut best_time = None;

                    for &(scale, cd) in &records {
                        let (pos, pos_step, _, neg, neg_step, _) = component_demands(spec, cd);
                        let pos_v = scale * pos;
                        let neg_v = scale * neg;
                        let (val, step) = if neg_v > pos_v {
                            (neg_v, neg_step)
                        } else {
                            (pos_v, pos_step)
                        };
                        let time = step_time(cd, step);
                        rec_bands.push(RecordBand {
                            case: cd.id.clone(),
                            band: band_for_demand(val, &limits),
                            demand: val,
                            governing_step: step,
                            governing_time: time,
                            fiber: None,
                            position: None,
                        });
                        sum += val;
                        if val > best_val {
                            best_val = val;
                            best_case = cd.id.clone();
                            best_step = step;
                            best_time = time;
                        }
                    }

                    let set_bands = stats
                        .iter()
                        .map(|&stat| {
                            let demand = match stat {
                                AcceptanceStatistic::Mean => sum / n,
                                AcceptanceStatistic::Max => best_val.max(0.0),
                            };
                            SetBand {
                                statistic: stat,
                                band: band_for_demand(demand, &limits),
                                demand,
                                governing_case: best_case.clone(),
                                governing_step: best_step,
                                governing_time: best_time,
                                fiber: None,
                                position: None,
                            }
                        })
                        .collect();

                    components.push(ComponentBand {
                        kind: spec.kind,
                        element: spec.element.clone(),
                        hinge: spec.hinge,
                        at: spec.at,
                        material: None,
                        direction: spec.direction.clone(),
                        sign: None,
                        set: set_bands,
                        records: rec_bands,
                    });
                }
            }
        }

        let why = components.is_empty().then(|| {
            if records.is_empty() {
                no_records()
            } else if specs.is_empty() {
                Remark::new("no-limits", "no component has a limit")
            } else {
                information_only()
            }
        });
        out.push(RecordSetBands {
            over,
            status: ended(&why),
            why,
            unfinished: Vec::new(),
            components,
        });
    }
    out
}

fn evaluate_check(
    model: &Model,
    check: &AcceptanceCheck,
    specs: &[ComponentSpec],
    case_map: &HashMap<&Id, &CaseData>,
) -> Result<CheckResult, String> {
    let combo = model.load_combinations.iter().find(|c| c.id == check.over);

    let needs_end_snapshot =
        check.quantity == AcceptanceQuantity::StoryDrift && check.at == Some(AcceptanceAt::End);
    let mut records: Vec<(f64, &CaseData)> = Vec::new();
    let mut signed_records: Vec<(f64, &CaseData)> = Vec::new();
    let mut unfinished = Vec::new();
    if let Some(combo) = combo {
        for item in &combo.items {
            let Some(case_id) = item.case.as_ref().or(item.combo.as_ref()) else {
                continue;
            };
            if let Some(&cd) = case_map.get(case_id) {
                if !cd.finished {
                    unfinished.push(UnfinishedRecord {
                        case: cd.id.clone(),
                        step_reached: cd.step_reached,
                        time_reached: cd.time_reached,
                        message: unfinished_message(&cd.id, cd.time_reached, cd.step_reached),
                    });
                } else if needs_end_snapshot && cd.end_story_drifts.is_none() {
                    unfinished.push(UnfinishedRecord {
                        case: cd.id.clone(),
                        step_reached: None,
                        time_reached: None,
                        message: format!(
                            "Record {}: no snapshot at the record's end; run the case again.",
                            cd.id
                        ),
                    });
                } else {
                    records.push((item.scale.abs(), cd));
                    signed_records.push((item.scale, cd));
                }
            } else {
                unfinished.push(UnfinishedRecord {
                    case: case_id.clone(),
                    step_reached: None,
                    time_reached: None,
                    message: unfinished_message(case_id, None, None),
                });
            }
        }
    }

    // For a force or capacity check, the continued gravity case must also be present and finished.
    let mut gravity_cd: Option<&CaseData> = None;
    if matches!(
        check.quantity,
        AcceptanceQuantity::Force | AcceptanceQuantity::Capacity
    ) && unfinished.is_empty()
    {
        let grav_id = combo.and_then(|c| {
            c.items.iter().find_map(|item| {
                let cid = item.case.as_ref().or(item.combo.as_ref())?;
                model
                    .history_cases
                    .iter()
                    .find(|h| h.id == *cid)
                    .and_then(|h| h.continue_from.as_ref())
            })
        });
        if let Some(gid) = grav_id {
            if let Some(&gcd) = case_map.get(gid) {
                if !gcd.finished {
                    unfinished.push(UnfinishedRecord {
                        case: gcd.id.clone(),
                        step_reached: gcd.step_reached,
                        time_reached: gcd.time_reached,
                        message: unfinished_message(&gcd.id, gcd.time_reached, gcd.step_reached),
                    });
                } else {
                    gravity_cd = Some(gcd);
                }
            } else {
                unfinished.push(UnfinishedRecord {
                    case: gid.clone(),
                    step_reached: None,
                    time_reached: None,
                    message: unfinished_message(gid, None, None),
                });
            }
        }
    }

    if !unfinished.is_empty() {
        return Ok(CheckResult {
            id: check.id.clone(),
            quantity: check.quantity,
            at: check.at,
            limit_state: check.limit_state.clone(),
            limit: check.limit,
            force: check.force.clone(),
            gamma: check.gamma,
            phi: check.phi,
            factor_on: check.factor_on,
            over: check.over.clone(),
            statistic: check.statistic,
            status: CheckStatus::DidNotFinish,
            why: None,
            largest_ratio: None,
            above_one: 0,
            unfinished,
            drifts: Vec::new(),
            components: Vec::new(),
            forces: Vec::new(),
        });
    }

    let mut result = match check.quantity {
        AcceptanceQuantity::StoryDrift => {
            let limit = check.limit.unwrap_or(1.0);
            let drifts = evaluate_drift_check(check, limit, &records);
            let largest_ratio = drifts
                .iter()
                .map(|r| r.usage_ratio)
                .fold(None, |acc: Option<f64>, v| {
                    Some(acc.map_or(v, |a| a.max(v)))
                });
            let above_one = drifts.iter().filter(|r| r.exceeds).count();
            CheckResult {
                id: check.id.clone(),
                quantity: check.quantity,
                at: check.at,
                limit_state: None,
                limit: Some(limit),
                force: None,
                gamma: None,
                phi: None,
                factor_on: None,
                over: check.over.clone(),
                statistic: check.statistic,
                status: CheckStatus::Ok,
                why: None,
                largest_ratio,
                above_one,
                unfinished: Vec::new(),
                drifts,
                components: Vec::new(),
                forces: Vec::new(),
            }
        }
        AcceptanceQuantity::Components => {
            let ls = check.limit_state.as_ref().expect("validated limit_state");
            let components = evaluate_components_check(check, ls, specs, &records);
            let largest_ratio = components
                .iter()
                .filter(|r| !r.information)
                .map(|r| r.usage_ratio)
                .fold(None, |acc: Option<f64>, v| {
                    Some(acc.map_or(v, |a| a.max(v)))
                });
            let above_one = components
                .iter()
                .filter(|r| !r.information && r.exceeds)
                .count();
            CheckResult {
                id: check.id.clone(),
                quantity: check.quantity,
                at: None,
                limit_state: Some(ls.clone()),
                limit: None,
                force: None,
                gamma: None,
                phi: None,
                factor_on: None,
                over: check.over.clone(),
                statistic: check.statistic,
                status: CheckStatus::Ok,
                why: None,
                largest_ratio,
                above_one,
                unfinished: Vec::new(),
                drifts: Vec::new(),
                components,
                forces: Vec::new(),
            }
        }
        AcceptanceQuantity::Force => {
            let gamma = check.gamma.unwrap_or(1.0);
            let phi = check.phi.unwrap_or(1.0);
            let factor_on = check.factor_on.unwrap_or_default();
            let forces = match gravity_cd {
                Some(gcd) => {
                    evaluate_force_check(check, gamma, phi, factor_on, gcd, &signed_records)
                        .map_err(|e| format!("acceptance check {}: {e}", check.id))?
                }
                None => Vec::new(),
            };
            let largest_ratio = forces
                .iter()
                .map(|r| r.usage_ratio)
                .fold(None, |acc: Option<f64>, v| {
                    Some(acc.map_or(v, |a| a.max(v)))
                });
            let above_one = forces.iter().filter(|r| r.exceeds).count();
            CheckResult {
                id: check.id.clone(),
                quantity: check.quantity,
                at: check.at,
                limit_state: None,
                limit: None,
                force: check.force.clone(),
                gamma: Some(gamma),
                phi: Some(phi),
                factor_on: Some(factor_on),
                over: check.over.clone(),
                statistic: check.statistic,
                status: CheckStatus::Ok,
                why: None,
                largest_ratio,
                above_one,
                unfinished: Vec::new(),
                drifts: Vec::new(),
                components: Vec::new(),
                forces,
            }
        }
        AcceptanceQuantity::Capacity => {
            let gamma = check.gamma.unwrap_or(1.0);
            let phi = check.phi.unwrap_or(1.0);
            let factor_on = check.factor_on.unwrap_or_default();
            let forces = match gravity_cd {
                Some(gcd) => evaluate_capacity_check(
                    model,
                    check,
                    gamma,
                    phi,
                    factor_on,
                    gcd,
                    &signed_records,
                )
                .map_err(|e| format!("acceptance check {}: {e}", check.id))?,
                None => Vec::new(),
            };
            let largest_ratio = forces
                .iter()
                .map(|r| r.usage_ratio)
                .fold(None, |acc: Option<f64>, v| {
                    Some(acc.map_or(v, |a| a.max(v)))
                });
            let above_one = forces.iter().filter(|r| r.exceeds).count();
            CheckResult {
                id: check.id.clone(),
                quantity: check.quantity,
                at: None,
                limit_state: None,
                limit: None,
                force: None,
                gamma: Some(gamma),
                phi: Some(phi),
                factor_on: Some(factor_on),
                over: check.over.clone(),
                statistic: check.statistic,
                status: CheckStatus::Ok,
                why: None,
                largest_ratio,
                above_one,
                unfinished: Vec::new(),
                drifts: Vec::new(),
                components: Vec::new(),
                forces,
            }
        }
    };
    if result.largest_ratio.is_none() {
        result.why = Some(if records.is_empty() {
            no_records()
        } else {
            nothing_to_check(model, &result)
        });
        result.status = ended(&result.why);
    }
    Ok(result)
}

/// How an evaluation of finished records ended: with values, or without one for this reason.
fn ended(why: &Option<Remark>) -> CheckStatus {
    match why {
        None => CheckStatus::Ok,
        Some(_) => CheckStatus::NothingToCheck,
    }
}

fn no_records() -> Remark {
    Remark::new("no-records", "the record set has no records")
}

/// Limits of concrete in tension alone count nowhere.
fn information_only() -> Remark {
    Remark::new(
        "information-only-limits",
        "only concrete in tension has a limit, which is for information only",
    )
}

/// Why a check over finished records has no ratio that counts.
fn nothing_to_check(model: &Model, check: &CheckResult) -> Remark {
    match check.quantity {
        AcceptanceQuantity::Components => {
            let of = check.limit_state.as_ref().expect("validated limit_state");
            if check.components.is_empty() {
                Remark::new("no-limit", format!("no component has a limit for {of}"))
            } else {
                let text = format!(
                    "only concrete in tension has a limit for {of}, which is for information only"
                );
                Remark::new("information-only", text)
            }
        }
        _ if model.stories.is_empty() => Remark::new("no-stories", "the model has no stories"),
        AcceptanceQuantity::StoryDrift => {
            Remark::new("no-drifts", "the results have no story drifts")
        }
        AcceptanceQuantity::Force | AcceptanceQuantity::Capacity => {
            Remark::new("no-forces", "the results have no force to compare")
        }
    }
}

fn force_component_index(name: &str) -> Option<usize> {
    match name {
        "P" | "U1" => Some(0),
        "V2" | "U2" => Some(1),
        "V3" | "U3" => Some(2),
        "T" | "R1" => Some(3),
        "M2" | "R2" => Some(4),
        "M3" | "R3" => Some(5),
        _ => None,
    }
}

fn pier_force_in(
    rows: &[PierForceData],
    pier: &Id,
    story: &str,
    at: AcceptanceAt,
    idx: usize,
) -> Result<f64, String> {
    rows.iter()
        .find(|p| p.pier == *pier && p.story == story)
        .map(|p| match at {
            AcceptanceAt::Top => p.top[idx],
            AcceptanceAt::Bottom | AcceptanceAt::End => p.bottom[idx],
        })
        .ok_or_else(|| format!("pier {pier} at story {story}: no pier forces found"))
}

fn link_force_in(
    case: &CaseData,
    is_min: bool,
    link: &Id,
    direction: &str,
    idx: usize,
) -> Result<(f64, Option<usize>), String> {
    let comps = if is_min {
        &case.components_min
    } else {
        &case.components_max
    };
    if let Some(c) = comps
        .iter()
        .find(|c| c.element == *link && c.direction == direction)
    {
        return Ok((c.force, c.steps.map(|s| s[1])));
    }
    let links = if is_min {
        &case.link_forces_min
    } else {
        &case.link_forces_max
    };
    Ok((link_force_of(links, link, idx)?, None))
}

fn link_force_of(rows: &[LinkForceData], link: &Id, idx: usize) -> Result<f64, String> {
    rows.iter()
        .find(|l| l.element == *link)
        .map(|l| l.forces[idx])
        .ok_or_else(|| format!("link {link}: no link forces found"))
}

fn link_gravity_force(
    grav: &CaseData,
    link: &Id,
    direction: &str,
    idx: usize,
) -> Result<f64, String> {
    if let Some(end_links) = &grav.end_link_forces {
        return link_force_of(end_links, link, idx);
    }
    if let Some(c) = grav
        .components_max
        .iter()
        .find(|c| c.element == *link && c.direction == direction)
    {
        return Ok(c.force);
    }
    link_force_of(&grav.link_forces_max, link, idx)
}

/// The force at a station of a frame, counted from 0 at its end i.
fn frame_force_in(
    rows: &[FrameForceData],
    frame: &Id,
    station: usize,
    idx: usize,
) -> Result<f64, String> {
    let found = rows
        .iter()
        .find(|f| f.element == *frame && !f.stations.is_empty());
    let Some(f) = found else {
        return Err(format!("frame {frame}: no frame forces found"));
    };
    f.stations.get(station).map(|s| s[idx]).ok_or_else(|| {
        let last = f.stations.len() - 1;
        format!("frame {frame}: no station {station}: it has the stations 0 to {last}")
    })
}

type ForceRecordPeak<'a> = (&'a CaseData, f64, Option<usize>, f64, Option<usize>);

#[allow(clippy::too_many_arguments)]
fn compute_force_row(
    kind: ForceTargetKind,
    element: Id,
    story: Option<String>,
    at: Option<AcceptanceAt>,
    station: Option<usize>,
    force: String,
    f_g: f64,
    capacity: f64,
    gamma: f64,
    phi: f64,
    factor_on: FactorOn,
    statistic: AcceptanceStatistic,
    per_record: Vec<ForceRecordPeak<'_>>,
) -> ForceRatio {
    let denom = phi * capacity;
    let n = per_record.len() as f64;
    let mut e_pos_vals = Vec::with_capacity(per_record.len());
    let mut e_neg_vals = Vec::with_capacity(per_record.len());
    let mut abs_peak_vals = Vec::with_capacity(per_record.len());
    let mut rec_rows = Vec::with_capacity(per_record.len());

    let mut gov_case = per_record
        .first()
        .map(|r| r.0.id.clone())
        .unwrap_or_else(|| Id(String::new()));
    let mut gov_step: Option<usize> = None;
    let mut gov_time: Option<f64> = None;
    let mut gov_carried = per_record.first().and_then(|r| r.0.carried);
    let mut gov_ratio = -1.0_f64;

    for (cd, r_max, s_max, r_min, s_min) in per_record {
        let e_pos_r = r_max - f_g;
        let e_neg_r = f_g - r_min;
        e_pos_vals.push(e_pos_r);
        e_neg_vals.push(e_neg_r);
        let peak_r = r_max.abs().max(r_min.abs());
        abs_peak_vals.push(peak_r);

        let (demand_r, step_r) = match factor_on {
            FactorOn::Earthquake => {
                let d_pos = (f_g + gamma * e_pos_r).abs();
                let d_neg = (f_g - gamma * e_neg_r).abs();
                if d_pos >= d_neg {
                    (d_pos, s_max)
                } else {
                    (d_neg, s_min)
                }
            }
            FactorOn::Total => {
                let step = if r_max.abs() >= r_min.abs() {
                    s_max
                } else {
                    s_min
                };
                (gamma * peak_r, step)
            }
        };
        let ratio_r = demand_r / denom;
        let time_r = step_time(cd, step_r);
        if ratio_r > gov_ratio {
            gov_ratio = ratio_r;
            gov_case = cd.id.clone();
            gov_step = step_r;
            gov_time = time_r;
            gov_carried = cd.carried;
        }
        rec_rows.push(ForceRecordDemand {
            case: cd.id.clone(),
            max: r_max,
            min: r_min,
            demand: demand_r,
            usage_ratio: ratio_r,
            governing_step: step_r,
            governing_time: time_r,
        });
    }

    let reduce = |vals: &[f64]| -> f64 {
        if vals.is_empty() {
            return 0.0;
        }
        match statistic {
            AcceptanceStatistic::Mean => vals.iter().sum::<f64>() / n,
            AcceptanceStatistic::Max => vals.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        }
    };

    let demand = match factor_on {
        FactorOn::Earthquake => {
            let e_pos = reduce(&e_pos_vals);
            let e_neg = reduce(&e_neg_vals);
            (f_g + gamma * e_pos).abs().max((f_g - gamma * e_neg).abs())
        }
        FactorOn::Total => gamma * reduce(&abs_peak_vals),
    };
    let usage_ratio = demand / denom;

    ForceRatio {
        kind,
        element,
        story,
        at,
        station,
        x: None,
        property: None,
        force,
        gravity: f_g,
        demand,
        capacity,
        usage_ratio,
        exceeds: usage_ratio > 1.0,
        governing_case: gov_case,
        governing_step: gov_step,
        governing_time: gov_time,
        carried: gov_carried,
        records: rec_rows,
    }
}

fn scale_max_min(
    scale: f64,
    raw_max: f64,
    s_max: Option<usize>,
    raw_min: f64,
    s_min: Option<usize>,
) -> (f64, Option<usize>, f64, Option<usize>) {
    if scale >= 0.0 {
        (scale * raw_max, s_max, scale * raw_min, s_min)
    } else {
        (scale * raw_min, s_min, scale * raw_max, s_max)
    }
}

fn evaluate_force_check(
    check: &AcceptanceCheck,
    gamma: f64,
    phi: f64,
    factor_on: FactorOn,
    grav: &CaseData,
    records: &[(f64, &CaseData)],
) -> Result<Vec<ForceRatio>, String> {
    if records.is_empty() {
        return Ok(Vec::new());
    }
    let mut rows = Vec::new();

    // 1. Pier capacity list.
    if !check.piers.is_empty() {
        let force_name = check.force.as_deref().unwrap_or("V2");
        let idx = force_component_index(force_name).unwrap_or(1);
        let at = check.at.unwrap_or(AcceptanceAt::Bottom);
        let grav_piers = grav
            .end_pier_forces
            .as_deref()
            .unwrap_or(&grav.pier_forces_max);

        for row in &check.piers {
            let Some(capacity) = row.capacity.as_value() else {
                continue;
            };
            let f_g = pier_force_in(grav_piers, &row.pier, &row.story, at, idx)?;
            let per_record = records
                .iter()
                .map(|&(scale, cd)| {
                    let raw_max =
                        pier_force_in(&cd.pier_forces_max, &row.pier, &row.story, at, idx)?;
                    let raw_min = if cd.pier_forces_min.is_empty() {
                        raw_max
                    } else {
                        pier_force_in(&cd.pier_forces_min, &row.pier, &row.story, at, idx)?
                    };
                    let (r_max, s_max, r_min, s_min) =
                        scale_max_min(scale, raw_max, None, raw_min, None);
                    Ok((cd, r_max, s_max, r_min, s_min))
                })
                .collect::<Result<Vec<_>, String>>()?;
            rows.push(compute_force_row(
                ForceTargetKind::Pier,
                row.pier.clone(),
                Some(row.story.clone()),
                Some(at),
                None,
                force_name.to_string(),
                f_g,
                capacity,
                gamma,
                phi,
                factor_on,
                check.statistic,
                per_record,
            ));
        }
    }

    // 2. Explicit targets (links, frames).
    for target in &check.targets {
        match target {
            ForceTarget::Link {
                link,
                direction,
                capacity,
            } => {
                let Some(cap) = capacity.as_value() else {
                    continue;
                };
                let idx = force_component_index(direction).unwrap_or(0);
                let f_g = link_gravity_force(grav, link, direction, idx)?;
                let per_record = records
                    .iter()
                    .map(|&(scale, cd)| {
                        let (raw_max, s_max) = link_force_in(cd, false, link, direction, idx)?;
                        let (raw_min, s_min) =
                            if cd.components_min.is_empty() && cd.link_forces_min.is_empty() {
                                (raw_max, s_max)
                            } else {
                                link_force_in(cd, true, link, direction, idx)?
                            };
                        let (r_max, smx, r_min, smn) =
                            scale_max_min(scale, raw_max, s_max, raw_min, s_min);
                        Ok((cd, r_max, smx, r_min, smn))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                rows.push(compute_force_row(
                    ForceTargetKind::Link,
                    link.clone(),
                    None,
                    None,
                    None,
                    direction.clone(),
                    f_g,
                    cap,
                    gamma,
                    phi,
                    factor_on,
                    check.statistic,
                    per_record,
                ));
            }
            ForceTarget::Frame {
                frame,
                station,
                force,
                capacity,
            } => {
                let Some(cap) = capacity.as_value() else {
                    continue;
                };
                let idx = force_component_index(force).unwrap_or(0);
                let grav_frames = grav
                    .end_frame_forces
                    .as_deref()
                    .unwrap_or(&grav.frame_forces_max);
                let f_g = frame_force_in(grav_frames, frame, *station, idx)?;
                let per_record = records
                    .iter()
                    .map(|&(scale, cd)| {
                        let raw_max = frame_force_in(&cd.frame_forces_max, frame, *station, idx)?;
                        let raw_min = if cd.frame_forces_min.is_empty() {
                            raw_max
                        } else {
                            frame_force_in(&cd.frame_forces_min, frame, *station, idx)?
                        };
                        let (r_max, smx, r_min, smn) =
                            scale_max_min(scale, raw_max, None, raw_min, None);
                        Ok((cd, r_max, smx, r_min, smn))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let mut row = compute_force_row(
                    ForceTargetKind::Frame,
                    frame.clone(),
                    None,
                    None,
                    Some(*station),
                    force.clone(),
                    f_g,
                    cap,
                    gamma,
                    phi,
                    factor_on,
                    check.statistic,
                    per_record,
                );
                row.x = grav_frames
                    .iter()
                    .find(|f| f.element == *frame)
                    .and_then(|f| f.station_x.get(*station).copied())
                    .or_else(|| {
                        records.iter().find_map(|(_, cd)| {
                            cd.frame_forces_max
                                .iter()
                                .find(|f| f.element == *frame)
                                .and_then(|f| f.station_x.get(*station).copied())
                        })
                    });
                rows.push(row);
            }
            ForceTarget::Wall { .. } => {
                // Refused during validation ("wall area shear: not built yet").
            }
        }
    }

    Ok(rows)
}

fn capacity_entry_info(entry: HingeEntry<'_>) -> Option<(HingeDirection, f64, CapacityOver)> {
    if !entry.is_capacity() {
        return None;
    }
    match entry {
        HingeEntry::Property(p) => {
            let cap = match &p.capacity {
                Some(RuleValue::Typed(v)) if v.is_finite() && *v > 0.0 => *v,
                _ => return None,
            };
            Some((p.direction, cap, p.over.unwrap_or_default()))
        }
        HingeEntry::Rule(r) => {
            let dir = r.direction?;
            let cap = match &r.capacity {
                Some(RuleValue::Typed(v)) if v.is_finite() && *v > 0.0 => *v,
                _ => return None,
            };
            Some((dir, cap, r.over.unwrap_or_default()))
        }
    }
}

fn story_of_area(model: &Model, area: &Area) -> Option<String> {
    if model.stories.is_empty() {
        return None;
    }
    let top_z = area
        .nodes
        .iter()
        .filter_map(|id| model.node(id).map(|n| n.z))
        .fold(f64::NEG_INFINITY, f64::max);
    if !top_z.is_finite() {
        return None;
    }
    let tol = 1e-3 / model.units.metres();
    for st in &model.stories {
        if st.z >= top_z - tol {
            return Some(st.id.0.clone());
        }
    }
    model.stories.last().map(|s| s.id.0.clone())
}

fn evaluate_capacity_check(
    model: &Model,
    check: &AcceptanceCheck,
    gamma: f64,
    phi: f64,
    factor_on: FactorOn,
    grav: &CaseData,
    records: &[(f64, &CaseData)],
) -> Result<Vec<ForceRatio>, String> {
    if records.is_empty() {
        return Ok(Vec::new());
    }
    let mut rows = Vec::new();
    let grav_piers = grav
        .end_pier_forces
        .as_deref()
        .unwrap_or(&grav.pier_forces_max);
    let grav_frames = grav
        .end_frame_forces
        .as_deref()
        .unwrap_or(&grav.frame_forces_max);

    // 1. Wall pier capacity-only entries (`over: "pier"`), grouped by (pier, story) in area order.
    let mut pier_groups: Vec<(Id, String, Vec<usize>)> = Vec::new();
    let mut pier_idx: HashMap<(Id, String), usize> = HashMap::new();
    for (ai, area) in model.areas.iter().enumerate() {
        let (Some(pier), Some(story)) = (area.pier.as_ref(), story_of_area(model, area)) else {
            continue;
        };
        let key = (pier.clone(), story.clone());
        if let Some(&gi) = pier_idx.get(&key) {
            pier_groups[gi].2.push(ai);
        } else {
            let gi = pier_groups.len();
            pier_idx.insert(key, gi);
            pier_groups.push((pier.clone(), story.clone(), vec![ai]));
        }
    }

    for (pier, story, members) in &pier_groups {
        for dir in [HingeDirection::P, HingeDirection::V2, HingeDirection::M3] {
            let mut found: Option<(Id, f64, Option<WallHingeAt>)> = None;
            for &ai in members {
                let area = &model.areas[ai];
                let Some(sec) = model.area_section(&area.section) else {
                    continue;
                };
                for h in model.effective_area_hinges(area, sec) {
                    let Some(entry) = model.hinge_entry(&h.property) else {
                        continue;
                    };
                    let Some((ed, cap, over)) = capacity_entry_info(entry) else {
                        continue;
                    };
                    if ed == dir && over == CapacityOver::Pier {
                        found = Some((h.property.clone(), cap, h.at));
                        break;
                    }
                }
                if found.is_some() {
                    break;
                }
            }
            let Some((prop_id, cap, wall_at)) = found else {
                continue;
            };
            let idx = dir.dof();
            let ends: &[AcceptanceAt] = match wall_at {
                Some(WallHingeAt::Top) => &[AcceptanceAt::Top],
                Some(WallHingeAt::Bottom) => &[AcceptanceAt::Bottom],
                None => &[AcceptanceAt::Top, AcceptanceAt::Bottom],
            };
            let mut best: Option<ForceRatio> = None;
            for &at in ends {
                let f_g = pier_force_in(grav_piers, pier, story, at, idx)?;
                let per_record = records
                    .iter()
                    .map(|&(scale, cd)| {
                        let raw_max = pier_force_in(&cd.pier_forces_max, pier, story, at, idx)?;
                        let raw_min = if cd.pier_forces_min.is_empty() {
                            raw_max
                        } else {
                            pier_force_in(&cd.pier_forces_min, pier, story, at, idx)?
                        };
                        let (r_max, smx, r_min, smn) =
                            scale_max_min(scale, raw_max, None, raw_min, None);
                        Ok((cd, r_max, smx, r_min, smn))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let mut row = compute_force_row(
                    ForceTargetKind::Pier,
                    pier.clone(),
                    Some(story.clone()),
                    Some(at),
                    None,
                    dir.name().to_string(),
                    f_g,
                    cap,
                    gamma,
                    phi,
                    factor_on,
                    check.statistic,
                    per_record,
                );
                row.property = Some(prop_id.clone());
                if best
                    .as_ref()
                    .is_none_or(|b| row.usage_ratio > b.usage_ratio)
                {
                    best = Some(row);
                }
            }
            if let Some(row) = best {
                rows.push(row);
            }
        }
    }

    // 2. Frame capacity-only entries (specific `at` by station x or whole member = largest over output stations).
    for frame in &model.frames {
        for h in &frame.hinges {
            let Some(entry) = model.hinge_entry(&h.property) else {
                continue;
            };
            let Some((dir, cap, _)) = capacity_entry_info(entry) else {
                continue;
            };
            let idx = dir.dof();
            let frame_data = grav_frames
                .iter()
                .find(|f| f.element == frame.id && !f.stations.is_empty())
                .or_else(|| {
                    records.iter().find_map(|(_, cd)| {
                        cd.frame_forces_max
                            .iter()
                            .find(|f| f.element == frame.id && !f.stations.is_empty())
                    })
                });
            let Some(fd) = frame_data else {
                return Err(format!("frame {}: no frame forces found", frame.id));
            };
            let n_stations = fd.stations.len();
            let stations: Vec<usize> = match h.at_pos() {
                Some(at) => {
                    if fd.station_x.len() == n_stations && fd.length > 0.0 {
                        let target_x = at * fd.length;
                        let mut best_i = 0usize;
                        let mut best_dist = (fd.station_x[0] - target_x).abs();
                        for (i, &x) in fd.station_x.iter().enumerate().skip(1) {
                            let d = (x - target_x).abs();
                            if d < best_dist {
                                best_dist = d;
                                best_i = i;
                            }
                        }
                        let chosen_x = fd.station_x[best_i];
                        let tie_tol = 1e-9_f64.max(1e-9 * fd.length);
                        fd.station_x
                            .iter()
                            .enumerate()
                            .filter(|(_, &x)| (x - chosen_x).abs() <= tie_tol)
                            .map(|(i, _)| i)
                            .collect()
                    } else {
                        let s =
                            ((at * (n_stations - 1) as f64).round() as usize).min(n_stations - 1);
                        vec![s]
                    }
                }
                None => (0..n_stations).collect(),
            };
            let mut best: Option<ForceRatio> = None;
            for station in stations {
                let f_g = frame_force_in(grav_frames, &frame.id, station, idx)?;
                let per_record = records
                    .iter()
                    .map(|&(scale, cd)| {
                        let raw_max =
                            frame_force_in(&cd.frame_forces_max, &frame.id, station, idx)?;
                        let raw_min = if cd.frame_forces_min.is_empty() {
                            raw_max
                        } else {
                            frame_force_in(&cd.frame_forces_min, &frame.id, station, idx)?
                        };
                        let (r_max, smx, r_min, smn) =
                            scale_max_min(scale, raw_max, None, raw_min, None);
                        Ok((cd, r_max, smx, r_min, smn))
                    })
                    .collect::<Result<Vec<_>, String>>()?;
                let mut row = compute_force_row(
                    ForceTargetKind::Frame,
                    frame.id.clone(),
                    None,
                    None,
                    Some(station),
                    dir.name().to_string(),
                    f_g,
                    cap,
                    gamma,
                    phi,
                    factor_on,
                    check.statistic,
                    per_record,
                );
                row.x = fd.station_x.get(station).copied();
                row.property = Some(h.property.clone());
                if best
                    .as_ref()
                    .is_none_or(|b| row.usage_ratio > b.usage_ratio)
                {
                    best = Some(row);
                }
            }
            if let Some(row) = best {
                rows.push(row);
            }
        }
    }

    Ok(rows)
}

fn parse_hinge_direction(name: &str) -> Option<HingeDirection> {
    match name {
        "P" => Some(HingeDirection::P),
        "V2" => Some(HingeDirection::V2),
        "V3" => Some(HingeDirection::V3),
        "T" => Some(HingeDirection::T),
        "M2" => Some(HingeDirection::M2),
        "M3" => Some(HingeDirection::M3),
        _ => None,
    }
}

/// Migrates force-controlled acceptance checks' `piers` lists and frame/wall `targets` into
/// capacity-only hinge library entries and `quantity: "capacity"` checks.
/// Link targets remain on the `force` check (links are not library objects).
///
/// Returns `Err(reason)` without modifying the caller's model when migration would not be exact:
/// - the model already has capacity-only hinge assignments, or has more than one force check with
///   pier/frame/wall targets (a `quantity: "capacity"` check evaluates every capacity-only entry);
/// - a `piers` row matches no wall or a frame/wall target matches no object;
/// - a capacity is not a numeric value or a direction is unrecognized.
pub fn migrate_acceptance_force_checks(model: &Model) -> Result<Model, String> {
    let mut out = model.clone();
    let Some(acc) = out.acceptance.take() else {
        return Ok(out);
    };

    let migratable_force_checks = acc
        .checks
        .iter()
        .filter(|c| {
            c.quantity == AcceptanceQuantity::Force
                && (!c.piers.is_empty()
                    || c.targets
                        .iter()
                        .any(|t| !matches!(t, ForceTarget::Link { .. })))
        })
        .count();

    if migratable_force_checks > 0 {
        let is_active_capacity = |e: osab_solver::model::HingeEntry<'_>| match e {
            osab_solver::model::HingeEntry::Property(p) => p.is_capacity() && p.capacity.is_some(),
            osab_solver::model::HingeEntry::Rule(r) => r.is_capacity() && r.capacity.is_some(),
        };
        let has_existing_capacity = model.frames.iter().any(|f| {
            f.hinges.iter().any(|h| {
                model
                    .hinge_entry(&h.property)
                    .is_some_and(is_active_capacity)
            })
        }) || model.areas.iter().any(|a| {
            model.area_section(&a.section).is_some_and(|sec| {
                model.effective_area_hinges(a, sec).iter().any(|h| {
                    model
                        .hinge_entry(&h.property)
                        .is_some_and(is_active_capacity)
                })
            })
        });
        if has_existing_capacity {
            return Err(
                "cannot migrate force check: model already has capacity-only hinge assignments that a migrated capacity check would also evaluate"
                    .to_string(),
            );
        }
        if migratable_force_checks > 1 {
            return Err(format!(
                "cannot migrate {migratable_force_checks} force checks: a capacity check evaluates every capacity-only hinge assignment in the model"
            ));
        }
    }

    let mut used_ids: HashSet<String> = out
        .hinge_properties
        .iter()
        .map(|p| p.id.0.clone())
        .chain(out.hinge_rules.iter().map(|r| r.id.0.clone()))
        .collect();
    let mut used_check_ids: HashSet<String> = acc.checks.iter().map(|c| c.id.0.clone()).collect();

    // Shared capacity-only entries by (direction, over, capacity bits).
    let mut pier_props: HashMap<(HingeDirection, u64), Id> = HashMap::new();
    let mut single_props: HashMap<(HingeDirection, CapacityOver, u64), Id> = HashMap::new();
    let mut new_checks: Vec<AcceptanceCheck> = Vec::new();

    for check in acc.checks {
        if check.quantity != AcceptanceQuantity::Force {
            new_checks.push(check);
            continue;
        }
        let mut remaining_links: Vec<ForceTarget> = Vec::new();
        let mut migrated_any = false;

        // 1. Migrate `piers` list -> capacity-only entries over the pier, one per distinct capacity.
        if !check.piers.is_empty() {
            let dir = check
                .force
                .as_deref()
                .and_then(parse_hinge_direction)
                .unwrap_or(HingeDirection::V2);
            let wall_at = match check.at {
                Some(AcceptanceAt::Top) => Some(WallHingeAt::Top),
                Some(AcceptanceAt::Bottom) | None => Some(WallHingeAt::Bottom),
                Some(other) => {
                    return Err(format!(
                        "acceptance check {}: unsupported pier cut location {:?}",
                        check.id, other
                    ));
                }
            };
            let area_stories: Vec<Option<String>> =
                out.areas.iter().map(|a| story_of_area(&out, a)).collect();
            for row in &check.piers {
                let Some(cap) = row.capacity.as_value() else {
                    return Err(format!(
                        "acceptance check {}: pier {} at story {}: capacity is not a numeric value",
                        check.id, row.pier, row.story
                    ));
                };
                let matched_indices: Vec<usize> = out
                    .areas
                    .iter()
                    .enumerate()
                    .filter(|(ai, area)| {
                        area.pier.as_ref() == Some(&row.pier)
                            && area_stories[*ai].as_deref() == Some(row.story.as_str())
                    })
                    .map(|(ai, _)| ai)
                    .collect();
                if matched_indices.is_empty() {
                    return Err(format!(
                        "acceptance check {}: pier {} at story {} matches no wall",
                        check.id, row.pier, row.story
                    ));
                }
                let key = (dir, cap.to_bits());
                let prop_id = pier_props
                    .entry(key)
                    .or_insert_with(|| {
                        let base = format!("CAP-{}-{cap}", dir.name());
                        let mut cand = base.clone();
                        let mut k = 2usize;
                        while !used_ids.insert(cand.clone()) {
                            cand = format!("{base}-{k}");
                            k += 1;
                        }
                        let id = Id(cand);
                        out.hinge_properties.push(HingeProperty {
                            id: id.clone(),
                            kind: Some(HingeKind::Single),
                            behaviour: HingeBehaviour::Capacity,
                            direction: dir,
                            has_direction: true,
                            capacity: Some(RuleValue::Typed(cap)),
                            over: Some(CapacityOver::Pier),
                            ..HingeProperty::default()
                        });
                        id
                    })
                    .clone();

                for ai in matched_indices {
                    let area = &mut out.areas[ai];
                    // Preserve section hinges when first populating area.hinges (they are replaced as a whole).
                    if area.hinges.is_empty() {
                        if let Some(sec) = out.area_sections.iter().find(|s| s.id == area.section) {
                            area.hinges.extend(sec.hinges.iter().cloned());
                        }
                    }
                    if !area.hinges.iter().any(|h| h.property == prop_id) {
                        area.hinges.push(AreaHinge {
                            property: prop_id.clone(),
                            at: wall_at,
                        });
                    }
                    migrated_any = true;
                }
            }
        }

        // 2. Migrate frame and wall targets -> capacity-only entries on those objects; keep links.
        for target in check.targets {
            match target {
                ForceTarget::Link { .. } => remaining_links.push(target),
                ForceTarget::Frame {
                    frame,
                    station,
                    force,
                    capacity,
                } => {
                    let Some(dir) = parse_hinge_direction(&force) else {
                        return Err(format!(
                            "acceptance check {}: frame {}: unrecognized force {force}",
                            check.id, frame
                        ));
                    };
                    let Some(cap) = capacity.as_value() else {
                        return Err(format!(
                            "acceptance check {}: frame {}: capacity is not a numeric value",
                            check.id, frame
                        ));
                    };
                    let Some(fi) = out.frames.iter().position(|f| f.id == frame) else {
                        return Err(format!(
                            "acceptance check {}: frame {} not found",
                            check.id, frame
                        ));
                    };
                    let n_out = match out.frames[fi].output_stations {
                        Some(osab_solver::model::OutputStations::MinNumber(n)) => n.max(2),
                        _ => 3,
                    };
                    let at = if station == 0 {
                        0.0
                    } else if station + 1 >= n_out {
                        1.0
                    } else {
                        return Err(format!(
                            "acceptance check {}: frame {}: interior station {} cannot be migrated to a relative position (mesh cuts change station spacing; only ends 0 and {} are exact)",
                            check.id,
                            frame,
                            station,
                            n_out - 1
                        ));
                    };
                    let key = (dir, CapacityOver::Wall, cap.to_bits());
                    let prop_id = single_props
                        .entry(key)
                        .or_insert_with(|| {
                            let base = format!("CAP-{}-{cap}", dir.name());
                            let mut cand = base.clone();
                            let mut k = 2usize;
                            while !used_ids.insert(cand.clone()) {
                                cand = format!("{base}-{k}");
                                k += 1;
                            }
                            let id = Id(cand);
                            out.hinge_properties.push(HingeProperty {
                                id: id.clone(),
                                kind: Some(HingeKind::Single),
                                behaviour: HingeBehaviour::Capacity,
                                direction: dir,
                                has_direction: true,
                                capacity: Some(RuleValue::Typed(cap)),
                                ..HingeProperty::default()
                            });
                            id
                        })
                        .clone();
                    let f = &mut out.frames[fi];
                    f.hinges.push(FrameHinge {
                        property: prop_id,
                        at,
                        yield_values: None,
                    });
                    migrated_any = true;
                }
                ForceTarget::Wall {
                    wall,
                    force,
                    capacity,
                } => {
                    let Some(dir) = parse_hinge_direction(&force) else {
                        return Err(format!(
                            "acceptance check {}: wall {}: unrecognized force {force}",
                            check.id, wall
                        ));
                    };
                    let Some(cap) = capacity.as_value() else {
                        return Err(format!(
                            "acceptance check {}: wall {}: capacity is not a numeric value",
                            check.id, wall
                        ));
                    };
                    let Some(ai) = out.areas.iter().position(|a| a.id == wall) else {
                        return Err(format!(
                            "acceptance check {}: wall {} not found",
                            check.id, wall
                        ));
                    };
                    let key = (dir, CapacityOver::Wall, cap.to_bits());
                    let prop_id = single_props
                        .entry(key)
                        .or_insert_with(|| {
                            let base = format!("CAP-{}-{cap}", dir.name());
                            let mut cand = base.clone();
                            let mut k = 2usize;
                            while !used_ids.insert(cand.clone()) {
                                cand = format!("{base}-{k}");
                                k += 1;
                            }
                            let id = Id(cand);
                            out.hinge_properties.push(HingeProperty {
                                id: id.clone(),
                                kind: Some(HingeKind::Single),
                                behaviour: HingeBehaviour::Capacity,
                                direction: dir,
                                has_direction: true,
                                capacity: Some(RuleValue::Typed(cap)),
                                ..HingeProperty::default()
                            });
                            id
                        })
                        .clone();
                    let a = &mut out.areas[ai];
                    if a.hinges.is_empty() {
                        if let Some(sec) = out.area_sections.iter().find(|s| s.id == a.section) {
                            a.hinges.extend(sec.hinges.iter().cloned());
                        }
                    }
                    a.hinges.push(AreaHinge {
                        property: prop_id,
                        at: None,
                    });
                    migrated_any = true;
                }
            }
        }

        if !remaining_links.is_empty() {
            new_checks.push(AcceptanceCheck {
                id: check.id.clone(),
                quantity: AcceptanceQuantity::Force,
                at: None,
                limit_state: None,
                limit: None,
                force: None,
                gamma: check.gamma,
                phi: check.phi,
                factor_on: check.factor_on,
                piers: Vec::new(),
                targets: remaining_links,
                over: check.over.clone(),
                statistic: check.statistic,
            });
            if migrated_any {
                let mut cid = format!("{}-capacities", check.id);
                let mut k = 2usize;
                while !used_check_ids.insert(cid.clone()) {
                    cid = format!("{}-capacities-{k}", check.id);
                    k += 1;
                }
                new_checks.push(AcceptanceCheck {
                    id: Id(cid),
                    quantity: AcceptanceQuantity::Capacity,
                    at: None,
                    limit_state: None,
                    limit: None,
                    force: None,
                    gamma: check.gamma,
                    phi: check.phi,
                    factor_on: check.factor_on,
                    piers: Vec::new(),
                    targets: Vec::new(),
                    over: check.over,
                    statistic: check.statistic,
                });
            }
        } else if migrated_any {
            new_checks.push(AcceptanceCheck {
                id: check.id,
                quantity: AcceptanceQuantity::Capacity,
                at: None,
                limit_state: None,
                limit: None,
                force: None,
                gamma: check.gamma,
                phi: check.phi,
                factor_on: check.factor_on,
                piers: Vec::new(),
                targets: Vec::new(),
                over: check.over,
                statistic: check.statistic,
            });
        }
    }

    out.acceptance = Some(osab_solver::model::Acceptance { checks: new_checks });
    Ok(out)
}

fn evaluate_drift_check(
    check: &AcceptanceCheck,
    limit: f64,
    records: &[(f64, &CaseData)],
) -> Vec<DriftRatio> {
    if records.is_empty() {
        return Vec::new();
    }
    let is_end = check.at == Some(AcceptanceAt::End);

    // Collect (story, dir) keys in order from the first record that has drifts.
    let mut keys: Vec<(String, String)> = Vec::new();
    for (_, cd) in records {
        let list = if is_end {
            cd.end_story_drifts
                .as_ref()
                .map(|e| e.2.as_slice())
                .unwrap_or(&[])
        } else {
            cd.story_drifts_max.as_slice()
        };
        for s in list {
            let key = (s.story.clone(), s.dir.clone());
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
    }

    let n = records.len() as f64;
    let mut out = Vec::with_capacity(keys.len());
    for (story, dir) in keys {
        let mut sum = 0.0;
        let mut best_val = f64::NEG_INFINITY;
        let mut best_node = Id::default();
        let mut best_case = Id::default();
        let mut best_step = None;
        let mut best_time = None;
        let mut best_carried = None;

        for &(scale, cd) in records {
            let (val, node, step, time) = if is_end {
                if let Some((end_step, end_time, ref list)) = cd.end_story_drifts {
                    if let Some(s) = list.iter().find(|x| x.story == story && x.dir == dir) {
                        (
                            scale * s.drift.abs(),
                            s.node.clone(),
                            Some(end_step),
                            end_time,
                        )
                    } else {
                        (0.0, Id::default(), Some(end_step), end_time)
                    }
                } else {
                    (0.0, Id::default(), None, None)
                }
            } else {
                let hi = cd
                    .story_drifts_max
                    .iter()
                    .find(|x| x.story == story && x.dir == dir);
                let lo = cd
                    .story_drifts_min
                    .iter()
                    .find(|x| x.story == story && x.dir == dir);
                match (hi, lo) {
                    (Some(a), Some(b)) => {
                        let one = if b.drift > a.drift { b } else { a };
                        (scale * one.drift, one.node.clone(), None, None)
                    }
                    (Some(a), None) => (scale * a.drift, a.node.clone(), None, None),
                    (None, Some(b)) => (scale * b.drift, b.node.clone(), None, None),
                    (None, None) => (0.0, Id::default(), None, None),
                }
            };
            sum += val;
            if val > best_val {
                best_val = val;
                best_node = node;
                best_case = cd.id.clone();
                best_step = step;
                best_time = time;
                best_carried = cd.carried;
            }
        }

        let demand = match check.statistic {
            AcceptanceStatistic::Mean => sum / n,
            AcceptanceStatistic::Max => best_val.max(0.0),
        };
        let ratio = demand / limit;
        out.push(DriftRatio {
            story,
            dir,
            node: best_node,
            demand,
            limit,
            usage_ratio: ratio,
            exceeds: ratio > 1.0,
            governing_case: best_case,
            governing_step: best_step,
            governing_time: best_time,
            carried: best_carried,
        });
    }
    out
}

fn evaluate_components_check(
    check: &AcceptanceCheck,
    ls: &Id,
    specs: &[ComponentSpec],
    records: &[(f64, &CaseData)],
) -> Vec<ComponentRatio> {
    if records.is_empty() {
        return Vec::new();
    }
    let n = records.len() as f64;
    let mut out = Vec::new();
    for spec in specs {
        let Some(&(_, pos_lim, neg_lim)) = spec.limits.iter().find(|(id, _, _)| id == ls) else {
            continue;
        };
        for sign in ["+", "-"] {
            let Some(limit) = (if sign == "+" { pos_lim } else { neg_lim }) else {
                continue;
            };
            let mut sum = 0.0;
            let mut best_val = f64::NEG_INFINITY;
            let mut best_case = Id::default();
            let mut best_step = None;
            let mut best_time = None;
            let mut best_carried = None;
            let mut best_gov: Option<FiberExtreme> = None;

            for &(scale, cd) in records {
                let (pos, pos_step, pos_gov, neg, neg_step, neg_gov) = component_demands(spec, cd);
                let (raw_val, step, gov) = if sign == "+" {
                    (pos, pos_step, pos_gov)
                } else {
                    (neg, neg_step, neg_gov)
                };
                let val = scale * raw_val;
                sum += val;
                if val > best_val {
                    best_val = val;
                    best_case = cd.id.clone();
                    best_step = step;
                    best_time = step_time(cd, step);
                    best_carried = cd.carried;
                    best_gov = gov;
                }
            }

            let demand = match check.statistic {
                AcceptanceStatistic::Mean => sum / n,
                AcceptanceStatistic::Max => best_val.max(0.0),
            };
            let ratio = demand / limit;
            out.push(ComponentRatio {
                kind: spec.kind,
                element: spec.element.clone(),
                hinge: spec.hinge,
                at: spec.at,
                fiber: best_gov.map(|g| g.fiber),
                position: best_gov.map(|g| g.position),
                material: spec.material.clone(),
                direction: spec.direction.clone(),
                sign: sign.to_string(),
                limit_state: ls.clone(),
                demand,
                limit,
                usage_ratio: ratio,
                exceeds: ratio > 1.0,
                information: spec.is_information(sign),
                governing_case: best_case,
                governing_step: best_step,
                governing_time: best_time,
                carried: best_carried,
            });
        }
    }
    out
}
