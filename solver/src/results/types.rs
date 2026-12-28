//! Analysis results (written as JSON) and helpers to look values up.

use std::collections::HashMap;

use crate::axes::Vec3;
use serde::{Deserialize, Serialize};

use crate::elements::{internal_forces, LocalLoad, Side};
use crate::model::{ComboType, Id, Model, Units};
use crate::Error;

/// A joint and direction without stiffness (see [`Results::instabilities`]). `digits_lost`: about how
/// many of the 16 significant digits had cancelled there (16: nothing was left).
#[derive(Debug, Clone, Serialize)]
pub struct Instability {
    pub node: Id,
    pub dof: &'static str,
    pub digits_lost: f64,
}

/// A case that failed (see [`Results::failed`]) and why.
#[derive(Debug, Clone, Serialize)]
pub struct FailedCase {
    pub case: Id,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Results {
    pub title: String,
    pub units: Units,
    /// Messages worth knowing, e.g. DOFs that were restrained automatically.
    pub notes: Vec<String>,
    /// Directions in which the structure has no stiffness and a tiny stiffness was put in to go on
    /// (see `on_instability` in the model): the results of the whole structure can be wrong.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub instabilities: Vec<Instability>,
    /// Cases that could not be analysed while the others were (the modal case): they have no results,
    /// nor have the response spectrum cases and combinations that need them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<FailedCase>,
    /// Load cases, spectrum cases, then load combinations (enveloped ones twice: step max, then step min).
    pub cases: Vec<CaseResults>,
    /// The analysis mesh made by the mesh step (for drawing); missing when nothing was meshed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mesh: Option<MeshInfo>,
    /// The modal case's results; missing when the model has none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modal: Option<ModalResults>,
    /// The modal cases after the first, in the order of the model's
    /// `modal_cases`; `modal` stays the first one's.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub other_modal: Vec<ModalResults>,
    /// Per story and diaphragm: masses, centres of mass and of rigidity (missing without diaphragms).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub diaphragm_centers: Vec<DiaphragmCentre>,
    /// Piers' axis angles and cut centroids, spandrels' cut centroids (see [`crate::piers`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pier_sections: Vec<PierSection>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spandrel_sections: Vec<SpandrelSection>,
    /// Floors with designed bars in cracked cases: each floor element's required bars per unit width.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub slab_design: Vec<DesignedSteel>,
    /// Beams with designed bars in cracked cases: each beam element's required top and bottom bars.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub beam_design: Vec<DesignedBeam>,
    /// Per case with steps: its step table and its histories, as the
    /// results folder keeps them; none without such cases. Made by the engine from the steps' results.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub case_steps: Vec<CaseSteps>,
    /// The buckling cases' factors and shapes, in the model's order; never
    /// among the modal cases.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub buckling: Vec<BucklingResults>,
    /// With P-Delta from loads: what results worked out later need from the run (not written out).
    #[serde(skip)]
    pub run_state: Option<crate::later::RunState>,
    /// Per spectrum case with an eccentricity: the displacements under its torques (not written out; kept
    /// for results worked out later).
    #[serde(skip)]
    pub torques: Vec<(Id, Vec<f64>)>,
}

/// One row of the centres of mass and rigidity: the lateral masses
/// of the diaphragm's joints at the story (after the mass source and lumping), the centre of mass (x
/// weighted by the Y masses, y by the X masses), the same for the diaphragm at this story and every story
/// above (cumulative), and the centre of rigidity: the point where a force on this diaphragm alone (the
/// others free) moves it without turning it. A semi-rigid diaphragm keeps its mass at its joints: masses
/// and cumulative values 0, no cumulative centre and no centre of rigidity, the centre of mass of its joints.
#[derive(Debug, Clone, Serialize)]
pub struct DiaphragmCentre {
    pub story: String,
    pub diaphragm: Id,
    pub mass_x: f64,
    pub mass_y: f64,
    pub xcm: Option<f64>,
    pub ycm: Option<f64>,
    pub cum_mass_x: f64,
    pub cum_mass_y: f64,
    pub xccm: Option<f64>,
    pub yccm: Option<f64>,
    pub xcr: Option<f64>,
    pub ycr: Option<f64>,
}

/// Results of a modal (eigen) case, as in the usual modal tables.
#[derive(Debug, Clone, Serialize)]
pub struct ModalResults {
    pub id: Id,
    pub modes: Vec<Mode>,
    /// Joint masses as assembled (after lumping at stories), UX UY UZ RX RY RZ; joints with none left out.
    pub masses: Vec<crate::model::JointMass>,
    /// Total free mass for each direction of the participating mass ratios (translations; rotations as
    /// mass moments of inertia about the centre of mass).
    pub free_mass: [f64; 6],
    /// Centre of all the model's mass, the point the rotation ratios are about.
    pub centre_of_mass: [f64; 3],
    /// Modal load participation ratios: the accelerations UX, UY, UZ, then a Ritz case's starting load
    /// patterns.
    pub load_participation: Vec<LoadParticipation>,
}

/// How much of a load the modes reach, in percent: static (of its static response's strain energy) and
/// dynamic (of its part on massive coordinates; an acceleration's is its cumulative mass ratio).
#[derive(Debug, Clone, Serialize)]
pub struct LoadParticipation {
    /// `"acceleration"` or `"pattern"`.
    pub kind: String,
    pub name: String,
    pub static_percent: f64,
    pub dynamic_percent: f64,
}

/// One mode: period, frequencies, participation and the shape at unit modal mass (φᵀ M φ = 1 in the
/// model's units; the largest translation positive).
#[derive(Debug, Clone, Serialize)]
pub struct Mode {
    pub mode: usize,
    /// Period (s), frequency (cycles/s), circular frequency (rad/s) and eigenvalue ω² (rad²/s²).
    pub period: f64,
    pub frequency: f64,
    pub circular_frequency: f64,
    pub eigenvalue: f64,
    /// Modal participation factors φᵀ M r, UX UY UZ RX RY RZ.
    pub participation: [f64; 6],
    /// Participating mass ratios (φᵀ M r)² / rᵀ M r over the free mass, and their running sums.
    pub mass_ratio: [f64; 6],
    pub sum_mass_ratio: [f64; 6],
    pub shape: Vec<NodeValues<Disp>>,
    /// Each diaphragm's motion at its centre of mass in the mode's shape, per story.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub diaphragm_cm: Vec<crate::diaphragm::DiaphragmMotion>,
    /// A static mode of a Ritz case (a load on massless coordinates): no mass, no period (reported 0),
    /// the shape at unit stiffness (φᵀ K φ = 1); spectrum cases leave it out.
    #[serde(skip_serializing_if = "is_false_ref")]
    pub static_mode: bool,
}

fn is_false_ref(v: &bool) -> bool {
    !*v
}

/// What a mesher hands back: the analysis model and where its parts came from.
///
/// A mesher that splits nothing leaves the map empty (`engine/tests/mesher.rs`).
pub struct Meshed {
    /// The analysis model: the joints and elements the solver runs.
    pub model: Model,
    /// The joints the mesher made, and each shell element and frame piece with its parent object.
    pub info: MeshInfo,
    /// Frame objects split into pieces: object id and its pieces from end i.
    pub pieces: Vec<(Id, Vec<Id>)>,
    /// End length offsets of the split frame objects (the object's results cover the clear length
    /// between them).
    pub offsets: HashMap<Id, [f64; 2]>,
    /// Parent area of every shell element.
    pub parent: HashMap<Id, Id>,
    /// Notes shown with the run.
    pub notes: Vec<String>,
    /// Joints left out of the analysis (nothing attached, *Include in mesh* = No): their loads
    /// went to the floor elements around them, and they stay put.
    pub left_out: Vec<Id>,
    /// Mesh-made hinge links (`~hingeN`) mapped back to `(frame_id, hinge_index)` in the drawn model.
    pub hinge_links: std::collections::BTreeMap<Id, (Id, usize)>,
}

/// Turns the drawn model into the analysis model and the map back to the drawn objects.
///
/// The one extension point meant for code outside the crates (docs/EXTENDING.md, section 1; the
/// smallest example is `engine/tests/mesher.rs`). The standard mesher is `osab_mesh::StandardMesher`.
///
/// The engine calls `mesh` once per run, per replay and per later session (`run_each_with`,
/// `replay_with`, `Session::with_mesher` in `osab-engine`), with the drawn model as given. The solver
/// works on `Meshed::model`; the engine tells its results per object through the map. An error from
/// `mesh` is returned by that call as it is.
///
/// Two rules an implementer keeps:
/// - The same model gives the same mesh on every call: results worked out later mesh the model again
///   and read the stored displacements of the analysis joints, so joints numbered differently the
///   second time give wrong results without any error.
/// - Results worked out later use the mesher of the run: the caller passes the same mesher to all
///   three calls.
pub trait Mesher {
    /// The analysis model and the map back for `model`.
    fn mesh(&self, model: &Model) -> Result<Meshed, Error>;
}

/// Mesh joints, shell elements and frame pieces with their parent objects (the mesh step's output).
#[derive(Debug, Clone, Default, Serialize)]
pub struct MeshInfo {
    /// Joints made by the mesh step (`~1, ~2…`); object joints are in the model.
    pub joints: Vec<MeshJoint>,
    /// Shell elements and the area each came from.
    pub shells: Vec<MeshElement>,
    /// Frame pieces and the frame each came from.
    pub frames: Vec<MeshElement>,
    /// Joints tied to an element's edge (edge constraints).
    pub edge_constraints: Vec<crate::model::EdgeConstraint>,
    /// Mesh-made hinge links (`~hingeN`) mapped back to `(frame_id, hinge_index)` in the drawn model.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub hinge_links: std::collections::BTreeMap<Id, (Id, usize)>,
}

/// A joint made by the mesh step, and where it is.
#[derive(Debug, Clone, Serialize)]
pub struct MeshJoint {
    /// Its id (`~1, ~2…`).
    pub id: Id,
    /// Its X coordinate, in the model's length unit.
    pub x: f64,
    /// Its Y coordinate.
    pub y: f64,
    /// Its Z coordinate.
    pub z: f64,
}

/// A shell element (`parent` = its area) or frame piece (`parent` = its frame) and its joints.
#[derive(Debug, Clone, Serialize)]
pub struct MeshElement {
    /// The element's id in the analysis model.
    pub id: Id,
    /// The drawn object it came from.
    pub parent: Id,
    /// Its joints.
    pub nodes: Vec<Id>,
}

/// Which bound of a combination with a maximum and a minimum (step type Max / Min, written "max" and
/// "min"), or which step of a multi-step case or combination (1-based, written as the number).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Max,
    Min,
    Number(usize),
}

impl Serialize for Step {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        match self {
            Step::Max => s.serialize_str("max"),
            Step::Min => s.serialize_str("min"),
            Step::Number(n) => s.serialize_u64(*n as u64),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StageMark {
    pub number: u32,
    pub name: String,
    pub substep: u32,
    pub days: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CaseResults {
    pub id: Id,
    /// Set for a load combination: its type.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub combination: Option<ComboType>,
    /// Set when the combination has a maximum and a minimum: which of the two this is.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<Step>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stage: Option<StageMark>,
    /// A response spectrum case: every value is a size (positive), combined over the modes and the
    /// directions on its own.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub spectrum: bool,
    pub displacements: Vec<NodeValues<Disp>>,
    pub reactions: Vec<NodeValues<Force>>,
    /// Frame element results (`element` holds the frame id; in 3a every frame is one element).
    pub frames: Vec<ElementResults>,
    /// Forces in the links, same fields as `frames` (`element` holds the link id).
    pub links: Vec<ElementResults>,
    /// The deformations of the links with a law (see [`LinkDeformation`]); none without such links.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub link_deformations: Vec<LinkDeformation>,
    /// The soil pressure under one-sided area springs (see [`SoilPressure`]); none without them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub soil_pressures: Vec<SoilPressure>,
    /// The link directions with a law with memory and the wall fibers (see [`ComponentValues`]); none without them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub components: Vec<ComponentValues>,
    /// Section resultants and extreme strains on reinforced wall elements.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fiber_walls: Vec<FiberWallValues>,
    /// Shell element forces per corner (one element per area in Phase 3a).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shells: Vec<ShellResults>,
    /// Global checks; not given for an envelope (max/min), where they do not apply.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub equilibrium: Option<Equilibrium>,
    /// Base reactions: the sum of the support reactions and spring forces, about the origin, FX FY FZ MX
    /// MY MZ (a spectrum case combines its modes' sums; a combination's max or min, value by value).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub base_reaction: Option<[f64; 6]>,
    /// Story results of a model with story levels (see [`crate::story`]): joint drifts (signed, a
    /// spectrum case's as sizes), the largest of each story by size, story forces at each story's top and
    /// bottom.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub joint_drifts: Vec<JointDrift>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub story_drifts: Vec<StoryDrift>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub story_forces: Vec<StoryForce>,
    /// Each diaphragm's motion at its centre of mass, per story (part of the stories kind).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub diaphragm_cm: Vec<crate::diaphragm::DiaphragmMotion>,
    /// A spectrum case: each diaphragm's largest joint accelerations, per story (stories kind).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub diaphragm_accelerations: Vec<crate::diaphragm::DiaphragmAcceleration>,
    /// The automatic lateral loads the case applied (code seismic and wind patterns), per pattern, story
    /// and diaphragm (see [`LateralLoad`]); none for combinations.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lateral_loads: Vec<LateralLoad>,
    /// The KDS 41 12 00 wind patterns' response per story (`response` patterns; see [`WindResponse`]); none for
    /// combinations.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub wind_response: Vec<WindResponse>,
    /// Pier forces at each pier's top and bottom, spandrel forces at each spandrel's left and right end
    /// (P V2 V3 T M2 M3, see [`crate::piers`]; a spectrum case's as sizes).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub pier_forces: Vec<PierForce>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spandrel_forces: Vec<SpandrelForce>,
    /// A cracked case: the bending factors its last analysis used, per floor element (see
    /// [`crate::cracked`]).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cracked: Vec<CrackedFactors>,
    /// A cracked case with cracking beams: the factor on I33 its last analysis used, per beam element.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cracked_beams: Vec<CrackedBeam>,
    /// A nonlinear static case: the load level its results are at (1: the whole load; less when it stopped).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<f64>,
    /// A one-valued combination added from its parts' results (it names a nonlinear static case): made
    /// again from its parts, never from its own displacements.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub from_parts: bool,
    /// A result of a case with steps: one of its saved steps (`step` its number, 0 the start) or its maximum
    /// or minimum over them (see [`Saved`]); none for every other case.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saved: Option<Saved>,
    /// A case with steps that stopped before its end (its target or its whole load): why. Its saved steps
    /// are those it reached.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stopped: Option<String>,
    /// The head of a history case (`saved: History`): its step table, histories and modal coordinates, handed
    /// on in one piece before its snapshots and its maximum and minimum.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub history: Option<Box<HistoryRecord>>,
}

/// What a history case keeps of every output sample: the step table, the monitors' histories and the modal
/// coordinates (q, its rate and its acceleration of each mode used).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct HistoryRecord {
    pub rows: Vec<StepRecord>,
    pub columns: Vec<HistoryColumn>,
    /// One row per sample, one value per column.
    pub history: Vec<Vec<f64>>,
    /// The modes used, by their numbers in the modal case.
    pub modes: Vec<usize>,
    /// Per sample, per mode used: q, its rate, its acceleration (samples x modes, sample by sample).
    pub q: Vec<f64>,
    pub rate: Vec<f64>,
    pub acceleration: Vec<f64>,
}

/// What a result of a case with steps is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Saved {
    /// A saved step; `snapshot`: its displacements and kinds are kept.
    Step { snapshot: bool },
    /// The case's maximum or minimum (by `step`) over its `count` saved steps.
    Bounds { count: usize },
    /// The head of a history case (see [`CaseResults::history`]).
    History,
}

/// A case with steps in the in-memory results: its step table and its histories (the results folder's
/// `steps.bin`, `hist.json` and `hist.bin`).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CaseSteps {
    pub case: Id,
    /// What its step numbers stand for: "level" (a load level), "time", "stage".
    pub coordinate: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stages: Vec<String>,
    pub rows: Vec<StepRecord>,
    /// One per monitor of the model, in its order.
    pub columns: Vec<HistoryColumn>,
    /// One row per saved step, one value per column.
    pub history: Vec<Vec<f64>>,
}

/// A row of a case's step table.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct StepRecord {
    pub number: u32,
    /// Bit 0: a snapshot (its displacements and kinds are kept).
    pub flags: u32,
    pub level: f64,
    pub time: f64,
    /// 0: none; else 1-based in the case's stage names.
    pub stage: u32,
    pub substep: u32,
}

/// A column of a case's histories: the monitor it follows and its definition as the model gives it.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct HistoryColumn {
    pub monitor: String,
    #[serde(default, skip_serializing_if = "serde_json::Value::is_null")]
    pub definition: serde_json::Value,
}

/// A link with a law: its six deformations in its local axes, end j against end i (U1 U2 U3 R1 R2 R3; U1, the
/// one its law reads, positive in tension).
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LinkDeformation {
    pub element: Id,
    pub u: [f64; 6],
}

/// A link direction with a law with memory, as its memory says at the state (never worked out again from the
/// displacements): its deformation, force, plastic deformation (the deformation less the force over its side's
/// initial slope), the tangent and branch of the piece ahead in the way it last moved. In a case's maximum or
/// minimum over its saved steps each value is the largest (smallest), and `steps` gives the saved step each of
/// deformation, force, plastic deformation and tangent comes from.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct ComponentValues {
    pub element: Id,
    pub direction: String,
    pub deformation: f64,
    pub force: f64,
    pub plastic: f64,
    pub tangent: f64,
    pub branch: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps: Option<[usize; 4]>,
}

/// Governing fiber index (1-based, matching `fiber.<n>` in `components`) and horizontal position
/// along the wall axis about wall centre, for one of the four extreme fiber strains.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, serde::Deserialize)]
pub struct FiberExtreme {
    pub fiber: usize,
    pub position: f64,
}

/// Tension positive. Moment is the sum of force times signed section position.
/// The steps are ordered as the six values below, present only on envelopes.
#[derive(Debug, Clone, PartialEq, Serialize, serde::Deserialize)]
pub struct FiberWallValues {
    pub element: Id,
    pub axial: f64,
    pub moment: f64,
    pub concrete_compression: f64,
    pub concrete_tension: f64,
    pub steel_compression: f64,
    pub steel_tension: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub steps: Option<[usize; 6]>,
    /// Governing fiber for `[concrete_compression, concrete_tension, steel_compression, steel_tension]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub governing: Option<[Option<FiberExtreme>; 4]>,
    /// True for a slot in `[concrete_compression, concrete_tension, steel_compression, steel_tension]`
    /// when the extreme came from a committed substep between output samples (so `steps` does not name it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub between_steps: Option<[bool; 4]>,
}

impl FiberWallValues {
    pub(crate) fn values(&self) -> [f64; 6] {
        [
            self.axial,
            self.moment,
            self.concrete_compression,
            self.concrete_tension,
            self.steel_compression,
            self.steel_tension,
        ]
    }

    pub(crate) fn bound(bound: &mut Vec<Self>, sample: &[Self], k: usize, larger: bool) {
        if sample.is_empty() {
            return;
        }
        if bound.is_empty() {
            bound.extend_from_slice(sample);
            for w in bound {
                w.steps = Some([k; 6]);
            }
            return;
        }
        for (w, s) in bound.iter_mut().zip(sample) {
            let mut values = w.values();
            let steps = w.steps.as_mut().expect("wall envelope");
            let mut gov = w.governing.unwrap_or([None; 4]);
            let s_gov = s.governing.unwrap_or([None; 4]);
            for (i, x) in s.values().into_iter().enumerate() {
                if if larger { x > values[i] } else { x < values[i] } {
                    values[i] = x;
                    steps[i] = k;
                    if i >= 2 {
                        gov[i - 2] = s_gov[i - 2];
                    }
                }
            }
            [
                w.axial,
                w.moment,
                w.concrete_compression,
                w.concrete_tension,
                w.steel_compression,
                w.steel_tension,
            ] = values;
            w.governing = gov.iter().any(Option::is_some).then_some(gov);
        }
    }
}

/// The soil pressure at a corner joint of a shell element on a one-sided area spring: k times the joint's
/// displacement along the element's local 3 where the spring is engaged, 0 where it is not.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SoilPressure {
    pub element: Id,
    pub node: Id,
    pub pressure: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct NodeValues<T> {
    pub node: Id,
    #[serde(flatten)]
    pub values: T,
}

/// One automatic lateral load as a case applied it: the forces of `pattern` at `story` on `diaphragm` (missing:
/// the joints in no diaphragm at that story) summed, Fx and Fy acting at (`x`, `y`) and the moment Mz besides
/// (a wind case's torsion, a seismic load's eccentricity). Scaled as in the case.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct LateralLoad {
    pub pattern: Id,
    pub story: Id,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diaphragm: Option<Id>,
    pub fx: f64,
    pub fy: f64,
    pub mz: f64,
    pub x: f64,
    pub y: f64,
}

/// A KDS 41 12 00 wind pattern's response at a story (5.14, serviceability; see `wind::response`): the peak
/// displacements (model length) and accelerations (length/s²) along the wind and across it, the torsional rotation
/// (rad) and angular acceleration (rad/s²); the across-wind and torsional ones only for a high-rise building with
/// those loads. Not scaled by the case.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct WindResponse {
    pub pattern: Id,
    pub story: Id,
    pub along_disp: f64,
    pub along_accel: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub across_disp: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub across_accel: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotation_accel: Option<f64>,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Disp {
    pub ux: f64,
    pub uy: f64,
    pub uz: f64,
    pub rx: f64,
    pub ry: f64,
    pub rz: f64,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Force {
    pub fx: f64,
    pub fy: f64,
    pub fz: f64,
    pub mx: f64,
    pub my: f64,
    pub mz: f64,
}

impl From<[f64; 6]> for Disp {
    fn from(v: [f64; 6]) -> Self {
        Disp {
            ux: v[0],
            uy: v[1],
            uz: v[2],
            rx: v[3],
            ry: v[4],
            rz: v[5],
        }
    }
}
impl Disp {
    pub fn as_array(&self) -> [f64; 6] {
        [self.ux, self.uy, self.uz, self.rx, self.ry, self.rz]
    }
}
impl From<[f64; 6]> for Force {
    fn from(v: [f64; 6]) -> Self {
        Force {
            fx: v[0],
            fy: v[1],
            fz: v[2],
            mx: v[3],
            my: v[4],
            mz: v[5],
        }
    }
}
impl Force {
    pub fn as_array(&self) -> [f64; 6] {
        [self.fx, self.fy, self.fz, self.mx, self.my, self.mz]
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ElementResults {
    pub element: Id,
    /// End i and end j as analysed (after the end-order rule).
    pub nodes: [Id; 2],
    pub length: f64,
    /// End length offsets at end i and j: the stations cover the clear length between them
    /// (frame forces over the clear length).
    #[serde(skip_serializing_if = "no_offsets")]
    pub offsets: [f64; 2],
    /// Unit vectors of local axes 1, 2 and 3 in global coordinates (rows), as analysed.
    pub axes: [[f64; 3]; 3],
    pub stations: Vec<Station>,
    /// Local end forces on the element (nodes acting on it), kept for queries at any x.
    #[serde(skip)]
    pub end_forces: [f64; 12],
    #[serde(skip)]
    pub loads: Vec<LocalLoad>,
    /// Local end displacements (frames), for deflections at any x.
    #[serde(skip)]
    pub end_displacements: [f64; 12],
    /// Hinges inside the member (releases at the clear-length ends of a member with end offsets); see
    /// `elements::local_displacements`.
    #[serde(skip)]
    pub hinges: crate::elements::frame::Hinges,
    /// Values exist only at the stations (a combination's max or min): queries read the stations.
    #[serde(skip)]
    pub enveloped: bool,
    /// A frame object split into pieces by the mesh step: the pieces' own results, in order from end i
    /// (queries then go to the piece at x; `end_forces`, `loads` and `end_displacements` are unused).
    #[serde(skip)]
    pub pieces: Vec<ElementResults>,
    /// With P-Delta from loads: its moments carry the P-Delta axial force times the member's own
    /// deflection.
    #[serde(skip)]
    pub pdelta: Option<Box<PDeltaShape>>,
}

/// What a frame's moments need with P-Delta from loads: its properties (the P-Delta axial force among
/// them), its end displacements and its hinges, in the axes it is analysed in; and the turn from those
/// axes to the axes its results are given in (a section with a product of inertia is analysed in its
/// principal axes).
#[derive(Debug, Clone)]
pub struct PDeltaShape {
    pub props: crate::elements::Props,
    pub ul: [f64; 12],
    pub hinges: crate::elements::frame::Hinges,
    pub turn: f64,
}

impl PDeltaShape {
    /// The P-Delta part [M2, M3] of the moments at `x` from end i (`frame::pdelta_moments`).
    fn moments(&self, x: f64) -> [f64; 2] {
        let [m2, m3] =
            crate::elements::frame::pdelta_moments(&self.props, &self.ul, &self.hinges, x);
        let (s, c) = self.turn.sin_cos();
        [c * m2 + s * m3, -s * m2 + c * m3]
    }
}

/// Internal forces at distance `x` from end i (common sign convention), and the displacement of the
/// member axis there (global axes, including the deflection caused by member loads).
#[derive(Debug, Clone, Copy, Serialize)]
#[allow(non_snake_case)]
pub struct Station {
    pub x: f64,
    pub P: f64,
    pub V2: f64,
    pub V3: f64,
    pub T: f64,
    pub M2: f64,
    pub M3: f64,
    pub ux: f64,
    pub uy: f64,
    pub uz: f64,
}

pub const STATION_NAMES: [&str; 6] = ["P", "V2", "V3", "T", "M2", "M3"];

/// Shell force names at a corner, in the usual order.
pub const SHELL_NAMES: [&str; 8] = ["F11", "F22", "F12", "M11", "M22", "M12", "V13", "V23"];

/// Forces in one shell element (not averaged between elements): per unit length, in the area's local axes,
/// at each corner (2 x 2 Gauss values extrapolated, not averaged with neighbours).
/// F: membrane forces (tension +); M: moments, positive = tension at the bottom (-3 face);
/// V: transverse shears.
#[derive(Debug, Clone, Serialize)]
pub struct ShellResults {
    /// Shell element id (the area id in Phase 3a).
    pub element: Id,
    /// Parent area object.
    pub area: Id,
    /// Corners as analysed (starting at the first lowest corner).
    pub nodes: Vec<Id>,
    /// Unit vectors of local 1, 2, 3 in global coordinates (rows).
    pub axes: [[f64; 3]; 3],
    pub corners: Vec<ShellCorner>,
}

#[derive(Debug, Clone, Serialize)]
#[allow(non_snake_case)]
pub struct ShellCorner {
    pub node: Id,
    pub F11: f64,
    pub F22: f64,
    pub F12: f64,
    pub M11: f64,
    pub M22: f64,
    pub M12: f64,
    pub V13: f64,
    pub V23: f64,
}

impl ShellCorner {
    pub fn new(node: Id, v: [f64; 8]) -> Self {
        ShellCorner {
            node,
            F11: v[0],
            F22: v[1],
            F12: v[2],
            M11: v[3],
            M22: v[4],
            M12: v[5],
            V13: v[6],
            V23: v[7],
        }
    }

    pub fn as_array(&self) -> [f64; 8] {
        [
            self.F11, self.F22, self.F12, self.M11, self.M22, self.M12, self.V13, self.V23,
        ]
    }
}

impl ElementResults {
    /// [P, V2, V3, T, M2, M3] at distance `x` from end i, taken inside the member: just after end i
    /// at x = 0, otherwise just before x (a point load exactly at x is not yet included).
    pub fn forces_at(&self, x: f64) -> [f64; 6] {
        let side = if x <= 0.0 { Side::Right } else { Side::Left };
        self.forces_at_side(x, side)
    }

    /// Like [`Self::forces_at`], choosing the side of a point load that sits exactly at `x`.
    /// For an envelope, the station at `x` (the first or last of a pair at a point load, by `side`).
    pub fn forces_at_side(&self, x: f64, side: Side) -> [f64; 6] {
        if !self.pieces.is_empty() {
            // The piece holding x; at a joint between two pieces, the one before it (Left) or after.
            let tol = 1e-9 * self.length.max(1.0);
            let mut start = 0.0;
            let last = self.pieces.len() - 1;
            for (k, p) in self.pieces.iter().enumerate() {
                let end = start + p.length;
                let inside = match side {
                    Side::Left => x <= end + tol,
                    Side::Right => x < end - tol,
                };
                if inside || k == last {
                    return p.forces_at_side((x - start).clamp(0.0, p.length), side);
                }
                start = end;
            }
        }
        if !self.enveloped {
            let mut f = internal_forces(&self.end_forces, &self.loads, x, side);
            if let Some(p) = &self.pdelta {
                let [m2, m3] = p.moments(x);
                f[4] += m2;
                f[5] += m3;
            }
            return f;
        }
        let tol = 1e-9 * self.length.max(1.0);
        let at: Vec<&Station> = self
            .stations
            .iter()
            .filter(|s| (s.x - x).abs() <= tol)
            .collect();
        let s = match side {
            Side::Left => at.first(),
            Side::Right => at.last(),
        };
        s.map(|s| [s.P, s.V2, s.V3, s.T, s.M2, s.M3])
            .unwrap_or([f64::NAN; 6])
    }

    /// Positions inside the member of point loads.
    pub fn point_positions(&self) -> Vec<f64> {
        let l = self.length;
        let tol = 1e-9 * l;
        self.loads
            .iter()
            .filter_map(|ld| match *ld {
                LocalLoad::Point { at, .. } if at > tol && at < l - tol => Some(at),
                _ => None,
            })
            .collect()
    }

    fn station_at(&self, x: f64, side: Side) -> Station {
        let f = self.forces_at_side(x, side);
        Station {
            x,
            P: f[0],
            V2: f[1],
            V3: f[2],
            T: f[3],
            M2: f[4],
            M3: f[5],
            ux: 0.0,
            uy: 0.0,
            uz: 0.0,
        }
    }

    /// Fills `stations`: `n` equally spaced points (ends included), plus both sides of every point
    /// load inside the member, so diagrams show the jump and the peak at the load.
    pub fn make_stations(&mut self, n: usize) {
        let at = station_layout(
            self.offsets[0],
            self.length - self.offsets[1],
            self.point_positions(),
            n,
        );
        self.stations = at.into_iter().map(|(x, s)| self.station_at(x, s)).collect();
    }

    /// Forces at the given positions (deflections are filled by the caller).
    pub fn set_stations(&mut self, at: &[(f64, Side)]) {
        self.stations = at.iter().map(|&(x, s)| self.station_at(x, s)).collect();
    }
}

fn no_offsets(o: &[f64; 2]) -> bool {
    *o == [0.0, 0.0]
}

/// Station positions between `a` and `b` (the clear length; ends included): `n` equally spaced points,
/// plus both sides of every point in `points` (point loads) that lies between them.
pub fn station_layout(a: f64, b: f64, mut points: Vec<f64>, n: usize) -> Vec<(f64, Side)> {
    let tol = 1e-9 * b.max(1.0);
    points.retain(|p| *p > a + tol && *p < b - tol);
    points.sort_by(|a, b| a.total_cmp(b));
    points.dedup_by(|a, b| (*a - *b).abs() <= tol);
    let mut at: Vec<(f64, Side)> = (0..n)
        .map(|s| a + (b - a) * s as f64 / (n - 1) as f64)
        .filter(|x| points.iter().all(|p| (p - x).abs() > tol))
        .map(|x| (x, if x <= a { Side::Right } else { Side::Left }))
        .collect();
    for p in points {
        at.push((p, Side::Left));
        at.push((p, Side::Right));
    }
    at.sort_by(|a, b| {
        a.0.total_cmp(&b.0)
            .then((a.1 == Side::Right).cmp(&(b.1 == Side::Right)))
    });
    at
}

/// Global checks for one load case.
#[derive(Debug, Clone, Serialize)]
pub struct Equilibrium {
    /// Resultant of all applied loads [Fx, Fy, Fz, Mx, My, Mz], moments about the origin.
    pub applied: [f64; 6],
    /// Resultant of all support reactions (every restrained DOF, including automatic ones), moments about
    /// the origin.
    pub reactions: [f64; 6],
    /// Largest component of applied + reactions, with the moments taken about the middle of the joints
    /// that can carry a load or a reaction: a force relative to the sum of the sizes of the forces summed
    /// (loads and reactions), a moment relative to the sum of the sizes of the moments summed (each moment,
    /// and each force times its distance from that middle), each scale with the other over the largest
    /// such distance added (`balance.rs`). So it is the unbalance over the size of what the case carries, a fixed small
    /// multiple of the machine precision when balanced, wherever the model lies and also for a torque or
    /// a couple alone.
    pub relative_error: f64,
    /// Largest out-of-balance force at a free DOF (K u - F) relative to the force scale above, or moment
    /// relative to the moment scale. Measures how accurately the equations were solved.
    pub residual: f64,
    /// `relative_error` with each piece of the unbalance forgiven only its own round-off: each free
    /// joint's left-over force up to `ROUNDOFF` times the sizes of the forces summed there, each element's
    /// own unbalance up to `ROUNDOFF` times the sizes of its own forces (docs/SOURCES.md). The check judges
    /// this.
    pub error_beyond_roundoff: f64,
    /// `residual` beyond each joint's own round-off, likewise.
    pub residual_beyond_roundoff: f64,
    /// The largest size of the forces summed at a free joint (its |K||u| + |F|) relative to the case's
    /// scale: how many times the loads the internal forces reach. Round-off is forgiven in proportion, so
    /// a large amplification lets a larger lost load pass unseen there (a stiff part moving far, or a
    /// structure close to unstable); above `AMPLIFIED` the run says so on its own.
    pub amplification: f64,
    /// Relative unbalance limit this sample or step is judged by, written only when above 1e-6
    /// (`balance::STEPS_LIMIT`). Missing means the default limit (1e-6 in the app; `TOLERANCE` in
    /// `is_ok`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    /// The force scale of the numbers above (the sizes of the loads and reactions summed), for the warning over
    /// a case's saved steps (`balance::steps_warning`). Known while the case runs only: not written, 0 when read back.
    #[serde(skip)]
    pub scale: f64,
}

impl Equilibrium {
    /// Both checks pass at this relative level.
    pub const TOLERANCE: f64 = 1e-8;
    /// The round-off forgiven, per size of the terms summed: C eps, C = 16. A backward-stable solve leaves
    /// a few eps of them (3.5 eps seen on real models), and storing u in f64 alone costs eps.
    pub const ROUNDOFF: f64 = 16.0 * f64::EPSILON;
    /// Amplification above which the round-off forgiven at a joint can reach a millionth of the case's
    /// scale (1e-6 / (16 eps), about 2.8e8): below it a lost millionth is always flagged, above it the run
    /// says so. Real models reach 1.5e8, so they are not told; the number is stored for every case.
    pub const AMPLIFIED: f64 = 1e-6 / Self::ROUNDOFF;

    /// Both checks pass, beyond round-off; NaN fails.
    pub fn is_ok(&self) -> bool {
        let limit = self.limit.unwrap_or(Self::TOLERANCE);
        self.error_beyond_roundoff <= limit && self.residual_beyond_roundoff <= limit
    }

    /// The internal forces reach so many times the loads that the round-off forgiven could hide a lost
    /// millionth of the load (also when not a number).
    pub fn amplified(&self) -> bool {
        !(self.amplification <= Self::AMPLIFIED)
    }
}

impl Results {
    /// A load case or a one-valued combination (the max of an enveloped one).
    pub fn case(&self, id: &Id) -> Option<&CaseResults> {
        self.cases.iter().find(|c| &c.id == id)
    }

    /// A result by case or combination id and, for an enveloped combination, its step.
    pub fn case_step(&self, id: &Id, step: Option<Step>) -> Option<&CaseResults> {
        self.cases.iter().find(|c| &c.id == id && c.step == step)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("results serialize")
    }

    /// Mode `n` (1-based) of the modal case.
    pub fn mode(&self, n: usize) -> Option<&Mode> {
        self.modal.as_ref()?.modes.iter().find(|m| m.mode == n)
    }

    /// Every modal case's results: the first, then the others.
    pub fn modal_cases(&self) -> impl Iterator<Item = &ModalResults> {
        self.modal.iter().chain(&self.other_modal)
    }

    /// Mode `n` of modal case `case`.
    pub fn mode_of(&self, case: &Id, n: usize) -> Option<&Mode> {
        self.modal_cases()
            .find(|m| &m.id == case)?
            .modes
            .iter()
            .find(|m| m.mode == n)
    }
}

impl Mode {
    pub fn shape_at(&self, node: &Id) -> Option<&Disp> {
        self.shape
            .iter()
            .find(|d| &d.node == node)
            .map(|d| &d.values)
    }
}

impl CaseResults {
    /// The equilibrium check passed (false for an envelope, which has none).
    pub fn equilibrium_ok(&self) -> bool {
        self.equilibrium.as_ref().is_some_and(|e| e.is_ok())
    }
    pub fn displacement(&self, node: &Id) -> Option<&Disp> {
        self.displacements
            .iter()
            .find(|d| &d.node == node)
            .map(|d| &d.values)
    }
    pub fn reaction(&self, node: &Id) -> Option<&Force> {
        self.reactions
            .iter()
            .find(|r| &r.node == node)
            .map(|r| &r.values)
    }
    pub fn frame(&self, id: &Id) -> Option<&ElementResults> {
        self.frames.iter().find(|e| &e.element == id)
    }
    pub fn link(&self, id: &Id) -> Option<&ElementResults> {
        self.links.iter().find(|e| &e.element == id)
    }
    /// Forces of area `area` at corner `node`: of shell element `element` when given (a meshed area),
    /// else of the area's first element with that corner.
    pub fn shell_corner(&self, area: &Id, element: Option<&Id>, node: &Id) -> Option<&ShellCorner> {
        self.shells
            .iter()
            .filter(|s| &s.area == area && element.is_none_or(|e| &s.element == e))
            .flat_map(|s| s.corners.iter())
            .find(|c| &c.node == node)
    }
}

impl CaseResults {
    /// A case's results with every field empty but its id and combination: a kind worked out later fills
    /// its own fields.
    pub(crate) fn empty(id: Id, combination: Option<ComboType>) -> CaseResults {
        CaseResults {
            id,
            combination,
            step: None,
            stage: None,
            displacements: Vec::new(),
            reactions: Vec::new(),
            frames: Vec::new(),
            shells: Vec::new(),
            links: Vec::new(),
            link_deformations: Vec::new(),
            soil_pressures: Vec::new(),
            components: Vec::new(),
            fiber_walls: Vec::new(),
            equilibrium: None,
            spectrum: false,
            base_reaction: None,
            joint_drifts: Vec::new(),
            story_drifts: Vec::new(),
            story_forces: Vec::new(),
            diaphragm_cm: Vec::new(),
            diaphragm_accelerations: Vec::new(),
            lateral_loads: Vec::new(),
            wind_response: Vec::new(),
            pier_forces: Vec::new(),
            spandrel_forces: Vec::new(),
            cracked: Vec::new(),
            cracked_beams: Vec::new(),
            level: None,
            from_parts: false,
            saved: None,
            stopped: None,
            history: None,
        }
    }
}
/// The required bar areas of one floor element, per unit width: bottom and top bars, local directions 1 and 2.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignedSteel {
    pub element: crate::model::Id,
    pub bottom: [f64; 2],
    pub top: [f64; 2],
    /// The part of each face's bars that the other face's cracked section counts as compression bars: the
    /// face's bars less those designed for an in-plane tension without a compression block (bottom, top).
    #[serde(skip)]
    pub as_compression: [[f64; 2]; 2],
}

/// The required bars of one beam element, at the middle of its clear length: top and bottom face (area).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DesignedBeam {
    pub element: crate::model::Id,
    pub top: f64,
    pub bottom: f64,
    /// Why the section cannot carry the forces of some design combination (those are left out), when it cannot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failed: Option<String>,
}

/// The bending factors a cracked case ends with, per floor shell element (local directions 1 and 2).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrackedFactors {
    pub element: Id,
    pub m11: f64,
    pub m22: f64,
}

/// The bending factor (on I33) a cracked case ends with, per beam frame element.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CrackedBeam {
    pub element: Id,
    pub i33: f64,
}

/// Drift of one joint against the joint below it.
#[derive(Debug, Clone, Serialize)]
pub struct JointDrift {
    pub story: String,
    pub node: Id,
    pub below: Id,
    /// X and Y: (u - u below) / story height.
    pub drift: [f64; 2],
}

/// The largest joint drift of a story in one direction (by size) and its joint.
/// A buckling case's factors, nearest zero first by size, and their shapes.
#[derive(Debug, Clone, Serialize)]
pub struct BucklingResults {
    pub id: Id,
    pub modes: Vec<BucklingMode>,
}

/// One buckling factor (the loads times it buckle the structure; negative: the loads reversed) and its shape,
/// scaled to a largest translation of 1 (of rotations alone: a largest rotation of 1).
#[derive(Debug, Clone, Serialize)]
pub struct BucklingMode {
    pub mode: usize,
    pub factor: f64,
    /// Left out of a results folder's summary (in `buckling/<k>.bin` there).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shape: Vec<NodeValues<Disp>>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct StoryDrift {
    pub story: String,
    pub dir: String,
    pub drift: f64,
    pub node: Id,
}

/// P, VX, VY, T, MX, MY at the top and the bottom of a story.
#[derive(Debug, Clone, Serialize)]
pub struct StoryForce {
    pub story: String,
    pub top: [f64; 6],
    pub bottom: [f64; 6],
}

/// Forces of a pier at one story: P V2 V3 T M2 M3 at its top and bottom.
#[derive(Debug, Clone, Serialize)]
pub struct PierForce {
    pub story: String,
    pub pier: Id,
    pub top: [f64; 6],
    pub bottom: [f64; 6],
}

/// Forces of a spandrel at one story: P V2 V3 T M2 M3 at its left and right end.
#[derive(Debug, Clone, Serialize)]
pub struct SpandrelForce {
    pub story: String,
    pub spandrel: Id,
    pub left: [f64; 6],
    pub right: [f64; 6],
}

/// A pier's axis angle (local 2 from X, degrees) and the centroids of its bottom and top cut.
#[derive(Debug, Clone, Serialize)]
pub struct PierSection {
    pub story: String,
    pub pier: Id,
    pub angle: f64,
    pub bottom: Vec3,
    pub top: Vec3,
}

/// The centroids of a spandrel's left and right cut.
#[derive(Debug, Clone, Serialize)]
pub struct SpandrelSection {
    pub story: String,
    pub spandrel: Id,
    pub left: Vec3,
    pub right: Vec3,
}
