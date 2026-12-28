//! A yielding part that an earlier case moved back by a rounding amount: the piece ahead of its memory ends right
//! at the next case's start. That case steps over it and goes on.

use osab_solver::{analyze, Model};
use serde_json::{json, Value};

/// A joint held by a bar and, beside it, a part that yields at 15 kN (elastic 15,000 kN/m, then 1,500), pushed
/// by `loads` one after the other, each case going on from the one before. The displacement after the last.
fn pushed(loads: &[f64], law: &str, geometry: &str) -> f64 {
    let cases: Vec<Value> = (loads.iter().enumerate())
        .map(|(i, f)| {
            let mut c = json!({"id": format!("L{i}"), "loads": [{"pattern": "P", "scale": f}],
                "nonlinear": {"geometry": geometry}});
            if i > 0 {
                c["nonlinear"]["continue_from"] = json!(format!("L{}", i - 1));
            }
            c
        })
        .collect();
    let v = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [], "sections": [], "frames": [],
        "nodes": [{"id": "0", "x": 0}, {"id": "1", "x": 1}],
        "supports": [{"node": "0", "fix": "fixed"}, {"node": "1", "fix": ["uy", "uz", "rx", "ry", "rz"]}],
        "link_properties": [
            {"id": "BAR", "stiffness": {"U1": 8000.0}},
            {"id": "PART", "stiffness": {"U1": 15000.0}, "nonlinear": {"U1": {"law": "plastic", "hysteresis": law,
                "points": [[-0.1, -163.5], [-0.001, -15.0], [0, 0], [0.001, 15.0], [0.1, 163.5]]}}}
        ],
        "links": [
            {"id": "B", "type": "linear", "nodes": ["0", "1"], "property": "BAR"},
            {"id": "P", "type": "linear", "nodes": ["0", "1"], "property": "PART"}
        ],
        "load_patterns": [{"id": "P", "node_loads": [{"node": "1", "fx": 1.0}]}],
        "load_cases": cases
    });
    let r = analyze(&Model::from_json(&v.to_string()).unwrap()).unwrap();
    let stopped: Vec<_> = r.notes.iter().filter(|n| n.contains("stopped")).collect();
    assert!(stopped.is_empty(), "{law} {loads:?}: {stopped:?}");
    let last = r.cases.last().unwrap();
    last.displacements
        .iter()
        .find(|d| d.node.0 == "1")
        .unwrap()
        .values
        .ux
}

#[test]
fn a_part_turned_back_by_roundoff_does_not_stop_the_next_case() {
    for law in ["kinematic", "takeda", "isotropic"] {
        for first in [5.0, 23.0, 30.0] {
            for back in [1e-13, 1e-11, 1e-10, 1e-9, 1e-7] {
                for sign in [1.0, -1.0] {
                    // 23 kN at 1 mm, then 9.5 kN more for each mm: 60 kN at 1 + 37 / 9.5 mm.
                    let loads = [first * sign, -first * sign * back, (60.0 - first) * sign];
                    let u = pushed(&loads, law, "none");
                    let want = sign * (0.001 + 37.0 / 9500.0);
                    assert!(
                        (u - want).abs() < 1e-7 * want.abs(),
                        "{law} {loads:?}: {u} {want}"
                    );
                }
            }
        }
    }
}
