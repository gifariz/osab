//! The multilinear elastic link law under load control, against hand
//! values: a link alone between a fixed joint and a joint loaded along it carries the load, its deformation the
//! curve's inverse at that force; unloading retraces the curve; a load past the curve's peak finds no balance on
//! the path (the falling branch is not jumped over) and the case stops at the peak.

use osab_solver::results::CaseResults;
use osab_solver::{analyze, Model, Results};
use serde_json::{json, Value};

/// The cycle curve (rising throughout) and the descent curve (a peak of 20 at 0.01, falling to 8 at 0.025).
const CYCLE: [[f64; 2]; 6] = [
    [-0.04, -70.0],
    [-0.01, -15.0],
    [0.0, 0.0],
    [0.01, 20.0],
    [0.02, 30.0],
    [0.04, 60.0],
];
const DESCENT: [[f64; 2]; 6] = [
    [-0.04, -55.0],
    [-0.01, -20.0],
    [0.0, 0.0],
    [0.01, 20.0],
    [0.025, 8.0],
    [0.045, 28.0],
];

/// Joint A fixed, joint B free along X only, the link from A to B (U1 along X, tension positive); one
/// nonlinear static case per load on B along X; `k_eff` the stiffness the linear cases use (the first solve's).
fn model(points: &[[f64; 2]], k_eff: f64, loads: &[f64]) -> Value {
    let patterns: Vec<Value> = loads
        .iter()
        .enumerate()
        .map(|(i, q)| json!({"id": format!("P{i}"), "node_loads": [{"node": "B", "fx": q}]}))
        .collect();
    let cases: Vec<Value> = (0..loads.len())
        .map(|i| json!({"id": format!("N{i}"), "loads": [{"pattern": format!("P{i}")}], "nonlinear": {}}))
        .collect();
    json!({
        "version": 3,
        "materials": [], "sections": [], "frames": [],
        "nodes": [{"id": "A"}, {"id": "B", "x": 1}],
        "supports": [{"node": "A", "fix": "fixed"}, {"node": "B", "fix": ["uy", "uz", "rx", "ry", "rz"]}],
        "links": [{"id": "L", "type": "linear", "nodes": ["A", "B"], "property": "ML"}],
        "link_properties": [{"id": "ML", "stiffness": {"U1": k_eff},
            "nonlinear": {"U1": {"law": "multilinear", "points": points}}}],
        "load_patterns": patterns,
        "load_cases": cases
    })
}

fn run(model: &Value) -> Results {
    analyze(&Model::from_json(&model.to_string()).unwrap()).unwrap()
}

fn case<'a>(results: &'a Results, id: &str) -> &'a CaseResults {
    results.cases.iter().find(|c| c.id.0 == id).unwrap()
}

/// The link's U1 deformation and axial force.
fn link(results: &Results, id: &str) -> (f64, f64) {
    let c = case(results, id);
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

/// The deformation at force `f` on a rising curve.
fn inverse(points: &[[f64; 2]], f: f64) -> f64 {
    let s = points
        .windows(2)
        .position(|w| f <= w[1][1])
        .unwrap_or(points.len() - 2);
    let (a, b) = (points[s], points[s + 1]);
    a[0] + (f - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
}

#[test]
fn a_link_on_the_cycle_curve_carries_the_load_at_the_curves_deformation() {
    // On every segment, at a breakpoint, beyond both ends (the end segments go on).
    let loads = [50.0, 20.0, 5.0, -15.0, -40.0, -90.0, 75.0, 0.0];
    let r = run(&model(&CYCLE, 4000.0, &loads));
    for (i, q) in loads.iter().enumerate() {
        let id = format!("N{i}");
        let (d, p) = link(&r, &id);
        let want = inverse(&CYCLE, *q);
        assert!((d - want).abs() <= 1e-12, "{id}: d {d} against {want}");
        assert!(
            (p - q).abs() <= 1e-9 * (1.0 + q.abs()),
            "{id}: P {p} against {q}"
        );
        assert_eq!(case(&r, &id).level, Some(1.0), "{id}: the whole load");
    }
    // 50 kN on the cycle curve gives 0.0333...
    assert!((link(&r, "N0").0 - (0.02 + 20.0 / 1500.0)).abs() <= 1e-12);
}

#[test]
fn unloading_retraces_the_curve() {
    let mut m = model(&CYCLE, 4000.0, &[50.0]);
    m["load_patterns"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "U", "node_loads": [{"node": "B", "fx": -50}]}));
    m["load_cases"].as_array_mut().unwrap().push(
        json!({"id": "DOWN", "loads": [{"pattern": "U"}], "nonlinear": {"continue_from": "N0"}}),
    );
    let r = run(&m);
    let (d, p) = link(&r, "DOWN");
    assert!(d.abs() <= 1e-12 && p.abs() <= 1e-9, "{d} {p}");
}

#[test]
fn a_load_past_the_peak_stops_below_it_without_jumping_the_falling_branch() {
    // 21 kN: no balance on the rising branch up to the peak (20); one exists past the falling branch
    // (d = 0.025 + 13/1000) that the path does not reach.
    // The effective stiffness 500 puts the first solve past the falling branch (21 / 500 = 0.042), where
    // Newton steps would end on that balance.
    let r = run(&model(&DESCENT, 500.0, &[21.0, 19.0]));
    let c = case(&r, "N0");
    // It stops at the peak exactly: the load cannot rise past it (P = 20 at d = 0.01).
    let level = c.level.expect("stopped short");
    assert!((level - 20.0 / 21.0).abs() <= 1e-12, "{level}");
    let (d, p) = link(&r, "N0");
    assert!((d - 0.01).abs() <= 1e-12, "at the peak: {d}");
    assert!((p - 20.0).abs() <= 1e-9, "{p}");
    assert!(
        r.notes.iter().any(|n| n
            .starts_with("Warning: nonlinear static case N0 stopped at load level 0.9524")
            && n.contains("goes back and forth between two branches")),
        "{:?}",
        r.notes
    );
    // Below the peak: the rising branch, the whole load.
    let (d, p) = link(&r, "N1");
    assert!(
        (d - 0.0095).abs() <= 1e-12 && (p - 19.0).abs() <= 1e-9,
        "{d} {p}"
    );
}

#[test]
fn a_target_against_the_loads_way_stops_the_case_with_the_reason() {
    // The target is the monitored displacement's change from the case's start; the load pushes B
    // along +X, so a negative target cannot be reached by raising it.
    let mut m = model(&CYCLE, 4000.0, &[50.0]);
    m["load_cases"][0]["nonlinear"] =
        json!({"control": {"type": "displacement", "joint": "B", "dof": "UX", "target": -0.01}});
    let max = |r: &Results| {
        r.cases
            .iter()
            .find(|c| c.id.0 == "N0" && c.step == Some(osab_solver::results::Step::Max))
            .cloned()
            .unwrap()
    };
    let stopped = max(&run(&m)).stopped;
    assert!(
        stopped
            .as_deref()
            .is_some_and(|s| s.contains("is against the way the reference load moves it")),
        "{stopped:?}"
    );
    // The same target the other way is reached: the curve's deformation 0.01 at 20 (level 0.4).
    m["load_cases"][0]["nonlinear"]["control"]["target"] = json!(0.01);
    let end = max(&run(&m));
    assert_eq!(end.stopped, None);
    assert!((end.level.unwrap() - 0.4).abs() <= 1e-12, "{:?}", end.level);
}
