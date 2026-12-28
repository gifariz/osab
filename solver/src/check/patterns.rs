use super::{bad, Index};
use crate::model::{AutoLoad, Id, LoadCase, LoadCombination, LoadPattern, Model, PatternType};
use crate::Error;
use std::collections::HashMap;

impl Model {
    pub(super) fn check_patterns(&self, patterns: &Index<'_, LoadPattern>) -> Result<(), Error> {
        for c in &self.load_cases {
            for l in &c.loads {
                if !patterns.contains_key(&l.pattern) {
                    return bad(format!(
                        "load case {}: unknown load pattern {}",
                        c.id, l.pattern
                    ));
                }
                if !l.scale.is_finite() {
                    return bad(format!(
                        "load case {}: the scale of {} must be a number",
                        c.id, l.pattern
                    ));
                }
            }
        }
        for p in &self.load_patterns {
            self.check_pattern(p)?;
        }
        Ok(())
    }

    /// A pattern's own rules: its automatic loads' settings, its user loads' eccentricities and its self-weight.
    pub(super) fn check_pattern(&self, p: &LoadPattern) -> Result<(), Error> {
        let user = matches!(
            (p.kind, p.auto),
            (PatternType::Wind, Some(AutoLoad::UserWind))
                | (PatternType::Seismic, Some(AutoLoad::UserSeismic))
        );
        if !p.wind_loads.is_empty() && !user {
            return bad(format!(
                    "load pattern {}: user story loads need a Wind pattern with \"auto\": \"user-wind\" or a \
                     Seismic pattern with \"auto\": \"user-seismic\"",
                    p.id
                ));
        }
        if p.wind_loads
            .iter()
            .any(|w| !(w.ecc_ratio.is_finite() && w.ecc_ratio >= 0.0))
        {
            return bad(format!(
                "load pattern {}: an eccentricity ratio must be 0 or more",
                p.id
            ));
        }
        let wind_code = matches!(
            p.auto,
            Some(AutoLoad::Asce716 | AutoLoad::Asce722 | AutoLoad::KdsWind)
        );
        if p.auto == Some(AutoLoad::KdsWind) && p.kind != PatternType::Wind {
            return bad(format!(
                "load pattern {}: \"kds41-12-00\" wind loads need a Wind pattern",
                p.id
            ));
        }
        match (p.auto, &p.wind) {
                (Some(auto), Some(code)) if wind_code && p.kind == PatternType::Wind => {
                    if p.seismic.is_some() {
                        return bad(format!(
                            "load pattern {}: a Wind pattern takes \"wind\" settings, not \"seismic\"",
                            p.id
                        ));
                    }
                    crate::wind::WindCode {
                        standard: auto.wind_standard(),
                        ..code.clone()
                    }
                    .check(self, &format!("load pattern {}", p.id))
                    .map_err(Error::Invalid)?;
                }
                (_, None) if wind_code && p.kind == PatternType::Wind => {
                    return bad(format!(
                        "load pattern {}: automatic wind loads need their \"wind\" settings",
                        p.id
                    ))
                }
                (_, Some(_)) => {
                    return bad(format!(
                        "load pattern {}: \"wind\" settings need a Wind pattern with \"auto\": \"asce7-16\", \
                         \"asce7-22\" or \"kds41-12-00\"",
                        p.id
                    ))
                }
                _ => {}
            }
        let code_wind = p.kind == PatternType::Wind && wind_code;
        let spectrum_auto = !code_wind && matches!(p.auto, Some(AutoLoad::Asce722 | AutoLoad::Kds));
        match (spectrum_auto, &p.seismic_spectrum) {
                (true, Some(sp)) => {
                    if p.kind != PatternType::Seismic {
                        return bad(format!(
                            "load pattern {}: \"asce7-22\" and \"kds41-17-00\" seismic loads need a Seismic \
                             pattern",
                            p.id
                        ));
                    }
                    if p.seismic.is_some() {
                        return bad(format!(
                            "load pattern {}: these loads take \"seismic_spectrum\" settings, not \"seismic\"",
                            p.id
                        ));
                    }
                    let sp = crate::seismic::SpectrumSeismic {
                        code: if p.auto == Some(AutoLoad::Kds) {
                            crate::seismic::SpectrumCode::Kds
                        } else {
                            crate::seismic::SpectrumCode::Asce722
                        },
                        ..sp.clone()
                    };
                    sp.check(self, &format!("load pattern {}", p.id))
                        .map_err(Error::Invalid)?;
                }
                (true, None) => {
                    return bad(format!(
                        "load pattern {}: these seismic loads need their \"seismic_spectrum\" settings",
                        p.id
                    ))
                }
                (false, Some(_)) => {
                    return bad(format!(
                        "load pattern {}: \"seismic_spectrum\" settings need a Seismic pattern with \"auto\": \
                         \"asce7-22\" or \"kds41-17-00\"",
                        p.id
                    ))
                }
                _ => {}
            }
        match (p.auto, &p.seismic) {
            _ if code_wind || spectrum_auto => {}
            (Some(AutoLoad::Asce716), Some(code)) => {
                if p.kind != PatternType::Seismic {
                    return bad(format!(
                        "load pattern {}: \"asce7-16\" loads need a Seismic pattern",
                        p.id
                    ));
                }
                code.check(self, &format!("load pattern {}", p.id))
                    .map_err(Error::Invalid)?;
            }
            (Some(AutoLoad::Asce716), None) => {
                return bad(format!(
                    "load pattern {}: \"asce7-16\" needs its \"seismic\" settings",
                    p.id
                ))
            }
            (_, Some(_)) => {
                return bad(format!(
                    "load pattern {}: \"seismic\" settings need \"auto\": \"asce7-16\"",
                    p.id
                ))
            }
            _ => {}
        }
        if !p.self_weight.is_finite() {
            return bad(format!(
                "load pattern {}: the self-weight multiplier must be a number",
                p.id
            ));
        }
        Ok(())
    }

    pub(super) fn check_combinations(
        &self,
        cases: &Index<'_, LoadCase>,
        combos: &Index<'_, LoadCombination>,
    ) -> Result<(), Error> {
        for c in &self.load_combinations {
            if cases.contains_key(&c.id) {
                return bad(format!(
                    "load combination {}: a load case has the same name",
                    c.id
                ));
            }
            for it in &c.items {
                match (&it.case, &it.combo) {
                    (Some(id), None)
                        if !cases.contains_key(id)
                            && !self.is_spectrum(id)
                            && !self.is_history(id) =>
                    {
                        return bad(format!("load combination {}: unknown load case {id}", c.id))
                    }
                    (None, Some(id)) if !combos.contains_key(id) => {
                        return bad(format!(
                            "load combination {}: unknown load combination {id}",
                            c.id
                        ))
                    }
                    (Some(_), None) | (None, Some(_)) => {}
                    _ => {
                        return bad(format!(
                            "load combination {}: each item names one case or one combo",
                            c.id
                        ))
                    }
                }
                if !it.scale.is_finite() {
                    return bad(format!(
                        "load combination {}: scale factors must be numbers",
                        c.id
                    ));
                }
            }
        }
        // No combination may contain itself (directly or through others).
        fn visit<'a>(
            id: &'a Id,
            combos: &HashMap<&'a Id, &'a LoadCombination>,
            path: &mut Vec<&'a Id>,
            done: &mut Vec<&'a Id>,
        ) -> Result<(), Error> {
            if done.contains(&id) {
                return Ok(());
            }
            if path.contains(&id) {
                return Err(Error::Invalid(format!(
                    "load combination {id} contains itself (through {})",
                    path.iter()
                        .map(|p| p.to_string())
                        .collect::<Vec<_>>()
                        .join(" > ")
                )));
            }
            path.push(id);
            for it in &combos[id].items {
                if let Some(child) = &it.combo {
                    visit(child, combos, path, done)?;
                }
            }
            path.pop();
            done.push(id);
            Ok(())
        }
        let mut done = Vec::new();
        for c in &self.load_combinations {
            visit(&c.id, combos, &mut Vec::new(), &mut done)?;
        }

        Ok(())
    }
}
