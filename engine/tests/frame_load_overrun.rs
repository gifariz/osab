//! A frame load that ends past its frame by rounding (a converted model's loads in rounded units): cut at the
//! frame's end with a note, instead of refused; an overrun larger than the joining distance is still refused.

use osab_solver::Model;
use serde_json::json;

fn beam(to: f64) -> Model {
    serde_json::from_value(json!({
        "materials": [{"id": "C", "E": 25e6, "nu": 0.2}],
        "sections": [{"id": "B", "A": 0.12, "I22": 0.0009, "I33": 0.0036, "J": 0.002}],
        "nodes": [{"id": "1"}, {"id": "2", "x": 8.3996}],
        "frames": [{"id": "F", "type": "frame", "nodes": ["1", "2"], "material": "C", "section": "B"}],
        "supports": [{"node": "1", "fix": "fixed"}, {"node": "2", "fix": "pinned"}],
        "load_cases": [{"id": "DL", "frame_loads": [
            {"type": "uniform", "frame": "F", "dir": "Z", "w": -10, "from": 0, "to": to}]}]
    }))
    .unwrap()
}

#[test]
fn a_frame_load_past_its_end_by_rounding_is_cut_with_a_note() {
    // 0.4 mm past the end (a load to 8.4 m on a frame of 8.3996 m).
    let r = osab_engine::run(&beam(8.4)).expect("runs");
    assert!(
        r.notes
            .iter()
            .any(|n| n.starts_with("Frame loads ending past their frame") && n.ends_with("F (DL)")),
        "{:?}",
        r.notes
    );
    // The whole load is on the frame: 10 kN/m over 8.3996 m.
    let fz: f64 = r.cases[0].reactions.iter().map(|x| x.values.fz).sum();
    assert!((fz - 83.996).abs() < 1e-6, "{fz}");
    // 10 mm past the end is not rounding: refused.
    let e = osab_engine::run(&beam(8.41))
        .expect_err("refused")
        .to_string();
    assert!(e.contains("needs 0 <= from < to <= length"), "{e}");
}
