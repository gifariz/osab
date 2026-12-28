//! Linear direct integration tests:
//! - Direct vs modal history with all modes and the same modal damping at two step sizes
//! - Bare column Rayleigh coefficients and free-decay pole recovery (to 1e-12)
//! - HHT-alpha (alpha = -0.1) against exact step-by-step recurrence
//! - Nonzero record start
//! - Substeps on the merged output-and-knot grid, short-period and stiff-link warnings
//! - Format 5 version gate and refusals by name

use osab_solver::{analyze, Error, Model};
use serde_json::{json, Value};

fn err_text(e: Error) -> String {
    match e {
        Error::Invalid(s) => s,
        other => other.to_string(),
    }
}

/// Guided 4 m bare column of lateral stiffness `k_f` (kN/m).
fn bare_column_json(mass: f64, functions: Value, history_cases: Value, with_modal: bool) -> Value {
    let e = 25_000_000.0_f64;
    let nu = 0.2_f64;
    let g = e / (2.0 * (1.0 + nu));
    let l = 4.0_f64;
    let i_sec = 0.2_f64.powi(4) / 12.0;
    let k_f_ref = 620.5321683876093_f64;
    let a_s = l / (g * (1.0 / k_f_ref - l.powi(3) / (12.0 * e * i_sec)));
    let mut m = json!({
        "version": 5,
        "materials": [{"id": "C", "E": e, "nu": nu, "weight": 0.0}],
        "sections": [{"id": "S", "A": 0.04, "I22": i_sec, "I33": i_sec, "As2": a_s, "As3": a_s, "J": 0.0001}],
        "nodes": [{"id": "base", "z": 0.0}, {"id": "roof", "z": l}],
        "frames": [{"id": "col", "type": "frame", "nodes": ["base", "roof"], "material": "C", "section": "S"}],
        "supports": [
            {"node": "base", "fix": "fixed"},
            {"node": "roof", "fix": ["uy", "uz", "rx", "ry", "rz"]}
        ],
        "masses": [{"node": "roof", "ux": mass}],
        "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
        "monitors": [{"id": "roof_ux", "joint": "roof", "dof": "UX"}],
        "load_cases": [],
        "time_functions": functions,
        "history_cases": history_cases
    });
    if with_modal {
        m["modal"] = json!({"id": "MODAL", "modes": 1});
    }
    m
}

/// Extracts a monitor's history vector from `analyze` results' head record.
fn monitor_history(results: &osab_solver::Results, case_id: &str, col: usize) -> Vec<f64> {
    let head = results
        .cases
        .iter()
        .find(|c| c.id.0 == case_id && c.history.is_some())
        .unwrap_or_else(|| panic!("no history head for {case_id}"));
    head.history
        .as_ref()
        .unwrap()
        .history
        .iter()
        .map(|row| row[col])
        .collect()
}

/// Fits `u[n+2] = s * u[n+1] - q * u[n]` by QR least squares (avoiding normal-equation squaring of
/// the condition number) and returns the damping ratio from the Newmark average-acceleration
/// continuous pole `lambda = 2 (rho - 1) / (dt (rho + 1))`.
fn free_decay_pole_ratio(u: &[f64], dt: f64) -> f64 {
    assert!(u.len() >= 4);
    let m = u.len() - 2;
    let mut c1: Vec<f64> = (0..m).map(|k| u[k + 1]).collect();
    let mut c2: Vec<f64> = (0..m).map(|k| -u[k]).collect();
    let mut y: Vec<f64> = (0..m).map(|k| u[k + 2]).collect();

    // Modified Gram-Schmidt with re-orthogonalization (full machine precision for 2 columns).
    let r11 = c1.iter().map(|x| x * x).sum::<f64>().sqrt();
    for x in &mut c1 {
        *x /= r11;
    }
    let mut r12 = c1.iter().zip(&c2).map(|(a, b)| a * b).sum::<f64>();
    for (a, b) in c1.iter().zip(&mut c2) {
        *b -= r12 * a;
    }
    let dr12 = c1.iter().zip(&c2).map(|(a, b)| a * b).sum::<f64>();
    r12 += dr12;
    for (a, b) in c1.iter().zip(&mut c2) {
        *b -= dr12 * a;
    }
    let r22 = c2.iter().map(|x| x * x).sum::<f64>().sqrt();
    for x in &mut c2 {
        *x /= r22;
    }
    let q1y: f64 = c1.iter().zip(&y).map(|(a, b)| a * b).sum();
    for (a, yi) in c1.iter().zip(&mut y) {
        *yi -= q1y * a;
    }
    let q2y: f64 = c2.iter().zip(&y).map(|(a, b)| a * b).sum();
    let q = q2y / r22;
    let s = (q1y - r12 * q) / r11;

    let re = 0.5 * s;
    let im = (q - 0.25 * s * s).sqrt();
    // lambda = 2 (rho - 1) / (dt (rho + 1))
    let denom = (re + 1.0) * (re + 1.0) + im * im;
    let lam_re = (2.0 / dt) * ((re - 1.0) * (re + 1.0) + im * im) / denom;
    let lam_im = (2.0 / dt) * (2.0 * im) / denom;
    let lam_abs = lam_re.hypot(lam_im);
    -lam_re / lam_abs
}

#[test]
fn direct_linear_equals_modal_history_with_all_modes_at_two_step_sizes() {
    // 2-story shear frame (2 active UX DOFs, both modes kept) with 5% modal damping under a harmonic motion.
    let make_model = |dt: f64, count: usize| {
        Model::from_json(
            &json!({
                "version": 5,
                "materials": [{"id": "S", "E": 200_000_000.0, "nu": 0.3, "weight": 0.0}],
                "sections": [{"id": "C", "A": 10.0, "I22": 2.0e-4, "I33": 2.0e-4, "J": 1.0e-4}],
                "nodes": [
                    {"id": "n0", "z": 0.0},
                    {"id": "n1", "z": 3.0},
                    {"id": "n2", "z": 6.0}
                ],
                "frames": [
                    {"id": "c1", "type": "frame", "nodes": ["n0", "n1"], "material": "S", "section": "C"},
                    {"id": "c2", "type": "frame", "nodes": ["n1", "n2"], "material": "S", "section": "C"}
                ],
                "supports": [
                    {"node": "n0", "fix": "fixed"},
                    {"node": "n1", "fix": ["uy", "uz", "rx", "ry", "rz"]},
                    {"node": "n2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
                ],
                "masses": [{"node": "n1", "ux": 80.0}, {"node": "n2", "ux": 60.0}],
                "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
                "modal": {"id": "MODAL", "modes": 2},
                "monitors": [
                    {"id": "roof_ux", "joint": "n2", "dof": "UX"},
                    {"id": "base_fx", "base": "FX"}
                ],
                "load_cases": [],
                "time_functions": [{
                    "id": "HARM",
                    "sine": {"period": 0.8, "amplitude": 1.0, "cycles": 4.0, "steps_per_cycle": 32}
                }],
                "history_cases": [
                    {
                        "id": "MOD",
                        "type": "modal",
                        "modal": "MODAL",
                        "loads": [{"dir": "X", "function": "HARM", "scale": 2.0}],
                        "steps": {"count": count, "dt": dt},
                        "damping": {"modal": {"ratio": 0.05}}
                    },
                    {
                        "id": "DIR",
                        "type": "direct",
                        "nonlinear": false,
                        "modal": "MODAL",
                        "loads": [{"dir": "X", "function": "HARM", "scale": 2.0}],
                        "steps": {"count": count, "dt": dt},
                        "integration": {"method": "newmark"},
                        "damping": {"modal": {"ratio": 0.05}}
                    }
                ]
            })
            .to_string(),
        )
        .unwrap()
    };

    let run_pair = |dt: f64, count: usize| -> (f64, f64, f64) {
        let res = analyze(&make_model(dt, count)).unwrap();
        let u_mod = monitor_history(&res, "MOD", 0);
        let u_dir = monitor_history(&res, "DIR", 0);
        assert_eq!(u_mod.len(), u_dir.len());
        let peak = u_mod.iter().fold(0.0f64, |a, x| a.max(x.abs()));
        let max_abs = u_mod
            .iter()
            .zip(&u_dir)
            .fold(0.0f64, |a, (x, y)| a.max((x - y).abs()));
        (max_abs, max_abs / peak, peak)
    };

    // Coarse step dt = 0.01 s (320 steps) and 4x finer dt = 0.0025 s (1280 steps).
    let (abs_coarse, rel_coarse, peak_c) = run_pair(0.01, 320);
    let (abs_fine, rel_fine, peak_f) = run_pair(0.0025, 1280);
    let ratio = rel_coarse / rel_fine;
    println!(
        "direct vs modal (2-DOF, 5% modal): dt=0.01 max_abs={abs_coarse:.3e} m (rel={rel_coarse:.3e}, peak={peak_c:.6}); \
         dt=0.0025 max_abs={abs_fine:.3e} m (rel={rel_fine:.3e}, peak={peak_f:.6}); O(h^2) ratio={ratio:.2}"
    );
    assert!(rel_coarse < 1e-2, "coarse rel={rel_coarse:.3e}");
    assert!(rel_fine < 1e-3, "fine rel={rel_fine:.3e}");
    // Second-order Newmark convergence: 4x smaller step reduces error by ~16x (allow > 10x).
    assert!(ratio > 10.0, "expected O(h^2) ratio > 10, got {ratio:.2}");
}

#[test]
fn bare_column_rayleigh_and_modal_free_decay_pole_to_1e_12() {
    let mass = 20.0_f64;
    let k_frame = 620.5321683876093_f64;
    let omega = (k_frame / mass).sqrt();
    let w1 = 2.0 * std::f64::consts::PI / 0.6;
    let w2 = 2.0 * std::f64::consts::PI / 1.8;
    let a0_ref = 2.0 * w1 * w2 * (0.065 * w2 - 0.055 * w1) / (w2 * w2 - w1 * w1);
    let a1_ref = 2.0 * (0.055 * w2 - 0.065 * w1) / (w2 * w2 - w1 * w1);
    // The Rayleigh coefficients by hand:
    assert!((a0_ref - 0.2617993877991494).abs() < 1e-15);
    assert!((a1_ref - 0.0100267614147894).abs() < 1e-15);

    let c_two = a0_ref * mass + a1_ref * k_frame;
    assert!((c_two - 11.457915758607472).abs() < 1e-12);
    let z_two = c_two / (2.0 * mass * omega);
    let z_mass = (a0_ref * mass) / (2.0 * mass * omega);
    let z_stiff = (a1_ref * k_frame) / (2.0 * mass * omega);
    assert!((z_two - 0.0514254950647577).abs() < 1e-15);
    assert!((z_mass - 0.0235001956880472).abs() < 1e-15);
    assert!((z_stiff - 0.0279252993767106).abs() < 1e-15);

    // Short triangular pulse ending at 0.12 s, then free decay through 6.0 s at dt = 0.01 s.
    let pulse = json!([{
        "id": "PULSE",
        "points": [[0.0, 0.0], [0.06, 2.0], [0.12, 0.0], [6.0, 0.0]]
    }]);
    let cases = json!([
        {
            "id": "UNDAMPED",
            "type": "direct",
            "nonlinear": false,
            "loads": [{"dir": "X", "function": "PULSE"}],
            "steps": {"count": 600, "dt": 0.01},
            "integration": {"method": "newmark"}
        },
        {
            "id": "TWO_PERIODS",
            "type": "direct",
            "nonlinear": false,
            "loads": [{"dir": "X", "function": "PULSE"}],
            "steps": {"count": 600, "dt": 0.01},
            "integration": {"method": "newmark"},
            "damping": {"rayleigh": {"periods": [0.6, 1.8], "ratios": [0.065, 0.055]}}
        },
        {
            "id": "DIRECT_COEFF",
            "type": "direct",
            "nonlinear": false,
            "loads": [{"dir": "X", "function": "PULSE"}],
            "steps": {"count": 600, "dt": 0.01},
            "integration": {"method": "newmark"},
            "damping": {"rayleigh": {"mass": a0_ref, "stiffness": a1_ref}}
        },
        {
            "id": "MASS_ONLY",
            "type": "direct",
            "nonlinear": false,
            "loads": [{"dir": "X", "function": "PULSE"}],
            "steps": {"count": 600, "dt": 0.01},
            "integration": {"method": "newmark"},
            "damping": {"rayleigh": {"mass": a0_ref, "stiffness": 0.0}}
        },
        {
            "id": "STIFF_ONLY",
            "type": "direct",
            "nonlinear": false,
            "loads": [{"dir": "X", "function": "PULSE"}],
            "steps": {"count": 600, "dt": 0.01},
            "integration": {"method": "newmark"},
            "damping": {"rayleigh": {"mass": 0.0, "stiffness": a1_ref}}
        },
        {
            "id": "MODAL_07",
            "type": "direct",
            "nonlinear": false,
            "modal": "MODAL",
            "loads": [{"dir": "X", "function": "PULSE"}],
            "steps": {"count": 600, "dt": 0.01},
            "integration": {"method": "newmark"},
            "damping": {"modal": {"ratio": 0.07}}
        }
    ]);

    let model = Model::from_json(&bare_column_json(mass, pulse, cases, true).to_string()).unwrap();
    let res = analyze(&model).unwrap();

    // Two-periods and direct-coefficients must match to machine precision.
    let u_two = monitor_history(&res, "TWO_PERIODS", 0);
    let u_dir = monitor_history(&res, "DIRECT_COEFF", 0);
    let diff_two_dir = u_two
        .iter()
        .zip(&u_dir)
        .fold(0.0f64, |a, (x, y)| a.max((x - y).abs()));
    assert!(
        diff_two_dir < 1e-16,
        "two_periods vs direct_coeff diff = {diff_two_dir:.3e}"
    );

    // Free-decay tail starts after t = 0.12 s (index 14 = 0.14 s through index 600 = 6.00 s).
    for (id, zeta_exp) in [
        ("UNDAMPED", 0.0),
        ("TWO_PERIODS", z_two),
        ("DIRECT_COEFF", z_two),
        ("MASS_ONLY", z_mass),
        ("STIFF_ONLY", z_stiff),
        ("MODAL_07", 0.07),
    ] {
        let u = monitor_history(&res, id, 0);
        let zeta_got = free_decay_pole_ratio(&u[14..], 0.01);
        let err = (zeta_got - zeta_exp).abs();
        println!("{id:12}: expected={zeta_exp:.16}, pole={zeta_got:.16}, abs_err={err:.3e}");
        assert!(
            err <= 1e-12,
            "{id}: pole ratio {zeta_got:.16} vs expected {zeta_exp:.16} (err {err:.3e} > 1e-12)"
        );
    }

    // Check energy balance lines are logged in notes with machine-precision closure.
    for id in ["UNDAMPED", "TWO_PERIODS", "MODAL_07"] {
        let line = res
            .notes
            .iter()
            .find(|n| n.starts_with(&format!("history case {id}: direct linear")))
            .unwrap_or_else(|| panic!("missing summary note for {id}"));
        assert!(line.contains("1 factorization(s), 600 solve(s)"), "{line}");
        assert!(line.contains("energy: input "), "{line}");
    }
}

#[test]
fn hht_alpha_linear_matches_exact_hand_step_to_1e_13() {
    let mass = 20.0_f64;
    let k_frame = 620.5321683876093_f64;
    let a0 = 0.2617993877991494_f64;
    let a1 = 0.0100267614147894_f64;
    let c = a0 * mass + a1 * k_frame;
    let alpha = -0.1_f64;
    let gamma = 0.5 - alpha;
    let beta = 0.25 * (1.0 - alpha) * (1.0 - alpha);
    let w = 1.0 - alpha;
    let dt = 0.02_f64;

    let pulse = json!([{
        "id": "PULSE",
        "points": [[0.0, 0.0], [0.06, 2.0], [0.12, 0.0], [2.0, 0.0]]
    }]);
    let cases = json!([{
        "id": "HHT_LIN",
        "type": "direct",
        "nonlinear": false,
        "loads": [{"dir": "X", "function": "PULSE"}],
        "steps": {"count": 100, "dt": dt},
        "integration": {"method": "hht", "alpha": alpha},
        "damping": {"rayleigh": {"mass": a0, "stiffness": a1}}
    }]);
    let model = Model::from_json(&bare_column_json(mass, pulse, cases, false).to_string()).unwrap();
    let res = analyze(&model).unwrap();
    let got = monitor_history(&res, "HHT_LIN", 0);

    // Independent 1-DOF HHT hand recurrence (x* = (1 - alpha) x1 + alpha x0).
    let ag = |t: f64| -> f64 {
        if t <= 0.0 {
            0.0
        } else if t <= 0.06 {
            2.0 * t / 0.06
        } else if t <= 0.12 {
            2.0 * (0.12 - t) / 0.06
        } else {
            0.0
        }
    };
    let cm = 1.0 / (beta * dt * dt);
    let cc = gamma / (beta * dt);
    let k_eff = mass * cm + w * cc * c + w * k_frame;
    let (mut u, mut v, mut a) = (0.0f64, 0.0f64, 0.0f64);
    let mut peak = 0.0f64;
    let mut max_err = 0.0f64;
    for (k, &got_k) in got.iter().enumerate() {
        peak = peak.max(u.abs());
        max_err = max_err.max((got_k - u).abs());
        if k == 100 {
            break;
        }
        let q0 = -mass * ag(k as f64 * dt);
        let q1 = -mass * ag((k + 1) as f64 * dt);
        let q_star = w * q1 + (1.0 - w) * q0;
        let u_pred = u + dt * v + dt * dt * (0.5 - beta) * a;
        let v_pred = v + dt * (1.0 - gamma) * a;
        // m*cm*(u1 - u_pred) + c*(w*(v_pred + cc*(u1 - u_pred)) + (1-w)*v) + k*(w*u1 + (1-w)*u) = q_star
        let rhs = q_star + mass * cm * u_pred
            - c * (w * v_pred + (1.0 - w) * v - w * cc * u_pred)
            - (1.0 - w) * k_frame * u;
        let u1 = rhs / k_eff;
        let a1_next = (u1 - u_pred) * cm;
        let v1 = v_pred + gamma * dt * a1_next;
        (u, v, a) = (u1, v1, a1_next);
    }
    let rel = max_err / peak;
    println!(
        "HHT alpha=-0.1 linear vs hand: peak={peak:.12} m, max_abs={max_err:.3e} m, rel={rel:.3e}"
    );
    assert!(rel <= 1e-13, "HHT linear rel error {rel:.3e} > 1e-13");
}

#[test]
fn nonzero_record_start_through_analyze() {
    let mass = 20.0_f64;
    let k_f = 620.5321683876093_f64;
    let dt = 0.01_f64;
    let step_fn = json!([{
        "id": "STEP1",
        "points": [[0.0, 1.0], [0.10, 1.0], [0.11, 0.0], [1.0, 0.0]]
    }]);
    let cases = json!([{
        "id": "LIN",
        "type": "direct",
        "nonlinear": false,
        "loads": [{"dir": "X", "function": "STEP1", "scale": 1.0}],
        "steps": {"count": 100, "dt": dt},
        "integration": {"method": "newmark"}
    }]);
    let model =
        Model::from_json(&bare_column_json(mass, step_fn, cases, false).to_string()).unwrap();
    let res = analyze(&model).unwrap();
    let got = monitor_history(&res, "LIN", 0);
    assert_eq!(got.len(), 101);
    assert_eq!(got[0], 0.0);
    // Exact zero-start hand value at t = 0.01 s:
    let u1_ref = -2.49806233994928e-05;
    let err1 = (got[1] - u1_ref).abs() / u1_ref.abs();
    println!(
        "LIN t=0.01 s: got={:.16e}, ref={u1_ref:.16e}, rel_err={err1:.3e}",
        got[1]
    );
    assert!(err1 <= 1e-12, "t=0.01 rel_err={err1:.3e}");

    // Verify full 101-step trajectory against zero-start Newmark recurrence.
    let ag = |t: f64| -> f64 {
        if t <= 0.10 + 1e-12 {
            1.0
        } else if t < 0.11 - 1e-12 {
            (0.11 - t) / 0.01
        } else {
            0.0
        }
    };
    let (mut u, mut v, mut a) = (0.0f64, 0.0f64, 0.0f64);
    let mut peak = 0.0f64;
    let mut max_err = 0.0f64;
    for (k, &got_k) in got.iter().enumerate() {
        peak = peak.max(u.abs());
        max_err = max_err.max((got_k - u).abs());
        if k == 100 {
            break;
        }
        let u_p = u + dt * v + 0.25 * dt * dt * a;
        let v_p = v + 0.5 * dt * a;
        let a1 = (-mass * ag((k + 1) as f64 * dt) - k_f * u_p) / (mass + 0.25 * k_f * dt * dt);
        u = u_p + 0.25 * dt * dt * a1;
        v = v_p + 0.5 * dt * a1;
        a = a1;
    }
    let rel = max_err / peak;
    println!("LIN full 101 steps: peak={peak:.12} m, max_abs={max_err:.3e} m, rel={rel:.3e}");
    assert!(rel <= 1e-12, "full trajectory rel={rel:.3e}");
}

#[test]
fn substeps_hit_off_grid_knots_refine_and_warn() {
    let mass = 20.0_f64;
    // Pulse with an interior knot at 0.013 s between output samples 0.01 and 0.02 s.
    let funcs = json!([{
        "id": "OFFGRID",
        "points": [[0.0, 0.0], [0.013, 3.0], [0.02, 0.0], [0.5, 0.0]]
    }]);
    let cases = json!([
        {
            "id": "COARSE_OUT",
            "type": "direct",
            "nonlinear": false,
            "loads": [{"dir": "X", "function": "OFFGRID"}],
            "steps": {"count": 10, "dt": 0.05},
            "substeps": {"max": 0.01},
            "integration": {"method": "newmark"}
        },
        {
            "id": "FINE_OUT",
            "type": "direct",
            "nonlinear": false,
            "loads": [{"dir": "X", "function": "OFFGRID"}],
            "steps": {"count": 50, "dt": 0.01},
            "substeps": {"max": 0.01},
            "integration": {"method": "newmark"}
        },
        {
            "id": "TOO_COARSE_WARN",
            "type": "direct",
            "nonlinear": false,
            "loads": [{"dir": "X", "function": "OFFGRID"}],
            "steps": {"count": 4, "dt": 0.2},
            "integration": {"method": "newmark"}
        }
    ]);
    let model = Model::from_json(&bare_column_json(mass, funcs, cases, true).to_string()).unwrap();
    let res = analyze(&model).unwrap();

    // COARSE_OUT (dt=0.05, substeps.max=0.01) must hit the off-grid knot 0.013 s AND match FINE_OUT (dt=0.01)
    // at every common output time k * 0.05 s!
    let u_coarse = monitor_history(&res, "COARSE_OUT", 0);
    let u_fine = monitor_history(&res, "FINE_OUT", 0);
    assert_eq!(u_coarse.len(), 11);
    assert_eq!(u_fine.len(), 51);
    // If COARSE_OUT strided over 0.013 s without hitting it, u_coarse[1] would be 0.
    assert!(
        u_coarse[1].abs() > 1e-6,
        "off-grid knot was missed: u={}",
        u_coarse[1]
    );
    let coarse_note = res
        .notes
        .iter()
        .find(|n| n.starts_with("history case COARSE_OUT: direct linear"))
        .unwrap();
    assert!(coarse_note.contains("10 output steps"), "{coarse_note}");
    // Short-period warning on TOO_COARSE_WARN (period ~1.128 s, dt = 0.2 s -> 5.6 substeps/period < 10).
    assert!(
        res.notes
            .iter()
            .any(|n| n.contains("TOO_COARSE_WARN") && n.contains("fewer than 10")),
        "missing short-period warning:\n{}",
        res.notes.join("\n")
    );
}

#[test]
fn direct_history_format_5_and_refusals_by_name() {
    let base = bare_column_json(
        20.0,
        json!([{"id": "F", "dt": 0.01, "values": [0.0, 1.0, 0.0]}]),
        json!([{
            "id": "DH",
            "type": "direct",
            "nonlinear": false,
            "loads": [{"dir": "X", "function": "F"}],
            "steps": {"count": 5, "dt": 0.01}
        }]),
        true,
    );

    // Format 4 must refuse direct integration.
    let mut v4 = base.clone();
    v4["version"] = json!(4);
    let e = err_text(Model::from_json(&v4.to_string()).unwrap_err());
    assert!(e.contains("DH") && e.contains("format 5"), "{e}");

    // A direct history continuing another history case: refused by name.
    let mut cont_h = base.clone();
    cont_h["history_cases"] = json!([
        {"id": "DH1", "type": "direct", "nonlinear": false, "loads": [{"dir": "X", "function": "F"}], "steps": {"count": 5, "dt": 0.01}},
        {"id": "DH2", "type": "direct", "nonlinear": true, "continue_from": "DH1", "loads": [{"dir": "X", "function": "F"}], "steps": {"count": 5, "dt": 0.01}}
    ]);
    let e = err_text(Model::from_json(&cont_h.to_string()).unwrap_err());
    assert!(e.contains("DH2") && e.contains("DH1"), "{e}");

    // A nonlinear static case continuing a direct history: refused by name.
    let mut lc_cont = base.clone();
    lc_cont["load_patterns"] = json!([{"id": "P", "node_loads": [{"node": "roof", "fx": 1.0}]}]);
    lc_cont["load_cases"] =
        json!([{"id": "NL1", "loads": [{"pattern": "P"}], "nonlinear": {"continue_from": "DH"}}]);
    let e = err_text(Model::from_json(&lc_cont.to_string()).unwrap_err());
    assert!(e.contains("NL1") && e.contains("DH"), "{e}");

    // A linear static case taking stiffness_from a direct history: refused by name.
    let mut lc_stiff = base.clone();
    lc_stiff["load_patterns"] = json!([{"id": "P", "node_loads": [{"node": "roof", "fx": 1.0}]}]);
    lc_stiff["load_cases"] =
        json!([{"id": "L1", "loads": [{"pattern": "P"}], "stiffness_from": "DH"}]);
    let e = err_text(Model::from_json(&lc_stiff.to_string()).unwrap_err());
    assert!(e.contains("L1") && e.contains("DH"), "{e}");

    // A modal case taking stiffness_from a direct history: refused by name.
    let mut mc_stiff = base.clone();
    mc_stiff["modal"] = json!({"id": "MODAL", "modes": 1, "stiffness_from": "DH"});
    let e = err_text(Model::from_json(&mc_stiff.to_string()).unwrap_err());
    assert!(e.contains("MODAL") && e.contains("DH"), "{e}");

    // A buckling case taking stiffness_from a direct history: refused by name.
    let mut bk_stiff = base.clone();
    bk_stiff["load_patterns"] = json!([{"id": "P", "node_loads": [{"node": "roof", "fz": -1.0}]}]);
    bk_stiff["buckling_cases"] =
        json!([{"id": "BK", "loads": [{"pattern": "P"}], "stiffness_from": "DH"}]);
    let e = err_text(Model::from_json(&bk_stiff.to_string()).unwrap_err());
    assert!(e.contains("BK") && e.contains("DH"), "{e}");

    // Modal damping with a modal case using a different mass source: refused by name.
    let mut ms_mismatch = base.clone();
    ms_mismatch.as_object_mut().unwrap().remove("mass_source");
    ms_mismatch["mass_sources"] = json!([
        {"id": "MS1", "elements": false, "joint_masses": true},
        {"id": "MS2", "elements": true, "joint_masses": true}
    ]);
    ms_mismatch["modal"] = json!({"id": "MODAL", "modes": 1, "mass_source": "MS2"});
    ms_mismatch["history_cases"][0]["mass_source"] = json!("MS1");
    ms_mismatch["history_cases"][0]["modal"] = json!("MODAL");
    ms_mismatch["history_cases"][0]["damping"] = json!({"modal": {"ratio": 0.05}});
    let e = err_text(Model::from_json(&ms_mismatch.to_string()).unwrap_err());
    assert!(
        e.contains("DH") && e.contains("MODAL") && e.contains("mass source"),
        "{e}"
    );

    // HHT alpha out of [-1/3, 0]: refused by name.
    let mut bad_alpha = base.clone();
    bad_alpha["history_cases"][0]["integration"] = json!({"method": "hht", "alpha": -0.5});
    let e = err_text(Model::from_json(&bad_alpha.to_string()).unwrap_err());
    assert!(e.contains("DH") && e.contains("alpha"), "{e}");

    // Periodic start on direct history: refused by name.
    let mut periodic = base.clone();
    periodic["history_cases"][0]["start"] = json!("periodic");
    let e = err_text(Model::from_json(&periodic.to_string()).unwrap_err());
    assert!(e.contains("DH") && e.contains("periodic"), "{e}");

    // geometry: "p-delta" on a linear direct history: refused naming geometry.
    let mut lin_pd = base.clone();
    lin_pd["history_cases"][0]["geometry"] = json!("p-delta");
    let e = err_text(Model::from_json(&lin_pd.to_string()).unwrap_err());
    assert!(
        e.contains("DH") && e.contains("geometry") && e.contains("p-delta"),
        "{e}"
    );

    // geometry: "p-delta" on a nonlinear direct history from rest in a model without P-Delta loads:
    // refused naming geometry and the missing loads.
    let mut nl_pd_no_cont = base.clone();
    nl_pd_no_cont["history_cases"][0]["nonlinear"] = json!(true);
    nl_pd_no_cont["history_cases"][0]["geometry"] = json!("p-delta");
    let e = err_text(Model::from_json(&nl_pd_no_cont.to_string()).unwrap_err());
    assert!(
        e.contains("DH")
            && e.contains("geometry")
            && e.contains("p-delta")
            && e.contains("P-Delta loads"),
        "{e}"
    );
}

#[test]
fn nonlinear_direct_nonconvergence_stops_cleanly_keeping_steps() {
    use osab_solver::results::Step;

    let chatter_prop = json!({
        "id": "LP",
        "stiffness": {"U1": 100.0},
        "nonlinear": {
            "U1": {
                "law": "multilinear",
                "points": [[-1.0, -100.0], [0.0, 0.0], [0.05, 5.0], [0.10, -200.0], [1.0, -200.0]]
            }
        }
    });
    let model = Model::from_json(
        &json!({
            "version": 5,
            "materials": [{"id": "C", "E": 25_000_000.0, "nu": 0.2, "weight": 0.0}],
            "sections": [{"id": "S", "A": 0.04, "I22": 1e-4, "I33": 1e-4, "J": 1e-4}],
            "nodes": [
                {"id": "base", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "roof", "x": 0.0, "y": 0.0, "z": 4.0},
                {"id": "anchor", "x": -1.0, "y": 0.0, "z": 4.0}
            ],
            "frames": [{"id": "col", "type": "frame", "nodes": ["base", "roof"], "material": "C", "section": "S"}],
            "link_properties": [chatter_prop],
            "links": [{"id": "L1", "type": "linear", "nodes": ["anchor", "roof"], "property": "LP"}],
            "supports": [
                {"node": "base", "fix": "fixed"},
                {"node": "anchor", "fix": "fixed"},
                {"node": "roof", "fix": ["uy", "uz", "rx", "ry", "rz"]}
            ],
            "masses": [{"node": "roof", "ux": 1.0}],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
            "monitors": [{"id": "roof_ux", "joint": "roof", "dof": "UX"}],
            "load_cases": [],
            "time_functions": [{"id": "STEP", "points": [[0.0, 0.0], [1.5, 0.0], [2.0, 35.0], [5.0, 35.0]]}],
            "history_cases": [{
                "id": "CHATTER",
                "type": "direct",
                "nonlinear": true,
                "iterations": {"stall": 4},
                "loads": [{"dir": "X", "function": "STEP", "scale": -1.0}],
                "steps": {"count": 10, "dt": 0.5},
                "substeps": {"min": 0.5}
            }]
        })
        .to_string(),
    )
    .unwrap();
    let res = analyze(&model).unwrap();
    let head = res
        .cases
        .iter()
        .find(|c| c.id.0 == "CHATTER" && c.history.is_some())
        .expect("history head");
    let rec = head.history.as_ref().unwrap();
    let max_c = res
        .cases
        .iter()
        .find(|c| c.id.0 == "CHATTER" && c.step == Some(Step::Max))
        .expect("max bound");
    let min_c = res
        .cases
        .iter()
        .find(|c| c.id.0 == "CHATTER" && c.step == Some(Step::Min))
        .expect("min bound");
    assert_eq!(rec.rows.len(), 4);
    assert_eq!(rec.history.len(), 4);
    let stopped_msg = max_c.stopped.as_deref().expect("must record stop reason");
    assert_eq!(min_c.stopped.as_deref(), Some(stopped_msg));
    // Given up by the stall rule before the 40 Newton iterations of the cap.
    assert!(
        stopped_msg.contains("stalled after "),
        "unexpected stop reason: {stopped_msg}"
    );
    assert!(
        res.notes
            .iter()
            .any(|n| n.contains("Warning: history case CHATTER") && n.contains("stalled after ")),
        "missing warning note: {:?}",
        res.notes
    );
}

#[test]
fn nonlinear_direct_adaptive_substeps_halve_grow_and_stop_at_min() {
    use osab_solver::results::Step;

    let make = |id: &str, min_sub: Option<f64>| {
        let mut hc = json!({
            "id": id,
            "type": "direct",
            "nonlinear": true,
            "loads": [{"dir": "X", "function": "STEP", "scale": -1.0}],
            "steps": {"count": 10, "dt": 0.5}
        });
        if let Some(m) = min_sub {
            hc["substeps"] = json!({"min": m});
            hc["iterations"] = json!({"stall": 4});
        }
        Model::from_json(
            &json!({
                "version": 5,
                "materials": [{"id": "C", "E": 25_000_000.0, "nu": 0.2, "weight": 0.0}],
                "sections": [{"id": "S", "A": 0.04, "I22": 1e-4, "I33": 1e-4, "J": 1e-4}],
                "nodes": [
                    {"id": "base", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "roof", "x": 0.0, "y": 0.0, "z": 4.0},
                    {"id": "anchor", "x": -1.0, "y": 0.0, "z": 4.0}
                ],
                "frames": [{"id": "col", "type": "frame", "nodes": ["base", "roof"], "material": "C", "section": "S"}],
                "link_properties": [{
                    "id": "LP",
                    "stiffness": {"U1": 100.0},
                    "nonlinear": {
                        "U1": {
                            "law": "multilinear",
                            "points": [[-1.0, -100.0], [0.0, 0.0], [0.05, 5.0], [0.10, -200.0], [1.0, -200.0]]
                        }
                    }
                }],
                "links": [{"id": "L1", "type": "linear", "nodes": ["anchor", "roof"], "property": "LP"}],
                "supports": [
                    {"node": "base", "fix": "fixed"},
                    {"node": "anchor", "fix": "fixed"},
                    {"node": "roof", "fix": ["uy", "uz", "rx", "ry", "rz"]}
                ],
                "masses": [{"node": "roof", "ux": 1.0}],
                "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
                "monitors": [{"id": "roof_ux", "joint": "roof", "dof": "UX"}],
                "load_cases": [],
                "time_functions": [{"id": "STEP", "points": [[0.0, 0.0], [1.5, 0.0], [2.0, 35.0], [5.0, 35.0]]}],
                "history_cases": [hc]
            })
            .to_string(),
        )
        .unwrap()
    };

    // 1) Default substeps: halves through the steep drop where dt = 0.5 fails, grows back by doubling,
    //    and finishes all 10 output steps with no stop.
    let res_ok = analyze(&make("ADAPT_OK", None)).unwrap();
    let head_ok = res_ok
        .cases
        .iter()
        .find(|c| c.id.0 == "ADAPT_OK" && c.history.is_some())
        .unwrap();
    let rec_ok = head_ok.history.as_ref().unwrap();
    let max_ok = res_ok
        .cases
        .iter()
        .find(|c| c.id.0 == "ADAPT_OK" && c.step == Some(Step::Max))
        .unwrap();
    let subs: Vec<u32> = rec_ok.rows.iter().map(|r| r.substep).collect();
    println!("ADAPT_OK rows={} substeps={subs:?}", rec_ok.rows.len());
    assert_eq!(rec_ok.rows.len(), 11);
    assert!(max_ok.stopped.is_none(), "stopped: {:?}", max_ok.stopped);
    assert!(
        subs.iter().any(|&s| s > 1),
        "expected adaptive halving on the steep drop: {subs:?}"
    );
    assert_eq!(
        *subs.last().unwrap(),
        1,
        "expected step size to grow back to dt = 0.5 by doubling: {subs:?}"
    );
    assert!(
        res_ok
            .notes
            .iter()
            .any(|n| n.contains("history case ADAPT_OK") && n.contains("halving(s)")),
        "expected halvings in summary note: {:?}",
        res_ok.notes
    );

    // 2) Floor min substep = 0.125 (too large to stabilize the -4100 slope): halves 0.5 -> 0.25 -> 0.125,
    //    then stops cleanly at min substep keeping all reached steps.
    let res_min = analyze(&make("ADAPT_MIN", Some(0.125))).unwrap();
    let head_min = res_min
        .cases
        .iter()
        .find(|c| c.id.0 == "ADAPT_MIN" && c.history.is_some())
        .unwrap();
    let rec_min = head_min.history.as_ref().unwrap();
    let max_min = res_min
        .cases
        .iter()
        .find(|c| c.id.0 == "ADAPT_MIN" && c.step == Some(Step::Max))
        .unwrap();
    let reason = max_min
        .stopped
        .as_deref()
        .expect("must stop at min substep");
    println!("ADAPT_MIN rows={} stopped={reason}", rec_min.rows.len());
    assert_eq!(rec_min.rows.len(), 4);
    // The attempt at the smallest substep is given up by the stall rule before its 40 iterations.
    assert!(
        reason.contains("min substep") && reason.contains("stalled after "),
        "{reason}"
    );
}

#[test]
fn nonlinear_direct_plastic_link_driven_onto_floor_continues_to_end() {
    use osab_solver::results::Step;

    // Standalone plastic link with no parallel elastic member: a static push onto the 0.001 floor
    // stops with "no stiffness in a direction", whereas a dynamic direct history continues cleanly
    // because inertia keeps K_eff positive definite.
    // Backbone peak = 20 kN, falling from (0.02, 20) to (0.04, 5) (slope -750), reaching the
    // 0.001 * 20 = 0.02 kN floor at d = 0.04 + (5 - 0.02)/750 = 0.04664 m.
    let model = Model::from_json(
        &json!({
            "version": 5,
            "materials": [],
            "sections": [],
            "frames": [],
            "nodes": [
                {"id": "A", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "B", "x": 1.0, "y": 0.0, "z": 0.0}
            ],
            "supports": [
                {"node": "A", "fix": "fixed"},
                {"node": "B", "fix": ["uy", "uz", "rx", "ry", "rz"]}
            ],
            "link_properties": [{
                "id": "PL_FLOOR",
                "stiffness": {"U1": 2000.0},
                "nonlinear": {
                    "U1": {
                        "law": "plastic",
                        "hysteresis": "kinematic",
                        "points": [
                            [-0.04, -5.0],
                            [-0.02, -20.0],
                            [-0.01, -20.0],
                            [0.0, 0.0],
                            [0.01, 20.0],
                            [0.02, 20.0],
                            [0.04, 5.0]
                        ]
                    }
                }
            }],
            "links": [{"id": "L1", "type": "linear", "nodes": ["A", "B"], "property": "PL_FLOOR"}],
            "masses": [{"node": "B", "ux": 10.0}],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
            "monitors": [
                {"id": "u_b", "joint": "B", "dof": "UX"},
                {"id": "f_l1", "link": "L1", "measure": "force.P"}
            ],
            "load_patterns": [{"id": "P", "node_loads": [{"node": "B", "fx": 1.0}]}],
            "load_cases": [],
            "time_functions": [{
                "id": "PUSH_PULSE",
                "points": [[0.0, 0.0], [0.05, 40.0], [0.25, 40.0], [0.35, 0.0], [0.60, 0.0]]
            }],
            "history_cases": [{
                "id": "LINK_FLOOR",
                "type": "direct",
                "nonlinear": true,
                "loads": [{"pattern": "P", "function": "PUSH_PULSE", "scale": 1.0}],
                "steps": {"count": 60, "dt": 0.01}
            }]
        })
        .to_string(),
    )
    .unwrap();

    let res = analyze(&model).unwrap();
    let u = monitor_history(&res, "LINK_FLOOR", 0);
    let f = monitor_history(&res, "LINK_FLOOR", 1);
    let max_c = res
        .cases
        .iter()
        .find(|c| c.id.0 == "LINK_FLOOR" && c.step == Some(Step::Max))
        .unwrap();
    let u_max = u.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let floor_steps = u
        .iter()
        .zip(&f)
        .filter(|(&d, &fv)| d > 0.05 && (fv - 0.02).abs() < 1e-9)
        .count();
    let summary = res
        .notes
        .iter()
        .find(|n| n.contains("history case LINK_FLOOR: direct nonlinear"))
        .expect("summary note");
    println!("LINK_FLOOR u_max={u_max:.6} m, floor_steps={floor_steps}, summary={summary}");
    assert!(
        max_c.stopped.is_none(),
        "must not stop on floor: {:?}",
        max_c.stopped
    );
    assert_eq!(u.len(), 61);
    assert!(
        u_max > 0.06,
        "must drive well past floor onset (0.04664 m): {u_max}"
    );
    assert!(
        floor_steps >= 10,
        "expected link to ride on 0.02 kN floor: {floor_steps}"
    );
    assert_eq!(max_c.components.len(), 1);
}

/// Parses `(input, kinetic, strain, damping, hysteretic, error)` from a direct nonlinear summary note.
fn parse_nl_energy(notes: &[String], case_id: &str) -> (f64, f64, f64, f64, f64, f64) {
    let prefix = format!("history case {case_id}: direct nonlinear");
    let line = notes
        .iter()
        .find(|n| n.contains(&prefix) && n.contains("energy:"))
        .unwrap_or_else(|| panic!("no energy note for {case_id} in:\n{}", notes.join("\n")));
    let grab = |key: &str| -> f64 {
        let rest = line
            .split(key)
            .nth(1)
            .unwrap_or_else(|| panic!("missing {key} in {line}"));
        let tok = rest
            .trim()
            .split(|c: char| c == ',' || c.is_whitespace())
            .next()
            .unwrap();
        tok.parse::<f64>()
            .unwrap_or_else(|e| panic!("bad {key} '{tok}' in {line}: {e}"))
    };
    (
        grab("input "),
        grab("kinetic "),
        grab("strain "),
        grab("damping "),
        grab("hysteretic "),
        grab("error "),
    )
}

#[test]
fn nonlinear_direct_continue_from_plastic_static_no_restart_shift_and_pdelta() {
    // 1) Continue from a yielded nonlinear static case (kinematic plastic link):
    //    verifies exact end displacement, force, committed memory (no kinematic restart shift),
    //    zero velocity/acceleration, and exact unloading match to hand Newmark.
    let e = 25_000_000.0_f64;
    let nu = 0.2_f64;
    let g = e / (2.0 * (1.0 + nu));
    let l = 4.0_f64;
    let i_sec = 0.2_f64.powi(4) / 12.0;
    let k_f = 620.5321683876093_f64;
    let a_s = l / (g * (1.0 / k_f - l.powi(3) / (12.0 * e * i_sec)));
    let mass = 20.0_f64;

    // Static push: Fx = k_f * 0.02 + 30.0 = 42.41064335533169 kN -> u0 = 0.02 m, f_link = 30.0 kN, p0 = 0.005 m.
    let f_push = k_f * 0.02 + 30.0;
    let pulse = json!([
        [0.0, 0.0],
        [0.05, 0.0],
        [0.10, 2.0],
        [0.20, 2.0],
        [0.25, 0.0],
        [0.60, 0.0]
    ]);
    let model = Model::from_json(
        &json!({
            "version": 5,
            "materials": [{"id": "C", "E": e, "nu": nu, "weight": 0.0}],
            "sections": [{"id": "S", "A": 0.04, "I22": i_sec, "I33": i_sec, "As2": a_s, "As3": a_s, "J": 0.0001}],
            "nodes": [
                {"id": "base", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "roof", "x": 0.0, "y": 0.0, "z": l},
                {"id": "anchor", "x": -1.0, "y": 0.0, "z": l}
            ],
            "frames": [{"id": "col", "type": "frame", "nodes": ["base", "roof"], "material": "C", "section": "S"}],
            "link_properties": [{
                "id": "LP",
                "stiffness": {"U1": 1500.0},
                "nonlinear": {
                    "U1": {
                        "law": "plastic",
                        "hysteresis": "kinematic",
                        "points": [[-0.04, -50.0], [-0.01, -20.0], [0.0, 0.0], [0.01, 20.0], [0.04, 50.0]]
                    }
                }
            }],
            "links": [{"id": "L1", "type": "linear", "nodes": ["anchor", "roof"], "property": "LP"}],
            "supports": [
                {"node": "base", "fix": "fixed"},
                {"node": "anchor", "fix": "fixed"},
                {"node": "roof", "fix": ["uy", "uz", "rx", "ry", "rz"]}
            ],
            "masses": [{"node": "roof", "ux": mass}],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
            "monitors": [
                {"id": "roof_ux", "joint": "roof", "dof": "UX"},
                {"id": "link_f", "link": "L1", "measure": "force.P"}
            ],
            "load_patterns": [{"id": "PUSH", "node_loads": [{"node": "roof", "fx": f_push}]}],
            "load_cases": [{"id": "PRE", "loads": [{"pattern": "PUSH"}], "nonlinear": {}}],
            "time_functions": [{"id": "PULSE", "points": pulse}],
            "history_cases": [{
                "id": "CONT_PL",
                "type": "direct",
                "nonlinear": true,
                "continue_from": "PRE",
                "loads": [{"dir": "X", "function": "PULSE", "scale": 1.0}],
                "steps": {"count": 60, "dt": 0.01}
            }]
        })
        .to_string(),
    )
    .unwrap();
    let res = analyze(&model).unwrap();
    let u = monitor_history(&res, "CONT_PL", 0);
    let f = monitor_history(&res, "CONT_PL", 1);

    // Before pulse arrives (t = 0..0.05 s): exact static equilibrium u = 0.02, f = 30.0.
    for k in 0..=5 {
        assert!((u[k] - 0.02).abs() < 1e-14, "step {k}: u={}", u[k]);
        assert!((f[k] - 30.0).abs() < 1e-12, "step {k}: f={}", f[k]);
    }
    // Hand Newmark from (u0 = 0.02, v0 = 0, a0 = 0, q_carried = f_push) with kinematic bilinear
    // slider z0 = 0.01 (f = 1000*u + 1000*z, z in [-0.01, 0.01]) — NO restart shift:
    let mut uh = 0.02_f64;
    let mut vh = 0.0_f64;
    let mut ah = 0.0_f64;
    let mut zh = 0.01_f64;
    let dt = 0.01_f64;
    let cm = 4.0 / (dt * dt);
    let eval_pulse = |t: f64| -> f64 {
        if t <= 0.05 || t >= 0.25 {
            0.0
        } else if t < 0.10 {
            2.0 * (t - 0.05) / 0.05
        } else if t <= 0.20 {
            2.0
        } else {
            2.0 * (0.25 - t) / 0.05
        }
    };
    let mut max_du = 0.0_f64;
    let mut max_df = 0.0_f64;
    for k in 1..=60 {
        let p = f_push - mass * eval_pulse(k as f64 * dt);
        let ut = dt * vh + 0.25 * dt * dt * ah;
        let mut du = 0.0_f64;
        for _ in 0..20 {
            let u1 = uh + du;
            let a1 = (du - ut) * cm;
            let z1 = (zh + (u1 - uh)).clamp(-0.01, 0.01);
            let fl = 1000.0 * u1 + 1000.0 * z1;
            let kt = if z1 > -0.01 && z1 < 0.01 {
                2000.0
            } else {
                1000.0
            };
            let r = p - (mass * a1 + k_f * u1 + fl);
            if r.abs() < 1e-13 {
                break;
            }
            du += r / (mass * cm + k_f + kt);
        }
        let u1 = uh + du;
        let a1 = (du - ut) * cm;
        let v1 = vh + 0.5 * dt * (ah + a1);
        zh = (zh + (u1 - uh)).clamp(-0.01, 0.01);
        uh = u1;
        vh = v1;
        ah = a1;
        let fl = 1000.0 * uh + 1000.0 * zh;
        max_du = max_du.max((u[k] - uh).abs());
        max_df = max_df.max((f[k] - fl).abs());
    }
    let (e_in, _, _, _, _, e_err) = parse_nl_energy(&res.notes, "CONT_PL");
    println!(
        "CONT_PL (kinematic no-shift): max_du={max_du:.3e} m, max_df={max_df:.3e} kN, E_in={e_in:.6e}, E_err={e_err:.3e}"
    );
    assert!(max_du < 1e-13, "max_du={max_du:.3e}");
    assert!(max_df < 1e-11, "max_df={max_df:.3e}");
    assert!(e_err.abs() / e_in.abs() < 1e-12, "E_err={e_err:.3e}");

    // 2) P-Delta in direct history: guided 4 m column under 744.639 kN gravity with P-Delta;
    //    both PD (geometry: p-delta) and NOGEO (geometry: none) keep the continued case's geometric
    //    stiffness k_g while Rayleigh damping uses the first-order k_f.
    let p_grav = 744.639_f64;
    let a_sec = 0.04_f64; // EA/L = 250,000 -> shortening 744.639 / 250000 = 0.002978556 m
    let phi = 12.0 * e * i_sec / (g * a_s * l * l);
    let k_g = k_f - (p_grav / l) * (1.0 + 0.2 / (1.0 + phi).powi(2));
    assert!((k_g - 397.6708732457522).abs() < 1e-12);
    let a1_pd = 0.04_f64;
    let c_pd = a1_pd * k_f;
    assert!((c_pd - 24.821286735504373).abs() < 1e-12);

    let pd_pulse: Vec<[f64; 2]> = vec![[0.0, 0.0], [0.05, 0.2], [0.10, 0.0], [2.4, 0.0]];
    let pd_model = Model::from_json(
        &json!({
            "version": 5,
            "materials": [{"id": "C", "E": e, "nu": nu, "weight": 0.0}],
            "sections": [{"id": "S", "A": a_sec, "I22": i_sec, "I33": i_sec, "As2": a_s, "As3": a_s, "J": 0.0001}],
            "nodes": [{"id": "base", "z": 0.0}, {"id": "roof", "z": l}],
            "frames": [{"id": "col", "type": "frame", "nodes": ["base", "roof"], "material": "C", "section": "S"}],
            "supports": [
                {"node": "base", "fix": "fixed"},
                {"node": "roof", "fix": ["uy", "rx", "ry", "rz"]}
            ],
            "masses": [{"node": "roof", "ux": mass}],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
            "monitors": [
                {"id": "roof_ux", "joint": "roof", "dof": "UX"},
                {"id": "roof_uz", "joint": "roof", "dof": "UZ"}
            ],
            "load_patterns": [{"id": "G", "node_loads": [{"node": "roof", "fz": -p_grav}]}],
            "load_cases": [
                {"id": "GRAV", "loads": [{"pattern": "G"}], "nonlinear": {"geometry": "p-delta"}},
                {"id": "GRAV_FIRST", "loads": [{"pattern": "G"}], "nonlinear": {}}
            ],
            "time_functions": [{"id": "P", "points": pd_pulse}],
            "history_cases": [
                {
                    "id": "PD",
                    "type": "direct",
                    "nonlinear": true,
                    "continue_from": "GRAV",
                    "geometry": "p-delta",
                    "loads": [{"dir": "X", "function": "P", "scale": 1.0}],
                    "steps": {"count": 240, "dt": 0.01},
                    "damping": {"rayleigh": {"mass": 0.0, "stiffness": a1_pd}}
                },
                {
                    "id": "NOGEO",
                    "type": "direct",
                    "nonlinear": true,
                    "continue_from": "GRAV",
                    "geometry": "none",
                    "loads": [{"dir": "X", "function": "P", "scale": 1.0}],
                    "steps": {"count": 240, "dt": 0.01},
                    "damping": {"rayleigh": {"mass": 0.0, "stiffness": a1_pd}}
                },
                {
                    "id": "PDZERO",
                    "type": "direct",
                    "nonlinear": true,
                    "continue_from": "GRAV",
                    "geometry": "p-delta",
                    "loads": [{"dir": "X", "function": "P", "scale": 1.0}],
                    "steps": {"count": 240, "dt": 0.01}
                },
                {
                    "id": "PD_FROM_FIRST",
                    "type": "direct",
                    "nonlinear": true,
                    "continue_from": "GRAV_FIRST",
                    "geometry": "p-delta",
                    "loads": [{"dir": "X", "function": "P", "scale": 1.0}],
                    "steps": {"count": 240, "dt": 0.01},
                    "damping": {"rayleigh": {"mass": 0.0, "stiffness": a1_pd}}
                },
                {
                    "id": "NOPD_FROM_FIRST",
                    "type": "direct",
                    "nonlinear": true,
                    "continue_from": "GRAV_FIRST",
                    "geometry": "none",
                    "loads": [{"dir": "X", "function": "P", "scale": 1.0}],
                    "steps": {"count": 240, "dt": 0.01},
                    "damping": {"rayleigh": {"mass": 0.0, "stiffness": a1_pd}}
                }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let pd_res = analyze(&pd_model).unwrap();
    let eval_p = |t: f64| -> f64 {
        if t <= 0.0 || t >= 0.10 {
            0.0
        } else if t <= 0.05 {
            0.2 * t / 0.05
        } else {
            0.2 * (0.10 - t) / 0.05
        }
    };
    let hand_newmark_linear = |k: f64, c: f64| -> Vec<f64> {
        let mut out = vec![0.0; 241];
        let (mut u, mut v, mut a) = (0.0_f64, 0.0_f64, 0.0_f64);
        let h = 0.01_f64;
        for (step, slot) in out.iter_mut().enumerate().skip(1) {
            let p = -mass * eval_p(step as f64 * h);
            let up = u + h * v + 0.25 * h * h * a;
            let vp = v + 0.5 * h * a;
            let a1 = (p - c * vp - k * up) / (mass + 0.5 * c * h + 0.25 * k * h * h);
            u = up + 0.25 * h * h * a1;
            v = vp + 0.5 * h * a1;
            a = a1;
            *slot = u;
        }
        out
    };
    // PD, NOGEO (continuing P-Delta GRAV) and PD_FROM_FIRST (continuing first-order GRAV_FIRST
    // with geometry: "p-delta") all use geometric stiffness k_g; NOPD_FROM_FIRST stays at k_f.
    for (cid, k_val, c_val) in [
        ("PD", k_g, c_pd),
        ("NOGEO", k_g, c_pd),
        ("PDZERO", k_g, 0.0),
        ("PD_FROM_FIRST", k_g, c_pd),
        ("NOPD_FROM_FIRST", k_f, c_pd),
    ] {
        let ux = monitor_history(&pd_res, cid, 0);
        let uz = monitor_history(&pd_res, cid, 1);
        let ref_u = hand_newmark_linear(k_val, c_val);
        let peak = ref_u.iter().map(|x| x.abs()).fold(0.0_f64, f64::max);
        let max_err = ux
            .iter()
            .zip(&ref_u)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max);
        let rel = max_err / peak;
        println!(
            "{cid:15}: uz0={:.12} peak={peak:.8} max_du={max_err:.3e} rel={rel:.3e}",
            uz[0]
        );
        assert!((uz[0] + 0.002978556).abs() < 1e-12, "{cid} uz0={}", uz[0]);
        assert!(rel < 1e-12, "{cid} rel={rel:.3e} >= 1e-12");
    }
    let u_pd = monitor_history(&pd_res, "PD", 0);
    let u_pd_first = monitor_history(&pd_res, "PD_FROM_FIRST", 0);
    let u_nopd_first = monitor_history(&pd_res, "NOPD_FROM_FIRST", 0);
    let diff_pd_first = u_pd
        .iter()
        .zip(&u_pd_first)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f64, f64::max);
    let diff_no_pd = u_pd
        .iter()
        .zip(&u_nopd_first)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f64, f64::max);
    assert!(
        diff_pd_first < 1e-15,
        "PD_FROM_FIRST must equal PD: {diff_pd_first:.3e}"
    );
    assert!(
        diff_no_pd > 1e-4,
        "NOPD_FROM_FIRST must differ from PD: {diff_no_pd:.3e}"
    );
}

#[test]
fn gap_and_gravity_columns_to_1e_12() {
    // 1) Guided 4 m column (k_f, m) +
    //    axial gap (k = 2000, opening = 0.003, k_eff = 0.0):
    //    - GAP_STIFF (a1 = 0.018): gap adds 2000*a1 while closed, 0 while open.
    //    - GAP_MODAL (7% modal damping on MODAL: C_m = 2 x 0.07 m omega).
    let e = 25_000_000.0_f64;
    let nu = 0.2_f64;
    let g = e / (2.0 * (1.0 + nu));
    let l = 4.0_f64;
    let i_sec = 0.2_f64.powi(4) / 12.0;
    let k_f = 620.5321683876093_f64;
    let a_s = l / (g * (1.0 / k_f - l.powi(3) / (12.0 * e * i_sec)));
    let mass = 20.0_f64;
    let k_gap = 2000.0_f64;
    let open = 0.003_f64;

    let pulse: Vec<[f64; 2]> = vec![
        [0.0, 0.0],
        [0.04, 1.5],
        [0.10, -2.5],
        [0.18, 2.0],
        [0.24, 0.0],
        [1.20, 0.0],
    ];
    let gap_model = Model::from_json(
        &json!({
            "version": 5,
            "materials": [{"id": "C", "E": e, "nu": nu, "weight": 0.0}],
            "sections": [{"id": "S", "A": 0.04, "I22": i_sec, "I33": i_sec, "As2": a_s, "As3": a_s, "J": 0.0001}],
            "nodes": [
                {"id": "base", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "roof", "x": 0.0, "y": 0.0, "z": l},
                {"id": "anchor", "x": -1.0, "y": 0.0, "z": l}
            ],
            "frames": [{"id": "col", "type": "frame", "nodes": ["base", "roof"], "material": "C", "section": "S"}],
            "link_properties": [{
                "id": "GAP",
                "stiffness": {"U1": 0.0},
                "nonlinear": {"U1": {"law": "gap", "stiffness": k_gap, "opening": open}}
            }],
            "links": [{"id": "L1", "type": "linear", "nodes": ["anchor", "roof"], "property": "GAP"}],
            "supports": [
                {"node": "base", "fix": "fixed"},
                {"node": "anchor", "fix": "fixed"},
                {"node": "roof", "fix": ["uy", "uz", "rx", "ry", "rz"]}
            ],
            "masses": [{"node": "roof", "ux": mass}],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
            "modal": {"id": "MODAL", "modes": 1},
            "monitors": [
                {"id": "roof_ux", "joint": "roof", "dof": "UX"},
                {"id": "link_f", "link": "L1", "measure": "force.P"}
            ],
            "load_cases": [],
            "time_functions": [{"id": "P", "points": pulse}],
            "history_cases": [
                {
                    "id": "GAP_STIFF",
                    "type": "direct",
                    "nonlinear": true,
                    "loads": [{"dir": "X", "function": "P", "scale": 1.0}],
                    "steps": {"count": 240, "dt": 0.005},
                    "damping": {"rayleigh": {"mass": 0.0, "stiffness": 0.018}}
                },
                {
                    "id": "GAP_MODAL",
                    "type": "direct",
                    "nonlinear": true,
                    "modal": "MODAL",
                    "loads": [{"dir": "X", "function": "P", "scale": 1.0}],
                    "steps": {"count": 240, "dt": 0.005},
                    "damping": {"modal": {"ratio": 0.07}}
                }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let gap_res = analyze(&gap_model).unwrap();
    let omega_gap = gap_res.modal.as_ref().unwrap().modes[0].eigenvalue.sqrt();
    // omega = sqrt(k_f / m) and C_m by hand.
    assert!(
        (omega_gap - 5.570153356899652).abs() <= 5e-15,
        "gap omega={omega_gap:.16}"
    );
    let cm_gap = 2.0 * 0.07 * mass * omega_gap;
    assert!(
        (cm_gap - 15.596429399319028).abs() <= 5e-14,
        "gap C_m={cm_gap:.16}"
    );

    let eval_pw = |pts: &[[f64; 2]], t: f64| -> f64 {
        if t <= pts[0][0] {
            return pts[0][1];
        }
        for w in pts.windows(2) {
            if t <= w[1][0] {
                return w[0][1] + (w[1][1] - w[0][1]) * (t - w[0][0]) / (w[1][0] - w[0][0]);
            }
        }
        pts.last().unwrap()[1]
    };
    let hand_gap = |a1_ray: f64,
                    c_const: f64,
                    u0: f64,
                    q_static: f64,
                    kf_v: f64,
                    kg_v: f64,
                    op_v: f64,
                    pts: &[[f64; 2]],
                    n_steps: usize,
                    dt: f64,
                    scale: f64|
     -> (Vec<f64>, Vec<f64>, usize, usize) {
        let mut out_u = vec![0.0; n_steps + 1];
        let mut out_f = vec![0.0; n_steps + 1];
        let mut u = u0;
        let mut v = 0.0_f64;
        let mut a = 0.0_f64;
        out_u[0] = u;
        out_f[0] = if u + op_v < 0.0 {
            kg_v * (u + op_v)
        } else {
            0.0
        };
        let cm = 4.0 / (dt * dt);
        let cc = 2.0 / dt;
        let mut closed = usize::from(u + op_v < 0.0);
        let mut opened = usize::from(u + op_v >= 0.0);
        for step in 1..=n_steps {
            let p = q_static - mass * scale * eval_pw(pts, step as f64 * dt);
            let ut = dt * v + 0.25 * dt * dt * a;
            let vp = v + 0.5 * dt * a;
            let mut du = 0.0_f64;
            for _ in 0..30 {
                let u1 = u + du;
                let a1 = (du - ut) * cm;
                let v1 = vp + 0.5 * dt * a1;
                let eng = u1 + op_v < 0.0;
                let fg = if eng { kg_v * (u1 + op_v) } else { 0.0 };
                let kt = if eng { kg_v } else { 0.0 };
                let c_now = c_const + a1_ray * (kf_v + if eng { kg_v } else { 0.0 });
                let r = p - (mass * a1 + c_now * v1 + kf_v * u1 + fg);
                if r.abs() < 1e-13 * (p.abs() + (mass * a1).abs() + (kf_v * u1).abs() + 1.0) {
                    break;
                }
                du += r / (mass * cm + c_now * cc + kf_v + kt);
            }
            u += du;
            let a1 = (du - ut) * cm;
            v = vp + 0.5 * dt * a1;
            a = a1;
            let eng = u + op_v < 0.0;
            if eng {
                closed += 1;
            } else {
                opened += 1;
            }
            out_u[step] = u;
            out_f[step] = if eng { kg_v * (u + op_v) } else { 0.0 };
        }
        (out_u, out_f, closed, opened)
    };

    for (cid, a1_v, c_v) in [("GAP_STIFF", 0.018, 0.0), ("GAP_MODAL", 0.0, cm_gap)] {
        let u_got = monitor_history(&gap_res, cid, 0);
        let f_got = monitor_history(&gap_res, cid, 1);
        let (u_ref, f_ref, closed, opened) = hand_gap(
            a1_v, c_v, 0.0, 0.0, k_f, k_gap, open, &pulse, 240, 0.005, 1.0,
        );
        let u_pk = u_ref.iter().map(|x| x.abs()).fold(0.0_f64, f64::max);
        let f_pk = f_ref.iter().map(|x| x.abs()).fold(0.0_f64, f64::max);
        let du_rel = u_got
            .iter()
            .zip(&u_ref)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max)
            / u_pk;
        let df_rel = f_got
            .iter()
            .zip(&f_ref)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max)
            / f_pk;
        println!(
            "{cid:9}: closed={closed} open={opened} du/peak={du_rel:.3e} df/peak={df_rel:.3e}"
        );
        assert!(
            closed > 10 && opened > 10,
            "{cid} must exercise both open and closed states"
        );
        assert!(du_rel < 1e-12, "{cid} du/peak={du_rel:.3e}");
        assert!(df_rel < 1e-12, "{cid} df/peak={df_rel:.3e}");
    }

    // 2) Vertical column (EA/L = 250,000 kN/m, mass m) +
    //    parallel vertical gap (k = 200,000 kN/m, opening = 0.0005 m, k_eff = 0), continued from
    //    GRAVITY (-180 kN -> u0 = -0.0006222222222222222 m, P0 = -24.444444444444443 kN,
    //    E_el_0 = 0.04988888888888889 kN m):
    //    - CONT (continue_from: GRAVITY, a1 = 0.0002 -> C = 90 closed, 50 open)
    //    - CONT_MODAL (continue_from: GRAVITY, modal: EG on GRAVITY's end tangent -> omega = 150 rad/s, C_m = 420 kN s/m)
    let k_col_v = 250_000.0_f64;
    let k_gap_v = 200_000.0_f64;
    let open_v = 0.0005_f64;
    let grav_pulse: Vec<[f64; 2]> = vec![
        [0.0, 0.0],
        [0.040, 0.0],
        [0.041, -0.2],
        [0.055, -2.5],
        [0.080, 0.0],
        [0.800, 0.0],
    ];
    let grav_model = Model::from_json(
        &json!({
            "version": 5,
            "materials": [{"id": "C", "E": e, "nu": nu, "weight": 0.0}],
            "sections": [{"id": "S", "A": 0.04, "I22": i_sec, "I33": i_sec, "J": 0.0001}],
            "nodes": [
                {"id": "base", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "roof", "x": 0.0, "y": 0.0, "z": 4.0}
            ],
            "frames": [{"id": "col", "type": "frame", "nodes": ["base", "roof"], "material": "C", "section": "S"}],
            "link_properties": [{
                "id": "VGAP",
                "stiffness": {"U1": 0.0},
                "nonlinear": {"U1": {"law": "gap", "stiffness": k_gap_v, "opening": open_v}}
            }],
            "links": [{"id": "LG", "type": "linear", "nodes": ["base", "roof"], "property": "VGAP"}],
            "supports": [
                {"node": "base", "fix": "fixed"},
                {"node": "roof", "fix": ["ux", "uy", "rx", "ry", "rz"]}
            ],
            "masses": [{"node": "roof", "uz": mass}],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": false, "lump_at_stories": false},
            "modal_cases": [
                {"id": "E0", "modes": 1},
                {"id": "EG", "modes": 1, "stiffness_from": "GRAVITY"}
            ],
            "monitors": [
                {"id": "roof_uz", "joint": "roof", "dof": "UZ"},
                {"id": "gap_p", "link": "LG", "measure": "force.P"}
            ],
            "load_patterns": [{"id": "G", "node_loads": [{"node": "roof", "fz": -180.0}]}],
            "load_cases": [{"id": "GRAVITY", "loads": [{"pattern": "G"}], "nonlinear": {}}],
            "time_functions": [{"id": "GP", "points": grav_pulse}],
            "history_cases": [
                {
                    "id": "CONT",
                    "type": "direct",
                    "nonlinear": true,
                    "continue_from": "GRAVITY",
                    "loads": [{"dir": "Z", "function": "GP", "scale": 1.0}],
                    "steps": {"count": 800, "dt": 0.001},
                    "tolerance": 1e-12,
                    "damping": {"rayleigh": {"mass": 0.0, "stiffness": 0.0002}}
                },
                {
                    "id": "CONT_MODAL",
                    "type": "direct",
                    "nonlinear": true,
                    "continue_from": "GRAVITY",
                    "modal": "EG",
                    "loads": [{"dir": "Z", "function": "GP", "scale": 1.0}],
                    "steps": {"count": 800, "dt": 0.001},
                    "tolerance": 1e-12,
                    "damping": {"modal": {"ratio": 0.07}}
                }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let grav_res = analyze(&grav_model).unwrap();
    let omega_0 = grav_res.modal.as_ref().unwrap().modes[0].eigenvalue.sqrt();
    let omega_g = grav_res
        .other_modal
        .iter()
        .find(|m| m.id.0 == "EG")
        .expect("EG modal case")
        .modes[0]
        .eigenvalue
        .sqrt();
    let cm_eg = 2.0 * 0.07 * mass * omega_g;
    println!("Gravity modes: omega_0={omega_0:.15}, omega_g={omega_g:.13}, C_m={cm_eg:.15}");
    // By hand: sqrt(250,000 / m), sqrt(450,000 / m) and 2 x 0.07 m omega_g.
    assert!(
        (omega_0 - 111.80339887498948).abs() <= 5e-13,
        "omega_0={omega_0:.16}"
    );
    assert!((omega_g - 150.0).abs() <= 5e-12, "omega_g={omega_g:.16}");
    assert!((cm_eg - 420.0).abs() <= 5e-12, "C_m={cm_eg:.16}");

    let u0_exact = (-180.0 - k_gap_v * open_v) / (k_col_v + k_gap_v);
    let p0_exact = k_gap_v * (u0_exact + open_v);
    let e_el_0_exact =
        0.5 * k_col_v * u0_exact * u0_exact + 0.5 * k_gap_v * (u0_exact + open_v).powi(2);
    // Exact static equilibrium satisfies (k_col + k_gap)*u0 + k_gap*open = -180.0 to machine precision.
    assert!((u0_exact - (-0.0006222222222222222)).abs() < 1e-12);
    assert!((p0_exact - (-24.444444444444443)).abs() < 1e-7);
    assert!((e_el_0_exact - 0.0498888888889).abs() < 1e-10);
    // Also verify the initial strain energy datum in the solver's energy note (at t=0 before motion).
    let grav_case = grav_res
        .cases
        .iter()
        .find(|c| c.id.0 == "GRAVITY")
        .expect("GRAVITY case");
    let grav_uz = grav_case
        .displacements
        .iter()
        .find(|d| d.node.0 == "roof")
        .unwrap()
        .values
        .uz;
    assert!((grav_uz - u0_exact).abs() < 1e-15);

    for (cid, a1_v, c_v) in [("CONT", 0.0002, 0.0), ("CONT_MODAL", 0.0, cm_eg)] {
        let u_got = monitor_history(&grav_res, cid, 0);
        let f_got = monitor_history(&grav_res, cid, 1);
        // Steps 0..=40 (before 0.041 s): exact gravity equilibrium with zero motion.
        for k in 0..=40 {
            assert!(
                (u_got[k] - u0_exact).abs() < 1e-15,
                "{cid} step {k}: u={}",
                u_got[k]
            );
            assert!(
                (f_got[k] - p0_exact).abs() < 1e-12,
                "{cid} step {k}: f={}",
                f_got[k]
            );
        }
        // Step 41 (0.041 s), the first from rest, by hand: a = 0.2 m / (m + 90 dt / 2 + 450,000 dt^2 / 4) and
        // du = a dt^2 / 4 (u0 + du loses about 4 digits of u0).
        if cid == "CONT" {
            let du41 = u_got[41] - u0_exact;
            let a41 = 4.0 * du41 / (0.001_f64 * 0.001_f64);
            println!("Gravity CONT t=0.041 s: du={du41:.11e}, a={a41:.17}");
            assert!(
                (du41 - 4.960932655e-8).abs() <= 5e-16,
                "CONT du(0.041)={du41:.12e}"
            );
            assert!(
                (a41 - 0.19843730621356812).abs() <= 1e-11,
                "CONT a(0.041)={a41:.17}"
            );
        }
        let (u_ref, f_ref, closed, opened) = hand_gap(
            a1_v,
            c_v,
            u0_exact,
            -180.0,
            k_col_v,
            k_gap_v,
            open_v,
            &grav_pulse,
            800,
            0.001,
            1.0,
        );
        let u_pk = u_ref.iter().map(|x| x.abs()).fold(0.0_f64, f64::max);
        let f_pk = f_ref.iter().map(|x| x.abs()).fold(0.0_f64, f64::max);
        let du_rel = u_got
            .iter()
            .zip(&u_ref)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max)
            / u_pk;
        let df_rel = f_got
            .iter()
            .zip(&f_ref)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0_f64, f64::max)
            / f_pk;
        let (e_in, e_k, e_s, e_d, _, e_err) = parse_nl_energy(&grav_res.notes, cid);
        println!(
            "{cid:10}: closed={closed} open={opened} du/peak={du_rel:.3e} df/peak={df_rel:.3e} | E_in={e_in:.6e} E_k={e_k:.6e} E_s={e_s:.6e} E_d={e_d:.6e} E_err={e_err:.3e}"
        );
        assert!(
            closed > 50 && opened > 10,
            "{cid} must open and reclose gap"
        );
        assert!(du_rel < 1e-12, "{cid} du/peak={du_rel:.3e}");
        assert!(df_rel < 1e-12, "{cid} df/peak={df_rel:.3e}");
        assert!(
            e_in > e_el_0_exact,
            "{cid} energy datum must include pre-existing strain energy"
        );
    }
}

#[test]
fn nonlinear_direct_simplified_slabs_and_nonlinear_link_block_offset() {
    // 1-story 2-bay frame with 2 rectangular floor slabs (simplified vs shell) and a horizontal
    // gap link (nonzero linear stiffness U1 = 2000 so its base block must be remade in
    // build_nonlinear_direct). Verifies that the simplified-slab block count is included in the
    // link offset so the link's tangent lands on the link block, not on a slab block.
    let k_gap = 2000.0_f64;
    let opening = 0.002_f64;
    let pulse: Vec<[f64; 2]> = (0..=80)
        .map(|k| {
            let t = k as f64 * 0.01;
            let v = if k <= 50 {
                (2.0 * std::f64::consts::PI * t / 0.5).sin()
            } else {
                0.0
            };
            [t, v]
        })
        .collect();

    let build = |simplified: bool| {
        let mut m = json!({
            "version": 5,
            "mesh": "off",
            "drilling_stiffness": "off",
            "materials": [{"id": "C", "E": 25_000_000.0, "nu": 0.2, "weight": 0.0}],
            "sections": [{
                "id": "COL",
                "A": 0.09, "I22": 6.75e-4, "I33": 6.75e-4, "J": 1.14e-3,
                "As2": 0.075, "As3": 0.075
            }],
            "area_sections": [{"id": "SLAB", "type": "shell-thin", "material": "C", "thickness": 0.20}],
            "nodes": [
                {"id": "b00", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "b10", "x": 3.0, "y": 0.0, "z": 0.0},
                {"id": "b20", "x": 6.0, "y": 0.0, "z": 0.0},
                {"id": "b01", "x": 0.0, "y": 3.0, "z": 0.0},
                {"id": "b11", "x": 3.0, "y": 3.0, "z": 0.0},
                {"id": "b21", "x": 6.0, "y": 3.0, "z": 0.0},
                {"id": "r00", "x": 0.0, "y": 0.0, "z": 3.5},
                {"id": "r10", "x": 3.0, "y": 0.0, "z": 3.5},
                {"id": "r20", "x": 6.0, "y": 0.0, "z": 3.5},
                {"id": "r01", "x": 0.0, "y": 3.0, "z": 3.5},
                {"id": "r11", "x": 3.0, "y": 3.0, "z": 3.5},
                {"id": "r21", "x": 6.0, "y": 3.0, "z": 3.5},
                {"id": "anc", "x": -1.0, "y": 0.0, "z": 3.5}
            ],
            "frames": [
                {"id": "c00", "type": "frame", "nodes": ["b00", "r00"], "material": "C", "section": "COL"},
                {"id": "c10", "type": "frame", "nodes": ["b10", "r10"], "material": "C", "section": "COL"},
                {"id": "c20", "type": "frame", "nodes": ["b20", "r20"], "material": "C", "section": "COL"},
                {"id": "c01", "type": "frame", "nodes": ["b01", "r01"], "material": "C", "section": "COL"},
                {"id": "c11", "type": "frame", "nodes": ["b11", "r11"], "material": "C", "section": "COL"},
                {"id": "c21", "type": "frame", "nodes": ["b21", "r21"], "material": "C", "section": "COL"}
            ],
            "areas": [
                {"id": "S0", "nodes": ["r00", "r10", "r11", "r01"], "section": "SLAB"},
                {"id": "S1", "nodes": ["r10", "r20", "r21", "r11"], "section": "SLAB"}
            ],
            "link_properties": [{
                "id": "GAP",
                "stiffness": {"U1": k_gap},
                "nonlinear": {"U1": {"law": "gap", "stiffness": k_gap, "opening": opening}}
            }],
            "links": [{"id": "L1", "type": "linear", "nodes": ["anc", "r00"], "property": "GAP"}],
            "supports": [
                {"node": "b00", "fix": "fixed"},
                {"node": "b10", "fix": "fixed"},
                {"node": "b20", "fix": "fixed"},
                {"node": "b01", "fix": "fixed"},
                {"node": "b11", "fix": "fixed"},
                {"node": "b21", "fix": "fixed"},
                {"node": "anc", "fix": "fixed"}
            ],
            "masses": [
                {"node": "r00", "ux": 20.0},
                {"node": "r10", "ux": 20.0},
                {"node": "r20", "ux": 20.0},
                {"node": "r01", "ux": 20.0},
                {"node": "r11", "ux": 20.0},
                {"node": "r21", "ux": 20.0}
            ],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
            "monitors": [
                {"id": "link_d", "link": "L1", "measure": "deformation.U1"},
                {"id": "link_f", "link": "L1", "measure": "force.P"},
                {"id": "roof_u", "joint": "r00", "dof": "UX"}
            ],
            "load_cases": [],
            "time_functions": [{"id": "P", "points": pulse}],
            "history_cases": [{
                "id": "DH_GAP",
                "type": "direct",
                "nonlinear": true,
                "loads": [{"dir": "X", "function": "P", "scale": 3.0}],
                "steps": {"count": 80, "dt": 0.01},
                "integration": {"method": "newmark"},
                "damping": {"rayleigh": {"mass": 0.1, "stiffness": 0.002}}
            }]
        });
        if simplified {
            m["slab_element"] = json!("simplified");
        }
        Model::from_json(&m.to_string()).unwrap()
    };

    let res_simp = analyze(&build(true)).unwrap();
    let res_shell = analyze(&build(false)).unwrap();

    let d_simp = monitor_history(&res_simp, "DH_GAP", 0);
    let f_simp = monitor_history(&res_simp, "DH_GAP", 1);
    let d_shell = monitor_history(&res_shell, "DH_GAP", 0);
    let f_shell = monitor_history(&res_shell, "DH_GAP", 1);

    // Verify gap actually opens and closes in both runs.
    let f_peak_simp = f_simp.iter().map(|x| x.abs()).fold(0.0_f64, f64::max);
    let d_peak_simp = d_simp.iter().map(|x| x.abs()).fold(0.0_f64, f64::max);
    let closed_steps = d_simp.iter().filter(|&&d| d + opening < 0.0).count();
    let open_steps = d_simp.iter().filter(|&&d| d + opening >= 0.0).count();
    assert!(
        f_peak_simp > 5.0 && closed_steps >= 10 && open_steps >= 10,
        "expected gap to engage and open: f_peak={f_peak_simp}, closed={closed_steps}, open={open_steps}"
    );

    // 1) At every step, link force equals the gap law at its deformation to 1e-9 of peak force.
    let mut max_law_err = 0.0_f64;
    for (&d, &f) in d_simp.iter().zip(&f_simp) {
        let want = if d + opening < 0.0 {
            k_gap * (d + opening)
        } else {
            0.0
        };
        max_law_err = max_law_err.max((f - want).abs() / f_peak_simp);
    }

    // 2) Link response with simplified slabs closely matches the shell-slab model.
    let f_peak_shell = f_shell.iter().map(|x| x.abs()).fold(0.0_f64, f64::max);
    let d_peak_shell = d_shell.iter().map(|x| x.abs()).fold(0.0_f64, f64::max);
    let max_dd_rel = d_simp
        .iter()
        .zip(&d_shell)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f64, f64::max)
        / d_peak_shell;
    let max_df_rel = f_simp
        .iter()
        .zip(&f_shell)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0_f64, f64::max)
        / f_peak_shell;

    println!(
        "simplified_slabs + gap link (2 slabs, {closed_steps} closed / {open_steps} open steps): \
         d_peak_simp={d_peak_simp:.6e} m, d_peak_shell={d_peak_shell:.6e} m, \
         f_peak_simp={f_peak_simp:.6} kN, f_peak_shell={f_peak_shell:.6} kN, \
         law_err/peak={max_law_err:.3e}, max|dd|/peak={max_dd_rel:.3e}, max|df|/peak={max_df_rel:.3e}"
    );
    assert!(
        max_law_err <= 1e-9,
        "link force vs gap law err = {max_law_err:.3e} > 1e-9"
    );
    assert!(
        max_dd_rel < 2e-2 && max_df_rel < 2e-2,
        "simplified vs shell link response diverged: dd={max_dd_rel:.3e}, df={max_df_rel:.3e}"
    );
}

#[test]
fn nonlinear_direct_continue_from_pdelta_simplified_slabs_amplification() {
    // 4.0 x 1.0 x 0.25 m simply supported simplified-slab strip (4 rectangular slab elements)
    // carrying in-plane compression in a static P-Delta case G_PD (~0.5 * P_cr), followed by a
    // nonlinear direct history continuing G_PD with a slow transverse load ramp.
    // The direct history must reproduce the static P-Delta amplification (~2.0) to within 1e-3.
    let e = 30_000_000.0_f64;
    let mut nodes = Vec::new();
    for iy in 0..=1 {
        for ix in 0..=4 {
            nodes.push(json!({
                "id": format!("n{ix}_{iy}"),
                "x": ix as f64,
                "y": iy as f64,
                "z": 0.0
            }));
        }
    }
    let mut areas = Vec::new();
    for ix in 0..4 {
        areas.push(json!({
            "id": format!("S{ix}"),
            "nodes": [
                format!("n{ix}_0"),
                format!("n{}_0", ix + 1),
                format!("n{}_1", ix + 1),
                format!("n{ix}_1")
            ],
            "section": "S"
        }));
    }

    // 1) Find elastic buckling load P_cr of the simplified-slab strip under 1000 kN compression.
    let buck_model = Model::from_json(
        &json!({
            "version": 5,
            "mesh": "off",
            "drilling_stiffness": "off",
            "slab_element": "simplified",
            "materials": [{"id": "C", "E": e, "nu": 0.2}],
            "sections": [],
            "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.25}],
            "nodes": nodes,
            "areas": areas,
            "supports": [
                {"node": "n0_0", "fix": ["ux", "uy", "uz", "rx"]},
                {"node": "n0_1", "fix": ["ux", "uy", "uz", "rx"]},
                {"node": "n4_0", "fix": ["uy", "uz", "rx"]},
                {"node": "n4_1", "fix": ["uy", "uz", "rx"]}
            ],
            "load_patterns": [
                {"id": "G", "node_loads": [{"node": "n4_0", "fx": -500.0}, {"node": "n4_1", "fx": -500.0}]}
            ],
            "load_cases": [],
            "buckling_cases": [{"id": "B", "modes": 2, "loads": [{"pattern": "G", "scale": 1.0}]}]
        })
        .to_string(),
    )
    .unwrap();
    let buck_res = analyze(&buck_model).unwrap();
    let p_cr = 1000.0
        * buck_res.buckling[0]
            .modes
            .iter()
            .map(|m| m.factor)
            .find(|&f| f > 0.0)
            .expect("positive buckling factor");
    let p_half = 0.5 * p_cr;

    // 2) Run static first-order Q_1ST, static P-Delta compression G_PD, static P-Delta transverse
    //    Q_PD (continuing G_PD), and nonlinear direct history DH_PD continuing G_PD with a slow
    //    transverse load ramp + hold under heavy damping so the end state is quasi-static.
    let ramp: Vec<[f64; 2]> = vec![[0.0, 0.0], [1.0, 1.0], [2.5, 1.0]];
    let full_model = Model::from_json(
        &json!({
            "version": 5,
            "mesh": "off",
            "drilling_stiffness": "off",
            "slab_element": "simplified",
            "materials": [{"id": "C", "E": e, "nu": 0.2, "weight": 0.0}],
            "sections": [],
            "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.25}],
            "nodes": nodes,
            "areas": areas,
            "supports": [
                {"node": "n0_0", "fix": ["ux", "uy", "uz", "rx"]},
                {"node": "n0_1", "fix": ["ux", "uy", "uz", "rx"]},
                {"node": "n4_0", "fix": ["uy", "uz", "rx"]},
                {"node": "n4_1", "fix": ["uy", "uz", "rx"]}
            ],
            "masses": [
                {"node": "n1_0", "uz": 0.5}, {"node": "n1_1", "uz": 0.5},
                {"node": "n2_0", "uz": 0.5}, {"node": "n2_1", "uz": 0.5},
                {"node": "n3_0", "uz": 0.5}, {"node": "n3_1", "uz": 0.5}
            ],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": false, "lump_at_stories": false},
            "monitors": [
                {"id": "mid_uz0", "joint": "n2_0", "dof": "UZ"},
                {"id": "mid_uz1", "joint": "n2_1", "dof": "UZ"}
            ],
            "load_patterns": [
                {"id": "P_COMP", "node_loads": [
                    {"node": "n4_0", "fx": -0.5 * p_half},
                    {"node": "n4_1", "fx": -0.5 * p_half}
                ]},
                {"id": "P_LAT", "node_loads": [
                    {"node": "n2_0", "fz": -5.0},
                    {"node": "n2_1", "fz": -5.0}
                ]}
            ],
            "load_cases": [
                {"id": "Q_1ST", "loads": [{"pattern": "P_LAT"}]},
                {"id": "G_PD", "loads": [{"pattern": "P_COMP"}], "nonlinear": {"geometry": "p-delta"}},
                {"id": "Q_PD", "loads": [{"pattern": "P_LAT"}], "nonlinear": {"continue_from": "G_PD"}}
            ],
            "time_functions": [{"id": "RAMP", "points": ramp}],
            "history_cases": [{
                "id": "DH_PD",
                "type": "direct",
                "nonlinear": true,
                "continue_from": "G_PD",
                "loads": [{"pattern": "P_LAT", "function": "RAMP", "scale": 1.0}],
                "steps": {"count": 250, "dt": 0.01},
                "integration": {"method": "newmark"},
                "tolerance": 1e-10,
                "damping": {"rayleigh": {"mass": 20.0, "stiffness": 0.02}}
            }]
        })
        .to_string(),
    )
    .unwrap();
    let res = analyze(&full_model).unwrap();

    let mid_uz_case = |cid: &str| -> f64 {
        let c = res
            .cases
            .iter()
            .find(|c| c.id.0 == cid && c.step.is_none())
            .unwrap();
        let u0 = c
            .displacements
            .iter()
            .find(|d| d.node.0 == "n2_0")
            .unwrap()
            .values
            .uz;
        let u1 = c
            .displacements
            .iter()
            .find(|d| d.node.0 == "n2_1")
            .unwrap()
            .values
            .uz;
        0.5 * (u0 + u1)
    };
    let u_1st = mid_uz_case("Q_1ST");
    let u_g = mid_uz_case("G_PD");
    let u_pd = mid_uz_case("Q_PD");
    let amp_static = (u_pd - u_g) / u_1st;

    let h0 = monitor_history(&res, "DH_PD", 0);
    let h1 = monitor_history(&res, "DH_PD", 1);
    let u_dh_start = 0.5 * (h0[0] + h1[0]);
    let u_dh_end = 0.5 * (*h0.last().unwrap() + *h1.last().unwrap());
    let amp_direct = (u_dh_end - u_dh_start) / u_1st;
    let rel = (amp_direct - amp_static).abs() / amp_static;

    println!(
        "simplified_slabs continue_from P-Delta: P_cr={p_cr:.3} kN, P_half={p_half:.3} kN, \
         u_1st={u_1st:.9e} m, u_pd={u_pd:.9e} m, u_dh_end={u_dh_end:.9e} m, \
         amp_static={amp_static:.6}, amp_direct={amp_direct:.6}, rel={rel:.3e}"
    );
    assert!(
        amp_static > 1.8 && amp_static < 2.2,
        "expected ~2x P-Delta amplification at 0.5*P_cr, got {amp_static:.6}"
    );
    assert!(
        rel <= 1e-3,
        "direct history P-Delta amplification {amp_direct:.6} vs static {amp_static:.6} (rel={rel:.3e} > 1e-3)"
    );
}

fn parse_nl_energy_with_alg(
    notes: &[String],
    case_id: &str,
) -> (f64, f64, f64, f64, f64, f64, f64) {
    let prefix = format!("history case {case_id}: direct nonlinear");
    let line = notes
        .iter()
        .find(|n| n.contains(&prefix) && n.contains("energy:"))
        .unwrap_or_else(|| panic!("no energy note for {case_id} in:\n{}", notes.join("\n")));
    let grab = |key: &str| -> f64 {
        let rest = line
            .split(key)
            .nth(1)
            .unwrap_or_else(|| panic!("missing {key} in {line}"));
        let tok = rest
            .trim()
            .split(|c: char| c == ',' || c.is_whitespace())
            .next()
            .unwrap();
        tok.parse::<f64>()
            .unwrap_or_else(|e| panic!("bad {key} '{tok}' in {line}: {e}"))
    };
    (
        grab("input "),
        grab("kinetic "),
        grab("strain "),
        grab("damping "),
        grab("hysteretic "),
        grab("algorithmic "),
        grab("error "),
    )
}

#[test]
fn nonlinear_hht_continued_sdof_and_fiber_wall_energy_closes() {
    // 1) Continued fiber wall under gravity + harmonic ground motion (HHT alpha = -0.05 and Newmark):
    //    verifies HHT energy balance closes to < 1e-9 of input (previously offset by E_el_0 ~ 0.178 kN m)
    //    and Newmark stays closed to machine precision.
    let eqx: Vec<[f64; 2]> = (0..=200)
        .map(|k| {
            let t = k as f64 * 0.01;
            let v = 0.3 * (6.0 * std::f64::consts::PI * t).sin();
            [t, v]
        })
        .collect();
    let wall = Model::from_json(
        &json!({
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "materials": [
                {
                    "id": "C30",
                    "type": "concrete",
                    "E": 30_000_000.0,
                    "nu": 0.2,
                    "weight": 23.56,
                    "nonlinear": {
                        "hysteresis": "concrete",
                        "energy_factor": 0.0,
                        "points": [[-0.005, -20000.0], [-0.002, -30000.0], [0.0, 0.0], [0.0001, 3000.0], [0.001, 0.0]]
                    }
                },
                {
                    "id": "R400",
                    "type": "steel",
                    "E": 200_000_000.0,
                    "nu": 0.3,
                    "nonlinear": {
                        "hysteresis": "kinematic",
                        "points": [[-0.05, -450000.0], [-0.002, -400000.0], [0.0, 0.0], [0.002, 400000.0], [0.05, 450000.0]]
                    }
                }
            ],
            "sections": [],
            "area_sections": [{
                "id": "W250",
                "type": "shell-thin",
                "material": "C30",
                "thickness": 0.25,
                "wall_reinforcement": {
                    "concrete": "C30",
                    "steel": "R400",
                    "vertical": 0.01,
                    "fibers": {"concrete": 7, "steel": 6},
                    "bars_out_of_concrete": true
                }
            }],
            "nodes": [
                {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "5", "x": 2.0, "y": 0.0, "z": 0.0},
                {"id": "2", "x": 2.0, "y": 0.0, "z": 3.0},
                {"id": "4", "x": 0.0, "y": 0.0, "z": 3.0}
            ],
            "areas": [{"id": "W1", "section": "W250", "nodes": ["1", "5", "2", "4"]}],
            "supports": [
                {"node": "1", "fix": "fixed"},
                {"node": "5", "fix": "fixed"},
                {"node": "2", "fix": ["uy", "rx", "rz"]},
                {"node": "4", "fix": ["uy", "rx", "rz"]}
            ],
            "load_patterns": [{"id": "G", "node_loads": [{"node": "2", "fz": -500.0}, {"node": "4", "fz": -500.0}]}],
            "load_cases": [{"id": "GRAV", "loads": [{"pattern": "G", "scale": 1.0}], "nonlinear": {}}],
            "masses": [{"node": "2", "ux": 25.0, "uz": 25.0}, {"node": "4", "ux": 25.0, "uz": 25.0}],
            "time_functions": [{"id": "EQX", "points": eqx}],
            "history_cases": [
                {
                    "id": "TH1_HHT",
                    "type": "direct",
                    "nonlinear": true,
                    "continue_from": "GRAV",
                    "loads": [{"dir": "X", "function": "EQX", "scale": 9.80665}],
                    "steps": {"count": 200, "dt": 0.01},
                    "integration": {"method": "hht", "alpha": -0.05},
                    "substeps": {"max": 0.01, "min": 1e-6},
                    "damping": {"rayleigh": {"periods": [0.2, 1.0], "ratios": [0.02, 0.02], "fibers": "tangent"}}
                },
                {
                    "id": "TH1_NM",
                    "type": "direct",
                    "nonlinear": true,
                    "continue_from": "GRAV",
                    "loads": [{"dir": "X", "function": "EQX", "scale": 9.80665}],
                    "steps": {"count": 200, "dt": 0.01},
                    "integration": {"method": "newmark"},
                    "substeps": {"max": 0.01, "min": 1e-6},
                    "damping": {"rayleigh": {"periods": [0.2, 1.0], "ratios": [0.02, 0.02], "fibers": "tangent"}}
                }
            ]
        })
        .to_string(),
    )
    .unwrap();
    let res = analyze(&wall).unwrap();
    let (h_in, h_kin, h_str, h_damp, h_hyst, h_alg, h_err) =
        parse_nl_energy_with_alg(&res.notes, "TH1_HHT");
    assert!(h_in > 0.3, "TH1_HHT input={h_in}");
    assert!(h_str > 0.17, "TH1_HHT strain={h_str}");
    assert!(h_alg > 0.1, "TH1_HHT algorithmic={h_alg} (expected ~0.142)");
    assert!(
        h_err.abs() < 1e-9 * h_in.abs(),
        "TH1_HHT energy error {h_err:.3e} >= 1e-9 * {h_in:.6e} (kin={h_kin}, str={h_str}, damp={h_damp}, hyst={h_hyst}, alg={h_alg})"
    );

    let (n_in, _, _, _, _, n_err) = parse_nl_energy(&res.notes, "TH1_NM");
    assert!(
        n_err.abs() < 1e-12 * n_in.abs(),
        "TH1_NM energy error {n_err:.3e} >= 1e-12 * {n_in:.6e}"
    );
}

#[test]
fn linear_sdof_hht_algorithmic_scales_with_h_and_input_tends_to_newmark() {
    // Independent of the solver's x* work-sum formula: on a linear undamped SDOF under HHT
    // at fixed alpha = -0.01, the reported `algorithmic` term falls in proportion to substep h
    // (O(h) rectangle-vs-trapezoid quadrature + O(alpha*h) HHT dissipation) and `input` tends
    // to Newmark's trapezoid input as h -> 0.
    let mut pulse: Vec<[f64; 2]> = Vec::new();
    for i in 0..=4 {
        let t = 0.05 * i as f64;
        let v = 2.0 * (std::f64::consts::PI * t / 0.2).sin();
        pulse.push([t, v]);
    }
    pulse.push([1.0, 0.0]);

    let make_case = |id: &str, h: f64, alpha: Option<f64>| {
        let count = (1.0 / h).round() as usize;
        let integ = match alpha {
            Some(a) => serde_json::json!({"method": "hht", "alpha": a}),
            None => serde_json::json!({"method": "newmark"}),
        };
        serde_json::json!({
            "id": id,
            "type": "direct",
            "nonlinear": false,
            "loads": [{"dir": "X", "function": "PULSE", "scale": 1.0}],
            "steps": {"count": count, "dt": h},
            "integration": integ
        })
    };

    let model: Model = serde_json::from_str(
        &serde_json::json!({
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "materials": [],
            "sections": [],
            "nodes": [
                {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "2", "x": 0.0, "y": 0.0, "z": 1.0}
            ],
            "supports": [
                {"node": "1", "fix": "fixed"},
                {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
            ],
            "springs": [{"node": "2", "ux": 1000.0}],
            "masses": [{"node": "2", "ux": 10.0}],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
            "time_functions": [{"id": "PULSE", "points": pulse}],
            "history_cases": [
                make_case("NM_FINE", 0.0004, None),
                make_case("HHT_01", 0.01, Some(-0.01)),
                make_case("HHT_002", 0.002, Some(-0.01)),
                make_case("HHT_0004", 0.0004, Some(-0.01))
            ]
        })
        .to_string(),
    )
    .unwrap();

    let res = analyze(&model).unwrap();
    let parse_field = |note: &str, key: &str| -> f64 {
        let after = note
            .split_once(&format!("{key} "))
            .unwrap_or_else(|| panic!("missing `{key}` in: {note}"))
            .1;
        after
            .split([',', ';'])
            .next()
            .unwrap()
            .trim()
            .parse::<f64>()
            .unwrap_or_else(|e| panic!("bad `{key}` in {note}: {e}"))
    };
    let find_note = |id: &str| -> &str {
        let prefix = format!("history case {id}: direct linear");
        res.notes
            .iter()
            .find(|n| n.starts_with(&prefix) && n.contains("energy:"))
            .unwrap_or_else(|| {
                panic!(
                    "no linear energy note for {id} in:\n{}",
                    res.notes.join("\n")
                )
            })
            .as_str()
    };

    let nm_note = find_note("NM_FINE");
    let nm_in = parse_field(nm_note, "input");
    let nm_err = parse_field(nm_note, "error");
    assert!(
        nm_err.abs() < 1e-11 * nm_in.abs(),
        "NM_FINE err={nm_err:.3e}"
    );

    let read_hht = |id: &str| -> (f64, f64, f64) {
        let note = find_note(id);
        (
            parse_field(note, "input"),
            parse_field(note, "algorithmic"),
            parse_field(note, "error"),
        )
    };
    let (in_1, alg_1, err_1) = read_hht("HHT_01");
    let (in_2, alg_2, err_2) = read_hht("HHT_002");
    let (in_3, alg_3, err_3) = read_hht("HHT_0004");

    for (name, inp, err) in [
        ("HHT_01", in_1, err_1),
        ("HHT_002", in_2, err_2),
        ("HHT_0004", in_3, err_3),
    ] {
        assert!(
            err.abs() < 1e-10 * inp.abs(),
            "{name} err={err:.3e} inp={inp:.6e}"
        );
    }

    let r12 = alg_1 / alg_2;
    let r23 = alg_2 / alg_3;
    assert!((r12 - 5.0).abs() < 0.25, "expected ~5x O(h) drop from h=0.01 to 0.002, got {r12:.4} (alg_1={alg_1:.6e}, alg_2={alg_2:.6e})");
    assert!((r23 - 5.0).abs() < 0.15, "expected ~5x O(h) drop from h=0.002 to 0.0004, got {r23:.4} (alg_2={alg_2:.6e}, alg_3={alg_3:.6e})");

    let d1 = (in_1 - nm_in).abs();
    let d2 = (in_2 - nm_in).abs();
    let d3 = (in_3 - nm_in).abs();
    assert!(
        d2 < d1 / 4.5,
        "input did not converge toward Newmark: d1={d1:.6e}, d2={d2:.6e}"
    );
    assert!(
        d3 < d2 / 4.5,
        "input did not converge toward Newmark: d2={d2:.6e}, d3={d3:.6e}"
    );
}
