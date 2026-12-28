//! Several modal cases in the results folder: the modal cases after the
//! first keep their mode shapes in `modes/<k>.bin` (format 9, written only then) and their heads in the
//! summary; a spectrum case on the second modal case and the combination using it, made later by the replay,
//! equal the full run's.

use std::path::PathBuf;

use osab_engine::store::{self as folder, fields, Stored, VERSION_STEPS};
use osab_solver::later::Kind;
use osab_solver::{Error, Model, Results};
use serde_json::json;

/// A cantilever column with a lateral mass and a dead load at its top (as solver/tests/several_modal_cases.rs);
/// two modal cases (mass sources A and B), the spectrum case on the second, an envelope with it.
fn model() -> Model {
    let v = json!({
        "version": 3,
        "materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "R", "A": 0.01, "I22": 1e-5, "I33": 2e-5, "J": 1e-5}],
        "nodes": [{"id": "1"}, {"id": "2", "z": 3.0}],
        "frames": [{"id": "C", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "R"}],
        "supports": [{"node": "1", "fix": "fixed"}],
        "masses": [{"node": "2", "ux": 4.0, "uy": 4.0}],
        "load_patterns": [{"id": "DEAD", "type": "dead", "node_loads": [{"node": "2", "fz": -98.0665}]}],
        "load_cases": [
            {"id": "D", "loads": [{"pattern": "DEAD"}]},
            {"id": "LAT", "node_loads": [{"node": "2", "fx": 1, "fy": 2}]}
        ],
        "mass_sources": [
            {"id": "A", "elements": false},
            {"id": "B", "elements": false, "loads": [{"pattern": "DEAD"}]}
        ],
        "modal_cases": [{"id": "M1", "modes": 2}, {"id": "M2", "modes": 2, "mass_source": "B"}],
        "spectrum_functions": [{"id": "F", "points": [[0, 0.5], [1, 1.0], [10, 0.2]]}],
        "spectrum_cases": [{"id": "RS", "modal": "M2", "loads": [{"dir": "X", "function": "F", "scale": 9.80665}]}],
        "load_combinations": [{"id": "C", "type": "envelope", "items": [{"case": "LAT", "scale": 1}, {"case": "RS", "scale": 1}]}]
    });
    Model::from_json(&v.to_string()).unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "osab-other-modal-test-{}-{name}.results",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

#[test]
fn the_other_modal_cases_are_stored_and_replayed() {
    let model = model();
    let full: Results = osab_engine::run(&model).unwrap();
    assert_eq!(full.other_modal.len(), 1);
    let dir = scratch("replay");
    osab_solver::later::set_at_run(&[]);
    let mut w = folder::RunWriter::create(&dir, &model).unwrap();
    let rest = osab_engine::run_each(&model, None, &mut |c| w.case(&c).map_err(Error::Invalid));
    osab_solver::later::reset_at_run();
    w.finish(&model, rest.unwrap()).unwrap();

    let index: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("index.json")).unwrap()).unwrap();
    assert_eq!(index["version"], VERSION_STEPS);
    assert_eq!(index["other_modes"], json!([{"id": "M2", "modes": 2}]));
    let mut stored = Stored::open(&dir).unwrap();
    // The shapes, exactly; the summary keeps the heads without them.
    let m2 = &full.other_modal[0];
    for (i, md) in m2.modes.iter().enumerate() {
        let shape: Vec<f64> = md.shape.iter().flat_map(|d| d.values.as_array()).collect();
        assert_eq!(stored.other_mode_shape(0, i).unwrap(), shape);
    }
    let summary = stored.summary().unwrap();
    assert_eq!(summary["other_modal"][0]["id"], "M2");
    assert_eq!(summary["other_modal"][0]["modes"][0]["shape"], json!([]));
    let states = stored.other_mode_states().unwrap();
    assert_eq!(states.len(), 1);
    assert_eq!(states[0].0 .0, "M2");
    assert_eq!(states[0].1[1].period, m2.modes[1].period);

    // The spectrum case on M2 and the envelope using it, made later by the replay, equal the run's.
    for kind in [Kind::Frames, Kind::Stories] {
        folder::make_all(&mut stored, kind).unwrap();
    }
    let mut checked = 0;
    for (k, c) in full.cases.iter().enumerate() {
        for kind in [Kind::Primary, Kind::Frames] {
            let mut v = folder::get(&mut stored, k, kind).unwrap();
            if kind == Kind::Primary {
                v.as_object_mut().unwrap().remove("displacements");
            }
            assert_eq!(v, fields(c, kind), "{} {kind:?}", c.id);
            checked += 1;
        }
    }
    assert!(full.cases.iter().any(|c| c.id.0 == "RS") && checked > 0);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn one_modal_case_keeps_format_8() {
    let mut model = model();
    model.modal_cases.truncate(1);
    model.spectrum_cases[0].modal = None;
    let dir = scratch("one");
    osab_solver::later::set_at_run(&[]);
    let mut w = folder::RunWriter::create(&dir, &model).unwrap();
    let rest = osab_engine::run_each(&model, None, &mut |c| w.case(&c).map_err(Error::Invalid));
    osab_solver::later::reset_at_run();
    w.finish(&model, rest.unwrap()).unwrap();
    let text = std::fs::read_to_string(dir.join("index.json")).unwrap();
    assert!(
        text.contains("\"version\": 8") && !text.contains("other_modes"),
        "{text}"
    );
    assert!(!dir.join("modes").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}
