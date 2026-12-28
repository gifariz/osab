//! Plastic links through the whole loop: a cycle
//! (0.032, 0.010, -0.037, 0.039) by continued displacement-controlled cases, each case's every saved step against
//! the closed forms (kinematic: F = 1000 d + q, q clipped to 10 kN; Takeda and pivot at the knots worked
//! out by hand); the memory handed to a continued case and to a case on the end tangent; the other directions; the
//! format's rules.

use osab_solver::results::{CaseResults, Step};
use osab_solver::{analyze, Model, Results};
use serde_json::{json, Value};

/// The backbone: 2000 kN/m to 20 kN, then 1000 kN/m, both ways.
fn link_points() -> Value {
    json!([[-0.04, -50], [-0.01, -20], [0, 0], [0.01, 20], [0.04, 50]])
}

/// Joint A fixed, joint B free along X only, the link from A to B (U1 along X); the law `law` on U1; the
/// cases: a push to 0.032, then continued to 0.010, -0.037 and 0.039, each under displacement control of B.
fn cycle_model(law: Value) -> Value {
    let stops = [0.032, 0.010, -0.037, 0.039];
    let names = ["PUSH", "UNLOAD", "REVERSE", "AGAIN"];
    let mut cases = Vec::new();
    let mut at = 0.0;
    for (i, (s, n)) in stops.iter().zip(names).enumerate() {
        let mut nl = json!({"control": {"type": "displacement", "joint": "B", "dof": "UX", "target": s - at},
                            "save": {"min_steps": 10}});
        if i > 0 {
            nl["continue_from"] = json!(names[i - 1]);
        }
        // The reference load points the way the case moves B.
        let pattern = if s > &at { "P" } else { "M" };
        cases.push(json!({"id": n, "loads": [{"pattern": pattern}], "nonlinear": nl}));
        at = *s;
    }
    json!({
        "version": 5,
        "materials": [], "sections": [], "frames": [],
        "nodes": [{"id": "A"}, {"id": "B", "x": 1}],
        "supports": [{"node": "A", "fix": "fixed"}, {"node": "B", "fix": ["uy", "uz", "rx", "ry", "rz"]}],
        "links": [{"id": "L", "type": "linear", "nodes": ["A", "B"], "property": "PL"}],
        "link_properties": [{"id": "PL", "stiffness": {"U1": 2000}, "nonlinear": {"U1": law}}],
        "load_patterns": [{"id": "P", "node_loads": [{"node": "B", "fx": 1}]},
                          {"id": "M", "node_loads": [{"node": "B", "fx": -1}]}],
        "load_cases": cases
    })
}

fn run(model: &Value) -> Results {
    analyze(&Model::from_json(&model.to_string()).unwrap()).unwrap()
}

/// The link's U1 deformation and axial force in a case result.
fn link(c: &CaseResults) -> (f64, f64) {
    let d = c
        .link_deformations
        .iter()
        .find(|r| r.element.0 == "L")
        .unwrap()
        .u[0];
    let p = c
        .links
        .iter()
        .find(|r| r.element.0 == "L")
        .unwrap()
        .stations[0]
        .P;
    (d, p)
}

/// Each saved step of case `id`, in order: (deformation, force).
fn steps(r: &Results, id: &str) -> Vec<(f64, f64)> {
    r.cases
        .iter()
        .filter(|c| c.id.0 == id && matches!(c.step, Some(Step::Number(_))))
        .map(link)
        .collect()
}

/// Every saved step of the cycle, in the cases' order.
fn cycle(r: &Results) -> Vec<(f64, f64)> {
    ["PUSH", "UNLOAD", "REVERSE", "AGAIN"]
        .iter()
        .flat_map(|id| {
            let s = steps(r, id);
            assert!(s.len() >= 10, "{id}: {} saved steps", s.len());
            s
        })
        .collect()
}

#[test]
fn a_kinematic_link_follows_its_closed_form_at_every_saved_step() {
    let r = run(&cycle_model(
        json!({"law": "plastic", "hysteresis": "kinematic", "points": link_points()}),
    ));
    let mut q: f64 = 0.0;
    let mut d0 = 0.0;
    for (d, p) in cycle(&r) {
        q = (q + 1000.0 * (d - d0)).clamp(-10.0, 10.0);
        d0 = d;
        assert!(
            (p - (1000.0 * d + q)).abs() < 1e-9,
            "at {d}: {p} against {}",
            1000.0 * d + q
        );
    }
    // The case ends, by hand: (0.032, 42), (0.010, 0), (-0.037, -47), (0.039, 49).
    let end = |id: &str| *steps(&r, id).last().unwrap();
    for (id, d, f) in [
        ("PUSH", 0.032, 42.0),
        ("UNLOAD", 0.010, 0.0),
        ("REVERSE", -0.037, -47.0),
        ("AGAIN", 0.039, 49.0),
    ] {
        let (de, fe) = end(id);
        assert!(
            (de - d).abs() < 1e-12 && (fe - f).abs() < 1e-9,
            "{id}: ({de}, {fe})"
        );
    }
}

#[test]
fn takeda_and_pivot_links_reach_their_knots() {
    let end = |r: &Results, id: &str| *steps(r, id).last().unwrap();
    let t = run(&cycle_model(
        json!({"law": "plastic", "hysteresis": "takeda", "points": link_points()}),
    ));
    // Unloading at 2000 kN/m from (0.032, 42) to zero at 0.011, then toward (-0.01, -20): at 0.010,
    // -20 x 0.001 / 0.021; then the backbone to (-0.037, -47); from zero at -0.0135 toward (0.032, 42), then
    // the backbone to (0.039, 49).
    assert!((end(&t, "UNLOAD").1 + 20.0 * 0.001 / 0.021).abs() < 1e-9);
    assert!((end(&t, "REVERSE").1 + 47.0).abs() < 1e-9);
    assert!((end(&t, "AGAIN").1 - 49.0).abs() < 1e-9);
    for (d, p) in steps(&t, "AGAIN") {
        let want = if d < -0.0135 {
            -47.0 + 2000.0 * (d + 0.037)
        } else if d < 0.032 {
            42.0 * (d + 0.0135) / (0.032 + 0.0135)
        } else {
            20.0 + 1000.0 * (d - 0.01)
        };
        assert!((p - want).abs() < 1e-9, "takeda at {d}: {p} against {want}");
    }
    let p = run(&cycle_model(
        json!({"law": "plastic", "hysteresis": "pivot",
        "pivot": {"alpha1": 4, "alpha2": 5, "beta1": 0.45, "beta2": 0.65}, "points": link_points()}),
    ));
    // Unloading toward (-0.04, -80) from (0.032, 42): at 0.010, 42 - 22 x 122 / 72 kN.
    assert!((end(&p, "UNLOAD").1 - (42.0 - 0.022 * 122.0 / 0.072)).abs() < 1e-9);
    assert!((end(&p, "REVERSE").1 + 47.0).abs() < 1e-9);
    assert!((end(&p, "AGAIN").1 - 49.0).abs() < 1e-9);
    for (d, f) in steps(&p, "REVERSE") {
        let za = 0.032 - 42.0 * 0.072 / 122.0;
        let want = if d > za {
            42.0 + (d - 0.032) * 122.0 / 0.072
        } else if d > -0.0065 {
            -13.0 * (d - za) / (-0.0065 - za)
        } else if d > -0.01 {
            -13.0 - 7.0 * (d + 0.0065) / -0.0035
        } else {
            -20.0 + 1000.0 * (d + 0.01)
        };
        assert!((f - want).abs() < 1e-9, "pivot at {d}: {f} against {want}");
    }
}

#[test]
fn a_load_controlled_case_past_yield_and_the_end_tangent() {
    // 30 kN on the kinematic link: d = 0.01 + 10 / 1000; a linear case on its end tangent (1000 kN/m loading
    // on) takes 5 kN with 0.005.
    let law = json!({"law": "plastic", "hysteresis": "kinematic", "points": link_points()});
    let mut m = cycle_model(law);
    m["load_patterns"] = json!([{"id": "P", "node_loads": [{"node": "B", "fx": 30}]},
                                {"id": "S", "node_loads": [{"node": "B", "fx": 5}]}]);
    m["load_cases"] = json!([
        {"id": "N", "loads": [{"pattern": "P"}], "nonlinear": {}},
        {"id": "T", "loads": [{"pattern": "S"}], "stiffness_from": "N"}
    ]);
    let r = run(&m);
    let c = |id: &str| r.cases.iter().find(|c| c.id.0 == id).unwrap();
    let (d, p) = link(c("N"));
    assert!(
        (d - 0.02).abs() < 1e-12 && (p - 30.0).abs() < 1e-9,
        "({d}, {p})"
    );
    assert_eq!(c("N").level, Some(1.0));
    let (dt, pt) = link(c("T"));
    assert!(
        (dt - 0.005).abs() < 1e-12 && (pt - 5.0).abs() < 1e-9,
        "({dt}, {pt})"
    );
}

#[test]
fn a_plastic_law_on_another_direction_acts_on_its_own() {
    // B free along Z only (the link's U2: its local 2 is up) and in turn about Y only (its R3: local 3 is
    // horizontal): each direction's law alone, 30 past the 20 of yield (the size of the deformation).
    for (dir, free, load, k) in [("U2", "uz", "fz", 2000.0), ("R3", "ry", "my", 2000.0)] {
        let fixed: Vec<&str> = ["ux", "uy", "uz", "rx", "ry", "rz"]
            .into_iter()
            .filter(|d| *d != free)
            .collect();
        let m = json!({
            "version": 5,
            "materials": [], "sections": [], "frames": [],
            "nodes": [{"id": "A"}, {"id": "B", "x": 1}],
            "supports": [{"node": "A", "fix": "fixed"}, {"node": "B", "fix": fixed}],
            "links": [{"id": "L", "type": "linear", "nodes": ["A", "B"], "property": "PL"}],
            "link_properties": [{"id": "PL", "dj2": 1, "stiffness": {dir: k},
                "nonlinear": {dir: {"law": "plastic", "hysteresis": "kinematic", "points": link_points()}}}],
            "load_patterns": [{"id": "P", "node_loads": [{"node": "B", load: 30}]}],
            "load_cases": [{"id": "N", "loads": [{"pattern": "P"}], "nonlinear": {}}]
        });
        let r = run(&m);
        let c = r.cases.iter().find(|c| c.id.0 == "N").unwrap();
        let i = ["U1", "U2", "U3", "R1", "R2", "R3"]
            .iter()
            .position(|d| *d == dir)
            .unwrap();
        let d = c.link_deformations[0].u[i];
        assert!((d.abs() - 0.02).abs() < 1e-12, "{dir}: {d}");
    }
}

#[test]
fn the_format_takes_plastic_laws_in_format_5_and_checks_them() {
    let law = json!({"law": "plastic", "hysteresis": "kinematic", "points": link_points()});
    let refused = |m: &Value| Model::from_json(&m.to_string()).unwrap_err().to_string();
    let mut m = cycle_model(law.clone());
    m["version"] = json!(4);
    let e = refused(&m);
    assert!(
        e.contains("plastic law") && e.contains("file format 5"),
        "{e}"
    );
    let mut m = cycle_model(json!({"law": "plastic", "hysteresis": "pivot",
        "pivot": {"alpha1": 4, "alpha2": 5, "beta1": 0.45, "beta2": 0.65, "eta": 0.2}, "points": link_points()}));
    assert!(refused(&m).contains("eta"));
    m["link_properties"][0]["nonlinear"]["U1"] = json!({"law": "plastic", "points": link_points()});
    assert!(refused(&m).contains("hysteresis"));
    m["link_properties"][0]["nonlinear"]["U1"] =
        json!({"law": "plastic", "hysteresis": "takeda", "points": [[0, 0], [0.01, 20]]});
    assert!(refused(&m).contains("both sides"));
    // A gap stays on U1 only; a plastic law on a fixed direction is refused.
    let mut m = cycle_model(law);
    m["link_properties"][0]["fixed"] = json!(["U1"]);
    assert!(refused(&m).contains("fixed"));
    // Written as read, as format 5; a model without the field keeps its format.
    let model = Model::from_json(
        &cycle_model(json!({"law": "plastic", "hysteresis": "pivot",
        "pivot": {"alpha1": 4, "alpha2": 5, "beta1": 0.45, "beta2": 0.65}, "points": link_points()}))
        .to_string(),
    )
    .unwrap();
    assert_eq!(model.format_needed(), 5);
    let again: Value = serde_json::to_value(&model).unwrap();
    assert_eq!(
        again["link_properties"][0]["nonlinear"]["U1"]["hysteresis"],
        json!("pivot")
    );
    assert_eq!(
        Model::from_json(&again.to_string())
            .unwrap()
            .link_properties[0]
            .nonlinear,
        model.link_properties[0].nonlinear
    );
}

#[test]
fn events_off_and_max_steps_are_case_settings() {
    let law = json!({"law": "plastic", "hysteresis": "kinematic", "points": link_points()});
    // Events off: each step from its start tangent, then Newton: the same end.
    let mut m = cycle_model(law.clone());
    for c in m["load_cases"].as_array_mut().unwrap() {
        c["nonlinear"]["events"] = json!("off");
    }
    let r = run(&m);
    let (d, p) = *steps(&r, "AGAIN").last().unwrap();
    assert!(
        (d - 0.039).abs() < 1e-12 && (p - 49.0).abs() < 1e-8,
        "({d}, {p})"
    );
    // Two steps at most: the push stops short of its end with the reason.
    let mut m = cycle_model(law);
    m["load_cases"] = json!([m["load_cases"][0].clone()]);
    m["load_cases"][0]["nonlinear"]["max_steps"] = json!(2);
    let r = run(&m);
    let c = r
        .cases
        .iter()
        .find(|c| c.id.0 == "PUSH" && c.step == Some(Step::Max))
        .unwrap();
    assert!(
        c.stopped.as_deref().is_some_and(|s| s.contains("2 steps")),
        "{:?}",
        c.stopped
    );
}

#[test]
fn each_saved_step_carries_its_components_and_the_bounds_their_steps() {
    let r = run(&cycle_model(
        json!({"law": "plastic", "hysteresis": "kinematic", "points": link_points()}),
    ));
    let saved: Vec<&CaseResults> = r
        .cases
        .iter()
        .filter(|c| c.id.0 == "AGAIN" && matches!(c.step, Some(Step::Number(_))))
        .collect();
    for c in &saved {
        let (d, p) = link(c);
        let [x] = &c.components[..] else {
            panic!("one component: {:?}", c.components)
        };
        assert_eq!((x.element.0.as_str(), x.direction.as_str()), ("L", "U1"));
        assert_eq!(x.force, p, "the link's force is its law's");
        assert!((x.deformation - d).abs() < 1e-15);
        assert!((x.plastic - (d - p / 2000.0)).abs() < 1e-15);
        assert!(x.tangent == 2000.0 || x.tangent == 1000.0, "{}", x.tangent);
        assert!(x.steps.is_none());
    }
    // The maximum: each value the largest over the saved steps, with its step.
    let max = r
        .cases
        .iter()
        .find(|c| c.id.0 == "AGAIN" && c.step == Some(Step::Max))
        .unwrap();
    let m = &max.components[0];
    let steps = m.steps.unwrap();
    let forces: Vec<f64> = saved.iter().map(|c| c.components[0].force).collect();
    let top = forces.iter().copied().fold(f64::MIN, f64::max);
    assert_eq!(m.force, top);
    assert_eq!(forces[steps[1]], top);
    assert_eq!(m.deformation, saved[steps[0]].components[0].deformation);
    // A model without laws with memory has none (and its results are written as before).
    let plain = run(&json!({
        "materials": [], "sections": [], "frames": [],
        "nodes": [{"id": "A"}, {"id": "B", "x": 1}],
        "supports": [{"node": "A", "fix": "fixed"}, {"node": "B", "fix": ["uy", "uz", "rx", "ry", "rz"]}],
        "links": [{"id": "L", "type": "linear", "nodes": ["A", "B"], "property": "E"}],
        "link_properties": [{"id": "E", "stiffness": {"U1": 2000}}],
        "load_patterns": [{"id": "P", "node_loads": [{"node": "B", "fx": 1}]}],
        "load_cases": [{"id": "N", "loads": [{"pattern": "P"}]}]
    }));
    assert!(plain.cases.iter().all(|c| c.components.is_empty()));
    assert!(!serde_json::to_string(&plain)
        .unwrap()
        .contains("components"));
}

#[test]
fn asymmetric_past_c_note_once_with_the_original_falling_forces() {
    let mut m = cycle_model(json!({"law":"plastic","hysteresis":"kinematic",
        "points":[[-0.04,-11],[-0.02,-30],[-0.01,-20],[0,0],[0.01,20],[0.02,30],[0.04,10]]}));
    // A parallel spring keeps the falling branch stable under displacement control.
    m["links"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"S","type":"linear","nodes":["A","B"],"property":"K"}));
    m["link_properties"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"K","stiffness":{"U1":3000}}));
    let r = run(&m);
    let notes = |r: &Results| {
        r.notes
            .iter()
            .filter(|n| n.contains("past C the kinematic law is not checked"))
            .count()
    };
    assert_eq!(notes(&r), 1, "{:?}", r.notes);
    let push = steps(&r, "PUSH");
    assert!((push.last().unwrap().0 - 0.032).abs() < 1e-12);
    for (d, f) in push {
        let expected = if d <= 0.01 {
            2000. * d
        } else if d <= 0.02 {
            10. + 1000. * d
        } else {
            50. - 1000. * d
        };
        assert!((f - expected).abs() < 1e-9, "{d} {f}");
    }
    m["link_properties"][0]["nonlinear"]["U1"]["points"] = link_points();
    assert_eq!(notes(&run(&m)), 0);
}
