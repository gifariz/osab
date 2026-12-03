//! The end of the mesh step: joints tied to area edges, loads on null objects, the closing note, and the result.

use std::collections::HashSet;

use osab_solver::results::MeshInfo;

use super::{Build, Meshed};
use crate::hanging;
use crate::nulls;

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
        added_supports,
        ..
    } = build;
    let mut am = am.unwrap();
    am.edge_constraints = hanging::find(&am);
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
        },
        model: am,
        pieces,
        offsets: split_offsets,
        parent,
        notes,
        left_out,
    }
}
