//! The analysis joints (object joints keep their ids, mesh joints are named ~1, ~2… when first used) and the
//! shell elements of every area, with their ids, parents and the areas whose loads they carry.

use std::collections::{HashMap, HashSet};

use osab_solver::model::{Area, Id, LinkKind, Model};
use osab_solver::results::{MeshElement, MeshJoint};

use super::Build;
use crate::geom::{self, P2};
use crate::points::Points;

/// Analysis joints: the names of the object joints, the analysis model begun as a copy of the objects, and the
/// rigid ties of object joints closer than the joining distance.
pub(super) fn analysis_joints(build: &mut Build<'_>) {
    let (obj, points, ties) = (build.obj, &build.points, &build.ties);
    let clock = &mut build.clock;
    // Analysis joints: object joints keep their ids, mesh joints become ~1, ~2…
    let name: Vec<Option<Id>> = points
        .joint
        .iter()
        .map(|j| j.map(|j| obj.nodes[j].id.clone()))
        .collect();
    let mesh_joints: Vec<MeshJoint> = Vec::new();
    let mut am = obj.clone();
    am.mesh = None;
    for (k, &(x, y)) in ties.iter().enumerate() {
        let mut id = Id(format!("~tie{}", k + 1));
        while obj.links.iter().any(|l| l.id == id) {
            id = Id(format!("{id}_"));
        }
        am.links.push(osab_solver::model::Link {
            id,
            kind: LinkKind::Rigid,
            nodes: [obj.nodes[x].id.clone(), obj.nodes[y].id.clone()],
            property: None,
            angle: 0.0,
            direction: None,
        });
    }
    let taken: HashSet<Id> = obj.nodes.iter().map(|n| n.id.clone()).collect();
    let next_joint = 1usize;

    clock.lap("mesh: analysis joints");
    build.name = name;
    build.mesh_joints = mesh_joints;
    build.am = Some(am);
    build.taken = taken;
    build.next_joint = next_joint;
}

/// Shell elements: each area's elements counterclockwise in its plane, named after the area (the area's own id
/// when it has one element).
pub(super) fn shells(build: &mut Build<'_>) {
    let (obj, hosts) = (build.obj, &build.hosts);
    let elems = std::mem::take(&mut build.elems);
    let mut name = std::mem::take(&mut build.name);
    let mut mesh_joints = std::mem::take(&mut build.mesh_joints);
    let mut am = build.am.take().unwrap();
    let (taken, points) = (&build.taken, &build.points);
    let (next_joint, clock) = (&mut build.next_joint, &mut build.clock);
    let mut name_of =
        |i: usize,
         name: &mut Vec<Option<Id>>,
         am: &mut Model,
         mesh_joints: &mut Vec<MeshJoint>|
         -> Id { name_joint(i, name, am, mesh_joints, next_joint, taken, points) };
    // Shell elements.
    let mut parent: HashMap<Id, Id> = HashMap::new();
    let mut by_host: Vec<Vec<(Vec<usize>, Vec<usize>)>> = vec![Vec::new(); hosts.len()];
    for (hi, e, cover) in elems {
        let h = &hosts[hi];
        let mut e = e;
        let p2: Vec<P2> = e.iter().map(|&i| h.plane.to2(points.xyz[i])).collect();
        if geom::area(&p2) < 0.0 {
            e.reverse();
        }
        by_host[hi].push((e, cover));
    }
    am.areas.clear();
    let object_ids: HashSet<Id> = obj
        .areas
        .iter()
        .map(|a| a.id.clone())
        .chain(obj.frames.iter().map(|f| f.id.clone()))
        .chain(obj.links.iter().map(|l| l.id.clone()))
        .collect();
    let mut shell_info: Vec<MeshElement> = Vec::new();
    let mut element_of_area: HashMap<Id, Vec<Id>> = HashMap::new();
    let mut used_ids: HashSet<Id> = HashSet::new();
    let fresh = |base: &Id, k: usize, used: &mut HashSet<Id>| -> Id {
        fresh_id(base, k, used, &object_ids)
    };
    for (hi, list) in by_host.iter().enumerate() {
        let a = &obj.areas[hosts[hi].index];
        let single = list.len() == 1;
        for (k, (e, cover)) in list.iter().enumerate() {
            let id = if single {
                used_ids.insert(a.id.clone());
                a.id.clone()
            } else {
                fresh(&a.id, k + 1, &mut used_ids)
            };
            let nodes: Vec<Id> = e
                .iter()
                .map(|&i| name_of(i, &mut name, &mut am, &mut mesh_joints))
                .collect();
            am.areas.push(Area {
                id: id.clone(),
                nodes: nodes.clone(),
                section: a.section.clone(),
                angle: a.angle,
                modifiers: a.modifiers,
                insertion: a.insertion,
                area_spring: a.area_spring.clone(),
                pier: a.pier.clone(),
                spandrel: a.spandrel.clone(),
                cracking: a.cracking,
                load_set: a.load_set.clone(),
                wall_reinforcement: a.wall_reinforcement.clone(),
                creep_reinforcement: a.creep_reinforcement.clone(),
                hinges: a.hinges.clone(),
                diaphragm: a.diaphragm.clone(),
                opening: false,
                mesh: None,
                edge_restraints: None,
                user_mesh: None,
                object: None,
            });
            parent.insert(id.clone(), a.id.clone());
            // Every area covering the element loads it (overlapping areas' loads add up).
            for &c in cover {
                element_of_area
                    .entry(obj.areas[hosts[c].index].id.clone())
                    .or_default()
                    .push(id.clone());
            }
            if !single {
                shell_info.push(MeshElement {
                    id,
                    parent: a.id.clone(),
                    nodes,
                });
            }
        }
    }

    clock.lap("mesh: shell elements");
    build.name = name;
    build.mesh_joints = mesh_joints;
    build.am = Some(am);
    build.parent = parent;
    build.object_ids = object_ids;
    build.shell_info = shell_info;
    build.element_of_area = element_of_area;
    build.used_ids = used_ids;
}

/// The analysis joint of mesh point i: its object joint's id, else a new mesh joint ~1, ~2… (the first number
/// not taken by an object joint), added to the analysis model and the mesh's joints when first used.
pub(super) fn name_joint(
    i: usize,
    name: &mut [Option<Id>],
    am: &mut Model,
    mesh_joints: &mut Vec<MeshJoint>,
    next_joint: &mut usize,
    taken: &HashSet<Id>,
    points: &Points,
) -> Id {
    if let Some(id) = &name[i] {
        return id.clone();
    }
    let id = loop {
        let id = Id(format!("~{next_joint}"));
        *next_joint += 1;
        if !taken.contains(&id) {
            break id;
        }
    };
    let p = points.xyz[i];
    am.nodes.push(osab_solver::model::Node {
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
    name[i] = Some(id.clone());
    id
}

/// A new id for piece k of an object: base-k, else base-k.1, base-k.2… (not an object's id, not used before).
pub(super) fn fresh_id(
    base: &Id,
    k: usize,
    used: &mut HashSet<Id>,
    object_ids: &HashSet<Id>,
) -> Id {
    let mut s = 0;
    loop {
        let id = if s == 0 {
            Id(format!("{base}-{k}"))
        } else {
            Id(format!("{base}-{k}.{s}"))
        };
        if !object_ids.contains(&id) && used.insert(id.clone()) {
            return id;
        }
        s += 1;
    }
}
