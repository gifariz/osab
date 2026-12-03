use super::{analyze, Error, Model, Results};

/// A cantilever drawn in -X (reversed by the end-order rule) with a rotated section and local and
/// partial member loads must behave exactly like the same beam drawn in +X and turned 180 degrees about Z.
#[test]
fn reversed_member_keeps_its_meaning() {
    let build = |reverse: bool| {
        // The -X beam is the +X beam turned 180 degrees about global Z (same local axes and loads).
        let s = if reverse { -1.0 } else { 1.0 };
        let json = format!(
            r#"{{
                "materials": [{{"id": "m", "E": 200e6, "nu": 0.3}}],
                "sections": [{{"id": "s", "A": 0.01, "I22": 5e-5, "I33": 2e-4, "J": 1e-5}}],
                "nodes": [{{"id": "1", "x": 0}}, {{"id": "2", "x": {x}}}],
                "frames": [{{"id": "1", "type": "frame", "nodes": ["1", "2"], "material": "m",
                               "section": "s", "angle": 25}}],
                "supports": [{{"node": "1", "fix": "fixed"}}],
                "load_cases": [{{"id": "LC", "frame_loads": [
                    {{"type": "uniform", "frame": "1", "dir": "2", "w": -3, "from": 0.5, "to": 2.5}},
                    {{"type": "point", "frame": "1", "dir": "3", "p": 2, "at": 3}},
                    {{"type": "point", "frame": "1", "dir": "1", "p": 5, "at": 1}}]}}]
            }}"#,
            x = 4.0 * s
        );
        analyze(&Model::from_json(&json).unwrap()).unwrap()
    };
    let plus = build(false);
    let minus = build(true);
    assert!(plus.notes.is_empty());
    assert!(minus.notes[0].contains("Reversed"));
    let dp = plus.cases[0].displacement(&"2".into()).unwrap().as_array();
    let dm = minus.cases[0].displacement(&"2".into()).unwrap().as_array();
    // A 180-degree turn about Z maps (ux, uy, uz, rx, ry, rz) to (-ux, -uy, uz, -rx, -ry, rz).
    let mirror = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0];
    for d in 0..6 {
        assert!(
            (dp[d] - mirror[d] * dm[d]).abs() < 1e-12,
            "dof {d}: {} vs {}",
            dp[d],
            dm[d]
        );
    }
}

const MAT_SEC: &str = r#""materials": [{"id": "m", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "s", "A": 0.01, "I22": 5e-5, "I33": 2e-4, "J": 1e-5}]"#;

fn run(body: &str) -> Result<Results, Error> {
    analyze(&Model::from_json(&format!("{{{MAT_SEC}, {body}}}"))?)
}

fn invalid(body: &str) -> String {
    match run(body) {
        Err(Error::Invalid(msg)) => msg,
        other => panic!("expected an invalid-model error, got {other:?}"),
    }
}

const BEAM: &str = r#""nodes": [{"id": "1", "x": 0}, {"id": "2", "x": 4}],
        "frames": [{"id": "1", "type": "frame", "nodes": ["1", "2"], "material": "m", "section": "s"}]"#;

#[test]
fn mechanism_is_reported_with_node_and_dof() {
    // 2D beam on two rollers: nothing stops it sliding along X.
    let r = run(&format!(
        r#""dimension": "2D", "on_instability": "stop", {BEAM}, "supports": [{{"node": "1", "fix": ["uz"]}}, {{"node": "2", "fix": ["uz"]}}],
            "load_cases": [{{"id": "LC", "node_loads": [{{"node": "2", "fz": -1}}]}}]"#
    ));
    match r {
        Err(Error::Unstable { dof, .. }) => assert_eq!(dof, "ux"),
        other => panic!("expected Unstable, got {other:?}"),
    }
}

#[test]
fn moment_on_truss_only_node_is_a_mechanism() {
    // A loaded direction keeps its equation even with no stiffness at all: by default the run goes on
    // with the unstable-structure warning naming it; with "stop" it is an error.
    let body = r#""nodes": [{"id": "1", "x": 0}, {"id": "2", "x": 4}],
            "frames": [{"id": "1", "type": "truss", "nodes": ["1", "2"], "material": "m", "section": "s"}],
            "supports": [{"node": "1", "fix": "pinned"}, {"node": "2", "fix": ["uy", "uz"]}],
            "load_cases": [{"id": "LC", "node_loads": [{"node": "2", "fx": 1, "my": 2}]}]"#;
    let r = run(body).expect("runs");
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("carry load but are held by almost nothing")
                && n.contains("2 RY (LC: 2.0000)")),
        "{:?}",
        r.notes
    );
    assert!(
        r.instabilities
            .iter()
            .any(|i| i.node.0 == "2" && i.dof == "ry"),
        "{:?}",
        r.instabilities
    );
    match run(&format!(r#"{body}, "on_instability": "stop""#)) {
        Err(Error::Unstable { dof, .. }) => assert_eq!(dof, "ry"),
        other => panic!("expected Unstable, got {other:?}"),
    }
}

#[test]
fn plane_models_reject_out_of_plane_geometry_and_loads() {
    let fixed = r#""supports": [{"node": "1", "fix": "fixed"}]"#;
    let msg = invalid(&format!(
        r#""dimension": "2D", "nodes": [{{"id": "1"}}, {{"id": "2", "x": 4, "y": 3}}],
            "frames": [{{"id": "1", "type": "frame", "nodes": ["1", "2"], "material": "m", "section": "s"}}],
            {fixed}, "load_cases": []"#
    ));
    assert!(msg.contains("X-Z plane"), "{msg}");
    let msg = invalid(&format!(
        r#""dimension": "2D", {BEAM}, {fixed},
            "load_cases": [{{"id": "LC", "node_loads": [{{"node": "2", "fy": 5}}]}}]"#
    ));
    assert!(msg.contains("out-of-plane"), "{msg}");
    let msg = invalid(&format!(
        r#""dimension": "2D", {BEAM}, {fixed},
            "load_cases": [{{"id": "LC", "frame_loads": [{{"type": "uniform", "frame": "1", "dir": "3", "w": 1}}]}}]"#
    ));
    assert!(msg.contains("out-of-plane"), "{msg}");
}

#[test]
fn a_plane_grid_keeps_only_uz_rx_ry_and_matches_the_3d_run() {
    // Two beams in an L at z = 3, fixed at the far ends: a vertical load and moments at the corner
    // bend and twist them. With only vertical loads the 3D run is the same.
    let body = |dim: &str| {
        format!(
            r#""dimension": "{dim}", "nodes": [{{"id": "1", "z": 3}}, {{"id": "2", "x": 4, "z": 3}}, {{"id": "3", "x": 4, "y": 3, "z": 3}}],
                "frames": [{{"id": "1", "type": "frame", "nodes": ["1", "2"], "material": "m", "section": "s"}},
                           {{"id": "2", "type": "frame", "nodes": ["2", "3"], "material": "m", "section": "s"}}],
                "supports": [{{"node": "1", "fix": "fixed"}}, {{"node": "3", "fix": "fixed"}}],
                "load_cases": [{{"id": "LC", "node_loads": [{{"node": "2", "fz": -10, "mx": 3, "my": -2}}],
                                 "frame_loads": [{{"type": "uniform", "frame": "1", "dir": "Z", "w": -2}}]}}]"#
        )
    };
    let (g, d3) = (run(&body("grid")).unwrap(), run(&body("3D")).unwrap());
    let ug = g.cases[0].displacement(&"2".into()).unwrap().as_array();
    let u3 = d3.cases[0].displacement(&"2".into()).unwrap().as_array();
    assert!(ug[2] < 0.0);
    for k in 0..6 {
        assert!(
            (ug[k] - u3[k]).abs() <= 1e-12 * ug[2].abs(),
            "dof {k}: {} vs {}",
            ug[k],
            u3[k]
        );
    }
    assert_eq!([ug[0], ug[1], ug[5]], [0.0, 0.0, 0.0]);
    // Loads and geometry out of the grid's plane are refused.
    let msg = invalid(&body("grid").replace(r#""fz": -10"#, r#""fx": 1"#));
    assert!(
        msg.contains("out-of-plane") && msg.contains("plane grid"),
        "{msg}"
    );
    let msg = invalid(&body("grid").replace(r#""dir": "Z""#, r#""dir": "X""#));
    assert!(msg.contains("out-of-plane (X)"), "{msg}");
    let msg = invalid(&body("grid").replace(r#""y": 3, "z": 3"#, r#""y": 3, "z": 4"#));
    assert!(msg.contains("one X-Y plane"), "{msg}");
}

#[test]
fn gravity_only_3d_holds_ux_uy_rz_on_every_level() {
    // Two stories of one bay (columns and beams), an unsymmetric vertical load that would sway the frame:
    // "gravity" gives the 3D run with UX, UY and RZ restrained at every joint, on any number of levels.
    let body = |dim: &str, held: &str| {
        let mut nodes = vec![];
        let mut frames = vec![];
        let mut supports = vec![];
        let mut f = 0;
        for (k, z) in [0.0, 3.0, 6.0].iter().enumerate() {
            for (i, (x, y)) in [(0.0, 0.0), (5.0, 0.0), (5.0, 4.0), (0.0, 4.0)]
                .iter()
                .enumerate()
            {
                let id = format!("{k}{i}");
                nodes.push(format!(r#"{{"id": "{id}", "x": {x}, "y": {y}, "z": {z}}}"#));
                if k == 0 {
                    supports.push(format!(r#"{{"node": "{id}", "fix": "fixed"}}"#));
                    continue;
                }
                if !held.is_empty() {
                    supports.push(format!(r#"{{"node": "{id}", "fix": {held}}}"#));
                }
                f += 1;
                frames.push(format!(r#"{{"id": "C{f}", "type": "frame", "nodes": ["{}{i}", "{id}"], "material": "m", "section": "s"}}"#, k - 1));
                let j = (i + 1) % 4;
                frames.push(format!(r#"{{"id": "B{f}", "type": "frame", "nodes": ["{id}", "{k}{j}"], "material": "m", "section": "s"}}"#));
            }
        }
        format!(
            r#""dimension": "{dim}", "nodes": [{}], "frames": [{}], "supports": [{}],
                "load_cases": [{{"id": "LC", "node_loads": [{{"node": "21", "fz": -10, "mx": 2}}],
                                 "frame_loads": [{{"type": "uniform", "frame": "B1", "dir": "Z", "w": -3}}]}}]"#,
            nodes.join(", "),
            frames.join(", "),
            supports.join(", ")
        )
    };
    let g = run(&body("gravity", "")).unwrap();
    let held = run(&body("3D", r#"["ux", "uy", "rz"]"#)).unwrap();
    let free = run(&body("3D", "")).unwrap();
    let n = |r: &Results, id: &str| r.cases[0].displacement(&id.into()).unwrap().as_array();
    for k in ["11", "21", "22", "13"] {
        let (a, b) = (n(&g, k), n(&held, k));
        for d in 0..6 {
            assert!(
                (a[d] - b[d]).abs() <= 1e-12 * (1.0 + b[2].abs()),
                "{k} dof {d}: {} vs {}",
                a[d],
                b[d]
            );
        }
        assert_eq!([a[0], a[1], a[5]], [0.0, 0.0, 0.0]);
    }
    // Without the holds the frame sways: the gravity-only run is another model.
    assert!(n(&free, "21")[0].abs() > 1e-9);
    // Lateral loads are refused.
    let msg = invalid(&body("gravity", "").replace(r#""fz": -10"#, r#""fx": 1"#));
    assert!(msg.contains("gravity-only"), "{msg}");
}

#[test]
fn bad_input_is_rejected_with_a_message() {
    let cases = [
        (
            r#""nodes": [{"id": "1"}], "frames": [{"id": "1", "type": "frame", "nodes": ["1", "9"], "material": "m", "section": "s"}]"#,
            "unknown node",
        ),
        (
            r#""nodes": [{"id": "1"}, {"id": "2"}], "frames": [{"id": "1", "type": "frame", "nodes": ["1", "2"], "material": "m", "section": "s"}]"#,
            "zero length",
        ),
        (
            r#""nodes": [{"id": "1"}, {"id": "1", "x": 1}], "frames": []"#,
            "duplicate node",
        ),
        (
            r#""nodes": [{"id": "1"}, {"id": "2", "x": 1}], "frames": [{"id": "1", "type": "truss", "nodes": ["1", "2"], "material": "m", "section": "s"}],
                "load_cases": [{"id": "LC", "frame_loads": [{"type": "point", "frame": "1", "dir": "Z", "p": 1, "at": 0.5}]}]"#,
            "truss",
        ),
        (
            &format!(
                r#"{BEAM}, "load_cases": [{{"id": "LC", "frame_loads": [{{"type": "point", "frame": "1", "dir": "Z", "p": 1, "at": 5}}]}}]"#
            ),
            "within",
        ),
    ];
    for (body, expect) in cases {
        let msg = invalid(body);
        assert!(msg.contains(expect), "expected '{expect}' in: {msg}");
    }
    // Missing G and nu.
    let r = Model::from_json(
        r#"{"materials": [{"id": "m", "E": 1}], "sections": [], "nodes": [], "frames": []}"#,
    );
    assert!(matches!(r, Err(Error::Invalid(m)) if m.contains("G or nu")));
}

#[test]
fn point_load_inside_member_gives_stations_on_both_sides() {
    // Simply supported, P = 10 down at midspan: V2 jumps from -5 to +5 at the load (V2 is the
    // force on the positive face along +2, so the upward left reaction gives V2 = -5), and the
    // moment peak P L / 4 = 10 sits at the load.
    let r = run(&format!(
            r#""dimension": "2D", {BEAM}, "supports": [{{"node": "1", "fix": ["ux", "uz"]}}, {{"node": "2", "fix": ["uz"]}}],
            "load_cases": [{{"id": "LC", "frame_loads": [{{"type": "point", "frame": "1", "dir": "Z", "p": -10, "at": 2}}]}}]"#
        ))
        .unwrap();
    let st = &r.cases[0].frames[0].stations;
    let at: Vec<_> = st.iter().filter(|s| (s.x - 2.0).abs() < 1e-12).collect();
    assert_eq!(at.len(), 2);
    assert!((at[0].V2 + 5.0).abs() < 1e-9 && (at[1].V2 - 5.0).abs() < 1e-9);
    assert!((at[0].M3 - 10.0).abs() < 1e-9 && (at[1].M3 - 10.0).abs() < 1e-9);
    assert!(st.windows(2).all(|w| w[0].x <= w[1].x));
}

#[test]
fn point_load_at_end_i_is_inside_the_member() {
    // A load right at the support goes straight into it: no shear in the span.
    let r = run(&format!(
            r#""dimension": "2D", {BEAM}, "supports": [{{"node": "1", "fix": ["ux", "uz"]}}, {{"node": "2", "fix": ["uz"]}}],
            "load_cases": [{{"id": "LC", "frame_loads": [{{"type": "point", "frame": "1", "dir": "Z", "p": -10, "at": 0}}]}}]"#
        ))
        .unwrap();
    let e = &r.cases[0].frames[0];
    assert!(e.forces_at(0.0)[1].abs() < 1e-12);
    assert!((r.cases[0].reaction(&"1".into()).unwrap().fz - 10.0).abs() < 1e-12);
}

#[test]
fn equilibrium_uses_supports_only_and_reports_residual() {
    let r = run(&format!(
            r#"{BEAM}, "supports": [{{"node": "1", "fix": "fixed"}}],
            "load_cases": [{{"id": "LC", "node_loads": [{{"node": "2", "fy": 3, "fz": -10, "mx": 1}}],
                "frame_loads": [{{"type": "uniform", "frame": "1", "dir": "Z", "w": -2}}]}}]"#
        ))
        .unwrap();
    let eq = r.cases[0].equilibrium.as_ref().unwrap();
    assert!(eq.is_ok(), "{eq:?}");
    // Reactions in the check are exactly the reported support reactions here.
    let rep = r.cases[0].reaction(&"1".into()).unwrap().as_array();
    for d in 0..3 {
        assert!((eq.reactions[d] - rep[d]).abs() < 1e-9);
    }
    assert!((eq.applied[2] - (-10.0 - 8.0)).abs() < 1e-12);
}

#[test]
fn stiff_member_on_soft_support_solves_with_a_note() {
    let r = analyze(
            &Model::from_json(
                r#"{"materials": [{"id": "m", "E": 200e6, "nu": 0.3}],
                "sections": [{"id": "soft", "A": 1e-6}, {"id": "stiff", "A": 1e5}],
                "nodes": [{"id": "1"}, {"id": "2", "x": 1}, {"id": "3", "x": 2}],
                "frames": [{"id": "1", "type": "truss", "nodes": ["1", "2"], "material": "m", "section": "soft"},
                             {"id": "2", "type": "truss", "nodes": ["2", "3"], "material": "m", "section": "stiff"}],
                "supports": [{"node": "1", "fix": "pinned"}, {"node": "2", "fix": ["uy", "uz"]}, {"node": "3", "fix": ["uy", "uz"]}],
                "load_cases": [{"id": "LC", "node_loads": [{"node": "3", "fx": 1}]}]}"#,
            )
            .unwrap(),
        )
        .unwrap();
    // About 11 of 16 digits are lost (stiffness ratio 1e-11): from the note's 10, so it is noted, and the
    // result is still right.
    assert!(r.notes.iter().any(|n| n.contains("Ill-conditioned")));
    // Soft bar EA/L = 200 carries the load.
    let ux = r.cases[0].displacement(&"3".into()).unwrap().ux;
    assert!((ux - 1.0 / 200.0).abs() < 1e-7, "{ux}");
}

#[test]
fn springs_support_a_cantilever_and_report_their_forces() {
    // 2D cantilever whose base is held by springs in UZ and RY (UX restrained), tip load P down.
    let (kz, kr, p, l, ei): (f64, f64, f64, f64, f64) = (5000.0, 20000.0, 10.0, 4.0, 200e6 * 2e-4);
    let r = run(&format!(
        r#""dimension": "2D", {BEAM}, "supports": [{{"node": "1", "fix": ["ux"]}}],
            "springs": [{{"node": "1", "uz": {kz}, "ry": {kr}}}],
            "load_cases": [{{"id": "LC", "node_loads": [{{"node": "2", "fz": -{p}}}]}}]"#
    ))
    .unwrap();
    let c = &r.cases[0];
    let tip = c.displacement(&"2".into()).unwrap().uz;
    let expect = -(p / kz + p * l * l / kr + p * l.powi(3) / (3.0 * ei));
    assert!((tip - expect).abs() < 1e-12, "{tip} vs {expect}");
    // Spring forces are reported as reactions (forces on the structure).
    let base = c.reaction(&"1".into()).unwrap();
    assert!(
        (base.fz - p).abs() < 1e-9 && (base.my + p * l).abs() < 1e-9,
        "{base:?}"
    );
    assert!(c.equilibrium_ok(), "{:?}", c.equilibrium);
    assert!(r.notes.is_empty(), "{:?}", r.notes);
}

#[test]
fn spring_on_a_restrained_dof_does_nothing_and_says_so() {
    let r = run(&format!(
        r#"{BEAM}, "supports": [{{"node": "1", "fix": "fixed"}}],
            "springs": [{{"node": "1", "uz": 100}}, {{"node": "2", "ux": 50}}],
            "load_cases": [{{"id": "LC", "node_loads": [{{"node": "2", "fx": 5, "fz": -1}}]}}]"#
    ))
    .unwrap();
    assert!(
        r.notes.iter().any(|n| n.contains("no effect: 1:uz")),
        "{:?}",
        r.notes
    );
    let c = &r.cases[0];
    assert!((c.reaction(&"1".into()).unwrap().fz - 1.0).abs() < 1e-12);
    // The axial spring at the tip shares the load with the member (EA/L = 5e5).
    let ux = c.displacement(&"2".into()).unwrap().ux;
    assert!((ux - 5.0 / (5e5 + 50.0)).abs() < 1e-15, "{ux}");
    assert!((c.reaction(&"2".into()).unwrap().fx + 50.0 * ux).abs() < 1e-15);
    assert!(c.equilibrium_ok());
}

#[test]
fn rigid_bracket_on_a_column() {
    // Column 1-2 (fixed base, H = 3) with a rigid arm 2-3 of length e along +X; P down at 3.
    let (h, e, p) = (3.0, 0.8, 12.0);
    let r = run(&format!(
            r#""nodes": [{{"id": "1"}}, {{"id": "2", "z": {h}}}, {{"id": "3", "x": {e}, "z": {h}}}],
            "frames": [{{"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "m", "section": "s"}}],
            "links": [{{"id": "L1", "type": "rigid", "nodes": ["3", "2"]}}],
            "supports": [{{"node": "1", "fix": "fixed"}}],
            "load_cases": [{{"id": "LC", "node_loads": [{{"node": "3", "fz": -{p}}}]}}]"#
        ))
        .unwrap();
    let c = &r.cases[0];
    let (ea, ei33) = (200e6 * 0.01, 200e6 * 2e-4);
    // The column top carries P and the moment e P about +Y (bending about local 3 = +Y).
    let d2 = c.displacement(&"2".into()).unwrap();
    let ry = e * p * h / ei33;
    assert!((d2.ry - ry).abs() < 1e-15, "{} vs {ry}", d2.ry);
    assert!((d2.ux - e * p * h * h / (2.0 * ei33)).abs() < 1e-15);
    assert!((d2.uz + p * h / ea).abs() < 1e-15);
    // Node 3 moves with the arm: uz3 = uz2 - ry * e.
    let d3 = c.displacement(&"3".into()).unwrap();
    assert!((d3.uz - (d2.uz - ry * e)).abs() < 1e-15);
    assert!((d3.ry - d2.ry).abs() < 1e-18 && (d3.ux - d2.ux).abs() < 1e-18);
    // The link (reversed to the end order: end i = 2) is a cantilever arm: V2 = -P and
    // M3 = -e P at the column, M3 = 0 at the tip.
    let l = c.link(&"L1".into()).unwrap();
    assert_eq!(l.nodes, ["2".into(), "3".into()]);
    let fi = l.forces_at(0.0);
    let fj = l.forces_at(e);
    assert!(
        (fi[1] + p).abs() < 1e-12 && (fi[5] + e * p).abs() < 1e-12,
        "{fi:?}"
    );
    assert!(fj[5].abs() < 1e-12 && fj[0].abs() < 1e-12, "{fj:?}");
    assert!((l.stations.last().unwrap().uz - d3.uz).abs() < 1e-18);
    let col = c.frame(&"C1".into()).unwrap().forces_at(h);
    assert!((col[0] + p).abs() < 1e-9, "{col:?}");
    assert!(c.equilibrium_ok(), "{:?}", c.equilibrium);
    let base = c.reaction(&"1".into()).unwrap();
    assert!(
        (base.fz - p).abs() < 1e-9 && (base.my + e * p).abs() < 1e-9,
        "{base:?}"
    );
}

#[test]
fn rigid_body_on_springs_carries_slave_springs_and_loads() {
    // Joint 1 on springs in all six DOFs, joint 2 rigidly linked 2 m along X with its own UZ
    // spring, 10 down at joint 2. Only UZ and RY of the master move:
    //   (k1z + k2) uz - 2 k2 ry = -10,   -2 k2 uz + (k1r + 4 k2) ry = 20.
    let (k1z, k1r, k2) = (1000.0, 500.0, 2000.0);
    let r = analyze(
            &Model::from_json(&format!(
                r#"{{"materials": [], "sections": [], "frames": [],
                "nodes": [{{"id": "1"}}, {{"id": "2", "x": 2}}],
                "links": [{{"id": "L1", "type": "rigid", "nodes": ["1", "2"]}}],
                "springs": [{{"node": "1", "ux": 1000, "uy": 1000, "uz": {k1z}, "rx": 500, "ry": {k1r}, "rz": 500}},
                            {{"node": "2", "uz": {k2}}}],
                "load_cases": [{{"id": "LC", "node_loads": [{{"node": "2", "fz": -10}}]}}]}}"#
            ))
            .unwrap(),
        )
        .unwrap();
    let (a, b, d) = (k1z + k2, -2.0 * k2, k1r + 4.0 * k2);
    let det = a * d - b * b;
    let uz = (-10.0 * d - b * 20.0) / det;
    let ry = (a * 20.0 - b * -10.0) / det;
    let c = &r.cases[0];
    let d1 = c.displacement(&"1".into()).unwrap();
    assert!(
        (d1.uz - uz).abs() < 1e-15 && (d1.ry - ry).abs() < 1e-15,
        "{d1:?}"
    );
    let d2 = c.displacement(&"2".into()).unwrap();
    assert!((d2.uz - (uz - 2.0 * ry)).abs() < 1e-15);
    assert!((c.reaction(&"2".into()).unwrap().fz + k2 * d2.uz).abs() < 1e-12);
    assert!(c.equilibrium_ok(), "{:?}", c.equilibrium);
}

#[test]
fn member_inside_a_rigid_body_carries_only_its_own_load() {
    // Fixed column 1-2 and beam 2-3 whose ends are also rigidly linked (through joint 4): the
    // beam cannot bend, so it only carries its own load as fixed-end forces.
    let r = run(r#""nodes": [{"id": "1"}, {"id": "2", "z": 3}, {"id": "3", "x": 2, "z": 3}, {"id": "4", "x": 1, "z": 3}],
            "frames": [{"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "m", "section": "s"},
                         {"id": "B1", "type": "frame", "nodes": ["2", "3"], "material": "m", "section": "s"}],
            "links": [{"id": "L1", "type": "rigid", "nodes": ["2", "4"]}, {"id": "L2", "type": "rigid", "nodes": ["4", "3"]}],
            "supports": [{"node": "1", "fix": "fixed"}],
            "load_cases": [{"id": "LC", "frame_loads": [{"type": "uniform", "frame": "B1", "dir": "Z", "w": -6}]}]"#)
        .unwrap();
    let c = &r.cases[0];
    let b1 = c.frame(&"B1".into()).unwrap();
    // Fixed-end moment w L^2 / 12 = 2 at both ends (hogging).
    assert!(
        (b1.forces_at(0.0)[5] + 2.0).abs() < 1e-9,
        "{:?}",
        b1.forces_at(0.0)
    );
    assert!(c.equilibrium_ok(), "{:?}", c.equilibrium);
    let base = c.reaction(&"1".into()).unwrap();
    assert!(
        (base.fz - 12.0).abs() < 1e-9 && (base.my + 12.0).abs() < 1e-9,
        "{base:?}"
    );
}

#[test]
fn bad_springs_and_links_are_rejected() {
    let col = r#""nodes": [{"id": "1"}, {"id": "2", "z": 3}, {"id": "3", "x": 1, "z": 3}, {"id": "4", "x": 1}],
            "frames": [{"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "m", "section": "s"}]"#;
    let cases = [
        (r#""springs": [{"node": "9", "ux": 1}]"#, "unknown node"),
        (r#""springs": [{"node": "1", "ux": -1}]"#, ">= 0"),
        (
            r#""springs": [{"node": "1", "ux": 1}, {"node": "1", "uy": 1}]"#,
            "more than one spring",
        ),
        (
            r#""links": [{"id": "C1", "type": "rigid", "nodes": ["2", "3"]}]"#,
            "frame already",
        ),
        (
            r#""links": [{"id": "L1", "type": "rigid", "nodes": ["2", "8"]}]"#,
            "unknown node",
        ),
        (
            r#""links": [{"id": "L1", "type": "rigid", "nodes": ["2", "2"]}]"#,
            "same point",
        ),
        (
            r#""links": [{"id": "L1", "type": "rigid", "nodes": ["2", "3"]}, {"id": "L2", "type": "rigid", "nodes": ["3", "4"]},
                    {"id": "L3", "type": "rigid", "nodes": ["4", "2"]}]"#,
            "closes a loop",
        ),
        (
            r#""links": [{"id": "L1", "type": "rigid", "nodes": ["1", "4"]}],
                "supports": [{"node": "1", "fix": "fixed"}, {"node": "4", "fix": ["uz"]}]"#,
            "restraints at one joint only",
        ),
        (
            r#""links": [{"id": "L1", "type": "linear", "nodes": ["2", "3"]}]"#,
            "needs a property",
        ),
        (
            r#""links": [{"id": "L1", "type": "linear", "nodes": ["2", "3"], "property": "P"}]"#,
            "unknown link property",
        ),
        (
            r#""link_properties": [{"id": "P", "fixed": ["U4"]}]"#,
            "unknown direction U4",
        ),
        (
            r#""link_properties": [{"id": "P", "fixed": ["U2"], "stiffness": {"U2": 5}}]"#,
            "fixed and has a stiffness",
        ),
        (
            r#""link_properties": [{"id": "P", "stiffness": {"U1": -5}}]"#,
            "zero or more",
        ),
        (
            r#""link_properties": [{"id": "P"}],
                "links": [{"id": "L1", "type": "rigid", "nodes": ["2", "3"], "property": "P"}]"#,
            "rigid link has no property",
        ),
    ];
    for (extra, expect) in cases {
        let msg = invalid(&format!("{col}, {extra}"));
        assert!(msg.contains(expect), "expected '{expect}' in: {msg}");
    }
}

#[test]
fn edge_constraint_ties_a_joint_to_a_shell_edge() {
    // A 2 x 2 slab fixed along y = 0 and a beam ending at (1, 2), the middle of the far edge: only the
    // edge constraint carries the beam.
    let body = r#""area_sections": [{"id": "S", "type": "shell-thin", "material": "m", "thickness": 0.2}],
            "nodes": [{"id": "1"}, {"id": "2", "x": 2}, {"id": "3", "x": 2, "y": 2}, {"id": "4", "y": 2},
                      {"id": "5", "x": 1, "y": 2}, {"id": "6", "x": 1, "y": 4}],
            "areas": [{"id": "F1", "nodes": ["1", "2", "3", "4"], "section": "S"}],
            "frames": [{"id": "B1", "type": "frame", "nodes": ["5", "6"], "material": "m", "section": "s"}],
            "supports": [{"node": "1", "fix": "fixed"}, {"node": "2", "fix": "fixed"}],
            "load_cases": [{"id": "P", "node_loads": [{"node": "6", "fz": -10}]}]"#;
    let stop = format!(r#""on_instability": "stop", {body}"#);
    assert!(matches!(run(&stop), Err(Error::Unstable { .. })));
    let tied = body.replace(
        r#""load_cases""#,
        r#""edge_constraints": [{"area": "F1", "edge": ["3", "4"], "node": "5"}], "load_cases""#,
    );
    let r = run(&tied).unwrap();
    let c = &r.cases[0];
    assert!(r
        .notes
        .iter()
        .any(|n| n.contains("Edge constraints tie 1 joints")));
    assert!(c.equilibrium.as_ref().unwrap().relative_error < 1e-9);
    // The joint follows the edge as a beam would (cubic interpolation; the edge 3-4 runs along -X,
    // so the slope along it is ry), up to the constraint's own flexibility.
    let d = |n: &str| *c.displacement(&n.into()).unwrap();
    let mid = (d("3").uz + d("4").uz) / 2.0 + 0.25 * (d("3").ry - d("4").ry);
    assert!(
        (d("5").uz - mid).abs() < 0.01 * mid.abs(),
        "{} vs {mid}",
        d("5").uz
    );
    for (ec, expect) in [
        (
            r#"{"area": "F9", "edge": ["3", "4"], "node": "5"}"#,
            "unknown area",
        ),
        (
            r#"{"area": "F1", "edge": ["1", "3"], "node": "5"}"#,
            "not the ends of one of its edges",
        ),
        (
            r#"{"area": "F1", "edge": ["3", "4"], "node": "9"}"#,
            "unknown node",
        ),
        (
            r#"{"area": "F1", "edge": ["3", "4"], "node": "6"}"#,
            "does not lie inside",
        ),
    ] {
        let bad = body.replace(
            r#""load_cases""#,
            &format!(r#""edge_constraints": [{ec}], "load_cases""#),
        );
        let msg = invalid(&bad);
        assert!(msg.contains(expect), "expected '{expect}' in: {msg}");
    }
}

#[test]
fn a_joint_just_off_its_edge_is_in_equilibrium() {
    // The slab and beam above with the beam's end 0.05 mm off the edge 3-4, in the slab's plane and out
    // of it: the tie carries the beam's forces to the edge without leaving force times offset over.
    for at in [r#""x": 1, "y": 1.99995"#, r#""x": 1, "y": 2, "z": 0.00005"#] {
        let model = format!(
            r#""area_sections": [{{"id": "S", "type": "shell-thin", "material": "m", "thickness": 0.2}}],
            "nodes": [{{"id": "1"}}, {{"id": "2", "x": 2}}, {{"id": "3", "x": 2, "y": 2}}, {{"id": "4", "y": 2}},
                      {{"id": "5", {at}}}, {{"id": "6", "x": 1, "y": 4}}],
            "areas": [{{"id": "F1", "nodes": ["1", "2", "3", "4"], "section": "S"}}],
            "frames": [{{"id": "B1", "type": "frame", "nodes": ["5", "6"], "material": "m", "section": "s"}}],
            "supports": [{{"node": "1", "fix": "fixed"}}, {{"node": "2", "fix": "fixed"}}],
            "edge_constraints": [{{"area": "F1", "edge": ["3", "4"], "node": "5"}}],
            "load_cases": [{{"id": "P", "node_loads": [{{"node": "6", "fx": 3, "fy": 2, "fz": -10}}]}}]"#
        );
        let r = run(&model).unwrap();
        let eq = r.cases[0].equilibrium.as_ref().unwrap();
        assert!(r.cases[0].equilibrium_ok(), "{at}: {eq:?}");
        assert!(eq.relative_error < 1e-10, "{at}: {eq:?}");
    }
}

#[test]
fn empty_model_solves() {
    let r = analyze(
            &Model::from_json(r#"{"materials": [], "sections": [], "nodes": [], "frames": [], "load_cases": [{"id": "LC"}]}"#)
                .unwrap(),
        )
        .unwrap();
    assert!(r.cases[0].displacements.is_empty());
}

#[test]
fn a_shell_warped_by_a_hair_moving_far_on_soft_springs_is_in_equilibrium() {
    // A stiff 2 x 2 m slab, its corners 5e-7 of its size off one plane, 100 m from the origin, held
    // only by soft springs: it moves and turns a long way as a whole. Before, without arms below 1e-6
    // of its size, its rigid turning cost forces that do not balance (error 9e-8).
    let w = 5e-7 * 8f64.sqrt();
    let body = format!(
        r#""area_sections": [{{"id": "S", "type": "shell-thin", "material": "m", "thickness": 0.3}}],
            "nodes": [{{"id": "1", "x": 100, "y": 50, "z": {a}}}, {{"id": "2", "x": 102, "y": 50, "z": {b}}},
                      {{"id": "3", "x": 102, "y": 52, "z": {a}}}, {{"id": "4", "x": 100, "y": 52, "z": {b}}}],
            "areas": [{{"id": "F1", "nodes": ["1", "2", "3", "4"], "section": "S"}}],
            "springs": [{{"node": "1", "ux": 1000, "uy": 1000, "uz": 1000}}, {{"node": "2", "ux": 1000, "uy": 1000, "uz": 1000}},
                        {{"node": "3", "ux": 1000, "uy": 1000, "uz": 1000}}, {{"node": "4", "ux": 1000, "uy": 1000, "uz": 1000}}],
            "load_cases": [{{"id": "P", "node_loads": [{{"node": "3", "fx": 10, "fy": -4, "fz": -10}}]}}]"#,
        a = 3.0 + w,
        b = 3.0 - w
    );
    let r = run(&body).unwrap();
    let c = &r.cases[0];
    let eq = c.equilibrium.as_ref().unwrap();
    assert!(eq.relative_error < 1e-10, "error {:e}", eq.relative_error);
    assert!(c.equilibrium_ok());
}
