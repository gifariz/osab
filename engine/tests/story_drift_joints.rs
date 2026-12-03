//! Which joints the story drifts are taken over (real models 09 and 10 against the reference program):
//! - a joint that nothing reaches stands still, so it is left out on either side: above a moving joint its
//!   drift would be only that joint's motion over the height (09: one loose joint gave each case's largest
//!   drift, up to 41 times the reference's), and under one, likewise;
//! - a frame going down from a joint gives it a joint below only when its lower end is at the level below or
//!   lower: a ramp's foot partway down the story is no joint below (10: the reference's own displacements give
//!   that pair 18 times its story's drift, and it reports no such drift);
//! - a joint with nothing else but a rigid diaphragm moves with it and keeps its drift (not measured).

use osab_solver::Model;
use serde_json::{json, Value};

/// Two 3 m stories on a 6 x 4 m bay of columns and beams, lateral loads along X at both levels. Added: a
/// cantilever at each level ((6.5, 0) at L1, (-0.5, 0) at L2) with a loose joint where the other level's tip
/// would be, a ramp from (3, 4) at L2 down to a column top at (3, 6, 4.5), and at L2 a rigid diaphragm with
/// a joint nothing else reaches at (6, 2), over a joint splitting the L1 beam there.
fn model() -> Model {
    let mut nodes: Vec<Value> = Vec::new();
    let mut frames: Vec<Value> = Vec::new();
    let col = |frames: &mut Vec<Value>, id: &str, a: &str, b: &str| {
        frames.push(
            json!({"id": id, "type": "frame", "nodes": [a, b], "material": "C", "section": "COL"}),
        );
    };
    let corners = [(0.0, 0.0), (6.0, 0.0), (6.0, 4.0), (0.0, 4.0)];
    for l in 0..3 {
        for (i, (x, y)) in corners.iter().enumerate() {
            nodes.push(json!({"id": format!("c{l}{i}"), "x": x, "y": y, "z": 3.0 * l as f64}));
            if l > 0 {
                col(
                    &mut frames,
                    &format!("C{l}{i}"),
                    &format!("c{}{i}", l - 1),
                    &format!("c{l}{i}"),
                );
                col(
                    &mut frames,
                    &format!("B{l}{i}"),
                    &format!("c{l}{i}"),
                    &format!("c{l}{}", (i + 1) % 4),
                );
            }
        }
    }
    for (id, x, y, z) in [
        ("tip1", 6.5, 0.0, 3.0),
        ("loose2", 6.5, 0.0, 6.0),
        ("tip2", -0.5, 0.0, 6.0),
        ("loose1", -0.5, 0.0, 3.0),
        ("ramp", 3.0, 4.0, 6.0),
        ("foot", 3.0, 6.0, 4.5),
        ("footb", 3.0, 6.0, 0.0),
        ("mid1", 6.0, 2.0, 3.0),
        ("dia2", 6.0, 2.0, 6.0),
    ] {
        nodes.push(json!({"id": id, "x": x, "y": y, "z": z}));
    }
    for n in nodes.iter_mut() {
        if n["z"] == 6.0 && (n["id"].as_str().unwrap().starts_with('c') || n["id"] == "dia2") {
            n["diaphragm"] = json!("D1");
        }
    }
    col(&mut frames, "K1", "c11", "tip1");
    col(&mut frames, "K2", "c20", "tip2");
    col(&mut frames, "R", "ramp", "foot");
    col(&mut frames, "RC", "footb", "foot");
    // The ramp's top on the L2 beam along y = 4.
    frames.retain(|f| f["id"] != "B22" && f["id"] != "B11");
    col(&mut frames, "B11a", "c11", "mid1");
    col(&mut frames, "B11b", "mid1", "c12");
    col(&mut frames, "B22a", "c22", "ramp");
    col(&mut frames, "B22b", "ramp", "c23");
    let supports: Vec<Value> = (0..4)
        .map(|i| json!({"node": format!("c0{i}"), "fix": "fixed"}))
        .chain([json!({"node": "footb", "fix": "fixed"})])
        .collect();
    serde_json::from_value(json!({
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "C", "E": 25000000.0, "nu": 0.2, "weight": 0.0}],
        "sections": [{"id": "COL", "A": 0.16, "I22": 0.0021333, "I33": 0.0021333, "J": 0.0036}],
        "nodes": nodes, "frames": frames, "supports": supports, "diaphragms": [{"id": "D1"}],
        "stories": [{"id": "Base", "z": 0.0}, {"id": "L1", "z": 3.0}, {"id": "L2", "z": 6.0}],
        "load_cases": [{"id": "LAT", "node_loads": [
            {"node": "c10", "fx": 40.0}, {"node": "c13", "fx": 40.0},
            {"node": "c20", "fx": 20.0}, {"node": "c23", "fx": 20.0}]}]
    }))
    .unwrap()
}

fn lat() -> osab_solver::results::CaseResults {
    let r = osab_engine::run(&model()).expect("runs");
    r.cases.into_iter().find(|c| c.id.0 == "LAT").unwrap()
}

fn rows_of(c: &osab_solver::results::CaseResults, n: &str) -> usize {
    c.joint_drifts
        .iter()
        .filter(|j| j.node.0 == n || j.below.0 == n)
        .count()
}

#[test]
fn a_joint_nothing_reaches_has_no_drift_on_either_side() {
    let c = lat();
    let ux = |n: &str| {
        c.displacements
            .iter()
            .find(|d| d.node.0 == n)
            .unwrap()
            .values
            .ux
    };
    for n in ["loose1", "loose2", "tip1", "tip2"] {
        assert_eq!(rows_of(&c, n), 0, "{n}: {:?}", c.joint_drifts);
    }
    // Each story's drift along X: the largest of its columns' joints and the diaphragm joint's.
    for (story, l) in [("L1", 1), ("L2", 2)] {
        let mut want = (0..4)
            .map(|i| ((ux(&format!("c{l}{i}")) - ux(&format!("c{}{i}", l - 1))) / 3.0).abs())
            .fold(0.0f64, f64::max);
        if l == 2 {
            want = want.max(((ux("dia2") - ux("mid1")) / 3.0).abs());
        }
        let got = c
            .story_drifts
            .iter()
            .find(|s| s.story == story && s.dir == "X")
            .unwrap();
        assert!(
            (got.drift - want).abs() <= 1e-12 * want,
            "{story}: {} at {}, the columns' {want}",
            got.drift,
            got.node.0
        );
    }
}

#[test]
fn a_ramp_foot_partway_down_the_story_is_no_joint_below() {
    assert_eq!(rows_of(&lat(), "ramp"), 0);
}

#[test]
fn a_joint_in_a_rigid_diaphragm_keeps_its_drift() {
    let c = lat();
    let j = c
        .joint_drifts
        .iter()
        .find(|j| j.node.0 == "dia2")
        .expect("a drift row");
    assert_eq!(j.below.0, "mid1");
}
