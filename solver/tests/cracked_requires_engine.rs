use osab_solver::later::{Kind, Replay};
use osab_solver::model::cracking::CrackedCase;
use osab_solver::{analyze, analyze_with, replay, Model, RunOptions};

#[test]
fn active_cracked_cases_require_the_engine() {
    let mut model = Model::from_json(include_str!(
        "../../tests/benchmarks/b05_portal_frame/model.json"
    ))
    .unwrap();
    model.load_cases[0].cracked = Some(CrackedCase::default());
    let message =
        "invalid model: load case DEAD: cracked floor analysis requires the engine's run step";
    assert_eq!(analyze(&model).unwrap_err().to_string(), message);
    let mut out = |_| panic!("a refused run must produce no case results");
    assert_eq!(
        analyze_with(&model, &RunOptions::from_setters(), &mut out)
            .unwrap_err()
            .to_string(),
        message
    );
    let data = Replay {
        kind: Kind::Frames,
        state: None,
        modes: &[],
        other_modes: &[],
        torques: &[],
        displacements: &|_| panic!("a refused replay must not read displacements"),
    };
    assert_eq!(
        replay(&model, data, &mut out).unwrap_err().to_string(),
        message
    );

    model.not_run.push(model.load_cases[0].id.clone());
    let results = analyze(&model).unwrap();
    assert_eq!(results.cases.len(), 1);
    assert_eq!(results.cases[0].id.0, "WIND");
}
