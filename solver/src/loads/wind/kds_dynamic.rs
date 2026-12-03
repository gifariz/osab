//! KDS across-wind loads, torsion, modal shapes and serviceability response.

use super::kds::{kds_peak, kds_pick, kds_terrain};
use super::profile::reactions;
use super::{
    auto_exposures, exposures, DynMode, Dynamics, Exposed, Exposure, WindAutoLoad, WindCode,
};
use crate::model::Model;

/// KDS 41 12 00: per diaphragm level in range, the across-wind force (along the angle - 90 degrees) and the
/// torsional moment of the pattern (model units, before the steps' signs and scale factors), and what the modes
/// could not give. A low to mid-rise building's across-wind load is gamma WD (5.13.1, gamma = 0.35 D/B, at least
/// 0.2) of the along-wind forces `along`; a high-rise building's is Eqn. 5.9-1 and its torsion Eqn. 5.10-1 as the
/// reference program applies them (docs/phases/AUTO_WIND_KDS_STUDY.md): the peak factors of [`kds_peak`]; the
/// coefficients on the user's or the diaphragm's B and D taken as for a wind along X (B the Y extent); the across-wind
/// load on the diaphragm's depth with (z / H)^beta from the user's height; the torsion uniform over the height,
/// 1.8 gT C'T qH B^2 per unit height with B the diaphragm's width across the wind, C'T on B / D, times its resonant
/// part sqrt(1 + x(z)) of [`kds_torsion_resonance`] with the mode of [`torsion_mode`], made into the levels' loads
/// after the square root. Without modes (loads made before the modal case) a placeholder mode of 1 Hz and no
/// resonant part.
#[allow(clippy::too_many_arguments)]
pub(super) fn kds_across_torsion(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    code: &WindCode,
    levels: &[(usize, f64)],
    angle: f64,
    dynamics: Option<&Dynamics>,
    along: &[(usize, f64, Exposed)],
) -> (Vec<(usize, f64, f64)>, Vec<&'static str>) {
    let mut missing = Vec::new();
    let at = exposures(model, groups, code, levels, angle);
    let auto = auto_exposures(model, groups, code, levels, angle);
    let Some(pick) = kds_pick(model, groups, &auto) else {
        return (Vec::new(), missing);
    };
    let metre = model.units.metres();
    let newtons = model.units.newtons();
    let wb = code.width.unwrap_or(pick.width) * metre;
    let wd = code.depth.unwrap_or(pick.depth) * metre;
    if !code.high_rise {
        let gamma = if wb > 0.0 {
            (0.35 * wd / wb).max(0.2)
        } else {
            0.0
        };
        let out = along
            .iter()
            .map(|&(gi, f, _)| (gi, if code.across { gamma * f } else { 0.0 }, 0.0))
            .collect();
        return (out, missing);
    }
    let top = levels.len() - 1;
    let z: Vec<f64> = levels.iter().map(|l| l.1 * metre).collect();
    let h = z[top];
    let ht = code.height.map_or(h, |v| v * metre);
    let (alpha, zb, _, low, c) = kds_terrain(code.exposure);
    let kzr = if h <= zb { low } else { c * h.powf(alpha) };
    let vh = code.speed * code.kd * kzr * code.kzt * code.importance;
    let qh = 0.5 * 1.225 * vh * vh;
    // The coefficients' B and D as for a wind along X.
    let (sn, cs) = angle.to_radians().sin_cos();
    let (bx, dx) = if sn.abs() > cs.abs() {
        (wd, wb)
    } else {
        (wb, wd)
    };
    // Per unit height (N/m, N m/m) at height z (m) above the range's bottom.
    let mut across: Option<Box<dyn Fn(f64) -> f64>> = None;
    if code.across && bx > 0.0 && dx > 0.0 && ht > 0.0 {
        let mode = match dynamics {
            Some(d) => {
                flexible_mode(model, groups, levels, angle - 90.0, d).map(|m| (m.0, m.1, m.2))
            }
            None => Some((1.0, 1.0, 1.0)),
        };
        match mode {
            None => missing.push("across-wind"),
            Some((n, beta, ratio)) => {
                let beta = code.beta.unwrap_or(beta);
                let n = code.user_frequency(angle - 90.0).unwrap_or(n);
                let r = dx / bx;
                let cm = 0.0073 * r.powi(3) - 0.0629 * r * r + 0.1959 * r;
                let phi1 = ratio / 3.0 * (1.0 - 0.4 * beta.ln());
                let b1 = (3.41 * r.powi(4) - 12.69 * r.powi(3) + 14.13 * r * r - 7.01 * r + 1.41)
                    / (3.83 * r.powi(4) - 11.45 * r.powi(3) + 7.56 * r * r - 2.98 * r + 1.0);
                let mut terms = vec![(1.0, b1, 0.11 / (1.0 + 0.39 * r * r).powf(0.8) * vh / bx)];
                if r >= 3.0 {
                    terms.push((0.01, 0.31 * r.powf(-0.41), 0.61 * r.powf(-0.89) * vh / bx));
                }
                let fl: f64 = terms
                    .iter()
                    .map(|&(k, bj, nj)| {
                        let x2 = (n / nj).powi(2);
                        4.0 * k * (1.0 + 0.5 * bj) * bj / std::f64::consts::PI * x2
                            / ((1.0 - x2).powi(2) + 4.0 * bj * bj * x2)
                    })
                    .sum();
                let rl = std::f64::consts::PI * fl / (4.0 * code.damping_across);
                let g = kds_peak(n);
                let depth = pick.depth * metre;
                across = Some(Box::new(move |z: f64| {
                    let phi = (z / ht).powf(beta - 1.0) * phi1;
                    3.0 * g * cm * qh * depth * (z / ht) * (1.0 + phi * phi * rl).sqrt()
                }));
            }
        }
    }
    let mut torsion: Option<Box<dyn Fn(f64) -> f64>> = None;
    if code.torsion && bx > 0.0 && dx > 0.0 && ht > 0.0 {
        let mode = match dynamics {
            Some(d) => torsion_mode(model, groups, levels, d).map(Some),
            None => Some(None),
        };
        match mode {
            None => missing.push("torsional"),
            Some(mode) => {
                let r = bx / dx;
                let ct = 0.04 * r * r + 0.02;
                let b = pick.width * metre;
                let n = mode.map_or(1.0, |m| m.0);
                let m0 = 1.8 * kds_peak(n) * ct * qh * b * b * h / ht;
                // The resonant part (5.10-1): sqrt(1 + x(z)), x = phiT² pi FT / (4 zetaT); none with the
                // placeholder mode.
                let resonant = mode.map(|(n, beta, itot, istar)| {
                    let (_, _, zg, _, _) = kds_terrain(code.exposure);
                    let zeta = code.damping_torsion;
                    move |z: f64| {
                        kds_torsion_resonance(
                            r,
                            n * dx / vh,
                            beta,
                            itot / istar,
                            z,
                            ht,
                            zb,
                            zg,
                            alpha,
                            zeta,
                        )
                    }
                });
                torsion = Some(Box::new(move |z: f64| {
                    m0 * resonant.as_ref().map_or(1.0, |x| (1.0 + x(z)).sqrt())
                }));
            }
        }
    }
    let spans = |w: &dyn Fn(f64) -> f64, li: usize| {
        let mut f = 0.0;
        if li > 0 {
            f += reactions(w, z[li - 1], z[li]).1;
        }
        if li < top {
            f += reactions(w, z[li], z[li + 1]).0;
        }
        f
    };
    // Each level's own exposure (a user exposure width's when given): the across-wind load times its depth over the
    // building's D, the torsion times the square of its width over the building's B (study S7: setbacks and user
    // widths alike).
    let ratio = |e: &Exposed| {
        let r = |u: f64, v: f64| if v > 0.0 { u / v } else { 1.0 };
        (r(e.depth, pick.depth), r(e.width, pick.width))
    };
    let out = at
        .iter()
        .map(|&(li, gi, ref e)| {
            let (rd, rb) = ratio(e);
            let a = across.as_ref().map_or(0.0, |w| spans(w.as_ref(), li)) * rd;
            let t = torsion.as_ref().map_or(0.0, |w| spans(w.as_ref(), li)) * rb * rb;
            (gi, a / newtons, t / (newtons * metre))
        })
        .collect();
    (out, missing)
}

/// The wind response's inputs at the top (KDS 41 12 00 5.14), SI units: the terrain, V0 (m/s), Kzt, H, B across the
/// wind and D along it (m), the along-wind mode (frequency Hz, shape exponent beta, generalized mass M* kg), the
/// across-wind mode (frequency, M*) and the torsional mode (frequency, IT* kg m²) when asked for, the damping
/// ratios for displacements and accelerations (along, across, torsion).
pub struct ResponseInputs {
    pub terrain: Exposure,
    pub v0: f64,
    pub kzt: f64,
    pub h: f64,
    pub b: f64,
    pub d: f64,
    pub along: (f64, f64, f64),
    pub across: Option<(f64, f64)>,
    pub torsion: Option<(f64, f64)>,
    pub damping: [f64; 3],
    pub damping_accel: [f64; 3],
}

/// The peak values at the top by KDS 41 12 00 5.14.3 (the code text): along-wind displacement (m) and acceleration
/// (m/s²) by Eqns. 5.14-2.a and 5.14-6.a, across-wind ones by 5.14-3.a and 5.14-7.a (the spectrum of 5.9 with its
/// first peak's exponent 0.8), the torsional rotation (rad) and angular acceleration (rad/s²) by 5.14-4.a and
/// 5.14-8.a. Displacements at U = 0.8 V0 Kzr(H) Kzt (50 years), accelerations at 0.5 V0 Kzr(H) Kzt (1 year), qH =
/// 1/2 1.225 U²; the turbulence intensity at H; lambda = 1 - 0.4 ln beta of Eqn. 5.6-1.i with the along-wind beta
/// for the translations and the torsion alike (the code's text; the reference results take betaT for the torsion); B and D the wind's own, C'M,L and C'T on D / B; RT with Table 5.10-1's
/// FT at the reduced frequency nT B / U.
pub fn kds_response(i: &ResponseInputs) -> [Option<f64>; 6] {
    use std::f64::consts::PI;
    let (alpha, zb, zg, low, c) = kds_terrain(i.terrain);
    let (h, b, d) = (i.h, i.b, i.d);
    let kzr = if h <= zb { low } else { c * h.powf(alpha) };
    let speed = |f: f64| f * i.v0 * kzr * i.kzt;
    let q = |u: f64| 0.5 * 1.225 * u * u;
    let iz = 0.1 * (h / zg).powf(-alpha - 0.05);
    let (nd, beta, md) = i.along;
    let lambda = 1.0 - 0.4 * beta.ln();
    let lh = if h <= 30.0 {
        100.0
    } else {
        100.0 * (h / 30.0).sqrt()
    };
    let k = if h >= b { 0.33 } else { -0.33 };
    let bd = 1.0 - 1.0 / (1.0 + 5.1 * (lh / (h * b).sqrt()).powf(1.3) * (b / h).powf(k)).cbrt();
    let rd = |u: f64, zeta: f64| {
        let sd = 1.0 / ((1.0 + 4.0 * nd * b / u) * (1.0 + 2.3 * nd * h / u));
        let x = nd * lh / u;
        PI / (4.0 * zeta) * sd * 4.0 * x / (1.0 + 71.0 * x * x).powf(5.0 / 6.0)
    };
    let gd = kds_peak(nd);
    let (ud, ua) = (speed(0.8), speed(0.5));
    let pd = |u: f64| 1.2 * q(u) * b * h / md;
    let w2 = |n: f64| (2.0 * PI * n).powi(2);
    let xd = pd(ud) / w2(nd)
        * (1.0 / (2.0 * alpha + 2.0)
            + 1.5 * gd * iz * (bd + lambda * lambda * rd(ud, i.damping[0])).sqrt() / (alpha + 2.0));
    let ad = 1.5 * pd(ua) * gd * iz * lambda * rd(ua, i.damping_accel[0]).sqrt() / (alpha + 2.0);
    let r = d / b;
    let (mut yl, mut al) = (None, None);
    if let Some((nl, ml)) = i.across {
        let cm = 0.0073 * r.powi(3) - 0.0629 * r * r + 0.1959 * r;
        let b1 = (3.41 * r.powi(4) - 12.69 * r.powi(3) + 14.13 * r * r - 7.01 * r + 1.41)
            / (3.83 * r.powi(4) - 11.45 * r.powi(3) + 7.56 * r * r - 2.98 * r + 1.0);
        let rl = |u: f64, zeta: f64| {
            let mut terms = vec![(1.0, b1, 0.11 / (1.0 + 0.39 * r * r).powf(0.8) * u / b)];
            if r >= 3.0 {
                terms.push((0.01, 0.31 * r.powf(-0.41), 0.61 * r.powf(-0.89) * u / b));
            }
            let fl: f64 = terms
                .iter()
                .map(|&(kj, bj, nj)| {
                    let x2 = (nl / nj).powi(2);
                    4.0 * kj * (1.0 + 0.5 * bj) * bj / PI * x2
                        / ((1.0 - x2).powi(2) + 4.0 * bj * bj * x2)
                })
                .sum();
            PI * fl / (4.0 * zeta)
        };
        let gl = kds_peak(nl);
        let pl = |u: f64| gl * cm * q(u) * b * h / ml;
        yl = Some(pl(ud) / w2(nl) * (1.0 + lambda * lambda * rl(ud, i.damping[1])).sqrt());
        al = Some(pl(ua) * lambda * rl(ua, i.damping_accel[1]).sqrt());
    }
    let (mut th, mut at) = (None, None);
    if let Some((nt, it)) = i.torsion {
        let ct = 0.04 * r * r + 0.02;
        let lt = lambda;
        let rt = |u: f64, zeta: f64| PI * kds_torsion_ft(r, nt * b / u, iz) / (4.0 * zeta);
        let gt = kds_peak(nt);
        let pt = |u: f64| 0.6 * gt * ct * q(u) * b * b * h / it;
        th = Some(pt(ud) / w2(nt) * (1.0 + lt * lt * rt(ud, i.damping[2])).sqrt());
        at = Some(pt(ua) * lt * rt(ua, i.damping_accel[2]).sqrt());
    }
    [Some(xd), Some(ad), yl, al, th, at]
}

/// The wind response of `load` (KDS 41 12 00 with `response`) per story above the bottom one: the peak values at the
/// top of [`kds_response`] times the mode shape mu at the story, (z / H)^beta for the translations (beta the
/// along-wind mode's) and z / H for the torsion (5.14-2.b to 5.14-8.b), in model units. The modes are the ones the
/// flexible building's gust factor and the high-rise loads take; B and D as the story forces take them.
pub fn response(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    load: &WindAutoLoad,
    dynamics: Option<&Dynamics>,
) -> Result<Vec<crate::results::WindResponse>, crate::Error> {
    let code = &load.code;
    if !code.response || load.step != 0 {
        return Ok(Vec::new());
    }
    let what = format!("load pattern {}", load.pattern);
    let bad = |m: &str| crate::Error::Invalid(format!("{what}: the wind response {m}"));
    let Some(d) = dynamics else {
        return Err(bad("needs a modal case"));
    };
    let levels = code
        .range(model)
        .ok_or_else(|| bad("needs the story range"))?;
    let metre = model.units.metres();
    let kg = model.units.newtons() / metre; // kg per model mass unit
    let h = levels[levels.len() - 1].1 * metre;
    let at = auto_exposures(model, groups, code, &levels, code.angle);
    let pick = kds_pick(model, groups, &at);
    let b = code.width.or(pick.map(|e| e.width)).unwrap_or(0.0) * metre;
    let dd = code.depth.or(pick.map(|e| e.depth)).unwrap_or(0.0) * metre;
    if b <= 0.0 || dd <= 0.0 || h <= 0.0 {
        return Err(bad(
            "needs the building's width and depth (a diaphragm in the range or the typed ones)",
        ));
    }
    let along = flexible_mode(model, groups, &levels, code.angle, d)
        .ok_or_else(|| bad("needs a mode along the wind"))?;
    let beta = code.beta.unwrap_or(along.1);
    let n_along = code.user_frequency(code.angle).unwrap_or(along.0);
    let across = if code.high_rise && code.across {
        let m = flexible_mode(model, groups, &levels, code.angle - 90.0, d)
            .ok_or_else(|| bad("needs a mode across the wind"))?;
        Some((
            code.user_frequency(code.angle - 90.0).unwrap_or(m.0),
            m.3 * kg,
        ))
    } else {
        None
    };
    let torsion = if code.high_rise && code.torsion {
        let m =
            torsion_mode(model, groups, &levels, d).ok_or_else(|| bad("needs a torsional mode"))?;
        Some((m.0, m.3 * kg * metre * metre))
    } else {
        None
    };
    let top = kds_response(&ResponseInputs {
        terrain: code.exposure,
        v0: code.speed,
        kzt: code.kzt,
        h,
        b,
        d: dd,
        along: (n_along, beta, along.3 * kg),
        across,
        torsion,
        damping: [code.damping, code.damping_across, code.damping_torsion],
        damping_accel: [
            code.damping_accel,
            code.damping_accel_across,
            code.damping_accel_torsion,
        ],
    });
    let length = |v: Option<f64>, mu: f64| v.map(|x| x * mu / metre);
    Ok(levels
        .iter()
        .skip(1)
        .map(|&(st, z)| {
            let s = z * metre / h;
            let mu = s.powf(beta);
            crate::results::WindResponse {
                pattern: load.pattern.clone(),
                story: model.stories[st].id.clone(),
                along_disp: length(top[0], mu).unwrap_or(0.0),
                along_accel: length(top[1], mu).unwrap_or(0.0),
                across_disp: length(top[2], mu),
                across_accel: length(top[3], mu),
                rotation: top[4].map(|x| x * s),
                rotation_accel: top[5].map(|x| x * s),
            }
        })
        .collect())
}

/// The x of the torsional load's resonant part, sqrt(1 + x), at height z (m) above the range's bottom (KDS 41 12 00
/// Eqn. 5.10-1 and Table 5.10-1): x = phiT² pi FT / (4 zetaT), phiT = (Itot / IT*) / 36 (1 - 0.4 ln betaT)
/// (z / H)^(betaT - 1) (`ratio` Itot / IT*, H the user's or the range's height `ht`), FT = 0.8 FB plus
/// v1 L(ns; v2, v3) plus w1 L(nm; w2, w3) with L(a; s, c) the log-normal shape, FB = 18 nm / (1 + 0.46 (18 nm)^1.8)^2.3, `nm` the
/// reduced frequency nT D / VH (D along a wind along X), ns = 8.3 nm (1 + 0.38 r^1.5)^0.89 and r = B / D (B across
/// a wind along X), the turbulence intensity 0.1 (max(z, zb) / zg)^(-alpha - 0.05) at z.
#[allow(clippy::too_many_arguments)]
pub(super) fn kds_torsion_resonance(
    r: f64,
    nm: f64,
    beta: f64,
    ratio: f64,
    z: f64,
    ht: f64,
    zb: f64,
    zg: f64,
    alpha: f64,
    zeta: f64,
) -> f64 {
    let iz = 0.1 * (z.max(zb) / zg).powf(-alpha - 0.05);
    let ft = kds_torsion_ft(r, nm, iz);
    let phi = ratio / 36.0 * (1.0 - 0.4 * beta.ln()) * (z / ht).powf(beta - 1.0);
    phi * phi * std::f64::consts::PI * ft / (4.0 * zeta)
}

/// FT of KDS 41 12 00 Table 5.10-1 (the torsional load's spectrum) for r = B / D, the reduced frequency `nm` and the
/// turbulence intensity `iz`.
fn kds_torsion_ft(r: f64, nm: f64, iz: f64) -> f64 {
    let lognormal = |a: f64, s: f64, c: f64| {
        (-0.5 * (((a / c).ln() + 0.5 * s * s) / s).powi(2)).exp()
            / (s * (2.0 * std::f64::consts::PI).sqrt())
    };
    let ns = 8.3 * nm * (1.0 + 0.38 * r.powf(1.5)).powf(0.89);
    let fb = 18.0 * nm / (1.0 + 0.46 * (18.0 * nm).powf(1.8)).powf(2.3);
    let (v1, v2, w1, w2) = if r <= 0.9 {
        (
            2.0 * (r - r * r),
            0.56 * iz / r,
            0.04 / r.sqrt(),
            1.75 * iz.sqrt(),
        )
    } else {
        (0.1 / r, 2.0 * iz * r.sqrt(), 0.06, 0.7 * iz.sqrt())
    };
    let v3 = if r <= 1.0 {
        0.8 * r.powf(-0.2)
    } else {
        0.18 * r
    };
    let w3 = 0.24 * r.powf(-0.4);
    0.8 * fb + v1 * lognormal(ns, v2, v3) + w1 * lognormal(nm, w2, w3)
}

/// A diaphragm's motion in a mode over the top's below which it does not move (another tower beside the one the mode
/// moves): left out of the fit of the shape's exponent (its logarithm would decide the fit).
const STILL: f64 = 1e-9;

/// The motion at the top of a mode's rows (z, mass or inertia, motion; z rising): the top story's rows' mean weighted
/// by their mass or inertia (one diaphragm: its motion). `None` when the top does not move.
fn at_top(rows: &[(f64, f64, f64)]) -> Option<f64> {
    let z = rows.last()?.0;
    let (w, wu) = rows
        .iter()
        .filter(|r| r.0 == z)
        .fold((0.0, 0.0), |(a, b), r| (a + r.1, b + r.1 * r.2));
    let top = wu / w;
    (top != 0.0 && top.is_finite()).then_some(top)
}

/// The torsional mode of a high-rise building: its frequency, the exponent betaT of its shape (the least-squares fit
/// through the origin of ln |a| against ln (z / H) over the diaphragms above the bottom story that turn, a the
/// diaphragm's rotation, 1 at the top), Itot = the diaphragms' moments of inertia about their own centres of mass and
/// IT* = sum I a², each diaphragm a row of its own (two at one story alike). The mode is the one with the largest
/// participation about Z. A diaphragm's rotation is the rigid-body fit of its joints' motion (exact on a rigid
/// diaphragm). `None` when the modes do not give one (no rotation at the top).
fn torsion_mode(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    levels: &[(usize, f64)],
    d: &Dynamics,
) -> Option<(f64, f64, f64, f64)> {
    let mode = d
        .modes
        .iter()
        .filter(|m| m.frequency > 0.0)
        .max_by(|a, b| {
            a.participation[5]
                .powi(2)
                .total_cmp(&b.participation[5].powi(2))
        })?;
    let h = levels.last()?.1;
    // One row per diaphragm (two at one story: each its inertia about its own centre of mass and its rotation).
    let mut rows = Vec::new(); // (z, I, rotation)
    let rows_of = |&(st, z): &(usize, f64)| {
        let name = &model.stories[st].id.0;
        groups
            .iter()
            .filter(move |g| &g.story == name)
            .map(move |g| {
                (
                    z,
                    g.joints
                        .iter()
                        .chain(&g.mass_only)
                        .copied()
                        .collect::<Vec<_>>(),
                )
            })
    };
    for (z, joints) in levels.iter().skip(1).flat_map(rows_of) {
        let at = |j: usize| model.nodes.get(j).map(|n| (n.x, n.y));
        // The centre of mass and the moment of inertia about it.
        let (mut m, mut mx, mut my) = (0.0, 0.0, 0.0);
        for &j in &joints {
            if let (Some(w), Some((x, y))) = (d.masses.get(j), at(j)) {
                m += w[0];
                mx += w[0] * x;
                my += w[0] * y;
            }
        }
        if m <= 0.0 {
            continue;
        }
        let (xc, yc) = (mx / m, my / m);
        let inertia: f64 = joints
            .iter()
            .filter_map(|&j| {
                let (w, (x, y)) = (d.masses.get(j)?, at(j)?);
                Some(w[0] * ((x - xc).powi(2) + (y - yc).powi(2)) + w[5])
            })
            .sum();
        // The rotation: the joints' motion about their own centroid.
        let moving: Vec<(f64, f64, [f64; 2])> = joints
            .iter()
            .filter_map(|&j| {
                let (x, y) = at(j)?;
                Some((x, y, *mode.shape.get(j)?))
            })
            .collect();
        if moving.len() < 2 {
            continue;
        }
        let k = moving.len() as f64;
        let gx = moving.iter().map(|p| p.0).sum::<f64>() / k;
        let gy = moving.iter().map(|p| p.1).sum::<f64>() / k;
        let (mut num, mut den) = (0.0, 0.0);
        for &(x, y, u) in &moving {
            let (dx, dy) = (x - gx, y - gy);
            num += dx * u[1] - dy * u[0];
            den += dx * dx + dy * dy;
        }
        if den > 0.0 {
            rows.push((z, inertia, num / den));
        }
    }
    let top = at_top(&rows)?;
    let (mut num, mut den, mut total, mut star) = (0.0, 0.0, 0.0, 0.0);
    for &(z, i, rz) in &rows {
        let a = rz / top;
        total += i;
        star += i * a * a;
        if a.abs() > STILL && z < h {
            let lz = (z / h).ln();
            num += a.abs().ln() * lz;
            den += lz * lz;
        }
    }
    (den > 0.0 && star > 0.0).then(|| (mode.frequency, num / den, total, star))
}

/// The along-wind mode of a flexible building: its frequency, the exponent beta of its shape mu = (z / H)^beta (the
/// least-squares fit of ln mu against ln (z / H) over the diaphragms that move, mu a diaphragm's centre of mass
/// moving along the wind, 1 at the top) and M / M* (M the diaphragms' masses above the bottom story, M* = sum m mu²),
/// each diaphragm a row of its own (two at one story alike: a second tower's that the mode does not move counts in M
/// only). The mode is the one with the largest mass ratio along the wind, and M*. `None` when the modes do not give
/// one.
pub(super) fn flexible_mode(
    model: &Model,
    groups: &[crate::diaphragm::Level],
    levels: &[(usize, f64)],
    angle: f64,
    d: &Dynamics,
) -> Option<(f64, f64, f64, f64)> {
    let (s, c) = angle.to_radians().sin_cos();
    // The along-wind mode: the largest participation along the wind (as the mass ratios).
    let mode = d
        .modes
        .iter()
        .filter(|m| m.frequency > 0.0)
        .max_by(|a, b| {
            let r = |m: &DynMode| {
                let (px, py) = (m.participation[0], m.participation[1]);
                px * px * c * c + py * py * s * s
            };
            r(a).total_cmp(&r(b))
        })?;
    let h = levels.last()?.1;
    // One row per diaphragm (two at one story: each at its own centre of mass's motion).
    let mut rows = Vec::new(); // (z, mass, centre-of-mass motion along the wind)
    for &(st, z) in levels.iter().skip(1) {
        let name = &model.stories[st].id.0;
        for g in groups.iter().filter(|g| &g.story == name) {
            let (mut m, mut mu) = (0.0, 0.0);
            for &j in g.joints.iter().chain(&g.mass_only) {
                let mj = d.masses.get(j).map_or(0.0, |w| w[0] * c * c + w[1] * s * s);
                if let Some(u) = mode.shape.get(j) {
                    mu += mj * (u[0] * c + u[1] * s);
                }
                m += mj;
            }
            if m > 0.0 {
                rows.push((z, m, mu / m));
            }
        }
    }
    let top = at_top(&rows)?;
    let (mut num, mut den, mut total, mut star) = (0.0, 0.0, 0.0, 0.0);
    for &(z, m, u) in &rows {
        let mu = u / top;
        total += m;
        star += m * mu * mu;
        if mu > STILL && z < h {
            let lz = (z / h).ln();
            num += mu.ln() * lz;
            den += lz * lz;
        }
    }
    (den > 0.0 && star > 0.0).then(|| (mode.frequency, num / den, total / star, star))
}
