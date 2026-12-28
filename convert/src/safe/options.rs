//! Tolerances, modeling options, grids and stories, groups, the mass source and the mesh settings.

use osab_solver::model::{
    AngleLimits, Dimension, FloorMesh, Group, MassSource, MeshSetting, MeshSettings, Story,
};
use osab_solver::Id;
use serde_json::{json, Value};

use super::import::Ctx;
use crate::core::cases::finish_mass_sources;
use crate::rules::RowReader;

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
    /// The first grid system (OSAB's grid).
    pub grid: Option<Grid>,
    /// The first mass source marked as the default.
    pub default_source: Option<usize>,
}

/// `PREFERENCES - TOLERANCE` and `ANALYSIS MODELING OPTIONS`.
pub(super) fn options(ctx: &mut Ctx, row: &mut RowReader) {
    if row.rule.id == "safe.tolerance" {
        let (units, report) = (&ctx.units, &mut ctx.report);
        let column = row.take_number("MaxInclVertCol", units, report);
        let beam_floor = row.take_number("MaxInclHorzBmFlr", units, report);
        let limits = AngleLimits {
            column: column.unwrap_or(1.0),
            beam_floor: beam_floor.unwrap_or(20.0),
        };
        ctx.model.angle_limits = (limits != AngleLimits::default()).then_some(limits);
        return;
    }
    if row.choose("Two Dimensional Only", &mut ctx.report) == Some("Yes") {
        // UZ, RX and RY only: a plane grid.
        ctx.model.dimension = Dimension::Grid;
    }
    row.choose("Rigid Diaphragm At Top", &mut ctx.report);
    row.choose("Ignore Vertical Offsets", &mut ctx.report);
}

/// `GRID DEFINITIONS - GENERAL` (with the model's levels) and `- GRID LINES`.
pub(super) fn grid(ctx: &mut Ctx, row: &mut RowReader) {
    let system = row.take("Name").unwrap_or("").to_string();
    let (units, report) = (&ctx.units, &mut ctx.report);
    if row.rule.id == "safe.grid" {
        let cartesian = row.choose("Type", report) == Some("Cartesian");
        let bubble = row.take_number("Bubble Size", units, report);
        let ux = row.take_number("Ux", units, report).unwrap_or(0.0);
        let uy = row.take_number("Uy", units, report).unwrap_or(0.0);
        let rz = row.take_number("Rz", units, report).unwrap_or(0.0);
        let moved = ux != 0.0 || uy != 0.0 || rz != 0.0;
        let datum = row.take("Datum Name").map(str::to_string);
        let z0 = row.take_number("Model Datum", units, report).unwrap_or(0.0);
        let below = row.take("Story Name Below").map(str::to_string);
        let h_below = row.take_number("Story Height Below", units, report);
        let above = row.take("Story Name Above").map(str::to_string);
        let h_above = row.take_number("Story Height Above", units, report);
        if !cartesian {
            ctx.report.ignore(
                "safe.grid.more",
                "non-cartesian grid systems: drawing aids only",
                1,
            );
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
        // The levels: the story below the model (columns and walls below), the model's own level, the
        // story above.
        if ctx.model.stories.is_empty() {
            let mut stories = Vec::new();
            if let (Some(b), Some(h)) = (below, h_below.filter(|h| *h > 0.0)) {
                stories.push(Story {
                    id: Id(b),
                    z: z0 - h,
                });
            }
            if let Some(d) = datum {
                stories.push(Story { id: Id(d), z: z0 });
            }
            if let (Some(a), Some(h)) = (above, h_above.filter(|h| *h > 0.0)) {
                stories.push(Story {
                    id: Id(a),
                    z: z0 + h,
                });
            }
            ctx.model.stories = stories;
        }
        return;
    }
    let Some(g) = ctx.options.grid.as_mut() else {
        row.take_all();
        return;
    };
    let is_main = g.name.as_deref() == Some(system.as_str());
    let sys_idx = if is_main {
        None
    } else {
        match g.systems.iter().position(|s| s.name == system) {
            Some(i) => Some(i),
            None => {
                // A line of a system left out (counted with its system).
                row.take_all();
                return;
            }
        }
    };
    let dir = row.choose("Grid Line Type", report);
    let label = row.take("ID").unwrap_or("").to_string();
    let coord = row.take_number("Ordinate", units, report).unwrap_or(0.0);
    let visible = row.take_yes("Visible", report) != Some(false);
    let bubble = row.choose("Bubble Location", report);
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
        Some("X (Cartesian)") => xs.push(line),
        Some("Y (Cartesian)") => ys.push(line),
        _ => {}
    }
}

/// `GROUP DEFINITIONS`: the groups' names (their members: tables not yet seen in a file, reported as unknown
/// when met).
pub(super) fn group(ctx: &mut Ctx, row: &mut RowReader) {
    let name = row.take("Name").unwrap_or("").to_string();
    if name == "All" {
        ctx.report.ignore(
            "safe.group.all",
            "the group of every object that the program that wrote the file makes itself",
            1,
        );
        return;
    }
    ctx.model.groups.push(Group {
        id: Id(name),
        color: None,
        nodes: Vec::new(),
        frames: Vec::new(),
        links: Vec::new(),
        areas: Vec::new(),
    });
}

/// `MASS SOURCE DEFINITION`: keep each source's name and supported options.
pub(super) fn mass_source(ctx: &mut Ctx, row: &mut RowReader) {
    let name = row.take("Name").unwrap_or("").to_string();
    row.object = Some(name.clone());
    let report = &mut ctx.report;
    if row.take_yes("Is Default", report) == Some(true) {
        ctx.options
            .default_source
            .get_or_insert(ctx.model.mass_sources.len());
    }
    let elements = row.take_yes("Source Self Mass?", report);
    let added = row.take_yes("Source Added Mass?", report);
    row.choose("Source Load Patterns?", report);
    let lateral = row.take_yes("Include Lateral Mass?", report);
    let vertical = row.take_yes("Include Vertical Mass?", report);
    let lump = row.take_yes("Lump Mass?", report);
    row.choose("Move Mass Centroid?", report);
    let (lateral, vertical) = (lateral != Some(false), vertical == Some(true));
    if !lateral && vertical {
        ctx.report.ignore(
            "safe.mass-source.vertical-only",
            "vertical mass only: OSAB's mass source has it with the lateral mass, which only modal and \
             dynamic cases use (a SAFE text model brings none)",
            1,
        );
    }
    if !lateral && !vertical {
        ctx.report.note(format!(
            "mass source {name}: neither lateral nor vertical mass: OSAB takes the lateral mass"
        ));
    }
    ctx.model.mass_sources.push(MassSource {
        id: Some(Id(name)),
        elements: elements != Some(false),
        joint_masses: added != Some(false),
        loads: Vec::new(),
        lateral_only: !vertical,
        lump_at_stories: lump != Some(false),
        frame_mass: Default::default(),
    });
}

fn mesh_settings(ctx: &mut Ctx) -> &mut MeshSettings {
    if !matches!(ctx.model.mesh, Some(MeshSetting::Auto(_))) {
        ctx.model.mesh = Some(MeshSetting::Auto(MeshSettings::default()));
    }
    match ctx.model.mesh.as_mut() {
        Some(MeshSetting::Auto(m)) => m,
        _ => unreachable!("set above"),
    }
}

/// `ANALYSIS OPTIONS - AUTOMATIC MESH SETTINGS FOR FLOORS` and `- ... FOR WALLS`.
pub(super) fn mesh(ctx: &mut Ctx, row: &mut RowReader) {
    let size = row.take_number("Maximum Mesh Size", &ctx.units, &mut ctx.report);
    if row.rule.id == "safe.mesh.wall" {
        mesh_settings(ctx).wall_size = size;
        return;
    }
    let floor = match row.choose("Mesh Option", &mut ctx.report) {
        Some("Rectangular") => FloorMesh::Rectangular,
        _ => FloorMesh::General,
    };
    row.choose("Use Localized Meshing", &mut ctx.report);
    row.choose("Merge Joints", &mut ctx.report);
    let m = mesh_settings(ctx);
    m.floor = floor;
    m.floor_size = size;
}

/// What needs the whole model: the grid into the app's data, a default mass source left out.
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
    finish_mass_sources(&mut ctx.model, ctx.options.default_source.unwrap_or(0));
}

#[cfg(test)]
mod tests {
    use crate::{import, ImportOptions};

    #[test]
    fn safe_grid_systems_second_moved_and_rotated() {
        let f2k = r#"
TABLE:  "GRID DEFINITIONS - GENERAL"
   Name=G1   Type=Cartesian   Ux=0   Uy=0   Rz=0   "Bubble Size"=1.5   "Datum Name"=Datum   "Model Datum"=0
   Name=G2   Type=Cartesian   Ux=20   Uy=5   Rz=30   "Bubble Size"=1.5

TABLE:  "GRID DEFINITIONS - GRID LINES"
   Name=G1   "Grid Line Type"="X (Cartesian)"   ID=A   Ordinate=0   Visible=Yes   "Bubble Location"=End
   Name=G1   "Grid Line Type"="Y (Cartesian)"   ID=1   Ordinate=0   Visible=Yes   "Bubble Location"=Start
   Name=G2   "Grid Line Type"="X (Cartesian)"   ID=A2   Ordinate=0   Visible=Yes   "Bubble Location"=End
   Name=G2   "Grid Line Type"="X (Cartesian)"   ID=B2   Ordinate=4   Visible=Yes   "Bubble Location"=End
   Name=G2   "Grid Line Type"="Y (Cartesian)"   ID=1   Ordinate=0   Visible=Yes   "Bubble Location"=Start
   Name=G2   "Grid Line Type"="Y (Cartesian)"   ID=2   Ordinate=6   Visible=Yes   "Bubble Location"=Start

TABLE:  "PROGRAM CONTROL"
   ProgramName=SAFE   Version=23.3.2   CurrUnits="KN, m, C"

END TABLE DATA
"#;
        let out = import(f2k, &ImportOptions::default()).unwrap();
        let grid = &out.model.gui.as_ref().unwrap()["grid"];
        assert_eq!(grid["name"], "G1");
        let systems = grid["systems"].as_array().unwrap();
        assert_eq!(systems.len(), 1);
        assert_eq!(systems[0]["name"], "G2");
        assert_eq!(systems[0]["x0"], 20.0);
        assert_eq!(systems[0]["y0"], 5.0);
        assert_eq!(systems[0]["rotation"], 30.0);
        assert_eq!(systems[0]["x"].as_array().unwrap().len(), 2);
        assert_eq!(systems[0]["y"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn safe_grid_systems_first_moved_leaves_main_empty() {
        let f2k = r#"
TABLE:  "GRID DEFINITIONS - GENERAL"
   Name=G1   Type=Cartesian   Ux=10   Uy=5   Rz=30   "Bubble Size"=1.25   "Datum Name"=Datum   "Model Datum"=0

TABLE:  "GRID DEFINITIONS - GRID LINES"
   Name=G1   "Grid Line Type"="X (Cartesian)"   ID=A   Ordinate=0   Visible=Yes   "Bubble Location"=End
   Name=G1   "Grid Line Type"="Y (Cartesian)"   ID=1   Ordinate=0   Visible=Yes   "Bubble Location"=Start

TABLE:  "PROGRAM CONTROL"
   ProgramName=SAFE   Version=23.3.2   CurrUnits="KN, m, C"

END TABLE DATA
"#;
        let out = import(f2k, &ImportOptions::default()).unwrap();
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
