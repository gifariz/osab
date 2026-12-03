use osab_solver::{analyze, Model, Reanalysis, RunOptions};
use serde_json::json;

#[test]
fn bending_changes_match_fresh_solves_at_a_floor_and_wall() {
    let model: Model = serde_json::from_value(json!({
        "materials": [{"id": "C", "E": 25e6, "nu": 0.2}],
        "sections": [{"id": "B", "A": 0.12, "I22": 0.001, "I33": 0.002, "J": 0.001}],
        "area_sections": [
            {"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.2},
            {"id": "M", "type": "membrane", "material": "C", "thickness": 0.2}
        ],
        "nodes": [
            {"id": "W1"}, {"id": "W2", "x": 4},
            {"id": "A1", "z": 3}, {"id": "A2", "x": 4, "z": 3},
            {"id": "B1", "y": 4, "z": 3}, {"id": "B2", "x": 4, "y": 4, "z": 3},
            {"id": "C1", "x": 8, "z": 3}, {"id": "C2", "x": 8, "y": 4, "z": 3}
        ],
        "frames": [
            {"id": "Beam", "type": "frame", "nodes": ["B2", "B1"], "material": "C", "section": "B"}
        ],
        "areas": [
            {"id": "Slab", "nodes": ["A1", "A2", "B2", "B1"], "section": "S"},
            {"id": "Wall", "nodes": ["W1", "W2", "A2", "A1"], "section": "S"},
            {"id": "Membrane", "nodes": ["A2", "C1", "C2", "B2"], "section": "M"}
        ],
        "supports": [
            {"node": "W1", "fix": "fixed"}, {"node": "W2", "fix": "fixed"},
            {"node": "C1", "fix": "fixed"}
        ],
        "load_cases": [{
            "id": "L",
            "area_loads": [{"area": "Slab", "dir": "Z", "q": -4.0}],
            "node_loads": [{"node": "C2", "fz": -5.0}]
        }]
    }))
    .unwrap();
    let mut reused = Reanalysis::new(&model, &RunOptions::from_setters()).unwrap();
    let original = analyze(&model).unwrap();
    assert!(
        original
            .notes
            .iter()
            .any(|note| note
                .contains("joint direction(s) carry load but are held by almost nothing")),
        "{:?}",
        original.notes
    );

    for (m11, m22, i33) in [
        (1.0, 1.0, 1.0),
        (0.4, 0.6, 0.5),
        (0.7, 0.3, 0.8),
        (1.0, 1.0, 1.0),
    ] {
        let mut fresh = model.clone();
        fresh.areas[0].modifiers.m11 = m11;
        fresh.areas[0].modifiers.m22 = m22;
        fresh.areas[0].modifiers.m12 = (m11 + m22) / 2.0;
        fresh.frames[0].modifiers.I33 = i33;
        reused
            .set_modifiers(
                &[(0, fresh.areas[0].modifiers)],
                &[(0, fresh.frames[0].modifiers)],
            )
            .unwrap();

        let expected = analyze(&fresh).unwrap();
        if m11 != 1.0 {
            assert_ne!(original.to_json(), expected.to_json());
        }
        let mut cases = Vec::new();
        let mut actual = reused
            .solve(&mut |case| {
                cases.push(case);
                Ok(())
            })
            .unwrap();
        actual.cases = cases;
        assert_eq!(expected.to_json(), actual.to_json(), "m11={m11}, I33={i33}");
    }
}
