//! Frame hinges in the mesh step:
//! splits a hinged frame at each hinge along its clear length, moves an end hinge's frame end onto a new
//! coincident joint, snaps hinges within the joining distance of a joint onto that joint with a note, and
//! creates the zero-length `~hingeN` link and its link property with K_h from the hinge's flexibility.

use std::collections::{BTreeMap, HashMap, HashSet};

use osab_solver::axes::{self, Vec3};
use osab_solver::model::{
    Frame, FrameKind, HingeDirection, HingeEntry, HingeProperty, HingeYield, Id, Link, LinkFiber,
    LinkFiberHinge, LinkKind, LinkProperty, Model, Node, ResolvedFiberFrame, LINK_DIRECTIONS,
};
use osab_solver::results::MeshJoint;
use osab_solver::Error;

use crate::geom;

/// Flexibility `e` and linear stiffness `K_h = 1 / e` of a hinge on frame `f` in direction `dir`
///:
/// - M2, M3: `e = max(L / (50,000 E I), e_min)`;
/// - P: `e = L / (1,000 E A) + max(L / (1,000,000 E A), e_min)`;
/// - T: `e = L / (1,000 G J) + max(L / (1,000,000 G J), e_min)`;
/// - V2: `e = max(c_s / 1,000, e_min)` with `c_s = l / (G A_s2) + l^3 / (12 E I33)`, `l = 0.02 L`;
/// - V3: `e = max(c_s / 1,000, e_min)` with `c_s = l / (G A_s3) + l^3 / (12 E I22)`, `l = 0.02 L`;
/// - `e_min = 1e-6 * d_E / F_B` in the model's units for that direction (`d_E` the last point's
///   deformation, `F_B` point B's force/moment, scaled by the effective yield values when relative).
///
/// `L` is the frame object's joint-to-joint length; E, G, A, As2, As3, I, J use the frame's modified section.
#[allow(clippy::too_many_arguments)]
pub(super) fn hinge_flexibility_and_stiffness(
    obj: &Model,
    f: &Frame,
    object_offsets: [f64; 2],
    len: f64,
    s_along: f64,
    prop: &HingeProperty,
    assign_yield: Option<HingeYield>,
) -> Result<(f64, f64), Error> {
    let (flex, k_h, _) =
        hinge_flexibility_stiffness_ei(obj, f, object_offsets, len, s_along, prop, assign_yield)?;
    Ok((flex, k_h))
}

#[allow(clippy::too_many_arguments)]
fn hinge_flexibility_stiffness_ei(
    obj: &Model,
    f: &Frame,
    object_offsets: [f64; 2],
    len: f64,
    s_along: f64,
    prop: &HingeProperty,
    assign_yield: Option<HingeYield>,
) -> Result<(f64, f64, Option<f64>), Error> {
    let dir = prop.direction;
    let mat = obj.material(&f.material).ok_or_else(|| {
        Error::Invalid(format!("frame {}: unknown material {}", f.id, f.material))
    })?;
    let sec = obj
        .section(&f.section)
        .ok_or_else(|| Error::Invalid(format!("frame {}: unknown section {}", f.id, f.section)))?;
    let e_mod = mat.e;
    let g_mod = mat.shear_modulus();
    let m = obj.stiffness_modifiers(f);
    let (ea, ei22, ei33, gj, gas2, gas3) = if sec.nonprismatic.is_some() {
        let prof = obj
            .nonprismatic_profile(f, len, object_offsets, &m, e_mod, g_mod)
            .ok_or_else(|| {
                Error::Invalid(format!(
                    "frame {}: nonprismatic section {} could not be evaluated for hinge stiffness",
                    f.id, f.section
                ))
            })?;
        let r = prof.at(s_along);
        (r.ea, r.ei22, r.ei33, r.gj, r.gas2, r.gas3)
    } else {
        (
            e_mod * sec.A * m.A,
            e_mod * sec.I22 * m.I22,
            e_mod * sec.I33 * m.I33,
            g_mod * sec.J * m.J,
            g_mod * sec.As2 * m.As2,
            g_mod * sec.As3 * m.As3,
        )
    };
    let f_scale = if prop.relative.moment {
        prop.effective_yield_moment(assign_yield).ok_or_else(|| {
            Error::Invalid(format!(
                "frame {}: hinge property {} has relative moment without a yield moment",
                f.id, prop.id
            ))
        })?
    } else {
        1.0
    };
    let d_scale = if prop.relative.rotation {
        prop.effective_yield_rotation(assign_yield).ok_or_else(|| {
            Error::Invalid(format!(
                "frame {}: hinge property {} has relative rotation without a yield rotation",
                f.id, prop.id
            ))
        })?
    } else {
        1.0
    };
    let f_b = prop
        .points
        .first()
        .map(|p| p[1] * f_scale)
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or_else(|| {
            Error::Invalid(format!(
                "frame {}: hinge property {} needs a positive point B force",
                f.id, prop.id
            ))
        })?;
    let d_e = prop
        .points
        .last()
        .map(|p| p[0] * d_scale)
        .filter(|v| v.is_finite() && *v > 0.0)
        .ok_or_else(|| {
            Error::Invalid(format!(
                "frame {}: hinge property {} needs a positive last-point deformation",
                f.id, prop.id
            ))
        })?;
    let e_min = 1e-6 * d_e / f_b;
    let flex = match dir {
        HingeDirection::M3 => {
            if !(ei33 > 0.0 && ei33.is_finite()) {
                return Err(Error::Invalid(format!(
                    "frame {}: hinge M3 needs a positive modified E I33",
                    f.id
                )));
            }
            (len / (50_000.0 * ei33)).max(e_min)
        }
        HingeDirection::M2 => {
            if !(ei22 > 0.0 && ei22.is_finite()) {
                return Err(Error::Invalid(format!(
                    "frame {}: hinge M2 needs a positive modified E I22",
                    f.id
                )));
            }
            (len / (50_000.0 * ei22)).max(e_min)
        }
        HingeDirection::V2 => {
            if !(ei33 > 0.0 && ei33.is_finite()) {
                return Err(Error::Invalid(format!(
                    "frame {}: hinge V2 needs a positive modified E I33",
                    f.id
                )));
            }
            let l = 0.02 * len;
            let c_s = (if gas2 > 0.0 { l / gas2 } else { 0.0 }) + l.powi(3) / (12.0 * ei33);
            (c_s / 1_000.0).max(e_min)
        }
        HingeDirection::V3 => {
            if !(ei22 > 0.0 && ei22.is_finite()) {
                return Err(Error::Invalid(format!(
                    "frame {}: hinge V3 needs a positive modified E I22",
                    f.id
                )));
            }
            let l = 0.02 * len;
            let c_s = (if gas3 > 0.0 { l / gas3 } else { 0.0 }) + l.powi(3) / (12.0 * ei22);
            (c_s / 1_000.0).max(e_min)
        }
        HingeDirection::P => {
            if !(ea > 0.0 && ea.is_finite()) {
                return Err(Error::Invalid(format!(
                    "frame {}: hinge P needs a positive modified E A",
                    f.id
                )));
            }
            len / (1_000.0 * ea) + (len / (1_000_000.0 * ea)).max(e_min)
        }
        HingeDirection::T => {
            if !(gj > 0.0 && gj.is_finite()) {
                return Err(Error::Invalid(format!(
                    "frame {}: hinge T needs a positive modified G J",
                    f.id
                )));
            }
            len / (1_000.0 * gj) + (len / (1_000_000.0 * gj)).max(e_min)
        }
    };
    let ei_eff = match dir {
        HingeDirection::M3 => Some(ei33),
        HingeDirection::M2 => Some(ei22),
        _ => None,
    };
    Ok((flex, 1.0 / flex, ei_eff))
}

/// Allocates a new mesh joint `~1, ~2, ...` at `p`, added to `am.nodes` and `mesh_joints`.
fn new_coincident_joint(
    p: Vec3,
    am: &mut Model,
    mesh_joints: &mut Vec<MeshJoint>,
    next_joint: &mut usize,
    taken: &HashSet<Id>,
) -> Id {
    let id = loop {
        let id = Id(format!("~{next_joint}"));
        *next_joint += 1;
        if !taken.contains(&id) {
            break id;
        }
    };
    am.nodes.push(Node {
        id: id.clone(),
        x: p[0],
        y: p[1],
        z: p[2],
        in_mesh: None,
        diaphragm: None,
    });
    mesh_joints.push(MeshJoint {
        id: id.clone(),
        x: p[0],
        y: p[1],
        z: p[2],
    });
    id
}

/// Allocates a new `~hingeN` id not colliding with any existing link, link property, frame or area id.
fn new_hinge_id(am: &Model, next_hinge: &mut usize) -> Id {
    let mut id = Id(format!("~hinge{next_hinge}"));
    *next_hinge += 1;
    while am.links.iter().any(|l| l.id == id)
        || am.link_properties.iter().any(|p| p.id == id)
        || am.frames.iter().any(|f| f.id == id)
        || am.areas.iter().any(|a| a.id == id)
    {
        id = Id(format!("{id}_"));
    }
    id
}

enum PlacedKind<'a> {
    Backbone(&'a HingeProperty),
    FiberFrame(ResolvedFiberFrame),
}

impl PlacedKind<'_> {
    fn actions(&self) -> &[HingeDirection] {
        match self {
            PlacedKind::Backbone(p) => std::slice::from_ref(&p.direction),
            PlacedKind::FiberFrame(rf) => &rf.actions,
        }
    }
}

/// One placed hinge on a frame.
struct Placed<'a> {
    hinge_idx: usize,
    kind: PlacedKind<'a>,
    s_along: f64,
    at: f64,
}

/// Where a hinge sits along the frame after checking proximity to existing stops.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Site {
    EndI,
    EndJ,
    LeftOfStop(usize),
    RightOfStop(usize),
    Interior(usize),
}

/// A frame segment produced by splitting `f` at its structural stops and hinges:
/// `[node_i, node_j]` spanning `[t0, t1]` along the frame object.
pub(super) struct Segment {
    pub(super) nodes: [Id; 2],
    pub(super) t0: f64,
    pub(super) t1: f64,
    /// Axial / bending axes (`[P, M2, M3]`) made rigid on this segment because it lies inside a
    /// `fiber-frame` hinge's removed plastic length `L_p`. The segment stays a
    /// frame piece so it keeps its self-weight, element mass, member loads, releases, length and
    /// station recovery.
    pub(super) rigid_axes: [bool; 3],
    /// Multiplier for `[As2, As3]` on remaining elastic segments when a `fiber-frame` hinge
    /// removes `L_p` in the corresponding bending plane (`L_el / L_clear`), retaining full-length
    /// shear flexibility without Timoshenko `phi` ill-conditioning on the rigid segment.
    pub(super) shear_scale: [f64; 2],
}

impl Segment {
    fn elastic(nodes: [Id; 2], t0: f64, t1: f64) -> Self {
        Self {
            nodes,
            t0,
            t1,
            rigid_axes: [false; 3],
            shear_scale: [1.0, 1.0],
        }
    }
}

/// Context passed into [`split_hinged_frame`].
pub(super) struct HingeCtx<'a, 'b> {
    pub(super) obj: &'a Model,
    pub(super) object_offsets: &'b HashMap<&'a Id, [f64; 2]>,
    pub(super) tol: f64,
    pub(super) join: f64,
    pub(super) taken: &'b HashSet<Id>,
    pub(super) next_joint: &'b mut usize,
    pub(super) next_hinge: &'b mut usize,
    pub(super) am: &'b mut Model,
    pub(super) mesh_joints: &'b mut Vec<MeshJoint>,
    pub(super) notes: &'b mut Vec<String>,
    pub(super) hinge_links: &'b mut HashMap<(Id, usize), Id>,
}

/// Splits a hinged frame `f` (whose structural stops are `base_stops`: `(t, joint_id, xyz)` from `t=0`
/// to `t=1`) at its hinges, creates the coincident joints and `~hingeN` links and link properties, and
/// returns the resulting frame segments in order from end i to end j.
pub(super) fn split_hinged_frame(
    f: &Frame,
    base_stops: &[(f64, Id, Vec3)],
    ctx: &mut HingeCtx<'_, '_>,
) -> Result<Vec<Segment>, Error> {
    if f.kind == FrameKind::Truss {
        return Err(Error::Invalid(format!(
            "frame {}: a truss cannot have hinges",
            f.id
        )));
    }
    let a = base_stops[0].2;
    let b = base_stops[base_stops.len() - 1].2;
    let len = geom::dist3(a, b);
    let e1 = axes::normalize(axes::sub(b, a));
    let offsets = ctx.object_offsets[&f.id];
    let clear = (len - offsets[0] - offsets[1]).max(0.0);

    // 1. Place each hinge along the frame, snapping to any existing stop within `join` (with a note),
    //    or merging two hinges within `join` of each other.
    let mut placed: Vec<(Site, Placed<'_>)> = Vec::new();
    let mut interior_s: Vec<f64> = Vec::new();

    for (hinge_idx, h) in f.hinges.iter().enumerate() {
        let Some(entry) = ctx.obj.hinge_entry(&h.property) else {
            return Err(Error::Invalid(format!(
                "frame {}: unknown hinge property {}",
                f.id, h.property
            )));
        };
        if entry.kind() == osab_solver::model::HingeKind::FiberFrame && entry.is_capacity() {
            return Err(Error::Invalid("fiber-frame capacity: not built yet".into()));
        }
        if entry.is_capacity() {
            continue;
        }
        let kind = if entry.kind() == osab_solver::model::HingeKind::FiberFrame {
            let rf = ctx
                .obj
                .resolve_fiber_frame_entry(entry, Some(f))
                .map_err(|why| {
                    Error::Invalid(format!("frame {}: hinge {}: {why}", f.id, h.property))
                })?;
            PlacedKind::FiberFrame(rf)
        } else if let HingeEntry::Property(prop) = entry {
            PlacedKind::Backbone(prop)
        } else {
            return Err(Error::Invalid(format!(
                "frame {}: hinge rule {} cannot be lowered as a frame backbone",
                f.id, h.property
            )));
        };
        if !(h.at.is_finite() && (0.0..=1.0).contains(&h.at)) {
            return Err(Error::Invalid(format!(
                "frame {}: hinge {} at {} must be between 0 and 1",
                f.id, h.property, h.at
            )));
        }
        let s_raw = offsets[0] + h.at * clear;
        // Find the nearest existing structural stop within `join`.
        let near_stop = base_stops
            .iter()
            .enumerate()
            .map(|(k, &(t, _, _))| (k, (s_raw - t * len).abs(), t * len))
            .filter(|&(_, dist, _)| dist < ctx.join)
            .min_by(|x, y| x.1.total_cmp(&y.1));

        let (site, s_used) = if let Some((k, dist, s_stop)) = near_stop {
            if dist > ctx.tol {
                ctx.notes.push(format!(
                    "Frame {}: hinge {} at {} is nearer joint {} than the joining distance and was placed at that joint",
                    f.id, h.property, h.at, base_stops[k].1
                ));
            }
            let site = if k == 0 {
                Site::EndI
            } else if k + 1 == base_stops.len() {
                Site::EndJ
            } else if s_raw <= s_stop {
                Site::LeftOfStop(k)
            } else {
                Site::RightOfStop(k)
            };
            (site, s_stop)
        } else {
            // Check proximity to an already-placed interior hinge split.
            let near_int = interior_s
                .iter()
                .enumerate()
                .map(|(k, &si)| (k, (s_raw - si).abs(), si))
                .filter(|&(_, dist, _)| dist < ctx.join)
                .min_by(|x, y| x.1.total_cmp(&y.1));
            if let Some((k, dist, si)) = near_int {
                if dist > ctx.tol {
                    ctx.notes.push(format!(
                        "Frame {}: hinge {} at {} is nearer another hinge than the joining distance and was placed at it",
                        f.id, h.property, h.at
                    ));
                }
                (Site::Interior(k), si)
            } else {
                let k = interior_s.len();
                interior_s.push(s_raw);
                (Site::Interior(k), s_raw)
            }
        };

        // Check released end and duplicate direction at the same site.
        for &dir in kind.actions() {
            let rel = dir.release();
            if site == Site::EndI && f.releases.i.contains(&rel) {
                return Err(Error::Invalid(format!(
                    "frame {}: hinge {} ({}) at end i is in a released direction",
                    f.id,
                    h.property,
                    dir.name()
                )));
            }
            if site == Site::EndJ && f.releases.j.contains(&rel) {
                return Err(Error::Invalid(format!(
                    "frame {}: hinge {} ({}) at end j is in a released direction",
                    f.id,
                    h.property,
                    dir.name()
                )));
            }
            if placed.iter().any(|(other_site, other)| {
                *other_site == site && other.kind.actions().contains(&dir)
            }) {
                return Err(Error::Invalid(format!(
                    "frame {}: two {} hinges at the same place (at {})",
                    f.id,
                    dir.name(),
                    h.at
                )));
            }
        }
        placed.push((
            site,
            Placed {
                hinge_idx,
                kind,
                s_along: s_used,
                at: h.at,
            },
        ));
    }

    // Helper: emit one `~hingeN` link and its link property between `left` and `right`.
    let emit_hinge =
        |left: Id, right: Id, p: &Placed<'_>, ctx: &mut HingeCtx<'_, '_>| -> Result<(), Error> {
            match &p.kind {
                PlacedKind::Backbone(prop) => {
                    let (flex, k_h, ei_eff) = hinge_flexibility_stiffness_ei(
                        ctx.obj,
                        f,
                        offsets,
                        len,
                        p.s_along,
                        prop,
                        f.hinges[p.hinge_idx].yield_values,
                    )?;
                    let flat_slope = ei_eff.map(|ei| 1e-4 * ei / len);
                    let neg_limit = prop.negative_limit.and_then(|nl| {
                        let ei = ei_eff?;
                        let l_seg = match nl.relative_length {
                            None => len,
                            Some(r) if p.at == 0.0 || p.at == 1.0 => 0.5 * r * len,
                            Some(r) => r * len,
                        };
                        Some(nl.ratio * ei / l_seg)
                    });
                    let dir_name = prop.direction.link_direction();
                    let fixed: Vec<String> = LINK_DIRECTIONS
                        .iter()
                        .filter(|&&d| d != dir_name)
                        .map(|&d| d.to_string())
                        .collect();
                    let mut stiffness = BTreeMap::new();
                    stiffness.insert(dir_name.to_string(), k_h);
                    let law = osab_solver::links::hinge_link_law(
                        prop,
                        f.hinges[p.hinge_idx].yield_values,
                        flex,
                        flat_slope,
                        neg_limit,
                    )
                    .map_err(|why| {
                        Error::Invalid(format!(
                            "frame {}: hinge {} ({}): {why}",
                            f.id,
                            prop.id,
                            prop.direction.name()
                        ))
                    })?;
                    let mut nonlinear = BTreeMap::new();
                    nonlinear.insert(dir_name.to_string(), law);
                    let id = new_hinge_id(ctx.am, ctx.next_hinge);
                    ctx.hinge_links
                        .insert((f.id.clone(), p.hinge_idx), id.clone());
                    ctx.am.link_properties.push(LinkProperty {
                        id: id.clone(),
                        fixed,
                        stiffness,
                        dj2: 0.0,
                        dj3: 0.0,
                        nonlinear,
                        fiber_hinge: None,
                    });
                    ctx.am.links.push(Link {
                        id: id.clone(),
                        kind: LinkKind::Linear,
                        nodes: [left, right],
                        property: Some(id),
                        angle: f.angle,
                        direction: Some(e1),
                    });
                }
                PlacedKind::FiberFrame(rf) => {
                    let has_m2 = rf.actions.contains(&HingeDirection::M2);
                    let has_m3 = rf.actions.contains(&HingeDirection::M3);
                    let mut fixed = vec!["U2".to_string(), "U3".to_string(), "R1".to_string()];
                    if !has_m2 {
                        fixed.push("R2".to_string());
                    }
                    if !has_m3 {
                        fixed.push("R3".to_string());
                    }
                    let id = new_hinge_id(ctx.am, ctx.next_hinge);
                    ctx.hinge_links
                        .insert((f.id.clone(), p.hinge_idx), id.clone());
                    ctx.am.link_properties.push(LinkProperty {
                        id: id.clone(),
                        fixed,
                        stiffness: BTreeMap::new(),
                        dj2: 0.0,
                        dj3: 0.0,
                        nonlinear: BTreeMap::new(),
                        fiber_hinge: Some(LinkFiberHinge {
                            actions: rf.actions.clone(),
                            length: rf.length,
                            fibers: rf
                                .fibers
                                .iter()
                                .map(|fib| LinkFiber {
                                    y: fib.y,
                                    z: fib.z,
                                    area: fib.area,
                                    material: fib.material.clone(),
                                    steel: fib.steel,
                                })
                                .collect(),
                        }),
                    });
                    ctx.am.links.push(Link {
                        id: id.clone(),
                        kind: LinkKind::Linear,
                        nodes: [left, right],
                        property: Some(id),
                        angle: f.angle,
                        direction: Some(e1),
                    });
                }
            }
            Ok(())
        };

    // 2. Build ordered events along the frame interior: both existing interior stops and new interior hinge splits.
    enum Event {
        Stop(usize, f64),
        HingeSplit(usize, f64),
    }
    let mut events: Vec<Event> = Vec::new();
    for k in 1..base_stops.len() - 1 {
        events.push(Event::Stop(k, base_stops[k].0));
    }
    for (k, &si) in interior_s.iter().enumerate() {
        events.push(Event::HingeSplit(k, si / len));
    }
    events.sort_by(|x, y| {
        let tx = match *x {
            Event::Stop(_, t) | Event::HingeSplit(_, t) => t,
        };
        let ty = match *y {
            Event::Stop(_, t) | Event::HingeSplit(_, t) => t,
        };
        tx.total_cmp(&ty)
    });

    // 3. Walk from end i to end j, emitting end hinges, interior splits/hinges, and frame segments.
    let mut segments: Vec<Segment> = Vec::new();
    let mut cur_t = 0.0;
    let mut cur_joint = base_stops[0].1.clone();

    // Hinges at end i: move frame's end i onto a new coincident joint; link runs ia -> new_joint.
    for (_, p) in placed.iter().filter(|(s, _)| *s == Site::EndI) {
        let next = new_coincident_joint(a, ctx.am, ctx.mesh_joints, ctx.next_joint, ctx.taken);
        emit_hinge(cur_joint, next.clone(), p, ctx)?;
        cur_joint = next;
    }

    for ev in events {
        match ev {
            Event::Stop(k, t) => {
                let j_stop = base_stops[k].1.clone();
                let p_stop = base_stops[k].2;
                let left_hinges: Vec<&Placed<'_>> = placed
                    .iter()
                    .filter(|(s, _)| *s == Site::LeftOfStop(k))
                    .map(|(_, p)| p)
                    .collect();
                if left_hinges.is_empty() {
                    segments.push(Segment::elastic([cur_joint, j_stop.clone()], cur_t, t));
                } else {
                    let j_left = new_coincident_joint(
                        p_stop,
                        ctx.am,
                        ctx.mesh_joints,
                        ctx.next_joint,
                        ctx.taken,
                    );
                    segments.push(Segment::elastic([cur_joint, j_left.clone()], cur_t, t));
                    let mut chain = j_left;
                    for (idx, p) in left_hinges.iter().enumerate() {
                        let next = if idx + 1 == left_hinges.len() {
                            j_stop.clone()
                        } else {
                            new_coincident_joint(
                                p_stop,
                                ctx.am,
                                ctx.mesh_joints,
                                ctx.next_joint,
                                ctx.taken,
                            )
                        };
                        emit_hinge(chain, next.clone(), p, ctx)?;
                        chain = next;
                    }
                }
                cur_joint = j_stop;
                cur_t = t;
                for (_, p) in placed.iter().filter(|(s, _)| *s == Site::RightOfStop(k)) {
                    let next = new_coincident_joint(
                        p_stop,
                        ctx.am,
                        ctx.mesh_joints,
                        ctx.next_joint,
                        ctx.taken,
                    );
                    emit_hinge(cur_joint, next.clone(), p, ctx)?;
                    cur_joint = next;
                }
            }
            Event::HingeSplit(k, t) => {
                let p_hinge = axes::add(a, axes::scale(axes::sub(b, a), t));
                let j_left = new_coincident_joint(
                    p_hinge,
                    ctx.am,
                    ctx.mesh_joints,
                    ctx.next_joint,
                    ctx.taken,
                );
                segments.push(Segment::elastic([cur_joint, j_left.clone()], cur_t, t));
                cur_joint = j_left;
                cur_t = t;
                for (_, p) in placed.iter().filter(|(s, _)| *s == Site::Interior(k)) {
                    let next = new_coincident_joint(
                        p_hinge,
                        ctx.am,
                        ctx.mesh_joints,
                        ctx.next_joint,
                        ctx.taken,
                    );
                    emit_hinge(cur_joint, next.clone(), p, ctx)?;
                    cur_joint = next;
                }
            }
        }
    }

    // Hinges at end j: move frame's end j onto a new coincident joint; link runs new_joint -> ib.
    let j_end = base_stops[base_stops.len() - 1].1.clone();
    let end_j_hinges: Vec<&Placed<'_>> = placed
        .iter()
        .filter(|(s, _)| *s == Site::EndJ)
        .map(|(_, p)| p)
        .collect();
    if end_j_hinges.is_empty() {
        segments.push(Segment::elastic([cur_joint, j_end], cur_t, 1.0));
    } else {
        let j_frame_end =
            new_coincident_joint(b, ctx.am, ctx.mesh_joints, ctx.next_joint, ctx.taken);
        segments.push(Segment::elastic(
            [cur_joint, j_frame_end.clone()],
            cur_t,
            1.0,
        ));
        let mut chain = j_frame_end;
        for (idx, p) in end_j_hinges.iter().enumerate() {
            let next = if idx + 1 == end_j_hinges.len() {
                j_end.clone()
            } else {
                new_coincident_joint(b, ctx.am, ctx.mesh_joints, ctx.next_joint, ctx.taken)
            };
            emit_hinge(chain, next.clone(), p, ctx)?;
            chain = next;
        }
    }

    damping_segments(f, ctx, base_stops, &placed, &mut segments)?;
    apply_fiber_removed_length(f, ctx, base_stops, &placed, &mut segments)?;
    Ok(segments)
}

/// Applies the removed-length rule for `fiber-frame` hinges:
/// splits elastic segments at each removed plastic-length interval `[r_lo, r_hi]` (of length `L_p`
/// shifted inside the clear span `[offsets[0], len - offsets[1]]`) and marks covered segments'
/// axial/bending axes as rigid while keeping them as frame pieces (retaining full shear/torsion
/// flexibility, self-weight, element mass, member loads, releases, length and station recovery).
/// Refuses overlapping removed lengths by name.
fn apply_fiber_removed_length(
    f: &Frame,
    ctx: &mut HingeCtx<'_, '_>,
    base_stops: &[(f64, Id, Vec3)],
    placed: &[(Site, Placed<'_>)],
    segments: &mut Vec<Segment>,
) -> Result<(), Error> {
    let a = base_stops[0].2;
    let b = base_stops[base_stops.len() - 1].2;
    let len = geom::dist3(a, b);
    if len <= ctx.tol {
        return Ok(());
    }
    let offsets = ctx.object_offsets[&f.id];
    let s_a = offsets[0];
    let s_b = len - offsets[1];
    let clear = (s_b - s_a).max(0.0);
    if clear <= ctx.tol {
        return Ok(());
    }

    let mut total_lp = 0.0;
    let mut intervals: Vec<(f64, f64, &Id, [bool; 3])> = Vec::new();
    for (_, p) in placed {
        let PlacedKind::FiberFrame(rf) = &p.kind else {
            continue;
        };
        total_lp += rf.length;
        let lp = rf.length.min(clear);
        let mut r_lo = p.s_along - 0.5 * lp;
        let mut r_hi = p.s_along + 0.5 * lp;
        if r_lo < s_a {
            r_lo = s_a;
            r_hi = (s_a + lp).min(s_b);
        } else if r_hi > s_b {
            r_hi = s_b;
            r_lo = (s_b - lp).max(s_a);
        }
        let has_m2 = rf.actions.contains(&HingeDirection::M2);
        let has_m3 = rf.actions.contains(&HingeDirection::M3);
        intervals.push((
            r_lo,
            r_hi,
            &f.hinges[p.hinge_idx].property,
            [true, has_m2, has_m3],
        ));
    }
    if intervals.is_empty() {
        return Ok(());
    }
    if total_lp > clear + 1e-9 * clear.max(1.0) {
        return Err(Error::Invalid(format!(
            "frame {}: total fiber-frame hinge length ({total_lp}) exceeds clear length ({clear})",
            f.id
        )));
    }
    intervals.sort_by(|x, y| x.0.total_cmp(&y.0));
    for w in intervals.windows(2) {
        let (lo0, hi0, prop0, _) = w[0];
        let (lo1, hi1, prop1, _) = w[1];
        if lo1 < hi0 - ctx.tol {
            return Err(Error::Invalid(format!(
                "frame {}: fiber-frame hinges '{}' and '{}' have overlapping removed lengths ([{lo0:.4}, {hi0:.4}] and [{lo1:.4}, {hi1:.4}])",
                f.id, prop0, prop1
            )));
        }
    }

    let mut cuts: Vec<f64> = Vec::new();
    for &(lo, hi, _, _) in &intervals {
        cuts.push(lo / len);
        cuts.push(hi / len);
    }
    cuts.sort_by(f64::total_cmp);
    for t in cuts {
        if let Some(i) = segments
            .iter()
            .position(|s| s.t0 * len + ctx.tol < t * len && t * len < s.t1 * len - ctx.tol)
        {
            let x = axes::add(a, axes::scale(axes::sub(b, a), t));
            let id = new_coincident_joint(x, ctx.am, ctx.mesh_joints, ctx.next_joint, ctx.taken);
            let part = &mut segments[i];
            let rigid_axes = part.rigid_axes;
            let shear_scale = part.shear_scale;
            let end = std::mem::replace(&mut part.nodes[1], id.clone());
            let t1 = std::mem::replace(&mut part.t1, t);
            segments.insert(
                i + 1,
                Segment {
                    nodes: [id, end],
                    t0: t,
                    t1,
                    rigid_axes,
                    shear_scale,
                },
            );
        }
    }

    let l_rem_m3: f64 = intervals
        .iter()
        .filter(|&&(_, _, _, axes)| axes[2])
        .map(|&(lo, hi, _, _)| hi - lo)
        .sum();
    let l_rem_m2: f64 = intervals
        .iter()
        .filter(|&&(_, _, _, axes)| axes[1])
        .map(|&(lo, hi, _, _)| hi - lo)
        .sum();
    let l_el_m3 = (clear - l_rem_m3).max(0.0);
    let l_el_m2 = (clear - l_rem_m2).max(0.0);
    let scale_as2 = if l_el_m3 > ctx.tol {
        l_el_m3 / clear
    } else {
        1.0
    };
    let scale_as3 = if l_el_m2 > ctx.tol {
        l_el_m2 / clear
    } else {
        1.0
    };

    for seg in segments.iter_mut() {
        let mid = 0.5 * (seg.t0 + seg.t1) * len;
        if let Some(&(_, _, _, axes)) = intervals
            .iter()
            .find(|&&(lo, hi, _, _)| mid >= lo - ctx.tol && mid <= hi + ctx.tol)
        {
            seg.rigid_axes = axes;
            seg.shear_scale = [
                if axes[2] { 1.0 } else { scale_as2 },
                if axes[1] { 1.0 } else { scale_as3 },
            ];
        } else {
            seg.rigid_axes = [false; 3];
            seg.shear_scale = [scale_as2, scale_as3];
        }
    }
    Ok(())
}

/// Both choices share the same subdivision. A member case also needs the
/// correction across the original outer joints, after all stations are in place.
fn damps_hinges(model: &Model, choice: osab_solver::model::history::HingeDamping) -> bool {
    use osab_solver::model::history::HistoryType;
    model.history_cases.iter().any(|c| {
        c.kind == HistoryType::Direct
            && c.damping
                .as_ref()
                .and_then(|d| d.rayleigh.as_ref())
                .is_some_and(|r| {
                    r.hinges.unwrap_or_default() == choice
                        && osab_solver::damping::has_stiffness_part(r)
                })
    })
}

fn damps_hinge_segments(model: &Model) -> bool {
    use osab_solver::model::history::HingeDamping;
    damps_hinges(model, HingeDamping::Initial) || damps_hinges(model, HingeDamping::Member)
}

/// Whether the mesh step adds the damping segments' stations to a model's frames: a frame has an M2 or M3
/// hinge and [`damps_hinge_segments`]. The stations change every case's mesh, so the structure's fingerprint
/// takes this.
pub fn hinge_damping_segments(model: &Model) -> bool {
    model.frames.iter().any(|f| {
        f.hinges.iter().any(|h| {
            model.hinge_property(&h.property).is_some_and(|p| {
                p.is_single_backbone()
                    && matches!(p.direction, HingeDirection::M2 | HingeDirection::M3)
            })
        })
    }) && damps_hinge_segments(model)
}

// Use member stations, independent of subdivision of the ordinary elastic remainder.
fn damping_segments(
    f: &Frame,
    ctx: &mut HingeCtx<'_, '_>,
    stops: &[(f64, Id, Vec3)],
    placed: &[(Site, Placed<'_>)],
    pieces: &mut Vec<Segment>,
) -> Result<(), Error> {
    if !damps_hinge_segments(ctx.obj) {
        return Ok(());
    }
    let a = stops[0].2;
    let z = stops.last().unwrap().2;
    let len = geom::dist3(a, z);
    let axes = axes::local_axes(a, z, f.angle);
    let obj = ctx.obj;
    let mat = obj.material(&f.material).unwrap();
    let sec = obj.section(&f.section).unwrap();
    let m = obj.stiffness_modifiers(f);
    let mut hinges = Vec::new();
    for (_, p) in placed {
        let PlacedKind::Backbone(prop) = p.kind else {
            continue;
        };
        let m3 = match prop.direction {
            HingeDirection::M3 => true,
            HingeDirection::M2 => false,
            _ => continue,
        };
        let (_, kh) = hinge_flexibility_and_stiffness(
            obj,
            f,
            ctx.object_offsets[&f.id],
            len,
            p.s_along,
            prop,
            f.hinges[p.hinge_idx].yield_values,
        )?;
        hinges.push((p.s_along / len, m3, kh));
    }
    if hinges.is_empty() {
        return Ok(());
    }
    if placed
        .iter()
        .any(|(_, p)| matches!(p.kind, PlacedKind::FiberFrame(_)))
    {
        return Err(Error::Invalid(format!(
            "frame {}: hinge damping on a member with both a fiber-frame hinge and a moment hinge: not built yet",
            f.id
        )));
    }
    hinges.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut spans: Vec<(f64, f64)> = Vec::new();
    for &(t, _, _) in &hinges {
        let (lo, hi) = ((t - 0.01).max(0.), (t + 0.01).min(1.));
        if let Some(last) = spans.last_mut().filter(|p| p.1 >= lo - 1e-12) {
            last.1 = hi;
        } else {
            spans.push((lo, hi));
        }
    }
    let member = damps_hinges(obj, osab_solver::model::history::HingeDamping::Member);
    for (lo, hi, whole) in spans
        .into_iter()
        .map(|(lo, hi)| (lo, hi, false))
        .chain(member.then_some((0., 1., true)))
    {
        for t in [lo, hi] {
            if let Some(i) = pieces
                .iter()
                .position(|p| p.t0 + 1e-12 < t && t < p.t1 - 1e-12)
            {
                let x = axes::add(a, axes::scale(axes::sub(z, a), t));
                let id =
                    new_coincident_joint(x, ctx.am, ctx.mesh_joints, ctx.next_joint, ctx.taken);
                let part = &mut pieces[i];
                let rigid_axes = part.rigid_axes;
                let shear_scale = part.shear_scale;
                let end = std::mem::replace(&mut part.nodes[1], id.clone());
                let t1 = std::mem::replace(&mut part.t1, t);
                pieces.insert(
                    i + 1,
                    Segment {
                        nodes: [id, end],
                        t0: t,
                        t1,
                        rigid_axes,
                        shear_scale,
                    },
                );
            }
        }
        let region: Vec<_> = pieces
            .iter()
            .filter(|p| p.t0 >= lo - 1e-12 && p.t1 <= hi + 1e-12)
            .collect();
        let left = if lo == 0. {
            &stops[0].1
        } else {
            &region[0].nodes[0]
        };
        let right = if hi == 1. {
            &stops.last().unwrap().1
        } else {
            &region.last().unwrap().nodes[1]
        };
        for m3 in [true, false] {
            let springs: Vec<_> = hinges
                .iter()
                .filter(|(x, d, _)| *d == m3 && *x >= lo && *x <= hi)
                .map(|(x, _, k)| ((x - lo) / (hi - lo), *k))
                .collect();
            if springs.is_empty() {
                continue;
            }
            let (ei, ga) = if m3 {
                (
                    mat.e * sec.I33 * m.I33,
                    mat.shear_modulus() * sec.As2 * m.As2,
                )
            } else {
                (
                    mat.e * sec.I22 * m.I22,
                    mat.shear_modulus() * sec.As3 * m.As3,
                )
            };
            let mut add = |nodes, l, springs: &[(f64, f64)], sign: f64| {
                let k = flexure(l, ei, ga, m3, springs);
                let global = axes::mat12_to_global(&axes, &k);
                if whole {
                    ctx.am
                        .member_damping_blocks
                        .insert(ctx.am.hinge_damping_blocks.len());
                }
                ctx.am.hinge_damping_blocks.push((
                    nodes,
                    global.into_iter().flatten().map(|v| v * sign).collect(),
                ));
            };
            // Replace just this plane in damping. Restoring forces still use the explicit hinges.
            for p in &region {
                add(p.nodes.clone(), (p.t1 - p.t0) * len, &[], -1.);
            }
            add([left.clone(), right.clone()], (hi - lo) * len, &springs, 1.);
        }
    }
    Ok(())
}

fn flexure(l: f64, ei: f64, ga: f64, m3: bool, springs: &[(f64, f64)]) -> [[f64; 12]; 12] {
    let phi = if ga > 0. { 12. * ei / (ga * l * l) } else { 0. };
    let s = 3. / (1. + phi);
    let a = ei / l * (1. + s);
    let c = ei / l * (s - 1.);
    let mut d = [[a, c], [c, a]];
    // Each hinge adds b b^T / kh to flexibility. Update its inverse directly.
    for &(r, kh) in springs {
        let b = [1. - r, -r];
        let v = d.map(|row| row[0] * b[0] + row[1] * b[1]);
        let den = kh + b[0] * v[0] + b[1] * v[1];
        for i in 0..2 {
            for j in 0..2 {
                d[i][j] -= v[i] * v[j] / den;
            }
        }
    }
    let (u, r, sign) = if m3 { (1, 5, -1.) } else { (2, 4, 1.) };
    let mut k = [[0.; 12]; 12];
    for (i, row) in d.iter().enumerate() {
        for (j, entry) in row.iter().enumerate() {
            for (x, p) in [(u, -1. / l), (u + 6, 1. / l), (r + i * 6, sign)] {
                for (y, q) in [(u, -1. / l), (u + 6, 1. / l), (r + j * 6, sign)] {
                    k[x][y] += p * entry * q;
                }
            }
        }
    }
    k
}

#[test]
fn end_hinge_damping_force_includes_chord_and_shear() {
    // Independent end moments from the two slopes relative to the chord.
    let l = 0.04;
    let a1 = 0.002;
    let kh = 20e6 / 0.102;
    let k = flexure(l, 16875., 937500., true, &[(0., kh)]);
    let s = 3. / (1. + 12. * 16875. / 937500. / l / l);
    let a = 16875. / l * (1. + s);
    let b = 16875. / l * (s - 1.);
    let x = 0.12 - 0.003 / l;
    let y = -0.04 - 0.003 / l;
    let h = (a * x + b * y) / (a + kh);
    let mi = a1 * (a * (x - h) + b * y);
    let mj = a1 * (b * (x - h) + a * y);
    let v = (mi + mj) / l;
    let force = k.map(|row| a1 * (row[5] * 0.12 + row[7] * 0.003 - row[11] * 0.04));
    for (got, want) in force
        .into_iter()
        .zip([0., v, 0., 0., 0., mi, 0., -v, 0., 0., 0., mj])
    {
        assert!((got - want).abs() < 1e-10);
    }
}

#[cfg(test)]
mod member_tests {
    use super::*;

    fn run(model: &Model) -> osab_solver::Results {
        let meshed = crate::mesh(model).unwrap().model;
        osab_solver::analyze(&meshed).unwrap()
    }

    /// Guided column, unit ground acceleration. Condense the base rotation by
    /// hand and use the resulting lateral stiffness for both K and beta K.
    #[test]
    fn member_damping_matches_one_step_with_and_without_a_base_hinge() {
        let mut model = Model::from_json(r#"{
            "version":5,
            "materials":[{"id":"C","E":25000000,"nu":0.2,"weight":0}],
            "sections":[{"id":"S","A":0.09,"I22":0.000675,"I33":0.000675,
                "J":0.00114,"As2":0.075,"As3":0.075}],
            "nodes":[{"id":"a"},{"id":"b","z":4}],
            "supports":[{"node":"a","fix":"fixed"},{"node":"b","fix":["uy","uz","rx","ry","rz"]}],
            "masses":[{"node":"b","ux":20}],
            "mass_source":{"elements":false,"joint_masses":true,"lateral_only":true,"lump_at_stories":false},
            "hinge_properties":[{"id":"H","type":"moment-rotation","direction":"M3",
                "points":[[0,20],[0.5,25]],"hysteresis":"kinematic"}],
            "frames":[{"id":"C1","type":"frame","nodes":["a","b"],"material":"C","section":"S",
                "hinges":[{"property":"H","at":0}]}],
            "monitors":[{"id":"u","joint":"b","dof":"UX"}],
            "load_cases":[],
            "time_functions":[{"id":"F","points":[[0,0],[0.01,1]]}],
            "history_cases":[{"id":"D","type":"direct","loads":[{"dir":"X","function":"F"}],
                "steps":{"count":1,"dt":0.01},"damping":{"rayleigh":{"mass":0,"stiffness":0.02,"hinges":"member"}}}]
        }"#).unwrap();
        let length = 4.0;
        let ei = 16875.0;
        let ga = 25e6 / 2.4 * 0.075;
        let s = 3.0 / (1.0 + 12.0 * ei / (ga * length * length));
        let a = (1.0 + s) * ei / length;
        let sum = 2.0 * s * ei / length;
        let kh = 20.0 / (1e-6 * 0.5);
        for hinged in [true, false] {
            if !hinged {
                model.frames[0].hinges.clear();
            }
            let correction = if hinged { sum * sum / (a + kh) } else { 0.0 };
            let k = (2.0 * sum - correction) / (length * length);
            let expected = -20.0 / (4.0 * 20.0 / 0.01_f64.powi(2) + k + 2.0 * 0.02 * k / 0.01);
            let mesh = crate::mesh(&model).unwrap().model;
            if hinged {
                let blocks = &mesh.hinge_damping_blocks;
                let indices = &mesh.member_damping_blocks;
                assert_eq!(indices.len(), 3);
                let (ends, block) = &blocks[*indices.last().unwrap()];
                assert_eq!(ends, &model.frames[0].nodes);
                assert!((block[0] - k).abs() < 1e-12 * k);
                let json = osab_solver::api::model_to_json(&mesh);
                let read = Model::from_json(&json).unwrap();
                assert_eq!(read.member_damping_blocks, *indices);
                assert_eq!(read.hinge_damping_blocks, *blocks);
                assert!(json.contains("\"member\""));
            } else {
                assert!(mesh.hinge_damping_blocks.is_empty());
            }
            for nonlinear in [false, true] {
                model.history_cases[0].nonlinear = Some(nonlinear);
                let result = run(&model);
                let h = result
                    .cases
                    .iter()
                    .find_map(|c| c.history.as_ref())
                    .unwrap();
                let got = h.history[1][0];
                assert!(
                    (got - expected).abs() < 1e-8 * expected.abs(),
                    "{hinged} {nonlinear}: {got} vs {expected}"
                );
            }
        }
    }
}
