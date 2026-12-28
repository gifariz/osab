use super::*;
use osab_solver::results::Saved;
use osab_solver::{Model, RunOptions, Setting};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

pub(crate) fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "osab-{name}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    fs::create_dir(&dir).unwrap();
    dir
}

pub(crate) fn files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let name = PathBuf::from(entry.file_name());
        if entry.path().is_dir() {
            all.insert(name.clone(), Vec::new());
            for (path, bytes) in files(&entry.path()) {
                all.insert(name.join(path), bytes);
            }
        } else {
            all.insert(name, fs::read(entry.path()).unwrap());
        }
    }
    all
}

// A buffered result callback has no end point store. Compare all public files.
fn result_files(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut all = files(root);
    all.retain(|name, _| !name.starts_with("endpoints"));
    all
}

pub(crate) fn row(k: u32) -> StepRecord {
    StepRecord {
        number: k,
        flags: 0,
        level: 0.,
        time: k as f64 * 0.01,
        stage: 0,
        substep: k,
    }
}

#[test]
fn a_failed_stream_leaves_only_the_previous_cases() {
    let root = temp("failed-stream");
    let model: Model =
        serde_json::from_str(r#"{"materials":[],"sections":[],"nodes":[{"id":"1","x":0}]}"#)
            .unwrap();
    let expected = root.join("expected");
    let actual = root.join("actual");
    drop(RunWriter::create(&expected, &model).unwrap());
    {
        let mut w = RunWriter::create(&actual, &model).unwrap();
        let mut first = w.history_stream("H0", &[]).unwrap();
        let mut second = w.history_stream("H1", &[]).unwrap();
        second.sample(row(0), &[], None).unwrap();
        first.sample(row(0), &[], None).unwrap();
        for i in 0..2 {
            assert_eq!(
                fs::metadata(actual.join(format!("cases/{i}/steps.bin")))
                    .unwrap()
                    .len(),
                72
            );
        }
        assert!(first.sample(row(1), &[1.], None).is_err());
    }
    assert_eq!(files(&expected), files(&actual));
    fs::remove_dir_all(root).unwrap();
}

pub(crate) fn example_model() -> Model {
    Model::from_json(
        r#"{
        "materials":[{"id":"m","E":200000000,"nu":0.3}],
        "sections":[{"id":"s","A":0.01,"I22":0.001,"I33":0.001,"J":0.001}],
        "nodes":[{"id":"1","x":0},{"id":"2","x":2}],
        "frames":[{"id":"f","type":"frame","nodes":["1","2"],"material":"m","section":"s"}],
        "supports":[{"node":"1","fix":"fixed"}],
        "load_cases":[{"id":"P","node_loads":[{"node":"2","fz":-1}]}]
    }"#,
    )
    .unwrap()
}

pub(crate) fn example_result() -> CaseResults {
    crate::run(&example_model()).unwrap().cases.remove(0)
}

#[test]
fn release_checks_the_order_before_publishing_bounds() {
    let root = temp("stream-order");
    let model: Model =
        serde_json::from_str(r#"{"materials":[],"sections":[],"nodes":[{"id":"1","x":0}]}"#)
            .unwrap();
    let mut w = RunWriter::create(&root, &model).unwrap();
    let mut a = w.history_stream("A", &[]).unwrap();
    let mut b = w.history_stream("B", &[]).unwrap();
    b.sample(row(0), &[], None).unwrap();
    a.sample(row(0), &[], None).unwrap();
    let publish = |w: &mut RunWriter, s: HistoryStream, id: &str| {
        let mut max = example_result();
        max.id = osab_solver::Id(id.to_owned());
        max.step = Some(Step::Max);
        max.saved = Some(Saved::Bounds { count: 1 });
        let mut min = max.clone();
        min.step = Some(Step::Min);
        w.finish_history(s, &max, &min)
    };
    assert!(publish(&mut w, b, "B").is_err());
    publish(&mut w, a, "A").unwrap();
    drop(w);
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(root.join("index.json")).unwrap()).unwrap();
    assert_eq!(index["cases"].as_array().unwrap().len(), 2);
    assert_eq!(index["cases"][0]["id"], "A");
    assert!(!root.join("cases/1").exists());
    fs::remove_dir_all(root).unwrap();
}

fn run_to_folder_public(
    dir: &Path,
    model: &Model,
    options: &RunOptions,
    streamed: bool,
) -> Result<(), String> {
    let mut opt = options.clone();
    if streamed {
        let sink = std::sync::Arc::new(
            super::FolderSink::new(RunWriter::create(dir, model)?).with_options(&opt),
        );
        opt.history_sink = Some(sink.clone());
        let res =
            crate::run_each_with(&osab_mesh::StandardMesher, model, None, &opt, &mut |case| {
                sink.case(&case).map_err(osab_solver::Error::Invalid)
            });
        opt.history_sink = None;
        let rest = res.map_err(|e| e.to_string())?;
        sink.finish(model, rest)
    } else {
        let mut writer = RunWriter::create(dir, model)?;
        let rest =
            crate::run_each_with(&osab_mesh::StandardMesher, model, None, &opt, &mut |case| {
                writer.case(&case).map_err(osab_solver::Error::Invalid)
            })
            .map_err(|e| e.to_string())?;
        writer.finish(model, rest)
    }
}

#[test]
fn live_streamed_edge_cases_and_short_bounds_match_buffered() {
    use serde_json::json;
    // Guided column with a softening link that stops early in H_SHORT, plus linear & nonlinear
    // histories with step-0 snapshot, peak ties, duplicate time/peak steps, and a combination.
    let model = Model::from_json(
        &json!({
            "version": 5,
            "materials": [{"id": "m", "E": 2e8, "nu": 0.3}],
            "sections": [{"id": "s", "A": 0.01, "I22": 1e-4, "I33": 1e-4, "J": 1e-4}],
            "nodes": [
                {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "2", "x": 1.0, "y": 0.0, "z": 0.0}
            ],
            "masses": [{"node": "2", "ux": 10.0}],
            "frames": [],
            "link_properties": [{
                "id": "soft",
                "stiffness": {"U1": 1e3},
                "nonlinear": {
                    "U1": {
                        "law": "multilinear",
                        "points": [[-1.0, -5000.0], [-0.001, -1000.0], [0.0, 0.0], [0.001, 1000.0], [0.002, -5000.0], [1.0, -5000.0]]
                    }
                }
            }],
            "links": [{"id": "L1", "type": "linear", "nodes": ["1", "2"], "property": "soft"}],
            "supports": [
                {"node": "1", "fix": "fixed"},
                {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
            ],
            "monitors": [
                {"id": "u", "joint": "2", "dof": "UX"},
                {"id": "u_dup", "joint": "2", "dof": "UX"}
            ],
            "load_patterns": [{"id": "P", "type": "other", "node_loads": [{"node": "2", "fx": 100.0}]}],
            "time_functions": [
                {"id": "zero", "points": [[0.0, 0.0], [0.2, 0.0]]},
                {"id": "ramp_hard", "points": [[0.0, 0.0], [0.1, 0.001], [0.2, 50.0], [0.4, 50.0]]},
                {"id": "pulse", "points": [[0.0, 0.0], [0.05, 0.1], [0.1, 0.0], [0.2, 0.0]]}
            ],
            "history_cases": [
                {
                    "id": "H_LIN_TIE", "type": "direct", "nonlinear": false,
                    "loads": [{"pattern": "P", "function": "zero"}],
                    "steps": {"count": 10, "dt": 0.02},
                    "output": {"snapshots": {"times": [0.0, 0.04], "at_peak_of": ["u", "u_dup"]}}
                },
                {
                    "id": "H_LIN_TIME", "type": "direct", "nonlinear": false,
                    "loads": [{"pattern": "P", "function": "pulse"}],
                    "steps": {"count": 10, "dt": 0.02},
                    "output": {"snapshots": {"times": [0.0, 0.06, 0.10]}}
                },
                {
                    "id": "H_NL_DUP", "type": "direct", "nonlinear": true,
                    "loads": [{"pattern": "P", "function": "pulse", "scale": 0.01}],
                    "steps": {"count": 10, "dt": 0.02},
                    "output": {"snapshots": {"times": [0.0, 0.04, 0.10], "at_peak_of": ["u", "u_dup"]}}
                },
                {
                    "id": "H_SHORT", "type": "direct", "nonlinear": true,
                    "loads": [{"pattern": "P", "function": "ramp_hard"}],
                    "steps": {"count": 4, "dt": 0.1},
                    "substeps": {"max": 0.1, "min": 0.1},
                    "iterations": {"newton": 1},
                    "output": {"snapshots": {"times": [0.0, 0.1, 0.3], "at_peak_of": ["u"]}}
                }
            ],
            "load_combinations": [
                {"id": "C_ENV", "type": "envelope", "items": [{"case": "H_LIN_TIME", "scale": 1.0}, {"case": "H_NL_DUP", "scale": 1.0}]}
            ]
        })
        .to_string(),
    )
    .unwrap();

    let root = temp("live-edge-cases");
    let mut ser_opt = RunOptions::default();
    ser_opt.resources.threads = Setting::Value(1);
    ser_opt.history_side_by_side = Setting::Value(1);
    let mut con_opt = RunOptions::default();
    con_opt.resources.threads = Setting::Value(4);
    con_opt.history_side_by_side = Setting::Value(0);

    let buf_dir = root.join("buffered");
    let ser_dir = root.join("streamed-ser");
    let con_dir = root.join("streamed-con");
    run_to_folder_public(&buf_dir, &model, &ser_opt, false).unwrap();
    run_to_folder_public(&ser_dir, &model, &ser_opt, true).unwrap();
    run_to_folder_public(&con_dir, &model, &con_opt, true).unwrap();

    assert!(!buf_dir.join("endpoints").exists());
    let points = files(&ser_dir.join("endpoints"));
    assert_eq!(
        points.len(),
        model
            .history_cases
            .iter()
            .filter(|c| c.is_nonlinear())
            .count()
    );
    assert_eq!(points, files(&con_dir.join("endpoints")));
    assert!(points.values().all(|bytes| bytes.starts_with(b"OWR5")));
    // Confirm H_SHORT indeed stopped early with fewer than 5 samples.
    let index: serde_json::Value =
        serde_json::from_slice(&fs::read(ser_dir.join("index.json")).unwrap()).unwrap();
    let short_entry = index["cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "H_SHORT")
        .unwrap();
    assert!(
        short_entry["stopped"].is_string(),
        "H_SHORT must stop early"
    );
    assert!(
        short_entry["steps"]["count"].as_u64().unwrap() < 5,
        "H_SHORT must have short bounds"
    );

    assert_eq!(files(&buf_dir), result_files(&ser_dir));
    assert_eq!(files(&buf_dir), result_files(&con_dir));
    // A combination retains every numeric field, even if its parts publish
    // different selections. Test both release paths and both folder writers.
    let mut selected = model.clone();
    selected.history_cases[1].output.as_mut().unwrap().envelopes = Some(vec!["primary".into()]);
    selected.history_cases[2].output.as_mut().unwrap().envelopes = Some(vec!["frames".into()]);
    let partial = root.join("partial");
    run_to_folder_public(&partial, &selected, &ser_opt, false).unwrap();
    let expected = files(&partial);
    for (dir, options, stream) in [
        ("parallel-buffer", &con_opt, false),
        ("serial-stream", &ser_opt, true),
        ("parallel-stream", &con_opt, true),
    ] {
        let path = root.join(dir);
        run_to_folder_public(&path, &selected, options, stream).unwrap();
        assert!(result_files(&path) == expected, "{dir}");
    }
    let a = super::super::Stored::open(&buf_dir).unwrap();
    let b = super::super::Stored::open(&partial).unwrap();
    for step in ["max", "min"] {
        let i = a.entry("C_ENV", Some(step)).unwrap();
        assert_eq!(a.displacements(i).unwrap(), b.displacements(i).unwrap());
        for kind in osab_solver::later::Kind::ALL {
            assert_eq!(a.block(i, kind).unwrap(), b.block(i, kind).unwrap());
        }
    }
    drop((a, b));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn live_failed_case_mid_stretch_leaves_only_earlier_cases() {
    use serde_json::json;
    // Four direct histories in one stretch; H2 uses an empty mass source (fails mid-stretch)
    // while H3 is a valid case that may already be writing in cases/3/.
    let model = Model::from_json(
        &json!({
            "version": 5,
            "materials": [{"id": "m", "E": 2e8, "nu": 0.3}],
            "sections": [{"id": "s", "A": 0.01, "I22": 1e-4, "I33": 1e-4, "J": 1e-4}],
            "nodes": [
                {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "2", "x": 0.0, "y": 0.0, "z": 3.0}
            ],
            "masses": [{"node": "2", "ux": 10.0, "uy": 10.0}],
            "frames": [{"id": "c1", "type": "frame", "nodes": ["1", "2"], "material": "m", "section": "s"}],
            "supports": [{"node": "1", "fix": "fixed"}],
            "mass_sources": [
                {"id": "with_mass", "elements": false, "joint_masses": true, "default": true},
                {"id": "no_mass", "elements": true, "joint_masses": false}
            ],
            "time_functions": [{"id": "p", "points": [[0.0, 0.0], [0.05, 1.0], [0.1, 0.0]]}],
            "history_cases": [
                {"id": "H0", "type": "direct", "loads": [{"dir": "X", "function": "p"}], "steps": {"count": 10, "dt": 0.01}},
                {"id": "H1", "type": "direct", "loads": [{"dir": "X", "function": "p"}], "steps": {"count": 10, "dt": 0.01}},
                {"id": "H2", "type": "direct", "mass_source": "no_mass", "loads": [{"dir": "X", "function": "p"}], "steps": {"count": 10, "dt": 0.01}},
                {"id": "H3", "type": "direct", "loads": [{"dir": "X", "function": "p"}], "steps": {"count": 10, "dt": 0.01}}
            ]
        })
        .to_string(),
    )
    .unwrap();

    let root = temp("live-failed-stretch");
    let mut ser_opt = RunOptions::default();
    ser_opt.resources.threads = Setting::Value(1);
    ser_opt.history_side_by_side = Setting::Value(1);
    let mut con_opt = RunOptions::default();
    con_opt.resources.threads = Setting::Value(4);
    con_opt.history_side_by_side = Setting::Value(0);

    let buf_dir = root.join("buffered");
    let con_dir = root.join("streamed-con");
    let e_buf = run_to_folder_public(&buf_dir, &model, &ser_opt, false).unwrap_err();
    let e_con = run_to_folder_public(&con_dir, &model, &con_opt, true).unwrap_err();
    assert_eq!(e_buf, e_con);
    assert!(e_con.contains("H2"), "expected H2 error, got: {e_con}");

    // Partial index contains H0 and H1 only; unfinished cases/2 and cases/3 are gone.
    assert!(con_dir.join("cases/0").is_dir());
    assert!(con_dir.join("cases/1").is_dir());
    assert!(!con_dir.join("cases/2").exists());
    assert!(!con_dir.join("cases/3").exists());
    assert_eq!(files(&buf_dir), files(&con_dir));
    fs::remove_dir_all(root).unwrap();
}
