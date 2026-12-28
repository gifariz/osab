//! End-to-end engine tests for frame hinges and hinge monitors through `osab_engine::run` and the
//! results folder writer (`RunWriter`), as the app and `osab solve` run a model.

use osab_solver::Model;
use serde_json::json;
use std::time::{SystemTime, UNIX_EPOCH};

fn hinged_cantilever_with_monitors() -> Model {
    let v = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "C25", "E": 25000000.0, "nu": 0.2}],
        "sections": [{
            "id": "S300",
            "A": 0.09,
            "I22": 0.000675,
            "I33": 0.000675,
            "J": 0.0011390625,
            "As2": 0.075,
            "As3": 0.075
        }],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 0.0, "y": 0.0, "z": 4.0}
        ],
        "supports": [{"node": "1", "fix": "fixed"}],
        "hinge_properties": [{
            "id": "H-M3",
            "type": "moment-rotation",
            "direction": "M3",
            "points": [[0.002, 20.0], [0.022, 30.0], [0.042, 12.0], [0.102, 10.0]],
            "beyond_last": "extrapolate",
            "hysteresis": "kinematic"
        }],
        "frames": [{
            "id": "C1",
            "type": "frame",
            "nodes": ["1", "2"],
            "material": "C25",
            "section": "S300",
            "hinges": [{"property": "H-M3", "at": 0.05}]
        }],
        "monitors": [
            {"id": "h_m3", "frame": "C1", "hinge": 0, "measure": "force.M3"},
            {"id": "h_r3", "frame": "C1", "hinge": 0, "measure": "deformation.R3"},
            {"id": "h_pr3", "frame": "C1", "hinge": 0, "measure": "plastic.R3"}
        ],
        "load_patterns": [{
            "id": "LAT",
            "node_loads": [{"node": "2", "fx": 1.0}]
        }],
        "load_cases": [{
            "id": "PUSH",
            "loads": [{"pattern": "LAT"}],
            "nonlinear": {
                "control": {"type": "displacement", "joint": "2", "dof": "UX", "target": 0.44},
                "save": {"min_steps": 20, "max_steps": 200}
            }
        }]
    });
    Model::from_json(&v.to_string()).unwrap()
}

#[test]
fn hinge_monitors_work_through_engine_run_and_results_folder() {
    let model = hinged_cantilever_with_monitors();

    // 1. Through `osab_engine::run` (as the web app and callers run an unmeshed model).
    let res = osab_engine::run(&model).unwrap();
    assert_eq!(res.case_steps.len(), 1);
    let cs = &res.case_steps[0];
    assert_eq!(cs.case.0, "PUSH");
    assert_eq!(cs.columns.len(), 3);
    assert_eq!(cs.columns[0].monitor, "h_m3");
    assert_eq!(cs.columns[1].monitor, "h_r3");
    assert_eq!(cs.columns[2].monitor, "h_pr3");
    assert_eq!(cs.columns[0].definition["frame"], "C1");
    assert_eq!(cs.columns[0].definition["hinge"], 0);
    assert!(cs.history.len() >= 20, "steps: {}", cs.history.len());

    let last = cs.history.last().unwrap();
    let target_m3 = 9.5683872_f64;
    let target_r3 = 0.11494838_f64;
    let want_pr3 = last[1] - last[0] * 5.1e-9;
    let rel_m3 = (last[0] - target_m3).abs() / target_m3;
    let rel_r3 = (last[1] - target_r3).abs() / target_r3;
    eprintln!(
        "9a engine::run hinge monitors: steps={}, h_m3={:.15} (rel={rel_m3:.3e}), \
         h_r3={:.15} (rel={rel_r3:.3e}), h_pr3={:.15} (diff={:.3e})",
        cs.history.len(),
        last[0],
        last[1],
        last[2],
        (last[2] - want_pr3).abs()
    );
    assert!(rel_m3 < 5.85e-5, "h_m3 rel={rel_m3:.3e}");
    assert!(rel_r3 < 5.85e-5, "h_r3 rel={rel_r3:.3e}");
    assert!(
        (last[2] - want_pr3).abs() < 1e-12,
        "h_pr3={} vs {want_pr3}",
        last[2]
    );

    // 2. Through `RunWriter` + `osab_engine::run_each` (results folder 12, as `osab solve` and desktop app run).
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "osab_hinge_monitors_{}_{stamp}.results",
        std::process::id()
    ));
    let mut writer = osab_engine::store::RunWriter::create(&dir, &model).unwrap();
    let rest = osab_engine::run_each(&model, None, &mut |c| {
        writer.case(&c).map_err(osab_solver::Error::Invalid)
    })
    .unwrap();
    writer.finish(&model, rest).unwrap();

    let stored = osab_engine::store::Stored::open(&dir).unwrap();
    let (cols, hist) = stored.history(0).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(cols.len(), 3);
    assert_eq!(hist.len(), cs.history.len());
    assert_eq!(hist.last().unwrap(), last);
}

/// A hinge's two joints are one point, so the masses of a rigid floor do not depend on it: a beam whose
/// hinges stay practically rigid leaves the modes as they are, whichever beam it is.
#[test]
fn a_hinged_beam_keeps_the_masses_of_a_rigid_floor() {
    let joint = |i: usize| (6.0 * (i % 2) as f64, 4.0 * (i / 2) as f64);
    let modes = |hinged: Option<&str>| -> Vec<f64> {
        let mut nodes = Vec::new();
        let mut frames = Vec::new();
        for i in 0..4 {
            let (x, y) = joint(i);
            nodes.push(json!({"id": format!("B{i}"), "x": x, "y": y, "z": 0.0}));
            nodes.push(json!({"id": format!("T{i}"), "x": x, "y": y, "z": 3.0, "diaphragm": "F"}));
            frames.push(json!({"id": format!("C{i}"), "type": "frame", "nodes": [format!("B{i}"), format!("T{i}")],
                "material": "C25", "section": "S300"}));
        }
        for (id, a, b) in [("X0", 0, 1), ("X1", 2, 3), ("Y0", 0, 2), ("Y1", 1, 3)] {
            let mut beam = json!({"id": id, "type": "frame", "nodes": [format!("T{a}"), format!("T{b}")],
                "material": "C25", "section": "S300"});
            if hinged == Some(id) {
                beam["hinges"] =
                    json!([{"property": "H", "at": 0.0}, {"property": "H", "at": 1.0}]);
            }
            frames.push(beam);
        }
        let v = json!({
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "materials": [{"id": "C25", "E": 25000000.0, "nu": 0.2}],
            "sections": [{"id": "S300", "A": 0.09, "I22": 0.000675, "I33": 0.000675, "J": 0.0011390625,
                "As2": 0.075, "As3": 0.075}],
            "nodes": nodes,
            "supports": [{"node": "B0", "fix": "fixed"}, {"node": "B1", "fix": "fixed"},
                {"node": "B2", "fix": "fixed"}, {"node": "B3", "fix": "fixed"}],
            "diaphragms": [{"id": "F"}],
            "hinge_properties": [{"id": "H", "type": "moment-rotation", "direction": "M3",
                "relative": {"moment": false, "rotation": false},
                "points": [[0.0, 1e6], [0.02, 2e6]], "beyond_last": "extrapolate", "hysteresis": "kinematic"}],
            "frames": frames,
            "masses": [{"node": "T0", "ux": 10.0, "uy": 10.0}, {"node": "T1", "ux": 25.0, "uy": 25.0},
                {"node": "T2", "ux": 40.0, "uy": 40.0}, {"node": "T3", "ux": 15.0, "uy": 15.0}],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true},
            "modal_cases": [{"id": "MODES", "modes": 3}]
        });
        let model = Model::from_json(&v.to_string()).unwrap();
        let results = osab_engine::run(&model).unwrap();
        let modal = results.modal.as_ref().unwrap();
        modal.modes.iter().map(|m| m.period).collect()
    };
    let plain = modes(None);
    assert_eq!(plain.len(), 3);
    for beam in ["X0", "X1", "Y0", "Y1"] {
        for (got, want) in modes(Some(beam)).iter().zip(&plain) {
            assert!(
                (got / want - 1.0).abs() < 1e-4,
                "beam {beam}: period {got}, without hinges {want}"
            );
        }
    }
}
