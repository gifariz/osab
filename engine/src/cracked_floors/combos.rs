use std::collections::{HashMap, HashSet};

use osab_solver::cracked::is_live_part;
use osab_solver::model::{ComboType, LoadCase, LoadCombination};
use osab_solver::results::CaseResults;
use osab_solver::{Error, Id, Model};

/// Combinations that use a cracked case or a dependent of a cracked case, directly or through other
/// combinations.
pub(super) fn cracked_combos<'a>(
    model: &'a Model,
    cracked: &HashSet<&Id>,
) -> Vec<&'a LoadCombination> {
    let mut uses: HashSet<&Id> = HashSet::new();
    loop {
        let before = uses.len();
        for c in &model.load_combinations {
            if uses.contains(&c.id) {
                continue;
            }
            let hit = c.items.iter().any(|i| {
                i.case
                    .as_ref()
                    .is_some_and(|id| cracked.contains(id) || model.on_cracked(id).is_some())
                    || i.combo.as_ref().is_some_and(|id| uses.contains(id))
            });
            if hit {
                uses.insert(&c.id);
            }
        }
        if uses.len() == before {
            break;
        }
    }
    model
        .load_combinations
        .iter()
        .filter(|c| uses.contains(&c.id))
        .collect()
}

/// Partition of combinations that use cracked cases or their dependents:
/// - `in_dep_run`: combinations whose leaf cases are all dependents of one cracked case (run inside
///   that cracked case's dependent run, under any `ComboType`);
/// - `after`: combinations that mix dependents with anything else, or use cracked cases directly
///   (worked out afterwards by `linear_add`).
pub(super) struct ComboPlan<'a> {
    pub in_dep_run: HashMap<Id, Vec<&'a LoadCombination>>,
    pub after: Vec<&'a LoadCombination>,
}

/// Collects leaf case ids referenced by combination `id` in traversal order.
fn leaf_cases<'a>(model: &'a Model, id: &Id, seen: &mut HashSet<Id>, out: &mut Vec<&'a Id>) {
    if !seen.insert(id.clone()) {
        return;
    }
    let Some(c) = model.load_combinations.iter().find(|c| &c.id == id) else {
        return;
    };
    for it in &c.items {
        match (&it.case, &it.combo) {
            (Some(cid), _) => out.push(cid),
            (None, Some(cid)) => leaf_cases(model, cid, seen, out),
            (None, None) => {}
        }
    }
}

/// Whether a combination is a Linear Add of cases and combinations with one value each (excluding
/// spectrum cases and non-LinearAdd combinations; multi-step load cases are refused by `linear_add`).
fn is_mixed_linear_add(model: &Model, id: &Id, seen: &mut HashSet<Id>) -> bool {
    if !seen.insert(id.clone()) {
        return true;
    }
    let Some(c) = model.load_combinations.iter().find(|c| &c.id == id) else {
        return false;
    };
    if c.kind != ComboType::LinearAdd {
        return false;
    }
    c.items.iter().all(|it| match (&it.case, &it.combo) {
        (Some(cid), _) => !model.is_spectrum(cid),
        (None, Some(cid)) => is_mixed_linear_add(model, cid, seen),
        (None, None) => true,
    })
}

/// Validates and partitions `combos` (from [`cracked_combos`]) into per-cracked-case dependent
/// combinations and post-run `linear_add` combinations.
pub(super) fn plan_combos<'a>(
    model: &'a Model,
    combos: &[&'a LoadCombination],
) -> Result<ComboPlan<'a>, Error> {
    let mut in_dep_run: HashMap<Id, Vec<&'a LoadCombination>> = HashMap::new();
    let mut after: Vec<&'a LoadCombination> = Vec::new();
    for &c in combos {
        let mut leaves = Vec::new();
        leaf_cases(model, &c.id, &mut HashSet::new(), &mut leaves);
        let first_dep = leaves
            .iter()
            .find_map(|&cid| model.on_cracked(cid).map(|cr| (cid, cr)));
        match first_dep {
            None => {
                // Uses a cracked case directly (no dependents): keep today's refusal wording.
                if c.kind != ComboType::LinearAdd {
                    return Err(Error::Invalid(format!(
                        "combination {}: a combination using a cracked case must be Linear Add",
                        c.id
                    )));
                }
                after.push(c);
            }
            Some((dep_id, cr_id)) => {
                let other = leaves
                    .iter()
                    .copied()
                    .find(|&cid| model.on_cracked(cid) != Some(cr_id));
                match other {
                    None => {
                        // Every leaf is a dependent of the same cracked case `cr_id`.
                        in_dep_run.entry(cr_id.clone()).or_default().push(c);
                    }
                    Some(other_id) => {
                        if !is_mixed_linear_add(model, &c.id, &mut HashSet::new()) {
                            return Err(Error::Invalid(format!(
                                "combination {}: it takes {}, on the stiffness of cracked case {}, together with {}: such a combination must be Linear Add of cases and combinations with one value each",
                                c.id, dep_id, cr_id, other_id
                            )));
                        }
                        after.push(c);
                    }
                }
            }
        }
    }
    Ok(ComboPlan { in_dep_run, after })
}

/// The id of the empty case the run of the other cases gets when only cracked cases run.
pub(super) const CRACKED_ONLY: &str = "~cracked-only";

/// The model of the run of the other cases of a model with cracked cases (`model` with its patterns
/// written into the cases; `cases`: its cracked cases): the cracked cases solved apart (`run_apart`: left
/// out, with the combinations using them, but not named in the run's note), the beam design's live part cases left out, and, when nothing else runs,
/// an empty case of its own (`CRACKED_ONLY`) for its notes, mesh and set-up, whose results are not handed on.
pub(super) fn others_run(model: &Model, cases: &[&LoadCase]) -> Model {
    let mut rest = model.clone();
    // The live part cases are the beam design's alone.
    rest.load_cases.retain(|c| !is_live_part(&c.id));
    // Solved apart: left out of this run without a note (they get their results there).
    for c in cases {
        rest.run_apart.push(c.id.clone());
    }
    let has_dependents = model.has_cracked_dependents();
    if has_dependents {
        for c in &model.load_cases {
            if model.on_cracked(&c.id).is_some() {
                rest.run_apart.push(c.id.clone());
            }
        }
        for s in &model.spectrum_cases {
            if model.on_cracked(&s.id).is_some() {
                rest.run_apart.push(s.id.clone());
            }
        }
        for m in model.modal_cases() {
            if model.on_cracked(&m.id).is_some() {
                rest.run_apart.push(m.id.clone());
            }
        }
        for b in &model.buckling_cases {
            if model.on_cracked(&b.id).is_some() {
                rest.run_apart.push(b.id.clone());
            }
        }
        rest.station_cases = model
            .load_cases
            .iter()
            .filter(|c| c.cracked.is_none() && !is_live_part(&c.id))
            .cloned()
            .collect();
    }
    let off: HashSet<&Id> = rest.not_run.iter().chain(&rest.run_apart).collect();
    let others = rest.load_cases.iter().any(|c| !off.contains(&c.id))
        || rest.spectrum_cases.iter().any(|c| !off.contains(&c.id))
        || rest.modal_cases().iter().any(|m| !off.contains(&m.id))
        || rest.buckling_cases.iter().any(|b| !off.contains(&b.id));
    if !others {
        rest.load_cases.push(LoadCase {
            id: Id(CRACKED_ONLY.to_string()),
            ..Default::default()
        });
    }
    rest
}

/// A Linear Add combination worked out from its parts' results.
pub(super) fn linear_add(
    c: &LoadCombination,
    kept: &HashMap<Id, CaseResults>,
) -> Result<CaseResults, Error> {
    let mut sum: Option<(CaseResults, Vec<f64>)> = None;
    let mut not_run_stopped: Option<String> = None;
    for item in &c.items {
        let id = item.case.as_ref().or(item.combo.as_ref()).ok_or_else(|| {
            Error::Invalid(format!("combination {}: an item names nothing", c.id))
        })?;
        let r = kept.get(id).ok_or_else(|| {
            Error::Invalid(format!(
                "combination {}: {} has no single set of results to add",
                c.id, id
            ))
        })?;
        if not_run_stopped.is_none() {
            if let Some(why) = osab_solver::combine::not_run_why(r.stopped.as_deref()) {
                not_run_stopped = Some(if item.combo.is_some() && why.starts_with("it takes ") {
                    format!("{}{why}", osab_solver::combine::NOT_RUN_PREFIX)
                } else {
                    format!(
                        "{}it takes {id} ({why})",
                        osab_solver::combine::NOT_RUN_PREFIX
                    )
                });
            }
        }
        let v = osab_solver::combine::values(r);
        match &mut sum {
            None => {
                let s = v.iter().map(|x| x * item.scale).collect();
                sum = Some((osab_solver::combine::envelope_template(r), s));
            }
            Some((_, s)) => {
                if s.len() != v.len() {
                    return Err(Error::Invalid(format!(
                        "combination {}: its parts' results do not line up (frame stations differ)",
                        c.id
                    )));
                }
                for (a, b) in s.iter_mut().zip(&v) {
                    *a += b * item.scale;
                }
            }
        }
    }
    let (template, mut s) =
        sum.ok_or_else(|| Error::Invalid(format!("combination {}: it has no items", c.id)))?;
    if not_run_stopped.is_some() {
        s.fill(0.0);
    }
    let mut r = osab_solver::combine::with_values(&template, &s);
    r.id = c.id.clone();
    r.combination = Some(ComboType::LinearAdd);
    r.step = None;
    r.cracked.clear();
    r.stopped = not_run_stopped;
    Ok(r)
}
