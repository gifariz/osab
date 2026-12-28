//! The equilibrium check: a case's loads and reactions summed into one resultant force and moment, and
//! that resultant judged against the size of the terms it is summed from (docs/SOURCES.md, *How elements
//! are joined*).
//!
//! - The checked moments are taken about the centre of the bounding box of the joints that can carry a load
//!   or a reaction (with something attached, or in a diaphragm). About a far origin every term's moment is
//!   its force times that distance, and the round-off of the sum grows with the distance, while the moment
//!   of a couple (a torsion-only case) does not. About a point inside the structure the round-off is that of
//!   the structure's own size, wherever it lies. The reported resultants stay about the origin.
//! - The resultant force is judged against the sum of the sizes of the force terms, the resultant moment
//!   against the sum of the sizes of the moment terms (each moment, and each force times its distance from
//!   the centre). Both count the loads and the reactions, so a case loaded only by moments or by a couple
//!   has a scale of the size of what it carries, and the round-off of the sums is a fixed small fraction of
//!   it (about the number of terms times the machine precision). Each scale also takes in the other over
//!   the largest distance of a term from the centre, so neither vanishes: a moment held by a moment only (a
//!   torque on a cantilever) still gives the forces a scale.

use crate::axes;
use crate::loads::Resultant;

/// The centre of the bounding box of `points` (the origin without any).
pub fn centre(points: impl IntoIterator<Item = [f64; 3]>) -> [f64; 3] {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in points {
        for d in 0..3 {
            lo[d] = lo[d].min(p[d]);
            hi[d] = hi[d].max(p[d]);
        }
    }
    if lo[0] > hi[0] {
        return [0.0; 3];
    }
    [0, 1, 2].map(|d| 0.5 * (lo[d] + hi[d]))
}

fn length(v: [f64; 3]) -> f64 {
    axes::dot(v, v).sqrt()
}

fn size(f: [f64; 3]) -> f64 {
    f[0].abs() + f[1].abs() + f[2].abs()
}

/// Forces and moments summed about the origin (reported) and about a centre (checked), with the sizes of
/// the terms.
#[derive(Debug, Clone, Copy)]
pub struct Balance {
    centre: [f64; 3],
    /// Resultant about the origin [Fx, Fy, Fz, Mx, My, Mz].
    pub origin: [f64; 6],
    /// Resultant about the centre.
    sum: [f64; 6],
    /// Sum of |fx| + |fy| + |fz| over the terms.
    forces: f64,
    /// Sum of |mx| + |my| + |mz| + r (|fx| + |fy| + |fz|) over the terms, r the term's distance from the
    /// centre.
    moments: f64,
    /// The largest distance from the centre of a term that is not zero.
    reach: f64,
}

impl Balance {
    pub fn new(centre: [f64; 3]) -> Balance {
        Balance {
            centre,
            origin: [0.0; 6],
            sum: [0.0; 6],
            forces: 0.0,
            moments: 0.0,
            reach: 0.0,
        }
    }

    /// A force and a moment `v` (six values, global axes) at the point `p`.
    pub fn add(&mut self, p: [f64; 3], v: &[f64]) {
        let f = [v[0], v[1], v[2]];
        let m = [v[3], v[4], v[5]];
        let about_origin = axes::cross(p, f);
        let arm = axes::sub(p, self.centre);
        let about_centre = axes::cross(arm, f);
        for d in 0..3 {
            self.origin[d] += f[d];
            self.origin[d + 3] += m[d] + about_origin[d];
            self.sum[d] += f[d];
            self.sum[d + 3] += m[d] + about_centre[d];
        }
        self.sizes(arm, f, m);
    }

    /// A member load's resultant.
    pub fn add_resultant(&mut self, r: &Resultant) {
        let about_origin = axes::add(axes::cross(r.at, r.force), r.couple);
        let arm = axes::sub(r.at, self.centre);
        let about_centre = axes::add(axes::cross(arm, r.force), r.couple);
        for d in 0..3 {
            self.origin[d] += r.force[d];
            self.origin[d + 3] += about_origin[d];
            self.sum[d] += r.force[d];
            self.sum[d + 3] += about_centre[d];
        }
        self.sizes(arm, r.force, r.couple);
    }

    fn sizes(&mut self, arm: [f64; 3], f: [f64; 3], m: [f64; 3]) {
        let (sf, sm) = (size(f), size(m));
        let r = length(arm);
        self.forces += sf;
        self.moments += sm + r * sf;
        // Not a number spreads to the scales through the sums above.
        if sf != 0.0 || sm != 0.0 {
            self.reach = self.reach.max(r);
        }
    }
}

/// The scales of a case's check: one for forces, one for moments.
#[derive(Debug, Clone, Copy)]
pub struct Scales {
    force: f64,
    moment: f64,
}

impl Scales {
    /// The scales of the sums `parts` (the loads and the reactions).
    pub fn new(parts: &[&Balance]) -> Scales {
        let forces: f64 = parts.iter().map(|b| b.forces).sum();
        let moments: f64 = parts.iter().map(|b| b.moments).sum();
        let reach = parts.iter().map(|b| b.reach).fold(0.0f64, f64::max);
        if reach > 0.0 {
            Scales {
                force: forces + moments / reach,
                moment: moments + forces * reach,
            }
        } else {
            Scales {
                force: forces,
                moment: moments,
            }
        }
    }

    /// The scale of the forces. The moments' is this times the largest distance of a term from the centre.
    pub fn force(&self) -> f64 {
        self.force
    }

    /// The size `v` of a force (`d` < 3) or of a moment (`d` = 3..5) relative to its scale; `v` itself when
    /// the case has nothing to scale by (no load and no reaction). A scale that is not a number gives NaN.
    pub fn relative(&self, d: usize, v: f64) -> f64 {
        let s = if d < 3 { self.force } else { self.moment };
        if s > 0.0 || s.is_nan() {
            v / s
        } else {
            v
        }
    }
}

/// The largest unbalance of the signed sums (about the centre), each force and moment relative to its
/// scale; NaN when any is NaN.
pub fn relative_error(sums: &[(f64, &Balance)], scales: &Scales) -> f64 {
    let mut worst = 0.0f64;
    for d in 0..6 {
        let v: f64 = sums.iter().map(|(sign, b)| sign * b.sum[d]).sum();
        let r = scales.relative(d, v.abs());
        worst = if worst.is_nan() || r.is_nan() {
            f64::NAN
        } else {
            worst.max(r)
        };
    }
    worst
}

/// The part of `v` forgiven as round-off: `v` itself up to `allowance` in size. Nothing of a NaN, and
/// nothing against an allowance that is not a finite number.
pub fn forgive(v: f64, allowance: f64) -> f64 {
    if v.is_nan() || !allowance.is_finite() {
        0.0
    } else {
        v.clamp(-allowance, allowance)
    }
}

/// One element's own unbalance: the resultant of its forces at its joints (and of its member loads) about
/// its first joint, with the sizes of the terms they are summed from.
#[derive(Debug, Clone, Copy)]
pub struct Own {
    p0: [f64; 3],
    sum: [f64; 6],
    forces: f64,
    moments: f64,
    reach: f64,
}

impl Own {
    pub fn new(p0: [f64; 3]) -> Own {
        Own {
            p0,
            sum: [0.0; 6],
            forces: 0.0,
            moments: 0.0,
            reach: 0.0,
        }
    }

    /// A force and moment `v` (six values) at `p`, with the sizes of the terms of its force and of its
    /// moment (for an element force: its rows' sums of |K_ab u_b|).
    pub fn add(&mut self, p: [f64; 3], v: &[f64], sizes: (f64, f64)) {
        let f = [v[0], v[1], v[2]];
        let arm = axes::sub(p, self.p0);
        let m = axes::add([v[3], v[4], v[5]], axes::cross(arm, f));
        for d in 0..3 {
            self.sum[d] += f[d];
            self.sum[d + 3] += m[d];
        }
        self.forces += sizes.0;
        self.moments += sizes.1;
        self.reach = self.reach.max(length(arm));
    }

    /// A member load on the element.
    pub fn add_resultant(&mut self, r: &Resultant) {
        let v = [
            r.force[0],
            r.force[1],
            r.force[2],
            r.couple[0],
            r.couple[1],
            r.couple[2],
        ];
        self.add(r.at, &v, (size(r.force), size(r.couple)));
    }

    /// The part of the unbalance forgiven as round-off (at the first joint): each force component up to
    /// `roundoff` times the forces' sizes, each moment component up to `roundoff` times the moments'
    /// sizes plus the forces' times the element's reach.
    pub fn forgiven(&self, roundoff: f64) -> [f64; 6] {
        let af = roundoff * self.forces;
        let am = roundoff * (self.moments + self.forces * self.reach);
        std::array::from_fn(|d| forgive(self.sum[d], if d < 3 { af } else { am }))
    }
}

/// A saved step's unbalance above this much of its case's largest loads and reactions is warned of. Sound
/// steps stay some hundred times below it (docs/SOURCES.md).
pub const STEPS_LIMIT: f64 = 1e-6;

/// The relative unbalance limit a nonlinear sample or saved step is judged by:
/// `max(STEPS_LIMIT, 10 * tolerance)`.
pub fn step_limit(tolerance: f64) -> f64 {
    STEPS_LIMIT.max(10.0 * tolerance)
}

/// The `limit` written into [`crate::results::Equilibrium`], only when strictly above
/// [`STEPS_LIMIT`] (`1e-6`); `None` otherwise so linear and tight cases keep their output unchanged.
pub fn reported_limit(tolerance: Option<f64>) -> Option<f64> {
    let l = step_limit(tolerance.unwrap_or(0.0));
    (l > STEPS_LIMIT).then_some(l)
}

/// The larger of the global unbalance and the largest free-joint residual beyond round-off,
/// propagating NaN.
pub fn beyond_roundoff(error: f64, residual: f64) -> f64 {
    if error.is_nan() || residual.is_nan() {
        f64::NAN
    } else {
        error.max(residual)
    }
}

/// The warning of a nonlinear static case whose reactions do not balance its loads at a saved step (None when
/// they do at every one). `steps`: each step's unbalance (`beyond_roundoff`) and the force
/// scale it is relative to. It is judged against the largest scale of the case's steps: a step that passes
/// through zero load has next to nothing of its own to be judged by. `tolerance`: the case's own, when it has
/// one; a step accepted at it may leave about that much.
pub fn steps_warning(id: &str, steps: &[(f64, f64)], tolerance: Option<f64>) -> Option<String> {
    let samples = steps.iter().enumerate().map(|(k, &(e, s))| (k, e, s));
    let (count, step, worst) = out_of_balance(samples, tolerance.unwrap_or(0.0))?;
    Some(format!(
        "Warning: nonlinear static case {id}: the reactions do not balance the loads at {count} of {} saved \
         step(s); the worst, step {step}, is off by {worst:.1e} of the case's largest loads and reactions. Do not \
         use its reactions and member forces before the cause is found",
        steps.len()
    ))
}

/// Use the output sample number, even when only some samples needed reactions.
pub fn history_warning(
    id: &str,
    samples: &[(usize, f64, f64)],
    tolerance: f64,
    carried: bool,
) -> Option<String> {
    let (count, step, worst) = out_of_balance(samples.iter().copied(), tolerance)?;
    let advice = if carried {
        "The case carried substeps without balance (see its warning)"
    } else {
        "Do not use its reactions and member forces before the cause is found"
    };
    Some(format!(
        "Warning: history case {id}: the reactions do not balance the loads at {count} of {} checked \
         output sample(s). The worst, step {step}, is off by {worst:.1e} of the case's largest loads \
         and reactions, including inertia. {advice}",
        samples.len()
    ))
}

fn out_of_balance(
    steps: impl Iterator<Item = (usize, f64, f64)> + Clone,
    tolerance: f64,
) -> Option<(usize, usize, f64)> {
    let largest = steps.clone().map(|s| s.2).fold(0.0f64, f64::max);
    let limit = step_limit(tolerance);
    let mut count = 0;
    let mut worst = 0.0;
    let mut step = 0;
    for (k, error, scale) in steps {
        let v = if largest > 0.0 {
            error * (scale / largest)
        } else {
            error
        };
        let v = if v.is_nan() { f64::INFINITY } else { v };
        if v > limit {
            count += 1;
            if v >= worst {
                step = k;
                worst = v;
            }
        }
    }
    (count > 0).then_some((count, step, worst))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::results::Equilibrium;

    #[test]
    fn a_history_fault_names_the_actual_sample_and_uses_the_case_scale() {
        let mut samples = [(0, 0.0, 1000.0), (8, 0.5, 1e-7), (19, 3e-6, 500.0)];
        assert!(history_warning("H", &samples, 1e-5, false).is_none());
        assert!(history_warning("H", &samples, 1e-9, false)
            .unwrap()
            .contains("step 19"));
        samples[2].1 = 0.1;
        let note = history_warning("H", &samples, 1e-5, false).unwrap();
        assert!(note.ends_with("before the cause is found"));
        assert!(history_warning("H", &samples, 1e-5, true)
            .unwrap()
            .ends_with("The case carried substeps without balance (see its warning)"));
        assert!(
            note.contains("history case H:")
                && note.contains("1 of 3 checked")
                && note.contains("step 19")
                && note.contains("5.0e-2")
                && note.contains("including inertia"),
            "{note}"
        );
        assert!(history_warning("H", &[], 0.0, false).is_none());
    }

    /// Saved steps against their case's largest loads and reactions: a step near zero load is not warned of
    /// for the little it leaves, a step out of balance is, so is one that is not a number; a case's own looser
    /// tolerance is allowed for.
    #[test]
    fn a_saved_step_out_of_balance_is_warned_of() {
        // A cycle through zero load: half of almost nothing.
        let cycle = [(2e-9, 1000.0), (0.5, 1e-7), (1e-12, 900.0)];
        assert_eq!(steps_warning("C", &cycle, None), None);
        let broken = [(1e-16, 2000.0), (0.44, 2200.0), (0.2, 2100.0)];
        let note = steps_warning("PUSH", &broken, None).unwrap();
        assert!(
            note.starts_with("Warning: nonlinear static case PUSH: ")
                && note.contains("2 of 3 saved step(s)")
                && note.contains("step 1, is off by 4.4e-1"),
            "{note}"
        );
        for bad in [f64::NAN, -f64::NAN] {
            let note = steps_warning("N", &[(1e-12, 10.0), (bad, 10.0)], None).unwrap();
            assert!(
                note.contains("1 of 2") && note.contains("step 1,"),
                "{note}"
            );
        }
        assert!(steps_warning("N", &[(1e-12, 10.0), (0.0, f64::NAN)], None).is_some());
        // Just either side of the limit, and of a looser tolerance's.
        assert_eq!(steps_warning("T", &[(0.9e-6, 10.0)], None), None);
        assert!(steps_warning("T", &[(1.1e-6, 10.0)], None).is_some());
        assert_eq!(steps_warning("T", &[(0.9e-2, 10.0)], Some(1e-3)), None);
        assert!(steps_warning("T", &[(1.1e-2, 10.0)], Some(1e-3)).is_some());
        // Nothing loaded, and no steps.
        assert_eq!(steps_warning("Z", &[(0.0, 0.0)], None), None);
        assert_eq!(steps_warning("Z", &[], None), None);
    }

    #[test]
    fn reported_limit_is_written_only_above_one_in_a_million_and_judges_is_ok() {
        assert_eq!(reported_limit(None), None);
        assert_eq!(reported_limit(Some(0.0)), None);
        assert_eq!(reported_limit(Some(1e-8)), None);
        assert_eq!(reported_limit(Some(1e-7)), None);
        assert_eq!(reported_limit(Some(1e-5)), Some(1e-4));

        let mut eq = Equilibrium {
            applied: [0.0; 6],
            reactions: [0.0; 6],
            relative_error: 2.26e-6,
            residual: 2.26e-6,
            error_beyond_roundoff: 2.26e-6,
            residual_beyond_roundoff: 1.47e-6,
            amplification: 1.0,
            limit: None,
            scale: 1.0,
        };
        assert!(!eq.is_ok());
        assert!(!serde_json::to_string(&eq).unwrap().contains("\"limit\""));

        eq.limit = reported_limit(Some(1e-5));
        assert!(eq.is_ok());
        assert!(serde_json::to_string(&eq)
            .unwrap()
            .contains("\"limit\":0.0001"));

        eq.error_beyond_roundoff = 2e-4;
        assert!(!eq.is_ok());
        eq.error_beyond_roundoff = f64::NAN;
        assert!(!eq.is_ok());
    }

    #[test]
    fn beyond_roundoff_judges_internal_joint_residual_too() {
        let mut eq = Equilibrium {
            applied: [0.0; 6],
            reactions: [0.0; 6],
            relative_error: 5.1e-5,
            residual: 2.6e-4,
            error_beyond_roundoff: 5.1e-5,
            residual_beyond_roundoff: 2.6e-4,
            amplification: 1.0,
            limit: Some(1e-4),
            scale: 100.0,
        };
        // Global sum alone (5.1e-5) is under 1e-4, but the internal joint residual (2.6e-4) is over.
        let worst = beyond_roundoff(eq.error_beyond_roundoff, eq.residual_beyond_roundoff);
        assert_eq!(worst, 2.6e-4);
        assert!(history_warning("H", &[(10, worst, eq.scale)], 1e-5, false).is_some());
        assert!(steps_warning("P", &[(worst, eq.scale)], Some(1e-5)).is_some());

        eq.residual_beyond_roundoff = f64::NAN;
        assert!(beyond_roundoff(eq.error_beyond_roundoff, eq.residual_beyond_roundoff).is_nan());
    }

    fn check(loads: &Balance, reactions: &Balance) -> f64 {
        let s = Scales::new(&[loads, reactions]);
        relative_error(&[(1.0, loads), (1.0, reactions)], &s)
    }

    /// A torque at the top of a 3 m column far from the origin, held at its base by the same torque, with
    /// the base forces' round-off.
    #[test]
    fn a_moment_held_by_a_moment_is_balanced_far_from_the_origin() {
        let c = [4.0e5, 9.0e6, 1.5];
        let mut loads = Balance::new(c);
        loads.add([4.0e5, 9.0e6, 3.0], &[0.0, 0.0, 0.0, 0.0, 0.0, 50.0]);
        let mut reactions = Balance::new(c);
        reactions.add([4.0e5, 9.0e6, 0.0], &[1e-14, -2e-14, 0.0, 0.0, 0.0, -50.0]);
        let e = check(&loads, &reactions);
        assert!(e < 1e-12, "{e:e}");
    }

    /// Two opposite forces 6 m apart (a couple), held by two opposite support forces 4 m apart.
    #[test]
    fn a_couple_is_balanced_and_a_lost_part_of_it_is_not() {
        let c = [3.0, 2.0, 1.5];
        let mut loads = Balance::new(c);
        loads.add([0.0, 0.0, 3.0], &[0.0, 10.0, 0.0, 0.0, 0.0, 0.0]);
        loads.add([6.0, 0.0, 3.0], &[0.0, -10.0, 0.0, 0.0, 0.0, 0.0]);
        let mut reactions = Balance::new(c);
        reactions.add([1.0, 0.0, 0.0], &[0.0, -15.0, 0.0, 0.0, 0.0, 0.0]);
        reactions.add([5.0, 0.0, 0.0], &[0.0, 15.0, 0.0, 0.0, 0.0, 0.0]);
        assert!(check(&loads, &reactions) < 1e-15);
        // A thousandth of a support force lost: the moment no longer balances.
        let mut short = Balance::new(c);
        short.add([1.0, 0.0, 0.0], &[0.0, -15.0, 0.0, 0.0, 0.0, 0.0]);
        short.add([5.0, 0.0, 0.0], &[0.0, 14.985, 0.0, 0.0, 0.0, 0.0]);
        let e = check(&loads, &short);
        assert!(e > 1e4 * Equilibrium::TOLERANCE, "{e:e}");
    }

    /// A load not matched by the reactions is flagged at the size of what is lost.
    #[test]
    fn a_lost_load_is_flagged() {
        let c = [10.0, 5.0, 6.0];
        let mut loads = Balance::new(c);
        for x in [0.0, 5.0, 10.0, 15.0, 20.0] {
            loads.add([x, 5.0, 12.0], &[0.0, 0.0, -100.0, 0.0, 0.0, 0.0]);
        }
        let mut reactions = Balance::new(c);
        for x in [0.0, 20.0] {
            // 1e-6 of the load missing from the reactions.
            reactions.add(
                [x, 5.0, 0.0],
                &[0.0, 0.0, 250.0 * (1.0 - 1e-6), 0.0, 0.0, 0.0],
            );
        }
        let e = check(&loads, &reactions);
        assert!(e > 1e-7 && e < 1e-6, "{e:e}");
    }

    /// Terms that are zero (joints far away with nothing on them) do not make the scales larger.
    #[test]
    fn terms_that_are_zero_do_not_count() {
        let c = [0.0; 3];
        let mut a = Balance::new(c);
        a.add([1.0, 0.0, 0.0], &[0.0, 0.0, -10.0, 0.0, 0.0, 0.0]);
        let mut b = a;
        b.add([5.0e5, 0.0, 0.0], &[0.0; 6]);
        let (sa, sb) = (Scales::new(&[&a]), Scales::new(&[&b]));
        assert_eq!((sa.force, sa.moment), (sb.force, sb.moment));
        assert_eq!((sa.force, sa.moment), (20.0, 20.0));
    }

    #[test]
    fn nothing_loaded_is_balanced_and_not_a_number_fails() {
        let mut none = Balance::new([0.0; 3]);
        none.add([1.0, 0.0, 0.0], &[0.0; 6]);
        assert_eq!(check(&none, &none), 0.0);
        let mut bad = Balance::new([0.0; 3]);
        bad.add([1.0, 0.0, 0.0], &[0.0, 0.0, f64::NAN, 0.0, 0.0, 0.0]);
        assert!(check(&none, &bad).is_nan());
        // A scale that is not a number gives NaN, whatever the unbalance.
        let s = Scales {
            force: f64::NAN,
            moment: 1.0,
        };
        assert!(s.relative(0, 0.0).is_nan());
    }

    #[test]
    fn the_reported_resultant_is_about_the_origin() {
        let mut b = Balance::new([100.0, 0.0, 0.0]);
        b.add([100.0, 0.0, 0.0], &[0.0, 2.0, 0.0, 0.0, 0.0, 1.0]);
        assert_eq!(b.origin, [0.0, 2.0, 0.0, 0.0, 0.0, 201.0]);
        assert_eq!(b.sum, [0.0, 2.0, 0.0, 0.0, 0.0, 1.0]);
        let mut r = Balance::new([100.0, 0.0, 0.0]);
        r.add_resultant(&Resultant {
            frame: 0,
            at: [101.0, 0.0, 0.0],
            force: [0.0, 0.0, -3.0],
            couple: [0.0, 1.5, 0.0],
        });
        assert_eq!(r.origin, [0.0, 0.0, -3.0, 0.0, 303.0 + 1.5, 0.0]);
        assert_eq!(r.sum, [0.0, 0.0, -3.0, 0.0, 3.0 + 1.5, 0.0]);
    }

    #[test]
    fn the_centre_is_the_middle_of_the_points() {
        let c = centre([[0.0, 0.0, 0.0], [6.0, 8.0, 0.0], [3.0, 4.0, 10.0]]);
        assert_eq!(c, [3.0, 4.0, 5.0]);
        assert_eq!(centre([]), [0.0; 3]);
    }

    #[test]
    fn an_element_is_forgiven_only_its_own_round_off() {
        // A bar from (100, 0, 0) to (103, 0, 0) with end forces of 5e6 that balance but for `leak`, the
        // sizes of their terms 1e7 each: a few eps of it is forgiven, a millionth is not.
        let c = Equilibrium::ROUNDOFF;
        for (leak, kept) in [(3.0 * f64::EPSILON, false), (1e-6, true), (1e-9, true)] {
            let mut own = Own::new([100.0, 0.0, 0.0]);
            own.add(
                [100.0, 0.0, 0.0],
                &[-5e6, 0.0, 0.0, 0.0, 0.0, 0.0],
                (1e7, 0.0),
            );
            own.add(
                [103.0, 0.0, 0.0],
                &[5e6 * (1.0 + leak), 0.0, 0.0, 0.0, 0.0, 0.0],
                (1e7, 0.0),
            );
            let f = own.forgiven(c);
            let left = own.sum[0] - f[0];
            assert!(f[0].abs() <= c * 2e7, "{leak}: {f:?}");
            if kept {
                assert!(
                    (left - 5e6 * leak).abs() <= 1e-3 * 5e6 * leak,
                    "{leak}: {left}"
                );
            } else {
                assert_eq!(left, 0.0, "{leak}");
            }
        }
        // A couple left over by a bent element: forgiven only up to its moments' sizes and its forces'
        // sizes times its reach.
        let mut own = Own::new([0.0; 3]);
        own.add([0.0; 3], &[0.0, 1e3, 0.0, 0.0, 0.0, 0.0], (1e3, 0.0));
        own.add(
            [2.0, 0.0, 0.0],
            &[0.0, -1e3, 0.0, 0.0, 0.0, 2e3 + 1e-6],
            (1e3, 2e3),
        );
        let f = own.forgiven(c);
        assert!((f[5] - c * (2e3 + 2e3 * 2.0)).abs() < 1e-24, "{f:?}");
        // NaN is never forgiven, nor anything against an allowance that is not a number.
        let mut own = Own::new([0.0; 3]);
        own.add(
            [0.0; 3],
            &[f64::NAN, 1.0, 0.0, 0.0, 0.0, 0.0],
            (f64::NAN, 0.0),
        );
        assert_eq!(own.forgiven(c)[0], 0.0);
        assert_eq!(own.forgiven(c)[1], 0.0);
        assert_eq!(forgive(1.0, f64::INFINITY), 0.0);
        assert_eq!(forgive(-1.0, 0.5), -0.5);
    }
}
