//! Right-preconditioned GMRES for solving `(S + D) x = b` using a factorized symmetric part `S`.
//!
//! With `z = S^-1 q`, the product is `(S + D) z = q + D z`, so only the one-sided part `D` is
//! applied at each inner step.

const MAX_STEPS: usize = 30;
const TOL: f64 = 1e-6;
const BREAKDOWN: f64 = 1e-14;

fn norm(v: &[f64]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Solves `(S + D) x = b` in at most 30 inner steps, returning `(x, steps)`.
///
/// - `solve_s`: solves `S z = rhs` in place.
/// - `apply_d`: computes `out = D z` (overwriting `out`).
/// - `b = 0` returns a zero vector in 0 steps.
/// - `D = 0` returns `S^-1 b` to the bit in 1 step.
pub fn solve(
    b: &[f64],
    mut solve_s: impl FnMut(&mut [f64]),
    mut apply_d: impl FnMut(&[f64], &mut [f64]),
) -> (Vec<f64>, usize) {
    let n = b.len();
    let beta = norm(b);
    if beta == 0.0 {
        return (vec![0.0; n], 0);
    }

    // First step directly on `b`: when D z == 0, return S^-1 b to the bit in 1 step.
    let mut z0 = b.to_vec();
    solve_s(&mut z0);
    let mut dz = vec![0.0; n];
    apply_d(&z0, &mut dz);
    if dz.iter().all(|&v| v == 0.0) {
        return (z0, 1);
    }

    let max_k = MAX_STEPS.min(n.max(1));
    let mut q: Vec<Vec<f64>> = Vec::with_capacity(max_k + 1);
    let mut z: Vec<Vec<f64>> = Vec::with_capacity(max_k);
    let mut h = vec![[0.0; MAX_STEPS]; MAX_STEPS + 1];
    let mut cs = [0.0; MAX_STEPS];
    let mut sn = [0.0; MAX_STEPS];
    let mut g = [0.0; MAX_STEPS + 1];
    g[0] = beta;

    let inv_beta = 1.0 / beta;
    q.push(b.iter().map(|&v| v * inv_beta).collect());

    let mut z0 = Some(z0);
    let mut w = vec![0.0; n];
    let mut steps = 0;

    for k in 0..max_k {
        steps = k + 1;
        if let Some(mut z_first) = z0.take() {
            for v in &mut z_first {
                *v *= inv_beta;
            }
            for i in 0..n {
                w[i] = q[0][i] + dz[i] * inv_beta;
            }
            z.push(z_first);
        } else {
            let mut zk = q[k].clone();
            solve_s(&mut zk);
            apply_d(&zk, &mut dz);
            for i in 0..n {
                w[i] = q[k][i] + dz[i];
            }
            z.push(zk);
        }

        // Twice-orthogonalized modified Gram-Schmidt. `w` comes from a unit vector: its size has no unit.
        let before = norm(&w);
        for _ in 0..2 {
            for i in 0..=k {
                let c = dot(&q[i], &w);
                h[i][k] += c;
                for (wi, &qi) in w.iter_mut().zip(&q[i]) {
                    *wi -= c * qi;
                }
            }
        }
        let h_next = norm(&w);
        h[k + 1][k] = h_next;

        // Apply previous Givens rotations to column k of H.
        for i in 0..k {
            let t = cs[i] * h[i][k] + sn[i] * h[i + 1][k];
            h[i + 1][k] = -sn[i] * h[i][k] + cs[i] * h[i + 1][k];
            h[i][k] = t;
        }
        // New Givens rotation to zero h[k + 1][k].
        let r = h[k][k].hypot(h[k + 1][k]);
        if r > 0.0 {
            cs[k] = h[k][k] / r;
            sn[k] = h[k + 1][k] / r;
            h[k][k] = r;
            h[k + 1][k] = 0.0;
            g[k + 1] = -sn[k] * g[k];
            g[k] *= cs[k];
        }

        if g[k + 1].abs() <= TOL * beta || h_next <= BREAKDOWN * before {
            break;
        }
        if k + 1 < max_k {
            let inv_h = 1.0 / h_next;
            q.push(w.iter().map(|&v| v * inv_h).collect());
        }
    }

    // Back-substitution for upper-triangular H[0..steps][0..steps] * y = g[0..steps].
    let mut y = vec![0.0; steps];
    for i in (0..steps).rev() {
        let mut s = g[i];
        for j in (i + 1)..steps {
            s -= h[i][j] * y[j];
        }
        y[i] = if h[i][i].abs() > 0.0 {
            s / h[i][i]
        } else {
            0.0
        };
    }

    let mut x = vec![0.0; n];
    for (k, &yk) in y.iter().enumerate() {
        for (xi, &zki) in x.iter_mut().zip(&z[k]) {
            *xi += yk * zki;
        }
    }
    (x, steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zero_rhs_and_zero_d_exact_to_the_bit() {
        let (x0, s0) = solve(&[0.0; 4], |_| unreachable!(), |_, _| unreachable!());
        assert_eq!(s0, 0);
        assert_eq!(x0, vec![0.0; 4]);

        let diag = [2.0, 5.0, 0.5, 3.0, 7.0, 1.5];
        let b = [1.3, -2.7, 0.9, 4.1, -0.5, 2.2];
        let mut want = b.to_vec();
        for (v, &d) in want.iter_mut().zip(&diag) {
            *v /= d;
        }
        let (x, steps) = solve(
            &b,
            |v| {
                for (vi, &d) in v.iter_mut().zip(&diag) {
                    *vi /= d;
                }
            },
            |_, out| out.fill(0.0),
        );
        assert_eq!(steps, 1);
        for (a, b) in x.iter().zip(&want) {
            assert_eq!(a.to_bits(), b.to_bits());
        }
    }

    #[test]
    fn solves_6x6_with_one_sided_d_within_6_steps() {
        let s_diag = [10.0, 12.0, 8.0, 15.0, 9.0, 11.0];
        let d = [
            [0.0, 1.5, 0.0, 0.0, -0.4, 0.0],
            [0.0, 0.0, 2.0, 0.0, 0.0, 0.3],
            [0.0, 0.0, 0.0, -1.2, 0.0, 0.0],
            [0.5, 0.0, 0.0, 0.0, 1.8, 0.0],
            [0.0, -0.7, 0.0, 0.0, 0.0, 1.1],
            [0.0, 0.0, 0.6, 0.0, 0.0, 0.0],
        ];
        let b = [1.0, -2.0, 3.0, -0.5, 2.5, -1.5];
        let (x, steps) = solve(
            &b,
            |v| {
                for (vi, &sd) in v.iter_mut().zip(&s_diag) {
                    *vi /= sd;
                }
            },
            |z, out| {
                for r in 0..6 {
                    out[r] = (0..6).map(|c| d[r][c] * z[c]).sum();
                }
            },
        );
        assert!(steps <= 6, "took {steps} steps");
        let mut res = [0.0; 6];
        for r in 0..6 {
            let ax = s_diag[r] * x[r] + (0..6).map(|c| d[r][c] * x[c]).sum::<f64>();
            res[r] = ax - b[r];
        }
        assert!(norm(&res) <= 1e-6 * norm(&b), "residual = {}", norm(&res));
    }
}
