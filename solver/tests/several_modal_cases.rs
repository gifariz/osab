//! Several modal cases on the model's stiffness, each with its mass source, and spectrum cases naming their
//! modal case. The first modal case and every other case keep the bits
//! they have without the others; a modal case's periods follow its own mass (hand values); a spectrum case on
//! the second modal case equals the same case of a model whose only modal case it is.

use osab_solver::{analyze, Id, Model};
use serde_json::{json, Value};

const L: f64 = 3.0;
const E: f64 = 200e6;
const I22: f64 = 1e-5;
const I33: f64 = 2e-5;
const M: f64 = 4.0;
const P: f64 = 98.0665;

/// A cantilever column (3 m, fixed at its base) with a lateral mass M at its top and a dead load P there; one
/// modal case on the joint masses only (mass source `A`) and a spectrum case in X.
fn base() -> Value {
    json!({
        "version": 3,
        "materials": [{"id": "S", "E": E, "nu": 0.3}],
        "sections": [{"id": "R", "A": 0.01, "I22": I22, "I33": I33, "J": 1e-5}],
        "nodes": [{"id": "1"}, {"id": "2", "z": L}],
        "frames": [{"id": "C", "type": "frame", "nodes": ["1", "2"], "material": "S", "section": "R"}],
        "supports": [{"node": "1", "fix": "fixed"}],
        "masses": [{"node": "2", "ux": M, "uy": M}],
        "load_patterns": [{"id": "DEAD", "type": "dead", "node_loads": [{"node": "2", "fz": -P}]}],
        "load_cases": [
            {"id": "D", "loads": [{"pattern": "DEAD"}]},
            {"id": "LAT", "node_loads": [{"node": "2", "fx": 1, "fy": 2}]}
        ],
        "mass_sources": [
            {"id": "A", "elements": false},
            {"id": "B", "elements": false, "loads": [{"pattern": "DEAD"}]}
        ],
        "modal_cases": [{"id": "M1", "modes": 2}],
        "spectrum_functions": [{"id": "F", "points": [[0, 0.5], [1, 1.0], [10, 0.2]]}],
        "spectrum_cases": [{"id": "RS", "loads": [{"dir": "X", "function": "F", "scale": 9.80665}]}],
        "load_combinations": [{"id": "C", "type": "envelope", "items": [{"case": "LAT", "scale": 1}, {"case": "RS", "scale": 1}]}]
    })
}

fn read(v: &Value) -> Model {
    Model::from_json(&v.to_string()).unwrap()
}

fn bits<T: serde::Serialize>(v: &T) -> String {
    serde_json::to_string(v).unwrap()
}

fn periods(r: &osab_solver::Results, case: &str) -> Vec<f64> {
    let m = r.modal_cases().find(|m| m.id.0 == case).unwrap();
    let mut p: Vec<f64> = m.modes.iter().map(|md| md.period).collect();
    p.sort_by(f64::total_cmp);
    p
}

/// The two periods of the column with lateral mass `m`: 2 pi sqrt(m / (3 E I / L^3)), the stiffer axis first.
fn hand(m: f64) -> Vec<f64> {
    let t = |i: f64| 2.0 * std::f64::consts::PI * (m / (3.0 * E * i / L.powi(3))).sqrt();
    vec![t(I33), t(I22)]
}

fn close(a: &[f64], b: &[f64]) {
    for (x, y) in a.iter().zip(b) {
        assert!((x - y).abs() <= 1e-9 * y.abs(), "{a:?} against {b:?}");
    }
}

#[test]
fn a_second_modal_case_leaves_the_first_and_every_case_as_they_were() {
    let one = analyze(&read(&base())).unwrap();
    let mut two = base();
    two["modal_cases"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "M2", "modes": 2, "mass_source": "B"}));
    let two = analyze(&read(&two)).unwrap();
    assert_eq!(bits(&one.cases), bits(&two.cases));
    assert_eq!(bits(&one.modal), bits(&two.modal));
    assert_eq!(bits(&one.diaphragm_centers), bits(&two.diaphragm_centers));
    assert!(one.other_modal.is_empty());
    assert_eq!(two.other_modal.len(), 1);
    // Each modal case's periods follow its own mass: the joint masses, then with the dead load's weight P / g.
    close(&periods(&two, "M1"), &hand(M));
    close(&periods(&two, "M2"), &hand(M + P / 9.80665));
    // A result names its modal case.
    let m2 = two.mode_of(&Id("M2".into()), 1).unwrap();
    assert!(m2.period > 0.0);
    // Written as before when there is no other modal case.
    assert!(!bits(&one).contains("other_modal"));
    assert!(bits(&two).contains("\"other_modal\""));
}

#[test]
fn the_same_modal_case_twice_gives_the_same_modes() {
    let mut m = base();
    m["modal_cases"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "M2", "modes": 2, "mass_source": "A"}));
    let r = analyze(&read(&m)).unwrap();
    let first = r.modal.as_ref().unwrap();
    let second = &r.other_modal[0];
    assert_eq!(bits(&first.modes), bits(&second.modes));
    assert_eq!(bits(&first.masses), bits(&second.masses));
}

#[test]
fn a_spectrum_case_on_the_second_modal_case_equals_it_alone() {
    // M2 (mass source B) second, the spectrum case on it.
    let mut both = base();
    both["modal_cases"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "M2", "modes": 2, "mass_source": "B"}));
    both["spectrum_cases"][0]["modal"] = json!("M2");
    let both = analyze(&read(&both)).unwrap();
    // The model whose only modal case is M2, on mass source B as its default.
    let mut alone = base();
    alone["mass_sources"] = json!([{"id": "B", "elements": false, "loads": [{"pattern": "DEAD"}]}]);
    alone["modal_cases"] = json!([{"id": "M2", "modes": 2}]);
    let alone = analyze(&read(&alone)).unwrap();
    let rs = |r: &osab_solver::Results| bits(r.cases.iter().find(|c| c.id.0 == "RS").unwrap());
    assert_eq!(rs(&both), rs(&alone));
    assert_eq!(
        bits(&both.other_modal[0].modes),
        bits(&alone.modal.as_ref().unwrap().modes)
    );
    // The spectrum case moved with the mass: it differs from the same case on M1.
    let on_first = analyze(&read(&base())).unwrap();
    assert_ne!(rs(&both), rs(&on_first));
}

#[test]
fn spectrum_cases_on_two_modal_cases_keep_the_model_order() {
    let mut m = base();
    m["modal_cases"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "M2", "modes": 2, "mass_source": "B"}));
    let rs = m["spectrum_cases"][0].clone();
    let mut on2 = rs.clone();
    on2["id"] = json!("RS2");
    on2["modal"] = json!("M2");
    let mut again = rs.clone();
    again["id"] = json!("RS3");
    m["spectrum_cases"] = json!([rs, on2, again]);
    let r = analyze(&read(&m)).unwrap();
    let ids: Vec<&str> = r.cases.iter().map(|c| c.id.0.as_str()).collect();
    assert_eq!(ids, ["D", "LAT", "RS", "RS2", "RS3", "C", "C"]);
    let case = |id: &str| r.cases.iter().find(|c| c.id.0 == id).unwrap();
    // RS and RS3 are the same case on M1.
    let mut rs3 = case("RS3").clone();
    rs3.id = Id("RS".into());
    assert_eq!(bits(case("RS")), bits(&rs3));
}

#[test]
fn the_order_of_the_modal_cases_does_not_change_a_modal_case() {
    let mut ab = base();
    ab["modal_cases"] = json!([
        {"id": "M1", "modes": 2, "mass_source": "A"},
        {"id": "M2", "modes": 2, "mass_source": "B"}
    ]);
    let mut ba = base();
    // B first: the default source is still A (the first of the list), named by M1.
    ba["modal_cases"] = json!([
        {"id": "M2", "modes": 2, "mass_source": "A"},
        {"id": "M1", "modes": 2, "mass_source": "B"}
    ]);
    let ab = analyze(&read(&ab)).unwrap();
    let ba = analyze(&read(&ba)).unwrap();
    close(&periods(&ab, "M2"), &periods(&ba, "M1"));
    assert_eq!(
        bits(&ab.other_modal[0].modes),
        bits(&ba.other_modal[0].modes)
    );
}

#[test]
fn a_failed_modal_case_takes_only_its_spectrum_cases_with_it() {
    let mut m = base();
    m["modal_cases"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "M2", "modes": 2, "mass_source": "B"}));
    let mut on2 = m["spectrum_cases"][0].clone();
    on2["id"] = json!("RS2");
    on2["modal"] = json!("M2");
    m["spectrum_cases"].as_array_mut().unwrap().push(on2);
    let model = read(&m);
    let rest = osab_solver::without_modal(&model, &Id("M2".into()));
    let names: Vec<&str> = rest.not_run.iter().map(|id| id.0.as_str()).collect();
    assert_eq!(names, ["M2", "RS2"]);
    let r = analyze(&rest).unwrap();
    assert!(r.other_modal.is_empty());
    assert!(r.cases.iter().any(|c| c.id.0 == "RS"));
}

/// A modal case's modes as a replay is given them (every joint's six values, in the model's order).
fn states(m: &osab_solver::results::ModalResults) -> Vec<osab_solver::later::ModeState> {
    m.modes
        .iter()
        .map(|md| osab_solver::later::ModeState {
            period: md.period,
            eigenvalue: md.eigenvalue,
            participation: md.participation,
            static_mode: md.static_mode,
            shape: md.shape.iter().flat_map(|d| d.values.as_array()).collect(),
        })
        .collect()
}

#[test]
fn a_replay_makes_a_spectrum_case_on_the_second_modal_case_again() {
    let mut m = base();
    m["modal_cases"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "M2", "modes": 2, "mass_source": "B"}));
    m["spectrum_cases"][0]["modal"] = json!("M2");
    let model = read(&m);
    let run = analyze(&model).unwrap();
    let first = states(run.modal.as_ref().unwrap());
    let other = vec![(Id("M2".into()), states(&run.other_modal[0]))];
    let displacements = |id: &Id| {
        let c = run.cases.iter().find(|c| &c.id == id).unwrap();
        Ok(c.displacements
            .iter()
            .flat_map(|d| d.values.as_array())
            .collect())
    };
    let mut made = Vec::new();
    osab_solver::replay(
        &model,
        osab_solver::later::Replay {
            kind: osab_solver::later::Kind::Frames,
            state: run.run_state.as_ref(),
            modes: &first,
            other_modes: &other,
            torques: &run.torques,
            displacements: &displacements,
        },
        &mut |c| {
            made.push(c);
            Ok(())
        },
    )
    .unwrap();
    let rs = |cases: &[osab_solver::results::CaseResults]| {
        bits(&cases.iter().find(|c| c.id.0 == "RS").unwrap().frames)
    };
    assert_eq!(rs(&made), rs(&run.cases));
    // Without the second modal case's modes the replay says what it needs.
    let err = osab_solver::replay(
        &model,
        osab_solver::later::Replay {
            kind: osab_solver::later::Kind::Frames,
            state: run.run_state.as_ref(),
            modes: &first,
            other_modes: &[],
            torques: &run.torques,
            displacements: &displacements,
        },
        &mut |_| Ok(()),
    )
    .unwrap_err()
    .to_string();
    assert!(err.contains("modal case has no modes"), "{err}");
}

#[test]
fn a_first_modal_case_with_its_own_mass_source() {
    // M1 on source B (not the default A): its periods follow B, its spectrum case equals the model whose
    // default source is B; the load cases keep the default source's bits.
    let mut own = base();
    own["modal_cases"] = json!([{"id": "M1", "modes": 2, "mass_source": "B"}]);
    let own = analyze(&read(&own)).unwrap();
    close(&periods(&own, "M1"), &hand(M + P / 9.80665));
    let mut alone = base();
    alone["mass_sources"] = json!([{"id": "B", "elements": false, "loads": [{"pattern": "DEAD"}]}]);
    let alone = analyze(&read(&alone)).unwrap();
    let rs = |r: &osab_solver::Results| bits(r.cases.iter().find(|c| c.id.0 == "RS").unwrap());
    assert_eq!(rs(&own), rs(&alone));
    assert_eq!(
        bits(&own.modal.as_ref().unwrap().modes),
        bits(&alone.modal.as_ref().unwrap().modes)
    );
    let plain = analyze(&read(&base())).unwrap();
    for id in ["D", "LAT"] {
        let c = |r: &osab_solver::Results| bits(r.cases.iter().find(|c| c.id.0 == id).unwrap());
        assert_eq!(c(&own), c(&plain), "{id}");
    }
}
