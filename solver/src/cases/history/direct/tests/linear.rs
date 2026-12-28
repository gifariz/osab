use super::*;

#[test]
fn hht_energy_balance_closes_at_x_star_to_1e_12() {
    let e = 25_000_000.0_f64;
    let nu = 0.2_f64;
    let g = e / (2.0 * (1.0 + nu));
    let l = 4.0_f64;
    let i_sec = 0.2_f64.powi(4) / 12.0;
    let k_f_ref = 620.5321683876093_f64;
    let a_s = l / (g * (1.0 / k_f_ref - l.powi(3) / (12.0 * e * i_sec)));
    let harmonic: Vec<[f64; 2]> = (0..=400)
        .map(|k| {
            let t = k as f64 * 0.01;
            [t, (2.0 * std::f64::consts::PI * t / 0.8).sin()]
        })
        .collect();
    let model = Model::from_json(
        &json!({
            "version": 5,
            "materials": [{"id": "C", "E": e, "nu": nu, "weight": 0.0}],
            "sections": [{"id": "S", "A": 0.04, "I22": i_sec, "I33": i_sec,
                          "As2": a_s, "As3": a_s, "J": 0.0001}],
            "nodes": [{"id": "base", "z": 0.0}, {"id": "roof", "z": 4.0}],
            "frames": [{"id": "col", "type": "frame", "nodes": ["base", "roof"], "material": "C", "section": "S"}],
            "supports": [
                {"node": "base", "fix": "fixed"},
                {"node": "roof", "fix": ["uy", "uz", "rx", "ry", "rz"]}
            ],
            "masses": [{"node": "roof", "ux": 20.0}],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
            "load_cases": [],
            "time_functions": [
                {"id": "PULSE", "points": [[0.0, 0.0], [0.06, 2.0], [0.12, 0.0], [6.0, 0.0]]},
                {"id": "HARM", "points": harmonic}
            ],
            "history_cases": [
                {
                    "id": "HHT_DECAY",
                    "type": "direct",
                    "nonlinear": false,
                    "loads": [{"dir": "X", "function": "PULSE", "scale": 1.0}],
                    "steps": {"count": 600, "dt": 0.01},
                    "integration": {"method": "hht", "alpha": -0.1},
                    "damping": {"rayleigh": {"periods": [0.6, 1.8], "ratios": [0.065, 0.055]}}
                },
                {
                    "id": "HHT_HARM",
                    "type": "direct",
                    "nonlinear": false,
                    "loads": [{"dir": "X", "function": "HARM", "scale": 1.0}],
                    "steps": {"count": 400, "dt": 0.01},
                    "integration": {"method": "hht", "alpha": -0.1},
                    "damping": {"rayleigh": {"periods": [0.6, 1.8], "ratios": [0.065, 0.055]}}
                }
            ]
        })
        .to_string(),
    )
    .unwrap();

    let (_, e_decay, _) = run_linear_kinematics(&model, "HHT_DECAY").unwrap();
    let rel_decay = e_decay.error.abs() / e_decay.input.abs();
    println!(
        "HHT_DECAY energy: in={:.6e} ek={:.6e} es={:.6e} damp={:.6e} alg={:.6e} err={:.3e} rel={rel_decay:.3e}",
        e_decay.input, e_decay.kinetic, e_decay.strain, e_decay.damping, e_decay.algorithmic, e_decay.error
    );
    assert!(
        rel_decay <= 1e-12,
        "HHT_DECAY energy rel error {rel_decay:.3e} > 1e-12"
    );
    assert!(
        (e_decay.algorithmic - 1.311288e-3).abs() <= 1e-5 * 1.311288e-3,
        "HHT_DECAY algorithmic loss = {:.6e}",
        e_decay.algorithmic
    );

    let (_, e_harm, _) = run_linear_kinematics(&model, "HHT_HARM").unwrap();
    let rel_harm = e_harm.error.abs() / e_harm.input.abs();
    println!(
        "HHT_HARM  energy: in={:.6e} ek={:.6e} es={:.6e} damp={:.6e} alg={:.6e} err={:.3e} rel={rel_harm:.3e}",
        e_harm.input, e_harm.kinetic, e_harm.strain, e_harm.damping, e_harm.algorithmic, e_harm.error
    );
    assert!(
        rel_harm <= 1e-12,
        "HHT_HARM energy rel error {rel_harm:.3e} > 1e-12"
    );
}

/// A linear history with a record at 0.005 s splitting each output step of 0.01 s for 80 s runs on one
/// factor. Past 64 s its spans take two values an ulp of the time apart (2.8e-12 of a span), over a bound of
/// 1e-12: a new factor at every switch, 2,048 of them. Sizes the grid means to differ still make a factor
/// each.
#[test]
fn a_record_splitting_every_output_step_factorizes_once() {
    let values: Vec<f64> = (0..16_000)
        .map(|j| (2.0 * std::f64::consts::PI * j as f64 * 0.005 / 0.7).sin())
        .collect();
    let model = column_with_link_model(
        json!({"id": "LP", "stiffness": {"U1": 1500.0}}),
        json!([{"id": "REC", "dt": 0.005, "values": values}]),
        json!([
            {
                "id": "HALF",
                "type": "direct",
                "loads": [{"dir": "X", "function": "REC", "scale": 1.0}],
                "steps": {"count": 8000, "dt": 0.01}
            },
            {
                "id": "SHIFTED",
                "type": "direct",
                "loads": [{"dir": "X", "function": "REC", "scale": 1.0, "arrival": 0.002}],
                "steps": {"count": 10, "dt": 0.01}
            }
        ]),
    );
    let (log, lines) = kept_log(false);
    let (results, _) = run_with_log(&model, log);
    let summary = |case: &str| {
        results
            .notes
            .iter()
            .find(|l| l.starts_with(&format!("history case {case}: direct linear")))
            .expect("the summary line")
            .clone()
    };
    let half = summary("HALF");
    assert_eq!(count_before(&half, " substeps"), 16_000, "{half}");
    assert_eq!(count_before(&half, " factorization(s)"), 1, "{half}");
    let lines = lines.lock().unwrap();
    assert!(
        lines
            .iter()
            .any(|l| l == "  factorizations by reason: 1 (start 1)"),
        "{lines:?}"
    );
    // Knots at 0.002 + 0.005 j: spans of 0.002, 0.005 and 0.003 s in turn, each a new size.
    let shifted = summary("SHIFTED");
    assert_eq!(count_before(&shifted, " substeps"), 30, "{shifted}");
    assert_eq!(count_before(&shifted, " factorization(s)"), 30, "{shifted}");
}
