//! Supplied run settings agree with the setters and can differ across simultaneous runs.

use osab_solver::later::{self, Kind};
use osab_solver::{
    analyze, analyze_with, estimate_with, memory, parallel, Model, RunOptions, Setting,
};
use std::sync::Barrier;

fn run(model: &Model, options: &RunOptions, meet: Option<&Barrier>) -> String {
    let mut cases = Vec::new();
    let mut r = analyze_with(model, options, &mut |case| {
        if let Some(meet) = meet {
            meet.wait();
        }
        cases.push(case);
        Ok(())
    })
    .unwrap();
    r.cases = cases;
    r.to_json()
}

#[test]
fn old_and_explicit_settings_and_two_simultaneous_runs() {
    let model = Model::from_json(include_str!(
        "../../tests/benchmarks/b01_cantilever_tip_load/model.json"
    ))
    .unwrap();
    let mut full = RunOptions::default();
    full.at_run = Setting::Value(Kind::ALL.to_vec());
    full.resources.threads = Setting::Value(1);
    full.resources.available = Setting::Value(Some(8 << 30));
    let mut primary = full.clone();
    primary.at_run = Setting::Value(Vec::new());
    primary.resources.threads = Setting::Value(4);
    primary.resources.available = Setting::Value(Some(16 << 30));

    parallel::set_threads(1);
    memory::set_available(Some(8 << 30));
    let all = analyze(&model).unwrap().to_json();
    later::set_at_run(&[]);
    parallel::set_threads(4);
    memory::set_available(Some(16 << 30));
    let some = analyze(&model).unwrap().to_json();
    assert_ne!(all, some);
    later::reset_at_run();
    parallel::set_threads(1);
    memory::set_available(None);

    let meet = Barrier::new(2);
    std::thread::scope(|scope| {
        let a = scope.spawn(|| run(&model, &full, Some(&meet)));
        let b = scope.spawn(|| run(&model, &primary, Some(&meet)));
        assert_eq!(a.join().unwrap(), all);
        assert_eq!(b.join().unwrap(), some);
    });
    assert_eq!(estimate_with(&model, &full).unwrap().free, Some(8 << 30));
    assert_eq!(
        estimate_with(&model, &primary).unwrap().free,
        Some(16 << 30)
    );
}
