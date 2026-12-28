//! Replay of the case loops from the state and displacements saved by the run.

use super::plan::replay_plan;
use super::setup::Setup;
use super::{case_results, require_linear_cases, CaseState};
use crate::cases::modal::OtherModal;
use crate::cases::Displacements;
use crate::dof::NDF;
use crate::later::{ModeState, Replay, RunState};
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
    super::require_built_case_set(model)?;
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
        &mut setup.first_order,
        setup.n_nodes,
    )?;
    let recover = Recover::new(&setup.structure, &setup.at_run, &mass_springs, &mut notes);
    let first = (!replay.modes.is_empty()).then(|| {
        let (id, (masses, cm_plan)) = match model.first_modal() {
            Some(mc) => (mc.id.clone(), OtherModal::own_mass(&setup.structure, mc)),
            None => (Id("MODAL".into()), (None, None)),
        };
        OtherModal {
            results: Some(from_states(model, id.clone(), replay.modes, setup.n_nodes)),
            id,
            masses,
            cm_plan,
        }
    });
    // The other modal cases whose modes were stored, with their own masses as the run made them.
    let other_modal = model
        .modal_cases()
        .iter()
        .skip(1)
        .filter_map(|mc| {
            let (_, states) = replay.other_modes.iter().find(|(id, _)| id == &mc.id)?;
            let (masses, cm_plan) = OtherModal::own_mass(&setup.structure, mc);
            Some(OtherModal {
                id: mc.id.clone(),
                results: Some(from_states(model, mc.id.clone(), states, setup.n_nodes)),
                masses,
                cm_plan,
            })
        })
        .collect();
    case_results(
        &setup,
        &recover,
        CaseState {
            displacements: Displacements::Stored(&replay),
            mended: Vec::new(),
            instabilities: Vec::new(),
            diaphragm_centers: Vec::new(),
            first,
            other_modal,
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

/// A modal case's results as the replay needs them, from its stored modes.
fn from_states(model: &Model, id: Id, states: &[ModeState], n_nodes: usize) -> ModalResults {
    ModalResults {
        id,
        modes: states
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
                shape: (0..n_nodes)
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
    }
}
