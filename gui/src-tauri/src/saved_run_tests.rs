//! A run of a model that has saved results: what it leaves of them when it is
//! refused, stopped or fails, and when it ends.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use osab_engine::store::Stored;
use osab_solver::log::RunLog;
use serde_json::{json, Value};

use super::late_run_tests::{all_kinds, opened, run};
use super::save_results_tests::{model, tree, Saved};
use super::{run_analysis_with, save_with_results, saved_results, ResultsStore};

/// The kind of the error a run of `m` at `path` ends with, `stop` asked for before it begins.
fn refused(m: &Value, path: &Path, stop: bool) -> &'static str {
    let store = ResultsStore::default();
    let (log, stop) = (RunLog::default(), Arc::new(AtomicBool::new(stop)));
    let r = run_analysis_with(m.clone(), Some(path), &store, log, stop, true, None);
    r.unwrap_err().kind
}

/// A model that does not stand, which the factorization finds.
fn unstable() -> Value {
    let mut m = model(2.0);
    m["supports"] = json!([]);
    m["on_instability"] = json!("stop");
    m
}

#[test]
fn a_refused_run_leaves_the_saved_results_as_they_were() {
    let s = Saved::new();
    let of_old = opened(&s.path);
    let mut unknown = model(2.0);
    unknown["frames"][0]["section"] = json!("of no model");
    let stands = model(2.0);
    for (m, stop, kind) in [
        (&unknown, false, "invalid"),
        (&unstable(), false, "unstable"),
        (&stands, true, "stopped"),
    ] {
        assert_eq!(refused(m, &s.path, stop), kind);
        assert!(
            tree(&s.folder) == s.old,
            "{kind}: the saved results changed"
        );
        assert_eq!(s.beside(), ["a.results"], "{kind}");
        assert!(!of_old.is_empty() && opened(&s.path) == of_old, "{kind}");
    }
    // Where no results are, a refused run leaves no folder.
    std::fs::remove_dir_all(&s.folder).unwrap();
    assert_eq!(refused(&unstable(), &s.path, false), "unstable");
    assert!(s.beside().is_empty(), "{:?}", s.beside());
}

#[test]
fn the_results_of_a_run_open_with_the_file_they_belong_to_without_a_saving() {
    let s = Saved::new();
    std::fs::write(&s.path, model(2.0).to_string()).unwrap();
    let store = ResultsStore::default();
    run(&model(2.0), Some(&s.path), &store, || ()).unwrap();
    let shown = all_kinds(&store);
    assert!(!shown.is_empty() && opened(&s.path) == shown);
    assert_eq!(s.beside(), ["a.results"]);
    // A run of the model as it is on screen, edited: the file opens without results until the model is saved.
    let store = ResultsStore::default();
    run(&model(3.0), Some(&s.path), &store, || ()).unwrap();
    let shown = all_kinds(&store);
    assert!(opened(&s.path).is_empty());
    save_with_results(&s.path, model(3.0), true, &store).unwrap();
    assert!(!shown.is_empty() && opened(&s.path) == shown);
}

/// The folder at `path` is one of a run that did not finish, and says so; its model file opens without results.
fn says_unfinished(folder: &Path, path: &Path) {
    let e = Stored::open(folder).err().expect("a part opens as a whole");
    assert!(e.contains("the run did not finish"), "{e}");
    assert!(saved_results(path, &ResultsStore::default())
        .unwrap()
        .is_none());
}

#[test]
fn a_run_stopped_or_failed_part_way_leaves_a_folder_that_says_so() {
    // Stopped as soon as the saved results are gone, so with some of its cases stored.
    let s = Saved::new();
    let stop = Arc::new(AtomicBool::new(false));
    let (asked, window) = (stop.clone(), s.folder.join("window.json"));
    let log = RunLog::new(Box::new(move |_| {
        if !window.exists() {
            asked.store(true, Ordering::Release);
        }
    }));
    let store = ResultsStore::default();
    let r = run_analysis_with(model(1.0), Some(&s.path), &store, log, stop, true, None);
    assert_eq!(r.unwrap_err().kind, "stopped");
    says_unfinished(&s.folder, &s.path);
    // The next run of the model replaces it.
    run(&model(1.0), Some(&s.path), &store, || ()).unwrap();
    assert!(!all_kinds(&store).is_empty() && opened(&s.path) == all_kinds(&store));

    // Failed in a case: a history integrated step by step, without mass.
    let s = Saved::new();
    let mut m = model(1.0);
    m["version"] = json!(5);
    m["masses"] = json!([]);
    m["modal"] = Value::Null;
    m["history_cases"][0]["type"] = json!("direct");
    std::fs::write(&s.path, m.to_string()).unwrap();
    let e = run(&m, Some(&s.path), &store, || ()).unwrap_err();
    assert!(e.message.contains("mass"), "{} {}", e.kind, e.message);
    says_unfinished(&s.folder, &s.path);
}

#[test]
fn a_run_whose_results_cannot_be_kept_with_the_file_says_so_and_shows_them() {
    let s = Saved::new();
    // Something in the way of the window's summary as soon as the run has begun its folder.
    let window = s.folder.join("window.json");
    let log = RunLog::new(Box::new(move |_| {
        if !window.exists() {
            std::fs::create_dir_all(window.join("in the way")).unwrap();
        }
    }));
    let store = ResultsStore::default();
    let stop = Arc::default();
    let r = run_analysis_with(model(1.0), Some(&s.path), &store, log, stop, true, None).unwrap();
    let summary: Value = serde_json::from_str(r.get()).unwrap();
    let notes = summary["notes"].to_string();
    assert!(notes.contains("Save the model to keep them"), "{notes}");
    let shown = all_kinds(&store);
    assert!(opened(&s.path).is_empty());
    std::fs::remove_dir_all(s.folder.join("window.json")).unwrap();
    save_with_results(&s.path, model(1.0), true, &store).unwrap();
    assert!(!shown.is_empty() && opened(&s.path) == shown);
}

/// The model file a program started by the test below runs, over and over, until it is ended.
const UNTIL_ENDED: &str = "OSAB_TEST_RUN_UNTIL_ENDED";

#[test]
fn runs_until_it_is_ended() {
    let Some(path) = std::env::var_os(UNTIL_ENDED) else {
        return;
    };
    loop {
        let store = ResultsStore::default();
        run(&model(1.0), Some(Path::new(&path)), &store, || ()).unwrap();
    }
}

#[test]
fn a_program_ended_while_it_runs_leaves_whole_results_or_none() {
    let ends = std::env::var("OSAB_TEST_ENDS").map_or(6, |n| n.parse().unwrap());
    let s = Saved::new();
    let whole = opened(&s.path);
    assert!(!whole.is_empty());
    let (mut shown, mut unfinished) = (0, 0);
    for k in 0..ends {
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "saved_run_tests::runs_until_it_is_ended"])
            .env(UNTIL_ENDED, &s.path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(250 + 37 * (k % 23)));
        assert!(child.try_wait().unwrap().is_none(), "it stopped by itself");
        child.kill().unwrap();
        child.wait().unwrap();
        let there = opened(&s.path);
        assert!(
            there.is_empty() || there == whole,
            "end {k}: a part is shown"
        );
        shown += usize::from(!there.is_empty());
        unfinished += usize::from(Stored::open(&s.folder).is_err());
    }
    println!("{ends} ends: {shown} with whole results, {unfinished} with an unfinished folder");
    // The next run is not disturbed by what the last end left.
    run(&model(1.0), Some(&s.path), &ResultsStore::default(), || ()).unwrap();
    assert!(opened(&s.path) == whole);
    assert_eq!(s.beside(), ["a.results"]);
}
