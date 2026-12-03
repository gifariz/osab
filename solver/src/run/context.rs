//! Results worked out later (see `crate::later`): the run's set-up serves requests for one kind of results of a
//! load case or one-valued combination from its displacements; nothing is factorized or solved.

use std::collections::HashMap;

use super::plan::replay_plan;
use super::setup::Setup;
use super::shown_as;
use crate::dof::NDF;
use crate::loads::{case_loads, LoadContext};
use crate::model::{Id, Model};
use crate::prepare::prepare;
use crate::recovery::Recover;
use crate::results::CaseResults;
use crate::timing::Clock;
use crate::Error;

/// Works out results of a model's cases after its run, from their displacements (see [`crate::later`]):
/// the run's set-up is made (no factorization, no solve) and `session` is called with the function that
/// works a kind of a case out. `state` is the run's [`crate::results::Results::run_state`] (needed with P-Delta from
/// loads, and where the run plated floors after its factorization).
pub fn with_results_context(
    model: &Model,
    state: Option<&crate::later::RunState>,
    session: &mut dyn FnMut(&crate::later::Derive) -> Result<(), Error>,
) -> Result<(), Error> {
    let options = crate::RunOptions::from_setters();
    let mut clock = Clock::new();
    let (prepared, mut notes) = prepare(model)?;
    let model = &prepared;
    let mut setup = Setup::build(model, &mut notes, &mut clock, &options, None)?;
    let plan = replay_plan(&options);
    setup.structure.resources.factor_cap = crate::Setting::Value(plan.threads);
    let _legacy_limits = options.expose_limits(setup.structure.resources);
    let mut mass_springs = vec![[0.0f64; NDF]; setup.n_nodes];
    setup.structure.restore(
        &mut setup.stiffness,
        state,
        &mut mass_springs,
        setup.n_nodes,
    )?;
    let structure = &setup.structure;
    let recover = Recover::new(structure, &setup.at_run, &mass_springs, &mut notes);
    let n_nodes = model.nodes.len();
    let inactive = model.dimension.inactive();
    let floor = |g: &crate::diaphragm::Level, p: (f64, f64)| {
        structure.floors.at(model, &structure.groups, g, p)
    };
    let run_modes = state.map_or(&[][..], |s| &s.modes[..]);
    let replay_periods: Vec<(f64, [f64; 6])> = run_modes
        .iter()
        .filter(|md| !md.static_mode)
        .map(|md| (md.period, md.participation))
        .collect();
    // A flexible building's wind needs the modes' shapes (only then made).
    let replay_modes: Vec<crate::wind::DynMode> = if crate::wind::needs_modes(model) {
        run_modes
            .iter()
            .filter(|md| !md.static_mode && md.period > 0.0)
            .map(|md| crate::wind::DynMode {
                frequency: 1.0 / md.period,
                participation: md.participation,
                shape: md.shape.chunks(6).map(|u| [u[0], u[1]]).collect(),
            })
            .collect()
    } else {
        Vec::new()
    };
    let cx = LoadContext {
        model,
        elems: &structure.frames,
        shells: &structure.shells,
        node_index: &structure.node_index,
        element_index: &structure.element_index,
        area_index: &structure.area_index,
        inactive,
        ties: &structure.ties,
        map: &structure.map,
        auto_restrained: &structure.restraints.auto_restrained,
        groups: &structure.groups,
        masses: &structure.masses,
        attached: &structure.attached,
        floor: &floor,
        periods: &replay_periods,
        // Given whenever a wind load needs them, also when there are none (its note then says so).
        modes: crate::wind::needs_modes(model).then_some(&replay_modes[..]),
    };
    let linear_index: HashMap<&Id, usize> = setup
        .linear
        .iter()
        .enumerate()
        .map(|(i, (c, _))| (&c.id, i))
        .collect();
    let derive = |id: &Id, kind: crate::later::Kind, u: &[f64]| -> Result<CaseResults, Error> {
        let Some(&i) = linear_index.get(id) else {
            return Err(Error::Invalid(format!(
                "{id}: not a load case or a combination with one value"
            )));
        };
        if u.len() != n_nodes * NDF {
            return Err(Error::Invalid(format!(
                "{id}: {} displacements given, the model has {}",
                u.len(),
                n_nodes * NDF
            )));
        }
        let (case, combination) = &setup.linear[i];
        let (l, _) = case_loads(&cx, case, *combination, &mut Vec::new())?;
        Ok(recover.kind(l, u, kind))
    };
    let derive_shown = |id: &Id, kind: crate::later::Kind, u: &[f64]| {
        derive(id, kind, u).map(|mut c| {
            shown_as(&mut c);
            c
        })
    };
    session(&derive_shown)
}
