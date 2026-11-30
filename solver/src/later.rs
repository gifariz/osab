//! Results worked out after the run (docs/phases/RESULTS_DESIGN.md): a kind of results of a case from its
//! joint displacements, through the same code the run uses, so the numbers are the same to the last digit.
//! Nothing is factorized or solved; what the run worked out by solving and the results need besides the
//! displacements (P-Delta from loads: each frame's axial force and the P-Delta load's displacements; the
//! joints whose floors were given their plate stiffness after the factorization) is kept with the run's
//! results as [`RunState`] and handed back.

use crate::model::Id;
use crate::results::CaseResults;
use crate::Error;

/// A kind of results: what one request works out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Displacements, reactions, the equilibrium check, the base reaction and the links' forces.
    Primary,
    /// Frame forces and displacements at stations.
    Frames,
    /// Shell corner forces.
    Shells,
    /// Joint and story drifts, story forces.
    Stories,
    /// Pier and spandrel forces.
    Piers,
}

impl Kind {
    pub const ALL: [Kind; 5] = [
        Kind::Primary,
        Kind::Frames,
        Kind::Shells,
        Kind::Stories,
        Kind::Piers,
    ];
}

/// What a run worked out by factorizing and solving that results worked out later need.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunState {
    /// With P-Delta from loads: each frame's axial force (its geometric stiffness); else empty.
    pub axial: Vec<f64>,
    /// With P-Delta from loads: the P-Delta load's joint displacements (the shells' geometric stiffness);
    /// else empty.
    pub u: Vec<f64>,
    /// The joints (analysis-model indices) whose Membrane elements were given their vanishing plate
    /// stiffness after the first factorization found turns there that nothing else holds.
    pub plated: Vec<usize>,
    /// The run's modes when its wind loads need them (KDS 41 12 00 flexible, high-rise or response patterns):
    /// results worked out later make those loads again from them; else empty.
    pub modes: Vec<ModeState>,
}

/// Works out one kind of results of a load case or one-valued combination (by id) from its joint
/// displacements (every DOF of every joint of the analysis model, in its order, as the case's
/// `displacements`). The result holds that kind's fields; the others are empty.
pub type Derive<'a> = dyn Fn(&Id, Kind, &[f64]) -> Result<CaseResults, Error> + 'a;

/// A results context for a session of requests: `session` is called once with the function that works
/// results out; the set-up (elements, ties, cuts) lives while it runs.
pub struct Context<'a> {
    pub state: Option<&'a RunState>,
    pub session: &'a mut dyn FnMut(&Derive) -> Result<(), Error>,
}

impl Kind {
    fn bit(self) -> u8 {
        1 << self as u8
    }
}

thread_local! {
    static AT_RUN: std::cell::Cell<u8> = const { std::cell::Cell::new(0b1_1111) };
}

/// The kinds a run on this thread works out besides `primary` (always made): every kind unless set. The
/// others are left empty, to be worked out later when asked.
pub fn set_at_run(kinds: &[Kind]) {
    let bits = kinds.iter().fold(Kind::Primary.bit(), |b, k| b | k.bit());
    AT_RUN.with(|c| c.set(bits));
}

/// Every kind again at the run (the default).
pub fn reset_at_run() {
    AT_RUN.with(|c| c.set(0b1_1111));
}

/// The kinds a run works out, as set on this thread.
pub fn at_run() -> Vec<Kind> {
    let bits = AT_RUN.with(|c| c.get());
    Kind::ALL
        .into_iter()
        .filter(|k| bits & k.bit() != 0)
        .collect()
}

/// A mode as spectrum cases worked out later need it (from the run's modal results).
#[derive(Debug, Clone, PartialEq)]
pub struct ModeState {
    pub period: f64,
    pub eigenvalue: f64,
    pub participation: [f64; 6],
    pub static_mode: bool,
    /// UX..RZ of every joint of the analysis model.
    pub shape: Vec<f64>,
}

/// A replay of the run for one kind of results: every case, spectrum case and combination is made again
/// in the run's order from what the run stored (the cases' displacements, the modes, the displacements under
/// the spectrum cases' eccentricity torques, the P-Delta state), with nothing solved, and handed on.
pub struct Replay<'a> {
    pub kind: Kind,
    pub state: Option<&'a RunState>,
    pub modes: &'a [ModeState],
    /// Per spectrum case with an eccentricity: the displacements under its torques.
    pub torques: &'a [(Id, Vec<f64>)],
    /// A load case's or one-valued combination's displacements, by id.
    pub displacements: &'a dyn Fn(&Id) -> Result<Vec<f64>, Error>,
}
