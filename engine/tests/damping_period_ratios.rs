//! Tests for Rayleigh damping specified by period ratios (`damping.rayleigh.period_ratios`, `mode`).

use osab_solver::model::history::{HingeDamping, Proportional, RayleighDamping};
use osab_solver::Model;
use serde_json::{json, Value};

/// Two-story 2-DOF shear-cantilever frame with two distinct lateral modes (X and Y, or 2 stories in X)
/// so both mode 1 and mode 2 have distinct positive periods.
fn two_story_model(rayleigh: Value, nonlinear: bool, with_hinge: bool, with_modal: bool) -> Value {
    let b = 0.3_f64;
    let h = 0.3_f64;
    let a = b * h;
    let i = b * h.powi(3) / 12.0;
    let a_s = a * 5.0 / 6.0;
    let j = 0.1406 * b.powi(4);

    let mut frame1 = json!({
        "id": "C1",
        "type": "frame",
        "nodes": ["base", "mid"],
        "material": "C",
        "section": "S"
    });
    if with_hinge {
        frame1["hinges"] = json!([{"property": "H_M3", "at": 0.05}]);
    }

    let mut m = json!({
        "version": 5,
        "materials": [{"id": "C", "E": 25_000_000.0, "nu": 0.2, "weight": 0.0}],
        "sections": [{"id": "S", "A": a, "I22": i, "I33": i, "As2": a_s, "As3": a_s, "J": j}],
        "nodes": [
            {"id": "base", "z": 0.0},
            {"id": "mid", "z": 3.0},
            {"id": "top", "z": 6.0}
        ],
        "frames": [
            frame1,
            {
                "id": "C2",
                "type": "frame",
                "nodes": ["mid", "top"],
                "material": "C",
                "section": "S"
            }
        ],
        "supports": [
            {"node": "base", "fix": "fixed"},
            {"node": "mid", "fix": ["uy", "uz", "rx", "rz"]},
            {"node": "top", "fix": ["uy", "uz", "rx", "rz"]}
        ],
        "masses": [
            {"node": "mid", "ux": 12.0},
            {"node": "top", "ux": 8.0}
        ],
        "mass_source": {
            "elements": false,
            "joint_masses": true,
            "lateral_only": true,
            "lump_at_stories": false
        },
        "monitors": [
            {"id": "top_ux", "joint": "top", "dof": "UX"},
            {"id": "mid_ux", "joint": "mid", "dof": "UX"}
        ],
        "load_cases": [],
        "time_functions": [{
            "id": "PULSE",
            "points": [[0.0, 0.0], [0.05, 8.0], [0.10, -4.0], [0.15, 0.0], [0.6, 0.0]]
        }],
        "history_cases": [{
            "id": "DH",
            "type": "direct",
            "nonlinear": nonlinear,
            "loads": [{"dir": "X", "function": "PULSE"}],
            "steps": {"count": 60, "dt": 0.01},
            "integration": {"method": "newmark"},
            "damping": {"rayleigh": rayleigh}
        }]
    });
    if with_hinge {
        m["hinge_properties"] = json!([{
            "id": "H_M3",
            "type": "moment-rotation",
            "direction": "M3",
            "points": [[0.0, 40.0], [0.02, 45.0], [0.04, 10.0], [0.06, 10.0]],
            "hysteresis": "kinematic"
        }]);
    }
    if with_modal {
        m["modal"] = json!({"id": "Modal", "modes": 2});
        m["history_cases"][0]["modal"] = json!("Modal");
    }
    m
}

fn assert_history_bit_equal(a: &[Vec<f64>], b: &[Vec<f64>], label: &str) {
    assert_eq!(a.len(), b.len(), "{label}: row count mismatch");
    for (i, (ra, rb)) in a.iter().zip(b.iter()).enumerate() {
        assert_eq!(ra.len(), rb.len(), "{label}: row {i} column count mismatch");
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
fn linear_direct_history_period_ratios_matches_periods_bit_for_bit_mode1_and_mode2() {
    // Mode 1 (mode omitted => 1)
    let m_ratio_1 = Model::from_json(
        &two_story_model(
            json!({"period_ratios": [0.9, 0.2], "ratios": [0.025, 0.025]}),
            false,
            false,
            true,
        )
        .to_string(),
    )
    .unwrap();
    let res_ratio_1 = osab_engine::run(&m_ratio_1).unwrap();
    let modal = res_ratio_1.modal.as_ref().expect("modal results");
    assert_eq!(modal.modes.len(), 2);
    let t1 = modal.modes[0].period;
    let t2 = modal.modes[1].period;
    assert!(t1 > t2 && t2 > 0.0);

    // Run note must report T_mode, resolved periods, and both coefficients.
    let note = res_ratio_1
        .notes
        .iter()
        .find(|n| n.contains("Rayleigh damping from mode 1"))
        .expect("expected Rayleigh period-ratio run note");
    assert!(note.contains("periods ["), "note: {note}");
    assert!(note.contains("a0 ="), "note: {note}");
    assert!(note.contains("a1 ="), "note: {note}");

    // Original model case stays as given.
    let stored_ray = m_ratio_1.history_cases[0]
        .damping
        .as_ref()
        .unwrap()
        .rayleigh
        .as_ref()
        .unwrap();
    assert_eq!(stored_ray.period_ratios, Some([0.9, 0.2]));
    assert_eq!(stored_ray.proportional.periods, None);

    // Explicit periods [0.9 * t1, 0.2 * t1] must match bit-for-bit.
    let m_explicit_1 = Model::from_json(
        &two_story_model(
            json!({"periods": [0.9 * t1, 0.2 * t1], "ratios": [0.025, 0.025]}),
            false,
            false,
            true,
        )
        .to_string(),
    )
    .unwrap();
    let res_explicit_1 = osab_engine::run(&m_explicit_1).unwrap();
    assert_history_bit_equal(
        &res_ratio_1.case_steps[0].history,
        &res_explicit_1.case_steps[0].history,
        "linear mode 1",
    );

    // Mode 2 (explicit mode: 2)
    let m_ratio_2 = Model::from_json(
        &two_story_model(
            json!({"period_ratios": [1.2, 0.4], "mode": 2, "ratios": [0.02, 0.05]}),
            false,
            false,
            true,
        )
        .to_string(),
    )
    .unwrap();
    let res_ratio_2 = osab_engine::run(&m_ratio_2).unwrap();
    assert!(
        res_ratio_2
            .notes
            .iter()
            .any(|n| n.contains("Rayleigh damping from mode 2")),
        "expected mode 2 note: {:?}",
        res_ratio_2.notes
    );
    let m_explicit_2 = Model::from_json(
        &two_story_model(
            json!({"periods": [1.2 * t2, 0.4 * t2], "ratios": [0.02, 0.05]}),
            false,
            false,
            true,
        )
        .to_string(),
    )
    .unwrap();
    let res_explicit_2 = osab_engine::run(&m_explicit_2).unwrap();
    assert_history_bit_equal(
        &res_ratio_2.case_steps[0].history,
        &res_explicit_2.case_steps[0].history,
        "linear mode 2",
    );
}

#[test]
fn nonlinear_direct_history_and_hinge_segments_match_bit_for_bit() {
    // Hinged nonlinear direct history with initial hinge damping (default).
    let m_ratio = Model::from_json(
        &two_story_model(
            json!({"period_ratios": [0.9, 0.2], "ratios": [0.025, 0.025]}),
            true,
            true,
            true,
        )
        .to_string(),
    )
    .unwrap();
    let meshed_ratio = osab_mesh::mesh(&m_ratio).unwrap().model;
    assert!(
        !meshed_ratio.hinge_damping_blocks.is_empty(),
        "period_ratios with a1 != 0 must mesh hinge_damping_blocks"
    );

    let res_ratio = osab_engine::run(&m_ratio).unwrap();
    let t1 = res_ratio.modal.as_ref().unwrap().modes[0].period;

    let m_explicit = Model::from_json(
        &two_story_model(
            json!({"periods": [0.9 * t1, 0.2 * t1], "ratios": [0.025, 0.025]}),
            true,
            true,
            true,
        )
        .to_string(),
    )
    .unwrap();
    let meshed_explicit = osab_mesh::mesh(&m_explicit).unwrap().model;
    assert_eq!(
        meshed_ratio.hinge_damping_blocks.len(),
        meshed_explicit.hinge_damping_blocks.len(),
        "hinge_damping_blocks count must match"
    );

    let res_explicit = osab_engine::run(&m_explicit).unwrap();
    assert_history_bit_equal(
        &res_ratio.case_steps[0].history,
        &res_explicit.case_steps[0].history,
        "nonlinear hinged mode 1",
    );
}

#[test]
fn zero_stiffness_period_ratios_meshes_no_hinge_segments_and_sets_a1_zero() {
    // z2 / r2 == z1 / r1 => 0.04 / 1.0 == 0.02 / 0.5 == 0.04 => a1 == 0.0 exactly.
    let m_zero = Model::from_json(
        &two_story_model(
            json!({"period_ratios": [1.0, 0.5], "ratios": [0.04, 0.02]}),
            false,
            true,
            true,
        )
        .to_string(),
    )
    .unwrap();
    let ray = m_zero.history_cases[0]
        .damping
        .as_ref()
        .unwrap()
        .rayleigh
        .as_ref()
        .unwrap();
    assert!(!osab_solver::damping::has_stiffness_part(ray));

    let meshed = osab_mesh::mesh(&m_zero).unwrap().model;
    assert!(
        meshed.hinge_damping_blocks.is_empty(),
        "z2/r2 == z1/r1 must mesh no hinge_damping_blocks"
    );

    let res = osab_engine::run(&m_zero).unwrap();
    let note = res
        .notes
        .iter()
        .find(|n| n.contains("Rayleigh damping from mode 1"))
        .expect("expected note");
    assert!(
        note.contains("a1 = 0.000000e0 s"),
        "expected exact a1 = 0 in note: {note}"
    );

    // Must match explicit mass-only Rayleigh with the same a0 and a1 = 0 bit-for-bit.
    let t1 = res.modal.as_ref().unwrap().modes[0].period;
    let (a0, _) = osab_solver::damping::coefficients(&Proportional {
        periods: Some([t1, 0.5 * t1]),
        ratios: Some([0.04, 0.02]),
        ..Default::default()
    });
    let m_mass_only = Model::from_json(
        &two_story_model(json!({"mass": a0, "stiffness": 0.0}), false, true, true).to_string(),
    )
    .unwrap();
    let res_mass_only = osab_engine::run(&m_mass_only).unwrap();
    assert_history_bit_equal(
        &res.case_steps[0].history,
        &res_mass_only.case_steps[0].history,
        "zero-stiffness period_ratios vs mass-only",
    );

    // Check HingeDamping::Undamped also meshes none even when a1 != 0.
    let mut m_undamped = Model::from_json(
        &two_story_model(
            json!({"period_ratios": [0.9, 0.2], "ratios": [0.025, 0.025]}),
            false,
            true,
            true,
        )
        .to_string(),
    )
    .unwrap();
    m_undamped.history_cases[0]
        .damping
        .as_mut()
        .unwrap()
        .rayleigh
        .as_mut()
        .unwrap()
        .hinges = Some(HingeDamping::Undamped);
    assert!(osab_mesh::mesh(&m_undamped)
        .unwrap()
        .model
        .hinge_damping_blocks
        .is_empty());
}

#[test]
fn period_ratios_refusals_by_message() {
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

    // 1. period_ratios with periods
    check_err(
        two_story_model(
            json!({"period_ratios": [0.9, 0.2], "periods": [1.0, 0.2], "ratios": [0.02, 0.02]}),
            false,
            false,
            true,
        ),
        "damping.rayleigh.period_ratios cannot be combined with periods, frequencies, mass or stiffness",
    );

    // 2. period_ratios with frequencies
    check_err(
        two_story_model(
            json!({"period_ratios": [0.9, 0.2], "frequencies": [1.0, 5.0], "ratios": [0.02, 0.02]}),
            false,
            false,
            true,
        ),
        "damping.rayleigh.period_ratios cannot be combined with periods, frequencies, mass or stiffness",
    );

    // 3. period_ratios with mass/stiffness
    check_err(
        two_story_model(
            json!({"period_ratios": [0.9, 0.2], "mass": 0.1, "ratios": [0.02, 0.02]}),
            false,
            false,
            true,
        ),
        "damping.rayleigh.period_ratios cannot be combined with periods, frequencies, mass or stiffness",
    );

    // 4. period_ratios without ratios
    check_err(
        two_story_model(json!({"period_ratios": [0.9, 0.2]}), false, false, true),
        "damping.rayleigh.period_ratios requires ratios",
    );

    // 5. <= 0 values
    check_err(
        two_story_model(
            json!({"period_ratios": [0.0, 0.2], "ratios": [0.02, 0.02]}),
            false,
            false,
            true,
        ),
        "damping.rayleigh.period_ratios needs two distinct finite values above 0",
    );
    check_err(
        two_story_model(
            json!({"period_ratios": [-0.9, 0.2], "ratios": [0.02, 0.02]}),
            false,
            false,
            true,
        ),
        "damping.rayleigh.period_ratios needs two distinct finite values above 0",
    );

    // 6. equal values
    check_err(
        two_story_model(
            json!({"period_ratios": [0.5, 0.5], "ratios": [0.02, 0.02]}),
            false,
            false,
            true,
        ),
        "damping.rayleigh.period_ratios needs two distinct finite values above 0",
    );

    // 7. mode < 1
    check_err(
        two_story_model(
            json!({"period_ratios": [0.9, 0.2], "mode": 0, "ratios": [0.02, 0.02]}),
            false,
            false,
            true,
        ),
        "damping.rayleigh.mode must be 1 or more",
    );

    // 8. mode without period_ratios
    check_err(
        two_story_model(
            json!({"periods": [1.0, 0.2], "mode": 1, "ratios": [0.02, 0.02]}),
            false,
            false,
            true,
        ),
        "damping.rayleigh.mode requires period_ratios",
    );

    // 9a. no modal case in model
    check_err(
        two_story_model(
            json!({"period_ratios": [0.9, 0.2], "ratios": [0.02, 0.02]}),
            false,
            false,
            false,
        ),
        "the model has no modal case",
    );

    // 9b. model has modal case, but history case omits `modal`
    let mut omit_case_modal = two_story_model(
        json!({"period_ratios": [0.9, 0.2], "ratios": [0.02, 0.02]}),
        false,
        false,
        true,
    );
    omit_case_modal["history_cases"][0]
        .as_object_mut()
        .unwrap()
        .remove("modal");
    check_err(
        omit_case_modal,
        "damping.rayleigh.period_ratios requires modal to name a modal case",
    );

    // 10. on a modal history
    let mut modal_hist = two_story_model(
        json!({"period_ratios": [0.9, 0.2], "ratios": [0.02, 0.02]}),
        false,
        false,
        true,
    );
    modal_hist["history_cases"][0]["type"] = json!("modal");
    modal_hist["history_cases"][0]
        .as_object_mut()
        .unwrap()
        .remove("integration");
    modal_hist["history_cases"][0]
        .as_object_mut()
        .unwrap()
        .remove("nonlinear");
    check_err(
        modal_hist,
        "damping.rayleigh.period_ratios is for a direct history, not for a modal history",
    );

    // 11. non-finite period_ratios (tested via Rust struct)
    let mut m_nan = Model::from_json(
        &two_story_model(
            json!({"period_ratios": [0.9, 0.2], "ratios": [0.02, 0.02]}),
            false,
            false,
            true,
        )
        .to_string(),
    )
    .unwrap();
    m_nan.history_cases[0].damping.as_mut().unwrap().rayleigh = Some(RayleighDamping {
        proportional: Proportional {
            ratios: Some([0.02, 0.02]),
            ..Default::default()
        },
        period_ratios: Some([f64::NAN, 0.2]),
        mode: None,
        fibers: None,
        hinges: None,
    });
    let err = osab_engine::run(&m_nan).unwrap_err().to_string();
    assert!(
        err.contains("damping.rayleigh.period_ratios needs two distinct finite values above 0"),
        "NaN error: {err}"
    );

    // 12. at run time: mode > modal.modes.len() (model has 2 DOFs => 2 modes, ask for mode 3)
    check_err(
        two_story_model(
            json!({"period_ratios": [0.9, 0.2], "mode": 3, "ratios": [0.02, 0.02]}),
            false,
            false,
            true,
        ),
        "damping.rayleigh.mode (3) exceeds the 2 mode(s) of modal case Modal",
    );
}
