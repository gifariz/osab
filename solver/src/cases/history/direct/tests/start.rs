use super::*;

#[test]
fn nonlinear_hht_energy_matches_oracle_from_rest_and_continued_to_1e_9() {
    // 1-DOF guided elastic column + bilinear kinematic plastic link under HHT (alpha = -0.1):
    // checks every EnergyBalance term in full f64 precision against an independent 1-DOF HHT
    // oracle to 1e-9 relative, both from rest and continued from a yielded static push.
    let e_mod = 25_000_000.0_f64;
    let nu = 0.2_f64;
    let g = e_mod / (2.0 * (1.0 + nu));
    let l = 4.0_f64;
    let i_sec = 0.2_f64.powi(4) / 12.0;
    let k_f = 620.5321683876093_f64;
    let a_s = l / (g * (1.0 / k_f - l.powi(3) / (12.0 * e_mod * i_sec)));
    let mass = 20.0_f64;
    let k0_link = 2000.0_f64;
    let a0_ray = 0.2_f64;
    let a1_ray = 0.002_f64;
    let c_damp = a0_ray * mass + a1_ray * (k_f + k0_link);
    let alpha = -0.1_f64;
    let w = 1.0 - alpha;
    let gamma = 0.5 - alpha;
    let beta = 0.25 * (1.0 - alpha).powi(2);
    let dt = 0.01_f64;
    let n_steps = 100usize;
    let points: Vec<[f64; 2]> = (0..=n_steps)
        .map(|k| {
            let t = k as f64 * dt;
            let ag = 4.0 * (2.0 * std::f64::consts::PI * t / 0.5).sin();
            [t, ag]
        })
        .collect();

    let make_model = |continue_from: bool| -> Model {
        let mut hcase = json!({
            "id": "HHT",
            "type": "direct",
            "nonlinear": true,
            "loads": [{"dir": "X", "function": "SINE", "scale": 1.0}],
            "steps": {"count": n_steps, "dt": dt},
            "integration": {"method": "hht", "alpha": alpha},
            "tolerance": 1e-12,
            "damping": {"rayleigh": {"mass": a0_ray, "stiffness": a1_ray}}
        });
        if continue_from {
            hcase["continue_from"] = json!("PRE");
        }
        let f_push = k_f * 0.02 + 30.0;
        Model::from_json(
            &json!({
                "version": 5,
                "materials": [{"id": "C", "E": e_mod, "nu": nu, "weight": 0.0}],
                "sections": [{"id": "S", "A": 0.04, "I22": i_sec, "I33": i_sec, "As2": a_s, "As3": a_s, "J": 0.0001}],
                "nodes": [
                    {"id": "base", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "roof", "x": 0.0, "y": 0.0, "z": l},
                    {"id": "anchor", "x": -1.0, "y": 0.0, "z": l}
                ],
                "frames": [{"id": "col", "type": "frame", "nodes": ["base", "roof"], "material": "C", "section": "S"}],
                "link_properties": [{
                    "id": "LP",
                    "stiffness": {"U1": k0_link},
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
                "load_patterns": [{"id": "PUSH", "node_loads": [{"node": "roof", "fx": f_push}]}],
                "load_cases": [{"id": "PRE", "loads": [{"pattern": "PUSH"}], "nonlinear": {}}],
                "time_functions": [{"id": "SINE", "points": points}],
                "history_cases": [hcase]
            })
            .to_string(),
        )
        .unwrap()
    };

    // Independent 1-DOF HHT oracle returning EnergyBalance.
    let oracle = |u0: f64, z0: f64, p_static: f64| -> EnergyBalance {
        let f0 = 1000.0 * u0 + 1000.0 * z0;
        let e_el_link_0 = 0.5 * f0 * f0 / k0_link;
        let e_el_0 = 0.5 * k_f * u0 * u0 + e_el_link_0;
        let mut u = u0;
        let mut v = 0.0_f64;
        let mut a = 0.0_f64;
        let mut z = z0;
        let mut f_prev = f0;
        let mut work_in = e_el_0;
        let mut work_damp = 0.0_f64;
        let mut work_inertia = 0.0_f64;
        let mut work_restore = e_el_0;
        let mut comp_work = e_el_link_0;
        let c_m = 1.0 / (beta * dt * dt);
        let c_c = gamma / (beta * dt);

        for k in 0..n_steps {
            let q0 = p_static - mass * points[k][1];
            let q1 = p_static - mass * points[k + 1][1];
            let q_star = w * q1 + (1.0 - w) * q0;
            let u_tilde = dt * v + (0.5 - beta) * dt * dt * a;
            let v_pred = v + (1.0 - gamma) * dt * a;
            let mut du = 0.0_f64;
            for _ in 0..30 {
                let a1 = (du - u_tilde) * c_m;
                let v1 = v_pred + gamma * dt * a1;
                let u_s = u + w * du;
                let v_s = w * v1 + (1.0 - w) * v;
                let z_s = (z + (u_s - u)).clamp(-0.01, 0.01);
                let f_s = 1000.0 * u_s + 1000.0 * z_s;
                let kt = if z_s > -0.01 && z_s < 0.01 {
                    2000.0
                } else {
                    1000.0
                };
                let r = q_star - (mass * a1 + c_damp * v_s + k_f * u_s + f_s);
                if r.abs() < 1e-13 {
                    break;
                }
                du += r / (mass * c_m + w * c_c * c_damp + w * (k_f + kt));
            }
            let a1 = (du - u_tilde) * c_m;
            let v1 = v_pred + gamma * dt * a1;
            let u1 = u + du;
            let u_s = u + w * du;
            let v_s = w * v1 + (1.0 - w) * v;
            let z_s = (z + (u_s - u)).clamp(-0.01, 0.01);
            let f_s = 1000.0 * u_s + 1000.0 * z_s;
            let z1 = (z + du).clamp(-0.01, 0.01);
            let f1 = 1000.0 * u1 + 1000.0 * z1;

            work_in += q_star * du;
            work_damp += (c_damp * v_s) * du;
            work_inertia += (mass * a1) * du;
            work_restore += (k_f * u_s + f_s) * du;
            comp_work += 0.5 * (f_prev + f1) * du;

            u = u1;
            v = v1;
            a = a1;
            z = z1;
            f_prev = f1;
        }
        let kinetic = 0.5 * mass * v * v;
        let e_el_link = 0.5 * f_prev * f_prev / k0_link;
        let strain = 0.5 * k_f * u * u + e_el_link;
        let hysteretic = comp_work - e_el_link;
        let algorithmic = (work_inertia - kinetic) + (work_restore - (strain + hysteretic));
        let error = work_in - (kinetic + strain + work_damp + hysteretic + algorithmic);
        EnergyBalance {
            input: work_in,
            kinetic,
            strain,
            damping: work_damp,
            hysteretic,
            fiber_hysteretic: 0.0,
            algorithmic,
            error,
        }
    };

    // Case 1: from rest via run_nonlinear_kinematics (full f64 EnergyBalance).
    let m_rest = make_model(false);
    let (_, _, e_rest, stopped, _) = run_nonlinear_kinematics(&m_rest, "HHT", None).unwrap();
    assert!(stopped.is_none());
    let o_rest = oracle(0.0, 0.0, 0.0);

    // Case 2: continued from yielded static push via NonlinearState::from_continued + stepper.
    let m_cont = make_model(true);
    let (prepared, _) = crate::prepare::prepare(&m_cont).unwrap();
    let mut clock = crate::timing::Clock::new();
    let mut notes = Vec::new();
    let options = crate::RunOptions::from_setters();
    let mut setup =
        crate::run::setup::Setup::build(&prepared, &mut notes, &mut clock, &options, None).unwrap();
    let mut run_state = crate::later::RunState::default();
    let _system = setup
        .stiffness
        .factorize(&mut setup.structure, &mut run_state, &mut notes, &mut clock)
        .unwrap();
    let f_push = k_f * 0.02 + 30.0;
    let roof_idx = prepared
        .nodes
        .iter()
        .position(|n| n.id.0 == "roof")
        .unwrap();
    let mut u_full = vec![0.0; setup.n_nodes * NDF];
    u_full[roof_idx * NDF] = 0.02;
    let laws = setup.structure.laws.as_ref().unwrap();
    let mut kept = laws.fresh();
    for (i, c) in laws.components.iter().enumerate() {
        if let Law::Memory(hyst) = &c.law {
            let d1 = c.deformation(&u_full);
            let m = kept.memory[i].as_ref().unwrap();
            let t = hyst.respond(m, kept.d[i], d1);
            kept.memory[i] = Some(t.memory);
            kept.d[i] = d1;
        }
    }
    let mut q_carried = vec![0.0; setup.structure.map.n_eq];
    let eq_roof = setup.structure.map.eq[roof_idx * NDF].unwrap();
    q_carried[eq_roof] = f_push;
    let continued = ContinuedHistory {
        stage: None,
        u: u_full,
        loads: crate::loads::Loaded {
            id: Id("PRE".into()),
            combination: None,
            nodal: Vec::new(),
            elem_loads: Vec::new(),
            applied_member: Vec::new(),
            fixed: Vec::new(),
            shell_loads: Vec::new(),
            lateral: Vec::new(),
            wind_response: Vec::new(),
        },
        rhs: q_carried,
        kept: Some(kept),
        geometric: None,
    };
    let case = &prepared.history_cases[0];
    let masses = direct_masses(&setup.structure, case).unwrap();
    let (sources, _) =
        build_sources(&setup.structure, case, &masses, setup.inactive, "HHT").unwrap();
    let (mut stepper, _) = build_nonlinear_direct(
        &setup.structure,
        &setup.stiffness.blocks,
        setup.first_order.as_ref(),
        &[],
        case,
        &masses,
        None,
        64 * 1024 * 1024,
        Some(&continued),
        setup.structure.resources,
        "HHT",
    )
    .unwrap();
    let mut state = NonlinearState::from_continued(
        &setup.structure,
        &stepper,
        setup.structure.laws.as_ref(),
        &continued,
    );
    // At t = 0 before any step, algorithmic and error must both be zero.
    let e0 = stepper.energy(&state);
    assert!(
        e0.algorithmic.abs() < 1e-15,
        "t=0 algorithmic={}",
        e0.algorithmic
    );
    assert!(e0.error.abs() < 1e-15, "t=0 error={}", e0.error);

    let mut h_cur = dt;
    for k in 0..n_steps {
        let ta = k as f64 * dt;
        let tb = (k + 1) as f64 * dt;
        stepper
            .advance_span(
                ta,
                tb,
                dt,
                dt,
                1e-8,
                &mut h_cur,
                &sources,
                Some(&continued.rhs),
                &mut state,
                "HHT",
            )
            .unwrap()
            .unwrap();
    }
    let e_cont = stepper.energy(&state);
    let o_cont = oracle(0.02, 0.01, f_push);

    for (label, got, want) in [("HHT_REST", e_rest, o_rest), ("HHT_CONT", e_cont, o_cont)] {
        assert!(
            got.error.abs() < 1e-9 * got.input.abs(),
            "{label} error={:.3e}, input={:.6e}",
            got.error,
            got.input
        );
        for (term, g_val, w_val) in [
            ("input", got.input, want.input),
            ("kinetic", got.kinetic, want.kinetic),
            ("strain", got.strain, want.strain),
            ("damping", got.damping, want.damping),
            ("hysteretic", got.hysteretic, want.hysteretic),
            ("algorithmic", got.algorithmic, want.algorithmic),
        ] {
            let rel = (g_val - w_val).abs() / w_val.abs().max(1e-12);
            assert!(
                rel < 1e-9,
                "{label} {term}: got={g_val:.12e} want={w_val:.12e} rel={rel:.3e}"
            );
        }
    }
}

/// C4b: a history in two pieces equals the same history in one piece to round-off, its memory, velocities and
/// load carried across the join, and the energy balance closes across it (the start holds the kinetic and
/// stored energy there). Without damping and with the same Rayleigh damping in both pieces; with damping only
/// in A the start of B is out of balance by A's damping force there, and the run log says by how much.
#[test]
fn a_history_in_two_pieces_equals_one_piece() {
    let rayleigh = json!({"rayleigh": {"mass": 0.3, "stiffness": 0.002}});
    for (damping, label) in [
        (serde_json::Value::Null, "undamped"),
        (rayleigh.clone(), "Rayleigh"),
    ] {
        let (log, lines) = kept_log(false);
        let (results, _) = run_with_log(&pieces_model(damping.clone(), damping.clone()), log);
        let (one, one_summary) = rows_of(&results, "ONE");
        let (a, _) = rows_of(&results, "A");
        let (b, b_summary) = rows_of(&results, "B");
        assert_eq!((one.len(), a.len(), b.len()), (401, 201, 201));
        assert_eq!(
            a[..],
            one[..201],
            "{label}: A is ONE's first half to the bit"
        );
        let peak = one.iter().flatten().fold(0.0f64, |m, x| m.max(x.abs()));
        let mut largest = 0.0f64;
        for k in 0..=200 {
            for (x, y) in b[k].iter().zip(&one[200 + k]) {
                largest = largest.max((x - y).abs());
            }
        }
        let same_bits = (0..=200).all(|k| b[k] == one[200 + k]);
        println!(
            "{label}: largest difference {largest:.3e} of a peak {peak:.3e} ({:.3e}), bit for bit {same_bits}\n  \
             ONE: {one_summary}\n  B: {b_summary}",
            largest / peak
        );
        assert!(largest <= 1e-9 * peak, "{label}: {largest:e} of {peak:e}");
        // B's energy balance closes like ONE's (its start holds the energy at the join).
        let input = number_after(&b_summary, "input ");
        let error = number_after(&b_summary, "error ");
        let one_error = number_after(&one_summary, "error ");
        assert!(
            error.abs() <= 1e-6 * input.abs() + 2.0 * one_error.abs(),
            "{b_summary}"
        );
        let lines = lines.lock().unwrap();
        let start = lines
            .iter()
            .find(|l| l.starts_with("history case B: starts from the end of A (t = 2.000000 s)"))
            .unwrap_or_else(|| panic!("the start's line in {lines:?}"));
        assert!(start.contains("out of balance there by 0.000e0"), "{start}");
    }
    // Damping in A only: B's start is out of balance by A's damping force at the join.
    let (log, lines) = kept_log(false);
    run_with_log(&pieces_model(rayleigh, serde_json::Value::Null), log);
    let lines = lines.lock().unwrap();
    let start = lines
        .iter()
        .find(|l| l.starts_with("history case B: starts from the end of A"))
        .expect("the start's line");
    assert!(
        number_after(start, "out of balance there by ") > 0.0,
        "{start}"
    );
}

/// C4b: P-Delta from rest. A cantilever (EI 2,500 kN m2, 4 m: 3 EI / L^3 = 117.19 kN/m) with the model's
/// P-Delta load, 40 kN down at its top, on the chord (P / L = 10 kN/m), pushed slowly to 5 kN and held, damped:
/// its top settles at 5 / (117.19 - 10) with `"geometry": "p-delta"` and at 5 / 117.19 without, by hand. A
/// history continuing it keeps its P-Delta stiffness: the same top.
#[test]
fn p_delta_from_rest_takes_the_models_p_delta_loads() {
    let model = |geometry: Option<&str>| {
        let mut case = json!({
            "id": "PUSH", "type": "direct", "nonlinear": true,
            "loads": [{"pattern": "LAT", "function": "RAMP"}],
            "steps": {"count": 400, "dt": 0.1}, "tolerance": 1e-10,
            "damping": {"rayleigh": {"mass": 2.0}}
        });
        if let Some(g) = geometry {
            case["geometry"] = json!(g);
        }
        let held = json!({
            "id": "HELD", "type": "direct", "nonlinear": true, "continue_from": "PUSH",
            "loads": [{"pattern": "LAT", "function": "ZERO"}],
            "steps": {"count": 50, "dt": 0.1}, "tolerance": 1e-10,
            "damping": {"rayleigh": {"mass": 2.0}}
        });
        Model::from_json(
            &json!({
                "version": 5,
                "materials": [{"id": "C", "E": 25_000_000.0, "nu": 0.2, "weight": 0.0}],
                "sections": [{"id": "S", "A": 0.04, "I22": 1e-4, "I33": 1e-4, "J": 1e-4}],
                "nodes": [{"id": "base"}, {"id": "top", "z": 4.0}],
                "frames": [{"id": "col", "type": "frame", "nodes": ["base", "top"], "material": "C",
                            "section": "S"}],
                "supports": [{"node": "base", "fix": "fixed"},
                             {"node": "top", "fix": ["uy", "rx", "rz"]}],
                "masses": [{"node": "top", "ux": 1.0}],
                "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true,
                                "lump_at_stories": false},
                "monitors": [{"id": "top_ux", "joint": "top", "dof": "UX"}],
                "load_patterns": [
                    {"id": "AX", "node_loads": [{"node": "top", "fz": -40.0}]},
                    {"id": "LAT", "node_loads": [{"node": "top", "fx": 5.0}]}
                ],
                "load_cases": [],
                "p_delta": {"method": "loads", "loads": [{"pattern": "AX", "scale": 1.0}],
                            "geometric_stiffness": "chord-only"},
                "time_functions": [
                    {"id": "RAMP", "points": [[0.0, 0.0], [20.0, 1.0], [40.0, 1.0]]},
                    {"id": "ZERO", "points": [[0.0, 0.0], [5.0, 0.0]]}
                ],
                "history_cases": [case, held]
            })
            .to_string(),
        )
        .unwrap()
    };
    let k0 = 3.0 * 25_000_000.0 * 1e-4 / 64.0;
    for (geometry, k) in [(None, k0), (Some("p-delta"), k0 - 40.0 / 4.0)] {
        let results = crate::analyze(&model(geometry)).unwrap();
        let (push, summary) = rows_of(&results, "PUSH");
        let (held, _) = rows_of(&results, "HELD");
        let top = push.last().unwrap()[0];
        println!(
            "{geometry:?}: top {top:.9e}, by hand {:.9e}; {summary}",
            5.0 / k
        );
        assert!(
            (top - 5.0 / k).abs() <= 1e-6 * (5.0 / k),
            "{geometry:?}: {top} against {}",
            5.0 / k
        );
        let kept = held.last().unwrap()[0];
        assert!(
            (kept - 5.0 / k).abs() <= 1e-6 * (5.0 / k),
            "{geometry:?}: held {kept}"
        );
    }
}

/// C4b's refusals by name: a history continuing a modal or linear history, one that comes later, one set not
/// to run, a geometry differing from the history it keeps; P-Delta from rest without P-Delta loads.
#[test]
fn a_history_continuing_a_history_is_refused_by_name() {
    let refused = |edit: &dyn Fn(&mut serde_json::Value)| {
        let mut m = serde_json::to_value(pieces_model(
            serde_json::Value::Null,
            serde_json::Value::Null,
        ))
        .unwrap();
        edit(&mut m);
        match Model::from_json(&m.to_string()) {
            Err(Error::Invalid(e)) => e,
            other => panic!("expected a refusal: {other:?}"),
        }
    };
    assert_eq!(
        refused(&|m| m["history_cases"][1]["nonlinear"] = json!(false)),
        "history case B: continue_from names A, a history case that is not a nonlinear direct history (a \
         history continues a nonlinear static case or a nonlinear direct history)"
    );
    assert_eq!(
        refused(&|m| {
            let cases = m["history_cases"].as_array_mut().unwrap();
            cases.swap(1, 2);
        }),
        "history case B: continue_from names A, which does not come before it (a history continues a history \
         that runs before it in this run, in the model's order)"
    );
    // A history case cannot be set not to run, so a source always runs in the run.
    assert_eq!(
        refused(&|m| m["not_run"] = json!(["A"])),
        "not_run: unknown case A"
    );
    assert_eq!(
        refused(&|m| m["history_cases"][2]["geometry"] = json!("p-delta")),
        "history case B: geometry differs from A's, which it keeps (a history continuing a history keeps its \
         P-Delta stiffness: leave geometry out)"
    );
    assert_eq!(
        refused(&|m| m["history_cases"][0]["geometry"] = json!("p-delta")),
        "history case ONE: geometry \"p-delta\" from rest takes the model's P-Delta loads, and the model has none \
         (p_delta with method \"loads\")"
    );
}

/// C4b chains + S1-b side-by-side stretches: histories continuing a direct history (including a
/// chain continuing a history in the same side-by-side stretch) give the exact same results and
/// notes side by side as one at a time.
#[test]
fn continued_direct_histories_match_serial_when_run_side_by_side() {
    let mut v = serde_json::to_value(pieces_model(
        serde_json::Value::Null,
        serde_json::Value::Null,
    ))
    .unwrap();
    let cases = v["history_cases"].as_array_mut().unwrap();
    // Keep ONE and A (from rest: first side-by-side stretch), B (continues A), add B2 (continues A)
    // and C (continues B, inside the second side-by-side stretch).
    let mut b2 = cases[2].clone();
    b2["id"] = json!("B2");
    let mut c = cases[2].clone();
    c["id"] = json!("C");
    c["continue_from"] = json!("B");
    cases.push(b2);
    cases.push(c);
    let model = Model::from_json(&v.to_string()).unwrap();

    let run = |setting: usize| {
        let mut opts = crate::RunOptions::default();
        opts.resources.threads = crate::Setting::Value(4);
        opts.resources.available = crate::Setting::Value(Some(8 << 30));
        opts.history_side_by_side = crate::Setting::Value(setting);
        let mut out = Vec::new();
        let mut results = crate::analyze_with(&model, &opts, &mut |r| {
            out.push(r);
            Ok(())
        })
        .unwrap();
        results.cases = out;
        results
    };

    let serial = run(1);
    let parallel = run(0);
    assert_eq!(serial.notes, parallel.notes);
    assert_eq!(serial.to_json(), parallel.to_json());
    assert!(
        serial
            .notes
            .iter()
            .any(|n| n.starts_with("history case C: direct nonlinear")),
        "{:?}",
        serial.notes
    );
}
