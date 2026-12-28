//! Time-dependent concrete inputs, checked also before construction groups are lowered.
use super::bad;
use crate::model::{Area, Frame, HingeKind, Id, Model, Node, NonlinearCase, Stage};
use crate::Error;
use std::collections::HashMap;

/// The model's objects by their ids, for the stages of one case.
struct Named<'a> {
    nodes: HashMap<&'a Id, &'a Node>,
    frames: HashMap<&'a Id, &'a Frame>,
    areas: HashMap<&'a Id, &'a Area>,
}

fn unknown(label: &str, fields: &serde_json::Map<String, serde_json::Value>) -> Result<(), Error> {
    if let Some(k) = fields.keys().next() {
        return bad(format!("{label}: unknown field {k}"));
    }
    Ok(())
}
fn positive(label: &str, x: Option<f64>) -> Result<(), Error> {
    if x.is_some_and(|x| !x.is_finite() || x <= 0.) {
        return bad(format!("{label} must be above 0"));
    }
    Ok(())
}
fn nonnegative(label: &str, x: Option<f64>) -> Result<(), Error> {
    if x.is_some_and(|x| !x.is_finite() || x < 0.) {
        return bad(format!("{label} must be 0 or more"));
    }
    Ok(())
}

impl Model {
    pub(super) fn check_time(&self) -> Result<(), Error> {
        for m in &self.materials {
            let Some(t) = &m.time else { continue };
            let label = format!("material {}", m.id);
            unknown(&format!("{label}: time"), &t.other)?;
            match t.code.as_deref() {
                None => {
                    return bad(format!(
                        "{label}: time needs a code (ceb-fip-90 or ceb-fip-2010)"
                    ))
                }
                Some("ceb-fip-90" | "ceb-fip-2010") => (),
                Some(x) => {
                    return bad(format!(
                        "{label}: time.code {x} is not built (ceb-fip-90, ceb-fip-2010)"
                    ))
                }
            }
            if t.humidity.is_some_and(|r| !(0.0..=1.).contains(&r)) {
                return bad(format!("{label}: time.humidity must be from 0 to 1"));
            }
            nonnegative(&format!("{label}: time.shrinkage_start"), t.shrinkage_start)?;
            positive(&format!("{label}: time.cement_s"), t.cement_s)?;
            nonnegative(
                &format!("{label}: time.shrinkage_coefficient"),
                t.shrinkage_coefficient,
            )?;
        }
        for s in &self.sections {
            if s.notional_size.is_some() {
                positive(&format!("section {}: notional_size", s.id), s.notional_size)?
            }
            if let Some(r) = &s.reinforcement {
                let label = format!("section {}: reinforcement", s.id);
                unknown(&label, &r.other)?;
                if r.area
                    .is_some_and(|a| !a.is_finite() || a < 0. || s.A > 0. && a >= s.A)
                {
                    return bad(format!(
                        "{label}.area must be 0 or more and below the section's area"
                    ));
                }
                positive(&format!("{label}.E"), r.e)?;
            }
        }
        for (kind, id, r) in self
            .area_sections
            .iter()
            .map(|s| ("area section", &s.id, &s.creep_reinforcement))
            .chain(
                self.areas
                    .iter()
                    .map(|a| ("area", &a.id, &a.creep_reinforcement)),
            )
        {
            if let Some(r) = r {
                let label = format!("{kind} {id}: creep_reinforcement");
                unknown(&label, &r.other)?;
                positive(&format!("{label}.E"), r.e)?;
                nonnegative(&format!("{label}.vertical"), r.vertical)?;
                nonnegative(&format!("{label}.horizontal"), r.horizontal)?;
            }
        }
        for c in &self.load_cases {
            let Some(n) = &c.nonlinear else { continue };
            self.time_case(n)
                .map_err(|e| Error::Invalid(format!("load case {}: {e}", c.id)))?;
            if n.stages.is_some() {
                if let Some(id) = &n.continue_from {
                    let source = self
                        .previous_stages(c)
                        .filter(|p| p.nonlinear.as_ref().is_some_and(|nl| nl.timed()));
                    match (n.timed(), source) {
                        (true, None) => return bad(format!(
                            "load case {}: time_effects after {id}, which has none: the age of its concrete is not known",
                            c.id
                        )),
                        (false, Some(p)) => return bad(format!(
                            "load case {}: goes on from {}, which has time effects: give it time_effects too",
                            c.id, p.id
                        )),
                        (true, Some(p))
                            if p.nonlinear.as_ref().is_some_and(|x| x.creeps_from_ends() != n.creeps_from_ends()) =>
                        {
                            return bad(format!(
                                "load case {}: frame_creep is not that of {}, which it goes on from: a construction keeps one rule, give both cases the same",
                                c.id, p.id
                            ))
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    }
    fn time_case(&self, n: &NonlinearCase) -> Result<(), String> {
        if n.time_effects.as_ref().is_some_and(|v| !v.is_boolean()) {
            return Err("time_effects must be true or false".into());
        }
        if !n.timed() {
            if n.time_steps.is_some() || n.time_grid.is_some() || n.frame_creep.is_some() {
                return Err("time_steps, time_grid and frame_creep need time_effects".into());
            }
            return Ok(());
        }
        let Some(stages) = &n.stages else {
            return Err("time_effects needs stages".into());
        };
        match n.time_steps {
            None => return Err("time_effects needs time_steps (1, or 3 and more)".into()),
            Some(0 | 2) => return Err("time_steps must be 1, or 3 and more".into()),
            _ => (),
        }
        if !matches!(n.time_grid.as_deref(), None | Some("equal" | "growing")) {
            return Err("time_grid must be \"growing\" or \"equal\"".into());
        }
        match n.frame_creep.as_deref() {
            None | Some("consistent" | "end_forces") => (),
            _ => return Err("frame_creep must be \"consistent\" or \"end_forces\"".into()),
        }
        let named = Named {
            nodes: self.nodes.iter().map(|x| (&x.id, x)).collect(),
            frames: self.frames.iter().map(|x| (&x.id, x)).collect(),
            areas: self.areas.iter().map(|x| (&x.id, x)).collect(),
        };
        for (i, s) in stages.iter().enumerate() {
            self.time_stage(s, &named)
                .map_err(|e| format!("stage {}: {e}", s.label(i)))?
        }
        Ok(())
    }

    /// Whether an area of time-dependent concrete ages, creeps and shrinks: a wall. `node` finds its joints.
    pub(crate) fn timed_wall<'a>(
        &'a self,
        a: &Area,
        node: impl Fn(&Id) -> Option<&'a Node>,
    ) -> bool {
        let points: Option<Vec<_>> = a
            .nodes
            .iter()
            .map(|id| node(id).map(crate::model::coords))
            .collect();
        points.is_some_and(|p| p.len() >= 3 && crate::area::is_wall_area(&p, self.wall_slope()))
    }
    fn time_stage(&self, s: &Stage, named: &Named) -> Result<(), String> {
        let parts = s.resolve(self)?;
        for (list, age, change) in parts
            .add
            .iter()
            .zip(&s.add)
            .map(|(l, a)| (l, Some(a.age), None))
            .chain(
                parts
                    .change
                    .iter()
                    .zip(&s.change)
                    .map(|(l, c)| (l, None, Some(&c.section))),
            )
        {
            for id in &list.frames {
                let Some(&f) = named.frames.get(id) else {
                    continue;
                };
                let Some(m) = self.material(&f.material) else {
                    continue;
                };
                let Some(t) = m.time.as_ref().filter(|t| t.active()) else {
                    continue;
                };
                let Some(sec) = self.section(change.unwrap_or(&f.section)) else {
                    continue;
                };
                if sec.nonprismatic.is_some() || f.nonprismatic_part.is_some() {
                    return Err(format!("section {} is nonprismatic: creep, shrinkage and strength gain in it are not built yet",sec.id));
                }
                if t.drying() {
                    if m.fc.is_none_or(|fc| fc <= 0.) {
                        return Err(format!(
                            "material {}: creep and shrinkage need fc above 0",
                            m.id
                        ));
                    }
                    if sec.notional().is_none() {
                        return Err(format!(
                            "section {}: notional_size is needed (its shape gives none)",
                            sec.id
                        ));
                    }
                }
                if age == Some(0.)
                    && (t.aging == Some(true) || t.code.as_deref() == Some("ceb-fip-2010"))
                {
                    return Err(format!("frame {id} comes in at an age of 0: with strength gain or ceb-fip-2010 give an age above 0"));
                }
                if f.hinges.iter().any(|h| {
                    self.hinge_entry(&h.property)
                        .is_some_and(|e| e.kind() == HingeKind::FiberFrame)
                }) {
                    return Err(format!("frame {id} has fibers in a hinge and the time-dependent material {}: not built yet",m.id));
                }
            }
            for id in &list.areas {
                let Some(&a) = named.areas.get(id) else {
                    continue;
                };
                let Some(sec) = self.area_section(change.unwrap_or(&a.section)) else {
                    continue;
                };
                if self.timed_wall(a, |id| named.nodes.get(id).copied()) {
                    let (mid, _) = sec.analysed();
                    if let Some(mat) = self.material(mid) {
                        if let Some(t) = mat.time.as_ref().filter(|t| t.active()) {
                            if mat.orthotropic.is_some() {
                                return Err(format!("area {id}: creep, shrinkage and strength gain in the orthotropic material {mid} are not built yet"));
                            }
                            if t.drying() && mat.fc.is_none_or(|f| f <= 0.) {
                                return Err(format!(
                                    "material {mid}: creep and shrinkage need fc above 0"
                                ));
                            }
                            if age == Some(0.)
                                && (t.aging == Some(true)
                                    || t.code.as_deref() == Some("ceb-fip-2010"))
                            {
                                return Err(format!("area {id} comes in at an age of 0: with strength gain or ceb-fip-2010 give an age above 0"));
                            }
                        }
                    }
                }
                if self.area_has_fiber_wall(a, sec) {
                    let concrete = |r: &Option<crate::model::WallReinforcement>| {
                        r.as_ref().and_then(|w| w.concrete.clone())
                    };
                    let bar = concrete(&a.wall_reinforcement)
                        .or_else(|| concrete(&sec.wall_reinforcement));
                    for mid in std::iter::once(&sec.material).chain(bar.as_ref()) {
                        if self
                            .material(mid)
                            .and_then(|m| m.time.as_ref())
                            .is_some_and(|t| t.active())
                        {
                            return Err(format!("area {id} has fibers and the time-dependent material {mid}: not built yet"));
                        }
                    }
                }
            }
        }
        Ok(())
    }
}
