//! Results worked out later by a replay of the run (combinations with a maximum and a minimum): the
//! combinations' parts are kept in memory only as far as the free memory allows, the rest in the
//! temporary file, as in a run; the results are the same. (A test file of its own: the free memory given
//! here is a setting of the whole process.)

use std::path::Path;

use osab_engine::store::{self as folder, fields, Stored};
use osab_solver::later::Kind;
use osab_solver::{Error, Model};

#[test]
fn a_replay_keeps_its_parts_within_the_free_memory() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/benchmarks/b26_load_combinations/model.json");
    let model: Model = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let full = osab_engine::run(&model).unwrap();
    let dir = std::env::temp_dir().join(format!(
        "osab-replay-memory-test-{}.results",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    osab_solver::later::set_at_run(&[]);
    let mut w = folder::RunWriter::create(&dir, &model).unwrap();
    let rest = osab_engine::run_each(&model, None, &mut |c| w.case(&c).map_err(Error::Invalid));
    osab_solver::later::reset_at_run();
    w.finish(&model, rest.unwrap()).unwrap();

    // Next to no memory free: every part goes to the file.
    osab_solver::memory::set_available(Some((1 << 30) + 1));
    let before = osab_solver::memory::parts_written();
    let mut stored = Stored::open(&dir).unwrap();
    let bounds = stored
        .cases()
        .iter()
        .position(|c| c.step.is_some())
        .expect("a combination with a maximum and a minimum");
    let v = folder::get(&mut stored, bounds, Kind::Frames).unwrap();
    osab_solver::memory::set_available(None);
    assert_eq!(v, fields(&full.cases[bounds], Kind::Frames));
    assert!(
        osab_solver::memory::parts_written() > before,
        "the replay kept every part in memory"
    );
    for (i, c) in full.cases.iter().enumerate() {
        let v = stored.block(i, Kind::Frames).unwrap().expect("stored");
        assert_eq!(v, fields(c, Kind::Frames), "{}", c.id);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
