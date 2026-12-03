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

pub mod commands;
pub mod cracked_floors;
mod objects;
mod session;
#[cfg(not(target_arch = "wasm32"))]
pub mod store;

pub use osab_solver::results::Mesher;
pub use session::{with_results_context, Session};

use osab_solver::results::CaseResults;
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

/// [`run_limited`] with any mesher and its own solver options: every case's results collected in `cases`.
pub fn run_with(
    mesher: &dyn Mesher,
    model: &Model,
    max_joints: Option<usize>,
    options: &RunOptions,
) -> Result<Results, Error> {
    let mut cases = Vec::new();
    let mut results = run_each_with(mesher, model, max_joints, options, &mut |case| {
        cases.push(case);
        Ok(())
    })?;
    results.cases = cases;
    Ok(results)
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
    let meshed = mesher.mesh(model)?;
    let objects = objects::Objects::new(&meshed, &model.frames);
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

/// A whole run with any mesher and its own solver options: meshes the model, stops when it is bigger than
/// `max_joints` (see [`run_limited`]), analyses it and hands each case's results, told in objects, to `out`
/// as soon as they are known. Returns the rest of the results (`cases` empty).
pub fn run_each_with(
    mesher: &dyn Mesher,
    model: &Model,
    max_joints: Option<usize>,
    options: &RunOptions,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, Error> {
    let mut clock = osab_solver::timing::Clock::new();
    let meshed = mesher.mesh(model)?;
    clock.lap("mesh step");
    let joints = meshed.model.nodes.len();
    if let Some(limit) = max_joints.filter(|&limit| joints > limit) {
        return Err(Error::TooBig { joints, limit });
    }
    let objects = objects::Objects::new(&meshed, &model.frames);
    let results = cracked_floors::analyze_with(&meshed.model, options, &mut |mut case| {
        {
            let _object_time = osab_solver::timing::Span::new("results: frame objects");
            objects.case(&mut case);
        }
        out(case)
    })?;
    clock.lap("analysis (total)");
    // The mesh step's notes and the mesh itself join the run's results.
    let results = objects::finish(&meshed, results);
    clock.lap("results per object");
    Ok(results)
}
