//! A record cut into cases that continue each other gives the results of the record in one piece, link forces,
//! diaphragms and reactions included: where a history ends on a ground motion that is not zero, that motion is held
//! while the next history runs, and its mass forces belong to every result.

use osab_solver::{analyze, Model, Results};
use serde_json::{json, Value};

/// Two columns under a rigid diaphragm; a third with a mass on a rigid arm and a mass on a link fixed along X; and a
/// mass on a body held by a support. The record KTWO, and the same record with its first values at 0.4 s and 0.75 s added once more (instants that are exact
/// multiples of the step, so that a jump lies at a step's end in both).
fn model(histories: Vec<Value>) -> Model {
    let i = 0.2_f64.powi(4) / 12.0;
    let node = |id: &str, x: f64, z: f64| json!({"id": id, "x": x, "z": z});
    let roof = |id: &str, x: f64| json!({"id": id, "x": x, "z": 4.0, "diaphragm": "D"});
    Model::from_json(
        &json!({
            "version": 5,
            "materials": [{"id": "C", "E": 25e6, "nu": 0.2, "weight": 0.0}],
            "sections": [{"id": "S", "A": 0.04, "I22": i, "I33": i, "As2": 0.03, "As3": 0.03, "J": 0.0001}],
            "nodes": [node("b1", 0.0, 0.0), node("b2", 5.0, 0.0), node("held", 0.0, 0.5),
                      roof("r1", 0.0), roof("r2", 5.0), node("b3", 10.0, 0.0), node("r3", 10.0, 4.0), node("arm", 10.0, 5.0), node("slide", 11.0, 4.0)],
            "diaphragms": [{"id": "D"}],
            "frames": [
                {"id": "c1", "type": "frame", "nodes": ["b1", "r1"], "material": "C", "section": "S"},
                {"id": "c2", "type": "frame", "nodes": ["b2", "r2"], "material": "C", "section": "S"},
                {"id": "c3", "type": "frame", "nodes": ["b3", "r3"], "material": "C", "section": "S"}],
            "links": [
                {"id": "ARM", "type": "rigid", "nodes": ["r3", "arm"]},
                {"id": "HELD", "type": "rigid", "nodes": ["b1", "held"]},
                {"id": "SLIDE", "type": "linear", "nodes": ["r3", "slide"], "property": "P"}],
            "link_properties": [{"id": "P", "fixed": ["U1", "R1", "R2", "R3"], "stiffness": {"U2": 900.0, "U3": 900.0}}],
            "supports": [{"node": "b1", "fix": "fixed"}, {"node": "b2", "fix": "fixed"}, {"node": "b3", "fix": "fixed"}],
            "masses": [{"node": "r1", "ux": 8.0, "uy": 8.0}, {"node": "r2", "ux": 9.0, "uy": 9.0},
                       {"node": "arm", "ux": 4.0, "uy": 4.0}, {"node": "slide", "ux": 3.0, "uy": 3.0},
                       {"node": "held", "ux": 2.0, "uy": 2.0}],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
            "load_patterns": [{"id": "HX", "type": "other", "node_loads": [{"node": "arm", "fx": 10.0}]}],
            "load_cases": [],
            "time_functions": [
                {"id": "KTWO", "points": [[0.0, -0.4], [0.2, 0.8], [0.5, 0.1], [1.0, 0.3]]},
                {"id": "AGAIN", "points": [[0.0, -0.4], [0.2, 0.8], [0.4, 1.0 / 3.0], [0.4, 2.0 / 3.0],
                                           [0.5, 0.1 + 1.0 / 3.0], [0.75, 0.2 + 1.0 / 3.0], [0.75, 0.4 + 1.0 / 3.0],
                                           [1.0, 0.5 + 1.0 / 3.0]]}],
            "history_cases": histories
        })
        .to_string(),
    )
    .unwrap()
}

/// A piece of a record: `count` steps of 0.01 s from `start`, with the ground in X and Y and the joint load.
fn piece(id: &str, function: &str, start: usize, count: usize, from: Option<&str>) -> Value {
    let arrival = -(start as f64) / 100.0;
    let load = |mut l: Value| {
        l["function"] = json!(function);
        l["arrival"] = json!(arrival);
        l
    };
    let mut c = json!({
        "id": id, "type": "direct", "nonlinear": true, "tolerance": 1e-11,
        "loads": [load(json!({"dir": "X"})), load(json!({"dir": "Y", "scale": 0.7})), load(json!({"pattern": "HX"}))],
        "steps": {"count": count, "dt": 0.01},
        "damping": {"rayleigh": {"mass": 0.3, "stiffness": 0.002}},
        "output": {"snapshots": {"times": [0.0, 0.05, 0.1, 0.15, 0.25, 0.35]}}
    });
    if let Some(from) = from {
        c["continue_from"] = json!(from);
    }
    c
}

fn snapshot(r: &Results, case: &str, step: usize) -> Value {
    r.cases
        .iter()
        .map(|c| serde_json::to_value(c).unwrap())
        .find(|c| c["id"] == case && c["step"] == step)
        .unwrap_or_else(|| panic!("no snapshot of {case} at step {step}"))
}

fn largest(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap().abs(),
        Value::Array(a) => a.iter().map(largest).fold(0.0, f64::max),
        Value::Object(o) => o.values().map(largest).fold(0.0, f64::max),
        _ => 0.0,
    }
}

/// Every number of `a` within `allowed` of the one at its place in `b`.
fn same(a: &Value, b: &Value, allowed: f64, place: &str) {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
            assert!((x - y).abs() <= allowed, "{place}: {x} against {y}");
        }
        (Value::Array(x), Value::Array(y)) => {
            assert_eq!(x.len(), y.len(), "{place}");
            for (k, (p, q)) in x.iter().zip(y).enumerate() {
                same(p, q, allowed, &format!("{place}[{k}]"));
            }
        }
        (Value::Object(x), Value::Object(y)) => {
            assert!(x.keys().eq(y.keys()), "{place}");
            for (k, p) in x {
                same(p, &y[k], allowed, &format!("{place}.{k}"));
            }
        }
        _ => assert_eq!(a, b, "{place}"),
    }
}

#[test]
fn a_cut_record_gives_every_result_of_the_whole_one() {
    for (first_value, whole) in [
        (None, "KTWO"),
        (Some("balanced"), "KTWO"),
        (Some("applied"), "AGAIN"),
    ] {
        let mut one = piece("ONE", whole, 0, 100, None);
        one["output"]["snapshots"]["times"] = json!([0.5, 0.65, 0.75, 0.8, 0.9, 1.0]);
        let mut b = piece("B", "KTWO", 40, 35, Some("A"));
        let mut c = piece("C", "KTWO", 75, 25, Some("B"));
        if let Some(v) = first_value {
            b["first_value"] = json!(v);
            c["first_value"] = json!(v);
        }
        let r = analyze(&model(vec![one, piece("A", "KTWO", 0, 40, None), b, c])).unwrap();
        for (case, step, at) in [
            ("B", 10, 50),
            ("B", 25, 65),
            ("B", 35, 75),
            ("C", 5, 80),
            ("C", 15, 90),
            ("C", 25, 100),
        ] {
            let (cut, whole) = (snapshot(&r, case, step), snapshot(&r, "ONE", at));
            for (field, value) in whole.as_object().unwrap() {
                if ["id", "step", "saved", "equilibrium"].contains(&field.as_str()) {
                    continue;
                }
                let place = format!("{first_value:?}, {case} at step {step}, {field}");
                same(&cut[field], value, 1e-8 * largest(value).max(1e-6), &place);
            }
            assert!(largest(&whole["links"]) > 1.0 && largest(&whole["reactions"]) > 1.0);
        }
        // The balance check knows the held motion too: no warning on any case.
        assert!(
            !r.notes.iter().any(|n| n.contains("do not balance")),
            "{first_value:?}: {:#?}",
            r.notes
        );
    }
}

/// Each case's motion acts with its own mass source: the motion held from a lighter case keeps the lighter mass. The
/// rigid arm's shear by hand, from the arm's recorded acceleration.
#[test]
fn a_held_motion_keeps_the_mass_of_its_own_case() {
    let mut a = piece("A", "KTWO", 0, 40, None);
    let mut b = piece("B", "KTWO", 40, 35, Some("A"));
    for c in [&mut a, &mut b] {
        c["loads"] = json!([{"dir": "X", "function": "KTWO", "arrival": c["loads"][0]["arrival"]}]);
        c.as_object_mut().unwrap().remove("damping");
    }
    let mut m = serde_json::to_value(model(vec![a, b])).unwrap();
    let light = m.as_object_mut().unwrap().remove("mass_source").unwrap();
    let mut heavy = light.clone();
    (heavy["id"], heavy["loads"]) = (json!("HEAVY"), json!([{"pattern": "W"}]));
    let mut light = light;
    light["id"] = json!("LIGHT");
    m["mass_sources"] = json!([light, heavy]);
    m["history_cases"][1]["mass_source"] = json!("HEAVY");
    // 2 t more at the arm (4 t there by its joint mass) in HEAVY.
    let weight =
        json!({"id": "W", "type": "other", "node_loads": [{"node": "arm", "fz": -2.0 * 9.80665}]});
    m["load_patterns"].as_array_mut().unwrap().push(weight);
    m["monitors"] = json!([{"id": "a", "joint": "arm", "dof": "UX", "measure": "acceleration"}]);
    let r = analyze(&Model::from_json(&m.to_string()).unwrap()).unwrap();
    let record = |t: f64| {
        if t <= 0.5 {
            0.8 - 0.7 * (t - 0.2) / 0.3
        } else {
            0.1 + 0.2 * (t - 0.5) / 0.5
        }
    };
    let history = r
        .cases
        .iter()
        .find_map(|c| c.history.as_ref().filter(|_| c.id.0 == "B"))
        .unwrap();
    for step in [5, 10, 25, 35] {
        let held = record(0.4);
        let change = record(0.4 + step as f64 / 100.0) - held;
        let hand = 6.0 * (history.history[step][0] + change) + 4.0 * held;
        let s = snapshot(&r, "B", step);
        let arm = s["links"]
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["element"] == "ARM")
            .unwrap();
        let v = |k: &str| arm["stations"][0][k].as_f64().unwrap();
        let shear = v("V2").hypot(v("V3"));
        assert!(
            (shear - hand.abs()).abs() <= 1e-6 * hand.abs().max(1.0),
            "step {step}: {shear} against {hand}"
        );
    }
    assert!(
        !r.notes.iter().any(|n| n.contains("do not balance")),
        "{:#?}",
        r.notes
    );
}
