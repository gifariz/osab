//! Model file format (JSON). See docs/MODEL_FORMAT.md for the user-facing description.

pub mod acceptance;
pub mod areas;
pub mod cases;
pub mod cracking;
pub mod fibers;
pub use fibers::{Fiber, FiberCounts, FiberSection, WallReinforcement};
pub mod frames;
pub mod hinges;
pub mod history;
pub mod joints;
pub mod labels;
pub mod lateral;
pub mod links;
pub mod loads;
pub mod materials;
pub mod monitors;
pub mod patterns;
pub mod sections;
pub mod spectrum;
pub mod stages;
pub use stages::{
    Built, LoadOn, PartList, Stage, StageAdd, StageApplied, StageChange, StageGroup, StageLoad,
    StageParts,
};
pub mod walls;

pub use acceptance::{
    Acceptance, AcceptanceAt, AcceptanceCheck, AcceptanceQuantity, AcceptanceStatistic, LimitState,
};
pub use areas::{
    AngleLimits, Area, AreaCardinal, AreaInsertion, AreaMesh, AreaMeshWord, AreaPropertyType,
    AreaSection, Deck, DeckType, DrillingStiffness, EdgeConstraint, EdgeTies, FloorMesh,
    InsertionOffsets, MeshSetting, MeshSettings, MeshWord, ShellType, SlabElement, SlabType,
    UserMesh, WallElement, WallPoisson,
};
pub use cases::{
    shown_id, step_id, Accel, CaseControl, CaseStiffness, ComboItem, ComboType, ControlKind,
    Events, GeometricStiffness, Geometry, Iterations, LoadCase, LoadCombination, ModalCase,
    ModalType, NonlinearCase, OnInstability, PDelta, PDeltaMethod, PatternLoad, RitzStart,
    SaveSteps, STEP_MARK,
};
pub use frames::draw_order_reversed;
pub use frames::{
    AutoWord, EndOffsets, Frame, FrameInsertion, FrameKind, OutputStations, Release, Releases,
};
pub use hinges::{
    AppliedFiberWall, AppliedWallFiber, AreaHinge, BeyondLast, CapacityOver, CapacityValue,
    FiberFrameBars, FiberFrameRect, FiberFrameRectRule, FiberFrameSection, FiberFrameSectionRule,
    FiberWallLayout, FrameHinge, GeneratedHinge, GeneratedSource, HingeBehaviour, HingeDirection,
    HingeEntry, HingeKind, HingeProperty, HingeRelative, HingeRule, HingeYield, ListedFrameFiber,
    ListedWallFiber, ResolvedFiberFrame, ResolvedFiberWall, ResolvedFrameFiber, RuleSource,
    RuleValue, StaticStop, StaticStopKind, WallHingeAt,
};
pub use joints::{
    AreaSpringProp, Diaphragm, Fix, FrameMass, JointMass, LineSpringProp, MassLoad, MassSource,
    Node, OneSided, Spring, Story, Support, DOF_NAMES, FORCE_NAMES, ONE_SIDED_AREA,
    ONE_SIDED_JOINT, ONE_SIDED_LINE,
};
pub use labels::{Group, PierLabel, SpandrelLabel};
pub use links::{
    Hysteresis, LawKind, Link, LinkFiber, LinkFiberHinge, LinkKind, LinkLaw, LinkProperty,
    PivotParams, LAW_DIRECTIONS, LINK_DIRECTIONS,
};
pub use loads::{AreaLoad, FrameLoad, LoadDir, NodeLoad, SetLoad, ShellLoadSet};
pub use materials::{
    Material, MaterialPivot, MaterialRule, MaterialType, NonlinearMaterial, Orthotropic,
    StrainLimits,
};
pub use monitors::{
    BaseComponent, JointDof, LinkMeasure, Measure, Monitor, MonitorTerm, PlanDirection,
    StoryDriftMonitor, StrainGauge,
};
pub use patterns::{
    AutoLoad, LoadPattern, Notional, PatternType, WindLoad, WindPoint, WindSemiRigid,
};
pub use sections::{
    AreaModifiers, FrameModifiers, Nonprismatic, NonprismaticPart, NonprismaticSegment, Section,
    Variation,
};

use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;

/// Name of a joint, frame, link, material, section or load case.
/// The file may use a number or a string; both are stored as text.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, PartialOrd, Ord)]
#[serde(transparent)]
pub struct Id(pub String);

impl<'de> Deserialize<'de> for Id {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Text(String),
            Int(i64),
        }
        Ok(match Raw::deserialize(d)? {
            Raw::Text(s) => Id(s),
            Raw::Int(i) => Id(i.to_string()),
        })
    }
}

impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for Id {
    fn from(s: &str) -> Self {
        Id(s.to_string())
    }
}

impl Id {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum Dimension {
    /// Plane frame in the global X-Z plane (Z up). UY, RX and RZ are restrained everywhere.
    #[serde(rename = "2D")]
    TwoD,
    #[default]
    #[serde(rename = "3D")]
    ThreeD,
    /// Plane grid in the X-Y plane (a floor with its beams): UX, UY and RZ are restrained everywhere, so only
    /// UZ, RX and RY are active. Every node needs the same Z.
    #[serde(rename = "grid")]
    Grid,
    /// A 3D model with vertical loads only: UX, UY and RZ are restrained everywhere (UZ, RX, RY active), on any
    /// number of levels. Floors deflect, columns and walls shorten and bend with the floors' rotations; nothing
    /// sways.
    #[serde(rename = "gravity")]
    Gravity,
}

impl Dimension {
    /// The DOFs (0..6 = ux, uy, uz, rx, ry, rz) held at every node.
    pub fn inactive(&self) -> &'static [usize] {
        match self {
            Dimension::TwoD => &[1, 3, 5],
            Dimension::Grid | Dimension::Gravity => &[0, 1, 5],
            Dimension::ThreeD => &[],
        }
    }

    /// UX, UY and RZ held at every joint (a plane grid, or a gravity-only 3D model): no lateral DOFs.
    pub fn no_lateral(&self) -> bool {
        matches!(self, Dimension::Grid | Dimension::Gravity)
    }

    /// Words for messages ("a 2D model", "a plane grid model").
    pub fn name(&self) -> &'static str {
        match self {
            Dimension::TwoD => "a 2D model",
            Dimension::Grid => "a plane grid model",
            Dimension::Gravity => "a gravity-only 3D model",
            Dimension::ThreeD => "a 3D model",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Units {
    pub force: String,
    pub length: String,
}

impl Units {
    /// Metres per unit of the length unit.
    pub fn metres(&self) -> f64 {
        match self.length.as_str() {
            "mm" => 0.001,
            "cm" => 0.01,
            "in" => 0.0254,
            "ft" => 0.3048,
            _ => 1.0,
        }
    }

    /// How far apart two frames may pass and still be joined where they cross, and how far a frame may pass
    /// from an area edge and still be split where it crosses it: 1 mm, whatever the lengths, in the model's
    /// length unit.
    pub fn frame_join(&self) -> f64 {
        1e-3 / self.metres()
    }

    /// Newtons per unit of the force unit (kN when the name is not known).
    pub fn newtons(&self) -> f64 {
        match self.force.as_str() {
            "N" => 1.0,
            "MN" => 1e6,
            "kgf" => 9.80665,
            "tonf" | "tf" => 9806.65,
            "lb" | "lbf" => 4.448_221_615_260_5,
            "kip" => 4_448.221_615_260_5,
            _ => 1000.0,
        }
    }

    /// Standard gravity in the model's length unit per s² (mass = weight / g).
    pub fn gravity(&self) -> f64 {
        9.80665
            / match self.length.as_str() {
                "mm" => 0.001,
                "cm" => 0.01,
                "in" => 0.0254,
                "ft" => 0.3048,
                _ => 1.0,
            }
    }
}

impl Default for Units {
    fn default() -> Self {
        Units {
            force: "kN".into(),
            length: "m".into(),
        }
    }
}

/// The newest model file format this OSAB reads. Files without `version` are older ones (format 1 and
/// before: the old field names still read). A change to the file's layout or meaning raises it, with an
/// upgrade step for the files before (docs/MODEL_FORMAT.md, *File format version*). Format 2 adds the
/// nonlinear fields (gap and hook laws, one-sided springs, nonlinear static cases, `stiffness_from`); a file
/// is written as format 2 only when it uses one of them ([`Model::format_needed`]), so other files stay as
/// they were and an older OSAB refuses exactly the files it would analyse wrongly. Format 3 adds the case set
///, by the same rule.
/// Format 4 changes a meaning: a floor or beam without `cracking` is not considered in cracked load cases
/// (before: considered). A file is written as format 4 when it uses cracking ([`Model::uses_cracking`]); the
/// files before keep their meaning ([`Model::cracking_by_default`]). Format 5 adds 0.4.0-a4's fields (plastic
/// link laws on any direction, a nonlinear case's `events` and `max_steps`; from 0.4.0-a5 also its `tolerance` and
/// `iterations`), by the format-2 rule.
pub const MODEL_FORMAT: u32 = 5;

/// The format of files that use none of the format-2 fields.
pub const FIRST_FORMAT: u32 = 1;

/// The format that brought the nonlinear fields.
pub const NONLINEAR_FORMAT: u32 = 2;

/// The format that brought the case set (`modal_cases`, `mass_sources`, a case's own stiffness).
pub const CASE_SET_FORMAT: u32 = 3;

/// The format from which a floor or beam without `cracking` is not considered in cracked load cases.
pub const CRACKING_FORMAT: u32 = 4;

/// The format that brought laws with memory.
pub const MEMORY_FORMAT: u32 = 5;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Model {
    /// File format version (`MODEL_FORMAT`); missing = an older file.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub dimension: Dimension,
    #[serde(default)]
    pub units: Units,
    pub materials: Vec<Material>,
    pub sections: Vec<Section>,
    pub nodes: Vec<Node>,
    /// Frame objects (frames and trusses). Older files call this list `elements`.
    #[serde(default, alias = "elements")]
    pub frames: Vec<Frame>,
    #[serde(default)]
    pub supports: Vec<Support>,
    /// Load patterns: named sets of loads with a type and a self-weight multiplier. Load cases apply
    /// them times scale factors. Files without patterns keep their loads on the load cases.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub load_patterns: Vec<LoadPattern>,
    /// Shell load sets: named lists of downward pressures by load pattern, assigned to areas
    /// (`areas[].load_set`); a set's pressure for a pattern acts as that pattern's area load.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub shell_load_sets: Vec<ShellLoadSet>,
    #[serde(default)]
    pub load_cases: Vec<LoadCase>,
    /// Load combinations of load cases and other combinations.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub load_combinations: Vec<LoadCombination>,
    /// Joint springs (global axes).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub springs: Vec<Spring>,
    /// Line spring properties (stiffness per unit length), assigned to frames by `line_spring`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub line_spring_props: Vec<LineSpringProp>,
    /// Area spring properties (stiffness per unit area), assigned to areas by `area_spring`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub area_spring_props: Vec<AreaSpringProp>,
    /// Links between two joints: rigid, or linear with a link property.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub links: Vec<Link>,
    /// Linear link properties (fixed directions and springs), assigned to links by `property`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub link_properties: Vec<LinkProperty>,
    /// User-defined hinge properties (file format 5), assigned to frames and walls.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hinge_properties: Vec<HingeProperty>,
    /// Hinge rules (file format 5), whose inputs may be typed or taken from a named source.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hinge_rules: Vec<HingeRule>,
    /// Area sections (shell properties) for slabs and walls.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub area_sections: Vec<AreaSection>,
    /// Area objects (floors and walls). In Phase 3a every area is analysed as one shell element.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub areas: Vec<Area>,
    /// Joints tied to an area's edge (edge constraints). The mesh step finds them; see
    /// [`crate::elements::edge`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub edge_constraints: Vec<EdgeConstraint>,
    /// Auto-mesh settings, used by the mesh step (crate osab-mesh) before the analysis; missing =
    /// the defaults, `"off"` (older files) = every area set to no mesh. The solver itself ignores them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<MeshSetting>,
    /// Added joint masses, global axes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub masses: Vec<JointMass>,
    /// Where the mass of a modal analysis comes from (the mass source); missing = the default. A file has
    /// this or `mass_sources`, not both; read them through [`Model::mass_sources`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass_source: Option<MassSource>,
    /// Named mass sources (file format 3), the first the default one: the run-wide users of mass (P-Delta
    /// from the mass, centres of mass, automatic seismic loads) and every modal case naming none use it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mass_sources: Vec<MassSource>,
    /// A modal (eigen) case; missing = none. A file has this or `modal_cases`, not both; read them through
    /// [`Model::modal_cases`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal: Option<ModalCase>,
    /// Several modal cases (file format 3), the first the default one (of spectrum cases naming none, and of
    /// the loads that need periods).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modal_cases: Vec<ModalCase>,
    /// P-Delta options; missing = none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p_delta: Option<PDelta>,
    /// What the analysis does when the structure has no stiffness in some direction; missing =
    /// continue with a warning.
    #[serde(default, skip_serializing_if = "OnInstability::is_default")]
    pub on_instability: OnInstability,
    /// What the frames' and areas' insertion offsets do: as each says (missing), or move the drawing only.
    #[serde(default, skip_serializing_if = "is_default")]
    pub insertion_offsets: InsertionOffsets,
    /// Whether shells resist a joint's turn about their normal (missing: on) or not.
    #[serde(default, skip_serializing_if = "is_default")]
    pub drilling_stiffness: DrillingStiffness,
    /// Whether the mesh step makes edge constraints (missing: on) or leaves those joints loose.
    #[serde(default, skip_serializing_if = "is_default")]
    pub edge_ties: EdgeTies,
    /// Whether wall elements keep their material's Poisson coupling (missing: on) or not.
    #[serde(default, skip_serializing_if = "is_default")]
    pub wall_poisson: WallPoisson,
    /// Which element formulation wall areas use (missing: shell; `"simplified"` for the simplified
    /// rectangular wall element, format 5).
    #[serde(default, skip_serializing_if = "is_default")]
    pub wall_element: WallElement,
    /// Which element formulation floor areas use (missing: shell; `"simplified"` for the simplified
    /// rectangular slab element, format 5).
    #[serde(default, skip_serializing_if = "is_default")]
    pub slab_element: SlabElement,
    /// Response spectrum functions: a value against the period.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectrum_functions: Vec<crate::model::spectrum::SpectrumFunction>,
    /// Response spectrum cases on the modal case; load combinations may name them like load cases.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectrum_cases: Vec<crate::model::spectrum::SpectrumCase>,
    /// Functions of time (file format 3): for history cases and record sets.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub time_functions: Vec<history::TimeFunction>,
    /// Ground motions (file format 3): pairs of functions with a unit and a factor.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ground_motions: Vec<history::GroundMotion>,
    /// Record sets (file format 3): the scaling tool's settings; they change no result.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub record_sets: Vec<history::RecordSet>,
    /// History cases (file format 3): linear modal histories on a modal case.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history_cases: Vec<history::HistoryCase>,
    /// Buckling cases (file format 3).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buckling_cases: Vec<history::BucklingCase>,
    /// Cases set not to run (load cases, the modal case, spectrum cases): they have no results, nor do
    /// the combinations that use them. The modal case runs anyway while a spectrum case runs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_run: Vec<Id>,
    /// Monitors (file format 3): named measures of the response for the results that follow a case's steps;
    /// they change no result.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub monitors: Vec<Monitor>,
    /// Set by the analysis: cases solved apart from the run of the others (cracked cases). That run
    /// leaves them out, with the combinations using them, as it does cases set not to run, but its note
    /// does not name them: they have results.
    #[serde(skip)]
    pub run_apart: Vec<Id>,
    /// Mesh-only corrections to the elastic frame blocks for initial hinge damping.
    /// Written into analysis files when non-empty and omitted when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub hinge_damping_blocks: Vec<([Id; 2], Vec<f64>)>,
    /// Zero-based indices of the whole-member corrections in `hinge_damping_blocks`.
    /// The other blocks are short-segment corrections. Numbering needs their union.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub member_damping_blocks: std::collections::BTreeSet<usize>,
    /// Rigid diaphragms (the constraint is per diaphragm and story; joints and areas name one).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diaphragms: Vec<Diaphragm>,
    /// Story levels, lowest (the base) first. A diaphragm joint between two levels belongs to the story
    /// above; without stories every height with diaphragm joints is a level of its own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stories: Vec<Story>,
    /// The two angle limits for object types (missing = 1 and 20 degrees). The floor/wall
    /// limit decides whether an area is a floor or a wall in the mesh step and the solver.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub angle_limits: Option<AngleLimits>,
    /// Groups: named sets of objects (an object may be in several). The analysis does not use them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub groups: Vec<Group>,
    /// Pier labels: walls and columns with the same label at a story make one pier, whose forces the
    /// results give at its top and bottom (see [`crate::piers`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pier_labels: Vec<PierLabel>,
    /// Spandrel labels: walls and beams with the same label make a spandrel, with forces at its left and
    /// right ends.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spandrel_labels: Vec<SpandrelLabel>,
    /// Set by the mesh step: the piers and spandrels found from the objects, with their analysis
    /// elements (missing = found from this model's own areas and frames).
    #[serde(skip)]
    pub wall_sections: Option<Vec<crate::model::walls::WallSection>>,
    /// Desktop-app data (grid lines, view settings). The solver keeps it on round-trip and ignores it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gui: Option<serde_json::Value>,
    /// Cracking settings for cracked load cases (bars and their depths); missing = none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cracking: Option<crate::model::cracking::Cracking>,
    /// Beam torsion factor: concrete beams (by the angle limits) whose section's torsion modifier is 1 are
    /// analysed with this factor times the frame's own torsion modifier, in every case; other sections' modifiers
    /// and beams of other materials as given. Missing = none (modifiers as given).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beam_torsion_factor: Option<f64>,
    /// Merge tolerance, a length in the model's unit: a joint less than a tenth of it off an area element's
    /// edge is tied to that edge ([`Model::edge_tie`]). Missing = 1 mm. Must be > 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_tolerance: Option<f64>,
    /// Named, ordered limit states for acceptance checks (not analysis input).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limit_states: Vec<LimitState>,
    /// Acceptance checks over record sets (not analysis input).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acceptance: Option<Acceptance>,
    /// Extra cases whose frame point loads count for output stations though they do not run in this
    /// model (set by the engine when a model with cracked-case dependents splits into separate runs).
    #[serde(skip)]
    pub station_cases: Vec<LoadCase>,
}

fn yes() -> bool {
    true
}
fn is_true(v: &bool) -> bool {
    *v
}
fn is_false(v: &bool) -> bool {
    !*v
}
fn one() -> f64 {
    1.0
}
fn is_one(v: &f64) -> bool {
    *v == 1.0
}
fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}
impl Model {
    /// The first format-2 field the model uses, described for messages (see [`MODEL_FORMAT`]); None when it
    /// uses none.
    pub fn format_2_field(&self) -> Option<String> {
        if let Some(p) = self
            .link_properties
            .iter()
            .find(|p| !p.nonlinear.is_empty())
        {
            return Some(format!("link property {} (a gap or hook law)", p.id));
        }
        if let Some(s) = self.springs.iter().find(|s| !s.one_sided.is_empty()) {
            return Some(format!("the spring at joint {} (one-sided)", s.node));
        }
        if let Some(p) = self
            .line_spring_props
            .iter()
            .find(|p| !p.one_sided.is_empty())
        {
            return Some(format!("line spring property {} (one-sided)", p.id));
        }
        if let Some(p) = self
            .area_spring_props
            .iter()
            .find(|p| !p.one_sided.is_empty())
        {
            return Some(format!("area spring property {} (one-sided)", p.id));
        }
        if let Some(c) = self.load_cases.iter().find(|c| c.nonlinear.is_some()) {
            return Some(format!("load case {} (a nonlinear static case)", c.id));
        }
        if let Some(c) = self.load_cases.iter().find(|c| c.stiffness_from.is_some()) {
            return Some(format!("load case {} (stiffness from another case)", c.id));
        }
        None
    }

    /// The first staged load case in the model, described for messages; None when it has none.
    pub fn staged_field(&self) -> Option<String> {
        self.load_cases
            .iter()
            .find(|c| c.nonlinear.as_ref().is_some_and(|n| n.stages.is_some()))
            .map(|c| format!("load case {} (stages)", c.id))
    }

    /// The first format-5 field the model uses, described for messages; None when it uses none.
    pub fn format_5_field(&self) -> Option<String> {
        if let Some(s) = self.staged_field() {
            return Some(s);
        }
        if let Some(c) = self.load_cases.iter().find(|c| {
            c.nonlinear
                .as_ref()
                .is_some_and(|n| n.geometry == Geometry::Large)
        }) {
            return Some(format!("load case {} (large displacements)", c.id));
        }
        if let Some(s) = self
            .area_sections
            .iter()
            .find(|s| s.wall_reinforcement.is_some())
        {
            return Some(format!("area section {} (wall_reinforcement)", s.id));
        }
        if let Some(a) = self.areas.iter().find(|a| a.wall_reinforcement.is_some()) {
            return Some(format!("area {} (wall_reinforcement)", a.id));
        }
        if let Some(m) = self.materials.iter().find(|m| m.nonlinear.is_some()) {
            return Some(format!("material {} (nonlinear)", m.id));
        }
        if self.wall_element != WallElement::Shell {
            return Some("wall_element (simplified wall element)".into());
        }
        if self.slab_element != SlabElement::Shell {
            return Some("slab_element (simplified slab element)".into());
        }
        if let Some(p) = self
            .link_properties
            .iter()
            .find(|p| p.nonlinear.values().any(|l| l.law == LawKind::Plastic))
        {
            return Some(format!("link property {} (a plastic law)", p.id));
        }
        if let Some(p) = self.hinge_properties.first() {
            return Some(format!("hinge property {} (hinges)", p.id));
        }
        if let Some(r) = self.hinge_rules.first() {
            return Some(format!("hinge rule {} (hinge_rules)", r.id));
        }
        if let Some(f) = self.frames.iter().find(|f| !f.hinges.is_empty()) {
            return Some(format!("frame {} (frame hinges)", f.id));
        }
        if let Some(s) = self.area_sections.iter().find(|s| !s.hinges.is_empty()) {
            return Some(format!("area section {} (hinges)", s.id));
        }
        if let Some(a) = self.areas.iter().find(|a| !a.hinges.is_empty()) {
            return Some(format!("area {} (hinges)", a.id));
        }
        if let Some(m) = self.monitors.iter().find(|m| m.wall.is_some()) {
            return Some(format!("monitor {} (fiber strain)", m.id));
        }
        if let Some(m) = self.monitors.iter().find(|m| m.frame.is_some()) {
            return Some(format!("monitor {} (frame hinge monitor)", m.id));
        }
        if let Some(m) = self.monitors.iter().find(|m| {
            m.measure
                .is_some_and(monitors::LinkMeasure::is_joint_kinematics)
        }) {
            return Some(format!("monitor {} (joint velocity or acceleration)", m.id));
        }
        if let Some(c) = self.load_cases.iter().find(|c| {
            c.nonlinear
                .as_ref()
                .is_some_and(|n| n.events.is_some() || n.max_steps.is_some())
        }) {
            return Some(format!("load case {} (events or max_steps)", c.id));
        }
        if let Some(c) = self.load_cases.iter().find(|c| {
            c.nonlinear
                .as_ref()
                .is_some_and(|n| n.tolerance.is_some() || n.iterations.is_some())
        }) {
            return Some(format!("load case {} (tolerance or iterations)", c.id));
        }
        if let Some(c) = self
            .history_cases
            .iter()
            .find(|c| c.kind == history::HistoryType::Direct)
        {
            return Some(format!("history case {} (direct integration)", c.id));
        }
        if let Some(c) = self.history_cases.iter().find(|c| c.is_fast()) {
            return Some(format!("history case {} (a nonlinear modal history)", c.id));
        }
        if let Some(m) = self.materials.iter().find(|m| m.time.is_some()) {
            return Some(format!("material {} (time)", m.id));
        }
        if let Some(s) = self
            .sections
            .iter()
            .find(|s| s.notional_size.is_some() || s.reinforcement.is_some())
        {
            return Some(format!("section {} (notional_size or reinforcement)", s.id));
        }
        if let Some(a) = self
            .area_sections
            .iter()
            .find(|a| a.creep_reinforcement.is_some())
        {
            return Some(format!("area section {} (creep_reinforcement)", a.id));
        }
        if let Some(a) = self.areas.iter().find(|a| a.creep_reinforcement.is_some()) {
            return Some(format!("area {} (creep_reinforcement)", a.id));
        }
        for c in &self.load_cases {
            if let Some(n) = &c.nonlinear {
                for (key, set) in [
                    ("time_effects", n.time_effects.is_some()),
                    ("time_steps", n.time_steps.is_some()),
                    ("time_grid", n.time_grid.is_some()),
                    ("frame_creep", n.frame_creep.is_some()),
                ] {
                    if set {
                        return Some(format!("load case {} ({key})", c.id));
                    }
                }
            }
        }
        None
    }

    /// The first format-3 field the model uses (the case set), described for messages; None when it uses none.
    pub fn format_3_field(&self) -> Option<String> {
        if !self.mass_sources.is_empty() {
            return Some("mass_sources (named mass sources)".into());
        }
        if !self.modal_cases.is_empty() {
            return Some("modal_cases (several modal cases)".into());
        }
        if let Some(mc) = self.modal.as_ref().filter(|mc| mc.uses_case_set()) {
            return Some(format!(
                "modal case {} (a mass source or a stiffness of its own)",
                mc.id
            ));
        }
        if let Some(c) = self.spectrum_cases.iter().find(|c| c.modal.is_some()) {
            return Some(format!("spectrum case {} (its modal case named)", c.id));
        }
        if let Some(c) = self.load_cases.iter().find(|c| !c.stiffness.is_model()) {
            return Some(format!("load case {} (the unstressed stiffness)", c.id));
        }
        if !self.monitors.is_empty() {
            return Some("monitors".into());
        }
        if let Some(p) = self
            .link_properties
            .iter()
            .find(|p| p.nonlinear.values().any(|l| l.law == LawKind::Multilinear))
        {
            return Some(format!(
                "link property {} (a multilinear elastic law)",
                p.id
            ));
        }
        if let Some(c) = self
            .load_cases
            .iter()
            .find(|c| c.nonlinear.as_ref().is_some_and(|n| n.control.is_some()))
        {
            return Some(format!("load case {} (displacement control)", c.id));
        }
        if let Some(c) = self
            .load_cases
            .iter()
            .find(|c| c.nonlinear.as_ref().is_some_and(|n| n.save.is_some()))
        {
            return Some(format!("load case {} (saved steps)", c.id));
        }
        if !self.time_functions.is_empty() {
            return Some("time_functions".into());
        }
        if !self.ground_motions.is_empty() {
            return Some("ground_motions".into());
        }
        if !self.record_sets.is_empty() {
            return Some("record_sets".into());
        }
        if !self.history_cases.is_empty() {
            return Some("history_cases".into());
        }
        if !self.buckling_cases.is_empty() {
            return Some("buckling_cases".into());
        }
        if let Some(c) = self
            .load_combinations
            .iter()
            .find(|c| c.kind == ComboType::Mean)
        {
            return Some(format!("load combination {} (a mean)", c.id));
        }
        None
    }

    /// The file format a file of this model is written with: [`MEMORY_FORMAT`] when it uses a format-5 field,
    /// else [`CRACKING_FORMAT`] when it uses cracking (its
    /// `cracking` keys then have the format-4 meaning), else [`CASE_SET_FORMAT`] when it uses a format-3 field,
    /// else [`NONLINEAR_FORMAT`] when it uses a format-2 field, else [`FIRST_FORMAT`].
    pub fn format_needed(&self) -> u32 {
        if self.format_5_field().is_some() {
            MEMORY_FORMAT
        } else if self.uses_cracking() {
            CRACKING_FORMAT
        } else if self.format_3_field().is_some() {
            CASE_SET_FORMAT
        } else if self.format_2_field().is_some() {
            NONLINEAR_FORMAT
        } else {
            FIRST_FORMAT
        }
    }

    /// Whether the model uses cracking: cracking settings, a cracked load case, or a floor or beam marked
    /// (`cracking` given). Only such a file needs the format-4 meaning of `cracking`.
    pub fn uses_cracking(&self) -> bool {
        self.cracking.is_some()
            || self.load_cases.iter().any(|c| c.cracked.is_some())
            || self.areas.iter().any(|a| a.cracking.is_some())
            || self.frames.iter().any(|f| f.cracking.is_some())
    }

    /// What a floor or beam without `cracking` means in cracked load cases: considered in a file older than
    /// [`CRACKING_FORMAT`] (no `version` included), not considered from it on.
    pub fn cracking_by_default(&self) -> bool {
        self.version.unwrap_or(0) < CRACKING_FORMAT
    }

    /// Whether cracked load cases consider this area (when it is a floor that can crack).
    pub fn area_considered_in_cracking(&self, a: &Area) -> bool {
        a.cracking.unwrap_or(self.cracking_by_default())
    }

    /// Whether cracked load cases consider this frame (when it is a beam that can crack).
    pub fn frame_considered_in_cracking(&self, f: &Frame) -> bool {
        f.cracking.unwrap_or(self.cracking_by_default())
    }

    /// The model with the format-4 meaning of `cracking` (for writing it out, or for code that reads it so):
    /// a considered floor or beam says `true`, the rest say nothing, and a model that uses cracking gets
    /// `version` [`CRACKING_FORMAT`] at least. The same model when it already has that meaning.
    pub fn with_explicit_cracking(&self) -> std::borrow::Cow<'_, Model> {
        if !self.cracking_by_default() || !self.uses_cracking() {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut m = self.clone();
        for a in &mut m.areas {
            a.cracking = (!a.opening && self.area_considered_in_cracking(a)).then_some(true);
        }
        for f in &mut m.frames {
            f.cracking = self.frame_considered_in_cracking(f).then_some(true);
        }
        m.version = Some(CRACKING_FORMAT.max(m.version.unwrap_or(0)));
        std::borrow::Cow::Owned(m)
    }

    /// The modal cases, the first the default one: `modal_cases`, or the single `modal`.
    pub fn modal_cases(&self) -> &[ModalCase] {
        if self.modal_cases.is_empty() {
            self.modal.as_slice()
        } else {
            &self.modal_cases
        }
    }

    /// [`Model::modal_cases`], to change them.
    pub fn modal_cases_mut(&mut self) -> &mut [ModalCase] {
        if self.modal_cases.is_empty() {
            self.modal.as_mut_slice()
        } else {
            &mut self.modal_cases
        }
    }

    /// The first (default) modal case, if any.
    pub fn first_modal(&self) -> Option<&ModalCase> {
        self.modal_cases().first()
    }

    /// Whether the model has a modal case.
    pub fn has_modal(&self) -> bool {
        !self.modal_cases().is_empty()
    }

    /// The modal case named `id`.
    pub fn modal_case(&self, id: &Id) -> Option<&ModalCase> {
        self.modal_cases().iter().find(|mc| &mc.id == id)
    }

    /// Whether `id` names a modal case.
    pub fn is_modal(&self, id: &Id) -> bool {
        self.modal_case(id).is_some()
    }

    /// Keeps only the modal cases `keep` accepts, in either form.
    pub fn retain_modal(&mut self, mut keep: impl FnMut(&ModalCase) -> bool) {
        if self.modal.as_ref().is_some_and(|mc| !keep(mc)) {
            self.modal = None;
        }
        self.modal_cases.retain(keep);
    }

    /// The model without modal cases.
    pub fn clear_modal(&mut self) {
        self.modal = None;
        self.modal_cases.clear();
    }

    /// The modal case a spectrum case uses: the one it names, else the first.
    pub fn modal_of(&self, case: &crate::model::spectrum::SpectrumCase) -> Option<&ModalCase> {
        match &case.modal {
            Some(id) => self.modal_case(id),
            None => self.first_modal(),
        }
    }

    /// The mass sources as given, the first the default one: `mass_sources`, or the single `mass_source`
    /// (none when the file has neither: then the default source of [`MassSource::default`]).
    pub fn mass_sources(&self) -> &[MassSource] {
        if self.mass_sources.is_empty() {
            self.mass_source.as_slice()
        } else {
            &self.mass_sources
        }
    }

    /// [`Model::mass_sources`], to change them.
    pub fn mass_sources_mut(&mut self) -> &mut [MassSource] {
        if self.mass_sources.is_empty() {
            self.mass_source.as_mut_slice()
        } else {
            &mut self.mass_sources
        }
    }

    /// The default mass source: the first given, else the defaults.
    pub fn default_mass_source(&self) -> MassSource {
        self.mass_sources().first().cloned().unwrap_or_default()
    }

    /// The mass source a modal case uses: the one it names, else the default one.
    pub fn mass_source_of(&self, mc: &ModalCase) -> Option<MassSource> {
        match &mc.mass_source {
            None => Some(self.default_mass_source()),
            Some(id) => self
                .mass_sources()
                .iter()
                .find(|s| s.id.as_ref() == Some(id))
                .cloned(),
        }
    }

    /// Whether the modal case uses a mass source other than the default one (the run then makes its masses
    /// apart). Naming the first source is the default.
    pub fn own_mass(&self, mc: &ModalCase) -> bool {
        mc.mass_source
            .as_ref()
            .is_some_and(|id| self.mass_sources().first().and_then(|s| s.id.as_ref()) != Some(id))
    }

    /// The mass source `id` names, or the default one when `None`.
    pub fn mass_source_by_id(&self, id: Option<&Id>) -> Option<MassSource> {
        match id {
            None => Some(self.default_mass_source()),
            Some(id) => self
                .mass_sources()
                .iter()
                .find(|s| s.id.as_ref() == Some(id))
                .cloned(),
        }
    }

    /// The resolved mass source index (0 for the default) of an optional mass source id.
    pub fn mass_source_index(&self, id: Option<&Id>) -> Option<usize> {
        match id {
            None => Some(0),
            Some(id) => self
                .mass_sources()
                .iter()
                .position(|s| s.id.as_ref() == Some(id)),
        }
    }

    /// Whether two optional mass source ids resolve to the same mass source.
    pub fn same_mass_source(&self, a: Option<&Id>, b: Option<&Id>) -> bool {
        match (self.mass_source_index(a), self.mass_source_index(b)) {
            (Some(ia), Some(ib)) => ia == ib,
            _ => false,
        }
    }

    /// Writes the case set's single forms back where the lists say only what they would say (one modal case
    /// without a field of its own, one mass source no modal case names): the rule that a file using none of
    /// format 3 is written as before. The file format is not changed here.
    pub fn tidy_case_set(&mut self) {
        let named = |m: &Model, id: &Id| {
            m.modal_cases()
                .iter()
                .any(|mc| mc.mass_source.as_ref() == Some(id))
                || m.history_cases
                    .iter()
                    .any(|hc| hc.mass_source.as_ref() == Some(id))
        };
        if self.mass_sources.len() == 1
            && self.mass_source.is_none()
            && !self.mass_sources[0]
                .id
                .as_ref()
                .is_some_and(|id| named(self, id))
        {
            let mut s = self.mass_sources.remove(0);
            s.id = None;
            self.mass_source = Some(s);
        }
        if self.modal_cases.len() == 1
            && self.modal.is_none()
            && !self.modal_cases[0].uses_case_set()
        {
            self.modal = Some(self.modal_cases.remove(0));
        }
    }

    /// Whether `id` names a response spectrum case.
    pub fn is_spectrum(&self, id: &Id) -> bool {
        self.spectrum_cases.iter().any(|c| &c.id == id)
    }

    /// What of the time fields the run does not analyse yet, described for messages:
    /// nothing since 0.4.0-a3.
    pub fn time_cases_not_built(&self) -> Option<String> {
        None
    }

    /// Whether `id` is a history case.
    pub fn is_history(&self, id: &Id) -> bool {
        self.history_cases.iter().any(|c| &c.id == id)
    }

    /// Whether `id` is a direct-integration history case.
    pub fn is_direct_history(&self, id: &Id) -> bool {
        self.history_cases
            .iter()
            .any(|c| &c.id == id && c.kind == history::HistoryType::Direct)
    }

    /// Whether combination `id` takes a direct-integration history case (directly or through others).
    pub fn takes_direct_history(&self, id: &Id) -> bool {
        let Some(c) = self.load_combinations.iter().find(|c| &c.id == id) else {
            return false;
        };
        c.items.iter().any(|it| match (&it.case, &it.combo) {
            (Some(id), _) => self.is_direct_history(id),
            (None, Some(id)) => self.takes_direct_history(id),
            (None, None) => false,
        })
    }

    /// Whether the model has any law with memory (a plastic link law, a backbone frame hinge, or a fiber wall).
    pub fn has_memory_laws(&self) -> bool {
        self.link_properties
            .iter()
            .any(|p| p.nonlinear.values().any(|l| l.law == LawKind::Plastic))
            || self.has_backbone_hinges()
    }

    /// Whether load case `id` is a staged construction case.
    pub fn is_staged(&self, id: &Id) -> bool {
        self.load_cases
            .iter()
            .any(|c| &c.id == id && c.nonlinear.as_ref().is_some_and(|n| n.stages.is_some()))
    }

    /// Whether load case `id` is a nonlinear static case with large displacements.
    pub fn is_large(&self, id: &Id) -> bool {
        self.load_cases.iter().any(|c| {
            &c.id == id
                && c.nonlinear
                    .as_ref()
                    .is_some_and(|n| n.geometry == Geometry::Large)
        })
    }

    /// Whether load case `id` is a staged case (or its chain holds one), a case with large displacements, a
    /// case on a cracked case's stiffness, or a nonlinear static case (or on one's end stiffness) in a model
    /// with laws with memory: its run makes and stores every kind of results.
    pub fn is_memory_case(&self, id: &Id) -> bool {
        self.chain_has_staged(id)
            || self.is_large(id)
            || self.on_cracked(id).is_some()
            || (self.has_memory_laws()
                && self
                    .load_cases
                    .iter()
                    .any(|c| &c.id == id && (c.nonlinear.is_some() || c.stiffness_from.is_some())))
    }

    /// Whether combination `id` takes a memory load case (directly or through others).
    pub fn takes_memory_case(&self, id: &Id) -> bool {
        if self.takes_on_cracked(id) {
            return true;
        }
        if !self.has_memory_laws()
            && self.staged_field().is_none()
            && !self.load_cases.iter().any(|c| {
                c.nonlinear
                    .as_ref()
                    .is_some_and(|n| n.geometry == Geometry::Large)
            })
        {
            return false;
        }
        let Some(c) = self.load_combinations.iter().find(|c| &c.id == id) else {
            return false;
        };
        c.items.iter().any(|it| match (&it.case, &it.combo) {
            (Some(id), _) => self.is_memory_case(id),
            (None, Some(id)) => self.takes_memory_case(id),
            (None, None) => false,
        })
    }

    /// Whether load case `id` saves several steps (its results a maximum and a minimum over them).
    pub fn has_steps(&self, id: &Id) -> bool {
        self.load_cases
            .iter()
            .any(|c| &c.id == id && c.nonlinear.as_ref().is_some_and(|n| n.has_steps()))
    }

    /// Whether combination `id` takes a load case with steps (directly or through others).
    pub fn takes_steps(&self, id: &Id) -> bool {
        let Some(c) = self.load_combinations.iter().find(|c| &c.id == id) else {
            return false;
        };
        c.items.iter().any(|it| match (&it.case, &it.combo) {
            (Some(id), _) => self.has_steps(id),
            (None, Some(id)) => self.takes_steps(id),
            (None, None) => false,
        })
    }

    /// The first spectrum or history case combination `id` takes (directly or through others).
    pub fn takes_spectrum_or_history(&self, id: &Id) -> Option<&Id> {
        let c = self.load_combinations.iter().find(|c| &c.id == id)?;
        c.items.iter().find_map(|it| match (&it.case, &it.combo) {
            (Some(id), _) => (self.is_spectrum(id) || self.is_history(id)).then_some(id),
            (None, Some(id)) => self.takes_spectrum_or_history(id),
            (None, None) => None,
        })
    }

    /// Whether load case `id` is a cracked load case.
    pub fn is_cracked(&self, id: &Id) -> bool {
        self.load_cases
            .iter()
            .any(|c| &c.id == id && c.cracked.is_some())
    }

    /// The cracked load case a load, modal, buckling or spectrum case takes its stiffness from
    /// (a spectrum case through the modal case it uses).
    pub fn on_cracked(&self, id: &Id) -> Option<&Id> {
        if let Some(c) = self.load_cases.iter().find(|c| &c.id == id) {
            return c.stiffness_from.as_ref().filter(|cr| self.is_cracked(cr));
        }
        if let Some(mc) = self.modal_case(id) {
            return mc.stiffness_from.as_ref().filter(|cr| self.is_cracked(cr));
        }
        if let Some(c) = self.buckling_cases.iter().find(|c| &c.id == id) {
            return c.stiffness_from.as_ref().filter(|cr| self.is_cracked(cr));
        }
        if let Some(sc) = self.spectrum_cases.iter().find(|c| &c.id == id) {
            return self
                .modal_of(sc)
                .and_then(|mc| mc.stiffness_from.as_ref())
                .filter(|cr| self.is_cracked(cr));
        }
        None
    }

    /// Whether combination `id` takes a case on a cracked case's stiffness, directly or through others.
    pub fn takes_on_cracked(&self, id: &Id) -> bool {
        fn walk<'a>(
            model: &'a Model,
            id: &'a Id,
            seen: &mut std::collections::HashSet<&'a Id>,
        ) -> bool {
            if !seen.insert(id) {
                return false;
            }
            let Some(c) = model.load_combinations.iter().find(|c| &c.id == id) else {
                return false;
            };
            c.items.iter().any(|it| match (&it.case, &it.combo) {
                (Some(cid), _) => model.on_cracked(cid).is_some(),
                (None, Some(cid)) => walk(model, cid, seen),
                (None, None) => false,
            })
        }
        walk(self, id, &mut std::collections::HashSet::new())
    }

    /// Whether any load, modal, spectrum, or buckling case in the model takes its stiffness from a
    /// cracked load case.
    pub fn has_cracked_dependents(&self) -> bool {
        self.load_cases
            .iter()
            .any(|c| self.on_cracked(&c.id).is_some())
            || self
                .modal_cases()
                .iter()
                .any(|m| self.on_cracked(&m.id).is_some())
            || self
                .spectrum_cases
                .iter()
                .any(|s| self.on_cracked(&s.id).is_some())
            || self
                .buckling_cases
                .iter()
                .any(|b| self.on_cracked(&b.id).is_some())
    }

    /// Whether the model has a cracked load case that runs (one not set not to run, or named by a running
    /// case). Cases solved apart (`run_apart`) count: they run, apart from the others.
    pub fn runs_a_cracked_case(&self) -> bool {
        let named = self.named_by_running();
        self.load_cases.iter().any(|c| {
            c.cracked.is_some() && (!self.not_run.contains(&c.id) || named.contains(&c.id))
        })
    }
}

fn is_zero(v: &f64) -> bool {
    *v == 0.0
}
fn is_default<T: Default + PartialEq>(v: &T) -> bool {
    *v == T::default()
}
fn is_one_u(v: &usize) -> bool {
    *v <= 1
}
fn is_zero_u(v: &usize) -> bool {
    *v == 0
}
impl Model {
    /// Whether the model has this story and this diaphragm (in its list, or named by an area or a joint).
    pub fn has_floor(&self, story: &Id, diaphragm: &Id) -> bool {
        self.stories.iter().any(|s| &s.id == story)
            && (self.diaphragms.iter().any(|d| &d.id == diaphragm)
                || (self.areas.iter()).any(|a| a.diaphragm.as_ref() == Some(diaphragm))
                || (self.nodes.iter()).any(|n| n.diaphragm.as_ref() == Some(diaphragm)))
    }

    /// Every set of loads the analysis applies or weighs: the load cases, then the mass source's and the
    /// P-Delta load's pattern loads, then the Ritz starting patterns' loads, then the stages', then the
    /// history and buckling cases' patterns' loads (after [`Model::with_patterns`]).
    pub fn load_sets(&self) -> impl Iterator<Item = &LoadCase> {
        self.load_cases
            .iter()
            .filter(|c| c.stages().is_empty())
            .chain(
                self.mass_source
                    .iter()
                    .chain(&self.mass_sources)
                    .flat_map(|s| &s.loads)
                    .chain(self.p_delta.iter().flat_map(|p| &p.loads))
                    .filter_map(|l| l.loads.as_deref()),
            )
            .chain(
                self.modal
                    .iter()
                    .chain(&self.modal_cases)
                    .flat_map(|mc| &mc.starts)
                    .filter_map(|s| s.loads.as_deref()),
            )
            .chain(self.stage_loads().map(|a| &a.loads))
            .chain(self.time_load_sets())
    }

    /// The last of [`Model::load_sets`]: the patterns' loads of the history cases, then the buckling cases'.
    pub fn time_load_sets(&self) -> impl Iterator<Item = &LoadCase> {
        self.history_cases
            .iter()
            .flat_map(|c| &c.loads)
            .filter_map(|l| l.loads.as_deref())
            .chain(
                self.buckling_cases
                    .iter()
                    .filter_map(|c| c.expanded.as_deref()),
            )
    }

    /// [`Model::load_sets`], to change them (the same sets in the same order).
    pub fn load_sets_mut(&mut self) -> impl Iterator<Item = &mut LoadCase> {
        let (plain, stages) = Self::split_cases(&mut self.load_cases);
        plain
            .into_iter()
            .chain(
                self.mass_source
                    .iter_mut()
                    .chain(self.mass_sources.iter_mut())
                    .flat_map(|s| &mut s.loads)
                    .chain(self.p_delta.iter_mut().flat_map(|p| &mut p.loads))
                    .filter_map(|l| l.loads.as_deref_mut()),
            )
            .chain(
                self.modal
                    .iter_mut()
                    .chain(self.modal_cases.iter_mut())
                    .flat_map(|mc| &mut mc.starts)
                    .filter_map(|s| s.loads.as_deref_mut()),
            )
            .chain(stages)
            .chain(
                self.history_cases
                    .iter_mut()
                    .flat_map(|c| &mut c.loads)
                    .filter_map(|l| l.loads.as_deref_mut()),
            )
            .chain(
                self.buckling_cases
                    .iter_mut()
                    .filter_map(|c| c.expanded.as_deref_mut()),
            )
    }

    /// The object-type angle limits (the defaults when the file has none).
    pub fn angle_limits(&self) -> AngleLimits {
        self.angle_limits.unwrap_or_default()
    }

    /// Areas sloping this many degrees or more are walls (20 by default).
    pub fn wall_slope(&self) -> f64 {
        self.angle_limits().beam_floor
    }

    /// How far off an area edge a joint may lie and still be tied to it, whatever the edge's length: a
    /// tenth of the merge tolerance (0.1 mm when the model has none), in the model's length unit.
    pub fn edge_tie(&self) -> f64 {
        self.merge_tolerance.unwrap_or(1e-3 / self.units.metres()) / 10.0
    }

    pub fn node(&self, id: &Id) -> Option<&Node> {
        self.nodes.iter().find(|n| &n.id == id)
    }
    pub fn frame(&self, id: &Id) -> Option<&Frame> {
        self.frames.iter().find(|e| &e.id == id)
    }
    pub fn material(&self, id: &Id) -> Option<&Material> {
        self.materials.iter().find(|m| &m.id == id)
    }
    pub fn section(&self, id: &Id) -> Option<&Section> {
        self.sections.iter().find(|s| &s.id == id)
    }
    pub fn area(&self, id: &Id) -> Option<&Area> {
        self.areas.iter().find(|a| &a.id == id)
    }
    pub fn area_section(&self, id: &Id) -> Option<&AreaSection> {
        self.area_sections.iter().find(|s| &s.id == id)
    }

    pub fn link(&self, id: &Id) -> Option<&Link> {
        self.links.iter().find(|l| &l.id == id)
    }

    pub fn link_property(&self, id: &Id) -> Option<&LinkProperty> {
        self.link_properties.iter().find(|p| &p.id == id)
    }

    pub fn hinge_property(&self, id: &Id) -> Option<&HingeProperty> {
        self.hinge_properties.iter().find(|p| &p.id == id)
    }

    /// Fixed directions and spring stiffnesses of a link (a rigid link: all six fixed).
    pub fn link_directions(&self, l: &Link) -> ([bool; 6], [f64; 6]) {
        match (
            l.kind,
            l.property.as_ref().and_then(|p| self.link_property(p)),
        ) {
            (LinkKind::Linear, Some(p)) => p.directions(),
            _ => ([true; 6], [0.0; 6]),
        }
    }
}

pub fn coords(n: &Node) -> [f64; 3] {
    [n.x, n.y, n.z]
}

pub fn length(a: &Node, b: &Node) -> f64 {
    ((b.x - a.x).powi(2) + (b.y - a.y).powi(2) + (b.z - a.z).powi(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_key_names_still_load() {
        // Files written before Phase 3a call frames `elements` and frame loads `member_loads`.
        let old = r#"{"materials": [{"id": "m", "E": 1, "nu": 0.3}], "sections": [{"id": "s", "A": 1}],
            "nodes": [{"id": "1"}, {"id": "2", "x": 1}],
            "elements": [{"id": "1", "type": "truss", "nodes": ["1", "2"], "material": "m", "section": "s"}],
            "load_cases": [{"id": "LC", "member_loads": [{"type": "point", "element": "1", "dir": "Z", "p": 1, "at": 0.5}]}]}"#;
        let m: Model = serde_json::from_str(old).unwrap();
        assert_eq!(m.frames.len(), 1);
        assert_eq!(m.load_cases[0].frame_loads[0].frame(), &Id::from("1"));
        let new = serde_json::to_value(&m).unwrap();
        assert!(new.get("elements").is_none() && new["frames"].is_array());
        assert_eq!(new["load_cases"][0]["frame_loads"][0]["frame"], "1");
    }

    #[test]
    fn nonprismatic_lengths_all_zero_refused() {
        // A nonprismatic section whose segments' lengths and shares are all 0 has no extent along its frames.
        let file = |segments: &str| {
            format!(
                r#"{{"materials": [{{"id": "m", "E": 1, "nu": 0.3}}],
                "sections": [{{"id": "R", "A": 1, "I22": 1, "I33": 1, "J": 1}},
                             {{"id": "NP", "nonprismatic": {{"segments": {segments}}}}}],
                "nodes": [{{"id": "1"}}, {{"id": "2", "x": 1}}],
                "frames": [{{"id": "1", "type": "frame", "nodes": ["1", "2"], "material": "m", "section": "NP"}}],
                "load_cases": []}}"#
            )
        };
        let zero = r#"[{"start": "R", "end": "R", "length": 0}, {"start": "R", "end": "R", "var_length": 0}]"#;
        let err = Model::from_json(&file(zero)).unwrap_err().to_string();
        assert!(
            err.contains("section NP: the segments' lengths are all 0"),
            "{err}"
        );
        // One length or share above 0 (a segment with neither is a share of 1) is enough.
        for ok in [
            r#"[{"start": "R", "end": "R", "length": 0}, {"start": "R", "end": "R", "var_length": 0.5}]"#,
            r#"[{"start": "R", "end": "R", "length": 0}, {"start": "R", "end": "R"}]"#,
            r#"[{"start": "R", "end": "R", "length": 2}]"#,
        ] {
            assert!(Model::from_json(&file(ok)).is_ok(), "{ok}");
        }
    }
}
