use super::*;

/// A count read from the file (checked to be 1 or more), or `default` when missing.
pub(super) fn count_or(value: Option<i64>, default: usize) -> usize {
    value.map_or(default, |n| usize::try_from(n).unwrap_or(default).max(1))
}

struct LinearBlocks {
    k_fixed: SymMatrix,
    k_el_base: SymMatrix,
    supported: Vec<usize>,
    support_blocks: Vec<Block>,
}

/// Elastic forces at the static origin, including the rows used for reactions.
pub(super) struct Origin<'a> {
    pub view: &'a StageView,
    pub base: StageBase<'a>,
    pub force: Vec<f64>,
    pub joint: Vec<f64>,
    pub energy: f64,
}

fn staged_linear<'a>(
    structure: &Structure<'_>,
    view: &'a StageView,
    base: StageBase<'a>,
    geo: Option<&[Block]>,
    resources: Resources,
) -> (LinearBlocks, Origin<'a>) {
    let map = view.active_map(&structure.map);
    let mut fixed = SymMatrix::with_resources(map.pattern.clone(), resources);
    let mut elastic = SymMatrix::with_resources(map.pattern.clone(), resources);
    let zero = vec![0.; structure.model.nodes.len() * NDF];
    let supported: Vec<_> = (0..zero.len())
        .filter(|&i| i % NDF < 3 && structure.ties.own[i] && structure.map.eq[i].is_none())
        .collect();
    let mut support_blocks = Vec::new();
    let mut joint = zero.clone();
    let mut energy = 0.;
    let mut add =
        |blk: &Block, v: &[f64], remade: bool, correction: Option<(&Block, Vec<f64>, &[f64])>| {
            if !remade {
                assemble(std::slice::from_ref(blk), &map, &mut fixed);
            }
            assemble(std::slice::from_ref(blk), &map, &mut elastic);
            let n = blk.size();
            if (0..n).any(|a| structure.map.eq[blk.dof(a)].is_none()) {
                support_blocks.push(Block {
                    nodes: blk.nodes.clone(),
                    k: blk.k.clone(),
                });
            }
            for a in 0..n {
                let row = &blk.k[a * n..(a + 1) * n];
                let f = dot(row, v);
                energy += 0.5 * v[a] * f;
                // K(P) acts on movement since entry. Only K(0) acts on free movement.
                joint[blk.dof(a)] += if let Some((first, since, free)) = &correction {
                    dot(row, since) - dot(&first.k[a * n..(a + 1) * n], free)
                } else {
                    f
                };
            }
        };
    let mut links = std::collections::HashMap::new();
    if let Some(laws) = &structure.laws {
        for &li in &laws.links {
            if let Some(b) = view.link_block_index(li) {
                let link = &structure.linear_links[li];
                links.insert(
                    b,
                    link.stiffness_in(laws.free_directions(li))
                        .map(|k| Block::carried(&link.nodes, k, &structure.ties)),
                );
            }
        }
    }
    for (i, blk) in view
        .blocks(base.block_base())
        .take(view.spring_offset())
        .enumerate()
    {
        let Some(blk) = blk else { continue };
        let v = view.block_u(i, blk, &zero);
        if let Some(rest) = links.get(&i) {
            if let Some(rest) = rest {
                add(rest, &v, true, None);
            }
        } else if let Some(kp) = geo.and_then(|g| g.get(i)) {
            add(
                kp,
                &v,
                false,
                view.block_free(i)
                    .map(|free| (blk, view.block_since_start(i, kp, &zero), free)),
            );
        } else {
            add(blk, &v, false, None);
        }
    }
    for sh in view.springs.iter().filter(|s| s.present) {
        let remade = structure
            .laws
            .as_ref()
            .is_some_and(|l| l.joints.iter().any(|(n, _)| *n == sh.node));
        let blk = Block::carried(
            &[sh.node],
            sh.k_rest.iter().flatten().copied().collect(),
            &structure.ties,
        );
        add(&blk, &view.share_block_u(sh, &zero), remade, None);
    }
    // The origin has the locked-in free motion of each timed element.
    // Subtract its force on all carriers, including the support rows.
    for (i, part) in view.parts.iter().enumerate() {
        let Some(time) = part.as_ref().and_then(|p| p.time.as_ref()) else {
            continue;
        };
        let blk = base.block(i);
        let u = view.block_u(i, blk, &zero);
        energy += time.energy - dot(&u, &time.force);
        for (j, f) in time.force.iter().enumerate() {
            joint[blk.dof(j)] -= f
        }
    }
    let mut force = vec![0.; map.n_eq];
    for (&f, e) in joint.iter().zip(&map.eq) {
        if let Some(e) = e {
            force[*e] += f;
        }
    }
    for (e, &idle) in view.idle.iter().enumerate() {
        if idle {
            fixed.add(e, e, 1.);
            elastic.add(e, e, 1.);
        }
    }
    (
        LinearBlocks {
            k_fixed: fixed,
            k_el_base: elastic,
            supported,
            support_blocks,
        },
        Origin {
            view,
            base,
            force,
            joint,
            energy,
        },
    )
}

/// Build the linear tangent and restoring-force matrix in the same block order.
/// Remade blocks contribute their elastic remainder only to the force matrix.
fn assemble_linear_blocks(
    structure: &Structure<'_>,
    blocks: &[Block],
    head_blocks: &[Block],
    mended_eqs: &[usize],
    resources: Resources,
) -> LinearBlocks {
    let model = structure.model;
    let map = &structure.map;
    let n_dofs = model.nodes.len() * NDF;
    let laws = structure.laws.as_ref();
    let n_head = head_blocks.len();
    let base_iter = || head_blocks.iter().chain(blocks[n_head..].iter());

    let mut remade = vec![false; blocks.len()];
    let mut trial_links: Vec<(usize, Option<Block>)> = Vec::new();
    let mut joint_rest_blocks: Vec<(usize, Block)> = Vec::new();
    if let Some(laws) = laws {
        let mut b = structure.frames.len()
            + structure.shells.len()
            + structure.simplified_walls.len()
            + structure.simplified_slabs.len()
            + structure.edge_ties.len()
            + structure.wall_joints.len();
        for (li, l) in structure.linear_links.iter().enumerate() {
            if (0..6).any(|d| !l.fixed[d] && l.k[d] > 0.0) {
                if laws.links.contains(&li) {
                    debug_assert_eq!(
                        blocks[b].nodes,
                        structure.ties.carry(&l.nodes, vec![0.0; 144]).0,
                        "remade block {b} does not match link {}'s carried joints",
                        model.links[l.index].id
                    );
                    remade[b] = true;
                    let rest = l
                        .stiffness_in(laws.free_directions(li))
                        .map(|k| Block::carried(&l.nodes, k, &structure.ties));
                    trial_links.push((b, rest));
                }
                b += 1;
            }
        }
        let springs = &structure.joint_springs;
        for n in 0..springs.spring.len() {
            if springs.spring[n].iter().any(|k| *k > 0.0) || springs.has_spread[n] {
                if let Some((_, rest)) = laws.joints.iter().find(|(j, _)| *j == n) {
                    debug_assert_eq!(
                        blocks[b].nodes,
                        structure.ties.carry(&[n], vec![0.0; 36]).0,
                        "remade block {b} does not match joint {n}'s carried joints"
                    );
                    remade[b] = true;
                    let flat: Vec<f64> = rest.iter().flatten().copied().collect();
                    joint_rest_blocks.push((b, Block::carried(&[n], flat, &structure.ties)));
                }
                b += 1;
            }
        }
    }

    let supported: Vec<usize> = (0..n_dofs)
        .filter(|&kk| kk % NDF < 3 && structure.ties.own[kk] && map.eq[kk].is_none())
        .collect();
    let mut is_supported = vec![false; n_dofs];
    for &kk in &supported {
        is_supported[kk] = true;
    }

    // Mended equations from the base factor: tiny springs kept in forces and tangents.
    let base_mended: Vec<(usize, f64)> = mended_eqs
        .iter()
        .map(|&eq| {
            let mut d = 0.0f64;
            for blk in base_iter() {
                let size = blk.size();
                for a in (0..size).filter(|&a| map.eq[blk.dof(a)] == Some(eq)) {
                    for b in (0..size).filter(|&b| map.eq[blk.dof(b)] == Some(eq)) {
                        d += blk.k[a * size + b];
                    }
                }
            }
            let own = if d.abs() > 0.0 && d.is_finite() {
                d.abs()
            } else {
                1.0
            };
            (eq, crate::sparse::MEND * own)
        })
        .collect();

    let mut k_fixed = SymMatrix::with_resources(map.pattern.clone(), resources);
    let mut k_el_base = SymMatrix::with_resources(map.pattern.clone(), resources);
    let mut support_blocks = Vec::new();
    let touches_support = |blk: &Block| (0..blk.size()).any(|a| is_supported[blk.dof(a)]);

    let mut tl_iter = trial_links.iter().peekable();
    let mut jr_iter = joint_rest_blocks.iter().peekable();
    for (i, blk) in base_iter().enumerate() {
        if !remade[i] {
            assemble(std::slice::from_ref(blk), map, &mut k_fixed);
            assemble(std::slice::from_ref(blk), map, &mut k_el_base);
            if touches_support(blk) {
                support_blocks.push(Block {
                    nodes: blk.nodes.clone(),
                    k: blk.k.clone(),
                });
            }
        } else if let Some((_, rest)) = tl_iter.next_if(|(idx, _)| *idx == i) {
            if let Some(rest) = rest {
                assemble(std::slice::from_ref(rest), map, &mut k_el_base);
                if touches_support(rest) {
                    support_blocks.push(Block {
                        nodes: rest.nodes.clone(),
                        k: rest.k.clone(),
                    });
                }
            }
        } else if let Some((_, rest)) = jr_iter.next_if(|(idx, _)| *idx == i) {
            assemble(std::slice::from_ref(rest), map, &mut k_el_base);
            if touches_support(rest) {
                support_blocks.push(Block {
                    nodes: rest.nodes.clone(),
                    k: rest.k.clone(),
                });
            }
        }
    }
    for &(e, k) in &base_mended {
        k_fixed.add(e, e, k);
        k_el_base.add(e, e, k);
    }

    LinearBlocks {
        k_fixed,
        k_el_base,
        supported,
        support_blocks,
    }
}

/// Builds a [`NonlinearDirect`] stepper and its setup notes for a nonlinear direct history case.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_nonlinear_direct<'a>(
    structure: &'a Structure<'a>,
    blocks: &'a [Block],
    first_order: Option<&'a FirstOrder>,
    mended_eqs: &[usize],
    case: &HistoryCase,
    masses: &[[f64; NDF]],
    modal: Option<&ModalResults>,
    woodbury_limit: usize,
    continued: Option<&'a ContinuedHistory>,
    resources: Resources,
    what: &str,
) -> Result<(NonlinearDirect<'a>, Vec<String>), Error> {
    let model = structure.model;
    let map = &structure.map;
    let n_nodes = model.nodes.len();
    let laws = structure.laws.as_ref();

    let m_mat = assemble_mass_matrix(structure, masses, resources, what)?;
    if !m_mat.diagonal().iter().any(|v| *v > 0.0) {
        return Err(Error::Invalid(format!(
            "{what}: the model has no mass where it can move (give materials a weight or joints a mass)"
        )));
    }

    // Structural element blocks: continued case's geometric stiffness when present,
    // otherwise first-order elastic blocks (without P-Delta preset when `first_order` is kept).
    let geo_blocks: Option<Vec<Block>> = continued
        .and_then(|c| c.geometric.as_ref())
        .map(|(f, sh, sw, ss)| blocks_of(f, sh, sw, ss, &structure.ties));
    // P-Delta from rest (C4b): the run's own blocks, which carry the P-Delta loads' geometric stiffness.
    let head_blocks: &[Block] = match (&geo_blocks, first_order) {
        (Some(gb), _) => gb.as_slice(),
        (None, Some(f)) if !(continued.is_none() && p_delta_from_rest(case)) => f.blocks.as_slice(),
        (None, _) => &[],
    };
    let stage = continued
        .and_then(|c| c.stage.as_ref())
        .map(|s| (&s.view, stage_base(structure, blocks, first_order)));
    let (linear, origin) = match stage {
        Some((v, b)) => {
            let (l, o) = staged_linear(structure, v, b, geo_blocks.as_deref(), resources);
            (l, Some(o))
        }
        None => (
            assemble_linear_blocks(structure, blocks, head_blocks, mended_eqs, resources),
            None,
        ),
    };
    let LinearBlocks {
        k_fixed,
        k_el_base,
        supported,
        support_blocks,
    } = linear;

    let (a0_ray, a1_ray) = case
        .damping
        .as_ref()
        .and_then(|d| d.rayleigh.as_ref())
        .map(|r| damping::coefficients(&r.proportional))
        .unwrap_or((0.0, 0.0));

    let damp_hinges = case
        .damping
        .as_ref()
        .and_then(|d| d.rayleigh.as_ref())
        .and_then(|r| r.hinges)
        .unwrap_or_default();

    let mut notes = Vec::new();
    let (k_damp, tied_stiff) = if a1_ray != 0.0 {
        // Rayleigh stiffness-proportional damping always uses first-order stiffness without
        // geometric stiffness.
        let (kd, tied, warnings) = damping_stiffness_matrix_with_tied(
            structure,
            first_order,
            stage,
            damp_hinges,
            resources,
            what,
        )?;
        notes.extend(warnings);
        (Some(kd), tied)
    } else {
        (None, TiedStiffnessDamping::default())
    };

    // Contact components (gaps, hooks, one-sided springs) contribute `a1 * k` while engaged
    // (`set[ci] == 1`) and `0` while open.
    let contact_damping: Vec<(usize, f64)> = if a1_ray != 0.0 {
        laws.map_or_else(Vec::new, |l| {
            l.components
                .iter()
                .enumerate()
                .filter_map(|(ci, c)| match c.law {
                    Law::Compression { k, .. } | Law::Tension { k, .. }
                        if k > 0.0 && stage.is_none_or(|(v, _)| v.components[ci]) =>
                    {
                        let damped = match c.owner {
                            Owner::Link(li) => structure.linear_links[li].damped,
                            Owner::Joint(_, _) | Owner::Fiber(_) | Owner::FiberLink(_) => true,
                        };
                        damped.then_some((ci, k))
                    }
                    _ => None,
                })
                .collect()
        })
    } else {
        Vec::new()
    };

    let modal_damp = if case.damping.as_ref().is_some_and(|d| d.modal.is_some()) {
        let md_res = modal.ok_or_else(|| {
            Error::Invalid(format!(
                "{what}: modal damping requested, but its modal case has no modes"
            ))
        })?;
        let (term, md_notes) =
            ModalDampingTerm::new(structure, case, md_res, &m_mat, resources, what)?;
        notes.extend(md_notes);
        term
    } else {
        None
    };

    let integ = case.integration.unwrap_or(Integration::Newmark {
        gamma: None,
        beta: None,
    });
    let (gamma, beta, weight) = integ.parameters();
    let kept_policy = case.factor == Some(crate::model::history::FactorPolicy::Kept);
    let tol = case.tolerance.unwrap_or(DEFAULT_NONLINEAR_TOL);
    // A kept factor often converges just inside the limit. Leave room for drift over the record.
    let tol = if kept_policy { tol / 10.0 } else { tol };
    let mend = model.on_instability == OnInstability::Continue;

    let k_el_diag = k_el_base.diagonal();
    let moment_scale = model.units.metres();
    let mut eq_scale = vec![1.0f64; map.n_eq];
    let mut eq_rot = vec![false; map.n_eq];
    for (kk, eq) in map.eq.iter().enumerate() {
        if let Some(e) = *eq {
            if kk % NDF >= 3 {
                eq_scale[e] = moment_scale;
                eq_rot[e] = true;
            }
        }
    }
    let tangent_fibers: Vec<usize> = if a1_ray != 0. {
        use crate::model::history::FiberDamping;
        let fibers = case
            .damping
            .as_ref()
            .and_then(|d| d.rayleigh.as_ref())
            .and_then(|r| r.fibers);
        laws.iter()
            .flat_map(|l| l.components.iter().enumerate())
            .filter_map(|(i, c)| {
                let tangent = match c.owner {
                    Owner::Fiber(_) => fibers == Some(FiberDamping::Tangent),
                    Owner::FiberLink(_) => fibers != Some(FiberDamping::Initial),
                    _ => false,
                };
                (tangent && stage.is_none_or(|(v, _)| v.components[i])).then_some(i)
            })
            .collect()
    } else {
        Vec::new()
    };
    let kept_cost = KeptCost::new(
        &k_fixed,
        &k_el_base,
        k_damp.as_ref(),
        &m_mat,
        a0_ray,
        a1_ray,
        modal_damp.as_ref().map_or(0, |md| md.r),
        laws,
        &contact_damping,
        &tangent_fibers,
    );
    Ok((
        NonlinearDirect {
            structure,
            origin,
            laws,
            n_nodes,
            k_fixed,
            k_el_base,
            k_el_diag,
            moment_scale,
            eq_scale,
            eq_rot,
            support_blocks,
            supported,
            k_damp,
            tied_stiff,
            tangent_fibers,
            contact_damping,
            m_mat,
            a0_ray,
            a1_ray,
            modal_damp,
            gamma,
            beta,
            weight,
            tol,
            max_iter: count_or(
                case.iterations.as_ref().and_then(|i| i.newton),
                MAX_NEWTON_ITER,
            ),
            stall: count_or(case.iterations.as_ref().and_then(|i| i.stall), 0),
            stalls: 0,
            kept_policy,
            kept_cost,
            stiff: laws.map_or_else(Vec::new, |l| {
                l.components
                    .iter()
                    .map(|c| match (&c.law, c.owner) {
                        (Law::Compression { .. } | Law::Tension { .. }, _) => true,
                        (_, Owner::Link(li)) => model.links[structure.linear_links[li].index]
                            .id
                            .0
                            .starts_with("~hinge"),
                        _ => false,
                    })
                    .collect()
            }),
            iteration_counts: Vec::new(),
            carry: match &case.on_no_balance {
                Some(crate::model::history::OnNoBalance::Carry(c)) => {
                    Some((c.limit, count_or(Some(c.in_a_row), 1)))
                }
                _ => None,
            },
            carry_best: None,
            carried: 0,
            carried_in_a_row: 0,
            largest_carried: 0.0,
            mend,
            woodbury_limit,
            resources,
            cached_h: None,
            cached_set: None,
            cached_slopes: Vec::new(),
            effective: Effective::default(),
            factor: None,
            mended: Vec::new(),
            woodbury: None,
            factorizations: 0,
            solves: 0,
            substeps: 0,
            iterations: 0,
            halvings: 0,
            trials_cap: count_or(
                case.line_search.as_ref().and_then(|l| l.trials),
                DEFAULT_TRIALS_CAP,
            ),
            search_tolerance: case
                .line_search
                .as_ref()
                .and_then(|l| l.tolerance)
                .unwrap_or(DEFAULT_SEARCH_TOLERANCE),
            line_search: Cell::new(LineSearchCounts::default()),
            substep_evaluations: Cell::new(Evaluations::default()),
            in_iteration: Cell::new(0),
            #[cfg(test)]
            trial_calls: Cell::new(0),
            reasons: FactorReasons::default(),
            record: FactorRecord::default(),
            times: Cell::new(HistoryTimes::default()),
            factor_bytes: 0,
            modal_bytes: 0,
            attempt: Attempt::default(),
            failed_try: None,
            quiet: false,
            committed_branches: (Vec::new(), Vec::new()),
            t_reached: 0.0,
        },
        notes,
    ))
}

/// Runs a nonlinear direct-integration history case, streaming to `stream` when provided or
/// buffering through `Cases::out`.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_nonlinear_case(
    cases: &mut crate::cases::Cases<'_>,
    case: &HistoryCase,
    kinds: Kinds,
    modal: Option<&ModalResults>,
    woodbury_limit: usize,
    continued: Option<&ContinuedHistory>,
    runs: &Runs<'_>,
    stream: Option<(
        Box<dyn crate::run::history_together::HistoryCaseSink>,
        Option<crate::run::history_together::HistoryRestart>,
    )>,
    stop: &AtomicBool,
    deliver: &mut dyn FnMut(
        Box<dyn crate::run::history_together::HistoryCaseSink>,
        CaseResults,
        CaseResults,
    ) -> Result<(), Error>,
) -> Result<(), Error> {
    let whole = Watch::start();
    let structure = cases.recover.structure;
    let resources = case_resources(structure.resources, structure.map.pattern.factor_entries());
    let model = structure.model;
    let n_nodes = cases.n_nodes;
    let what = format!("history case {}", case.id);

    // A history continuing a nonlinear direct history starts from its end (C4b).
    let earlier = history_start(cases, case, runs, woodbury_limit, stop)?;
    let recover = cases.recover.with_resources(resources);
    let continued = earlier.as_ref().map(|e| &e.continued).or(continued);
    if let Some(named) = &case.continue_from {
        if continued.is_none() {
            return Err(Error::Invalid(format!(
                "{what}: missing continued end state for {named}"
            )));
        }
    }

    let stage = continued.and_then(|c| c.stage.as_deref());
    let base = stage_base(structure, cases.blocks, cases.first_order);
    let (filtered, masses) = history_inputs(structure, case, stage, cases.notes)?;
    let case = &*filtered;
    let (sources, any_pattern) = build_sources_at(
        structure,
        case,
        &masses,
        cases.inactive,
        &what,
        stage.map(|s| (s, base)),
    )?;
    let (mut stepper, mut case_notes) = build_nonlinear_direct(
        structure,
        cases.blocks,
        cases.first_order,
        cases.mended,
        case,
        &masses,
        modal,
        woodbury_limit,
        continued,
        resources,
        &what,
    )?;

    let steps = case.steps;
    let (h_min, h_max) = case.substep_bounds();
    let g = grid(
        steps.count,
        steps.dt,
        sources
            .iter()
            .flat_map(|s| s.signal.knots())
            .collect::<Vec<_>>(),
    );

    let end = steps.count as f64 * steps.dt;
    for s in &sources {
        let h = s.signal.smallest_step();
        if steps.dt > h * (1.0 + 1e-9) {
            case_notes.push(format!(
                "Warning: {what}: its output step {} is longer than its functions' step {h}: peaks between the \
                 samples are missed",
                steps.dt
            ));
            break;
        }
    }
    if let Some(last) = sources
        .iter()
        .map(|s| s.signal.end())
        .fold(None, |a: Option<f64>, e| Some(a.map_or(e, |a| a.max(e))))
    {
        if end < last * (1.0 - 1e-9) {
            case_notes.push(format!(
                "Warning: {what}: it ends at {end} s, before its functions end at {last} s"
            ));
        }
    }
    check_period_substeps(modal, h_max, &what, &mut case_notes);
    case_notes.extend(first_value_note(model, case, &sources, &what));
    if let Some(end) = earlier.as_ref() {
        if let Some(reason) = &end.stopped {
            case_notes.push(format!(
                "Warning: {what}: the history it continues, {}, {reason}: it starts where {} stopped (t = {:.6} s)",
                end.source, end.source, end.time
            ));
        }
    }

    let samples = g.output.len();
    let empty_nodal = vec![0.0f64; n_nodes * NDF];
    let empty_fixed = vec![[0.0f64; 12]; structure.frames.len()];
    let empty_elem_loads: Vec<Vec<crate::elements::LocalLoad>> =
        vec![Vec::new(); structure.frames.len()];
    let empty_shell_loads: Vec<Vec<f64>> = vec![Vec::new(); model.areas.len()];
    let floor =
        |g: &crate::diaphragm::Level, p| structure.floors.at(model, &structure.groups, g, p);
    let load_cx = LoadContext {
        model,
        elems: stage.map_or(&structure.frames[..], |s| s.view.frames(base)),
        shells: stage.map_or(&structure.shells[..], |s| s.view.shells(base)),
        simplified_walls: stage.map_or(&structure.simplified_walls[..], |s| {
            s.view.simplified_walls(base)
        }),
        simplified_slabs: stage.map_or(&structure.simplified_slabs[..], |s| {
            s.view.simplified_slabs(base)
        }),
        node_index: &structure.node_index,
        element_index: &structure.element_index,
        area_index: &structure.area_index,
        inactive: cases.inactive,
        ties: &structure.ties,
        map: &structure.map,
        auto_restrained: &structure.restraints.auto_restrained,
        groups: &structure.groups,
        masses: &masses,
        attached: &structure.attached,
        floor: &floor,
        periods: &[],
        modes: None,
    };

    let staged_rec = stage.map(|s| recover.with_stage(&s.view, base));
    let recover = staged_rec.as_ref().unwrap_or(&recover);
    let geo_rec = continued
        .and_then(|c| c.geometric.as_ref())
        .map(|(f, sh, sw, ss)| recover.with_elements(f, sh, sw, ss, true));
    // P-Delta from rest (C4b): the run's own elements, with the P-Delta loads' geometric stiffness.
    let first_order_rec = cases
        .first_order
        .filter(|_| stage.is_none() && !p_delta_from_rest(case))
        .map(|f| {
            recover.with_elements(
                &f.frames,
                &f.shells,
                &f.simplified_walls,
                &f.simplified_slabs,
                false,
            )
        });
    let base_rec = geo_rec
        .as_ref()
        .or(first_order_rec.as_ref())
        .unwrap_or(recover);
    let frame_elems: &[crate::structure::frame_el::Elem] = continued
        .and_then(|c| c.geometric.as_ref())
        .map(|(f, ..)| f.as_slice())
        .or_else(|| stage.map(|s| s.view.frames(base)))
        .or_else(|| {
            cases
                .first_order
                .filter(|_| !p_delta_from_rest(case))
                .map(|f| f.frames.as_slice())
        })
        .unwrap_or(&structure.frames);
    let all_recover = base_rec.every_kind();
    let (stream, restart) = match stream {
        Some((s, r)) => (Some(s), r),
        None => (None, None),
    };
    let mut recorder = SampleRecorder::new(model, case, samples, kinds, stream);

    let mut state = start_state(structure, &stepper, continued, earlier.as_ref());
    let q_carried = continued.map(|c| c.rhs.as_slice());
    // A start from a nonlinear direct history is in balance under that history's damping and loads; under this
    // case's it is out by its own load at its start and the change of the damping force (run log only).
    if let (Some(end), Some(qc)) = (earlier.as_ref(), q_carried) {
        let own = eval_load(&sources, structure.map.n_eq, g.times[0], true);
        let here = stepper.damping_at(&state.v, &end.branches);
        let norm = |v: &mut dyn Iterator<Item = f64>| v.map(|x| x * x).sum::<f64>().sqrt();
        let out = norm(&mut (0..own.len()).map(|e| own[e] + end.f_damp[e] - here[e]));
        let carried = norm(&mut qc.iter().copied());
        structure.log.line(|| {
            format!(
                "{what}: starts from the end of {} (t = {:.6} s), out of balance there by {out:.3e} (the load \
                 carried {carried:.3e}): its own load at its start and the change of damping",
                end.source, end.time
            )
        });
    }
    let mut interval_substeps = 0u32;

    let mass_damping = stepper.a0_ray;
    // HHT balances the weighted state, not the endpoint. A prescribed
    // initial state with a load jump is not a solved time step either.
    let endpoint = stepper.weight == 1.0;
    let balanced_start = eval_load(&sources, structure.map.n_eq, g.times[0], true)
        .iter()
        .all(|&x| x == 0.0);
    // Nor is a start whose accelerations come from a case with other masses.
    let same_mass = |e: &HistoryEnd| {
        let source = model.history_cases.iter().find(|h| h.id == e.source);
        source.is_none_or(|h| {
            model.same_mass_source(h.mass_source.as_ref(), case.mass_source.as_ref())
        })
    };
    let balanced_start = balanced_start
        && earlier
            .as_ref()
            .is_none_or(|e| e.f_damp == state.f_damp_prev && same_mass(e));
    let record_sample = |recorder: &mut SampleRecorder,
                         k: usize,
                         t: f64,
                         substeps_in_interval: u32,
                         stepper: &NonlinearDirect<'_>,
                         state: &NonlinearState|
     -> Result<(), Error> {
        let u = scatter_displacements(structure, &state.u, n_nodes);
        let loads = if any_pattern {
            let mut lc = LoadCase {
                id: case.id.clone(),
                ..Default::default()
            };
            for src in &sources {
                if let Some(pi) = src.pattern_index {
                    if let Some(loads) = &case.loads[pi].loads {
                        lc.add(loads, src.signal.at(t, k == 0));
                    }
                }
            }
            let (mut ld, _) = case_loads(&load_cx, &lc, None, &mut Vec::new())?;
            if let Some(c) = continued {
                for (a, &b) in ld.nodal.iter_mut().zip(&c.loads.nodal) {
                    *a += b;
                }
                for (a, b) in ld.fixed.iter_mut().zip(&c.loads.fixed) {
                    for i in 0..12 {
                        a[i] += b[i];
                    }
                }
                for (a, b) in ld.elem_loads.iter_mut().zip(&c.loads.elem_loads) {
                    a.extend(b.iter().cloned());
                }
                for (a, b) in ld.shell_loads.iter_mut().zip(&c.loads.shell_loads) {
                    for (x, &y) in a.iter_mut().zip(b) {
                        *x += y;
                    }
                }
                ld.applied_member
                    .extend(c.loads.applied_member.iter().cloned());
            }
            ld
        } else if let Some(c) = continued {
            Loaded {
                id: case.id.clone(),
                combination: None,
                nodal: c.loads.nodal.clone(),
                fixed: c.loads.fixed.clone(),
                elem_loads: c.loads.elem_loads.clone(),
                shell_loads: c.loads.shell_loads.clone(),
                applied_member: c.loads.applied_member.clone(),
                lateral: Vec::new(),
                wind_response: Vec::new(),
            }
        } else {
            Loaded {
                id: case.id.clone(),
                combination: None,
                nodal: empty_nodal.clone(),
                fixed: empty_fixed.clone(),
                elem_loads: empty_elem_loads.clone(),
                shell_loads: empty_shell_loads.clone(),
                applied_member: Vec::new(),
                lateral: Vec::new(),
                wind_response: Vec::new(),
            }
        };
        let ground = eval_ground_accel(&sources, t, k == 0);
        let mut inertia = tied_inertia(
            &all_recover,
            &masses,
            &state.a,
            &state.v,
            mass_damping,
            ground,
        );
        if let Some(e) = &earlier {
            e.ground.add_tied(&mut inertia);
        }
        let link_damping = if (stepper.a1_ray != 0.0 || stepper.modal_damp.is_some())
            && needs_link_damping(structure)
            && state.v.iter().any(|&x| x != 0.0)
        {
            let mut fd = vec![0.0f64; n_nodes * NDF];
            if stepper.a1_ray != 0.0 {
                let v_full = scatter_displacements(structure, &state.v, n_nodes);
                stepper.tied_stiff.add_forces(
                    &structure.ties.own,
                    stepper.a1_ray,
                    &v_full,
                    &mut fd,
                );
                if !stepper.contact_damping.is_empty() || !stepper.tangent_fibers.is_empty() {
                    if let Some(laws) = stepper.laws {
                        let branches = if !stepper.committed_branches.0.is_empty() {
                            Some(&stepper.committed_branches)
                        } else {
                            earlier.as_ref().map(|e| &e.branches)
                        };
                        if let Some((set, slopes)) = branches.filter(|(s, _)| !s.is_empty()) {
                            for (ci, kc) in stepper.damping_changes(laws, set, slopes) {
                                let c = &laws.components[ci];
                                let dv = c.deformation(&v_full);
                                let f = stepper.a1_ray * kc * dv;
                                if f != 0.0 {
                                    for &(dof, coef) in &c.b {
                                        if !structure.ties.own[dof] {
                                            fd[dof] += f * coef;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            if let (Some(md), Some(md_res)) = (stepper.modal_damp.as_ref(), modal) {
                md.add_tied_forces(&structure.ties.own, &masses, md_res, &state.v, &mut fd);
            }
            fd
        } else {
            Vec::new()
        };
        let motion = (endpoint && (k != 0 || balanced_start) && recorder.may_recover_reactions(k))
            .then(|| {
                let mut force = motion_force(
                    &stepper.m_mat,
                    &state.a,
                    &state.f_damp_prev,
                    &sources,
                    t,
                    k == 0,
                );
                if let Some(e) = &earlier {
                    e.ground.add_to(&mut force, -1.0);
                }
                force
            });
        recorder.sample(
            &all_recover
                .with_inertia(&inertia)
                .with_link_damping(&link_damping)
                .with_motion(motion.as_deref()),
            k,
            t,
            substeps_in_interval,
            u,
            &state.v,
            &state.a,
            loads,
            Some(&state.kept),
        )
    };

    // Sample 0 at t = 0 (from rest, zero relative acceleration), or restore from a restart point.
    let (start_j, mut mid_span, mut h_cur) = if let Some(point) = restart {
        let saved_rows = recorder.stream.as_ref().map_or(0, |s| s.saved_rows());
        let res = restart_codec::restore_nonlinear(
            &mut stepper,
            &mut state,
            &mut recorder,
            &point,
            structure.laws.as_ref(),
            frame_elems,
            structure.map.n_eq,
            saved_rows,
            &what,
        )?;
        interval_substeps = res.interval_substeps;
        (res.grid_interval, res.mid_span, res.h_cur)
    } else {
        let recovering = Watch::start();
        let w_before = recorder.writing;
        record_sample(&mut recorder, 0, g.times[0], 0, &stepper, &state)?;
        let rec_s = (recovering.seconds() - (recorder.writing - w_before)).max(0.0);
        stepper.add_time(|t| t.recovery += rec_s);
        (1, None, h_max)
    };

    let mut stopped: Option<String> = None;
    for j in start_j..g.times.len() {
        let ta = g.times[j - 1];
        let tb = g.times[j];
        let span_resume = if j == start_j { mid_span.take() } else { None };
        match stepper.advance_span_from(
            ta,
            tb,
            span_resume,
            steps.dt,
            h_max,
            h_min,
            &mut h_cur,
            &sources,
            q_carried,
            &mut state,
            &what,
            &mut |st, cur_state, t_mid, h_mid, next_h, acc| {
                if let Some(mut w) = recorder.stream.take() {
                    let res = w.checkpoint(&mut || {
                        restart_codec::capture_nonlinear(
                            st,
                            cur_state,
                            &recorder,
                            t_mid,
                            h_mid,
                            next_h,
                            j,
                            acc as usize,
                            interval_substeps,
                        )
                    });
                    recorder.stream = Some(w);
                    if res? {
                        return Err(Error::Invalid("stopped".into()));
                    }
                } else if stop.load(Ordering::Acquire) {
                    return Err(Error::Invalid("stopped".into()));
                }
                Ok(())
            },
        )? {
            Ok(n_sub) => {
                interval_substeps += n_sub;
            }
            Err(reason) => {
                stopped = Some(reason);
                break;
            }
        }
        if recorder.sample_at < samples && g.output[recorder.sample_at] == j {
            let k = recorder.sample_at;
            let recovering = Watch::start();
            let w_before = recorder.writing;
            record_sample(&mut recorder, k, tb, interval_substeps, &stepper, &state)?;
            let rec_s = (recovering.seconds() - (recorder.writing - w_before)).max(0.0);
            stepper.add_time(|t| t.recovery += rec_s);
            interval_substeps = 0;
        }
        if let Some(mut w) = recorder.stream.take() {
            let res = w.checkpoint(&mut || {
                restart_codec::capture_nonlinear(
                    &stepper,
                    &state,
                    &recorder,
                    tb,
                    h_cur,
                    h_cur,
                    j + 1,
                    0,
                    interval_substeps,
                )
            });
            recorder.stream = Some(w);
            if res? {
                return Err(Error::Invalid("stopped".into()));
            }
        } else if stop.load(Ordering::Acquire) {
            return Err(Error::Invalid("stopped".into()));
        }
    }

    let (kept_snapshots, kept_count) = recorder.finish_snapshots()?;
    if let Some(store) = cases.end_points {
        if let Err(e) = store.save_direct(
            structure,
            &case.id,
            stepper.t_reached,
            stopped.as_deref(),
            [&state.u, &state.v, &state.a],
            &state.kept,
            &stepper.committed_branches,
        ) {
            case_notes.push(format!(
                "Warning: could not save end point for {}: {e}",
                case.id.0
            ));
        }
    }
    if let Some(note) = crate::recovery::balance::history_warning(
        &case.id.0,
        &recorder.balance,
        case.tolerance.unwrap_or(DEFAULT_NONLINEAR_TOL),
        stepper.carried != 0,
    ) {
        case_notes.push(note);
    }

    let energy = stepper.energy(&state);
    let mut halvings_tag = if stepper.halvings > 0 {
        format!(", {} halving(s)", stepper.halvings)
    } else {
        String::new()
    };
    // The stall rule's give-ups, only when there are any (a4's lines unchanged otherwise).
    if stepper.stalls > 0 {
        halvings_tag.push_str(&format!(", stalled {}", stepper.stalls));
    }
    // Substeps carried without balance (C7, `on_no_balance` "carry"), only when there are any.
    if stepper.carried > 0 {
        halvings_tag.push_str(&format!(
            ", carried {} (largest relative unbalance {:.3e})",
            stepper.carried, stepper.largest_carried
        ));
    }
    let stopped_tag = match &stopped {
        Some(reason) => format!(", {reason}"),
        None => String::new(),
    };
    let completed = recorder.sample_at.saturating_sub(1);
    let evaluations = stepper.line_search_counts().summary();
    let show_algorithmic = (stepper.weight - 1.0).abs() > 1e-15 || stepper.has_non_memory_law();
    let summary = if show_algorithmic {
        format!(
            "{what}: direct nonlinear ({completed} output steps, {} substeps{halvings_tag}, {} iteration(s), {} factorization(s), {} solve(s), {evaluations}{stopped_tag}); \
             energy: input {:.6e}, kinetic {:.6e}, strain {:.6e}, damping {:.6e}, hysteretic {:.6e}, \
             algorithmic {:.6e}, error {:.3e}",
            stepper.substeps,
            stepper.iterations,
            stepper.factorizations,
            stepper.solves,
            energy.input,
            energy.kinetic,
            energy.strain,
            energy.damping,
            energy.hysteretic,
            energy.algorithmic,
            energy.error
        )
    } else {
        format!(
            "{what}: direct nonlinear ({completed} output steps, {} substeps{halvings_tag}, {} iteration(s), {} factorization(s), {} solve(s), {evaluations}{stopped_tag}); \
             energy: input {:.6e}, kinetic {:.6e}, strain {:.6e}, damping {:.6e}, hysteretic {:.6e}, error {:.3e}",
            stepper.substeps,
            stepper.iterations,
            stepper.factorizations,
            stepper.solves,
            energy.input,
            energy.kinetic,
            energy.strain,
            energy.damping,
            energy.hysteretic,
            energy.error
        )
    };
    let summary = if structure.laws.as_ref().is_some_and(|l| {
        l.components
            .iter()
            .any(|c| matches!(c.owner, Owner::Fiber(_) | Owner::FiberLink(_)))
    }) {
        format!(
            "{summary}, fiber hysteretic {:.6e}",
            energy.fiber_hysteretic
        )
    } else {
        summary
    };
    structure.log.phase(|| summary.clone());
    if stepper.carried > 0 {
        case_notes.push(format!(
            "Warning: {what}: {} substep(s) carried at the smallest substep without balance (on_no_balance \
             \"carry\"), the largest relative unbalance {:.3e}; energy error {:.3e} of an input of {:.3e}",
            stepper.carried, stepper.largest_carried, energy.error, energy.input
        ));
    }
    if let Some(reason) = &stopped {
        case_notes.push(format!("Warning: {what}: {reason}"));
    }
    if let Some(laws) = &structure.laws {
        use crate::structure::laws::PAST_C;
        if !cases.notes.iter().any(|n| n == PAST_C) && laws.past_c(&state.kept) {
            case_notes.push(PAST_C.into());
        }
    }
    for note in &case_notes {
        if note.starts_with("Warning:") {
            structure.log.phase(|| note.clone());
        }
    }
    structure.log.factor_record(
        structure,
        &format!("direct history {}", case.id),
        &stepper.record,
    );
    cases.notes.extend(case_notes);
    cases.notes.push(summary);

    let case_bytes = case_bytes(structure);
    let memory = MemoryByKind {
        factor: stepper.factor_bytes,
        modal_damping: stepper.modal_bytes,
        link_damping: stepper.tied_stiff.bytes(),
        committed: stepper.committed_bytes(&state),
        trial: stepper.trial_bytes(),
        rows: rows_bytes(&recorder.rows, &recorder.history),
        snapshots: kept_count * case_bytes,
        envelopes: recorder.envelope.bytes(case_bytes),
    };
    let streamed_writing = recorder.writing;
    let (mut max, mut min) = recorder
        .envelope
        .finish(case.id.clone(), recorder.sample_at);
    if !max.fiber_walls.is_empty() {
        apply_fiber_kept_extremes(
            structure,
            &state.kept,
            &mut max.fiber_walls,
            &mut min.fiber_walls,
        );
    }
    if let Some(reason) = stopped {
        max.stopped = Some(reason.clone());
        min.stopped = Some(reason);
    }
    take_direct_bounds(&mut cases.order, case, &mut max, &mut min)?;

    cases.clock.lap("history: direct nonlinear");
    let writing = Watch::start();
    if let Some(w) = recorder.stream {
        deliver(w, max, min)?;
    } else {
        let record = HistoryRecord {
            rows: recorder.rows,
            columns: history_columns(model),
            history: recorder.history,
            modes: Vec::new(),
            q: Vec::new(),
            rate: Vec::new(),
            acceleration: Vec::new(),
        };
        let mut head = CaseResults::empty(case.id.clone(), None);
        head.saved = Some(Saved::History);
        head.history = Some(Box::new(record));
        (cases.out)(head)?;
        for (_, snap) in kept_snapshots {
            (cases.out)(snap)?;
        }
        (cases.out)(max)?;
        (cases.out)(min)?;
    }
    stepper.add_time(|t| t.writing += streamed_writing + writing.seconds());
    case_end_block(
        structure,
        &stepper.times.get(),
        whole.seconds(),
        &stepper.reasons,
        &memory,
    );
    // The kept policy, run log only: the accepted substeps by their iterations.
    if stepper.kept_policy {
        structure.log.line(|| {
            let counts: Vec<String> = stepper
                .iteration_counts
                .iter()
                .enumerate()
                .filter(|(_, n)| **n > 0)
                .map(|(k, n)| format!("{k}: {n}"))
                .collect();
            format!(
                "  substeps by iterations (kept factor): {}",
                counts.join(", ")
            )
        });
    }
    Ok(())
}

/// Runs a nonlinear direct history on a prepared model and returns the per-sample kinematics,
/// committed component states, discrete energy balance, stop reason (if any), and notes.
#[cfg(test)]
#[allow(clippy::type_complexity)]
pub(super) fn run_nonlinear_kinematics(
    model: &Model,
    case_id: &str,
    max_iter_override: Option<usize>,
) -> Result<
    (
        Vec<SampleKinematics>,
        Vec<Vec<Option<ComponentState>>>,
        EnergyBalance,
        Option<String>,
        Vec<String>,
    ),
    Error,
> {
    use crate::cases::modal;
    use crate::prepare::prepare;
    use crate::run::setup::Setup;
    use crate::timing::Clock;

    let mut clock = Clock::new();
    let mut notes = Vec::new();
    let options = crate::RunOptions::from_setters();
    let (prepared, prep_notes) = prepare(model)?;
    notes.extend(prep_notes);
    let mut setup = Setup::build(&prepared, &mut notes, &mut clock, &options, None)?;
    let mut run_state = crate::later::RunState::default();
    let mut system =
        setup
            .stiffness
            .factorize(&mut setup.structure, &mut run_state, &mut notes, &mut clock)?;

    let case = prepared
        .history_cases
        .iter()
        .find(|c| c.id.0 == case_id)
        .expect("case id");
    let what = format!("history case {}", case.id);
    let modal_res = if case.uses_modal() {
        let runs = modal::run_selected(
            &setup.structure,
            &mut system,
            setup.inactive,
            &|_| true,
            &mut None,
            &mut notes,
            &mut clock,
        )?;
        runs.into_iter().next().and_then(|o| o.results)
    } else {
        None
    };

    let structure = &setup.structure;
    let n_nodes = setup.n_nodes;
    let masses = direct_masses(structure, case)?;
    let (sources, _) = build_sources(structure, case, &masses, setup.inactive, &what)?;
    let (mut stepper, case_notes) = build_nonlinear_direct(
        structure,
        &setup.stiffness.blocks,
        setup.first_order.as_ref(),
        &[],
        case,
        &masses,
        modal_res.as_ref(),
        64 * 1024 * 1024,
        None,
        case_resources(structure.resources, structure.map.pattern.factor_entries()),
        &what,
    )?;
    if let Some(m) = max_iter_override {
        stepper.max_iter = m;
    }
    notes.extend(case_notes);

    let steps = case.steps;
    let (h_min, h_max) = case.substep_bounds();
    let g = grid(
        steps.count,
        steps.dt,
        sources
            .iter()
            .flat_map(|s| s.signal.knots())
            .collect::<Vec<_>>(),
    );
    let mut state = NonlinearState::rest(structure.map.n_eq, structure.laws.as_ref());
    let mut out = Vec::with_capacity(g.output.len());
    let mut states_out = Vec::with_capacity(g.output.len());

    let push_sample = |k: usize,
                       t: f64,
                       st: &NonlinearState,
                       stepper: &NonlinearDirect<'_>,
                       out: &mut Vec<SampleKinematics>,
                       states_out: &mut Vec<Vec<Option<ComponentState>>>| {
        let u = scatter_displacements(structure, &st.u, n_nodes);
        let v = scatter_displacements(structure, &st.v, n_nodes);
        let a_rel = scatter_displacements(structure, &st.a, n_nodes);
        let ag = eval_ground_accel(&sources, t, k == 0);
        let mut a_abs = a_rel.clone();
        for node in 0..n_nodes {
            for d in 0..3 {
                a_abs[node * NDF + d] += ag[d];
            }
        }
        out.push(SampleKinematics {
            time: t,
            u,
            v,
            a_rel,
            a_abs,
        });
        states_out.push(stepper.kept_states(st));
    };

    push_sample(0, g.times[0], &state, &stepper, &mut out, &mut states_out);
    let mut sample_at = 1usize;
    let mut stopped = None;
    let mut h_cur = h_max;
    for j in 1..g.times.len() {
        let ta = g.times[j - 1];
        let tb = g.times[j];
        match stepper.advance_span(
            ta, tb, steps.dt, h_max, h_min, &mut h_cur, &sources, None, &mut state, &what,
        )? {
            Ok(_) => {}
            Err(reason) => {
                stopped = Some(reason);
                break;
            }
        }
        if sample_at < g.output.len() && g.output[sample_at] == j {
            push_sample(sample_at, tb, &state, &stepper, &mut out, &mut states_out);
            sample_at += 1;
        }
    }
    let energy = stepper.energy(&state);
    Ok((out, states_out, energy, stopped, notes))
}
