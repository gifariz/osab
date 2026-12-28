//! The results folder: what a run made, and the kinds worked out
//! later, stored so they are never worked out twice.
//!
//! ```text
//! <name>.results/
//!   index.json     format, program version, the model's fingerprint, the cases (id, combination, step,
//!                  spectrum), the analysis joints' count; written while the run goes on too (`partial`: the
//!                  cases handed on so far), beside then renamed over the old one
//!   model.json     the model the results belong to (results worked out later use it)
//!   summary.json   the run's results without the cases' values: notes, modal results (no shapes), centres,
//!                  pier and spandrel sections, and each case's head (equilibrium, base reaction)
//!   joints.json    the analysis joints' ids, in the order of the displacement records
//!   u.bin          "OWU6", 4 zero bytes, the values per record (u64), then each case's displacements
//!                  (UX..RZ of every analysis joint), one fixed-size record per case in index order
//!   modes.bin      "OWM6", the same for the mode shapes, one record per mode
//!   pdelta.bin     with P-Delta from loads: "OWP6", a CRC-32 of the rest, the count of the frames' axial
//!                  forces (u64), the axial forces and the P-Delta load's displacements
//!   plated.json    the analysis joints (indices) whose floors were given their plate stiffness after the
//!                  factorization, when there are any
//!   torques.json, torques.bin   per spectrum case with an eccentricity: the displacements under its torques
//!                  ("OWT6", records as in u.bin, in torques.json's order)
//!   <kind>.bin     blocks of a kind, appended as they are made (primary: reactions, links, equilibrium, base
//!                  reaction, a cracked case's bending factors; frames; shells; stories (drifts, story
//!                  forces, the diaphragms' motion at their centres of mass); piers); a cracked
//!                  case's kinds are made by its run (with its cracked stiffness) and always kept
//!   <kind>.idx     one line per stored block: case number, offset, length
//! ```
//!
//! A case with steps (format 9, written only then): its maximum and minimum as two entries made by the run
//! and kept, its steps in `cases/<n>/` (see `steps`).
//!
//! A block is a head of 16 bytes ("OWB5", the case number as u32, the kind's number as one byte and 3 zero
//! bytes, a CRC-32 of the rest of the block), then the kind's fields as JSON with every floating-point number
//! replaced by 0.0, deflated, then the numbers themselves as 8-byte little-endian floats, so every number reads
//! back exactly. Reading a block checks its check sum, its case and its kind: a damaged block or an index line
//! pointing at another case's block is an error naming the case and the file, never another case's numbers. A
//! block is written before its index line: a block without one (a crash between the two) is not read and is
//! made again.
//!
//! A record of `u.bin`, `modes.bin` and `torques.bin` is a head of 8 bytes (its number as u32: the case, the
//! mode or the place in torques.json; a CRC-32 of the file's tag, the number and the values), then the
//! values as 8-byte little-endian floats. Reading a record checks the file's tag, its length against its
//! records, the check sum and the number: a damaged record or one of another case is an error naming the
//! file and the case, never another case's numbers.

mod acceptance;
mod add;
mod claim;
mod derive;
mod fingerprint;
mod format;
#[cfg(test)]
mod full_disk_tests;
mod reader;
pub mod restart;
mod stamp;
mod steps;
mod stream;
mod swap;
mod worker;
mod writer;

pub use crate::monitors::{
    history_columns, history_columns_without_kinematics, monitor_values,
    monitor_values_without_kinematics,
};
pub use acceptance::{acceptance, acceptance_for_model, acceptance_with_mesher};
pub use add::{add_run, Added};
pub use derive::{get, get_with_mesher, make, make_all, make_with_mesher};
pub use fingerprint::{analysis_input, fingerprints, Fingerprints};
pub use format::{
    decode, encode, engine, fields, has, kind_name, kind_named, model_hash, CaseEntry, VERSION,
    VERSION_HISTORY, VERSION_STEPS,
};
pub use reader::{StepBasis, Stored};
pub use steps::{Coordinate, HistoryColumn, StepInfo, StepRow, StepWriter, SNAPSHOT};
pub use stream::{FolderSink, HistoryStream};
pub use swap::{
    again, clear_leftovers, discard, fresh, held, is_results, replace_file, replace_folder, settle,
};
pub use worker::{make_with, snapshot_kind, Worker};
pub use writer::RunWriter;
