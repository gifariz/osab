//! Element stiffness blocks over whole joints, and their assembly.

use std::collections::HashMap;

use super::element::{Element, Elements, Group, Order};
use crate::dof::{DofMap, NDF};
use crate::numerics::resources::Resources;
use crate::rigid::Ties;
use crate::sparse::SymMatrix;

/// A stiffness matrix over whole nodes (6 DOFs each), already carried over to the nodes' carriers
/// (rigid-body and diaphragm masters), so it assembles straight into the equations.
#[derive(Clone)]
pub(crate) struct Block {
    /// Carrier node of each group of 6 rows.
    pub(crate) nodes: Vec<usize>,
    /// Row-major, 6n x 6n.
    pub(crate) k: Vec<f64>,
}

impl Block {
    pub(crate) fn carried(nodes: &[usize], k: Vec<f64>, ties: &Ties) -> Block {
        let (nodes, k) = ties.carry(nodes, k);
        Block { nodes, k }
    }

    pub(crate) fn size(&self) -> usize {
        NDF * self.nodes.len()
    }

    /// DOF index (carrier node * 6 + d) of row or column `a`.
    pub(crate) fn dof(&self, a: usize) -> usize {
        self.nodes[a / NDF] * NDF + a % NDF
    }
}

/// Where the entries of blocks land in matrices on one pattern, worked out once per list of carrier joints
/// (a block's places depend on its joints alone), for a matrix remade many times: [`Scatter::add`] adds
/// exactly what [`assemble`] adds, in the same order, without looking each entry up.
#[derive(Default)]
pub(crate) struct Scatter {
    /// The places of each list of joints met so far, by the list.
    index: HashMap<Vec<usize>, usize>,
    /// Per list: (the entry's index in the block, its place in the matrix's storage), in the order
    /// [`assemble`] adds the entries (by row, then column), only those it adds when not zero.
    places: Vec<Vec<(u32, u32)>>,
}

impl Scatter {
    /// Adds the blocks to `k` as [`assemble`] does: the same entries, each once, in the same order; each
    /// value times `scale` first when given (as a block scaled in place before [`assemble`]).
    pub(crate) fn add(
        &mut self,
        blocks: &[Block],
        map: &DofMap,
        scale: Option<f64>,
        k: &mut SymMatrix,
    ) {
        for blk in blocks {
            let at = self.places_of(blk, map, k);
            for &(e, p) in &self.places[at] {
                let v = blk.k[e as usize];
                let v = match scale {
                    Some(s) => v * s,
                    None => v,
                };
                if v != 0.0 {
                    k.add_at(p as usize, v);
                }
            }
        }
    }

    /// The index of the block's places, worked out the first time its joints are met.
    fn places_of(&mut self, blk: &Block, map: &DofMap, k: &SymMatrix) -> usize {
        if let Some(&at) = self.index.get(blk.nodes.as_slice()) {
            return at;
        }
        let size = blk.size();
        let mut places = Vec::new();
        for a in 0..size {
            let Some(ea) = map.eq[blk.dof(a)] else {
                continue;
            };
            for b in 0..size {
                let Some(eb) = map.eq[blk.dof(b)] else {
                    continue;
                };
                if ea <= eb {
                    let p = k.position(ea, eb).expect("entry inside the matrix pattern");
                    let e = u32::try_from(a * size + b).expect("a block under 2^32 entries");
                    let p = u32::try_from(p).expect("a matrix under 2^32 entries");
                    places.push((e, p));
                }
            }
        }
        self.places.push(places);
        self.index.insert(blk.nodes.clone(), self.places.len() - 1);
        self.places.len() - 1
    }
}

/// Adds the blocks' stiffness to a matrix numbered by `map`.
pub(crate) fn assemble(blocks: &[Block], map: &DofMap, k: &mut SymMatrix) {
    for blk in blocks {
        let size = blk.size();
        for a in 0..size {
            let Some(ea) = map.eq[blk.dof(a)] else {
                continue;
            };
            for b in 0..size {
                let Some(eb) = map.eq[blk.dof(b)] else {
                    continue;
                };
                // The matrix stores one triangle: (ea, eb) stands for (eb, ea) too, so each pair of
                // distinct equations is added once. Entries that land on the same equation
                // (members inside a rigid body) are all added.
                let v = blk.k[a * size + b];
                if ea <= eb && v != 0.0 {
                    k.add(ea, eb, v);
                }
            }
        }
    }
}

/// The stiffness blocks of the structure on carrier (master) DOFs, in the assembly order: frames, shells,
/// edge ties, frame-to-wall joints, the linear links' springs, then the joints' springs.
pub(crate) fn carried_blocks(elements: &Elements, ties: &Ties, resources: Resources) -> Vec<Block> {
    let mut blocks = Vec::new();
    elements.groups(Order::Assembly, &[], |group| {
        append_blocks(&mut blocks, group, ties, resources)
    });
    blocks
}

pub(super) fn carried_element<E: Element>(el: &E, ties: &Ties) -> Block {
    Block::carried(
        el.joints(),
        el.stiffness()
            .expect("a frame or shell has stiffness")
            .into_owned(),
        ties,
    )
}

pub(crate) fn append_blocks(
    blocks: &mut Vec<Block>,
    group: Group<'_>,
    ties: &Ties,
    resources: Resources,
) {
    match group {
        Group::Frames(frames) => blocks.extend(frames.iter().map(|el| carried_element(el, ties))),
        Group::Shells(shells) => {
            blocks.extend(resources.map(shells, |sh| carried_element(sh, ties)))
        }
        Group::SimplifiedWalls(walls) => {
            blocks.extend(resources.map(walls, |w| carried_element(w, ties)))
        }
        Group::SimplifiedSlabs(slabs) => {
            blocks.extend(resources.map(slabs, |s| carried_element(s, ties)))
        }
        group => group.each(|el| {
            if let Some((nodes, k)) = el.matrix() {
                blocks.push(Block::carried(nodes, k.into_owned(), ties));
            }
        }),
    }
}
