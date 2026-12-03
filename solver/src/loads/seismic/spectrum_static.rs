//! Static seismic loads from design spectra for ASCE 7-22 and KDS.

use super::asce::cu;
use super::elf::{k_of, step_name, Elf};
use super::kds::{kds_site, kds_zone_s};
use super::{JointLoads, PeriodKind, SeismicDirection, SeismicLoad, SpectrumCode, SpectrumSeismic};
use crate::model::{Id, Model};

#[cfg(doc)]
use super::SeismicCode;

impl SpectrumSeismic {
    /// The number of steps: one per direction.
    pub fn steps(&self) -> usize {
        self.directions.len().max(1)
    }

    /// Step `k`'s direction and eccentricity (a step past the last: the last).
    pub fn direction(&self, k: usize) -> SeismicDirection {
        match self.directions.get(k.min(self.steps() - 1)) {
            Some(d) => *d,
            None => SeismicDirection {
                dir: self.dir,
                eccentricity: self.eccentricity,
            },
        }
    }

    /// The code's name in the note line.
    pub(crate) fn name(&self) -> &'static str {
        match self.code {
            SpectrumCode::Asce722 => "ASCE 7-22",
            SpectrumCode::Kds => "KDS 41 17 00",
        }
    }

    /// SDS and SD1: given, or (KDS) 2/3 × 2.5 Fa S and 2/3 Fv S from the zone and site class.
    pub fn sds_sd1(&self) -> Option<(f64, f64)> {
        match (self.sds, self.sd1) {
            (Some(a), Some(b)) => Some((a, b)),
            _ if self.code == SpectrumCode::Kds => {
                let s = match self.zone.as_deref()? {
                    "User" => self.s.filter(|s| *s > 0.0)?,
                    z => kds_zone_s(z)?,
                };
                let (fa, fv) = kds_site(self.site.as_deref()?, s)?;
                let fv = if self.deep_stiff_site { 0.8 * fv } else { fv };
                Some((2.0 / 3.0 * 2.5 * fa * s, 2.0 / 3.0 * fv * s))
            }
            _ => None,
        }
    }

    /// Method 1: Sa at T (linear between the points, the peak below its period); an error past the last
    /// point.
    fn sa(&self, t: f64) -> Result<f64, String> {
        let points = &self.spectrum;
        // The first point with the largest Sa.
        let (peak_index, peak) =
            points
                .iter()
                .enumerate()
                .fold((0, f64::NEG_INFINITY), |(i, m), (k, p)| {
                    if p[1] > m {
                        (k, p[1])
                    } else {
                        (i, m)
                    }
                });
        if t <= points[peak_index][0] {
            return Ok(peak);
        }
        let last = points[points.len() - 1][0];
        if t > last {
            return Err(format!(
                "the period {t:.4} s is beyond the spectrum's last point ({last} s)"
            ));
        }
        let k = (1..points.len())
            .find(|&k| t <= points[k][0])
            .unwrap_or(points.len() - 1);
        let (a, b) = (points[k - 1], points[k]);
        Ok(a[1] + (b[1] - a[1]) * (t - a[0]) / (b[0] - a[0]))
    }

    /// Cs at the period T (s): Method 1 from the spectrum, otherwise from SDS and SD1; then its lower
    /// limits.
    pub fn cs(&self, t: f64) -> Result<f64, String> {
        let ri = self.r / self.ie;
        let sds = self.sds_sd1().map(|p| p.0).or(self.sds).unwrap_or(0.0);
        let mut cs = if self.method == 1 {
            self.sa(t)? / ri
        } else {
            let (sds, sd1) = self.sds_sd1().ok_or("no SDS and SD1")?;
            let tl = self.tl.unwrap_or(f64::INFINITY);
            let falling = if t <= tl {
                sd1 / (t * ri)
            } else {
                sd1 * tl / (t * t * ri)
            };
            (sds / ri).min(falling)
        };
        cs = cs.max((0.044 * sds * self.ie).max(0.01));
        if self.code == SpectrumCode::Asce722 && self.s1 >= 0.6 {
            cs = cs.max(0.5 * self.s1 / ri);
        }
        Ok(cs)
    }

    /// The approximate period Ta = Ct hn^x (ASCE 7-22: hn in feet; KDS: in metres).
    pub fn approximate_period(&self, model: &Model, hn: f64) -> f64 {
        let unit = match self.code {
            SpectrumCode::Asce722 => 0.3048,
            SpectrumCode::Kds => 1.0,
        };
        self.ct * (hn * model.units.metres() / unit).powf(self.x)
    }

    /// The story range as [`SeismicCode::range`].
    pub(crate) fn range(&self, model: &Model) -> Option<Vec<(usize, f64)>> {
        // A named story's index, or `fallback` when none is named.
        let find = |id: &Option<Id>, fallback: usize| -> Option<usize> {
            match id {
                Some(name) => model.stories.iter().position(|story| &story.id == name),
                None => Some(fallback),
            }
        };
        let n = model.stories.len();
        if n < 2 {
            return None;
        }
        let top = find(&self.top_story, n - 1)?;
        let bottom = find(&self.bottom_story, 0)?;
        let bottom_z = model.stories[bottom].z;
        Some(
            (bottom + 1..=top)
                .map(|s| (s, model.stories[s].z - bottom_z))
                .collect(),
        )
    }
}

/// The joint loads of one seismic load from a design spectrum, a line for the notes, and the loads
/// per story and diaphragm (as [`super::joint_loads_and_rows`]).
pub(super) fn spectrum_joint_loads(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    masses: &[[f64; 6]],
    periods: &[(f64, [f64; 6])],
    load: &SeismicLoad,
    sp: &SpectrumSeismic,
) -> Result<(JointLoads, String, Vec<crate::results::LateralLoad>), crate::Error> {
    let what = format!("load pattern {}", load.pattern);
    let bad = |m: String| crate::Error::Invalid(m);
    let step = sp.direction(load.step);
    let levels = sp
        .range(model)
        .ok_or_else(|| bad(format!("{what}: its stories are missing")))?;
    let elf = Elf::new(model, masses, levels, step.dir, &what)?;
    let hn = elf.hn();
    let t = match sp.period {
        PeriodKind::User => sp.t,
        PeriodKind::Approximate => sp.approximate_period(model, hn),
        PeriodKind::Program => {
            let ta = sp.approximate_period(model, hn);
            let modal = elf.modal_period(periods, &what)?;
            // Method 1 without SD1: Cu 1.4, as the reference results (the code: Cu by SD1).
            let cu_factor = sp.sds_sd1().map(|p| p.1).or(sp.sd1).map_or(1.4, cu);
            modal.min(cu_factor * ta)
        }
    };
    let cs = sp.cs(t).map_err(|e| bad(format!("{what}: {e}")))?;
    let k = k_of(t);
    let v = cs * elf.total * load.scale;
    let (out, rows) = elf.joint_loads(
        groups,
        masses,
        v,
        k,
        step,
        sp.ecc_ratio,
        &sp.ecc_overrides,
        &load.pattern,
    );
    let (sds, sd1) = sp
        .sds_sd1()
        .unwrap_or((sp.sds.unwrap_or(0.0), sp.sd1.unwrap_or(0.0)));
    let line = format!(
        "Seismic loads of {} ({}, {}): T {:.4} s, k {:.4}, SDS {:.4}, SD1 {:.4}, Cs {:.6}, W {:.4}, V {:.4}",
        load.pattern,
        sp.name(),
        step_name(step),
        t,
        k,
        sds,
        sd1,
        cs,
        elf.total,
        cs * elf.total
    );
    Ok((out, line, rows))
}
