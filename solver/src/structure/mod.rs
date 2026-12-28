//! The structure the analysis solves: its elements, their stiffness blocks and the masses.
//!
//! `Structure` is built once per prepared model (`build`). The `Element` trait and the visit of
//! every element in a fixed order, `Structure::each`, are in `element`.

pub(crate) mod blocks;
pub(crate) mod build;
pub(crate) mod element;
pub(crate) mod fibers;
pub(crate) mod floors;
pub(crate) mod frame_el;
pub(crate) mod hidden;
pub(crate) mod hysteresis;
pub(crate) mod laws;
pub(crate) mod links;
pub mod mass;
pub mod numbering;
pub(crate) mod plating;
pub(crate) mod restraints;
pub(crate) mod shell_el;
pub(crate) mod simplified_slab_el;
pub(crate) mod simplified_wall_el;
pub(crate) mod springs;
pub(crate) mod stage;

use std::collections::HashMap;

use crate::constraints::followers::Followers;
use crate::diaphragm::{Level, MotionPlan};
use crate::dof::{DofMap, NDF};
use crate::links::LinearLink;
use crate::model::{Id, Model, PDeltaMethod};
use crate::numerics::resources::Resources;
use crate::rigid::{Bodies, Ties};

use floors::Floors;
use frame_el::Elem;
use hidden::{EdgeTie, WallJoint};
use restraints::Restraints;
use shell_el::ShellEl;
use simplified_slab_el::SimplifiedSlabEl;
use simplified_wall_el::SimplifiedWallEl;
use springs::JointSprings;

/// The set-up of one prepared model (see [`crate::prepare::prepare`]): its elements, built once.
pub(crate) struct Structure<'m> {
    /// The prepared model it was built from.
    pub(crate) model: &'m Model,
    /// The analysis's memory, thread and equation-ordering settings.
    pub(crate) resources: Resources,
    /// The run log (writes nothing unless the run was given one).
    pub(crate) log: crate::log::RunLog,
    /// Each joint's index by its id.
    pub(crate) node_index: HashMap<&'m Id, usize>,
    /// Each frame's end length offsets (given or automatic ones).
    pub(crate) offsets: Vec<[f64; 2]>,
    /// One element per frame, in the model's order.
    pub(crate) frames: Vec<Elem>,
    /// Shell elements (all areas when `wall_element` is `shell`, floors only when `simplified`).
    pub(crate) shells: Vec<ShellEl>,
    /// Simplified wall elements (wall areas when `wall_element` is `simplified`; empty otherwise).
    pub(crate) simplified_walls: Vec<SimplifiedWallEl>,
    /// Simplified slab elements (floor areas when `slab_element` is `simplified`; empty otherwise).
    pub(crate) simplified_slabs: Vec<SimplifiedSlabEl>,
    /// Joints tied to an area's edge, in the order of the model's edge constraints.
    pub(crate) edge_ties: Vec<EdgeTie>,
    /// Rotational springs at the wall corners frames meet.
    pub(crate) wall_joints: Vec<WallJoint>,
    /// The rigid bodies: joints joined by rigid links, each following its master (see `rigid`).
    pub(crate) bodies: Bodies,
    /// The ties: rigid bodies, rigid diaphragms and the linear links' fixed directions.
    pub(crate) ties: Ties,
    /// The linear links.
    pub(crate) linear_links: Vec<LinearLink>,
    /// Fiber sections hosted on `~hingeN` linear links (`fiber-frame`, H1).
    pub(crate) fiber_links: Vec<fibers::FiberLink>,
    /// (link, direction, index into `ties.taken`) of each fixed direction's equation, in the order taken.
    pub(crate) fixed_order: Vec<(usize, usize, usize)>,
    /// Which DOFs are held, and why.
    pub(crate) restraints: Restraints,
    /// The springs at each joint (its own, and the line and area springs lumped there).
    pub(crate) joint_springs: JointSprings,
    /// The one-sided components of the nonlinear static cases, when the model has such a case and
    /// components (gap and hook laws, one-sided springs).
    pub(crate) laws: Option<laws::Laws>,
    /// The joint DOFs that follow the membrane floors' plate stiffness.
    pub(crate) followers: Followers,
    /// The P-Delta method of the model (none when it has no P-Delta).
    pub(crate) pd_method: PDeltaMethod,
    /// The diaphragm groups: rigid and semi-rigid levels and their joints.
    pub(crate) groups: Vec<Level>,
    /// Lumped joint masses (the mass source), when anything needs them; empty otherwise.
    pub(crate) masses: Vec<[f64; NDF]>,
    /// Each diaphragm's centre of mass per story and the joint whose motion is carried there.
    pub(crate) cm_plan: MotionPlan,
    /// Joints with something attached (user wind loads tied to the nearest joint use only those).
    pub(crate) attached: Vec<bool>,
    /// The floor elements of semi-rigid levels, found under a point.
    pub(crate) floors: Floors,
    /// Each frame's index by its id.
    pub(crate) element_index: HashMap<&'m Id, usize>,
    /// Each area's index by its id.
    pub(crate) area_index: HashMap<&'m Id, usize>,
    /// DOFs nothing holds but a load reaches: (DOF, the case with the largest load there, that load).
    pub(crate) loaded_free: Vec<(usize, Id, f64)>,
    /// The equations: each DOF's equation number, in a fill-reducing order.
    pub(crate) map: DofMap,
    /// Each frame's output stations (`crate::recovery::stations`, filled by the run's set-up), `(x, side)` from
    /// its end i: every case's frame results are worked out there.
    pub(crate) stations: Vec<Vec<(f64, crate::elements::Side)>>,
}

/// Runs `make`, which may add notes to `notes`, and returns its value with a copy of the notes it added.
///
/// A part of the set-up a reanalysis keeps for its next solve keeps those notes with it; the next solve adds
/// them to its own notes at the same point instead of making the part again, so every solve's notes read like
/// a fresh run's (used for the kept builds of `build::ReusedStructure` and the kept `RecoveryPlan`).
pub(crate) fn with_added_notes<T>(
    notes: &mut Vec<String>,
    make: impl FnOnce(&mut Vec<String>) -> T,
) -> (T, Vec<String>) {
    let before = notes.len();
    let value = make(notes);
    let added = notes[before..].to_vec();
    (value, added)
}
