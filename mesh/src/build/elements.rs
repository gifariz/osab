//! The elements of every area (mapped grids, rectangular cells, the quad-dominant mesh, Membrane panels), the
//! merge of mesh points closer than the joining distance, and the removal of flat triangles.

use std::collections::{HashMap, HashSet};

use osab_solver::axes::Vec3;
use osab_solver::model::{coords, Id, LinkKind, Model};
use osab_solver::Error;

use super::{invalid, meshing, Build, Host, Kind};
use crate::boxes;
use crate::geom::{self, P2};
use crate::mapped;
use crate::points::Points;
use crate::rect;
use crate::tri;

/// Elements of every area: (host, corner point ids counterclockwise in its plane).
pub(super) fn elements(build: &mut Build<'_>) -> Result<(), Error> {
    let (obj, xyz, node_index, tol) = (build.obj, &build.xyz, &build.node_index, build.tol);
    let (hosts, faces, seg_pts) = (&build.hosts, &build.faces, &build.seg_pts);
    let (active_boxes, active_list) = (&build.active_boxes, &build.active_list);
    let (elems, panel_loops, long_edges) = (
        &mut build.elems,
        &mut build.panel_loops,
        &mut build.long_edges,
    );
    let (points, clock) = (&mut build.points, &mut build.clock);
    let in_plane = |h: &Host, p: Vec3| h.plane.offset(p) <= tol;
    let chain = |a: usize, b: usize| -> Vec<usize> {
        if a < b {
            seg_pts[&(a, b)].clone()
        } else {
            let mut v = seg_pts[&(b, a)].clone();
            v.reverse();
            v
        }
    };
    let expand = |c: &[usize]| -> Vec<usize> {
        let mut out = Vec::new();
        for k in 0..c.len() {
            let (a, b) = (c[k], c[(k + 1) % c.len()]);
            if a == b {
                continue;
            }
            let ch = chain(a, b);
            out.extend_from_slice(&ch[..ch.len() - 1]);
        }
        out
    };
    // Elements of every area: (host, corner point ids counterclockwise in its plane).
    for (hi, h) in hosts.iter().enumerate() {
        if h.kind == Kind::None {
            let a = &obj.areas[h.index];
            let ids: Vec<usize> = a
                .nodes
                .iter()
                .map(|id| points.find(xyz[node_index[id]]).unwrap())
                .collect();
            if h.membrane_floor {
                panel_loops.push((hi, ids.clone()));
            }
            elems.push((hi, ids, vec![hi]));
        }
    }
    for f in faces {
        let h = &hosts[f.host];
        let outer = expand(&f.outer);
        let holes: Vec<Vec<usize>> = f.holes.iter().map(|c| expand(c)).collect();
        let to2 = |i: usize| h.plane.to2(points.xyz[i]);
        let outer2: Vec<P2> = outer.iter().map(|&i| to2(i)).collect();
        let holes2: Vec<Vec<P2>> = holes
            .iter()
            .map(|c| c.iter().map(|&i| to2(i)).collect())
            .collect();
        let strictly_inside = |q: P2| {
            geom::inside(q, &outer2, -tol)
                && (0..outer2.len())
                    .all(|k| geom::seg_dist(q, outer2[k], outer2[(k + 1) % outer2.len()]) > tol)
                && holes2.iter().all(|hh| !geom::inside(q, hh, tol))
        };
        // Joints with something attached (a column, a support) inside the face must be mesh joints.
        let face_box = boxes::around(outer.iter().map(|&i| points.xyz[i]), 2.0 * tol);
        let mut inner: Vec<usize> = active_boxes
            .meeting(&face_box)
            .into_iter()
            .map(|k| active_list[k])
            .filter(|&j| in_plane(h, xyz[j]) && strictly_inside(h.plane.to2(xyz[j])))
            .collect();
        inner.sort_unstable();
        let distinct = outer.iter().collect::<HashSet<_>>().len() == outer.len();
        // Rectangular floors: every cell is one element; joints of finer cells next to it that lie on its
        // sides hang on them (edge constraints).
        if h.kind == Kind::Rectangular
            && !h.wall
            && holes.is_empty()
            && distinct
            && inner.is_empty()
        {
            let loop2: Vec<P2> = outer.iter().map(|&i| to2(i)).collect();
            // A joint on a cell's side by the distance the arrangement takes for on it is no corner of the cell.
            let c = mapped::corners_off_sides(&loop2, 1e-6, tol);
            let n = loop2.len();
            let convex = c.iter().all(|&k| {
                let a = geom::sub(loop2[k], loop2[(k + n - 1) % n]);
                let b = geom::sub(loop2[(k + 1) % n], loop2[k]);
                geom::cross(a, b) > 0.0
            });
            if (c.len() == 3 || c.len() == 4) && convex {
                elems.push((
                    f.host,
                    c.iter().map(|&k| outer[k]).collect(),
                    f.cover.clone(),
                ));
                continue;
            }
            // A cell with a corner cut off by a skew line: two quads.
            let corners: Vec<P2> = c.iter().map(|&k| loop2[k]).collect();
            if let Some(parts) = convex
                .then(|| rect::split_cut_corner(&corners, tol))
                .flatten()
            {
                for part in parts {
                    let ids: Vec<usize> = part
                        .iter()
                        .map(
                            |q| match corners.iter().position(|r| geom::dist(*q, *r) <= tol) {
                                Some(k) => outer[c[k]],
                                None => points.add(h.plane.to3(*q)),
                            },
                        )
                        .collect();
                    elems.push((f.host, ids, f.cover.clone()));
                }
                continue;
            }
        }
        if holes.is_empty() && distinct && inner.is_empty() {
            let loop2: Vec<P2> = outer.iter().map(|&i| to2(i)).collect();
            if let Some((pts2, quads)) = mapped::mapped(&loop2, tol) {
                let ids: Vec<usize> = (0..pts2.len())
                    .map(|k| {
                        if k < outer.len() {
                            outer[k]
                        } else {
                            points.add(h.plane.to3(pts2[k]))
                        }
                    })
                    .collect();
                for q in quads {
                    elems.push((f.host, q.iter().map(|&k| ids[k]).collect(), f.cover.clone()));
                }
                continue;
            }
        }
        // Quad-dominant mesh: the face's points, edges and the active joints strictly inside it.
        let mut local: Vec<usize> = Vec::new();
        let mut at: HashMap<usize, usize> = HashMap::new();
        let mut idx = |g: usize, local: &mut Vec<usize>| -> usize {
            *at.entry(g).or_insert_with(|| {
                local.push(g);
                local.len() - 1
            })
        };
        let mut edges: Vec<[usize; 2]> = Vec::new();
        for c in std::iter::once(&outer).chain(holes.iter()) {
            for k in 0..c.len() {
                let (a, b) = (idx(c[k], &mut local), idx(c[(k + 1) % c.len()], &mut local));
                if a != b
                    && !edges
                        .iter()
                        .any(|e| (e[0] == a && e[1] == b) || (e[0] == b && e[1] == a))
                {
                    edges.push([a, b]);
                }
            }
        }
        for j in inner {
            let g = points.find(xyz[j]).unwrap();
            idx(g, &mut local);
        }
        let pts2: Vec<P2> = local.iter().map(|&g| to2(g)).collect();
        let out = match tri::mesh(&tri::Input {
            pts: pts2,
            fixed_edges: edges,
            outer: &outer2,
            holes: &holes2,
            h: h.h,
            origin: h.corners[0],
            hot: &h.hot,
        }) {
            Ok(out) => out,
            // A strip between two lines that nearly meet, its two sides one line now that points this near are one:
            // it has no area, and the faces beside it share the line's points.
            Err(_) if holes.is_empty() && mean_width(&outer2) <= tol => continue,
            Err(e) => return Err(invalid(format!("area {}: {e}", obj.areas[h.index].id))),
        };
        if let Some((len, at)) = out.long_edge {
            let q = h.plane.to3(at);
            long_edges.push(format!(
                "{} ({:.2} x the size near x {:.3}, y {:.3}, z {:.3})",
                obj.areas[h.index].id,
                len / h.h,
                q[0],
                q[1],
                q[2]
            ));
        }
        let ids: Vec<usize> = (0..out.pts.len())
            .map(|k| {
                if k < local.len() {
                    local[k]
                } else {
                    points.add(h.plane.to3(out.pts[k]))
                }
            })
            .collect();
        for e in out.elems {
            elems.push((f.host, e.iter().map(|&k| ids[k]).collect(), f.cover.clone()));
        }
    }

    clock.lap("mesh: elements of every area");
    Ok(())
}

/// The mean width of a long thin face: its area over half its perimeter.
fn mean_width(outer: &[P2]) -> f64 {
    let n = outer.len();
    let round: f64 = (0..n)
        .map(|k| geom::dist(outer[k], outer[(k + 1) % n]))
        .sum();
    2.0 * geom::area(outer).abs() / round.max(f64::MIN_POSITIVE)
}

/// The notes on the elements; mesh points closer than the joining distance merged (object joints tied rigidly);
/// flat triangles left out.
pub(super) fn close_points(build: &mut Build<'_>) {
    let (obj, xyz, node_index, tol, join) = (
        build.obj,
        &build.xyz,
        &build.node_index,
        build.tol,
        build.join,
    );
    let (hosts, frame_boxes) = (&build.hosts, &build.frame_boxes);
    let mut elems = std::mem::take(&mut build.elems);
    let mut panel_loops = std::mem::take(&mut build.panel_loops);
    let (triangled, not_joined, long_edges) = (
        &mut build.triangled,
        &mut build.not_joined,
        &build.long_edges,
    );
    let (points, notes) = (&mut build.points, &mut build.notes);
    element_notes(long_edges, not_joined, triangled, notes);
    // Mesh points closer than the joining distance (1 mm) along an element's edge are one point: a strip of
    // elements a fraction of a millimetre wide (two floors' edges that nearly meet) is about 1e10 times
    // stiffer than its neighbours and costs the solution most of its digits. A point the mesh step made is
    // merged into the other; two object joints stay apart. The point kept is an object joint, else one on a
    // frame (so the frame is still split there), else the lower one. An element left with fewer than three
    // corners goes.
    let on_frame = |p: Vec3| -> bool {
        frame_boxes.meeting(&[p; 2]).into_iter().any(|fi| {
            let f = &obj.frames[fi];
            !f.is_null() && meshing(f) && {
                let (a, b) = (xyz[node_index[&f.nodes[0]]], xyz[node_index[&f.nodes[1]]]);
                geom::on_segment3(p, a, b, tol).is_some_and(|t| (-1e-9..=1.0 + 1e-9).contains(&t))
            }
        })
    };
    let close = close_pairs(&elems, points, join);
    let one_point = &build.one_point;
    let of_elements: HashSet<usize> = if one_point.is_empty() {
        HashSet::new()
    } else {
        elems.iter().flat_map(|(_, e, _)| e).copied().collect()
    };
    // Whether an element stands on this drawn joint's point.
    let under_areas: HashSet<usize> = (one_point.iter().map(|&(first, _)| first))
        .filter(|&j| {
            points
                .find(xyz[j])
                .is_some_and(|p| of_elements.contains(&p))
        })
        .collect();
    // Two object joints both stay: the elements use one, and the other is tied to it by a rigid link (an
    // exact constraint, no stiff numbers), so whatever else meets it (frames, supports, loads) still acts on
    // the floor. Not where both rigid bodies have a support (a rigid body takes restraints at several joints only
    // when one joint's hold all the others', so such joints are not tied).
    let restrained = restrained_joints(obj);
    // Rigid bodies among object joints so far (a new tie must not close a loop).
    let mut body = rigid_bodies(obj);
    // The rigid bodies (by their roots) with a supported joint.
    let mut supported_body: HashSet<usize> = HashSet::new();
    for &x in &restrained {
        supported_body.insert(body_of(&mut body, x));
    }
    let mut ties = tie_one_point(
        one_point,
        obj,
        &under_areas,
        &mut body,
        &mut supported_body,
        notes,
    );
    let (tied_to, along_edges, merged, mut joints_close) =
        merge_close_points(close, obj, points, &mut body, &mut supported_body, on_frame);
    if merged > 0 || !tied_to.is_empty() {
        let dropped = remap_elements(&mut elems, &mut panel_loops, points, &tied_to);
        // A quad whose corner moved may no longer be convex (or has a corner of almost 180 degrees): two
        // triangles, cut from its largest corner.
        split_bent_quads(&mut elems, &mut panel_loops, points, hosts);
        notes.push(format!(
            "Mesh points closer than the joining distance merged ({merged} mesh points, {} joint pairs tied rigidly; {dropped} sliver element(s) removed with their load): edges of areas a fraction of a millimetre apart",
            along_edges.len()
        ));
    }
    ties.extend(along_edges);
    // A triangle whose corners lie in one line (three mesh points on one straight edge, where a cell of a
    // rectangular grid meets a slanted edge with a neighbour's point on it) has no area: it goes, and the point
    // on its line is tied to the edge of the element beside it (joints tied to area edges, below).
    let flat_areas = drop_flat_triangles(&mut elems, &mut panel_loops, points, hosts, notes);
    if !joints_close.is_empty() {
        joints_close.sort();
        joints_close.dedup();
        notes.push(format!(
            "Supported joints closer than the joining distance on an element's edge (kept apart; a very short element there costs digits): {}",
            joints_close.join(", ")
        ));
    }
    build.elems = elems;
    build.panel_loops = panel_loops;
    build.body = body;
    build.supported_body = supported_body;
    build.ties = ties;
    build.flat_areas = flat_areas;
}

/// Notes the element step's warnings: long element edges, lines not joined, panels cut into triangles.
fn element_notes(
    long_edges: &[String],
    not_joined: &mut Vec<String>,
    triangled: &mut Vec<String>,
    notes: &mut Vec<String>,
) {
    if !long_edges.is_empty() {
        notes.push(format!(
            "Warning: element edges longer than 1.1 x the maximum mesh size are left in these areas (the mesh could not be divided further there): {}",
            long_edges.join(", ")
        ));
    }
    if !not_joined.is_empty() {
        not_joined.sort();
        not_joined.dedup();
        notes.push(format!(
            "Warning: a wall or beam line inside these areas could not be joined to their mesh (it is not tied to the floor): {}",
            not_joined.join(", ")
        ));
    }
    if !triangled.is_empty() {
        triangled.sort();
        triangled.dedup();
        notes.push(format!(
            "Membrane floors with panels that stay not convex after the cuts at their corners (lines nearly along each other): those panels are triangles: {}",
            triangled.join(", ")
        ));
    }
}

/// The pairs of mesh points (lower first) closer than the joining distance along an element's edge, each once.
fn close_pairs(
    elems: &[(usize, Vec<usize>, Vec<usize>)],
    points: &Points,
    join: f64,
) -> Vec<(usize, usize)> {
    let mut close: Vec<(usize, usize)> = Vec::new();
    for (_, e, _) in elems {
        for k in 0..e.len() {
            let (a, b) = (e[k], e[(k + 1) % e.len()]);
            if a != b && geom::dist3(points.xyz[a], points.xyz[b]) < join {
                close.push((a.min(b), a.max(b)));
            }
        }
    }
    close.sort_unstable();
    close.dedup();
    close
}

/// The object joints (by index) with a support restraining at least one direction.
fn restrained_joints(obj: &Model) -> HashSet<usize> {
    let at: HashMap<&Id, usize> = obj
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (&n.id, i))
        .collect();
    obj.supports
        .iter()
        .filter(|s| s.restraints().is_ok_and(|r| r.iter().any(|x| *x)))
        .filter_map(|s| at.get(&s.node).copied())
        .collect()
}

/// The rigid bodies the model's rigid links make among object joints (parents for `body_of`).
fn rigid_bodies(obj: &Model) -> Vec<usize> {
    let mut body: Vec<usize> = (0..obj.nodes.len()).collect();
    let at: HashMap<&Id, usize> = obj
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (&n.id, i))
        .collect();
    for l in obj.links.iter().filter(|l| l.kind == LinkKind::Rigid) {
        if let (Some(&x), Some(&y)) = (at.get(&l.nodes[0]), at.get(&l.nodes[1])) {
            let (rx, ry) = (body_of(&mut body, x), body_of(&mut body, y));
            body[rx] = ry;
        }
    }
    body
}

/// The point a corner now stands for: mesh points through `points.root`, then a tied joint through `tied_to`.
fn corner(points: &Points, tied_to: &HashMap<usize, usize>, mut i: usize) -> usize {
    loop {
        i = points.root(i);
        match tied_to.get(&i) {
            Some(&j) => i = j,
            None => return i,
        }
    }
}

/// Drawn joints that are one point of the mesh (`one_point`: the first and the other): the elements use the first, and
/// the other is tied to it by a rigid link, so that what stands on it (a column, a support, a load) still acts on them.
/// Not where nothing stands on it, where a link joins the two already, where both rigid bodies have a support, nor at
/// one and the same place, where the solver takes no rigid link.
fn tie_one_point(
    one_point: &[(usize, usize)],
    obj: &Model,
    under_areas: &HashSet<usize>,
    body: &mut [usize],
    supported_body: &mut HashSet<usize>,
    notes: &mut Vec<String>,
) -> Vec<(usize, usize)> {
    if one_point.is_empty() {
        return Vec::new();
    }
    let mut used: HashSet<&Id> = (obj.supports.iter().map(|s| &s.node))
        .chain(obj.springs.iter().map(|s| &s.node))
        .chain(obj.masses.iter().map(|m| &m.node))
        .chain(obj.links.iter().flat_map(|l| &l.nodes))
        .chain(obj.load_sets().flat_map(|c| &c.node_loads).map(|l| &l.node))
        .collect();
    used.extend((obj.frames.iter().filter(|f| !f.is_null())).flat_map(|f| &f.nodes));
    let solid = |a: &&osab_solver::model::Area| !a.is_null() && !a.opening;
    used.extend((obj.areas.iter().filter(solid)).flat_map(|a| &a.nodes));
    let linked: HashSet<[&Id; 2]> = (obj.links.iter())
        .flat_map(|l| [[&l.nodes[0], &l.nodes[1]], [&l.nodes[1], &l.nodes[0]]])
        .collect();
    let holding: HashSet<&Id> = (obj.supports.iter().map(|s| &s.node))
        .chain(obj.springs.iter().map(|s| &s.node))
        .collect();
    let (mut ties, mut left) = (Vec::new(), Vec::new());
    for &(first, other) in one_point {
        let (a, b) = (&obj.nodes[first], &obj.nodes[other]);
        if !used.contains(&b.id) || linked.contains(&[&a.id, &b.id]) {
            continue;
        }
        let (ra, rb) = (body_of(body, first), body_of(body, other));
        if ra == rb {
            continue;
        }
        let both = supported_body.contains(&ra) && supported_body.contains(&rb);
        if both || geom::dist3(coords(a), coords(b)) < 1e-9 {
            // A frame on the other joint is named with everything that lies apart (`apart`).
            if holding.contains(&b.id) && under_areas.contains(&first) {
                left.push(format!("{}/{}", a.id, b.id));
            }
            continue;
        }
        body[rb] = ra;
        if supported_body.contains(&rb) {
            supported_body.insert(ra);
        }
        ties.push((first, other));
    }
    if !left.is_empty() {
        let more = left.len().saturating_sub(20);
        left.truncate(20);
        notes.push(format!(
            "Warning: joints with supports or springs drawn at one place: areas are held by the first of each pair only, make one joint of the two: {}{}",
            left.join(", "),
            if more > 0 { format!(" and {more} more") } else { String::new() }
        ));
    }
    if !ties.is_empty() {
        let shown: Vec<String> = (ties.iter().take(20))
            .map(|&(a, b)| format!("{}/{}", obj.nodes[a].id, obj.nodes[b].id))
            .collect();
        notes.push(format!(
            "Joints drawn so close that they are one point of the mesh tied rigidly: {}{}",
            shown.join(", "),
            if ties.len() > 20 {
                format!(" and {} more", ties.len() - 20)
            } else {
                String::new()
            }
        ));
    }
    ties
}

/// The close pairs merged or tied in turn; returns (tied_to, ties, mesh points merged, supported pairs kept apart).
fn merge_close_points(
    close: Vec<(usize, usize)>,
    obj: &Model,
    points: &mut Points,
    body: &mut [usize],
    supported_body: &mut HashSet<usize>,
    on_frame: impl Fn(Vec3) -> bool,
) -> (
    HashMap<usize, usize>,
    Vec<(usize, usize)>,
    usize,
    Vec<String>,
) {
    // `tied_to`: a mesh point (an object joint) -> the mesh point it is tied to; `ties`: object joint pairs (by
    // index) tied rigidly.
    let mut tied_to: HashMap<usize, usize> = HashMap::new();
    let mut ties: Vec<(usize, usize)> = Vec::new();
    let mut merged = 0usize;
    let mut joints_close: Vec<String> = Vec::new();
    for (a, b) in close {
        let (a, b) = (corner(points, &tied_to, a), corner(points, &tied_to, b));
        if a == b {
            continue;
        }
        let (joint_a, joint_b) = (points.joint[a], points.joint[b]);
        if let (Some(x), Some(y)) = (joint_a, joint_b) {
            let (rx, ry) = (body_of(body, x), body_of(body, y));
            if rx != ry && supported_body.contains(&rx) && supported_body.contains(&ry) {
                joints_close.push(format!("{}/{}", obj.nodes[x].id, obj.nodes[y].id));
                continue;
            }
            if rx != ry {
                body[rx] = ry;
                if supported_body.contains(&rx) {
                    supported_body.insert(ry);
                }
                ties.push((x.min(y), x.max(y)));
            }
            let (from, to) = if a < b { (b, a) } else { (a, b) };
            tied_to.insert(from, to);
            continue;
        }
        // The point kept: an object joint, else one on a frame, else the lower one.
        let keep_a = if joint_a.is_some() != joint_b.is_some() {
            joint_a.is_some()
        } else {
            let (a_on_frame, b_on_frame) = (on_frame(points.xyz[a]), on_frame(points.xyz[b]));
            if a_on_frame != b_on_frame {
                a_on_frame
            } else {
                a < b
            }
        };
        let (from, to) = if keep_a { (b, a) } else { (a, b) };
        points.merge(from, to);
        merged += 1;
    }
    (tied_to, ties, merged, joints_close)
}

/// An element's corners moved to the points they now stand for; whether it still has three distinct corners.
fn remap(e: &mut Vec<usize>, points: &Points, tied_to: &HashMap<usize, usize>) -> bool {
    for v in e.iter_mut() {
        *v = corner(points, tied_to, *v);
    }
    e.dedup();
    while e.len() > 1 && e.first() == e.last() {
        e.pop();
    }
    let mut distinct = e.clone();
    distinct.sort_unstable();
    distinct.dedup();
    distinct.len() == e.len() && e.len() >= 3
}

/// Elements and panels moved to their corners' new points, degenerate ones removed; returns the elements removed.
fn remap_elements(
    elems: &mut Vec<(usize, Vec<usize>, Vec<usize>)>,
    panel_loops: &mut Vec<(usize, Vec<usize>)>,
    points: &Points,
    tied_to: &HashMap<usize, usize>,
) -> usize {
    let mut dropped = 0usize;
    elems.retain_mut(|(_, e, _)| {
        let keep = remap(e, points, tied_to);
        dropped += usize::from(!keep);
        keep
    });
    panel_loops.retain_mut(|(_, e)| remap(e, points, tied_to));
    dropped
}

/// The two triangles of a bent quad of host hi, cut from its largest corner; None for any other element.
fn split_quad(hi: usize, e: &[usize], points: &Points, hosts: &[Host]) -> Option<[Vec<usize>; 2]> {
    let p3: Vec<Vec3> = e.iter().map(|&i| points.xyz[i]).collect();
    if e.len() != 4 || osab_solver::area::shape_problem(&p3).is_none() {
        return None;
    }
    let p: Vec<P2> = p3.iter().map(|&x| hosts[hi].plane.to2(x)).collect();
    let sign = geom::area(&p).signum();
    let angle = |k: usize| {
        let (a, b) = (
            geom::sub(p[(k + 3) % 4], p[k]),
            geom::sub(p[(k + 1) % 4], p[k]),
        );
        (sign * geom::cross(b, a)).atan2(geom::dot(a, b))
    };
    let k = (0..4).max_by(|&x, &y| {
        let (ax, ay) = (angle(x), angle(y));
        // A reflex corner has a negative angle here: it is the largest.
        let r = |v: f64| {
            if v < 0.0 {
                v + std::f64::consts::TAU
            } else {
                v
            }
        };
        r(ax).total_cmp(&r(ay))
    })?;
    let c = |j: usize| e[(k + j) % 4];
    Some([vec![c(0), c(1), c(2)], vec![c(0), c(2), c(3)]])
}

/// Elements and panels with each bent quad replaced in place by its two triangles (`split_quad`).
fn split_bent_quads(
    elems: &mut Vec<(usize, Vec<usize>, Vec<usize>)>,
    panel_loops: &mut Vec<(usize, Vec<usize>)>,
    points: &Points,
    hosts: &[Host],
) {
    let mut split_elems = Vec::with_capacity(elems.len());
    for (hi, e, cover) in std::mem::take(elems) {
        match split_quad(hi, &e, points, hosts) {
            Some([t1, t2]) => {
                split_elems.push((hi, t1, cover.clone()));
                split_elems.push((hi, t2, cover));
            }
            None => split_elems.push((hi, e, cover)),
        }
    }
    *elems = split_elems;
    *panel_loops = std::mem::take(panel_loops)
        .into_iter()
        .flat_map(|(hi, e)| match split_quad(hi, &e, points, hosts) {
            Some([t1, t2]) => vec![(hi, t1), (hi, t2)],
            None => vec![(hi, e)],
        })
        .collect();
}

/// Whether an element is a triangle with its corners in one line.
fn is_flat(e: &[usize], points: &Points) -> bool {
    e.len() == 3 && {
        let p3: Vec<Vec3> = e.iter().map(|&i| points.xyz[i]).collect();
        osab_solver::area::shape_problem(&p3).is_some()
    }
}

/// Flat triangles removed from the elements and panels (noted); returns the areas left with no element at all.
fn drop_flat_triangles(
    elems: &mut Vec<(usize, Vec<usize>, Vec<usize>)>,
    panel_loops: &mut Vec<(usize, Vec<usize>)>,
    points: &Points,
    hosts: &[Host],
    notes: &mut Vec<String>,
) -> HashSet<usize> {
    let before = elems.len();
    let had: HashSet<usize> = elems.iter().map(|(h, _, _)| *h).collect();
    elems.retain(|(_, e, _)| !is_flat(e, points));
    panel_loops.retain(|(_, e)| !is_flat(e, points));
    // Areas left with no element at all (a stored mesh's flat element, one area each): their loads go too.
    let left: HashSet<usize> = elems.iter().map(|(h, _, _)| *h).collect();
    let flat_areas: HashSet<usize> = had.difference(&left).map(|&h| hosts[h].index).collect();
    if elems.len() < before {
        notes.push(format!(
            "Mesh elements with their corners in one line left out (no area; the joint on their line is tied to the edge beside it): {}",
            before - elems.len()
        ));
    }
    flat_areas
}

// Rigid bodies among object joints: the root of a joint's body (paths halved on the way).
pub(super) fn body_of(body: &mut [usize], mut x: usize) -> usize {
    while body[x] != x {
        body[x] = body[body[x]];
        x = body[x];
    }
    x
}
