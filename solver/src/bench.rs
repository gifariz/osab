//! Benchmark runner: solves `tests/benchmarks/<name>/model.json` and compares the results with each
//! reference file in that folder (`hand.json`, `opensees.json`, then any other `*.json` but `model.json` whose name
//! has no `_`: helper files such as `*_extra.json` and `*_stations.json` are not references). A missing reference
//! file is skipped.
//!
//! Reference file format:
//! ```json
//! { "source": "how the numbers were obtained",
//!   "values": [
//!     { "case": "LC1", "kind": "disp",     "node": "2", "dof": "uz", "value": -0.00533 },
//!     { "case": "LC1", "kind": "reaction", "node": "1", "dof": "my", "value": -40.0 },
//!     { "case": "LC1", "kind": "force", "element": "1", "at": "i", "comp": "M3", "value": -40.0 },
//!     { "case": "LC1", "kind": "shell", "area": "F1", "node": "3", "comp": "M11", "value": 2.5 } ] }
//! ```
//! `reaction_sum` adds one reaction component over several joints:
//! `{ "case": "LC1", "kind": "reaction_sum", "nodes": ["1", "2"], "dof": "fx", "value": -50.0 }`
//! (`"nodes": ["*"]`: every joint with a reaction, mesh joints the mesh step restrained included).
//! `base_reaction` is a case's base reaction about the origin (for a spectrum case, its modes' sums
//! combined): `{ "case": "RSX", "kind": "base_reaction", "dof": "fx", "value": 512.0 }`.
//! Story results (see `crate::story`): `{ "case": "EQX", "kind": "joint_drift", "node": "2A1", "dir": "x",
//! "value": 0.0021 }` (compared by size), `{ "case": "EQX", "kind": "story_drift", "story": "Story2",
//! "dir": "x", "value": 0.0023 }` and `{ "case": "EQX", "kind": "story_force", "story": "Story2", "at":
//! "bottom", "comp": "VX", "value": 512.0 }` (P VX VY T MX MY, at top or bottom).
//! Pier and spandrel forces (see `crate::piers`): `{ "case": "L", "kind": "pier", "story": "L1", "label":
//! "P1", "at": "top", "comp": "M3", "value": 61.4 }` (at top or bottom; a spandrel's `"kind": "spandrel"`
//! at left or right).
//! `at` is "i", "j" or a distance from end i; with "i" or "j", `"station": 1.8` reads the end value at that
//! distance from end i (past an end length offset). `element` may also name a link. `shell` values are an
//! area's corner forces (F11 F22 F12 M11 M22 M12 V13 V23) at corner joint `node`.
//! A `force` row with `"ordinal": k` reads the frame's k-th output station row (from 1) instead of working the
//! force out at `at`. Output station rows (`crate::recovery::stations`): `{ "case": "A", "kind": "station",
//! "element": "B1", "ordinal": 2, "comp": "x", "value": 1.2 }`, comp `x` (from end i), `relative` (x over the
//! length), `element_x` (from end i of the analysis piece the row is on) or `count` (the frame's rows).
//!
//! Modal results (the model's first modal case): `{ "kind": "period", "mode": 1, "value": 0.173 }` (likewise
//! `frequency` and `eigenvalue`; a row naming a modal `case` is that modal case's),
//! `{ "kind": "mass_ratio", "mode": 1, "dof": "ux", "value": 0.876 }` (participating mass ratio) and
//! `{ "kind": "mode_shape", "mode": 1, "node": "9", "dof": "ux", "value": 0.012 }` at unit modal mass
//! in the model's units. A mode shape's sign is free: each mode is compared with the sign that fits
//! the reference best.
//!
//! Centres of mass and rigidity (`diaphragm_centers`): `{ "kind": "centre", "story": "Story1",
//! "diaphragm": "D1", "comp": "xcm", "value": 3.2 }`, comp one of mass_x, mass_y, xcm, ycm, cum_mass_x,
//! cum_mass_y, xccm, yccm, xcr, ycr.
//!
//! Nonlinear static cases (`load_cases[].nonlinear`): `{ "case": "N", "kind": "link_deformation",
//! "element": "G1", "dof": "U1", "value": -0.005 }` (a direction of the case's stored deformations of its
//! links with a law), `soil_pressure` at a `node` (the case's stored soil pressure there: k times the joint's
//! displacement along the element's local 3 where engaged, else 0; negative in compression), `contact_length` and `contact_area`
//! of a `region` (the joints `<region>_0`, `<region>_1` ... of a strip of one-sided point springs along their
//! order; the areas `<region>_...` split into two triangles each), the engaged length or area by linear
//! interpolation across the joints' approach to their springs, `spring_reaction_sum` of a region's joints off
//! its base (`<region>_off_base`: the region's joints no support holds along the areas' normal) along that normal,
//! `spring_stiffness` at a `node` (-R/U along the area's normal: the springs lumped there), `load_factor` (the
//! level the case reached; under load control times its patterns' common scale) and `case_completed` (1 when it
//! reached the whole load, or a case with steps its end), `control_displacement` (`"coordinate": "conjugate"`: the
//! packages' work-weighted displacement sum(|P| u) / sum|P| over the case's joint loads' forces). A case with steps
//! is read at its saved steps: `"state": "initial"` its step 0, `"final"` (or none) its
//! last saved step. A row's own `tolerance`
//! (`{"relative": r, "absolute": a}`: pass when |osab - ref| <= a + r |ref|) replaces the default. Rows OSAB does
//! not check yet are skipped and counted, by reason, in the report: `"role": "diagnostic"` (a path sample or a
//! solver's own stopping point; one of a kind this reader does not know is left out before), a saved `state` other than `"final"` (and `"initial"` of a case with steps) and a
//! saved `step` of a nonlinear case
//! (saved steps), kinds that need inputs this version does not have, and the rows of the cases the folder's
//! `left_out.txt` lists (one case id at the start of each line, then why: cases this
//! version does not analyse, left out of the model).
//!
//! A file with `"convergence": { "sizes": [0.5, 0.25, 0.125] }` holds values extrapolated to mesh size
//! zero (where OSAB's mesh differs from the reference file's by design): the model is run at each
//! maximum floor mesh size, and OSAB's values are extrapolated the same way (`extrapolate`); a `convergence`
//! without `sizes` (how the reference file's own values converged) is not read.

use serde::Deserialize;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::elements::Side;
use crate::model::{Id, MeshSetting, MeshSettings, Model, OneSided, DOF_NAMES, FORCE_NAMES};
use crate::results::{Results, Step, SHELL_NAMES, STATION_NAMES};

/// Pass when |osab - ref| <= REL_TOL * |ref| + floor.
pub const REL_TOL: f64 = 1e-3;
/// floor = FLOOR_FRACTION * largest |ref| of the same quantity type in the same file, so values that
/// are essentially zero compared with the rest are not judged by relative error.
pub const FLOOR_FRACTION: f64 = 1e-5;
/// Absolute floor for quantities that are zero everywhere in a file (round-off noise only).
pub const ABS_FLOOR: f64 = 1e-9;

/// The reference files of a benchmark folder: `hand.json` and `opensees.json` first, then the other
/// reference files by name.
pub fn reference_files(dir: &Path) -> Vec<String> {
    let mut others: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter(|n| {
            n.ends_with(".json")
                && !["model.json", "hand.json", "opensees.json"].contains(&n.as_str())
                && !n.contains('_')
        })
        .collect();
    others.sort();
    let mut files: Vec<String> = ["hand.json", "opensees.json"]
        .into_iter()
        .filter(|f| dir.join(f).exists())
        .map(String::from)
        .collect();
    files.extend(others);
    files
}

#[derive(Debug, Deserialize)]
pub struct ReferenceFile {
    pub source: String,
    pub values: Vec<RefRow>,
    /// A package of several models: each name's model file, relative to the package's folder.
    #[serde(default)]
    pub fixtures: Option<std::collections::BTreeMap<String, String>>,
    #[serde(default)]
    pub convergence: Option<Convergence>,
}

/// Reference frame for `velocity` and `acceleration` history rows (`relative` default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum KinematicFrame {
    #[default]
    Relative,
    Absolute,
}

/// One benchmark value with the selectors and the tolerance a row may carry.
#[derive(Debug, Clone, Deserialize)]
pub struct RefRow {
    #[serde(flatten)]
    pub value: RefValue,
    /// The row's own tolerance; missing: [`REL_TOL`] and the floors.
    #[serde(default)]
    pub tolerance: Option<RowTolerance>,
    /// `diagnostic`: not checked (skipped and counted).
    #[serde(default)]
    pub role: Option<String>,
    /// A saved state of the case: `final` is its end; another is not checked yet (skipped and counted).
    #[serde(default)]
    pub state: Option<String>,
    /// A history case's sample at this time (s): read from its histories.
    #[serde(default)]
    pub time: Option<f64>,
    /// The model of a package with several (`fixtures` of the reference file) this row is of.
    #[serde(default)]
    pub fixture: Option<String>,
    /// Nonlinear static load level (0..=1) for matching an intermediate saved step within round-off.
    #[serde(default)]
    pub level: Option<f64>,
    /// Nonlinear static monitored control displacement for matching an intermediate saved step within round-off.
    #[serde(default)]
    pub control: Option<f64>,
    /// Optional reference variant tag (shown in labels to distinguish multi-variant reference rows).
    #[serde(default)]
    pub variant: Option<String>,
    /// Optional reference material-law tag (shown in labels for multi-law fiber comparisons).
    #[serde(default)]
    pub material_law: Option<String>,
}

/// Pass when |osab - ref| <= absolute + relative |ref|.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct RowTolerance {
    pub relative: f64,
    pub absolute: f64,
}

/// Mesh sizes (h, h/2, h/4) of a reference file whose values are extrapolated to size zero.
#[derive(Debug, Deserialize)]
pub struct Convergence {
    pub sizes: Vec<f64>,
}

/// Richardson extrapolation of values at mesh sizes h, h/2, h/4: the observed rate p from the two
/// differences, kept within 1..2 (DKQ plates: 2 for displacements of smooth solutions, less near
/// corners); the finest value when the differences change sign (no clear rate).
pub fn extrapolate(f: [f64; 3]) -> f64 {
    let (d1, d2) = (f[0] - f[1], f[1] - f[2]);
    if d1 * d2 <= 0.0 {
        return f[2];
    }
    let p = (d1 / d2).log2().clamp(1.0, 2.0);
    f[2] - d2 / (2f64.powf(p) - 1.0)
}

/// The model with another maximum floor mesh size.
fn with_floor_size(model: &Model, h: f64) -> Model {
    let mut m = model.clone();
    let mut s = match &m.mesh {
        Some(MeshSetting::Auto(s)) => s.clone(),
        _ => MeshSettings::default(),
    };
    s.floor_size = Some(h);
    m.mesh = Some(MeshSetting::Auto(s));
    m
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum RefValue {
    Disp {
        case: Id,
        /// "max" or "min" for a combination with both (step type).
        #[serde(default)]
        step: Option<serde_json::Value>,
        node: Id,
        dof: String,
        value: f64,
    },
    Reaction {
        case: Id,
        /// "max" or "min" for a combination with both (step type).
        #[serde(default)]
        step: Option<serde_json::Value>,
        node: Id,
        dof: String,
        value: f64,
    },
    Force {
        case: Id,
        /// "max" or "min" for a combination with both (step type).
        #[serde(default)]
        step: Option<serde_json::Value>,
        element: Id,
        at: At,
        /// With `at` "i" or "j": the distance from end i the reference read the end value at (past an
        /// end length offset); taken on the clear-length side of that point.
        #[serde(default)]
        station: Option<f64>,
        /// The frame's output station row this value is read from (from 1), instead of `at`.
        #[serde(default)]
        ordinal: Option<usize>,
        comp: String,
        value: f64,
    },
    /// A frame's output station row (see the module's text).
    Station {
        case: Id,
        /// "max" or "min" for a combination with both (step type).
        #[serde(default)]
        step: Option<serde_json::Value>,
        element: Id,
        #[serde(default)]
        ordinal: usize,
        comp: String,
        value: f64,
    },
    #[serde(rename = "reaction_sum")]
    ReactionSum {
        case: Id,
        /// "max" or "min" for a combination with both (step type).
        #[serde(default)]
        step: Option<serde_json::Value>,
        nodes: Vec<Id>,
        dof: String,
        value: f64,
    },
    #[serde(rename = "joint_drift")]
    JointDrift {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        node: Id,
        dir: String,
        value: f64,
    },
    #[serde(rename = "story_drift")]
    StoryDrift {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        story: String,
        dir: String,
        value: f64,
    },
    #[serde(rename = "story_force")]
    StoryForce {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        story: String,
        at: String,
        comp: String,
        value: f64,
    },
    /// Pier forces (`at` top or bottom) and spandrel forces (`at` left or right), comp P V2 V3 T M2 M3.
    Pier {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        story: String,
        label: Id,
        at: String,
        comp: String,
        value: f64,
    },
    Spandrel {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        story: String,
        label: Id,
        at: String,
        comp: String,
        value: f64,
    },
    #[serde(rename = "base_reaction")]
    BaseReaction {
        case: Id,
        /// "max" or "min" for a combination with both (step type).
        #[serde(default)]
        step: Option<serde_json::Value>,
        dof: String,
        value: f64,
    },
    Shell {
        case: Id,
        /// "max" or "min" for a combination with both (step type).
        #[serde(default)]
        step: Option<serde_json::Value>,
        area: Id,
        /// Shell element of a meshed area (missing: the area's own element).
        #[serde(default)]
        element: Option<Id>,
        node: Id,
        comp: String,
        value: f64,
    },
    /// A mode's period, frequency or eigenvalue; `case`: the modal case (missing: the first).
    Period {
        mode: usize,
        #[serde(default)]
        case: Option<Id>,
        value: f64,
    },
    Frequency {
        mode: usize,
        #[serde(default)]
        case: Option<Id>,
        value: f64,
    },
    Eigenvalue {
        mode: usize,
        #[serde(default)]
        case: Option<Id>,
        value: f64,
    },
    #[serde(rename = "mass_ratio")]
    MassRatio {
        mode: usize,
        dof: String,
        value: f64,
    },
    #[serde(rename = "mode_shape")]
    ModeShape {
        /// The modal case (missing: the first).
        #[serde(default)]
        case: Option<Id>,
        mode: usize,
        node: Id,
        dof: String,
        value: f64,
    },
    Centre {
        story: String,
        diaphragm: Id,
        comp: String,
        value: f64,
    },
    #[serde(rename = "link_deformation")]
    LinkDeformation {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        element: Id,
        dof: String,
        value: f64,
    },
    /// Joint velocity at a direct-history sample (`frame`: `"relative"` default, or `"absolute"`).
    #[serde(rename = "velocity")]
    Velocity {
        case: Id,
        node: Id,
        dof: String,
        #[serde(default)]
        frame: KinematicFrame,
        value: f64,
    },
    /// Joint acceleration at a direct-history sample (`frame`: `"relative"` default, or `"absolute"`).
    #[serde(rename = "acceleration")]
    Acceleration {
        case: Id,
        node: Id,
        dof: String,
        #[serde(default)]
        frame: KinematicFrame,
        value: f64,
    },
    /// Damping ratio fitted from a direct-history free-decay tail via the trapezoidal discrete pole.
    #[serde(rename = "free_decay_damping_ratio")]
    FreeDecayDampingRatio {
        case: Id,
        #[serde(default)]
        node: Option<Id>,
        #[serde(default)]
        dof: Option<String>,
        value: f64,
    },
    /// Scalar SDOF damping coefficient (force * s / length) from the solver's damping definitions.
    #[serde(rename = "damping_coefficient")]
    DampingCoefficient {
        case: Id,
        #[serde(default)]
        node: Option<Id>,
        #[serde(default)]
        dof: Option<String>,
        value: f64,
    },
    #[serde(rename = "hinge_moment")]
    HingeMoment {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        element: Id,
        comp: String,
        relative_distance: f64,
        value: f64,
    },
    #[serde(rename = "hinge_rotation")]
    HingeRotation {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        element: Id,
        dof: String,
        relative_distance: f64,
        value: f64,
    },
    /// Fiber stress (force / fiber area) on a reinforced wall, read from stored `components` rows.
    #[serde(rename = "fiber_stress")]
    FiberStress {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        wall: Id,
        fiber: String,
        value: f64,
    },
    /// Fiber strain (fiber deformation / wall height) on a reinforced wall, read from stored `components` rows.
    #[serde(rename = "fiber_strain")]
    FiberStrain {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        wall: Id,
        fiber: String,
        value: f64,
    },
    #[serde(rename = "soil_pressure")]
    SoilPressure {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        node: Id,
        value: f64,
    },
    #[serde(rename = "contact_length")]
    ContactLength {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        region: String,
        value: f64,
    },
    #[serde(rename = "contact_area")]
    ContactArea {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        region: String,
        value: f64,
    },
    #[serde(rename = "spring_reaction_sum")]
    SpringReactionSum {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        region: String,
        component: String,
        value: f64,
    },
    #[serde(rename = "spring_stiffness")]
    SpringStiffness {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        node: Id,
        value: f64,
    },
    #[serde(rename = "load_factor")]
    LoadFactor {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        value: f64,
    },
    #[serde(rename = "case_completed")]
    CaseCompleted {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        value: f64,
    },
    /// A modal case's load participation of a ground acceleration, as a fraction: `participation` "stat" or
    /// "dyn", `direction` ux, uy or uz.
    #[serde(rename = "modal_load_participation")]
    ModalLoadParticipation {
        case: Id,
        direction: String,
        participation: String,
        value: f64,
    },
    /// A buckling case's factor (`mode` from 1, the factors by size).
    #[serde(rename = "buckling_factor")]
    BucklingFactor { case: Id, mode: usize, value: f64 },
    /// A component of a buckling case's shape, `normalization` `peak_abs_translation` (the largest translation
    /// 1; the sign of each mode free: turned to agree with the reference file).
    #[serde(rename = "buckling_shape")]
    BucklingShape {
        case: Id,
        mode: usize,
        node: Id,
        dof: String,
        #[serde(default)]
        normalization: Option<String>,
        value: f64,
    },
    /// How much a plate's buckling shape is the half-waves sin(m pi x / a) sin(n pi y / b) over its joints:
    /// |phi . s| / (|phi| |s|) of the joints' UZ; the plate the areas with a corner that moves, a and b its
    /// extent in plan.
    #[serde(rename = "buckling_shape_overlap")]
    BucklingShapeOverlap {
        case: Id,
        mode: usize,
        half_waves: [usize; 2],
        value: f64,
    },
    /// The conjugate (work-weighted) displacement of a case as the packages define it: sum(|P| u) / sum|P| over its
    /// joint loads' forces.
    #[serde(rename = "control_displacement")]
    ControlDisplacement {
        case: Id,
        #[serde(default)]
        step: Option<serde_json::Value>,
        coordinate: String,
        value: f64,
    },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum At {
    End(String),
    Distance(f64),
}

#[derive(Debug, Clone)]
pub struct Check {
    pub benchmark: String,
    pub source: String,
    pub label: String,
    pub osab: f64,
    pub reference: f64,
    pub tolerance: f64,
    pub pass: bool,
    /// Why the row was not checked (then `pass` is true and the values are 0).
    pub skipped: Option<&'static str>,
}

impl Check {
    pub fn rel_error(&self) -> f64 {
        let d = (self.osab - self.reference).abs();
        if self.reference.abs() > 0.0 {
            d / self.reference.abs()
        } else {
            d
        }
    }
}

impl RefValue {
    fn value(&self) -> f64 {
        match self {
            RefValue::Disp { value, .. }
            | RefValue::Reaction { value, .. }
            | RefValue::Force { value, .. }
            | RefValue::Station { value, .. }
            | RefValue::ReactionSum { value, .. }
            | RefValue::BaseReaction { value, .. }
            | RefValue::JointDrift { value, .. }
            | RefValue::StoryDrift { value, .. }
            | RefValue::StoryForce { value, .. }
            | RefValue::Pier { value, .. }
            | RefValue::Spandrel { value, .. }
            | RefValue::Shell { value, .. }
            | RefValue::Period { value, .. }
            | RefValue::Frequency { value, .. }
            | RefValue::Eigenvalue { value, .. }
            | RefValue::MassRatio { value, .. }
            | RefValue::ModeShape { value, .. }
            | RefValue::Centre { value, .. }
            | RefValue::LinkDeformation { value, .. }
            | RefValue::Velocity { value, .. }
            | RefValue::Acceleration { value, .. }
            | RefValue::FreeDecayDampingRatio { value, .. }
            | RefValue::DampingCoefficient { value, .. }
            | RefValue::HingeMoment { value, .. }
            | RefValue::HingeRotation { value, .. }
            | RefValue::FiberStress { value, .. }
            | RefValue::FiberStrain { value, .. }
            | RefValue::SoilPressure { value, .. }
            | RefValue::ContactLength { value, .. }
            | RefValue::ContactArea { value, .. }
            | RefValue::SpringReactionSum { value, .. }
            | RefValue::SpringStiffness { value, .. }
            | RefValue::LoadFactor { value, .. }
            | RefValue::CaseCompleted { value, .. }
            | RefValue::ControlDisplacement { value, .. }
            | RefValue::ModalLoadParticipation { value, .. }
            | RefValue::BucklingFactor { value, .. }
            | RefValue::BucklingShape { value, .. }
            | RefValue::BucklingShapeOverlap { value, .. } => *value,
        }
    }

    /// Quantity type for the tolerance floor: translations, rotations, forces, moments.
    fn class(&self) -> &'static str {
        match self {
            RefValue::Disp { dof, .. } => {
                if dof.starts_with('u') {
                    "translation"
                } else {
                    "rotation"
                }
            }
            RefValue::Reaction { dof, .. }
            | RefValue::ReactionSum { dof, .. }
            | RefValue::BaseReaction { dof, .. } => {
                if dof.starts_with('f') {
                    "force"
                } else {
                    "moment"
                }
            }
            RefValue::JointDrift { .. } | RefValue::StoryDrift { .. } => "drift",
            RefValue::StoryForce { comp, .. } => {
                if comp.starts_with('M') || comp == "T" {
                    "story moment"
                } else {
                    "story force"
                }
            }
            RefValue::Pier { comp, .. } | RefValue::Spandrel { comp, .. } => {
                if comp.starts_with('M') || comp == "T" {
                    "wall moment"
                } else {
                    "wall force"
                }
            }
            RefValue::Force { comp, .. } => {
                if comp.starts_with('M') || comp == "T" {
                    "moment"
                } else {
                    "force"
                }
            }
            RefValue::Station { comp, .. } => {
                if comp == "count" {
                    "station count"
                } else {
                    "station"
                }
            }
            RefValue::Shell { comp, .. } => match comp.as_bytes().first() {
                Some(b'F') => "membrane force",
                Some(b'M') => "plate moment",
                _ => "plate shear",
            },
            RefValue::Period { .. } => "period",
            RefValue::Frequency { .. } => "frequency",
            RefValue::Eigenvalue { .. } => "eigenvalue",
            RefValue::MassRatio { .. } => "mass ratio",
            RefValue::ModeShape { dof, .. } => {
                if dof.starts_with('u') {
                    "mode shape translation"
                } else {
                    "mode shape rotation"
                }
            }
            RefValue::Centre { comp, .. } => {
                if comp.contains("mass") {
                    "diaphragm mass"
                } else {
                    "diaphragm centre"
                }
            }
            RefValue::LinkDeformation { .. } => "translation",
            RefValue::Velocity { .. } => "velocity",
            RefValue::Acceleration { .. } => "acceleration",
            RefValue::FreeDecayDampingRatio { .. } => "damping ratio",
            RefValue::DampingCoefficient { .. } => "damping coefficient",
            RefValue::HingeMoment { .. } => "moment",
            RefValue::HingeRotation { .. } => "rotation",
            RefValue::FiberStress { .. } => "stress",
            RefValue::FiberStrain { .. } => "strain",
            RefValue::SoilPressure { .. } => "soil pressure",
            RefValue::ContactLength { .. } => "contact length",
            RefValue::ContactArea { .. } => "contact area",
            RefValue::SpringReactionSum { .. } => "force",
            RefValue::SpringStiffness { .. } => "spring stiffness",
            RefValue::LoadFactor { .. } | RefValue::CaseCompleted { .. } => "load factor",
            RefValue::ControlDisplacement { .. } => "displacement",
            RefValue::ModalLoadParticipation { .. } => "participation",
            RefValue::BucklingFactor { .. } => "buckling factor",
            RefValue::BucklingShape { .. } => "buckling shape",
            RefValue::BucklingShapeOverlap { .. } => "buckling shape overlap",
        }
    }

    /// The combination step this value is for (None for load cases and one-valued combinations).
    fn step(&self) -> Result<Option<Step>, String> {
        let s = match self {
            RefValue::Disp { step, .. }
            | RefValue::Reaction { step, .. }
            | RefValue::Force { step, .. }
            | RefValue::Station { step, .. }
            | RefValue::ReactionSum { step, .. }
            | RefValue::BaseReaction { step, .. }
            | RefValue::JointDrift { step, .. }
            | RefValue::StoryDrift { step, .. }
            | RefValue::StoryForce { step, .. }
            | RefValue::Pier { step, .. }
            | RefValue::Spandrel { step, .. }
            | RefValue::Shell { step, .. }
            | RefValue::LinkDeformation { step, .. }
            | RefValue::HingeMoment { step, .. }
            | RefValue::HingeRotation { step, .. }
            | RefValue::FiberStress { step, .. }
            | RefValue::FiberStrain { step, .. }
            | RefValue::SoilPressure { step, .. }
            | RefValue::ContactLength { step, .. }
            | RefValue::ContactArea { step, .. }
            | RefValue::SpringReactionSum { step, .. }
            | RefValue::SpringStiffness { step, .. }
            | RefValue::LoadFactor { step, .. }
            | RefValue::CaseCompleted { step, .. }
            | RefValue::ControlDisplacement { step, .. } => step,
            RefValue::Period { .. }
            | RefValue::Frequency { .. }
            | RefValue::Eigenvalue { .. }
            | RefValue::MassRatio { .. }
            | RefValue::ModeShape { .. }
            | RefValue::Centre { .. }
            | RefValue::ModalLoadParticipation { .. }
            | RefValue::BucklingFactor { .. }
            | RefValue::BucklingShape { .. }
            | RefValue::BucklingShapeOverlap { .. }
            | RefValue::Velocity { .. }
            | RefValue::Acceleration { .. }
            | RefValue::FreeDecayDampingRatio { .. }
            | RefValue::DampingCoefficient { .. } => return Ok(None),
        };
        match s {
            None => Ok(None),
            Some(serde_json::Value::String(t)) if t == "max" => Ok(Some(Step::Max)),
            Some(serde_json::Value::String(t)) if t == "min" => Ok(Some(Step::Min)),
            Some(serde_json::Value::Number(n)) if n.as_u64().is_some_and(|n| n >= 1) => {
                Ok(Some(Step::Number(n.as_u64().unwrap() as usize)))
            }
            Some(other) => Err(format!(
                "unknown step {other} (max, min or a step number from 1)"
            )),
        }
    }

    fn label(&self) -> String {
        let step = match self.step() {
            Ok(Some(Step::Max)) => " (max)".to_string(),
            Ok(Some(Step::Min)) => " (min)".to_string(),
            Ok(Some(Step::Number(n))) => format!(" (step {n})"),
            _ => String::new(),
        };
        format!("{}{step}", self.label_without_step())
    }

    fn label_without_step(&self) -> String {
        match self {
            RefValue::Disp {
                case, node, dof, ..
            } => format!("{case} disp node {node} {dof}"),
            RefValue::Reaction {
                case, node, dof, ..
            } => format!("{case} reaction node {node} {dof}"),
            RefValue::Force {
                case,
                element,
                at,
                ordinal,
                comp,
                ..
            } => {
                let at = match (ordinal, at) {
                    (Some(k), _) => format!("row {k}"),
                    (None, At::End(s)) => s.clone(),
                    (None, At::Distance(x)) => format!("x={x}"),
                };
                format!("{case} element {element} {at} {comp}")
            }
            RefValue::Station {
                case,
                element,
                ordinal,
                comp,
                ..
            } => format!("{case} element {element} station row {ordinal} {comp}"),
            RefValue::ReactionSum {
                case, nodes, dof, ..
            } => format!("{case} reaction sum over {} joints {dof}", nodes.len()),
            RefValue::BaseReaction { case, dof, .. } => format!("{case} base reaction {dof}"),
            RefValue::JointDrift {
                case, node, dir, ..
            } => format!("{case} joint drift node {node} {dir}"),
            RefValue::StoryDrift {
                case, story, dir, ..
            } => format!("{case} story drift {story} {dir}"),
            RefValue::StoryForce {
                case,
                story,
                at,
                comp,
                ..
            } => format!("{case} story force {story} {at} {comp}"),
            RefValue::Pier {
                case,
                story,
                label,
                at,
                comp,
                ..
            } => format!("{case} pier {label} {story} {at} {comp}"),
            RefValue::Spandrel {
                case,
                story,
                label,
                at,
                comp,
                ..
            } => format!("{case} spandrel {label} {story} {at} {comp}"),
            RefValue::Shell {
                case,
                area,
                node,
                comp,
                ..
            } => format!("{case} area {area} node {node} {comp}"),
            RefValue::Period { mode, case, .. }
            | RefValue::Frequency { mode, case, .. }
            | RefValue::Eigenvalue { mode, case, .. } => format!(
                "{}mode {mode} {}",
                case.as_ref().map_or_else(String::new, |c| format!("{c} ")),
                self.class()
            ),
            RefValue::MassRatio { mode, dof, .. } => format!("mode {mode} mass ratio {dof}"),
            RefValue::ModalLoadParticipation {
                case,
                direction,
                participation,
                ..
            } => format!("{case} {direction} {participation} participation"),
            RefValue::ModeShape {
                mode, node, dof, ..
            } => format!("mode {mode} shape node {node} {dof}"),
            RefValue::BucklingFactor { case, mode, .. } => format!("{case} buckling factor {mode}"),
            RefValue::BucklingShape {
                case,
                mode,
                node,
                dof,
                ..
            } => format!("{case} buckling mode {mode} shape node {node} {dof}"),
            RefValue::BucklingShapeOverlap {
                case,
                mode,
                half_waves,
                ..
            } => format!(
                "{case} buckling mode {mode} overlap with {} x {} half-waves",
                half_waves[0], half_waves[1]
            ),
            RefValue::Centre {
                story,
                diaphragm,
                comp,
                ..
            } => format!("centres {story} {diaphragm} {comp}"),
            RefValue::LinkDeformation {
                case, element, dof, ..
            } => format!("{case} link deformation {element} {dof}"),
            RefValue::Velocity {
                case,
                node,
                dof,
                frame,
                ..
            } => match frame {
                KinematicFrame::Relative => format!("{case} velocity node {node} {dof}"),
                KinematicFrame::Absolute => format!("{case} velocity (absolute) node {node} {dof}"),
            },
            RefValue::Acceleration {
                case,
                node,
                dof,
                frame,
                ..
            } => match frame {
                KinematicFrame::Relative => format!("{case} acceleration node {node} {dof}"),
                KinematicFrame::Absolute => {
                    format!("{case} acceleration (absolute) node {node} {dof}")
                }
            },
            RefValue::FreeDecayDampingRatio { case, .. } => {
                format!("{case} free-decay damping ratio")
            }
            RefValue::DampingCoefficient { case, .. } => format!("{case} damping coefficient"),
            RefValue::HingeMoment {
                case,
                element,
                comp,
                relative_distance,
                ..
            } => format!("{case} hinge moment {element}@{relative_distance} {comp}"),
            RefValue::HingeRotation {
                case,
                element,
                dof,
                relative_distance,
                ..
            } => format!("{case} hinge rotation {element}@{relative_distance} {dof}"),
            RefValue::FiberStress {
                case, wall, fiber, ..
            } => format!("{case} wall {wall} {fiber} stress"),
            RefValue::FiberStrain {
                case, wall, fiber, ..
            } => format!("{case} wall {wall} {fiber} strain"),
            RefValue::SoilPressure { case, node, .. } => {
                format!("{case} soil pressure node {node}")
            }
            RefValue::ContactLength { case, region, .. } => {
                format!("{case} contact length {region}")
            }
            RefValue::ContactArea { case, region, .. } => format!("{case} contact area {region}"),
            RefValue::SpringReactionSum {
                case,
                region,
                component,
                ..
            } => format!("{case} spring reaction sum {region} {component}"),
            RefValue::SpringStiffness { case, node, .. } => {
                format!("{case} spring stiffness node {node}")
            }
            RefValue::LoadFactor { case, .. } => format!("{case} load factor"),
            RefValue::CaseCompleted { case, .. } => format!("{case} completed"),
            RefValue::ControlDisplacement {
                case, coordinate, ..
            } => format!("{case} {coordinate} displacement"),
        }
    }

    /// The case a value is of (None for the modal results and the centres).
    fn case(&self) -> Option<&Id> {
        match self {
            RefValue::Disp { case, .. }
            | RefValue::Reaction { case, .. }
            | RefValue::Force { case, .. }
            | RefValue::Station { case, .. }
            | RefValue::ReactionSum { case, .. }
            | RefValue::JointDrift { case, .. }
            | RefValue::StoryDrift { case, .. }
            | RefValue::StoryForce { case, .. }
            | RefValue::Pier { case, .. }
            | RefValue::Spandrel { case, .. }
            | RefValue::BaseReaction { case, .. }
            | RefValue::Shell { case, .. }
            | RefValue::LinkDeformation { case, .. }
            | RefValue::Velocity { case, .. }
            | RefValue::Acceleration { case, .. }
            | RefValue::FreeDecayDampingRatio { case, .. }
            | RefValue::DampingCoefficient { case, .. }
            | RefValue::HingeMoment { case, .. }
            | RefValue::HingeRotation { case, .. }
            | RefValue::FiberStress { case, .. }
            | RefValue::FiberStrain { case, .. }
            | RefValue::SoilPressure { case, .. }
            | RefValue::ContactLength { case, .. }
            | RefValue::ContactArea { case, .. }
            | RefValue::SpringReactionSum { case, .. }
            | RefValue::SpringStiffness { case, .. }
            | RefValue::LoadFactor { case, .. }
            | RefValue::CaseCompleted { case, .. }
            | RefValue::ControlDisplacement { case, .. }
            | RefValue::BucklingFactor { case, .. }
            | RefValue::BucklingShape { case, .. }
            | RefValue::BucklingShapeOverlap { case, .. } => Some(case),
            RefValue::Period { case, .. }
            | RefValue::Frequency { case, .. }
            | RefValue::Eigenvalue { case, .. } => case.as_ref(),
            RefValue::MassRatio { .. }
            | RefValue::ModeShape { .. }
            | RefValue::Centre { .. }
            | RefValue::ModalLoadParticipation { .. } => None,
        }
    }

    fn lookup(&self, model: &Model, results: &Results) -> Result<f64, String> {
        self.lookup_at(model, results, None, None, None)
    }

    /// The value in OSAB's results; `state` the row's saved state: of a case with steps,
    /// `initial` its step 0, `final` its last saved step, and `level`/`control` match an
    /// intermediate saved step within round-off.
    fn lookup_at(
        &self,
        model: &Model,
        results: &Results,
        state: Option<&str>,
        level: Option<f64>,
        control: Option<f64>,
    ) -> Result<f64, String> {
        let not_found = || format!("{}: not found in OSAB results", self.label());
        let idx = |names: &[&str], name: &str| {
            names.iter().position(|n| *n == name).ok_or_else(not_found)
        };
        let saved = |case: &Id| -> Vec<usize> {
            results
                .cases
                .iter()
                .filter(|c| {
                    &c.id == case && matches!(c.saved, Some(crate::results::Saved::Step { .. }))
                })
                .filter_map(|c| match c.step {
                    Some(Step::Number(n)) => Some(n),
                    _ => None,
                })
                .collect()
        };
        let explicit_step = self.step()?;
        let is_fiber = matches!(
            self,
            RefValue::FiberStress { .. } | RefValue::FiberStrain { .. }
        );
        if is_fiber
            && level.is_none()
            && control.is_none()
            && state.is_none()
            && matches!(explicit_step, Some(Step::Number(_)))
            && self.case().is_some_and(|id| {
                model
                    .load_cases
                    .iter()
                    .any(|c| &c.id == id && c.nonlinear.is_some())
            })
        {
            return Err(format!(
                "{}: stepped nonlinear fiber row must match by `level`, `control`, or `state`, not raw `step`",
                self.label()
            ));
        }
        let step = if let (Some(case), Some(target)) = (self.case(), level) {
            let tol = 1e-9 * target.abs().max(1.0);
            let matched = results
                .cases
                .iter()
                .find(|c| {
                    &c.id == case
                        && matches!(c.saved, Some(crate::results::Saved::Step { .. }))
                        && c.level.is_some_and(|l| (l - target).abs() <= tol)
                })
                .and_then(|c| c.step)
                .ok_or_else(|| {
                    format!(
                        "{}: no saved step at load level {target} within round-off",
                        self.label()
                    )
                })?;
            Some(matched)
        } else if let (Some(case), Some(target)) = (self.case(), control) {
            let tol = 1e-9 * target.abs().max(1.0);
            let ctrl = model
                .load_cases
                .iter()
                .find(|c| &c.id == case)
                .and_then(|c| c.nonlinear.as_ref())
                .and_then(|n| n.control.as_ref())
                .ok_or_else(|| {
                    format!(
                        "{}: case {case} has no nonlinear control for control={target}",
                        self.label()
                    )
                })?;
            let ctrl_joint = ctrl.joint.as_ref().ok_or_else(|| {
                format!(
                    "{}: case {case} nonlinear control has no joint for control={target}",
                    self.label()
                )
            })?;
            let ctrl_dof = ctrl.dof.ok_or_else(|| {
                format!(
                    "{}: case {case} nonlinear control has no dof for control={target}",
                    self.label()
                )
            })?;
            let dof_idx = idx(&DOF_NAMES, &format!("{ctrl_dof:?}").to_ascii_lowercase())?;
            let matched = results
                .cases
                .iter()
                .find(|c| {
                    &c.id == case
                        && matches!(c.saved, Some(crate::results::Saved::Step { .. }))
                        && c.displacement(ctrl_joint)
                            .is_some_and(|d| (d.as_array()[dof_idx] - target).abs() <= tol)
                })
                .and_then(|c| c.step)
                .ok_or_else(|| {
                    format!(
                        "{}: no saved step at control value {target} within round-off",
                        self.label()
                    )
                })?;
            Some(matched)
        } else {
            match (self.case().map(saved), state, explicit_step) {
                (Some(steps), Some("initial"), _) if !steps.is_empty() => Some(Step::Number(0)),
                (Some(steps), Some("final"), _) if !steps.is_empty() => {
                    Some(Step::Number(*steps.last().expect("not empty")))
                }
                (_, None, Some(s)) => Some(s),
                (Some(steps), None, None) if !steps.is_empty() => {
                    Some(Step::Number(*steps.last().expect("not empty")))
                }
                _ => explicit_step,
            }
        };
        match self {
            RefValue::Disp {
                case, node, dof, ..
            } => {
                let d = results
                    .case_step(case, step)
                    .and_then(|c| c.displacement(node))
                    .ok_or_else(not_found)?;
                Ok(d.as_array()[idx(&DOF_NAMES, dof)?])
            }
            RefValue::Reaction {
                case, node, dof, ..
            } => {
                let r = results
                    .case_step(case, step)
                    .and_then(|c| c.reaction(node))
                    .ok_or_else(not_found)?;
                Ok(r.as_array()[idx(&FORCE_NAMES, dof)?])
            }
            RefValue::Force {
                case,
                element,
                at,
                station,
                ordinal,
                comp,
                ..
            } => {
                let e = results
                    .case_step(case, step)
                    .and_then(|c| c.frame(element).or_else(|| c.link(element)))
                    .ok_or_else(not_found)?;
                if let Some(k) = ordinal {
                    let s = e.stations.get(k.wrapping_sub(1)).ok_or_else(not_found)?;
                    let f = [s.P, s.V2, s.V3, s.T, s.M2, s.M3];
                    return Ok(f[idx(&STATION_NAMES, comp)?]);
                }
                let f = match at {
                    At::End(s) if s == "i" => e.forces_at_side(station.unwrap_or(0.0), Side::Right),
                    At::End(s) if s == "j" => {
                        e.forces_at_side(station.unwrap_or(e.length), Side::Left)
                    }
                    At::End(_) => return Err(not_found()),
                    At::Distance(x) => e.forces_at(*x),
                };
                Ok(f[idx(&STATION_NAMES, comp)?])
            }
            RefValue::Station {
                case,
                element,
                ordinal,
                comp,
                ..
            } => {
                let e = results
                    .case_step(case, step)
                    .and_then(|c| c.frame(element))
                    .ok_or_else(not_found)?;
                if comp == "count" {
                    return Ok(e.stations.len() as f64);
                }
                let k = ordinal.wrapping_sub(1);
                let s = e.stations.get(k).ok_or_else(not_found)?;
                match comp.as_str() {
                    "x" => Ok(s.x),
                    "relative" => Ok(s.x / e.length),
                    "element_x" => Ok(element_x(e, k)),
                    _ => Err(format!("unknown station comp {comp}")),
                }
            }
            RefValue::ReactionSum {
                case, nodes, dof, ..
            } => {
                let c = results.case_step(case, step).ok_or_else(not_found)?;
                let d = idx(&FORCE_NAMES, dof)?;
                // "*": every joint with a reaction (mesh joints the mesh step restrained included).
                if nodes.len() == 1 && nodes[0].0 == "*" {
                    return Ok(c.reactions.iter().map(|r| r.values.as_array()[d]).sum());
                }
                nodes.iter().try_fold(0.0, |s, n| {
                    Ok(s + c.reaction(n).ok_or_else(not_found)?.as_array()[d])
                })
            }
            RefValue::JointDrift {
                case, node, dir, ..
            } => {
                let d = ["x", "y"]
                    .iter()
                    .position(|x| x == dir)
                    .ok_or_else(not_found)?;
                let j = results
                    .case_step(case, step)
                    .and_then(|c| c.joint_drifts.iter().find(|j| &j.node == node))
                    .ok_or_else(not_found)?;
                Ok(j.drift[d].abs())
            }
            RefValue::StoryDrift {
                case, story, dir, ..
            } => {
                let of = |step: Option<Step>| {
                    results.case_step(case, step).and_then(|c| {
                        c.story_drifts
                            .iter()
                            .find(|s| &s.story == story && s.dir.eq_ignore_ascii_case(dir))
                            .map(|s| s.drift)
                    })
                };
                // No step of a case with a maximum and a minimum: the larger of the two (a story drift is a
                // size).
                match (step, of(step)) {
                    (_, Some(d)) => Ok(d),
                    (None, None) => match (of(Some(Step::Max)), of(Some(Step::Min))) {
                        (Some(a), Some(b)) => Ok(a.max(b)),
                        _ => Err(not_found()),
                    },
                    _ => Err(not_found()),
                }
            }
            RefValue::StoryForce {
                case,
                story,
                at,
                comp,
                ..
            } => {
                let s = results
                    .case_step(case, step)
                    .and_then(|c| c.story_forces.iter().find(|s| &s.story == story))
                    .ok_or_else(not_found)?;
                let v = match at.as_str() {
                    "top" => s.top,
                    "bottom" => s.bottom,
                    _ => return Err(not_found()),
                };
                Ok(v[idx(&crate::story::FORCE_NAMES, comp)?])
            }
            RefValue::Pier {
                case,
                story,
                label,
                at,
                comp,
                ..
            } => {
                let p = results
                    .case_step(case, step)
                    .and_then(|c| {
                        c.pier_forces
                            .iter()
                            .find(|p| &p.story == story && &p.pier == label)
                    })
                    .ok_or_else(not_found)?;
                let v = match at.as_str() {
                    "top" => p.top,
                    "bottom" => p.bottom,
                    _ => return Err(not_found()),
                };
                Ok(v[idx(&crate::piers::FORCE_NAMES, comp)?])
            }
            RefValue::Spandrel {
                case,
                story,
                label,
                at,
                comp,
                ..
            } => {
                let s = results
                    .case_step(case, step)
                    .and_then(|c| {
                        c.spandrel_forces
                            .iter()
                            .find(|s| &s.story == story && &s.spandrel == label)
                    })
                    .ok_or_else(not_found)?;
                let v = match at.as_str() {
                    "left" => s.left,
                    "right" => s.right,
                    _ => return Err(not_found()),
                };
                Ok(v[idx(&crate::piers::FORCE_NAMES, comp)?])
            }
            RefValue::BaseReaction { case, dof, .. } => {
                let b = results
                    .case_step(case, step)
                    .and_then(|c| c.base_reaction)
                    .ok_or_else(not_found)?;
                Ok(b[idx(&FORCE_NAMES, dof)?])
            }
            RefValue::Shell {
                case,
                area,
                element,
                node,
                comp,
                ..
            } => {
                let c = results
                    .case_step(case, step)
                    .and_then(|c| c.shell_corner(area, element.as_ref(), node))
                    .ok_or_else(not_found)?;
                Ok(c.as_array()[idx(&SHELL_NAMES, comp)?])
            }
            RefValue::Period {
                mode, case: None, ..
            } => Ok(results.mode(*mode).ok_or_else(not_found)?.period),
            RefValue::Frequency {
                mode, case: None, ..
            } => Ok(results.mode(*mode).ok_or_else(not_found)?.frequency),
            RefValue::Eigenvalue {
                mode, case: None, ..
            } => Ok(results.mode(*mode).ok_or_else(not_found)?.eigenvalue),
            RefValue::Period {
                mode,
                case: Some(c),
                ..
            } => Ok(results.mode_of(c, *mode).ok_or_else(not_found)?.period),
            RefValue::Frequency {
                mode,
                case: Some(c),
                ..
            } => Ok(results.mode_of(c, *mode).ok_or_else(not_found)?.frequency),
            RefValue::Eigenvalue {
                mode,
                case: Some(c),
                ..
            } => Ok(results.mode_of(c, *mode).ok_or_else(not_found)?.eigenvalue),
            RefValue::MassRatio { mode, dof, .. } => {
                Ok(results.mode(*mode).ok_or_else(not_found)?.mass_ratio[idx(&DOF_NAMES, dof)?])
            }
            RefValue::BucklingFactor { case, mode, .. } => Ok(buckling_mode(results, case, *mode)
                .ok_or_else(not_found)?
                .factor),
            RefValue::BucklingShape {
                case,
                mode,
                node,
                dof,
                ..
            } => {
                let m = buckling_mode(results, case, *mode).ok_or_else(not_found)?;
                let v = m
                    .shape
                    .iter()
                    .find(|v| &v.node == node)
                    .ok_or_else(not_found)?;
                Ok(v.values.as_array()[idx(&DOF_NAMES, dof)?])
            }
            RefValue::BucklingShapeOverlap {
                case,
                mode,
                half_waves,
                ..
            } => {
                let m = buckling_mode(results, case, *mode).ok_or_else(not_found)?;
                // The plate: the areas with a corner that moves, and their joints.
                let uz: std::collections::HashMap<&Id, f64> =
                    m.shape.iter().map(|v| (&v.node, v.values.uz)).collect();
                let top = uz.values().fold(0.0f64, |a, b| a.max(b.abs()));
                let moves = |id: &Id| uz.get(id).is_some_and(|w| w.abs() > 1e-9 * top);
                let mut joints: Vec<&Id> = model
                    .areas
                    .iter()
                    .filter(|a| a.nodes.iter().any(moves))
                    .flat_map(|a| &a.nodes)
                    .collect();
                joints.sort();
                joints.dedup();
                let at = |id: &Id| model.nodes.iter().find(|n| &n.id == id).map(|n| (n.x, n.y));
                let pts: Vec<(f64, f64, f64)> = joints
                    .into_iter()
                    .filter_map(|id| {
                        at(id).map(|(x, y)| (x, y, uz.get(id).copied().unwrap_or(0.0)))
                    })
                    .collect();
                let (x0, x1) = pts
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
                        (a.min(p.0), b.max(p.0))
                    });
                let (y0, y1) = pts
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
                        (a.min(p.1), b.max(p.1))
                    });
                let pi = std::f64::consts::PI;
                let (mut dot, mut aa, mut ss) = (0.0, 0.0, 0.0);
                for (x, y, w) in pts {
                    let s = (half_waves[0] as f64 * pi * (x - x0) / (x1 - x0)).sin()
                        * (half_waves[1] as f64 * pi * (y - y0) / (y1 - y0)).sin();
                    dot += w * s;
                    aa += w * w;
                    ss += s * s;
                }
                Ok(dot.abs() / (aa * ss).sqrt())
            }
            RefValue::ModalLoadParticipation {
                case,
                direction,
                participation,
                ..
            } => {
                let p = results
                    .modal_cases()
                    .find(|m| &m.id == case)
                    .and_then(|m| {
                        m.load_participation.iter().find(|l| {
                            l.kind == "acceleration" && l.name.eq_ignore_ascii_case(direction)
                        })
                    })
                    .ok_or_else(not_found)?;
                Ok(match participation.as_str() {
                    "stat" => p.static_percent,
                    "dyn" => p.dynamic_percent,
                    _ => return Err(not_found()),
                } / 100.0)
            }
            RefValue::ModeShape {
                case,
                mode,
                node,
                dof,
                ..
            } => {
                let d = match case {
                    Some(c) => results.mode_of(c, *mode),
                    None => results.mode(*mode),
                }
                .and_then(|m| m.shape_at(node))
                .ok_or_else(not_found)?;
                Ok(d.as_array()[idx(&DOF_NAMES, dof)?])
            }
            RefValue::Centre {
                story,
                diaphragm,
                comp,
                ..
            } => {
                let c = results
                    .diaphragm_centers
                    .iter()
                    .find(|c| &c.story == story && &c.diaphragm == diaphragm)
                    .ok_or_else(not_found)?;
                let v = match comp.as_str() {
                    "mass_x" => Some(c.mass_x),
                    "mass_y" => Some(c.mass_y),
                    "xcm" => c.xcm,
                    "ycm" => c.ycm,
                    "cum_mass_x" => Some(c.cum_mass_x),
                    "cum_mass_y" => Some(c.cum_mass_y),
                    "xccm" => c.xccm,
                    "yccm" => c.yccm,
                    "xcr" => c.xcr,
                    "ycr" => c.ycr,
                    _ => None,
                };
                v.ok_or_else(not_found)
            }
            RefValue::LinkDeformation {
                case, element, dof, ..
            } => {
                // The case's stored deformations of its links with a law.
                let d = ["U1", "U2", "U3", "R1", "R2", "R3"]
                    .iter()
                    .position(|x| x == dof)
                    .ok_or_else(|| format!("{}: unknown direction {dof}", self.label()))?;
                let c = results.case_step(case, step).ok_or_else(not_found)?;
                c.link_deformations
                    .iter()
                    .find(|l| &l.element == element)
                    .map(|l| l.u[d])
                    .ok_or_else(not_found)
            }
            RefValue::HingeMoment {
                case,
                element,
                comp,
                relative_distance,
                ..
            } => {
                let link_id =
                    hinge_link_id(model, element, *relative_distance).ok_or_else(not_found)?;
                let (dir_name, comp_idx) = force_to_link_dir(comp)
                    .ok_or_else(|| format!("{}: unknown component {comp}", self.label()))?;
                let c = results.case_step(case, step).ok_or_else(not_found)?;
                if let Some(row) = c
                    .components
                    .iter()
                    .find(|r| r.element == link_id && r.direction == dir_name)
                {
                    return Ok(row.force);
                }
                c.links
                    .iter()
                    .find(|l| l.element == link_id)
                    .and_then(|l| l.stations.first())
                    .map(|s| [s.P, s.V2, s.V3, s.T, s.M2, s.M3][comp_idx])
                    .ok_or_else(not_found)
            }
            RefValue::HingeRotation {
                case,
                element,
                dof,
                relative_distance,
                ..
            } => {
                let link_id =
                    hinge_link_id(model, element, *relative_distance).ok_or_else(not_found)?;
                let c = results.case_step(case, step).ok_or_else(not_found)?;
                c.components
                    .iter()
                    .find(|r| r.element == link_id && r.direction == dof.as_str())
                    .map(|r| r.plastic)
                    .ok_or_else(not_found)
            }
            RefValue::FiberStress {
                case, wall, fiber, ..
            } => {
                // Read from stored `components` rows: stress = force / fiber area.
                let (_, fiber_area) = wall_fiber_geometry(model, wall, fiber)?;
                let c = results.case_step(case, step).ok_or_else(not_found)?;
                c.components
                    .iter()
                    .find(|r| &r.element == wall && r.direction == fiber.as_str())
                    .map(|r| r.force / fiber_area)
                    .ok_or_else(|| {
                        format!(
                            "{}: stored component ({wall}, {fiber}) not found in case {case}",
                            self.label()
                        )
                    })
            }
            RefValue::FiberStrain {
                case, wall, fiber, ..
            } => {
                // Read from stored `components` rows: strain = fiber deformation / wall height.
                let (wall_height, _) = wall_fiber_geometry(model, wall, fiber)?;
                let c = results.case_step(case, step).ok_or_else(not_found)?;
                c.components
                    .iter()
                    .find(|r| &r.element == wall && r.direction == fiber.as_str())
                    .map(|r| r.deformation / wall_height)
                    .ok_or_else(|| {
                        format!(
                            "{}: stored component ({wall}, {fiber}) not found in case {case}",
                            self.label()
                        )
                    })
            }
            RefValue::SoilPressure { case, node, .. } => {
                // The case's stored soil pressure at the joint (the first element that has it).
                let c = results.case_step(case, step).ok_or_else(not_found)?;
                c.soil_pressures
                    .iter()
                    .find(|p| &p.node == node)
                    .map(|p| p.pressure)
                    .ok_or_else(not_found)
            }
            RefValue::ContactLength { case, region, .. } => {
                let c = results.case_step(case, step).ok_or_else(not_found)?;
                let mut joints: Vec<(usize, &crate::model::Node)> = model
                    .nodes
                    .iter()
                    .filter_map(|n| {
                        let rest = n.id.0.strip_prefix(region.as_str())?.strip_prefix('_')?;
                        Some((rest.parse::<usize>().ok()?, n))
                    })
                    .collect();
                joints.sort_by_key(|(i, _)| *i);
                // The approach to each joint's spring: positive where it is engaged.
                let approach = |n: &crate::model::Node| -> Result<f64, String> {
                    let spring = model
                        .springs
                        .iter()
                        .find(|s| s.node == n.id)
                        .ok_or_else(not_found)?;
                    let (d, sided) = spring.one_sided.iter().next().ok_or_else(not_found)?;
                    let dof = idx(&DOF_NAMES, d)?;
                    let u = c.displacement(&n.id).ok_or_else(not_found)?.as_array()[dof];
                    Ok(match sided {
                        OneSided::Compression => -u,
                        OneSided::Tension => u,
                    })
                };
                let mut length = 0.0;
                for w in joints.windows(2) {
                    let (l, r) = (w[0].1, w[1].1);
                    let width =
                        ((r.x - l.x).powi(2) + (r.y - l.y).powi(2) + (r.z - l.z).powi(2)).sqrt();
                    let (a, b) = (approach(l)?, approach(r)?);
                    if a.min(b) >= 0.0 && a.max(b) > 0.0 {
                        length += width;
                    } else if a.min(b) < 0.0 && 0.0 < a.max(b) {
                        length += width * a.max(b) / (a - b).abs();
                    }
                }
                Ok(length)
            }
            RefValue::ContactArea { case, region, .. } => {
                let c = results.case_step(case, step).ok_or_else(not_found)?;
                let prefix = format!("{region}_");
                let mut area = 0.0;
                for a in model.areas.iter().filter(|a| a.id.0.starts_with(&prefix)) {
                    let (k, normal, sided) = match a
                        .area_spring
                        .as_ref()
                        .and_then(|id| model.area_spring_props.iter().find(|p| &p.id == id))
                    {
                        Some(p) => (p.u3, area_normal(model, &a.nodes), p.one_sided.get("u3")),
                        None => continue,
                    };
                    if k <= 0.0 {
                        continue;
                    }
                    let normal = normal.ok_or_else(not_found)?;
                    let mut corner = Vec::new();
                    for n in &a.nodes {
                        let node = model
                            .nodes
                            .iter()
                            .find(|x| &x.id == n)
                            .ok_or_else(not_found)?;
                        let d = c.displacement(n).ok_or_else(not_found)?.as_array();
                        let un: f64 = (0..3).map(|a| d[a] * normal[a]).sum();
                        let approach = match sided {
                            Some(OneSided::Tension) => un,
                            _ => -un,
                        };
                        corner.push(([node.x, node.y, node.z], approach));
                    }
                    for t in 1..corner.len() - 1 {
                        area += engaged_part([corner[0], corner[t], corner[t + 1]]);
                    }
                }
                Ok(area)
            }
            RefValue::SpringReactionSum {
                case,
                region,
                component,
                ..
            } => {
                let c = results.case_step(case, step).ok_or_else(not_found)?;
                let Some(region) = region.strip_suffix("_off_base") else {
                    return Err(format!("{}: only <region>_off_base is read", self.label()));
                };
                if component != "normal" {
                    return Err(format!(
                        "{}: only the normal component is read",
                        self.label()
                    ));
                }
                let prefix = format!("{region}_");
                let mut seen: Vec<&Id> = Vec::new();
                let mut sum = 0.0;
                for a in model.areas.iter().filter(|a| a.id.0.starts_with(&prefix)) {
                    let normal = area_normal(model, &a.nodes).ok_or_else(not_found)?;
                    for n in &a.nodes {
                        if seen.contains(&n) || held_along(model, n, normal) {
                            continue;
                        }
                        seen.push(n);
                        // The springs' reaction along the areas' local 3.
                        let r = c.reaction(n).map_or([0.0; 6], |r| r.as_array());
                        sum += (0..3).map(|d| r[d] * normal[d]).sum::<f64>();
                    }
                }
                Ok(sum)
            }
            RefValue::SpringStiffness { case, node, .. } => {
                let c = results.case_step(case, step).ok_or_else(not_found)?;
                let (_, normal, _) = area_spring_at(model, node).ok_or_else(not_found)?;
                let d = c.displacement(node).ok_or_else(not_found)?.as_array();
                let r = c.reaction(node).ok_or_else(not_found)?.as_array();
                let along = |v: &[f64; 6]| (0..3).map(|a| v[a] * normal[a]).sum::<f64>();
                Ok(-along(&r) / along(&d))
            }
            RefValue::LoadFactor { case, .. } => {
                let c = results.case_step(case, step).ok_or_else(not_found)?;
                // Under load control, of the case's patterns as they are (a scale common to them all).
                let lc = model.load_cases.iter().find(|x| &x.id == case);
                let load_controlled =
                    lc.is_some_and(|x| x.nonlinear.as_ref().is_some_and(|n| n.control.is_none()));
                let scale = match lc.map(|x| &x.loads[..]) {
                    Some([first, rest @ ..])
                        if load_controlled && rest.iter().all(|l| l.scale == first.scale) =>
                    {
                        first.scale
                    }
                    _ => 1.0,
                };
                Ok(c.level.unwrap_or(1.0) * scale)
            }
            RefValue::CaseCompleted { case, .. } => {
                // A case with steps: not stopped (its maximum says); another: at its whole load.
                if let Some(max) = results
                    .case_step(case, Some(Step::Max))
                    .filter(|c| matches!(c.saved, Some(crate::results::Saved::Bounds { .. })))
                {
                    return Ok(if max.stopped.is_none() { 1.0 } else { 0.0 });
                }
                let c = results.case_step(case, step).ok_or_else(not_found)?;
                Ok(if c.level.unwrap_or(1.0) == 1.0 {
                    1.0
                } else {
                    0.0
                })
            }
            RefValue::ControlDisplacement {
                case, coordinate, ..
            } => {
                if coordinate != "conjugate" {
                    return Err(format!("{}: unknown coordinate", self.label()));
                }
                let c = results.case_step(case, step).ok_or_else(not_found)?;
                let lc = model
                    .load_cases
                    .iter()
                    .find(|x| &x.id == case)
                    .ok_or_else(not_found)?;
                let (mut work, mut size) = (0.0f64, 0.0f64);
                for l in &lc.loads {
                    let p = model
                        .load_patterns
                        .iter()
                        .find(|p| p.id == l.pattern)
                        .ok_or_else(not_found)?;
                    for nl in &p.node_loads {
                        let d = c.displacement(&nl.node).ok_or_else(not_found)?.as_array();
                        for (k, f) in [nl.fx, nl.fy, nl.fz].into_iter().enumerate() {
                            work += (l.scale * f).abs() * d[k];
                            size += (l.scale * f).abs();
                        }
                    }
                }
                Ok(work / size)
            }
            RefValue::Velocity { .. }
            | RefValue::Acceleration { .. }
            | RefValue::FreeDecayDampingRatio { .. }
            | RefValue::DampingCoefficient { .. } => Err(format!(
                "{}: direct-history quantity requires a history lookup",
                self.label()
            )),
        }
    }

    /// Why this row is not checked by this version (None: it is checked).
    fn skipped(&self, row: &RefRow, model: &Model, left_out: &[Id]) -> Option<&'static str> {
        if row.role.as_deref() == Some("diagnostic") {
            return Some("diagnostic");
        }
        if self.case().is_some_and(|c| left_out.contains(c)) {
            return Some("cases left out of the package");
        }
        let with_steps = self.case().is_some_and(|id| {
            model
                .load_cases
                .iter()
                .any(|c| &c.id == id && c.nonlinear.as_ref().is_some_and(|n| n.has_steps()))
        });
        let state = row.state.as_deref();
        if state.is_some_and(|s| s != "final" && !(with_steps && s == "initial")) {
            return Some("saved states");
        }
        let nonlinear = self.case().is_some_and(|id| {
            model
                .load_cases
                .iter()
                .any(|c| &c.id == id && c.nonlinear.is_some())
        });
        let is_fiber = matches!(
            self,
            RefValue::FiberStress { .. } | RefValue::FiberStrain { .. }
        );
        if nonlinear
            && (matches!(self.step(), Ok(Some(Step::Number(_))))
                || row.level.is_some()
                || row.control.is_some())
            && !(is_fiber && with_steps)
        {
            return Some("saved steps");
        }
        None
    }
}

/// Height and fiber area of `fiber` (`fiber.N`, 1-based) on reinforced wall `wall`.
/// Fails by name if the wall does not exist, is not reinforced, or `fiber` is out of range.
fn wall_fiber_geometry(model: &Model, wall: &Id, fiber: &str) -> Result<(f64, f64), String> {
    let area = model
        .areas
        .iter()
        .find(|a| &a.id == wall)
        .ok_or_else(|| format!("unknown wall {wall}"))?;
    let sec = model
        .area_section(&area.section)
        .ok_or_else(|| format!("wall {wall}: unknown area section {}", area.section))?;
    if !area.reinforced(sec) {
        return Err(format!("wall {wall}: not a reinforced fiber wall"));
    }
    if area
        .insertion
        .is_some_and(|ins| ins.transform && ins.point != crate::model::areas::AreaCardinal::Middle)
        && model.insertion_offsets != crate::model::areas::InsertionOffsets::DrawingOnly
    {
        return Err(format!(
            "wall {wall}: active insertion offset is not supported by fiber_stress/fiber_strain (rigid arms shift element points)"
        ));
    }
    if area.user_mesh.is_some()
        || matches!(area.mesh, Some(crate::model::areas::AreaMesh::Size { .. }))
    {
        return Err(format!(
            "wall {wall}: meshed fiber wall is not supported by fiber_stress/fiber_strain (element height/width differ from object)"
        ));
    }
    let idx: usize = fiber
        .strip_prefix("fiber.")
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|&n| n >= 1)
        .ok_or_else(|| format!("wall {wall}: invalid fiber selector {fiber} (expected fiber.N)"))?;
    let p: Vec<[f64; 3]> = area
        .nodes
        .iter()
        .map(|id| {
            model
                .nodes
                .iter()
                .find(|n| &n.id == id)
                .map(|n| [n.x, n.y, n.z])
                .ok_or_else(|| format!("wall {wall}: unknown node {id}"))
        })
        .collect::<Result<_, _>>()?;
    if p.len() != 4 {
        return Err(format!("wall {wall}: fiber wall must have 4 nodes"));
    }
    let width = (p[0][0] - p[2][0]).hypot(p[0][1] - p[2][1]);
    let height = (p[0][2] - p[2][2]).abs();
    let section = model
        .fiber_section(sec, area.wall_reinforcement.as_ref())
        .map_err(|e| format!("wall {wall}: {e}"))?;
    let f = section
        .fibers(width, sec.thickness)
        .nth(idx - 1)
        .ok_or_else(|| format!("wall {wall}: fiber {fiber} does not exist"))?;
    Ok((height, f.area))
}

/// Whether a support holds joint `node` in a translation along `normal`.
/// Where the k-th output station row of an object frame lies on its analysis piece: from that piece's end i
/// (the frame's own x when it is not split). The object's rows are its pieces' rows in turn, those on its
/// clear length (`crate::objects` of the engine).
fn element_x(e: &crate::results::ElementResults, k: usize) -> f64 {
    let x = e.stations[k].x;
    if e.pieces.is_empty() {
        return x;
    }
    let tol = 1e-9 * e.length.max(1.0);
    let (a, b) = (e.offsets[0], e.length - e.offsets[1]);
    let mut rows = Vec::new();
    let mut start = 0.0;
    for p in &e.pieces {
        rows.extend(
            p.stations
                .iter()
                .filter(|s| start + s.x >= a - tol && start + s.x <= b + tol)
                .map(|s| s.x),
        );
        start += p.length;
    }
    if rows.len() == e.stations.len() {
        return rows[k];
    }
    // Rows the merge added (a clear end inside a piece): from the piece holding x.
    let mut start = 0.0;
    for p in &e.pieces {
        if x <= start + p.length + tol {
            return x - start;
        }
        start += p.length;
    }
    x - (start - e.pieces[e.pieces.len() - 1].length)
}

fn held_along(model: &Model, node: &Id, normal: [f64; 3]) -> bool {
    model.supports.iter().filter(|s| &s.node == node).any(|s| {
        let held = |d: &str| match &s.fix {
            crate::model::Fix::Preset(p) => p == "fixed" || p == "pinned",
            crate::model::Fix::List(l) => l.iter().any(|x| x == d),
        };
        ["ux", "uy", "uz"]
            .iter()
            .zip(normal)
            .any(|(d, n)| n.abs() > 1e-9 && held(d))
    })
}

/// An area's normal (its local 3 before any turn): the cross product of its diagonals (of its first two sides
/// for a triangle), from the order of its joints.
fn area_normal(model: &Model, nodes: &[Id]) -> Option<[f64; 3]> {
    let p: Vec<[f64; 3]> = nodes
        .iter()
        .map(|id| {
            model
                .nodes
                .iter()
                .find(|n| &n.id == id)
                .map(|n| [n.x, n.y, n.z])
        })
        .collect::<Option<_>>()?;
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let (u, v) = if p.len() == 4 {
        (sub(p[2], p[0]), sub(p[3], p[1]))
    } else {
        (sub(p[1], p[0]), sub(p[2], p[0]))
    };
    let n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    (l > 0.0).then(|| n.map(|x| x / l))
}

/// The area spring at a joint: the stiffness per area along local 3, the normal and its one-sided sense, from
/// the first area with an area spring that has the joint.
fn area_spring_at(model: &Model, node: &Id) -> Option<(f64, [f64; 3], Option<OneSided>)> {
    model.areas.iter().find_map(|a| {
        if !a.nodes.contains(node) {
            return None;
        }
        let p = model
            .area_spring_props
            .iter()
            .find(|p| Some(&p.id) == a.area_spring.as_ref())?;
        Some((
            p.u3,
            area_normal(model, &a.nodes)?,
            p.one_sided.get("u3").copied(),
        ))
    })
}

/// The part of a triangle (corners and the approach at each) where the approach is positive, the approach
/// linear over it.
fn engaged_part(t: [([f64; 3], f64); 3]) -> f64 {
    let area = |p: [f64; 3], q: [f64; 3], r: [f64; 3]| {
        let (u, v) = (
            [q[0] - p[0], q[1] - p[1], q[2] - p[2]],
            [r[0] - p[0], r[1] - p[1], r[2] - p[2]],
        );
        let n = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        0.5 * (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt()
    };
    let whole = area(t[0].0, t[1].0, t[2].0);
    let positive: Vec<usize> = (0..3).filter(|&i| t[i].1 > 0.0).collect();
    let cut = |i: usize, j: usize| {
        let (a, b) = (t[i].1, t[j].1);
        let s = a / (a - b);
        std::array::from_fn::<f64, 3, _>(|d| t[i].0[d] + s * (t[j].0[d] - t[i].0[d]))
    };
    match positive.len() {
        0 => 0.0,
        3 => whole,
        1 => {
            let i = positive[0];
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            area(t[i].0, cut(i, j), cut(i, k))
        }
        _ => {
            let i = (0..3)
                .find(|i| !positive.contains(i))
                .expect("one corner not engaged");
            let (j, k) = ((i + 1) % 3, (i + 2) % 3);
            whole - area(t[i].0, cut(i, j), cut(i, k))
        }
    }
}

/// The sign each mode's shape is compared with: the one that fits the benchmark values best.
/// Mode `mode` (from 1) of buckling case `case`.
fn buckling_mode<'r>(
    results: &'r Results,
    case: &Id,
    mode: usize,
) -> Option<&'r crate::results::BucklingMode> {
    results
        .buckling
        .iter()
        .find(|b| &b.id == case)?
        .modes
        .get(mode.checked_sub(1)?)
}

/// Per buckling case: which of OSAB's modes each reference mode is. The factors are listed by size, but the
/// order within a pair of equal size and opposite signs is free (a structure symmetric under a load that turns
/// with the reflection): each reference factor takes OSAB's unused factor nearest it, sign included.
fn buckling_modes(
    refs: &[&RefRow],
    results: &Results,
) -> std::collections::HashMap<(Id, usize), usize> {
    let mut wanted: std::collections::BTreeMap<Id, Vec<(usize, f64)>> = Default::default();
    for v in refs.iter().map(|r| &r.value) {
        if let RefValue::BucklingFactor { case, mode, value } = v {
            wanted
                .entry(case.clone())
                .or_default()
                .push((*mode, *value));
        }
    }
    let mut out = std::collections::HashMap::new();
    for (case, mut rows) in wanted {
        let Some(b) = results.buckling.iter().find(|b| b.id == case) else {
            continue;
        };
        rows.sort_by_key(|r| r.0);
        let mut used = vec![false; b.modes.len()];
        for (mode, value) in rows {
            let best = (0..b.modes.len()).filter(|&k| !used[k]).min_by(|&i, &j| {
                (b.modes[i].factor - value)
                    .abs()
                    .total_cmp(&(b.modes[j].factor - value).abs())
            });
            if let Some(k) = best {
                used[k] = true;
                out.insert((case.clone(), mode), k + 1);
            }
        }
    }
    out
}

/// A buckling row with its mode turned into OSAB's (see [`buckling_modes`]).
fn with_buckling_mode(
    v: &RefValue,
    modes: &std::collections::HashMap<(Id, usize), usize>,
) -> RefValue {
    let mut v = v.clone();
    if let RefValue::BucklingFactor { case, mode, .. }
    | RefValue::BucklingShape { case, mode, .. }
    | RefValue::BucklingShapeOverlap { case, mode, .. } = &mut v
    {
        if let Some(&k) = modes.get(&(case.clone(), *mode)) {
            *mode = k;
        }
    }
    v
}

/// Per buckling case and (OSAB's) mode: the sign that turns OSAB's shape to agree with the reference file (each
/// mode's sign is free).
fn buckling_signs(
    refs: &[&RefRow],
    modes: &std::collections::HashMap<(Id, usize), usize>,
    model: &Model,
    results: &Results,
) -> std::collections::HashMap<(Id, usize), f64> {
    let mut dots: std::collections::HashMap<(Id, usize), f64> = std::collections::HashMap::new();
    for v in refs.iter().map(|r| with_buckling_mode(&r.value, modes)) {
        if let RefValue::BucklingShape {
            case, mode, value, ..
        } = &v
        {
            if let Ok(o) = v.lookup(model, results) {
                *dots.entry((case.clone(), *mode)).or_insert(0.0) += o * value;
            }
        }
    }
    dots.into_iter()
        .map(|(k, d)| (k, if d < 0.0 { -1.0 } else { 1.0 }))
        .collect()
}

fn shape_signs(
    refs: &[&RefRow],
    model: &Model,
    results: &Results,
) -> std::collections::HashMap<(Option<Id>, usize), f64> {
    let mut dots: std::collections::HashMap<(Option<Id>, usize), f64> =
        std::collections::HashMap::new();
    for v in refs.iter().map(|r| &r.value) {
        if let RefValue::ModeShape {
            case, mode, value, ..
        } = v
        {
            if let Ok(o) = v.lookup(model, results) {
                *dots.entry((case.clone(), *mode)).or_insert(0.0) += o * value;
            }
        }
    }
    dots.into_iter()
        .map(|(m, d)| (m, if d < 0.0 { -1.0 } else { 1.0 }))
        .collect()
}

/// How a benchmark model is run: the analysis alone, or the mesh step and then the analysis.
pub type Runner<'a> = &'a dyn Fn(&Model) -> Result<Results, String>;

/// Runs one benchmark folder against every reference file it contains.
pub fn run_benchmark(dir: &Path, run: Runner) -> Result<Vec<Check>, String> {
    let name = dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let read =
        |p: PathBuf| std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()));
    // A package of several models (`fixtures`): each model with its own rows.
    let mut refs: Vec<(String, ReferenceFile)> = Vec::new();
    for file in reference_files(dir) {
        let mut v: serde_json::Value = serde_json::from_str(&read(dir.join(&file))?)
            .map_err(|e| format!("{name}/{file}: {e}"))?;
        // A `convergence` without `sizes` tells how the reference itself converged (its time steps, say): read
        // by people, not here.
        if v.get("convergence")
            .is_some_and(|c| c.get("sizes").is_none())
        {
            v.as_object_mut().map(|o| o.remove("convergence"));
        }
        // A diagnostic row (never checked) of a kind this reader does not know is left out.
        if let Some(rows) = v.get_mut("values").and_then(|r| r.as_array_mut()) {
            rows.retain(|row| {
                row.get("role").and_then(|r| r.as_str()) != Some("diagnostic")
                    || serde_json::from_value::<RefRow>(row.clone()).is_ok()
            });
        }
        let r: ReferenceFile =
            serde_json::from_value(v).map_err(|e| format!("{name}/{file}: {e}"))?;
        refs.push((file, r));
    }
    let fixtures = refs.iter().find_map(|(_, r)| r.fixtures.clone());
    match fixtures {
        None => run_model(dir, &name, &dir.join("model.json"), None, &refs, run),
        Some(map) => {
            let mut all = Vec::new();
            for (fx, path) in &map {
                all.extend(run_model(
                    dir,
                    &format!("{name}/{fx}"),
                    &dir.join(path),
                    Some(fx),
                    &refs,
                    run,
                )?);
            }
            Ok(all)
        }
    }
}

/// The quantity a row at a history's sample names, as the key of the monitor that follows it.
fn history_key(v: &RefValue) -> Option<String> {
    match v {
        RefValue::HingeMoment {
            element,
            relative_distance,
            comp,
            ..
        } => Some(format!("moment|{element}|{relative_distance}|{comp}")),
        RefValue::HingeRotation {
            element,
            relative_distance,
            dof,
            ..
        } => Some(format!("rotation|{element}|{relative_distance}|{dof}")),
        RefValue::Disp { node, dof, .. } => Some(format!("disp|{node}|{dof}")),
        RefValue::Velocity { node, dof, .. } => Some(format!("vel|{node}|{dof}")),
        RefValue::Acceleration { node, dof, .. } => Some(format!("acc|{node}|{dof}")),
        RefValue::BaseReaction { dof, .. } => Some(format!("base|{dof}")),
        RefValue::StoryDrift { story, dir, .. } => Some(format!("drift|{story}|{dir}")),
        RefValue::LinkDeformation { element, dof, .. } => {
            Some(format!("link_def|{element}|{}", dof.to_ascii_uppercase()))
        }
        _ => None,
    }
}

fn parse_joint_dof(dof: &str) -> Option<crate::model::monitors::JointDof> {
    use crate::model::monitors::JointDof;
    match dof.to_ascii_lowercase().as_str() {
        "ux" => Some(JointDof::UX),
        "uy" => Some(JointDof::UY),
        "uz" => Some(JointDof::UZ),
        "rx" => Some(JointDof::RX),
        "ry" => Some(JointDof::RY),
        "rz" => Some(JointDof::RZ),
        _ => None,
    }
}

/// The monitor that follows a history row's quantity.
fn history_monitor(v: &RefValue, id: Id) -> Option<crate::model::monitors::Monitor> {
    use crate::model::monitors::{
        BaseComponent, LinkMeasure, Monitor, PlanDirection, StoryDriftMonitor,
    };
    let mut m = Monitor {
        id,
        joint: None,
        dof: None,
        story_drift: None,
        base: None,
        link: None,
        wall: None,
        frame: None,
        hinge: None,
        measure: None,
        strain: None,
        terms: None,
    };
    match v {
        RefValue::HingeMoment { element, comp, .. } if comp == "M3" || comp == "M2" => {
            m.frame = Some(element.clone());
            m.measure = Some(if comp == "M3" {
                LinkMeasure::ForceM3
            } else {
                LinkMeasure::ForceM2
            });
        }
        RefValue::HingeRotation { element, dof, .. } => {
            m.frame = Some(element.clone());
            m.measure = Some(match dof.as_str() {
                "R3" => LinkMeasure::PlasticR3,
                "R2" => LinkMeasure::PlasticR2,
                "deformation.R3" => LinkMeasure::DeformationR3,
                "deformation.R2" => LinkMeasure::DeformationR2,
                _ => return None,
            });
        }
        RefValue::Disp { node, dof, .. } => {
            m.joint = Some(node.clone());
            m.dof = Some(parse_joint_dof(dof)?);
        }
        RefValue::Velocity { node, dof, .. } => {
            m.joint = Some(node.clone());
            m.dof = Some(parse_joint_dof(dof)?);
            m.measure = Some(LinkMeasure::Velocity);
        }
        RefValue::Acceleration { node, dof, .. } => {
            m.joint = Some(node.clone());
            m.dof = Some(parse_joint_dof(dof)?);
            m.measure = Some(LinkMeasure::Acceleration);
        }
        RefValue::BaseReaction { dof, .. } => {
            m.base = Some(match dof.to_ascii_lowercase().as_str() {
                "fx" => BaseComponent::FX,
                "fy" => BaseComponent::FY,
                "fz" => BaseComponent::FZ,
                "mx" => BaseComponent::MX,
                "my" => BaseComponent::MY,
                "mz" => BaseComponent::MZ,
                _ => return None,
            });
        }
        RefValue::StoryDrift { story, dir, .. } => {
            m.story_drift = Some(StoryDriftMonitor {
                story: Id(story.clone()),
                direction: if dir.eq_ignore_ascii_case("y") {
                    PlanDirection::Y
                } else {
                    PlanDirection::X
                },
            });
        }
        RefValue::LinkDeformation { element, dof, .. } => {
            m.link = Some(element.clone());
            m.measure = Some(match dof.to_ascii_uppercase().as_str() {
                "U1" => LinkMeasure::DeformationU1,
                "U2" => LinkMeasure::DeformationU2,
                "U3" => LinkMeasure::DeformationU3,
                "R1" => LinkMeasure::DeformationR1,
                "R2" => LinkMeasure::DeformationR2,
                "R3" => LinkMeasure::DeformationR3,
                _ => return None,
            });
        }
        _ => return None,
    }
    Some(m)
}

/// Finds the single active mass DOF `(node, dof_name, mass_value)` for an SDOF damping row when
/// `node` and `dof` are not explicitly specified on the reference row.
fn sdof_mass_dof(
    model: &Model,
    node: Option<&Id>,
    dof: Option<&str>,
) -> Result<(Id, String, f64), String> {
    if let (Some(n), Some(d)) = (node, dof) {
        let d_low = d.to_ascii_lowercase();
        let mass = model
            .masses
            .iter()
            .filter(|m| &m.node == n)
            .map(|m| match d_low.as_str() {
                "ux" => m.ux,
                "uy" => m.uy,
                "uz" => m.uz,
                "rx" => m.rx,
                "ry" => m.ry,
                "rz" => m.rz,
                _ => 0.0,
            })
            .sum::<f64>();
        return Ok((n.clone(), d_low, mass));
    }
    let mut found: Vec<(Id, &'static str, f64)> = Vec::new();
    for m in &model.masses {
        for (name, val) in [
            ("ux", m.ux),
            ("uy", m.uy),
            ("uz", m.uz),
            ("rx", m.rx),
            ("ry", m.ry),
            ("rz", m.rz),
        ] {
            if val > 0.0 {
                found.push((m.node.clone(), name, val));
            }
        }
    }
    if found.len() == 1 {
        let (n, d, val) = found.pop().unwrap();
        return Ok((n, d.to_string(), val));
    }
    Err(format!(
        "expected a single active mass DOF for SDOF damping check, found {}",
        found.len()
    ))
}

/// Time at which all load functions on `case` have returned to zero and remain zero through the end.
fn free_decay_start_time(model: &Model, case: &crate::model::history::HistoryCase) -> f64 {
    let mut t_start = 0.0f64;
    for load in &case.loads {
        let Some(fid) = &load.function else {
            continue;
        };
        let Some(tf) = model.time_functions.iter().find(|f| &f.id == fid) else {
            continue;
        };
        let pts = &tf.points;
        if pts.is_empty() {
            continue;
        }
        let mut last_nonzero = None;
        for (i, pt) in pts.iter().enumerate() {
            if pt[1].abs() > 0.0 {
                last_nonzero = Some(i);
            }
        }
        if let Some(k) = last_nonzero {
            let t_zero = if k + 1 < pts.len() {
                pts[k + 1][0]
            } else {
                pts[k][0]
            };
            t_start = t_start.max(t_zero);
        }
    }
    t_start
}

/// Fits the complex discrete pole of the free-decay recurrence `u_{n+2} = s u_{n+1} - q u_n`
/// over uniformly spaced samples `u` (step `dt`), maps it through the average-acceleration
/// (trapezoidal) map `lambda = 2 (rho - 1) / (dt (rho + 1))`, and returns `(zeta, omega_n)`.
///
/// The recurrence is rewritten in the orthogonalized second-difference basis
/// `u_{n+2} - 2 u_{n+1} + u_n = c1 * u_{n+1} + c2 * (u_{n+1} - u_n)` where
/// `c1 = s - 1 - q` and `c2 = q - 1`. This avoids near-collinearity of `u_{n+1}` and `u_n`
/// at small `omega * dt` and yields `dq = q - 1` directly without subtracting `1.0` from `q`.
fn fit_free_decay_pole(u: &[f64], dt: f64) -> Result<(f64, f64), String> {
    if u.len() < 4 || dt <= 0.0 {
        return Err(format!(
            "free-decay pole fit needs at least 4 samples with dt > 0 (got {}, dt={dt})",
            u.len()
        ));
    }
    let (mut a11, mut a12, mut a22, mut b1, mut b2) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for n in 0..u.len() - 2 {
        let x1 = u[n + 1];
        let x2 = u[n + 1] - u[n];
        let y = (u[n + 2] - u[n + 1]) - x2;
        a11 += x1 * x1;
        a12 += x1 * x2;
        a22 += x2 * x2;
        b1 += x1 * y;
        b2 += x2 * y;
    }
    let det = a11 * a22 - a12 * a12;
    if det.abs() <= 1e-30 {
        return Err("free-decay displacement tail is degenerate".into());
    }
    let c1 = (a22 * b1 - a12 * b2) / det;
    let c2 = (-a12 * b1 + a11 * b2) / det;
    let dq = c2;
    let q = 1.0 + dq;
    let s = 2.0 + c1 + c2;
    let disc = q - 0.25 * s * s;
    if disc <= 0.0 {
        return Err(format!(
            "free-decay discrete pole is not underdamped (s={s}, q={q}, disc={disc})"
        ));
    }
    let rho_re = 0.5 * s;
    let rho_im = disc.sqrt();
    let denom = (rho_re + 1.0).powi(2) + rho_im * rho_im;
    if denom <= 0.0 {
        return Err("singular trapezoidal pole map".into());
    }
    // rho_re^2 + rho_im^2 - 1 = q - 1 = dq identically, avoiding cancellation near q = 1.
    let lam_re = (2.0 / dt) * (dq / denom);
    let lam_im = (2.0 / dt) * (2.0 * rho_im / denom);
    let omega = lam_re.hypot(lam_im);
    if omega <= 0.0 {
        return Err("zero frequency in free-decay pole fit".into());
    }
    Ok((-lam_re / omega, omega))
}

fn free_decay_pole_for_case(
    model: &Model,
    results: &Results,
    case: &Id,
    node: Option<&Id>,
    dof: Option<&str>,
    keys: &std::collections::BTreeMap<String, Id>,
) -> Result<(f64, f64), String> {
    let hc = model
        .history_cases
        .iter()
        .find(|h| &h.id == case)
        .ok_or_else(|| format!("free-decay check: unknown history case {case}"))?;
    let (n, d, _) = sdof_mass_dof(model, node, dof)?;
    let key = format!("disp|{n}|{d}");
    let mon_id = keys
        .get(&key)
        .ok_or_else(|| format!("free-decay check: no displacement monitor for {n} {d}"))?;
    let steps = results
        .case_steps
        .iter()
        .find(|s| &s.case == case)
        .ok_or_else(|| format!("free-decay check: case {case} has no histories"))?;
    let col = steps
        .columns
        .iter()
        .position(|c| c.monitor == mon_id.0)
        .ok_or_else(|| format!("free-decay check: monitor {} missing in {case}", mon_id))?;
    let t_start = free_decay_start_time(model, hc);
    let mut times = Vec::new();
    let mut u = Vec::new();
    for (r, vals) in steps.rows.iter().zip(&steps.history) {
        if r.time >= t_start - 1e-12 {
            times.push(r.time);
            u.push(vals[col]);
        }
    }
    if times.len() < 4 {
        return Err(format!(
            "free-decay check: fewer than 4 tail samples after t={t_start} s in {case}"
        ));
    }
    let dt = times[1] - times[0];
    fit_free_decay_pole(&u, dt)
}

fn damping_coefficient_for_case(
    model: &Model,
    results: &Results,
    case: &Id,
    node: Option<&Id>,
    dof: Option<&str>,
    keys: &std::collections::BTreeMap<String, Id>,
) -> Result<f64, String> {
    let hc = model
        .history_cases
        .iter()
        .find(|h| &h.id == case)
        .ok_or_else(|| format!("damping_coefficient: unknown history case {case}"))?;
    let (_, _, m) = sdof_mass_dof(model, node, dof)?;
    if m <= 0.0 {
        return Err(format!(
            "damping_coefficient: non-positive SDOF mass {m} in {case}"
        ));
    }
    // Natural circular frequency from the case's (or model's) modal result, falling back to the
    // free-decay pole magnitude when no modal case is present.
    let modal_res = hc
        .modal
        .as_ref()
        .and_then(|mid| {
            results
                .modal
                .as_ref()
                .filter(|r| &r.id == mid)
                .or_else(|| results.other_modal.iter().find(|r| &r.id == mid))
        })
        .or(results.modal.as_ref())
        .or_else(|| results.other_modal.first());
    let modal_period = modal_res
        .and_then(|r| r.modes.first())
        .map(|mode| mode.period);
    let omega = match modal_period {
        Some(t) if t > 0.0 => 2.0 * std::f64::consts::PI / t,
        _ => free_decay_pole_for_case(model, results, case, node, dof, keys)?.1,
    };
    let k = m * omega * omega;
    let mut c = 0.0;
    if let Some(r) = hc.damping.as_ref().and_then(|d| d.rayleigh.as_ref()) {
        let (a0, a1) = crate::cases::history::damping::rayleigh_coefficients(&case.0, r, modal_res)
            .map_err(|e| format!("damping_coefficient: {e}"))?;
        c += a0 * m + a1 * k;
    }
    if hc.damping.as_ref().and_then(|d| d.modal.as_ref()).is_some() {
        let zeta = crate::cases::history::damping::ratios(hc.damping.as_ref(), &[(1, omega)])[0];
        c += 2.0 * zeta * m * omega;
    }
    Ok(c)
}

/// One model of a package and its rows (all, or those of `fixture`).
fn run_model(
    dir: &Path,
    name: &str,
    model_path: &Path,
    fixture: Option<&str>,
    refs: &[(String, ReferenceFile)],
    run: Runner,
) -> Result<Vec<Check>, String> {
    let name = name.to_string();
    let read =
        |p: PathBuf| std::fs::read_to_string(&p).map_err(|e| format!("{}: {e}", p.display()));
    let mine = |row: &RefRow| fixture.is_none_or(|f| row.fixture.as_deref() == Some(f));
    let mut model = serde_json::from_str::<Model>(&read(model_path.to_path_buf())?)
        .map_err(|e| format!("{name}: {e}"))?;
    // The cases of the package its model leaves out (`left_out.txt`: one id at the start of
    // each line, then why): their rows are skipped and counted.
    let left_out: Vec<Id> = std::fs::read_to_string(dir.join("left_out.txt"))
        .map(|t| {
            t.lines()
                .filter_map(|l| l.split_whitespace().next())
                .map(|id| Id(id.trim_end_matches(':').to_string()))
                .collect()
        })
        .unwrap_or_default();
    // Rows at a history's samples (and a history case's final state) read its histories: a monitor for each
    // quantity they name.
    let mut keys: std::collections::BTreeMap<String, Id> = std::collections::BTreeMap::new();
    let mut needs_format_5 = false;
    for row in refs.iter().flat_map(|(_, r)| &r.values).filter(|r| mine(r)) {
        if row.value.skipped(row, &model, &left_out).is_some() {
            continue;
        }
        if let RefValue::FreeDecayDampingRatio { node, dof, .. }
        | RefValue::DampingCoefficient { node, dof, .. } = &row.value
        {
            if let Ok((n, d, _)) = sdof_mass_dof(&model, node.as_ref(), dof.as_deref()) {
                let key = format!("disp|{n}|{d}");
                if !keys.contains_key(&key) {
                    let id = Id(format!("~bench{}", keys.len()));
                    let disp_row = RefValue::Disp {
                        case: Id(String::new()),
                        step: None,
                        node: n,
                        dof: d,
                        value: 0.0,
                    };
                    if let Some(m) = history_monitor(&disp_row, id.clone()) {
                        model.monitors.push(m);
                        keys.insert(key, id);
                    }
                }
            }
            continue;
        }
        let history = row.time.is_some()
            || (row.state.as_deref() == Some("final")
                && row.value.case().is_some_and(|c| model.is_history(c)));
        if let (true, Some(key)) = (history, history_key(&row.value)) {
            if !keys.contains_key(&key) {
                let id = Id(format!("~bench{}", keys.len()));
                if let Some(mut m) = history_monitor(&row.value, id.clone()) {
                    if let RefValue::HingeMoment {
                        element,
                        relative_distance,
                        ..
                    }
                    | RefValue::HingeRotation {
                        element,
                        relative_distance,
                        ..
                    } = &row.value
                    {
                        let frame = model
                            .frames
                            .iter()
                            .find(|f| f.id == *element)
                            .ok_or_else(|| format!("unknown frame {element}"))?;
                        let dir = match m.measure {
                            Some(
                                crate::model::monitors::LinkMeasure::ForceM2
                                | crate::model::monitors::LinkMeasure::PlasticR2
                                | crate::model::monitors::LinkMeasure::DeformationR2,
                            ) => crate::model::HingeDirection::M2,
                            _ => crate::model::HingeDirection::M3,
                        };
                        m.hinge = Some(
                            frame
                                .hinges
                                .iter()
                                .position(|h| {
                                    (h.at - *relative_distance).abs() < 1e-9
                                        && model
                                            .hinge_property(&h.property)
                                            .is_some_and(|p| p.direction == dir)
                                })
                                .ok_or_else(|| {
                                    format!("frame {element}: missing hinge at {relative_distance}")
                                })?,
                        );
                    }
                    if m.measure
                        .is_some_and(crate::model::monitors::LinkMeasure::is_joint_kinematics)
                    {
                        needs_format_5 = true;
                    }
                    model.monitors.push(m);
                    keys.insert(key, id);
                }
            }
        }
    }
    // A member's or pier's force at a sample: a snapshot of its case there.
    for row in refs.iter().flat_map(|(_, r)| &r.values).filter(|r| mine(r)) {
        let req = match (&row.value, row.time, row.state.as_deref()) {
            (RefValue::Force { case, .. }, Some(t), _) => Some((case, Some(t))),
            (RefValue::Pier { case, .. }, Some(t), _) => Some((case, Some(t))),
            (RefValue::Pier { case, .. }, None, Some("final")) => Some((case, None)),
            _ => None,
        };
        if let Some((case, t_opt)) = req {
            if let Some(h) = model.history_cases.iter_mut().find(|h| &h.id == case) {
                let t = t_opt.unwrap_or(h.steps.count as f64 * h.steps.dt);
                let out = h.output.get_or_insert_with(Default::default);
                let snaps = out.snapshots.get_or_insert_with(Default::default);
                if !snaps.times.contains(&t) {
                    snaps.times.push(t);
                }
            }
        }
    }
    if needs_format_5 {
        model.version = Some(model.version.unwrap_or(5).max(5));
    } else if !keys.is_empty() {
        model.version = Some(model.version.unwrap_or(3).max(3));
    }
    let results = run(&model).map_err(|e| format!("{name}: {e}"))?;
    // Results at other mesh sizes, for references by convergence.
    let mut at_size: Vec<(f64, Results)> = Vec::new();

    let mut checks = Vec::new();
    for (file, refs) in refs {
        let file = file.as_str();
        // The largest |ref| of each quantity type, worked out once (files hold up to some 100,000 values).
        let mut largest: std::collections::HashMap<&str, f64> = std::collections::HashMap::new();
        for v in refs.values.iter().map(|r| &r.value) {
            let m = largest.entry(v.class()).or_insert(0.0);
            *m = m.max(v.value().abs());
        }
        let floor = |class: &str| FLOOR_FRACTION * largest.get(class).copied().unwrap_or(0.0);
        let mut source = file.trim_end_matches(".json").to_string();
        let mut sized: Vec<&Results> = Vec::new();
        if let Some(c) = &refs.convergence {
            if c.sizes.len() != 3 {
                return Err(format!("{name}/{file}: convergence needs three sizes"));
            }
            for &h in &c.sizes {
                if !at_size.iter().any(|(s, _)| *s == h) {
                    let r = run(&with_floor_size(&model, h)).map_err(|e| format!("{name}: {e}"))?;
                    at_size.push((h, r));
                }
            }
            sized = c
                .sizes
                .iter()
                .map(|h| &at_size.iter().find(|(s, _)| s == h).unwrap().1)
                .collect();
            source += " (extrapolated)";
        }
        let mine_rows: Vec<&RefRow> = refs.values.iter().filter(|r| mine(r)).collect();
        let signs = shape_signs(&mine_rows, &model, &results);
        let modes = buckling_modes(&mine_rows, &results);
        let buckling = buckling_signs(&mine_rows, &modes, &model, &results);
        for row in refs.values.iter().filter(|r| mine(r)) {
            let mapped = with_buckling_mode(&row.value, &modes);
            let v = &mapped;
            if let Some(why) = v.skipped(row, &model, &left_out) {
                checks.push(Check {
                    benchmark: name.clone(),
                    source: source.clone(),
                    label: v.label(),
                    osab: 0.0,
                    reference: v.value(),
                    tolerance: 0.0,
                    pass: true,
                    skipped: Some(why),
                });
                continue;
            }
            let look = |r: &Results| {
                v.lookup_at(&model, r, row.state.as_deref(), row.level, row.control)
                    .map_err(|e| format!("{name}/{file}: {e}"))
            };
            // A history's sample, or a free-decay / damping summary row on a history case.
            let history = row.time.is_some()
                || (row.state.as_deref() == Some("final")
                    && v.case().is_some_and(|c| model.is_history(c)))
                || matches!(
                    v,
                    RefValue::FreeDecayDampingRatio { .. } | RefValue::DampingCoefficient { .. }
                );
            let mut osab = if let RefValue::FreeDecayDampingRatio {
                case, node, dof, ..
            } = v
            {
                free_decay_pole_for_case(
                    &model,
                    &results,
                    case,
                    node.as_ref(),
                    dof.as_deref(),
                    &keys,
                )
                .map_err(|e| format!("{name}/{file}: {e}"))?
                .0
            } else if let RefValue::DampingCoefficient {
                case, node, dof, ..
            } = v
            {
                damping_coefficient_for_case(
                    &model,
                    &results,
                    case,
                    node.as_ref(),
                    dof.as_deref(),
                    &keys,
                )
                .map_err(|e| format!("{name}/{file}: {e}"))?
            } else if history {
                history_value(&model, &results, v, row.time, &keys)
                    .map_err(|e| format!("{name}/{file}: {e}"))?
            } else if sized.is_empty() {
                look(&results)?
            } else {
                extrapolate([look(sized[0])?, look(sized[1])?, look(sized[2])?])
            };
            if let RefValue::ModeShape { case, mode, .. } = v {
                osab *= signs.get(&(case.clone(), *mode)).copied().unwrap_or(1.0);
            }
            if let RefValue::BucklingShape { case, mode, .. } = v {
                osab *= buckling.get(&(case.clone(), *mode)).copied().unwrap_or(1.0);
            }
            let tolerance = match row.tolerance {
                Some(t) => t.absolute + t.relative * v.value().abs(),
                None => REL_TOL * v.value().abs() + floor(v.class()) + ABS_FLOOR,
            };
            let mut label = v.label();
            if let Some(l) = row.level {
                label.push_str(&format!(" (level {l})"));
            } else if let Some(c) = row.control {
                label.push_str(&format!(" (control {c})"));
            }
            if let Some(t) = row.time {
                if row.variant.is_some() {
                    label.push_str(&format!(" (t={t} s)"));
                }
            }
            if let Some(tag) = row.variant.as_deref().or(row.material_law.as_deref()) {
                label.push_str(&format!(" [{tag}]"));
            }
            checks.push(Check {
                benchmark: name.clone(),
                source: source.clone(),
                label,
                osab,
                reference: v.value(),
                tolerance,
                pass: (osab - v.value()).abs() <= tolerance,
                skipped: None,
            });
        }
    }
    Ok(checks)
}

/// A history row's value: its quantity's monitor at the sample of `time` (within 1e-9 s), or at the last sample.
fn history_value(
    model: &Model,
    results: &Results,
    v: &RefValue,
    time: Option<f64>,
    keys: &std::collections::BTreeMap<String, Id>,
) -> Result<f64, String> {
    let label = v.label();
    let case = v.case().ok_or_else(|| format!("{label}: no case"))?;
    let steps = results
        .case_steps
        .iter()
        .find(|s| &s.case == case)
        .ok_or_else(|| format!("{label}: case {case} has no histories"))?;
    // A member's force at a sample: from the snapshot the reader asked for there (a member's forces anywhere
    // along it, from its end forces and its loads).
    if let (RefValue::Force { .. }, Some(t)) = (v, time) {
        let k = steps
            .rows
            .iter()
            .position(|r| (r.time - t).abs() <= 1e-9 * t.abs().max(1.0))
            .ok_or_else(|| format!("{label}: no sample at {t} s"))?;
        let snap = results
            .cases
            .iter()
            .find(|c| &c.id == case && c.step == Some(Step::Number(k)))
            .ok_or_else(|| format!("{label}: no snapshot at {t} s"))?;
        let RefValue::Force {
            element,
            at,
            station,
            comp,
            ..
        } = v
        else {
            unreachable!("a member's force")
        };
        let e = snap
            .frame(element)
            .or_else(|| snap.link(element))
            .ok_or_else(|| format!("{label}: no member {element} in the snapshot"))?;
        let f = match at {
            At::End(s) if s == "i" => e.forces_at_side(station.unwrap_or(0.0), Side::Right),
            At::End(s) if s == "j" => e.forces_at_side(station.unwrap_or(e.length), Side::Left),
            At::End(s) => return Err(format!("{label}: unknown end {s}")),
            At::Distance(x) => e.forces_at(*x),
        };
        let c = STATION_NAMES
            .iter()
            .position(|n| *n == comp)
            .ok_or_else(|| format!("{label}: unknown component {comp}"))?;
        return Ok(f[c]);
    }
    // A pier's section force at a sample: from the snapshot saved there.
    if let RefValue::Pier {
        story,
        label: pier,
        at,
        comp,
        ..
    } = v
    {
        let k = match time {
            Some(t) => steps
                .rows
                .iter()
                .position(|r| (r.time - t).abs() <= 1e-9 * t.abs().max(1.0))
                .ok_or_else(|| format!("{label}: no sample at {t} s"))?,
            None => steps.rows.len() - 1,
        };
        let snap = results
            .cases
            .iter()
            .find(|c| &c.id == case && c.step == Some(Step::Number(k)))
            .ok_or_else(|| match time {
                Some(t) => format!("{label}: no snapshot at {t} s"),
                None => format!("{label}: no snapshot at the final sample"),
            })?;
        let p = snap
            .pier_forces
            .iter()
            .find(|p| &p.story == story && &p.pier == pier)
            .ok_or_else(|| format!("{label}: no pier {pier} at {story} in the snapshot"))?;
        let vals = match at.as_str() {
            "top" => p.top,
            "bottom" => p.bottom,
            _ => return Err(format!("{label}: unknown location {at}")),
        };
        let c = crate::piers::FORCE_NAMES
            .iter()
            .position(|n| *n == comp)
            .ok_or_else(|| format!("{label}: unknown component {comp}"))?;
        return Ok(vals[c]);
    }
    let id = history_key(v)
        .and_then(|k| keys.get(&k))
        .ok_or_else(|| format!("{label}: not a history's quantity"))?;
    let column = steps
        .columns
        .iter()
        .position(|c| c.monitor == id.0)
        .ok_or_else(|| format!("{label}: no history column"))?;
    let row = match time {
        Some(t) => steps
            .rows
            .iter()
            .position(|r| (r.time - t).abs() <= 1e-9 * t.abs().max(1.0))
            .ok_or_else(|| format!("{label}: no sample at {t} s"))?,
        None => steps.rows.len() - 1,
    };
    let mut val = steps.history[row][column];
    let sample_t = steps.rows[row].time;
    match v {
        RefValue::Acceleration {
            case,
            dof,
            frame: KinematicFrame::Absolute,
            ..
        } => {
            val += ground_motion_component(model, case, dof, sample_t, false)?;
        }
        RefValue::Velocity {
            case,
            dof,
            frame: KinematicFrame::Absolute,
            ..
        } => {
            val += ground_motion_component(model, case, dof, sample_t, true)?;
        }
        _ => {}
    }
    Ok(val)
}

/// Evaluates the ground acceleration (`integrate = false`) or ground velocity (`integrate = true`,
/// exact trapezoidal integral from `0` to `t`) along translational `dof` for `case` at time `t`.
fn ground_motion_component(
    model: &Model,
    case: &Id,
    dof: &str,
    t: f64,
    integrate: bool,
) -> Result<f64, String> {
    let axis = match dof.to_ascii_lowercase().as_str() {
        "ux" => 0usize,
        "uy" => 1usize,
        "uz" => 2usize,
        "rx" | "ry" | "rz" => return Ok(0.0),
        other => return Err(format!("case {case}: unknown dof {other}")),
    };
    let hc = model
        .history_cases
        .iter()
        .find(|h| &h.id == case)
        .ok_or_else(|| format!("unknown history case {case}"))?;

    let mut total = 0.0;
    for load in &hc.loads {
        let rad = load.angle.to_radians();
        let (c, s) = (rad.cos(), rad.sin());
        if let (Some(dir), Some(fid)) = (&load.dir, &load.function) {
            let proj = match format!("{dir:?}").as_str() {
                "X" => [c, s, 0.0][axis],
                "Y" => [-s, c, 0.0][axis],
                "Z" => [0.0, 0.0, 1.0][axis],
                _ => 0.0,
            };
            if proj != 0.0 {
                let tf = model
                    .time_functions
                    .iter()
                    .find(|f| &f.id == fid)
                    .ok_or_else(|| format!("case {case}: unknown time function {fid}"))?;
                let v = if integrate {
                    integrate_time_function(tf, t, load.arrival, load.time_factor)
                } else {
                    eval_time_function(tf, t, load.arrival, load.time_factor)
                };
                total += proj * load.scale * v;
            }
        } else if let Some(mid) = &load.motion {
            let gm = model
                .ground_motions
                .iter()
                .find(|g| &g.id == mid)
                .ok_or_else(|| format!("case {case}: unknown ground motion {mid}"))?;
            let mult = load.scale * gm.scale * gm.unit;
            let comps: [(&Id, f64); 1] = [(&gm.h1, [c, s, 0.0][axis])];
            for (fid, proj) in comps {
                if proj != 0.0 {
                    let tf = model
                        .time_functions
                        .iter()
                        .find(|f| &f.id == fid)
                        .ok_or_else(|| format!("case {case}: unknown time function {fid}"))?;
                    let v = if integrate {
                        integrate_time_function(tf, t, load.arrival, load.time_factor)
                    } else {
                        eval_time_function(tf, t, load.arrival, load.time_factor)
                    };
                    total += proj * mult * v;
                }
            }
            if let Some(fid) = &gm.h2 {
                let proj = [-s, c, 0.0][axis];
                if proj != 0.0 {
                    let tf = model
                        .time_functions
                        .iter()
                        .find(|f| &f.id == fid)
                        .ok_or_else(|| format!("case {case}: unknown time function {fid}"))?;
                    let v = if integrate {
                        integrate_time_function(tf, t, load.arrival, load.time_factor)
                    } else {
                        eval_time_function(tf, t, load.arrival, load.time_factor)
                    };
                    total += proj * mult * v;
                }
            }
        }
    }
    Ok(total)
}

fn time_function_points(tf: &crate::model::history::TimeFunction) -> Vec<[f64; 2]> {
    if let Some(s) = &tf.sine {
        s.points()
    } else if !tf.points.is_empty() {
        tf.points.clone()
    } else if let Some(dt) = tf.dt {
        tf.values
            .iter()
            .enumerate()
            .map(|(j, v)| [j as f64 * dt, *v])
            .collect()
    } else {
        Vec::new()
    }
}

fn eval_curve_points(p: &[[f64; 2]], x: f64, after: bool) -> f64 {
    if p.is_empty() {
        return 0.0;
    }
    let (first, last) = (p[0][0], p[p.len() - 1][0]);
    if x < first || x > last || (x == first && !after) || (x == last && after) {
        return 0.0;
    }
    let lo = p.partition_point(|q| q[0] < x);
    let hi = p.partition_point(|q| q[0] <= x);
    if lo < hi {
        return if after { p[hi - 1][1] } else { p[lo][1] };
    }
    let (a, b) = (p[lo - 1], p[lo]);
    a[1] + (x - a[0]) * (b[1] - a[1]) / (b[0] - a[0])
}

fn eval_time_function(
    tf: &crate::model::history::TimeFunction,
    t: f64,
    arrival: f64,
    time_factor: f64,
) -> f64 {
    let pts = time_function_points(tf);
    let x = (t - arrival) / time_factor;
    eval_curve_points(&pts, x, t == 0.0)
}

fn integrate_time_function(
    tf: &crate::model::history::TimeFunction,
    t: f64,
    arrival: f64,
    time_factor: f64,
) -> f64 {
    if t <= 0.0 {
        return 0.0;
    }
    let pts = time_function_points(tf);
    if pts.len() < 2 {
        return 0.0;
    }
    let mut area = 0.0;
    for w in pts.windows(2) {
        let t0 = arrival + time_factor * w[0][0];
        let t1 = arrival + time_factor * w[1][0];
        if t1 <= t0 {
            continue;
        }
        let a = t0.max(0.0);
        let b = t1.min(t);
        if b <= a {
            continue;
        }
        let fa = w[0][1] + (a - t0) * (w[1][1] - w[0][1]) / (t1 - t0);
        let fb = w[0][1] + (b - t0) * (w[1][1] - w[0][1]) / (t1 - t0);
        area += 0.5 * (fa + fb) * (b - a);
    }
    area
}

/// Runs every benchmark folder under `root` (sorted by name).
pub fn run_all(root: &Path, run: Runner) -> Result<Vec<Check>, String> {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .map_err(|e| format!("{}: {e}", root.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("model.json").exists())
        .collect();
    dirs.sort();
    let mut all = Vec::new();
    for d in dirs {
        all.extend(run_benchmark(&d, run)?);
    }
    Ok(all)
}

/// One line per benchmark and reference source, then every failed value.
pub fn report(checks: &[Check]) -> String {
    let mut out = String::new();
    let _ = writeln!(
        out,
        "{:<34} {:<9} {:>6} {:>12}  result",
        "benchmark", "reference", "values", "max error"
    );
    let mut groups: Vec<(&str, &str)> = checks
        .iter()
        .map(|c| (c.benchmark.as_str(), c.source.as_str()))
        .collect();
    groups.dedup();
    for (b, s) in groups {
        let all: Vec<&Check> = checks
            .iter()
            .filter(|c| c.benchmark == b && c.source == s)
            .collect();
        let group: Vec<&Check> = all
            .iter()
            .filter(|c| c.skipped.is_none())
            .copied()
            .collect();
        // Rows not checked, by reason (in the order first met).
        let mut skipped: Vec<(&str, usize)> = Vec::new();
        for why in all.iter().filter_map(|c| c.skipped) {
            match skipped.iter_mut().find(|(w, _)| *w == why) {
                Some((_, n)) => *n += 1,
                None => skipped.push((why, 1)),
            }
        }
        let worst = group
            .iter()
            .filter(|c| c.reference.abs() > c.tolerance)
            .map(|c| c.rel_error())
            .fold(0.0f64, f64::max);
        let failed = group.iter().filter(|c| !c.pass).count();
        let mut verdict = if failed == 0 {
            "ok".to_string()
        } else {
            format!("FAIL ({failed})")
        };
        if !skipped.is_empty() {
            let list: Vec<String> = skipped.iter().map(|(w, n)| format!("{n} {w}")).collect();
            verdict += &format!("; not checked: {}", list.join(", "));
        }
        let _ = writeln!(
            out,
            "{b:<34} {s:<9} {:>6} {:>11.5}%  {verdict}",
            group.len(),
            worst * 100.0
        );
    }
    let failed: Vec<&Check> = checks.iter().filter(|c| !c.pass).collect();
    if !failed.is_empty() {
        let _ = writeln!(out, "\nFailed values:");
        for c in failed {
            let _ = writeln!(
                out,
                "  {} [{}] {}: osab {:.6e}, reference {:.6e}, allowed +/- {:.2e}",
                c.benchmark, c.source, c.label, c.osab, c.reference, c.tolerance
            );
        }
    }
    out
}

/// Maps a frame hinge's `(element, relative_distance)` to its mesh-made `~hingeN` link id,
/// matching the mesher's frame order and sorted-along-frame hinge order.
fn hinge_link_id(model: &Model, element: &Id, relative_distance: f64) -> Option<Id> {
    let mut n = 0usize;
    for f in &model.frames {
        if f.hinges.is_empty() {
            continue;
        }
        let mut order: Vec<usize> = (0..f.hinges.len()).collect();
        order.sort_by(|&a, &b| f.hinges[a].at.total_cmp(&f.hinges[b].at));
        for idx in order {
            n += 1;
            let h = &f.hinges[idx];
            if &f.id == element && (h.at - relative_distance).abs() < 1e-6 {
                return Some(Id(format!("~hinge{n}")));
            }
        }
    }
    None
}

fn force_to_link_dir(comp: &str) -> Option<(&'static str, usize)> {
    match comp {
        "P" => Some(("U1", 0)),
        "V2" => Some(("U2", 1)),
        "V3" => Some(("U3", 2)),
        "T" => Some(("R1", 3)),
        "M2" => Some(("R2", 4)),
        "M3" => Some(("R3", 5)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        extrapolate, fit_free_decay_pole, hinge_link_id, history_key, history_monitor, RefValue,
    };
    use crate::model::{Id, Model};
    use crate::results::{CaseResults, ComponentValues, Results};

    #[test]
    fn hinge_moment_and_rotation_selectors_read_hinge_components() {
        let model = Model::from_json(
            r#"{
                "version": 5,
                "dimension": "3D",
                "units": { "force": "kN", "length": "m" },
                "materials": [{ "id": "m", "E": 25000000, "nu": 0.2 }],
                "sections": [{ "id": "s", "A": 0.09, "I22": 0.000675, "I33": 0.000675, "J": 0.001 }],
                "hinge_properties": [{
                    "id": "H1",
                    "type": "moment-rotation",
                    "direction": "M3",
                    "relative": { "moment": false, "rotation": false },
                    "points": [[0, 20], [0.02, 30]],
                    "beyond_last": "extrapolate",
                    "hysteresis": "kinematic"
                }],
                "nodes": [
                    { "id": "base", "x": 0, "y": 0, "z": 0 },
                    { "id": "tip", "x": 0, "y": 0, "z": 4 }
                ],
                "supports": [{ "node": "base", "fix": "fixed" }],
                "frames": [{
                    "id": "column",
                    "type": "frame",
                    "nodes": ["base", "tip"],
                    "material": "m",
                    "section": "s",
                    "hinges": [
                        { "property": "H1", "at": 0.25 },
                        { "property": "H1", "at": 0.05 }
                    ]
                }],
                "load_patterns": [{ "id": "H", "type": "other", "node_loads": [{ "node": "tip", "fx": 10 }] }],
                "load_cases": [{ "id": "L", "loads": [{ "pattern": "H", "scale": 1 }] }]
            }"#,
        )
        .expect("valid hinged model");
        assert_eq!(
            hinge_link_id(&model, &Id("column".into()), 0.05),
            Some(Id("~hinge1".into()))
        );
        assert_eq!(
            hinge_link_id(&model, &Id("column".into()), 0.25),
            Some(Id("~hinge2".into()))
        );
        let mut case = CaseResults::empty(Id("push".into()), None);
        case.components = vec![
            ComponentValues {
                element: Id("~hinge1".into()),
                direction: "R3".into(),
                deformation: 0.020001,
                force: 29.07,
                plastic: 0.019958,
                tangent: 454.5,
                branch: 1,
                steps: None,
            },
            ComponentValues {
                element: Id("~hinge2".into()),
                direction: "R3".into(),
                deformation: 0.0065,
                force: 22.95,
                plastic: 0.006493,
                tangent: 454.5,
                branch: 1,
                steps: None,
            },
        ];
        let results = Results {
            title: String::new(),
            units: model.units.clone(),
            notes: Vec::new(),
            instabilities: Vec::new(),
            failed: Vec::new(),
            cases: vec![case],
            mesh: None,
            modal: None,
            other_modal: Vec::new(),
            diaphragm_centers: Vec::new(),
            pier_sections: Vec::new(),
            spandrel_sections: Vec::new(),
            slab_design: Vec::new(),
            beam_design: Vec::new(),
            case_steps: Vec::new(),
            buckling: Vec::new(),
            run_state: None,
            torques: Vec::new(),
        };
        let m_row = RefValue::HingeMoment {
            case: Id("push".into()),
            step: None,
            element: Id("column".into()),
            comp: "M3".into(),
            relative_distance: 0.25,
            value: 22.95,
        };
        let r_row = RefValue::HingeRotation {
            case: Id("push".into()),
            step: None,
            element: Id("column".into()),
            dof: "R3".into(),
            relative_distance: 0.05,
            value: 0.019958,
        };
        assert!((m_row.lookup(&model, &results).unwrap() - 22.95).abs() < 1e-12);
        assert!((r_row.lookup(&model, &results).unwrap() - 0.019958).abs() < 1e-12);
    }

    #[test]
    fn extrapolation_removes_the_observed_error_term() {
        // f(h) = 1 + h^2 at h = 1, 1/2, 1/4: rate 2, limit 1.
        let f = |h: f64| 1.0 + h * h;
        assert!((extrapolate([f(1.0), f(0.5), f(0.25)]) - 1.0).abs() < 1e-12);
        // Rate 1.5 is used as observed.
        let g = |h: f64| 2.0 - 0.3 * h.powf(1.5);
        assert!((extrapolate([g(1.0), g(0.5), g(0.25)]) - 2.0).abs() < 1e-12);
        // Rates above 2 are taken as 2, below 1 as 1; no clear rate: the finest value.
        let e = |h: f64| 1.0 + h.powi(3);
        let x = extrapolate([e(1.0), e(0.5), e(0.25)]);
        assert!((x - (e(0.25) - (e(0.5) - e(0.25)) / 3.0)).abs() < 1e-12);
        assert_eq!(extrapolate([1.0, 2.0, 1.5]), 1.5);
    }

    #[test]
    fn history_keys_and_monitors_cover_link_deformation_velocity_and_acceleration() {
        use crate::model::monitors::{JointDof, LinkMeasure};

        let ld = RefValue::LinkDeformation {
            case: Id("d1".into()),
            step: None,
            element: Id("gap1".into()),
            dof: "u1".into(),
            value: 0.0,
        };
        assert_eq!(history_key(&ld).as_deref(), Some("link_def|gap1|U1"));
        let m_ld = history_monitor(&ld, Id("~m0".into())).unwrap();
        assert_eq!(m_ld.link, Some(Id("gap1".into())));
        assert_eq!(m_ld.measure, Some(LinkMeasure::DeformationU1));

        let vel = RefValue::Velocity {
            case: Id("d1".into()),
            node: Id("top".into()),
            dof: "ux".into(),
            frame: super::KinematicFrame::Relative,
            value: 0.0,
        };
        assert_eq!(history_key(&vel).as_deref(), Some("vel|top|ux"));
        let m_vel = history_monitor(&vel, Id("~m1".into())).unwrap();
        assert_eq!(m_vel.joint, Some(Id("top".into())));
        assert_eq!(m_vel.dof, Some(JointDof::UX));
        assert_eq!(m_vel.measure, Some(LinkMeasure::Velocity));

        let acc = RefValue::Acceleration {
            case: Id("d1".into()),
            node: Id("top".into()),
            dof: "uz".into(),
            frame: super::KinematicFrame::Relative,
            value: 0.0,
        };
        assert_eq!(history_key(&acc).as_deref(), Some("acc|top|uz"));
        let m_acc = history_monitor(&acc, Id("~m2".into())).unwrap();
        assert_eq!(m_acc.joint, Some(Id("top".into())));
        assert_eq!(m_acc.dof, Some(JointDof::UZ));
        assert_eq!(m_acc.measure, Some(LinkMeasure::Acceleration));
    }

    #[test]
    fn free_decay_pole_recovers_exact_damping_ratio_for_newmark_average_acceleration() {
        // SDOF oscillator integrated with Newmark average acceleration (gamma = 0.5, beta = 0.25)
        // in free vibration after initial velocity.
        let m = 20.0_f64;
        let k = 620.5321683876093_f64;
        let omega = (k / m).sqrt();
        let zeta_true = 0.0514254950647577_f64;
        let c = 2.0 * zeta_true * m * omega;
        let dt = 0.01_f64;

        let mut u = 0.01_f64;
        let mut v = -0.05_f64;
        let mut a = (-c * v - k * u) / m;
        let k_eff = k + (2.0 / dt) * c + (4.0 / (dt * dt)) * m;
        let mut hist = vec![u];
        for _ in 0..500 {
            let rhs = m * ((4.0 / (dt * dt)) * u + (4.0 / dt) * v + a) + c * ((2.0 / dt) * u + v);
            let u_next = rhs / k_eff;
            let a_next = (4.0 / (dt * dt)) * (u_next - u) - (4.0 / dt) * v - a;
            let v_next = v + 0.5 * dt * (a + a_next);
            u = u_next;
            v = v_next;
            a = a_next;
            hist.push(u);
        }
        let (zeta_fit, omega_fit) = fit_free_decay_pole(&hist, dt).unwrap();
        assert!(
            (zeta_fit - zeta_true).abs() < 1e-10,
            "got {zeta_fit}, expected {zeta_true}"
        );
        assert!(
            (omega_fit - omega).abs() < 1e-9,
            "got {omega_fit}, expected {omega}"
        );
    }
}
