//! Helpers of the recovery of element forces.

use crate::axes;
use crate::dof::NDF;
use crate::loads::Resultant;
use crate::model::{coords, ComboType, Id};
use crate::recovery::balance::{self, Balance};
use crate::recovery::links::link_results;
use crate::recovery::Forces;
use crate::results::{CaseResults, ComponentValues, Equilibrium, NodeValues};
use crate::structure::element::{gather, Added, Element, ElementRef};
use crate::structure::hidden::{EdgeTie, WallJoint};
use crate::structure::laws::{Corrections, LinkU1};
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
    /// Keep the host and component order used by Laws::new. A nonlinear
    /// snapshot already contains the stresses, including any unloading.
    pub(super) fn fiber_results(
        &self,
        u: &[f64],
        mut components: Option<&mut Vec<ComponentValues>>,
        kept: Option<&crate::structure::laws::Kept>,
    ) -> Vec<crate::results::FiberWallValues> {
        use crate::results::FiberWallValues;
        use crate::structure::laws::Owner;
        let s = self.structure;
        let mut walls = Vec::new();
        let offset = |index: Option<usize>| {
            if self.frozen.is_some() {
                0.0
            } else {
                index
                    .and_then(|i| self.free.get(i))
                    .copied()
                    .unwrap_or_default()
            }
        };
        let mut states = s
            .laws
            .iter()
            .flat_map(|l| l.components.iter().enumerate())
            .filter(|(_, c)| matches!(c.owner, Owner::Fiber(_)));
        let shells = s.shells.iter().filter_map(|e| {
            Some((
                e.area,
                e.fibers.as_ref()?,
                e.nodes.as_slice(),
                e.arm.as_deref(),
            ))
        });
        let panels = s.simplified_walls.iter().filter_map(|e| {
            Some((
                e.area,
                e.fibers.as_ref()?,
                e.nodes.as_slice(),
                e.arm.as_deref(),
            ))
        });
        for (a, wall, nodes, arm) in shells.chain(panels) {
            let element = &s.model.areas[a].id;
            let mut ends = [0.; 24];
            if self.memory.is_none() && kept.is_none() {
                ends.copy_from_slice(&gather(nodes, u));
                if let Some(e) = arm {
                    crate::arms::to_ends(&mut ends, e);
                }
            }
            let mut out = FiberWallValues {
                element: element.clone(),
                axial: 0.,
                moment: 0.,
                concrete_compression: 0.,
                concrete_tension: 0.,
                steel_compression: 0.,
                steel_tension: 0.,
                steps: None,
                governing: None,
                between_steps: None,
            };
            let mut gov: [Option<crate::results::FiberExtreme>; 4] = [None; 4];
            for (j, row) in wall.rows.iter().enumerate() {
                let index = states.next().map(|(i, c)| {
                    debug_assert_eq!(c.owner, Owner::Fiber(a));
                    i
                });
                let (deformation, force, plastic, tangent, branch) = if let Some(mem) = self.memory
                {
                    let z = match (mem[index.expect("fiber component")], self.stage) {
                        (Some(z), _) => z,
                        (None, Some(_)) => crate::structure::laws::ComponentState {
                            deformation: 0.,
                            force: 0.,
                            plastic: 0.,
                            tangent: 0.,
                            branch: 0,
                        },
                        (None, None) => panic!("fiber state"),
                    };
                    (z.deformation, z.force, z.plastic, z.tangent, z.branch)
                } else if let Some(k) = kept {
                    // Wall resultants and extreme strains need no per-fiber output rows.
                    let i = index.expect("fiber component");
                    (
                        k.d[i],
                        k.memory[i].as_ref().expect("fiber memory").force,
                        0.,
                        0.,
                        0,
                    )
                } else if let (Some((view, _)), Some(laws), Some(i)) = (self.stage, &s.laws, index)
                {
                    if !view.components[i] {
                        (0., 0., 0., 0., 0)
                    } else {
                        let d = view.component_own(i, &laws.components[i], u, offset(index));
                        let (k, b) = match self.frozen {
                            Some((set, slopes)) => (slopes[i], set[i]),
                            None => (row.k, 0),
                        };
                        (d, k * d, 0., k, b)
                    }
                } else {
                    let d = row.own(&ends, offset(index));
                    let (k, b) = match (self.frozen, index) {
                        (Some((set, slopes)), Some(i)) => (slopes[i], set[i]),
                        _ => (row.k, 0),
                    };
                    (d, k * d, 0., k, b)
                };
                out.axial += force;
                out.moment += force * row.x;
                let strain = deformation / wall.height;
                let ext = crate::results::FiberExtreme {
                    fiber: j + 1,
                    position: row.x,
                };
                if row.steel {
                    if strain < out.steel_compression {
                        out.steel_compression = strain;
                        gov[2] = Some(ext);
                    }
                    if strain > out.steel_tension {
                        out.steel_tension = strain;
                        gov[3] = Some(ext);
                    }
                } else {
                    if strain < out.concrete_compression {
                        out.concrete_compression = strain;
                        gov[0] = Some(ext);
                    }
                    if strain > out.concrete_tension {
                        out.concrete_tension = strain;
                        gov[1] = Some(ext);
                    }
                }
                if let Some(components) = &mut components {
                    components.push(ComponentValues {
                        element: element.clone(),
                        direction: format!("fiber.{}", j + 1),
                        deformation,
                        force,
                        plastic,
                        tangent,
                        branch,
                        steps: None,
                    });
                }
            }
            out.governing = gov.iter().any(Option::is_some).then_some(gov);
            walls.push(out);
        }
        let mut link_states = s
            .laws
            .iter()
            .flat_map(|l| l.components.iter().enumerate())
            .filter(|(_, c)| matches!(c.owner, Owner::FiberLink(_)));
        for fl in &s.fiber_links {
            let element = &s.model.links[s.linear_links[fl.link].index].id;
            let mut out = FiberWallValues {
                element: element.clone(),
                axial: 0.,
                moment: 0.,
                concrete_compression: 0.,
                concrete_tension: 0.,
                steel_compression: 0.,
                steel_tension: 0.,
                steps: None,
                governing: None,
                between_steps: None,
            };
            let mut gov: [Option<crate::results::FiberExtreme>; 4] = [None; 4];
            for (j, row) in fl.rows.iter().enumerate() {
                let index = link_states.next().map(|(i, c)| {
                    debug_assert_eq!(c.owner, Owner::FiberLink(fl.link));
                    i
                });
                let (deformation, force, plastic, tangent, branch) = if let Some(mem) = self.memory
                {
                    let z = match (mem[index.expect("fiber link component")], self.stage) {
                        (Some(z), _) => z,
                        (None, Some(_)) => crate::structure::laws::ComponentState {
                            deformation: 0.,
                            force: 0.,
                            plastic: 0.,
                            tangent: 0.,
                            branch: 0,
                        },
                        (None, None) => panic!("fiber link state"),
                    };
                    (z.deformation, z.force, z.plastic, z.tangent, z.branch)
                } else if let Some(k) = kept {
                    let i = index.expect("fiber link component");
                    (
                        k.d[i],
                        k.memory[i].as_ref().expect("fiber link memory").force,
                        0.,
                        0.,
                        0,
                    )
                } else if let (Some((view, _)), Some(laws), Some(i)) = (self.stage, &s.laws, index)
                {
                    if !view.components[i] {
                        (0., 0., 0., 0., 0)
                    } else {
                        let d = view.component_own(i, &laws.components[i], u, offset(index));
                        let (k, b) = match self.frozen {
                            Some((set, slopes)) => (slopes[i], set[i]),
                            None => (row.k, 0),
                        };
                        (d, k * d, 0., k, b)
                    }
                } else {
                    let d =
                        crate::structure::laws::Deformation::new(row.deformation(u), offset(index))
                            .own;
                    let (k, b) = match (self.frozen, index) {
                        (Some((set, slopes)), Some(i)) => (slopes[i], set[i]),
                        _ => (row.k, 0),
                    };
                    (d, k * d, 0., k, b)
                };
                out.axial += force;
                out.moment -= force * row.y;
                let strain = deformation / fl.length;
                let ext = crate::results::FiberExtreme {
                    fiber: j + 1,
                    position: row.y,
                };
                if row.steel {
                    if strain < out.steel_compression {
                        out.steel_compression = strain;
                        gov[2] = Some(ext);
                    }
                    if strain > out.steel_tension {
                        out.steel_tension = strain;
                        gov[3] = Some(ext);
                    }
                } else {
                    if strain < out.concrete_compression {
                        out.concrete_compression = strain;
                        gov[0] = Some(ext);
                    }
                    if strain > out.concrete_tension {
                        out.concrete_tension = strain;
                        gov[1] = Some(ext);
                    }
                }
                if let Some(components) = &mut components {
                    components.push(ComponentValues {
                        element: element.clone(),
                        direction: format!("fiber.{}", j + 1),
                        deformation,
                        force,
                        plastic,
                        tangent,
                        branch,
                        steps: None,
                    });
                }
            }
            out.governing = gov.iter().any(Option::is_some).then_some(gov);
            walls.push(out);
        }
        walls
    }

    pub(super) fn displacements(&self, u: &[f64]) -> Vec<NodeValues<crate::results::Disp>> {
        let model = self.structure.model;
        (0..model.nodes.len())
            .map(|n| {
                let mut v = [0.0; 6];
                v.copy_from_slice(&u[n * NDF..n * NDF + NDF]);
                NodeValues {
                    node: model.nodes[n].id.clone(),
                    values: v.into(),
                }
            })
            .collect()
    }

    pub(super) fn link_components(&self) -> Vec<ComponentValues> {
        #[cfg(test)]
        super::history::count_kind();
        let structure = self.structure;
        let model = structure.model;
        // Laws with memory: what their memory says (never worked out from the displacements).
        match (self.memory, &structure.laws) {
            (Some(states), Some(laws)) => laws
                .components
                .iter()
                .zip(states)
                .filter_map(|(c, s)| {
                    let crate::structure::laws::Owner::Link(li) = c.owner else {
                        return None;
                    };
                    let s = match s {
                        Some(s) => *s,
                        None if self.stage.is_some()
                            && matches!(c.law, crate::structure::laws::Law::Memory(_)) =>
                        {
                            crate::structure::laws::ComponentState {
                                deformation: 0.0,
                                force: 0.0,
                                plastic: 0.0,
                                tangent: 0.0,
                                branch: 0,
                            }
                        }
                        None => return None,
                    };
                    Some(ComponentValues {
                        element: model.links[structure.linear_links[li].index].id.clone(),
                        direction: crate::model::LINK_DIRECTIONS[c.direction].to_string(),
                        deformation: s.deformation,
                        force: s.force,
                        plastic: s.plastic,
                        tangent: s.tangent,
                        branch: s.branch,
                        steps: None,
                    })
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    /// Primary results: displacements, reactions, the equilibrium check, the base reaction and the links'
    /// forces. `need`: per DOF what the elements and springs need minus the applied load.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn primary(
        &self,
        id: Id,
        combination: Option<ComboType>,
        f: &Forces,
        u: &[f64],
        nodal: &[f64],
        applied_member: &[Resultant],
        corrections: Option<&Corrections>,
    ) -> CaseResults {
        let mut case =
            self.primary_fields(id, combination, f, u, nodal, applied_member, corrections);
        case.components = self.link_components();
        case.fiber_walls = self.fiber_results(u, Some(&mut case.components), None);
        case
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn primary_fields(
        &self,
        id: Id,
        combination: Option<ComboType>,
        f: &Forces,
        u: &[f64],
        nodal: &[f64],
        applied_member: &[Resultant],
        corrections: Option<&Corrections>,
    ) -> CaseResults {
        #[cfg(test)]
        super::history::count_kind();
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
        f.each(self.elements(), true, |el, ids, fe| {
            for a in 0..fe.len() {
                need[ids[a / NDF] * NDF + a % NDF] += fe[a];
            }
            if pd_frames
                && matches!(
                    el,
                    ElementRef::Frame(..)
                        | ElementRef::Shell(..)
                        | ElementRef::SimplifiedWall(..)
                        | ElementRef::SimplifiedSlab(..)
                )
            {
                for (c, &n) in ids.iter().enumerate() {
                    let p = coords(&model.nodes[n]);
                    geometric.add(p, &fe[c * NDF..c * NDF + NDF]);
                }
            }
        });
        if let Some((view, _)) = self.stage {
            for n in 0..n_nodes {
                let sp = view.joint_spring_force(n, u);
                for d in 0..NDF {
                    let kk = n * NDF + d;
                    need[kk] += sp[d] + mass_springs[n][d] * u[kk] - nodal[kk];
                }
            }
        } else {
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
        }
        // A nonlinear static case: the springs' laws beyond their linear forces.
        let law = |kk: usize| corrections.map_or(0.0, |c| c.joints[kk]);
        if let Some(c) = corrections {
            for (x, extra) in need.iter_mut().zip(&c.joints) {
                *x += extra;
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
        let mut dynamic = Balance::new(centre);
        // The constraints also supply the inertia at dependent joints. Keep the free
        // equations separate: the balance check needs the full dynamic equation there.
        for (n, force) in self.inertia.as_chunks::<NDF>().0.iter().enumerate() {
            if force.iter().all(|&x| x == 0.0) {
                continue;
            }
            for (x, &v) in need[n * NDF..].iter_mut().zip(force) {
                *x += v;
            }
            for (c, fc) in structure.ties.carried(n, force) {
                let mut held = [0.0; NDF];
                for (d, v) in fc.iter().enumerate() {
                    let k = c * NDF + d;
                    if structure.restraints.restrained[k] && *v != 0.0 {
                        at_carrier[k] += v;
                        held[d] = *v;
                    }
                }
                if self.motion.is_some() && held != [0.0; NDF] {
                    dynamic.add(coords(&model.nodes[c]), &held);
                }
            }
        }
        // On free equations M a + C v - P_ground complements the static
        // residual. Use the carried quantities exactly once, including ties.
        if let Some(motion) = self.motion {
            for (n, node) in model.nodes.iter().enumerate() {
                let mut free = [0.0; NDF];
                for (d, x) in free.iter_mut().enumerate() {
                    let k = n * NDF + d;
                    if let Some(e) = structure.map.eq[k] {
                        *x = motion[e];
                        at_carrier[k] += *x;
                    }
                }
                dynamic.add(coords(node), &free);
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
            let mut r = match self.stage {
                Some((view, _)) => view.joint_spring_force(n, u).map(|x| -x),
                None => structure.joint_springs.at(n).joint_forces(u, ()),
            };
            let added = Added {
                node: n,
                mass_springs,
            };
            for d in 0..NDF {
                r[d] -= added.joint_forces(u, d) + law(n * NDF + d);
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
        let mut sums = vec![(1.0, &applied), (1.0, &react_sum)];
        let scales = if self.motion.is_some() {
            sums.push((-1.0, &dynamic));
            balance::Scales::new(&[&applied, &react_sum, &dynamic])
        } else {
            balance::Scales::new(&[&applied, &react_sum])
        };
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
        // One element, alone (on any thread): the sizes of the terms of each of its forces (row sums of
        // |K_ab u_b|), and, when its unbalance is in the checked sum (`own`), what of that unbalance is
        // forgiven, at its first joint. `loads`: its member loads.
        let one = |ids: &[usize], fe: &[f64], rows: Vec<f64>, loads: &[&Resultant], own: bool| {
            if !own {
                return (rows, None);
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
            (rows, Some((p0, phi)))
        };
        let stage = self.stage;
        let abs_rows =
            |b: usize, ids: &[usize], k: &dyn Fn(usize, usize) -> f64, fe: Option<&[f64]>| {
                let m = NDF * ids.len();
                let values = match stage {
                    None => gather(ids, u),
                    Some((view, base)) => {
                        if !view.part_present(b) {
                            return vec![0.0; m];
                        }
                        if pd_frames {
                            let blk = base.block(b);
                            let mut v = view.element_since_start(b, ids, blk, u);
                            if let Some(free_j) = view.element_free(b, ids, blk) {
                                for (a, f) in v.iter_mut().zip(free_j) {
                                    *a = a.abs() + f.abs();
                                }
                            }
                            v
                        } else {
                            view.element_u(b, ids, base.block(b), u)
                        }
                    }
                };
                (0..m)
                    .map(|a| {
                        let t: f64 = (0..m).map(|b| (k(a, b) * values[b]).abs()).sum();
                        t + fe.map_or(0.0, |fe| fe[a].abs())
                    })
                    .collect::<Vec<f64>>()
            };
        let member_loads = &member_loads;
        let large = self.large.is_some();
        let work = |&(el, ids, fe): &(ElementRef<'_>, &[usize], &[f64])| match el {
            ElementRef::Frame(i, el) => {
                if stage.is_some_and(|(v, _)| !v.frame_present(i)) {
                    return Some((vec![0.0; NDF * ids.len()], None));
                }
                let b = stage.map_or(0, |(v, _)| v.frame_block_index(i));
                let rows = if large {
                    fe.iter().map(|v| v.abs()).collect()
                } else {
                    abs_rows(b, ids, &|a, c| el.k_global[a][c], Some(fe))
                };
                Some(one(ids, fe, rows, &member_loads[i], !pd_frames))
            }
            ElementRef::Shell(i, sh) => {
                let b = stage.map_or(0, |(v, _)| v.shell_block_index(i));
                if stage.is_some_and(|(v, _)| !v.part_present(b)) {
                    return Some((vec![0.0; NDF * ids.len()], None));
                }
                let m = NDF * ids.len();
                let rows = abs_rows(b, ids, &|a, c| sh.k_global[a * m + c], None);
                Some(one(ids, fe, rows, &[], !pd_frames))
            }
            ElementRef::SimplifiedWall(i, sw) => {
                let b = stage.map_or(0, |(v, _)| v.swall_block_index(i));
                if stage.is_some_and(|(v, _)| !v.part_present(b)) {
                    return Some((vec![0.0; NDF * ids.len()], None));
                }
                let m = NDF * ids.len();
                let rows = abs_rows(b, ids, &|a, c| sw.k_global[a * m + c], None);
                Some(one(ids, fe, rows, &[], !pd_frames))
            }
            ElementRef::SimplifiedSlab(i, ss) => {
                let b = stage.map_or(0, |(v, _)| v.sslab_block_index(i));
                if stage.is_some_and(|(v, _)| !v.part_present(b)) {
                    return Some((vec![0.0; NDF * ids.len()], None));
                }
                let m = NDF * ids.len();
                let rows = abs_rows(b, ids, &|a, c| ss.k_global[a * m + c], None);
                Some(one(ids, fe, rows, &[], !pd_frames))
            }
            ElementRef::WallJoint(i, WallJoint { k: kc, .. }) => {
                let b = stage.map_or(0, |(v, _)| v.wall_block_index(i));
                if stage.is_some_and(|(v, _)| !v.part_present(b)) {
                    return Some((vec![0.0; NDF * ids.len()], None));
                }
                let m = NDF * ids.len();
                let rows = abs_rows(b, ids, &|a, c| kc[a * m + c], None);
                Some(one(ids, fe, rows, &[], true))
            }
            ElementRef::EdgeTie(i, EdgeTie { k: kc, .. }) => {
                let b = stage.map_or(0, |(v, _)| v.edge_block_index(i));
                if stage.is_some_and(|(v, _)| !v.part_present(b)) {
                    return Some((vec![0.0; NDF * ids.len()], None));
                }
                let m = NDF * ids.len();
                let rows = abs_rows(b, ids, &|a, c| kc[a * m + c], None);
                Some(one(ids, fe, rows, &[], true))
            }
            ElementRef::Link(..) => {
                let rows: Vec<f64> = fe.iter().map(|v| v.abs()).collect();
                Some(one(ids, fe, rows, &[], true))
            }
            ElementRef::JointSpring(_) | ElementRef::Added(_) => None,
        };
        // Worked out on the run's threads a block at a time; summed here, in the elements' order.
        f.map_each(
            &self.resources,
            self.elements(),
            true,
            |item| (item.1, work(item)),
            |(ids, done)| {
                let Some((rows, phi)) = done else {
                    return;
                };
                for (a, s) in rows.iter().enumerate() {
                    sizes[ids[a / NDF] * NDF + a % NDF] += s;
                }
                if let Some((p0, phi)) = phi {
                    forgiven.add(p0, &phi);
                }
            },
        );
        if let Some((view, _)) = self.stage {
            for n in 0..n_nodes {
                let sp = view.joint_spring_abs(n, u);
                for d in 0..NDF {
                    let kk = n * NDF + d;
                    sizes[kk] += sp[d]
                        + (mass_springs[n][d] * u[kk]).abs()
                        + nodal[kk].abs()
                        + law(kk).abs();
                }
            }
        } else {
            for kk in 0..n_nodes * NDF {
                let (n, d) = (kk / NDF, kk % NDF);
                let joint = &u[n * NDF..(n + 1) * NDF];
                sizes[kk] +=
                    ((structure.joint_springs.spring[n][d] + mass_springs[n][d]) * joint[d]).abs()
                        + nodal[kk].abs()
                        + law(kk).abs();
                if structure.joint_springs.has_spread[n] {
                    sizes[kk] += (0..NDF)
                        .map(|c| (structure.joint_springs.spread[n][d][c] * joint[c]).abs())
                        .sum::<f64>();
                }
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
                if let (Some(motion), Some(e)) = (self.motion, structure.map.eq[k]) {
                    carried_sizes[k] += motion[e].abs();
                }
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

        let shown = self.stage.map(|(v, _)| v.shown(u));
        let disp_u = shown.as_deref().unwrap_or(u);
        let displacements = self.displacements(disp_u);
        let reactions = (0..n_nodes)
            .filter(|&n| {
                structure.restraints.supported[n]
                    || structure.joint_springs.spring[n].iter().any(|k| *k > 0.0)
                    || structure.joint_springs.has_spread[n]
            })
            .map(|n| {
                // Spring forces, plus support reactions at the DOFs the user restrained.
                let mut v = match self.stage {
                    Some((view, _)) => view.joint_spring_force(n, u).map(|x| -x),
                    None => structure.joint_springs.at(n).joint_forces(u, ()),
                };
                for d in 0..NDF {
                    v[d] -= law(n * NDF + d);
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
        if !self.link_damping.is_empty() {
            for (x, &v) in need.iter_mut().zip(self.link_damping) {
                *x += v;
            }
        }
        let links = {
            let _link_time = timing::Span::new("recovery: links");
            let mut fixed = crate::links::fixed_forces(
                &structure.linear_links,
                &structure.fixed_order,
                &structure.ties.taken,
                &need,
            );
            let mut law: Vec<(usize, [Option<f64>; 6])> = Vec::new();
            for (li, d, x) in corrections.iter().flat_map(|c| &c.links) {
                match x {
                    LinkU1::Law(force) => {
                        if law.last().is_none_or(|(l, _)| l != li) {
                            law.push((*li, [None; 6]));
                        }
                        law.last_mut().expect("pushed").1[*d] = Some(*force);
                    }
                    LinkU1::FrozenCorrection(extra) => fixed[*li][*d] += extra,
                }
            }
            link_results(
                model,
                &structure.bodies,
                &structure.linear_links,
                &fixed,
                &need,
                u,
                disp_u,
                self.stage.map(|(v, b)| (v, b.block_base())),
                &law,
            )
        };
        let stage_view = self.stage.map(|(v, _)| v);
        let link_deformations =
            super::laws::link_deformations(model, &structure.linear_links, u, stage_view);
        let soil_pressures = super::laws::soil_pressures(
            model,
            self.shells,
            self.simplified_walls,
            self.simplified_slabs,
            u,
            stage_view,
        );
        CaseResults {
            displacements,
            reactions,
            links,
            link_deformations,
            soil_pressures,
            equilibrium: Some(Equilibrium {
                applied: applied.origin,
                reactions: react_sum,
                relative_error,
                residual,
                error_beyond_roundoff,
                residual_beyond_roundoff,
                amplification,
                limit: None,
                scale: scales.force(),
            }),
            base_reaction: Some(react_sum),
            ..CaseResults::empty(id, combination)
        }
    }
}
