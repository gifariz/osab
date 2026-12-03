//! Automatic seismic loads by a building code (docs/phases/AUTO_LATERAL_STUDY.md): the equivalent lateral
//! force procedure turned into joint loads.
//!
//! ASCE 7-16 (section 12.8): SDS = 2/3 Fa Ss, SD1 = 2/3 Fv S1 (Fa, Fv from Tables 11.4-1 and 11.4-2, linear
//! between the columns, or given); Cs = SDS / (R / Ie), not more than SD1 / (T R / Ie) (T ≤ TL) or
//! SD1 TL / (T² R / Ie) (T > TL); for Site Class D with S1 ≥ 0.2 (section 11.4.8, exception 2) SDS / (R / Ie)
//! up to T = 1.5 Ts and 1.5 times the other two beyond (Ts = SD1 / SDS); never less than 0.044 SDS Ie
//! (and 0.01), nor 0.5 S1 / (R / Ie) where S1 ≥ 0.6. V = Cs W, W the weight of the story levels in range
//! (the mass source's masses at their heights times g); Fx = V wx hx^k / Σ wi hi^k, h from the bottom story,
//! k = 1 up to T = 0.5 s, 2 from 2.5 s, linear between. The bottom story gets no force.
//!
//! The period: given, approximate Ta = Ct hn^x (Ct for hn in feet, hn from the bottom story to the top
//! story), or from the modes: the period of the mode with the largest participation in the load
//! direction, at most Cu Ta (Cu from Table 12.8-1 by SD1, linear between).
//!
//! A story force goes to the joints at that story level by their mass in the load direction; a rigid
//! diaphragm's joints that only lend it their mass act at its master as part of the floor. A diaphragm's
//! eccentricity moment, ± ratio times its width at right angles to the load (the extent of its joints)
//! times its share of the force (+ moves the centre of mass towards +Y for an X load, +X for a Y load), acts
//! at a rigid diaphragm's master, and on a semi-rigid one at its joints by their share. Joints in no
//! diaphragm get no moment. An eccentricity overwrite of a story and diaphragm gives the distance itself
//! instead of ratio times width (the same sign rule; no effect on a pattern without eccentricity).
//!
//! ASCE 7-22 (docs/phases/AUTO_SEISMIC_722_STUDY.md) and KDS 41 17 00:2022
//! (docs/phases/AUTO_SEISMIC_KDS_STUDY.md): the same procedure from the design spectrum. Method 2 and KDS:
//! SDS and SD1 given (KDS: or 2/3 x 2.5 Fa S and 2/3 Fv S from the zone's S and the site class's Fa, Fv), Cs
//! as above without site class D's exception; Method 1: Cs = Sa(T) / (R / Ie) from a spectrum (linear in T,
//! its peak below the peak's period), the same minimums with the given SDS. The period's upper limit Cu Ta
//! with Cu by SD1 (Table 12.8-1); KDS's Ta with hn in metres.
//!
//! The files: this one holds ASCE 7-16's coefficients and the story range; `asce.rs` and `kds.rs` the
//! tables of each code; `spectrum_static.rs` Cs from a design spectrum (ASCE 7-22, KDS); `elf.rs` the
//! procedure shared by all of them, from the weights to the joint loads and the note line.

pub use crate::model::lateral::seismic::{
    EccOverride, PeriodKind, SeismicCode, SeismicDir, SeismicDirection, SeismicLoad, SpectrumCode,
    SpectrumSeismic,
};

mod asce;
mod elf;
mod kds;
mod spectrum_static;

pub use asce::{asce716_cu, asce716_site, cu};
pub use elf::{joint_loads, joint_loads_and_rows};
pub use kds::{kds_site, kds_zone_s};

use crate::model::{Id, Model};

/// What the code gives for one load: T, k, Cs, Fa, Fv, SDS, SD1.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coefficients {
    /// The building period T (s).
    pub t: f64,
    /// The exponent k of the vertical distribution.
    pub k: f64,
    /// The seismic response coefficient Cs.
    pub cs: f64,
    /// The site coefficient Fa.
    pub fa: f64,
    /// The site coefficient Fv.
    pub fv: f64,
    /// SDS (ASCE 7-16: 2/3 Fa Ss).
    pub sds: f64,
    /// SD1 (ASCE 7-16: 2/3 Fv S1).
    pub sd1: f64,
}

impl SeismicCode {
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

    /// Fa and Fv: given, or from the site class.
    pub fn site_coefficients(&self) -> Option<(f64, f64)> {
        match (self.fa, self.fv) {
            (Some(fa), Some(fv)) => Some((fa, fv)),
            _ => asce716_site(self.site.as_deref()?, self.ss, self.s1),
        }
    }

    /// ASCE 7-16's coefficients for the building period `t` (s).
    pub fn coefficients(&self, t: f64) -> Coefficients {
        let (fa, fv) = self.site_coefficients().unwrap_or((1.0, 1.0));
        let sds = 2.0 / 3.0 * fa * self.ss;
        let sd1 = 2.0 / 3.0 * fv * self.s1;
        let ri = self.r / self.ie;
        let plateau = sds / ri;
        let falling = |f: f64| {
            if t <= self.tl {
                f * sd1 / (t * ri)
            } else {
                f * sd1 * self.tl / (t * t * ri)
            }
        };
        let site_d = self.site.as_deref() == Some("D") && self.s1 >= 0.2 && self.fa.is_none();
        let mut cs = if site_d {
            let ts = if sds > 0.0 { sd1 / sds } else { 0.0 };
            if t <= 1.5 * ts {
                plateau
            } else {
                falling(1.5)
            }
        } else {
            plateau.min(falling(1.0))
        };
        cs = cs.max((0.044 * sds * self.ie).max(0.01));
        if self.s1 >= 0.6 {
            cs = cs.max(0.5 * self.s1 / ri);
        }
        let k = if t <= 0.5 {
            1.0
        } else if t >= 2.5 {
            2.0
        } else {
            1.0 + (t - 0.5) / 2.0
        };
        Coefficients {
            t,
            k,
            cs,
            fa,
            fv,
            sds,
            sd1,
        }
    }

    /// The approximate period Ta = Ct hn^x (hn in the model's length unit, converted to feet).
    pub fn approximate_period(&self, model: &Model, hn: f64) -> f64 {
        let feet = hn * model.units.metres() / 0.3048;
        self.ct * feet.powf(self.x)
    }

    /// The story levels the loads act on, bottom up, as (index into `model.stories`, height above the
    /// bottom story), and the bottom story's height. `None` when a named story is missing.
    pub fn range(&self, model: &Model) -> Option<(Vec<(usize, f64)>, f64)> {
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
        Some((
            (bottom + 1..=top)
                .map(|s| (s, model.stories[s].z - bottom_z))
                .collect(),
            bottom_z,
        ))
    }
}

/// Joint loads: (joint index, Fx Fy Fz Mx My Mz).
pub type JointLoads = Vec<(usize, [f64; 6])>;

/// Whether a seismic load of the model takes its period from the modes (`"period": "program"`): results
/// worked out later then need the run's modes to make those loads again.
pub fn needs_modes(model: &Model) -> bool {
    let code = |c: &SeismicCode| c.period == PeriodKind::Program;
    let spectrum = |s: &SpectrumSeismic| s.period == PeriodKind::Program;
    model.load_patterns.iter().any(|p| {
        p.seismic.as_ref().is_some_and(code) || p.seismic_spectrum.as_ref().is_some_and(spectrum)
    }) || model.load_sets().any(|c| {
        c.seismic_loads
            .iter()
            .any(|l| l.code.as_ref().is_some_and(code) || l.spectrum.as_ref().is_some_and(spectrum))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(site: &str, ss: f64, s1: f64) -> SeismicCode {
        SeismicCode {
            dir: SeismicDir::X,
            eccentricity: 0,
            directions: Vec::new(),
            ecc_ratio: 0.05,
            ecc_overrides: Vec::new(),
            period: PeriodKind::User,
            t: 1.0,
            ct: 0.0,
            x: 0.0,
            ss,
            s1,
            tl: 8.0,
            site: Some(site.into()),
            fa: None,
            fv: None,
            r: 8.0,
            omega: 3.0,
            cd: 5.5,
            ie: 1.0,
            top_story: None,
            bottom_story: None,
        }
    }

    /// The reference program's values read back from its ASCE 7-16 table (study probe a).
    #[test]
    fn site_coefficients_and_cs_match_the_reference() {
        let cases = [
            ("C", 0.25, 0.1, 1.3, 1.5),
            ("D", 0.5, 0.2, 1.4, 2.2),
            ("D", 0.75, 0.3, 1.2, 2.0),
            ("E", 1.25, 0.5, 1.0, 1.0),
            ("C", 1.5, 0.6, 1.2, 1.4),
            ("E", 0.3, 0.08, 2.26, 4.2),
            ("A", 1.0, 0.4, 0.8, 0.8),
            ("B", 0.6, 0.25, 0.9, 0.8),
            ("D", 1.0, 0.4, 1.1, 1.9),
            ("B", 2.29, 0.869, 0.9, 0.8),
        ];
        for (site, ss, s1, fa, fv) in cases {
            let (a, v) = asce716_site(site, ss, s1).unwrap();
            assert!(
                (a - fa).abs() < 1e-12 && (v - fv).abs() < 1e-12,
                "{site} {ss} {s1}: {a} {v}"
            );
        }
        // Cs (T, then the expected value): the site D exception, the long-period branch with its minimum,
        // S1 >= 0.6, 0.044 SDS Ie.
        let c = code("D", 1.0, 0.4);
        assert!((c.coefficients(1.0).cs - 0.091667).abs() < 1e-6);
        assert!((c.coefficients(0.3).cs - 0.091667).abs() < 1e-6);
        let mut l = code("D", 1.0, 0.4);
        l.tl = 2.0;
        assert!((l.coefficients(3.0).cs - 0.032267).abs() < 1e-6);
        let mut n = code("D", 1.0, 0.4);
        n.r = 3.0;
        assert!((n.coefficients(4.0).cs - 0.063333).abs() < 1e-6);
        assert!((code("C", 2.0, 0.75).coefficients(4.0).cs - 0.0704).abs() < 1e-6);
        assert!((code("B", 2.29, 0.869).coefficients(1.0).cs - 0.060456).abs() < 1e-6);
        let mut y = code("D", 1.0, 0.4);
        y.ie = 1.25;
        assert!((y.coefficients(0.7).cs - 0.114583).abs() < 1e-6);
        assert!((code("E", 1.25, 0.5).coefficients(0.5).cs - 0.083333).abs() < 1e-6);
        assert!((code("C", 0.25, 0.1).coefficients(0.5).cs - 0.025).abs() < 1e-6);
        assert!((code("D", 1.0, 0.4).coefficients(1.0).k - 1.25).abs() < 1e-12);
    }

    /// Settings from JSON: `base`'s fields with `extra`'s in their place.
    fn spectrum(json: &str) -> SpectrumSeismic {
        serde_json::from_str(json).unwrap()
    }

    fn spectrum_with(base: &str, extra: &str) -> SpectrumSeismic {
        let mut v: serde_json::Value = serde_json::from_str(base).unwrap();
        let e: serde_json::Value = serde_json::from_str(extra).unwrap();
        for (k, x) in e.as_object().unwrap() {
            v[k] = x.clone();
        }
        serde_json::from_value(v).unwrap()
    }

    /// ASCE 7-22 Method 2 and Method 1 against the Cs the reference program read back (study probe a22).
    #[test]
    fn asce722_cs_matches_the_reference() {
        let m2 = |extra: &str| {
            spectrum_with(
                r#"{"sds": 1.0, "sd1": 0.6, "s1": 0.5, "tl": 8, "r": 8, "ie": 1}"#,
                extra,
            )
        };
        let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert!(close(m2("{}").cs(1.0).unwrap(), 0.075));
        assert!(close(m2("{}").cs(0.3).unwrap(), 0.125));
        assert!(close(m2(r#"{"tl": 2}"#).cs(3.0).unwrap(), 0.044));
        let m = spectrum(r#"{"sds": 1.5, "sd1": 0.9, "s1": 0.75, "tl": 8, "r": 8, "ie": 1}"#);
        assert!(close(m.cs(4.0).unwrap(), 0.066));
        assert!(close(m2(r#"{"r": 3}"#).cs(4.0).unwrap(), 0.05));
        assert!(close(m2(r#"{"ie": 1.25}"#).cs(0.7).unwrap(), 0.133929));
        // Site class D: no exception (7-16's would give 0.09375).
        let d = spectrum(r#"{"sds": 0.8, "sd1": 0.5, "tl": 8, "r": 8, "ie": 1}"#);
        assert!(close(d.cs(1.0).unwrap(), 0.0625));
        // Method 1: RSA peaks at 1.0 at 0.4 s; the row's SDS 1.93 gives the minimum 0.08492.
        let rsa =
            r#"[[0, 0.4], [0.1, 0.9], [0.4, 1.0], [0.8, 0.8], [1.5, 0.5], [3, 0.2], [6, 0.08]]"#;
        let m1 = |s1: f64| {
            spectrum(&format!(
                r#"{{"method": 1, "sds": 1.93, "s1": {s1}, "spectrum": {rsa}, "r": 8, "ie": 1}}"#
            ))
        };
        assert!(close(m1(0.5).cs(0.2).unwrap(), 0.125));
        assert!(close(m1(0.5).cs(1.0).unwrap(), 0.089286));
        assert!(close(m1(0.5).cs(2.0).unwrap(), 0.08492));
        assert!(close(m1(0.7).cs(5.0).unwrap(), 0.08492));
        let rsb = spectrum(
            r#"{"method": 1, "sds": 1.93, "spectrum": [[0, 0.3], [0.5, 0.6], [1, 0.75], [2, 0.4], [4, 0.15]], "r": 8, "ie": 1}"#,
        );
        assert!(close(rsb.cs(0.3).unwrap(), 0.09375));
        assert!(close(rsb.cs(1.5).unwrap(), 0.08492));
        // Past the last point: refused.
        assert!(m1(0.5).cs(7.0).is_err());
    }

    /// KDS 41 17 00:2022: Fa, Fv and SDS, SD1 of every site class in zones I and II, and Cs, against the
    /// reference program's read-back values (study probe k22); Ta with hn in metres.
    #[test]
    fn kds_site_and_cs_match_the_reference() {
        let cases = [
            ("I", "S1", 1.12, 0.84),
            ("I", "S2", 1.38, 1.38),
            ("I", "S3", 1.46, 1.58),
            ("I", "S4", 1.36, 1.96),
            ("I", "S5", 1.3, 2.64),
            ("II", "S1", 1.12, 0.84),
            ("II", "S2", 1.4, 1.46),
            ("II", "S3", 1.62, 1.66),
            ("II", "S4", 1.52, 2.12),
            ("II", "S5", 1.6, 2.88),
        ];
        for (zone, site, fa, fv) in cases {
            let (a, v) = kds_site(site, kds_zone_s(zone).unwrap()).unwrap();
            assert!(
                (a - fa).abs() < 1e-12 && (v - fv).abs() < 1e-12,
                "{zone} {site}: {a} {v}"
            );
        }
        let k = |extra: &str| {
            let mut s = spectrum_with(
                r#"{"zone": "I", "site": "S2", "tl": 8, "r": 8, "ie": 1}"#,
                extra,
            );
            s.code = SpectrumCode::Kds;
            s
        };
        let (sds, sd1) = k("{}").sds_sd1().unwrap();
        assert!((sds - 0.506).abs() < 1e-12 && (sd1 - 0.2024).abs() < 1e-12);
        // A deep stiff site (the program's S-Wave): Fv times 0.8 (probe k22: S2 zone I SD1 0.16192; S4 zone II 0.158293).
        let (_, sd1) = k(r#"{"deep_stiff_site": true}"#).sds_sd1().unwrap();
        assert!((sd1 - 0.16192).abs() < 1e-12, "{sd1}");
        let (_, sd1) = k(r#"{"zone": "II", "site": "S4", "deep_stiff_site": true}"#)
            .sds_sd1()
            .unwrap();
        assert!((sd1 - 0.158293).abs() < 1e-6, "{sd1}");
        // Zone User with its S (the program's window, S 0.3 on S2 with the deep stiff site: SDS 0.65, SD1 0.208).
        let (sds, sd1) = k(r#"{"zone": "User", "s": 0.3, "deep_stiff_site": true}"#)
            .sds_sd1()
            .unwrap();
        assert!(
            (sds - 0.65).abs() < 1e-12 && (sd1 - 0.208).abs() < 1e-12,
            "{sds} {sd1}"
        );
        assert!(k(r#"{"zone": "User"}"#).sds_sd1().is_none());
        let close = |a: f64, b: f64| (a - b).abs() < 1e-6;
        assert!(close(k("{}").cs(1.0).unwrap(), 0.0253));
        assert!(close(k("{}").cs(0.2).unwrap(), 0.06325));
        assert!(close(k("{}").cs(6.0).unwrap(), 0.022264));
        assert!(close(k(r#"{"ie": 1.5}"#).cs(0.7).unwrap(), 0.054214));
        let model: Model = serde_json::from_str(
            r#"{"units": {"force": "kN", "length": "m"}, "materials": [], "sections": [], "nodes": [], "frames": [], "supports": []}"#,
        )
        .unwrap();
        let ta = k(r#"{"ct": 0.0466, "x": 0.9}"#).approximate_period(&model, 12.5);
        assert!((ta - 0.45249).abs() < 1e-5, "{ta}");
    }

    /// The period's upper limit Cu Ta, Cu linear between the rows of Table 12.8-1 (study probe cu: the period
    /// used over Ta at SD1 0.125 and 0.25, and at KDS's SD1 0.2024).
    #[test]
    fn cu_is_linear_between_the_table_rows() {
        assert!((cu(0.125) - 1.65).abs() < 1e-12);
        assert!((cu(0.25) - 1.45).abs() < 1e-12);
        assert!((cu(0.2024) - 1.4976).abs() < 1e-12);
        assert!((cu(0.05) - 1.7).abs() < 1e-12 && (cu(0.5) - 1.4).abs() < 1e-12);
    }
}
