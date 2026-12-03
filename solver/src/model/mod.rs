//! Model file format (JSON). See docs/MODEL_FORMAT.md for the user-facing description.

pub mod areas;
pub mod cases;
pub mod cracking;
pub mod frames;
pub mod joints;
pub mod labels;
pub mod lateral;
pub mod links;
pub mod loads;
pub mod materials;
pub mod patterns;
pub mod sections;
pub mod spectrum;
pub mod walls;

pub use areas::{
    AngleLimits, Area, AreaCardinal, AreaInsertion, AreaMesh, AreaMeshWord, AreaPropertyType,
    AreaSection, Deck, DeckType, EdgeConstraint, FloorMesh, MeshSetting, MeshSettings, MeshWord,
    ShellType, SlabType, UserMesh,
};
pub use cases::{
    shown_id, step_id, Accel, ComboItem, ComboType, LoadCase, LoadCombination, ModalCase,
    ModalType, OnInstability, PDelta, PDeltaMethod, PatternLoad, RitzStart, STEP_MARK,
};
pub use frames::draw_order_reversed;
pub use frames::{
    AutoWord, EndOffsets, Frame, FrameInsertion, FrameKind, OutputStations, Release, Releases,
};
pub use joints::{
    AreaSpringProp, Diaphragm, Fix, JointMass, LineSpringProp, MassLoad, MassSource, Node, Spring,
    Story, Support, DOF_NAMES, FORCE_NAMES,
};
pub use labels::{Group, PierLabel, SpandrelLabel};
pub use links::{Link, LinkKind, LinkProperty, LINK_DIRECTIONS};
pub use loads::{AreaLoad, FrameLoad, LoadDir, NodeLoad, SetLoad, ShellLoadSet};
pub use materials::{Material, MaterialType, Orthotropic};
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

/// The model file format this OSAB reads and writes. Files without `version` are older ones (format 1 and
/// before: the old field names still read). A change to the file's layout raises it, with an upgrade step
/// for the files before (docs/MODEL_FORMAT.md, *File format version*).
pub const MODEL_FORMAT: u32 = 1;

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
    /// Where the mass of a modal analysis comes from (the mass source); missing = the default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mass_source: Option<MassSource>,
    /// A modal (eigen) case; missing = none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modal: Option<ModalCase>,
    /// P-Delta options; missing = none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p_delta: Option<PDelta>,
    /// What the analysis does when the structure has no stiffness in some direction; missing =
    /// continue with a warning.
    #[serde(default, skip_serializing_if = "OnInstability::is_default")]
    pub on_instability: OnInstability,
    /// Response spectrum functions: a value against the period.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectrum_functions: Vec<crate::model::spectrum::SpectrumFunction>,
    /// Response spectrum cases on the modal case; load combinations may name them like load cases.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spectrum_cases: Vec<crate::model::spectrum::SpectrumCase>,
    /// Cases set not to run (load cases, the modal case, spectrum cases): they have no results, nor do
    /// the combinations that use them. The modal case runs anyway while a spectrum case runs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub not_run: Vec<Id>,
    /// Set by the analysis: cases solved apart from the run of the others (cracked cases). That run
    /// leaves them out, with the combinations using them, as it does cases set not to run, but its note
    /// does not name them: they have results.
    #[serde(skip)]
    pub run_apart: Vec<Id>,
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
    /// Whether `id` names a response spectrum case.
    pub fn is_spectrum(&self, id: &Id) -> bool {
        self.spectrum_cases.iter().any(|c| &c.id == id)
    }

    /// Whether the model has a cracked load case that runs (one not set not to run). Cases solved apart
    /// (`run_apart`) count: they run, apart from the others.
    pub fn runs_a_cracked_case(&self) -> bool {
        self.load_cases
            .iter()
            .any(|c| c.cracked.is_some() && !self.not_run.contains(&c.id))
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
    /// Every set of loads the analysis applies or weighs: the load cases, then the mass source's and the
    /// P-Delta load's pattern loads, then the Ritz starting patterns' loads (after
    /// [`Model::with_patterns`]).
    pub fn load_sets(&self) -> impl Iterator<Item = &LoadCase> {
        self.load_cases
            .iter()
            .chain(
                self.mass_source
                    .iter()
                    .flat_map(|s| &s.loads)
                    .chain(self.p_delta.iter().flat_map(|p| &p.loads))
                    .filter_map(|l| l.loads.as_deref()),
            )
            .chain(
                self.modal
                    .iter()
                    .flat_map(|mc| &mc.starts)
                    .filter_map(|s| s.loads.as_deref()),
            )
    }

    /// [`Model::load_sets`], to change them.
    pub fn load_sets_mut(&mut self) -> impl Iterator<Item = &mut LoadCase> {
        self.load_cases
            .iter_mut()
            .chain(
                self.mass_source
                    .iter_mut()
                    .flat_map(|s| &mut s.loads)
                    .chain(self.p_delta.iter_mut().flat_map(|p| &mut p.loads))
                    .filter_map(|l| l.loads.as_deref_mut()),
            )
            .chain(
                self.modal
                    .iter_mut()
                    .flat_map(|mc| &mut mc.starts)
                    .filter_map(|s| s.loads.as_deref_mut()),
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
