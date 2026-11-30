//! Tolerances, modeling options, grids and stories, groups, the mass source and the mesh settings.

use osab_solver::model::{
    AngleLimits, Dimension, FloorMesh, Group, MassSource, MeshSetting, MeshSettings, Story,
};
use osab_solver::Id;
use serde_json::{json, Value};

use super::import::Ctx;
use crate::rules::RowReader;

pub(super) struct Grid {
    pub name: String,
    pub bubble: Option<f64>,
    pub x: Vec<Value>,
    pub y: Vec<Value>,
}

#[derive(Default)]
pub(super) struct Options {
    /// The first grid system (OSAB's grid).
    pub grid: Option<Grid>,
    /// A mass source was taken (the one marked default, else the first).
    pub mass_source_marked: Option<bool>,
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
        let origin = [
            row.take_number("Ux", units, report).unwrap_or(0.0),
            row.take_number("Uy", units, report).unwrap_or(0.0),
            row.take_number("Rz", units, report).unwrap_or(0.0),
        ];
        let datum = row.take("Datum Name").map(str::to_string);
        let z0 = row.take_number("Model Datum", units, report).unwrap_or(0.0);
        let below = row.take("Story Name Below").map(str::to_string);
        let h_below = row.take_number("Story Height Below", units, report);
        let above = row.take("Story Name Above").map(str::to_string);
        let h_above = row.take_number("Story Height Above", units, report);
        if ctx.options.grid.is_some() || !cartesian {
            ctx.report.ignore(
                "safe.grid.more",
                "grid systems after the first or not cartesian: drawing aids only",
                1,
            );
            return;
        }
        if origin != [0.0; 3] {
            ctx.report.note(format!(
                "grid system {system}: its origin and rotation are left out (grid lines drawn from the global origin)"
            ));
        }
        ctx.options.grid = Some(Grid {
            name: system,
            bubble,
            x: Vec::new(),
            y: Vec::new(),
        });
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
    if ctx.options.grid.as_ref().map(|g| g.name.as_str()) != Some(system.as_str()) {
        // A line of a system left out (counted with its system).
        row.take_all();
        return;
    }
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
    match dir {
        Some("X (Cartesian)") => g.x.push(line),
        Some("Y (Cartesian)") => g.y.push(line),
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

/// `MASS SOURCE DEFINITION`: the default one becomes the model's.
pub(super) fn mass_source(ctx: &mut Ctx, row: &mut RowReader) {
    let name = row.take("Name").unwrap_or("").to_string();
    row.object = Some(name.clone());
    let report = &mut ctx.report;
    // The default is the one marked Is Default Yes; without any mark, the first.
    let default = row.take_yes("Is Default", report);
    let marked = default == Some(true);
    let taken = ctx.options.mass_source_marked;
    if default == Some(false) || taken == Some(true) || (taken.is_some() && !marked) {
        row.take_all();
        report.ignore(
            "safe.mass-source.other",
            "a mass source that is not the default: no case uses another",
            1,
        );
        return;
    }
    if taken.is_some() {
        report.ignore(
            "safe.mass-source.other",
            "a mass source that is not the default: no case uses another",
            1,
        );
    }
    let elements = row.take_yes("Source Self Mass?", report);
    let added = row.take_yes("Source Added Mass?", report);
    row.choose("Source Load Patterns?", report);
    let lateral = row.take_yes("Include Lateral Mass?", report);
    let vertical = row.take_yes("Include Vertical Mass?", report);
    let lump = row.take_yes("Lump Mass?", report);
    row.choose("Move Mass Centroid?", report);
    ctx.options.mass_source_marked = Some(marked);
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
    ctx.model.mass_source = Some(MassSource {
        elements: elements != Some(false),
        joint_masses: added != Some(false),
        loads: Vec::new(),
        lateral_only: !vertical,
        lump_at_stories: lump != Some(false),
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
        let mut grid = json!({ "name": g.name, "x": g.x, "y": g.y, "stories": stories });
        if let Some(b) = g.bubble {
            grid["bubble"] = json!(b);
        }
        ctx.model.gui = Some(json!({ "grid": grid }));
    }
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
