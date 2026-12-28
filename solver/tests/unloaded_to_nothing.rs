//! A structure that is loaded, unloaded to nothing and loaded again.
use osab_solver::Model;
use serde_json::{json, Value};

/// A portal frame with `links` from its foot to its corner, pushed by `P`.
fn portal(stages: Value, property: Option<Value>) -> Value {
    let mut v = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "M", "E": 24e6, "nu": 0.2}],
        "sections": [{"id": "S", "A": 0.0913, "I22": 1.3e-3, "I33": 1.7e-3, "J": 1e-3}],
        "nodes": [{"id": "1", "x": 0}, {"id": "2", "x": 0, "z": 3.1}, {"id": "3", "x": 4.3, "z": 3.1}, {"id": "4", "x": 4.3}],
        "supports": [{"node": "1", "fix": "fixed"}, {"node": "4", "fix": "fixed"}],
        "frames": [
            {"id": "A", "type": "frame", "nodes": ["1", "2"], "material": "M", "section": "S"},
            {"id": "B", "type": "frame", "nodes": ["2", "3"], "material": "M", "section": "S"},
            {"id": "C", "type": "frame", "nodes": ["4", "3"], "material": "M", "section": "S"}
        ],
        "load_patterns": [{"id": "P", "node_loads": [{"node": "2", "fx": 37.7, "fz": -71.3}]}],
        "load_cases": [
            {"id": "ST", "nonlinear": {"save_stages": "each", "stages": stages}},
            {"id": "ON", "nonlinear": {}, "loads": [{"pattern": "P"}]},
            {"id": "OFF", "nonlinear": {"continue_from": "ON"}, "loads": [{"pattern": "P", "scale": -1}]}
        ]
    });
    if let Some(p) = property {
        v["link_properties"] = json!([p]);
        v["links"] = json!([{"id": "L", "type": "linear", "nodes": ["1", "2"], "property": "G"}]);
    }
    v
}

/// The total load is nothing at the end of the second stage: loads, forces and reactions are round-off there, and
/// the unbalance is judged against the largest load in place so far. The same in a case that continues another.
#[test]
fn a_structure_unloaded_to_nothing_finds_its_balance() {
    let gap = json!({"id": "G", "stiffness": {"U1": 5e4}, "nonlinear": {"U1": {"law": "gap", "stiffness": 5e4, "opening": 1e-5}}});
    let load = |scale: f64| json!([{"pattern": "P", "on": "all", "scale": scale}]);
    for property in [None, Some(gap)] {
        for steps in [1, 4] {
            let mut v = portal(
                json!([
                    {"add": [{"group": "All"}], "loads": load(1.0)},
                    {"loads": load(-1.0)},
                    {},
                    {"loads": load(1.0)}
                ]),
                property.clone(),
            );
            v["load_cases"][0]["nonlinear"]["stage_steps"] = json!(steps);
            let r = osab_solver::analyze(&Model::from_json(&v.to_string()).unwrap()).unwrap();
            let ux = |c: &osab_solver::results::CaseResults| {
                c.displacements
                    .iter()
                    .find(|d| d.node.0 == "2")
                    .unwrap()
                    .values
                    .ux
            };
            assert!(r.cases.iter().all(|c| c.stopped.is_none()), "{:?}", r.notes);
            assert!(
                !r.notes
                    .iter()
                    .any(|n| n.contains("stopped") || n.contains("accepted")),
                "{:?}",
                r.notes
            );
            let end = |n: u32| {
                r.cases
                    .iter()
                    .rfind(|c| c.stage.as_ref().is_some_and(|s| s.number == n))
                    .unwrap()
            };
            let loaded = ux(end(1));
            assert!(loaded > 1e-3);
            for n in [2, 3] {
                assert!(
                    ux(end(n)).abs() <= 1e-12 * loaded,
                    "stage {n}: {}",
                    ux(end(n))
                );
            }
            assert!((ux(end(4)) - loaded).abs() <= 1e-9 * loaded);
            let off = r.cases.iter().find(|c| c.id.0 == "OFF").unwrap();
            assert!(ux(off).abs() <= 1e-12 * loaded, "{}", ux(off));
        }
    }
}
