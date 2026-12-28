//! The first-order frames and shells of a model with P-Delta from loads, for its nonlinear static cases and its
//! unstressed linear cases.
//!
//! P-Delta from loads gives the frames and shells the geometric stiffness of the preset's axial forces, for the
//! linear and modal cases. A nonlinear static case does not use it: it is
//! solved from the first-order stiffness and its results are worked out with the first-order elements. These
//! are kept here before the preset changes them, only in a model that runs a nonlinear static case.

use crate::model::{Model, PDeltaMethod};
use crate::structure::blocks::Block;
use crate::structure::frame_el::Elem;
use crate::structure::shell_el::ShellEl;
use crate::structure::simplified_slab_el::SimplifiedSlabEl;
use crate::structure::simplified_wall_el::SimplifiedWallEl;
use crate::structure::Structure;

/// The frames, shells and simplified walls before P-Delta from loads changed them, and their blocks
/// as the run assembled them.
pub(crate) struct FirstOrder {
    pub(crate) frames: Vec<Elem>,
    pub(crate) shells: Vec<ShellEl>,
    pub(crate) simplified_walls: Vec<SimplifiedWallEl>,
    pub(crate) simplified_slabs: Vec<SimplifiedSlabEl>,
    /// The frames' blocks, then the shells', then the simplified walls', then the simplified slabs'
    /// (empty when kept for results only).
    pub(crate) blocks: Vec<Block>,
}

impl FirstOrder {
    /// Whether `model` keeps them: P-Delta from loads and a nonlinear static case or an unstressed linear
    /// case that runs.
    pub(crate) fn needed(model: &Model) -> bool {
        model
            .p_delta
            .as_ref()
            .is_some_and(|p| p.method == PDeltaMethod::Loads)
            && (model.load_cases.iter().any(|c| {
                (c.nonlinear.is_some() || !c.stiffness.is_model()) && !model.not_run.contains(&c.id)
            }) || model
                .history_cases
                .iter()
                .any(|c| c.is_nonlinear() && !model.not_run.contains(&c.id))
                || model.buckling_cases.iter().any(|c| !c.stiffness.is_model()))
    }

    /// The structure's frames and shells as they are now (before P-Delta from loads), with the first of
    /// `blocks` (theirs), when the model needs them.
    pub(crate) fn keep(structure: &Structure, blocks: Option<&[Block]>) -> Option<FirstOrder> {
        FirstOrder::needed(structure.model).then(|| {
            let n = structure.frames.len()
                + structure.shells.len()
                + structure.simplified_walls.len()
                + structure.simplified_slabs.len();
            FirstOrder {
                frames: structure.frames.clone(),
                shells: structure.shells.clone(),
                simplified_walls: structure.simplified_walls.clone(),
                simplified_slabs: structure.simplified_slabs.clone(),
                blocks: blocks.map_or_else(Vec::new, |b| {
                    b[..n]
                        .iter()
                        .map(|blk| Block {
                            nodes: blk.nodes.clone(),
                            k: blk.k.clone(),
                        })
                        .collect()
                }),
            }
        })
    }
}
