//! Locking of settled modes in the subspace iteration (docs/phases/MODAL_SPEED_DESIGN.md, Part 2) on a
//! frame building large enough to iterate (600 mass DOFs, 12 modes): modes are locked, fewer vectors are
//! solved for, and the modes are those found without locking, within what the tolerance leaves open.

use osab_solver::results::Results;
use osab_solver::{analyze, timing, Model};
use serde_json::{json, Value};

/// A 4 x 3 bay, 10 story frame, the bays and story masses uneven so that few modes are equal.
fn building(modes: usize) -> Model {
    let xs = [0.0, 5.0, 11.0, 15.0, 22.0];
    let ys = [0.0, 6.0, 10.0, 17.0];
    let stories = 10;
    let id = |i: usize, j: usize, s: usize| format!("{i}-{j}-{s}");
    let (mut nodes, mut frames, mut masses, mut supports) = (vec![], vec![], vec![], vec![]);
    let frame = |name: String, a: String, b: String, section: &str| -> Value {
        json!({"id": name, "type": "frame", "nodes": [a, b], "material": "S", "section": section})
    };
    for s in 0..=stories {
        for (i, x) in xs.iter().enumerate() {
            for (j, y) in ys.iter().enumerate() {
                nodes.push(json!({"id": id(i, j, s), "x": x, "y": y, "z": 3.2 * s as f64}));
                if s == 0 {
                    supports.push(json!({"node": id(i, j, 0), "fix": "fixed"}));
                    continue;
                }
                let m = 8.0 + 0.7 * i as f64 + 0.4 * j as f64 + 0.3 * s as f64;
                masses.push(json!({"node": id(i, j, s), "ux": m, "uy": m, "uz": m}));
                frames.push(frame(
                    format!("C{i}-{j}-{s}"),
                    id(i, j, s - 1),
                    id(i, j, s),
                    "COL",
                ));
                if i > 0 {
                    frames.push(frame(
                        format!("BX{i}-{j}-{s}"),
                        id(i - 1, j, s),
                        id(i, j, s),
                        "BEAM",
                    ));
                }
                if j > 0 {
                    frames.push(frame(
                        format!("BY{i}-{j}-{s}"),
                        id(i, j - 1, s),
                        id(i, j, s),
                        "BEAM",
                    ));
                }
            }
        }
    }
    let m = json!({
        "materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
        "sections": [{"id": "COL", "A": 0.02, "I22": 3e-4, "I33": 5e-4, "J": 4e-4},
                     {"id": "BEAM", "A": 0.012, "I22": 1e-4, "I33": 4e-4, "J": 1e-5}],
        "nodes": nodes, "frames": frames, "masses": masses, "supports": supports,
        "load_cases": [{"id": "C", "node_loads": [{"node": id(0, 0, stories), "fx": 10}]}],
        "modal": {"id": "Modal", "modes": modes},
    });
    Model::from_json(&m.to_string()).unwrap()
}

/// The run, and from its timing notes the vectors solved for and the modes locked.
fn run(model: &Model) -> (Results, usize, usize) {
    timing::record();
    let r = analyze(model).unwrap();
    let text = timing::report(&timing::take());
    let number = |before: &str| -> usize {
        text.lines()
            .find(|l| l.contains("subspace:") && l.contains(before))
            .and_then(|l| {
                l[..l.find(before).unwrap()]
                    .split_whitespace()
                    .last()
                    .and_then(|w| w.parse().ok())
            })
            .unwrap_or_else(|| panic!("no '{before}' in:\n{text}"))
    };
    (r, number("vectors solved"), number("modes locked"))
}

/// The largest relative difference of the periods, and the largest difference of a shape value against
/// that mode's largest value.
fn differences(a: &Results, b: &Results) -> (f64, f64) {
    let (a, b) = (a.modal.as_ref().unwrap(), b.modal.as_ref().unwrap());
    assert_eq!(a.modes.len(), b.modes.len());
    let (mut period, mut shape) = (0.0f64, 0.0f64);
    for (ma, mb) in a.modes.iter().zip(&b.modes) {
        period = period.max((ma.period - mb.period).abs() / mb.period.abs());
        let values = |m: &osab_solver::results::Mode| -> Vec<f64> {
            m.shape.iter().flat_map(|d| d.values.as_array()).collect()
        };
        let (va, vb) = (values(ma), values(mb));
        let size = vb.iter().fold(0.0f64, |m, v| m.max(v.abs()));
        for (x, y) in va.iter().zip(&vb) {
            shape = shape.max((x - y).abs() / size);
        }
    }
    (period, shape)
}

#[test]
fn locked_modes_are_the_modes_of_the_full_block() {
    let model = building(12);
    let (locked, solved, modes_locked) = run(&model);
    osab_solver::eigen::set_locking(false);
    let (plain, solved_plain, none_locked) = run(&model);
    osab_solver::eigen::set_locking(true);
    let (period, shape) = differences(&locked, &plain);
    eprintln!(
        "{modes_locked} modes locked, {solved} vectors solved against {solved_plain}; periods differ \
         by {period:.1e}, shapes by {shape:.1e}"
    );
    assert_eq!(none_locked, 0);
    assert!(modes_locked > 0, "no mode was locked");
    assert!(solved < solved_plain, "{solved} against {solved_plain}");
    assert!(period <= 1e-11, "periods differ by {period:e}");
    assert!(shape <= 1e-5, "shapes differ by {shape:e}");
}

#[test]
fn the_same_on_any_number_of_threads() {
    let model = building(12);
    let text = |r: &Results| serde_json::to_string(&r.modal).unwrap();
    osab_solver::parallel::set_threads(1);
    let one = text(&analyze(&model).unwrap());
    for threads in [2, 4, 12] {
        osab_solver::parallel::set_threads(threads);
        assert!(text(&analyze(&model).unwrap()) == one, "{threads} threads");
    }
}
