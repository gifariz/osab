use super::{bad, Index};
use crate::model::{LoadCase, LoadCombination, LoadPattern, ModalType, Model, Node, PDeltaMethod};
use crate::Error;

impl Model {
    pub(super) fn check_cases(
        &self,
        nodes: &Index<'_, Node>,
        cases: &Index<'_, LoadCase>,
        patterns: &Index<'_, LoadPattern>,
        combos: &Index<'_, LoadCombination>,
    ) -> Result<(), Error> {
        for m in &self.masses {
            if !nodes.contains_key(&m.node) {
                return bad(format!("masses: unknown node {}", m.node));
            }
            if !m.as_array().iter().all(|v| v.is_finite() && *v >= 0.0) {
                return bad(format!(
                    "masses at joint {}: values must be numbers of 0 or more",
                    m.node
                ));
            }
        }
        self.check_case_set(cases, combos)?;
        for src in self.mass_sources() {
            for l in &src.loads {
                match (&l.pattern, &l.case) {
                    (Some(p), None) if l.loads.is_none() && !patterns.contains_key(p) => {
                        return bad(format!("mass source: unknown load pattern {p}"));
                    }
                    (None, Some(c)) if !cases.contains_key(c) => {
                        return bad(format!("mass source: unknown load case {c}"));
                    }
                    (Some(_), None) | (None, Some(_)) => {}
                    _ => {
                        return bad(
                            "mass source: each item names one load pattern (or one load case)"
                                .into(),
                        )
                    }
                }
                if !l.scale.is_finite() {
                    return bad(format!(
                        "mass source: the scale of {} must be a number",
                        l.name()
                    ));
                }
            }
        }
        if let Some(pd) = &self.p_delta {
            if pd.method == PDeltaMethod::Loads && pd.loads.is_empty() {
                return bad("P-Delta from loads: at least one load pattern (or load case)".into());
            }
            for l in &pd.loads {
                match (&l.pattern, &l.case) {
                    (Some(p), None) if l.loads.is_none() && !patterns.contains_key(p) => {
                        return bad(format!("P-Delta: unknown load pattern {p}"));
                    }
                    (None, Some(c)) if !cases.contains_key(c) => {
                        return bad(format!("P-Delta: unknown load case {c}"));
                    }
                    (Some(_), None) | (None, Some(_)) => {}
                    _ => {
                        return bad(
                            "P-Delta: each load names one load pattern (or one load case)".into(),
                        )
                    }
                }
                if !l.scale.is_finite() {
                    return bad(format!(
                        "P-Delta: the scale of {} must be a number",
                        l.name()
                    ));
                }
            }
        }
        for mc in self.modal_cases() {
            if mc.modes == 0 {
                return bad(format!("modal case {}: at least one mode", mc.id));
            }
            if cases.contains_key(&mc.id) || combos.contains_key(&mc.id) {
                return bad(format!(
                    "modal case {}: a load case or combination has the same name",
                    mc.id
                ));
            }
            match mc.kind {
                ModalType::Eigen if !mc.starts.is_empty() => {
                    return bad(format!(
                        "modal case {}: starting loads are for Ritz vectors (\"type\": \"ritz\")",
                        mc.id
                    ));
                }
                ModalType::Ritz if mc.starts.is_empty() => {
                    return bad(format!(
                        "modal case {}: Ritz vectors need at least one starting load",
                        mc.id
                    ));
                }
                _ => {}
            }
            for st in &mc.starts {
                match (&st.accel, &st.pattern) {
                    (Some(_), None) => {}
                    (None, Some(p)) if st.loads.is_some() || patterns.contains_key(p) => {}
                    (None, Some(p)) => {
                        return bad(format!("modal case {}: unknown load pattern {p}", mc.id));
                    }
                    _ => {
                        return bad(format!(
                            "modal case {}: each starting load is one acceleration (UX, UY, UZ, RX, RY, RZ) or one load pattern",
                            mc.id
                        ));
                    }
                }
            }
        }
        crate::spectrum::validate(
            &self.spectrum_functions,
            &self.spectrum_cases,
            self.has_modal(),
            &|id| cases.contains_key(id) || combos.contains_key(id) || self.is_modal(id),
        )?;
        for c in &self.spectrum_cases {
            if let Some(id) = &c.modal {
                if !self.is_modal(id) {
                    return bad(format!("spectrum case {}: unknown modal case {id}", c.id));
                }
            }
        }
        for id in &self.not_run {
            if !(cases.contains_key(id)
                || self.is_spectrum(id)
                || self.is_modal(id)
                || self.buckling_cases.iter().any(|b| &b.id == id))
            {
                return bad(format!("not_run: unknown case {id}"));
            }
        }
        Ok(())
    }

    /// The case set: one form of the mass source and of the modal case, the
    /// sources' and modal cases' names, what each modal case and linear case names.
    fn check_case_set(
        &self,
        cases: &Index<'_, LoadCase>,
        combos: &Index<'_, LoadCombination>,
    ) -> Result<(), Error> {
        if self.mass_source.is_some() && !self.mass_sources.is_empty() {
            return bad(
                "mass_source and mass_sources: give one of them (mass_sources for several)".into(),
            );
        }
        if self.modal.is_some() && !self.modal_cases.is_empty() {
            return bad("modal and modal_cases: give one of them (modal_cases for several)".into());
        }
        let mut sources = std::collections::HashSet::new();
        for s in &self.mass_sources {
            let Some(id) = &s.id else {
                return bad("mass_sources: each mass source needs an id".into());
            };
            if !sources.insert(id) {
                return bad(format!("mass source {id}: two mass sources have this name"));
            }
        }
        let mut modal = std::collections::HashSet::new();
        for mc in self.modal_cases() {
            if !modal.insert(&mc.id) {
                return bad(format!(
                    "modal case {}: two modal cases have this name",
                    mc.id
                ));
            }
            if cases.contains_key(&mc.id) || combos.contains_key(&mc.id) || self.is_spectrum(&mc.id)
            {
                return bad(format!(
                    "modal case {}: a load case, combination or spectrum case has the same name",
                    mc.id
                ));
            }
            if let Some(id) = &mc.mass_source {
                if !self
                    .mass_sources()
                    .iter()
                    .any(|s| s.id.as_ref() == Some(id))
                {
                    return bad(format!("modal case {}: unknown mass source {id}", mc.id));
                }
            }
            if let Some(id) = &mc.stiffness_from {
                if !mc.stiffness.is_model() {
                    return bad(format!(
                        "modal case {}: stiffness_from and an unstressed stiffness exclude each other",
                        mc.id
                    ));
                }
                if self.is_history(id) {
                    return bad(format!(
                        "modal case {}: stiffness_from names {id}, which is a history case (a case cannot take its stiffness from a direct history)",
                        mc.id
                    ));
                }
                match cases.get(id) {
                    None => {
                        return bad(format!(
                            "modal case {}: stiffness_from names {id}, which is not a load case",
                            mc.id
                        ))
                    }
                    Some(c) if c.cracked.is_some() => {
                        if let Some(p) = c.loads.iter().find(|l| {
                            self.load_patterns
                                .iter()
                                .find(|pat| pat.id == l.pattern)
                                .map_or(1, |pat| pat.steps())
                                > 1
                        }) {
                            return bad(format!(
                                "modal case {}: stiffness_from names {id}, a cracked case with several steps (load pattern {})",
                                mc.id, p.pattern
                            ));
                        }
                        let is_first = self.first_modal().is_some_and(|f| f.id == mc.id);
                        let periods = self.load_patterns.iter().any(|p| p.needs_modes())
                            || self.load_sets().any(|c| c.auto_loads_need_modes());
                        if is_first && periods {
                            return bad(format!(
                                "modal case {}: it is the model's first, and the automatic loads take their periods from it: it cannot take its stiffness from the cracked case {id}",
                                mc.id
                            ));
                        }
                    }
                    Some(c) if c.nonlinear.is_none() => {
                        return bad(format!(
                            "modal case {}: stiffness_from names {id}, which is not a nonlinear static case",
                            mc.id
                        ))
                    }
                    Some(_) => {}
                }
            }
        }
        self.check_large_modal()?;
        for c in &self.load_cases {
            if c.stiffness.is_model() {
                continue;
            }
            let other = if c.nonlinear.is_some() {
                Some("a nonlinear static case")
            } else if c.stiffness_from.is_some() {
                Some("stiffness_from")
            } else if c.cracked.is_some() {
                Some("a cracked case")
            } else {
                None
            };
            if let Some(other) = other {
                return bad(format!(
                    "load case {}: the unstressed stiffness is for linear cases ({other} here)",
                    c.id
                ));
            }
        }
        Ok(())
    }

    /// The monitors: unique names, one measure each, every joint, story and link named exists, a strain
    /// gauge's joints distinct and apart, terms not empty and their factors numbers.
    pub(super) fn check_monitors(&self) -> Result<(), Error> {
        use crate::model::Measure;
        let mut ids = std::collections::HashSet::new();
        let joint = |m: &crate::model::Monitor, j: &crate::model::Id| -> Result<(), Error> {
            if self.node(j).is_none() {
                return bad(format!("monitor {}: unknown joint {j}", m.id));
            }
            Ok(())
        };
        for m in &self.monitors {
            if !ids.insert(&m.id) {
                return bad(format!("monitor {}: two monitors have this name", m.id));
            }
            let measure = match m.measure() {
                Ok(x) => x,
                Err(why) => return bad(format!("monitor {}: {why}", m.id)),
            };
            match measure {
                Measure::Joint(j, _) => joint(m, j)?,
                Measure::JointVelocity(j, _) | Measure::JointAcceleration(j, _) => {
                    joint(m, j)?;
                    let has_direct = self
                        .history_cases
                        .iter()
                        .any(|h| h.kind == crate::model::history::HistoryType::Direct);
                    if !has_direct {
                        return bad(format!(
                            "monitor {}: joint velocity and acceleration monitors require a direct-integration history case",
                            m.id
                        ));
                    }
                }
                Measure::StoryDrift(s) => {
                    if !self.stories.iter().any(|st| st.id == s.story) {
                        return bad(format!("monitor {}: unknown story {}", m.id, s.story));
                    }
                }
                Measure::Base(_) => {}
                Measure::Link(l, _) => {
                    if self.link(l).is_none() {
                        return bad(format!("monitor {}: unknown link {l}", m.id));
                    }
                }
                Measure::Fiber(w, _) => {
                    if !self.areas.iter().any(|a| {
                        &a.id == w
                            && self
                                .area_section(&a.section)
                                .is_some_and(|s| self.area_has_fiber_wall(a, s))
                    }) {
                        return bad(format!(
                            "monitor {}: wall {w} needs wall_reinforcement",
                            m.id
                        ));
                    }
                }
                Measure::Hinge(f, h, _) => {
                    let Some(frame) = self.frames.iter().find(|fr| &fr.id == f) else {
                        return bad(format!("monitor {}: unknown frame {f}", m.id));
                    };
                    if h >= frame.hinges.len() {
                        return bad(format!(
                            "monitor {}: frame {f} has {} hinge(s), not index {h}",
                            m.id,
                            frame.hinges.len()
                        ));
                    }
                }
                Measure::Strain(g) => {
                    let [a, b] = &g.joints;
                    joint(m, a)?;
                    joint(m, b)?;
                    let (pa, pb) = (
                        crate::model::coords(self.node(a).expect("checked")),
                        crate::model::coords(self.node(b).expect("checked")),
                    );
                    if a == b || pa == pb {
                        return bad(format!(
                            "monitor {}: a strain gauge's two joints must be different joints apart",
                            m.id
                        ));
                    }
                }
                Measure::Terms(terms) => {
                    if terms.is_empty() {
                        return bad(format!("monitor {}: terms: at least one term", m.id));
                    }
                    for t in terms {
                        joint(m, &t.joint)?;
                        if !t.factor.is_finite() {
                            return bad(format!(
                                "monitor {}: the factor of joint {} must be a number",
                                m.id, t.joint
                            ));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
