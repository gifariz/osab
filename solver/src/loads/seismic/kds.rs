//! KDS seismic zone accelerations and site coefficients.

use super::asce::interpolate;

/// KDS 41 17 00:2022: the effective ground acceleration S of a seismic zone.
pub fn kds_zone_s(zone: &str) -> Option<f64> {
    match zone {
        "I" => Some(0.22),
        "II" => Some(0.14),
        _ => None,
    }
}

/// KDS 41 17 00:2022: the site coefficients Fa, Fv of a site class at S (the columns S 0.1, 0.2, 0.3,
/// linear between, the end values outside).
pub fn kds_site(site: &str, s: f64) -> Option<(f64, f64)> {
    let cols = [0.1, 0.2, 0.3];
    let (fa, fv): ([f64; 3], [f64; 3]) = match site {
        "S1" => ([1.12, 1.12, 1.12], [0.84, 0.84, 0.84]),
        "S2" => ([1.4, 1.4, 1.3], [1.5, 1.4, 1.3]),
        "S3" => ([1.7, 1.5, 1.3], [1.7, 1.6, 1.5]),
        "S4" => ([1.6, 1.4, 1.2], [2.2, 2.0, 1.8]),
        "S5" => ([1.8, 1.3, 1.3], [3.0, 2.7, 2.4]),
        _ => return None,
    };
    Some((interpolate(&cols, &fa, s), interpolate(&cols, &fv, s)))
}
