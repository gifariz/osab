//! A modal case on a stiffness that is not positive (docs/phases/MODAL_NOT_POSITIVE_DESIGN.md): under a
//! P-Delta load above a buckling load the stiffness has negative eigenvalues. Shapes that buckle with mass are
//! modes with a negative eigenvalue (and period); directions that buckle without mass are no mode and are left
//! out of the count of modes, with a warning naming them; spectrum cases leave the negative modes out, with a
//! warning that gives their share of the mass.

use osab_solver::results::Results;
use osab_solver::{analyze, Model};
use serde_json::{json, Value};

const EI: f64 = 200e6 * 1e-5;

fn run(m: &Value) -> Results {
    analyze(&Model::from_json(&m.to_string()).unwrap()).unwrap()
}

fn eigenvalues(r: &Results) -> Vec<f64> {
    r.modal
        .as_ref()
        .expect("modal results")
        .modes
        .iter()
        .map(|m| m.eigenvalue)
        .collect()
}

/// A stiff cantilever column with a lateral mass at its top, and beside it a slender pinned column held
/// sideways at its top, split in two, loaded `factor` times its buckling load (pi^2 EI / L^2): it buckles
/// between its ends, where nothing has mass.
fn beside(factor: f64) -> Value {
    let pcr = std::f64::consts::PI.powi(2) * EI / 9.0;
    json!({"materials": [{"id": "M", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "S", "A": 0.01, "I22": 1e-5, "I33": 1e-5, "J": 1e-5},
                     {"id": "K", "A": 0.05, "I22": 1e-3, "I33": 1e-3, "J": 1e-3}],
        "nodes": [{"id": "1"}, {"id": "2", "z": 1.5}, {"id": "3", "z": 3},
                  {"id": "4", "x": 3}, {"id": "5", "x": 3, "z": 3}],
        "frames": [{"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "M", "section": "S"},
                   {"id": "C2", "type": "frame", "nodes": ["2", "3"], "material": "M", "section": "S"},
                   {"id": "K1", "type": "frame", "nodes": ["4", "5"], "material": "M", "section": "K"}],
        "supports": [{"node": "1", "fix": ["ux", "uy", "uz", "rz"]}, {"node": "3", "fix": ["ux", "uy", "rz"]},
                     {"node": "4", "fix": "fixed"}],
        "masses": [{"node": "5", "ux": 1, "uy": 1}],
        "load_cases": [{"id": "G", "node_loads": [{"node": "3", "fz": -factor * pcr}]}],
        "p_delta": {"method": "loads", "loads": [{"case": "G", "scale": 1}]},
        "modal": {"id": "Modal", "modes": 2}})
}

/// Three stories of four columns (3 m) joined by stiff beams, story masses at the joints; the middle
/// story's columns slender, the gravity load `factor` times what makes that story sway.
fn frame(factor: f64, modes: usize) -> Value {
    let (mut nodes, mut frames, mut supports, mut masses) = (vec![], vec![], vec![], vec![]);
    let corners = [(0.0, 0.0), (5.0, 0.0), (5.0, 4.0), (0.0, 4.0)];
    for (k, (x, y)) in corners.iter().enumerate() {
        for s in 0..=3 {
            nodes.push(json!({"id": format!("{k}_{s}"), "x": x, "y": y, "z": 3.0 * s as f64}));
            if s == 0 {
                supports.push(json!({"node": format!("{k}_0"), "fix": "fixed"}));
                continue;
            }
            masses.push(json!({"node": format!("{k}_{s}"), "ux": 5, "uy": 5}));
            let sec = if s == 2 { "SL" } else { "ST" };
            frames.push(
                json!({"id": format!("C{k}_{s}"), "type": "frame", "material": "M", "section": sec,
                "nodes": [format!("{k}_{}", s - 1), format!("{k}_{s}")]}),
            );
            frames.push(
                json!({"id": format!("B{k}_{s}"), "type": "frame", "material": "M", "section": "BM",
                "nodes": [format!("{k}_{s}"), format!("{}_{s}", (k + 1) % 4)]}),
            );
        }
    }
    let pcr = std::f64::consts::PI.powi(2) * 200e6 * 2e-5 / 9.0;
    let loads: Vec<Value> = (0..4)
        .map(|k| json!({"node": format!("{k}_3"), "fz": -factor * pcr}))
        .collect();
    json!({"materials": [{"id": "M", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "ST", "A": 0.05, "I22": 1e-3, "I33": 1e-3, "J": 1e-3},
                     {"id": "SL", "A": 0.02, "I22": 2e-5, "I33": 2e-5, "J": 2e-5},
                     {"id": "BM", "A": 0.1, "I22": 1e-2, "I33": 1e-2, "J": 1e-3}],
        "nodes": nodes, "frames": frames, "supports": supports, "masses": masses,
        "load_cases": [{"id": "G", "node_loads": loads}],
        "p_delta": {"method": "loads", "loads": [{"case": "G", "scale": 1}]},
        "modal": {"id": "Modal", "modes": modes}})
}

/// A slender column buckling where it has no mass no longer takes the modal case down: its two directions
/// are counted apart and named; the modes are the stiff column's, as below the buckling load.
#[test]
fn buckling_without_mass_leaves_the_modes_of_the_rest() {
    let (below, above) = (run(&beside(0.5)), run(&beside(1.5)));
    assert!(above.failed.is_empty(), "{:?}", above.notes);
    let (a, b) = (eigenvalues(&below), eigenvalues(&above));
    assert_eq!(b.len(), 2);
    for (x, y) in a.iter().zip(&b) {
        assert!((x - y).abs() <= 1e-9 * x.abs(), "{x} / {y}");
    }
    let warn = above
        .notes
        .iter()
        .find(|n| n.contains("buckles where it has no mass"))
        .unwrap_or_else(|| panic!("{:?}", above.notes));
    // The joint of the first negative pivot: one of the slender column's.
    assert!(
        warn.contains("2 direction(s)")
            && ["1", "2", "3"]
                .iter()
                .any(|j| warn.contains(&format!("near joint {j})"))),
        "{warn}"
    );
    assert!(
        !below.notes.iter().any(|n| n.contains("buckle")),
        "{:?}",
        below.notes
    );
}

/// Shapes that buckle with mass are modes with negative eigenvalues; the note counts them (3 for the middle
/// story's sway and twist) and says how many were found; asked for 2, the two lowest, proven by the count.
#[test]
fn shapes_that_buckle_with_mass_are_counted_and_found() {
    let all = run(&frame(1.5, 6));
    let values = eigenvalues(&all);
    assert_eq!(values.iter().filter(|v| **v < 0.0).count(), 3, "{values:?}");
    assert!(
        all.notes
            .iter()
            .any(|n| n.contains("3 shape(s) buckle with mass") && n.contains("3 of them among")),
        "{:?}",
        all.notes
    );
    let two = run(&frame(1.5, 2));
    let lowest = eigenvalues(&two);
    assert_eq!(lowest.len(), 2);
    for (x, y) in lowest.iter().zip(&values) {
        assert!((x - y).abs() <= 1e-9 * y.abs(), "{x} / {y}");
    }
    assert!(
        two.notes
            .iter()
            .any(|n| n.contains("3 shape(s) buckle with mass") && n.contains("2 of them among")),
        "{:?}",
        two.notes
    );
    let calm = run(&frame(0.5, 6));
    assert!(eigenvalues(&calm).iter().all(|v| *v > 0.0));
    assert!(
        !calm.notes.iter().any(|n| n.contains("buckle")),
        "{:?}",
        calm.notes
    );
}

/// A spectrum case takes the negative modes as the reference program does (measured on this model): each at
/// the function's value at period 0, uncorrelated with the other modes; base shear 180.5465 kN there. The
/// warning names them and their share of the mass: the middle story's sway holds most of it, so it says the
/// results are not a design result.
#[test]
fn a_spectrum_case_takes_buckled_modes_at_period_zero_with_a_warning() {
    let mut m = frame(1.5, 6);
    m["spectrum_functions"] = json!([{"id": "F", "points": [[0, 0.4], [0.5, 1.0], [2.0, 0.3]]}]);
    m["spectrum_cases"] =
        json!([{"id": "RSX", "loads": [{"dir": "X", "function": "F", "scale": 9.80665}]}]);
    let r = run(&m);
    let warn = r
        .notes
        .iter()
        .find(|n| n.contains("spectrum case RSX"))
        .unwrap_or_else(|| panic!("{:?}", r.notes));
    assert!(
        warn.contains("mode(s) 1, 2, 3")
            && warn.contains("value at period 0")
            && warn.contains("of the mass in X")
            && warn.contains("not a design result"),
        "{warn}"
    );
    let b = r.case(&"RSX".into()).unwrap().base_reaction.unwrap();
    assert!((b[0].abs() - 180.5465434555).abs() < 1e-6 * 180.5, "{b:?}");
}
