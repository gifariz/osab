//! A joint load of one step (`node_loads[].step`): on a pattern of several steps it acts in that step only; a
//! joint load without a step acts in every step. (The extra file's generated loads at joints, task A3.)

use osab_solver::results::Step;
use osab_solver::{Id, Model};
use serde_json::json;

#[test]
fn a_joint_load_of_one_step_acts_in_that_step_only() {
    let m: Model = serde_json::from_value(json!({
        "materials": [{"id": "C", "E": 25e6, "nu": 0.2}],
        "sections": [{"id": "COL", "A": 0.16, "I22": 0.0021, "I33": 0.0021, "J": 0.0036}],
        "nodes": [{"id": "1"}, {"id": "2", "z": 3}],
        "frames": [{"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "C", "section": "COL"}],
        "supports": [{"node": "1", "fix": "fixed"}],
        "load_patterns": [{"id": "W", "type": "wind", "node_loads": [
            {"node": "2", "fx": 10, "step": 1},
            {"node": "2", "fy": 7, "step": 2},
            {"node": "2", "fz": -1}]}],
        "load_cases": [{"id": "W", "loads": [{"pattern": "W"}]}]
    }))
    .unwrap();
    let r = osab_engine::run(&m).expect("runs");
    let base = |k: usize| {
        r.case_step(&Id("W".into()), Some(Step::Number(k)))
            .unwrap_or_else(|| panic!("step {k}"))
            .base_reaction
            .unwrap()
    };
    let (s1, s2) = (base(1), base(2));
    assert!(
        (s1[0] + 10.0).abs() < 1e-9 && s1[1].abs() < 1e-9 && (s1[2] - 1.0).abs() < 1e-9,
        "{s1:?}"
    );
    assert!(
        s2[0].abs() < 1e-9 && (s2[1] + 7.0).abs() < 1e-9 && (s2[2] - 1.0).abs() < 1e-9,
        "{s2:?}"
    );
    assert!(r
        .case_step(&Id("W".into()), Some(Step::Number(3)))
        .is_none());
}
