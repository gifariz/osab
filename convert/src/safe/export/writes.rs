use osab_solver::model::{ComboType, FrameLoad, LoadDir, PatternType};
use osab_solver::Model;

use super::defs::{cracking_tables, Definitions, CRACK_CODE};
use super::objects::{Connectivity, Insertions, Objects, Springs};
use super::{number, Rows, VERSION};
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
    for c in m.load_cases.iter().filter(|c| c.cracked.is_some()) {
        let k = c.cracked.expect("a cracked case");
        // A short-term cracked case: the program's own fields of one (its text, 2026-11-22).
        let head = [
            ("Name", c.id.0.clone()),
            ("Mass Source", "Previous".to_string()),
            ("Initial Condition", "Unstressed".to_string()),
        ];
        let tail = [
            ("Geometric Nonlinearity", "None".to_string()),
            ("Results Type", "Final State".to_string()),
            ("Cracked Option", "Short Term".to_string()),
            (
                "Convergence Check Type",
                "SRSS of Vertical Displacements".to_string(),
            ),
            ("Displ Tolerance", number(k.tolerance)),
            ("Max Iterations", k.max_iterations.to_string()),
        ];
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
    for c in m.load_cases.iter().filter(|c| c.cracked.is_none()) {
        let head = [
            ("Name", c.id.0.clone()),
            ("Exclude Group", "None".to_string()),
            ("Initial Condition", "Unstressed".to_string()),
        ];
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
    add("JOINT ASSIGNMENTS - RESTRAINTS", restraints);
    add("JOINT ASSIGNMENTS - SPRINGS", joint_springs);
    add("JOINT LOADS ASSIGNMENTS - FORCE", joint_loads);
    add("LOAD CASE DEFINITIONS - LINEAR STATIC", cases);
    add("LOAD COMBINATION DEFINITIONS", combos);
    add("LOAD PATTERN DEFINITIONS", patterns);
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
/// gravity with the value negated, and X and Y as `Global-X`, `Global-Y` (measured 2026-11-21).
fn direction(dir: LoadDir) -> (&'static str, f64) {
    match dir {
        LoadDir::X => ("Global-X", 1.0),
        LoadDir::Y => ("Global-Y", 1.0),
        _ => ("Gravity", -1.0),
    }
}
