//! A disk that gets full while a history is written: the run ends with an error that says so, its folder is never read as
//! a finished one, and the next run takes its place.

use std::io::ErrorKind::{PermissionDenied, StorageFull};
use std::sync::Arc;

use osab_solver::results::{CaseResults, HistoryColumn, StepRecord};
use osab_solver::{Error, HistoryCaseSink, HistoryRestart, HistorySink, Model, RunOptions};
use serde_json::json;

use super::format::io;
use super::{FolderSink, RunWriter, Stored};

/// A results folder whose disk is full at the write of the history's output step `at`.
struct Full {
    inner: Arc<FolderSink>,
    at: Option<usize>,
}

struct FullCase {
    inner: Box<dyn HistoryCaseSink>,
    at: Option<usize>,
    steps: usize,
}

impl HistorySink for Full {
    fn begin(
        &self,
        id: &str,
        columns: &[HistoryColumn],
    ) -> Result<(Box<dyn HistoryCaseSink>, Option<HistoryRestart>), Error> {
        let (inner, restart) = self.inner.begin(id, columns)?;
        let (at, steps) = (self.at, 0);
        Ok((Box::new(FullCase { inner, at, steps }), restart))
    }

    fn finish(
        &self,
        stream: Box<dyn HistoryCaseSink>,
        max: CaseResults,
        min: CaseResults,
    ) -> Result<(), Error> {
        let case = stream.into_any().downcast::<FullCase>().unwrap();
        HistorySink::finish(&*self.inner, case.inner, max, min)
    }
}

impl HistoryCaseSink for FullCase {
    fn sample(
        &mut self,
        row: StepRecord,
        values: &[f64],
        snapshot: Option<CaseResults>,
    ) -> Result<(), Error> {
        self.steps += 1;
        if self.at == Some(self.steps) {
            let path = std::path::Path::new("u.bin");
            return Err(Error::Write(io("write", path, StorageFull.into())));
        }
        self.inner.sample(row, values, snapshot)
    }

    fn snapshots(
        &mut self,
        snapshots: std::collections::BTreeMap<usize, CaseResults>,
    ) -> Result<(), Error> {
        self.inner.snapshots(snapshots)
    }

    fn checkpoint(&mut self, build: &mut dyn FnMut() -> HistoryRestart) -> Result<bool, Error> {
        self.inner.checkpoint(build)
    }

    fn saved_rows(&self) -> usize {
        self.inner.saved_rows()
    }

    fn into_any(self: Box<Self>) -> Box<dyn std::any::Any + Send> {
        self
    }
}

const STEPS: usize = 40;

/// A column with a mass at its top, under a still load and an earthquake.
fn model() -> Model {
    serde_json::from_value(json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "C30", "type": "concrete", "E": 2.7e7, "nu": 0.2, "fc": 30_000.0}],
        "sections": [{"id": "R", "shape": {"type": "rectangle", "depth": 0.6, "width": 0.4}}],
        "nodes": [{"id": "0", "x": 0.0, "y": 0.0, "z": 0.0}, {"id": "1", "x": 0.0, "y": 0.0, "z": 3.0}],
        "frames": [{"id": "C1", "type": "frame", "nodes": ["0", "1"], "material": "C30", "section": "R"}],
        "supports": [{"node": "0", "fix": "fixed"}],
        "load_patterns": [{"id": "N", "node_loads": [{"node": "1", "fz": -1000.0}]}],
        "load_cases": [{"id": "N", "loads": [{"pattern": "N"}]}],
        "masses": [{"node": "1", "ux": 100.0, "uy": 100.0}],
        "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
        "time_functions": [{"id": "ONE", "points": [[0.0, 1.0], [10.0, 1.0]]}],
        "history_cases": [{"id": "EQ", "type": "direct", "nonlinear": false,
            "loads": [{"dir": "X", "function": "ONE"}], "steps": {"count": STEPS, "dt": 0.005}}]
    }))
    .unwrap()
}

/// The run into `dir`.
fn run(dir: &std::path::Path, at: Option<usize>) -> Result<(), Error> {
    let model = model();
    let folder = Arc::new(FolderSink::new(RunWriter::create(dir, &model).unwrap()));
    let mut options = RunOptions::default();
    let inner = folder.clone();
    options.history_sink = Some(Arc::new(Full { inner, at }));
    let mesher = osab_mesh::StandardMesher;
    let end = crate::run_each_with(&mesher, &model, None, &options, &mut |c| {
        folder.case(&c).map_err(Error::Write)
    });
    options.history_sink = None;
    end.and_then(|rest| folder.finish(&model, rest).map_err(Error::Write))
}

#[test]
fn a_full_disk_ends_the_run_with_its_name_and_leaves_no_finished_folder() {
    let dir = std::env::temp_dir().join(format!("osab-full-disk-{}.results", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let error = run(&dir, Some(STEPS / 2)).unwrap_err();
    assert!(matches!(error, Error::Write(_)), "{error:?}");
    assert_eq!(
        error.to_string(),
        "the disk is full: u.bin could not be written. Free some space on this disk and run again"
    );
    assert_eq!(osab_solver::api::ErrorReport::from(error).kind, "io");
    // No reader takes the folder for a finished run, and the history's own folder gives its space back.
    assert!(Stored::open(&dir).is_err());
    assert!(!dir.join("cases").join("0").exists());

    // Run again with space: the whole folder.
    run(&dir, None).unwrap();
    let stored = Stored::open(&dir).unwrap();
    stored.entry("EQ", Some("max")).unwrap();
    drop(stored);
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_full_disk_is_told_from_other_errors() {
    let path = std::path::Path::new("u.bin");
    #[cfg(windows)]
    let codes = [112];
    #[cfg(not(windows))]
    let codes = [28];
    for code in codes {
        let e = std::io::Error::from_raw_os_error(code);
        assert!(io("write", path, e).starts_with("the disk is full: u.bin"));
    }
    let other = io("write", path, PermissionDenied.into());
    assert!(other.starts_with("write u.bin: "), "{other}");
}
