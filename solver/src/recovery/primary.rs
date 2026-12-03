//! Helpers of the recovery of element forces.

use crate::axes;
use crate::dof::NDF;
use crate::loads::Resultant;
use crate::model::{coords, ComboType, Id};
use crate::recovery::balance::{self, Balance};
use crate::recovery::links::link_results;
use crate::recovery::Forces;
use crate::results::{CaseResults, Equilibrium, NodeValues};
use crate::structure::element::{Added, Element, ElementRef};
use crate::structure::hidden::{EdgeTie, WallJoint};
use crate::timing;

/// Adds a nodal force/moment at point `p` to a resultant about the origin.
pub(crate) fn add_about_origin(out: &mut [f64; 6], p: [f64; 3], v: &[f64]) {
    let f = [v[0], v[1], v[2]];
    let m = axes::cross(p, f);
    for d in 0..3 {
        out[d] += f[d];
        out[d + 3] += v[3 + d] + m[d];
    }
}

impl super::Recover<'_> {
    /// Primary results: displacements, reactions, the equilibrium check, the base reaction and the links'
    /// forces. `need`: per DOF what the elements and springs need minus the applied load.
    pub(super) fn primary(
        &self,
        id: Id,
        combination: Option<ComboType>,
        f: &Forces,
        u: &[f64],
        nodal: &[f64],
        applied_member: &[Resultant],
    ) -> CaseResults {
        let structure = self.structure;
        let model = structure.model;
        let n_nodes = model.nodes.len();
        let (centre, pd_frames, mass_springs) =
            (self.plan.centre, self.pd_frames, self.mass_springs);
        let _time = timing::Span::new("recovery: reactions, equilibrium, displacements");
        let mut need = vec![0.0f64; n_nodes * NDF];
        // With P-Delta from loads, the frames' end forces with their geometric stiffness do not balance
        // their loads in moment: the sum of the frames' end forces (and so of the reactions) is off by the
        // P-Delta moments, gathered here (with the member loads) for the equilibrium check.
        let mut geometric = Balance::new(centre);
        f.each(structure, true, |el, ids, fe| {
            for a in 0..fe.len() {
                need[ids[a / NDF] * NDF + a % NDF] += fe[a];
            }
            if pd_frames && matches!(el, ElementRef::Frame(..) | ElementRef::Shell(..)) {
                for (c, &n) in ids.iter().enumerate() {
                    let p = coords(&model.nodes[n]);
                    geometric.add(p, &fe[c * NDF..c * NDF + NDF]);
                }
            }
        });
        for kk in 0..n_nodes * NDF {
            need[kk] += (structure.joint_springs.spring[kk / NDF][kk % NDF]
                + mass_springs[kk / NDF][kk % NDF])
                * u[kk]
                - nodal[kk];
        }
        for n in (0..n_nodes).filter(|&n| structure.joint_springs.has_spread[n]) {
            for r in 0..NDF {
                need[n * NDF + r] += (0..NDF)
                    .map(|c| structure.joint_springs.spread[n][r][c] * u[n * NDF + c])
                    .sum::<f64>();
            }
        }
        // `need` at a slave is the force its rigid links or diaphragm supply. Carried to the masters,
        // it must be zero at free DOFs (K u = F; what is left is the solver residual) and is the
        // support reaction at restrained DOFs.
        let mut at_carrier = vec![0.0f64; n_nodes * NDF];
        for n in 0..n_nodes {
            for (c, fc) in structure.ties.carried(n, &need[n * NDF..n * NDF + NDF]) {
                for (d, v) in fc.iter().enumerate() {
                    at_carrier[c * NDF + d] += v;
                }
            }
        }
        // Equilibrium uses support reactions and spring forces only, so it fails if any load is
        // lost or the solve is wrong; the residual is reported separately. The P-Delta mass method's
        // springs count like springs (and so in the base reaction), though not as joint reactions.
        if pd_frames {
            for r in applied_member {
                geometric.add_resultant(r);
            }
        }
        // A NaN anywhere makes the check fail (`f64::max` would drop it and report 0).
        let nan_max = |m: f64, v: f64| {
            if m.is_nan() || v.is_nan() {
                f64::NAN
            } else {
                m.max(v)
            }
        };
        let mut applied = Balance::new(centre);
        for r in applied_member {
            applied.add_resultant(r);
        }
        let mut react_sum = Balance::new(centre);
        // The largest out-of-balance force and moment at a free DOF.
        let mut residual_max = [0.0f64; 2];
        for n in 0..n_nodes {
            let p = coords(&model.nodes[n]);
            applied.add(p, &nodal[n * NDF..n * NDF + NDF]);
            let mut r = structure.joint_springs.at(n).joint_forces(u, ());
            let added = Added {
                node: n,
                mass_springs,
            };
            for d in 0..NDF {
                r[d] -= added.joint_forces(u, d);
            }
            for d in 0..NDF {
                let k = n * NDF + d;
                if !structure.ties.own[k] {
                    continue;
                }
                if structure.restraints.restrained[k] {
                    r[d] += at_carrier[k];
                } else {
                    residual_max[d / 3] = nan_max(residual_max[d / 3], at_carrier[k].abs());
                }
            }
            react_sum.add(p, &r);
        }
        // Forces and moments each against the size of the loads and reactions (`balance`). With P-Delta
        // the elements' end forces are in the sums but not in the scales: they are many times the loads,
        // and would hide an unbalance of that size.
        let scales = balance::Scales::new(&[&applied, &react_sum]);
        let mut sums = vec![(1.0, &applied), (1.0, &react_sum)];
        if pd_frames {
            sums.push((-1.0, &geometric));
        }
        let relative_error = balance::relative_error(&sums, &scales);
        let residual = nan_max(
            scales.relative(0, residual_max[0]),
            scales.relative(3, residual_max[1]),
        );

        // The round-off rule (docs/SOURCES.md): the checked sum is each element's own unbalance minus
        // the free joints' left-over forces. Each piece is forgiven only its own round-off: `ROUNDOFF`
        // times the sizes of the terms it is summed from, at its own joint or in its own element, never
        // against the model's total. What is forgiven is taken off the sum, which is judged as before.
        // With P-Delta from loads the frames and shells are netted out of the sum by the P-Delta part,
        // so they have nothing to forgive.
        let roundoff = Equilibrium::ROUNDOFF;
        let forgive = balance::forgive;
        // The sizes of the terms summed at each DOF: |K_ij u_j| of every element and spring, the loads.
        let mut sizes = vec![0.0f64; n_nodes * NDF];
        let mut forgiven = Balance::new(centre);
        let mut member_loads: Vec<Vec<&Resultant>> = vec![Vec::new(); structure.frames.len()];
        for r in applied_member {
            member_loads[r.frame].push(r);
        }
        // One element: its joints, its forces at them, the sizes of the terms of each of those forces
        // (row sums of |K_ab u_b|), its member loads; `own`: its unbalance is in the checked sum.
        let mut element =
            |ids: &[usize], fe: &[f64], rows: &[f64], loads: &[&Resultant], own: bool| {
                for (a, s) in rows.iter().enumerate() {
                    sizes[ids[a / NDF] * NDF + a % NDF] += s;
                }
                if !own {
                    return;
                }
                let p0 = coords(&model.nodes[ids[0]]);
                let mut own = balance::Own::new(p0);
                for (c, &n) in ids.iter().enumerate() {
                    let o = c * NDF;
                    let size = |r: std::ops::Range<usize>| rows[r].iter().sum::<f64>();
                    own.add(
                        coords(&model.nodes[n]),
                        &fe[o..o + NDF],
                        (size(o..o + 3), size(o + 3..o + 6)),
                    );
                }
                for r in loads {
                    own.add_resultant(r);
                }
                let phi = own.forgiven(roundoff);
                forgiven.add(p0, &phi);
            };
        let abs_rows = |ids: &[usize], k: &dyn Fn(usize, usize) -> f64, fe: Option<&[f64]>| {
            let m = NDF * ids.len();
            (0..m)
                .map(|a| {
                    let t: f64 = (0..m)
                        .map(|b| (k(a, b) * u[ids[b / NDF] * NDF + b % NDF]).abs())
                        .sum();
                    t + fe.map_or(0.0, |fe| fe[a].abs())
                })
                .collect::<Vec<f64>>()
        };
        f.each(structure, true, |el, ids, fe| match el {
            ElementRef::Frame(i, el) => {
                let rows = abs_rows(ids, &|a, b| el.k_global[a][b], Some(fe));
                element(ids, fe, &rows, &member_loads[i], !pd_frames);
            }
            ElementRef::Shell(_, sh) => {
                let m = NDF * ids.len();
                let rows = abs_rows(ids, &|a, b| sh.k_global[a * m + b], None);
                element(ids, fe, &rows, &[], !pd_frames);
            }
            ElementRef::WallJoint(_, WallJoint { k: kc, .. })
            | ElementRef::EdgeTie(_, EdgeTie { k: kc, .. }) => {
                let m = NDF * ids.len();
                let rows = abs_rows(ids, &|a, b| kc[a * m + b], None);
                element(ids, fe, &rows, &[], true);
            }
            ElementRef::Link(..) => {
                let rows: Vec<f64> = fe.iter().map(|v| v.abs()).collect();
                element(ids, fe, &rows, &[], true);
            }
            ElementRef::JointSpring(_) | ElementRef::Added(_) => {}
        });
        for kk in 0..n_nodes * NDF {
            let (n, d) = (kk / NDF, kk % NDF);
            sizes[kk] += ((structure.joint_springs.spring[n][d] + mass_springs[n][d]) * u[kk])
                .abs()
                + nodal[kk].abs();
            if structure.joint_springs.has_spread[n] {
                sizes[kk] += (0..NDF)
                    .map(|c| (structure.joint_springs.spread[n][d][c] * u[n * NDF + c]).abs())
                    .sum::<f64>();
            }
        }
        let mut carried_sizes = vec![0.0f64; n_nodes * NDF];
        for n in 0..n_nodes {
            for (c, v) in structure
                .ties
                .carried_sizes(n, &sizes[n * NDF..n * NDF + NDF])
            {
                for (d, x) in v.iter().enumerate() {
                    carried_sizes[c * NDF + d] += x;
                }
            }
        }
        // Each free joint's left-over force beyond its own round-off; the largest size of the terms
        // summed at a free joint, relative to the case's scale (the amplification).
        let (mut left_max, mut amplification) = ([0.0f64; 2], 0.0f64);
        for n in 0..n_nodes {
            let mut rho = [0.0; 6];
            for (d, r) in rho.iter_mut().enumerate() {
                let k = n * NDF + d;
                if !structure.ties.own[k] || structure.restraints.restrained[k] {
                    continue;
                }
                let v = at_carrier[k];
                *r = forgive(v, roundoff * carried_sizes[k]);
                left_max[d / 3] = nan_max(left_max[d / 3], (v - *r).abs());
                amplification = nan_max(amplification, scales.relative(d, carried_sizes[k]));
            }
            if rho != [0.0; 6] {
                // The left-over forces enter the checked sum taken off.
                forgiven.add(coords(&model.nodes[n]), &rho.map(|v| -v));
            }
        }
        sums.push((-1.0, &forgiven));
        let error_beyond_roundoff = balance::relative_error(&sums, &scales);
        let residual_beyond_roundoff = nan_max(
            scales.relative(0, left_max[0]),
            scales.relative(3, left_max[1]),
        );
        let react_sum = react_sum.origin;

        let displacements = (0..n_nodes)
            .map(|n| {
                let mut v = [0.0; 6];
                v.copy_from_slice(&u[n * NDF..n * NDF + NDF]);
                NodeValues {
                    node: model.nodes[n].id.clone(),
                    values: v.into(),
                }
            })
            .collect();
        let reactions = (0..n_nodes)
            .filter(|&n| {
                structure.restraints.supported[n]
                    || structure.joint_springs.spring[n].iter().any(|k| *k > 0.0)
                    || structure.joint_springs.has_spread[n]
            })
            .map(|n| {
                // Spring forces, plus support reactions at the DOFs the user restrained.
                let mut v = structure.joint_springs.at(n).joint_forces(u, ());
                for d in 0..NDF {
                    if structure.restraints.user_restrained[n * NDF + d] {
                        v[d] += at_carrier[n * NDF + d];
                    }
                }
                NodeValues {
                    node: model.nodes[n].id.clone(),
                    values: v.into(),
                }
            })
            .collect();
        let links = {
            let _link_time = timing::Span::new("recovery: links");
            let fixed = crate::links::fixed_forces(
                &structure.linear_links,
                &structure.fixed_order,
                &structure.ties.taken,
                &need,
            );
            link_results(
                model,
                &structure.bodies,
                &structure.linear_links,
                &fixed,
                &need,
                u,
            )
        };
        CaseResults {
            displacements,
            reactions,
            links,
            equilibrium: Some(Equilibrium {
                applied: applied.origin,
                reactions: react_sum,
                relative_error,
                residual,
                error_beyond_roundoff,
                residual_beyond_roundoff,
                amplification,
            }),
            base_reaction: Some(react_sum),
            ..CaseResults::empty(id, combination)
        }
    }
}
