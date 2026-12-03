//! `result_contract_fixtures` checks the bytes in `gui/src/contract/fixtures/`.
//! Run it with `OSAB_WRITE_FIXTURES=1` to rewrite the fixtures.

use std::fs;

use serde_json::json;

use super::*;

#[test]
fn result_contract_fixtures() {
    let mut model: Value = serde_json::from_str(include_str!(
        "../../../tests/benchmarks/b67_pier_spandrel/model.json"
    ))
    .unwrap();
    // B67 has a wall with a door and a header. Add a frame along the header's top edge.
    model["frames"] = json!([{
        "id": "B1", "type": "frame", "nodes": ["10", "9"], "material": "M", "section": "R"
    }]);
    // Use the case that applies all six load components at once.
    model["load_cases"]
        .as_array_mut()
        .unwrap()
        .retain(|c| c["id"] == "L");

    let store = ResultsStore::default();
    let summary = crate::run_analysis(model, &store).unwrap();
    let mut store = store.0.lock().unwrap();
    let results = store.as_mut().unwrap();
    let u = results.folder.displacements(0).unwrap();
    let id = results.folder.cases()[0].run_id();
    let mut fixtures = vec![(
        "summary.json".to_string(),
        format!("{}\n", summary.get()).into_bytes(),
    )];
    for (name, kind) in crate::kinds::KINDS.into_iter().zip(Kind::ALL) {
        let block = results.case_kind(0, name, true).unwrap();
        assert!(block.starts_with(b"OWK1"), "{name} must use a binary block");
        fixtures.push((format!("{name}.bin"), block));

        // Get the JSON rows directly from the results context using the same case's displacements.
        let case = results
            .worker
            .as_ref()
            .unwrap()
            .derive(&id.0, kind, u.clone())
            .unwrap();
        assert!(folder::has(&case, kind), "{name} must have results");
        let values = match kind {
            Kind::Primary => {
                assert!(!case.displacements.is_empty() && !case.reactions.is_empty());
                json!({"displacements": case.displacements, "reactions": case.reactions})
            }
            Kind::Frames => json!({"frames": case.frames, "links": case.links}),
            Kind::Stories => {
                assert!(!case.joint_drifts.is_empty());
                folder::fields(&case, kind)
            }
            Kind::Piers => {
                assert!(!case.pier_forces.is_empty() && !case.spandrel_forces.is_empty());
                folder::fields(&case, kind)
            }
            Kind::Shells => folder::fields(&case, kind),
        };
        fixtures.push((format!("{name}.json"), format!("{values}\n").into_bytes()));
    }

    check_fixtures("", fixtures);
}

#[test]
fn linked_frames_are_read_from_a_results_folder() {
    let model = json!({
        "title": "Cantilever with a rigid link",
        "materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "R", "A": 0.01, "I22": 1e-4, "I33": 2e-4, "J": 1e-4}],
        "nodes": [{"id": "base"}, {"id": "tip", "x": 2}, {"id": "load", "x": 3}],
        "supports": [{"node": "base", "fix": "fixed"}],
        "frames": [{"id": "B1", "type": "frame", "nodes": ["base", "tip"], "material": "S", "section": "R"}],
        "links": [{"id": "K1", "type": "rigid", "nodes": ["tip", "load"]}],
        "load_cases": [{"id": "L", "node_loads": [{"node": "load", "fx": 7, "fz": -11}]}],
    });
    let full = osab_engine::run(&serde_json::from_value(model.clone()).unwrap()).unwrap();
    let case = &full.cases[0];
    let expected = json!({"frames": case.frames, "links": case.links});
    assert_eq!(case.frames.len(), 1);
    assert_eq!(case.links.len(), 1);
    assert!(case.links[0].stations.iter().any(|s| s.P.abs() > 1.0));

    let store = ResultsStore::default();
    let summary = crate::run_analysis(model, &store).unwrap();
    let mut store = store.0.lock().unwrap();
    let results = store.as_mut().unwrap();
    for (kind, field) in [(Kind::Frames, "frames"), (Kind::Primary, "links")] {
        let fields = results.folder.block(0, kind).unwrap().unwrap();
        assert_eq!(fields[field], expected[field]);
    }

    let block = results.case_kind(0, "frames", true).unwrap();
    assert!(
        block.starts_with(b"OWK1"),
        "frames and links must use a binary block with matching geometry"
    );
    let (table, floats) = crate::kinds::tests::expected(case, "frames");
    assert_eq!(crate::kinds::tests::parts(&block), (2, table, floats));

    let mut unmatched: Value = serde_json::from_str(summary.get()).unwrap();
    unmatched["geometry"]["links"] = json!([]);
    results.summary = raw(unmatched.to_string());
    let fallback = results.case_kind(0, "frames", true).unwrap();
    let header = crate::case_codec::JSON;
    assert!(fallback.starts_with(header));
    assert_eq!(
        serde_json::from_slice::<Value>(&fallback[header.len()..]).unwrap(),
        expected
    );

    check_fixtures(
        "links",
        vec![
            (
                "summary.json".into(),
                format!("{}\n", summary.get()).into_bytes(),
            ),
            ("frames.bin".into(), block),
            ("frames.json".into(), format!("{expected}\n").into_bytes()),
        ],
    );
}

fn check_fixtures(subdir: &str, fixtures: Vec<(String, Vec<u8>)>) {
    let size: usize = fixtures.iter().map(|(_, bytes)| bytes.len()).sum();
    assert!(
        size < 200_000,
        "result contract fixtures total {size} bytes"
    );
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../src/contract/fixtures")
        .join(subdir);
    let write = std::env::var("OSAB_WRITE_FIXTURES").as_deref() == Ok("1");
    if write {
        fs::create_dir_all(&dir).unwrap();
    }
    for (name, bytes) in fixtures {
        let path = dir.join(&name);
        if write {
            fs::write(path, bytes).unwrap();
        } else {
            let saved = fs::read(path).unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(
                saved == bytes,
                "{name} differs. To rewrite, run with OSAB_WRITE_FIXTURES=1"
            );
        }
    }
}
