//! The time fields of file format 3: time functions, ground motions, record
//! sets, history cases, buckling cases and the `mean` combination. Read and written as given, format 3 only when
//! used, the checks and their messages, and the run's refusal until the analysis is built.

use osab_solver::{analyze, Model};
use serde_json::{json, Value};

/// A column with a joint mass, a modal case, two patterns, a nonlinear case, and every time field.
fn model() -> Value {
    json!({
        "version": 3,
        "materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "R", "A": 0.01, "I22": 1e-5, "I33": 2e-5, "J": 1e-5}],
        "nodes": [{"id": "1"}, {"id": "2", "z": 3}],
        "frames": [{"id": "C", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "R"}],
        "supports": [{"node": "1", "fix": "fixed"}],
        "masses": [{"node": "2", "ux": 2, "uy": 2}],
        "load_patterns": [
            {"id": "DEAD", "type": "dead", "node_loads": [{"node": "2", "fz": -10}]},
            {"id": "PUSH", "node_loads": [{"node": "2", "fx": 1}]}
        ],
        "load_cases": [
            {"id": "G", "loads": [{"pattern": "DEAD"}], "nonlinear": {}},
            {"id": "W", "loads": [{"pattern": "PUSH"}]}
        ],
        "modal": {"id": "Modal", "modes": 2},
        "monitors": [{"id": "roof", "joint": "2", "dof": "UX"}],
        "spectrum_functions": [{"id": "MCE", "points": [[0, 1], [10, 1]]}],
        "time_functions": [
            {"id": "H1", "dt": 0.01, "values": [0.0, 0.1, -0.2]},
            {"id": "H2", "points": [[0.0, 0.0], [0.5, 1.0], [0.5, 0.5], [1.0, 0.0]]},
            {"id": "H3", "file": "records/H3.txt", "skip": 4, "columns": "values", "dt": 0.01}
        ],
        "ground_motions": [{"id": "GM1", "h1": "H1", "h2": "H3", "unit": 9.80665, "scale": 1.83}],
        "record_sets": [{"id": "SET", "motions": ["GM1"], "target": {"function": "MCE", "scale": 9.80665},
            "periods": [0.4, 7.2], "mean": "M"}],
        "history_cases": [
            {"id": "TH1", "type": "modal", "loads": [{"motion": "GM1", "angle": 30.0}],
             "steps": {"count": 100, "dt": 0.01}},
            {"id": "TH2", "type": "modal", "modal": "Modal",
             "loads": [{"dir": "X", "function": "H2", "scale": 9.80665, "arrival": 0.2, "time_factor": 1.5},
                       {"pattern": "PUSH", "function": "H1"}],
             "steps": {"count": 50, "dt": 0.02}, "start": "periodic",
             "damping": {"modal": {"proportional": {"periods": [0.24, 1.8], "ratios": [0.065, 0.03]},
                                   "overrides": [{"mode": 2, "ratio": 0.12}]}},
             "output": {"snapshots": {"at_peak_of": ["roof"], "times": [0.5]}}}
        ],
        "buckling_cases": [{"id": "BK", "loads": [{"pattern": "DEAD", "scale": 1.0}], "modes": 6, "stiffness_from": "G"}],
        "load_combinations": [
            {"id": "M", "type": "mean", "of": "peaks",
             "items": [{"case": "TH1", "scale": 1}, {"case": "TH2", "scale": 1}]}
        ]
    })
}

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
    match read(v) {
        Err(e) => e,
        Ok(_) => panic!("expected the model to be refused: {v}"),
    }
}

#[test]
fn the_fields_read_and_write_as_given() {
    let m = read(&model()).unwrap();
    assert_eq!(m.time_functions.len(), 3);
    assert_eq!(
        m.history_cases[1]
            .damping
            .as_ref()
            .unwrap()
            .modal
            .as_ref()
            .unwrap()
            .overrides[0]
            .mode,
        2
    );
    let written: Value = serde_json::from_str(&osab_solver::api::model_to_json(&m)).unwrap();
    // As given (the record set's defaults are written: below).
    for key in [
        "time_functions",
        "ground_motions",
        "history_cases",
        "buckling_cases",
    ] {
        assert_eq!(written[key], model()[key], "{key}");
    }
    // Defaults are written as given: a record set's defaults appear, a motion's unit 1 and scale 1 do not.
    assert_eq!(
        written["record_sets"][0]["spectrum"],
        json!("maximum-direction")
    );
    assert_eq!(written["record_sets"][0]["ratio"], json!(0.9));
    assert_eq!(written["record_sets"][0]["damping"], json!(0.05));
    assert_eq!(written["buckling_cases"][0]["modes"], json!(6));
    assert_eq!(written["load_combinations"][0]["of"], json!("peaks"));
    let mut b = model();
    b["ground_motions"][0]["unit"] = json!(1);
    b["ground_motions"][0]["scale"] = json!(1);
    let w: Value =
        serde_json::from_str(&osab_solver::api::model_to_json(&read(&b).unwrap())).unwrap();
    assert_eq!(
        w["ground_motions"][0],
        json!({"id": "GM1", "h1": "H1", "h2": "H3"})
    );
}

#[test]
fn each_list_needs_format_3() {
    let full = model();
    for (key, field) in [
        ("time_functions", "time_functions"),
        ("ground_motions", "ground_motions"),
        ("record_sets", "record_sets"),
        ("history_cases", "history_cases"),
        ("buckling_cases", "buckling_cases"),
    ] {
        // Only that list (with what it needs) in a model of format 2: refused, naming it.
        let mut m: Value = full.clone();
        m["version"] = json!(2);
        let o = m.as_object_mut().unwrap();
        o.remove("monitors");
        o.remove("load_combinations");
        let keep = |k: &str| match key {
            "time_functions" => k == "time_functions",
            "ground_motions" => k == "time_functions" || k == "ground_motions",
            "record_sets" => k == "time_functions" || k == "ground_motions" || k == "record_sets",
            "history_cases" => {
                k == "time_functions" || k == "ground_motions" || k == "history_cases"
            }
            _ => k == key,
        };
        for k in [
            "time_functions",
            "ground_motions",
            "record_sets",
            "history_cases",
            "buckling_cases",
        ] {
            if !keep(k) {
                o.remove(k);
            }
        }
        if key == "record_sets" {
            o["record_sets"][0].as_object_mut().unwrap().remove("mean");
        }
        if key == "history_cases" {
            // TH2 names the monitor removed above.
            o["history_cases"][1]
                .as_object_mut()
                .unwrap()
                .remove("output");
        }
        let e = invalid(&m);
        // The first list kept, in format_3_field's order, is named.
        let first = [
            "time_functions",
            "ground_motions",
            "record_sets",
            "history_cases",
            "buckling_cases",
        ]
        .into_iter()
        .find(|k| keep(k))
        .unwrap();
        assert!(e.starts_with(first), "{key}: {e}");
        let _ = field;
        assert!(e.contains("needs file format 3"), "{key}: {e}");
        m["version"] = json!(3);
        read(&m).unwrap();
    }
    // A mean alone.
    let mut m = full.clone();
    m["load_combinations"] = json!([{"id": "M2", "type": "mean", "of": "extremes",
        "items": [{"case": "W", "scale": 1}]}]);
    let o = m.as_object_mut().unwrap();
    for k in [
        "time_functions",
        "ground_motions",
        "record_sets",
        "history_cases",
        "buckling_cases",
        "monitors",
    ] {
        o.remove(k);
    }
    m["version"] = json!(2);
    assert!(invalid(&m).starts_with("load combination M2 (a mean)"));
}

#[test]
fn an_old_model_is_written_without_any_time_field() {
    let mut m = model();
    let o = m.as_object_mut().unwrap();
    for k in [
        "time_functions",
        "ground_motions",
        "record_sets",
        "history_cases",
        "buckling_cases",
    ] {
        o.remove(k);
    }
    m["load_combinations"] =
        json!([{"id": "C", "type": "linear-add", "items": [{"case": "W", "scale": 1}]}]);
    let written = osab_solver::api::model_to_json(&read(&m).unwrap());
    for key in [
        "time_functions",
        "ground_motions",
        "record_sets",
        "history_cases",
        "buckling_cases",
        "\"of\"",
    ] {
        assert!(!written.contains(key), "{key}");
    }
}

#[test]
fn the_checks_name_what_is_wrong() {
    let case = |f: &dyn Fn(&mut Value)| {
        let mut m = model();
        f(&mut m);
        invalid(&m)
    };
    assert_eq!(
        case(&|m| m["time_functions"][0]["points"] = json!([[0, 0]])),
        "time function H1: give one of values (at equal steps), points (time, value), a file or a sine wave"
    );
    // A sine wave: alone, and its numbers in range.
    assert_eq!(
        case(&|m| m["time_functions"][0]["sine"] = json!({ "period": 0.5 })),
        "time function H1: give one of values (at equal steps), points (time, value), a file or a sine wave"
    );
    let sine =
        |s: Value| case(&|m| m["time_functions"][0] = json!({ "id": "H1", "sine": s.clone() }));
    assert_eq!(
        sine(json!({ "period": 0 })),
        "time function H1: a sine wave's period and cycles are above 0"
    );
    assert_eq!(
        sine(json!({ "steps_per_cycle": 6 })),
        "time function H1: a sine wave has 8 steps per cycle or more"
    );
    assert_eq!(
        sine(json!({ "ramp_cycles": -1 })),
        "time function H1: a sine wave's amplitude, phase and start are numbers and its ramp cycles 0 or more"
    );
    assert_eq!(
        case(&|m| m["time_functions"][0]
            .as_object_mut()
            .unwrap()
            .remove("dt")
            .map(|_| ())
            .unwrap()),
        "time function H1: values at equal steps need dt above 0"
    );
    assert_eq!(
        case(&|m| m["time_functions"][1]["points"] = json!([[0, 0], [1, 1], [0.5, 0]])),
        "time function H2: the times of its points never go back (a jump: two points at one time)"
    );
    assert_eq!(
        case(&|m| m["time_functions"][2]["file"] = json!("C:/records/H3.txt")),
        "time function H3: its file is a path relative to the model's folder, with forward slashes"
    );
    assert_eq!(
        case(&|m| m["time_functions"][2]
            .as_object_mut()
            .unwrap()
            .remove("columns")
            .map(|_| ())
            .unwrap()),
        "time function H3: a record file needs its columns: \"values\" or \"time-value\""
    );
    assert_eq!(
        case(&|m| m["ground_motions"][0]["h2"] = json!("NONE")),
        "ground motion GM1: unknown time function NONE"
    );
    assert_eq!(
        case(&|m| m["buckling_cases"][0]["id"] = json!("W")),
        "buckling case W: a load case, combination, modal or spectrum case has the same name"
    );
    assert_eq!(
        case(&|m| m["history_cases"][0]["continue_from"] = json!("G")),
        "history case TH1: continue_from is for a history by direct integration, not for a modal history"
    );
    assert_eq!(
        case(&|m| m["history_cases"][0]["integratoin"] = json!("x")),
        "history case TH1: unknown field integratoin"
    );
    assert_eq!(
        case(&|m| m["history_cases"][0]["loads"][0]["function"] = json!("H1")),
        "history case TH1: a ground motion load takes its functions from the motion (no function)"
    );
    assert_eq!(
        case(&|m| m["history_cases"][1]["loads"][1]["dir"] = json!("X")),
        "history case TH2: each load is one of a ground motion (motion), an acceleration (dir) or a load pattern (pattern)"
    );
    assert_eq!(
        case(&|m| m["history_cases"][1]["damping"]["modal"]["ratio"] = json!(0.05)),
        "history case TH2: modal damping is exactly one of ratio, by_period, by_frequency or proportional"
    );
    assert_eq!(
        case(&|m| m["history_cases"][1]["damping"]["rayleigh"] = json!({})),
        "history case TH2: damping rayleigh is not for a modal history (by mode: \"modal\")"
    );
    assert_eq!(
        case(&|m| m["history_cases"][1]["output"]["envelopes"] = json!(["frames"])),
        "history case TH2: output envelopes and histories are for a history by direct integration, not for a modal history"
    );
    assert_eq!(
        case(&|m| m["history_cases"][1]["steps"]["dt"] = json!(0)),
        "history case TH2: its steps need a count of 1 or more and a step above 0"
    );
    assert_eq!(
        case(&|m| m["buckling_cases"][0]["stiffness_from"] = json!("W")),
        "buckling case BK: stiffness_from names W, which is not a nonlinear static case"
    );
    assert_eq!(
        case(&|m| m["load_combinations"][0].as_object_mut().unwrap().remove("of").map(|_| ()).unwrap()),
        "load combination M: a mean needs \"of\": \"peaks\" (each part's peak size) or \"extremes\" (the maxima and the minima apart)"
    );
    assert_eq!(
        case(&|m| m["load_combinations"][0]["type"] = json!("envelope")),
        "load combination M: \"of\" is only for a mean"
    );
    assert_eq!(
        case(&|m| m["record_sets"][0]["periods"] = json!([2, 1])),
        "record set SET: its periods are a range from above 0 to a larger one"
    );
}

#[test]
fn the_run_refuses_no_time_case() {
    // Every time case is analysed since 0.4.0-a3: this model stops only at its record file, which the engine
    // reads (the solver alone does not).
    let m = read(&model()).unwrap();
    let e = text(analyze(&m).unwrap_err());
    assert!(
        !e.contains("not analysed by this development version"),
        "{e}"
    );
    assert!(
        e.ends_with("its record file records/H3.txt was not read (see the notes)"),
        "{e}"
    );
}
