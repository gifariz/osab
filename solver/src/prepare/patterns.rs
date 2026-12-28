use crate::model::{
    step_id, AreaLoad, AutoLoad, ComboItem, ComboType, FrameLoad, Id, LoadCase, LoadCombination,
    LoadDir, LoadPattern, Model, NodeLoad, PDeltaMethod, WindLoad, STEP_MARK,
};
use crate::Error;
use std::collections::{HashMap, HashSet};

use crate::check::unique;

impl LoadPattern {
    /// The number of steps: a seismic pattern's directions, a wind
    /// pattern's twelve cases (`all_cases`), or a user load pattern's sets; 1 for any other pattern.
    pub fn steps(&self) -> usize {
        let sets = self
            .wind_loads
            .iter()
            .map(|w| w.set.max(1))
            .max()
            .unwrap_or(1);
        let sets = sets.max(self.node_loads.iter().map(|l| l.step).max().unwrap_or(1));
        let dirs = self.seismic.as_ref().map_or(1, |c| c.steps());
        let spectrum = self.seismic_spectrum.as_ref().map_or(1, |c| c.steps());
        let winds = self.wind_code().map_or(1, |c| c.steps());
        sets.max(dirs).max(spectrum).max(winds)
    }

    /// The pattern's wind settings with their edition (from `auto`).
    pub(crate) fn wind_code(&self) -> Option<crate::wind::WindCode> {
        self.wind.as_ref().map(|code| crate::wind::WindCode {
            standard: self
                .auto
                .map_or(Default::default(), AutoLoad::wind_standard),
            ..code.clone()
        })
    }

    /// The pattern's loads as a load case of the same name (its first step).
    pub fn as_case(&self) -> LoadCase {
        self.as_case_step(0)
    }

    /// The loads of step `k` (0-based) as a load case of the same name. A step past the pattern's last
    /// keeps its last step's loads (a shorter pattern in a load case goes on with its last step); a
    /// one-step pattern gives the same loads for every `k`.
    pub fn as_case_step(&self, k: usize) -> LoadCase {
        let k = k.min(self.steps() - 1);
        let sets = self
            .wind_loads
            .iter()
            .map(|w| w.set.max(1))
            .max()
            .unwrap_or(1);
        let set = (k + 1).min(sets);
        LoadCase {
            id: self.id.clone(),
            // A joint load of one step goes into that step only (as a plain load of the case).
            node_loads: self
                .node_loads
                .iter()
                .filter(|l| l.step == 0 || l.step == k + 1)
                .map(|l| NodeLoad {
                    step: 0,
                    ..l.clone()
                })
                .collect(),
            frame_loads: self.frame_loads.clone(),
            area_loads: self.area_loads.clone(),
            wind_loads: self
                .wind_loads
                .iter()
                .filter(|w| w.set.max(1) == set)
                .map(|w| WindLoad {
                    point: self.wind_point,
                    semi_rigid: self.wind_semi_rigid,
                    ..w.clone()
                })
                .collect(),
            self_weight: self.self_weight,
            seismic_loads: self
                .seismic
                .iter()
                .map(|code| crate::seismic::SeismicLoad {
                    pattern: self.id.clone(),
                    code: Some(code.clone()),
                    spectrum: None,
                    scale: 1.0,
                    step: k.min(code.steps() - 1),
                })
                .chain(
                    self.seismic_spectrum
                        .iter()
                        .map(|sp| crate::seismic::SeismicLoad {
                            pattern: self.id.clone(),
                            code: None,
                            spectrum: Some(crate::seismic::SpectrumSeismic {
                                code: if self.auto == Some(AutoLoad::Kds) {
                                    crate::seismic::SpectrumCode::Kds
                                } else {
                                    crate::seismic::SpectrumCode::Asce722
                                },
                                ..sp.clone()
                            }),
                            scale: 1.0,
                            step: k.min(sp.steps() - 1),
                        }),
                )
                .collect(),
            auto_wind: self
                .wind_code()
                .into_iter()
                .map(|code| crate::wind::WindAutoLoad {
                    pattern: self.id.clone(),
                    step: k.min(code.steps() - 1),
                    code,
                    scale: 1.0,
                    corners: Vec::new(),
                })
                .collect(),
            ..Default::default()
        }
    }
}

/// The combinations with multi-step cases (`steps`: the multi-step cases and their step counts) as they run
///: a Linear Add of multi-step items becomes one combination per
/// step (single-valued items in every step, a shorter multi-step item in none after its last); an Envelope
/// takes every step of a multi-step item; an SRSS takes, per value, the largest size over a multi-step item's
/// steps (a hidden envelope of them, `STEP_MARK` + "env" + the item).
fn combinations_by_step(
    combos: &[LoadCombination],
    steps: &HashMap<Id, usize>,
) -> Result<Vec<LoadCombination>, Error> {
    if steps.is_empty() {
        return Ok(combos.to_vec());
    }
    let by_id: HashMap<&Id, &LoadCombination> = combos.iter().map(|c| (&c.id, c)).collect();
    // Steps of a combination: a Linear Add's largest item's; one with a maximum and a minimum has one value.
    fn count(
        c: &LoadCombination,
        by_id: &HashMap<&Id, &LoadCombination>,
        steps: &HashMap<Id, usize>,
        seen: &mut Vec<Id>,
    ) -> usize {
        if c.kind != ComboType::LinearAdd || seen.contains(&c.id) {
            return 1;
        }
        seen.push(c.id.clone());
        let n = c
            .items
            .iter()
            .map(|it| match (&it.case, &it.combo) {
                (Some(id), _) => steps.get(id).copied().unwrap_or(1),
                (None, Some(id)) => by_id
                    .get(id)
                    .map_or(1, |sub| count(sub, by_id, steps, seen)),
                (None, None) => 1,
            })
            .max()
            .unwrap_or(1);
        seen.pop();
        n
    }
    let n_of = |id: &Id, is_case: bool| -> usize {
        if is_case {
            steps.get(id).copied().unwrap_or(1)
        } else {
            by_id
                .get(id)
                .map_or(1, |c| count(c, &by_id, steps, &mut Vec::new()))
        }
    };
    let item_of = |id: &Id, is_case: bool, scale: f64| ComboItem {
        case: is_case.then(|| id.clone()),
        combo: (!is_case).then(|| id.clone()),
        scale,
    };
    let mut out = Vec::with_capacity(combos.len());
    let mut hidden: Vec<LoadCombination> = Vec::new();
    for c in combos {
        let n = n_of(&c.id, false);
        let items: Vec<(Id, bool, f64, usize)> = c
            .items
            .iter()
            .filter_map(|it| match (&it.case, &it.combo) {
                (Some(id), _) => Some((id.clone(), true, it.scale, n_of(id, true))),
                (None, Some(id)) => Some((id.clone(), false, it.scale, n_of(id, false))),
                (None, None) => None,
            })
            .collect();
        if items.iter().all(|i| i.3 == 1) {
            out.push(c.clone());
            continue;
        }
        match c.kind {
            ComboType::Mean => {
                return Err(Error::Invalid(format!(
                    "load combination {}: a mean of a multi-step case is not supported",
                    c.id
                )));
            }
            ComboType::LinearAdd => {
                let bounded = items.iter().any(|(id, is_case, ..)| {
                    !is_case
                        && by_id
                            .get(id)
                            .is_some_and(|sub| sub.kind != ComboType::LinearAdd)
                });
                if bounded {
                    return Err(Error::Invalid(format!(
                        "load combination {}: a Linear Add of a multi-step case and a combination with a \
                        maximum and a minimum is not supported",
                        c.id
                    )));
                }
                for j in 0..n {
                    let mut step = LoadCombination {
                        id: step_id(&c.id, j + 1),
                        kind: ComboType::LinearAdd,
                        items: Vec::new(),
                        of: None,
                    };
                    for (id, is_case, scale, m) in &items {
                        if *m == 1 {
                            step.items.push(item_of(id, *is_case, *scale));
                        } else if j < *m {
                            step.items
                                .push(item_of(&step_id(id, j + 1), *is_case, *scale));
                        }
                    }
                    out.push(step);
                }
            }
            ComboType::Envelope => {
                let mut e = LoadCombination {
                    id: c.id.clone(),
                    kind: c.kind,
                    items: Vec::new(),
                    of: c.of,
                };
                for (id, is_case, scale, m) in &items {
                    if *m == 1 {
                        e.items.push(item_of(id, *is_case, *scale));
                    } else {
                        for j in 0..*m {
                            e.items.push(item_of(&step_id(id, j + 1), *is_case, *scale));
                        }
                    }
                }
                out.push(e);
            }
            ComboType::Srss => {
                let mut r = LoadCombination {
                    id: c.id.clone(),
                    kind: c.kind,
                    items: Vec::new(),
                    of: c.of,
                };
                for (id, is_case, scale, m) in &items {
                    if *m == 1 {
                        r.items.push(item_of(id, *is_case, *scale));
                        continue;
                    }
                    let env = Id(format!(
                        "{STEP_MARK}env{}{}",
                        if *is_case { "c" } else { "k" },
                        id.0
                    ));
                    if !hidden.iter().any(|h| h.id == env) {
                        hidden.push(LoadCombination {
                            id: env.clone(),
                            kind: ComboType::Envelope,
                            of: None,
                            items: (0..*m)
                                .map(|j| item_of(&step_id(id, j + 1), *is_case, 1.0))
                                .collect(),
                        });
                    }
                    r.items.push(item_of(&env, false, *scale));
                }
                out.push(r);
            }
        }
    }
    out.extend(hidden);
    Ok(out)
}

impl Model {
    /// Writes each pattern's notional load ([`Notional`]) into its own loads and clears it: the base pattern's
    /// joint, frame and area loads along global Z, and its self-weight (as [`Model::with_self_weight`] writes it),
    /// times `-ratio` along X or Y at the same places (a load down gives one along +X or +Y). Loads in other
    /// directions have no vertical part to follow (local and projected directions included: none of the
    /// gravity loads use them).
    fn apply_notional(&mut self) -> Result<(), Error> {
        let mut out = Vec::new();
        for (i, p) in self.load_patterns.iter().enumerate() {
            let Some(n) = &p.notional else { continue };
            let what = format!("load pattern {}", p.id);
            if !matches!(n.dir, LoadDir::X | LoadDir::Y) {
                return Err(Error::Invalid(format!(
                    "{what}: a notional load acts along X or Y"
                )));
            }
            if !n.ratio.is_finite() {
                return Err(Error::Invalid(format!(
                    "{what}: the notional ratio must be a number"
                )));
            }
            let base = self
                .load_patterns
                .iter()
                .find(|b| b.id == n.pattern)
                .ok_or_else(|| {
                    Error::Invalid(format!(
                        "{what}: notional load of unknown pattern {}",
                        n.pattern
                    ))
                })?;
            if base.notional.is_some() {
                return Err(Error::Invalid(format!(
                    "{what}: a notional load follows pattern {}, which is notional itself",
                    n.pattern
                )));
            }
            let c = self.with_self_weight(&base.as_case());
            let r = -n.ratio;
            let (mut nodes, mut frames, mut areas) = (Vec::new(), Vec::new(), Vec::new());
            for l in c.node_loads.iter().filter(|l| l.fz != 0.0) {
                let (fx, fy) = if n.dir == LoadDir::X {
                    (r * l.fz, 0.0)
                } else {
                    (0.0, r * l.fz)
                };
                nodes.push(NodeLoad {
                    node: l.node.clone(),
                    fx,
                    fy,
                    ..Default::default()
                });
            }
            for l in &c.frame_loads {
                let turned = match l.clone() {
                    FrameLoad::Uniform {
                        frame,
                        dir: LoadDir::Z,
                        w,
                        from,
                        to,
                    } => FrameLoad::Uniform {
                        frame,
                        dir: n.dir,
                        w: r * w,
                        from,
                        to,
                    },
                    FrameLoad::Trapezoidal {
                        frame,
                        dir: LoadDir::Z,
                        w1,
                        w2,
                        from,
                        to,
                    } => FrameLoad::Trapezoidal {
                        frame,
                        dir: n.dir,
                        w1: r * w1,
                        w2: r * w2,
                        from,
                        to,
                    },
                    FrameLoad::Point {
                        frame,
                        dir: LoadDir::Z,
                        p,
                        at,
                    } => FrameLoad::Point {
                        frame,
                        dir: n.dir,
                        p: r * p,
                        at,
                    },
                    _ => continue,
                };
                frames.push(turned);
            }
            for l in c.area_loads.iter().filter(|l| l.dir == LoadDir::Z) {
                areas.push(AreaLoad {
                    area: l.area.clone(),
                    dir: n.dir,
                    q: r * l.q,
                });
            }
            out.push((i, nodes, frames, areas));
        }
        for (i, nodes, frames, areas) in out {
            let p = &mut self.load_patterns[i];
            p.node_loads.extend(nodes);
            p.frame_loads.extend(frames);
            p.area_loads.extend(areas);
            p.notional = None;
        }
        Ok(())
    }
    /// Writes the areas' shell load sets into their patterns' area loads (downward, `-q` along Z) and
    /// clears the assignments.
    fn apply_load_sets(&mut self) -> Result<(), Error> {
        let sets = unique(
            "shell load set",
            self.shell_load_sets.iter().map(|s| (&s.id, s)),
        )?;
        let mut extra: HashMap<Id, Vec<AreaLoad>> = HashMap::new();
        for a in &mut self.areas {
            let Some(id) = a.load_set.take() else {
                continue;
            };
            if a.opening {
                continue;
            }
            let set = sets.get(&id).ok_or_else(|| {
                Error::Invalid(format!("area {}: unknown shell load set {id}", a.id))
            })?;
            for l in &set.loads {
                extra.entry(l.pattern.clone()).or_default().push(AreaLoad {
                    area: a.id.clone(),
                    dir: LoadDir::Z,
                    q: -l.q,
                });
            }
        }
        for (pattern, loads) in extra {
            let p = self
                .load_patterns
                .iter_mut()
                .find(|p| p.id == pattern)
                .ok_or_else(|| {
                    Error::Invalid(format!("shell load set: unknown load pattern {pattern}"))
                })?;
            p.area_loads.extend(loads);
        }
        Ok(())
    }
    /// The model with its load patterns written into the load cases: each case gets its own loads plus
    /// every pattern in its `loads` times the scale (self-weight multipliers add the same way), and the
    /// mass source's patterns carry their loads (`MassLoad::loads`). The result has no patterns, so a
    /// second call changes nothing; a model without patterns comes back as it is.
    pub fn with_patterns(&self) -> Result<std::borrow::Cow<'_, Model>, Error> {
        // Shell load sets: each area's set adds its pressures to their patterns' area loads, downward.
        if self.areas.iter().any(|a| a.load_set.is_some()) {
            let mut m = self.clone();
            m.apply_load_sets()?;
            return Ok(std::borrow::Cow::Owned(m.with_patterns()?.into_owned()));
        }
        // Notional loads: written out as the patterns' own loads (after the load sets: their pressures count).
        if self.load_patterns.iter().any(|p| p.notional.is_some()) {
            let mut m = self.clone();
            m.apply_notional()?;
            return Ok(std::borrow::Cow::Owned(m.with_patterns()?.into_owned()));
        }
        let mass_patterns = self
            .mass_source
            .iter()
            .chain(&self.mass_sources)
            .flat_map(|s| &s.loads)
            .chain(self.p_delta.iter().flat_map(|p| &p.loads))
            .any(|l| l.loads.is_none() && l.pattern.is_some())
            || self
                .modal
                .iter()
                .chain(&self.modal_cases)
                .flat_map(|mc| &mc.starts)
                .any(|s| s.loads.is_none() && s.pattern.is_some())
            || self
                .history_cases
                .iter()
                .flat_map(|c| &c.loads)
                .any(|l| l.loads.is_none() && l.pattern.is_some())
            || self.buckling_cases.iter().any(|c| c.expanded.is_none());
        if self.load_patterns.is_empty()
            && !mass_patterns
            && self.load_cases.iter().all(|c| {
                c.loads.is_empty()
                    && c.stages()
                        .iter()
                        .all(|s| s.parts.is_some() && s.loads.iter().all(|l| l.applied.is_some()))
            })
        {
            return Ok(std::borrow::Cow::Borrowed(self));
        }
        if self
            .load_cases
            .iter()
            .map(|c| &c.id)
            .chain(self.load_combinations.iter().map(|c| &c.id))
            .any(|id| id.0.contains(STEP_MARK))
        {
            return Err(Error::Invalid(
                "a load case or combination name holds the character U+001F".into(),
            ));
        }
        let patterns = unique(
            "load pattern",
            self.load_patterns.iter().map(|p| (&p.id, p)),
        )?;
        let pattern = |id: &Id, what: &str| {
            patterns
                .get(id)
                .map(|p| p.as_case())
                .ok_or_else(|| Error::Invalid(format!("{what}: unknown load pattern {id}")))
        };
        let mut m = self.clone();
        // Cracked cases that design their beams: each design combination's live part as a case of its own, made
        // here while the patterns' types are known (run by the beam design only).
        m.load_cases.extend(live_part_cases(self));
        // A case whose patterns have several steps becomes one case per step (`step_id`), at its place: step j
        // takes every pattern's step j (a shorter pattern keeps its last step) and the case's own loads.
        let mut cases = Vec::with_capacity(m.load_cases.len());
        let mut steps: HashMap<Id, usize> = HashMap::new();
        let has_stages = m.load_cases.iter().any(|c| !c.stages().is_empty());
        let null_frames: HashSet<&Id> = if has_stages {
            self.frames
                .iter()
                .filter(|obj| obj.is_null())
                .map(|obj| &obj.id)
                .collect()
        } else {
            HashSet::new()
        };
        let null_areas: HashSet<&Id> = if has_stages {
            self.areas
                .iter()
                .filter(|obj| obj.is_null())
                .map(|obj| &obj.id)
                .collect()
        } else {
            HashSet::new()
        };
        for mut c in std::mem::take(&mut m.load_cases) {
            let what = format!("load case {}", c.id);
            let mut built = self.built_before(&c).unwrap_or_default();
            for (i, stage) in c.stages_mut().iter_mut().enumerate() {
                let label = stage.label(i);
                let err = |e: String| Error::Invalid(format!("{what}: stage {label}: {e}"));
                let parts = stage.resolve(self).map_err(err)?;
                built.advance(&parts, &label).map_err(err)?;
                for (l, g) in stage.loads.iter_mut().zip(&parts.loads) {
                    if l.applied.is_some() {
                        continue;
                    }
                    let mut loads =
                        pattern(&l.pattern, &format!("{what}: stage {label}"))?.scaled(l.scale);
                    let group_set = g.as_ref().map(crate::model::PartList::set);
                    let target =
                        |kind, id: &Id| built.acts(&l.on, group_set.as_ref(), &(kind, id.clone()));
                    for f in &loads.frame_loads {
                        if null_frames.contains(f.frame()) {
                            return Err(err(format!("pattern {} loads frame {}, which has no section: stages do not take such loads yet",l.pattern,f.frame())));
                        }
                    }
                    for a in &loads.area_loads {
                        if null_areas.contains(&a.area) {
                            return Err(err(format!("pattern {} loads area {}, which has no section: stages do not take such loads yet",l.pattern,a.area)));
                        }
                    }
                    loads.frame_loads.retain(|f| target("frame", f.frame()));
                    loads.area_loads.retain(|a| target("area", &a.area));
                    let self_weight = std::mem::take(&mut loads.self_weight);
                    let areas = if self_weight == 0. {
                        Vec::new()
                    } else {
                        self.areas
                            .iter()
                            .filter(|a| target("area", &a.id))
                            .map(|a| a.id.clone())
                            .collect()
                    };
                    l.applied = Some(Box::new(crate::model::StageApplied {
                        joints: std::mem::take(&mut loads.node_loads),
                        loads,
                        self_weight,
                        areas,
                    }));
                }
                stage.parts = Some(parts);
            }
            let n = c
                .loads
                .iter()
                .map(|l| patterns.get(&l.pattern).map_or(1, |p| p.steps()))
                .max()
                .unwrap_or(1)
                .max(1);
            let loads = std::mem::take(&mut c.loads);
            for j in 0..n {
                let mut step = c.clone();
                if n > 1 {
                    step.id = step_id(&c.id, j + 1);
                }
                for l in &loads {
                    let p = patterns.get(&l.pattern).ok_or_else(|| {
                        Error::Invalid(format!("{what}: unknown load pattern {}", l.pattern))
                    })?;
                    step.add(&p.as_case_step(j), l.scale);
                }
                cases.push(step);
            }
            if n > 1 {
                steps.insert(c.id.clone(), n);
            }
        }
        m.load_cases = cases;
        m.load_combinations = combinations_by_step(&m.load_combinations, &steps)?;
        for src in m.mass_source.iter_mut().chain(&mut m.mass_sources) {
            for l in &mut src.loads {
                if let (None, Some(id)) = (&l.loads, &l.pattern) {
                    l.loads = Some(Box::new(pattern(id, "mass source")?));
                }
            }
        }
        if let Some(pd) = &mut m.p_delta {
            for l in &mut pd.loads {
                if let (None, Some(id)) = (&l.loads, &l.pattern) {
                    l.loads = Some(Box::new(pattern(id, "P-Delta")?));
                }
            }
        }
        for mc in m.modal.iter_mut().chain(&mut m.modal_cases) {
            let what = format!("modal case {}", mc.id);
            for st in &mut mc.starts {
                if let (None, Some(id)) = (&st.loads, &st.pattern) {
                    st.loads = Some(Box::new(pattern(id, &what)?));
                }
            }
        }
        // History and buckling cases keep their patterns' loads (the mesh step then treats them as a load
        // case's; the patterns are cleared below).
        for c in &mut m.history_cases {
            let what = format!("history case {}", c.id);
            for l in &mut c.loads {
                if let (None, Some(id)) = (&l.loads, &l.pattern) {
                    l.loads = Some(Box::new(pattern(id, &what)?));
                }
            }
        }
        for c in &mut m.buckling_cases {
            if c.expanded.is_none() {
                let what = format!("buckling case {}", c.id);
                let mut sum = LoadCase {
                    id: c.id.clone(),
                    ..Default::default()
                };
                for l in &c.loads {
                    sum.add(&pattern(&l.pattern, &what)?, l.scale);
                }
                c.expanded = Some(Box::new(sum));
            }
        }
        // Wind on areas: each area's corner forces, from the area objects here (the mesh step replaces them
        // by their elements).
        for c in m.load_sets_mut() {
            for aw in &mut c.auto_wind {
                crate::wind::resolve_areas(self, aw)?;
            }
            // Wind on frames (KDS 41 12 00 exposure from frames): distributed loads of the case.
            for aw in &c.auto_wind {
                for mut l in crate::wind::frame_loads(self, aw)? {
                    if let FrameLoad::Trapezoidal { w1, w2, .. } = &mut l {
                        *w1 *= aw.scale;
                        *w2 *= aw.scale;
                    }
                    c.frame_loads.push(l);
                }
            }
        }
        m.load_patterns.clear();
        Ok(std::borrow::Cow::Owned(m))
    }
    /// The P-Delta load of the `loads` method as one load case: its patterns (or cases) times their
    /// factors (after [`Model::with_patterns`]); None for the other methods.
    pub fn p_delta_load(&self) -> Option<LoadCase> {
        let pd = self.p_delta.as_ref()?;
        if pd.method != PDeltaMethod::Loads {
            return None;
        }
        let mut c = LoadCase {
            id: Id("~P-Delta".into()),
            ..Default::default()
        };
        for l in &pd.loads {
            match (&l.loads, &l.case) {
                (Some(own), _) => c.add(own, l.scale),
                (None, Some(id)) => {
                    let lc = self.load_cases.iter().find(|x| &x.id == id)?;
                    c.add(lc, l.scale);
                }
                (None, None) => {}
            }
        }
        Some(c)
    }
}

/// The load pattern types the beam design patterns: live and reducible live.
fn is_live(kind: crate::model::PatternType) -> bool {
    matches!(
        kind,
        crate::model::PatternType::Live | crate::model::PatternType::ReducibleLive
    )
}

/// The live part of a design combination or load case: each live load pattern with its total factor (the
/// combination's factors times the cases' scale factors, through combinations of combinations). Loads a case
/// holds itself (files from before load patterns) have no type and count as not live.
fn live_factors(model: &Model, id: &Id, scale: f64, out: &mut Vec<(Id, f64)>, depth: usize) {
    if depth > 32 {
        return;
    }
    if let Some(c) = model.load_combinations.iter().find(|c| &c.id == id) {
        for i in &c.items {
            if let Some(x) = i.case.as_ref().or(i.combo.as_ref()) {
                live_factors(model, x, scale * i.scale, out, depth + 1);
            }
        }
    } else if let Some(c) = model.load_cases.iter().find(|c| &c.id == id) {
        for l in &c.loads {
            let Some(p) = model.load_patterns.iter().find(|p| p.id == l.pattern) else {
                continue;
            };
            if !is_live(p.kind) {
                continue;
            }
            let f = scale * l.scale;
            match out.iter_mut().find(|(q, _)| q == &p.id) {
                Some((_, g)) => *g += f,
                None => out.push((p.id.clone(), f)),
            }
        }
    }
}

/// The name of the load case holding a design combination's live part (made by [`live_part_cases`]).
pub fn live_part_id(combo: &Id) -> Id {
    Id(format!("{LIVE_PART}{combo}"))
}

/// Start of the names of the live part cases; such cases are run by the beam design only.
const LIVE_PART: &str = "~live part of ";

/// Whether a load case is a live part case of the beam design.
pub fn is_live_part(id: &Id) -> bool {
    id.0.starts_with(LIVE_PART)
}

/// For a model whose cracked cases design their beams: each design combination's live part (its live load
/// patterns times their factors) as a load case of its own, for [`crate::model::Model::with_patterns`] to write
/// out with the other cases while the patterns' types are still known. The cracked cases run them for the beam
/// design only.
fn live_part_cases(model: &Model) -> Vec<LoadCase> {
    let Some(settings) = &model.cracking else {
        return Vec::new();
    };
    let Some(d) = &settings.designed else {
        return Vec::new();
    };
    if !settings.crack_beams || !model.runs_a_cracked_case() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for id in &d.combos {
        let mut live = Vec::new();
        live_factors(model, id, 1.0, &mut live, 0);
        live.retain(|(_, f)| *f != 0.0);
        if live.is_empty() || out.iter().any(|c: &LoadCase| c.id == live_part_id(id)) {
            continue;
        }
        out.push(LoadCase {
            id: live_part_id(id),
            loads: live
                .into_iter()
                .map(|(pattern, scale)| crate::model::PatternLoad { pattern, scale })
                .collect(),
            ..Default::default()
        });
    }
    out
}
