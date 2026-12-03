use crate::model::lateral::seismic::{
    EccOverride, PeriodKind, SeismicCode, SpectrumCode, SpectrumSeismic,
};
use crate::model::Model;

/// Checks a pattern's eccentricity overwrites: lengths of 0 or more, one per story and diaphragm, each naming a
/// story and a diaphragm of the model.
fn check_overrides(list: &[EccOverride], model: &Model, what: &str) -> Result<(), String> {
    for (k, o) in list.iter().enumerate() {
        if !model.stories.iter().any(|s| s.id == o.story) {
            return Err(format!(
                "{what}: the eccentricity overwrite names story {}, which the model does not have",
                o.story
            ));
        }
        let known = model.diaphragms.iter().any(|d| d.id == o.diaphragm)
            || model
                .areas
                .iter()
                .any(|a| a.diaphragm.as_ref() == Some(&o.diaphragm))
            || model
                .nodes
                .iter()
                .any(|n| n.diaphragm.as_ref() == Some(&o.diaphragm));
        if !known {
            return Err(format!(
                "{what}: the eccentricity overwrite names diaphragm {}, which the model does not have",
                o.diaphragm
            ));
        }
        if !(o.distance.is_finite() && o.distance >= 0.0) {
            return Err(format!(
                "{what}: the eccentricity overwrite of {} at {} must be a length of 0 or more",
                o.diaphragm, o.story
            ));
        }
        if list[..k]
            .iter()
            .any(|p| p.story == o.story && p.diaphragm == o.diaphragm)
        {
            return Err(format!(
                "{what}: two eccentricity overwrites of {} at {}",
                o.diaphragm, o.story
            ));
        }
    }
    Ok(())
}

impl SeismicCode {
    /// Checks the settings; `what` names the pattern.
    pub fn check(&self, model: &Model, what: &str) -> Result<(), String> {
        let positive = |v: f64, name: &str| -> Result<(), String> {
            if v.is_finite() && v > 0.0 {
                Ok(())
            } else {
                Err(format!("{what}: {name} must be more than 0"))
            }
        };
        positive(self.r, "R")?;
        positive(self.ie, "Ie")?;
        positive(self.tl, "TL")?;
        if !(self.ss.is_finite() && self.ss >= 0.0 && self.s1.is_finite() && self.s1 >= 0.0) {
            return Err(format!("{what}: Ss and S1 must be 0 or more"));
        }
        if self.site_coefficients().is_none() {
            return Err(format!(
                "{what}: give a site class A to E, or both Fa and Fv"
            ));
        }
        if !(self.ecc_ratio.is_finite() && self.ecc_ratio >= 0.0)
            || self.eccentricity.abs() > 1
            || self.directions.iter().any(|d| d.eccentricity.abs() > 1)
        {
            return Err(format!(
                "{what}: eccentricity must be -1, 0 or 1 and its ratio 0 or more"
            ));
        }
        check_overrides(&self.ecc_overrides, model, what)?;
        match self.period {
            PeriodKind::User => positive(self.t, "the period t")?,
            PeriodKind::Approximate | PeriodKind::Program => {
                positive(self.ct, "Ct")?;
                positive(self.x, "x")?;
            }
        }
        match self.range(model) {
            Some((levels, _)) if !levels.is_empty() => Ok(()),
            Some(_) => Err(format!("{what}: no story between the bottom and the top story")),
            None => Err(format!(
                "{what}: automatic seismic loads need stories (and the top and bottom stories named there)"
            )),
        }
    }
}

impl SpectrumSeismic {
    /// Checks the settings; `what` names the pattern.
    pub fn check(&self, model: &Model, what: &str) -> Result<(), String> {
        let positive = |v: f64, name: &str| -> Result<(), String> {
            if v.is_finite() && v > 0.0 {
                Ok(())
            } else {
                Err(format!("{what}: {name} must be more than 0"))
            }
        };
        positive(self.r, "R")?;
        positive(self.ie, "Ie")?;
        if !(self.ecc_ratio.is_finite() && self.ecc_ratio >= 0.0)
            || self.eccentricity.abs() > 1
            || self.directions.iter().any(|d| d.eccentricity.abs() > 1)
        {
            return Err(format!(
                "{what}: eccentricity must be -1, 0 or 1 and its ratio 0 or more"
            ));
        }
        check_overrides(&self.ecc_overrides, model, what)?;
        match self.period {
            PeriodKind::User => positive(self.t, "the period t")?,
            PeriodKind::Approximate | PeriodKind::Program => {
                positive(self.ct, "Ct")?;
                positive(self.x, "x")?;
            }
        }
        let kds = self.code == SpectrumCode::Kds;
        match (kds, self.method) {
            (false, 1) => {
                // Method 1: the spectrum, and SDS for the minimum (the code's: 90 % of the spectrum's peak
                // between 0.2 and 5 s).
                positive(self.sds.unwrap_or(0.0), "SDS (needed for the minimum Cs)")?;
                if self.spectrum.len() < 2
                    || self.spectrum.iter().any(|p| {
                        !(p[0].is_finite() && p[1].is_finite() && p[0] >= 0.0 && p[1] >= 0.0)
                    })
                    || self.spectrum.windows(2).any(|w| w[1][0] <= w[0][0])
                {
                    return Err(format!(
                        "{what}: the spectrum needs two or more points (T, Sa) with T increasing"
                    ));
                }
                // A spectrum may rise again after its peak: Sa is the highest point's value up to its period and
                // the spectrum's own beyond (probe al); the period from the modes without SD1 takes Cu 1.4.
            }
            (false, 2) => {
                positive(self.sds.unwrap_or(0.0), "SDS")?;
                positive(self.sd1.unwrap_or(0.0), "SD1")?;
                positive(self.tl.unwrap_or(0.0), "TL")?;
            }
            (false, _) => return Err(format!("{what}: the method must be 1 or 2")),
            (true, _) => {
                if self.method != 2 || !self.spectrum.is_empty() {
                    return Err(format!(
                        "{what}: KDS loads take SDS and SD1 or a zone and site class, no spectrum"
                    ));
                }
                match (self.sds, self.sd1, &self.zone, &self.site) {
                    (Some(a), Some(b), None, None) if !self.deep_stiff_site => {
                        positive(a, "SDS")?;
                        positive(b, "SD1")?;
                    }
                    (Some(_), Some(_), None, None) => {
                        return Err(format!(
                            "{what}: a deep stiff site goes with a zone and site class (with SDS and SD1 given, give them for it)"
                        ))
                    }
                    (None, None, Some(_), Some(_)) => {
                        if self.sds_sd1().is_none() {
                            return Err(format!(
                                "{what}: the zone must be I, II or User (with S more than 0) and the site class S1 to S5"
                            ));
                        }
                    }
                    _ => {
                        return Err(format!(
                            "{what}: give SDS and SD1, or a zone and a site class"
                        ))
                    }
                }
                positive(self.tl.unwrap_or(0.0), "TL")?;
            }
        }
        if !(self.s1.is_finite() && self.s1 >= 0.0) {
            return Err(format!("{what}: S1 must be 0 or more"));
        }
        match self.range(model) {
            Some(levels) if !levels.is_empty() => Ok(()),
            Some(_) => Err(format!("{what}: no story between the bottom and the top story")),
            None => Err(format!(
                "{what}: automatic seismic loads need stories (and the top and bottom stories named there)"
            )),
        }
    }
}
