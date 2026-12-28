//! A load that jumps at an output time the computer cannot hold exactly (70 x 0.01 is above 0.7) acts from that time
//! on, not one step early: a mass on a spring under a load of 0 up to 0.7 s and F from then on, against values by hand.

use osab_solver::{analyze, Model};
use serde_json::{json, Value};

const K: f64 = 800.0;
const M: f64 = 2.0;
const F: f64 = 5.0;
const H: f64 = 0.01;

/// The displacement at the output times 0.69 to 0.73 s; the jump at `jump` in the function's own time.
fn displacements(case: Value, jump: f64, arrival: f64) -> Vec<f64> {
    let mut case = case;
    case["id"] = json!("TH");
    case["loads"] = json!([{"pattern": "P", "function": "STEP", "arrival": arrival}]);
    case["steps"] = json!({"count": 80, "dt": H});
    case["output"] = json!({"snapshots": {"times": [0.69, 0.7, 0.71, 0.72, 0.73]}});
    let m = json!({
        "version": 5,
        "materials": [], "sections": [], "frames": [],
        "nodes": [{"id": "1"}],
        "supports": [{"node": "1", "fix": ["uy", "uz", "rx", "ry", "rz"]}],
        "springs": [{"node": "1", "ux": K}],
        "masses": [{"node": "1", "ux": M}],
        "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
        "modal": {"id": "MODES", "modes": 1},
        "load_patterns": [{"id": "P", "type": "other", "node_loads": [{"node": "1", "fx": F}]}],
        "time_functions": [{"id": "STEP", "points": [[0.0, 0.0], [jump, 0.0], [jump, 1.0], [jump + 1.0, 1.0]]}],
        "history_cases": [case]
    });
    let r = analyze(&Model::from_json(&m.to_string()).unwrap()).unwrap();
    (69..=73)
        .map(|k| {
            let c = r
                .cases
                .iter()
                .map(|c| serde_json::to_value(c).unwrap())
                .find(|c| c["id"] == "TH" && c["step"] == k)
                .unwrap_or_else(|| panic!("no snapshot at step {k}"));
            c["displacements"][0]["ux"].as_f64().unwrap()
        })
        .collect()
}

fn near(got: &[f64], expected: &[f64], what: &str) {
    for (g, e) in got.iter().zip(expected) {
        assert!(
            (g - e).abs() <= 1e-11 * F / K,
            "{what}: {got:?} for {expected:?}"
        );
    }
}

#[test]
fn a_modal_history_starts_to_move_at_the_jump() {
    // By hand, no damping: u = F/K (1 - cos(w (t - 0.7))), w = sqrt(800/2) = 20 rad/s.
    let hand: Vec<f64> = (-1..=3)
        .map(|k: i32| F / K * (1.0 - (20.0 * H * f64::from(k.max(0))).cos()))
        .collect();
    assert!((hand[2] - 1.245838e-4).abs() < 1e-10);
    let case = json!({"type": "modal", "modal": "MODES", "damping": {"modal": {"ratio": 0.0}}});
    near(&displacements(case.clone(), 0.7, 0.0), &hand, "at 0.7");
    near(&displacements(case, 0.4, 0.3), &hand, "arrival 0.3 s");
}

#[test]
fn a_direct_history_starts_to_move_at_the_jump() {
    // By hand, average acceleration from rest at 0.7: u1 = u0 + h v0 + h^2/4 (a0 + a1), v1 = v0 + h/2 (a0 + a1),
    // M a1 + K u1 = F. The first step starts with the acceleration just before the jump, 0, so it gives
    // F / (4 M/h^2 + K).
    let mut hand = vec![0.0, 0.0];
    let (mut u, mut v, mut a) = (0.0, 0.0, 0.0);
    for _ in 0..3 {
        let go = u + H * v + H * H / 4.0 * a;
        let next = (F - K * go) / (M + K * H * H / 4.0);
        u = go + H * H / 4.0 * next;
        v += H / 2.0 * (a + next);
        a = next;
        hand.push(u);
    }
    assert!((hand[2] - F / 80800.0).abs() < 1e-18);
    for nonlinear in [false, true] {
        let mut case = json!({"type": "direct", "nonlinear": nonlinear});
        if nonlinear {
            case["tolerance"] = json!(1e-12);
        }
        near(&displacements(case.clone(), 0.7, 0.0), &hand, "at 0.7");
        near(&displacements(case, 0.4, 0.3), &hand, "arrival 0.3 s");
    }
}
