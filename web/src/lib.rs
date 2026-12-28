//! OSAB in the browser: the mesh step and the solver as a WebAssembly module, the browser's twin of
//! the desktop app's Tauri commands (`gui/src-tauri`) and of `osab api`. One call, JSON in, JSON out
//! (`osab_engine::commands::call`), so all three answer alike.
//!
//! No wasm-bindgen: the page writes the command and the model (UTF-8) into buffers from [`alloc`],
//! calls [`call`] and reads the reply at [`reply_ptr`] / [`reply_len`]. The glue is
//! `gui/src/ipc/wasm.ts`.
//!
//! A panic stops the module (WebAssembly has no unwinding here). The panic hook first leaves an error
//! reply of kind "crash" with the message, so the page can show it and load a fresh module. Running out
//! of memory stops the module without a message; the reply is then empty.

use std::cell::RefCell;
use std::sync::{Arc, Mutex, Once};

use osab_solver::api::ErrorReport;

thread_local! {
    /// The last reply, or the crash report of a panic, for the page to read.
    static REPLY: RefCell<String> = const { RefCell::new(String::new()) };
    /// The run log of the last `analyze`, for the page's `run_log` call.
    static RUN_LOG: RefCell<String> = const { RefCell::new(String::new()) };
}

/// A buffer of `len` bytes for the page to write a string into; [`call`] takes it back.
#[no_mangle]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// Runs `command` (`analyze`, `mesh` or `orient`) on the model and keeps the reply for [`reply_ptr`]
/// and [`reply_len`]. `max_joints` is the size limit for `analyze` (0: none). `run_log` replies with the
/// last `analyze`'s run log, as text.
///
/// # Safety
/// `cmd` and `input` must come from [`alloc`] with exactly these lengths; this call frees them.
#[no_mangle]
pub unsafe extern "C" fn call(
    cmd: *mut u8,
    cmd_len: usize,
    input: *mut u8,
    input_len: usize,
    max_joints: usize,
) {
    let cmd = take(cmd, cmd_len);
    let input = take(input, input_len);
    // An old reply would be read as this call's if the module stops without a message.
    REPLY.with(|r| *r.borrow_mut() = String::new());
    let command = String::from_utf8_lossy(&cmd);
    // The converter reads a text model's bytes as they are (its encoding is its own to work out).
    keep_panic_messages();
    let reply = osab_convert::api::call(&command, &input)
        .unwrap_or_else(|| reply_to(&command, &String::from_utf8_lossy(&input), max_joints));
    REPLY.with(|r| *r.borrow_mut() = reply);
}

/// Where the last reply starts (UTF-8 JSON).
#[no_mangle]
pub extern "C" fn reply_ptr() -> *const u8 {
    REPLY.with(|r| r.borrow().as_ptr())
}

/// The last reply's length in bytes.
#[no_mangle]
pub extern "C" fn reply_len() -> usize {
    REPLY.with(|r| r.borrow().len())
}

/// The reply to one call: `{"ok": ...}` or `{"error": report}`.
pub fn reply_to(command: &str, input: &str, max_joints: usize) -> String {
    keep_panic_messages();
    let max_joints = (max_joints > 0).then_some(max_joints);
    match command {
        "run_log" => {
            let text = RUN_LOG.with(|l| l.borrow().clone());
            osab_solver::api::reply::<String>(Ok(text))
        }
        "analyze" => {
            // Each run's log replaces the last; a run that stops the module leaves none.
            let text = Arc::new(Mutex::new(String::new()));
            RUN_LOG.with(|l| l.borrow_mut().clear());
            let sink = text.clone();
            let log = osab_solver::log::RunLog::new(Box::new(move |line: &str| {
                let mut t = sink.lock().unwrap_or_else(|e| e.into_inner());
                t.push_str(line);
                t.push('\n');
            }))
            .with_progress();
            let res = osab_engine::commands::analyze_json_logged(input, max_joints, &log);
            let text = std::mem::take(&mut *text.lock().unwrap_or_else(|e| e.into_inner()));
            RUN_LOG.with(|l| *l.borrow_mut() = text);
            osab_solver::api::reply(res)
        }
        "acceptance" => osab_solver::api::reply(osab_engine::commands::acceptance_pair_json(input)),
        "generated_hinges" => osab_solver::api::reply(
            serde_json::from_str::<osab_solver::Model>(input)
                .map(|m| collect_generated_hinges(&m))
                .map_err(|e| ErrorReport::from(osab_solver::Error::Json(e))),
        ),
        "applied_wall_hinge" => osab_solver::api::reply(
            serde_json::from_str::<AppliedWallRequest>(input)
                .map_err(|e| ErrorReport::from(osab_solver::Error::Json(e)))
                .and_then(|req| {
                    let target = if has_legacy_walls(&req.model) {
                        std::borrow::Cow::Owned(req.model.to_library_form())
                    } else {
                        std::borrow::Cow::Borrowed(&req.model)
                    };
                    target
                        .applied_wall_hinge(
                            &osab_solver::model::Id(req.area),
                            &osab_solver::model::Id(req.property),
                        )
                        .map_err(|msg| ErrorReport::new("invalid", msg))
                }),
        ),
        _ => osab_engine::commands::call(command, input, max_joints),
    }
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

#[derive(serde::Deserialize)]
struct AppliedWallRequest {
    model: osab_solver::Model,
    area: String,
    property: String,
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

unsafe fn take(ptr: *mut u8, len: usize) -> Box<[u8]> {
    Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len))
}

/// Makes a panic leave a "crash" reply before the module stops (then runs the default hook, which
/// prints the message in native builds and tests).
fn keep_panic_messages() {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        let default = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            let report = ErrorReport::new("crash", format!("the solver stopped: {info}"));
            let text = osab_solver::api::reply::<()>(Err(report));
            REPLY.with(|r| {
                if let Ok(mut r) = r.try_borrow_mut() {
                    *r = text;
                }
            });
            default(info);
        }));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const PORTAL: &str = include_str!("../../tests/benchmarks/b05_portal_frame/model.json");

    /// The exported functions, used as the page uses them.
    fn exported(command: &str, input: &str, max_joints: usize) -> String {
        let write = |s: &str| {
            let p = alloc(s.len());
            unsafe { std::ptr::copy_nonoverlapping(s.as_ptr(), p, s.len()) };
            p
        };
        let (c, i) = (write(command), write(input));
        unsafe {
            call(c, command.len(), i, input.len(), max_joints);
            let bytes = std::slice::from_raw_parts(reply_ptr(), reply_len());
            String::from_utf8(bytes.to_vec()).unwrap()
        }
    }

    fn kind(reply: &str) -> String {
        let v: serde_json::Value = serde_json::from_str(reply).unwrap();
        v["error"]["kind"].as_str().unwrap_or("ok").to_string()
    }

    #[test]
    fn imports_and_exports_text_models() {
        let text = include_str!("../../convert/tests/fixtures/etabs/portal.e2k");
        let reply = exported("import", text, 0);
        assert_eq!(kind(&reply), "ok", "{reply}");
        let model =
            serde_json::from_str::<serde_json::Value>(&reply).unwrap()["ok"]["model"].clone();
        let request = serde_json::json!({"model": model, "format": "safe"}).to_string();
        assert_eq!(kind(&exported("export", &request, 0)), "ok");
    }

    #[test]
    fn keeps_the_last_runs_log() {
        let reply = exported("analyze", PORTAL, 0);
        assert_eq!(kind(&reply), "ok");
        // The reply is the one `osab api` gives.
        assert_eq!(reply, osab_engine::commands::call("analyze", PORTAL, None));
        let log: serde_json::Value = serde_json::from_str(&exported("run_log", "", 0)).unwrap();
        let text = log["ok"].as_str().unwrap();
        assert!(
            text.contains("equations") && text.contains("Conditioning"),
            "{text}"
        );
        assert!(
            text.trim_end()
                .lines()
                .last()
                .unwrap()
                .starts_with("Run finished"),
            "{text}"
        );
    }

    #[test]
    fn answers_like_osab_api() {
        for command in osab_engine::commands::COMMANDS {
            // `spectrum` takes a spectrum function, `record_spectrum` time functions, `section` a shape, not a model.
            let input = match command {
                "spectrum" => r#"{"id": "RS", "points": [[0, 0.4], [1, 1]]}"#,
                "record_spectrum" => {
                    r#"{"functions": [{"id": "A", "dt": 0.01, "values": [0, 1, 0]}], "periods": [0.5]}"#
                }
                "section" => {
                    r#"{"shape": {"type": "channel", "depth": 0.3, "width": 0.1, "flange": 0.012, "web": 0.008}}"#
                }
                _ => PORTAL,
            };
            let reply = exported(command, input, 0);
            let direct = osab_engine::commands::call(command, input, None);
            // The memory estimate holds the computer's free memory, read anew on each call: compare
            // the rest.
            let steady = |r: &str| {
                let mut v: serde_json::Value = serde_json::from_str(r).unwrap();
                if let Some(o) = v["ok"].as_object_mut() {
                    o.remove("free");
                }
                v
            };
            assert_eq!(steady(&reply), steady(&direct), "{command}");
            assert!(reply.starts_with("{\"ok\":"), "{command}: {reply}");
        }
    }

    #[test]
    fn errors_come_back_as_replies() {
        assert_eq!(kind(&exported("analyze", "{", 0)), "json");
        assert_eq!(kind(&exported("solve", PORTAL, 0)), "invalid");
        assert_eq!(kind(&exported("analyze", "", 0)), "json");
        // B05 has 4 joints.
        assert_eq!(kind(&exported("analyze", PORTAL, 4)), "ok");
        let big = exported("analyze", PORTAL, 3);
        assert_eq!(kind(&big), "too_big");
        assert!(
            big.contains("\"joints\":4") && big.contains("\"limit\":3"),
            "{big}"
        );
    }

    /// A modal history (a 2-mass portal under one ground acceleration) through the page's `analyze`, on the
    /// browser build's path: one thread, so no thread is started (the browser cannot start one).
    #[test]
    fn a_modal_history_runs_on_one_thread() {
        let model = include_str!("../tests/history_portal.json");
        assert_eq!(osab_solver::parallel::threads(), 1);
        let reply = exported("analyze", model, 0);
        assert_eq!(kind(&reply), "ok", "{reply}");
        let v: serde_json::Value = serde_json::from_str(&reply).unwrap();
        let cases = v["ok"]["cases"].as_array().unwrap();
        let max = cases
            .iter()
            .find(|c| c["id"] == "TH" && c["step"] == "max")
            .expect("the history case's maximum");
        let ux = max["displacements"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["node"] == "2")
            .unwrap()["ux"]
            .as_f64()
            .unwrap();
        assert!(ux.abs() > 1e-6, "{ux}");
        assert!(cases.iter().any(|c| c["id"] == "TH" && c["step"] == "min"));
        // The same bits as the engine's own call.
        assert_eq!(reply, osab_engine::commands::call("analyze", model, None));
    }

    #[test]
    fn a_panic_leaves_a_crash_reply() {
        keep_panic_messages();
        let stopped = std::panic::catch_unwind(|| panic!("index out of bounds"));
        assert!(stopped.is_err());
        let reply = REPLY.with(|r| r.borrow().clone());
        assert_eq!(kind(&reply), "crash");
        assert!(reply.contains("index out of bounds"), "{reply}");
    }

    #[test]
    fn acceptance_matches_folder_command_field_for_field() {
        let model_val = serde_json::json!({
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
        let model_str = model_val.to_string();
        let run_reply = exported("analyze", &model_str, 0);
        assert_eq!(kind(&run_reply), "ok", "{run_reply}");
        let results_val =
            serde_json::from_str::<serde_json::Value>(&run_reply).unwrap()["ok"].clone();
        let acc_input =
            serde_json::json!({ "model": model_val, "results": results_val }).to_string();
        let acc_reply = exported("acceptance", &acc_input, 0);
        assert_eq!(kind(&acc_reply), "ok", "{acc_reply}");
        let via_web: serde_json::Value =
            serde_json::from_str::<serde_json::Value>(&acc_reply).unwrap()["ok"].clone();

        // Write the same run to a results folder and evaluate with `osab_engine::store::acceptance`.
        let dir = std::env::temp_dir().join(format!("osab-web-acc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let model: osab_solver::Model = serde_json::from_value(model_val).unwrap();
        let mut writer = osab_engine::store::RunWriter::create(&dir, &model).unwrap();
        let rest = osab_engine::run_each(&model, None, &mut |c| {
            writer.case(&c).map_err(osab_solver::Error::Invalid)
        })
        .unwrap();
        writer.finish(&model, rest).unwrap();
        let mut stored = osab_engine::store::Stored::open(&dir).unwrap();
        let via_folder =
            serde_json::to_value(osab_engine::store::acceptance(&mut stored).unwrap()).unwrap();
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(via_web, via_folder);
    }

    #[test]
    fn generated_hinges_matches_crate_handles_refusal_mm_and_920_walls() {
        let base_m = serde_json::json!({
            "version": 5,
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
            "area_sections": [
                { "id": "W200", "type": "shell-thin", "material": "C30", "thickness": 0.2, "property_type": "wall" },
                { "id": "W300", "type": "shell-thin", "material": "C30", "thickness": 0.3, "property_type": "wall" }
            ],
            "nodes": [
                { "id": "1", "x": 0.0, "y": 0.0, "z": 0.0 },
                { "id": "2", "x": 3.0, "y": 0.0, "z": 0.0 },
                { "id": "3", "x": 3.0, "y": 0.0, "z": 3.0 },
                { "id": "4", "x": 0.0, "y": 0.0, "z": 3.0 }
            ],
            "frames": [],
            "areas": [
                { "id": "A1", "nodes": ["1", "2", "3", "4"], "section": "W200", "hinges": [{ "property": "FW" }] },
                { "id": "A2", "nodes": ["1", "2", "3", "4"], "section": "W300", "hinges": [{ "property": "FW" }] }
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
        let direct: osab_solver::Model = serde_json::from_value(base_m.clone()).unwrap();
        let via_cmd = exported("generated_hinges", &base_m.to_string(), 0);
        assert_eq!(kind(&via_cmd), "ok", "{via_cmd}");
        let ok = &serde_json::from_str::<serde_json::Value>(&via_cmd).unwrap()["ok"];
        assert_eq!(
            ok["generated"],
            serde_json::to_value(direct.generated_hinges()).unwrap()
        );
        assert_eq!(ok["errors"].as_array().unwrap().len(), 0);

        // Applied wall hinge matches crate.
        let app_in =
            serde_json::json!({ "model": base_m, "area": "A1", "property": "FW" }).to_string();
        let app_reply = exported("applied_wall_hinge", &app_in, 0);
        assert_eq!(kind(&app_reply), "ok", "{app_reply}");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&app_reply).unwrap()["ok"],
            serde_json::to_value(
                direct
                    .applied_wall_hinge(&"A1".into(), &"FW".into())
                    .unwrap()
            )
            .unwrap()
        );

        // Rule without concrete: solver refuses ("give the concrete material").
        let mut no_conc = base_m.clone();
        no_conc["hinge_rules"][0]
            .as_object_mut()
            .unwrap()
            .remove("concrete");
        let bad_reply = exported("generated_hinges", &no_conc.to_string(), 0);
        assert_eq!(kind(&bad_reply), "ok", "{bad_reply}");
        let bad_ok = &serde_json::from_str::<serde_json::Value>(&bad_reply).unwrap()["ok"];
        assert_eq!(bad_ok["generated"].as_array().unwrap().len(), 0);
        assert!(bad_ok["errors"].as_array().unwrap().iter().any(|e| {
            e["property"] == "FW"
                && e["message"]
                    .as_str()
                    .unwrap_or("")
                    .contains("give the concrete material")
        }));
        let bad_app = exported(
            "applied_wall_hinge",
            &serde_json::json!({ "model": no_conc, "area": "A1", "property": "FW" }).to_string(),
            0,
        );
        assert_eq!(kind(&bad_app), "invalid", "{bad_app}");
        assert!(bad_app.contains("give the concrete material"));

        // Model in mm: name uses mm thickness `FW (t 200, c C30)`.
        let mut mm_m = base_m.clone();
        mm_m["units"] = serde_json::json!({ "force": "N", "length": "mm" });
        mm_m["area_sections"][0]["thickness"] = serde_json::json!(200.0);
        mm_m["area_sections"][1]["thickness"] = serde_json::json!(300.0);
        let mm_reply = exported("generated_hinges", &mm_m.to_string(), 0);
        assert_eq!(kind(&mm_reply), "ok", "{mm_reply}");
        let mm_gens = serde_json::from_str::<serde_json::Value>(&mm_reply).unwrap()["ok"]
            ["generated"]
            .clone();
        assert_eq!(mm_gens[0]["name"], "FW (t 200, c C30)");
        assert_eq!(mm_gens[1]["name"], "FW (t 300, c C30)");

        // 920 walls: single call stays fast.
        let mut big = base_m;
        let areas: Vec<serde_json::Value> = (1..=920)
            .map(|i| serde_json::json!({ "id": format!("W{i}"), "nodes": ["1", "2", "3", "4"], "section": if i % 2 == 0 { "W200" } else { "W300" }, "hinges": [{ "property": "FW" }] }))
            .collect();
        big["areas"] = serde_json::Value::Array(areas);
        let big_str = big.to_string();
        let t0 = std::time::Instant::now();
        let big_reply = exported("generated_hinges", &big_str, 0);
        let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(kind(&big_reply), "ok", "{big_reply}");
        let big_gens = serde_json::from_str::<serde_json::Value>(&big_reply).unwrap()["ok"]
            ["generated"]
            .clone();
        assert_eq!(big_gens.as_array().unwrap().len(), 2);
        assert!(elapsed_ms < 500.0, "920 walls took {elapsed_ms:.1} ms");
    }

    #[test]
    fn old_wall_reinforcement_migrates_via_binding() {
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
            "area_sections": [
                {
                    "id": "W200", "type": "shell-thin", "material": "C30", "thickness": 0.2, "property_type": "wall",
                    "wall_reinforcement": { "vertical": 0.005, "concrete": "C30", "steel": "S500" }
                }
            ],
            "nodes": [
                { "id": "1", "x": 0.0, "y": 0.0, "z": 0.0 },
                { "id": "2", "x": 3.0, "y": 0.0, "z": 0.0 },
                { "id": "3", "x": 3.0, "y": 0.0, "z": 3.0 },
                { "id": "4", "x": 0.0, "y": 0.0, "z": 3.0 },
                { "id": "5", "x": 6.0, "y": 0.0, "z": 0.0 },
                { "id": "6", "x": 6.0, "y": 0.0, "z": 3.0 }
            ],
            "frames": [],
            "areas": [
                { "id": "A1", "nodes": ["1", "2", "3", "4"], "section": "W200" },
                { "id": "A2", "nodes": ["2", "5", "6", "3"], "section": "W200", "wall_reinforcement": { "vertical": 0.008 } }
            ],
            "supports": [],
            "load_patterns": [],
            "load_cases": []
        });
        let rep = exported("generated_hinges", &old.to_string(), 0);
        assert_eq!(kind(&rep), "ok", "{rep}");
        let ok = &serde_json::from_str::<serde_json::Value>(&rep).unwrap()["ok"];
        let rules = ok["migrated"]["hinge_rules"].as_array().unwrap();
        assert_eq!(rules.len(), 2);
        assert_eq!(rules[0]["id"], "W200/fibers");
        assert_eq!(rules[1]["id"], "W200/fibers-2");
        assert_eq!(
            ok["migrated"]["section_hinges"]["W200"][0]["property"],
            "W200/fibers"
        );
        assert_eq!(
            ok["migrated"]["area_hinges"]["A2"][0]["property"],
            "W200/fibers-2"
        );
        assert_eq!(ok["generated"].as_array().unwrap().len(), 2);

        let app = exported(
            "applied_wall_hinge",
            &serde_json::json!({ "model": old, "area": "A1", "property": "W200/fibers" })
                .to_string(),
            0,
        );
        assert_eq!(kind(&app), "ok", "{app}");
        let direct: osab_solver::Model = serde_json::from_value(old).unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&app).unwrap()["ok"],
            serde_json::to_value(
                direct
                    .to_library_form()
                    .applied_wall_hinge(&"A1".into(), &"W200/fibers".into())
                    .unwrap()
            )
            .unwrap()
        );
    }
}
