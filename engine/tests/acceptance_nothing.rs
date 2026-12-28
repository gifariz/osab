//! A check that finds nothing to check says so, with the reason, and never "ok": a limit state for which no component
//! has a limit, a drift check without stories, and the like. All are right models,
//! and the run goes through. The same from a run in memory, from the browser's pair and from a results folder.

use std::path::{Path, PathBuf};

use osab_engine::store::{self, RunWriter, Stored};
use osab_engine::{acceptance, commands, run};
use osab_solver::Model;
use serde_json::{json, Value};

/// A wall pier, a column with a hinge, a link, two records; with these checks alone.
fn base(checks: Value) -> Value {
    let mut m: Value = serde_json::from_str(include_str!("fixtures/acceptance.json")).unwrap();
    m["acceptance"]["checks"] = checks;
    m
}

fn check(id: &str, quantity: &str) -> Value {
    json!({"id": id, "quantity": quantity, "over": "SET-mean", "statistic": "mean"})
}

fn components(id: &str, limit_state: &str) -> Value {
    let mut c = check(id, "components");
    c["limit_state"] = json!(limit_state);
    c
}

fn drift() -> Value {
    let mut c = check("drift", "story_drift");
    c["limit"] = json!(0.02);
    c
}

fn without_stories(mut m: Value) -> Value {
    m.as_object_mut().unwrap().remove("stories");
    m
}

/// Drifts that the run was told not to keep. A results folder refuses to work them out, naming the case.
fn not_kept() -> Value {
    let mut m = base(json!([drift()]));
    for case in m["history_cases"].as_array_mut().unwrap() {
        case["output"] = json!({"envelopes": ["primary", "frames"]});
    }
    m
}

fn without_records(mut m: Value) -> Value {
    m["load_combinations"][0]["items"] = json!([]);
    m
}

/// A model, its check that finds nothing, and the reason: its code and its words.
type Case = (&'static str, Value, &'static str, &'static str);

fn nothing() -> Vec<Case> {
    let mut end = drift();
    end["at"] = json!("end");
    let mut pier = without_stories(base(json!([check("capacity", "capacity")])));
    pier["hinge_properties"][1]["over"] = json!("pier");
    pier["frames"][0]["hinges"] = json!([{"property": "M3", "at": 0.0}]);
    pier["area_sections"][0]["hinges"] = json!([{"property": "V2cap"}]);
    let mut no_limits = base(json!([components("parts", "LS")]));
    for at in [
        "/hinge_properties/0",
        "/link_properties/0/nonlinear/U1",
        "/materials/2/nonlinear",
    ] {
        let of = no_limits.pointer_mut(at).unwrap().as_object_mut().unwrap();
        of.remove("limits").unwrap();
    }
    vec![
        (
            "no limit at all",
            no_limits,
            "no-limit",
            "no component has a limit for LS",
        ),
        (
            "a limit state for which no component has a limit",
            base(json!([components("parts", "LS")])),
            "no-limit",
            "no component has a limit for LS",
        ),
        (
            "drifts without stories",
            without_stories(base(json!([drift()]))),
            "no-stories",
            "the model has no stories",
        ),
        (
            "drifts at the end without stories",
            without_stories(base(json!([end]))),
            "no-stories",
            "the model has no stories",
        ),
        (
            "components over a set without records",
            without_records(base(json!([components("parts", "CP")]))),
            "no-records",
            "the record set has no records",
        ),
        (
            "capacities of piers without stories",
            pier,
            "no-stories",
            "the model has no stories",
        ),
    ]
}

fn model(v: &Value) -> Model {
    serde_json::from_value(v.clone()).unwrap()
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "osab_acceptance_nothing_{name}_{}.results",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn run_to(dir: &Path, m: &Model) {
    let mut writer = RunWriter::create(dir, m).unwrap();
    let rest = osab_engine::run_each(m, None, &mut |c| {
        writer.case(&c).map_err(osab_solver::Error::Invalid)
    })
    .unwrap();
    writer.finish(m, rest).unwrap();
}

/// What is wrong with the first check of an answer that should say "nothing to check" with this reason.
fn wrong(answer: &Value, code: &str, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (place, c) in [
        ("check", &answer["checks"][0]),
        ("summary", &answer["summary"]["checks"][0]),
    ] {
        if c["status"] != "nothing_to_check" {
            out.push(format!("{place}: status {}", c["status"]));
        }
        if c["why"] != json!({"code": code, "text": text}) {
            out.push(format!("{place}: why {}", c["why"]));
        }
        assert!(c.get("largest_ratio").is_none(), "{place}: a ratio: {c}");
        assert_eq!(c["above_one"], 0);
    }
    let profile = &answer["summary"]["drift_profiles"][0];
    if !profile.is_null() && profile["status"] != "nothing_to_check" {
        out.push(format!("profile: status {}", profile["status"]));
    }
    // The bands of a set are of every limit state, so they are empty only without any limit or record.
    let bands = &answer["bands"][0];
    if !bands.is_null() && (bands["status"] == "ok") != bands["components"].is_array() {
        out.push(format!("bands: status {}", bands["status"]));
    }
    out
}

fn json_of(a: &osab_design::acceptance::AcceptanceResults) -> Value {
    serde_json::to_value(a).unwrap()
}

#[test]
fn a_check_with_nothing_to_check_says_so_in_memory() {
    let mut out = Vec::new();
    let drifts = (
        "drifts the run does not keep",
        not_kept(),
        "no-drifts",
        "the results have no story drifts",
    );
    for (name, v, code, text) in nothing().into_iter().chain([drifts]) {
        let m = model(&v);
        let results = run(&m).unwrap_or_else(|e| panic!("{name}: {e}"));
        let live = json_of(&acceptance(&m, &results).unwrap());
        out.extend(
            wrong(&live, code, text)
                .iter()
                .map(|w| format!("{name}: {w}")),
        );
        let results: Value = serde_json::from_str(&results.to_json()).unwrap();
        let pair = json!({"model": v, "results": results}).to_string();
        let pair = json_of(&commands::acceptance_pair_json(&pair).unwrap());
        out.extend(
            wrong(&pair, code, text)
                .iter()
                .map(|w| format!("{name}, the browser's pair: {w}")),
        );
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// The stored answer too, and one stored by an earlier version ("ok") is worked out again.
#[test]
fn a_check_with_nothing_to_check_says_so_from_a_folder() {
    let mut out = Vec::new();
    for (k, (name, v, code, text)) in nothing().into_iter().enumerate() {
        let dir = folder(&format!("case{k}"));
        run_to(&dir, &model(&v));
        let answer = |note: &str| {
            let mut stored = Stored::open(&dir).unwrap();
            let a = json_of(&store::acceptance(&mut stored).unwrap());
            let w = wrong(&a, code, text);
            w.iter()
                .map(|w| format!("{name}, {note}: {w}"))
                .collect::<Vec<_>>()
        };
        out.extend(answer("worked out"));
        out.extend(answer("read"));
        let cache = dir.join("acceptance.json");
        let mut old: Value =
            serde_json::from_str(&std::fs::read_to_string(&cache).unwrap()).unwrap();
        old["rules"] = json!(3);
        for at in ["/checks/0", "/summary/checks/0"] {
            let c = old.pointer_mut(at).unwrap().as_object_mut().unwrap();
            c.insert("status".into(), json!("ok"));
            c.remove("why");
        }
        std::fs::write(&cache, old.to_string()).unwrap();
        out.extend(answer("stored by an earlier version"));
        let _ = std::fs::remove_dir_all(&dir);
    }
    assert!(out.is_empty(), "{}", out.join("\n"));
}

/// A check beside it that has something to check keeps its answer: status, rows and ratio.
#[test]
fn a_check_with_a_value_stays_as_it_is() {
    let answer = |checks: Value| {
        let m = model(&base(checks));
        json_of(&acceptance(&m, &run(&m).unwrap()).unwrap())
    };
    let alone = answer(json!([components("parts", "CP"), drift()]));
    let beside = answer(json!([
        components("parts", "CP"),
        drift(),
        components("none", "LS")
    ]));
    for k in 0..2 {
        assert_eq!(beside["checks"][k], alone["checks"][k]);
        assert_eq!(
            beside["summary"]["checks"][k],
            alone["summary"]["checks"][k]
        );
        assert_eq!(alone["checks"][k]["status"], "ok");
        assert!(alone["checks"][k]["largest_ratio"].is_f64());
        assert!(alone["checks"][k].get("why").is_none());
    }
    // The bands over the set are of every limit, also when the last check has none of its own.
    assert_eq!(beside["bands"], alone["bands"]);
}
