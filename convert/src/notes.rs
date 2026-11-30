//! Checks of a model read or written that only add notes to the report; the model is not changed.

use std::collections::{HashMap, HashSet};

use osab_solver::{Id, Model};

use crate::report::Report;

/// Below this part of the joining distance (1 micrometre) two edges are aligned.
const ALIGNED: f64 = 1e-3;

/// A loaded null line along floor edges (both ends of each edge within the joining distance of the line, 1 mm)
/// that are misaligned with each other by more than a micrometre: OSAB spreads the line's load along it, but the
/// program that wrote the file was seen to carry such a load unevenly (much of it on single joints) where the
/// edges along the line are turned against each other by a hair; with the edges aligned, also when the line itself
/// is off them, it spreads the load as OSAB does (SOURCES). One note lists the lines, the largest misalignment and
/// the areas; nothing is snapped.
pub(crate) fn misaligned_null_lines(m: &Model, report: &mut Report) {
    let loaded: HashSet<&Id> = m
        .load_patterns
        .iter()
        .flat_map(|p| &p.frame_loads)
        .chain(m.load_cases.iter().flat_map(|c| &c.frame_loads))
        .map(|l| l.frame())
        .collect();
    if loaded.is_empty() {
        return;
    }
    let pos: HashMap<&Id, [f64; 3]> = m.nodes.iter().map(|n| (&n.id, [n.x, n.y, n.z])).collect();
    let join = m.units.frame_join();
    let mut found = Vec::new();
    for f in m
        .frames
        .iter()
        .filter(|f| f.is_null() && loaded.contains(&f.id))
    {
        let (Some(&a), Some(&b)) = (pos.get(&f.nodes[0]), pos.get(&f.nodes[1])) else {
            continue;
        };
        if dist(a, b) <= join {
            continue;
        }
        // The floor edges along the line, with their area.
        let mut edges: Vec<([f64; 3], [f64; 3], usize)> = Vec::new();
        for (k, ar) in m.areas.iter().enumerate().filter(|(_, ar)| !ar.is_null()) {
            let pts: Vec<[f64; 3]> = ar
                .nodes
                .iter()
                .filter_map(|n| pos.get(n).copied())
                .collect();
            for i in 0..pts.len() {
                let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
                let ((dp, tp), (dq, tq)) = (off_line(p, a, b), off_line(q, a, b));
                let overlap = tp.max(tq).min(dist(a, b)) - tp.min(tq).max(0.0);
                if dp < join && dq < join && overlap > join {
                    edges.push((p, q, k));
                }
            }
        }
        // How far each edge's ends lie off another edge's line.
        let (mut worst, mut areas) = (0.0_f64, Vec::new());
        for (i, e) in edges.iter().enumerate() {
            for g in &edges[i + 1..] {
                let off = [
                    off_line(g.0, e.0, e.1).0,
                    off_line(g.1, e.0, e.1).0,
                    off_line(e.0, g.0, g.1).0,
                    off_line(e.1, g.0, g.1).0,
                ]
                .into_iter()
                .fold(0.0, f64::max);
                if off > ALIGNED * join {
                    worst = worst.max(off);
                    areas.extend([e.2, g.2]);
                }
            }
        }
        if worst > 0.0 {
            areas.sort_unstable();
            areas.dedup();
            let names: Vec<&str> = areas.iter().map(|&k| m.areas[k].id.0.as_str()).collect();
            found.push(format!(
                "{} ({} {}; areas {})",
                f.id.0,
                crate::text::format_number(round(worst)),
                m.units.length,
                names.join(", ")
            ));
        }
    }
    if !found.is_empty() {
        report.note(format!(
            "loaded null lines along floor edges misaligned with each other by less than the joining distance \
             (1 mm): {}. OSAB spreads each line's load along it; the program that wrote the file may carry it \
             unevenly there (aligned edges avoid the difference)",
            found.join("; ")
        ));
    }
}

/// What the slab program does with walls otherwise than OSAB (measured 2026-11-25 by its own analysis tables;
/// docs/SOURCES.md), for a SAFE text model read or written:
/// - a Membrane floor's share of load on a wall's top edge goes to the edge's two end joints only, where OSAB
///   spreads it along the wall top (the totals agree; the results near the wall differ);
/// - a wall meshed to a size is cut along its height into the nearest whole number of rows (`height / size`
///   rounded, at least one), where OSAB rounds up: a wall whose two counts differ is meshed otherwise.
///
/// One note each, naming the walls; nothing is changed.
pub(crate) fn safe_walls(m: &Model, report: &mut Report) {
    use osab_solver::model::{AreaMesh, AreaMeshWord, MeshSetting, ShellType};
    let pos: HashMap<&Id, [f64; 3]> = m.nodes.iter().map(|n| (&n.id, [n.x, n.y, n.z])).collect();
    let join = m.units.frame_join();
    let section = |a: &osab_solver::model::Area| m.area_section(&a.section);
    let corners = |a: &osab_solver::model::Area| -> Vec<[f64; 3]> {
        a.nodes.iter().filter_map(|n| pos.get(n).copied()).collect()
    };
    // A wall: an area standing upright (its corners span a height and lie in one vertical plane).
    let upright = |p: &[[f64; 3]]| {
        let (lo, hi) = p
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), q| (l.min(q[2]), h.max(q[2])));
        if p.len() < 3 || hi - lo <= join {
            return None;
        }
        let a = p[0];
        let b = *p.iter().find(|q| (q[0] - a[0]).hypot(q[1] - a[1]) > join)?;
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = dx.hypot(dy);
        let flat = p
            .iter()
            .all(|q| ((q[0] - a[0]) * dy - (q[1] - a[1]) * dx).abs() / len <= join);
        flat.then_some((lo, hi))
    };
    let mut fed = Vec::new();
    let mut rows = Vec::new();
    let size = match &m.mesh {
        Some(MeshSetting::Auto(s)) => Some(s.wall_size.unwrap_or(1.25 / m.units.metres())),
        _ => None,
    };
    for w in m.areas.iter().filter(|a| !a.opening && !a.is_null()) {
        let p = corners(w);
        let Some((lo, hi)) = upright(&p) else {
            continue;
        };
        // The top edge: the corners at the top.
        let top: Vec<[f64; 3]> = p
            .iter()
            .copied()
            .filter(|q| (q[2] - hi).abs() <= join)
            .collect();
        if top.len() >= 2 && dist(top[0], top[1]) > join {
            let (a, b) = (top[0], top[1]);
            let on_floor = m.areas.iter().any(|f| {
                let membrane = section(f).is_some_and(|s| s.kind == ShellType::Membrane);
                let q = corners(f);
                membrane
                    && upright(&q).is_none()
                    && (0..q.len()).any(|i| {
                        let (c, d) = (q[i], q[(i + 1) % q.len()]);
                        let ((dc, tc), (dd, td)) = (off_line(c, a, b), off_line(d, a, b));
                        let overlap = tc.max(td).min(dist(a, b)) - tc.min(td).max(0.0);
                        dc <= join && dd <= join && overlap > join
                    })
            });
            if on_floor {
                fed.push(w.id.0.clone());
            }
        }
        let s = match (&w.mesh, size) {
            (Some(AreaMesh::Size { size }), _) => Some(*size),
            (Some(AreaMesh::Word(AreaMeshWord::None)), _) => None,
            (None, s) => s,
        };
        if let Some(s) = s.filter(|s| *s > 0.0) {
            let n = (hi - lo) / s;
            let (ours, theirs) = ((n - 1e-9).ceil().max(1.0), n.round().max(1.0));
            if ours != theirs {
                rows.push(format!(
                    "{} ({} rows, that program {})",
                    w.id.0, ours, theirs
                ));
            }
        }
    }
    if !fed.is_empty() {
        report.note(format!(
            "walls under a Membrane floor's edge ({}): the program that writes SAFE text puts the floor's share on a wall at the two \
             ends of its top edge, OSAB spreads it along the wall top (totals equal, results near the walls \
             differ)",
            fed.join(", ")
        ));
    }
    if !rows.is_empty() {
        report.note(format!(
            "walls the program that writes SAFE text meshes into another number of rows along their height (it rounds the height over \
             the mesh size to the nearest whole number, OSAB rounds up): {}",
            rows.join(", ")
        ));
    }
}

/// Distance of `p` from the line through `a` and `b` (not the same point), and its position along it from `a`.
fn off_line(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> (f64, f64) {
    let len = dist(a, b);
    let u = [
        (b[0] - a[0]) / len,
        (b[1] - a[1]) / len,
        (b[2] - a[2]) / len,
    ];
    let w = [p[0] - a[0], p[1] - a[1], p[2] - a[2]];
    let t = w[0] * u[0] + w[1] * u[1] + w[2] * u[2];
    let o = [w[0] - u[0] * t, w[1] - u[1] * t, w[2] - u[2] * t];
    ((o[0] * o[0] + o[1] * o[1] + o[2] * o[2]).sqrt(), t)
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt()
}

/// Three significant digits: the note shows the size, not the exact figure.
fn round(v: f64) -> f64 {
    let p = 10f64.powi(2 - v.abs().log10().floor() as i32);
    (v * p).round() / p
}
