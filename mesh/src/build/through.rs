//! Walls that pass through a floor (or through another wall) without being connected to it. An area is cut at the lines
//! and joints in its own plane only: where two areas cross and neither has an edge, a frame or joints along the
//! crossing, their elements pass each other and carry nothing from one to the other. A note of the run names them. Seen
//! from the finished analysis model; the mesh is not changed.

use std::collections::{HashMap, HashSet};

use osab_solver::axes::{self, Vec3};
use osab_solver::model::{coords, Area, Id, Model};
use osab_solver::results::Meshed;

use super::elements::body_of;
use crate::boxes::{self, Boxes};
use crate::geom::dist3;

/// How many crossings the note names.
const NAMED: usize = 10;

type Spans = Vec<[f64; 2]>;

/// A drawn area: its corners, and its plane's unit normal.
struct Drawn<'a> {
    area: &'a Area,
    corners: Vec<Vec3>,
    normal: Vec3,
}

/// The spans sorted and joined where they touch.
fn joined(mut spans: Spans, tol: f64) -> Spans {
    spans.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut out: Spans = Vec::new();
    for s in spans {
        match out.last_mut() {
            Some(l) if s[0] <= l[1] + tol => l[1] = l[1].max(s[1]),
            _ => out.push(s),
        }
    }
    out
}

/// What both lists of spans cover.
fn both(a: &Spans, b: &Spans) -> Spans {
    let mut out: Spans = Vec::new();
    for s in a {
        for t in b {
            let c = [s[0].max(t[0]), s[1].min(t[1])];
            if c[0] < c[1] {
                out.push(c);
            }
        }
    }
    out
}

fn normal(p: &[Vec3]) -> Option<Vec3> {
    let mut n = [0.0; 3];
    for k in 1..p.len().saturating_sub(1) {
        n = axes::add(
            n,
            axes::cross(axes::sub(p[k], p[0]), axes::sub(p[k + 1], p[0])),
        );
    }
    let len = axes::dot(n, n).sqrt();
    (len > 0.0).then(|| axes::scale(n, 1.0 / len))
}

/// The line where an area crosses another one, and what its elements have there.
#[derive(Default)]
struct Along {
    /// Stretches of the line with elements on its one and on its other side.
    side: [Spans; 2],
    /// Element edges on the line.
    edges: Spans,
    /// The joints of the elements, on the line or beside it.
    joints: HashSet<usize>,
}

/// The note on the areas that pass through another one without being connected to it, if there are any.
pub(super) fn note(drawn: &Model, meshed: &Meshed) -> Option<String> {
    let m = &meshed.model;
    let tol = m.units.frame_join();
    let place: HashMap<&Id, Vec3> = drawn.nodes.iter().map(|n| (&n.id, coords(n))).collect();
    let areas: Vec<Drawn> = (drawn.areas.iter())
        .filter(|a| !a.opening && !a.is_null())
        .filter_map(|area| {
            let corners: Option<Vec<Vec3>> =
                area.nodes.iter().map(|n| place.get(n).copied()).collect();
            let corners = corners?;
            let normal = normal(&corners)?;
            // A warped area has no plane to cross.
            let flat = corners
                .iter()
                .all(|p| axes::dot(axes::sub(*p, corners[0]), normal).abs() <= tol);
            flat.then_some(Drawn {
                area,
                corners,
                normal,
            })
        })
        .collect();
    // An area passes through another one only with corners on both sides of its plane.
    let passes = |a: &Drawn, b: &Drawn| {
        let off = |p: &Vec3| axes::dot(axes::sub(*p, b.corners[0]), b.normal);
        a.corners.iter().any(|p| off(p) > tol) && a.corners.iter().any(|p| off(p) < -tol)
    };
    let around = Boxes::new(
        (areas.iter())
            .map(|a| boxes::around(a.corners.iter().copied(), 0.0))
            .collect(),
    );
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for i in 0..areas.len() {
        pairs.extend(
            (around.near(i).into_iter())
                .filter(|&j| j > i && passes(&areas[i], &areas[j]) && passes(&areas[j], &areas[i]))
                .map(|j| (i, j)),
        );
    }
    if pairs.is_empty() {
        return None;
    }

    let at: Vec<Vec3> = m.nodes.iter().map(coords).collect();
    let index: HashMap<&Id, usize> = (m.nodes.iter().enumerate())
        .map(|(i, n)| (&n.id, i))
        .collect();
    let parent: HashMap<&Id, &Id> = (meshed.info.shells.iter())
        .map(|e| (&e.id, &e.parent))
        .collect();
    let mut elements: HashMap<&Id, Vec<Vec<usize>>> = HashMap::new();
    for e in m.areas.iter().filter(|a| !a.opening && !a.is_null()) {
        let of = *parent.get(&e.id).unwrap_or(&&e.id);
        elements.entry(of).or_default().push(
            (e.nodes.iter())
                .filter_map(|n| index.get(n).copied())
                .collect(),
        );
    }
    // Joints that act together: linked ones, and a joint tied to an edge with the edge's ends.
    let mut body: Vec<usize> = (0..at.len()).collect();
    let ties = (m.edge_constraints.iter())
        .flat_map(|c| [[&c.node, &c.edge[0]], [&c.node, &c.edge[1]]])
        .chain(m.links.iter().map(|l| [&l.nodes[0], &l.nodes[1]]));
    for [a, b] in ties {
        if let (Some(&a), Some(&b)) = (index.get(a), index.get(b)) {
            let (a, b) = (body_of(&mut body, a), body_of(&mut body, b));
            body[a] = b;
        }
    }

    let along = |a: &Drawn, origin: Vec3, dir: Vec3| -> Along {
        let across = axes::cross(a.normal, dir);
        let mut out = Along::default();
        for e in elements.get(&a.area.id).into_iter().flatten() {
            let q: Vec<[f64; 2]> = (e.iter())
                .map(|&i| axes::sub(at[i], origin))
                .map(|p| [axes::dot(p, dir), axes::dot(p, across)])
                .collect();
            let over = q.iter().any(|p| p[1] > tol);
            let under = q.iter().any(|p| p[1] < -tol);
            if q.iter().all(|p| p[1].abs() > tol) && over != under {
                continue;
            }
            out.joints.extend(e);
            let mut reach = [f64::INFINITY, f64::NEG_INFINITY];
            let mut meet = |t: f64| reach = [reach[0].min(t), reach[1].max(t)];
            for k in 0..q.len() {
                let (p, r) = (q[k], q[(k + 1) % q.len()]);
                if p[1].abs() <= tol {
                    meet(p[0]);
                    if r[1].abs() <= tol {
                        out.edges.push([p[0].min(r[0]), p[0].max(r[0])]);
                    }
                } else if r[1].abs() > tol && (p[1] > 0.0) != (r[1] > 0.0) {
                    meet(p[0] + (r[0] - p[0]) * p[1] / (p[1] - r[1]));
                }
            }
            if reach[1] - reach[0] > tol {
                for (side, on) in out.side.iter_mut().zip([over, under]) {
                    if on {
                        side.push(reach);
                    }
                }
            }
        }
        out.side = out.side.map(|s| joined(s, tol));
        out.edges = joined(std::mem::take(&mut out.edges), tol);
        out
    };

    // The crossings that are not connected: the area that passes through, the other, and the crossing's middle.
    let mut found: Vec<(usize, usize, Vec3, bool)> = Vec::new();
    for (i, j) in pairs {
        let (a, b) = (&areas[i], &areas[j]);
        let dir = axes::cross(a.normal, b.normal);
        let len2 = axes::dot(dir, dir);
        if len2 < 1e-12 {
            continue;
        }
        // A point of both planes, near the first area.
        let da = axes::dot(axes::sub(b.corners[0], a.corners[0]), b.normal);
        let into = axes::cross(dir, a.normal);
        let origin = axes::add(
            a.corners[0],
            axes::scale(into, da / axes::dot(into, b.normal)),
        );
        let dir = axes::scale(dir, 1.0 / len2.sqrt());
        let (x, y) = (along(a, origin, dir), along(b, origin, dir));
        // Where both go on, on both sides of the line: an area that ends there is not one that passes through.
        let crossing = both(&both(&x.side[0], &x.side[1]), &both(&y.side[0], &y.side[1]));
        let long: f64 = crossing.iter().map(|s| s[1] - s[0]).sum();
        if long <= 2.0 * tol {
            continue;
        }
        // Where they are connected: element edges of both, between joints that belong to both or are tied.
        let on_line = |i: usize| {
            let p = axes::sub(at[i], origin);
            let t = axes::dot(p, dir);
            (dist3(p, axes::scale(dir, t)) <= tol).then_some(t)
        };
        let mut firm: Vec<f64> = Vec::new();
        for &p in &x.joints {
            let Some(t) = on_line(p) else { continue };
            let one = body_of(&mut body, p);
            let shared = y.joints.contains(&p)
                || (y.joints.iter())
                    .any(|&q| dist3(at[p], at[q]) <= tol && body_of(&mut body, q) == one);
            if shared {
                firm.push(t);
            }
        }
        let edge_ties = (m.edge_constraints.iter()).filter_map(|c| {
            let [n, e, f] = [&c.node, &c.edge[0], &c.edge[1]].map(|n| index.get(n));
            Some([*n?, *e?, *f?])
        });
        for [n, e, f] in edge_ties {
            let ends = |s: &Along| s.joints.contains(&e) && s.joints.contains(&f);
            if (x.joints.contains(&n) && ends(&y)) || (y.joints.contains(&n) && ends(&x)) {
                firm.extend(on_line(n));
            }
        }
        firm.sort_by(f64::total_cmp);
        let edges = both(&x.edges, &y.edges);
        let held: Spans = (firm.windows(2))
            .map(|w| [w[0], w[1]])
            .filter(|w| {
                edges
                    .iter()
                    .any(|e| e[0] <= w[0] + tol && w[1] <= e[1] + tol)
            })
            .collect();
        let held: f64 = both(&crossing, &joined(held, tol))
            .iter()
            .map(|s| s[1] - s[0])
            .sum();
        if long - held <= (0.05 * long).max(4.0 * tol) {
            continue;
        }
        let wall = |d: &Drawn| {
            let slope = d.normal[2].abs().clamp(0.0, 1.0).acos().to_degrees();
            slope >= drawn.wall_slope() - 1e-9
        };
        // Named from the wall when only one of them is a wall.
        let (i, j) = if wall(b) && !wall(a) { (j, i) } else { (i, j) };
        let floor = !wall(&areas[j]);
        let middle = 0.5 * (crossing[0][0] + crossing[crossing.len() - 1][1]);
        found.push((
            i,
            j,
            axes::add(origin, axes::scale(dir, middle)),
            floor && wall(&areas[i]),
        ));
    }
    if found.is_empty() {
        return None;
    }
    let names: Vec<String> = (found.iter().take(NAMED))
        .map(|&(i, j, p, wall_in_floor)| {
            let (a, b) = (&areas[i].area.id, &areas[j].area.id);
            let story = (drawn.stories.iter()).find(|s| (s.z - p[2]).abs() <= 10.0 * tol);
            let at = match story {
                Some(s) if wall_in_floor => format!(" at {}", s.id),
                _ => String::new(),
            };
            if wall_in_floor {
                format!("wall {a} through floor {b}{at}")
            } else {
                format!("area {a} through area {b}")
            }
        })
        .collect();
    let more = match found.len().saturating_sub(NAMED) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    Some(format!(
        "Warning: areas pass through each other without being connected, so nothing is carried from one to the other there: {}{more}. Divide the wall (or one of the two areas) where they cross",
        names.join(", ")
    ))
}
