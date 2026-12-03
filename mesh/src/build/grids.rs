//! The rectangular floors' grids: floors that overlap share the grid of the largest of them.

use super::planes::coplanar;
use super::{polygons_overlap, Build, Host, Kind};
use crate::geom::P2;

/// Groups of overlapping rectangular floors and the base (largest floor) of each.
pub(super) fn grids(build: &mut Build<'_>) {
    let (obj, tol, hosts) = (build.obj, build.tol, &build.hosts);
    let (host_boxes, clock) = (&build.host_boxes, &mut build.clock);
    // Rectangular floors that overlap share one grid (`rect`): the grid of the largest of them.
    let mut host_of_area_index: Vec<Option<usize>> = vec![None; obj.areas.len()];
    for (hi, h) in hosts.iter().enumerate().rev() {
        host_of_area_index[h.index] = Some(hi);
    }
    let rect_floor = |h: &Host| h.kind == Kind::Rectangular && !h.wall;
    let mut group: Vec<usize> = (0..hosts.len()).collect();
    fn root(group: &mut [usize], mut i: usize) -> usize {
        while group[i] != i {
            group[i] = group[group[i]];
            i = group[i];
        }
        i
    }
    for i in (0..hosts.len()).filter(|&i| rect_floor(&hosts[i])) {
        for j in host_boxes.near(i).into_iter().filter(|&j| j > i) {
            if !rect_floor(&hosts[j]) || !coplanar(&hosts[i], &hosts[j], tol) {
                continue;
            }
            let bj: Vec<P2> = hosts[j]
                .corners
                .iter()
                .map(|q| hosts[i].plane.to2(hosts[j].plane.to3(*q)))
                .collect();
            if polygons_overlap(&hosts[i].corners, &bj, tol) {
                let (ri, rj) = (root(&mut group, i), root(&mut group, j));
                group[ri.max(rj)] = ri.min(rj);
            }
        }
    }
    let roots: Vec<usize> = (0..hosts.len()).map(|i| root(&mut group, i)).collect();
    // The largest area of each group (the first of equals).
    let mut largest: Vec<Option<usize>> = vec![None; hosts.len()];
    for k in 0..hosts.len() {
        let best = &mut largest[roots[k]];
        if best.is_none_or(|b| hosts[k].size > hosts[b].size) {
            *best = Some(k);
        }
    }
    let base_of: Vec<usize> = roots.iter().map(|&r| largest[r].unwrap()).collect();

    clock.lap("mesh: rectangular grids");
    build.host_of_area_index = host_of_area_index;
    build.base_of = base_of;
}
