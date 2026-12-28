//! Staged construction cases (ETABS `Nonlinear Static Staged Construction` and automatic construction sequence).

use std::collections::{BTreeSet, HashMap, HashSet};

use osab_solver::model::history::{HistoryCase, HistoryType};
use osab_solver::model::materials::ConcreteTime;
use osab_solver::model::{
    Geometry, Group, LoadCase, LoadOn, Model, NonlinearCase, Stage, StageAdd, StageChange,
    StageGroup, StageLoad,
};
use osab_solver::Id;

use super::import::Ctx;
use crate::core::cases::{nonlinear_settings, p_delta_geometry};
use crate::core::stages::{chain_of, is_all_objects_group, name_for_listed_all};
use crate::rules::{Rec, DEPENDENCY_MISSING};

/// Data for creep, shrinkage and strength gain in a file where nothing uses it.
const NO_TIMED_CASE: &str =
    "creep, shrinkage and strength gain: no staged case of the file has time effects";

#[derive(Default, Debug, Clone, PartialEq)]
pub(super) struct RawMatTime {
    pub code: Option<String>,
    pub aging: Option<bool>,
    pub creep: Option<bool>,
    pub shrinkage: Option<bool>,
    pub modulus_factor: Option<f64>,
    pub creep_factor: Option<f64>,
    pub shrinkage_factor: Option<f64>,
    pub humidity: Option<f64>,
    pub shrinkage_start: Option<f64>,
}

#[derive(Default)]
pub(super) struct TimeDepRaw {
    pub mat_active: BTreeSet<String>,
    pub mat_keys: Vec<String>,
    pub mats: HashMap<String, RawMatTime>,
    pub frame_notional: Vec<(String, f64)>,
    pub shell_notional: Vec<String>,
    pub line_rebar_ratio: Vec<(String, f64)>,
    pub area_rebar_ratio: Vec<(String, f64)>,
    pub time_dep_cases: Vec<String>,
    pub case_time_steps: HashMap<String, Option<f64>>,
    pub max_steps_time_dep: Vec<String>,
}

pub(super) struct RawAdd {
    pub group: String,
    pub age: f64,
}

pub(super) struct RawChange {
    pub group: String,
    pub section: String,
}

pub(super) struct RawLoad {
    pub group: String,
    pub if_added: bool,
    pub pattern: String,
    pub scale: f64,
}

pub(super) struct RawStage {
    pub name: String,
    pub days: f64,
    pub add: Vec<RawAdd>,
    pub remove: Vec<String>,
    pub change: Vec<RawChange>,
    pub loads: Vec<RawLoad>,
    pub seen_load: bool,
    pub load_before_add_noted: bool,
}

pub(super) struct RawStaged {
    pub name: String,
    pub continue_from: Option<Id>,
    pub geometry: Geometry,
    pub save_stages: Option<String>,
    pub stage_steps: Option<usize>,
    pub time_effects: bool,
    pub max_steps_time_dependent: Option<f64>,
    pub stages: Vec<RawStage>,
    pub stage_index: HashMap<String, usize>,
    /// When set, the whole case is left out at finish with (rule, what, effect).
    pub drop_reason: Option<(&'static str, String, String)>,
}

#[derive(Default)]
pub(super) struct RawAutoConstruction {
    pub name: Option<String>,
    pub num_stories: Option<usize>,
    pub geometry: Geometry,
    pub excluded: Option<String>,
    pub loads: Vec<(String, f64)>,
    pub drop_reason: Option<(&'static str, String, String)>,
}

impl RawAutoConstruction {
    fn set_drop(&mut self, rule: &'static str, what: impl Into<String>, effect: impl Into<String>) {
        if self.drop_reason.is_none() {
            self.drop_reason = Some((rule, what.into(), effect.into()));
        }
    }
}

/// Read one `AUTOCONSTRUCTIONCASE` record in `$ AUTO CONSTRUCTION SEQUENCE CASE`.
pub(super) fn auto_construction(ctx: &mut Ctx, rec: &mut Rec) {
    let auto = ctx
        .cases
        .auto_construction
        .get_or_insert_with(Default::default);
    // Any key outside the supported/ignored set leaves the automatic construction case out with a row.
    let other_key: Option<String> = rec
        .pairs()
        .find(|(k, _)| {
            !matches!(
                *k,
                "NAME"
                    | "NUMBERSTORIES"
                    | "LOADPAT"
                    | "NLGEOMTYPE"
                    | "EXCLUDEDGROUP"
                    | "USEINDESIGNCOMBOS"
            )
        })
        .map(|(k, _)| k.to_string());
    if let Some(other_key) = other_key {
        auto.set_drop(
            "case.auto-construction.key",
            format!("automatic construction sequence key {other_key}"),
            "unsupported key in AUTO CONSTRUCTION SEQUENCE CASE: case left out with its combinations",
        );
        rec.take_all();
        return;
    }
    if let Some(n) = rec.take_text("NAME") {
        auto.name = Some(n.to_string());
    }
    if let Some(geom) = rec.take_text("NLGEOMTYPE") {
        let case_name = auto
            .name
            .as_deref()
            .unwrap_or("automatic construction sequence");
        auto.geometry = match geom {
            "None" => Geometry::None,
            "PDelta" => p_delta_geometry(&mut ctx.report, case_name, false, true, false),
            "LargeDispl" => Geometry::Large,
            other => {
                rec.unknown_value("NLGEOMTYPE", other, &mut ctx.report);
                Geometry::None
            }
        };
    }
    if let Some(g) = rec.take_text("EXCLUDEDGROUP") {
        auto.excluded = Some(g.to_string());
    }
    if let Some(k) = rec.take_number("NUMBERSTORIES", &ctx.units, &mut ctx.report) {
        if k >= 1.0 && k.fract() == 0.0 && k < usize::MAX as f64 {
            auto.num_stories = Some(k as usize);
        } else {
            auto.set_drop(
                "case.auto-construction.stories",
                format!("automatic construction sequence NUMBERSTORIES {k}"),
                "NUMBERSTORIES must be a positive integer: case left out with its combinations",
            );
        }
    }
    while let Some(vals) = rec.take("LOADPAT") {
        let pat = vals.first().map(|t| t.as_str().to_string());
        let sf = vals.get(1).and_then(|t| t.number());
        match (pat, sf) {
            (Some(p), Some(f)) if f.is_finite() => auto.loads.push((p, f)),
            _ => auto.set_drop(
                "case.auto-construction.load",
                "automatic construction sequence LOADPAT without pattern and scale",
                "case left out with its combinations",
            ),
        }
    }
}

impl RawStaged {
    pub(super) fn new(name: String) -> Self {
        Self {
            name,
            continue_from: None,
            geometry: Geometry::None,
            save_stages: None,
            stage_steps: None,
            time_effects: false,
            max_steps_time_dependent: None,
            stages: Vec::new(),
            stage_index: HashMap::new(),
            drop_reason: None,
        }
    }

    fn set_drop(&mut self, rule: &'static str, what: impl Into<String>, effect: impl Into<String>) {
        if self.drop_reason.is_none() {
            self.drop_reason = Some((rule, what.into(), effect.into()));
        }
    }

    fn stage_mut(&mut self, name: &str) -> &mut RawStage {
        if let Some(&i) = self.stage_index.get(name) {
            return &mut self.stages[i];
        }
        let i = self.stages.len();
        self.stage_index.insert(name.to_string(), i);
        self.stages.push(RawStage {
            name: name.to_string(),
            days: 0.0,
            add: Vec::new(),
            remove: Vec::new(),
            change: Vec::new(),
            loads: Vec::new(),
            seen_load: false,
            load_before_add_noted: false,
        });
        &mut self.stages[i]
    }
}

/// Read one `LOADCASE` record belonging to a staged construction case.
pub(super) fn record(ctx: &mut Ctx, rec: &mut Rec, si: usize) {
    let case_name = ctx.cases.staged[si].name.clone();

    // Mass source: read and ignore (OSAB uses the model's mass source).
    rec.take_text("MASSSOURCE");

    if let Some(geom) = rec.take_text("NLGEOMTYPE") {
        let g = match geom {
            "None" => Geometry::None,
            "PDelta" => p_delta_geometry(&mut ctx.report, &case_name, false, true, false),
            "LargeDispl" => Geometry::Large,
            other => {
                rec.unknown_value("NLGEOMTYPE", other, &mut ctx.report);
                Geometry::None
            }
        };
        ctx.cases.staged[si].geometry = g;
    }

    if let Some(td) = rec.take_text("TIMEDEPMATPROP") {
        if td.eq_ignore_ascii_case("Yes") {
            ctx.cases.staged[si].time_effects = true;
        }
    }

    if let Some(saved) = rec.take_text("RESULTSSAVEDSTAGED") {
        match saved {
            "FinalStageEnd" => {
                ctx.cases.staged[si].save_stages = None;
                ctx.cases.staged[si].stage_steps = None;
            }
            "EachStageEnd" => {
                ctx.cases.staged[si].save_stages = Some("each".into());
                ctx.cases.staged[si].stage_steps = None;
            }
            "StartAndEndEachStage" => {
                ctx.cases.staged[si].save_stages = Some("each".into());
                ctx.cases.staged[si].stage_steps = None;
                ctx.report.drop(
                    "case.staged.start-and-end",
                    "staged case saving at both stage start and stage end",
                    "the start of a stage is not saved; only each stage end is saved",
                    Some(&case_name),
                );
            }
            "TwoOrMoreTimesEachStage" => {
                ctx.cases.staged[si].save_stages = Some("each".into());
                if let Some(n) =
                    rec.take_number("MINSTEPSINSTANTANEOUS", &ctx.units, &mut ctx.report)
                {
                    if n >= 1.0 && n.fract() == 0.0 && n < usize::MAX as f64 {
                        let steps = n as usize;
                        ctx.cases.staged[si].stage_steps = (steps > 1).then_some(steps);
                    }
                }
                if let Some(m) =
                    rec.take_number("MAXSTEPSTIMEDEPENDENT", &ctx.units, &mut ctx.report)
                {
                    ctx.cases.staged[si].max_steps_time_dependent = Some(m);
                }
            }
            other => {
                ctx.cases.staged[si].set_drop(
                    "case.staged.saved",
                    format!("staged case saving option {other}"),
                    "left out with its combinations",
                );
            }
        }
    } else {
        if let Some(n) = rec.take_number("MINSTEPSINSTANTANEOUS", &ctx.units, &mut ctx.report) {
            if n >= 1.0 && n.fract() == 0.0 && n < usize::MAX as f64 {
                let steps = n as usize;
                ctx.cases.staged[si].stage_steps = (steps > 1).then_some(steps);
            }
        }
        if let Some(m) = rec.take_number("MAXSTEPSTIMEDEPENDENT", &ctx.units, &mut ctx.report) {
            ctx.cases.staged[si].max_steps_time_dependent = Some(m);
        }
    }

    // Nonlinear solution settings: report non-defaults and never put them on a staged case.
    let scheme = rec.peek_text("SOLUTIONSCHEME");
    let changed_scheme = scheme.filter(|&value| value != "Iterative Events");
    nonlinear_settings(
        &mut ctx.report,
        &case_name,
        [
            ("MAXTOTALSTEPS", rec.peek_text("MAXTOTALSTEPS"), 200.0),
            ("MAXNULLSTEPS", rec.peek_text("MAXNULLSTEPS"), 50.0),
            ("MAXITERCS", rec.peek_text("MAXITERCS"), 10.0),
            ("MAXITERNR", rec.peek_text("MAXITERNR"), 40.0),
            ("ITERCONVTOL", rec.peek_text("ITERCONVTOL"), 1e-4),
        ],
        changed_scheme.map(|value| ("SOLUTIONSCHEME", value)),
    );

    let Some(stage_name) = rec.take_text("STAGE").map(str::to_string) else {
        return;
    };

    if let Some(days) = rec.take_number("DURATION", &ctx.units, &mut ctx.report) {
        ctx.cases.staged[si].stage_mut(&stage_name).days = days;
    }
    if let Some(out) = rec.take_text("PROVIDEOUTPUT") {
        if !out.eq_ignore_ascii_case("Yes") {
            ctx.report.drop(
                "case.staged.provide-output",
                "stage output turned off (PROVIDEOUTPUT)",
                "OSAB saves every stage when saving each stage",
                Some(&format!("{case_name} / {stage_name}")),
            );
        }
        // Ensure stage exists in order even when DURATION is absent.
        ctx.cases.staged[si].stage_mut(&stage_name);
    }

    let Some(op) = rec.take_text("OPERATION").map(str::to_string) else {
        ctx.cases.staged[si].stage_mut(&stage_name);
        return;
    };

    let obj_type = rec.take_text("OBJECTTYPE").map(str::to_string);
    let obj_name = rec.take_text("OBJECTNAME").map(str::to_string);
    let age = rec.take_number("AGE", &ctx.units, &mut ctx.report);
    let sec_type = rec.take_text("SECTIONTYPE").map(str::to_string);
    let sec_name = rec.take_text("SECTIONNAME").map(str::to_string);
    let load_type = rec.take_text("LOADTYPE").map(str::to_string);
    let load_name = rec.take_text("LOADNAME").map(str::to_string);
    let scale = rec.take_number("SF", &ctx.units, &mut ctx.report);

    if obj_type.as_deref() != Some("Group") {
        let got = obj_type.as_deref().unwrap_or("(missing)");
        ctx.cases.staged[si].set_drop(
            "case.staged.object-type",
            format!("staged operation on OBJECTTYPE {got}"),
            format!(
                "only OBJECTTYPE \"Group\" is supported (\"{got}\" names a program-internal object id not held in the text): case left out with its combinations"
            ),
        );
        return;
    }
    let Some(group) = obj_name else {
        ctx.cases.staged[si].set_drop(
            "case.staged.object-name",
            "staged operation without OBJECTNAME",
            "case left out with its combinations",
        );
        return;
    };

    match op.as_str() {
        "Add Structure" => {
            let st = ctx.cases.staged[si].stage_mut(&stage_name);
            let warn_order = st.seen_load && !st.load_before_add_noted;
            if warn_order {
                st.load_before_add_noted = true;
            }
            st.add.push(RawAdd {
                group,
                age: age.unwrap_or(0.0),
            });
            if warn_order {
                ctx.report.drop(
                    "case.staged.load-before-add",
                    "stage listing a load before an add",
                    "OSAB applies loads after the stage's adds",
                    Some(&format!("{case_name} / {stage_name}")),
                );
            }
        }
        "Remove Structure" => {
            ctx.cases.staged[si]
                .stage_mut(&stage_name)
                .remove
                .push(group);
        }
        "Change Sections" => {
            if sec_type.as_deref() != Some("Frame") {
                let got = sec_type.as_deref().unwrap_or("(missing)");
                ctx.cases.staged[si].set_drop(
                    "case.staged.section-type",
                    format!("staged section change of SECTIONTYPE {got}"),
                    "only frame section changes are supported: case left out with its combinations",
                );
                return;
            }
            let Some(section) = sec_name else {
                ctx.cases.staged[si].set_drop(
                    "case.staged.section-name",
                    "staged section change without SECTIONNAME",
                    "case left out with its combinations",
                );
                return;
            };
            ctx.cases.staged[si]
                .stage_mut(&stage_name)
                .change
                .push(RawChange { group, section });
        }
        "Load Objects" | "Load Objects If Added" => {
            if load_type.as_deref() != Some("Load Pattern") {
                let got = load_type.as_deref().unwrap_or("(missing)");
                ctx.cases.staged[si].set_drop(
                    "case.staged.load-type",
                    format!("staged load of LOADTYPE {got}"),
                    "only Load Pattern staged loads are supported: case left out with its combinations",
                );
                return;
            }
            let Some(pattern) = load_name else {
                ctx.cases.staged[si].set_drop(
                    "case.staged.load-name",
                    "staged load without LOADNAME",
                    "case left out with its combinations",
                );
                return;
            };
            let st = ctx.cases.staged[si].stage_mut(&stage_name);
            st.seen_load = true;
            st.loads.push(RawLoad {
                group,
                if_added: op == "Load Objects If Added",
                pattern,
                scale: scale.unwrap_or(1.0),
            });
        }
        other => {
            ctx.cases.staged[si].set_drop(
                "case.staged.operation",
                format!("staged operation {other}"),
                "unsupported staged operation: case left out with its combinations",
            );
        }
    }
}

/// Resolve all staged cases at the end of import (with every object, link, group, hinge and pattern in
/// place), validate each staged case, with the cases it goes on from, via `Model::check_stages` and
/// `osab_mesh::mesh`, and drop any case (staged or dependent) that the solver refuses.
pub(super) fn finish(ctx: &mut Ctx) {
    let mut raw_staged = std::mem::take(&mut ctx.cases.staged);
    let raw_auto = ctx.cases.auto_construction.take();
    if raw_staged.is_empty() && raw_auto.is_none() {
        return;
    }
    listed_all(ctx);

    let mut staged_ids: HashSet<String> = HashSet::new();
    let mut kept_staged: HashSet<String> = HashSet::new();
    let mut dropped_staged: HashSet<String> = HashSet::new();

    // In the order of the load cases: a case after the one it goes on from.
    let place: HashMap<&str, usize> = ctx
        .model
        .load_cases
        .iter()
        .enumerate()
        .map(|(i, c)| (c.id.0.as_str(), i))
        .collect();
    raw_staged.sort_by_key(|raw| place.get(raw.name.as_str()).copied());
    let placed: HashSet<String> = place.keys().map(|id| id.to_string()).collect();

    for raw in raw_staged {
        staged_ids.insert(raw.name.clone());
        if !placed.contains(&raw.name) {
            // Reported with the case it starts from, which is not there.
            dropped_staged.insert(raw.name);
            continue;
        }
        if let Some((rule, what, effect)) = raw.drop_reason {
            ctx.report.drop(rule, &what, &effect, Some(&raw.name));
            dropped_staged.insert(raw.name);
            continue;
        }
        if let Some(from) = &raw.continue_from {
            let chain = chain_of(&ctx.model, from);
            if chain.iter().any(|c| dropped_staged.contains(&c.id.0)) {
                let (rule, effect) = DEPENDENCY_MISSING;
                ctx.report.drop(
                    rule,
                    "cases starting from a case left out",
                    effect,
                    Some(&raw.name),
                );
                dropped_staged.insert(raw.name);
                continue;
            }
        }
        // Resolve the raw stages into OSAB stages.
        let mut built = match build_staged_case(ctx, &raw) {
            Ok(case) => case,
            Err((rule, what, effect)) => {
                ctx.report.drop(rule, &what, &effect, Some(&raw.name));
                dropped_staged.insert(raw.name);
                continue;
            }
        };

        // A stage's change keeps each frame's own material; a section of another material would change both.
        if let Some((rule, what, effect)) = changed_material(ctx, &built) {
            ctx.report.drop(rule, &what, &effect, Some(&raw.name));
            dropped_staged.insert(raw.name);
            continue;
        }

        // Mark section changes on parts that already carry loads from earlier stages with
        // `"loads": "drop"`, matching the source program's behaviour.
        let drop_changes = mark_loaded_section_changes(&ctx.model, &mut built);

        // Check if any group named by this staged case lost a member during import.
        report_lost_group_members(ctx, &raw.name, &built);

        // Validate this staged case, after those it goes on from, via Model::check_stages and osab_mesh::mesh.
        match check_single_staged(ctx, &built) {
            Ok(()) => {
                if !drop_changes.is_empty() {
                    let detail = drop_changes
                        .iter()
                        .map(|(st, grp)| format!("stage {st} group {grp}"))
                        .collect::<Vec<_>>()
                        .join(", ");
                    ctx.report.warn(
                        "case.staged.change-drops-loads",
                        &format!("staged section change ({}, {})", raw.name, detail),
                        "the loads already on these parts are taken away at the change. Without \"loads\": \"drop\" OSAB would keep them.",
                        drop_changes.len(),
                    );
                }
                if raw.time_effects {
                    ctx.time_dep.time_dep_cases.push(raw.name.clone());
                    ctx.time_dep
                        .case_time_steps
                        .insert(raw.name.clone(), raw.max_steps_time_dependent);
                }
                if raw.max_steps_time_dependent.is_some() {
                    ctx.time_dep.max_steps_time_dep.push(raw.name.clone());
                }
                if let Some(slot) = ctx.model.load_cases.iter_mut().find(|c| c.id.0 == raw.name) {
                    *slot = built;
                } else {
                    ctx.model.load_cases.push(built);
                }
                kept_staged.insert(raw.name);
            }
            Err(msg) => {
                ctx.report.drop(
                    "case.staged.solver",
                    "staged construction cases not supported by the solver yet",
                    &msg,
                    Some(&raw.name),
                );
                dropped_staged.insert(raw.name);
            }
        }
    }

    if let Some(auto) = raw_auto {
        finish_auto_construction(ctx, auto, &mut kept_staged, &mut dropped_staged);
    }

    // Remove dropped staged cases from model.load_cases.
    if !dropped_staged.is_empty() {
        ctx.model
            .load_cases
            .retain(|c| !dropped_staged.contains(&c.id.0));
    }

    // Check non-staged cases that reference a staged case (kept or dropped).
    prune_dependents(ctx, kept_staged, dropped_staged);
}

fn is_all(name: &str) -> bool {
    name.eq_ignore_ascii_case("all")
}

/// The first section change of `case` that would give a frame another material: the text gives a section its
/// material, the model gives it to the frame, and a stage changes the section only.
fn changed_material(ctx: &Ctx, case: &LoadCase) -> Option<(&'static str, String, String)> {
    let materials: HashMap<&Id, &Id> = ctx
        .model
        .frames
        .iter()
        .map(|f| (&f.id, &f.material))
        .collect();
    for (si, stage) in case.stages().iter().enumerate() {
        for ch in &stage.change {
            let (Some(g), Some(new)) = (
                crate::core::stages::group_by_name(&ctx.model, &ch.group),
                ctx.section_material.get(&ch.section.0),
            ) else {
                continue;
            };
            for frame in &g.frames {
                if let Some(old) = materials.get(frame).filter(|m| m.0 != *new) {
                    return Some((
                        "case.staged.section-material",
                        format!("staged section change to a section of another material ({})", ch.section),
                        format!(
                            "stage {}: section {} is of material {new}, frame {frame} of {old}; a stage changes the section, not the material: case left out with its combinations",
                            stage.label(si),
                            ch.section
                        ),
                    ));
                }
            }
        }
    }
    None
}

/// Sets `"loads": "drop"` on every section change in `case` acting on parts that already carry
/// loads from an earlier stage (using the shared `stage_change_loaded` check), returning the
/// `(stage_name, group_name)` pairs that were marked.
fn mark_loaded_section_changes(m: &Model, case: &mut LoadCase) -> Vec<(String, String)> {
    let mut marked = Vec::new();
    for si in 0..case.stages().len() {
        let sname = case.stages()[si].label(si);
        for ci in 0..case.stages()[si].change.len() {
            let gid = case.stages()[si].change[ci].group.clone();
            if crate::core::stages::stage_change_loaded(m, case, si, &gid) {
                let stages = case.nonlinear.as_mut().and_then(|n| n.stages.as_mut());
                stages.expect("a staged case")[si].change[ci].loads = Some("drop".into());
                marked.push((sname.clone(), gid.0));
            }
        }
    }
    marked
}

fn build_staged_case(
    ctx: &mut Ctx,
    raw: &RawStaged,
) -> Result<LoadCase, (&'static str, String, String)> {
    let mut stages = Vec::with_capacity(raw.stages.len());
    for st in &raw.stages {
        let mut add = Vec::with_capacity(st.add.len());
        for a in &st.add {
            let group = if is_all(&a.group) {
                Id::from("All")
            } else {
                Id(a.group.clone())
            };
            add.push(StageAdd {
                group,
                age: a.age,
                other: Default::default(),
            });
        }
        let mut remove = Vec::with_capacity(st.remove.len());
        for g in &st.remove {
            let group = if is_all(g) {
                Id::from("All")
            } else {
                Id(g.clone())
            };
            remove.push(StageGroup {
                group,
                other: Default::default(),
            });
        }
        let mut change = Vec::with_capacity(st.change.len());
        for ch in &st.change {
            let group = if is_all(&ch.group) {
                Id::from("All")
            } else {
                Id(ch.group.clone())
            };
            change.push(StageChange {
                group,
                section: Id(ch.section.clone()),
                loads: None,
                other: Default::default(),
            });
        }

        // Collect objects added in this stage (for "Load Objects If Added" on a specific group).
        let (added_frames, added_areas, added_links) = stage_added_objects(&ctx.model, &add);

        let mut loads = Vec::with_capacity(st.loads.len());
        for l in &st.loads {
            let on = if is_all(&l.group) {
                if l.if_added {
                    LoadOn::Added
                } else {
                    LoadOn::All
                }
            } else if !l.if_added {
                LoadOn::Group(Id(l.group.clone()))
            } else {
                // "Load Objects If Added" on a named group g.
                match resolve_if_added_on_group(
                    ctx,
                    &raw.name,
                    &st.name,
                    &l.group,
                    &l.pattern,
                    &added_frames,
                    &added_areas,
                    &added_links,
                )? {
                    Some(on) => on,
                    None => continue,
                }
            };
            loads.push(StageLoad {
                pattern: Id(l.pattern.clone()),
                scale: l.scale,
                on,
                applied: None,
                other: Default::default(),
            });
        }

        stages.push(Stage {
            name: Some(st.name.clone()),
            days: st.days,
            add,
            remove,
            change,
            loads,
            parts: None,
            other: Default::default(),
        });
    }

    Ok(LoadCase {
        id: Id(raw.name.clone()),
        nonlinear: Some(NonlinearCase {
            geometry: raw.geometry,
            continue_from: raw.continue_from.clone(),
            stages: Some(stages),
            save_stages: raw.save_stages.clone(),
            stage_steps: raw.stage_steps,
            ..Default::default()
        }),
        ..Default::default()
    })
}

fn stage_added_objects(m: &Model, add: &[StageAdd]) -> (HashSet<Id>, HashSet<Id>, HashSet<Id>) {
    let mut frames = HashSet::new();
    let mut areas = HashSet::new();
    let mut links = HashSet::new();
    for a in add {
        if let Some(g) = crate::core::stages::group_by_name(m, &a.group) {
            frames.extend(g.frames.iter().cloned());
            areas.extend(g.areas.iter().cloned());
            links.extend(g.links.iter().cloned());
        }
    }
    (frames, areas, links)
}

#[allow(clippy::too_many_arguments)]
fn resolve_if_added_on_group(
    ctx: &mut Ctx,
    case_name: &str,
    stage_name: &str,
    group_name: &str,
    pattern_name: &str,
    added_frames: &HashSet<Id>,
    added_areas: &HashSet<Id>,
    added_links: &HashSet<Id>,
) -> Result<Option<LoadOn>, (&'static str, String, String)> {
    let gid = Id(group_name.to_string());
    let Some(g) = crate::core::stages::group_by_name(&ctx.model, &gid) else {
        // Let the solver report unknown group cleanly.
        return Ok(Some(LoadOn::Group(gid)));
    };
    let inter_frames: Vec<Id> = g
        .frames
        .iter()
        .filter(|id| added_frames.contains(*id))
        .cloned()
        .collect();
    let inter_areas: Vec<Id> = g
        .areas
        .iter()
        .filter(|id| added_areas.contains(*id))
        .cloned()
        .collect();
    let inter_links: Vec<Id> = g
        .links
        .iter()
        .filter(|id| added_links.contains(*id))
        .cloned()
        .collect();

    // Check whether joint loads on this pattern would behave differently.
    let pat_has_joint_loads = ctx
        .model
        .load_patterns
        .iter()
        .find(|p| p.id.0 == pattern_name)
        .is_some_and(|p| !p.node_loads.is_empty());

    let holds_all_added = {
        let gf: HashSet<&Id> = g.frames.iter().collect();
        let ga: HashSet<&Id> = g.areas.iter().collect();
        let gl: HashSet<&Id> = g.links.iter().collect();
        added_frames.iter().all(|id| gf.contains(id))
            && added_areas.iter().all(|id| ga.contains(id))
            && added_links.iter().all(|id| gl.contains(id))
    };

    if pat_has_joint_loads {
        let added_nodes = nodes_of_objects(&ctx.model, added_frames, added_areas, added_links);
        let g_nodes: HashSet<&Id> = g.nodes.iter().collect();
        let pat_nodes: Vec<&Id> = ctx
            .model
            .load_patterns
            .iter()
            .find(|p| p.id.0 == pattern_name)
            .map(|p| p.node_loads.iter().map(|l| &l.node).collect())
            .unwrap_or_default();
        if holds_all_added {
            // Using LoadOn::Added loads every added node; if any loaded added node is not in g.nodes,
            // LoadOn::Added would differ from the text's "If Added on group g".
            if pat_nodes
                .iter()
                .any(|n| added_nodes.contains(*n) && !g_nodes.contains(*n))
            {
                return Err((
                    "case.staged.if-added-joints",
                    format!("staged load \"If Added\" on group {group_name} with joint loads"),
                    format!(
                        "stage {stage_name}: joint loads in pattern {pattern_name} differ between group {group_name} and all added objects: case left out with its combinations"
                    ),
                ));
            }
        } else if pat_nodes.iter().any(|n| g_nodes.contains(*n)) {
            // An intersection group with joint loads would apply joint loads even if the joint was already there.
            return Err((
                "case.staged.if-added-joints",
                format!("staged load \"If Added\" on group {group_name} with joint loads"),
                format!(
                    "stage {stage_name}: joint loads in pattern {pattern_name} on group {group_name} cannot be represented by an intersection group: case left out with its combinations"
                ),
            ));
        }
    }

    if holds_all_added
        && (!added_frames.is_empty() || !added_areas.is_empty() || !added_links.is_empty())
    {
        return Ok(Some(LoadOn::Added));
    }
    if inter_frames.is_empty() && inter_areas.is_empty() && inter_links.is_empty() {
        ctx.report.drop(
            "case.staged.if-added-empty",
            "staged load \"If Added\" on a group with none of the stage's added objects",
            "load skipped",
            Some(&format!("{case_name} / {stage_name} / {group_name}")),
        );
        return Ok(None);
    }

    // Create an intersection group holding the objects both name.
    let base = format!("{case_name} {stage_name} {group_name}");
    let id = free_group_name(ctx, &base);
    ctx.model.groups.push(Group {
        id: id.clone(),
        color: None,
        nodes: Vec::new(),
        frames: inter_frames,
        links: inter_links,
        areas: inter_areas,
    });
    Ok(Some(LoadOn::Group(id)))
}

fn nodes_of_objects(
    m: &Model,
    frames: &HashSet<Id>,
    areas: &HashSet<Id>,
    links: &HashSet<Id>,
) -> HashSet<Id> {
    let mut nodes = HashSet::new();
    for f in &m.frames {
        if frames.contains(&f.id) {
            nodes.extend(f.nodes.iter().cloned());
        }
    }
    for a in &m.areas {
        if areas.contains(&a.id) {
            nodes.extend(a.nodes.iter().cloned());
        }
    }
    for l in &m.links {
        if links.contains(&l.id) {
            nodes.extend(l.nodes.iter().cloned());
        }
    }
    nodes
}

pub(super) fn free_group_name(ctx: &Ctx, base: &str) -> Id {
    let taken = |name: &str| {
        ctx.model
            .groups
            .iter()
            .any(|g| g.id.0.eq_ignore_ascii_case(name))
    };
    if !taken(base) {
        return Id(base.to_string());
    }
    let name = (2usize..)
        .map(|n| format!("{base} {n}"))
        .find(|n| !taken(n))
        .unwrap();
    Id(name)
}

/// In the text a stage's All is every object, also when the text lists a group of that name; in the model the
/// listed one would win. So a listed "All" that does not hold every object gets another name.
fn listed_all(ctx: &mut Ctx) {
    let Some(k) = ctx.model.groups.iter().position(|g| g.id.0 == "All") else {
        return;
    };
    if is_all_objects_group(&ctx.model, &ctx.model.groups[k]) {
        return;
    }
    let name = name_for_listed_all(&ctx.model);
    if ctx.geo.groups_lost_member.remove("All") {
        ctx.geo.groups_lost_member.insert(name.0.clone());
    }
    ctx.report.note(format!(
        "the listed group All is named \"{name}\" here: in the stages of the text, All is the group of every object"
    ));
    ctx.model.groups[k].id = name;
}

fn report_lost_group_members(ctx: &mut Ctx, case_name: &str, case: &LoadCase) {
    if ctx.geo.groups_lost_member.is_empty() {
        return;
    }
    let mut hit = HashSet::new();
    for st in case.stages() {
        for g in st
            .add
            .iter()
            .map(|x| &x.group)
            .chain(st.remove.iter().map(|x| &x.group))
            .chain(st.change.iter().map(|x| &x.group))
            .chain(st.loads.iter().filter_map(|x| match &x.on {
                LoadOn::Group(id) => Some(id),
                _ => None,
            }))
        {
            let name = match crate::core::stages::group_by_name(&ctx.model, g) {
                Some(gr) => gr.id.0.clone(),
                None => continue,
            };
            if ctx.geo.groups_lost_member.contains(&name) && hit.insert(name.clone()) {
                ctx.report.drop(
                    "group.member-left-out.staged",
                    "staged case naming a group that lost a member",
                    &format!(
                        "staged case {case_name} uses group {name}, which lost a member during import"
                    ),
                    Some(case_name),
                );
            }
        }
    }
}

use crate::core::on_cracked::probe_of;

/// What `Model::check_stages` or the mesh step says against the cases of `probe`.
fn refusal(mut probe: Model) -> Result<(), String> {
    probe.version = Some(probe.format_needed());
    probe.check_stages().map_err(|e| e.to_string())?;
    osab_mesh::mesh(&probe).map_err(|e| e.to_string())?;
    Ok(())
}

fn cloned(chain: Vec<&LoadCase>) -> Vec<LoadCase> {
    chain.into_iter().cloned().collect()
}

/// The static case a history that continues `from` starts from, through the histories before it.
fn static_end<'a>(before: &'a [HistoryCase], mut from: &'a Id) -> Option<&'a Id> {
    for _ in 0..before.len() {
        match before.iter().find(|h| h.id == *from) {
            Some(h) => from = h.continue_from.as_ref()?,
            None => break,
        }
    }
    Some(from)
}

/// Ask about one staged case, with the cases it goes on from.
fn check_single_staged(ctx: &Ctx, case: &LoadCase) -> Result<(), String> {
    let mut cases = Model::case_source(case)
        .map(|from| cloned(chain_of(&ctx.model, from)))
        .unwrap_or_default();
    cases.push(case.clone());
    refusal(probe_of(&ctx.model, cases))
}

/// Drop the cases after a staged case that the solver does not run (with its words), and those after a case
/// left out (`case.dependency.missing`), cascading to dependent spectrum cases.
fn prune_dependents(
    ctx: &mut Ctx,
    mut kept_staged: HashSet<String>,
    mut dropped_staged: HashSet<String>,
) {
    let mut dropped_static: HashSet<String> = HashSet::new();
    let mut dropped_modal: HashSet<String> = HashSet::new();
    // The modal case that a spectrum case or a history means when it names none.
    let first_modal = ctx.model.first_modal().map(|m| m.id.clone());
    let needs_periods =
        osab_solver::wind::needs_modes(&ctx.model) || osab_solver::seismic::needs_modes(&ctx.model);

    // Most often everything fits: one question for all cases. Otherwise each dependent case is asked about
    // with the cases it goes on from (those after `from`, put in by `add`).
    let all_fit = dropped_staged.is_empty() && {
        let mut all = ctx.model.clone();
        all.spectrum_cases.clear();
        all.load_combinations.clear();
        refusal(all).is_ok()
    };
    let check_dep = |model: &Model, from: &Id, add: &dyn Fn(&mut Model)| -> Result<(), String> {
        if all_fit {
            return Ok(());
        }
        let mut probe = probe_of(model, cloned(chain_of(model, from)));
        add(&mut probe);
        refusal(probe)
    };

    // 1. Static cases (linear or non-staged nonlinear) referencing a staged case, then those that start from
    // a case left out here, until none is left.
    loop {
        let before = dropped_static.len();
        let mut keep_static = Vec::with_capacity(ctx.model.load_cases.len());
        for c in &ctx.model.load_cases {
            let Some(dep_id) = Model::case_source(c) else {
                keep_static.push(true);
                continue;
            };
            if dropped_staged.contains(&dep_id.0) || dropped_static.contains(&dep_id.0) {
                let (rule, effect) = DEPENDENCY_MISSING;
                ctx.report.drop(
                    rule,
                    "cases starting from a case left out",
                    effect,
                    Some(&c.id.0),
                );
                if kept_staged.remove(&c.id.0) {
                    dropped_staged.insert(c.id.0.clone());
                }
                dropped_static.insert(c.id.0.clone());
                keep_static.push(false);
            } else if kept_staged.contains(&c.id.0) {
                keep_static.push(true);
            } else if ctx.model.chain_has_staged(dep_id) {
                let c_clone = c.clone();
                match check_dep(&ctx.model, dep_id, &|p| p.load_cases.push(c_clone.clone())) {
                    Ok(()) => keep_static.push(true),
                    Err(msg) => {
                        ctx.report.drop(
                            "case.staged.solver",
                            "cases starting from a staged construction case",
                            &msg,
                            Some(&c.id.0),
                        );
                        dropped_static.insert(c.id.0.clone());
                        keep_static.push(false);
                    }
                }
            } else {
                keep_static.push(true);
            }
        }
        let mut it = keep_static.into_iter();
        ctx.model.load_cases.retain(|_| it.next().unwrap());
        if dropped_static.len() == before {
            break;
        }
    }

    // 2. Modal cases referencing a staged case (or a static case dropped above).
    let mut modals = ctx.model.modal_cases().to_vec();
    let mut kept_modals = Vec::with_capacity(modals.len());
    for m in modals.drain(..) {
        let Some(dep_id) = &m.stiffness_from else {
            kept_modals.push(m);
            continue;
        };
        if dropped_staged.contains(&dep_id.0) || dropped_static.contains(&dep_id.0) {
            let (rule, effect) = DEPENDENCY_MISSING;
            ctx.report.drop(
                rule,
                "modal cases starting from a case left out",
                effect,
                Some(&m.id.0),
            );
            dropped_modal.insert(m.id.0.clone());
        } else if ctx.model.chain_has_staged(dep_id) {
            let m_clone = m.clone();
            let checked = if needs_periods && first_modal.as_ref() == Some(&m.id) {
                Err("the first modal case gives the periods the automatic loads need: at the end of a staged case that is not analysed yet".to_string())
            } else {
                check_dep(&ctx.model, dep_id, &|p| p.modal_cases.push(m_clone.clone()))
            };
            match checked {
                Ok(()) => kept_modals.push(m),
                Err(msg) => {
                    ctx.report.drop(
                        "case.staged.solver",
                        "modal cases starting from a staged construction case",
                        &msg,
                        Some(&m.id.0),
                    );
                    dropped_modal.insert(m.id.0.clone());
                }
            }
        } else {
            kept_modals.push(m);
        }
    }
    if !dropped_modal.is_empty() {
        ctx.model.modal = None;
        ctx.model.modal_cases = kept_modals;
        ctx.model.tidy_case_set();
        // Drop any spectrum case whose modal case was dropped.
        let remaining_modals: HashSet<String> = ctx
            .model
            .modal_cases()
            .iter()
            .map(|m| m.id.0.clone())
            .collect();
        ctx.model.spectrum_cases.retain(|s| {
            let ok = s
                .modal
                .as_ref()
                .or(first_modal.as_ref())
                .is_some_and(|id| remaining_modals.contains(&id.0));
            if !ok {
                ctx.report.drop(
                    "case.spectrum.modal",
                    "response spectrum cases on a modal case left out",
                    "left out",
                    Some(&s.id.0),
                );
            }
            ok
        });
    }

    // The modes at the end of a staged case stay, but the solver has no spectrum and no modal history on them.
    let on_end: HashSet<Id> = ctx
        .model
        .modal_cases()
        .iter()
        .filter(|m| {
            m.stiffness_from
                .as_ref()
                .is_some_and(|id| ctx.model.chain_has_staged(id))
        })
        .map(|m| m.id.clone())
        .collect();
    let not_on_end =
        "on a modal case at the end of a staged case they are not analysed yet: left out";
    if !on_end.is_empty() {
        let spectra = std::mem::take(&mut ctx.model.spectrum_cases);
        for s in spectra {
            if ctx
                .model
                .modal_of(&s)
                .is_some_and(|m| on_end.contains(&m.id))
            {
                ctx.report.drop(
                    "case.staged.solver",
                    "response spectrum cases on the modes of a staged construction case",
                    not_on_end,
                    Some(&s.id.0),
                );
            } else {
                ctx.model.spectrum_cases.push(s);
            }
        }
    }

    // 3. Buckling cases referencing a staged case.
    let mut kept_buckling = Vec::with_capacity(ctx.model.buckling_cases.len());
    for b in std::mem::take(&mut ctx.model.buckling_cases) {
        let Some(dep_id) = &b.stiffness_from else {
            kept_buckling.push(b);
            continue;
        };
        if dropped_staged.contains(&dep_id.0) || dropped_static.contains(&dep_id.0) {
            let (rule, effect) = DEPENDENCY_MISSING;
            ctx.report.drop(
                rule,
                "buckling cases starting from a case left out",
                effect,
                Some(&b.id.0),
            );
        } else if ctx.model.chain_has_staged(dep_id) {
            let b_clone = b.clone();
            match check_dep(&ctx.model, dep_id, &|p| {
                p.buckling_cases.push(b_clone.clone())
            }) {
                Ok(()) => kept_buckling.push(b),
                Err(msg) => {
                    ctx.report.drop(
                        "case.staged.solver",
                        "buckling cases starting from a staged construction case",
                        &msg,
                        Some(&b.id.0),
                    );
                }
            }
        } else {
            kept_buckling.push(b);
        }
    }
    ctx.model.buckling_cases = kept_buckling;

    // 4. History cases referencing a staged case, a history left out here (a history is listed after the one it
    // continues), or a modal case left out here.
    let mut dropped_hist: HashSet<String> = HashSet::new();
    let mut kept_hist = Vec::with_capacity(ctx.model.history_cases.len());
    for h in std::mem::take(&mut ctx.model.history_cases) {
        if h.uses_modal()
            && h.modal
                .as_ref()
                .or(first_modal.as_ref())
                .is_some_and(|id| dropped_modal.contains(&id.0))
        {
            ctx.report.drop(
                "case.history.modal",
                "history case using a modal case left out",
                "left out",
                Some(&h.id.0),
            );
            dropped_hist.insert(h.id.0.clone());
            continue;
        }
        let its_modal = h.modal.as_ref().or(first_modal.as_ref());
        if h.kind == HistoryType::Modal && its_modal.is_some_and(|id| on_end.contains(id)) {
            ctx.report.drop(
                "case.staged.solver",
                "modal history cases on the modes of a staged construction case",
                not_on_end,
                Some(&h.id.0),
            );
            dropped_hist.insert(h.id.0.clone());
            continue;
        }
        let Some(dep_id) = &h.continue_from else {
            kept_hist.push(h);
            continue;
        };
        if dropped_staged.contains(&dep_id.0)
            || dropped_static.contains(&dep_id.0)
            || dropped_hist.contains(&dep_id.0)
        {
            dropped_hist.insert(h.id.0.clone());
            let (rule, effect) = DEPENDENCY_MISSING;
            ctx.report.drop(
                rule,
                "history cases continuing a case left out",
                effect,
                Some(&h.id.0),
            );
        } else if let Some(end) = static_end(&kept_hist, dep_id)
            .filter(|end| ctx.model.chain_has_staged(end))
            .cloned()
        {
            // With its modal case and the histories before it.
            let with = |p: &mut Model| {
                p.modal = ctx.model.modal.clone();
                p.modal_cases = ctx.model.modal_cases.clone();
                p.history_cases = kept_hist.clone();
                p.history_cases.push(h.clone());
            };
            match check_dep(&ctx.model, &end, &with) {
                Ok(()) => kept_hist.push(h),
                Err(msg) => {
                    ctx.report.drop(
                        "case.staged.solver",
                        "history cases continuing a staged construction case",
                        &msg,
                        Some(&h.id.0),
                    );
                    dropped_hist.insert(h.id.0.clone());
                }
            }
        } else {
            kept_hist.push(h);
        }
    }
    ctx.model.history_cases = kept_hist;
}

/// Convert `$ AUTO CONSTRUCTION SEQUENCE CASE` into an ordinary staged case, validate it through
/// `Model::check_stages` + `osab_mesh::mesh`, and emit the mandatory sequence warning.
fn finish_auto_construction(
    ctx: &mut Ctx,
    auto: RawAutoConstruction,
    kept_staged: &mut HashSet<String>,
    dropped_staged: &mut HashSet<String>,
) {
    let name_opt = auto.name.clone();
    let drop_it =
        |ctx: &mut Ctx, dropped: &mut HashSet<String>, rule: &str, what: &str, effect: &str| {
            ctx.report.drop(rule, what, effect, name_opt.as_deref());
            if let Some(n) = &name_opt {
                dropped.insert(n.clone());
            }
        };

    if let Some((rule, what, effect)) = auto.drop_reason {
        drop_it(ctx, dropped_staged, rule, &what, &effect);
        return;
    }
    if !ctx.tower_stories.is_empty() {
        drop_it(
            ctx,
            dropped_staged,
            "case.auto-construction.towers",
            "automatic construction sequence in a multi-tower text",
            "automatic construction sequence is not converted for multi-tower texts: case left out with its combinations",
        );
        return;
    }
    let Some(name) = auto.name.filter(|n| !n.trim().is_empty()) else {
        drop_it(
            ctx,
            dropped_staged,
            "case.auto-construction.name",
            "automatic construction sequence without NAME",
            "case left out with its combinations",
        );
        return;
    };
    let Some(k) = auto.num_stories.filter(|&k| k >= 1) else {
        drop_it(
            ctx,
            dropped_staged,
            "case.auto-construction.stories",
            "automatic construction sequence without NUMBERSTORIES",
            "case left out with its combinations",
        );
        return;
    };
    let present_patterns: HashSet<&str> = ctx
        .model
        .load_patterns
        .iter()
        .map(|p| p.id.0.as_str())
        .collect();
    for (pat, _) in &auto.loads {
        if !present_patterns.contains(pat.as_str()) {
            drop_it(
                ctx,
                dropped_staged,
                "case.auto-construction.pattern",
                "automatic construction sequence naming a pattern left out",
                &format!("load pattern {pat} was left out: case left out with its combinations"),
            );
            return;
        }
    }
    if ctx.model.stories.is_empty() {
        drop_it(
            ctx,
            dropped_staged,
            "case.auto-construction.stories",
            "automatic construction sequence in a model without stories",
            "case left out with its combinations",
        );
        return;
    }

    // Story index per frame, area and joint from the report name table (already pruned of removed objects).
    let mut frame_story: HashMap<Id, usize> = HashMap::new();
    let mut area_story: HashMap<Id, usize> = HashMap::new();
    let mut joint_story: HashMap<Id, usize> = HashMap::new();
    for entry in &ctx.report.names {
        let Some(story) = &entry.story else {
            continue;
        };
        let Some(&si) = ctx.story_index.get(story) else {
            continue;
        };
        match entry.kind.as_str() {
            "frame" => {
                frame_story.insert(Id(entry.id.clone()), si);
            }
            "area" => {
                area_story.insert(Id(entry.id.clone()), si);
            }
            "joint" => {
                joint_story.insert(Id(entry.id.clone()), si);
            }
            _ => {}
        }
    }

    let mut link_story: HashMap<Id, usize> = HashMap::new();
    for link in &ctx.model.links {
        let si0 = joint_story.get(&link.nodes[0]).copied().unwrap_or(0);
        let si1 = joint_story.get(&link.nodes[1]).copied().unwrap_or(0);
        link_story.insert(link.id.clone(), si0.max(si1));
    }

    // Resolve excluded group (if any): its frames, areas, and links leave their story stages and join the last stage.
    let (excl_frames, excl_areas, excl_links) = if let Some(ref gname) = auto.excluded {
        let Some(g) = ctx.model.groups.iter().find(|g| g.id.0 == *gname) else {
            drop_it(
                ctx,
                dropped_staged,
                "case.auto-construction.excluded",
                &format!("automatic construction sequence excluded group {gname}"),
                "excluded group not found in model: case left out with its combinations",
            );
            return;
        };
        (
            g.frames.iter().cloned().collect::<HashSet<Id>>(),
            g.areas.iter().cloned().collect::<HashSet<Id>>(),
            g.links.iter().cloned().collect::<HashSet<Id>>(),
        )
    } else {
        (HashSet::new(), HashSet::new(), HashSet::new())
    };

    // Build chunks of k stories from the lowest non-base story up (base objects go into the first stage).
    let story_indices: Vec<usize> = if ctx.model.stories.len() > 1 {
        (1..ctx.model.stories.len()).collect()
    } else {
        vec![0]
    };
    let chunks: Vec<&[usize]> = story_indices.chunks(k).collect();
    let last_ci = chunks.len().saturating_sub(1);
    let mut added_group_ids: Vec<Id> = Vec::new();
    let mut stages: Vec<Stage> = Vec::with_capacity(chunks.len());

    for (ci, chunk) in chunks.iter().enumerate() {
        let mut story_set: HashSet<usize> = chunk.iter().copied().collect();
        if ci == 0 {
            story_set.insert(0);
        }
        let is_last = ci == last_ci;
        let frames: Vec<Id> = ctx
            .model
            .frames
            .iter()
            .filter(|f| {
                let in_excl = excl_frames.contains(&f.id);
                if is_last {
                    in_excl
                        || frame_story
                            .get(&f.id)
                            .is_some_and(|si| story_set.contains(si))
                } else {
                    !in_excl
                        && frame_story
                            .get(&f.id)
                            .is_some_and(|si| story_set.contains(si))
                }
            })
            .map(|f| f.id.clone())
            .collect();
        let areas: Vec<Id> = ctx
            .model
            .areas
            .iter()
            .filter(|a| {
                let in_excl = excl_areas.contains(&a.id);
                if is_last {
                    in_excl
                        || area_story
                            .get(&a.id)
                            .is_some_and(|si| story_set.contains(si))
                } else {
                    !in_excl
                        && area_story
                            .get(&a.id)
                            .is_some_and(|si| story_set.contains(si))
                }
            })
            .map(|a| a.id.clone())
            .collect();
        let links: Vec<Id> = ctx
            .model
            .links
            .iter()
            .filter(|l| {
                let in_excl = excl_links.contains(&l.id);
                if is_last {
                    in_excl
                        || link_story
                            .get(&l.id)
                            .is_some_and(|si| story_set.contains(si))
                } else {
                    !in_excl
                        && link_story
                            .get(&l.id)
                            .is_some_and(|si| story_set.contains(si))
                }
            })
            .map(|l| l.id.clone())
            .collect();

        if frames.is_empty() && areas.is_empty() && links.is_empty() {
            stages.push(Stage {
                name: Some(format!("Stage {}", ci + 1)),
                days: 0.0,
                add: Vec::new(),
                remove: Vec::new(),
                change: Vec::new(),
                loads: Vec::new(),
                parts: None,
                other: Default::default(),
            });
            continue;
        }

        let first_name = &ctx.model.stories[*chunk.first().unwrap()].id.0;
        let last_name = &ctx.model.stories[*chunk.last().unwrap()].id.0;
        let base_gname = format!("{name} {}: {first_name} to {last_name}", ci + 1);
        let mut gname = base_gname.clone();
        let mut suffix = 2usize;
        while ctx.model.groups.iter().any(|g| g.id.0 == gname) {
            gname = format!("{base_gname} ({suffix})");
            suffix += 1;
        }

        let gid = Id(gname);
        ctx.model.groups.push(Group {
            id: gid.clone(),
            color: None,
            nodes: Vec::new(),
            frames,
            links,
            areas,
        });
        added_group_ids.push(gid.clone());

        let loads: Vec<StageLoad> = auto
            .loads
            .iter()
            .map(|(p, f)| StageLoad {
                pattern: Id(p.clone()),
                scale: *f,
                on: LoadOn::Added,
                applied: None,
                other: Default::default(),
            })
            .collect();
        stages.push(Stage {
            name: Some(format!("Stage {}", ci + 1)),
            days: 0.0,
            add: vec![StageAdd {
                group: gid,
                age: 0.0,
                other: Default::default(),
            }],
            remove: Vec::new(),
            change: Vec::new(),
            loads,
            parts: None,
            other: Default::default(),
        });
    }

    let num_stages = stages.len();
    let built = LoadCase {
        id: Id(name.clone()),
        nonlinear: Some(NonlinearCase {
            stages: Some(stages),
            save_stages: None,
            stage_steps: None,
            geometry: auto.geometry,
            ..Default::default()
        }),
        ..Default::default()
    };

    match check_single_staged(ctx, &built) {
        Ok(()) => {
            ctx.model.load_cases.push(built);
            kept_staged.insert(name.clone());
            ctx.report.note(format!(
                "the construction sequence {name} was built from its stories: {num_stages} stages of {k} stories, each story's loads when it is added"
            ));
        }
        Err(msg) => {
            // Remove the groups created for this refused case.
            let added_set: HashSet<&Id> = added_group_ids.iter().collect();
            ctx.model.groups.retain(|g| !added_set.contains(&g.id));
            ctx.report.drop(
                "case.staged.solver",
                "staged construction cases not supported by the solver yet",
                &msg,
                Some(&name),
            );
            dropped_staged.insert(name);
        }
    }
}

/// Report time-dependent material keys, notional sizes, creep rebar ratios, concrete column bars,
/// and time-dependent step counts: as warnings + `not_converted` when a staged case has
/// `TIMEDEPMATPROP "Yes"`, or as `ignored` rows otherwise.
pub(super) fn finish_time_effects(ctx: &mut Ctx) {
    let td = std::mem::take(&mut ctx.time_dep);
    let has_timed_case = !td.time_dep_cases.is_empty();
    let any_active_mat = td
        .mats
        .values()
        .any(|r| r.aging == Some(true) || r.creep == Some(true) || r.shrinkage == Some(true));
    if !has_timed_case {
        // Nothing in the file uses these. An active material keeps its time properties all the same.
        let materials = if any_active_mat { 0 } else { td.mat_keys.len() };
        for (rule, n) in [
            ("material.time-dependent", materials),
            ("frame-section.notional", td.frame_notional.len()),
            ("shell-prop.notional", td.shell_notional.len()),
            ("area-assign.rebar-ratio", td.area_rebar_ratio.len()),
            ("case.staged.time-steps", td.max_steps_time_dep.len()),
        ] {
            if n > 0 {
                ctx.report.ignore(rule, NO_TIMED_CASE, n);
            }
        }
    }

    // Collect materials actually used by frames or areas in the model.
    let mut used_materials: HashSet<String> = HashSet::new();
    for f in &ctx.model.frames {
        used_materials.insert(f.material.0.clone());
    }
    let area_secs: HashSet<Id> = ctx.model.areas.iter().map(|a| a.section.clone()).collect();
    for a in &ctx.model.area_sections {
        if area_secs.contains(&a.id) {
            used_materials.insert(a.material.0.clone());
            if let Some(d) = &a.deck {
                used_materials.insert(d.steel.0.clone());
            }
        }
    }

    // A material that is not taken over matters only where a case has time effects.
    let left_out = |ctx: &mut Ctx, what: &str, reason: &str, name: &str| {
        if has_timed_case {
            let rule = "material.time-dependent";
            ctx.report.drop(rule, what, reason, Some(name));
        } else {
            ctx.report.ignore("material.time-dependent", reason, 1);
        }
    };

    // Convert time-dependent concrete materials.
    let mut mat_names: Vec<String> = td.mats.keys().cloned().collect();
    mat_names.sort();
    for name in mat_names {
        let Some(raw) = td.mats.get(&name) else {
            continue;
        };
        let active =
            raw.aging == Some(true) || raw.creep == Some(true) || raw.shrinkage == Some(true);
        if !active {
            continue;
        }
        let in_use = has_timed_case && used_materials.contains(&name);
        let code = match raw.code.as_deref() {
            Some("CEBFIP90") => Some("ceb-fip-90"),
            Some("CEBFIP2010") => Some("ceb-fip-2010"),
            other => {
                let code_name = other.unwrap_or("(none)");
                let reason = format!(
                    "time-dependent concrete code {code_name}: OSAB supports CEBFIP90 and CEBFIP2010"
                );
                if in_use {
                    ctx.report.warn(
                        "material.time-dependent",
                        &format!("material {name}"),
                        &reason,
                        1,
                    );
                }
                left_out(ctx, "time-dependent concrete code", &reason, &name);
                None
            }
        };
        let Some(code) = code else {
            continue;
        };
        let bad_factor = [raw.modulus_factor, raw.creep_factor, raw.shrinkage_factor]
            .into_iter()
            .flatten()
            .any(|f| (f - 1.0).abs() > 1e-12);
        if bad_factor {
            let reason = "a factor on creep, shrinkage or the modulus: OSAB has none";
            if in_use {
                ctx.report.warn(
                    "material.time-dependent",
                    &format!("material {name}"),
                    reason,
                    1,
                );
            }
            left_out(ctx, "time-dependent concrete factor", reason, &name);
            continue;
        }
        if let Some(&idx) = ctx.materials.get(&name) {
            ctx.model.materials[idx].time = Some(ConcreteTime {
                code: Some(code.to_string()),
                aging: raw.aging,
                creep: raw.creep,
                shrinkage: raw.shrinkage,
                humidity: raw.humidity.map(|h| h / 100.0),
                shrinkage_start: raw.shrinkage_start,
                cement_s: None,
                shrinkage_coefficient: None,
                other: serde_json::Map::new(),
            });
        }
    }

    let mut any_timed_kept = false;
    let active_in_use: Vec<String> = td
        .mat_active
        .iter()
        .filter(|m| used_materials.contains(m.as_str()))
        .cloned()
        .collect();
    let any_converted_in_use = ctx.model.materials.iter().any(|m| {
        used_materials.contains(m.id.0.as_str()) && m.time.as_ref().is_some_and(|t| t.active())
    });

    // NOTIONALUSERVALUE on frame sections -> section.notional_size (set before solver check
    // so general sections with an explicit notional size pass).
    if has_timed_case {
        for (sec_name, val) in &td.frame_notional {
            if !(*val > 0.0 && val.is_finite()) {
                continue;
            }
            if let Some(sec) = ctx.model.sections.iter_mut().find(|s| s.id.0 == *sec_name) {
                sec.notional_size = Some(*val);
            }
        }
    }

    // A case whose materials all lost their `time` keeps no time effects.
    let no_material_left = !active_in_use.is_empty() && !any_converted_in_use;
    let mut timed: Vec<Id> = Vec::new();
    for case_name in &td.time_dep_cases {
        let Some(case) = (ctx.model.load_cases.iter()).find(|c| c.id.0 == *case_name) else {
            continue;
        };
        if no_material_left {
            let mats = active_in_use.join(", ");
            ctx.report.warn(
                "case.staged.time-effects",
                &format!("staged case {case_name} (materials {mats})"),
                "the time properties of these materials are not taken over (see their rows): the case runs with the materials' stiffness as entered; days and ages are kept",
                1,
            );
        } else {
            timed.push(case.id.clone());
        }
    }
    // Staged cases that go on from each other have time effects together or not at all: the ages and the
    // creep pass from one to the next. So each construction is put to the solver whole.
    let mut constructions: Vec<(Id, Vec<Id>)> = Vec::new();
    for id in timed {
        let first = chain_of(&ctx.model, &id)[0].id.clone();
        match constructions.iter_mut().find(|(f, _)| *f == first) {
            Some((_, cases)) => cases.push(id),
            None => constructions.push((first, vec![id])),
        }
    }
    for (_, cases) in constructions {
        let before = ctx.model.load_cases.clone();
        let mut notes = Vec::new();
        for c in &mut ctx.model.load_cases {
            if !cases.contains(&c.id) {
                continue;
            }
            let (steps, note) =
                time_steps(&c.id.0, td.case_time_steps.get(&c.id.0).copied().flatten());
            notes.extend(note);
            if let Some(nl) = c.nonlinear.as_mut() {
                nl.time_effects = Some(serde_json::Value::Bool(true));
                nl.time_steps = Some(steps);
                // The P-Delta of a case before is not made again while the concrete ages.
                if nl.geometry.is_none() && keeps_p_delta(&before, &nl.continue_from) {
                    nl.geometry = Geometry::PDelta;
                    notes.push(format!(
                        "staged case {}: with P-Delta from its own axial forces, as the case before it",
                        c.id
                    ));
                }
            }
        }
        match check_timed(&ctx.model, &cases) {
            Ok(()) => {
                for note in notes {
                    ctx.report.note(note);
                }
                any_timed_kept = true;
            }
            Err(reason) => {
                ctx.model.load_cases = before;
                for id in &cases {
                    ctx.report.warn(
                        "case.staged.time-effects",
                        &format!("staged case {id}"),
                        &format!(
                            "{reason}: the case comes in without time effects; days and ages are kept"
                        ),
                        1,
                    );
                }
            }
        }
    }

    if any_timed_kept {
        // Column longitudinal bars from CONCRETESECTION -> section.reinforcement.
        const E_29000_KSI_KPA: f64 = 199_947_978.795_957_62;
        let mat_e: HashMap<String, f64> = ctx
            .model
            .materials
            .iter()
            .filter(|m| m.e > 0.0)
            .map(|m| (m.id.0.clone(), m.e))
            .collect();
        for sec in &mut ctx.model.sections {
            let Some(bars) = ctx.concrete_sections.get(&sec.id.0) else {
                continue;
            };
            let n_bars = 2 * (bars.count[0] + bars.count[1]) - 4;
            let area = (n_bars as f64) * bars.bar_area;
            if !(area > 0.0 && area.is_finite()) {
                continue;
            }
            let e = mat_e
                .get(&bars.steel)
                .copied()
                .filter(|&val| ((val - E_29000_KSI_KPA).abs() / E_29000_KSI_KPA) > 1e-4);
            sec.reinforcement = Some(osab_solver::model::sections::Reinforcement {
                area: Some(area),
                e,
                other: serde_json::Map::new(),
            });
        }
    }

    if any_timed_kept || !td.line_rebar_ratio.is_empty() {
        // REBARRATIOUSER on frame lines -> section reinforcement (in-place when every frame
        // of that section is a non-beam with the same ratio; otherwise clone as "<sec> (bars <pct> %)"),
        // or a report row when typed on a beam.
        let resolved_areas: HashMap<String, f64> = osab_mesh::section::resolve(&ctx.model)
            .ok()
            .map(|m| m.sections.iter().map(|s| (s.id.0.clone(), s.A)).collect())
            .unwrap_or_default();
        let line_ratio_map: HashMap<&str, f64> = td
            .line_rebar_ratio
            .iter()
            .map(|(fid, r)| (fid.as_str(), if *r == 0.0 { 0.0 } else { *r }))
            .collect();
        let mut uniform_sec_ratio: HashMap<String, f64> = HashMap::new();
        for sec in &ctx.model.sections {
            let mut frames_of_sec = ctx
                .model
                .frames
                .iter()
                .filter(|f| f.section == sec.id)
                .peekable();
            if frames_of_sec.peek().is_none() {
                continue;
            }
            let mut common: Option<f64> = None;
            let mut ok = true;
            for f in frames_of_sec {
                if ctx.model.is_beam(f) {
                    ok = false;
                    break;
                }
                let Some(&r) = line_ratio_map.get(f.id.0.as_str()) else {
                    ok = false;
                    break;
                };
                if !r.is_finite() || r < 0.0 {
                    ok = false;
                    break;
                }
                match common {
                    None => common = Some(r),
                    Some(prev) if prev.to_bits() == r.to_bits() => {}
                    _ => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok {
                if let Some(r) = common {
                    uniform_sec_ratio.insert(sec.id.0.clone(), r);
                }
            }
        }
        let mut used_sec_names: HashSet<String> =
            ctx.model.sections.iter().map(|s| s.id.0.clone()).collect();
        let mut ratio_clones: HashMap<(String, u64), String> = HashMap::new();
        let mut unused_ratios = 0;
        for (fid, ratio) in &td.line_rebar_ratio {
            let Some(fi) = ctx.model.frames.iter().position(|f| f.id.0 == *fid) else {
                continue;
            };
            if ctx.model.is_beam(&ctx.model.frames[fi]) {
                if any_timed_kept {
                    ctx.report.drop(
                        "line-assign.rebar-ratio",
                        "frame creep reinforcement ratio (REBARRATIOUSER)",
                        "a ratio typed on a beam: not used",
                        Some(fid),
                    );
                }
                continue;
            }
            let r = if *ratio == 0.0 { 0.0 } else { *ratio };
            if !r.is_finite() || r < 0.0 {
                continue;
            }
            let orig_id = ctx.model.frames[fi].section.0.clone();
            if uniform_sec_ratio.contains_key(&orig_id) {
                if let Some(sec) = ctx.model.sections.iter_mut().find(|s| s.id.0 == orig_id) {
                    let gross_a = resolved_areas
                        .get(&orig_id)
                        .copied()
                        .filter(|&a| a > 0.0)
                        .unwrap_or(sec.A);
                    let existing_e = sec.reinforcement.as_ref().and_then(|rf| rf.e);
                    sec.reinforcement = Some(osab_solver::model::sections::Reinforcement {
                        area: Some(r * gross_a),
                        e: existing_e,
                        other: serde_json::Map::new(),
                    });
                }
                continue;
            }
            if !any_timed_kept {
                // Nothing uses the ratio: no copy of the section for it.
                unused_ratios += 1;
                continue;
            }
            let key = (orig_id.clone(), r.to_bits());
            let target_id = if let Some(existing) = ratio_clones.get(&key) {
                existing.clone()
            } else {
                let Some(orig_sec) = ctx
                    .model
                    .sections
                    .iter()
                    .find(|s| s.id.0 == orig_id)
                    .cloned()
                else {
                    continue;
                };
                let gross_a = resolved_areas
                    .get(&orig_id)
                    .copied()
                    .filter(|&a| a > 0.0)
                    .unwrap_or(orig_sec.A);
                let pct = (r * 100.0 * 1e6).round() / 1e6;
                let base = format!("{orig_id} (bars {pct} %)");
                let mut name = base.clone();
                let mut suffix = 2usize;
                while used_sec_names.contains(&name) {
                    name = format!("{base} ({suffix})");
                    suffix += 1;
                }
                used_sec_names.insert(name.clone());
                let mut cloned = orig_sec;
                cloned.id = Id(name.clone());
                let existing_e = cloned.reinforcement.as_ref().and_then(|rf| rf.e);
                cloned.reinforcement = Some(osab_solver::model::sections::Reinforcement {
                    area: Some(r * gross_a),
                    e: existing_e,
                    other: serde_json::Map::new(),
                });
                ctx.model.sections.push(cloned);
                ratio_clones.insert(key, name.clone());
                name
            };
            ctx.model.frames[fi].section = Id(target_id);
        }
        if unused_ratios > 0 {
            ctx.report
                .ignore("line-assign.rebar-ratio", NO_TIMED_CASE, unused_ratios);
        }
    }

    if !any_timed_kept && has_timed_case {
        for (sec_name, _) in &td.frame_notional {
            if let Some(sec) = ctx.model.sections.iter_mut().find(|s| s.id.0 == *sec_name) {
                sec.notional_size = None;
            }
        }
    }

    if any_timed_kept {
        // REBARRATIOUSER on areas -> creep_reinforcement.vertical; horizontal left out (0.0025 in both).
        let mut area_ratio_set = false;
        for (aid, ratio) in &td.area_rebar_ratio {
            let r = if *ratio == 0.0 { 0.0 } else { *ratio };
            if !r.is_finite() || r < 0.0 {
                continue;
            }
            let Some(area) = ctx.model.areas.iter_mut().find(|a| a.id.0 == *aid) else {
                continue;
            };
            area.creep_reinforcement = Some(osab_solver::model::areas::CreepReinforcement {
                vertical: Some(r),
                horizontal: None,
                e: None,
                other: serde_json::Map::new(),
            });
            area_ratio_set = true;
        }
        if area_ratio_set {
            ctx.report.warn(
                "area-assign.rebar-ratio",
                "wall creep reinforcement ratio (REBARRATIOUSER)",
                "read as the vertical ratio; the horizontal one stays 0.0025",
                1,
            );
        }

        ctx.report.warn(
            "case.staged.frame-creep",
            "creep of beams",
            "creep of beams: by OSAB's rule, from the whole deformation. The other choice is Creep of frames: From the end forces",
            1,
        );
        ctx.report.warn(
            "case.staged.time-grid",
            "time steps",
            "time steps: they grow inside a hold, by OSAB's rule. The other choice is equal lengths of the time steps",
            1,
        );
    }

    for s in td.shell_notional.iter().filter(|_| has_timed_case) {
        ctx.report.drop(
            "shell-prop.notional",
            "area section notional size (NOTIONALUSERVALUE)",
            "OSAB takes the thickness",
            Some(s),
        );
    }
}

/// The time steps of a case from its MAXSTEPSTIMEDEPENDENT, with a note where the solver takes another number.
fn time_steps(case: &str, given: Option<f64>) -> (usize, Option<String>) {
    match given {
        None => (
            1,
            Some(format!(
                "staged case {case}: no MAXSTEPSTIMEDEPENDENT in the file; set time_steps to 1"
            )),
        ),
        Some(v) if !v.is_finite() || v < 1.0 => (
            1,
            Some(format!(
                "staged case {case}: MAXSTEPSTIMEDEPENDENT {v} raised to 1"
            )),
        ),
        Some(v) if v.round() as usize == 2 => (
            3,
            Some(format!(
                "staged case {case}: MAXSTEPSTIMEDEPENDENT 2 raised to 3 (OSAB takes 1, or 3 and more)"
            )),
        ),
        Some(v) => (v.round() as usize, None),
    }
}

/// Whether a case that goes on from `from` keeps the P-Delta of a case before it.
fn keeps_p_delta(cases: &[LoadCase], from: &Option<Id>) -> bool {
    let mut at = from.as_ref();
    for _ in 0..cases.len() {
        let Some(c) = at.and_then(|id| cases.iter().find(|c| c.id == *id)) else {
            return false;
        };
        if (c.nonlinear.as_ref()).is_some_and(|n| !n.geometry.is_none()) {
            return true;
        }
        at = Model::case_source(c);
    }
    false
}

/// Ask the solver about the timed cases of one construction, with the cases before them and every load,
/// modal, buckling and history case that rests on one of them.
fn check_timed(model: &Model, timed: &[Id]) -> Result<(), String> {
    let mut wanted: HashSet<&Id> = HashSet::new();
    let mut on_timed: HashSet<&Id> = HashSet::new();
    for c in &model.load_cases {
        let chain = chain_of(model, &c.id);
        if chain.iter().any(|x| timed.contains(&x.id)) {
            on_timed.insert(&c.id);
            wanted.extend(chain.into_iter().map(|x| &x.id));
        }
    }
    let cases = (model.load_cases.iter())
        .filter(|c| wanted.contains(&c.id))
        .cloned()
        .collect();
    let rests = |from: Option<&Id>| from.is_some_and(|id| on_timed.contains(id));
    let mut probe = probe_of(model, cases);
    probe.modal_cases = (model.modal_cases().iter())
        .filter(|m| rests(m.stiffness_from.as_ref()))
        .cloned()
        .collect();
    probe.buckling_cases = (model.buckling_cases.iter())
        .filter(|b| rests(b.stiffness_from.as_ref()))
        .cloned()
        .collect();
    probe.history_cases = (model.history_cases.iter().enumerate())
        .filter(|(i, h)| {
            let from = h.continue_from.as_ref();
            rests(from.and_then(|from| static_end(&model.history_cases[..*i], from)))
        })
        .map(|(_, h)| h.clone())
        .collect();
    refusal(probe)
}
