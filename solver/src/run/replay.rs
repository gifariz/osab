//! Replay of the case loops from the state and displacements saved by the run.

use super::plan::replay_plan;
use super::setup::Setup;
use super::{case_results, require_linear_cases, CaseState};
use crate::cases::Displacements;
use crate::dof::NDF;
use crate::later::{Replay, RunState};
use crate::model::{Id, Model};
use crate::prepare::prepare;
use crate::recovery::Recover;
use crate::results::{CaseResults, ModalResults, NodeValues};
use crate::timing::Clock;
use crate::Error;

/// Makes one kind of results of every case again from what the run stored (see [`crate::later::Replay`]),
/// handing each case on to `out` in the run's order: load cases, spectrum cases and combinations alike.
pub fn replay(
    model: &Model,
    replay: Replay,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<(), Error> {
    require_linear_cases(model)?;
    let options = crate::RunOptions::from_setters();
    let mut clock = Clock::new();
    let (prepared, mut notes) = prepare(model)?;
    let model = &prepared;
    let mut setup = Setup::build(model, &mut notes, &mut clock, &options, Some(&replay))?;
    let plan = replay_plan(&options);
    setup.structure.resources.factor_cap = crate::Setting::Value(plan.threads);
    let _legacy_limits = options.expose_limits(setup.structure.resources);
    let mut mass_springs = vec![[0.0f64; NDF]; setup.n_nodes];
    let run_state = RunState::default();
    setup.structure.restore(
        &mut setup.stiffness,
        replay.state,
        &mut mass_springs,
        setup.n_nodes,
    )?;
    let recover = Recover::new(&setup.structure, &setup.at_run, &mass_springs, &mut notes);
    let modal = (!replay.modes.is_empty()).then(|| ModalResults {
        id: model
            .modal
            .as_ref()
            .map_or_else(|| Id("MODAL".into()), |mc| mc.id.clone()),
        modes: replay
            .modes
            .iter()
            .enumerate()
            .map(|(i, md)| crate::results::Mode {
                mode: i + 1,
                period: md.period,
                frequency: 0.0,
                circular_frequency: 0.0,
                eigenvalue: md.eigenvalue,
                participation: md.participation,
                mass_ratio: [0.0; 6],
                sum_mass_ratio: [0.0; 6],
                shape: (0..setup.n_nodes)
                    .map(|n| NodeValues {
                        node: model.nodes[n].id.clone(),
                        values: <[f64; 6]>::try_from(&md.shape[n * NDF..n * NDF + NDF])
                            .expect("6 values")
                            .into(),
                    })
                    .collect(),
                diaphragm_cm: Vec::new(),
                static_mode: md.static_mode,
            })
            .collect(),
        masses: Vec::new(),
        free_mass: [0.0; 6],
        centre_of_mass: [0.0; 3],
        load_participation: Vec::new(),
    });
    case_results(
        &setup,
        &recover,
        CaseState {
            displacements: Displacements::Stored(&replay),
            instabilities: Vec::new(),
            diaphragm_centers: Vec::new(),
            modal,
            run_state,
        },
        &plan,
        &options,
        &mut None,
        notes,
        &mut clock,
        out,
    )
    .map(|_| ())
}
