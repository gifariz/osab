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

pub use build::{default_size, mesh};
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
