//! Floors whose edges nearly meet (a strip a fraction of a millimetre wide between them): the mesh step merges
//! mesh points closer than the joining distance along an element edge, so no sliver element is left to cost
//! the solution its digits. The two floors' corners there are tied by a rigid link; the load on the removed
//! strip (under 1 mm wide) is left out.

use std::collections::HashMap;

use osab_solver::Model;
use serde_json::json;

/// Two slabs side by side, the first 0.36 mm past the second's edge (an overlap that leaves a sliver strip).
fn floors(over: f64) -> Model {
    let w = 5.0 + over;
    serde_json::from_value(json!({
        "materials": [{"id": "C", "E": 25e6, "nu": 0.2}], "sections": [],
        "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.2}],
        "nodes": [
            {"id": "a1", "z": 3}, {"id": "a2", "x": w, "z": 3}, {"id": "a3", "x": w, "y": 6, "z": 3},
            {"id": "a4", "y": 6, "z": 3},
            {"id": "b1", "x": 5, "z": 3}, {"id": "b2", "x": 10, "z": 3}, {"id": "b3", "x": 10, "y": 6, "z": 3},
            {"id": "b4", "x": 5, "y": 6, "z": 3}
        ],
        "areas": [{"id": "A", "nodes": ["a1", "a2", "a3", "a4"], "section": "S"},
                  {"id": "B", "nodes": ["b1", "b2", "b3", "b4"], "section": "S"}],
        "supports": [{"node": "a1", "fix": "pinned"}, {"node": "a4", "fix": "pinned"},
                     {"node": "b2", "fix": "pinned"}, {"node": "b3", "fix": "pinned"},
                     {"node": "b1", "fix": "pinned"}, {"node": "b4", "fix": "pinned"}],
        "mesh": {"floor": "rectangular", "floor_size": 1.0},
        "load_cases": [{"id": "Q", "area_loads": [{"area": "A", "dir": "Z", "q": -5},
                                                  {"area": "B", "dir": "Z", "q": -5}]}]
    }))
    .unwrap()
}

#[test]
fn floors_a_fraction_of_a_millimetre_apart_leave_no_sliver() {
    let over = 0.00036;
    let m = floors(over);
    let r = osab_mesh::mesh(&m).expect("meshes");
    assert!(
        r.notes
            .iter()
            .any(|n| n.starts_with("Mesh points closer than the joining distance merged")),
        "{:?}",
        r.notes
    );
    // No element edge shorter than 1 mm.
    let at: HashMap<&str, [f64; 3]> = r
        .model
        .nodes
        .iter()
        .map(|n| (n.id.0.as_str(), [n.x, n.y, n.z]))
        .collect();
    let mut shortest = f64::INFINITY;
    for a in &r.model.areas {
        let p: Vec<[f64; 3]> = a.nodes.iter().map(|n| at[n.0.as_str()]).collect();
        assert!(p.len() >= 3, "{} has {} corners", a.id.0, p.len());
        for k in 0..p.len() {
            let q = p[(k + 1) % p.len()];
            let d =
                ((p[k][0] - q[0]).powi(2) + (p[k][1] - q[1]).powi(2) + (p[k][2] - q[2]).powi(2))
                    .sqrt();
            shortest = shortest.min(d);
        }
    }
    assert!(shortest >= 1e-3, "shortest element edge {shortest}");

    // The run keeps its digits, and each floor's load acts on its whole area.
    let run = osab_engine::run(&m).expect("runs");
    assert!(
        !run.notes.iter().any(|n| n.contains("digits lost")),
        "{:?}",
        run.notes
    );
    let fz: f64 = run.cases[0].reactions.iter().map(|x| x.values.fz).sum();
    // The load on the removed strip (0.36 mm wide, where both floors load it) is left out: 0.0108 of 300.
    let want = 5.0 * 6.0 * (5.0 + over) + 5.0 * 6.0 * 5.0;
    let strip = 5.0 * 6.0 * over;
    assert!((fz - (want - strip)).abs() < 1e-9 * want, "{fz} vs {want}");
}

/// A wall hanging from a supported top edge (edge restraints on, as for walls) and a wall above it in the
/// same plane whose base is 0.5 mm below that edge: the strip's points are merged, and the joints left along
/// the edge keep its restraints whichever of each pair was kept.
#[test]
fn a_supported_edge_keeps_its_restraints_after_the_merge() {
    let m: Model = serde_json::from_value(json!({
        "materials": [{"id": "C", "E": 25e6, "nu": 0.2}], "sections": [],
        "area_sections": [{"id": "W", "type": "shell-thin", "material": "C", "thickness": 0.2}],
        "nodes": [
            {"id": "b1", "z": -0.0005}, {"id": "b2", "x": 6, "z": -0.0005},
            {"id": "b3", "x": 6, "z": 3}, {"id": "b4", "z": 3},
            {"id": "a1"}, {"id": "a2", "x": 6}, {"id": "a3", "x": 6, "z": -3}, {"id": "a4", "z": -3}
        ],
        "areas": [{"id": "B", "nodes": ["b1", "b2", "b3", "b4"], "section": "W"},
                  {"id": "A", "nodes": ["a1", "a2", "a3", "a4"], "section": "W"}],
        "supports": [{"node": "a1", "fix": "fixed"}, {"node": "a2", "fix": "fixed"},
                     {"node": "b3", "fix": "fixed"}, {"node": "b4", "fix": "fixed"}],
        "mesh": {"wall_size": 1.0},
        "load_cases": [{"id": "Q", "node_loads": [{"node": "a4", "fx": 10.0}]}]
    }))
    .unwrap();
    let r = osab_mesh::mesh(&m).expect("meshes");
    assert!(
        r.notes
            .iter()
            .any(|n| n.starts_with("Mesh points closer than the joining distance merged")),
        "{:?}",
        r.notes
    );
    let supported: std::collections::HashSet<&str> =
        r.model.supports.iter().map(|s| s.node.0.as_str()).collect();
    let edge: Vec<&osab_solver::model::Node> = r
        .model
        .nodes
        .iter()
        .filter(|n| n.z.abs() < 0.001 && n.x > 0.001 && n.x < 6.0 - 0.001)
        .collect();
    assert_eq!(edge.len(), 5, "{edge:?}");
    for n in edge {
        assert!(
            supported.contains(n.id.0.as_str()),
            "{} at z = {}",
            n.id.0,
            n.z
        );
    }
}

/// The two floors' corners a2 and b1 lie 0.36 mm apart; b1 is supported, a2 is not but a rigid link joins it
/// to a supported joint S. Tying a2 to b1 would give one rigid body two supports, so they are kept apart
/// (the check is per rigid body, not per joint), with the note on supported joints too close.
#[test]
fn a_tie_never_joins_two_supported_rigid_bodies() {
    let mut json = serde_json::to_value(floors(0.00036)).unwrap();
    json["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "S", "x": 5.00036, "y": -1, "z": 3}));
    json["supports"]
        .as_array_mut()
        .unwrap()
        .push(json!({"node": "S", "fix": "pinned"}));
    json["links"] = json!([{"id": "R", "type": "rigid", "nodes": ["S", "a2"]}]);
    let m: Model = serde_json::from_value(json).unwrap();
    let r = osab_mesh::mesh(&m).expect("meshes");
    let tied: Vec<_> = r
        .model
        .links
        .iter()
        .filter(|l| l.id.0.starts_with("~tie"))
        .map(|l| (l.nodes[0].0.clone(), l.nodes[1].0.clone()))
        .collect();
    assert!(
        !tied
            .iter()
            .any(|(x, y)| (x == "a2" && y == "b1") || (x == "b1" && y == "a2")),
        "{tied:?}"
    );
    assert!(
        r.notes
            .iter()
            .any(|n| n.starts_with("Supported joints closer") && n.contains("a2")),
        "{:?}",
        r.notes
    );
}
