//! Cases with steps in the results folder: the step table,
//! the histories, the snapshots with their kinds and the case's maximum and minimum read back exactly; a folder
//! with such a case is format 9, one without stays format 8; their kinds are the run's, never made again; a
//! damaged step names the case and the step.

use std::path::{Path, PathBuf};

use osab_engine::store::{
    self as folder, Coordinate, HistoryColumn, StepRow, Stored, SNAPSHOT, VERSION, VERSION_STEPS,
};
use osab_solver::later::Kind;
use osab_solver::results::{CaseResults, Step};
use osab_solver::{Error, Model};

fn building() -> Model {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/benchmarks/b70_p_delta_building/model.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "osab-steps-test-{}-{name}.results",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    dir
}

fn flat(c: &CaseResults) -> Vec<f64> {
    c.displacements
        .iter()
        .flat_map(|d| d.values.as_array())
        .collect()
}

fn version(dir: &Path) -> u64 {
    let ix: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("index.json")).unwrap()).unwrap();
    ix["version"].as_u64().unwrap()
}

/// The model's run into a folder, then a made-up case with steps "PUSH" (its steps the run's cases, as
/// stand-ins): steps 1 to 5 at levels 0.2 ... 1, snapshots at steps 2 and 5, two histories. Gives the run's
/// cases and the rows written.
fn with_steps(dir: &Path) -> (Vec<CaseResults>, Vec<StepRow>, Vec<[f64; 2]>) {
    let model = building();
    osab_solver::later::set_at_run(&[Kind::Frames]);
    let mut w = folder::RunWriter::create(dir, &model).unwrap();
    let mut cases = Vec::new();
    let rest = osab_engine::run_each(&model, None, &mut |c| {
        w.case(&c).map_err(Error::Invalid)?;
        cases.push(c);
        Ok(())
    })
    .unwrap();
    osab_solver::later::reset_at_run();
    let columns = [
        HistoryColumn {
            monitor: "roof-ux".into(),
            definition: serde_json::json!({ "joint": "N45", "dof": "UX" }),
        },
        HistoryColumn {
            monitor: "base-x".into(),
            definition: serde_json::json!({ "base": "FX" }),
        },
    ];
    let mut steps = w.steps(Coordinate::Level, &columns, &[]).unwrap();
    let (mut rows, mut hist) = (Vec::new(), Vec::new());
    for n in 1..=5u32 {
        let snap = n == 2 || n == 5;
        let row = StepRow {
            number: n,
            flags: if snap { SNAPSHOT } else { 0 },
            level: 0.2 * f64::from(n),
            time: 0.0,
            stage: 0,
            substep: 0,
        };
        let h = [0.01 * f64::from(n), -100.0 * f64::from(n)];
        steps
            .step(row, &h, snap.then(|| &cases[n as usize % cases.len()]))
            .unwrap();
        rows.push(row);
        hist.push(h);
    }
    let mut max = cases[0].clone();
    max.id = osab_solver::Id("PUSH".into());
    max.step = Some(Step::Max);
    let mut min = cases[1].clone();
    min.id = max.id.clone();
    min.step = Some(Step::Min);
    w.case_with_steps(steps, &max, &min).unwrap();
    w.finish(&model, rest).unwrap();
    (cases, rows, hist)
}

#[test]
fn a_case_with_steps_reads_back_exactly() {
    let dir = scratch("round-trip");
    let (cases, rows, hist) = with_steps(&dir);
    assert_eq!(version(&dir), u64::from(VERSION_STEPS));
    let mut stored = Stored::open(&dir).unwrap();
    let max = stored.entry("PUSH", Some("max")).unwrap();
    let min = stored.entry("PUSH", Some("min")).unwrap();
    assert_eq!((max, min), (cases.len(), cases.len() + 1));
    for k in [max, min] {
        let e = &stored.cases()[k];
        assert!(e.stored && e.made_by_run() && !e.from_displacements());
        let info = e.steps.as_ref().unwrap();
        assert_eq!((info.folder.as_str(), info.count), ("cases/0", 5));
        assert_eq!(info.coordinate, Coordinate::Level);
        assert_eq!(stored.steps(k).unwrap(), rows);
    }
    let (columns, values) = stored.history(max).unwrap();
    assert_eq!(columns.len(), 2);
    assert_eq!(columns[1].monitor, "base-x");
    let values: Vec<[f64; 2]> = values.iter().map(|v| [v[0], v[1]]).collect();
    assert_eq!(values, hist);
    // The snapshots: steps 2 and 5.
    for (k, n) in [(0, 2usize), (1, 5)] {
        let c = &cases[n % cases.len()];
        assert_eq!(stored.snapshot(max, k).unwrap(), flat(c));
        let frames = stored
            .snapshot_block(max, k, Kind::Frames)
            .unwrap()
            .unwrap();
        assert_eq!(frames, folder::fields(c, Kind::Frames));
    }
    assert!(stored.snapshot(max, 2).is_err());
    // The maximum and minimum: every kind stored by the run, as given.
    assert_eq!(stored.displacements(max).unwrap(), flat(&cases[0]));
    assert_eq!(stored.displacements(min).unwrap(), flat(&cases[1]));
    for kind in Kind::ALL {
        assert!(
            stored.stored(max, kind) && stored.stored(min, kind),
            "{kind:?}"
        );
    }
    // Deleting the derived kinds keeps theirs.
    stored.delete_derived().unwrap();
    assert!(stored.stored(max, Kind::Shells) && !stored.stored(0, Kind::Frames));
    // A case without steps has none.
    assert!(stored.steps(0).unwrap_err().contains("it has no steps"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_folder_without_steps_stays_format_8() {
    let model = building();
    let dir = scratch("plain");
    osab_solver::later::set_at_run(&[]);
    let mut w = folder::RunWriter::create(&dir, &model).unwrap();
    let rest = osab_engine::run_each(&model, None, &mut |c| w.case(&c).map_err(Error::Invalid));
    osab_solver::later::reset_at_run();
    w.finish(&model, rest.unwrap()).unwrap();
    assert_eq!(version(&dir), u64::from(VERSION));
    assert!(!dir.join("cases").exists());
    let text = std::fs::read_to_string(dir.join("index.json")).unwrap();
    assert!(!text.contains("stored") && !text.contains("steps"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_damaged_step_names_the_case_and_the_step() {
    let dir = scratch("damaged");
    with_steps(&dir);
    let path = dir.join("cases/0/steps.bin");
    let mut bytes = std::fs::read(&path).unwrap();
    // A byte of the third record's values (head 16, records of 8 + 48 bytes).
    bytes[16 + 2 * 56 + 20] ^= 1;
    std::fs::write(&path, bytes).unwrap();
    let stored = Stored::open(&dir).unwrap();
    let k = stored.entry("PUSH", Some("max")).unwrap();
    let e = stored.steps(k).unwrap_err();
    assert!(
        e.contains("saved step 3 of case PUSH") && e.contains("check sum"),
        "{e}"
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_step_whose_flags_and_snapshot_disagree_is_refused() {
    let model = building();
    let dir = scratch("flags");
    let mut w = folder::RunWriter::create(&dir, &model).unwrap();
    let mut steps = w.steps(Coordinate::Time, &[], &[]).unwrap();
    let row = StepRow {
        number: 1,
        flags: SNAPSHOT,
        level: 0.0,
        time: 0.01,
        stage: 0,
        substep: 0,
    };
    assert!(steps.step(row, &[], None).is_err());
    assert!(steps
        .step(StepRow { flags: 0, ..row }, &[1.0], None)
        .is_err());
    steps.step(StepRow { flags: 0, ..row }, &[], None).unwrap();
    drop(steps);
    drop(w);
    std::fs::remove_dir_all(&dir).unwrap();
}
