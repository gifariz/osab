//! Frame section shapes (Define > Frame Sections): a shape's dimensions become the numbers the solver
//! reads (A, I22, I33, I23, J, As2, As3, the box and the centroid's place in it). The mesh step does this
//! for every section with a `shape` before the analysis; the app asks for the same numbers (command
//! `section`) to show them and to draw the shape.
//!
//! The rules (docs/phases/SECTION_SHAPES_PLAN.md, checks in docs/SOURCES.md):
//! - A, I22, I33, I23 and the centroid are the exact integrals of the shape (circles exact).
//! - Shear areas: As = I² / ∫ Q²/b, integrated over 50 strips across the shape, each strip with its
//!   own area (its width averaged over the strip).
//! - J: Saint-Venant torsion, the warping function solved by quadratic triangles on a mesh of the shape,
//!   circles taken as 24-sided polygons; a steel pipe is the polar moment of that polygon ring.
//! - Composite shapes are transformed to their steel: concrete counts with Ec/Es in A, I and the shear
//!   areas, and with Gc/Gs in J; their self weight is each material's own area times its own weight.
//!
//! Coordinates in the section plane are [h, v]: h along local 3 (the width), v along local 2 (the
//! depth), from the middle of the section's box. I33 = ∫ v² dA, I22 = ∫ h² dA, I23 = ∫ h v dA.

use osab_solver::Error;

pub mod aisc;
mod api;
mod outline;
mod properties;
mod resolve;
mod shape;
mod torsion;

pub use api::{section_list, section_value, SectionRequest};
pub use properties::{properties, properties_in, MaterialValues, SectionProps};
pub use resolve::{metres, resolve};
pub use shape::Shape;

fn bad(msg: impl Into<String>) -> Error {
    Error::Invalid(msg.into())
}
