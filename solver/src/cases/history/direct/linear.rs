use super::*;

/// Linear direct-integration stepper (Newmark or HHT-alpha) on active equations `0..n_eq`.
pub(super) struct LinearDirect {
    pub(super) k_mat: SymMatrix,
    pub(super) k_damp: Option<SymMatrix>,
    pub(super) tied_stiff: TiedStiffnessDamping,
    pub(super) m_mat: SymSparse,
    pub(super) a0_ray: f64,
    pub(super) a1_ray: f64,
    pub(super) modal_damp: Option<ModalDampingTerm>,
    pub(super) gamma: f64,
    pub(super) beta: f64,
    pub(super) weight: f64,
    pub(super) mend: bool,
    pub(super) woodbury_limit: usize,
    pub(super) resources: Resources,
    pub(super) cached_h: Option<f64>,
    pub(super) factor: Option<Factor>,
    pub(super) mended: Vec<Mended>,
    pub(super) woodbury: Option<WoodburyFactor>,
    pub(super) factorizations: usize,
    pub(super) solves: usize,
    pub(super) substeps: usize,
    /// For the run log only: the factorizations by reason and what they showed, the time by part, the
    /// most bytes the factor and the modal damping held.
    pub(super) reasons: FactorReasons,
    pub(super) record: FactorRecord,
    pub(super) times: HistoryTimes,
    pub(super) factor_bytes: usize,
    pub(super) modal_bytes: usize,
}

/// Mutable kinematic and energy state carried across substeps.
pub(super) struct LinearState {
    pub(super) u: Vec<f64>,
    pub(super) v: Vec<f64>,
    pub(super) a: Vec<f64>,
    pub(super) f_damp_prev: Vec<f64>,
    pub(super) work_in: f64,
    pub(super) work_damp: f64,
    pub(super) work_inertia: f64,
    pub(super) work_restore: f64,
}

impl LinearState {
    pub(super) fn rest(n_eq: usize) -> Self {
        Self {
            u: vec![0.0; n_eq],
            v: vec![0.0; n_eq],
            a: vec![0.0; n_eq],
            f_damp_prev: vec![0.0; n_eq],
            work_in: 0.0,
            work_damp: 0.0,
            work_inertia: 0.0,
            work_restore: 0.0,
        }
    }
}

impl LinearDirect {
    fn linear_force(&self, u: &[f64]) -> Vec<f64> {
        self.k_mat.mul_vec(u)
    }

    fn linear_tangent(
        structure: &Structure<'_>,
        blocks: &[Block],
        resources: Resources,
    ) -> SymMatrix {
        let mut matrix = SymMatrix::with_resources(structure.map.pattern.clone(), resources);
        assemble(blocks, &structure.map, &mut matrix);
        matrix
    }

    fn add_linear_tangent(&self, matrix: &mut SymMatrix, weight: f64) {
        matrix.add_scaled(&self.k_mat, weight);
    }

    /// Computes the damping force `C * v = a0 M v + a1 K_d v + C_m v`.
    fn damping_force(&self, v: &[f64]) -> Vec<f64> {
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
        }
        if let Some(md) = &self.modal_damp {
            let cmv = md.apply(v);
            for (d, x) in fd.iter_mut().zip(cmv) {
                *d += x;
            }
        }
        fd
    }

    /// Ensures the cached factorization of `K_eff(h)` fits step size `h` and returns the size the
    /// substep takes: `h` when it is within 1e-12 of the factor's size (a4's rule, kept so the cases
    /// it covers keep their bytes); the factor's own size when `h` is within [`SAME_SIZE`] of it (the
    /// grid's round-off: one factor, and the step's coefficients those of that factor); otherwise `h`,
    /// with a new factor.
    pub(super) fn ensure_factor(&mut self, h: f64, what: &str) -> Result<f64, Error> {
        if let Some(ch) = self.cached_h {
            let off = (h - ch).abs();
            if off <= 1e-12 * ch.max(h) {
                return Ok(h);
            }
            if off <= SAME_SIZE * ch.max(h) {
                return Ok(ch);
            }
        }
        // The first factor of the case, or one for a new step size.
        let reason = if self.cached_h.is_none() {
            FactorReason::Start
        } else {
            FactorReason::Size
        };
        let assembly = Watch::start();
        // Drop the previous factor before allocating the next so only one lives in memory.
        self.woodbury = None;
        self.factor = None;
        self.mended.clear();

        let c_m = 1.0 / (self.beta * h * h);
        let c_c = self.gamma / (self.beta * h);
        let w = self.weight;

        let mut k_eff = SymMatrix::with_resources(
            self.k_mat.pattern().clone(),
            factor_resources_for(self.resources),
        );
        self.add_linear_tangent(&mut k_eff, w);
        if self.a1_ray != 0.0 {
            if let Some(kd) = &self.k_damp {
                k_eff.add_scaled(kd, w * c_c * self.a1_ray);
            }
        }
        let m_scale = c_m + w * c_c * self.a0_ray;
        for &(i, j, v) in &self.m_mat.entries {
            if i <= j {
                k_eff.add(i, j, m_scale * v);
            }
        }
        self.times.assembly += assembly.seconds();

        let factorizing = Watch::start();
        let factor = if self.mend {
            let (indef, found) = k_eff.factorize_indefinite_mended();
            self.record.made(&indef.0, indef.2, indef.3, &found);
            self.mended = found;
            indef.0
        } else {
            let indef = match k_eff.factorize_indefinite() {
                Ok(indef) => indef,
                Err(eq) => {
                    self.record.failed_at(eq);
                    return Err(Error::Invalid(format!(
                        "{what}: effective dynamic stiffness is singular at equation {eq}"
                    )));
                }
            };
            self.record.made(&indef.0, indef.2, indef.3, &[]);
            indef.0
        };
        if let Some(md) = &self.modal_damp {
            let wb = WoodburyFactor::build(&factor, md, w * c_c, self.woodbury_limit)?;
            self.modal_bytes = self.modal_bytes.max(md.bytes() + wb.bytes());
            self.woodbury = Some(wb);
        }
        self.times.factorization += factorizing.seconds();
        self.factor_bytes = self.factor_bytes.max(8 * k_eff.pattern().factor_entries());
        self.factor = Some(factor);
        self.cached_h = Some(h);
        self.factorizations += 1;
        self.reasons.add(reason);
        Ok(h)
    }

    /// Advances one linear substep of length `h` (or the factor's size, when `h` is that size but
    /// for the grid's round-off) under loads `q0` (at start) and `q1` (at end).
    pub(super) fn advance(
        &mut self,
        h: f64,
        q0: &[f64],
        q1: &[f64],
        state: &mut LinearState,
        what: &str,
    ) -> Result<(), Error> {
        let h = self.ensure_factor(h, what)?;
        let n = state.u.len();
        let c_m = 1.0 / (self.beta * h * h);
        let c_c = self.gamma / (self.beta * h);
        let w = self.weight;

        // Predictors at trial u1 = u0.
        let mut a_trial = vec![0.0f64; n];
        let mut v_trial = vec![0.0f64; n];
        let mut v_star_trial = vec![0.0f64; n];
        for i in 0..n {
            let u_tilde = h * state.v[i] + h * h * (0.5 - self.beta) * state.a[i];
            let at = -u_tilde * c_m;
            let vt = state.v[i] + h * (1.0 - self.gamma) * state.a[i] + self.gamma * h * at;
            a_trial[i] = at;
            v_trial[i] = vt;
            v_star_trial[i] = w * vt + (1.0 - w) * state.v[i];
        }

        let f_inertia = self.m_mat.mul_many(&a_trial, 1);
        let f_damp_trial = self.damping_force(&v_star_trial);
        let f_elastic = self.linear_force(&state.u);

        let mut du = vec![0.0f64; n];
        for i in 0..n {
            let q_star = w * q1[i] + (1.0 - w) * q0[i];
            du[i] = q_star - f_inertia[i] - f_damp_trial[i] - f_elastic[i];
        }

        let factor = self.factor.as_ref().expect("factorized above");
        let solving = Watch::start();
        match (&self.woodbury, &self.modal_damp) {
            (Some(wb), Some(md)) => wb.solve(factor, md, &mut du, what)?,
            _ => factor.solve(&mut du),
        }
        self.times.solves += solving.seconds();
        self.solves += 1;
        self.substeps += 1;

        let is_hht = (w - 1.0).abs() > 1e-15;
        let u_prev = is_hht.then(|| state.u.clone());
        let v_prev = is_hht.then(|| state.v.clone());

        for i in 0..n {
            state.u[i] += du[i];
            state.a[i] = a_trial[i] + c_m * du[i];
            state.v[i] = v_trial[i] + c_c * du[i];
        }

        if is_hht {
            // HHT-alpha balances M a1 + C v* + K u* = q* at x* = (1 - alpha) x1 + alpha x0.
            // Dot with du so input and damping work match the discrete equation, and the difference
            // between (M a1 + K u*) . du and stored (kinetic + strain) is tracked as algorithmic work.
            let u0 = u_prev.as_ref().expect("saved for HHT");
            let v0 = v_prev.as_ref().expect("saved for HHT");
            let mut u_star = vec![0.0f64; n];
            let mut v_star = vec![0.0f64; n];
            for i in 0..n {
                u_star[i] = w * state.u[i] + (1.0 - w) * u0[i];
                v_star[i] = w * state.v[i] + (1.0 - w) * v0[i];
                let q_star = w * q1[i] + (1.0 - w) * q0[i];
                state.work_in += q_star * du[i];
            }
            let f_damp_star = self.damping_force(&v_star);
            let f_inertia_end = self.m_mat.mul_many(&state.a, 1);
            let f_restore_star = self.linear_force(&u_star);
            state.work_damp += dot(&f_damp_star, &du);
            state.work_inertia += dot(&f_inertia_end, &du);
            state.work_restore += dot(&f_restore_star, &du);
        } else {
            // Newmark average acceleration: trapezoidal work increments 1/2 (F0 + F1) . du match
            // stored kinetic + strain energy exactly (zero algorithmic dissipation).
            let f_damp_end = self.damping_force(&state.v);
            for i in 0..n {
                state.work_in += 0.5 * (q0[i] + q1[i]) * du[i];
                state.work_damp += 0.5 * (state.f_damp_prev[i] + f_damp_end[i]) * du[i];
            }
            state.f_damp_prev = f_damp_end;
        }
        Ok(())
    }

    /// Computes the discrete energy balance at the current `state`.
    pub(super) fn energy(&self, state: &LinearState) -> EnergyBalance {
        let mv = self.m_mat.mul_many(&state.v, 1);
        let kinetic = 0.5 * dot(&state.v, &mv);
        let ku = self.linear_force(&state.u);
        let strain = 0.5 * dot(&state.u, &ku);
        let input = state.work_in;
        let damping = state.work_damp;
        let hysteretic = 0.0;
        let algorithmic = if (self.weight - 1.0).abs() > 1e-15 {
            (state.work_inertia - kinetic) + (state.work_restore - strain)
        } else {
            0.0
        };
        let error = input - (kinetic + strain + damping + hysteretic + algorithmic);
        EnergyBalance {
            input,
            kinetic,
            strain,
            damping,
            hysteretic,
            fiber_hysteretic: 0.,
            algorithmic,
            error,
        }
    }
}

/// Builds a [`LinearDirect`] stepper and its setup notes for a linear direct history case.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_linear_direct(
    structure: &Structure<'_>,
    blocks: &[Block],
    first_order: Option<&FirstOrder>,
    case: &HistoryCase,
    masses: &[[f64; NDF]],
    modal: Option<&ModalResults>,
    woodbury_limit: usize,
    resources: Resources,
    what: &str,
) -> Result<(LinearDirect, Vec<String>), Error> {
    let model = structure.model;
    let m_mat = assemble_mass_matrix(structure, masses, resources, what)?;
    if !m_mat.diagonal().iter().any(|v| *v > 0.0) {
        return Err(Error::Invalid(format!(
            "{what}: the model has no mass where it can move (give materials a weight or joints a mass)"
        )));
    }
    let k_mat = LinearDirect::linear_tangent(structure, blocks, resources);

    let (a0_ray, a1_ray) = case
        .damping
        .as_ref()
        .and_then(|d| d.rayleigh.as_ref())
        .map(|r| damping::coefficients(&r.proportional))
        .unwrap_or((0.0, 0.0));

    let damp_hinges = case
        .damping
        .as_ref()
        .and_then(|d| d.rayleigh.as_ref())
        .and_then(|r| r.hinges)
        .unwrap_or_default();

    let mut notes = Vec::new();
    let (k_damp, tied_stiff) = if a1_ray != 0.0 {
        let (kd, tied, warnings) = damping_stiffness_matrix_with_tied(
            structure,
            first_order,
            None,
            damp_hinges,
            resources,
            what,
        )?;
        notes.extend(warnings);
        (Some(kd), tied)
    } else {
        (None, TiedStiffnessDamping::default())
    };

    let modal_damp = if case.damping.as_ref().is_some_and(|d| d.modal.is_some()) {
        let md_res = modal.ok_or_else(|| {
            Error::Invalid(format!(
                "{what}: modal damping requested, but its modal case has no modes"
            ))
        })?;
        let (term, md_notes) =
            ModalDampingTerm::new(structure, case, md_res, &m_mat, resources, what)?;
        notes.extend(md_notes);
        term
    } else {
        None
    };

    let integ = case.integration.unwrap_or(Integration::Newmark {
        gamma: None,
        beta: None,
    });
    let (gamma, beta, weight) = integ.parameters();
    let mend = model.on_instability == OnInstability::Continue;

    Ok((
        LinearDirect {
            k_mat,
            k_damp,
            tied_stiff,
            m_mat,
            a0_ray,
            a1_ray,
            modal_damp,
            gamma,
            beta,
            weight,
            mend,
            woodbury_limit,
            resources,
            cached_h: None,
            factor: None,
            mended: Vec::new(),
            woodbury: None,
            factorizations: 0,
            solves: 0,
            substeps: 0,
            reasons: FactorReasons::default(),
            record: FactorRecord::default(),
            times: HistoryTimes::default(),
            factor_bytes: 0,
            modal_bytes: 0,
        },
        notes,
    ))
}

/// Runs a linear direct-integration history case, streaming to `stream` when provided or buffering
/// through `Cases::out`.
#[allow(clippy::too_many_arguments)]
pub(super) fn run_linear_case(
    cases: &mut crate::cases::Cases<'_>,
    case: &HistoryCase,
    kinds: Kinds,
    modal: Option<&ModalResults>,
    woodbury_limit: usize,
    stream: Option<(
        Box<dyn crate::run::history_together::HistoryCaseSink>,
        Option<crate::run::history_together::HistoryRestart>,
    )>,
    stop: &AtomicBool,
    deliver: &mut dyn FnMut(
        Box<dyn crate::run::history_together::HistoryCaseSink>,
        CaseResults,
        CaseResults,
    ) -> Result<(), Error>,
) -> Result<(), Error> {
    let whole = Watch::start();
    let structure = cases.recover.structure;
    let resources = case_resources(structure.resources, structure.map.pattern.factor_entries());
    let recover = cases.recover.with_resources(resources);
    let model = structure.model;
    let n_nodes = cases.n_nodes;
    let what = format!("history case {}", case.id);

    let masses = direct_masses(structure, case)?;
    let (sources, any_pattern) = build_sources(structure, case, &masses, cases.inactive, &what)?;
    let (mut stepper, mut case_notes) = build_linear_direct(
        structure,
        cases.blocks,
        cases.first_order,
        case,
        &masses,
        modal,
        woodbury_limit,
        resources,
        &what,
    )?;

    let steps = case.steps;
    let h_max = case.substeps.and_then(|s| s.max).unwrap_or(steps.dt);
    let g = grid(
        steps.count,
        steps.dt,
        sources
            .iter()
            .flat_map(|s| s.signal.knots())
            .collect::<Vec<_>>(),
    );

    // Same timing warnings as modal histories, plus the short-period substep warning.
    let end = steps.count as f64 * steps.dt;
    for s in &sources {
        let h = s.signal.smallest_step();
        if steps.dt > h * (1.0 + 1e-9) {
            case_notes.push(format!(
                "Warning: {what}: its output step {} is longer than its functions' step {h}: peaks between the \
                 samples are missed",
                steps.dt
            ));
            break;
        }
    }
    if let Some(last) = sources
        .iter()
        .map(|s| s.signal.end())
        .fold(None, |a: Option<f64>, e| Some(a.map_or(e, |a| a.max(e))))
    {
        if end < last * (1.0 - 1e-9) {
            case_notes.push(format!(
                "Warning: {what}: it ends at {end} s, before its functions end at {last} s"
            ));
        }
    }
    check_period_substeps(modal, h_max, &what, &mut case_notes);

    let samples = g.output.len();
    let empty_nodal = vec![0.0f64; n_nodes * NDF];
    let empty_fixed = vec![[0.0f64; 12]; structure.frames.len()];
    let empty_elem_loads: Vec<Vec<crate::elements::LocalLoad>> =
        vec![Vec::new(); structure.frames.len()];
    let empty_shell_loads: Vec<Vec<f64>> = vec![Vec::new(); model.areas.len()];
    let floor =
        |g: &crate::diaphragm::Level, p| structure.floors.at(model, &structure.groups, g, p);
    let load_cx = LoadContext {
        model,
        elems: &structure.frames,
        shells: &structure.shells,
        simplified_walls: &structure.simplified_walls,
        simplified_slabs: &structure.simplified_slabs,
        node_index: &structure.node_index,
        element_index: &structure.element_index,
        area_index: &structure.area_index,
        inactive: cases.inactive,
        ties: &structure.ties,
        map: &structure.map,
        auto_restrained: &structure.restraints.auto_restrained,
        groups: &structure.groups,
        masses: &masses,
        attached: &structure.attached,
        floor: &floor,
        periods: &[],
        modes: None,
    };

    let all_recover = recover.every_kind();
    let (stream, restart) = match stream {
        Some((s, r)) => (Some(s), r),
        None => (None, None),
    };
    let mut recorder = SampleRecorder::new(model, case, samples, kinds, stream);

    let mut state = LinearState::rest(structure.map.n_eq);
    let mut interval_substeps = 0u32;

    let mass_damping = stepper.a0_ray;
    // HHT balances the weighted state, not the endpoint. A prescribed
    // initial state with a load jump is not a solved time step either.
    let endpoint = stepper.weight == 1.0;
    let balanced_start = eval_load(&sources, structure.map.n_eq, g.times[0], true)
        .iter()
        .all(|&x| x == 0.0);
    let record_sample = |recorder: &mut SampleRecorder,
                         k: usize,
                         t: f64,
                         substeps_in_interval: u32,
                         stepper: &LinearDirect,
                         state: &LinearState|
     -> Result<(), Error> {
        let u = scatter_displacements(structure, &state.u, n_nodes);
        let loads = if any_pattern {
            let mut lc = LoadCase {
                id: case.id.clone(),
                ..Default::default()
            };
            for src in &sources {
                if let Some(pi) = src.pattern_index {
                    if let Some(loads) = &case.loads[pi].loads {
                        lc.add(loads, src.signal.at(t, k == 0));
                    }
                }
            }
            let (ld, _) = case_loads(&load_cx, &lc, None, &mut Vec::new())?;
            ld
        } else {
            Loaded {
                id: case.id.clone(),
                combination: None,
                nodal: empty_nodal.clone(),
                fixed: empty_fixed.clone(),
                elem_loads: empty_elem_loads.clone(),
                shell_loads: empty_shell_loads.clone(),
                applied_member: Vec::new(),
                lateral: Vec::new(),
                wind_response: Vec::new(),
            }
        };
        let ground = eval_ground_accel(&sources, t, k == 0);
        let inertia = tied_inertia(
            &all_recover,
            &masses,
            &state.a,
            &state.v,
            mass_damping,
            ground,
        );
        let link_damping = if (stepper.a1_ray != 0.0 || stepper.modal_damp.is_some())
            && needs_link_damping(structure)
            && state.v.iter().any(|&x| x != 0.0)
        {
            let mut fd = vec![0.0f64; n_nodes * NDF];
            if stepper.a1_ray != 0.0 {
                let v_full = scatter_displacements(structure, &state.v, n_nodes);
                stepper.tied_stiff.add_forces(
                    &structure.ties.own,
                    stepper.a1_ray,
                    &v_full,
                    &mut fd,
                );
            }
            if let (Some(md), Some(md_res)) = (stepper.modal_damp.as_ref(), modal) {
                md.add_tied_forces(&structure.ties.own, &masses, md_res, &state.v, &mut fd);
            }
            fd
        } else {
            Vec::new()
        };
        let motion = (endpoint && (k != 0 || balanced_start) && recorder.may_recover_reactions(k))
            .then(|| {
                motion_force(
                    &stepper.m_mat,
                    &state.a,
                    &state.f_damp_prev,
                    &sources,
                    t,
                    k == 0,
                )
            });
        recorder.sample(
            &all_recover
                .with_inertia(&inertia)
                .with_link_damping(&link_damping)
                .with_motion(motion.as_deref()),
            k,
            t,
            substeps_in_interval,
            u,
            &state.v,
            &state.a,
            loads,
            None,
        )
    };

    // Sample 0 at t = 0 (from rest, zero relative acceleration), or restore from a restart point.
    let (start_j, start_s, mut recovery) = if let Some(point) = restart {
        let saved_rows = recorder.stream.as_ref().map_or(0, |s| s.saved_rows());
        let (sj, ss, isub) = restart_codec::restore_linear(
            &mut stepper,
            &mut state,
            &mut recorder,
            &point,
            &structure.frames,
            structure.map.n_eq,
            saved_rows,
            &what,
        )?;
        interval_substeps = isub;
        (sj, ss, 0.0)
    } else {
        let recovering = Watch::start();
        let w_before = recorder.writing;
        record_sample(&mut recorder, 0, g.times[0], 0, &stepper, &state)?;
        let rec = (recovering.seconds() - (recorder.writing - w_before)).max(0.0);
        (1, 0, rec)
    };

    // Step through a3's merged grid (output samples and every function knot).
    for j in start_j..g.times.len() {
        let ta = g.times[j - 1];
        let tb = g.times[j];
        let span = tb - ta;
        let n_sub = equal_parts(span, h_max, tb) as usize;
        // On a uniform grid interval matching steps.dt (or h_max), snap within 1e-12 so
        // repeated steps share one exact h and one factorization.
        let raw_h = span / n_sub as f64;
        let h = if (raw_h - steps.dt).abs() <= 1e-12 * steps.dt {
            steps.dt
        } else if (raw_h - h_max).abs() <= 1e-12 * h_max {
            h_max
        } else {
            raw_h
        };
        let s_from = if j == start_j { start_s } else { 0 };
        for s in s_from..n_sub {
            let t0 = if s == 0 { ta } else { ta + s as f64 * raw_h };
            let t1 = if s + 1 == n_sub {
                tb
            } else {
                ta + (s + 1) as f64 * raw_h
            };
            let q0 = eval_load(&sources, structure.map.n_eq, t0, s == 0);
            let q1 = eval_load(&sources, structure.map.n_eq, t1, false);
            stepper.advance(h, &q0, &q1, &mut state, &what)?;
            interval_substeps += 1;
            let (next_j, next_s) = if s + 1 == n_sub {
                if recorder.sample_at < samples && g.output[recorder.sample_at] == j {
                    let k = recorder.sample_at;
                    let recovering = Watch::start();
                    let w_before = recorder.writing;
                    record_sample(&mut recorder, k, tb, interval_substeps, &stepper, &state)?;
                    recovery += (recovering.seconds() - (recorder.writing - w_before)).max(0.0);
                    interval_substeps = 0;
                }
                (j + 1, 0)
            } else {
                (j, s + 1)
            };
            if let Some(mut w) = recorder.stream.take() {
                let res = w.checkpoint(&mut || {
                    restart_codec::capture_linear(
                        &stepper,
                        &state,
                        &recorder,
                        t1,
                        h,
                        next_j,
                        next_s,
                        interval_substeps,
                    )
                });
                recorder.stream = Some(w);
                if res? {
                    return Err(Error::Invalid("stopped".into()));
                }
            } else if stop.load(Ordering::Acquire) {
                return Err(Error::Invalid("stopped".into()));
            }
        }
    }
    stepper.times.recovery = recovery;

    // Collect kept snapshots in ascending step order and mark their rows (or stream them).
    let (kept_snapshots, kept_count) = recorder.finish_snapshots()?;
    if let Some(note) =
        crate::recovery::balance::history_warning(&case.id.0, &recorder.balance, 0.0, false)
    {
        case_notes.push(note);
    }

    let energy = stepper.energy(&state);
    let summary = if (stepper.weight - 1.0).abs() > 1e-15 {
        format!(
            "{what}: direct linear ({} output steps, {} substeps, {} factorization(s), {} solve(s)); \
             energy: input {:.6e}, kinetic {:.6e}, strain {:.6e}, damping {:.6e}, hysteretic {:.6e}, \
             algorithmic {:.6e}, error {:.3e}",
            steps.count,
            stepper.substeps,
            stepper.factorizations,
            stepper.solves,
            energy.input,
            energy.kinetic,
            energy.strain,
            energy.damping,
            energy.hysteretic,
            energy.algorithmic,
            energy.error
        )
    } else {
        format!(
            "{what}: direct linear ({} output steps, {} substeps, {} factorization(s), {} solve(s)); \
             energy: input {:.6e}, kinetic {:.6e}, strain {:.6e}, damping {:.6e}, hysteretic {:.6e}, error {:.3e}",
            steps.count,
            stepper.substeps,
            stepper.factorizations,
            stepper.solves,
            energy.input,
            energy.kinetic,
            energy.strain,
            energy.damping,
            energy.hysteretic,
            energy.error
        )
    };
    structure.log.phase(|| summary.clone());
    for note in &case_notes {
        if note.starts_with("Warning:") {
            structure.log.phase(|| note.clone());
        }
    }
    structure.log.factor_record(
        structure,
        &format!("direct history {}", case.id),
        &stepper.record,
    );
    cases.notes.extend(case_notes);
    cases.notes.push(summary);

    // The memory the case held, by kind (the laws have no states in a linear history).
    let case_bytes = case_bytes(structure);
    let memory = MemoryByKind {
        factor: stepper.factor_bytes,
        modal_damping: stepper.modal_bytes,
        link_damping: stepper.tied_stiff.bytes(),
        rows: rows_bytes(&recorder.rows, &recorder.history),
        snapshots: kept_count * case_bytes,
        envelopes: recorder.envelope.bytes(case_bytes),
        ..MemoryByKind::default()
    };
    let streamed_writing = recorder.writing;
    let (mut max, mut min) = recorder
        .envelope
        .finish(case.id.clone(), recorder.sample_at);
    take_direct_bounds(&mut cases.order, case, &mut max, &mut min)?;

    cases.clock.lap("history: direct linear");
    let writing = Watch::start();
    if let Some(w) = recorder.stream {
        deliver(w, max, min)?;
    } else {
        let record = HistoryRecord {
            rows: recorder.rows,
            columns: history_columns(model),
            history: recorder.history,
            modes: Vec::new(),
            q: Vec::new(),
            rate: Vec::new(),
            acceleration: Vec::new(),
        };
        let mut head = CaseResults::empty(case.id.clone(), None);
        head.saved = Some(Saved::History);
        head.history = Some(Box::new(record));
        (cases.out)(head)?;
        for (_, snap) in kept_snapshots {
            (cases.out)(snap)?;
        }
        (cases.out)(max)?;
        (cases.out)(min)?;
    }
    stepper.times.writing = streamed_writing + writing.seconds();
    case_end_block(
        structure,
        &stepper.times,
        whole.seconds(),
        &stepper.reasons,
        &memory,
    );
    Ok(())
}

/// Runs a linear direct history on a prepared model and returns the per-sample kinematics
/// (`u`, `v`, `a_rel`, `a_abs` on all joint DOFs) and discrete energy balance. Used by unit tests
/// to verify velocities, relative/absolute accelerations and energy directly.
#[cfg(test)]
pub(super) fn run_linear_kinematics(
    model: &Model,
    case_id: &str,
) -> Result<(Vec<SampleKinematics>, EnergyBalance, Vec<String>), Error> {
    use crate::cases::modal;
    use crate::prepare::prepare;
    use crate::run::setup::Setup;
    use crate::timing::Clock;

    let mut clock = Clock::new();
    let mut notes = Vec::new();
    let options = crate::RunOptions::from_setters();
    let (prepared, prep_notes) = prepare(model)?;
    notes.extend(prep_notes);
    let mut setup = Setup::build(&prepared, &mut notes, &mut clock, &options, None)?;
    let mut run_state = crate::later::RunState::default();
    let mut system =
        setup
            .stiffness
            .factorize(&mut setup.structure, &mut run_state, &mut notes, &mut clock)?;

    let case = prepared
        .history_cases
        .iter()
        .find(|c| c.id.0 == case_id)
        .ok_or_else(|| Error::Invalid(format!("unknown history case {case_id}")))?;
    let modal_res = if case.uses_modal() {
        let runs = modal::run_selected(
            &setup.structure,
            &mut system,
            setup.inactive,
            &|mc| match &case.modal {
                Some(id) => &mc.id == id,
                None => prepared.first_modal().is_some_and(|f| f.id == mc.id),
            },
            &mut None,
            &mut notes,
            &mut clock,
        )?;
        runs.into_iter().next().and_then(|o| o.results)
    } else {
        None
    };

    let structure = &setup.structure;
    let n_nodes = setup.n_nodes;
    let what = format!("history case {}", case.id);
    let masses = direct_masses(structure, case)?;
    let (sources, _) = build_sources(structure, case, &masses, setup.inactive, &what)?;
    let (mut stepper, case_notes) = build_linear_direct(
        structure,
        &setup.stiffness.blocks,
        setup.first_order.as_ref(),
        case,
        &masses,
        modal_res.as_ref(),
        64 * 1024 * 1024,
        case_resources(structure.resources, structure.map.pattern.factor_entries()),
        &what,
    )?;
    notes.extend(case_notes);

    let steps = case.steps;
    let h_max = case.substeps.and_then(|s| s.max).unwrap_or(steps.dt);
    let g = grid(
        steps.count,
        steps.dt,
        sources
            .iter()
            .flat_map(|s| s.signal.knots())
            .collect::<Vec<_>>(),
    );
    let mut state = LinearState::rest(structure.map.n_eq);
    let mut out = Vec::with_capacity(g.output.len());

    let push_sample = |k: usize, t: f64, st: &LinearState, out: &mut Vec<SampleKinematics>| {
        let u = scatter_displacements(structure, &st.u, n_nodes);
        let v = scatter_displacements(structure, &st.v, n_nodes);
        let a_rel = scatter_displacements(structure, &st.a, n_nodes);
        let ag = eval_ground_accel(&sources, t, k == 0);
        let mut a_abs = a_rel.clone();
        for node in 0..n_nodes {
            for d in 0..3 {
                a_abs[node * NDF + d] += ag[d];
            }
        }
        out.push(SampleKinematics {
            time: t,
            u,
            v,
            a_rel,
            a_abs,
        });
    };

    push_sample(0, g.times[0], &state, &mut out);
    let mut sample_at = 1usize;
    for j in 1..g.times.len() {
        let ta = g.times[j - 1];
        let tb = g.times[j];
        let span = tb - ta;
        let n_sub = equal_parts(span, h_max, tb) as usize;
        let raw_h = span / n_sub as f64;
        let h = if (raw_h - steps.dt).abs() <= 1e-12 * steps.dt {
            steps.dt
        } else if (raw_h - h_max).abs() <= 1e-12 * h_max {
            h_max
        } else {
            raw_h
        };
        for s in 0..n_sub {
            let t0 = if s == 0 { ta } else { ta + s as f64 * raw_h };
            let t1 = if s + 1 == n_sub {
                tb
            } else {
                ta + (s + 1) as f64 * raw_h
            };
            let q0 = eval_load(&sources, structure.map.n_eq, t0, s == 0);
            let q1 = eval_load(&sources, structure.map.n_eq, t1, false);
            stepper.advance(h, &q0, &q1, &mut state, &what)?;
        }
        if sample_at < g.output.len() && g.output[sample_at] == j {
            push_sample(sample_at, tb, &state, &mut out);
            sample_at += 1;
        }
    }
    let energy = stepper.energy(&state);
    Ok((out, energy, notes))
}
