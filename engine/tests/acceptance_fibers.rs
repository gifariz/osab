//! Acceptance checks for fiber wall strain ratios:
//! per-case pushover ratios, omitted-sign limits, record-set mean/max checks,
//! area-level reinforcement overrides, stored results folder parity, refusals,
//! and zero analysis impact.

use std::path::Path;

use osab_design::acceptance::{CheckStatus, ComponentKind};
use osab_engine::store::{self, RunWriter, Stored};
use osab_solver::model::Model;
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

fn fiber_wall_base() -> Value {
    // Simple trilinear concrete and bilinear steel curves in kN / m.
    json!({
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
                    ]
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
                    ]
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
        ]
    })
}

#[test]
fn per_case_fiber_wall_pushover_hand_verified() {
    let mut v = fiber_wall_base();
    v["limit_states"] = json!([{"id": "IO"}, {"id": "LS"}]);
    // Concrete: compression-only on IO, both signs on LS.
    v["materials"][0]["nonlinear"]["limits"] = json!({
        "IO": {"compression": -0.001},
        "LS": {"compression": -0.003, "tension": 0.002}
    });
    // Steel: tension-only on IO, both signs on LS.
    v["materials"][1]["nonlinear"]["limits"] = json!({
        "IO": {"tension": 0.005},
        "LS": {"compression": -0.010, "tension": 0.020}
    });

    let model = Model::from_json(&v.to_string()).unwrap();
    let results = osab_engine::run(&model).unwrap();
    let acc = osab_engine::acceptance(&model, &results).unwrap();

    // Check PUSH envelope fiber wall strains directly from solver results.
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
    let steps_max = fw_max.steps.expect("max envelope steps");
    let steps_min = fw_min.steps.expect("min envelope steps");

    assert!(fw_min.concrete_compression < 0.0);
    assert!(fw_max.concrete_tension > 0.0);
    assert!(fw_min.steel_compression < 0.0);
    assert!(fw_max.steel_tension > 0.0);

    let push_acc = acc.cases.iter().find(|c| c.case.0 == "PUSH").unwrap();
    assert_eq!(push_acc.status, CheckStatus::Ok);
    // 3 concrete rows (IO/-, LS/+, LS/-) + 3 steel rows (IO/+, LS/+, LS/-) = 6 rows.
    assert_eq!(push_acc.components.len(), 6);

    let find_row = |dir: &str, sign: &str, ls: &str| {
        push_acc
            .components
            .iter()
            .find(|r| {
                r.kind == ComponentKind::WallFiber
                    && r.element.0 == "W1"
                    && r.direction == dir
                    && r.sign == sign
                    && r.limit_state.0 == ls
            })
            .unwrap_or_else(|| panic!("missing row {dir} {sign} {ls}"))
    };

    // Omitted signs must not be emitted.
    assert!(!push_acc
        .components
        .iter()
        .any(|r| r.direction == "concrete" && r.sign == "+" && r.limit_state.0 == "IO"));
    assert!(!push_acc
        .components
        .iter()
        .any(|r| r.direction == "steel" && r.sign == "-" && r.limit_state.0 == "IO"));

    let expected = [
        (
            "concrete",
            "-",
            "IO",
            -fw_min.concrete_compression,
            0.001,
            Some(steps_min[2]),
        ),
        (
            "concrete",
            "+",
            "LS",
            fw_max.concrete_tension,
            0.002,
            Some(steps_max[3]),
        ),
        (
            "concrete",
            "-",
            "LS",
            -fw_min.concrete_compression,
            0.003,
            Some(steps_min[2]),
        ),
        (
            "steel",
            "+",
            "IO",
            fw_max.steel_tension,
            0.005,
            Some(steps_max[5]),
        ),
        (
            "steel",
            "+",
            "LS",
            fw_max.steel_tension,
            0.020,
            Some(steps_max[5]),
        ),
        (
            "steel",
            "-",
            "LS",
            -fw_min.steel_compression,
            0.010,
            Some(steps_min[4]),
        ),
    ];
    for (dir, sign, ls, demand, limit, step) in expected {
        let row = find_row(dir, sign, ls);
        assert_eq!(row.hinge, None);
        assert_eq!(row.at, None);
        close(
            row.demand,
            demand,
            1e-12,
            &format!("{dir}/{sign}/{ls} demand"),
        );
        close(row.limit, limit, 1e-15, &format!("{dir}/{sign}/{ls} limit"));
        close(
            row.usage_ratio,
            demand / limit,
            1e-12,
            &format!("{dir}/{sign}/{ls} ratio"),
        );
        assert_eq!(row.exceeds, demand / limit > 1.0);
        assert_eq!(row.governing_case.0, "PUSH");
        assert_eq!(row.governing_step, step);
    }

    // Single-step non-enveloped case (GRAV) must also evaluate cleanly from fiber_walls_max.
    let grav_acc = acc.cases.iter().find(|c| c.case.0 == "GRAV").unwrap();
    assert_eq!(grav_acc.status, CheckStatus::Ok);
    let grav_fw = results
        .cases
        .iter()
        .find(|c| c.id.0 == "GRAV" && c.step.is_none())
        .unwrap()
        .fiber_walls
        .iter()
        .find(|w| w.element.0 == "W1")
        .unwrap();
    let grav_cc = grav_acc
        .components
        .iter()
        .find(|r| r.direction == "concrete" && r.sign == "-" && r.limit_state.0 == "IO")
        .unwrap();
    close(
        grav_cc.demand,
        (-grav_fw.concrete_compression).max(0.0),
        1e-12,
        "GRAV concrete compression demand",
    );
    close(
        grav_cc.usage_ratio,
        (-grav_fw.concrete_compression).max(0.0) / 0.001,
        1e-12,
        "GRAV concrete compression ratio",
    );

    // Stored results folder must produce identical acceptance results and cache acceptance.json.
    let dir = std::env::temp_dir().join(format!(
        "osab_test_w4b_pushover_{}.results",
        std::process::id()
    ));
    let mut stored = run_to_folder(&model, &dir);
    let from_store = store::acceptance(&mut stored).unwrap();
    assert_eq!(from_store, acc);
    assert!(dir.join("acceptance.json").is_file());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn record_set_fiber_wall_mean_max_and_area_override() {
    let mut v = fiber_wall_base();
    // Add a second steel material S2 with tighter tension limit, used via area override on W2.
    v["materials"].as_array_mut().unwrap().push(json!({
        "id": "S2",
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
                "LS": {"tension": 0.005}
            }
        }
    }));
    v["materials"][0]["nonlinear"]["limits"] = json!({
        "LS": {"compression": -0.002}
    });
    v["materials"][1]["nonlinear"]["limits"] = json!({
        "LS": {"tension": 0.010}
    });

    // Add a second identical wall W2 with area-level override steel = S2.
    v["nodes"].as_array_mut().unwrap().extend([
        json!({"id": "5", "x": 5.0, "y": 0.0, "z": 0.0}),
        json!({"id": "6", "x": 7.0, "y": 0.0, "z": 0.0}),
        json!({"id": "7", "x": 7.0, "y": 0.0, "z": 3.0}),
        json!({"id": "8", "x": 5.0, "y": 0.0, "z": 3.0}),
    ]);
    v["areas"].as_array_mut().unwrap().push(json!({
        "id": "W2",
        "section": "WSEC",
        "nodes": ["5", "6", "7", "8"],
        "wall_reinforcement": {"steel": "S2"}
    }));
    v["supports"].as_array_mut().unwrap().extend([
        json!({"node": "5", "fix": "fixed"}),
        json!({"node": "6", "fix": "fixed"}),
        json!({"node": "7", "fix": ["uy", "rx", "rz"]}),
        json!({"node": "8", "fix": ["uy", "rx", "rz"]}),
    ]);

    // Replace static cases with two short direct-integration nonlinear histories.
    v["load_cases"] = json!([]);
    v["masses"] = json!([
        {"node": "3", "ux": 20.0},
        {"node": "4", "ux": 20.0},
        {"node": "7", "ux": 20.0},
        {"node": "8", "ux": 20.0}
    ]);
    v["mass_source"] = json!({
        "elements": false,
        "joint_masses": true,
        "lateral_only": true,
        "lump_at_stories": false
    });
    v["spectrum_functions"] = json!([
        {"id": "SP", "damping": 0.05, "points": [[0.0, 1.0], [2.0, 1.0]]}
    ]);
    v["time_functions"] = json!([
        {"id": "TF1", "points": [[0.0, 0.0], [0.05, 8.0], [0.10, -8.0], [0.20, 0.0]]},
        {"id": "TF2", "points": [[0.0, 0.0], [0.05, 16.0], [0.10, -16.0], [0.20, 0.0]]}
    ]);
    v["ground_motions"] = json!([
        {"id": "GM1", "h1": "TF1", "unit": 1.0, "scale": 1.0},
        {"id": "GM2", "h1": "TF2", "unit": 1.0, "scale": 1.0}
    ]);
    v["history_cases"] = json!([
        {
            "id": "H1",
            "type": "direct",
            "nonlinear": true,
            "loads": [{"motion": "GM1"}],
            "steps": {"count": 20, "dt": 0.01}
        },
        {
            "id": "H2",
            "type": "direct",
            "nonlinear": true,
            "loads": [{"motion": "GM2"}],
            "steps": {"count": 20, "dt": 0.01}
        }
    ]);
    v["load_combinations"] = json!([{
        "id": "MEAN_2",
        "type": "mean",
        "of": "peaks",
        "items": [{"case": "H1", "scale": 1.0}, {"case": "H2", "scale": 1.0}]
    }]);
    v["record_sets"] = json!([{
        "id": "RS",
        "motions": ["GM1", "GM2"],
        "target": {"function": "SP", "scale": 1.0},
        "periods": [0.1, 1.0],
        "mean": "MEAN_2"
    }]);
    v["limit_states"] = json!([{"id": "LS"}]);
    v["acceptance"] = json!({
        "checks": [
            {
                "id": "wall-ls-mean",
                "quantity": "components",
                "limit_state": "LS",
                "over": "MEAN_2",
                "statistic": "mean"
            },
            {
                "id": "wall-ls-max",
                "quantity": "components",
                "limit_state": "LS",
                "over": "MEAN_2",
                "statistic": "max"
            }
        ]
    });

    let model = Model::from_json(&v.to_string()).unwrap();
    let results = osab_engine::run(&model).unwrap();
    let acc = osab_engine::acceptance(&model, &results).unwrap();

    let h1_max = results
        .cases
        .iter()
        .find(|c| c.id.0 == "H1" && c.step == Some(Step::Max))
        .unwrap();
    let h1_min = results
        .cases
        .iter()
        .find(|c| c.id.0 == "H1" && c.step == Some(Step::Min))
        .unwrap();
    let h2_max = results
        .cases
        .iter()
        .find(|c| c.id.0 == "H2" && c.step == Some(Step::Max))
        .unwrap();
    let h2_min = results
        .cases
        .iter()
        .find(|c| c.id.0 == "H2" && c.step == Some(Step::Min))
        .unwrap();

    let w1_cc_1 = -h1_min
        .fiber_walls
        .iter()
        .find(|w| w.element.0 == "W1")
        .unwrap()
        .concrete_compression;
    let w1_cc_2 = -h2_min
        .fiber_walls
        .iter()
        .find(|w| w.element.0 == "W1")
        .unwrap()
        .concrete_compression;
    let w1_st_1 = h1_max
        .fiber_walls
        .iter()
        .find(|w| w.element.0 == "W1")
        .unwrap()
        .steel_tension;
    let w1_st_2 = h2_max
        .fiber_walls
        .iter()
        .find(|w| w.element.0 == "W1")
        .unwrap()
        .steel_tension;
    assert!(w1_cc_2 > w1_cc_1 && w1_st_2 > w1_st_1);

    let mean_chk = acc
        .checks
        .iter()
        .find(|c| c.id.0 == "wall-ls-mean")
        .unwrap();
    assert_eq!(mean_chk.status, CheckStatus::Ok);
    assert_eq!(mean_chk.components.len(), 4); // W1 concrete/-, W1 steel/+, W2 concrete/-, W2 steel/+

    let w1_c_mean = mean_chk
        .components
        .iter()
        .find(|r| r.element.0 == "W1" && r.direction == "concrete" && r.sign == "-")
        .unwrap();
    close(
        w1_c_mean.demand,
        0.5 * (w1_cc_1 + w1_cc_2),
        1e-12,
        "W1 concrete mean demand",
    );
    close(
        w1_c_mean.usage_ratio,
        0.5 * (w1_cc_1 + w1_cc_2) / 0.002,
        1e-12,
        "W1 concrete mean ratio",
    );
    assert_eq!(w1_c_mean.governing_case.0, "H2");
    assert!(w1_c_mean.governing_time.is_some());

    // Verify area-level override on W2 uses S2's 0.005 tension limit (2x W1's steel usage ratio).
    let w1_s_mean = mean_chk
        .components
        .iter()
        .find(|r| r.element.0 == "W1" && r.direction == "steel" && r.sign == "+")
        .unwrap();
    let w2_s_mean = mean_chk
        .components
        .iter()
        .find(|r| r.element.0 == "W2" && r.direction == "steel" && r.sign == "+")
        .unwrap();
    close(w1_s_mean.limit, 0.010, 1e-15, "W1 steel limit");
    close(w2_s_mean.limit, 0.005, 1e-15, "W2 steel override limit");
    close(
        w2_s_mean.usage_ratio,
        2.0 * w1_s_mean.usage_ratio,
        1e-12,
        "W2 steel ratio is 2x W1",
    );

    let max_chk = acc.checks.iter().find(|c| c.id.0 == "wall-ls-max").unwrap();
    assert_eq!(max_chk.status, CheckStatus::Ok);
    let w1_s_max = max_chk
        .components
        .iter()
        .find(|r| r.element.0 == "W1" && r.direction == "steel" && r.sign == "+")
        .unwrap();
    close(w1_s_max.demand, w1_st_2, 1e-12, "W1 steel max demand");
    close(
        w1_s_max.usage_ratio,
        w1_st_2 / 0.010,
        1e-12,
        "W1 steel max ratio",
    );
    assert_eq!(w1_s_max.governing_case.0, "H2");

    // Stored folder parity.
    let dir = std::env::temp_dir().join(format!(
        "osab_test_w4b_record_set_{}.results",
        std::process::id()
    ));
    let mut stored = run_to_folder(&model, &dir);
    let from_store = store::acceptance(&mut stored).unwrap();
    assert_eq!(from_store, acc);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn material_limit_refusal_and_zero_analysis_impact() {
    // 1. Unknown limit state in material limits is refused when limit_states is declared.
    let mut bad = fiber_wall_base();
    bad["limit_states"] = json!([{"id": "IO"}, {"id": "LS"}]);
    bad["materials"][0]["nonlinear"]["limits"] = json!({
        "CP": {"compression": -0.005}
    });
    let err = Model::from_json(&bad.to_string()).unwrap_err().to_string();
    assert!(
        err.contains("material C") && err.contains("CP") && err.contains("unknown limit state"),
        "unexpected error: {err}"
    );

    // 2. Without limit_states, material limits are refused by name (just like links and hinges).
    let mut no_ls = fiber_wall_base();
    no_ls["materials"][0]["nonlinear"]["limits"] = json!({
        "IO": {"compression": -0.002}
    });
    let err_no_ls = Model::from_json(&no_ls.to_string())
        .unwrap_err()
        .to_string();
    assert!(
        err_no_ls.contains("material C")
            && err_no_ls.contains("IO")
            && err_no_ls.contains("unknown limit state"),
        "unexpected error without limit_states: {err_no_ls}"
    );

    // 3. Adding limit_states and material limits changes neither model_hash nor analysis_input.
    let base = fiber_wall_base();
    let m_base = Model::from_json(&base.to_string()).unwrap();

    let mut with_lim = fiber_wall_base();
    with_lim["limit_states"] = json!([{"id": "IO"}, {"id": "LS"}]);
    with_lim["materials"][0]["nonlinear"]["limits"] = json!({
        "IO": {"compression": -0.001},
        "LS": {"compression": -0.003}
    });
    let m_with_lim = Model::from_json(&with_lim.to_string()).unwrap();

    assert_eq!(
        store::model_hash(&m_base),
        store::model_hash(&m_with_lim),
        "model_hash must ignore material limits and limit_states"
    );
    assert_eq!(
        store::fingerprints(&m_base),
        store::fingerprints(&m_with_lim),
        "fingerprints must ignore material limits and limit_states"
    );
}

#[test]
fn hand_verified_uniform_vertical_strain_and_governing_fiber() {
    // 1. Uniform vertical compression on a 2 m x 3 m x 0.25 m wall (h = 3.0 m):
    //    Equal downward loads at top corners 3 and 4 produce uniform vertical displacement Delta,
    //    so every fiber experiences exact kinematic strain eps = Delta / h.
    let mut v = fiber_wall_base();
    v["limit_states"] = json!([{"id": "IO"}, {"id": "LS"}]);
    let lim_c_io = 0.002;
    let lim_c_ls = 0.004;
    let lim_s_io = 0.001;
    v["materials"][0]["nonlinear"]["limits"] = json!({
        "IO": {"compression": -lim_c_io},
        "LS": {"compression": -lim_c_ls}
    });
    v["materials"][1]["nonlinear"]["limits"] = json!({
        "IO": {"compression": -lim_s_io, "tension": 0.005}
    });
    // Replace lateral pushover with uniform vertical compression (1000 kN total, well inside linear range).
    v["load_patterns"] = json!([{
        "id": "AXIAL",
        "node_loads": [
            {"node": "3", "fz": -500.0},
            {"node": "4", "fz": -500.0}
        ]
    }]);
    v["load_cases"] = json!([{
        "id": "COMP",
        "type": "static",
        "loads": [{"pattern": "AXIAL", "scale": 1.0}],
        "nonlinear": {}
    }]);

    let model = Model::from_json(&v.to_string()).unwrap();
    let results = osab_engine::run(&model).unwrap();
    let comp_case = results
        .cases
        .iter()
        .find(|c| c.id.0 == "COMP" && (c.step.is_none() || c.step == Some(Step::Min)))
        .expect("COMP case results");
    let uz3 = comp_case
        .displacements
        .iter()
        .find(|d| d.node.0 == "3")
        .unwrap()
        .values
        .uz;
    let uz4 = comp_case
        .displacements
        .iter()
        .find(|d| d.node.0 == "4")
        .unwrap()
        .values
        .uz;
    close(uz3, uz4, 1e-12, "symmetric top vertical displacement");
    assert!(uz3 < 0.0, "expected downward displacement, got {uz3}");
    let h = 3.0;
    let expected_strain = (-uz3) / h;

    let acc = osab_engine::acceptance(&model, &results).unwrap();
    let case_acc = acc
        .cases
        .iter()
        .find(|c| c.case.0 == "COMP")
        .expect("COMP acceptance");

    let row_c_io = case_acc
        .components
        .iter()
        .find(|r| {
            r.kind == ComponentKind::WallFiber
                && r.element.0 == "W1"
                && r.direction == "concrete"
                && r.sign == "-"
                && r.limit_state.0 == "IO"
        })
        .expect("concrete IO row");
    close(
        row_c_io.demand,
        expected_strain,
        1e-12,
        "concrete demand == |Delta|/h",
    );
    close(
        row_c_io.usage_ratio,
        expected_strain / lim_c_io,
        1e-9,
        "concrete IO usage_ratio == strain/limit",
    );
    assert_eq!(row_c_io.material.as_ref().map(|m| m.0.as_str()), Some("C"));
    assert!(row_c_io.fiber.is_some(), "concrete fiber index present");
    assert!(row_c_io.position.is_some(), "concrete position present");

    let row_s_io = case_acc
        .components
        .iter()
        .find(|r| {
            r.kind == ComponentKind::WallFiber
                && r.element.0 == "W1"
                && r.direction == "steel"
                && r.sign == "-"
                && r.limit_state.0 == "IO"
        })
        .expect("steel IO row");
    close(
        row_s_io.demand,
        expected_strain,
        1e-12,
        "steel demand == |Delta|/h",
    );
    close(
        row_s_io.usage_ratio,
        expected_strain / lim_s_io,
        1e-9,
        "steel IO usage_ratio == strain/limit",
    );
    assert_eq!(row_s_io.material.as_ref().map(|m| m.0.as_str()), Some("S"));
    assert!(row_s_io.fiber.is_some(), "steel fiber index present");
    assert!(row_s_io.position.is_some(), "steel position present");

    // 2. Under lateral bending (+X push), compression governs on the +x outer strip and tension
    //    governs on the -x outer strip (opposite signs of `position`).
    let mut lat = fiber_wall_base();
    lat["limit_states"] = json!([{"id": "IO"}]);
    lat["materials"][0]["nonlinear"]["limits"] = json!({
        "IO": {"compression": -0.002}
    });
    lat["materials"][1]["nonlinear"]["limits"] = json!({
        "IO": {"tension": 0.005}
    });
    let lat_model = Model::from_json(&lat.to_string()).unwrap();
    let lat_res = osab_engine::run(&lat_model).unwrap();
    let lat_acc = osab_engine::acceptance(&lat_model, &lat_res).unwrap();
    let push = lat_acc.cases.iter().find(|c| c.case.0 == "PUSH").unwrap();
    let c_cmp = push
        .components
        .iter()
        .find(|r| r.direction == "concrete" && r.sign == "-")
        .unwrap();
    let s_ten = push
        .components
        .iter()
        .find(|r| r.direction == "steel" && r.sign == "+")
        .unwrap();
    assert_eq!(c_cmp.material.as_ref().map(|m| m.0.as_str()), Some("C"));
    assert_eq!(s_ten.material.as_ref().map(|m| m.0.as_str()), Some("S"));
    let x_cmp = c_cmp.position.expect("concrete compression position");
    let x_ten = s_ten.position.expect("steel tension position");
    assert!(
        x_cmp * x_ten < 0.0,
        "bending extremes must sit on opposite sides of wall centre: x_cmp={x_cmp}, x_ten={x_ten}"
    );
}

#[test]
fn direct_history_pulse_peak_between_output_samples() {
    // A short triangular vertical pulse peaks at t = 0.01 s and returns to 0 by t = 0.02 s, while
    // output samples are recorded only at t = 0.00, 0.02, 0.04 s (steps.dt = 0.02) with substeps.max = 0.001.
    // The fiber law's kept memory captures the inter-sample peak so acceptance never misses it.
    let mut v = fiber_wall_base();
    v["limit_states"] = json!([{"id": "IO"}]);
    v["materials"][0]["nonlinear"]["limits"] = json!({
        "IO": {"compression": -0.002}
    });
    v["materials"][1]["nonlinear"]["limits"] = json!({
        "IO": {"compression": -0.002}
    });
    // Add small nodal masses at top corners so direct integration has positive mass.
    v["masses"] = json!([
        {"node": "3", "ux": 1.0, "uz": 1.0},
        {"node": "4", "ux": 1.0, "uz": 1.0}
    ]);
    v["load_patterns"] = json!([{
        "id": "PULSE",
        "node_loads": [
            {"node": "3", "fz": -2000.0},
            {"node": "4", "fz": -2000.0}
        ]
    }]);
    v["load_cases"] = json!([]);
    v["time_functions"] = json!([{
        "id": "TRI",
        "points": [
            [0.0, 0.0],
            [0.01, 1.0],
            [0.02, 0.0],
            [0.04, 0.0]
        ]
    }]);
    v["monitors"] = json!([{
        "id": "C_CMP",
        "wall": "W1",
        "measure": "fiber.concrete_compression"
    }]);
    v["history_cases"] = json!([{
        "id": "DH",
        "type": "direct",
        "nonlinear": true,
        "loads": [{"pattern": "PULSE", "function": "TRI", "scale": 1.0}],
        "steps": {"count": 2, "dt": 0.02},
        "substeps": {"max": 0.001},
        "damping": {"rayleigh": {"mass": 20.0, "stiffness": 0.0}}
    }]);

    let model = Model::from_json(&v.to_string()).unwrap();
    let results = osab_engine::run(&model).unwrap();

    // Check output-sample monitor values at t = 0, 0.02, 0.04 s.
    let step_rec = results
        .case_steps
        .iter()
        .find(|s| s.case.0 == "DH")
        .expect("DH step history");
    let max_sampled_cmp = step_rec
        .history
        .iter()
        .map(|row| (-row[0]).max(0.0))
        .fold(0.0f64, f64::max);

    let acc_mem = osab_engine::acceptance(&model, &results).unwrap();
    let dh_mem = acc_mem
        .cases
        .iter()
        .find(|c| c.case.0 == "DH")
        .expect("DH acceptance");
    let row_c = dh_mem
        .components
        .iter()
        .find(|r| r.kind == ComponentKind::WallFiber && r.direction == "concrete" && r.sign == "-")
        .expect("concrete compression row");

    assert!(
        row_c.demand > max_sampled_cmp * 1.1,
        "kept fiber extreme ({}) must capture inter-sample peak above output samples ({})",
        row_c.demand,
        max_sampled_cmp
    );
    assert!(
        row_c.governing_step.is_none() && row_c.governing_time.is_none(),
        "inter-sample peak must not claim an output step/time: step={:?} time={:?}",
        row_c.governing_step,
        row_c.governing_time
    );
    assert_eq!(row_c.material.as_ref().map(|m| m.0.as_str()), Some("C"));
    assert!(row_c.fiber.is_some() && row_c.position.is_some());

    // Stored folder round-trip must produce identical acceptance results.
    let dir = std::env::temp_dir().join(format!("osab_acc_fiber_pulse_{}", std::process::id()));
    let mut stored = run_to_folder(&model, &dir);
    let acc_disk = osab_engine::store::acceptance(&mut stored).unwrap();
    assert_eq!(acc_mem, acc_disk);
    let _ = std::fs::remove_dir_all(&dir);
}
