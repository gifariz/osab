//! The areas' planes and shapes, the openings that cut them, and who wins where coplanar areas overlap.

use osab_solver::axes::{self, Vec3};
use osab_solver::model::{Area, AreaMesh, AreaMeshWord, FloorMesh, Id, ShellType, SlabType};
use osab_solver::Error;

use super::{area_axes, invalid, polygons_overlap, Build, Host, Kind};
use crate::boxes::{self, Boxes};
use crate::geom::{self, Plane, P2};
use crate::grade;

/// Planes, shapes and kinds of mesh of the areas: a host for each area that gets elements.
pub(super) fn planes(build: &mut Build<'_>) -> Result<(), Error> {
    let (obj, xyz, node_index, tol) = (build.obj, &build.xyz, &build.node_index, build.tol);
    let (settings, floor_size, wall_size) = (&build.settings, build.floor_size, build.wall_size);
    let (notes, clock) = (&mut build.notes, &mut build.clock);
    // Planes, shapes and openings of the areas.
    let corner3 =
        |a: &Area| -> Vec<Vec3> { a.nodes.iter().map(|id| xyz[node_index[id]]).collect() };
    let mut hosts: Vec<Host> = Vec::new();
    let opening_of: Vec<Option<usize>> = vec![None; obj.areas.len()];
    let mut polygons_meshed: Vec<&Id> = Vec::new();
    let mut warped_kept: Vec<String> = Vec::new();
    let mut warped_meshed: Vec<String> = Vec::new();
    const NO_MESH: AreaMesh = AreaMesh::Word(AreaMeshWord::None);
    for (ai, a) in obj.areas.iter().enumerate() {
        let p = corner3(a);
        let section = obj.area_section(&a.section);
        let fiber = section.is_some_and(|s| obj.area_has_fiber_wall(a, s));
        if fiber {
            a.check_fiber_shape(&p, obj.wall_slope()).map_err(invalid)?;
        }
        let ax = area_axes(&p, a.angle);
        let mut plane = Plane::flat(p[0], ax);
        let size = p
            .iter()
            .flat_map(|q| p.iter().map(move |r| geom::dist3(*q, *r)))
            .fold(0.0, f64::max);
        // A quad whose corners are off one plane by more than the joining distance (1 mm) is not meshed: it
        // stays one (warped) element, which the solver analyses on its mean plane. A polygon with more corners,
        // or a quad off its plane by no more than that (meshed as if flat), is
        // meshed on its plane and its joints are placed on the surface through its edges (each element then
        // has only a small warp, which the solver's rule takes). Openings and null areas must be flat to
        // within the joining distance.
        let warped = p.iter().any(|q| plane.offset(*q) > 1e-6 * size.max(tol));
        let heights: Vec<f64> = p
            .iter()
            .map(|q| axes::dot(axes::sub(*q, p[0]), ax[2]))
            .collect();
        let (lo, hi) = heights
            .iter()
            .fold((0.0f64, 0.0f64), |(l, u), h| (l.min(*h), u.max(*h)));
        let off = hi - lo;
        let thin = off <= obj.units.frame_join();
        if warped && !thin && (a.opening || a.is_null()) {
            let q = p
                .iter()
                .find(|q| plane.offset(**q) > 1e-6 * size.max(tol))
                .unwrap();
            return Err(invalid(format!(
                "{} {}: the corners are not in one plane (a corner is {:.3e} off it); openings and null areas must be flat",
                if a.opening { "opening" } else { "area" },
                a.id,
                plane.offset(*q)
            )));
        }
        let surface = warped && !a.opening && !a.is_null() && (p.len() > 4 || thin);
        if surface {
            if p.len() > 4 && !thin {
                warped_meshed.push(format!("{} ({:.3e})", a.id, off));
            }
            plane.surface = Some(std::sync::Arc::new(geom::Surface::new(
                p.iter().map(|q| plane.to2(*q)).collect(),
                heights,
            )));
        }
        let warped = warped && !surface;
        let c2: Vec<P2> = p.iter().map(|q| plane.to2(*q)).collect();
        if geom::area(&c2) <= 1e-12 * size * size {
            return Err(invalid(format!(
                "area {}: its corners are in one line (no area)",
                a.id
            )));
        }
        let n = c2.len();
        for i in 0..n {
            for j in i + 1..n {
                if j == i + 1 || (i == 0 && j == n - 1) {
                    continue;
                }
                let ([a1, b1], [a2, b2]) = ([c2[i], c2[(i + 1) % n]], [c2[j], c2[(j + 1) % n]]);
                if geom::seg_cross(a1, b1, a2, b2, -tol).is_some() {
                    return Err(invalid(format!(
                        "area {}: its edges cross each other",
                        a.id
                    )));
                }
            }
        }
        // Openings cut the areas they lie in; null areas have no elements and do not cut the mesh.
        if a.opening || a.is_null() {
            continue;
        }
        let slope = axes::dot(ax[2], [0.0, 0.0, 1.0])
            .abs()
            .clamp(0.0, 1.0)
            .acos()
            .to_degrees();
        // Floor/wall rule: walls slope the model's limit (20 degrees by default) or more.
        let wall = slope >= obj.wall_slope() - 1e-9;
        let membrane = section.is_some_and(|s| s.kind == ShellType::Membrane);
        let one_way = section.is_some_and(|s| s.one_way);
        let membrane_floor = membrane && !wall;
        if membrane_floor && matches!(a.mesh, Some(AreaMesh::Size { .. })) {
            notes.push(format!(
                "Membrane floor {}: its mesh size is not used; it is cut at beams and walls only",
                a.id
            ));
        }
        // One element needs 3 or 4 corners and every corner angle below 180 degrees: an area set to no
        // mesh that cannot be one gets the model's mesh instead.
        let mesh = match &a.mesh {
            _ if fiber => Some(&NO_MESH),
            _ if warped => {
                let (off, _) = osab_solver::area::warp(&p);
                if !matches!(a.mesh, Some(AreaMesh::Word(AreaMeshWord::None))) {
                    warped_kept.push(format!("{} ({:.3e})", a.id, off));
                }
                Some(&NO_MESH)
            }
            Some(AreaMesh::Word(AreaMeshWord::None))
                if n > 4
                    || (n == 4
                        && osab_solver::area::size(&p) > 1e-9
                        && osab_solver::area::shape_problem(&p).is_some()) =>
            {
                polygons_meshed.push(&a.id);
                None
            }
            m => m.as_ref(),
        };
        let (kind, h) = match mesh {
            Some(AreaMesh::Word(AreaMeshWord::None)) => (Kind::None, f64::INFINITY),
            _ if membrane_floor => (Kind::Panels, f64::INFINITY),
            Some(AreaMesh::Size { size }) => {
                if !(*size > 0.0 && size.is_finite()) {
                    return Err(invalid(format!("area {}: mesh size must be > 0", a.id)));
                }
                (
                    if wall || settings.floor == FloorMesh::Rectangular {
                        Kind::Rectangular
                    } else {
                        Kind::General
                    },
                    *size,
                )
            }
            None if wall && membrane => (Kind::Rectangular, f64::INFINITY),
            None if wall => (Kind::Rectangular, wall_size),
            None if settings.floor == FloorMesh::Rectangular => (Kind::Rectangular, floor_size),
            None => (Kind::General, floor_size),
        };
        hosts.push(Host {
            index: ai,
            plane,
            corners: c2.clone(),
            holes: Vec::new(),
            hole_areas: Vec::new(),
            h,
            kind,
            wall,
            cut_at_openings_only: wall && membrane && mesh.is_none(),
            rank: obj
                .area_sections
                .iter()
                .find(|s| s.id == a.section)
                .map_or(0, |s| match s.slab_kind() {
                    SlabType::Slab => 0,
                    SlabType::Drop => 1,
                    SlabType::Stiff => 2,
                }),
            size: geom::area(&c2).abs(),
            membrane_floor,
            one_way,
            hot: Vec::new(),
        });
    }
    if !polygons_meshed.is_empty() {
        let ids: Vec<String> = polygons_meshed.iter().map(|id| id.to_string()).collect();
        notes.push(format!(
"Areas set to no auto mesh that cannot be one element (more than 4 corners, or a corner of 180 degrees or more) are meshed with the model's mesh settings: {}",
            ids.join(", ")
        ));
    }
    if !warped_kept.is_empty() {
        notes.push(format!(
            "Areas whose corners are not in one plane are not meshed: each stays one element, analysed on its mean plane (largest distance of a corner from it): {}",
            warped_kept.join(", ")
        ));
    }
    if !warped_meshed.is_empty() {
        notes.push(format!(
            "Areas with more than 4 corners that are not in one plane are meshed, their joints placed on the surface through their edges (how far apart the corners are across the plane): {}",
            warped_meshed.join(", ")
        ));
    }
    clock.lap("mesh: planes, shapes, openings");
    build.hosts = hosts;
    build.opening_of = opening_of;
    Ok(())
}

/// The openings: each cuts every floor or wall it overlaps.
pub(super) fn openings(build: &mut Build<'_>) -> Result<(), Error> {
    let (obj, xyz, node_index, tol) = (build.obj, &build.xyz, &build.node_index, build.tol);
    let settings = &build.settings;
    let (hosts, opening_of) = (&mut build.hosts, &mut build.opening_of);
    let (notes, clock) = (&mut build.notes, &mut build.clock);
    let corner3 =
        |a: &Area| -> Vec<Vec3> { a.nodes.iter().map(|id| xyz[node_index[id]]).collect() };
    // An opening cuts every floor or wall it overlaps (an opening wins over everything); one that overlaps none
    // (only touching a floor's edge, or where there is no floor) cuts nothing: a note, no effect.
    let mut loose: Vec<String> = Vec::new();
    for (ai, a) in obj.areas.iter().enumerate().filter(|(_, a)| a.opening) {
        let p = corner3(a);
        let mut found = false;
        for hi in 0..hosts.len() {
            let h = &hosts[hi];
            if !p.iter().all(|q| h.plane.offset(*q) <= tol) {
                continue;
            }
            let p2: Vec<P2> = p.iter().map(|q| h.plane.to2(*q)).collect();
            if !polygons_overlap(&p2, &h.corners, tol) {
                continue;
            }
            if h.kind == Kind::None {
                return Err(invalid(format!(
                    "opening {}: area {} is not meshed, so it cannot have an opening",
                    a.id, obj.areas[h.index].id
                )));
            }
            hosts[hi].holes.push(p2);
            hosts[hi].hole_areas.push(ai);
            found = true;
        }
        if !found {
            loose.push(a.id.to_string());
        }
        opening_of[ai] = Some(0);
    }
    if !loose.is_empty() {
        notes.push(format!(
            "Openings that lie in no floor or wall (none under them, or only touching an edge) cut nothing: {}",
            loose.join(", ")
        ));
    }
    // A Membrane wall with no opening stays one element when it has 3 or 4 corners.
    for h in hosts.iter_mut() {
        if h.cut_at_openings_only && h.holes.is_empty() && h.corners.len() <= 4 {
            h.kind = Kind::None;
        }
        if h.kind == Kind::General && settings.refine {
            h.hot = grade::hot_spots(&h.corners, &h.holes, tol);
        }
    }
    clock.lap("mesh: openings cut areas");
    Ok(())
}

/// Overlapping areas: the boxes that find them, and the note on areas analysed in full over each other.
pub(super) fn overlaps(build: &mut Build<'_>) {
    let (obj, tol, hosts) = (build.obj, build.tol, &build.hosts);
    let (notes, clock) = (&mut build.notes, &mut build.clock);
    // Overlapping areas in one plane: only the winner of each overlap gets elements there.
    // Each area's box in space, grown by more than the distance at which the checks below still count two
    // coplanar areas as overlapping (the tolerance, and the slight tilt `coplanar` allows): only areas
    // whose boxes meet are compared.
    let host_boxes = Boxes::new(
        hosts
            .iter()
            .map(|h| {
                let b = boxes::around(h.corners.iter().map(|c| h.plane.to3(*c)), 0.0);
                boxes::around(
                    b,
                    2.0 * tol + 1e-5 * geom::dist3(b[0], b[1]) + h.plane.bulge(),
                )
            })
            .collect(),
    );
    // An area that is not meshed (one element) and another area it overlaps are both analysed in full there:
    // stiffness, self-weight and the loads of an object over them, on each (a
    // meshed area does not give up its part to one that is not meshed).
    let mut both_in_full: Vec<String> = Vec::new();
    for i in (0..hosts.len()).filter(|&i| hosts[i].kind == Kind::None) {
        for j in host_boxes.near(i) {
            if i == j || !coplanar(&hosts[i], &hosts[j], tol) {
                continue;
            }
            let bj: Vec<P2> = hosts[j]
                .corners
                .iter()
                .map(|q| hosts[i].plane.to2(hosts[j].plane.to3(*q)))
                .collect();
            if polygons_overlap(&hosts[i].corners, &bj, tol)
                && (hosts[j].kind != Kind::None || i < j)
            {
                both_in_full.push(format!(
                    "{}/{}",
                    obj.areas[hosts[i].index].id, obj.areas[hosts[j].index].id
                ));
            }
        }
    }
    if !both_in_full.is_empty() {
        notes.push(format!(
            "Warning: areas overlap where one is not meshed; both are analysed in full there (stiffness, self-weight, mass and loads twice; a slab drawn twice is a common mistake): {}",
            both_in_full.join(", ")
        ));
    }
    clock.lap("mesh: overlaps and winners");
    build.host_boxes = host_boxes;
}

// Two areas in one plane (normals along each other, one's origin on the other's plane).
pub(super) fn coplanar(a: &Host, b: &Host, tol: f64) -> bool {
    let c = axes::cross(a.plane.axes[2], b.plane.axes[2]);
    axes::dot(c, c).sqrt() < 1e-6 && a.plane.offset(b.plane.origin) <= tol
}

/// Who gets elements where coplanar areas overlap: read from the hosts and their boxes, which no phase changes
/// after the overlaps.
pub(super) struct Winners<'h> {
    pub(super) hosts: &'h [Host],
    pub(super) host_boxes: &'h Boxes,
    pub(super) tol: f64,
}

impl Winners<'_> {
    // Areas covering a point (coplanar, inside, not in one of their openings), and the winner there.
    pub(super) fn covering(&self, p3: Vec3, near: &Host) -> Vec<usize> {
        let (hosts, host_boxes, tol) = (self.hosts, self.host_boxes, self.tol);
        host_boxes
            .at(p3)
            .into_iter()
            .filter(|&k| {
                let h = &hosts[k];
                // An area that is not meshed takes no part in a meshed area's overlaps (both in full).
                if h.kind == Kind::None && near.kind != Kind::None {
                    return false;
                }
                let c = axes::cross(h.plane.axes[2], near.plane.axes[2]);
                if axes::dot(c, c).sqrt() >= 1e-6 || h.plane.offset(p3) > tol {
                    return false;
                }
                let q = h.plane.to2(p3);
                geom::inside(q, &h.corners, 0.0)
                    && h.holes.iter().all(|hole| !geom::inside(q, hole, 0.0))
            })
            .collect()
    }

    // Whether area a lies inside area b (coplanar; its corners and edge midpoints inside b or on its
    // boundary, and smaller). An object inside another wins whatever the slab types.
    fn within(&self, a: usize, b: usize) -> bool {
        let (hosts, tol) = (self.hosts, self.tol);
        if a == b
            || !coplanar(&hosts[a], &hosts[b], tol)
            || hosts[a].size >= hosts[b].size - tol * tol
        {
            return false;
        }
        let c = &hosts[a].corners;
        let to_b = |q: P2| hosts[b].plane.to2(hosts[a].plane.to3(q));
        (0..c.len()).all(|k| {
            let m = [
                0.5 * (c[k][0] + c[(k + 1) % c.len()][0]),
                0.5 * (c[k][1] + c[(k + 1) % c.len()][1]),
            ];
            geom::inside(to_b(c[k]), &hosts[b].corners, tol)
                && geom::inside(to_b(m), &hosts[b].corners, tol)
        })
    }

    // Who wins between two areas over a point: the one
    // inside the other, else the higher slab type (Stiff, Drop, Slab), else the smaller area.
    fn beats(&self, a: usize, b: usize) -> bool {
        let hosts = self.hosts;
        let (ab, ba) = (self.within(a, b), self.within(b, a));
        if ab || ba {
            return ab;
        }
        hosts[a]
            .rank
            .cmp(&hosts[b].rank)
            .then(hosts[b].size.total_cmp(&hosts[a].size))
            .then(a.cmp(&b))
            .is_gt()
    }

    pub(super) fn winner(&self, cover: &[usize]) -> Option<usize> {
        cover
            .iter()
            .copied()
            .reduce(|w, c| if self.beats(c, w) { c } else { w })
    }
}
