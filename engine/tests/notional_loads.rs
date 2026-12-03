//! Notional loads (`load_patterns[].notional`): a ratio times another pattern's gravity loads, its self-weight
//! too, along X or Y at the same places. The reference program's base reactions of the real model 02's two
//! notional cases equal -(ratio x the base pattern's vertical reaction) summed over their patterns, to 2.5e-6
//! (its printed digits); here, on a generated frame with a floor, the same holds to round-off.

use osab_solver::results::Step;
use osab_solver::{Id, Model};
use serde_json::json;

fn model() -> Model {
    serde_json::from_value(json!({
        "materials": [{"id": "C", "E": 25e6, "nu": 0.2, "weight": 24}],
        "sections": [{"id": "COL", "A": 0.16, "I22": 0.0021, "I33": 0.0021, "J": 0.0036},
                     {"id": "BEAM", "A": 0.12, "I22": 0.0009, "I33": 0.0036, "J": 0.002}],
        "area_sections": [{"id": "SLAB", "type": "shell-thin", "material": "C", "thickness": 0.2}],
        "nodes": [{"id": "1"}, {"id": "2", "x": 6}, {"id": "3", "x": 6, "y": 5}, {"id": "4", "y": 5},
                  {"id": "5", "z": 3}, {"id": "6", "x": 6, "z": 3}, {"id": "7", "x": 6, "y": 5, "z": 3},
                  {"id": "8", "y": 5, "z": 3}],
        "frames": [
            {"id": "C1", "type": "frame", "nodes": ["1", "5"], "material": "C", "section": "COL"},
            {"id": "C2", "type": "frame", "nodes": ["2", "6"], "material": "C", "section": "COL"},
            {"id": "C3", "type": "frame", "nodes": ["3", "7"], "material": "C", "section": "COL"},
            {"id": "C4", "type": "frame", "nodes": ["4", "8"], "material": "C", "section": "COL"},
            {"id": "B1", "type": "frame", "nodes": ["5", "6"], "material": "C", "section": "BEAM"},
            {"id": "B2", "type": "frame", "nodes": ["6", "7"], "material": "C", "section": "BEAM"},
            {"id": "B3", "type": "frame", "nodes": ["7", "8"], "material": "C", "section": "BEAM"},
            {"id": "B4", "type": "frame", "nodes": ["8", "5"], "material": "C", "section": "BEAM"}],
        "areas": [{"id": "F", "nodes": ["5", "6", "7", "8"], "section": "SLAB"}],
        "supports": [{"node": "1", "fix": "fixed"}, {"node": "2", "fix": "fixed"},
                     {"node": "3", "fix": "fixed"}, {"node": "4", "fix": "fixed"}],
        "mesh": {"floor": "general", "floor_size": 1.0},
        "load_patterns": [
            {"id": "DEAD", "type": "dead", "self_weight": 1,
             "node_loads": [{"node": "7", "fz": -30, "fx": 4}],
             "frame_loads": [{"type": "trapezoidal", "frame": "B1", "dir": "Z", "w1": -2, "w2": -5, "from": 1, "to": 4},
                             {"type": "point", "frame": "B2", "dir": "Z", "p": -7, "at": 2}],
             "area_loads": [{"area": "F", "dir": "Z", "q": -3}]},
            {"id": "NX", "type": "notional", "notional": {"pattern": "DEAD", "ratio": 0.002, "dir": "X"}},
            {"id": "NY", "type": "notional", "notional": {"pattern": "DEAD", "ratio": 0.003, "dir": "Y"}}],
        "load_cases": [{"id": "DEAD", "loads": [{"pattern": "DEAD"}]},
                       {"id": "NX", "loads": [{"pattern": "NX"}]},
                       {"id": "BOTH", "loads": [{"pattern": "NX", "scale": 2}, {"pattern": "NY"}]}]
    }))
    .unwrap()
}

#[test]
fn notional_loads_are_the_ratio_of_the_gravity_loads_along_x_or_y() {
    let r = osab_engine::run(&model()).expect("runs");
    let base = |id: &str| {
        r.case_step(&Id(id.into()), None::<Step>)
            .unwrap()
            .base_reaction
            .unwrap()
    };
    let (dead, nx, both) = (base("DEAD"), base("NX"), base("BOTH"));
    // The dead load weighs: self-weight, the joint, frame and area loads.
    assert!(dead[2] > 30.0 + 10.5 + 7.0 + 90.0, "{dead:?}");
    let near = |a: f64, b: f64| (a - b).abs() <= 1e-9 * b.abs().max(1.0);
    assert!(near(nx[0], -0.002 * dead[2]), "{nx:?} {dead:?}");
    assert!(near(nx[1], 0.0) && near(nx[2], 0.0), "{nx:?}");
    // Two notional patterns in one case, one scaled: the sum.
    assert!(near(both[0], -2.0 * 0.002 * dead[2]), "{both:?}");
    assert!(near(both[1], -0.003 * dead[2]), "{both:?}");
    // The joint's own X load of the base pattern has no vertical part: not followed.
    assert!(near(both[2], 0.0));
}
