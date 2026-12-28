//! Hinge library:
//! user definitions (`hinge_properties`), rules (`hinge_rules`), on-the-fly generated entries,
//! assignments on frames (`frames[].hinges`), areas (`areas[].hinges`), and area sections
//! (`area_sections[].hinges`), plus format-5 migration from `wall_reinforcement` and
//! `moment-rotation`.

use crate::model::{
    is_false, Area, AreaSection, FiberCounts, Hysteresis, Id, Model, PivotParams, Release,
    WallReinforcement, LINK_DIRECTIONS,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::{BTreeMap, HashMap};

/// The hinge formulation type (optional in JSON; `single` by default).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HingeKind {
    #[serde(rename = "single")]
    Single,
    #[serde(rename = "moment-rotation")]
    MomentRotation,
    #[serde(rename = "force-deformation")]
    ForceDeformation,
    #[serde(rename = "fiber-frame")]
    FiberFrame,
    #[serde(rename = "fiber-wall")]
    FiberWall,
    #[serde(rename = "p-m-m")]
    PMM,
}

impl HingeKind {
    /// True for single-DOF hinges (`single`, legacy `moment-rotation`, `force-deformation`).
    pub fn is_single(self) -> bool {
        matches!(
            self,
            HingeKind::Single | HingeKind::MomentRotation | HingeKind::ForceDeformation
        )
    }
}

/// Deformation-controlled (`backbone`, default) or force-controlled (`capacity`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HingeBehaviour {
    #[default]
    Backbone,
    Capacity,
}

impl HingeBehaviour {
    pub fn is_backbone(&self) -> bool {
        *self == HingeBehaviour::Backbone
    }
}

/// A named source for a rule input (`{"from": "section"}`, `"rebar"`, or `"design"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RuleSource {
    pub from: String,
}

/// A rule input: either a typed value or taken from a named source (`{"from": "..."}`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RuleValue<T> {
    From(RuleSource),
    Typed(T),
}

/// A capacity input: a positive number in a5, or `{"from": "rebar" | "design"}` (refused by name).
pub type CapacityValue = RuleValue<f64>;

/// What a wall capacity-only entry is checked over (`wall` = each wall's own force, `pier` = pier sum at story).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CapacityOver {
    #[default]
    Wall,
    Pier,
}

impl CapacityOver {
    pub fn is_wall(&self) -> bool {
        *self == CapacityOver::Wall
    }
}

/// Fiber-wall layout: `even` (uniform strips) or `listed` (explicit fibers, F1b).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FiberWallLayout {
    #[default]
    Even,
    Listed,
}

/// One explicit fiber of a `"layout": "listed"` `fiber-wall` definition (F1b).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListedWallFiber {
    pub x: f64,
    pub area: f64,
    pub material: Id,
}

/// Longitudinal rebar layout on a rectangular `fiber-frame` hinge section (H1).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct FiberFrameBars {
    /// Area of one longitudinal bar.
    pub area: f64,
    /// Bar counts `[n_along_2, n_along_3]` along the two perimeter faces (`>= 2` each).
    pub count: [usize; 2],
}

/// Rectangular concrete + rebar section for a typed `fiber-frame` definition (H1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FiberFrameRect {
    /// Width along local axis 3 (`z`).
    pub b: f64,
    /// Depth along local axis 2 (`y`).
    pub h: f64,
    pub concrete: Id,
    pub steel: Id,
    /// Distance from section face to longitudinal bar centrelines.
    pub cover: f64,
    pub bars: FiberFrameBars,
    /// Optional regular `[ny, nz]` concrete grid; omitted uses the 17-fiber ring + 3x3 core layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fibers: Option<[usize; 2]>,
    /// Subtract rebar area from concrete area (default `true`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bars_out_of_concrete: Option<bool>,
}

/// Rectangular section for a `fiber-frame` rule (`hinge_rules`), allowing `{"from": "section"}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FiberFrameRectRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub b: Option<RuleValue<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h: Option<RuleValue<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concrete: Option<RuleValue<Id>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steel: Option<RuleValue<Id>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cover: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bars: Option<FiberFrameBars>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fibers: Option<[usize; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bars_out_of_concrete: Option<bool>,
}

/// One explicit fiber `{y, z, area, material}` of a listed `fiber-frame` hinge (H1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListedFrameFiber {
    pub y: f64,
    pub z: f64,
    pub area: f64,
    pub material: Id,
}

/// Section of a typed `fiber-frame` definition: either a rectangle with bars or listed fibers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FiberFrameSection {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rectangle: Option<FiberFrameRect>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fibers: Vec<ListedFrameFiber>,
}

/// Section of a `fiber-frame` rule (`hinge_rules`).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct FiberFrameSectionRule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rectangle: Option<FiberFrameRectRule>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fibers: Vec<ListedFrameFiber>,
}

/// One resolved fiber of a `fiber-frame` hinge, ready for mesh lowering.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedFrameFiber {
    pub y: f64,
    pub z: f64,
    pub area: f64,
    pub material: Id,
    pub steel: bool,
}

/// Resolved `fiber-frame` hinge for a specific frame object (H1).
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedFiberFrame {
    pub length: f64,
    pub actions: Vec<HingeDirection>,
    pub fibers: Vec<ResolvedFrameFiber>,
}

/// Where on a wall a capacity-only hinge is checked (`top`, `bottom`, or missing = larger end).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WallHingeAt {
    Top,
    Bottom,
}

/// A hinge assignment on a wall area (`areas[].hinges`) or area section (`area_sections[].hinges`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AreaHinge {
    pub property: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<WallHingeAt>,
}

/// The internal force/moment direction a hinge acts in (frame local axes, or wall in-plane `P`, `V2`, `M3`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HingeDirection {
    P,
    V2,
    V3,
    T,
    M2,
    M3,
}

impl HingeDirection {
    /// Index in a link's six local deformations (0 U1 .. 5 R3), matching frame internal forces.
    pub fn dof(self) -> usize {
        self as usize
    }

    /// The corresponding link direction name (`"U1"`..`"R3"`).
    pub fn link_direction(self) -> &'static str {
        LINK_DIRECTIONS[self.dof()]
    }

    /// The corresponding frame end release.
    pub fn release(self) -> Release {
        match self {
            HingeDirection::P => Release::P,
            HingeDirection::V2 => Release::V2,
            HingeDirection::V3 => Release::V3,
            HingeDirection::T => Release::T,
            HingeDirection::M2 => Release::M2,
            HingeDirection::M3 => Release::M3,
        }
    }

    /// Display name for messages (`"P"`, `"V2"`, `"V3"`, `"T"`, `"M2"`, `"M3"`).
    pub fn name(self) -> &'static str {
        match self {
            HingeDirection::P => "P",
            HingeDirection::V2 => "V2",
            HingeDirection::V3 => "V3",
            HingeDirection::T => "T",
            HingeDirection::M2 => "M2",
            HingeDirection::M3 => "M3",
        }
    }

    /// Whether this direction is a valid wall in-plane action (`P`, `V2`, `M3`).
    pub fn is_wall_action(self) -> bool {
        matches!(
            self,
            HingeDirection::P | HingeDirection::V2 | HingeDirection::M3
        )
    }
}

/// Whether a hinge property's backbone values and limits are given relative to the yield values.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HingeRelative {
    #[serde(default, alias = "force", skip_serializing_if = "is_false")]
    pub moment: bool,
    #[serde(default, alias = "deformation", skip_serializing_if = "is_false")]
    pub rotation: bool,
}

impl HingeRelative {
    pub fn is_default(&self) -> bool {
        !self.moment && !self.rotation
    }
}

/// Yield values scaling a relative hinge backbone (optional defaults on a property; overridden on an assignment).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct HingeYield {
    #[serde(default, alias = "force", skip_serializing_if = "Option::is_none")]
    pub moment: Option<f64>,
    #[serde(
        default,
        alias = "deformation",
        skip_serializing_if = "Option::is_none"
    )]
    pub rotation: Option<f64>,
}

impl HingeYield {
    pub fn is_empty(&self) -> bool {
        self.moment.is_none() && self.rotation.is_none()
    }
}

/// What happens past the last point (E) of a hinge backbone.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BeyondLast {
    #[default]
    Extrapolate,
    Zero,
}

impl BeyondLast {
    pub fn is_default(&self) -> bool {
        *self == BeyondLast::Extrapolate
    }
}

fn default_hinge_hysteresis() -> Hysteresis {
    Hysteresis::Kinematic
}

/// Limits the negative slope magnitude of every falling segment (and the `beyond_last: "zero"`
/// drop) on a bending frame hinge's backbone to `ratio * EI_eff / L_seg`, where `L_seg` is the
/// full member length `L` when `relative_length` is omitted, `relative_length * L` for interior
/// hinges (`0 < at < 1`), and `0.5 * relative_length * L` for member-end hinges (`at == 0` or `1`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NegativeLimit {
    pub ratio: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub relative_length: Option<f64>,
}

/// A user-defined hinge library entry (`hinge_properties`): either a single-DOF backbone or
/// capacity entry, or a typed `fiber-wall` / `fiber-frame` / `p-m-m` definition.
#[derive(Debug, Clone, PartialEq)]
pub struct HingeProperty {
    pub id: Id,
    pub kind: Option<HingeKind>,
    pub behaviour: HingeBehaviour,
    pub direction: HingeDirection,
    /// True when `direction` was provided (or constructed in Rust); false if omitted in JSON.
    pub has_direction: bool,
    pub relative: HingeRelative,
    pub yield_values: Option<HingeYield>,
    /// Positive-side B, C, D, E points `[deformation, force_or_moment]`.
    pub points: Vec<[f64; 2]>,
    /// Optional negative-side B, C, D, E points; missing (or null) = symmetric with `points`.
    pub negative: Option<Vec<[f64; 2]>>,
    pub beyond_last: BeyondLast,
    /// Missing = kinematic; accepts `kinematic`, `isotropic`, `takeda`, or `pivot`.
    pub hysteresis: Hysteresis,
    pub pivot: Option<PivotParams>,
    /// Optional cap on negative backbone slopes (`M2` and `M3` hinges only).
    pub negative_limit: Option<NegativeLimit>,
    /// Plastic deformation limits by limit-state name (relative or absolute as `relative.rotation`).
    pub limits: BTreeMap<String, f64>,
    /// Capacity value for `"behaviour": "capacity"` entries.
    pub capacity: Option<CapacityValue>,
    /// For wall capacity-only entries: `"wall"` (default) or `"pier"`.
    pub over: Option<CapacityOver>,
    /// Optional horizontal reinforcement ratio stored as data on capacity-only wall shear entries (F2).
    pub horizontal: Option<f64>,
    /// For `fiber-wall`: `"even"` (default) or `"listed"`.
    pub layout: Option<FiberWallLayout>,
    /// For `fiber-wall` even layout: typed wall thickness.
    pub thickness: Option<f64>,
    /// For `fiber-wall` even layout: vertical steel reinforcement ratio.
    pub vertical: Option<f64>,
    /// For `fiber-wall` even layout: concrete and steel strip counts (default 7 and 6).
    pub strips: Option<FiberCounts>,
    /// For `fiber-wall` even layout: concrete material id.
    pub concrete: Option<Id>,
    /// For `fiber-wall` even layout: steel material id.
    pub steel: Option<Id>,
    /// For `fiber-wall` even layout: subtract steel area from concrete (default true).
    pub bars_out_of_concrete: Option<bool>,
    /// For `fiber-wall` listed layout: section width checked against the wall panel width.
    pub width: Option<f64>,
    /// For `fiber-wall` listed layout: explicit fibers `{x, area, material}`.
    pub fibers: Vec<ListedWallFiber>,
    /// For `fiber-frame` (H1): active coupled actions (`["P", "M2", "M3"]` or `["P", "M3"]`).
    pub actions: Vec<HingeDirection>,
    /// For `fiber-frame` (H1): plastic hinge length `L_p`.
    pub length: Option<f64>,
    /// For `fiber-frame` (H1): rectangular section with bars or listed `{y, z, area, material}` fibers.
    pub section: Option<FiberFrameSection>,
}

impl Default for HingeProperty {
    fn default() -> Self {
        HingeProperty {
            id: Id::default(),
            kind: None,
            behaviour: HingeBehaviour::Backbone,
            direction: HingeDirection::M3,
            has_direction: true,
            relative: HingeRelative::default(),
            yield_values: None,
            points: Vec::new(),
            negative: None,
            beyond_last: BeyondLast::default(),
            hysteresis: default_hinge_hysteresis(),
            pivot: None,
            negative_limit: None,
            limits: BTreeMap::new(),
            capacity: None,
            over: None,
            horizontal: None,
            layout: None,
            thickness: None,
            vertical: None,
            strips: None,
            concrete: None,
            steel: None,
            bars_out_of_concrete: None,
            width: None,
            fibers: Vec::new(),
            actions: Vec::new(),
            length: None,
            section: None,
        }
    }
}

#[derive(Serialize, Deserialize)]
struct RawHingeProperty {
    id: Id,
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    kind: Option<HingeKind>,
    #[serde(default, skip_serializing_if = "HingeBehaviour::is_backbone")]
    behaviour: HingeBehaviour,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    direction: Option<HingeDirection>,
    #[serde(default, skip_serializing_if = "HingeRelative::is_default")]
    relative: HingeRelative,
    #[serde(rename = "yield", default, skip_serializing_if = "Option::is_none")]
    yield_values: Option<HingeYield>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    points: Vec<[f64; 2]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    negative: Option<Vec<[f64; 2]>>,
    #[serde(default, skip_serializing_if = "BeyondLast::is_default")]
    beyond_last: BeyondLast,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    hysteresis: Option<Hysteresis>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pivot: Option<PivotParams>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    negative_limit: Option<NegativeLimit>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    limits: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    capacity: Option<CapacityValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    over: Option<CapacityOver>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    horizontal: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layout: Option<FiberWallLayout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    thickness: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    vertical: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    strips: Option<FiberCounts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    concrete: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    steel: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    bars_out_of_concrete: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    width: Option<f64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    fibers: Vec<ListedWallFiber>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    actions: Vec<HingeDirection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    length: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    section: Option<FiberFrameSection>,
}

impl Serialize for HingeProperty {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let single = self.effective_kind().is_single();
        let single_backbone = single && self.behaviour == HingeBehaviour::Backbone;
        let raw = RawHingeProperty {
            id: self.id.clone(),
            kind: self.kind,
            behaviour: self.behaviour,
            direction: (single && self.has_direction).then_some(self.direction),
            relative: self.relative,
            yield_values: self.yield_values,
            points: self.points.clone(),
            negative: self.negative.clone(),
            beyond_last: self.beyond_last,
            hysteresis: single_backbone.then_some(self.hysteresis),
            pivot: self.pivot,
            negative_limit: self.negative_limit,
            limits: self.limits.clone(),
            capacity: self.capacity.clone(),
            over: self.over.filter(|o| !o.is_wall()),
            horizontal: self.horizontal,
            layout: self.layout,
            thickness: self.thickness,
            vertical: self.vertical,
            strips: self.strips,
            concrete: self.concrete.clone(),
            steel: self.steel.clone(),
            bars_out_of_concrete: self.bars_out_of_concrete,
            width: self.width,
            fibers: self.fibers.clone(),
            actions: self.actions.clone(),
            length: self.length,
            section: self.section.clone(),
        };
        raw.serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for HingeProperty {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = RawHingeProperty::deserialize(deserializer)?;
        Ok(HingeProperty {
            id: raw.id,
            kind: raw.kind,
            behaviour: raw.behaviour,
            direction: raw.direction.unwrap_or(HingeDirection::M3),
            has_direction: raw.direction.is_some(),
            relative: raw.relative,
            yield_values: raw.yield_values,
            points: raw.points,
            negative: raw.negative,
            beyond_last: raw.beyond_last,
            hysteresis: raw.hysteresis.unwrap_or_else(default_hinge_hysteresis),
            pivot: raw.pivot,
            negative_limit: raw.negative_limit,
            limits: raw.limits,
            capacity: raw.capacity,
            over: raw.over,
            horizontal: raw.horizontal,
            layout: raw.layout,
            thickness: raw.thickness,
            vertical: raw.vertical,
            strips: raw.strips,
            concrete: raw.concrete,
            steel: raw.steel,
            bars_out_of_concrete: raw.bars_out_of_concrete,
            width: raw.width,
            fibers: raw.fibers,
            actions: raw.actions,
            length: raw.length,
            section: raw.section,
        })
    }
}

/// A hinge rule (`hinge_rules`): same types as `hinge_properties`, with inputs either typed
/// or taken from a named source (`{"from": "section"}`, `"rebar"`, `"design"`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HingeRule {
    pub id: Id,
    #[serde(rename = "type")]
    pub kind: HingeKind,
    #[serde(default, skip_serializing_if = "HingeBehaviour::is_backbone")]
    pub behaviour: HingeBehaviour,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<HingeDirection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub capacity: Option<CapacityValue>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub over: Option<CapacityOver>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub horizontal: Option<RuleValue<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<FiberWallLayout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thickness: Option<RuleValue<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical: Option<RuleValue<f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strips: Option<FiberCounts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concrete: Option<RuleValue<Id>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steel: Option<RuleValue<Id>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bars_out_of_concrete: Option<bool>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<HingeDirection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub section: Option<FiberFrameSectionRule>,
}

impl HingeRule {
    /// Whether this rule is capacity-only (force-controlled, no effect on analysis).
    pub fn is_capacity(&self) -> bool {
        self.behaviour == HingeBehaviour::Capacity
    }

    /// The actions this rule claims on an object.
    pub fn claimed_actions(&self) -> Vec<HingeDirection> {
        match self.kind {
            HingeKind::Single | HingeKind::MomentRotation | HingeKind::ForceDeformation => {
                self.direction.into_iter().collect()
            }
            HingeKind::FiberWall => vec![HingeDirection::P, HingeDirection::M3],
            HingeKind::FiberFrame => {
                if self.actions.is_empty() {
                    vec![HingeDirection::P, HingeDirection::M2, HingeDirection::M3]
                } else {
                    self.actions.clone()
                }
            }
            HingeKind::PMM => {
                vec![HingeDirection::P, HingeDirection::M2, HingeDirection::M3]
            }
        }
    }
}

fn whole_member_at() -> f64 {
    f64::NAN
}

fn is_whole_member_at(v: &f64) -> bool {
    v.is_nan()
}

fn deserialize_opt_at<'de, D: Deserializer<'de>>(d: D) -> Result<f64, D::Error> {
    Ok(Option::<f64>::deserialize(d)?.unwrap_or(f64::NAN))
}

/// A hinge assigned to a frame along its clear length (`at` in `0..=1`, or omitted/`NaN` for a
/// capacity-only whole-member check).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FrameHinge {
    pub property: Id,
    #[serde(
        default = "whole_member_at",
        deserialize_with = "deserialize_opt_at",
        skip_serializing_if = "is_whole_member_at"
    )]
    pub at: f64,
    #[serde(rename = "yield", default, skip_serializing_if = "Option::is_none")]
    pub yield_values: Option<HingeYield>,
}

impl PartialEq for FrameHinge {
    fn eq(&self, other: &Self) -> bool {
        let same_at = (self.at.is_nan() && other.at.is_nan()) || self.at == other.at;
        self.property == other.property && same_at && self.yield_values == other.yield_values
    }
}

impl FrameHinge {
    /// Position along the clear length (`Some(at)`), or `None` for a whole-member assignment.
    pub fn at_pos(&self) -> Option<f64> {
        (!self.at.is_nan()).then_some(self.at)
    }
}

/// Why a static case stops when a hinge reaches a point moving outward.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StaticStopKind {
    /// A vertical drop on the backbone (e.g. D at C's deformation).
    VerticalDrop,
    /// Reached the last point E with `beyond_last: "zero"`.
    BeyondLastZero,
}

/// A signed total deformation where a static case stops on an outward move.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct StaticStop {
    pub at: f64,
    pub kind: StaticStopKind,
}

/// A resolved fiber-wall definition (even strips or explicit listed fibers).
#[derive(Debug, Clone, PartialEq)]
pub enum ResolvedFiberWall {
    Even {
        thickness: f64,
        /// True when thickness was explicitly typed rather than taken from the area section.
        typed_thickness: bool,
        vertical: f64,
        strips: FiberCounts,
        concrete: Id,
        steel: Id,
        bars_out_of_concrete: bool,
    },
    Listed {
        width: f64,
        fibers: Vec<ListedWallFiber>,
    },
}

/// One provenance entry describing where a generated entry's field value came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GeneratedSource {
    pub field: String,
    pub value: String,
    pub from: String,
}

/// A read-only generated hinge entry worked out on the fly from a rule and the objects using it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct GeneratedHinge {
    /// Shared display name, e.g. `"FW (t 0.2)"`.
    pub name: String,
    /// The rule that generated this entry.
    pub rule: Id,
    pub kind: HingeKind,
    pub behaviour: HingeBehaviour,
    /// Resolved typed definition (suitable for "copy as editable").
    pub definition: HingeProperty,
    /// Provenance of each sourced field (e.g. `"from section W200"`).
    pub sources: Vec<GeneratedSource>,
    /// Objects (area or frame ids) sharing this generated entry.
    pub objects: Vec<Id>,
}

/// Per-object fiber layout for the read-only "as applied to this object" panel.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppliedWallFiber {
    pub x: f64,
    pub area: f64,
    pub material: Id,
    pub steel: bool,
}

/// Per-object applied summary for a wall fiber hinge.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct AppliedFiberWall {
    pub area: Id,
    pub property: Id,
    pub generated_name: Option<String>,
    pub width: f64,
    pub thickness: f64,
    pub sources: Vec<GeneratedSource>,
    pub fibers: Vec<AppliedWallFiber>,
}

/// Lookup result for an id in the hinge library (definitions and rules together).
#[derive(Debug, Clone, Copy)]
pub enum HingeEntry<'a> {
    Property(&'a HingeProperty),
    Rule(&'a HingeRule),
}

impl<'a> HingeEntry<'a> {
    pub fn id(&self) -> &'a Id {
        match self {
            HingeEntry::Property(p) => &p.id,
            HingeEntry::Rule(r) => &r.id,
        }
    }

    pub fn kind(&self) -> HingeKind {
        match self {
            HingeEntry::Property(p) => p.effective_kind(),
            HingeEntry::Rule(r) => r.kind,
        }
    }

    pub fn behaviour(&self) -> HingeBehaviour {
        match self {
            HingeEntry::Property(p) => p.behaviour,
            HingeEntry::Rule(r) => r.behaviour,
        }
    }

    pub fn is_capacity(&self) -> bool {
        self.behaviour() == HingeBehaviour::Capacity
    }

    pub fn claimed_actions(&self) -> Vec<HingeDirection> {
        match self {
            HingeEntry::Property(p) => p.claimed_actions(),
            HingeEntry::Rule(r) => r.claimed_actions(),
        }
    }

    pub fn over(&self) -> CapacityOver {
        match self {
            HingeEntry::Property(p) => p.over.unwrap_or_default(),
            HingeEntry::Rule(r) => r.over.unwrap_or_default(),
        }
    }
}

/// Shortest decimal representation of a finite float that reads back to the same `f64`.
pub fn shortest_f64(v: f64) -> String {
    if v == 0.0 {
        "0".to_string()
    } else {
        format!("{v}")
    }
}

impl HingeProperty {
    /// Effective hinge kind (`Single` when omitted).
    pub fn effective_kind(&self) -> HingeKind {
        self.kind.unwrap_or(HingeKind::Single)
    }

    /// True when this entry is capacity-only (force-controlled, no effect on analysis).
    pub fn is_capacity(&self) -> bool {
        self.behaviour == HingeBehaviour::Capacity
    }

    /// True when this is a deformation-controlled single-DOF hinge.
    pub fn is_single_backbone(&self) -> bool {
        self.effective_kind().is_single() && self.behaviour == HingeBehaviour::Backbone
    }

    /// The actions this entry claims on an object.
    pub fn claimed_actions(&self) -> Vec<HingeDirection> {
        match self.effective_kind() {
            HingeKind::Single | HingeKind::MomentRotation | HingeKind::ForceDeformation => {
                if self.has_direction {
                    vec![self.direction]
                } else {
                    Vec::new()
                }
            }
            HingeKind::FiberWall => vec![HingeDirection::P, HingeDirection::M3],
            HingeKind::FiberFrame => {
                if self.actions.is_empty() {
                    vec![HingeDirection::P, HingeDirection::M2, HingeDirection::M3]
                } else {
                    self.actions.clone()
                }
            }
            HingeKind::PMM => {
                vec![HingeDirection::P, HingeDirection::M2, HingeDirection::M3]
            }
        }
    }

    /// Effective yield moment/force (assignment overrides property default).
    pub fn effective_yield_moment(&self, assign: Option<HingeYield>) -> Option<f64> {
        assign
            .and_then(|y| y.moment)
            .or_else(|| self.yield_values.and_then(|y| y.moment))
    }

    /// Effective yield rotation/deformation (assignment overrides property default).
    pub fn effective_yield_rotation(&self, assign: Option<HingeYield>) -> Option<f64> {
        assign
            .and_then(|y| y.rotation)
            .or_else(|| self.yield_values.and_then(|y| y.rotation))
    }

    /// Builds the total-deformation backbone points `(d, F)` through `(0, 0)` (negative side,
    /// origin, positive side), scaled by the effective yield values: B sits at `(e * F_B, F_B)`
    /// (any entered B deformation is ignored), C, D and E sit at their entered total deformations,
    /// any vertical drop (D at C's deformation) is widened over `1e-3` of C's deformation, and
    /// `beyond_last == BeyondLast::Zero` drops to zero past E, together with the signed total
    /// deformations where a static case must stop on an outward move.
    pub fn resolved_backbone(
        &self,
        assign_yield: Option<HingeYield>,
        flexibility: f64,
    ) -> Result<(Vec<[f64; 2]>, Vec<StaticStop>), String> {
        self.resolved_backbone_with_limit(assign_yield, flexibility, None)
    }

    /// Same as [`Self::resolved_backbone`], with an optional negative-slope magnitude cap
    /// `k_neg_max` (`> 0`): any falling segment steeper than `-k_neg_max` (including a vertical
    /// drop) shifts its lower vertex right to `R_i + (M_i - M_{i+1}) / k_neg_max`, collapsing any
    /// overtaken plateau (`D -> E` when `R_D' >= R_E`), and `beyond_last == BeyondLast::Zero`
    /// descends at `-k_neg_max` to `R_0 = R_E + M_E / k_neg_max` with the static stop at `R_0`.
    pub fn resolved_backbone_with_limit(
        &self,
        assign_yield: Option<HingeYield>,
        flexibility: f64,
        k_neg_max: Option<f64>,
    ) -> Result<(Vec<[f64; 2]>, Vec<StaticStop>), String> {
        if !(flexibility > 0.0 && flexibility.is_finite()) {
            return Err("hinge flexibility must be a positive number".into());
        }
        if let Some(k) = k_neg_max {
            if !(k > 0.0 && k.is_finite()) {
                return Err("hinge negative stiffness limit must be a positive number".into());
            }
        }
        let f_scale = if self.relative.moment {
            self.effective_yield_moment(assign_yield).ok_or_else(|| {
                format!(
                    "hinge property {} has relative moment without a yield moment",
                    self.id
                )
            })?
        } else {
            1.0
        };
        let d_scale = if self.relative.rotation {
            self.effective_yield_rotation(assign_yield).ok_or_else(|| {
                format!(
                    "hinge property {} has relative rotation without a yield rotation",
                    self.id
                )
            })?
        } else {
            1.0
        };

        let resolve_side =
            |raw: &[[f64; 2]], sign: f64| -> Result<(Vec<[f64; 2]>, Vec<StaticStop>), String> {
                if raw.len() < 2 {
                    return Err(format!(
                        "hinge property {} needs at least two points",
                        self.id
                    ));
                }
                let negate = sign < 0.0 && raw[0][1] < 0.0;
                let mags: Vec<[f64; 2]> = if negate {
                    raw.iter().map(|p| [-p[0], -p[1]]).collect()
                } else {
                    raw.to_vec()
                };
                let mut side = Vec::with_capacity(mags.len() + 1);
                let mut stops = Vec::new();
                // Point B sits at (e * F_B, F_B); any entered B deformation is ignored.
                let f0 = mags[0][1] * f_scale;
                let d0 = flexibility * f0;
                side.push([d0, f0]);
                let mut prev_d = d0;
                let mut prev_f = f0;
                if let Some(k_max) = k_neg_max {
                    for p in mags.iter().skip(1) {
                        let pd = p[0] * d_scale;
                        let pf = p[1] * f_scale;
                        if pf < prev_f {
                            let min_dx = (prev_f - pf) / k_max;
                            let target_d = if pd - prev_d < min_dx {
                                prev_d + min_dx
                            } else {
                                pd
                            };
                            side.push([target_d, pf]);
                            prev_d = target_d;
                            prev_f = pf;
                        } else if pd <= prev_d {
                            // A preceding capped drop shifted past this vertex (e.g. R_D' >= R_E):
                            // collapse a flat plateau onto prev_d so E -> 0 continues at -k_max.
                            if pf > prev_f {
                                let target_d = prev_d + 1e-3 * prev_d.max(1e-12);
                                side.push([target_d, pf]);
                                prev_d = target_d;
                                prev_f = pf;
                            }
                        } else {
                            side.push([pd, pf]);
                            prev_d = pd;
                            prev_f = pf;
                        }
                    }
                    if self.beyond_last == BeyondLast::Zero {
                        if prev_f > 0.0 {
                            let d_zero = prev_d + prev_f / k_max;
                            side.push([d_zero, 0.0]);
                            stops.push(StaticStop {
                                at: sign * d_zero,
                                kind: StaticStopKind::BeyondLastZero,
                            });
                        } else {
                            stops.push(StaticStop {
                                at: sign * prev_d,
                                kind: StaticStopKind::BeyondLastZero,
                            });
                        }
                    }
                } else {
                    for p in mags.iter().skip(1) {
                        let pd = p[0] * d_scale;
                        let pf = p[1] * f_scale;
                        if pd == prev_d {
                            stops.push(StaticStop {
                                at: sign * prev_d,
                                kind: StaticStopKind::VerticalDrop,
                            });
                            let d_drop = prev_d + 1e-3 * prev_d;
                            side.push([d_drop, pf]);
                            prev_d = d_drop;
                            prev_f = pf;
                        } else {
                            side.push([pd, pf]);
                            prev_d = pd;
                            prev_f = pf;
                        }
                    }
                    if self.beyond_last == BeyondLast::Zero {
                        stops.push(StaticStop {
                            at: sign * prev_d,
                            kind: StaticStopKind::BeyondLastZero,
                        });
                        if prev_f > 0.0 {
                            let d_zero = prev_d + 1e-3 * prev_d.max(1e-12);
                            side.push([d_zero, 0.0]);
                        }
                    }
                }
                let signed = side
                    .into_iter()
                    .map(|p| [sign * p[0], sign * p[1]])
                    .collect();
                Ok((signed, stops))
            };

        let (pos, pos_stops) = resolve_side(&self.points, 1.0)?;
        let neg_raw = self.negative.as_deref().unwrap_or(&self.points);
        let (mut neg, neg_stops) = resolve_side(neg_raw, -1.0)?;
        neg.reverse();

        let mut total = Vec::with_capacity(neg.len() + 1 + pos.len());
        total.extend(neg);
        total.push([0.0, 0.0]);
        total.extend(pos);
        let mut stops = neg_stops;
        stops.extend(pos_stops);
        Ok((total, stops))
    }
}

impl Model {
    /// Looks up a hinge library entry by id across `hinge_properties` and `hinge_rules`.
    pub fn hinge_entry(&self, id: &Id) -> Option<HingeEntry<'_>> {
        if let Some(p) = self.hinge_properties.iter().find(|p| &p.id == id) {
            return Some(HingeEntry::Property(p));
        }
        if let Some(r) = self.hinge_rules.iter().find(|r| &r.id == id) {
            return Some(HingeEntry::Rule(r));
        }
        None
    }

    /// Looks up a hinge rule by id.
    pub fn hinge_rule(&self, id: &Id) -> Option<&HingeRule> {
        self.hinge_rules.iter().find(|r| &r.id == id)
    }

    /// Effective hinge assignments on a wall area: `area.hinges` if non-empty, else `section.hinges`.
    pub fn effective_area_hinges<'a>(
        &'a self,
        area: &'a Area,
        section: &'a AreaSection,
    ) -> &'a [AreaHinge] {
        if !area.hinges.is_empty() {
            &area.hinges
        } else {
            &section.hinges
        }
    }

    /// Whether an area carries a deformation-controlled fiber-wall hinge (either legacy
    /// `wall_reinforcement` or a library `fiber-wall` backbone assignment).
    pub fn area_has_fiber_wall(&self, area: &Area, section: &AreaSection) -> bool {
        if area.reinforced(section) {
            return true;
        }
        self.effective_area_hinges(area, section).iter().any(|h| {
            self.hinge_entry(&h.property)
                .is_some_and(|e| e.kind() == HingeKind::FiberWall && !e.is_capacity())
        })
    }

    /// Whether any frame or area carries a backbone hinge (changes analysis / has memory laws).
    pub fn has_backbone_hinges(&self) -> bool {
        if self.frames.iter().any(|f| {
            f.hinges.iter().any(|h| {
                self.hinge_entry(&h.property)
                    .is_none_or(|e| !e.is_capacity())
            })
        }) {
            return true;
        }
        self.areas.iter().any(|a| {
            self.area_section(&a.section)
                .is_some_and(|s| self.area_has_fiber_wall(a, s))
        })
    }

    /// Resolves a `fiber-wall` entry (definition or rule) for a given area section.
    pub fn resolve_fiber_wall_entry(
        &self,
        entry: HingeEntry<'_>,
        section: &AreaSection,
    ) -> Result<ResolvedFiberWall, String> {
        match entry {
            HingeEntry::Property(p) => {
                if p.layout.unwrap_or_default() == FiberWallLayout::Listed {
                    let width = p.width.ok_or_else(|| "give the wall width".to_string())?;
                    if !(width > 0.0 && width.is_finite()) {
                        return Err("width must be > 0".into());
                    }
                    if p.fibers.is_empty() {
                        return Err("give at least one fiber".into());
                    }
                    return Ok(ResolvedFiberWall::Listed {
                        width,
                        fibers: p.fibers.clone(),
                    });
                }
                let thickness = p
                    .thickness
                    .ok_or_else(|| "give the wall thickness".to_string())?;
                if !(thickness > 0.0 && thickness.is_finite()) {
                    return Err("thickness must be > 0".into());
                }
                let vertical = p
                    .vertical
                    .ok_or_else(|| "give the vertical steel ratio".to_string())?;
                let concrete = p
                    .concrete
                    .clone()
                    .ok_or_else(|| "give the concrete material".to_string())?;
                let steel = p
                    .steel
                    .clone()
                    .ok_or_else(|| "give the steel material".to_string())?;
                Ok(ResolvedFiberWall::Even {
                    thickness,
                    typed_thickness: true,
                    vertical,
                    strips: p.strips.unwrap_or_default(),
                    concrete,
                    steel,
                    bars_out_of_concrete: p.bars_out_of_concrete.unwrap_or(true),
                })
            }
            HingeEntry::Rule(r) => {
                if r.layout.unwrap_or_default() == FiberWallLayout::Listed {
                    return Err(
                        "fiber-wall listed layout: use hinge_properties, not hinge_rules".into(),
                    );
                }
                let (thickness, typed_thickness) = match &r.thickness {
                    None => (section.thickness, false),
                    Some(RuleValue::Typed(t)) => {
                        if !(*t > 0.0 && t.is_finite()) {
                            return Err("thickness must be > 0".into());
                        }
                        (*t, true)
                    }
                    Some(RuleValue::From(src)) => match src.from.as_str() {
                        "section" => (section.thickness, false),
                        "rebar" | "design" => {
                            return Err(format!("from {}: not built yet", src.from))
                        }
                        other => return Err(format!("unknown source \"{other}\"")),
                    },
                };
                let vertical = match &r.vertical {
                    None => return Err("give the vertical steel ratio".into()),
                    Some(RuleValue::Typed(v)) => *v,
                    Some(RuleValue::From(src)) => match src.from.as_str() {
                        "rebar" | "design" => {
                            return Err(format!("from {}: not built yet", src.from))
                        }
                        "section" => return Err("vertical cannot come from section".into()),
                        other => return Err(format!("unknown source \"{other}\"")),
                    },
                };
                let concrete = match &r.concrete {
                    None => return Err("give the concrete material".into()),
                    Some(RuleValue::Typed(id)) => id.clone(),
                    Some(RuleValue::From(src)) => match src.from.as_str() {
                        "section" => section.material.clone(),
                        "rebar" | "design" => {
                            return Err(format!("from {}: not built yet", src.from))
                        }
                        other => return Err(format!("unknown source \"{other}\"")),
                    },
                };
                let steel = match &r.steel {
                    None => return Err("give the steel material".into()),
                    Some(RuleValue::Typed(id)) => id.clone(),
                    Some(RuleValue::From(src)) => match src.from.as_str() {
                        "rebar" | "design" => {
                            return Err(format!("from {}: not built yet", src.from))
                        }
                        "section" => return Err("steel cannot come from section".into()),
                        other => return Err(format!("unknown source \"{other}\"")),
                    },
                };
                Ok(ResolvedFiberWall::Even {
                    thickness,
                    typed_thickness,
                    vertical,
                    strips: r.strips.unwrap_or_default(),
                    concrete,
                    steel,
                    bars_out_of_concrete: r.bars_out_of_concrete.unwrap_or(true),
                })
            }
        }
    }

    /// Computes on-the-fly generated hinge entries for all rules used in the model.
    /// Objects whose sourced values are equal share one generated entry named e.g. `"FW (t 0.2)"`.
    pub fn generated_hinges(&self) -> Vec<GeneratedHinge> {
        // Key: (rule_index, sourced_key) -> index in `out`.
        let mut out: Vec<GeneratedHinge> = Vec::new();
        let mut by_key: HashMap<(usize, String), usize> = HashMap::new();

        for area in &self.areas {
            let Some(section) = self.area_section(&area.section) else {
                continue;
            };
            for h in self.effective_area_hinges(area, section) {
                let Some(rule_idx) = self.hinge_rules.iter().position(|r| r.id == h.property)
                else {
                    continue;
                };
                let rule = &self.hinge_rules[rule_idx];
                if rule.kind != HingeKind::FiberWall || rule.is_capacity() {
                    continue;
                }
                let Ok(ResolvedFiberWall::Even {
                    thickness,
                    vertical,
                    strips,
                    concrete,
                    steel,
                    bars_out_of_concrete,
                    ..
                }) = self.resolve_fiber_wall_entry(HingeEntry::Rule(rule), section)
                else {
                    continue;
                };
                let mut parts: Vec<String> = Vec::new();
                let mut sources: Vec<GeneratedSource> = Vec::new();
                if matches!(
                    rule.thickness,
                    None | Some(RuleValue::From(RuleSource { .. }))
                ) {
                    let val = shortest_f64(thickness);
                    parts.push(format!("t {val}"));
                    sources.push(GeneratedSource {
                        field: "thickness".into(),
                        value: val,
                        from: format!("section {}", section.id),
                    });
                }
                if matches!(rule.concrete, Some(RuleValue::From(_))) {
                    parts.push(format!("c {concrete}"));
                    sources.push(GeneratedSource {
                        field: "concrete".into(),
                        value: concrete.0.clone(),
                        from: format!("section {}", section.id),
                    });
                }
                let suffix = if parts.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", parts.join(", "))
                };
                let name = format!("{}{suffix}", rule.id);
                let key = (rule_idx, name.clone());
                if let Some(&idx) = by_key.get(&key) {
                    if !out[idx].objects.contains(&area.id) {
                        out[idx].objects.push(area.id.clone());
                    }
                } else {
                    let def = HingeProperty {
                        id: Id(name.clone()),
                        kind: Some(HingeKind::FiberWall),
                        behaviour: rule.behaviour,
                        has_direction: false,
                        layout: Some(rule.layout.unwrap_or_default()),
                        thickness: Some(thickness),
                        vertical: Some(vertical),
                        strips: Some(strips),
                        concrete: Some(concrete),
                        steel: Some(steel),
                        bars_out_of_concrete: Some(bars_out_of_concrete),
                        ..HingeProperty::default()
                    };
                    let idx = out.len();
                    out.push(GeneratedHinge {
                        name,
                        rule: rule.id.clone(),
                        kind: rule.kind,
                        behaviour: rule.behaviour,
                        definition: def,
                        sources,
                        objects: vec![area.id.clone()],
                    });
                    by_key.insert(key, idx);
                }
            }
        }
        out
    }

    /// Returns the per-object applied fiber-wall layout for the read-only properties panel.
    pub fn applied_wall_hinge(
        &self,
        area_id: &Id,
        property_id: &Id,
    ) -> Result<AppliedFiberWall, String> {
        let area = self
            .area(area_id)
            .ok_or_else(|| format!("unknown area {area_id}"))?;
        let section = self
            .area_section(&area.section)
            .ok_or_else(|| format!("area {area_id}: unknown area section {}", area.section))?;
        let entry = self
            .hinge_entry(property_id)
            .ok_or_else(|| format!("unknown hinge {property_id}"))?;
        let resolved = self.resolve_fiber_wall_entry(entry, section)?;
        let fsec = self.fiber_section_from_resolved(&resolved)?;
        let pts: Vec<[f64; 3]> = area
            .nodes
            .iter()
            .map(|id| {
                self.node(id)
                    .map(crate::model::coords)
                    .ok_or_else(|| format!("area {area_id}: unknown node {id}"))
            })
            .collect::<Result<_, _>>()?;
        if pts.len() != 4 {
            return Err(format!("area {area_id}: fiber wall needs 4 corners"));
        }
        let axis = crate::axes::area_axes(&pts, 0.0)[0];
        let centre = crate::axes::scale(crate::axes::add(pts[0], pts[2]), 0.5);
        let width = crate::axes::dot(crate::axes::sub(pts[0], centre), axis).abs() * 2.0;
        let eff_thickness = match &resolved {
            ResolvedFiberWall::Even { thickness, .. } => *thickness,
            ResolvedFiberWall::Listed { width: w, .. } => fsec
                .concrete_area()
                .map(|a| a / *w)
                .unwrap_or(section.thickness),
        };
        let fibers = fsec
            .fibers(width, eff_thickness)
            .map(|f| AppliedWallFiber {
                x: f.x,
                area: f.area,
                material: f.material.id.clone(),
                steel: f.steel,
            })
            .collect();
        let (generated_name, sources) = match (entry, &resolved) {
            (HingeEntry::Property(_), _) => (None, Vec::new()),
            (
                HingeEntry::Rule(rule),
                ResolvedFiberWall::Even {
                    thickness,
                    concrete,
                    ..
                },
            ) => {
                let mut parts = Vec::new();
                let mut srcs = Vec::new();
                if matches!(rule.thickness, None | Some(RuleValue::From(_))) {
                    let val = shortest_f64(*thickness);
                    parts.push(format!("t {val}"));
                    srcs.push(GeneratedSource {
                        field: "thickness".into(),
                        value: val,
                        from: format!("section {}", section.id),
                    });
                }
                if matches!(rule.concrete, Some(RuleValue::From(_))) {
                    parts.push(format!("c {concrete}"));
                    srcs.push(GeneratedSource {
                        field: "concrete".into(),
                        value: concrete.0.clone(),
                        from: format!("section {}", section.id),
                    });
                }
                let gname = if parts.is_empty() {
                    rule.id.0.clone()
                } else {
                    format!("{} ({})", rule.id, parts.join(", "))
                };
                (Some(gname), srcs)
            }
            (HingeEntry::Rule(_), ResolvedFiberWall::Listed { .. }) => (None, Vec::new()),
        };
        Ok(AppliedFiberWall {
            area: area_id.clone(),
            property: property_id.clone(),
            generated_name,
            width,
            thickness: eff_thickness,
            sources,
            fibers,
        })
    }

    /// Run notes for fiber-wall thicknesses that differ from their shell section thickness
    /// by more than 1%: typed thickness on even layouts, or concrete fiber area / width
    /// on listed layouts.
    pub fn wall_thickness_mismatch_notes(&self) -> Vec<String> {
        let mut mismatched: Vec<String> = Vec::new();
        for area in &self.areas {
            let Some(section) = self.area_section(&area.section) else {
                continue;
            };
            if !(section.thickness > 0.0 && section.thickness.is_finite()) {
                continue;
            }
            for h in self.effective_area_hinges(area, section) {
                let Some(entry) = self.hinge_entry(&h.property) else {
                    continue;
                };
                if entry.kind() != HingeKind::FiberWall || entry.is_capacity() {
                    continue;
                }
                let Ok(resolved) = self.resolve_fiber_wall_entry(entry, section) else {
                    continue;
                };
                let fiber_t = match &resolved {
                    ResolvedFiberWall::Even {
                        thickness,
                        typed_thickness,
                        ..
                    } => typed_thickness.then_some(*thickness),
                    ResolvedFiberWall::Listed { width, .. } => self
                        .fiber_section_from_resolved(&resolved)
                        .ok()
                        .and_then(|fs| fs.concrete_area())
                        .map(|a| a / *width),
                };
                if let Some(ft) = fiber_t {
                    if (ft - section.thickness).abs() / section.thickness > 0.01 {
                        mismatched.push(format!(
                            "{} (fiber {} vs shell {})",
                            area.id,
                            shortest_f64(ft),
                            shortest_f64(section.thickness)
                        ));
                    }
                }
            }
        }
        if mismatched.is_empty() {
            Vec::new()
        } else {
            vec![format!(
                "Fiber wall thickness differs from shell thickness by more than 1% on {} wall(s): {}",
                mismatched.len(),
                mismatched.join(", ")
            )]
        }
    }

    /// Migrates format-5 `wall_reinforcement` and `"moment-rotation"` entries into the hinge
    /// library form in place. Does not modify models already in library form.
    pub fn migrate_hinges(&mut self) {
        // 1. moment-rotation -> single
        for p in &mut self.hinge_properties {
            if p.kind == Some(HingeKind::MomentRotation) {
                p.kind = Some(HingeKind::Single);
            }
        }

        // Collect existing ids to avoid collisions when naming migrated rules.
        let mut used_ids: std::collections::HashSet<String> = self
            .hinge_properties
            .iter()
            .map(|p| p.id.0.clone())
            .chain(self.hinge_rules.iter().map(|r| r.id.0.clone()))
            .collect();

        let make_rule = |id: Id, wr: &WallReinforcement| -> HingeRule {
            let f = wr.fibers.unwrap_or_default();
            HingeRule {
                id,
                kind: HingeKind::FiberWall,
                behaviour: HingeBehaviour::Backbone,
                direction: None,
                capacity: None,
                over: None,
                horizontal: None,
                layout: Some(FiberWallLayout::Even),
                thickness: Some(RuleValue::From(RuleSource {
                    from: "section".into(),
                })),
                vertical: wr.vertical.map(RuleValue::Typed),
                strips: Some(FiberCounts {
                    concrete: Some(f.concrete.unwrap_or(7)),
                    steel: Some(f.steel.unwrap_or(6)),
                }),
                concrete: wr.concrete.clone().map(RuleValue::Typed),
                steel: wr.steel.clone().map(RuleValue::Typed),
                bars_out_of_concrete: Some(wr.bars_out_of_concrete.unwrap_or(true)),
                actions: Vec::new(),
                length: None,
                section: None,
            }
        };

        // Keep original section wall_reinforcement for merging area overrides.
        let sec_wr: HashMap<Id, Option<WallReinforcement>> = self
            .area_sections
            .iter()
            .map(|s| (s.id.clone(), s.wall_reinforcement.clone()))
            .collect();

        // 2. area_sections[].wall_reinforcement -> rule `<section>/fibers` + area_sections[].hinges
        let mut section_rule_id: HashMap<Id, (Id, WallReinforcement)> = HashMap::new();
        for s in &mut self.area_sections {
            if let Some(wr) = s.wall_reinforcement.take() {
                let mut candidate = format!("{}/fibers", s.id);
                let mut suffix = 2usize;
                while !used_ids.insert(candidate.clone()) {
                    candidate = format!("{}/fibers-{suffix}", s.id);
                    suffix += 1;
                }
                let rule_id = Id(candidate);
                self.hinge_rules.push(make_rule(rule_id.clone(), &wr));
                s.hinges.push(AreaHinge {
                    property: rule_id.clone(),
                    at: None,
                });
                section_rule_id.insert(s.id.clone(), (rule_id, wr));
            }
        }

        // 3. areas[].wall_reinforcement -> merged rule `<section>/fibers-2`, shared across identical merges.
        let mut merged_rules: Vec<(Id, WallReinforcement, Id)> = Vec::new();
        let mut next_suffix: HashMap<Id, usize> = HashMap::new();
        for a in &mut self.areas {
            let Some(awr) = a.wall_reinforcement.take() else {
                continue;
            };
            let empty = WallReinforcement::default();
            let swr = sec_wr
                .get(&a.section)
                .and_then(|o| o.as_ref())
                .unwrap_or(&empty);
            let f_a = awr.fibers.unwrap_or_default();
            let f_s = swr.fibers.unwrap_or_default();
            let merged = WallReinforcement {
                vertical: awr.vertical.or(swr.vertical),
                concrete: awr.concrete.or_else(|| swr.concrete.clone()),
                steel: awr.steel.or_else(|| swr.steel.clone()),
                fibers: Some(FiberCounts {
                    concrete: Some(f_a.concrete.or(f_s.concrete).unwrap_or(7)),
                    steel: Some(f_a.steel.or(f_s.steel).unwrap_or(6)),
                }),
                bars_out_of_concrete: Some(
                    awr.bars_out_of_concrete
                        .or(swr.bars_out_of_concrete)
                        .unwrap_or(true),
                ),
            };
            // Check if identical to section's own rule or an already-created merged rule for this section.
            let rule_id = if let Some((sid, s_orig)) = section_rule_id.get(&a.section) {
                let s_norm = WallReinforcement {
                    vertical: s_orig.vertical,
                    concrete: s_orig.concrete.clone(),
                    steel: s_orig.steel.clone(),
                    fibers: Some(FiberCounts {
                        concrete: Some(s_orig.fibers.and_then(|f| f.concrete).unwrap_or(7)),
                        steel: Some(s_orig.fibers.and_then(|f| f.steel).unwrap_or(6)),
                    }),
                    bars_out_of_concrete: Some(s_orig.bars_out_of_concrete.unwrap_or(true)),
                };
                if s_norm == merged {
                    Some(sid.clone())
                } else {
                    None
                }
            } else {
                None
            };
            let rule_id = rule_id.or_else(|| {
                merged_rules
                    .iter()
                    .find(|(sec, m, _)| sec == &a.section && m == &merged)
                    .map(|(_, _, id)| id.clone())
            });
            let rule_id = match rule_id {
                Some(id) => id,
                None => {
                    let count = next_suffix.entry(a.section.clone()).or_insert_with(|| {
                        if section_rule_id.contains_key(&a.section) {
                            2
                        } else {
                            1
                        }
                    });
                    let mut candidate = if *count == 1 {
                        format!("{}/fibers", a.section)
                    } else {
                        format!("{}/fibers-{}", a.section, *count)
                    };
                    while !used_ids.insert(candidate.clone()) {
                        *count += 1;
                        candidate = format!("{}/fibers-{}", a.section, *count);
                    }
                    *count += 1;
                    let id = Id(candidate);
                    self.hinge_rules.push(make_rule(id.clone(), &merged));
                    merged_rules.push((a.section.clone(), merged, id.clone()));
                    id
                }
            };
            a.hinges.push(AreaHinge {
                property: rule_id,
                at: None,
            });
        }
    }

    /// Returns a copy of this model in the canonical library form.
    pub fn to_library_form(&self) -> Model {
        let mut m = self.clone();
        m.migrate_hinges();
        m
    }

    /// Removes capacity-only hinge library entries and assignments in place so they do not enter
    /// analysis or fingerprints.
    pub fn strip_capacity_hinges(&mut self) {
        let cap_ids: std::collections::HashSet<Id> = self
            .hinge_properties
            .iter()
            .filter(|p| p.is_capacity())
            .map(|p| p.id.clone())
            .chain(
                self.hinge_rules
                    .iter()
                    .filter(|r| r.is_capacity())
                    .map(|r| r.id.clone()),
            )
            .collect();
        if cap_ids.is_empty() {
            return;
        }
        self.hinge_properties.retain(|p| !p.is_capacity());
        self.hinge_rules.retain(|r| !r.is_capacity());
        for f in &mut self.frames {
            f.hinges.retain(|h| !cap_ids.contains(&h.property));
        }
        for a in &mut self.areas {
            a.hinges.retain(|h| !cap_ids.contains(&h.property));
        }
        for s in &mut self.area_sections {
            s.hinges.retain(|h| !cap_ids.contains(&h.property));
        }
    }

    /// Returns a copy of this model with all capacity-only hinge entries and assignments removed.
    pub fn without_capacity_hinges(&self) -> Model {
        let mut m = self.clone();
        m.strip_capacity_hinges();
        m
    }

    /// Resolves a `fiber-frame` definition or rule for a given frame object (H1).
    pub fn resolve_fiber_frame_entry(
        &self,
        entry: HingeEntry<'_>,
        frame: Option<&crate::model::Frame>,
    ) -> Result<ResolvedFiberFrame, String> {
        if entry.kind() != HingeKind::FiberFrame {
            return Err(format!("hinge {} is not a fiber-frame entry", entry.id()));
        }
        if entry.is_capacity() {
            return Err("fiber-frame capacity: not built yet".into());
        }
        let (length, raw_actions) = match entry {
            HingeEntry::Property(p) => (p.length, p.actions.as_slice()),
            HingeEntry::Rule(r) => (r.length, r.actions.as_slice()),
        };
        let length = length.ok_or_else(|| "give the fiber-frame hinge length".to_string())?;
        if !(length > 0.0 && length.is_finite()) {
            return Err("fiber-frame length must be > 0".into());
        }
        let actions = if raw_actions.is_empty() {
            vec![HingeDirection::P, HingeDirection::M2, HingeDirection::M3]
        } else {
            let mut seen = Vec::new();
            for &a in raw_actions {
                if !matches!(
                    a,
                    HingeDirection::P | HingeDirection::M2 | HingeDirection::M3
                ) {
                    return Err(format!(
                        "fiber-frame action {} is not supported (use P, M2, M3)",
                        a.name()
                    ));
                }
                if seen.contains(&a) {
                    return Err(format!(
                        "fiber-frame lists action {} more than once",
                        a.name()
                    ));
                }
                seen.push(a);
            }
            if !seen.contains(&HingeDirection::P)
                || (!seen.contains(&HingeDirection::M2) && !seen.contains(&HingeDirection::M3))
            {
                return Err(
                    "fiber-frame actions must include P and at least one of M2 or M3".into(),
                );
            }
            seen
        };

        let fibers = match entry {
            HingeEntry::Property(p) => {
                let sec = p
                    .section
                    .as_ref()
                    .ok_or_else(|| "give the fiber-frame section".to_string())?;
                match (&sec.rectangle, sec.fibers.is_empty()) {
                    (Some(rect), true) => self.build_rect_frame_fibers(rect)?,
                    (None, false) => self.resolve_listed_frame_fibers(&sec.fibers)?,
                    (Some(_), false) => {
                        return Err(
                            "fiber-frame section cannot carry both rectangle and fibers".into()
                        );
                    }
                    (None, true) => {
                        return Err("fiber-frame section needs either rectangle or fibers".into());
                    }
                }
            }
            HingeEntry::Rule(r) => {
                let sec = r
                    .section
                    .as_ref()
                    .ok_or_else(|| "give the fiber-frame section".to_string())?;
                match (&sec.rectangle, sec.fibers.is_empty()) {
                    (Some(rr), true) => {
                        let frame = frame.ok_or_else(|| {
                            "fiber-frame rule requires a frame to resolve section dimensions"
                                .to_string()
                        })?;
                        let fsec = self.section(&frame.section).ok_or_else(|| {
                            format!("frame {}: unknown section {}", frame.id, frame.section)
                        })?;
                        let resolve_dim = |val: Option<&RuleValue<f64>>,
                                           from_sec: Option<f64>,
                                           label: &str|
                         -> Result<f64, String> {
                            match val {
                                None => from_sec.ok_or_else(|| {
                                    format!(
                                        "section {} has no {} for fiber-frame rule",
                                        fsec.id, label
                                    )
                                }),
                                Some(RuleValue::Typed(v)) => Ok(*v),
                                Some(RuleValue::From(src)) => match src.from.as_str() {
                                    "section" => from_sec.ok_or_else(|| {
                                        format!(
                                            "section {} has no {} for fiber-frame rule",
                                            fsec.id, label
                                        )
                                    }),
                                    "rebar" | "design" => {
                                        Err(format!("from {}: not built yet", src.from))
                                    }
                                    other => Err(format!("unknown source \"{other}\"")),
                                },
                            }
                        };
                        let b = resolve_dim(rr.b.as_ref(), fsec.width, "width")?;
                        let h = resolve_dim(rr.h.as_ref(), fsec.depth, "depth")?;
                        let concrete = match &rr.concrete {
                            None => frame.material.clone(),
                            Some(RuleValue::Typed(id)) => id.clone(),
                            Some(RuleValue::From(src)) => match src.from.as_str() {
                                "section" => frame.material.clone(),
                                "rebar" | "design" => {
                                    return Err(format!("from {}: not built yet", src.from));
                                }
                                other => return Err(format!("unknown source \"{other}\"")),
                            },
                        };
                        let steel = match &rr.steel {
                            None => return Err("give the steel material".into()),
                            Some(RuleValue::Typed(id)) => id.clone(),
                            Some(RuleValue::From(src)) => match src.from.as_str() {
                                "rebar" | "design" => {
                                    return Err(format!("from {}: not built yet", src.from));
                                }
                                "section" => {
                                    return Err(
                                        "section does not provide a steel material for fiber-frame"
                                            .into(),
                                    );
                                }
                                other => return Err(format!("unknown source \"{other}\"")),
                            },
                        };
                        let cover = rr.cover.ok_or_else(|| "give the rebar cover".to_string())?;
                        let bars = rr.bars.ok_or_else(|| "give the rebar layout".to_string())?;
                        let rect = FiberFrameRect {
                            b,
                            h,
                            concrete,
                            steel,
                            cover,
                            bars,
                            fibers: rr.fibers,
                            bars_out_of_concrete: rr.bars_out_of_concrete,
                        };
                        self.build_rect_frame_fibers(&rect)?
                    }
                    (None, false) => self.resolve_listed_frame_fibers(&sec.fibers)?,
                    (Some(_), false) => {
                        return Err(
                            "fiber-frame section cannot carry both rectangle and fibers".into()
                        );
                    }
                    (None, true) => {
                        return Err("fiber-frame section needs either rectangle or fibers".into());
                    }
                }
            }
        };

        Ok(ResolvedFiberFrame {
            length,
            actions,
            fibers,
        })
    }

    fn resolve_listed_frame_fibers(
        &self,
        listed: &[ListedFrameFiber],
    ) -> Result<Vec<ResolvedFrameFiber>, String> {
        if listed.is_empty() {
            return Err("give at least one fiber".into());
        }
        let mut out = Vec::with_capacity(listed.len());
        for (i, f) in listed.iter().enumerate() {
            if !(f.y.is_finite() && f.z.is_finite()) {
                return Err(format!("fiber {}: coordinates must be finite", i + 1));
            }
            if !(f.area > 0.0 && f.area.is_finite()) {
                return Err(format!("fiber {}: area must be > 0", i + 1));
            }
            let mat = self
                .material(&f.material)
                .ok_or_else(|| format!("fiber {}: unknown material {}", i + 1, f.material))?;
            let nl = mat.nonlinear.as_ref().ok_or_else(|| {
                format!(
                    "fiber {}: material {} needs nonlinear points",
                    i + 1,
                    f.material
                )
            })?;
            let steel = nl.hysteresis != crate::model::MaterialRule::Concrete;
            out.push(ResolvedFrameFiber {
                y: f.y,
                z: f.z,
                area: f.area,
                material: f.material.clone(),
                steel,
            });
        }
        Ok(out)
    }

    fn build_rect_frame_fibers(
        &self,
        rect: &FiberFrameRect,
    ) -> Result<Vec<ResolvedFrameFiber>, String> {
        if !(rect.b > 0.0 && rect.b.is_finite()) {
            return Err("fiber-frame rectangle width b must be > 0".into());
        }
        if !(rect.h > 0.0 && rect.h.is_finite()) {
            return Err("fiber-frame rectangle depth h must be > 0".into());
        }
        if !(rect.cover > 0.0 && rect.cover.is_finite()) {
            return Err("fiber-frame cover must be > 0".into());
        }
        if 2.0 * rect.cover >= rect.b || 2.0 * rect.cover >= rect.h {
            return Err("fiber-frame cover must be less than half of b and h".into());
        }
        if !(rect.bars.area > 0.0 && rect.bars.area.is_finite()) {
            return Err("fiber-frame bar area must be > 0".into());
        }
        let [ny_bars, nz_bars] = rect.bars.count;
        if ny_bars < 2 || nz_bars < 2 {
            return Err("fiber-frame bar counts must each be >= 2".into());
        }
        let c_mat = self
            .material(&rect.concrete)
            .ok_or_else(|| format!("unknown concrete material {}", rect.concrete))?;
        if c_mat.nonlinear.is_none() {
            return Err(format!(
                "concrete material {} needs nonlinear points",
                rect.concrete
            ));
        }
        let s_mat = self
            .material(&rect.steel)
            .ok_or_else(|| format!("unknown steel material {}", rect.steel))?;
        if s_mat.nonlinear.is_none() {
            return Err(format!(
                "steel material {} needs nonlinear points",
                rect.steel
            ));
        }

        // 1. Longitudinal bar fibers at exact perimeter positions:
        //    ny_bars along each z = ±(b/2 - cover) face, plus (nz_bars - 2) interior bars on
        //    each y = ±(h/2 - cover) face.
        let y_bar = 0.5 * rect.h - rect.cover;
        let z_bar = 0.5 * rect.b - rect.cover;
        let mut bars = Vec::with_capacity(2 * ny_bars + 2 * (nz_bars - 2));
        for &z in &[-z_bar, z_bar] {
            for i in 0..ny_bars {
                let t = i as f64 / (ny_bars - 1) as f64;
                let y = -y_bar + t * (2.0 * y_bar);
                bars.push((y, z, rect.bars.area));
            }
        }
        for &y in &[-y_bar, y_bar] {
            for j in 1..(nz_bars - 1) {
                let t = j as f64 / (nz_bars - 1) as f64;
                let z = -z_bar + t * (2.0 * z_bar);
                bars.push((y, z, rect.bars.area));
            }
        }
        let total_steel: f64 = bars.iter().map(|b| b.2).sum();
        let gross = rect.b * rect.h;
        let subtract = rect.bars_out_of_concrete.unwrap_or(true);
        if subtract && total_steel >= gross {
            return Err("fiber-frame total bar area must be less than gross section area".into());
        }

        // 2. Concrete fibers: regular [ny, nz] grid (default [6, 6]) with bar area subtracted.
        let [ny, nz] = rect.fibers.unwrap_or([6, 6]);
        if ny == 0 || nz == 0 {
            return Err("fiber-frame concrete fiber counts must be >= 1".into());
        }
        let dy = rect.h / ny as f64;
        let dz = rect.b / nz as f64;
        let cell_area = dy * dz;
        let mut areas = vec![cell_area; ny * nz];
        if subtract {
            let mut ok = true;
            let mut trial = areas.clone();
            for &(yb, zb, ab) in &bars {
                let iy = (((yb + 0.5 * rect.h) / dy).floor() as isize).clamp(0, ny as isize - 1)
                    as usize;
                let iz = (((zb + 0.5 * rect.b) / dz).floor() as isize).clamp(0, nz as isize - 1)
                    as usize;
                trial[iy * nz + iz] -= ab;
                if trial[iy * nz + iz] <= 0.0 {
                    ok = false;
                    break;
                }
            }
            if ok {
                areas = trial;
            } else {
                let scale = (gross - total_steel) / gross;
                for a in &mut areas {
                    *a *= scale;
                }
            }
        }
        let mut conc: Vec<(f64, f64, f64)> = Vec::with_capacity(ny * nz);
        for iy in 0..ny {
            let y = -0.5 * rect.h + (iy as f64 + 0.5) * dy;
            for iz in 0..nz {
                let z = -0.5 * rect.b + (iz as f64 + 0.5) * dz;
                conc.push((y, z, areas[iy * nz + iz]));
            }
        }

        let mut out = Vec::with_capacity(conc.len() + bars.len());
        for (y, z, area) in conc {
            out.push(ResolvedFrameFiber {
                y,
                z,
                area,
                material: rect.concrete.clone(),
                steel: false,
            });
        }
        for (y, z, area) in bars {
            out.push(ResolvedFrameFiber {
                y,
                z,
                area,
                material: rect.steel.clone(),
                steel: true,
            });
        }
        Ok(out)
    }
}
