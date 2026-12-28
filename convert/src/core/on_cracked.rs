//! Cases on the stiffness of a cracked case, once every case of the text is in the model. What the solver refuses
//! is left out with its words, and what rests on it; a combination that mixes them with other cases must be a sum.

use std::collections::HashSet;

use osab_solver::model::{ComboType, LoadCase, LoadCombination, ModalCase};
use osab_solver::{Id, Model};

use super::report::Report;

const REFUSED: &str = "case.initial.cracked.solver";

/// The model with no case but `load_cases`, to ask the solver and the mesh step about them.
pub(crate) fn probe_of(model: &Model, load_cases: Vec<LoadCase>) -> Model {
    let mut probe = model.clone();
    probe.load_cases = load_cases;
    probe.modal_cases.clear();
    probe.modal = None;
    probe.spectrum_cases.clear();
    probe.buckling_cases.clear();
    probe.history_cases.clear();
    probe.load_combinations.clear();
    probe
}

/// The cracked case that `from` names, as the only case of a list.
fn source(model: &Model, from: Option<&Id>) -> Option<Vec<LoadCase>> {
    let c = (model.load_cases.iter()).find(|c| Some(&c.id) == from && c.cracked.is_some())?;
    Some(vec![c.clone()])
}

/// Why the solver refuses a case on the cracked case `from`, which `add` puts beside it. A model that it refuses
/// without the case too says nothing about the case.
fn refused(model: &Model, from: Option<&Id>, add: impl Fn(&mut Model)) -> Option<String> {
    let mut probe = probe_of(model, source(model, from)?);
    // Automatic loads may need a modal case: all of them, on the model's stiffness.
    probe.modal_cases = model.modal_cases().to_vec();
    for c in &mut probe.modal_cases {
        c.stiffness_from = None;
    }
    let check = |p: &mut Model| {
        p.version = Some(p.format_needed());
        p.validate().map_err(|e| e.to_string())
    };
    check(&mut probe).ok()?;
    add(&mut probe);
    check(&mut probe).err()
}

pub(crate) fn finish(model: &mut Model, report: &mut Report) {
    if !model.has_cracked_dependents() {
        return;
    }
    first_modal_case(model, report);
    static_cases(model, report);
    let left = modal_cases(model, report);
    buckling_cases(model, report);
    on_modes(model, report, &left);
    let m = &*model;
    let n = (m.load_cases.iter().map(|c| &c.id))
        .chain(m.modal_cases().iter().map(|c| &c.id))
        .chain(m.buckling_cases.iter().map(|c| &c.id))
        .filter(|id| m.on_cracked(id).is_some())
        .count();
    if n > 0 {
        report.note(format!(
            "cases on the stiffness of a cracked case ({n}): OSAB takes the cracking of the end of that case and keeps it"
        ));
    }
}

/// The model's first modal case gives automatic wind and seismic loads their periods, which the solver does not
/// take from a cracked case: it stays on the model's stiffness.
fn first_modal_case(model: &mut Model, report: &mut Report) {
    let needs = osab_solver::wind::needs_modes(model) || osab_solver::seismic::needs_modes(model);
    let Some(first) = model.first_modal().map(|m| m.id.clone()) else {
        return;
    };
    if !needs || model.on_cracked(&first).is_none() {
        return;
    }
    for c in (model.modal.iter_mut()).chain(&mut model.modal_cases) {
        if c.id == first {
            c.stiffness_from = None;
        }
    }
    report.warn(
        "case.initial.cracked.periods",
        &format!("modal case {first}, on the stiffness of a cracked case"),
        "the automatic wind or seismic loads take their periods from it: it is on the model's stiffness here",
        1,
    );
}

fn static_cases(model: &mut Model, report: &mut Report) {
    let m = &*model;
    let left: Vec<(Id, String)> = (m.load_cases.iter())
        .filter_map(|c| {
            let why = refused(m, c.stiffness_from.as_ref(), |p| {
                p.load_cases.push(c.clone())
            })?;
            Some((c.id.clone(), why))
        })
        .collect();
    for (id, why) in left {
        let what = "static cases on the stiffness of a cracked case";
        report.drop(REFUSED, what, &why, Some(&id.0));
        model.load_cases.retain(|c| c.id != id);
    }
}

/// Gives the modal cases left out; they leave the model once the cases on them are gone.
fn modal_cases(model: &mut Model, report: &mut Report) -> HashSet<Id> {
    let mut left = HashSet::new();
    for c in model.modal_cases() {
        let add = |p: &mut Model| {
            for x in p.modal_cases.iter_mut().filter(|x| x.id == c.id) {
                x.stiffness_from = c.stiffness_from.clone();
            }
        };
        if let Some(why) = refused(model, c.stiffness_from.as_ref(), add) {
            let what = "modal cases on the stiffness of a cracked case";
            report.drop(REFUSED, what, &why, Some(&c.id.0));
            left.insert(c.id.clone());
        }
    }
    left
}

fn buckling_cases(model: &mut Model, report: &mut Report) {
    for c in std::mem::take(&mut model.buckling_cases) {
        let add = |p: &mut Model| p.buckling_cases.push(c.clone());
        if let Some(why) = refused(model, c.stiffness_from.as_ref(), add) {
            let what = "buckling cases on the stiffness of a cracked case";
            report.drop(REFUSED, what, &why, Some(&c.id.0));
        } else {
            model.buckling_cases.push(c);
        }
    }
}

/// The spectrum and history cases on a modal case left out go with it; a history on the modes of a cracked case is
/// not analysed, and goes with those that continue it.
fn on_modes(model: &mut Model, report: &mut Report, left: &HashSet<Id>) {
    let first = model.first_modal().map(|m| m.id.clone());
    let modes = |named: &Option<Id>| named.clone().or(first.clone());
    let lost = |named: &Option<Id>| modes(named).is_some_and(|id| left.contains(&id));
    let mut gone: Vec<(&str, &str, &str, Id)> = Vec::new();
    model.spectrum_cases.retain(|s| {
        let keep = !lost(&s.modal);
        if !keep {
            let what = "response spectrum cases on a modal case left out";
            gone.push(("case.spectrum.modal", what, "left out", s.id.clone()));
        }
        keep
    });
    let mut histories = HashSet::new();
    for h in std::mem::take(&mut model.history_cases) {
        let why = if h.uses_modal() && lost(&h.modal) {
            let what = "history case using a modal case left out";
            ("case.history.modal", what, "left out")
        } else if h.uses_modal()
            && modes(&h.modal).is_some_and(|id| model.on_cracked(&id).is_some())
        {
            let what = "history cases on the modes of a cracked case";
            (REFUSED, what, "they are not analysed yet: left out")
        } else if (h.continue_from.as_ref()).is_some_and(|id| histories.contains(id)) {
            let what = "history cases continuing a case left out";
            ("case.history.initial", what, "left out")
        } else {
            model.history_cases.push(h);
            continue;
        };
        histories.insert(h.id.clone());
        gone.push((why.0, why.1, why.2, h.id));
    }
    for (rule, what, effect, id) in gone {
        report.drop(rule, what, effect, Some(&id.0));
    }
    if !left.is_empty() {
        let keep = |c: &ModalCase| !left.contains(&c.id);
        model.modal = model.modal.take().filter(keep);
        model.modal_cases.retain(keep);
    }
}

/// The combinations the solver does not take: with a cracked case, or with cases on one together with others, only a
/// sum of cases and combinations with one value each. Cases on one cracked case may be combined in any way.
pub(crate) fn combinations(model: &mut Model, report: &mut Report) {
    let m = &*model;
    // One that holds such a combination is such a one itself.
    let bad: HashSet<Id> = (m.load_combinations.iter())
        .filter(|c| {
            let mut leaves = Vec::new();
            leaf_cases(m, c, &mut HashSet::new(), &mut leaves);
            let on: Vec<Option<&Id>> = leaves.iter().map(|id| m.on_cracked(id)).collect();
            let touches =
                on.iter().any(Option::is_some) || leaves.iter().any(|id| m.is_cracked(id));
            let on_one = on.iter().all(|cr| cr.is_some() && *cr == on[0]);
            touches && !on_one && !is_sum(m, c, &mut HashSet::new())
        })
        .map(|c| c.id.clone())
        .collect();
    model.load_combinations.retain(|c| {
        let keep = !bad.contains(&c.id);
        if !keep {
            report.drop(
                "combo.cracked",
                "combinations that use cracked cases, or cases on the stiffness of one with others",
                "such a combination must be Linear Add of cases and combinations with one value each: left out",
                Some(&c.id.0),
            );
        }
        keep
    });
}

fn leaf_cases<'a>(
    m: &'a Model,
    c: &'a LoadCombination,
    seen: &mut HashSet<&'a Id>,
    out: &mut Vec<&'a Id>,
) {
    if !seen.insert(&c.id) {
        return;
    }
    for item in &c.items {
        out.extend(&item.case);
        let part = |id: &Id| m.load_combinations.iter().find(|c| c.id == *id);
        if let Some(part) = item.combo.as_ref().and_then(part) {
            leaf_cases(m, part, seen, out);
        }
    }
}

/// A Linear Add of cases and such combinations, each with one value.
fn is_sum<'a>(m: &'a Model, c: &'a LoadCombination, seen: &mut HashSet<&'a Id>) -> bool {
    if !seen.insert(&c.id) {
        return true;
    }
    let one_value = |id: &Id| {
        let steps = |p: &Id| (m.load_patterns.iter()).any(|q| q.id == *p && q.steps() > 1);
        !m.is_spectrum(id)
            && !m.is_history(id)
            && !m.has_steps(id)
            && !(m.load_cases.iter())
                .any(|c| c.id == *id && c.loads.iter().any(|l| steps(&l.pattern)))
    };
    c.kind == ComboType::LinearAdd
        && c.items.iter().all(|item| match (&item.case, &item.combo) {
            (Some(id), _) => one_value(id),
            (None, Some(id)) => (m.load_combinations.iter())
                .find(|c| c.id == *id)
                .is_some_and(|c| is_sum(m, c, seen)),
            (None, None) => true,
        })
}
