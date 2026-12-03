//! Flexural design of floor slabs, element by element, for cracked load cases that use the designed bars.
//!
//! For each floor shell element and each design combination: at each corner the moments per unit width (M11,
//! M22, M12) become design moments for the bottom and top bars of directions 1 and 2 by the Wood-Armer rules;
//! each gives the required bar area per unit width by the strength design of a rectangular section (stress
//! block 0.85 f'c over beta1 c, tension controlled: bar strain at least 0.005 when the concrete reaches 0.003,
//! compression bars beyond that, at the other face's bars of the same direction, their own layer), with the
//! corner's in-plane force in that direction plus the absolute in-plane shear as an axial force; a corner's face
//! takes its own tension bars or the compression bars the other face's design needs, the larger; the element's
//! area is the mean of its corners' (each corner once, triangles too), the largest over the combinations. The
//! rules and where they come from: docs/SOURCES.md.

pub mod cracked_section;
pub mod flexure;
pub mod wood_armer;

pub use osab_solver::results::{DesignedBeam, DesignedSteel};
