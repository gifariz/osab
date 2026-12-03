use crate::model::{Id, Model};
use crate::Error;

impl Model {
    /// The model as it runs: the cases set not to run (and those solved apart, `run_apart`) left out,
    /// combinations with no load cases in them left out, and every combination that uses one (or a
    /// combination left out); the modal case stays while a spectrum case runs. With a note saying what was
    /// left out without results: the cases solved apart, and combinations left out only because of them,
    /// are not named.
    pub fn for_run(&self) -> Result<(std::borrow::Cow<'_, Model>, Option<String>), Error> {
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
        let modal_off = m.modal.as_ref().filter(|mc| off.contains(&mc.id)).cloned();
        if modal_off.is_some() && m.spectrum_cases.is_empty() {
            m.modal = None;
        }
        let mut dropped = Vec::new();
        loop {
            let cases: std::collections::HashSet<Id> = m
                .load_cases
                .iter()
                .map(|c| c.id.clone())
                .chain(m.spectrum_cases.iter().map(|c| c.id.clone()))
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
        if m.load_cases.is_empty() && m.spectrum_cases.is_empty() && m.modal.is_none() {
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
        if let Some(mc) = modal_off.filter(|_| m.modal.is_some()) {
            note += &format!(
                "; the modal case {} runs anyway for the response spectrum cases",
                mc.id
            );
        }
        Ok((std::borrow::Cow::Owned(m), Some(note)))
    }
}
