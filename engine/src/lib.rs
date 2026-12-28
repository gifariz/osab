//! OSAB engine: meshes the drawn objects, runs the solver and tells the results per object.
//!
//! The engine sits between the programs (the command line, the desktop app, the browser build) and the
//! analysis crates:
//!
//! ```text
//! osab (cli/), the app, the browser build (web/)
//!   -> osab_engine
//!        -> a Mesher (osab_mesh::StandardMesher): the drawn model -> the analysis model
//!        -> cracked_floors -> osab_solver: the analysis of the analysis model
//!        -> objects: the results told per drawn object
//! ```
//!
//! A run (`run_each_with`) meshes the model, hands the analysis model to the solver and turns each case's
//! results back into results per object (`objects`): a split frame's pieces become one frame again, shell
//! elements name their area. The solver is reached through [`cracked_floors`]: a model without cracked
//! cases goes straight on; a cracked case is solved there as a series of linear analyses.
//!
//! - [`run`], [`run_each`] and their `_with` forms: a whole run.
//! - [`replay`]: one kind of results of every case again, from what a run stored.
//! - [`Session`]: results worked out later, kind by kind, from stored displacements.
//! - [`commands`]: the JSON commands the app, `osab api` and the browser build call.
//! - `store`: the results folder (not in the browser build).
//!
//! The functions without `_with` use the standard mesher; the `_with` forms take any [`Mesher`]
//! (docs/EXTENDING.md, section 1). Results worked out later must use the mesher of the run.
//!
//! ```no_run
//! let text = std::fs::read_to_string("model.json").unwrap();
//! let model = osab_solver::Model::from_json(&text).unwrap();
//! let results = osab_engine::run(&model).unwrap();
//! println!("{}", results.to_json());
//! ```

pub mod acceptance;
pub mod commands;
pub mod cracked_floors;
/// The histories' columns and the monitors' values (in the web build too, for `Results::case_steps`).
pub mod monitors {
    pub use osab_solver::results::monitors::*;
}
mod objects;
/// Record files beside the model (not in the web build: it sees no folder).
#[cfg(not(target_arch = "wasm32"))]
pub mod records;
mod session;
#[cfg(not(target_arch = "wasm32"))]
pub mod store;

pub use acceptance::{acceptance, acceptance_with};
pub use osab_solver::results::Mesher;
pub use session::{with_results_context, Session};

use osab_solver::results::{CaseResults, Meshed};
use osab_solver::{Error, Model, Results, RunOptions};

/// Meshes the model, analyses the mesh and returns the results per object (frames whole, shells with
/// their area, mesh joints in the joint lists, the mesh itself in `mesh`).
pub fn run(model: &Model) -> Result<Results, Error> {
    run_limited(model, None)
}

/// Like [`run`], but stops before the solve when the analysis model has more than `max_joints` joints
/// (the browser demo's size limit; the desktop app and the CLI have none).
pub fn run_limited(model: &Model, max_joints: Option<usize>) -> Result<Results, Error> {
    run_with(
        &osab_mesh::StandardMesher,
        model,
        max_joints,
        &RunOptions::from_setters(),
    )
}

/// [`run_limited`] writing the run log to `log`.
pub fn run_logged(
    model: &Model,
    max_joints: Option<usize>,
    log: &osab_solver::log::RunLog,
) -> Result<Results, Error> {
    let mut options = RunOptions::from_setters();
    options.log = log.clone();
    run_with(&osab_mesh::StandardMesher, model, max_joints, &options)
}

/// [`run_limited`] with any mesher and its own solver options: every case's results collected in `cases`.
pub fn run_with(
    mesher: &dyn Mesher,
    model: &Model,
    max_joints: Option<usize>,
    options: &RunOptions,
) -> Result<Results, Error> {
    let mut cases = Vec::new();
    let (mut results, meshed_model) =
        run_each_logged_inner(mesher, model, max_joints, options, &mut |case| {
            cases.push(case);
            Ok(())
        })?;
    results.case_steps = case_steps(model, &meshed_model, &cases).map_err(Error::Invalid)?;
    // A history case's head is in its step table and histories, not among the results.
    cases.retain(|c| c.saved != Some(osab_solver::results::Saved::History));
    results.cases = cases;
    Ok(results)
}

fn stage_names(model: &Model, id: &osab_solver::Id) -> Vec<String> {
    model
        .load_cases
        .iter()
        .find(|c| c.id == *id)
        .into_iter()
        .flat_map(|c| c.stages())
        .enumerate()
        .map(|(i, stage)| stage.label(i))
        .collect()
}

/// The step tables and histories of the cases with steps among `cases`:
/// one row per saved step, one history column per monitor of the model. `eval_model` is the meshed model
/// (with frame hinge monitors resolved to their `~hingeN` links).
fn case_steps(
    model: &Model,
    eval_model: &Model,
    cases: &[CaseResults],
) -> Result<Vec<osab_solver::results::CaseSteps>, String> {
    use osab_solver::results::{CaseSteps, Saved, Step, StepRecord};
    let mut out: Vec<CaseSteps> = Vec::new();
    let mut heads: Vec<&osab_solver::Id> = Vec::new();
    for c in cases {
        // A history case: its head holds every row and the histories (its snapshots are among them).
        if heads.contains(&&c.id) {
            continue;
        }
        if let Some(h) = &c.history {
            heads.push(&c.id);
            out.push(CaseSteps {
                case: c.id.clone(),
                coordinate: "time".into(),
                stages: vec![],
                rows: h.rows.clone(),
                columns: h.columns.clone(),
                history: h.history.clone(),
            });
            continue;
        }
        let (Some(Saved::Step { snapshot }), Some(Step::Number(n))) = (c.saved, c.step) else {
            continue;
        };
        if out.last().is_none_or(|s| s.case != c.id) {
            out.push(CaseSteps {
                case: c.id.clone(),
                coordinate: if c.stage.is_some() { "stage" } else { "level" }.into(),
                stages: stage_names(model, &c.id),
                rows: Vec::new(),
                columns: monitors::history_columns_without_kinematics(model),
                history: Vec::new(),
            });
        }
        let steps = out.last_mut().expect("pushed above");
        steps.rows.push(StepRecord {
            number: n as u32,
            flags: u32::from(snapshot),
            level: c.level.unwrap_or(0.0),
            time: c.stage.as_ref().map_or(0.0, |s| s.days),
            stage: c.stage.as_ref().map_or(0, |s| s.number),
            substep: c.stage.as_ref().map_or(0, |s| s.substep),
        });
        steps
            .history
            .push(monitors::monitor_values_without_kinematics(eval_model, c)?);
    }
    Ok(out)
}

/// Makes one kind of results of every case again from what the run stored (`osab_solver::later::Replay`),
/// tells them in objects as the run does, and hands each case to `out` in the run's order.
pub fn replay(
    model: &Model,
    replay: osab_solver::later::Replay,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<(), Error> {
    replay_with(&osab_mesh::StandardMesher, model, replay, out)
}

/// [`replay`] with any mesher. It must be the mesher of the run: the stored displacements belong to the
/// analysis joints it made.
pub fn replay_with(
    mesher: &dyn Mesher,
    model: &Model,
    replay: osab_solver::later::Replay,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<(), Error> {
    model.check_drawn_loads()?;
    let meshed = mesher.mesh(model)?;
    let objects = objects::Objects::new(&meshed, &model.frames, Default::default());
    cracked_floors::replay(&meshed.model, replay, &mut |mut case| {
        objects.case(&mut case);
        out(case)
    })
}

/// Like [`run_limited`], but hands each case's results (told in objects) to `out` as soon as they are
/// known, in the same order, and returns the rest (`cases` empty): a model with many load cases needs
/// the memory of a few.
pub fn run_each(
    model: &Model,
    max_joints: Option<usize>,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, Error> {
    run_each_with(
        &osab_mesh::StandardMesher,
        model,
        max_joints,
        &RunOptions::from_setters(),
        out,
    )
}

/// [`run_each`] writing the run log to `log`: the desktop app's run.
pub fn run_each_logged(
    model: &Model,
    max_joints: Option<usize>,
    log: osab_solver::log::RunLog,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, Error> {
    let mut options = RunOptions::from_setters();
    options.log = log;
    run_each_with(&osab_mesh::StandardMesher, model, max_joints, &options, out)
}

/// [`run_each`] with explicit solver options (`stop`, `resume`, `restart_every`, `history_sink`, `log`)
/// using the standard mesher.
pub fn run_each_options(
    model: &Model,
    max_joints: Option<usize>,
    options: &RunOptions,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, Error> {
    run_each_with(&osab_mesh::StandardMesher, model, max_joints, options, out)
}

/// The mesh step of a drawn model, after the rules for what the analysis model does not show any more
/// ([`Model::check_drawn`]): how a run, the mesh command and the memory estimate take a model.
pub fn mesh_drawn(mesher: &dyn Mesher, model: &Model) -> Result<Meshed, Error> {
    model.check_drawn()?;
    mesher.mesh(model)
}

/// A whole run with any mesher and its own solver options: meshes the model, stops when it is bigger than
/// `max_joints` (see [`run_limited`]), analyses it and hands each case's results, told in objects, to `out`
/// as soon as they are known. Returns the rest of the results (`cases` empty). With a run log in `options`
/// (`osab_solver::log`), the mesh step and the solver's phases and cases are written to it as they end, and
/// the notes, the conditioning section and how the run ended at the end.
pub fn run_each_with(
    mesher: &dyn Mesher,
    model: &Model,
    max_joints: Option<usize>,
    options: &RunOptions,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, Error> {
    run_each_logged_inner(mesher, model, max_joints, options, out).map(|(r, _)| r)
}

fn run_each_logged_inner(
    mesher: &dyn Mesher,
    model: &Model,
    max_joints: Option<usize>,
    options: &RunOptions,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<(Results, Model), Error> {
    let log = &options.log;
    let run = run_each_unlogged(mesher, model, max_joints, options, out);
    match &run {
        Ok((results, _)) => log.finish(&results.notes, None),
        Err(e) => log.finish(&[], Some(&e.to_string())),
    }
    run
}

fn run_each_unlogged(
    mesher: &dyn Mesher,
    model: &Model,
    max_joints: Option<usize>,
    options: &RunOptions,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<(Results, Model), Error> {
    let log = &options.log;
    log.line(|| {
        format!(
            "OSAB {} run log{}",
            env!("CARGO_PKG_VERSION"),
            if model.title.is_empty() {
                String::new()
            } else {
                format!(": {}", model.title)
            }
        )
    });
    log.line(|| {
        format!(
            "model: {} joints, {} frames, {} areas, {} links",
            model.nodes.len(),
            model.frames.len(),
            model.areas.len(),
            model.links.len()
        )
    });
    let mut clock = osab_solver::timing::Clock::new();
    let mut meshed = mesh_drawn(mesher, model)?;
    acceptance::ensure_residual_snapshots(model, &mut meshed.model);
    clock.lap("mesh step");
    log.phase(|| "the mesh step".into());
    let joints = meshed.model.nodes.len();
    if let Some(limit) = max_joints.filter(|&limit| joints > limit) {
        return Err(Error::TooBig { joints, limit });
    }
    let objects = objects::Objects::new(&meshed, &model.frames, options.resources);
    #[cfg(not(target_arch = "wasm32"))]
    let wrapped_options = options.history_sink.as_ref().map(|inner| {
        let mut opts = options.clone();
        opts.history_sink = Some(std::sync::Arc::new(ObjectHistorySink {
            inner: inner.clone(),
            hinges: meshed.hinge_links.clone(),
            objects: std::sync::Arc::new(objects.to_owned_map()),
        }));
        opts
    });
    #[cfg(not(target_arch = "wasm32"))]
    let run_options = wrapped_options.as_ref().unwrap_or(options);
    #[cfg(target_arch = "wasm32")]
    let run_options = options;
    let results = cracked_floors::analyze_with(&meshed.model, run_options, &mut |mut case| {
        {
            let _object_time = osab_solver::timing::Span::new("results: frame objects");
            objects.case(&mut case);
        }
        let _out_time = osab_solver::timing::Span::new("results: handed to the caller");
        out(case)
    })?;
    clock.lap("analysis (total)");
    // The mesh step's notes and the mesh itself join the run's results.
    let results = objects::finish(&meshed, results);
    clock.lap("results per object");
    Ok((results, meshed.model))
}

#[cfg(not(target_arch = "wasm32"))]
struct ObjectHistorySink {
    hinges: std::collections::BTreeMap<osab_solver::Id, (osab_solver::Id, usize)>,
    inner: std::sync::Arc<dyn osab_solver::HistorySink>,
    objects: std::sync::Arc<objects::OwnedObjects>,
}

#[cfg(not(target_arch = "wasm32"))]
struct ObjectHistoryCaseSink {
    inner: Box<dyn osab_solver::HistoryCaseSink>,
    objects: std::sync::Arc<objects::OwnedObjects>,
}

#[cfg(not(target_arch = "wasm32"))]
impl osab_solver::HistorySink for ObjectHistorySink {
    fn end_points(&self) -> Option<osab_solver::EndPoints<'_>> {
        let mut points = self.inner.end_points()?;
        points.hinges = Some(&self.hinges);
        Some(points)
    }

    fn begin(
        &self,
        id: &str,
        columns: &[osab_solver::results::HistoryColumn],
    ) -> Result<
        (
            Box<dyn osab_solver::HistoryCaseSink>,
            Option<osab_solver::HistoryRestart>,
        ),
        Error,
    > {
        let (inner, restart) = self.inner.begin(id, columns)?;
        Ok((
            Box::new(ObjectHistoryCaseSink {
                inner,
                objects: self.objects.clone(),
            }),
            restart,
        ))
    }

    fn finish(
        &self,
        stream: Box<dyn osab_solver::HistoryCaseSink>,
        mut max: CaseResults,
        mut min: CaseResults,
    ) -> Result<(), Error> {
        let sink = stream
            .into_any()
            .downcast::<ObjectHistoryCaseSink>()
            .map_err(|_| Error::Invalid("unexpected history stream handle".into()))?;
        self.objects.case(&mut max);
        self.objects.case(&mut min);
        self.inner.finish(sink.inner, max, min)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl osab_solver::HistoryCaseSink for ObjectHistoryCaseSink {
    fn sample(
        &mut self,
        row: osab_solver::results::StepRecord,
        values: &[f64],
        mut snapshot: Option<CaseResults>,
    ) -> Result<(), Error> {
        if let Some(snap) = &mut snapshot {
            self.objects.case(snap);
        }
        self.inner.sample(row, values, snapshot)
    }

    fn snapshots(
        &mut self,
        mut snapshots: std::collections::BTreeMap<usize, CaseResults>,
    ) -> Result<(), Error> {
        for snap in snapshots.values_mut() {
            self.objects.case(snap);
        }
        self.inner.snapshots(snapshots)
    }

    fn checkpoint(
        &mut self,
        build: &mut dyn FnMut() -> osab_solver::HistoryRestart,
    ) -> Result<bool, Error> {
        self.inner.checkpoint(build)
    }

    fn saved_rows(&self) -> usize {
        self.inner.saved_rows()
    }

    fn into_any(self: Box<Self>) -> Box<dyn std::any::Any + Send> {
        self
    }
}
