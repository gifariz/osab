//! P-Delta from loads: the iterations for the frames' axial forces.

pub mod geometric;

use super::stiffness::{Change, Factorized, Stiffness};
use crate::axes;
use crate::constraints::followers::Followers;
use crate::dof::{DofMap, NDF};
use crate::elements::{frame, Props};
use crate::later::RunState;
use crate::loads::{case_loads, LoadContext, Loaded};
use crate::model::PDeltaMethod;
use crate::rigid::Ties;
use crate::sparse::{Factor, SymMatrix};
use crate::structure::blocks::{append_blocks, assemble, Block};
use crate::structure::element::Group;
use crate::structure::frame_el::Elem;
use crate::structure::shell_el::ShellEl;
use crate::structure::Structure;
use crate::timing::Clock;
use crate::Error;

/// A P-Delta iterate: its relative unbalance, the frames' axial forces and the displacements.
type Iterate = (f64, Vec<f64>, Vec<f64>);

/// The P-Delta load solved: the frames' axial forces and the displacements.
type PDeltaSolved = (Vec<f64>, Vec<f64>);

/// The P-Delta load's iterations (method `loads`): constant-stiffness iterations on `k0` (the stiffness
/// without P-Delta), each solving the unbalance F - K(P) u where every frame's stiffness has the
/// geometric stiffness of its mean axial force at the current u, until the relative unbalance is below
/// [`crate::pdelta::TOLERANCE`]: the unbalance's size over that of all the external joint forces (the
/// joint loads and the support reactions; see [`crate::pdelta::relative_unbalance`]). When they run out
/// or the unbalance grows ([`crate::pdelta::leave_constant_stiffness`]) the iterations start again from
/// no displacement as Newton steps: the first on `k0`, each later one on K(P) at the last iterate.
/// Returns each frame's mean axial force at the last iterate.
#[allow(clippy::too_many_arguments)]
pub(crate) fn p_delta_axial(
    elems: &[Elem],
    shells: &[ShellEl],
    blocks: &[Block],
    ties: &Ties,
    map: &DofMap,
    followers: &mut Followers,
    k0: &Factor,
    load: &Loaded,
    mend: bool,
    notes: &mut Vec<String>,
) -> Result<Option<PDeltaSolved>, Error> {
    use crate::pdelta::{leave_constant_stiffness, relative_unbalance, NEWTON, TOLERANCE};
    let n_dofs = load.nodal.len();
    // The P-Delta load at the carriers' DOFs: its joint loads alone, and less the members' fixed-end
    // forces (released members pass theirs on condensed), which the equations see.
    let mut joint = vec![0.0f64; n_dofs];
    let mut ext = vec![0.0f64; n_dofs];
    let carry = |v: &mut [f64], n: usize, f: &[f64], s: f64| {
        for (c, fc) in ties.carried(n, f) {
            for (d, x) in fc.iter().enumerate() {
                v[c * NDF + d] += s * x;
            }
        }
    };
    for n in 0..n_dofs / NDF {
        let f = &load.nodal[n * NDF..n * NDF + NDF];
        if f.iter().any(|x| *x != 0.0) {
            carry(&mut joint, n, f, 1.0);
            carry(&mut ext, n, f, 1.0);
        }
    }
    for (el, fef) in elems.iter().zip(&load.fixed) {
        if fef.iter().all(|x| *x == 0.0) {
            continue;
        }
        let fef = if el.rel.contains(&true) && !frame::hinged_inside(&el.props, &el.rel) {
            frame::condense(&el.k_full, fef, &el.rel).1
        } else {
            *fef
        };
        let mut g = axes::vec12_to_global(&el.axes, &fef);
        if let Some(arms) = &el.arms {
            crate::arms::to_joints(&mut g, arms);
        }
        for s in 0..2 {
            carry(&mut ext, el.nodes[s], &g[s * NDF..s * NDF + NDF], -1.0);
        }
    }
    let mut rhs = vec![0.0f64; map.n_eq];
    let mut joint_free = vec![0.0f64; map.n_eq];
    for (kk, e) in map.eq.iter().enumerate() {
        if let Some(e) = e {
            rhs[*e] = ext[kk];
            joint_free[*e] = joint[kk];
        }
    }
    let supported: Vec<usize> = (0..n_dofs)
        .filter(|&kk| ties.own[kk] && map.eq[kk].is_none())
        .collect();
    let mut u_eq = vec![0.0f64; map.n_eq];
    let mut r = rhs.clone();
    let mut axial = vec![0.0f64; elems.len()];
    let mut newton: Option<Factor> = None;
    // The relative unbalance of each constant-stiffness iteration; then the Newton steps taken (None
    // before them).
    let mut constant: Vec<f64> = Vec::new();
    let mut steps: Option<usize> = None;
    // The relative unbalance after each Newton step.
    let mut newton_unbalance: Vec<f64> = Vec::new();
    // The iterate with the lowest unbalance so far (finite), kept for a P-Delta load that does not converge.
    let mut best: Option<Iterate> = None;
    let mut it = 0;
    // Not converged: the best iterate's axial forces with a warning, or (none finite) no P-Delta at all.
    let give_up = |it: usize, last: f64, best: Option<Iterate>, notes: &mut Vec<String>| match best
    {
        Some((b, axial, u)) if b <= crate::pdelta::USABLE => {
            notes.push(format!("Warning: P-Delta from loads did not converge after {it} iteration(s) (relative unbalance {last:.2e}); the structure may buckle under the P-Delta load, or a part is held by almost nothing. Results use the P-Delta forces of the iteration with the lowest unbalance ({b:.2e}): check them"));
            Some((axial, u))
        }
        _ => {
            notes.push(format!("Warning: P-Delta from loads failed after {it} iteration(s): no iteration came within {:.0}% of balance (the displacements grew without bound: a part held by almost nothing, or buckling). Results are without P-Delta", 100.0 * crate::pdelta::USABLE));
            None
        }
    };
    loop {
        it += 1;
        let mut du = r.clone();
        newton.as_ref().unwrap_or(k0).solve(&mut du);
        for (a, b) in u_eq.iter_mut().zip(&du) {
            *a += b;
        }
        let mut u = vec![0.0f64; n_dofs];
        for (kk, e) in map.eq.iter().enumerate() {
            if let Some(e) = e {
                u[kk] = u_eq[*e];
            }
        }
        ties.place(&mut u);
        followers.place(&mut u);
        for (i, el) in elems.iter().enumerate() {
            let (end, _, _) = el.end_forces(&u, &load.fixed[i], &load.elem_loads[i]);
            axial[i] = crate::pdelta::mean_axial(&end, &load.elem_loads[i], el.props.l);
        }
        // K(P) u at the carriers' DOFs: the frames with their geometric stiffness, the other blocks as
        // they are.
        let mut frames: Vec<Block> = elems
            .iter()
            .zip(&axial)
            .map(|(el, &p)| {
                let k = el.global_stiffness(&Props {
                    pd: p,
                    ..el.props.clone()
                });
                Block::carried(&el.nodes, k.iter().flatten().copied().collect(), ties)
            })
            .collect();
        frames.extend(shells.iter().map(|sh| {
            let k: Vec<f64> = sh
                .k_global
                .iter()
                .zip(sh.geometric(&u))
                .map(|(a, b)| a + b)
                .collect();
            Block::carried(&sh.nodes, k, ties)
        }));
        let rest = &blocks[elems.len() + shells.len()..];
        let mut ku = vec![0.0f64; n_dofs];
        for blk in frames.iter().chain(rest) {
            let size = blk.size();
            let ub: Vec<f64> = (0..size).map(|b| u[blk.dof(b)]).collect();
            for a in 0..size {
                ku[blk.dof(a)] += (0..size).map(|b| blk.k[a * size + b] * ub[b]).sum::<f64>();
            }
        }
        for (kk, e) in map.eq.iter().enumerate() {
            if let Some(e) = e {
                r[*e] = ext[kk] - ku[kk];
            }
        }
        // The support reactions' forces, their moments left out (measured, docs/SOURCES.md).
        let reactions: Vec<f64> = supported
            .iter()
            .filter(|&&kk| kk % NDF < 3)
            .map(|&kk| ku[kk] - ext[kk])
            .collect();
        let last = relative_unbalance(&r, &joint_free, &reactions);
        if last <= TOLERANCE {
            notes.push(format!(
                "P-Delta from loads: {it} iteration(s), relative unbalance {last:.2e}"
            ));
            return Ok(Some((axial, u)));
        }
        if !last.is_finite() {
            return Ok(give_up(it, last, best, notes));
        }
        if best.as_ref().is_none_or(|b| last < b.0) {
            best = Some((last, axial.clone(), u.clone()));
        }
        match &mut steps {
            None => {
                constant.push(last);
                if leave_constant_stiffness(&constant) {
                    steps = Some(0);
                    u_eq.fill(0.0);
                    r.copy_from_slice(&rhs);
                }
            }
            Some(taken) => {
                *taken += 1;
                newton_unbalance.push(last);
                // Out of steps, or the unbalance has stopped falling: no use factorizing again.
                if *taken >= NEWTON || crate::pdelta::newton_stalled(&newton_unbalance) {
                    return Ok(give_up(it, last, best, notes));
                }
                let mut s = SymMatrix::with_resources(map.pattern.clone(), k0.resources);
                assemble(&frames, map, &mut s);
                assemble(rest, map, &mut s);
                // The factor of the step before goes first: one in memory at a time.
                drop(newton.take());
                newton = Some(if mend {
                    s.factorize_indefinite_mended().0 .0
                } else {
                    match s.factorize_indefinite() {
                        Ok(f) => f.0,
                        Err(_) => return Ok(give_up(it, last, best, notes)),
                    }
                });
            }
        }
    }
}

// P-Delta (see `pdelta`): from here on the stiffness carries the geometric stiffness. From the mass:
// negative springs at the joints with mass. From loads: the P-Delta load's iterations on the
// stiffness just factorized give each frame its axial force, so its geometric stiffness.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run(
    structure: &mut Structure,
    stiffness: &mut Stiffness,
    system: &mut Factorized,
    n_nodes: usize,
    inactive: &'static [usize],
    mass_springs: &mut Vec<[f64; NDF]>,
    run_state: &mut RunState,
    notes: &mut Vec<String>,
    clock: &mut Clock,
) -> Result<(), Error> {
    let model = structure.model;
    if structure.pd_method != PDeltaMethod::None {
        if structure.pd_method == PDeltaMethod::Mass {
            *mass_springs = crate::pdelta::mass_springs(model, &structure.masses);
            append_blocks(
                &mut stiffness.blocks,
                Group::Added(mass_springs),
                &structure.ties,
                structure.resources,
            );
        } else {
            let load = model.p_delta_load().expect("the loads method has a load");
            let cx = LoadContext {
                model,
                elems: &structure.frames,
                shells: &structure.shells,
                node_index: &structure.node_index,
                element_index: &structure.element_index,
                area_index: &structure.area_index,
                inactive,
                ties: &structure.ties,
                map: &structure.map,
                auto_restrained: &structure.restraints.auto_restrained,
                groups: &structure.groups,
                masses: &structure.masses,
                attached: &structure.attached,
                floor: &|g, p| structure.floors.at(model, &structure.groups, g, p),
                periods: &[],
                modes: None,
            };
            let (loaded, _) = case_loads(&cx, &load, None, notes)?;
            let solved = p_delta_axial(
                &structure.frames,
                &structure.shells,
                &stiffness.blocks,
                &structure.ties,
                &structure.map,
                &mut structure.followers,
                &system.factor,
                &loaded,
                system.mend,
                notes,
            )?;
            // None: P-Delta left out (it failed far from balance); the stiffness and its factor
            // stay as they are. The state kept for results worked out later is then zero axial
            // forces and zero displacements, which adds no geometric stiffness there either.
            let Some((axial, u)) = solved else {
                run_state.axial = vec![0.0; structure.frames.len()];
                run_state.u = vec![0.0; n_nodes * NDF];
                clock.lap("analysis: P-Delta");
                return Ok(());
            };
            run_state.axial = axial.clone();
            run_state.u = u.clone();
            stiffness.refresh(
                structure,
                Change::Geometric {
                    axial: &axial,
                    u: &u,
                    assemble_blocks: true,
                },
            );
        }
        stiffness.factorize_indefinite(structure, system, notes)?;
        clock.lap("analysis: P-Delta");
    }
    Ok(())
}
