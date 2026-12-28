//! Simplified rectangular slab element:
//! - Membrane (8-DOF `[u, v]` per corner): Q4 with 1-point selective reduced shear integration
//!   (Q4-SRI, shear evaluated at `(0, 0)`) and the isotropic plane-stress matrix `D_m(E, nu, t)`.
//! - Bending (12-DOF `[w, rx, ry]` per corner, when not Membrane): edge-averaged Hermite-cubic
//!   curvatures with bilinear twist and rotational curvature modes integrated at 2 x 2 Gauss points
//!   with the isotropic Kirchhoff plate matrix `D_b(E, nu, t)`.
//! - Stabilisers:
//!   - Drilling rotation (about the slab normal): at each corner a spring of 0.002 times the slab's
//!     plate bending stiffness `E * t^3 / (12 (1 - nu^2))` (modifiers included) between the corner's
//!     turn and the length-weighted chord turns of the two edges that meet there, as the simplified
//!     wall's (`simplified_wall::add_drilling`), so all six rigid-body motions produce zero force
//!     and moment.
//!   - Out-of-plane zero-energy rotational hourglass modes (`rx = [+1, -1, -1, +1]/2`,
//!     `ry = [+1, +1, -1, -1]/2`): `1e-10 * 0.5 * (D_u + D_v)` per element (rigid-body invariant)
//!     to keep free-edge rotations non-singular without perturbing determinate responses.
//!
//! Corner results `[F11, F22, F12, M11, M22, M12, V13, V23]` (per unit length, positive M = tension
//! at the -3 face, reported in the area's local axes):
//! - `F_uu`, `F_vv`, `F_uv` from `D_m * [eps_u(xi, eta), eps_v(xi, eta), gamma_uv(0, 0)]` at each
//!   corner `(xi, eta) = (+-1, +-1)`.
//! - `M_uu`, `M_vv`, `M_uv` from `-D_b * B_b(xi, eta) * u_bend` at each corner (zero for Membrane).
//! - `V_uw = -(dM_uu/du + dM_uv/dv)`, `V_vw = -(dM_vv/dv + dM_uv/du)` from the bilinear moment
//!   field (zero for Membrane).
//!
//! All values are rotated from the rectangle's edge axes `(e_u, e_v)` to the area's local axes.
//!
//! Local DOFs per corner: `[u, v, w, rx, ry, rz]`.

use crate::axes::{self, Axes, Vec3};
use crate::elements::shell::{modified, ShellMaterial};
use crate::elements::simplified_wall::{add_drilling, drilling_spring};

/// Out-of-plane rotational hourglass stabiliser factor (`1e-10 * D0` per element).
pub const HOURGLASS_STABILISER: f64 = 1.0e-10;

/// 1 / sqrt(3) for 2 x 2 Gauss quadrature.
const GP: f64 = 0.577_350_269_189_625_8;
const GAUSS: [[f64; 2]; 4] = [[-GP, -GP], [GP, -GP], [GP, GP], [-GP, GP]];
const CORNERS: [[f64; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];

const IP_DOF: [usize; 8] = [0, 1, 6, 7, 12, 13, 18, 19];
const OOP_DOF: [usize; 12] = [2, 3, 4, 8, 9, 10, 14, 15, 16, 20, 21, 22];

/// Simplified rectangular slab element.
#[derive(Clone)]
pub struct SimplifiedSlab {
    /// Area local axes (used for reported `ShellResults` and area springs).
    pub axes: Axes,
    /// Orthonormal right-handed axes aligned with the rectangle's edges:
    /// `e_u` along 0->1 (length `b`), `e_v` along 0->3 (length `h`), `e_w = e_u x e_v`.
    edge_axes: Axes,
    b: f64,
    h: f64,
    /// Effective in-plane constitutive matrix `D_m` in edge axes `(e_u, e_v)`.
    d_m: [[f64; 3]; 3],
    /// Effective out-of-plane constitutive matrix `D_b` in edge axes `(e_u, e_v)`;
    /// zero for Membrane sections.
    d_b: [[f64; 3]; 3],
    /// Drilling stabiliser of a corner (`simplified_wall::drilling_spring`).
    k_drill: f64,
    has_plate: bool,
}

impl SimplifiedSlab {
    /// Builds a simplified rectangular slab element from its four counter-clockwise corners `pts`
    /// (in the element plane), area local `axes`, elastic material `mat`, thickness `t`, and
    /// stiffness modifiers `[f11, f22, f12, m11, m22, m12, v13, v23]`.
    pub fn new(
        has_plate: bool,
        pts: &[Vec3],
        axes: Axes,
        mat: ShellMaterial,
        t: f64,
        mods: [f64; 8],
    ) -> Self {
        assert_eq!(pts.len(), 4, "simplified slab requires 4 corners");
        let du_vec = axes::sub(pts[1], pts[0]);
        let dv_vec = axes::sub(pts[3], pts[0]);
        let b = axes::dot(du_vec, du_vec).sqrt();
        let h = axes::dot(dv_vec, dv_vec).sqrt();
        let e_u = axes::scale(du_vec, 1.0 / b);
        let e_v = axes::scale(dv_vec, 1.0 / h);
        let e_w = axes::normalize(axes::cross(e_u, e_v));
        let edge_axes = [e_u, e_v, e_w];

        // Constitutive matrices in area local axes, then rotated to edge axes (e_u, e_v).
        let dm_ax = modified(mat.plane(t), mods[0], mods[1], mods[2]);
        let d_m = rotate_constitutive(&dm_ax, &axes, &edge_axes);
        let plate = mat.plane(t.powi(3) / 12.0);
        let d_b = if has_plate {
            let db_ax = modified(plate, mods[3], mods[4], mods[5]);
            rotate_constitutive(&db_ax, &axes, &edge_axes)
        } else {
            [[0.0; 3]; 3]
        };
        let mean = |d: &[[f64; 3]; 3]| 0.5 * (d[0][0] + d[1][1]);

        Self {
            axes,
            edge_axes,
            b,
            h,
            d_m,
            d_b,
            k_drill: drilling_spring(mean(&d_b), mean(&plate)),
            has_plate,
        }
    }

    /// Q4 membrane strain-displacement matrix `B_q4(xi, eta)` (3 x 8) on `[u0, v0, ..., u3, v3]`.
    fn membrane_b(&self, xi: f64, eta: f64) -> [[f64; 8]; 3] {
        let inv_2b = 0.5 / self.b;
        let inv_2h = 0.5 / self.h;
        let dndu = [
            -(1.0 - eta) * inv_2b,
            (1.0 - eta) * inv_2b,
            (1.0 + eta) * inv_2b,
            -(1.0 + eta) * inv_2b,
        ];
        let dndv = [
            -(1.0 - xi) * inv_2h,
            -(1.0 + xi) * inv_2h,
            (1.0 + xi) * inv_2h,
            (1.0 - xi) * inv_2h,
        ];
        let mut b = [[0.0; 8]; 3];
        for i in 0..4 {
            b[0][2 * i] = dndu[i];
            b[1][2 * i + 1] = dndv[i];
            b[2][2 * i] = dndv[i];
            b[2][2 * i + 1] = dndu[i];
        }
        b
    }

    /// Bending curvature-displacement matrix `B_b(xi, eta)` (3 x 12) on
    /// `[w0, rx0, ry0, ..., w3, rx3, ry3]`.
    fn bending_b(&self, xi: f64, eta: f64) -> [[f64; 12]; 3] {
        let (a, b) = (self.b, self.h);
        let mut bm = [[0.0; 12]; 3];

        // kappa_u = edge-avg Hermite-cubic (-w''_u) + linear-in-v bilinear ry twist.
        let c_wx = 6.0 * xi / (a * a);
        let c_rl = -(1.0 - 3.0 * xi) / a;
        let c_rr = (1.0 + 3.0 * xi) / a;
        bm[0][0] = -0.5 * c_wx;
        bm[0][9] = -0.5 * c_wx;
        bm[0][3] = 0.5 * c_wx;
        bm[0][6] = 0.5 * c_wx;
        bm[0][2] = 0.5 * c_rl + 0.5 * eta / a;
        bm[0][11] = 0.5 * c_rl - 0.5 * eta / a;
        bm[0][5] = 0.5 * c_rr - 0.5 * eta / a;
        bm[0][8] = 0.5 * c_rr + 0.5 * eta / a;

        // kappa_v = edge-avg Hermite-cubic (-w''_v) + linear-in-u bilinear rx twist.
        let c_wy = 6.0 * eta / (b * b);
        let c_xb = (1.0 - 3.0 * eta) / b;
        let c_xt = -(1.0 + 3.0 * eta) / b;
        bm[1][0] = -0.5 * c_wy;
        bm[1][3] = -0.5 * c_wy;
        bm[1][6] = 0.5 * c_wy;
        bm[1][9] = 0.5 * c_wy;
        bm[1][1] = 0.5 * c_xb - 0.5 * xi / b;
        bm[1][4] = 0.5 * c_xb + 0.5 * xi / b;
        bm[1][7] = 0.5 * c_xt - 0.5 * xi / b;
        bm[1][10] = 0.5 * c_xt + 0.5 * xi / b;

        // -2 w_uv: the constant twist of the bilinear w, and the linear part from the slopes' bilinear terms
        // (rx = w_v, ry = -w_u), all with one sign.
        let c_wuv = 2.0 / (a * b);
        bm[2][0] = -c_wuv;
        bm[2][3] = c_wuv;
        bm[2][6] = -c_wuv;
        bm[2][9] = c_wuv;
        bm[2][1] = -0.5 * eta / a;
        bm[2][4] = 0.5 * eta / a;
        bm[2][7] = -0.5 * eta / a;
        bm[2][10] = 0.5 * eta / a;
        bm[2][2] = 0.5 * xi / b;
        bm[2][5] = -0.5 * xi / b;
        bm[2][8] = 0.5 * xi / b;
        bm[2][11] = -0.5 * xi / b;

        bm
    }

    /// Core local 24 x 24 stiffness in edge axes `(e_u, e_v, e_w)` without stabilisers.
    pub fn k_local_core(&self) -> Vec<f64> {
        let mut k = vec![0.0; 24 * 24];
        let weight = 0.25 * self.b * self.h;

        // --- Membrane (Q4-SRI) ---
        let b0 = self.membrane_b(0.0, 0.0);
        for &[xi, eta] in &GAUSS {
            let mut bm = self.membrane_b(xi, eta);
            bm[2] = b0[2];
            for i in 0..8 {
                let gi = IP_DOF[i];
                let d_bi = [
                    self.d_m[0][0] * bm[0][i]
                        + self.d_m[0][1] * bm[1][i]
                        + self.d_m[0][2] * bm[2][i],
                    self.d_m[1][0] * bm[0][i]
                        + self.d_m[1][1] * bm[1][i]
                        + self.d_m[1][2] * bm[2][i],
                    self.d_m[2][0] * bm[0][i]
                        + self.d_m[2][1] * bm[1][i]
                        + self.d_m[2][2] * bm[2][i],
                ];
                for j in 0..8 {
                    let v = (bm[0][j] * d_bi[0] + bm[1][j] * d_bi[1] + bm[2][j] * d_bi[2]) * weight;
                    k[gi * 24 + IP_DOF[j]] += v;
                }
            }
        }

        // --- Bending (2 x 2 Gauss, skipped for Membrane sections) ---
        if self.has_plate {
            for &[xi, eta] in &GAUSS {
                let bb = self.bending_b(xi, eta);
                for i in 0..12 {
                    let gi = OOP_DOF[i];
                    let d_bi = [
                        self.d_b[0][0] * bb[0][i]
                            + self.d_b[0][1] * bb[1][i]
                            + self.d_b[0][2] * bb[2][i],
                        self.d_b[1][0] * bb[0][i]
                            + self.d_b[1][1] * bb[1][i]
                            + self.d_b[1][2] * bb[2][i],
                        self.d_b[2][0] * bb[0][i]
                            + self.d_b[2][1] * bb[1][i]
                            + self.d_b[2][2] * bb[2][i],
                    ];
                    for j in 0..12 {
                        let v =
                            (bb[0][j] * d_bi[0] + bb[1][j] * d_bi[1] + bb[2][j] * d_bi[2]) * weight;
                        k[gi * 24 + OOP_DOF[j]] += v;
                    }
                }
            }
        }

        k
    }

    /// Local 24 x 24 stiffness in edge axes `(e_u, e_v, e_w)`, including the drilling and
    /// out-of-plane hourglass stabilisers.
    pub fn k_local(&self) -> Vec<f64> {
        let mut k = self.k_local_core();
        add_drilling(&mut k, self.b, self.h, self.k_drill);

        // Out-of-plane zero-energy rotational hourglass stabiliser:
        // h_rx = [+1, -1, -1, +1] / 2 on rx, h_ry = [+1, +1, -1, -1] / 2 on ry.
        if self.has_plate {
            let k_ze = HOURGLASS_STABILISER * 0.5 * (self.d_b[0][0] + self.d_b[1][1]);
            if k_ze > 0.0 {
                let h_rx = [(3, 0.5), (9, -0.5), (15, -0.5), (21, 0.5)];
                let h_ry = [(4, 0.5), (10, 0.5), (16, -0.5), (22, -0.5)];
                for mode in [h_rx, h_ry] {
                    for (i, wi) in mode {
                        for (j, wj) in mode {
                            k[i * 24 + j] += k_ze * wi * wj;
                        }
                    }
                }
            }
        }

        k
    }

    /// Global 24 x 24 stiffness matrix without stabilisers (row-major).
    pub fn k_global_core(&self) -> Vec<f64> {
        self.to_global(&self.k_local_core())
    }

    /// Global 24 x 24 stiffness matrix (row-major).
    pub fn k_global(&self) -> Vec<f64> {
        self.to_global(&self.k_local())
    }

    /// Global joint forces (translations only, one per corner) of a uniform load `q` (global vector
    /// per area): equal quarter-area shares on a rectangle.
    pub fn area_load(&self, q: Vec3) -> Vec<Vec3> {
        let share = 0.25 * self.b * self.h;
        vec![[q[0] * share, q[1] * share, q[2] * share]; 4]
    }

    /// Geometric stiffness (global, 24 x 24) from this element's own membrane forces `[F_uu, F_vv, F_uv]`
    /// evaluated at the 2 x 2 Gauss points: `int grad(N)^T S grad(N) dA` on the three translations.
    pub fn geometric(&self, u_global: &[f64]) -> Vec<f64> {
        let ul = self.to_local(u_global);
        let u8: [f64; 8] = std::array::from_fn(|i| ul[IP_DOF[i]]);
        let b0 = self.membrane_b(0.0, 0.0);
        let gam_uv: f64 = b0[2].iter().zip(&u8).map(|(a, b)| a * b).sum();

        let (b, h) = (self.b, self.h);
        let det = 0.25 * b * h;
        let mut k = vec![0.0; 24 * 24];

        for &[xi, eta] in &GAUSS {
            let bm = self.membrane_b(xi, eta);
            let eps_u: f64 = bm[0].iter().zip(&u8).map(|(a, b)| a * b).sum();
            let eps_v: f64 = bm[1].iter().zip(&u8).map(|(a, b)| a * b).sum();
            let eps = [eps_u, eps_v, gam_uv];
            let f_uu = mat_vec3(&self.d_m[0], &eps);
            let f_vv = mat_vec3(&self.d_m[1], &eps);
            let f_uv = mat_vec3(&self.d_m[2], &eps);

            let grads: [[f64; 2]; 4] = std::array::from_fn(|a| {
                let cu = CORNERS[a][0];
                let cv = CORNERS[a][1];
                [
                    0.5 * cu * (1.0 + cv * eta) / b,
                    0.5 * cv * (1.0 + cu * xi) / h,
                ]
            });

            for a in 0..4 {
                for bb in 0..4 {
                    let ga = grads[a];
                    let gb = grads[bb];
                    let val = det
                        * (ga[0] * (f_uu * gb[0] + f_uv * gb[1])
                            + ga[1] * (f_uv * gb[0] + f_vv * gb[1]));
                    for c in 0..3 {
                        k[(6 * a + c) * 24 + 6 * bb + c] += val;
                    }
                }
            }
        }

        self.to_global(&k)
    }

    /// Corner forces `[F11, F22, F12, M11, M22, M12, V13, V23]` (per unit length, positive M =
    /// tension at the -3 face, in the area's local axes `self.axes`) from global corner
    /// displacements `u_global` (24 values).
    pub fn corner_forces(&self, u_global: &[f64]) -> Vec<[f64; 8]> {
        let ul = self.to_local(u_global);
        let u8: [f64; 8] = std::array::from_fn(|i| ul[IP_DOF[i]]);
        let u12: [f64; 12] = std::array::from_fn(|i| ul[OOP_DOF[i]]);
        let b0 = self.membrane_b(0.0, 0.0);
        let gam_uv: f64 = b0[2].iter().zip(&u8).map(|(a, b)| a * b).sum();

        // Rotation from edge_axes (e_u, e_v) to area local axes (ax[0], ax[1]):
        // ax[0] = c * e_u + s * e_v, ax[1] = -s * e_u + c * e_v.
        let c = axes::dot(self.axes[0], self.edge_axes[0]);
        let s = axes::dot(self.axes[0], self.edge_axes[1]);
        let rotate_sym = |t_uu: f64, t_vv: f64, t_uv: f64| -> [f64; 3] {
            let c2 = c * c;
            let s2 = s * s;
            let cs = c * s;
            [
                c2 * t_uu + s2 * t_vv + 2.0 * cs * t_uv,
                s2 * t_uu + c2 * t_vv - 2.0 * cs * t_uv,
                -cs * t_uu + cs * t_vv + (c2 - s2) * t_uv,
            ]
        };

        // Precompute corner moments (in edge axes) so transverse shears can use moment equilibrium.
        let mut m_edge = [[0.0; 3]; 4];
        if self.has_plate {
            for (idx, &[xi, eta]) in CORNERS.iter().enumerate() {
                let bb = self.bending_b(xi, eta);
                let kap = [
                    bb[0].iter().zip(&u12).map(|(a, b)| a * b).sum::<f64>(),
                    bb[1].iter().zip(&u12).map(|(a, b)| a * b).sum::<f64>(),
                    bb[2].iter().zip(&u12).map(|(a, b)| a * b).sum::<f64>(),
                ];
                // B_b gives [-w_uu, -w_vv, -2 w_uv]; positive M (tension at -3) is -D_b * kappa.
                m_edge[idx] = [
                    -mat_vec3(&self.d_b[0], &kap),
                    -mat_vec3(&self.d_b[1], &kap),
                    -mat_vec3(&self.d_b[2], &kap),
                ];
            }
        }

        let mut out = Vec::with_capacity(4);
        for (idx, &[xi, eta]) in CORNERS.iter().enumerate() {
            let bm = self.membrane_b(xi, eta);
            let eps = [
                bm[0].iter().zip(&u8).map(|(a, b)| a * b).sum(),
                bm[1].iter().zip(&u8).map(|(a, b)| a * b).sum(),
                gam_uv,
            ];
            let f_uu = mat_vec3(&self.d_m[0], &eps);
            let f_vv = mat_vec3(&self.d_m[1], &eps);
            let f_uv = mat_vec3(&self.d_m[2], &eps);
            let [f11, f22, f12] = rotate_sym(f_uu, f_vv, f_uv);

            let (m11, m22, m12, v13, v23) = if self.has_plate {
                let [m_uu, m_vv, m_uv] = m_edge[idx];
                let [m11, m22, m12] = rotate_sym(m_uu, m_vv, m_uv);
                // Bilinear moment derivatives along edge axes at this corner:
                // dM/du along the bottom (eta=-1) or top (eta=+1) edge; dM/dv along left or right.
                let (dm_uu_du, dm_uv_du) = if eta < 0.0 {
                    (
                        (m_edge[1][0] - m_edge[0][0]) / self.b,
                        (m_edge[1][2] - m_edge[0][2]) / self.b,
                    )
                } else {
                    (
                        (m_edge[2][0] - m_edge[3][0]) / self.b,
                        (m_edge[2][2] - m_edge[3][2]) / self.b,
                    )
                };
                let (dm_vv_dv, dm_uv_dv) = if xi < 0.0 {
                    (
                        (m_edge[3][1] - m_edge[0][1]) / self.h,
                        (m_edge[3][2] - m_edge[0][2]) / self.h,
                    )
                } else {
                    (
                        (m_edge[2][1] - m_edge[1][1]) / self.h,
                        (m_edge[2][2] - m_edge[1][2]) / self.h,
                    )
                };
                let v_uw = -(dm_uu_du + dm_uv_dv);
                let v_vw = -(dm_vv_dv + dm_uv_du);
                let v13 = c * v_uw + s * v_vw;
                let v23 = -s * v_uw + c * v_vw;
                (m11, m22, m12, v13, v23)
            } else {
                (0.0, 0.0, 0.0, 0.0, 0.0)
            };

            out.push([f11, f22, f12, m11, m22, m12, v13, v23]);
        }
        out
    }

    /// T^T k T for a local 24 x 24 matrix in `edge_axes`.
    fn to_global(&self, k_local: &[f64]) -> Vec<f64> {
        let r = &self.edge_axes;
        let n = 24;
        let blocks = 8;
        let mut kt = vec![0.0; n * n];
        for i in 0..n {
            for bj in 0..blocks {
                for c in 0..3 {
                    kt[i * n + 3 * bj + c] =
                        (0..3).map(|m| k_local[i * n + 3 * bj + m] * r[m][c]).sum();
                }
            }
        }
        let mut out = vec![0.0; n * n];
        for bi in 0..blocks {
            for c in 0..3 {
                for j in 0..n {
                    out[(3 * bi + c) * n + j] =
                        (0..3).map(|m| r[m][c] * kt[(3 * bi + m) * n + j]).sum();
                }
            }
        }
        out
    }

    /// Global displacements (24) -> local displacements in `edge_axes` (24).
    fn to_local(&self, u: &[f64]) -> [f64; 24] {
        let mut l = [0.0; 24];
        for b in 0..8 {
            for r in 0..3 {
                l[3 * b + r] = (0..3).map(|c| self.edge_axes[r][c] * u[3 * b + c]).sum();
            }
        }
        l
    }
}

fn mat_vec3(row: &[f64; 3], v: &[f64; 3]) -> f64 {
    row[0] * v[0] + row[1] * v[1] + row[2] * v[2]
}

/// Rotates a 3 x 3 symmetric constitutive matrix `d_ax` from `axes` `(1, 2)` to `edge_axes` `(u, v)`.
fn rotate_constitutive(d_ax: &[[f64; 3]; 3], axes: &Axes, edge_axes: &Axes) -> [[f64; 3]; 3] {
    let c = axes::dot(axes[0], edge_axes[0]);
    let s = axes::dot(axes[1], edge_axes[0]);
    let t = [
        [c * c, s * s, -c * s],
        [s * s, c * c, c * s],
        [2.0 * c * s, -2.0 * c * s, c * c - s * s],
    ];
    let mut dt = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            dt[i][j] = (0..3).map(|m| d_ax[i][m] * t[m][j]).sum();
        }
    }
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = (0..3).map(|m| t[m][i] * dt[m][j]).sum();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::axes::area_axes;

    fn rigid_modes(p: &[Vec3]) -> Vec<[f64; 24]> {
        let c = [
            p.iter().map(|q| q[0]).sum::<f64>() / 4.0,
            p.iter().map(|q| q[1]).sum::<f64>() / 4.0,
            p.iter().map(|q| q[2]).sum::<f64>() / 4.0,
        ];
        let mut modes = Vec::new();
        for d in 0..3 {
            let mut m = [0.0; 24];
            for a in 0..4 {
                m[6 * a + d] = 1.0;
            }
            modes.push(m);
        }
        for d in 0..3 {
            let mut w = [0.0; 3];
            w[d] = 1.0;
            let mut m = [0.0; 24];
            for a in 0..4 {
                let r = axes::sub(p[a], c);
                let u = axes::cross(w, r);
                m[6 * a..6 * a + 3].copy_from_slice(&u);
                m[6 * a + 3 + d] = 1.0;
            }
            modes.push(m);
        }
        modes
    }

    /// A corner's own drilling stiffness: 0.002 times the plate's `E t^3 / (12 (1 - nu^2))` with its
    /// bending modifiers; a Membrane section keeps a thousandth of the unmodified one.
    #[test]
    fn drilling_spring_of_a_corner_by_hand() {
        let pts = [
            [0.0, 0.0, 0.0],
            [2.0, 0.0, 0.0],
            [2.0, 3.0, 0.0],
            [0.0, 3.0, 0.0],
        ];
        let mat = ShellMaterial::Isotropic { e: 24e6, nu: 0.2 };
        let mut mods = [1.0; 8];
        mods[0] = 0.1;
        mods[3] = 0.25;
        mods[4] = 0.25;
        // 0.002 * 24e6 * 0.2^3 / 12 / 0.96 = 100 / 3.
        for (plate, kc) in [(true, 25.0 / 3.0), (false, 0.1 / 3.0)] {
            let s = SimplifiedSlab::new(plate, &pts, area_axes(&pts, 0.0), mat, 0.2, mods);
            let own = s.k_local()[5 * 24 + 5];
            assert!((own - kc).abs() < 1e-9 * kc, "{own} against {kc}");
        }
    }

    #[test]
    fn rigid_motions_produce_zero_force_with_stabilisers() {
        let cases: &[([Vec3; 4], bool)] = &[
            (
                [
                    [0.0, 0.0, 0.0],
                    [2.0, 0.0, 0.0],
                    [2.0, 3.0, 0.0],
                    [0.0, 3.0, 0.0],
                ],
                true,
            ),
            (
                [
                    [10.0, -5.0, 3.0],
                    [10.0 + 1.8, -5.0 + 2.4, 3.0],
                    [10.0 + 1.8 - 1.6, -5.0 + 2.4 + 1.2, 3.4],
                    [10.0 - 1.6, -5.0 + 1.2, 3.4],
                ],
                true,
            ),
            (
                [
                    [0.0, 0.0, 0.0],
                    [1.5, 0.0, 0.0],
                    [1.5, 3.0, 0.0],
                    [0.0, 3.0, 0.0],
                ],
                false,
            ),
        ];
        let mat = ShellMaterial::Isotropic { e: 30e6, nu: 0.2 };
        for (pts, kind) in cases {
            let ax = area_axes(pts, 0.0);
            let s = SimplifiedSlab::new(*kind, pts, ax, mat, 0.25, [1.0; 8]);
            let kg = s.k_global();
            let kmax = kg.iter().map(|x| x.abs()).fold(0.0, f64::max);
            for (mi, mode) in rigid_modes(pts).iter().enumerate() {
                let mut max_f = 0.0f64;
                for i in 0..24 {
                    let f: f64 = (0..24).map(|j| kg[i * 24 + j] * mode[j]).sum();
                    max_f = max_f.max(f.abs());
                }
                assert!(
                    max_f < 1e-13 * kmax,
                    "rigid mode {mi} leaked {max_f:.3e} (kmax {kmax:.3e})"
                );
            }
            for i in 0..24 {
                for j in 0..24 {
                    assert!(
                        (kg[i * 24 + j] - kg[j * 24 + i]).abs() <= 1e-13 * kmax,
                        "asymmetry at ({i},{j})"
                    );
                }
            }
        }
    }

    /// Displacements of an element at rest in its plane from a deflection's `[w, w_u, w_v]` at its corners.
    fn deflected(pts: &[Vec3; 4], w: impl Fn(f64, f64) -> [f64; 3]) -> Vec<f64> {
        pts.iter()
            .flat_map(|p| {
                let [w, wu, wv] = w(p[0], p[1]);
                [0.0, 0.0, w, wv, -wu, 0.0]
            })
            .collect()
    }

    const CENTRED: [Vec3; 4] = [
        [-1.0, -0.5, 0.0],
        [1.0, -0.5, 0.0],
        [1.0, 0.5, 0.0],
        [-1.0, 0.5, 0.0],
    ];

    /// M12 at every corner for w = uv (twist 2 w_uv = 2), u^2 v and u v^2: of these two the element has the half
    /// that the bilinear part of the slopes carries, 2u of 4u and 2v of 4v, with the sign of the constant twist.
    /// The shears follow from the moments by equilibrium.
    #[test]
    fn corner_twist_of_known_deflections() {
        let (nu, t) = (0.2, 0.2);
        let mat = ShellMaterial::Isotropic { e: 30e6, nu };
        let s = SimplifiedSlab::new(true, &CENTRED, area_axes(&CENTRED, 0.0), mat, t, [1.0; 8]);
        let d = 30e6 * t.powi(3) / (12.0 * (1.0 - nu * nu));
        let d66 = 0.5 * d * (1.0 - nu);
        // For u^2 v: M22 = nu D 2v and M12 = D66 2u, so V13 = 0 and V23 = -(2 nu D + 2 D66).
        let v = -(2.0 * nu * d + 2.0 * d66);
        let uv = deflected(&CENTRED, |u, v| [u * v, v, u]);
        let u2v = deflected(&CENTRED, |u, v| [u * u * v, 2.0 * u * v, u * u]);
        let uv2 = deflected(&CENTRED, |u, v| [u * v * v, v * v, 2.0 * u * v]);
        for (k, p) in CENTRED.iter().enumerate() {
            for (name, w, twist, shears) in [
                ("uv", &uv, 2.0, [0.0, 0.0]),
                ("u2v", &u2v, 2.0 * p[0], [0.0, v]),
                ("uv2", &uv2, 2.0 * p[1], [v, 0.0]),
            ] {
                let c = s.corner_forces(w)[k];
                for (got, hand) in [(c[5], d66 * twist), (c[6], shears[0]), (c[7], shears[1])] {
                    assert!(
                        (got - hand).abs() < 1e-9 * d,
                        "{name}, corner {k}: {got} against {hand}"
                    );
                }
            }
        }
    }

    /// The strain energy of w = u^3 + u^2 v in an orthotropic slab with axis 1 at 30 degrees to the side: twist
    /// and bending share the turned plate matrix's term D16, so the twist's sign counts in the stiffness too.
    #[test]
    fn strain_energy_with_turned_orthotropic_axes_by_hand() {
        let (e1, e2, u12, g12, t) = (20e6, 5e6, 0.15, 3e6, 0.2f64);
        let mat = ShellMaterial::Orthotropic {
            e1,
            e2,
            u12,
            g12,
            g13: g12,
            g23: g12,
        };
        let s = SimplifiedSlab::new(true, &CENTRED, area_axes(&CENTRED, 30.0), mat, t, [1.0; 8]);
        // Plane stress with -u12 / e2 in the flexibility.
        let f = e2 / (e2 - u12 * u12 * e1);
        let (q11, q22, q12, q66) = (e1 * f, e2 * f, u12 * e1 * f, g12);
        let (n, c) = 30.0f64.to_radians().sin_cos();
        let i = t.powi(3) / 12.0;
        let d11 = i * (q11 * c.powi(4) + 2.0 * (q12 + 2.0 * q66) * n * n * c * c + q22 * n.powi(4));
        let d16 =
            i * ((q11 - q12 - 2.0 * q66) * n * c.powi(3) + (q12 - q22 + 2.0 * q66) * n.powi(3) * c);
        let d66 = i
            * ((q11 + q22 - 2.0 * q12 - 2.0 * q66) * n * n * c * c + q66 * (n.powi(4) + c.powi(4)));
        // Curvatures 6u + 2v along u, none along v, and the element's half of the twist, 2u.
        let (iu, iv) = (2.0f64.powi(3) / 12.0, 2.0 / 12.0);
        let hand = d11 * (36.0 * iu + 4.0 * iv) + 2.0 * d16 * 12.0 * iu + d66 * 4.0 * iu;
        let w = deflected(&CENTRED, |u, v| {
            [u.powi(3) + u * u * v, 3.0 * u * u + 2.0 * u * v, u * u]
        });
        let k = s.k_global();
        let energy: f64 = (0..24)
            .flat_map(|r| (0..24).map(move |c| (r, c)))
            .map(|(r, c)| w[r] * k[24 * r + c] * w[c])
            .sum();
        assert!(
            (energy - hand).abs() < 1e-8 * hand,
            "{energy} against {hand}"
        );
    }
}
