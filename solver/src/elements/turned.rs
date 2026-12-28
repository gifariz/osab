//! Corotational kinematics and tangent for one 3D frame element (pure functions, no model or loads).

use crate::geometry::axes::{add, cross, dot, normalize, scale, to_global, to_local, Axes, Vec3};
use crate::geometry::turns::{mat_vec, mul, skew, smallest_turn, vector, Mat3};

/// Turned kinematics of one frame element at a trial or committed state.
#[derive(Debug, Clone, Copy)]
pub struct FrameState {
    /// Turned element axes (rows are unit vectors `e1, e2, e3` in global coordinates).
    pub axes: Axes,
    /// Present chord length between the two ends.
    pub length: f64,
    /// Axial elongation `(2 d0 . du + du . du) / (l + l0)` without cancellation.
    pub stretch: f64,
    /// Relative end rotation vectors in the turned axes.
    pub t_i: Vec3,
    pub t_j: Vec3,
    /// True for a truss member or a frame hinged in both bending planes at both ends: its axes
    /// follow the smallest turn onto the chord and its `G` has no roll term about `e1`.
    pub no_roll: bool,
}

/// Computes the turned axes, present length, stretch and local end rotations from the initial chord
/// `d0 = end_j0 - end_i0`, initial axes `e0`, initial length `l0`, relative end displacement
/// `du = (end_j - end_j0) - (end_i - end_i0)`, and joint rotation matrices `r_i, r_j`.
pub fn state(
    d0: Vec3,
    e0: &Axes,
    l0: f64,
    du: Vec3,
    r_i: &Mat3,
    r_j: &Mat3,
    no_roll: bool,
) -> FrameState {
    let c = add(d0, du);
    let length = dot(c, c).sqrt();
    let e1 = scale(c, 1.0 / length);
    let stretch = (2.0 * dot(d0, du) + dot(du, du)) / (length + l0);
    let axes = if no_roll {
        let rot = smallest_turn(e0[0], e1, e0[2]);
        let e2 = mat_vec(&rot, e0[1]);
        let e3 = mat_vec(&rot, e0[2]);
        [e1, e2, e3]
    } else {
        let side = scale(add(mat_vec(r_i, e0[1]), mat_vec(r_j, e0[1])), 0.5);
        let e3 = normalize(cross(e1, side));
        let e2 = cross(e3, e1);
        [e1, e2, e3]
    };
    let rel = |r: &Mat3| -> Mat3 {
        let r_e0 = [mat_vec(r, e0[0]), mat_vec(r, e0[1]), mat_vec(r, e0[2])];
        std::array::from_fn(|a| std::array::from_fn(|b| dot(axes[a], r_e0[b])))
    };
    FrameState {
        axes,
        length,
        stretch,
        t_i: vector(&rel(r_i)),
        t_j: vector(&rel(r_j)),
        no_roll,
    }
}

/// Local deformation vector `v = [0, 0, 0, t_i, stretch, 0, 0, t_j]`.
pub fn local_v(st: &FrameState) -> [f64; 12] {
    [
        0.0, 0.0, 0.0, st.t_i[0], st.t_i[1], st.t_i[2], st.stretch, 0.0, 0.0, st.t_j[0], st.t_j[1],
        st.t_j[2],
    ]
}

/// Turns axes `g0` by the rotation `E E0^T` that carries `e0` onto `e`.
pub fn turn_axes(e0: &Axes, e: &Axes, g0: &Axes) -> Axes {
    [
        to_global(e, to_local(e0, g0[0])),
        to_global(e, to_local(e0, g0[1])),
        to_global(e, to_local(e0, g0[2])),
    ]
}

/// Global joint displacement vector holding pure deformation only: passed to `Elem::end_forces_at`
/// (which applies `arms::to_ends` itself), it produces local end displacements `local_v(st)`.
pub fn deform_joint_u(st: &FrameState, arms_now: Option<&[Vec3; 2]>) -> [f64; 12] {
    let ti_g = to_global(&st.axes, st.t_i);
    let tj_g = to_global(&st.axes, st.t_j);
    let mut ui = [0.0; 3];
    let mut uj = scale(st.axes[0], st.stretch);
    if let Some([ai, aj]) = arms_now {
        let di = cross(ti_g, *ai);
        let dj = cross(tj_g, *aj);
        for k in 0..3 {
            ui[k] -= di[k];
            uj[k] -= dj[k];
        }
    }
    [
        ui[0], ui[1], ui[2], ti_g[0], ti_g[1], ti_g[2], uj[0], uj[1], uj[2], tj_g[0], tj_g[1],
        tj_g[2],
    ]
}

/// Transforms a general (possibly non-symmetric) 12x12 matrix from local `axes` to global: `E M E^T`
/// on each 3x3 block (where `axes` rows are `e1, e2, e3`).
fn mat12_to_global_general(axes: &Axes, m: &[[f64; 12]; 12]) -> [[f64; 12]; 12] {
    let mut out = [[0.0; 12]; 12];
    for br in 0..4 {
        for bc in 0..4 {
            let mut tmp = [[0.0; 3]; 3];
            for r in 0..3 {
                for c in 0..3 {
                    tmp[r][c] = m[3 * br + r][3 * bc] * axes[0][c]
                        + m[3 * br + r][3 * bc + 1] * axes[1][c]
                        + m[3 * br + r][3 * bc + 2] * axes[2][c];
                }
            }
            for r in 0..3 {
                for c in 0..3 {
                    out[3 * br + r][3 * bc + c] =
                        axes[0][r] * tmp[0][c] + axes[1][r] * tmp[1][c] + axes[2][r] * tmp[2][c];
                }
            }
        }
    }
    out
}

/// Applies `T^T M T` for rigid arms `arms` (no heap allocation), where `T` maps joint DOFs to end
/// DOFs (`u_end = u_joint + theta x arm`).
fn apply_arms_12(m: &[[f64; 12]; 12], arms: &[Vec3; 2]) -> [[f64; 12]; 12] {
    // T = I + S, where S puts -[arm]x in rows (6*k..6*k+3), cols (6*k+3..6*k+6).
    let neg_skew = |e: Vec3| [[0.0, e[2], -e[1]], [-e[2], 0.0, e[0]], [e[1], -e[0], 0.0]];
    let s = [neg_skew(arms[0]), neg_skew(arms[1])];
    // mt = M * T
    let mut mt = *m;
    for r in 0..12 {
        for k in 0..2 {
            let o = 6 * k;
            for c in 0..3 {
                mt[r][o + 3 + c] +=
                    m[r][o] * s[k][0][c] + m[r][o + 1] * s[k][1][c] + m[r][o + 2] * s[k][2][c];
            }
        }
    }
    // out = T^T * mt
    let mut out = mt;
    for k in 0..2 {
        let o = 6 * k;
        for r in 0..3 {
            for c in 0..12 {
                out[o + 3 + r][c] +=
                    s[k][0][r] * mt[o][c] + s[k][1][r] * mt[o + 1][c] + s[k][2][r] * mt[o + 2][c];
            }
        }
    }
    out
}

/// Exact and symmetric 12x12 tangents at the joints (global axes).
///
/// - `k_cond`: condensed local 12x12 stiffness (with `props.pd = N`, `Consistent`).
/// - `f_turn`: local end forces that turn with the element (i.e. `f_total - fef_fixed_dir`).
/// - `f_total`: total local end forces (used for the arm geometric term `[f_end]x [arm now]x`).
/// - `dk_dn_v`: how the end forces change with the axial force: `(k(pd = 1) - k(pd = 0)) v` without releases
///   (`None`: nothing).
/// - `dn_dstretch`: `dN / d(stretch)` (typically `EA / l0`).
/// - `arms_now`: turned rigid arms `R_i arm_i, R_j arm_j` if any.
pub fn tangent(
    st: &FrameState,
    k_cond: &[[f64; 12]; 12],
    f_turn: &[f64; 12],
    f_total: &[f64; 12],
    dk_dn_v: Option<[f64; 12]>,
    dn_dstretch: f64,
    arms_now: Option<&[Vec3; 2]>,
) -> ([[f64; 12]; 12], [[f64; 12]; 12]) {
    let inv_l = 1.0 / st.length;
    let mut g = [[0.0; 12]; 3];
    if !st.no_roll {
        g[0][3] = 0.5;
        g[0][9] = 0.5;
    }
    g[1][2] = inv_l;
    g[1][8] = -inv_l;
    g[2][1] = -inv_l;
    g[2][7] = inv_l;

    // B: dv/du_local (stretch = u_j - u_i; end turns = theta_end - G u_local).
    let mut b = [[0.0; 12]; 12];
    b[6][0] = -1.0;
    b[6][6] = 1.0;
    for a in [3, 9] {
        for r in 0..3 {
            for c in 0..12 {
                b[a + r][c] = -g[r][c];
            }
            b[a + r][a + r] += 1.0;
        }
    }

    // M = k_cond * B + H, where H = -[f_part]x G on each 3-row block of f_turn.
    let mut m = [[0.0; 12]; 12];
    for r in 0..12 {
        for c in 0..12 {
            let mut sum = 0.0;
            for q in 0..12 {
                if b[q][c] != 0.0 {
                    sum += k_cond[r][q] * b[q][c];
                }
            }
            m[r][c] = sum;
        }
    }
    for blk in 0..4 {
        let s = skew([f_turn[3 * blk], f_turn[3 * blk + 1], f_turn[3 * blk + 2]]);
        for r in 0..3 {
            for c in 0..12 {
                m[3 * blk + r][c] -= s[r][0] * g[0][c] + s[r][1] * g[1][c] + s[r][2] * g[2][c];
            }
        }
    }

    let mut exact_loc = m;
    if let Some(dkv) = dk_dn_v {
        for r in 0..12 {
            let v = dkv[r] * dn_dstretch;
            exact_loc[r][0] -= v;
            exact_loc[r][6] += v;
        }
    }

    let mut sym_loc = [[0.0; 12]; 12];
    for r in 0..12 {
        for c in 0..12 {
            sym_loc[r][c] = 0.5 * (m[r][c] + m[c][r]);
        }
    }

    let mut exact = mat12_to_global_general(&st.axes, &exact_loc);
    let mut sym = mat12_to_global_general(&st.axes, &sym_loc);

    if let Some(arms) = arms_now {
        exact = apply_arms_12(&exact, arms);
        sym = apply_arms_12(&sym, arms);
        for end in 0..2 {
            let f_end = to_global(
                &st.axes,
                [f_total[6 * end], f_total[6 * end + 1], f_total[6 * end + 2]],
            );
            let arm_geo = mul(&skew(f_end), &skew(arms[end]));
            let o = 6 * end + 3;
            for r in 0..3 {
                for c in 0..3 {
                    exact[o + r][o + c] += arm_geo[r][c];
                    sym[o + r][o + c] += 0.5 * (arm_geo[r][c] + arm_geo[c][r]);
                }
            }
        }
    }

    (exact, sym)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::elements::{frame, FrameGeometric, Props};
    use crate::geometry::{arms as g_arms, axes as g_axes, turns};
    use crate::model::FrameKind;

    fn sample_props(l: f64, pd: f64) -> Props {
        let e = 200e6;
        let nu = 0.25;
        Props {
            kind: FrameKind::Frame,
            e,
            g: e / (2.0 * (1.0 + nu)),
            a: 4e-4,
            i22: 1.5e-8,
            i33: 3.2e-8,
            j: 2.2e-8,
            as2: 3.3e-4,
            as3: 3.1e-4,
            l,
            ri: 0.0,
            rj: 0.0,
            ri3: 0.0,
            rj3: 0.0,
            oi: 0.0,
            oj: 0.0,
            pd,
            geometric_stiffness: FrameGeometric::Consistent,
            profile: None,
            x0: 0.0,
        }
    }

    type Mat12 = [[f64; 12]; 12];

    fn eval_force(
        xi0: Vec3,
        xj0: Vec3,
        e0: &Axes,
        l0: f64,
        arms0: Option<[Vec3; 2]>,
        u: &[f64; 12],
        r0: &[Mat3; 2],
    ) -> ([f64; 12], FrameState, Mat12, Mat12) {
        let ri = mul(&turns::turn([u[3], u[4], u[5]]), &r0[0]);
        let rj = mul(&turns::turn([u[9], u[10], u[11]]), &r0[1]);
        let arms_now = arms0.map(|[ai, aj]| [mat_vec(&ri, ai), mat_vec(&rj, aj)]);
        let end0 = |x: Vec3, a: Option<Vec3>| match a {
            Some(a) => add(x, a),
            None => x,
        };
        let d0 = [
            end0(xj0, arms0.map(|a| a[1]))[0] - end0(xi0, arms0.map(|a| a[0]))[0],
            end0(xj0, arms0.map(|a| a[1]))[1] - end0(xi0, arms0.map(|a| a[0]))[1],
            end0(xj0, arms0.map(|a| a[1]))[2] - end0(xi0, arms0.map(|a| a[0]))[2],
        ];
        let mut du = [u[6] - u[0], u[7] - u[1], u[8] - u[2]];
        if let (Some(a0), Some(an)) = (arms0, arms_now) {
            for k in 0..3 {
                du[k] += (an[1][k] - a0[1][k]) - (an[0][k] - a0[0][k]);
            }
        }
        let st = state(d0, e0, l0, du, &ri, &rj, false);
        let v = local_v(&st);
        let p0 = sample_props(l0, 0.0);
        let n = p0.e * p0.a / l0 * st.stretch;
        let pn = sample_props(l0, n);
        let kn = frame::local_stiffness(&pn);
        let mut f_loc = [0.0; 12];
        for r in 0..12 {
            f_loc[r] = (0..12).map(|c| kn[r][c] * v[c]).sum();
        }
        let mut f_glob = g_axes::vec12_to_global(&st.axes, &f_loc);
        if let Some(an) = &arms_now {
            g_arms::to_joints(&mut f_glob, an);
        }
        let k0 = frame::local_stiffness(&p0);
        let k1 = frame::local_stiffness(&sample_props(l0, 1.0));
        let mut dkv = [0.0; 12];
        for r in 0..12 {
            dkv[r] = (0..12).map(|c| (k1[r][c] - k0[r][c]) * v[c]).sum();
        }
        let (exact, sym) = tangent(
            &st,
            &kn,
            &f_loc,
            &f_loc,
            Some(dkv),
            p0.e * p0.a / l0,
            arms_now.as_ref(),
        );
        (f_glob, st, exact, sym)
    }

    #[test]
    fn rigid_movement_with_arms_gives_zero_force() {
        let xi0 = [0.2, -0.3, 0.5];
        let xj0 = [2.7, 0.4, 1.1];
        let arms0 = [[0.15, -0.2, 0.1], [-0.1, 0.25, -0.15]];
        let ei0 = add(xi0, arms0[0]);
        let ej0 = add(xj0, arms0[1]);
        let d0 = [ej0[0] - ei0[0], ej0[1] - ei0[1], ej0[2] - ei0[2]];
        let l0 = dot(d0, d0).sqrt();
        let e0 = g_axes::local_axes(ei0, ej0, 20.0);

        let shift = [1.3, -2.1, 0.8];
        let theta = [0.7, -1.1, 0.9];
        let r = turns::turn(theta);
        let move_pt = |x: Vec3| {
            let rx = mat_vec(&r, x);
            [
                rx[0] - x[0] + shift[0],
                rx[1] - x[1] + shift[1],
                rx[2] - x[2] + shift[2],
            ]
        };
        let ui = move_pt(xi0);
        let uj = move_pt(xj0);
        let u = [
            ui[0], ui[1], ui[2], theta[0], theta[1], theta[2], uj[0], uj[1], uj[2], theta[0],
            theta[1], theta[2],
        ];
        let (f_glob, _, _, _) = eval_force(xi0, xj0, &e0, l0, Some(arms0), &u, &[turns::ONE; 2]);
        let ea = 200e6 * 4e-4;
        for (i, &fi) in f_glob.iter().enumerate() {
            assert!(
                fi.abs() <= 1e-12 * ea,
                "rigid movement force[{i}] = {fi} (EA = {ea})"
            );
        }
    }

    #[test]
    fn exact_tangent_matches_central_differences_and_sym_is_symmetric() {
        let xi0 = [0.0, 0.0, 0.0];
        let xj0 = [2.0, 0.3, 0.5];
        let arms0 = [[0.1, -0.15, 0.08], [-0.12, 0.1, -0.05]];
        let ei0 = add(xi0, arms0[0]);
        let ej0 = add(xj0, arms0[1]);
        let d0 = [ej0[0] - ei0[0], ej0[1] - ei0[1], ej0[2] - ei0[2]];
        let l0 = dot(d0, d0).sqrt();
        let e0 = g_axes::local_axes(ei0, ej0, 15.0);

        for (scale_turn, tol) in [(0.003, 1e-5), (0.03, 1e-4)] {
            let r_rig = turns::turn([0.4, -0.6, 0.3]);
            let r_base = [
                r_rig,
                mul(
                    &turns::turn([scale_turn, -0.8 * scale_turn, 0.5 * scale_turn]),
                    &r_rig,
                ),
            ];
            let move_rig = |x: Vec3| {
                let rx = mat_vec(&r_rig, x);
                [rx[0] - x[0], rx[1] - x[1], rx[2] - x[2]]
            };
            let ui_rig = move_rig(xi0);
            let uj_rig = move_rig(xj0);
            let u0 = [
                ui_rig[0],
                ui_rig[1],
                ui_rig[2],
                0.0,
                0.0,
                0.0,
                uj_rig[0] + 0.002 * scale_turn,
                uj_rig[1] - 0.001 * scale_turn,
                uj_rig[2] + 0.0015 * scale_turn,
                0.0,
                0.0,
                0.0,
            ];
            let (_, _, exact, sym) = eval_force(xi0, xj0, &e0, l0, Some(arms0), &u0, &r_base);

            // Symmetry check on sym.
            let mut max_sym_err = 0.0f64;
            let mut max_entry = 0.0f64;
            for r in 0..12 {
                for c in 0..12 {
                    max_entry = max_entry.max(exact[r][c].abs());
                    max_sym_err = max_sym_err.max((sym[r][c] - sym[c][r]).abs());
                }
            }
            assert!(
                max_sym_err <= 1e-14 * max_entry,
                "sym not symmetric: {max_sym_err}"
            );

            // Central differences on exact tangent.
            let h = 1e-7;
            let mut max_diff = 0.0f64;
            for col in 0..12 {
                let mut up = u0;
                let mut um = u0;
                up[col] += h;
                um[col] -= h;
                let (fp, _, _, _) = eval_force(xi0, xj0, &e0, l0, Some(arms0), &up, &r_base);
                let (fm, _, _, _) = eval_force(xi0, xj0, &e0, l0, Some(arms0), &um, &r_base);
                for row in 0..12 {
                    let fd = (fp[row] - fm[row]) / (2.0 * h);
                    max_diff = max_diff.max((exact[row][col] - fd).abs());
                }
            }
            assert!(
                max_diff / max_entry < tol,
                "turn {scale_turn}: max_diff/max_entry = {} (tol {tol})",
                max_diff / max_entry
            );
        }
    }

    #[test]
    fn double_hinged_bar_axes_in_xz_plane() {
        let d0 = [1.0, 0.0, 0.0];
        let e0 = g_axes::local_axes([0.0, 0.0, 0.0], d0, 0.0);
        for deg in [45.0_f64, 90.0, 135.0] {
            let a = deg.to_radians();
            let du = [a.cos() - 1.0, 0.0, a.sin()];
            let st = state(d0, &e0, 1.0, du, &turns::ONE, &turns::ONE, true);
            let want_e1 = [a.cos(), 0.0, a.sin()];
            let want_e2 = [-a.sin(), 0.0, a.cos()];
            let want_e3 = [0.0, -1.0, 0.0];
            for k in 0..3 {
                assert!((st.axes[0][k] - want_e1[k]).abs() < 1e-12);
                assert!((st.axes[1][k] - want_e2[k]).abs() < 1e-12);
                assert!((st.axes[2][k] - want_e3[k]).abs() < 1e-12);
            }
        }
    }
}
