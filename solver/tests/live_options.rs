//! The public setters may be called from a run's case callback or timing probe.

use osab_solver::{analyze_each, estimate, memory, timing, Error, Model};
use serde_json::json;

#[test]
fn a_callback_changes_the_next_spill_and_a_probe_changes_the_estimate() {
    let mut beam: serde_json::Value = serde_json::from_str(include_str!(
        "../../tests/benchmarks/b01_cantilever_tip_load/model.json"
    ))
    .unwrap();
    let case = beam["load_cases"][0].clone();
    beam["load_cases"] = json!([case, case, case]);
    for (i, name) in ["A", "B", "C"].into_iter().enumerate() {
        beam["load_cases"][i]["id"] = json!(name);
    }
    beam["load_combinations"] = json!([{"id":"ENV","type":"envelope","items":[
        {"case":"B","scale":1.0}, {"case":"C","scale":1.0}
    ]}]);
    let model: Model = serde_json::from_value(beam).unwrap();
    let dir = std::env::temp_dir();
    let missing = dir.join(format!("osab-missing-spill-dir-{}", std::process::id()));
    assert!(!missing.exists());
    memory::set_available(Some(16 << 30));
    memory::set_part_store(Some(0));
    memory::set_spill_dir(Some(dir));
    let mut seen = Vec::new();
    let result = analyze_each(&model, &mut |c| {
        seen.push(c.id.0);
        memory::set_spill_dir(Some(missing.clone()));
        Ok(())
    });
    memory::set_spill_dir(None);
    memory::set_part_store(None);
    assert!(
        matches!(result, Err(Error::TempFile(message)) if message.contains(missing.to_str().unwrap()))
    );
    assert_eq!(seen, ["A"]);

    #[cfg(not(target_arch = "wasm32"))]
    {
        timing::MEMORY
            .set(|| {
                memory::set_available(Some(8 << 30));
                (0, 0)
            })
            .unwrap();
        timing::record();
        memory::set_available(Some(16 << 30));
        let e = estimate(&model).unwrap();
        timing::take();
        assert_eq!(e.free, Some(8 << 30));
    }
    memory::set_available(None);
}
