//! OSAB mesh step: turns drawn objects into analysis elements and maps them back to their objects.
//!
//! `StandardMesher` is OSAB's own implementation of the solver's `Mesher` trait; the engine runs it
//! for the command line, the app and the web build. A second mesher implements the same trait
//! (docs/EXTENDING.md, section 1; example in `engine/tests/mesher.rs`). How this one fills the map
//! back is in `build.rs`.

#![allow(
    clippy::needless_range_loop,
    clippy::neg_cmp_op_on_partial_ord,
    clippy::type_complexity
)]

mod build;
mod kernel;
mod prepass;
pub mod sections;
mod transfer;
mod tri;

pub use build::{default_size, hinge_damping_segments, mesh};
pub use osab_solver::results::Meshed;
pub use prepass::stiff_zone;
pub use sections as section;
pub use sections::aisc;

// Short paths for the modules' own use (`crate::geom` and so on).
use kernel::{arrange, boxes, geom, grade, hanging, mapped, points, rect};
use prepass::stored;
use transfer::{nulls, panels};

use osab_solver::results::Mesher;
use osab_solver::{Error, Model};

/// The standard mesher: [`mesh`] behind the `Mesher` trait, so the engine can run it or another.
pub struct StandardMesher;

impl Mesher for StandardMesher {
    fn mesh(&self, model: &Model) -> Result<Meshed, Error> {
        mesh(model)
    }
}

/// The analysis model of a mesh step as a model file (`osab mesh -o`): every area marked as one element
/// (`"mesh": "none"`), so that solving the file meshes nothing again and keeps its joints, elements and frame
/// pieces as they are. The acceptance checks that name what this model no longer has (a frame in pieces, a
/// capacity-only hinge) are left out: the file would be refused with them.
pub fn analysis_file(model: &osab_solver::Model) -> osab_solver::Model {
    let mut m = model.clone();
    for a in &mut m.areas {
        a.mesh = Some(osab_solver::model::AreaMesh::Word(
            osab_solver::model::AreaMeshWord::None,
        ));
    }
    if let Some(mut acceptance) = m.acceptance.take() {
        acceptance.checks.retain(|c| {
            let checks = vec![c.clone()];
            m.acceptance = Some(osab_solver::model::Acceptance { checks });
            m.check_drawn_acceptance().is_ok()
        });
        m.acceptance = Some(acceptance);
    }
    m
}
