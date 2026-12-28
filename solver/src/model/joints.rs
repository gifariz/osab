use crate::model::{is_default, is_false, is_zero, one, yes, Id, LoadCase};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Node {
    pub id: Id,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default)]
    pub z: f64,
    /// *Include in mesh* (mesh step): whether a joint with nothing attached (e.g. one that only
    /// carries a joint load) becomes a floor mesh joint. Missing = no: its loads go to the
    /// joints of the floor element it lies in. Joints with anything attached are always mesh joints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_mesh: Option<bool>,
    /// Rigid diaphragm of this joint (one of `diaphragms`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diaphragm: Option<Id>,
}

/// A rigid diaphragm: the joints of each story that name it move together in their plane (UX, UY
/// and RZ follow one master joint; UZ, RX and RY stay their own). A semi-rigid one ties nothing (the
/// floor's own in-plane stiffness acts); it names the floor for loads given per diaphragm.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Diaphragm {
    pub id: Id,
    #[serde(default, skip_serializing_if = "is_false")]
    pub semi_rigid: bool,
}

/// A story level: its name and the height of its floor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Story {
    pub id: Id,
    pub z: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Fix {
    /// "fixed" (all six) or "pinned" (ux, uy, uz).
    Preset(String),
    /// List of restrained DOFs, e.g. ["ux", "uz", "ry"].
    List(Vec<String>),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Support {
    pub node: Id,
    pub fix: Fix,
}

/// Added mass of one joint in global axes: `ux uy uz` mass (force /
/// (length / s²), e.g. t with kN and m), `rx ry rz` mass moments of inertia (mass · length²).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct JointMass {
    pub node: Id,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ux: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub uy: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub uz: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rx: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ry: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rz: f64,
}

impl JointMass {
    pub fn as_array(&self) -> [f64; 6] {
        [self.ux, self.uy, self.uz, self.rx, self.ry, self.rz]
    }
}

/// Mass source. Missing fields are the defaults: element self mass and added joint masses,
/// no load patterns, lateral mass only, lumped at story levels.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MassSource {
    /// Its name, which modal cases use to name it (`mass_sources`); missing in the single `mass_source`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<Id>,
    /// The elements' own mass (material weight / g, times the mass modifiers).
    #[serde(default = "yes")]
    pub elements: bool,
    /// The added joint masses (`masses`).
    #[serde(default = "yes")]
    pub joint_masses: bool,
    /// Load cases whose downward loads (and self-weight) count as mass, load / g, times `scale`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub loads: Vec<MassLoad>,
    /// Only UX, UY and RZ carry mass (the default); false = all six.
    #[serde(default = "yes")]
    pub lateral_only: bool,
    /// Lateral mass at a joint between two story levels goes to the levels (the default).
    #[serde(default = "yes")]
    pub lump_at_stories: bool,
    /// Where a frame's element mass (and its weight and loads in mass from load patterns) goes: the frame
    /// object's two ends (the default) or each analysis piece's own ends.
    #[serde(default, skip_serializing_if = "is_default")]
    pub frame_mass: FrameMass,
}

/// Where the mass of a frame the mesh step split goes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum FrameMass {
    /// To the frame object's two ends: half of its element mass to each, its loads by simple-beam statics
    /// over the object.
    #[default]
    Object,
    /// To each analysis piece's own two ends: half of a piece's element mass to each, its loads by
    /// simple-beam statics over the piece.
    Pieces,
}

impl Default for MassSource {
    fn default() -> Self {
        MassSource {
            id: None,
            elements: true,
            joint_masses: true,
            loads: Vec::new(),
            lateral_only: true,
            lump_at_stories: true,
            frame_mass: FrameMass::Object,
        }
    }
}

/// Loads that count as mass: a load pattern's (or, in files without patterns, a load case's) times
/// `scale`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MassLoad {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub case: Option<Id>,
    #[serde(default = "one")]
    pub scale: f64,
    /// The pattern's loads, written here by [`Model::with_patterns`] (the mesh step then treats them
    /// like a load case's). Not for input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub loads: Option<Box<LoadCase>>,
}

impl MassLoad {
    /// The pattern or case named, for messages.
    pub fn name(&self) -> &Id {
        self.pattern
            .as_ref()
            .or(self.case.as_ref())
            .expect("validated mass load")
    }
}

/// A line spring property: stiffness per unit length of a frame along its local 1, 2, 3
/// (force/length²) and about local 1 (force·length/radian per length). Lumped at the joints of each
/// frame element: each end gets the stiffness times half the element's length.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LineSpringProp {
    pub id: Id,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub u1: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub u2: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub u3: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub r1: f64,
    /// Directions (u2, u3) that act in one sense only in nonlinear static cases; missing = none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub one_sided: BTreeMap<String, OneSided>,
}

/// An area spring property: stiffness per unit area along an area's local 1, 2, 3 (force/length³;
/// local 3 is the subgrade modulus of a floor). Lumped at the corners of each shell element: each
/// corner gets the stiffness times its share of the element, the integral of its shape function (as a
/// uniform area load is shared).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AreaSpringProp {
    pub id: Id,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub u1: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub u2: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub u3: f64,
    /// Directions (u3) that act in one sense only in nonlinear static cases; missing = none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub one_sided: BTreeMap<String, OneSided>,
}

/// Spring stiffness of one joint in global axes: `ux uy uz` force/length, `rx ry rz`
/// force·length/radian. Missing values are 0.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Spring {
    pub node: Id,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ux: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub uy: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub uz: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rx: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub ry: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub rz: f64,
    /// Directions (ux, uy, uz) that act in one sense only in nonlinear static cases; missing = none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub one_sided: BTreeMap<String, OneSided>,
}

/// The sense a one-sided spring direction resists in a nonlinear static case; the linear cases use its
/// stiffness both ways.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OneSided {
    /// Resists only movement against the direction (a joint spring: negative displacement; an area or line
    /// spring: towards the side its local axis points from).
    Compression,
    /// Resists only movement along the direction.
    Tension,
}

/// The directions that may be one-sided in this version: joint springs, line springs, area springs.
pub const ONE_SIDED_JOINT: [&str; 3] = ["ux", "uy", "uz"];
pub const ONE_SIDED_LINE: [&str; 2] = ["u2", "u3"];
pub const ONE_SIDED_AREA: [&str; 1] = ["u3"];

impl Spring {
    pub fn as_array(&self) -> [f64; 6] {
        [self.ux, self.uy, self.uz, self.rx, self.ry, self.rz]
    }
}

pub const DOF_NAMES: [&str; 6] = ["ux", "uy", "uz", "rx", "ry", "rz"];
pub const FORCE_NAMES: [&str; 6] = ["fx", "fy", "fz", "mx", "my", "mz"];
