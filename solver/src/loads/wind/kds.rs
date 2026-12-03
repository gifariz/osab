//! KDS wind profiles, gust factors, along-wind loads and pressure coefficients.

use super::kds_dynamic::flexible_mode;
use super::profile::reactions;
use super::{
    auto_exposures, exposures, AreaCp, Dynamics, Exposed, Exposure, Face, WindCode, WindNotes,
};
use crate::model::Model;

#[cfg(doc)]
use super::story_forces;

/// KDS 41 12 00:2022 by terrain A to D: α, zb, zg (m), Kzr up to zb, and the factor of z^α above (Tables 5.5-2,
/// 5.5-3).
pub(super) fn kds_terrain(t: Exposure) -> (f64, f64, f64, f64, f64) {
    match t {
        Exposure::A => (0.33, 20.0, 550.0, 0.58, 0.22),
        Exposure::B => (0.22, 15.0, 450.0, 0.81, 0.45),
        Exposure::C => (0.15, 10.0, 350.0, 1.0, 0.71),
        Exposure::D => (0.10, 5.0, 250.0, 1.13, 0.98),
    }
}

/// The KDS rigid building's gust factor GD (Eqn. 5.6-2 with 5.6-1.c to 1.e), H and B in m: the turbulence
/// intensity at H also under zb, as the reference program takes it (the code: at zb there).
pub fn kds_gust_rigid(t: Exposure, h: f64, b: f64) -> f64 {
    let (alpha, _, zg, _, _) = kds_terrain(t);
    let ih = 0.1 * (h / zg).powf(-alpha - 0.05);
    let gamma = (3.0 + 3.0 * alpha) / (2.0 + alpha) * ih;
    let lh = if h <= 30.0 {
        100.0
    } else {
        100.0 * (h / 30.0).sqrt()
    };
    let k = if h >= b { 0.33 } else { -0.33 };
    let bd = 1.0 - 1.0 / (1.0 + 5.1 * (lh / (h * b).sqrt()).powf(1.3) * (b / h).powf(k)).cbrt();
    1.0 + 4.0 * gamma * bd.sqrt()
}

/// The KDS flexible building's gust factor GD (Eqn. 5.6-1), H, B in m, n the along-wind mode's frequency (Hz), beta
/// its shape's exponent, `mass_ratio` M / M*, `zeta` its damping ratio, `vh` the design wind speed (m/s): the peak
/// factor sqrt(2 ln(600 nu) + 1.2), the turbulence intensity at H also under zb (as the reference program takes it).
#[allow(clippy::too_many_arguments)]
pub fn kds_gust_flexible(
    t: Exposure,
    h: f64,
    b: f64,
    n: f64,
    beta: f64,
    mass_ratio: f64,
    zeta: f64,
    vh: f64,
) -> f64 {
    let (alpha, _, zg, _, _) = kds_terrain(t);
    let ih = 0.1 * (h / zg).powf(-alpha - 0.05);
    let gamma = (3.0 + 3.0 * alpha) / (2.0 + alpha) * ih;
    let lh = if h <= 30.0 {
        100.0
    } else {
        100.0 * (h / 30.0).sqrt()
    };
    let k = if h >= b { 0.33 } else { -0.33 };
    let bd = 1.0 - 1.0 / (1.0 + 5.1 * (lh / (h * b).sqrt()).powf(1.3) * (b / h).powf(k)).cbrt();
    let sd = 1.0 / ((1.0 + 4.0 * n * b / vh) * (1.0 + 2.3 * n * h / vh));
    let x = n * lh / vh;
    let fd = 4.0 * x / (1.0 + 71.0 * x * x).powf(5.0 / 6.0);
    let rd = std::f64::consts::PI / (4.0 * zeta) * sd * fd;
    let lambda = 1.0 - 0.4 * beta.ln();
    let phi = mass_ratio / (2.0 + beta) * lambda;
    let nu = n * (rd / (bd + rd)).sqrt();
    1.0 + kds_peak(nu) * gamma * (bd + phi * phi * rd).sqrt()
}

/// KDS 41 12 00: the exposure whose width and depth are the building's B and D (for GD and for Cpe's D/B), as the
/// reference program takes them: the lowest level in range with an exposure, its diaphragm defined last (probe sh:
/// six towers; the code: the building's).
pub(super) fn kds_pick(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    at: &[(usize, usize, Exposed)],
) -> Option<Exposed> {
    let rank = |gi: usize| {
        groups.get(gi).and_then(|g| {
            model
                .diaphragms
                .iter()
                .position(|d| d.id.0 == g.diaphragm.0)
        })
    };
    at.iter()
        .min_by(|a, b| a.0.cmp(&b.0).then(rank(b.1).cmp(&rank(a.1))))
        .map(|a| a.2)
}

/// KDS 41 12 00 wind: the height H of the pattern's story range, and the building's width B across the wind and
/// depth D along it as its story forces take them (model units); `None` without the stories or an exposed level.
/// For the text formats that keep them (the converter). Every diaphragm level, as the analysis gives the wind loads.
pub fn kds_dimensions(model: &Model, code: &WindCode) -> Option<(f64, f64, f64)> {
    let groups = crate::diaphragm::groups(model).ok()?;
    let levels = code.range(model)?;
    let at = auto_exposures(model, &groups, code, &levels, code.angle);
    let e = kds_pick(model, &groups, &at)?;
    Some((levels.last()?.1, e.width, e.depth))
}

/// [`story_forces`] by KDS 41 12 00:2022 (the module's notes), for the diaphragm levels in range `at` (level,
/// group, exposure).
pub(super) fn kds_story_forces(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    code: &WindCode,
    levels: &[(usize, f64)],
    at: Vec<(usize, usize, Exposed)>,
    angle: f64,
    dynamics: Option<&Dynamics>,
) -> (Vec<(usize, f64, Exposed)>, WindNotes) {
    let metre = model.units.metres(); // metres per model length unit
    let pressure = metre.powi(2) / model.units.newtons(); // N/m² in the model's force per length²
    let top = levels.len() - 1;
    let h = levels[top].1 * metre;
    let (alpha, zb, _, low, c) = kds_terrain(code.exposure);
    let kzr = |z: f64| if z <= zb { low } else { c * z.powf(alpha) };
    let vh = code.speed * code.kd * kzr(h) * code.kzt * code.importance;
    let qh = 0.5 * 1.225 * vh * vh * pressure;
    // The building's width and depth: the user's, or the diaphragms' (the loaded widths are each level's, a user
    // exposure width's when given).
    let pick = if code.widths.is_empty() {
        kds_pick(model, groups, &at)
    } else {
        kds_pick(
            model,
            groups,
            &auto_exposures(model, groups, code, levels, angle),
        )
    };
    let b = code.width.unwrap_or(pick.map_or(0.0, |e| e.width)) * metre;
    let d = code.depth.unwrap_or(pick.map_or(0.0, |e| e.depth)) * metre;
    if code.simplified {
        return kds_simplified(model, code, levels, at, h);
    }
    // Modes given (the analysis has the modal case's) but none along the wind: the rigid factor, with a note.
    let mut rigid_fallback = false;
    let gust = match (b > 0.0 && h > 0.0, code.flexible, dynamics) {
        (false, ..) => 0.0,
        _ if code.gd.is_some() => code.gd.unwrap_or(0.0),
        (true, true, Some(d)) => {
            // Terrain D above zb: the reference program's speed here with 0.97 z^0.10.
            let kzr_g = if code.exposure == Exposure::D && h > zb {
                0.97 * h.powf(alpha)
            } else {
                kzr(h)
            };
            let vh_g = code.speed * code.kd * kzr_g * code.kzt * code.importance;
            match flexible_mode(model, groups, levels, angle, d) {
                Some((n, beta, ratio, _)) => kds_gust_flexible(
                    code.exposure,
                    h,
                    b,
                    code.user_frequency(angle).unwrap_or(n),
                    code.beta.unwrap_or(beta),
                    ratio,
                    code.damping,
                    vh_g,
                ),
                None => {
                    rigid_fallback = true;
                    kds_gust_rigid(code.exposure, h, b)
                }
            }
        }
        _ => kds_gust_rigid(code.exposure, h, b),
    };
    let over = b > 0.0 && d / b > 1.0;
    let add = if over { 0.05 } else { 0.0 };
    // Terrain D above zb: the reference program scales the leeward terms (the code has 0.98 throughout).
    let lee_scale = if code.exposure == Exposure::D && h > zb {
        (0.97f64 / 0.98).powi(2)
    } else {
        1.0
    };
    let cpl = if over { 0.35 } else { 0.5 } * lee_scale;
    let kz = |z: f64| {
        if h <= zb {
            1.0
        } else if z <= zb {
            (zb / h).powf(2.0 * alpha)
        } else {
            (z.min(0.8 * h) / h).powf(2.0 * alpha)
        }
    };
    let q = qh * gust;
    let windward = |z: f64| q * (0.8 * kz(z * metre) + add);
    let out = at
        .into_iter()
        .map(|(li, gi, e)| {
            let z = levels[li].1;
            let mut ww = 0.0;
            let mut tributary = 0.0;
            if li > 0 {
                let a = levels[li - 1].1;
                ww += reactions(windward, a, z).1;
                tributary += (z - a) / 2.0;
            }
            if li < top {
                let b = levels[li + 1].1;
                ww += reactions(windward, z, b).0;
                tributary += (b - z) / 2.0;
            }
            let mut f = e.width * (ww + q * cpl * tributary);
            if li == top && code.parapet > 0.0 {
                f += e.width * q * (0.8 * kz(h) + add + lee_scale) * code.parapet;
            }
            (gi, f, e)
        })
        .collect();
    (
        out,
        WindNotes {
            qh,
            cpl,
            gust,
            rigid_fallback,
        },
    )
}

/// The peak factor sqrt(2 ln(600 nu) + 1.2) (Eqns. 5.6-1.a, 5.9-1.a, 5.10-1.a).
pub(super) fn kds_peak(nu: f64) -> f64 {
    (2.0 * (600.0 * nu).ln() + 1.2).max(0.0).sqrt()
}

/// KDS 41 12 00, the simplified procedure (5.15): W = 0.25 V0^2 H^0.44 Ce Cf A (N), uniform over the height, Cf
/// 1.3, H the story range's height (m), A the diaphragm's width times the tributary height.
fn kds_simplified(
    model: &Model,
    code: &WindCode,
    levels: &[(usize, f64)],
    at: Vec<(usize, usize, Exposed)>,
    h: f64,
) -> (Vec<(usize, f64, Exposed)>, WindNotes) {
    let metre = model.units.metres();
    let pressure = metre.powi(2) / model.units.newtons();
    let p = 0.25 * code.speed * code.speed * h.powf(0.44) * code.ce * 1.3 * pressure;
    let top = levels.len() - 1;
    let out = at
        .into_iter()
        .map(|(li, gi, e)| {
            let mut tributary = 0.0;
            if li > 0 {
                tributary += (levels[li].1 - levels[li - 1].1) / 2.0;
            }
            if li < top {
                tributary += (levels[li + 1].1 - levels[li].1) / 2.0;
            }
            (gi, e.width * p * tributary, e)
        })
        .collect();
    (
        out,
        WindNotes {
            qh: p,
            cpl: 0.0,
            gust: 0.0,
            rigid_fallback: false,
        },
    )
}

/// KDS 41 12 00 exposure from areas: qH GD (model force per length²), the height profile's terms and the
/// windward and leeward factors, as the diaphragms' story forces take them ([`kds_story_forces`]): H the story
/// range's height (a typed height is not used), B and D the user's or the diaphragms', GD the user's or the rigid
/// building's (Eqn. 5.6-2).
pub(super) struct KdsAreaPressures {
    pub(super) q: f64,
    h: f64,
    zb: f64,
    alpha: f64,
    pub(super) add: f64,
    lee_scale: f64,
    metre: f64,
}

impl KdsAreaPressures {
    /// The pressure on area `c` at a corner z (model units) above the bottom story, positive along its local 3:
    /// windward qH GD (0.8 kz + 0.05 when D/B > 1) whatever the area's coefficient, leeward qH GD Cp (signed).
    pub(super) fn pressure(&self, c: &AreaCp, z: f64) -> f64 {
        match c.face {
            Face::Windward => {
                let z = z * self.metre;
                let kz = if self.h <= self.zb {
                    1.0
                } else if z <= self.zb {
                    (self.zb / self.h).powf(2.0 * self.alpha)
                } else {
                    (z.min(0.8 * self.h) / self.h).powf(2.0 * self.alpha)
                };
                self.q * (0.8 * kz + self.add)
            }
            Face::Leeward => self.q * c.cp * self.lee_scale,
        }
    }
}

pub(super) fn kds_area_pressures(
    model: &Model,
    code: &WindCode,
    levels: &[(usize, f64)],
) -> Result<KdsAreaPressures, String> {
    let metre = model.units.metres();
    let h = levels[levels.len() - 1].1 * metre;
    let (alpha, zb, _, low, c) = kds_terrain(code.exposure);
    let kzr = if h <= zb { low } else { c * h.powf(alpha) };
    let vh = code.speed * code.kd * kzr * code.kzt * code.importance;
    let qh = 0.5 * 1.225 * vh * vh * metre.powi(2) / model.units.newtons();
    let pick = crate::diaphragm::groups(model).ok().and_then(|groups| {
        let at = exposures(model, &groups, code, levels, code.angle);
        kds_pick(model, &groups, &at)
    });
    let b = code.width.or(pick.map(|e| e.width)).unwrap_or(0.0) * metre;
    let d = code.depth.or(pick.map(|e| e.depth)).unwrap_or(0.0) * metre;
    if b <= 0.0 || h <= 0.0 {
        return Err(
            "exposure from areas needs a diaphragm in the story range or the building's width and depth".into(),
        );
    }
    let gust = code
        .gd
        .unwrap_or_else(|| kds_gust_rigid(code.exposure, h, b));
    Ok(KdsAreaPressures {
        q: qh * gust,
        h,
        zb,
        alpha,
        add: if d / b > 1.0 { 0.05 } else { 0.0 },
        lee_scale: if code.exposure == Exposure::D && h > zb {
            (0.97f64 / 0.98).powi(2)
        } else {
            1.0
        },
        metre,
    })
}

/// KDS 41 12 00 Table 5.7-10: the force coefficient CD of an open structure's members by the solid / gross area
/// ratio `phi`: members of flat faces, or round members by d sqrt(qz) up to 5.3 or above (d in m, qz in N/m²).
pub(super) fn kds_frame_cd(phi: f64, round: bool, d_sqrt_qz: f64) -> f64 {
    let row = if phi < 0.1 {
        [2.0, 1.2, 0.8]
    } else if phi < 0.3 {
        [1.8, 1.3, 0.9]
    } else {
        [1.6, 1.5, 1.1]
    };
    if !round {
        row[0]
    } else if d_sqrt_qz <= 5.3 {
        row[1]
    } else {
        row[2]
    }
}
