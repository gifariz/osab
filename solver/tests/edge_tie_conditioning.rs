//! A joint tied to an area edge a millimetre from the edge's end (two joints drawn 1 mm apart, as real
//! models have them): the tie must not cost the solution its digits. Its stiffness is worked out with
//! beams no shorter than a fiftieth of the edge (`elements::edge::SHORTEST`); with the 1 mm beam itself
//! it was 1e10 times the floor's own stiffness and the run lost 10 of its 16 digits.

use osab_solver::results::Results;
use osab_solver::{analyze, Model};
use serde_json::json;

/// Two 2 x 2 m floor elements side by side, the left one held along x = 0. With `gap` the right one's
/// corner at (2, 0) is a joint of its own, `gap` up the left one's edge and tied to it; without, the two
/// share the corner.
fn floors(gap: Option<f64>) -> Results {
    let mut m = json!({
        "materials": [{"id": "C", "E": 25e6, "nu": 0.2}],
        "sections": [],
        "frames": [],
        "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.2}],
        "nodes": [{"id": "1"}, {"id": "2", "x": 2}, {"id": "3", "x": 2, "y": 2}, {"id": "4", "y": 2},
                  {"id": "6", "x": 4}, {"id": "7", "x": 4, "y": 2}],
        "areas": [{"id": "F1", "nodes": ["1", "2", "3", "4"], "section": "S"},
                  {"id": "F2", "nodes": ["2", "6", "7", "3"], "section": "S"}],
        "supports": [{"node": "1", "fix": "fixed"}, {"node": "4", "fix": "fixed"}],
        "load_cases": [{"id": "P", "node_loads": [{"node": "6", "fz": -10, "fy": 3}, {"node": "7", "fx": 5}]}],
    });
    if let Some(gap) = gap {
        m["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "5", "x": 2, "y": gap}));
        m["areas"][1]["nodes"] = json!(["5", "6", "7", "3"]);
        m["edge_constraints"] = json!([{"area": "F1", "edge": ["2", "3"], "node": "5"}]);
    }
    analyze(&Model::from_json(&m.to_string()).unwrap()).unwrap()
}

#[test]
fn a_joint_tied_next_to_a_corner_keeps_the_digits() {
    let gap = 0.001;
    let r = floors(Some(gap));
    assert!(
        !r.notes.iter().any(|n| n.contains("Ill-conditioned")),
        "{:?}",
        r.notes
    );
    let c = &r.cases[0];
    let error = c.equilibrium.as_ref().unwrap().relative_error;
    assert!(error < 1e-9, "equilibrium error {error:e}");
    let d = |c: &osab_solver::results::CaseResults, n: &str| *c.displacement(&n.into()).unwrap();
    // The tied joint goes with the corner next to it: the corner's movement and its slope over the gap
    // (the edge's curvature over 1 mm is left out of this estimate).
    let (corner, tied) = (d(c, "2"), d(c, "5"));
    let size = corner.uz.abs().max(corner.ux.abs()).max(corner.uy.abs());
    for (a, b) in [
        (tied.uz, corner.uz + gap * corner.rx),
        (tied.ux, corner.ux - gap * corner.rz),
        (tied.uy, corner.uy),
    ] {
        assert!((a - b).abs() < 1e-5 * size, "{a} vs {b}");
    }
    // And the floors answer as the same two with the corner shared (they differ by the 1 mm).
    let shared = floors(None);
    for n in ["6", "7"] {
        let (a, b) = (d(c, n), d(&shared.cases[0], n));
        for (x, y) in [(a.ux, b.ux), (a.uy, b.uy), (a.uz, b.uz)] {
            assert!((x - y).abs() < 2e-3 * y.abs(), "joint {n}: {x} vs {y}");
        }
    }
}
