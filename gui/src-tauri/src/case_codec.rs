//! A case's values as binary for the window: the parts that are the same in every case (joint ids,
//! frame and shell ids, nodes, lengths, axes) are sent once with the summary as the run's [`Geometry`],
//! and each case is just its numbers, 8-byte floats with no text to parse. The window puts them back
//! into the same objects (`gui/src/ipc/resultCases.ts`). A case whose objects differ from the geometry
//! goes as JSON instead.
//!
//! Bytes: `OWB1` and 4 zero bytes, then the floats (little-endian): every displacement (UX..RZ of each
//! joint in the geometry's order), every reaction (FX..MZ), each frame's station count and its stations
//! (x, P, V2, V3, T, M2, M3, ux, uy, uz), the same for each link, each shell corner's forces (F11..V23),
//! each joint drift (X, Y).
//! Or `OWJ1`, 4 zero bytes and the case as JSON.
//!
//! A mode's shape goes the same way: `OWB1` and UX..RZ of each joint in the order of the summary's modal
//! `joints`, or `OWJ1` and the shape as JSON when its joints are others.

use osab_solver::results::{CaseResults, ElementResults};
use osab_solver::Id;
use serde::Serialize;

pub const BINARY: &[u8; 8] = b"OWB1\0\0\0\0";
pub const JSON: &[u8; 8] = b"OWJ1\0\0\0\0";

/// A frame or link as every case has it.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ElementGeometry {
    element: Id,
    nodes: [Id; 2],
    length: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    offsets: Option<[f64; 2]>,
    axes: [[f64; 3]; 3],
}

/// A shell element as every case has it, with the joint of each corner.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct ShellGeometry {
    element: Id,
    area: Id,
    nodes: Vec<Id>,
    axes: [[f64; 3]; 3],
    corners: Vec<Id>,
}

/// A joint drift's joints as every case has them.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DriftGeometry {
    story: String,
    node: Id,
    below: Id,
}

/// The objects of a run's cases, in their order.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Geometry {
    displacements: Vec<Id>,
    reactions: Vec<Id>,
    frames: Vec<ElementGeometry>,
    links: Vec<ElementGeometry>,
    shells: Vec<ShellGeometry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    joint_drifts: Vec<DriftGeometry>,
}

fn element(e: &ElementResults) -> ElementGeometry {
    ElementGeometry {
        element: e.element.clone(),
        nodes: e.nodes.clone(),
        length: e.length,
        offsets: (e.offsets != [0.0, 0.0]).then_some(e.offsets),
        axes: e.axes,
    }
}

impl Geometry {
    /// Only the joints, in the results folder's order: results without a load case (a history case's maximum and
    /// minimum only) still give each saved step's displacements in this order.
    pub fn joints(ids: Vec<String>) -> Geometry {
        Geometry {
            displacements: ids.into_iter().map(Id).collect(),
            ..Geometry::default()
        }
    }

    pub fn of(c: &CaseResults) -> Geometry {
        Geometry {
            displacements: c.displacements.iter().map(|d| d.node.clone()).collect(),
            reactions: c.reactions.iter().map(|r| r.node.clone()).collect(),
            frames: c.frames.iter().map(element).collect(),
            links: c.links.iter().map(element).collect(),
            shells: c
                .shells
                .iter()
                .map(|s| ShellGeometry {
                    element: s.element.clone(),
                    area: s.area.clone(),
                    nodes: s.nodes.clone(),
                    axes: s.axes,
                    corners: s.corners.iter().map(|c| c.node.clone()).collect(),
                })
                .collect(),
            joint_drifts: c
                .joint_drifts
                .iter()
                .map(|d| DriftGeometry {
                    story: d.story.clone(),
                    node: d.node.clone(),
                    below: d.below.clone(),
                })
                .collect(),
        }
    }
}
