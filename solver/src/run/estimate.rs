//! The memory estimate at the end of the analysis set-up.

use super::plan::memory_plan;
use super::setup::Setup;
use crate::model::Model;
use crate::prepare::prepare;
use crate::timing::Clock;
use crate::Error;

/// The memory a model's analysis needs and the plan it would be made with, worked out as a run does
/// before factorizing (the equations ordered, nothing large made), without running it. Stops with
/// `too_big_for_memory` as the run would.
pub fn estimate(model: &Model) -> Result<crate::memory::Estimate, Error> {
    estimate_with(model, &crate::RunOptions::from_setters())
}

pub fn estimate_with(
    model: &Model,
    options: &crate::RunOptions,
) -> Result<crate::memory::Estimate, Error> {
    let mut clock = Clock::new();
    let (prepared, mut notes) = prepare(model)?;
    let setup = Setup::build(&prepared, &mut notes, &mut clock, options, None)?;
    memory_plan(&prepared, &setup.structure, options, &setup.points).map(|(estimate, _)| estimate)
}
