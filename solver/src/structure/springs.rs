//! Springs at the joints: joint springs, and line and area springs lumped at the elements' joints.

use std::collections::HashMap;

use crate::axes;
use crate::dof::NDF;
use crate::model::{coords, Id, Model, DOF_NAMES};
use crate::structure::frame_el::Elem;
use crate::structure::shell_el::ShellEl;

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
    pub(crate) fn new(
        model: &Model,
        node_index: &HashMap<&Id, usize>,
        frames: &[Elem],
        shells: &[ShellEl],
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

        // Line and area springs, lumped at the joints of each element in its local axes: a frame end gets the
        // stiffness times half the element's length, a shell corner times its share of the element (the
        // integral of its shape function, as a uniform area load is shared). Translations, and R1 about a
        // frame's axis; no coupling between joints.
        let mut spread = vec![[[0.0f64; NDF]; NDF]; n_nodes];
        let mut add_spread = |n: usize, k: f64, e: [f64; 3], rot: bool| {
            let o = if rot { 3 } else { 0 };
            for r in 0..3 {
                for c in 0..3 {
                    spread[n][o + r][o + c] += k * e[r] * e[c];
                }
            }
        };
        for (f, el) in model.frames.iter().zip(frames) {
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
            for &n in &el.nodes {
                for (k, e) in [p.u1, p.u2, p.u3].into_iter().zip(ax) {
                    add_spread(n, k * half, e, false);
                }
                add_spread(n, p.r1 * half, ax[0], true);
            }
        }
        for (a, sh) in model.areas.iter().zip(shells) {
            let Some(p) = a
                .area_spring
                .as_ref()
                .and_then(|id| model.area_spring_props.iter().find(|x| &x.id == id))
            else {
                continue;
            };
            let shares = sh.shell.area_load([0.0, 0.0, 1.0]);
            for (&n, w) in sh.nodes.iter().zip(&shares) {
                for (k, e) in [p.u1, p.u2, p.u3].into_iter().zip(sh.shell.axes) {
                    add_spread(n, k * w[2], e, false);
                }
            }
        }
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
