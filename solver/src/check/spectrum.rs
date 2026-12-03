use crate::model::spectrum::{Accel, DirectionalCombination, SpectrumCase, SpectrumFunction};
use crate::model::Id;
use crate::Error;

const ASCE722_SITES: [&str; 8] = ["A", "B", "BC", "C", "CD", "D", "DE", "E"];

/// A number above 0 (not NaN).
fn positive(v: f64) -> bool {
    v.is_finite() && v > 0.0
}

/// Checks the spectrum functions and cases; `taken` tells whether a name is already a load case,
/// combination or the modal case.
pub fn validate(
    functions: &[SpectrumFunction],
    cases: &[SpectrumCase],
    has_modal: bool,
    taken: &dyn Fn(&Id) -> bool,
) -> Result<(), Error> {
    let bad = |msg: String| Err(Error::Invalid(msg));
    for (k, f) in functions.iter().enumerate() {
        if functions[..k].iter().any(|g| g.id == f.id) {
            return bad(format!(
                "spectrum function {}: the name is used twice",
                f.id
            ));
        }
        if !(f.damping >= 0.0 && f.damping < 1.0) {
            return bad(format!(
                "spectrum function {}: damping must be at least 0 and below 1",
                f.id
            ));
        }
        let kinds = [
            !f.points.is_empty(),
            f.asce7_16.is_some(),
            f.asce7_22.is_some(),
            f.kds41_17_00.is_some(),
        ];
        if kinds.iter().filter(|k| **k).count() > 1 {
            return bad(format!(
                "spectrum function {}: give one of points, asce7_16, asce7_22 and kds41_17_00",
                f.id
            ));
        }
        if let Some(a) = &f.asce7_16 {
            if !(a.ss > 0.0 && a.s1 > 0.0 && a.tl > 0.0) {
                return bad(format!(
                    "spectrum function {}: ss, s1 and tl must be numbers above 0",
                    f.id
                ));
            }
            match a.coefficients() {
                (Some(fa), Some(fv)) if fa > 0.0 && fv > 0.0 => {}
                (Some(_), Some(_)) => {
                    return bad(format!(
                        "spectrum function {}: fa and fv must be above 0",
                        f.id
                    ))
                }
                _ => {
                    return bad(format!(
                        "spectrum function {}: site class {:?} needs fa and fv here (a site study), give them",
                        f.id, a.site_class
                    ))
                }
            }
            continue;
        }
        if let Some(a) = &f.asce7_22 {
            let pos = |v: Option<f64>| v.is_some_and(positive);
            let design = pos(a.sds) && pos(a.sd1) && a.sms.is_none() && a.sm1.is_none();
            let mce = pos(a.sms) && pos(a.sm1) && a.sds.is_none() && a.sd1.is_none();
            if !(design || mce) {
                return bad(format!(
                    "spectrum function {}: give sds and sd1 (the design spectrum) or sms and sm1 (the MCER spectrum), numbers above 0",
                    f.id
                ));
            }
            if !positive(a.tl) {
                return bad(format!("spectrum function {}: tl must be above 0", f.id));
            }
            if let Some(s) = &a.site_class {
                if !ASCE722_SITES.contains(&s.as_str()) {
                    return bad(format!(
                        "spectrum function {}: site class {s}: give A, B, BC, C, CD, D, DE or E",
                        f.id
                    ));
                }
            }
            continue;
        }
        if let Some(k) = &f.kds41_17_00 {
            let given = k.sds.is_some() || k.sd1.is_some();
            let site = k.zone.is_some() || k.s.is_some() || k.site.is_some() || k.deep_stiff_site;
            if given && site {
                return bad(format!(
                    "spectrum function {}: give sds and sd1, or the zone (or s) and site class, not both",
                    f.id
                ));
            }
            if given {
                if !(k.sds.is_some_and(positive) && k.sd1.is_some_and(positive)) {
                    return bad(format!(
                        "spectrum function {}: sds and sd1 must both be numbers above 0",
                        f.id
                    ));
                }
            } else {
                if k.zone.is_some() && k.s.is_some() {
                    return bad(format!(
                        "spectrum function {}: give the zone or s, not both",
                        f.id
                    ));
                }
                if k.zone
                    .as_deref()
                    .is_some_and(|z| crate::seismic::kds_zone_s(z).is_none())
                {
                    return bad(format!(
                        "spectrum function {}: the zone must be I or II",
                        f.id
                    ));
                }
                if k.s.is_some_and(|s| !positive(s)) {
                    return bad(format!("spectrum function {}: s must be above 0", f.id));
                }
                if k.ground().is_none() {
                    return bad(format!(
                        "spectrum function {}: give the zone (I or II) or s, and a site class",
                        f.id
                    ));
                }
                if k.coefficients().is_none() {
                    return bad(format!(
                        "spectrum function {}: the site class must be S1 to S5",
                        f.id
                    ));
                }
            }
            if !positive(k.tl) {
                return bad(format!("spectrum function {}: tl must be above 0", f.id));
            }
            continue;
        }
        if f.points.is_empty() {
            return bad(format!("spectrum function {}: no points", f.id));
        }
        if f.points.iter().flatten().any(|v| !v.is_finite()) || f.points.iter().any(|p| p[0] < 0.0)
        {
            return bad(format!(
                "spectrum function {}: periods must be numbers of 0 or more and values numbers",
                f.id
            ));
        }
        if f.points.windows(2).any(|w| w[1][0] <= w[0][0]) {
            return bad(format!(
                "spectrum function {}: periods must increase from point to point",
                f.id
            ));
        }
    }
    for (k, c) in cases.iter().enumerate() {
        if cases[..k].iter().any(|d| d.id == c.id) || taken(&c.id) {
            return bad(format!(
                "spectrum case {}: the name is already a load case, combination, modal or spectrum case",
                c.id
            ));
        }
        if !has_modal {
            return bad(format!(
                "spectrum case {}: the model needs a modal case",
                c.id
            ));
        }
        if c.loads.is_empty() {
            return bad(format!("spectrum case {}: no accelerations in it", c.id));
        }
        for l in &c.loads {
            if !functions.iter().any(|f| f.id == l.function) {
                return bad(format!(
                    "spectrum case {}: unknown spectrum function {}",
                    c.id, l.function
                ));
            }
            if !l.scale.is_finite() || !l.angle.is_finite() {
                return bad(format!(
                    "spectrum case {}: scale factors and angles must be numbers",
                    c.id
                ));
            }
        }
        if !(c.damping >= 0.0 && c.damping < 1.0) {
            return bad(format!(
                "spectrum case {}: damping must be at least 0 and below 1",
                c.id
            ));
        }
        if !(c.abs_factor.is_finite() && c.abs_factor >= 0.0) || !(c.eccentricity >= 0.0) {
            return bad(format!(
                "spectrum case {}: abs_factor and eccentricity must be numbers of 0 or more",
                c.id
            ));
        }
        if c.directional_combination == DirectionalCombination::Cqc3 {
            let of = |d: Accel| c.loads.iter().filter(|l| l.dir == d).collect::<Vec<_>>();
            let (x, y, z) = (of(Accel::X), of(Accel::Y), of(Accel::Z));
            if x.len() != 1 || y.len() != 1 || z.len() > 1 || x[0].angle != y[0].angle {
                return bad(format!(
                    "spectrum case {}: CQC3 needs one X and one Y acceleration at the same angle (and at most one Z)",
                    c.id
                ));
            }
        }
    }
    Ok(())
}
