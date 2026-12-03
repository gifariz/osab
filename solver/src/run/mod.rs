//! A run: the steps of an analysis, from the model to the results of every case.
//!
//! ```text
//! analyze / analyze_each / analyze_with
//!   analyze_run
//!     prepare        the model as a run analyses it (fitted loads, checks, patterns, orientation)
//!     Setup::build   the structure (joints, elements, equations) and its stiffness, the cases to run,
//!                    the stations
//!     solve_setup    the memory plan; the stiffness factorized; P-Delta; the centres of the diaphragms;
//!                    the modal case
//!       case_results the response spectrum cases, then the load cases and combinations, a batch at a
//!                    time, each case handed on as soon as it is known
//! ```
//!
//! `case_results` is shared with the replay (`replay.rs`), which makes results again from stored
//! displacements instead of solving. Results worked out later, kind by kind, use the run's set-up without a
//! solve (`context.rs`); `estimate.rs` gives the memory a run needs before it starts.

pub(crate) mod context;
pub(crate) mod estimate;
pub mod memory;
pub mod options;
pub(crate) mod plan;
pub(crate) mod replay;
pub(crate) mod setup;
#[cfg(test)]
mod tests;

use crate::cases::rigidity::centres_of_rigidity;
use crate::cases::{modal, pdelta, Cases, Displacements};
use crate::combine;
use crate::dof::NDF;
use crate::elements::Props;
use crate::later::RunState;
use crate::memory::Plan;
use crate::model::{Id, LoadCase, Model, PDeltaMethod};
use crate::prepare::prepare;
use crate::recovery::{Recover, RecoveryPlan};
use crate::results::{CaseResults, DiaphragmCentre, Instability, ModalResults, Results};
use crate::timing::Clock;
use crate::Error;
use plan::memory_plan;
use setup::Setup;

/// Gives a result the id and step it is shown with (`crate::model::shown_id`); false for a combination made
/// only to work others out.
pub(crate) fn shown_as(case: &mut CaseResults) -> bool {
    match crate::model::shown_id(&case.id) {
        None => false,
        Some((id, step)) => {
            case.id = id;
            if let Some(number) = step {
                case.step = Some(crate::results::Step::Number(number));
            }
            true
        }
    }
}

/// Analyses a model (an analysis model: frames, areas and links as elements, no meshing) and returns
/// the results of every case. Cracked load cases need the engine's run (`osab_engine`).
pub fn analyze(model: &Model) -> Result<Results, Error> {
    let mut cases = Vec::new();
    let mut results = analyze_each(model, &mut |case| {
        cases.push(case);
        Ok(())
    })?;
    results.cases = cases;
    Ok(results)
}

/// [`analyze`] handing each case's results to `out` as soon as they are known, in the same order, and
/// returning the rest (`cases` empty). A combination with a maximum and a minimum is worked out at its
/// turn from a store of its parts' values, in memory as far as the free memory allows and in a
/// temporary file beyond it (see [`combine::Order`]), so a model with many load cases and combinations
/// needs the memory of a few results.
///
/// A modal case that fails (no convergence, modes proven missing) does not take the other cases with
/// it: the analysis is made again without it, and without the response spectrum cases and the
/// combinations that need it; the results name it in `failed` and in a message.
pub fn analyze_each(
    model: &Model,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, Error> {
    analyze_with(model, &crate::RunOptions::from_setters(), out)
}

/// [`analyze_each`] with its own run options (threads, memory, the kinds of results worked out at the run).
pub fn analyze_with(
    model: &Model,
    options: &crate::RunOptions,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, Error> {
    require_linear_cases(model)?;
    let mut modal_failed = None;
    let first = analyze_run(model, options, out, &mut modal_failed);
    // A failed modal case: run again without it. The modal case comes before any case is handed on, so
    // nothing has reached `out` yet.
    let (Err(error), Some(case)) = (&first, modal_failed) else {
        return first;
    };
    let reason = match error {
        Error::Invalid(msg) => msg.clone(),
        other => other.to_string(),
    };
    let rest = without_modal(model, &case);
    // Nothing else to analyse (or the rest fails too): the modal case's own error stands.
    let Ok(mut results) = analyze_run(&rest, options, out, &mut None) else {
        return first;
    };
    results.notes.insert(
        0,
        format!(
            "Warning: {reason}. It has no results; the other cases were analysed without it (response \
             spectrum cases and the combinations that need it are left out, see below)"
        ),
    );
    results
        .failed
        .push(crate::results::FailedCase { case, reason });
    Ok(results)
}

/// Stops a linear run given a cracked case it would solve with the others (see
/// [`cracked_case_in_linear_run`]): cracked cases are solved by the engine's cracked-floor run.
pub(crate) fn require_linear_cases(model: &Model) -> Result<(), Error> {
    if let Some(case) = cracked_case_in_linear_run(model) {
        return Err(Error::Invalid(format!(
            "load case {}: cracked floor analysis requires the engine's run step",
            case.id
        )));
    }
    Ok(())
}

/// The first cracked load case a linear run of `model` would solve with its other cases: one that runs and is
/// not solved apart. Unlike [`Model::runs_a_cracked_case`], cases solved apart (`run_apart`, where the
/// engine's cracked-floor run puts each cracked case it solves itself) do not count.
fn cracked_case_in_linear_run(model: &Model) -> Option<&LoadCase> {
    model.load_cases.iter().find(|case| {
        case.cracked.is_some()
            && !model.not_run.contains(&case.id)
            && !model.run_apart.contains(&case.id)
    })
}

/// The model a run goes on with after its modal case `case` failed (see [`analyze_each`]): that case and
/// the response spectrum cases set not to run, which also leaves out the combinations that need them.
/// Results worked out later from such a run's results are worked out on this model.
pub fn without_modal(model: &Model, case: &Id) -> Model {
    let mut rest = model.clone();
    let spectrum: Vec<Id> = rest.spectrum_cases.iter().map(|c| c.id.clone()).collect();
    for id in std::iter::once(case.clone()).chain(spectrum) {
        if !rest.not_run.contains(&id) {
            rest.not_run.push(id);
        }
    }
    rest
}

/// One attempt at a run (see [`analyze_with`]): the model prepared, the set-up built, then solved.
/// `modal_failed` is set to the modal case's name when the error returned is that case's failure.
fn analyze_run(
    model: &Model,
    options: &crate::RunOptions,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
    modal_failed: &mut Option<Id>,
) -> Result<Results, Error> {
    let mut clock = Clock::new();
    let (prepared, mut notes) = prepare(model)?;
    let model = &prepared;
    let mut setup = Setup::build(model, &mut notes, &mut clock, options, None)?;
    solve_setup(
        &mut setup,
        options,
        out,
        modal_failed,
        notes,
        &mut clock,
        None,
    )
}

/// Solves a built set-up: factorization, P-Delta, the modal case, then every case's results handed to `out`.
///
/// `recovery` is the recovery plan a reanalysis keeps between solves (see [`Recover::reusing`]): `None` for an
/// ordinary run (the plan is made and dropped here); `Some(slot)` for a reanalysis, where an empty slot means
/// the plan is made here, a filled one that the kept plan is used. After the cases, whatever their result, the
/// plan used is put back in the slot for the next solve.
pub(crate) fn solve_setup(
    setup: &mut Setup<'_>,
    options: &crate::RunOptions,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
    modal_failed: &mut Option<Id>,
    mut notes: Vec<String>,
    clock: &mut Clock,
    mut recovery: Option<&mut Option<RecoveryPlan>>,
) -> Result<Results, Error> {
    let model = setup.structure.model;
    let (estimate, plan_note) = memory_plan(model, &setup.structure, options, &setup.points)?;
    let plan = estimate.plan;
    // The factorizations use the plan's threads; the results do not depend on them.
    setup.structure.resources.factor_cap = crate::Setting::Value(plan.threads);
    // While this guard lives, solver calls made inside the run that take no options (the case callbacks')
    // read the run's resource limits; only for options made by `RunOptions::from_setters`.
    let _legacy_limits = options.expose_limits(setup.structure.resources);
    if let Some(note) = plan_note {
        notes.push(note);
    }
    // P-Delta from the mass: negative springs at the joints with mass (set below).
    let mut mass_springs = vec![[0.0f64; NDF]; setup.n_nodes];
    // What results worked out later need from the run's factorizations and solves (see `crate::later`).
    let mut run_state = crate::later::RunState::default();
    let (factor, instabilities, diaphragm_centers, modal) = {
        let structure = &mut setup.structure;
        let mut system = setup
            .stiffness
            .factorize(structure, &mut run_state, &mut notes, clock)?;
        // With P-Delta from loads the centres of rigidity come from the first-order stiffness, before
        // P-Delta changes it; otherwise from the final stiffness, below.
        let mut rigidity = (structure.pd_method == PDeltaMethod::Loads)
            .then(|| centres_of_rigidity(structure, setup.n_nodes, &system.factor));
        pdelta::run(
            structure,
            &mut setup.stiffness,
            &mut system,
            setup.n_nodes,
            setup.inactive,
            &mut mass_springs,
            &mut run_state,
            &mut notes,
            clock,
        )?;
        let instabilities = system.instabilities(structure, &mut notes);
        let rigidity = rigidity
            .take()
            .unwrap_or_else(|| centres_of_rigidity(structure, setup.n_nodes, &system.factor));
        let diaphragm_centers =
            crate::diaphragm::centres(model, &structure.groups, &structure.masses, &rigidity);
        clock.lap("analysis: diaphragm centres");
        let modal = modal::run(
            structure,
            &mut system,
            setup.inactive,
            modal_failed,
            &mut notes,
            clock,
        )?;
        (system.factor, instabilities, diaphragm_centers, modal)
    };
    // A batch of cases at a time: their loads, one solve for all of them, then each case's forces,
    // handed on in order (combinations with a maximum and a minimum once their parts are known).
    let recover = Recover::reusing(
        &setup.structure,
        &setup.at_run,
        &mass_springs,
        &mut notes,
        recovery.as_deref_mut(),
    );
    let result = case_results(
        setup,
        &recover,
        CaseState {
            displacements: Displacements::Solve(&factor),
            instabilities,
            diaphragm_centers,
            modal,
            run_state,
        },
        &plan,
        options,
        modal_failed,
        notes,
        clock,
        out,
    );
    if let Some(recovery) = recovery {
        *recovery = Some(recover.plan);
    }
    result
}

/// What [`case_results`] starts from: how the cases get their displacements and what the run worked out
/// before the cases.
struct CaseState<'a> {
    /// Solved with the factorized stiffness, or read from a replay's stored values.
    displacements: Displacements<'a>,
    /// The joints and directions the factorization found without stiffness.
    instabilities: Vec<Instability>,
    /// The diaphragms' centres of mass and of rigidity.
    diaphragm_centers: Vec<DiaphragmCentre>,
    /// The modal case's results, if the model has one.
    modal: Option<ModalResults>,
    /// What results worked out later need from the run (see `crate::later`).
    run_state: RunState,
}

/// The results of every case, handed to `out` one by one, and the rest of the run's results. The response
/// spectrum cases come first, then the load cases and combinations. A fresh solve and a replay both come
/// through here, so they hand the cases on in the same order.
#[allow(clippy::too_many_arguments)]
fn case_results(
    setup: &Setup,
    recover: &Recover,
    state: CaseState<'_>,
    plan: &Plan,
    options: &crate::RunOptions,
    modal_failed: &mut Option<Id>,
    mut notes: Vec<String>,
    clock: &mut Clock,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, Error> {
    let structure = &setup.structure;
    let model = structure.model;
    let CaseState {
        displacements,
        instabilities,
        diaphragm_centers,
        modal,
        mut run_state,
    } = state;
    // Results are handed on under the ids they are shown with: a step of a multi-step case or combination
    // as its id and step number; a combination made only to work others out is not handed on.
    let mut shown = |mut case: CaseResults| -> Result<(), Error> {
        if shown_as(&mut case) {
            out(case)
        } else {
            Ok(())
        }
    };
    // Each mode's motion at the diaphragms' centres of mass (its shape, signed).
    let modal = modal.map(|mut modal| {
        for mode in &mut modal.modes {
            let shape: Vec<f64> = mode
                .shape
                .iter()
                .flat_map(|joint| joint.values.as_array())
                .collect();
            mode.diaphragm_cm = structure.cm_plan.motion(model, &shape);
        }
        modal
    });
    // Per spectrum case with an eccentricity: the displacements under its torques (for results worked out
    // later).
    let mut torques: Vec<(Id, Vec<f64>)> = Vec::new();
    let props: Vec<Props> = structure.frames.iter().map(|e| e.props.clone()).collect();
    let order = combine::Order::with_memory(
        model,
        &props,
        &setup.points,
        plan.part_allowance,
        &options.memory,
    );
    let mut cases = Cases {
        displacements,
        recover,
        n_nodes: setup.n_nodes,
        inactive: setup.inactive,
        order,
        out: &mut shown,
        notes: &mut notes,
        clock,
    };
    cases.spectrum(modal.as_ref(), modal_failed, &mut torques)?;
    cases.linear(&setup.linear, &modal, &mut run_state, plan)?;
    assert!(cases.order.done(), "every case and combination handed on");
    // The piers' and spandrels' cut sections, when the model has any.
    let (pier_sections, spandrel_sections) = recover
        .plan
        .piers
        .as_ref()
        .map(|piers| piers.sections())
        .unwrap_or_default();
    Ok(Results {
        title: model.title.clone(),
        units: model.units.clone(),
        notes,
        instabilities,
        failed: Vec::new(),
        cases: Vec::new(),
        mesh: None,
        modal,
        diaphragm_centers,
        pier_sections,
        spandrel_sections,
        slab_design: Vec::new(),
        beam_design: Vec::new(),
        // Kept only when results worked out later need something from the run.
        run_state: (!run_state.u.is_empty()
            || !run_state.plated.is_empty()
            || !run_state.modes.is_empty())
        .then_some(run_state),
        torques,
    })
}
