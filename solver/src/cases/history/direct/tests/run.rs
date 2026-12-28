use super::*;

/// C7 carry + S1-b side-by-side release: multiple histories carrying substeps keep identical
/// results, notes, and in-case-order run-log lines when run side by side.
#[test]
fn carried_substeps_keep_notes_and_log_in_case_order_side_by_side() {
    let mut v = serde_json::to_value(stall_model(json!({
        "substeps": {"min": 0.1},
        "on_no_balance": {"action": "carry", "limit": 1.5, "in_a_row": 2}
    })))
    .unwrap();
    let base = v["history_cases"][0].clone();
    let mut list = Vec::new();
    for (i, id) in ["STALL0", "STALL1", "STALL2"].iter().enumerate() {
        let mut c = base.clone();
        c["id"] = json!(id);
        c["steps"]["count"] = json!(4 - i);
        list.push(c);
    }
    v["history_cases"] = json!(list);
    let model = Model::from_json(&v.to_string()).unwrap();

    let run = |setting: usize| {
        let (log, lines) = kept_log(false);
        let mut opts = crate::RunOptions::default();
        opts.resources.threads = crate::Setting::Value(4);
        opts.resources.available = crate::Setting::Value(Some(8 << 30));
        opts.history_side_by_side = crate::Setting::Value(setting);
        opts.log = log;
        let mut out = Vec::new();
        let mut results = crate::analyze_with(&model, &opts, &mut |r| {
            out.push(r);
            Ok(())
        })
        .unwrap();
        results.cases = out;
        let lines = lines.lock().unwrap().clone();
        (results, lines)
    };

    let (serial, _) = run(1);
    let (parallel, par_lines) = run(0);
    assert_eq!(serial.notes, parallel.notes);
    assert_eq!(serial.to_json(), parallel.to_json());

    // C7's summary, warning, and carried-substep lines appear in case order STALL0 -> STALL1 -> STALL2.
    let pos = |needle: &str| {
        par_lines
            .iter()
            .position(|l| l.contains(needle))
            .unwrap_or_else(|| panic!("missing `{needle}` in log:\n{}", par_lines.join("\n")))
    };
    let s0 = pos("history case STALL0: direct nonlinear");
    let sizes: Vec<_> = par_lines
        .iter()
        .filter(|l| l.contains("estimated folder size"))
        .collect();
    assert_eq!(sizes.len(), 3);
    for (i, line) in sizes.iter().enumerate() {
        assert!(line.starts_with(&format!("history case STALL{i}:")));
        assert!(pos(line) < s0);
    }
    let w0 = pos("Warning: history case STALL0:");
    let c0 = pos("history case STALL0: t ");
    let s1 = pos("history case STALL1: direct nonlinear");
    let w1 = pos("Warning: history case STALL1:");
    let c1 = pos("history case STALL1: t ");
    let s2 = pos("history case STALL2: direct nonlinear");
    let w2 = pos("Warning: history case STALL2:");
    let c2 = pos("history case STALL2: t ");
    assert!(
        s0 < w0 && w0 < c0 && c0 < s1 && s1 < w1 && w1 < c1 && c1 < s2 && s2 < w2 && w2 < c2,
        "out-of-order C7 log lines:\n{}",
        par_lines.join("\n")
    );
}

/// S3r: when an outer run fixes `resources.share` explicitly, a side-by-side worker's exposed
/// share still takes precedence across `case_resources`, `factor_resources_for`,
/// `LinearDirect`, `NonlinearDirect`, and `Recover::with_resources` for a large factor.
#[test]
fn direct_history_case_resources_override_fixed_outer_share() {
    use crate::numerics::resources::Share;

    let outer = Resources {
        threads: Setting::Value(6),
        available: Setting::Value(Some(16 << 30)),
        share: Setting::Value(Some(Share {
            threads: 4,
            free: Some(8 << 30),
        })),
        ..Resources::default()
    };
    assert_eq!(outer.threads(), 4);
    assert_eq!(outer.available(), Some(8 << 30));

    assert_eq!(case_resources(outer, 1_000_000).threads(), 4);
    let serial = Resources {
        share: Setting::Value(None),
        ..outer
    };
    for (entries, expected) in [(999_999, 1), (1_000_000, 6)] {
        let case = case_resources(serial, entries);
        assert_eq!(case.threads(), expected);
        assert_eq!(factor_resources_for(case).factor_threads(), expected);
    }

    let worker = Resources {
        share: Setting::Value(Some(Share {
            threads: 2,
            free: Some(3 << 30),
        })),
        ..outer
    };
    let _limits = worker.expose_limits();

    // Reading `outer` directly would still return 4 threads / 8 GiB; `case_resources` takes
    // the worker's 2 threads / 3 GiB share instead.
    assert_eq!(outer.threads(), 4);
    let eff = case_resources(outer, 1_000_000);
    assert_eq!(eff.threads(), 2);
    assert_eq!(eff.available(), Some(3 << 30));
    let fact = factor_resources_for(eff);
    assert_eq!(fact.threads(), 2);
    assert_eq!(fact.factor_threads(), 2);

    // Verify `LinearDirect`, `NonlinearDirect`, and `Recover::with_resources` all hold `eff`.
    let link = plastic_link("kinematic");
    let model = column_with_link_model(
        link,
        json!([{"id": "PULSE", "points": [[0.0, 0.0], [0.05, 100.0], [0.2, 0.0]]}]),
        json!([
            {
                "id": "LIN",
                "type": "direct",
                "loads": [{"dir": "X", "function": "PULSE"}],
                "steps": {"count": 4, "dt": 0.05}
            },
            {
                "id": "NL",
                "type": "direct",
                "nonlinear": true,
                "loads": [{"dir": "X", "function": "PULSE"}],
                "steps": {"count": 4, "dt": 0.05}
            }
        ]),
    );
    let (prepared, _) = crate::prepare::prepare(&model).unwrap();
    let mut clock = crate::timing::Clock::new();
    let mut notes = Vec::new();
    let mut opts = crate::RunOptions::default();
    opts.resources = outer;
    let setup =
        crate::run::setup::Setup::build(&prepared, &mut notes, &mut clock, &opts, None).unwrap();
    let structure = &setup.structure;
    assert_eq!(structure.resources.threads(), 4);
    let lin_case = &prepared.history_cases[0];
    let nl_case = &prepared.history_cases[1];
    let lin_m = direct_masses(structure, lin_case).unwrap();
    let nl_m = direct_masses(structure, nl_case).unwrap();
    let (lin, _) = build_linear_direct(
        structure,
        &setup.stiffness.blocks,
        setup.first_order.as_ref(),
        lin_case,
        &lin_m,
        None,
        64 << 20,
        eff,
        "LIN",
    )
    .unwrap();
    let (nl, _) = build_nonlinear_direct(
        structure,
        &setup.stiffness.blocks,
        setup.first_order.as_ref(),
        &[],
        nl_case,
        &nl_m,
        None,
        64 << 20,
        None,
        eff,
        "NL",
    )
    .unwrap();
    assert_eq!(lin.resources.threads(), 2);
    assert_eq!(lin.resources.available(), Some(3 << 30));
    assert_eq!(nl.resources.threads(), 2);
    assert_eq!(nl.resources.available(), Some(3 << 30));

    let recover = crate::recovery::Recover::new(structure, &[], &[], &mut notes);
    assert_eq!(recover.resources.threads(), 4);
    let case_rec = recover.with_resources(eff);
    assert_eq!(case_rec.resources.threads(), 2);
    assert_eq!(case_rec.every_kind().resources.threads(), 2);
}

/// S3r: two direct history cases run side by side under an explicitly fixed outer share match
/// one at a time bit for bit (results and notes), with each worker taking its own share.
#[test]
fn side_by_side_direct_histories_under_fixed_share_match_serial() {
    use crate::numerics::resources::Share;

    let link = plastic_link("kinematic");
    let model = column_with_link_model(
        link,
        json!([
            {"id": "P1", "points": [[0.0, 0.0], [0.05, 140.0], [0.2, -120.0], [0.4, 0.0]]},
            {"id": "P2", "points": [[0.0, 0.0], [0.08, -160.0], [0.25, 110.0], [0.4, 0.0]]}
        ]),
        json!([
            {
                "id": "H1",
                "type": "direct",
                "nonlinear": true,
                "loads": [{"dir": "X", "function": "P1"}],
                "steps": {"count": 40, "dt": 0.01},
                "damping": {"rayleigh": {"mass": 0.1, "stiffness": 0.002}}
            },
            {
                "id": "H2",
                "type": "direct",
                "nonlinear": true,
                "loads": [{"dir": "X", "function": "P2"}],
                "steps": {"count": 40, "dt": 0.01},
                "damping": {"rayleigh": {"mass": 0.1, "stiffness": 0.002}}
            }
        ]),
    );

    let run = |setting: usize| {
        let (log, lines) = kept_log(false);
        let mut opts = crate::RunOptions::default();
        opts.resources.threads = Setting::Value(6);
        opts.resources.available = Setting::Value(Some(16 << 30));
        opts.resources.share = Setting::Value(Some(Share {
            threads: 4,
            free: Some(8 << 30),
        }));
        opts.history_side_by_side = Setting::Value(setting);
        opts.log = log;
        let mut out = Vec::new();
        let mut results = crate::analyze_with(&model, &opts, &mut |r| {
            out.push(r);
            Ok(())
        })
        .unwrap();
        results.cases = out;
        let lines = lines.lock().unwrap().clone();
        (results, lines)
    };

    let (serial, serial_lines) = run(1);
    assert!(serial_lines
        .iter()
        .any(|l| l.contains("Direct histories: 1 at once, 1 threads each")));
    let (parallel, par_lines) = run(0);
    assert!(
        par_lines
            .iter()
            .any(|l| l.contains("Direct histories: 2 at once, 1 threads each")),
        "expected 2-at-once plan under fixed 4-thread share:\n{}",
        par_lines.join("\n")
    );
    assert_eq!(serial.notes, parallel.notes);
    assert_eq!(serial.to_json(), parallel.to_json());
}
