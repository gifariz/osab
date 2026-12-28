use super::*;
use crate::store::stream::tests::{example_model, example_result, files, row, temp};
use crate::store::HistoryColumn;
use osab_solver::results::{Saved, Step};
use osab_solver::{Model, RunOptions};
use std::sync::atomic::Ordering;
use std::time::Duration;

fn model() -> Model {
    serde_json::from_str(
        r#"{
        "version":5,"materials":[],"sections":[],"nodes":[{"id":"1"}],
        "time_functions":[{"id":"p","points":[[0,0],[1,1]]}],
        "history_cases":[{"id":"H","type":"direct","loads":[{"dir":"X","function":"p"}],
            "steps":{"count":10,"dt":0.01}}]
    }"#,
    )
    .unwrap()
}

fn state(step: usize) -> RestartState {
    let bits = vec![
        0,
        (-0.0f64).to_bits(),
        1,
        0x7ff8_0000_0000_0001,
        (-12.345f64).to_bits(),
    ];
    RestartState {
        time: (step as f64 * 0.01).to_bits(),
        h: 0.002f64.to_bits(),
        next_h: 0.004f64.to_bits(),
        grid_interval: step,
        substep_in_span: 2,
        interval_substeps: 17,
        counters: Counters {
            substeps: 30,
            carried: 2,
            iterations: 44,
            halvings: 5,
            factorizations: 19,
            solves: 49,
            evaluations: vec![7, 2, 3],
        },
        u: bits.clone(),
        v: bits.clone(),
        a: bits.clone(),
        previous_damping: bits.clone(),
        energy: [bits[0], bits[1], bits[2], bits[4]],
        components: vec![
            Committed::default(),
            Committed {
                deformation: bits[2],
                force: bits[4],
                work: 1,
                kept_d: 2,
                free: (-0.125_f64).to_bits(),
                memory: Some(vec![0, 255, 4, 32]),
            },
        ],
        envelope: Envelope {
            template: vec![0, 32],
            high: bits.clone(),
            low: bits.clone(),
            high_steps: vec![step; 5],
            low_steps: vec![0; 5],
            walls: vec![1, 7, 9],
            components: vec![1, 2, 33],
        },
        peaks: vec![(0, bits[4], step, vec![9, 128, 0])],
        timed_snapshots: vec![(0, vec![55, 33])],
        factor: Some(FactorInput {
            h: bits[4],
            branches: vec![u32::MAX],
            slopes: bits,
            kept_state: vec![1, 2, 3],
        }),
        names: "joint 1".into(),
        extras: vec![10, 20, 30],
    }
}

fn columns() -> Vec<HistoryColumn> {
    vec![HistoryColumn {
        monitor: "X".into(),
        definition: serde_json::json!({"joint":"1","dof":"UX"}),
    }]
}

fn append(s: &mut HistoryStream, k: u32) {
    let mut r = row(k);
    r.flags = 1;
    let mut c = example_result();
    c.id = osab_solver::Id("H".into());
    c.step = Some(Step::Number(k as usize));
    s.sample(r, &[k as f64], Some(&c)).unwrap();
}

fn save_pair(root: &Path) {
    let mut w = RunWriter::create(root, &model()).unwrap();
    let (mut stream, start) = w.restartable_history("H", &columns()).unwrap();
    assert!(start.is_none());
    let mut opt = RunOptions::default();
    assert!(!stream.checkpoint(&opt, || panic!("disabled")).unwrap());
    opt.restart_every = Some(Duration::from_secs(60));
    stream.schedule.as_mut().unwrap().last -= Duration::from_secs(61);
    append(&mut stream, 0);
    assert!(!stream.checkpoint(&opt, || state(1)).unwrap());
    append(&mut stream, 1);
    assert!(!stream.checkpoint(&opt, || panic!("too soon")).unwrap());
    opt.stop.store(true, Ordering::Release);
    assert!(stream.checkpoint(&opt, || state(2)).unwrap());
}

#[test]
fn stop_and_resume_rewind_all_files_and_finish_without_a_point() {
    let root = temp("resume");
    let run = root.join("actual");
    save_pair(&run);
    let mut w = RunWriter::resume(&run, &model()).unwrap();
    let (mut s, p) = w.restartable_history("H", &columns()).unwrap();
    assert_eq!(p, Some(state(2)));
    assert_eq!(s.saved_rows(), 2);
    let opt = RunOptions::default();
    opt.stop.store(true, Ordering::Release);
    let mut large = state(3);
    large.components[1].memory = Some(vec![139; 90000]);
    assert!(s.checkpoint(&opt, || large.clone()).unwrap());
    append(&mut s, 2);
    drop(s);
    drop(w);
    let dir = run.join("cases/0");
    let (g, point) = newest(&dir).unwrap();
    assert_eq!(g, 2);
    assert_eq!(point.state, large);
    let mut other = File::open(dir.join(FILE)).unwrap();
    assert_eq!(read_slot(&mut other, 1).unwrap().1.state, state(2));
    drop(other);
    let mut actual = RunWriter::resume(&run, &model()).unwrap();
    let (mut s, p) = actual.restartable_history("H", &columns()).unwrap();
    assert_eq!(p, Some(large));
    assert_eq!(s.saved_rows(), 2);
    append(&mut s, 2);
    let expected = root.join("baseline");
    let mut normal = RunWriter::create(&expected, &model()).unwrap();
    let mut plain = normal.history_stream("H", &columns()).unwrap();
    for k in 0..3 {
        append(&mut plain, k);
    }
    let mut max = example_result();
    max.id = osab_solver::Id("H".into());
    max.saved = Some(Saved::Bounds { count: 3 });
    max.step = Some(Step::Max);
    let mut min = max.clone();
    min.step = Some(Step::Min);
    for (mut writer, stream) in [(normal, plain), (actual, s)] {
        writer.finish_history(stream, &max, &min).unwrap();
        let rest = crate::run(&example_model()).unwrap();
        writer.finish(&model(), rest).unwrap();
    }
    assert!(!dir.join(FILE).exists());
    assert_eq!(files(&expected), files(&run));
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_truncated_corrupt_or_unknown_slot_falls_back() {
    let root = temp("fallback");
    for damage in ["short", "crc", "old_version", "future_version"] {
        save_pair(&root);
        let path = root.join("cases/0/restart.bin");
        let mut data = fs::read(&path).unwrap();
        match damage {
            "short" => data.truncate(data.len() - 1),
            "crc" => data[PAGE as usize + 20] ^= 1,
            "old_version" => data[PAGE as usize + 3] = b'1',
            _ => data[PAGE as usize + 3] = TAG[3] + 1,
        }
        fs::write(&path, data).unwrap();
        let mut w = RunWriter::resume(&root, &model()).unwrap();
        let (s, p) = w.restartable_history("H", &columns()).unwrap();
        assert_eq!(p, Some(state(1)), "{damage}");
        assert_eq!(s.saved_rows(), 1);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn a_changed_hash_fingerprint_or_missing_record_starts_at_zero() {
    let root = temp("mismatch");
    for change in ["hash", "fingerprint", "record", "both slots"] {
        save_pair(&root);
        let dir = root.join("cases/0");
        let mut m = model();
        match change {
            "hash" => m.title = "changed".into(),
            "fingerprint" => {
                let (_, mut p) = newest(&dir).unwrap();
                p.fingerprint.push('0');
                write_slot(&dir, 0, &p).unwrap();
                write_slot(&dir, 1, &p).unwrap();
            }
            "record" => fs::write(dir.join("hist.bin"), [0]).unwrap(),
            _ => fs::write(dir.join(FILE), [1]).unwrap(),
        }
        let mut w = RunWriter::resume(&root, &m).unwrap();
        let (s, p) = w.restartable_history("H", &columns()).unwrap();
        assert_eq!(p, None, "{change}");
        assert_eq!(s.saved_rows(), 0);
    }
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn restart_build_must_match_before_using_the_saved_rows() {
    use osab_solver::HistorySink;
    use std::sync::{Arc, Mutex};
    let root = temp("restart-build");
    for change in ["same", "version", "length", "checksum", "unknown", "OWR2"] {
        save_pair(&root);
        let dir = root.join("cases/0");
        let (generation, mut point) = newest(&dir).unwrap();
        assert_eq!(point.build.as_ref(), Build::current());
        let build = point.build.as_mut().unwrap();
        match change {
            "version" => build.version.push('x'),
            "length" => build.length += 1,
            "checksum" => build.checksum ^= 1,
            "unknown" => point.build = None,
            "OWR2" => {
                // A genuine old slot, without an identity and with the old tag in its CRC.
                let mut value = serde_json::to_value(&point).unwrap();
                value.as_object_mut().unwrap().remove("build");
                let payload = serde_json::to_vec(&value).unwrap();
                assert!(payload.len() + HEAD < PAGE as usize);
                let mut bytes = PREVIOUS.to_vec();
                bytes.extend(0u64.to_le_bytes());
                bytes.extend((payload.len() as u64).to_le_bytes());
                let crc = record_crc(PREVIOUS, &bytes[4..], &payload);
                bytes.extend(crc);
                bytes.extend(payload);
                fs::write(dir.join(FILE), bytes).unwrap();
            }
            _ => {}
        }
        if change != "OWR2" {
            // The older slot is still from this build. A mismatch is not damage.
            write_slot(&dir, generation, &point).unwrap();
        }
        let log = Arc::new(Mutex::new(Vec::new()));
        let notices = Arc::new(Mutex::new(Vec::new()));
        let logged = log.clone();
        let shown = notices.clone();
        let mut options = RunOptions::default();
        options.log = osab_solver::log::RunLog::new(Box::new(move |line| {
            logged.lock().unwrap().push(line.to_owned())
        }));
        let w = RunWriter::resume(&root, &model()).unwrap();
        let sink = crate::store::FolderSink::new(w)
            .with_options(&options)
            .with_restart_notice(move |line| shown.lock().unwrap().push(line.to_owned()));
        let (stream, start) = sink.begin("H", &columns()).unwrap();
        let expected = if change == "same" {
            assert_eq!(RestartState::from(start.unwrap()), state(2));
            assert_eq!(stream.saved_rows(), 2);
            Vec::new()
        } else {
            assert!(start.is_none(), "{change}");
            assert_eq!(stream.saved_rows(), 0);
            vec!["History case H: its restart point was written by another program file or version of OSAB. It starts again from zero."]
        };
        assert_eq!(*log.lock().unwrap(), expected, "{change}");
        assert_eq!(*notices.lock().unwrap(), expected, "{change}");
    }
    fs::remove_dir_all(root).unwrap();
}

struct ProbeSink {
    inner: std::sync::Arc<crate::store::FolderSink>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    target_case: Option<String>,
    stop_after: Option<usize>,
    calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    points_written: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

struct ProbeCaseSink {
    id: String,
    inner: Box<dyn osab_solver::HistoryCaseSink>,
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    target_case: Option<String>,
    stop_after: Option<usize>,
    calls: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    points_written: std::sync::Arc<std::sync::atomic::AtomicUsize>,
}

impl osab_solver::HistorySink for ProbeSink {
    fn begin(
        &self,
        id: &str,
        columns: &[HistoryColumn],
    ) -> Result<
        (
            Box<dyn osab_solver::HistoryCaseSink>,
            Option<osab_solver::HistoryRestart>,
        ),
        osab_solver::Error,
    > {
        let (inner, restart) = self.inner.begin(id, columns)?;
        Ok((
            Box::new(ProbeCaseSink {
                id: id.to_owned(),
                inner,
                stop: self.stop.clone(),
                target_case: self.target_case.clone(),
                stop_after: self.stop_after,
                calls: self.calls.clone(),
                points_written: self.points_written.clone(),
            }),
            restart,
        ))
    }

    fn finish(
        &self,
        stream: Box<dyn osab_solver::HistoryCaseSink>,
        max: osab_solver::results::CaseResults,
        min: osab_solver::results::CaseResults,
    ) -> Result<(), osab_solver::Error> {
        let sink = stream
            .into_any()
            .downcast::<ProbeCaseSink>()
            .map_err(|_| osab_solver::Error::Invalid("unexpected probe sink".into()))?;
        osab_solver::HistorySink::finish(&*self.inner, sink.inner, max, min)
    }
}

impl osab_solver::HistoryCaseSink for ProbeCaseSink {
    fn sample(
        &mut self,
        row: osab_solver::results::StepRecord,
        values: &[f64],
        snapshot: Option<osab_solver::results::CaseResults>,
    ) -> Result<(), osab_solver::Error> {
        self.inner.sample(row, values, snapshot)
    }

    fn snapshots(
        &mut self,
        snapshots: std::collections::BTreeMap<usize, osab_solver::results::CaseResults>,
    ) -> Result<(), osab_solver::Error> {
        self.inner.snapshots(snapshots)
    }

    fn checkpoint(
        &mut self,
        build: &mut dyn FnMut() -> osab_solver::HistoryRestart,
    ) -> Result<bool, osab_solver::Error> {
        let matches = self
            .target_case
            .as_deref()
            .is_none_or(|wanted| wanted == self.id);
        if matches {
            let n = self.calls.fetch_add(1, Ordering::AcqRel) + 1;
            if self.stop_after == Some(n) {
                self.stop.store(true, Ordering::Release);
            }
        }
        let written = self.points_written.clone();
        let mut counted = || {
            written.fetch_add(1, Ordering::Relaxed);
            build()
        };
        self.inner.checkpoint(&mut counted)
    }

    fn saved_rows(&self) -> usize {
        self.inner.saved_rows()
    }

    fn into_any(self: Box<Self>) -> Box<dyn std::any::Any + Send> {
        self
    }
}

fn run_folder_probe(
    dir: &Path,
    model: &Model,
    options: &RunOptions,
    resume: bool,
    target_case: Option<&str>,
    stop_after: Option<usize>,
) -> (Result<(), String>, usize) {
    let mut opt = options.clone();
    opt.stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    opt.resume = resume;
    let writer = if resume {
        RunWriter::resume(dir, model)
    } else {
        RunWriter::create(dir, model)
    };
    let writer = match writer {
        Ok(w) => w,
        Err(e) => return (Err(e), 0),
    };
    let folder = std::sync::Arc::new(crate::store::FolderSink::new(writer).with_options(&opt));
    let points_written = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let probe = std::sync::Arc::new(ProbeSink {
        inner: folder.clone(),
        stop: opt.stop.clone(),
        target_case: target_case.map(str::to_owned),
        stop_after,
        calls: std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        points_written: points_written.clone(),
    });
    opt.history_sink = Some(probe);
    let res = crate::run_each_with(&osab_mesh::StandardMesher, model, None, &opt, &mut |case| {
        if opt.stop_requested() {
            return Err(osab_solver::Error::Invalid("stopped".into()));
        }
        folder.case(&case).map_err(osab_solver::Error::Invalid)
    });
    opt.history_sink = None;
    let written = points_written.load(Ordering::Relaxed);
    match res {
        Ok(rest) => (folder.finish(model, rest), written),
        Err(e) => (Err(e.to_string()), written),
    }
}

fn has_any_restart_file(dir: &Path) -> bool {
    files(dir)
        .keys()
        .any(|p| p.file_name().is_some_and(|n| n == FILE))
}

fn find_restart_file(dir: &Path) -> Option<std::path::PathBuf> {
    files(dir)
        .keys()
        .find(|p| p.file_name().is_some_and(|n| n == FILE))
        .map(|rel| dir.join(rel))
}

fn assert_folders_equal(expected: &Path, actual: &Path, label: &str) {
    assert!(
        !has_any_restart_file(actual),
        "{label}: finished folder still has restart.bin"
    );
    let a = files(expected);
    let b = files(actual);
    assert!(
        a.keys().eq(b.keys()),
        "{label}: different file sets\nexpected: {:?}\nactual:   {:?}",
        a.keys().collect::<Vec<_>>(),
        b.keys().collect::<Vec<_>>()
    );
    for (name, data) in a {
        assert!(
            data == b[&name],
            "{label}: byte mismatch in {}",
            name.display()
        );
    }
}

#[test]
fn live_public_restart_stop_resume_fallback_and_edited_case() {
    use osab_solver::Setting;
    use serde_json::json;

    // Self-contained model with linear direct, nonlinear exact, nonlinear kept, continuing
    // history (C4b), plastic link with memory, timed + peak snapshots, and substeps < dt.
    let make_model = |scale: f64| -> Model {
        Model::from_json(
            &json!({
                "version": 5,
                "materials": [{"id": "m", "E": 2e8, "nu": 0.3}],
                "sections": [{"id": "s", "A": 0.01, "I22": 1e-4, "I33": 1e-4, "J": 1e-4}],
                "nodes": [
                    {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "2", "x": 0.0, "y": 0.0, "z": 3.0},
                    {"id": "3", "x": 1.0, "y": 0.0, "z": 3.0}
                ],
                "masses": [{"node": "2", "ux": 10.0, "uy": 10.0}],
                "frames": [
                    {"id": "c1", "type": "frame", "nodes": ["1", "2"], "material": "m", "section": "s"}
                ],
                "link_properties": [{
                    "id": "pl",
                    "type": "linear",
                    "k": {"U1": 5000.0},
                    "nonlinear": {
                        "U1": {
                            "law": "plastic",
                            "hysteresis": "kinematic",
                            "points": [[-0.05, -25.0], [-0.002, -10.0], [0.0, 0.0], [0.002, 10.0], [0.05, 25.0]]
                        }
                    }
                }],
                "links": [
                    {"id": "l1", "type": "linear", "nodes": ["3", "2"], "property": "pl"}
                ],
                "supports": [
                    {"node": "1", "fix": "fixed"},
                    {"node": "3", "fix": "fixed"}
                ],
                "monitors": [
                    {"id": "top", "joint": "2", "dof": "UX"}
                ],
                "time_functions": [
                    {"id": "wave", "points": [[0.0, 0.0], [0.04, 15.0], [0.08, -18.0], [0.12, 12.0], [0.16, 0.0]]}
                ],
                "history_cases": [
                    {
                        "id": "H_LIN",
                        "type": "direct",
                        "nonlinear": false,
                        "loads": [{"dir": "X", "function": "wave", "scale": scale}],
                        "steps": {"count": 16, "dt": 0.01},
                        "substeps": {"max": 0.005},
                        "output": {"snapshots": {"times": [0.0, 0.04, 0.12], "at_peak_of": ["top"]}}
                    },
                    {
                        "id": "H_EXACT",
                        "type": "direct",
                        "nonlinear": true,
                        "factor": "exact",
                        "loads": [{"dir": "X", "function": "wave", "scale": scale}],
                        "steps": {"count": 16, "dt": 0.01},
                        "substeps": {"max": 0.005, "min": 1e-6},
                        "on_no_balance": {"action": "carry", "limit": 0.05, "in_a_row": 2},
                        "output": {"snapshots": {"times": [0.04, 0.10], "at_peak_of": ["top"]}}
                    },
                    {
                        "id": "H_KEPT",
                        "type": "direct",
                        "nonlinear": true,
                        "factor": "kept",
                        "loads": [{"dir": "X", "function": "wave", "scale": scale}],
                        "steps": {"count": 16, "dt": 0.01},
                        "substeps": {"max": 0.005, "min": 1e-6},
                        "output": {"snapshots": {"times": [0.08], "at_peak_of": ["top"]}}
                    },
                    {
                        "id": "H_CONT",
                        "type": "direct",
                        "nonlinear": true,
                        "continue_from": "H_EXACT",
                        "loads": [{"dir": "X", "function": "wave", "scale": 0.5 * scale}],
                        "steps": {"count": 10, "dt": 0.01},
                        "substeps": {"max": 0.005, "min": 1e-6}
                    }
                ]
            })
            .to_string(),
        )
        .unwrap()
    };

    let root = temp("live-public-restart");
    let model = make_model(1.0);

    let mut base_opt = RunOptions::default();
    base_opt.resources.threads = Setting::Value(1);
    base_opt.history_side_by_side = Setting::Value(1);

    // 1. Uninterrupted baseline.
    let expected = root.join("expected");
    let (res, written) = run_folder_probe(&expected, &model, &base_opt, false, None, None);
    res.unwrap();
    assert_eq!(written, 0, "points must be off by default");
    assert!(!has_any_restart_file(&expected));

    // 2. Periodic points on (small interval so points actually write).
    let periodic = root.join("periodic");
    let mut per_opt = base_opt.clone();
    per_opt.restart_every = Some(Duration::from_nanos(1));
    let (res, written) = run_folder_probe(&periodic, &model, &per_opt, false, None, None);
    res.unwrap();
    assert!(written > 10, "expected periodic points to write");
    assert_folders_equal(&expected, &periodic, "public periodic");

    // 3. Stop at three points across linear, exact, kept, and continued cases and resume.
    for (case_id, stops) in [
        ("H_LIN", [3usize, 5, 7]),
        ("H_EXACT", [3, 6, 9]),
        ("H_KEPT", [3, 5, 8]),
        ("H_CONT", [3, 4, 5]),
    ] {
        let dir = root.join(format!("stop-{case_id}"));
        for (idx, &after) in stops.iter().enumerate() {
            let (res, written) =
                run_folder_probe(&dir, &model, &base_opt, idx > 0, Some(case_id), Some(after));
            let err = res.unwrap_err();
            assert!(err.contains("stopped"), "{case_id} stop {idx}: {err}");
            assert!(written >= 1, "{case_id} stop {idx}: expected point written");
            assert!(
                has_any_restart_file(&dir),
                "{case_id} stop {idx}: expected restart.bin on disk"
            );
        }
        let (res, _) = run_folder_probe(&dir, &model, &base_opt, true, None, None);
        res.unwrap();
        assert_folders_equal(&expected, &dir, &format!("public 3-stop {case_id}"));
    }

    // 4. Truncated newest slot falls back to the surviving slot.
    let fallback = root.join("fallback-slot");
    let (res, _) = run_folder_probe(
        &fallback,
        &model,
        &base_opt,
        false,
        Some("H_EXACT"),
        Some(5),
    );
    assert!(res.unwrap_err().contains("stopped"));
    let (res, _) = run_folder_probe(&fallback, &model, &base_opt, true, Some("H_EXACT"), Some(5));
    assert!(res.unwrap_err().contains("stopped"));
    let rpath = find_restart_file(&fallback).expect("restart.bin after two stops");
    let mut bytes = fs::read(&rpath).unwrap();
    // Generation 1 sits on slot 1 (starting at PAGE); truncating 1 byte invalidates slot 1
    // while slot 0 (generation 0) remains intact.
    assert!(bytes.len() > PAGE as usize);
    bytes.truncate(bytes.len() - 1);
    fs::write(&rpath, bytes).unwrap();
    let (res, _) = run_folder_probe(&fallback, &model, &base_opt, true, None, None);
    res.unwrap();
    assert_folders_equal(&expected, &fallback, "public truncated newest slot");

    // 5. Edited case: stale points refused, case runs from start to edited baseline.
    let edited_model = make_model(1.25);
    let edited_expected = root.join("edited-expected");
    run_folder_probe(
        &edited_expected,
        &edited_model,
        &base_opt,
        false,
        None,
        None,
    )
    .0
    .unwrap();
    let edited_resume = root.join("edited-resume");
    let (res, _) = run_folder_probe(
        &edited_resume,
        &model,
        &base_opt,
        false,
        Some("H_EXACT"),
        Some(6),
    );
    assert!(res.unwrap_err().contains("stopped"));
    let (res, _) = run_folder_probe(&edited_resume, &edited_model, &base_opt, true, None, None);
    res.unwrap();
    assert_folders_equal(&edited_expected, &edited_resume, "public edited case");

    // 6. Side-by-side stretch stopped mid-stretch and resumed matches uninterrupted 4-thread run.
    let mut con_opt = RunOptions::default();
    con_opt.resources.threads = Setting::Value(4);
    con_opt.history_side_by_side = Setting::Value(0);
    let con_expected = root.join("con-expected");
    run_folder_probe(&con_expected, &model, &con_opt, false, None, None)
        .0
        .unwrap();
    let con_stop = root.join("con-stop");
    let (res, _) = run_folder_probe(&con_stop, &model, &con_opt, false, None, Some(6));
    assert!(res.unwrap_err().contains("stopped"));
    let (res, _) = run_folder_probe(&con_stop, &model, &con_opt, true, None, None);
    res.unwrap();
    assert_folders_equal(&con_expected, &con_stop, "public side-by-side stop/resume");

    fs::remove_dir_all(root).unwrap();
}

/// Record successful reads independently of the numerical comparisons.
struct EndProbe {
    folder: crate::store::FolderSink,
    reuse: bool,
    hits: std::sync::Mutex<Vec<String>>,
}

impl osab_solver::EndPointStore for EndProbe {
    fn save(&self, id: &str, point: osab_solver::HistoryRestart) -> Result<(), osab_solver::Error> {
        self.folder.save(id, point)
    }
    fn load(&self, id: &str) -> Option<osab_solver::HistoryRestart> {
        if !self.reuse {
            return None;
        }
        let point = self.folder.load(id)?;
        self.hits.lock().unwrap().push(id.to_owned());
        Some(point)
    }
}

impl osab_solver::HistorySink for EndProbe {
    fn end_points(&self) -> Option<osab_solver::EndPoints<'_>> {
        Some(osab_solver::EndPoints {
            store: self,
            hinges: None,
        })
    }
    fn begin(
        &self,
        id: &str,
        columns: &[HistoryColumn],
    ) -> Result<
        (
            Box<dyn osab_solver::HistoryCaseSink>,
            Option<osab_solver::HistoryRestart>,
        ),
        osab_solver::Error,
    > {
        self.folder.begin(id, columns)
    }
    fn finish(
        &self,
        stream: Box<dyn osab_solver::HistoryCaseSink>,
        max: osab_solver::results::CaseResults,
        min: osab_solver::results::CaseResults,
    ) -> Result<(), osab_solver::Error> {
        osab_solver::HistorySink::finish(&self.folder, stream, max, min)
    }
}

fn chain_model(force: f64) -> Model {
    Model::from_json(&serde_json::json!({
        "version":5,"materials":[],"sections":[],
        "nodes":[{"id":"A"},{"id":"B","x":1}],
        "supports":[{"node":"A","fix":"fixed"},{"node":"B","fix":["uy","uz","rx","ry","rz"]}],
        "masses":[{"node":"B","ux":1}],
        "mass_source":{"elements":false,"joint_masses":true,"lateral_only":false,"lump_at_stories":false},
        "link_properties":[{"id":"P","stiffness":{"U1":2000},"nonlinear":{
            "U1":{"law":"plastic","hysteresis":"kinematic","points":[[-0.04,-50],[-0.01,-20],[0,0],[0.01,20],[0.04,50]]}}}],
        "links":[{"id":"L","type":"linear","nodes":["A","B"],"property":"P"}],
        "load_patterns":[{"id":"G","node_loads":[{"node":"B","fx":force}]}],
        "load_cases":[{"id":"S","loads":[{"pattern":"G"}],"nonlinear":{}},
                      {"id":"T","loads":[{"pattern":"G","scale":-0.5}],"nonlinear":{"continue_from":"S"}}],
        "time_functions":[{"id":"p","points":[[0,0],[0.02,8],[0.06,-4],[0.1,0]]}],
        "history_cases":[
            {"id":"H","type":"direct","nonlinear":true,"continue_from":"S",
                "loads":[{"dir":"X","function":"p"}],"steps":{"count":10,"dt":0.01}},
            {"id":"I","type":"direct","nonlinear":true,"continue_from":"H",
                "loads":[{"dir":"X","function":"p"}],"steps":{"count":10,"dt":0.01}},
            {"id":"J","type":"direct","nonlinear":true,"continue_from":"I",
                "loads":[{"dir":"X","function":"p"}],"steps":{"count":10,"dt":0.01}}
        ]
    }).to_string()).unwrap()
}

#[test]
fn named_end_points_match_static_and_direct_chains_and_reject_stale_sources() {
    let root = temp("named-end-points");
    let model = chain_model(24.);
    let run = |dir: &Path, reuse: bool| {
        let probe = std::sync::Arc::new(EndProbe {
            folder: crate::store::FolderSink::new(RunWriter::create(dir, &model).unwrap()),
            reuse,
            hits: Default::default(),
        });
        let mut opt = RunOptions::default();
        opt.resources.threads = osab_solver::Setting::Value(1);
        opt.history_sink = Some(probe.clone());
        let blocked = dir.ends_with("blocked");
        if blocked {
            fs::write(dir.join("endpoints"), b"occupied").unwrap();
        }
        let rest = crate::run_each_with(
            &osab_mesh::StandardMesher,
            &model,
            None,
            &opt,
            &mut |case| {
                probe
                    .folder
                    .case(&case)
                    .map_err(osab_solver::Error::Invalid)
            },
        )
        .unwrap();
        if blocked {
            for id in ["S", "H"] {
                assert!(
                    rest.notes
                        .iter()
                        .any(|n| n.contains(&format!("could not save end point for {id}"))),
                    "{:?}",
                    rest.notes
                );
            }
        }
        probe.folder.finish(&model, rest).unwrap();
        let hits = probe.hits.lock().unwrap();
        if reuse {
            // S -> T, S -> H, H -> I, H -> I -> J.
            assert_eq!(hits.iter().filter(|id| *id == "S").count(), 2);
            for source in ["H", "I"] {
                assert!(hits.iter().any(|id| id == source), "{hits:?}");
            }
        } else {
            assert!(hits.is_empty());
        }
    };
    let off = root.join("integrate");
    let on = root.join("reuse");
    run(&root.join("blocked"), false);
    run(&off, false);
    run(&on, true);
    assert_eq!(files(&on.join("endpoints")).len(), 5);
    assert!(files(&off) == files(&on));
    let edited = chain_model(22.);
    let keys = crate::store::fingerprints(&model);
    let other = RunWriter::create(&root.join("edited"), &edited).unwrap();
    let original = RunWriter::create(&root.join("original"), &model).unwrap();
    for id in ["S", "H", "I"] {
        let path = on.join("endpoints").join(format!("{}.bin", keys.cases[id]));
        let (_, mut point) = read_slot(&mut File::open(path).unwrap(), 0).unwrap();
        assert!(point.state.names.contains("joint"));
        assert!(point.state.extras.is_empty());
        assert!(point.state.components[0].memory.is_some());
        assert!(point.state.u.iter().any(|&x| f64::from_bits(x) != 0.));
        let (new_path, _, new_key) = other.end_key(id).unwrap();
        assert_ne!(point.fingerprint, new_key);
        fs::create_dir_all(new_path.parent().unwrap()).unwrap();
        write_page(&new_path, 0, &point).unwrap();
        assert!(other.load_end(id).is_none());
        let path = original.end_key(id).unwrap().0;
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        write_page(&path, 0, &point).unwrap();
        assert!(original.load_end(id).is_some());
        point.build.as_mut().unwrap().checksum ^= 1;
        write_page(&path, 0, &point).unwrap();
        assert!(original.load_end(id).is_none());
        fs::write(path, b"OWR5").unwrap();
        assert!(original.load_end(id).is_none());
    }
    drop((original, other));
    fs::remove_dir_all(root).unwrap();
}

/// A case that starts from a saved end point holds the ground motion of the cases before it, each with its own mass
/// source, exactly as after integrating them: link forces, reactions and the balance check included.
#[test]
fn a_saved_end_point_carries_the_held_ground_motion() {
    let root = temp("held-ground");
    let case = |id: &str, from: Option<&str>, start: f64, source: &str, first: Option<&str>| {
        let mut c = serde_json::json!({"id": id, "type": "direct", "nonlinear": true, "mass_source": source,
            "loads": [{"dir": "X", "function": "q", "arrival": -start}], "steps": {"count": 10, "dt": 0.01},
            "output": {"snapshots": {"times": [0.0, 0.05, 0.1]}}});
        if let Some(from) = from {
            c["continue_from"] = from.into();
        }
        if let Some(v) = first {
            c["first_value"] = v.into();
        }
        c
    };
    let mut m = serde_json::to_value(chain_model(24.)).unwrap();
    m["nodes"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"id": "C", "x": 1, "z": 1}));
    m["links"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"id": "R", "type": "rigid", "nodes": ["B", "C"]}));
    m["masses"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"node": "C", "ux": 2}));
    m["load_patterns"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"id": "W", "node_loads": [{"node": "C", "fz": -9.80665}]}));
    let mut light = m.as_object_mut().unwrap().remove("mass_source").unwrap();
    light["id"] = "LIGHT".into();
    let mut heavy = light.clone();
    heavy["id"] = "HEAVY".into();
    heavy["loads"] = serde_json::json!([{"pattern": "W"}]);
    m["mass_sources"] = serde_json::json!([light, heavy]);
    m["time_functions"] = serde_json::json!([{"id": "q", "points": [[0, 0.5], [0.05, 6], [0.1, 2], [0.2, -3], [0.3, 1]]}]);
    m["history_cases"] = serde_json::json!([
        case("H", None, 0.0, "LIGHT", None),
        case("I", Some("H"), 0.1, "HEAVY", None),
        case("J", Some("I"), 0.2, "LIGHT", None),
        case("K", Some("I"), 0.2, "HEAVY", Some("applied"))
    ]);
    let model = Model::from_json(&m.to_string()).unwrap();
    let run = |dir: &Path, reuse: bool| {
        let probe = std::sync::Arc::new(EndProbe {
            folder: crate::store::FolderSink::new(RunWriter::create(dir, &model).unwrap()),
            reuse,
            hits: Default::default(),
        });
        let mut opt = RunOptions::default();
        opt.resources.threads = osab_solver::Setting::Value(1);
        opt.history_sink = Some(probe.clone());
        let rest = crate::run_each_with(
            &osab_mesh::StandardMesher,
            &model,
            None,
            &opt,
            &mut |case| {
                probe
                    .folder
                    .case(&case)
                    .map_err(osab_solver::Error::Invalid)
            },
        )
        .unwrap();
        assert!(
            !rest.notes.iter().any(|n| n.contains("do not balance")),
            "{:#?}",
            rest.notes
        );
        probe.folder.finish(&model, rest).unwrap();
        let hits = probe.hits.lock().unwrap().clone();
        hits
    };
    let (integrated, reused) = (root.join("integrate"), root.join("reuse"));
    assert!(run(&integrated, false).is_empty());
    let hits = run(&reused, true);
    for source in ["H", "I"] {
        assert!(hits.iter().any(|id| id == source), "{hits:?}");
    }
    assert!(files(&integrated) == files(&reused));
    // The folders hold the rigid link's forces, so the comparison covers them.
    let mut stored = super::super::Stored::open(&reused).unwrap();
    let largest = stored.entry("J", Some("max")).unwrap();
    let block = stored
        .readable_block(largest, osab_solver::later::Kind::Primary)
        .unwrap()
        .unwrap();
    let r = block["links"]
        .as_array()
        .unwrap()
        .iter()
        .find(|l| l["element"] == "R");
    assert!(r.is_some(), "{}", block["links"]);
    drop(stored);
    fs::remove_dir_all(root).unwrap();
}

#[cfg(windows)]
#[test]
fn a_restart_point_with_a_file_held_for_a_moment_is_not_lost() {
    use std::os::windows::fs::OpenOptionsExt;
    let root = temp("held");
    let hold = |path: &Path| {
        let mut how = OpenOptions::new();
        let held = how.read(true).share_mode(0).open(path).unwrap();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(held);
        })
    };
    for name in [FILE, "steps.bin", "hist.bin", "hist.json", "u.bin"] {
        save_pair(&root);
        // Held when the case is put aside for the new run.
        let release = hold(&root.join("cases/0").join(name));
        let mut w = RunWriter::resume(&root, &model()).unwrap();
        release.join().unwrap();
        // Held when it is taken up again.
        let release = hold(&root.join(PARKED).join("0").join(name));
        let (mut s, p) = w.restartable_history("H", &columns()).unwrap();
        release.join().unwrap();
        assert_eq!(p, Some(state(2)), "{name}");
        // Held when the next point is written.
        let opt = RunOptions::default();
        opt.stop.store(true, Ordering::Release);
        let release = hold(&root.join("cases/0").join(FILE));
        assert!(s.checkpoint(&opt, || state(3)).unwrap(), "{name}");
        release.join().unwrap();
        drop(s);
        drop(w);
        let point = newest(&root.join("cases/0")).unwrap().1;
        assert_eq!(point.state, state(3), "{name}");
    }
    fs::remove_dir_all(root).unwrap();
}
