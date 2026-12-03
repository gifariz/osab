//! ASCE seismic site coefficients and period limits.

/// Linear in a table row over its columns, the end values outside them.
pub(super) fn interpolate(cols: &[f64], vals: &[f64], v: f64) -> f64 {
    if v <= cols[0] {
        return vals[0];
    }
    for k in 1..cols.len() {
        if v <= cols[k] {
            let t = (v - cols[k - 1]) / (cols[k] - cols[k - 1]);
            return vals[k - 1] + t * (vals[k] - vals[k - 1]);
        }
    }
    vals[vals.len() - 1]
}

/// ASCE 7-16 Tables 11.4-1 (Fa by Ss) and 11.4-2 (Fv by S1). Site Class E where the table refers to
/// section 11.4.8 (site-specific analysis): 1.0.
pub fn asce716_site(site: &str, ss: f64, s1: f64) -> Option<(f64, f64)> {
    let ss_cols = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5];
    let s1_cols = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6];
    let (fa, fv): ([f64; 6], [f64; 6]) = match site {
        "A" => ([0.8; 6], [0.8; 6]),
        "B" => ([0.9; 6], [0.8; 6]),
        "C" => (
            [1.3, 1.3, 1.2, 1.2, 1.2, 1.2],
            [1.5, 1.5, 1.5, 1.5, 1.5, 1.4],
        ),
        "D" => (
            [1.6, 1.4, 1.2, 1.1, 1.0, 1.0],
            [2.4, 2.2, 2.0, 1.9, 1.8, 1.7],
        ),
        "E" => (
            [2.4, 1.7, 1.3, 1.0, 1.0, 1.0],
            [4.2, 1.0, 1.0, 1.0, 1.0, 1.0],
        ),
        _ => return None,
    };
    Some((
        interpolate(&ss_cols, &fa, ss),
        interpolate(&s1_cols, &fv, s1),
    ))
}

/// ASCE 7-16 Table 12.8-1: Cu by SD1 (linear between the rows).
pub fn asce716_cu(sd1: f64) -> f64 {
    interpolate(&[0.1, 0.15, 0.2, 0.3, 0.4], &[1.7, 1.6, 1.5, 1.4, 1.4], sd1)
}

/// ASCE 7-22 Table 12.8-1 (the same as 7-16's; also measured for KDS 41 17 00:2022): Cu by SD1.
pub fn cu(sd1: f64) -> f64 {
    asce716_cu(sd1)
}
