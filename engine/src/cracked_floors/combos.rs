use std::collections::{HashMap, HashSet};

use osab_solver::cracked::is_live_part;
use osab_solver::model::{ComboType, LoadCase, LoadCombination};
use osab_solver::results::CaseResults;
use osab_solver::{Error, Id, Model};

/// Combinations that use a cracked case, directly or through other combinations.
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
                i.case.as_ref().is_some_and(|id| cracked.contains(id))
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
    let off: HashSet<&Id> = rest.not_run.iter().chain(&rest.run_apart).collect();
    let others = rest.load_cases.iter().any(|c| !off.contains(&c.id))
        || rest.spectrum_cases.iter().any(|c| !off.contains(&c.id))
        || rest.modal.as_ref().is_some_and(|m| !off.contains(&m.id));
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
    let (template, s) =
        sum.ok_or_else(|| Error::Invalid(format!("combination {}: it has no items", c.id)))?;
    let mut r = osab_solver::combine::with_values(&template, &s);
    r.id = c.id.clone();
    r.combination = Some(ComboType::LinearAdd);
    r.step = None;
    r.cracked.clear();
    Ok(r)
}
