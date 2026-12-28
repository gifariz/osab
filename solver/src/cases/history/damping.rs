//! Each mode's damping ratio in a modal history: a constant;
//! straight lines against the period or the cyclic frequency, the ends held outside the table; proportional,
//! mass / (2 w) + stiffness w / 2, given directly or fitted through two ratios at two periods or frequencies;
//! then the overrides by mode number. No damping given: 0.05 in every mode.

use crate::model::history::{
    HingeDamping, HistoryCase, HistoryDamping, ModalDamping, Proportional, RayleighDamping,
};
use crate::results::ModalResults;
use crate::Error;
use std::borrow::Cow;

/// The default ratio of a history case without damping.
pub(crate) const DEFAULT_RATIO: f64 = 0.05;

/// Each mode's ratio; `modes`: (the mode's number, from 1; its circular frequency).
pub(crate) fn ratios(damping: Option<&HistoryDamping>, modes: &[(usize, f64)]) -> Vec<f64> {
    let Some(m) = damping.and_then(|d| d.modal.as_ref()) else {
        return vec![DEFAULT_RATIO; modes.len()];
    };
    let two_pi = 2.0 * std::f64::consts::PI;
    modes
        .iter()
        .map(|&(number, w)| {
            if let Some(cap) = m.max_frequency {
                if w / two_pi > cap {
                    return 0.0;
                }
            }
            m.overrides
                .iter()
                .rev()
                .find(|o| o.mode == number)
                .map_or_else(|| ratio(m, w), |o| o.ratio)
        })
        .collect()
}

/// Logs a run note when `damping.modal.max_frequency` leaves one or more computed modes undamped.
pub(crate) fn note_modal_frequency_cap(
    case: &HistoryCase,
    modal: Option<&ModalResults>,
    notes: &mut Vec<String>,
) {
    let Some(cap) = case
        .damping
        .as_ref()
        .and_then(|d| d.modal.as_ref())
        .and_then(|m| m.max_frequency)
    else {
        return;
    };
    let Some(modal) = modal else {
        return;
    };
    let two_pi = 2.0 * std::f64::consts::PI;
    let skipped: Vec<usize> = modal
        .modes
        .iter()
        .filter(|md| !md.static_mode && md.eigenvalue > 0.0 && md.eigenvalue.sqrt() / two_pi > cap)
        .map(|md| md.mode)
        .collect();
    if !skipped.is_empty() {
        let first = skipped[0];
        let last = *skipped.last().unwrap();
        let range = if skipped.len() == 1 {
            format!("mode {first}")
        } else {
            format!("{} mode(s) ({first}..={last})", skipped.len())
        };
        notes.push(format!(
            "history case {}: modal damping max_frequency = {cap} Hz leaves {range} above the cap with no modal damping term",
            case.id
        ));
    }
}

fn ratio(m: &ModalDamping, w: f64) -> f64 {
    let two_pi = 2.0 * std::f64::consts::PI;
    if let Some(r) = m.ratio {
        return r;
    }
    if !m.by_period.is_empty() {
        return table(&m.by_period, two_pi / w);
    }
    if !m.by_frequency.is_empty() {
        return table(&m.by_frequency, w / two_pi);
    }
    let p = m.proportional.as_ref().expect("checked: one form");
    let (a, b) = coefficients(p);
    a / (2.0 * w) + b * w / 2.0
}

/// Straight lines through (x, ratio), x increasing; the end values held outside.
fn table(points: &[[f64; 2]], x: f64) -> f64 {
    let first = points[0];
    let last = points[points.len() - 1];
    if x <= first[0] {
        return first[1];
    }
    if x >= last[0] {
        return last[1];
    }
    let i = points.partition_point(|p| p[0] <= x);
    let (a, b) = (points[i - 1], points[i]);
    a[1] + (x - a[0]) * (b[1] - a[1]) / (b[0] - a[0])
}

/// The mass and stiffness coefficients (1/s, s): given, or through two ratios at two circular frequencies,
/// zeta_k = a / (2 w_k) + b w_k / 2.
pub fn coefficients(p: &Proportional) -> (f64, f64) {
    let two_pi = 2.0 * std::f64::consts::PI;
    let at = match (p.periods, p.frequencies) {
        (Some([t1, t2]), _) => Some([two_pi / t1, two_pi / t2]),
        (None, Some([f1, f2])) => Some([two_pi * f1, two_pi * f2]),
        (None, None) => None,
    };
    match (at, p.ratios) {
        (Some([w1, w2]), Some([z1, z2])) => {
            let d = w2 * w2 - w1 * w1;
            (
                2.0 * w1 * w2 * (z1 * w2 - z2 * w1) / d,
                2.0 * (z2 * w2 - z1 * w1) / d,
            )
        }
        _ => (p.mass.unwrap_or(0.0), p.stiffness.unwrap_or(0.0)),
    }
}

/// Whether `period_ratios` with `ratios` yields zero stiffness-proportional damping (`a1 == 0`) for any
/// modal period `T_mode`: with `w_k = 2 pi / (r_k T_mode)`, `z2 w2 - z1 w1 = 0` iff `z2 / r2 == z1 / r1`.
fn period_ratios_stiffness_zero(r1: f64, r2: f64, z1: f64, z2: f64) -> bool {
    z2 / r2 == z1 / r1
}

/// Whether a Rayleigh damping specification has a non-zero stiffness-proportional coefficient `a1`,
/// evaluated before any modal results exist (used by mesh hinge-segment damping and text export).
pub fn has_stiffness_part(r: &RayleighDamping) -> bool {
    if let Some([r1, r2]) = r.period_ratios {
        let Some([z1, z2]) = r.proportional.ratios else {
            return false;
        };
        return !period_ratios_stiffness_zero(r1, r2, z1, z2);
    }
    coefficients(&r.proportional).1 != 0.0
}

/// The mesh provides the union of the corrections for numbering. Each direct
/// history uses only its own corrections, in mesh order.
pub(crate) fn hinge_blocks<'a, T>(
    blocks: &'a [T],
    member: &'a std::collections::BTreeSet<usize>,
    choice: HingeDamping,
) -> impl Iterator<Item = &'a T> {
    blocks.iter().enumerate().filter_map(move |(i, block)| {
        let selected = match choice {
            HingeDamping::Undamped => false,
            HingeDamping::Initial => !member.contains(&i),
            HingeDamping::Member => member.contains(&i),
        };
        selected.then_some(block)
    })
}

/// Resolves Rayleigh `period_ratios` into concrete `periods` (or exact `mass` + zero `stiffness` when
/// [`has_stiffness_part`] is false) against the case's modal results, appending a run note with `T_mode`,
/// the resolved periods, and the resulting coefficients. Leaves the model's stored case untouched.
pub(crate) fn resolve_rayleigh<'a>(
    case: &'a HistoryCase,
    modal: Option<&ModalResults>,
    notes: &mut Vec<String>,
) -> Result<Cow<'a, HistoryCase>, Error> {
    let Some(r) = case.damping.as_ref().and_then(|d| d.rayleigh.as_ref()) else {
        return Ok(Cow::Borrowed(case));
    };
    if r.period_ratios.is_none() {
        return Ok(Cow::Borrowed(case));
    }
    let (t_mode, t1, t2, a0, a1, prop) = resolve_period_ratios_inner(&case.id.0, r, modal)?;
    let mode_num = r.mode.unwrap_or(1);
    notes.push(format!(
        "history case {}: Rayleigh damping from mode {mode_num} (T = {t_mode:.6} s): periods [{t1:.6}, {t2:.6}] s, a0 = {a0:.6e} 1/s, a1 = {a1:.6e} s",
        case.id
    ));
    let mut cloned = case.clone();
    if let Some(ray) = cloned.damping.as_mut().and_then(|d| d.rayleigh.as_mut()) {
        ray.proportional = prop;
        ray.period_ratios = None;
        ray.mode = None;
    }
    Ok(Cow::Owned(cloned))
}

/// Resolves a [`RayleighDamping`] to `(a0, a1)` against optional modal results (used by bench checks).
pub(crate) fn rayleigh_coefficients(
    case_id: &str,
    r: &RayleighDamping,
    modal: Option<&ModalResults>,
) -> Result<(f64, f64), Error> {
    if r.period_ratios.is_some() {
        let (_, _, _, a0, a1, _) = resolve_period_ratios_inner(case_id, r, modal)?;
        return Ok((a0, a1));
    }
    Ok(coefficients(&r.proportional))
}

fn resolve_period_ratios_inner(
    case_id: &str,
    r: &RayleighDamping,
    modal: Option<&ModalResults>,
) -> Result<(f64, f64, f64, f64, f64, Proportional), Error> {
    let [r1, r2] = r.period_ratios.expect("caller checked period_ratios");
    let [z1, z2] = r.proportional.ratios.ok_or_else(|| {
        Error::Invalid(format!(
            "history case {case_id}: damping.rayleigh.period_ratios requires ratios"
        ))
    })?;
    let modal = modal.ok_or_else(|| {
        Error::Invalid(format!(
            "history case {case_id}: damping.rayleigh.period_ratios requires modal results"
        ))
    })?;
    let mode_num = r.mode.unwrap_or(1);
    if mode_num == 0 || mode_num > modal.modes.len() {
        return Err(Error::Invalid(format!(
            "history case {case_id}: damping.rayleigh.mode ({mode_num}) exceeds the {} mode(s) of modal case {}",
            modal.modes.len(),
            modal.id
        )));
    }
    let m = &modal.modes[mode_num - 1];
    if m.static_mode || !m.period.is_finite() || m.period <= 0.0 {
        return Err(Error::Invalid(format!(
            "history case {case_id}: damping.rayleigh.mode ({mode_num}) in modal case {} has no positive period",
            modal.id
        )));
    }
    let t_mode = m.period;
    let t1 = r1 * t_mode;
    let t2 = r2 * t_mode;
    let prop_periods = Proportional {
        periods: Some([t1, t2]),
        ratios: Some([z1, z2]),
        ..Default::default()
    };
    let (a0, a1_raw) = coefficients(&prop_periods);
    if period_ratios_stiffness_zero(r1, r2, z1, z2) {
        let prop_zero = Proportional {
            mass: Some(a0),
            stiffness: Some(0.0),
            ..Default::default()
        };
        Ok((t_mode, t1, t2, a0, 0.0, prop_zero))
    } else {
        Ok((t_mode, t1, t2, a0, a1_raw, prop_periods))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::history::ModeRatio;

    fn damping(m: ModalDamping) -> HistoryDamping {
        HistoryDamping {
            modal: Some(m),
            ..Default::default()
        }
    }

    /// The periods of a five-story frame (s).
    const PERIODS: [f64; 5] = [1.855, 0.614, 0.356, 0.226, 0.176];

    fn modes() -> Vec<(usize, f64)> {
        PERIODS
            .iter()
            .enumerate()
            .map(|(i, t)| (i + 1, 2.0 * std::f64::consts::PI / t))
            .collect()
    }

    fn close(a: &[f64], b: &[f64], tol: f64) {
        for (x, y) in a.iter().zip(b) {
            assert!((x - y).abs() <= tol, "{a:?} {b:?}");
        }
    }

    #[test]
    fn the_ratios_by_hand() {
        // Modes 1 to 5, worked out by hand to 8 digits.
        let t = damping(ModalDamping {
            by_period: vec![[0.23, 0.028], [0.48, 0.070], [1.2, 0.018]],
            ..Default::default()
        });
        close(
            &ratios(Some(&t), &modes()),
            &[0.018, 0.06032222, 0.049168, 0.028, 0.028],
            5e-9,
        );
        let f = damping(ModalDamping {
            by_frequency: vec![[0.9, 0.018], [2.3, 0.073], [4.3, 0.040]],
            ..Default::default()
        });
        close(
            &ratios(Some(&f), &modes()),
            &[0.018, 0.04662611, 0.06460169, 0.040, 0.040],
            5e-9,
        );
        let direct = damping(ModalDamping {
            proportional: Some(Proportional {
                mass: Some(0.28),
                stiffness: Some(0.0019),
                ..Default::default()
            }),
            ..Default::default()
        });
        close(
            &ratios(Some(&direct), &modes()),
            &[0.04455034, 0.0234025, 0.02469921, 0.03144728, 0.0378365],
            5e-9,
        );
        let two = Proportional {
            periods: Some([0.24, 1.8]),
            ratios: Some([0.065, 0.030]),
            ..Default::default()
        };
        // The coefficients by hand.
        let (a, b) = coefficients(&two);
        assert!((a - 0.151630414652901).abs() < 1e-12 && (b - 0.004744401651988265).abs() < 1e-15);
        let fitted = damping(ModalDamping {
            proportional: Some(two),
            ..Default::default()
        });
        close(
            &ratios(Some(&fitted), &modes()),
            &[0.03041814, 0.03168396, 0.04616354, 0.06867823, 0.08681105],
            5e-9,
        );
        let over = damping(ModalDamping {
            ratio: Some(0.02),
            overrides: vec![ModeRatio {
                mode: 2,
                ratio: 0.12,
            }],
            ..Default::default()
        });
        assert_eq!(
            ratios(Some(&over), &modes()),
            [0.02, 0.12, 0.02, 0.02, 0.02]
        );
        assert_eq!(ratios(None, &modes()), [0.05; 5]);
    }
}
