//! The structure, case list and station locations needed to plan a run.

use std::collections::HashMap;

use crate::cases::stiffness::Stiffness;
use crate::combine;
use crate::elements::LocalLoad;
use crate::later::{Kind, Replay};
use crate::loads::frames::resolve;
use crate::model::{ComboType, FrameLoad, Id, LoadCase, Model};
use crate::structure::build::ReusedStructure;
use crate::structure::Structure;
use crate::timing::Clock;
use crate::Error;

pub(crate) struct Setup<'m> {
    pub(crate) at_run: Vec<Kind>,
    pub(crate) n_nodes: usize,
    pub(crate) structure: Structure<'m>,
    pub(crate) stiffness: Stiffness,
    pub(crate) inactive: &'static [usize],
    pub(crate) linear: Vec<(LoadCase, Option<ComboType>)>,
    pub(crate) points: HashMap<Id, Vec<(usize, f64)>>,
}

impl<'m> Setup<'m> {
    pub(crate) fn build(
        model: &'m Model,
        notes: &mut Vec<String>,
        clock: &mut Clock,
        options: &crate::RunOptions,
        replay: Option<&Replay<'_>>,
    ) -> Result<Self, Error> {
        Self::build_reusing(model, notes, clock, options, replay, None)
    }

    pub(crate) fn build_reusing(
        model: &'m Model,
        notes: &mut Vec<String>,
        clock: &mut Clock,
        options: &crate::RunOptions,
        replay: Option<&Replay<'_>>,
        reuse: Option<&mut ReusedStructure>,
    ) -> Result<Self, Error> {
        // The kinds of results this run works out (see `crate::later::set_at_run`); `primary` always.
        let at_run = match replay {
            Some(r) => vec![crate::later::Kind::Primary, r.kind],
            None => options.kinds(),
        };
        let n_nodes = model.nodes.len();
        let (structure, blocks) = match reuse {
            Some(cache) => Structure::build_reusing(model, options, notes, clock, Some(cache))?,
            None => Structure::build(model, options, notes, clock)?,
        };
        let inactive = model.dimension.inactive();
        // Load cases, then one-valued combinations as cases with the scaled loads.
        let mut linear: Vec<(LoadCase, Option<ComboType>)> =
            model.load_cases.iter().map(|c| (c.clone(), None)).collect();
        for c in &model.load_combinations {
            if let Some(lc) = combine::as_linear_case(model, c) {
                linear.push((lc, Some(c.kind)));
            }
        }
        // Where each case has point loads inside frames: a combination with a maximum and a minimum has
        // stations at both sides of its parts' point loads.
        let mut points: HashMap<Id, Vec<(usize, f64)>> = HashMap::new();
        for (c, _) in &linear {
            let mut at = Vec::new();
            for ml in &c.frame_loads {
                if !matches!(ml, FrameLoad::Point { .. }) {
                    continue;
                }
                let ei = structure.element_index[ml.frame()];
                let el = &structure.frames[ei];
                let l = el.props.l;
                let tol = 1e-9 * l;
                for ld in resolve(ml, &el.geo, &el.axes, l, el.load_scale()).1 {
                    match ld {
                        LocalLoad::Point { at: x, .. } if x > tol && x < l - tol => {
                            at.push((ei, x))
                        }
                        _ => {}
                    }
                }
            }
            if !at.is_empty() {
                points.insert(c.id.clone(), at);
            }
        }
        Ok(Self {
            at_run,
            n_nodes,
            structure,
            stiffness: Stiffness { blocks },
            inactive,
            linear,
            points,
        })
    }
}
