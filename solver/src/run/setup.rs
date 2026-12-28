//! The structure and case list needed to plan a run.

use crate::cases::stiffness::Stiffness;
use crate::combine;
use crate::later::{Kind, Replay};
use crate::model::{ComboType, LoadCase, Model};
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
    /// With P-Delta from loads and a nonlinear static case: the frames and shells before the preset
    /// changed them (kept by `cases::pdelta::run` or `Structure::restore`).
    pub(crate) first_order: Option<crate::cases::first_order::FirstOrder>,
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
        let mut structure = structure;
        structure.stations = crate::recovery::stations::layouts(&structure);
        Ok(Self {
            at_run,
            n_nodes,
            structure,
            stiffness: Stiffness { blocks },
            inactive,
            linear,
            first_order: None,
        })
    }
}
