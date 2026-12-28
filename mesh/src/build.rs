//! The mesh step: an object model (any flat polygon areas, openings, frames) in, an analysis model out
//! (3- and 4-node shell elements, frame pieces, mesh joints `~1…`, edge constraints).
//!
//! Every area is cut into faces at its edges, openings, the frames and other areas' edges lying in it
//! (and, for the Rectangular mesh and walls, lines along its local axes through its key points). Face
//! edges shared by several objects are divided once, into ceil(length / size) equal pieces with the
//! smallest size of the objects using them, so neighbouring meshes share their joints. A four-sided face
//! with matching opposite sides gets a mapped grid (an equal grid on rectangles), any other face a
//! quad-dominant mesh. Frames are split at every joint along them.

use std::collections::{BTreeMap, HashMap, HashSet};

use osab_solver::axes::{self, Axes, Vec3};
use osab_solver::model::{
    coords, AreaMesh, AreaMeshWord, Frame, Id, MeshSetting, MeshSettings, Model,
};
use osab_solver::results::{MeshElement, MeshJoint, Meshed};
use osab_solver::Error;

use crate::arrange;
use crate::boxes::{self, Boxes};
use crate::geom::{self, Plane, P2};
use crate::panels;
use crate::points::Points;
use crate::tri;

mod apart;
mod diaphragms;
mod elements;
mod faces;
mod finish;
mod frames;
mod grids;
mod hinges;
mod joints;
mod loads;
mod planes;
mod segments;
mod stages;
mod through;
mod walls;

pub use hinges::hinge_damping_segments;

use diaphragms::{null_floor_diaphragms, own_joints_by_corners_only};
use elements::body_of;
use walls::wall_sections;

fn invalid(msg: String) -> Error {
    Error::Invalid(msg)
}

/// The default maximum mesh size, 1.25 m, in the model's length unit.
pub fn default_size(length_unit: &str) -> f64 {
    match length_unit.to_ascii_lowercase().as_str() {
        "mm" => 1250.0,
        "cm" => 125.0,
        "ft" => 4.0,
        "in" => 48.0,
        _ => 1.25,
    }
}

/// Local axes of an area (as the solver's `area_axes`, for any number of corners).
pub(crate) fn area_axes(p: &[Vec3], angle: f64) -> Axes {
    if p.len() <= 4 {
        return axes::area_axes(p, angle);
    }
    let e3 = axes::newell(p);
    let mut reference = [0.0, 0.0, 1.0];
    let c = axes::cross(e3, reference);
    if axes::dot(c, c).sqrt() < 1e-3 {
        reference = [0.0, 1.0, 0.0];
    }
    let e1 = axes::normalize(axes::cross(reference, e3));
    let e2 = axes::cross(e3, e1);
    let (s, co) = angle.to_radians().sin_cos();
    [
        axes::add(axes::scale(e1, co), axes::scale(e2, s)),
        axes::add(axes::scale(e1, -s), axes::scale(e2, co)),
        e3,
    ]
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// One element (3 or 4 corners).
    None,
    General,
    Rectangular,
    /// A Membrane floor: cut at beams and walls into convex panels, one element each.
    Panels,
}

struct Host {
    index: usize,
    plane: Plane,
    corners: Vec<P2>,
    holes: Vec<Vec<P2>>,
    hole_areas: Vec<usize>,
    h: f64,
    kind: Kind,
    wall: bool,
    /// A Membrane wall (the default for walls): one element, or cut only along its openings' lines,
    /// since a meshed wall with no out-of-plane stiffness would leave its inside joints loose.
    cut_at_openings_only: bool,
    /// Who wins where areas overlap: the higher rank (Stiff 2, Drop 1, Slab 0), else the
    /// smaller area.
    rank: u8,
    size: f64,
    /// A Membrane floor: its vertical loads go to its panels' edges by tributary areas.
    membrane_floor: bool,
    /// Its section's one-way load distribution: strips along local axis 1 instead.
    one_way: bool,
    /// Where grading refines the mesh (General floors with `refine`): re-entrant and opening corners.
    hot: Vec<P2>,
}

/// The mesh step's shared state: what a phase of `mesh_objects` leaves for the later ones. The set-up
/// makes it; the phases then run in a fixed order, each filling its own fields.
struct Build<'a> {
    clock: osab_solver::timing::Clock,
    /// The objects, frames oriented.
    obj: &'a Model,
    settings: MeshSettings,
    floor_size: f64,
    wall_size: f64,
    notes: Vec<String>,
    node_index: HashMap<&'a Id, usize>,
    xyz: Vec<Vec3>,
    tol: f64,
    points: Points,
    // Joints to pass through.
    active: HashSet<usize>,
    joint_boxes: Boxes,
    held: HashSet<usize>,
    frame_ends: Vec<Vec<usize>>,
    corner_of: Vec<Vec<usize>>,
    // Planes, openings, overlaps and grids.
    hosts: Vec<Host>,
    opening_of: Vec<Option<usize>>,
    host_boxes: Boxes,
    host_of_area_index: Vec<Option<usize>>,
    base_of: Vec<usize>,
    // Segments and key points.
    group_members: HashMap<usize, Vec<usize>>,
    frame_boxes: Boxes,
    area_boxes: Boxes,
    join: f64,
    edge_cross: Vec<(usize, Vec3)>,
    edge_cross_boxes: Boxes,
    active_list: Vec<usize>,
    active_boxes: Boxes,
    // Faces.
    shared: Vec<Vec3>,
    faces: Vec<FaceWork>,
    panel_loops: Vec<(usize, Vec<usize>)>,
    triangled: Vec<String>,
    not_joined: Vec<String>,
    long_edges: Vec<String>,
    elems: Vec<(usize, Vec<usize>, Vec<usize>)>,
    seg_h: BTreeMap<(usize, usize), f64>,
    seg_graded: BTreeMap<(usize, usize), Option<usize>>,
    seg_pts: HashMap<(usize, usize), Vec<usize>>,
    // Elements, close points, frame crossings.
    one_point: Vec<(usize, usize)>,
    body: Vec<usize>,
    supported_body: HashSet<usize>,
    ties: Vec<(usize, usize)>,
    flat_areas: HashSet<usize>,
    cross_ids: Vec<usize>,
    forced: HashMap<&'a Id, Vec<usize>>,
    solid: Vec<&'a Frame>,
    // Analysis joints and shell elements.
    name: Vec<Option<Id>>,
    mesh_joints: Vec<MeshJoint>,
    /// The analysis model, from the analysis joints on.
    am: Option<Model>,
    taken: HashSet<Id>,
    next_joint: usize,
    parent: HashMap<Id, Id>,
    object_ids: HashSet<Id>,
    shell_info: Vec<MeshElement>,
    element_of_area: HashMap<Id, Vec<Id>>,
    used_ids: HashSet<Id>,
    // Frames, loads.
    pieces: Vec<(Id, Vec<Id>)>,
    frame_info: Vec<MeshElement>,
    piece_of: HashMap<Id, Vec<(Id, f64, f64)>>,
    split_offsets: HashMap<Id, [f64; 2]>,
    hinge_links: BTreeMap<Id, (Id, usize)>,
    named: Vec<(usize, Id)>,
    host_of_area: HashMap<&'a Id, usize>,
    plans: HashMap<usize, panels::Plan>,
    load_frames: Vec<&'a Frame>,
    tributary_used: Vec<Id>,
    added_supports: usize,
}

struct FaceWork {
    host: usize,
    outer: Vec<usize>,
    holes: Vec<Vec<usize>>,
    /// Areas covering the face (their loads act on its elements).
    cover: Vec<usize>,
}

/// Whether two polygons (in one plane, 2D) overlap: a corner of one inside the other, or edges crossing.
pub(crate) fn polygons_overlap(a: &[P2], b: &[P2], tol: f64) -> bool {
    let strictly = |p: P2, poly: &[P2]| {
        geom::inside(p, poly, 0.0)
            && (0..poly.len()).all(|k| geom::seg_dist(p, poly[k], poly[(k + 1) % poly.len()]) > tol)
    };
    if a.iter().any(|p| strictly(*p, b)) || b.iter().any(|p| strictly(*p, a)) {
        return true;
    }
    for i in 0..a.len() {
        for j in 0..b.len() {
            let (p, q) = (a[i], a[(i + 1) % a.len()]);
            let (r, s) = (b[j], b[(j + 1) % b.len()]);
            if let Some((t, u)) = geom::seg_cross(p, q, r, s, 0.0) {
                let (lp, lr) = (geom::dist(p, q), geom::dist(r, s));
                if t * lp > tol && (1.0 - t) * lp > tol && u * lr > tol && (1.0 - u) * lr > tol {
                    return true;
                }
            }
        }
    }
    // The same polygon (or one exactly on the other) overlaps too.
    let centroid = |p: &[P2]| {
        geom::scale(
            p.iter().fold([0.0, 0.0], |s, q| geom::add(s, *q)),
            1.0 / p.len() as f64,
        )
    };
    strictly(centroid(a), b) || strictly(centroid(b), a)
}

/// Merge tolerance of a model: 1e-6 of the size of the box round its joints.
pub(crate) fn model_tol(xyz: &[Vec3]) -> f64 {
    let (mut lo, mut hi) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for p in xyz {
        for d in 0..3 {
            lo[d] = lo[d].min(p[d]);
            hi[d] = hi[d].max(p[d]);
        }
    }
    let span = if xyz.is_empty() {
        1.0
    } else {
        geom::dist3(lo, hi).max(1e-9)
    };
    1e-6 * span
}

/// The distance within which the mesh takes a joint as on a line, and two points as one: 1e-6 of the model's size, and at
/// least the distance within which a joint is tied to an area's edge (0.1 mm), in both directions of the plane. With
/// coordinates rounded to that, a joint drawn on an edge lies a little off it, and objects that touch would come apart.
pub(crate) fn mesh_tol(model: &Model, xyz: &[Vec3]) -> f64 {
    let both = std::f64::consts::SQRT_2;
    model_tol(xyz).max(both * model.edge_tie().min(0.1 * model.units.frame_join()))
}

/// Runs the mesh step. A model with `"mesh": "off"` is read as every area set to no mesh (one element
/// each). Areas with a stored mesh keep it (see [`crate::stored`]).
pub fn mesh(model: &Model) -> Result<Meshed, Error> {
    model.check_format()?;
    let (fitted, load_note) = model.with_fitted_frame_loads();
    let model = &*crate::section::resolve(&fitted)?;
    // Groups name the model's objects; the analysis model has others (pieces) and needs none.
    model.check_stages()?;
    let expanded = model.with_patterns()?;
    let model = &*expanded;
    let model = &*if model.groups.is_empty() {
        std::borrow::Cow::Borrowed(model)
    } else {
        model.check_groups()?;
        let mut m = model.clone();
        m.groups.clear();
        std::borrow::Cow::Owned(m)
    };

    let drawn = model;
    let (zoned, zone_note) = crate::stiff_zone::add(model)?;
    let model = &*zoned;
    // A stored subdivision must not change a fiber hinge's length or multiplicity.
    let mut without_stored;
    let model = if model.areas.iter().any(|a| {
        a.user_mesh.is_some()
            && model
                .area_section(&a.section)
                .is_some_and(|s| model.area_has_fiber_wall(a, s))
    }) {
        without_stored = model.clone();
        for a in &mut without_stored.areas {
            if model
                .area_section(&a.section)
                .is_some_and(|s| model.area_has_fiber_wall(a, s))
            {
                a.user_mesh = None;
            }
        }
        &without_stored
    } else {
        model
    };
    let mut m = if model.areas.iter().any(|a| a.user_mesh.is_some()) {
        let mut clock = osab_solver::timing::Clock::new();
        let (work, stored) = crate::stored::expand(model)?;
        clock.lap("mesh: stored meshes expanded");
        let mut m = mesh_objects(&work)?;
        clock = osab_solver::timing::Clock::new();
        stored.restore(&mut m);
        clock.lap("mesh: stored meshes restored");
        m
    } else {
        mesh_objects(model)?
    };
    stages::finish(drawn, &mut m)?;
    wall_sections(model, &mut m);
    own_joints_by_corners_only(drawn, &mut m.model);
    null_floor_diaphragms(drawn, &mut m.model);
    m.notes.extend(load_note);
    m.notes.extend(zone_note);
    m.notes.extend(through::note(drawn, &m));
    // The stiff zones' corner joints are not the user's: list them with the joints the mesh step made.
    if model.nodes.len() > drawn.nodes.len() {
        let drawn_ids: HashSet<&Id> = drawn.nodes.iter().map(|n| &n.id).collect();
        let used: HashSet<&Id> = m.model.nodes.iter().map(|n| &n.id).collect();
        for n in model
            .nodes
            .iter()
            .filter(|n| !drawn_ids.contains(&n.id) && used.contains(&n.id))
        {
            m.info.joints.push(osab_solver::results::MeshJoint {
                id: n.id.clone(),
                x: n.x,
                y: n.y,
                z: n.z,
            });
        }
    }
    let mut clock = osab_solver::timing::Clock::new();
    m.notes.extend(apart::note(&m));
    clock.lap("mesh: objects that lie apart");
    Ok(m)
}

fn mesh_objects(model: &Model) -> Result<Meshed, Error> {
    let mut clock = osab_solver::timing::Clock::new();
    // A model whose mesh setting is "off" (older files): every area is set to no mesh, one element
    // each; frames are still split at the joints, frames and area edges they meet.
    let unmeshed;
    let model = if matches!(model.mesh, Some(MeshSetting::Word(_))) {
        let mut m = model.clone();
        m.mesh = None;
        for a in &mut m.areas {
            a.mesh = Some(AreaMesh::Word(AreaMeshWord::None));
        }
        unmeshed = m;
        &unmeshed
    } else {
        model
    };
    let settings = match &model.mesh {
        Some(MeshSetting::Auto(s)) => s.clone(),
        _ => MeshSettings::default(),
    };
    let size0 = default_size(&model.units.length);
    let floor_size = settings.floor_size.unwrap_or(size0);
    let wall_size = settings.wall_size.unwrap_or(size0);
    for (what, v) in [("floor_size", floor_size), ("wall_size", wall_size)] {
        if !(v > 0.0 && v.is_finite()) {
            return Err(invalid(format!("mesh: {what} must be > 0")));
        }
    }
    let (obj, reversed) = model.oriented();
    let mut notes = Vec::new();
    if !reversed.is_empty() {
        let ids: Vec<String> = reversed.iter().map(|id| id.to_string()).collect();
        notes.push(format!(
            "Reversed so that end i is the lower end (then the lower X, then the lower Y): frames {}",
            ids.join(", ")
        ));
    }
    let node_index: HashMap<&Id, usize> = obj
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| (&n.id, i))
        .collect();
    for a in &obj.areas {
        if a.nodes.len() < 3 {
            return Err(invalid(format!(
                "area {}: give at least 3 corner joints",
                a.id
            )));
        }
        for id in &a.nodes {
            if !node_index.contains_key(id) {
                return Err(invalid(format!("area {}: unknown node {id}", a.id)));
            }
        }
    }
    for f in &obj.frames {
        for id in &f.nodes {
            if !node_index.contains_key(id) {
                return Err(invalid(format!("frame {}: unknown node {id}", f.id)));
            }
        }
    }
    let xyz: Vec<Vec3> = obj.nodes.iter().map(coords).collect();
    let tol = mesh_tol(&obj, &xyz);
    let mut points = Points::new(tol);
    // Drawn joints so close that they are one point of the mesh: the first of them, and the other.
    let mut one_point = Vec::new();
    for (i, p) in xyz.iter().enumerate() {
        let at = points.add_joint(*p, i);
        if let Some(first) = points.joint[at].filter(|&j| j != i) {
            one_point.push((first, i));
        }
    }

    clock.lap("mesh: setup");
    let mut build = Build {
        clock,
        obj: &obj,
        settings,
        floor_size,
        wall_size,
        notes,
        node_index,
        xyz,
        tol,
        points,
        one_point,
        active: HashSet::new(),
        joint_boxes: Boxes::new(Vec::new()),
        held: HashSet::new(),
        frame_ends: Vec::new(),
        corner_of: Vec::new(),
        hosts: Vec::new(),
        opening_of: Vec::new(),
        host_boxes: Boxes::new(Vec::new()),
        host_of_area_index: Vec::new(),
        base_of: Vec::new(),
        group_members: HashMap::new(),
        frame_boxes: Boxes::new(Vec::new()),
        area_boxes: Boxes::new(Vec::new()),
        join: 0.0,
        edge_cross: Vec::new(),
        edge_cross_boxes: Boxes::new(Vec::new()),
        active_list: Vec::new(),
        active_boxes: Boxes::new(Vec::new()),
        shared: Vec::new(),
        faces: Vec::new(),
        panel_loops: Vec::new(),
        triangled: Vec::new(),
        not_joined: Vec::new(),
        long_edges: Vec::new(),
        elems: Vec::new(),
        seg_h: BTreeMap::new(),
        seg_graded: BTreeMap::new(),
        seg_pts: HashMap::new(),
        body: Vec::new(),
        supported_body: HashSet::new(),
        ties: Vec::new(),
        flat_areas: HashSet::new(),
        cross_ids: Vec::new(),
        forced: HashMap::new(),
        solid: Vec::new(),
        name: Vec::new(),
        mesh_joints: Vec::new(),
        am: None,
        taken: HashSet::new(),
        next_joint: 0,
        parent: HashMap::new(),
        object_ids: HashSet::new(),
        shell_info: Vec::new(),
        element_of_area: HashMap::new(),
        used_ids: HashSet::new(),
        pieces: Vec::new(),
        frame_info: Vec::new(),
        piece_of: HashMap::new(),
        split_offsets: HashMap::new(),
        hinge_links: BTreeMap::new(),
        named: Vec::new(),
        host_of_area: HashMap::new(),
        plans: HashMap::new(),
        load_frames: Vec::new(),
        tributary_used: Vec::new(),
        added_supports: 0,
    };
    joints_to_pass_through(&mut build);
    planes::planes(&mut build)?;
    planes::openings(&mut build)?;
    planes::overlaps(&mut build);
    grids::grids(&mut build);
    segments::segments(&mut build);
    faces::pass_1(&mut build);
    faces::pass_2(&mut build)?;
    faces::shared_edges(&mut build);
    elements::elements(&mut build)?;
    elements::close_points(&mut build);
    segments::frame_crossings(&mut build);
    joints::analysis_joints(&mut build);
    joints::shells(&mut build);
    frames::frames(&mut build)?;
    loads::membrane_transfer(&mut build)?;
    stages::floors(&build)?;
    loads::loads(&mut build)?;
    loads::edge_restraints(&mut build)?;
    Ok(finish::finish(build))
}

// Floors are meshed along frames with *Include in mesh* (the default; null frames too).
fn meshing(f: &Frame) -> bool {
    f.in_mesh != Some(false)
}

/// Joints the floor mesh must pass through and, for the Rectangular floor mesh, the joints held, each joint's
/// frames' other ends and the areas each joint is a corner of.
fn joints_to_pass_through(build: &mut Build<'_>) {
    let (obj, xyz, node_index, tol) = (build.obj, &build.xyz, &build.node_index, build.tol);
    let clock = &mut build.clock;
    // Joints the floor mesh must pass through: ends of those frames, links, supports, springs, joints with
    // *Include in mesh* on, and joints lying on a frame (frames are split there). A joint with nothing
    // attached (one that only carries a joint load) is left out; its load goes to the joints
    // of the element it lies in (`nulls`).
    let mut active: HashSet<usize> = HashSet::new();
    // *Include in mesh* off counts only for a frame lying in an area's plane (a beam in a floor); a frame
    // that only ends at a floor (a hanging column) still has the floor meshed through its end
    //.
    let in_an_area_plane = |f: &Frame| -> bool {
        let (a, b) = (xyz[node_index[&f.nodes[0]]], xyz[node_index[&f.nodes[1]]]);
        obj.areas.iter().filter(|x| x.nodes.len() >= 3).any(|x| {
            let p: Vec<Vec3> = x.nodes.iter().map(|id| xyz[node_index[id]]).collect();
            let mut n = [0.0; 3];
            for k in 0..p.len() {
                let (u, v) = (p[k], p[(k + 1) % p.len()]);
                n = axes::add(n, axes::cross(u, v));
            }
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            len > 0.0 && {
                let n = axes::scale(n, 1.0 / len);
                let off = |q: Vec3| axes::dot(n, axes::sub(q, p[0])).abs();
                off(a) <= tol && off(b) <= tol
            }
        })
    };
    for f in obj
        .frames
        .iter()
        .filter(|f| meshing(f) || !in_an_area_plane(f))
    {
        active.extend(f.nodes.iter().map(|id| node_index[id]));
    }
    for l in &obj.links {
        active.extend(l.nodes.iter().filter_map(|id| node_index.get(id).copied()));
    }
    for s in &obj.supports {
        active.extend(node_index.get(&s.node).copied());
    }
    for s in &obj.springs {
        active.extend(node_index.get(&s.node).copied());
    }
    // A joint in a rigid diaphragm counts as attached (it is held by the constraint); a semi-rigid one
    // ties nothing.
    let rigid =
        |d: &osab_solver::model::Id| obj.diaphragms.iter().any(|x| &x.id == d && !x.semi_rigid);
    for (j, n) in obj.nodes.iter().enumerate() {
        if n.in_mesh == Some(true) || n.diaphragm.as_ref().is_some_and(rigid) {
            active.insert(j);
        }
    }
    let joint_boxes = Boxes::new(xyz.iter().map(|p| [*p; 2]).collect());
    for f in obj.frames.iter().filter(|f| meshing(f) && !f.is_null()) {
        let (a, b) = (xyz[node_index[&f.nodes[0]]], xyz[node_index[&f.nodes[1]]]);
        let len = geom::dist3(a, b);
        for j in joint_boxes.meeting(&boxes::around([a, b], 2.0 * tol)) {
            if geom::on_segment3(xyz[j], a, b, tol)
                .is_some_and(|t| t * len > tol && (1.0 - t) * len > tol)
            {
                active.insert(j);
            }
        }
    }
    // For the Rectangular floor mesh: joints held by something other than frames, the other ends of each
    // joint's frames, and the areas each joint is a corner of. A null frame's end j (in end order)
    // counts as held: its lines are kept like a column's.
    let on_frame: HashSet<usize> = obj
        .frames
        .iter()
        .flat_map(|f| f.nodes.iter().map(|id| node_index[id]))
        .collect();
    let held: HashSet<usize> = active
        .iter()
        .copied()
        .filter(|j| !on_frame.contains(j))
        .chain(
            obj.supports
                .iter()
                .map(|s| &s.node)
                .chain(obj.springs.iter().map(|s| &s.node))
                .chain(obj.links.iter().flat_map(|l| l.nodes.iter()))
                .chain(
                    obj.frames
                        .iter()
                        .filter(|f| f.is_null() && meshing(f))
                        .map(|f| &f.nodes[1]),
                )
                .filter_map(|id| node_index.get(id).copied()),
        )
        .collect();
    let mut frame_ends: Vec<Vec<usize>> = vec![Vec::new(); obj.nodes.len()];
    for f in obj.frames.iter().filter(|f| !f.is_null()) {
        let (a, b) = (node_index[&f.nodes[0]], node_index[&f.nodes[1]]);
        frame_ends[a].push(b);
        frame_ends[b].push(a);
    }
    let mut corner_of: Vec<Vec<usize>> = vec![Vec::new(); obj.nodes.len()];
    for (ai, a) in obj.areas.iter().enumerate().filter(|(_, a)| !a.is_null()) {
        for id in &a.nodes {
            corner_of[node_index[id]].push(ai);
        }
    }

    clock.lap("mesh: joints to pass through");
    build.active = active;
    build.joint_boxes = joint_boxes;
    build.held = held;
    build.frame_ends = frame_ends;
    build.corner_of = corner_of;
}

/// Point on the first of two 3D segments where they cross (both strictly inside, more than `tol` from their
/// ends), if they pass within `reach` of each other.
fn crossing3(a: Vec3, b: Vec3, c: Vec3, d: Vec3, tol: f64, reach: f64) -> Option<Vec3> {
    let u = axes::sub(b, a);
    let v = axes::sub(d, c);
    let w = axes::sub(a, c);
    let (uu, uv, vv, uw, vw) = (
        axes::dot(u, u),
        axes::dot(u, v),
        axes::dot(v, v),
        axes::dot(u, w),
        axes::dot(v, w),
    );
    let den = uu * vv - uv * uv;
    if den <= 1e-12 * uu * vv {
        return None;
    }
    let s = (uv * vw - vv * uw) / den;
    let t = (uu * vw - uv * uw) / den;
    let (lu, lv) = (uu.sqrt(), vv.sqrt());
    if s * lu <= tol || (1.0 - s) * lu <= tol || t * lv <= tol || (1.0 - t) * lv <= tol {
        return None;
    }
    let p = axes::add(a, axes::scale(u, s));
    let q = axes::add(c, axes::scale(v, t));
    (geom::dist3(p, q) <= reach).then_some(p)
}

/// Triangles (vertex indices of `arr`, counterclockwise) covering a face of an arrangement, holes left out:
/// the constrained Delaunay triangles of its corners alone.
fn panel_triangles(
    arr: &arrange::Arrangement,
    f: &arrange::Face,
) -> Result<Vec<[usize; 3]>, String> {
    let ids: Vec<usize> = std::iter::once(&f.outer)
        .chain(f.holes.iter())
        .flatten()
        .copied()
        .collect();
    let mut pts: Vec<P2> = Vec::new();
    let mut at: HashMap<usize, usize> = HashMap::new();
    for &v in &ids {
        at.entry(v).or_insert_with(|| {
            pts.push(arr.verts[v]);
            pts.len() - 1
        });
    }
    let mut fixed: Vec<[usize; 2]> = Vec::new();
    for c in std::iter::once(&f.outer).chain(f.holes.iter()) {
        for k in 0..c.len() {
            let (a, b) = (at[&c[k]], at[&c[(k + 1) % c.len()]]);
            if a != b {
                fixed.push([a, b]);
            }
        }
    }
    let outer: Vec<P2> = f.outer.iter().map(|&v| arr.verts[v]).collect();
    let holes: Vec<Vec<P2>> = f
        .holes
        .iter()
        .map(|c| c.iter().map(|&v| arr.verts[v]).collect())
        .collect();
    // A lattice far coarser than the face: no points inside, only the corners.
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in &pts {
        for d in 0..2 {
            lo[d] = lo[d].min(p[d]);
            hi[d] = hi[d].max(p[d]);
        }
    }
    let span = geom::dist(lo, hi).max(1.0);
    let h = 1e3 * span;
    let (tp, tris) = tri::triangles(&tri::Input {
        pts,
        fixed_edges: fixed,
        outer: &outer,
        holes: &holes,
        h,
        origin: [lo[0] - 0.5 * h, lo[1] - 0.5 * h],
        hot: &[],
    })?;
    let back: HashMap<usize, usize> = at.iter().map(|(&v, &k)| (k, v)).collect();
    tris.into_iter()
        .map(|t| {
            t.iter()
                .map(|&k| {
                    back.get(&k)
                        .copied()
                        .ok_or_else(|| format!("a point was added inside ({:?})", tp[k]))
                })
                .collect::<Result<Vec<usize>, String>>()
                .map(|v| [v[0], v[1], v[2]])
        })
        .collect()
}

/// The arrangement of a floor's lines with every loose line or tree of lines (a wall or beam inside the floor
/// that touches nothing else) joined to the rest by one more line, so that the faces' walks take it in and
/// their meshes share its joints. The joining line carries a loose end straight on to the first other line it
/// meets (the shortest such continuation of the tree; ended on a vertex within the joining distance). Returns
/// the arrangement and whether a loose tree was left (after 8 rounds).
fn arrange_joined(
    segs: &mut Vec<[P2; 2]>,
    keys: &[P2],
    corners: &[P2],
    holes: &[Vec<P2>],
    tol: f64,
    join: f64,
) -> (arrange::Arrangement, bool) {
    let mut arr = arrange::arrange(segs, keys, corners, holes, tol);
    for _ in 0..8 {
        if arr.loose.is_empty() {
            return (arr, false);
        }
        // Edges the joining lines may end on: the faces' walks and the other loose trees.
        let edges_of = |c: &Vec<usize>| -> Vec<(usize, usize)> {
            (0..c.len())
                .map(|k| (c[k], c[(k + 1) % c.len()]))
                .filter(|(a, b)| a != b)
                .collect()
        };
        let face_edges: Vec<(usize, usize)> = arr
            .faces
            .iter()
            .flat_map(|f| std::iter::once(&f.outer).chain(f.holes.iter()))
            .flat_map(edges_of)
            .collect();
        let mut added = false;
        for (t, tree) in arr.loose.iter().enumerate() {
            let mine: HashSet<usize> = tree.iter().copied().collect();
            let targets: Vec<(usize, usize)> = face_edges
                .iter()
                .copied()
                .chain(
                    arr.loose
                        .iter()
                        .enumerate()
                        .filter(|&(u, _)| u != t)
                        .flat_map(|(_, c)| edges_of(c)),
                )
                .filter(|(a, b)| !mine.contains(a) && !mine.contains(b))
                .collect();
            let n = tree.len();
            let mut best: Option<(f64, [P2; 2])> = None;
            for k in 0..n {
                let (prev, leaf, next) = (tree[(k + n - 1) % n], tree[k], tree[(k + 1) % n]);
                // A leaf: the walk turns straight back there.
                if prev != next {
                    continue;
                }
                let (p, q) = (arr.verts[leaf], arr.verts[prev]);
                let d = geom::sub(p, q);
                let l = geom::norm(d);
                if l <= tol {
                    continue;
                }
                let dir = geom::scale(d, 1.0 / l);
                if let Some((t, end)) = ray_to_edges(&arr.verts, &targets, p, dir, tol, join) {
                    if best.is_none_or(|b| shorter((t, p), (b.0, b.1[0]), tol)) {
                        best = Some((t, [p, end]));
                    }
                }
            }
            // No continuation meets anything: the nearest vertex of another line, from the tree's first
            // point by position.
            if best.is_none() {
                let p = tree
                    .iter()
                    .map(|&v| arr.verts[v])
                    .min_by(|a, b| lower(*a, *b, tol))
                    .unwrap();
                for v in targets.iter().flat_map(|&(a, b)| [a, b]) {
                    let q = arr.verts[v];
                    let d = geom::dist(q, p);
                    if best.is_none_or(|b| shorter((d, q), (b.0, b.1[1]), tol)) {
                        best = Some((d, [p, q]));
                    }
                }
            }
            if let Some((_, line)) = best {
                segs.push(line);
                added = true;
            }
        }
        if !added {
            break;
        }
        arr = arrange::arrange(segs, keys, corners, holes, tol);
    }
    let left = !arr.loose.is_empty();
    (arr, left)
}

/// Points by position (x, then y; coordinates within `tol` count as equal).
fn lower(a: P2, b: P2, tol: f64) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    if a[0] < b[0] - tol {
        Less
    } else if a[0] > b[0] + tol {
        Greater
    } else if a[1] < b[1] - tol {
        Less
    } else if a[1] > b[1] + tol {
        Greater
    } else {
        Equal
    }
}

/// Whether length `a.0` (of a line at point `a.1`) is shorter than `b.0`: lengths within `tol` count as equal
/// and the lower point (by position) wins, so a choice between equal lines depends on the geometry, not on
/// round-off or the order they come in.
fn shorter(a: (f64, P2), b: (f64, P2), tol: f64) -> bool {
    a.0 < b.0 - tol || (a.0 <= b.0 + tol && lower(a.1, b.1, tol) == std::cmp::Ordering::Less)
}

/// The nearest point where the ray from `p` along `dir` meets one of `edges`, as (distance, point); a point
/// within `join` of an edge's end is moved onto that end.
fn ray_to_edges(
    verts: &[P2],
    edges: &[(usize, usize)],
    p: P2,
    dir: P2,
    tol: f64,
    join: f64,
) -> Option<(f64, P2)> {
    let mut best: Option<(f64, P2)> = None;
    for &(a, b) in edges {
        let (pa, pb) = (verts[a], verts[b]);
        let s = geom::sub(pb, pa);
        let den = geom::cross(dir, s);
        let ls = geom::norm(s);
        if den.abs() <= 1e-12 * ls {
            continue;
        }
        let w = geom::sub(pa, p);
        let t = geom::cross(w, s) / den;
        let u = geom::cross(w, dir) / den;
        let tu = tol / ls;
        if t > tol && u >= -tu && u <= 1.0 + tu && best.is_none_or(|x| t < x.0) {
            let hit = geom::add(p, geom::scale(dir, t));
            let end = [pa, pb]
                .into_iter()
                .filter(|e| geom::dist(*e, hit) <= join)
                .min_by(|x, y| geom::dist(*x, hit).total_cmp(&geom::dist(*y, hit)))
                .unwrap_or(hit);
            best = Some((t, end));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A beam inside a floor whose two ends are as far from the floor's edges (to 1e-9, round-off of a
    /// centred beam): the joining line is chosen by position (the end with the lower x), not by the last
    /// digit, so every pass of the mesh step makes the same one.
    #[test]
    fn equal_continuations_are_chosen_by_position() {
        let corners = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 6.0], [0.0, 6.0]];
        let mut segs: Vec<[P2; 2]> = (0..4).map(|k| [corners[k], corners[(k + 1) % 4]]).collect();
        segs.push([[3.0, 3.0], [7.0 + 1e-9, 3.0]]);
        let (arr, left) = arrange_joined(&mut segs, &[], &corners, &[], 1e-6, 1e-3);
        assert!(!left && arr.loose.is_empty());
        assert_eq!(segs.len(), 6, "{segs:?}");
        assert_eq!(segs[5], [[3.0, 3.0], [0.0, 3.0]], "{segs:?}");
    }

    #[test]
    fn a_panel_left_not_convex_becomes_triangles_covering_it() {
        // An L-shaped face with a square hole: triangles of its corners only, covering its area.
        let verts: Vec<P2> = vec![
            [0.0, 0.0],
            [4.0, 0.0],
            [4.0, 2.0],
            [2.0, 2.0],
            [2.0, 4.0],
            [0.0, 4.0],
            [0.5, 0.5],
            [0.5, 1.0],
            [1.0, 1.0],
            [1.0, 0.5],
        ];
        let f = arrange::Face {
            outer: (0..6).collect(),
            holes: vec![vec![6, 7, 8, 9]],
            inside: [0.2, 0.2],
        };
        let arr = arrange::Arrangement {
            verts: verts.clone(),
            faces: Vec::new(),
            loose: Vec::new(),
        };
        let tris = panel_triangles(&arr, &f).unwrap();
        let area: f64 = tris
            .iter()
            .map(|t| {
                let p: Vec<P2> = t.iter().map(|&v| verts[v]).collect();
                let a = geom::area(&p);
                assert!(a > 0.0, "counterclockwise: {t:?}");
                a
            })
            .sum();
        assert!((area - (12.0 - 0.25)).abs() < 1e-12, "{area}");
        // Corners + 2 x holes - 2.
        assert_eq!(tris.len(), 10, "{tris:?}");
    }
}
