//! OSAB solver core: linear analysis of 3D frames, trusses and flat shells (Shell-Thin, Shell-Thick and
//! Membrane), with joint springs, links, rigid diaphragms and load combinations; P-Delta, the modal case
//! and response spectrum cases; generated seismic and wind loads; story, pier and spandrel results.
//!
//! The solver works on an analysis model: every frame, area and link is one element. Turning drawn
//! objects into such a model (splitting frames, meshing floors and walls) is the mesher's work
//! (`osab_mesh`), and the engine (`osab_engine`) runs the two together. This crate knows nothing of
//! either.
//!
//! Where to start reading:
//!
//! ```text
//! model/       the model record (the JSON file format) and its checks (check/)
//! run/         a run, step by step: analyze -> prepare -> set-up -> solve -> each case's results
//! prepare/     the model as a run analyses it (loads fitted, patterns written, members oriented)
//! structure/   the joints, elements and equations the analysis solves, the masses
//! elements/    element stiffness in local coordinates
//! loads/       a load case's loads, generated seismic and wind loads
//! nonlinear/   the solution loop of nonlinear cases: load steps, constant-stiffness and Newton
//!              iterations, the state carried, the factors solved with (P-Delta from loads so far)
//! cases/       cases that take more than one solve: P-Delta, the modal case, response spectrum
//! recovery/    results from displacements: element forces, then each kind of results
//! results/     the result types, combinations, results worked out later (later)
//! numerics/    sparse factorization, equation order, eigenvalues, threads, timing
//! api.rs       the JSON entry points (replies as {"ok": ...} or {"error": ...})
//! ```
//!
//! ```no_run
//! let text = std::fs::read_to_string("model.json").unwrap();
//! let model = osab_solver::Model::from_json(&text).unwrap();
//! let results = osab_solver::analyze(&model).unwrap();
//! println!("{}", results.to_json());
//! ```

// Matrix code reads best with explicit indices; `!(x > 0.0)` is used on purpose so NaN also fails.
#![allow(clippy::needless_range_loop, clippy::neg_cmp_op_on_partial_ord)]

pub mod api;
pub mod bench;
mod cases;
mod check;
pub mod constraints;
pub mod cracked;
pub mod diaphragm;
pub mod elements;
pub mod geometry;
pub mod links;
mod loads;
pub mod model;
mod nonlinear;
pub mod numerics;
pub mod piers;
mod prepare;
mod recovery;
pub mod results;
mod run;
mod structure;
mod time;

// Paths at the crate root; the modules themselves stay where they are.
pub mod damping {
    pub use crate::cases::history::damping::{coefficients, has_stiffness_part};
}
pub use cases::pdelta::geometric as pdelta;
pub use cases::reanalysis::Reanalysis;
pub use cases::spectrum::rule as spectrum;
pub use cases::state::{EndPointStore, EndPoints};
pub use constraints::rigid;
pub use geometry::{area, arms, axes};
pub use numerics::{eigen, log, order, parallel, ritz, sparse, timing};
pub use recovery::stories as story;
pub use results::{combine, later};
pub use run::memory;
pub use run::options::{
    HistoryCaseSink, HistoryRestart, HistoryRestartComponent, HistoryRestartCounters,
    HistoryRestartEnvelope, HistoryRestartFactor, HistorySink, RunOptions, Setting, Share,
};
pub use structure::{mass, numbering as dof};

pub use crate::run::context::{named_cases, with_results_context};
pub use crate::run::estimate::estimate;
pub use crate::run::replay::replay;
pub use crate::run::{
    analyze, analyze_each, leaving_out_not_analysed, not_analysed, without_failed, without_modal,
};
pub use loads::{seismic, wind};
pub use model::{Id, Model};
pub use results::Results;
pub use run::analyze_with;
pub use run::estimate::estimate_with;

/// Why a run (or a check, or a request for results) could not give results. The text of each is what the
/// app and the command line show.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// The model is not valid JSON, or not of the model's shape.
    #[error("cannot read model JSON: {0}")]
    Json(#[from] serde_json::Error),
    /// The model breaks a rule of the format or the analysis; the text says which.
    #[error("invalid model: {0}")]
    Invalid(String),
    /// The results could not be written (a full disk, a folder that is gone); the text says where and why.
    #[error("{0}")]
    Write(String),
    /// The factorization of the stiffness failed at this joint's DOF: the structure is a mechanism there.
    #[error(
        "structure is unstable (a mechanism) at node {node}, DOF {dof}: add supports or members"
    )]
    Unstable {
        /// The joint.
        node: Id,
        /// The direction (`ux` ... `rz`).
        dof: &'static str,
    },
    /// A load acts on a DOF that nothing holds.
    #[error(
        "load case {case}: load on node {node} DOF {dof}, but no element gives that DOF stiffness"
    )]
    LoadOnUnstiffDof {
        /// The load case.
        case: Id,
        /// The loaded joint.
        node: Id,
        /// The loaded direction.
        dof: &'static str,
    },
    /// The analysis model is bigger than the run allows (the browser build's size limit).
    #[error("the analysis model has {joints} joints; this version solves up to {limit}")]
    TooBig {
        /// The analysis model's joints.
        joints: usize,
        /// The most joints allowed.
        limit: usize,
    },
    /// The memory estimate says the analysis will not fit in the free memory (sizes in GB).
    #[error(
        "the analysis needs about {needed:.1} GB of memory and {free:.1} GB is free \
         ({equations} equations; the factorized stiffness alone is {factor:.1} GB, working out the \
         combinations with a maximum and a minimum {combinations:.1} GB): use a coarser mesh, or \
         close other programs{stages}"
    )]
    TooBigForMemory {
        /// Timed case and its saved steps, when present.
        stages: String,
        /// The most the run would hold at once.
        needed: f64,
        /// The free memory it may use.
        free: f64,
        /// The factorized stiffness alone.
        factor: f64,
        /// Working out the combinations with a maximum and a minimum.
        combinations: f64,
        /// The number of equations.
        equations: usize,
    },
    /// The temporary file that holds the combinations' parts beyond the memory failed.
    #[error("cannot use the temporary file of the combinations' parts: {0}")]
    TempFile(String),
}
