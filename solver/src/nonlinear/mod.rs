//! Nonlinear static analysis: the solution loop, what it asks of the structure, and the factors it solves
//! with.
//!
//! - `response`: what the loop asks of the structure: one trial at given displacements (the unbalance and its
//!   relative size), the tangent there, the state.
//! - `iterate`: the loop: load steps; in each, constant-stiffness iterations on the stiffness without the
//!   nonlinear part, then Newton steps from the step's start again (or Newton steps at once); the response's
//!   verdict on each trial; a step that fails tried again with half its size.
//! - `factors`: the factors the loop solves with: the base factor, made by the run, and at most one tangent.
//! - `state`: what a case carries from step to step and hands over at its end.
//! - `progress`: what a direct history keeps for the run log and `--timing` only (factorizations by reason,
//!   times, memory by kind, the substep attempt in progress).
//!
//! The only client so far is P-Delta from loads (`cases::pdelta`).

mod factors;
mod iterate;
mod progress;
mod response;
mod state;
#[cfg(test)]
mod tests;

pub(crate) use factors::{FactorRecord, Factors};
pub(crate) use iterate::{solve, solve_from, Control, Outcome, Policy, Start, Verdict};
pub(crate) use progress::{Attempt, FactorReason, FactorReasons, HistoryTimes, MemoryByKind};
pub(crate) use response::Response;
pub(crate) use state::State;
