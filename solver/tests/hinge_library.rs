//! Hinge library tests:
//! definitions, rules, generated entries, assignments, refusals by name, format-5 migration,
//! capacity-only invariance, and the run notes about a thickness that does not match.

use osab_solver::model::{HingeKind, Id};
use osab_solver::{analyze, Error, Model};
use serde_json::{json, Value};

fn refused(v: &Value) -> String {
    match Model::from_json(&v.to_string()) {
        Err(Error::Invalid(msg)) => msg,
        Err(other) => other.to_string(),
        Ok(_) => panic!("expected model to be refused: {v}"),
    }
}

/// Minimal 2D cantilever beam with a single M3 backbone hinge at its base.
fn beam_model() -> Value {
    json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "C", "E": 25_000_000.0, "nu": 0.2, "weight": 0.0}],
        "sections": [{"id": "S", "A": 0.12, "I22": 1.6e-3, "I33": 1.6e-3, "J": 1e-3}],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 4.0, "y": 0.0, "z": 0.0}
        ],
        "frames": [{
            "id": "B1",
            "type": "frame",
            "nodes": ["1", "2"],
            "material": "C",
            "section": "S",
            "hinges": [{"property": "HM3", "at": 0.0}]
        }],
        "hinge_properties": [{
            "id": "HM3",
            "type": "moment-rotation",
            "direction": "M3",
            "points": [[0.0, 100.0], [0.02, 110.0]],
            "hysteresis": "kinematic"
        }],
        "supports": [{"node": "1", "fix": "fixed"}],
        "load_cases": [{
            "id": "PUSH",
            "node_loads": [{"node": "2", "fz": -10.0}],
            "nonlinear": {}
        }]
    })
}

/// Minimal vertical fiber wall panel in kN / m.
fn wall_model() -> Value {
    json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [
            {
                "id": "C",
                "E": 30_000_000.0,
                "G": 12_000_000.0,
                "weight": 0.0,
                "nonlinear": {
                    "hysteresis": "concrete",
                    "points": [[-0.010, -6000.0], [-0.006, -6000.0], [-0.0035, -30000.0], [-0.002, -30000.0], [-0.0006, -18000.0], [0.0, 0.0], [0.01, 0.0]]
                }
            },
            {
                "id": "S",
                "E": 200_000_000.0,
                "nu": 0.3,
                "weight": 0.0,
                "nonlinear": {
                    "hysteresis": "kinematic",
                    "points": [[-0.1, -400_000.0], [-0.002, -400_000.0], [0.0, 0.0], [0.002, 400_000.0], [0.1, 400_000.0]]
                }
            }
        ],
        "sections": [],
        "area_sections": [{
            "id": "W250",
            "type": "shell-thin",
            "material": "C",
            "thickness": 0.25,
            "wall_reinforcement": {"vertical": 0.01, "concrete": "C", "steel": "S"}
        }],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 2.0, "y": 0.0, "z": 0.0},
            {"id": "3", "x": 2.0, "y": 0.0, "z": 3.0},
            {"id": "4", "x": 0.0, "y": 0.0, "z": 3.0}
        ],
        "areas": [{"id": "A1", "section": "W250", "nodes": ["1", "2", "3", "4"]}],
        "supports": [
            {"node": "1", "fix": "fixed"},
            {"node": "2", "fix": "fixed"}
        ],
        "load_cases": [{
            "id": "PUSH",
            "node_loads": [{"node": "3", "fx": 50.0}, {"node": "4", "fx": 50.0}],
            "nonlinear": {}
        }]
    })
}

#[test]
fn unbuilt_types_behaviours_and_sources_are_refused_by_name() {
    // fiber-frame capacity (backbone is built)
    let mut m = beam_model();
    m["hinge_properties"].as_array_mut().unwrap().push(json!({
        "id": "FF", "type": "fiber-frame", "behaviour": "capacity"
    }));
    let err = refused(&m);
    assert!(err.contains("fiber-frame capacity: not built yet"), "{err}");

    // p-m-m backbone and capacity
    let mut m = beam_model();
    m["hinge_properties"].as_array_mut().unwrap().push(json!({
        "id": "PMM1", "type": "p-m-m"
    }));
    let err = refused(&m);
    assert!(err.contains("p-m-m backbone: not built yet"), "{err}");

    let mut m = beam_model();
    m["hinge_properties"].as_array_mut().unwrap().push(json!({
        "id": "PMM2", "type": "p-m-m", "behaviour": "capacity"
    }));
    let err = refused(&m);
    assert!(err.contains("p-m-m capacity: not built yet"), "{err}");

    // fiber-wall capacity and listed layout
    let mut m = wall_model();
    m["hinge_properties"] = json!([{"id": "FWC", "type": "fiber-wall", "behaviour": "capacity"}]);
    let err = refused(&m);
    assert!(err.contains("fiber-wall capacity: not built yet"), "{err}");

    let mut m = wall_model();
    m["hinge_rules"] = json!([{"id": "FWL", "type": "fiber-wall", "layout": "listed"}]);
    let err = refused(&m);
    assert!(
        err.contains("fiber-wall listed layout: use hinge_properties, not hinge_rules"),
        "{err}"
    );

    // capacity from rebar / design
    for src in ["rebar", "design"] {
        let mut m = beam_model();
        m["hinge_properties"].as_array_mut().unwrap().push(json!({
            "id": "VC", "type": "single", "behaviour": "capacity", "direction": "V2",
            "capacity": {"from": src}
        }));
        let err = refused(&m);
        assert!(
            err.contains(&format!("capacity from {src}: not built yet")),
            "{err}"
        );
    }

    // rule sources: rebar, design, unknown, and unsupported section source
    for src in ["rebar", "design"] {
        let mut m = wall_model();
        m["hinge_rules"] = json!([{
            "id": "R1", "type": "fiber-wall", "layout": "even",
            "thickness": {"from": "section"}, "vertical": {"from": src},
            "concrete": "C", "steel": "S"
        }]);
        let err = refused(&m);
        assert!(err.contains(&format!("from {src}: not built yet")), "{err}");
    }

    let mut m = wall_model();
    m["hinge_rules"] = json!([{
        "id": "R1", "type": "fiber-wall", "layout": "even",
        "thickness": {"from": "section"}, "vertical": {"from": "section"},
        "concrete": "C", "steel": "S"
    }]);
    let err = refused(&m);
    assert!(err.contains("vertical cannot come from section"), "{err}");

    // duplicate id across hinge_properties and hinge_rules
    let mut m = wall_model();
    m["hinge_properties"] = json!([{
        "id": "DUP", "type": "single", "behaviour": "capacity", "direction": "V2", "capacity": 500.0
    }]);
    m["hinge_rules"] = json!([{
        "id": "DUP", "type": "fiber-wall", "layout": "even",
        "thickness": {"from": "section"}, "vertical": 0.01, "concrete": "C", "steel": "S"
    }]);
    let err = refused(&m);
    assert!(err.contains("duplicate hinge id DUP"), "{err}");
}

#[test]
fn frame_and_wall_action_claim_conflicts_and_old_field_refusals() {
    // Frame: backbone M3 at 0 and 1 + capacity-only V2 whole member -> allowed.
    let mut m = beam_model();
    m["hinge_properties"].as_array_mut().unwrap().push(json!({
        "id": "V2CAP", "type": "single", "behaviour": "capacity", "direction": "V2", "capacity": 200.0
    }));
    m["frames"][0]["hinges"] = json!([
        {"property": "HM3", "at": 0.0},
        {"property": "HM3", "at": 1.0},
        {"property": "V2CAP"}
    ]);
    Model::from_json(&m.to_string()).unwrap();

    // Frame: backbone M3 + capacity-only M3 -> refused.
    let mut bad = m.clone();
    bad["hinge_properties"].as_array_mut().unwrap().push(json!({
        "id": "M3CAP", "type": "single", "behaviour": "capacity", "direction": "M3", "capacity": 120.0
    }));
    bad["frames"][0]["hinges"] = json!([
        {"property": "HM3", "at": 0.0},
        {"property": "M3CAP"}
    ]);
    let err = refused(&bad);
    assert!(err.contains("both claim M3"), "{err}");

    // Frame: whole-member V2 capacity + placed V2 capacity -> refused.
    let mut bad = m.clone();
    bad["frames"][0]["hinges"] = json!([
        {"property": "V2CAP"},
        {"property": "V2CAP", "at": 0.5}
    ]);
    let err = refused(&bad);
    assert!(err.contains("both claim V2"), "{err}");

    // Wall: old wall_reinforcement beside hinges -> refused.
    let mut bad = wall_model();
    bad["hinge_rules"] = json!([{
        "id": "FW", "type": "fiber-wall", "layout": "even",
        "thickness": {"from": "section"}, "vertical": 0.01, "concrete": "C", "steel": "S"
    }]);
    bad["area_sections"][0]["hinges"] = json!([{"property": "FW"}]);
    let err = refused(&bad);
    assert!(
        err.contains("cannot have both wall_reinforcement and hinges"),
        "{err}"
    );

    // Wall: two fiber-wall hinges on same area -> refused.
    let mut w = wall_model();
    w["area_sections"][0]
        .as_object_mut()
        .unwrap()
        .remove("wall_reinforcement");
    w["hinge_rules"] = json!([
        {"id": "FW1", "type": "fiber-wall", "layout": "even", "thickness": {"from": "section"}, "vertical": 0.01, "concrete": "C", "steel": "S"},
        {"id": "FW2", "type": "fiber-wall", "layout": "even", "thickness": {"from": "section"}, "vertical": 0.02, "concrete": "C", "steel": "S"}
    ]);
    w["areas"][0]["hinges"] = json!([{"property": "FW1"}, {"property": "FW2"}]);
    let err = refused(&w);
    assert!(err.contains("both claim P, M3"), "{err}");

    // Wall: fiber-wall + capacity-only V2 -> allowed; fiber-wall + capacity-only M3 -> refused.
    w["hinge_properties"] = json!([
        {"id": "SH", "type": "single", "behaviour": "capacity", "direction": "V2", "capacity": 1000.0},
        {"id": "M3W", "type": "single", "behaviour": "capacity", "direction": "M3", "capacity": 500.0}
    ]);
    w["areas"][0]["hinges"] = json!([{"property": "FW1"}, {"property": "SH"}]);
    Model::from_json(&w.to_string()).unwrap();

    w["areas"][0]["hinges"] = json!([{"property": "FW1"}, {"property": "M3W"}]);
    let err = refused(&w);
    assert!(err.contains("both claim M3"), "{err}");
}

#[test]
fn pier_capacity_consistency() {
    let mut m = wall_model();
    m["area_sections"][0]
        .as_object_mut()
        .unwrap()
        .remove("wall_reinforcement");
    m["stories"] = json!([{"id": "1F", "z": 3.0}]);
    m["pier_labels"] = json!([{"id": "W1"}]);
    m["nodes"] = json!([
        {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
        {"id": "2", "x": 2.0, "y": 0.0, "z": 0.0},
        {"id": "3", "x": 2.0, "y": 0.0, "z": 3.0},
        {"id": "4", "x": 0.0, "y": 0.0, "z": 3.0},
        {"id": "5", "x": 4.0, "y": 0.0, "z": 0.0},
        {"id": "6", "x": 4.0, "y": 0.0, "z": 3.0}
    ]);
    m["hinge_properties"] = json!([
        {"id": "SH1", "type": "single", "behaviour": "capacity", "direction": "V2", "over": "pier", "capacity": 1500.0},
        {"id": "SH2", "type": "single", "behaviour": "capacity", "direction": "V2", "over": "pier", "capacity": 2000.0}
    ]);
    m["areas"] = json!([
        {"id": "A1", "section": "W250", "nodes": ["1", "2", "3", "4"], "pier": "W1", "hinges": [{"property": "SH1"}]},
        {"id": "A2", "section": "W250", "nodes": ["2", "5", "6", "3"], "pier": "W1", "hinges": [{"property": "SH1"}]}
    ]);
    m["supports"] = json!([
        {"node": "1", "fix": "fixed"},
        {"node": "2", "fix": "fixed"},
        {"node": "5", "fix": "fixed"}
    ]);
    // Both walls carry SH1 -> valid.
    Model::from_json(&m.to_string()).unwrap();

    // Wall A2 carries different capacity -> refused by name.
    m["areas"][1]["hinges"] = json!([{"property": "SH2"}]);
    let err = refused(&m);
    assert!(
        err.contains("pier W1 at 1F: walls A1 and A2 carry different V2 capacities"),
        "{err}"
    );

    // Wall A2 carries none -> refused by name.
    m["areas"][1]["hinges"] = json!([]);
    let err = refused(&m);
    assert!(
        err.contains("pier W1 at 1F: wall A2 carries no V2 capacity"),
        "{err}"
    );
}

#[test]
fn generated_entries_share_equal_values_and_report_counts() {
    let mut m = wall_model();
    m["area_sections"] = json!([
        {"id": "W200", "type": "shell-thin", "material": "C", "thickness": 0.2, "hinges": [{"property": "FW"}]},
        {"id": "W250", "type": "shell-thin", "material": "C", "thickness": 0.25, "hinges": [{"property": "FW"}]},
        {"id": "W300", "type": "shell-thin", "material": "C", "thickness": 0.3, "hinges": [{"property": "FW"}]}
    ]);
    m["hinge_rules"] = json!([{
        "id": "FW", "type": "fiber-wall", "layout": "even",
        "thickness": {"from": "section"}, "vertical": 0.01, "concrete": "C", "steel": "S"
    }]);
    m["nodes"] = json!([
        {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
        {"id": "2", "x": 2.0, "y": 0.0, "z": 0.0},
        {"id": "3", "x": 2.0, "y": 0.0, "z": 3.0},
        {"id": "4", "x": 0.0, "y": 0.0, "z": 3.0},
        {"id": "5", "x": 4.0, "y": 0.0, "z": 0.0},
        {"id": "6", "x": 4.0, "y": 0.0, "z": 3.0},
        {"id": "7", "x": 6.0, "y": 0.0, "z": 0.0},
        {"id": "8", "x": 6.0, "y": 0.0, "z": 3.0},
        {"id": "9", "x": 8.0, "y": 0.0, "z": 0.0},
        {"id": "10", "x": 8.0, "y": 0.0, "z": 3.0}
    ]);
    m["areas"] = json!([
        {"id": "A1", "section": "W200", "nodes": ["1", "2", "3", "4"]},
        {"id": "A2", "section": "W200", "nodes": ["2", "5", "6", "3"]},
        {"id": "A3", "section": "W250", "nodes": ["5", "7", "8", "6"]},
        {"id": "A4", "section": "W300", "nodes": ["7", "9", "10", "8"]}
    ]);
    m["supports"] = json!([
        {"node": "1", "fix": "fixed"},
        {"node": "2", "fix": "fixed"},
        {"node": "5", "fix": "fixed"},
        {"node": "7", "fix": "fixed"},
        {"node": "9", "fix": "fixed"}
    ]);
    let model = Model::from_json(&m.to_string()).unwrap();
    let gen = model.generated_hinges();
    assert_eq!(gen.len(), 3);
    assert_eq!(gen[0].name, "FW (t 0.2)");
    assert_eq!(gen[0].objects, vec![Id::from("A1"), Id::from("A2")]);
    assert_eq!(gen[1].name, "FW (t 0.25)");
    assert_eq!(gen[1].objects, vec![Id::from("A3")]);
    assert_eq!(gen[2].name, "FW (t 0.3)");
    assert_eq!(gen[2].objects, vec![Id::from("A4")]);

    let applied = model
        .applied_wall_hinge(&Id::from("A3"), &Id::from("FW"))
        .unwrap();
    assert_eq!(applied.generated_name.as_deref(), Some("FW (t 0.25)"));
    assert_eq!(applied.width, 2.0);
    assert_eq!(applied.thickness, 0.25);
    assert_eq!(applied.fibers.len(), 13);
    assert_eq!(applied.sources[0].from, "section W250");
}

#[test]
fn migration_matches_old_form_bit_for_bit() {
    let old = Model::from_json(&wall_model().to_string()).unwrap();
    let lib = old.to_library_form();
    assert!(lib.area_sections[0].wall_reinforcement.is_none());
    assert_eq!(lib.hinge_rules.len(), 1);
    assert_eq!(lib.hinge_rules[0].id, Id::from("W250/fibers"));
    assert_eq!(
        lib.area_sections[0].hinges[0].property,
        Id::from("W250/fibers")
    );

    // Round-trip through JSON and check exact bit-for-bit results.
    let lib_json = osab_solver::api::model_to_json(&lib);
    let lib_reloaded = Model::from_json(&lib_json).unwrap();
    let r_old = analyze(&old).unwrap();
    let r_lib = analyze(&lib_reloaded).unwrap();
    assert_eq!(r_old.to_json(), r_lib.to_json());

    // moment-rotation migrates to single.
    let old_b = Model::from_json(&beam_model().to_string()).unwrap();
    let lib_b = old_b.to_library_form();
    assert_eq!(lib_b.hinge_properties[0].kind, Some(HingeKind::Single));
    assert!(osab_solver::api::model_to_json(&lib_b).contains("\"type\": \"single\""));
}

#[test]
fn capacity_only_entries_change_nothing_n1b() {
    let base_val = wall_model();
    let base = Model::from_json(&base_val.to_string()).unwrap();
    let mut with_cap = base.to_library_form();
    with_cap
        .hinge_properties
        .push(osab_solver::model::HingeProperty {
            id: Id::from("V2CAP"),
            kind: Some(HingeKind::Single),
            behaviour: osab_solver::model::HingeBehaviour::Capacity,
            direction: osab_solver::model::HingeDirection::V2,
            capacity: Some(osab_solver::model::RuleValue::Typed(1200.0)),
            ..Default::default()
        });
    with_cap.areas[0].hinges = vec![
        osab_solver::model::AreaHinge {
            property: Id::from("W250/fibers"),
            at: None,
        },
        osab_solver::model::AreaHinge {
            property: Id::from("V2CAP"),
            at: None,
        },
    ];
    let with_cap_reloaded = Model::from_json(&osab_solver::api::model_to_json(&with_cap)).unwrap();
    let r_base = analyze(&base).unwrap();
    let r_cap = analyze(&with_cap_reloaded).unwrap();
    assert_eq!(r_base.to_json(), r_cap.to_json());
    assert_eq!(
        osab_solver::api::model_to_json(&with_cap_reloaded.without_capacity_hinges()),
        osab_solver::api::model_to_json(&{
            let mut m = base.to_library_form();
            m.areas[0].hinges = vec![osab_solver::model::AreaHinge {
                property: Id::from("W250/fibers"),
                at: None,
            }];
            m
        })
    );
}

#[test]
fn thickness_mismatch_emits_run_note() {
    let mut m = wall_model();
    m["area_sections"][0]
        .as_object_mut()
        .unwrap()
        .remove("wall_reinforcement");
    m["hinge_properties"] = json!([{
        "id": "FW_TYPED", "type": "fiber-wall", "layout": "even",
        "thickness": 0.30, "vertical": 0.01, "concrete": "C", "steel": "S"
    }]);
    m["areas"][0]["hinges"] = json!([{"property": "FW_TYPED"}]);
    let model = Model::from_json(&m.to_string()).unwrap();
    let res = analyze(&model).unwrap();
    assert!(
        res.notes
            .iter()
            .any(|n| n.contains("differs from shell thickness") && n.contains("A1")),
        "expected a thickness note, got: {:?}",
        res.notes
    );

    // Within 1% (0.252 vs 0.25 -> 0.8%) emits no note.
    m["hinge_properties"][0]["thickness"] = json!(0.252);
    let model_ok = Model::from_json(&m.to_string()).unwrap();
    let res_ok = analyze(&model_ok).unwrap();
    assert!(
        !res_ok
            .notes
            .iter()
            .any(|n| n.contains("differs from shell thickness")),
        "unexpected thickness note: {:?}",
        res_ok.notes
    );
}

#[test]
fn capacity_only_property_horizontal_only_passes_and_without_horizontal_is_refused() {
    let mut m = wall_model();
    m["hinge_properties"] = json!([{
        "id": "WH",
        "type": "single",
        "behaviour": "capacity",
        "direction": "V2",
        "horizontal": 0.0025
    }]);
    let ok_model = Model::from_json(&m.to_string()).unwrap();
    assert_eq!(ok_model.hinge_properties[0].horizontal, Some(0.0025));
    assert!(ok_model.hinge_properties[0].capacity.is_none());

    // Out-of-range horizontal ratio without capacity is still refused by name.
    m["hinge_properties"][0]["horizontal"] = json!(1.0);
    let err_h = Model::from_json(&m.to_string()).unwrap_err().to_string();
    assert!(
        err_h.contains("horizontal steel ratio must be in [0, 1)"),
        "{err_h}"
    );

    // Capacity-only property without capacity and without horizontal stays refused by name.
    m["hinge_properties"] = json!([{
        "id": "WH",
        "type": "single",
        "behaviour": "capacity",
        "direction": "V2"
    }]);
    let err = Model::from_json(&m.to_string()).unwrap_err().to_string();
    assert!(
        err.contains("capacity-only hinge needs \"capacity\""),
        "{err}"
    );
}
