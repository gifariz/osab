//! Results worked out after the run: a kind of results of a case from its
//! joint displacements, through the same code the run uses, so the numbers are the same to the last digit.
//! Nothing is factorized or solved; what the run worked out by solving and the results need besides the
//! displacements (P-Delta from loads: each frame's axial force and the P-Delta load's displacements; the
//! joints whose floors were given their plate stiffness after the factorization) is kept with the run's
//! results as [`RunState`] and handed back.

use crate::model::Id;
use crate::results::CaseResults;
pub use crate::run::options::{at_run, reset_at_run, set_at_run};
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
    /// The run's modes when its lateral loads need them (KDS 41 12 00 wind of flexible, high-rise or response
    /// patterns; seismic loads with the period from the modes): results worked out later make those loads again
    /// from them; else empty.
    pub modes: Vec<ModeState>,
    /// The nonlinear static cases that stopped short of their whole load, with the level reached (their
    /// loads in recovery are that level of the case's); else empty.
    pub levels: Vec<(Id, f64)>,
    /// The end displacements of the nonlinear static cases later cases continue (and of those whose geometric
    /// stiffness they carry), by id: results worked out later of those cases need them; else empty.
    pub named: Vec<(Id, Vec<f64>)>,
}

impl RunState {
    /// The load level of case `id`'s results: 1 unless it is a nonlinear static case that stopped short.
    pub fn level(&self, id: &Id) -> f64 {
        self.levels
            .iter()
            .find(|(c, _)| c == id)
            .map_or(1.0, |(_, l)| *l)
    }
}

/// Works out one kind of results of a load case or one-valued combination (by id) from its joint
/// displacements (every DOF of every joint of the analysis model, in its order, as the case's
/// `displacements`). The result holds that kind's fields; the others are empty.
/// The last argument is the level of a nonlinear static case's saved step (a case with steps);
/// None: the level its results are at in the run.
pub type Derive<'a> = dyn Fn(&Id, Kind, &[f64], Option<f64>) -> Result<CaseResults, Error> + 'a;

/// A results context for a session of requests: `session` is called once with the function that works
/// results out; the set-up (elements, ties, cuts) lives while it runs.
pub struct Context<'a> {
    pub state: Option<&'a RunState>,
    pub session: &'a mut dyn FnMut(&Derive) -> Result<(), Error>,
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
    /// The modes of the modal cases after the first, by modal case (only those spectrum cases use).
    pub other_modes: &'a [(Id, Vec<ModeState>)],
    /// Per spectrum case with an eccentricity: the displacements under its torques.
    pub torques: &'a [(Id, Vec<f64>)],
    /// A load case's or one-valued combination's displacements, by id.
    pub displacements: &'a dyn Fn(&Id) -> Result<Vec<f64>, Error>,
}
