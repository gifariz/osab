//! Pattern loads of history and buckling cases go through the mesh step like a load case's: onto the elements of
//! a meshed floor, the pieces of a beam, the beams around a Membrane floor, the floor under a null line.

use osab_engine::run;
use osab_mesh::mesh;
use osab_solver::model::LoadCase;
use osab_solver::Model;
use serde_json::{json, Value};

/// A 6 x 6 m floor on four columns with beams at its edges, meshed in 1.5 m elements; a null line over it.
fn floor(kind: &str) -> Value {
    let corners = [(0, 0), (6, 0), (6, 6), (0, 6)];
    let (mut nodes, mut frames, mut supports) = (vec![], vec![], vec![]);
    for (i, (x, y)) in corners.into_iter().enumerate() {
        nodes.push(json!({"id": format!("b{i}"), "x": x, "y": y, "z": 0}));
        nodes.push(json!({"id": format!("t{i}"), "x": x, "y": y, "z": 3}));
        frames.push(
            json!({"id": format!("C{i}"), "type": "frame", "material": "C", "section": "S",
            "nodes": [format!("b{i}"), format!("t{i}")]}),
        );
        frames.push(
            json!({"id": format!("B{i}"), "type": "frame", "material": "C", "section": "S",
            "nodes": [format!("t{i}"), format!("t{}", (i + 1) % 4)]}),
        );
        supports.push(json!({"node": format!("b{i}"), "fix": "fixed"}));
    }
    nodes.push(json!({"id": "n0", "x": 1, "y": 2, "z": 3}));
    nodes.push(json!({"id": "n1", "x": 5, "y": 2, "z": 3}));
    let mut loads = vec![json!({"frame": "B0", "type": "uniform", "dir": "Z", "w": -10.0})];
    if kind == "shell-thin" {
        frames.push(json!({"id": "N", "type": "frame", "nodes": ["n0", "n1"]}));
        loads.push(json!({"frame": "N", "type": "uniform", "dir": "Z", "w": -3.0}));
    }
    json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "C", "E": 3e7, "nu": 0.2, "weight": 25.0}],
        "sections": [{"id": "S", "A": 0.16, "I22": 2.1e-3, "I33": 2.1e-3, "J": 3.6e-3}],
        "area_sections": [{"id": "F", "type": kind, "material": "C", "thickness": 0.15}],
        "nodes": nodes, "frames": frames, "supports": supports,
        "areas": [{"id": "SL", "nodes": ["t0", "t1", "t2", "t3"], "section": "F"}],
        "mesh": {"max_size": 1.5},
        "mass_source": {"elements": true, "lateral_only": false},
        "load_patterns": [{"id": "L", "frame_loads": loads,
            "area_loads": [{"area": "SL", "dir": "Z", "q": -2.0}]}],
        "time_functions": [{"id": "R", "points": [[0, 0], [1, 1], [2, 1]]}],
        "load_cases": [{"id": "A", "loads": [{"pattern": "L"}]}],
        "modal_cases": [{"id": "M", "modes": 6}],
        "history_cases": [
            {"id": "HD", "type": "direct", "steps": {"count": 20, "dt": 0.1},
             "loads": [{"pattern": "L", "function": "R", "scale": 1.0}]},
            {"id": "HM", "type": "modal", "steps": {"count": 20, "dt": 0.1},
             "loads": [{"pattern": "L", "function": "R", "scale": 1.0}]}
        ],
        "buckling_cases": [{"id": "BU", "modes": 2, "loads": [{"pattern": "L", "scale": 1.0}]}]
    })
}

fn loads(c: &LoadCase) -> Value {
    json!([c.node_loads, c.frame_loads, c.area_loads])
}

#[test]
fn history_and_buckling_loads_reach_the_elements_like_a_load_case() {
    for kind in ["shell-thin", "membrane"] {
        let model: Model = serde_json::from_value(floor(kind)).unwrap();
        let am = mesh(&model).unwrap_or_else(|e| panic!("{kind}: {e}")).model;
        let want = loads(&am.load_cases[0]);
        assert!(
            want[1].as_array().unwrap().len() > 1,
            "{kind}: the beam is in pieces"
        );
        for h in &am.history_cases {
            assert_eq!(
                loads(h.loads[0].loads.as_deref().unwrap()),
                want,
                "{kind} {}",
                h.id
            );
        }
        let b = am.buckling_cases[0].expanded.as_deref().unwrap();
        assert_eq!(loads(b), want, "{kind}");

        let r = run(&model).unwrap();
        assert!(r.failed.is_empty(), "{kind}: {:?}", r.failed);
        assert_eq!(r.buckling[0].modes.len(), 2);
    }
}
