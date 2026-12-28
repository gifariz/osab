//! What a list of cases not to run leaves alone: history cases always run, so their combinations, the modal case
//! they use and the static case they start from stay; a buckling case set not to run has no results.

use osab_solver::results::Results;
use osab_solver::{analyze, Model};
use serde_json::{json, Value};

/// A column with a lateral mass at its top, two modal cases (the second with one mode only), a modal history on
/// the first, a nonlinear direct history from gravity, a buckling case and a combination with the modal history.
fn model(not_run: &[&str]) -> Value {
    let mut m = json!({
        "version": 5,
        "materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "R", "A": 0.01, "I22": 1e-5, "I33": 2e-5, "J": 1e-5}],
        "nodes": [{"id": "1"}, {"id": "2", "z": 1.5}, {"id": "3", "z": 3}],
        "frames": [
            {"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "R"},
            {"id": "C2", "type": "frame", "nodes": ["2", "3"], "material": "S", "section": "R"}
        ],
        "supports": [{"node": "1", "fix": "fixed"}],
        "masses": [{"node": "3", "ux": 4, "uy": 4}, {"node": "2", "ux": 4, "uy": 4}],
        "load_patterns": [
            {"id": "P", "node_loads": [{"node": "3", "fz": -100}]},
            {"id": "W", "node_loads": [{"node": "3", "fx": 1}]}
        ],
        "load_cases": [
            {"id": "A", "loads": [{"pattern": "W"}]},
            {"id": "B", "loads": [{"pattern": "P"}]},
            {"id": "G", "loads": [{"pattern": "P"}], "nonlinear": {}}
        ],
        "mass_source": {"elements": false},
        "modal_cases": [{"id": "M1", "modes": 4}, {"id": "M2", "modes": 1}],
        "time_functions": [{"id": "F", "points": [[0, 0], [0.1, 1], [0.2, 0]]}],
        "history_cases": [
            {"id": "H", "type": "modal", "loads": [{"pattern": "W", "function": "F"}], "steps": {"count": 20, "dt": 0.02}},
            {"id": "D", "type": "direct", "nonlinear": true, "continue_from": "G",
             "loads": [{"pattern": "W", "function": "F"}], "steps": {"count": 10, "dt": 0.02}}
        ],
        "buckling_cases": [{"id": "BC", "modes": 1, "loads": [{"pattern": "P", "scale": 1}]}],
        "load_combinations": [{"id": "K", "type": "linear-add", "items": [{"case": "A", "scale": 1}, {"case": "H", "scale": 1}]}]
    });
    if !not_run.is_empty() {
        m["not_run"] = json!(not_run);
    }
    m
}

fn run(m: &Value) -> Results {
    analyze(&Model::from_json(&m.to_string()).unwrap()).unwrap()
}

/// The results of case `id`, as text.
fn case(r: &Results, id: &str) -> String {
    let of: Vec<_> = r.cases.iter().filter(|c| c.id.0 == id).collect();
    assert!(!of.is_empty(), "no results of {id}: {:?}", r.notes);
    serde_json::to_string(&of).unwrap()
}

#[test]
fn a_combination_with_a_history_stays_when_another_case_does_not_run() {
    let (all, some) = (run(&model(&[])), run(&model(&["B"])));
    for id in ["A", "H", "D", "K"] {
        assert_eq!(case(&all, id), case(&some, id), "{id}");
    }
    assert!(some.cases.iter().all(|c| c.id.0 != "B"));
    assert!(some
        .notes
        .iter()
        .any(|n| n == "Cases not run (no results): B"));
}

#[test]
fn a_history_runs_the_modal_case_and_the_static_case_it_uses() {
    let (all, some) = (run(&model(&[])), run(&model(&["M1", "G"])));
    for id in ["H", "D", "K"] {
        assert_eq!(case(&all, id), case(&some, id), "{id}");
    }
    let noted = |text: &str| some.notes.iter().any(|n| n.contains(text));
    assert!(noted("the modal case M1 runs anyway for the history cases"));
    assert!(noted(
        "run for the cases that continue them or take their stiffness: G"
    ));

    let mut named = model(&["M1", "G"]);
    named["history_cases"][0]["modal"] = json!("M1");
    assert_eq!(case(&all, "H"), case(&run(&named), "H"));
}

#[test]
fn a_buckling_case_set_not_to_run_has_no_results() {
    assert_eq!(run(&model(&[])).buckling.len(), 1);
    let off = run(&model(&["BC"]));
    assert!(off.buckling.is_empty());
    assert!(off
        .notes
        .iter()
        .any(|n| n == "Cases not run (no results): BC"));
}

#[test]
fn only_a_history_or_only_a_buckling_case_runs() {
    let mut m = model(&["A", "B", "G", "M1", "M2", "BC"]);
    m["load_combinations"] = json!([]);
    m["history_cases"].as_array_mut().unwrap().remove(1);
    assert_eq!(case(&run(&model(&[])), "H"), case(&run(&m), "H"));

    let mut m = model(&["A", "B", "G", "M1", "M2"]);
    m["load_combinations"] = json!([]);
    m["history_cases"] = json!([]);
    assert_eq!(run(&m).buckling.len(), 1);

    m["not_run"] = json!(["A", "B", "G", "M1", "M2", "BC"]);
    let e = analyze(&Model::from_json(&m.to_string()).unwrap()).unwrap_err();
    assert_eq!(
        e.to_string(),
        "invalid model: not_run: every case is set not to run"
    );
}
