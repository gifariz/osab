//! Checks of `limit_states`, component `limits` (plastic link laws and hinge properties), and `acceptance`.
//! Runs after every other check so a model without these fields gives the same first message as before.

use super::{bad, unique};
use crate::model::acceptance::{CapacitySpec, ForceTarget};
use crate::model::walls::Kind;
use crate::model::{
    AcceptanceAt, AcceptanceCheck, AcceptanceQuantity, ComboType, Id, LawKind, Model,
};
use crate::prepare::walls;
use crate::Error;
use std::collections::HashSet;

const FORCE_NAMES: [&str; 6] = ["P", "V2", "V3", "T", "M2", "M3"];
const LINK_DIRECTIONS: [&str; 6] = ["U1", "U2", "U3", "R1", "R2", "R3"];

fn check_capacity(what: &str, target: &str, cap: &CapacitySpec) -> Result<(), Error> {
    match cap {
        CapacitySpec::Value(v) => {
            if !(v.is_finite() && *v > 0.0) {
                return bad(format!(
                    "{what}: {target}: capacity must be a number above 0"
                ));
            }
            Ok(())
        }
        CapacitySpec::From { from } => bad(format!(
            "{what}: {target}: capacity from {from}: not built yet"
        )),
    }
}

/// The factors of a force or capacity check.
fn check_factors(what: &str, check: &AcceptanceCheck) -> Result<(), Error> {
    if check.gamma.is_some_and(|g| !(g.is_finite() && g > 0.0)) {
        return bad(format!("{what}: \"gamma\" must be a number above 0"));
    }
    if check.phi.is_some_and(|p| !(p > 0.0 && p <= 1.0)) {
        return bad(format!(
            "{what}: \"phi\" must be a number above 0 and at most 1"
        ));
    }
    Ok(())
}

/// A check names an object the model does not have (often one deleted since): where, and what to do about it.
fn unknown(what: &str, kind: &str, name: &str) -> Result<(), Error> {
    bad(format!(
        "{what}: unknown {kind} {name}: the model has none of this name; change the check or take it out"
    ))
}

impl Model {
    /// The rules for what only the drawn model holds: the acceptance checks, and the capacity-only hinges a capacity
    /// check reads. The mesh step leaves both out of the analysis model, so [`Model::validate`] does not see them in a
    /// run: whoever takes a drawn model asks here first. Nothing is asked of a model without checks, nor of a
    /// capacity-only hinge that no check reads.
    pub fn check_drawn_acceptance(&self) -> Result<(), Error> {
        let Some(acc) = self.acceptance.as_ref().filter(|a| !a.is_empty()) else {
            return Ok(());
        };
        let reads_hinges = |c: &AcceptanceCheck| c.quantity == AcceptanceQuantity::Capacity;
        if acc.checks.iter().any(reads_hinges) {
            self.check_capacity_hinges()?;
        }
        self.check_acceptance()
    }

    /// Each pier with a story where its walls and columns give it forces, by the rules that make its cuts. None when a
    /// labelled object has a joint the model lacks: the joints' own rules name it.
    fn pier_stories(&self) -> Option<HashSet<(String, String)>> {
        let known: HashSet<&Id> = self.nodes.iter().map(|n| &n.id).collect();
        let areas = self
            .areas
            .iter()
            .filter(|a| a.pier.is_some() || a.spandrel.is_some());
        let frames = self
            .frames
            .iter()
            .filter(|f| f.pier.is_some() || f.spandrel.is_some());
        let mut joints = areas
            .flat_map(|a| &a.nodes)
            .chain(frames.flat_map(|f| &f.nodes));
        if !joints.all(|id| known.contains(id)) {
            return None;
        }
        let sections = walls::sections(self, &mut Vec::new());
        let piers = sections.into_iter().filter(|s| s.kind == Kind::Pier);
        Some(piers.map(|s| (s.label.0, s.story)).collect())
    }

    pub(super) fn check_acceptance(&self) -> Result<(), Error> {
        let mut limit_states: HashSet<&str> = HashSet::new();
        for ls in &self.limit_states {
            if ls.id.is_empty() {
                return bad("limit_states: a limit state needs a non-empty id".into());
            }
            if !limit_states.insert(ls.id.0.as_str()) {
                return bad(format!("duplicate limit state id {}", ls.id));
            }
        }

        // Link law limits: plastic laws only, positive finite numbers, naming a declared limit state.
        for p in &self.link_properties {
            for (dir, law) in &p.nonlinear {
                if law.limits.is_empty() {
                    continue;
                }
                if law.law != LawKind::Plastic {
                    return bad(format!(
                        "link property {}: {dir}: limits are only for plastic laws",
                        p.id
                    ));
                }
                let what = format!("link property {}: the {dir} plastic law", p.id);
                for (name, &v) in &law.limits {
                    if !(v.is_finite() && v > 0.0) {
                        return bad(format!("{what}: limit {name} must be a number above 0"));
                    }
                    if !limit_states.contains(name.as_str()) {
                        return bad(format!("{what}: limit {name} names an unknown limit state"));
                    }
                }
            }
        }

        // Hinge property limits: positivity already checked in check_hinge_property; check limit state names.
        for p in &self.hinge_properties {
            for name in p.limits.keys() {
                if !limit_states.contains(name.as_str()) {
                    return bad(format!(
                        "hinge property {}: limit {name} names an unknown limit state",
                        p.id
                    ));
                }
            }
        }

        // Material strain limits: sign and finiteness already checked in check_nonlinear_material;
        // check limit state names as for links and hinges.
        for m in &self.materials {
            if let Some(limits) = m.nonlinear.as_ref().and_then(|n| n.limits.as_ref()) {
                for name in limits.keys() {
                    if !limit_states.contains(name.0.as_str()) {
                        return bad(format!(
                            "material {}: limit {name} names an unknown limit state",
                            m.id
                        ));
                    }
                }
            }
        }

        let Some(acc) = &self.acceptance else {
            return Ok(());
        };
        unique("acceptance check", acc.checks.iter().map(|c| (&c.id, c)))?;
        let record_set_means: HashSet<&Id> = self
            .record_sets
            .iter()
            .filter_map(|s| s.mean.as_ref())
            .collect();
        let known_piers: HashSet<&str> = self
            .areas
            .iter()
            .filter_map(|a| a.pier.as_ref().map(|p| p.0.as_str()))
            .chain(
                self.frames
                    .iter()
                    .filter_map(|f| f.pier.as_ref().map(|p| p.0.as_str())),
            )
            .collect();
        let known_stories: HashSet<&str> = self.stories.iter().map(|s| s.id.0.as_str()).collect();
        let known_links: HashSet<&str> = self.links.iter().map(|l| l.id.0.as_str()).collect();
        let known_frames: HashSet<&str> = self.frames.iter().map(|f| f.id.0.as_str()).collect();
        let known_areas: HashSet<&str> = self.areas.iter().map(|a| a.id.0.as_str()).collect();

        for check in &acc.checks {
            let what = format!("acceptance check {}", check.id);
            if check.id.is_empty() {
                return bad("acceptance: a check needs a non-empty id".into());
            }
            let Some(combo) = self.load_combinations.iter().find(|c| c.id == check.over) else {
                return bad(format!(
                    "{what}: \"over\" names {}, which is not a load combination",
                    check.over
                ));
            };
            if combo.kind != ComboType::Mean || !record_set_means.contains(&check.over) {
                return bad(format!(
                    "{what}: \"over\" names {}, which is not a mean combination of a record set",
                    check.over
                ));
            }
            let check_no_force_fields = || -> Result<(), Error> {
                if check.force.is_some() {
                    return bad(format!("{what}: \"force\" is only for a force check"));
                }
                if check.gamma.is_some() {
                    return bad(format!("{what}: \"gamma\" is only for a force check"));
                }
                if check.phi.is_some() {
                    return bad(format!("{what}: \"phi\" is only for a force check"));
                }
                if check.factor_on.is_some() {
                    return bad(format!("{what}: \"factor_on\" is only for a force check"));
                }
                if !check.piers.is_empty() {
                    return bad(format!("{what}: \"piers\" is only for a force check"));
                }
                if !check.targets.is_empty() {
                    return bad(format!("{what}: \"targets\" is only for a force check"));
                }
                Ok(())
            };
            match check.quantity {
                AcceptanceQuantity::StoryDrift => {
                    check_no_force_fields()?;
                    let Some(lim) = check.limit else {
                        return bad(format!("{what}: a story_drift check needs a limit"));
                    };
                    if !(lim.is_finite() && lim > 0.0) {
                        return bad(format!("{what}: limit must be a number above 0"));
                    }
                    if check.limit_state.is_some() {
                        return bad(format!(
                            "{what}: \"limit_state\" is only for a components check"
                        ));
                    }
                    if matches!(check.at, Some(AcceptanceAt::Top | AcceptanceAt::Bottom)) {
                        return bad(format!(
                            "{what}: \"at\" on a story_drift check may only be \"end\" (\"top\" and \"bottom\" are for force checks)"
                        ));
                    }
                }
                AcceptanceQuantity::Components => {
                    check_no_force_fields()?;
                    let Some(ls) = &check.limit_state else {
                        return bad(format!("{what}: a components check needs \"limit_state\""));
                    };
                    if !limit_states.contains(ls.0.as_str()) {
                        return bad(format!("{what}: unknown limit state {ls}"));
                    }
                    if check.limit.is_some() {
                        return bad(format!(
                            "{what}: a components check takes its limits from the components, not \"limit\""
                        ));
                    }
                    if check.at.is_some() {
                        return bad(format!(
                            "{what}: \"at\" is not allowed on a components check"
                        ));
                    }
                }
                AcceptanceQuantity::Force => {
                    if check.limit.is_some() {
                        return bad(format!(
                            "{what}: a force check takes capacities per target, not \"limit\""
                        ));
                    }
                    if check.limit_state.is_some() {
                        return bad(format!(
                            "{what}: \"limit_state\" is only for a components check"
                        ));
                    }
                    if check.at == Some(AcceptanceAt::End) {
                        return bad(format!(
                            "{what}: \"at\": \"end\" is only for a story_drift check"
                        ));
                    }
                    check_factors(&what, check)?;
                    if check.piers.is_empty() && check.targets.is_empty() {
                        return bad(format!(
                            "{what}: a force check needs \"piers\" or \"targets\""
                        ));
                    }
                    if let Some(f) = &check.force {
                        // Beside targets alone it may be a link's direction: they name their own.
                        let direction =
                            check.piers.is_empty() && LINK_DIRECTIONS.contains(&f.as_str());
                        if !FORCE_NAMES.contains(&f.as_str()) && !direction {
                            return bad(format!("{what}: unknown force {f}"));
                        }
                    }
                    if !check.piers.is_empty() {
                        if check.force.is_none() {
                            return bad(format!(
                                "{what}: a force check with \"piers\" needs \"force\""
                            ));
                        }
                        let cuts = self.pier_stories();
                        let mut seen_piers: HashSet<(&str, &str)> = HashSet::new();
                        for row in &check.piers {
                            if !seen_piers.insert((row.pier.0.as_str(), row.story.as_str())) {
                                return bad(format!(
                                    "{what}: duplicate pier {} at story {}",
                                    row.pier, row.story
                                ));
                            }
                            let cut = (row.pier.0.clone(), row.story.clone());
                            if cuts.as_ref().is_some_and(|c| !c.contains(&cut)) {
                                if !known_piers.contains(row.pier.0.as_str()) {
                                    return unknown(&what, "pier", &row.pier.0);
                                }
                                if !known_stories.contains(row.story.as_str()) {
                                    return unknown(&what, "story", &row.story);
                                }
                                return bad(format!(
                                    "{what}: pier {} has no wall or column at story {}; change the check or take it out",
                                    row.pier, row.story
                                ));
                            }
                            let label = format!("pier {} at story {}", row.pier, row.story);
                            check_capacity(&what, &label, &row.capacity)?;
                        }
                    }
                    for target in &check.targets {
                        match target {
                            ForceTarget::Link {
                                link,
                                direction,
                                capacity,
                            } => {
                                if !known_links.contains(link.0.as_str()) {
                                    return unknown(&what, "link", &link.0);
                                }
                                if !LINK_DIRECTIONS.contains(&direction.as_str()) {
                                    return bad(format!(
                                        "{what}: link {link}: unknown direction {direction}"
                                    ));
                                }
                                check_capacity(
                                    &what,
                                    &format!("link {link} {direction}"),
                                    capacity,
                                )?;
                            }
                            ForceTarget::Frame {
                                frame,
                                station: _,
                                force,
                                capacity,
                            } => {
                                if !known_frames.contains(frame.0.as_str()) {
                                    return unknown(&what, "frame", &frame.0);
                                }
                                if !FORCE_NAMES.contains(&force.as_str()) {
                                    return bad(format!(
                                        "{what}: frame {frame}: unknown force {force}"
                                    ));
                                }
                                check_capacity(&what, &format!("frame {frame} {force}"), capacity)?;
                            }
                            ForceTarget::Wall {
                                wall,
                                force,
                                capacity,
                            } => {
                                if !known_areas.contains(wall.0.as_str()) {
                                    return unknown(&what, "wall", &wall.0);
                                }
                                if !FORCE_NAMES.contains(&force.as_str()) {
                                    return bad(format!(
                                        "{what}: wall {wall}: unknown force {force}"
                                    ));
                                }
                                check_capacity(&what, &format!("wall {wall} {force}"), capacity)?;
                                return bad(format!(
                                    "{what}: wall {wall}: wall area shear: not built yet"
                                ));
                            }
                        }
                    }

                    // Every record in the set must continue the same gravity case.
                    check_shared_gravity_case(self, &what, combo)?;
                }
                AcceptanceQuantity::Capacity => {
                    if check.limit.is_some() {
                        return bad(format!(
                            "{what}: a capacity check takes capacities from hinge assignments, not \"limit\""
                        ));
                    }
                    if check.limit_state.is_some() {
                        return bad(format!(
                            "{what}: \"limit_state\" is only for a components check"
                        ));
                    }
                    if check.at.is_some() {
                        return bad(format!(
                            "{what}: \"at\" is set on each hinge assignment, not on a capacity check"
                        ));
                    }
                    if check.force.is_some() {
                        return bad(format!("{what}: \"force\" is only for a force check"));
                    }
                    if !check.piers.is_empty() {
                        return bad(format!("{what}: \"piers\" is only for a force check"));
                    }
                    if !check.targets.is_empty() {
                        return bad(format!("{what}: \"targets\" is only for a force check"));
                    }
                    check_factors(&what, check)?;
                    let has_cap_on = |id: &Id| -> bool {
                        if let Some(p) = self.hinge_property(id) {
                            p.is_capacity() && p.capacity.is_some()
                        } else if let Some(r) = self.hinge_rule(id) {
                            r.is_capacity() && r.capacity.is_some()
                        } else {
                            false
                        }
                    };
                    let mut has_capacity = false;
                    for frame in &self.frames {
                        for h in &frame.hinges {
                            if has_cap_on(&h.property) {
                                has_capacity = true;
                            }
                        }
                    }
                    for area in &self.areas {
                        let Some(sec) = self.area_section(&area.section) else {
                            continue;
                        };
                        for h in self.effective_area_hinges(area, sec) {
                            if has_cap_on(&h.property) {
                                if let Some(entry) = self.hinge_entry(&h.property) {
                                    if entry.over().is_wall() {
                                        return bad(format!(
                                            "{what}: area {}: wall area capacity check (over \"wall\"): not built yet",
                                            area.id
                                        ));
                                    }
                                    has_capacity = true;
                                }
                            }
                        }
                    }
                    if !has_capacity {
                        return bad(format!(
                            "{what}: a capacity check needs at least one capacity-only hinge assignment"
                        ));
                    }
                    // Every record in the set must continue the same gravity case.
                    check_shared_gravity_case(self, &what, combo)?;
                }
            }
        }
        Ok(())
    }
}

fn check_shared_gravity_case(
    model: &Model,
    what: &str,
    combo: &crate::model::LoadCombination,
) -> Result<(), Error> {
    let mut gravity_case: Option<&Id> = None;
    for item in &combo.items {
        let Some(case_id) = item.case.as_ref().or(item.combo.as_ref()) else {
            continue;
        };
        let cf = model
            .history_cases
            .iter()
            .find(|h| h.id == *case_id)
            .and_then(|h| h.continue_from.as_ref());
        let Some(cf) = cf else {
            return bad(format!(
                "{what}: record {case_id}: no gravity case to take F_g from"
            ));
        };
        if let Some(first) = gravity_case {
            if first != cf {
                return bad(format!(
                    "{what}: records continue different cases ({first} and {cf})"
                ));
            }
        } else {
            gravity_case = Some(cf);
        }
    }
    if gravity_case.is_none() {
        return bad(format!("{what}: no gravity case to take F_g from"));
    }
    Ok(())
}
