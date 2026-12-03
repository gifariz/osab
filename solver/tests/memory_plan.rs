//! A run plans itself around the free memory (`osab_solver::memory::plan`, docs/phases/MEMORY_DESIGN.md
//! Part D): fewer cases solved together, fewer threads in the factorizations, combinations' parts in a
//! temporary file. None of it changes a result: every benchmark model with combinations gives the same
//! results byte for byte with room to spare and with the smallest plan, on 1 and 4 threads, and with 5
//! cases solved together, with each fill-reducing order. One test: the settings are the whole process's.

use osab_solver::order::{set_method, Method};
use osab_solver::{analyze, memory, parallel, Model, Results};

fn models_with_combinations() -> Vec<(String, Model)> {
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
        if !model.load_combinations.is_empty() {
            out.push((path.display().to_string(), model));
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

/// The results as text, and the run's message about the memory plan (taken out of the results).
fn run(model: &Model) -> (String, Option<String>) {
    let mut r: Results = analyze(model).unwrap();
    let at = r.notes.iter().position(|n| n.starts_with("Memory"));
    let note = at.map(|k| r.notes.remove(k));
    (serde_json::to_string(&r).unwrap(), note)
}

/// A beam on two rollers has an equation for its free translation. Only factorizing reveals the mechanism.
fn estimate_before_factorization() {
    let mut beam: serde_json::Value = serde_json::from_str(include_str!(
        "../../tests/benchmarks/b01_cantilever_tip_load/model.json"
    ))
    .unwrap();
    beam["supports"] = serde_json::json!([
        {"node": "1", "fix": ["uz"]}, {"node": "2", "fix": ["uz"]}
    ]);
    beam["on_instability"] = serde_json::json!("stop");
    let model: Model = serde_json::from_value(beam).unwrap();
    let estimate = osab_solver::estimate(&model).unwrap();
    assert!(estimate.equations > 0);
    assert!(matches!(
        analyze(&model),
        Err(osab_solver::Error::Unstable { dof: "ux", .. })
    ));
}

#[test]
fn results_are_the_same_whatever_the_plan() {
    memory::set_available(Some(1 << 40));
    estimate_before_factorization();
    let models = models_with_combinations();
    assert!(models.len() >= 8, "benchmark models with combinations");
    for (name, model, method) in models.iter().flat_map(|(n, m)| {
        [
            Method::Smaller,
            Method::NestedDissection,
            Method::MinimumDegree,
        ]
        .map(|k| (n, m, k))
    }) {
        // Each order on its own (the default chooses one by the model alone).
        set_method(method);
        let name = format!("{name} {method:?}");
        // Room to spare: the fastest plan, no message.
        memory::set_available(Some(1 << 40));
        memory::set_force(false);
        memory::set_batch(None);
        parallel::set_threads(1);
        let (reference, note) = run(model);
        assert_eq!(note, None, "{name}");

        parallel::set_threads(4);
        assert!(run(model).0 == reference, "{name}: 4 threads");

        memory::set_batch(Some(5));
        assert!(run(model).0 == reference, "{name}: 5 cases at a time");
        memory::set_batch(None);

        // 1 GB free leaves nothing usable: forced, the smallest plan (one case at a time, one thread
        // in the factorizations, every combination part in the file).
        memory::set_available(Some(1 << 30));
        memory::set_force(true);
        let estimate = osab_solver::estimate(model).unwrap();
        assert_eq!(
            (estimate.plan.threads, estimate.plan.batch),
            (1, 1),
            "{name}"
        );
        assert_eq!(estimate.plan.part_allowance, 0, "{name}");
        let (smallest, note) = run(model);
        assert!(smallest == reference, "{name}: the smallest plan");
        assert!(
            note.as_deref()
                .is_some_and(|n| n.contains("instead of 4") && n.contains("1 at a time")),
            "{name}: {note:?}"
        );
        parallel::set_threads(1);
        assert!(
            run(model).0 == reference,
            "{name}: the smallest plan, 1 thread"
        );
    }
    memory::set_available(None);
    memory::set_force(false);
    parallel::set_threads(1);
    set_method(Method::Smaller);
}
