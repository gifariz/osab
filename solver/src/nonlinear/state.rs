//! What a nonlinear case carries.

/// What a nonlinear case carries from step to step and hands over at its end.
pub(crate) struct State {
    /// Every joint DOF of the analysis model (joints x 6), as `RunState.u`.
    pub u: Vec<f64>,
    /// Each frame's mean axial force: the frames' geometric memory, as `RunState.axial`.
    pub axial: Vec<f64>,
    /// The load level the state is at (1: the whole load).
    pub level: f64,
}
