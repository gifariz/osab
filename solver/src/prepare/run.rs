use crate::model::{Id, Model};
use crate::Error;

impl Model {
    /// The model as it runs: the cases set not to run (and those solved apart, `run_apart`) left out,
    /// combinations with no load cases in them left out, and every combination that uses one (or a
    /// combination left out); the modal case stays while a spectrum case runs. With a note saying what was
    /// left out without results: the cases solved apart, and combinations left out only because of them,
    /// are not named.
    pub fn for_run(&self) -> Result<(std::borrow::Cow<'_, Model>, Option<String>), Error> {
        // A case that runs runs the cases it names (`continue_from`, `stiffness_from`), even when they are
        // set not to run.
        let named = self.named_by_running();
        if !named.is_empty() {
            let mut m = self.clone();
            m.not_run.retain(|id| !named.contains(id));
            let (run, note) = m.for_run()?;
            let ids: Vec<String> = named.iter().map(|id| id.to_string()).collect();
            let ran = format!(
                "Load cases set not to run that run for the cases that continue them or take their stiffness: {}",
                ids.join(", ")
            );
            let note = Some(match note {
                Some(n) => format!("{ran}; {n}"),
                None => ran,
            });
            return Ok((std::borrow::Cow::Owned(run.into_owned()), note));
        }
        let empty: Vec<String> = self
            .load_combinations
            .iter()
            .filter(|c| c.items.is_empty())
            .map(|c| c.id.to_string())
            .collect();
        if self.not_run.is_empty() && self.run_apart.is_empty() && empty.is_empty() {
            return Ok((std::borrow::Cow::Borrowed(self), None));
        }
        let off: std::collections::HashSet<&Id> =
            self.not_run.iter().chain(&self.run_apart).collect();
        let mut m = self.clone();
        m.not_run.clear();
        m.run_apart.clear();
        m.load_combinations.retain(|c| !c.items.is_empty());
        m.load_cases.retain(|c| !off.contains(&c.id));
        m.spectrum_cases.retain(|c| !off.contains(&c.id));
        m.buckling_cases.retain(|c| !off.contains(&c.id));
        // A modal case set not to run still runs for the response spectrum and history cases that use it.
        let for_spectra: std::collections::HashSet<Id> = m
            .spectrum_cases
            .iter()
            .filter_map(|c| m.modal_of(c).map(|mc| mc.id.clone()))
            .collect();
        let mut used = for_spectra.clone();
        used.extend(m.history_modals());
        let modal_off: Vec<Id> = m
            .modal_cases()
            .iter()
            .filter(|mc| off.contains(&mc.id))
            .map(|mc| mc.id.clone())
            .collect();
        m.retain_modal(|mc| !off.contains(&mc.id) || used.contains(&mc.id));
        let mut dropped = Vec::new();
        loop {
            let cases: std::collections::HashSet<Id> = m
                .load_cases
                .iter()
                .map(|c| c.id.clone())
                .chain(m.spectrum_cases.iter().map(|c| c.id.clone()))
                .chain(m.history_cases.iter().map(|c| c.id.clone()))
                .collect();
            let combos: std::collections::HashSet<Id> =
                m.load_combinations.iter().map(|c| c.id.clone()).collect();
            let before = m.load_combinations.len();
            m.load_combinations.retain(|c| {
                let runs = c.items.iter().all(|it| match (&it.case, &it.combo) {
                    (Some(id), _) => cases.contains(id),
                    (None, Some(id)) => combos.contains(id),
                    (None, None) => true,
                });
                if !runs {
                    dropped.push(c.id.to_string());
                }
                runs
            });
            if m.load_combinations.len() == before {
                break;
            }
        }
        if m.load_cases.is_empty()
            && m.spectrum_cases.is_empty()
            && m.buckling_cases.is_empty()
            && m.history_cases.is_empty()
            && !m.has_modal()
        {
            return Err(Error::Invalid(
                "not_run: every case is set not to run".into(),
            ));
        }
        // Combinations left out only because they use a case solved apart have results.
        if !self.run_apart.is_empty() {
            let mut alone = self.clone();
            alone.run_apart.clear();
            let without: std::collections::HashSet<String> = match alone.for_run() {
                Ok((std::borrow::Cow::Owned(a), _)) => {
                    let kept: std::collections::HashSet<&Id> =
                        a.load_combinations.iter().map(|c| &c.id).collect();
                    self.load_combinations
                        .iter()
                        .filter(|c| !c.items.is_empty() && !kept.contains(&c.id))
                        .map(|c| c.id.to_string())
                        .collect()
                }
                _ => Default::default(),
            };
            dropped.retain(|id| without.contains(id));
        }
        let ids: Vec<String> = self.not_run.iter().map(|id| id.to_string()).collect();
        if ids.is_empty() && empty.is_empty() && dropped.is_empty() {
            return Ok((std::borrow::Cow::Owned(m), None));
        }
        let mut parts = Vec::new();
        if !ids.is_empty() {
            parts.push(format!("Cases not run (no results): {}", ids.join(", ")));
        }
        if !empty.is_empty() {
            parts.push(format!(
                "Warning: load combinations with no load cases in them left out (no results): {}",
                empty.join(", ")
            ));
        }
        let mut note = parts.join("; ");
        if !dropped.is_empty() {
            note += &format!("; combinations that use them: {}", dropped.join(", "));
        }
        for id in modal_off.iter().filter(|id| m.is_modal(id)) {
            let what = if for_spectra.contains(id) {
                "response spectrum"
            } else {
                "history"
            };
            note += &format!("; the modal case {id} runs anyway for the {what} cases");
        }
        Ok((std::borrow::Cow::Owned(m), Some(note)))
    }

    /// The modal cases the history cases use (the first one where a history names none). Every history runs:
    /// `not_run` cannot name one.
    fn history_modals(&self) -> impl Iterator<Item = Id> + '_ {
        self.history_cases
            .iter()
            .filter(|c| c.uses_modal())
            .filter_map(|c| {
                let first = || self.first_modal().map(|mc| mc.id.clone());
                c.modal.clone().or_else(first)
            })
    }

    /// The combinations with a case that does not run, directly or through another one.
    pub fn unsolved_combinations(&self) -> std::collections::HashSet<Id> {
        let named = self.named_by_running();
        let solved = |id: &Id| !self.not_run.contains(id) || named.contains(id);
        let mut out = std::collections::HashSet::new();
        loop {
            let before = out.len();
            for c in &self.load_combinations {
                let made = c.items.iter().all(|it| match (&it.case, &it.combo) {
                    (Some(id), _) => solved(id),
                    (None, Some(id)) => !out.contains(id),
                    (None, None) => true,
                });
                if !made {
                    out.insert(c.id.clone());
                }
            }
            if out.len() == before {
                return out;
            }
        }
    }

    /// The cases set not to run that a running case names (`continue_from`, `stiffness_from`, a modal,
    /// buckling or history case's), directly or through another so named, in the model's order.
    pub fn named_by_running(&self) -> Vec<Id> {
        let names = |c: &crate::model::LoadCase| -> Vec<Id> {
            c.nonlinear
                .as_ref()
                .and_then(|n| n.continue_from.clone())
                .into_iter()
                .chain(c.stiffness_from.clone())
                .collect()
        };
        if !self.load_cases.iter().any(|c| !names(c).is_empty())
            && !self
                .modal_cases()
                .iter()
                .any(|mc| mc.stiffness_from.is_some())
            && !self
                .buckling_cases
                .iter()
                .any(|bc| bc.stiffness_from.is_some())
            && !self.history_cases.iter().any(|c| c.continue_from.is_some())
        {
            return Vec::new();
        }
        let off: std::collections::HashSet<&Id> =
            self.not_run.iter().chain(&self.run_apart).collect();
        let mut runs: std::collections::HashSet<Id> = self
            .load_cases
            .iter()
            .filter(|c| !off.contains(&c.id))
            .map(|c| c.id.clone())
            .collect();
        // A modal case that runs (or is used by a running spectrum or history case) runs the case whose
        // stiffness it takes.
        let used_modal: std::collections::HashSet<Id> = self
            .spectrum_cases
            .iter()
            .filter(|sc| !off.contains(&sc.id))
            .filter_map(|sc| self.modal_of(sc).map(|mc| mc.id.clone()))
            .chain(self.history_modals())
            .collect();
        runs.extend(
            self.modal_cases()
                .iter()
                .filter(|mc| !off.contains(&mc.id) || used_modal.contains(&mc.id))
                .filter_map(|mc| mc.stiffness_from.clone()),
        );
        // A buckling case that runs runs the case whose stiffness it takes.
        runs.extend(
            self.buckling_cases
                .iter()
                .filter(|bc| !off.contains(&bc.id))
                .filter_map(|bc| bc.stiffness_from.clone()),
        );
        // A history runs the static case it starts from.
        runs.extend(
            self.history_cases
                .iter()
                .filter_map(|c| c.continue_from.clone()),
        );
        loop {
            let more: Vec<Id> = self
                .load_cases
                .iter()
                .filter(|c| runs.contains(&c.id))
                .flat_map(names)
                .filter(|id| !runs.contains(id))
                .collect();
            if more.is_empty() {
                break;
            }
            runs.extend(more);
        }
        self.load_cases
            .iter()
            .filter(|c| runs.contains(&c.id) && self.not_run.contains(&c.id))
            .map(|c| c.id.clone())
            .collect()
    }
}
