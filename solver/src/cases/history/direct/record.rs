use super::*;

/// Running Max/Min tracker kept while a direct history runs, with the governing step of every value.
pub(super) struct RunningEnvelope {
    pub(super) template: Option<CaseResults>,
    pub(super) hi: Vec<f64>,
    pub(super) lo: Vec<f64>,
    pub(super) hi_step: Vec<usize>,
    pub(super) lo_step: Vec<usize>,
    pub(super) wall_hi: Vec<crate::results::FiberWallValues>,
    pub(super) wall_lo: Vec<crate::results::FiberWallValues>,
    pub(super) comp_hi: Vec<crate::results::ComponentValues>,
    pub(super) comp_lo: Vec<crate::results::ComponentValues>,
    pub(super) comp_hi_steps: Vec<[usize; 4]>,
    pub(super) comp_lo_steps: Vec<[usize; 4]>,
}

impl RunningEnvelope {
    /// The bytes it holds: its template (a case's results, `case_bytes`) and its running values and steps.
    pub(super) fn bytes(&self, case_bytes: usize) -> usize {
        use std::mem::size_of_val;
        let template = if self.template.is_some() {
            case_bytes
        } else {
            0
        };
        template
            + size_of_val(&self.hi[..])
            + size_of_val(&self.lo[..])
            + size_of_val(&self.hi_step[..])
            + size_of_val(&self.lo_step[..])
            + size_of_val(&self.wall_hi[..])
            + size_of_val(&self.wall_lo[..])
            + size_of_val(&self.comp_hi[..])
            + size_of_val(&self.comp_lo[..])
            + size_of_val(&self.comp_hi_steps[..])
            + size_of_val(&self.comp_lo_steps[..])
    }

    pub(super) fn new() -> Self {
        Self {
            template: None,
            hi: Vec::new(),
            lo: Vec::new(),
            hi_step: Vec::new(),
            lo_step: Vec::new(),
            wall_hi: Vec::new(),
            wall_lo: Vec::new(),
            comp_hi: Vec::new(),
            comp_lo: Vec::new(),
            comp_hi_steps: Vec::new(),
            comp_lo_steps: Vec::new(),
        }
    }

    pub(super) fn take(&mut self, k: usize, r: &CaseResults) {
        crate::results::FiberWallValues::bound(&mut self.wall_hi, &r.fiber_walls, k, true);
        crate::results::FiberWallValues::bound(&mut self.wall_lo, &r.fiber_walls, k, false);
        let vals = combine::values(r);
        if self.template.is_none() {
            self.template = Some(combine::envelope_template(r));
            self.hi = vals.clone();
            self.lo = vals;
            self.hi_step = vec![k; self.hi.len()];
            self.lo_step = vec![k; self.lo.len()];
            if !r.components.is_empty() {
                self.comp_hi = r.components.clone();
                self.comp_lo = r.components.clone();
                self.comp_hi_steps = vec![[k; 4]; r.components.len()];
                self.comp_lo_steps = vec![[k; 4]; r.components.len()];
            }
            return;
        }
        for (i, x) in vals.into_iter().enumerate() {
            if x > self.hi[i] {
                self.hi[i] = x;
                self.hi_step[i] = k;
            }
            if x < self.lo[i] {
                self.lo[i] = x;
                self.lo_step[i] = k;
            }
        }
        for (i, c) in r.components.iter().enumerate() {
            let vals = [c.deformation, c.force, c.plastic, c.tangent];
            let hi = &mut self.comp_hi[i];
            let lo = &mut self.comp_lo[i];
            let mut hi_arr = [hi.deformation, hi.force, hi.plastic, hi.tangent];
            let mut lo_arr = [lo.deformation, lo.force, lo.plastic, lo.tangent];
            for v in 0..4 {
                if vals[v] > hi_arr[v] {
                    hi_arr[v] = vals[v];
                    self.comp_hi_steps[i][v] = k;
                }
                if vals[v] < lo_arr[v] {
                    lo_arr[v] = vals[v];
                    self.comp_lo_steps[i][v] = k;
                }
            }
            [hi.deformation, hi.force, hi.plastic, hi.tangent] = hi_arr;
            [lo.deformation, lo.force, lo.plastic, lo.tangent] = lo_arr;
        }
    }

    pub(super) fn finish(self, id: Id, samples: usize) -> (CaseResults, CaseResults) {
        let template = self.template.expect("at least one output sample");
        let mut max = combine::with_values(&template, &self.hi);
        let mut min = combine::with_values(&template, &self.lo);
        max.id = id.clone();
        min.id = id;
        max.step = Some(Step::Max);
        min.step = Some(Step::Min);
        max.saved = Some(Saved::Bounds { count: samples });
        min.saved = Some(Saved::Bounds { count: samples });
        max.fiber_walls = self.wall_hi;
        min.fiber_walls = self.wall_lo;
        if !self.comp_hi.is_empty() {
            let mut ch = self.comp_hi;
            let mut cl = self.comp_lo;
            for (c, steps) in ch.iter_mut().zip(self.comp_hi_steps) {
                c.steps = Some(steps);
            }
            for (c, steps) in cl.iter_mut().zip(self.comp_lo_steps) {
                c.steps = Some(steps);
            }
            max.components = ch;
            min.components = cl;
        }
        (max, min)
    }
}

/// Running Max/Min, peak/timed snapshots, and either buffered or streamed sample rows.
pub(super) struct SampleRecorder {
    pub(super) envelope: RunningEnvelope,
    pub(super) kinds: Kinds,
    pub(super) needs: MonitorNeeds,
    pub(super) peak_monitors: Vec<usize>,
    pub(super) peak_best: Vec<(f64, usize, Option<CaseResults>)>,
    pub(super) time_targets: Vec<usize>,
    pub(super) time_snapshots: BTreeMap<usize, CaseResults>,
    pub(super) rows: Vec<StepRecord>,
    pub(super) history: Vec<Vec<f64>>,
    pub(super) stream: Option<Box<dyn crate::run::history_together::HistoryCaseSink>>,
    pub(super) sample_at: usize,
    // Output index, error after round-off and force scale of each judged sample.
    pub(super) balance: Vec<(usize, f64, f64)>,
    /// Reported `equilibrium.limit` for this case when above 1e-6 (nonlinear direct histories).
    pub(super) eq_limit: Option<f64>,
    pub(super) writing: f64,
}

pub(super) fn timed_steps(case: &HistoryCase, samples: usize) -> Vec<usize> {
    case.output
        .as_ref()
        .and_then(|o| o.snapshots.as_ref())
        .map(|s| {
            let mut ks: Vec<usize> = s
                .times
                .iter()
                .map(|t| ((t / case.steps.dt).round() as usize).min(samples - 1))
                .collect();
            ks.sort_unstable();
            ks.dedup();
            ks
        })
        .unwrap_or_default()
}

impl SampleRecorder {
    pub(super) fn new(
        model: &crate::model::Model,
        case: &HistoryCase,
        samples: usize,
        kinds: Kinds,
        stream: Option<Box<dyn crate::run::history_together::HistoryCaseSink>>,
    ) -> Self {
        let peak_monitors: Vec<usize> = case
            .output
            .as_ref()
            .and_then(|o| o.snapshots.as_ref())
            .map(|s| {
                s.at_peak_of
                    .iter()
                    .map(|id| {
                        model
                            .monitors
                            .iter()
                            .position(|m| &m.id == id)
                            .expect("checked: a monitor")
                    })
                    .collect()
            })
            .unwrap_or_default();
        let peak_best = vec![(-1.0, 0, None); peak_monitors.len()];
        let time_targets = timed_steps(case, samples);
        let cap = if stream.is_none() { samples } else { 0 };
        Self {
            envelope: RunningEnvelope::new(),
            kinds,
            needs: MonitorNeeds::new(model),
            peak_monitors,
            peak_best,
            time_targets,
            time_snapshots: BTreeMap::new(),
            rows: Vec::with_capacity(cap),
            history: Vec::with_capacity(cap),
            stream,
            sample_at: 0,
            balance: Vec::new(),
            eq_limit: case
                .is_nonlinear()
                .then(|| {
                    crate::recovery::balance::reported_limit(Some(
                        case.tolerance.unwrap_or(DEFAULT_NONLINEAR_TOL),
                    ))
                })
                .flatten(),
            writing: 0.0,
        }
    }

    /// A timed snapshot or a new monitor peak may need all result kinds.
    pub(super) fn may_recover_reactions(&self, k: usize) -> bool {
        self.kinds.primary
            || self.needs.reactions
            || !self.peak_monitors.is_empty()
            || self.time_targets.binary_search(&k).is_ok()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn sample(
        &mut self,
        rec: &crate::recovery::Recover<'_>,
        k: usize,
        t: f64,
        substeps: u32,
        u: Vec<f64>,
        v: &[f64],
        a: &[f64],
        loads: Loaded,
        kept: Option<&Kept>,
    ) -> Result<(), Error> {
        let structure = rec.structure;
        let model = structure.model;
        let scatter = |x: &[f64]| {
            self.needs
                .kinematics
                .then(|| scatter_displacements(structure, x, model.nodes.len()))
        };
        let (v, a) = (scatter(v), scatter(a));
        let kinds = if self.time_targets.binary_search(&k).is_ok() {
            Kinds::ALL
        } else {
            self.kinds
        };
        let (mut r, vals) = rec.sample(u, loads, kept, kinds, &self.needs, |r| {
            let vals = monitor_values_with_kinematics(model, r, v.as_deref(), a.as_deref())
                .map_err(|e| Error::Invalid(format!("history case {}: {e}", r.id)))?;
            let peak = self
                .peak_monitors
                .iter()
                .zip(&self.peak_best)
                .any(|(&m, b)| vals[m].abs() > b.0);
            Ok((vals, peak))
        })?;
        if rec.checks_motion() {
            if let Some(eq) = r.equilibrium.as_mut() {
                eq.limit = self.eq_limit;
                self.balance.push((
                    k,
                    crate::recovery::balance::beyond_roundoff(
                        eq.error_beyond_roundoff,
                        eq.residual_beyond_roundoff,
                    ),
                    eq.scale,
                ));
            }
        } else {
            r.equilibrium = None;
        }
        self.record(k, t, substeps, r, vals)
    }

    pub(super) fn record(
        &mut self,
        k: usize,
        t: f64,
        substeps_in_interval: u32,
        r: CaseResults,
        vals: Vec<f64>,
    ) -> Result<(), Error> {
        let mut r = r;
        if self.kinds == Kinds::ALL {
            self.envelope.take(k, &r);
        }
        for (slot, &mon_idx) in self.peak_monitors.iter().enumerate() {
            let size = vals[mon_idx].abs();
            if size > self.peak_best[slot].0 {
                let mut snap = r.clone();
                snap.step = Some(Step::Number(k));
                snap.saved = Some(Saved::Step { snapshot: true });
                self.peak_best[slot] = (size, k, Some(snap));
            }
        }
        let defer = self.stream.is_none() || !self.peak_monitors.is_empty();
        let mut immediate = None;
        let timed = self.time_targets.binary_search(&k).is_ok();
        if self.kinds != Kinds::ALL {
            // The snapshot remains complete even when the first sample is a snapshot.
            if timed {
                let mut selected = r.clone();
                self.kinds.retain(&mut selected);
                self.envelope.take(k, &selected);
            } else {
                self.kinds.retain(&mut r);
                self.envelope.take(k, &r);
            }
        }
        if timed {
            let mut snap = r;
            snap.step = Some(Step::Number(k));
            snap.saved = Some(Saved::Step { snapshot: true });
            if defer {
                self.time_snapshots.insert(k, snap);
            } else {
                immediate = Some(snap);
            }
        }
        let row = StepRecord {
            number: k as u32,
            flags: u32::from(immediate.is_some()),
            level: 0.0,
            time: t,
            stage: 0,
            substep: substeps_in_interval,
        };
        if let Some(w) = &mut self.stream {
            let w_time = Watch::start();
            w.sample(row, &vals, immediate)?;
            self.writing += w_time.seconds();
        } else {
            self.rows.push(row);
            self.history.push(vals);
        }
        self.sample_at += 1;
        Ok(())
    }

    /// Merges deferred time and peak snapshots; streams them (patching row flags) or marks
    /// buffered rows and returns the kept snapshots for buffered output.
    pub(super) fn finish_snapshots(
        &mut self,
    ) -> Result<(BTreeMap<usize, CaseResults>, usize), Error> {
        let mut kept: BTreeMap<usize, CaseResults> = std::mem::take(&mut self.time_snapshots);
        for (_, k, snap) in std::mem::take(&mut self.peak_best) {
            if let Some(snap) = snap {
                kept.entry(k).or_insert(snap);
            }
        }
        let count = kept.len();
        if let Some(w) = &mut self.stream {
            if !kept.is_empty() {
                let w_time = Watch::start();
                w.snapshots(std::mem::take(&mut kept))?;
                self.writing += w_time.seconds();
            }
        } else {
            for &k in kept.keys() {
                if k < self.rows.len() {
                    self.rows[k].flags = 1;
                }
            }
        }
        Ok((kept, count))
    }
}

pub(super) fn folder_size(structure: &Structure<'_>, case: &HistoryCase) -> String {
    let model = structure.model;
    let kinds = Kinds::envelopes(case);
    let samples = case.steps.count + 1;
    let monitors = model.monitors.len();
    let snapshots = case
        .output
        .as_ref()
        .and_then(|o| o.snapshots.as_ref())
        .map_or(0, |s| {
            (timed_steps(case, samples).len() + s.at_peak_of.len()).min(samples)
        });
    let joints = model.nodes.len();
    let stations: usize = structure.stations.iter().map(Vec::len).sum();
    let corners = structure
        .shells
        .iter()
        .map(|sh| sh.nodes.len())
        .sum::<usize>()
        + 4 * (structure.simplified_walls.len() + structure.simplified_slabs.len());
    let components = structure.laws.as_ref().map_or(0, |l| l.components.len());
    let fields = |k: Kinds| {
        let mut n = 0;
        if k.primary {
            n += 6 * joints + 6 * model.supports.len() + 24 * model.links.len() + 6;
        }
        if k.frames {
            n += 10 * stations;
        }
        if k.shells {
            n += 8 * corners;
        }
        if k.stories {
            n += 2 * joints + 12 * model.stories.len();
        }
        if k.piers {
            n += 12 * (model.pier_labels.len() + model.spandrel_labels.len());
        }
        if k.components {
            n += 4 * components;
        }
        n as u64
    };
    // steps.bin always has six values and a record head. hist.bin is optional.
    let row = 56
        + if monitors == 0 {
            0
        } else {
            8 + 8 * monitors as u64
        };
    let bytes =
        samples as u64 * row + 16 * fields(kinds) + 8 * snapshots as u64 * fields(Kinds::ALL);
    format!(
        "history case {}: estimated folder size {bytes} bytes ({samples} samples, \
         {monitors} monitors, {} envelope kinds, up to {snapshots} snapshots)",
        case.id,
        kinds.count()
    )
}

/// About the bytes one case's results take while held (the values of a case's results, about ten times
/// their numbers as structures, as the memory plan counts them: `crate::memory::Need`).
pub(super) fn case_bytes(structure: &Structure<'_>) -> usize {
    let stations: usize = structure.stations.iter().map(Vec::len).sum();
    let corners: usize = structure
        .shells
        .iter()
        .map(|sh| sh.nodes.len())
        .sum::<usize>()
        + 4 * structure.simplified_walls.len()
        + 4 * structure.simplified_slabs.len();
    let values = NDF * structure.model.nodes.len() + 9 * stations + 8 * corners;
    80 * values
}

/// The bytes of a history's rows and their monitor values.
pub(super) fn rows_bytes(rows: &[StepRecord], history: &[Vec<f64>]) -> usize {
    std::mem::size_of_val(rows) + history.iter().map(|h| 8 * h.len()).sum::<usize>()
}

/// Updates envelope `FiberWallValues` with each fiber law's kept strain extremes (`Memory.max`
/// and `Memory.min`) across all committed substeps, so peaks occurring between output samples are
/// never missed. Any slot tightened beyond the output-sample envelope is marked in `between_steps`.
pub(super) fn apply_fiber_kept_extremes(
    structure: &Structure<'_>,
    kept: &crate::structure::laws::Kept,
    max_walls: &mut [crate::results::FiberWallValues],
    min_walls: &mut [crate::results::FiberWallValues],
) {
    use crate::results::FiberExtreme;
    use crate::structure::laws::Owner;
    let Some(laws) = &structure.laws else {
        return;
    };
    let mut states = laws
        .components
        .iter()
        .enumerate()
        .filter(|(_, c)| matches!(c.owner, Owner::Fiber(_)));
    let shells = structure
        .shells
        .iter()
        .filter_map(|e| Some((e.area, e.fibers.as_ref()?)));
    let panels = structure
        .simplified_walls
        .iter()
        .filter_map(|e| Some((e.area, e.fibers.as_ref()?)));
    for (a, wall) in shells.chain(panels) {
        let elem_id = &structure.model.areas[a].id;
        let max_w = max_walls.iter_mut().find(|w| &w.element == elem_id);
        let min_w = min_walls.iter_mut().find(|w| &w.element == elem_id);
        let mut max_gov = max_w
            .as_ref()
            .and_then(|w| w.governing)
            .unwrap_or([None; 4]);
        let mut min_gov = min_w
            .as_ref()
            .and_then(|w| w.governing)
            .unwrap_or([None; 4]);
        let mut max_between = max_w
            .as_ref()
            .and_then(|w| w.between_steps)
            .unwrap_or([false; 4]);
        let mut min_between = min_w
            .as_ref()
            .and_then(|w| w.between_steps)
            .unwrap_or([false; 4]);
        let mut max_ten_c = max_w.as_ref().map_or(0.0, |w| w.concrete_tension);
        let mut max_ten_s = max_w.as_ref().map_or(0.0, |w| w.steel_tension);
        let mut min_cmp_c = min_w.as_ref().map_or(0.0, |w| w.concrete_compression);
        let mut min_cmp_s = min_w.as_ref().map_or(0.0, |w| w.steel_compression);

        for (j, row) in wall.rows.iter().enumerate() {
            let (index, c) = states.next().expect("fiber component");
            debug_assert_eq!(c.owner, Owner::Fiber(a));
            let Some(m) = kept.memory[index].as_ref() else {
                continue;
            };
            let eps_max = m.max / wall.height;
            let eps_min = m.min / wall.height;
            let ext = FiberExtreme {
                fiber: j + 1,
                position: row.x,
            };
            if row.steel {
                if eps_max > max_ten_s + 1e-15 {
                    max_ten_s = eps_max;
                    max_gov[3] = Some(ext);
                    max_between[3] = true;
                }
                if eps_min < min_cmp_s - 1e-15 {
                    min_cmp_s = eps_min;
                    min_gov[2] = Some(ext);
                    min_between[2] = true;
                }
            } else {
                if eps_max > max_ten_c + 1e-15 {
                    max_ten_c = eps_max;
                    max_gov[1] = Some(ext);
                    max_between[1] = true;
                }
                if eps_min < min_cmp_c - 1e-15 {
                    min_cmp_c = eps_min;
                    min_gov[0] = Some(ext);
                    min_between[0] = true;
                }
            }
        }

        if let Some(w) = max_w {
            w.concrete_tension = max_ten_c;
            w.steel_tension = max_ten_s;
            w.governing = max_gov.iter().any(Option::is_some).then_some(max_gov);
            w.between_steps = max_between.iter().any(|&b| b).then_some(max_between);
        }
        if let Some(w) = min_w {
            w.concrete_compression = min_cmp_c;
            w.steel_compression = min_cmp_s;
            w.governing = min_gov.iter().any(Option::is_some).then_some(min_gov);
            w.between_steps = min_between.iter().any(|&b| b).then_some(min_between);
        }
    }
    let mut link_states = laws
        .components
        .iter()
        .enumerate()
        .filter(|(_, c)| matches!(c.owner, Owner::FiberLink(_)));
    for fl in &structure.fiber_links {
        let elem_id = &structure.model.links[structure.linear_links[fl.link].index].id;
        let max_w = max_walls.iter_mut().find(|w| &w.element == elem_id);
        let min_w = min_walls.iter_mut().find(|w| &w.element == elem_id);
        let mut max_gov = max_w
            .as_ref()
            .and_then(|w| w.governing)
            .unwrap_or([None; 4]);
        let mut min_gov = min_w
            .as_ref()
            .and_then(|w| w.governing)
            .unwrap_or([None; 4]);
        let mut max_between = max_w
            .as_ref()
            .and_then(|w| w.between_steps)
            .unwrap_or([false; 4]);
        let mut min_between = min_w
            .as_ref()
            .and_then(|w| w.between_steps)
            .unwrap_or([false; 4]);
        let mut max_ten_c = max_w.as_ref().map_or(0.0, |w| w.concrete_tension);
        let mut max_ten_s = max_w.as_ref().map_or(0.0, |w| w.steel_tension);
        let mut min_cmp_c = min_w.as_ref().map_or(0.0, |w| w.concrete_compression);
        let mut min_cmp_s = min_w.as_ref().map_or(0.0, |w| w.steel_compression);
        for (j, row) in fl.rows.iter().enumerate() {
            let (index, c) = link_states.next().expect("fiber link component");
            debug_assert_eq!(c.owner, Owner::FiberLink(fl.link));
            let Some(m) = kept.memory[index].as_ref() else {
                continue;
            };
            let eps_max = m.max / fl.length;
            let eps_min = m.min / fl.length;
            let ext = FiberExtreme {
                fiber: j + 1,
                position: row.y,
            };
            if row.steel {
                if eps_max > max_ten_s + 1e-15 {
                    max_ten_s = eps_max;
                    max_gov[3] = Some(ext);
                    max_between[3] = true;
                }
                if eps_min < min_cmp_s - 1e-15 {
                    min_cmp_s = eps_min;
                    min_gov[2] = Some(ext);
                    min_between[2] = true;
                }
            } else {
                if eps_max > max_ten_c + 1e-15 {
                    max_ten_c = eps_max;
                    max_gov[1] = Some(ext);
                    max_between[1] = true;
                }
                if eps_min < min_cmp_c - 1e-15 {
                    min_cmp_c = eps_min;
                    min_gov[0] = Some(ext);
                    min_between[0] = true;
                }
            }
        }
        if let Some(w) = max_w {
            w.concrete_tension = max_ten_c;
            w.steel_tension = max_ten_s;
            w.governing = max_gov.iter().any(Option::is_some).then_some(max_gov);
            w.between_steps = max_between.iter().any(|&b| b).then_some(max_between);
        }
        if let Some(w) = min_w {
            w.concrete_compression = min_cmp_c;
            w.steel_compression = min_cmp_s;
            w.governing = min_gov.iter().any(Option::is_some).then_some(min_gov);
            w.between_steps = min_between.iter().any(|&b| b).then_some(min_between);
        }
    }
}
