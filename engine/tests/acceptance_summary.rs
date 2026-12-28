//! Integration tests for A4 acceptance summary (`summary` in `acceptance.json`):
//! - Per check & limit state: count above 1, largest ratio, governing component/target, record, step.
//! - Per story drift profile: set statistic (`mean`/`max`) and every individual record's drift.
//! - Per record completion status (finished vs unfinished).
//! - Omitted when the model has no acceptance check (even when component limits exist).
//! - Stored `acceptance.json` parity and W4 analysis invariance.

use osab_design::acceptance::CheckStatus;
use osab_engine::store::{self, RunWriter, Stored};
use osab_engine::{acceptance, run};
use osab_solver::model::acceptance::{AcceptanceQuantity, AcceptanceStatistic};
use osab_solver::Model;
use serde_json::{json, Value};

fn sine_values(n: usize, dt: f64, period: f64, amp: f64) -> Vec<f64> {
    (0..=n)
        .map(|i| {
            let t = i as f64 * dt;
            let env = (std::f64::consts::PI * t / (n as f64 * dt)).sin();
            amp * env * (2.0 * std::f64::consts::PI * t / period).sin()
        })
        .collect()
}

fn summary_test_model(include_checks: bool, include_unfinished: bool) -> Value {
    let dt = 0.01;
    let steps = 80;
    let r1 = sine_values(steps, dt, 0.4, 3.0);
    let r2 = sine_values(steps, dt, 0.35, 5.0);
    let r_cut: Vec<f64> = (0..=400).map(|i| (i as f64 * 0.05).sin() * 25.0).collect();

    let mut checks = vec![
        json!({
            "id": "drift-mean",
            "quantity": "story_drift",
            "limit": 0.002,
            "over": "SET_OK",
            "statistic": "mean"
        }),
        json!({
            "id": "drift-max",
            "quantity": "story_drift",
            "limit": 0.002,
            "over": "SET_OK",
            "statistic": "max"
        }),
        json!({
            "id": "drift-res",
            "quantity": "story_drift",
            "at": "end",
            "limit": 0.001,
            "over": "SET_OK",
            "statistic": "mean"
        }),
        json!({
            "id": "comp-IO",
            "quantity": "components",
            "limit_state": "IO",
            "over": "SET_OK",
            "statistic": "mean"
        }),
        json!({
            "id": "comp-CP",
            "quantity": "components",
            "limit_state": "CP",
            "over": "SET_OK",
            "statistic": "max"
        }),
        json!({
            "id": "link-force",
            "quantity": "force",
            "force": "P",
            "gamma": 1.2,
            "phi": 0.85,
            "factor_on": "earthquake",
            "over": "SET_OK",
            "statistic": "mean",
            "targets": [{"link": "L1", "direction": "U1", "capacity": 50.0}]
        }),
    ];

    if include_unfinished {
        checks.push(json!({
            "id": "drift-cut",
            "quantity": "story_drift",
            "limit": 0.002,
            "over": "SET_CUT",
            "statistic": "mean"
        }));
    }

    let mut history_cases = vec![
        json!({
            "id": "R1",
            "type": "direct",
            "nonlinear": true,
            "continue_from": "GRAV",
            "steps": {"count": steps, "dt": dt},
            "substeps": {"max": dt, "min": dt},
            "loads": [{"motion": "GM1", "angle": 0.0}]
        }),
        json!({
            "id": "R2",
            "type": "direct",
            "nonlinear": true,
            "continue_from": "GRAV",
            "steps": {"count": steps, "dt": dt},
            "substeps": {"max": dt, "min": dt},
            "loads": [{"motion": "GM2", "angle": 0.0}]
        }),
    ];

    let mut combos = vec![json!({
        "id": "SET_OK",
        "type": "mean",
        "of": "peaks",
        "items": [
            {"case": "R1", "scale": 1.0},
            {"case": "R2", "scale": 1.0}
        ]
    })];
    let mut record_sets = vec![json!({
        "id": "RS_OK",
        "motions": ["GM1", "GM2"],
        "target": {"function": "SPEC", "scale": 1.0},
        "periods": [0.2, 2.0],
        "mean": "SET_OK"
    })];

    if include_unfinished {
        history_cases.push(json!({
            "id": "R_CUT",
            "type": "direct",
            "nonlinear": true,
            "continue_from": "GRAV",
            "steps": {"count": 400, "dt": dt},
            "substeps": {"max": dt, "min": dt},
            "loads": [{"motion": "GM_CUT", "angle": 0.0}]
        }));
        combos.push(json!({
            "id": "SET_CUT",
            "type": "mean",
            "of": "peaks",
            "items": [
                {"case": "R1", "scale": 1.0},
                {"case": "R_CUT", "scale": 1.0}
            ]
        }));
        record_sets.push(json!({
            "id": "RS_CUT",
            "motions": ["GM1", "GM_CUT"],
            "target": {"function": "SPEC", "scale": 1.0},
            "periods": [0.2, 2.0],
            "mean": "SET_CUT"
        }));
    }

    let mut m = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "stories": [
            {"id": "Base", "z": 0.0},
            {"id": "Story1", "z": 3.0}
        ],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 0.0, "y": 0.0, "z": 3.0},
            {"id": "3", "x": 1.0, "y": 0.0, "z": 3.0}
        ],
        "supports": [
            {"node": "1", "fix": "fixed"},
            {"node": "3", "fix": "fixed"},
            {"node": "2", "fix": ["uy", "rx", "ry", "rz"]}
        ],
        "masses": [
            {"node": "2", "ux": 20.0}
        ],
        "mass_source": {
            "elements": false,
            "joint_masses": true,
            "lateral_only": true,
            "lump_at_stories": false
        },
        "materials": [
            {"id": "MAT", "E": 30e6, "nu": 0.2, "weight": 0.0}
        ],
        "sections": [
            {"id": "COL", "material": "MAT", "A": 0.25, "I33": 0.005, "I22": 0.005, "J": 0.008}
        ],
        "frames": [
            {"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "MAT", "section": "COL"}
        ],
        "link_properties": [{
            "id": "LP",
            "stiffness": {"U1": 5000.0},
            "nonlinear": {
                "U1": {
                    "law": "plastic",
                    "hysteresis": "kinematic",
                    "points": [[-0.02, -40.0], [-0.005, -25.0], [0.0, 0.0], [0.005, 25.0], [0.02, 40.0]],
                    "limits": {"IO": 0.002, "CP": 0.015}
                }
            }
        }],
        "links": [
            {"id": "L1", "type": "linear", "nodes": ["2", "3"], "property": "LP"}
        ],
        "load_patterns": [
            {"id": "DL", "type": "dead", "node_loads": [{"node": "2", "fx": 5.0, "fz": -100.0}]}
        ],
        "load_cases": [
            {"id": "GRAV", "loads": [{"pattern": "DL", "scale": 1.0}], "nonlinear": {}}
        ],
        "time_functions": [
            {"id": "F1", "dt": dt, "values": r1},
            {"id": "F2", "dt": dt, "values": r2},
            {"id": "FCUT", "dt": dt, "values": r_cut}
        ],
        "ground_motions": [
            {"id": "GM1", "h1": "F1"},
            {"id": "GM2", "h1": "F2"},
            {"id": "GM_CUT", "h1": "FCUT"}
        ],
        "spectrum_functions": [
            {"id": "SPEC", "points": [[0.0, 1.0], [5.0, 1.0]]}
        ],
        "history_cases": history_cases,
        "load_combinations": combos,
        "record_sets": record_sets,
        "limit_states": [{"id": "IO"}, {"id": "CP"}]
    });

    if include_checks {
        m["acceptance"] = json!({"checks": checks});
    }
    m
}

#[test]
fn summary_matches_checks_drift_profiles_records_and_stored_folder() {
    let model: Model =
        serde_json::from_value(summary_test_model(true, false)).expect("parse model");
    model.validate().expect("validate");

    let results = run(&model).expect("run");
    let acc = acceptance(&model, &results).expect("acceptance");
    let summary = acc.summary.as_ref().expect("summary present");

    // 1. Check summaries match acceptance.checks 1-for-1 in order.
    assert_eq!(summary.checks.len(), acc.checks.len());
    for (cs, chk) in summary.checks.iter().zip(acc.checks.iter()) {
        assert_eq!(cs.id, chk.id);
        assert_eq!(cs.quantity, chk.quantity);
        assert_eq!(cs.over, chk.over);
        assert_eq!(cs.statistic, chk.statistic);
        assert_eq!(cs.limit_state, chk.limit_state);
        assert_eq!(cs.force, chk.force);
        assert_eq!(cs.status, CheckStatus::Ok);
        assert_eq!(cs.above_one, chk.above_one);
        assert_eq!(cs.largest_ratio, chk.largest_ratio);

        let gov = cs.governing.as_ref().expect("governing item");
        let lr = chk.largest_ratio.expect("largest ratio");
        assert!((gov.usage_ratio - lr).abs() < 1e-12);
        assert!(!gov.target.is_empty());
        assert!(gov.governing_case.0 == "R1" || gov.governing_case.0 == "R2");
    }

    // Verify governing details for components and force checks.
    let comp_io = summary
        .checks
        .iter()
        .find(|c| c.id.0 == "comp-IO")
        .expect("comp-IO");
    assert_eq!(comp_io.quantity, AcceptanceQuantity::Components);
    let comp_gov = comp_io.governing.as_ref().expect("comp gov");
    assert_eq!(comp_gov.element.as_ref().map(|e| e.0.as_str()), Some("L1"));
    assert_eq!(comp_gov.direction.as_deref(), Some("U1"));
    assert!(comp_gov.governing_step.is_some());

    let lf = summary
        .checks
        .iter()
        .find(|c| c.id.0 == "link-force")
        .expect("link-force");
    assert_eq!(lf.quantity, AcceptanceQuantity::Force);
    let lf_gov = lf.governing.as_ref().expect("force gov");
    assert_eq!(lf_gov.element.as_ref().map(|e| e.0.as_str()), Some("L1"));
    assert_eq!(lf_gov.direction.as_deref(), Some("U1"));
    assert!(lf_gov.governing_step.is_some());

    // 2. Drift profiles: 3 drift checks (drift-mean, drift-max, drift-res).
    assert_eq!(summary.drift_profiles.len(), 3);
    let dp_mean = &summary.drift_profiles[0];
    assert_eq!(dp_mean.check.0, "drift-mean");
    assert_eq!(dp_mean.statistic, AcceptanceStatistic::Mean);
    assert!(!dp_mean.stories.is_empty());
    for sp in &dp_mean.stories {
        assert_eq!(sp.records.len(), 2);
        assert_eq!(sp.records[0].case.0, "R1");
        assert_eq!(sp.records[1].case.0, "R2");
        let expected_mean = 0.5 * (sp.records[0].demand + sp.records[1].demand);
        assert!(
            (sp.demand - expected_mean).abs() < 1e-12,
            "mean drift mismatch: {} vs {}",
            sp.demand,
            expected_mean
        );
    }

    let dp_max = &summary.drift_profiles[1];
    assert_eq!(dp_max.check.0, "drift-max");
    assert_eq!(dp_max.statistic, AcceptanceStatistic::Max);
    for sp in &dp_max.stories {
        assert_eq!(sp.records.len(), 2);
        let expected_max = sp.records[0].demand.max(sp.records[1].demand);
        assert!((sp.demand - expected_max).abs() < 1e-12);
    }

    let dp_res = &summary.drift_profiles[2];
    assert_eq!(dp_res.check.0, "drift-res");
    for sp in &dp_res.stories {
        assert_eq!(sp.records.len(), 2);
        assert_eq!(sp.records[0].step, Some(80));
        assert_eq!(sp.records[1].step, Some(80));
    }

    // 3. Unique referenced records: R1 and R2, both finished.
    assert_eq!(summary.records.len(), 2);
    assert_eq!(summary.records[0].case.0, "R1");
    assert!(summary.records[0].finished);
    assert_eq!(summary.records[0].status, CheckStatus::Ok);
    assert_eq!(summary.records[1].case.0, "R2");
    assert!(summary.records[1].finished);
    assert_eq!(summary.records[1].status, CheckStatus::Ok);

    // 4. Stored acceptance.json parity.
    let dir = std::env::temp_dir().join("osab_test_a4_summary_parity");
    let _ = std::fs::remove_dir_all(&dir);
    let mut writer = RunWriter::create(&dir, &model).expect("create store");
    let rest = osab_engine::run_each(&model, None, &mut |c| {
        writer.case(&c).map_err(osab_solver::Error::Invalid)
    })
    .expect("run_each");
    writer.finish(&model, rest).expect("finish");
    let mut stored = Stored::open(&dir).expect("open");
    let stored_acc = store::acceptance(&mut stored).expect("stored acceptance");
    assert_eq!(stored_acc.summary, acc.summary);
    let raw_json: Value = serde_json::from_str(
        &std::fs::read_to_string(dir.join("acceptance.json")).expect("read acceptance.json"),
    )
    .expect("parse acceptance.json");
    assert!(raw_json.get("summary").is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn summary_omitted_without_checks_and_zero_analysis_impact() {
    let m_no_checks: Model =
        serde_json::from_value(summary_test_model(false, false)).expect("parse no checks");
    m_no_checks.validate().expect("validate no checks");
    let r_no_checks = run(&m_no_checks).expect("run no checks");
    let acc_no_checks = acceptance(&m_no_checks, &r_no_checks).expect("acc no checks");
    assert!(acc_no_checks.summary.is_none());
    let val = serde_json::to_value(&acc_no_checks).expect("serialize");
    assert!(
        val.get("summary").is_none(),
        "summary key must be omitted when model has no acceptance checks"
    );

    // W4 invariance: checks without residual snapshot change zero analysis results.
    let mut v_with_checks = summary_test_model(true, false);
    v_with_checks["acceptance"]["checks"]
        .as_array_mut()
        .unwrap()
        .retain(|c| c.get("at").is_none());
    let m_with_checks: Model = serde_json::from_value(v_with_checks).expect("parse with checks");
    m_with_checks.validate().expect("validate with checks");
    let r_with_checks = run(&m_with_checks).expect("run with checks");
    assert_eq!(
        serde_json::to_string(&r_no_checks).unwrap(),
        serde_json::to_string(&r_with_checks).unwrap(),
        "adding acceptance checks with summary must not change analysis results"
    );
}

#[test]
fn summary_marks_unfinished_record_cleanly() {
    let mut v = summary_test_model(true, true);
    // Give R_CUT an impossibly tight tolerance and tiny max steps? Or construct CaseData directly
    // by running the model and truncating R_CUT's steps in the Results before calling acceptance.
    let model: Model = serde_json::from_value(v.clone()).expect("parse");
    model.validate().expect("validate");

    // Force R_CUT to appear unfinished by removing its case from Results (or shortening steps).
    let mut results = run(&model).expect("run");
    if let Some(c) = results.cases.iter_mut().find(|c| c.id.0 == "R_CUT") {
        c.stopped = Some("step limit reached".into());
    }
    if let Some(cs) = results.case_steps.iter_mut().find(|s| s.case.0 == "R_CUT") {
        cs.rows.truncate(10);
    }

    let acc = acceptance(&model, &results).expect("acceptance");
    let summary = acc.summary.as_ref().expect("summary");

    let cut_chk = summary
        .checks
        .iter()
        .find(|c| c.id.0 == "drift-cut")
        .expect("drift-cut");
    assert_eq!(cut_chk.status, CheckStatus::DidNotFinish);
    assert_eq!(cut_chk.above_one, 0);
    assert!(cut_chk.governing.is_none());

    let cut_dp = summary
        .drift_profiles
        .iter()
        .find(|d| d.check.0 == "drift-cut")
        .expect("drift-cut profile");
    assert_eq!(cut_dp.status, CheckStatus::DidNotFinish);
    assert!(cut_dp.stories.is_empty());

    let cut_rec = summary
        .records
        .iter()
        .find(|r| r.case.0 == "R_CUT")
        .expect("R_CUT record summary");
    assert!(!cut_rec.finished);
    assert_eq!(cut_rec.status, CheckStatus::DidNotFinish);
    assert!(cut_rec.message.is_some());

    // Unused mut silence check
    v["acceptance"] = Value::Null;
}
