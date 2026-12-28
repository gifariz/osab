//! The end of an interval between two points in time of a direct nonlinear history: after halved substeps the rest of
//! the interval may be the rounding of the times alone. It is no step; taken as one it finds no balance and stops the case.
//! Nor does that rounding cut a step in two: late in a record an interval is a little longer than its step.

use osab_solver::{analyze, Model, Results};
use serde_json::{json, Value};

/// A load of no meaning but its spread: from -1 to 1, the same on every computer.
fn value(k: usize, seed: usize) -> f64 {
    ((k * k * 7 + k * 13 + seed * k * k * k) % 101) as f64 / 50.0 - 1.0
}

/// A mass on a spring between six gaps that close one after the other, at rest up to `start`, then under a load with a
/// new value every 20 steps. Two iterations a step only, so that many steps are halved. The model's times go with `dt`.
fn gaps(dt: f64, start: f64, end: f64, seed: usize, every_step: bool) -> Value {
    let scale = (0.01 / dt).powi(2);
    let count = |from: f64, to: f64| ((to - from) / dt).round() as usize;
    let mut points = vec![[0.0, 0.0], [start, 0.0]];
    points.extend((1..=count(start, end) / 20).map(|k| {
        let t = start + (20 * k) as f64 * dt;
        [(t * 1e9).round() / 1e9, value(k, seed)]
    }));
    if every_step {
        let last = points[points.len() - 1];
        let between = |w: &[[f64; 2]]| {
            let ([a, x], [b, y], n) = (w[0], w[1], count(w[0][0], w[1][0]));
            (0..n)
                .map(|j| {
                    let t = a + j as f64 * (b - a) / n as f64;
                    [(t * 1e9).round() / 1e9, x + (y - x) * j as f64 / n as f64]
                })
                .collect::<Vec<_>>()
        };
        points = points.windows(2).flat_map(between).collect();
        points.push(last);
    }
    let laws = (1..=6).map(|i| {
        let i = i as f64;
        json!({
            "id": format!("GAP{i}"), "stiffness": {"U1": 100.0},
            "nonlinear": {"U1": {"law": "gap", "stiffness": 40000.0 * i * scale, "opening": 0.0002 * i}}
        })
    });
    let links = (1..=6).map(|i| {
        json!({"id": format!("L{i}"), "type": "linear", "nodes": ["anchor", "1"], "property": format!("GAP{i}")})
    });
    json!({
        "version": 5,
        "materials": [], "sections": [], "frames": [],
        "nodes": [{"id": "1"}, {"id": "anchor", "x": -1.0}],
        "link_properties": laws.collect::<Vec<_>>(),
        "links": links.collect::<Vec<_>>(),
        "supports": [
            {"node": "1", "fix": ["uy", "uz", "rx", "ry", "rz"]},
            {"node": "anchor", "fix": "fixed"}
        ],
        "springs": [{"node": "1", "ux": 2000.0 * scale}],
        "masses": [{"node": "1", "ux": 5.0}],
        "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
        "monitors": [{"id": "roof", "joint": "1", "dof": "UX"}],
        "time_functions": [{"id": "F", "points": points}],
        "history_cases": [{
            "id": "TH", "type": "direct", "nonlinear": true,
            "loads": [{"dir": "X", "function": "F", "scale": 5.0 * scale}],
            "steps": {"count": count(0.0, end), "dt": dt},
            "substeps": {"max": dt, "min": dt / 4096.0},
            "iterations": {"newton": 2},
            "damping": {"rayleigh": {"mass": 0.005 / dt, "stiffness": 1e-3 * dt}}
        }]
    })
}

/// The saved samples after t = 0.
fn reached(m: &Value) -> usize {
    let r: Results = analyze(&Model::from_json(&m.to_string()).unwrap()).unwrap();
    let case = r.cases.iter().find(|c| c.history.is_some()).unwrap();
    case.history.as_deref().unwrap().history.len() - 1
}

#[test]
fn a_short_step_is_not_followed_by_a_step_of_rounding() {
    assert_eq!(reached(&gaps(0.001, 8.0, 10.5, 2, false)), 10_500);
}

#[test]
fn nor_with_a_point_of_the_record_at_every_step() {
    assert_eq!(reached(&gaps(0.001, 8.0, 10.5, 2, true)), 10_500);
}

#[test]
fn nor_late_in_a_long_record() {
    assert_eq!(reached(&gaps(0.01, 70.0, 95.0, 8, false)), 9_500);
}

/// The substeps of a history of 12,000 steps of 0.001 s without a halving, and its saved samples.
fn steps_taken(nonlinear: bool) -> (u32, usize) {
    let mut m = gaps(0.001, 0.0, 12.0, 2, false);
    let case = &mut m["history_cases"][0];
    case["nonlinear"] = json!(nonlinear);
    case["loads"][0]["scale"] = json!(1e-3);
    if !nonlinear {
        case.as_object_mut().unwrap().remove("iterations");
        case["substeps"].as_object_mut().unwrap().remove("min");
    }
    let r: Results = analyze(&Model::from_json(&m.to_string()).unwrap()).unwrap();
    let case = r.cases.iter().find(|c| c.history.is_some()).unwrap();
    let rows = &case.history.as_deref().unwrap().rows;
    (rows.iter().map(|x| x.substep).sum(), rows.len() - 1)
}

#[test]
fn rounding_cuts_no_step_in_two() {
    assert_eq!(steps_taken(true), (12_000, 12_000));
    assert_eq!(steps_taken(false), (12_000, 12_000));
}
