//! Monitors: named measures for the results that follow a case's
//! steps. Every kind of measure reads and writes back, needs format 3, is checked (names, one measure each,
//! joints, stories and links that exist, a strain gauge's joints apart, terms not empty), and changes no result.

use osab_solver::model::Measure;
use osab_solver::{analyze, Model};
use serde_json::{json, Value};

fn model() -> Value {
    json!({
        "version": 3,
        "materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "R", "A": 0.01, "I22": 1e-5, "I33": 2e-5, "J": 1e-5}],
        "nodes": [{"id": "1"}, {"id": "2", "z": 3}, {"id": "3", "z": 3, "x": 1}],
        "frames": [{"id": "C", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "R"}],
        "supports": [{"node": "1", "fix": "fixed"}],
        "links": [{"id": "L", "type": "linear", "nodes": ["2", "3"], "property": "P"}],
        "link_properties": [{"id": "P", "stiffness": {"U1": 1000, "U2": 1000, "U3": 1000, "R1": 10, "R2": 10, "R3": 10}}],
        "stories": [{"id": "Base", "z": 0}, {"id": "S1", "z": 3}],
        "load_cases": [{"id": "LAT", "node_loads": [{"node": "3", "fx": 1}]}],
        "monitors": [
            {"id": "roof", "joint": "2", "dof": "UX"},
            {"id": "drift", "story_drift": {"story": "S1", "direction": "X"}},
            {"id": "shear", "base": "FX"},
            {"id": "gap", "link": "L", "measure": "deformation.U1"},
            {"id": "axial", "link": "L", "measure": "force.P"},
            {"id": "gauge", "strain": {"joints": ["2", "3"]}},
            {"id": "twist", "terms": [{"joint": "2", "dof": "UX"}, {"joint": "3", "dof": "UX", "factor": -1.0}]}
        ]
    })
}

fn read(v: &Value) -> Result<Model, String> {
    Model::from_json(&v.to_string()).map_err(|e| match e {
        osab_solver::Error::Invalid(m) => m,
        other => other.to_string(),
    })
}

#[test]
fn every_measure_reads_and_writes_back_in_format_3() {
    let m = read(&model()).unwrap();
    let kinds: Vec<&str> = m
        .monitors
        .iter()
        .map(|mo| match mo.measure().unwrap() {
            Measure::Joint(..) => "joint",
            Measure::JointVelocity(..) => "joint_velocity",
            Measure::JointAcceleration(..) => "joint_acceleration",
            Measure::StoryDrift(_) => "story_drift",
            Measure::Base(_) => "base",
            Measure::Link(..) => "link",
            Measure::Hinge(..) => "hinge",
            Measure::Fiber(..) => "fiber",
            Measure::Strain(_) => "strain",
            Measure::Terms(_) => "terms",
        })
        .collect();
    assert_eq!(
        kinds,
        [
            "joint",
            "story_drift",
            "base",
            "link",
            "link",
            "strain",
            "terms"
        ]
    );
    // Written back as read (a factor of 1 left out).
    let back = serde_json::to_value(&m).unwrap();
    assert_eq!(back["monitors"], model()["monitors"]);
    assert_eq!(m.format_3_field().as_deref(), Some("monitors"));
    let mut old = model();
    old["version"] = json!(2);
    assert_eq!(
        read(&old).unwrap_err(),
        "monitors: this field needs file format 3, but the file says file format 2: set \"version\": 3"
    );
    // None: nothing written.
    let mut none = model();
    none.as_object_mut().unwrap().remove("monitors");
    none["version"] = json!(1);
    let text = serde_json::to_string(&read(&none).unwrap()).unwrap();
    assert!(!text.contains("monitors"));
}

#[test]
fn monitors_change_no_result() {
    let with = analyze(&read(&model()).unwrap()).unwrap();
    let mut none = model();
    none.as_object_mut().unwrap().remove("monitors");
    none["version"] = json!(1);
    let without = analyze(&read(&none).unwrap()).unwrap();
    assert_eq!(
        serde_json::to_string(&with.cases).unwrap(),
        serde_json::to_string(&without.cases).unwrap()
    );
}

#[test]
fn the_checks_name_what_is_wrong() {
    let one = |monitor: Value| {
        let mut m = model();
        m["monitors"] = json!([monitor]);
        read(&m).unwrap_err()
    };
    let mut two = model();
    two["monitors"][1]["id"] = json!("roof");
    assert_eq!(
        read(&two).unwrap_err(),
        "monitor roof: two monitors have this name"
    );
    assert_eq!(
        one(json!({"id": "x"})),
        "monitor x: give one measure: joint and dof, story_drift, base, link and measure, strain or terms"
    );
    assert_eq!(
        one(json!({"id": "x", "joint": "2", "dof": "UX", "base": "FX"})),
        "monitor x: give only one measure"
    );
    assert_eq!(
        one(json!({"id": "x", "joint": "2"})),
        "monitor x: a joint needs its dof (UX, UY, UZ, RX, RY or RZ)"
    );
    assert_eq!(
        one(json!({"id": "x", "link": "L"})),
        "monitor x: a link needs its measure (deformation.U1 to R3, force.P to M3)"
    );
    assert_eq!(
        one(json!({"id": "x", "joint": "9", "dof": "UX"})),
        "monitor x: unknown joint 9"
    );
    assert_eq!(
        one(json!({"id": "x", "story_drift": {"story": "S9", "direction": "Y"}})),
        "monitor x: unknown story S9"
    );
    assert_eq!(
        one(json!({"id": "x", "link": "Q", "measure": "force.M3"})),
        "monitor x: unknown link Q"
    );
    assert_eq!(
        one(json!({"id": "x", "strain": {"joints": ["2", "2"]}})),
        "monitor x: a strain gauge's two joints must be different joints apart"
    );
    assert_eq!(
        one(json!({"id": "x", "terms": []})),
        "monitor x: terms: at least one term"
    );
    assert!(one(json!({"id": "x", "base": "FW"})).contains("unknown variant"));
    assert!(
        one(json!({"id": "x", "link": "L", "measure": "deformation.U4"}))
            .contains("unknown variant")
    );
}
