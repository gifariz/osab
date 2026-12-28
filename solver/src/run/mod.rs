//! A run: the steps of an analysis, from the model to the results of every case.
//!
//! ```text
//! analyze / analyze_each / analyze_with
//!   analyze_run
//!     prepare        the model as a run analyses it (fitted loads, checks, patterns, orientation)
//!     Setup::build   the structure (joints, elements, equations) and its stiffness, the cases to run,
//!                    the stations
//!     solve_setup    the memory plan; the stiffness factorized; P-Delta (from loads: its load solved by
//!                    the nonlinear loop, then the stiffness at its end factorized for every case); the
//!                    centres of the diaphragms; the modal case
//!       case_results the response spectrum cases, then the load cases and combinations, a batch at a
//!                    time, each case handed on as soon as it is known
//! ```
//!
//! `case_results` is shared with the replay (`replay.rs`), which makes results again from stored
//! displacements instead of solving. Results worked out later, kind by kind, use the run's set-up without a
//! solve (`context.rs`); `estimate.rs` gives the memory a run needs before it starts.

pub(crate) mod case_log;
pub(crate) mod context;
pub(crate) mod estimate;
pub(crate) mod history_together;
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
use crate::model::{Id, LoadCase, ModalCase, Model, PDeltaMethod};
use crate::prepare::prepare;
use crate::recovery::{Recover, RecoveryPlan};
use crate::results::{CaseResults, DiaphragmCentre, Instability, Results};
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
///
/// The cases this version does not analyse ([`not_analysed`]) are left out with the combinations that use
/// them, and named in `failed`; the other cases run.
pub fn analyze_with(
    model: &Model,
    options: &crate::RunOptions,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, Error> {
    leaving_out_not_analysed(model, |m| analyze_linear(m, options, out))
}

/// The cases a run of this version does not analyse yet, with why, in the model's order (none in this version:
/// every case of a valid model is analysed). Cases set not to run are not listed.
pub fn not_analysed(_model: &Model) -> Vec<crate::results::FailedCase> {
    Vec::new()
}

/// Runs `run` on the model with the cases this version does not analyse ([`not_analysed`]) set not to run
/// (so the combinations that use them are left out too), then names those cases in `failed` and in a
/// warning. A model with none runs as it is.
pub fn leaving_out_not_analysed(
    model: &Model,
    run: impl FnOnce(&Model) -> Result<Results, Error>,
) -> Result<Results, Error> {
    let left = not_analysed(model);
    if left.is_empty() {
        return run(model);
    }
    let mut rest = model.clone();
    rest.not_run.extend(left.iter().map(|f| f.case.clone()));
    let ids: Vec<String> = left.iter().map(|f| f.case.to_string()).collect();
    // Nothing else to run: say why rather than that every case is set not to run.
    if rest.validate().is_ok() && rest.for_run().is_err() {
        return Err(Error::Invalid(format!(
            "load case {}: {}; the model has no other case to run",
            left[0].case, left[0].reason
        )));
    }
    let mut results = run(&rest)?;
    results.notes.insert(
        0,
        format!(
            "Warning: cases not analysed in this version (cases on a nonlinear case's stiffness): {}. \
             They have no results; the other cases were \
             analysed without them (the combinations that use them are left out, see below)",
            ids.join(", ")
        ),
    );
    results.failed.extend(left);
    Ok(results)
}

/// [`analyze_with`] for a model whose cases this version analyses (a failed modal case is still handled
/// here).
fn analyze_linear(
    model: &Model,
    options: &crate::RunOptions,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, Error> {
    require_linear_cases(model)?;
    require_built_case_set(model)?;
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

/// Stops a run given a field of the case set the run does not analyse yet: a
/// first modal case on a nonlinear case's end tangent when a load needs periods (they come from the first
/// modal case before any load case runs), a spectrum case on a modal case on an end tangent.
pub(crate) fn require_built_case_set(model: &Model) -> Result<(), Error> {
    let periods = crate::wind::needs_modes(model) || crate::seismic::needs_modes(model);
    let what = if let Some(mc) = model
        .first_modal()
        .filter(|mc| mc.stiffness_from.is_some() && periods)
    {
        Some(format!(
            "modal case {}: a first modal case on a nonlinear case's end tangent while a load needs periods \
             from the modes (put a modal case on the model's stiffness first)",
            mc.id
        ))
    } else {
        model
            .spectrum_cases
            .iter()
            .find(|c| {
                model.modal_of(c).is_some_and(|mc| {
                    mc.stiffness_from
                        .as_ref()
                        .is_some_and(|id| !model.is_cracked(id))
                })
            })
            .map(|c| {
                format!(
                    "spectrum case {}: a spectrum case on a modal case on a nonlinear case's end tangent",
                    c.id
                )
            })
            .or_else(|| {
                model
                    .history_cases
                    .iter()
                    .find(|c| {
                        c.kind == crate::model::history::HistoryType::Modal
                            && c.uses_modal()
                            && match &c.modal {
                                Some(id) => model.modal_case(id),
                                None => model.first_modal(),
                            }
                            .is_some_and(|mc| mc.stiffness_from.is_some())
                    })
                    .map(|c| {
                        format!(
                            "history case {}: a history case on a modal case on a nonlinear case's end tangent",
                            c.id
                        )
                    })
            })
    };
    match what {
        Some(what) => Err(Error::Invalid(format!(
            "{what} is not analysed in this version yet"
        ))),
        None => Ok(()),
    }
}

/// The first cracked load case a linear run of `model` would solve with its other cases: one that runs and is
/// not solved apart. Unlike [`Model::runs_a_cracked_case`], cases solved apart (`run_apart`, where the
/// engine's cracked-floor run puts each cracked case it solves itself) do not count.
fn cracked_case_in_linear_run(model: &Model) -> Option<&LoadCase> {
    let named = model.named_by_running();
    model.load_cases.iter().find(|case| {
        case.cracked.is_some()
            && (!model.not_run.contains(&case.id) || named.contains(&case.id))
            && !model.run_apart.contains(&case.id)
    })
}

/// The model a run went on with after `case` failed (a name in the results' `failed`): after the modal case
/// failed, [`without_modal`]; any other case (one this version does not analyse, see [`not_analysed`]) set
/// not to run. Results worked out later from such a run's results are worked out on this model.
pub fn without_failed(model: &Model, case: &Id) -> Model {
    if model.is_modal(case) {
        return without_modal(model, case);
    }
    let mut rest = model.clone();
    if !rest.not_run.contains(case) {
        rest.not_run.push(case.clone());
    }
    rest
}

/// The model a run goes on with after its modal case `case` failed (see [`analyze_each`]): that case and
/// the response spectrum cases on it set not to run, which also leaves out the combinations that need them.
/// Results worked out later from such a run's results are worked out on this model.
pub fn without_modal(model: &Model, case: &Id) -> Model {
    let mut rest = model.clone();
    let spectrum: Vec<Id> = rest
        .spectrum_cases
        .iter()
        .filter(|c| rest.modal_of(c).is_some_and(|mc| &mc.id == case))
        .map(|c| c.id.clone())
        .collect();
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
    let (estimate, plan_note) = memory_plan(model, &setup.structure, options)?;
    let log = setup.structure.log.clone();
    log.header(&setup.structure, &estimate);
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
    let (factor, mended, instabilities, diaphragm_centers, first, other_modal) = {
        let structure = &mut setup.structure;
        let mut system = setup
            .stiffness
            .factorize(structure, &mut run_state, &mut notes, clock)?;
        log.phase(|| "the stiffness factorized".into());
        log.factor(structure, "the stiffness", &system.factor, system.mended());
        // With P-Delta from loads the centres of rigidity come from the first-order stiffness, before
        // P-Delta changes it; otherwise from the final stiffness, below.
        let mut rigidity = (structure.pd_method == PDeltaMethod::Loads)
            .then(|| centres_of_rigidity(structure, setup.n_nodes, &system.factor));
        // Unstressed modal cases under P-Delta from loads: on this first-order factor, before P-Delta replaces
        // it. P-Delta from the mass stays in an unstressed case.
        let p_delta = structure.pd_method == PDeltaMethod::Loads;
        let early = |mc: &ModalCase| p_delta && !mc.stiffness.is_model();
        let early_runs = if model.modal_cases().iter().any(early) {
            modal::run_selected(
                structure,
                &mut system,
                setup.inactive,
                &early,
                modal_failed,
                &mut notes,
                clock,
            )?
        } else {
            Vec::new()
        };
        pdelta::run(
            structure,
            &mut setup.stiffness,
            &mut system,
            setup.n_nodes,
            setup.inactive,
            &mut mass_springs,
            &mut setup.first_order,
            &mut run_state,
            &mut notes,
            clock,
        )?;
        if structure.pd_method != PDeltaMethod::None {
            log.phase(|| "P-Delta".into());
            log.factor(
                structure,
                "the stiffness with P-Delta",
                &system.factor,
                system.mended(),
            );
        }
        let instabilities = system.instabilities(structure, &mut notes);
        let rigidity = rigidity
            .take()
            .unwrap_or_else(|| centres_of_rigidity(structure, setup.n_nodes, &system.factor));
        let diaphragm_centers =
            crate::diaphragm::centres(model, &structure.groups, &structure.masses, &rigidity);
        clock.lap("analysis: diaphragm centres");
        // The modal cases on the model's stiffness, on the same factor.
        let late_runs = modal::run_selected(
            structure,
            &mut system,
            setup.inactive,
            // Those on an end tangent run after the load cases.
            &|mc| !early(mc) && mc.stiffness_from.is_none(),
            modal_failed,
            &mut notes,
            clock,
        )?;
        if !model.modal_cases().is_empty() {
            log.phase(|| "modal cases".into());
        }
        let mut other_modal = early_runs;
        other_modal.extend(late_runs);
        let at = |id: &Id| model.modal_cases().iter().position(|mc| &mc.id == id);
        other_modal.sort_by_key(|o| at(&o.id));
        // The first (default) modal case apart from the others.
        let first = match other_modal.first() {
            Some(o) if model.first_modal().is_some_and(|mc| mc.id == o.id) => {
                Some(other_modal.remove(0))
            }
            _ => None,
        };
        let mended = system.mended_equations();
        (
            system.factor,
            mended,
            instabilities,
            diaphragm_centers,
            first,
            other_modal,
        )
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
    // Each case's line in the log once its last results have been handed on.
    let mut lines = case_log::CaseLines::default();
    let mut logged = |case: CaseResults| -> Result<(), Error> {
        lines.take(&log, model, &case);
        out(case)
    };
    let result = case_results(
        setup,
        &recover,
        CaseState {
            displacements: Displacements::Solve(&factor),
            mended,
            instabilities,
            diaphragm_centers,
            first,
            other_modal,
            run_state,
        },
        &plan,
        options,
        modal_failed,
        notes,
        clock,
        &mut logged,
    );
    lines.end(&log, model);
    if let Some(recovery) = recovery {
        *recovery = recover.into_plan();
    }
    result
}

/// What [`case_results`] starts from: how the cases get their displacements and what the run worked out
/// before the cases.
struct CaseState<'a> {
    /// Solved with the factorized stiffness, or read from a replay's stored values.
    displacements: Displacements<'a>,
    /// The equations mended in the factorized stiffness (nonlinear static cases name them on lift-off).
    mended: Vec<usize>,
    /// The joints and directions the factorization found without stiffness.
    instabilities: Vec<Instability>,
    /// The diaphragms' centres of mass and of rigidity.
    diaphragm_centers: Vec<DiaphragmCentre>,
    /// The first (default) modal case's run, if it ran before the load cases.
    first: Option<modal::OtherModal>,
    /// The other modal cases' (see [`modal::OtherModal`]).
    other_modal: Vec<modal::OtherModal>,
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
        mended,
        instabilities,
        diaphragm_centers,
        mut first,
        mut other_modal,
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
    // Each mode's motion at the diaphragms' centres of mass (its shape, signed), on the modal case's own plan
    // when it has a mass source of its own, else the run's.
    let cm_motion = |other: &mut modal::OtherModal| {
        let plan = other.cm_plan.as_ref().unwrap_or(&structure.cm_plan);
        for mode in other.results.iter_mut().flat_map(|m| &mut m.modes) {
            let shape: Vec<f64> = mode
                .shape
                .iter()
                .flat_map(|joint| joint.values.as_array())
                .collect();
            mode.diaphragm_cm = plan.motion(model, &shape);
        }
    };
    first.iter_mut().for_each(cm_motion);
    other_modal.iter_mut().for_each(cm_motion);
    // Per spectrum case with an eccentricity: the displacements under its torques (for results worked out
    // later).
    let mut torques: Vec<(Id, Vec<f64>)> = Vec::new();
    let props: Vec<Props> = structure.frames.iter().map(|e| e.props.clone()).collect();
    let replay = matches!(displacements, Displacements::Stored(_));
    let order = combine::Order::with_memory(
        model,
        &props,
        &structure.stations,
        plan.part_allowance,
        &options.memory,
        options.resources,
        replay,
    );
    let mut cases = Cases {
        end_points: options
            .history_sink
            .as_ref()
            .and_then(|sink| sink.end_points()),
        displacements,
        blocks: &setup.stiffness.blocks,
        mended: &mended,
        first_order: setup.first_order.as_ref(),
        unstressed: match structure.pd_method {
            PDeltaMethod::None | PDeltaMethod::Mass => None,
            PDeltaMethod::Loads => setup
                .first_order
                .as_ref()
                .map(|f| crate::cases::Unstressed { own: &f.blocks[..] }),
        },
        recover,
        n_nodes: setup.n_nodes,
        inactive: setup.inactive,
        order,
        out: &mut shown,
        notes: &mut notes,
        clock,
        buckled: Vec::new(),
    };
    let history_waits_for_static =
        |hc: &crate::model::history::HistoryCase| plan::waits_for_static(model, hc);
    let woodbury_limit = plan.woodbury_limit;
    let mut skipped_histories = std::collections::HashMap::new();
    // History cases that do not depend on a nonlinear static case run first (nothing waits behind them).
    if model
        .history_cases
        .iter()
        .any(|hc| !history_waits_for_static(hc))
    {
        let none = std::collections::HashMap::new();
        cases.history(
            first.as_ref(),
            &other_modal,
            woodbury_limit,
            plan.history_limit,
            options.history_sink.as_deref(),
            &options.stop,
            &|hc| !history_waits_for_static(hc),
            &none,
            &skipped_histories,
        )?;
    }
    cases.spectrum(first.as_ref(), &other_modal, modal_failed, &mut torques)?;
    let mut tangent_modal = Vec::new();
    let mut continued_histories = std::collections::HashMap::new();
    let mut failed = Vec::new();
    cases.linear(
        &setup.linear,
        first.as_ref().and_then(|f| f.results.as_ref()),
        &mut run_state,
        plan,
        &mut tangent_modal,
        &mut continued_histories,
        &mut skipped_histories,
        &mut failed,
    )?;
    // Merge modal cases on an end tangent before running direct histories that depend on static cases
    // (via `continue_from` or via modal damping on an end-tangent modal case).
    if !tangent_modal.is_empty() {
        tangent_modal.iter_mut().for_each(cm_motion);
        if let Some(i) = tangent_modal
            .iter()
            .position(|o| model.first_modal().is_some_and(|mc| mc.id == o.id))
        {
            first = Some(tangent_modal.remove(i));
        }
        other_modal.extend(tangent_modal);
        let at = |id: &Id| model.modal_cases().iter().position(|mc| &mc.id == id);
        other_modal.sort_by_key(|o| at(&o.id));
    }
    if model.history_cases.iter().any(&history_waits_for_static) {
        cases.history(
            first.as_ref(),
            &other_modal,
            woodbury_limit,
            plan.history_limit,
            options.history_sink.as_deref(),
            &options.stop,
            &history_waits_for_static,
            &continued_histories,
            &skipped_histories,
        )?;
    }
    // The combinations of history cases alone (or waiting on deferred histories) flush now.
    cases.order.flush(cases.out)?;
    let buckling = cases.buckling(&mut failed)?;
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
        failed,
        cases: Vec::new(),
        mesh: None,
        modal: first.and_then(|f| f.results),
        other_modal: other_modal.into_iter().filter_map(|o| o.results).collect(),
        diaphragm_centers,
        pier_sections,
        spandrel_sections,
        slab_design: Vec::new(),
        beam_design: Vec::new(),
        case_steps: Vec::new(),
        buckling,
        // Kept only when results worked out later need something from the run.
        run_state: (!run_state.u.is_empty()
            || !run_state.plated.is_empty()
            || !run_state.modes.is_empty()
            || !run_state.levels.is_empty()
            || !run_state.named.is_empty())
        .then_some(run_state),
        torques,
    })
}
