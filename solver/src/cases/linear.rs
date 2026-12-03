//! The linear cases, solved in batches and handed to the combination order.

use std::collections::HashMap;

use super::{Cases, Displacements};
use crate::dof::NDF;
use crate::later::RunState;
use crate::loads::{case_loads, LoadContext, Loaded};
use crate::memory::Plan;
use crate::model::{ComboType, Id, LoadCase};
use crate::results::ModalResults;
use crate::Error;

impl Cases<'_> {
    pub(crate) fn linear(
        &mut self,
        linear: &[(LoadCase, Option<ComboType>)],
        modal: &Option<ModalResults>,
        run_state: &mut RunState,
        plan: &Plan,
    ) -> Result<(), Error> {
        let recover = self.recover;
        let structure = recover.structure;
        let model = structure.model;
        let n_nodes = self.n_nodes;
        let periods: Vec<(f64, [f64; 6])> = modal
            .iter()
            .flat_map(|m| &m.modes)
            .filter(|md| !md.static_mode)
            .map(|md| (md.period, md.participation))
            .collect();
        // Results worked out later make the wind loads and the seismic loads again: they need the same modes.
        if crate::wind::needs_modes(model) || crate::seismic::needs_modes(model) {
            run_state.modes = modal
                .iter()
                .flat_map(|m| &m.modes)
                .map(|md| {
                    let mut shape = vec![0.0; model.nodes.len() * NDF];
                    for v in &md.shape {
                        if let Some(&j) = structure.node_index.get(&v.node) {
                            shape[j * NDF..j * NDF + NDF].copy_from_slice(&v.values.as_array());
                        }
                    }
                    crate::later::ModeState {
                        period: md.period,
                        eigenvalue: md.eigenvalue,
                        participation: md.participation,
                        static_mode: md.static_mode,
                        shape,
                    }
                })
                .collect();
        }
        // A flexible building's wind needs the modes' shapes at the analysis joints (only then made).
        let dyn_modes: Vec<crate::wind::DynMode> = if crate::wind::needs_modes(model) {
            modal
                .iter()
                .flat_map(|m| &m.modes)
                .filter(|md| !md.static_mode && md.period > 0.0)
                .map(|md| {
                    let mut shape = vec![[0.0; 2]; model.nodes.len()];
                    for v in &md.shape {
                        if let Some(x) = structure
                            .node_index
                            .get(&v.node)
                            .and_then(|&j| shape.get_mut(j))
                        {
                            *x = [v.values.ux, v.values.uy];
                        }
                    }
                    crate::wind::DynMode {
                        // The period (the frequency is filled in later in the run).
                        frequency: 1.0 / md.period,
                        participation: md.participation,
                        shape,
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        let cx = LoadContext {
            model,
            elems: &structure.frames,
            shells: &structure.shells,
            node_index: &structure.node_index,
            element_index: &structure.element_index,
            area_index: &structure.area_index,
            inactive: self.inactive,
            ties: &structure.ties,
            map: &structure.map,
            auto_restrained: &structure.restraints.auto_restrained,
            groups: &structure.groups,
            masses: &structure.masses,
            attached: &structure.attached,
            floor: &|g, p| structure.floors.at(model, &structure.groups, g, p),
            periods: &periods,
            // Given whenever a wind load needs them, also when there are none (its note then says so).
            modes: crate::wind::needs_modes(model).then_some(&dyn_modes[..]),
        };
        // The order to solve in: every case at its turn in the results' order; a one-valued combination
        // that is part of a combination with a maximum and a minimum listed before it also ahead of that
        // one (`ahead`: only its values are used then, and its messages are left for its turn).
        let linear_index: HashMap<&Id, usize> = linear
            .iter()
            .enumerate()
            .map(|(i, (c, _))| (&c.id, i))
            .collect();
        let solve_order = self.order.plan();
        for batch in solve_order.chunks(plan.batch) {
            let mut loaded: Vec<Loaded> = Vec::with_capacity(batch.len());
            let mut rhs_all = vec![0.0f64; structure.map.n_eq * batch.len()];
            for (id, ahead) in batch {
                let (case, combination) = &linear[linear_index[id]];
                self.clock.lap("cases: other");
                let mut unused = Vec::new();
                let notes: &mut Vec<String> = if *ahead { &mut unused } else { self.notes };
                let (l, rhs) = case_loads(&cx, case, *combination, notes)?;
                let r = loaded.len();
                for (e, v) in rhs.iter().enumerate() {
                    rhs_all[e * batch.len() + r] = *v;
                }
                loaded.push(l);
                self.clock.lap("cases: loads");
            }
            if let Displacements::Solve(k) = self.displacements {
                k.solve_many(&mut rhs_all, batch.len());
            }
            self.clock.lap("cases: solve");

            for (r, (l, (_, ahead))) in loaded.into_iter().zip(batch).enumerate() {
                let Loaded {
                    id,
                    combination,
                    nodal,
                    elem_loads,
                    applied_member,
                    fixed,
                    shell_loads,
                    lateral,
                    wind_response,
                } = l;
                let u = match self.displacements {
                    Displacements::Stored(rp) => {
                        let u = (rp.displacements)(&id)?;
                        if u.len() != n_nodes * NDF {
                            return Err(Error::Invalid(format!(
                                "{id}: {} displacements given, the model has {}",
                                u.len(),
                                n_nodes * NDF
                            )));
                        }
                        u
                    }
                    Displacements::Solve(_) => {
                        let mut u = vec![0.0f64; n_nodes * NDF];
                        for (kk, e) in structure.map.eq.iter().enumerate() {
                            if let Some(e) = e {
                                u[kk] = rhs_all[e * batch.len() + r];
                            }
                        }
                        structure.ties.place(&mut u);
                        structure.followers.place(&mut u);
                        u
                    }
                };

                let mut case = recover.case(
                    id,
                    combination,
                    u,
                    nodal,
                    fixed,
                    elem_loads,
                    shell_loads,
                    applied_member,
                    None,
                    false,
                );
                case.lateral_loads = lateral;
                case.wind_response = wind_response;
                self.clock.lap("cases: forces, reactions, checks");
                if *ahead {
                    self.order.ahead(&case)?;
                } else {
                    self.order.push(case, self.out)?;
                }
                self.clock.lap("cases: combinations, results handed on");
            }
        }

        Ok(())
    }
}
