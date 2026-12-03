use crate::model::{is_zero, Id};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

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
}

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
