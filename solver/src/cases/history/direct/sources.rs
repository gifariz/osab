use super::*;

/// One time-varying load source of a direct history case.
pub(super) struct DirectSource {
    /// Load vector on active equations (`0..n_eq`) at unit signal value.
    pub(super) rhs: Vec<f64>,
    /// Ground acceleration direction `[ex, ey, ez]` (zero for pattern loads).
    pub(super) ground_dir: [f64; 3],
    /// Index into `case.loads` when this source is a pattern load (for member fixed-end fields).
    pub(super) pattern_index: Option<usize>,
    /// The time function's id, for notes.
    pub(super) function: Id,
    pub(super) signal: Signal,
}

type Inputs<'a> = (Cow<'a, HistoryCase>, Cow<'a, [[f64; NDF]]>);

pub(super) fn history_inputs<'a>(
    structure: &'a Structure<'_>,
    case: &'a HistoryCase,
    stage: Option<&HistoryStage>,
    notes: &mut Vec<String>,
) -> Result<Inputs<'a>, Error> {
    let Some(s) = stage else {
        return Ok((Cow::Borrowed(case), direct_masses(structure, case)?));
    };
    let src = structure
        .model
        .mass_source_by_id(case.mass_source.as_ref())
        .ok_or_else(|| Error::Invalid(format!("history case {}: unknown mass source", case.id)))?;
    let masses = crate::cases::modal::masses_at_end(structure, &s.view, &s.model, &src);
    let mut filtered = case.clone();
    for load in &mut filtered.loads {
        if let Some(lc) = load.loads.as_deref_mut() {
            *lc = crate::cases::staged::loads_there(
                structure,
                &s.view,
                &s.model,
                lc,
                &format!("history case {}", case.id),
                &s.source,
                notes,
            );
        }
    }
    Ok((Cow::Owned(filtered), Cow::Owned(masses)))
}

/// Builds the time-varying load sources for a direct history case.
pub(super) fn build_sources(
    structure: &Structure<'_>,
    case: &HistoryCase,
    masses: &[[f64; NDF]],
    inactive: &'static [usize],
    what: &str,
) -> Result<(Vec<DirectSource>, bool), Error> {
    build_sources_at(structure, case, masses, inactive, what, None)
}

pub(super) fn build_sources_at(
    structure: &Structure<'_>,
    case: &HistoryCase,
    masses: &[[f64; NDF]],
    inactive: &'static [usize],
    what: &str,
    end: Option<(&HistoryStage, StageBase<'_>)>,
) -> Result<(Vec<DirectSource>, bool), Error> {
    let stage = end.map(|(s, _)| s);

    let model = structure.model;
    let curve = |id: &Id| -> Result<Curve, Error> {
        let f = model
            .time_functions
            .iter()
            .find(|f| &f.id == id)
            .ok_or_else(|| Error::Invalid(format!("{what}: unknown time function {id}")))?;
        Curve::of(f).ok_or_else(|| {
            Error::Invalid(match &f.file {
                Some(file) => format!(
                    "{what}: time function {id}: its record file {file} was not read (see the notes)"
                ),
                None => format!("{what}: time function {id} has no values"),
            })
        })
    };

    // Precompute M * r_d for d = 0, 1, 2 lazily as needed.
    let mut mr: [Option<Vec<f64>>; 3] = [None, None, None];
    let mut ground_rhs = |e: [f64; 3]| -> Vec<f64> {
        let mut rhs = vec![0.0f64; structure.map.n_eq];
        for d in 0..3 {
            if e[d] == 0.0 {
                continue;
            }
            let col = mr[d].get_or_insert_with(|| {
                accel_load(model, masses, &structure.ties, &structure.map, d, [0.0; 3])
            });
            for (r, &v) in rhs.iter_mut().zip(col.iter()) {
                *r -= e[d] * v;
            }
        }
        rhs
    };

    let floor =
        |g: &crate::diaphragm::Level, p| structure.floors.at(model, &structure.groups, g, p);
    let cx = LoadContext {
        model,
        elems: end.map_or(&structure.frames[..], |(s, base)| s.view.frames(base)),
        shells: end.map_or(&structure.shells[..], |(s, base)| s.view.shells(base)),
        simplified_walls: end.map_or(&structure.simplified_walls[..], |(s, base)| {
            s.view.simplified_walls(base)
        }),
        simplified_slabs: end.map_or(&structure.simplified_slabs[..], |(s, base)| {
            s.view.simplified_slabs(base)
        }),
        node_index: &structure.node_index,
        element_index: &structure.element_index,
        area_index: &structure.area_index,
        inactive,
        ties: &structure.ties,
        map: &structure.map,
        auto_restrained: &structure.restraints.auto_restrained,
        groups: &structure.groups,
        masses,
        attached: &structure.attached,
        floor: &floor,
        periods: &[],
        modes: None,
    };

    let mut sources = Vec::new();
    let mut any_pattern = false;
    for (i, l) in case.loads.iter().enumerate() {
        let make_signal = |curve: Curve, scale: f64| Signal::of(model, case, l, curve, scale);
        let direction = |dir: Accel| {
            SpectrumLoad {
                dir,
                function: Id(String::new()),
                scale: 0.0,
                angle: l.angle,
            }
            .direction()
        };
        if let Some(m) = &l.motion {
            let motion = model
                .ground_motions
                .iter()
                .find(|x| &x.id == m)
                .ok_or_else(|| Error::Invalid(format!("{what}: unknown ground motion {m}")))?;
            let scale = l.scale * motion.unit * motion.scale;
            let e1 = direction(Accel::X);
            sources.push(DirectSource {
                rhs: ground_rhs(e1),
                ground_dir: e1,
                pattern_index: None,
                function: motion.h1.clone(),
                signal: make_signal(curve(&motion.h1)?, scale),
            });
            if let Some(h2) = &motion.h2 {
                let e2 = direction(Accel::Y);
                sources.push(DirectSource {
                    rhs: ground_rhs(e2),
                    ground_dir: e2,
                    pattern_index: None,
                    function: h2.clone(),
                    signal: make_signal(curve(h2)?, scale),
                });
            }
        } else if let (Some(dir), Some(f)) = (l.dir, &l.function) {
            let e = direction(dir);
            sources.push(DirectSource {
                rhs: ground_rhs(e),
                ground_dir: e,
                pattern_index: None,
                function: f.clone(),
                signal: make_signal(curve(f)?, l.scale),
            });
        } else if let (Some(p), Some(f)) = (&l.pattern, &l.function) {
            let lc = l
                .loads
                .as_deref()
                .ok_or_else(|| Error::Invalid(format!("{what}: unknown load pattern {p}")))?;
            if !(lc.wind_loads.is_empty() && lc.seismic_loads.is_empty() && lc.auto_wind.is_empty())
            {
                return Err(Error::Invalid(format!(
                    "{what}: pattern {p} has automatic wind or seismic loads: a history case does not take them"
                )));
            }
            let (_ld, mut rhs) = case_loads(&cx, lc, None, &mut Vec::new())?;
            if let Some(s) = stage {
                crate::cases::staged::check_idle_rhs(structure, &s.view, &mut rhs, &s.source)
                    .map_err(|why| Error::Invalid(format!("{what}: {why}")))?;
            }
            any_pattern = true;
            sources.push(DirectSource {
                rhs,
                ground_dir: [0.0; 3],
                pattern_index: Some(i),
                function: f.clone(),
                signal: make_signal(curve(f)?, l.scale),
            });
        }
    }
    Ok((sources, any_pattern))
}

/// The note of a history that continues another one where its functions do not start at zero: what their first
/// values do (None: they all start at zero, or the case continues no history).
pub(super) fn first_value_note(
    model: &crate::model::Model,
    case: &HistoryCase,
    sources: &[DirectSource],
    what: &str,
) -> Option<String> {
    if !case.continues_history(model) {
        return None;
    }
    let mut first: Vec<String> = Vec::new();
    for s in sources {
        let value = s.signal.written(0.0, true) / s.signal.scale;
        if value != 0.0 && value.is_finite() {
            let short: f64 = format!("{value:.3e}").parse().unwrap_or(value);
            let text = format!("{} {short}", s.function);
            if !first.contains(&text) {
                first.push(text);
            }
        }
    }
    let effect = if case.balances_first_value(model) {
        "taken as balanced at its start: only the change from them acts"
    } else {
        "applied from its start, as written (first_value \"applied\")"
    };
    (!first.is_empty()).then(|| {
        format!(
            "{what}: its functions do not start at zero ({}). These first values are {effect}",
            first.join(", ")
        )
    })
}

/// Evaluates the combined external load vector `q(t)` on `0..n_eq`.
pub(super) fn eval_load(sources: &[DirectSource], n_eq: usize, t: f64, after: bool) -> Vec<f64> {
    let mut q = vec![0.0f64; n_eq];
    for src in sources {
        let s = src.signal.at(t, after);
        if s == 0.0 {
            continue;
        }
        for (qi, &ri) in q.iter_mut().zip(&src.rhs) {
            *qi += s * ri;
        }
    }
    q
}

/// Dynamic part of the equation at an output time. The ground vectors
/// already have their signs, mass source and constraint transformations.
pub(super) fn motion_force(
    mass: &SymSparse,
    a: &[f64],
    damping: &[f64],
    sources: &[DirectSource],
    t: f64,
    after: bool,
) -> Vec<f64> {
    let mut force = mass.mul_many(a, 1);
    for (f, d) in force.iter_mut().zip(damping) {
        *f += d;
    }
    for src in sources.iter().filter(|s| s.pattern_index.is_none()) {
        let value = src.signal.at(t, after);
        for (f, p) in force.iter_mut().zip(&src.rhs) {
            *f -= value * p;
        }
    }
    force
}

/// Relative acceleration plus the ground acceleration and the mass part of Rayleigh damping.
pub(super) fn tied_inertia(
    rec: &crate::recovery::Recover<'_>,
    masses: &[[f64; NDF]],
    a: &[f64],
    v: &[f64],
    mass_damping: f64,
    ground: [f64; 3],
) -> Vec<f64> {
    if rec.structure.ties.own.iter().all(|&own| own) {
        return Vec::new();
    }
    let mut effective = a.to_vec();
    if mass_damping != 0.0 {
        for (x, v) in effective.iter_mut().zip(v) {
            *x += mass_damping * v;
        }
    }
    let joint = scatter_displacements(rec.structure, &effective, masses.len());
    rec.tied_mass(masses, |k| {
        joint[k] + ground.get(k % NDF).copied().unwrap_or_default()
    })
}

/// Evaluates the combined ground acceleration `[ax, ay, az]` at time `t`.
pub(super) fn eval_ground_accel(sources: &[DirectSource], t: f64, after: bool) -> [f64; 3] {
    let mut ag = [0.0f64; 3];
    for src in sources {
        if src.ground_dir == [0.0; 3] {
            continue;
        }
        let s = src.signal.at(t, after);
        for d in 0..3 {
            ag[d] += s * src.ground_dir[d];
        }
    }
    ag
}
