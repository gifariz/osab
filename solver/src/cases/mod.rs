//! Analysis cases that take more than one solve: P-Delta from loads and the modal case.

pub(crate) mod buckling;
pub(crate) mod chain;
pub(crate) mod conditioning;
pub(crate) mod first_order;
pub(crate) mod history;
pub(crate) mod large;
pub(crate) mod linear;
pub(crate) mod modal;
pub(crate) mod nonlinear_static;
pub(crate) mod pdelta;
pub(crate) mod reanalysis;
pub(crate) mod rigidity;
pub(crate) mod spectrum;
pub(crate) mod staged;
pub(crate) mod state;
pub(crate) mod steps;
pub(crate) mod stiffness;
pub(crate) mod unit_modes;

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

/// The blocks of the stiffness without the model's P-Delta from loads: the
/// run's blocks with the frames' and shells' (the first of them) replaced by the first-order ones `own`.
#[derive(Clone, Copy)]
pub(crate) struct Unstressed<'a> {
    pub(crate) own: &'a [crate::structure::blocks::Block],
}

impl Unstressed<'_> {
    /// The unstressed stiffness of `structure`, from the run's `blocks`.
    pub(crate) fn matrix(
        &self,
        structure: &crate::structure::Structure,
        blocks: &[crate::structure::blocks::Block],
    ) -> crate::sparse::SymMatrix {
        let mut s = crate::sparse::SymMatrix::with_resources(
            structure.map.pattern.clone(),
            structure.resources,
        );
        crate::structure::blocks::assemble(self.own, &structure.map, &mut s);
        crate::structure::blocks::assemble(&blocks[self.own.len()..], &structure.map, &mut s);
        s
    }
}

pub(crate) struct Cases<'a> {
    pub(crate) end_points: Option<state::EndPoints<'a>>,
    pub(crate) displacements: Displacements<'a>,
    /// The base stiffness's blocks and the equations mended in its factor (for nonlinear static cases).
    pub(crate) blocks: &'a [crate::structure::blocks::Block],
    pub(crate) mended: &'a [usize],
    /// With P-Delta from loads and a nonlinear static case: the first-order frames and shells.
    pub(crate) first_order: Option<&'a first_order::FirstOrder>,
    /// Under P-Delta from loads: the unstressed stiffness's blocks, for the linear cases on it (None
    /// otherwise, where it is the model's stiffness).
    pub(crate) unstressed: Option<Unstressed<'a>>,
    pub(crate) recover: &'a Recover<'a>,
    pub(crate) n_nodes: usize,
    pub(crate) inactive: &'static [usize],
    pub(crate) order: Order<'a>,
    pub(crate) out: &'a mut dyn FnMut(CaseResults) -> Result<(), Error>,
    pub(crate) notes: &'a mut Vec<String>,
    pub(crate) clock: &'a mut Clock,
    /// The buckling cases on a nonlinear case's end tangent, analysed with the load cases.
    pub(crate) buckled: Vec<crate::results::BucklingResults>,
}

/// End state of a nonlinear static case saved for a nonlinear direct history that continues it
/// (`continue_from`).
pub(crate) struct ContinuedHistory {
    pub(crate) stage: Option<std::sync::Arc<HistoryStage>>,
    /// Joint displacements, counted from the static end when staged.
    pub(crate) u: Vec<f64>,
    /// Carried static loads of the continued chain at its reached level.
    pub(crate) loads: crate::loads::Loaded,
    /// Carried static right-hand side on active equations `0..n_eq`.
    pub(crate) rhs: Vec<f64>,
    /// Committed memory of `Law::Memory` components at the continued case's end (when `laws.memory`).
    pub(crate) kept: Option<crate::structure::laws::Kept>,
    /// Frames, shells, simplified walls, and simplified slabs carrying the continued case's geometric stiffness.
    pub(crate) geometric: Option<chain::GeometricElems>,
}

pub(crate) struct HistoryStage {
    pub source: crate::model::Id,
    pub view: crate::structure::stage::StageView,
    pub model: crate::model::Model,
}
