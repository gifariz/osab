//! The settled a5 fields: a nonlinear direct history's `factor`,
//! `iterations`, `line_search` and `on_no_balance`, a nonlinear static case's `tolerance` and `iterations`, and
//! `"hysteresis": "isotropic"` on hinge properties and plastic link laws. Read and written as given, refused by
//! name with the part that builds them, malformed values with their own messages, today's values running to the
//! byte, and the a4 packages unchanged.

use osab_solver::{analyze, Error, Model};
use serde_json::{json, Value};

/// A guided column held at its top by a plastic link, a nonlinear static case G, a modal case, a modal history TH,
/// a linear direct history LIN and a nonlinear direct history NL that yields the link; a hinge property on the
/// column.
fn model() -> Value {
    json!({
        "version": 5,
        "materials": [{"id": "C", "E": 25_000_000.0, "nu": 0.2, "weight": 0.0}],
        "sections": [{"id": "S", "A": 0.04, "I22": 1e-4, "I33": 1e-4, "J": 1e-4}],
        "nodes": [
            {"id": "base", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "roof", "x": 0.0, "y": 0.0, "z": 4.0},
            {"id": "anchor", "x": -1.0, "y": 0.0, "z": 4.0}
        ],
        "frames": [{"id": "col", "type": "frame", "nodes": ["base", "roof"], "material": "C", "section": "S",
                    "hinges": [{"property": "B1", "at": 0.0}]}],
        "hinge_properties": [{"id": "B1", "direction": "M3", "points": [[0.0, 50.0], [0.02, 55.0]],
                              "hysteresis": "takeda"}],
        "link_properties": [{"id": "LP", "stiffness": {"U1": 100.0}, "nonlinear": {"U1": {
            "law": "plastic", "hysteresis": "kinematic",
            "points": [[-1.0, -9.0], [-0.05, -5.0], [0.0, 0.0], [0.05, 5.0], [1.0, 9.0]]}}}],
        "links": [{"id": "L1", "type": "linear", "nodes": ["anchor", "roof"], "property": "LP"}],
        "supports": [
            {"node": "base", "fix": "fixed"},
            {"node": "anchor", "fix": "fixed"},
            {"node": "roof", "fix": ["uy", "uz", "rx", "ry", "rz"]}
        ],
        "masses": [{"node": "roof", "ux": 1.0}],
        "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
        "load_patterns": [{"id": "PUSH", "node_loads": [{"node": "roof", "fx": 1.0}]}],
        "load_cases": [{"id": "G", "loads": [{"pattern": "PUSH"}], "nonlinear": {}}],
        "modal": {"id": "Modal", "modes": 1},
        "time_functions": [{"id": "SIN", "sine": {"period": 0.5, "cycles": 3}}],
        "history_cases": [
            {"id": "TH", "type": "modal", "loads": [{"dir": "X", "function": "SIN"}],
             "steps": {"count": 10, "dt": 0.05}},
            {"id": "LIN", "type": "direct", "loads": [{"dir": "X", "function": "SIN"}],
             "steps": {"count": 10, "dt": 0.05}},
            {"id": "NL", "type": "direct", "nonlinear": true, "loads": [{"dir": "X", "function": "SIN", "scale": 40.0}],
             "steps": {"count": 80, "dt": 0.025}}
        ]
    })
}

/// The index of history case NL in [`model`].
const NL: usize = 2;

/// All four history controls together.
fn settled_history() -> Value {
    json!({
        "factor": "kept",
        "iterations": {"newton": 40, "stall": 4},
        "line_search": {"trials": 20, "tolerance": 0.1},
        "on_no_balance": {"action": "carry", "limit": 0.01, "in_a_row": 20}
    })
}

fn with(mut m: Value, edit: impl FnOnce(&mut Value)) -> Value {
    edit(&mut m);
    m
}

/// Read without the checks (as the app opens a file), then written.
fn read_and_written(m: &Value) -> Value {
    let model: Model = serde_json::from_str(&m.to_string()).unwrap();
    serde_json::to_value(&model).unwrap()
}

/// The first message reading and checking gives.
fn refused(m: &Value) -> String {
    match Model::from_json(&m.to_string()) {
        Err(Error::Invalid(message)) => message,
        Err(other) => other.to_string(),
        Ok(_) => panic!("expected the model to be refused: {m}"),
    }
}

#[test]
fn direct_substep_bounds_default_to_seven_halvings() {
    for (settings, expected) in [
        (Value::Null, (0.025 / 128.0, 0.025)),
        (json!({"max": 0.01}), (0.01 / 128.0, 0.01)),
        (json!({"max": 0.01, "min": 1e-8}), (1e-8, 0.01)),
        (json!({"min": 0.025}), (0.025, 0.025)),
    ] {
        let m = with(model(), |m| m["history_cases"][NL]["substeps"] = settings);
        assert_eq!(
            Model::from_json(&m.to_string()).unwrap().history_cases[NL].substep_bounds(),
            expected
        );
    }
}

#[test]
fn constant_iterations_are_for_static_cases_only() {
    for (idx, id, factor) in [
        (1, "LIN", None),
        (NL, "NL", None),
        (NL, "NL", Some("exact")),
        (NL, "NL", Some("kept")),
    ] {
        for value in [json!(10), json!(0), json!("off"), json!("never")] {
            let m = with(model(), |m| {
                m["history_cases"][idx]["factor"] = json!(factor);
                m["history_cases"][idx]["iterations"] = json!({"constant": value});
            });
            assert_eq!(refused(&m), format!("history case {id}: iterations.constant is for static cases. A history decides for itself when to make a new matrix"));
        }
    }
}

#[test]
fn only_history_stall_takes_off_and_search_tolerance_off_is_refused() {
    for (group, key) in [
        ("iterations", "stall"),
        ("line_search", "tolerance"),
        ("iterations", "newton"),
        ("line_search", "trials"),
    ] {
        for word in ["off", "never"] {
            let m = with(model(), |m| {
                m["history_cases"][NL][group][key] = json!(word)
            });
            if word == "off" && key == "stall" {
                Model::from_json(&m.to_string()).unwrap();
                assert_eq!(read_and_written(&m)["history_cases"][NL][group][key], word);
            } else if word == "off" && key == "tolerance" {
                let msg = refused(&m);
                assert!(
                    msg.contains("line_search.tolerance cannot be \"off\"")
                        && msg.contains("work line search"),
                    "{msg}"
                );
            } else {
                let msg = refused(&m);
                assert!(
                    msg.contains(&format!("{group}.{key} must be")) && msg.contains("number"),
                    "{msg}"
                );
            }
        }
    }
    let m = with(model(), |m| {
        m["load_cases"][0]["nonlinear"]["iterations"]["stall"] = json!("off")
    });
    assert!(refused(&m).contains("nonlinear.iterations.stall must be a whole number"));
    // Neither a whole number nor a word: the reader's own message says what the fields take.
    let m = with(model(), |m| {
        m["history_cases"][NL]["iterations"]["stall"] = json!(1.5)
    });
    let msg = refused(&m);
    assert!(
        msg.contains("stall") && msg.contains("a whole number"),
        "{msg}"
    );
}

#[test]
fn each_field_reads_and_writes_as_given() {
    let base = model();
    let written = read_and_written(&base);
    for key in ["factor", "iterations", "line_search", "on_no_balance"] {
        assert!(written["history_cases"][NL].get(key).is_none(), "{key}");
    }
    assert_eq!(written["load_cases"][0]["nonlinear"], json!({}));

    let history = with(base.clone(), |m| {
        for (k, v) in settled_history().as_object().unwrap() {
            m["history_cases"][NL][k] = v.clone();
        }
    });
    assert_eq!(
        read_and_written(&history)["history_cases"][NL],
        history["history_cases"][NL]
    );
    let today = with(base.clone(), |m| {
        m["history_cases"][NL]["factor"] = json!("exact");
        m["history_cases"][NL]["on_no_balance"] = json!("stop");
    });
    let model = Model::from_json(&today.to_string()).unwrap();
    assert_eq!(
        serde_json::to_value(&model).unwrap()["history_cases"][NL],
        today["history_cases"][NL]
    );

    let fields =
        json!({"tolerance": 1e-4, "iterations": {"constant": 10, "newton": 40, "stall": 4}});
    let fixed = with(base.clone(), |m| {
        m["load_cases"][0]["nonlinear"] = fields.clone()
    });
    assert_eq!(
        read_and_written(&fixed)["load_cases"][0]["nonlinear"],
        fields
    );

    // "isotropic" is now built (part F4) and round-trips on both hinge properties and plastic link laws;
    // it is still refused on non-plastic link laws (gap, hook, multilinear).
    for rule in ["kinematic", "isotropic", "takeda"] {
        let m = with(base.clone(), |m| {
            m["hinge_properties"][0]["hysteresis"] = json!(rule);
            m["link_properties"][0]["nonlinear"]["U1"]["hysteresis"] = json!(rule);
        });
        let written = read_and_written(&m);
        assert_eq!(written["hinge_properties"], m["hinge_properties"]);
        assert_eq!(written["link_properties"], m["link_properties"]);
        Model::from_json(&m.to_string()).unwrap();
    }
    for non_plastic in ["gap", "hook", "multilinear"] {
        let m = with(base.clone(), |m| {
            m["link_properties"][0]["nonlinear"]["U1"] = if non_plastic == "multilinear" {
                json!({
                    "law": non_plastic,
                    "hysteresis": "isotropic",
                    "points": [[-1.0, -9.0], [0.0, 0.0], [1.0, 9.0]]
                })
            } else {
                json!({
                    "law": non_plastic,
                    "hysteresis": "isotropic",
                    "stiffness": 100.0,
                    "opening": 0.0
                })
            };
        });
        let msg = refused(&m);
        assert!(msg.contains("only a plastic law has one"), "{msg}");
    }
    let unknown = with(base, |m| {
        m["hinge_properties"][0]["hysteresis"] = json!("degrading")
    });
    let e = serde_json::from_str::<Model>(&unknown.to_string()).unwrap_err();
    assert!(
        e.to_string().starts_with(
            "unknown variant `degrading`, expected one of `kinematic`, `isotropic`, `takeda`, `pivot`"
        ),
        "{e}"
    );
}

#[test]
fn each_field_not_built_is_refused_with_its_case_and_part() {
    // Built in part C3: iterations.newton and .stall, line_search.trials, empty objects (today's values).
    for (field, value) in [
        ("iterations", json!({"newton": 40, "stall": 4})),
        ("iterations", json!({})),
        ("line_search", json!({"trials": 20})),
        ("line_search", json!({"trials": 20, "tolerance": 0.1})),
        ("line_search", json!({"tolerance": 0.1})),
        ("line_search", json!({})),
    ] {
        Model::from_json(&with(model(), |m| m["history_cases"][NL][field] = value).to_string())
            .unwrap();
    }
    // Built in part C7.
    Model::from_json(
        &with(model(), |m| {
            m["history_cases"][NL]["on_no_balance"] =
                json!({"action": "carry", "limit": 0.01, "in_a_row": 20})
        })
        .to_string(),
    )
    .unwrap();
    Model::from_json(
        &with(model(), |m| {
            for (k, v) in settled_history().as_object().unwrap() {
                m["history_cases"][NL][k] = v.clone();
            }
        })
        .to_string(),
    )
    .unwrap();
    // Built in part C3 (tolerance) and part C2 (iterations).
    for (field, value) in [
        ("tolerance", json!(1e-4)),
        (
            "iterations",
            json!({"constant": 10, "newton": 40, "stall": 4}),
        ),
        ("iterations", json!({})),
    ] {
        Model::from_json(
            &with(model(), |m| m["load_cases"][0]["nonlinear"][field] = value).to_string(),
        )
        .unwrap();
    }
}

#[test]
fn each_malformed_value_has_its_own_message() {
    let on = |case: usize, field: &str, value: Value| {
        refused(&with(model(), |m| m["history_cases"][case][field] = value))
    };
    let history = |field: &str, value: Value| on(NL, field, value);
    for (field, value, message) in [
        (
            "iterations",
            json!({"newton": 0}),
            "iterations.newton must be 1 or more",
        ),
        (
            "iterations",
            json!({"stall": -2}),
            "iterations.stall must be 1 or more",
        ),
        (
            "iterations",
            json!({"newton": 40, "tries": 3}),
            "unknown field tries in iterations",
        ),
        (
            "line_search",
            json!({"trials": 0}),
            "line_search.trials must be 1 or more",
        ),
        (
            "line_search",
            json!({"trials": -1}),
            "line_search.trials must be 1 or more",
        ),
        (
            "line_search",
            json!({"tolerance": 0.0}),
            "line_search.tolerance must be above 0 and below 1",
        ),
        (
            "line_search",
            json!({"tolerance": 1.0}),
            "line_search.tolerance must be above 0 and below 1",
        ),
        (
            "line_search",
            json!({"trials": 20, "steps": 3}),
            "unknown field steps in line_search",
        ),
        (
            "on_no_balance",
            json!({"action": "carry", "limit": 0.0, "in_a_row": 20}),
            "on_no_balance.limit must be above 0",
        ),
        (
            "on_no_balance",
            json!({"action": "carry", "limit": 0.01, "in_a_row": 0}),
            "on_no_balance.in_a_row must be 1 or more",
        ),
        (
            "on_no_balance",
            json!({"action": "carry", "limit": 0.01, "in_a_row": 20, "after": 1}),
            "unknown field after in on_no_balance",
        ),
    ] {
        assert_eq!(history(field, value), format!("history case NL: {message}"));
    }
    // Shapes the reading refuses: one form of "stop" (the word), "carry" only as its object, a factor's words.
    let shape = "on_no_balance is \"stop\" or {\"action\": \"carry\", \"limit\": a number, \"in_a_row\": a whole number}";
    for value in [
        json!({"action": "stop"}),
        json!("carry"),
        json!("go on"),
        json!({"action": "carry", "limit": 0.01}),
        json!(true),
    ] {
        let message = history("on_no_balance", value.clone());
        assert!(message.contains(shape), "{value}: {message}");
    }
    assert!(history("factor", json!("auto"))
        .contains("unknown variant `auto`, expected `exact` or `kept`"));
    // Only on a nonlinear direct history.
    for (field, value) in [
        ("factor", json!("exact")),
        ("iterations", json!({"newton": 40})),
        ("line_search", json!({"trials": 20})),
        ("on_no_balance", json!("stop")),
    ] {
        assert_eq!(
            on(0, field, value.clone()),
            format!("history case TH: {field} is for a history by direct integration, not for a modal history")
        );
        assert_eq!(
            on(1, field, value),
            format!(
                "history case LIN: {field} requires a nonlinear direct history (nonlinear: true)"
            )
        );
    }

    let fixed = |field: &str, value: Value| {
        refused(&with(model(), |m| {
            m["load_cases"][0]["nonlinear"][field] = value
        }))
    };
    for (field, value, message) in [
        (
            "tolerance",
            json!(0.0),
            "nonlinear.tolerance must be above 0",
        ),
        (
            "tolerance",
            json!(-1e-4),
            "nonlinear.tolerance must be above 0",
        ),
        (
            "iterations",
            json!({"newton": 0}),
            "nonlinear.iterations.newton must be 1 or more",
        ),
        (
            "iterations",
            json!({"stall": -4}),
            "nonlinear.iterations.stall must be 1 or more",
        ),
        (
            "iterations",
            json!({"newton": 40, "xyz": 1}),
            "unknown field xyz in nonlinear.iterations",
        ),
        ("xyz", json!(1), "unknown field xyz in nonlinear"),
        (
            "event_lumping",
            json!(0.01),
            "unknown field event_lumping in nonlinear",
        ),
    ] {
        assert_eq!(fixed(field, value), format!("load case G: {message}"));
    }
}

#[test]
fn exact_and_stop_run_to_the_byte() {
    let base = model();
    let today = with(base.clone(), |m| {
        m["history_cases"][NL]["factor"] = json!("exact");
        m["history_cases"][NL]["on_no_balance"] = json!("stop");
    });
    let run = |m: &Value| {
        let results = analyze(&Model::from_json(&m.to_string()).unwrap()).unwrap();
        serde_json::to_string(&results).unwrap()
    };
    let before = run(&base);
    // The link yields: the history is nonlinear in earnest (hysteretic energy, 4.38 when written).
    assert!(before.contains("history case NL: direct nonlinear ("));
    assert!(before.contains(", hysteretic 4."));
    assert_eq!(run(&today), before);

    // A history that stops when a substep finds no balance (a falling link law): "stop" is that stop.
    let stopping = json!({
        "version": 5,
        "materials": [{"id": "C", "E": 25_000_000.0, "nu": 0.2, "weight": 0.0}],
        "sections": [{"id": "S", "A": 0.04, "I22": 1e-4, "I33": 1e-4, "J": 1e-4}],
        "nodes": [
            {"id": "base", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "roof", "x": 0.0, "y": 0.0, "z": 4.0},
            {"id": "anchor", "x": -1.0, "y": 0.0, "z": 4.0}
        ],
        "frames": [{"id": "col", "type": "frame", "nodes": ["base", "roof"], "material": "C", "section": "S"}],
        "link_properties": [{"id": "LP", "stiffness": {"U1": 100.0}, "nonlinear": {"U1": {
            "law": "multilinear",
            "points": [[-1.0, -100.0], [0.0, 0.0], [0.05, 5.0], [0.10, -200.0], [1.0, -200.0]]}}}],
        "links": [{"id": "L1", "type": "linear", "nodes": ["anchor", "roof"], "property": "LP"}],
        "supports": [
            {"node": "base", "fix": "fixed"},
            {"node": "anchor", "fix": "fixed"},
            {"node": "roof", "fix": ["uy", "uz", "rx", "ry", "rz"]}
        ],
        "masses": [{"node": "roof", "ux": 1.0}],
        "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
        "load_cases": [],
        "time_functions": [{"id": "STEP", "points": [[0.0, 0.0], [1.5, 0.0], [2.0, 35.0], [5.0, 35.0]]}],
        "history_cases": [{"id": "CHATTER", "type": "direct", "nonlinear": true,
            "iterations": {"stall": 4},
            "loads": [{"dir": "X", "function": "STEP", "scale": -1.0}],
            "steps": {"count": 10, "dt": 0.5}, "substeps": {"min": 0.5}}]
    });
    let before = run(&stopping);
    // Given up by the stall rule (part C3) before its 40 Newton iterations.
    assert!(before.contains(" s): stalled after "), "{before}");
    let stop = with(stopping, |m| {
        m["history_cases"][0]["on_no_balance"] = json!("stop");
        m["history_cases"][0]["factor"] = json!("exact");
    });
    assert_eq!(run(&stop), before);
}

#[test]
fn a_static_case_with_tolerance_alone_needs_format_5() {
    // A column with a nonlinear static case only: a format-2 file.
    let m = json!({
        "version": 2,
        "materials": [{"id": "C", "E": 25_000_000.0, "nu": 0.2}],
        "sections": [{"id": "S", "A": 0.04, "I22": 1e-4, "I33": 1e-4, "J": 1e-4}],
        "nodes": [{"id": "base"}, {"id": "roof", "z": 4.0}],
        "frames": [{"id": "col", "type": "frame", "nodes": ["base", "roof"], "material": "C", "section": "S"}],
        "supports": [{"node": "base", "fix": "fixed"}],
        "load_patterns": [{"id": "PUSH", "node_loads": [{"node": "roof", "fx": 1.0}]}],
        "load_cases": [{"id": "G", "loads": [{"pattern": "PUSH"}], "nonlinear": {}}]
    });
    let needed = |m: &Value| {
        serde_json::from_str::<Model>(&m.to_string())
            .unwrap()
            .format_needed()
    };
    assert_eq!(needed(&m), 2);
    Model::from_json(&m.to_string()).unwrap();
    for (field, value) in [
        ("tolerance", json!(1e-4)),
        ("iterations", json!({"newton": 40})),
    ] {
        let fields = with(m.clone(), |m| {
            m["load_cases"][0]["nonlinear"][field] = value
        });
        assert_eq!(needed(&fields), 5, "{field}");
        assert_eq!(
            refused(&fields),
            "load case G (tolerance or iterations): this field needs file format 5, but the file says file \
             format 2: set \"version\": 5"
        );
    }
    // An unknown field is no format field: refused as unknown, whatever the version.
    let stray = with(m, |m| m["load_cases"][0]["nonlinear"]["xyz"] = json!(1));
    assert_eq!(needed(&stray), 2);
    assert_eq!(
        refused(&stray),
        "load case G: unknown field xyz in nonlinear"
    );
}
