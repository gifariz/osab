//! Acceptance status bands:
//! hand-verified link, frame-hinge, and fiber-wall bands per record and per set statistic
//! (`mean` and `max`), unloading keeps peak band, reordered `limit_states`, skipped
//! missing limit states, `bands` omitted when no `components` check exists, did-not-finish
//! record set, and stored `acceptance.json` parity.

use std::path::Path;

use osab_design::acceptance::{CheckStatus, ComponentKind};
use osab_engine::store::{self, RunWriter, Stored};
use osab_solver::model::{AcceptanceStatistic, Model};
use osab_solver::results::Step;
use serde_json::{json, Value};

fn run_to_folder(model: &Model, dir: &Path) -> Stored {
    let _ = std::fs::remove_dir_all(dir);
    let mut w = RunWriter::create(dir, model).unwrap();
    let r = osab_engine::run_each(model, None, &mut |c| {
        w.case(&c).map_err(osab_solver::Error::Invalid)
    })
    .unwrap();
    w.finish(model, r).unwrap();
    Stored::open(dir).unwrap()
}

fn close(actual: f64, expected: f64, tol: f64, label: &str) {
    assert!(
        (actual - expected).abs() <= tol,
        "{label}: actual={actual} expected={expected} diff={} tol={tol}",
        (actual - expected).abs()
    );
}

/// SDOF plastic link pushed by two records (small and large) so we can hand-check per-record and
/// set (`mean` and `max`) bands, reordered `limit_states`, missing `LS`, and `bands` omission.
fn link_two_record_model() -> Value {
    json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "M", "E": 200e6, "nu": 0.3}],
        "sections": [],
        "link_properties": [{
            "id": "PL",
            "stiffness": {"U1": 10000.0},
            "nonlinear": {
                "U1": {
                    "law": "plastic",
                    "hysteresis": "kinematic",
                    "points": [[-1.0, -110.0], [-0.01, -100.0], [0.0, 0.0], [0.01, 100.0], [1.0, 110.0]],
                    "limits": {"IO": 0.005, "LS": 0.020, "CP": 0.050}
                }
            }
        }],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 1.0, "y": 0.0, "z": 0.0}
        ],
        "links": [{"id": "K1", "type": "linear", "nodes": ["1", "2"], "property": "PL"}],
        "supports": [
            {"node": "1", "fix": "fixed"},
            {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
        ],
        "load_patterns": [
            {"id": "PX", "node_loads": [{"node": "2", "fx": 1.0}]}
        ],
        "spectrum_functions": [{
            "id": "SP",
            "damping": 0.05,
            "points": [[0.0, 1.0], [4.0, 1.0]]
        }],
        "time_functions": [
            {"id": "F1", "points": [[0.0, 0.0], [1.0, 0.0]]},
            {"id": "F2", "points": [[0.0, 0.0], [1.0, 0.0]]}
        ],
        "ground_motions": [
            {"id": "GM1", "h1": "F1"},
            {"id": "GM2", "h1": "F2"}
        ],
        "load_cases": [
            {
                "id": "R1",
                "type": "static",
                "loads": [{"pattern": "PX", "scale": 1.0}],
                "nonlinear": {
                    "control": {"type": "displacement", "joint": "2", "dof": "UX", "target": 0.010},
                    "save": {"min_steps": 5, "max_steps": 10}
                }
            },
            {
                "id": "R2",
                "type": "static",
                "loads": [{"pattern": "PX", "scale": 1.0}],
                "nonlinear": {
                    "control": {"type": "displacement", "joint": "2", "dof": "UX", "target": 0.060},
                    "save": {"min_steps": 5, "max_steps": 10}
                }
            }
        ],
        "load_combinations": [{
            "id": "SET",
            "type": "mean",
            "of": "peaks",
            "items": [{"case": "R1", "scale": 1.0}, {"case": "R2", "scale": 1.0}]
        }],
        "record_sets": [{
            "id": "RS",
            "motions": ["GM1", "GM2"],
            "target": {"function": "SP", "scale": 1.0},
            "periods": [0.1, 1.0],
            "mean": "SET"
        }],
        "limit_states": [{"id": "IO"}, {"id": "LS"}, {"id": "CP"}],
        "acceptance": {
            "checks": [
                {"id": "C_IO_MEAN", "quantity": "components", "limit_state": "IO", "over": "SET", "statistic": "mean"},
                {"id": "C_LS_MAX", "quantity": "components", "limit_state": "LS", "over": "SET", "statistic": "max"}
            ]
        }
    })
}

#[test]
fn link_bands_hand_verified_and_stored_json_parity() {
    let v = link_two_record_model();
    let model = Model::from_json(&v.to_string()).unwrap();
    let results = osab_engine::run(&model).unwrap();
    let acc = osab_engine::acceptance(&model, &results).unwrap();

    // Exact peaks: R1 -> 0.010 (>= IO 0.005, < LS 0.020 => IO), R2 -> 0.060 (>= CP 0.050 => CP).
    // Mean = (0.010 + 0.060)/2 = 0.035 (>= LS 0.020, < CP 0.050 => LS).
    // Max  = 0.060 (>= CP 0.050 => CP), governing_case = R2.
    assert_eq!(acc.bands.len(), 1);
    let set = &acc.bands[0];
    assert_eq!(set.over.0, "SET");
    assert_eq!(set.status, CheckStatus::Ok);
    assert!(set.unfinished.is_empty());
    assert_eq!(set.components.len(), 1);

    let comp = &set.components[0];
    assert_eq!(comp.kind, ComponentKind::Link);
    assert_eq!(comp.element.0, "K1");
    assert_eq!(comp.direction, "U1");
    assert_eq!(comp.sign, None);

    assert_eq!(comp.records.len(), 2);
    assert_eq!(comp.records[0].case.0, "R1");
    assert_eq!(
        comp.records[0].band.as_ref().map(|b| b.0.as_str()),
        Some("IO")
    );
    close(comp.records[0].demand, 0.010, 1e-9, "R1 demand");
    assert!(comp.records[0].governing_step.is_some());

    assert_eq!(comp.records[1].case.0, "R2");
    assert_eq!(
        comp.records[1].band.as_ref().map(|b| b.0.as_str()),
        Some("CP")
    );
    close(comp.records[1].demand, 0.060, 1e-9, "R2 demand");
    let r2_step = comp.records[1].governing_step;
    assert!(r2_step.is_some());

    assert_eq!(comp.set.len(), 2);
    assert_eq!(comp.set[0].statistic, AcceptanceStatistic::Mean);
    assert_eq!(comp.set[0].band.as_ref().map(|b| b.0.as_str()), Some("LS"));
    close(comp.set[0].demand, 0.035, 1e-9, "mean demand");
    assert_eq!(comp.set[0].governing_case.0, "R2");
    assert_eq!(comp.set[0].governing_step, r2_step);

    assert_eq!(comp.set[1].statistic, AcceptanceStatistic::Max);
    assert_eq!(comp.set[1].band.as_ref().map(|b| b.0.as_str()), Some("CP"));
    close(comp.set[1].demand, 0.060, 1e-9, "max demand");
    assert_eq!(comp.set[1].governing_case.0, "R2");
    assert_eq!(comp.set[1].governing_step, r2_step);

    // Stored folder acceptance.json must match in-memory evaluation exactly.
    let dir = std::env::temp_dir().join("osab_test_a2_link_bands");
    let mut stored = run_to_folder(&model, &dir);
    let stored_acc = store::acceptance(&mut stored).unwrap();
    assert_eq!(stored_acc, acc);
    let raw = std::fs::read_to_string(dir.join("acceptance.json")).unwrap();
    assert!(
        raw.contains("\"bands\""),
        "acceptance.json must contain bands"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bands_omitted_when_model_has_no_components_check() {
    let mut v = link_two_record_model();
    v["acceptance"]["checks"] = json!([]);
    let model = Model::from_json(&v.to_string()).unwrap();
    let results = osab_engine::run(&model).unwrap();
    let acc = osab_engine::acceptance(&model, &results).unwrap();

    assert!(acc.bands.is_empty());
    let json_text = serde_json::to_string(&acc).unwrap();
    assert!(
        !json_text.contains("\"bands\""),
        "bands must be omitted when no components check exists: {json_text}"
    );
}

#[test]
fn reordered_limit_states_and_missing_ls_limit_skipped() {
    // 1. Reorder limit_states to [CP, LS, IO]: R2 (0.060) exceeds all three, so the LAST in
    // limit_states order with usage_ratio >= 1.0 is IO (proving limit_states order governs,
    // not numerical sorting). R1 (0.010) exceeds only IO -> IO.
    let mut v_reordered = link_two_record_model();
    v_reordered["limit_states"] = json!([{"id": "CP"}, {"id": "LS"}, {"id": "IO"}]);
    let m1 = Model::from_json(&v_reordered.to_string()).unwrap();
    let r1 = osab_engine::run(&m1).unwrap();
    let a1 = osab_engine::acceptance(&m1, &r1).unwrap();
    let c1 = &a1.bands[0].components[0];
    assert_eq!(
        c1.records[0].band.as_ref().map(|b| b.0.as_str()),
        Some("IO")
    );
    assert_eq!(
        c1.records[1].band.as_ref().map(|b| b.0.as_str()),
        Some("IO")
    );
    assert_eq!(c1.set[0].band.as_ref().map(|b| b.0.as_str()), Some("IO"));

    // 2. Missing LS limit on the component: IO=0.020, CP=0.050 (no LS).
    // R1 = 0.010 (< IO 0.020 -> null), R2 = 0.060 (>= CP 0.050 -> CP),
    // Mean = 0.035 (>= IO 0.020, < CP 0.050, LS missing -> IO).
    let mut v_missing = link_two_record_model();
    v_missing["link_properties"][0]["nonlinear"]["U1"]["limits"] =
        json!({"IO": 0.020, "CP": 0.050});
    v_missing["acceptance"]["checks"] = json!([
        {"id": "C_IO_MEAN", "quantity": "components", "limit_state": "IO", "over": "SET", "statistic": "mean"},
        {"id": "C_CP_MAX", "quantity": "components", "limit_state": "CP", "over": "SET", "statistic": "max"}
    ]);
    let m2 = Model::from_json(&v_missing.to_string()).unwrap();
    let r2 = osab_engine::run(&m2).unwrap();
    let a2 = osab_engine::acceptance(&m2, &r2).unwrap();
    let c2 = &a2.bands[0].components[0];
    assert_eq!(c2.records[0].band, None, "below IO must be null");
    assert_eq!(
        c2.records[1].band.as_ref().map(|b| b.0.as_str()),
        Some("CP")
    );
    assert_eq!(c2.set[0].band.as_ref().map(|b| b.0.as_str()), Some("IO"));
    assert_eq!(c2.set[1].band.as_ref().map(|b| b.0.as_str()), Some("CP"));
}

#[test]
fn frame_hinge_unloading_keeps_peak_band_ls() {
    // Cantilever beam with an M3 hinge at the fixed base, driven by a direct-history force pulse
    // that pushes the hinge past LS (below CP) and then unloads back to zero force.
    let v = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "M", "E": 200e6, "nu": 0.3, "rho": 0.0}],
        "sections": [{"id": "B", "A": 0.05, "I33": 0.001, "I22": 0.001, "As2": 0.04, "As3": 0.04, "J": 0.001}],
        "hinge_properties": [{
            "id": "H1",
            "type": "moment-rotation",
            "direction": "M3",
            "hysteresis": "kinematic",
            "points": [[0.0, 100.0], [0.05, 120.0], [0.08, 20.0], [0.10, 20.0]],
            "limits": {"IO": 0.005, "LS": 0.015, "CP": 0.040}
        }],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 2.0, "y": 0.0, "z": 0.0}
        ],
        "frames": [{
            "id": "B1",
            "type": "frame",
            "nodes": ["1", "2"],
            "material": "M",
            "section": "B",
            "hinges": [{"property": "H1", "at": 0.0}]
        }],
        "supports": [{"node": "1", "fix": "fixed"}],
        "masses": [{"node": "2", "ux": 0.001, "uy": 0.001, "uz": 0.001}],
        "mass_source": {"elements": false, "joint_masses": true, "lateral_only": false, "lump_at_stories": false},
        "load_patterns": [
            {"id": "F", "node_loads": [{"node": "2", "fz": 1.0}]}
        ],
        "spectrum_functions": [{
            "id": "SP",
            "damping": 0.05,
            "points": [[0.0, 1.0], [4.0, 1.0]]
        }],
        "time_functions": [{
            "id": "PULSE",
            "points": [[0.0, 0.0], [0.5, 55.0], [1.0, 0.0]]
        }],
        "ground_motions": [
            {"id": "GM1", "h1": "PULSE"}
        ],
        "history_cases": [{
            "id": "TH_UNLOAD",
            "type": "direct",
            "nonlinear": true,
            "loads": [{"pattern": "F", "function": "PULSE", "scale": 1.0}],
            "steps": {"count": 20, "dt": 0.05},
            "damping": {"rayleigh": {"mass": 1.0, "stiffness": 0.0}}
        }],
        "load_combinations": [{
            "id": "S1",
            "type": "mean",
            "of": "peaks",
            "items": [{"case": "TH_UNLOAD", "scale": 1.0}]
        }],
        "record_sets": [{
            "id": "RS1",
            "motions": ["GM1"],
            "target": {"function": "SP", "scale": 1.0},
            "periods": [0.1, 1.0],
            "mean": "S1"
        }],
        "limit_states": [{"id": "IO"}, {"id": "LS"}, {"id": "CP"}],
        "acceptance": {
            "checks": [
                {"id": "C_LS", "quantity": "components", "limit_state": "LS", "over": "S1", "statistic": "max"}
            ]
        }
    });

    let model = Model::from_json(&v.to_string()).unwrap();
    let results = osab_engine::run(&model).unwrap();
    let acc = osab_engine::acceptance(&model, &results).unwrap();

    // Base moment at peak = 55 kN * 2 m = 110 kN*m -> plastic rotation ~ 0.025 rad,
    // which is between LS (0.015) and CP (0.040). After t = 0.5 s (step 10), force unloads to 0 at step 20.
    let comp = &acc.bands[0].components[0];
    assert_eq!(comp.kind, ComponentKind::Hinge);
    assert_eq!(comp.element.0, "B1");
    assert_eq!(comp.hinge, Some(0));
    assert_eq!(comp.direction, "R3");
    assert_eq!(
        comp.records[0].band.as_ref().map(|b| b.0.as_str()),
        Some("LS")
    );
    assert!(
        comp.records[0].demand >= 0.015 && comp.records[0].demand < 0.040,
        "expected peak plastic rotation in [0.015, 0.040), got {}",
        comp.records[0].demand
    );
    // Peak happened around mid-pulse (~step 10), before the unloaded end (step 20).
    let peak_step = comp.records[0].governing_step.expect("governing step");
    assert!(
        peak_step < 20,
        "peak step {peak_step} must precede unloaded end step 20"
    );
    assert_eq!(comp.set[0].band.as_ref().map(|b| b.0.as_str()), Some("LS"));
    assert_eq!(comp.set[0].governing_step, Some(peak_step));
}

#[test]
fn fiber_wall_bands_per_panel_material_and_sign() {
    let v = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [
            {
                "id": "C",
                "E": 30000000.0,
                "nu": 0.2,
                "nonlinear": {
                    "hysteresis": "concrete",
                    "points": [
                        [-0.010, -15000.0],
                        [-0.004, -30000.0],
                        [-0.002, -30000.0],
                        [0.0, 0.0],
                        [0.0001, 3000.0],
                        [0.002, 300.0]
                    ],
                    "limits": {
                        "IO": {"compression": -0.0005},
                        "LS": {"compression": -0.0020},
                        "CP": {"compression": -0.0500}
                    }
                }
            },
            {
                "id": "S",
                "E": 200000000.0,
                "nu": 0.3,
                "nonlinear": {
                    "hysteresis": "kinematic",
                    "points": [
                        [-0.050, -450000.0],
                        [-0.002, -400000.0],
                        [0.0, 0.0],
                        [0.002, 400000.0],
                        [0.050, 450000.0]
                    ],
                    "limits": {
                        "IO": {"tension": 0.001, "compression": -0.0005},
                        "LS": {"tension": 0.005, "compression": -0.003},
                        "CP": {"tension": 0.050, "compression": -0.050}
                    }
                }
            }
        ],
        "sections": [],
        "area_sections": [{
            "id": "WSEC",
            "type": "shell-thin",
            "material": "C",
            "thickness": 0.25,
            "wall_reinforcement": {
                "vertical": 0.01,
                "concrete": "C",
                "steel": "S"
            }
        }],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 2.0, "y": 0.0, "z": 0.0},
            {"id": "3", "x": 2.0, "y": 0.0, "z": 3.0},
            {"id": "4", "x": 0.0, "y": 0.0, "z": 3.0}
        ],
        "areas": [
            {"id": "W1", "section": "WSEC", "nodes": ["1", "2", "3", "4"]}
        ],
        "supports": [
            {"node": "1", "fix": "fixed"},
            {"node": "2", "fix": "fixed"},
            {"node": "3", "fix": ["uy", "rx", "rz"]},
            {"node": "4", "fix": ["uy", "rx", "rz"]}
        ],
        "load_patterns": [
            {"id": "G", "node_loads": [{"node": "3", "fz": -500.0}, {"node": "4", "fz": -500.0}]},
            {"id": "H", "node_loads": [{"node": "3", "fx": 100.0}, {"node": "4", "fx": 100.0}]}
        ],
        "spectrum_functions": [{
            "id": "SP",
            "damping": 0.05,
            "points": [[0.0, 1.0], [4.0, 1.0]]
        }],
        "time_functions": [
            {"id": "F1", "points": [[0.0, 0.0], [1.0, 0.0]]}
        ],
        "ground_motions": [
            {"id": "GM1", "h1": "F1"}
        ],
        "load_cases": [
            {
                "id": "GRAV",
                "type": "static",
                "loads": [{"pattern": "G", "scale": 1.0}],
                "nonlinear": {}
            },
            {
                "id": "PUSH",
                "type": "static",
                "loads": [{"pattern": "H", "scale": 1.0}],
                "nonlinear": {
                    "continue_from": "GRAV",
                    "control": {"type": "displacement", "joint": "3", "dof": "UX", "target": 0.015},
                    "save": {"min_steps": 10, "max_steps": 20}
                }
            }
        ],
        "load_combinations": [{
            "id": "WSET",
            "type": "mean",
            "of": "peaks",
            "items": [{"case": "PUSH", "scale": 1.0}]
        }],
        "record_sets": [{
            "id": "WRS",
            "motions": ["GM1"],
            "target": {"function": "SP", "scale": 1.0},
            "periods": [0.1, 1.0],
            "mean": "WSET"
        }],
        "limit_states": [{"id": "IO"}, {"id": "LS"}, {"id": "CP"}],
        "acceptance": {
            "checks": [
                {"id": "W_LS", "quantity": "components", "limit_state": "LS", "over": "WSET", "statistic": "max"}
            ]
        }
    });

    let model = Model::from_json(&v.to_string()).unwrap();
    let results = osab_engine::run(&model).unwrap();
    let acc = osab_engine::acceptance(&model, &results).unwrap();

    let push_max = results
        .cases
        .iter()
        .find(|c| c.id.0 == "PUSH" && c.step == Some(Step::Max))
        .unwrap();
    let push_min = results
        .cases
        .iter()
        .find(|c| c.id.0 == "PUSH" && c.step == Some(Step::Min))
        .unwrap();
    let fw_max = push_max
        .fiber_walls
        .iter()
        .find(|w| w.element.0 == "W1")
        .unwrap();
    let fw_min = push_min
        .fiber_walls
        .iter()
        .find(|w| w.element.0 == "W1")
        .unwrap();

    assert_eq!(acc.bands.len(), 1);
    let comps = &acc.bands[0].components;
    // Concrete has compression-only limits (1 row: "-") and steel has both ("+" and "-") -> 3 rows.
    assert_eq!(comps.len(), 3);
    assert!(!comps
        .iter()
        .any(|c| c.direction == "concrete" && c.sign.as_deref() == Some("+")));

    let find = |dir: &str, sign: &str| {
        comps
            .iter()
            .find(|c| {
                c.kind == ComponentKind::WallFiber
                    && c.direction == dir
                    && c.sign.as_deref() == Some(sign)
            })
            .unwrap()
    };

    let c_neg = find("concrete", "-");
    assert_eq!(c_neg.material.as_ref().map(|m| m.0.as_str()), Some("C"));
    close(
        c_neg.records[0].demand,
        -fw_min.concrete_compression,
        1e-12,
        "concrete comp",
    );
    assert!(c_neg.records[0].fiber.is_some());
    assert!(c_neg.records[0].position.is_some());
    let expect_band = |d: f64, io: f64, ls: f64, cp: f64| -> Option<&'static str> {
        if d >= cp {
            Some("CP")
        } else if d >= ls {
            Some("LS")
        } else if d >= io {
            Some("IO")
        } else {
            None
        }
    };
    assert_eq!(
        c_neg.records[0].band.as_ref().map(|b| b.0.as_str()),
        expect_band(-fw_min.concrete_compression, 0.0005, 0.0020, 0.0500)
    );
    assert_eq!(c_neg.set[0].band, c_neg.records[0].band);

    let s_pos = find("steel", "+");
    assert_eq!(s_pos.material.as_ref().map(|m| m.0.as_str()), Some("S"));
    close(
        s_pos.records[0].demand,
        fw_max.steel_tension,
        1e-12,
        "steel ten",
    );
    assert_eq!(
        s_pos.records[0].band.as_ref().map(|b| b.0.as_str()),
        expect_band(fw_max.steel_tension, 0.001, 0.005, 0.050)
    );

    let s_neg = find("steel", "-");
    close(
        s_neg.records[0].demand,
        -fw_min.steel_compression,
        1e-12,
        "steel comp",
    );
    assert_eq!(
        s_neg.records[0].band.as_ref().map(|b| b.0.as_str()),
        expect_band(-fw_min.steel_compression, 0.0005, 0.003, 0.050)
    );
}
