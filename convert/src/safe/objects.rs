//! Point, frame and area objects.
//!
//! The file names each object by a unique name per kind: points, frames (beams, braces and columns share
//! one set of names: the assignment tables name a frame without its kind) and areas (floors and walls).
//! Every point becomes a joint, named `1, 2, ...` in the point table's order. Frames and areas are kept as
//! read until [`build`] runs (before the first assignment table): it leaves out those naming points the file
//! lacks or with fewer than three corners, and names the rest `M1, ...` and `A1, ...` in reading order. An
//! area with more than four corners continues over several rows with the same name.

use std::collections::{HashMap, HashSet};

use osab_solver::model::{Area, Frame, Node};
use osab_solver::Id;
use serde_json::json;

use super::import::Ctx;
use crate::report::Name;
use crate::rules::RowReader;

pub(super) struct RawFrame {
    pub name: String,
    pub i: String,
    pub j: String,
    pub line: usize,
    pub table: String,
}

pub(super) struct RawArea {
    pub name: String,
    pub points: Vec<String>,
    pub line: usize,
    pub table: String,
}

#[derive(Default)]
pub(super) struct Geometry {
    /// Point name -> index in `model.nodes`.
    pub points: HashMap<String, usize>,
    pub raw_frames: Vec<RawFrame>,
    pub raw_areas: Vec<RawArea>,
    pub raw_area_index: HashMap<String, usize>,
    pub built: bool,
    /// Frame name -> index in `model.frames`.
    pub frames: HashMap<String, usize>,
    /// Area name -> index in `model.areas`.
    pub areas: HashMap<String, usize>,
    /// Frames and areas left out after numbering (their section is held or unknown), by index.
    pub removed_frames: HashSet<usize>,
    pub removed_areas: HashSet<usize>,
}

/// The unique name of a row (`UniqueName` or `"Unique Name"`: the program writes both).
pub(super) fn unique_name<'a>(row: &mut RowReader<'a>) -> Option<&'a str> {
    row.take("UniqueName").or_else(|| row.take("Unique Name"))
}

/// Rows of `POINT`, `BEAM`, `BRACE`, `COLUMN`, `FLOOR` and `WALL OBJECT CONNECTIVITY`.
pub(super) fn connectivity(ctx: &mut Ctx, row: &mut RowReader) {
    let line = row.row.line;
    let Some(name) = unique_name(row).map(str::to_string) else {
        ctx.report.unknown(
            line,
            "value",
            row.table,
            "",
            "UniqueName",
            "",
            "a row without a unique name: left out",
        );
        row.take_all();
        return;
    };
    match row.rule.id {
        "safe.point" => {
            let (units, report) = (&ctx.units, &mut ctx.report);
            let x = row.take_number("X", units, report);
            let y = row.take_number("Y", units, report);
            let z = row.take_number("Z", units, report);
            row.choose("Is Auto Point", &mut ctx.report);
            let (Some(x), Some(y), Some(z)) = (x, y, z) else {
                ctx.report.unknown(
                    line,
                    "value",
                    row.table,
                    "",
                    "",
                    &name,
                    "a point needs X, Y and Z: left out",
                );
                return;
            };
            if ctx.geo.points.contains_key(&name) {
                ctx.report.unknown(
                    line,
                    "value",
                    row.table,
                    "",
                    "UniqueName",
                    &name,
                    "a point named twice: the second left out",
                );
                return;
            }
            let id = Id((ctx.model.nodes.len() + 1).to_string());
            ctx.report.names.push(Name {
                kind: "joint".into(),
                id: id.0.clone(),
                label: name.clone(),
                story: None,
            });
            ctx.geo.points.insert(name, ctx.model.nodes.len());
            ctx.model.nodes.push(Node {
                id,
                x,
                y,
                z,
                in_mesh: None,
                diaphragm: None,
            });
        }
        "safe.frame" => {
            let i = row.take("UniquePtI").unwrap_or("").to_string();
            let j = row.take("UniquePtJ").unwrap_or("").to_string();
            ctx.geo.raw_frames.push(RawFrame {
                name,
                i,
                j,
                line,
                table: row.table.to_string(),
            });
        }
        _ => {
            // UniquePt1, UniquePt2, ... in their number's order.
            let mut corners: Vec<(usize, String)> = row
                .row
                .fields
                .iter()
                .filter_map(|f| {
                    let n = f.name.strip_prefix("UniquePt")?.parse::<usize>().ok()?;
                    Some((n, f.name.clone()))
                })
                .collect();
            corners.sort();
            let mut points = Vec::new();
            for (_, field) in &corners {
                if let Some(p) = row.take(field).filter(|p| !p.trim().is_empty()) {
                    points.push(p.to_string());
                }
            }
            row.take_number("Order", &ctx.units, &mut ctx.report);
            match ctx.geo.raw_area_index.get(&name) {
                Some(&k) => ctx.geo.raw_areas[k].points.extend(points),
                None => {
                    ctx.geo
                        .raw_area_index
                        .insert(name.clone(), ctx.geo.raw_areas.len());
                    ctx.geo.raw_areas.push(RawArea {
                        name,
                        points,
                        line,
                        table: row.table.to_string(),
                    });
                }
            }
        }
    }
}

/// Names the frames and areas read (see the module notes).
pub(super) fn build(ctx: &mut Ctx) {
    ctx.geo.built = true;
    let frames = std::mem::take(&mut ctx.geo.raw_frames);
    for f in &frames {
        let ends: Vec<Option<usize>> = [&f.i, &f.j]
            .iter()
            .map(|p| ctx.geo.points.get(*p).copied())
            .collect();
        let (Some(i), Some(j)) = (ends[0], ends[1]) else {
            ctx.report.unknown(
                f.line,
                "value",
                &f.table,
                "",
                "",
                &format!("{} {} {}", f.name, f.i, f.j),
                "a frame names a point the file does not define: left out",
            );
            continue;
        };
        if i == j || ctx.geo.frames.contains_key(&f.name) {
            ctx.report.unknown(
                f.line,
                "value",
                &f.table,
                "",
                "",
                &f.name,
                "a frame with both ends at one point, or a name used twice: left out",
            );
            continue;
        }
        let id = format!("M{}", ctx.model.frames.len() + 1);
        let nodes = [ctx.model.nodes[i].id.clone(), ctx.model.nodes[j].id.clone()];
        let frame: Frame =
            serde_json::from_value(json!({ "id": id, "type": "frame", "nodes": nodes }))
                .expect("a frame");
        ctx.report.names.push(Name {
            kind: "frame".into(),
            id,
            label: f.name.clone(),
            story: None,
        });
        ctx.geo
            .frames
            .insert(f.name.clone(), ctx.model.frames.len());
        ctx.model.frames.push(frame);
    }
    let areas = std::mem::take(&mut ctx.geo.raw_areas);
    for a in &areas {
        let nodes: Option<Vec<Id>> = a
            .points
            .iter()
            .map(|p| {
                ctx.geo
                    .points
                    .get(p)
                    .map(|&k| ctx.model.nodes[k].id.clone())
            })
            .collect();
        let Some(nodes) = nodes.filter(|n| n.len() >= 3) else {
            ctx.report.unknown(
                a.line,
                "value",
                &a.table,
                "",
                "",
                &a.name,
                "an area needs three or more corners at points the file defines: left out",
            );
            continue;
        };
        let id = format!("A{}", ctx.model.areas.len() + 1);
        let area: Area =
            serde_json::from_value(json!({ "id": id, "nodes": nodes })).expect("an area");
        ctx.report.names.push(Name {
            kind: "area".into(),
            id,
            label: a.name.clone(),
            story: None,
        });
        ctx.geo.areas.insert(a.name.clone(), ctx.model.areas.len());
        ctx.model.areas.push(area);
    }
}

/// The object a row names (`UniqueName`): its index, or the row is reported and taken whole.
pub(super) fn object_of(ctx: &mut Ctx, row: &mut RowReader, kind: &'static str) -> Option<usize> {
    let name = unique_name(row).unwrap_or("").to_string();
    let found = match kind {
        "point" => ctx.geo.points.get(&name),
        "frame" => ctx.geo.frames.get(&name),
        _ => ctx.geo.areas.get(&name),
    }
    .copied();
    if found.is_none() {
        ctx.missing(row, "UniqueName", &name, kind);
        row.take_all();
    }
    found
}

/// Whether an area is a floor by OSAB's angle limit (it slopes less than the beam/floor limit), from its
/// corners.
pub(super) fn is_floor(ctx: &Ctx, area: usize) -> bool {
    let nodes: HashMap<&Id, &Node> = ctx.model.nodes.iter().map(|n| (&n.id, n)).collect();
    let pts: Vec<[f64; 3]> = ctx.model.areas[area]
        .nodes
        .iter()
        .filter_map(|id| nodes.get(id).map(|n| [n.x, n.y, n.z]))
        .collect();
    flat(
        &pts,
        ctx.model.angle_limits.map(|a| a.beam_floor).unwrap_or(20.0),
    )
}

/// An area whose plane slopes less than `limit` degrees: a floor (the export uses the same test).
pub(super) fn flat(pts: &[[f64; 3]], limit: f64) -> bool {
    // Newell's normal.
    let mut n = [0.0; 3];
    for k in 0..pts.len() {
        let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len == 0.0 {
        return true;
    }
    let slope = (n[2].abs() / len).clamp(-1.0, 1.0).acos().to_degrees();
    slope < limit
}

/// The index of a joint in `model.nodes` (joints are named 1, 2, ... in that order).
pub(super) fn node_index(id: &Id) -> usize {
    id.0.parse::<usize>().map(|n| n - 1).unwrap_or(usize::MAX)
}

/// The vector from end i to end j of a frame, and its length.
pub(super) fn frame_delta(ctx: &Ctx, frame: usize) -> ([f64; 3], f64) {
    let [a, b] = &ctx.model.frames[frame].nodes;
    match (
        ctx.model.nodes.get(node_index(a)),
        ctx.model.nodes.get(node_index(b)),
    ) {
        (Some(a), Some(b)) => {
            let d = [b.x - a.x, b.y - a.y, b.z - a.z];
            let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            (d, len)
        }
        _ => ([0.0; 3], 0.0),
    }
}

/// The unit normal of an area (Newell's vector over its corner joints).
pub(super) fn area_normal(ctx: &Ctx, area: usize) -> [f64; 3] {
    let pts: Vec<[f64; 3]> = ctx.model.areas[area]
        .nodes
        .iter()
        .filter_map(|id| ctx.model.nodes.get(node_index(id)))
        .map(|n| [n.x, n.y, n.z])
        .collect();
    if pts.len() < 3 {
        return [0.0, 0.0, 1.0];
    }
    let mut n = [0.0; 3];
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if l > 0.0 {
        [n[0] / l, n[1] / l, n[2] / l]
    } else {
        [0.0, 0.0, 1.0]
    }
}
