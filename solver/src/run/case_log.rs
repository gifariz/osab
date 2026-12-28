//! The run log's header and case lines (`crate::log`).

use crate::log::RunLog;
use crate::model::Model;
use crate::results::{CaseResults, Step};
use crate::structure::Structure;

impl RunLog {
    /// The header of a solve: the analysis model's counts, the equations, the cases by kind, the threads and the
    /// memory plan.
    pub(crate) fn header(&self, structure: &Structure, estimate: &crate::memory::Estimate) {
        if !self.is_on() {
            return;
        }
        let model = structure.model;
        self.line(|| {
            let sw = if structure.simplified_walls.is_empty() {
                String::new()
            } else {
                format!(", {} simplified wall elements", structure.simplified_walls.len())
            };
            let ss = if structure.simplified_slabs.is_empty() {
                String::new()
            } else {
                format!(", {} simplified slab elements", structure.simplified_slabs.len())
            };
            format!(
                "analysis model: {} joints, {} frame elements, {} shell elements{sw}{ss}, {} links, {} edge constraints, \
                 {} wall corner springs; {} equations",
                model.nodes.len(),
                structure.frames.len(),
                structure.shells.len(),
                model.links.len(),
                structure.edge_ties.len(),
                structure.wall_joints.len(),
                structure.map.n_eq
            )
        });
        self.line(|| {
            let mut kinds: Vec<(&str, usize)> = Vec::new();
            for c in &model.load_cases {
                let kind = case_kind(model, &c.id);
                match kinds.iter_mut().find(|k| k.0 == kind) {
                    Some(k) => k.1 += 1,
                    None => kinds.push((kind, 1)),
                }
            }
            kinds.push(("modal", model.modal_cases().len()));
            kinds.push(("response spectrum", model.spectrum_cases.len()));
            kinds.push(("history", model.history_cases.len()));
            kinds.push(("buckling", model.buckling_cases.len()));
            kinds.push(("combination", model.load_combinations.len()));
            let list: Vec<String> = kinds
                .iter()
                .filter(|k| k.1 > 0)
                .map(|(kind, n)| format!("{n} {kind}"))
                .collect();
            let not_run = if model.not_run.is_empty() {
                String::new()
            } else {
                format!(" ({} set not to run)", model.not_run.len())
            };
            format!("cases: {}{not_run}", list.join(", "))
        });
        self.line(|| {
            const GB: f64 = 1024.0 * 1024.0 * 1024.0;
            let free = estimate
                .free
                .map_or_else(|| "not known".to_string(), |f| format!("{:.1} GB", f as f64 / GB));
            format!(
                "plan: {} thread(s), {} load case(s) solved together; memory needed about {:.1} GB, free {free}; \
                 the factorization about {:.2e} operations, its largest front {}",
                estimate.plan.threads,
                estimate.plan.batch,
                estimate.need.total() as f64 / GB,
                estimate.operations,
                estimate.largest_front
            )
        });
    }
}

/// What kind of case `id` is, for the log.
pub(crate) fn case_kind(model: &Model, id: &crate::Id) -> &'static str {
    if let Some(c) = model.load_cases.iter().find(|c| &c.id == id) {
        if c.nonlinear.as_ref().is_some_and(|n| n.stages.is_some()) {
            "staged static"
        } else if c.nonlinear.is_some() {
            "nonlinear static"
        } else if c.cracked.is_some() {
            "cracked static"
        } else {
            "linear static"
        }
    } else if model.modal_cases.iter().any(|c| &c.id == id) {
        "modal"
    } else if model.spectrum_cases.iter().any(|c| &c.id == id) {
        "response spectrum"
    } else if let Some(h) = model.history_cases.iter().find(|c| &c.id == id) {
        match h.kind {
            crate::model::history::HistoryType::Modal => "history",
            crate::model::history::HistoryType::Direct => "direct history",
        }
    } else if model.buckling_cases.iter().any(|c| &c.id == id) {
        "buckling"
    } else if model.load_combinations.iter().any(|c| &c.id == id) {
        "combination"
    } else {
        "case"
    }
}

/// Counts the results handed on per case and writes one line when a case's last has gone (the next case
/// begins, or [`CaseLines::end`]).
#[derive(Default)]
pub(crate) struct CaseLines {
    current: Option<(crate::Id, usize, bool)>,
}

impl CaseLines {
    pub(crate) fn take(&mut self, log: &RunLog, model: &Model, case: &CaseResults) {
        if !log.is_on() {
            return;
        }
        let stepped = matches!(case.step, Some(Step::Number(_)));
        match &mut self.current {
            Some((id, n, s)) if *id == case.id => {
                *n += 1;
                *s |= stepped;
            }
            _ => {
                self.end(log, model);
                self.current = Some((case.id.clone(), 1, stepped));
            }
        }
    }

    pub(crate) fn end(&mut self, log: &RunLog, model: &Model) {
        if let Some((id, n, stepped)) = self.current.take() {
            log.phase(|| {
                let kind = case_kind(model, &id);
                if stepped || n > 1 {
                    format!("case {id} ({kind}): {n} results")
                } else {
                    format!("case {id} ({kind})")
                }
            });
        }
    }
}
