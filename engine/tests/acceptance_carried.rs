//! Tests for C7 carried-substep reporting in acceptance results (`summary.records`,
//! `story_drift`, `components`, `force`, `summary.checks[].governing`, and `cases`),
//! checking live in-memory, JSON-pair, and stored-folder parity as well as byte-identical
//! omission when nothing is carried.

use osab_design::acceptance::parse_carried_notes;
use osab_engine::acceptance::{acceptance, acceptance_from_json_pair};
use osab_engine::store::{self, RunWriter, Stored};
use osab_solver::Model;
use serde_json::json;

fn two_record_model(carry_eq1: bool) -> Model {
    let mut eq1 = json!({
        "id": "EQ1",
        "type": "direct",
        "nonlinear": true,
        "continue_from": "GRAV",
        "steps": { "count": 6, "dt": 0.05 },
        "substeps": { "max": 0.05, "min": 0.05 },
        "loads": [{ "pattern": "LAT", "function": "PULSE", "scale": 1.0 }]
    });
    if carry_eq1 {
        eq1["tolerance"] = json!(1e-12);
        eq1["factor"] = json!("kept");
        eq1["iterations"] = json!({ "newton": 1 });
        eq1["on_no_balance"] = json!({ "action": "carry", "limit": 1.0, "in_a_row": 20 });
    }

    let raw = json!({
        "version": 5,
        "units": { "force": "kN", "length": "m" },
        "limit_states": [{ "id": "IO" }, { "id": "LS" }],
        "materials": [{ "id": "C", "E": 30e6, "nu": 0.2, "weight": 0.0 }],
        "sections": [{
            "id": "S",
            "A": 0.04,
            "I22": 1e-4,
            "I33": 1e-4,
            "As2": 0.03,
            "As3": 0.03,
            "J": 1e-4
        }],
        "nodes": [
            { "id": "base", "x": 0.0, "y": 0.0, "z": 0.0 },
            { "id": "roof", "x": 0.0, "y": 0.0, "z": 4.0 },
            { "id": "anchor", "x": 1.0, "y": 0.0, "z": 4.0 }
        ],
        "stories": [
            { "id": "Base", "z": 0.0 },
            { "id": "S1", "z": 4.0 }
        ],
        "frames": [{
            "id": "col",
            "type": "frame",
            "nodes": ["base", "roof"],
            "material": "C",
            "section": "S"
        }],
        "link_properties": [{
            "id": "KIN",
            "stiffness": { "U1": 2000.0 },
            "nonlinear": {
                "U1": {
                    "law": "plastic",
                    "hysteresis": "kinematic",
                    "points": [[-0.02, -30.0], [-0.01, -20.0], [0.0, 0.0], [0.01, 20.0], [0.02, 30.0]],
                    "limits": { "IO": 0.01, "LS": 0.03 }
                }
            }
        }],
        "links": [{
            "id": "L1",
            "type": "linear",
            "nodes": ["anchor", "roof"],
            "property": "KIN"
        }],
        "supports": [
            { "node": "base", "fix": "fixed" },
            { "node": "anchor", "fix": "fixed" },
            { "node": "roof", "fix": ["uy", "uz", "rx", "ry", "rz"] }
        ],
        "masses": [{ "node": "roof", "ux": 20.0 }],
        "mass_source": {
            "elements": false,
            "joint_masses": true,
            "lateral_only": true,
            "lump_at_stories": false
        },
        "load_patterns": [
            {
                "id": "GRAV_PAT",
                "type": "dead",
                "node_loads": [{ "node": "roof", "fx": 5.0 }],
                "frame_loads": [],
                "self_weight": 0.0
            },
            {
                "id": "LAT",
                "type": "seismic",
                "node_loads": [{ "node": "roof", "fx": 80.0 }],
                "frame_loads": [],
                "self_weight": 0.0
            }
        ],
        "load_cases": [{
            "id": "GRAV",
            "loads": [{ "pattern": "GRAV_PAT", "scale": 1.0 }],
            "nonlinear": {}
        }],
        "spectrum_functions": [
            { "id": "TARGET", "damping": 0.05, "points": [[0.0, 1.0], [4.0, 1.0]] }
        ],
        "time_functions": [{
            "id": "PULSE",
            "points": [[0.0, 0.0], [0.05, 1.0], [0.15, 0.4], [0.30, 0.0]]
        }],
        "ground_motions": [
            { "id": "GM1", "h1": "PULSE" },
            { "id": "GM2", "h1": "PULSE" }
        ],
        "history_cases": [
            eq1,
            {
                "id": "EQ2",
                "type": "direct",
                "nonlinear": true,
                "continue_from": "GRAV",
                "steps": { "count": 6, "dt": 0.05 },
                "substeps": { "max": 0.05, "min": 0.05 },
                "loads": [{ "pattern": "LAT", "function": "PULSE", "scale": 0.05 }]
            }
        ],
        "load_combinations": [{
            "id": "REC",
            "type": "mean",
            "of": "peaks",
            "items": [
                { "case": "EQ1", "scale": 1.0 },
                { "case": "EQ2", "scale": 1.0 }
            ]
        }],
        "record_sets": [{
            "id": "RS",
            "target": { "function": "TARGET", "scale": 1.0 },
            "periods": [0.2, 2.0],
            "motions": ["GM1", "GM2"],
            "mean": "REC"
        }],
        "acceptance": {
            "checks": [
                {
                    "id": "DRIFT",
                    "quantity": "story_drift",
                    "over": "REC",
                    "statistic": "max",
                    "limit": 0.02
                },
                {
                    "id": "COMP",
                    "quantity": "components",
                    "over": "REC",
                    "statistic": "max",
                    "limit_state": "IO"
                },
                {
                    "id": "FORCE",
                    "quantity": "force",
                    "over": "REC",
                    "statistic": "max",
                    "gamma": 1.0,
                    "phi": 1.0,
                    "targets": [
                        { "link": "L1", "direction": "U1", "capacity": 50.0 }
                    ]
                }
            ]
        }
    });

    serde_json::from_value(raw).expect("valid test model")
}

#[test]
fn carried_substeps_reported_in_summary_and_governing_rows_with_store_parity() {
    let model = two_record_model(true);
    let results = osab_engine::run(&model).expect("solve");

    let parsed = parse_carried_notes(&results.notes);
    let eq1_carried = parsed
        .get(&osab_solver::model::Id("EQ1".into()))
        .copied()
        .expect("EQ1 must emit a C7 carried-substep warning note");
    assert!(eq1_carried.carried_substeps >= 1);
    assert!(eq1_carried.largest_unbalance > 0.0);
    assert!(eq1_carried.energy_error >= 0.0);
    assert!(
        !parsed.contains_key(&osab_solver::model::Id("EQ2".into())),
        "EQ2 should not carry substeps"
    );

    // 1. In-memory acceptance.
    let live = acceptance(&model, &results).expect("live acceptance");

    // summary.records: EQ1 has carried info, EQ2 does not.
    let summary = live.summary.as_ref().expect("summary");
    let rec1 = summary
        .records
        .iter()
        .find(|r| r.case.0 == "EQ1")
        .expect("EQ1 in summary.records");
    assert_eq!(rec1.carried, Some(eq1_carried));
    let rec2 = summary
        .records
        .iter()
        .find(|r| r.case.0 == "EQ2")
        .expect("EQ2 in summary.records");
    assert_eq!(rec2.carried, None);

    // Governing ratio rows in DRIFT, COMP, FORCE all governed by EQ1 carry the info.
    let drift_chk = live.checks.iter().find(|c| c.id.0 == "DRIFT").unwrap();
    assert!(!drift_chk.drifts.is_empty());
    for row in &drift_chk.drifts {
        assert_eq!(row.governing_case.0, "EQ1");
        assert_eq!(row.carried, Some(eq1_carried));
    }

    let comp_chk = live.checks.iter().find(|c| c.id.0 == "COMP").unwrap();
    assert!(!comp_chk.components.is_empty());
    let governed_by_eq1 = comp_chk
        .components
        .iter()
        .filter(|r| r.governing_case.0 == "EQ1")
        .collect::<Vec<_>>();
    assert!(!governed_by_eq1.is_empty());
    for row in governed_by_eq1 {
        assert_eq!(row.carried, Some(eq1_carried));
    }

    let force_chk = live.checks.iter().find(|c| c.id.0 == "FORCE").unwrap();
    assert_eq!(force_chk.forces.len(), 1);
    assert_eq!(force_chk.forces[0].governing_case.0, "EQ1");
    assert_eq!(force_chk.forces[0].carried, Some(eq1_carried));

    // summary.checks governing items mirror carried info.
    for chk_sum in &summary.checks {
        let gov = chk_sum.governing.as_ref().expect("governing item");
        assert_eq!(gov.governing_case.0, "EQ1");
        assert_eq!(gov.carried, Some(eq1_carried));
    }

    // Unnamed per-case checks: EQ1 carries info, EQ2 omits it.
    let case1 = live.cases.iter().find(|c| c.case.0 == "EQ1").unwrap();
    assert_eq!(case1.carried, Some(eq1_carried));
    let case2 = live.cases.iter().find(|c| c.case.0 == "EQ2").unwrap();
    assert_eq!(case2.carried, None);

    // 2. Stored-folder parity.
    let dir = std::env::temp_dir().join(format!("osab_acceptance_carried_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut w = RunWriter::create(&dir, &model).expect("create store");
    let r = osab_engine::run_each(&model, None, &mut |c| {
        w.case(&c).map_err(osab_solver::Error::Invalid)
    })
    .expect("store run");
    w.finish(&model, r).expect("finish store");
    let mut stored = Stored::open(&dir).expect("open store");
    let from_store = store::acceptance(&mut stored).expect("store acceptance");
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        serde_json::to_value(&from_store).unwrap(),
        serde_json::to_value(&live).unwrap(),
        "stored folder acceptance must match live in-memory acceptance"
    );

    // 3. JSON-pair parity.
    let payload = json!({ "model": model, "results": results }).to_string();
    let from_json = acceptance_from_json_pair(&payload).expect("json pair acceptance");
    assert_eq!(
        serde_json::to_value(&from_json).unwrap(),
        serde_json::to_value(&live).unwrap(),
        "json-pair acceptance must match live in-memory acceptance"
    );
}

#[test]
fn zero_carried_substeps_omits_all_carried_fields() {
    let model = two_record_model(false);
    let results = osab_engine::run(&model).expect("solve");
    assert!(parse_carried_notes(&results.notes).is_empty());

    let live = acceptance(&model, &results).expect("live acceptance");
    let text = serde_json::to_string_pretty(&live).expect("serialize");
    assert!(
        !text.contains("carried_substeps")
            && !text.contains("largest_unbalance")
            && !text.contains("energy_error"),
        "acceptance JSON must omit carried fields when zero substeps were carried:\n{text}"
    );
}

#[test]
fn parse_carried_notes_handles_colon_in_case_id_and_ignores_other_notes() {
    let notes = vec![
        "direct history EQ1: energy ...".to_string(),
        "Warning: history case EQ:1: 7 substep(s) carried at the smallest substep without balance (on_no_balance \"carry\"), the largest relative unbalance 2.500e-2; energy error 1.250e-3 of an input of 4.000e+1".to_string(),
    ];
    let parsed = parse_carried_notes(&notes);
    assert_eq!(parsed.len(), 1);
    let c = parsed
        .get(&osab_solver::model::Id("EQ:1".into()))
        .expect("EQ:1 parsed");
    assert_eq!(c.carried_substeps, 7);
    assert!((c.largest_unbalance - 2.5e-2).abs() < 1e-12);
    assert!((c.energy_error - 1.25e-3).abs() < 1e-12);
}
