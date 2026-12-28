//! A model with plastic links in the results folder: folder format 12 with
//! the components in the primary kind, every kind of a case with laws with memory (and of a case on its end
//! stiffness) made by its run and kept (none is worked out again from its displacements), the components read back
//! as the run made them.

use osab_engine::store::{self as folder, Stored};
use osab_solver::later::Kind;
use osab_solver::{Error, Model};
use serde_json::json;

fn model() -> Model {
    Model::from_json(
        &json!({
            "version": 5,
            "materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
            "sections": [{"id": "R", "A": 0.01, "I22": 1e-5, "I33": 2e-5, "J": 1e-5}],
            "nodes": [{"id": "A"}, {"id": "B", "x": 1}, {"id": "E", "y": 3}, {"id": "F", "x": 4, "y": 3}],
            "frames": [{"id": "G", "type": "frame", "nodes": ["E", "F"], "material": "S", "section": "R"}],
            "supports": [{"node": "A", "fix": "fixed"}, {"node": "B", "fix": ["uy", "uz", "rx", "ry", "rz"]},
                         {"node": "E", "fix": "fixed"}, {"node": "F", "fix": "fixed"}],
            "links": [{"id": "L", "type": "linear", "nodes": ["A", "B"], "property": "PL"}],
            "link_properties": [{"id": "PL", "stiffness": {"U1": 2000}, "nonlinear": {"U1": {"law": "plastic",
                "hysteresis": "takeda", "points": [[-0.04, -50], [-0.01, -20], [0, 0], [0.01, 20], [0.04, 50]]}}}],
            "load_patterns": [{"id": "P", "node_loads": [{"node": "B", "fx": 30}]}],
            "load_cases": [{"id": "N", "loads": [{"pattern": "P"}], "nonlinear": {}},
                           {"id": "T", "loads": [{"pattern": "P"}], "stiffness_from": "N"},
                           {"id": "LIN", "loads": [{"pattern": "P"}]}]
        })
        .to_string(),
    )
    .unwrap()
}

#[test]
fn a_case_with_plastic_links_keeps_its_components_and_every_kind() {
    let model = model();
    let dir = std::env::temp_dir().join(format!("osab_plastic_{}.results", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    osab_solver::later::set_at_run(&[]);
    let mut w = folder::RunWriter::create(&dir, &model).unwrap();
    let rest = osab_engine::run_each(&model, None, &mut |c| w.case(&c).map_err(Error::Invalid));
    osab_solver::later::reset_at_run();
    w.finish(&model, rest.unwrap()).unwrap();
    let index: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("index.json")).unwrap()).unwrap();
    assert_eq!(index["version"], json!(12));
    let mut stored = Stored::open(&dir).unwrap();
    let memory = osab_engine::run(&model).unwrap();
    let n = stored.cases().iter().position(|e| e.id == "N").unwrap();
    // Made by the run with every kind, the frames included, though the run was asked for the primary only.
    assert!(stored.stored(n, Kind::Frames));
    let primary = folder::get(&mut stored, n, Kind::Primary).unwrap();
    let want = memory.cases.iter().find(|c| c.id.0 == "N").unwrap();
    assert_eq!(
        primary["components"],
        serde_json::to_value(&want.components).unwrap()
    );
    assert_eq!(primary["components"][0]["force"], json!(30.0));
    // So is a case on its end stiffness (its tangent is the memory's).
    let t = stored.cases().iter().position(|e| e.id == "T").unwrap();
    assert!(stored.stored(t, Kind::Frames));
    // A linear case keeps the run's kinds as before.
    let lin = stored.cases().iter().position(|e| e.id == "LIN").unwrap();
    assert!(!stored.stored(lin, Kind::Frames));
    let _ = std::fs::remove_dir_all(&dir);
}
