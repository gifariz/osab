//! Results worked out later (see `crate::later`): the run's set-up serves requests for one kind of results of a
//! load case or one-valued combination from its displacements; nothing is factorized or solved.

use std::collections::HashMap;

use super::plan::replay_plan;
use super::setup::Setup;
use super::shown_as;
use crate::cases::chain::Chain;
use crate::dof::NDF;
use crate::loads::{case_loads, LoadContext};
use crate::model::{Id, Model};
use crate::prepare::prepare;
use crate::recovery::Recover;
use crate::results::CaseResults;
use crate::timing::Clock;
use crate::Error;

/// The cases whose end displacements results worked out later need besides a case's own ([`crate::later::RunState::named`]):
/// each nonlinear static case another continues, and the case whose geometric stiffness that one carries.
pub fn named_cases(model: &crate::Model) -> Vec<Id> {
    let case_of = |id: &Id| model.load_cases.iter().find(|c| &c.id == id);
    let level_of = |_: &Id| 1.0;
    let chain = Chain {
        case: &case_of,
        level: &level_of,
    };
    let kept = chain.kept(model.load_cases.iter());
    model
        .load_cases
        .iter()
        .filter(|c| kept.contains(&c.id))
        .map(|c| c.id.clone())
        .collect()
}

/// Works out results of a model's cases after its run, from their displacements (see [`crate::later`]):
/// the run's set-up is made (no factorization, no solve) and `session` is called with the function that
/// works a kind of a case out. `state` is the run's [`crate::results::Results::run_state`] (needed with P-Delta from
/// loads, and where the run plated floors after its factorization).
pub fn with_results_context(
    model: &Model,
    state: Option<&crate::later::RunState>,
    session: &mut dyn FnMut(&crate::later::Derive) -> Result<(), Error>,
) -> Result<(), Error> {
    let options = crate::RunOptions::from_setters();
    let mut clock = Clock::new();
    let (prepared, mut notes) = prepare(model)?;
    let model = &prepared;
    let mut setup = Setup::build(model, &mut notes, &mut clock, &options, None)?;
    let plan = replay_plan(&options);
    setup.structure.resources.factor_cap = crate::Setting::Value(plan.threads);
    let _legacy_limits = options.expose_limits(setup.structure.resources);
    let mut mass_springs = vec![[0.0f64; NDF]; setup.n_nodes];
    setup.structure.restore(
        &mut setup.stiffness,
        state,
        &mut mass_springs,
        &mut setup.first_order,
        setup.n_nodes,
    )?;
    let structure = &setup.structure;
    let recover = Recover::new(structure, &setup.at_run, &mass_springs, &mut notes);
    let n_nodes = model.nodes.len();
    let inactive = model.dimension.inactive();
    let floor = |g: &crate::diaphragm::Level, p: (f64, f64)| {
        structure.floors.at(model, &structure.groups, g, p)
    };
    let run_modes = state.map_or(&[][..], |s| &s.modes[..]);
    let replay_periods: Vec<(f64, [f64; 6])> = run_modes
        .iter()
        .filter(|md| !md.static_mode)
        .map(|md| (md.period, md.participation))
        .collect();
    // A flexible building's wind needs the modes' shapes (only then made).
    let replay_modes: Vec<crate::wind::DynMode> = if crate::wind::needs_modes(model) {
        run_modes
            .iter()
            .filter(|md| !md.static_mode && md.period > 0.0)
            .map(|md| crate::wind::DynMode {
                frequency: 1.0 / md.period,
                participation: md.participation,
                shape: md.shape.chunks(6).map(|u| [u[0], u[1]]).collect(),
            })
            .collect()
    } else {
        Vec::new()
    };
    let cx = LoadContext {
        model,
        elems: &structure.frames,
        shells: &structure.shells,
        simplified_walls: &structure.simplified_walls,
        simplified_slabs: &structure.simplified_slabs,
        node_index: &structure.node_index,
        element_index: &structure.element_index,
        area_index: &structure.area_index,
        inactive,
        ties: &structure.ties,
        map: &structure.map,
        auto_restrained: &structure.restraints.auto_restrained,
        groups: &structure.groups,
        masses: &structure.masses,
        attached: &structure.attached,
        floor: &floor,
        periods: &replay_periods,
        // Given whenever a wind load needs them, also when there are none (its note then says so).
        modes: crate::wind::needs_modes(model).then_some(&replay_modes[..]),
    };
    let linear_index: HashMap<&Id, usize> = setup
        .linear
        .iter()
        .enumerate()
        .map(|(i, (c, _))| (&c.id, i))
        .collect();
    // Cases that continue another (`cases::chain`): the levels from the run's state, the kept end
    // displacements from it too.
    let case_of = |id: &Id| linear_index.get(id).map(|&i| &setup.linear[i].0);
    let level_of = |id: &Id| state.map_or(1.0, |s| s.level(id));
    let chain = Chain {
        case: &case_of,
        level: &level_of,
    };
    let end_of = |id: &Id| -> Result<&[f64], Error> {
        state
            .and_then(|s| s.named.iter().find(|(c, _)| c == id))
            .map(|(_, u)| &u[..])
            .ok_or_else(|| {
                Error::Invalid(format!(
                    "results worked out later: the end state of load case {id} is needed (the run's state)"
                ))
            })
    };
    let derive = |id: &Id,
                  kind: crate::later::Kind,
                  u: &[f64],
                  at: Option<f64>|
     -> Result<CaseResults, Error> {
        // A history case's sample (a snapshot): its displacements with its pattern loads at that time (`at`).
        if let Some(hc) = model.history_cases.iter().find(|c| &c.id == id) {
            if hc.is_fast() {
                return Err(Error::Invalid(format!(
                    "{id}: a nonlinear modal history has every kind of results made by its run: none is worked out again from its displacements"
                )));
            }
            if u.len() != n_nodes * NDF {
                return Err(Error::Invalid(format!(
                    "{id}: {} displacements given, the model has {}",
                    u.len(),
                    n_nodes * NDF
                )));
            }
            let t = at.unwrap_or(0.0);
            let mut lc = crate::model::LoadCase {
                id: id.clone(),
                ..Default::default()
            };
            for l in &hc.loads {
                let (Some(loads), Some(f)) = (&l.loads, &l.function) else {
                    continue;
                };
                let curve = model
                    .time_functions
                    .iter()
                    .find(|x| &x.id == f)
                    .and_then(crate::cases::history::function::Curve::of)
                    .ok_or_else(|| {
                        Error::Invalid(format!("{id}: time function {f} has no values"))
                    })?;
                let s = crate::cases::history::function::Signal::of(model, hc, l, curve, l.scale);
                lc.add(loads, s.at(t, false));
            }
            let (l, _) = case_loads(&cx, &lc, None, &mut Vec::new())?;
            return Ok(recover.kind(l, u, kind, false));
        }
        let Some(&i) = linear_index.get(id) else {
            return Err(Error::Invalid(format!(
                "{id}: not a load case or a combination with one value"
            )));
        };
        if u.len() != n_nodes * NDF {
            return Err(Error::Invalid(format!(
                "{id}: {} displacements given, the model has {}",
                u.len(),
                n_nodes * NDF
            )));
        }
        let (case, combination) = &setup.linear[i];
        // Laws with memory are never worked out again from displacements: the run makes every kind of such a
        // case (and of a case on its end stiffness) and keeps it.
        if structure.laws.as_ref().is_some_and(|l| l.memory)
            && (case.nonlinear.is_some() || case.stiffness_from.is_some())
        {
            return Err(Error::Invalid(format!(
                "{id}: a case with plastic link laws (or on the end stiffness of one) has every kind of results \
                 made by its run: none is worked out again from its displacements"
            )));
        }
        // A nonlinear static case: by its laws, with its loads at the level its results are at; with P-Delta
        // from loads, on the first-order frames and shells.
        let nonlinear = case.nonlinear.is_some();
        // A linear case on a nonlinear static case's end tangent: like one, its own loads (no level).
        let on_tangent = case.stiffness_from.as_ref().and_then(case_of);
        // Under P-Delta from loads, a linear case on the unstressed stiffness: first order (P-Delta from the
        // mass stays).
        let unstressed = !case.stiffness.is_model()
            && match structure.pd_method {
                crate::model::PDeltaMethod::None => false,
                crate::model::PDeltaMethod::Mass => false,
                crate::model::PDeltaMethod::Loads => setup.first_order.is_some(),
            };
        let first_order = setup
            .first_order
            .as_ref()
            .filter(|_| nonlinear || on_tangent.is_some() || unstressed);
        let cx_first = first_order.map(|f| LoadContext {
            elems: &f.frames,
            shells: &f.shells,
            simplified_walls: &f.simplified_walls,
            simplified_slabs: &f.simplified_slabs,
            ..cx
        });
        let cx = cx_first.as_ref().unwrap_or(&cx);
        let level = at.unwrap_or_else(|| state.map_or(1.0, |s| s.level(id)));
        let continued = Chain::continues(case).and_then(case_of);
        let (l, _) = if continued.is_some() {
            chain.loads(cx, case, level)?
        } else if nonlinear && level != 1.0 {
            case_loads(cx, &case.scaled(level), *combination, &mut Vec::new())?
        } else {
            case_loads(cx, case, *combination, &mut Vec::new())?
        };
        let base = match &setup.first_order {
            Some(f) => (
                &f.frames[..],
                &f.shells[..],
                &f.simplified_walls[..],
                &f.simplified_slabs[..],
            ),
            None => (
                &structure.frames[..],
                &structure.shells[..],
                &structure.simplified_walls[..],
                &structure.simplified_slabs[..],
            ),
        };
        // With its own P-Delta, on its frames, shells, simplified walls and simplified slabs with
        // the geometric stiffness at `u`.
        let with_pd = crate::cases::nonlinear_static::own_p_delta(case).then(|| {
            let (frames, shells, walls, slabs) = base;
            crate::cases::pdelta::with_geometry(
                &Default::default(),
                frames,
                shells,
                walls,
                slabs,
                u,
                &l.fixed,
                &l.elem_loads,
            )
        });
        // Continued without it: the geometric stiffness it keeps.
        let kept_from = continued.or(on_tangent);
        let with_pd = match (with_pd, kept_from.and_then(|n| chain.geometry_source(n))) {
            (Some(own), _) => Some(own),
            (None, Some(s)) => Some(chain.source_elements(
                &Default::default(),
                cx,
                base.0,
                base.1,
                base.2,
                base.3,
                s,
                end_of(&s.id)?,
            )?),
            (None, None) => None,
        };
        let own = match &with_pd {
            Some((frames, shells, walls, slabs)) => {
                Some(recover.with_elements(frames, shells, walls, slabs, true))
            }
            None => first_order.map(|f| {
                recover.with_elements(
                    &f.frames,
                    &f.shells,
                    &f.simplified_walls,
                    &f.simplified_slabs,
                    false,
                )
            }),
        };
        // On the end tangent: the laws on their stiffness in the named case's set at its end.
        let set = match on_tangent {
            Some(n) => {
                let end = end_of(&n.id)?;
                Some(
                    structure
                        .laws
                        .as_ref()
                        .map_or_else(Default::default, |laws| laws.set_at(end, None)),
                )
            }
            None => None,
        };
        let own = match (&set, own) {
            (Some((set, slopes)), Some(own)) => Some(own.frozen(set, slopes)),
            (Some((set, slopes)), None) => Some(
                recover
                    .with_elements(
                        &structure.frames,
                        &structure.shells,
                        &structure.simplified_walls,
                        &structure.simplified_slabs,
                        structure.pd_method == crate::model::PDeltaMethod::Loads,
                    )
                    .frozen(set, slopes),
            ),
            (None, own) => own,
        };
        let own = if unstressed {
            let first = match first_order {
                Some(f) => recover.with_elements(
                    &f.frames,
                    &f.shells,
                    &f.simplified_walls,
                    &f.simplified_slabs,
                    false,
                ),
                None => recover.with_elements(
                    &structure.frames,
                    &structure.shells,
                    &structure.simplified_walls,
                    &structure.simplified_slabs,
                    false,
                ),
            };
            Some(first)
        } else {
            own
        };
        Ok(own
            .as_ref()
            .unwrap_or(&recover)
            .kind(l, u, kind, nonlinear || on_tangent.is_some()))
    };
    let derive_shown = |id: &Id, kind: crate::later::Kind, u: &[f64], at: Option<f64>| {
        derive(id, kind, u, at).map(|mut c| {
            shown_as(&mut c);
            c
        })
    };
    session(&derive_shown)
}
