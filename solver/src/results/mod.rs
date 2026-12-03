//! Analysis result types, case combinations and stored results.
//!
//! The mesher interface lives here too: the [`Mesher`] trait and its output [`Meshed`] sit in `types.rs`
//! beside [`MeshInfo`], the mesh step's record in the results. The solver is the crate every other crate
//! builds on, so the engine takes any mesher through this trait and a mesher needs only the solver;
//! `osab_mesh::StandardMesher` is the standard one.

pub mod combine;
pub mod later;
pub(crate) mod parts;
mod types;

pub use types::{
    station_layout, CaseResults, CrackedBeam, CrackedFactors, DesignedBeam, DesignedSteel,
    DiaphragmCentre, Disp, ElementResults, Equilibrium, FailedCase, Force, Instability, JointDrift,
    LateralLoad, LoadParticipation, MeshElement, MeshInfo, MeshJoint, Meshed, Mesher, ModalResults,
    Mode, NodeValues, PDeltaShape, PierForce, PierSection, Results, ShellCorner, ShellResults,
    SpandrelForce, SpandrelSection, Station, Step, StoryDrift, StoryForce, WindResponse,
    SHELL_NAMES, STATION_NAMES,
};
