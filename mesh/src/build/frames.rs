//! The frames split at every connected joint along them and where frames cross: the pieces, their end
//! releases, end offsets, joint offsets and nonprismatic parts, and rigid ties of joints closer than the joining
//! distance along a frame.

use std::collections::{HashMap, HashSet};

use osab_solver::axes;
use osab_solver::model::{EndOffsets, Frame, Id, LinkKind, Model, Release, Releases};
use osab_solver::results::{MeshElement, MeshJoint};
use osab_solver::Error;

use super::{body_of, hinges, joints, Build};
use crate::boxes::{self, Boxes};
use crate::geom;
use crate::points::Points;

/// Frames split into pieces, the pieces' offsets fitted to their lengths.
pub(super) fn frames(build: &mut Build<'_>) -> Result<(), Error> {
    let (obj, xyz, node_index, tol, join) = (
        build.obj,
        &build.xyz,
        &build.node_index,
        build.tol,
        build.join,
    );
    let (active, ties, cross_ids) = (&build.active, &build.ties, &build.cross_ids);
    let (forced, solid) = (&build.forced, &build.solid);
    let (taken, object_ids, points) = (&build.taken, &build.object_ids, &build.points);
    let mut name = std::mem::take(&mut build.name);
    let mut mesh_joints = std::mem::take(&mut build.mesh_joints);
    let mut am = build.am.take().unwrap();
    let mut body = std::mem::take(&mut build.body);
    let mut supported_body = std::mem::take(&mut build.supported_body);
    let mut used_ids = std::mem::take(&mut build.used_ids);
    let (next_joint, notes, clock) = (&mut build.next_joint, &mut build.notes, &mut build.clock);
    let fresh = |base: &Id, k: usize, used: &mut HashSet<Id>| -> Id {
        joints::fresh_id(base, k, used, object_ids)
    };
    // Frames split at every connected joint along them (mesh joints, other frames' joints) and where
    // frames cross.
    let connected: Vec<usize> = (0..points.len())
        .filter(|&i| name[i].is_some() || points.joint[i].is_some_and(|j| active.contains(&j)))
        .collect();
    am.frames.clear();
    let mut pieces: Vec<(Id, Vec<Id>)> = Vec::new();
    let mut frame_info: Vec<MeshElement> = Vec::new();
    let mut piece_of: HashMap<Id, Vec<(Id, f64, f64)>> = HashMap::new();
    // End length offsets belong to the object (automatic ones come from the objects meeting at
    // its ends): every piece gets the part of them that lies on it, as given lengths.
    let object_offsets: HashMap<&Id, [f64; 2]> = obj
        .frames
        .iter()
        .zip(obj.end_offsets())
        .map(|(f, o)| (&f.id, o))
        .collect();
    let mut split_offsets: HashMap<Id, [f64; 2]> = HashMap::new();
    // The points a frame may pass through, and their boxes for finding the ones near a frame.
    let stops_at: Vec<usize> = connected.iter().chain(cross_ids.iter()).copied().collect();
    let stop_boxes = Boxes::new(stops_at.iter().map(|&i| [points.xyz[i]; 2]).collect());
    // Rigid bodies among the points (object joints by their bodies so far, other points alone) and the
    // bodies with a support, for the ties of joints closer than the joining distance along a frame.
    let mut frame_body: HashMap<usize, usize> = HashMap::new();
    let n_obj = obj.nodes.len();
    let mut frame_ties: Vec<(usize, usize)> = Vec::new();
    let mut next_hinge: usize = 1;
    let mut any_hinge = false;
    let mut hinge_links: HashMap<(Id, usize), Id> = HashMap::new();
    for f in solid.iter().copied() {
        let (ia, ib) = (
            points.find(xyz[node_index[&f.nodes[0]]]).unwrap(),
            points.find(xyz[node_index[&f.nodes[1]]]).unwrap(),
        );
        let (a, b) = (points.xyz[ia], points.xyz[ib]);
        let len = geom::dist3(a, b);
        // A connected joint within the joining distance (1 mm), or within 7e-4 of the frame's length, of the
        // frame's line splits it there: a beam ending a few millimetres off a girder is framed into it (joined up
        // to 4.15 mm off a 6 m beam and 8.25 mm off a 12 m one, not 4.25 and 9 mm, whatever the merge tolerance;
        // docs/SOURCES.md).
        let line_join = join.max(7e-4 * len);
        let mut on: Vec<(f64, usize)> = stop_boxes
            .meeting(&boxes::around([a, b], line_join + 1e-9 * len))
            .into_iter()
            .map(|k| stops_at[k])
            .filter(|&i| i != ia && i != ib)
            .filter_map(|i| geom::on_segment3(points.xyz[i], a, b, line_join).map(|t| (t, i)))
            .chain(forced.get(&f.id).into_iter().flatten().map(|&i| {
                let d = axes::sub(b, a);
                (axes::dot(axes::sub(points.xyz[i], a), d) / (len * len), i)
            }))
            .filter(|&(t, _)| t * len > tol && (1.0 - t) * len > tol)
            .collect();
        on.sort_by(|x, y| x.0.total_cmp(&y.0));
        on.dedup_by(|x, y| x.1 == y.1);
        // A stop closer than the joining distance to the one before it (or to the frame's end) makes no
        // piece (one a fraction of a millimetre long, maybe square to the frame, is some 1e10 times stiffer
        // than its neighbours): the frame keeps one of the two joints, an end or else the one nearer its
        // line, and the other is tied to it rigidly, as two object joints on a floor's edge are. Not where
        // the two rigid bodies both have a support, or are one already.
        let off = |i: usize| {
            let p = axes::sub(points.xyz[i], a);
            let d = axes::sub(b, a);
            let along = axes::dot(p, d) / (len * len);
            geom::dist3(points.xyz[i], axes::add(a, axes::scale(d, along)))
        };
        let end = |i: usize| i == ia || i == ib;
        let mut kept: Vec<(f64, usize)> = vec![(0.0, ia)];
        for (t, i) in on.into_iter().chain([(1.0, ib)]) {
            let k = kept.last().unwrap().1;
            if !(end(k) && end(i)) && geom::dist3(points.xyz[k], points.xyz[i]) < join {
                let (rk, ri) = (
                    frame_root(body_key(k, points, n_obj, &mut body), &frame_body),
                    frame_root(body_key(i, points, n_obj, &mut body), &frame_body),
                );
                if rk != ri && !(supported_body.contains(&rk) && supported_body.contains(&ri)) {
                    frame_body.insert(rk, ri);
                    if supported_body.contains(&rk) {
                        supported_body.insert(ri);
                    }
                    frame_ties.push((k, i));
                    if end(i) || (!end(k) && off(i) < off(k)) {
                        kept.pop();
                        kept.push((t, i));
                    }
                    continue;
                }
            }
            kept.push((t, i));
        }
        let on: Vec<(f64, usize)> = kept[1..kept.len() - 1].to_vec();
        // Hinged frames: split at structural stops and backbone hinges on the clear length, with `~hingeN` links.
        let has_backbone_hinge = f.hinges.iter().any(|h| {
            obj.hinge_entry(&h.property).is_none_or(|e| {
                !e.is_capacity() || e.kind() == osab_solver::model::HingeKind::FiberFrame
            })
        });
        if has_backbone_hinge {
            any_hinge = true;
            let mut base_stops = Vec::with_capacity(on.len() + 2);
            base_stops.push((
                0.0,
                joints::name_joint(
                    ia,
                    &mut name,
                    &mut am,
                    &mut mesh_joints,
                    next_joint,
                    taken,
                    points,
                ),
                points.xyz[ia],
            ));
            for (t, pt) in on {
                base_stops.push((
                    t,
                    joints::name_joint(
                        pt,
                        &mut name,
                        &mut am,
                        &mut mesh_joints,
                        next_joint,
                        taken,
                        points,
                    ),
                    points.xyz[pt],
                ));
            }
            base_stops.push((
                1.0,
                joints::name_joint(
                    ib,
                    &mut name,
                    &mut am,
                    &mut mesh_joints,
                    next_joint,
                    taken,
                    points,
                ),
                points.xyz[ib],
            ));
            let mut hctx = hinges::HingeCtx {
                obj,
                object_offsets: &object_offsets,
                tol,
                join,
                taken,
                next_joint,
                next_hinge: &mut next_hinge,
                am: &mut am,
                mesh_joints: &mut mesh_joints,
                notes,
                hinge_links: &mut hinge_links,
            };
            let segs = hinges::split_hinged_frame(f, &base_stops, &mut hctx)?;
            const FIBER_RIGID_SCALE: f64 = 1e6;
            let apply_seg_modifiers =
                |base: osab_solver::model::FrameModifiers, seg: &hinges::Segment| {
                    let mut m = base;
                    if seg.rigid_axes[0] {
                        m.A *= FIBER_RIGID_SCALE;
                    }
                    if seg.rigid_axes[1] {
                        m.I22 *= FIBER_RIGID_SCALE;
                        m.As3 *= FIBER_RIGID_SCALE;
                    } else if (seg.shear_scale[1] - 1.0).abs() > 1e-12 {
                        m.As3 *= seg.shear_scale[1];
                    }
                    if seg.rigid_axes[2] {
                        m.I33 *= FIBER_RIGID_SCALE;
                        m.As2 *= FIBER_RIGID_SCALE;
                    } else if (seg.shear_scale[0] - 1.0).abs() > 1e-12 {
                        m.As2 *= seg.shear_scale[0];
                    }
                    m
                };
            if segs.len() == 1 {
                let seg = &segs[0];
                let modifiers = apply_seg_modifiers(f.modifiers, seg);
                am.frames.push(Frame {
                    nodes: seg.nodes.clone(),
                    modifiers,
                    end_offsets: piece_offsets(&object_offsets, f, 0.0, len, len, [false; 2]),
                    hinges: Vec::new(),
                    ..f.clone()
                });
                piece_of.insert(f.id.clone(), vec![(f.id.clone(), 0.0, len)]);
            } else {
                let mut ids = Vec::new();
                let mut list = Vec::new();
                let last = segs.len() - 1;
                for (k, seg) in segs.iter().enumerate() {
                    let id = fresh(&f.id, k + 1, &mut used_ids);
                    let releases = piece_releases(f, k, last);
                    let modifiers = apply_seg_modifiers(f.modifiers, seg);
                    am.frames.push(Frame {
                        id: id.clone(),
                        nodes: seg.nodes.clone(),
                        releases,
                        modifiers,
                        end_offsets: piece_offsets(
                            &object_offsets,
                            f,
                            seg.t0 * len,
                            seg.t1 * len,
                            len,
                            [
                                k == 0 && bending(&f.releases.i),
                                k == last && bending(&f.releases.j),
                            ],
                        ),
                        object: Some(f.id.clone()),
                        insertion: f.insertion.map(|ins| ins.piece(seg.t0, seg.t1)),
                        nonprismatic_part: nonprismatic_part(
                            obj,
                            &object_offsets,
                            f,
                            seg.t0 * len,
                            seg.t1 * len,
                            len,
                        ),
                        hinges: Vec::new(),
                        ..f.clone()
                    });
                    frame_info.push(MeshElement {
                        id: id.clone(),
                        parent: f.id.clone(),
                        nodes: seg.nodes.to_vec(),
                    });
                    list.push((id.clone(), seg.t0 * len, seg.t1 * len));
                    ids.push(id);
                }
                piece_of.insert(f.id.clone(), list);
                pieces.push((f.id.clone(), ids));
                split_offsets.insert(f.id.clone(), object_offsets[&f.id]);
            }
            continue;
        }
        // No stop between the ends: the frame stays one piece under its own id.
        if on.is_empty() {
            am.frames.push(Frame {
                end_offsets: piece_offsets(&object_offsets, f, 0.0, len, len, [false; 2]),
                ..f.clone()
            });
            piece_of.insert(f.id.clone(), vec![(f.id.clone(), 0.0, len)]);
            continue;
        }
        // One piece between each two stops in turn, from end i to end j, with new ids and joint names in
        // that order.
        let mut stops = vec![(0.0, ia)];
        stops.extend(on);
        stops.push((1.0, ib));
        let mut ids = Vec::new();
        let mut list = Vec::new();
        for (k, w) in stops.windows(2).enumerate() {
            let id = fresh(&f.id, k + 1, &mut used_ids);
            let nodes = [
                joints::name_joint(
                    w[0].1,
                    &mut name,
                    &mut am,
                    &mut mesh_joints,
                    next_joint,
                    taken,
                    points,
                ),
                joints::name_joint(
                    w[1].1,
                    &mut name,
                    &mut am,
                    &mut mesh_joints,
                    next_joint,
                    taken,
                    points,
                ),
            ];
            // End releases stay at the object's own ends: end i on the first piece, end j on the last.
            let last = stops.len() - 2;
            let releases = piece_releases(f, k, last);
            am.frames.push(Frame {
                id: id.clone(),
                nodes: nodes.clone(),
                releases,
                end_offsets: piece_offsets(
                    &object_offsets,
                    f,
                    w[0].0 * len,
                    w[1].0 * len,
                    len,
                    [
                        k == 0 && bending(&f.releases.i),
                        k == last && bending(&f.releases.j),
                    ],
                ),
                object: Some(f.id.clone()),
                // Joint offsets along the frame follow a line from end i to end j.
                insertion: f.insertion.map(|ins| ins.piece(w[0].0, w[1].0)),
                nonprismatic_part: nonprismatic_part(
                    obj,
                    &object_offsets,
                    f,
                    w[0].0 * len,
                    w[1].0 * len,
                    len,
                ),
                ..f.clone()
            });
            frame_info.push(MeshElement {
                id: id.clone(),
                parent: f.id.clone(),
                nodes: nodes.to_vec(),
            });
            list.push((id.clone(), w[0].0 * len, w[1].0 * len));
            ids.push(id);
        }
        piece_of.insert(f.id.clone(), list);
        pieces.push((f.id.clone(), ids));
        split_offsets.insert(f.id.clone(), object_offsets[&f.id]);
    }
    // The joint pairs closer than the joining distance along a frame (found above) are tied rigidly, after
    // all the pieces are made, so the ties' new mesh joints are numbered after the pieces' ones.
    if !frame_ties.is_empty() {
        let mut name_of = |i: usize,
                           name: &mut Vec<Option<Id>>,
                           am: &mut Model,
                           mesh_joints: &mut Vec<MeshJoint>|
         -> Id {
            joints::name_joint(i, name, am, mesh_joints, next_joint, taken, points)
        };
        let note = tie_close_joints(
            &frame_ties,
            ties,
            obj,
            &mut name_of,
            &mut name,
            &mut am,
            &mut mesh_joints,
        );
        notes.push(note);
    }
    am.strip_capacity_hinges();
    if any_hinge {
        // Check hinge property limits before `am.hinge_properties.clear()` hides them from the
        // solver's check (and so `osab mesh` refuses them too).
        if obj.hinge_properties.iter().any(|p| !p.limits.is_empty()) {
            let mut limit_states: HashSet<&str> = HashSet::new();
            for ls in &obj.limit_states {
                if ls.id.0.is_empty() {
                    return Err(Error::Invalid(
                        "limit_states: a limit state needs a non-empty id".into(),
                    ));
                }
                if !limit_states.insert(ls.id.0.as_str()) {
                    return Err(Error::Invalid(format!(
                        "duplicate limit state id {}",
                        ls.id
                    )));
                }
            }
            for p in &obj.hinge_properties {
                for (name, &v) in &p.limits {
                    if !(v.is_finite() && v > 0.0) {
                        return Err(Error::Invalid(format!(
                            "hinge property {}: limit {name} must be a number above 0",
                            p.id
                        )));
                    }
                }
            }
            for p in &obj.hinge_properties {
                for name in p.limits.keys() {
                    if !limit_states.contains(name.as_str()) {
                        return Err(Error::Invalid(format!(
                            "hinge property {}: limit {name} names an unknown limit state",
                            p.id
                        )));
                    }
                }
            }
        }
        am.hinge_properties.retain(|p| {
            p.effective_kind() == osab_solver::model::HingeKind::FiberWall && !p.is_capacity()
        });
        for m in &mut am.monitors {
            if let (Some(f_id), Some(h_idx)) = (&m.frame, m.hinge) {
                if let Some(link_id) = hinge_links.get(&(f_id.clone(), h_idx)) {
                    m.link = Some(link_id.clone());
                    m.frame = None;
                    m.hinge = None;
                }
            }
        }
    }
    // Each piece's offsets fit its length between its joints: both are shortened in proportion when
    // they are longer, by rounding of where the piece is cut, or on an object shorter than its two
    // automatic offsets (listed in a note).
    fit_offsets(&mut am, notes);

    clock.lap("mesh: frames split, offsets");
    build.name = name;
    build.mesh_joints = mesh_joints;
    build.am = Some(am);
    build.body = body;
    build.supported_body = supported_body;
    build.used_ids = used_ids;
    build.pieces = pieces;
    build.frame_info = frame_info;
    build.piece_of = piece_of;
    build.split_offsets = split_offsets;
    build.hinge_links = hinge_links.into_iter().map(|(k, v)| (v, k)).collect();
    Ok(())
}

/// The part of a nonprismatic object's variation on its piece from s0 to s1; None for any other section.
fn nonprismatic_part(
    obj: &Model,
    object_offsets: &HashMap<&Id, [f64; 2]>,
    f: &Frame,
    s0: f64,
    s1: f64,
    len: f64,
) -> Option<osab_solver::model::NonprismaticPart> {
    // A nonprismatic object's variation runs over its clear length: each piece carries the part of it
    // that lies on its own clear part (so a split keeps the variation).
    obj.section(&f.section)?.nonprismatic.as_ref()?;
    let [oi, oj] = object_offsets[&f.id];
    let clear = (len - oi - oj).max(0.0);
    let whole = f
        .nonprismatic_part
        .unwrap_or(osab_solver::model::NonprismaticPart {
            from: 0.0,
            to: 1.0,
            length: clear,
        });
    let share = |s: f64| {
        let t = if clear > 0.0 {
            ((s - oi) / clear).clamp(0.0, 1.0)
        } else {
            0.0
        };
        whole.from + t * (whole.to - whole.from)
    };
    Some(osab_solver::model::NonprismaticPart {
        from: share(s0),
        to: share(s1),
        length: if whole.length > 0.0 {
            whole.length
        } else {
            clear
        },
    })
}

/// The end length offsets on an object's piece from s0 to s1: the part of the object's offsets that lies on it.
fn piece_offsets(
    object_offsets: &HashMap<&Id, [f64; 2]>,
    f: &Frame,
    s0: f64,
    s1: f64,
    len: f64,
    hinged: [bool; 2],
) -> Option<EndOffsets> {
    // A bending release stays on the object's first or last piece (`hinged` per end): the offset on
    // that piece reaches at most 99 % of it, so the hinge sits inside the piece and the piece keeps a
    // flexible part past it.
    let [oi, oj] = object_offsets[&f.id];
    let cap = |o: f64, h: bool| if h { o.min(0.99 * (s1 - s0)) } else { o };
    let i = cap((oi - s0).clamp(0.0, s1 - s0), hinged[0]);
    let j = cap((s1 - (len - oj)).clamp(0.0, s1 - s0), hinged[1]);
    (i > 0.0 || j > 0.0).then_some(EndOffsets::Lengths { i, j })
}

/// Whether an end's releases free a shear or a bending moment.
fn bending(r: &[Release]) -> bool {
    r.iter()
        .any(|x| matches!(x, Release::V2 | Release::V3 | Release::M2 | Release::M3))
}

/// The releases of piece k of an object cut into pieces 0 to last: end i on the first piece, end j on the last.
fn piece_releases(f: &Frame, k: usize, last: usize) -> Releases {
    Releases {
        i: if k == 0 {
            f.releases.i.clone()
        } else {
            Vec::new()
        },
        j: if k == last {
            f.releases.j.clone()
        } else {
            Vec::new()
        },
    }
}

/// The rigid-body key of mesh point x: its object joint's body root, else a number past the object joints.
fn body_key(x: usize, points: &Points, n_obj: usize, body: &mut [usize]) -> usize {
    match points.joint[x] {
        Some(j) => body_of(body, j),
        None => n_obj + x,
    }
}

/// The root of body key x among the ties already made along frames.
fn frame_root(mut x: usize, frame_body: &HashMap<usize, usize>) -> usize {
    while let Some(&y) = frame_body.get(&x) {
        x = y;
    }
    x
}

/// Rigid links for the joint pairs tied along frames, added to the analysis model; returns the note on them.
fn tie_close_joints(
    frame_ties: &[(usize, usize)],
    ties: &[(usize, usize)],
    obj: &Model,
    name_of: &mut impl FnMut(usize, &mut Vec<Option<Id>>, &mut Model, &mut Vec<MeshJoint>) -> Id,
    name: &mut Vec<Option<Id>>,
    am: &mut Model,
    mesh_joints: &mut Vec<MeshJoint>,
) -> String {
    let mut pairs: Vec<String> = Vec::new();
    for (k, &(x, y)) in frame_ties.iter().enumerate() {
        let mut id = Id(format!("~tie{}", ties.len() + k + 1));
        while obj.links.iter().any(|l| l.id == id) {
            id = Id(format!("{id}_"));
        }
        let nodes = [
            name_of(x, name, am, mesh_joints),
            name_of(y, name, am, mesh_joints),
        ];
        pairs.push(format!("{}/{}", nodes[0], nodes[1]));
        am.links.push(osab_solver::model::Link {
            id,
            kind: LinkKind::Rigid,
            nodes,
            property: None,
            angle: 0.0,
            direction: None,
        });
    }
    pairs.sort();
    let more = pairs.len().saturating_sub(20);
    pairs.truncate(20);
    format!(
        "Joints on a frame's line closer than the joining distance tied rigidly (the frame split at one of them, no piece shorter than that): {}{}",
        pairs.join(", "),
        if more > 0 { format!(" and {more} more") } else { String::new() }
    )
}

/// Each piece's end offsets shortened in proportion where they are longer than the piece (noted).
fn fit_offsets(am: &mut Model, notes: &mut Vec<String>) {
    let at: HashMap<&Id, &osab_solver::model::Node> = am.nodes.iter().map(|n| (&n.id, n)).collect();
    let mut too_long: Vec<Id> = Vec::new();
    for f in &mut am.frames {
        let Some(EndOffsets::Lengths { i, j }) = f.end_offsets else {
            continue;
        };
        let (Some(a), Some(b)) = (at.get(&f.nodes[0]), at.get(&f.nodes[1])) else {
            continue;
        };
        let real = osab_solver::model::length(a, b);
        if i + j <= real {
            continue;
        }
        let object = f.object.clone().unwrap_or_else(|| f.id.clone());
        if i + j > real * (1.0 + 1e-9) + 1e-9 && !too_long.contains(&object) {
            too_long.push(object);
        }
        let s = real / (i + j);
        f.end_offsets = Some(EndOffsets::Lengths { i: i * s, j: j * s });
    }
    if !too_long.is_empty() {
        notes.push(format!(
            "End offsets longer than the frame, shortened in proportion to fit it: {}",
            too_long
                .iter()
                .map(|id| id.0.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
}
