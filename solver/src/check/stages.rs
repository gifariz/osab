//! Check a staged case in construction order, keeping just the current inventory.
use super::bad;
use crate::model::{
    Built, Id, LoadCase, LoadOn, Model, NonlinearCase, PDeltaMethod, PartList, ShellType, Stage,
    StageChange,
};
use crate::Error;
use std::collections::HashSet;

impl Model {
    pub fn check_stages(&self) -> Result<(), Error> {
        self.check_time()?;
        if self.load_cases.iter().all(|c| {
            c.nonlinear.as_ref().is_none_or(|n| {
                n.stages.is_none() && n.stage_steps.is_none() && n.save_stages.is_none()
            })
        }) {
            return Ok(());
        }
        for c in &self.load_cases {
            if let Some(n) = &c.nonlinear {
                self.stage_case(c, n)
                    .map_err(|e| Error::Invalid(format!("load case {}: {e}", c.id)))?;
            }
            if c.stages().is_empty() && self.chain_has_staged(&c.id) {
                self.check_case_after_staged(c)?;
            }
        }
        for c in &self.history_cases {
            if !c.uses_modal() {
                continue;
            }
            if let Some(id) = self.staged_history_source(&c.id) {
                let mc = match &c.modal {
                    Some(m) => self.modal_case(m),
                    None => self.first_modal(),
                };
                if let Some(mc) = mc {
                    if mc.stiffness_from.as_ref() != Some(id) {
                        return bad(format!("history case {}: its modal case {} does not stand on the end of {id}: give it stiffness_from {id}",c.id,mc.id));
                    }
                }
            }
        }
        Ok(())
    }

    fn check_case_after_staged(&self, c: &LoadCase) -> Result<(), Error> {
        let has_lateral = !c.wind_loads.is_empty()
            || !c.seismic_loads.is_empty()
            || !c.auto_wind.is_empty()
            || c.loads.iter().any(|pl| {
                self.load_patterns.iter().any(|p| {
                    p.id == pl.pattern
                        && (!p.wind_loads.is_empty()
                            || p.auto.is_some()
                            || p.wind.is_some()
                            || p.seismic.is_some()
                            || p.seismic_spectrum.is_some())
                })
            });
        if !has_lateral {
            return Ok(());
        }
        let Some(built) = self.built_before(c) else {
            return Ok(());
        };
        let named = Model::case_source(c).expect("chain holds a staged case");
        let mut missing = Vec::new();
        let mut seen_frames = HashSet::new();
        for f in &self.frames {
            if f.is_null() {
                continue;
            }
            if !built.there.contains(&("frame", f.id.clone())) {
                let obj = f.object.as_ref().unwrap_or(&f.id);
                if seen_frames.insert(obj) {
                    missing.push(format!("frame {obj}"));
                }
            }
        }
        let mut seen_areas = HashSet::new();
        for a in &self.areas {
            if a.is_null() || a.opening {
                continue;
            }
            if !built.there.contains(&("area", a.id.clone())) {
                let obj = a.object.as_ref().unwrap_or(&a.id);
                if seen_areas.insert(obj) {
                    missing.push(format!("area {obj}"));
                }
            }
        }
        for l in &self.links {
            if l.id.0.starts_with("~tie") || l.id.0.starts_with("~hinge") {
                continue;
            }
            if !built.there.contains(&("link", l.id.clone())) {
                missing.push(format!("link {}", l.id));
            }
        }
        if !missing.is_empty() {
            let count = missing.len();
            let noun = if count == 1 {
                "object is"
            } else {
                "objects are"
            };
            let shown = if count > 5 {
                format!("{} and {} more", missing[..5].join(", "), count - 5)
            } else {
                missing.join(", ")
            };
            return bad(format!(
                "load case {}: lateral loads made by the program need the whole building, and {count} {noun} not there at the end of {named} ({shown})",
                c.id
            ));
        }
        Ok(())
    }

    fn stage_case(&self, c: &LoadCase, n: &NonlinearCase) -> Result<(), String> {
        let Some(stages) = &n.stages else {
            if n.save_stages.is_some() || n.stage_steps.is_some() {
                return Err("save_stages and stage_steps require stages".into());
            }
            return Ok(());
        };
        self.check_large_stage(c, n)?;
        if stages.is_empty() {
            return Err("give at least one stage".into());
        }
        if !c.loads.is_empty()
            || !c.node_loads.is_empty()
            || !c.frame_loads.is_empty()
            || !c.area_loads.is_empty()
            || !c.wind_loads.is_empty()
            || c.self_weight != 0.
        {
            return Err("a staged case takes its loads in its stages (loads)".into());
        }
        for (field, set) in [
            ("control", n.control.is_some()),
            ("save", n.save.is_some()),
            ("cracked", c.cracked.is_some()),
        ] {
            if set {
                return Err(format!("stages and {field} cannot be used together"));
            }
        }
        if n.stage_steps == Some(0) {
            return Err("stage_steps must be 1 or more".into());
        }
        if !matches!(n.save_stages.as_deref(), None | Some("last" | "each")) {
            return Err("save_stages must be last or each".into());
        }
        if self
            .p_delta
            .as_ref()
            .is_some_and(|p| p.method == PDeltaMethod::Mass)
        {
            return Err("P-Delta from the mass in stages: not built yet".into());
        }
        if self.sections.iter().any(|s| s.stiff_zone)
            || self.area_sections.iter().any(|s| s.stiff_zone)
        {
            return Err("stages with automatic stiff zones: not built yet".into());
        }
        let mut names = HashSet::new();
        let mut built = self.built_before(c).unwrap_or_default();
        let keeps = self.kept_p_delta(c);
        if c.nonlinear.as_ref().is_some_and(|n| n.timed()) {
            if let Some(from) = keeps {
                return Err(format!("the case keeps the P-Delta of {from}, which is not made again while its concrete ages: give the case geometry \"p-delta\" of its own"));
            }
        }
        let mut gone = HashSet::new();
        for (i, s) in stages.iter().enumerate() {
            let name = s.label(i);
            if !names.insert(name.clone()) {
                return Err(format!("stage {name}: duplicate stage name"));
            }
            if let Some(from) = keeps {
                let parts = s.resolve(self).map_err(|e| format!("stage {name}: {e}"))?;
                let back =
                    (parts.add.iter().flat_map(PartList::objects)).find(|o| gone.contains(o));
                let what = match back {
                    Some((kind, id)) => format!("adds {kind} {id} back"),
                    None if !parts.change.is_empty() => "changes a section".into(),
                    None => String::new(),
                };
                if !what.is_empty() {
                    return Err(format!(
                        "stage {name} {what}, and the case keeps the P-Delta of {from}, which is not made again for it: give the case geometry \"p-delta\" of its own"
                    ));
                }
                gone.extend(parts.remove.iter().flat_map(PartList::objects));
            }
            self.stage_rules(s, &name, &mut built)
                .map_err(|e| format!("stage {name}: {e}"))?;
        }
        Ok(())
    }

    /// The case with P-Delta whose geometric stiffness `c` keeps: the nearest one it goes on from, when it has
    /// none of its own.
    fn kept_p_delta<'a>(&'a self, c: &'a LoadCase) -> Option<&'a Id> {
        let own = |c: &LoadCase| (c.nonlinear.as_ref()).is_some_and(|n| !n.geometry.is_none());
        let mut seen = HashSet::new();
        let mut at = c;
        while !own(at) {
            let id = at.nonlinear.as_ref()?.continue_from.as_ref()?;
            at = self.load_cases.iter().find(|x| &x.id == id)?;
            if !seen.insert(id) {
                return None;
            }
        }
        (!std::ptr::eq(at, c)).then_some(&at.id)
    }

    fn stage_rules(&self, s: &Stage, name: &str, built: &mut Built) -> Result<(), String> {
        for other in std::iter::once(&s.other)
            .chain(s.add.iter().map(|v| &v.other))
            .chain(s.remove.iter().map(|v| &v.other))
            .chain(s.change.iter().map(|v| &v.other))
            .chain(s.loads.iter().map(|v| &v.other))
        {
            if let Some(k) = other.keys().next() {
                return Err(format!("unknown field {k}"));
            }
        }
        if !s.days.is_finite() || s.days < 0. {
            return Err("days must be a number of 0 or more".into());
        }
        if s.add.iter().any(|x| !x.age.is_finite() || x.age < 0.) {
            return Err("age must be a number of 0 or more".into());
        }
        let parts = s.resolve(self)?;
        built.advance(&parts, name)?;
        for (ch, list) in s.change.iter().zip(&parts.change) {
            self.change_rules(ch, list)?
        }
        for (l, g) in s.loads.iter().zip(&parts.loads) {
            let id = &l.pattern;
            if l.on == LoadOn::Missing {
                return Err(format!("pattern {id}: give on"));
            }
            if !l.scale.is_finite() {
                return Err(format!("pattern {id}: scale must be a number"));
            }
            if l.applied.is_some() && s.parts.is_some() {
                continue;
            }
            let p = self
                .load_patterns
                .iter()
                .find(|p| p.id == *id)
                .ok_or_else(|| format!("unknown pattern {id}"))?;
            if p.steps() > 1 {
                return Err(format!(
                    "pattern {id} has several steps, which stages do not take"
                ));
            }
            if !p.wind_loads.is_empty() {
                return Err(format!(
                    "pattern {id} has user wind loads, which stages do not take"
                ));
            }
            if p.notional.is_some() {
                return Err(format!(
                    "pattern {id} is a notional load, which stages do not take yet"
                ));
            }
            if p.auto.is_some()
                || p.wind.is_some()
                || p.seismic.is_some()
                || p.seismic_spectrum.is_some()
            {
                return Err(format!(
                    "pattern {id} is an automatic lateral load, which stages do not take"
                ));
            }
            if p.self_weight * l.scale != 0. {
                let set = g.as_ref().map(PartList::set);
                for (obj, when) in &built.changed {
                    if built.acts(&l.on, set.as_ref(), obj) {
                        let where_changed = match built.changed_case.get(obj) {
                            Some(prev) => format!("stage {when} of {prev}"),
                            None => format!("stage {when}"),
                        };
                        return Err(format!(
                            "pattern {id} has self-weight and {} {} changed its section in {where_changed}: not built yet",
                            obj.0, obj.1
                        ));
                    }
                }
            }
        }
        Ok(())
    }

    fn change_rules(&self, ch: &StageChange, p: &PartList) -> Result<(), String> {
        if !matches!(ch.loads.as_deref(), None | Some("keep" | "drop")) {
            return Err(format!(
                "loads of the change of group {}: \"keep\" or \"drop\"",
                ch.group
            ));
        }
        if !p.links.is_empty() || (!p.frames.is_empty() && !p.areas.is_empty()) {
            return Err(format!(
                "group {}: a change of section takes frames only or areas only",
                ch.group
            ));
        }
        let id = &ch.section;
        let unknown = || format!("unknown section {id}");
        for obj in &p.frames {
            let f = self
                .frames
                .iter()
                .find(|f| f.id == *obj)
                .ok_or_else(|| format!("unknown frame {obj}"))?;
            let new = self
                .sections
                .iter()
                .find(|s| s.id == *id)
                .ok_or_else(unknown)?;
            let reason =
                if f.is_null() {
                    "no section"
                } else if !f.hinges.is_empty() {
                    "it has hinges"
                } else if new.nonprismatic.is_some()
                    || self
                        .sections
                        .iter()
                        .any(|s| s.id == f.section && s.nonprismatic.is_some())
                {
                    "a nonprismatic section"
                } else if f.insertion.as_ref().is_some_and(|i| {
                    i.point != 10 || i.offset_i != [0.; 3] || i.offset_j != [0.; 3]
                }) {
                    "an insertion point off its centroid"
                } else {
                    continue;
                };
            return Err(format!(
                "the section of frame {obj} cannot be changed ({reason})"
            ));
        }
        for obj in &p.areas {
            let a = self
                .areas
                .iter()
                .find(|a| a.id == *obj)
                .ok_or_else(|| format!("unknown area {obj}"))?;
            let new = self.area_section(id).ok_or_else(unknown)?;
            let reason = if let Some(old) = self.area_section(&a.section) {
                if a.insertion.is_some() {
                    "offset area"
                } else if self.area_has_fiber_wall(a, old) || self.area_has_fiber_wall(a, new) {
                    "fiber wall"
                } else if (old.kind == ShellType::Membrane) != (new.kind == ShellType::Membrane) {
                    "sections must both be Shell or both Membrane"
                } else {
                    continue;
                }
            } else {
                "no section"
            };
            return Err(format!(
                "the section of area {obj} cannot be changed ({reason})"
            ));
        }
        Ok(())
    }
}
