use std::collections::{HashMap, HashSet};

use osab_solver::model::{
    AreaCardinal, EndOffsets, FloorMesh, MeshSetting, OneSided, OutputStations,
};
use osab_solver::{Id, Model};

pub(super) use super::super::objects::flat;
use super::prepare::fixed;
use super::{number, yes, Rows, DOFS};
use crate::core::spring_sides::{point_side, spaced_option};
use crate::etabs::labels::frame_prefix;
use crate::report::Report;

/// The corner fields of an area row.
const PT: [&str; 4] = ["UniquePt1", "UniquePt2", "UniquePt3", "UniquePt4"];

pub(super) struct Objects {
    pub(super) connectivity: Connectivity,
    pub(super) springs: Springs,
    pub(super) insertions: Insertions,
}

pub(super) struct Connectivity {
    pub(super) points: Rows,
    pub(super) beams: Rows,
    pub(super) braces: Rows,
    pub(super) columns: Rows,
    pub(super) null_lines: Rows,
    pub(super) frame_sections: Rows,
    pub(super) frame_axes: Rows,
    pub(super) frame_stations: Rows,
    pub(super) frame_offsets: Rows,
    pub(super) floors: Rows,
    pub(super) wall_objects: Rows,
    pub(super) null_areas: Rows,
    pub(super) area_sections: Rows,
    pub(super) area_axes: Rows,
    pub(super) floor_mesh: Rows,
    pub(super) wall_mesh: Rows,
    pub(super) mesh_floors: Rows,
    pub(super) mesh_walls: Rows,
}

pub(super) struct Springs {
    pub(super) point_props: Rows,
    pub(super) joint_springs: Rows,
    pub(super) line_props: Rows,
    pub(super) frame_springs: Rows,
    pub(super) area_props: Rows,
    pub(super) area_springs: Rows,
}

pub(super) struct Insertions {
    pub(super) frame_insertion: Rows,
    pub(super) area_insertion: Rows,
    pub(super) restraints: Rows,
}

pub(super) fn connectivity(
    m: &Model,
    walled: &HashSet<&Id>,
    deck_ids: &HashSet<&Id>,
    report: &mut Report,
) -> Connectivity {
    // Objects.
    let pos: HashMap<&Id, [f64; 3]> = m.nodes.iter().map(|n| (&n.id, [n.x, n.y, n.z])).collect();
    let mut points = Rows::new();
    for n in &m.nodes {
        points.push(vec![
            ("UniqueName", n.id.0.clone()),
            ("Is Auto Point", "No".into()),
            ("IsSpecial", "No".into()),
            ("X", number(n.x)),
            ("Y", number(n.y)),
            ("Z", number(n.z)),
        ]);
    }
    report.count("joints", m.nodes.len());
    let lim = m.angle_limits();
    let (mut beams, mut braces, mut columns, mut null_lines) =
        (Rows::new(), Rows::new(), Rows::new(), Rows::new());
    let mut frame_sections = Rows::new();
    let mut frame_axes = Rows::new();
    let mut frame_stations = Rows::new();
    let mut frame_offsets = Rows::new();
    for f in &m.frames {
        let row = vec![
            ("Unique Name", f.id.0.clone()),
            ("UniquePtI", f.nodes[0].0.clone()),
            ("UniquePtJ", f.nodes[1].0.clone()),
        ];
        if f.section.0.is_empty() {
            null_lines.push(row);
        } else {
            let (a, b) = (pos[&f.nodes[0]], pos[&f.nodes[1]]);
            match frame_prefix(a, b, lim.column, lim.beam_floor) {
                "C" => columns.push(row),
                "B" => beams.push(row),
                _ => braces.push(row),
            }
            frame_sections.push(vec![
                ("UniqueName", f.id.0.clone()),
                ("Auto Select List", "N.A.".into()),
                ("Section Property", f.section.0.clone()),
            ]);
        }
        // Every frame: the program's default is automatic end offsets, OSAB's none.
        let (option, i, j) = match f.end_offsets {
            Some(EndOffsets::Auto(_)) => ("Auto", 0.0, 0.0),
            Some(EndOffsets::Lengths { i, j }) => ("User", i, j),
            None => ("User", 0.0, 0.0),
        };
        frame_offsets.push(vec![
            ("UniqueName", f.id.0.clone()),
            ("Offset Option", option.into()),
            ("Offset I", number(i)),
            ("Offset J", number(j)),
            ("Rigid Factor", number(f.rigid_zone)),
            ("Self Weight Option", "Auto".into()),
        ]);
        if f.angle != 0.0 {
            frame_axes.push(vec![
                ("UniqueName", f.id.0.clone()),
                ("Angle", number(f.angle)),
            ]);
        }
        // Output stations (the prepared model gives every frame with a section its own or OSAB's default).
        match f.output_stations {
            Some(OutputStations::MaxSpacing(d)) => frame_stations.push(vec![
                ("UniqueName", f.id.0.clone()),
                ("Station Option", "Max Spacing".into()),
                ("Max Spacing", number(d)),
            ]),
            Some(OutputStations::MinNumber(n)) => frame_stations.push(vec![
                ("UniqueName", f.id.0.clone()),
                ("Station Option", "Min Stations".into()),
                ("Min Stations", n.to_string()),
            ]),
            None => {}
        }
    }
    report.count("frames", m.frames.len());
    let (mut floors, mut wall_objects, mut null_areas) = (Rows::new(), Rows::new(), Rows::new());
    let mut area_sections = Rows::new();
    let mut area_axes = Rows::new();
    for a in &m.areas {
        if a.angle != 0.0 {
            area_axes.push(vec![
                ("UniqueName", a.id.0.clone()),
                ("Angle", number(a.angle)),
            ]);
        }
        // Four corners a row; more continue on rows with the same name. The wall table names it `UniqueName`,
        // the others "Unique Name".
        let name = if !a.section.0.is_empty() && walled.contains(&a.section) {
            "UniqueName"
        } else {
            "Unique Name"
        };
        let mut rows = Vec::new();
        for chunk in a.nodes.chunks(4) {
            let mut r = vec![(name, a.id.0.clone())];
            for (k, n) in chunk.iter().enumerate() {
                r.push((PT[k], n.0.clone()));
            }
            rows.push(r);
        }
        // An opening is a floor object with no property, of type Opening (the program's own rows).
        let target = if a.opening {
            &mut floors
        } else if a.section.0.is_empty() {
            &mut null_areas
        } else if walled.contains(&a.section) {
            &mut wall_objects
        } else {
            &mut floors
        };
        for r in rows {
            target.push(r);
        }
        if a.opening {
            area_sections.push(vec![
                ("UniqueName", a.id.0.clone()),
                ("Section Property", "None".into()),
                ("Property Type", "Opening".into()),
            ]);
        } else if !a.section.0.is_empty() {
            let t = if walled.contains(&a.section) {
                "Wall"
            } else if deck_ids.contains(&a.section) {
                "Deck"
            } else {
                "Slab"
            };
            area_sections.push(vec![
                ("UniqueName", a.id.0.clone()),
                ("Section Property", a.section.0.clone()),
                ("Property Type", t.into()),
            ]);
        }
    }
    report.count("areas", m.areas.len());

    // Every floor and wall: its mesh option and edge restraints ("Add Restraints", which the program reads
    // only with the option; missing in OSAB = on for walls, off for floors, by the slope).
    let (mut floor_mesh, mut wall_mesh) = (Rows::new(), Rows::new());
    let limit = lim.beam_floor;
    for a in &m.areas {
        if a.section.0.is_empty() {
            continue;
        }
        let pts: Vec<[f64; 3]> = a.nodes.iter().filter_map(|n| pos.get(n).copied()).collect();
        let edges = a
            .edge_restraints
            .unwrap_or(!super::objects::flat(&pts, limit));
        if walled.contains(&a.section) {
            wall_mesh.push(vec![
                ("UniqueName", a.id.0.clone()),
                ("Mesh Option", "Auto Rectangular".into()),
                ("Add Restraints", yes(edges).into()),
            ]);
        } else {
            let option = if a.mesh.is_some() {
                "No Auto Mesh"
            } else {
                "Default"
            };
            floor_mesh.push(vec![
                ("UniqueName", a.id.0.clone()),
                ("Mesh Option", option.into()),
                ("Add Restraints", yes(edges).into()),
            ]);
        }
    }
    let (mut mesh_floors, mut mesh_walls) = (Rows::new(), Rows::new());
    if let Some(MeshSetting::Auto(s)) = &m.mesh {
        let mut r = vec![(
            "Mesh Option",
            match s.floor {
                FloorMesh::General => "General",
                FloorMesh::Rectangular => "Rectangular",
            }
            .to_string(),
        )];
        // OSAB's floor mesh is localized and merges joints (the import's reading); the program warns of a
        // Rectangular row without the two fields.
        if s.floor == FloorMesh::Rectangular {
            r.push(("Use Localized Meshing", "Yes".into()));
            r.push(("Merge Joints", "Yes".into()));
        }
        if let Some(v) = s.floor_size {
            r.push(("Maximum Mesh Size", number(v)));
        }
        mesh_floors.push(r);
        if let Some(v) = s.wall_size {
            mesh_walls.push(vec![("Maximum Mesh Size", number(v))]);
        }
    }

    Connectivity {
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
    }
}

pub(super) fn springs(m: &Model) -> Springs {
    // Springs: point spring properties one per distinct stiffness (`SP1`, ...), with the program's spellings and
    // every field written (its text leaves nothing out).
    let (mut point_props, mut joint_springs) = (Rows::new(), Rows::new());
    let mut named: Vec<([f64; 6], Option<OneSided>, String)> = Vec::new();
    for s in &m.springs {
        let k = s.as_array();
        let side = point_side(s).unwrap_or_default();
        let name = match named.iter().find(|n| n.0 == k && n.1 == side) {
            Some(n) => n.2.clone(),
            None => {
                let name = format!("SP{}", named.len() + 1);
                named.push((k, side, name.clone()));
                let mut r = vec![("Name", name.clone())];
                for (key, v) in [
                    "Stiffness UX",
                    "Stiffness UY",
                    "Stiffness UZ",
                    "Stiffness RX",
                    "Stiffness RY",
                    "Stiffness RZ",
                ]
                .iter()
                .zip(k)
                {
                    r.push((key, number(v)));
                }
                r.push(("Nonlinearity Specification", "Quick".into()));
                r.push((
                    "Nonlinear Option",
                    side.map_or("None (Linear)", spaced_option).into(),
                ));
                point_props.push(r);
                name
            }
        };
        joint_springs.push(vec![("UniqueName", s.node.0.clone()), ("SpringProp", name)]);
    }
    let mut line_props = Rows::new();
    for p in &m.line_spring_props {
        line_props.push(vec![
            ("Name", p.id.0.clone()),
            ("Stiffness Option", "User".into()),
            ("Vertical Stffness", number(p.u2)),
            ("Rotational Stffness", number(p.r1)),
            (
                "Nonlinear Option",
                p.one_sided
                    .get("u2")
                    .copied()
                    .map_or("None (Linear)", spaced_option)
                    .into(),
            ),
        ]);
    }
    let mut frame_springs = Rows::new();
    for f in &m.frames {
        if let Some(s) = &f.line_spring {
            frame_springs.push(vec![
                ("UniqueName", f.id.0.clone()),
                ("Spring Property", s.0.clone()),
            ]);
        }
    }
    let mut area_props = Rows::new();
    for p in &m.area_spring_props {
        area_props.push(vec![
            ("Name", p.id.0.clone()),
            ("Stiffness Option", "User".into()),
            ("Stiffnes U1", number(p.u1)),
            ("Stiffnes U2", number(p.u2)),
            ("Stiffnes U3", number(p.u3)),
            (
                "Nonlinear Option for U3",
                p.one_sided
                    .get("u3")
                    .copied()
                    .map_or("None", spaced_option)
                    .into(),
            ),
        ]);
    }
    let mut area_springs = Rows::new();
    for a in &m.areas {
        if let Some(s) = &a.area_spring {
            area_springs.push(vec![
                ("UniqueName", a.id.0.clone()),
                ("Spring Property", s.0.clone()),
            ]);
        }
    }

    Springs {
        point_props,
        joint_springs,
        line_props,
        frame_springs,
        area_props,
        area_springs,
    }
}

pub(super) fn insertions(m: &Model) -> Insertions {
    // Insertion points: a frame's cardinal point (`"8 (Top Center)"`, the import reads the number), mirrors,
    // stiffness transform and joint offsets; an area's cardinal point only (the table has no transform).
    const CARDINAL: [&str; 11] = [
        "Bottom Left",
        "Bottom Center",
        "Bottom Right",
        "Middle Left",
        "Middle Center",
        "Middle Right",
        "Top Left",
        "Top Center",
        "Top Right",
        "Centroid",
        "Shear Center",
    ];
    let mut frame_insertion = Rows::new();
    for f in &m.frames {
        let Some(ins) = &f.insertion else {
            continue;
        };
        let k = usize::from(ins.point.clamp(1, 11)) - 1;
        let mut r = vec![
            ("UniqueName", f.id.0.clone()),
            ("Cardinal Point", format!("{} ({})", k + 1, CARDINAL[k])),
            ("Mirror2", yes(ins.mirror2).into()),
            ("Mirror3", yes(ins.mirror3).into()),
            ("No Transform Stiffness", yes(!ins.transform).into()),
            (
                "Offset CSys",
                if ins.global { "Global" } else { "Local" }.into(),
            ),
        ];
        for (key, v) in ["XI", "YI", "ZI"].iter().zip(ins.offset_i) {
            r.push((key, number(v)));
        }
        for (key, v) in ["XJ", "YJ", "ZJ"].iter().zip(ins.offset_j) {
            r.push((key, number(v)));
        }
        frame_insertion.push(r);
    }
    let mut area_insertion = Rows::new();
    for a in &m.areas {
        let Some(ins) = &a.insertion else {
            continue;
        };
        let point = match ins.point {
            AreaCardinal::Top => "Top",
            AreaCardinal::Middle => "Middle",
            AreaCardinal::Bottom => "Bottom",
        };
        area_insertion.push(vec![
            ("UniqueName", a.id.0.clone()),
            ("Cardinal Point", point.into()),
        ]);
    }

    let mut restraints = Rows::new();
    for s in &m.supports {
        let l = fixed(&s.fix).unwrap_or_default();
        let mut r = vec![("UniqueName", s.node.0.clone())];
        for d in DOFS {
            r.push((d, yes(l.contains(&d.to_ascii_lowercase())).into()));
        }
        restraints.push(r);
    }

    Insertions {
        frame_insertion,
        area_insertion,
        restraints,
    }
}
