use super::*;

/// Computed once per attempt, also used if its best iterate is carried.
#[derive(Debug)]
pub(super) struct Predictor {
    pub(super) u_tilde: Vec<f64>,
    pub(super) v_pred: Vec<f64>,
    pub(super) q_star: Vec<f64>,
}

#[derive(Debug)]
pub(super) struct FailedAttempt {
    reason: String,
    predictor: Predictor,
}

/// Exact elastic strain energy integral `int_0^d f(s) ds` for a piecewise-linear elastic curve.
pub(super) fn multilinear_energy(points: &[[f64; 2]], d: f64) -> f64 {
    if d == 0.0 {
        return 0.0;
    }
    let eval = |x: f64| -> f64 {
        let inner = &points[1..points.len() - 1];
        let s = inner.iter().take_while(|p| p[0] <= x).count();
        let (a, b) = (points[s], points[s + 1]);
        a[1] + (x - a[0]) * (b[1] - a[1]) / (b[0] - a[0])
    };
    let (lo, hi, sign) = if d >= 0.0 {
        (0.0, d, 1.0)
    } else {
        (d, 0.0, -1.0)
    };
    let mut xs = Vec::with_capacity(points.len() + 2);
    xs.push(lo);
    for p in points {
        if p[0] > lo && p[0] < hi {
            xs.push(p[0]);
        }
    }
    xs.push(hi);
    let mut area = 0.0;
    for w in xs.windows(2) {
        area += 0.5 * (eval(w[0]) + eval(w[1])) * (w[1] - w[0]);
    }
    sign * area
}

/// Mutable kinematic, component-memory, and energy state carried across nonlinear direct substeps.
pub(super) struct NonlinearState {
    pub(super) u: Vec<f64>,
    pub(super) v: Vec<f64>,
    pub(super) a: Vec<f64>,
    pub(super) kept: Kept,
    pub(super) comp_d: Vec<f64>,
    pub(super) comp_force: Vec<f64>,
    /// Cumulative work `sum 0.5*(f0 + f1)*(d1 - d0)` per component (used for independent hysteretic work).
    pub(super) comp_work: Vec<f64>,
    pub(super) f_damp_prev: Vec<f64>,
    pub(super) work_in: f64,
    pub(super) work_damp: f64,
    pub(super) work_inertia: f64,
    pub(super) work_restore: f64,
}

impl NonlinearState {
    pub(super) fn rest(n_eq: usize, laws: Option<&Laws>) -> Self {
        let kept = laws.map_or_else(Kept::default, |l| l.fresh());
        let n_comp = laws.map_or(0, |l| l.components.len());
        let comp_force = laws.map_or_else(Vec::new, |l| {
            l.components
                .iter()
                .map(|c| match &c.law {
                    Law::Memory(_) => 0.0,
                    law => law.force(0.0),
                })
                .collect()
        });
        Self {
            u: vec![0.0; n_eq],
            v: vec![0.0; n_eq],
            a: vec![0.0; n_eq],
            kept,
            comp_d: vec![0.0; n_comp],
            comp_force,
            comp_work: vec![0.0; n_comp],
            f_damp_prev: vec![0.0; n_eq],
            work_in: 0.0,
            work_damp: 0.0,
            work_inertia: 0.0,
            work_restore: 0.0,
        }
    }

    /// Initialises a continued history from the end of a nonlinear static case: its total
    /// displacements, component forces and committed memory (no kinematic restart shift),
    /// zero velocity and zero acceleration, with pre-existing elastic strain energy in the energy
    /// balance datum (`work_in = E_el_0`, `work_restore = E_el_0`, `hysteretic = 0` at t = 0).
    pub(super) fn from_continued(
        structure: &Structure<'_>,
        stepper: &NonlinearDirect<'_>,
        laws: Option<&Laws>,
        continued: &ContinuedHistory,
    ) -> Self {
        let n_eq = structure.map.n_eq;
        let mut u = vec![0.0f64; n_eq];
        for (kk, eq) in structure.map.eq.iter().enumerate() {
            if let Some(e) = eq {
                u[*e] = continued.u[kk];
            }
        }
        let kept = match (&continued.kept, laws) {
            (Some(k), _) => k.clone(),
            (None, Some(l)) => l.fresh(),
            (None, None) => Kept::default(),
        };
        let n_comp = laws.map_or(0, |l| l.components.len());
        let mut comp_d = vec![0.0f64; n_comp];
        let mut comp_force = vec![0.0f64; n_comp];
        let mut comp_work = vec![0.0f64; n_comp];
        let mut e_el_0 = stepper.linear_energy(&u);
        let eval = stepper
            .origin
            .as_ref()
            .map(|o| o.view.eval(structure, o.base, &continued.u));
        if let Some(laws) = laws {
            for (i, c) in laws.components.iter().enumerate() {
                if stepper
                    .origin
                    .as_ref()
                    .is_some_and(|o| !o.view.components[i])
                {
                    continue;
                }
                let deformation = match &eval {
                    Some(v) => v.component_deformations(i, c, kept.free[i]),
                    None => c.deformations(&continued.u, kept.free[i]),
                };
                let d = deformation.own;
                // The host already contains EA/h. Replace its energy by the
                // recoverable energy from the continuing section state.
                if matches!(c.owner, Owner::Fiber(_)) {
                    e_el_0 -= 0.5 * c.k_lin * deformation.total * deformation.total;
                }
                comp_d[i] = d;
                match &c.law {
                    Law::Compression { k, opening } => {
                        let f = c.law.force(d);
                        comp_force[i] = f;
                        let pen = (d + opening).min(0.0);
                        let e_el = 0.5 * k * pen * pen;
                        comp_work[i] = e_el;
                        e_el_0 += e_el;
                    }
                    Law::Tension { k, opening } => {
                        let f = c.law.force(d);
                        comp_force[i] = f;
                        let ext = (d - opening).max(0.0);
                        let e_el = 0.5 * k * ext * ext;
                        comp_work[i] = e_el;
                        e_el_0 += e_el;
                    }
                    Law::Multilinear { points } => {
                        comp_force[i] = c.law.force(d);
                        let e_el = multilinear_energy(points, d);
                        comp_work[i] = e_el;
                        e_el_0 += e_el;
                    }
                    Law::Memory(hyst) => {
                        let f = kept.memory[i].as_ref().map_or(0.0, |m| m.force);
                        comp_force[i] = f;
                        let side = usize::from(f >= 0.0);
                        let k0 = hyst.backbone.initial_slope(side);
                        let e_el = if k0 > 0.0 { 0.5 * f * f / k0 } else { 0.0 };
                        // Start comp_work at e_el so hysteretic dissipation measured during the
                        // history begins at 0 while strain energy holds e_el.
                        comp_work[i] = e_el;
                        e_el_0 += e_el;
                    }
                }
            }
        }
        Self {
            u,
            v: vec![0.0; n_eq],
            a: vec![0.0; n_eq],
            kept,
            comp_d,
            comp_force,
            comp_work,
            f_damp_prev: vec![0.0; n_eq],
            work_in: e_el_0,
            work_damp: 0.0,
            work_inertia: 0.0,
            work_restore: e_el_0,
        }
    }

    /// Initialises a history continuing a nonlinear direct history (C4b) from its end `end` (`continued`, its end
    /// as a continued case's start): as [`Self::from_continued`], with the source's velocities and accelerations,
    /// the previous damping force this case's own `C v` at the start (its branches, the source's last), and the
    /// energy's start holding the kinetic energy there too (input and, under HHT, the inertia's work).
    pub(super) fn from_history(
        structure: &Structure<'_>,
        stepper: &NonlinearDirect<'_>,
        continued: &ContinuedHistory,
        end: &HistoryEnd,
    ) -> Self {
        let mut state =
            Self::from_continued(structure, stepper, structure.laws.as_ref(), continued);
        let mv = stepper.m_mat.mul_many(&end.v, 1);
        let kinetic = 0.5 * dot(&end.v, &mv);
        state.v = end.v.clone();
        state.a = end.a.clone();
        state.f_damp_prev = stepper.damping_at(&state.v, &end.branches);
        state.work_in += kinetic;
        state.work_inertia = kinetic;
        state
    }
}

/// Trial evaluation result at one Newton iterate of a nonlinear direct substep.
#[derive(Clone)]
pub(super) struct NonlinearTrial {
    pub(super) set: Set,
    pub(super) slopes: Vec<f64>,
    pub(super) rel: f64,
    pub(super) rr: f64,
    pub(super) f_inertia: Vec<f64>,
    pub(super) f_damp: Vec<f64>,
    pub(super) f_restore: Vec<f64>,
}

/// Nonlinear direct-integration stepper (Newmark or HHT-alpha) on active equations `0..n_eq`.
///
/// Uses the exact policy: effective dynamic tangent `K_eff = (c_m + w c_c a0) M + w c_c a1 K_d +
/// w K_t(set, slopes)` (+ low-rank Woodbury modal damping `w c_c C_m` outside the sparse matrix),
/// refactorized only when `h`, `set`, or `slopes` changes.
pub(super) struct NonlinearDirect<'a> {
    pub(super) origin: Option<Origin<'a>>,
    pub(super) structure: &'a Structure<'a>,
    pub(super) laws: Option<&'a Laws>,
    pub(super) n_nodes: usize,
    /// Non-remade elastic blocks + base-mended springs (for tangent assembly with `laws.blocks`).
    pub(super) k_fixed: SymMatrix,
    /// Full linear-elastic stiffness without nonlinear components (for `f_el` and elastic strain energy).
    pub(super) k_el_base: SymMatrix,
    /// Diagonal of `k_el_base` (for float64 round-off floor of `K_el * u*` when all net forces vanish).
    pub(super) k_el_diag: Vec<f64>,
    /// Length-unit conversion (`metres` per model length unit) applied to moment terms in the
    /// unbalance norm so forces and moments scale together in any unit system (`N, mm`, `kip, in`, ...).
    pub(super) moment_scale: f64,
    /// Per-equation norm weight (`1.0` for translational equations, `moment_scale` for rotational).
    pub(super) eq_scale: Vec<f64>,
    /// Whether each active equation is a rotational DOF (for unit-invariant ULP termination check).
    pub(super) eq_rot: Vec<bool>,
    /// Elastic blocks touching supported translational DOFs (for support reaction norm in unbalance).
    pub(super) support_blocks: Vec<Block>,
    pub(super) supported: Vec<usize>,
    pub(super) k_damp: Option<SymMatrix>,
    pub(super) tied_stiff: TiedStiffnessDamping,
    /// Contact components (gap, hook, one-sided spring) contributing `a1 * k` to Rayleigh damping
    /// only while engaged (`set[ci] == 1`).
    pub(super) contact_damping: Vec<(usize, f64)>,
    /// Tangent damping adds the change from the host's initial fiber stiffness.
    pub(super) tangent_fibers: Vec<usize>,
    pub(super) m_mat: SymSparse,
    pub(super) a0_ray: f64,
    pub(super) a1_ray: f64,
    pub(super) modal_damp: Option<ModalDampingTerm>,
    pub(super) gamma: f64,
    pub(super) beta: f64,
    pub(super) weight: f64,
    pub(super) tol: f64,
    pub(super) max_iter: usize,
    /// The stall rule: an attempt is given up after this many iterations in a row without a new
    /// lowest relative unbalance (the substep's start counts as the first lowest). Zero disables it.
    pub(super) stall: usize,
    /// Substep attempts given up by the stall rule.
    pub(super) stalls: usize,
    /// The kept policy (`"factor": "kept"`): refreshes by counting (`kept_cost`) when the
    /// iterations still needed on the kept factor would cost more than a new one; `stiff` marks
    /// the components whose change of branch always makes a new factor (a frame hinge's link,
    /// gaps, hooks and one-sided springs: by their kind).
    pub(super) kept_policy: bool,
    pub(super) kept_cost: KeptCost,
    pub(super) stiff: Vec<bool>,
    /// Under the kept policy, for the run log: accepted substeps by their iterations.
    pub(super) iteration_counts: Vec<usize>,
    /// `on_no_balance` "carry" (C7): the largest relative unbalance a substep is carried at and the most carried in
    /// a row; the attempt's best iterate (its relative unbalance, step, trial and iterations), kept only then; the
    /// substeps carried, those in a row now, the largest unbalance carried.
    pub(super) carry: Option<(f64, usize)>,
    pub(super) carry_best: Option<(f64, Vec<f64>, NonlinearTrial, usize)>,
    pub(super) carried: usize,
    pub(super) carried_in_a_row: usize,
    pub(super) largest_carried: f64,
    pub(super) mend: bool,
    pub(super) woodbury_limit: usize,
    pub(super) resources: Resources,
    pub(super) cached_h: Option<f64>,
    pub(super) cached_set: Option<Set>,
    pub(super) cached_slopes: Vec<f64>,
    pub(super) effective: Effective,
    pub(super) factor: Option<Factor>,
    pub(super) mended: Vec<Mended>,
    pub(super) woodbury: Option<WoodburyFactor>,
    pub(super) factorizations: usize,
    pub(super) solves: usize,
    pub(super) substeps: usize,
    pub(super) iterations: usize,
    pub(super) halvings: usize,
    /// All line-search evaluations of one iteration share this budget.
    pub(super) trials_cap: usize,
    /// Select the work search and its stopping ratio. Otherwise try the kinks then halve.
    /// Work-ratio stopping tolerance for the line search (default `DEFAULT_SEARCH_TOLERANCE`).
    pub(super) search_tolerance: f64,
    /// Structure evaluations over the case (counted in `trial`).
    pub(super) line_search: Cell<LineSearchCounts>,
    /// Structure evaluations of the current substep attempt (reset at its start).
    pub(super) substep_evaluations: Cell<Evaluations>,
    /// Structure evaluations of the current iteration so far.
    pub(super) in_iteration: Cell<usize>,
    /// Every call of `trial`, counted apart from its kind (for the tests).
    #[cfg(test)]
    pub(super) trial_calls: Cell<usize>,
    /// For the run log only: the factorizations by reason and what they showed, the time by part, the
    /// most bytes the factor and the modal damping held, the substep attempt in progress.
    pub(super) reasons: FactorReasons,
    pub(super) record: FactorRecord,
    pub(super) times: Cell<HistoryTimes>,
    pub(super) factor_bytes: usize,
    pub(super) modal_bytes: usize,
    pub(super) attempt: Attempt,
    /// A factorization that failed since the factor in use was made: its step size and reason.
    pub(super) failed_try: Option<(f64, FactorReason)>,
    /// No progress lines (a history integrated again to hand its end to a history continuing it, C4b).
    pub(super) quiet: bool,
    /// The branches and slopes of the last accepted substep's iterate (for a history continuing this one).
    pub(super) committed_branches: (Set, Vec<f64>),
    /// The time the last accepted substep reached.
    pub(super) t_reached: f64,
}

impl<'a> NonlinearDirect<'a> {
    /// The reaction scale also needs the rows outside the active equations.
    fn add_linear_support_forces(&self, u: &[f64], ku_supp: &mut [f64]) {
        let map = &self.structure.map;
        if let Some(o) = &self.origin {
            for &i in &self.supported {
                ku_supp[i] += o.joint[i];
            }
        }
        for blk in &self.support_blocks {
            let size = blk.size();
            let ub: Vec<f64> = (0..size).map(|b| u[blk.dof(b)]).collect();
            for a in 0..size {
                let dof = blk.dof(a);
                if map.eq[dof].is_none() {
                    ku_supp[dof] += (0..size).map(|b| blk.k[a * size + b] * ub[b]).sum::<f64>();
                }
            }
        }
    }

    /// Active equations include the elastic remainder of remade blocks.
    fn linear_force(&self, u: &[f64]) -> Vec<f64> {
        let mut f = self.k_el_base.mul_vec(u);
        if let Some(o) = &self.origin {
            for (a, b) in f.iter_mut().zip(&o.force) {
                *a += b;
            }
        }
        f
    }

    fn linear_energy(&self, u: &[f64]) -> f64 {
        let e = 0.5 * dot(u, &self.k_el_base.mul_vec(u));
        self.origin
            .as_ref()
            .map_or(e, |o| e + dot(u, &o.force) + o.energy)
    }

    /// Remade blocks enter separately with their current slopes.
    pub(super) fn add_linear_tangent(&self, matrix: &mut SymMatrix, weight: f64) {
        matrix.add_scaled(&self.k_fixed, weight);
    }

    /// The case's structure evaluations so far.
    pub(super) fn line_search_counts(&self) -> LineSearchCounts {
        self.line_search.get()
    }

    /// The structure evaluations of the last (or current) substep attempt.
    #[cfg_attr(not(test), allow(dead_code))]
    pub(super) fn substep_evaluations(&self) -> Evaluations {
        self.substep_evaluations.get()
    }

    /// Counts one structure evaluation: per case, per substep attempt (a `Start` begins one) and
    /// per iteration (a `Newton` begins one; the substep's start belongs to none).
    pub(super) fn count(&self, kind: Evaluation) {
        let mut substep = if kind == Evaluation::Start {
            Evaluations::default()
        } else {
            self.substep_evaluations.get()
        };
        substep.add(kind);
        self.substep_evaluations.set(substep);
        let in_iteration = match kind {
            Evaluation::Start => 0,
            Evaluation::Newton => 1,
            Evaluation::Kink | Evaluation::Halving => self.in_iteration.get() + 1,
        };
        self.in_iteration.set(in_iteration);
        let mut case = self.line_search.get();
        case.evaluations.add(kind);
        case.most_in_iteration = case.most_in_iteration.max(in_iteration);
        self.line_search.set(case);
    }

    /// Both the trial residual and the effective matrix use the same
    /// contact states and fiber tangent increments at the trial point.
    pub(super) fn damping_changes<'b>(
        &'b self,
        laws: &'b Laws,
        set: &'b [u32],
        slopes: &'b [f64],
    ) -> impl Iterator<Item = (usize, f64)> + 'b {
        self.contact_damping
            .iter()
            .copied()
            .filter(|&(i, _)| set.get(i) == Some(&1))
            .chain(
                self.tangent_fibers
                    .iter()
                    .map(|&i| (i, slopes[i] - laws.components[i].k_lin))
                    .filter(|&(_, k)| k != 0.),
            )
    }

    pub(super) fn damping_force(&self, v: &[f64], set: &[u32], slopes: &[f64]) -> Vec<f64> {
        let n = v.len();
        let mut fd = vec![0.0f64; n];
        if self.a0_ray != 0.0 {
            let mv = self.m_mat.mul_many(v, 1);
            for (d, x) in fd.iter_mut().zip(mv) {
                *d += self.a0_ray * x;
            }
        }
        if self.a1_ray != 0.0 {
            if let Some(kd) = &self.k_damp {
                let kdv = kd.mul_vec(v);
                for (d, x) in fd.iter_mut().zip(kdv) {
                    *d += self.a1_ray * x;
                }
            }
            if !self.contact_damping.is_empty() || !self.tangent_fibers.is_empty() {
                if let Some(laws) = self.laws {
                    let v_full = scatter_displacements(self.structure, v, self.n_nodes);
                    let n_dofs = self.n_nodes * NDF;
                    let mut contact_nodal = vec![0.0f64; n_dofs];
                    let mut any = false;
                    for (ci, kc) in self.damping_changes(laws, set, slopes) {
                        let c = &laws.components[ci];
                        let dv = c.deformation(&v_full);
                        let f = self.a1_ray * kc * dv;
                        if f != 0.0 {
                            any = true;
                            for &(dof, coef) in &c.b {
                                contact_nodal[dof] += f * coef;
                            }
                        }
                    }
                    if any {
                        let map = &self.structure.map;
                        for node in 0..self.n_nodes {
                            let f = &contact_nodal[node * NDF..node * NDF + NDF];
                            if f.iter().all(|x| *x == 0.0) {
                                continue;
                            }
                            for (cn, fc) in self.structure.ties.carried(node, f) {
                                for (d, x) in fc.iter().enumerate() {
                                    if let Some(eq) = map.eq[cn * NDF + d] {
                                        fd[eq] += x;
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        if let Some(md) = &self.modal_damp {
            let cmv = md.apply(v);
            for (d, x) in fd.iter_mut().zip(cmv) {
                *d += x;
            }
        }
        fd
    }

    /// The damping force at velocities `v` with the branches and slopes `branches` (none when no substep was
    /// accepted: then the force of the Rayleigh, modal and initial terms only would need branches it has not
    /// got, so nothing).
    pub(super) fn damping_at(&self, v: &[f64], branches: &(Set, Vec<f64>)) -> Vec<f64> {
        if branches.0.is_empty() && self.laws.is_some() {
            return vec![0.0; v.len()];
        }
        self.damping_force(v, &branches.0, &branches.1)
    }

    #[cfg(test)]
    pub(super) fn kept_states(&self, state: &NonlinearState) -> Vec<Option<ComponentState>> {
        match self.laws.filter(|l| l.memory) {
            Some(laws) => laws.states_in(
                &state.kept,
                self.origin.as_ref().map(|o| o.view.components.as_slice()),
            ),
            None => Vec::new(),
        }
    }

    /// The bytes of the laws' committed states (their memory as held, the deformations it was committed
    /// at, each component's deformation, force and work), from their sizes.
    pub(super) fn committed_bytes(&self, state: &NonlinearState) -> usize {
        use std::mem::size_of_val;
        size_of_val(&state.kept.memory[..])
            + size_of_val(&state.kept.free[..])
            + size_of_val(&state.kept.d[..])
            + size_of_val(&state.comp_d[..])
            + size_of_val(&state.comp_force[..])
            + size_of_val(&state.comp_work[..])
    }

    /// The bytes of the laws' states at trials: the branches and slopes of the iterates alive at a time in an
    /// iteration (the last, the candidate, the best of the line search, the one tried, the switched one)
    /// and those of the factor in use.
    pub(super) fn trial_bytes(&self) -> usize {
        let Some(laws) = self.laws else {
            return 0;
        };
        let n = laws.components.len();
        let slopes = if laws.memory { n } else { 0 };
        6 * (n * std::mem::size_of::<u32>() + slopes * std::mem::size_of::<f64>())
    }

    /// Evaluates dynamic equilibrium and component tangent state at trial increment `du_step = u1 - u0`,
    /// counted by `kind`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn trial(
        &self,
        kind: Evaluation,
        h: f64,
        du_step: &[f64],
        u0: &[f64],
        v0: &[f64],
        u_tilde: &[f64],
        v_pred: &[f64],
        q_star: &[f64],
        kept: &Kept,
        r: &mut [f64],
    ) -> NonlinearTrial {
        #[cfg(test)]
        self.trial_calls.set(self.trial_calls.get() + 1);
        self.count(kind);
        let whole = Watch::start();
        let mut laws_time = 0.0;
        let structure = self.structure;
        let map = &structure.map;
        let n = du_step.len();
        let n_dofs = self.n_nodes * NDF;
        let c_m = 1.0 / (self.beta * h * h);
        let w = self.weight;

        let mut a1 = vec![0.0f64; n];
        let mut v1 = vec![0.0f64; n];
        let mut u_star = vec![0.0f64; n];
        let mut v_star = vec![0.0f64; n];
        for i in 0..n {
            let a = (du_step[i] - u_tilde[i]) * c_m;
            let v = v_pred[i] + self.gamma * h * a;
            a1[i] = a;
            v1[i] = v;
            u_star[i] = u0[i] + w * du_step[i];
            v_star[i] = w * v + (1.0 - w) * v0[i];
        }

        let u_star_full = scatter_displacements(structure, &u_star, self.n_nodes);
        let f_inertia = self.m_mat.mul_many(&a1, 1);
        let mut f_restore = self.linear_force(&u_star);

        let mut set = Vec::new();
        let mut slopes = Vec::new();
        let mut comp_sq = 0.0f64;
        let mut comp_carried_dofs = vec![0.0f64; n_dofs];

        if let Some(laws) = self.laws {
            let nc = laws.components.len();
            set.reserve(nc);
            slopes.resize(if laws.memory { nc } else { 0 }, 0.0);
            let mut comp_nodal = vec![0.0f64; n_dofs];
            let evaluating = Watch::start();
            let eval = self
                .origin
                .as_ref()
                .map(|o| o.view.eval(self.structure, o.base, &u_star_full));
            let trials = laws.evaluate_staged(
                eval.as_ref().map(|v| v as &dyn StageEval),
                &u_star_full,
                kept,
                self.cached_set.as_deref(),
                self.resources,
            );
            for (i, (c, t)) in laws.components.iter().zip(trials).enumerate() {
                let f = t.force;
                set.push(t.branch);
                if t.memory.is_some() {
                    slopes[i] = t.tangent;
                }
                let w_c = match c.owner {
                    Owner::Link(_) if c.direction >= 3 => self.moment_scale,
                    _ => 1.0,
                };
                let fs = w_c * f;
                comp_sq += fs * fs;
                let f = if matches!(c.owner, Owner::Fiber(_)) {
                    f - c.k_lin * t.total
                } else {
                    f
                };
                if f != 0.0 {
                    for &(dof, coef) in &c.b {
                        comp_nodal[dof] += f * coef;
                    }
                }
            }
            laws_time = evaluating.seconds();
            for node in 0..self.n_nodes {
                let f = &comp_nodal[node * NDF..node * NDF + NDF];
                if f.iter().all(|x| *x == 0.0) {
                    continue;
                }
                for (cn, fc) in structure.ties.carried(node, f) {
                    for (d, x) in fc.iter().enumerate() {
                        let kk = cn * NDF + d;
                        comp_carried_dofs[kk] += x;
                        if let Some(eq) = map.eq[kk] {
                            f_restore[eq] += x;
                        }
                    }
                }
            }
        }
        let f_damp = self.damping_force(&v_star, &set, &slopes);

        let mut loads_sq = 0.0f64;
        let mut inertia_sq = 0.0f64;
        let mut damp_sq = 0.0f64;
        let mut rr_sq = 0.0f64;
        let mut ku_scale_sq = 0.0f64;
        for e in 0..n {
            let w_e = self.eq_scale[e];
            let p = q_star[e];
            let fi = f_inertia[e];
            let fd = f_damp[e];
            let re = p - (fi + fd + f_restore[e]);
            r[e] = re;
            let ps = w_e * p;
            let fis = w_e * fi;
            let fds = w_e * fd;
            let rs = w_e * re;
            let ku_e = w_e * self.k_el_diag[e] * u_star[e];
            loads_sq += ps * ps;
            inertia_sq += fis * fis;
            damp_sq += fds * fds;
            rr_sq += rs * rs;
            ku_scale_sq += ku_e * ku_e;
        }

        // Support reactions at restrained DOFs (same set as nonlinear static cases).
        let mut react_sq = 0.0f64;
        if !self.supported.is_empty() {
            let mut ku_supp = comp_carried_dofs;
            self.add_linear_support_forces(&u_star_full, &mut ku_supp);
            for &kk in &self.supported {
                let w_k = if kk % NDF >= 3 {
                    self.moment_scale
                } else {
                    1.0
                };
                let rk = w_k * ku_supp[kk];
                react_sq += rk * rk;
            }
        }

        let roundoff = 1e-13 * ku_scale_sq.sqrt();
        let size = (loads_sq + inertia_sq + damp_sq + comp_sq + react_sq).sqrt();
        let rr = rr_sq.sqrt();
        let rel = if !(size.is_finite() && rr.is_finite()) {
            f64::INFINITY
        } else if rr <= roundoff {
            0.0
        } else if size > 0.0 {
            rr / size
        } else {
            f64::INFINITY
        };

        let mut times = self.times.get();
        times.laws += laws_time;
        times.trial_rest += whole.seconds() - laws_time;
        self.times.set(times);
        NonlinearTrial {
            set,
            slopes,
            rel,
            rr,
            f_inertia,
            f_damp,
            f_restore,
        }
    }

    /// Adds to the case's times (kept in a cell: `trial` takes `&self`).
    pub(super) fn add_time(&self, f: impl FnOnce(&mut HistoryTimes)) {
        let mut times = self.times.get();
        f(&mut times);
        self.times.set(times);
    }

    pub(super) fn ulp_done(
        &self,
        u0: &[f64],
        cur_du: &[f64],
        du: &[f64],
        rel: f64,
        iter: usize,
    ) -> bool {
        if iter < 3 || rel > 1e-9 || rel > self.tol * 1e3 {
            return false;
        }
        let mut u_inf_t = 0.0f64;
        let mut u_inf_r = 0.0f64;
        for i in 0..u0.len() {
            let v = (u0[i] + cur_du[i]).abs();
            if self.eq_rot[i] {
                u_inf_r = u_inf_r.max(v);
            } else {
                u_inf_t = u_inf_t.max(v);
            }
        }
        let floor_t = u_inf_t.max(1e-12 / self.moment_scale);
        let floor_r = u_inf_r.max(1e-12);
        du.iter().enumerate().all(|(i, &d)| {
            let scale = if self.eq_rot[i] { floor_r } else { floor_t };
            d.abs() <= 4e-15 * scale
        })
    }

    /// Under `on_no_balance` "carry" (C7): keeps the iterate `du_step` (its trial `last`, after `iters` iterations)
    /// when it has the attempt's lowest relative unbalance so far.
    pub(super) fn keep_best(&mut self, du_step: &[f64], last: &NonlinearTrial, iters: usize) {
        if self.carry.is_some()
            && last.rel.is_finite()
            && self.carry_best.as_ref().is_none_or(|b| last.rel < b.0)
        {
            self.carry_best = Some((last.rel, du_step.to_vec(), last.clone(), iters));
        }
    }

    /// Advances one nonlinear substep of length `h` under loads `q0` (at start) and `q1` (at end).
    /// Returns `Ok(Ok(iters))` on convergence, `Ok(Err(reason))` if the substep failed to converge
    /// (leaving `state` untouched at the last converged state), or `Err(e)` on a fatal error.
    pub(super) fn advance(
        &mut self,
        h: f64,
        q0: &[f64],
        q1: &[f64],
        state: &mut NonlinearState,
        what: &str,
    ) -> Result<Result<usize, FailedAttempt>, Error> {
        let h = self.step_size(h);
        let n = state.u.len();
        let w = self.weight;

        let mut u_tilde = vec![0.0f64; n];
        let mut v_pred = vec![0.0f64; n];
        let mut q_star = vec![0.0f64; n];
        for i in 0..n {
            u_tilde[i] = h * state.v[i] + h * h * (0.5 - self.beta) * state.a[i];
            v_pred[i] = state.v[i] + h * (1.0 - self.gamma) * state.a[i];
            q_star[i] = w * q1[i] + (1.0 - w) * q0[i];
        }

        let predictor = Predictor {
            u_tilde,
            v_pred,
            q_star,
        };
        self.attempt = Attempt::default();
        self.carry_best = None;
        let mut du_step = vec![0.0f64; n];
        let mut r = vec![0.0f64; n];
        let mut last = self.trial(
            Evaluation::Start,
            h,
            &du_step,
            &state.u,
            &state.v,
            &predictor.u_tilde,
            &predictor.v_pred,
            &predictor.q_star,
            &state.kept,
            &mut r,
        );
        // The committed branches (the set at the substep's start), for a failed attempt's block.
        let start_set = (self.structure.log.progress_on() && !self.quiet).then(|| last.set.clone());
        self.attempt.unbalance = last.rel;
        if !last.rel.is_finite() {
            self.why_failed(state, &du_step, &last, start_set.as_deref(), &r);
            return Ok(Err(FailedAttempt {
                reason: "the displacements grew without bound".into(),
                predictor,
            }));
        }
        self.keep_best(&du_step, &last, 0);

        let mut iters_used = 0usize;
        if last.rel > self.tol {
            let mut converged = false;
            let mut switched_here = false;
            let mut cand = vec![0.0f64; n];
            let mut r_cand = vec![0.0f64; n];
            let mut r_try = vec![0.0f64; n];
            // The stall rule: the lowest relative unbalance so far (the start's first) and the
            // iterations since it fell.
            let mut lowest = last.rel;
            let mut without_new_lowest = 0usize;
            // The kept policy: the unbalance at the start of the iteration before.
            let mut started_at = last.rel;
            for iter in 1..=self.max_iter {
                // The iteration before ended unconverged: give the attempt up once `stall` of them in
                // a row brought no new lowest unbalance (never at the last allowed iteration: that one
                // runs and fails as the cap says).
                if iter > 1 {
                    self.keep_best(&du_step, &last, iter - 1);
                    if last.rel < lowest {
                        lowest = last.rel;
                        without_new_lowest = 0;
                    } else {
                        without_new_lowest += 1;
                    }
                    if self.stall > 0
                        && iter > FIRST_STALL_ITERATION
                        && without_new_lowest >= self.stall
                    {
                        self.stalls += 1;
                        self.attempt.unbalance = last.rel;
                        self.why_failed(state, &du_step, &last, start_set.as_deref(), &r);
                        return Ok(Err(FailedAttempt { reason: format!(
                            "stalled after {} iterations (relative unbalance {:.3e}, lowest {:.3e}, \
                             tolerance {:.3e})",
                            iter - 1,
                            last.rel,
                            lowest,
                            self.tol
                        ), predictor }));
                    }
                }
                self.attempt.iterations = iter;
                let made = if self.kept_policy {
                    let prev = started_at;
                    started_at = last.rel;
                    match self.kept_factor(
                        h,
                        &last.set,
                        &last.slopes,
                        iter,
                        last.rel,
                        prev,
                        switched_here,
                    )? {
                        Ok(kept_used) => {
                            if kept_used {
                                self.attempt.constant += 1;
                            }
                            Ok(())
                        }
                        Err(reason) => Err(reason),
                    }
                } else {
                    self.ensure_factor(h, &last.set, &last.slopes)?
                };
                if let Err(reason) = made {
                    self.attempt.unbalance = last.rel;
                    self.why_failed(state, &du_step, &last, start_set.as_deref(), &r);
                    return Ok(Err(FailedAttempt { reason, predictor }));
                }
                let mut du = r.clone();
                let factor = self.factor.as_ref().expect("factorized above");
                let solving = Watch::start();
                match (&self.woodbury, &self.modal_damp) {
                    (Some(wb), Some(md)) => wb.solve(factor, md, &mut du, what)?,
                    _ => factor.solve(&mut du),
                }
                self.add_time(|t| t.solves += solving.seconds());
                self.solves += 1;
                if self.ulp_done(&state.u, &du_step, &du, last.rel, iter) {
                    iters_used = iter;
                    converged = true;
                    break;
                }
                for i in 0..n {
                    cand[i] = du_step[i] + du[i];
                }
                let cand_trial = self.trial(
                    Evaluation::Newton,
                    h,
                    &cand,
                    &state.u,
                    &state.v,
                    &predictor.u_tilde,
                    &predictor.v_pred,
                    &predictor.q_star,
                    &state.kept,
                    &mut r_cand,
                );
                if cand_trial.rel.is_finite() && cand_trial.rel <= self.tol {
                    du_step.copy_from_slice(&cand);
                    r.copy_from_slice(&r_cand);
                    last = cand_trial;
                    iters_used = iter;
                    converged = true;
                    break;
                }
                if cand_trial.rr.is_finite() && cand_trial.rr < last.rr * 0.999 {
                    du_step.copy_from_slice(&cand);
                    r.copy_from_slice(&r_cand);
                    last = cand_trial;
                    switched_here = false;
                    continue;
                }
                let Some((best_cand, best_r, best_trial)) = self.search(
                    h,
                    state,
                    &predictor,
                    &du_step,
                    &du,
                    &mut last,
                    switched_here,
                    &mut cand,
                    cand_trial,
                    &r,
                    &r_cand,
                    &mut r_try,
                ) else {
                    switched_here = true;
                    continue;
                };
                if !best_trial.rel.is_finite() {
                    self.attempt.unbalance = best_trial.rel;
                    self.why_failed(state, &du_step, &last, start_set.as_deref(), &r);
                    return Ok(Err(FailedAttempt {
                        reason: "the displacements grew without bound".into(),
                        predictor,
                    }));
                }
                du_step.copy_from_slice(&best_cand);
                r.copy_from_slice(&best_r);
                last = best_trial;
                self.attempt.unbalance = last.rel;
                switched_here = false;
                if last.rel <= self.tol {
                    iters_used = iter;
                    converged = true;
                    break;
                }
            }
            self.attempt.unbalance = last.rel;
            if !converged {
                self.keep_best(&du_step, &last, self.max_iter);
                self.why_failed(state, &du_step, &last, start_set.as_deref(), &r);
                return Ok(Err(FailedAttempt { reason: format!(
                    "did not converge in {} Newton iterations (relative unbalance {:.3e}, tolerance {:.3e})",
                    self.max_iter, last.rel, self.tol
                ), predictor }));
            }
        }
        self.attempt.iterations = iters_used;

        self.commit(h, q0, q1, predictor, state, &du_step, last, iters_used);
        Ok(Ok(iters_used))
    }

    /// Commits the substep of length `h` under loads `q0` and `q1` at the iterate `du_step` (its trial `last`, after
    /// `iters_used` iterations): the step's end, the laws' memory and the energy sums. A converged substep's, or a
    /// carried one's (C7).
    #[allow(clippy::too_many_arguments)]
    pub(super) fn commit(
        &mut self,
        h: f64,
        q0: &[f64],
        q1: &[f64],
        predictor: Predictor,
        state: &mut NonlinearState,
        du_step: &[f64],
        mut last: NonlinearTrial,
        iters_used: usize,
    ) {
        let n = state.u.len();
        let c_m = 1.0 / (self.beta * h * h);
        let w = self.weight;
        let Predictor {
            u_tilde,
            v_pred,
            q_star,
        } = predictor;
        // Commit step at converged step end u1.
        let mut u1 = vec![0.0f64; n];
        let mut a1 = vec![0.0f64; n];
        let mut v1 = vec![0.0f64; n];
        for i in 0..n {
            u1[i] = state.u[i] + du_step[i];
            a1[i] = (du_step[i] - u_tilde[i]) * c_m;
            v1[i] = v_pred[i] + self.gamma * h * a1[i];
        }

        if let Some(laws) = self.laws {
            let u1_full = scatter_displacements(self.structure, &u1, self.n_nodes);
            for (i, c) in laws.components.iter().enumerate() {
                let d1 = if let Some(o) = &self.origin {
                    if !o.view.components[i] {
                        continue;
                    }
                    o.view.component_own(i, c, &u1_full, state.kept.free[i])
                } else {
                    c.deformations(&u1_full, state.kept.free[i]).own
                };
                let f1 = if let Law::Memory(hyst) = &c.law {
                    let m = state.kept.memory[i].as_ref().expect("committed memory");
                    let t = hyst.respond(m, state.kept.d[i], d1);
                    state.kept.memory[i] = Some(t.memory);
                    t.force
                } else {
                    c.law.force(d1)
                };
                // Independent per-component work increment: 1/2 (f0 + f1) (d1 - d0).
                state.comp_work[i] += 0.5 * (state.comp_force[i] + f1) * (d1 - state.comp_d[i]);
                state.comp_force[i] = f1;
                state.kept.d[i] = d1;
                state.comp_d[i] = d1;
            }
        }

        let is_hht = (w - 1.0).abs() > 1e-15;
        if is_hht {
            state.work_in += dot(&q_star, du_step);
            state.work_damp += dot(&last.f_damp, du_step);
            state.work_inertia += dot(&last.f_inertia, du_step);
            state.work_restore += dot(&last.f_restore, du_step);
        } else {
            let f_damp_end = self.damping_force(&v1, &last.set, &last.slopes);
            for i in 0..n {
                state.work_in += 0.5 * (q0[i] + q1[i]) * du_step[i];
                state.work_damp += 0.5 * (state.f_damp_prev[i] + f_damp_end[i]) * du_step[i];
            }
            state.f_damp_prev = f_damp_end;
        }

        state.u = u1;
        state.v = v1;
        state.a = a1;
        self.committed_branches = (
            std::mem::take(&mut last.set),
            std::mem::take(&mut last.slopes),
        );
        if self.kept_policy {
            if self.iteration_counts.len() <= iters_used {
                self.iteration_counts.resize(iters_used + 1, 0);
            }
            self.iteration_counts[iters_used] += 1;
        }
        self.substeps += 1;
        self.iterations += iters_used;
    }

    /// Advances across one merged-grid interval `[ta, tb]` using adaptive substeps:
    /// halves `h` on Newton/tangent failure, grows `h_cur` back by doubling toward `h_max`,
    /// and returns `Ok(Err(reason))` if halving would go below `h_min` (leaving `state` at the
    /// last converged substep). Returns `Ok(Ok(count))` with the number of accepted substeps.
    #[cfg(test)]
    #[allow(clippy::too_many_arguments)]
    pub(super) fn advance_span(
        &mut self,
        ta: f64,
        tb: f64,
        dt_out: f64,
        h_max: f64,
        h_min: f64,
        h_cur: &mut f64,
        sources: &[DirectSource],
        q_carried: Option<&[f64]>,
        state: &mut NonlinearState,
        what: &str,
    ) -> Result<Result<u32, String>, Error> {
        self.advance_span_from(
            ta,
            tb,
            None,
            dt_out,
            h_max,
            h_min,
            h_cur,
            sources,
            q_carried,
            state,
            what,
            &mut |_, _, _, _, _, _| Ok(()),
        )
    }

    /// Like [`Self::advance_span`], supporting mid-span resume (`resume = Some((t, accepted))`)
    /// and invoking `on_mid_substep` after every committed substep strictly inside `(ta, tb)`.
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    pub(super) fn advance_span_from(
        &mut self,
        ta: f64,
        tb: f64,
        resume: Option<(f64, u32)>,
        dt_out: f64,
        h_max: f64,
        h_min: f64,
        h_cur: &mut f64,
        sources: &[DirectSource],
        q_carried: Option<&[f64]>,
        state: &mut NonlinearState,
        what: &str,
        on_mid_substep: &mut dyn FnMut(
            &Self,
            &NonlinearState,
            f64,
            f64,
            f64,
            u32,
        ) -> Result<(), Error>,
    ) -> Result<Result<u32, String>, Error> {
        let span = tb - ta;
        // What rounding leaves of the span is no step: by its length, and by how finely times this late are written.
        let eps = (1e-12 * span.max(h_max)).max(time_rounding(tb));
        let n_eq = state.u.len();
        let snap = |h: f64| -> f64 {
            if (h - dt_out).abs() <= 1e-12 * dt_out {
                dt_out
            } else if (h - h_max).abs() <= 1e-12 * h_max {
                h_max
            } else {
                h
            }
        };

        let (mut t, mut first_in_span, mut accepted) = match resume {
            Some((t_res, acc)) => (t_res, false, acc),
            None => (ta, true, 0u32),
        };

        while t < tb - eps {
            let rem = tb - t;
            let mut h_try = if rem <= *h_cur + eps {
                rem
            } else if *h_cur >= h_max * (1.0 - 1e-12) {
                rem / equal_parts(rem, *h_cur, tb)
            } else {
                *h_cur
            };

            loop {
                let at_end = (tb - (t + h_try)).abs() <= eps;
                let t1 = if at_end { tb } else { t + h_try };
                let h_eff = self.step_size(snap(t1 - t));
                let mut q0 = eval_load(sources, n_eq, t, first_in_span);
                let mut q1 = eval_load(sources, n_eq, t1, false);
                if let Some(qc) = q_carried {
                    for (a, &c) in q0.iter_mut().zip(qc) {
                        *a += c;
                    }
                    for (a, &c) in q1.iter_mut().zip(qc) {
                        *a += c;
                    }
                }
                let log = &self.structure.log;
                // A history integrated again for the one continuing it writes no progress lines.
                let quiet = self.quiet;
                match self.advance(h_eff, &q0, &q1, state, what)? {
                    Ok(_) => {
                        if !quiet {
                            log.progress(|| self.substep_line(what, t1, h_eff, None));
                        }
                        self.t_reached = t1;
                        self.carried_in_a_row = 0;
                        t = t1;
                        first_in_span = false;
                        accepted += 1;
                        *h_cur = (h_try * 2.0).min(h_max).max(*h_cur);
                        if t < tb - eps {
                            on_mid_substep(self, state, t, h_eff, *h_cur, accepted)?;
                        }
                        break;
                    }
                    Err(FailedAttempt { reason, predictor }) => {
                        let half = h_try * 0.5;
                        let stop = half < h_min * (1.0 - 1e-12);
                        if !stop {
                            self.halvings += 1;
                        }
                        if !quiet {
                            log.progress(|| self.substep_line(what, t1, h_eff, Some(&reason)));
                            for line in &self.attempt.why {
                                log.progress(|| line.clone());
                            }
                        }
                        // `on_no_balance` "carry" (C7): at the smallest substep, the attempt's best iterate is
                        // accepted when its relative unbalance is at or below the limit, up to `in_a_row` in a
                        // row; the next substep takes the unbalance left (the equation is in totals).
                        if stop {
                            if let (Some((limit, in_a_row)), Some(best)) =
                                (self.carry, self.carry_best.take())
                            {
                                let (rel, du, trial, iters) = best;
                                if rel <= limit {
                                    if self.carried_in_a_row >= in_a_row {
                                        return Ok(Err(format!(
                                            "stopped at t = {t1:.6} s (min substep {h_min:.3e} s): {in_a_row} \
                                             substep(s) carried in a row, the most on_no_balance allows, and \
                                             this one too has no balance: {reason}"
                                        )));
                                    }
                                    self.commit(
                                        h_eff, &q0, &q1, predictor, state, &du, trial, iters,
                                    );
                                    self.carried += 1;
                                    self.carried_in_a_row += 1;
                                    self.largest_carried = self.largest_carried.max(rel);
                                    if !quiet {
                                        log.line(|| {
                                            format!(
                                                "{what}: t {t1:>11.6} s, h {h_eff:.3e} s, carried at relative \
                                                 unbalance {rel:.3e} (limit {limit:.3e}; {} in a row)",
                                                self.carried_in_a_row
                                            )
                                        });
                                    }
                                    self.t_reached = t1;
                                    t = t1;
                                    first_in_span = false;
                                    accepted += 1;
                                    if t < tb - eps {
                                        on_mid_substep(self, state, t, h_eff, *h_cur, accepted)?;
                                    }
                                    break;
                                }
                            }
                            return Ok(Err(format!(
                                "stopped at t = {t1:.6} s (min substep {h_min:.3e} s): {reason}"
                            )));
                        }
                        h_try = half;
                        *h_cur = half;
                    }
                }
            }
        }

        Ok(Ok(accepted))
    }

    /// Whether the model has any non-memory nonlinear law (gap, hook, one-sided spring, or
    /// multilinear elastic) whose trapezoid work over a step crossing a break differs from its
    /// stored elastic potential energy.
    pub(super) fn has_non_memory_law(&self) -> bool {
        self.laws.is_some_and(|l| {
            l.components
                .iter()
                .any(|c| !matches!(c.law, Law::Memory(_)))
        })
    }

    /// Computes the discrete energy balance at `state`.
    ///
    /// Every term (`input`, `kinetic`, `strain`, `damping`, `hysteretic`) is computed on its own:
    /// hysteretic work is summed per plastic component as `sum 0.5*(f0+f1)*(d1-d0) - f^2/(2 k0)`,
    /// never as a remainder of the global balance. For gap, hook, one-sided spring, and multilinear
    /// elastic laws, `strain` keeps the exact stored elastic energy at the end deformation while
    /// `algorithmic` records `trapezoid_work - stored_energy` (the discrete-step break-crossing
    /// discrepancy) under Newmark; under HHT-alpha, `algorithmic` records the HHT remainder.
    pub(super) fn energy(&self, state: &NonlinearState) -> EnergyBalance {
        let mv = self.m_mat.mul_many(&state.v, 1);
        let kinetic = 0.5 * dot(&state.v, &mv);
        let mut strain = self.linear_energy(&state.u);
        // For offset fibers remove the actual block deformation, without
        // reconstructing it by adding an offset back to a rounded difference.
        let full = std::cell::OnceCell::new();
        let eval = self.origin.as_ref().map(|o| {
            o.view.eval(
                self.structure,
                o.base,
                full.get_or_init(|| scatter_displacements(self.structure, &state.u, self.n_nodes)),
            )
        });
        let mut hysteretic = 0.0f64;
        let mut fiber_hysteretic = 0.;
        let mut non_memory_alg = 0.0f64;

        if let Some(laws) = self.laws {
            for (i, c) in laws.components.iter().enumerate() {
                if self.origin.as_ref().is_some_and(|o| !o.view.components[i]) {
                    continue;
                }
                let d = state.comp_d[i];
                match &c.law {
                    Law::Compression { k, opening } => {
                        let pen = (d + opening).min(0.0);
                        let e_el = 0.5 * k * pen * pen;
                        strain += e_el;
                        non_memory_alg += state.comp_work[i] - e_el;
                    }
                    Law::Tension { k, opening } => {
                        let ext = (d - opening).max(0.0);
                        let e_el = 0.5 * k * ext * ext;
                        strain += e_el;
                        non_memory_alg += state.comp_work[i] - e_el;
                    }
                    Law::Multilinear { points } => {
                        let e_el = multilinear_energy(points, d);
                        strain += e_el;
                        non_memory_alg += state.comp_work[i] - e_el;
                    }
                    Law::Memory(hyst) => {
                        let f = state.comp_force[i];
                        let side = usize::from(f >= 0.0);
                        let k0 = hyst.backbone.initial_slope(side);
                        let e_el = if k0 > 0.0 { 0.5 * f * f / k0 } else { 0.0 };
                        strain += e_el;
                        hysteretic += state.comp_work[i] - e_el;
                        if matches!(c.owner, Owner::Fiber(_)) {
                            let total = if let Some(v) = &eval {
                                v.component_deformations(i, c, state.kept.free[i]).total
                            } else if state.kept.free[i] == 0.0 {
                                d
                            } else {
                                let u = full.get_or_init(|| {
                                    scatter_displacements(self.structure, &state.u, self.n_nodes)
                                });
                                c.deformations(u, state.kept.free[i]).total
                            };
                            strain -= 0.5 * c.k_lin * total * total;
                            fiber_hysteretic += state.comp_work[i] - e_el;
                        } else if matches!(c.owner, Owner::FiberLink(_)) {
                            fiber_hysteretic += state.comp_work[i] - e_el;
                        }
                    }
                }
            }
        }

        let input = state.work_in;
        let damping = state.work_damp;
        let algorithmic = if (self.weight - 1.0).abs() > 1e-15 {
            (state.work_inertia - kinetic) + (state.work_restore - (strain + hysteretic))
        } else {
            non_memory_alg
        };
        let error = input - (kinetic + strain + damping + hysteretic + algorithmic);
        EnergyBalance {
            input,
            kinetic,
            strain,
            damping,
            hysteretic,
            fiber_hysteretic,
            algorithmic,
            error,
        }
    }
}
