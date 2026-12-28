//! The equilibrium check's measure (docs/SOURCES.md, *How elements are joined*): forces and moments each
//! judged against the size of the terms they are summed from, the moments taken about the middle of the
//! model. A case loaded only by a torque or by a couple is balanced wherever the model lies; a state out of
//! balance is still flagged.

use osab_solver::later::Kind;
use osab_solver::results::{CaseResults, Equilibrium};
use osab_solver::{analyze, with_results_context, Model, Results};
use serde_json::{json, Value};

/// A generated building: `stories` of 3 m on a 12 x 8 m plan, floors meshed at 1 m in a rigid diaphragm,
/// columns every 4 m and a shell core (x 4..8, y 3..5) meshed at 1 m, every joint moved by `shift`. Cases:
/// a torque at each floor (TOR), a couple of forces at the roof (COUPLE), and lateral forces (EQX).
fn building(stories: usize, shift: (f64, f64)) -> Value {
    let (nx, ny) = (12usize, 8usize);
    let id = |i: usize, j: usize, z: usize| format!("n{i}_{j}_{z}");
    let core = |i: usize, j: usize| {
        ((i == 4 || i == 8) && (3..=5).contains(&j)) || ((j == 3 || j == 5) && (4..=8).contains(&i))
    };
    let column = |i: usize, j: usize| i.is_multiple_of(4) && j.is_multiple_of(4);
    let (mut nodes, mut areas, mut frames, mut supports) = (vec![], vec![], vec![], vec![]);
    let point = |i: usize, j: usize, z: usize| json!({"id": id(i, j, z), "x": i as f64 + shift.0, "y": j as f64 + shift.1, "z": z as f64});
    for i in 0..=nx {
        for j in 0..=ny {
            if column(i, j) || core(i, j) {
                nodes.push(point(i, j, 0));
                supports.push(json!({"node": id(i, j, 0), "fix": "fixed"}));
            }
            for k in 1..=stories {
                let mut n = point(i, j, 3 * k);
                n["diaphragm"] = json!("D1");
                nodes.push(n);
                if column(i, j) {
                    frames.push(
                        json!({"id": format!("C{i}_{j}_{k}"), "type": "frame", "material": "C",
                        "section": "COL", "nodes": [id(i, j, 3 * k - 3), id(i, j, 3 * k)]}),
                    );
                }
                if core(i, j) {
                    nodes.push(point(i, j, 3 * k - 2));
                    nodes.push(point(i, j, 3 * k - 1));
                }
            }
        }
    }
    for k in 1..=stories {
        for i in 0..nx {
            for j in 0..ny {
                areas.push(json!({"id": format!("F{i}_{j}_{k}"), "section": "SLAB",
                    "nodes": [id(i, j, 3 * k), id(i + 1, j, 3 * k), id(i + 1, j + 1, 3 * k), id(i, j + 1, 3 * k)]}));
            }
        }
    }
    let mut walls = Vec::new();
    for j in 3..5 {
        walls.push(((4, j), (4, j + 1)));
        walls.push(((8, j), (8, j + 1)));
    }
    for i in 4..8 {
        walls.push(((i, 3), (i + 1, 3)));
        walls.push(((i, 5), (i + 1, 5)));
    }
    for z in 0..3 * stories {
        for (s, ((a, b), (c, d))) in walls.iter().enumerate() {
            areas.push(json!({"id": format!("W{s}_{z}"), "section": "WALL",
                "nodes": [id(*a, *b, z), id(*c, *d, z), id(*c, *d, z + 1), id(*a, *b, z + 1)]}));
        }
    }
    let top = 3 * stories;
    let tor: Vec<Value> = (1..=stories)
        .map(|k| json!({"node": id(6, 4, 3 * k), "mz": 40.0 * k as f64}))
        .collect();
    let eqx: Vec<Value> = (1..=stories)
        .map(|k| json!({"node": id(6, 4, 3 * k), "fx": 20.0 * k as f64}))
        .collect();
    json!({"units": {"force": "kN", "length": "m"},
        "materials": [{"id": "C", "E": 3e7, "nu": 0.2}],
        "sections": [{"id": "COL", "A": 0.36, "I22": 0.0108, "I33": 0.0108, "J": 0.018}],
        "area_sections": [{"id": "SLAB", "type": "shell-thin", "material": "C", "thickness": 0.2},
                          {"id": "WALL", "type": "shell-thin", "material": "C", "thickness": 0.3}],
        "nodes": nodes, "frames": frames, "areas": areas, "supports": supports,
        "diaphragms": [{"id": "D1"}],
        "stories": (0..=stories).map(|k| json!({"id": format!("S{k}"), "z": 3.0 * k as f64})).collect::<Vec<_>>(),
        "load_cases": [{"id": "TOR", "node_loads": tor},
                       {"id": "COUPLE", "node_loads": [{"node": id(0, 0, top), "fy": 30.0}, {"node": id(nx, 0, top), "fy": -30.0}]},
                       {"id": "EQX", "node_loads": eqx}]})
}

fn run(m: &Value) -> Results {
    analyze(&Model::from_json(&m.to_string()).unwrap()).unwrap()
}

fn equilibrium<'a>(r: &'a Results, case: &str) -> &'a Equilibrium {
    r.case(&case.into()).unwrap().equilibrium.as_ref().unwrap()
}

/// The measure before: the largest |applied + reactions| about the origin over the largest applied force or
/// moment (no P-Delta here, so the reported resultants give it exactly).
fn old_measure(e: &Equilibrium) -> f64 {
    let scale = e.applied.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    (0..6).fold(0.0f64, |m, d| m.max((e.applied[d] + e.reactions[d]).abs())) / scale
}

/// Survey coordinates: 400 km east, 300 km north of the origin.
const FAR: (f64, f64) = (4.0e5, 3.0e5);

#[test]
fn a_torque_or_a_couple_alone_is_balanced_wherever_the_model_lies() {
    let near = run(&building(12, (0.0, 0.0)));
    let far = run(&building(12, FAR));
    for case in ["TOR", "COUPLE", "EQX"] {
        let (a, b) = (equilibrium(&near, case), equilibrium(&far, case));
        assert!(a.is_ok() && b.is_ok(), "{case}: {a:?} / {b:?}");
        // Taken about the model's middle, the measure does not depend on where the model lies.
        assert!(
            a.relative_error < 1e-11 && b.relative_error < 1e-11,
            "{case}: {:e} / {:e}",
            a.relative_error,
            b.relative_error
        );
    }
    // The measure before flagged the torque and the couple far from the origin (round-off of the
    // reactions' moments about it, against the small applied couple), though the case is balanced.
    for case in ["TOR", "COUPLE"] {
        let old = old_measure(equilibrium(&far, case));
        eprintln!(
            "{case} far away: before {old:.1e}, now {:.1e}",
            equilibrium(&far, case).relative_error
        );
        assert!(old > 10.0 * Equilibrium::TOLERANCE, "{case}: {old:e}");
    }
    // The reported resultants stay about the origin: the applied torque of the couple at the roof.
    let c = equilibrium(&far, "COUPLE");
    assert!(
        (c.applied[5] + 30.0 * 12.0).abs() < 1e-6 && c.applied[1].abs() < 1e-9,
        "{c:?}"
    );
}

/// A cantilever loaded by a torque and a bending moment at its tip, held at its base by moments only:
/// the forces' scale does not vanish.
#[test]
fn a_moment_held_by_a_moment_is_balanced() {
    let m = json!({"materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "s", "A": 0.01, "I22": 1e-4, "I33": 2e-4, "J": 1e-4}],
        "nodes": [{"id": "1", "x": 3.0e5, "y": 4.0e5}, {"id": "2", "x": 3.0e5, "y": 4.0e5, "z": 4}],
        "frames": [{"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "s"}],
        "supports": [{"node": "1", "fix": "fixed"}],
        "load_cases": [{"id": "M", "node_loads": [{"node": "2", "mz": 25, "mx": 10}]}]});
    let r = run(&m);
    let e = equilibrium(&r, "M");
    assert!(
        e.is_ok() && e.relative_error < 1e-14 && e.residual < 1e-14,
        "{e:?}"
    );
}

/// Results worked out from displacements a millionth too large: the reactions no longer balance the loads.
/// Near the origin, far from it with a joint left at the origin with nothing attached (it must not move the
/// middle the moments are taken about), and with P-Delta from a gravity load.
#[test]
fn a_state_out_of_balance_is_still_flagged() {
    let near = building(3, (0.0, 0.0));
    let mut stray = building(3, FAR);
    stray["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "stray", "x": 0, "y": 0, "z": 0}));
    let mut pdelta = building(3, (0.0, 0.0));
    let floors: Vec<Value> = pdelta["areas"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["id"].as_str().unwrap().starts_with('F'))
        .map(|a| json!({"area": a["id"], "dir": "Z", "q": -10.0}))
        .collect();
    pdelta["load_cases"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "G", "area_loads": floors}));
    pdelta["p_delta"] = json!({"method": "loads", "loads": [{"case": "G", "scale": 1.0}]});
    for (name, m) in [
        ("near", near),
        ("far, stray joint", stray),
        ("P-Delta", pdelta),
    ] {
        let m = Model::from_json(&m.to_string()).unwrap();
        let r = analyze(&m).unwrap();
        assert_eq!(r.run_state.is_some(), name == "P-Delta", "{name}");
        let mut checked = 0;
        with_results_context(&m, r.run_state.as_ref(), &mut |derive| {
            for case in ["TOR", "COUPLE", "EQX"] {
                let c = r.case(&case.into()).unwrap();
                let u: Vec<f64> = c
                    .displacements
                    .iter()
                    .flat_map(|d| d.values.as_array())
                    .collect();
                let exact: CaseResults = derive(&case.into(), Kind::Primary, &u, None)?;
                assert!(
                    exact.equilibrium_ok(),
                    "{name} {case}: {:?}",
                    exact.equilibrium
                );
                let off: Vec<f64> = u.iter().map(|v| v * (1.0 + 1e-6)).collect();
                let wrong = derive(&case.into(), Kind::Primary, &off, None)?;
                let e = wrong.equilibrium.as_ref().unwrap();
                eprintln!(
                    "{name} {case}, a millionth off: error {:.1e}, residual {:.1e}",
                    e.relative_error, e.residual
                );
                assert!(
                    !e.is_ok()
                        && e.relative_error > Equilibrium::TOLERANCE
                        && e.residual > Equilibrium::TOLERANCE,
                    "{name} {case}: {e:?}"
                );
                checked += 1;
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(checked, 3);
    }
}
