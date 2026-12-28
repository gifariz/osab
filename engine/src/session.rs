//! Results worked out after a run, kind by kind (see `osab_solver::later`): the model is meshed and the
//! solver's results context is set up once, then each request turns one case's stored analysis-joint
//! displacements into one kind of results, told in objects as the run tells them. Used by the results
//! folder (`crate::store`) when `osab results` or the app asks for a kind that was not stored.

use osab_solver::later::{Derive, Kind, RunState};
use osab_solver::results::CaseResults;
use osab_solver::{Error, Id, Model};

use crate::objects::Objects;
use crate::Mesher;

/// A meshed model and its recovery context, shared by requests for results from displacements.
pub struct Session<'a> {
    /// The solver's function that works out a kind of a case on the analysis model.
    derive: &'a Derive<'a>,
    /// The map from the analysis model back to the drawn objects.
    objects: &'a Objects<'a>,
}

impl Session<'_> {
    /// Meshes with the standard mesher and sets up recovery once for all the requests made by `requests`.
    /// `state` is the run's `Results::run_state`.
    pub fn with(
        model: &Model,
        state: Option<&RunState>,
        requests: &mut dyn FnMut(&Session<'_>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        Self::with_mesher(&osab_mesh::StandardMesher, model, state, requests)
    }

    /// [`Session::with`] with any mesher: it must be the mesher of the run, so the stored displacements
    /// belong to the same analysis joints.
    pub fn with_mesher(
        mesher: &dyn Mesher,
        model: &Model,
        state: Option<&RunState>,
        requests: &mut dyn FnMut(&Session<'_>) -> Result<(), Error>,
    ) -> Result<(), Error> {
        model.check_drawn_loads()?;
        let meshed = mesher.mesh(model)?;
        let objects = Objects::new(&meshed, &model.frames, Default::default());
        osab_solver::with_results_context(&meshed.model, state, &mut |derive| {
            requests(&Session {
                derive,
                objects: &objects,
            })
        })
    }

    /// A kind of a case from its analysis-joint displacements, told in objects. `u` holds every DOF of
    /// every analysis joint, in the analysis model's order (as stored by the run).
    pub fn derive(&self, id: &Id, kind: Kind, u: &[f64]) -> Result<CaseResults, Error> {
        self.derive_level(id, kind, u, None)
    }

    /// [`Session::derive`] of a saved step of a case with steps, at its `level`:
    /// its loads at that level.
    pub fn derive_at(
        &self,
        id: &Id,
        kind: Kind,
        u: &[f64],
        level: f64,
    ) -> Result<CaseResults, Error> {
        self.derive_level(id, kind, u, Some(level))
    }

    fn derive_level(
        &self,
        id: &Id,
        kind: Kind,
        u: &[f64],
        level: Option<f64>,
    ) -> Result<CaseResults, Error> {
        let mut case = (self.derive)(id, kind, u, level)?;
        self.objects.case(&mut case);
        Ok(case)
    }
}

/// Results worked out after a run (`osab_solver::later`): `requests` gets the function that works
/// out a kind of a case from its analysis-joint displacements, told in objects as the run tells them.
pub fn with_results_context(
    model: &Model,
    state: Option<&RunState>,
    requests: &mut dyn FnMut(&Derive<'_>) -> Result<(), Error>,
) -> Result<(), Error> {
    Session::with(model, state, &mut |session| {
        requests(&|id, kind, u, level| session.derive_level(id, kind, u, level))
    })
}
