//! The modal case, the loads of a ground acceleration and the modal participation.

use std::collections::HashMap;

use super::stiffness::Factorized;
use crate::axes;
use crate::dof::{DofMap, NDF};
use crate::eigen::{self, SymSparse};
use crate::loads::{case_loads, LoadContext};
use crate::model::{coords, Id, ModalCase, ModalType, Model};
use crate::results::{ModalResults, Mode, NodeValues};
use crate::rigid::Ties;
use crate::sparse::{Factor, SymMatrix};
use crate::structure::mass::{mass_centre, MassBlocks};
use crate::structure::Structure;
use crate::timing::Clock;
use crate::Error;

/// A joint's motion under a unit rigid-body motion of the ground in global direction `d` (UX UY UZ, or a
/// rotation RX RY RZ about `about`): row `d` of the rigid-body matrix at `x`.
fn rigid_motion(x: [f64; 3], about: [f64; 3], d: usize) -> [f64; 6] {
    let [px, py, pz] = axes::sub(x, about);
    [
        [1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0, 0.0, 0.0],
        [0.0, -pz, py, 1.0, 0.0, 0.0],
        [pz, 0.0, -px, 0.0, 1.0, 0.0],
        [-py, px, 0.0, 0.0, 0.0, 1.0],
    ][d]
}

/// The load of a unit ground acceleration in global direction `d` (a rotation about `about`) on the
/// equations: M r, each joint's masses times its rigid-body motion, carried through the joint ties.
pub(crate) fn accel_load(
    model: &Model,
    masses: &[[f64; NDF]],
    ties: &Ties,
    map: &DofMap,
    d: usize,
    about: [f64; 3],
) -> Vec<f64> {
    let mut rhs = vec![0.0f64; map.n_eq];
    for (n, mn) in masses.iter().enumerate() {
        let special = ties.lumped.iter().any(|k| k / NDF == n) || ties.mass_parts.contains_key(&n);
        if special && mn.iter().any(|v| *v != 0.0) {
            // M r with the masses carried as in the modal case (r at the carriers).
            let (carriers, mm) = ties.carry_mass(n, mn);
            let size = NDF * carriers.len();
            let r: Vec<f64> = (0..size)
                .map(|a| rigid_motion(coords(&model.nodes[carriers[a / NDF]]), about, d)[a % NDF])
                .collect();
            for a in 0..size {
                if let Some(e) = map.eq[carriers[a / NDF] * NDF + a % NDF] {
                    rhs[e] += (0..size).map(|b| mm[a * size + b] * r[b]).sum::<f64>();
                }
            }
            continue;
        }
        let r = rigid_motion(coords(&model.nodes[n]), about, d);
        let f: [f64; NDF] = std::array::from_fn(|c| mn[c] * r[c]);
        if f.iter().all(|v| *v == 0.0) {
            continue;
        }
        for (c, fc) in ties.carried(n, &f) {
            for (a, v) in fc.iter().enumerate() {
                if let Some(e) = map.eq[c * NDF + a] {
                    rhs[e] += v;
                }
            }
        }
    }
    rhs
}

/// Modal load participation ratios (%) of a load `p` on the equations: static, the share of its static
/// response's strain energy pᵀ K⁻¹ p the modes reach, Σ (φᵀ p)² / (φᵀ K φ) (finite modes φᵀ K φ = ω², static
/// ones 1); dynamic, over the part of p on massive coordinates p_m (its projection on M's range),
/// Σ (φᵀ p_m)² / (p_mᵀ M⁺ p_m) over the finite modes (unit modal mass). An acceleration's dynamic ratio is
/// its cumulative mass ratio.
fn participation_of(
    k: &Factor,
    m: &MassBlocks,
    values: &[f64],
    vectors: &[Vec<f64>],
    first_static: usize,
    p: &[f64],
) -> (f64, f64) {
    let dot = |a: &[f64], b: &[f64]| -> f64 { a.iter().zip(b).map(|(x, y)| x * y).sum() };
    let mut x = p.to_vec();
    k.solve(&mut x);
    let energy = dot(p, &x);
    let reached: f64 = vectors
        .iter()
        .enumerate()
        .map(|(j, phi)| {
            let f = dot(phi, p);
            if j < first_static {
                f * f / values[j]
            } else {
                f * f
            }
        })
        .sum();
    let (pm, inertia) = m.project(p);
    let dynamic: f64 = vectors[..first_static]
        .iter()
        .map(|phi| dot(phi, &pm).powi(2))
        .sum();
    let pct = |a: f64, b: f64| if b > 0.0 { 100.0 * a / b } else { 0.0 };
    (pct(reached, energy), pct(dynamic, inertia))
}

/// The modal case: lumped masses (`mass`), carried to the equations through the joint ties;
/// the lowest eigenpairs (`eigen`); periods, participation factors and participating mass ratios over
/// the free mass (rotations about the centre of all the mass), and the mode shapes at unit modal mass
///.
#[allow(clippy::too_many_arguments)]
pub(crate) fn modal_case(
    model: &Model,
    mc: &ModalCase,
    starts: &[crate::ritz::Start],
    k: &Factor,
    stiffness: &SymMatrix,
    held: &[usize],
    idle: &[bool],
    present_joints: Option<&[bool]>,
    map: &DofMap,
    ties: &Ties,
    restrained: &[bool],
    masses: &[[f64; NDF]],
    notes: &mut Vec<String>,
) -> Result<Option<ModalResults>, Error> {
    let mut clock = Clock::new();
    let n_nodes = model.nodes.len();
    let is_idle = |e: usize| idle.get(e).copied().unwrap_or(false);
    // Held equations (`k` gives zero there): their mass takes no part, and the count of eigenvalues
    // is taken on the stiffness without them. Idle equations (absent parts after stages) go apart
    // from `held`: they have diagonal 1 and no coupling, so neither hold nor isolate nor the
    // unstable-direction note applies to them.
    let mut is_held = vec![false; map.n_eq];
    let mut held_count = 0usize;
    for &e in held {
        if !is_idle(e) && !is_held[e] {
            is_held[e] = true;
            held_count += 1;
        }
    }
    if held_count > 0 {
        notes.push(format!(
            "Modal case {}: {held_count} direction(s) without stiffness were held (see the warning about the \
             unstable structure); its periods and modes are not reliable",
            mc.id,
        ));
    }
    // M on the equations: each joint's diagonal mass carried to its carriers.
    let mut at: HashMap<(usize, usize), f64> = HashMap::new();
    for (n, mn) in masses.iter().enumerate() {
        if mn.iter().all(|v| *v == 0.0) {
            continue;
        }
        let (carriers, mm) = ties.carry_mass(n, mn);
        let size = NDF * carriers.len();
        for a in 0..size {
            let Some(ea) = map.eq[carriers[a / NDF] * NDF + a % NDF] else {
                continue;
            };
            for b in 0..size {
                let Some(eb) = map.eq[carriers[b / NDF] * NDF + b % NDF] else {
                    continue;
                };
                let v = mm[a * size + b];
                if v != 0.0 {
                    *at.entry((ea, eb)).or_insert(0.0) += v;
                }
            }
        }
    }
    let mut entries: Vec<(usize, usize, f64)> = at
        .into_iter()
        .filter(|((a, b), _)| !is_held[*a] && !is_held[*b] && !is_idle(*a) && !is_idle(*b))
        .map(|((a, b), v)| (a, b, v))
        .collect();
    entries.sort_by_key(|x| (x.0, x.1));
    let m = SymSparse {
        n: map.n_eq,
        entries,
    };
    // No mass where the structure can move (e.g. a model without weights): the static cases still run.
    if !m.diagonal().iter().any(|v| *v > 0.0) {
        notes.push(format!(
            "Modal case {}: not run, the model has no mass where it can move (give materials a weight or joints a mass)",
            mc.id
        ));
        return Ok(None);
    }
    let fail = |msg: String| Error::Invalid(format!("modal case {}: {msg}", mc.id));
    if m.entries.iter().any(|&(a, b, _)| !stiffness.contains(a, b)) {
        return Err(fail(
            "a mass couples equations the stiffness does not".into(),
        ));
    }
    clock.lap("modal: mass matrix");
    // K - σM on the stiffness's pattern (same order and factor structure).
    let shifted = |sigma: f64| -> SymMatrix {
        let mut s = stiffness.clone();
        for &(a, b, v) in &m.entries {
            if a <= b {
                s.add(a, b, -sigma * v);
            }
        }
        if held_count > 0 {
            s.isolate(&is_held);
        }
        s
    };
    // Under a P-Delta load the stiffness can have negative eigenvalues. Directions without mass (M's null
    // space) that have one are no mode, yet every count below a shift includes them: they are counted once,
    // far below every finite eigenvalue (the count falls to them from above as the shift goes down, so it can
    // only err upward: a negative mode with mass below the last shift would be taken for one without), and
    // left out of the count of modes missing. The rest of the negative eigenvalues are modes with mass.
    let negative = k.negative_pivots();
    let mut without_mass = (0usize, None::<usize>);
    if negative > 0 && mc.kind != ModalType::Ritz {
        let md = m.diagonal();
        let kd = k.original_diagonal();
        let c = (0..md.len())
            .filter(|&i| md[i] > 0.0)
            .map(|i| kd[i].abs() / md[i])
            .fold(0.0f64, f64::max)
            .max(1.0);
        let mut sigma = -1e3 * c;
        let mut last: Option<(usize, Option<usize>)> = None;
        let mut agreed = false;
        for _ in 0..8 {
            match shifted(sigma).inertia() {
                Ok((count, first)) => {
                    if last.is_some_and(|(n, _)| n == count) {
                        agreed = true;
                        break;
                    }
                    last = Some((count, first));
                    sigma *= 10.0;
                }
                // On an eigenvalue: a little further down.
                Err(_) => sigma *= 4.0,
            }
        }
        without_mass = last.unwrap_or((0, None));
        clock.lap("modal: directions without mass counted");
        if without_mass.0 > 0 {
            let at = without_mass
                .1
                .map(|eq| model.nodes[map.locate(eq).0].id.to_string())
                .unwrap_or_default();
            notes.push(format!(
                "Warning: modal case {}: under the P-Delta load the structure buckles where it has no mass \
                 ({} direction(s), the first near joint {at}{}): no mode shows that; the modes are those of \
                 the parts with mass",
                mc.id,
                without_mass.0,
                if agreed {
                    ""
                } else {
                    "; not proven: the counts far below did not settle"
                }
            ));
        }
    }
    let mut sturm = |sigma: f64| -> Result<usize, String> {
        clock.lap("modal: subspace iteration");
        let s = shifted(sigma);
        clock.lap("modal: Sturm check, assembly");
        let r = s
            .negative_pivots()
            .map(|n| n.saturating_sub(without_mass.0))
            .map_err(|eq| format!("the Sturm check hit an eigenvalue at equation {eq}"));
        clock.lap("modal: Sturm check, factorization");
        r
    };
    // Eigen vectors, or Ritz vectors (finite modes, then static ones: `statics` of the last).
    let (e, statics) = if mc.kind == ModalType::Ritz {
        let r = crate::ritz::modes(k, &m, starts, mc.modes);
        clock.lap("modal: Ritz vectors");
        let statics = r.statics.len();
        let (mut values, mut vectors): (Vec<f64>, Vec<Vec<f64>>) = r.finite.into_iter().unzip();
        values.extend(std::iter::repeat_n(0.0, statics));
        vectors.extend(r.statics);
        (
            eigen::Eigen {
                values,
                vectors,
                checked: true,
                accuracy: None,
            },
            statics,
        )
    } else {
        let e =
            eigen::subspace(k, k.original_diagonal(), &m, mc.modes, &mut sturm).map_err(fail)?;
        clock.lap("modal: subspace iteration");
        (e, 0)
    };
    let first_static = e.values.len() - statics;
    let with_mass = negative.saturating_sub(without_mass.0);
    if with_mass > 0 && mc.kind != ModalType::Ritz {
        let among = e.values.iter().filter(|v| **v < 0.0).count();
        notes.push(format!(
            "Modal case {}: {with_mass} shape(s) buckle with mass under the P-Delta load (a negative \
             eigenvalue: the structure does not vibrate in them, it moves away); {among} of them among the \
             modes found, with negative periods",
            mc.id
        ));
    }
    if let Some(level) = e.accuracy {
        notes.push(format!(
            "Warning: modal case {}: its eigenvalues could not be made more exact than about {level:.0e} \
             (their relative change from one iteration to the next); the stiffness has lost too many \
             digits for more (see the note about the ill-conditioned stiffness). Periods are good to \
             about that",
            mc.id
        ));
    }
    if !e.checked {
        notes.push(format!(
            "Warning: modal case {}: the check that no mode was missed could not be completed",
            mc.id
        ));
    }
    if mc.kind == ModalType::Ritz {
        if e.values.len() < mc.modes {
            notes.push(format!(
                "Modal case {}: {} Ritz vectors ({} asked for; the starting loads give no more)",
                mc.id,
                e.values.len(),
                mc.modes
            ));
        }
        if statics > 0 {
            notes.push(format!(
                "Modal case {}: {statics} static modes (starting loads on joints without mass)",
                mc.id
            ));
        }
    } else if e.values.len() < mc.modes {
        notes.push(format!(
            "Modal case {}: {} modes (the model has only {} independent mass DOFs; {} asked for)",
            mc.id,
            e.values.len(),
            e.values.len(),
            mc.modes
        ));
    }

    // Rigid-body motions about the centre of all the mass, and the free mass in each direction.
    let x = |n: usize| coords(&model.nodes[n]);
    let centre = mass_centre(model, masses);
    let rb = |n: usize| -> [[f64; 6]; 6] { std::array::from_fn(|d| rigid_motion(x(n), centre, d)) };
    let mut free_mass = [0.0; 6];
    for (n, mn) in masses.iter().enumerate() {
        let r = rb(n);
        for d in 0..6 {
            for c in 0..6 {
                if !restrained[n * NDF + c] {
                    free_mass[d] += r[d][c] * r[d][c] * mn[c];
                }
            }
        }
    }
    // A rotation with only round-off free mass (all the mass at one height, none rotational) has no
    // ratio: its free mass counts as 0.
    let reach = masses
        .iter()
        .enumerate()
        .filter(|(_, m)| m.iter().any(|v| *v != 0.0))
        .map(|(n, _)| {
            axes::sub(x(n), centre)
                .iter()
                .fold(0.0f64, |a, v| a.max(v.abs()))
        })
        .fold(0.0f64, f64::max);
    let translational = free_mass[..3].iter().fold(0.0f64, |a, v| a.max(*v));
    for f in &mut free_mass[3..] {
        if *f <= 1e-12 * translational * reach * reach {
            *f = 0.0;
        }
    }
    let mut sums = [0.0; 6];
    let mut modes = Vec::with_capacity(e.values.len());
    for (j, (lambda, phi)) in e.values.iter().zip(&e.vectors).enumerate() {
        let mut u = vec![0.0f64; n_nodes * NDF];
        for (kk, eq) in map.eq.iter().enumerate() {
            if let Some(eq) = eq {
                u[kk] = phi[*eq];
            }
        }
        ties.place(&mut u);
        if let Some(present) = present_joints {
            for (n, &on) in present.iter().enumerate() {
                if !on {
                    u[n * NDF..(n + 1) * NDF].fill(0.0);
                }
            }
        }
        // Sign: the largest translation positive.
        let big = (0..n_nodes * NDF)
            .filter(|kk| kk % NDF < 3)
            .max_by(|&a, &b| u[a].abs().total_cmp(&u[b].abs()))
            .unwrap_or(0);
        if u[big] < 0.0 {
            u.iter_mut().for_each(|v| *v = -*v);
        }
        let mut participation = [0.0; 6];
        for (n, mn) in masses.iter().enumerate() {
            let r = rb(n);
            for d in 0..6 {
                for c in 0..6 {
                    participation[d] += r[d][c] * mn[c] * u[n * NDF + c];
                }
            }
        }
        let mass_ratio: [f64; 6] = std::array::from_fn(|d| {
            if free_mass[d] > 0.0 {
                participation[d] * participation[d] / free_mass[d]
            } else {
                0.0
            }
        });
        for d in 0..6 {
            sums[d] += mass_ratio[d];
        }
        // A negative eigenvalue (a structure that buckles under its P-Delta load, results given anyway):
        // its period and frequencies are reported negative. A static mode has none (0).
        let static_mode = j >= first_static;
        let omega = lambda.abs().sqrt().copysign(*lambda);
        let period = if static_mode {
            0.0
        } else {
            2.0 * std::f64::consts::PI / omega
        };
        modes.push(Mode {
            mode: j + 1,
            static_mode,
            diaphragm_cm: Vec::new(),
            period,
            frequency: omega / (2.0 * std::f64::consts::PI),
            circular_frequency: omega,
            eigenvalue: *lambda,
            participation,
            mass_ratio,
            sum_mass_ratio: sums,
            shape: (0..n_nodes)
                .map(|n| {
                    let mut v = [0.0; 6];
                    v.copy_from_slice(&u[n * NDF..n * NDF + NDF]);
                    NodeValues {
                        node: model.nodes[n].id.clone(),
                        values: v.into(),
                    }
                })
                .collect(),
        });
    }
    clock.lap("modal: periods, mass ratios, shapes");
    // Load participation: the three accelerations, then each load pattern a Ritz case starts from.
    let blocks = MassBlocks::new(&m);
    let mut load_participation = Vec::new();
    let mut ratios = |kind: &str, name: String, p: &[f64]| {
        let (stat, dynamic) = participation_of(k, &blocks, &e.values, &e.vectors, first_static, p);
        load_participation.push(crate::results::LoadParticipation {
            kind: kind.into(),
            name,
            static_percent: stat,
            dynamic_percent: dynamic,
        });
    };
    for (d, name) in ["UX", "UY", "UZ"].iter().enumerate() {
        ratios(
            "acceleration",
            name.to_string(),
            &accel_load(model, masses, ties, map, d, centre),
        );
    }
    let mut seen: Vec<&Id> = Vec::new();
    for (st, start) in mc.starts.iter().zip(starts) {
        if let Some(pat) = &st.pattern {
            if !seen.contains(&pat) {
                seen.push(pat);
                ratios("pattern", pat.to_string(), &start.load);
            }
        }
    }
    clock.lap("modal: load participation");
    Ok(Some(ModalResults {
        id: mc.id.clone(),
        modes,
        load_participation,
        masses: masses
            .iter()
            .enumerate()
            .filter(|(_, m)| m.iter().any(|v| *v != 0.0))
            .map(|(n, m)| crate::model::JointMass {
                node: model.nodes[n].id.clone(),
                ux: m[0],
                uy: m[1],
                uz: m[2],
                rx: m[3],
                ry: m[4],
                rz: m[5],
            })
            .collect(),
        free_mass,
        centre_of_mass: centre,
    }))
}

/// The joint masses of mass source `src` (a modal case's own source), lumped as the run lumps the default
/// source's (`Structure::masses`).
pub(crate) fn masses_of(structure: &Structure, src: &crate::model::MassSource) -> Vec<[f64; NDF]> {
    let mut by_area: Vec<(u8, usize)> = vec![(0, 0); structure.model.areas.len()];
    for (i, sh) in structure.shells.iter().enumerate() {
        by_area[sh.area] = (0, i);
    }
    for (i, sw) in structure.simplified_walls.iter().enumerate() {
        by_area[sw.area] = (1, i);
    }
    for (i, ss) in structure.simplified_slabs.iter().enumerate() {
        by_area[ss.area] = (2, i);
    }
    let corners = |ai: usize, qz: f64| -> Vec<f64> {
        let (kind, idx) = by_area[ai];
        match kind {
            1 => structure.simplified_walls[idx]
                .wall
                .area_load([0.0, 0.0, qz])
                .iter()
                .map(|f| f[2])
                .collect(),
            2 => structure.simplified_slabs[idx]
                .slab
                .area_load([0.0, 0.0, qz])
                .iter()
                .map(|f| f[2])
                .collect(),
            _ => structure.shells[idx]
                .shell
                .area_load([0.0, 0.0, qz])
                .iter()
                .map(|f| f[2])
                .collect(),
        }
    };
    crate::mass::lumped_with(structure.model, src, &corners)
}

/// Joint masses of `src` on the structure at the end of a staged case: absent elements weigh
/// nothing, changed elements use their new section, mass-source loads are filtered to present
/// objects, story lumping targets present joints only, and absent joints or idle equations carry
/// exact zero mass.
pub(crate) fn masses_at_end(
    structure: &Structure,
    view: &crate::structure::stage::StageView,
    model_at_end: &Model,
    src: &crate::model::MassSource,
) -> Vec<[f64; NDF]> {
    let mut by_area: Vec<(u8, usize)> = vec![(0, 0); structure.model.areas.len()];
    for (i, sh) in structure.shells.iter().enumerate() {
        by_area[sh.area] = (0, i);
    }
    for (i, sw) in structure.simplified_walls.iter().enumerate() {
        by_area[sw.area] = (1, i);
    }
    for (i, ss) in structure.simplified_slabs.iter().enumerate() {
        by_area[ss.area] = (2, i);
    }
    let corners = |ai: usize, qz: f64| -> Vec<f64> {
        let (kind, idx) = by_area[ai];
        match kind {
            1 => structure.simplified_walls[idx]
                .wall
                .area_load([0.0, 0.0, qz])
                .iter()
                .map(|f| f[2])
                .collect(),
            2 => structure.simplified_slabs[idx]
                .slab
                .area_load([0.0, 0.0, qz])
                .iter()
                .map(|f| f[2])
                .collect(),
            _ => structure.shells[idx]
                .shell
                .area_load([0.0, 0.0, qz])
                .iter()
                .map(|f| f[2])
                .collect(),
        }
    };
    let present_joints: Vec<bool> = (0..structure.model.nodes.len())
        .map(|n| view.joint_present(n))
        .collect();
    let filter_load = |c: &crate::model::LoadCase| -> crate::model::LoadCase {
        let mut out = c.clone();
        out.frame_loads.retain(|fl| {
            structure
                .element_index
                .get(fl.frame())
                .is_some_and(|&fi| view.frame_present(fi))
        });
        out.area_loads.retain(|al| {
            structure
                .area_index
                .get(&al.area)
                .is_some_and(|&ai| view.area_present(ai))
        });
        out.node_loads.retain(|nl| {
            structure
                .node_index
                .get(&nl.node)
                .is_some_and(|&n| view.joint_present(n))
        });
        out
    };
    let mut m = crate::mass::lumped_with_present(
        model_at_end,
        src,
        &corners,
        Some(&present_joints),
        Some(&filter_load),
    );
    for (n, mn) in m.iter_mut().enumerate() {
        if !present_joints[n] {
            *mn = [0.0; NDF];
            continue;
        }
        for (d, val) in mn.iter_mut().enumerate() {
            if let Some(eq) = structure.map.eq[n * NDF + d] {
                if view.idle[eq] {
                    *val = 0.0;
                }
            }
        }
    }
    m
}

/// A Ritz case's starting loads on the equations: an acceleration's is each joint's mass (`masses`) in that
/// direction, a load pattern's its loads as in a load case. None for an Eigen case.
fn starts_of(
    structure: &Structure,
    inactive: &'static [usize],
    mc: &ModalCase,
    masses: &[[f64; NDF]],
    notes: &mut Vec<String>,
) -> Result<Vec<crate::ritz::Start>, Error> {
    let model = structure.model;
    if mc.kind != ModalType::Ritz {
        return Ok(Vec::new());
    }
    let cx = LoadContext {
        model,
        elems: &structure.frames,
        shells: &structure.shells,
        simplified_walls: &structure.simplified_walls,
        simplified_slabs: &structure.simplified_slabs,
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
    let mut out = Vec::with_capacity(mc.starts.len());
    for st in &mc.starts {
        let load = match (st.accel, st.loads.as_deref()) {
            (Some(a), _) => accel_load(
                model,
                masses,
                &structure.ties,
                &structure.map,
                a.dir(),
                mass_centre(model, masses),
            ),
            (None, Some(loads)) => case_loads(&cx, loads, None, notes)?.1,
            (None, None) => {
                return Err(Error::Invalid(format!(
                    "modal case {}: starting load {} has no loads",
                    mc.id,
                    st.name()
                )))
            }
        };
        out.push(crate::ritz::Start {
            load,
            cycles: st.cycles,
        });
    }
    Ok(out)
}

/// One modal case on the factorized stiffness `system`, with the joint masses `masses`; `modal_failed` is set
/// to its name when it fails.
fn run_one(
    structure: &Structure,
    system: &mut Factorized,
    inactive: &'static [usize],
    mc: &ModalCase,
    masses: &[[f64; NDF]],
    modal_failed: &mut Option<Id>,
    notes: &mut Vec<String>,
) -> Result<Option<ModalResults>, Error> {
    let starts = starts_of(structure, inactive, mc, masses, notes)?;
    run_on(
        structure,
        &mut system.factor,
        &system.matrix,
        &system.held,
        &[],
        None,
        &starts,
        mc,
        masses,
        modal_failed,
        notes,
    )
}

/// [`run_one`] on the stiffness `matrix` and its factor `factor`, holding the equations `held`
/// (and leaving `idle` equations out of `M` without holding or isolating them).
#[allow(clippy::too_many_arguments)]
fn run_on(
    structure: &Structure,
    factor: &mut Factor,
    matrix: &SymMatrix,
    held: &[usize],
    idle: &[bool],
    present_joints: Option<&[bool]>,
    starts: &[crate::ritz::Start],
    mc: &ModalCase,
    masses: &[[f64; NDF]],
    modal_failed: &mut Option<Id>,
    notes: &mut Vec<String>,
) -> Result<Option<ModalResults>, Error> {
    let is_idle = |e: usize| idle.get(e).copied().unwrap_or(false);
    let held_only: Vec<usize> = held.iter().copied().filter(|&e| !is_idle(e)).collect();
    // Directions without stiffness do not move in the modal case (in the static cases they have a tiny
    // stiffness): with one they would be modes of their own, with huge periods.
    let pivots = factor.hold(&held_only);
    let made = modal_case(
        structure.model,
        mc,
        starts,
        factor,
        matrix,
        &held_only,
        idle,
        present_joints,
        &structure.map,
        &structure.ties,
        &structure.restraints.restrained,
        masses,
        notes,
    );
    factor.release(pivots);
    if made.is_err() {
        *modal_failed = Some(mc.id.clone());
    }
    made
}

/// A modal case run: its results (None: no mass where it can move) and, when it has a mass source of its own,
/// its masses and the motion plan of its diaphragms' centres of mass (else the run's).
pub(crate) struct OtherModal {
    pub(crate) id: Id,
    pub(crate) results: Option<ModalResults>,
    pub(crate) masses: Option<Vec<[f64; NDF]>>,
    pub(crate) cm_plan: Option<crate::diaphragm::MotionPlan>,
}

impl OtherModal {
    /// Its own masses, or the run's.
    pub(crate) fn masses<'a>(&'a self, structure: &'a Structure) -> &'a [[f64; NDF]] {
        self.masses.as_deref().unwrap_or(&structure.masses)
    }

    /// Its own motion plan, or the run's.
    pub(crate) fn cm_plan<'a>(
        &'a self,
        structure: &'a Structure,
    ) -> &'a crate::diaphragm::MotionPlan {
        self.cm_plan.as_ref().unwrap_or(&structure.cm_plan)
    }

    /// The masses and motion plan of modal case `mc` when it has a mass source of its own.
    pub(crate) fn own_mass(
        structure: &Structure,
        mc: &ModalCase,
    ) -> (
        Option<Vec<[f64; NDF]>>,
        Option<crate::diaphragm::MotionPlan>,
    ) {
        let model = structure.model;
        if !model.own_mass(mc) {
            return (None, None);
        }
        let src = model.mass_source_of(mc).expect("a validated mass source");
        let masses = masses_of(structure, &src);
        let plan = crate::diaphragm::MotionPlan::new(model, &structure.groups, &masses);
        (Some(masses), Some(plan))
    }
}

/// The modal cases `select` chooses, in order, on the factorized stiffness `system`, each with its own masses
/// when it names a mass source other than the default one, else the run's.
pub(crate) fn run_selected(
    structure: &Structure,
    system: &mut Factorized,
    inactive: &'static [usize],
    select: &dyn Fn(&ModalCase) -> bool,
    modal_failed: &mut Option<Id>,
    notes: &mut Vec<String>,
    clock: &mut Clock,
) -> Result<Vec<OtherModal>, Error> {
    let mut out = Vec::new();
    for mc in structure.model.modal_cases().iter().filter(|mc| select(mc)) {
        let (masses, cm_plan) = OtherModal::own_mass(structure, mc);
        let results = run_one(
            structure,
            system,
            inactive,
            mc,
            masses.as_deref().unwrap_or(&structure.masses),
            modal_failed,
            notes,
        )?;
        out.push(OtherModal {
            id: mc.id.clone(),
            results,
            masses,
            cm_plan,
        });
        clock.lap("modal (total)");
    }
    Ok(out)
}

/// A modal case on a nonlinear static case's end tangent `matrix`:
/// factorized here (indefinite; mended when the model continues when unstable), the directions without stiffness
/// held as on the base factor: the frozen tangent at the named case's end.
pub(crate) fn run_on_tangent(
    structure: &Structure,
    inactive: &'static [usize],
    mc: &ModalCase,
    matrix: SymMatrix,
    mend: bool,
    notes: &mut Vec<String>,
) -> Result<OtherModal, Error> {
    let named = mc
        .stiffness_from
        .as_ref()
        .expect("a modal case on an end tangent");
    let (mut factor, found) = if mend {
        let (f, found) = matrix.factorize_indefinite_mended();
        (f.0, found.iter().map(|m| m.equation).collect())
    } else {
        let f = matrix.factorize_indefinite().map_err(|_| {
            Error::Invalid(format!(
                "modal case {}: the stiffness at the end of {named} has no stiffness in a direction (a part held \
                 only by open gaps or springs): give them an effective stiffness, or let the run continue when \
                 unstable",
                mc.id
            ))
        })?;
        (f.0, Vec::new())
    };
    let held: Vec<usize> = found
        .into_iter()
        .chain(
            structure
                .loaded_free
                .iter()
                .filter_map(|x| structure.map.eq[x.0]),
        )
        .collect();
    let (masses, cm_plan) = OtherModal::own_mass(structure, mc);
    let used_masses = masses.as_deref().unwrap_or(&structure.masses);
    let starts = starts_of(structure, inactive, mc, used_masses, notes)?;
    let results = run_on(
        structure,
        &mut factor,
        &matrix,
        &held,
        &[],
        None,
        &starts,
        mc,
        used_masses,
        &mut None,
        notes,
    )?;
    Ok(OtherModal {
        id: mc.id.clone(),
        results,
        masses,
        cm_plan,
    })
}

/// Like [`run_on_tangent`], on a staged case's end: masses come from `end.model_at_end` (with
/// absent joints and idle equations zeroed), idle equations are kept apart from `held`, Ritz
/// starting pattern loads go through `loads_there` and idle-RHS checks, and absent joints are
/// noted and reported as zero in mode shapes.
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_on_tangent_staged(
    structure: &Structure,
    inactive: &'static [usize],
    mc: &ModalCase,
    matrix: SymMatrix,
    end: &crate::cases::staged::StageEnd,
    base: crate::structure::stage::StageBase<'_>,
    named: &Id,
    mend: bool,
    notes: &mut Vec<String>,
) -> Result<OtherModal, Error> {
    let model = structure.model;
    let src = model.mass_source_of(mc).expect("a validated mass source");
    let masses = masses_at_end(structure, &end.view, &end.model_at_end, &src);
    let cm_plan = crate::diaphragm::MotionPlan::new(model, &structure.groups, &masses);
    let present_joints: Vec<bool> = (0..model.nodes.len())
        .map(|n| end.view.joint_present(n))
        .collect();
    let absent = present_joints.iter().filter(|&&on| !on).count();
    if absent > 0 {
        let subj = if absent == 1 {
            "1 joint is".to_string()
        } else {
            format!("{absent} joints are")
        };
        notes.push(format!(
            "modal case {}: {subj} not there at the end of {named}: no mass, no movement",
            mc.id
        ));
    }

    let (mut factor, found) = if mend {
        let (f, found) = matrix.factorize_indefinite_mended();
        (f.0, found.iter().map(|m| m.equation).collect())
    } else {
        let f = matrix.factorize_indefinite().map_err(|_| {
            Error::Invalid(format!(
                "modal case {}: the stiffness at the end of {named} has no stiffness in a direction (a part held \
                 only by open gaps or springs): give them an effective stiffness, or let the run continue when \
                 unstable",
                mc.id
            ))
        })?;
        (f.0, Vec::new())
    };
    let held: Vec<usize> = found
        .into_iter()
        .chain(
            structure
                .loaded_free
                .iter()
                .filter_map(|x| structure.map.eq[x.0]),
        )
        .filter(|&eq| !end.view.idle[eq])
        .collect();

    let starts = if mc.kind == ModalType::Ritz {
        let cx = LoadContext {
            model,
            elems: end.view.frames(base),
            shells: end.view.shells(base),
            simplified_walls: end.view.simplified_walls(base),
            simplified_slabs: end.view.simplified_slabs(base),
            node_index: &structure.node_index,
            element_index: &structure.element_index,
            area_index: &structure.area_index,
            inactive,
            ties: &structure.ties,
            map: &structure.map,
            auto_restrained: &structure.restraints.auto_restrained,
            groups: &structure.groups,
            masses: &masses,
            attached: &structure.attached,
            floor: &|g, p| structure.floors.at(model, &structure.groups, g, p),
            periods: &[],
            modes: None,
        };
        let mut out = Vec::with_capacity(mc.starts.len());
        for st in &mc.starts {
            let mut load = match (st.accel, st.loads.as_deref()) {
                (Some(a), _) => accel_load(
                    model,
                    &masses,
                    &structure.ties,
                    &structure.map,
                    a.dir(),
                    mass_centre(model, &masses),
                ),
                (None, Some(loads)) => {
                    let filtered = crate::cases::staged::loads_there(
                        structure,
                        &end.view,
                        &end.model_at_end,
                        loads,
                        &format!("modal case {}", mc.id),
                        named,
                        notes,
                    );
                    let mut rhs = case_loads(&cx, &filtered, None, notes)?.1;
                    crate::cases::staged::check_idle_rhs(structure, &end.view, &mut rhs, named)
                        .map_err(|why| Error::Invalid(format!("modal case {}: {why}", mc.id)))?;
                    rhs
                }
                (None, None) => {
                    return Err(Error::Invalid(format!(
                        "modal case {}: starting load {} has no loads",
                        mc.id,
                        st.name()
                    )))
                }
            };
            for (eq, &is_idle) in end.view.idle.iter().enumerate() {
                if is_idle {
                    load[eq] = 0.0;
                }
            }
            out.push(crate::ritz::Start {
                load,
                cycles: st.cycles,
            });
        }
        out
    } else {
        Vec::new()
    };

    let results = run_on(
        structure,
        &mut factor,
        &matrix,
        &held,
        &end.view.idle,
        Some(&present_joints),
        &starts,
        mc,
        &masses,
        &mut None,
        notes,
    )?;
    Ok(OtherModal {
        id: mc.id.clone(),
        results,
        masses: Some(masses),
        cm_plan: Some(cm_plan),
    })
}
