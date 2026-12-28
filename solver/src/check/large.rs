//! Checks for nonlinear static cases with large displacements (`geometry: "large"`).
use super::bad;
use crate::model::{
    Geometry, HingeBehaviour, HingeKind, Id, LoadCase, Model, NonlinearCase, PDeltaMethod,
};
use crate::Error;

impl Model {
    fn check_large_ref(&self, kind: &str, case: &Id, field: &str, id: &Id) -> Result<(), Error> {
        if self.is_large(id) {
            return bad(format!(
                "{kind} {case}: {field} names {id}, a case with large displacements: not built yet"
            ));
        }
        Ok(())
    }

    /// Refuses `geometry: "large"` on a staged load case.
    pub(super) fn check_large_stage(&self, _c: &LoadCase, n: &NonlinearCase) -> Result<(), String> {
        if n.geometry == Geometry::Large {
            return Err("large displacements in stages: not built yet".into());
        }
        Ok(())
    }

    /// Checks large-displacement load cases and load cases that name them.
    pub(super) fn check_large_cases(&self) -> Result<(), Error> {
        for c in &self.load_cases {
            if let Some(n) = c
                .nonlinear
                .as_ref()
                .filter(|n| n.geometry == Geometry::Large)
            {
                if n.continue_from.is_some() {
                    return bad(format!(
                        "load case {}: a case with large displacements starts from no load: put all its loads into it (continue_from is not built for it yet)",
                        c.id
                    ));
                }
                if let Some(f) = self.frames.iter().find(|f| {
                    f.hinges.iter().any(|h| {
                        self.hinge_entry(&h.property)
                            .is_none_or(|e| !e.is_capacity())
                    })
                }) {
                    return bad(format!(
                        "load case {}: large displacements do not act with frame hinges yet (frame {})",
                        c.id, f.id
                    ));
                }
                if let Some((g, frame)) = self
                    .generated_hinges()
                    .into_iter()
                    .filter(|g| {
                        g.kind != HingeKind::FiberWall && g.behaviour == HingeBehaviour::Backbone
                    })
                    .find_map(|g| g.objects.first().cloned().map(|f| (g, f)))
                {
                    let _ = g;
                    return bad(format!(
                        "load case {}: large displacements do not act with frame hinges yet (frame {})",
                        c.id, frame
                    ));
                }
                if let Some(a) = self.areas.iter().find(|a| {
                    self.area_section(&a.section)
                        .is_some_and(|s| self.area_has_fiber_wall(a, s))
                }) {
                    return bad(format!(
                        "load case {}: large displacements do not act with fiber walls yet (area {})",
                        c.id, a.id
                    ));
                }
                if let Some(p) = self
                    .link_properties
                    .iter()
                    .find(|p| p.fiber_hinge.is_some())
                {
                    return bad(format!(
                        "load case {}: large displacements do not act with fiber hinges yet (link property {})",
                        c.id, p.id
                    ));
                }
                if self
                    .p_delta
                    .as_ref()
                    .is_some_and(|p| p.method == PDeltaMethod::Mass)
                {
                    return bad(format!(
                        "load case {}: large displacements with P-Delta from the mass: not built yet",
                        c.id
                    ));
                }
            }
            if let Some(id) = c.nonlinear.as_ref().and_then(|n| n.continue_from.as_ref()) {
                self.check_large_ref("load case", &c.id, "continue_from", id)?;
            }
            if let Some(id) = c.stiffness_from.as_ref() {
                self.check_large_ref("load case", &c.id, "stiffness_from", id)?;
            }
        }
        Ok(())
    }

    /// Refuses modal cases whose `stiffness_from` names a large-displacement case.
    pub(super) fn check_large_modal(&self) -> Result<(), Error> {
        for mc in self.modal_cases() {
            if let Some(id) = mc.stiffness_from.as_ref() {
                self.check_large_ref("modal case", &mc.id, "stiffness_from", id)?;
            }
        }
        Ok(())
    }

    /// Refuses `geometry: "large"` on history cases, and buckling/history cases naming a large case.
    pub(super) fn check_large_history(&self) -> Result<(), Error> {
        for c in &self.buckling_cases {
            if let Some(id) = c.stiffness_from.as_ref() {
                self.check_large_ref("buckling case", &c.id, "stiffness_from", id)?;
            }
        }
        for c in &self.history_cases {
            if c.geometry == Some(Geometry::Large) {
                return bad(format!(
                    "history case {}: geometry \"large\" is for nonlinear static cases",
                    c.id
                ));
            }
            if let Some(id) = c.continue_from.as_ref() {
                self.check_large_ref("history case", &c.id, "continue_from", id)?;
            }
        }
        Ok(())
    }
}
