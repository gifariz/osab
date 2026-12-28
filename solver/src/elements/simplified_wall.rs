//! Simplified rectangular wall element:
//! - In plane: five uncoupled deformation modes (vertical axial, vertical constant-curvature
//!   bending, constant shear, horizontal axial, horizontal constant-curvature bending) with zero
//!   Poisson coupling between the two orthogonal directions.
//! - Out of plane (when not Membrane): edge-averaged Euler-Bernoulli bending strips in both
//!   directions, constant bilinear-displacement twist, and bilinear rotational curvature modes
//!   with zero Poisson bending coupling (Poisson's ratio enters only through the shear modulus G).
//! - Stabilisers:
//!   - Drilling rotation (about the wall normal): at each corner a spring of 0.002 times the wall's
//!     plate bending stiffness `E * t^3 / 12` (modifiers included, see [`drilling_spring`]) between
//!     the corner's turn and the turn of the two edges that meet there, their chord turns weighted
//!     by the edges' lengths (see [`add_drilling`]), so all six rigid-body motions produce zero
//!     force and moment.
//!   - Out-of-plane zero-energy rotational hourglass modes (`rx = [+1, -1, -1, +1]/2`,
//!     `ry = [+1, +1, -1, -1]/2`): `1e-10 * D0` per element (rigid-body invariant) to keep free-edge
//!     rotations non-singular without perturbing determinate responses.
//!
//! Corner results `[F11, F22, F12, M11, M22, M12, V13, V23]` (per unit length, positive M = tension
//! at the -3 face, reported in the area's local axes):
//! - `F_uu(v) = E_u t (eps_u + v kappa_u)` evaluated at each corner `v = ±h/2`
//! - `F_vv(u) = E_v t (eps_v + u kappa_v)` evaluated at each corner `u = ±b/2`
//! - `F_uv = G_uv t gamma_uv` (constant over the element)
//! - `M_uu`, `M_vv`: exact Euler-Bernoulli end curvatures of the edge-averaged strips plus the
//!   linear variation from the bilinear rotation modes `q_rx`, `q_ry`
//! - `M_uv`: constant bilinear-`w` twist `2 D_uv kappa_uv` plus the linear twist from `q_rx`, `q_ry`
//! - `V_uw = -dM_uu/du`, `V_vw = -dM_vv/dv`: constant strip shears from the two Euler-Bernoulli
//!   strips (zero for Membrane sections).
//!
//! All values are rotated from the rectangle's edge axes `(e_u, e_v)` to the area's local axes.
//!
//! Local DOFs per corner: `[u, v, w, rx, ry, rz]`.

use crate::axes::{self, Axes, Vec3};
use crate::elements::shell::ShellMaterial;

/// Drilling stabiliser factor (of the plate bending stiffness per unit width, at each corner).
pub const DRILLING_STABILISER: f64 = 2.0e-3;
/// Out-of-plane rotational hourglass stabiliser factor (`1e-10 * D0` per element).
pub const HOURGLASS_STABILISER: f64 = 1.0e-10;

/// 1 / sqrt(3) for 2 x 2 Gauss quadrature (geometric stiffness).
const GP: f64 = 0.577_350_269_189_625_8;
const GAUSS: [[f64; 2]; 4] = [[-GP, -GP], [GP, -GP], [GP, GP], [-GP, GP]];
const CORNERS: [[f64; 2]; 4] = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]];

/// Simplified rectangular wall element.
#[derive(Clone)]
pub struct SimplifiedWall {
    /// Area local axes (used for reported `ShellResults` and area springs).
    pub axes: Axes,
    /// Orthonormal right-handed axes aligned with the rectangle's edges:
    /// `e_u` along 0->1 (length `b`), `e_v` along 0->3 (length `h`), `e_w = e_u x e_v`.
    pub(crate) edge_axes: Axes,
    b: f64,
    h: f64,
    /// Effective in-plane rigidities (E * t * modifier, G * t * modifier).
    eu_t: f64,
    ev_t: f64,
    guv_t: f64,
    /// Effective out-of-plane rigidities (E * t^3 / 12 * modifier, G * t^3 / 12 * modifier);
    /// zero for Membrane sections.
    du: f64,
    dv: f64,
    duv: f64,
    /// Drilling stabiliser of a corner ([`drilling_spring`]).
    k_drill: f64,
    has_plate: bool,
}

impl SimplifiedWall {
    pub(crate) fn scale(&mut self, r: f64) {
        for x in [
            &mut self.eu_t,
            &mut self.ev_t,
            &mut self.guv_t,
            &mut self.du,
            &mut self.dv,
            &mut self.duv,
            &mut self.k_drill,
        ] {
            *x *= r
        }
    }

    /// Builds a simplified rectangular wall element from its four counter-clockwise corners `pts`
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
        assert_eq!(pts.len(), 4, "simplified wall requires 4 corners");
        let du_vec = axes::sub(pts[1], pts[0]);
        let dv_vec = axes::sub(pts[3], pts[0]);
        let b = axes::dot(du_vec, du_vec).sqrt();
        let h = axes::dot(dv_vec, dv_vec).sqrt();
        let e_u = axes::scale(du_vec, 1.0 / b);
        let e_v = axes::scale(dv_vec, 1.0 / h);
        let e_w = axes::normalize(axes::cross(e_u, e_v));
        let edge_axes = [e_u, e_v, e_w];

        let (e1, e2, g12) = match mat {
            ShellMaterial::Isotropic { e, nu } => (e, e, e / (2.0 * (1.0 + nu))),
            ShellMaterial::Orthotropic { e1, e2, g12, .. } => (e1, e2, g12),
        };
        // Map local 1/2 material moduli and modifiers onto the rectangle's edges (e_u, e_v).
        let aligned_1 = axes::dot(e_u, axes[0]).abs() >= axes::dot(e_u, axes[1]).abs();
        let (eu, ev, fu, fv, mu, mv) = if aligned_1 {
            (e1, e2, mods[0], mods[1], mods[3], mods[4])
        } else {
            (e2, e1, mods[1], mods[0], mods[4], mods[3])
        };
        let eu_t = eu * t * fu;
        let ev_t = ev * t * fv;
        let guv_t = g12 * t * mods[2];
        let i_unit = t.powi(3) / 12.0;
        let (du, dv, duv) = if has_plate {
            (eu * i_unit * mu, ev * i_unit * mv, g12 * i_unit * mods[5])
        } else {
            (0.0, 0.0, 0.0)
        };

        Self {
            axes,
            edge_axes,
            b,
            h,
            eu_t,
            ev_t,
            guv_t,
            du,
            dv,
            duv,
            k_drill: drilling_spring(0.5 * (du + dv), 0.5 * (e1 + e2) * i_unit),
            has_plate,
        }
    }

    /// The fibers provide axial and bending stiffness along the vertical edges.
    pub(crate) fn remove_vertical(&mut self) {
        if self.edge_axes[0][2].abs() > 0.5 {
            self.eu_t = 0.;
        } else {
            self.ev_t = 0.;
        }
    }

    /// The five in-plane strain-displacement rows (8 DOFs: `[u0, v0, u1, v1, u2, v2, u3, v3]`).
    fn inplane_b(&self) -> [[f64; 8]; 5] {
        let (b, h) = (self.b, self.h);
        let inv_2h = 0.5 / h;
        let inv_2b = 0.5 / b;
        let inv_bh = 1.0 / (b * h);
        [
            // eps_v (vertical axial)
            [0.0, -inv_2h, 0.0, -inv_2h, 0.0, inv_2h, 0.0, inv_2h],
            // kappa_v (vertical constant-curvature bending)
            [0.0, inv_bh, 0.0, -inv_bh, 0.0, inv_bh, 0.0, -inv_bh],
            // gamma_uv (constant shear)
            [
                -inv_2h, -inv_2b, -inv_2h, inv_2b, inv_2h, inv_2b, inv_2h, -inv_2b,
            ],
            // eps_u (horizontal axial)
            [-inv_2b, 0.0, inv_2b, 0.0, inv_2b, 0.0, -inv_2b, 0.0],
            // kappa_u (horizontal constant-curvature bending)
            [inv_bh, 0.0, -inv_bh, 0.0, inv_bh, 0.0, -inv_bh, 0.0],
        ]
    }

    /// Core local 24 x 24 stiffness in edge axes `(e_u, e_v, e_w)` without stabilisers.
    pub fn k_local_core(&self) -> Vec<f64> {
        let mut k = vec![0.0; 24 * 24];
        let (b, h) = (self.b, self.h);

        // --- In-plane 5-mode stiffness ---
        let bs = self.inplane_b();
        let weights = [
            self.ev_t * b * h,
            self.ev_t * b.powi(3) / 12.0 * h,
            self.guv_t * b * h,
            self.eu_t * b * h,
            self.eu_t * h.powi(3) / 12.0 * b,
        ];
        // Map 8 in-plane DOFs to 24-DOF local indices: corner a -> (6a + 0, 6a + 1).
        let ip_dof = [0, 1, 6, 7, 12, 13, 18, 19];
        for (row, &w) in bs.iter().zip(&weights) {
            if w == 0.0 {
                continue;
            }
            for i in 0..8 {
                let gi = ip_dof[i];
                let wi = w * row[i];
                for j in 0..8 {
                    k[gi * 24 + ip_dof[j]] += wi * row[j];
                }
            }
        }

        // --- Out-of-plane 7-mode stiffness ---
        if self.has_plate {
            // Map 12 out-of-plane DOFs [w, rx, ry] per corner to 24-DOF local indices.
            let oop_dof = [2, 3, 4, 8, 9, 10, 14, 15, 16, 20, 21, 22];

            // 1. Vertical edge-averaged Euler-Bernoulli strip (length h, EI = b * dv).
            //    Right-handed edge axes: dw/dv = +rx.
            let mut tv = [[0.0; 12]; 4];
            tv[0][0] = 0.5;
            tv[0][3] = 0.5;
            tv[1][1] = 0.5;
            tv[1][4] = 0.5;
            tv[2][6] = 0.5;
            tv[2][9] = 0.5;
            tv[3][7] = 0.5;
            tv[3][10] = 0.5;
            add_strip(&mut k, &oop_dof, &tv, eb_beam(b * self.dv, h));

            // 2. Horizontal edge-averaged Euler-Bernoulli strip (length b, EI = h * du).
            //    Right-handed edge axes: dw/du = -ry.
            let mut th = [[0.0; 12]; 4];
            th[0][0] = 0.5;
            th[0][9] = 0.5;
            th[1][2] = -0.5;
            th[1][11] = -0.5;
            th[2][3] = 0.5;
            th[2][6] = 0.5;
            th[3][5] = -0.5;
            th[3][8] = -0.5;
            add_strip(&mut k, &oop_dof, &th, eb_beam(h * self.du, b));

            // 3. Constant bilinear-w twist: kappa_uv = (w0 - w1 + w2 - w3) / (b * h).
            let mut qw = [0.0; 12];
            qw[0] = 1.0;
            qw[3] = -1.0;
            qw[6] = 1.0;
            qw[9] = -1.0;
            add_rank1(&mut k, &oop_dof, &qw, 4.0 * self.duv / (b * h));

            // 4. Bilinear rx mode: (dv * b/h + duv * h/b) / 12.
            let mut qrx = [0.0; 12];
            qrx[1] = 1.0;
            qrx[4] = -1.0;
            qrx[7] = 1.0;
            qrx[10] = -1.0;
            add_rank1(
                &mut k,
                &oop_dof,
                &qrx,
                (self.dv * b / h + self.duv * h / b) / 12.0,
            );

            // 5. Bilinear ry mode: (du * h/b + duv * b/h) / 12.
            let mut qry = [0.0; 12];
            qry[2] = 1.0;
            qry[5] = -1.0;
            qry[8] = 1.0;
            qry[11] = -1.0;
            add_rank1(
                &mut k,
                &oop_dof,
                &qry,
                (self.du * h / b + self.duv * b / h) / 12.0,
            );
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
            let k_ze = HOURGLASS_STABILISER * 0.5 * (self.du + self.dv);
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
        let u8 = [ul[0], ul[1], ul[6], ul[7], ul[12], ul[13], ul[18], ul[19]];
        let bs = self.inplane_b();
        let eps_v: f64 = bs[0].iter().zip(&u8).map(|(a, b)| a * b).sum();
        let kap_v: f64 = bs[1].iter().zip(&u8).map(|(a, b)| a * b).sum();
        let gam_uv: f64 = bs[2].iter().zip(&u8).map(|(a, b)| a * b).sum();
        let eps_u: f64 = bs[3].iter().zip(&u8).map(|(a, b)| a * b).sum();
        let kap_u: f64 = bs[4].iter().zip(&u8).map(|(a, b)| a * b).sum();

        let (b, h) = (self.b, self.h);
        let det = 0.25 * b * h;
        let mut k = vec![0.0; 24 * 24];

        for &[xi, eta] in &GAUSS {
            let u_coord = 0.5 * b * xi;
            let v_coord = 0.5 * h * eta;
            let f_uu = self.eu_t * (eps_u + v_coord * kap_u);
            let f_vv = self.ev_t * (eps_v + u_coord * kap_v);
            let f_uv = self.guv_t * gam_uv;

            // Gradients of bilinear shape functions on a b x h rectangle:
            // dN_a/du = (c_u / (2b)) * (1 + c_v * eta), dN_a/dv = (c_v / (2h)) * (1 + c_u * xi).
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
        let u8 = [ul[0], ul[1], ul[6], ul[7], ul[12], ul[13], ul[18], ul[19]];
        let bs = self.inplane_b();
        let eps_v: f64 = bs[0].iter().zip(&u8).map(|(a, b)| a * b).sum();
        let kap_v: f64 = bs[1].iter().zip(&u8).map(|(a, b)| a * b).sum();
        let gam_uv: f64 = bs[2].iter().zip(&u8).map(|(a, b)| a * b).sum();
        let eps_u: f64 = bs[3].iter().zip(&u8).map(|(a, b)| a * b).sum();
        let kap_u: f64 = bs[4].iter().zip(&u8).map(|(a, b)| a * b).sum();

        let (b, h) = (self.b, self.h);
        let f_uv = self.guv_t * gam_uv;

        // Out-of-plane edge-averaged strip quantities (zero for Membrane).
        let (k_vv_b, k_vv_t, v_vw, k_uu_l, k_uu_r, v_uw, k_uv_w, qrx_u, qry_u) = if self.has_plate {
            let w = [ul[2], ul[8], ul[14], ul[20]];
            let rx = [ul[3], ul[9], ul[15], ul[21]];
            let ry = [ul[4], ul[10], ul[16], ul[22]];

            // Vertical strip: dw/dv = +rx.
            let wb = 0.5 * (w[0] + w[1]);
            let phib = 0.5 * (rx[0] + rx[1]);
            let wt = 0.5 * (w[2] + w[3]);
            let phit = 0.5 * (rx[2] + rx[3]);
            let k_vv_b = (-6.0 * wb - 4.0 * h * phib + 6.0 * wt - 2.0 * h * phit) / (h * h);
            let k_vv_t = (6.0 * wb + 2.0 * h * phib - 6.0 * wt + 4.0 * h * phit) / (h * h);
            let v_vw = -self.dv * (k_vv_t - k_vv_b) / h;

            // Horizontal strip: dw/du = -ry.
            let wl = 0.5 * (w[0] + w[3]);
            let phil = -0.5 * (ry[0] + ry[3]);
            let wr = 0.5 * (w[1] + w[2]);
            let phir = -0.5 * (ry[1] + ry[2]);
            let k_uu_l = (-6.0 * wl - 4.0 * b * phil + 6.0 * wr - 2.0 * b * phir) / (b * b);
            let k_uu_r = (6.0 * wl + 2.0 * b * phil - 6.0 * wr + 4.0 * b * phir) / (b * b);
            let v_uw = -self.du * (k_uu_r - k_uu_l) / b;

            let k_uv_w = (w[0] - w[1] + w[2] - w[3]) / (b * h);
            let qrx_u = rx[0] - rx[1] + rx[2] - rx[3];
            let qry_u = ry[0] - ry[1] + ry[2] - ry[3];
            (
                k_vv_b, k_vv_t, v_vw, k_uu_l, k_uu_r, v_uw, k_uv_w, qrx_u, qry_u,
            )
        } else {
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
        };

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

        let mut out = Vec::with_capacity(4);
        for &[xi, eta] in &CORNERS {
            let u_coord = 0.5 * b * xi;
            let v_coord = 0.5 * h * eta;
            let f_uu = self.eu_t * (eps_u + v_coord * kap_u);
            let f_vv = self.ev_t * (eps_v + u_coord * kap_v);
            let [f11, f22, f12] = rotate_sym(f_uu, f_vv, f_uv);

            let (m11, m22, m12, v13, v23) = if self.has_plate {
                let k_vv_edge = if eta < 0.0 { k_vv_b } else { k_vv_t };
                let k_uu_edge = if xi < 0.0 { k_uu_l } else { k_uu_r };
                // Linear variation from bilinear rotation modes:
                // d(rx)/dv = qrx_u * xi / (2h), -d(ry)/du = -qry_u * eta / (2b).
                let m_vv = self.dv * (k_vv_edge + qrx_u * xi / (2.0 * h));
                let m_uu = self.du * (k_uu_edge - qry_u * eta / (2.0 * b));
                // Twist: 2 * D_uv * k_uv_w + D_uv * (d(rx)/du - d(ry)/dv).
                let m_uv =
                    self.duv * (2.0 * k_uv_w + qrx_u * eta / (2.0 * b) - qry_u * xi / (2.0 * h));
                let [m11, m22, m12] = rotate_sym(m_uu, m_vv, m_uv);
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

/// Standard 4 x 4 Euler-Bernoulli beam stiffness matrix for `[v1, phi1, v2, phi2]`.
fn eb_beam(ei: f64, l: f64) -> [[f64; 4]; 4] {
    let c = ei / l.powi(3);
    let l2 = l * l;
    [
        [12.0 * c, 6.0 * l * c, -12.0 * c, 6.0 * l * c],
        [6.0 * l * c, 4.0 * l2 * c, -6.0 * l * c, 2.0 * l2 * c],
        [-12.0 * c, -6.0 * l * c, 12.0 * c, -6.0 * l * c],
        [6.0 * l * c, 2.0 * l2 * c, -6.0 * l * c, 4.0 * l2 * c],
    ]
}

/// The stiffness of a corner's drilling spring: `DRILLING_STABILISER` times the element's own plate
/// bending stiffness per unit width `d` (modifiers included, the mean of its two directions). Where
/// that is nothing or nearly so (Membrane sections), a thousandth of the unmodified plate's `plain`:
/// next to nothing, yet the joints still turn with the edges.
pub(crate) fn drilling_spring(d: f64, plain: f64) -> f64 {
    DRILLING_STABILISER * d.max(1e-3 * plain)
}

/// Adds the drilling stabiliser of a `b x h` rectangle to its 24 x 24 local stiffness `k`: at each
/// corner a spring `kc` between the corner's turn `rz` and the mean of the chord turns of the two
/// edges that meet there, weighted by their lengths,
/// `(b * dv/b - h * du/h) / (b + h) = (dv - du) / (b + h)`, with `dv` the difference of `v` along the
/// edge in `u` and `du` the difference of `u` along the edge in `v`. Zero under rigid-body motion.
pub(crate) fn add_drilling(k: &mut [f64], b: f64, h: f64, kc: f64) {
    if kc <= 0.0 {
        return;
    }
    let w = 1.0 / (b + h);
    // Per corner: the two ends of its edge in u (left, right) and of its edge in v (bottom, top).
    for (c, [l, r], [bot, top]) in [
        (0, [0, 1], [0, 3]),
        (1, [0, 1], [1, 2]),
        (2, [3, 2], [1, 2]),
        (3, [3, 2], [0, 3]),
    ] {
        let mut q = [0.0; 24];
        q[6 * c + 5] = 1.0;
        q[6 * r + 1] -= w;
        q[6 * l + 1] += w;
        q[6 * top] += w;
        q[6 * bot] -= w;
        for i in 0..24 {
            if q[i] == 0.0 {
                continue;
            }
            for j in 0..24 {
                k[i * 24 + j] += kc * q[i] * q[j];
            }
        }
    }
}

/// Adds `T^T K_4 T` into the 24 x 24 local stiffness `k` at `oop_dof`.
fn add_strip(k: &mut [f64], oop_dof: &[usize; 12], t: &[[f64; 12]; 4], k4: [[f64; 4]; 4]) {
    let mut kt = [[0.0; 12]; 4];
    for r in 0..4 {
        for j in 0..12 {
            kt[r][j] = (0..4).map(|m| k4[r][m] * t[m][j]).sum();
        }
    }
    for i in 0..12 {
        let gi = oop_dof[i];
        for j in 0..12 {
            let val: f64 = (0..4).map(|r| t[r][i] * kt[r][j]).sum();
            if val != 0.0 {
                k[gi * 24 + oop_dof[j]] += val;
            }
        }
    }
}

/// Adds `weight * q^T q` into the 24 x 24 local stiffness `k` at `oop_dof`.
fn add_rank1(k: &mut [f64], oop_dof: &[usize; 12], q: &[f64; 12], weight: f64) {
    if weight == 0.0 {
        return;
    }
    for i in 0..12 {
        let wi = weight * q[i];
        if wi == 0.0 {
            continue;
        }
        let gi = oop_dof[i];
        for j in 0..12 {
            if q[j] != 0.0 {
                k[gi * 24 + oop_dof[j]] += wi * q[j];
            }
        }
    }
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

    #[test]
    fn rigid_motions_produce_zero_force_with_stabilisers() {
        // Test vertical wall in XZ, rotated wall in 3D, and Membrane section.
        let cases: &[([Vec3; 4], bool)] = &[
            (
                [
                    [0.0, 0.0, 0.0],
                    [2.0, 0.0, 0.0],
                    [2.0, 0.0, 3.0],
                    [0.0, 0.0, 3.0],
                ],
                true,
            ),
            (
                [
                    [10.0, -5.0, 3.0],
                    [10.0 + 1.8, -5.0 + 2.4, 3.0],
                    [10.0 + 1.8, -5.0 + 2.4, 6.5],
                    [10.0, -5.0, 6.5],
                ],
                true,
            ),
            (
                [
                    [0.0, 0.0, 0.0],
                    [1.5, 0.0, 0.0],
                    [1.5, 0.0, 3.0],
                    [0.0, 0.0, 3.0],
                ],
                false,
            ),
        ];
        let mat = ShellMaterial::Isotropic { e: 30e6, nu: 0.2 };
        for (pts, kind) in cases {
            let ax = area_axes(pts, 0.0);
            let w = SimplifiedWall::new(*kind, pts, ax, mat, 0.25, [1.0; 8]);
            let kg = w.k_global();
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
            // Symmetry check.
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

    /// The drilling spring of a corner by hand: `0.002 E t^3 / 12`, the bending modifiers included,
    /// on its own turn, against the length-weighted chord turns of the two edges that meet there; a
    /// Membrane section keeps a thousandth.
    #[test]
    fn drilling_spring_of_a_corner_by_hand() {
        let (b, h, t, e) = (2.0, 0.5, 0.2, 25e6);
        let pts = [[0.0, 0.0, 0.0], [b, 0.0, 0.0], [b, 0.0, h], [0.0, 0.0, h]];
        let mat = ShellMaterial::Isotropic { e, nu: 0.2 };
        let mut mods = [1.0; 8];
        mods[2] = 0.1;
        mods[3] = 0.6;
        mods[4] = 0.8;
        let w = SimplifiedWall::new(true, &pts, area_axes(&pts, 0.0), mat, t, mods);
        let d: Vec<f64> = w
            .k_local()
            .iter()
            .zip(w.k_local_core())
            .map(|(a, b)| a - b)
            .collect();
        let kc = 0.002 * 0.7 * e * t * t * t / 12.0;
        assert!((kc - 70.0 / 3.0).abs() < 1e-9);
        let m = SimplifiedWall::new(false, &pts, area_axes(&pts, 0.0), mat, t, mods);
        let own = m.k_local()[5 * 24 + 5];
        assert!((own - 0.1 / 3.0).abs() < 1e-12, "{own}");
        // Moments about the normal at the corners from local displacements.
        let turn = |u: &[f64; 24]| -> [f64; 4] {
            std::array::from_fn(|c| (0..24).map(|j| d[(6 * c + 5) * 24 + j] * u[j]).sum())
        };
        let close = |a: [f64; 4], b: [f64; 4]| {
            for (x, y) in a.iter().zip(b) {
                assert!((x - y).abs() < 1e-7 * kc, "{a:?} against {b:?}");
            }
        };
        let mut u = [0.0; 24];
        u[6 * 2 + 5] = 1.0;
        close(turn(&u), [0.0, 0.0, kc, 0.0]);
        // Corner 2 up by 1 mm: the edge 3-2 turns by +1e-3 / b, weight b / (b + h), at its two ends.
        let mut u = [0.0; 24];
        u[6 * 2 + 1] = 1e-3;
        let m = -kc * 1e-3 / (b + h);
        close(turn(&u), [0.0, 0.0, m, m]);
        // Corner 2 along +u by 1 mm: the edge 1-2 turns by -1e-3 / h, weight h / (b + h).
        let mut u = [0.0; 24];
        u[6 * 2] = 1e-3;
        close(turn(&u), [0.0, -m, -m, 0.0]);
    }
}
