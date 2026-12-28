use osab_engine::run;
use osab_solver::model::{Id, Model};
use osab_solver::results::{CaseResults, Results, Saved, Step};

fn id(s: &str) -> Id {
    Id(s.to_string())
}

fn case_of<'a>(r: &'a Results, name: &str) -> &'a CaseResults {
    r.cases
        .iter()
        .rev()
        .find(|c| c.id.0 == name && c.step.is_none())
        .or_else(|| {
            r.cases
                .iter()
                .rev()
                .find(|c| c.id.0 == name && matches!(c.step, Some(Step::Number(_))))
        })
        .or_else(|| r.cases.iter().rev().find(|c| c.id.0 == name))
        .unwrap_or_else(|| panic!("missing case {name}"))
}

fn max_case_of<'a>(r: &'a Results, name: &str) -> &'a CaseResults {
    r.case_step(&id(name), Some(Step::Max))
        .unwrap_or_else(|| panic!("missing max envelope for {name}"))
}

fn peak_load_level(r: &Results, name: &str) -> f64 {
    r.case_steps
        .iter()
        .find(|s| s.case.0 == name)
        .map(|s| {
            s.rows
                .iter()
                .map(|row| row.level.abs())
                .fold(0.0f64, f64::max)
        })
        .unwrap_or_else(|| panic!("missing case_steps for {name}"))
}

/// Builds the `500 x 500 mm`, `L = 3.0 m` RC cantilever column with a `fiber-frame` hinge
/// at `z_h = 0.06 m` (`at = 0.02`), `24 MPa` concrete, `SD500` rebar (`12 x 314.2 mm^2`,
/// `R-5-3` perimeter at `cover = 40 mm`), `P = -1,000 kN` gravity load, and optional `I22/I33`
/// frame modifiers.
fn rc_column_json(
    lp: f64,
    imod: f64,
    extra_cases_json: &str,
    history_cases_json: &str,
    use_rule: bool,
    actions_json: &str,
) -> String {
    let hinge_def = if use_rule {
        format!(
            r#"
  "hinge_rules": [
    {{
      "id": "FH1",
      "type": "fiber-frame",
      "actions": {actions_json},
      "length": {lp},
      "section": {{
        "rectangle": {{
          "b": {{ "from": "section" }},
          "h": {{ "from": "section" }},
          "concrete": {{ "from": "section" }},
          "steel": "SD500",
          "cover": 0.06,
          "bars": {{ "area": 0.0003142, "count": [5, 3] }}
        }}
      }}
    }}
  ],"#
        )
    } else {
        format!(
            r#"
  "hinge_properties": [
    {{
      "id": "FH1",
      "type": "fiber-frame",
      "actions": {actions_json},
      "length": {lp},
      "section": {{
        "rectangle": {{
          "b": 0.5,
          "h": 0.5,
          "concrete": "C24",
          "steel": "SD500",
          "cover": 0.06,
          "bars": {{ "area": 0.0003142, "count": [5, 3] }}
        }}
      }}
    }}
  ],"#
        )
    };

    format!(
        r#"{{
  "version": 5,
  "units": {{ "force": "kN", "length": "m" }},
  "materials": [
    {{
      "id": "C24",
      "E": 25811000.0,
      "nu": 0.167,
      "density": 0.0,
      "nonlinear": {{
        "hysteresis": "concrete",
        "points": [
          [-0.0100, -2640.0],
          [-0.0050, -2640.0],
          [-0.0020, -26400.0],
          [-0.0010, -21000.0],
          [-0.0005, -12905.5],
          [0.0, 0.0],
          [0.000003874, 100.0],
          [0.00010, 0.0],
          [0.0100, 0.0]
        ]
      }}
    }},
    {{
      "id": "SD500",
      "E": 200000000.0,
      "nu": 0.3,
      "density": 0.0,
      "nonlinear": {{
        "hysteresis": "kinematic",
        "points": [
          [-0.0600, -55000.0],
          [-0.00340, -55000.0],
          [-0.00320, -525000.0],
          [-0.002625, -525000.0],
          [0.0, 0.0],
          [0.002625, 525000.0],
          [0.0600, 650000.0]
        ]
      }}
    }}
  ],
  "sections": [
    {{
      "id": "C500",
      "A": 0.25,
      "I22": 0.005208333333333333,
      "I33": 0.005208333333333333,
      "J": 0.00879,
      "As2": 0.20833333333333334,
      "As3": 0.20833333333333334,
      "width": 0.5,
      "depth": 0.5
    }}
  ],
  {hinge_def}
  "nodes": [
    {{ "id": "N1", "x": 0.0, "y": 0.0, "z": 0.0 }},
    {{ "id": "N2", "x": 0.0, "y": 0.0, "z": 3.0 }}
  ],
  "supports": [
    {{ "node": "N1", "fix": "fixed" }}
  ],
  "masses": [
    {{ "node": "N2", "ux": 10.0, "uy": 10.0, "uz": 10.0 }}
  ],
  "mass_source": {{ "elements": false, "joint_masses": true }},
  "frames": [
    {{
      "id": "COL1",
      "type": "frame",
      "nodes": ["N1", "N2"],
      "material": "C24",
      "section": "C500",
      "modifiers": {{ "I22": {imod}, "I33": {imod} }},
      "hinges": [
        {{ "property": "FH1", "at": 0.02 }}
      ]
    }}
  ],
  "load_patterns": [
    {{ "id": "GRAV_P", "type": "dead", "node_loads": [{{ "node": "N2", "fz": -1000.0 }}], "self_weight": 0 }},
    {{ "id": "LAT_X", "type": "other", "node_loads": [{{ "node": "N2", "fx": 10.0 }}], "self_weight": 0 }},
    {{ "id": "LAT_Y", "type": "other", "node_loads": [{{ "node": "N2", "fy": 10.0 }}], "self_weight": 0 }},
    {{ "id": "LAT_45", "type": "other", "node_loads": [{{ "node": "N2", "fx": 7.0710678118654755, "fy": 7.0710678118654755 }}], "self_weight": 0 }}
  ],
  "load_cases": [
    {{
      "id": "GRAV",
      "type": "static",
      "loads": [{{ "pattern": "GRAV_P", "scale": 1.0 }}],
      "nonlinear": {{}}
    }}
    {extra_cases_json}
  ],
  "time_functions": [
    {{
      "id": "PULSE",
      "points": [[0.0, 0.0], [0.024, 1.0], [0.048, 0.0], [0.5, 0.0]]
    }}
  ],
  "history_cases": [
    {history_cases_json}
  ]
}}"#
    )
}

fn run_json(json: &str) -> Results {
    let model: Model = serde_json::from_str(json).expect("valid model json");
    run(&model).expect("run succeeds")
}

/// 1. Elastic removed-length stiffness, the numbers by hand (`lp250`, `lp500`, `half` with `I22=I33=0.5`).
#[test]
fn elastic_removed_length_and_modifiers() {
    let cases = r#",
    {
      "id": "EL_X",
      "type": "static",
      "loads": [{ "pattern": "LAT_X", "scale": 1.0 }],
      "nonlinear": { "continue_from": "GRAV" }
    },
    {
      "id": "EL_Y",
      "type": "static",
      "loads": [{ "pattern": "LAT_Y", "scale": 1.0 }],
      "nonlinear": { "continue_from": "GRAV" }
    }"#;

    let n2 = id("N2");

    // lp250 (I=1.0)
    let r250 = run_json(&rc_column_json(
        0.25,
        1.0,
        cases,
        "",
        false,
        r#"["P","M2","M3"]"#,
    ));
    let uz_250 = case_of(&r250, "GRAV").displacement(&n2).unwrap().uz;
    assert!(
        (uz_250 - (-0.00046134)).abs() < 2e-6,
        "lp250 GRAV Uz = {uz_250:.6} (expected -0.00046134)"
    );
    let ex_250 = case_of(&r250, "EL_X");
    let ux_250 = ex_250.displacement(&n2).unwrap().ux;
    let ry_250 = ex_250.displacement(&n2).unwrap().ry;
    assert!(
        (ux_250 - 0.0006755).abs() < 6e-6,
        "lp250 EL_X Ux = {ux_250:.6} (expected ~0.0006755)"
    );
    assert!(
        (ry_250 - 0.0003312).abs() < 4e-6,
        "lp250 EL_X Ry = {ry_250:.6} (expected ~0.0003312)"
    );

    // lp500 (I=1.0)
    let r500 = run_json(&rc_column_json(
        0.50,
        1.0,
        cases,
        "",
        false,
        r#"["P","M2","M3"]"#,
    ));
    let uz_500 = case_of(&r500, "GRAV").displacement(&n2).unwrap().uz;
    assert!(
        (uz_500 - (-0.00045776)).abs() < 2e-6,
        "lp500 GRAV Uz = {uz_500:.6} (expected -0.00045776)"
    );
    let ex_500 = case_of(&r500, "EL_X");
    let ux_500 = ex_500.displacement(&n2).unwrap().ux;
    let ry_500 = ex_500.displacement(&n2).unwrap().ry;
    assert!(
        (ux_500 - 0.0006941).abs() < 1e-5,
        "lp500 EL_X Ux = {ux_500:.6} (expected ~0.0006941)"
    );
    assert!(
        (ry_500 - 0.0003323).abs() < 5e-6,
        "lp500 EL_X Ry = {ry_500:.6} (expected ~0.0003323)"
    );

    // half (I=0.5, L_p=0.50): modifiers apply to elastic frame only, not fiber hinge.
    let rmod = run_json(&rc_column_json(
        0.50,
        0.5,
        cases,
        "",
        false,
        r#"["P","M2","M3"]"#,
    ));
    let ex_mod = case_of(&rmod, "EL_X");
    let ux_mod = ex_mod.displacement(&n2).unwrap().ux;
    let ry_mod = ex_mod.displacement(&n2).unwrap().ry;
    assert!(
        (ux_mod - 0.0010815).abs() < 1e-5,
        "half EL_X Ux = {ux_mod:.6} (expected ~0.0010815)"
    );
    assert!(
        (ry_mod - 0.0005648).abs() < 5e-6,
        "half EL_X Ry = {ry_mod:.6} (expected ~0.0005648)"
    );
    let fw_500 = &ex_500.fiber_walls[0];
    let fw_mod = &ex_mod.fiber_walls[0];
    assert!(
        (fw_500.concrete_compression - fw_mod.concrete_compression).abs() < 1e-10,
        "hinge concrete strain must not change with frame I22/I33 modifiers"
    );
}

/// 2. Hand moment-curvature check (decompression, first yield, peak), monotonic M3, M2 and 45° pushovers
///    and a cyclic M3 one.
#[test]
fn moment_curvature_monotonic_and_cyclic() {
    let cases = r#",
    {
      "id": "PUSH_M3",
      "type": "static",
      "loads": [{ "pattern": "LAT_X", "scale": 1.0 }],
      "nonlinear": {
        "continue_from": "GRAV",
        "save": { "min_steps": 40, "max_steps": 100 },
        "control": { "type": "displacement", "joint": "N2", "dof": "UX", "target": 0.025 }
      }
    },
    {
      "id": "PUSH_M2",
      "type": "static",
      "loads": [{ "pattern": "LAT_Y", "scale": 1.0 }],
      "nonlinear": {
        "continue_from": "GRAV",
        "save": { "min_steps": 40, "max_steps": 100 },
        "control": { "type": "displacement", "joint": "N2", "dof": "UY", "target": 0.030 }
      }
    },
    {
      "id": "PUSH_45",
      "type": "static",
      "loads": [{ "pattern": "LAT_45", "scale": 1.0 }],
      "nonlinear": {
        "continue_from": "GRAV",
        "save": { "min_steps": 40, "max_steps": 300 },
        "control": { "type": "displacement", "joint": "N2", "dof": "UX", "target": 0.018 }
      }
    },
    {
      "id": "CYC_1",
      "type": "static",
      "loads": [{ "pattern": "LAT_X", "scale": 1.0 }],
      "nonlinear": {
        "continue_from": "GRAV",
        "control": { "type": "displacement", "joint": "N2", "dof": "UX", "target": 0.008 }
      }
    },
    {
      "id": "CYC_2",
      "type": "static",
      "loads": [{ "pattern": "LAT_X", "scale": -1.0 }],
      "nonlinear": {
        "continue_from": "CYC_1",
        "control": { "type": "displacement", "joint": "N2", "dof": "UX", "target": -0.016 }
      }
    }"#;

    let n1 = id("N1");
    let r = run_json(&rc_column_json(
        0.25,
        1.0,
        cases,
        "",
        false,
        r#"["P","M2","M3"]"#,
    ));

    // Along PUSH_M3: P = -1,000 kN, z_h = 0.06 m, L_h = 2.94 m.
    let steps_m3 = r
        .case_steps
        .iter()
        .find(|s| s.case.0 == "PUSH_M3")
        .expect("PUSH_M3 case_steps");
    let mut prev_m3 = 0.0f64;
    let mut prev_st = 0.0f64;
    let mut m_decomp = None;
    let mut m_yield = None;
    for row in &steps_m3.rows {
        let Some(c) = r.case_step(&id("PUSH_M3"), Some(Step::Number(row.number as usize))) else {
            continue;
        };
        let fw = &c.fiber_walls[0];
        let m = row.level * 10.0 * 2.94;
        if m_decomp.is_none() && fw.concrete_tension > 0.0 {
            m_decomp = Some((prev_m3, m));
        }
        if m_yield.is_none() && fw.steel_tension >= 0.002625 {
            let t = if fw.steel_tension > prev_st {
                (0.002625 - prev_st) / (fw.steel_tension - prev_st)
            } else {
                1.0
            };
            m_yield = Some(prev_m3 + t * (m - prev_m3));
        }
        prev_m3 = m;
        prev_st = fw.steel_tension;
    }
    // Hand moment-curvature checkpoints on the 6x6 concrete + 12-bar section (P = -1,000 kN):
    // decompression ~95-115 kN*m, first tension steel yield (eps_y = 0.002625) ~370-460 kN*m,
    // peak 496.79 kN*m by OpenSees.
    let (m_lo, m_hi) = m_decomp.expect("PUSH_M3 must cross concrete decompression");
    assert!(
        m_lo <= 125.0 && m_hi >= 90.0,
        "decompression bracket [{m_lo:.2}, {m_hi:.2}] kN*m should cover hand decompression"
    );
    let m_y = m_yield.expect("PUSH_M3 must reach first steel yield (0.002625)");
    assert!(
        m_y > 350.0 && m_y < 480.0,
        "first yield hM3 = {m_y:.2} kN*m (expected in 350..480 kN*m)"
    );

    let peak_v3 = peak_load_level(&r, "PUSH_M3") * 10.0;
    let peak_m3 = peak_v3 * 2.94;
    assert!(
        peak_m3 > 475.0 && peak_m3 < 515.0,
        "PUSH_M3 peak hM3 = {peak_m3:.2} kN*m (expected in 475..515 kN*m, V = {peak_v3:.2} kN)"
    );

    let fw3 = &case_of(&r, "PUSH_M3").fiber_walls[0];
    assert!(
        fw3.steel_tension > 0.003,
        "expected steel tension yield, got {:.5}",
        fw3.steel_tension
    );
    assert!(
        fw3.concrete_compression < -0.002,
        "expected concrete crushing, got {:.5}",
        fw3.concrete_compression
    );
    assert!(fw3.governing.is_some());

    let peak_v2 = peak_load_level(&r, "PUSH_M2") * 10.0;
    let peak_m2 = peak_v2 * 2.94;
    assert!(
        peak_m2 > peak_m3 + 30.0,
        "R-5-3 M2 ({peak_m2:.1}) must exceed M3 ({peak_m3:.1})"
    );

    let peak_v45 = peak_load_level(&r, "PUSH_45") * 10.0;
    // Save the complete path above so every response can be checked along it.
    let ux = |case| case_of(&r, case).displacement(&id("N2")).unwrap().ux;
    assert!((ux("PUSH_45") - ux("GRAV") - 0.018).abs() < 1e-10);
    assert!(
        peak_v45 < peak_v3,
        "biaxial 45° capacity ({peak_v45:.1}) must be below uniaxial M3 ({peak_v3:.1})"
    );

    let fx_c1 = case_of(&r, "CYC_1").reaction(&n1).unwrap().fx;
    let fx_c2 = case_of(&r, "CYC_2").reaction(&n1).unwrap().fx;
    assert!(
        (fx_c1.abs() - fx_c2.abs()).abs() < 1.0,
        "cyclic +-0.008 m should be symmetric: {fx_c1:.2} vs {fx_c2:.2}"
    );
}

/// A light axial load on a 3 by 3 concrete grid makes two branches alternate
/// at UX = 0.022249 m. The displacement control can continue past that point.
#[test]
fn fiber_frame_displacement_continues_past_alternating_branches() {
    let push = r#",
    {"id":"PUSH","loads":[{"pattern":"LAT_45"}],
     "nonlinear":{"continue_from":"GRAV","events":"on",
         "save":{"min_steps":10,"max_steps":300},
         "control":{"type":"displacement","joint":"N2","dof":"UX","target":0.030}}}"#;
    let mut column: serde_json::Value = serde_json::from_str(&rc_column_json(
        0.25,
        1.0,
        push,
        "",
        false,
        r#"["P","M2","M3"]"#,
    ))
    .unwrap();
    column["load_patterns"][0]["node_loads"][0]["fz"] = serde_json::json!(-10.);
    column["hinge_properties"][0]["section"]["rectangle"]["fibers"] = serde_json::json!([3, 3]);
    let r = run_json(&column.to_string());
    let ux = |case| case_of(&r, case).displacement(&id("N2")).unwrap().ux;
    let displacement = ux("PUSH") - ux("GRAV");
    assert!(
        !r.notes.iter().any(|n| n.contains("PUSH stopped")),
        "{:?}",
        r.notes
    );
    assert!((displacement - 0.030).abs() < 1e-10, "{displacement:.10} m");
}

#[test]
fn direct_column_histories_are_identical_across_thread_caps() {
    use osab_solver::{RunOptions, Setting};
    for nonlinear in [false, true] {
        let history = format!(
            r#"{{
          "id":"TH","type":"direct","nonlinear":{nonlinear},
          "steps":{{"count":100,"dt":0.004}},
          "loads":[{{"pattern":"LAT_X","scale":35.0,"function":"PULSE"}}]
        }}"#
        );
        let column = rc_column_json(0.50, 1.0, "", &history, false, r#"["P","M2","M3"]"#);
        let model = Model::from_json(&column).unwrap();
        let solve = |threads| {
            let mut options = RunOptions::default();
            options.resources.threads = Setting::Value(threads);
            let results =
                osab_engine::run_with(&osab_mesh::StandardMesher, &model, None, &options).unwrap();
            assert!(
                max_case_of(&results, "TH")
                    .displacement(&id("N2"))
                    .unwrap()
                    .ux
                    > 0.0
            );
            serde_json::to_vec(&results).unwrap()
        };
        let one = solve(1);
        for cap in [2, 16] {
            assert!(solve(cap) == one, "nonlinear={nonlinear}, cap={cap}");
        }
    }
}

#[test]
fn events_default_to_on_with_frame_fibers_or_no_fibers() {
    use osab_solver::model::Events;
    let push = r#",
    {"id":"PUSH","loads":[{"pattern":"LAT_X"}],
     "nonlinear":{"continue_from":"GRAV",
         "control":{"type":"displacement","joint":"N2","dof":"UX","target":0.008}}}"#;
    let mut m: Model = serde_json::from_str(&rc_column_json(
        0.25,
        1.0,
        push,
        "",
        false,
        r#"["P","M2","M3"]"#,
    ))
    .unwrap();
    for fibers in [true, false] {
        if !fibers {
            m.frames[0].hinges.clear();
            m.hinge_properties.clear();
        }
        let mut written = m.clone();
        for c in &mut written.load_cases {
            let nl = c.nonlinear.as_mut().unwrap();
            assert_eq!(nl.events, None);
            assert!(nl.events_on(&m));
            nl.events = Some(Events::On);
        }
        assert!(run(&m).unwrap().to_json() == run(&written).unwrap().to_json());
    }
}

/// 3. Direct-integration time history with Rayleigh damping (`initial` vs `tangent` fiber damping).
#[test]
fn direct_history_tangent_vs_initial_damping() {
    let history = r#"
    {
      "id": "TH_TAN",
      "type": "direct",
      "nonlinear": true,
      "continue_from": "GRAV",
      "steps": { "count": 100, "dt": 0.004 },
      "loads": [{
        "pattern": "LAT_X",
        "scale": 35.0,
        "function": "PULSE"
      }],
      "damping": {
        "rayleigh": { "mass": 0.0, "stiffness": 0.005, "fibers": "tangent" }
      }
    },
    {
      "id": "TH_INIT",
      "type": "direct",
      "nonlinear": true,
      "continue_from": "GRAV",
      "steps": { "count": 100, "dt": 0.004 },
      "loads": [{
        "pattern": "LAT_X",
        "scale": 35.0,
        "function": "PULSE"
      }],
      "damping": {
        "rayleigh": { "mass": 0.0, "stiffness": 0.005, "fibers": "initial" }
      }
    }"#;

    let n2 = id("N2");
    let column = rc_column_json(0.50, 1.0, "", history, false, r#"["P","M2","M3"]"#);
    let r = run_json(&column);
    let mut missing: Model = serde_json::from_str(&column).unwrap();
    let damping = missing.history_cases[0].damping.as_mut().unwrap();
    damping.rayleigh.as_mut().unwrap().fibers = None;
    let default = run(&missing).unwrap();
    assert_eq!(
        serde_json::to_vec(&default).unwrap(),
        serde_json::to_vec(&r).unwrap()
    );
    let h_tan = max_case_of(&r, "TH_TAN");
    let h_init = max_case_of(&r, "TH_INIT");
    let ux_tan_max = h_tan.displacement(&n2).unwrap().ux;
    let ux_init_max = h_init.displacement(&n2).unwrap().ux;
    println!("peak UX, tangent {ux_tan_max:.8}, initial {ux_init_max:.8}");
    assert!(
        ux_tan_max > 0.020 && ux_tan_max < 0.032,
        "TH_TAN max Ux = {ux_tan_max:.6} m (expected in 0.020..0.032 m)"
    );
    assert!(
        ux_tan_max > ux_init_max * 1.10,
        "tangent fiber damping ({ux_tan_max:.6}) must be less overdamped than initial ({ux_init_max:.6})"
    );
    assert!(
        !h_tan.fiber_walls.is_empty(),
        "expected fiber_walls on history envelope"
    );
}

/// 4. Column with H1 (`L_p = L`, hinge at midheight) vs same column as a 1-panel fiber wall
///    turned into a frame: equal to round-off under axial + bending (both elastic and yielding).
#[test]
fn fiber_frame_equals_single_panel_fiber_wall_to_roundoff() {
    let wall_json = r#"{
  "version": 5,
  "units": { "force": "kN", "length": "m" },
  "materials": [
    {
      "id": "CONC",
      "E": 25000000.0,
      "nu": 0.2,
      "density": 0.0,
      "nonlinear": {
        "hysteresis": "concrete",
        "points": [
          [-0.010, -3000.0],
          [-0.002, -30000.0],
          [0.0, 0.0],
          [0.0001, 0.0],
          [0.010, 0.0]
        ]
      }
    },
    {
      "id": "STEEL",
      "E": 200000000.0,
      "nu": 0.3,
      "density": 0.0,
      "nonlinear": {
        "hysteresis": "kinematic",
        "points": [
          [-0.05, -400000.0],
          [-0.002, -400000.0],
          [0.0, 0.0],
          [0.002, 400000.0],
          [0.05, 400000.0]
        ]
      }
    }
  ],
  "sections": [],
  "area_sections": [
    {
      "id": "WSEC",
      "type": "shell-thin",
      "material": "CONC",
      "thickness": 0.3
    }
  ],
  "hinge_properties": [
    {
      "id": "FW",
      "type": "fiber-wall",
      "layout": "listed",
      "width": 2.0,
      "fibers": [
        { "x": -0.75, "area": 0.15, "material": "CONC" },
        { "x": -0.25, "area": 0.15, "material": "CONC" },
        { "x":  0.25, "area": 0.15, "material": "CONC" },
        { "x":  0.75, "area": 0.15, "material": "CONC" },
        { "x": -0.80, "area": 0.002, "material": "STEEL" },
        { "x":  0.80, "area": 0.002, "material": "STEEL" }
      ]
    }
  ],
  "nodes": [
    { "id": "B1", "x": -1.0, "y": 0.0, "z": 0.0 },
    { "id": "B2", "x":  1.0, "y": 0.0, "z": 0.0 },
    { "id": "T1", "x": -1.0, "y": 0.0, "z": 3.0 },
    { "id": "T2", "x":  1.0, "y": 0.0, "z": 3.0 }
  ],
  "supports": [
    { "node": "B1", "fix": "fixed" },
    { "node": "B2", "fix": "fixed" },
    { "node": "T1", "fix": ["uy", "rx", "rz"] },
    { "node": "T2", "fix": ["uy", "rx", "rz"] }
  ],
  "areas": [
    {
      "id": "W1",
      "type": "wall",
      "section": "WSEC",
      "nodes": ["B1", "B2", "T2", "T1"],
      "simplified": true,
      "hinges": [{ "property": "FW" }]
    }
  ],
  "load_patterns": [
    { "id": "P", "type": "dead", "node_loads": [{ "node": "T1", "fz": -500.0 }, { "node": "T2", "fz": -500.0 }], "self_weight": 0 },
    { "id": "M", "type": "other", "node_loads": [{ "node": "T1", "fz": 500.0 }, { "node": "T2", "fz": -500.0 }], "self_weight": 0 }
  ],
  "load_cases": [
    {
      "id": "PUSH",
      "type": "static",
      "loads": [
        { "pattern": "P", "scale": 1.0 },
        { "pattern": "M", "scale": 1.0 }
      ],
      "nonlinear": {}
    }
  ]
}"#;

    // Check the default on the assignment before capacity-only entries are stripped.
    let mut wall: Model = serde_json::from_str(wall_json).unwrap();
    let case = osab_solver::model::NonlinearCase::default();
    assert!(!case.events_on(&wall));
    wall.hinge_properties[0].behaviour = osab_solver::model::HingeBehaviour::Capacity;
    assert!(case.events_on(&wall));

    let frame_json = r#"{
  "version": 5,
  "units": { "force": "kN", "length": "m" },
  "materials": [
    {
      "id": "CONC",
      "E": 25000000.0,
      "nu": 0.2,
      "density": 0.0,
      "nonlinear": {
        "hysteresis": "concrete",
        "points": [
          [-0.010, -3000.0],
          [-0.002, -30000.0],
          [0.0, 0.0],
          [0.0001, 0.0],
          [0.010, 0.0]
        ]
      }
    },
    {
      "id": "STEEL",
      "E": 200000000.0,
      "nu": 0.3,
      "density": 0.0,
      "nonlinear": {
        "hysteresis": "kinematic",
        "points": [
          [-0.05, -400000.0],
          [-0.002, -400000.0],
          [0.0, 0.0],
          [0.002, 400000.0],
          [0.05, 400000.0]
        ]
      }
    }
  ],
  "sections": [
    {
      "id": "S1",
      "A": 0.6,
      "I22": 0.0045,
      "I33": 0.2,
      "J": 0.015,
      "As2": 0.5,
      "As3": 0.5,
      "width": 0.3,
      "depth": 2.0
    }
  ],
  "hinge_properties": [
    {
      "id": "FH",
      "type": "fiber-frame",
      "actions": ["P", "M3"],
      "length": 3.0,
      "section": {
        "fibers": [
          { "y": -0.75, "z": 0.0, "area": 0.15, "material": "CONC" },
          { "y": -0.25, "z": 0.0, "area": 0.15, "material": "CONC" },
          { "y":  0.25, "z": 0.0, "area": 0.15, "material": "CONC" },
          { "y":  0.75, "z": 0.0, "area": 0.15, "material": "CONC" },
          { "y": -0.80, "z": 0.0, "area": 0.002, "material": "STEEL" },
          { "y":  0.80, "z": 0.0, "area": 0.002, "material": "STEEL" }
        ]
      }
    }
  ],
  "nodes": [
    { "id": "B", "x": 0.0, "y": 0.0, "z": 0.0 },
    { "id": "T", "x": 0.0, "y": 0.0, "z": 3.0 }
  ],
  "supports": [
    { "node": "B", "fix": "fixed" },
    { "node": "T", "fix": ["uy", "rx", "rz"] }
  ],
  "frames": [
    {
      "id": "COL",
      "type": "frame",
      "nodes": ["B", "T"],
      "material": "CONC",
      "section": "S1",
      "hinges": [{ "property": "FH", "at": 0.5 }]
    }
  ],
  "load_patterns": [
    { "id": "PM", "type": "other", "node_loads": [{ "node": "T", "fz": -1000.0, "my": 1000.0 }], "self_weight": 0 }
  ],
  "load_cases": [
    {
      "id": "PUSH",
      "type": "static",
      "loads": [{ "pattern": "PM", "scale": 1.0 }],
      "nonlinear": {}
    }
  ]
}"#;

    let rw = run_json(wall_json);
    let rf = run_json(frame_json);
    let cw = case_of(&rw, "PUSH");
    let cf = case_of(&rf, "PUSH");

    let uz_t1 = cw.displacement(&id("T1")).unwrap().uz;
    let uz_t2 = cw.displacement(&id("T2")).unwrap().uz;
    let uz_wall = 0.5 * (uz_t1 + uz_t2);
    let ry_wall = (uz_t1 - uz_t2) / 2.0;

    let d_frame = cf.displacement(&id("T")).unwrap();
    // The removed-length frame piece stays a frame element with A and I33 scaled by 1e6 so it
    // retains self-weight, mass, member loads, releases, and stations; subtract its exact 1e-6
    // elastic series compliance to check fiber-hinge parity to roundoff.
    let du_rigid = (-1000.0) * 3.0 / (1e6 * 25_000_000.0 * 0.6);
    let dr_rigid = 1000.0 * 3.0 / (1e6 * 25_000_000.0 * 0.2);
    assert!(
        ((d_frame.uz - du_rigid) - uz_wall).abs() < 1e-11,
        "axial Uz mismatch: frame={} (corr={}) vs wall={}",
        d_frame.uz,
        d_frame.uz - du_rigid,
        uz_wall
    );
    assert!(
        ((d_frame.ry - dr_rigid) - ry_wall).abs() < 1e-11,
        "rotation Ry mismatch: frame={} (corr={}) vs wall={}",
        d_frame.ry,
        d_frame.ry - dr_rigid,
        ry_wall
    );
    let fw_w = &cw.fiber_walls[0];
    let fw_f = &cf.fiber_walls[0];
    assert!(
        (fw_f.steel_tension - fw_w.steel_tension).abs() < 1e-11,
        "steel tension strain mismatch: frame={} vs wall={}",
        fw_f.steel_tension,
        fw_w.steel_tension
    );
    assert!(
        (fw_f.concrete_compression - fw_w.concrete_compression).abs() < 1e-11,
        "concrete compression strain mismatch: frame={} vs wall={}",
        fw_f.concrete_compression,
        fw_w.concrete_compression
    );
}

/// 5. `hinge_rules` with `{"from": "section"}`, planar `["P", "M3"]`, and named refusals.
#[test]
fn fiber_frame_rules_planar_and_refusals() {
    let cases = r#",
    {
      "id": "EL_X",
      "type": "static",
      "loads": [{ "pattern": "LAT_X", "scale": 1.0 }],
      "nonlinear": { "continue_from": "GRAV" }
    }"#;

    let n2 = id("N2");
    let r_prop = run_json(&rc_column_json(
        0.25,
        1.0,
        cases,
        "",
        false,
        r#"["P","M2","M3"]"#,
    ));
    let r_rule = run_json(&rc_column_json(
        0.25,
        1.0,
        cases,
        "",
        true,
        r#"["P","M2","M3"]"#,
    ));
    let ux_p = case_of(&r_prop, "EL_X").displacement(&n2).unwrap().ux;
    let ux_r = case_of(&r_rule, "EL_X").displacement(&n2).unwrap().ux;
    assert!(
        (ux_p - ux_r).abs() < 1e-14,
        "hinge_rule with from:section must match explicit property: {ux_p} vs {ux_r}"
    );

    let r_planar = run_json(&rc_column_json(
        0.25,
        1.0,
        cases,
        "",
        false,
        r#"["P","M3"]"#,
    ));
    let ux_pl = case_of(&r_planar, "EL_X").displacement(&n2).unwrap().ux;
    assert!(
        (ux_pl - ux_p).abs() < 1e-12,
        "planar [P, M3] EL_X should match biaxial [P, M2, M3]: {ux_pl} vs {ux_p}"
    );

    let bad_lp: Model = serde_json::from_str(&rc_column_json(
        3.5,
        1.0,
        "",
        "",
        false,
        r#"["P","M2","M3"]"#,
    ))
    .unwrap();
    let err = run(&bad_lp).unwrap_err().to_string();
    assert!(
        err.contains("exceeds clear length"),
        "expected clear length refusal, got: {err}"
    );

    let bad_act: Model =
        serde_json::from_str(&rc_column_json(0.25, 1.0, "", "", false, r#"["P","V2"]"#)).unwrap();
    let err = run(&bad_act).unwrap_err().to_string();
    assert!(
        err.contains("not supported"),
        "expected unsupported action refusal, got: {err}"
    );

    let bad_cap_json = rc_column_json(0.25, 1.0, "", "", false, r#"["P","M2","M3"]"#).replace(
        r#""type": "fiber-frame","#,
        r#""type": "fiber-frame", "behaviour": "capacity","#,
    );
    let bad_cap: Model = serde_json::from_str(&bad_cap_json).unwrap();
    let err = run(&bad_cap).unwrap_err().to_string();
    assert!(
        err.contains("fiber-frame capacity: not built yet"),
        "expected capacity refusal, got: {err}"
    );
}

/// Member loads (uniform, trapezoidal, point inside L_p), full member length, station positions,
/// and base end-force recovery for fiber-frame hinges at base, both ends, and mid-height.
#[test]
fn fiber_frame_member_loads_and_station_recovery() {
    let configs: &[(&str, &str, f64, f64, f64)] = &[
        (
            "base",
            r#"[{ "property": "FH", "at": 0.0 }]"#,
            0.25,
            -20.0,
            -5.0,
        ),
        (
            "both_ends",
            r#"[{ "property": "FH", "at": 0.0 }, { "property": "FH", "at": 1.0 }]"#,
            0.25,
            -20.0,
            -5.0,
        ),
        (
            "mid_height",
            r#"[{ "property": "FH", "at": 0.5 }]"#,
            1.40,
            -20.0,
            -28.0,
        ),
    ];

    for &(label, hinges_json, pt_at, pt_rx, pt_my) in configs {
        let json = format!(
            r#"{{
  "version": 5,
  "units": {{ "force": "kN", "length": "m" }},
  "materials": [
    {{
      "id": "C24",
      "E": 25811000.0,
      "nu": 0.167,
      "density": 0.0,
      "nonlinear": {{
        "hysteresis": "concrete",
        "points": [[-0.004, -2640.0], [-0.002, -26400.0], [0.0, 0.0], [0.000003874, 100.0], [0.0001, 0.0], [0.01, 0.0]]
      }}
    }},
    {{
      "id": "S500",
      "E": 200000000.0,
      "nu": 0.3,
      "density": 0.0,
      "nonlinear": {{
        "hysteresis": "kinematic",
        "points": [[-0.05, -525000.0], [-0.002625, -525000.0], [0.0, 0.0], [0.002625, 525000.0], [0.05, 525000.0]]
      }}
    }}
  ],
  "sections": [
    {{
      "id": "C500",
      "A": 0.25,
      "I22": 0.005208333333,
      "I33": 0.005208333333,
      "J": 0.00879,
      "As2": 0.2083333333,
      "As3": 0.2083333333,
      "width": 0.5,
      "depth": 0.5,
      "rebar": {{
        "material": "S500",
        "cover": 0.04,
        "bars_2": 4,
        "bars_3": 4,
        "bar_area": 0.0003142
      }}
    }}
  ],
  "hinge_properties": [
    {{
      "id": "FH",
      "type": "fiber-frame",
      "actions": ["P", "M2", "M3"],
      "length": 0.5,
      "section": {{ "rectangle": {{ "b": 0.5, "h": 0.5, "concrete": "C24", "steel": "S500", "cover": 0.06, "bars": {{ "area": 0.0003142, "count": [5, 3] }} }} }}
    }}
  ],
  "nodes": [
    {{ "id": "B", "x": 0.0, "y": 0.0, "z": 0.0 }},
    {{ "id": "T", "x": 0.0, "y": 0.0, "z": 3.0 }}
  ],
  "supports": [{{ "node": "B", "fix": "fixed" }}],
  "frames": [
    {{
      "id": "COL",
      "type": "frame",
      "nodes": ["B", "T"],
      "material": "C24",
      "section": "C500",
      "hinges": {hinges_json}
    }}
  ],
  "load_cases": [
    {{
      "id": "GRAV",
      "type": "static",
      "node_loads": [{{ "node": "T", "fz": -500.0 }}],
      "nonlinear": {{}}
    }},
    {{
      "id": "UNIF",
      "type": "static",
      "frame_loads": [{{ "type": "uniform", "frame": "COL", "dir": "X", "w": 10.0 }}],
      "nonlinear": {{ "continue_from": "GRAV" }}
    }},
    {{
      "id": "TRAP",
      "type": "static",
      "frame_loads": [{{ "type": "trapezoidal", "frame": "COL", "dir": "X", "w1": 0.0, "w2": 12.0, "from": 0.0, "to": 3.0 }}],
      "nonlinear": {{ "continue_from": "GRAV" }}
    }},
    {{
      "id": "PT",
      "type": "static",
      "frame_loads": [{{ "type": "point", "frame": "COL", "dir": "X", "p": 20.0, "at": {pt_at} }}],
      "nonlinear": {{ "continue_from": "GRAV" }}
    }}
  ]
}}"#
        );

        let r = run_json(&json);
        let expected: &[(&str, f64, f64)] = &[
            ("UNIF", -30.0, -45.0),
            ("TRAP", -18.0, -36.0),
            ("PT", pt_rx, pt_my),
        ];
        for &(cname, exp_rx, exp_my) in expected {
            let c = case_of(&r, cname);
            let rxn = c.reaction(&id("B")).expect("base reaction");
            assert!(
                (rxn.fx - exp_rx).abs() < 1e-6,
                "{label}/{cname}: Rx = {}, My = {}, expected ({exp_rx}, {exp_my}), notes={:?}",
                rxn.fx,
                rxn.my,
                r.notes
            );
            assert!(
                (rxn.my - exp_my).abs() < 1e-6,
                "{label}/{cname}: My = {}, expected {exp_my}",
                rxn.my
            );
            let fr = c
                .frames
                .iter()
                .find(|e| e.element == id("COL"))
                .expect("COL element result");
            assert!(
                (fr.length - 3.0).abs() < 1e-12,
                "{label}/{cname}: member length = {}, expected 3.0",
                fr.length
            );
            let first_st = fr.stations.first().expect("first station");
            let last_st = fr.stations.last().expect("last station");
            assert!(
                first_st.x.abs() < 1e-9 && (last_st.x - 3.0).abs() < 1e-9,
                "{label}/{cname}: stations [{}, {}], expected [0.0, 3.0]",
                first_st.x,
                last_st.x
            );
            // Local +2 is global +X on a vertical column with angle 0, so base M3 matches support My
            // in magnitude (sign convention: base internal M3 = -My or +My depending on axis 3).
            assert!(
                (first_st.M3.abs() - exp_my.abs()).abs() < 1e-6,
                "{label}/{cname}: base station |M3| = {}, expected {}",
                first_st.M3.abs(),
                exp_my.abs()
            );
            assert!(
                (fr.end_forces[5].abs() - exp_my.abs()).abs() < 1e-6,
                "{label}/{cname}: end_forces[5] |M3| = {}, expected {}",
                fr.end_forces[5].abs(),
                exp_my.abs()
            );
        }
    }
}

/// Self-weight and total element mass of a column with two 0.5 m fiber-frame hinges equal
/// the same column without hinges.
#[test]
fn fiber_frame_self_weight_and_element_mass() {
    let make = |with_hinges: bool| {
        let hinges = if with_hinges {
            r#", "hinges": [{ "property": "FH", "at": 0.0 }, { "property": "FH", "at": 1.0 }]"#
        } else {
            ""
        };
        format!(
            r#"{{
  "version": 5,
  "units": {{ "force": "kN", "length": "m" }},
  "materials": [
    {{
      "id": "C24",
      "E": 25811000.0,
      "nu": 0.167,
      "density": 2.4,
      "weight": 24.0,
      "nonlinear": {{
        "hysteresis": "concrete",
        "points": [[-0.004, -2640.0], [-0.002, -26400.0], [0.0, 0.0], [0.000003874, 100.0], [0.0001, 0.0], [0.01, 0.0]]
      }}
    }},
    {{
      "id": "S500",
      "E": 200000000.0,
      "nu": 0.3,
      "density": 0.0,
      "nonlinear": {{
        "hysteresis": "kinematic",
        "points": [[-0.05, -525000.0], [-0.002625, -525000.0], [0.0, 0.0], [0.002625, 525000.0], [0.05, 525000.0]]
      }}
    }}
  ],
  "sections": [
    {{
      "id": "C500",
      "A": 0.25,
      "I22": 0.005208333333,
      "I33": 0.005208333333,
      "J": 0.00879,
      "As2": 0.2083333333,
      "As3": 0.2083333333,
      "width": 0.5,
      "depth": 0.5,
      "rebar": {{
        "material": "S500",
        "cover": 0.04,
        "bars_2": 4,
        "bars_3": 4,
        "bar_area": 0.0003142
      }}
    }}
  ],
  "hinge_properties": [
    {{
      "id": "FH",
      "type": "fiber-frame",
      "actions": ["P", "M2", "M3"],
      "length": 0.5,
      "section": {{ "rectangle": {{ "b": 0.5, "h": 0.5, "concrete": "C24", "steel": "S500", "cover": 0.06, "bars": {{ "area": 0.0003142, "count": [5, 3] }} }} }}
    }}
  ],
  "nodes": [
    {{ "id": "B", "x": 0.0, "y": 0.0, "z": 0.0 }},
    {{ "id": "T", "x": 0.0, "y": 0.0, "z": 3.0 }}
  ],
  "supports": [{{ "node": "B", "fix": "fixed" }}],
  "frames": [
    {{
      "id": "COL",
      "type": "frame",
      "nodes": ["B", "T"],
      "material": "C24",
      "section": "C500"{hinges}
    }}
  ],
  "load_cases": [
    {{ "id": "SW", "type": "static", "self_weight": 1.0 }}
  ],
  "modal_cases": [
    {{ "id": "MODAL", "modes": 3 }}
  ]
}}"#
        )
    };

    let r_plain = run_json(&make(false));
    let r_hinged = run_json(&make(true));

    let fz_plain = case_of(&r_plain, "SW").reaction(&id("B")).unwrap().fz;
    let fz_hinged = case_of(&r_hinged, "SW").reaction(&id("B")).unwrap().fz;
    assert!(
        (fz_plain - 18.0).abs() < 1e-9,
        "plain self-weight Fz = {fz_plain}, expected 18.0"
    );
    assert!(
        (fz_hinged - fz_plain).abs() < 1e-7,
        "hinged self-weight Fz = {fz_hinged} vs plain {fz_plain}"
    );

    let m_plain: f64 = r_plain
        .modal
        .as_ref()
        .unwrap()
        .masses
        .iter()
        .map(|m| m.ux)
        .sum();
    let m_hinged: f64 = r_hinged
        .modal
        .as_ref()
        .unwrap()
        .masses
        .iter()
        .map(|m| m.ux)
        .sum();
    let exp_mass = 18.0 / 9.80665;
    assert!(
        (m_plain - exp_mass).abs() < 1e-6,
        "plain total mass = {m_plain}, expected {exp_mass}"
    );
    assert!(
        (m_hinged - m_plain).abs() < 1e-9,
        "hinged total mass = {m_hinged} vs plain {m_plain}"
    );
}

/// Hinge damping (`"initial"` / `"member"` segments) on a mixed fiber-frame + M2/M3 member is
/// refused by name (while `"undamped"` succeeds); end releases on a rigid first segment are kept;
/// overlapping removed lengths are refused by name.
#[test]
fn fiber_frame_damping_cut_releases_and_overlap_refusal() {
    // 8a. Mixed backbone M3 hinge + fiber-frame hinge with segment hinge damping ("initial" or
    // "member") must be refused by name because damping_segments runs before removed-length cuts;
    // "undamped" still meshes cleanly with the rigid [0, 0.5] piece preserved.
    let mixed_json = |hinges_mode: &str| {
        format!(
            r#"{{
  "version": 5,
  "units": {{ "force": "kN", "length": "m" }},
  "materials": [
    {{
      "id": "C24",
      "E": 25811000.0,
      "nu": 0.167,
      "density": 2.4,
      "nonlinear": {{
        "hysteresis": "concrete",
        "points": [[-0.004, -2640.0], [-0.002, -26400.0], [0.0, 0.0], [0.0001, 100.0], [0.01, 0.0]]
      }}
    }},
    {{
      "id": "S500",
      "E": 200000000.0,
      "nu": 0.3,
      "density": 0.0,
      "nonlinear": {{
        "hysteresis": "kinematic",
        "points": [[-0.05, -525000.0], [-0.002625, -525000.0], [0.0, 0.0], [0.002625, 525000.0], [0.05, 525000.0]]
      }}
    }}
  ],
  "sections": [
    {{
      "id": "C500",
      "A": 0.25,
      "I22": 0.005208333333,
      "I33": 0.005208333333,
      "J": 0.00879,
      "As2": 0.2083333333,
      "As3": 0.2083333333,
      "width": 0.5,
      "depth": 0.5,
      "rebar": {{
        "material": "S500",
        "cover": 0.04,
        "bars_2": 4,
        "bars_3": 4,
        "bar_area": 0.0003142
      }}
    }}
  ],
  "hinge_properties": [
    {{
      "id": "FH",
      "type": "fiber-frame",
      "actions": ["P", "M2", "M3"],
      "length": 0.5,
      "section": {{ "rectangle": {{ "b": 0.5, "h": 0.5, "concrete": "C24", "steel": "S500", "cover": 0.06, "bars": {{ "area": 0.0003142, "count": [5, 3] }} }} }}
    }},
    {{
      "id": "BB",
      "direction": "M3",
      "relative": {{ "moment": false, "rotation": false }},
      "points": [[0.0, 400.0], [0.02, 420.0], [0.04, 100.0], [0.06, 100.0]]
    }}
  ],
  "nodes": [
    {{ "id": "B", "x": 0.0, "y": 0.0, "z": 0.0 }},
    {{ "id": "T", "x": 0.0, "y": 0.0, "z": 3.0 }}
  ],
  "supports": [{{ "node": "B", "fix": "fixed" }}],
  "frames": [
    {{
      "id": "COL",
      "type": "frame",
      "nodes": ["B", "T"],
      "material": "C24",
      "section": "C500",
      "hinges": [
        {{ "property": "FH", "at": 0.0 }},
        {{ "property": "BB", "at": 0.1 }}
      ]
    }}
  ],
  "functions": [
    {{ "id": "PULSE", "points": [[0.0, 0.0], [0.05, 1.0], [0.10, 0.0]] }}
  ],
  "history_cases": [
    {{
      "id": "TH",
      "type": "direct",
      "nonlinear": true,
      "steps": {{ "count": 5, "dt": 0.01 }},
      "damping": {{ "rayleigh": {{ "mass": 0.0, "stiffness": 0.002, "hinges": "{hinges_mode}" }} }},
      "loads": []
    }}
  ]
}}"#
        )
    };
    for mode in ["initial", "member"] {
        let model: Model = serde_json::from_str(&mixed_json(mode)).unwrap();
        let err = match osab_mesh::mesh(&model) {
            Err(e) => e.to_string(),
            Ok(_) => panic!("expected refusal for mixed fiber-frame + M3 with hinges: {mode}"),
        };
        assert!(
            err.contains(
                "hinge damping on a member with both a fiber-frame hinge and a moment hinge: not built yet"
            ),
            "unexpected error for mode {mode}: {err}"
        );
    }
    let undamped_model: Model = serde_json::from_str(&mixed_json("undamped")).unwrap();
    let meshed = osab_mesh::mesh(&undamped_model).unwrap();
    let rigid_len: f64 = meshed
        .model
        .frames
        .iter()
        .filter(|f| f.modifiers.I33 >= 1e5)
        .map(|f| {
            let a = meshed.model.node(&f.nodes[0]).unwrap();
            let b = meshed.model.node(&f.nodes[1]).unwrap();
            ((b.x - a.x).powi(2) + (b.y - a.y).powi(2) + (b.z - a.z).powi(2)).sqrt()
        })
        .sum();
    assert!(
        (rigid_len - 0.5).abs() < 1e-9,
        "total rigid length for undamped mixed member = {rigid_len}, expected 0.5"
    );

    // 8b. End release (T and M2) on a rigid first segment of a planar ["P", "M3"] fiber-frame hinge:
    // fixed-fixed column loaded at mid-height with fy and mz must have zero base Mx and Mz reactions.
    let rel_json = r#"{
  "version": 5,
  "units": { "force": "kN", "length": "m" },
  "materials": [
    {
      "id": "C24",
      "E": 25811000.0,
      "nu": 0.167,
      "density": 0.0,
      "nonlinear": {
        "hysteresis": "concrete",
        "points": [[-0.004, -2640.0], [-0.002, -26400.0], [0.0, 0.0], [0.0001, 100.0], [0.01, 0.0]]
      }
    },
    {
      "id": "S500",
      "E": 200000000.0,
      "nu": 0.3,
      "density": 0.0,
      "nonlinear": {
        "hysteresis": "kinematic",
        "points": [[-0.05, -525000.0], [-0.002625, -525000.0], [0.0, 0.0], [0.002625, 525000.0], [0.05, 525000.0]]
      }
    }
  ],
  "sections": [
    {
      "id": "C500",
      "A": 0.25,
      "I22": 0.005208333333,
      "I33": 0.005208333333,
      "J": 0.00879,
      "As2": 0.2083333333,
      "As3": 0.2083333333,
      "width": 0.5,
      "depth": 0.5,
      "rebar": {
        "material": "S500",
        "cover": 0.04,
        "bars_2": 4,
        "bars_3": 4,
        "bar_area": 0.0003142
      }
    }
  ],
  "hinge_properties": [
    {
      "id": "FH",
      "type": "fiber-frame",
      "actions": ["P", "M3"],
      "length": 0.5,
      "section": { "rectangle": { "b": 0.5, "h": 0.5, "concrete": "C24", "steel": "S500", "cover": 0.06, "bars": { "area": 0.0003142, "count": [5, 3] } } }
    }
  ],
  "nodes": [
    { "id": "B", "x": 0.0, "y": 0.0, "z": 0.0 },
    { "id": "M", "x": 0.0, "y": 0.0, "z": 1.5 },
    { "id": "T", "x": 0.0, "y": 0.0, "z": 3.0 }
  ],
  "supports": [
    { "node": "B", "fix": "fixed" },
    { "node": "T", "fix": "fixed" }
  ],
  "frames": [
    {
      "id": "COL",
      "type": "frame",
      "nodes": ["B", "T"],
      "material": "C24",
      "section": "C500",
      "releases": { "i": ["T", "M2"] },
      "hinges": [{ "property": "FH", "at": 0.0 }]
    }
  ],
  "load_cases": [
    {
      "id": "LOAD",
      "type": "static",
      "node_loads": [{ "node": "M", "fy": 10.0, "mz": 5.0 }],
      "nonlinear": {}
    }
  ]
}"#;
    let r_rel = run_json(rel_json);
    let c_rel = case_of(&r_rel, "LOAD");
    let rb = c_rel.reaction(&id("B")).unwrap();
    let rt = c_rel.reaction(&id("T")).unwrap();
    assert!(
        rb.mx.abs() < 1e-6,
        "released M2 at rigid end i must give zero base Mx, got {}",
        rb.mx
    );
    assert!(
        rb.mz.abs() < 1e-6,
        "released T at rigid end i must give zero base Mz, got {}",
        rb.mz
    );
    assert!(
        (rt.mz + 5.0).abs() < 1e-6,
        "top support must carry full torsion -5.0, got {}",
        rt.mz
    );

    // 8c. Overlapping removed lengths of two fiber-frame hinges must be refused by name.
    let overlap_json = r#"{
  "version": 5,
  "units": { "force": "kN", "length": "m" },
  "materials": [
    {
      "id": "C24",
      "E": 25811000.0,
      "nu": 0.167,
      "density": 0.0,
      "nonlinear": {
        "hysteresis": "concrete",
        "points": [[-0.004, -2640.0], [-0.002, -26400.0], [0.0, 0.0], [0.0001, 100.0], [0.01, 0.0]]
      }
    },
    {
      "id": "S500",
      "E": 200000000.0,
      "nu": 0.3,
      "density": 0.0,
      "nonlinear": {
        "hysteresis": "kinematic",
        "points": [[-0.05, -525000.0], [-0.002625, -525000.0], [0.0, 0.0], [0.002625, 525000.0], [0.05, 525000.0]]
      }
    }
  ],
  "sections": [
    {
      "id": "C500",
      "A": 0.25,
      "I22": 0.005208333333,
      "I33": 0.005208333333,
      "J": 0.00879,
      "As2": 0.2083333333,
      "As3": 0.2083333333,
      "width": 0.5,
      "depth": 0.5,
      "rebar": {
        "material": "S500",
        "cover": 0.04,
        "bars_2": 4,
        "bars_3": 4,
        "bar_area": 0.0003142
      }
    }
  ],
  "hinge_properties": [
    {
      "id": "FH1",
      "type": "fiber-frame",
      "actions": ["P", "M2", "M3"],
      "length": 1.0,
      "section": { "rectangle": { "b": 0.5, "h": 0.5, "concrete": "C24", "steel": "S500", "cover": 0.06, "bars": { "area": 0.0003142, "count": [5, 3] } } }
    },
    {
      "id": "FH2",
      "type": "fiber-frame",
      "actions": ["P", "M2", "M3"],
      "length": 1.0,
      "section": { "rectangle": { "b": 0.5, "h": 0.5, "concrete": "C24", "steel": "S500", "cover": 0.06, "bars": { "area": 0.0003142, "count": [5, 3] } } }
    }
  ],
  "nodes": [
    { "id": "B", "x": 0.0, "y": 0.0, "z": 0.0 },
    { "id": "T", "x": 0.0, "y": 0.0, "z": 3.0 }
  ],
  "supports": [{ "node": "B", "fix": "fixed" }],
  "frames": [
    {
      "id": "COL",
      "type": "frame",
      "nodes": ["B", "T"],
      "material": "C24",
      "section": "C500",
      "hinges": [
        { "property": "FH1", "at": 0.0 },
        { "property": "FH2", "at": 0.3 }
      ]
    }
  ],
  "load_cases": [
    { "id": "LC", "type": "static", "node_loads": [{ "node": "T", "fx": 10.0 }], "nonlinear": {} }
  ]
}"#;
    let overlap_model: Model = serde_json::from_str(overlap_json).unwrap();
    let err = run(&overlap_model).unwrap_err().to_string();
    assert!(
        err.contains("overlapping removed lengths") && err.contains("FH1") && err.contains("FH2"),
        "expected named overlap refusal, got: {err}"
    );
}

/// The column of `rc_column_json` (fiber-frame hinge `~hinge1` on COL1) beside a part that carries another link law,
/// apart from it and loaded with it: a column with a moment hinge (`plastic_link` false) or a plastic link.
/// A push at 45 degrees and two direct histories, one with its envelopes cut down to the primary kind (no
/// damping: the reactions under the hinge are then its own forces).
fn fiber_column_beside(plastic_link: bool) -> Model {
    use serde_json::json;
    let cases = r#",
    {"id":"PUSH","type":"static","loads":[{"pattern":"LAT_45"}],
     "nonlinear":{"continue_from":"GRAV","save":{"min_steps":10,"max_steps":300},
         "control":{"type":"displacement","joint":"N2","dof":"UX","target":0.006}}}"#;
    let history = |id: &str, envelopes: &str| {
        format!(
            r#"{{"id":"{id}","type":"direct","nonlinear":true,"continue_from":"GRAV",
              "steps":{{"count":20,"dt":0.004}},"tolerance":1e-9,
              "loads":[{{"pattern":"LAT_45","scale":12.0,"function":"PULSE"}}],
              "output":{{{envelopes}"snapshots":{{"times":[0.024,0.048,0.08]}}}}}}"#
        )
    };
    let histories = format!(
        "{},{}",
        history("TH", ""),
        history("TH_PRIMARY", r#""envelopes":["primary"],"#)
    );
    let mut m: serde_json::Value = serde_json::from_str(&rc_column_json(
        0.25,
        1.0,
        cases,
        &histories,
        false,
        r#"["P","M2","M3"]"#,
    ))
    .unwrap();
    let add = |m: &mut serde_json::Value, key: &str, item: serde_json::Value| {
        if m[key].is_null() {
            m[key] = json!([]);
        }
        m[key].as_array_mut().unwrap().push(item);
    };
    add(&mut m, "nodes", json!({"id": "D1", "x": 50.0}));
    add(&mut m, "supports", json!({"node": "D1", "fix": "fixed"}));
    add(
        &mut m,
        "masses",
        json!({"node": "D2", "ux": 1.0, "uy": 1.0, "uz": 1.0}),
    );
    if plastic_link {
        add(&mut m, "nodes", json!({"id": "D2", "x": 51.0}));
        add(
            &mut m,
            "supports",
            json!({"node": "D2", "fix": ["uy", "uz", "rx", "ry", "rz"]}),
        );
        add(
            &mut m,
            "link_properties",
            json!({"id": "PL", "stiffness": {"U1": 20000}, "nonlinear": {"U1": {
                "law": "plastic", "hysteresis": "kinematic",
                "points": [[-0.04, -500], [-0.01, -200], [0, 0], [0.01, 200], [0.04, 500]]}}}),
        );
        add(
            &mut m,
            "links",
            json!({"id": "PLINK", "type": "linear", "nodes": ["D1", "D2"], "property": "PL"}),
        );
    } else {
        add(&mut m, "nodes", json!({"id": "D2", "x": 50.0, "z": 3.0}));
        add(
            &mut m,
            "hinge_properties",
            json!({"id": "MH", "type": "moment-rotation", "direction": "M3",
                "points": [[0.002, 500.0], [0.022, 600.0], [0.042, 650.0], [0.102, 700.0]],
                "beyond_last": "extrapolate", "hysteresis": "kinematic"}),
        );
        let mut column = m["frames"][0].clone();
        column["id"] = json!("COL2");
        column["nodes"] = json!(["D1", "D2"]);
        column["hinges"] = json!([{"property": "MH", "at": 0.02}]);
        add(&mut m, "frames", column);
    }
    for p in m["load_patterns"].as_array_mut().unwrap() {
        if p["id"] == "LAT_45" {
            p["node_loads"]
                .as_array_mut()
                .unwrap()
                .push(json!({"node": "D2", "fx": 3.0}));
        }
    }
    serde_json::from_value(m).unwrap()
}

/// The fiber hinge's link carries what its own fibers add up to, and the reactions under it balance the
/// column: every saved step, history output step, maximum and minimum of `r`.
fn check_fiber_hinge_and_reactions(r: &Results, what: &str) {
    const Z_H: f64 = 0.06;
    let near = |a: f64, b: f64, size: f64| (a - b).abs() <= 1e-6 * size;
    let (n1, n2, d1) = (id("N1"), id("N2"), id("D1"));
    for case in ["PUSH", "TH", "TH_PRIMARY"] {
        // The solver alone also hands on a history's head (its time series); a run of the engine does not.
        let of_case: Vec<_> = r
            .cases
            .iter()
            .filter(|c| c.id.0 == case && c.saved != Some(Saved::History))
            .collect();
        let numbered = |c: &&&CaseResults| matches!(c.step, Some(Step::Number(_)));
        let steps = of_case.iter().filter(numbered).count();
        // The push: its start and at least ten steps; a history: its three output steps.
        assert!(
            if case == "PUSH" {
                steps > 10
            } else {
                steps == 3
            },
            "{what} {case}: {steps} steps"
        );
        assert_eq!(of_case.len(), steps + 2, "{what} {case}: max and min");
        for c in of_case {
            let at = format!("{what} {case} {:?}", c.step);
            let hinge = c.links.iter().find(|l| l.element.0 == "~hinge1").unwrap();
            let fibers = c
                .fiber_walls
                .iter()
                .find(|w| w.element.0 == "~hinge1")
                .unwrap();
            let s = &hinge.stations[0];
            assert!(
                near(s.P, fibers.axial, 1000.0),
                "{at}: hinge P {}, its fibers {}",
                s.P,
                fibers.axial
            );
            assert!(
                near(s.M3, fibers.moment, 1000.0),
                "{at}: hinge M3 {}, its fibers {}",
                s.M3,
                fibers.moment
            );
            if matches!(c.step, Some(Step::Max | Step::Min)) {
                continue;
            }
            let reaction = |n: &Id| c.reactions.iter().find(|x| &x.node == n).unwrap().values;
            let base = reaction(&n1);
            // Joined by the stiffened piece below the hinge, which has no load of its own.
            assert!(near(base.fz, -s.P, 1000.0), "{at}: FZ {}", base.fz);
            assert!(
                near(base.my, -s.M3 + Z_H * base.fx, 1000.0)
                    && near(base.mx, s.M2 - Z_H * base.fy, 1000.0),
                "{at}: base moments {} {}, hinge {} {}",
                base.mx,
                base.my,
                s.M2,
                s.M3
            );
            if case != "PUSH" {
                continue;
            }
            // The push: the whole column against its loads.
            let level = c.level.unwrap();
            let v = 10.0 * level * std::f64::consts::FRAC_1_SQRT_2;
            assert!(near(s.P, -1000.0, 1000.0), "{at}: P {}", s.P);
            assert!(
                near(s.M2, v * (3.0 - Z_H), 1000.0) && near(s.M3, v * (3.0 - Z_H), 1000.0),
                "{at}: M2 {}, M3 {}, V {v}",
                s.M2,
                s.M3
            );
            assert!(
                near(base.fx, -v, 1000.0) && near(base.my, -3.0 * v, 1000.0),
                "{at}: base {base:?}"
            );
            assert!(
                near(reaction(&d1).fx, -3.0 * level, 1000.0),
                "{at}: the other part's base {:?}",
                reaction(&d1)
            );
            let e = c.equilibrium.as_ref().unwrap();
            assert!(e.relative_error < 1e-6, "{at}: {e:?}");
        }
        // The push and the histories moved the column past cracking.
        assert!(
            max_case_of(r, case).displacement(&n2).unwrap().ux > 0.002,
            "{what} {case}"
        );
    }
}

/// The recovered force of a fiber-frame hinge does not depend on where its link stands among the links with
/// other laws: beside a moment hinge and beside a plastic link, the links in both orders.
#[test]
fn fiber_hinge_forces_hold_in_every_link_order() {
    for plastic_link in [false, true] {
        let meshed = osab_mesh::mesh(&fiber_column_beside(plastic_link))
            .unwrap()
            .model;
        assert_eq!(meshed.links.len(), 2);
        let fiber = meshed
            .links
            .iter()
            .position(|l| l.id.0 == "~hinge1")
            .unwrap();
        for first in [true, false] {
            let mut m = meshed.clone();
            if (fiber == 0) != first {
                m.links.reverse();
            }
            let what = format!("plastic link {plastic_link}, fiber hinge first {first}");
            check_fiber_hinge_and_reactions(&osab_solver::analyze(&m).unwrap(), &what);
        }
    }
}

/// The same through a run of the whole model, in memory and streamed into a results folder.
#[test]
fn fiber_hinge_forces_hold_in_a_streamed_folder() {
    use osab_engine::store::{self, FolderSink, RunWriter, Stored};
    use osab_solver::later::Kind;
    let model = fiber_column_beside(false);
    let r = run(&model).unwrap();
    check_fiber_hinge_and_reactions(&r, "run");

    let dir = std::env::temp_dir().join(format!("osab_fiber_links_{}.results", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut options = osab_solver::RunOptions::default();
    let sink = std::sync::Arc::new(
        FolderSink::new(RunWriter::create(&dir, &model).unwrap()).with_options(&options),
    );
    options.history_sink = Some(sink.clone());
    let rest = osab_engine::run_each_with(
        &osab_mesh::StandardMesher,
        &model,
        None,
        &options,
        &mut |c| sink.case(&c).map_err(osab_solver::Error::Invalid),
    )
    .unwrap();
    options.history_sink = None;
    sink.finish(&model, rest).unwrap();

    let mut stored = Stored::open(&dir).unwrap();
    let same = |got: &serde_json::Value, want: &CaseResults, what: &str| {
        for (key, value) in [
            ("links", serde_json::to_value(&want.links).unwrap()),
            ("reactions", serde_json::to_value(&want.reactions).unwrap()),
            (
                "fiber_walls",
                serde_json::to_value(&want.fiber_walls).unwrap(),
            ),
        ] {
            assert!(got[key] == value, "{what}: {key} differ");
        }
    };
    for case in ["PUSH", "TH", "TH_PRIMARY"] {
        let of_case = || r.cases.iter().filter(move |c| c.id.0 == case);
        for (name, step) in [("max", Step::Max), ("min", Step::Min)] {
            let k = stored.entry(case, Some(name)).unwrap();
            let got = store::get(&mut stored, k, Kind::Primary).unwrap();
            let want = of_case().find(|c| c.step == Some(step)).unwrap();
            same(&got, want, &format!("{case} {name}"));
        }
        // The output steps, in their order.
        let k = stored.entry(case, Some("max")).unwrap();
        let steps = of_case().filter(|c| matches!(c.step, Some(Step::Number(_))));
        for (n, want) in steps.enumerate() {
            let got = stored.snapshot_block(k, n, Kind::Primary).unwrap();
            let got = got.expect("stored by the run");
            same(&got, want, &format!("{case} snapshot {n}"));
        }
    }
    drop(stored);
    let _ = std::fs::remove_dir_all(&dir);
}
