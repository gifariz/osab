//! The linear cases, solved in batches and handed to the combination order.

use std::cell::RefCell;
use std::collections::HashMap;

use super::chain::{blocks_of, Chain};
use super::nonlinear_static::size_of;
use super::staged::{
    active_load_from_case, check_idle_rhs, end_tangent, factorize_end_tangent,
    factorize_stage_continue, loads_there, not_run_warning, recover_staged_snapshot,
    solve_staged_end, stage_base, StageEnd, StageStart,
};
use super::{Cases, Displacements};
use crate::cases::modal::OtherModal;
use crate::dof::NDF;
use crate::later::RunState;
use crate::loads::{case_loads, LoadContext, Loaded};
use crate::memory::Plan;
use crate::model::{ComboType, Id, LoadCase};
use crate::nonlinear::Factors;
use crate::results::combine::NOT_RUN_PREFIX;
use crate::results::{FailedCase, ModalResults};
use crate::Error;

impl Cases<'_> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn linear(
        &mut self,
        linear: &[(LoadCase, Option<ComboType>)],
        modal: Option<&ModalResults>,
        run_state: &mut RunState,
        plan: &Plan,
        tangent_modal: &mut Vec<OtherModal>,
        continued_histories: &mut HashMap<Id, super::ContinuedHistory>,
        skipped_histories: &mut HashMap<Id, String>,
        failed: &mut Vec<FailedCase>,
    ) -> Result<(), Error> {
        let recover = self.recover;
        let structure = recover.structure;
        let model = structure.model;
        let n_nodes = self.n_nodes;
        let periods: Vec<(f64, [f64; 6])> = modal
            .iter()
            .flat_map(|m| &m.modes)
            .filter(|md| !md.static_mode)
            .map(|md| (md.period, md.participation))
            .collect();
        // Results worked out later make the wind loads and the seismic loads again: they need the same modes.
        if crate::wind::needs_modes(model) || crate::seismic::needs_modes(model) {
            run_state.modes = modal
                .iter()
                .flat_map(|m| &m.modes)
                .map(|md| {
                    let mut shape = vec![0.0; model.nodes.len() * NDF];
                    for v in &md.shape {
                        if let Some(&j) = structure.node_index.get(&v.node) {
                            shape[j * NDF..j * NDF + NDF].copy_from_slice(&v.values.as_array());
                        }
                    }
                    crate::later::ModeState {
                        period: md.period,
                        eigenvalue: md.eigenvalue,
                        participation: md.participation,
                        static_mode: md.static_mode,
                        shape,
                    }
                })
                .collect();
        }
        // A flexible building's wind needs the modes' shapes at the analysis joints (only then made).
        let dyn_modes: Vec<crate::wind::DynMode> = if crate::wind::needs_modes(model) {
            modal
                .iter()
                .flat_map(|m| &m.modes)
                .filter(|md| !md.static_mode && md.period > 0.0)
                .map(|md| {
                    let mut shape = vec![[0.0; 2]; model.nodes.len()];
                    for v in &md.shape {
                        if let Some(x) = structure
                            .node_index
                            .get(&v.node)
                            .and_then(|&j| shape.get_mut(j))
                        {
                            *x = [v.values.ux, v.values.uy];
                        }
                    }
                    crate::wind::DynMode {
                        // The period (the frequency is filled in later in the run).
                        frequency: 1.0 / md.period,
                        participation: md.participation,
                        shape,
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        let cx = LoadContext {
            model,
            elems: &structure.frames,
            shells: &structure.shells,
            simplified_walls: &structure.simplified_walls,
            simplified_slabs: &structure.simplified_slabs,
            node_index: &structure.node_index,
            element_index: &structure.element_index,
            area_index: &structure.area_index,
            inactive: self.inactive,
            ties: &structure.ties,
            map: &structure.map,
            auto_restrained: &structure.restraints.auto_restrained,
            groups: &structure.groups,
            masses: &structure.masses,
            attached: &structure.attached,
            floor: &|g, p| structure.floors.at(model, &structure.groups, g, p),
            periods: &periods,
            // Given whenever a wind load needs them, also when there are none (its note then says so).
            modes: crate::wind::needs_modes(model).then_some(&dyn_modes[..]),
        };
        // With P-Delta from loads a nonlinear static case's loads are on the first-order frames and shells
        // (released members pass their fixed-end forces on through their own stiffness).
        let cx_first = self.first_order.map(|f| LoadContext {
            elems: &f.frames,
            shells: &f.shells,
            simplified_walls: &f.simplified_walls,
            simplified_slabs: &f.simplified_slabs,
            ..cx
        });
        // The order to solve in: every case at its turn in the results' order; a one-valued combination
        // that is part of a combination with a maximum and a minimum listed before it also ahead of that
        // one (`ahead`: only its values are used then, and its messages are left for its turn).
        let linear_index: HashMap<&Id, usize> = linear
            .iter()
            .enumerate()
            .map(|(i, (c, _))| (&c.id, i))
            .collect();
        let solve_order = self.order.plan();
        // Under P-Delta from loads, a linear case on the unstressed stiffness;
        // otherwise it is on the model's stiffness like any other (P-Delta from the mass stays in it).
        let unstressed = self.unstressed;
        let on_unstressed = |c: &LoadCase| unstressed.is_some() && !c.stiffness.is_model();
        // A nonlinear static case, a linear case on one's end tangent and one on the unstressed stiffness are
        // each solved on their own, apart from the batches (cut there).
        let nonlinear = |id: &Id| {
            let c = &linear[linear_index[id]].0;
            c.nonlinear.is_some() || c.stiffness_from.is_some() || on_unstressed(c)
        };
        let mut batches: Vec<&[(Id, bool)]> = Vec::new();
        let mut from = 0;
        for (i, (id, _)) in solve_order.iter().enumerate() {
            if nonlinear(id) {
                batches.extend(solve_order[from..i].chunks(plan.batch));
                batches.push(&solve_order[i..i + 1]);
                from = i + 1;
            }
        }
        batches.extend(solve_order[from..].chunks(plan.batch));
        // Cases that continue another (`cases::chain`): the levels the nonlinear static cases reached and the
        // end displacements kept for the cases after them.
        let case_of = |id: &Id| linear_index.get(id).map(|&i| &linear[i].0);
        let levels: RefCell<HashMap<Id, f64>> = RefCell::default();
        let level_of = |id: &Id| levels.borrow().get(id).copied().unwrap_or(1.0);
        let chain = Chain {
            case: &case_of,
            level: &level_of,
        };
        let mut kept = chain.kept(linear.iter().map(|(c, _)| c));
        // The modal cases on an end tangent need the named cases' ends too (and the case whose geometric
        // stiffness the named one carries).
        for named in model
            .modal_cases()
            .iter()
            .filter_map(|mc| mc.stiffness_from.as_ref())
            .chain(
                model
                    .buckling_cases
                    .iter()
                    .filter_map(|b| b.stiffness_from.as_ref()),
            )
            .chain(
                model
                    .history_cases
                    .iter()
                    .filter_map(|h| h.continue_from.as_ref()),
            )
            .filter_map(&case_of)
        {
            kept.insert(named.id.clone());
            if let Some(s) = chain.geometry_source(named) {
                kept.insert(s.id.clone());
            }
        }
        let mut ends: HashMap<Id, Vec<f64>> = HashMap::new();
        // Committed end state of each kept staged case (and continuing nonlinear cases after one).
        let mut stage_ends: HashMap<Id, StageEnd> = HashMap::new();
        // Cases not run (stopped staged ancestor, idle load, or singular staged end tangent): id -> why.
        let mut not_run: HashMap<Id, String> = HashMap::new();
        // Staged ends whose frozen end tangent could not be factorized (tried once per named case).
        let mut tangent_failed: HashMap<Id, String> = HashMap::new();
        // The laws with memory's memory at those ends (a model with such laws).
        let mut memories: HashMap<Id, crate::structure::laws::Kept> = HashMap::new();
        let fiber_loads = |kept: Option<&crate::structure::laws::Kept>| {
            structure
                .laws
                .as_ref()
                .zip(kept)
                .map(|(l, m)| {
                    l.fiber_loads(|i, _| m.memory[i].as_ref().expect("fiber memory").force)
                })
                .unwrap_or_default()
        };
        // The last stiffness factorized besides the base for a case on it: an end tangent by the case it is of,
        // or (None) the unstressed stiffness (shared by the cases after it on the same).
        let mut tangent: Option<(Option<Id>, Factors)> = None;
        // Cached frozen end tangent factor + component set/slopes for a staged end (shares the one
        // extra-factor slot with `tangent`: the other is dropped before filling either).
        let mut stage_tangent: Option<(Id, Factors, Vec<u32>, Vec<f64>)> = None;
        for batch in batches {
            let alone = batch.len() == 1 && nonlinear(&batch[0].0);
            // A nonlinear static case with its own P-Delta: its geometric stiffness on the first-order frames
            // and shells (the kept ones with P-Delta from loads).
            let own_pd = alone
                && crate::cases::nonlinear_static::own_p_delta(
                    &linear[linear_index[&batch[0].0]].0,
                );
            let (base_frames, base_shells, base_walls, base_slabs) = match self.first_order {
                Some(f) => (
                    &f.frames[..],
                    &f.shells[..],
                    &f.simplified_walls[..],
                    &f.simplified_slabs[..],
                ),
                None => (
                    &structure.frames[..],
                    &structure.shells[..],
                    &structure.simplified_walls[..],
                    &structure.simplified_slabs[..],
                ),
            };
            let cx = match &cx_first {
                Some(first) if alone => first,
                _ => &cx,
            };
            // A continued case: the end of the case it continues and the loads it carries from it; without
            // its own P-Delta, the frames and shells with the geometric stiffness it keeps (and their blocks).
            let this = alone.then(|| &linear[linear_index[&batch[0].0]].0);
            if let Some(staged_case) = this.filter(|c| !c.stages().is_empty()) {
                use crate::results::{Saved, Step};
                let (id, ahead) = &batch[0];
                let (_, combination) = &linear[linear_index[id]];
                let has_steps = staged_case
                    .nonlinear
                    .as_ref()
                    .is_some_and(|n| n.has_steps());
                let case_res = match self.displacements {
                    Displacements::Stored(_) => {
                        if kept.contains(id) {
                            ends.insert(id.clone(), vec![0.0f64; n_nodes * NDF]);
                        }
                        replay_placeholder(recover, structure, id.clone(), *combination, None)
                    }
                    Displacements::Solve(k) => {
                        let mut unused = Vec::new();
                        let notes: &mut Vec<String> = if *ahead { &mut unused } else { self.notes };
                        let mut initial: Option<StageStart> = None;
                        if let Some(named) = Chain::continues(staged_case) {
                            let stop_why = not_run
                                .get(named)
                                .cloned()
                                .or_else(|| stage_ends.get(named).and_then(|e| e.stopped.clone()));
                            if let Some(why) = stop_why {
                                not_run.insert(id.clone(), why.clone());
                                let msg = not_run_warning(model, "load case", id, &why);
                                if !*ahead {
                                    structure.log.phase(|| msg.clone());
                                }
                                notes.push(msg);
                                let zero = not_run_placeholder(
                                    recover,
                                    structure,
                                    id.clone(),
                                    *combination,
                                    &why,
                                );
                                if has_steps {
                                    let steps_for_order = vec![zero];
                                    self.order.take_steps(id, &steps_for_order)?;
                                    let (mut max, mut min) =
                                        crate::results::combine::bounds_of(&steps_for_order)?;
                                    for (c, step) in [(&mut max, Step::Max), (&mut min, Step::Min)]
                                    {
                                        c.step = Some(step);
                                        c.saved = Some(Saved::Bounds { count: 0 });
                                        c.stopped = Some(format!("{NOT_RUN_PREFIX}{why}"));
                                        c.level = Some(0.0);
                                    }
                                    if !*ahead {
                                        self.order.push_with(
                                            max,
                                            Vec::new(),
                                            vec![min],
                                            self.out,
                                        )?;
                                    }
                                } else if *ahead {
                                    self.order.ahead_full(&zero, None)?;
                                } else {
                                    self.order.push_full(zero, None, self.out)?;
                                }
                                self.clock.lap("cases: combinations, results handed on");
                                continue;
                            }
                            let named_case =
                                case_of(named).expect("a case continues one listed earlier");
                            let named_level = level_of(named);
                            if model.chain_has_staged(named) {
                                let Some(end) = stage_ends.get(named) else {
                                    return Err(Error::Invalid(format!(
                                        "load case {id}: the case it continues, {named}, has no end state"
                                    )));
                                };
                                if named_case.stages().is_empty() && named_level != 1.0 && !*ahead {
                                    notes.push(format!(
                                        "Warning: load case {id} continues from {named}, which stopped at {named_level:.4} of its \
                                         load: it carries that part of {named}'s loads"
                                    ));
                                }
                                initial = Some(StageStart::from_stage_end(end));
                            } else {
                                // Continuing an unstaged nonlinear static case from zero.
                                let Some((u_prev, kept_prev)) = self
                                    .end_points
                                    .and_then(|store| {
                                        store.load_static(structure, named, named_level)
                                    })
                                    .or_else(|| {
                                        Some((
                                            ends.get(named)?.clone(),
                                            memories.get(named).cloned(),
                                        ))
                                    })
                                else {
                                    return Err(Error::Invalid(format!(
                                        "load case {id}: the case it continues, {named}, has no end state"
                                    )));
                                };
                                if named_level != 1.0 && !*ahead {
                                    notes.push(format!(
                                        "Warning: load case {id} continues from {named}, which stopped at {named_level:.4} of its \
                                         load: it carries that part of {named}'s loads"
                                    ));
                                }
                                let base = stage_base(structure, self.blocks, self.first_order);
                                let total_case = chain.total(named_case, named_level);
                                let prev_geo = if let Some(s) = chain.geometry_source(named_case) {
                                    Some(chain.source_elements(
                                        &fiber_loads(memories.get(&s.id)),
                                        cx,
                                        base_frames,
                                        base_shells,
                                        base_walls,
                                        base_slabs,
                                        s,
                                        &ends[&s.id],
                                    )?)
                                } else {
                                    None
                                };
                                initial = Some(StageStart::from_unstaged(
                                    structure,
                                    base,
                                    cx,
                                    total_case,
                                    *combination,
                                    u_prev,
                                    kept_prev,
                                    prev_geo,
                                )?);
                            }
                        }
                        let before = notes.len();
                        let (staged, stage_end) = solve_staged_end(
                            structure,
                            self.blocks,
                            self.first_order,
                            cx,
                            recover,
                            staged_case,
                            *combination,
                            model.on_instability == crate::model::OnInstability::Continue,
                            kept.contains(id),
                            initial,
                            k.resources,
                            notes,
                            None,
                        )?;
                        for note in &notes[before..] {
                            structure.log.phase(|| note.clone());
                        }
                        if let Some(stage_end) = stage_end {
                            ends.insert(id.clone(), staged.u);
                            stage_ends.insert(id.clone(), stage_end);
                        }
                        if has_steps {
                            let stopped = staged.end.stopped.clone();
                            let mut steps = staged.earlier;
                            steps.push(staged.end);
                            self.order.take_steps(id, &steps)?;
                            let (mut max, mut min) = crate::results::combine::bounds_of(&steps)?;
                            // A failure in stage one supplies a zero bound but no converged snapshot.
                            if steps[0].stage.is_none() {
                                steps.clear();
                            }
                            for (c, step) in [(&mut max, Step::Max), (&mut min, Step::Min)] {
                                c.step = Some(step);
                                c.saved = Some(Saved::Bounds { count: steps.len() });
                                c.stopped = stopped.clone();
                                c.level = Some(if steps.is_empty() { 0.0 } else { 1.0 });
                            }
                            if !*ahead {
                                self.order.push_with(max, steps, vec![min], self.out)?;
                            }
                            continue;
                        }
                        staged.end
                    }
                };
                self.clock.lap("cases: staged");
                if *ahead {
                    self.order.ahead_full(&case_res, None)?;
                } else {
                    self.order.push_full(case_res, None, self.out)?;
                }
                self.clock.lap("cases: combinations, results handed on");
                continue;
            }
            if let Some(large_case) = this.filter(|c| {
                c.nonlinear
                    .as_ref()
                    .is_some_and(|n| n.geometry == crate::model::Geometry::Large)
            }) {
                let (id, ahead) = &batch[0];
                let (_, combination) = &linear[linear_index[id]];
                let single = match self.displacements {
                    Displacements::Stored(_) => {
                        replay_placeholder(recover, structure, id.clone(), *combination, None)
                    }
                    Displacements::Solve(k) => {
                        let mut unused = Vec::new();
                        let notes: &mut Vec<String> = if *ahead { &mut unused } else { self.notes };
                        let before = notes.len();
                        let ran = crate::cases::large::run_large(
                            structure,
                            self.blocks,
                            self.first_order,
                            self.mended,
                            cx,
                            recover,
                            large_case,
                            *combination,
                            k,
                            notes,
                        )?;
                        for note in &notes[before..] {
                            structure.log.phase(|| note.clone());
                        }
                        match ran {
                            crate::cases::large::LargeRun::Steps { max, min, steps } => {
                                self.clock.lap("cases: large displacements");
                                self.order.take_steps(id, &steps)?;
                                if !*ahead {
                                    self.order.push_with(*max, steps, vec![*min], self.out)?;
                                }
                                self.clock.lap("cases: combinations, results handed on");
                                continue;
                            }
                            crate::cases::large::LargeRun::Single(res) => *res,
                        }
                    }
                };
                self.clock.lap("cases: large displacements");
                if *ahead {
                    self.order.ahead_full(&single, None)?;
                } else {
                    self.order.push_full(single, None, self.out)?;
                }
                self.clock.lap("cases: combinations, results handed on");
                continue;
            }
            let this_unstressed = this.is_some_and(on_unstressed);
            // Linear case on a staged case's end tangent (or after a staged chain).
            if let Some((case, named)) = this
                .filter(|c| model.chain_has_staged(&c.id))
                .and_then(|c| Some((c, c.stiffness_from.as_ref()?)))
            {
                let (id, ahead) = &batch[0];
                let (_, combination) = &linear[linear_index[id]];
                let hand_on =
                    |order: &mut crate::results::combine::Order<'_>,
                     out: &mut dyn FnMut(crate::results::CaseResults) -> Result<(), Error>,
                     res: crate::results::CaseResults|
                     -> Result<(), Error> {
                        if *ahead {
                            order.ahead_full(&res, None)
                        } else {
                            order.push_full(res, None, out)
                        }
                    };
                match self.displacements {
                    Displacements::Stored(_) => {
                        let res =
                            replay_placeholder(recover, structure, id.clone(), *combination, None);
                        hand_on(&mut self.order, self.out, res)?;
                    }
                    Displacements::Solve(k) => {
                        let mut unused = Vec::new();
                        let notes: &mut Vec<String> = if *ahead { &mut unused } else { self.notes };
                        let emit_not_run =
                            |not_run: &mut HashMap<Id, String>,
                             notes: &mut Vec<String>,
                             why: String| {
                                not_run.insert(id.clone(), why.clone());
                                let msg = not_run_warning(model, "load case", id, &why);
                                if !*ahead {
                                    structure.log.phase(|| msg.clone());
                                }
                                notes.push(msg);
                                not_run_placeholder(
                                    recover,
                                    structure,
                                    id.clone(),
                                    *combination,
                                    &why,
                                )
                            };
                        let stop_why = not_run
                            .get(named)
                            .cloned()
                            .or_else(|| stage_ends.get(named).and_then(|e| e.stopped.clone()))
                            .or_else(|| tangent_failed.get(named).cloned());
                        if let Some(why) = stop_why {
                            let res = emit_not_run(&mut not_run, notes, why);
                            hand_on(&mut self.order, self.out, res)?;
                            self.clock.lap("cases: combinations, results handed on");
                            continue;
                        }
                        let Some(end) = stage_ends.get(named) else {
                            return Err(Error::Invalid(format!(
                                "load case {id}: the case it takes its stiffness from, {named}, has no end state"
                            )));
                        };
                        let before = notes.len();
                        let base = stage_base(structure, self.blocks, self.first_order);
                        let filtered = loads_there(
                            structure,
                            &end.view,
                            &end.model_at_end,
                            case,
                            &format!("load case {id}"),
                            named,
                            notes,
                        );
                        let stage_cx = LoadContext {
                            elems: end.view.frames(base),
                            shells: end.view.shells(base),
                            simplified_walls: end.view.simplified_walls(base),
                            simplified_slabs: end.view.simplified_slabs(base),
                            ..*cx
                        };
                        let (l, mut rhs) = case_loads(&stage_cx, &filtered, *combination, notes)?;
                        if let Err(why) = check_idle_rhs(structure, &end.view, &mut rhs, named) {
                            for note in &notes[before..] {
                                structure.log.phase(|| note.clone());
                            }
                            let res = emit_not_run(&mut not_run, notes, why);
                            hand_on(&mut self.order, self.out, res)?;
                            self.clock.lap("cases: combinations, results handed on");
                            continue;
                        }
                        if stage_tangent.as_ref().is_none_or(|(cid, ..)| cid != named) {
                            drop(tangent.take());
                            drop(stage_tangent.take());
                            let (m, set, slopes) = end_tangent(structure, base, end, k.resources);
                            match factorize_end_tangent(
                                structure,
                                k,
                                m,
                                model.on_instability == crate::model::OnInstability::Continue,
                                &format!("load case {id}"),
                                named,
                                notes,
                            ) {
                                Ok(factors) => {
                                    stage_tangent = Some((named.clone(), factors, set, slopes));
                                }
                                Err(why) => {
                                    tangent_failed.insert(named.clone(), why.clone());
                                    for note in &notes[before..] {
                                        structure.log.phase(|| note.clone());
                                    }
                                    let res = emit_not_run(&mut not_run, notes, why);
                                    hand_on(&mut self.order, self.out, res)?;
                                    self.clock.lap("cases: combinations, results handed on");
                                    continue;
                                }
                            }
                        }
                        for note in &notes[before..] {
                            structure.log.phase(|| note.clone());
                        }
                        let (_, factors, set, slopes) =
                            stage_tangent.as_ref().expect("factorized above");
                        let mut v = rhs;
                        factors.solve(&mut v);
                        let mut u = vec![0.0f64; n_nodes * NDF];
                        for (kk, e) in structure.map.eq.iter().enumerate() {
                            if let Some(e) = e {
                                u[kk] = v[*e];
                            }
                        }
                        structure.ties.place(&mut u);
                        structure.followers.place(&mut u);
                        self.clock.lap("cases: solve");

                        let inc_view = end.view.increment();
                        let staged_view = recover.with_stage(&inc_view, base);
                        let pd_rec = end
                            .geometric
                            .as_ref()
                            .map(|(f, s, w, sl)| staged_view.with_elements(f, s, w, sl, true));
                        let base_rec = pd_rec.as_ref().unwrap_or(&staged_view);
                        let frozen_rec = structure
                            .laws
                            .is_some()
                            .then(|| base_rec.every_kind().frozen(set, slopes));
                        let every_rec = frozen_rec.is_none().then(|| base_rec.every_kind());
                        let making = frozen_rec
                            .as_ref()
                            .or(every_rec.as_ref())
                            .expect("every kind recovery");
                        let mut res = making.case(
                            l.id,
                            l.combination,
                            u,
                            l.nodal,
                            l.fixed,
                            l.elem_loads,
                            l.shell_loads,
                            l.applied_member,
                            false,
                            true,
                        );
                        res.lateral_loads = l.lateral;
                        res.wind_response = l.wind_response;
                        self.clock.lap("cases: forces, reactions, checks");
                        hand_on(&mut self.order, self.out, res)?;
                    }
                }
                self.clock.lap("cases: combinations, results handed on");
                continue;
            }
            // Nonlinear static case continuing a staged end (or a nonlinear case after one).
            if let Some((case, named)) = this
                .filter(|c| model.chain_has_staged(&c.id))
                .and_then(|c| Some((c, Chain::continues(c)?)))
            {
                use crate::results::{Saved, Step};
                let (id, ahead) = &batch[0];
                let (_, combination) = &linear[linear_index[id]];
                let has_steps = case.nonlinear.as_ref().is_some_and(|n| n.has_steps());
                let hand_on =
                    |order: &mut crate::results::combine::Order<'_>,
                     out: &mut dyn FnMut(crate::results::CaseResults) -> Result<(), Error>,
                     res: crate::results::CaseResults|
                     -> Result<(), Error> {
                        if *ahead {
                            order.ahead_full(&res, None)
                        } else {
                            order.push_full(res, None, out)
                        }
                    };
                match self.displacements {
                    Displacements::Stored(_) => {
                        if kept.contains(id) {
                            ends.insert(id.clone(), vec![0.0f64; n_nodes * NDF]);
                        }
                        let res =
                            replay_placeholder(recover, structure, id.clone(), *combination, None);
                        if has_steps {
                            let steps_for_order = vec![res];
                            self.order.take_steps(id, &steps_for_order)?;
                            let (mut max, mut min) =
                                crate::results::combine::bounds_of(&steps_for_order)?;
                            for (c, step) in [(&mut max, Step::Max), (&mut min, Step::Min)] {
                                c.step = Some(step);
                                c.saved = Some(Saved::Bounds { count: 0 });
                                c.level = Some(0.0);
                            }
                            if !*ahead {
                                self.order.push_with(max, Vec::new(), vec![min], self.out)?;
                            }
                        } else {
                            hand_on(&mut self.order, self.out, res)?;
                        }
                    }
                    Displacements::Solve(k) => {
                        let mut unused = Vec::new();
                        let notes: &mut Vec<String> = if *ahead { &mut unused } else { self.notes };
                        let emit_not_run = |order: &mut crate::results::combine::Order<'_>,
                                            out: &mut dyn FnMut(
                            crate::results::CaseResults,
                        )
                            -> Result<(), Error>,
                                            not_run: &mut HashMap<Id, String>,
                                            notes: &mut Vec<String>,
                                            why: String|
                         -> Result<(), Error> {
                            not_run.insert(id.clone(), why.clone());
                            let msg = not_run_warning(model, "load case", id, &why);
                            if !*ahead {
                                structure.log.phase(|| msg.clone());
                            }
                            notes.push(msg);
                            let zero = not_run_placeholder(
                                recover,
                                structure,
                                id.clone(),
                                *combination,
                                &why,
                            );
                            if has_steps {
                                let steps_for_order = vec![zero];
                                order.take_steps(id, &steps_for_order)?;
                                let (mut max, mut min) =
                                    crate::results::combine::bounds_of(&steps_for_order)?;
                                for (c, step) in [(&mut max, Step::Max), (&mut min, Step::Min)] {
                                    c.step = Some(step);
                                    c.saved = Some(Saved::Bounds { count: 0 });
                                    c.stopped = Some(format!("{NOT_RUN_PREFIX}{why}"));
                                    c.level = Some(0.0);
                                }
                                if !*ahead {
                                    order.push_with(max, Vec::new(), vec![min], out)?;
                                }
                                Ok(())
                            } else {
                                hand_on(order, out, zero)
                            }
                        };
                        let stop_why = not_run
                            .get(named)
                            .cloned()
                            .or_else(|| stage_ends.get(named).and_then(|e| e.stopped.clone()));
                        if let Some(why) = stop_why {
                            emit_not_run(&mut self.order, self.out, &mut not_run, notes, why)?;
                            self.clock.lap("cases: combinations, results handed on");
                            continue;
                        }
                        let mut new_stage_end: Option<StageEnd> = None;
                        let mut deferred_not_run: Option<String> = None;
                        {
                            let Some(end) = stage_ends.get(named) else {
                                return Err(Error::Invalid(format!(
                                    "load case {id}: the case it continues, {named}, has no end state"
                                )));
                            };
                            let before = notes.len();
                            let named_case =
                                case_of(named).expect("a case continues one listed earlier");
                            let named_level = level_of(named);
                            if named_case.stages().is_empty() && named_level != 1.0 && !*ahead {
                                notes.push(format!(
                                    "Warning: load case {id} continues from {named}, which stopped at {named_level:.4} of its \
                                     load: it carries that part of {named}'s loads"
                                ));
                            }
                            let mut view_from_end = end.view.clone();
                            view_from_end.origin = Some(end.u.clone());
                            let base = stage_base(structure, self.blocks, self.first_order);
                            let filtered_own = loads_there(
                                structure,
                                &view_from_end,
                                &end.model_at_end,
                                case,
                                &format!("load case {id}"),
                                named,
                                notes,
                            );
                            let stage_cx = LoadContext {
                                elems: view_from_end.frames(base),
                                shells: view_from_end.shells(base),
                                simplified_walls: view_from_end.simplified_walls(base),
                                simplified_slabs: view_from_end.simplified_slabs(base),
                                ..*cx
                            };
                            let (own_loaded, mut own_rhs) =
                                case_loads(&stage_cx, &filtered_own, *combination, notes)?;
                            if let Err(why) =
                                check_idle_rhs(structure, &view_from_end, &mut own_rhs, named)
                            {
                                for note in &notes[before..] {
                                    structure.log.phase(|| note.clone());
                                }
                                deferred_not_run = Some(why);
                            } else {
                                drop(tangent.take());
                                drop(stage_tangent.take());
                                let mend =
                                    model.on_instability == crate::model::OnInstability::Continue;
                                match factorize_stage_continue(
                                    structure,
                                    base,
                                    end,
                                    mend,
                                    k.resources,
                                    &format!("load case {id}"),
                                    named,
                                    notes,
                                ) {
                                    Err(why) => {
                                        for note in &notes[before..] {
                                            structure.log.phase(|| note.clone());
                                        }
                                        deferred_not_run = Some(why);
                                    }
                                    Ok((start_factor, start_mended, start_base_set)) => {
                                        let own_geo = own_pd.then(|| {
                                            crate::cases::nonlinear_static::OwnGeometry {
                                                frames: view_from_end.frames(base),
                                                shells: view_from_end.shells(base),
                                                simplified_walls: view_from_end
                                                    .simplified_walls(base),
                                                simplified_slabs: view_from_end
                                                    .simplified_slabs(base),
                                                fixed: &own_loaded.fixed,
                                                elem_loads: &own_loaded.elem_loads,
                                                carried: Some((
                                                    &end.loaded.fixed,
                                                    &end.loaded.elem_loads,
                                                )),
                                            }
                                        });
                                        let mut solved =
                                            crate::cases::nonlinear_static::solve_case_staged(
                                                structure,
                                                self.blocks,
                                                own_geo,
                                                crate::cases::nonlinear_static::StageContinue {
                                                    view: &view_from_end,
                                                    base,
                                                    stage_geo: (!own_pd)
                                                        .then_some(end.geo_blocks.as_deref())
                                                        .flatten(),
                                                    carried_rhs: &end.rhs,
                                                    kept: end.kept.as_ref(),
                                                    base_set: start_base_set,
                                                    reference: end.largest_load,
                                                },
                                                &start_factor,
                                                mend,
                                                &start_mended,
                                                id,
                                                &own_rhs,
                                                notes,
                                            );
                                        drop(start_factor);
                                        if let (Some(laws), Some(k_end)) =
                                            (&structure.laws, solved.kept.as_ref())
                                        {
                                            use crate::structure::laws::PAST_C;
                                            if !notes.iter().any(|n| n == PAST_C)
                                                && laws.past_c(k_end)
                                            {
                                                notes.push(PAST_C.into());
                                            }
                                        }
                                        for note in &notes[before..] {
                                            structure.log.phase(|| note.clone());
                                        }
                                        self.clock.lap("cases: solve");

                                        let total_case_at = |lvl: f64| -> LoadCase {
                                            let mut sum = end.sum_case.clone();
                                            sum.id = id.clone();
                                            if lvl != 0.0 {
                                                sum.add(&filtered_own, lvl);
                                            }
                                            sum
                                        };
                                        let kept_geo_ref =
                                            (!own_pd).then_some(end.geometric.as_ref()).flatten();
                                        let tolerance =
                                            case.nonlinear.as_ref().and_then(|n| n.tolerance);
                                        let eq_limit =
                                            crate::recovery::balance::reported_limit(tolerance);
                                        let end_level = solved.level;
                                        levels.borrow_mut().insert(id.clone(), end_level);

                                        if kept.contains(id) {
                                            let total_u: Vec<f64> = end
                                                .u
                                                .iter()
                                                .zip(&solved.u)
                                                .map(|(a, b)| a + b)
                                                .collect();
                                            let end_sum = total_case_at(end_level);
                                            let (end_l, mut end_rhs) = case_loads(
                                                &stage_cx,
                                                &end_sum,
                                                *combination,
                                                &mut Vec::new(),
                                            )?;
                                            for (eq, &idle) in end.view.idle.iter().enumerate() {
                                                if idle {
                                                    end_rhs[eq] = 0.0;
                                                }
                                            }
                                            let (new_geo, new_geo_blocks) = if own_pd {
                                                let fibers = structure
                                                    .laws
                                                    .as_ref()
                                                    .map(|l| {
                                                        l.fiber_loads_in(
                                                            Some(&end.view.components),
                                                            |i, _| {
                                                                solved
                                                                    .components
                                                                    .get(i)
                                                                    .and_then(|s| s.as_ref())
                                                                    .map_or(0.0, |s| s.force)
                                                            },
                                                        )
                                                    })
                                                    .unwrap_or_default();
                                                let elems =
                                                    crate::cases::pdelta::with_geometry_staged(
                                                        &view_from_end,
                                                        base.block_base(),
                                                        &fibers,
                                                        view_from_end.frames(base),
                                                        view_from_end.shells(base),
                                                        view_from_end.simplified_walls(base),
                                                        view_from_end.simplified_slabs(base),
                                                        &solved.u,
                                                        &end_l.fixed,
                                                        &end_l.elem_loads,
                                                    );
                                                let gb = blocks_of(
                                                    &elems.0,
                                                    &elems.1,
                                                    &elems.2,
                                                    &elems.3,
                                                    &structure.ties,
                                                );
                                                (Some(elems), Some(gb))
                                            } else {
                                                (end.geometric.clone(), end.geo_blocks.clone())
                                            };
                                            let mut active_loads = end.active_loads.clone();
                                            if end_level != 0.0 {
                                                active_loads.push(active_load_from_case(
                                                    model,
                                                    &end.view,
                                                    &filtered_own,
                                                    end_level,
                                                ));
                                            }
                                            let ref_load = end.largest_load.max(size_of(&end_rhs));
                                            new_stage_end = Some(StageEnd {
                                                clock: end.clock.clone(),
                                                view: end.view.clone(),
                                                u: total_u,
                                                active_loads,
                                                sum_case: end_sum,
                                                loaded: end_l,
                                                rhs: end_rhs,
                                                kept: solved.kept.clone(),
                                                geometric: new_geo,
                                                geo_blocks: new_geo_blocks,
                                                largest_load: ref_load,
                                                ever_frames: end.ever_frames.clone(),
                                                ever_areas: end.ever_areas.clone(),
                                                ever_links: end.ever_links.clone(),
                                                stopped: None,
                                                model_at_end: end.model_at_end.clone(),
                                            });
                                        }

                                        let free = solved
                                            .kept
                                            .as_ref()
                                            .map_or(&[][..], |k| k.free.as_slice());
                                        if !solved.steps.is_empty() {
                                            let steps = std::mem::take(&mut solved.steps);
                                            let stopped = solved.stopped.take();
                                            let mut results = Vec::with_capacity(steps.len());
                                            let mut full = Vec::with_capacity(steps.len());
                                            let mut balance = Vec::with_capacity(steps.len());
                                            for (idx, st) in steps.iter().enumerate() {
                                                let l = case_loads(
                                                    &stage_cx,
                                                    &total_case_at(st.level),
                                                    *combination,
                                                    &mut Vec::new(),
                                                )?
                                                .0;
                                                let mut every = recover_staged_snapshot(
                                                    recover,
                                                    structure,
                                                    &view_from_end,
                                                    base,
                                                    own_pd,
                                                    kept_geo_ref,
                                                    id.clone(),
                                                    *combination,
                                                    st.u.clone(),
                                                    l,
                                                    &st.components,
                                                    free,
                                                    eq_limit,
                                                );
                                                if let Some(e) = &every.equilibrium {
                                                    let b =
                                                        crate::recovery::balance::beyond_roundoff(
                                                            e.error_beyond_roundoff,
                                                            e.residual_beyond_roundoff,
                                                        );
                                                    balance.push((b, e.scale));
                                                }
                                                every.level = Some(st.level);
                                                every.step = Some(Step::Number(idx));
                                                every.saved = Some(Saved::Step { snapshot: true });
                                                results.push(every.clone());
                                                full.push(every);
                                            }
                                            if let Some(note) =
                                                crate::recovery::balance::steps_warning(
                                                    &id.0, &balance, tolerance,
                                                )
                                            {
                                                structure.log.phase(|| note.clone());
                                                if !*ahead {
                                                    notes.push(note);
                                                }
                                            }
                                            self.order.take_steps(id, &full)?;
                                            let (mut max, mut min) =
                                                crate::results::combine::bounds_of(&full)?;
                                            drop(full);
                                            for (c, step) in
                                                [(&mut max, Step::Max), (&mut min, Step::Min)]
                                            {
                                                c.step = Some(step);
                                                c.level = Some(end_level);
                                                c.saved = Some(Saved::Bounds {
                                                    count: results.len(),
                                                });
                                                c.stopped = stopped.clone();
                                            }
                                            self.clock.lap("cases: forces, reactions, checks");
                                            if !*ahead {
                                                self.order.push_with(
                                                    max,
                                                    results,
                                                    vec![min],
                                                    self.out,
                                                )?;
                                            }
                                        } else {
                                            let l = case_loads(
                                                &stage_cx,
                                                &total_case_at(end_level),
                                                *combination,
                                                &mut Vec::new(),
                                            )?
                                            .0;
                                            let mut res = recover_staged_snapshot(
                                                recover,
                                                structure,
                                                &view_from_end,
                                                base,
                                                own_pd,
                                                kept_geo_ref,
                                                id.clone(),
                                                *combination,
                                                solved.u,
                                                l,
                                                &solved.components,
                                                free,
                                                eq_limit,
                                            );
                                            res.level = Some(end_level);
                                            res.lateral_loads = own_loaded.lateral;
                                            res.wind_response = own_loaded.wind_response;
                                            self.clock.lap("cases: forces, reactions, checks");
                                            hand_on(&mut self.order, self.out, res)?;
                                        }
                                    }
                                }
                            }
                        }
                        if let Some(why) = deferred_not_run {
                            emit_not_run(&mut self.order, self.out, &mut not_run, notes, why)?;
                        } else if let Some(se) = new_stage_end {
                            ends.insert(id.clone(), se.u.clone());
                            stage_ends.insert(id.clone(), se);
                        }
                    }
                }
                self.clock.lap("cases: combinations, results handed on");
                continue;
            }
            let mut carried: Option<(Vec<f64>, Loaded, Vec<f64>)> = None;
            let mut carried_kept: Option<crate::structure::laws::Kept> = None;
            let mut kept_elements: Option<super::chain::GeometricElems> = None;
            // A linear case on a nonlinear static case's end tangent: that case's end and its laws' set there.
            let on_tangent = this.and_then(|c| c.stiffness_from.as_ref());
            let mut frozen: Option<(Vec<f64>, Vec<u32>, Vec<f64>)> = None;
            if let Some(named) = on_tangent {
                let named_case = case_of(named).expect("a case names one listed earlier");
                let Some(u) = ends.get(named).cloned() else {
                    return Err(Error::Invalid(format!(
                        "load case {}: the case it takes its stiffness from, {named}, has no end state",
                        batch[0].0
                    )));
                };
                let (set, slopes) = structure
                    .laws
                    .as_ref()
                    .map_or_else(Default::default, |l| l.set_at(&u, memories.get(named)));
                frozen = Some((u, set, slopes));
                if let Some(s) = chain.geometry_source(named_case) {
                    kept_elements = Some(chain.source_elements(
                        &fiber_loads(memories.get(&s.id)),
                        cx,
                        base_frames,
                        base_shells,
                        base_walls,
                        base_slabs,
                        s,
                        &ends[&s.id],
                    )?);
                }
            }
            if let Some((this, named)) = this.and_then(|c| Some((c, Chain::continues(c)?))) {
                let named_case = case_of(named).expect("a case continues one listed earlier");
                let named_level = level_of(named);
                let Some((u, kept)) = self
                    .end_points
                    .filter(|_| !model.chain_has_staged(named))
                    .and_then(|store| store.load_static(structure, named, named_level))
                    .or_else(|| Some((ends.get(named)?.clone(), memories.get(named).cloned())))
                else {
                    return Err(Error::Invalid(format!(
                        "load case {}: the case it continues, {named}, has no end state",
                        this.id
                    )));
                };
                if named_level != 1.0 && !batch[0].1 {
                    self.notes.push(format!(
                        "Warning: load case {} continues from {named}, which stopped at {named_level:.4} of its \
                         load: it carries that part of {named}'s loads",
                        this.id
                    ));
                }
                let (l, rhs) = chain.loads(cx, named_case, named_level)?;
                carried = Some((u, l, rhs));
                carried_kept = kept;
                if !own_pd {
                    if let Some(s) = chain.geometry_source(named_case) {
                        kept_elements = Some(chain.source_elements(
                            &fiber_loads(memories.get(&s.id)),
                            cx,
                            base_frames,
                            base_shells,
                            base_walls,
                            base_slabs,
                            s,
                            &ends[&s.id],
                        )?);
                    }
                }
            }
            let kept_blocks = kept_elements
                .as_ref()
                .map(|(f, s, w, sl)| blocks_of(f, s, w, sl, &structure.ties));
            let mut loaded: Vec<Loaded> = Vec::with_capacity(batch.len());
            let mut rhs_all = vec![0.0f64; structure.map.n_eq * batch.len()];
            for (id, ahead) in batch {
                let (case, combination) = &linear[linear_index[id]];
                self.clock.lap("cases: other");
                let mut unused = Vec::new();
                let notes: &mut Vec<String> = if *ahead { &mut unused } else { self.notes };
                let (l, rhs) = case_loads(cx, case, *combination, notes)?;
                let r = loaded.len();
                for (e, v) in rhs.iter().enumerate() {
                    rhs_all[e * batch.len() + r] = *v;
                }
                loaded.push(l);
                self.clock.lap("cases: loads");
            }
            let mut solved = None;
            let mut on_tangent_u: Option<Vec<f64>> = None;
            if let Displacements::Solve(k) = self.displacements {
                if let (Some(named), Some((_, set, slopes))) = (on_tangent, &frozen) {
                    // Its own load on the named case's end tangent (factorized once for the cases on it).
                    if tangent
                        .as_ref()
                        .is_none_or(|(id, _)| id.as_ref() != Some(named))
                    {
                        // The one before goes first: one end tangent's factor in memory at a time.
                        drop(tangent.take());
                        drop(stage_tangent.take());
                        let mut at_end = crate::cases::nonlinear_static::Static::new(
                            structure,
                            self.blocks,
                            kept_blocks
                                .as_deref()
                                .or(self.first_order.map(|f| &f.blocks[..])),
                            None,
                            &rhs_all,
                            None,
                            k.resources,
                            self.mended,
                        );
                        let mut factors = Factors::new(
                            k,
                            model.on_instability == crate::model::OnInstability::Continue,
                        );
                        if factors
                            .refactor(at_end.tangent_for(set.clone(), slopes))
                            .is_err()
                        {
                            return Err(Error::Invalid(format!(
                                "load case {}: the stiffness at the end of {named} has no stiffness in a \
                                 direction (a part held only by open gaps or springs): give them an effective \
                                 stiffness, or let the run continue when unstable",
                                batch[0].0
                            )));
                        }
                        tangent = Some((Some(named.clone()), factors));
                    }
                    let factors = &tangent.as_ref().expect("factorized above").1;
                    let mut v = rhs_all.clone();
                    factors.solve(&mut v);
                    let mut u = vec![0.0f64; n_nodes * NDF];
                    for (kk, e) in structure.map.eq.iter().enumerate() {
                        if let Some(e) = e {
                            u[kk] = v[*e];
                        }
                    }
                    structure.ties.place(&mut u);
                    structure.followers.place(&mut u);
                    on_tangent_u = Some(u);
                } else if this_unstressed {
                    // Its load on the unstressed stiffness (factorized once for the cases on it).
                    if tangent.as_ref().is_none_or(|(id, _)| id.is_some()) {
                        drop(tangent.take());
                        drop(stage_tangent.take());
                        let mut factors = Factors::new(
                            k,
                            model.on_instability == crate::model::OnInstability::Continue,
                        );
                        let m = unstressed
                            .expect("under P-Delta")
                            .matrix(structure, self.blocks);
                        if factors.refactor(m).is_err() {
                            return Err(Error::Invalid(format!(
                                "load case {}: the unstressed stiffness has no stiffness in a direction: let the \
                                 run continue when unstable",
                                batch[0].0
                            )));
                        }
                        tangent = Some((None, factors));
                    }
                    let factors = &tangent.as_ref().expect("factorized above").1;
                    let mut v = rhs_all.clone();
                    factors.solve(&mut v);
                    let mut u = vec![0.0f64; n_nodes * NDF];
                    for (kk, e) in structure.map.eq.iter().enumerate() {
                        if let Some(e) = e {
                            u[kk] = v[*e];
                        }
                    }
                    structure.ties.place(&mut u);
                    structure.followers.place(&mut u);
                    on_tangent_u = Some(u);
                } else if alone {
                    let mut unused = Vec::new();
                    let notes: &mut Vec<String> = if batch[0].1 { &mut unused } else { self.notes };
                    let before = notes.len();
                    solved = Some(crate::cases::nonlinear_static::solve_case(
                        structure,
                        self.blocks,
                        kept_blocks
                            .as_deref()
                            .or(self.first_order.map(|f| &f.blocks[..])),
                        own_pd.then(|| crate::cases::nonlinear_static::OwnGeometry {
                            frames: base_frames,
                            shells: base_shells,
                            simplified_walls: base_walls,
                            simplified_slabs: base_slabs,
                            fixed: &loaded[0].fixed,
                            elem_loads: &loaded[0].elem_loads,
                            carried: carried
                                .as_ref()
                                .map(|(_, l, _)| (&l.fixed[..], &l.elem_loads[..])),
                        }),
                        carried.as_ref().map(|(u, _, rhs)| {
                            crate::cases::nonlinear_static::Continued {
                                u,
                                rhs,
                                kept: carried_kept.as_ref(),
                            }
                        }),
                        k,
                        model.on_instability == crate::model::OnInstability::Continue,
                        self.mended,
                        &batch[0].0,
                        &rhs_all,
                        notes,
                    ));
                    if let (Some(store), Some(end)) = (
                        self.end_points
                            .filter(|_| !model.chain_has_staged(&batch[0].0)),
                        &solved,
                    ) {
                        if let Err(e) = store.save_static(structure, &batch[0].0, end) {
                            notes.push(format!(
                                "Warning: could not save end point for {}: {e}",
                                batch[0].0 .0
                            ));
                        }
                    }
                    if let (Some(laws), Some(end)) = (
                        &structure.laws,
                        solved.as_ref().and_then(|s| s.kept.as_ref()),
                    ) {
                        use crate::structure::laws::PAST_C;
                        if !notes.iter().any(|n| n == PAST_C) && laws.past_c(end) {
                            notes.push(PAST_C.into());
                        }
                    }
                    // The case's own note (its steps, iterations and factorizations, or why it stopped) in the
                    // run log as soon as it is known.
                    for note in &notes[before..] {
                        structure.log.phase(|| note.clone());
                    }
                } else {
                    k.solve_many(&mut rhs_all, batch.len());
                }
            }
            self.clock.lap("cases: solve");

            for (r, (l, (_, ahead))) in loaded.into_iter().zip(batch).enumerate() {
                let Loaded {
                    id,
                    combination,
                    nodal,
                    elem_loads,
                    applied_member,
                    fixed,
                    shell_loads,
                    lateral,
                    wind_response,
                } = l;
                // A case with steps: each saved step at its level, then its maximum and minimum over them.
                if let Some(s) = solved.as_mut().filter(|s| !s.steps.is_empty()) {
                    let this = this.expect("alone");
                    let steps = std::mem::take(&mut s.steps);
                    let stopped = s.stopped.take();
                    let (case, _) = &linear[linear_index[&id]];
                    // Every kind of each step for the maximum and minimum (made now and never again); each
                    // step's own result with the run's kinds, and the story kind for a story drift monitor.
                    let drift_monitor = model.monitors.iter().any(|m| m.story_drift.is_some());
                    let mut results = Vec::with_capacity(steps.len());
                    let mut full = Vec::with_capacity(steps.len());
                    let tolerance = case.nonlinear.as_ref().and_then(|n| n.tolerance);
                    let eq_limit = crate::recovery::balance::reported_limit(tolerance);
                    // Each step's unbalance and what it is relative to.
                    let mut balance = Vec::with_capacity(steps.len());
                    for (k, st) in steps.iter().enumerate() {
                        let l = if carried.is_some() {
                            chain.loads(cx, this, st.level)?.0
                        } else {
                            case_loads(cx, &case.scaled(st.level), combination, &mut Vec::new())?.0
                        };
                        let with_pd = own_pd.then(|| {
                            crate::cases::pdelta::with_geometry(
                                &structure
                                    .laws
                                    .as_ref()
                                    .map(|l| {
                                        l.fiber_loads(|i, _| {
                                            st.components[i].expect("fiber state").force
                                        })
                                    })
                                    .unwrap_or_default(),
                                base_frames,
                                base_shells,
                                base_walls,
                                base_slabs,
                                &st.u,
                                &l.fixed,
                                &l.elem_loads,
                            )
                        });
                        let own = match (&with_pd, &kept_elements) {
                            (Some((frames, shells, walls, slabs)), _)
                            | (None, Some((frames, shells, walls, slabs))) => {
                                Some(recover.with_elements(frames, shells, walls, slabs, true))
                            }
                            (None, None) => self.first_order.map(|f| {
                                recover.with_elements(
                                    &f.frames,
                                    &f.shells,
                                    &f.simplified_walls,
                                    &f.simplified_slabs,
                                    false,
                                )
                            }),
                        };
                        let by = own.as_ref().unwrap_or(recover);
                        let all = by.every_kind();
                        // Laws with memory: their states at the step, never from its displacements.
                        let memory = !st.components.is_empty();
                        let free = s.kept.as_ref().map_or(&[][..], |k| k.free.as_slice());
                        let with = (memory || !free.is_empty())
                            .then(|| all.with_components(&st.components, free));
                        let mut every = with.as_ref().unwrap_or(&all).case(
                            id.clone(),
                            combination,
                            st.u.clone(),
                            l.nodal,
                            l.fixed,
                            l.elem_loads,
                            l.shell_loads,
                            l.applied_member,
                            false,
                            true,
                        );
                        if let Some(eq) = every.equilibrium.as_mut() {
                            eq.limit = eq_limit;
                        }
                        balance.extend(every.equilibrium.as_ref().map(|e| {
                            (
                                crate::recovery::balance::beyond_roundoff(
                                    e.error_beyond_roundoff,
                                    e.residual_beyond_roundoff,
                                ),
                                e.scale,
                            )
                        }));
                        every.level = Some(st.level);
                        every.step = Some(crate::results::Step::Number(k));
                        every.saved = Some(crate::results::Saved::Step { snapshot: true });
                        let mut c = every.clone();
                        // A case with laws with memory keeps every kind its run made: none is worked out
                        // again from the displacements.
                        if !memory {
                            by.keep_run_kinds(&mut c, drift_monitor);
                        }
                        results.push(c);
                        full.push(every);
                    }
                    if let Some(note) =
                        crate::recovery::balance::steps_warning(&id.0, &balance, tolerance)
                    {
                        structure.log.phase(|| note.clone());
                        if !*ahead {
                            self.notes.push(note);
                        }
                    }
                    let end = steps.last().expect("the start is saved");
                    if kept.contains(&id) {
                        ends.insert(id.clone(), end.u.clone());
                        run_state.named.push((id.clone(), end.u.clone()));
                        if let Some(k) = s.kept.clone() {
                            memories.insert(id.clone(), k);
                        }
                    }
                    if end.level != 1.0 {
                        run_state.levels.push((id.clone(), end.level));
                    }
                    levels.borrow_mut().insert(id.clone(), end.level);
                    // A part of the combinations that take it: its bounds at their stations.
                    self.order.take_steps(&id, &full)?;
                    let (mut max, mut min) = crate::results::combine::bounds_of(&full)?;
                    drop(full);
                    for (c, step) in [
                        (&mut max, crate::results::Step::Max),
                        (&mut min, crate::results::Step::Min),
                    ] {
                        c.step = Some(step);
                        c.level = Some(end.level);
                        c.saved = Some(crate::results::Saved::Bounds {
                            count: results.len(),
                        });
                        c.stopped = stopped.clone();
                    }
                    self.clock.lap("cases: forces, reactions, checks");
                    self.order.push_with(max, results, vec![min], self.out)?;
                    self.clock.lap("cases: combinations, results handed on");
                    let _ = (
                        r,
                        ahead,
                        nodal,
                        elem_loads,
                        applied_member,
                        fixed,
                        shell_loads,
                    );
                    let _ = (lateral, wind_response);
                    continue;
                }
                // A nonlinear static case: the level its results are at (from the solve, or the run's state
                // in a replay), and its loads at that level.
                let level = match (&solved, self.displacements) {
                    (Some(s), _) => Some(s.level),
                    (None, Displacements::Stored(rp))
                        if alone && on_tangent.is_none() && !this_unstressed =>
                    {
                        Some(rp.state.map_or(1.0, |s| s.level(&id)))
                    }
                    _ => None,
                };
                let (nodal, fixed, elem_loads, shell_loads, applied_member) = match level {
                    // A continued case: the loads it carries (totals).
                    Some(level) if carried.is_some() => {
                        let l = chain.loads(cx, this.expect("alone"), level)?.0;
                        (
                            l.nodal,
                            l.fixed,
                            l.elem_loads,
                            l.shell_loads,
                            l.applied_member,
                        )
                    }
                    Some(level) if level != 1.0 => {
                        let (case, combination) = &linear[linear_index[&id]];
                        let scaled = case.scaled(level);
                        let l = case_loads(cx, &scaled, *combination, &mut Vec::new())?.0;
                        (
                            l.nodal,
                            l.fixed,
                            l.elem_loads,
                            l.shell_loads,
                            l.applied_member,
                        )
                    }
                    _ => (nodal, fixed, elem_loads, shell_loads, applied_member),
                };
                if let (Some(level), Some(_)) = (level, &solved) {
                    if level != 1.0 {
                        run_state.levels.push((id.clone(), level));
                    }
                }
                if matches!(self.displacements, Displacements::Stored(_))
                    && (model.chain_has_staged(&id)
                        || (structure.laws.as_ref().is_some_and(|l| l.memory)
                            && (alone || frozen.is_some())))
                {
                    // Cases with laws with memory (and cases on their end tangent) store every kind at run
                    // time (`stored = true`). During a folder replay for other cases (such as modal histories
                    // or linear cases), hand a zero placeholder in the replay's own layout to the combination
                    // tracker so waiting combinations stay consistent and replay does not abort; the folder
                    // writer skips entries already made by the run.
                    if kept.contains(&id) {
                        ends.insert(id.clone(), vec![0.0f64; n_nodes * NDF]);
                    }
                    let case = replay_placeholder(recover, structure, id, combination, level);
                    if let Some(level) = level {
                        levels.borrow_mut().insert(case.id.clone(), level);
                    }
                    if *ahead {
                        self.order.ahead_full(&case, None)?;
                    } else {
                        self.order.push_full(case, None, self.out)?;
                    }
                    continue;
                }
                let u = match self.displacements {
                    Displacements::Stored(rp) => {
                        let u = (rp.displacements)(&id)?;
                        if u.len() != n_nodes * NDF {
                            return Err(Error::Invalid(format!(
                                "{id}: {} displacements given, the model has {}",
                                u.len(),
                                n_nodes * NDF
                            )));
                        }
                        u
                    }
                    Displacements::Solve(_) if on_tangent_u.is_some() => {
                        on_tangent_u.take().expect("solved on the end tangent")
                    }
                    Displacements::Solve(_) if solved.is_some() => {
                        std::mem::take(&mut solved.as_mut().expect("a nonlinear static case").u)
                    }
                    Displacements::Solve(_) => {
                        let mut u = vec![0.0f64; n_nodes * NDF];
                        for (kk, e) in structure.map.eq.iter().enumerate() {
                            if let Some(e) = e {
                                u[kk] = rhs_all[e * batch.len() + r];
                            }
                        }
                        structure.ties.place(&mut u);
                        structure.followers.place(&mut u);
                        u
                    }
                };

                // A nonlinear static case's results: with its own P-Delta, on its frames and shells with the
                // geometric stiffness at its end; with P-Delta from loads (not its own), first order.
                let with_pd = own_pd.then(|| {
                    crate::cases::pdelta::with_geometry(
                        &structure
                            .laws
                            .as_ref()
                            .zip(solved.as_ref())
                            .map(|(l, s)| {
                                l.fiber_loads(|i, _| s.components[i].expect("fiber state").force)
                            })
                            .unwrap_or_default(),
                        base_frames,
                        base_shells,
                        base_walls,
                        base_slabs,
                        &u,
                        &fixed,
                        &elem_loads,
                    )
                });
                let with_pd = with_pd.or(kept_elements.take());
                let own = match &with_pd {
                    Some((frames, shells, walls, slabs)) => {
                        Some(recover.with_elements(frames, shells, walls, slabs, true))
                    }
                    None => self.first_order.filter(|_| alone).map(|f| {
                        recover.with_elements(
                            &f.frames,
                            &f.shells,
                            &f.simplified_walls,
                            &f.simplified_slabs,
                            false,
                        )
                    }),
                };
                // On a nonlinear static case's end tangent: the laws on their stiffness in its set.
                let own = match (&frozen, own) {
                    (Some((_, set, slopes)), Some(own)) => Some(own.frozen(set, slopes)),
                    (Some((_, set, slopes)), None) => Some(
                        recover
                            .with_elements(
                                &structure.frames,
                                &structure.shells,
                                &structure.simplified_walls,
                                &structure.simplified_slabs,
                                structure.pd_method == crate::model::PDeltaMethod::Loads,
                            )
                            .frozen(set, slopes),
                    ),
                    (None, own) => own,
                };
                // On the unstressed stiffness: the first-order elements.
                let own = match (this_unstressed, self.first_order) {
                    (true, Some(f)) => Some(recover.with_elements(
                        &f.frames,
                        &f.shells,
                        &f.simplified_walls,
                        &f.simplified_slabs,
                        false,
                    )),
                    _ => own,
                };
                if kept.contains(&id) {
                    ends.insert(id.clone(), u.clone());
                    if solved.is_some() {
                        run_state.named.push((id.clone(), u.clone()));
                    }
                    if let Some(k) = solved.as_ref().and_then(|s| s.kept.clone()) {
                        memories.insert(id.clone(), k);
                    }
                }
                // A part of a combination that takes a case with steps: made with every kind for it, handed on
                // with the run's.
                let every = self.order.every_kind(&id);
                let by = own.as_ref().unwrap_or(recover);
                // Laws with memory: their states at the case's end, never from its displacements; such a case
                // keeps every kind its run makes.
                let end_states = solved
                    .as_ref()
                    .map_or_else(Vec::new, |s| s.components.clone());
                let memory = !end_states.is_empty();
                // So does a case on the end tangent of a case with them (its tangent is their memory's).
                let keep_all = memory
                    || (frozen.is_some() && structure.laws.as_ref().is_some_and(|l| l.memory));
                let all = (every || keep_all).then(|| by.every_kind());
                let making = all.as_ref().unwrap_or(by);
                let free = solved
                    .as_ref()
                    .and_then(|s| s.kept.as_ref())
                    .map_or(&[][..], |k| k.free.as_slice());
                let with =
                    (memory || !free.is_empty()).then(|| making.with_components(&end_states, free));
                let mut case = with.as_ref().unwrap_or(making).case(
                    id,
                    combination,
                    u,
                    nodal,
                    fixed,
                    elem_loads,
                    shell_loads,
                    applied_member,
                    false,
                    alone && !this_unstressed,
                );
                if let Some(level) = level {
                    levels.borrow_mut().insert(case.id.clone(), level);
                }
                case.level = level;
                case.lateral_loads = lateral;
                case.wind_response = wind_response;
                let full = (every && !keep_all).then(|| {
                    let full = case.clone();
                    by.keep_run_kinds(&mut case, false);
                    full
                });
                self.clock.lap("cases: forces, reactions, checks");
                if *ahead {
                    self.order.ahead_full(&case, full.as_ref())?;
                } else {
                    self.order.push_full(case, full.as_ref(), self.out)?;
                }
                self.clock.lap("cases: combinations, results handed on");
            }
        }

        // The modal cases on a nonlinear static case's end tangent:
        // after every load case, each on its named case's end tangent as a linear case on it takes it (its laws'
        // set there, its geometric stiffness), factorized in the slot beside the base factor. One that fails
        // is named in `failed`; the cases before it have been handed on.
        if let Displacements::Solve(k) = self.displacements {
            let (base_frames, base_shells, base_walls, base_slabs) = match self.first_order {
                Some(f) => (
                    &f.frames[..],
                    &f.shells[..],
                    &f.simplified_walls[..],
                    &f.simplified_slabs[..],
                ),
                None => (
                    &structure.frames[..],
                    &structure.shells[..],
                    &structure.simplified_walls[..],
                    &structure.simplified_slabs[..],
                ),
            };
            let cx = cx_first.as_ref().unwrap_or(&cx);
            for mc in model.modal_cases() {
                let Some(named) = &mc.stiffness_from else {
                    continue;
                };
                if model.chain_has_staged(named) {
                    let stop_why = not_run
                        .get(named)
                        .cloned()
                        .or_else(|| stage_ends.get(named).and_then(|e| e.stopped.clone()));
                    if let Some(why) = stop_why {
                        let msg = not_run_warning(model, "modal case", &mc.id, &why);
                        structure.log.phase(|| msg.clone());
                        self.notes.push(msg);
                        failed.push(FailedCase {
                            case: mc.id.clone(),
                            reason: format!("modal case {}: {why}, so {} is not run", mc.id, mc.id),
                        });
                        continue;
                    }
                    let made = (|| -> Result<OtherModal, Error> {
                        let end = stage_ends.get(named).ok_or_else(|| {
                            Error::Invalid(format!(
                                "modal case {}: the case it takes its stiffness from, {named}, has no end state",
                                mc.id
                            ))
                        })?;
                        drop(tangent.take());
                        drop(stage_tangent.take());
                        let base = stage_base(structure, self.blocks, self.first_order);
                        let (m, _, _) = end_tangent(structure, base, end, k.resources);
                        crate::cases::modal::run_on_tangent_staged(
                            structure,
                            self.inactive,
                            mc,
                            m,
                            end,
                            base,
                            named,
                            model.on_instability == crate::model::OnInstability::Continue,
                            self.notes,
                        )
                    })();
                    match made {
                        Ok(o) => tangent_modal.push(o),
                        Err(e) => {
                            let reason = match e {
                                Error::Invalid(m) => m,
                                other => other.to_string(),
                            };
                            self.notes.push(format!(
                                "Warning: {reason}. It has no results; the other cases are not affected"
                            ));
                            failed.push(FailedCase {
                                case: mc.id.clone(),
                                reason,
                            });
                        }
                    }
                    self.clock.lap("modal (total)");
                    continue;
                }
                let made = (|| -> Result<OtherModal, Error> {
                    let named_case = case_of(named).ok_or_else(|| {
                        Error::Invalid(format!(
                            "modal case {}: the case it takes its stiffness from, {named}, does not run",
                            mc.id
                        ))
                    })?;
                    let u = ends.get(named).ok_or_else(|| {
                        Error::Invalid(format!(
                            "modal case {}: the case it takes its stiffness from, {named}, has no end state",
                            mc.id
                        ))
                    })?;
                    let (set, slopes) = structure
                        .laws
                        .as_ref()
                        .map_or_else(Default::default, |l| l.set_at(u, memories.get(named)));
                    let kept_blocks = match chain.geometry_source(named_case) {
                        Some(s) => {
                            let (f, sh, sw, ss) = chain.source_elements(
                                &fiber_loads(memories.get(&s.id)),
                                cx,
                                base_frames,
                                base_shells,
                                base_walls,
                                base_slabs,
                                s,
                                &ends[&s.id],
                            )?;
                            Some(blocks_of(&f, &sh, &sw, &ss, &structure.ties))
                        }
                        None => None,
                    };
                    // One factor besides the base at a time.
                    drop(tangent.take());
                    drop(stage_tangent.take());
                    let rhs = vec![0.0f64; structure.map.n_eq];
                    let mut at_end = crate::cases::nonlinear_static::Static::new(
                        structure,
                        self.blocks,
                        kept_blocks
                            .as_deref()
                            .or(self.first_order.map(|f| &f.blocks[..])),
                        None,
                        &rhs,
                        None,
                        k.resources,
                        self.mended,
                    );
                    let m = at_end.tangent_for(set, &slopes);
                    crate::cases::modal::run_on_tangent(
                        structure,
                        self.inactive,
                        mc,
                        m,
                        model.on_instability == crate::model::OnInstability::Continue,
                        self.notes,
                    )
                })();
                match made {
                    Ok(o) => tangent_modal.push(o),
                    Err(e) => {
                        let reason = match e {
                            Error::Invalid(m) => m,
                            other => other.to_string(),
                        };
                        self.notes.push(format!(
                            "Warning: {reason}. It has no results; the other cases are not affected"
                        ));
                        failed.push(FailedCase {
                            case: mc.id.clone(),
                            reason,
                        });
                    }
                }
                self.clock.lap("modal (total)");
            }
            // The buckling cases on a nonlinear case's end tangent: that tangent
            // as the modal cases on it have it, positive definite; the forces of its loads on the elements with
            // the named case's geometric stiffness (its source's), else the first-order ones.
            for bc in &model.buckling_cases {
                let Some(named) = &bc.stiffness_from else {
                    continue;
                };
                let what = format!("buckling case {}", bc.id);
                if model.chain_has_staged(named) {
                    let stop_why = not_run
                        .get(named)
                        .cloned()
                        .or_else(|| stage_ends.get(named).and_then(|e| e.stopped.clone()));
                    if let Some(why) = stop_why {
                        let msg = not_run_warning(model, "buckling case", &bc.id, &why);
                        structure.log.phase(|| msg.clone());
                        self.notes.push(msg);
                        failed.push(FailedCase {
                            case: bc.id.clone(),
                            reason: format!("{what}: {why}, so {} is not run", bc.id),
                        });
                        continue;
                    }
                    let made = (|| -> Result<crate::results::BucklingResults, Error> {
                        let end = stage_ends.get(named).ok_or_else(|| {
                            Error::Invalid(format!(
                                "{what}: the case it takes its stiffness from, {named}, has no end state"
                            ))
                        })?;
                        drop(tangent.take());
                        drop(stage_tangent.take());
                        let base = stage_base(structure, self.blocks, self.first_order);
                        let (m, _, _) = end_tangent(structure, base, end, k.resources);
                        let (factor, _) = m.factorize().map_err(|_| {
                            Error::Invalid(format!(
                                "{what}: the structure is not stable on the stiffness at the end of {named} (it has a direction without stiffness or one that buckles already)"
                            ))
                        })?;
                        let inc_view = end.view.increment();
                        let (frames, shells, simplified_walls, simplified_slabs) =
                            match &end.geometric {
                                Some((f, sh, sw, ss)) => (&f[..], &sh[..], &sw[..], &ss[..]),
                                None => (
                                    inc_view.frames(base),
                                    inc_view.shells(base),
                                    inc_view.simplified_walls(base),
                                    inc_view.simplified_slabs(base),
                                ),
                            };
                        let start = crate::cases::buckling::Start {
                            factor: &factor,
                            matrix: Some(&m),
                            frames,
                            shells,
                            simplified_walls,
                            simplified_slabs,
                            stage: Some((&inc_view, &end.model_at_end, named)),
                        };
                        self.analyse(structure, &start, bc)
                    })();
                    match made {
                        Ok(b) => self.buckled.push(b),
                        Err(Error::Invalid(reason)) => {
                            self.notes.push(format!("Warning: {reason}"));
                            failed.push(FailedCase {
                                case: bc.id.clone(),
                                reason,
                            });
                        }
                        Err(e) => return Err(e),
                    }
                    self.clock.lap("buckling cases");
                    continue;
                }
                let made = (|| -> Result<crate::results::BucklingResults, Error> {
                    let named_case = case_of(named).ok_or_else(|| {
                        Error::Invalid(format!(
                            "{what}: the case it takes its stiffness from, {named}, does not run"
                        ))
                    })?;
                    let u = ends.get(named).ok_or_else(|| {
                        Error::Invalid(format!(
                            "{what}: the case it takes its stiffness from, {named}, has no end state"
                        ))
                    })?;
                    let (set, slopes) = structure
                        .laws
                        .as_ref()
                        .map_or_else(Default::default, |l| l.set_at(u, memories.get(named)));
                    let kept = match chain.geometry_source(named_case) {
                        Some(s) => Some(chain.source_elements(
                            &fiber_loads(memories.get(&s.id)),
                            cx,
                            base_frames,
                            base_shells,
                            base_walls,
                            base_slabs,
                            s,
                            &ends[&s.id],
                        )?),
                        None => None,
                    };
                    let kept_blocks = kept
                        .as_ref()
                        .map(|(f, sh, sw, ss)| blocks_of(f, sh, sw, ss, &structure.ties));
                    drop(tangent.take());
                    drop(stage_tangent.take());
                    let rhs = vec![0.0f64; structure.map.n_eq];
                    let mut at_end = crate::cases::nonlinear_static::Static::new(
                        structure,
                        self.blocks,
                        kept_blocks
                            .as_deref()
                            .or(self.first_order.map(|f| &f.blocks[..])),
                        None,
                        &rhs,
                        None,
                        k.resources,
                        self.mended,
                    );
                    let m = at_end.tangent_for(set, &slopes);
                    let (factor, _) = m.factorize().map_err(|_| {
                        Error::Invalid(format!(
                            "{what}: the structure is not stable on the stiffness at the end of {named} (it has a                              direction without stiffness or one that buckles already)"
                        ))
                    })?;
                    let (frames, shells, simplified_walls, simplified_slabs) = match &kept {
                        Some((f, sh, sw, ss)) => (&f[..], &sh[..], &sw[..], &ss[..]),
                        None => (base_frames, base_shells, base_walls, base_slabs),
                    };
                    let start = crate::cases::buckling::Start {
                        factor: &factor,
                        matrix: Some(&m),
                        frames,
                        shells,
                        simplified_walls,
                        simplified_slabs,
                        stage: None,
                    };
                    self.analyse(structure, &start, bc)
                })();
                match made {
                    Ok(b) => self.buckled.push(b),
                    Err(Error::Invalid(reason)) => {
                        self.notes.push(format!("Warning: {reason}"));
                        failed.push(FailedCase {
                            case: bc.id.clone(),
                            reason,
                        });
                    }
                    Err(e) => return Err(e),
                }
                self.clock.lap("buckling cases");
            }
            // Nonlinear direct history cases continuing a nonlinear static case (`continue_from`):
            // hand over the named case's end displacements, carried loads, committed memory, and
            // geometric stiffness (kept from the continued chain, or built from the named case when
            // `geometry: p-delta` is set on the history).
            let mut history_stages = HashMap::new();
            for hc in &model.history_cases {
                let Some(named) = &hc.continue_from else {
                    continue;
                };
                if let Some(why) = skipped_histories
                    .get(named)
                    .or_else(|| not_run.get(named))
                    .or_else(|| stage_ends.get(named).and_then(|e| e.stopped.as_ref()))
                {
                    skipped_histories.insert(hc.id.clone(), why.clone());
                    continue;
                }
                if let Some(end) = stage_ends.get(named) {
                    let stage = history_stages.entry(named.clone()).or_insert_with(|| {
                        let mut view = end.view.clone();
                        view.origin = Some(end.u.clone());
                        std::sync::Arc::new(super::HistoryStage {
                            source: named.clone(),
                            view,
                            model: end.model_at_end.clone(),
                        })
                    });
                    let geometric = end.geometric.clone().or_else(|| {
                        if hc.geometry != Some(crate::model::Geometry::PDelta) {
                            return None;
                        }
                        let base = stage_base(structure, self.blocks, self.first_order);
                        let v = &end.view;
                        let fibers = structure
                            .laws
                            .as_ref()
                            .zip(end.kept.as_ref())
                            .map(|(l, k)| {
                                l.fiber_loads_in(Some(&v.components), |i, _| {
                                    k.memory[i].as_ref().map_or(0., |m| m.force)
                                })
                            })
                            .unwrap_or_default();
                        Some(super::pdelta::with_geometry_staged(
                            v,
                            base.block_base(),
                            &fibers,
                            v.frames(base),
                            v.shells(base),
                            v.simplified_walls(base),
                            v.simplified_slabs(base),
                            &end.u,
                            &end.loaded.fixed,
                            &end.loaded.elem_loads,
                        ))
                    });
                    continued_histories.insert(
                        hc.id.clone(),
                        super::ContinuedHistory {
                            stage: Some(stage.clone()),
                            u: vec![0.; end.u.len()],
                            loads: end.loaded.clone(),
                            rhs: end.rhs.clone(),
                            kept: end.kept.clone(),
                            geometric,
                        },
                    );
                    continue;
                }
                // A history continuing a direct history takes that history's end from it.
                if model.is_history(named) {
                    continue;
                }
                let what = format!("history case {}", hc.id);
                let named_case = case_of(named).ok_or_else(|| {
                    Error::Invalid(format!(
                        "{what}: the case it continues from, {named}, does not run"
                    ))
                })?;
                let level = level_of(named);
                let (u, kept) = self
                    .end_points
                    .and_then(|store| store.load_static(structure, named, level))
                    .or_else(|| Some((ends.get(named)?.clone(), memories.get(named).cloned())))
                    .ok_or_else(|| {
                        Error::Invalid(format!(
                            "{what}: the case it continues from, {named}, has no end state"
                        ))
                    })?;
                let (loads, rhs) = chain.loads(cx, named_case, level)?;
                let geo_source = chain.geometry_source(named_case).or_else(|| {
                    (hc.geometry == Some(crate::model::Geometry::PDelta)).then_some(named_case)
                });
                let geometric = match geo_source {
                    Some(s) => Some(chain.source_elements(
                        &fiber_loads(memories.get(&s.id)),
                        cx,
                        base_frames,
                        base_shells,
                        base_walls,
                        base_slabs,
                        s,
                        &ends[&s.id],
                    )?),
                    None => None,
                };
                continued_histories.insert(
                    hc.id.clone(),
                    super::ContinuedHistory {
                        stage: None,
                        u,
                        loads,
                        rhs,
                        kept,
                        geometric,
                    },
                );
            }
        }
        Ok(())
    }
}

/// Zero placeholder handed to the combination tracker during a folder replay for cases stored in
/// full at run time (memory-law cases and staged construction cases).
fn replay_placeholder(
    recover: &crate::recovery::Recover<'_>,
    structure: &crate::structure::Structure<'_>,
    id: Id,
    combination: Option<ComboType>,
    level: Option<f64>,
) -> crate::results::CaseResults {
    let n_nodes = structure.model.nodes.len();
    let mut case = recover.case(
        id,
        combination,
        vec![0.0f64; n_nodes * NDF],
        vec![0.0f64; n_nodes * NDF],
        vec![[0.0; 12]; structure.frames.len()],
        vec![Vec::new(); structure.frames.len()],
        vec![Vec::new(); structure.model.areas.len()],
        Vec::new(),
        false,
        false,
    );
    case.level = level;
    case
}

/// Zero result for a case that is not run (stopped staged source, idle load, or singular staged end
/// tangent): every kind in the run's layout, no equilibrium check, `stopped = "not run: <why>"`.
fn not_run_placeholder(
    recover: &crate::recovery::Recover<'_>,
    structure: &crate::structure::Structure<'_>,
    id: Id,
    combination: Option<ComboType>,
    why: &str,
) -> crate::results::CaseResults {
    let every = recover.every_kind();
    let mut case = replay_placeholder(&every, structure, id, combination, None);
    case.equilibrium = None;
    case.stopped = Some(format!("{NOT_RUN_PREFIX}{why}"));
    case
}
