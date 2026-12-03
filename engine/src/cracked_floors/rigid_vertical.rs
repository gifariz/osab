use std::collections::HashMap;

use osab_solver::{Id, Model};

/// The stiffness factor of rigid vertical elements (`rigid_vertical`): their shortening a thousandth of its
/// own.
const RIGID_VERTICAL: f64 = 1000.0;

/// The model with its vertical elements made rigid along their height (`rigid_vertical`): every frame that is
/// not a beam by the angle limits gets its axial (A) modifier times [`RIGID_VERTICAL`]; every area that is not
/// a floor (a wall) its in-plane modifier along the in-plane axis nearer the vertical (f22 unless the area's
/// axes were turned), its bending and shear left as they are.
pub(super) fn rigid_vertical(model: &Model) -> Model {
    let mut m = model.clone();
    let beams: Vec<bool> = m.frames.iter().map(|f| model.is_beam(f)).collect();
    for (f, beam) in m.frames.iter_mut().zip(beams) {
        if !beam {
            f.modifiers.A *= RIGID_VERTICAL;
        }
    }
    let nodes: HashMap<&Id, [f64; 3]> = model
        .nodes
        .iter()
        .map(|n| (&n.id, osab_solver::model::coords(n)))
        .collect();
    let limit = model.angle_limits().beam_floor;
    for a in m.areas.iter_mut() {
        let Some(p) = a
            .nodes
            .iter()
            .map(|id| nodes.get(id).copied())
            .collect::<Option<Vec<_>>>()
        else {
            continue;
        };
        if p.len() < 3 {
            continue;
        }
        let axes = osab_solver::axes::area_axes(&p, a.angle);
        // A floor: its normal within the floor angle of vertical.
        let n = axes[2];
        if n[2].abs().acos().to_degrees() <= limit + 1e-9 {
            continue;
        }
        if axes[1][2].abs() >= axes[0][2].abs() {
            a.modifiers.f22 *= RIGID_VERTICAL;
        } else {
            a.modifiers.f11 *= RIGID_VERTICAL;
        }
    }
    m
}
