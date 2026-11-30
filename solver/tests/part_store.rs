//! Combinations with a maximum and a minimum are worked out from a store of their parts' values, in
//! memory up to an allowance and beyond it in a temporary file, a piece of the values at a time
//! (docs/phases/MEMORY_DESIGN.md, Part B). Where the parts are kept, the size of the pieces and the
//! number of threads change no result: every benchmark model with such combinations gives the same
//! results byte for byte. One test: the settings are the whole process's.

use osab_solver::{analyze, memory, parallel, Model};

fn models_with_bounds() -> Vec<(String, Model)> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/benchmarks");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("benchmark folder") {
        let path = entry.expect("entry").path().join("model.json");
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        // Models with areas to mesh are left out (the solver alone cannot read them).
        let Ok(model) = Model::from_json(&text) else {
            continue;
        };
        if model
            .load_combinations
            .iter()
            .any(|c| !osab_solver::combine::is_single(&model, c))
        {
            out.push((path.display().to_string(), model));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[test]
fn results_are_the_same_wherever_the_parts_are_kept() {
    let models = models_with_bounds();
    assert!(models.len() >= 5, "benchmark models with combinations");
    // The results without the run's message about how the memory was planned.
    let json = |m: &Model| {
        let mut r = analyze(m).unwrap();
        r.notes.retain(|n| !n.starts_with("Memory"));
        serde_json::to_string(&r).unwrap()
    };
    for (name, model) in &models {
        // All in memory, a million values at a time, one thread.
        memory::set_part_store(Some(u64::MAX));
        memory::set_fold_piece(0);
        parallel::set_threads(1);
        let reference = json(model);

        // Every part in the file, seven values at a time.
        let written = memory::parts_written();
        memory::set_part_store(Some(0));
        memory::set_fold_piece(7);
        assert!(json(model) == reference, "{name}: parts in a file");
        assert!(memory::parts_written() > written, "{name}: nothing written");

        // Some in memory and some in the file, 1000 values at a time, four threads.
        memory::set_part_store(Some(20_000));
        memory::set_fold_piece(1000);
        parallel::set_threads(4);
        assert!(json(model) == reference, "{name}: parts in both");
    }
    memory::set_part_store(None);
    memory::set_fold_piece(0);
    parallel::set_threads(1);
}
