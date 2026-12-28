//! Nonprismatic frame members: rigidities that vary along the
//! element. Each stretch runs from a start to an end section: EA, GJ and the shear rigidities G As vary
//! linearly, the n-th root of each bending rigidity EI linearly (n = 1, 2 or 3: linear, parabolic, cubic).
//! The member's stiffness, fixed-end forces and deflections come from integrating its flexibility along it
//! (the cantilever fixed at end i), so they are exact for the given variation.
//!
//! Integration: 12-point Gauss-Legendre on sub-intervals over which the n-th root of each bending
//! rigidity (and each linear rigidity) changes by at most 25 %. 1 / EI(x) = (r0 + r' x)^-n has its pole
//! at least four sub-interval lengths away from each sub-interval then, so 12 points reach round-off.

use super::{distributed_part, LocalLoad};

/// Rigidities at one place: EA, GJ, E I33, E I22, G As2, G As3 (a shear rigidity of 0: no shear
/// deformation in that plane).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rigidity {
    pub ea: f64,
    pub gj: f64,
    pub ei33: f64,
    pub ei22: f64,
    pub gas2: f64,
    pub gas3: f64,
}

/// A stretch from `x0` to `x1` (element coordinates, from end i) with the rigidities `r0` at x0 and `r1`
/// at x1; `n33`, `n22`: the bending variation (1, 2 or 3).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stretch {
    pub x0: f64,
    pub x1: f64,
    pub r0: Rigidity,
    pub r1: Rigidity,
    pub n33: u8,
    pub n22: u8,
}

/// The rigidities of a whole element, stretch by stretch from end i (x = 0) to end j.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Profile {
    pub stretches: Vec<Stretch>,
}

/// 12-point Gauss-Legendre points and weights on [-1, 1].
const GAUSS12: [(f64, f64); 12] = [
    (-0.981_560_634_246_719_3, 0.047_175_336_386_511_83),
    (-0.904_117_256_370_474_9, 0.106_939_325_995_318_4),
    (-0.769_902_674_194_304_7, 0.160_078_328_543_346_2),
    (-0.587_317_954_286_617_4, 0.203_167_426_723_065_9),
    (-0.367_831_498_998_180_2, 0.233_492_536_538_354_8),
    (-0.125_233_408_511_468_9, 0.249_147_045_813_402_8),
    (0.125_233_408_511_468_9, 0.249_147_045_813_402_8),
    (0.367_831_498_998_180_2, 0.233_492_536_538_354_8),
    (0.587_317_954_286_617_4, 0.203_167_426_723_065_9),
    (0.769_902_674_194_304_7, 0.160_078_328_543_346_2),
    (0.904_117_256_370_474_9, 0.106_939_325_995_318_4),
    (0.981_560_634_246_719_3, 0.047_175_336_386_511_83),
];

/// Most a stretch's rigidity (its n-th root for bending) may change over one sub-interval, as a ratio.
const STEP: f64 = 1.25;

impl Stretch {
    /// The rigidities at `x` (clamped to the stretch).
    pub fn at(&self, x: f64) -> Rigidity {
        let t = if self.x1 > self.x0 {
            ((x - self.x0) / (self.x1 - self.x0)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let lin = |a: f64, b: f64| a + t * (b - a);
        let root = |a: f64, b: f64, n: u8| {
            if n <= 1 || a == b {
                lin(a, b)
            } else {
                let p = 1.0 / n as f64;
                lin(a.powf(p), b.powf(p)).powi(n as i32)
            }
        };
        // A shear area that is zero at either end is zero over the whole stretch.
        let shear = |a: f64, b: f64| if a > 0.0 && b > 0.0 { lin(a, b) } else { 0.0 };
        let (a, b) = (&self.r0, &self.r1);
        Rigidity {
            ea: lin(a.ea, b.ea),
            gj: lin(a.gj, b.gj),
            ei33: root(a.ei33, b.ei33, self.n33),
            ei22: root(a.ei22, b.ei22, self.n22),
            gas2: shear(a.gas2, b.gas2),
            gas3: shear(a.gas3, b.gas3),
        }
    }

    /// How many sub-intervals this stretch needs (see the module notes).
    fn parts(&self) -> usize {
        let (a, b) = (&self.r0, &self.r1);
        let ratio = |x: f64, y: f64, n: u8| {
            if x <= 0.0 || y <= 0.0 || x == y {
                1.0
            } else {
                let p = 1.0 / n.max(1) as f64;
                let (x, y) = (x.powf(p), y.powf(p));
                x.max(y) / x.min(y)
            }
        };
        let worst = [
            ratio(a.ea, b.ea, 1),
            ratio(a.gj, b.gj, 1),
            ratio(a.ei33, b.ei33, self.n33),
            ratio(a.ei22, b.ei22, self.n22),
            ratio(a.gas2, b.gas2, 1),
            ratio(a.gas3, b.gas3, 1),
        ]
        .into_iter()
        .fold(1.0f64, f64::max);
        if worst <= 1.0 {
            1
        } else {
            (worst.ln() / STEP.ln()).ceil().max(1.0) as usize
        }
    }

    /// The sub-interval ends: graded so that the root changes by the same ratio over each (geometric).
    fn cuts(&self) -> Vec<f64> {
        let n = self.parts();
        if n == 1 {
            return vec![self.x0, self.x1];
        }
        // Grade by the bending root that changes most (the others change less over any cut).
        let (a, b) = (&self.r0, &self.r1);
        let root = |x: f64, k: u8| x.max(1e-300).powf(1.0 / k.max(1) as f64);
        let pick = [
            (root(a.ei33, self.n33), root(b.ei33, self.n33)),
            (root(a.ei22, self.n22), root(b.ei22, self.n22)),
            (a.ea, b.ea),
            (a.gj, b.gj),
        ]
        .into_iter()
        .max_by(|p, q| {
            let r = |(x, y): (f64, f64)| x.max(y) / x.min(y).max(1e-300);
            r(*p).total_cmp(&r(*q))
        })
        .unwrap();
        let (r0, r1) = pick;
        (0..=n)
            .map(|k| {
                if k == 0 {
                    self.x0
                } else if k == n {
                    self.x1
                } else {
                    // r(t) = r0 + t (r1 - r0) reaches r0 (r1 / r0)^(k / n) at this t.
                    let r = r0 * (r1 / r0).powf(k as f64 / n as f64);
                    self.x0 + (r - r0) / (r1 - r0) * (self.x1 - self.x0)
                }
            })
            .collect()
    }
}

impl Profile {
    /// The rigidities at `x` (a point on a stretch boundary takes the stretch starting there).
    pub fn at(&self, x: f64) -> Rigidity {
        let s = self
            .stretches
            .iter()
            .find(|s| x < s.x1)
            .or(self.stretches.last())
            .expect("a profile has stretches");
        s.at(x)
    }

    /// The integral from `a` to `b` of `f(x, rigidities at x)`, with breaks at `extra` too (load
    /// positions: the integrands are piecewise there).
    pub fn integrate<const N: usize>(
        &self,
        a: f64,
        b: f64,
        extra: &[f64],
        f: impl Fn(f64, &Rigidity) -> [f64; N],
    ) -> [f64; N] {
        let mut sum = [0.0; N];
        if b <= a {
            return sum;
        }
        for s in &self.stretches {
            let (lo, hi) = (s.x0.max(a), s.x1.min(b));
            if hi <= lo {
                continue;
            }
            let mut pts: Vec<f64> = s.cuts().into_iter().filter(|&x| x > lo && x < hi).collect();
            pts.extend(extra.iter().copied().filter(|&x| x > lo && x < hi));
            pts.push(lo);
            pts.push(hi);
            pts.sort_by(|p, q| p.total_cmp(q));
            pts.dedup();
            for w in pts.windows(2) {
                let (mid, half) = ((w[0] + w[1]) / 2.0, (w[1] - w[0]) / 2.0);
                for (g, wt) in GAUSS12 {
                    let x = mid + half * g;
                    let v = f(x, &s.at(x));
                    for k in 0..N {
                        sum[k] += wt * half * v[k];
                    }
                }
            }
        }
        sum
    }

    /// The flexibility at end j of the part from `a` to `b` fixed at `a`: [u1/N, r1/T, the 1-2 plane's
    /// (u2, r3) under (V2, M3) as [fvv, fvm, fmm], the 1-3 plane's (u3, -r2) under (V3, -M2) the same].
    /// `parts`: axial, torsion, shear 1-2, shear 1-3 switched on (a zero switches that part off).
    fn flexibility(&self, a: f64, b: f64, parts: [bool; 4]) -> [f64; 8] {
        let inv = |x: f64| if x > 0.0 { 1.0 / x } else { 0.0 };
        self.integrate(a, b, &[], |x, r| {
            let s = b - x;
            [
                if parts[0] { inv(r.ea) } else { 0.0 },
                if parts[1] { inv(r.gj) } else { 0.0 },
                s * s * inv(r.ei33) + if parts[2] { inv(r.gas2) } else { 0.0 },
                s * inv(r.ei33),
                inv(r.ei33),
                s * s * inv(r.ei22) + if parts[3] { inv(r.gas3) } else { 0.0 },
                s * inv(r.ei22),
                inv(r.ei22),
            ]
        })
    }

    /// Bending and shear in the 1-2 and the 1-3 plane `by` times stiffer everywhere.
    pub(crate) fn stiffen(&mut self, by: [f64; 2]) {
        for s in &mut self.stretches {
            for r in [&mut s.r0, &mut s.r1] {
                r.ei33 *= by[0];
                r.gas2 *= by[0];
                r.ei22 *= by[1];
                r.gas3 *= by[1];
            }
        }
    }

    /// Local stiffness (12 x 12, the frame DOF order) of the part from `x0` to `x0 + l`, from its
    /// integrated flexibility; `parts` as for [`Profile::flexibility`].
    pub fn stiffness(&self, x0: f64, l: f64, parts: [bool; 4]) -> [[f64; 12]; 12] {
        let f = self.flexibility(x0, x0 + l, parts);
        let mut k = [[0.0; 12]; 12];
        for (d, fl) in [(0usize, f[0]), (3, f[1])] {
            if fl > 0.0 {
                let v = 1.0 / fl;
                k[d][d] = v;
                k[d + 6][d + 6] = v;
                k[d][d + 6] = -v;
                k[d + 6][d] = -v;
            }
        }
        // Each plane: the end-j stiffness Kjj = F^-1 on (v, theta) (theta = dv/dx: r3, or -r2), then
        // K = [[R' Kjj R, -R' Kjj], [-Kjj R, Kjj]] with R the rigid motion from end i, [[1, l], [0, 1]].
        for (dofs, sign, fvv, fvm, fmm) in [
            ([1usize, 5, 7, 11], 1.0, f[2], f[3], f[4]),
            ([2, 4, 8, 10], -1.0, f[5], f[6], f[7]),
        ] {
            let det = fvv * fmm - fvm * fvm;
            if !(det > 0.0) {
                continue;
            }
            let kjj = [[fmm / det, -fvm / det], [-fvm / det, fvv / det]];
            let r = [[1.0, l], [0.0, 1.0]];
            let mut full = [[0.0; 4]; 4];
            for p in 0..2 {
                for q in 0..2 {
                    // Kjj R and R' Kjj R.
                    let kr: f64 = (0..2).map(|m| kjj[p][m] * r[m][q]).sum();
                    full[2 + p][q] = -kr;
                    full[q][2 + p] = -kr;
                    full[2 + p][2 + q] = kjj[p][q];
                    full[p][q] = (0..2)
                        .map(|m| (0..2).map(|n| r[m][p] * kjj[m][n] * r[n][q]).sum::<f64>())
                        .sum();
                }
            }
            // theta = sign * r: the rotation DOFs (index 1 and 3) change sign with it.
            let s = [1.0, sign, 1.0, sign];
            for p in 0..4 {
                for q in 0..4 {
                    k[dofs[p]][dofs[q]] = s[p] * s[q] * full[p][q];
                }
            }
        }
        k
    }

    /// Fixed-end forces (forces the two fixed ends apply to the part from `x0` to `x0 + l`) of member
    /// loads measured from `x0`; `parts` as for [`Profile::flexibility`]. The cantilever's tip movement under
    /// the loads by virtual work, the end-j forces that undo it, end i by statics.
    pub fn fixed_end_forces(
        &self,
        x0: f64,
        l: f64,
        loads: &[LocalLoad],
        parts: [bool; 4],
    ) -> [f64; 12] {
        let inv = |x: f64| if x > 0.0 { 1.0 / x } else { 0.0 };
        let breaks: Vec<f64> = loads
            .iter()
            .flat_map(|ld| match *ld {
                LocalLoad::Point { at, .. } => [at, at],
                LocalLoad::Distributed { from, to, .. } => [from, to],
            })
            .map(|x| x0 + x)
            .collect();
        // Beyond s (local, from x0): the resultant and its moment about s of the loads in direction d.
        let beyond = |d: usize, s: f64| -> (f64, f64) {
            let (mut v, mut m) = (0.0, 0.0);
            for ld in loads {
                match *ld {
                    LocalLoad::Point { dir, p, at } if dir == d && at > s => {
                        v += p;
                        m += p * (at - s);
                    }
                    LocalLoad::Distributed {
                        dir,
                        w1,
                        w2,
                        from,
                        to,
                    } if dir == d => {
                        let (r, m0) = distributed_part(w1, w2, from, to, s, l);
                        v += r;
                        m += m0 - s * r;
                    }
                    _ => {}
                }
            }
            (v, m)
        };
        // Tip movement [u1, u2, r3, u3, -r2] of the cantilever (fixed at x0) under the loads.
        let tip = self.integrate(x0, x0 + l, &breaks, |x, r| {
            let s = x - x0;
            let (n, _) = beyond(0, s);
            let (v2, m2) = beyond(1, s);
            let (v3, m3) = beyond(2, s);
            [
                if parts[0] { n * inv(r.ea) } else { 0.0 },
                m2 * (l - s) * inv(r.ei33) + if parts[2] { v2 * inv(r.gas2) } else { 0.0 },
                m2 * inv(r.ei33),
                m3 * (l - s) * inv(r.ei22) + if parts[3] { v3 * inv(r.gas3) } else { 0.0 },
                m3 * inv(r.ei22),
            ]
        });
        let k = self.stiffness(x0, l, parts);
        let mut f = [0.0; 12];
        // End j: f_j = -Kjj delta (delta in local DOFs at j: u1, u2, u3, r1, r2, r3).
        let delta = [tip[0], tip[1], tip[3], 0.0, -tip[4], tip[2]];
        for a in 0..6 {
            f[6 + a] = -(0..6).map(|b| k[6 + a][6 + b] * delta[b]).sum::<f64>();
        }
        // End i by statics: forces, then moments about end i.
        let total = |d: usize| beyond(d, 0.0);
        // A force right at end i is beyond no cut, and goes to that end whole.
        let at_start = |d: usize| -> f64 {
            loads
                .iter()
                .map(|ld| match *ld {
                    LocalLoad::Point { dir, p, at } if dir == d && at <= 0.0 => p,
                    _ => 0.0,
                })
                .fold(0.0, |a, b| a + b)
        };
        for d in 0..3 {
            f[d] = -f[6 + d] - total(d).0 - at_start(d);
        }
        f[3] = -f[9];
        // About +3: a local-2 force at s gives s F2; about +2: a local-3 force at s gives -s F3.
        f[5] = -f[11] - l * f[7] - total(1).1;
        f[4] = -f[10] + l * f[8] + total(2).1;
        f
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prismatic(l: f64, r: Rigidity) -> Profile {
        Profile {
            stretches: vec![Stretch {
                x0: 0.0,
                x1: l,
                r0: r,
                r1: r,
                n33: 1,
                n22: 1,
            }],
        }
    }

    const R: Rigidity = Rigidity {
        ea: 6.0e6,
        gj: 5.7e4,
        ei33: 3.2e5,
        ei22: 4.5e4,
        gas2: 2.08e6,
        gas3: 2.08e6,
    };

    #[test]
    fn a_prismatic_profile_gives_the_closed_form_stiffness() {
        let l = 3.7;
        let p = crate::elements::Props {
            kind: crate::model::FrameKind::Frame,
            e: 1.0,
            g: 1.0,
            a: R.ea,
            i22: R.ei22,
            i33: R.ei33,
            j: R.gj,
            as2: R.gas2,
            as3: R.gas3,
            l,
            ri: 0.0,
            rj: 0.0,
            ri3: 0.0,
            rj3: 0.0,
            oi: 0.0,
            oj: 0.0,
            pd: 0.0,
            geometric_stiffness: crate::elements::FrameGeometric::Consistent,
            profile: None,
            x0: 0.0,
        };
        let closed = crate::elements::frame::local_stiffness(&p);
        let ours = prismatic(l, R).stiffness(0.0, l, [true; 4]);
        for a in 0..12 {
            for b in 0..12 {
                let scale = closed[a][a].abs().max(closed[b][b].abs()).sqrt().powi(2);
                assert!(
                    (closed[a][b] - ours[a][b]).abs() <= 1e-11 * scale,
                    "{a} {b}: {} vs {}",
                    closed[a][b],
                    ours[a][b]
                );
            }
        }
        // Fixed-end forces of a point load, a partial trapezoid and an axial load, in both planes.
        let loads = [
            LocalLoad::Point {
                dir: 1,
                p: -12.0,
                at: 1.1,
            },
            LocalLoad::Distributed {
                dir: 2,
                w1: 3.0,
                w2: -5.0,
                from: 0.4,
                to: 2.9,
            },
            LocalLoad::Distributed {
                dir: 0,
                w1: 2.0,
                w2: 2.0,
                from: 0.0,
                to: l,
            },
        ];
        let closed = crate::elements::frame::fixed_end_forces(&p, &loads);
        let ours = prismatic(l, R).fixed_end_forces(0.0, l, &loads, [true; 4]);
        for a in 0..12 {
            assert!(
                (closed[a] - ours[a]).abs() <= 1e-10 * 30.0,
                "{a}: {} vs {}",
                closed[a],
                ours[a]
            );
        }
    }

    #[test]
    fn a_strong_taper_integrates_to_the_closed_form() {
        // EI = (5 - x)^3 from 125 to 1 over 4: the integral of 1 / EI is [1 / (2 (5 - x)^2)] from 0 to 4,
        // 1/2 - 1/50 = 0.48.
        let r0 = Rigidity { ei33: 125.0, ..R };
        let r1 = Rigidity { ei33: 1.0, ..R };
        let p = Profile {
            stretches: vec![Stretch {
                x0: 0.0,
                x1: 4.0,
                r0,
                r1,
                n33: 3,
                n22: 1,
            }],
        };
        let [got] = p.integrate(0.0, 4.0, &[], |_, r| [1.0 / r.ei33]);
        let want = 0.5 - 1.0 / 50.0;
        assert!((got - want).abs() <= 1e-14 * want, "{got} vs {want}");
    }
}
