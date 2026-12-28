//! P-Delta in stages where stiff parts keep the unbalance above the target: the axial forces then change by
//! round-off at every trial, and a tangent made anew for each such change would never let the stage end.

use osab_solver::{analyze, Model};
use serde_json::{json, Value};

/// Two columns of two storeys (3 m each, four pieces a storey) with links of 1e12 as beams: 10 kN down, then 1 kN
/// along X and 1/7 kN along Y at each joint with a beam. Without stages the case ends with the unbalance at about 1e-6.
fn frame(staged: bool) -> Model {
    let (mut nodes, mut frames) = (Vec::new(), Vec::new());
    for c in 0..2 {
        for i in 0..9 {
            nodes.push(json!({"id": format!("{c}.{i}"), "x": 4.0 * c as f64, "y": 0.0, "z": 0.75 * i as f64}));
        }
        for i in 0..8 {
            frames.push(
                json!({"id": format!("F{c}.{i}"), "type": "frame", "material": "M", "section": "S",
                "nodes": [format!("{c}.{i}"), format!("{c}.{}", i + 1)]}),
            );
        }
    }
    let stiff: Value = ["U1", "U2", "U3", "R1", "R2", "R3"]
        .iter()
        .map(|d| (d.to_string(), json!(1e12)))
        .collect::<serde_json::Map<_, _>>()
        .into();
    let on = |load: Value| -> Vec<Value> {
        ["0.4", "0.8", "1.4", "1.8"]
            .iter()
            .map(|n| {
                let mut l = load.clone();
                l["node"] = json!(n);
                l
            })
            .collect()
    };
    let mut case = json!({"id": "C", "nonlinear": {"geometry": "p-delta"}});
    if staged {
        case["nonlinear"]["stages"] = json!([
            {"add": [{"group": "All"}], "loads": [{"pattern": "V", "on": "all"}]},
            {"loads": [{"pattern": "H", "on": "all"}]}
        ]);
    } else {
        case["loads"] = json!([{"pattern": "V"}, {"pattern": "H"}]);
    }
    let i = 0.1f64.powi(4) / 12.0;
    let v = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "M", "E": 2e8, "nu": 0.25}],
        "sections": [{"id": "S", "A": 0.01, "I22": i, "I33": i, "J": 1.41e-5, "As2": 0.0, "As3": 0.0}],
        "link_properties": [{"id": "K", "stiffness": stiff}],
        "nodes": nodes, "frames": frames,
        "links": [
            {"id": "L1", "type": "linear", "nodes": ["0.4", "1.4"], "property": "K"},
            {"id": "L2", "type": "linear", "nodes": ["0.8", "1.8"], "property": "K"}
        ],
        "supports": [{"node": "0.0", "fix": "fixed"}, {"node": "1.0", "fix": "fixed"}],
        "load_patterns": [
            {"id": "V", "node_loads": on(json!({"fz": -10.0}))},
            {"id": "H", "node_loads": on(json!({"fx": 1.0, "fy": 1.0 / 7.0}))}
        ],
        "load_cases": [case]
    });
    Model::from_json(&v.to_string()).unwrap()
}

#[test]
fn a_stage_with_p_delta_ends_where_the_unbalance_cannot_reach_its_target() {
    let top = |staged| {
        let r = analyze(&frame(staged)).unwrap();
        assert!(r.cases[0].stopped.is_none(), "{:?}", r.cases[0].stopped);
        let d = r.cases[0].displacements.iter().find(|d| d.node.0 == "1.8");
        d.unwrap().values.ux
    };
    let (staged, whole) = (top(true), top(false));
    assert!((whole - 0.0040979171).abs() < 1e-9, "{whole}");
    assert!((staged - whole).abs() < 1e-8 * whole, "{staged} {whole}");
}
