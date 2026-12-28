//! A run that adds to a results folder: given the folder of an earlier
//! run and an edited model of the same structure, only the cases whose fingerprint changed run again, with what
//! they need; the others keep their results as they are.
//!
//! - **Which cases run**: the cases of the model as it runs (`Model::for_run`) whose fingerprint differs from
//!   the earlier model's, or that the earlier folder has no results of; then what they need, again and again
//!   (a combination its parts, a case the case it continues or takes its stiffness from, a spectrum case its
//!   modal case, automatic loads that take the modes the first modal case). When one modal case runs, they all
//!   do (the first is the run's own: its masses and its modes serve the others).
//! - **The run**: the model with every other case solved apart (`run_apart`: they have results, in the folder),
//!   written into a new folder after the kept cases are copied there, block for block; then the summary is put
//!   together (the kept cases' heads first, the modes kept when none ran, the notes of the earlier run that name
//!   none of the cases run now) and the new folder takes the old one's place.
//! - **A full run instead** (the function says so): no earlier folder that opens, another structure (any edit
//!   outside the cases), a cracked case in the model (solved apart by its own run), a case with steps in the
//!   model (its folder is not copied yet).
//!
//! The folder then lists the kept cases first, in their earlier order, then the cases run now in the run's
//! order; results worked out later find each case by its id and step, not by its place.

use std::collections::HashSet;
use std::path::Path;

use osab_solver::results::CaseResults;
use osab_solver::{Id, Model, RunOptions};

use super::{fingerprints, RunWriter, Stored};
use crate::Mesher;

/// What a run that added to a folder did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Added {
    /// The folder's entries kept from the earlier run.
    pub kept: usize,
    /// The cases (load cases, combinations, spectrum and modal cases) run now, by id, sorted.
    pub run: Vec<String>,
}

/// The cases to run again (ids, sorted) and the earlier folder's entries to keep (their numbers).
type Plan = (Vec<String>, Vec<usize>);

/// The cases to run again for `model` given the earlier folder `old`, and the folder's entries to keep; None
/// when a full run is needed.
pub(super) fn plan(old: &Stored, model: &Model) -> Result<Option<Plan>, String> {
    let with_steps = model
        .load_cases
        .iter()
        .any(|c| c.nonlinear.as_ref().is_some_and(|n| n.has_steps()));
    // History and buckling cases: a full run too, for now (their records are not copied yet).
    let with_steps =
        with_steps || !model.history_cases.is_empty() || !model.buckling_cases.is_empty();
    // Plastic laws (laws with memory): a full run too, for now (a case continuing one kept would need its
    // memory, which the folder does not keep).
    let with_steps = with_steps
        || model.staged_field().is_some()
        || model.link_properties.iter().any(|p| {
            p.nonlinear
                .values()
                .any(|l| l.law == osab_solver::model::LawKind::Plastic)
        });
    if old.partial() || with_steps || model.load_cases.iter().any(|c| c.cracked.is_some()) {
        return Ok(None);
    }
    let (before, now) = (fingerprints(&old.model()?), fingerprints(model));
    if before.structure != now.structure {
        return Ok(None);
    }
    let (runs, _) = model.for_run().map_err(|e| e.to_string())?;
    let modal: Vec<String> = runs.modal_cases().iter().map(|m| m.id.0.clone()).collect();
    let full: Vec<String> = runs
        .load_cases
        .iter()
        .map(|c| c.id.0.clone())
        .chain(runs.load_combinations.iter().map(|c| c.id.0.clone()))
        .chain(runs.spectrum_cases.iter().map(|c| c.id.0.clone()))
        .chain(modal.iter().cloned())
        .collect();
    let in_full: HashSet<&str> = full.iter().map(String::as_str).collect();
    // What the earlier folder has results of: its entries and its modal cases.
    let summary = old.summary()?;
    let mut had: HashSet<String> = old.cases().iter().map(|c| c.id.clone()).collect();
    had.extend(summary["modal"]["id"].as_str().map(str::to_string));
    had.extend(old.other_modal_cases().into_iter().map(|(id, _)| id));
    let mut run: Vec<String> = full
        .iter()
        .filter(|id| before.cases.get(*id) != now.cases.get(*id) || !had.contains(*id))
        .cloned()
        .collect();
    let mut seen: HashSet<String> = run.iter().cloned().collect();
    let mut i = 0;
    while i < run.len() {
        for n in now.needs.get(&run[i]).into_iter().flatten() {
            if in_full.contains(n.as_str()) && seen.insert(n.clone()) {
                run.push(n.clone());
            }
        }
        i += 1;
        if i == run.len() && modal.iter().any(|m| seen.contains(m)) {
            for m in &modal {
                if seen.insert(m.clone()) {
                    run.push(m.clone());
                }
            }
        }
    }
    let kept = (0..old.cases().len())
        .filter(|&k| {
            let id = old.cases()[k].id.as_str();
            in_full.contains(id) && !seen.contains(id)
        })
        .collect();
    run.sort();
    Ok(Some((run, kept)))
}

/// Runs `model` into the folder `dir` of an earlier run, adding to it: the cases whose fingerprint changed run
/// again with what they need, the others keep their results (see the module notes). Each case run is handed to
/// `out` too. None when a full run is needed (nothing was changed on the disk then).
pub fn add_run(
    mesher: &dyn Mesher,
    dir: &Path,
    model: &Model,
    options: &RunOptions,
    out: &mut dyn FnMut(&CaseResults) -> Result<(), String>,
) -> Result<Option<Added>, String> {
    // Here too: with no case to run again, no run would check them.
    model.check_drawn().map_err(|e| e.to_string())?;
    // Twice: another run may put its folder in the place just now.
    let Some(old) = (0..2).find_map(|_| {
        super::settle(dir);
        Stored::open(dir).ok()
    }) else {
        return Ok(None);
    };
    let Some((run, kept)) = plan(&old, model)? else {
        return Ok(None);
    };
    super::clear_leftovers(dir);
    // Removed when the run ends before the new folder is in its place.
    let new = super::swap::Unfinished(super::fresh(dir));
    let mut w = RunWriter::create(&new.0, model)?;
    for &k in &kept {
        w.copy_entry(&old, k)?;
    }
    let rest = if run.is_empty() {
        None
    } else {
        let names: HashSet<&str> = run.iter().map(String::as_str).collect();
        let mut sub = model.clone();
        let apart: Vec<Id> = {
            let (runs, _) = model.for_run().map_err(|e| e.to_string())?;
            runs.load_cases
                .iter()
                .map(|c| c.id.clone())
                .chain(runs.load_combinations.iter().map(|c| c.id.clone()))
                .chain(runs.spectrum_cases.iter().map(|c| c.id.clone()))
                .chain(runs.modal_cases().iter().map(|m| m.id.clone()))
                .filter(|id| !names.contains(id.0.as_str()))
                .collect()
        };
        sub.run_apart.extend(apart);
        let results = crate::run_each_with(mesher, &sub, None, options, &mut |c| {
            // A combination of parts that run is run too, even when solved apart: its kept results stand.
            if !names.contains(c.id.0.as_str()) {
                return Ok(());
            }
            out(&c).map_err(osab_solver::Error::Invalid)?;
            w.case(&c).map_err(osab_solver::Error::Write)
        })
        .map_err(|e| e.to_string())?;
        Some(results)
    };
    let run_set: HashSet<String> = run.iter().cloned().collect();
    let opened = old.opened();
    w.finish_added(model, rest, &old, &kept, &run_set)
        .map_err(|e| match opened.is_in(dir) {
            true => e,
            false => format!("{}: {}", dir.display(), super::swap::OTHERS),
        })?;
    drop(old);
    super::swap::replace_opened(dir, &opened).map_err(|e| super::format::io("replace", dir, e))?;
    Ok(Some(Added {
        kept: kept.len(),
        run,
    }))
}
