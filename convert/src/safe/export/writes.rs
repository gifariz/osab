use osab_solver::model::{ComboType, FrameLoad, Geometry, LoadDir, PatternType};
use osab_solver::Model;

use super::defs::{cracking_tables, Definitions, CRACK_CODE};
use super::objects::{Connectivity, Insertions, Objects, Springs};
use super::{number, yes, Rows, VERSION};
use crate::report::Report;
use crate::text::table::{self, Row, Table, TableFile};

pub(super) struct Loads {
    pub(super) patterns: Rows,
    pub(super) joint_loads: Rows,
    pub(super) frame_loads: Rows,
    pub(super) area_loads: Rows,
    pub(super) cases: Rows,
    pub(super) nonlinear: Rows,
    pub(super) combos: Rows,
}

pub(super) fn loads(m: &Model, report: &mut Report) -> Loads {
    // Loads.
    let mut patterns = Rows::new();
    let (mut joint_loads, mut frame_loads, mut area_loads) =
        (Rows::new(), Rows::new(), Rows::new());
    for p in &m.load_patterns {
        let kind = match p.kind {
            PatternType::Dead => "Dead",
            PatternType::SuperDead => "Super Dead",
            PatternType::Live => "Live",
            PatternType::ReducibleLive => "Reducible Live",
            PatternType::RoofLive => "Roof Live",
            PatternType::Snow => "Snow",
            PatternType::Seismic => "Seismic",
            PatternType::Wind => "Wind",
            PatternType::Temperature => "Temperature",
            PatternType::Notional => "Notional",
            _ => "Other",
        };
        patterns.push(vec![
            ("Name", p.id.0.clone()),
            ("Is Auto Load", "No".into()),
            ("Type", kind.into()),
            ("Self Weight Multiplier", number(p.self_weight)),
        ]);
        for l in &p.node_loads {
            joint_loads.push(vec![
                ("UniqueName", l.node.0.clone()),
                ("Load Pattern", p.id.0.clone()),
                ("FX", number(l.fx)),
                ("FY", number(l.fy)),
                ("FZ", number(l.fz)),
                ("MX", number(l.mx)),
                ("MY", number(l.my)),
                ("MZ", number(l.mz)),
                ("X Dimension", "0".into()),
                ("Y Dimension", "0".into()),
            ]);
        }
        for l in &p.frame_loads {
            let (frame, dir, wa, wb, from, to) = match l {
                FrameLoad::Uniform {
                    frame,
                    dir,
                    w,
                    from,
                    to,
                } => (frame, *dir, *w, *w, *from, *to),
                FrameLoad::Trapezoidal {
                    frame,
                    dir,
                    w1,
                    w2,
                    from,
                    to,
                } => (frame, *dir, *w1, *w2, *from, *to),
                FrameLoad::Point { .. } => continue,
            };
            let (word, sign) = direction(dir);
            let mut r = vec![
                ("UniqueName", frame.0.clone()),
                ("Load Pattern", p.id.0.clone()),
                ("Load Type", "Force".into()),
                ("Direction", word.into()),
            ];
            match (from, to) {
                (Some(a), Some(b)) => r.extend([
                    ("Distance Type", "Absolute".into()),
                    ("Absolute Distance A", number(a)),
                    ("Absolute Distance B", number(b)),
                ]),
                _ => r.extend([
                    ("Distance Type", "Relative".into()),
                    ("Relative Distance A", "0".into()),
                    ("Relative Distance B", "1".into()),
                ]),
            }
            r.extend([
                ("Force A", number(sign * wa)),
                ("Force B", number(sign * wb)),
            ]);
            frame_loads.push(r);
        }
        for l in &p.area_loads {
            let (word, sign) = direction(l.dir);
            area_loads.push(vec![
                ("UniqueName", l.area.0.clone()),
                ("Load Pattern", p.id.0.clone()),
                ("Direction", word.into()),
                ("Load", number(sign * l.q)),
            ]);
        }
    }
    report.count("patterns", m.load_patterns.len());

    let mut cases = Rows::new();
    let mut nonlinear = Rows::new();
    for c in m
        .load_cases
        .iter()
        .filter(|c| c.cracked.is_some() || c.nonlinear.is_some())
    {
        let predecessor = c.nonlinear.as_ref().and_then(|n| n.continue_from.as_ref());
        let mut head = vec![
            ("Name", c.id.0.clone()),
            ("Mass Source", "Previous".to_string()),
            ("Initial Condition", initial_condition(predecessor)),
        ];
        if let Some(id) = predecessor {
            head.push(("Nonlinear Case", id.0.clone()));
        }
        let geometry = match c.nonlinear.as_ref().map(|n| n.geometry).unwrap_or_default() {
            Geometry::None => "None",
            Geometry::PDelta => "P-Delta",
            Geometry::Large => "P-Delta plus Large Displacements",
        };
        let mut tail = vec![
            ("Geometric Nonlinearity", geometry.to_string()),
            ("Results Type", "Final State".to_string()),
        ];
        if let Some(k) = c.cracked {
            tail.extend([
                ("Cracked Option", "Short Term".to_string()),
                (
                    "Convergence Check Type",
                    "SRSS of Vertical Displacements".to_string(),
                ),
                ("Displ Tolerance", number(k.tolerance)),
                ("Max Iterations", k.max_iterations.to_string()),
            ]);
        } else {
            tail.push(("Cracked Option", "None".into()));
        }
        let loads: Vec<(String, f64)> = if c.loads.is_empty() {
            vec![(String::new(), 0.0)]
        } else {
            c.loads
                .iter()
                .map(|l| (l.pattern.0.clone(), l.scale))
                .collect()
        };
        for (pattern, scale) in loads {
            let mut r = head.to_vec();
            if !pattern.is_empty() {
                r.extend([
                    ("Load Type", "Load".into()),
                    ("Load Name", pattern),
                    ("Load SF", number(scale)),
                ]);
            }
            r.extend(tail.iter().cloned());
            nonlinear.push(r);
        }
    }
    for c in m
        .load_cases
        .iter()
        .filter(|c| c.cracked.is_none() && c.nonlinear.is_none())
    {
        let mut head = vec![
            ("Name", c.id.0.clone()),
            ("Exclude Group", "None".to_string()),
            (
                "Initial Condition",
                initial_condition(c.stiffness_from.as_ref()),
            ),
        ];
        if let Some(id) = &c.stiffness_from {
            head.push(("Nonlinear Case", id.0.clone()));
        }
        if c.loads.is_empty() {
            cases.push(head.to_vec());
        }
        for l in &c.loads {
            let mut r = head.to_vec();
            r.extend([
                ("Load Type", "Load".into()),
                ("Load Name", l.pattern.0.clone()),
                ("Load SF", number(l.scale)),
            ]);
            cases.push(r);
        }
    }
    report.count("cases", m.load_cases.len());
    let mut combos = Rows::new();
    for c in &m.load_combinations {
        let kind = match c.kind {
            ComboType::LinearAdd => "Linear Add",
            ComboType::Envelope => "Envelope",
            ComboType::Srss => "SRSS",
            ComboType::Mean => {
                report.not_written("mean combinations", "the table text has no mean", 1);
                continue;
            }
        };
        for (k, item) in c.items.iter().enumerate() {
            let target = item.case.as_ref().or(item.combo.as_ref());
            let mut r = vec![("Name", c.id.0.clone())];
            if k == 0 {
                r.extend([("Type", kind.into()), ("Is Auto", "No".into())]);
            }
            r.extend([
                ("Load Name", target.map_or(String::new(), |t| t.0.clone())),
                ("SF", number(item.scale)),
            ]);
            combos.push(r);
        }
        if c.items.is_empty() {
            combos.push(vec![
                ("Name", c.id.0.clone()),
                ("Type", kind.into()),
                ("Is Auto", "No".into()),
            ]);
        }
    }
    report.count("combinations", m.load_combinations.len());

    Loads {
        patterns,
        joint_loads,
        frame_loads,
        area_loads,
        cases,
        nonlinear,
        combos,
    }
}

pub(super) fn finish(
    m: Model,
    mut report: Report,
    units: String,
    definitions: Definitions,
    objects: Objects,
    loads: Loads,
) -> (String, Report) {
    let Definitions {
        mut general,
        mut mech,
        conc,
        steel,
        rect,
        circle,
        isec,
        gen_sections,
        slabs,
        walls,
        decks,
    } = definitions;
    let Connectivity {
        points,
        beams,
        braces,
        columns,
        null_lines,
        frame_sections,
        frame_axes,
        frame_stations,
        frame_offsets,
        floors,
        wall_objects,
        null_areas,
        area_sections,
        area_axes,
        floor_mesh,
        wall_mesh,
        mesh_floors,
        mesh_walls,
    } = objects.connectivity;
    let Springs {
        point_props,
        joint_springs,
        line_props,
        frame_springs,
        area_props,
        area_springs,
    } = objects.springs;
    let Insertions {
        frame_insertion,
        area_insertion,
        restraints,
    } = objects.insertions;
    let Loads {
        patterns,
        joint_loads,
        frame_loads,
        area_loads,
        cases,
        nonlinear,
        combos,
    } = loads;

    let mut tables: Vec<(&str, Rows)> = Vec::new();
    let mut add = |name: &'static str, rows: Rows| {
        if !rows.0.is_empty() {
            tables.push((name, rows));
        }
    };

    // The title as the project name (OSAB's choice of the program's project information items).
    let mut project = Rows::new();
    if !m.title.trim().is_empty() {
        project.push(vec![("Project Name", clean(&m.title, &mut report))]);
    }
    let mut control = Rows::new();
    let mut c = vec![
        ("ProgramName", "SAFE".into()),
        ("Version", VERSION.into()),
        ("CurrUnits", units),
    ];
    let crack = cracking_tables(&m, &mut general, &mut mech, &mut report);
    if !crack.is_empty() {
        c.push(("ConcSlbCode", CRACK_CODE.into()));
    }
    control.push(c);

    add(
        "ANALYSIS OPTIONS - AUTOMATIC MESH SETTINGS FOR FLOORS",
        mesh_floors,
    );
    add(
        "ANALYSIS OPTIONS - AUTOMATIC RECTANGULAR MESH OPTIONS FOR WALLS",
        mesh_walls,
    );
    add("AREA ASSIGNMENTS - AREA SPRINGS", area_springs);
    add("AREA ASSIGNMENTS - FLOOR AUTO MESH OPTIONS", floor_mesh);
    add("AREA ASSIGNMENTS - INSERTION POINT", area_insertion);
    add("AREA ASSIGNMENTS - LOCAL AXES", area_axes);
    add("AREA ASSIGNMENTS - SECTION PROPERTIES", area_sections);
    add("AREA ASSIGNMENTS - WALL AUTO MESH OPTIONS", wall_mesh);
    add("AREA LOAD ASSIGNMENTS - UNIFORM", area_loads);
    add("BEAM OBJECT CONNECTIVITY", beams);
    add("BRACE OBJECT CONNECTIVITY", braces);
    add("COLUMN OBJECT CONNECTIVITY", columns);
    add("DECK PROPERTY DEFINITIONS", decks);
    add("FLOOR OBJECT CONNECTIVITY", floors);
    add("FRAME ASSIGNMENTS - END LENGTH OFFSETS", frame_offsets);
    add("FRAME ASSIGNMENTS - INSERTION POINT", frame_insertion);
    add("FRAME ASSIGNMENTS - LINE SPRINGS", frame_springs);
    add("FRAME ASSIGNMENTS - LOCAL AXES", frame_axes);
    add("FRAME ASSIGNMENTS - OUTPUT STATIONS", frame_stations);
    add("FRAME ASSIGNMENTS - SECTION PROPERTIES", frame_sections);
    add("FRAME LOADS ASSIGNMENTS - DISTRIBUTED", frame_loads);
    add(
        "FRAME SECTION PROPERTY DEFINITIONS - CONCRETE CIRCLE",
        circle,
    );
    add(
        "FRAME SECTION PROPERTY DEFINITIONS - CONCRETE RECTANGULAR",
        rect,
    );
    add("FRAME SECTION PROPERTY DEFINITIONS - GENERAL", gen_sections);
    add(
        "FRAME SECTION PROPERTY DEFINITIONS - STEEL I/WIDE FLANGE",
        isec,
    );
    let (grid_general, grid_lines) = grids(&m, &mut report);
    add("GRID DEFINITIONS - GENERAL", grid_general);
    add("GRID DEFINITIONS - GRID LINES", grid_lines);
    add("JOINT ASSIGNMENTS - RESTRAINTS", restraints);
    add("JOINT ASSIGNMENTS - SPRINGS", joint_springs);
    add("JOINT LOADS ASSIGNMENTS - FORCE", joint_loads);
    add("LOAD CASE DEFINITIONS - LINEAR STATIC", cases);
    add("LOAD COMBINATION DEFINITIONS", combos);
    add("LOAD PATTERN DEFINITIONS", patterns);
    add("MASS SOURCE DEFINITION", mass_sources(&m, &mut report));
    add("MATERIAL PROPERTIES - BASIC MECHANICAL PROPERTIES", mech);
    add("MATERIAL PROPERTIES - CONCRETE DATA", conc);
    add("MATERIAL PROPERTIES - GENERAL", general);
    add("MATERIAL PROPERTIES - STEEL DATA", steel);
    add("NULL AREA OBJECT CONNECTIVITY", null_areas);
    add("NULL LINE OBJECT CONNECTIVITY", null_lines);
    add("POINT OBJECT CONNECTIVITY", points);
    add("PROGRAM CONTROL", control);
    add("PROJECT INFORMATION", project);
    add("SLAB PROPERTY DEFINITIONS", slabs);
    add("SPRING PROPERTY DEFINITIONS - AREA SPRINGS", area_props);
    add("SPRING PROPERTY DEFINITIONS - LINE SPRINGS", line_props);
    add("SPRING PROPERTY DEFINITIONS - POINT SPRINGS", point_props);
    add("WALL OBJECT CONNECTIVITY", wall_objects);
    add("WALL PROPERTY DEFINITIONS - SPECIFIED", walls);
    add("LOAD CASE DEFINITIONS - NONLINEAR STATIC", nonlinear);
    for (name, rows) in crack {
        add(name, rows);
    }
    // The program's order: by table name.
    tables.sort_by_key(|t| t.0);

    let mut file = TableFile {
        end: true,
        ..TableFile::default()
    };
    for (name, rows) in tables {
        let mut t = Table::new(name);
        for r in rows.0 {
            let fields: Vec<(&str, &str)> =
                r.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            t.rows.push(Row::new(&fields));
        }
        file.tables.push(t);
    }
    (table::write(&file), report)
}

fn mass_sources(m: &Model, report: &mut Report) -> Rows {
    let mut rows = Rows::new();
    for (i, source) in m.mass_sources.iter().enumerate() {
        let Some(id) = &source.id else {
            continue;
        };
        rows.push(vec![
            ("Name", clean(&id.0, report)),
            ("Is Default", yes(i == 0).into()),
            ("Include Lateral Mass?", "Yes".into()),
            ("Include Vertical Mass?", yes(!source.lateral_only).into()),
            ("Lump Mass?", yes(source.lump_at_stories).into()),
            ("Source Self Mass?", yes(source.elements).into()),
            ("Source Added Mass?", yes(source.joint_masses).into()),
            ("Source Load Patterns?", "No".into()),
            ("Move Mass Centroid?", "No".into()),
        ]);
    }
    rows
}

// An unnamed predecessor is written as an unstressed start. The text has no model-wide preset.
fn initial_condition(predecessor: Option<&osab_solver::Id>) -> String {
    if predecessor.is_some() {
        "Nonlinear Case"
    } else {
        "Unstressed"
    }
    .into()
}

/// A title as one field value: the table text has no way to write a double quote or a line break inside one,
/// so they become a single quote and a space, with a note.
fn clean(s: &str, report: &mut Report) -> String {
    if s.contains(['"', '\n', '\r']) {
        let c = s.replace('"', "'").replace(['\n', '\r'], " ");
        report.note(format!(
            "\"{s}\" written as \"{c}\" (no quotes or line breaks inside a field)"
        ));
        return c;
    }
    s.to_string()
}

/// A load's direction word and the sign its value gets: gravity acts down (-Z); the program writes a +Z load as
/// gravity with the value negated, and X and Y as `Global-X`, `Global-Y`.
fn direction(dir: LoadDir) -> (&'static str, f64) {
    match dir {
        LoadDir::X => ("Global-X", 1.0),
        LoadDir::Y => ("Global-Y", 1.0),
        _ => ("Gravity", -1.0),
    }
}

fn grids(m: &Model, report: &mut Report) -> (Rows, Rows) {
    use serde_json::Value;

    let (mut general, mut lines) = (Rows::new(), Rows::new());
    let Some(g) = m.gui.as_ref().and_then(|gui| gui.get("grid")) else {
        return (general, lines);
    };
    let bubble = g.get("bubble").and_then(Value::as_f64);
    let systems = g
        .get("systems")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let main_x = g
        .get("x")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let main_y = g
        .get("y")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let main_has_name = g.get("name").and_then(Value::as_str).is_some();
    let write_main =
        systems.is_empty() || main_has_name || !main_x.is_empty() || !main_y.is_empty();

    let mut general_count = g
        .get("general")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let mut story_range_count = 0usize;

    if let Some(planes) = g.get("planes").and_then(Value::as_array) {
        if !planes.is_empty() {
            report.not_written(
                "grid.planes",
                "reference planes: no SAFE text spelling checked",
                planes.len(),
            );
        }
    }

    let push_system = |general: &mut Rows,
                       lines: &mut Rows,
                       name: &str,
                       x0: f64,
                       y0: f64,
                       rot: f64,
                       xs: &[Value],
                       ys: &[Value],
                       report: &mut Report| {
        let cname = clean(name, report);
        let mut r = vec![
            ("Name", cname.clone()),
            ("Type", "Cartesian".into()),
            ("Ux", number(x0)),
            ("Uy", number(y0)),
            ("Rz", number(rot)),
        ];
        if let Some(b) = bubble {
            r.push(("Bubble Size", number(b)));
        }
        general.push(r);
        for (dir, arr) in [("X (Cartesian)", xs), ("Y (Cartesian)", ys)] {
            for l in arr {
                let label = l.get("label").and_then(Value::as_str).unwrap_or("");
                let coord = l.get("coord").and_then(Value::as_f64).unwrap_or(0.0);
                let visible = l.get("visible") != Some(&Value::Bool(false));
                let mut row = vec![
                    ("Name", cname.clone()),
                    ("Grid Line Type", dir.into()),
                    ("ID", clean(label, report)),
                    ("Ordinate", number(coord)),
                    ("Visible", yes(visible).into()),
                ];
                match l.get("bubble").and_then(Value::as_str) {
                    Some("end") => row.push(("Bubble Location", "End".into())),
                    Some("start") => row.push(("Bubble Location", "Start".into())),
                    _ => {}
                }
                lines.push(row);
            }
        }
    };

    if write_main && (main_has_name || !main_x.is_empty() || !main_y.is_empty()) {
        let name = g.get("name").and_then(Value::as_str).unwrap_or("G1");
        push_system(
            &mut general,
            &mut lines,
            name,
            0.0,
            0.0,
            0.0,
            &main_x,
            &main_y,
            report,
        );
    }

    for sys in &systems {
        let name = sys.get("name").and_then(Value::as_str).unwrap_or("G2");
        let x0 = sys.get("x0").and_then(Value::as_f64).unwrap_or(0.0);
        let y0 = sys.get("y0").and_then(Value::as_f64).unwrap_or(0.0);
        let rot = sys.get("rotation").and_then(Value::as_f64).unwrap_or(0.0);
        let xs = sys
            .get("x")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let ys = sys
            .get("y")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        push_system(
            &mut general,
            &mut lines,
            name,
            x0,
            y0,
            rot,
            &xs,
            &ys,
            report,
        );
        if sys.get("bottom").and_then(Value::as_str).is_some()
            || sys.get("top").and_then(Value::as_str).is_some()
        {
            story_range_count += 1;
        }
        if let Some(gen_lines) = sys.get("general").and_then(Value::as_array) {
            general_count += gen_lines.len();
        }
    }

    if story_range_count > 0 {
        report.not_written(
            "grid.story-range",
            "a grid system's story range: no SAFE text spelling checked",
            story_range_count,
        );
    }
    if general_count > 0 {
        report.not_written(
            "grid.general",
            "general grid lines: no SAFE text spelling checked",
            general_count,
        );
    }
    (general, lines)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{export, import, ExportOptions, Format, ImportOptions};

    #[test]
    fn safe_grid_systems_round_trip_and_unwritten_features() {
        let f2k = r#"
TABLE:  "PROGRAM CONTROL"
   ProgramName=SAFE   Version=23.3.2   CurrUnits="kN, m, C"

END TABLE DATA
"#;
        let mut m = import(f2k, &ImportOptions::default()).unwrap().model;
        m.gui = Some(json!({
            "grid": {
                "name": "G1",
                "bubble": 1.5,
                "x": [
                    { "label": "A", "coord": 0.0, "bubble": "end" },
                    { "label": "B", "coord": 6.0, "bubble": "end" }
                ],
                "y": [
                    { "label": "1", "coord": 0.0, "bubble": "start" }
                ],
                "general": [
                    { "label": "GL1", "x1": 0.0, "y1": 0.0, "x2": 6.0, "y2": 4.0 }
                ],
                "planes": [
                    { "label": "MEZZ", "z": 1.5 }
                ],
                "systems": [
                    {
                        "name": "G2",
                        "x0": 20.0,
                        "y0": 5.0,
                        "rotation": 30.0,
                        "bottom": "Base",
                        "top": "L1",
                        "x": [ { "label": "A2", "coord": 0.0, "bubble": "end" } ],
                        "y": [ { "label": "1", "coord": 0.0, "bubble": "start" } ]
                    }
                ]
            }
        }));
        let exp = export(&m, Format::Safe, &ExportOptions::default()).unwrap();
        let nw: Vec<&str> = exp
            .report
            .not_written
            .iter()
            .map(|r| r.what.as_str())
            .collect();
        assert!(nw.contains(&"grid.planes"));
        assert!(nw.contains(&"grid.story-range"));
        assert!(nw.contains(&"grid.general"));

        let imp = import(&exp.text, &ImportOptions::default()).unwrap();
        let grid = &imp.model.gui.as_ref().unwrap()["grid"];
        assert_eq!(grid["name"], "G1");
        let systems = grid["systems"].as_array().unwrap();
        assert_eq!(systems.len(), 1);
        assert_eq!(systems[0]["name"], "G2");
        assert_eq!(systems[0]["x0"], 20.0);
        assert_eq!(systems[0]["y0"], 5.0);
        assert_eq!(systems[0]["rotation"], 30.0);
    }
}
