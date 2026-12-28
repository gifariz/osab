use crate::model::{is_one, is_zero, one, Id};
use serde::{Deserialize, Serialize};

/// Section properties, with the usual names: I33 = bending about local 3 (major for a beam),
/// I22 = bending about local 2, I23 = product of inertia (∫ x2 x3 dA, 0 for a section symmetric about
/// either axis), As2/As3 = shear areas (0 or missing = no shear deformation). A section with a `shape`
/// gets all of these from it in the mesh step (`osab_mesh::section`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct Section {
    pub id: Id,
    #[serde(default)]
    pub A: f64,
    #[serde(default)]
    pub I22: f64,
    #[serde(default)]
    pub I33: f64,
    #[serde(default)]
    pub J: f64,
    #[serde(default)]
    pub As2: f64,
    #[serde(default)]
    pub As3: f64,
    /// Section property modifiers; times the frame object's own.
    #[serde(default, skip_serializing_if = "FrameModifiers::is_one")]
    pub modifiers: FrameModifiers,
    /// Overall depth along local 2 (t3) and width along local 3 (t2), for automatic end
    /// offsets; missing = 0 (no automatic offset from this section).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<f64>,
    /// Product of inertia about local 2 and 3: bending couples the two planes (an angle pushed along
    /// one leg also moves along the other); the member bends about its principal axes.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub I23: f64,
    /// Where the centroid lies from the middle of the section's box (depth x width), along local 2 and
    /// 3: places the cardinal points of insertion points. Missing = the middle (symmetric sections).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub centroid_offset: Option<[f64; 2]>,
    /// Where the shear centre lies from the middle of the box (cardinal point 11). It changes nothing
    /// else: members bend and twist about the centroid. Missing = the centroid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shear_centre_offset: Option<[f64; 2]>,
    /// Self weight per unit length (force / length), for a section of two materials (each counts with
    /// its own area and weight); missing = the frame's material weight x A.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub self_weight: Option<f64>,
    /// The shape the section was made from (`osab_mesh::section::Shape`); the mesh step fills in the
    /// numbers above from it. The solver reads the shape only for the notional size.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shape: Option<serde_json::Value>,
    /// *Include automatic stiff zone* (column sections): the mesh step adds a Stiff area in the floor at
    /// the top of each vertical frame with this section, the section's box (docs/elements/STIFF_ZONE.md).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub stiff_zone: bool,
    /// Bars of a concrete beam in cracked load cases (with the cracking settings' `crack_beams`): the
    /// depths of the top and bottom bars' centres from their faces and their areas; missing = none (the
    /// settings' `beam_cover` at both faces and the least tension bars only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beam_bars: Option<crate::model::cracking::BeamBars>,
    /// A nonprismatic section: its segments (it then has no A, I, J or shear areas of its own).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub nonprismatic: Option<Nonprismatic>,
    /// Twice the concrete area over the perimeter in contact with the air, for creep and shrinkage; missing = from
    /// a rectangular or round `shape`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notional_size: Option<f64>,
    /// The bars that hold back the creep and shrinkage of a column or an inclined member along it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reinforcement: Option<Reinforcement>,
}

/// A nonprismatic frame section: segments along the clear
/// length, each from a start section (nearer joint i) to an end section, both ordinary sections. It has
/// no properties of its own (its own modifiers have no effect; the start and end sections' do).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Nonprismatic {
    pub segments: Vec<NonprismaticSegment>,
}

/// One segment: its sections at its two ends, its length (`length`: absolute; `var_length`: a share of
/// the clear length left by the absolute ones) and how the bending stiffness varies along it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NonprismaticSegment {
    pub start: Id,
    pub end: Id,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub length: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub var_length: Option<f64>,
    #[serde(default)]
    pub ei33: Variation,
    #[serde(default)]
    pub ei22: Variation,
}

/// How a bending stiffness varies along a segment: its 1st, 2nd or 3rd root varies linearly.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Variation {
    #[default]
    Linear,
    Parabolic,
    Cubic,
}

impl Variation {
    pub fn power(self) -> u8 {
        match self {
            Variation::Linear => 1,
            Variation::Parabolic => 2,
            Variation::Cubic => 3,
        }
    }
}

/// The part of a nonprismatic object's variation a piece of it carries (the mesh step's split): from
/// `from` (at its joint i) to `to` (at joint j), shares of the object's clear length `length` (0: this
/// frame's own clear length); `from` > `to` runs the variation backwards (a frame reversed to the end
/// order). A frame without it carries the whole variation over its own clear length.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NonprismaticPart {
    pub from: f64,
    pub to: f64,
    pub length: f64,
}

/// Frame property modifiers (*Assign > Frame > Property Modifiers*, and on frame sections):
/// factors on A, As2, As3, J, I22, I33, mass and weight; missing = 1. A frame uses its section's
/// modifiers times its own (the two multiply).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct FrameModifiers {
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub A: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub As2: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub As3: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub J: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub I22: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub I33: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub mass: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub weight: f64,
}

impl Default for FrameModifiers {
    fn default() -> Self {
        Self::from_array([1.0; 8])
    }
}

impl FrameModifiers {
    /// Names in the usual order (also the order of [`FrameModifiers::as_array`]).
    pub const NAMES: [&'static str; 8] = ["A", "As2", "As3", "J", "I22", "I33", "mass", "weight"];

    pub fn as_array(&self) -> [f64; 8] {
        [
            self.A,
            self.As2,
            self.As3,
            self.J,
            self.I22,
            self.I33,
            self.mass,
            self.weight,
        ]
    }

    pub fn from_array(v: [f64; 8]) -> Self {
        FrameModifiers {
            A: v[0],
            As2: v[1],
            As3: v[2],
            J: v[3],
            I22: v[4],
            I33: v[5],
            mass: v[6],
            weight: v[7],
        }
    }

    pub fn is_one(&self) -> bool {
        self.as_array() == [1.0; 8]
    }

    /// These modifiers times `other`, value by value.
    pub fn times(&self, other: &Self) -> Self {
        let (a, b) = (self.as_array(), other.as_array());
        Self::from_array(std::array::from_fn(|k| a[k] * b[k]))
    }
}

/// Shell property modifiers (*Assign > Shell > Property Modifiers*, and on area sections):
/// factors on the membrane (f11, f22, f12), bending (m11, m22, m12) and transverse shear (v13, v23)
/// stiffness, mass and weight; missing = 1. An area uses its section's modifiers times its own. How they
/// act inside the shell element: each scales its
/// own term of the constitutive matrix, the Poisson coupling gets the square root of the two direct
/// factors (sqrt(f11 f22), sqrt(m11 m22)), and f12 also scales the membrane's drilling stiffness.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct AreaModifiers {
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub f11: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub f22: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub f12: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub m11: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub m22: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub m12: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub v13: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub v23: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub mass: f64,
    #[serde(default = "one", skip_serializing_if = "is_one")]
    pub weight: f64,
}

impl Default for AreaModifiers {
    fn default() -> Self {
        Self::from_array([1.0; 10])
    }
}

impl AreaModifiers {
    /// Names in the usual order (also the order of [`AreaModifiers::as_array`]).
    pub const NAMES: [&'static str; 10] = [
        "f11", "f22", "f12", "m11", "m22", "m12", "v13", "v23", "mass", "weight",
    ];

    /// What the Stiff slab type uses in place of the section's modifiers (docs/elements/STIFF_AREA.md):
    /// bending x 100, no mass, no weight.
    pub const STIFF: AreaModifiers = AreaModifiers {
        f11: 1.0,
        f22: 1.0,
        f12: 1.0,
        m11: 100.0,
        m22: 100.0,
        m12: 100.0,
        v13: 1.0,
        v23: 1.0,
        mass: 0.0,
        weight: 0.0,
    };

    pub fn as_array(&self) -> [f64; 10] {
        [
            self.f11,
            self.f22,
            self.f12,
            self.m11,
            self.m22,
            self.m12,
            self.v13,
            self.v23,
            self.mass,
            self.weight,
        ]
    }

    pub fn from_array(v: [f64; 10]) -> Self {
        let [f11, f22, f12, m11, m22, m12, v13, v23, mass, weight] = v;
        AreaModifiers {
            f11,
            f22,
            f12,
            m11,
            m22,
            m12,
            v13,
            v23,
            mass,
            weight,
        }
    }

    pub fn is_one(&self) -> bool {
        self.as_array() == [1.0; 10]
    }

    /// These modifiers times `other`, value by value.
    pub fn times(&self, other: &Self) -> Self {
        let (a, b) = (self.as_array(), other.as_array());
        Self::from_array(std::array::from_fn(|k| a[k] * b[k]))
    }

    /// The eight stiffness factors f11 f22 f12 m11 m22 m12 v13 v23, as the shell elements take them.
    pub fn stiffness(&self) -> [f64; 8] {
        let a = self.as_array();
        std::array::from_fn(|k| a[k])
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Reinforcement {
    /// All bars together; missing = 1 % of the section's area.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<f64>,
    /// The bars' modulus; missing = 29,000 ksi.
    #[serde(rename = "E", default, skip_serializing_if = "Option::is_none")]
    pub e: Option<f64>,
    /// Fields that are not known: refused by the checks.
    #[serde(flatten)]
    pub other: serde_json::Map<String, serde_json::Value>,
}
impl Section {
    /// Twice the gross area divided by the exposed perimeter.
    pub fn notional(&self) -> Option<f64> {
        if self.notional_size.is_some() {
            return self.notional_size;
        }
        let shape = self.shape.as_ref()?;
        let dim = |k: &str| shape.get(k)?.as_f64().filter(|x| *x > 0.);
        match shape.get("type")?.as_str()? {
            "rectangle" => {
                let (d, w) = (dim("depth")?, dim("width")?);
                Some(d * w / (d + w))
            }
            "circle" => Some(dim("diameter")? / 2.),
            _ => None,
        }
    }
}
