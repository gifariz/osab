//! Analysis cases that take more than one solve: P-Delta from loads and the modal case.

pub(crate) mod linear;
pub(crate) mod modal;
pub(crate) mod pdelta;
pub(crate) mod reanalysis;
pub(crate) mod rigidity;
pub(crate) mod spectrum;
pub(crate) mod stiffness;

use crate::combine::Order;
use crate::later::Replay;
use crate::recovery::Recover;
use crate::results::CaseResults;
use crate::sparse::Factor;
use crate::timing::Clock;
use crate::Error;

/// The displacements used to recover a case or a spectrum eccentricity torque.
#[derive(Clone, Copy)]
pub(crate) enum Displacements<'a> {
    Solve(&'a Factor),
    Stored(&'a Replay<'a>),
}

pub(crate) struct Cases<'a> {
    pub(crate) displacements: Displacements<'a>,
    pub(crate) recover: &'a Recover<'a>,
    pub(crate) n_nodes: usize,
    pub(crate) inactive: &'static [usize],
    pub(crate) order: Order<'a>,
    pub(crate) out: &'a mut dyn FnMut(CaseResults) -> Result<(), Error>,
    pub(crate) notes: &'a mut Vec<String>,
    pub(crate) clock: &'a mut Clock,
}
