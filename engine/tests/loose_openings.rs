//! An opening that lies in no floor or wall cuts nothing (the real models 12 and 13: openings drawn where the
//! floor already leaves the hole, only touching its edge, or at a level with no floor under them). The reference
//! program accepts and runs such models; OSAB meshes them with a note, and the results are those of the model
//! without them.

use osab_solver::Model;
use serde_json::{json, Value};

/// A 10 x 10 m floor at z = 3 on four columns with a hole [4, 6] x [4, 6] cut by an opening, under a pressure;
/// `loose`: two more openings, one beside the floor touching its edge x = 10, one at z = 6 where no floor is.
fn model(loose: bool) -> Model {
    let mut nodes: Vec<Value> = Vec::new();
    let mut frames: Vec<Value> = Vec::new();
    let mut supports: Vec<Value> = Vec::new();
    let c = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
    for (i, p) in c.iter().enumerate() {
        nodes.push(json!({"id": format!("b{i}"), "x": p[0], "y": p[1], "z": 0}));
        nodes.push(json!({"id": format!("t{i}"), "x": p[0], "y": p[1], "z": 3}));
        frames.push(json!({"id": format!("C{i}"), "type": "frame", "nodes": [format!("b{i}"), format!("t{i}")],
                           "material": "C", "section": "COL"}));
        supports.push(json!({"node": format!("b{i}"), "fix": "fixed"}));
    }
    let mut areas = vec![json!({"id": "F", "nodes": ["t0", "t1", "t2", "t3"], "section": "SLAB"})];
    let mut opening = |id: &str, z: f64, poly: [[f64; 2]; 4]| {
        let ids: Vec<String> = (0..4).map(|k| format!("{id}{k}")).collect();
        for (n, p) in ids.iter().zip(poly) {
            nodes.push(json!({"id": n, "x": p[0], "y": p[1], "z": z}));
        }
        areas.push(json!({"id": id, "nodes": ids, "opening": true}));
    };
    opening("H", 3.0, [[4.0, 4.0], [6.0, 4.0], [6.0, 6.0], [4.0, 6.0]]);
    if loose {
        opening(
            "E",
            3.0,
            [[10.0, 2.0], [12.0, 2.0], [12.0, 4.0], [10.0, 4.0]],
        );
        opening("U", 6.0, [[2.0, 2.0], [3.0, 2.0], [3.0, 3.0], [2.0, 3.0]]);
    }
    serde_json::from_value(json!({
        "materials": [{"id": "C", "E": 25e6, "nu": 0.2}],
        "sections": [{"id": "COL", "A": 0.16, "I22": 0.0021, "I33": 0.0021, "J": 0.0036}],
        "area_sections": [{"id": "SLAB", "type": "shell-thin", "material": "C", "thickness": 0.2}],
        "nodes": nodes, "frames": frames, "areas": areas, "supports": supports,
        "mesh": {"floor": "general", "floor_size": 1.0},
        "load_cases": [{"id": "Q", "area_loads": [{"area": "F", "dir": "Z", "q": -5}]}]
    }))
    .unwrap()
}

#[test]
fn openings_in_no_floor_cut_nothing_and_are_noted() {
    let with = osab_mesh::mesh(&model(true)).expect("meshes");
    let without = osab_mesh::mesh(&model(false)).expect("meshes");
    let note = with
        .notes
        .iter()
        .find(|n| n.starts_with("Openings that lie in no floor or wall"))
        .expect("a note");
    assert!(note.ends_with(": E, U"), "{note}");
    assert!(!without
        .notes
        .iter()
        .any(|n| n.starts_with("Openings that lie in no floor")));
    // The same floor mesh (the hole cut, nothing else).
    assert_eq!(with.model.areas.len(), without.model.areas.len());
    let (a, b) = (
        osab_engine::run(&model(true)).unwrap(),
        osab_engine::run(&model(false)).unwrap(),
    );
    let (ra, rb) = (
        a.cases[0].base_reaction.unwrap(),
        b.cases[0].base_reaction.unwrap(),
    );
    assert!((ra[2] - 5.0 * 96.0).abs() < 1e-6, "{ra:?}");
    for (x, y) in ra.iter().zip(rb) {
        assert!((x - y).abs() <= 1e-9, "{ra:?} {rb:?}");
    }
}
