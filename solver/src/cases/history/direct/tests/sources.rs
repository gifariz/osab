use super::*;

#[test]
fn nonzero_record_start_kinematics_match_exact_zero_start() {
    // Guided 4 m bare column (200 mm square, E = 25e6 kN/m2, nu = 0.2), its roof mass 20 kN s2/m.
    // Shear area chosen for the column's lateral stiffness k_f (kN/m).
    let e = 25_000_000.0_f64;
    let nu = 0.2_f64;
    let g = e / (2.0 * (1.0 + nu));
    let l = 4.0_f64;
    let i_sec = 0.2_f64.powi(4) / 12.0;
    let k_f_ref = 620.5321683876093_f64;
    let a_s = l / (g * (1.0 / k_f_ref - l.powi(3) / (12.0 * e * i_sec)));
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
            "time_functions": [{
                "id": "STEP1",
                "points": [[0.0, 1.0], [0.10, 1.0], [0.11, 0.0], [1.0, 0.0]]
            }],
            "history_cases": [{
                "id": "LIN",
                "type": "direct",
                "nonlinear": false,
                "loads": [{"dir": "X", "function": "STEP1", "scale": 1.0}],
                "steps": {"count": 100, "dt": 0.01},
                "integration": {"method": "newmark"}
            }]
        })
        .to_string(),
    )
    .unwrap();

    let (samples, _energy, _notes) = run_linear_kinematics(&model, "LIN").unwrap();
    assert_eq!(samples.len(), 101);
    // Node 1 is roof, DOF 0 is UX.
    let s0 = &samples[0];
    assert_eq!(s0.time, 0.0);
    assert_eq!(s0.u[6], 0.0);
    assert_eq!(s0.v[6], 0.0);
    assert_eq!(s0.a_rel[6], 0.0);
    assert!(
        (s0.a_abs[6] - 1.0).abs() <= 1e-15,
        "t=0 a_abs={}",
        s0.a_abs[6]
    );

    // Hand zero-start values at t = 0.01 s:
    let s1 = &samples[1];
    assert!((s1.time - 0.01).abs() <= 1e-15);
    let u1_ref = -2.49806233994928e-05;
    let v1_ref = -0.0049961246798985596;
    let ar1_ref = -0.9992249359797118;
    let aa1_ref = 0.0007750640202880759;
    assert!(
        (s1.u[6] - u1_ref).abs() <= 1e-12 * u1_ref.abs(),
        "u1={} vs {u1_ref}",
        s1.u[6]
    );
    assert!(
        (s1.v[6] - v1_ref).abs() <= 1e-12 * v1_ref.abs(),
        "v1={} vs {v1_ref}",
        s1.v[6]
    );
    assert!(
        (s1.a_rel[6] - ar1_ref).abs() <= 1e-12 * ar1_ref.abs(),
        "a_rel1={} vs {ar1_ref}",
        s1.a_rel[6]
    );
    assert!(
        (s1.a_abs[6] - aa1_ref).abs() <= 1e-12 * aa1_ref.abs(),
        "a_abs1={} vs {aa1_ref}",
        s1.a_abs[6]
    );
}
