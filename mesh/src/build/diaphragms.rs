use std::collections::{HashMap, HashSet};

use osab_solver::{Id, Model};

/// A joint the mesh step made for an area without a diaphragm (a wall's mesh joint), not one of the user's,
/// takes a floor's diaphragm only as a corner of the floor's elements: lying on or inside a floor otherwise (on
/// the floor's edge or under it) it is named as in no diaphragm, so the diaphragm rule by position takes only the user's joints, as
/// the reference program does (probes wa, wj and wjm, unmeshed and meshed floors, docs/SOURCES.md).
pub(super) fn own_joints_by_corners_only(drawn: &Model, am: &mut Model) {
    let users: HashSet<&Id> = drawn.nodes.iter().map(|n| &n.id).collect();
    let floor_corner: HashSet<Id> = am
        .areas
        .iter()
        .filter(|a| a.diaphragm.is_some())
        .flat_map(|a| a.nodes.iter().cloned())
        .collect();
    let wall_corner: HashSet<Id> = am
        .areas
        .iter()
        .filter(|a| a.diaphragm.is_none())
        .flat_map(|a| a.nodes.iter().cloned())
        .collect();
    for n in am.nodes.iter_mut() {
        if n.diaphragm.is_none()
            && !users.contains(&n.id)
            && wall_corner.contains(&n.id)
            && !floor_corner.contains(&n.id)
        {
            n.diaphragm = Some(Id(osab_solver::diaphragm::NO_DIAPHRAGM.to_string()));
        }
    }
}

/// A null floor (an area of no section, property "None") with a diaphragm has no elements, so the analysis model
/// keeps no area to give its diaphragm: each joint of the analysis model at its corners or on or inside it (in
/// plan, at its height) takes that diaphragm, unless it has one of its own or is a corner of a floor element with
/// one: the corners, a joint on an edge, one inside and a frame's split point all move with the floor, and a user
/// story load there acts (docs/SOURCES.md).
pub(super) fn null_floor_diaphragms(drawn: &Model, am: &mut Model) {
    let xyz: HashMap<&Id, [f64; 3]> = drawn
        .nodes
        .iter()
        .map(|n| (&n.id, [n.x, n.y, n.z]))
        .collect();
    let tol = osab_solver::diaphragm::tolerance(am);
    let near = tol * 1e3;
    let floors: Vec<(Id, f64, Vec<[f64; 2]>)> = drawn
        .areas
        .iter()
        .filter(|a| a.is_null() && !a.opening)
        .filter_map(|a| {
            let d = a.diaphragm.clone()?;
            let p: Vec<[f64; 3]> = a
                .nodes
                .iter()
                .filter_map(|id| xyz.get(id).copied())
                .collect();
            if p.len() < 3
                || p.len() != a.nodes.len()
                || p.iter().any(|q| (q[2] - p[0][2]).abs() > near)
            {
                return None;
            }
            Some((d, p[0][2], p.iter().map(|q| [q[0], q[1]]).collect()))
        })
        .collect();
    if floors.is_empty() {
        return;
    }
    let floor_corner: HashSet<Id> = am
        .areas
        .iter()
        .filter(|a| a.diaphragm.is_some())
        .flat_map(|a| a.nodes.iter().cloned())
        .collect();
    for n in am.nodes.iter_mut() {
        if n.diaphragm.is_some() || floor_corner.contains(&n.id) {
            continue;
        }
        if let Some((d, ..)) = floors.iter().find(|(_, z, poly)| {
            (n.z - z).abs() <= near && osab_solver::diaphragm::in_polygon(poly, [n.x, n.y], near)
        }) {
            n.diaphragm = Some(d.clone());
        }
    }
}
