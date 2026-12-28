//! A run that ends after another model came on screen: the results kept here are
//! asked by their places, so those of another model than the one on screen would be shown as its own.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;

use osab_solver::api::ErrorReport;
use osab_solver::log::RunLog;
use serde_json::value::RawValue;
use serde_json::Value;

use super::{kind_of, kinds, run_analysis_with, save_with_results, saved_results, ResultsStore};

fn benchmark(name: &str) -> Value {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/benchmarks")
        .join(name)
        .join("model.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A folder of its own for a test, gone with it.
pub(super) struct Dir(pub(super) PathBuf);

impl Dir {
    pub(super) fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("osab-gui-late-{}-{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        Dir(dir)
    }

    /// The model file `name` with `model` in it, and with `results` the results of a run of it.
    fn file(&self, name: &str, model: &Value, results: bool) -> PathBuf {
        let path = self.0.join(name);
        let store = ResultsStore::default();
        if results {
            run(model, None, &store, || ()).unwrap();
        }
        save_with_results(&path, model.clone(), results, &store).unwrap();
        path
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The run of `model` (saved at `path`), with `meanwhile` done once while it computes: at the first line of its log.
fn run_stoppable(
    model: &Value,
    path: Option<&Path>,
    store: &ResultsStore,
    stop: Arc<AtomicBool>,
    meanwhile: impl FnOnce() + Send + 'static,
) -> Result<Box<RawValue>, ErrorReport> {
    let done = Arc::new(AtomicBool::new(false));
    let (seen, mut meanwhile) = (done.clone(), Some(meanwhile));
    let log = RunLog::new(Box::new(move |_| {
        if let Some(f) = meanwhile.take() {
            f();
            seen.store(true, Ordering::Relaxed);
        }
    }));
    let r = run_analysis_with(model.clone(), path, store, log, stop, true, None);
    assert!(done.load(Ordering::Relaxed), "the run wrote no log");
    r
}

pub(super) fn run(
    model: &Value,
    path: Option<&Path>,
    store: &ResultsStore,
    meanwhile: impl FnOnce() + Send + 'static,
) -> Result<Box<RawValue>, ErrorReport> {
    run_stoppable(model, path, store, Arc::default(), meanwhile)
}

/// What the window can ask of every case kept in `store`.
pub(super) fn all_kinds(store: &ResultsStore) -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    for k in 0.. {
        for kind in kinds::KINDS {
            match kind_of(k, kind, store) {
                Ok(bytes) => all.push(bytes),
                Err(e) => {
                    assert_eq!((e.kind, all.len()), ("io", k * kinds::KINDS.len()));
                    return all;
                }
            }
        }
    }
    all
}

/// The results saved with the model file at `path`, as a window that opens it anew gets them.
pub(super) fn opened(path: &Path) -> Vec<Vec<u8>> {
    let store = ResultsStore::default();
    saved_results(path, &store).unwrap();
    all_kinds(&store)
}

/// The two models: the one that runs, and the one opened meanwhile (with other cases and joints).
fn models() -> (Value, Value) {
    let (a, b) = (
        benchmark("b01_cantilever_tip_load"),
        benchmark("b26_load_combinations"),
    );
    (a, b)
}

#[test]
fn the_results_of_a_model_opened_during_a_run_stay_when_it_ends() {
    let dir = Dir::new();
    let (a, b) = models();
    let (at_a, at_b) = (dir.file("a.json", &a, false), dir.file("b.json", &b, true));
    let of_b = opened(&at_b);
    assert!(!of_b.is_empty());
    let store = Arc::new(ResultsStore::default());
    let (window, path) = (store.clone(), at_b.clone());
    let _ = run(&a, Some(&at_a), &store, move || {
        assert!(saved_results(&path, &window).unwrap().is_some());
    });
    assert!(
        all_kinds(&store) == of_b,
        "the window shows B and gets the values of A"
    );
}

#[test]
fn a_late_run_of_a_saved_model_opens_with_it_unless_the_file_changed() {
    let dir = Dir::new();
    let (a, b) = models();
    let (at_a, at_b) = (dir.file("a.json", &a, false), dir.file("b.json", &b, true));
    let alone = ResultsStore::default();
    run(&a, None, &alone, || ()).unwrap();
    let of_a = all_kinds(&alone);
    for changed in [false, true] {
        let store = Arc::new(ResultsStore::default());
        let (window, path, file, mut other) =
            (store.clone(), at_b.clone(), at_a.clone(), a.clone());
        let late = run(&a, Some(&at_a), &store, move || {
            if changed {
                other["nodes"][0]["x"] = serde_json::json!(-0.5);
                std::fs::write(file, other.to_string()).unwrap();
            }
            saved_results(&path, &window).unwrap();
        });
        assert_eq!(
            late.unwrap_err().kind,
            if changed { "left" } else { "left_saved" }
        );
        assert!(all_kinds(&store) == opened(&at_b));
        assert!(opened(&at_a) == if changed { Vec::new() } else { of_a.clone() });
    }
}

#[test]
fn saving_with_results_writes_those_of_the_model_on_screen() {
    let dir = Dir::new();
    let (a, b) = models();
    let (at_a, at_b) = (dir.file("a.json", &a, false), dir.file("b.json", &b, true));
    let of_b = opened(&at_b);
    let store = Arc::new(ResultsStore::default());
    let copy = dir.0.join("copy.json");
    // B saved elsewhere while A still computes, and once more after its end.
    let (window, path, other, to) = (store.clone(), at_b.clone(), b.clone(), copy.clone());
    let late = run(&a, Some(&at_a), &store, move || {
        saved_results(&path, &window).unwrap();
        save_with_results(&to, other, true, &window).unwrap();
    });
    assert_eq!(late.unwrap_err().kind, "left_saved");
    assert!(opened(&copy) == of_b);
    save_with_results(&at_b, b, true, &store).unwrap();
    assert!(opened(&at_b) == of_b && all_kinds(&store) == of_b);
    // A saved while its own run goes: it has no results yet, and those of the run come at its end.
    let (window, own, to) = (store.clone(), a.clone(), dir.0.join("early.json"));
    let early = to.clone();
    run(&a, Some(&at_a), &store, move || {
        save_with_results(&to, own, true, &window).unwrap();
    })
    .unwrap();
    assert!(opened(&early).is_empty());
    assert!(!all_kinds(&store).is_empty());
}

/// The model file opened again during its own run: the results saved before, until the run writes over them; then none.
#[test]
fn the_running_model_opened_again_shows_no_value_of_the_run_before_it_is_opened_once_more() {
    let dir = Dir::new();
    let (a, _) = models();
    let at_a = dir.file("a.json", &a, true);
    let of_a = opened(&at_a);
    assert!(!of_a.is_empty());
    let store = Arc::new(ResultsStore::default());
    let (window, path, before) = (store.clone(), at_a.clone(), of_a.clone());
    let late = run(&a, Some(&at_a), &store, move || {
        assert!(saved_results(&path, &window).unwrap().is_some());
        assert!(all_kinds(&window) == before);
    });
    assert_eq!(late.unwrap_err().kind, "left_saved");
    let e = kind_of(0, "primary", &store).unwrap_err();
    assert_eq!(e.kind, "results_replaced");
    assert!(opened(&at_a) == of_a);
}

/// A run in a folder of its own (`own`: where a model not saved yet goes on), with another model meanwhile.
#[test]
fn a_late_run_of_a_model_not_saved_leaves_no_folder() {
    let dir = Dir::new();
    let (a, b) = models();
    let at_b = dir.file("b.json", &b, true);
    let own = dir.0.join("own.results");
    for (stopped, opens) in [(false, false), (false, true), (true, false), (true, true)] {
        std::fs::create_dir_all(&own).unwrap();
        let (store, stop) = (
            Arc::new(ResultsStore::default()),
            Arc::new(AtomicBool::new(false)),
        );
        *store.1.lock().unwrap() = Some(own.clone());
        let (window, path, flag) = (store.clone(), at_b.clone(), stop.clone());
        let late = run_stoppable(&a, None, &store, stop, move || {
            if opens {
                saved_results(&path, &window).unwrap();
            } else {
                // A new model, an example or an imported one.
                window.clear();
            }
            flag.store(stopped, Ordering::Relaxed);
        });
        assert_eq!(
            late.unwrap_err().kind,
            if stopped { "stopped" } else { "left" }
        );
        assert!(all_kinds(&store) == if opens { opened(&at_b) } else { Vec::new() });
        assert!(store.1.lock().unwrap().is_none() && !own.exists());
    }
    // Stopped with its model still on screen: the folder stays, to go on from.
    std::fs::create_dir_all(&own).unwrap();
    let (store, stop) = (ResultsStore::default(), Arc::new(AtomicBool::new(false)));
    *store.1.lock().unwrap() = Some(own.clone());
    let flag = stop.clone();
    let r = run_stoppable(&a, None, &store, stop, move || {
        flag.store(true, Ordering::Relaxed)
    });
    assert_eq!(r.unwrap_err().kind, "stopped");
    assert!(own.exists() && store.1.lock().unwrap().as_deref() == Some(&*own));
}

#[test]
fn a_late_run_that_fails_leaves_the_other_models_results() {
    let dir = Dir::new();
    let (mut a, b) = models();
    let at_b = dir.file("b.json", &b, true);
    a["supports"] = serde_json::json!([]);
    a["on_instability"] = serde_json::json!("stop");
    let store = Arc::new(ResultsStore::default());
    let (window, path) = (store.clone(), at_b.clone());
    let late = run(&a, None, &store, move || {
        saved_results(&path, &window).unwrap();
    });
    assert_eq!(late.unwrap_err().kind, "unstable");
    assert!(all_kinds(&store) == opened(&at_b));
}
