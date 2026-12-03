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
/// its cumulative mass ratio (docs/phases/RITZ_PLAN.md, *Outputs and normalization*).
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
/// (docs/phases/PHASE4_PLAN.md, probe findings 4).
#[allow(clippy::too_many_arguments)]
pub(crate) fn modal_case(
    model: &Model,
    mc: &ModalCase,
    starts: &[crate::ritz::Start],
    k: &Factor,
    stiffness: &SymMatrix,
    held: &[usize],
    map: &DofMap,
    ties: &Ties,
    restrained: &[bool],
    masses: &[[f64; NDF]],
    notes: &mut Vec<String>,
) -> Result<Option<ModalResults>, Error> {
    let mut clock = Clock::new();
    let n_nodes = model.nodes.len();
    // Held equations (`k` gives zero there): their mass takes no part, and the count of eigenvalues
    // is taken on the stiffness without them.
    let mut is_held = vec![false; map.n_eq];
    for &e in held {
        is_held[e] = true;
    }
    if !held.is_empty() {
        notes.push(format!(
            "Modal case {}: {} direction(s) without stiffness were held (see the warning about the \
             unstable structure); modes that move the joints next to them are not reliable",
            mc.id,
            held.len()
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
        .filter(|((a, b), _)| !is_held[*a] && !is_held[*b])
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
        if !held.is_empty() {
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

// The modal case, on the factorized stiffness. A Ritz case's starting loads on the equations: an
// acceleration's is each joint's mass in that direction, a load pattern's its loads as in a load case.
pub(crate) fn run(
    structure: &Structure,
    system: &mut Factorized,
    inactive: &'static [usize],
    modal_failed: &mut Option<Id>,
    notes: &mut Vec<String>,
    clock: &mut Clock,
) -> Result<Option<ModalResults>, Error> {
    let model = structure.model;
    let starts = match &model.modal {
        Some(mc) if mc.kind == ModalType::Ritz => {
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
            let mut out = Vec::with_capacity(mc.starts.len());
            for st in &mc.starts {
                let load = match (st.accel, st.loads.as_deref()) {
                    (Some(a), _) => accel_load(
                        model,
                        &structure.masses,
                        &structure.ties,
                        &structure.map,
                        a.dir(),
                        mass_centre(model, &structure.masses),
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
            out
        }
        _ => Vec::new(),
    };
    let modal = match &model.modal {
        Some(mc) => {
            // Directions without stiffness do not move in the modal case (in the static cases they
            // have a tiny stiffness): with one they would be modes of their own, with huge periods.
            let pivots = system.factor.hold(&system.held);
            let made = modal_case(
                model,
                mc,
                &starts,
                &system.factor,
                &system.matrix,
                &system.held,
                &structure.map,
                &structure.ties,
                &structure.restraints.restrained,
                &structure.masses,
                notes,
            );
            system.factor.release(pivots);
            if made.is_err() {
                *modal_failed = Some(mc.id.clone());
            }
            made?
        }
        None => None,
    };
    clock.lap("modal (total)");
    Ok(modal)
}
