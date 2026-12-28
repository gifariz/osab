//! Grids, analysis options (P-Delta among them), the mass sources and the analysis model settings.

use osab_solver::model::{
    Dimension, FloorMesh, MassLoad, MassSource, MeshSetting, MeshSettings, PDelta, PDeltaMethod,
};
use osab_solver::Id;
use serde_json::{json, Value};

use super::import::Ctx;
use crate::core::cases::finish_mass_sources;
use crate::rules::{Rec, Status};

pub(super) struct Grid {
    pub name: Option<String>,
    pub bubble: Option<f64>,
    pub x: Vec<Value>,
    pub y: Vec<Value>,
    pub systems: Vec<GridSystem>,
}

pub(super) struct GridSystem {
    pub name: String,
    pub x0: f64,
    pub y0: f64,
    pub rotation: f64,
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
    /// `HINGEDAMPINGOPTION` from `MODELHINGESINLINKS` (e.g. `"KT"`, `"KO"`, `"K0"`, `"Mixed"`).
    pub hinge_damping: Option<String>,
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
    /// Options OSAB lacks: (rule, what, effect).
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
        let ux = rec.take_number("UX", units, report).unwrap_or(0.0);
        let uy = rec.take_number("UY", units, report).unwrap_or(0.0);
        let rz = rec.take_number("RZ", units, report).unwrap_or(0.0);
        let moved = ux != 0.0 || uy != 0.0 || rz != 0.0;
        if !cartesian {
            return;
        }
        if let Some(g) = ctx.options.grid.as_mut() {
            if g.bubble.is_none() {
                g.bubble = bubble;
            }
            g.systems.push(GridSystem {
                name: system,
                x0: ux,
                y0: uy,
                rotation: rz,
                x: Vec::new(),
                y: Vec::new(),
            });
        } else if !moved {
            ctx.options.grid = Some(Grid {
                name: Some(system),
                bubble,
                x: Vec::new(),
                y: Vec::new(),
                systems: Vec::new(),
            });
        } else {
            ctx.options.grid = Some(Grid {
                name: None,
                bubble,
                x: Vec::new(),
                y: Vec::new(),
                systems: vec![GridSystem {
                    name: system,
                    x0: ux,
                    y0: uy,
                    rotation: rz,
                    x: Vec::new(),
                    y: Vec::new(),
                }],
            });
        }
        return;
    }
    let Some(g) = ctx.options.grid.as_mut() else {
        rec.take_all();
        return;
    };
    let is_main = g.name.as_deref() == Some(system.as_str());
    let sys_idx = if is_main {
        None
    } else {
        match g.systems.iter().position(|s| s.name == system) {
            Some(i) => Some(i),
            None => {
                // A line of a system left out (e.g. cylindrical).
                rec.take_all();
                return;
            }
        }
    };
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
    let (xs, ys) = match sys_idx {
        None => (&mut g.x, &mut g.y),
        Some(i) => {
            let s = &mut g.systems[i];
            (&mut s.x, &mut s.y)
        }
    };
    match dir {
        Some("X") => xs.push(line),
        Some("Y") => ys.push(line),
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
        "options.hinges" => {
            rec.used(1);
            if rec.pos_text(0) == Some("No") {
                ctx.report.drop(
                    "options.hinges.elements",
                    "MODELHINGESINLINKS \"No\"",
                    "hinges modeled as elements are not distinguished: OSAB models frame hinges as zero-length links",
                    None,
                );
            }
            if let Some(pos) = rec
                .record
                .tokens
                .windows(2)
                .find(|w| w[0].as_str() == "HINGEDAMPINGOPTION")
            {
                ctx.options.hinge_damping = Some(pos[1].as_str().to_string());
            }
            rec.choose("HINGEDAMPINGOPTION", &mut ctx.report);
            rec.take_number("HINGEDAMPINGFO", &ctx.units, &mut ctx.report);
        }
        _ => p_delta(ctx, rec),
    }
}

/// `PDELTA METHOD "m" [TOL t]` and `PDELTA LOAD "pat" FACTOR f` (one record per pattern). Iterative from
/// loads is OSAB's `loads` method; the tolerance is not used (OSAB iterates to 1e-4 of the loads).
fn p_delta(ctx: &mut Ctx, rec: &mut Rec) {
    if rec.has("METHOD") {
        // `NONITERATIVE`: from the mass (the program's "Non-iterative Based on Mass").
        let method = match rec.choose("METHOD", &mut ctx.report) {
            Some("ITERATIVE") => Some(PDeltaMethod::Loads),
            Some("NONITERATIVE") => Some(PDeltaMethod::Mass),
            _ => None,
        };
        if let Some(method) = method {
            ctx.model.p_delta = Some(PDelta {
                method,
                loads: Vec::new(),
                geometric_stiffness: Default::default(),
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

/// `MASSSOURCE` and `MASSSOURCELOAD`: collect each source's flags and pattern factors by name.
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
            id: None,
            elements: elements != Some(false),
            joint_masses: added != Some(false),
            loads: Vec::new(),
            lateral_only: vertical != Some(true),
            lump_at_stories: lump != Some(false),
            frame_mass: Default::default(),
        },
        with_loads: with_loads == Some(true),
        marked: marked == Some(true),
        drops,
        loads: Vec::new(),
    });
}

impl Options {
    /// The default mass source: the one marked ISDEFAULT "Yes" (files carry the mark on
    /// that one only, and not always first); without a mark, the first.
    fn default_source_index(&self) -> usize {
        self.sources.iter().position(|s| s.marked).unwrap_or(0)
    }

    /// Whether a mass source of this name is in the file.
    pub fn has_source(&self, name: &str) -> bool {
        self.sources.iter().any(|s| s.name == name)
    }
}

/// Keep every source's options and use its pattern factors only when INCLUDELOADS is enabled.
fn mass_sources(ctx: &mut Ctx) {
    let default = ctx.options.default_source_index();
    for s in std::mem::take(&mut ctx.options.sources) {
        for (rule, what, effect) in &s.drops {
            ctx.report.drop(rule, what, effect, Some(&s.name));
        }
        let mut ms = s.source;
        ms.id = Some(Id(s.name));
        if s.with_loads {
            ms.loads = s.loads;
        } else if !s.loads.is_empty() {
            ctx.report.ignore(
                "mass-source.load.unused",
                "loads of a mass source that does not include loads",
                s.loads.len(),
            );
        }
        ctx.model.mass_sources.push(ms);
    }
    finish_mass_sources(&mut ctx.model, default);
}

/// `ANALYSISMODELINFO`: options that replace objects for the analysis are reported when on.
pub(super) fn analysis_model(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    for key in [
        "STRUCTUREOPTION",
        "EXCLUDEHINGES",
        "EXCLUDELINKNONLINEARITIES",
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
        let mut grid = json!({ "x": g.x, "y": g.y, "stories": stories });
        if let Some(name) = g.name {
            grid["name"] = json!(name);
        }
        if let Some(b) = g.bubble {
            grid["bubble"] = json!(b);
        }
        if !g.systems.is_empty() {
            let systems: Vec<Value> = g
                .systems
                .into_iter()
                .map(|s| {
                    let mut obj = json!({ "name": s.name, "x": s.x, "y": s.y });
                    if s.x0 != 0.0 {
                        obj["x0"] = json!(s.x0);
                    }
                    if s.y0 != 0.0 {
                        obj["y0"] = json!(s.y0);
                    }
                    if s.rotation != 0.0 {
                        obj["rotation"] = json!(s.rotation);
                    }
                    obj
                })
                .collect();
            grid["systems"] = json!(systems);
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
}

#[cfg(test)]
mod tests {
    use crate::{import, ImportOptions};

    fn to_global(x0: f64, y0: f64, rot_deg: f64, x: f64, y: f64) -> (f64, f64) {
        let a = rot_deg.to_radians();
        let (s, c) = a.sin_cos();
        (x0 + c * x - s * y, y0 + s * x + c * y)
    }

    #[test]
    fn grid_systems_second_moved_and_rotated() {
        let e2k = r#"
$ PROGRAM INFORMATION
  PROGRAM "ETABS" VERSION "23.3.2"
$ CONTROLS
  UNITS "KN" "M" "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1" HEIGHT 3
  STORY "Base" ELEV 0
$ GRIDS
  GRIDSYSTEM "G1" TYPE "CARTESIAN" BUBBLESIZE 1.5
  GRID "G1" LABEL "A" DIR "X" COORD 0 VISIBLE "Yes" BUBBLELOC "End"
  GRID "G1" LABEL "B" DIR "X" COORD 6 VISIBLE "Yes" BUBBLELOC "End"
  GRID "G1" LABEL "1" DIR "Y" COORD 0 VISIBLE "Yes" BUBBLELOC "Start"
  GRID "G1" LABEL "2" DIR "Y" COORD 4 VISIBLE "Yes" BUBBLELOC "Start"
  GRIDSYSTEM "G2" TYPE "CARTESIAN" UX 20 UY 5 RZ 30 BUBBLESIZE 1.5
  GRID "G2" LABEL "A2" DIR "X" COORD 0 VISIBLE "Yes" BUBBLELOC "End"
  GRID "G2" LABEL "B2" DIR "X" COORD 4 VISIBLE "Yes" BUBBLELOC "End"
  GRID "G2" LABEL "1" DIR "Y" COORD 0 VISIBLE "Yes" BUBBLELOC "Start"
  GRID "G2" LABEL "2" DIR "Y" COORD 6 VISIBLE "Yes" BUBBLELOC "Start"
  GRIDSYSTEM "R1" TYPE "CYLINDRICAL" BUBBLESIZE 1.5
$ END OF MODEL FILE
"#;
        let out = import(e2k, &ImportOptions::default()).unwrap();
        let grid = &out.model.gui.as_ref().unwrap()["grid"];
        assert_eq!(grid["name"], "G1");
        assert_eq!(grid["x"].as_array().unwrap().len(), 2);
        assert_eq!(grid["y"].as_array().unwrap().len(), 2);
        let systems = grid["systems"].as_array().unwrap();
        assert_eq!(systems.len(), 1);
        let g2 = &systems[0];
        assert_eq!(g2["name"], "G2");
        let x0 = g2["x0"].as_f64().unwrap();
        let y0 = g2["y0"].as_f64().unwrap();
        let rot = g2["rotation"].as_f64().unwrap();
        assert!((x0 - 20.0).abs() < 1e-12);
        assert!((y0 - 5.0).abs() < 1e-12);
        assert!((rot - 30.0).abs() < 1e-12);
        // Line B2 (x = 4, y in [0, 6]) transformed via gui/src/model/gridSystems.ts toGlobal:
        // Start (4, 0) -> (20 + 2*sqrt(3), 7), End (4, 6) -> (17 + 2*sqrt(3), 7 + 3*sqrt(3)).
        let coord_b2 = g2["x"][1]["coord"].as_f64().unwrap();
        let y_min = g2["y"][0]["coord"].as_f64().unwrap();
        let y_max = g2["y"][1]["coord"].as_f64().unwrap();
        let a = to_global(x0, y0, rot, coord_b2, y_min);
        let b = to_global(x0, y0, rot, coord_b2, y_max);
        let s3 = 3.0_f64.sqrt();
        assert!((a.0 - (20.0 + 2.0 * s3)).abs() < 1e-12);
        assert!((a.1 - 7.0).abs() < 1e-12);
        assert!((b.0 - (17.0 + 2.0 * s3)).abs() < 1e-12);
        assert!((b.1 - (7.0 + 3.0 * s3)).abs() < 1e-12);
    }

    #[test]
    fn grid_systems_first_moved_leaves_main_empty() {
        let e2k = r#"
$ PROGRAM INFORMATION
  PROGRAM "ETABS" VERSION "23.3.2"
$ CONTROLS
  UNITS "KN" "M" "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "Base" ELEV 0
$ GRIDS
  GRIDSYSTEM "G1" TYPE "CARTESIAN" UX 10 UY 5 RZ 30 BUBBLESIZE 1.25
  GRID "G1" LABEL "A" DIR "X" COORD 0 VISIBLE "Yes" BUBBLELOC "End"
  GRID "G1" LABEL "1" DIR "Y" COORD 0 VISIBLE "Yes" BUBBLELOC "Start"
$ END OF MODEL FILE
"#;
        let out = import(e2k, &ImportOptions::default()).unwrap();
        let grid = &out.model.gui.as_ref().unwrap()["grid"];
        assert!(grid.get("name").is_none());
        assert!(grid["x"].as_array().unwrap().is_empty());
        assert!(grid["y"].as_array().unwrap().is_empty());
        let systems = grid["systems"].as_array().unwrap();
        assert_eq!(systems.len(), 1);
        assert_eq!(systems[0]["name"], "G1");
        assert_eq!(systems[0]["x0"], 10.0);
        assert_eq!(systems[0]["y0"], 5.0);
        assert_eq!(systems[0]["rotation"], 30.0);
    }
}
