//! Checks for a nonlinear modal history (the fast modal method).

use super::bad;
use crate::model::history::{HistoryCase, HistoryStart, HistoryType};
use crate::model::{Id, Model};
use crate::Error;

impl Model {
    pub(super) fn check_fast_history(&self, c: &HistoryCase) -> Result<(), Error> {
        let what = format!("history case {}", c.id);
        if c.kind == HistoryType::Direct {
            if c.method.is_some() {
                return bad(format!("{what}: method is for a nonlinear modal history"));
            }
            return Ok(());
        }
        if !c.is_fast() {
            for (present, name) in [
                (c.substeps.is_some(), "substeps"),
                (c.tolerance.is_some(), "tolerance"),
                (c.method.is_some(), "method"),
            ] {
                if present {
                    return bad(format!(
                        "{what}: {name} is for a nonlinear history (nonlinear: true)"
                    ));
                }
            }
            return Ok(());
        }
        if let Some(m) = &c.method {
            if m != "fast" {
                return bad(format!(
                    "{what}: unknown method \"{m}\" (\"fast\" is the only one)"
                ));
            }
        }
        if let Some(tol) = c.tolerance {
            if !(tol.is_finite() && tol > 0.0) {
                return bad(format!("{what}: tolerance must be above 0"));
            }
        }
        if c.start != HistoryStart::Rest {
            return bad(format!(
                "{what}: a periodic start is for a linear modal history"
            ));
        }
        if let Some(a) = self.areas.iter().find(|a| {
            self.area_section(&a.section)
                .is_some_and(|p| self.area_has_fiber_wall(a, p))
        }) {
            return bad(format!(
                "{what}: the fast modal method acts on links only; area {} has a fiber wall",
                a.id
            ));
        }
        if let Some(f) = self.frames.iter().find(|f| !f.hinges.is_empty()) {
            return bad(format!(
                "{what}: the fast modal method acts on links only; frame {} has hinges",
                f.id
            ));
        }
        if let Some(s) = self.springs.iter().find(|s| !s.one_sided.is_empty()) {
            return bad(format!(
                "{what}: the fast modal method acts on links only; joint {} has a one-sided spring",
                s.node
            ));
        }
        // Only what is used counts: a property nothing is given does no harm.
        let area_sided = |id: &Id| {
            (self.area_spring_props.iter()).any(|p| &p.id == id && !p.one_sided.is_empty())
        };
        if let Some(a) =
            (self.areas.iter()).find(|a| a.area_spring.as_ref().is_some_and(area_sided))
        {
            return bad(format!(
                "{what}: the fast modal method acts on links only; area {} has a one-sided spring",
                a.id
            ));
        }
        let line_sided = |id: &Id| {
            (self.line_spring_props.iter()).any(|p| &p.id == id && !p.one_sided.is_empty())
        };
        if let Some(f) =
            (self.frames.iter()).find(|f| f.line_spring.as_ref().is_some_and(line_sided))
        {
            return bad(format!(
                "{what}: the fast modal method acts on links only; frame {} has a one-sided spring",
                f.id
            ));
        }
        let fiber_hinge =
            |id: &Id| (self.link_properties.iter()).any(|p| &p.id == id && p.fiber_hinge.is_some());
        if let Some(l) = (self.links.iter()).find(|l| l.property.as_ref().is_some_and(fiber_hinge))
        {
            return bad(format!(
                "{what}: the fast modal method acts on links only; link {} has a fiber hinge",
                l.id
            ));
        }
        let has_link_law = self.links.iter().any(|l| {
            l.property.as_ref().is_some_and(|pid| {
                self.link_properties
                    .iter()
                    .any(|p| &p.id == pid && !p.nonlinear.is_empty())
            })
        });
        if !has_link_law {
            return bad(format!(
                "{what}: no link has a law: leave out nonlinear for a linear modal history"
            ));
        }
        Ok(())
    }
}
