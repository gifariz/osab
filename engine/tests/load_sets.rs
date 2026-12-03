//! Shell load sets (`shell_load_sets`, `areas[].load_set`): a set's pressures act as their patterns' area
//! loads, downward. A floor with sets gives the results of the same floor with the pressures written as
//! area loads; an unknown set or pattern is refused.

use osab_solver::Model;
use serde_json::{json, Value};

/// Four 4 x 4 m floor areas on nine columns (fixed at their feet), patterns SDL and LL.
fn floor(sets: bool) -> Value {
    let mut nodes = vec![];
    let mut frames = vec![];
    let mut supports = vec![];
    for j in 0..3 {
        for i in 0..3 {
            let id = format!("{i}{j}");
            nodes.push(json!({"id": id, "x": 4 * i, "y": 4 * j, "z": 3}));
            nodes.push(json!({"id": format!("b{id}"), "x": 4 * i, "y": 4 * j, "z": 0}));
            frames.push(json!({"id": format!("C{id}"), "type": "frame", "nodes": [format!("b{id}"), id], "section": "COL", "material": "C"}));
            supports.push(json!({"node": format!("b{id}"), "fix": "fixed"}));
        }
    }
    let area = |i: i32, j: i32| {
        json!({"id": format!("A{i}{j}"), "section": "SLAB",
               "nodes": [format!("{i}{j}"), format!("{}{j}", i + 1), format!("{}{}", i + 1, j + 1), format!("{i}{}", j + 1)]})
    };
    let mut areas: Vec<Value> = vec![area(0, 0), area(1, 0), area(0, 1), area(1, 1)];
    // Set OFFICE on three areas, STORAGE on one.
    let set_of = ["OFFICE", "OFFICE", "OFFICE", "STORAGE"];
    let q = |set: &str, pattern: &str| match (set, pattern) {
        ("OFFICE", "SDL") => 1.5,
        ("OFFICE", "LL") => 2.4,
        ("STORAGE", "SDL") => 0.5,
        _ => 6.0,
    };
    let mut sdl = vec![];
    let mut ll = vec![];
    for (a, set) in areas.iter_mut().zip(set_of) {
        if sets {
            a["load_set"] = json!(set);
        } else {
            sdl.push(json!({"area": a["id"], "dir": "Z", "q": -q(set, "SDL")}));
            ll.push(json!({"area": a["id"], "dir": "Z", "q": -q(set, "LL")}));
        }
    }
    let mut m = json!({
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "C", "type": "concrete", "E": 25e6, "nu": 0.2, "weight": 24, "fc": 30000}],
        "sections": [{"id": "COL", "shape": {"type": "rectangle", "depth": 0.5, "width": 0.5}}],
        "area_sections": [{"id": "SLAB", "type": "shell-thin", "material": "C", "thickness": 0.2}],
        "nodes": nodes, "frames": frames, "areas": areas, "supports": supports,
        "mesh": {"floor": "rectangular", "floor_size": 1.0},
        "load_patterns": [
            {"id": "DEAD", "type": "dead", "self_weight": 1},
            {"id": "SDL", "type": "super-dead", "area_loads": sdl},
            {"id": "LL", "type": "live", "area_loads": ll},
        ],
        "load_cases": [
            {"id": "DEAD", "loads": [{"pattern": "DEAD", "scale": 1}]},
            {"id": "SDL", "loads": [{"pattern": "SDL", "scale": 1}]},
            {"id": "LL", "loads": [{"pattern": "LL", "scale": 1.5}]},
        ],
    });
    if sets {
        m["shell_load_sets"] = json!([
            {"id": "OFFICE", "loads": [{"pattern": "SDL", "q": 1.5}, {"pattern": "LL", "q": 2.4}]},
            {"id": "STORAGE", "loads": [{"pattern": "SDL", "q": 0.5}, {"pattern": "LL", "q": 6.0}]},
        ]);
    }
    m
}

fn run(v: Value) -> osab_solver::Results {
    let m: Model = serde_json::from_value(v).unwrap();
    osab_engine::run(&m).unwrap()
}

#[test]
fn load_sets_act_as_area_loads() {
    let (with, without) = (run(floor(true)), run(floor(false)));
    for (a, b) in with.cases.iter().zip(&without.cases) {
        assert_eq!(a.id, b.id);
        let fz: f64 = a.reactions.iter().map(|r| r.values.fz).sum();
        for (x, y) in a.displacements.iter().zip(&b.displacements) {
            assert_eq!(x.node, y.node);
            assert!(
                (x.values.uz - y.values.uz).abs() <= 1e-12 * (1.0 + y.values.uz.abs()),
                "{} {}",
                a.id,
                x.node
            );
        }
        if a.id.0 == "SDL" {
            // 3 x 16 m2 x 1.5 + 16 m2 x 0.5 kN/m2 = 80 kN up at the supports.
            assert!((fz - 80.0).abs() < 1e-6, "{fz}");
        }
    }
}

#[test]
fn unknown_sets_and_patterns_are_refused() {
    let mut v = floor(true);
    v["areas"][0]["load_set"] = json!("NOPE");
    let m: Model = serde_json::from_value(v).unwrap();
    let e = osab_engine::run(&m).unwrap_err().to_string();
    assert!(e.contains("unknown shell load set NOPE"), "{e}");
    let mut v = floor(true);
    v["shell_load_sets"][1]["loads"][0]["pattern"] = json!("WIND");
    let m: Model = serde_json::from_value(v).unwrap();
    let e = osab_engine::run(&m).unwrap_err().to_string();
    assert!(e.contains("unknown load pattern WIND"), "{e}");
}
