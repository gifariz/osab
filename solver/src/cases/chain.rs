//! Cases that depend on a nonlinear static case:
//! a nonlinear static case that continues another (`continue_from`) starts at its end state and carries its
//! loads, so it reports totals; it keeps the geometric stiffness the named case ended with. A linear case on a
//! nonlinear static case's end tangent (`stiffness_from`) is solved for its own load on that tangent: the named
//! case's geometric stiffness and its laws' set at its end, each component on its stiffness there both ways.
//! What is carried is
//! worked out here from the named cases' end displacements and levels, the same way at the run, in the replay
//! and in results worked out later.

use std::collections::HashSet;

use crate::loads::{case_loads, LoadContext, Loaded};
use crate::model::{Geometry, Id, LoadCase};
use crate::rigid::Ties;
use crate::structure::blocks::Block;
use crate::structure::frame_el::Elem;
use crate::structure::shell_el::ShellEl;
use crate::structure::simplified_slab_el::SimplifiedSlabEl;
use crate::structure::simplified_wall_el::SimplifiedWallEl;
use crate::Error;

/// The cases of a run by id, with the levels the nonlinear static cases reached.
pub(crate) struct Chain<'a> {
    pub(crate) case: &'a dyn Fn(&Id) -> Option<&'a LoadCase>,
    pub(crate) level: &'a dyn Fn(&Id) -> f64,
}

/// Frames, shells, simplified walls, and simplified slabs carrying geometric stiffness.
pub(crate) type GeometricElems = (
    Vec<Elem>,
    Vec<ShellEl>,
    Vec<SimplifiedWallEl>,
    Vec<SimplifiedSlabEl>,
);

impl<'a> Chain<'a> {
    /// The case `case` continues from, if any.
    pub(crate) fn continues(case: &LoadCase) -> Option<&Id> {
        case.nonlinear
            .as_ref()
            .and_then(|n| n.continue_from.as_ref())
    }

    /// The loads `case` carries at `level`: those of the cases it continues from, each at its level, then its
    /// own times `level` (the case itself, scaled, when it continues none).
    pub(crate) fn total(&self, case: &LoadCase, level: f64) -> LoadCase {
        self.total_with_staged(case, level, &|_| None)
    }

    /// Like [`Chain::total`], starting from a staged end's accumulated sum whenever `staged_sum`
    /// supplies one for a case in the chain (rather than the staged case's own empty load list).
    pub(crate) fn total_with_staged(
        &self,
        case: &LoadCase,
        level: f64,
        staged_sum: &dyn Fn(&Id) -> Option<&LoadCase>,
    ) -> LoadCase {
        if let Some(sum) = staged_sum(&case.id) {
            return sum.clone();
        }
        let Some(named) = Self::continues(case).and_then(|id| (self.case)(id)) else {
            return if level == 1.0 {
                case.clone()
            } else {
                case.scaled(level)
            };
        };
        let mut total = self.total_with_staged(named, (self.level)(&named.id), staged_sum);
        total.add(case, level);
        total.id = case.id.clone();
        total.nonlinear = case.nonlinear.clone();
        total
    }

    /// The case whose end geometric stiffness is in `case`'s end tangent: itself when it has its own P-Delta;
    /// else the one the case it continues from carries (kept as it was); none from zero.
    pub(crate) fn geometry_source(&self, case: &'a LoadCase) -> Option<&'a LoadCase> {
        if case
            .nonlinear
            .as_ref()
            .is_some_and(|n| n.geometry == Geometry::PDelta)
        {
            return Some(case);
        }
        let named = Self::continues(case).and_then(|id| (self.case)(id))?;
        self.geometry_source(named)
    }
}

impl Chain<'_> {
    /// The case `case` continues or takes its stiffness from, if any.
    pub(crate) fn names(case: &LoadCase) -> Option<&Id> {
        Self::continues(case).or(case.stiffness_from.as_ref())
    }

    /// The cases whose end displacements the run keeps for the cases after them: each case another continues
    /// or takes its stiffness from, and the case whose geometric stiffness that one carries.
    pub(crate) fn kept<'c>(&self, cases: impl Iterator<Item = &'c LoadCase>) -> HashSet<Id> {
        let mut kept = HashSet::new();
        for c in cases {
            if let Some(named) = Self::names(c).and_then(|id| (self.case)(id)) {
                kept.insert(named.id.clone());
                if let Some(s) = self.geometry_source(named) {
                    kept.insert(s.id.clone());
                }
            }
        }
        kept
    }

    /// The loads on the structure that `case` carries at `level` (see [`Chain::total`]) and their right-hand
    /// side.
    pub(crate) fn loads(
        &self,
        cx: &LoadContext,
        case: &LoadCase,
        level: f64,
    ) -> Result<(Loaded, Vec<f64>), Error> {
        case_loads(cx, &self.total(case, level), None, &mut Vec::new())
    }

    /// The frames, shells, simplified walls, and simplified slabs with the geometric stiffness case `source`
    /// ended with (its end displacements `u`), from the first-order elements.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn source_elements(
        &self,
        fibers: &crate::structure::fibers::FiberLoads,
        cx: &LoadContext,
        frames: &[Elem],
        shells: &[ShellEl],
        simplified_walls: &[SimplifiedWallEl],
        simplified_slabs: &[SimplifiedSlabEl],
        source: &LoadCase,
        u: &[f64],
    ) -> Result<GeometricElems, Error> {
        let l = self.loads(cx, source, (self.level)(&source.id))?.0;
        Ok(crate::cases::pdelta::with_geometry(
            fibers,
            frames,
            shells,
            simplified_walls,
            simplified_slabs,
            u,
            &l.fixed,
            &l.elem_loads,
        ))
    }
}

/// The blocks of `frames`, then `shells`, then `simplified_walls`, then `simplified_slabs` as they are (carried).
pub(crate) fn blocks_of(
    frames: &[Elem],
    shells: &[ShellEl],
    simplified_walls: &[SimplifiedWallEl],
    simplified_slabs: &[SimplifiedSlabEl],
    ties: &Ties,
) -> Vec<Block> {
    frames
        .iter()
        .map(|el| {
            Block::carried(
                &el.nodes,
                el.k_global.iter().flatten().copied().collect(),
                ties,
            )
        })
        .chain(
            shells
                .iter()
                .map(|sh| Block::carried(&sh.nodes, sh.k_global.clone(), ties)),
        )
        .chain(
            simplified_walls
                .iter()
                .map(|sw| Block::carried(&sw.nodes, sw.k_global.clone(), ties)),
        )
        .chain(
            simplified_slabs
                .iter()
                .map(|ss| Block::carried(&ss.nodes, ss.k_global.clone(), ties)),
        )
        .collect()
}
