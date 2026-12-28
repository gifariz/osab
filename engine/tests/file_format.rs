//! The model file's format version: files without one (older) and with the current one are read; a file from a
//! newer OSAB is refused with a message that says so, by the solver and by the mesh step.

use osab_solver::model::MODEL_FORMAT;
use osab_solver::Model;
use serde_json::json;

fn cantilever(version: Option<u32>) -> String {
    let mut m = json!({
        "materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "R", "A": 0.01, "I22": 1e-5, "I33": 2e-5, "J": 1e-5}],
        "nodes": [{"id": "1"}, {"id": "2", "x": 3}],
        "frames": [{"id": "B", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "R"}],
        "supports": [{"node": "1", "fix": "fixed"}],
        "load_cases": [{"id": "P", "node_loads": [{"node": "2", "fz": -10}]}],
    });
    if let Some(v) = version {
        m["version"] = json!(v);
    }
    m.to_string()
}

#[test]
fn older_and_current_files_are_read() {
    for v in [None, Some(MODEL_FORMAT)] {
        let m = Model::from_json(&cantilever(v)).unwrap();
        assert_eq!(m.version, v);
        osab_solver::analyze(&m).unwrap();
        osab_engine::run(&m).unwrap();
    }
    // Written back with the version it was read with.
    let m = Model::from_json(&cantilever(Some(MODEL_FORMAT))).unwrap();
    assert_eq!(
        serde_json::to_value(&m).unwrap()["version"],
        json!(MODEL_FORMAT)
    );
}

#[test]
fn a_file_from_a_newer_osab_is_refused() {
    let text = cantilever(Some(MODEL_FORMAT + 1));
    let err = Model::from_json(&text).unwrap_err().to_string();
    assert!(
        err.contains("newer OSAB") && err.contains(&format!("file format {}", MODEL_FORMAT + 1)),
        "{err}"
    );
    let m: Model = serde_json::from_str(&text).unwrap();
    let err = osab_engine::run(&m).unwrap_err().to_string();
    assert!(err.contains("newer OSAB"), "{err}");
}

/// The cantilever with a nonlinear static case and a combination that uses it.
fn with_nonlinear_case(version: Option<u32>) -> String {
    let mut m: serde_json::Value = serde_json::from_str(&cantilever(version)).unwrap();
    m["load_cases"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "NL", "node_loads": [{"node": "2", "fz": -10}], "nonlinear": {}}));
    m["load_combinations"] = json!([
        {"id": "C", "type": "linear-add", "items": [{"case": "P", "scale": 1}, {"case": "NL", "scale": 1}]}
    ]);
    m.to_string()
}

#[test]
fn the_engine_runs_a_nonlinear_case_and_its_combination() {
    let m = Model::from_json(&with_nonlinear_case(Some(2))).unwrap();
    assert_eq!(m.format_needed(), 2);
    let r = osab_engine::run(&m).unwrap();
    assert!(r.failed.is_empty());
    let ids: Vec<&str> = r.cases.iter().map(|c| c.id.0.as_str()).collect();
    assert_eq!(ids, ["P", "NL", "C"]);
}

#[test]
fn the_mesh_step_refuses_a_nonlinear_field_in_an_older_file() {
    for version in [None, Some(1)] {
        let m: Model = serde_json::from_str(&with_nonlinear_case(version)).unwrap();
        let err = osab_engine::run(&m).unwrap_err().to_string();
        assert!(
            err.contains("load case NL (a nonlinear static case): this field needs file format 2"),
            "{err}"
        );
    }
}
