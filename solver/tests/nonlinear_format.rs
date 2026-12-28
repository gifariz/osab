//! The nonlinear fields of file format 2: gap and hook laws on
//! links, one-sided springs, nonlinear static cases (`continue_from`) and `stiffness_from`. The version rule,
//! the checks and their messages, and the run of this version: the cases it does not analyse are left out
//! and named in `failed`, with the combinations that use them; the other cases run as before.

use osab_solver::model::{FIRST_FORMAT, MODEL_FORMAT, NONLINEAR_FORMAT};
use osab_solver::{analyze, Id, Model};
use serde_json::{json, Value};

/// A column on a link to a fixed joint, a joint spring at its top, a linear case, two nonlinear static
/// cases (one continuing the other), a linear case on the second one's stiffness, and two combinations
/// (one using a nonlinear case).
fn model() -> Value {
    json!({
        "version": 2,
        "materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "R", "A": 0.01, "I22": 1e-5, "I33": 2e-5, "J": 1e-5}],
        "nodes": [{"id": "1"}, {"id": "2", "z": 3}, {"id": "3", "z": -1}],
        "frames": [{"id": "C", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "R"}],
        "supports": [{"node": "3", "fix": "fixed"}],
        "links": [{"id": "L", "type": "linear", "nodes": ["3", "1"], "property": "G1"}],
        "link_properties": [{
            "id": "G1",
            "fixed": ["U2", "U3", "R1", "R2", "R3"],
            "stiffness": {"U1": 4000},
            "nonlinear": {"U1": {"law": "gap", "stiffness": 120000, "opening": 0.01}}
        }],
        "springs": [{"node": "2", "ux": 500, "one_sided": {"ux": "compression"}}],
        "load_patterns": [{"id": "DEAD", "type": "dead", "node_loads": [{"node": "2", "fx": 2, "fz": -10}]}],
        "load_cases": [
            {"id": "LIN", "loads": [{"pattern": "DEAD"}]},
            {"id": "NL0", "loads": [{"pattern": "DEAD"}], "nonlinear": {}},
            {"id": "NL1", "loads": [{"pattern": "DEAD", "scale": 0.5}], "nonlinear": {"continue_from": "NL0"}},
            {"id": "W", "loads": [{"pattern": "DEAD"}], "stiffness_from": "NL1"}
        ],
        "load_combinations": [
            {"id": "C1", "type": "linear-add", "items": [{"case": "LIN", "scale": 1}, {"case": "NL0", "scale": 1}]},
            {"id": "C2", "type": "linear-add", "items": [{"case": "LIN", "scale": 1.2}]}
        ]
    })
}

/// The same model without the nonlinear fields and cases (format 1).
fn linear_model() -> Value {
    let mut m = model();
    m.as_object_mut().unwrap().remove("version");
    m["link_properties"][0]
        .as_object_mut()
        .unwrap()
        .remove("nonlinear");
    m["springs"][0].as_object_mut().unwrap().remove("one_sided");
    let cases = m["load_cases"].as_array_mut().unwrap();
    cases.truncate(1);
    m["load_combinations"].as_array_mut().unwrap().remove(0);
    m
}

/// The message of an error without the kind's prefix.
fn text(e: osab_solver::Error) -> String {
    match e {
        osab_solver::Error::Invalid(m) => m,
        other => other.to_string(),
    }
}

fn read(v: &Value) -> Result<Model, String> {
    Model::from_json(&v.to_string()).map_err(text)
}

fn refused(v: &Value) -> String {
    match read(v) {
        Err(e) => e,
        Ok(_) => panic!("expected the model to be refused: {v}"),
    }
}

// ---- The version rule ------------------------------------------------------------------------------------

#[test]
fn format_2_is_needed_only_with_a_nonlinear_field() {
    assert_eq!((FIRST_FORMAT, NONLINEAR_FORMAT, MODEL_FORMAT), (1, 2, 5));
    let linear = read(&linear_model()).unwrap();
    assert_eq!(linear.format_needed(), FIRST_FORMAT);
    assert_eq!(linear.format_2_field(), None);
    // Written back as read: no version added, no new member.
    let text = serde_json::to_string(&linear).unwrap();
    for key in [
        "version",
        "nonlinear",
        "one_sided",
        "stiffness_from",
        "continue_from",
    ] {
        assert!(!text.contains(&format!("\"{key}\"")), "{key} in {text}");
    }
    assert_eq!(read(&model()).unwrap().format_needed(), NONLINEAR_FORMAT);
    // Each field alone needs format 2.
    let base = linear_model();
    let one = |path: &[&str], value: Value| {
        let mut m = base.clone();
        let mut at = &mut m;
        for p in &path[..path.len() - 1] {
            at = match p.parse::<usize>() {
                Ok(i) => &mut at[i],
                Err(_) => &mut at[*p],
            };
        }
        at[path[path.len() - 1]] = value;
        m["version"] = json!(2);
        m
    };
    let line = |m: &mut Value| {
        m["line_spring_props"] = json!([{"id": "SL", "u2": 1000}]);
        m["frames"][0]["line_spring"] = json!("SL");
    };
    let mut lsp = one(&["title"], json!(""));
    line(&mut lsp);
    lsp["line_spring_props"][0]["one_sided"] = json!({"u2": "compression"});
    let mut asp = one(&["title"], json!(""));
    asp["area_spring_props"] =
        json!([{"id": "SOIL", "u3": 20000, "one_sided": {"u3": "compression"}}]);
    for (m, field) in [
        (
            one(
                &["link_properties", "0", "nonlinear"],
                json!({"U1": {"law": "hook", "stiffness": 1}}),
            ),
            "link property G1 (a gap or hook law)",
        ),
        (
            one(&["springs", "0", "one_sided"], json!({"ux": "tension"})),
            "the spring at joint 2 (one-sided)",
        ),
        (lsp, "line spring property SL (one-sided)"),
        (asp, "area spring property SOIL (one-sided)"),
        (
            one(&["load_cases", "0", "nonlinear"], json!({})),
            "load case LIN (a nonlinear static case)",
        ),
    ] {
        let read = read(&m).unwrap();
        assert_eq!(read.format_needed(), NONLINEAR_FORMAT, "{field}");
        assert_eq!(read.format_2_field().as_deref(), Some(field));
        // Written back with the same fields.
        let back: Value = serde_json::from_str(&serde_json::to_string(&read).unwrap()).unwrap();
        assert_eq!(
            read.format_2_field(),
            Model::from_json(&back.to_string())
                .unwrap()
                .format_2_field()
        );
    }
}

#[test]
fn a_nonlinear_field_in_an_older_file_is_refused() {
    for (version, says) in [(Some(1), "file format 1"), (None, "no file format")] {
        let mut m = model();
        match version {
            Some(v) => m["version"] = json!(v),
            None => {
                m.as_object_mut().unwrap().remove("version");
            }
        }
        let err = refused(&m);
        assert_eq!(
            err,
            format!(
                "link property G1 (a gap or hook law): this field needs file format 2, but the file says {says}: set \"version\": 2"
            )
        );
    }
    // A newer file is refused as before.
    let mut m = model();
    m["version"] = json!(MODEL_FORMAT + 1);
    assert!(refused(&m).contains(&format!("newer OSAB (file format {})", MODEL_FORMAT + 1)));
}

// ---- The checks ------------------------------------------------------------------------------------------

/// The model with one change, then its first message.
fn message(change: impl FnOnce(&mut Value)) -> String {
    let mut m = model();
    change(&mut m);
    refused(&m)
}

#[test]
fn link_laws_are_checked() {
    let law = |m: &mut Value, dir: &str, v: Value| {
        m["link_properties"][0]["nonlinear"] = json!({ dir: v });
    };
    assert_eq!(
        message(|m| law(m, "U2", json!({"law": "gap", "stiffness": 1}))),
        "link property G1: U2 cannot have a gap or hook law: this version takes laws on U1 only"
    );
    assert_eq!(
        message(|m| law(m, "U7", json!({"law": "gap", "stiffness": 1}))),
        "link property G1: unknown direction U7 (use U1, U2, U3, R1, R2 or R3)"
    );
    assert_eq!(
        message(|m| {
            m["link_properties"][0]["fixed"] = json!(["U1", "U2", "U3", "R1", "R2", "R3"]);
            m["link_properties"][0]["stiffness"] = json!({});
        }),
        "link property G1: U1 is fixed and has a gap or hook law"
    );
    for k in [0.0, -1.0] {
        assert_eq!(
            message(|m| law(m, "U1", json!({"law": "hook", "stiffness": k}))),
            "link property G1: the U1 law's stiffness must be above 0"
        );
    }
    assert_eq!(
        message(|m| law(
            m,
            "U1",
            json!({"law": "gap", "stiffness": 1, "opening": -0.1})
        )),
        "link property G1: the U1 law's opening must be 0 or more"
    );
    // An unknown law is a reading error that names the laws.
    let err = message(|m| law(m, "U1", json!({"law": "friction", "stiffness": 1})));
    assert!(err.contains("gap") && err.contains("hook"), "{err}");
    // No effective stiffness (0 or missing) is allowed; an opening of 0 too.
    let mut m = model();
    m["link_properties"][0]["stiffness"] = json!({});
    law(&mut m, "U1", json!({"law": "gap", "stiffness": 5}));
    read(&m).unwrap();
}

#[test]
fn one_sided_springs_are_checked() {
    assert_eq!(
        message(|m| m["springs"][0]["one_sided"] = json!({"uy": "compression"})),
        "spring at joint 2: one-sided uy needs a stiffness above 0 in uy"
    );
    assert_eq!(
        message(|m| {
            m["springs"][0]["rz"] = json!(10);
            m["springs"][0]["one_sided"] = json!({"rz": "compression"});
        }),
        "spring at joint 2: rz cannot be one-sided: this version takes one-sided ux, uy and uz"
    );
    assert_eq!(
        message(|m| m["springs"][0]["one_sided"] = json!({"u3": "tension"})),
        "spring at joint 2: one-sided u3 is not a direction of this spring"
    );
    let line = |m: &mut Value, p: Value| {
        m["line_spring_props"] = json!([p]);
        m["frames"][0]["line_spring"] = json!("SL");
    };
    assert_eq!(
        message(|m| line(
            m,
            json!({"id": "SL", "u1": 5, "one_sided": {"u1": "compression"}})
        )),
        "line spring property SL: u1 cannot be one-sided: this version takes one-sided u2 and u3"
    );
    assert_eq!(
        message(|m| line(
            m,
            json!({"id": "SL", "u2": 5, "one_sided": {"u3": "compression"}})
        )),
        "line spring property SL: one-sided u3 needs a stiffness above 0 in u3"
    );
    assert_eq!(
        message(|m| {
            m["area_spring_props"] =
                json!([{"id": "SOIL", "u1": 5, "u3": 5, "one_sided": {"u1": "tension"}}]);
        }),
        "area spring property SOIL: u1 cannot be one-sided: this version takes one-sided u3"
    );
    let err = message(|m| m["springs"][0]["one_sided"] = json!({"ux": "both"}));
    assert!(
        err.contains("compression") && err.contains("tension"),
        "{err}"
    );
}

#[test]
fn nonlinear_cases_are_checked() {
    assert_eq!(
        message(|m| m["load_cases"][2]["nonlinear"]["continue_from"] = json!("X")),
        "load case NL1: continue_from: unknown load case X"
    );
    assert_eq!(
        message(|m| m["load_cases"][2]["nonlinear"]["continue_from"] = json!("LIN")),
        "load case NL1: continue_from names LIN, which is not a nonlinear static case"
    );
    assert_eq!(
        message(|m| m["load_cases"][2]["nonlinear"]["continue_from"] = json!("NL1")),
        "load case NL1: continue_from names NL1, which must be listed before it"
    );
    // Listed after the case that names it.
    assert_eq!(
        message(|m| {
            let cases = m["load_cases"].as_array_mut().unwrap();
            cases.swap(1, 2);
        }),
        "load case NL1: continue_from names NL0, which must be listed before it"
    );
    assert_eq!(
        message(|m| m["load_cases"][3]["stiffness_from"] = json!("LIN")),
        "load case W: stiffness_from names LIN, which is not a nonlinear static case"
    );
    assert_eq!(
        message(|m| m["load_cases"][3]["stiffness_from"] = json!("Q")),
        "load case W: stiffness_from: unknown load case Q"
    );
    assert_eq!(
        message(|m| m["load_cases"][2]["stiffness_from"] = json!("NL0")),
        "load case NL1: a nonlinear static case cannot take its stiffness from another case (stiffness_from); it may continue from one (continue_from)"
    );
    assert_eq!(
        message(|m| m["load_cases"][1]["stiffness_from"] = json!("NL0")),
        "load case NL0: a nonlinear static case cannot take its stiffness from another case (stiffness_from); it may continue from one (continue_from)"
    );
    assert_eq!(
        message(|m| m["load_cases"][1]["cracked"] = json!({})),
        "load case NL0: a nonlinear static case cannot be a cracked case"
    );
    assert_eq!(
        message(|m| {
            m["load_patterns"][0]["node_loads"]
                .as_array_mut()
                .unwrap()
                .push(json!({"node": "2", "fx": 1, "step": 2}));
        }),
        "load case NL0: a nonlinear static case cannot apply the multi-step load pattern DEAD (2 steps)"
    );
}

#[test]
fn the_nonlinear_checks_come_after_the_others() {
    // A model with an older problem and a nonlinear one gives the older message first.
    let err = message(|m| {
        m["load_cases"][2]["nonlinear"]["continue_from"] = json!("X");
        m["frames"][0]["material"] = json!("missing");
    });
    assert_eq!(err, "frame C: unknown material missing");
}

// ---- The run ---------------------------------------------------------------------------------------------

#[test]
fn every_case_of_the_nonlinear_format_is_analysed() {
    let m = read(&model()).unwrap();
    let r = analyze(&m).unwrap();
    assert!(r.failed.is_empty(), "{:?}", r.failed);
    // Nonlinear static cases from zero and continued, a case on one's end tangent, and the combinations.
    let ids: Vec<&str> = r.cases.iter().map(|c| c.id.0.as_str()).collect();
    assert_eq!(ids, ["LIN", "NL0", "NL1", "W", "C1", "C2"]);
    let r: osab_solver::Results = osab_solver::Results {
        cases: r
            .cases
            .into_iter()
            .filter(|c| !["NL0", "NL1", "W", "C1"].contains(&c.id.0.as_str()))
            .collect(),
        ..r
    };
    // The linear cases: exactly the results of the model without the nonlinear fields and cases. One-sided
    // springs and gap links act in them by their linear stiffness.
    let linear = analyze(&read(&linear_model()).unwrap()).unwrap();
    assert!(linear.failed.is_empty());
    for (a, b) in r.cases.iter().zip(&linear.cases) {
        assert_eq!(a.id, b.id);
        for (da, db) in a.displacements.iter().zip(&b.displacements) {
            assert_eq!(
                serde_json::to_string(da).unwrap(),
                serde_json::to_string(db).unwrap()
            );
        }
        assert_eq!(
            serde_json::to_string(&a.reactions).unwrap(),
            serde_json::to_string(&b.reactions).unwrap()
        );
    }
}

#[test]
fn a_case_set_not_to_run_is_not_named_in_failed() {
    let mut v = model();
    v["not_run"] = json!(["NL1", "W"]);
    let r = analyze(&read(&v).unwrap()).unwrap();
    assert!(r.failed.is_empty());
    let ids: Vec<&str> = r.cases.iter().map(|c| c.id.0.as_str()).collect();
    assert_eq!(ids, ["LIN", "NL0", "C1", "C2"]);
}

#[test]
fn a_case_on_an_end_tangent_runs_the_case_it_names() {
    let mut v = model();
    v["load_cases"].as_array_mut().unwrap().remove(0);
    v["load_combinations"] = json!([]);
    // Set not to run, NL1 runs for W (which takes its stiffness from it), and NL0 for NL1 (which continues it).
    v["not_run"] = json!(["NL0", "NL1"]);
    let r = analyze(&read(&v).unwrap()).unwrap();
    let ids: Vec<&str> = r.cases.iter().map(|c| c.id.0.as_str()).collect();
    assert_eq!(ids, ["NL0", "NL1", "W"]);
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("take their stiffness: NL0, NL1")),
        "{:?}",
        r.notes
    );
}

#[test]
fn the_run_model_of_stored_results_leaves_out_the_failed_cases() {
    let m = read(&model()).unwrap();
    let rest = osab_solver::without_failed(&m, &Id::from("NL0"));
    assert_eq!(rest.not_run, [Id::from("NL0")]);
    // The modal case: with the spectrum cases, as before.
    let mut v = model();
    v["modal"] = json!({"id": "MODAL", "modes": 2});
    let m = read(&v).unwrap();
    let rest = osab_solver::without_failed(&m, &Id::from("MODAL"));
    assert_eq!(rest.not_run, [Id::from("MODAL")]);
}

#[test]
fn the_geometry_field_is_kept_and_checked() {
    // Written only when not "none"; read back as given; a format-2 field.
    let mut v = model();
    v["load_cases"][1]["nonlinear"] = json!({"geometry": "p-delta"});
    let m = read(&v).unwrap();
    assert_eq!(
        m.load_cases[1].nonlinear.as_ref().unwrap().geometry,
        osab_solver::model::Geometry::PDelta
    );
    let text: String = osab_solver::api::model_to_json(&m)
        .split_whitespace()
        .collect();
    assert!(text.contains(r#""geometry":"p-delta""#), "{text}");
    let mut none = model();
    none["load_cases"][1]["nonlinear"] = json!({"geometry": "none"});
    let text = osab_solver::api::model_to_json(&read(&none).unwrap());
    assert!(!text.contains("geometry"), "{text}");
    let mut only = linear_model();
    only["version"] = json!(2);
    only["load_cases"].as_array_mut().unwrap().push(
        json!({"id": "N", "loads": [{"pattern": "DEAD"}], "nonlinear": {"geometry": "none"}}),
    );
    assert_eq!(read(&only).unwrap().format_needed(), NONLINEAR_FORMAT);
    // Another value is refused when the file is read.
    let mut bad = model();
    bad["load_cases"][1]["nonlinear"] = json!({"geometry": "other"});
    let err = read(&bad).unwrap_err();
    assert!(
        err.contains("unknown variant `other`, expected one of `none`, `p-delta`, `large`"),
        "{err}"
    );
    // Analysed (step 2h; its rules: tests/nonlinear_static.rs).
    let r = analyze(&m).unwrap();
    assert!(r.failed.iter().all(|f| f.case.0 != "NL0"), "{:?}", r.failed);
    assert!(r.cases.iter().any(|c| c.id.0 == "NL0"));
}
