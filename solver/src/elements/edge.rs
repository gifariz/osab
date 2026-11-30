//! Edge constraint: a joint lying on an edge of a shell element (between its two corners) tied to that
//! edge (rule found in the Phase 3b probe, docs/phases/PHASE3B_PLAN.md, *Probe findings, 2a*).
//!
//! The tie is three hidden line elements per tied joint M on edge a-b: Euler beams a-M and M-b and,
//! subtracted, a beam a-b. The result costs no energy when M moves the way a beam along the edge would
//! (cubic Hermite interpolation of the transverse displacements and rotations, linear along the edge and
//! in twist) and stiffly resists any other motion of M ("flexible interpolation", docs/SOURCES.md).
//! The beams take their section from the element whose edge it is, with W = element area / edge length:
//! A = t W, I = t W^3 / 12 in the shell's plane, I = W t^3 / 12 out of it, torsion E * 16.65 W t^3, all
//! with the element's E (no Poisson's ratio, no shear deformation). A Membrane element's beams keep only
//! 1e-6 of that out-of-plane bending and about 1e-8 of that torsion (probe m_L, a Membrane floor with an
//! inside corner on columns: the bending factor is sharp, the torsion factor only roughly known).
//! On walls the frame-to-wall joint term is added too (`wall_joint`).
//!
//! A tied joint may lie a little off the edge's line (up to `Model::edge_tie`). The tie is then made at the
//! joint's foot on the line, and the joint is held where a rigid arm from the foot, turning with the
//! edge's own rotation there, puts it: u_m = u_foot + θ_foot × (m - foot), θ_m = θ_foot, with u_foot and
//! θ_foot the edge's interpolated motion. So every rigid motion costs nothing and the tie's forces balance
//! about any point, whatever the offset; built at the joint itself, force times offset would be left over.

use crate::axes::{self, Axes, Vec3};
use crate::dof::NDF;
use crate::elements::{self, Props};
use crate::model::FrameKind;

/// Torsion constant of the constraint beams, as a multiple of W t^3 (measured; with E, not G).
pub const TORSION: f64 = 16.65;

/// Parts of the out-of-plane bending and of the torsion that a Membrane element's constraint beams keep.
pub const MEMBRANE_BENDING: f64 = 1e-6;
pub const MEMBRANE_TORSION: f64 = 1e-8;

/// The shortest beam the tie's stiffness is worked out with, as a part of the edge's length or of the
/// beams' width, whichever is larger (never more than half the edge). A tied joint nearer than that to an
/// end of the edge keeps its place in the interpolation (it still moves freely the way a beam along the
/// edge would there), but any other motion of it is resisted as that of a joint this far from the end. The
/// stiffness of the short beam grows with (width / length)^3: a joint a millimetre from a corner would
/// get a stiffness 1e10 times its neighbours', which costs the solution that many of its 16 digits. At
/// this limit the tie is at most about 1e5 times stiffer than the element in its plane.
pub const SHORTEST: f64 = 0.02;

/// The shortest beam of a tie on an edge of length `edge` of an element of width `w` (see [`SHORTEST`]).
fn shortest(edge: f64, w: f64) -> f64 {
    (SHORTEST * edge.max(w)).min(0.5 * edge)
}

/// Stiffness (18 x 18, row-major) that ties joint `pm` to the edge `pa`-`pb` of a shell element with
/// unit normal `normal`, Young's modulus `e`, thickness `t` and width `w` (element area / edge length);
/// `plate` = false for a Membrane element (out-of-plane parts nearly zero). A joint off the edge's line
/// is tied at its foot on the line through a rigid arm (see the module's notes).
/// DOF order: joint a, joint b, joint m (6 each, global axes).
#[allow(clippy::too_many_arguments)]
pub fn stiffness(
    pa: Vec3,
    pb: Vec3,
    pm: Vec3,
    normal: Vec3,
    e: f64,
    t: f64,
    w: f64,
    plate: bool,
) -> Vec<f64> {
    let ab = axes::sub(pb, pa);
    let foot = axes::add(
        pa,
        axes::scale(ab, axes::dot(axes::sub(pm, pa), ab) / axes::dot(ab, ab)),
    );
    let arm = axes::sub(pm, foot);
    if arm == [0.0; 3] {
        return tie(pa, pb, pm, normal, e, t, w, plate, false);
    }
    on_arm(&tie(pa, pb, foot, normal, e, t, w, plate, false), arm)
}

/// The tie `k` made at the foot (joint 2 of a, b, foot), moved to the joint at `arm` from the foot.
///
/// `k` is Bᵀ S B with B u = u_foot - N [u_a, u_b]: S is its foot block and N = -S⁻¹ K_foot,ab the edge's
/// interpolation at the foot. The joint is to sit at u_foot + θ × arm with θ = N_rot [u_a, u_b], so the
/// tie sees, in place of the foot's translation, u_m - θ × arm = u_m + [arm]× N_rot [u_a, u_b]: that is
/// T u, and the stiffness is Tᵀ k T.
fn on_arm(k: &[f64], arm: Vec3) -> Vec<f64> {
    let n = 3 * NDF;
    let m = 2 * NDF;
    let mut s = [[0.0; NDF]; NDF];
    let mut rhs = [[0.0; 2 * NDF]; NDF];
    for r in 0..NDF {
        for c in 0..NDF {
            s[r][c] = k[(m + r) * n + m + c];
        }
        for c in 0..2 * NDF {
            rhs[r][c] = -k[(m + r) * n + c];
        }
    }
    let interpolation = solve(s, rhs);
    // [arm]× θ = arm × θ, θ the rotation rows of the interpolation.
    let x = [
        [0.0, -arm[2], arm[1]],
        [arm[2], 0.0, -arm[0]],
        [-arm[1], arm[0], 0.0],
    ];
    let mut c = [[0.0; 2 * NDF]; 3];
    for (r, row) in c.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = (0..3).map(|i| x[r][i] * interpolation[3 + i][j]).sum();
        }
    }
    // k T: T is the identity with c added in the foot's translation rows, columns of a and b.
    let mut kt = k.to_vec();
    for a in 0..n {
        for j in 0..2 * NDF {
            kt[a * n + j] += (0..3).map(|i| k[a * n + m + i] * c[i][j]).sum::<f64>();
        }
    }
    let mut out = kt.clone();
    for j in 0..2 * NDF {
        for b in 0..n {
            out[j * n + b] += (0..3).map(|i| c[i][j] * kt[(m + i) * n + b]).sum::<f64>();
        }
    }
    // Symmetric to the last digit.
    for a in 0..n {
        for b in a + 1..n {
            let v = 0.5 * (out[a * n + b] + out[b * n + a]);
            out[a * n + b] = v;
            out[b * n + a] = v;
        }
    }
    out
}

/// [`stiffness`]; with `as_product` always put together as the product a joint near an end of the edge
/// gets ([`short`]), which for any other joint is the three beams' sum again.
#[allow(clippy::too_many_arguments)]
fn tie(
    pa: Vec3,
    pb: Vec3,
    pm: Vec3,
    normal: Vec3,
    e: f64,
    t: f64,
    w: f64,
    plate: bool,
    as_product: bool,
) -> Vec<f64> {
    let (bend, twist) = if plate {
        (1.0, 1.0)
    } else {
        (MEMBRANE_BENDING, MEMBRANE_TORSION)
    };
    let x = axes::normalize(axes::sub(pb, pa));
    let z = axes::normalize(axes::sub(normal, axes::scale(x, axes::dot(normal, x))));
    let y = axes::cross(z, x);
    let ax: Axes = [x, y, z];
    let props = |l: f64| Props {
        kind: FrameKind::Frame,
        e,
        g: e,
        a: t * w,
        i22: bend * w * t.powi(3) / 12.0,
        i33: t * w.powi(3) / 12.0,
        j: twist * TORSION * w * t.powi(3),
        as2: 0.0,
        as3: 0.0,
        l,
        ri: 0.0,
        rj: 0.0,
        ri3: 0.0,
        rj3: 0.0,
        oi: 0.0,
        oj: 0.0,
        pd: 0.0,
        profile: None,
        x0: 0.0,
    };
    let length = |p: Vec3, q: Vec3| {
        let d = axes::sub(q, p);
        axes::dot(d, d).sqrt()
    };
    let (la, lb, lab) = (length(pa, pm), length(pm, pb), length(pa, pb));
    let least = shortest(lab, w);
    if as_product || la < least || lb < least {
        return short(&ax, &props, la, lb, lab, least);
    }
    let beam = |l: f64| axes::mat12_to_global(&ax, &elements::local_stiffness(&props(l)));
    let n = 3 * NDF;
    let mut k = vec![0.0; n * n];
    // Joints 0 = a, 1 = b, 2 = m.
    let mut add = |kb: [[f64; 12]; 12], i: usize, j: usize, s: f64| {
        let at = |r: usize| {
            if r < NDF {
                i * NDF + r
            } else {
                j * NDF + r - NDF
            }
        };
        for r in 0..12 {
            for c in 0..12 {
                k[at(r) * n + at(c)] += s * kb[r][c];
            }
        }
    };
    add(beam(la), 0, 2, 1.0);
    add(beam(lb), 2, 1, 1.0);
    add(beam(lab), 0, 1, -1.0);
    k
}

/// The tie of a joint nearer than `least` (see [`SHORTEST`]) to an end of the edge (`la`, `lb`: its
/// distances to the ends, `lab` the edge's length; `props(l)`: the constraint beam of length l).
///
/// The three beams add up to Bᵀ S B: S is the stiffness at the joint of the two beams that meet there
/// (the edge's ends held), and B u = u_m - N [u_a, u_b] is how far the joint is from where a beam along
/// the edge would put it (N = -S⁻¹ K_ms, the two beams' static interpolation). Here N is taken from the
/// beams as they are, so the joint's free motion is unchanged, and S from beams no shorter than the limit.
fn short(
    ax: &Axes,
    props: &dyn Fn(f64) -> Props,
    la: f64,
    lb: f64,
    lab: f64,
    least: f64,
) -> Vec<f64> {
    // A joint on the end itself interpolates as one a millionth of the edge from it.
    let exact = |l: f64| elements::local_stiffness(&props(l.max(1e-6 * lab)));
    let limited = |l: f64| elements::local_stiffness(&props(l.max(least)));
    // The joint's block of two beams a-m and m-b (local axes), and its coupling to a and b.
    let at_joint = |k1: &[[f64; 12]; 12], k2: &[[f64; 12]; 12]| {
        let mut s = [[0.0; NDF]; NDF];
        for r in 0..NDF {
            for c in 0..NDF {
                s[r][c] = k1[NDF + r][NDF + c] + k2[r][c];
            }
        }
        s
    };
    let (k1, k2) = (exact(la), exact(lb));
    let s = at_joint(&k1, &k2);
    let mut rhs = [[0.0; 2 * NDF]; NDF];
    for r in 0..NDF {
        for c in 0..NDF {
            rhs[r][c] = -k1[NDF + r][c];
            rhs[r][NDF + c] = -k2[r][NDF + c];
        }
    }
    let interpolation = solve(s, rhs);
    let stiff = at_joint(&limited(la), &limited(lb));
    // B over [a, b, m] (local axes), then Bᵀ S B.
    let n = 3 * NDF;
    let mut b = [[0.0; 3 * NDF]; NDF];
    for r in 0..NDF {
        for c in 0..2 * NDF {
            b[r][c] = -interpolation[r][c];
        }
        b[r][2 * NDF + r] = 1.0;
    }
    let mut sb = [[0.0; 3 * NDF]; NDF];
    for r in 0..NDF {
        for c in 0..n {
            sb[r][c] = (0..NDF).map(|m| stiff[r][m] * b[m][c]).sum();
        }
    }
    let mut local = vec![0.0; n * n];
    for r in 0..n {
        for c in 0..n {
            local[r * n + c] = (0..NDF).map(|m| b[m][r] * sb[m][c]).sum();
        }
    }
    // To global axes: every joint's translations and rotations turn with the beam's axes.
    let mut k = vec![0.0; n * n];
    for p in 0..n / 3 {
        for q in 0..n / 3 {
            for a in 0..3 {
                for c in 0..3 {
                    let mut v = 0.0;
                    for i in 0..3 {
                        for j in 0..3 {
                            v += ax[i][a] * local[(3 * p + i) * n + 3 * q + j] * ax[j][c];
                        }
                    }
                    k[(3 * p + a) * n + 3 * q + c] = v;
                }
            }
        }
    }
    k
}

/// Solves S X = R for a symmetric positive definite 6 x 6 S whose terms differ by many orders of
/// magnitude (axial, bending and torsion of a beam): scaled to a unit diagonal, then eliminated with
/// row pivoting.
fn solve(s: [[f64; NDF]; NDF], r: [[f64; 2 * NDF]; NDF]) -> [[f64; 2 * NDF]; NDF] {
    let d: [f64; NDF] = std::array::from_fn(|i| 1.0 / s[i][i].sqrt());
    let mut a = [[0.0; NDF]; NDF];
    let mut x = r;
    for i in 0..NDF {
        for j in 0..NDF {
            a[i][j] = d[i] * s[i][j] * d[j];
        }
        for v in &mut x[i] {
            *v *= d[i];
        }
    }
    for col in 0..NDF {
        let pivot = (col..NDF)
            .max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))
            .expect("a row");
        a.swap(col, pivot);
        x.swap(col, pivot);
        for row in 0..NDF {
            if row == col {
                continue;
            }
            let f = a[row][col] / a[col][col];
            if f == 0.0 {
                continue;
            }
            for j in 0..NDF {
                a[row][j] -= f * a[col][j];
            }
            for j in 0..2 * NDF {
                x[row][j] -= f * x[col][j];
            }
        }
    }
    for i in 0..NDF {
        let f = d[i] / a[i][i];
        for v in &mut x[i] {
            *v *= f;
        }
    }
    x
}

/// Width of the constraint beams: area of the polygon `p` (flat) divided by the length of edge `a`-`b`.
pub fn width(p: &[Vec3], pa: Vec3, pb: Vec3) -> f64 {
    let mut s = [0.0; 3];
    for k in 0..p.len() {
        s = axes::add(s, axes::cross(p[k], p[(k + 1) % p.len()]));
    }
    let area = axes::dot(s, s).sqrt() / 2.0;
    let d = axes::sub(pb, pa);
    area / axes::dot(d, d).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn times(k: &[f64], v: &[f64]) -> Vec<f64> {
        (0..18)
            .map(|r| (0..18).map(|c| k[r * 18 + c] * v[c]).sum())
            .collect()
    }

    /// Floor element 2 x 2, t = 0.2, E = 25e6, joint M at the middle of its edge along +Y (probe case T1).
    fn t1() -> Vec<f64> {
        stiffness(
            [2.0, 0.0, 3.0],
            [2.0, 2.0, 3.0],
            [2.0, 1.0, 3.0],
            [0.0, 0.0, 1.0],
            25e6,
            0.2,
            2.0,
            true,
        )
    }

    #[test]
    fn hanging_joint_block_t1() {
        let k = t1();
        // ux, uy, uz, rx, ry, rz of M (rows 12..18), from the reference probe.
        let want = [8e7, 2e7, 8e5, 266666.666667, 1.332e7, 26666666.666667];
        for (d, w) in want.iter().enumerate() {
            let v = k[(12 + d) * 18 + 12 + d];
            assert!((v - w).abs() < 1e-9 * w, "dof {d}: {v} vs {w}");
        }
    }

    #[test]
    fn rigid_motion_and_beam_interpolation_cost_nothing() {
        let k = t1();
        let scale = k.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        let p = [[2.0, 0.0, 3.0], [2.0, 2.0, 3.0], [2.0, 1.0, 3.0]];
        for d in 0..6 {
            let mut v = vec![0.0; 18];
            for (q, pt) in p.iter().enumerate() {
                if d < 3 {
                    v[6 * q + d] = 1.0;
                } else {
                    let mut e = [0.0; 3];
                    e[d - 3] = 1.0;
                    let r = axes::sub(*pt, p[0]);
                    let u = axes::cross(e, r);
                    v[6 * q..6 * q + 3].copy_from_slice(&u);
                    v[6 * q + d] = 1.0;
                }
            }
            assert!(
                times(&k, &v).iter().all(|f| f.abs() < 1e-9 * scale),
                "rigid mode {d}"
            );
        }
        // Out-of-plane bending field w = y^3 (rx = dw/dy) along the edge: Hermite reproduces it.
        let mut v = vec![0.0; 18];
        for (q, pt) in p.iter().enumerate() {
            let y = pt[1];
            v[6 * q + 2] = y.powi(3);
            v[6 * q + 3] = 3.0 * y * y;
        }
        assert!(times(&k, &v).iter().all(|f| f.abs() < 1e-8 * scale));
        // Any other motion of M is resisted.
        let mut v = vec![0.0; 18];
        v[12 + 2] = 1.0;
        assert!(times(&k, &v)[14] > 1e5);
    }

    /// A joint anywhere but near an end: the product form is the three beams' sum.
    #[test]
    fn the_product_form_is_the_three_beams() {
        for (m, plate) in [(1.0, true), (0.3, true), (1.7, false)] {
            let at = |as_product: bool| {
                tie(
                    [2.0, 0.0, 3.0],
                    [2.0, 2.0, 3.0],
                    [2.0, m, 3.0],
                    [0.0, 0.0, 1.0],
                    25e6,
                    0.2,
                    2.0,
                    plate,
                    as_product,
                )
            };
            let (sum, product) = (at(false), at(true));
            for r in 0..18 {
                for c in 0..18 {
                    let (a, b) = (sum[r * 18 + c], product[r * 18 + c]);
                    // Each term against its own row's and column's size: the terms differ by orders.
                    let scale = (sum[r * 18 + r] * sum[c * 18 + c]).sqrt();
                    assert!(
                        (a - b).abs() <= 1e-9 * scale,
                        "m {m} [{r}][{c}]: {a} vs {b}"
                    );
                }
            }
        }
    }

    /// A joint a millimetre from an end of a 2 m edge: it still moves freely with the edge there, and its
    /// stiffness against any other motion is that of a joint at the limit, not 1e9 times more.
    #[test]
    fn a_joint_next_to_an_end_keeps_its_place_and_a_bounded_stiffness() {
        let p = [[2.0, 0.0, 3.0], [2.0, 2.0, 3.0], [2.0, 0.001, 3.0]];
        let at = |m: Vec3| stiffness(p[0], p[1], m, [0.0, 0.0, 1.0], 25e6, 0.2, 2.0, true);
        let k = at(p[2]);
        let limit = at([2.0, SHORTEST * 2.0, 3.0]);
        for d in 0..6 {
            let (own, most) = (k[(12 + d) * 18 + 12 + d], limit[(12 + d) * 18 + 12 + d]);
            assert!(
                own > 0.9 * most && own < 1.1 * most,
                "dof {d}: {own} vs {most}"
            );
        }
        let scale = k.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        // Rigid motions.
        for d in 0..6 {
            let mut v = vec![0.0; 18];
            for (q, pt) in p.iter().enumerate() {
                if d < 3 {
                    v[6 * q + d] = 1.0;
                } else {
                    let mut e = [0.0; 3];
                    e[d - 3] = 1.0;
                    let u = axes::cross(e, axes::sub(*pt, p[0]));
                    v[6 * q..6 * q + 3].copy_from_slice(&u);
                    v[6 * q + d] = 1.0;
                }
            }
            assert!(
                times(&k, &v).iter().all(|f| f.abs() < 1e-9 * scale),
                "rigid mode {d}"
            );
        }
        // Bending fields along the edge, out of plane (w = y^3, rx = dw/dy) and in plane (u = y^3,
        // rz = -du/dy), stretching (v = y) and twist (ry = y): the joint at its own place follows.
        let fields: [fn(f64) -> [f64; 6]; 4] = [
            |y| [0.0, 0.0, y.powi(3), 3.0 * y * y, 0.0, 0.0],
            |y| [y.powi(3), 0.0, 0.0, 0.0, 0.0, -3.0 * y * y],
            |y| [0.0, y, 0.0, 0.0, 0.0, 0.0],
            |y| [0.0, 0.0, 0.0, 0.0, y, 0.0],
        ];
        for (i, field) in fields.iter().enumerate() {
            let mut v = vec![0.0; 18];
            for (q, pt) in p.iter().enumerate() {
                v[6 * q..6 * q + 6].copy_from_slice(&field(pt[1]));
            }
            assert!(
                times(&k, &v).iter().all(|f| f.abs() < 1e-8 * scale),
                "field {i}"
            );
        }
        // The joint moved by itself is resisted.
        let mut v = vec![0.0; 18];
        v[12 + 2] = 1.0;
        assert!(times(&k, &v)[14] > 1e5);
    }

    /// Unit rigid motions (3 translations, 3 rotations about the origin) of the joints at `p`.
    fn rigid(p: &[Vec3; 3], d: usize) -> Vec<f64> {
        let mut v = vec![0.0; 18];
        for (q, pt) in p.iter().enumerate() {
            if d < 3 {
                v[6 * q + d] = 1.0;
            } else {
                let mut e = [0.0; 3];
                e[d - 3] = 1.0;
                v[6 * q..6 * q + 3].copy_from_slice(&axes::cross(e, *pt));
                v[6 * q + d] = 1.0;
            }
        }
        v
    }

    /// A joint 0.05 mm off the edge's line (in the plane and out of it), in the middle of the edge and
    /// next to an end, on a plate and a Membrane element: no rigid motion costs anything, while a tie
    /// made at the joint itself leaves force times offset over.
    #[test]
    fn a_joint_off_the_edge_moves_rigidly_with_it() {
        let (pa, pb) = ([2.0, 0.0, 3.0], [2.0, 2.0, 3.0]);
        for along in [1.0, 0.3, 0.001] {
            for off in [[5e-5, 0.0, 0.0], [0.0, 0.0, 5e-5], [-3e-5, 0.0, 4e-5]] {
                for plate in [true, false] {
                    let pm = axes::add([2.0, along, 3.0], off);
                    let k = stiffness(pa, pb, pm, [0.0, 0.0, 1.0], 25e6, 0.2, 2.0, plate);
                    let at_joint = tie(pa, pb, pm, [0.0, 0.0, 1.0], 25e6, 0.2, 2.0, plate, false);
                    let scale = k.iter().fold(0.0f64, |m, v| m.max(v.abs()));
                    let worst = |k: &[f64]| {
                        (0..6)
                            .map(|d| {
                                times(k, &rigid(&[pa, pb, pm], d))
                                    .iter()
                                    .fold(0.0f64, |m, f| m.max(f.abs()))
                            })
                            .fold(0.0f64, f64::max)
                            / scale
                    };
                    let (fixed, old) = (worst(&k), worst(&at_joint));
                    let at = format!("along {along}, off {off:?}, plate {plate}");
                    assert!(fixed < 1e-12, "{at}: {fixed:e}");
                    assert!(old > 1e-7, "{at}: {old:e}");
                    for r in 0..18 {
                        for c in 0..18 {
                            assert_eq!(k[r * 18 + c], k[c * 18 + r], "{at}: [{r}][{c}]");
                        }
                    }
                }
            }
        }
    }

    /// A joint on the edge's line keeps the tie as it was; one just off it gets nearly the same tie.
    #[test]
    fn a_joint_on_the_edge_keeps_its_tie() {
        let (pa, pb, pm) = ([2.0, 0.0, 3.0], [2.0, 2.0, 3.0], [2.0, 1.0, 3.0]);
        let on = stiffness(pa, pb, pm, [0.0, 0.0, 1.0], 25e6, 0.2, 2.0, true);
        assert_eq!(
            on,
            tie(pa, pb, pm, [0.0, 0.0, 1.0], 25e6, 0.2, 2.0, true, false)
        );
        let off = stiffness(
            pa,
            pb,
            [2.00005, 1.0, 3.0],
            [0.0, 0.0, 1.0],
            25e6,
            0.2,
            2.0,
            true,
        );
        for r in 0..18 {
            for c in 0..18 {
                let scale = (on[r * 18 + r] * on[c * 18 + c]).sqrt();
                let (a, b) = (on[r * 18 + c], off[r * 18 + c]);
                assert!((a - b).abs() <= 1e-3 * scale, "[{r}][{c}]: {a} vs {b}");
            }
        }
    }

    #[test]
    fn width_is_area_over_edge_length() {
        let p = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 2.0, 0.0],
            [0.0, 1.4, 0.0],
        ];
        assert!((width(&p, p[1], p[2]) - 1.7).abs() < 1e-12);
    }
}
