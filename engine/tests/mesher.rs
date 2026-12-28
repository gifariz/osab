use std::cell::Cell;

use osab_engine::{run_each_with, Mesher, Session};
use osab_solver::later::Kind;
use osab_solver::results::{MeshInfo, Meshed};
use osab_solver::{Error, Model, RunOptions};

#[derive(Default)]
struct AnalysisModel(Cell<usize>);

impl Mesher for AnalysisModel {
    fn mesh(&self, model: &Model) -> Result<Meshed, Error> {
        self.0.set(self.0.get() + 1);
        Ok(Meshed {
            model: model.clone(),
            info: MeshInfo::default(),
            pieces: Vec::new(),
            offsets: Default::default(),
            parent: Default::default(),
            notes: Vec::new(),
            left_out: Vec::new(),
            hinge_links: Default::default(),
        })
    }
}

#[test]
fn an_analysis_model_runs_and_recovers_results_through_a_second_mesher() {
    let model = Model::from_json(include_str!(
        "../../tests/benchmarks/b05_portal_frame/model.json"
    ))
    .unwrap();
    let mesher = AnalysisModel::default();
    let mut cases = Vec::new();
    let mut run = run_each_with(
        &mesher,
        &model,
        None,
        &RunOptions::from_setters(),
        &mut |case| {
            cases.push(case);
            Ok(())
        },
    )
    .unwrap();
    run.cases = cases;
    assert_eq!(mesher.0.get(), 1);
    assert_eq!(
        run.to_json(),
        osab_solver::analyze(&model).unwrap().to_json()
    );

    Session::with_mesher(&mesher, &model, run.run_state.as_ref(), &mut |session| {
        for case in &run.cases {
            let u: Vec<_> = case
                .displacements
                .iter()
                .flat_map(|d| d.values.as_array())
                .collect();
            let recovered = session.derive(&case.id, Kind::Frames, &u)?;
            assert_eq!(
                serde_json::to_string(&recovered.frames).unwrap(),
                serde_json::to_string(&case.frames).unwrap()
            );
        }
        Ok(())
    })
    .unwrap();
    assert_eq!(mesher.0.get(), 2);
}
