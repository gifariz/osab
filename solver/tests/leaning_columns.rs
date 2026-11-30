//! A frame that leans by less than the vertical limit (its horizontal part under 1e-3 of its length) counts as
//! vertical: local 2 is +X made square to local 1 (docs/SOURCES.md, *Conventions*). Its end forces then
//! balance like any member's: a cantilever column leaning just under the limit, loaded at its top in every
//! direction, is in equilibrium to round-off; leaning in X, it answers as the column leaning just over the
//! limit (whose local 2 lies in the vertical plane, the same section orientation turned half a turn).

use osab_solver::{analyze, Model, Results};
use serde_json::json;

fn column(dx: f64, dy: f64) -> Results {
    let m = json!({"materials": [{"id": "C", "E": 3e7, "nu": 0.2}],
        "sections": [{"id": "S", "A": 0.16, "I22": 2.1e-3, "I33": 3.4e-3, "J": 3e-3}],
        "nodes": [{"id": "1"}, {"id": "2", "x": dx, "y": dy, "z": 3}],
        "frames": [{"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "C", "section": "S"}],
        "supports": [{"node": "1", "fix": "fixed"}],
        "load_cases": [{"id": "L", "node_loads": [
            {"node": "2", "fx": 11, "fy": 13, "fz": -170, "mx": 19, "my": 23, "mz": 29}]}]});
    analyze(&Model::from_json(&m.to_string()).unwrap()).unwrap()
}

fn top(r: &Results) -> [f64; 6] {
    r.cases[0].displacement(&"2".into()).unwrap().as_array()
}

#[test]
fn a_column_leaning_less_than_the_limit_is_in_equilibrium() {
    for (dx, dy) in [
        (2.997e-3, 0.0),
        (0.0, 2.997e-3),
        (2.12e-3, -2.12e-3),
        (1e-10, 0.0),
    ] {
        let r = column(dx, dy);
        let e = r.cases[0].equilibrium.as_ref().unwrap();
        assert!(e.relative_error < 1e-13, "{dx} {dy}: {e:?}");
    }
}

#[test]
fn leaning_in_x_it_answers_as_just_over_the_limit() {
    // Horizontal parts 0.999e-3 and 1.001e-3 of the length.
    let (below, above) = (top(&column(2.997e-3, 0.0)), top(&column(3.003e-3, 0.0)));
    let size = below.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    for d in 0..6 {
        assert!(
            (below[d] - above[d]).abs() < 1e-4 * size,
            "{d}: {below:?} / {above:?}"
        );
    }
}
