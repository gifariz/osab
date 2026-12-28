//! Tests for modal damping's frequency cap (`damping.modal.max_frequency`) on direct histories.

use osab_solver::Model;
use serde_json::{json, Value};

/// Four-story 4-DOF shear-cantilever frame with four distinct lateral modes in X.
fn four_story_model(modal_damping: Value) -> Value {
    let b = 0.3_f64;
    let h = 0.3_f64;
    let a = b * h;
    let i = b * h.powi(3) / 12.0;
    let a_s = a * 5.0 / 6.0;
    let j = 0.1406 * b.powi(4);

    json!({
        "version": 5,
        "materials": [{"id": "C", "E": 25_000_000.0, "nu": 0.2, "weight": 0.0}],
        "sections": [{"id": "S", "A": a, "I22": i, "I33": i, "As2": a_s, "As3": a_s, "J": j}],
        "nodes": [
            {"id": "n0", "z": 0.0},
            {"id": "n1", "z": 3.0},
            {"id": "n2", "z": 6.0},
            {"id": "n3", "z": 9.0},
            {"id": "n4", "z": 12.0}
        ],
        "frames": [
            {"id": "C1", "type": "frame", "nodes": ["n0", "n1"], "material": "C", "section": "S"},
            {"id": "C2", "type": "frame", "nodes": ["n1", "n2"], "material": "C", "section": "S"},
            {"id": "C3", "type": "frame", "nodes": ["n2", "n3"], "material": "C", "section": "S"},
            {"id": "C4", "type": "frame", "nodes": ["n3", "n4"], "material": "C", "section": "S"}
        ],
        "supports": [
            {"node": "n0", "fix": "fixed"},
            {"node": "n1", "fix": ["uy", "uz", "rx", "rz"]},
            {"node": "n2", "fix": ["uy", "uz", "rx", "rz"]},
            {"node": "n3", "fix": ["uy", "uz", "rx", "rz"]},
            {"node": "n4", "fix": ["uy", "uz", "rx", "rz"]}
        ],
        "masses": [
            {"node": "n1", "ux": 14.0},
            {"node": "n2", "ux": 12.0},
            {"node": "n3", "ux": 10.0},
            {"node": "n4", "ux": 8.0}
        ],
        "mass_source": {
            "elements": false,
            "joint_masses": true,
            "lateral_only": true,
            "lump_at_stories": false
        },
        "modal": {"id": "Modal", "modes": 4},
        "monitors": [
            {"id": "n4_ux", "joint": "n4", "dof": "UX"},
            {"id": "n1_ux", "joint": "n1", "dof": "UX"}
        ],
        "load_cases": [],
        "time_functions": [{
            "id": "PULSE",
            "points": [[0.0, 0.0], [0.02, 10.0], [0.05, -6.0], [0.08, 0.0], [0.6, 0.0]]
        }],
        "history_cases": [{
            "id": "DH",
            "type": "direct",
            "modal": "Modal",
            "loads": [{"dir": "X", "function": "PULSE"}],
            "steps": {"count": 60, "dt": 0.01},
            "integration": {"method": "newmark"},
            "damping": {"modal": modal_damping}
        }]
    })
}

fn assert_history_bit_equal(a: &[Vec<f64>], b: &[Vec<f64>], label: &str) {
    assert_eq!(a.len(), b.len(), "{label}: row count mismatch");
    for (i, (ra, rb)) in a.iter().zip(b.iter()).enumerate() {
        assert_eq!(ra.len(), rb.len(), "{label}: row {i} col count mismatch");
        for (j, (va, vb)) in ra.iter().zip(rb.iter()).enumerate() {
            assert_eq!(
                va.to_bits(),
                vb.to_bits(),
                "{label}: row {i} col {j} differs ({va:.17e} vs {vb:.17e})"
            );
        }
    }
}

#[test]
fn max_frequency_cap_between_modes_2_and_3_matches_zero_overrides_bit_for_bit() {
    // First run without cap to read exact modal frequencies f_k = sqrt(lambda_k) / (2 pi).
    let base = Model::from_json(&four_story_model(json!({"ratio": 0.05})).to_string()).unwrap();
    let base_res = osab_engine::run(&base).unwrap();
    let modal = base_res.modal.as_ref().unwrap();
    assert_eq!(modal.modes.len(), 4);
    let two_pi = 2.0 * std::f64::consts::PI;
    let freqs: Vec<f64> = modal
        .modes
        .iter()
        .map(|m| m.eigenvalue.sqrt() / two_pi)
        .collect();
    assert!(freqs[0] < freqs[1] && freqs[1] < freqs[2] && freqs[2] < freqs[3]);

    // Cap midway between mode 2 and mode 3; also include an override on mode 3 to confirm cap wins.
    let cap = 0.5 * (freqs[1] + freqs[2]);
    let m_capped = Model::from_json(
        &four_story_model(json!({
            "ratio": 0.05,
            "overrides": [{"mode": 3, "ratio": 0.15}],
            "max_frequency": cap
        }))
        .to_string(),
    )
    .unwrap();
    let res_capped = osab_engine::run(&m_capped).unwrap();

    // Run note must report modes 3..=4 left above the cap.
    assert!(
        res_capped
            .notes
            .iter()
            .any(|n| n.contains("max_frequency") && n.contains("3..=4")),
        "expected frequency cap note, got:\n{}",
        res_capped.notes.join("\n")
    );

    // Explicit overrides setting modes 3 and 4 to 0.0 must match bit-for-bit.
    let m_overrides = Model::from_json(
        &four_story_model(json!({
            "ratio": 0.05,
            "overrides": [{"mode": 3, "ratio": 0.0}, {"mode": 4, "ratio": 0.0}]
        }))
        .to_string(),
    )
    .unwrap();
    let res_overrides = osab_engine::run(&m_overrides).unwrap();
    assert_history_bit_equal(
        &res_capped.case_steps[0].history,
        &res_overrides.case_steps[0].history,
        "cap between modes 2 and 3 vs zero overrides",
    );

    // Confirm the cap actually changed the response relative to uncapped 5% in all 4 modes.
    let diff: f64 = res_capped.case_steps[0]
        .history
        .iter()
        .zip(&base_res.case_steps[0].history)
        .flat_map(|(a, b)| a.iter().zip(b).map(|(x, y)| (x - y).abs()))
        .fold(0.0, f64::max);
    assert!(
        diff > 1e-6,
        "expected cap to change response, max diff={diff}"
    );
}

#[test]
fn mode_exactly_at_max_frequency_stays_damped() {
    let base = Model::from_json(&four_story_model(json!({"ratio": 0.05})).to_string()).unwrap();
    let base_res = osab_engine::run(&base).unwrap();
    let modal = base_res.modal.as_ref().unwrap();
    let two_pi = 2.0 * std::f64::consts::PI;
    let f4 = modal.modes[3].eigenvalue.sqrt() / two_pi;

    // Cap exactly at mode 4's cyclic frequency: mode 4 is NOT strictly above the cap, so all 4 stay damped.
    let m_exact = Model::from_json(
        &four_story_model(json!({"ratio": 0.05, "max_frequency": f4})).to_string(),
    )
    .unwrap();
    let res_exact = osab_engine::run(&m_exact).unwrap();
    assert!(
        !res_exact.notes.iter().any(|n| n.contains("max_frequency")),
        "no modes strictly above cap => no cap note expected: {:?}",
        res_exact.notes
    );
    assert_history_bit_equal(
        &res_exact.case_steps[0].history,
        &base_res.case_steps[0].history,
        "cap exactly at mode 4 vs uncapped",
    );
}

#[test]
fn max_frequency_refusals_by_message() {
    let check_err = |v: Value, want: &str| {
        let err = match Model::from_json(&v.to_string()) {
            Err(e) => e.to_string(),
            Ok(model) => osab_engine::run(&model).unwrap_err().to_string(),
        };
        assert!(
            err.contains(want),
            "expected error containing {want:?}, got: {err}"
        );
    };

    // <= 0
    check_err(
        four_story_model(json!({"ratio": 0.05, "max_frequency": 0.0})),
        "damping.modal.max_frequency must be finite and above 0",
    );
    check_err(
        four_story_model(json!({"ratio": 0.05, "max_frequency": -10.0})),
        "damping.modal.max_frequency must be finite and above 0",
    );

    // non-finite (via Rust struct)
    let mut m_nan = Model::from_json(
        &four_story_model(json!({"ratio": 0.05, "max_frequency": 50.0})).to_string(),
    )
    .unwrap();
    m_nan.history_cases[0]
        .damping
        .as_mut()
        .unwrap()
        .modal
        .as_mut()
        .unwrap()
        .max_frequency = Some(f64::INFINITY);
    let err = osab_engine::run(&m_nan).unwrap_err().to_string();
    assert!(
        err.contains("damping.modal.max_frequency must be finite and above 0"),
        "inf error: {err}"
    );

    // on a modal history
    let mut modal_hist = four_story_model(json!({"ratio": 0.05, "max_frequency": 100.0}));
    modal_hist["history_cases"][0]["type"] = json!("modal");
    modal_hist["history_cases"][0]
        .as_object_mut()
        .unwrap()
        .remove("integration");
    check_err(modal_hist, "max_frequency: direct histories only");
}
