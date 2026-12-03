use crate::model::lateral::wind::{Exposure, ExposureFrom, WindCode, WindStandard};
use crate::model::Model;

/// An error naming `name` unless `v` is a finite number above 0; `what` names the pattern.
fn positive(what: &str, v: f64, name: &str) -> Result<(), String> {
    if v.is_finite() && v > 0.0 {
        Ok(())
    } else {
        Err(format!("{what}: {name} must be more than 0"))
    }
}

impl WindCode {
    /// Checks the settings; `what` names the pattern.
    ///
    /// The checks run in a fixed order and the first one that fails gives the error, so each stage
    /// below is called in turn and the order of the stages is part of the behaviour.
    pub fn check(&self, model: &Model, what: &str) -> Result<(), String> {
        self.check_values(what)?;
        self.check_kds_options(what)?;
        self.check_response(model, what)?;
        self.check_accel_damping(what)?;
        self.check_modal_needs(model, what)?;
        self.check_standard_options(what)?;
        self.check_case_and_pressures(what)?;
        self.check_object_exposure(model, what)?;
        self.check_frame_exposure(what)?;
        self.check_widths(model, what)?;
        // The stories the loads are spread over: at least two levels, the top above the bottom.
        match self.range(model) {
            Some(levels) if levels.len() >= 2 => Ok(()),
            Some(_) => Err(format!("{what}: the top story must be above the bottom story")),
            None => Err(format!(
                "{what}: automatic wind loads need stories (and the top and bottom stories named there)"
            )),
        }
    }

    /// Checks the factors and ratios, the scale factors and the optional user values.
    fn check_values(&self, what: &str) -> Result<(), String> {
        positive(what, self.speed, "the wind speed")?;
        positive(what, self.kzt, "Kzt")?;
        positive(what, self.ke, "Ke")?;
        positive(what, self.gust, "the gust factor")?;
        positive(what, self.kd, "Kd")?;
        positive(what, self.importance, "the importance factor")?;
        positive(what, self.damping, "the damping ratio")?;
        positive(what, self.damping_across, "the across-wind damping ratio")?;
        positive(what, self.damping_torsion, "the torsional damping ratio")?;
        for (v, name) in [
            (self.scale_along, "the along-wind scale factor"),
            (self.scale_across, "the across-wind scale factor"),
            (self.scale_torsion, "the torsional scale factor"),
        ] {
            if !(v.is_finite() && v >= 0.0) {
                return Err(format!("{what}: {name} must be 0 or more"));
            }
        }
        positive(what, self.ce, "Ce")?;
        for (v, name) in [
            (self.gd, "the gust factor GD"),
            (self.beta, "the mode shape exponent"),
            (self.height, "the building height"),
            (self.width, "the building width"),
            (self.depth, "the building depth"),
            (self.frequency_x, "the frequency along X"),
            (self.frequency_y, "the frequency along Y"),
        ] {
            if let Some(v) = v {
                positive(what, v, name)?;
            }
        }
        Ok(())
    }

    /// Checks the KDS-only options, torsion with high-rise and the simplified limits.
    fn check_kds_options(&self, what: &str) -> Result<(), String> {
        let kds_only = self.high_rise
            || self.across
            || self.torsion
            || self.simplified
            || self.gd.is_some()
            || self.beta.is_some()
            || self.height.is_some()
            || self.width.is_some()
            || self.depth.is_some()
            || self.frequency_x.is_some()
            || self.frequency_y.is_some();
        if kds_only && self.standard != WindStandard::Kds41 {
            return Err(format!(
                "{what}: high-rise, across-wind, torsional, simplified and user GD, beta, height and widths are for \
                 KDS 41 12 00 wind loads"
            ));
        }
        if self.torsion && !self.high_rise {
            return Err(format!(
                "{what}: the torsional wind load is for a high-rise building"
            ));
        }
        if self.simplified && (self.flexible || self.high_rise || self.across || self.gd.is_some())
        {
            return Err(format!(
                "{what}: the simplified procedure takes no flexible building, high-rise class, across-wind load or \
                 gust factor"
            ));
        }
        Ok(())
    }

    /// Checks the wind response: KDS general procedure, diaphragm exposure, modal case.
    fn check_response(&self, model: &Model, what: &str) -> Result<(), String> {
        if self.response {
            if self.standard != WindStandard::Kds41
                || self.simplified
                || self.exposure_from != ExposureFrom::Diaphragms
            {
                return Err(format!(
                    "{what}: the wind response is for KDS 41 12 00 wind loads by the general procedure with \
                    exposure from the diaphragms"
                ));
            }
            if model.modal.is_none() {
                return Err(format!("{what}: the wind response needs a modal case"));
            }
        }
        Ok(())
    }

    /// Checks the peak-acceleration damping ratios (whether or not the response is on).
    fn check_accel_damping(&self, what: &str) -> Result<(), String> {
        for (v, name) in [
            (
                self.damping_accel,
                "the damping ratio for the peak acceleration along the wind",
            ),
            (
                self.damping_accel_across,
                "the damping ratio for the peak acceleration across the wind",
            ),
            (
                self.damping_accel_torsion,
                "the damping ratio for the peak torsional acceleration",
            ),
        ] {
            positive(what, v, name)?;
        }
        Ok(())
    }

    /// Checks the modal case and standard the high-rise and flexible-building options need.
    fn check_modal_needs(&self, model: &Model, what: &str) -> Result<(), String> {
        if self.high_rise && (self.across || self.torsion) && model.modal.is_none() {
            return Err(format!(
                "{what}: a high-rise building's across-wind and torsional loads need a modal case"
            ));
        }
        if self.flexible && self.standard != WindStandard::Kds41 {
            return Err(format!(
                "{what}: a flexible building's gust factor is for KDS 41 12 00 wind loads"
            ));
        }
        if self.flexible && self.gd.is_none() && model.modal.is_none() {
            return Err(format!(
                "{what}: a flexible building's gust factor needs a modal case"
            ));
        }
        Ok(())
    }

    /// Checks the options each standard (KDS 41 12 00 or ASCE 7) leaves out.
    fn check_standard_options(&self, what: &str) -> Result<(), String> {
        if self.standard == WindStandard::Kds41 {
            let used = [
                (self.case != 1 || self.all_cases, "ASCE load cases"),
                (self.ke != 1.0, "Ke"),
                (
                    self.cp_windward.is_some() || self.cp_windward_second.is_some(),
                    "user pressure coefficients",
                ),
            ];
            if let Some((_, name)) = used.iter().find(|u| u.0) {
                return Err(format!("{what}: KDS 41 12 00 wind loads take no {name}"));
            }
            if self.exposure_from != ExposureFrom::Diaphragms {
                let used = [
                    (self.simplified, "the simplified procedure"),
                    (
                        self.flexible && self.gd.is_none(),
                        "a flexible building's gust factor (give the gust factor)",
                    ),
                    (
                        self.high_rise && (self.across || self.torsion),
                        "across-wind or torsional loads",
                    ),
                ];
                if let Some((_, name)) = used.iter().find(|u| u.0) {
                    return Err(format!(
                        "{what}: KDS 41 12 00 wind with exposure from areas or frames takes no {name}"
                    ));
                }
            }
        } else {
            if self.exposure == Exposure::A {
                return Err(format!("{what}: ASCE 7 has exposure B, C or D"));
            }
            if self.importance != 1.0 {
                return Err(format!(
                    "{what}: an importance factor is for KDS 41 12 00 wind loads"
                ));
            }
        }
        Ok(())
    }

    /// Checks the load case, angle, eccentricities, parapet and pressure coefficient pairs.
    fn check_case_and_pressures(&self, what: &str) -> Result<(), String> {
        if !(1..=4).contains(&self.case) {
            return Err(format!("{what}: the wind load case must be 1, 2, 3 or 4"));
        }
        if !(self.angle.is_finite() && self.e1.is_finite() && self.e2.is_finite()) {
            return Err(format!(
                "{what}: the angle and eccentricities must be numbers"
            ));
        }
        if !(self.parapet.is_finite() && self.parapet >= 0.0) {
            return Err(format!("{what}: the parapet height must be 0 or more"));
        }
        match (self.cp_windward, self.cp_leeward) {
            (None, None) => {}
            (Some(w), Some(l)) if w.is_finite() && l.is_finite() => {}
            _ => {
                return Err(format!(
                    "{what}: give both pressure coefficients (windward and leeward), or neither"
                ))
            }
        }
        match (self.cp_windward_second, self.cp_leeward_second) {
            (None, None) => {}
            (Some(w), Some(l)) if w.is_finite() && l.is_finite() && self.cp_windward.is_some() => {}
            _ => {
                return Err(format!(
                    "{what}: give both pressure coefficients of the second wind (windward and leeward) with \
                     the first pair, or neither"
                ))
            }
        }
        Ok(())
    }

    /// Checks exposure not from the diaphragms and the area pressure coefficients.
    fn check_object_exposure(&self, model: &Model, what: &str) -> Result<(), String> {
        let source = match self.exposure_from {
            ExposureFrom::Diaphragms => None,
            ExposureFrom::Areas => Some("areas"),
            ExposureFrom::Frames => Some("frames"),
            ExposureFrom::AreasAndFrames => Some("areas and frames"),
        };
        if let Some(source) = source {
            let used = [
                (self.case != 1, "a load case other than 1"),
                (self.all_cases, "all cases"),
                (self.parapet > 0.0, "a parapet"),
                (
                    self.cp_windward.is_some(),
                    "the pattern's own pressure coefficients",
                ),
                (!self.widths.is_empty(), "exposure widths"),
            ];
            if let Some((_, name)) = used.iter().find(|u| u.0) {
                return Err(format!(
                    "{what}: {name} cannot be used with exposure from {source}"
                ));
            }
            for c in &self.area_cp {
                match model.areas.iter().find(|a| a.id == c.area) {
                    None => {
                        return Err(format!(
                            "{what}: pressure coefficient on unknown area {}",
                            c.area
                        ))
                    }
                    Some(a) if a.opening => {
                        return Err(format!(
                            "{what}: pressure coefficient on opening {} (an opening takes no load)",
                            c.area
                        ))
                    }
                    Some(_) => {}
                }
                if !c.cp.is_finite() {
                    return Err(format!(
                        "{what}: the pressure coefficient of area {} must be a number",
                        c.area
                    ));
                }
            }
        }
        if !self.exposure_from.areas() && !self.area_cp.is_empty() {
            return Err(format!(
                "{what}: area pressure coefficients need \"exposure_from\": \"areas\""
            ));
        }
        Ok(())
    }

    /// Checks the exposure from frames and its solid / gross area ratio.
    fn check_frame_exposure(&self, what: &str) -> Result<(), String> {
        if self.exposure_from.frames() {
            if self.standard != WindStandard::Kds41 {
                return Err(format!(
                    "{what}: exposure from frames is for KDS 41 12 00 wind loads"
                ));
            }
            match self.solidity {
                Some(v) if v > 0.0 && v <= 0.7 => {}
                _ => {
                    return Err(format!(
                        "{what}: exposure from frames needs the solid / gross area ratio, more than 0 and at \
                        most 0.7 (Table 5.7-10)"
                    ))
                }
            }
        } else if self.solidity.is_some() {
            return Err(format!(
                "{what}: the solid / gross area ratio is for exposure from frames"
            ));
        }
        Ok(())
    }

    /// Checks the user's exposure widths: known story and diaphragm, sizes 0 or more.
    fn check_widths(&self, model: &Model, what: &str) -> Result<(), String> {
        for w in &self.widths {
            if !model.stories.iter().any(|s| s.id == w.story) {
                return Err(format!(
                    "{what}: exposure width at unknown story {}",
                    w.story
                ));
            }
            if !model.diaphragms.iter().any(|d| d.id == w.diaphragm) {
                return Err(format!(
                    "{what}: exposure width on unknown diaphragm {}",
                    w.diaphragm
                ));
            }
            if ![w.width, w.depth, w.x, w.y].iter().all(|v| v.is_finite())
                || w.width < 0.0
                || w.depth < 0.0
            {
                return Err(format!(
                    "{what}: exposure width at {} {}: width and depth must be 0 or more",
                    w.story, w.diaphragm
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_incompatible_option_names_the_selected_wind_exposure() {
        let model = serde_json::from_str(
            r#"{"materials": [], "sections": [], "nodes": [],
                "stories": [{"id": "Base", "z": 0}, {"id": "Roof", "z": 3}]}"#,
        )
        .unwrap();
        let base = WindCode {
            standard: WindStandard::Kds41,
            speed: 30.0,
            parapet: 1.0,
            ..WindCode::default()
        };
        assert_eq!(base.check(&model, "Wind"), Ok(()));
        for (exposure_from, source) in [
            (ExposureFrom::Areas, "areas"),
            (ExposureFrom::Frames, "frames"),
            (ExposureFrom::AreasAndFrames, "areas and frames"),
        ] {
            let wind = WindCode {
                exposure_from,
                solidity: exposure_from.frames().then_some(0.5),
                ..base.clone()
            };
            assert_eq!(
                wind.check(&model, "Wind"),
                Err(format!(
                    "Wind: a parapet cannot be used with exposure from {source}"
                ))
            );
        }
    }
}
