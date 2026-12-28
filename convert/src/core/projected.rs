//! Projected load factors shared by the ETABS and SAFE importers.
//!
//! A projected distributed load is given per unit length (or area) of the object's projection on the
//! plane perpendicular to the load's global axis (`0` = X, `1` = Y, `2` = Z). A point load is not
//! per length and is never scaled.

/// Factor multiplying a frame's distributed load intensity (`w`) when projected along global axis `k`
/// (`0` = X, `1` = Y, `2` = Z): ratio of projected length to true length `len`.
pub(crate) fn frame_factor(d: [f64; 3], len: f64, projected: Option<usize>) -> f64 {
    projected.map_or(1.0, |k| {
        if len > 0.0 {
            (1.0 - (d[k] / len).powi(2)).max(0.0).sqrt()
        } else {
            1.0
        }
    })
}

/// Factor multiplying an area's uniform load intensity (`q`) when projected along global axis `k`
/// (`0` = X, `1` = Y, `2` = Z): `|n[k]|`, where `normal` is the area's unit normal.
pub(crate) fn area_factor(normal: [f64; 3], projected: Option<usize>) -> f64 {
    projected.map_or(1.0, |k| normal[k].abs())
}
