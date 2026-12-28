//! The loads of the analysis model: a Membrane floor's vertical loads to its panels' edges by tributary areas,
//! area loads on every element of their area, frame loads cut at the pieces, and restraints on area edges.

use std::collections::{HashMap, HashSet};

use osab_solver::axes::{self, Vec3};
use osab_solver::model::{
    Area, AreaLoad, Frame, FrameKind, FrameLoad, Id, LoadDir, NodeLoad, Support,
};
use osab_solver::Error;

use super::{invalid, Build, Host, Kind};
use crate::geom;
use crate::panels;

/// Membrane floors: where a unit vertical load on each goes (the plan of each floor's load transfer).
pub(super) fn membrane_transfer(build: &mut Build<'_>) -> Result<(), Error> {
    let (obj, xyz, node_index, tol) = (build.obj, &build.xyz, &build.node_index, build.tol);
    let (hosts, points, name) = (&build.hosts, &build.points, &build.name);
    let (am, parent, panel_loops) = (
        build.am.as_ref().unwrap(),
        &build.parent,
        &build.panel_loops,
    );
    let clock = &mut build.clock;
    let corner3 =
        |a: &Area| -> Vec<Vec3> { a.nodes.iter().map(|id| xyz[node_index[id]]).collect() };
    // Membrane floors: where a unit vertical load on each goes (load transfer, `panels::plan`).
    let named: Vec<(usize, Id)> = (0..points.len())
        .filter_map(|i| name[i].clone().map(|n| (i, n)))
        .collect();
    let host_of_area: HashMap<&Id, usize> = hosts
        .iter()
        .enumerate()
        .map(|(hi, h)| (&obj.areas[h.index].id, hi))
        .collect();
    let mut plans: HashMap<usize, panels::Plan> = HashMap::new();
    let load_frames: Vec<&Frame> = obj
        .frames
        .iter()
        .filter(|f| f.kind == FrameKind::Frame && !f.is_null())
        .collect();
    if hosts.iter().any(|h| h.membrane_floor) {
        // Joints held up by something other than Membrane floors.
        let mut held: HashSet<&Id> = HashSet::new();
        held.extend(am.frames.iter().flat_map(|f| f.nodes.iter()));
        held.extend(am.supports.iter().map(|s| &s.node));
        held.extend(am.springs.iter().map(|s| &s.node));
        held.extend(am.links.iter().flat_map(|l| l.nodes.iter()));
        for a in &am.areas {
            let host = parent.get(&a.id).and_then(|p| host_of_area.get(p));
            if host.is_some_and(|&hi| !hosts[hi].membrane_floor) {
                held.extend(a.nodes.iter());
            }
        }
        let joints: Vec<(Vec3, bool)> = named
            .iter()
            .map(|(i, n)| (points.xyz[*i], held.contains(n)))
            .collect();
        let frames: Vec<(Vec3, Vec3)> = load_frames
            .iter()
            .map(|f| (xyz[node_index[&f.nodes[0]]], xyz[node_index[&f.nodes[1]]]))
            .collect();
        let mut support_edges: Vec<(Vec3, Vec3)> = Vec::new();
        for h in hosts.iter().filter(|h| !h.membrane_floor) {
            let p = corner3(&obj.areas[h.index]);
            for k in 0..p.len() {
                support_edges.push((p[k], p[(k + 1) % p.len()]));
            }
        }
        for (hi, h) in hosts.iter().enumerate().filter(|(_, h)| h.membrane_floor) {
            let elements: Vec<Vec<Vec3>> = panel_loops
                .iter()
                .filter(|(p, _)| *p == hi)
                .map(|(_, ids)| ids.iter().map(|&i| points.xyz[i]).collect())
                .collect();
            let site = panels::Site {
                plane: &h.plane,
                frames: &frames,
                joints: &joints,
                support_edges: &support_edges,
                one_way: h.one_way,
                tol,
            };
            let plan = panels::plan(&site, &elements)
                .map_err(|e| invalid(format!("area {}: {e}", obj.areas[h.index].id)))?;
            plans.insert(hi, plan);
        }
    }
    let tributary_used: Vec<Id> = Vec::new();
    clock.lap("mesh: membrane load transfer");
    build.named = named;
    build.host_of_area = host_of_area;
    build.plans = plans;
    build.load_frames = load_frames;
    build.tributary_used = tributary_used;
    Ok(())
}

/// Loads: area loads on every element of the area, frame loads cut at the pieces; a Membrane floor's loads and
/// self-weight by its plan.
pub(super) fn loads(build: &mut Build<'_>) -> Result<(), Error> {
    let (obj, tol, hosts) = (build.obj, build.tol, &build.hosts);
    let (opening_of, flat_areas) = (&build.opening_of, &build.flat_areas);
    let (element_of_area, piece_of) = (&build.element_of_area, &build.piece_of);
    let (named, host_of_area, plans, load_frames) = (
        &build.named,
        &build.host_of_area,
        &build.plans,
        &build.load_frames,
    );
    let mut am = build.am.take().unwrap();
    let (tributary_used, clock) = (&mut build.tributary_used, &mut build.clock);
    // Loads: area loads on every element of the area, frame loads cut at the pieces.
    // A Membrane floor's self-weight goes the way of its area loads (load transfer to the beams),
    // so its elements get none of their own in the solver.
    let membrane_floor_objects: Vec<&Area> = hosts
        .iter()
        .filter(|h| h.membrane_floor)
        .map(|h| &obj.areas[h.index])
        .collect();
    for a in &membrane_floor_objects {
        for e in element_of_area.get(&a.id).into_iter().flatten() {
            if let Some(el) = am.areas.iter_mut().find(|x| &x.id == e) {
                el.modifiers.weight = 0.0;
            }
        }
    }
    // Staged sets follow the Ritz starts, then come the history and buckling cases', in both walks.
    let staged: Vec<_> = obj.stage_loads().collect();
    let first = obj.load_sets().count() - obj.time_load_sets().count() - staged.len();
    for (index, (c, oc)) in am.load_sets_mut().zip(obj.load_sets()).enumerate() {
        let stage = index.checked_sub(first).and_then(|i| staged.get(i));
        c.area_loads.clear();
        let own_node_loads = c.node_loads.len();
        let mut floor_frame_loads: Vec<FrameLoad> = Vec::new();
        // A Membrane floor's normal loads on its elements, for the mass source (`LoadCase::mass_loads`).
        let mut floor_mass_loads: Vec<AreaLoad> = Vec::new();
        let stage_areas: Option<HashSet<&Id>> = stage.map(|s| s.areas.iter().collect());
        let floor_weight: Vec<AreaLoad> = membrane_floor_objects
            .iter()
            .map(|a| AreaLoad {
                area: a.id.clone(),
                dir: LoadDir::Z,
                q: -stage.map_or(oc.self_weight, |s| {
                    if stage_areas.as_ref().is_some_and(|set| set.contains(&a.id)) {
                        s.self_weight
                    } else {
                        0.
                    }
                }) * obj.area_weight(a),
            })
            .filter(|l| l.q != 0.0)
            .collect();
        for l in oc.area_loads.iter().chain(&floor_weight) {
            if let Some(&hi) = host_of_area
                .get(&l.area)
                .filter(|&&hi| hosts[hi].membrane_floor)
            {
                let h = &hosts[hi];
                let ax = h.plane.axes;
                let qv = match l.dir {
                    LoadDir::X => [l.q, 0.0, 0.0],
                    LoadDir::Y => [0.0, l.q, 0.0],
                    LoadDir::Z => [0.0, 0.0, l.q],
                    LoadDir::L1 => axes::scale(ax[0], l.q),
                    LoadDir::L2 => axes::scale(ax[1], l.q),
                    LoadDir::L3 => axes::scale(ax[2], l.q),
                };
                // Normal part: by tributary areas to the panels' edges; in-plane part: on the elements.
                let nv = axes::scale(ax[2], axes::dot(qv, ax[2]));
                let inplane = axes::sub(qv, nv);
                let big = l.q.abs();
                for (d, dir) in [LoadDir::X, LoadDir::Y, LoadDir::Z].into_iter().enumerate() {
                    if inplane[d].abs() <= 1e-12 * big {
                        continue;
                    }
                    for e in element_of_area.get(&l.area).into_iter().flatten() {
                        c.area_loads.push(AreaLoad {
                            area: e.clone(),
                            dir,
                            q: inplane[d],
                        });
                    }
                }
                if axes::dot(nv, nv).sqrt() <= 1e-12 * big {
                    continue;
                }
                for (d, dir) in [LoadDir::X, LoadDir::Y, LoadDir::Z].into_iter().enumerate() {
                    if nv[d].abs() > 1e-12 * big {
                        for e in element_of_area.get(&l.area).into_iter().flatten() {
                            floor_mass_loads.push(AreaLoad {
                                area: e.clone(),
                                dir,
                                q: nv[d],
                            });
                        }
                    }
                }
                if !tributary_used.contains(&l.area) {
                    tributary_used.push(l.area.clone());
                }
                let plan = &plans[&hi];
                for &(fi, x0, x1, d0, d1) in &plan.frames {
                    for (d, dir) in [LoadDir::X, LoadDir::Y, LoadDir::Z].into_iter().enumerate() {
                        if nv[d].abs() > 1e-12 * big {
                            floor_frame_loads.push(FrameLoad::Trapezoidal {
                                frame: load_frames[fi].id.clone(),
                                dir,
                                w1: nv[d] * d0,
                                w2: nv[d] * d1,
                                from: Some(x0),
                                to: Some(x1),
                            });
                        }
                    }
                }
                for &(j, share) in &plan.joints {
                    if share != 0.0 {
                        c.node_loads.push(NodeLoad {
                            node: named[j].1.clone(),
                            fx: nv[0] * share,
                            fy: nv[1] * share,
                            fz: nv[2] * share,
                            ..Default::default()
                        });
                    }
                }
                continue;
            }
            let opening = obj
                .areas
                .iter()
                .position(|a| a.id == l.area)
                .is_some_and(|i| opening_of[i].is_some());
            if let Some(els) = element_of_area.get(&l.area) {
                for e in els {
                    c.area_loads.push(osab_solver::model::AreaLoad {
                        area: e.clone(),
                        ..l.clone()
                    });
                }
            } else if opening {
                return Err(invalid(format!(
                    "load case {}: opening {} cannot carry a load",
                    c.id, l.area
                )));
            } else if obj
                .areas
                .iter()
                .position(|a| a.id == l.area)
                .is_some_and(|i| flat_areas.contains(&i))
            {
                // A flat element's area: no area, no load.
            } else {
                c.area_loads.push(l.clone());
            }
        }
        c.frame_loads.clear();
        let mut own_frame_loads = None;
        for (k, l) in oc.frame_loads.iter().chain(&floor_frame_loads).enumerate() {
            if k == oc.frame_loads.len() {
                own_frame_loads = Some(c.frame_loads.len());
            }
            let Some(list) = piece_of.get(l.frame()) else {
                c.frame_loads.push(l.clone());
                continue;
            };
            if list.len() == 1 {
                c.frame_loads.push(l.clone());
                continue;
            }
            let len = list.last().unwrap().2;
            match l {
                FrameLoad::Uniform { .. } | FrameLoad::Trapezoidal { .. } => {
                    for (id, s, e) in list {
                        c.frame_loads.extend(l.cut(id, len, *s, *e, tol));
                    }
                }
                FrameLoad::Point { dir, p, at, .. } => {
                    let (id, s, e) = list
                        .iter()
                        .find(|(_, s, e)| *at >= s - tol && *at <= e + tol)
                        .unwrap_or(list.last().unwrap());
                    c.frame_loads.push(FrameLoad::Point {
                        frame: id.clone(),
                        dir: *dir,
                        p: *p,
                        at: (at - s).clamp(0.0, e - s),
                    });
                }
            }
        }
        // The mass source counts a Membrane floor's normal loads at its elements' corners:
        // the case without the transferred loads, with those loads on the elements instead.
        if !floor_mass_loads.is_empty() {
            let mut m = c.clone();
            m.node_loads.truncate(own_node_loads);
            m.frame_loads
                .truncate(own_frame_loads.unwrap_or(c.frame_loads.len()));
            m.area_loads.extend(floor_mass_loads);
            c.mass_loads = Some(Box::new(m));
        }
    }

    clock.lap("mesh: loads");
    build.am = Some(am);
    Ok(())
}

/// Restraints on area edges; the notes on the Membrane floors' load transfer.
pub(super) fn edge_restraints(build: &mut Build<'_>) -> Result<(), Error> {
    let (obj, xyz, node_index, join) = (build.obj, &build.xyz, &build.node_index, build.join);
    let (hosts, points, name) = (&build.hosts, &build.points, &build.name);
    let (host_of_area, tributary_used) = (&build.host_of_area, &build.tributary_used);
    let mut am = build.am.take().unwrap();
    let (notes, clock) = (&mut build.notes, &mut build.clock);
    // Restraints on edges (an option, by default on for walls and off for floors): a mesh joint on
    // an area edge whose two corners have the same restraints gets them too. On the edge within the joining
    // distance: the joint kept where two lines a fraction of a millimetre apart were merged may be the
    // other line's.
    let support_of: HashMap<&Id, &Support> = obj.supports.iter().map(|s| (&s.node, s)).collect();
    let mut added_supports = 0;
    let wants = |h: &Host| obj.areas[h.index].edge_restraints.unwrap_or(h.wall);
    for h in hosts.iter().filter(|h| wants(h) && h.kind != Kind::None) {
        let a = &obj.areas[h.index];
        let n = a.nodes.len();
        for k in 0..n {
            let (ca, cb) = (&a.nodes[k], &a.nodes[(k + 1) % n]);
            let (Some(sa), Some(sb)) = (support_of.get(ca), support_of.get(cb)) else {
                continue;
            };
            let (ra, rb) = (sa.restraints()?, sb.restraints()?);
            if ra != rb || !ra.iter().any(|r| *r) {
                continue;
            }
            let (pa, pb) = (xyz[node_index[ca]], xyz[node_index[cb]]);
            for i in 0..points.len() {
                if points.joint[i].is_some() || name[i].is_none() {
                    continue;
                }
                if let Some(t) = geom::on_segment3(points.xyz[i], pa, pb, join) {
                    if t > 0.0 && t < 1.0 {
                        let node = name[i].clone().unwrap();
                        if !am.supports.iter().any(|s| s.node == node) {
                            am.supports.push(Support {
                                node,
                                fix: sa.fix.clone(),
                            });
                            added_supports += 1;
                        }
                    }
                }
            }
        }
    }

    let (one_way, two_way): (Vec<&Id>, Vec<&Id>) = tributary_used
        .iter()
        .partition(|id| host_of_area.get(id).is_some_and(|&hi| hosts[hi].one_way));
    let names = |ids: &[&Id]| {
        ids.iter()
            .map(|id| id.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    };
    if !two_way.is_empty() {
        notes.push(format!(
            "Membrane floors {}: vertical loads go to the beams, walls and joints at their panel edges by 45-degree tributary areas",
            names(&two_way)
        ));
    }
    if !one_way.is_empty() {
        notes.push(format!(
            "Membrane floors {} (one-way): vertical loads go along local axis 1 to the beams, walls and joints at their panel edges",
            names(&one_way)
        ));
    }
    clock.lap("mesh: edge restraints");
    build.am = Some(am);
    build.added_supports = added_supports;
    Ok(())
}
