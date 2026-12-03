//! Membrane elements given their vanishing plate stiffness.

use std::collections::{HashMap, HashSet};

use crate::dof::{DofMap, NDF};
use crate::rigid::Ties;
use crate::sparse::Mended;
use crate::structure::blocks::Block;
use crate::structure::shell_el::ShellEl;

/// Gives the Membrane elements at `joints` their vanishing plate stiffness (`edge::MEMBRANE_BENDING` of a
/// Shell-Thin element's, the share an edge tie keeps), in the element's own stiffness and its block (rebuilt
/// in place), so that recovery, P-Delta and results worked out later all see it. Each element once.
pub(crate) fn plate_at(
    joints: &std::collections::HashSet<usize>,
    shells: &mut [ShellEl],
    blocks: &mut [Block],
    n_elems: usize,
    ties: &Ties,
) {
    for (i, sh) in shells.iter_mut().enumerate() {
        if sh.plated || !sh.nodes.iter().any(|n| joints.contains(n)) {
            continue;
        }
        if let Some(k) = sh.shell.membrane_plate_global() {
            for (a, b) in sh.k_global.iter_mut().zip(k) {
                *a += crate::elements::edge::MEMBRANE_BENDING * b;
            }
            sh.plated = true;
            blocks[n_elems + i] = Block::carried(&sh.nodes, sh.k_global.clone(), ties);
        }
    }
}

/// A direction without stiffness at a Membrane floor's joint is one the floor's plate can hold when the
/// plate's diagonal there is above this fraction of its largest in the same kind of direction (the
/// translations, or the rotations): out of the floor's plane, not in it, where the plate gives round-off.
const PLATE_HOLDS: f64 = 1e-9;

// Directions without stiffness at joints a Membrane floor touches (a chain of members that can
// twist as a whole, more than one joint's rotations): the floors' vanishing plate stiffness holds
// them, as in the reference program; factorized again with it. Only directions the plate gives
// stiffness to count (out of the floor's plane: not a floor sliding or spinning in its plane).
// Under Stop the directions are found by a mended factorization of the stiffness that failed, so
// that Stop refuses only what Continue cannot hold either.
pub(crate) fn deck_joints(found: &[Mended], shells: &[ShellEl], map: &DofMap) -> HashSet<usize> {
    let mut plate: HashMap<usize, [f64; NDF]> = HashMap::new();
    if !found.is_empty() {
        for sh in shells.iter().filter(|sh| !sh.plated) {
            if let Some(k) = sh.shell.membrane_plate_global() {
                let size = NDF * sh.nodes.len();
                for (c, &n) in sh.nodes.iter().enumerate() {
                    let d = plate.entry(n).or_insert([0.0; NDF]);
                    for (r, v) in d.iter_mut().enumerate() {
                        let a = c * NDF + r;
                        *v += k[a * size + a];
                    }
                }
            }
        }
    }
    found
        .iter()
        .map(|m| map.locate(m.equation))
        .filter(|&(n, d)| {
            plate.get(&n).is_some_and(|p| {
                let kind = if d < 3 { &p[..3] } else { &p[3..] };
                let most = kind.iter().cloned().fold(0.0, f64::max);
                p[d] > PLATE_HOLDS * most
            })
        })
        .map(|(n, _)| n)
        .collect()
}
