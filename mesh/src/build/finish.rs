//! The end of the mesh step: joints tied to area edges, loads on null objects, the closing note, and the result.

use std::collections::HashSet;

use osab_solver::results::MeshInfo;

use super::{Build, Meshed};
use crate::hanging;
use crate::nulls;

/// The loose joints a warning names at most.
const LISTED: usize = 50;

/// Edge constraints, null objects, the "Meshed" note; the analysis model and where its parts came from.
pub(super) fn finish(build: Build<'_>) -> Meshed {
    let Build {
        mut clock,
        obj,
        tol,
        mut notes,
        mesh_joints,
        am,
        parent,
        shell_info,
        pieces,
        frame_info,
        split_offsets,
        hinge_links,
        added_supports,
        ..
    } = build;
    let mut am = am.unwrap();
    am.edge_constraints = hanging::find(&am);
    if am.edge_ties == osab_solver::model::EdgeTies::Off && !am.edge_constraints.is_empty() {
        let required: HashSet<_> = am
            .areas
            .iter()
            .filter(|a| {
                am.area_section(&a.section)
                    .is_some_and(|s| am.area_has_fiber_wall(a, s))
            })
            .map(|a| &a.id)
            .collect();
        // No edge constraints: the joints they would tie are left loose, and listed.
        let mut seen = HashSet::new();
        let loose: Vec<&str> = am
            .edge_constraints
            .iter()
            .filter(|e| !required.contains(&e.area))
            .map(|e| e.node.0.as_str())
            .filter(|n| seen.insert(*n))
            .collect();
        if !loose.is_empty() {
            let shown = loose.len().min(LISTED);
            notes.push(format!(
            "Warning: edge constraints are off: {} joints lie on an edge of a shell element they are not tied to (loose): {}{}",
            loose.len(),
            loose[..shown].join(", "),
            if loose.len() > shown { ", ..." } else { "" }
        ));
        }
        am.edge_constraints.retain(|e| required.contains(&e.area));
    }
    clock.lap("mesh: joints tied to area edges");
    let (left_out, null_notes) = nulls::transfer(obj, &mut am, tol);
    clock.lap("mesh: null objects");
    notes.extend(null_notes);
    let n_shell = shell_info.len();
    let meshed_areas = shell_info
        .iter()
        .map(|s| &s.parent)
        .collect::<HashSet<_>>()
        .len();
    if n_shell > 0 || !pieces.is_empty() || !am.edge_constraints.is_empty() {
        let mut parts = Vec::new();
        if n_shell > 0 {
            parts.push(format!(
                "{meshed_areas} areas into {n_shell} shell elements"
            ));
        }
        if !pieces.is_empty() {
            parts.push(format!(
                "{} frames into {} pieces",
                pieces.len(),
                frame_info.len()
            ));
        }
        if !am.edge_constraints.is_empty() {
            parts.push(format!(
                "{} joints tied to area edges",
                am.edge_constraints.len()
            ));
        }
        if added_supports > 0 {
            parts.push(format!("edge restraints added at {added_supports} joints"));
        }
        notes.push(format!("Meshed: {}", parts.join(", ")));
    }
    clock.lap("mesh: notes");
    Meshed {
        info: MeshInfo {
            joints: mesh_joints,
            shells: shell_info,
            frames: frame_info,
            edge_constraints: am.edge_constraints.clone(),
            hinge_links: hinge_links.clone(),
        },
        model: am,
        pieces,
        offsets: split_offsets,
        parent,
        notes,
        left_out,
        hinge_links,
    }
}
