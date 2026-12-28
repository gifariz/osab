//! What the mesh step works into loads and pieces, or leaves out, checked on the drawn model: the analysis model does
//! not show it any more, so [`Model::validate`] does not see it in a run.

use crate::model::{Id, LoadPattern, Model};
use crate::Error;
use std::collections::HashSet;

impl Model {
    /// The rules a drawn model is asked for before the mesh step, by whoever takes one: a run, the mesh command, the
    /// memory estimate, a run that adds to a results folder. They are the rules of [`Model::validate`] for the
    /// settings of automatic loads, and the acceptance checks ([`Model::check_drawn_acceptance`]). Nothing is asked of
    /// a load pattern that nothing takes loads from.
    pub fn check_drawn(&self) -> Result<(), Error> {
        self.check_format()?;
        self.check_drawn_loads()?;
        self.check_drawn_acceptance()
    }

    /// The part of [`Model::check_drawn`] that the results themselves depend on: the settings of automatic loads. Asked
    /// for alone where the results of an earlier run are worked out further, which a wrong acceptance check does not spoil.
    pub fn check_drawn_loads(&self) -> Result<(), Error> {
        for p in self.used_patterns() {
            self.check_pattern(p)?;
        }
        Ok(())
    }

    /// The patterns that a case, a mass source or the P-Delta load takes loads from, and those their notional loads
    /// follow.
    fn used_patterns(&self) -> Vec<&LoadPattern> {
        let cases = self
            .load_cases
            .iter()
            .flat_map(|c| (c.loads.iter().map(|l| &l.pattern)).chain(c.stage_patterns()));
        let mass = (self
            .mass_source
            .iter()
            .chain(&self.mass_sources)
            .flat_map(|s| &s.loads))
        .chain(self.p_delta.iter().flat_map(|p| &p.loads))
        .filter_map(|l| l.pattern.as_ref());
        let modal = (self.modal.iter().chain(&self.modal_cases))
            .flat_map(|m| &m.starts)
            .filter_map(|s| s.pattern.as_ref());
        let history =
            (self.history_cases.iter().flat_map(|c| &c.loads)).filter_map(|l| l.pattern.as_ref());
        let buckling = (self.buckling_cases.iter().flat_map(|c| &c.loads)).map(|l| &l.pattern);
        let mut used: HashSet<&Id> = cases
            .chain(mass)
            .chain(modal)
            .chain(history)
            .chain(buckling)
            .collect();
        let bases: Vec<&Id> = (self.load_patterns.iter())
            .filter(|p| used.contains(&p.id))
            .filter_map(|p| p.notional.as_ref().map(|n| &n.pattern))
            .collect();
        used.extend(bases);
        self.load_patterns
            .iter()
            .filter(|p| used.contains(&p.id))
            .collect()
    }
}

/// Refuses a pattern's rows (story, diaphragm) of a `setting` when none of them names a story and a diaphragm the model
/// has; `what` names the pattern. The message lists the rows and what the model has.
pub(super) fn some_row_fits(
    rows: &[(&Id, &Id)],
    model: &Model,
    what: &str,
    setting: &str,
) -> Result<(), String> {
    if rows.is_empty()
        || rows
            .iter()
            .any(|(story, diaphragm)| model.has_floor(story, diaphragm))
    {
        return Ok(());
    }
    let rows: Vec<String> = rows.iter().map(|(s, d)| format!("{s}, {d}")).collect();
    let named = (model.diaphragms.iter().map(|d| &d.id))
        .chain(model.areas.iter().filter_map(|a| a.diaphragm.as_ref()))
        .chain(model.nodes.iter().filter_map(|n| n.diaphragm.as_ref()));
    let mut seen = HashSet::new();
    let diaphragms: Vec<&str> = named
        .filter(|d| seen.insert(*d))
        .map(|d| d.0.as_str())
        .collect();
    let stories: Vec<&str> = model.stories.iter().map(|s| s.id.0.as_str()).collect();
    let list = |names: Vec<&str>| match names.is_empty() {
        true => "none".to_string(),
        false => names.join(", "),
    };
    Err(format!(
        "{what}: none of the {setting} names a story and a diaphragm the model has: {}. The model's stories: {}; its \
         diaphragms: {}",
        rows.join("; "),
        list(stories),
        list(diaphragms)
    ))
}
