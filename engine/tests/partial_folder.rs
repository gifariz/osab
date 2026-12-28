//! The index written per finished case: while a run goes on, and when
//! it stops before its end, the folder's index names the cases handed on so far, marked partial; those cases
//! read back exactly; what needs the end of the run is refused; a finished folder is as before.

use std::path::{Path, PathBuf};

use osab_engine::store::{self as folder, Stored};
use osab_solver::later::Kind;
use osab_solver::results::CaseResults;
use osab_solver::{Error, Model};

fn building() -> Model {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/benchmarks/b70_p_delta_building/model.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "osab-partial-test-{}-{name}.results",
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

fn index(dir: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(dir.join("index.json")).unwrap()).unwrap()
}

/// Runs the model into a folder, the index written after every case, and stops (an error) after `stop`
/// cases; checks after each case that the folder reads the cases handed on. Gives the cases handed on.
fn run_until(model: &Model, dir: &Path, stop: Option<usize>) -> Vec<CaseResults> {
    osab_solver::later::set_at_run(&[]);
    let mut w = folder::RunWriter::create(dir, model).unwrap();
    w.index_every(std::time::Duration::ZERO);
    let mut cases: Vec<CaseResults> = Vec::new();
    let rest = osab_engine::run_each(model, None, &mut |c| {
        if Some(cases.len()) == stop {
            return Err(Error::Invalid("stopped by the test".into()));
        }
        w.case(&c).map_err(Error::Invalid)?;
        cases.push(c);
        // While the run goes on: the cases handed on read back exactly, the folder is not a finished one.
        let partial = Stored::open_partial(dir).unwrap();
        assert!(partial.partial());
        assert_eq!(partial.cases().len(), cases.len());
        let k = cases.len() - 1;
        assert_eq!(partial.displacements(k).unwrap(), flat(&cases[k]));
        assert!(partial.block(k, Kind::Primary).unwrap().is_some());
        Ok(())
    });
    osab_solver::later::reset_at_run();
    match rest {
        Ok(rest) => w.finish(model, rest).unwrap(),
        Err(_) => drop(w),
    }
    cases
}

#[test]
fn a_run_that_stops_leaves_the_cases_it_handed_on() {
    let model = building();
    let dir = scratch("stopped");
    let cases = run_until(&model, &dir, Some(3));
    assert_eq!(cases.len(), 3);
    assert_eq!(index(&dir)["partial"], true);
    let e = Stored::open(&dir).err().unwrap();
    assert!(
        e.contains("the run did not finish (3 of its cases stored)"),
        "{e}"
    );
    let mut partial = Stored::open_partial(&dir).unwrap();
    for (k, c) in cases.iter().enumerate() {
        assert_eq!(partial.displacements(k).unwrap(), flat(c));
        let primary = osab_engine::store::get(&mut partial, k, Kind::Primary).unwrap();
        assert_eq!(
            primary["reactions"],
            serde_json::to_value(&c.reactions).unwrap()
        );
    }
    // What needs the end of the run.
    for e in [
        partial.summary().err().unwrap(),
        partial.run_state().err().unwrap(),
        folder::make(&mut partial, &[0], Kind::Frames)
            .err()
            .unwrap(),
    ] {
        assert!(e.contains("the run did not finish"), "{e}");
    }
    assert!(!dir.join("index.json.tmp").exists());
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_record_cut_short_after_the_last_indexed_case_is_not_read() {
    let model = building();
    let dir = scratch("cut");
    let cases = run_until(&model, &dir, Some(2));
    // A crash while the next case's displacements were written.
    let mut f = std::fs::OpenOptions::new()
        .append(true)
        .open(dir.join("u.bin"))
        .unwrap();
    std::io::Write::write_all(&mut f, &[7u8; 13]).unwrap();
    drop(f);
    let partial = Stored::open_partial(&dir).unwrap();
    assert_eq!(partial.cases().len(), 2);
    for (k, c) in cases.iter().enumerate() {
        assert_eq!(partial.displacements(k).unwrap(), flat(c));
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_finished_folder_has_a_whole_index() {
    let model = building();
    let dir = scratch("finished");
    let cases = run_until(&model, &dir, None);
    let ix = index(&dir);
    assert!(ix.get("partial").is_none());
    assert!(!dir.join("index.json.tmp").exists());
    let stored = Stored::open(&dir).unwrap();
    assert!(!stored.partial());
    assert_eq!(stored.cases().len(), cases.len());
    assert!(stored.modes() > 0);
    std::fs::remove_dir_all(&dir).unwrap();
}
