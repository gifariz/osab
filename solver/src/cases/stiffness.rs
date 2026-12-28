//! Carried stiffness blocks, their assembly, and the factors used by the cases.

use std::collections::HashSet;

use crate::constraints::followers::Followers;
use crate::dof::NDF;
use crate::later::RunState;
use crate::model::{PDeltaMethod, DOF_NAMES};
use crate::results::Instability;
use crate::sparse::{Factor, Mended, SymMatrix};
use crate::structure::blocks::{assemble, Block};
use crate::structure::plating::{deck_joints, plate_at};
use crate::structure::Structure;
use crate::timing::Clock;
use crate::Error;

/// Pivot ratio below which the run notes the digits lost (10 of 16: results there keep about 6). Fewer lost
/// digits are normal in buildings (stiff walls next to slender members) and are not reported. It must
/// stay above the pivot test's limit (1e-12, `sparse.rs`):
/// a smaller pivot is replaced, so a note below that limit could never appear.
const ILL_CONDITIONED: f64 = 1e-10;

pub(crate) struct Stiffness {
    pub(crate) blocks: Vec<Block>,
}

/// Only a run that solves cases holds a matrix and a factor.
pub(crate) struct Factorized {
    pub(crate) matrix: SymMatrix,
    pub(crate) factor: Factor,
    pub(crate) held: Vec<usize>,
    free_held: Vec<usize>,
    pub(crate) mend: bool,
    mended: Vec<Mended>,
}

pub(crate) enum Change<'a> {
    Plate(&'a HashSet<usize>),
    /// The geometric stiffness at a nonlinear case's end state (P-Delta from loads: each frame's axial force,
    /// the displacements for the shells): the hand-over of its end tangent to the cases that follow.
    Geometric {
        axial: &'a [f64],
        u: &'a [f64],
        assemble_blocks: bool,
    },
}

impl Stiffness {
    /// Apply the element changes in place. A later request uses the geometric stiffness only for recovery.
    pub(crate) fn refresh(&mut self, structure: &mut Structure, change: Change<'_>) {
        match change {
            Change::Plate(at) => {
                plate_at(
                    at,
                    &mut structure.shells,
                    &mut self.blocks,
                    structure.frames.len(),
                    &structure.ties,
                );
                structure.followers =
                    Followers::new(&structure.shells, &structure.restraints.auto_restrained);
            }
            Change::Geometric {
                axial,
                u,
                assemble_blocks,
            } => {
                for (i, (el, p)) in structure.frames.iter_mut().zip(axial).enumerate() {
                    el.props.pd = *p;
                    el.stiffen();
                    if assemble_blocks {
                        let flat: Vec<f64> = el.k_global.iter().flatten().copied().collect();
                        self.blocks[i] = Block::carried(&el.nodes, flat, &structure.ties);
                    }
                }
                for (i, sh) in structure.shells.iter_mut().enumerate() {
                    let kg = sh.geometric(u);
                    for (a, b) in sh.k_global.iter_mut().zip(kg) {
                        *a += b;
                    }
                    if assemble_blocks {
                        self.blocks[structure.frames.len() + i] =
                            Block::carried(&sh.nodes, sh.k_global.clone(), &structure.ties);
                    }
                }
                let sw_base = structure.frames.len() + structure.shells.len();
                for (i, sw) in structure.simplified_walls.iter_mut().enumerate() {
                    let kg = sw.geometric(u);
                    for (a, b) in sw.k_global.iter_mut().zip(kg) {
                        *a += b;
                    }
                    if assemble_blocks {
                        self.blocks[sw_base + i] =
                            Block::carried(&sw.nodes, sw.k_global.clone(), &structure.ties);
                    }
                }
                let ss_base = sw_base + structure.simplified_walls.len();
                for (i, ss) in structure.simplified_slabs.iter_mut().enumerate() {
                    let kg = ss.geometric(u);
                    for (a, b) in ss.k_global.iter_mut().zip(kg) {
                        *a += b;
                    }
                    if assemble_blocks {
                        self.blocks[ss_base + i] =
                            Block::carried(&ss.nodes, ss.k_global.clone(), &structure.ties);
                    }
                }
            }
        }
    }

    fn reassemble(&self, structure: &Structure, stiffness: &mut SymMatrix) {
        *stiffness = SymMatrix::with_resources(structure.map.pattern.clone(), structure.resources);
        assemble(&self.blocks, &structure.map, stiffness);
    }

    pub(crate) fn factorize(
        &mut self,
        structure: &mut Structure,
        run_state: &mut RunState,
        notes: &mut Vec<String>,
        clock: &mut Clock,
    ) -> Result<Factorized, Error> {
        let model = structure.model;
        let mut stiffness =
            SymMatrix::with_resources(structure.map.pattern.clone(), structure.resources);
        assemble(&self.blocks, &structure.map, &mut stiffness);
        clock.lap("analysis: assembly");
        // An unstable structure (a direction without stiffness) stops the analysis, or goes on with a tiny
        // stiffness in each such direction (`mended`: the equations, also of the factorizations with
        // P-Delta), as the model asks.
        let mend = model.on_instability == crate::model::OnInstability::Continue;
        let mut mended: Vec<crate::sparse::Mended> = Vec::new();
        let factorize = |stiffness: &SymMatrix| {
            if mend {
                let (k, cond, found) = stiffness.factorize_mended();
                Ok((k, cond, found))
            } else {
                stiffness.factorize().map(|(k, cond)| (k, cond, Vec::new()))
            }
        };
        let first = factorize(&stiffness);
        let at = match &first {
            Ok((_, _, found)) => deck_joints(found, &structure.shells, &structure.map),
            Err(_) => deck_joints(
                &stiffness.factorize_mended().2,
                &structure.shells,
                &structure.map,
            ),
        };
        let factorized = if at.is_empty() {
            first
        } else {
            drop(first);
            self.refresh(structure, Change::Plate(&at));
            let mut plated: Vec<usize> = at.iter().copied().collect();
            plated.sort_unstable();
            run_state.plated = plated;
            self.reassemble(structure, &mut stiffness);
            let again = factorize(&stiffness);
            // The note names the joints the plate now holds: those not mended again.
            if let Ok((_, _, found)) = &again {
                let still: std::collections::HashSet<usize> = found
                    .iter()
                    .map(|m| structure.map.locate(m.equation).0)
                    .collect();
                let mut ids: Vec<String> = at
                    .iter()
                    .filter(|n| !still.contains(n))
                    .map(|&n| model.nodes[n].id.to_string())
                    .collect();
                if !ids.is_empty() {
                    ids.sort();
                    let more = ids.len().saturating_sub(20);
                    ids.truncate(20);
                    notes.push(format!(
                            "Directions without stiffness at joints of Membrane floors (members that can turn there): held by the floors' vanishing plate stiffness: {}{}",
                            ids.join(", "),
                            if more > 0 { format!(" and {more} more") } else { String::new() }
                        ));
                }
            }
            again
        };
        let factorized = factorized.map(|(k, cond, found)| {
            mended = found;
            (k, cond)
        });
        // The equations mended in the factor now in use, and the loaded directions almost nothing
        // holds (with mass they would be modes of hours): the modal case holds them.
        let free_held: Vec<usize> = structure
            .loaded_free
            .iter()
            .filter_map(|x| structure.map.eq[x.0])
            .collect();
        let held: Vec<usize> = mended
            .iter()
            .map(|m| m.equation)
            .chain(free_held.iter().copied())
            .collect();
        clock.lap("analysis: factorization");
        let k = match factorized {
            Err(eq) => {
                let (node, d) = structure.map.locate(eq);
                // With gaps or hooks the linear stiffness has their effective stiffness only: say so.
                if structure.laws.is_some() {
                    return Err(Error::Invalid(format!(
                        "structure is unstable (a mechanism) at node {}, DOF {}: add supports or members; \
                         the linear stiffness, which nonlinear static cases start from, has the gaps' and \
                         hooks' effective stiffness only: give the gap or hook an effective stiffness, or let \
                         the run continue when unstable",
                        model.nodes[node].id, DOF_NAMES[d]
                    )));
                }
                return Err(Error::Unstable {
                    node: model.nodes[node].id.clone(),
                    dof: DOF_NAMES[d],
                });
            }
            Ok((k, cond)) => {
                if cond.worst_ratio < ILL_CONDITIONED {
                    let (node, d) = structure.map.locate(cond.worst_equation);
                    // The element that gives the joint the most stiffness in that direction: the
                    // one so much stiffer than the rest (where to look in the model).
                    let dof = node * NDF + d;
                    let stiffest = self
                        .blocks
                        .iter()
                        .enumerate()
                        .map(|(b, blk)| {
                            let size = blk.size();
                            let rows: Vec<usize> =
                                (0..size).filter(|&a| blk.dof(a) == dof).collect();
                            let part: f64 = rows
                                .iter()
                                .flat_map(|&a| rows.iter().map(move |&c| blk.k[a * size + c]))
                                .sum();
                            (b, part)
                        })
                        .max_by(|x, y| x.1.total_cmp(&y.1))
                        .filter(|(_, part)| *part > 0.0)
                        .map_or_else(String::new, |(b, _)| {
                            format!(
                                ": the stiffest element there is {}",
                                structure.block_name(b)
                            )
                        });
                    notes.push(format!(
                            "Ill-conditioned stiffness: about {:.0} of 16 digits lost at node {} {}{} \
                             (a very stiff or very short element next to much softer ones); results can be \
                             off by several percent, also far from this node, so check them",
                            -cond.worst_ratio.log10(),
                            model.nodes[node].id,
                            DOF_NAMES[d],
                            stiffest
                        ));
                }
                k
            }
        };
        Ok(Factorized {
            matrix: stiffness,
            factor: k,
            held,
            free_held,
            mend,
            mended,
        })
    }

    /// Factorizes the stiffness after a change that may make it indefinite: the end tangent of a nonlinear case
    /// (P-Delta), on which every linear and modal case after it runs.
    pub(crate) fn factorize_indefinite(
        &self,
        structure: &Structure,
        system: &mut Factorized,
        notes: &mut Vec<String>,
    ) -> Result<(), Error> {
        let model = structure.model;
        self.reassemble(structure, &mut system.matrix);
        // The first factor is not needed again: freed before the next is made, so only one is in
        // memory at a time.
        system.factor.free();
        let (f, _, negative, first) = if system.mend {
            let (f, found) = system.matrix.factorize_indefinite_mended();
            system.held = found
                .iter()
                .map(|m| m.equation)
                .chain(system.free_held.iter().copied())
                .collect();
            system.mended.extend(found);
            f
        } else {
            system.matrix.factorize_indefinite().map_err(|eq| {
                let (node, d) = structure.map.locate(eq);
                Error::Unstable {
                    node: model.nodes[node].id.clone(),
                    dof: DOF_NAMES[d],
                }
            })?
        };
        if let (true, Some(eq)) = (negative > 0, first) {
            let (node, _) = structure.map.locate(eq);
            notes.push(format!(
                "P-Delta: the stiffness has {negative} negative pivot(s) (the first near node {}): \
                 the structure buckles under the P-Delta load; results given anyway",
                model.nodes[node].id
            ));
        }
        system.factor = f;
        Ok(())
    }
}

impl Factorized {
    /// The equations mended in the factor, with their pivots (for the run log).
    pub(crate) fn mended(&self) -> &[Mended] {
        &self.mended
    }

    /// The equations mended in the factor (a tiny stiffness put in each).
    pub(crate) fn mended_equations(&self) -> Vec<usize> {
        self.mended.iter().map(|m| m.equation).collect()
    }

    pub(crate) fn instabilities(
        &self,
        structure: &Structure,
        notes: &mut Vec<String>,
    ) -> Vec<Instability> {
        let model = structure.model;
        // The directions without stiffness, in the model's order (each once, with the most digits lost).
        let instabilities: Vec<Instability> = if self.mended.is_empty() {
            Vec::new()
        } else {
            let mut dof_of = vec![0usize; structure.map.n_eq];
            for (kk, e) in structure.map.eq.iter().enumerate() {
                if let Some(e) = e {
                    dof_of[*e] = kk;
                }
            }
            let mut lost: std::collections::BTreeMap<usize, f64> =
                std::collections::BTreeMap::new();
            for m in &self.mended {
                let digits = lost.entry(dof_of[m.equation]).or_insert(0.0);
                *digits = digits.max(m.digits_lost());
            }
            lost.into_iter()
                .map(|(kk, digits_lost)| Instability {
                    node: model.nodes[kk / NDF].id.clone(),
                    dof: DOF_NAMES[kk % NDF],
                    digits_lost,
                })
                .collect()
        };
        if !instabilities.is_empty() {
            const LISTED: usize = 20;
            let mut list: Vec<String> = instabilities
                .iter()
                .take(LISTED)
                .map(|i| format!("{}:{} ({:.0} digits lost)", i.node, i.dof, i.digits_lost))
                .collect();
            if instabilities.len() > LISTED {
                list.push(format!(
                    "and {} more (all are listed with the results)",
                    instabilities.len() - LISTED
                ));
            }
            notes.push(format!(
            "Warning: the structure is unstable. It has no stiffness in {} direction(s) (a part that \
             is not held, or a mechanism); a tiny stiffness was put in each to continue. The \
             results of the whole structure can be wrong and are not reliable: {}",
            instabilities.len(),
            list.join(", ")
        ));
        }
        instabilities
    }
}

impl Structure<'_> {
    pub(crate) fn restore(
        &mut self,
        stiffness: &mut Stiffness,
        later_state: Option<&RunState>,
        mass_springs: &mut Vec<[f64; NDF]>,
        first_order: &mut Option<crate::cases::first_order::FirstOrder>,
        n_nodes: usize,
    ) -> Result<(), Error> {
        if let Some(state) = later_state.filter(|s| !s.plated.is_empty()) {
            if state.plated.iter().any(|&n| n >= n_nodes) {
                return Err(Error::Invalid(
                    "results worked out later: the run's state is of another model".into(),
                ));
            }
            let at: std::collections::HashSet<usize> = state.plated.iter().copied().collect();
            stiffness.refresh(self, Change::Plate(&at));
        }
        match self.pd_method {
            PDeltaMethod::None => {}
            PDeltaMethod::Mass => {
                *mass_springs = crate::pdelta::mass_springs(self.model, &self.masses)
            }
            PDeltaMethod::Loads => {
                let Some(state) = later_state else {
                    return Err(Error::Invalid(
                        "results of a P-Delta run: the run's P-Delta state is needed".into(),
                    ));
                };
                if state.axial.len() != self.frames.len() || state.u.len() != n_nodes * NDF {
                    return Err(Error::Invalid(
                        "results of a P-Delta run: the P-Delta state is of another model".into(),
                    ));
                }
                *first_order = crate::cases::first_order::FirstOrder::keep(self, None);
                stiffness.refresh(
                    self,
                    Change::Geometric {
                        axial: &state.axial,
                        u: &state.u,
                        assemble_blocks: false,
                    },
                );
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Model;
    use crate::structure::blocks::carried_blocks;

    #[test]
    fn refreshed_blocks_assemble_like_fresh_blocks() {
        let model = Model::from_json(include_str!(
            "../../../tests/benchmarks/b05_portal_frame/model.json"
        ))
        .unwrap();
        let build = || {
            Structure::build(
                &model,
                &Default::default(),
                &mut Vec::new(),
                &mut Clock::new(),
            )
            .unwrap()
        };
        let (mut structure, blocks) = build();
        let mut stiffness = Stiffness { blocks };
        let mut matrix =
            SymMatrix::with_resources(structure.map.pattern.clone(), structure.resources);
        assemble(&stiffness.blocks, &structure.map, &mut matrix);
        let bits = |m: &SymMatrix| m.values().iter().map(|v| v.to_bits()).collect::<Vec<_>>();
        let before = bits(&matrix);
        let mut axial = vec![0.0; structure.frames.len()];
        axial[1] = -125.0;
        let u = vec![0.0; model.nodes.len() * NDF];
        stiffness.refresh(
            &mut structure,
            Change::Geometric {
                axial: &axial,
                u: &u,
                assemble_blocks: true,
            },
        );
        stiffness.reassemble(&structure, &mut matrix);

        let (mut fresh, _) = build();
        fresh.frames[1].props.pd = -125.0;
        fresh.frames[1].stiffen();
        let blocks = carried_blocks(&fresh.elements(), &fresh.ties, fresh.resources);
        let mut expected = SymMatrix::new(fresh.map.pattern.clone());
        assemble(&blocks, &fresh.map, &mut expected);
        assert_ne!(bits(&matrix), before);
        assert_eq!(bits(&matrix), bits(&expected));
    }
}
