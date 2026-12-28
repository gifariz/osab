//! OSAB desktop app: the Tauri window plus the commands the web UI calls.
//! The commands are thin wrappers around `osab_engine::commands` (mesh step, then the solver) and
//! `osab_solver::api`; errors go back to the UI as data. The results stay here (`results_store`): the UI
//! gets a summary and asks for each kind of each case it shows.

mod case_codec;
mod kinds;
#[cfg(test)]
mod late_run_tests;
#[cfg(test)]
mod replaced_results_tests;
mod results_store;
#[cfg(test)]
mod save_results_tests;
#[cfg(test)]
mod saved_run_tests;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use osab_engine::commands;
use osab_solver::api::{self, ErrorReport};
use osab_solver::Model;
use results_store::{Collector, ResultsStore};
use serde_json::value::RawValue;

type Store<'a> = tauri::State<'a, ResultsStore>;

/// Stop flag for the currently running `analyze` call (if any).
static ACTIVE_STOP: Mutex<Option<Arc<AtomicBool>>> = Mutex::new(None);

struct ActiveStopGuard;
impl Drop for ActiveStopGuard {
    fn drop(&mut self) {
        if let Ok(mut g) = ACTIVE_STOP.lock() {
            *g = None;
        }
    }
}

/// Requests a clean stop of the running analysis at the end of the current substep (writing a restart point).
#[tauri::command]
fn stop_analysis() {
    if let Ok(g) = ACTIVE_STOP.lock() {
        if let Some(flag) = g.as_ref() {
            flag.store(true, Ordering::Release);
        }
    }
}

/// Meshes, checks and analyses the model (runs off the UI thread). Returns the results' summary.
#[tauri::command(async)]
fn analyze(
    model: serde_json::Value,
    force: Option<bool>,
    path: Option<String>,
    resume: Option<bool>,
    restart_every_minutes: Option<f64>,
    app: tauri::AppHandle,
    store: Store,
) -> Result<Box<RawValue>, ErrorReport> {
    // `force`: go on even when the estimate says the analysis will not fit in memory (*Run anyway* was
    // chosen in the app). Only for this run. `path`: the model file, whose folder holds its record files.
    osab_solver::memory::set_force(force.unwrap_or(false));
    let log = run_log(app, path.as_deref().map(Path::new));
    let stop = Arc::new(AtomicBool::new(false));
    {
        let mut g = ACTIVE_STOP.lock().unwrap_or_else(|e| e.into_inner());
        *g = Some(stop.clone());
    }
    let _guard = ActiveStopGuard;
    let restart_every = restart_every_minutes
        .filter(|m| m.is_finite() && *m > 0.0)
        .map(|m| Duration::from_secs_f64(m * 60.0));
    let r = run_analysis_with(
        model,
        path.as_deref().map(Path::new),
        &store,
        log,
        stop,
        resume.unwrap_or(true),
        restart_every,
    );
    osab_solver::memory::set_force(false);
    r
}

/// The run: primary results only, each case into a results folder as the solver hands it on; the
/// window's summary at the end (with the first load case's other kinds, which give the objects).
#[cfg(test)]
fn run_analysis(
    model: serde_json::Value,
    store: &ResultsStore,
) -> Result<Box<RawValue>, ErrorReport> {
    run_analysis_from(model, None, store)
}

/// The run log:
/// each line to `emit` while the run goes, and, for a saved model, into `<model>.log` beside it (written over
/// each run; a file that cannot be written leaves only the window's log).
fn run_log_to(
    mut emit: impl FnMut(&str) + Send + 'static,
    path: Option<&Path>,
) -> osab_solver::log::RunLog {
    use std::io::Write;
    let mut file = path
        .and_then(|p| std::fs::File::create(p.with_extension("log")).ok())
        .map(std::io::LineWriter::new);
    osab_solver::log::RunLog::new(Box::new(move |line: &str| {
        emit(line);
        if let Some(f) = file.as_mut() {
            let _ = writeln!(f, "{line}");
        }
    }))
    .with_progress()
}

fn run_log(app: tauri::AppHandle, path: Option<&Path>) -> osab_solver::log::RunLog {
    use tauri::Emitter;
    run_log_to(
        move |line| {
            let _ = app.emit("run-log", line);
        },
        path,
    )
}

/// The run of a model saved at `path` (none: not saved yet): the time functions that name a record file take
/// their values from beside it first (`osab_engine::records`), and the reading's notes join the run's.
#[cfg(test)]
fn run_analysis_from(
    model: serde_json::Value,
    path: Option<&Path>,
    store: &ResultsStore,
) -> Result<Box<RawValue>, ErrorReport> {
    run_analysis_logged(model, path, store, osab_solver::log::RunLog::default())
}

/// The run of a model saved at `path`, writing the run log to `log`.
#[cfg(test)]
fn run_analysis_logged(
    model: serde_json::Value,
    path: Option<&Path>,
    store: &ResultsStore,
    log: osab_solver::log::RunLog,
) -> Result<Box<RawValue>, ErrorReport> {
    run_analysis_with(
        model,
        path,
        store,
        log,
        Arc::new(AtomicBool::new(false)),
        true,
        None,
    )
}

/// The run of a model saved at `path` with explicit stop flag, resume choice, and periodic restart interval.
fn run_analysis_with(
    model: serde_json::Value,
    path: Option<&Path>,
    store: &ResultsStore,
    log: osab_solver::log::RunLog,
    stop: Arc<AtomicBool>,
    resume: bool,
    restart_every: Option<Duration>,
) -> Result<Box<RawValue>, ErrorReport> {
    // The previous results go first: their folder is removed with them.
    let turn = store.begin_run();
    static RUN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let (dir, own_dir) = if let Some(p) = path {
        (results_store::results_dir(p), false)
    } else {
        let prev = store.1.lock().unwrap().take();
        if resume {
            if let Some(d) = prev.filter(|d| d.exists()) {
                (d, true)
            } else {
                let run = RUN.fetch_add(1, Ordering::Relaxed);
                (
                    std::env::temp_dir()
                        .join(format!("osab-results-{}-{run}.results", std::process::id())),
                    true,
                )
            }
        } else {
            if let Some(d) = prev {
                let _ = std::fs::remove_dir_all(d);
            }
            let run = RUN.fetch_add(1, Ordering::Relaxed);
            (
                std::env::temp_dir()
                    .join(format!("osab-results-{}-{run}.results", std::process::id())),
                true,
            )
        }
    };
    let mut model: Model = serde_json::from_value(model)
        .map_err(|e| ErrorReport::from(osab_solver::Error::Json(e)))?;
    let record_notes = records_beside(&mut model, path);
    let mut options = osab_solver::RunOptions::default();
    options.at_run = osab_solver::Setting::Value(vec![]);
    options.stop = stop;
    options.resume = resume;
    options.restart_every = restart_every;
    options.log = log;
    let mut collect = Collector::new_with(dir.clone(), &model, &options, own_dir)?;
    options.history_sink = Some(collect.history_sink());
    // The other kinds are worked out when the window asks for them.
    let rest = osab_engine::run_each_options(&model, None, &options, &mut |c| {
        if options.stop_requested() {
            return Err(osab_solver::Error::Invalid("stopped".into()));
        }
        collect.push(c);
        collect.written()
    });
    options.history_sink = None;
    let mut rest = match rest {
        Ok(r) => r,
        Err(e) => {
            let stopped = options.stop_requested()
                || matches!(&e, osab_solver::Error::Invalid(m) if m == "stopped");
            if stopped {
                collect.keep_for_restart();
                if own_dir {
                    // A model not saved yet that is not on screen any more cannot go on.
                    let old = if store.is_current(turn) {
                        store.1.lock().unwrap().replace(dir)
                    } else {
                        Some(dir)
                    };
                    if let Some(old) = old {
                        let _ = std::fs::remove_dir_all(old);
                    }
                }
                return Err(ErrorReport::new("stopped", "Analysis stopped.".into()));
            }
            return Err(ErrorReport::from(e));
        }
    };
    if let Some(old) = store.1.lock().unwrap().take() {
        let _ = std::fs::remove_dir_all(old);
    }
    rest.notes.splice(
        0..0,
        record_notes.into_iter().chain(collect.take_restart_notes()),
    );
    let mut stored = collect.finish(&model, rest)?;
    // The run wrote over the results saved with the file: its own open with it from now on, when they belong to it.
    if let Some((p, m)) = path.and_then(|p| Some((p, read_model(p).ok()?))) {
        if let Err(e) = results_store::save(p, &m, &mut stored) {
            stored.note(&format!(
                "Warning: the results are not saved with the model file yet ({}). Save the model to keep them",
                e.message
            ));
        }
    }
    let summary = stored.summary.clone();
    match store.finish_run(turn, stored) {
        None => Ok(summary),
        Some(late) => Err(left(path, late)),
    }
}

/// The end of a run whose model is not on screen any more: its results are not kept here. Those of a saved model
/// stay in its results folder, to be opened with it when they belong to the file as it is (`left_saved`).
fn left(path: Option<&Path>, mut results: results_store::Stored) -> ErrorReport {
    let saved = path.is_some_and(|p| {
        read_model(p).is_ok_and(|m| results_store::save(p, &m, &mut results).unwrap_or(false))
    });
    let (kind, then) = if saved {
        ("left_saved", "they open with it")
    } else {
        ("left", "they are not kept")
    };
    ErrorReport::new(
        kind,
        format!("another model was opened before the analysis finished: its results are not shown, {then}"),
    )
}

fn no_results(index: usize) -> ErrorReport {
    ErrorReport::io(format!(
        "no results for case {index}: run the analysis again"
    ))
}

/// One kind of one case's values (`kinds`: primary, frames, shells, stories, piers) of the results kept
/// here: the window asks for what a view shows. A kind not there yet is worked out (seconds at most).
#[tauri::command(async)]
fn result_kind(
    index: usize,
    kind: String,
    store: Store,
) -> Result<tauri::ipc::Response, ErrorReport> {
    kind_of(index, &kind, &store).map(tauri::ipc::Response::new)
}

fn kind_of(index: usize, kind: &str, store: &ResultsStore) -> Result<Vec<u8>, ErrorReport> {
    let keep = STORE_DERIVED.load(std::sync::atomic::Ordering::Relaxed);
    store.ask(
        || Err(no_results(index)),
        |s| s.case_kind(index, kind, keep),
    )
}

/// Whether kinds worked out after the run are stored with the results (the window's setting; on until it
/// says otherwise).
static STORE_DERIVED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

/// Set by `stop_results`: the `make_results` running stops after the case it is on.
static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Works out and keeps a kind of many cases (tables over all cases, envelopes), reporting
/// `results-progress {kind, done, total}` after each (the last with `done == total`, or `stopped: true`).
/// Returns the indices whose kind is ready, for the window to read with `result_kind`.
#[tauri::command(async)]
fn make_results(
    indices: Vec<usize>,
    kind: String,
    app: tauri::AppHandle,
    store: Store,
) -> Result<Vec<usize>, ErrorReport> {
    use tauri::Emitter;
    make_in(&indices, &kind, &store, &mut |done, stopped| {
        let _ = app.emit(
            "results-progress",
            serde_json::json!({"kind": kind, "done": done, "total": indices.len(), "stopped": stopped}),
        );
    })
}

fn make_in(
    indices: &[usize],
    kind: &str,
    store: &ResultsStore,
    progress: &mut dyn FnMut(usize, bool),
) -> Result<Vec<usize>, ErrorReport> {
    kinds::number(kind)?;
    STOP.store(false, std::sync::atomic::Ordering::Relaxed);
    let keep = STORE_DERIVED.load(std::sync::atomic::Ordering::Relaxed);
    let mut ready = Vec::with_capacity(indices.len());
    for &i in indices {
        if STOP.load(std::sync::atomic::Ordering::Relaxed) {
            progress(ready.len(), true);
            return Ok(ready);
        }
        store.ask(|| Err(no_results(i)), |s| s.make(i, kind, keep))?;
        ready.push(i);
        progress(ready.len(), false);
    }
    if indices.is_empty() {
        progress(0, false);
    }
    Ok(ready)
}

/// Stops a `make_results` that is running (what is done is kept).
#[tauri::command]
fn stop_results() {
    STOP.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// The window's setting: store kinds worked out after the run with the results, or keep them in memory
/// only.
#[tauri::command]
fn results_settings(store_derived: bool) {
    STORE_DERIVED.store(store_derived, std::sync::atomic::Ordering::Relaxed);
}

/// Deletes the stored kinds worked out after the run (primary results kept).
#[tauri::command(async)]
fn delete_derived(store: Store) -> Result<(), ErrorReport> {
    store.ask(|| Ok(()), |s| s.delete_derived())
}

/// Acceptance ratios for the stored results, evaluated by the engine against the current model's limits and checks.
#[tauri::command(async)]
fn result_acceptance(
    model: Option<serde_json::Value>,
    store: Store,
) -> Result<serde_json::Value, ErrorReport> {
    let keep = STORE_DERIVED.load(std::sync::atomic::Ordering::Relaxed);
    acceptance_of(model, &store, keep)
}

fn acceptance_of(
    model: Option<serde_json::Value>,
    store: &ResultsStore,
    store_derived: bool,
) -> Result<serde_json::Value, ErrorReport> {
    let parsed: Option<Model> = match model {
        Some(v) => Some(
            serde_json::from_value(v)
                .map_err(|e| ErrorReport::from(osab_solver::Error::Json(e)))?,
        ),
        None => None,
    };
    store.ask(none_at_all, |s| {
        s.acceptance(parsed.as_ref(), store_derived)
    })
}

fn none_at_all<T>() -> Result<T, ErrorReport> {
    Err(ErrorReport::io("no results: run the analysis again".into()))
}

/// One mode's shape (its index in the summary's modes) of the results kept here.
#[tauri::command(async)]
fn result_mode(index: usize, store: Store) -> Result<tauri::ipc::Response, ErrorReport> {
    mode_of(index, &store).map(tauri::ipc::Response::new)
}

fn mode_of(index: usize, store: &ResultsStore) -> Result<Vec<u8>, ErrorReport> {
    store.ask(|| Err(no_mode(index)), |s| s.mode(index))
}

fn no_mode(index: usize) -> ErrorReport {
    ErrorReport::io(format!(
        "no shape for mode {}: run the analysis again",
        index + 1
    ))
}

/// One mode's shape (its index in that case's modes) of the `case`-th modal case after the first (the summary's
/// `other_modal` order) of the results kept here.
#[tauri::command(async)]
fn result_other_mode(
    case: usize,
    index: usize,
    store: Store,
) -> Result<tauri::ipc::Response, ErrorReport> {
    other_mode_of(case, index, &store).map(tauri::ipc::Response::new)
}

fn other_mode_of(case: usize, index: usize, store: &ResultsStore) -> Result<Vec<u8>, ErrorReport> {
    store.ask(|| Err(no_mode(index)), |s| s.other_mode(case, index))
}

/// The step table of the case with steps whose result is at `index` (either of its results).
#[tauri::command(async)]
fn result_steps(index: usize, store: Store) -> Result<results_store::StepTableOut, ErrorReport> {
    steps_of(index, &store)
}

fn steps_of(
    index: usize,
    store: &ResultsStore,
) -> Result<results_store::StepTableOut, ErrorReport> {
    store.ask(|| Err(no_results(index)), |s| s.step_table(index))
}

/// The displacements of saved step `number` of the case with steps whose result is at `index` (any step of a
/// history case: the time slider).
#[tauri::command(async)]
fn result_step_displacements(
    index: usize,
    number: usize,
    store: Store,
) -> Result<tauri::ipc::Response, ErrorReport> {
    step_displacements_of(index, number, &store).map(tauri::ipc::Response::new)
}

fn step_displacements_of(
    index: usize,
    number: usize,
    store: &ResultsStore,
) -> Result<Vec<u8>, ErrorReport> {
    store.ask(
        || Err(no_results(index)),
        |s| s.step_displacements(index, number),
    )
}

/// One buckling mode's shape (`mode` from 0) of the `case`-th buckling case of the results kept here.
#[tauri::command(async)]
fn result_buckling_shape(
    case: usize,
    mode: usize,
    store: Store,
) -> Result<tauri::ipc::Response, ErrorReport> {
    buckling_shape_of(case, mode, &store).map(tauri::ipc::Response::new)
}

fn buckling_shape_of(
    case: usize,
    mode: usize,
    store: &ResultsStore,
) -> Result<Vec<u8>, ErrorReport> {
    let none = || {
        Err(ErrorReport::io(format!(
            "no shape for buckling mode {}: run the analysis again",
            mode + 1
        )))
    };
    store.ask(none, |s| s.buckling_shape(case, mode))
}

/// The histories of the case with steps whose result is at `index`: the columns of `monitors` in that order
/// (all when none are named), a row per saved step.
#[tauri::command(async)]
fn result_histories(
    index: usize,
    monitors: Option<Vec<String>>,
    store: Store,
) -> Result<results_store::HistoriesOut, ErrorReport> {
    histories_of(index, monitors.as_deref(), &store)
}

fn histories_of(
    index: usize,
    monitors: Option<&[String]>,
    store: &ResultsStore,
) -> Result<results_store::HistoriesOut, ErrorReport> {
    store.ask(|| Err(no_results(index)), |s| s.histories(index, monitors))
}

/// Deletes the results of the cases at `indices` (the summary's order) and, with `modal`, the modal
/// results (Analyze > Load Cases to Run).
#[tauri::command(async)]
fn delete_results(indices: Vec<usize>, modal: bool, store: Store) {
    delete_results_in(&indices, modal, &store);
}

fn delete_results_in(indices: &[usize], modal: bool, store: &ResultsStore) {
    store.delete(indices, modal);
}

/// The saved results of the model file at `path` when they belong to it (then kept here as the current
/// results); none otherwise.
#[tauri::command(async)]
fn open_results(path: String, store: Store) -> Result<Option<Box<RawValue>>, ErrorReport> {
    saved_results(Path::new(&path), &store)
}

fn saved_results(path: &Path, store: &ResultsStore) -> Result<Option<Box<RawValue>>, ErrorReport> {
    let model = read_model(path)?;
    let stored = results_store::load(path, &model);
    let summary = stored.as_ref().map(|s| s.summary.clone());
    store.show(stored);
    Ok(summary)
}

/// A model without saved results is on screen (a new one, an example, an imported one): the results kept go, and a
/// run still going does not bring its own.
#[tauri::command(async)]
fn leave_results(store: Store) {
    store.clear();
}

/// The analysis mesh only (View > Show Analysis Mesh before a run).
#[tauri::command(async)]
fn mesh_model(model: serde_json::Value) -> Result<commands::MeshView, ErrorReport> {
    commands::mesh_value(model)
}

/// The analysis' memory need before a run (Check Model shows it).
#[tauri::command(async)]
fn estimate_memory(model: serde_json::Value) -> Result<commands::MemoryEstimate, ErrorReport> {
    commands::estimate_value(model)
}

/// The automatic stiff zones' outlines (the model view draws them).
#[tauri::command(async)]
fn stiff_zones(model: serde_json::Value) -> Result<Vec<commands::StiffZone>, ErrorReport> {
    commands::stiff_zones_value(model)
}

/// Applies the frame end-order rule, mirroring member loads of reversed members.
#[tauri::command]
fn orient_model(model: serde_json::Value) -> Result<commands::Oriented, ErrorReport> {
    commands::orient_value(model)
}

/// A section shape's properties and outline (Define > Frame Sections shows them).
#[tauri::command]
fn section_shape(input: serde_json::Value) -> Result<commands::SectionProps, ErrorReport> {
    commands::section_value(input)
}

#[derive(serde::Serialize)]
struct HingeRefusal {
    property: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    area: Option<String>,
    message: String,
}

#[derive(serde::Serialize)]
struct MigratedWalls {
    hinge_rules: Vec<osab_solver::model::HingeRule>,
    section_hinges: std::collections::BTreeMap<String, Vec<osab_solver::model::AreaHinge>>,
    area_hinges: std::collections::BTreeMap<String, Vec<osab_solver::model::AreaHinge>>,
}

#[derive(serde::Serialize)]
struct GeneratedHingesReply {
    generated: Vec<osab_solver::model::GeneratedHinge>,
    errors: Vec<HingeRefusal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    migrated: Option<MigratedWalls>,
}

fn has_legacy_walls(model: &osab_solver::Model) -> bool {
    model
        .area_sections
        .iter()
        .any(|s| s.wall_reinforcement.is_some())
        || model.areas.iter().any(|a| a.wall_reinforcement.is_some())
}

fn collect_generated_hinges(model: &osab_solver::Model) -> GeneratedHingesReply {
    use osab_solver::model::{HingeEntry, HingeKind};
    use std::borrow::Cow;
    use std::collections::{BTreeMap, HashMap, HashSet};

    let (work, migrated): (Cow<'_, osab_solver::Model>, Option<MigratedWalls>) =
        if has_legacy_walls(model) {
            let lib = model.to_library_form();
            let mut section_hinges = BTreeMap::new();
            for s in &lib.area_sections {
                if !s.hinges.is_empty() {
                    section_hinges.insert(s.id.0.clone(), s.hinges.clone());
                }
            }
            let mut area_hinges = BTreeMap::new();
            for a in &lib.areas {
                if !a.hinges.is_empty() {
                    area_hinges.insert(a.id.0.clone(), a.hinges.clone());
                }
            }
            let mig = MigratedWalls {
                hinge_rules: lib.hinge_rules.clone(),
                section_hinges,
                area_hinges,
            };
            (Cow::Owned(lib), Some(mig))
        } else {
            (Cow::Borrowed(model), None)
        };
    let model: &osab_solver::Model = work.as_ref();

    let generated = model.generated_hinges();
    let mut covered: HashSet<(&str, &str)> = HashSet::new();
    for g in &generated {
        for obj in &g.objects {
            covered.insert((g.rule.0.as_str(), obj.0.as_str()));
        }
    }
    let mut sec_err_cache: HashMap<(&str, &str), Option<String>> = HashMap::new();
    let mut errors: Vec<HingeRefusal> = Vec::new();
    let mut errored_props: HashSet<String> = HashSet::new();

    for area in &model.areas {
        let Some(section) = model.area_section(&area.section) else {
            continue;
        };
        for h in model.effective_area_hinges(area, section) {
            if covered.contains(&(h.property.0.as_str(), area.id.0.as_str())) {
                continue;
            }
            let Some(entry) = model.hinge_entry(&h.property) else {
                continue;
            };
            if entry.kind() != HingeKind::FiberWall || entry.is_capacity() {
                continue;
            }
            let key = (section.id.0.as_str(), h.property.0.as_str());
            let err_msg = sec_err_cache
                .entry(key)
                .or_insert_with(|| model.resolve_fiber_wall_entry(entry, section).err())
                .clone();
            if let Some(message) = err_msg {
                errored_props.insert(h.property.0.clone());
                errors.push(HingeRefusal {
                    property: h.property.0.clone(),
                    area: Some(area.id.0.clone()),
                    message,
                });
            } else if matches!(entry, HingeEntry::Rule(_)) || area.nodes.len() != 4 {
                if let Err(message) = model.applied_wall_hinge(&area.id, &h.property) {
                    errored_props.insert(h.property.0.clone());
                    errors.push(HingeRefusal {
                        property: h.property.0.clone(),
                        area: Some(area.id.0.clone()),
                        message,
                    });
                }
            }
        }
    }

    if let Some(sample_sec) = model.area_sections.first() {
        for rule in &model.hinge_rules {
            if rule.kind != HingeKind::FiberWall || rule.is_capacity() {
                continue;
            }
            if errored_props.contains(&rule.id.0) || generated.iter().any(|g| g.rule == rule.id) {
                continue;
            }
            if let Err(message) = model.resolve_fiber_wall_entry(HingeEntry::Rule(rule), sample_sec)
            {
                errors.push(HingeRefusal {
                    property: rule.id.0.clone(),
                    area: None,
                    message,
                });
            }
        }
    }

    GeneratedHingesReply {
        generated,
        errors,
        migrated,
    }
}

/// Generated hinge entries from `hinge_rules` and any per-hinge solver refusals.
#[tauri::command]
fn generated_hinges(model: serde_json::Value) -> Result<GeneratedHingesReply, ErrorReport> {
    let m: osab_solver::Model = serde_json::from_value(model)
        .map_err(|e| ErrorReport::from(osab_solver::Error::Json(e)))?;
    Ok(collect_generated_hinges(&m))
}

/// Per-object applied fiber-wall layout for one area and hinge property/rule.
#[tauri::command]
fn applied_wall_hinge(
    model: serde_json::Value,
    area: String,
    property: String,
) -> Result<osab_solver::model::AppliedFiberWall, ErrorReport> {
    let m: osab_solver::Model = serde_json::from_value(model)
        .map_err(|e| ErrorReport::from(osab_solver::Error::Json(e)))?;
    let target = if has_legacy_walls(&m) {
        std::borrow::Cow::Owned(m.to_library_form())
    } else {
        std::borrow::Cow::Borrowed(&m)
    };
    target
        .applied_wall_hinge(
            &osab_solver::model::Id(area),
            &osab_solver::model::Id(property),
        )
        .map_err(|msg| ErrorReport::new("invalid", msg))
}

/// Reads a text model (File > Import): the model and the converter's report.
#[tauri::command(async)]
fn import_text_model(path: String) -> Result<osab_convert::api::ImportReply, ErrorReport> {
    let bytes =
        std::fs::read(&path).map_err(|e| ErrorReport::io(format!("cannot read {path}: {e}")))?;
    osab_convert::api::import_text_model(&bytes)
}

/// Writes the model as a text model (File > Export): the text and the converter's report; the window saves the
/// text with `write_file`.
#[tauri::command(async)]
fn export_text_model(
    request: osab_convert::api::ExportRequest,
) -> Result<osab_convert::api::ExportReply, ErrorReport> {
    osab_convert::api::export_text_model(request)
}

/// Writes a file the window made (Display > Tables > Export): the bytes are the request's body, the path
/// its `path` header (percent-encoded UTF-8).
#[tauri::command(async)]
fn write_file(request: tauri::ipc::Request) -> Result<(), ErrorReport> {
    let tauri::ipc::InvokeBody::Raw(data) = request.body() else {
        return Err(ErrorReport::io("write_file: no file data".into()));
    };
    let path = request
        .headers()
        .get("path")
        .and_then(|v| v.to_str().ok())
        .map(percent_decode)
        .ok_or_else(|| ErrorReport::io("write_file: no path".into()))?;
    osab_engine::store::replace_file(Path::new(&path), data)
        .map_err(|e| ErrorReport::io(format!("cannot write {path}: {e}")))
}

/// `%XX` escapes decoded (UTF-8).
fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The steel section list's names and types (Define > Frame Sections > From the steel list).
#[tauri::command]
fn section_list() -> Vec<(&'static str, &'static str)> {
    commands::section_list()
}

/// A spectrum function's points (Define > Functions > Response Spectrum draws them).
#[tauri::command]
fn spectrum_function(function: serde_json::Value) -> Result<commands::SpectrumPoints, ErrorReport> {
    commands::spectrum_value(function)
}

/// A record's response spectrum (the scaling of a record set): one time function or a pair, with their values.
#[tauri::command(async)]
fn record_spectrum(input: serde_json::Value) -> Result<commands::RecordSpectrum, ErrorReport> {
    commands::record_spectrum_value(input)
}

/// Opens a help document bundled with the app (`page`: its start page under `docs/`, e.g.
/// `docs/user-guide/index.html`) in a window of its own, or brings that window forward when it is open. The pages
/// are the app's own files, so they work offline and link to each other; the window may not call the app's
/// commands (the capabilities name the main window only).
#[tauri::command(async)]
fn open_document(app: tauri::AppHandle, page: String, title: String) -> Result<(), ErrorReport> {
    use tauri::Manager;
    let folder = document_folder(&page)
        .ok_or_else(|| ErrorReport::new("invalid", format!("not a help document: {page}")))?;
    let label = format!("doc-{folder}");
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.unminimize();
        let _ = w.set_focus();
        return Ok(());
    }
    tauri::WebviewWindowBuilder::new(&app, label, tauri::WebviewUrl::App(page.into()))
        .title(title)
        .inner_size(1180.0, 860.0)
        .build()
        .map(|_| ())
        .map_err(|e| ErrorReport::io(format!("cannot open the help window: {e}")))
}

/// The folder of a help document's page: `docs/<folder>/<name>.html`, the folder one of the documents'.
fn document_folder(page: &str) -> Option<&str> {
    let mut parts = page.split('/');
    let (docs, folder, name) = (parts.next()?, parts.next()?, parts.next()?);
    let ok = docs == "docs"
        && ["user-guide", "reference", "design-codes", "verification"].contains(&folder)
        && parts.next().is_none()
        && name.ends_with(".html")
        && !name.contains("..")
        && !name.contains('\\');
    ok.then_some(folder)
}

/// The model file the app was started with: the first argument when it is an existing `.osab` or `.json`
/// file (Windows passes a double-clicked model file this way).
#[tauri::command]
fn startup_file() -> Option<String> {
    let arg = std::env::args().nth(1)?;
    let path = Path::new(&arg);
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    (path.is_file() && (ext == "osab" || ext == "json")).then_some(arg)
}

/// The model file's JSON as it is (checked by the solver's reader): the app's own fields, such as labels
/// and special joints, stay.
#[tauri::command(async)]
fn open_model(path: String) -> Result<serde_json::Value, ErrorReport> {
    let text = read_text(Path::new(&path))?;
    api::parse_model(&text)?;
    serde_json::from_str(&text).map_err(|e| osab_solver::Error::Json(e).into())
}

/// Saves the model; with `with_results` (the results kept here belong to it) the results go next to it.
#[tauri::command(async)]
fn save_model(
    path: String,
    model: serde_json::Value,
    with_results: Option<bool>,
    store: Store,
) -> Result<(), ErrorReport> {
    save_with_results(
        Path::new(&path),
        model,
        with_results.unwrap_or(false),
        &store,
    )
}

fn save_with_results(
    path: &Path,
    model: serde_json::Value,
    with_results: bool,
    store: &ResultsStore,
) -> Result<(), ErrorReport> {
    // Checked by the solver's reader, then written as the app sent it (its own fields stay).
    let _: Model = serde_json::from_value(model.clone())
        .map_err(|e| ErrorReport::from(osab_solver::Error::Json(e)))?;
    let text = serde_json::to_string_pretty(&model).expect("JSON serializes");
    osab_engine::store::replace_file(path, (text + "\n").as_bytes())
        .map_err(|e| ErrorReport::io(format!("cannot save {}: {e}", path.display())))?;
    if with_results {
        // Fingerprinted as the file reads back, so reopening it finds them.
        let save = |stored: &mut _| results_store::save(path, &read_model(path)?, stored);
        // The model is saved: an error here is of its results only.
        store.ask(|| Ok(false), save).map_err(|e| match e.kind {
            "results_held" | "results_replaced" => e,
            _ => ErrorReport::new("results_not_saved", e.message),
        })?;
    }
    Ok(())
}

fn read_text(path: &Path) -> Result<String, ErrorReport> {
    osab_engine::store::again(|| std::fs::read_to_string(path))
        .map_err(|e| ErrorReport::io(format!("cannot open {}: {e}", path.display())))
}

/// A saved model as the run reads it: checked, and its record files read from beside it (so a saved results
/// folder is matched with the model it was made from).
fn read_model(path: &Path) -> Result<Model, ErrorReport> {
    let mut model = api::parse_model(&read_text(path)?)?;
    records_beside(&mut model, Some(path));
    Ok(model)
}

/// Fills the values of the time functions that name a record file, from the folder of the model file at `path`
/// (`osab_engine::records::resolve_records`); the notes of the reading. A model not saved yet reads none: its
/// functions keep the copies they have, with a note for each that has none.
fn records_beside(model: &mut Model, path: Option<&Path>) -> Vec<String> {
    match path.and_then(Path::parent) {
        Some(folder) => osab_engine::records::resolve_records(model, folder),
        None => model
            .time_functions
            .iter()
            .filter(|f| f.file.is_some() && f.values.is_empty() && f.points.is_empty())
            .map(|f| {
                format!(
                    "Warning: time function {}: the model is not saved yet, so its record file is not looked for:                      the cases that use it do not run",
                    f.id
                )
            })
            .collect(),
    }
}

/// One time function as the run would read it (Define > Time Functions): its record file read from beside the model
/// saved at `model_path`, else its copy; with the notes of the reading.
#[derive(serde::Serialize)]
struct RecordReading {
    function: serde_json::Value,
    notes: Vec<String>,
}

#[tauri::command(async)]
fn record_function(
    model_path: Option<String>,
    function: serde_json::Value,
) -> Result<RecordReading, ErrorReport> {
    let mut model: Model = serde_json::from_value(serde_json::json!({
        "materials": [], "sections": [], "nodes": [], "frames": [], "time_functions": [function]
    }))
    .map_err(|e| ErrorReport::from(osab_solver::Error::Json(e)))?;
    let notes = records_beside(&mut model, model_path.as_deref().map(Path::new));
    let function = serde_json::to_value(&model.time_functions[0]).expect("a function serializes");
    Ok(RecordReading { function, notes })
}

/// A record file picked in a dialog, as a function names it: its path relative to the folder of the model saved
/// at `model_path`, with forward slashes (`..` where it is outside that folder).
#[tauri::command]
fn record_path(model_path: String, file: String) -> String {
    relative_path(
        Path::new(&model_path).parent().unwrap_or(Path::new(".")),
        Path::new(&file),
    )
}

fn relative_path(folder: &Path, file: &Path) -> String {
    let parts = |p: &Path| -> Vec<String> {
        p.components()
            .map(|c| c.as_os_str().to_string_lossy().to_lowercase())
            .collect()
    };
    let (a, b) = (parts(folder), parts(file));
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if same == 0 {
        // Another drive: the path as it is.
        return file.to_string_lossy().replace('\\', "/");
    }
    let names: Vec<String> = file
        .components()
        .skip(same)
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let mut out: Vec<String> = vec!["..".into(); a.len() - same];
    out.extend(names);
    out.join("/")
}

pub fn run() {
    // Every core for the analysis: the results are the same on any number of threads.
    osab_solver::parallel::set_threads(0);
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(ResultsStore::default())
        .invoke_handler(tauri::generate_handler![
            analyze,
            stop_analysis,
            result_kind,
            make_results,
            stop_results,
            results_settings,
            delete_derived,
            result_acceptance,
            result_mode,
            result_other_mode,
            result_steps,
            result_histories,
            leave_results,
            result_step_displacements,
            result_buckling_shape,
            open_document,
            record_function,
            record_path,
            record_spectrum,
            delete_results,
            open_results,
            mesh_model,
            stiff_zones,
            estimate_memory,
            orient_model,
            spectrum_function,
            section_shape,
            section_list,
            generated_hinges,
            applied_wall_hinge,
            write_file,
            import_text_model,
            export_text_model,
            open_model,
            save_model,
            startup_file
        ])
        .build(tauri::generate_context!())
        .expect("error while running OSAB")
        .run(|app, event| {
            // The last run's results folder in the temporary folder goes when the app closes (saved results stay).
            if let tauri::RunEvent::Exit = event {
                tauri::Manager::state::<ResultsStore>(app).clear();
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> serde_json::Value {
        let text = include_str!("../../../examples/portal_frame.osab");
        serde_json::from_str(text).unwrap()
    }

    fn json(raw: &RawValue) -> serde_json::Value {
        serde_json::from_str(raw.get()).unwrap()
    }

    /// Every kind of every case the window can ask for, from the results kept in `store`, against the
    /// solver's full results of the same model (every kind made at the run).
    fn kinds_equal_a_full_run(model: serde_json::Value, store: &ResultsStore) {
        let m: Model = serde_json::from_value(model).unwrap();
        let full = osab_engine::run(&m).unwrap();
        for (k, c) in full.cases.iter().enumerate() {
            for (i, kind) in kinds::KINDS.iter().enumerate() {
                let bytes = kind_of(k, kind, store).unwrap();
                let (n, table, floats) = kinds::tests::parts(&bytes);
                let (want_table, want_floats) = kinds::tests::expected(c, kind);
                assert_eq!(n as usize, i + 1);
                assert_eq!(
                    serde_json::to_string(&table).unwrap(),
                    serde_json::to_string(&want_table).unwrap(),
                    "case {} {kind}",
                    c.id
                );
                let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
                assert_eq!(bits(&floats), bits(&want_floats), "case {} {kind}", c.id);
            }
        }
    }

    fn benchmark(name: &str) -> serde_json::Value {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/benchmarks")
            .join(name)
            .join("model.json");
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    #[test]
    fn every_kind_worked_out_on_request_equals_the_solver_results() {
        // Frames (the example), shells (B24), spectrum cases with stories (B64), piers and spandrels (B67),
        // combinations (B26), P-Delta (B70), cracked floor cases.
        for model in [
            example(),
            benchmark("b24_slab_on_columns"),
            benchmark("b64_spectrum_building"),
            benchmark("b67_pier_spandrel"),
            benchmark("b26_load_combinations"),
            benchmark("b70_p_delta_building"),
        ] {
            let store = ResultsStore::default();
            let summary = json(&run_analysis(model.clone(), &store).unwrap());
            kinds_equal_a_full_run(model.clone(), &store);
            // The tables offer themselves by the summary's flags.
            let m: Model = serde_json::from_value(model).unwrap();
            let full = osab_engine::run(&m).unwrap();
            let any =
                |f: &dyn Fn(&osab_solver::results::CaseResults) -> bool| full.cases.iter().any(f);
            let flag = |key: &str| summary[key].as_bool().unwrap_or(false);
            assert_eq!(
                flag("has_stories"),
                any(&|c| !(c.story_forces.is_empty() && c.story_drifts.is_empty()))
            );
            assert_eq!(flag("has_piers"), any(&|c| !c.pier_forces.is_empty()));
            assert_eq!(
                flag("has_spandrels"),
                any(&|c| !c.spandrel_forces.is_empty())
            );
        }
    }

    #[test]
    fn mode_shapes_come_one_by_one_and_equal_the_solver_results() {
        let model = benchmark("b64_spectrum_building");
        let store = ResultsStore::default();
        run_analysis(model.clone(), &store).unwrap();
        let m: Model = serde_json::from_value(model).unwrap();
        let modal = osab_engine::run(&m).unwrap().modal.unwrap();
        for (k, mode) in modal.modes.iter().enumerate() {
            let bytes = mode_of(k, &store).unwrap();
            assert_eq!(&bytes[..8], case_codec::BINARY);
            let want: Vec<u64> = mode
                .shape
                .iter()
                .flat_map(|d| d.values.as_array())
                .map(f64::to_bits)
                .collect();
            let got: Vec<u64> = bytes[8..]
                .as_chunks::<8>()
                .0
                .iter()
                .map(|b| f64::from_le_bytes(*b).to_bits())
                .collect();
            assert_eq!(got, want, "mode {}", k + 1);
        }
        assert_eq!(mode_of(modal.modes.len(), &store).unwrap_err().kind, "io");
    }

    #[test]
    fn the_other_modal_cases_come_in_the_summary_and_their_shapes_one_by_one() {
        // The benchmark with a second modal case of three modes beside its own.
        let mut model = benchmark("b64_spectrum_building");
        let first = model["modal"].take();
        model.as_object_mut().unwrap().remove("modal");
        model["modal_cases"] = serde_json::json!([first, { "id": "Modal-2", "modes": 3 }]);
        model["version"] = 3.into();
        let store = ResultsStore::default();
        let r = json(&run_analysis(model.clone(), &store).unwrap());
        let others = r["other_modal"].as_array().unwrap();
        assert_eq!(others.len(), 1);
        assert_eq!(others[0]["id"], "Modal-2");
        assert_eq!(others[0]["modes"].as_array().unwrap().len(), 3);
        assert!(others[0]["modes"][0].get("shape").is_none());
        assert_eq!(others[0]["joints"], r["modal"]["joints"]);
        let m: Model = serde_json::from_value(model).unwrap();
        let other = osab_engine::run(&m).unwrap().other_modal.remove(0);
        for (k, mode) in other.modes.iter().enumerate() {
            assert_eq!(others[0]["modes"][k]["period"].as_f64(), Some(mode.period));
            let bytes = other_mode_of(0, k, &store).unwrap();
            assert_eq!(&bytes[..8], case_codec::BINARY);
            let want: Vec<u64> = mode
                .shape
                .iter()
                .flat_map(|d| d.values.as_array())
                .map(f64::to_bits)
                .collect();
            let got: Vec<u64> = bytes[8..]
                .as_chunks::<8>()
                .0
                .iter()
                .map(|b| f64::from_le_bytes(*b).to_bits())
                .collect();
            assert_eq!(got, want, "mode {}", k + 1);
        }
        assert_eq!(other_mode_of(0, 3, &store).unwrap_err().kind, "io");
        assert_eq!(other_mode_of(1, 0, &store).unwrap_err().kind, "io");
    }

    #[test]
    fn analyze_returns_a_summary_and_each_kind_on_request() {
        let store = ResultsStore::default();
        let r = json(&run_analysis(example(), &store).unwrap());
        let cases = r["cases"].as_array().unwrap();
        assert_eq!(cases.len(), 2);
        // The summary has each case's name and checks, not its values.
        assert!(cases
            .iter()
            .all(|c| c["equilibrium"].is_object() && c.get("displacements").is_none()));
        assert!(cases.iter().all(|c| c["has_frames"] == true));
        assert_eq!(kind_of(2, "primary", &store).unwrap_err().kind, "io");
        assert_eq!(kind_of(0, "forces", &store).unwrap_err().kind, "invalid");
        // Many cases at once, with progress; stopped, the cases done are kept.
        let mut seen = Vec::new();
        let ready = make_in(&[0, 1], "shells", &store, &mut |d, s| seen.push((d, s))).unwrap();
        assert_eq!(ready, vec![0, 1]);
        assert_eq!(seen.last(), Some(&(2, false)));
        // An unstable model runs with a warning by default; asked to stop, it is an error of its own kind.
        let mut bad = example();
        bad["supports"] = serde_json::json!([]);
        let warned = json(&run_analysis(bad.clone(), &store).unwrap());
        assert!(warned["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap().contains("unstable")));
        bad["on_instability"] = serde_json::json!("stop");
        let err = run_analysis(bad, &store).unwrap_err();
        assert_eq!(err.kind, "unstable");
    }

    /// A derived kind whose stored block fails its check sum is worked out again and stored (also with
    /// storing turned off), and the folder's log says so; a damaged primary block stays an error.
    #[test]
    fn a_damaged_derived_block_is_worked_out_again_and_stored() {
        let store = ResultsStore::default();
        run_analysis(example(), &store).unwrap();
        let before = kind_of(0, "frames", &store).unwrap();
        let dir = store.kept().as_ref().unwrap().folder_dir();
        let flip = |name: &str| {
            let path = dir.join(name);
            let mut bytes = std::fs::read(&path).unwrap();
            let n = bytes.len();
            bytes[n - 3] ^= 0x10;
            std::fs::write(&path, bytes).unwrap();
        };
        // Case 0's frames block is the last in its file (made with the summary, see `first_case`).
        let lines = |name: &str| {
            std::fs::read_to_string(dir.join(name))
                .unwrap()
                .lines()
                .count()
        };
        let indexed = lines("frames.idx");
        flip("frames.bin");
        let again =
            |store: &ResultsStore| store.kept().as_mut().unwrap().case_kind(0, "frames", false);
        assert_eq!(again(&store).unwrap(), before);
        assert_eq!(lines("frames.idx"), indexed + 1);
        let log = std::fs::read_to_string(dir.join("log.txt")).unwrap();
        assert!(
            log.contains("check sum") && log.contains("worked out again"),
            "{log}"
        );
        assert_eq!(again(&store).unwrap(), before);
        assert_eq!(lines("frames.idx"), indexed + 1);
        flip("primary.bin");
        // The example's two cases: the last primary block is case 1's.
        let e = kind_of(1, "primary", &store).unwrap_err();
        assert!(e.message.contains("check sum"), "{}", e.message);
    }

    #[test]
    fn export_paths_are_percent_decoded() {
        assert_eq!(
            percent_decode("D%3A%5Cprojects%5Cb26%20tables.xlsx"),
            r"D:\projects\b26 tables.xlsx"
        );
        assert_eq!(percent_decode("caf%C3%A9%2"), "café%2");
    }

    #[test]
    fn deleted_results_close_up_and_are_not_saved() {
        let dir = std::env::temp_dir().join(format!("osab-gui-delete-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("portal.json");
        let store = ResultsStore::default();
        run_analysis(example(), &store).unwrap();
        let second = kind_of(1, "frames", &store).unwrap();
        delete_results_in(&[0], true, &store);
        let summary = json(&store.kept().as_ref().unwrap().summary);
        assert_eq!(summary["cases"].as_array().unwrap().len(), 1);
        assert!(summary["modal"].is_null());
        assert_eq!(kind_of(0, "frames", &store).unwrap(), second);
        assert_eq!(kind_of(1, "frames", &store).unwrap_err().kind, "io");
        // Saved and reopened: still the one case left.
        save_with_results(&path, example(), true, &store).unwrap();
        let fresh = ResultsStore::default();
        let reopened = json(&saved_results(&path, &fresh).unwrap().unwrap());
        assert_eq!(reopened["cases"].as_array().unwrap().len(), 1);
        assert_eq!(kind_of(0, "frames", &fresh).unwrap(), second);
        // Which cases run changes no result: saved results stay valid.
        let mut m: Model = serde_json::from_value(example()).unwrap();
        let h = results_store::model_hash(&m);
        m.not_run = vec![m.load_cases[0].id.clone()];
        assert_eq!(results_store::model_hash(&m), h);
        drop(fresh);
        drop(store);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn results_saved_with_the_model_come_back_until_the_model_changes() {
        let dir = std::env::temp_dir().join(format!("osab-gui-results-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("portal.json");
        let store = ResultsStore::default();
        let summary = json(&run_analysis(example(), &store).unwrap());
        // Without results only the model is written.
        save_with_results(&path, example(), false, &store).unwrap();
        assert!(!dir.join("portal.results").exists());
        let mut with_gui = example();
        with_gui["gui"] = serde_json::json!({"units": "US"});
        save_with_results(&path, with_gui, true, &store).unwrap();
        assert!(dir.join("portal.results").join("index.json").exists());
        // Reopened in a new store: the same summary, and kinds worked out there equal the run's.
        let fresh = ResultsStore::default();
        assert_eq!(
            json(&saved_results(&path, &fresh).unwrap().unwrap()),
            summary
        );
        kinds_equal_a_full_run(example(), &fresh);
        // Saved again over the folder it was read from.
        save_with_results(&path, example(), true, &fresh).unwrap();
        kinds_equal_a_full_run(example(), &fresh);
        // The model changed in the file: its old results are not used.
        let mut changed = example();
        changed["nodes"][1]["x"] = serde_json::json!(0.5);
        save_with_results(&path, changed, false, &store).unwrap();
        assert!(saved_results(&path, &ResultsStore::default())
            .unwrap()
            .is_none());
        drop(fresh);
        drop(store);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_run_that_does_not_finish_leaves_no_results_folder() {
        let model: Model = serde_json::from_value(example()).unwrap();
        let dir = std::env::temp_dir().join(format!("osab-gui-collector-{}", std::process::id()));
        let collect = Collector::new(dir.clone(), &model).unwrap();
        assert!(dir.exists());
        drop(collect);
        assert!(
            !dir.exists(),
            "the folder of a run that did not finish is removed"
        );
    }

    #[test]
    fn a_run_whose_results_cannot_be_written_ends_at_the_first_case() {
        let model: Model = serde_json::from_value(example()).unwrap();
        let dir = std::env::temp_dir().join(format!("osab-gui-no-room-{}", std::process::id()));
        let mut collect = Collector::new(dir.clone(), &model).unwrap();
        // In the way of a file of the results.
        std::fs::create_dir(dir.join("primary.bin")).unwrap();
        let mut cases = 0;
        let options = osab_solver::RunOptions::default();
        let end = osab_engine::run_each_options(&model, None, &options, &mut |c| {
            cases += 1;
            collect.push(c);
            collect.written()
        });
        let report = ErrorReport::from(end.err().unwrap());
        assert_eq!((report.kind, cases), ("io", 1));
        assert!(report.message.starts_with("write "), "{}", report.message);
        drop(collect);
        assert!(!dir.exists());
    }

    #[test]
    fn the_runs_results_folder_goes_when_the_store_is_cleared() {
        // A run's results live in the temporary folder until the app closes (`ResultsStore::clear` on exit).
        let store = ResultsStore::default();
        run_analysis(example(), &store).unwrap();
        let dir = store.kept().as_ref().unwrap().folder_dir();
        assert!(dir.exists());
        store.clear();
        assert!(store.kept().is_none());
        assert!(
            !dir.exists(),
            "the run's own folder is removed with the results"
        );
    }

    #[test]
    fn a_stopped_nonlinear_case_keeps_its_level_in_its_head_also_after_reopening() {
        // A joint on a compression-only spring pulled up: nothing holds it, so the nonlinear case stops at level 0;
        // the case continuing it reaches its own whole load, the linear case has no level.
        let model = serde_json::json!({
            "version": 2,
            "materials": [], "sections": [], "frames": [],
            "nodes": [{"id": "A", "z": 3}],
            "supports": [{"node": "A", "fix": ["ux", "uy", "rx", "ry", "rz"]}],
            "springs": [{"node": "A", "uz": 1000, "one_sided": {"uz": "compression"}}],
            "load_patterns": [
                {"id": "P", "node_loads": [{"node": "A", "fz": 7}]},
                {"id": "Q", "node_loads": [{"node": "A", "fz": -2}]}
            ],
            "load_cases": [
                {"id": "LIN", "loads": [{"pattern": "P"}]},
                {"id": "N", "loads": [{"pattern": "P"}], "nonlinear": {}},
                {"id": "N2", "loads": [{"pattern": "Q"}], "nonlinear": {"continue_from": "N"}}
            ],
            "load_combinations": [{"id": "C", "type": "linear-add", "items": [{"case": "LIN", "scale": 1}, {"case": "N", "scale": 1}]}]
        });
        let store = ResultsStore::default();
        let summary = json(&run_analysis(model.clone(), &store).unwrap());
        let heads = |s: &serde_json::Value| -> Vec<(String, Option<f64>, bool)> {
            s["cases"]
                .as_array()
                .unwrap()
                .iter()
                .map(|h| {
                    (
                        h["id"].as_str().unwrap().to_string(),
                        h.get("level").and_then(|v| v.as_f64()),
                        h.get("from_parts").is_some_and(|v| v == true),
                    )
                })
                .collect()
        };
        let got = heads(&summary);
        let of = |id: &str| got.iter().find(|h| h.0 == id).cloned().unwrap();
        assert_eq!(of("LIN"), ("LIN".to_string(), None, false));
        assert_eq!(of("N"), ("N".to_string(), Some(0.0), false));
        assert_eq!(of("N2").1, Some(1.0));
        assert!(of("C").2, "the combination is added from its parts");
        // Saved with the model and reopened.
        let dir = std::env::temp_dir().join(format!("osab-gui-level-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("model.json");
        save_with_results(&path, model.clone(), true, &store).unwrap();
        let fresh = ResultsStore::default();
        let reopened = json(&saved_results(&path, &fresh).unwrap().unwrap());
        assert_eq!(heads(&reopened), got);
        drop(fresh);
        drop(store);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_case_with_steps_gives_its_heads_steps_step_table_and_histories_after_reopening() {
        // A results folder with the example's cases and a made-up case with steps "PUSH":
        // four saved steps 0..3 at levels 0, 0.25, 0.5, 0.75 (each a snapshot, the example's cases
        // as stand-ins), two histories, then its maximum and minimum; stopped before its end.
        use osab_engine::store::{self as folder, Coordinate, HistoryColumn, StepRow, SNAPSHOT};
        let model_json = example();
        let model: Model = serde_json::from_value(model_json.clone()).unwrap();
        let dir = std::env::temp_dir().join(format!("osab-gui-steps-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("model.json");
        std::fs::write(&path, serde_json::to_string_pretty(&model_json).unwrap()).unwrap();
        // The window's summary of the example's own run, then the folder written with the case with steps.
        let plain = ResultsStore::default();
        let mut window = json(&run_analysis(model_json.clone(), &plain).unwrap());
        drop(plain);
        let results = results_store::results_dir(&path);
        osab_solver::later::set_at_run(&[osab_solver::later::Kind::Frames]);
        let mut w = folder::RunWriter::create(&results, &model).unwrap();
        let mut cases = Vec::new();
        let rest = osab_engine::run_each(&model, None, &mut |c| {
            w.case(&c).map_err(osab_solver::Error::Invalid)?;
            cases.push(c);
            Ok(())
        })
        .unwrap();
        osab_solver::later::reset_at_run();
        let columns = [
            HistoryColumn {
                monitor: "roof".into(),
                definition: serde_json::json!({ "joint": "3", "dof": "UX" }),
            },
            HistoryColumn {
                monitor: "shear".into(),
                definition: serde_json::json!({ "base": "FX" }),
            },
        ];
        let mut steps = w.steps(Coordinate::Level, &columns, &[]).unwrap();
        for n in 0..4u32 {
            let row = StepRow {
                number: n,
                flags: SNAPSHOT,
                level: 0.25 * f64::from(n),
                time: 0.0,
                stage: 0,
                substep: 0,
            };
            let snap = &cases[n as usize % cases.len()];
            steps
                .step(
                    row,
                    &[0.01 * f64::from(n), -10.0 * f64::from(n)],
                    Some(snap),
                )
                .unwrap();
        }
        let mut max = cases[0].clone();
        max.id = osab_solver::Id("PUSH".into());
        max.step = Some(osab_solver::results::Step::Max);
        max.stopped = Some("the target was not reached".into());
        let mut min = cases[0].clone();
        min.id = max.id.clone();
        min.step = Some(osab_solver::results::Step::Min);
        min.stopped = max.stopped.clone();
        w.case_with_steps(steps, &max, &min).unwrap();
        w.finish(&model, rest).unwrap();
        // The window's heads of PUSH as a run gives them: each saved step, then the maximum and minimum.
        let heads = window["cases"].as_array_mut().unwrap();
        let first = heads.len();
        for n in 0..4 {
            heads.push(serde_json::json!({ "id": "PUSH", "step": n, "saved": { "step": { "snapshot": true } } }));
        }
        for b in ["max", "min"] {
            heads.push(serde_json::json!({ "id": "PUSH", "step": b, "saved": { "bounds": { "count": 4 } } }));
        }
        std::fs::write(results.join("window.json"), window.to_string()).unwrap();

        let store = ResultsStore::default();
        let reopened = json(
            &saved_results(&path, &store)
                .unwrap()
                .expect("the saved results open"),
        );
        let heads = reopened["cases"].as_array().unwrap();
        assert_eq!(heads.len(), first + 6);
        for h in &heads[first..] {
            assert_eq!(
                h["steps"],
                serde_json::json!({ "count": 4, "coordinate": "level" }),
                "{h}"
            );
        }
        assert!(heads[..first]
            .iter()
            .all(|h| h.get("steps").is_none() && h.get("stopped").is_none()));
        assert_eq!(heads[first + 4]["stopped"], "the target was not reached");
        assert!(
            heads[first].get("stopped").is_none(),
            "a saved step carries no reason"
        );
        // The step table, by any result of the case.
        for index in [first, first + 3, first + 5] {
            let table = serde_json::to_value(steps_of(index, &store).unwrap()).unwrap();
            assert_eq!(table["coordinate"], "level");
            let levels: Vec<f64> = table["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["level"].as_f64().unwrap())
                .collect();
            assert_eq!(levels, [0.0, 0.25, 0.5, 0.75]);
            assert_eq!(table["rows"][2]["number"], 2);
            assert_eq!(table["rows"][2]["flags"], 1);
        }
        // Histories: chosen columns in the order asked, or all.
        let h = serde_json::to_value(
            histories_of(
                first + 4,
                Some(&["shear".to_string(), "roof".to_string()]),
                &store,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(h["columns"][0]["monitor"], "shear");
        assert_eq!(
            h["rows"],
            serde_json::json!([[-0.0, 0.0], [-10.0, 0.01], [-20.0, 0.02], [-30.0, 0.03]])
        );
        let all = histories_of(first, None, &store).unwrap();
        assert_eq!(
            serde_json::to_value(all).unwrap()["columns"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        assert!(histories_of(first, Some(&["nope".to_string()]), &store).is_err());
        // A case without steps has none.
        assert!(steps_of(0, &store).is_err());
        assert!(histories_of(0, None, &store).is_err());
        // A saved step's values: its snapshot's displacements and stored kinds, as the case's of the same values.
        for n in 0..4usize {
            let c = &cases[n % cases.len()];
            for kind in ["primary", "frames"] {
                let bytes = kind_of(first + n, kind, &store).unwrap();
                let (_, _, floats) = kinds::tests::parts(&bytes);
                let (_, want) = kinds::tests::expected(c, kind);
                let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
                assert_eq!(bits(&floats), bits(&want), "step {n} {kind}");
            }
        }
        // A kind not stored with a step is worked out from the model's case at the step's level; the made-up
        // PUSH is not a case of the model, so it is refused (never made up).
        assert!(kind_of(first, "shells", &store).is_err());
        // The other results keep their places.
        assert_eq!(kind_of(0, "primary", &store).unwrap(), {
            let fresh = ResultsStore::default();
            run_analysis(model_json.clone(), &fresh).unwrap();
            kind_of(0, "primary", &fresh).unwrap()
        });
        drop(store);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_modal_history_run_lists_its_snapshots_and_every_kind_equals_a_full_run() {
        // The example portal with two joint masses, a modal case, a roof and a base shear monitor, and a modal
        // history under a ground acceleration: the window lists its snapshots and its maximum and minimum (its head
        // goes into its case folder), every kind of every result equals the solver's full run (the maximum and
        // minimum made again from the modes, a snapshot's kinds at its time), its step table and histories are the
        // run's, and the saved results reopen the same.
        let mut model = example();
        model["version"] = serde_json::json!(3);
        model["masses"] = serde_json::json!([{ "node": "2", "ux": 5, "uy": 5 }, { "node": "3", "ux": 5, "uy": 5 }]);
        model["modal"] = serde_json::json!({ "id": "Modal", "modes": 3 });
        model["monitors"] = serde_json::json!([{ "id": "roof", "joint": "3", "dof": "UX" }, { "id": "shear", "base": "FX" }]);
        let values: Vec<f64> = (0..60).map(|i| (f64::from(i) * 0.3).sin() * 0.2).collect();
        model["time_functions"] = serde_json::json!([{ "id": "H", "dt": 0.01, "values": values }]);
        model["history_cases"] = serde_json::json!([{
            "id": "TH", "type": "modal", "loads": [{ "dir": "X", "function": "H", "scale": 9.80665 }],
            "steps": { "count": 50, "dt": 0.01 },
            "output": { "snapshots": { "at_peak_of": ["roof"], "times": [0.1] } }
        }]);
        let m: Model = serde_json::from_value(model.clone()).unwrap();
        let full = osab_engine::run(&m).unwrap();
        let store = ResultsStore::default();
        let summary = json(&run_analysis(model.clone(), &store).unwrap());
        let heads = summary["cases"].as_array().unwrap();
        let key = |v: &serde_json::Value| format!("{}|{}", v["id"], v["step"]);
        let want: Vec<String> = full
            .cases
            .iter()
            .map(|c| key(&serde_json::to_value(c).unwrap()))
            .collect();
        assert_eq!(heads.iter().map(key).collect::<Vec<_>>(), want);
        assert!(heads
            .iter()
            .all(|h| h["saved"] != serde_json::json!("history")));
        let th: Vec<&serde_json::Value> = heads.iter().filter(|h| h["id"] == "TH").collect();
        assert!(th.len() >= 3, "snapshots, maximum and minimum: {th:?}");
        for h in &th {
            assert_eq!(
                h["steps"],
                serde_json::json!({ "count": 51, "coordinate": "time" }),
                "{h}"
            );
        }
        kinds_equal_a_full_run(model.clone(), &store);
        let index = heads.iter().position(|h| h["id"] == "TH").unwrap();
        let s = full.case_steps.iter().find(|s| s.case.0 == "TH").unwrap();
        let table = serde_json::to_value(steps_of(index, &store).unwrap()).unwrap();
        assert_eq!(table["coordinate"], "time");
        let times: Vec<f64> = table["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["time"].as_f64().unwrap())
            .collect();
        assert_eq!(times, s.rows.iter().map(|r| r.time).collect::<Vec<_>>());
        let h = serde_json::to_value(histories_of(index, None, &store).unwrap()).unwrap();
        assert_eq!(h["rows"], serde_json::to_value(&s.history).unwrap());
        // Any step's displacements (the time slider): at every row, the roof joint's UX is the roof monitor's
        // history value there, a row with a snapshot and a row without one alike.
        let joints: Vec<String> = summary["geometry"]["displacements"]
            .as_array()
            .unwrap()
            .iter()
            .map(|j| j.as_str().unwrap().to_string())
            .collect();
        let roof = joints.iter().position(|j| j == "3").unwrap();
        for (n, row) in s.history.iter().enumerate() {
            let bytes = step_displacements_of(index, n, &store).unwrap();
            assert_eq!(&bytes[..4], b"OWB1");
            let at = 8 + 8 * (6 * roof);
            let ux = f64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
            assert!(
                (ux - row[0]).abs() <= 1e-12 * row[0].abs().max(1e-9),
                "row {n}: {ux} against {}",
                row[0]
            );
        }
        assert!(step_displacements_of(index, s.history.len(), &store).is_err());
        let plain = heads.iter().position(|h| h.get("steps").is_none()).unwrap();
        assert!(
            step_displacements_of(plain, 0, &store).is_err(),
            "a case without steps"
        );
        // Saved with the model and reopened.
        let dir = std::env::temp_dir().join(format!("osab-gui-history-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("model.json");
        save_with_results(&path, model.clone(), true, &store).unwrap();
        drop(store);
        let fresh = ResultsStore::default();
        let reopened = json(
            &saved_results(&path, &fresh)
                .unwrap()
                .expect("the saved results open"),
        );
        assert_eq!(reopened["cases"], summary["cases"]);
        kinds_equal_a_full_run(model, &fresh);
        drop(fresh);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_history_without_a_load_case_gives_its_steps_on_every_joint() {
        // Results with a modal history's maximum and minimum only (no load case, no snapshot): the summary still
        // lists the joints, in the order a saved step's displacements come in, so the time slider and the playback
        // get every joint of every step (they got none: no load case left the list empty).
        let mut model = example();
        model["version"] = serde_json::json!(3);
        model["load_cases"] = serde_json::json!([]);
        model["load_combinations"] = serde_json::json!([]);
        model["masses"] = serde_json::json!([{ "node": "2", "ux": 5, "uy": 5 }, { "node": "3", "ux": 5, "uy": 5 }]);
        model["modal"] = serde_json::json!({ "id": "Modal", "modes": 3 });
        model["monitors"] = serde_json::json!([{ "id": "roof", "joint": "3", "dof": "UX" }]);
        let values: Vec<f64> = (0..40).map(|i| (f64::from(i) * 0.3).sin() * 0.2).collect();
        model["time_functions"] = serde_json::json!([{ "id": "H", "dt": 0.01, "values": values }]);
        model["history_cases"] = serde_json::json!([{
            "id": "TH", "type": "modal", "loads": [{ "dir": "X", "function": "H", "scale": 9.80665 }],
            "steps": { "count": 30, "dt": 0.01 }
        }]);
        let m: Model = serde_json::from_value(model.clone()).unwrap();
        let full = osab_engine::run(&m).unwrap();
        let store = ResultsStore::default();
        let summary = json(&run_analysis(model, &store).unwrap());
        let heads = summary["cases"].as_array().unwrap();
        assert!(
            heads
                .iter()
                .all(|h| h["id"] == "TH" && h["step"].is_string()),
            "{heads:?}"
        );
        let joints: Vec<String> = summary["geometry"]["displacements"]
            .as_array()
            .unwrap()
            .iter()
            .map(|j| j.as_str().unwrap().to_string())
            .collect();
        let roof = joints
            .iter()
            .position(|j| j == "3")
            .expect("the joints listed");
        let s = full.case_steps.iter().find(|s| s.case.0 == "TH").unwrap();
        assert_eq!(s.rows.len(), 31);
        for (n, row) in s.history.iter().enumerate() {
            let bytes = step_displacements_of(0, n, &store).unwrap();
            assert_eq!(
                bytes.len(),
                8 + 8 * 6 * joints.len(),
                "row {n}: six values for each joint listed"
            );
            let at = 8 + 8 * (6 * roof);
            let ux = f64::from_le_bytes(bytes[at..at + 8].try_into().unwrap());
            assert!(
                (ux - row[0]).abs() <= 1e-12 * row[0].abs().max(1e-9),
                "row {n}: {ux} against {}",
                row[0]
            );
        }
    }

    #[test]
    fn buckling_factors_come_with_the_summary_and_shapes_from_the_folder_also_after_reopening() {
        // The example portal under a vertical load at its two top joints, a buckling case started on a nonlinear
        // case's end: the window's summary has its factors and the joints of its shapes, each shape comes from the
        // results folder (buckling/<k>.bin) equal to the solver's, and both come back with the saved results.
        let mut model = example();
        model["version"] = serde_json::json!(3);
        model["load_patterns"] = serde_json::json!([{ "id": "P", "node_loads": [{ "node": "2", "fz": -100 }, { "node": "3", "fz": -100 }] }]);
        model["load_cases"] = serde_json::json!([{ "id": "G", "loads": [{ "pattern": "P", "scale": 1 }], "nonlinear": {} }]);
        model["buckling_cases"] = serde_json::json!([
            { "id": "BK", "loads": [{ "pattern": "P", "scale": 1 }], "modes": 3 },
            { "id": "BK-G", "loads": [{ "pattern": "P", "scale": 1 }], "modes": 2, "stiffness_from": "G" }
        ]);
        let m: Model = serde_json::from_value(model.clone()).unwrap();
        let full = osab_engine::run(&m).unwrap();
        assert_eq!(full.buckling.len(), 2);
        let store = ResultsStore::default();
        let summary = json(&run_analysis(model.clone(), &store).unwrap());
        let check = |summary: &serde_json::Value, store: &ResultsStore| {
            let heads = summary["buckling"].as_array().unwrap();
            assert_eq!(heads.len(), full.buckling.len());
            for (k, (h, b)) in heads.iter().zip(&full.buckling).enumerate() {
                assert_eq!(h["id"], b.id.0.as_str());
                let joints: Vec<String> = h["joints"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|j| j.as_str().unwrap().to_string())
                    .collect();
                for (i, md) in b.modes.iter().enumerate() {
                    assert_eq!(
                        h["modes"][i],
                        serde_json::json!({ "mode": md.mode, "factor": md.factor })
                    );
                    assert!(
                        h["modes"][i].get("shape").is_none(),
                        "shapes are asked for one by one"
                    );
                    let bytes = buckling_shape_of(k, i, store).unwrap();
                    assert_eq!(&bytes[..4], b"OWB1");
                    let floats: Vec<f64> = bytes[8..]
                        .chunks(8)
                        .map(|c| f64::from_le_bytes(c.try_into().unwrap()))
                        .collect();
                    for d in &md.shape {
                        let at = 6 * joints.iter().position(|j| j == &d.node.0).unwrap();
                        let want = [
                            d.values.ux,
                            d.values.uy,
                            d.values.uz,
                            d.values.rx,
                            d.values.ry,
                            d.values.rz,
                        ];
                        assert_eq!(
                            floats[at..at + 6],
                            want,
                            "{} mode {} joint {}",
                            b.id,
                            md.mode,
                            d.node
                        );
                    }
                }
            }
            assert!(buckling_shape_of(full.buckling.len(), 0, store).is_err());
        };
        check(&summary, &store);
        let dir = std::env::temp_dir().join(format!("osab-gui-buckling-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("model.json");
        save_with_results(&path, model, true, &store).unwrap();
        drop(store);
        let fresh = ResultsStore::default();
        let reopened = json(
            &saved_results(&path, &fresh)
                .unwrap()
                .expect("the saved results open"),
        );
        assert_eq!(reopened["buckling"], summary["buckling"]);
        check(&reopened, &fresh);
        drop(fresh);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn only_the_help_documents_pages_open() {
        assert_eq!(
            document_folder("docs/user-guide/index.html"),
            Some("user-guide")
        );
        assert_eq!(
            document_folder("docs/reference/p-delta.html"),
            Some("reference")
        );
        assert_eq!(
            document_folder("docs/design-codes/index.html"),
            Some("design-codes")
        );
        assert_eq!(
            document_folder("docs/verification/index.html"),
            Some("verification")
        );
        for bad in [
            "index.html",
            "docs/other/index.html",
            "docs/user-guide/../../x.html",
            "docs/user-guide/a/b.html",
            "https://x/docs/user-guide/index.html",
            "docs/user-guide/index.js",
        ] {
            assert_eq!(document_folder(bad), None, "{bad}");
        }
    }

    #[test]
    fn record_files_read_as_the_engine_reads_them() {
        // The same cases as gui/src/tests/timeFunctions.test.ts (`RECORD_CASES`): the window's reader and the
        // engine's give the same numbers.
        use osab_solver::model::history::Columns::{TimeValue, Values};
        let cases: [(&str, usize, Option<usize>, _, Vec<f64>); 4] = [
            (
                "HEADER\nNPTS= 4, DT= .01\n0.1 0.2\n-0.3,4e-2\n",
                2,
                None,
                Values,
                vec![0.1, 0.2, -0.3, 0.04],
            ),
            (
                "1\t2\t3\r\n4 5 6\r\n",
                0,
                Some(4),
                Values,
                vec![1.0, 2.0, 3.0, 4.0],
            ),
            (
                "t a\n0 0\n0.5 1\n0.5 .5\n1 0\n",
                1,
                None,
                TimeValue,
                vec![0.0, 0.0, 0.5, 1.0, 0.5, 0.5, 1.0, 0.0],
            ),
            (
                "0 1 2 3 4 5\n",
                0,
                Some(2),
                TimeValue,
                vec![0.0, 1.0, 2.0, 3.0],
            ),
        ];
        for (text, skip, count, columns, want) in cases {
            assert_eq!(
                osab_engine::records::read_numbers(text, skip, count, Some(columns)).unwrap(),
                want,
                "{text}"
            );
        }
    }

    #[test]
    fn a_time_function_reads_its_record_file_from_beside_the_saved_model() {
        let dir = std::env::temp_dir().join(format!("osab-gui-records-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("records")).unwrap();
        std::fs::write(
            dir.join("records/R.txt"),
            "two header
lines
0.1 0.2 0.3
",
        )
        .unwrap();
        let model_path = dir.join("model.osab").to_string_lossy().into_owned();
        let f = |file: &str, copy: &[f64]| serde_json::json!({ "id": "R", "file": file, "skip": 2, "columns": "values", "dt": 0.01, "values": copy });
        // Found: its values read.
        let r = record_function(Some(model_path.clone()), f("records/R.txt", &[])).unwrap();
        assert_eq!(r.function["values"], serde_json::json!([0.1, 0.2, 0.3]));
        assert!(r.notes.is_empty());
        // By its name alone in the model's folder: not there, so not found; no copy: no values, a warning.
        let r = record_function(Some(model_path.clone()), f("elsewhere/S.txt", &[])).unwrap();
        assert!(r.function.get("values").is_none());
        assert!(
            r.notes[0].starts_with("Warning: time function R: the record file was not found"),
            "{:?}",
            r.notes
        );
        // Not found, with a copy: the copy, with a note.
        let r =
            record_function(Some(model_path.clone()), f("elsewhere/S.txt", &[1.0, 2.0])).unwrap();
        assert_eq!(r.function["values"], serde_json::json!([1.0, 2.0]));
        assert!(r.notes[0].contains("its copy inside the model is used"));
        // The model not saved: nothing looked for.
        let r = record_function(None, f("records/R.txt", &[])).unwrap();
        assert!(r.notes[0].contains("not saved yet"));
        // A picked file's path, from the model's folder.
        assert_eq!(
            record_path(
                model_path.clone(),
                dir.join("records")
                    .join("R.txt")
                    .to_string_lossy()
                    .into_owned()
            ),
            "records/R.txt"
        );
        assert_eq!(
            relative_path(
                Path::new("C:/a/b/models"),
                Path::new("C:/a/b/records/x.txt")
            ),
            "../records/x.txt"
        );
        assert_eq!(
            relative_path(Path::new("C:/a/b"), Path::new("D:/r/x.txt")),
            "D:/r/x.txt"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_model_with_a_record_file_runs_saves_and_reopens_its_results() {
        // The record is read at the run from beside the model; the saved results reopen (their model is the one
        // read with its record), and an edited record no longer matches them.
        let dir = std::env::temp_dir().join(format!("osab-gui-records-run-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("H.txt"),
            "0 0.1 -0.2
",
        )
        .unwrap();
        let path = dir.join("model.osab");
        let mut model = example();
        model["version"] = serde_json::json!(3);
        model["time_functions"] =
            serde_json::json!([{ "id": "H", "file": "H.txt", "columns": "values", "dt": 0.01 }]);
        std::fs::write(&path, serde_json::to_string(&model).unwrap()).unwrap();
        let store = ResultsStore::default();
        let summary = json(&run_analysis_from(model.clone(), Some(&path), &store).unwrap());
        assert!(!summary["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap().contains("time function")));
        save_with_results(&path, model.clone(), true, &store).unwrap();
        drop(store);
        let fresh = ResultsStore::default();
        assert!(
            saved_results(&path, &fresh).unwrap().is_some(),
            "the saved results belong to the model read with its record"
        );
        drop(fresh);
        std::fs::write(
            dir.join("H.txt"),
            "0 0.1 -0.3
",
        )
        .unwrap();
        let fresh = ResultsStore::default();
        assert!(
            saved_results(&path, &fresh).unwrap().is_none(),
            "an edited record does not match the saved results"
        );
        drop(fresh);
        // Not saved: its record is not looked for, and the run says so.
        let store = ResultsStore::default();
        let summary = json(&run_analysis_from(model, None, &store).unwrap());
        assert!(summary["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n.as_str().unwrap().contains("not saved yet")));
        drop(store);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn kinds_kept_in_memory_when_storing_is_off_and_deleted_on_request() {
        let store = ResultsStore::default();
        run_analysis(example(), &store).unwrap();
        STORE_DERIVED.store(false, std::sync::atomic::Ordering::Relaxed);
        let frames = kind_of(1, "frames", &store);
        STORE_DERIVED.store(true, std::sync::atomic::Ordering::Relaxed);
        let frames = frames.unwrap();
        {
            let lock = store.kept();
            let s = lock.as_ref().unwrap();
            assert!(!s.in_folder(1, "frames"));
        }
        assert_eq!(kind_of(1, "frames", &store).unwrap(), frames);
        // Stored now (asked with storing on), then deleted: worked out again, the same.
        make_in(&[1], "frames", &store, &mut |_, _| {}).unwrap();
        delete_results_kinds(&store);
        assert!(!store.kept().as_ref().unwrap().in_folder(1, "frames"));
        assert_eq!(kind_of(1, "frames", &store).unwrap(), frames);
    }

    fn delete_results_kinds(store: &ResultsStore) {
        store.kept().as_mut().unwrap().delete_derived().unwrap();
    }

    #[test]
    fn save_then_open_gives_the_same_model() {
        let dir = std::env::temp_dir().join(format!("osab-gui-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("portal.json");
        let mut m = example();
        m["gui"] = serde_json::json!({"grid": {"x": [{"label": "A", "coord": 0}]}});
        // The app's own fields (labels, special joints) are kept as they are.
        m["nodes"][0]["label"] = serde_json::json!("J1");
        m["nodes"][0]["special"] = serde_json::json!(true);
        m["frames"][0]["label"] = serde_json::json!("C1");
        let store = ResultsStore::default();
        save_with_results(&path, m.clone(), false, &store).unwrap();
        let opened = open_model(path.display().to_string()).unwrap();
        assert_eq!(opened, m);
        let first = std::fs::read_to_string(&path).unwrap();
        save_with_results(&path, opened, false, &store).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), first);
        assert_eq!(
            open_model(dir.join("missing.json").display().to_string())
                .unwrap_err()
                .kind,
            "io"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn acceptance_matches_folder_command_and_clears_with_derived() {
        let mut model: serde_json::Value = serde_json::json!({
            "version": 5,
            "units": { "force": "kN", "length": "m" },
            "materials": [{ "id": "S", "E": 200e6, "nu": 0.3, "weight": 78.5 }],
            "sections": [{ "id": "R", "A": 0.05, "I22": 1e-4, "I33": 1e-4, "J": 1e-4 }],
            "nodes": [
                { "id": "1", "x": 0, "y": 0, "z": 0 },
                { "id": "2", "x": 0, "y": 0, "z": 3 }
            ],
            "hinge_properties": [{
                "id": "H1",
                "type": "moment-rotation",
                "direction": "M3",
                "relative": { "moment": false, "rotation": false },
                "points": [[0.0, 20.0], [0.02, 25.0]],
                "beyond_last": "extrapolate",
                "hysteresis": "kinematic",
                "limits": { "IO": 0.002, "LS": 0.05 }
            }],
            "frames": [{
                "id": "C1",
                "type": "frame",
                "nodes": ["1", "2"],
                "material": "S",
                "section": "R",
                "hinges": [{ "at": 0.0, "property": "H1" }]
            }],
            "supports": [
                { "node": "1", "fix": "fixed" },
                { "node": "2", "fix": ["uy", "uz", "rx", "rz"] }
            ],
            "spectrum_functions": [{ "id": "SP", "damping": 0.05, "points": [[0.0, 1.0], [2.0, 1.0]] }],
            "time_functions": [{ "id": "TF", "points": [[0.0, 0.0], [0.05, 50.0], [0.10, 50.0], [0.15, 0.0]] }],
            "ground_motions": [{ "id": "GM1", "h1": "TF", "unit": 1.0, "scale": 1.0 }],
            "history_cases": [{
                "id": "TH1",
                "type": "direct",
                "nonlinear": true,
                "loads": [{ "motion": "GM1" }],
                "steps": { "count": 15, "dt": 0.01 }
            }],
            "load_combinations": [{
                "id": "MEAN_SET",
                "type": "mean",
                "of": "peaks",
                "items": [{ "case": "TH1", "scale": 1.0 }]
            }],
            "record_sets": [{
                "id": "RS1",
                "motions": ["GM1"],
                "target": { "function": "SP", "scale": 1.0 },
                "periods": [0.2, 2.0],
                "mean": "MEAN_SET"
            }],
            "limit_states": [{ "id": "IO" }, { "id": "LS" }],
            "acceptance": {
                "checks": [{
                    "id": "C_IO",
                    "quantity": "components",
                    "over": "MEAN_SET",
                    "statistic": "mean",
                    "limit_state": "IO"
                }]
            }
        });
        let store = ResultsStore::default();
        let _summary = run_analysis(model.clone(), &store).unwrap();
        let via_backend = acceptance_of(Some(model.clone()), &store, true).unwrap();

        // Compare field-for-field against a fresh uncached engine evaluation on the same folder
        // (not reading back the acceptance.json just written), and confirm use_cache=false leaves
        // the cached acceptance.json intact on disk.
        let dir = store.kept().as_ref().unwrap().dir().to_path_buf();
        assert!(dir.join("acceptance.json").is_file());
        let mut cli_folder = osab_engine::store::Stored::open(&dir).unwrap();
        let stored_model = cli_folder.model().unwrap();
        let via_cli = serde_json::to_value(
            osab_engine::store::acceptance_for_model(&mut cli_folder, &stored_model, false, false)
                .unwrap(),
        )
        .unwrap();
        assert!(dir.join("acceptance.json").is_file());
        assert_eq!(via_backend, via_cli);
        assert_eq!(via_backend["checks"].as_array().unwrap().len(), 1);
        assert!(!via_backend["cases"].as_array().unwrap().is_empty());

        // Delete Derived Results removes acceptance.json; asking again rebuilds the exact same result.
        delete_results_kinds(&store);
        assert!(!dir.join("acceptance.json").is_file());
        let rebuilt = acceptance_of(Some(model.clone()), &store, true).unwrap();
        assert_eq!(rebuilt, via_cli);
        assert!(dir.join("acceptance.json").is_file());

        // Editing a limit without a new run must not return stale ratios.
        model["hinge_properties"][0]["limits"]["IO"] = serde_json::json!(0.001);
        let updated = acceptance_of(Some(model), &store, true).unwrap();
        let r0 = via_backend["checks"][0]["largest_ratio"].as_f64().unwrap();
        let r1 = updated["checks"][0]["largest_ratio"].as_f64().unwrap();
        assert!(
            (r1 - 2.0 * r0).abs() <= 1e-9 * r1.abs().max(1.0),
            "r0={r0}, r1={r1}"
        );
    }

    #[test]
    fn acceptance_of_edited_model_matches_acceptance_for_model() {
        let mut model = serde_json::json!({
            "version": 5,
            "units": { "force": "kN", "length": "m" },
            "stories": [
                { "id": "Base", "z": 0.0 },
                { "id": "Story1", "z": 3.0 }
            ],
            "materials": [{ "id": "S", "E": 200e6, "nu": 0.3, "weight": 78.5 }],
            "sections": [{ "id": "R", "A": 0.05, "I22": 1e-4, "I33": 1e-4, "J": 1e-4 }],
            "nodes": [
                { "id": "1", "x": 0, "y": 0, "z": 0 },
                { "id": "2", "x": 0, "y": 0, "z": 3 }
            ],
            "frames": [{ "id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "R" }],
            "supports": [
                { "node": "1", "fix": "fixed" },
                { "node": "2", "fix": ["uy", "uz", "rx", "rz"] }
            ],
            "spectrum_functions": [{ "id": "SP", "damping": 0.05, "points": [[0.0, 1.0], [2.0, 1.0]] }],
            "time_functions": [{ "id": "TF", "points": [[0.0, 0.0], [0.05, 50.0], [0.10, 50.0], [0.15, 0.0]] }],
            "ground_motions": [{ "id": "GM1", "h1": "TF", "unit": 1.0, "scale": 1.0 }],
            "history_cases": [{
                "id": "TH1",
                "type": "direct",
                "nonlinear": true,
                "loads": [{ "motion": "GM1" }],
                "steps": { "count": 15, "dt": 0.01 }
            }],
            "load_combinations": [{
                "id": "MEAN_SET",
                "type": "mean",
                "of": "peaks",
                "items": [{ "case": "TH1", "scale": 1.0 }]
            }],
            "record_sets": [{
                "id": "RS1",
                "motions": ["GM1"],
                "target": { "function": "SP", "scale": 1.0 },
                "periods": [0.2, 2.0],
                "mean": "MEAN_SET"
            }],
            "acceptance": {
                "checks": [{
                    "id": "DRIFT",
                    "quantity": "story_drift",
                    "limit": 0.02,
                    "over": "MEAN_SET",
                    "statistic": "mean"
                }]
            }
        });
        let store = ResultsStore::default();
        let _summary = run_analysis(model.clone(), &store).unwrap();
        let cached = acceptance_of(Some(model.clone()), &store, true).unwrap();
        let dir = store.kept().as_ref().unwrap().dir().to_path_buf();
        assert!(dir.join("acceptance.json").is_file());

        // Edit the drift check limit without re-running; acceptance_of must evaluate against the edited
        // model (matching acceptance_for_model on the same folder) instead of reading acceptance.json.
        model["acceptance"]["checks"][0]["limit"] = serde_json::json!(0.01);
        let via_backend = acceptance_of(Some(model.clone()), &store, true).unwrap();
        let edited_model: osab_solver::Model = serde_json::from_value(model).unwrap();
        let mut folder = osab_engine::store::Stored::open(&dir).unwrap();
        let via_engine = serde_json::to_value(
            osab_engine::store::acceptance_for_model(&mut folder, &edited_model, false, false)
                .unwrap(),
        )
        .unwrap();
        assert_eq!(via_backend, via_engine);
        assert_ne!(via_backend, cached);
    }

    #[test]
    fn orient_model_applies_the_end_order() {
        let mut m = example();
        m["frames"][1]["nodes"] = serde_json::json!(["3", "2"]);
        let o = orient_model(m).unwrap();
        // The beam was given right-to-left; end i becomes the left (lower X) node.
        assert_eq!(o.reversed, vec![osab_solver::Id::from("2")]);
        assert_eq!(o.model.frames[1].nodes[0], osab_solver::Id::from("2"));
    }

    #[test]
    fn run_log_records_nonlinear_history_progress_lines() {
        let model = serde_json::json!({
            "version": 5,
            "units": { "force": "kN", "length": "m" },
            "materials": [{ "id": "S", "E": 200e6, "nu": 0.3, "weight": 78.5 }],
            "sections": [{ "id": "R", "A": 0.05, "I22": 1e-4, "I33": 1e-4, "J": 1e-4 }],
            "nodes": [
                { "id": "1", "x": 0, "y": 0, "z": 0 },
                { "id": "2", "x": 0, "y": 0, "z": 3 }
            ],
            "frames": [{ "id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "R" }],
            "supports": [{ "node": "1", "fix": "fixed" }],
            "masses": [{ "node": "2", "ux": 10.0 }],
            "time_functions": [{ "id": "TF", "dt": 0.01, "values": [0.0, 2.0, 0.0, 0.0, 0.0, 0.0] }],
            "history_cases": [{
                "id": "NL_TH",
                "type": "direct",
                "nonlinear": true,
                "loads": [{ "dir": "X", "function": "TF" }],
                "steps": { "count": 5, "dt": 0.01 }
            }]
        });
        let dir = std::env::temp_dir().join(format!("osab-progress-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let model_path = dir.join("model.osab");
        let log_path = model_path.with_extension("log");
        let captured = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = captured.clone();
        let log = run_log_to(
            move |line| {
                sink.lock().unwrap().push(line.to_string());
            },
            Some(&model_path),
        );
        let store = ResultsStore::default();
        run_analysis_logged(model, Some(&model_path), &store, log).unwrap();
        let lines = captured.lock().unwrap();
        let progress_lines: Vec<&String> = lines
            .iter()
            .filter(|l| l.contains("NL_TH") && l.contains("iterations") && l.contains("unbalance"))
            .collect();
        assert!(
            progress_lines.len() >= 5,
            "expected at least 5 progress lines in emitted log, got {}: {:?}",
            progress_lines.len(),
            *lines
        );
        let disk_log = std::fs::read_to_string(&log_path).unwrap();
        assert!(disk_log.contains("NL_TH") && disk_log.contains("unbalance"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stopped_and_resumed_history_matches_unstopped_results_folder() {
        // Multi-story nonlinear direct history with a plastic link, monitor, and snapshots:
        // stopping mid-run writes a restart point, and resuming writes the same results folder as an unstopped run.
        let model = serde_json::json!({
            "version": 5,
            "units": { "force": "kN", "length": "m" },
            "materials": [{ "id": "S", "E": 200e6, "nu": 0.3, "weight": 78.5 }],
            "sections": [{ "id": "R", "A": 0.02, "I22": 2e-4, "I33": 2e-4, "J": 2e-4 }],
            "nodes": [
                { "id": "1", "x": 0, "y": 0, "z": 0 },
                { "id": "2", "x": 0, "y": 0, "z": 3 },
                { "id": "3", "x": 0, "y": 0, "z": 6 },
                { "id": "4", "x": 1, "y": 0, "z": 3 }
            ],
            "frames": [
                { "id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "R" },
                { "id": "C2", "type": "frame", "nodes": ["2", "3"], "material": "S", "section": "R" }
            ],
            "link_properties": [{
                "id": "PL",
                "type": "linear",
                "k": { "U1": 5000.0 },
                "nonlinear": {
                    "U1": {
                        "law": "plastic",
                        "hysteresis": "kinematic",
                        "points": [[-0.05, -25.0], [-0.002, -10.0], [0.0, 0.0], [0.002, 10.0], [0.05, 25.0]]
                    }
                }
            }],
            "links": [{ "id": "L1", "type": "linear", "nodes": ["4", "2"], "property": "PL" }],
            "supports": [
                { "node": "1", "fix": "fixed" },
                { "node": "4", "fix": "fixed" }
            ],
            "masses": [
                { "node": "2", "ux": 10.0, "uy": 10.0 },
                { "node": "3", "ux": 10.0, "uy": 10.0 }
            ],
            "monitors": [{ "id": "top", "joint": "3", "dof": "UX" }],
            "time_functions": [{
                "id": "TF",
                "points": [[0.0, 0.0], [0.05, 18.0], [0.10, -22.0], [0.15, 14.0], [0.20, 0.0]]
            }],
            "history_cases": [{
                "id": "NL_TH",
                "type": "direct",
                "nonlinear": true,
                "factor": "kept",
                "loads": [{ "dir": "X", "function": "TF" }],
                "steps": { "count": 20, "dt": 0.01 },
                "substeps": { "max": 0.005, "min": 1e-6 },
                "output": { "snapshots": { "times": [0.05, 0.15], "at_peak_of": ["top"] } }
            }]
        });

        let root =
            std::env::temp_dir().join(format!("osab-stop-resume-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir_base = root.join("base");
        let dir_res = root.join("resumed");
        std::fs::create_dir_all(&dir_base).unwrap();
        std::fs::create_dir_all(&dir_res).unwrap();
        let path_base = dir_base.join("model.osab");
        let path_res = dir_res.join("model.osab");

        // 1. Unstopped baseline.
        let store_base = ResultsStore::default();
        let sum_base = json(
            &run_analysis_with(
                model.clone(),
                Some(&path_base),
                &store_base,
                osab_solver::log::RunLog::default(),
                Arc::new(AtomicBool::new(false)),
                false,
                None,
            )
            .unwrap(),
        );

        // 2. Run stopped after the 4th progress line.
        let stop_flag = Arc::new(AtomicBool::new(false));
        let stop_trigger = stop_flag.clone();
        let seen = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen_c = seen.clone();
        let log_stop = run_log_to(
            move |line| {
                if line.contains("NL_TH")
                    && line.contains("iterations")
                    && seen_c.fetch_add(1, Ordering::Relaxed) >= 3
                {
                    stop_trigger.store(true, Ordering::Release);
                }
            },
            Some(&path_res),
        );
        let store_res = ResultsStore::default();
        let err = run_analysis_with(
            model.clone(),
            Some(&path_res),
            &store_res,
            log_stop,
            stop_flag,
            true,
            None,
        )
        .unwrap_err();
        assert_eq!(err.kind, "stopped", "expected stopped error, got {err:?}");
        let res_folder = results_store::results_dir(&path_res);
        assert!(
            results_store::has_restart_points(&res_folder),
            "stopped run must leave a restart point in {}",
            res_folder.display()
        );

        // 3. Resume from the restart point.
        let resumed_lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let rl = resumed_lines.clone();
        let log_resume = run_log_to(
            move |line| {
                rl.lock().unwrap().push(line.to_string());
            },
            Some(&path_res),
        );
        let sum_res = json(
            &run_analysis_with(
                model.clone(),
                Some(&path_res),
                &store_res,
                log_resume,
                Arc::new(AtomicBool::new(false)),
                true,
                None,
            )
            .unwrap(),
        );
        let lines = resumed_lines.lock().unwrap().clone();
        assert!(
            lines.iter().any(|l| {
                l.starts_with("History case NL_TH: resuming from its restart point at ")
                    && l.ends_with(" s")
            }),
            "expected per-case resume log line with time in seconds, got: {lines:?}"
        );
        assert!(
            !results_store::has_restart_points(&res_folder),
            "finished run must clean up restart files"
        );
        assert_eq!(sum_base, sum_res, "summary must match unstopped run");

        // Compare every file in the results folder (index.json, u.bin, cases/0/steps.bin, hist.bin, etc.).
        let base_folder = results_store::results_dir(&path_base);
        fn collect_files(
            root: &Path,
            dir: &Path,
            out: &mut std::collections::BTreeMap<String, Vec<u8>>,
        ) {
            for e in std::fs::read_dir(dir).unwrap() {
                let e = e.unwrap();
                let p = e.path();
                if p.is_dir() {
                    collect_files(root, &p, out);
                } else {
                    let rel = p
                        .strip_prefix(root)
                        .unwrap()
                        .to_string_lossy()
                        .replace('\\', "/");
                    out.insert(rel, std::fs::read(&p).unwrap());
                }
            }
        }
        let mut f_base = std::collections::BTreeMap::new();
        let mut f_res = std::collections::BTreeMap::new();
        collect_files(&base_folder, &base_folder, &mut f_base);
        collect_files(&res_folder, &res_folder, &mut f_res);
        assert_eq!(
            f_base.keys().collect::<Vec<_>>(),
            f_res.keys().collect::<Vec<_>>(),
            "results folder file lists differ"
        );
        for (k, v) in &f_base {
            assert_eq!(
                v, &f_res[k],
                "file {k} differs between unstopped and resumed runs"
            );
        }

        // 4. Refused restart point (different build): logged, recorded in run notes, and runs from zero.
        let dir_refused = root.join("refused");
        std::fs::create_dir_all(&dir_refused).unwrap();
        let path_refused = dir_refused.join("model.osab");
        let stop_flag2 = Arc::new(AtomicBool::new(false));
        let stop_trigger2 = stop_flag2.clone();
        let seen2 = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let seen2_c = seen2.clone();
        let log_stop2 = run_log_to(
            move |line| {
                if line.contains("NL_TH")
                    && line.contains("iterations")
                    && seen2_c.fetch_add(1, Ordering::Relaxed) >= 3
                {
                    stop_trigger2.store(true, Ordering::Release);
                }
            },
            Some(&path_refused),
        );
        let store_refused = ResultsStore::default();
        let err2 = run_analysis_with(
            model.clone(),
            Some(&path_refused),
            &store_refused,
            log_stop2,
            stop_flag2,
            true,
            None,
        )
        .unwrap_err();
        assert_eq!(err2.kind, "stopped");
        let refused_folder = results_store::results_dir(&path_refused);
        let restart_file = refused_folder.join("cases/0/restart.bin");
        assert!(restart_file.is_file(), "expected restart.bin in cases/0");

        // Alter point.build.version in slot 0 and update its CRC-32 so the slot is valid but from another build.
        fn crc32_ieee(chunks: &[&[u8]]) -> u32 {
            let mut crc: u32 = 0xffff_ffff;
            for chunk in chunks {
                for &b in *chunk {
                    crc ^= u32::from(b);
                    for _ in 0..8 {
                        let mask = (crc & 1).wrapping_neg();
                        crc = (crc >> 1) ^ (0xedb8_8320 & mask);
                    }
                }
            }
            !crc
        }
        let raw_bin = std::fs::read(&restart_file).unwrap();
        assert!(raw_bin.starts_with(b"OWR"), "expected a restart tag");
        let payload_len = u64::from_le_bytes(raw_bin[12..20].try_into().unwrap()) as usize;
        assert!(
            24 + payload_len <= 65536,
            "expected single-page test restart payload"
        );
        let orig_payload = &raw_bin[24..24 + payload_len];
        assert_eq!(
            crc32_ieee(&[&raw_bin[0..4], &raw_bin[4..20], orig_payload]).to_le_bytes(),
            raw_bin[20..24],
            "CRC-32 helper must match engine record_crc"
        );
        let mut point: serde_json::Value = serde_json::from_slice(orig_payload).unwrap();
        point["build"]["version"] = serde_json::json!("0.0.0-other");
        let new_payload = serde_json::to_vec(&point).unwrap();
        assert!(24 + new_payload.len() <= 65536);
        let mut patched = vec![0u8; 24 + new_payload.len()];
        patched[0..4].copy_from_slice(&raw_bin[0..4]);
        patched[4..12].copy_from_slice(&raw_bin[4..12]);
        patched[12..20].copy_from_slice(&(new_payload.len() as u64).to_le_bytes());
        let new_crc = crc32_ieee(&[&patched[0..4], &patched[4..20], &new_payload]);
        patched[20..24].copy_from_slice(&new_crc.to_le_bytes());
        patched[24..].copy_from_slice(&new_payload);
        std::fs::write(&restart_file, &patched).unwrap();

        let refused_lines = Arc::new(Mutex::new(Vec::<String>::new()));
        let rfl = refused_lines.clone();
        let log_refused = run_log_to(
            move |line| {
                rfl.lock().unwrap().push(line.to_string());
            },
            Some(&path_refused),
        );
        let sum_refused = json(
            &run_analysis_with(
                model.clone(),
                Some(&path_refused),
                &store_refused,
                log_refused,
                Arc::new(AtomicBool::new(false)),
                true,
                None,
            )
            .unwrap(),
        );
        let expected_notice = "History case NL_TH: its restart point was written by another program file or version of OSAB. It starts again from zero.";
        let rlines = refused_lines.lock().unwrap().clone();
        assert!(
            rlines.iter().any(|l| l == expected_notice),
            "expected refusal notice in log, got: {rlines:?}"
        );
        assert!(
            !rlines
                .iter()
                .any(|l| l.contains("resuming from its restart point")),
            "refused restart must not log resuming, got: {rlines:?}"
        );
        let notes = sum_refused["notes"]
            .as_array()
            .expect("summary notes array");
        assert!(
            notes.iter().any(|n| n.as_str() == Some(expected_notice)),
            "expected refusal notice in run notes (Analysis Messages), got: {notes:?}"
        );
        assert_eq!(
            sum_base["cases"], sum_refused["cases"],
            "refused restart must complete a full run matching baseline cases"
        );

        drop(store_base);
        drop(store_res);
        drop(store_refused);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn generated_hinges_and_applied_wall_hinge_commands() {
        let m = serde_json::json!({
            "version": 5,
            "units": { "force": "N", "length": "mm" },
            "dimension": "3D",
            "materials": [
                {
                    "id": "C30", "type": "concrete", "E": 25000.0, "nu": 0.2, "fc": 30.0,
                    "nonlinear": { "hysteresis": "concrete", "points": [[-0.003, -30.0], [-0.002, -30.0], [0.0, 0.0], [0.0001, 2.0]] }
                },
                {
                    "id": "S500", "type": "steel", "E": 200000.0, "nu": 0.3, "fy": 500.0,
                    "nonlinear": { "hysteresis": "kinematic", "points": [[-0.05, -550.0], [-0.0025, -500.0], [0.0, 0.0], [0.0025, 500.0], [0.05, 550.0]] }
                }
            ],
            "sections": [],
            "area_sections": [
                { "id": "W200", "type": "shell-thin", "material": "C30", "thickness": 200.0, "property_type": "wall" }
            ],
            "nodes": [
                { "id": "1", "x": 0.0, "y": 0.0, "z": 0.0 },
                { "id": "2", "x": 3000.0, "y": 0.0, "z": 0.0 },
                { "id": "3", "x": 3000.0, "y": 0.0, "z": 3000.0 },
                { "id": "4", "x": 0.0, "y": 0.0, "z": 3000.0 }
            ],
            "frames": [],
            "areas": [
                { "id": "A1", "nodes": ["1", "2", "3", "4"], "section": "W200", "hinges": [{ "property": "FW" }] }
            ],
            "hinge_rules": [{
                "id": "FW",
                "type": "fiber-wall",
                "layout": "even",
                "thickness": { "from": "section" },
                "vertical": 0.005,
                "strips": { "concrete": 7, "steel": 6 },
                "concrete": { "from": "section" },
                "steel": "S500",
                "bars_out_of_concrete": true
            }],
            "supports": [],
            "load_patterns": [],
            "load_cases": []
        });
        let rep = generated_hinges(m.clone()).unwrap();
        assert_eq!(rep.generated.len(), 1);
        assert_eq!(rep.generated[0].name, "FW (t 200, c C30)");
        assert!(rep.errors.is_empty());

        let app = applied_wall_hinge(m.clone(), "A1".into(), "FW".into()).unwrap();
        assert_eq!(app.generated_name.as_deref(), Some("FW (t 200, c C30)"));
        assert!((app.width - 3000.0).abs() < 1e-6);
        assert!((app.thickness - 200.0).abs() < 1e-6);

        let mut bad = m;
        bad["hinge_rules"][0]
            .as_object_mut()
            .unwrap()
            .remove("concrete");
        let bad_rep = generated_hinges(bad.clone()).unwrap();
        assert!(bad_rep.generated.is_empty());
        assert!(bad_rep
            .errors
            .iter()
            .any(|e| e.message.contains("give the concrete material")));
        let err = applied_wall_hinge(bad, "A1".into(), "FW".into()).unwrap_err();
        assert!(err.message.contains("give the concrete material"));

        // Legacy wall_reinforcement model migrates through the same binding.
        let old = serde_json::json!({
            "version": 4,
            "units": { "force": "kN", "length": "m" },
            "dimension": "3D",
            "materials": [
                {
                    "id": "C30", "type": "concrete", "E": 25e6, "nu": 0.2, "fc": 30000.0,
                    "nonlinear": { "hysteresis": "concrete", "points": [[-0.003, -30000.0], [-0.002, -30000.0], [0.0, 0.0], [0.0001, 2000.0]] }
                },
                {
                    "id": "S500", "type": "steel", "E": 200e6, "nu": 0.3, "fy": 500000.0,
                    "nonlinear": { "hysteresis": "kinematic", "points": [[-0.05, -550000.0], [-0.0025, -500000.0], [0.0, 0.0], [0.0025, 500000.0], [0.05, 550000.0]] }
                }
            ],
            "sections": [],
            "area_sections": [{
                "id": "W200", "type": "shell-thin", "material": "C30", "thickness": 0.2, "property_type": "wall",
                "wall_reinforcement": { "vertical": 0.005, "concrete": "C30", "steel": "S500" }
            }],
            "nodes": [
                { "id": "1", "x": 0.0, "y": 0.0, "z": 0.0 },
                { "id": "2", "x": 3.0, "y": 0.0, "z": 0.0 },
                { "id": "3", "x": 3.0, "y": 0.0, "z": 3.0 },
                { "id": "4", "x": 0.0, "y": 0.0, "z": 3.0 }
            ],
            "frames": [],
            "areas": [{ "id": "A1", "nodes": ["1", "2", "3", "4"], "section": "W200" }],
            "supports": [],
            "load_patterns": [],
            "load_cases": []
        });
        let old_rep = generated_hinges(old.clone()).unwrap();
        let mig = old_rep
            .migrated
            .expect("legacy walls return migrated library form");
        assert_eq!(mig.hinge_rules.len(), 1);
        assert_eq!(mig.hinge_rules[0].id.0, "W200/fibers");
        assert_eq!(old_rep.generated.len(), 1);
        let old_app = applied_wall_hinge(old, "A1".into(), "W200/fibers".into()).unwrap();
        assert_eq!(old_app.fibers.len(), 13);
    }
}
