//! A case's forces on the carrier DOFs, for the right-hand side.

use crate::axes;
use crate::dof::NDF;
use crate::elements::frame;
use crate::loads::Loaded;
use crate::rigid::Ties;
use crate::structure::frame_el::Elem;

/// A case's forces on each carrier DOF: the joint loads (`joint`) and with the members' fixed-end forces
/// taken off (`total`, the right-hand side).
pub(crate) struct CarriedForces {
    pub(crate) joint: Vec<f64>,
    pub(crate) total: Vec<f64>,
}

/// A member's fixed-end forces `fef` as its joints get them, in global axes. Released end forces are zero: the
/// element passes the condensed ones on.
pub(crate) fn at_joints(el: &Elem, fef: &[f64; 12]) -> [f64; 12] {
    let fef = if el.rel.contains(&true) && !frame::hinged_inside(&el.props, &el.rel) {
        frame::condense(&el.k_full, fef, &el.rel).1
    } else {
        *fef
    };
    let mut g = axes::vec12_to_global(&el.axes, &fef);
    if let Some(arms) = &el.arms {
        crate::arms::to_joints(&mut g, arms);
    }
    g
}

pub(crate) fn carried_forces(
    elems: &[Elem],
    ties: &Ties,
    loaded: &Loaded,
    n_nodes: usize,
) -> CarriedForces {
    let mut total = vec![0.0f64; n_nodes * NDF];
    for n in 0..n_nodes {
        let f = &loaded.nodal[n * NDF..n * NDF + NDF];
        if f.iter().all(|v| *v == 0.0) {
            continue;
        }
        for (c, fc) in ties.carried(n, f) {
            for (d, v) in fc.iter().enumerate() {
                total[c * NDF + d] += v;
            }
        }
    }
    let joint = total.clone();
    for (el, fef) in elems.iter().zip(&loaded.fixed) {
        let g = at_joints(el, fef);
        for (s, &n) in el.nodes.iter().enumerate() {
            for (c, fc) in ties.carried(n, &g[s * NDF..s * NDF + NDF]) {
                for (d, v) in fc.iter().enumerate() {
                    total[c * NDF + d] -= v;
                }
            }
        }
    }
    CarriedForces { joint, total }
}
