use super::*;

#[test]
fn hht_gap_step_matches_oracle_to_1e_12() {
    use crate::prepare::prepare;
    use crate::run::setup::Setup;
    use crate::timing::Clock;

    let link_prop = json!({
        "id": "LP",
        "stiffness": {"U1": 0.0},
        "nonlinear": {
            "U1": {"law": "gap", "stiffness": 2000.0, "opening": 0.003}
        }
    });
    let model = column_with_link_model(
        link_prop,
        json!([{"id": "F", "points": [[0.0, 0.0], [0.02, 1.0]]}]),
        json!([{
            "id": "HHT_GAP",
            "type": "direct",
            "nonlinear": true,
            "loads": [{"dir": "X", "function": "F", "scale": 1.0}],
            "steps": {"count": 1, "dt": 0.02},
            "integration": {"method": "hht", "alpha": -0.1},
            "tolerance": 1e-13
        }]),
    );

    let (prepared, _) = prepare(&model).unwrap();
    let mut clock = Clock::new();
    let mut notes = Vec::new();
    let options = crate::RunOptions::from_setters();
    let setup = Setup::build(&prepared, &mut notes, &mut clock, &options, None).unwrap();
    let case = &prepared.history_cases[0];
    let what = format!("history case {}", case.id);
    let masses = direct_masses(&setup.structure, case).unwrap();
    let (mut stepper, _) = build_nonlinear_direct(
        &setup.structure,
        &setup.stiffness.blocks,
        setup.first_order.as_ref(),
        &[],
        case,
        &masses,
        None,
        64 * 1024 * 1024,
        None,
        setup.structure.resources,
        &what,
    )
    .unwrap();

    let roof_idx = setup.structure.node_index[&Id("roof".into())];
    let eq = setup.structure.map.eq[roof_idx * NDF].expect("roof UX active");
    let n_eq = setup.structure.map.n_eq;
    let mut state = NonlinearState::rest(n_eq, setup.structure.laws.as_ref());
    state.u[eq] = -0.0035;
    state.v[eq] = -0.105;
    state.a[eq] = -1.5;
    state.comp_d[0] = state.u[eq];
    state.comp_force[0] = 2000.0 * (state.u[eq] + 0.003);

    let mut q = vec![0.0; n_eq];
    q[eq] = -34.0;
    let iters = stepper
        .advance(0.02, &q, &q, &mut state, &what)
        .unwrap()
        .expect("HHT gap step must converge");

    let u1 = state.u[eq];
    let v1 = state.v[eq];
    let a1 = state.a[eq];
    let f1 = state.comp_force[0];

    let refs = [
        ("u1", -0.005863786639567281, u1),
        ("v1", -0.13140859235378002, v1),
        ("a1", -1.2007160294816686, a1),
        ("F_g(u1)", -5.727573279134562, f1),
    ];
    println!("HHT gap step converged in {iters} Newton iter(s):");
    for (name, r, v) in refs {
        let rel = (v - r).abs() / r.abs();
        println!("  {name:8}: ref={r:.15e} got={v:.15e} rel={rel:.3e}");
        assert!(rel <= 1e-12, "HHT gap {name} rel diff {rel:.3e} > 1e-12");
    }
}

#[test]
fn newmark_nonlinear_independent_energy_balance_closes() {
    let link_prop = json!({
        "id": "LP",
        "stiffness": {"U1": 1500.0},
        "nonlinear": {
            "U1": {
                "law": "plastic",
                "points": [[-0.04, -50.0], [-0.01, -20.0], [0.0, 0.0], [0.01, 20.0], [0.04, 50.0]],
                "hysteresis": "kinematic"
            }
        }
    });
    let harmonic: Vec<[f64; 2]> = (0..=400)
        .map(|k| {
            let t = k as f64 * 0.01;
            let env = (std::f64::consts::PI * t / 4.0).sin();
            [t, env * (2.0 * std::f64::consts::PI * t / 0.8).sin()]
        })
        .collect();
    let model = column_with_link_model(
        link_prop,
        json!([{"id": "HARM", "points": harmonic}]),
        json!([
            {
                "id": "NL_UNDAMP_TIGHT",
                "type": "direct",
                "nonlinear": true,
                "loads": [{"dir": "X", "function": "HARM", "scale": 4.0}],
                "steps": {"count": 400, "dt": 0.01},
                "tolerance": 1e-12
            },
            {
                "id": "NL_DAMP_DEFAULT",
                "type": "direct",
                "nonlinear": true,
                "loads": [{"dir": "X", "function": "HARM", "scale": 4.0}],
                "steps": {"count": 800, "dt": 0.005},
                "damping": {"rayleigh": {"mass": 0.0, "stiffness": 0.018}}
            },
            {
                "id": "NL_DAMP_TIGHT",
                "type": "direct",
                "nonlinear": true,
                "loads": [{"dir": "X", "function": "HARM", "scale": 4.0}],
                "steps": {"count": 800, "dt": 0.005},
                "damping": {"rayleigh": {"mass": 0.0, "stiffness": 0.018}},
                "tolerance": 1e-12
            }
        ]),
    );

    for (cid, bound) in [
        ("NL_UNDAMP_TIGHT", 1e-12),
        ("NL_DAMP_DEFAULT", 1e-12),
        ("NL_DAMP_TIGHT", 1e-12),
    ] {
        let (_, _, e, stopped, _) = run_nonlinear_kinematics(&model, cid, None).unwrap();
        assert!(stopped.is_none(), "{cid} stopped unexpectedly: {stopped:?}");
        assert!(e.input > 1.0, "{cid} input energy too small: {}", e.input);
        assert!(
            e.hysteretic > 1.0,
            "{cid} hysteretic energy must be nonzero: {}",
            e.hysteretic
        );
        assert_eq!(e.algorithmic, 0.0);
        let rel = e.error.abs() / e.input.abs();
        println!(
            "{cid:16}: in={:.6e} ek={:.6e} es={:.6e} damp={:.6e} hyst={:.6e} err={:.3e} rel={rel:.3e}",
            e.input, e.kinetic, e.strain, e.damping, e.hysteretic, e.error
        );
        assert!(
            rel <= bound,
            "{cid} independent energy rel error {rel:.3e} > {bound:.1e}"
        );
    }
}

#[test]
fn nonlinear_direct_stops_cleanly_on_nonconvergence() {
    // 1) Forced 1-iteration limit stops on the first yielding step and keeps reached steps.
    let link_prop = json!({
        "id": "LP",
        "stiffness": {"U1": 1500.0},
        "nonlinear": {
            "U1": {
                "law": "plastic",
                "points": [[-0.04, -50.0], [-0.01, -20.0], [0.0, 0.0], [0.01, 20.0], [0.04, 50.0]],
                "hysteresis": "kinematic"
            }
        }
    });
    let ramp = json!([{"id": "RAMP", "points": [[0.0, 0.0], [0.5, 5.0], [1.0, 5.0]]}]);
    let model_one = column_with_link_model(
        link_prop,
        ramp,
        json!([{
            "id": "ONE_ITER",
            "type": "direct",
            "nonlinear": true,
            "loads": [{"dir": "X", "function": "RAMP", "scale": 1.0}],
            "steps": {"count": 100, "dt": 0.01},
            "substeps": {"min": 0.01}
        }]),
    );
    let (samples, _, _, stopped, _) =
        run_nonlinear_kinematics(&model_one, "ONE_ITER", Some(1)).unwrap();
    let reason = stopped.expect("1 Newton iteration must fail on first yield step");
    println!("ONE_ITER stopped after {} samples: {reason}", samples.len());
    assert!(samples.len() > 1 && samples.len() < 101);
    assert!(reason.contains("1 Newton iterations"));
}

#[test]
fn four_iterations_without_progress_can_still_reach_balance() {
    let model = recovery_model(4, json!({"stall": 4}));
    let (summary, progress, _) = summary_and_progress(&model, "RECOVER");
    assert_eq!(progress.len(), 1);
    assert!(
        progress[0].contains("accepted iterations 0 +  5,"),
        "{}",
        progress[0]
    );
    assert!(progress[0].contains("kink 0, halved 4)"), "{}", progress[0]);
    assert!(
        !summary.contains("stalled") && !summary.contains("stopped"),
        "{summary}"
    );
}

#[test]
fn missing_stall_allows_balance_on_iteration_thirty() {
    let model = recovery_model(29, json!({"newton": 30}));
    let (summary, progress, _) = summary_and_progress(&model, "RECOVER");
    assert_eq!(progress.len(), 1);
    assert!(
        progress[0].contains("accepted iterations 0 + 30,"),
        "{}",
        progress[0]
    );
    assert!(!progress[0].contains("stalled"), "{}", progress[0]);
    assert!(
        !summary.contains("stalled") && !summary.contains("stopped"),
        "{summary}"
    );
}

#[test]
fn written_off_matches_missing_controls() {
    let run = |fields| summary_and_progress(&stall_model(fields), "STALL");
    let missing = run(json!({}));
    assert_eq!(run(json!({"iterations":{"stall":"off"}})), missing);
    assert_eq!(run(json!({"line_search":{"tolerance":0.1}})), missing);
    assert!(run(json!({"iterations":{"stall":4}})).0.contains("stalled"));
    let tighter = run(json!({"line_search":{"tolerance":0.01}}));
    assert_ne!(tighter.1, missing.1, "{}", missing.0);
}

/// The stall rule: the attempt at 0.1 s is given up after at least ten iterations
/// and at least `stall` in a row without a new lowest unbalance. The failed attempt
/// is counted in the summary and identified in progress. The next attempt converges
/// at half the size. When stall equals the cap, the cap still wins.
#[test]
fn a_stalling_substep_is_given_up_then_converges_at_half_size() {
    for (fields, stall) in [
        (json!({"iterations": {"stall": 4}}), 10),
        (json!({"iterations": {"stall": 2}}), 10),
        (json!({"iterations": {"stall": 12}}), 12),
    ] {
        let (summary, progress, _) = summary_and_progress(&stall_model(fields), "STALL");
        assert!(
            progress[0].starts_with("history case STALL: t    0.100000 s, h 1.000e-1 s, failed ")
                && progress[0].contains(&format!("iterations 0 + {stall:>2},"))
                && progress[0].contains(&format!("; failed: stalled after {stall} iterations (")),
            "{}",
            progress[0]
        );
        assert!(
            progress[1].starts_with("history case STALL: t    0.050000 s, h 5.000e-2 s, accepted ")
                && progress[1].contains("iterations 0 +  2,"),
            "{}",
            progress[1]
        );
        let at = summary.find(", stalled ").expect("the give-ups counted") + ", stalled ".len();
        let stalled: usize = summary[at..]
            .split(|c: char| !c.is_ascii_digit())
            .next()
            .unwrap()
            .parse()
            .unwrap();
        let failed = progress
            .iter()
            .filter(|l| l.contains("; failed: stalled after "))
            .count();
        assert_eq!(stalled, failed, "{summary}");
        assert!(
            summary.contains(&format!(" halving(s), stalled {stalled}, ")),
            "{summary}"
        );
        assert!(!summary.contains("stopped"), "{summary}");
    }
    // Omitting iterations gives the same cap failure and retry as a stall count of 40 out of 40.
    let capped = summary_and_progress(&stall_model(json!({"iterations": {"stall": 40}})), "STALL");
    assert_eq!(
        summary_and_progress(&stall_model(json!({})), "STALL"),
        capped
    );
    let (summary, progress, _) = capped;
    assert!(
        progress[0].contains("iterations 0 + 40,")
            && progress[0].contains("failed: did not converge in 40 Newton iterations"),
        "{}",
        progress[0]
    );
    assert!(!summary.contains("stalled"), "{summary}");
}

/// `iterations.newton` caps a substep's iterations (C3): 3 of them, the stall rule (4) never reached.
#[test]
fn newton_caps_the_iterations_of_a_substep() {
    let (_, progress, _) = summary_and_progress(
        &stall_model(json!({"iterations": {"newton": 3, "stall": 4}})),
        "STALL",
    );
    assert!(
        progress[0].contains("iterations 0 +  3,")
            && progress[0].contains("failed: did not converge in 3 Newton iterations"),
        "{}",
        progress[0]
    );
    // On the yielding link every substep that needs more than one iteration fails at one.
    let one = column_with_link_model(
        plastic_link("kinematic"),
        enveloped_sine(),
        json!([{
            "id": "YIELDING", "type": "direct", "nonlinear": true,
            "loads": [{"dir": "X", "function": "HARM", "scale": 4.0}],
            "steps": {"count": 200, "dt": 0.01},
            "iterations": {"newton": 1}
        }]),
    );
    let (summary, progress, _) = summary_and_progress(&one, "YIELDING");
    assert!(
        progress
            .iter()
            .all(|l| l.contains("iterations 0 +  0,") || l.contains("iterations 0 +  1,")),
        "{progress:?}"
    );
    assert!(summary.contains(" halving(s)"), "{summary}");
}

/// A history whose attempts converge without stalling runs to the byte as without the rule: the
/// yielding link with the rule off, with the stall count at the cap and with a count of four.
#[test]
fn a_history_that_never_stalls_is_bit_for_bit_without_the_rule() {
    let with = |fields: serde_json::Value| {
        let mut case = json!({
            "id": "YIELDING", "type": "direct", "nonlinear": true,
            "loads": [{"dir": "X", "function": "HARM", "scale": 4.0}],
            "steps": {"count": 200, "dt": 0.01}
        });
        for (k, v) in fields.as_object().unwrap() {
            case[k] = v.clone();
        }
        let model = column_with_link_model(plastic_link("takeda"), enveloped_sine(), json!([case]));
        run_with_log(&model, Default::default()).1
    };
    let default = with(json!({}));
    assert!(default.contains("history case YIELDING: direct nonlinear ("));
    assert!(!default.contains("stalled"));
    assert_eq!(with(json!({"iterations": {"stall": 40}})), default);
    assert_eq!(
        with(json!({"iterations": {"newton": 40, "stall": 4}, "line_search": {"trials": 38}})),
        default
    );
}

#[test]
fn carry_cannot_reuse_an_iterate_after_an_unbounded_start() {
    // The finite first step leaves a candidate within the carry limit.
    // At the next start the ground load overflows before any iterate is usable.
    let model = column_with_link_model(
        plastic_link("takeda"),
        json!([{"id":"JUMP", "points":[[0.0,0.0],[0.01,1.0],[0.02,1e308]]}]),
        json!([{
            "id":"JUMP", "type":"direct", "nonlinear":true,
            "loads":[{"dir":"X","function":"JUMP","scale":1.0}],
            "steps":{"count":2,"dt":0.01},
            "substeps":{"min":0.01,"max":0.01},
            "on_no_balance":{"action":"carry","limit":1.5,"in_a_row":2}
        }]),
    );
    let (summary, _, _) = summary_and_progress(&model, "JUMP");
    assert!(summary.contains("stopped at t = 0.020000 s (min substep 1.000e-2 s): the displacements grew without bound"), "{summary}");
    assert!(summary.contains("1 output steps, 1 substeps"), "{summary}");
    assert!(!summary.contains(", carried "), "{summary}");
}

/// C7: with nothing to carry, `on_no_balance` "carry" runs to the byte as "stop" (the yielding link; the
/// stalling link, whose halvings find balance at 0.05 s).
#[test]
fn carry_with_nothing_to_carry_runs_as_stop() {
    let carry = json!({"action": "carry", "limit": 0.5, "in_a_row": 3});
    let yielding = |on: serde_json::Value| {
        run_with_log(
            &k0_model(plastic_link("takeda"), 4.0, json!({"on_no_balance": on})),
            Default::default(),
        )
        .1
    };
    assert_eq!(yielding(carry.clone()), yielding(json!("stop")));
    let stalling = |on: serde_json::Value| {
        run_with_log(
            &stall_model(json!({"iterations": {"stall": 4}, "on_no_balance": on})),
            Default::default(),
        )
        .1
    };
    let stop = stalling(json!("stop"));
    assert!(stop.contains("stalled 1"), "a halving that finds balance");
    assert_eq!(stalling(carry), stop);
}

/// C7: the stalling link with its smallest substep at the output step (0.1 s): "stop" ends the case at 0.1 s;
/// "carry" accepts the attempt's best iterate (its start: every move raised the unbalance) at its relative
/// unbalance, counted in the summary line and the case's notes, logged with its time and size; `in_a_row` 1 stops
/// the case at the second in a row, with that reason.
#[test]
fn a_substep_without_balance_is_carried_up_to_in_a_row() {
    let at_dt = |on: serde_json::Value| {
        let (log, lines) = kept_log(false);
        let (results, _) = run_with_log(
            &stall_model(json!({"substeps": {"min": 0.1}, "on_no_balance": on})),
            log,
        );
        let (_, summary) = rows_of(&results, "STALL");
        let lines = lines.lock().unwrap().clone();
        (results, summary, lines)
    };
    let (_, stop, _) = at_dt(json!("stop"));
    assert!(stop.contains("stopped at t = 0.100000 s"), "{stop}");
    let (results, two, lines) = at_dt(json!({"action": "carry", "limit": 1.5, "in_a_row": 2}));
    println!("{two}");
    assert!(!two.contains("stopped"), "{two}");
    assert!(
        two.contains(", carried 2 (largest relative unbalance "),
        "{two}"
    );
    let carried: Vec<&String> = lines
        .iter()
        .filter(|l| l.contains(", carried at relative unbalance "))
        .collect();
    assert_eq!(carried.len(), 2, "{lines:?}");
    assert!(
        carried[0].starts_with("history case STALL: t    0.100000 s, h 1.000e-1 s, carried"),
        "{}",
        carried[0]
    );
    assert!(
        results.notes.iter().any(|n| n
            .starts_with("Warning: history case STALL: 2 substep(s) carried")
            && n.contains("energy error")),
        "{:?}",
        results.notes
    );
    let (_, one, _) = at_dt(json!({"action": "carry", "limit": 1.5, "in_a_row": 1}));
    assert!(
        one.contains("stopped at t = 0.200000 s (min substep 1.000e-1 s): 1 substep(s) carried in a row, the most on_no_balance allows"),
        "{one}"
    );
    assert!(one.contains(", carried 1 ("), "{one}");
    // A limit below the best iterate's unbalance carries nothing: as "stop".
    let (_, none, _) = at_dt(json!({"action": "carry", "limit": 0.01, "in_a_row": 2}));
    assert_eq!(none, stop);
}

/// Impose a deformation on an otherwise unloaded set of components and start
/// a history from the committed static state at those same displacements.
fn check_free_deformation(mut model: serde_json::Value, expected: usize) {
    use crate::cases::nonlinear_static::Static;
    use crate::nonlinear::Response;
    model["mass_source"] =
        json!({"elements":false,"joint_masses":true,"lateral_only":false,"lump_at_stories":false});
    model["time_functions"] = json!([{"id":"F","points":[[0,0],[1,1]]}]);
    model["history_cases"] = json!([{"id":"H","type":"direct","nonlinear":true,
        "loads":[{"dir":"X","function":"F","scale":1}],"steps":{"dt":0.01,"count":1}}]);
    let model = Model::from_json(&model.to_string()).unwrap();
    let (prepared, _) = crate::prepare::prepare(&model).unwrap();
    let setup = crate::run::setup::Setup::build(
        &prepared,
        &mut Vec::new(),
        &mut Default::default(),
        &crate::RunOptions::from_setters(),
        None,
    )
    .unwrap();
    let structure = &setup.structure;
    let laws = structure.laws.as_ref().unwrap();
    assert!(laws.components.len() >= expected);
    let case = &prepared.history_cases[0];
    let n = structure.map.n_eq;
    let zero = vec![0.; n];
    let u = vec![-0.00001; n];
    let full = scatter_displacements(structure, &u, setup.n_nodes);
    let masses = vec![[1.; NDF]; setup.n_nodes];
    let (stepper, _) = build_nonlinear_direct(
        structure,
        &setup.stiffness.blocks,
        None,
        &[],
        case,
        &masses,
        None,
        64 << 20,
        None,
        structure.resources,
        "H",
    )
    .unwrap();
    let mut reference = Vec::new();
    for fraction in [0., 1., 0.5] {
        let mut initial = laws.fresh();
        for (i, c) in laws.components.iter().enumerate() {
            initial.free[i] = fraction * c.deformation(&full);
        }
        let mut response = Static::new(
            structure,
            &setup.stiffness.blocks,
            None,
            None,
            &zero,
            None,
            structure.resources,
            &[],
        )
        .with_memory(Some(&initial));
        let mut r = zero.clone();
        response.trial(&u, 0., &mut r);
        response.commit();
        let continued = ContinuedHistory {
            stage: None,
            u: full.clone(),
            rhs: zero.clone(),
            kept: Some(response.kept().clone()),
            geometric: None,
            loads: Loaded {
                id: Id("S".into()),
                combination: None,
                nodal: vec![],
                elem_loads: vec![],
                applied_member: vec![],
                fixed: vec![],
                shell_loads: vec![],
                lateral: vec![],
                wind_response: vec![],
            },
        };
        let state = NonlinearState::from_continued(structure, &stepper, Some(laws), &continued);
        let mut residual = zero.clone();
        let trial = stepper.trial(
            Evaluation::Start,
            0.01,
            &zero,
            &state.u,
            &zero,
            &zero,
            &zero,
            &zero,
            &state.kept,
            &mut residual,
        );
        let forces = state
            .comp_force
            .iter()
            .chain(&trial.f_restore)
            .chain(&r)
            .copied()
            .collect::<Vec<_>>();
        if fraction == 0. {
            assert!(state.comp_force.iter().filter(|f| f.abs() > 1e-8).count() >= expected);
            reference = forces;
        } else {
            for (f, base) in forces.iter().zip(&reference) {
                assert!(
                    (f - (1. - fraction) * base).abs() < 1e-11 * base.abs().max(1.),
                    "{fraction} {f} {base}"
                );
            }
            if fraction == 1. {
                assert!(residual.iter().chain(&r).all(|v| v.abs() < 1e-11));
                let e = stepper.energy(&state);
                assert!(
                    e.strain.abs() < 1e-14 && e.error.abs() < 1e-14,
                    "{} {}",
                    e.strain,
                    e.error
                );
            }
        }
    }
}

#[test]
fn free_deformation_of_plastic_link_and_frame_hinge() {
    let property = serde_json::from_value(json!({
        "id":"H","direction":"M3","points":[[0.002,20],[0.022,30],[0.042,12],[0.102,10]]
    }))
    .unwrap();
    let hinge =
        crate::structure::laws::hinge_link_law(&property, None, 0.0001, None, None).unwrap();
    check_free_deformation(
        json!({
            "version":5,"materials":[],"sections":[],
            "nodes":[{"id":"A"},{"id":"B","x":1}],
            "supports":[{"node":"A","fix":"fixed"},{"node":"B","fix":["uy","uz","rx"]}],
            "masses":[{"node":"B","ux":1}],
            "link_properties":[plastic_link("kinematic"),{"id":"~hinge1","stiffness":{"R3":10000},
                "nonlinear":{"R3":hinge}}],
            "links":[{"id":"L","type":"linear","nodes":["A","B"],"property":"LP"},
                {"id":"~hinge1","type":"linear","nodes":["A","B"],"property":"~hinge1"}],
            "load_patterns":[],"load_cases":[]
        }),
        2,
    );
}

#[test]
fn free_deformation_of_wall_fibers() {
    check_free_deformation(
        json!({
            "version":5, "materials":[
                {"id":"C","E":30000000,"nu":0.2,"nonlinear":{"hysteresis":"concrete",
                    "points":[[-0.006,-18000],[-0.001,-30000],[0,0],[0.001,0]]}},
                {"id":"S","E":200000000,"nu":0.3,"nonlinear":{"hysteresis":"kinematic",
                    "points":[[-0.01,-410000],[-0.002,-400000],[0,0],[0.002,400000],[0.01,410000]]}}],
            "sections":[], "area_sections":[{"id":"W","type":"shell-thin","material":"C","thickness":0.25,
                "wall_reinforcement":{"vertical":0.01,"concrete":"C","steel":"S"}}],
            "nodes":[{"id":"1"},{"id":"2","x":2},{"id":"3","x":2,"z":3},{"id":"4","z":3}],
            "areas":[{"id":"A","section":"W","nodes":[1,2,3,4]}],
            "supports":[{"node":1,"fix":"fixed"},{"node":2,"fix":"fixed"},
                {"node":3,"fix":["ux","uy","rx","ry","rz"]},{"node":4,"fix":["ux","uy","rx","ry","rz"]}],
            "masses":[{"node":3,"uz":1}],
            "load_patterns":[],"load_cases":[]
        }),
        2,
    );
}
