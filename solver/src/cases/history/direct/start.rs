use super::*;

/// The end of a nonlinear direct history for the history that continues it (C4b): as a continued case's start
/// (its displacements, its loads at its end time, its memory, its geometric stiffness), with its velocities and
/// accelerations, its own damping force there and its branches at its last substep.
pub(super) struct HistoryEnd {
    pub(super) continued: ContinuedHistory,
    pub(super) v: Vec<f64>,
    pub(super) a: Vec<f64>,
    pub(super) f_damp: Vec<f64>,
    pub(super) branches: (Set, Vec<f64>),
    pub(super) ground: HeldGround,
    /// The source, the time it reached, and why it stopped before its end (None: it reached it).
    pub(super) source: Id,
    pub(super) time: f64,
    pub(super) stopped: Option<String>,
}

/// The ground motion that still acts at the end of a history and of the histories it continues, held like their
/// other loads while the next one runs. Its force is part of the loads carried; the two places that work with mass
/// times acceleration need it by itself. Both lists are empty where nothing is held.
#[derive(Default)]
pub(super) struct HeldGround {
    /// Its force on the equations.
    force: Vec<f64>,
    /// Mass times its acceleration at every joint direction that another joint carries.
    tied: Vec<f64>,
}

impl HeldGround {
    /// What `sources` still do at the time `t` the case reached, with its own `masses`, and what was held before it.
    pub(super) fn at_end(
        rec: &crate::recovery::Recover<'_>,
        masses: &[[f64; NDF]],
        sources: &[DirectSource],
        t: f64,
        before: Option<&HeldGround>,
    ) -> HeldGround {
        let mut force = vec![0.0f64; rec.structure.map.n_eq];
        for src in sources.iter().filter(|s| s.pattern_index.is_none()) {
            let value = src.signal.at(t, false);
            for (f, p) in force.iter_mut().zip(&src.rhs) {
                *f += value * p;
            }
        }
        let ground = eval_ground_accel(sources, t, false);
        let mut tied = rec.tied_mass(masses, |k| ground.get(k % NDF).copied().unwrap_or_default());
        if let Some(b) = before {
            b.add_to(&mut force, 1.0);
            b.add_tied(&mut tied);
        }
        let held = |v: Vec<f64>| {
            if v.iter().any(|&x| x != 0.0) {
                v
            } else {
                Vec::new()
            }
        };
        HeldGround {
            force: held(force),
            tied: held(tied),
        }
    }

    pub(super) fn add_to(&self, force: &mut [f64], factor: f64) {
        for (f, h) in force.iter_mut().zip(&self.force) {
            *f += factor * h;
        }
    }

    pub(super) fn add_tied(&self, tied: &mut [f64]) {
        for (f, h) in tied.iter_mut().zip(&self.tied) {
            *f += h;
        }
    }
}

/// The modal results the direct history `case` takes when it uses its modes, found as `Cases::history` finds them.
pub(super) fn modes_of<'r>(
    model: &crate::model::Model,
    case: &HistoryCase,
    runs: &Runs<'r>,
) -> Result<Option<&'r ModalResults>, Error> {
    if !case.uses_modal() {
        return Ok(None);
    }
    let what = format!("history case {}", case.id);
    let mc = match &case.modal {
        Some(id) => model.modal_case(id),
        None => model.first_modal(),
    }
    .ok_or_else(|| Error::Invalid(format!("{what}: the model has no modal case")))?;
    let run = if Some(&mc.id) == model.first_modal().map(|f| &f.id) {
        runs.first
    } else {
        runs.others.iter().find(|o| o.id == mc.id)
    };
    run.and_then(|o| o.results.as_ref())
        .map(Some)
        .ok_or_else(|| Error::Invalid(format!("{what}: its modal case {} has no modes", mc.id)))
}

/// The end of the nonlinear direct history `case` continues, when it continues one (C4b).
pub(super) fn history_start(
    cases: &mut crate::cases::Cases<'_>,
    case: &HistoryCase,
    runs: &Runs<'_>,
    woodbury_limit: usize,
    stop: &AtomicBool,
) -> Result<Option<HistoryEnd>, Error> {
    let model = cases.recover.structure.model;
    match case
        .continue_from
        .as_ref()
        .and_then(|id| model.history_cases.iter().find(|h| &h.id == id))
    {
        Some(source) => Ok(Some(source_end(cases, source, runs, woodbury_limit, stop)?)),
        None => Ok(None),
    }
}

/// Whether `case` takes the model's P-Delta stiffness from rest (C4b): `"geometry": "p-delta"` on a nonlinear direct
/// history that continues nothing.
pub(super) fn p_delta_from_rest(case: &HistoryCase) -> bool {
    case.continue_from.is_none() && case.geometry == Some(crate::model::Geometry::PDelta)
}

/// The state a nonlinear direct history starts from: rest, a nonlinear static case's end, or a nonlinear direct
/// history's end (`earlier`, C4b).
pub(super) fn start_state(
    structure: &Structure<'_>,
    stepper: &NonlinearDirect<'_>,
    continued: Option<&ContinuedHistory>,
    earlier: Option<&HistoryEnd>,
) -> NonlinearState {
    let laws = structure.laws.as_ref();
    match (continued, earlier) {
        (Some(c), Some(end)) => NonlinearState::from_history(structure, stepper, c, end),
        (Some(c), None) => NonlinearState::from_continued(structure, stepper, laws, c),
        (None, _) => NonlinearState::rest(structure.map.n_eq, laws),
    }
}

/// Use a matching named end point or quietly integrate the source. In either case
/// rebuild its loads at the time reached and retain its own damping and geometry.
pub(super) fn source_end(
    cases: &mut crate::cases::Cases<'_>,
    source: &HistoryCase,
    runs: &Runs<'_>,
    woodbury_limit: usize,
    stop: &AtomicBool,
) -> Result<HistoryEnd, Error> {
    let structure = cases.recover.structure;
    let resources = case_resources(structure.resources, structure.map.pattern.factor_entries());
    let model = structure.model;
    let n_eq = structure.map.n_eq;
    let what = format!("history case {}", source.id);
    let modal = modes_of(model, source, runs)?;
    let mut unused_notes = Vec::new();
    let resolved = damping::resolve_rayleigh(source, modal, &mut unused_notes)?;
    let case: &HistoryCase = &resolved;
    let earlier = history_start(cases, case, runs, woodbury_limit, stop)?;
    let continued = earlier
        .as_ref()
        .map(|e| &e.continued)
        .or_else(|| runs.continued.get(&case.id));
    let stage = continued.and_then(|c| c.stage.as_deref());
    let base = stage_base(structure, cases.blocks, cases.first_order);
    let (filtered, masses) = history_inputs(structure, case, stage, &mut unused_notes)?;
    let case = &*filtered;
    let (sources, _) = build_sources_at(
        structure,
        case,
        &masses,
        cases.inactive,
        &what,
        stage.map(|s| (s, base)),
    )?;
    let (mut stepper, _) = build_nonlinear_direct(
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
    stepper.quiet = true;
    let q_carried = continued.map(|c| c.rhs.as_slice());
    let (u, v, a, kept, branches, time, stopped) = if let Some(end) = cases
        .end_points
        .and_then(|store| store.load_direct(structure, &source.id))
    {
        let state = end.state;
        (
            state.u,
            state.v,
            state.a,
            state.kept,
            end.branches,
            end.time,
            end.stopped,
        )
    } else {
        let mut state = start_state(structure, &stepper, continued, earlier.as_ref());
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
        let mut h_cur = h_max;
        let mut stopped = None;
        stepper.t_reached = g.times[0];
        for j in 1..g.times.len() {
            if let Err(reason) = stepper.advance_span_from(
                g.times[j - 1],
                g.times[j],
                None,
                steps.dt,
                h_max,
                h_min,
                &mut h_cur,
                &sources,
                q_carried,
                &mut state,
                &what,
                &mut |_, _, _, _, _, _| {
                    if stop.load(Ordering::Acquire) {
                        return Err(Error::Invalid("stopped".into()));
                    }
                    Ok(())
                },
            )? {
                stopped = Some(reason);
                break;
            }
            if stop.load(Ordering::Acquire) {
                return Err(Error::Invalid("stopped".into()));
            }
        }
        let time = stepper.t_reached;

        (
            state.u,
            state.v,
            state.a,
            state.kept,
            std::mem::take(&mut stepper.committed_branches),
            time,
            stopped,
        )
    };

    // Its load at the time it reached (from the left, as its last substep took it), on the equations and as loads.
    let mut rhs = eval_load(&sources, n_eq, time, false);
    if let Some(qc) = q_carried {
        for (a, &c) in rhs.iter_mut().zip(qc) {
            *a += c;
        }
    }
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
    let mut lc = LoadCase {
        id: case.id.clone(),
        ..Default::default()
    };
    for src in &sources {
        if let Some(pi) = src.pattern_index {
            if let Some(loads) = &case.loads[pi].loads {
                lc.add(loads, src.signal.at(time, false));
            }
        }
    }
    let (mut loads, _) = case_loads(&load_cx, &lc, None, &mut Vec::new())?;
    if let Some(c) = continued {
        for (a, &b) in loads.nodal.iter_mut().zip(&c.loads.nodal) {
            *a += b;
        }
        for (a, b) in loads.fixed.iter_mut().zip(&c.loads.fixed) {
            for i in 0..12 {
                a[i] += b[i];
            }
        }
        for (a, b) in loads.elem_loads.iter_mut().zip(&c.loads.elem_loads) {
            a.extend(b.iter().cloned());
        }
        for (a, b) in loads.shell_loads.iter_mut().zip(&c.loads.shell_loads) {
            for (x, &y) in a.iter_mut().zip(b) {
                *x += y;
            }
        }
        loads
            .applied_member
            .extend(c.loads.applied_member.iter().cloned());
    }
    // Its geometric stiffness, which the history continuing it keeps: the one it kept, or from rest the model's.
    let geometric = match continued.and_then(|c| c.geometric.clone()) {
        Some(g) => Some(g),
        None if p_delta_from_rest(case) => Some((
            structure.frames.clone(),
            structure.shells.clone(),
            structure.simplified_walls.clone(),
            structure.simplified_slabs.clone(),
        )),
        None => None,
    };
    let f_damp = stepper.damping_at(&v, &branches);
    let kept = structure
        .laws
        .as_ref()
        .filter(|l| l.memory || kept.free.iter().any(|&x| x != 0.0))
        .map(|_| kept);
    Ok(HistoryEnd {
        continued: ContinuedHistory {
            stage: continued.and_then(|c| c.stage.clone()),
            u: scatter_displacements(structure, &u, cases.n_nodes),
            loads,
            rhs,
            kept,
            geometric,
        },
        v,
        a,
        f_damp,
        branches,
        ground: HeldGround::at_end(
            cases.recover,
            &masses,
            &sources,
            time,
            earlier.as_ref().map(|e| &e.ground),
        ),
        source: source.id.clone(),
        time,
        stopped,
    })
}
