//! Analysis result types, case combinations and stored results.
//!
//! The mesher interface lives here too: the [`Mesher`] trait and its output [`Meshed`] sit in `types.rs`
//! beside [`MeshInfo`], the mesh step's record in the results. The solver is the crate every other crate
//! builds on, so the engine takes any mesher through this trait and a mesher needs only the solver;
//! `osab_mesh::StandardMesher` is the standard one.

pub mod combine;
pub mod later;
pub mod monitors;
pub(crate) mod parts;
mod types;

pub use types::{
    station_layout, BucklingMode, BucklingResults, CaseResults, CaseSteps, ComponentValues,
    CrackedBeam, CrackedFactors, DesignedBeam, DesignedSteel, DiaphragmCentre, Disp,
    ElementResults, Equilibrium, FailedCase, FiberExtreme, FiberWallValues, Force, HistoryColumn,
    HistoryRecord, Instability, JointDrift, LateralLoad, LinkDeformation, LoadParticipation,
    MeshElement, MeshInfo, MeshJoint, Meshed, Mesher, ModalResults, Mode, NodeValues, PDeltaShape,
    PierForce, PierSection, Results, Saved, ShellCorner, ShellResults, SoilPressure, SpandrelForce,
    SpandrelSection, StageMark, Station, Step, StepRecord, StoryDrift, StoryForce, WindResponse,
    SHELL_NAMES, STATION_NAMES,
};
