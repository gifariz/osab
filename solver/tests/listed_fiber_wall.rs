//! Listed fiber-wall layout (`"type": "fiber-wall", "layout": "listed"`, F1b):
//! byte-identical match to even strips, order-independent `fiber_edges`,
//! refusals by name, and the note about a thickness that does not match.

use osab_solver::{
    analyze,
    results::{CaseResults, Step},
    Error, Id, Model, Results,
};
use serde_json::{json, Value};

fn wall_materials() -> Value {
    json!([
        {
            "id": "24 MPa",
            "E": 25811000.0,
            "nu": 0.167,
            "weight": 0.0,
            "nonlinear": {
                "hysteresis": "concrete",
                "points": [
                    [-0.005, -2640.0],
                    [-0.004, -2640.0],
                    [-0.002, -26400.0],
                    [-0.0019, -26400.0],
                    [-0.00079, -20400.0],
                    [0.0, 0.0],
                    [0.001, 100.0],
                    [0.002, 100.0]
                ]
            }
        },
        {
            "id": "SD500",
            "E": 200000000.0,
            "nu": 0.3,
            "weight": 0.0,
            "nonlinear": {
                "hysteresis": "kinematic",
                "points": [
                    [-0.10, -55000.0],
                    [-0.0034, -55000.0],
                    [-0.0032, -550000.0],
                    [-0.002625, -525000.0],
                    [0.0, 0.0],
                    [0.002625, 525000.0],
                    [0.05, 650000.0],
                    [0.09, 650000.0],
                    [0.10, 65000.0]
                ]
            }
        }
    ])
}

fn wall_base_model(push_target: f64, grav_p: f64) -> Value {
    json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": wall_materials(),
        "sections": [],
        "area_sections": [
            {"id": "W250", "type": "shell-thin", "material": "24 MPa", "thickness": 0.25}
        ],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 3.0, "y": 0.0, "z": 0.0},
            {"id": "3", "x": 3.0, "y": 0.0, "z": 3.0},
            {"id": "4", "x": 0.0, "y": 0.0, "z": 3.0}
        ],
        "areas": [
            {"id": "W1", "section": "W250", "nodes": ["1", "2", "3", "4"]}
        ],
        "supports": [
            {"node": "1", "fix": "fixed"},
            {"node": "2", "fix": "fixed"}
        ],
        "load_patterns": [
            {
                "id": "GRAV",
                "type": "dead",
                "self_weight": 0.0,
                "node_loads": [
                    {"node": "3", "fz": -grav_p},
                    {"node": "4", "fz": -grav_p}
                ]
            },
            {
                "id": "LAT",
                "type": "other",
                "self_weight": 0.0,
                "node_loads": [
                    {"node": "3", "fx": 0.5},
                    {"node": "4", "fx": 0.5}
                ]
            }
        ],
        "load_cases": [
            {
                "id": "GRAV",
                "loads": [{"pattern": "GRAV", "scale": 1.0}],
                "nonlinear": {}
            },
            {
                "id": "PUSH",
                "loads": [{"pattern": "LAT", "scale": 1.0}],
                "nonlinear": {
                    "continue_from": "GRAV",
                    "control": {"type": "displacement", "joint": "4", "dof": "UX", "target": push_target},
                    "save": {"min_steps": 20}
                }
            }
        ],
        "monitors": [
            {"id": "c_comp", "wall": "W1", "measure": "fiber.concrete_compression"},
            {"id": "s_tens", "wall": "W1", "measure": "fiber.steel_tension"}
        ]
    })
}

fn even_fibers_6x6() -> Vec<Value> {
    let xs = [-1.25, -0.75, -0.25, 0.25, 0.75, 1.25];
    let mut out = Vec::new();
    for &x in &xs {
        out.push(json!({"x": x, "area": 0.125, "material": "24 MPa"}));
    }
    for &x in &xs {
        out.push(json!({"x": x, "area": 0.0003565, "material": "SD500"}));
    }
    out
}

fn run_case(v: &Value) -> Results {
    let m = Model::from_json(&v.to_string()).expect("parse & check model");
    let r = analyze(&m).expect("analyze model");
    for c in &r.cases {
        assert!(
            c.stopped.is_none(),
            "case {} stopped: {:?} notes={:?}",
            c.id,
            c.stopped,
            r.notes
        );
    }
    r
}

fn end_case<'a>(res: &'a Results, id: &str) -> &'a CaseResults {
    res.cases
        .iter()
        .rev()
        .find(|c| c.id.0 == id && (c.step.is_none() || matches!(c.step, Some(Step::Number(_)))))
        .expect("end case")
}

fn base_fx(res: &Results, id: &str) -> f64 {
    end_case(res, id).base_reaction.expect("base_reaction")[0]
}

fn refused(v: &Value) -> String {
    match Model::from_json(&v.to_string()) {
        Err(Error::Invalid(msg)) => msg,
        Err(other) => other.to_string(),
        Ok(_) => panic!("expected model to be refused"),
    }
}

#[test]
fn listed_even_wall_matches_even_strips_byte_for_byte_and_shuffled_order() {
    let mut m_even = wall_base_model(0.030, 750.0);
    m_even["area_sections"][0]["wall_reinforcement"] = json!({
        "vertical": 0.002852,
        "concrete": "24 MPa",
        "steel": "SD500",
        "fibers": {"concrete": 6, "steel": 6},
        "bars_out_of_concrete": false
    });

    let mut m_listed = wall_base_model(0.030, 750.0);
    m_listed["hinge_properties"] = json!([{
        "id": "W1-fibers",
        "type": "fiber-wall",
        "layout": "listed",
        "width": 3.0,
        "fibers": even_fibers_6x6()
    }]);
    m_listed["areas"][0]["hinges"] = json!([{"property": "W1-fibers"}]);

    // Shuffled fiber order (interleaved and reversed): fiber_edges must still pick outermost by x.
    let mut shuffled = even_fibers_6x6();
    shuffled.reverse();
    shuffled.swap(0, 5);
    shuffled.swap(1, 8);
    let mut m_shuffled = m_listed.clone();
    m_shuffled["hinge_properties"][0]["fibers"] = Value::Array(shuffled);

    let r_even = run_case(&m_even);
    let r_listed = run_case(&m_listed);
    let r_shuffled = run_case(&m_shuffled);

    // Byte-identical displacements and base reaction between even and listed (same order).
    let c_even = end_case(&r_even, "PUSH");
    let c_listed = end_case(&r_listed, "PUSH");
    assert_eq!(c_even.displacements.len(), c_listed.displacements.len());
    for (de, dl) in c_even.displacements.iter().zip(&c_listed.displacements) {
        assert_eq!(de.node, dl.node);
        for (a, b) in [
            (de.values.ux, dl.values.ux),
            (de.values.uy, dl.values.uy),
            (de.values.uz, dl.values.uz),
            (de.values.rx, dl.values.rx),
            (de.values.ry, dl.values.ry),
            (de.values.rz, dl.values.rz),
        ] {
            assert_eq!(
                a.to_bits(),
                b.to_bits(),
                "node {} even={a} listed={b}",
                de.node
            );
        }
    }
    assert_eq!(
        base_fx(&r_even, "PUSH").to_bits(),
        base_fx(&r_listed, "PUSH").to_bits()
    );

    // Shuffled order must match to floating-point round-off.
    let fx_even = base_fx(&r_even, "PUSH");
    let fx_shuf = base_fx(&r_shuffled, "PUSH");
    assert!(
        (fx_even - fx_shuf).abs() <= 1e-8 * fx_even.abs(),
        "shuffled FX mismatch: even={fx_even} shuf={fx_shuf}"
    );

    // Pushover controlled by fiber.steel_tension monitor on shuffled vs even:
    // directly exercises Structure::fiber_edges (would fail if fiber_edges used list order).
    let mut m_even_mon = m_even.clone();
    m_even_mon["load_cases"][1]["nonlinear"]["control"] =
        json!({"type": "displacement", "monitor": "s_tens", "target": 0.005});
    let mut m_shuf_mon = m_shuffled.clone();
    m_shuf_mon["load_cases"][1]["nonlinear"]["control"] =
        json!({"type": "displacement", "monitor": "s_tens", "target": 0.005});

    let r_even_mon = run_case(&m_even_mon);
    let r_shuf_mon = run_case(&m_shuf_mon);
    let ux_even = end_case(&r_even_mon, "PUSH").displacements[3].values.ux;
    let ux_shuf = end_case(&r_shuf_mon, "PUSH").displacements[3].values.ux;
    assert!(
        (ux_even - ux_shuf).abs() <= 1e-9,
        "fiber_edges monitor control mismatch on shuffled fibers: even={ux_even} shuf={ux_shuf}"
    );
}

#[test]
fn listed_fiber_wall_refusals_and_thickness_note() {
    // 1. Panel width mismatch
    let mut m = wall_base_model(0.010, 750.0);
    m["hinge_properties"] = json!([{
        "id": "W1-bad-w",
        "type": "fiber-wall",
        "layout": "listed",
        "width": 2.5,
        "fibers": [
            {"x": -1.0, "area": 0.3, "material": "24 MPa"},
            {"x": 1.0, "area": 0.3, "material": "24 MPa"},
            {"x": -1.0, "area": 0.001, "material": "SD500"},
            {"x": 1.0, "area": 0.001, "material": "SD500"}
        ]
    }]);
    m["areas"][0]["hinges"] = json!([{"property": "W1-bad-w"}]);
    let err = refused(&m);
    assert!(err.contains("does not match panel width"), "{err}");

    // 2. Fiber outside [-width/2, +width/2]
    let mut m = wall_base_model(0.010, 750.0);
    m["hinge_properties"] = json!([{
        "id": "W1-out",
        "type": "fiber-wall",
        "layout": "listed",
        "width": 3.0,
        "fibers": [
            {"x": -1.25, "area": 0.3, "material": "24 MPa"},
            {"x": 1.60, "area": 0.3, "material": "24 MPa"}
        ]
    }]);
    m["areas"][0]["hinges"] = json!([{"property": "W1-out"}]);
    let err = refused(&m);
    assert!(err.contains("outside wall width"), "{err}");

    // 3. Two distinct concrete materials refused by name
    let mut m = wall_base_model(0.010, 750.0);
    let mut c2 = m["materials"][0].clone();
    c2["id"] = json!("30 MPa");
    m["materials"].as_array_mut().unwrap().push(c2);
    m["hinge_properties"] = json!([{
        "id": "W1-2c",
        "type": "fiber-wall",
        "layout": "listed",
        "width": 3.0,
        "fibers": [
            {"x": -1.25, "area": 0.3, "material": "24 MPa"},
            {"x": 1.25, "area": 0.3, "material": "30 MPa"}
        ]
    }]);
    m["areas"][0]["hinges"] = json!([{"property": "W1-2c"}]);
    let err = refused(&m);
    assert!(
        err.contains("listed wall with two concrete materials: not built yet"),
        "{err}"
    );

    // 4. Two distinct steel materials refused by name
    let mut m = wall_base_model(0.010, 750.0);
    let mut s2 = m["materials"][1].clone();
    s2["id"] = json!("SD400");
    m["materials"].as_array_mut().unwrap().push(s2);
    m["hinge_properties"] = json!([{
        "id": "W1-2s",
        "type": "fiber-wall",
        "layout": "listed",
        "width": 3.0,
        "fibers": [
            {"x": -1.25, "area": 0.375, "material": "24 MPa"},
            {"x": 1.25, "area": 0.375, "material": "24 MPa"},
            {"x": -1.25, "area": 0.001, "material": "SD500"},
            {"x": 1.25, "area": 0.001, "material": "SD400"}
        ]
    }]);
    m["areas"][0]["hinges"] = json!([{"property": "W1-2s"}]);
    let err = refused(&m);
    assert!(
        err.contains("listed wall with two steel materials: not built yet"),
        "{err}"
    );

    // 5. All fibers at the same x refused by name
    let mut m = wall_base_model(0.010, 750.0);
    m["hinge_properties"] = json!([{
        "id": "W1-1x",
        "type": "fiber-wall",
        "layout": "listed",
        "width": 3.0,
        "fibers": [
            {"x": 0.0, "area": 0.75, "material": "24 MPa"},
            {"x": 0.0, "area": 0.002, "material": "SD500"}
        ]
    }]);
    m["areas"][0]["hinges"] = json!([{"property": "W1-1x"}]);
    let err = refused(&m);
    assert!(err.contains("at least two distinct x positions"), "{err}");

    // 6. The thickness mismatch note for listed wall: concrete area / width vs shell thickness
    let mut m = wall_base_model(0.010, 750.0);
    m["hinge_properties"] = json!([{
        "id": "W1-thin",
        "type": "fiber-wall",
        "layout": "listed",
        "width": 3.0,
        "fibers": [
            {"x": -1.25, "area": 0.1875, "material": "24 MPa"},
            {"x": 1.25, "area": 0.1875, "material": "24 MPa"},
            {"x": -1.25, "area": 0.001, "material": "SD500"},
            {"x": 1.25, "area": 0.001, "material": "SD500"}
        ]
    }]);
    m["areas"][0]["hinges"] = json!([{"property": "W1-thin"}]);
    let parsed = Model::from_json(&m.to_string()).expect("parse & check");
    let notes = parsed.wall_thickness_mismatch_notes();
    assert_eq!(notes.len(), 1, "expected 1 thickness note, got {notes:?}");
    assert!(
        notes[0].contains("W1 (fiber 0.125 vs shell 0.25)"),
        "unexpected note: {}",
        notes[0]
    );

    // Matching thickness (0.375 + 0.375 = 0.75 / 3.0 = 0.25) -> 0 notes.
    m["hinge_properties"][0]["fibers"][0]["area"] = json!(0.375);
    m["hinge_properties"][0]["fibers"][1]["area"] = json!(0.375);
    let parsed_ok = Model::from_json(&m.to_string()).expect("parse & check");
    assert!(parsed_ok.wall_thickness_mismatch_notes().is_empty());

    // applied_wall_hinge works for listed layout too.
    let applied = parsed_ok
        .applied_wall_hinge(&Id("W1".into()), &Id("W1-thin".into()))
        .expect("applied_wall_hinge");
    assert_eq!(applied.fibers.len(), 4);
    assert!((applied.width - 3.0).abs() < 1e-12);
    assert!((applied.thickness - 0.25).abs() < 1e-12);
}
