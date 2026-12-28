//! D1 slab design tests with construction stages.

use osab_solver::model::Model;
use osab_solver::results::DesignedSteel;

fn assert_slab_design_close(actual: &[DesignedSteel], expected: &[DesignedSteel], tol: f64) {
    assert!(!actual.is_empty(), "slab_design should not be empty");
    assert_eq!(actual.len(), expected.len(), "slab_design length mismatch");
    for (a, b) in actual.iter().zip(expected.iter()) {
        assert_eq!(a.element, b.element, "element order mismatch");
        for dir in 0..2 {
            assert!(
                (a.bottom[dir] - b.bottom[dir]).abs() <= tol,
                "{} bottom[{dir}]: {} vs {}",
                a.element,
                a.bottom[dir],
                b.bottom[dir]
            );
            assert!(
                (a.top[dir] - b.top[dir]).abs() <= tol,
                "{} top[{dir}]: {} vs {}",
                a.element,
                a.top[dir],
                b.top[dir]
            );
            for face in 0..2 {
                assert!(
                    (a.as_compression[face][dir] - b.as_compression[face][dir]).abs() <= tol,
                    "{} as_compression[{face}][{dir}]: {} vs {}",
                    a.element,
                    a.as_compression[face][dir],
                    b.as_compression[face][dir]
                );
            }
        }
    }
}

#[test]
fn d1_after_slab_design_keeps_stiffness_source_case() {
    let json = include_str!("fixtures/d1/after.json");
    let model = Model::from_json(json).expect("valid after.json");

    let mut plain = model.clone();
    for c in &mut plain.load_cases {
        c.stiffness_from = None;
    }

    let res_after = osab_engine::run(&model).expect("run after.json");
    let res_plain = osab_engine::run(&plain).expect("run after.json without stiffness_from");

    assert_slab_design_close(&res_after.slab_design, &res_plain.slab_design, 1e-6);
}

#[test]
fn d1_staged_each_slab_design_refused_before_solving() {
    let json = include_str!("fixtures/d1/staged_each.json");
    let model = Model::from_json(json).expect("valid staged_each.json");

    let mut handed_out = Vec::new();
    let err = osab_engine::run_each(&model, None, &mut |c| {
        handed_out.push(c.id);
        Ok(())
    })
    .expect_err("staged_each.json should be refused");

    assert!(
        handed_out.is_empty(),
        "nothing should be solved before refusal, got {:?}",
        handed_out
    );
    let msg = err.to_string();
    assert!(
        msg.contains(
            "slab design: load case BUILD saves several steps, a combination of the design takes one value: save its last step only"
        ),
        "unexpected error message: {msg}"
    );
}

#[test]
fn d1_stopped_case_refuses_slab_design() {
    let base = Model::from_json(include_str!("fixtures/d1/base_s.json")).expect("valid base_s");
    let res = osab_engine::run(&base).expect("base_s.json should run");
    assert!(
        !res.slab_design.is_empty(),
        "base_s should produce slab_design"
    );

    for (name, json, expected_case, expected_stage) in [
        (
            "stop_partial_s.json",
            include_str!("fixtures/d1/stop_partial_s.json"),
            "BUILD",
            "S2",
        ),
        (
            "stop_first_s.json",
            include_str!("fixtures/d1/stop_first_s.json"),
            "BUILD",
            "S1",
        ),
        (
            "stop_behind_s.json",
            include_str!("fixtures/d1/stop_behind_s.json"),
            "LL",
            "was not run (BUILD stopped in stage S2)",
        ),
    ] {
        let model = Model::from_json(json).unwrap_or_else(|e| panic!("valid {name}: {e}"));
        let err = osab_engine::run(&model).expect_err(&format!("{name} should be refused"));
        let msg = err.to_string();
        assert!(
            msg.contains(&format!("slab design: load case {expected_case}"))
                && msg.contains(expected_stage)
                && msg.contains(
                    "bars would come from a part of its loads; to see its results, set the cracked cases not to run"
                ),
            "{name}: unexpected error message: {msg}"
        );
    }
}

#[test]
fn d1_nonlinear_stops_and_nonlinear_source_stops() {
    let stops = Model::from_json(include_str!("fixtures/d1/nonlinear_stops.json"))
        .expect("valid nonlinear_stops.json");
    let err = osab_engine::run(&stops).expect_err("nonlinear_stops.json should be refused");
    let msg = err.to_string();
    assert!(
        msg.contains("load case NLS stopped (at load level 0.6667)")
            && msg.contains(
                "bars would come from a part of its loads; to see its results, set the cracked cases not to run"
            ),
        "unexpected error message: {msg}"
    );

    let source_stops = Model::from_json(include_str!("fixtures/d1/nonlinear_source_stops.json"))
        .expect("valid nonlinear_source_stops.json");
    let res = osab_engine::run(&source_stops).expect("nonlinear_source_stops.json should run");
    let bottom_sum: f64 = res
        .slab_design
        .iter()
        .map(|s| s.bottom[0] + s.bottom[1])
        .sum();
    assert!(
        (bottom_sum - 2.4232).abs() <= 1e-3,
        "expected bottom bars sum ~2.4232, got {bottom_sum}"
    );
}

#[test]
fn d1_stopped_slab_design_refused_before_solving() {
    for (name, json, expected) in [
        (
            "stop_partial_s.json",
            include_str!("fixtures/d1/stop_partial_s.json"),
            "slab design: load case BUILD stopped",
        ),
        (
            "nonlinear_stops.json",
            include_str!("fixtures/d1/nonlinear_stops.json"),
            "slab design: load case NLS stopped (at load level 0.6667)",
        ),
        // The design's case NEXT reaches its end, but carries only the part of NLS's loads that NLS reached.
        (
            "continues_stopped.json",
            include_str!("fixtures/d1/continues_stopped.json"),
            "slab design: load case NLS stopped (at load level 0.6667)",
        ),
    ] {
        let model = Model::from_json(json).unwrap_or_else(|e| panic!("valid {name}: {e}"));
        let mut handed_out = Vec::new();
        let err = osab_engine::run_each(&model, None, &mut |c| {
            handed_out.push(c.id);
            Ok(())
        })
        .expect_err(&format!("{name} should be refused"));
        assert!(
            handed_out.is_empty(),
            "{name}: nothing should be solved before refusal, got {:?}",
            handed_out
        );
        let msg = err.to_string();
        assert!(
            msg.contains(expected),
            "{name}: unexpected error message: {msg}"
        );
    }
}

#[test]
fn d1_stage_section_change_warns_in_slab_design() {
    let model =
        Model::from_json(include_str!("fixtures/d1/change.json")).expect("valid change.json");
    let res = osab_engine::run(&model).expect("change.json should run");
    let expected = "Warning: slab design: a stage of BUILD changes the section of 80 areas; their bars are designed with the section the model gives them";
    let matches = res.notes.iter().filter(|n| n.as_str() == expected).count();
    assert_eq!(
        matches, 1,
        "expected warning once in notes, got: {:?}",
        res.notes
    );
}

#[test]
fn d1_source_stage_section_change_warns_in_slab_design() {
    let model = Model::from_json(include_str!("fixtures/d1/source_changes_slab.json"))
        .expect("valid source_changes_slab.json");
    let res = osab_engine::run(&model).expect("source_changes_slab.json should run");
    let expected = "Warning: slab design: a stage of BUILD changes the section of 80 areas; their bars are designed with the section the model gives them";
    let matches = res.notes.iter().filter(|n| n.as_str() == expected).count();
    assert_eq!(
        matches, 1,
        "expected warning once in notes, got: {:?}",
        res.notes
    );
}

#[test]
fn d1_stage_beam_section_change_warns_in_slab_design() {
    let model: Model = serde_json::from_value(serde_json::json!({
        "version": 5,
        "units": {"force": "lb", "length": "in"},
        "materials": [{"id": "C", "type": "concrete", "fc": 4000.0, "E": 3604996.5, "nu": 0.2, "weight": 0.0}],
        "sections": [
            {"id": "R", "A": 240.0, "I33": 8000.0, "I22": 2880.0, "J": 7212.0, "As2": 200.0, "As3": 200.0,
             "shape": {"type": "rectangle", "depth": 20.0, "width": 12.0},
             "beam_bars": {"cover_top": 2.5, "cover_bottom": 2.5}},
            {"id": "R2", "A": 288.0, "I33": 13824.0, "I22": 3456.0, "J": 9415.0, "As2": 240.0, "As3": 240.0,
             "shape": {"type": "rectangle", "depth": 24.0, "width": 12.0},
             "beam_bars": {"cover_top": 2.5, "cover_bottom": 2.5}}
        ],
        "nodes": [
            {"id": "A", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "B", "x": 120.0, "y": 0.0, "z": 0.0}
        ],
        "frames": [
            {"id": "K", "type": "frame", "nodes": ["A", "B"], "material": "C", "section": "R", "cracking": true}
        ],
        "supports": [{"node": "A", "fix": ["ux", "uy", "uz", "rx", "ry", "rz"]}],
        "groups": [{"id": "G1", "frames": ["K"]}],
        "load_patterns": [
            {"id": "D", "type": "dead", "frame_loads": [{"type": "uniform", "frame": "K", "dir": "Z", "w": -20.0}]},
            {"id": "L", "type": "live", "frame_loads": [{"type": "uniform", "frame": "K", "dir": "Z", "w": -30.0}]}
        ],
        "load_cases": [
            {
                "id": "BUILD",
                "type": "nonlinear-static",
                "nonlinear": {
                    "stages": [
                        {"name": "S1", "add": [{"group": "G1"}], "loads": [{"pattern": "D", "on": "all"}]},
                        {"name": "S2", "change": [{"group": "G1", "section": "R2"}]}
                    ]
                }
            },
            {"id": "L", "loads": [{"pattern": "L"}], "stiffness_from": "BUILD"},
            {"id": "NL", "loads": [{"pattern": "D"}], "cracked": {"max_iterations": 1}}
        ],
        "load_combinations": [
            {"id": "U", "type": "linear-add", "items": [{"case": "L", "scale": 1.6}]}
        ],
        "cracking": {
            "min_tension_ratio": 0.0018,
            "cover_top": 0.75,
            "cover_bottom": 0.75,
            "bar_diameter": 0.75,
            "crack_beams": true,
            "designed": {"combos": ["U"], "fy": 60000.0}
        }
    }))
    .expect("valid beam stage change model");
    let res = osab_engine::run(&model).expect("beam stage change model should run");
    let expected = "Warning: slab design: a stage of BUILD changes the section of 1 beam; their bars are designed with the section the model gives them";
    let matches = res.notes.iter().filter(|n| n.as_str() == expected).count();
    assert_eq!(
        matches, 1,
        "expected beam warning once in notes, got: {:?}",
        res.notes
    );
}
