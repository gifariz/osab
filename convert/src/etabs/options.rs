//! Grids, analysis options (P-Delta among them), the mass sources and the analysis model settings.

use osab_solver::model::{
    Dimension, FloorMesh, MassLoad, MassSource, MeshSetting, MeshSettings, PDelta, PDeltaMethod,
};
use osab_solver::Id;
use serde_json::{json, Value};

use super::import::Ctx;
use crate::rules::{Rec, Status};

pub(super) struct Grid {
    pub name: String,
    pub bubble: Option<f64>,
    pub x: Vec<Value>,
    pub y: Vec<Value>,
}

#[derive(Default)]
pub(super) struct Options {
    /// The first cartesian grid system (OSAB's main grid).
    pub grid: Option<Grid>,
    /// `ACTIVEDOF "UZ RX RY"`: a plane grid when every joint has the same height, else gravity only.
    pub vertical_only: bool,
    /// Every mass source of the file, in its order.
    pub sources: Vec<RawSource>,
    /// The P-Delta load (`PDELTA LOAD "pat" FACTOR f`).
    pub p_delta_loads: Vec<MassLoad>,
}

/// A mass source as the file gives it.
pub(super) struct RawSource {
    pub name: String,
    /// Its flags as OSAB's mass source (loads not yet in).
    pub source: MassSource,
    /// INCLUDELOADS "Yes".
    pub with_loads: bool,
    /// ISDEFAULT "Yes".
    pub marked: bool,
    /// Options OSAB lacks: (rule, what, effect), reported if this source is the default.
    pub drops: Vec<(&'static str, String, String)>,
    pub loads: Vec<MassLoad>,
}

/// `GRIDSYSTEM` and `GRID`.
pub(super) fn grid(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let system = rec.pos_text(0).unwrap_or("").to_string();
    if rec.rule.id == "grid-system" {
        let cartesian = rec.choose("TYPE", &mut ctx.report) == Some("CARTESIAN");
        let bubble = rec.take_number("BUBBLESIZE", &ctx.units, &mut ctx.report);
        let (units, report) = (&ctx.units, &mut ctx.report);
        // Every key taken (not stopping at the first non-zero one).
        let origin: Vec<f64> = ["UX", "UY", "RZ"]
            .iter()
            .filter_map(|k| rec.take_number(k, units, report))
            .collect();
        let moved = origin.iter().any(|v| *v != 0.0);
        if !cartesian {
            return;
        }
        if ctx.options.grid.is_none() {
            if moved {
                ctx.report.drop(
                    "grid-system.origin",
                    "a grid system moved or turned",
                    "the app's grid has no origin or rotation: its lines are kept as given, from the global axes",
                    Some(&system),
                );
            }
            ctx.options.grid = Some(Grid {
                name: system,
                bubble,
                x: Vec::new(),
                y: Vec::new(),
            });
        } else {
            ctx.report.drop(
                "grid-system.more",
                "grid systems after the first",
                &crate::rules::later("G10"),
                Some(&system),
            );
        }
        return;
    }
    if ctx.options.grid.as_ref().map(|g| g.name.as_str()) != Some(system.as_str()) {
        // A line of a system left out (reported with its system).
        rec.take_all();
        return;
    }
    let label = rec.take_text("LABEL").unwrap_or("").to_string();
    let dir = rec.choose("DIR", &mut ctx.report);
    let coord = rec
        .take_number("COORD", &ctx.units, &mut ctx.report)
        .unwrap_or(0.0);
    let visible = rec.take_yes("VISIBLE", &mut ctx.report) != Some(false);
    let bubble = rec.choose("BUBBLELOC", &mut ctx.report);
    let mut line = json!({ "label": label, "coord": coord });
    if !visible {
        line["visible"] = json!(false);
    }
    if let Some(b) = bubble {
        line["bubble"] = json!(b.to_ascii_lowercase());
    }
    let g = ctx.options.grid.as_mut().expect("the grid");
    match dir {
        Some("X") => g.x.push(line),
        Some("Y") => g.y.push(line),
        _ => {}
    }
}

/// `ACTIVEDOF`, `AUTOMESHOPTIONS`, `PDELTA`.
pub(super) fn analysis(ctx: &mut Ctx, rec: &mut Rec) {
    match rec.rule.id {
        "options.active-dof" => {
            rec.used(1);
            let v = rec.pos_text(0).unwrap_or("");
            let mut dofs: Vec<&str> = v.split_whitespace().collect();
            dofs.sort();
            match dofs.join(" ").as_str() {
                "RX RY RZ UX UY UZ" => {}
                "RY UX UZ" => ctx.model.dimension = Dimension::TwoD,
                "RX RY UZ" => ctx.options.vertical_only = true,
                _ => ctx.report.drop(
                    "options.active-dof.other",
                    &format!("ACTIVEDOF \"{v}\""),
                    "a set of active directions OSAB lacks: all six used",
                    None,
                ),
            }
        }
        "options.mesh" => {
            let floor = match rec.choose("MESHTYPE", &mut ctx.report) {
                Some("RECTANGULAR") => FloorMesh::Rectangular,
                _ => FloorMesh::General,
            };
            let floor_size = rec.take_number("FLOORMESHMAXSIZE", &ctx.units, &mut ctx.report);
            let wall_size = rec.take_number("WALLMESHMAXSIZE", &ctx.units, &mut ctx.report);
            rec.choose("LOCALIZEDFLOORMESHING", &mut ctx.report);
            rec.choose("FLOORMESHMERGEJOINTS", &mut ctx.report);
            ctx.model.mesh = Some(MeshSetting::Auto(MeshSettings {
                floor,
                floor_size,
                wall_size,
                refine: true,
            }));
        }
        _ => p_delta(ctx, rec),
    }
}

/// `PDELTA METHOD "m" [TOL t]` and `PDELTA LOAD "pat" FACTOR f` (one record per pattern). Iterative from
/// loads is OSAB's `loads` method; the tolerance is not used (OSAB iterates to 1e-4 of the loads).
fn p_delta(ctx: &mut Ctx, rec: &mut Rec) {
    if rec.has("METHOD") {
        // `NONITERATIVE`: from the mass (the program's "Non-iterative Based on Mass", measured 2026-11-20).
        let method = match rec.choose("METHOD", &mut ctx.report) {
            Some("ITERATIVE") => Some(PDeltaMethod::Loads),
            Some("NONITERATIVE") => Some(PDeltaMethod::Mass),
            _ => None,
        };
        if let Some(method) = method {
            ctx.model.p_delta = Some(PDelta {
                method,
                loads: Vec::new(),
            });
        }
    }
    // Each FACTOR belongs to the LOAD before it.
    rec.group_by(&["LOAD"]);
    while rec.has("LOAD") {
        let pattern = rec.take_text("LOAD").unwrap_or("").to_string();
        let scale = rec
            .take_number("FACTOR", &ctx.units, &mut ctx.report)
            .unwrap_or(1.0);
        if ctx.patterns.contains_key(&pattern) {
            ctx.options.p_delta_loads.push(MassLoad {
                pattern: Some(Id(pattern)),
                case: None,
                scale,
                loads: None,
            });
        } else {
            rec.unknown_value("LOAD", &pattern, &mut ctx.report);
        }
    }
    rec.end_groups();
}

/// `MASSSOURCE` and `MASSSOURCELOAD`: every mass source is kept until the section is read; the default
/// becomes the model's in [`finish`], the others matter only to the cases naming them.
pub(super) fn mass_source(ctx: &mut Ctx, rec: &mut Rec) {
    if rec.rule.id == "mass-source.load" {
        rec.used(3);
        let source = rec.pos_text(0).unwrap_or("");
        let pattern = rec.pos_text(1).unwrap_or("").to_string();
        let scale = rec.pos.get(2).and_then(|t| t.number()).unwrap_or(1.0);
        let Some(s) = ctx.options.sources.iter_mut().find(|s| s.name == source) else {
            rec.unknown_value("mass source", source, &mut ctx.report);
            return;
        };
        if ctx.patterns.contains_key(&pattern) {
            s.loads.push(MassLoad {
                pattern: Some(Id(pattern)),
                case: None,
                scale,
                loads: None,
            });
        } else {
            rec.unknown_value("pattern", &pattern, &mut ctx.report);
        }
        return;
    }
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    let report = &mut ctx.report;
    let elements = rec.take_yes("INCLUDEELEMENTS", report);
    let added = rec.take_yes("INCLUDEADDEDMASS", report);
    let with_loads = rec.take_yes("INCLUDELOADS", report);
    // Options OSAB lacks: reported only when this source turns out to be the default.
    let mut drops = Vec::new();
    for key in ["INCLUDEMOVE", "INCLUDELATERALMASS"] {
        let Some((v, rule)) = rec.option(key) else {
            continue;
        };
        match rule {
            Some(r) if r.status != Status::Map => drops.push((
                r.id,
                format!("{key} \"{v}\""),
                r.status.effect().unwrap_or_default(),
            )),
            Some(_) => {}
            None => rec.unknown_value(key, v, report),
        }
    }
    let vertical = rec.take_yes("INCLUDEVERTICALMASS", report);
    let lump = rec.take_yes("LUMPATSTORIES", report);
    let marked = rec.take_yes("ISDEFAULT", report);
    ctx.options.sources.push(RawSource {
        name,
        source: MassSource {
            elements: elements != Some(false),
            joint_masses: added != Some(false),
            loads: Vec::new(),
            lateral_only: vertical != Some(true),
            lump_at_stories: lump != Some(false),
        },
        with_loads: with_loads == Some(true),
        marked: marked == Some(true),
        drops,
        loads: Vec::new(),
    });
}

impl Options {
    /// The default mass source: the one marked ISDEFAULT "Yes" (the reference program writes the mark on
    /// that one only, and not always first); without a mark, the first.
    pub fn default_source(&self) -> Option<&str> {
        self.sources
            .iter()
            .find(|s| s.marked)
            .or(self.sources.first())
            .map(|s| s.name.as_str())
    }

    /// Whether a mass source of this name is in the file.
    pub fn has_source(&self, name: &str) -> bool {
        self.sources.iter().any(|s| s.name == name)
    }
}

/// The default mass source into the model, with its loads when it counts loads and the options OSAB lacks
/// reported; the others are listed as ignored (a case naming one is reported with the case).
fn mass_sources(ctx: &mut Ctx) {
    let default = ctx.options.default_source().map(str::to_string);
    for s in std::mem::take(&mut ctx.options.sources) {
        if Some(&s.name) != default.as_ref() {
            ctx.report.ignore(
                "mass-source.other",
                "a mass source that is not the default: no effect unless a case names it (reported with the case)",
                1,
            );
            ctx.options.sources.push(s);
            continue;
        }
        for (rule, what, effect) in &s.drops {
            ctx.report.drop(rule, what, effect, Some(&s.name));
        }
        let mut ms = s.source.clone();
        if s.with_loads {
            ms.loads = s.loads.clone();
        } else if !s.loads.is_empty() {
            ctx.report.ignore(
                "mass-source.load.unused",
                "loads of a mass source that does not include loads",
                s.loads.len(),
            );
        }
        ctx.model.mass_source = Some(ms);
        ctx.options.sources.push(s);
    }
}

/// `ANALYSISMODELINFO`: options that replace objects for the analysis are reported when on.
pub(super) fn analysis_model(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    for key in [
        "STRUCTUREOPTION",
        "REPLACESECONDARYBEAMS",
        "MODELCONCRETEFLOORSASMEMBRANES",
        "REPLACEFLATSLABBENDINGSTIFFNESS",
    ] {
        rec.choose(key, &mut ctx.report);
    }
    rec.take_text("ISACTIVEANALYSISMODEL");
}

/// What needs the whole model: the grid into the app's data, a vertical-only model's kind, a default mass
/// source left out.
pub(super) fn finish(ctx: &mut Ctx) {
    if let Some(g) = ctx.options.grid.take() {
        let stories: Vec<Value> = ctx
            .model
            .stories
            .iter()
            .map(|s| json!({ "label": s.id.0, "z": s.z }))
            .collect();
        let mut grid = json!({ "name": g.name, "x": g.x, "y": g.y, "stories": stories });
        if let Some(b) = g.bubble {
            grid["bubble"] = json!(b);
        }
        ctx.model.gui = Some(json!({ "grid": grid }));
    }
    if ctx.options.vertical_only {
        let z0 = ctx.model.nodes.first().map(|n| n.z).unwrap_or(0.0);
        let flat = ctx.model.nodes.iter().all(|n| (n.z - z0).abs() < 1e-9);
        ctx.model.dimension = if flat {
            Dimension::Grid
        } else {
            Dimension::Gravity
        };
    }
    let loads = std::mem::take(&mut ctx.options.p_delta_loads);
    match &mut ctx.model.p_delta {
        // From the mass: no loads to read.
        Some(pd) if pd.method == PDeltaMethod::Mass => {
            if !loads.is_empty() {
                ctx.report.ignore(
                    "options.p-delta.unused",
                    "P-Delta loads while P-Delta is from the mass: no effect",
                    loads.len(),
                );
            }
        }
        Some(_) if loads.is_empty() => {
            ctx.report
                .note("P-Delta from loads without any load: no P-Delta".to_string());
            ctx.model.p_delta = None;
        }
        Some(pd) => pd.loads = loads,
        None if !loads.is_empty() => ctx.report.ignore(
            "options.p-delta.unused",
            "P-Delta loads while P-Delta is off: no effect",
            loads.len(),
        ),
        None => {}
    }
    mass_sources(ctx);
    if let Some(ms) = &ctx.model.mass_source {
        if ms.elements
            && ms.joint_masses
            && ms.loads.is_empty()
            && ms.lateral_only
            && ms.lump_at_stories
        {
            ctx.model.mass_source = None;
        }
    }
}
