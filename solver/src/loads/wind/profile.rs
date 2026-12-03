//! Velocity pressure profiles and integration over story spans.

use super::{WindCode, WindStandard, PSF};
use crate::model::Model;

/// The velocity pressure profile: q(z) = c max(z, z15)^p, z in the model's length unit above the bottom
/// story, q in the model's force per length².
pub(super) struct Profile {
    c: f64,
    p: f64,
    z15: f64,
}

impl Profile {
    /// q times Kd (7-16: Kd is in qz; 7-22: in the pressures, the same product).
    pub(super) fn new(code: &WindCode, model: &Model) -> Profile {
        let (alpha, zg) = code.exposure.alpha_zg(code.standard);
        let kz = match code.standard {
            // KDS wind never takes this profile (its own in kds_story_forces and kds_area_pressures).
            WindStandard::Asce716 | WindStandard::Kds41 => 2.01,
            WindStandard::Asce722 => 2.41,
        };
        let p = 2.0 / alpha;
        let foot = 0.3048 / model.units.metres(); // model length units per foot
        let pressure = PSF * model.units.metres().powi(2) / model.units.newtons();
        // q Kd = 0.00256 Kzt Kd Ke V² kz (zft / zg)^p psf, zft = z / foot.
        let c = 0.00256 * code.kzt * code.kd * code.ke * code.speed.powi(2) * kz * pressure
            / (zg * foot).powf(p);
        Profile {
            c,
            p,
            z15: 15.0 * foot,
        }
    }

    pub(super) fn q(&self, z: f64) -> f64 {
        self.c * z.max(self.z15).powf(self.p)
    }

    /// The windward pressure of a height from a to b in 20 equal slices, each slice's force (q at its
    /// middle times its height) going to the two ends as on a simple span: the (bottom, top) shares per unit
    /// width and per unit Cp G. Their sum is the integral by the midpoint rule.
    pub(super) fn reactions(&self, a: f64, b: f64) -> (f64, f64) {
        reactions(|z| self.q(z), a, b)
    }
}

/// A pressure p(z) over a height from a to b in 20 equal slices, each slice's force (p at its middle times its
/// height) going to the two ends as on a simple span: the (bottom, top) shares per unit width.
pub(super) fn reactions(p: impl Fn(f64) -> f64, a: f64, b: f64) -> (f64, f64) {
    const SLICES: usize = 20;
    let h = b - a;
    let dz = h / SLICES as f64;
    let (mut bottom, mut top) = (0.0, 0.0);
    for k in 0..SLICES {
        let z = a + (k as f64 + 0.5) * dz;
        let f = p(z) * dz;
        bottom += f * (b - z) / h;
        top += f * (z - a) / h;
    }
    (bottom, top)
}
