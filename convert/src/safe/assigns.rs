//! Assignments to joints, frames and areas: the `JOINT`, `FRAME` and `AREA ASSIGNMENTS - ...` tables.

use osab_solver::model::{
    AreaCardinal, AreaInsertion, AreaMesh, AreaMeshWord, AreaModifiers, AreaSpringProp, AutoWord,
    EndOffsets, Fix, FrameInsertion, LineSpringProp, OneSided, OutputStations, Spring, Support,
};
use osab_solver::Id;

use super::import::Ctx;
use super::objects::{is_floor, object_of};
use super::rules::SHELL_MODIFIERS;
use crate::core::import_ctx::factors;
use crate::core::spring_sides::{point_sides, spaced_side};
use crate::rules::RowReader;

const DOFS: [&str; 6] = ["UX", "UY", "UZ", "RX", "RY", "RZ"];

/// `JOINT ASSIGNMENTS - RESTRAINTS`.
pub(super) fn restraint(ctx: &mut Ctx, row: &mut RowReader) {
    let Some(k) = object_of(ctx, row, "point") else {
        return;
    };
    let node = ctx.model.nodes[k].id.clone();
    row.object = Some(node.0.clone());
    let mut fix = Vec::new();
    for d in DOFS {
        if row.take_yes(d, &mut ctx.report) == Some(true) {
            fix.push(d.to_ascii_lowercase());
        }
    }
    let fix = match fix.len() {
        0 => return,
        6 => Fix::Preset("fixed".into()),
        3 if fix == ["ux", "uy", "uz"] => Fix::Preset("pinned".into()),
        _ => Fix::List(fix),
    };
    ctx.model.supports.push(Support { node, fix });
}

/// The spring property tables: a point spring's six stiffnesses (kept until joints name it), a line spring's
/// vertical and rotational stiffness (the frame's U2 and R1), an area spring's U1, U2, U3.
pub(super) fn spring_prop(ctx: &mut Ctx, row: &mut RowReader) {
    let name = row.take("Name").unwrap_or("").to_string();
    row.object = Some(name.clone());
    let (units, report) = (&ctx.units, &mut ctx.report);
    match row.rule.id {
        "safe.spring.point" => {
            let mut k = [0.0; 6];
            for (i, f) in DOFS.iter().enumerate() {
                if let Some(v) = row.take_number(&format!("Stiffness {f}"), units, report) {
                    k[i] = v;
                }
            }
            let has_source = row.has("Nonlinearity Specification");
            let quick = row.choose("Nonlinearity Specification", report).is_some() || !has_source;
            let side = row.choose("Nonlinear Option", report).and_then(spaced_side);
            ctx.point_springs.insert(name, (k, side.filter(|_| quick)));
        }
        "safe.spring.line" => {
            let has_source = row.has("Stiffness Option");
            let user = row.choose("Stiffness Option", report).is_some() || !has_source;
            let u2 = row
                .take_number("Vertical Stffness", units, report)
                .unwrap_or(0.0);
            let r1 = row
                .take_number("Rotational Stffness", units, report)
                .unwrap_or(0.0);
            let side = row.choose("Nonlinear Option", report).and_then(spaced_side);
            ctx.model.line_spring_props.push(LineSpringProp {
                id: Id(name),
                u2,
                r1,
                one_sided: property_side("u2", side.filter(|_| user && u2 > 0.0)),
                ..LineSpringProp::default()
            });
        }
        _ => {
            let has_source = row.has("Stiffness Option");
            let user = row.choose("Stiffness Option", report).is_some() || !has_source;
            let mut u = [0.0; 3];
            for (i, f) in ["Stiffnes U1", "Stiffnes U2", "Stiffnes U3"]
                .iter()
                .enumerate()
            {
                u[i] = row.take_number(f, units, report).unwrap_or(0.0);
            }
            let side = row
                .choose("Nonlinear Option for U3", report)
                .and_then(spaced_side);
            ctx.model.area_spring_props.push(AreaSpringProp {
                id: Id(name),
                u1: u[0],
                u2: u[1],
                u3: u[2],
                one_sided: property_side("u3", side.filter(|_| user && u[2] > 0.0)),
            });
        }
    }
}

fn property_side(
    direction: &str,
    side: Option<OneSided>,
) -> std::collections::BTreeMap<String, OneSided> {
    side.map(|side| (direction.to_string(), side))
        .into_iter()
        .collect()
}

/// `JOINT ASSIGNMENTS - SPRINGS`, `FRAME ASSIGNMENTS - LINE SPRINGS`, `AREA ASSIGNMENTS - AREA SPRINGS`: a joint gets
/// its property's stiffness, a frame or an area names its property.
pub(super) fn spring_assign(ctx: &mut Ctx, row: &mut RowReader) {
    let key = if row.has("SpringProp") {
        "SpringProp"
    } else {
        "Spring Property"
    };
    let kind = match (key, row.table.to_ascii_uppercase().contains("FRAME")) {
        ("SpringProp", _) => "point",
        (_, true) => "frame",
        _ => "area",
    };
    let Some(k) = object_of(ctx, row, kind) else {
        return;
    };
    let prop = row.take(key).unwrap_or("").to_string();
    match kind {
        "point" => {
            let node = ctx.model.nodes[k].id.clone();
            row.object = Some(node.0.clone());
            let Some((s, side)) = ctx.point_springs.get(&prop).copied() else {
                row.unknown_value(key, &prop, &mut ctx.report);
                return;
            };
            if s.iter().any(|v| *v != 0.0) {
                let [ux, uy, uz, rx, ry, rz] = s;
                ctx.model.springs.push(Spring {
                    node,
                    ux,
                    uy,
                    uz,
                    rx,
                    ry,
                    rz,
                    one_sided: point_sides(s, side),
                });
            }
        }
        "frame" => {
            row.object = Some(ctx.model.frames[k].id.0.clone());
            if ctx.model.line_spring_props.iter().any(|p| p.id.0 == prop) {
                ctx.model.frames[k].line_spring = Some(Id(prop));
            } else {
                row.unknown_value(key, &prop, &mut ctx.report);
            }
        }
        _ => {
            row.object = Some(ctx.model.areas[k].id.0.clone());
            if ctx.model.area_spring_props.iter().any(|p| p.id.0 == prop) {
                ctx.model.areas[k].area_spring = Some(Id(prop));
            } else {
                row.unknown_value(key, &prop, &mut ctx.report);
            }
        }
    }
}

/// The `FRAME ASSIGNMENTS - ...` tables.
pub(super) fn frame(ctx: &mut Ctx, row: &mut RowReader) {
    let Some(fi) = object_of(ctx, row, "frame") else {
        return;
    };
    let fid = ctx.model.frames[fi].id.0.clone();
    row.object = Some(fid.clone());
    let (units, report) = (&ctx.units, &mut ctx.report);
    match row.rule.id {
        "safe.frame.section" => {
            let s = row.take("Section Property").unwrap_or("").to_string();
            if let Some(list) = row.take("Auto Select List").filter(|l| *l != "N.A.") {
                ctx.report.drop(
                    "safe.frame.section.auto-select",
                    &format!("auto select list {list}"),
                    "a frame on an auto select list: its present section is used",
                    Some(&fid),
                );
            }
            if s.eq_ignore_ascii_case("none") {
                // A null frame: no section.
            } else if ctx.uses_held("frame section", &s, &fid) {
                ctx.geo.removed_frames.insert(fi);
            } else if let Some(m) = ctx.section_material.get(&s).cloned() {
                let f = &mut ctx.model.frames[fi];
                f.section = Id(s);
                f.material = Id(m);
            } else {
                ctx.missing(row, "Section Property", &s, "frame section");
                ctx.geo.removed_frames.insert(fi);
            }
        }
        "safe.frame.offsets" => {
            let option = row.choose("Offset Option", report);
            let i = row.take_number("Offset I", units, report).unwrap_or(0.0);
            let j = row.take_number("Offset J", units, report).unwrap_or(0.0);
            let rz = row.take_number("Rigid Factor", units, report);
            row.choose("Self Weight Option", report);
            let f = &mut ctx.model.frames[fi];
            f.end_offsets = match option {
                Some("Auto") => Some(EndOffsets::Auto(AutoWord::Auto)),
                _ if i == 0.0 && j == 0.0 => None,
                _ => Some(EndOffsets::Lengths { i, j }),
            };
            if let Some(rz) = rz {
                f.rigid_zone = rz;
            }
        }
        "safe.frame.insertion" => {
            let mut ins = FrameInsertion::default();
            if let Some(cp) = row.take("Cardinal Point") {
                // "10 (Centroid)": the number before the words.
                match cp
                    .split_whitespace()
                    .next()
                    .and_then(|n| n.parse::<u8>().ok())
                    .filter(|n| (1..=11).contains(n))
                {
                    Some(n) => ins.point = n,
                    None => row.unknown_value("Cardinal Point", cp, report),
                }
            }
            ins.mirror2 = row.take_yes("Mirror2", report) == Some(true);
            ins.mirror3 = row.take_yes("Mirror3", report) == Some(true);
            ins.transform = row.take_yes("No Transform Stiffness", report) == Some(false);
            ins.global = row.choose("Offset CSys", report) == Some("Global");
            let mut num = |k: &str| row.take_number(k, units, report).unwrap_or(0.0);
            ins.offset_i = [num("XI"), num("YI"), num("ZI")];
            ins.offset_j = [num("XJ"), num("YJ"), num("ZJ")];
            let moved = ins.point != 10
                || ins.mirror2
                || ins.mirror3
                || ins.offset_i != [0.0; 3]
                || ins.offset_j != [0.0; 3];
            ctx.model.frames[fi].insertion = moved.then_some(ins);
        }
        "safe.frame.angle" => {
            if let Some(a) = row.take_number("Angle", units, report) {
                ctx.model.frames[fi].angle = a;
            }
        }
        "safe.frame.stations" => {
            let option = row.choose("Station Option", report);
            let n = row.take_number("Min Stations", units, report);
            let d = row.take_number("Max Spacing", units, report);
            let s = match (option, n, d) {
                (Some("Max Spacing"), _, Some(d)) => Some(OutputStations::MaxSpacing(d)),
                (Some("Min Stations"), Some(n), _) if n >= 0.0 && n.fract() == 0.0 => {
                    Some(OutputStations::MinNumber(n as usize))
                }
                _ => None,
            };
            match s.filter(|s| crate::stations_ok(*s)) {
                Some(s) => ctx.model.frames[fi].output_stations = Some(s),
                None if option.is_some() => row.unknown_value(
                    "Station Option",
                    &format!("{} without a usable value", option.unwrap_or("")),
                    report,
                ),
                None => {}
            }
        }
        _ => {
            // Auto mesh: OSAB joins every frame to the joints along it and the frames crossing it.
            if row.choose("Auto Mesh", report) == Some("Yes") {
                row.choose("At Intermediate Joints", report);
                row.choose("At Intersections", report);
            } else {
                row.take("At Intermediate Joints");
                row.take("At Intersections");
            }
        }
    }
}

/// The `AREA ASSIGNMENTS - ...` tables.
pub(super) fn area(ctx: &mut Ctx, row: &mut RowReader) {
    let Some(ai) = object_of(ctx, row, "area") else {
        return;
    };
    let aid = ctx.model.areas[ai].id.0.clone();
    row.object = Some(aid.clone());
    match row.rule.id {
        "safe.area.section" => {
            let s = row.take("Section Property").unwrap_or("").to_string();
            // An opening: no property, of type Opening; the other types are the property's.
            if row.take("Property Type") == Some("Opening") {
                ctx.model.areas[ai].opening = true;
            } else {
                ctx.report.ignore(
                    "safe.area.section.type",
                    "the property's type, read from its definition",
                    1,
                );
            }
            if s.eq_ignore_ascii_case("none") {
                // A null area: no section.
            } else if ctx.uses_held("area section", &s, &aid) {
                ctx.geo.removed_areas.insert(ai);
            } else if ctx.area_sections.contains_key(&s) {
                ctx.model.areas[ai].section = Id(s);
            } else {
                ctx.missing(row, "Section Property", &s, "slab or wall property");
                ctx.geo.removed_areas.insert(ai);
            }
        }
        "safe.area.floor-mesh" | "safe.area.wall-mesh" => {
            if row.choose("Mesh Option", &mut ctx.report) == Some("No Auto Mesh") {
                ctx.model.areas[ai].mesh = Some(AreaMesh::Word(AreaMeshWord::None));
            }
            if let Some(add) = row.take_yes("Add Restraints", &mut ctx.report) {
                // Missing in OSAB = on for walls, off for floors.
                if add == is_floor(ctx, ai) {
                    ctx.model.areas[ai].edge_restraints = Some(add);
                }
            }
        }
        "safe.area.edge-constraint" => {
            // Yes: OSAB ties joints on an area's edges itself.
            row.choose("Constraint", &mut ctx.report);
        }
        "safe.area.insertion" => {
            let point = match row.choose("Cardinal Point", &mut ctx.report) {
                Some("Top") => AreaCardinal::Top,
                Some("Bottom") => AreaCardinal::Bottom,
                _ => AreaCardinal::Middle,
            };
            ctx.model.areas[ai].insertion =
                (point != AreaCardinal::Middle).then_some(AreaInsertion {
                    point,
                    transform: false,
                });
        }
        "safe.area.angle" => {
            if let Some(a) = row.take_number("Angle", &ctx.units, &mut ctx.report) {
                ctx.model.areas[ai].angle = a;
            }
        }
        _ => {
            if let Some(m) = factors(row, &ctx.units, &mut ctx.report, &SHELL_MODIFIERS) {
                ctx.model.areas[ai].modifiers = AreaModifiers::from_array(m);
            }
        }
    }
}
