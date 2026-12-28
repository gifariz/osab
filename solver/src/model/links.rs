use crate::model::{is_zero, HingeDirection, Id, StaticStop};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// One resolved fiber of a mesh-lowered `fiber-frame` hinge link (H1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkFiber {
    pub y: f64,
    pub z: f64,
    pub area: f64,
    pub material: Id,
    #[serde(default, skip_serializing_if = "crate::model::is_false")]
    pub steel: bool,
}

/// Resolved `fiber-frame` hinge data carried on a mesh-generated `~hingeN` link property (H1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LinkFiberHinge {
    pub length: f64,
    pub actions: Vec<HingeDirection>,
    pub fibers: Vec<LinkFiber>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkKind {
    /// The two joints move as one rigid body (all six DOFs).
    Rigid,
    /// Six internal springs in the link's local axes (its `property`): each direction fixed (zero
    /// deformation, an exact constraint), a linear spring, or free.
    Linear,
}

/// A link between two joints. End i/j follow the same end-order rule as frames.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Link {
    pub id: Id,
    #[serde(rename = "type")]
    pub kind: LinkKind,
    pub nodes: [Id; 2],
    /// The link property of a linear link.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub property: Option<Id>,
    /// Rotation of local axes 2 and 3 about 1 (degrees), as for frames.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub angle: f64,
    /// Direction of local axis 1 for a zero-length link (ends at the same point): allowed and required
    /// then and only then.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<[f64; 3]>,
}

/// The six internal deformations of a link, in its local axes.
pub const LINK_DIRECTIONS: [&str; 6] = ["U1", "U2", "U3", "R1", "R2", "R3"];

/// A linear link property. Each direction (`U1`, `U2`, `U3`, `R1`, `R2`, `R3`) is fixed (listed in
/// `fixed`), a spring (`stiffness`), or free (neither). The shear deformations U2 and U3 are measured
/// at `dj2` and `dj3` from end j.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LinkProperty {
    pub id: Id,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixed: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub stiffness: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub dj2: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub dj3: f64,
    /// Laws by direction for nonlinear static cases: gap, hook and multilinear elastic on U1 only, plastic on
    /// any direction; the linear cases use the direction's `stiffness` (0 when missing). Missing = none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub nonlinear: BTreeMap<String, LinkLaw>,
    /// Mesh-lowered `fiber-frame` P-M2-M3 / P-M3 hinge definition (H1); omitted for all other links.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fiber_hinge: Option<LinkFiberHinge>,
}

/// The kind of a link law.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LawKind {
    /// Resists closing beyond the opening: force -k (-d - opening) once -d > opening, else 0.
    Gap,
    /// Resists opening beyond the opening: force k (d - opening) once d > opening, else 0.
    Hook,
    /// Multilinear elastic: the force on the deformation along the points, the same curve both ways (file
    /// format 3).
    Multilinear,
    /// Plastic: a backbone (the points) and a hysteresis rule, with memory (file format 5).
    Plastic,
}

/// What a plastic law does off its backbone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Hysteresis {
    Kinematic,
    Isotropic,
    Takeda,
    Pivot,
}

/// A pivot rule's numbers: unloading toward alpha1 (from a positive force) or alpha2 times the other side's
/// first point, reloading through beta1 (positive) or beta2 times the new side's first point; `eta` is read
/// and only 0 taken.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PivotParams {
    pub alpha1: f64,
    pub alpha2: f64,
    pub beta1: f64,
    pub beta2: f64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub eta: f64,
}

/// A law on one link direction. A gap or hook: its stiffness once engaged and the free movement before it
/// engages (`opening`, 0 or more). A multilinear elastic law: its points (deformation, force), deformations
/// strictly increasing, one at (0, 0); the end segments go on beyond the first and last points. A plastic
/// law: its backbone's points (the same rules, both signs) and `hysteresis` (`pivot` with its numbers).
///
/// Written as read: a gap or hook as `law`, `stiffness`, `opening`; a multilinear law as `law`, `points`; a
/// plastic law as `law`, `hysteresis`, `pivot` (when given), `points`.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct LinkLaw {
    pub law: LawKind,
    #[serde(default)]
    pub stiffness: f64,
    #[serde(default)]
    pub opening: f64,
    #[serde(default)]
    pub points: Vec<[f64; 2]>,
    #[serde(default)]
    pub hysteresis: Option<Hysteresis>,
    #[serde(default)]
    pub pivot: Option<PivotParams>,
    /// Signed total deformations where a static case stops on an outward move (mesh-made hinge links
    /// with a vertical drop at C or `beyond_last: "zero"` at E; empty for user plastic links).
    #[serde(default)]
    pub static_stops: Vec<StaticStop>,
    /// Deformation limits by limit-state name (plastic laws only; length on U1-U3, rotation on R1-R3).
    #[serde(default)]
    pub limits: BTreeMap<String, f64>,
}

impl Serialize for LinkLaw {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        if self.law == LawKind::Plastic {
            let mut st = s.serialize_struct("LinkLaw", 7)?;
            st.serialize_field("law", &self.law)?;
            if self.stiffness != 0.0 {
                st.serialize_field("stiffness", &self.stiffness)?;
            }
            st.serialize_field("hysteresis", &self.hysteresis)?;
            if let Some(p) = &self.pivot {
                st.serialize_field("pivot", p)?;
            }
            st.serialize_field("points", &self.points)?;
            if !self.static_stops.is_empty() {
                st.serialize_field("static_stops", &self.static_stops)?;
            }
            if !self.limits.is_empty() {
                st.serialize_field("limits", &self.limits)?;
            }
            st.end()
        } else if self.law == LawKind::Multilinear {
            let mut st = s.serialize_struct("LinkLaw", 2)?;
            st.serialize_field("law", &self.law)?;
            st.serialize_field("points", &self.points)?;
            st.end()
        } else {
            let mut st = s.serialize_struct("LinkLaw", 3)?;
            st.serialize_field("law", &self.law)?;
            st.serialize_field("stiffness", &self.stiffness)?;
            st.serialize_field("opening", &self.opening)?;
            st.end()
        }
    }
}

/// The link directions that take a gap, hook or multilinear law in this version (a plastic law: any).
pub const LAW_DIRECTIONS: [&str; 1] = ["U1"];

impl LinkProperty {
    /// Fixed directions and spring stiffnesses (0 when free), in the order U1, U2, U3, R1, R2, R3.
    pub fn directions(&self) -> ([bool; 6], [f64; 6]) {
        let at = |name: &str| LINK_DIRECTIONS.iter().position(|d| *d == name);
        let mut fixed = [false; 6];
        for d in self.fixed.iter().filter_map(|n| at(n)) {
            fixed[d] = true;
        }
        let mut k = [0.0; 6];
        for (n, v) in &self.stiffness {
            if let Some(d) = at(n) {
                k[d] = *v;
            }
        }
        (fixed, k)
    }
}
