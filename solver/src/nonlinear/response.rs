//! What the solution loop asks of the structure.

use super::{Policy, State, Verdict};
use crate::sparse::SymMatrix;

/// The structure as the loop sees it: its load, and its response at given displacements.
pub(crate) trait Response {
    /// The external load on the equations at level 1: the unbalance at no displacement.
    fn load(&self) -> &[f64];
    /// One trial at the equations' values `u_eq` and load level `level`: the resisting forces, the
    /// unbalance `r` on the equations, and the relative unbalance returned (infinite when not finite).
    fn trial(&mut self, u_eq: &[f64], level: f64, r: &mut [f64]) -> f64;
    /// The tangent at the last trial, assembled for a factorization.
    fn tangent(&mut self) -> SymMatrix;
    /// The state at the last trial (its level the trial's).
    fn state(&self) -> State;
    /// What the last trial means for the step, its relative unbalance `last`; `mended`: the equations
    /// mended in the factor that solved the iteration before it. By default converged at the policy's
    /// tolerance, else on with a tangent factorized at the trial.
    fn verdict(&mut self, last: f64, policy: &Policy, mended: &[usize]) -> Verdict {
        let _ = mended;
        if last <= policy.tolerance {
            Verdict::Converged
        } else {
            Verdict::Continue { refactor: true }
        }
    }
    /// An attempt at a load step begins, `start` the relative unbalance at its start (1 from no
    /// displacement: the whole load; else its start's trial).
    fn begin_attempt(&mut self, start: f64) {
        let _ = start;
    }
}
