//! Elements the model does not draw: edge ties and frame-to-wall joints.

use std::collections::HashMap;

use crate::axes;
use crate::elements::{edge, wall_joint};
use crate::model::{coords, Id, Model, ShellType};
use crate::structure::frame_el::Elem;
use crate::structure::shell_el::ShellEl;
use crate::structure::simplified_wall_el::SimplifiedWallEl;

/// A joint tied to an area's edge by hidden beams (see `elements::edge`).
#[derive(Clone)]
pub(crate) struct EdgeTie {
    /// The edge's two joints, then the tied joint.
    pub(crate) nodes: [usize; 3],
    /// Global stiffness at the three joints (18 x 18, row-major).
    pub(crate) k: Vec<f64>,
}

/// A rotational spring at a wall-quad corner a frame meets (see `elements::wall_joint`).
#[derive(Clone)]
pub(crate) struct WallJoint {
    pub(crate) nodes: [usize; 2],
    /// Global stiffness at the two joints (12 x 12, row-major).
    pub(crate) k: Vec<f64>,
    /// The area of the spring (its forces count with the area's in pier and spandrel forces).
    pub(crate) area: usize,
}

/// Builds one edge tie for edge constraint `ec` on area `a` (possibly with a changed section).
pub(crate) fn edge_tie_for(
    model: &Model,
    ec: &crate::model::EdgeConstraint,
    a: &crate::model::Area,
    node_index: &HashMap<&Id, usize>,
) -> EdgeTie {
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
}

/// The edge ties of the model's edge constraints, in their order.
pub(crate) fn edge_ties(model: &Model, node_index: &HashMap<&Id, usize>) -> Vec<EdgeTie> {
    // Edge constraints: joints tied to an area's edge by hidden beams (see `elements::edge`).
    let areas_by_id: HashMap<&Id, &crate::model::Area> =
        model.areas.iter().rev().map(|a| (&a.id, a)).collect();
    model
        .edge_constraints
        .iter()
        .map(|ec| edge_tie_for(model, ec, areas_by_id[&ec.area], node_index))
        .collect()
}

/// Builds the frame-to-wall corner springs for one wall quad `a` (possibly with a changed section).
pub(crate) fn wall_joints_for(
    model: &Model,
    ai: usize,
    a: &crate::model::Area,
    nodes: &[usize],
    framed: impl Fn(usize) -> bool,
) -> Vec<WallJoint> {
    if nodes.len() != 4 || !nodes.iter().any(|&n| framed(n)) {
        return Vec::new();
    }
    let p: [[f64; 3]; 4] = std::array::from_fn(|k| coords(&model.nodes[nodes[k]]));
    let normal = axes::area_axes(&p, 0.0)[2];
    let slope = normal[2].abs().clamp(0.0, 1.0).acos().to_degrees();
    // Walls only (the floor/wall angle rule, the model's limit: 20 degrees by default).
    if slope < model.wall_slope() - 1e-9 {
        return Vec::new();
    }
    let sec = model.area_section(&a.section).expect("validated");
    let (mat_id, t) = sec.analysed();
    let mat = model.material(mat_id).expect("validated");
    let flags = std::array::from_fn(|k| framed(nodes[k]));
    // The spring follows the wall's membrane modifiers: the smallest of f11, f22, f12.
    let fm = model.area_modifiers(a);
    // An orthotropic wall: e1 whatever its material axes.
    let e = mat.e * fm.f11.min(fm.f22).min(fm.f12);
    wall_joint::springs(&p, e, t, flags)
        .into_iter()
        .map(|(j, k, kk)| WallJoint {
            nodes: [nodes[j], nodes[k]],
            k: kk,
            area: ai,
        })
        .collect()
}

/// The frame-to-wall joints: the springs of each wall quad, shells first then simplified walls.
pub(crate) fn wall_joints(
    model: &Model,
    elems: &[Elem],
    shells: &[ShellEl],
    simplified_walls: &[SimplifiedWallEl],
    edges: &[EdgeTie],
) -> Vec<WallJoint> {
    let n_nodes = model.nodes.len();
    if model.drilling_stiffness == crate::model::DrillingStiffness::Off {
        return Vec::new();
    }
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
    for sh in shells {
        wall_springs.extend(wall_joints_for(
            model,
            sh.area,
            &model.areas[sh.area],
            &sh.nodes,
            |n| framed[n],
        ));
    }
    for sw in simplified_walls {
        wall_springs.extend(wall_joints_for(
            model,
            sw.area,
            &model.areas[sw.area],
            &sw.nodes,
            |n| framed[n],
        ));
    }
    wall_springs
}

#[cfg(test)]
mod tests {
    use crate::model::Model;
    use crate::structure::Structure;

    #[test]
    fn simplified_wall_gets_same_corner_springs_and_order_as_shell_wall() {
        let make = |extra: &str| {
            let json = format!(
                r#"{{
                    "materials": [{{"id": "C", "E": 30e6, "nu": 0.2}}],
                    "sections": [{{"id": "B", "A": 0.12, "I22": 0.001, "I33": 0.002, "J": 0.0005}}],
                    "area_sections": [{{"id": "W", "type": "shell-thin", "material": "C", "thickness": 0.25}}],
                    "nodes": [
                        {{"id": "1", "x": 0.0, "y": 0.0, "z": 0.0}},
                        {{"id": "2", "x": 2.0, "y": 0.0, "z": 0.0}},
                        {{"id": "3", "x": 2.0, "y": 0.0, "z": 3.0}},
                        {{"id": "4", "x": 0.0, "y": 0.0, "z": 3.0}},
                        {{"id": "5", "x": 5.0, "y": 0.0, "z": 3.0}}
                    ],
                    "frames": [{{"id": "BM", "type": "frame", "nodes": ["3", "5"], "material": "C", "section": "B"}}],
                    "areas": [{{"id": "W1", "nodes": ["1", "2", "3", "4"], "section": "W"}}],
                    "supports": [
                        {{"node": "1", "fix": "fixed"}},
                        {{"node": "2", "fix": "fixed"}},
                        {{"node": "5", "fix": "pinned"}}
                    ],
                    "load_cases": [{{"id": "L", "node_loads": [{{"node": "3", "fz": -10.0}}]}}]
                    {extra}
                }}"#
            );
            let m = Model::from_json(&json).unwrap();
            let (s, _) = Structure::build(
                &m,
                &Default::default(),
                &mut Vec::new(),
                &mut crate::timing::Clock::new(),
            )
            .unwrap();
            s.wall_joints
        };
        let shell_wj = make("");
        let simp_wj = make(r#", "version": 5, "wall_element": "simplified""#);
        assert!(!shell_wj.is_empty());
        assert_eq!(shell_wj.len(), simp_wj.len());
        for (a, b) in shell_wj.iter().zip(&simp_wj) {
            assert_eq!(a.nodes, b.nodes);
            assert_eq!(a.area, b.area);
            assert_eq!(a.k, b.k);
        }
    }
}
