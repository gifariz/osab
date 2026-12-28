//! Springs at the joints: joint springs, and line and area springs lumped at the elements' joints.

use std::collections::HashMap;

use crate::axes;
use crate::dof::NDF;
use crate::model::{coords, Id, Model, OneSided, DOF_NAMES};
use crate::structure::frame_el::Elem;
use crate::structure::shell_el::ShellEl;
use crate::structure::simplified_slab_el::SimplifiedSlabEl;
use crate::structure::simplified_wall_el::SimplifiedWallEl;

/// The element supplying a spring share, independent of its joint.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Spring {
    Point,
    Line(usize),
    Area(usize),
}

/// The springs at each joint, in global axes.
pub(crate) struct JointSprings {
    /// Each joint's own springs (UX to RZ).
    pub(crate) spring: Vec<[f64; NDF]>,
    /// The line and area springs lumped at each joint (6 x 6).
    pub(crate) spread: Vec<[[f64; NDF]; NDF]>,
    /// The joints that have any line or area spring.
    pub(crate) has_spread: Vec<bool>,
}

impl JointSprings {
    /// The model's springs at its joints; notes the joint springs on DOFs a support or a plane model holds.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        model: &Model,
        node_index: &HashMap<&Id, usize>,
        frames: &[Elem],
        shells: &[ShellEl],
        simplified_walls: &[SimplifiedWallEl],
        simplified_slabs: &[SimplifiedSlabEl],
        user_restrained: &[bool],
        notes: &mut Vec<String>,
    ) -> JointSprings {
        let n_nodes = model.nodes.len();
        let inactive = model.dimension.inactive();
        let mut spring = vec![[0.0f64; NDF]; n_nodes];
        for s in &model.springs {
            spring[node_index[&s.node]] = s.as_array();
        }
        let mut idle = Vec::new();
        for s in &model.springs {
            let n = node_index[&s.node];
            for d in 0..NDF {
                let held = user_restrained[n * NDF + d] || inactive.contains(&d);
                if spring[n][d] > 0.0 && held {
                    idle.push(format!("{}:{}", s.node, DOF_NAMES[d]));
                }
            }
        }
        if !idle.is_empty() {
            notes.push(format!(
                "Springs on restrained DOFs have no effect: {}",
                idle.join(", ")
            ));
        }

        // Line and area springs, lumped at the joints of each element (see `each_spread`).
        let mut spread = vec![[[0.0f64; NDF]; NDF]; n_nodes];
        each_spread(
            model,
            frames,
            shells,
            simplified_walls,
            simplified_slabs,
            |n, k, e, rot, _, _, _| {
                let o = if rot { 3 } else { 0 };
                for r in 0..3 {
                    for c in 0..3 {
                        spread[n][o + r][o + c] += k * e[r] * e[c];
                    }
                }
            },
        );
        let has_spread: Vec<bool> = spread
            .iter()
            .map(|m| m.iter().flatten().any(|v| *v != 0.0))
            .collect();
        JointSprings {
            spring,
            spread,
            has_spread,
        }
    }
}

/// Visits every line and area spring share at a joint, in the order the springs are lumped: frame by frame
/// (each end: U1, U2, U3 along the frame's axes, then R1 about its axis) and area by area (each corner: U1,
/// U2, U3 along the area's axes). A frame end gets the stiffness times half the element's length, a shell
/// corner times its share of the element (the integral of its shape function, as a uniform area load is
/// shared). `visit(joint, stiffness, axis, rotation, one-sided, source, direction)`: the share is k e eᵀ on the joint's
/// translations (or rotations); `one-sided` is the direction's sense in nonlinear static cases, if any. No
/// coupling between joints.
pub(crate) fn each_spread(
    model: &Model,
    frames: &[Elem],
    shells: &[ShellEl],
    simplified_walls: &[SimplifiedWallEl],
    simplified_slabs: &[SimplifiedSlabEl],
    mut visit: impl FnMut(usize, f64, [f64; 3], bool, Option<OneSided>, Spring, usize),
) {
    for (i, (f, el)) in model.frames.iter().zip(frames).enumerate() {
        let Some(p) = f
            .line_spring
            .as_ref()
            .and_then(|id| model.line_spring_props.iter().find(|x| &x.id == id))
        else {
            continue;
        };
        let (a, b) = (
            coords(&model.nodes[el.nodes[0]]),
            coords(&model.nodes[el.nodes[1]]),
        );
        let d = axes::sub(b, a);
        let half = 0.5 * axes::dot(d, d).sqrt();
        let ax = axes::local_axes(a, b, f.angle);
        let sided = ["u1", "u2", "u3"].map(|name| p.one_sided.get(name).copied());
        for &n in &el.nodes {
            for (axis, ((k, e), s)) in [p.u1, p.u2, p.u3]
                .into_iter()
                .zip(ax)
                .zip(sided)
                .enumerate()
            {
                visit(n, k * half, e, false, s, Spring::Line(i), axis);
            }
            visit(n, p.r1 * half, ax[0], true, None, Spring::Line(i), 3);
        }
    }
    for sh in shells {
        let a = &model.areas[sh.area];
        let Some(p) = a
            .area_spring
            .as_ref()
            .and_then(|id| model.area_spring_props.iter().find(|x| &x.id == id))
        else {
            continue;
        };
        let shares = sh.shell.area_load([0.0, 0.0, 1.0]);
        let sided = ["u1", "u2", "u3"].map(|name| p.one_sided.get(name).copied());
        for (&n, w) in sh.nodes.iter().zip(&shares) {
            for (axis, ((k, e), s)) in [p.u1, p.u2, p.u3]
                .into_iter()
                .zip(sh.shell.axes)
                .zip(sided)
                .enumerate()
            {
                visit(n, k * w[2], e, false, s, Spring::Area(sh.area), axis);
            }
        }
    }
    for sw in simplified_walls {
        let a = &model.areas[sw.area];
        let Some(p) = a
            .area_spring
            .as_ref()
            .and_then(|id| model.area_spring_props.iter().find(|x| &x.id == id))
        else {
            continue;
        };
        let shares = sw.wall.area_load([0.0, 0.0, 1.0]);
        let sided = ["u1", "u2", "u3"].map(|name| p.one_sided.get(name).copied());
        for (&n, w) in sw.nodes.iter().zip(&shares) {
            for (axis, ((k, e), s)) in [p.u1, p.u2, p.u3]
                .into_iter()
                .zip(sw.wall.axes)
                .zip(sided)
                .enumerate()
            {
                visit(n, k * w[2], e, false, s, Spring::Area(sw.area), axis);
            }
        }
    }
    for ss in simplified_slabs {
        let a = &model.areas[ss.area];
        let Some(p) = a
            .area_spring
            .as_ref()
            .and_then(|id| model.area_spring_props.iter().find(|x| &x.id == id))
        else {
            continue;
        };
        let shares = ss.slab.area_load([0.0, 0.0, 1.0]);
        let sided = ["u1", "u2", "u3"].map(|name| p.one_sided.get(name).copied());
        for (&n, w) in ss.nodes.iter().zip(&shares) {
            for (axis, ((k, e), s)) in [p.u1, p.u2, p.u3]
                .into_iter()
                .zip(ss.slab.axes)
                .zip(sided)
                .enumerate()
            {
                visit(n, k * w[2], e, false, s, Spring::Area(ss.area), axis);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::structure::Structure;

    #[test]
    fn simplified_slab_gets_same_joint_springs_and_order_as_shell_slab() {
        let make = |extra: &str| {
            let json = format!(
                r#"{{
                    "units": {{"force": "kN", "length": "m"}},
                    "mesh": "off",
                    "drilling_stiffness": "off",
                    "materials": [{{"id": "C", "E": 30000000.0, "nu": 0.2}}],
                    "sections": [{{"id": "B", "A": 0.12, "I22": 0.0009, "I33": 0.0016, "J": 0.0005}}],
                    "area_sections": [{{"id": "S", "type": "shell-thin", "thickness": 0.25, "material": "C"}}],
                    "area_spring_props": [{{"id": "SOIL", "u1": 500.0, "u2": 500.0, "u3": 10000.0}}],
                    "line_spring_props": [{{"id": "BEAM_S", "u3": 2000.0}}],
                    "nodes": [
                        {{"id": "1", "x": 0.0, "y": 0.0, "z": 0.0}},
                        {{"id": "2", "x": 2.0, "y": 0.0, "z": 0.0}},
                        {{"id": "3", "x": 2.0, "y": 2.0, "z": 0.0}},
                        {{"id": "4", "x": 0.0, "y": 2.0, "z": 0.0}},
                        {{"id": "5", "x": 4.0, "y": 0.0, "z": 0.0}}
                    ],
                    "frames": [{{"id": "BM", "type": "frame", "nodes": ["2", "5"], "material": "C", "section": "B", "line_spring": "BEAM_S"}}],
                    "areas": [{{"id": "F1", "nodes": ["1", "2", "3", "4"], "section": "S", "type": "floor", "area_spring": "SOIL"}}],
                    "supports": [{{"node": "5", "fix": "pinned"}}],
                    "springs": [{{"node": "1", "uz": 100.0}}],
                    "load_cases": [{{"id": "L", "area_loads": [{{"area": "F1", "dir": "Z", "q": -10.0}}]}}]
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
            let mut visited = Vec::new();
            each_spread(
                &m,
                &s.frames,
                &s.shells,
                &s.simplified_walls,
                &s.simplified_slabs,
                |n, k, e, rot, sided, _, _| visited.push((n, k, e, rot, sided)),
            );
            (s.joint_springs, visited)
        };
        let (shell_sp, shell_v) = make("");
        let (simp_sp, simp_v) = make(r#", "version": 5, "slab_element": "simplified""#);
        assert!(shell_sp.has_spread.iter().any(|&b| b));
        assert_eq!(shell_sp.spring, simp_sp.spring);
        assert_eq!(shell_sp.has_spread, simp_sp.has_spread);
        assert_eq!(shell_sp.spread.len(), simp_sp.spread.len());
        for (a, b) in shell_sp.spread.iter().zip(&simp_sp.spread) {
            for r in 0..NDF {
                for c in 0..NDF {
                    assert!((a[r][c] - b[r][c]).abs() <= 1e-12 * a[r][c].abs().max(1.0));
                }
            }
        }
        assert_eq!(shell_v.len(), simp_v.len());
        for ((n1, k1, e1, r1, s1), (n2, k2, e2, r2, s2)) in shell_v.iter().zip(&simp_v) {
            assert_eq!(n1, n2);
            assert!((k1 - k2).abs() <= 1e-12 * k1.abs().max(1.0));
            for d in 0..3 {
                assert!((e1[d] - e2[d]).abs() <= 1e-12);
            }
            assert_eq!(r1, r2);
            assert_eq!(s1, s2);
        }
    }
}
