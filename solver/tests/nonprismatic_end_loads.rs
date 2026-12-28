//! Point loads right at the ends of a nonprismatic frame: each goes whole to the end it stands on, the
//! same as just inside it, in every direction, with end offsets and with a released end.

use osab_solver::results::CaseResults;
use osab_solver::{analyze, Model};
use serde_json::{json, Value};

const L: f64 = 6.0;

/// A tapered beam along X between two joints, fixed at both.
fn beam(extra: &Value, load: Value) -> CaseResults {
    let mut frame =
        json!({"id": "B", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "T"});
    for (k, v) in extra.as_object().unwrap() {
        frame[k] = v.clone();
    }
    let section = |id: &str, a: f64, i33: f64, i22: f64| json!({"id": id, "A": a, "I33": i33, "I22": i22, "J": 2e-3, "As2": 0.8 * a, "As3": 0.8 * a});
    let m = Model::from_json(
        &json!({
            "version": 5,
            "materials": [{"id": "S", "E": 25e6, "nu": 0.2}],
            "sections": [section("R1", 0.24, 0.0128, 0.0018), section("R2", 0.12, 0.0016, 0.0009),
                {"id": "T", "nonprismatic": {"segments": [
                    {"start": "R1", "end": "R2", "ei33": "cubic", "ei22": "linear", "var_length": 1}]}}],
            "nodes": [{"id": "1"}, {"id": "2", "x": L}],
            "frames": [frame],
            "supports": [{"node": "1", "fix": "fixed"}, {"node": "2", "fix": "fixed"}],
            "load_cases": [{"id": "C", "frame_loads": [load]}],
        })
        .to_string(),
    )
    .unwrap();
    let r = analyze(&m).unwrap();
    let c = r.case(&"C".into()).unwrap().clone();
    assert!(c.equilibrium_ok(), "equilibrium");
    c
}

fn reactions(c: &CaseResults) -> [[f64; 6]; 2] {
    ["1", "2"].map(|n| {
        let r = c.reaction(&n.into()).unwrap();
        [r.fx, r.fy, r.fz, r.mx, r.my, r.mz]
    })
}

fn load(dir: &str, at: f64) -> Value {
    json!({"type": "point", "frame": "B", "dir": dir, "p": 100, "at": at})
}

/// The global axis (and sign) of a direction: local 1, 2 and 3 of the beam are X, Z and -Y.
fn global(dir: &str) -> (usize, f64) {
    match dir {
        "1" | "X" => (0, 1.0),
        "Y" => (1, 1.0),
        "3" => (1, -1.0),
        _ => (2, 1.0),
    }
}

#[test]
fn a_load_right_at_an_end_goes_to_that_end() {
    for dir in ["1", "2", "3", "X", "Y", "Z"] {
        let (axis, sign) = global(dir);
        for (end, at) in [(0, 0.0), (1, L)] {
            let r = reactions(&beam(&json!({}), load(dir, at)));
            for (n, r) in r.iter().enumerate() {
                for (d, r) in r.iter().enumerate() {
                    let want = if n == end && d == axis {
                        -100.0 * sign
                    } else {
                        0.0
                    };
                    assert!(
                        (r - want).abs() < 1e-7,
                        "{dir} at {at}: joint {n}, {d}: {r} for {want}"
                    );
                }
            }
        }
    }
}

#[test]
fn a_load_right_at_an_end_is_one_just_inside_it() {
    let inside = 1e-9;
    // The clear length's ends too, where the profile begins and ends.
    let offsets = json!({"end_offsets": {"i": 0.4, "j": 0.3}, "rigid_zone": 0.5});
    let released = json!({"releases": {"i": ["M3", "M2"]}});
    for (extra, places) in [
        (json!({}), vec![(0.0, inside), (L, L - inside)]),
        (
            offsets,
            vec![
                (0.0, inside),
                (0.4, 0.4 + inside),
                (0.4, 0.4 - inside),
                (L - 0.3, L - 0.3 - inside),
                (L, L - inside),
            ],
        ),
        (released, vec![(0.0, inside), (L, L - inside)]),
    ] {
        for dir in ["1", "2", "3", "X", "Y", "Z"] {
            for &(at, near) in &places {
                let a = beam(&extra, load(dir, at));
                let b = beam(&extra, load(dir, near));
                let what = format!("{extra} {dir} at {at}");
                for (p, q) in reactions(&a)
                    .iter()
                    .flatten()
                    .zip(reactions(&b).iter().flatten())
                {
                    assert!((p - q).abs() < 1e-5, "{what}: {p} against {q}");
                }
                // The forces along the frame, away from the load.
                let at_middle = |c: &CaseResults| {
                    let s = &c.frames[0].stations;
                    let s = s
                        .iter()
                        .min_by(|a, b| (a.x - 3.0).abs().total_cmp(&(b.x - 3.0).abs()))
                        .unwrap();
                    [s.P, s.V2, s.V3, s.T, s.M2, s.M3]
                };
                for (p, q) in at_middle(&a).iter().zip(at_middle(&b)) {
                    assert!(
                        (p - q).abs() < 1e-5,
                        "{what}, at the middle: {p} against {q}"
                    );
                }
            }
        }
    }
}
