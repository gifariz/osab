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
        if let Some(src) = &self.mass_source {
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
        if let Some(mc) = &self.modal {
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
            self.modal.is_some(),
            &|id| {
                cases.contains_key(id)
                    || combos.contains_key(id)
                    || self.modal.as_ref().is_some_and(|m| &m.id == id)
            },
        )?;
        for id in &self.not_run {
            if !(cases.contains_key(id)
                || self.is_spectrum(id)
                || self.modal.as_ref().is_some_and(|m| &m.id == id))
            {
                return bad(format!("not_run: unknown case {id}"));
            }
        }
        Ok(())
    }
}
