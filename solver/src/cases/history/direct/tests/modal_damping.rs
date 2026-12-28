use super::*;

#[test]
fn dense_ldlt_and_woodbury_match_direct_solve() {
    // 3x3 symmetric positive definite test for dense_ldlt.
    let a = [4.0, 1.0, -1.0, 1.0, 3.0, 0.5, -1.0, 0.5, 5.0];
    let (l, d) = dense_ldlt(&a, 3).unwrap();
    let b_orig = [1.0, -2.0, 3.0];
    let mut x = b_orig;
    dense_ldlt_solve(&l, &d, &mut x);
    for i in 0..3 {
        let ax: f64 = (0..3).map(|j| a[i * 3 + j] * x[j]).sum();
        assert!((ax - b_orig[i]).abs() <= 1e-14);
    }
}

#[test]
fn woodbury_iterative_fallback_matches_direct_woodbury() {
    use crate::cases::modal;
    use crate::prepare::prepare;
    use crate::run::setup::Setup;
    use crate::timing::Clock;

    // 2-story shear building with 5% modal damping: direct Woodbury vs iterative fallback (memory_limit = 0).
    let model = Model::from_json(
        &json!({
            "version": 5,
            "materials": [{"id": "S", "E": 200_000_000.0, "nu": 0.3, "weight": 0.0}],
            "sections": [{"id": "C", "A": 10.0, "I22": 2e-4, "I33": 2e-4, "J": 1e-4}],
            "nodes": [{"id": "n0", "z": 0.0}, {"id": "n1", "z": 3.0}, {"id": "n2", "z": 6.0}],
            "frames": [
                {"id": "c1", "type": "frame", "nodes": ["n0", "n1"], "material": "S", "section": "C"},
                {"id": "c2", "type": "frame", "nodes": ["n1", "n2"], "material": "S", "section": "C"}
            ],
            "supports": [
                {"node": "n0", "fix": "fixed"},
                {"node": "n1", "fix": ["uy", "uz", "rx", "ry", "rz"]},
                {"node": "n2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
            ],
            "masses": [{"node": "n1", "ux": 50.0}, {"node": "n2", "ux": 40.0}],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
            "modal": {"id": "M", "modes": 2},
            "load_cases": [],
            "time_functions": [{"id": "P", "points": [[0.0, 0.0], [0.05, 2.0], [0.10, 0.0], [1.0, 0.0]]}],
            "history_cases": [{
                "id": "D",
                "type": "direct",
                "nonlinear": false,
                "modal": "M",
                "loads": [{"dir": "X", "function": "P", "scale": 1.0}],
                "steps": {"count": 50, "dt": 0.01},
                "damping": {"modal": {"ratio": 0.05}}
            }]
        })
        .to_string(),
    )
    .unwrap();

    let (prepared, _) = prepare(&model).unwrap();
    let mut clock = Clock::new();
    let mut notes = Vec::new();
    let options = crate::RunOptions::from_setters();
    let mut setup = Setup::build(&prepared, &mut notes, &mut clock, &options, None).unwrap();
    let mut run_state = crate::later::RunState::default();
    let mut system = setup
        .stiffness
        .factorize(&mut setup.structure, &mut run_state, &mut notes, &mut clock)
        .unwrap();
    let runs = modal::run_selected(
        &setup.structure,
        &mut system,
        setup.inactive,
        &|_| true,
        &mut None,
        &mut notes,
        &mut clock,
    )
    .unwrap();
    let modal_res = runs[0].results.as_ref().unwrap();
    let case = &prepared.history_cases[0];
    let masses = direct_masses(&setup.structure, case).unwrap();
    let (sources, _) = build_sources(&setup.structure, case, &masses, setup.inactive, "D").unwrap();

    let (mut direct_wb, _) = build_linear_direct(
        &setup.structure,
        &setup.stiffness.blocks,
        None,
        case,
        &masses,
        Some(modal_res),
        64 * 1024 * 1024,
        setup.structure.resources,
        "D",
    )
    .unwrap();
    let (mut iter_wb, _) = build_linear_direct(
        &setup.structure,
        &setup.stiffness.blocks,
        None,
        case,
        &masses,
        Some(modal_res),
        0,
        setup.structure.resources,
        "D",
    )
    .unwrap();
    let mut st_d = LinearState::rest(setup.structure.map.n_eq);
    let mut st_i = LinearState::rest(setup.structure.map.n_eq);
    let mut max_diff = 0.0f64;
    for k in 0..50 {
        let t0 = k as f64 * 0.01;
        let t1 = (k + 1) as f64 * 0.01;
        let q0 = eval_load(&sources, setup.structure.map.n_eq, t0, k == 0);
        let q1 = eval_load(&sources, setup.structure.map.n_eq, t1, false);
        direct_wb.advance(0.01, &q0, &q1, &mut st_d, "D").unwrap();
        iter_wb.advance(0.01, &q0, &q1, &mut st_i, "D").unwrap();
        for (a, b) in st_d.u.iter().zip(&st_i.u) {
            max_diff = max_diff.max((a - b).abs());
        }
    }
    assert!(
        max_diff <= 1e-13,
        "woodbury direct vs iterative diff = {max_diff:.3e}"
    );
    assert_eq!(direct_wb.factorizations, 1);
    assert_eq!(direct_wb.solves, 50);
}

#[test]
fn woodbury_iterative_fallback_errors_when_not_converged() {
    use crate::cases::modal;
    use crate::prepare::prepare;
    use crate::run::setup::Setup;
    use crate::timing::Clock;

    // SDOF column (omega ~ 5.57 rad/s) with modal damping ratio 1.5 and dt = 0.35 s:
    // contraction factor 4 zeta omega h / (4 + (omega h)^2) ~ 1.5 > 1, so the unbalance
    // fixed-point iteration does not converge and must stop with an error naming the case.
    let model = Model::from_json(
        &json!({
            "version": 5,
            "materials": [{"id": "C", "E": 25_000_000.0, "nu": 0.2, "weight": 0.0}],
            "sections": [{"id": "S", "A": 0.04, "I22": 0.2_f64.powi(4) / 12.0,
                          "I33": 0.2_f64.powi(4) / 12.0, "J": 0.0001}],
            "nodes": [{"id": "base", "z": 0.0}, {"id": "roof", "z": 4.0}],
            "frames": [{"id": "col", "type": "frame", "nodes": ["base", "roof"], "material": "C", "section": "S"}],
            "supports": [
                {"node": "base", "fix": "fixed"},
                {"node": "roof", "fix": ["uy", "uz", "rx", "ry", "rz"]}
            ],
            "masses": [{"node": "roof", "ux": 20.0}],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
            "modal": {"id": "M", "modes": 1},
            "load_cases": [],
            "time_functions": [{"id": "P", "points": [[0.0, 0.0], [0.35, 2.0], [0.70, 0.0]]}],
            "history_cases": [{
                "id": "BIG_ZETA",
                "type": "direct",
                "nonlinear": false,
                "modal": "M",
                "loads": [{"dir": "X", "function": "P", "scale": 1.0}],
                "steps": {"count": 2, "dt": 0.35},
                "damping": {"modal": {"ratio": 1.5}}
            }]
        })
        .to_string(),
    )
    .unwrap();

    let (prepared, _) = prepare(&model).unwrap();
    let mut clock = Clock::new();
    let mut notes = Vec::new();
    let options = crate::RunOptions::from_setters();
    let mut setup = Setup::build(&prepared, &mut notes, &mut clock, &options, None).unwrap();
    let mut run_state = crate::later::RunState::default();
    let mut system = setup
        .stiffness
        .factorize(&mut setup.structure, &mut run_state, &mut notes, &mut clock)
        .unwrap();
    let runs = modal::run_selected(
        &setup.structure,
        &mut system,
        setup.inactive,
        &|_| true,
        &mut None,
        &mut notes,
        &mut clock,
    )
    .unwrap();
    let modal_res = runs[0].results.as_ref().unwrap();
    let case = &prepared.history_cases[0];
    let masses = direct_masses(&setup.structure, case).unwrap();
    let what = format!("history case {}", case.id);
    let (sources, _) =
        build_sources(&setup.structure, case, &masses, setup.inactive, &what).unwrap();
    let (mut iter_wb, _) = build_linear_direct(
        &setup.structure,
        &setup.stiffness.blocks,
        None,
        case,
        &masses,
        Some(modal_res),
        0,
        setup.structure.resources,
        &what,
    )
    .unwrap();
    let mut st = LinearState::rest(setup.structure.map.n_eq);
    let q0 = eval_load(&sources, setup.structure.map.n_eq, 0.0, true);
    let q1 = eval_load(&sources, setup.structure.map.n_eq, 0.35, false);
    let err = iter_wb
        .advance(0.35, &q0, &q1, &mut st, &what)
        .expect_err("zeta = 1.5 must fail to converge in iterative fallback");
    let msg = err.to_string();
    assert!(
        msg.contains("history case BIG_ZETA")
            && (msg.contains("did not converge") || msg.contains("diverged")),
        "unexpected error: {msg}"
    );
}
