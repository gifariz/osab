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

/// A member load's resultant: a force through a point with a couple.
#[derive(Debug, Clone, Copy)]
pub struct Resultant {
    pub at: [f64; 3],
    pub force: [f64; 3],
    pub couple: [f64; 3],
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::results::Equilibrium;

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
}
