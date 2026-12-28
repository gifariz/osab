//! Wrong values in the acceptance section and in the capacity-only hinges a check reads are refused by name, at every
//! way in: a run, the mesh step, the memory estimate, the commands of the app and the browser build, checks made later
//! from a results folder, and a run that adds to a folder. The mesh step leaves both out of the analysis model, so the
//! drawn model is what has to be checked.

use std::path::{Path, PathBuf};

use osab_engine::store::{self, RunWriter, Stored};
use osab_engine::{acceptance, commands, run};
use osab_solver::{Model, RunOptions};
use serde_json::{json, Value};

/// A wall pier, a column with a hinge and a capacity-only entry, a link, two records and one check of each quantity
/// that reads names or capacities.
fn base() -> Value {
    let mut m: Value = serde_json::from_str(include_str!("fixtures/acceptance.json")).unwrap();
    let checks = m["acceptance"]["checks"].as_array_mut().unwrap();
    checks.push(
        json!({"id": "column", "quantity": "capacity", "over": "SET-mean", "statistic": "mean"}),
    );
    checks.push(
        json!({"id": "places", "quantity": "force", "over": "SET-mean", "statistic": "mean", "targets": [
            {"frame": "F1", "station": 0, "force": "V2", "capacity": 200.0},
            {"link": "L1", "direction": "U1", "capacity": 50.0}]}),
    );
    m
}

fn model(v: &Value) -> Model {
    serde_json::from_value(v.clone()).unwrap()
}

/// `base` with the value at `at` replaced (null: taken out).
fn with(at: &str, value: Value) -> Value {
    let mut m = base();
    if value.is_null() {
        let (up, key) = at.rsplit_once('/').unwrap();
        m.pointer_mut(up)
            .unwrap()
            .as_object_mut()
            .unwrap()
            .remove(key);
    } else {
        *m.pointer_mut(at).unwrap() = value;
    }
    m
}

const HINGE: &str = "/hinge_properties/1/capacity";
const PIER: &str = "/acceptance/checks/2/piers/0/capacity";
const FRAME: &str = "/acceptance/checks/4/targets/0/frame";

/// Every wrong input with what its message must say.
fn wrong() -> Vec<(Value, &'static str)> {
    let design = || json!({"from": "design"});
    vec![
        (
            with(HINGE, json!(-300.0)),
            "hinge property V2cap: capacity must be a number above 0",
        ),
        (
            with(HINGE, json!(0.0)),
            "hinge property V2cap: capacity must be a number above 0",
        ),
        (
            with(HINGE, Value::Null),
            "hinge property V2cap: capacity-only hinge needs \"capacity\"",
        ),
        (
            with(HINGE, design()),
            "hinge property V2cap: capacity from design: not built yet",
        ),
        (
            with(PIER, json!(-300.0)),
            "acceptance check shear: pier P1 at story S1: capacity must be a number above 0",
        ),
        (
            with(PIER, json!(-1.0)),
            "acceptance check shear: pier P1 at story S1: capacity must be a number above 0",
        ),
        (
            with(PIER, json!(0.0)),
            "acceptance check shear: pier P1 at story S1: capacity must be a number above 0",
        ),
        (
            with(PIER, design()),
            "acceptance check shear: pier P1 at story S1: capacity from design: not built yet",
        ),
        (
            with("/acceptance/checks/2/piers/0/pier", json!("P9")),
            "acceptance check shear: unknown pier P9",
        ),
        (
            with("/acceptance/checks/2/piers/0/story", json!("S9")),
            "acceptance check shear: unknown story S9",
        ),
        (
            with("/acceptance/checks/2/piers/0/story", json!("Base")),
            "acceptance check shear: pier P1 has no wall or column at story Base",
        ),
        (
            with("/acceptance/checks/2/gamma", json!(-1.5)),
            "acceptance check shear: \"gamma\" must be a number above 0",
        ),
        (
            with("/acceptance/checks/2/phi", json!(1.2)),
            "acceptance check shear: \"phi\" must be a number above 0 and at most 1",
        ),
        (
            with("/acceptance/checks/1/limit_state", json!("LX")),
            "acceptance check parts: unknown limit state LX",
        ),
        (
            with("/acceptance/checks/0/over", json!("GONE")),
            "acceptance check drift: \"over\" names GONE",
        ),
        (
            with(FRAME, json!("F9")),
            "acceptance check places: unknown frame F9",
        ),
    ]
}

/// What a command answers: its error, if it refused.
fn answer(reply: &str) -> Result<(), String> {
    let v: Value = serde_json::from_str(reply).unwrap();
    match v.get("error") {
        Some(e) => Err(e["message"].as_str().unwrap_or_default().to_string()),
        None => Ok(()),
    }
}

/// Every wrong input that `way` takes without a message, or refuses with another one.
fn taken(name: &str, way: impl Fn(&Value) -> Result<(), String>) -> Vec<String> {
    let mut out = Vec::new();
    for (m, says) in wrong() {
        match way(&m) {
            Ok(()) => out.push(format!("{name}: no message, want: {says}")),
            Err(e) if !e.contains(says) => out.push(format!("{name}: {e}, want: {says}")),
            Err(_) => {}
        }
    }
    out
}

fn none(taken: Vec<String>) {
    assert!(taken.is_empty(), "{}", taken.join("\n"));
}

fn folder(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "osab_acceptance_inputs_{name}_{}.results",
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

#[test]
fn the_right_inputs_run_and_every_check_has_its_rows() {
    let m = model(&base());
    let results = run(&m).unwrap();
    let a = acceptance(&m, &results).unwrap();
    let rows: Vec<(&str, usize)> = a
        .checks
        .iter()
        .map(|c| (c.id.0.as_str(), c.forces.len()))
        .collect();
    assert_eq!(
        rows,
        [
            ("drift", 0),
            ("parts", 0),
            ("shear", 1),
            ("column", 1),
            ("places", 2)
        ]
    );
}

#[test]
fn a_run_refuses_them() {
    none(taken("run", |m| {
        run(&model(m)).map(|_| ()).map_err(|e| e.to_string())
    }));
}

#[test]
fn the_app_and_the_browser_refuse_them() {
    for command in ["analyze", "mesh", "estimate"] {
        none(taken(command, |m| {
            answer(&commands::call(command, &m.to_string(), None))
        }));
    }
}

#[test]
fn checks_of_results_in_memory_refuse_them() {
    let results = run(&model(&base())).unwrap();
    none(taken("in memory", |m| {
        acceptance(&model(m), &results)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }));
    let results: Value = serde_json::from_str(&results.to_json()).unwrap();
    none(taken("from the browser's pair", |m| {
        let pair = json!({"model": m, "results": results}).to_string();
        commands::acceptance_pair_json(&pair)
            .map(|_| ())
            .map_err(|e| e.message)
    }));
}

/// A folder of an earlier version may hold a wrong value and the answer made from it: the checks are refused, the
/// other results are still read. The app hands its edited model to the same folder.
#[test]
fn checks_made_later_from_a_folder_refuse_them() {
    let dir = folder("later");
    run_to(&dir, &model(&base()));
    store::acceptance(&mut Stored::open(&dir).unwrap()).unwrap();
    let cache = dir.join("acceptance.json");
    let mut old: Value = serde_json::from_str(&std::fs::read_to_string(&cache).unwrap()).unwrap();
    old["rules"] = json!(2);
    none(taken("folder", |m| {
        std::fs::write(&cache, old.to_string()).unwrap();
        std::fs::write(dir.join("model.json"), m.to_string()).unwrap();
        let mut stored = Stored::open(&dir).unwrap();
        let record = stored.cases().iter().position(|c| c.id == "R1").unwrap();
        store::get(&mut stored, record, osab_solver::later::Kind::Frames)
            .unwrap_or_else(|e| panic!("the forces are refused too: {e}"));
        store::acceptance(&mut stored).map(|_| ())
    }));
    std::fs::write(dir.join("model.json"), base().to_string()).unwrap();
    none(taken("edited model", |m| {
        let mut stored = Stored::open(&dir).unwrap();
        store::acceptance_for_model(&mut stored, &model(m), false, false).map(|_| ())
    }));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A run that adds to a folder may have no case to run again: the wrong value is refused all the same, and the
/// folder stays as it was.
#[test]
fn a_run_that_adds_to_a_folder_refuses_them() {
    // Without histories and memory laws, so that it adds: an acceptance check then has no record set to be over.
    let mut plain = base();
    for key in [
        "history_cases",
        "record_sets",
        "load_combinations",
        "design",
    ] {
        plain.as_object_mut().unwrap().remove(key);
    }
    plain["load_cases"] = json!([{"id": "LIN", "loads": [{"pattern": "H", "scale": 1.0}]}]);
    plain["link_properties"][0]
        .as_object_mut()
        .unwrap()
        .remove("nonlinear");
    plain["frames"][0]["hinges"] = json!([{"property": "V2cap", "at": 0.0}]);
    plain["not_run"] = json!([]);
    let mut good = plain.clone();
    good["acceptance"] = json!({"checks": []});
    let dir = folder("add");
    run_to(&dir, &model(&good));
    let before = std::fs::read(dir.join("model.json")).unwrap();
    let add = |m: &Value| {
        let options = RunOptions::from_setters();
        store::add_run(
            &osab_mesh::StandardMesher,
            &dir,
            &model(m),
            &options,
            &mut |_| Ok(()),
        )
    };
    assert!(add(&good).unwrap().is_some(), "the model must add");
    let e = add(&plain).unwrap_err();
    assert!(
        e.contains("acceptance check drift: \"over\" names SET-mean"),
        "{e}"
    );
    assert_eq!(std::fs::read(dir.join("model.json")).unwrap(), before);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A run into a folder that holds results is refused before anything there is replaced.
#[test]
fn a_refused_run_leaves_the_folders_results() {
    let dir = folder("kept");
    run_to(&dir, &model(&base()));
    let files = || {
        let names = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap());
        let mut files: Vec<_> = names
            .map(|e| (e.file_name(), std::fs::read(e.path()).unwrap_or_default()))
            .collect();
        files.sort();
        files
    };
    let before = files();
    assert!(before.len() > 10);
    none(taken("a new run", |m| {
        RunWriter::create(&dir, &model(m)).map(|_| ())
    }));
    none(taken("a run that goes on", |m| {
        RunWriter::resume(&dir, &model(m)).map(|_| ())
    }));
    assert!(files() == before, "the folder has changed");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What the format allows is taken: a pier cut without "at" is the bottom one, and "force" may be a link's direction
/// beside targets, which name their own.
#[test]
fn what_the_format_allows_is_taken() {
    let right = model(&base());
    let results = run(&right).unwrap();
    let want = acceptance(&right, &results).unwrap();
    let mut link = base();
    link["acceptance"]["checks"][4]["force"] = json!("U1");
    for (m, check) in [(with("/acceptance/checks/2/at", Value::Null), 2), (link, 4)] {
        let m = model(&m);
        let got = acceptance(&m, &run(&m).unwrap()).unwrap();
        assert!(!got.checks[check].forces.is_empty());
        assert_eq!(got.checks[check].forces, want.checks[check].forces);
    }
}

/// How many stations a frame has is known with its results only: a run goes through, and the checks name the station
/// the frame does not have, instead of a force of 0 there.
#[test]
fn a_station_the_frame_does_not_have_is_refused() {
    let m = with("/acceptance/checks/4/targets/0/station", json!(99));
    let says = "acceptance check places: frame F1: no station 99: it has";
    let m = model(&m);
    let results = run(&m).unwrap();
    let e = acceptance(&m, &results).unwrap_err().to_string();
    assert!(e.contains(says), "{e}");

    let dir = folder("station");
    run_to(&dir, &m);
    let mut stored = Stored::open(&dir).unwrap();
    let e = store::acceptance(&mut stored).unwrap_err();
    assert!(e.contains(says), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// What no check reads changes nothing: a capacity missing or wrong where no capacity check asks for it, or on an
/// entry that stands on no member; and a model without checks runs as before.
#[test]
fn what_no_check_reads_is_left_alone() {
    let plain = |m: &Value| {
        let mut r = run(&model(m)).unwrap_or_else(|e| panic!("{e}"));
        r.title.clear();
        r.to_json()
    };
    let want = plain(&base());
    for capacity in [Value::Null, json!(-300.0), json!({"from": "design"})] {
        let mut no_check = with(HINGE, capacity.clone());
        no_check["acceptance"]["checks"]
            .as_array_mut()
            .unwrap()
            .remove(3);
        assert_eq!(plain(&no_check), want, "{capacity}");
        let mut unused = base();
        let mut entry = unused["hinge_properties"][1].clone();
        entry["id"] = json!("spare");
        entry["capacity"] = capacity.clone();
        unused["hinge_properties"]
            .as_array_mut()
            .unwrap()
            .push(entry);
        assert_eq!(plain(&unused), want, "{capacity}");
    }
    let mut none = with(HINGE, json!(-300.0));
    none.as_object_mut().unwrap().remove("acceptance");
    run(&model(&none)).unwrap();
}

/// The analysis model that `osab mesh -o` writes has neither the capacity-only hinges nor the frames cut in pieces: the
/// checks that name them are left out, so the file still runs; the others stay.
#[test]
fn the_mesh_steps_file_keeps_the_checks_it_can_answer() {
    let meshed = osab_mesh::mesh(&model(&base())).unwrap();
    let file = osab_mesh::analysis_file(&meshed.model);
    let ids: Vec<&str> = file
        .acceptance
        .iter()
        .flat_map(|a| &a.checks)
        .map(|c| c.id.0.as_str())
        .collect();
    assert!(ids.contains(&"drift") && ids.contains(&"shear"), "{ids:?}");
    assert!(!ids.contains(&"column"), "{ids:?}");
    run(&file).unwrap();
}
