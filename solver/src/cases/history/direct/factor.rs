use super::*;

/// The effective matrix of a nonlinear direct history kept between its factorizations: its storage
/// (cleared and refilled at each), where each block's entries land on the pattern, and the mass's entries
/// with their places; all worked out once per case, on first use.
#[derive(Default)]
pub(super) struct Effective {
    pub(super) matrix: Option<SymMatrix>,
    pub(super) scatter: Scatter,
    /// The carried mass's upper triangle in its entries' order: (place, value).
    pub(super) mass: Option<Vec<(usize, f64)>>,
    /// For the tests: each assembly checked against today's, entry by entry (the factorizations checked
    /// and the entries whose bits differ).
    #[cfg(test)]
    pub(super) check: Option<(usize, usize)>,
}

/// Operation counts (multiplications + additions, matching [`crate::sparse::Pattern::operations`])
/// used by the `"kept"` factor policy to compare making a new factorization against continuing on
/// the factor in use. Everything is counted from the model's pattern, matrices, and components —
/// never timed, so decisions repeat identically on any machine and any thread count.
#[derive(Clone, Copy, Debug)]
pub(super) struct KeptCost {
    /// One new factorization `F`: `Pattern::operations()` + entries added to assemble `K_eff` +
    /// one sparse solve per modal damping mode.
    pub(super) factor: f64,
    /// One sparse solve on the kept factor (both forward and backward sweeps over
    /// `Pattern::factor_entries()`).
    pub(super) solve: f64,
    /// One structure evaluation in `trial` (the components and the matrix products).
    pub(super) evaluation: f64,
}

impl KeptCost {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn new(
        k_fixed: &SymMatrix,
        k_el_base: &SymMatrix,
        k_damp: Option<&SymMatrix>,
        m_mat: &SymSparse,
        a0_ray: f64,
        a1_ray: f64,
        modal_modes: usize,
        laws: Option<&Laws>,
        contact_damping: &[(usize, f64)],
        tangent_fibers: &[usize],
    ) -> Self {
        let pattern = k_fixed.pattern();
        let n = pattern.len();
        // Both triangular sweeps (forward L y = b and backward L^T x = z) touch each factor entry
        // with one multiply and one add (2 ops per sweep = 4 ops per entry).
        let solve = 4.0 * pattern.factor_entries() as f64;

        // Entries added to assemble K_eff: k_fixed, component blocks, optional k_damp and its
        // nonlinear damping updates, and upper-triangle mass entries.
        let mut assembly_entries = pattern.entries();
        if let Some(laws) = laws {
            for c in &laws.components {
                let m = c.b.len();
                assembly_entries += m * (m + 1) / 2;
            }
            if a1_ray != 0.0 {
                for &(ci, _) in contact_damping {
                    let m = laws.components[ci].b.len();
                    assembly_entries += m * (m + 1) / 2;
                }
                for &ci in tangent_fibers {
                    let m = laws.components[ci].b.len();
                    assembly_entries += m * (m + 1) / 2;
                }
            }
        }
        if a1_ray != 0.0 {
            if let Some(kd) = k_damp {
                assembly_entries += kd.pattern().entries();
            }
        }
        assembly_entries += m_mat.entries.iter().filter(|&&(i, j, _)| i <= j).count();

        let factor =
            pattern.operations() + 2.0 * assembly_entries as f64 + modal_modes as f64 * solve;

        // One structure evaluation in `trial`: inertia M*a, elastic K*u, Rayleigh/modal damping
        // products, and component law evaluations.
        let mut eval_ops = 2.0 * m_mat.entries.len() as f64
            + (4 * k_el_base.pattern().entries()).saturating_sub(2 * n) as f64;
        if a0_ray != 0.0 {
            eval_ops += 2.0 * m_mat.entries.len() as f64;
        }
        if a1_ray != 0.0 {
            if let Some(kd) = k_damp {
                eval_ops += (4 * kd.pattern().entries()).saturating_sub(2 * n) as f64;
            }
        }
        if modal_modes > 0 {
            eval_ops += 4.0 * (n * modal_modes) as f64;
        }
        if let Some(laws) = laws {
            eval_ops += laws.components.len() as f64 * COMPONENT_OPS;
        }

        Self {
            factor,
            solve,
            evaluation: eval_ops,
        }
    }

    /// Iterations still needed on the kept factor to reach `stop` from `unbalance`, given
    /// convergence ratio `rate = unbalance / prev_unbalance`; infinite when `rate >= 1` or not
    /// finite.
    pub(super) fn needed(unbalance: f64, prev_unbalance: f64, stop: f64) -> f64 {
        let rate = unbalance / prev_unbalance;
        if !rate.is_finite() || rate >= 1.0 {
            f64::INFINITY
        } else if rate <= 0.0 {
            0.0
        } else {
            (stop / unbalance).ln() / rate.ln()
        }
    }

    /// Whether a new factorization costs less than finishing on the kept one:
    /// `(needed - 2) * I > F`, where `I = solve + avg_evals * evaluation`.
    pub(super) fn cheaper_to_factor(
        &self,
        unbalance: f64,
        prev_unbalance: f64,
        stop: f64,
        avg_evals: f64,
    ) -> bool {
        let needed = Self::needed(unbalance, prev_unbalance, stop);
        let iter_cost = self.solve + avg_evals * self.evaluation;
        needed.is_infinite() || (needed - 2.0) * iter_cost > self.factor
    }
}

impl<'a> NonlinearDirect<'a> {
    /// Size the substep takes against the cached factor (EQ6-NL, mirroring `LinearDirect`):
    /// - within `1e-12` of the factor's size: `h` unchanged (a4's rule, so cases below `1e-12`
    ///   keep their bytes);
    /// - within [`SAME_SIZE`] (`1e-9`) of it: the factor's own size `ch` (grid round-off: no
    ///   extra "size" factorization under either `"exact"` or `"kept"`, and the step's
    ///   coefficients match that factor);
    /// - otherwise: `h` (a new factor with reason `"size"`).
    pub(super) fn step_size(&self, h: f64) -> f64 {
        if let Some(ch) = self.cached_h.filter(|_| self.factor.is_some()) {
            let off = (h - ch).abs();
            if off <= 1e-12 * ch.max(h) {
                return h;
            }
            if off <= SAME_SIZE * ch.max(h) {
                return ch;
            }
        }
        h
    }

    /// Ensures the cached factorization matches `(h, set, slopes)` (after [`Self::step_size`] has
    /// resolved `h` against [`SAME_SIZE`]).
    /// Returns `Ok(Ok(()))` on success, `Ok(Err(reason))` if the tangent is singular, or `Err(e)`
    /// on a fatal setup error.
    pub(super) fn ensure_factor(
        &mut self,
        h: f64,
        set: &[u32],
        slopes: &[f64],
    ) -> Result<Result<(), String>, Error> {
        let same_h = self
            .cached_h
            .is_some_and(|ch| (h - ch).abs() <= 1e-12 * ch.max(h));
        let same_set = self.cached_set.as_deref() == Some(set);
        let same_slopes = self.cached_slopes == slopes;
        if same_h && same_set && same_slopes && self.factor.is_some() {
            return Ok(Ok(()));
        }
        let reason = self.factor_reason(h, same_h, same_set, same_slopes);
        self.make_factor(h, set, slopes, reason)
    }

    /// Average structure evaluations per iteration across the case so far: one full-step
    /// evaluation per iteration plus the average line-search evaluations (`kink + halving`) per
    /// solve. Uses only counters already carried in the restart state.
    pub(super) fn evals_per_iter(&self) -> f64 {
        let e = self.line_search.get().evaluations;
        1.0 + (e.kink + e.halving) as f64 / self.solves.max(1) as f64
    }

    /// The kept policy's factor for an iteration: keeps the factor in use while the substep size
    /// is the same, no stiff component (a hinge's, a gap's, a hook's) is on another branch than
    /// in it, no branch was just switched at the committed point, and either this is the first
    /// iteration of the substep or `(needed - 2) * I <= F`. Returns `Ok(Ok(true))` when the
    /// factor in use was kept, `Ok(Ok(false))` when a new factor was made.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn kept_factor(
        &mut self,
        h: f64,
        set: &[u32],
        slopes: &[f64],
        iter: usize,
        unbalance: f64,
        prev_unbalance: f64,
        switched: bool,
    ) -> Result<Result<bool, String>, Error> {
        let same_h = self
            .cached_h
            .is_some_and(|ch| (h - ch).abs() <= 1e-12 * ch.max(h));
        if self.factor.is_none() || !same_h {
            return Ok(self.ensure_factor(h, set, slopes)?.map(|()| false));
        }
        let factor_set = self.cached_set.as_deref().unwrap_or(&[]);
        let exact = factor_set == set && self.cached_slopes == slopes;
        if exact {
            return Ok(Ok(true));
        }
        let reason = if switched
            || factor_set
                .iter()
                .zip(set)
                .zip(&self.stiff)
                .any(|((a, b), &stiff)| stiff && a != b)
        {
            FactorReason::Branch
        } else if iter > 1
            && self.kept_cost.cheaper_to_factor(
                unbalance,
                prev_unbalance,
                self.tol,
                self.evals_per_iter(),
            )
        {
            FactorReason::Cost
        } else {
            return Ok(Ok(true));
        };
        Ok(self.make_factor(h, set, slopes, reason)?.map(|()| false))
    }

    /// Makes the effective tangent at `(h, set, slopes)` and factorizes it, counted under `reason`.
    pub(super) fn make_factor(
        &mut self,
        h: f64,
        set: &[u32],
        slopes: &[f64],
        reason: FactorReason,
    ) -> Result<Result<(), String>, Error> {
        let assembly = Watch::start();

        self.woodbury = None;
        self.factor = None;
        self.mended.clear();

        let c_c = self.gamma / (self.beta * h);
        let w = self.weight;

        let k_eff = self.effective_matrix(h, set, slopes);
        self.add_time(|t| t.assembly += assembly.seconds());
        #[cfg(test)]
        self.check_effective(&k_eff, h, set, slopes);

        let factorizing = Watch::start();
        let factor = if self.mend {
            let (indef, found) = k_eff.factorize_indefinite_mended();
            self.record.made(&indef.0, indef.2, indef.3, &found);
            self.mended = found;
            indef.0
        } else {
            match k_eff.factorize_indefinite() {
                Ok(indef) => {
                    self.record.made(&indef.0, indef.2, indef.3, &[]);
                    indef.0
                }
                Err(eq) => {
                    self.record.failed_at(eq);
                    self.failed_try = Some((h, reason));
                    self.effective.matrix = Some(k_eff);
                    self.add_time(|t| t.factorization += factorizing.seconds());
                    return Ok(Err(format!(
                        "effective dynamic tangent is singular at equation {eq}"
                    )));
                }
            }
        };
        if let Some(md) = &self.modal_damp {
            let wb = WoodburyFactor::build(&factor, md, w * c_c, self.woodbury_limit)?;
            self.modal_bytes = self.modal_bytes.max(md.bytes() + wb.bytes());
            self.woodbury = Some(wb);
        }
        self.add_time(|t| t.factorization += factorizing.seconds());
        self.factor_bytes = self.factor_bytes.max(8 * k_eff.pattern().factor_entries());
        self.effective.matrix = Some(k_eff);
        self.factor = Some(factor);
        self.cached_h = Some(h);
        self.cached_set = Some(set.to_vec());
        self.cached_slopes = slopes.to_vec();
        self.factorizations += 1;
        self.reasons.add(reason);
        self.attempt.factorizations.add(reason);
        self.failed_try = None;
        Ok(Ok(()))
    }

    /// The effective tangent at `(h, set, slopes)`: `w K_fixed`, the components' blocks (times `w`), the
    /// damping matrix, the damping blocks, then the mass, added into each entry in that order; on the
    /// storage kept from the last factorization (cleared), each block's and the mass's entries at places looked up
    /// once per case.
    pub(super) fn effective_matrix(&mut self, h: f64, set: &[u32], slopes: &[f64]) -> SymMatrix {
        let c_m = 1.0 / (self.beta * h * h);
        let c_c = self.gamma / (self.beta * h);
        let w = self.weight;
        let map = &self.structure.map;
        let mut scatter = std::mem::take(&mut self.effective.scatter);

        let mut k_eff = match self.effective.matrix.take() {
            Some(mut k) => {
                k.clear();
                k
            }
            None => SymMatrix::with_resources(
                self.k_fixed.pattern().clone(),
                factor_resources_for(self.resources),
            ),
        };
        self.add_linear_tangent(&mut k_eff, w);
        if let Some(laws) = self.laws {
            let comp_blocks = laws.blocks_staged(
                self.origin.as_ref().map(|o| o.view as &dyn StageMask),
                &self.structure.elements(),
                &self.structure.ties,
                set,
                slopes,
            );
            // Each value times w, as the blocks were scaled in place before.
            let scale = ((w - 1.0).abs() > 1e-15).then_some(w);
            scatter.add(&comp_blocks, map, scale, &mut k_eff);
        }
        if self.a1_ray != 0.0 {
            if let Some(kd) = &self.k_damp {
                k_eff.add_scaled(kd, w * c_c * self.a1_ray);
            }
            if !self.contact_damping.is_empty() || !self.tangent_fibers.is_empty() {
                if let Some(laws) = self.laws {
                    for (ci, kc) in self.damping_changes(laws, set, slopes) {
                        let c = &laws.components[ci];
                        let blk = c.block(w * c_c * self.a1_ray * kc, &self.structure.ties);
                        scatter.add(std::slice::from_ref(&blk), map, None, &mut k_eff);
                    }
                }
            }
        }
        let m_scale = c_m + w * c_c * self.a0_ray;
        let mass = self.effective.mass.get_or_insert_with(|| {
            self.m_mat
                .entries
                .iter()
                .filter(|&&(i, j, _)| i <= j)
                .map(|&(i, j, v)| {
                    let p = k_eff
                        .position(i, j)
                        .expect("entry inside the matrix pattern");
                    (p, v)
                })
                .collect()
        });
        for &(p, v) in mass.iter() {
            k_eff.add_at(p, m_scale * v);
        }
        self.effective.scatter = scatter;
        k_eff
    }

    /// The effective tangent as a4 assembled it (a new matrix, each entry looked up), for the tests.
    #[cfg(test)]
    pub(super) fn effective_matrix_by_search(
        &self,
        h: f64,
        set: &[u32],
        slopes: &[f64],
    ) -> SymMatrix {
        let c_m = 1.0 / (self.beta * h * h);
        let c_c = self.gamma / (self.beta * h);
        let w = self.weight;

        let mut k_eff = SymMatrix::with_resources(
            self.k_fixed.pattern().clone(),
            factor_resources_for(self.resources),
        );
        self.add_linear_tangent(&mut k_eff, w);
        if let Some(laws) = self.laws {
            let mut comp_blocks = laws.blocks_staged(
                self.origin.as_ref().map(|o| o.view as &dyn StageMask),
                &self.structure.elements(),
                &self.structure.ties,
                set,
                slopes,
            );
            if (w - 1.0).abs() > 1e-15 {
                for blk in &mut comp_blocks {
                    for v in &mut blk.k {
                        *v *= w;
                    }
                }
            }
            assemble(&comp_blocks, &self.structure.map, &mut k_eff);
        }
        if self.a1_ray != 0.0 {
            if let Some(kd) = &self.k_damp {
                k_eff.add_scaled(kd, w * c_c * self.a1_ray);
            }
            if !self.contact_damping.is_empty() || !self.tangent_fibers.is_empty() {
                if let Some(laws) = self.laws {
                    let mut c_blocks = Vec::new();
                    for (ci, kc) in self.damping_changes(laws, set, slopes) {
                        let c = &laws.components[ci];
                        c_blocks.push(c.block(w * c_c * self.a1_ray * kc, &self.structure.ties));
                    }
                    if !c_blocks.is_empty() {
                        assemble(&c_blocks, &self.structure.map, &mut k_eff);
                    }
                }
            }
        }
        let m_scale = c_m + w * c_c * self.a0_ray;
        for &(i, j, v) in &self.m_mat.entries {
            if i <= j {
                k_eff.add(i, j, m_scale * v);
            }
        }
        k_eff
    }

    /// When the test asks for it: the assembly against a4's, entry by entry to the bit.
    #[cfg(test)]
    pub(super) fn check_effective(
        &mut self,
        k_eff: &SymMatrix,
        h: f64,
        set: &[u32],
        slopes: &[f64],
    ) {
        let Some((checked, differ)) = self.effective.check else {
            return;
        };
        let by_search = self.effective_matrix_by_search(h, set, slopes);
        assert_eq!(by_search.values().len(), k_eff.values().len());
        let off = by_search
            .values()
            .iter()
            .zip(k_eff.values())
            .filter(|(a, b)| a.to_bits() != b.to_bits())
            .count();
        self.effective.check = Some((checked + 1, differ + off));
    }

    /// Why a factorization at `(h, set, slopes)` is made, from what differs from the factor before (the
    /// `same_*` flags compare with it): the first of the case; else a new size (also against a
    /// factorization that failed since); else a new set; else new slopes. The same key as the factor before
    /// means a failed factorization dropped it: the reason is that one's.
    pub(super) fn factor_reason(
        &self,
        h: f64,
        same_h: bool,
        same_set: bool,
        same_slopes: bool,
    ) -> FactorReason {
        let near = |a: f64| (h - a).abs() <= 1e-12 * a.max(h);
        if self.cached_h.is_none() {
            FactorReason::Start
        } else if !same_h || self.failed_try.is_some_and(|(fh, _)| !near(fh)) {
            FactorReason::Size
        } else if !same_set {
            FactorReason::Branch
        } else if !same_slopes {
            FactorReason::Slopes
        } else {
            self.failed_try.map_or(FactorReason::Size, |(_, r)| r)
        }
    }
}
