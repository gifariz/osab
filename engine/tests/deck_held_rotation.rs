//! A joint inside a deck where every member is released for moment and one keeps its torsion about a skewed
//! axis: its rotation about the other horizontal axis (a mix of RX and RY) gets nothing from the frames, and
//! the per-axis test for directions without stiffness cannot see it. The deck's vanishing plate stiffness
//! holds it, as in the reference program, instead of the run reporting an unstable structure.

use osab_solver::Model;
use serde_json::json;

#[path = "support/twisting.rs"]
mod twisting;

fn model() -> Model {
    let t = 30f64.to_radians().tan();
    let (ya, yb, xc) = (5.0 - 5.0 * t, 5.0 + 5.0 * t, 5.0 - 5.0 * t);
    let mut nodes = vec![
        json!({"id": "J", "x": 5, "y": 5, "z": 3}),
        json!({"id": "A", "x": 0, "y": ya, "z": 3}),
        json!({"id": "B", "x": 10, "y": yb, "z": 3}),
        json!({"id": "C", "x": xc, "y": 10, "z": 3}),
        json!({"id": "D", "x": 10.0 - xc, "y": 0, "z": 3}),
    ];
    let mut frames = vec![
        // The chain A-J-B (30 degrees in plan), pinned at both ends with torsion released at one end.
        json!({"id": "AJ", "type": "frame", "nodes": ["A", "J"], "material": "S", "section": "B",
               "releases": {"i": ["T", "M2", "M3"], "j": ["M2", "M3"]}}),
        json!({"id": "JB", "type": "frame", "nodes": ["J", "B"], "material": "S", "section": "B",
               "releases": {"i": ["T", "M2", "M3"], "j": ["M2", "M3"]}}),
        // The cross line C-J-D: C-J pinned at J but keeping its torsion, J-D pinned with torsion released.
        // J is a corner of all four deck panels.
        json!({"id": "CJ", "type": "frame", "nodes": ["C", "J"], "material": "S", "section": "B",
               "releases": {"j": ["M2", "M3"]}}),
        json!({"id": "JD", "type": "frame", "nodes": ["J", "D"], "material": "S", "section": "B",
               "releases": {"i": ["T", "M2", "M3"], "j": ["M2", "M3"]}}),
    ];
    for (i, (x, y)) in [(0.0, 0.0), (10.0, 0.0), (10.0, 10.0), (0.0, 10.0)]
        .into_iter()
        .enumerate()
    {
        nodes.push(json!({"id": format!("b{i}"), "x": x, "y": y}));
        nodes.push(json!({"id": format!("t{i}"), "x": x, "y": y, "z": 3}));
        frames.push(json!({"id": format!("C{i}"), "type": "frame", "nodes": [format!("b{i}"), format!("t{i}")],
                           "material": "S", "section": "G"}));
        frames.push(json!({"id": format!("E{i}"), "type": "frame",
                           "nodes": [format!("t{i}"), format!("t{}", (i + 1) % 4)], "material": "S", "section": "G"}));
    }
    serde_json::from_value(json!({
        "materials": [{"id": "S", "E": 200e6, "nu": 0.3, "weight": 77}],
        "sections": [{"id": "G", "A": 0.02, "I22": 2e-4, "I33": 1e-3, "J": 1e-5},
                     {"id": "B", "A": 0.006, "I22": 5e-6, "I33": 1e-4, "J": 1e-6}],
        "area_sections": [{"id": "D", "type": "membrane", "material": "S", "thickness": 0.15}],
        "nodes": nodes, "frames": frames,
        "areas": [{"id": "F", "nodes": ["t0", "t1", "t2", "t3"], "section": "D"}],
        "supports": (0..4).map(|i| json!({"node": format!("b{i}"), "fix": "fixed"})).collect::<Vec<_>>(),
        "load_cases": [{"id": "Q", "area_loads": [{"area": "F", "dir": "Z", "q": -3}]}]
    }))
    .unwrap()
}

#[test]
fn a_joint_whose_rotation_only_the_deck_holds_is_not_unstable() {
    let r = osab_engine::run(&model()).expect("runs");
    assert!(r.instabilities.is_empty(), "{:?}", r.instabilities);
    assert!(
        r.notes
            .iter()
            .any(|n| n.contains("only Membrane floors hold a rotation") && n.contains('J')),
        "{:?}",
        r.notes
    );
    let eq = r.cases[0].equilibrium.as_ref().unwrap();
    assert!(eq.relative_error < 1e-9 && eq.residual < 1e-9, "{eq:?}");
    let fz: f64 = r.cases[0].reactions.iter().map(|x| x.values.fz).sum();
    assert!((fz - 300.0).abs() < 1e-6 * 300.0, "{fz}");
}

/// Joints of a plated element that are restrained automatically (here RY at both ends of the twisting
/// beam) stay at the zero the solve held them at, so the plated elements' forces balance the loads.
#[test]
fn plated_elements_balance_with_their_restrained_neighbours() {
    let r = osab_engine::run(&twisting::chain(false)).expect("runs");
    assert!(
        r.notes.iter().any(|n| n.contains("n11:ry")),
        "{:?}",
        r.notes
    );
    for c in &r.cases {
        let eq = c.equilibrium.as_ref().unwrap();
        assert!(eq.relative_error < 1e-12, "{}: {eq:?}", c.id);
    }
}

/// A Ritz case starting from a load pattern that no load case uses, with a load on a direction restrained
/// automatically (RY at the twisting beam's end): the direction keeps its equation as for a load case's
/// load, and the run and its modal case go on instead of failing on the starting load.
#[test]
fn a_ritz_start_load_on_a_free_direction_is_solved_as_it_stands() {
    let mut json = serde_json::to_value(twisting::chain(false)).unwrap();
    json["load_patterns"] =
        json!([{"id": "P", "type": "other", "node_loads": [{"node": "n11", "my": 1.0}]}]);
    json["modal"] =
        json!({"type": "ritz", "modes": 6, "starts": [{"accel": "UX"}, {"pattern": "P"}]});
    let model: Model = serde_json::from_value(json).unwrap();
    let r = osab_engine::run(&model).expect("runs");
    assert!(
        r.notes.iter().any(
            |n| n.contains("carry load but are held by almost nothing") && n.contains("n11 RY")
        ),
        "{:?}",
        r.notes
    );
    assert!(r.modal.is_some(), "{:?}", r.notes);
}

/// A Membrane floor on pinned columns, held by nothing in its own plane (it slides and spins on its own): the directions found
/// without stiffness there are ones its plate cannot hold, so they are not given to the plate, and the note
/// on the floors' plate stiffness names only the joints it holds (the twisting beam's), not the floating
/// floor's, which the warning reports as unstable.
#[test]
fn directions_the_plate_cannot_hold_are_not_given_to_it() {
    let deck_note = |r: &osab_solver::results::Results| {
        r.notes
            .iter()
            .find(|n| n.starts_with("Directions without stiffness at joints of Membrane floors"))
            .cloned()
    };
    let alone = osab_engine::run(&twisting::chain(false)).expect("runs");
    let mut json = serde_json::to_value(twisting::chain(false)).unwrap();
    for (k, (x, y)) in [(20.0, 0.0), (23.0, 0.0), (23.0, 4.0), (20.0, 4.0)]
        .into_iter()
        .enumerate()
    {
        json["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": format!("f{k}"), "x": x, "y": y, "z": 3}));
        json["nodes"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": format!("g{k}"), "x": x, "y": y}));
        // Columns pinned at both ends: they hold the floor up, not in its plane.
        json["frames"].as_array_mut().unwrap().push(
            json!({"id": format!("H{k}"), "type": "frame", "nodes": [format!("g{k}"), format!("f{k}")],
                   "material": "S", "section": "G",
                   "releases": {"i": ["M2", "M3"], "j": ["T", "M2", "M3"]}}),
        );
        json["supports"]
            .as_array_mut()
            .unwrap()
            .push(json!({"node": format!("g{k}"), "fix": "fixed"}));
    }
    json["areas"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "FF", "section": "D", "nodes": ["f0", "f1", "f2", "f3"]}));
    let model: Model = serde_json::from_value(json).unwrap();
    let r = osab_engine::run(&model).expect("runs");
    assert!(!r.instabilities.is_empty(), "{:?}", r.notes);
    assert!(deck_note(&alone).is_some(), "{:?}", alone.notes);
    assert_eq!(deck_note(&r), deck_note(&alone), "{:?}", r.notes);
}
