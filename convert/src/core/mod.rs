pub(crate) mod cases;
pub(crate) mod cracking;
pub(crate) mod export_prep;
pub(crate) mod import_ctx;
pub(crate) mod notes;
pub(crate) mod on_cracked;
pub(crate) mod projected;
pub mod report;
pub mod rules;
pub(crate) mod spring_sides;
pub(crate) mod stages;
pub mod text;
pub mod units;

/// Adds `IO`, `LS`, `CP` to `model.limit_states` in that order for every limit state used on an
/// imported material, hinge property, or plastic link law, keeping any `limit_states` the model
/// already has. Emits one report line when any are added.
pub(crate) fn populate_limit_states(model: &mut osab_solver::Model, report: &mut report::Report) {
    use std::collections::HashSet;

    use osab_solver::model::LimitState;
    use osab_solver::Id;

    let mut used: HashSet<&str> = HashSet::new();
    for mat in &model.materials {
        if let Some(lims) = mat.nonlinear.as_ref().and_then(|nl| nl.limits.as_ref()) {
            for k in lims.keys() {
                used.insert(k.0.as_str());
            }
        }
    }
    for hp in &model.hinge_properties {
        for k in hp.limits.keys() {
            used.insert(k.as_str());
        }
    }
    for lp in &model.link_properties {
        for law in lp.nonlinear.values() {
            for k in law.limits.keys() {
                used.insert(k.as_str());
            }
        }
    }
    if used.is_empty() {
        return;
    }
    let mut added = Vec::new();
    for name in ["IO", "LS", "CP"] {
        if used.contains(name) && !model.limit_states.iter().any(|ls| ls.id.0 == name) {
            model.limit_states.push(LimitState {
                id: Id(name.to_string()),
            });
            added.push(name);
        }
    }
    if !added.is_empty() {
        report.note(format!(
            "limit states added from imported limits: {}",
            added.join(", ")
        ));
    }
}
