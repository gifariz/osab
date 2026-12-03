//! The lines and points that cut each area into faces: its edges and openings, the frames and other areas'
//! edges in its plane, the joints in it, the frames' crossings of area edges, and a rectangular mesh's grid lines.

use std::collections::HashMap;

use osab_solver::axes::{self, Vec3};
use osab_solver::model::{Area, Frame, Id};

use super::{crossing3, meshing, Build, Host, Kind};
use crate::boxes::{self, Boxes};
use crate::geom::{self, P2};
use crate::rect;

/// The boxes of the frames, areas, crossings and joints that find what reaches an area, and where frames cross
/// area edges.
pub(super) fn segments(build: &mut Build<'_>) {
    let (obj, xyz, node_index, tol) = (build.obj, &build.xyz, &build.node_index, build.tol);
    let (hosts, base_of, active) = (&build.hosts, &build.base_of, &build.active);
    let clock = &mut build.clock;
    let corner3 =
        |a: &Area| -> Vec<Vec3> { a.nodes.iter().map(|id| xyz[node_index[id]]).collect() };
    // Segments and key points of each area, in its plane (a Membrane floor's panels: its edges,
    // openings, beams and other areas' edges only).
    let mut group_members: HashMap<usize, Vec<usize>> = HashMap::new();
    for k in 0..hosts.len() {
        group_members.entry(base_of[k]).or_default().push(k);
    }
    let frame_boxes = Boxes::new(
        obj.frames
            .iter()
            .map(|f| boxes::around(f.nodes.iter().map(|id| xyz[node_index[id]]), 0.0))
            .collect(),
    );
    let area_boxes = Boxes::new(
        obj.areas
            .iter()
            .map(|a| boxes::around(corner3(a), 0.0))
            .collect(),
    );
    // Where a frame crosses an area's edge (in the area's plane or not, within the join distance), the
    // frame is split and the joint, on the frame, is tied to the edge; meshed areas pass through it.
    // Null objects and openings split nothing.
    let join = obj.units.frame_join().max(tol);
    let mut edge_cross: Vec<(usize, Vec3)> = Vec::new();
    for (fi, f) in obj.frames.iter().enumerate().filter(|(_, f)| !f.is_null()) {
        let (a, b) = (xyz[node_index[&f.nodes[0]]], xyz[node_index[&f.nodes[1]]]);
        let reach = boxes::around([a, b], 2.0 * join);
        for c in area_boxes
            .meeting(&reach)
            .into_iter()
            .map(|ai| &obj.areas[ai])
            .filter(|c| !c.opening && !c.is_null())
        {
            let p = corner3(c);
            for k in 0..p.len() {
                if let Some(q) = crossing3(a, b, p[k], p[(k + 1) % p.len()], tol, join) {
                    edge_cross.push((fi, q));
                }
            }
        }
    }
    let edge_cross_boxes = Boxes::new(edge_cross.iter().map(|(_, q)| [*q; 2]).collect());
    let active_list: Vec<usize> = {
        let mut v: Vec<usize> = active.iter().copied().collect();
        v.sort_unstable();
        v
    };
    let active_boxes = Boxes::new(active_list.iter().map(|&j| [xyz[j]; 2]).collect());

    clock.lap("mesh: segments and key points");
    build.group_members = group_members;
    build.frame_boxes = frame_boxes;
    build.area_boxes = area_boxes;
    build.join = join;
    build.edge_cross = edge_cross;
    build.edge_cross_boxes = edge_cross_boxes;
    build.active_list = active_list;
    build.active_boxes = active_boxes;
}

impl Build<'_> {
    // The lines and points that can reach an area: in space, inside the box around its box in its plane
    // (grown by twice the tolerance, as `near_region` keeps them) or, for a rectangular floor, its group's
    // boxes (its grid uses the group's joints and edges). The box grows by the tolerance off the plane
    // and the slight tilt `coplanar` allows.
    fn plane_box(&self, h: &Host) -> boxes::Box3 {
        let tol = self.tol;
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for c in &h.corners {
            for d in 0..2 {
                lo[d] = lo[d].min(c[d] - 2.0 * tol);
                hi[d] = hi[d].max(c[d] + 2.0 * tol);
            }
        }
        let b = boxes::around(
            [
                [lo[0], lo[1]],
                [hi[0], lo[1]],
                [hi[0], hi[1]],
                [lo[0], hi[1]],
            ]
            .map(|q| h.plane.to3(q)),
            0.0,
        );
        boxes::around(
            b,
            2.0 * tol + 1e-5 * geom::dist3(b[0], b[1]) + h.plane.bulge(),
        )
    }

    pub(super) fn reach(&self, h: &Host) -> boxes::Box3 {
        let (hosts, host_of_area_index, base_of) =
            (&self.hosts, &self.host_of_area_index, &self.base_of);
        let group_members = &self.group_members;
        if h.kind == Kind::Rectangular && !h.wall {
            let me = host_of_area_index[h.index].unwrap();
            let members = &group_members[&base_of[me]];
            boxes::around(members.iter().flat_map(|&k| self.plane_box(&hosts[k])), 0.0)
        } else {
            self.plane_box(h)
        }
    }

    pub(super) fn build_lines(&self, h: &Host, extra: &[Vec3]) -> (Vec<[P2; 2]>, Vec<P2>) {
        let (obj, xyz, node_index, tol) = (self.obj, &self.xyz, &self.node_index, self.tol);
        let (hosts, host_of_area_index, base_of) =
            (&self.hosts, &self.host_of_area_index, &self.base_of);
        let group_members = &self.group_members;
        let (joint_boxes, held, frame_ends, corner_of) = (
            &self.joint_boxes,
            &self.held,
            &self.frame_ends,
            &self.corner_of,
        );
        let (frame_boxes, area_boxes) = (&self.frame_boxes, &self.area_boxes);
        let (active_boxes, active_list) = (&self.active_boxes, &self.active_list);
        let (edge_cross_boxes, edge_cross) = (&self.edge_cross_boxes, &self.edge_cross);
        let in_plane = |h: &Host, p: Vec3| h.plane.offset(p) <= tol;
        let corner3 =
            |a: &Area| -> Vec<Vec3> { a.nodes.iter().map(|id| xyz[node_index[id]]).collect() };
        let mut segs: Vec<[P2; 2]> = Vec::new();
        let n = h.corners.len();
        for k in 0..n {
            segs.push([h.corners[k], h.corners[(k + 1) % n]]);
        }
        for hole in &h.holes {
            for k in 0..hole.len() {
                segs.push([hole[k], hole[(k + 1) % hole.len()]]);
            }
        }
        if h.kind == Kind::None {
            return (segs, Vec::new());
        }
        let mut keys: Vec<P2> = Vec::new();
        let near = self.reach(h);
        for f in frame_boxes
            .meeting(&near)
            .into_iter()
            .map(|i| &obj.frames[i])
            .filter(|f| meshing(f))
        {
            let (a, b) = (xyz[node_index[&f.nodes[0]]], xyz[node_index[&f.nodes[1]]]);
            if in_plane(h, a) && in_plane(h, b) {
                segs.push([h.plane.to2(a), h.plane.to2(b)]);
            }
        }
        for (bi, b) in area_boxes
            .meeting(&near)
            .into_iter()
            .map(|bi| (bi, &obj.areas[bi]))
        {
            if bi == h.index || b.opening || b.is_null() || h.hole_areas.contains(&bi) {
                continue;
            }
            let p = corner3(b);
            for k in 0..p.len() {
                let (a1, b1) = (p[k], p[(k + 1) % p.len()]);
                if in_plane(h, a1) && in_plane(h, b1) {
                    segs.push([h.plane.to2(a1), h.plane.to2(b1)]);
                }
            }
        }
        if h.kind == Kind::Panels {
            return (segs, Vec::new());
        }
        let inside = |q: P2| geom::inside(q, &h.corners, tol);
        let active_near: Vec<usize> = active_boxes
            .meeting(&near)
            .into_iter()
            .map(|k| active_list[k])
            .collect();
        for &j in &active_near {
            if in_plane(h, xyz[j]) && inside(h.plane.to2(xyz[j])) {
                keys.push(h.plane.to2(xyz[j]));
            }
        }
        for p in extra.iter().chain(
            edge_cross_boxes
                .meeting(&near)
                .into_iter()
                .filter(|&k| meshing(&obj.frames[edge_cross[k].0]))
                .map(|k| &edge_cross[k].1),
        ) {
            if in_plane(h, *p) && inside(h.plane.to2(*p)) {
                keys.push(h.plane.to2(*p));
            }
        }
        if h.kind == Kind::Rectangular && !h.wall {
            // Rectangular floor mesh with localized meshing (`rect`), on the grid of the
            // largest floor of the group (in its plane coordinates).
            let me = host_of_area_index[h.index].unwrap();
            let base = &hosts[base_of[me]];
            let members = &group_members[&base_of[me]];
            let to_base = |p: Vec3| base.plane.to2(p);
            let on_group = |p: Vec3| {
                members
                    .iter()
                    .any(|&k| geom::inside(hosts[k].plane.to2(p), &hosts[k].corners, tol))
            };
            let coplanar_area = |b: usize| {
                obj.areas[b]
                    .nodes
                    .iter()
                    .all(|id| in_plane(h, xyz[node_index[id]]))
            };
            let (mut lo2, mut hi2) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for &k in members {
                for c in &hosts[k].corners {
                    let q = to_base(hosts[k].plane.to3(*c));
                    for d in 0..2 {
                        lo2[d] = lo2[d].min(q[d]);
                        hi2[d] = hi2[d].max(q[d]);
                    }
                }
            }
            // Joint objects: supports, springs, links, loaded joints, and joints where a column or a wall
            // meets the floor; last created first.
            let joints: Vec<usize> = joint_boxes
                .meeting(&near)
                .into_iter()
                .rev()
                .filter(|&j| in_plane(h, xyz[j]) && on_group(xyz[j]))
                .filter(|&j| {
                    held.contains(&j)
                        || frame_ends[j].iter().any(|&o| !in_plane(h, xyz[o]))
                        || corner_of[j]
                            .iter()
                            .any(|&b| !obj.areas[b].opening && !coplanar_area(b))
                })
                .collect();
            let joint_pts: Vec<P2> = joints.iter().map(|&j| to_base(xyz[j])).collect();
            // The other floors of the group and the openings in them.
            let mut objects: Vec<rect::Object> = members
                .iter()
                .filter(|&&k| k != base_of[me])
                .map(|&k| rect::Object {
                    order: hosts[k].index,
                    rank: hosts[k].rank,
                    opening: false,
                    corners: corner3(&obj.areas[hosts[k].index])
                        .into_iter()
                        .map(to_base)
                        .collect(),
                })
                .collect();
            let mut openings: Vec<usize> = members
                .iter()
                .flat_map(|&k| hosts[k].hole_areas.iter().copied())
                .collect();
            openings.sort_unstable();
            openings.dedup();
            objects.extend(openings.into_iter().map(|b| rect::Object {
                order: b,
                rank: 0,
                opening: true,
                corners: corner3(&obj.areas[b]).into_iter().map(to_base).collect(),
            }));
            // Beam ends: frame joints that are not joint objects.
            let mut ends: Vec<usize> = active_near
                .iter()
                .copied()
                .filter(|j| !joints.contains(j) && in_plane(h, xyz[*j]) && on_group(xyz[*j]))
                .collect();
            ends.sort_unstable();
            let points: Vec<P2> = ends.iter().map(|&j| to_base(xyz[j])).collect();
            let shared: Vec<P2> = extra
                .iter()
                .filter(|p| in_plane(h, **p) && on_group(**p))
                .map(|p| to_base(*p))
                .collect();
            let edges: Vec<[P2; 2]> = segs
                .iter()
                .map(|s| s.map(|q| to_base(h.plane.to3(q))))
                .collect();
            let lines = rect::lines(&rect::Input {
                corners: &base.corners,
                extent: [lo2, hi2],
                size: base.h,
                joints: &joint_pts,
                objects: &objects,
                points: &points,
                shared: &shared,
                edges: &edges,
                tol,
            });
            segs.extend(
                lines
                    .into_iter()
                    .map(|s| s.map(|q| h.plane.to2(base.plane.to3(q)))),
            );
        } else if h.kind == Kind::Rectangular {
            // Walls (auto rectangular mesh): lines along local 1 and 2 through every key point, across
            // the whole area.
            let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for c in &h.corners {
                for d in 0..2 {
                    lo[d] = lo[d].min(c[d]);
                    hi[d] = hi[d].max(c[d]);
                }
            }
            let pad = 0.01 * (hi[0] - lo[0] + hi[1] - lo[1]);
            let mut through: Vec<P2> = h.corners.clone();
            through.extend(h.holes.iter().flatten().copied());
            if !h.cut_at_openings_only {
                through.extend(segs.iter().flatten().copied().filter(|q| inside(*q)));
                through.extend(keys.iter().copied());
            }
            let mut us: Vec<f64> = through.iter().map(|q| q[0]).collect();
            let mut vs: Vec<f64> = through.iter().map(|q| q[1]).collect();
            for list in [&mut us, &mut vs] {
                list.sort_by(|a, b| a.total_cmp(b));
                list.dedup_by(|a, b| (*a - *b).abs() <= tol);
            }
            for u in us {
                segs.push([[u, lo[1] - pad], [u, hi[1] + pad]]);
            }
            for v in vs {
                segs.push([[lo[0] - pad, v], [hi[0] + pad, v]]);
            }
        }
        (segs, keys)
    }

    // Only the lines and points that reach an area's box (grown by twice the tolerance) can cut its faces:
    // the others (e.g. the edges of the walls stacked in the same plane on other stories) are left out of
    // its arrangement.
    pub(super) fn near_region(&self, h: &Host, segs: &mut Vec<[P2; 2]>, keys: &mut Vec<P2>) {
        let tol = self.tol;
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for c in &h.corners {
            for d in 0..2 {
                lo[d] = lo[d].min(c[d] - 2.0 * tol);
                hi[d] = hi[d].max(c[d] + 2.0 * tol);
            }
        }
        let inside = |q: &P2| (0..2).all(|d| lo[d] <= q[d] && q[d] <= hi[d]);
        segs.retain(|[a, b]| (0..2).all(|d| a[d].min(b[d]) <= hi[d] && a[d].max(b[d]) >= lo[d]));
        keys.retain(inside);
    }
}

/// Where frames cross each other, where a frame left out of the floor mesh crosses element edges, and where frames
/// cross area edges: the points they are split at.
pub(super) fn frame_crossings(build: &mut Build<'_>) {
    let (obj, xyz, node_index, tol, join) = (
        build.obj,
        &build.xyz,
        &build.node_index,
        build.tol,
        build.join,
    );
    let hosts = &build.hosts;
    let elems = std::mem::take(&mut build.elems);
    let edge_cross = std::mem::take(&mut build.edge_cross);
    let (points, clock) = (&mut build.points, &mut build.clock);
    let in_plane = |h: &Host, p: Vec3| h.plane.offset(p) <= tol;
    // Points where frames cross, passing within the join distance of each other: both get split there, at
    // the point on the frame that comes first in the model. Null frames have no elements.
    let mut cross_ids: Vec<usize> = Vec::new();
    // Points a frame is split at although they may lie up to the join distance off its line.
    let mut forced: HashMap<&Id, Vec<usize>> = HashMap::new();
    let solid: Vec<&Frame> = obj.frames.iter().filter(|f| !f.is_null()).collect();
    // Only frames whose boxes, grown by the join distance, meet can cross.
    let solid_boxes = Boxes::new(
        solid
            .iter()
            .map(|f| boxes::around(f.nodes.iter().map(|id| xyz[node_index[id]]), join))
            .collect(),
    );
    for (i, f) in solid.iter().enumerate() {
        for g in solid_boxes
            .near(i)
            .into_iter()
            .filter(|&j| j > i)
            .map(|j| solid[j])
        {
            let (a, b) = (xyz[node_index[&f.nodes[0]]], xyz[node_index[&f.nodes[1]]]);
            let (c, d) = (xyz[node_index[&g.nodes[0]]], xyz[node_index[&g.nodes[1]]]);
            if let Some(p) = crossing3(a, b, c, d, tol, join) {
                let k = points.add(p);
                cross_ids.push(k);
                forced.entry(&g.id).or_default().push(k);
            }
        }
    }
    // A frame left out of the floor mesh (*Include in mesh* off) is split where it crosses element edges;
    // those joints hang on the edges (edge constraints; probe findings 2h).
    for f in solid.iter().filter(|f| !meshing(f)) {
        let (a, b) = (xyz[node_index[&f.nodes[0]]], xyz[node_index[&f.nodes[1]]]);
        let len = geom::dist3(a, b);
        for (hi, e, _) in &elems {
            let h = &hosts[*hi];
            if !(in_plane(h, a) && in_plane(h, b)) {
                continue;
            }
            let (a2, b2) = (h.plane.to2(a), h.plane.to2(b));
            for k in 0..e.len() {
                let (p, q) = (points.xyz[e[k]], points.xyz[e[(k + 1) % e.len()]]);
                if let Some((t, _)) = geom::seg_cross(a2, b2, h.plane.to2(p), h.plane.to2(q), tol) {
                    if t * len > tol && (1.0 - t) * len > tol {
                        cross_ids.push(points.add(axes::add(a, axes::scale(axes::sub(b, a), t))));
                    }
                }
            }
        }
    }

    for (fi, q) in &edge_cross {
        let k = points.add(*q);
        cross_ids.push(k);
        forced.entry(&obj.frames[*fi].id).or_default().push(k);
    }
    clock.lap("mesh: frame crossings");
    build.elems = elems;
    build.edge_cross = edge_cross;
    build.cross_ids = cross_ids;
    build.forced = forced;
    build.solid = solid;
}
