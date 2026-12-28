//! The pushover fields of file format 3: the multilinear elastic link
//! law, a nonlinear static case's displacement control and its saved steps. Read and written as given, the
//! format rule, the checks and their messages; gap and hook laws written as before.

use osab_solver::model::ControlKind;
use osab_solver::model::{CASE_SET_FORMAT, NONLINEAR_FORMAT};
use osab_solver::Model;
use serde_json::{json, Value};

/// Two bars and a link in a row, a multilinear law on the link, a monitor on the tip, a gravity-free push.
fn model() -> Value {
    json!({
        "version": 3,
        "materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "R", "A": 0.01, "I22": 1e-5, "I33": 2e-5, "J": 1e-5}],
        "nodes": [{"id": "A"}, {"id": "B", "x": 1}, {"id": "C", "x": 2}],
        "frames": [{"id": "F", "type": "frame", "nodes": ["A", "B"], "material": "S", "section": "R"}],
        "supports": [{"node": "A", "fix": "fixed"}, {"node": "B", "fix": ["uy", "uz", "rx", "ry", "rz"]},
                     {"node": "C", "fix": ["uy", "uz", "rx", "ry", "rz"]}],
        "links": [{"id": "L", "type": "linear", "nodes": ["B", "C"], "property": "ML"}],
        "link_properties": [{"id": "ML", "stiffness": {"U1": 4000},
            "nonlinear": {"U1": {"law": "multilinear",
                "points": [[-0.04, -70], [-0.01, -15], [0, 0], [0.01, 20], [0.02, 30], [0.04, 60]]}}}],
        "monitors": [{"id": "tip", "joint": "C", "dof": "UX"}, {"id": "base", "base": "FX"}],
        "load_patterns": [{"id": "P", "node_loads": [{"node": "C", "fx": 100}]}],
        "load_cases": [
            {"id": "UP", "loads": [{"pattern": "P"}],
             "nonlinear": {"save": {"min_steps": 16, "max_steps": 60}}},
            {"id": "PUSH", "loads": [{"pattern": "P"}],
             "nonlinear": {"control": {"type": "displacement", "joint": "C", "dof": "UX", "target": 0.03},
                           "save": {"min_steps": 4, "max_steps": 30, "positive_only": true}}},
            {"id": "CONJ", "loads": [{"pattern": "P"}],
             "nonlinear": {"control": {"type": "conjugate", "monitor": "tip", "target": 0.03}}}
        ]
    })
}

/// An edit of a model file.
type Edit = Box<dyn Fn(&mut Value)>;

fn text(e: osab_solver::Error) -> String {
    match e {
        osab_solver::Error::Invalid(m) => m,
        other => other.to_string(),
    }
}

fn read(v: &Value) -> Result<Model, String> {
    Model::from_json(&v.to_string()).map_err(text)
}

/// The first message of the model's checks.
fn invalid(v: &Value) -> String {
    match read(v).and_then(|m| m.validate().map_err(text)) {
        Err(e) => e,
        Ok(()) => panic!("expected the model to be refused: {v}"),
    }
}

#[test]
fn the_fields_read_and_write_as_given() {
    let m = read(&model()).unwrap();
    m.validate().unwrap();
    let law = &m.link_properties[0].nonlinear["U1"];
    assert_eq!(law.points.len(), 6);
    let push = m.load_cases[1].nonlinear.as_ref().unwrap();
    let control = push.control.as_ref().unwrap();
    assert_eq!(control.kind, ControlKind::Displacement);
    assert_eq!(control.target, 0.03);
    let save = push.save.as_ref().unwrap();
    assert_eq!(
        (save.min_steps, save.max_steps, save.positive_only),
        (4, 30, true)
    );
    // A displacement-controlled case without `save` saves the default steps.
    let conj = m.load_cases[2].nonlinear.as_ref().unwrap();
    assert!(conj.has_steps());
    assert_eq!(conj.saving().unwrap().min_steps, 10);
    assert_eq!(conj.saving().unwrap().max_steps, 100);
    // Written back exactly: a multilinear law as law and points, the defaults of `save` kept as given.
    let written = serde_json::to_value(&m).unwrap();
    assert_eq!(
        written["link_properties"][0]["nonlinear"]["U1"],
        json!({"law": "multilinear", "points": [[-0.04, -70.0], [-0.01, -15.0], [0.0, 0.0], [0.01, 20.0], [0.02, 30.0], [0.04, 60.0]]})
    );
    assert_eq!(
        written["load_cases"][2]["nonlinear"],
        json!({"control": {"type": "conjugate", "monitor": "tip", "target": 0.03}})
    );
    assert_eq!(
        written["load_cases"][0]["nonlinear"],
        json!({"save": {"min_steps": 16, "max_steps": 60}})
    );
    assert_eq!(read(&written).unwrap().format_needed(), CASE_SET_FORMAT);
}

#[test]
fn a_gap_is_written_as_before() {
    let mut m = model();
    m["version"] = json!(2);
    m["link_properties"][0]["nonlinear"]["U1"] =
        json!({"law": "gap", "stiffness": 5000, "opening": 0});
    m.as_object_mut().unwrap().remove("monitors");
    m["load_cases"] = json!([{"id": "N", "loads": [{"pattern": "P"}], "nonlinear": {}}]);
    let read = read(&m).unwrap();
    assert_eq!(read.format_needed(), NONLINEAR_FORMAT);
    let text = serde_json::to_string(&read.link_properties[0].nonlinear["U1"]).unwrap();
    assert_eq!(text, r#"{"law":"gap","stiffness":5000.0,"opening":0.0}"#);
    assert_eq!(
        serde_json::to_string(&read.load_cases[0].nonlinear).unwrap(),
        "{}"
    );
}

#[test]
fn each_field_needs_format_3() {
    let base = |m: &mut Value| {
        m["version"] = json!(2);
        m.as_object_mut().unwrap().remove("monitors");
        m["link_properties"][0]["nonlinear"]["U1"] = json!({"law": "hook", "stiffness": 5000});
        m["load_cases"] = json!([{"id": "N", "loads": [{"pattern": "P"}], "nonlinear": {}}]);
    };
    let mut ok = model();
    base(&mut ok);
    assert_eq!(read(&ok).unwrap().format_3_field(), None);
    let cases: [(&str, Edit); 3] = [
        (
            "link property ML (a multilinear elastic law)",
            Box::new(|m| {
                m["link_properties"][0]["nonlinear"]["U1"] =
                    json!({"law": "multilinear", "points": [[0, 0], [1, 1]]})
            }),
        ),
        (
            "load case N (displacement control)",
            Box::new(|m| {
                m["load_cases"][0]["nonlinear"]["control"] =
                    json!({"type": "displacement", "joint": "C", "dof": "UX", "target": 1})
            }),
        ),
        (
            "load case N (saved steps)",
            Box::new(|m| m["load_cases"][0]["nonlinear"]["save"] = json!({})),
        ),
    ];
    for (field, edit) in cases {
        let mut m = ok.clone();
        edit(&mut m);
        let e = read(&m).err().unwrap_or_else(|| panic!("{field}: read"));
        assert!(e.starts_with(field), "{e}");
        m["version"] = json!(3);
        assert_eq!(read(&m).unwrap().format_3_field().as_deref(), Some(field));
    }
}

#[test]
fn the_checks_name_what_is_wrong() {
    let law = |points: Value| {
        let mut m = model();
        m["link_properties"][0]["nonlinear"]["U1"]["points"] = points;
        m
    };
    let what = "link property ML: the U1 multilinear law";
    assert_eq!(
        invalid(&law(json!([[0, 0]]))),
        format!("{what} needs two points or more")
    );
    assert_eq!(
        invalid(&law(json!([[0, 0], [0.01, 20], [0.01, 30]]))),
        format!("{what}: the deformations of its points must increase from one point to the next")
    );
    assert_eq!(
        invalid(&law(json!([[-0.01, -5], [0.01, 20]]))),
        format!("{what} needs a point at (0, 0): no force without deformation")
    );
    let mut m = model();
    m["link_properties"][0]["nonlinear"] =
        json!({"U2": {"law": "multilinear", "points": [[0, 0], [1, 1]]}});
    assert_eq!(
        invalid(&m),
        "link property ML: U2 cannot have a multilinear law: this version takes laws on U1 only"
    );
    let mut m = model();
    m["link_properties"][0]["nonlinear"]["U1"] =
        json!({"law": "gap", "stiffness": 1, "points": [[0, 0], [1, 1]]});
    assert_eq!(
        invalid(&m),
        "link property ML: the U1 law has points: only a multilinear law has them"
    );

    let control = |c: Value| {
        let mut m = model();
        m["load_cases"][1]["nonlinear"]["control"] = c;
        m
    };
    let what = "load case PUSH: its displacement control";
    assert_eq!(
        invalid(&control(
            json!({"type": "displacement", "joint": "X", "dof": "UX", "target": 1})
        )),
        format!("{what}: unknown joint X")
    );
    assert_eq!(
        invalid(&control(
            json!({"type": "displacement", "monitor": "M", "target": 1})
        )),
        format!("{what}: unknown monitor M")
    );
    assert_eq!(
        invalid(&control(json!({"type": "displacement", "monitor": "base", "target": 1}))),
        format!(
            "{what}: monitor base is not a displacement (a joint's, or a sum of joint displacements times factors)"
        )
    );
    assert_eq!(
        invalid(&control(
            json!({"type": "displacement", "joint": "C", "target": 1})
        )),
        format!("{what}: give a joint and its dof, or a monitor")
    );
    assert_eq!(
        invalid(&control(json!({"type": "displacement", "joint": "C", "dof": "UX", "target": 0}))),
        format!(
            "{what}: the target must not be 0 (it is the change of the monitored displacement from the case's start)"
        )
    );
    let mut m = model();
    m["load_cases"][1]["nonlinear"]["save"] = json!({"min_steps": 10, "max_steps": 5});
    assert_eq!(
        invalid(&m),
        "load case PUSH: max_steps (5) is below min_steps (10)"
    );
    let mut m = model();
    m["load_cases"][1]["nonlinear"]["save"] = json!({"min_steps": 0});
    assert_eq!(
        invalid(&m),
        "load case PUSH: it must save at least one step (min_steps)"
    );
    // A combination takes a case with steps.
    let mut m = model();
    m["load_combinations"] =
        json!([{"id": "C1", "type": "linear-add", "items": [{"case": "PUSH", "scale": 1}]}]);
    read(&m).unwrap().validate().unwrap();
}
