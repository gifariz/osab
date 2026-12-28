//! Walls without the Poisson coupling (`"wall_poisson": "off"`): B86's panels with the option and without it.
//! With the option a wall panel held in width settles P h / (E t L); without it P h (1 - nu^2) / (E t L) (the
//! coupling stiffens it by 1 / (1 - nu^2)). The shear panel and the floor are the same either way. The default is
//! not written.

use osab_solver::{analyze, Model};
use serde_json::Value;

const NU: f64 = 0.2;
const SETTLE: f64 = 1.2e-4;

fn b86() -> Value {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tests/benchmarks/b86_wall_poisson_off/model.json"
    );
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// The displacement `dof` (0..6) of `node` in case `case`.
fn disp(r: &osab_solver::Results, case: &str, node: &str, dof: usize) -> f64 {
    let c = r.cases.iter().find(|c| c.id.0 == case).unwrap();
    c.displacements
        .iter()
        .find(|d| d.node.0 == node)
        .unwrap()
        .values
        .as_array()[dof]
}

fn close(a: f64, b: f64, what: &str) {
    assert!(
        (a - b).abs() <= 1e-9 * b.abs(),
        "{what}: {a:e} against {b:e}"
    );
}

#[test]
fn walls_lose_the_coupling_and_floors_keep_it() {
    let off = b86();
    let mut on = off.clone();
    on.as_object_mut().unwrap().remove("wall_poisson");
    let ro = analyze(&Model::from_json(&off.to_string()).unwrap()).unwrap();
    let rn = analyze(&Model::from_json(&on.to_string()).unwrap()).unwrap();
    for wall in ["VM", "VT", "VK"] {
        for k in 0..=4 {
            let node = format!("{wall}t{k}");
            close(disp(&ro, "V", &node, 2), -SETTLE, &node);
            close(disp(&rn, "V", &node, 2), -SETTLE * (1.0 - NU * NU), &node);
        }
    }
    // Shear: G kept. The floor: its coupling kept.
    close(disp(&ro, "S", "St4", 0), disp(&rn, "S", "St4", 0), "S");
    for k in 0..=4 {
        let node = format!("Ft{k}");
        close(disp(&ro, "F", &node, 1), SETTLE * (1.0 - NU * NU), &node);
        close(disp(&rn, "F", &node, 1), SETTLE * (1.0 - NU * NU), &node);
    }
    // Written only when off.
    let back =
        |v: &Value| osab_solver::api::model_to_json(&Model::from_json(&v.to_string()).unwrap());
    assert!(back(&off).contains("\"wall_poisson\": \"off\""));
    assert!(!back(&on).contains("wall_poisson"));
}
