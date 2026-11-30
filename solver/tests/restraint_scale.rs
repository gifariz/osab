//! The automatic restraint judges a joint's direction free when its stiffness is below 1e-12 of the largest
//! part one element gives the joint's three rotations (or translations). At a joint of a rigid diaphragm the
//! in-plane DOFs (UX, UY, RZ) go to the master, so the parts left at the joint can be tiny themselves; the
//! scale also counts what the joint's elements give it before that, so a diaphragm joint is judged as the
//! same joint outside a diaphragm.

use osab_solver::{analyze, Model};
use serde_json::json;

/// Four columns under a rigid floor, and a joint J of the floor held by a column pinned at its top (bending
/// released, torsion kept) that leans 3e-7 in X: the column's torsion gives J's RZ its full stiffness and
/// RX about 1e-13 of it.
fn model(diaphragm: bool) -> Model {
    let d = if diaphragm { json!("D1") } else { json!(null) };
    let mut nodes = Vec::new();
    let mut frames = Vec::new();
    let mut supports = Vec::new();
    for (i, (x, y)) in [(0.0, 0.0), (8.0, 0.0), (8.0, 6.0), (0.0, 6.0)]
        .into_iter()
        .enumerate()
    {
        nodes.push(json!({"id": format!("B{i}"), "x": x, "y": y, "z": 0}));
        nodes.push(json!({"id": format!("T{i}"), "x": x, "y": y, "z": 3.5, "diaphragm": "D1"}));
        frames.push(json!({"id": format!("C{i}"), "type": "frame", "nodes": [format!("B{i}"), format!("T{i}")],
                           "material": "C", "section": "S"}));
        supports.push(json!({"node": format!("B{i}"), "fix": "fixed"}));
    }
    nodes.push(json!({"id": "BJ", "x": 4.0 + 3.5 * 3e-7, "y": 3.0, "z": 0}));
    nodes.push(json!({"id": "J", "x": 4.0, "y": 3.0, "z": 3.5, "diaphragm": d}));
    frames.push(
        json!({"id": "CJ", "type": "frame", "nodes": ["BJ", "J"], "material": "C", "section": "S",
                       "releases": {"j": ["M2", "M3"]}}),
    );
    supports.push(json!({"node": "BJ", "fix": "fixed"}));
    serde_json::from_value(json!({
        "materials": [{"id": "C", "E": 25e6, "nu": 0.2}],
        "sections": [{"id": "S", "A": 0.16, "I22": 2.1e-3, "I33": 2.1e-3, "J": 3.6e-3}],
        "nodes": nodes, "frames": frames, "supports": supports,
        "diaphragms": [{"id": "D1"}],
        "load_cases": [{"id": "L", "node_loads": [{"node": "T0", "fx": 10.0}]}]
    }))
    .unwrap()
}

fn restrained_automatically(r: &osab_solver::results::Results) -> String {
    r.notes
        .iter()
        .find(|n| n.starts_with("Restrained automatically"))
        .cloned()
        .unwrap_or_default()
}

#[test]
fn a_diaphragm_joint_is_judged_like_the_same_joint_outside_one() {
    let outside = analyze(&model(false)).expect("runs");
    assert!(
        restrained_automatically(&outside).contains("J:rx"),
        "{:?}",
        outside.notes
    );
    let inside = analyze(&model(true)).expect("runs");
    assert!(
        restrained_automatically(&inside).contains("J:rx"),
        "{:?}",
        inside.notes
    );
    assert!(
        inside.instabilities.is_empty(),
        "{:?}",
        inside.instabilities
    );
}
