//! Centres of rigidity from unit loads on the factorized stiffness.

use std::collections::HashMap;

use crate::dof::NDF;
use crate::sparse::Factor;
use crate::structure::Structure;

// Centres of rigidity of rigid levels (3D only): unit Fx, Fy and Mz at the master, the other levels
// free; the point where a force moves the level without turning it. All the unit loads are solved at
// once on a factorized stiffness: the one without the geometric stiffness of P-Delta from loads
// (worked out before that P-Delta, so that factor need not be kept), else the final one (the mass
// method's springs are in it).
pub(crate) fn centres_of_rigidity(
    structure: &Structure,
    n_nodes: usize,
    factor: &Factor,
) -> HashMap<usize, (f64, f64)> {
    let model = structure.model;
    let mut rigidity: HashMap<usize, (f64, f64)> = HashMap::new();
    if model.dimension != crate::model::Dimension::ThreeD {
        return rigidity;
    }
    let rigid: Vec<usize> = (0..structure.groups.len())
        .filter(|&gi| !structure.groups[gi].semi_rigid)
        .collect();
    let units: Vec<(usize, usize)> = rigid
        .iter()
        .flat_map(|&gi| [0, 1, 5].map(|d| (structure.groups[gi].joints[0], d)))
        .collect();
    let nrhs = units.len();
    let mut rhs = vec![0.0f64; structure.map.n_eq * nrhs];
    let mut any = vec![false; nrhs];
    for (r, &(n, d)) in units.iter().enumerate() {
        let mut f = [0.0; NDF];
        f[d] = 1.0;
        for (c, fc) in structure.ties.carried(n, &f) {
            for (dd, v) in fc.iter().enumerate() {
                if let Some(e) = structure.map.eq[c * NDF + dd] {
                    rhs[e * nrhs + r] += v;
                    any[r] |= *v != 0.0;
                }
            }
        }
    }
    if nrhs > 0 {
        factor.solve_many(&mut rhs, nrhs);
    }
    // The rotation about Z of the master under unit load r (None when it reaches no equation).
    let mut u = vec![0.0f64; n_nodes * NDF];
    let mut turn = |r: usize| -> Option<f64> {
        if !any[r] {
            return None;
        }
        for (kk, e) in structure.map.eq.iter().enumerate() {
            u[kk] = e.map_or(0.0, |e| rhs[e * nrhs + r]);
        }
        structure.ties.place(&mut u);
        let m = units[r].0;
        Some(u[m * NDF + 5])
    };
    for (i, &gi) in rigid.iter().enumerate() {
        let g = &structure.groups[gi];
        let m = g.joints[0];
        if let (Some(tx), Some(ty), Some(tm)) = (turn(3 * i), turn(3 * i + 1), turn(3 * i + 2)) {
            if tm != 0.0 {
                let (x0, y0) = (model.nodes[m].x, model.nodes[m].y);
                rigidity.insert(gi, (x0 - ty / tm, y0 + tx / tm));
            }
        }
    }
    rigidity
}
