//! Membrane floors whose beams meet a hair off one straight line (converted models' coordinates): the corner
//! test is a length (a corner more than the merge tolerance inside the line between its neighbours is
//! re-entrant), so the floor is cut into panels and analysed instead of refused.

use osab_solver::Model;
use serde_json::{json, Value};

/// A 20 x 10 floor on four columns with edge beams, cut by an inner line of beams through `inner` (points
/// from the left edge to the right edge).
fn floor(inner: &[[f64; 2]]) -> Model {
    let mut nodes = vec![
        json!({"id": "c0", "z": 0}),
        json!({"id": "c1", "x": 20, "z": 0}),
        json!({"id": "c2", "x": 20, "y": 10, "z": 0}),
        json!({"id": "c3", "y": 10, "z": 0}),
        json!({"id": "j0", "z": 3}),
        json!({"id": "j1", "x": 20, "z": 3}),
        json!({"id": "j2", "x": 20, "y": 10, "z": 3}),
        json!({"id": "j3", "y": 10, "z": 3}),
    ];
    let beam = |id: String, a: &str, b: &str| -> Value {
        json!({"id": id, "type": "frame", "nodes": [a, b], "material": "MAT", "section": "BEAM"})
    };
    let mut frames: Vec<Value> = (0..4)
        .map(|k| {
            json!({"id": format!("C{k}"), "type": "frame", "nodes": [format!("c{k}"), format!("j{k}")],
                   "material": "MAT", "section": "COL"})
        })
        .collect();
    for k in 0..4 {
        frames.push(beam(
            format!("E{k}"),
            &format!("j{k}"),
            &format!("j{}", (k + 1) % 4),
        ));
    }
    for (k, p) in inner.iter().enumerate() {
        nodes.push(json!({"id": format!("i{k}"), "x": p[0], "y": p[1], "z": 3}));
        if k > 0 {
            frames.push(beam(
                format!("B{k}"),
                &format!("i{}", k - 1),
                &format!("i{k}"),
            ));
        }
    }
    serde_json::from_value(json!({
        "materials": [{"id": "MAT", "E": 25e6, "nu": 0.2}],
        "sections": [{"id": "BEAM", "A": 0.12, "I22": 0.0009, "I33": 0.0016, "J": 0.0012},
                     {"id": "COL", "A": 0.16, "I22": 0.0021, "I33": 0.0021, "J": 0.0036}],
        "area_sections": [{"id": "MEMB", "type": "membrane", "material": "MAT", "thickness": 0.15}],
        "nodes": nodes, "frames": frames,
        "areas": [{"id": "F", "nodes": ["j0", "j1", "j2", "j3"], "section": "MEMB"}],
        "supports": [{"node": "c0", "fix": "fixed"}, {"node": "c1", "fix": "fixed"},
                     {"node": "c2", "fix": "fixed"}, {"node": "c3", "fix": "fixed"}],
        "load_cases": [{"id": "Q", "area_loads": [{"area": "F", "dir": "Z", "q": -5.0}]}]
    }))
    .unwrap()
}

fn total_load(m: &Model) -> f64 {
    let r = osab_engine::run(m).expect("runs");
    r.cases[0].reactions.iter().map(|x| x.values.fz).sum()
}

#[test]
fn beams_a_micrometre_off_one_line_cut_the_floor_into_panels() {
    // Three beams across the floor, their middle joints a micrometre off the straight line (as converted
    // from rounded coordinates): one panel on each side, no corner there.
    let m = floor(&[
        [0.0, 5.0],
        [6.0, 4.99999899],
        [13.0, 4.9999990],
        [20.0, 5.0],
    ]);
    let r = osab_mesh::mesh(&m).expect("meshes");
    assert!(
        !r.notes.iter().any(|n| n.contains("stay not convex")),
        "{:?}",
        r.notes
    );
    assert_eq!(r.model.areas.len(), 2, "two panels: {:?}", r.model.areas);
    assert!((total_load(&m) - 1000.0).abs() < 1e-6);
}

#[test]
fn a_beam_ending_a_hair_inside_the_edge_along_it_leaves_no_refusal() {
    // A beam from a corner running 0.4 mm off the edge for 8 m, ending inside the floor; then a beam across.
    let m = floor(&[[0.0, 0.0], [8.0, 0.0004], [8.0, 10.0]]);
    let r = osab_engine::run(&m).expect("runs");
    let fz: f64 = r.cases[0].reactions.iter().map(|x| x.values.fz).sum();
    assert!((fz - 1000.0).abs() < 1e-3, "{fz}");
}
