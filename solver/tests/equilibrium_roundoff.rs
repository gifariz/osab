//! What the equilibrium check must still catch, whatever round-off it forgives (ROADMAP, *After 0.2.0*:
//! the check's round-off rule). A load lost by the solve is shown by working out model A's results from
//! the displacements of model B, the same model with one joint load smaller by `lost`: B's displacements
//! balance B's loads, so A's check sees exactly that load left over at its joint.
//!
//! - a lost millionth of the load where the internal forces are largest: on a rigid-diaphragm floor (its
//!   master gathers the whole floor), at a stiff plate moving far on soft springs, with P-Delta from loads,
//!   far from the origin, and on a leaning column with P-Delta;
//! - a whole joint load missing from the load vector;
//! - a tiny left-over (2.4 times the limit) on a plain frame;
//! - an unstable joint (a mechanism carrying a load);
//! - displacements that are not a number;
//! - the modal case is never judged.

use osab_solver::later::Kind;
use osab_solver::results::{CaseResults, Equilibrium};
use osab_solver::{analyze, with_results_context, Model};
use serde_json::{json, Value};

/// Case `case` of model `a` worked out from the displacements model `b` gives for it (same joints).
fn checked_with(a: &Value, b: &Value, case: &str) -> (CaseResults, CaseResults) {
    let (ma, mb) = (
        Model::from_json(&a.to_string()).unwrap(),
        Model::from_json(&b.to_string()).unwrap(),
    );
    let (ra, rb) = (analyze(&ma).unwrap(), analyze(&mb).unwrap());
    let u = |r: &osab_solver::Results| -> Vec<f64> {
        r.case(&case.into())
            .unwrap()
            .displacements
            .iter()
            .flat_map(|d| d.values.as_array())
            .collect()
    };
    let (ua, ub) = (u(&ra), u(&rb));
    let mut out = None;
    with_results_context(&ma, ra.run_state.as_ref(), &mut |derive| {
        out = Some((
            derive(&case.into(), Kind::Primary, &ua, None)?,
            derive(&case.into(), Kind::Primary, &ub, None)?,
        ));
        Ok(())
    })
    .unwrap();
    out.unwrap()
}

fn show(e: &Equilibrium) -> String {
    format!(
        "error {:.1e} residual {:.1e}, beyond round-off {:.1e} {:.1e}, amplification {:.1e}",
        e.relative_error,
        e.residual,
        e.error_beyond_roundoff,
        e.residual_beyond_roundoff,
        e.amplification
    )
}

fn eq(c: &CaseResults) -> &Equilibrium {
    c.equilibrium.as_ref().expect("an equilibrium check")
}

/// Model `m` with the load `fx`/`fy`/`fz` (`key`) at joint `node` of case `case` made smaller by `lost`
/// (a load of that joint must exist in the case).
fn losing(m: &Value, case: &str, node: &str, key: &str, lost: f64) -> Value {
    let mut b = m.clone();
    let cases = b["load_cases"].as_array_mut().unwrap();
    let c = cases.iter_mut().find(|c| c["id"] == case).unwrap();
    let l = c["node_loads"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .find(|l| l["node"] == node)
        .unwrap();
    l[key] = json!(l[key].as_f64().unwrap_or(0.0) - lost);
    b
}

/// The exact state passes and the state that lost `lost` is flagged in its error and its residual.
fn caught(name: &str, a: &Value, b: &Value, case: &str) {
    let (exact, wrong) = checked_with(a, b, case);
    let (e, w) = (eq(&exact), eq(&wrong));
    eprintln!("{name}: exact {}; lost {}", show(e), show(w));
    assert!(e.is_ok(), "{name}: the exact state is flagged: {e:?}");
    assert!(
        !w.is_ok()
            && w.relative_error > Equilibrium::TOLERANCE
            && w.error_beyond_roundoff > Equilibrium::TOLERANCE
            && w.residual_beyond_roundoff > Equilibrium::TOLERANCE,
        "{name}: a lost load passes: {w:?}"
    );
}

/// A building of `stories` 3 m stories on a 12 x 8 m plan: floors of 1 m shells in a rigid diaphragm,
/// columns every 4 m, all moved by `shift`. Case EQX: lateral forces at a floor joint of every story
/// (carried to the diaphragm's master); case G: gravity on the floors.
fn building(stories: usize, shift: (f64, f64, f64)) -> Value {
    let (nx, ny) = (12usize, 8usize);
    let id = |i: usize, j: usize, z: usize| format!("n{i}_{j}_{z}");
    let column = |i: usize, j: usize| i.is_multiple_of(4) && j.is_multiple_of(4);
    let (mut nodes, mut areas, mut frames, mut supports) = (vec![], vec![], vec![], vec![]);
    let point = |i: usize, j: usize, z: usize| {
        json!({"id": id(i, j, z), "x": i as f64 + shift.0, "y": j as f64 + shift.1,
               "z": z as f64 + shift.2})
    };
    for i in 0..=nx {
        for j in 0..=ny {
            if column(i, j) {
                nodes.push(point(i, j, 0));
                supports.push(json!({"node": id(i, j, 0), "fix": "fixed"}));
            }
            for k in 1..=stories {
                let mut n = point(i, j, 3 * k);
                n["diaphragm"] = json!("D1");
                nodes.push(n);
                if column(i, j) {
                    frames.push(json!({"id": format!("C{i}_{j}_{k}"), "type": "frame",
                        "material": "C", "section": "COL", "nodes": [id(i, j, 3 * k - 3), id(i, j, 3 * k)]}));
                }
            }
        }
    }
    let mut floor_loads = Vec::new();
    for k in 1..=stories {
        for i in 0..nx {
            for j in 0..ny {
                let a = format!("F{i}_{j}_{k}");
                floor_loads.push(json!({"area": a, "dir": "Z", "q": -10.0}));
                areas.push(json!({"id": a, "section": "SLAB",
                    "nodes": [id(i, j, 3 * k), id(i + 1, j, 3 * k), id(i + 1, j + 1, 3 * k), id(i, j + 1, 3 * k)]}));
            }
        }
    }
    let eqx: Vec<Value> = (1..=stories)
        .map(|k| json!({"node": id(5, 3, 3 * k), "fx": 20.0 * k as f64, "fy": 3.0}))
        .collect();
    json!({"units": {"force": "kN", "length": "m"},
        "materials": [{"id": "C", "E": 3e7, "nu": 0.2}],
        "sections": [{"id": "COL", "A": 0.36, "I22": 0.0108, "I33": 0.0108, "J": 0.018}],
        "area_sections": [{"id": "SLAB", "type": "shell-thin", "material": "C", "thickness": 0.2}],
        "nodes": nodes, "frames": frames, "areas": areas, "supports": supports,
        "diaphragms": [{"id": "D1"}],
        "stories": (0..=stories).map(|k| json!({"id": format!("S{k}"), "z": 3.0 * k as f64 + shift.2})).collect::<Vec<_>>(),
        "load_cases": [{"id": "EQX", "node_loads": eqx}, {"id": "G", "area_loads": floor_loads}]})
}

/// The case's total load size (sum of |fx| + |fy| + |fz| of its joint loads).
fn load_size(m: &Value, case: &str) -> f64 {
    let c = m["load_cases"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == case)
        .unwrap();
    c["node_loads"]
        .as_array()
        .unwrap()
        .iter()
        .map(|l| {
            ["fx", "fy", "fz"]
                .iter()
                .map(|k| l[*k].as_f64().unwrap_or(0.0).abs())
                .sum::<f64>()
        })
        .sum()
}

#[test]
fn a_lost_millionth_on_a_diaphragm_floor_is_flagged_near_and_far() {
    for (name, shift) in [("near", (0.0, 0.0, 0.0)), ("far", (4.0e5, 3.0e5, 120.0))] {
        let a = building(3, shift);
        let lost = 1e-6 * load_size(&a, "EQX");
        let b = losing(&a, "EQX", "n5_3_6", "fx", lost);
        caught(&format!("diaphragm floor, {name}"), &a, &b, "EQX");
    }
}

#[test]
fn a_lost_millionth_with_p_delta_from_loads_is_flagged() {
    let mut a = building(3, (0.0, 0.0, 0.0));
    a["p_delta"] = json!({"method": "loads", "loads": [{"case": "G", "scale": 1.0}]});
    let lost = 1e-6 * load_size(&a, "EQX");
    let b = losing(&a, "EQX", "n5_3_9", "fx", lost);
    caught("P-Delta from loads", &a, &b, "EQX");
}

/// A stiff 2 x 2 m slab of four 1 m shells on soft springs at its corners, `at` from the origin: the load
/// moves and turns it as a whole, so its internal forces are many times the load.
fn plate_on_springs(at: [f64; 3], k: f64) -> Value {
    let mut nodes = Vec::new();
    for j in 0..3 {
        for i in 0..3 {
            nodes.push(json!({"id": format!("p{i}{j}"), "x": at[0] + i as f64,
                              "y": at[1] + j as f64, "z": at[2]}));
        }
    }
    let mut areas = Vec::new();
    for j in 0..2 {
        for i in 0..2 {
            areas.push(json!({"id": format!("A{i}{j}"), "section": "S",
                "nodes": [format!("p{i}{j}"), format!("p{}{j}", i + 1), format!("p{}{}", i + 1, j + 1),
                          format!("p{i}{}", j + 1)]}));
        }
    }
    let springs: Vec<Value> = ["p00", "p20", "p22", "p02"]
        .iter()
        .map(|n| json!({"node": n, "ux": k, "uy": k, "uz": k}))
        .collect();
    json!({"materials": [{"id": "m", "E": 3e7, "nu": 0.2}], "sections": [],
        "area_sections": [{"id": "S", "type": "shell-thin", "material": "m", "thickness": 0.4}],
        "nodes": nodes, "areas": areas, "springs": springs,
        "load_cases": [{"id": "P", "node_loads": [
            {"node": "p22", "fx": 10, "fy": -4, "fz": -10}, {"node": "p11", "fz": -5}]}]})
}

#[test]
fn a_lost_millionth_at_a_stiff_plate_moving_far_is_flagged() {
    for at in [[0.0, 0.0, 0.0], [3.0e5, 4.0e5, 50.0]] {
        let a = plate_on_springs(at, 1000.0);
        let lost = 1e-6 * load_size(&a, "P");
        let b = losing(&a, "P", "p11", "fz", lost);
        caught(&format!("stiff plate on springs at {at:?}"), &a, &b, "P");
    }
}

#[test]
fn a_lost_millionth_on_a_leaning_column_with_p_delta_is_flagged() {
    let a = json!({"materials": [{"id": "C", "E": 3e7, "nu": 0.2}],
        "sections": [{"id": "S", "A": 0.16, "I22": 2.1e-3, "I33": 3.4e-3, "J": 3e-3}],
        "nodes": [{"id": "1"}, {"id": "2", "x": 0.15, "y": 0.05, "z": 3}],
        "frames": [{"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "C", "section": "S"}],
        "supports": [{"node": "1", "fix": "fixed"}],
        "load_cases": [{"id": "G", "node_loads": [{"node": "2", "fz": -900}]},
                       {"id": "L", "node_loads": [{"node": "2", "fx": 11, "fy": 13, "fz": -170}]}],
        "p_delta": {"method": "loads", "loads": [{"case": "G", "scale": 1.0}]}});
    let lost = 1e-6 * load_size(&a, "L");
    let b = losing(&a, "L", "2", "fy", lost);
    caught("leaning column, P-Delta", &a, &b, "L");
}

#[test]
fn a_load_missing_from_the_load_vector_is_flagged() {
    let a = building(2, (0.0, 0.0, 0.0));
    let mut b = a.clone();
    // The first story's load left out altogether.
    b["load_cases"][0]["node_loads"]
        .as_array_mut()
        .unwrap()
        .remove(0);
    caught("a missing joint load", &a, &b, "EQX");
}

#[test]
fn a_tiny_left_over_on_a_plain_frame_is_flagged() {
    // A portal: internal forces of the size of the loads, so a left-over of 2.4 times the limit must show.
    let a = json!({"materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "R", "A": 0.01, "I22": 1e-4, "I33": 2e-4, "J": 1e-4}],
        "nodes": [{"id": "1"}, {"id": "2", "z": 3}, {"id": "3", "x": 5, "z": 3}, {"id": "4", "x": 5}],
        "frames": [{"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "R"},
                   {"id": "B1", "type": "frame", "nodes": ["2", "3"], "material": "S", "section": "R"},
                   {"id": "C2", "type": "frame", "nodes": ["4", "3"], "material": "S", "section": "R"}],
        "supports": [{"node": "1", "fix": "fixed"}, {"node": "4", "fix": "fixed"}],
        "load_cases": [{"id": "L", "node_loads": [{"node": "2", "fx": 10, "fz": -20}, {"node": "3", "fz": -20}]}]});
    // The check's scale is the size of the loads, the reactions and their moments over the frame's
    // reach: about four times the loads' size here (a lost 1e-7 of it is a left-over of 2.4e-8).
    let lost = 10.0 * Equilibrium::TOLERANCE * load_size(&a, "L");
    let b = losing(&a, "L", "3", "fz", lost);
    caught("a tiny left-over", &a, &b, "L");
}

#[test]
fn an_unstable_joint_carrying_a_load_is_flagged() {
    // A member on one pin turns freely about it (the run puts a tiny stiffness in those directions); a load
    // across it is held by nothing.
    let m = json!({"materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "R", "A": 0.01, "I22": 1e-4, "I33": 2e-4, "J": 1e-4}],
        "nodes": [{"id": "1"}, {"id": "2", "x": 3, "z": 4}],
        "frames": [{"id": "B", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "R"}],
        "supports": [{"node": "1", "fix": "pinned"}],
        "load_cases": [{"id": "C", "node_loads": [{"node": "2", "fx": 4, "fz": -3}]}]});
    let r = analyze(&Model::from_json(&m.to_string()).unwrap()).unwrap();
    assert!(!r.instabilities.is_empty());
    let e = eq(&r.cases[0]);
    eprintln!("unstable joint: {}", show(e));
    assert!(!e.is_ok(), "{e:?}");
}

#[test]
fn displacements_that_are_not_a_number_fail() {
    let a = plate_on_springs([0.0, 0.0, 0.0], 1000.0);
    let m = Model::from_json(&a.to_string()).unwrap();
    let r = analyze(&m).unwrap();
    let mut u: Vec<f64> = r.cases[0]
        .displacements
        .iter()
        .flat_map(|d| d.values.as_array())
        .collect();
    u[7] = f64::NAN;
    with_results_context(&m, r.run_state.as_ref(), &mut |derive| {
        let c = derive(&"P".into(), Kind::Primary, &u, None)?;
        assert!(!eq(&c).is_ok(), "{:?}", c.equilibrium);
        assert!(!c.equilibrium_ok());
        Ok(())
    })
    .unwrap();
}

#[test]
fn the_modal_case_is_never_judged() {
    // The modes are worked out like cases (no loads) for the response spectrum case; their checks must not
    // reach the results: only the static cases carry one, the spectrum case none.
    let mut a = building(2, (0.0, 0.0, 0.0));
    a["modal"] = json!({"id": "Modal", "modes": 4});
    a["mass_source"] = json!({"elements": false, "loads": [{"case": "G", "scale": 1.0}]});
    a["spectrum_functions"] = json!([{"id": "F", "points": [[0, 1], [1, 1]]}]);
    a["spectrum_cases"] =
        json!([{"id": "RSX", "loads": [{"dir": "X", "function": "F", "scale": 9.80665}]}]);
    let r = analyze(&Model::from_json(&a.to_string()).unwrap()).unwrap();
    assert_eq!(r.modal.as_ref().unwrap().modes.len(), 4);
    let mut judged = Vec::new();
    for c in &r.cases {
        assert!(c.id != "Modal".into(), "the modal case is not a case");
        match &c.equilibrium {
            Some(e) => {
                assert!(e.is_ok(), "{}: {e:?}", c.id);
                judged.push(c.id.to_string());
            }
            None => assert!(c.spectrum, "{}: no check", c.id),
        }
    }
    assert_eq!(judged, ["EQX", "G"]);
    assert!(r
        .case(&"RSX".into())
        .is_some_and(|c| c.equilibrium.is_none()));
}

/// The stiff plate on ever softer springs: its internal forces grow to 1e10 times the load, and so does
/// the round-off of the sums (today's check marked it from springs of 1e-2, 1.3e8 times the load).
/// Beyond each piece's own round-off nothing is left; above `AMPLIFIED` the case says so.
#[test]
fn round_off_of_a_stiff_plate_moving_far_is_forgiven_and_said() {
    for k in [1000.0, 1.0, 1e-2, 1e-4] {
        for at in [[0.0, 0.0, 0.0], [3.0e5, 4.0e5, 50.0]] {
            let a = plate_on_springs(at, k);
            let r = analyze(&Model::from_json(&a.to_string()).unwrap()).unwrap();
            let e = eq(&r.cases[0]);
            eprintln!("springs {k:e} at {:e}: {}", at[0], show(e));
            assert!(e.is_ok(), "springs {k}: {e:?}");
            assert!(
                e.error_beyond_roundoff < 1e-15 && e.residual_beyond_roundoff < 1e-15,
                "springs {k}: {e:?}"
            );
            // Amplified above 2.8e8 times the load: only the softest springs (1.3e10).
            assert_eq!(e.amplified(), k < 1e-2, "springs {k}: {e:?}");
            if k <= 1e-2 {
                assert!(
                    e.relative_error > Equilibrium::TOLERANCE,
                    "springs {k}: {e:?}"
                );
            }
        }
    }
}

/// A lost millionth of the load is flagged, or the case says its internal forces are so large that it
/// could not be seen: never forgiven silently.
#[test]
fn a_lost_load_is_never_forgiven_silently() {
    for k in [1000.0, 10.0, 1.0, 0.1, 1e-2, 1e-3, 1e-4] {
        let a = plate_on_springs([0.0, 0.0, 0.0], k);
        for (node, key) in [("p11", "fz"), ("p22", "fx")] {
            let lost = 1e-6 * load_size(&a, "P");
            let b = losing(&a, "P", node, key, lost);
            let (_, wrong) = checked_with(&a, &b, "P");
            let w = eq(&wrong);
            eprintln!("springs {k:e}, lost at {node} {key}: {}", show(w));
            assert!(!w.is_ok() || w.amplified(), "springs {k} {node}: {w:?}");
            if !w.amplified() {
                assert!(!w.is_ok(), "springs {k} {node}: {w:?}");
            }
        }
    }
}
