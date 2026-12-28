use super::*;

/// Modal damping term `C_m = U diag(c) U^T` where column `i` of `U` (n x r) is `M phi_i`
/// and `c[i] = 2 zeta_i omega_i > 0`.
pub(super) struct ModalDampingTerm {
    pub(super) n: usize,
    pub(super) r: usize,
    /// Equation-major `u_mat[eq * r + i] = (M phi_i)[eq]`.
    pub(super) u_mat: Vec<f64>,
    /// `2 * zeta_i * omega_i` for each active mode `i`.
    pub(super) c: Vec<f64>,
    /// Index into `modal.modes` for each active mode `i`.
    pub(super) modes: Vec<usize>,
}

impl ModalDampingTerm {
    /// Builds modal damping from `modal` and the case's damping definition. Returns `None` when
    /// no mode has nonzero damping.
    pub(super) fn new(
        structure: &Structure<'_>,
        case: &HistoryCase,
        modal: &ModalResults,
        m_mat: &SymSparse,
        resources: Resources,
        what: &str,
    ) -> Result<(Option<Self>, Vec<String>), Error> {
        let mut notes = Vec::new();
        let mut finite: Vec<(usize, usize, f64)> = Vec::new();
        for (idx, md) in modal.modes.iter().enumerate() {
            if md.static_mode {
                continue;
            }
            if !(md.eigenvalue > 0.0) {
                return Err(Error::Invalid(format!(
                    "{what}: mode {} of modal case {} has an eigenvalue of {:.4e}: the structure is not stable on \
                     its stiffness",
                    md.mode, modal.id, md.eigenvalue
                )));
            }
            finite.push((idx, md.mode, md.eigenvalue.sqrt()));
        }
        if finite.is_empty() {
            return Err(Error::Invalid(format!(
                "{what}: modal case {} has no modes with mass",
                modal.id
            )));
        }
        let numbered: Vec<(usize, f64)> = finite.iter().map(|&(_, num, w)| (num, w)).collect();
        let zetas = damping::ratios(case.damping.as_ref(), &numbered);

        // Log unmodeled mass above the computed modes.
        let mut unmodeled = Vec::new();
        for (d, name) in ["UX", "UY", "UZ"].iter().enumerate() {
            if modal.free_mass[d] > 0.0 {
                let carried: f64 = finite
                    .iter()
                    .map(|&(idx, _, _)| modal.modes[idx].mass_ratio[d])
                    .sum();
                let left = ((1.0 - carried) * 100.0).max(0.0);
                if left > 0.05 {
                    unmodeled.push(format!("{name} {left:.1}%"));
                }
            }
        }
        if !unmodeled.is_empty() {
            notes.push(format!(
                "{what}: modal damping covers {} mode(s); unmodeled mass receiving no modal damping: {}",
                finite.len(),
                unmodeled.join(", ")
            ));
        }

        let active: Vec<(usize, f64)> = finite
            .iter()
            .zip(&zetas)
            .filter_map(|(&(idx, _, omega), &zeta)| {
                let ci = 2.0 * zeta * omega;
                (ci > 0.0).then_some((idx, ci))
            })
            .collect();
        if active.is_empty() {
            return Ok((None, notes));
        }

        let n = structure.map.n_eq;
        let r = active.len();
        let mut phi_mat = vec![0.0f64; n * r];
        let mut c = Vec::with_capacity(r);
        let mut modes = Vec::with_capacity(r);
        for (col, &(idx, ci)) in active.iter().enumerate() {
            let md = &modal.modes[idx];
            for (kk, eq) in structure.map.eq.iter().enumerate() {
                if let Some(e) = eq {
                    phi_mat[*e * r + col] = md.shape[kk / NDF].values.as_array()[kk % NDF];
                }
            }
            c.push(ci);
            modes.push(idx);
        }
        let u_mat = m_mat.mul_with(&phi_mat, r, resources);
        Ok((
            Some(Self {
                n,
                r,
                u_mat,
                c,
                modes,
            }),
            notes,
        ))
    }

    /// Computes `2 * zeta_i * omega_i * (phi_i^T M v)` for each active mode `i`.
    pub(super) fn modal_rates(&self, v: &[f64]) -> Vec<f64> {
        let mut p = vec![0.0f64; self.r];
        for eq in 0..self.n {
            let ve = v[eq];
            if ve == 0.0 {
                continue;
            }
            let row = &self.u_mat[eq * self.r..(eq + 1) * self.r];
            for (pi, &u) in p.iter_mut().zip(row) {
                *pi += u * ve;
            }
        }
        for (pi, &ci) in p.iter_mut().zip(&self.c) {
            *pi *= ci;
        }
        p
    }

    /// Computes `C_m * v = U diag(c) (U^T v)`.
    pub(super) fn apply(&self, v: &[f64]) -> Vec<f64> {
        let p = self.modal_rates(v);
        let mut out = vec![0.0f64; self.n];
        for eq in 0..self.n {
            let row = &self.u_mat[eq * self.r..(eq + 1) * self.r];
            out[eq] = row.iter().zip(&p).map(|(u, pi)| u * pi).sum();
        }
        out
    }

    /// Adds modal damping forces on tied (dependent) masses: at each dependent DOF `k = n * NDF + d`,
    /// `M_k * sum_i phi_i[k] * 2 * zeta_i * omega_i * (phi_i^T M v)`.
    pub(super) fn add_tied_forces(
        &self,
        own: &[bool],
        masses: &[[f64; NDF]],
        modal: &ModalResults,
        v: &[f64],
        out: &mut [f64],
    ) {
        let q = self.modal_rates(v);
        if q.iter().all(|&x| x == 0.0) {
            return;
        }
        for (n, mn) in masses.iter().enumerate() {
            for (d, &m) in mn.iter().enumerate() {
                let k = n * NDF + d;
                if m == 0.0 || own[k] {
                    continue;
                }
                let a_m: f64 = self
                    .modes
                    .iter()
                    .zip(&q)
                    .map(|(&idx, &qi)| modal.modes[idx].shape[n].values.as_array()[d] * qi)
                    .sum();
                out[k] += m * a_m;
            }
        }
    }

    /// The bytes it holds (the n x r block and the r damping rates), for the run log.
    pub(super) fn bytes(&self) -> usize {
        8 * (self.u_mat.len() + self.c.len())
    }
}

/// Low-rank Woodbury solver for `(A + scale * U diag(c) U^T) x = b`.
pub(super) enum WoodburyFactor {
    /// Direct Woodbury: stores `W = A^-1 U` (n x r) and dense LDL^T of `S = diag(1/(scale*c)) + U^T W`.
    Direct {
        w_mat: Vec<f64>,
        l_mat: Vec<f64>,
        d_vec: Vec<f64>,
    },
    /// Fallback when `W` does not fit the memory budget: fixed-point iteration on the unbalance.
    Iterative { scale: f64 },
}

impl WoodburyFactor {
    /// The bytes it holds, for the run log.
    pub(super) fn bytes(&self) -> usize {
        match self {
            WoodburyFactor::Direct {
                w_mat,
                l_mat,
                d_vec,
            } => 8 * (w_mat.len() + l_mat.len() + d_vec.len()),
            WoodburyFactor::Iterative { .. } => 0,
        }
    }

    pub(super) fn build(
        factor: &Factor,
        modal: &ModalDampingTerm,
        scale: f64,
        memory_limit: usize,
    ) -> Result<Self, Error> {
        let (n, r) = (modal.n, modal.r);
        let need_bytes = n.saturating_mul(r).saturating_mul(16);
        if need_bytes > memory_limit {
            return Ok(WoodburyFactor::Iterative { scale });
        }
        let mut w_mat = modal.u_mat.clone();
        factor.solve_many(&mut w_mat, r);
        // S = diag(1 / (scale * c_i)) + U^T W (symmetric r x r).
        let mut s = vec![0.0f64; r * r];
        for i in 0..r {
            s[i * r + i] = 1.0 / (scale * modal.c[i]);
        }
        for eq in 0..n {
            let u_row = &modal.u_mat[eq * r..(eq + 1) * r];
            let w_row = &w_mat[eq * r..(eq + 1) * r];
            for i in 0..r {
                let ui = u_row[i];
                if ui == 0.0 {
                    continue;
                }
                for j in i..r {
                    s[i * r + j] += ui * w_row[j];
                }
            }
        }
        for i in 0..r {
            for j in (i + 1)..r {
                s[j * r + i] = s[i * r + j];
            }
        }
        let (l_mat, d_vec) = dense_ldlt(&s, r).ok_or_else(|| {
            Error::Invalid("direct history: singular Woodbury modal damping matrix".into())
        })?;
        Ok(WoodburyFactor::Direct {
            w_mat,
            l_mat,
            d_vec,
        })
    }

    pub(super) fn solve(
        &self,
        factor: &Factor,
        modal: &ModalDampingTerm,
        rhs: &mut [f64],
        what: &str,
    ) -> Result<(), Error> {
        let (n, r) = (modal.n, modal.r);
        match self {
            WoodburyFactor::Direct {
                w_mat,
                l_mat,
                d_vec,
            } => {
                factor.solve(rhs);
                let mut z = vec![0.0f64; r];
                for eq in 0..n {
                    let ye = rhs[eq];
                    if ye == 0.0 {
                        continue;
                    }
                    let u_row = &modal.u_mat[eq * r..(eq + 1) * r];
                    for (zi, &u) in z.iter_mut().zip(u_row) {
                        *zi += u * ye;
                    }
                }
                dense_ldlt_solve(l_mat, d_vec, &mut z);
                for eq in 0..n {
                    let w_row = &w_mat[eq * r..(eq + 1) * r];
                    let corr: f64 = w_row.iter().zip(&z).map(|(w, zi)| w * zi).sum();
                    rhs[eq] -= corr;
                }
                Ok(())
            }
            WoodburyFactor::Iterative { scale } => {
                // Solve (A + scale * C_m) x = b by A dx_{k+1} = -scale * C_m * dx_k.
                const MAX_ITER: usize = 80;
                const TOL: f64 = 1e-13;
                factor.solve(rhs);
                let mut dx = rhs.to_vec();
                let mut norm_x = dot(rhs, rhs).sqrt();
                let mut last_rel = 0.0;
                for _ in 0..MAX_ITER {
                    let mut cm_dx = modal.apply(&dx);
                    for v in &mut cm_dx {
                        *v *= -*scale;
                    }
                    factor.solve(&mut cm_dx);
                    let norm_dx = dot(&cm_dx, &cm_dx).sqrt();
                    for (x, d) in rhs.iter_mut().zip(&cm_dx) {
                        *x += *d;
                    }
                    norm_x = norm_x.max(dot(rhs, rhs).sqrt());
                    if !norm_dx.is_finite() || !norm_x.is_finite() {
                        return Err(Error::Invalid(format!(
                            "{what}: modal damping iterative fallback diverged"
                        )));
                    }
                    last_rel = norm_dx / (1.0 + norm_x);
                    if norm_dx <= TOL * (1.0 + norm_x) {
                        return Ok(());
                    }
                    dx = cm_dx;
                }
                Err(Error::Invalid(format!(
                    "{what}: modal damping iterative fallback did not converge in {MAX_ITER} iterations \
                     (last relative update {last_rel:.3e})"
                )))
            }
        }
    }
}

/// Dense symmetric LDL^T factorization of an r x r matrix (unit lower triangular L, diagonal D).
pub(super) fn dense_ldlt(a: &[f64], r: usize) -> Option<(Vec<f64>, Vec<f64>)> {
    let mut l = vec![0.0f64; r * r];
    let mut d = vec![0.0f64; r];
    for j in 0..r {
        l[j * r + j] = 1.0;
        let mut sum = a[j * r + j];
        for k in 0..j {
            let ljk = l[j * r + k];
            sum -= ljk * ljk * d[k];
        }
        if !sum.is_finite() || sum.abs() <= 1e-30 {
            return None;
        }
        d[j] = sum;
        for i in (j + 1)..r {
            let mut s = a[i * r + j];
            for k in 0..j {
                s -= l[i * r + k] * l[j * r + k] * d[k];
            }
            l[i * r + j] = s / d[j];
        }
    }
    Some((l, d))
}

/// Solves `(L D L^T) x = b` in place.
pub(super) fn dense_ldlt_solve(l: &[f64], d: &[f64], b: &mut [f64]) {
    let r = d.len();
    for i in 0..r {
        let mut s = b[i];
        for k in 0..i {
            s -= l[i * r + k] * b[k];
        }
        b[i] = s;
    }
    for i in 0..r {
        b[i] /= d[i];
    }
    for i in (0..r).rev() {
        let mut s = b[i];
        for k in (i + 1)..r {
            s -= l[k * r + i] * b[k];
        }
        b[i] = s;
    }
}
