//! Fast modal time-history integration (0.4.0-a6, S7).
//!
//! Each mode is integrated exactly with `modal::step`, keeping every link's linear stiffness `k_e` in the
//! modes and placing the extra force `s_i = P_i(d_i) - k_e,i d_i` of each link law on the load side as a
//! straight line across each substep. All link directions with laws are solved together by Newton iteration
//! `(I + D G) x = new - s`, checked at the middle of the substep, and committed into `Kept` on acceptance.

use super::modal::{step, Mode, Motion};
use super::run::{Coordinates, ModalSetup};
use crate::dof::NDF;
use crate::model::history::HistoryCase;
use crate::model::LINK_DIRECTIONS;
use crate::results::ModalResults;
use crate::structure::hysteresis::Memory;
use crate::structure::laws::{ComponentState, Kept, Law, Laws, Owner};
use crate::structure::Structure;
use crate::Error;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

/// Maximum Newton iterations per substep (or static settle) before halving / stopping.
pub(crate) const MAX_ITER: usize = 40;
/// Relative pivot threshold below which the coupled link matrix `(I + D G)` is treated as singular.
pub(crate) const SINGULAR_TOL: f64 = 1e-12;
/// Multiplier on the tolerance for the midpoint force-linearity check.
pub(crate) const MID_FACTOR: f64 = 10.0;
/// Simpson impulse weight for the midpoint residual over a substep of length `h`.
pub(crate) const SIMPSON_COEFF: f64 = 2.0 / 3.0;
/// Relative tolerance for comparing remaining interval length against `aim`.
const GRID_REL_TOL: f64 = 1e-9;

/// Output of a fast modal integration.
pub(crate) struct FastOutput {
    pub(crate) coordinates: Coordinates,
    /// Extra forces `s_i = P_i(d_i) - k_e,i d_i` at each saved sample: `extra[sample * n_links + i]`.
    pub(crate) extra: Vec<f64>,
    /// Committed states of laws with memory at each saved sample.
    pub(crate) states: Vec<Vec<Option<ComponentState>>>,
    /// Mode shapes evaluated at each law direction, mode-major (`nm * nl`).
    pub(crate) phi: Vec<f64>,
    pub(crate) substeps: usize,
    pub(crate) halvings: usize,
    pub(crate) evaluations: usize,
    pub(crate) small_unfollowed: usize,
    pub(crate) worst_ratio: f64,
    pub(crate) stopped: Option<String>,
}

/// One nonlinear link direction as seen by the fast modal integrator.
pub(crate) struct FastLink {
    pub(crate) label: String,
    pub(crate) k_lin: f64,
    pub(crate) law: Law,
}

/// Each mode's response to a unit load at the end of a substep of one length.
struct StepCache {
    w: Vec<f64>,
    wv: Vec<f64>,
}

/// Row-pivoted LU factorization of a small dense non-symmetric matrix `M` (`n x n`).
struct DenseLu {
    n: usize,
    lu: Vec<f64>,
    piv: Vec<usize>,
}

impl DenseLu {
    fn factor(a: &[f64], n: usize) -> Option<Self> {
        let mut col_max = vec![0.0f64; n];
        for i in 0..n {
            for j in 0..n {
                let v = a[i * n + j].abs();
                if !v.is_finite() {
                    return None;
                }
                if v > col_max[j] {
                    col_max[j] = v;
                }
            }
        }
        let mut lu = a.to_vec();
        let mut piv: Vec<usize> = (0..n).collect();
        for k in 0..n {
            let mut p = k;
            let mut best = lu[k * n + k].abs();
            for i in (k + 1)..n {
                let v = lu[i * n + k].abs();
                if v > best {
                    best = v;
                    p = i;
                }
            }
            if !best.is_finite() || best <= SINGULAR_TOL * col_max[k] {
                return None;
            }
            if p != k {
                for j in 0..n {
                    lu.swap(k * n + j, p * n + j);
                }
                piv.swap(k, p);
            }
            let diag = lu[k * n + k];
            for i in (k + 1)..n {
                let f = lu[i * n + k] / diag;
                if !f.is_finite() {
                    return None;
                }
                lu[i * n + k] = f;
                for j in (k + 1)..n {
                    lu[i * n + j] -= f * lu[k * n + j];
                }
            }
        }
        Some(Self { n, lu, piv })
    }

    fn solve(&self, b: &[f64]) -> Vec<f64> {
        let n = self.n;
        let mut x = vec![0.0f64; n];
        for i in 0..n {
            let mut sum = b[self.piv[i]];
            for j in 0..i {
                sum -= self.lu[i * n + j] * x[j];
            }
            x[i] = sum;
        }
        for i in (0..n).rev() {
            let mut sum = x[i];
            for j in (i + 1)..n {
                sum -= self.lu[i * n + j] * x[j];
            }
            x[i] = sum / self.lu[i * n + i];
        }
        x
    }
}

/// A substep length without its last 20 bits (a share of about 2e-10). The intervals of an even grid, each the
/// difference of two times, differ in those bits only: they share one matrix `G` and one factorization. Both
/// only steer the iteration, so this costs no accuracy: each mode's own response keeps the exact length.
fn size_key(h: f64) -> u64 {
    (h.to_bits() + (1 << 19)) >> 20
}

/// Cached factorization of the reduced `(I + D G)` system while `(h_key, slopes)` stay unchanged.
struct CachedFactor {
    h_key: u64,
    slopes: Vec<u64>,
    active: Vec<usize>,
    lu: DenseLu,
}

/// Evaluates all link laws at deformations `d` from committed memory `kept`.
/// Returns `(forces, slopes, trial_memories)`.
fn eval_links(
    links: &[FastLink],
    d: &[f64],
    kept: &Kept,
) -> (Vec<f64>, Vec<f64>, Vec<Option<Memory>>) {
    let nl = links.len();
    let mut forces = Vec::with_capacity(nl);
    let mut slopes = Vec::with_capacity(nl);
    let mut mems = Vec::with_capacity(nl);
    for (i, link) in links.iter().enumerate() {
        match &link.law {
            Law::Memory(h) => {
                let m = kept.memory[i].as_ref().expect("committed memory");
                let t = h.respond(m, kept.d[i], d[i]);
                forces.push(t.force);
                slopes.push(t.tangent);
                mems.push(Some(t.memory));
            }
            law => {
                let seg = law.segment(d[i]);
                forces.push(law.force(d[i]));
                slopes.push(law.slope(seg));
                mems.push(None);
            }
        }
    }
    (forces, slopes, mems)
}

/// Evaluates only forces of all link laws at `d` from committed memory `kept` (for the midpoint check).
fn eval_forces(links: &[FastLink], d: &[f64], kept: &Kept) -> Vec<f64> {
    links
        .iter()
        .enumerate()
        .map(|(i, link)| match &link.law {
            Law::Memory(h) => {
                let m = kept.memory[i].as_ref().expect("committed memory");
                h.respond(m, kept.d[i], d[i]).force
            }
            law => law.force(d[i]),
        })
        .collect()
}

/// `phi` is stored mode-major: `phi[n * nl + i]` = deformation of link `i` in mode `n`.
fn phi_dot_vec(phi: &[f64], nl: usize, n: usize, x: &[f64]) -> f64 {
    let row = &phi[n * nl..(n + 1) * nl];
    row.iter().zip(x).map(|(a, b)| a * b).sum()
}

/// Energy norm on link extra forces: `sqrt(sum_n (sum_i phi_ni x_i)^2 / w_eff_n^2)`.
fn energy_links(phi: &[f64], nl: usize, mode_info: &[Option<Mode>], x: &[f64]) -> f64 {
    let mut sum = 0.0;
    for (n, mi) in mode_info.iter().enumerate() {
        let w = mi.map_or(1.0, |m| m.omega);
        let p = phi_dot_vec(phi, nl, n, x);
        sum += (p * p) / (w * w);
    }
    sum.sqrt()
}

/// Energy norm on modal loads: `sqrt(sum_n p_n^2 / w_eff_n^2)`.
fn energy_modes(mode_info: &[Option<Mode>], p: &[f64]) -> f64 {
    let mut sum = 0.0;
    for (n, mi) in mode_info.iter().enumerate() {
        let w = mi.map_or(1.0, |m| m.omega);
        sum += (p[n] * p[n]) / (w * w);
    }
    sum.sqrt()
}

/// Energy norm `E(w^2 q1) = sqrt(sum_n w_eff_n^2 * q1_n^2)`.
fn energy_w2q(mode_info: &[Option<Mode>], q1: &[f64]) -> f64 {
    let mut sum = 0.0;
    for (n, mi) in mode_info.iter().enumerate() {
        let w = mi.map_or(1.0, |m| m.omega);
        sum += (w * w) * (q1[n] * q1[n]);
    }
    sum.sqrt()
}

/// Result of one coupled link solve (either a substep or a static-only settle).
struct SolveSuccess {
    q1: Vec<f64>,
    d: Vec<f64>,
    s_used: Vec<f64>,
    s_new: Vec<f64>,
    mems: Vec<Option<Memory>>,
}

/// Coupled Newton solve for `(I + D G) x = new - s` up to `max_iter` iterations.
/// Returns `Ok(SolveSuccess)` on balance, or `Err(worst_link_index)` if not balanced or singular.
#[allow(clippy::too_many_arguments)]
fn solve_links(
    links: &[FastLink],
    phi: &[f64],
    mode_info: &[Option<Mode>],
    qt: &[f64],
    w_end: &[f64],
    g: &[f64],
    p_end: &[f64],
    s0: &[f64],
    kept: &Kept,
    tolerance: f64,
    max_iter: usize,
    h_key: u64,
    cached_lu: &mut Option<CachedFactor>,
    evaluations: &mut usize,
) -> Result<SolveSuccess, usize> {
    let nm = mode_info.len();
    let nl = links.len();
    let e_p = energy_modes(mode_info, p_end);
    let mut s = s0.to_vec();
    let mut q1 = vec![0.0f64; nm];
    let mut d = vec![0.0f64; nl];
    let mut s_new = vec![0.0f64; nl];
    let mut diff = vec![0.0f64; nl];

    let worst_link = |diff: &[f64]| -> usize {
        let mut best_i = 0usize;
        let mut best_v = -1.0f64;
        for (i, &v) in diff.iter().enumerate() {
            if !v.is_finite() {
                return i;
            }
            if v.abs() > best_v {
                best_v = v.abs();
                best_i = i;
            }
        }
        best_i
    };

    for iter in 0..max_iter {
        for n in 0..nm {
            let ps = phi_dot_vec(phi, nl, n, &s);
            q1[n] = if ps == 0.0 {
                qt[n]
            } else {
                qt[n] - w_end[n] * ps
            };
        }
        for i in 0..nl {
            let mut di = 0.0;
            for n in 0..nm {
                di += phi[n * nl + i] * q1[n];
            }
            d[i] = di;
        }
        *evaluations += 1;
        let (forces, slopes, mems) = eval_links(links, &d, kept);
        for i in 0..nl {
            s_new[i] = forces[i] - links[i].k_lin * d[i];
            diff[i] = s_new[i] - s[i];
        }
        if !diff.iter().all(|x| x.is_finite()) || !q1.iter().all(|x| x.is_finite()) {
            return Err(worst_link(&diff));
        }
        let e_diff = energy_links(phi, nl, mode_info, &diff);
        let e_new = energy_links(phi, nl, mode_info, &s_new);
        let e_q = energy_w2q(mode_info, &q1);
        let scale = e_p.max(e_new).max(e_q);
        if e_diff.is_finite() && scale.is_finite() && e_diff <= tolerance * scale {
            return Ok(SolveSuccess {
                q1,
                d,
                s_used: s,
                s_new,
                mems,
            });
        }
        if iter + 1 == max_iter {
            return Err(worst_link(&diff));
        }

        // Coupled Newton update: (I + D G) x = diff, D_i = slopes[i] - k_lin[i].
        let mut x = vec![0.0f64; nl];
        let mut active = Vec::new();
        for i in 0..nl {
            let di = slopes[i] - links[i].k_lin;
            if di == 0.0 {
                x[i] = diff[i];
            } else {
                active.push(i);
            }
        }
        if !active.is_empty() {
            let na = active.len();
            let mut rhs = vec![0.0f64; na];
            for (ra, &ia) in active.iter().enumerate() {
                let da = slopes[ia] - links[ia].k_lin;
                let mut sum_inactive = 0.0;
                for (j, &xj) in x.iter().enumerate() {
                    if slopes[j] - links[j].k_lin == 0.0 {
                        sum_inactive += g[ia * nl + j] * xj;
                    }
                }
                rhs[ra] = diff[ia] - da * sum_inactive;
            }
            let slopes_bits: Vec<u64> = slopes.iter().map(|v| v.to_bits()).collect();
            let reuse = cached_lu
                .as_ref()
                .is_some_and(|c| c.h_key == h_key && c.slopes == slopes_bits);
            if !reuse {
                let mut mat = vec![0.0f64; na * na];
                for (ra, &ia) in active.iter().enumerate() {
                    let da = slopes[ia] - links[ia].k_lin;
                    for (cb, &jb) in active.iter().enumerate() {
                        mat[ra * na + cb] = da * g[ia * nl + jb] + if ra == cb { 1.0 } else { 0.0 };
                    }
                }
                let Some(lu) = DenseLu::factor(&mat, na) else {
                    return Err(worst_link(&diff));
                };
                *cached_lu = Some(CachedFactor {
                    h_key,
                    slopes: slopes_bits,
                    active: active.clone(),
                    lu,
                });
            }
            let factor = cached_lu.as_ref().expect("cached above");
            let x_act = factor.lu.solve(&rhs);
            for (&ia, &val) in factor.active.iter().zip(&x_act) {
                if !val.is_finite() {
                    return Err(worst_link(&diff));
                }
                x[ia] = val;
            }
        }
        for i in 0..nl {
            s[i] += x[i];
            if !s[i].is_finite() {
                return Err(worst_link(&diff));
            }
        }
    }
    Err(worst_link(&diff))
}

/// Computes `G_ij = sum_n phi_ni * w_n * phi_nj` for a given `w_end` vector.
fn build_g(phi: &[f64], nl: usize, w_end: &[f64]) -> Vec<f64> {
    let mut g = vec![0.0f64; nl * nl];
    for (n, &wn) in w_end.iter().enumerate() {
        if wn == 0.0 {
            continue;
        }
        let row = &phi[n * nl..(n + 1) * nl];
        for i in 0..nl {
            let wi = wn * row[i];
            if wi == 0.0 {
                continue;
            }
            for j in 0..nl {
                g[i * nl + j] += wi * row[j];
            }
        }
    }
    g
}

/// Core fast modal integrator on precomputed modal setup, mode shapes at links `phi` (mode-major, `nm * nl`),
/// and link laws `links`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn integrate_fast_with_limit(
    setup: ModalSetup,
    phi: &[f64],
    links: &[FastLink],
    mut kept: Kept,
    states_fn: impl Fn(&Kept) -> Vec<Option<ComponentState>>,
    tolerance: f64,
    h_min: f64,
    h_max: f64,
    max_iter: usize,
    stop: &AtomicBool,
) -> Result<FastOutput, Error> {
    let nm = setup.modes.len();
    let nl = links.len();
    debug_assert_eq!(phi.len(), nm * nl);
    let has_static = setup.mode_info.iter().any(Option::is_none);

    let mut q0 = vec![0.0f64; nm];
    let mut v0 = vec![0.0f64; nm];
    let mut s0 = vec![0.0f64; nl];
    let mut a_max_so_far = 0.0f64;

    let mut substeps = 0usize;
    let mut halvings = 0usize;
    let mut evaluations = 0usize;
    let mut small_unfollowed = 0usize;
    let mut worst_ratio = 0.0f64;

    let mut step_cache: HashMap<u64, StepCache> = HashMap::new();
    let mut g_cache: HashMap<u64, Vec<f64>> = HashMap::new();
    let mut cached_lu: Option<CachedFactor> = None;

    // Static-only flexibility matrix for t = 0 and load jumps (W_dyn = 0, W_static = 1).
    let w_static: Vec<f64> = setup
        .mode_info
        .iter()
        .map(|m| if m.is_none() { 1.0 } else { 0.0 })
        .collect();
    let g_static = if has_static {
        build_g(phi, nl, &w_static)
    } else {
        Vec::new()
    };

    let n_out = setup.output.len();
    let mut out_times = Vec::with_capacity(n_out);
    let mut out_motion: Vec<Motion> = (0..nm)
        .map(|_| Motion {
            q: Vec::with_capacity(n_out),
            rate: Vec::with_capacity(n_out),
            acceleration: Vec::with_capacity(n_out),
        })
        .collect();
    let mut out_extra = Vec::with_capacity(n_out * nl);
    let mut out_states = Vec::with_capacity(n_out);

    let mut next_out = 0usize;
    let mut record = |k: usize,
                      q: &[f64],
                      v: &[f64],
                      s: &[f64],
                      kept: &Kept,
                      out_times: &mut Vec<f64>,
                      out_motion: &mut [Motion],
                      out_extra: &mut Vec<f64>,
                      out_states: &mut Vec<Vec<Option<ComponentState>>>| {
        if next_out < setup.output.len() && setup.output[next_out] == k {
            out_times.push(setup.times[k]);
            for n in 0..nm {
                out_motion[n].q.push(q[n]);
                if let Some(m) = setup.mode_info[n] {
                    out_motion[n].rate.push(v[n]);
                    let p = if k == 0 {
                        setup.after[n][0]
                    } else {
                        setup.before[n][k]
                    };
                    let link_load = -phi_dot_vec(phi, nl, n, s);
                    let acc = if link_load == 0.0 {
                        p - 2.0 * m.zeta * m.omega * v[n] - m.omega * m.omega * q[n]
                    } else {
                        p + link_load - 2.0 * m.zeta * m.omega * v[n] - m.omega * m.omega * q[n]
                    };
                    out_motion[n].acceleration.push(acc);
                } else {
                    out_motion[n].rate.push(0.0);
                    out_motion[n].acceleration.push(0.0);
                }
            }
            out_extra.extend_from_slice(s);
            out_states.push(states_fn(kept));
            next_out += 1;
        }
    };

    // Helper: settle static modes at a load value `p_at` with dynamic modes held at `q0`.
    let settle_static = |p_at: &[f64],
                         q0: &mut [f64],
                         s0: &mut [f64],
                         kept: &mut Kept,
                         cached_lu: &mut Option<CachedFactor>,
                         evaluations: &mut usize|
     -> Result<(), usize> {
        let mut qt = vec![0.0f64; nm];
        for n in 0..nm {
            qt[n] = if setup.mode_info[n].is_none() {
                p_at[n]
            } else {
                q0[n]
            };
        }
        let solved = solve_links(
            links,
            phi,
            &setup.mode_info,
            &qt,
            &w_static,
            &g_static,
            p_at,
            s0,
            kept,
            tolerance,
            max_iter,
            0,
            cached_lu,
            evaluations,
        )?;
        for n in 0..nm {
            if setup.mode_info[n].is_none() {
                q0[n] = solved.q1[n];
            }
        }
        s0.copy_from_slice(&solved.s_new);
        kept.d.copy_from_slice(&solved.d);
        kept.memory = solved.mems;
        Ok(())
    };

    let mut stopped: Option<String> = None;

    // Step 6 at t = 0: settle static modes if present.
    if has_static {
        let p0: Vec<f64> = (0..nm).map(|n| setup.after[n][0]).collect();
        if let Err(bad_i) = settle_static(
            &p0,
            &mut q0,
            &mut s0,
            &mut kept,
            &mut cached_lu,
            &mut evaluations,
        ) {
            stopped = Some(format!(
                "stopped at t = {:.6} s (min substep {h_min:.3e} s): no balance of the links' forces in {max_iter} iterations ({})",
                setup.times[0], links[bad_i].label
            ));
        }
    }

    if stopped.is_none() {
        record(
            0,
            &q0,
            &v0,
            &s0,
            &kept,
            &mut out_times,
            &mut out_motion,
            &mut out_extra,
            &mut out_states,
        );
    }

    let mut aim = h_max;
    let mut p_start = vec![0.0f64; nm];
    let mut p_end = vec![0.0f64; nm];
    let mut p_mid = vec![0.0f64; nm];
    let mut qt = vec![0.0f64; nm];
    let mut vt = vec![0.0f64; nm];
    let mut v1 = vec![0.0f64; nm];
    let mut q_mid = vec![0.0f64; nm];
    let mut d_mid = vec![0.0f64; nl];
    let mut s_mid = vec![0.0f64; nl];
    let mut miss = vec![0.0f64; nl];

    if stopped.is_none() {
        'grid: for k in 1..setup.times.len() {
            if stop.load(Ordering::Acquire) {
                return Err(Error::Invalid("stopped".into()));
            }
            let a = setup.times[k - 1];
            let b = setup.times[k];
            let span = b - a;
            let mut t = a;

            while t < b {
                let rest = b - t;
                if rest <= 1e-12 * span {
                    break;
                }
                let mut h = if rest <= aim * (1.0 + GRID_REL_TOL) {
                    rest
                } else if rest < 2.0 * aim * (1.0 - GRID_REL_TOL) {
                    0.5 * rest
                } else {
                    aim
                };

                loop {
                    let take_end = (b - t - h).abs() <= 1e-12 * span || t + h >= b;
                    let t_next = if take_end { b } else { t + h };
                    let h_eff = if t == a && take_end { span } else { t_next - t };

                    // Loads at t and t_next (exact endpoints when taking the whole interval).
                    let alpha0 = if t == a { 0.0 } else { (t - a) / span };
                    let alpha1 = if take_end { 1.0 } else { (t_next - a) / span };
                    for n in 0..nm {
                        let pa = setup.after[n][k - 1];
                        let pb = setup.before[n][k];
                        p_start[n] = if t == a { pa } else { pa + alpha0 * (pb - pa) };
                        p_end[n] = if take_end {
                            pb
                        } else {
                            pa + alpha1 * (pb - pa)
                        };
                    }

                    // Modes without the new extra forces at t + h_eff.
                    for n in 0..nm {
                        if let Some(m) = setup.mode_info[n] {
                            let ps0 = phi_dot_vec(phi, nl, n, &s0);
                            let p0_eff = if ps0 == 0.0 {
                                p_start[n]
                            } else {
                                p_start[n] - ps0
                            };
                            let (q_n, v_n) = step(m, q0[n], v0[n], p0_eff, p_end[n], h_eff);
                            qt[n] = q_n;
                            vt[n] = v_n;
                        } else {
                            qt[n] = p_end[n];
                            vt[n] = 0.0;
                        }
                    }

                    let h_key = size_key(h_eff);
                    let cache = step_cache.entry(h_eff.to_bits()).or_insert_with(|| {
                        let mut w = Vec::with_capacity(nm);
                        let mut wv = Vec::with_capacity(nm);
                        for mi in &setup.mode_info {
                            if let Some(m) = mi {
                                let (wn, wvn) = step(*m, 0.0, 0.0, 0.0, 1.0, h_eff);
                                w.push(wn);
                                wv.push(wvn);
                            } else {
                                w.push(1.0);
                                wv.push(0.0);
                            }
                        }
                        StepCache { w, wv }
                    });
                    let g = g_cache
                        .entry(h_key)
                        .or_insert_with(|| build_g(phi, nl, &cache.w));

                    match solve_links(
                        links,
                        phi,
                        &setup.mode_info,
                        &qt,
                        &cache.w,
                        g,
                        &p_end,
                        &s0,
                        &kept,
                        tolerance,
                        max_iter,
                        h_key,
                        &mut cached_lu,
                        &mut evaluations,
                    ) {
                        Ok(solved) => {
                            // Velocities at t + h_eff using the s of the last q1.
                            for n in 0..nm {
                                if setup.mode_info[n].is_some() {
                                    let ps = phi_dot_vec(phi, nl, n, &solved.s_used);
                                    v1[n] = if ps == 0.0 {
                                        vt[n]
                                    } else {
                                        vt[n] - cache.wv[n] * ps
                                    };
                                } else {
                                    v1[n] = 0.0;
                                }
                            }

                            // Step 5: check at the middle of the substep before accepting.
                            for n in 0..nm {
                                p_mid[n] = 0.5 * (p_start[n] + p_end[n]);
                            }
                            for i in 0..nl {
                                s_mid[i] = 0.5 * (s0[i] + solved.s_new[i]);
                            }
                            for n in 0..nm {
                                let psm = phi_dot_vec(phi, nl, n, &s_mid);
                                if let Some(m) = setup.mode_info[n] {
                                    let ps0 = phi_dot_vec(phi, nl, n, &s0);
                                    let p0_eff = if ps0 == 0.0 {
                                        p_start[n]
                                    } else {
                                        p_start[n] - ps0
                                    };
                                    let pm_eff = if psm == 0.0 { p_mid[n] } else { p_mid[n] - psm };
                                    q_mid[n] = step(m, q0[n], v0[n], p0_eff, pm_eff, 0.5 * h_eff).0;
                                } else {
                                    q_mid[n] = p_mid[n] - psm;
                                }
                            }
                            for i in 0..nl {
                                let mut dm = 0.0;
                                for n in 0..nm {
                                    dm += phi[n * nl + i] * q_mid[n];
                                }
                                d_mid[i] = dm;
                            }
                            evaluations += 1;
                            let f_mid = eval_forces(links, &d_mid, &kept);
                            for i in 0..nl {
                                miss[i] = f_mid[i] - links[i].k_lin * d_mid[i] - s_mid[i];
                            }

                            let mut lhs_sq = 0.0;
                            let mut a_end_sq = 0.0;
                            for (n, mi) in setup.mode_info.iter().enumerate() {
                                if let Some(m) = mi {
                                    let pm = phi_dot_vec(phi, nl, n, &miss);
                                    lhs_sq += pm * pm;
                                    a_end_sq += v1[n] * v1[n] + (m.omega * solved.q1[n]).powi(2);
                                }
                            }
                            let lhs = SIMPSON_COEFF * h_eff * lhs_sq.sqrt();
                            let a_cur = a_max_so_far.max(a_end_sq.sqrt());
                            let rhs = MID_FACTOR * tolerance * a_cur;

                            let accept = if lhs <= rhs {
                                true
                            } else {
                                let half = 0.5 * h_eff;
                                if half < h_min * (1.0 - 1e-12) {
                                    small_unfollowed += 1;
                                    let ratio = if rhs > 0.0 { lhs / rhs } else { f64::INFINITY };
                                    if ratio > worst_ratio {
                                        worst_ratio = ratio;
                                    }
                                    true
                                } else {
                                    halvings += 1;
                                    h = half;
                                    false
                                }
                            };

                            if accept {
                                a_max_so_far = a_cur;
                                q0.copy_from_slice(&solved.q1);
                                v0.copy_from_slice(&v1);
                                s0.copy_from_slice(&solved.s_new);
                                kept.d.copy_from_slice(&solved.d);
                                kept.memory = solved.mems;
                                substeps += 1;
                                aim = h_max.min(2.0 * h_eff);
                                t = t_next;
                                break;
                            }
                        }
                        Err(bad_i) => {
                            let half = 0.5 * h_eff;
                            if half < h_min * (1.0 - 1e-12) {
                                stopped = Some(format!(
                                    "stopped at t = {t_next:.6} s (min substep {h_min:.3e} s): no balance of the links' forces in {max_iter} iterations ({})",
                                    links[bad_i].label
                                ));
                                break 'grid;
                            }
                            halvings += 1;
                            h = half;
                        }
                    }
                }
            }

            // Record output sample at times[k] (using `before[k]`, matching linear modal history).
            record(
                k,
                &q0,
                &v0,
                &s0,
                &kept,
                &mut out_times,
                &mut out_motion,
                &mut out_extra,
                &mut out_states,
            );

            // Step 6: if loads jump at times[k] (before interval k+1), settle static modes.
            if has_static && k + 1 < setup.times.len() {
                let jumped = (0..nm).any(|n| setup.after[n][k] != setup.before[n][k]);
                if jumped {
                    let pk: Vec<f64> = (0..nm).map(|n| setup.after[n][k]).collect();
                    if let Err(bad_i) = settle_static(
                        &pk,
                        &mut q0,
                        &mut s0,
                        &mut kept,
                        &mut cached_lu,
                        &mut evaluations,
                    ) {
                        stopped = Some(format!(
                            "stopped at t = {:.6} s (min substep {h_min:.3e} s): no balance of the links' forces in {max_iter} iterations ({})",
                            setup.times[k], links[bad_i].label
                        ));
                        break 'grid;
                    }
                }
            }
        }
    }

    Ok(FastOutput {
        coordinates: Coordinates {
            times: out_times,
            modes: setup.modes,
            motion: out_motion,
            notes: setup.notes,
        },
        extra: out_extra,
        states: out_states,
        phi: phi.to_vec(),
        substeps,
        halvings,
        evaluations,
        small_unfollowed,
        worst_ratio,
        stopped,
    })
}

/// Runs fast modal integration on a model's `Structure`, `ModalResults`, `Laws`, and `HistoryCase`.
pub(crate) fn run_fast(
    setup: ModalSetup,
    modal: &ModalResults,
    structure: &Structure,
    laws: &Laws,
    case: &HistoryCase,
    stop: &AtomicBool,
) -> Result<FastOutput, Error> {
    let model = structure.model;
    let n_nodes = model.nodes.len();
    let nm = setup.modes.len();
    let nl = laws.components.len();

    let links: Vec<FastLink> = laws
        .components
        .iter()
        .map(|c| {
            let Owner::Link(li) = c.owner else {
                unreachable!("checked: fast modal acts on links only");
            };
            let id = &model.links[structure.linear_links[li].index].id;
            FastLink {
                label: format!("link {id} {}", LINK_DIRECTIONS[c.direction]),
                k_lin: c.k_lin,
                law: c.law.clone(),
            }
        })
        .collect();

    // phi[n * nl + i] = deformation of component i in mode n (with followers placed).
    let mut phi = vec![0.0f64; nm * nl];
    let mut u = vec![0.0f64; n_nodes * NDF];
    for (n, &mode_idx) in setup.modes.iter().enumerate() {
        let md = &modal.modes[mode_idx];
        u.fill(0.0);
        for (j, d) in md.shape.iter().enumerate() {
            u[j * NDF..j * NDF + NDF].copy_from_slice(&d.values.as_array());
        }
        structure.followers.place(&mut u);
        for (i, c) in laws.components.iter().enumerate() {
            phi[n * nl + i] = c.deformation(&u);
        }
    }

    let (h_min, h_max) = case.substep_bounds();
    let tolerance = case.tolerance.unwrap_or(1e-5);
    let kept = laws.fresh();
    integrate_fast_with_limit(
        setup,
        &phi,
        &links,
        kept,
        |k| laws.states(k),
        tolerance,
        h_min,
        h_max,
        MAX_ITER,
        stop,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cases::history::grid::grid;
    use crate::cases::history::modal::integrate;

    fn fresh_kept(n: usize) -> Kept {
        Kept {
            free: vec![0.0; n],
            memory: vec![None; n],
            d: vec![0.0; n],
        }
    }

    #[test]
    fn one_mode_gap_one_substep_matches_closed_form() {
        // One undamped mode (w = 10, zeta = 0), one gap (k = 500, opening = 0.001, k_lin = 100), phi = 1.
        // Load p(0) = 0, p(h) = -50 over h = 0.02 s.
        // Closed form for a closed gap: qt = step(w, 0, 0, 0, -50, h), W = step(w, 0, 0, 0, 1, h).
        // With d = qt - W * s, s = k*(d + open) - k_e*d = (k - k_e)*d + k*open:
        // d = (qt - W * k * open) / (1 + W * (k - k_e)).
        let m = Mode {
            omega: 10.0,
            zeta: 0.0,
        };
        let h = 0.02;
        let k_gap = 500.0;
        let open = 0.001;
        let k_e = 100.0;
        let p1 = -50.0;
        let (qt, vt) = step(m, 0.0, 0.0, 0.0, p1, h);
        let (w, wv) = step(m, 0.0, 0.0, 0.0, 1.0, h);
        let d_closed = (qt - w * k_gap * open) / (1.0 + w * (k_gap - k_e));
        assert!(d_closed < -open, "gap must close in this substep");
        let s_closed = k_gap * (d_closed + open) - k_e * d_closed;
        let v_closed = vt - wv * s_closed;

        let setup = ModalSetup {
            times: vec![0.0, h],
            output: vec![0, 1],
            modes: vec![0],
            mode_info: vec![Some(m)],
            after: vec![vec![0.0, p1]],
            before: vec![vec![0.0, p1]],
            notes: Vec::new(),
        };
        let links = [FastLink {
            label: "link G U1".into(),
            k_lin: k_e,
            law: Law::Compression {
                k: k_gap,
                opening: open,
            },
        }];
        let stop = AtomicBool::new(false);
        let out = integrate_fast_with_limit(
            setup,
            &[1.0],
            &links,
            fresh_kept(1),
            |_| vec![None],
            1e-12,
            h,
            h,
            MAX_ITER,
            &stop,
        )
        .unwrap();
        assert!(out.stopped.is_none());
        assert_eq!(out.substeps, 1);
        assert!((out.coordinates.motion[0].q[1] - d_closed).abs() < 1e-14);
        assert!((out.coordinates.motion[0].rate[1] - v_closed).abs() < 1e-13);
        assert!((out.extra[1] - s_closed).abs() < 1e-12);
    }

    #[test]
    fn substep_rule_gives_130_substeps_for_the_knots() {
        // 120 steps of 0.02 s with off-grid knots 0.037, 0.047, 0.072, 0.097 s.
        // A link with k = k_lin produces zero extra force, so no halvings occur and only the grid rule counts.
        let g = grid(120, 0.02, vec![0.037, 0.047, 0.072, 0.097]);
        let nt = g.times.len();
        let setup = ModalSetup {
            times: g.times,
            output: g.output,
            modes: vec![0],
            mode_info: vec![Some(Mode {
                omega: 10.0,
                zeta: 0.05,
            })],
            after: vec![vec![0.0; nt]],
            before: vec![vec![0.0; nt]],
            notes: Vec::new(),
        };
        let links = [FastLink {
            label: "link G U1".into(),
            k_lin: 100.0,
            law: Law::Multilinear {
                points: vec![[-1.0, -100.0], [1.0, 100.0]],
            },
        }];
        let stop = AtomicBool::new(false);
        let out = integrate_fast_with_limit(
            setup,
            &[1.0],
            &links,
            fresh_kept(1),
            |_| vec![None],
            1e-5,
            0.02 / 128.0,
            0.02,
            MAX_ITER,
            &stop,
        )
        .unwrap();
        assert_eq!(out.substeps, 130);
        assert_eq!(out.halvings, 0);
    }

    #[test]
    fn the_intervals_of_an_even_grid_share_their_matrix() {
        for dt in [0.004, 0.005, 0.01, 0.02, 1.0 / 120.0] {
            let sizes = (1..=30_000).map(|k| k as f64 * dt - (k - 1) as f64 * dt);
            let exact: std::collections::HashSet<u64> = sizes.clone().map(f64::to_bits).collect();
            let keys: std::collections::HashSet<u64> = sizes.map(size_key).collect();
            assert!(exact.len() > 5 && keys.len() == 1, "{dt}: {}", keys.len());
        }
        assert_ne!(size_key(0.01), size_key(0.01 * (1.0 + 1e-8)));
    }

    #[test]
    fn linear_law_matches_linear_modal_history_to_the_bit() {
        let g = grid(50, 0.02, vec![]);
        let m = Mode {
            omega: 12.5,
            zeta: 0.04,
        };
        let p: Vec<f64> = g.times.iter().map(|t| (8.0 * t).sin() * 25.0).collect();
        let lin = integrate(m, &g.times, &g.output, &p, &p, false).unwrap();

        let setup = ModalSetup {
            times: g.times,
            output: g.output,
            modes: vec![0],
            mode_info: vec![Some(m)],
            after: vec![p.clone()],
            before: vec![p],
            notes: Vec::new(),
        };
        let links = [FastLink {
            label: "link L U1".into(),
            k_lin: 0.0,
            law: Law::Compression {
                k: 2000.0,
                opening: 10.0,
            },
        }];
        let stop = AtomicBool::new(false);
        let out = integrate_fast_with_limit(
            setup,
            &[0.7],
            &links,
            fresh_kept(1),
            |_| vec![None],
            1e-5,
            0.02 / 128.0,
            0.02,
            MAX_ITER,
            &stop,
        )
        .unwrap();
        let mo = &out.coordinates.motion[0];
        for k in 0..lin.q.len() {
            assert_eq!(mo.q[k].to_bits(), lin.q[k].to_bits(), "q[{k}]");
            assert_eq!(mo.rate[k].to_bits(), lin.rate[k].to_bits(), "rate[{k}]");
            assert_eq!(
                mo.acceleration[k].to_bits(),
                lin.acceleration[k].to_bits(),
                "acc[{k}]"
            );
        }
    }

    #[test]
    fn static_mode_settles_at_t0_and_at_load_jump() {
        // Pure static mode (mode 0) + dynamic mode (mode 1, unloaded).
        // Gap k = 1000, open = 0, k_lin = 100, psi = 1 on static mode, phi = 0 on dynamic mode.
        // At t = 0: load jumps to -10 (after[0] = -10) -> d = -10 / 1000 = -0.01, s = -10 - (-1) = -9.
        // Held at -10 to t = 0.02, then jumps to +2 (after[1] = +2) -> open gap, d = 2 / 100 = 0.02?
        // Wait: static mode has unit stiffness 1 in modal coords: q_s = p - psi * s.
        // Since d = psi * q_s = q_s, and s = P(d) - k_e d:
        //   closed (d < 0): d = p - (k - k_e) d => d = p / (1 + k - k_e).
        //   open   (d > 0): d = p - (-k_e d)    => d = p / (1 - k_e).
        // Use k_e = 0.2, k = 1.0, open = 0.0 so both 1 + k - k_e = 1.8 and 1 - k_e = 0.8 are positive.
        let k_e = 0.2;
        let k_gap = 1.0;
        let setup = ModalSetup {
            times: vec![0.0, 0.02, 0.04],
            output: vec![0, 1, 2],
            modes: vec![0, 1],
            mode_info: vec![
                None,
                Some(Mode {
                    omega: 10.0,
                    zeta: 0.0,
                }),
            ],
            after: vec![vec![-9.0, 4.0, 4.0], vec![0.0, 0.0, 0.0]],
            before: vec![vec![0.0, -9.0, 4.0], vec![0.0, 0.0, 0.0]],
            notes: Vec::new(),
        };
        let links = [FastLink {
            label: "link G U1".into(),
            k_lin: k_e,
            law: Law::Compression {
                k: k_gap,
                opening: 0.0,
            },
        }];
        let stop = AtomicBool::new(false);
        let out = integrate_fast_with_limit(
            setup,
            &[1.0, 0.0],
            &links,
            fresh_kept(1),
            |_| vec![None],
            1e-12,
            0.02,
            0.02,
            MAX_ITER,
            &stop,
        )
        .unwrap();
        let q = &out.coordinates.motion[0].q;
        assert!((q[0] - (-9.0 / 1.8)).abs() < 1e-12);
        assert!((q[1] - (-9.0 / 1.8)).abs() < 1e-12);
        assert!((q[2] - (4.0 / 0.8)).abs() < 1e-12);
        assert!((out.extra[0] - (-4.0)).abs() < 1e-12);
        assert!((out.extra[2] - (-1.0)).abs() < 1e-12);
    }

    #[test]
    fn two_coupled_gaps_on_one_dynamic_and_two_static_modes_match_hand_solve() {
        // 1 dynamic mode (w = 8, zeta = 0.02) + 2 static modes with full psi, 2 gaps.
        // Hand solve: try all 4 combinations of (open/closed) for the 2 gaps and pick the unique consistent one.
        let m = Mode {
            omega: 8.0,
            zeta: 0.02,
        };
        let h = 0.01;
        let phi = [
            0.6, -0.4, // dynamic mode
            0.8, 0.5, // static mode 1
            -0.3, 0.9, // static mode 2
        ];
        let k_e = [0.1, 0.15];
        let k_gap = [4.0, 3.0];
        let open = [0.002, 0.001];
        let p_end = [-5.0, -3.0, 2.0];

        let (qt0, vt0) = step(m, 0.0, 0.0, 0.0, p_end[0], h);
        let (w0, wv0) = step(m, 0.0, 0.0, 0.0, 1.0, h);
        let qt = [qt0, p_end[1], p_end[2]];
        let w = [w0, 1.0, 1.0];
        let g = build_g(&phi, 2, &w);
        let d_free = [
            phi[0] * qt[0] + phi[2] * qt[1] + phi[4] * qt[2],
            phi[1] * qt[0] + phi[3] * qt[1] + phi[5] * qt[2],
        ];

        // Exact check over all 4 combinations of gap states (c0, c1 in {false, true}).
        let mut exact: Option<([f64; 2], [f64; 2])> = None;
        for c0 in [false, true] {
            for c1 in [false, true] {
                let k = [
                    if c0 { k_gap[0] } else { 0.0 },
                    if c1 { k_gap[1] } else { 0.0 },
                ];
                let dk = [k[0] - k_e[0], k[1] - k_e[1]];
                let c_const = [
                    if c0 { k_gap[0] * open[0] } else { 0.0 },
                    if c1 { k_gap[1] * open[1] } else { 0.0 },
                ];
                // s = dk * d + c_const, d = d_free - G * s => (I + G * diag(dk)) d = d_free - G * c_const.
                let a00 = 1.0 + g[0] * dk[0];
                let a01 = g[1] * dk[1];
                let a10 = g[2] * dk[0];
                let a11 = 1.0 + g[3] * dk[1];
                let r0 = d_free[0] - (g[0] * c_const[0] + g[1] * c_const[1]);
                let r1 = d_free[1] - (g[2] * c_const[0] + g[3] * c_const[1]);
                let det = a00 * a11 - a01 * a10;
                let d0 = (a11 * r0 - a01 * r1) / det;
                let d1 = (-a10 * r0 + a00 * r1) / det;
                let ok0 = (d0 + open[0] < 0.0) == c0;
                let ok1 = (d1 + open[1] < 0.0) == c1;
                if ok0 && ok1 {
                    let s0 = dk[0] * d0 + c_const[0];
                    let s1 = dk[1] * d1 + c_const[1];
                    exact = Some(([d0, d1], [s0, s1]));
                }
            }
        }
        let (d_ex, s_ex) = exact.expect("unique consistent gap state");
        let q0_ex = qt[0] - w[0] * (phi[0] * s_ex[0] + phi[1] * s_ex[1]);
        let v0_ex = vt0 - wv0 * (phi[0] * s_ex[0] + phi[1] * s_ex[1]);

        let setup = ModalSetup {
            times: vec![0.0, h],
            output: vec![0, 1],
            modes: vec![0, 1, 2],
            mode_info: vec![Some(m), None, None],
            after: vec![
                vec![0.0, p_end[0]],
                vec![0.0, p_end[1]],
                vec![0.0, p_end[2]],
            ],
            before: vec![
                vec![0.0, p_end[0]],
                vec![0.0, p_end[1]],
                vec![0.0, p_end[2]],
            ],
            notes: Vec::new(),
        };
        let links = [
            FastLink {
                label: "link G1 U1".into(),
                k_lin: k_e[0],
                law: Law::Compression {
                    k: k_gap[0],
                    opening: open[0],
                },
            },
            FastLink {
                label: "link G2 U1".into(),
                k_lin: k_e[1],
                law: Law::Compression {
                    k: k_gap[1],
                    opening: open[1],
                },
            },
        ];
        let stop = AtomicBool::new(false);
        let out = integrate_fast_with_limit(
            setup,
            &phi,
            &links,
            fresh_kept(2),
            |_| vec![None; 2],
            1e-12,
            h,
            h,
            MAX_ITER,
            &stop,
        )
        .unwrap();
        assert!(out.stopped.is_none());
        assert!((out.coordinates.motion[0].q[1] - q0_ex).abs() < 1e-12);
        assert!((out.coordinates.motion[0].rate[1] - v0_ex).abs() < 1e-11);
        assert!((out.extra[2] - s_ex[0]).abs() < 1e-11);
        assert!((out.extra[3] - s_ex[1]).abs() < 1e-11);
        let d0_got: f64 = (0..3)
            .map(|n| phi[n * 2] * out.coordinates.motion[n].q[1])
            .sum();
        let d1_got: f64 = (0..3)
            .map(|n| phi[n * 2 + 1] * out.coordinates.motion[n].q[1])
            .sum();
        assert!((d0_got - d_ex[0]).abs() < 1e-12);
        assert!((d1_got - d_ex[1]).abs() < 1e-12);
    }

    #[test]
    fn singular_matrix_fails_balance_and_stops_at_min_substep() {
        // Static mode with psi = 1, k_lin = 1.0, open gap k = 0 => D = -1, G = 1, 1 + D G = 0 (singular!).
        let setup = ModalSetup {
            times: vec![0.0, 0.01],
            output: vec![0, 1],
            modes: vec![0, 1],
            mode_info: vec![
                Some(Mode {
                    omega: 10.0,
                    zeta: 0.0,
                }),
                None,
            ],
            after: vec![vec![0.0, 0.0], vec![0.0, 5.0]],
            before: vec![vec![0.0, 0.0], vec![0.0, 5.0]],
            notes: Vec::new(),
        };
        let links = [FastLink {
            label: "link GAP7 U1".into(),
            k_lin: 1.0,
            law: Law::Compression {
                k: 10.0,
                opening: 0.0,
            },
        }];
        let stop = AtomicBool::new(false);
        let out = integrate_fast_with_limit(
            setup,
            &[0.0, 1.0],
            &links,
            fresh_kept(1),
            |_| vec![None],
            1e-5,
            0.01,
            0.01,
            MAX_ITER,
            &stop,
        )
        .unwrap();
        let reason = out
            .stopped
            .expect("singular system must stop at min substep");
        assert!(
            reason.contains("no balance of the links' forces in 40 iterations (link GAP7 U1)"),
            "unexpected reason: {reason}"
        );
        assert_eq!(out.coordinates.times.len(), 1);
    }

    #[test]
    fn stopped_with_one_iteration_allowed() {
        let m = Mode {
            omega: 20.0,
            zeta: 0.0,
        };
        let n_steps = 10;
        let dt = 0.02;
        let times: Vec<f64> = (0..=n_steps).map(|k| k as f64 * dt).collect();
        let load: Vec<f64> = times.iter().map(|&t| -50.0 * (10.0 * t).sin()).collect();
        let setup = ModalSetup {
            times,
            output: (0..=n_steps).collect(),
            modes: vec![0],
            mode_info: vec![Some(m)],
            before: vec![load.clone()],
            after: vec![load],
            notes: Vec::new(),
        };
        let link = FastLink {
            label: "link GAP U1".into(),
            k_lin: 100.0,
            law: Law::Compression {
                k: 2000.0,
                opening: 0.001,
            },
        };
        let stop = AtomicBool::new(false);
        let out = integrate_fast_with_limit(
            setup,
            &[1.0],
            &[link],
            fresh_kept(1),
            |_| vec![None],
            1e-12,
            dt,
            dt,
            1,
            &stop,
        )
        .unwrap();
        let reason = out.stopped.expect("expected stop with 1 iteration allowed");
        assert!(
            reason.starts_with("stopped at t = ")
                && reason.contains("no balance of the links' forces in 1 iterations (link GAP U1)"),
            "unexpected stop reason: {reason}"
        );
        assert!(out.coordinates.times.len() < n_steps + 1);
    }
}
