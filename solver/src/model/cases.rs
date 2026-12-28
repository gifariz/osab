use crate::model::{
    is_default, is_zero, is_zero_usize, one, AreaLoad, FrameLoad, Id, MassLoad, NodeLoad, WindLoad,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// P-Delta options: a geometric stiffness added to the stiffness of every case (load cases, the modal
/// case and so spectrum cases, combinations).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PDelta {
    #[serde(default)]
    pub method: PDeltaMethod,
    /// The P-Delta load of the `loads` method: load patterns (in files without patterns, load cases)
    /// times scale factors.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loads: Vec<MassLoad>,
    /// The frames' geometric stiffness wherever it is used (P-Delta from loads, a nonlinear case's own
    /// P-Delta, buckling): the consistent one (the default), the flexible length's chord only, or the
    /// joint-to-joint chord (end zones included). Shells keep theirs.
    #[serde(default, skip_serializing_if = "is_default")]
    pub geometric_stiffness: GeometricStiffness,
}

/// A frame's geometric stiffness under its P-Delta axial force.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum GeometricStiffness {
    /// From the member's own bending shape over its flexible length (rotation terms included).
    #[default]
    Consistent,
    /// From the chord of the flexible length only: the axial force over that length on the transverse
    /// translations of its ends, both planes, no rotation terms; the P-Delta moments along the member
    /// follow the chord.
    ChordOnly,
    /// From the chord over the whole element (end zones included): the axial force over the
    /// joint-to-joint length on the transverse translations of the end joints, both planes, no rotation
    /// terms and no separate rigid-arm terms; the P-Delta moments along the member follow the chord.
    ChordJointToJoint,
}

/// What the analysis does when the structure is unstable (a direction without stiffness: a part not
/// held, a mechanism).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OnInstability {
    /// A tiny stiffness is put in each such direction and the analysis goes on; the directions are
    /// listed with the results, which can be wrong for the whole structure.
    #[default]
    Continue,
    /// The analysis stops with the first such joint and direction.
    Stop,
}

impl OnInstability {
    pub(super) fn is_default(&self) -> bool {
        *self == OnInstability::Continue
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PDeltaMethod {
    /// No P-Delta.
    #[default]
    None,
    /// Non-iterative, from the mass: every joint with mass pulls sideways by its weight over its height
    /// above the base, as a negative spring to the ground (UX, UY).
    Mass,
    /// Iterative, from loads: the axial forces of the P-Delta load (solved with P-Delta) give the frames
    /// and shells their geometric stiffness.
    Loads,
}

/// A modal case: `modes` Eigen vectors (default 12; fewer when the model has fewer mass DOFs), or with
/// `"type": "ritz"` that many load-dependent Ritz vectors from the starting loads `starts`
///.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ModalCase {
    #[serde(default = "modal_id")]
    pub id: Id,
    #[serde(default = "twelve")]
    pub modes: usize,
    #[serde(rename = "type", default, skip_serializing_if = "is_default")]
    pub kind: ModalType,
    /// Ritz starting loads, in order (the order matters when the modes run out mid-cycle).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub starts: Vec<RitzStart>,
    /// The mass source it uses (an id of `mass_sources`); missing = the default (the first) source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass_source: Option<Id>,
    /// The stiffness it starts on: the end tangent of the nonlinear static case named here; missing = the
    /// stiffness `stiffness` says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stiffness_from: Option<Id>,
    /// The model's stiffness (the default) or the unstressed one (see [`CaseStiffness`]).
    #[serde(default, skip_serializing_if = "CaseStiffness::is_model")]
    pub stiffness: CaseStiffness,
}

/// The stiffness a modal or linear case starts on when it names no case.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CaseStiffness {
    /// The model's stiffness with its P-Delta option (written by leaving the field out).
    #[default]
    Model,
    /// The stiffness without the model's P-Delta: first order (without P-Delta in the model, the same as
    /// `Model`).
    Unstressed,
}

impl CaseStiffness {
    pub fn is_model(&self) -> bool {
        *self == CaseStiffness::Model
    }
}

impl ModalCase {
    /// Whether the case uses a field of the case set (file format 3): a mass source or a stiffness of its own.
    pub fn uses_case_set(&self) -> bool {
        self.mass_source.is_some() || self.stiffness_from.is_some() || !self.stiffness.is_model()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ModalType {
    #[default]
    Eigen,
    Ritz,
}

/// One starting load of a Ritz case: a ground acceleration (its load is the mass times a unit
/// acceleration in that direction) or a load pattern's loads. `cycles` limits the vectors it
/// generates (the first static solve is cycle 1); 0 or missing = no limit.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RitzStart {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accel: Option<Accel>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<Id>,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub cycles: usize,
    /// The pattern's loads, written here by [`Model::with_patterns`] (the mesh step then treats them
    /// like a load case's). Not for input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loads: Option<Box<LoadCase>>,
}

/// A ground acceleration direction of a Ritz starting load.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accel {
    UX,
    UY,
    UZ,
    RX,
    RY,
    RZ,
}

impl Accel {
    /// The global direction: 0 to 5 (UX UY UZ RX RY RZ).
    pub fn dir(self) -> usize {
        self as usize
    }
}

impl RitzStart {
    /// The name of this start in results: the direction or the pattern.
    pub fn name(&self) -> String {
        match (&self.accel, &self.pattern) {
            (Some(a), _) => format!("{a:?}"),
            (None, Some(p)) => p.to_string(),
            _ => String::new(),
        }
    }
}

fn modal_id() -> Id {
    Id("Modal".into())
}

fn twelve() -> usize {
    12
}

/// One part of a load case: a load pattern times `scale`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PatternLoad {
    pub pattern: Id,
    #[serde(default = "one")]
    pub scale: f64,
}

/// A linear static load case: the load patterns in `loads` times their scale factors, plus loads of its
/// own (files written before load patterns keep their loads on the case).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LoadCase {
    pub id: Id,
    /// Load patterns and scale factors; [`Model::with_patterns`] writes them into the case's own lists.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loads: Vec<PatternLoad>,
    #[serde(default)]
    pub node_loads: Vec<NodeLoad>,
    /// Loads on frames. Older files call this list `member_loads`.
    #[serde(default, alias = "member_loads")]
    pub frame_loads: Vec<FrameLoad>,
    /// Uniform loads on areas.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub area_loads: Vec<AreaLoad>,
    /// User wind loads (from the case's patterns).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wind_loads: Vec<WindLoad>,
    /// Automatic seismic loads (from the case's patterns).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seismic_loads: Vec<crate::model::lateral::seismic::SeismicLoad>,
    /// Automatic wind loads (from the case's patterns).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub auto_wind: Vec<crate::model::lateral::wind::WindAutoLoad>,
    /// Self-weight multiplier of the load case (usually 1 for Dead); missing = 0.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub self_weight: f64,
    /// Set by the mesh step when the case loads a Membrane floor: the same loads as a mass source counts
    /// them. Their mass is taken at the floor's element corners, like element mass, not after the load
    /// transfer to the beams.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass_loads: Option<Box<LoadCase>>,
    /// Short-term cracked floors (see [`crate::cracked`]); missing = a linear case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cracked: Option<crate::model::cracking::CrackedCase>,
    /// A nonlinear static case (gap and hook laws and one-sided springs act), from zero or continuing
    /// another; missing = a linear case.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonlinear: Option<NonlinearCase>,
    /// A linear case on the stiffness at the end of the nonlinear static case named here; missing = on the
    /// model's own stiffness.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stiffness_from: Option<Id>,
    /// A linear case's stiffness when it names no case: the model's (the default) or the unstressed one.
    #[serde(default, skip_serializing_if = "CaseStiffness::is_model")]
    pub stiffness: CaseStiffness,
}

// Keep an invalid count until validation can name its case. Step coordinates use u32.
fn stage_count<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<usize>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    if value.is_null() {
        return Ok(None);
    }
    Ok(Some(
        value
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .unwrap_or(0) as usize,
    ))
}

/// The settings of a nonlinear static case.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct NonlinearCase {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stages: Option<Vec<super::Stage>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save_stages: Option<String>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "stage_count"
    )]
    pub stage_steps: Option<usize>,
    /// Whether the days of its stages age the concrete whose material has a `time` (true); missing = no.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub time_effects: Option<serde_json::Value>,
    /// The time steps that the days of a stage are divided into (1, or 3 and more).
    #[serde(
        deserialize_with = "stage_count",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub time_steps: Option<usize>,
    /// How the days are divided: "growing" (missing; step k of N ends at the days times (k/N)^3) or "equal".
    #[serde(
        deserialize_with = "time_word",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub time_grid: Option<String>,
    /// What a frame's creep follows: "consistent" (missing; its whole elastic deformation) or "end_forces".
    #[serde(
        deserialize_with = "time_word",
        default,
        skip_serializing_if = "Option::is_none"
    )]
    pub frame_creep: Option<String>,
    /// The nonlinear static case it starts from (its end state and loads); missing = from zero.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub continue_from: Option<Id>,
    /// Its geometric nonlinearity: none (missing) or P-Delta from its own axial forces.
    #[serde(default, skip_serializing_if = "Geometry::is_none")]
    pub geometry: Geometry,
    /// How its load is applied: displacement or conjugate displacement control (file format 3); missing =
    /// load control, the whole load.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub control: Option<CaseControl>,
    /// The steps it saves (file format 3); missing = its end only (a displacement-controlled case: the
    /// default saving, see [`NonlinearCase::saving`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub save: Option<SaveSteps>,
    /// Cut steps at the laws' events. Missing is off for every nonlinear static case
    /// of a model with a fiber wall, on otherwise. A written value always wins.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub events: Option<Events>,
    /// The most steps a case solved step by step takes (file format 5); missing = 1,000.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_steps: Option<usize>,
    /// The relative unbalance a step is accepted at (file format 5; part C3, not built yet: refused by name);
    /// missing = today's balance to round-off.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tolerance: Option<f64>,
    /// The iterations of a step without events (file format 5; part C2): constant-stiffness
    /// iterations, Newton iterations, and the stall rule's count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iterations: Option<Iterations>,
    /// Any other field: unknown names, refused.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

/// Keep written words in the flattened fields for validation and round trips.
/// The numeric settings then remain unset, as for a missing field.
#[derive(Deserialize)]
#[serde(
    untagged,
    expecting = "constant, newton, stall and trials take a whole number, line_search.tolerance a number; \
                 stall and tolerance also \"off\""
)]
pub(super) enum Control<T> {
    Number(T),
    Word(String),
}

impl<T> Control<T> {
    pub(super) fn read(
        self,
        name: &str,
        fields: &mut BTreeMap<String, serde_json::Value>,
    ) -> Option<T> {
        match self {
            Self::Number(n) => Some(n),
            Self::Word(word) => {
                fields.insert(name.into(), word.into());
                None
            }
        }
    }
}

#[derive(Deserialize)]
struct IterationsFields {
    constant: Option<Control<i64>>,
    newton: Option<Control<i64>>,
    stall: Option<Control<i64>>,
    #[serde(flatten)]
    other: BTreeMap<String, serde_json::Value>,
}

impl From<IterationsFields> for Iterations {
    fn from(mut fields: IterationsFields) -> Self {
        Self {
            constant: fields
                .constant
                .and_then(|v| v.read("constant", &mut fields.other)),
            newton: fields
                .newton
                .and_then(|v| v.read("newton", &mut fields.other)),
            stall: fields
                .stall
                .and_then(|v| v.read("stall", &mut fields.other)),
            other: fields.other,
        }
    }
}

/// The iterations of a nonlinear step or substep: `constant` on a kept
/// stiffness (static cases only), then Newton iterations up to `newton` in all,
/// and the stall rule (an attempt is given up after `stall` iterations without a new lowest unbalance). Each a
/// whole number of 1 or more, read as written so the check names a zero, a negative or an unknown key.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(from = "IterationsFields")]
pub struct Iterations {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constant: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newton: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stall: Option<i64>,
    /// A written "off" for history stall, and invalid words or unknown names.
    #[serde(flatten)]
    pub other: BTreeMap<String, serde_json::Value>,
}

impl Iterations {
    /// The first malformed value, described for the check's message (`path`: where the object sits): an unknown
    /// key, or a count below 1. None when every value is well formed.
    pub fn malformed(&self, path: &str, history: bool) -> Option<String> {
        for (name, value) in &self.other {
            match name.as_str() {
                "stall" if history && value == "off" => continue,
                "stall" if history => {
                    return Some(format!(
                        "{path}.stall must be a whole number of 1 or more or \"off\""
                    ))
                }
                "constant" | "newton" | "stall" => {
                    return Some(format!("{path}.{name} must be a whole number of 1 or more"))
                }
                _ => return Some(format!("unknown field {name} in {path}")),
            }
        }
        [
            (self.constant, "constant"),
            (self.newton, "newton"),
            (self.stall, "stall"),
        ]
        .into_iter()
        .find(|(value, _)| value.is_some_and(|n| n < 1))
        .map(|(_, key)| format!("{path}.{key} must be 1 or more"))
    }
}

/// A nonlinear case's events setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Events {
    On,
    Off,
}

/// The most steps a case solved step by step takes when it does not say.
pub const MOST_STEPS: usize = 1000;

impl NonlinearCase {
    /// A frame hinge alone does not change the default.
    pub fn events_on(&self, model: &crate::model::Model) -> bool {
        match self.events {
            Some(value) => value == Events::On,
            None => !model.areas.iter().any(|area| {
                model
                    .area_section(&area.section)
                    .is_some_and(|s| model.area_has_fiber_wall(area, s))
            }),
        }
    }

    /// The most steps it takes.
    pub fn most_steps(&self) -> usize {
        self.max_steps.unwrap_or(MOST_STEPS)
    }

    /// Whether it is a case with steps: it saves several steps (displacement control always does).
    pub fn has_steps(&self) -> bool {
        self.control.is_some()
            || self.save.is_some()
            || (self.stages.is_some() && self.save_stages.as_deref() == Some("each"))
    }

    /// The steps it saves when it is a case with steps: its own `save`, or the default.
    pub fn saving(&self) -> Option<SaveSteps> {
        (self.control.is_some() || self.save.is_some())
            .then(|| self.save.clone().unwrap_or_default())
    }
}

/// Displacement control of a nonlinear static case: the load level is
/// the unknown, the case's loads the reference load. The monitored displacement is a joint's (`joint`, `dof`)
/// or a monitor's that is linear in the displacements (a joint DOF or a generalized displacement); `target` is
/// its change from the case's start (not 0; a continued case ends at its start's value plus the target), its sign
/// the way the reference load moves it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CaseControl {
    #[serde(rename = "type")]
    pub kind: ControlKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub joint: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dof: Option<crate::model::monitors::JointDof>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor: Option<Id>,
    pub target: f64,
}

/// What each step of a displacement-controlled case moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControlKind {
    /// The monitored displacement.
    Displacement,
    /// The conjugate displacement: the work-weighted coordinate sum(P u) / sum|P| over the reference load's
    /// translational components (it goes on where the monitored displacement turns back); the case still ends
    /// at the monitored displacement's target.
    Conjugate,
}

/// The steps a case with steps saves: at least `min_steps` steps (their nominal size: the way to the end over
/// `min_steps`), at most `max_steps` saved; `positive_only`: steps whose monitored displacement moved away from
/// the target are not saved.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SaveSteps {
    #[serde(default = "ten")]
    pub min_steps: usize,
    #[serde(default = "hundred")]
    pub max_steps: usize,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub positive_only: bool,
}

impl Default for SaveSteps {
    fn default() -> SaveSteps {
        SaveSteps {
            min_steps: 10,
            max_steps: 100,
            positive_only: false,
        }
    }
}

fn ten() -> usize {
    10
}

fn hundred() -> usize {
    100
}

/// The geometric nonlinearity of a nonlinear static case.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Geometry {
    /// None: first order (written by leaving the field out).
    #[default]
    None,
    /// P-Delta from the case's own axial forces.
    PDelta,
    /// Large displacements in a nonlinear static case (each frame turns with its chord).
    Large,
}

impl Geometry {
    pub fn is_none(&self) -> bool {
        *self == Geometry::None
    }
}

/// Load combination types in common use (Absolute Add and Range Add are left out).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ComboType {
    /// Sum of scaled results.
    LinearAdd,
    /// Largest and smallest of the scaled results.
    Envelope,
    /// Square root of the sum of the squared scaled results, as a maximum (+) and a minimum (-). A part
    /// with a maximum and a minimum counts with the larger of their sizes.
    Srss,
    /// The mean of its parts (a record set's result; file format 3), by its `of` rule.
    Mean,
}

/// What a `mean` combination averages.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MeanOf {
    /// Each part's peak (the larger size of its maximum and minimum), shown as +R and -R.
    Peaks,
    /// The parts' maxima and, apart, their minima.
    Extremes,
}

/// One part of a combination: a load case or another combination, times `scale`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ComboItem {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub combo: Option<Id>,
    pub scale: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LoadCombination {
    pub id: Id,
    #[serde(rename = "type")]
    pub kind: ComboType,
    pub items: Vec<ComboItem>,
    /// A `mean`'s rule (required there, refused elsewhere).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub of: Option<MeanOf>,
}

/// Marks a step of a multi-step case or combination in the id it runs under (`step_id`), and a combination
/// made only to work others out (never handed on).
pub const STEP_MARK: char = '\u{1f}';

/// The id step `n` (1-based) of a multi-step case or combination runs under.
pub fn step_id(id: &Id, n: usize) -> Id {
    Id(format!("{}{STEP_MARK}{n}", id.0))
}

/// The id and step a result is shown with: (`id`, None) for an id with no step; None for a combination
/// made only to work others out.
pub fn shown_id(id: &Id) -> Option<(Id, Option<usize>)> {
    if id.0.starts_with(STEP_MARK) {
        return None;
    }
    match id.0.rsplit_once(STEP_MARK) {
        Some((base, n)) => Some((Id(base.to_string()), n.parse().ok())),
        None => Some((id.clone(), None)),
    }
}

impl LoadCase {
    /// The same loads times `s`.
    pub fn scaled(&self, s: f64) -> LoadCase {
        let mut c = self.clone();
        c.self_weight *= s;
        for l in &mut c.node_loads {
            for v in [
                &mut l.fx, &mut l.fy, &mut l.fz, &mut l.mx, &mut l.my, &mut l.mz,
            ] {
                *v *= s;
            }
        }
        for l in &mut c.frame_loads {
            match l {
                FrameLoad::Uniform { w, .. } => *w *= s,
                FrameLoad::Trapezoidal { w1, w2, .. } => {
                    *w1 *= s;
                    *w2 *= s;
                }
                FrameLoad::Point { p, .. } => *p *= s,
            }
        }
        for l in &mut c.area_loads {
            l.q *= s;
        }
        for l in &mut c.wind_loads {
            l.fx *= s;
            l.fy *= s;
            l.mz *= s;
        }
        for l in &mut c.seismic_loads {
            l.scale *= s;
        }
        for l in &mut c.auto_wind {
            l.scale *= s;
        }
        c
    }

    /// Adds `other`'s loads and self-weight multiplier times `s` to this case.
    pub fn add(&mut self, other: &LoadCase, s: f64) {
        let part = other.scaled(s);
        self.node_loads.extend(part.node_loads);
        self.frame_loads.extend(part.frame_loads);
        self.area_loads.extend(part.area_loads);
        self.wind_loads.extend(part.wind_loads);
        self.seismic_loads.extend(part.seismic_loads);
        self.auto_wind.extend(part.auto_wind);
        self.self_weight += part.self_weight;
    }

    /// Whether this case's expanded automatic loads take their periods from the modes.
    pub fn auto_loads_need_modes(&self) -> bool {
        use crate::model::lateral::seismic::PeriodKind;
        self.seismic_loads.iter().any(|l| {
            l.code
                .as_ref()
                .is_some_and(|s| s.period == PeriodKind::Program)
                || l.spectrum
                    .as_ref()
                    .is_some_and(|s| s.period == PeriodKind::Program)
        }) || self.auto_wind.iter().any(|w| {
            (w.code.flexible && w.code.gd.is_none())
                || (w.code.high_rise && (w.code.across || w.code.torsion))
                || w.code.response
        })
    }
}
fn time_word<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    let v = serde_json::Value::deserialize(d)?;
    Ok((!v.is_null()).then(|| v.as_str().unwrap_or_default().to_owned()))
}
impl NonlinearCase {
    pub fn timed(&self) -> bool {
        self.time_effects
            .as_ref()
            .and_then(serde_json::Value::as_bool)
            == Some(true)
    }
    /// Whether frames creep from their end forces alone.
    pub(crate) fn creeps_from_ends(&self) -> bool {
        self.frame_creep.as_deref() == Some("end_forces")
    }
}
