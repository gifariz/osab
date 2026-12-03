//! A beam ending a fraction of a millimetre off a girder's line (a converted model's rounded coordinates): the
//! girder is split at the beam's end joint, so the beam is framed into it and its load reaches the supports.
//! Before, the joint was not on the girder and was held by nothing.

use osab_solver::Model;
use serde_json::json;

fn model(off: f64) -> Model {
    serde_json::from_value(json!({
        "materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "G", "A": 0.02, "I22": 2e-4, "I33": 1e-3, "J": 1e-5},
                     {"id": "B", "A": 0.006, "I22": 5e-6, "I33": 1e-4, "J": 1e-6}],
        "nodes": [{"id": "1", "z": 3}, {"id": "2", "x": 8, "z": 3},
                  {"id": "3", "x": 3, "y": off, "z": 3}, {"id": "4", "x": 3, "y": 5, "z": 3},
                  {"id": "c1"}, {"id": "c2", "x": 8}, {"id": "c4", "x": 3, "y": 5}],
        "frames": [
            {"id": "G", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "G"},
            {"id": "B", "type": "frame", "nodes": ["3", "4"], "material": "S", "section": "B",
             "releases": {"i": ["T", "M2", "M3"], "j": ["M2", "M3"]}},
            {"id": "C1", "type": "frame", "nodes": ["c1", "1"], "material": "S", "section": "G"},
            {"id": "C2", "type": "frame", "nodes": ["c2", "2"], "material": "S", "section": "G"},
            {"id": "C4", "type": "frame", "nodes": ["c4", "4"], "material": "S", "section": "G"}],
        "supports": [{"node": "c1", "fix": "fixed"}, {"node": "c2", "fix": "fixed"}, {"node": "c4", "fix": "fixed"}],
        "load_cases": [{"id": "Q", "frame_loads": [{"type": "uniform", "frame": "B", "dir": "Z", "w": -10}]}]
    }))
    .unwrap()
}

#[test]
fn a_beam_ending_a_fraction_of_a_millimetre_off_a_girder_is_framed_into_it() {
    for off in [0.0, 0.0007] {
        let r = osab_engine::run(&model(off)).unwrap_or_else(|e| panic!("{off}: {e}"));
        assert!(r.instabilities.is_empty(), "{off}: {:?}", r.instabilities);
        assert!(
            !r.notes.iter().any(|n| n.contains("held by almost nothing")),
            "{off}: {:?}",
            r.notes
        );
        let c = &r.cases[0];
        let eq = c.equilibrium.as_ref().unwrap();
        assert!(
            eq.relative_error < 1e-9 && eq.residual < 1e-9,
            "{off}: {eq:?}"
        );
        // The beam's end on the girder moves with the girder (millimetres), not on its own.
        let uz = c
            .displacements
            .iter()
            .find(|d| d.node.0 == "3")
            .unwrap()
            .values
            .uz;
        assert!(uz.abs() < 0.01, "{off}: {uz}");
    }
}

/// The same girder with a second beam from the other side ending on it at (3, 0), 0.7 mm from the first
/// beam's end: the girder is split at one of the two joints, not at both (that would leave a piece 0.7 mm
/// long square to the girder, some 1e10 times stiffer than its neighbours); the other is tied to it rigidly.
#[test]
fn two_joints_closer_than_the_joining_distance_make_no_short_piece() {
    let mut json = serde_json::to_value(model(0.0007)).unwrap();
    json["nodes"].as_array_mut().unwrap().extend([
        json!({"id": "5", "x": 3, "z": 3}),
        json!({"id": "6", "x": 3, "y": -5, "z": 3}),
        json!({"id": "c6", "x": 3, "y": -5}),
    ]);
    json["frames"].as_array_mut().unwrap().extend([
        json!({"id": "B2", "type": "frame", "nodes": ["5", "6"], "material": "S", "section": "B",
               "releases": {"i": ["T", "M2", "M3"], "j": ["M2", "M3"]}}),
        json!({"id": "C6", "type": "frame", "nodes": ["c6", "6"], "material": "S", "section": "G"}),
    ]);
    json["supports"]
        .as_array_mut()
        .unwrap()
        .push(json!({"node": "c6", "fix": "fixed"}));
    json["load_cases"][0]["frame_loads"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type": "uniform", "frame": "B2", "dir": "Z", "w": -10}));
    let m: Model = serde_json::from_value(json).unwrap();
    let meshed = osab_mesh::mesh(&m).expect("meshes");
    let at: std::collections::HashMap<&str, [f64; 3]> = meshed
        .model
        .nodes
        .iter()
        .map(|n| (n.id.0.as_str(), [n.x, n.y, n.z]))
        .collect();
    for f in &meshed.model.frames {
        let (a, b) = (at[f.nodes[0].0.as_str()], at[f.nodes[1].0.as_str()]);
        let d = ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        assert!(d >= 0.001, "{} is {d} long", f.id.0);
    }
    let r = osab_engine::run(&m).expect("runs");
    assert!(r.instabilities.is_empty(), "{:?}", r.instabilities);
    assert!(
        !r.notes.iter().any(|n| n.contains("Ill-conditioned")),
        "{:?}",
        r.notes
    );
    let eq = r.cases[0].equilibrium.as_ref().unwrap();
    assert!(eq.relative_error < 1e-9 && eq.residual < 1e-9, "{eq:?}");
    let fz: f64 = r.cases[0].reactions.iter().map(|x| x.values.fz).sum();
    let total = 10.0 * (5.0 - 0.0007 + 5.0);
    assert!((fz - total).abs() < 1e-9 * total, "{fz}");
    assert!(
        r.notes
            .iter()
            .any(|n| n.starts_with("Joints on a frame's line closer") && n.contains("3/5")),
        "{:?}",
        r.notes
    );
}
