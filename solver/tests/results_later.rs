//! Results worked out later (docs/phases/RESULTS_DESIGN.md) are the run's to the last digit, field by field, on a
//! model whose run keeps both parts of its state: P-Delta from loads (each frame's axial force and the P-Delta
//! load's displacements) and a floor given its plate stiffness after the first factorization. The run and the
//! results worked out later share the recovery code; this test holds them together when it changes.

use osab_solver::later::Kind;
use osab_solver::results::CaseResults;
use osab_solver::Model;
use serde_json::{json, Value};

/// The fields of a kind, by name (every number written exactly).
fn fields(c: &CaseResults, kind: Kind) -> Value {
    match kind {
        Kind::Primary => json!({
            "displacements": c.displacements, "reactions": c.reactions, "links": c.links,
            "equilibrium": c.equilibrium, "base_reaction": c.base_reaction,
        }),
        Kind::Frames => json!({"frames": c.frames}),
        Kind::Shells => json!({"shells": c.shells}),
        Kind::Stories => json!({
            "joint_drifts": c.joint_drifts, "story_drifts": c.story_drifts,
            "story_forces": c.story_forces,
        }),
        Kind::Piers => json!({"pier_forces": c.pier_forces, "spandrel_forces": c.spandrel_forces}),
    }
}

/// A beam inside a Membrane floor, pinned at both ends but keeping its torsion, with a torque on it: its two
/// joints can twist together about it, which the first factorization finds and the floor's vanishing plate
/// stiffness then holds (the model of `engine/tests/support/twisting.rs`). Here with P-Delta from the gravity
/// case and a one-valued combination.
fn model() -> Model {
    let xs = [0.0, 10.0 / 3.0, 20.0 / 3.0, 10.0];
    let id = |i: usize, j: usize| format!("n{i}{j}");
    let mut nodes = Vec::new();
    for (i, x) in xs.iter().enumerate() {
        for (j, y) in [0.0, 5.0, 10.0].iter().enumerate() {
            nodes.push(json!({"id": id(i, j), "x": x, "y": y, "z": 3}));
        }
    }
    let mut frames = vec![
        json!({"id": "T", "type": "frame", "nodes": ["n11", "n21"], "material": "S",
               "section": "B", "releases": {"i": ["M2", "M3"], "j": ["M2", "M3"]}}),
    ];
    let mut supports = Vec::new();
    for (k, (i, j)) in [(0, 0), (3, 0), (3, 2), (0, 2), (1, 1), (2, 1)]
        .into_iter()
        .enumerate()
    {
        nodes.push(json!({"id": format!("b{k}"), "x": xs[i], "y": 5.0 * j as f64}));
        let mut c = json!({"id": format!("C{k}"), "type": "frame", "nodes": [format!("b{k}"), id(i, j)],
                           "material": "S", "section": "G"});
        if k >= 4 {
            c["releases"] = json!({"j": ["T", "M2", "M3"]});
        }
        frames.push(c);
        supports.push(json!({"node": format!("b{k}"), "fix": "fixed"}));
    }
    let edge = [
        (0, 0),
        (1, 0),
        (2, 0),
        (3, 0),
        (3, 1),
        (3, 2),
        (2, 2),
        (1, 2),
        (0, 2),
        (0, 1),
    ];
    for k in 0..edge.len() {
        let (a, b) = (edge[k], edge[(k + 1) % edge.len()]);
        frames.push(
            json!({"id": format!("E{k}"), "type": "frame", "nodes": [id(a.0, a.1), id(b.0, b.1)],
                   "material": "S", "section": "G"}),
        );
    }
    let mut areas = Vec::new();
    for i in 0..3 {
        for j in 0..2 {
            areas.push(json!({"id": format!("F{i}{j}"), "section": "D",
                              "nodes": [id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)]}));
        }
    }
    serde_json::from_value(json!({
        "materials": [{"id": "S", "E": 200e6, "nu": 0.3, "weight": 77}],
        "sections": [{"id": "G", "A": 0.02, "I22": 2e-4, "I33": 1e-3, "J": 1e-5},
                     {"id": "B", "A": 0.006, "I22": 5e-6, "I33": 1e-4, "J": 1e-6}],
        "area_sections": [{"id": "D", "type": "membrane", "material": "S", "thickness": 0.15}],
        "nodes": nodes, "frames": frames, "areas": areas, "supports": supports,
        "load_patterns": [
            {"id": "Q", "type": "dead",
             "node_loads": [{"node": "n11", "fz": -400.0}, {"node": "n21", "fz": -400.0}]},
            {"id": "M", "type": "other",
             "node_loads": [{"node": "n11", "mx": 10.0}, {"node": "n12", "fx": 5.0}]}],
        "load_cases": [{"id": "Q", "loads": [{"pattern": "Q"}]}, {"id": "M", "loads": [{"pattern": "M"}]}],
        "load_combinations": [{"id": "QM", "type": "linear-add",
                               "items": [{"case": "Q", "scale": 1.2}, {"case": "M", "scale": 1.6}]}],
        "p_delta": {"method": "loads", "loads": [{"pattern": "Q", "scale": 1.0}]},
        "on_instability": "continue"
    }))
    .unwrap()
}

#[test]
fn kinds_worked_out_later_equal_the_run_with_p_delta_and_a_plated_floor() {
    let model = model();
    let run = osab_solver::analyze(&model).expect("the model runs");
    let state = run.run_state.as_ref().expect("a state is kept");
    assert!(
        !state.plated.is_empty(),
        "no floor plated after the factorization: {:?}",
        run.notes
    );
    assert!(
        state.axial.iter().any(|a| *a != 0.0) && !state.u.is_empty(),
        "no P-Delta from loads in the state: {:?}",
        run.notes
    );
    let mut checked = 0;
    osab_solver::with_results_context(&model, Some(state), &mut |derive| {
        for c in run.cases.iter().filter(|c| c.step.is_none() && !c.spectrum) {
            let u: Vec<f64> = c
                .displacements
                .iter()
                .flat_map(|d| {
                    let v = &d.values;
                    [v.ux, v.uy, v.uz, v.rx, v.ry, v.rz]
                })
                .collect();
            for kind in Kind::ALL {
                let later =
                    derive(&c.id, kind, &u).unwrap_or_else(|e| panic!("{} {kind:?}: {e}", c.id));
                let (run_fields, later_fields) = (fields(c, kind), fields(&later, kind));
                for (name, value) in run_fields.as_object().unwrap() {
                    // As text: -0.0 and 0.0 differ there, as they do in the results files.
                    let (at_run, worked_out_later) =
                        (value.to_string(), later_fields[name].to_string());
                    assert!(
                        at_run == worked_out_later,
                        "{} {kind:?} {name}: worked out later differs from the run",
                        c.id
                    );
                }
                checked += 1;
            }
        }
        Ok(())
    })
    .expect("results context");
    // Q, M and QM, every kind.
    assert_eq!(checked, 15);
}
