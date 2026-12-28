use super::*;

#[test]
fn dependent_dofs_alone_need_no_link_damping_blocks() {
    let m = yielding_model();
    let (mut structure, _) = Structure::build(
        &m,
        &crate::RunOptions::from_setters(),
        &mut Vec::new(),
        &mut crate::timing::Clock::new(),
    )
    .unwrap();
    structure.ties.own.fill(false);
    let bytes = |s: &Structure<'_>| {
        damping_stiffness_matrix_with_tied(s, None, None, HingeDamping::Initial, s.resources, "H")
            .unwrap()
            .1
            .bytes()
    };
    assert_eq!(bytes(&structure), 0);
    structure.bodies.tree.push((1, 0, 0));
    assert!(bytes(&structure) > 0);
    structure.bodies.tree.clear();
    structure.ties.taken.push(crate::rigid::Taken {
        pivot: 1.0,
        followers: vec![(NDF, 1.0)],
    });
    structure
        .fixed_order
        .push((0, 0, structure.ties.taken.len() - 1));
    assert!(bytes(&structure) > 0);
    assert!(!link_damping_joints(&structure)[0]);
}

#[test]
fn hinge_damping_has_no_parallel_penalty() {
    // Cantilever (L = 4 m, 0.3 x 0.3 m, E = 25e6 kN/m^2, nu = 0.2) with one M3 hinge at the base
    // (`~hinge1` between fixed `base` and coincident `hinge_top`).
    // By hand:
    //   I = 0.3^4 / 12 = 6.75e-4 m^4
    //   e_b = L / (50,000 * E * I) = 4 / (50,000 * 25e6 * 6.75e-4) = 4.740740740740741e-9 rad/(kN*m)
    //   e_min = 1e-6 * d_E / F_B = 1e-6 * 0.05 / 100 = 5e-10 rad/(kN*m)
    //   e = max(e_b, e_min) = e_b, so K_h = 1 / e = 50,000 * E * I / L = 210,937,500 kN*m/rad.
    let b = 0.3_f64;
    let h = 0.3_f64;
    let area = b * h;
    let i33 = b * h.powi(3) / 12.0;
    let a_s = area * 5.0 / 6.0;
    let j = 0.1406 * b.powi(4);
    let e_mod = 25_000_000.0_f64;
    let len = 4.0_f64;
    let f_b = 100.0_f64;
    let d_e = 0.05_f64;
    let e_hand = (len / (50_000.0 * e_mod * i33)).max(1e-6 * d_e / f_b);
    let k_h_hand = 1.0 / e_hand;
    let a1 = 0.005_f64;
    // Backbone in total rotation (p + e * M, M) with M3 yield = 100 kN*m.
    let pts = vec![
        [-d_e - e_hand * 20.0, -20.0],
        [-0.03 - e_hand * 20.0, -20.0],
        [-0.02 - e_hand * 110.0, -110.0],
        [-e_hand * f_b, -f_b],
        [0.0, 0.0],
        [e_hand * f_b, f_b],
        [0.02 + e_hand * 110.0, 110.0],
        [0.03 + e_hand * 20.0, 20.0],
        [d_e + e_hand * 20.0, 20.0],
    ];
    let build_model = |hinges_val: &str| {
        Model::from_json(
            &json!({
                "version": 5,
                "materials": [{"id": "C", "E": e_mod, "nu": 0.2, "weight": 0.0}],
                "sections": [{"id": "S", "A": area, "I22": i33, "I33": i33, "As2": a_s, "As3": a_s, "J": j}],
                "nodes": [
                    {"id": "base", "z": 0.0},
                    {"id": "hinge_top", "z": 0.0},
                    {"id": "tip", "z": len}
                ],
                "link_properties": [{
                    "id": "~hinge1",
                    "fixed": ["U1", "U2", "U3", "R1", "R2"],
                    "stiffness": {"R3": k_h_hand},
                    "nonlinear": {
                        "R3": {
                            "law": "plastic",
                            "hysteresis": "kinematic",
                            "points": pts
                        }
                    }
                }],
                "links": [{
                    "id": "~hinge1",
                    "type": "linear",
                    "nodes": ["base", "hinge_top"],
                    "property": "~hinge1",
                    "direction": [0.0, 0.0, 1.0]
                }],
                "frames": [{
                    "id": "col",
                    "type": "frame",
                    "nodes": ["hinge_top", "tip"],
                    "material": "C",
                    "section": "S"
                }],
                "supports": [
                    {"node": "base", "fix": "fixed"},
                    {"node": "hinge_top", "fix": ["uy", "uz", "rx", "rz"]},
                    {"node": "tip", "fix": ["uy", "uz", "rx", "rz"]}
                ],
                "masses": [{"node": "tip", "ux": 10.0}],
                "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
                "time_functions": [{
                    "id": "PULSE",
                    "points": [[0.0, 0.0], [0.04, 15.0], [0.08, 15.0], [0.2, 0.0]]
                }],
                "history_cases": [{
                    "id": "DH",
                    "type": "direct",
                    "nonlinear": true,
                    "loads": [{"dir": "X", "function": "PULSE"}],
                    "steps": {"count": 10, "dt": 0.01},
                    "substeps": {"max": 0.01, "min": 1e-8},
                    "tolerance": 1e-12,
                    "integration": {"method": "newmark"},
                    "damping": {"rayleigh": {"mass": 0.0, "stiffness": a1, "hinges": hinges_val}}
                }]
            })
            .to_string(),
        )
        .unwrap()
    };

    let m_init = build_model("initial");
    let m_und = build_model("undamped");

    let opts = crate::RunOptions::from_setters();
    let mut notes = Vec::new();
    let mut clock = crate::timing::Clock::new();
    let (s_init, _) = Structure::build(&m_init, &opts, &mut notes, &mut clock).unwrap();
    let (s_und, _) = Structure::build(&m_und, &opts, &mut notes, &mut clock).unwrap();
    let (kd_init, _) = damping_stiffness_matrix(
        &s_init,
        None,
        HingeDamping::Initial,
        s_init.resources,
        "history case DH",
    );
    let (kd_und, _) = damping_stiffness_matrix(
        &s_und,
        None,
        HingeDamping::Undamped,
        s_und.resources,
        "history case DH",
    );

    // Run the nonlinear direct history with `"initial"` and inspect step 6 (past yield).
    let (kin_init, _, e_init, stopped, _) = run_nonlinear_kinematics(&m_init, "DH", None).unwrap();
    assert!(stopped.is_none());
    assert!(e_init.error.abs() / e_init.input.abs() < 1e-11);

    let hinge_node = s_init
        .model
        .nodes
        .iter()
        .position(|n| n.id.0 == "hinge_top")
        .unwrap();
    // Frame axis is +Z, local 3 is +Y (RY in global), so R3 of `~hinge1` maps to RY on `hinge_top`.
    let eq_ry = s_init.map.eq[hinge_node * 6 + 4].expect("hinge_top RY is free");

    // At step 6, take the velocity vector `v` from the nonlinear run and evaluate the damping force
    // on the hinge's rotational equation (`a1 * K_d * v`).
    let v_full = &kin_init[6].v;
    let mut v_eq = vec![0.0; s_init.map.n_eq];
    for (dof, &eq_opt) in s_init.map.eq.iter().enumerate() {
        if let Some(eq) = eq_opt {
            v_eq[eq] = v_full[dof];
        }
    }
    let theta_dot = v_eq[eq_ry];
    assert!(
        theta_dot.abs() > 1e-6,
        "expected nonzero hinge rotation rate at step 6, got {theta_dot}"
    );

    let f_damp_init = kd_init.mul_vec(&v_eq)[eq_ry] * a1;
    let f_damp_und = kd_und.mul_vec(&v_eq)[eq_ry] * a1;
    // This isolated generated spring has no segment metadata. Its penalty
    // never enters damping, even when the rotation rate is nonzero.
    assert_eq!(f_damp_init, f_damp_und);

    // And with `"undamped"`, the hinge adds zero to `K_d` on `eq_ry` (same DOFs, zero R3 spring).
    let mut m_no_hinge = m_und.clone();
    m_no_hinge.link_properties[0].stiffness.clear();
    m_no_hinge.link_properties[0].nonlinear.clear();
    let (s_nh, _) = Structure::build(&m_no_hinge, &opts, &mut notes, &mut clock).unwrap();
    let (kd_nh, _) = damping_stiffness_matrix(
        &s_nh,
        None,
        HingeDamping::Undamped,
        s_nh.resources,
        "history case DH",
    );
    let f_damp_nh = kd_nh.mul_vec(&v_eq)[eq_ry] * a1;
    assert_eq!(f_damp_und, f_damp_nh);
}

/// Factorizations by reason: the reasons add up to the factorizations; the first is the start;
/// substeps halved on failure factorize for their new size. The run log's block says the same as the
/// summary line.
#[test]
fn factorizations_by_reason_add_up_and_halvings_show_size() {
    // One Newton iteration a substep: the first yielding substep fails and is halved.
    let spans = run_spans(
        &ramp_model(0.01 / 64.0),
        "RAMP",
        Some(1),
        None,
        Default::default(),
    );
    println!(
        "{} factorizations: {}, {} halvings, {} substeps, stopped {:?}",
        spans.factorizations,
        spans.reasons.list(),
        spans.halvings,
        spans.substeps,
        spans.stopped
    );
    assert!(spans.halvings > 0);
    assert_eq!(spans.reasons.total(), spans.factorizations);
    assert_eq!(spans.reasons.of(FactorReason::Start), 1);
    assert!(spans.reasons.of(FactorReason::Size) > 0);

    // Without a halving: no factorization for a size; through the case runner, the log's block, and
    // the factorizations' record in the conditioning section at the log's end.
    let (log, lines) = kept_log(false);
    let (results, _) = run_with_log(&yielding_model(), log.clone());
    log.finish(&[], None);
    let summary = results
        .notes
        .iter()
        .find(|l| l.starts_with("history case YIELDING: direct nonlinear"))
        .expect("the summary line");
    let factorizations = count_before(summary, " factorization(s)");
    let lines = lines.lock().unwrap();
    let reasons = lines
        .iter()
        .find(|l| l.starts_with("  factorizations by reason: "))
        .expect("the block's line");
    assert!(
        reasons.starts_with(&format!(
            "  factorizations by reason: {factorizations} (start 1, "
        )),
        "{reasons} against {summary}"
    );
    assert!(!reasons.contains("size"), "{reasons}");
    assert!(reasons.contains("branch"), "{reasons}");
    assert!(
        lines.iter().any(|l| l.starts_with("  times, s: assembly ")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("  direct history YIELDING: ")
                && l.contains("tangent(s) factorized")),
        "the factorizations' record in the conditioning section: {lines:?}"
    );
}

/// Memory by kind: the factor's figure is the factor's own size, its entries as the sparse
/// factor reports them; the log's line gives it in MB.
#[test]
fn the_factor_memory_is_the_factor_size() {
    let spans = run_spans(
        &yielding_model(),
        "YIELDING",
        None,
        None,
        Default::default(),
    );
    assert!(spans.factor_entries > 0);
    assert_eq!(spans.factor_bytes, 8 * spans.factor_entries);
    let (log, lines) = kept_log(false);
    run_with_log(&yielding_model(), log);
    let lines = lines.lock().unwrap();
    let memory = lines
        .iter()
        .find(|l| l.starts_with("  memory, MB"))
        .expect("the memory line");
    let mb = spans.factor_bytes as f64 / (1024.0 * 1024.0);
    assert!(memory.contains(&format!(": factor {mb:.3}, ")), "{memory}");
}

/// EQ6-NL: a nonlinear record splitting every output step past 64 s adds no `"size"`
/// factorizations under either `"exact"` or `"kept"` (factorizing no more than the same
/// record on whole steps), while genuine size changes still trigger `"size"` factorizations.
#[test]
fn nonlinear_record_splitting_every_output_step_adds_no_size_factorizations() {
    // 16,000-point record at 0.005 s (80 s, past 64 s where split spans differ by 2.84e-12),
    // with a moderate amplitude pulse that yields the plastic link repeatedly.
    let values: Vec<f64> = (0..16_000)
        .map(|j| {
            let t = j as f64 * 0.005;
            let env = if t < 2.0 || (t > 64.0 && t < 66.0) {
                1.0
            } else {
                0.2
            };
            120.0 * env * (2.0 * std::f64::consts::PI * t / 0.7).sin()
        })
        .collect();
    let link = json!({
        "id": "LP",
        "stiffness": {"U1": 1500.0},
        "nonlinear": {
            "U1": {
                "law": "plastic",
                "hysteresis": "kinematic",
                "points": [[-0.2, -90.0], [-0.04, -60.0], [0.0, 0.0], [0.04, 60.0], [0.2, 90.0]]
            }
        }
    });
    let model = column_with_link_model(
        link,
        json!([{"id": "REC", "dt": 0.005, "values": values}]),
        json!([
            {
                "id": "EXACT_WHOLE",
                "type": "direct",
                "nonlinear": true,
                "factor": "exact",
                "loads": [{"dir": "X", "function": "REC", "scale": 1.0}],
                "steps": {"count": 16000, "dt": 0.005}
            },
            {
                "id": "EXACT_HALF",
                "type": "direct",
                "nonlinear": true,
                "factor": "exact",
                "loads": [{"dir": "X", "function": "REC", "scale": 1.0}],
                "steps": {"count": 8000, "dt": 0.01}
            },
            {
                "id": "KEPT_WHOLE",
                "type": "direct",
                "nonlinear": true,
                "factor": "kept",
                "loads": [{"dir": "X", "function": "REC", "scale": 1.0}],
                "steps": {"count": 16000, "dt": 0.005}
            },
            {
                "id": "KEPT_HALF",
                "type": "direct",
                "nonlinear": true,
                "factor": "kept",
                "loads": [{"dir": "X", "function": "REC", "scale": 1.0}],
                "steps": {"count": 8000, "dt": 0.01}
            },
            {
                "id": "SHIFTED_EXACT",
                "type": "direct",
                "nonlinear": true,
                "factor": "exact",
                "loads": [{"dir": "X", "function": "REC", "scale": 1.0, "arrival": 0.002}],
                "steps": {"count": 10, "dt": 0.01}
            },
            {
                "id": "SHIFTED_KEPT",
                "type": "direct",
                "nonlinear": true,
                "factor": "kept",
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
            .find(|l| l.starts_with(&format!("history case {case}: direct nonlinear")))
            .unwrap_or_else(|| panic!("missing summary for {case}: {:?}", results.notes))
            .clone()
    };
    let lines = lines.lock().unwrap();
    let reason_line = |case: &str| -> String {
        let start = lines
            .iter()
            .position(|l| l.contains(&format!("history case {case}: direct nonlinear")))
            .unwrap_or_else(|| panic!("missing log for {case}"));
        lines[start..]
            .iter()
            .find(|l| l.starts_with("  factorizations by reason:"))
            .expect("reason line")
            .clone()
    };

    for (whole, half) in [("EXACT_WHOLE", "EXACT_HALF"), ("KEPT_WHOLE", "KEPT_HALF")] {
        let sw = summary(whole);
        let sh = summary(half);
        let fw = count_before(&sw, " factorization(s)");
        let fh = count_before(&sh, " factorization(s)");
        let rh = reason_line(half);
        assert!(
            !rh.contains("size "),
            "{half} must have 0 size factorizations (got `{rh}`)"
        );
        assert!(
            fh <= fw,
            "{half} factorized more than {whole}: {fh} vs {fw} (`{rh}`)"
        );
        assert_eq!(count_before(&sh, " substeps"), 16_000, "{sh}");
    }
    // Genuine size changes (0.002 / 0.005 / 0.003 s) still trigger `"size"` factorizations.
    for shifted in ["SHIFTED_EXACT", "SHIFTED_KEPT"] {
        let rs = reason_line(shifted);
        let after_size = rs
            .split("size ")
            .nth(1)
            .and_then(|s| s.split([',', ')']).next())
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        assert!(
            after_size >= 25,
            "{shifted} should keep genuine size factorizations: `{rs}`"
        );
    }
}

/// EQ6-NL: where no split happens (and below 64 s where split spans stay within 1e-12),
/// the exact nonlinear stepper keeps its results bit for bit, and `step_size` preserves
/// a4's 1e-12 band while snapping only `(1e-12, SAME_SIZE]` to the cached factor's size.
#[test]
fn nonlinear_exact_without_split_is_bit_for_bit() {
    let values: Vec<f64> = (0..400)
        .map(|j| 120.0 * (2.0 * std::f64::consts::PI * j as f64 * 0.005 / 0.7).sin())
        .collect();
    let link = json!({
        "id": "LP",
        "stiffness": {"U1": 1500.0},
        "nonlinear": {
            "U1": {
                "law": "plastic",
                "hysteresis": "kinematic",
                "points": [[-0.2, -90.0], [-0.04, -60.0], [0.0, 0.0], [0.04, 60.0], [0.2, 90.0]]
            }
        }
    });
    let model = column_with_link_model(
        link,
        json!([{"id": "REC", "dt": 0.005, "values": values}]),
        json!([
            {
                "id": "WHOLE",
                "type": "direct",
                "nonlinear": true,
                "factor": "exact",
                "loads": [{"dir": "X", "function": "REC", "scale": 1.0}],
                "steps": {"count": 400, "dt": 0.005},
                "output": {"snapshots": {"times": [2.0]}}
            },
            {
                "id": "WHOLE_DUP",
                "type": "direct",
                "nonlinear": true,
                "factor": "exact",
                "loads": [{"dir": "X", "function": "REC", "scale": 1.0}],
                "steps": {"count": 400, "dt": 0.005},
                "output": {"snapshots": {"times": [2.0]}}
            },
            {
                "id": "SPLIT_EARLY",
                "type": "direct",
                "nonlinear": true,
                "factor": "exact",
                "loads": [{"dir": "X", "function": "REC", "scale": 1.0}],
                "steps": {"count": 200, "dt": 0.01},
                "output": {"snapshots": {"times": [2.0]}}
            }
        ]),
    );
    let res = crate::analyze(&model).unwrap();
    let whole_max = res
        .cases
        .iter()
        .find(|c| c.id.0 == "WHOLE" && c.step == Some(Step::Max))
        .expect("WHOLE Max");
    let dup_max = res
        .cases
        .iter()
        .find(|c| c.id.0 == "WHOLE_DUP" && c.step == Some(Step::Max))
        .expect("WHOLE_DUP Max");
    assert_eq!(
        serde_json::to_string(&whole_max.displacements).unwrap(),
        serde_json::to_string(&dup_max.displacements).unwrap()
    );
    assert_eq!(
        serde_json::to_string(&whole_max.reactions).unwrap(),
        serde_json::to_string(&dup_max.reactions).unwrap()
    );
    let _ = whole_max;
    let whole_rows = &res
        .cases
        .iter()
        .find(|c| c.id.0 == "WHOLE")
        .unwrap()
        .history
        .as_ref()
        .unwrap()
        .rows;
    let split_rows = &res
        .cases
        .iter()
        .find(|c| c.id.0 == "SPLIT_EARLY")
        .unwrap()
        .history
        .as_ref()
        .unwrap()
        .rows;
    assert_eq!(whole_rows.len(), 401);
    assert_eq!(split_rows.len(), 201);
    for (k, sr) in split_rows.iter().enumerate() {
        assert_eq!(sr.time.to_bits(), whole_rows[2 * k].time.to_bits());
        assert_eq!(sr.substep, if k == 0 { 0 } else { 2 });
    }
    let whole_end = res
        .cases
        .iter()
        .find(|c| c.id.0 == "WHOLE" && c.step == Some(Step::Number(400)))
        .expect("WHOLE end snapshot");
    let split_end = res
        .cases
        .iter()
        .find(|c| c.id.0 == "SPLIT_EARLY" && c.step == Some(Step::Number(200)))
        .expect("SPLIT_EARLY end snapshot");
    let u_w = whole_end.displacements[1].values.ux;
    let u_s = split_end.displacements[1].values.ux;
    // A stored value is compared within round-off: sine and cosine differ in their last digits between systems.
    let stored = -3.0081873281695146_f64;
    assert!(
        (u_w - stored).abs() <= 1e-12 * stored.abs(),
        "{u_w} vs {stored}"
    );
    // Below 64 s, split spans wobble inside 1e-12 (kept as a4's rule), matching WHOLE to ~1e-10.
    assert!(
        (u_w - u_s).abs() <= 1e-9 * u_w.abs().max(1.0),
        "{u_w} vs {u_s}"
    );

    // Direct check of `NonlinearDirect::step_size` on the three bands around a cached factor.
    let (prepared, mut notes) = crate::prepare::prepare(&model).unwrap();
    let mut clock = crate::timing::Clock::new();
    let setup = crate::run::setup::Setup::build(
        &prepared,
        &mut notes,
        &mut clock,
        &Default::default(),
        None,
    )
    .unwrap();
    let structure = &setup.structure;
    let hc = &structure.model.history_cases[0];
    let masses = direct_masses(structure, hc).unwrap();
    let (mut stepper, _) = build_nonlinear_direct(
        structure,
        &setup.stiffness.blocks,
        None,
        &[],
        hc,
        &masses,
        None,
        64 << 20,
        None,
        structure.resources,
        "test",
    )
    .unwrap();
    let ch = 0.005;
    let mut state = NonlinearState::rest(structure.map.n_eq, structure.laws.as_ref());
    let zeros = vec![0.0; structure.map.n_eq];
    let mut q1 = zeros.clone();
    q1[0] = 1.0;
    stepper
        .advance(ch, &zeros, &q1, &mut state, "test")
        .unwrap()
        .unwrap();
    assert_eq!(stepper.cached_h, Some(ch));
    let inside_a4 = ch * (1.0 + 5e-13);
    let inside_band = ch * (1.0 + 2.84e-12);
    let outside_band = ch * (1.0 + 2e-9);
    assert_eq!(stepper.step_size(inside_a4).to_bits(), inside_a4.to_bits());
    assert_eq!(stepper.step_size(inside_band).to_bits(), ch.to_bits());
    assert_eq!(
        stepper.step_size(outside_band).to_bits(),
        outside_band.to_bits()
    );
}

/// K0 on a history whose only nonlinear component is stiff (a gap: its change of branch makes a new factor, as
/// under the exact policy, and between changes the tangent does not move): the same substeps and the same
/// factorizations as the exact policy, the results the same to round-off.
#[test]
fn kept_takes_the_exact_substeps_on_a_stiff_only_history() {
    let gap = json!({"id": "LP", "stiffness": {"U1": 0.0},
                     "nonlinear": {"U1": {"law": "gap", "stiffness": 2000.0, "opening": 0.003}}});
    let run = |fields: serde_json::Value| {
        let (results, _) = run_with_log(&k0_model(gap.clone(), 6.0, fields), Default::default());
        rows_of(&results, "K0")
    };
    let (exact, exact_summary) = run(json!({}));
    let (kept, kept_summary) = run(json!({"factor": "kept"}));
    println!("exact: {exact_summary}\nkept:  {kept_summary}");
    assert!(
        exact_summary.contains(" factorization(s)")
            && count_before(&exact_summary, " factorization(s)") > 2
    );
    for tag in [" substeps", " factorization(s)"] {
        assert_eq!(
            count_before(&kept_summary, tag),
            count_before(&exact_summary, tag),
            "{tag}"
        );
    }
    let peak = exact.iter().flatten().fold(0.0f64, |m, x| m.max(x.abs()));
    let largest = exact
        .iter()
        .flatten()
        .zip(kept.iter().flatten())
        .fold(0.0f64, |m, (a, b)| m.max((a - b).abs()));
    println!("largest difference {largest:.3e} of a peak {peak:.3e}");
    assert!(largest <= 1e-12 * peak, "{largest:e}");
}

#[test]
fn kept_stops_at_a_tenth_of_case_tolerance() {
    let run =
        |fields| summary_and_progress(&k0_model(plastic_link("kinematic"), 4.0, fields), "K0");
    let tolerance = DEFAULT_NONLINEAR_TOL;
    assert_eq!(
        run(json!({})),
        run(json!({"factor":"exact","tolerance":tolerance}))
    );
    let (summary, progress, _) = run(json!({"factor":"kept","tolerance":tolerance}));
    let mut accepted = 0;
    let mut largest = 0.0_f64;
    for line in progress
        .iter()
        .filter(|l| l.contains("accepted iterations"))
    {
        let (_, value) = line.rsplit_once("unbalance ").unwrap();
        let unbalance = value.parse::<f64>().unwrap();
        assert!(unbalance <= tolerance / 10.0, "{line}");
        largest = largest.max(unbalance);
        accepted += 1;
    }
    assert_eq!(accepted, count_before(&summary, " substeps"));
    assert!(largest > 0.0 && !summary.contains("stopped"), "{summary}");
    println!("{accepted} accepted, largest relative unbalance {largest:.3e}");
}

/// Kept policy on a soft component (a yielding plastic link, not a hinge's): the factor is kept across its yield
/// and unloading while continuing on it costs less than a new one; fewer factorizations than the exact policy; at
/// every output step the kept results stay within twice the exact policy's own error between tolerances 1e-5 and
/// 1e-7 plus the history's tolerance times the peak (the level-3 bound's floor). The run log counts the reasons
/// (`cost`) and the substeps by their iterations; the progress lines show the kept and refreshed iterations.
#[test]
fn kept_keeps_the_factor_on_a_soft_link_within_the_bound() {
    let link = plastic_link("kinematic");
    let run = |fields: serde_json::Value, progress: bool| {
        let (log, lines) = kept_log(progress);
        let (results, _) = run_with_log(&k0_model(link.clone(), 4.0, fields), log);
        let (rows, summary) = rows_of(&results, "K0");
        let lines = lines.lock().unwrap().clone();
        (rows, summary, lines)
    };
    let (exact5, exact_summary, _) = run(json!({}), false);
    let (exact7, _, _) = run(json!({"tolerance": 1e-7}), false);
    let (kept, kept_summary, lines) = run(json!({"factor": "kept"}), true);
    println!("exact: {exact_summary}\nkept:  {kept_summary}");
    assert!(
        count_before(&kept_summary, " factorization(s)")
            < count_before(&exact_summary, " factorization(s)"),
        "{kept_summary}"
    );
    let peak = exact7.iter().flatten().fold(0.0f64, |m, x| m.max(x.abs()));
    // The comparison floor stays at the case tolerance times the peak.
    let tolerance = DEFAULT_NONLINEAR_TOL;
    let mut worst = (0.0f64, 0usize);
    let mut over = Vec::new();
    let largest = |a: &[Vec<f64>]| {
        a.iter()
            .flatten()
            .zip(exact7.iter().flatten())
            .fold(0.0f64, |m, (x, y)| m.max((x - y).abs()))
    };
    println!(
        "against exact(1e-7), peak {peak:.4e}: kept off by {:.3e}, exact(1e-5) by {:.3e}",
        largest(&kept),
        largest(&exact5)
    );
    for k in 0..exact7.len() {
        let off = |a: &[f64]| -> f64 {
            a.iter()
                .zip(&exact7[k])
                .fold(0.0f64, |m, (x, y)| m.max((x - y).abs()))
        };
        let (own, bound) = (off(&kept[k]), 2.0 * off(&exact5[k]) + tolerance * peak);
        if own / bound > worst.0 {
            worst = (own / bound, k);
        }
        if own > bound {
            over.push(k);
        }
    }
    println!(
        "the largest share of the bound {:.3} (output step {}); {} of {} output steps over it",
        worst.0,
        worst.1,
        over.len(),
        exact7.len()
    );
    assert!(over.is_empty(), "over the bound at output steps {over:?}");
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("  substeps by iterations (kept factor): ")),
        "{lines:?}"
    );
    assert!(
        lines
            .iter()
            .any(|l| l.starts_with("history case K0: t ") && !l.contains("iterations 0 + ")),
        "the kept iterations in the progress lines"
    );
}

/// Part h: because the kept policy decides purely by counted operations (never timed), the
/// factorizations, iterations, evaluations, reasons, and monitor values are identical on 1, 2
/// and 16 threads.
#[test]
fn kept_counts_are_the_same_on_1_2_and_16_threads() {
    let model = k0_model(plastic_link("kinematic"), 4.0, json!({"factor": "kept"}));
    let run = |threads: usize| {
        let (log, lines) = kept_log(false);
        let mut opts = crate::RunOptions::default();
        opts.resources.threads = Setting::Value(threads);
        opts.log = log;
        let mut out = Vec::new();
        let mut results = crate::analyze_with(&model, &opts, &mut |r| {
            out.push(r);
            Ok(())
        })
        .unwrap();
        results.cases = out;
        let (rows, summary) = rows_of(&results, "K0");
        let reasons = lines
            .lock()
            .unwrap()
            .iter()
            .find(|l| l.contains("factorizations by reason:"))
            .cloned()
            .expect("factorizations by reason log line");
        (rows, summary, reasons)
    };
    let (rows1, summary1, reasons1) = run(1);
    assert!(
        reasons1.contains("cost "),
        "expected cost refreshes in kept run: {reasons1}"
    );
    for threads in [2, 16] {
        let (rows, summary, reasons) = run(threads);
        assert_eq!(summary, summary1, "threads={threads}");
        assert_eq!(reasons, reasons1, "threads={threads}");
        assert_eq!(rows, rows1, "threads={threads}");
    }
}

/// Part h: on a small model (cheap matrix, `F < I`), nearly every iteration past the first
/// whose tangent changed refreshes by cost; even a convergence rate that halves the unbalance
/// (`rate = 0.4`) triggers a refresh when `(needed - 2) * I > F`.
#[test]
fn kept_refreshes_nearly_every_iteration_on_a_small_model() {
    use std::sync::Arc;
    // A tiny 2-node (6-DOF) pattern: F is smaller than one evaluation + solve.
    let adj = vec![vec![1], vec![0]];
    let pattern = Arc::new(crate::sparse::Pattern::new(&adj, &[3, 3]));
    let k = SymMatrix::new(pattern);
    let m_mat = SymSparse {
        n: 6,
        entries: (0..6).map(|i| (i, i, 1.0)).collect(),
    };
    let small = KeptCost::new(&k, &k, None, &m_mat, 0.0, 0.0, 0, None, &[], &[]);
    assert!(
        small.factor < small.solve + small.evaluation,
        "expected cheap matrix: {small:?}"
    );
    // At unbalance 1e-3, stop 1e-6, rate 0.4 gives needed = 7.54: (needed - 2) * I > F.
    assert!(small.cheaper_to_factor(1e-3, 2.5e-3, 1e-6, 1.0));

    // Live small model with a 4-segment softening/hardening curve so consecutive iterations
    // land on distinct slopes.
    let multi = json!({
        "id": "LP",
        "stiffness": {"U1": 1000.0},
        "nonlinear": {"U1": {
            "law": "plastic",
            "hysteresis": "kinematic",
            "points": [
                [-0.08, -14.0], [-0.03, -12.0], [-0.01, -9.0], [-0.002, -3.0],
                [0.0, 0.0],
                [0.002, 3.0], [0.01, 9.0], [0.03, 12.0], [0.08, 14.0]
            ]
        }}
    });
    let (log, lines) = kept_log(true);
    let (results_kept, _) = run_with_log(
        &k0_model(multi.clone(), 6.0, json!({"factor": "kept"})),
        log,
    );
    let (_, kept_summary) = rows_of(&results_kept, "K0");
    let (results_exact, _) = run_with_log(
        &k0_model(multi, 6.0, json!({"factor": "exact"})),
        Default::default(),
    );
    let (_, exact_summary) = rows_of(&results_exact, "K0");
    let lines = lines.lock().unwrap();
    let reasons_line = lines
        .iter()
        .find(|l| l.contains("factorizations by reason:"))
        .expect("reasons line");
    let kept_fac = count_before(&kept_summary, " factorization(s)");
    let exact_fac = count_before(&exact_summary, " factorization(s)");
    let max_iters = lines
        .iter()
        .filter(|l| l.starts_with("history case K0: t "))
        .filter_map(|l| {
            let (_, rest) = l.split_once("iterations ")?;
            let (a, rest) = rest.split_once(" + ")?;
            let (b, _) = rest.split_once(',')?;
            Some(a.trim().parse::<usize>().ok()? + b.trim().parse::<usize>().ok()?)
        })
        .max()
        .unwrap_or(0);
    println!(
        "small multi-segment model: exact {exact_fac} fac, kept {kept_fac} fac ({reasons_line}), max iters/substep {max_iters}"
    );
    assert!(reasons_line.contains("cost "), "{reasons_line}");
    assert!(
        max_iters <= 3 && kept_fac * 3 >= exact_fac * 2,
        "expected small model to refresh nearly every non-first changed iteration: \
         kept={kept_fac}, exact={exact_fac}, max_iters={max_iters}"
    );
}

/// Part h: on a sparse pattern with a large factor (3D 8x8x8 grid, 3,072 equations), a new
/// factorization costs many iterations, so the cost rule keeps the factor at slow convergence
/// rates (`0.55..=0.80`) where today's halving rule (`rate > 0.5`) would refresh every time.
#[test]
fn kept_refreshes_less_than_halving_rule_on_a_large_factor() {
    use std::sync::Arc;
    let g = 8usize;
    let nv = g * g * g;
    let idx = |x: usize, y: usize, z: usize| (z * g + y) * g + x;
    let mut adj = vec![Vec::new(); nv];
    for z in 0..g {
        for y in 0..g {
            for x in 0..g {
                let u = idx(x, y, z);
                for (dx, dy, dz) in [(1, 0, 0), (0, 1, 0), (0, 0, 1)] {
                    if x + dx < g && y + dy < g && z + dz < g {
                        let v = idx(x + dx, y + dy, z + dz);
                        adj[u].push(v);
                        adj[v].push(u);
                    }
                }
            }
        }
    }
    let weight = vec![6usize; nv];
    let pattern = Arc::new(crate::sparse::Pattern::new(&adj, &weight));
    let k = SymMatrix::new(pattern.clone());
    let n = pattern.len();
    let m_mat = SymSparse {
        n,
        entries: (0..n).map(|i| (i, i, 1.0)).collect(),
    };
    let mut large = KeptCost::new(&k, &k, None, &m_mat, 0.0, 0.0, 0, None, &[], &[]);
    // Include typical nonlinear component evaluation cost (500 components).
    large.evaluation += 500.0 * COMPONENT_OPS;
    let iter_cost = large.solve + large.evaluation;
    let ratio = large.factor / iter_cost;
    println!(
        "3D 8x8x8 grid ({n} eqs): F = {:.3e}, I = {:.3e}, F/I = {:.1}",
        large.factor, iter_cost, ratio
    );
    assert!(ratio > 20.0, "expected large F/I ratio on 3D grid: {ratio}");

    let stop = 1e-6;
    let unbalance = 1e-3;
    let rates = [0.55, 0.60, 0.65, 0.70, 0.75, 0.80];
    let halving_refreshes = rates.iter().filter(|&&r| r > 0.5).count();
    let cost_refreshes = rates
        .iter()
        .filter(|&&r| large.cheaper_to_factor(unbalance, unbalance / r, stop, 1.0))
        .count();
    assert_eq!(halving_refreshes, rates.len());
    assert!(
        cost_refreshes < halving_refreshes,
        "large factor must refresh less than halving rule: {cost_refreshes} vs {halving_refreshes}"
    );
    // Diverging or stalled rate (`>= 1` or non-finite) always refreshes.
    assert!(large.cheaper_to_factor(unbalance, unbalance, stop, 1.0));
    assert!(large.cheaper_to_factor(unbalance, 0.5 * unbalance, stop, 1.0));
    assert!(large.cheaper_to_factor(f64::NAN, unbalance, stop, 1.0));
}

/// Runs the history case `case_id` of `model` over its grid (up to `end` s, if given) with the effective
/// matrix of each factorization checked against a4's assembly, entry by entry (S4). Returns the
/// factorizations, the matrices checked (failed factorizations too), the entries whose bits differ, the
/// step's weight w and the components with damping blocks (contacts and tangent fibers).
fn assembly_checked(
    model: &Model,
    case_id: &str,
    end: Option<f64>,
) -> (usize, usize, usize, f64, usize) {
    use crate::prepare::prepare;
    use crate::run::setup::Setup;
    use crate::timing::Clock;

    let (prepared, _) = prepare(model).unwrap();
    let mut clock = Clock::new();
    let mut notes = Vec::new();
    let options = crate::RunOptions::from_setters();
    let setup = Setup::build(&prepared, &mut notes, &mut clock, &options, None).unwrap();
    let case = prepared
        .history_cases
        .iter()
        .find(|c| c.id.0 == case_id)
        .expect("case id");
    let what = format!("history case {}", case.id);
    let masses = direct_masses(&setup.structure, case).unwrap();
    let (sources, _) =
        build_sources(&setup.structure, case, &masses, setup.inactive, &what).unwrap();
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
    stepper.effective.check = Some((0, 0));
    let steps = case.steps;
    let (h_min, h_max) = case.substep_bounds();
    let g = grid(
        steps.count,
        steps.dt,
        sources
            .iter()
            .flat_map(|s| s.signal.knots())
            .collect::<Vec<_>>(),
    );
    let mut state = NonlinearState::rest(setup.structure.map.n_eq, setup.structure.laws.as_ref());
    let mut h_cur = h_max;
    for j in 1..g.times.len() {
        if end.is_some_and(|e| g.times[j - 1] >= e) {
            break;
        }
        if let Err(reason) = stepper
            .advance_span(
                g.times[j - 1],
                g.times[j],
                steps.dt,
                h_max,
                h_min,
                &mut h_cur,
                &sources,
                None,
                &mut state,
                &what,
            )
            .unwrap()
        {
            panic!("{what} stopped: {reason}");
        }
    }
    let (checked, differ) = stepper.effective.check.expect("checked");
    (
        stepper.factorizations,
        checked,
        differ,
        stepper.weight,
        stepper.contact_damping.len() + stepper.tangent_fibers.len(),
    )
}

/// S4: a hook under HHT (w = 1.1) with Rayleigh damping on mass and stiffness: the components' blocks
/// scaled by w and the engaged hook's damping block assembled; every effective matrix the same to the bit
/// as a4's assembly.
#[test]
fn the_effective_matrix_keeps_a4s_bits_on_a_hook_under_hht() {
    let hook = json!({
        "id": "LP",
        "stiffness": {"U1": 0.0},
        "nonlinear": {"U1": {"law": "hook", "stiffness": 2000.0, "opening": 0.003}}
    });
    let model = column_with_link_model(
        hook,
        enveloped_sine(),
        json!([{
            "id": "HOOK",
            "type": "direct",
            "nonlinear": true,
            "loads": [{"dir": "X", "function": "HARM", "scale": 4.0}],
            "steps": {"count": 200, "dt": 0.01},
            "integration": {"method": "hht", "alpha": -0.1},
            "damping": {"rayleigh": {"mass": 0.2, "stiffness": 0.002}}
        }]),
    );
    let (made, checked, differ, w, damped) = assembly_checked(&model, "HOOK", None);
    println!("{made} factorizations, {checked} checked, {differ} entries differ; w {w}");
    assert!((w - 1.0).abs() > 1e-15, "{w}");
    assert_eq!(damped, 1);
    assert!(made > 2, "the hook opens and closes: {made}");
    assert!(checked >= made);
    assert_eq!(differ, 0);
}
