//! Elements the model does not draw: edge ties and frame-to-wall joints.

use std::collections::HashMap;

use crate::axes;
use crate::elements::{edge, wall_joint};
use crate::model::{coords, Id, Model, ShellType};
use crate::structure::frame_el::Elem;
use crate::structure::shell_el::ShellEl;

/// A joint tied to an area's edge by hidden beams (see `elements::edge`).
pub(crate) struct EdgeTie {
    /// The edge's two joints, then the tied joint.
    pub(crate) nodes: [usize; 3],
    /// Global stiffness at the three joints (18 x 18, row-major).
    pub(crate) k: Vec<f64>,
}

/// A rotational spring at a wall-quad corner a frame meets (see `elements::wall_joint`).
pub(crate) struct WallJoint {
    pub(crate) nodes: [usize; 2],
    /// Global stiffness at the two joints (12 x 12, row-major).
    pub(crate) k: Vec<f64>,
    /// The area of the spring (its forces count with the area's in pier and spandrel forces).
    pub(crate) area: usize,
}

/// The edge ties of the model's edge constraints, in their order.
pub(crate) fn edge_ties(model: &Model, node_index: &HashMap<&Id, usize>) -> Vec<EdgeTie> {
    // Edge constraints: joints tied to an area's edge by hidden beams (see `elements::edge`).
    let areas_by_id: HashMap<&Id, &crate::model::Area> =
        model.areas.iter().rev().map(|a| (&a.id, a)).collect();
    let edges: Vec<EdgeTie> = model
        .edge_constraints
        .iter()
        .map(|ec| {
            let a = areas_by_id[&ec.area];
            let pts: Vec<[f64; 3]> = a
                .nodes
                .iter()
                .map(|id| coords(&model.nodes[node_index[id]]))
                .collect();
            let ids = [
                node_index[&ec.edge[0]],
                node_index[&ec.edge[1]],
                node_index[&ec.node],
            ];
            let [pa, pb, pm] = ids.map(|n| coords(&model.nodes[n]));
            let sec = model.area_section(&a.section).expect("validated");
            let (mat_id, t) = sec.analysed();
            let mat = model.material(mat_id).expect("validated");
            let normal = axes::area_axes(&pts, 0.0)[2];
            let w = edge::width(&pts, pa, pb);
            EdgeTie {
                nodes: ids,
                k: edge::stiffness(
                    pa,
                    pb,
                    pm,
                    normal,
                    mat.e,
                    t,
                    w,
                    sec.kind != ShellType::Membrane,
                ),
            }
        })
        .collect();
    edges
}

/// The frame-to-wall joints: the springs of each wall quad in the areas' order.
pub(crate) fn wall_joints(
    model: &Model,
    elems: &[Elem],
    shells: &[ShellEl],
    edges: &[EdgeTie],
) -> Vec<WallJoint> {
    let n_nodes = model.nodes.len();
    // Frame-to-wall joints: a rotational spring at every wall-quad corner a frame meets (see
    // `elements::wall_joint`). Edge constraints act as hidden frames, so their joints count too.
    let mut framed = vec![false; n_nodes];
    for el in elems {
        framed[el.nodes[0]] = true;
        framed[el.nodes[1]] = true;
    }
    for tie in edges {
        for &n in &tie.nodes {
            framed[n] = true;
        }
    }
    let mut wall_springs: Vec<WallJoint> = Vec::new();
    for (ai, (sh, a)) in shells.iter().zip(&model.areas).enumerate() {
        if sh.nodes.len() != 4 || !sh.nodes.iter().any(|&n| framed[n]) {
            continue;
        }
        let p: [[f64; 3]; 4] = std::array::from_fn(|k| coords(&model.nodes[sh.nodes[k]]));
        let normal = axes::area_axes(&p, 0.0)[2];
        let slope = normal[2].abs().clamp(0.0, 1.0).acos().to_degrees();
        // Walls only (the floor/wall angle rule, the model's limit: 20 degrees by default).
        if slope < model.wall_slope() - 1e-9 {
            continue;
        }
        let sec = model.area_section(&a.section).expect("validated");
        let (mat_id, t) = sec.analysed();
        let mat = model.material(mat_id).expect("validated");
        let flags = std::array::from_fn(|k| framed[sh.nodes[k]]);
        // The spring follows the wall's membrane modifiers: the smallest of f11, f22, f12
        // (measured, checks/wall_joint_probe.py group M).
        let fm = model.area_modifiers(a);
        // An orthotropic wall: e1 whatever its material axes (measured, B79 WJ0 and WJ90).
        let e = mat.e * fm.f11.min(fm.f22).min(fm.f12);
        for (j, k, kk) in wall_joint::springs(&p, e, t, flags) {
            wall_springs.push(WallJoint {
                nodes: [sh.nodes[j], sh.nodes[k]],
                k: kk,
                area: ai,
            });
        }
    }
    wall_springs
}
