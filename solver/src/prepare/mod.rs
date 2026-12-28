//! The model as a run analyses it: member loads fitted to the frames, checked, the cases to run, the load
//! patterns written out, the members oriented.

mod fitted_loads;
mod frame_props;
mod offsets;
mod orient;
pub(crate) mod patterns;
mod run;
pub(crate) mod walls;
mod weight;

use crate::model::Model;
use crate::Error;

/// The model a run analyses, and the notes its preparation makes (in the order a run gives them).
pub(crate) fn prepare(model: &Model) -> Result<(Model, Vec<String>), Error> {
    let (fitted, load_note) = model.with_fitted_frame_loads();
    let model = &*fitted;
    model.validate()?;
    // Built step by step in 0.4.0-a3: the format first, the analysis after.
    if let Some(what) = model.time_cases_not_built() {
        return Err(Error::Invalid(format!(
            "{what}: not analysed by this development version yet"
        )));
    }
    let (run, run_note) = model.for_run()?;
    let model = &*run.with_patterns()?;
    // Members follow the end-order rule (end i at the lower Z, then X, then Y), so end i/j results are
    // independent of the drawing direction.
    let (oriented, reversed) = model.oriented();
    let model = &oriented;
    let mut notes: Vec<String> = run_note.into_iter().chain(load_note).collect();
    notes.extend(model.beam_torsion_notes());
    if !reversed.is_empty() {
        let ids: Vec<String> = reversed.iter().map(|id| id.to_string()).collect();
        notes.push(format!(
            "Reversed so that end i is the lower end (then the lower X, then the lower Y): frames {}",
            ids.join(", ")
        ));
    }
    Ok((oriented, notes))
}
