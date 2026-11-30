//! OSAB desktop app: the Tauri window plus the commands the web UI calls.
//! The commands are thin wrappers around `osab_mesh::api` (mesh step, then the solver) and
//! `osab_solver::api`; errors go back to the UI as data. The results stay here (`results_store`): the UI
//! gets a summary and asks for each kind of each case it shows.

mod case_codec;
mod kinds;
mod results_store;

use std::path::Path;

use osab_solver::api::{self, ErrorReport, Oriented};
use osab_solver::Model;
use results_store::{Collector, ResultsStore};
use serde_json::value::RawValue;

type Store<'a> = tauri::State<'a, ResultsStore>;

/// Meshes, checks and analyses the model (runs off the UI thread). Returns the results' summary.
#[tauri::command(async)]
fn analyze(
    model: serde_json::Value,
    force: Option<bool>,
    store: Store,
) -> Result<Box<RawValue>, ErrorReport> {
    // `force`: go on even when the estimate says the analysis will not fit in memory (*Run anyway* was
    // chosen in the app). Only for this run.
    osab_solver::memory::set_force(force.unwrap_or(false));
    let r = run_analysis(model, &store);
    osab_solver::memory::set_force(false);
    r
}

/// The run: primary results only, each case into a results folder as the solver hands it on; the
/// window's summary at the end (with the first load case's other kinds, which give the objects).
fn run_analysis(
    model: serde_json::Value,
    store: &ResultsStore,
) -> Result<Box<RawValue>, ErrorReport> {
    // The previous results go first: their folder is removed with them.
    *store.0.lock().unwrap() = None;
    static RUN: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let run = RUN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir =
        std::env::temp_dir().join(format!("osab-results-{}-{run}.results", std::process::id()));
    let model: Model = serde_json::from_value(model)
        .map_err(|e| ErrorReport::from(osab_solver::Error::Json(e)))?;
    let mut collect = Collector::new(dir, &model)?;
    // The other kinds are worked out when the window asks for them.
    osab_solver::later::set_at_run(&[]);
    let rest = osab_mesh::run_each(&model, None, &mut |c| {
        collect.push(c);
        Ok(())
    });
    osab_solver::later::reset_at_run();
    let stored = collect.finish(&model, rest.map_err(ErrorReport::from)?)?;
    let summary = stored.summary.clone();
    *store.0.lock().unwrap() = Some(stored);
    Ok(summary)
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
    match store.0.lock().unwrap().as_mut() {
        Some(s) => s.case_kind(index, kind, keep),
        None => Err(no_results(index)),
    }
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
        match store.0.lock().unwrap().as_mut() {
            Some(s) => s.make(i, kind, keep)?,
            None => return Err(no_results(i)),
        }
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
    match store.0.lock().unwrap().as_mut() {
        Some(s) => s.delete_derived(),
        None => Ok(()),
    }
}

/// One mode's shape (its index in the summary's modes) of the results kept here.
#[tauri::command(async)]
fn result_mode(index: usize, store: Store) -> Result<tauri::ipc::Response, ErrorReport> {
    mode_of(index, &store).map(tauri::ipc::Response::new)
}

fn mode_of(index: usize, store: &ResultsStore) -> Result<Vec<u8>, ErrorReport> {
    match store.0.lock().unwrap().as_ref() {
        Some(s) => s.mode(index),
        None => Err(ErrorReport::io(format!(
            "no shape for mode {}: run the analysis again",
            index + 1
        ))),
    }
}

/// Deletes the results of the cases at `indices` (the summary's order) and, with `modal`, the modal
/// results (Analyze > Load Cases to Run).
#[tauri::command(async)]
fn delete_results(indices: Vec<usize>, modal: bool, store: Store) {
    delete_results_in(&indices, modal, &store);
}

fn delete_results_in(indices: &[usize], modal: bool, store: &ResultsStore) {
    if let Some(s) = store.0.lock().unwrap().as_mut() {
        s.delete(indices, modal);
    }
}

/// The saved results of the model file at `path` when they belong to it (then kept here as the current
/// results); none otherwise.
#[tauri::command(async)]
fn open_results(path: String, store: Store) -> Result<Option<Box<RawValue>>, ErrorReport> {
    saved_results(Path::new(&path), &store)
}

fn saved_results(path: &Path, store: &ResultsStore) -> Result<Option<Box<RawValue>>, ErrorReport> {
    let model = read_model(path)?;
    let Some(stored) = results_store::load(path, &model) else {
        return Ok(None);
    };
    let summary = stored.summary.clone();
    *store.0.lock().unwrap() = Some(stored);
    Ok(Some(summary))
}

/// The analysis mesh only (View > Show Analysis Mesh before a run).
#[tauri::command(async)]
fn mesh_model(model: serde_json::Value) -> Result<osab_mesh::api::MeshView, ErrorReport> {
    osab_mesh::api::mesh_value(model)
}

/// The analysis' memory need before a run (Check Model shows it).
#[tauri::command(async)]
fn estimate_memory(
    model: serde_json::Value,
) -> Result<osab_mesh::api::MemoryEstimate, ErrorReport> {
    osab_mesh::api::estimate_value(model)
}

/// The automatic stiff zones' outlines (the model view draws them).
#[tauri::command(async)]
fn stiff_zones(model: serde_json::Value) -> Result<Vec<osab_mesh::api::StiffZone>, ErrorReport> {
    osab_mesh::api::stiff_zones_value(model)
}

/// Applies the frame end-order rule, mirroring member loads of reversed members.
#[tauri::command]
fn orient_model(model: serde_json::Value) -> Result<Oriented, ErrorReport> {
    api::orient_value(model)
}

/// A section shape's properties and outline (Define > Frame Sections shows them).
#[tauri::command]
fn section_shape(
    input: serde_json::Value,
) -> Result<osab_mesh::section::SectionProps, ErrorReport> {
    osab_mesh::section::section_value(input)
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
#[tauri::command]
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
    std::fs::write(&path, data).map_err(|e| ErrorReport::io(format!("cannot write {path}: {e}")))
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
    osab_mesh::section::section_list()
}

/// A spectrum function's points (Define > Functions > Response Spectrum draws them).
#[tauri::command]
fn spectrum_function(function: serde_json::Value) -> Result<api::SpectrumPoints, ErrorReport> {
    api::spectrum_value(function)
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
    std::fs::write(path, text + "\n")
        .map_err(|e| ErrorReport::io(format!("cannot save {}: {e}", path.display())))?;
    if with_results {
        if let Some(stored) = store.0.lock().unwrap().as_mut() {
            // Fingerprinted as the file reads back, so reopening it finds them.
            results_store::save(path, &read_model(path)?, stored)?;
        }
    }
    Ok(())
}

fn read_text(path: &Path) -> Result<String, ErrorReport> {
    std::fs::read_to_string(path)
        .map_err(|e| ErrorReport::io(format!("cannot open {}: {e}", path.display())))
}

fn read_model(path: &Path) -> Result<Model, ErrorReport> {
    api::parse_model(&read_text(path)?)
}

pub fn run() {
    // Every core for the analysis: the results are the same on any number of threads.
    osab_solver::parallel::set_threads(0);
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(ResultsStore::default())
        .invoke_handler(tauri::generate_handler![
            analyze,
            result_kind,
            make_results,
            stop_results,
            results_settings,
            delete_derived,
            result_mode,
            delete_results,
            open_results,
            mesh_model,
            stiff_zones,
            estimate_memory,
            orient_model,
            spectrum_function,
            section_shape,
            section_list,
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
        let full = osab_mesh::run(&m).unwrap();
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
        // combinations (B26), P-Delta (B70), cracked floor cases (probe p8).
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
            let full = osab_mesh::run(&m).unwrap();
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
        let modal = osab_mesh::run(&m).unwrap().modal.unwrap();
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
        let dir = store.0.lock().unwrap().as_ref().unwrap().folder_dir();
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
        let again = |store: &ResultsStore| {
            store
                .0
                .lock()
                .unwrap()
                .as_mut()
                .unwrap()
                .case_kind(0, "frames", false)
        };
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
        let summary = json(&store.0.lock().unwrap().as_ref().unwrap().summary);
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
    fn the_runs_results_folder_goes_when_the_store_is_cleared() {
        // A run's results live in the temporary folder until the app closes (`ResultsStore::clear` on exit).
        let store = ResultsStore::default();
        run_analysis(example(), &store).unwrap();
        let dir = store.0.lock().unwrap().as_ref().unwrap().folder_dir();
        assert!(dir.exists());
        store.clear();
        assert!(store.0.lock().unwrap().is_none());
        assert!(
            !dir.exists(),
            "the run's own folder is removed with the results"
        );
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
            let lock = store.0.lock().unwrap();
            let s = lock.as_ref().unwrap();
            assert!(!s.in_folder(1, "frames"));
        }
        assert_eq!(kind_of(1, "frames", &store).unwrap(), frames);
        // Stored now (asked with storing on), then deleted: worked out again, the same.
        make_in(&[1], "frames", &store, &mut |_, _| {}).unwrap();
        delete_results_kinds(&store);
        assert!(!store
            .0
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .in_folder(1, "frames"));
        assert_eq!(kind_of(1, "frames", &store).unwrap(), frames);
    }

    fn delete_results_kinds(store: &ResultsStore) {
        store
            .0
            .lock()
            .unwrap()
            .as_mut()
            .unwrap()
            .delete_derived()
            .unwrap();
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
    fn orient_model_applies_the_end_order() {
        let mut m = example();
        m["frames"][1]["nodes"] = serde_json::json!(["3", "2"]);
        let o = orient_model(m).unwrap();
        // The beam was given right-to-left; end i becomes the left (lower X) node.
        assert_eq!(o.reversed, vec![osab_solver::Id::from("2")]);
        assert_eq!(o.model.frames[1].nodes[0], osab_solver::Id::from("2"));
    }
}
