//! A floor polygon (more than 4 corners) whose corners are not in one plane: the mesh step meshes it on its
//! plane and places the joints on the surface through its straight edges (docs/SOURCES.md), so neighbours
//! sharing an edge meet it there; each element then has only a small warp, which the solver's warped-element
//! rule takes. A 4-corner area stays one warped element (engine/tests/warped_shells.rs).

use osab_solver::Model;
use serde_json::{json, Value};

const L: [[f64; 2]; 6] = [[0., 0.], [8., 0.], [8., 4.], [4., 4.], [4., 8.], [0., 8.]];

/// An 8 x 8 m L-shaped floor at z = 3 with pinned corners; corner `lift` raised by `dz`. With `next`, a flat
/// 4 x 4 m floor beside the edge x = 8 (corners 2 and 3), sharing it (tilted like that edge when `lift` is 2).
fn model(lift: usize, dz: f64, mesh: Option<Value>, next: bool) -> Model {
    let z = |k: usize| 3.0 + if k == lift { dz } else { 0.0 };
    let mut nodes: Vec<Value> = L
        .iter()
        .enumerate()
        .map(|(k, p)| json!({"id": (k + 1).to_string(), "x": p[0], "y": p[1], "z": z(k)}))
        .collect();
    let ids: Vec<String> = (1..=6).map(|k| k.to_string()).collect();
    let mut floor = json!({"id": "F", "nodes": ids, "section": "S"});
    if let Some(m) = mesh {
        floor["mesh"] = m;
    }
    let mut areas = vec![floor];
    let mut supports: Vec<Value> = ids
        .iter()
        .map(|id| json!({"node": id, "fix": "pinned"}))
        .collect();
    let mut loads = vec![json!({"area": "F", "dir": "Z", "q": -5})];
    if next {
        nodes.push(json!({"id": "7", "x": 12, "y": 0, "z": 3}));
        nodes.push(json!({"id": "8", "x": 12, "y": 4, "z": z(2)}));
        areas.push(json!({"id": "G", "nodes": ["2", "7", "8", "3"], "section": "S"}));
        supports.push(json!({"node": "7", "fix": "pinned"}));
        supports.push(json!({"node": "8", "fix": "pinned"}));
        loads.push(json!({"area": "G", "dir": "Z", "q": -5}));
    }
    serde_json::from_value(json!({
        "materials": [{"id": "C", "E": 25e6, "nu": 0.2}], "sections": [],
        "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.2}],
        "nodes": nodes, "areas": areas, "supports": supports,
        "mesh": {"floor_size": 1.0},
        "load_cases": [{"id": "Q", "area_loads": loads}]
    }))
    .unwrap()
}

fn dist_to_segment(p: [f64; 3], a: [f64; 3], b: [f64; 3]) -> (f64, f64) {
    let d: Vec<f64> = (0..3).map(|i| b[i] - a[i]).collect();
    let l2: f64 = d.iter().map(|x| x * x).sum();
    let t = (0..3).map(|i| (p[i] - a[i]) * d[i]).sum::<f64>() / l2;
    let q: Vec<f64> = (0..3).map(|i| a[i] + d[i] * t).collect();
    let e = (0..3).map(|i| (p[i] - q[i]).powi(2)).sum::<f64>().sqrt();
    (e, t)
}

#[test]
fn a_warped_polygon_is_meshed_with_its_joints_on_its_straight_edges() {
    let dz = 0.05;
    let model = model(2, dz, None, true);
    let m = osab_mesh::mesh(&model).expect("meshed, not refused");
    assert!(m.model.areas.len() > 20, "{}", m.model.areas.len());
    assert!(
        m.notes
            .iter()
            .any(|n| n.contains("not in one plane are meshed") && n.ends_with("F (5.000e-2)")),
        "{:?}",
        m.notes
    );
    // Every joint whose plan position lies on an edge of F lies on the straight 3D edge; every other joint
    // of F's elements lies about between the lowest and highest corner.
    let corner = |k: usize| {
        let n = &model.nodes[k];
        [n.x, n.y, n.z]
    };
    let mut on_edges = 0;
    for n in &m.model.nodes {
        let p = [n.x, n.y, n.z];
        for k in 0..6 {
            let (a, b) = (corner(k), corner((k + 1) % 6));
            let (plan, t) =
                dist_to_segment([p[0], p[1], 0.0], [a[0], a[1], 0.0], [b[0], b[1], 0.0]);
            if plan < 1e-9 && (-1e-9..=1.0 + 1e-9).contains(&t) {
                let (off, _) = dist_to_segment(p, a, b);
                assert!(off < 1e-9, "joint {} is {off} off edge {k}", n.id.0);
                on_edges += 1;
            }
        }
        // (Mean value interpolation can overshoot a little near the inner corner of a non-convex polygon.)
        assert!(
            n.z > 3.0 - 0.01 * dz && n.z < 3.0 + 1.01 * dz,
            "{}: {}",
            n.id.0,
            n.z
        );
    }
    assert!(on_edges > 24, "{on_edges}");
    // The flat neighbour shares the warped edge's joints: each joint on it is a corner of elements on both
    // sides.
    let at: std::collections::HashMap<&str, [f64; 3]> = m
        .model
        .nodes
        .iter()
        .map(|n| (n.id.0.as_str(), [n.x, n.y, n.z]))
        .collect();
    let mut shared = 0;
    for n in m.model.nodes.iter().filter(|n| (n.x - 8.0).abs() < 1e-9) {
        let sides: Vec<f64> = m
            .model
            .areas
            .iter()
            .filter(|e| e.nodes.contains(&n.id))
            .map(|e| {
                e.nodes.iter().map(|k| at[k.0.as_str()][0]).sum::<f64>() / e.nodes.len() as f64
            })
            .collect();
        assert!(
            sides.iter().any(|x| *x < 8.0) && sides.iter().any(|x| *x > 8.0),
            "joint {} at y = {}",
            n.id.0,
            n.y
        );
        shared += 1;
    }
    assert!(shared >= 5, "{shared}");
    let r = osab_engine::run(&model).expect("runs");
    // The whole load reaches the supports: 48 + 16 m2 x 5 kN/m2 (the warp adds a little area).
    let fz: f64 = r.cases[0].reactions.iter().map(|x| x.values.fz).sum();
    assert!(fz > 320.0 - 1e-6 && fz < 320.0 * 1.001, "{fz}");
}

#[test]
fn a_slightly_warped_polygon_deflects_like_the_flat_one() {
    let largest = |model: &Model| -> f64 {
        let r = osab_engine::run(model).unwrap();
        r.cases[0]
            .displacements
            .iter()
            .map(|d| d.values.uz.abs())
            .fold(0.0, f64::max)
    };
    let flat = largest(&model(2, 0.0, None, false));
    let warped = largest(&model(2, 0.002, None, false));
    assert!(flat > 1e-3, "{flat}");
    assert!((warped - flat).abs() < 0.02 * flat, "{warped} vs {flat}");
}

#[test]
fn a_warped_polygon_set_to_no_mesh_is_meshed_too() {
    let m = osab_mesh::mesh(&model(2, 0.05, Some(json!("none")), false)).unwrap();
    assert!(m.model.areas.len() > 1);
    assert!(
        m.notes.iter().any(|n| n.contains("no auto mesh")),
        "{:?}",
        m.notes
    );
    assert!(
        m.notes
            .iter()
            .any(|n| n.contains("not in one plane are meshed")),
        "{:?}",
        m.notes
    );
}

#[test]
fn a_warped_opening_is_refused() {
    let mut text = serde_json::to_value(model(9, 0.0, None, false)).unwrap();
    let nodes = text["nodes"].as_array_mut().unwrap();
    for (id, x, y, z) in [
        ("o1", 1., 1., 3.),
        ("o2", 2., 1., 3.),
        ("o3", 2., 2., 3.05),
        ("o4", 1., 2., 3.),
    ] {
        nodes.push(json!({"id": id, "x": x, "y": y, "z": z}));
    }
    text["areas"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "O", "nodes": ["o1", "o2", "o3", "o4"], "opening": true}));
    let model: Model = serde_json::from_value(text).unwrap();
    let Err(e) = osab_mesh::mesh(&model) else {
        panic!("refused")
    };
    let e = e.to_string();
    assert!(e.contains("opening O") && e.contains("must be flat"), "{e}");
}

/// A quad off its plane by no more than the joining distance (1 mm) is meshed as if flat, as the reference
/// program does (docs/phases/WARPED_SHELL_STUDY.md, probes b-d); more than that, it stays one warped element.
#[test]
fn a_quad_warped_by_a_hair_is_meshed() {
    let quad = |lift: f64| -> Model {
        serde_json::from_value(json!({
            "materials": [{"id": "C", "E": 25e6, "nu": 0.2}], "sections": [],
            "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.2}],
            "nodes": [{"id": "1", "z": 3}, {"id": "2", "x": 6, "z": 3},
                      {"id": "3", "x": 6, "y": 6, "z": 3.0 + lift}, {"id": "4", "y": 6, "z": 3}],
            "areas": [{"id": "F", "nodes": ["1", "2", "3", "4"], "section": "S"}],
            "supports": [{"node": "1", "fix": "pinned"}, {"node": "2", "fix": "pinned"},
                         {"node": "3", "fix": "pinned"}, {"node": "4", "fix": "pinned"}],
            "mesh": {"floor_size": 1.0},
            "load_cases": [{"id": "Q", "area_loads": [{"area": "F", "dir": "Z", "q": -5}]}]
        }))
        .unwrap()
    };
    let thin = osab_mesh::mesh(&quad(0.0005)).unwrap();
    assert!(thin.model.areas.len() > 20, "{}", thin.model.areas.len());
    assert!(
        !thin.notes.iter().any(|n| n.contains("not in one plane")),
        "{:?}",
        thin.notes
    );
    let r = osab_engine::run(&quad(0.0005)).expect("runs");
    let fz: f64 = r.cases[0].reactions.iter().map(|x| x.values.fz).sum();
    assert!((fz - 180.0).abs() < 1e-3, "{fz}");
    let warped = osab_mesh::mesh(&quad(0.005)).unwrap();
    assert_eq!(warped.model.areas.len(), 1);
}
