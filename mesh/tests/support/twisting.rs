//! A test model shared by the results tests.

use osab_solver::Model;
use serde_json::json;

/// A beam inside a Membrane floor, pinned at both ends but keeping its torsion, with a torque on it: its two
/// joints can twist together about it (each alone is held by the beam's torsion), which the first
/// factorization finds and the floors' vanishing plate stiffness then holds.
pub fn chain(stop: bool) -> Model {
    let xs = [0.0, 10.0 / 3.0, 20.0 / 3.0, 10.0];
    let id = |i: usize, j: usize| format!("n{i}{j}");
    let mut nodes = Vec::new();
    for (i, x) in xs.iter().enumerate() {
        for (j, y) in [0.0, 5.0, 10.0].iter().enumerate() {
            nodes.push(json!({"id": id(i, j), "x": x, "y": y, "z": 3}));
        }
    }
    // The beam n11-n21 keeps its torsion; columns under its ends are pinned at the top (bending and
    // torsion released), so nothing else turns those joints about X.
    let mut frames = vec![
        json!({"id": "T", "type": "frame", "nodes": ["n11", "n21"], "material": "S",
                                 "section": "B", "releases": {"i": ["M2", "M3"], "j": ["M2", "M3"]}}),
    ];
    let mut supports = Vec::new();
    for (k, (i, j)) in [(0, 0), (3, 0), (3, 2), (0, 2), (1, 1), (2, 1)]
        .into_iter()
        .enumerate()
    {
        nodes.push(json!({"id": format!("b{k}"), "x": xs[i], "y": 5.0 * j as f64}));
        let mut c = json!({"id": format!("C{k}"), "type": "frame", "nodes": [format!("b{k}"), id(i, j)],
                           "material": "S", "section": "G"});
        if k >= 4 {
            c["releases"] = json!({"j": ["T", "M2", "M3"]});
        }
        frames.push(c);
        supports.push(json!({"node": format!("b{k}"), "fix": "fixed"}));
    }
    let edge = [
        (0, 0),
        (1, 0),
        (2, 0),
        (3, 0),
        (3, 1),
        (3, 2),
        (2, 2),
        (1, 2),
        (0, 2),
        (0, 1),
    ];
    for k in 0..edge.len() {
        let (a, b) = (edge[k], edge[(k + 1) % edge.len()]);
        frames.push(
            json!({"id": format!("E{k}"), "type": "frame", "nodes": [id(a.0, a.1), id(b.0, b.1)],
                           "material": "S", "section": "G"}),
        );
    }
    let mut areas = Vec::new();
    for i in 0..3 {
        for j in 0..2 {
            areas.push(json!({"id": format!("F{i}{j}"), "section": "D",
                              "nodes": [id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)]}));
        }
    }
    serde_json::from_value(json!({
        "materials": [{"id": "S", "E": 200e6, "nu": 0.3, "weight": 77}],
        "sections": [{"id": "G", "A": 0.02, "I22": 2e-4, "I33": 1e-3, "J": 1e-5},
                     {"id": "B", "A": 0.006, "I22": 5e-6, "I33": 1e-4, "J": 1e-6}],
        "area_sections": [{"id": "D", "type": "membrane", "material": "S", "thickness": 0.15}],
        "nodes": nodes, "frames": frames, "areas": areas, "supports": supports,
        "load_cases": [{"id": "Q", "node_loads": [{"node": "n11", "fz": -10.0}, {"node": "n21", "fz": -10.0}]},
                       {"id": "M", "node_loads": [{"node": "n11", "mx": 10.0}]}],
        "on_instability": if stop { "stop" } else { "continue" }
    }))
    .unwrap()
}
