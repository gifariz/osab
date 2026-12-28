//! The faces of each area: two arrangement passes of its lines (the first finds the points areas share), the
//! winner of each face where areas overlap, and the division of the edges the faces share.

use std::collections::{BTreeMap, HashMap, HashSet};

use osab_solver::axes::{self, Vec3};
use osab_solver::Error;

use super::planes::Winners;
use super::{arrange_joined, invalid, panel_triangles, Build, FaceWork, Host, Kind};
use crate::boxes::{self, Boxes};
use crate::geom::{self, P2};
use crate::grade;
use crate::mapped;
use crate::panels;
use crate::points::Points;

/// Pass 1: each area's arrangement, for the points it shares with the others.
pub(super) fn pass_1(build: &mut Build<'_>) {
    let (tol, join, hosts) = (build.tol, build.join, &build.hosts);
    // Pass 1: arrangements; their vertices are shared with the other areas in pass 2.
    let mut shared: Vec<Vec3> = Vec::new();
    for h in hosts.iter().filter(|h| h.kind != Kind::None) {
        let (mut segs, mut keys) = build.build_lines(h, &[]);
        build.near_region(h, &mut segs, &mut keys);
        let (arr, _) = arrange_joined(&mut segs, &keys, &h.corners, &h.holes, tol, join);
        let used: HashSet<usize> = arr
            .faces
            .iter()
            .flat_map(|f| f.outer.iter().chain(f.holes.iter().flatten()))
            .copied()
            .collect();
        shared.extend(used.iter().map(|&v| h.plane.to3(arr.verts[v])));
    }
    {
        let mut table = Points::new(tol);
        shared.retain(|p| {
            let n = table.len();
            table.add(*p) == n
        });
    }

    build.clock.lap("mesh: pass 1 arrangements");
    build.shared = shared;
}

/// Pass 2: the final faces, with every shared point on an area's lines; the winner of each where areas
/// overlap; the size each edge is divided by.
pub(super) fn pass_2(build: &mut Build<'_>) -> Result<(), Error> {
    let (obj, tol, join, hosts, shared) = (
        build.obj,
        build.tol,
        build.join,
        &build.hosts,
        &build.shared,
    );
    let winners = Winners {
        hosts,
        host_boxes: &build.host_boxes,
        tol,
    };
    let in_plane = |h: &Host, p: Vec3| h.plane.offset(p) <= tol;
    // Pass 2: final faces, with every shared point on an area's lines.
    let mut overlaps: BTreeMap<(usize, usize), bool> = BTreeMap::new();
    let mut faces: Vec<FaceWork> = Vec::new();
    // Membrane floor elements (host, corner point ids), for their load transfer, and all elements.
    let mut panel_loops: Vec<(usize, Vec<usize>)> = Vec::new();
    // Membrane floors with panels left as triangles (not convex after the cuts).
    let mut triangled: Vec<String> = Vec::new();
    // Areas with a wall or beam line inside that could not be joined to their mesh.
    let mut not_joined: Vec<String> = Vec::new();
    // Areas whose mesh keeps an element edge over 1.1 x the size (the longest, its length and where).
    let long_edges: Vec<String> = Vec::new();
    let mut elems: Vec<(usize, Vec<usize>, Vec<usize>)> = Vec::new();
    let mut seg_h: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    // Edges divided by a host's size field (grading): used only by irregular faces of that host.
    let mut seg_graded: BTreeMap<(usize, usize), Option<usize>> = BTreeMap::new();
    // The shared points near each area (in its box), in their order; a rectangular floor's grid takes
    // points from its whole group, so it gets those near the group.
    let shared_boxes = Boxes::new(shared.iter().map(|p| [*p; 2]).collect());
    for (hi, h) in hosts.iter().enumerate() {
        if h.kind == Kind::None {
            continue;
        }
        let extra: Vec<Vec3> = {
            let near = if h.kind == Kind::Rectangular && !h.wall {
                build.reach(h)
            } else {
                let b = boxes::around(h.corners.iter().map(|c| h.plane.to3(*c)), 0.0);
                boxes::around(
                    b,
                    4.0 * tol + 1e-5 * geom::dist3(b[0], b[1]) + h.plane.bulge(),
                )
            };
            shared_boxes
                .meeting(&near)
                .into_iter()
                .map(|k| shared[k])
                .collect()
        };
        let (mut segs, mut keys) = build.build_lines(h, &extra);
        if h.kind != Kind::Panels {
            keys.extend(
                extra
                    .iter()
                    .filter(|p| in_plane(h, **p))
                    .map(|p| h.plane.to2(*p)),
            );
        }
        build.near_region(h, &mut segs, &mut keys);
        let (mut arr, unjoined) = arrange_joined(&mut segs, &keys, &h.corners, &h.holes, tol, join);
        if unjoined {
            not_joined.push(obj.areas[h.index].id.to_string());
        }
        if h.kind == Kind::Panels {
            // Cut until every panel is convex (the rule at re-entrant corners).
            for _ in 0..32 {
                // Only cuts not made before (a cut repeated would change nothing).
                let cuts: Vec<[P2; 2]> = panels::convex_cuts(&arr, tol)
                    .into_iter()
                    .filter(|c| {
                        !segs.iter().any(|s| {
                            geom::dist(s[0], c[0]).max(geom::dist(s[1], c[1])) <= tol
                                || geom::dist(s[0], c[1]).max(geom::dist(s[1], c[0])) <= tol
                        })
                    })
                    .collect();
                if cuts.is_empty() {
                    break;
                }
                segs.extend(cuts);
                arr = arrange_joined(&mut segs, &keys, &h.corners, &h.holes, tol, join).0;
            }
        }
        if arr.faces.is_empty() {
            return Err(invalid(format!(
                "area {}: could not split it into faces",
                obj.areas[h.index].id
            )));
        }
        let gid: Vec<usize> = arr
            .verts
            .iter()
            .map(|v| build.points.add(h.plane.to3(*v)))
            .collect();
        for f in &arr.faces {
            let mut cover = winners.covering(h.plane.to3(f.inside), h);
            if !cover.contains(&hi) {
                cover.push(hi);
            }
            let win = winners.winner(&cover).unwrap_or(hi);
            for &c in &cover {
                if c != win {
                    overlaps.insert((c, win), hosts[win].rank > hosts[c].rank);
                }
            }
            if win != hi {
                continue;
            }
            if h.kind == Kind::Panels {
                if !panels::is_convex(&arr, &f.outer, f.holes.len(), tol) {
                    // Still not convex after the cuts (lines nearly along each other, a line ending a
                    // fraction of a millimetre from an edge): triangles of its corners, each a panel.
                    let tris = panel_triangles(&arr, f).map_err(|e| {
                        invalid(format!(
                            "area {}: could not cut this Membrane floor into panels: {e}",
                            obj.areas[h.index].id
                        ))
                    })?;
                    for t in tris {
                        let e: Vec<usize> = t.iter().map(|&v| gid[v]).collect();
                        panel_loops.push((hi, e.clone()));
                        elems.push((hi, e, cover.clone()));
                    }
                    triangled.push(obj.areas[h.index].id.to_string());
                    continue;
                }
                let pts: Vec<P2> = f.outer.iter().map(|&v| arr.verts[v]).collect();
                let ids: Vec<usize> = panels::corners(&pts, tol)
                    .into_iter()
                    .map(|k| gid[f.outer[k]])
                    .collect();
                // One element per panel (a panel with more corners: a fan of quads).
                let mut k = 1;
                while k + 1 < ids.len() {
                    let e: Vec<usize> = if k + 2 < ids.len() {
                        vec![ids[0], ids[k], ids[k + 1], ids[k + 2]]
                    } else {
                        vec![ids[0], ids[k], ids[k + 1]]
                    };
                    panel_loops.push((hi, e.clone()));
                    elems.push((hi, e, cover.clone()));
                    k += 2;
                }
                continue;
            }
            let walk = |c: &[usize]| c.iter().map(|&v| gid[v]).collect::<Vec<usize>>();
            let outer = walk(&f.outer);
            let holes: Vec<Vec<usize>> = f.holes.iter().map(|c| walk(c)).collect();
            // An irregular face (not four-sided and convex, or with holes) gets the quad-dominant mesh;
            // with grading its edges follow the size field.
            let graded = !h.hot.is_empty() && {
                let loop2: Vec<P2> = f.outer.iter().map(|&v| arr.verts[v]).collect();
                let c = mapped::corners_off_sides(&loop2, 1e-6, tol);
                let n = loop2.len();
                let convex = c.iter().all(|&k| {
                    let a = geom::sub(loop2[k], loop2[(k + n - 1) % n]);
                    let b = geom::sub(loop2[(k + 1) % n], loop2[k]);
                    geom::cross(a, b) > 0.0
                });
                !f.holes.is_empty() || c.len() != 4 || !convex
            };
            for c in std::iter::once(&outer).chain(holes.iter()) {
                for k in 0..c.len() {
                    let (a, b) = (c[k], c[(k + 1) % c.len()]);
                    if a != b {
                        let key = (a.min(b), a.max(b));
                        let e = seg_h.entry(key).or_insert(f64::INFINITY);
                        *e = e.min(h.h);
                        let g = seg_graded.entry(key).or_insert(graded.then_some(hi));
                        if !graded || *g != Some(hi) {
                            *g = None;
                        }
                    }
                }
            }
            faces.push(FaceWork {
                host: hi,
                outer,
                holes,
                cover,
            });
        }
    }
    build.clock.lap("mesh: pass 2 faces");
    build.faces = faces;
    build.panel_loops = panel_loops;
    build.triangled = triangled;
    build.not_joined = not_joined;
    build.long_edges = long_edges;
    build.elems = elems;
    build.seg_h = seg_h;
    build.seg_graded = seg_graded;
    Ok(())
}

/// Edges shared by faces: divided once, by the smallest size of the areas using them (or a host's size field).
pub(super) fn shared_edges(build: &mut Build<'_>) {
    let (hosts, seg_h, seg_graded) = (&build.hosts, &build.seg_h, &build.seg_graded);
    let (points, clock) = (&mut build.points, &mut build.clock);
    // Edges shared by objects: divided once, into ceil(length / smallest size) equal pieces.
    let mut seg_pts: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
    for (&(a, b), &h) in seg_h {
        let (pa, pb) = (points.xyz[a], points.xyz[b]);
        let len = geom::dist3(pa, pb);
        let ts: Vec<f64> = seg_graded[&(a, b)]
            .and_then(|hi| {
                let host = &hosts[hi];
                let field = grade::Field { h, hot: &host.hot };
                field.divide(host.plane.to2(pa), host.plane.to2(pb))
            })
            .unwrap_or_else(|| {
                let n = ((len / h) - 1e-9).ceil().max(1.0) as usize;
                (1..n).map(|s| s as f64 / n as f64).collect()
            });
        let mut ids = vec![a];
        for t in ts {
            ids.push(points.add(axes::add(pa, axes::scale(axes::sub(pb, pa), t))));
        }
        ids.push(b);
        seg_pts.insert((a, b), ids);
    }
    clock.lap("mesh: shared edges divided");
    build.seg_pts = seg_pts;
}
