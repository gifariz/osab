use std::collections::{HashMap, HashSet};

use osab_solver::cracked::is_live_part;
use osab_solver::model::{LoadCase, LoadCombination};
use osab_solver::results::{BucklingResults, CaseResults, ModalResults};
use osab_solver::{Error, Id, Model, Results, RunOptions};

use super::case::modifiers;
use super::elements::Element;
use super::together::CrackedEnd;

/// Materializes case-named loads in `p_delta`, `mass_source`/`mass_sources`, and modal `starts`
/// (older files without `load_patterns`) before `m.load_cases` is filtered.
fn materialize_case_loads(m: &mut Model, all_cases: &[LoadCase]) {
    let find = |id: &Id| all_cases.iter().find(|c| &c.id == id).cloned();
    for src in m.mass_source.iter_mut().chain(&mut m.mass_sources) {
        for l in &mut src.loads {
            if l.loads.is_none() {
                if let Some(id) = &l.case {
                    if let Some(c) = find(id) {
                        l.loads = Some(Box::new(c));
                        l.case = None;
                    }
                }
            }
        }
    }
    if let Some(pd) = &mut m.p_delta {
        for l in &mut pd.loads {
            if l.loads.is_none() {
                if let Some(id) = &l.case {
                    if let Some(c) = find(id) {
                        l.loads = Some(Box::new(c));
                        l.case = None;
                    }
                }
            }
        }
    }
}

/// Runs the dependents (load, modal, spectrum, and buckling cases) of every cracked case that has
/// running dependents, on the expanded model as drawn (before `rigid_vertical`) with each cracked
/// case's final stiffness factors.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_dependents(
    options: &RunOptions,
    raw_model: &Model,
    cases: &[&LoadCase],
    elems: &[Element],
    ends: &HashMap<Id, CrackedEnd>,
    dep_combos: &HashMap<Id, Vec<&LoadCombination>>,
    needed: &HashSet<Id>,
    kept: &mut HashMap<Id, CaseResults>,
    results: &mut Results,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<(), Error> {
    if !raw_model.has_cracked_dependents() {
        return Ok(());
    }
    let off: HashSet<&Id> = raw_model
        .not_run
        .iter()
        .chain(&raw_model.run_apart)
        .collect();
    let station_cases: Vec<LoadCase> = raw_model
        .load_cases
        .iter()
        .filter(|c| c.cracked.is_none() && !is_live_part(&c.id))
        .cloned()
        .collect();

    let mut all_modals: HashMap<Id, ModalResults> = HashMap::new();
    if let Some(m) = results.modal.take() {
        all_modals.insert(m.id.clone(), m);
    }
    for m in results.other_modal.drain(..) {
        all_modals.insert(m.id.clone(), m);
    }
    let mut all_buckling: HashMap<Id, BucklingResults> = results
        .buckling
        .drain(..)
        .map(|b| (b.id.clone(), b))
        .collect();

    for cr in cases {
        let Some(end) = ends.get(&cr.id) else {
            continue;
        };
        let is_dep = |id: &Id| raw_model.on_cracked(id) == Some(&cr.id);
        let load_ids: Vec<Id> = raw_model
            .load_cases
            .iter()
            .filter(|c| is_dep(&c.id))
            .map(|c| c.id.clone())
            .collect();
        let spec_ids: Vec<Id> = raw_model
            .spectrum_cases
            .iter()
            .filter(|s| is_dep(&s.id))
            .map(|s| s.id.clone())
            .collect();
        let modal_ids: Vec<Id> = raw_model
            .modal_cases()
            .iter()
            .filter(|mc| is_dep(&mc.id))
            .map(|mc| mc.id.clone())
            .collect();
        let buck_ids: Vec<Id> = raw_model
            .buckling_cases
            .iter()
            .filter(|b| is_dep(&b.id))
            .map(|b| b.id.clone())
            .collect();

        // Which dependents actually run (a modal case in not_run still runs if a running spectrum case uses it).
        let used_modal: HashSet<Id> = raw_model
            .spectrum_cases
            .iter()
            .filter(|s| is_dep(&s.id) && !off.contains(&s.id))
            .filter_map(|s| raw_model.modal_of(s).map(|mc| mc.id.clone()))
            .collect();
        let running_loads: Vec<&Id> = load_ids.iter().filter(|id| !off.contains(id)).collect();
        let running_modals: Vec<&Id> = modal_ids
            .iter()
            .filter(|id| !off.contains(id) || used_modal.contains(*id))
            .collect();
        let running_specs: Vec<&Id> = spec_ids.iter().filter(|id| !off.contains(id)).collect();
        let running_bucks: Vec<&Id> = buck_ids.iter().filter(|id| !off.contains(id)).collect();
        let cr_combos: &[&LoadCombination] =
            dep_combos.get(&cr.id).map(Vec::as_slice).unwrap_or(&[]);
        let running_combos: Vec<&Id> = cr_combos
            .iter()
            .filter(|c| !off.contains(&c.id))
            .map(|c| &c.id)
            .collect();
        if running_loads.is_empty()
            && running_modals.is_empty()
            && running_specs.is_empty()
            && running_bucks.is_empty()
            && running_combos.is_empty()
        {
            continue;
        }

        // Build the dependent model on raw_model (BEFORE rigid_vertical) with CR's final factors.
        let mut m = raw_model.clone();
        materialize_case_loads(&mut m, &raw_model.load_cases);
        let (areas, frames) = modifiers(raw_model, elems, &end.factors);
        for (i, md) in areas {
            m.areas[i].modifiers = md;
        }
        for (i, md) in frames {
            m.frames[i].modifiers = md;
        }

        m.load_cases.retain(|c| is_dep(&c.id));
        for c in &mut m.load_cases {
            c.stiffness_from = None;
        }
        if let Some(mc) = &mut m.modal {
            if is_dep(&mc.id) {
                mc.stiffness_from = None;
            } else {
                m.modal = None;
            }
        }
        m.modal_cases.retain(|mc| is_dep(&mc.id));
        for mc in &mut m.modal_cases {
            mc.stiffness_from = None;
        }
        let first_modal_id = raw_model.first_modal().map(|mc| mc.id.clone());
        m.spectrum_cases.retain(|s| is_dep(&s.id));
        for s in &mut m.spectrum_cases {
            if s.modal.is_none() {
                s.modal = first_modal_id.clone();
            }
        }
        m.buckling_cases.retain(|b| is_dep(&b.id));
        for b in &mut m.buckling_cases {
            b.stiffness_from = None;
        }
        m.history_cases.clear();
        m.load_combinations = cr_combos.iter().map(|c| (*c).clone()).collect();

        let present: HashSet<Id> = m
            .load_cases
            .iter()
            .map(|c| c.id.clone())
            .chain(m.modal_cases().iter().map(|mc| mc.id.clone()))
            .chain(m.spectrum_cases.iter().map(|s| s.id.clone()))
            .chain(m.buckling_cases.iter().map(|b| b.id.clone()))
            .chain(m.load_combinations.iter().map(|c| c.id.clone()))
            .collect();
        m.not_run.retain(|id| present.contains(id));
        m.run_apart.retain(|id| present.contains(id));
        m.station_cases = station_cases.clone();

        let names: Vec<String> = running_loads
            .iter()
            .chain(&running_modals)
            .chain(&running_specs)
            .chain(&running_bucks)
            .map(|id| id.to_string())
            .collect();
        options.log.phase(|| {
            format!(
                "cases on the stiffness of cracked case {}: {}",
                cr.id,
                names.join(", ")
            )
        });

        let mut inner = options.inner(None, None);
        inner.log = osab_solver::log::RunLog::default();
        let dep_res = inner.with_all_results(|opts| {
            osab_solver::analyze_with(&m, opts, &mut |c| {
                if c.step.is_none() && needed.contains(&c.id) {
                    kept.insert(c.id.clone(), c.clone());
                }
                out(c)
            })
        })?;

        if let Some(mr) = dep_res.modal {
            all_modals.insert(mr.id.clone(), mr);
        }
        for mr in dep_res.other_modal {
            all_modals.insert(mr.id.clone(), mr);
        }
        for br in dep_res.buckling {
            all_buckling.insert(br.id.clone(), br);
        }
        for f in dep_res.failed {
            if !results.failed.iter().any(|x| x.case == f.case) {
                results.failed.push(f);
            }
        }
        for ins in dep_res.instabilities {
            if !results
                .instabilities
                .iter()
                .any(|x| x.node == ins.node && x.dof == ins.dof)
            {
                results.instabilities.push(ins);
            }
        }
        for note in dep_res.notes {
            if !results.notes.contains(&note) {
                results.notes.push(note);
            }
        }
        let tail = if end.converged {
            String::new()
        } else {
            format!(
                "; {} did not converge: the factors of its last analysis",
                cr.id
            )
        };
        let mut push_note = |kind: &str, id: &Id| {
            results.notes.push(format!(
                "{kind} {id}: on the stiffness at the end of cracked case {} ({} of {} floor and beam elements with factors below 1){tail}",
                cr.id, end.below_one, end.total
            ));
        };
        for id in &running_loads {
            push_note("Load case", id);
        }
        for id in &running_modals {
            push_note("Modal case", id);
        }
        for id in &running_specs {
            push_note("Spectrum case", id);
        }
        for id in &running_bucks {
            push_note("Buckling case", id);
        }
    }

    // Re-assemble modal and buckling results in the model's order.
    let mut ordered_modals: Vec<ModalResults> = Vec::new();
    for mc in raw_model.modal_cases() {
        if let Some(mr) = all_modals.remove(&mc.id) {
            ordered_modals.push(mr);
        }
    }
    let mut it = ordered_modals.into_iter();
    results.modal = it.next();
    results.other_modal = it.collect();

    results.buckling = raw_model
        .buckling_cases
        .iter()
        .filter_map(|b| all_buckling.remove(&b.id))
        .collect();

    Ok(())
}
