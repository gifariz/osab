//! ASCE wind exposure parameters and leeward pressure coefficients.

use super::{Exposure, WindStandard};

impl Exposure {
    /// α and zg (ft) of Table 26.11-1 of the edition.
    pub(super) fn alpha_zg(self, standard: WindStandard) -> (f64, f64) {
        match (standard, self) {
            // Never used: the check refuses terrain A for ASCE 7, and KDS has its own profile.
            (_, Exposure::A) | (WindStandard::Kds41, _) => (7.0, 1200.0),
            (WindStandard::Asce716, Exposure::B) => (7.0, 1200.0),
            (WindStandard::Asce716, Exposure::C) => (9.5, 900.0),
            (WindStandard::Asce716, Exposure::D) => (11.5, 700.0),
            (WindStandard::Asce722, Exposure::B) => (7.5, 3280.0),
            (WindStandard::Asce722, Exposure::C) => (9.8, 2460.0),
            (WindStandard::Asce722, Exposure::D) => (11.5, 1935.0),
        }
    }
}

/// Leeward Cp of Figure 27.3-1 by L/B (its size).
pub(super) fn leeward_cp(lb: f64) -> f64 {
    if lb <= 1.0 {
        0.5
    } else if lb <= 2.0 {
        0.5 - 0.2 * (lb - 1.0)
    } else if lb <= 4.0 {
        0.3 - 0.05 * (lb - 2.0)
    } else {
        0.2
    }
}
