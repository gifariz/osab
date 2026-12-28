//! A load case's loads: joint loads, member loads and their fixed-end forces.

pub(crate) mod frames;
pub(crate) mod rhs;
pub mod seismic;
pub(crate) mod user_wind;
pub mod wind;

use std::collections::HashMap;

use crate::axes;
use crate::dof::{DofMap, NDF};
use crate::elements::{self, frame, LocalLoad};
use crate::loads::frames::resolve;
use crate::loads::rhs::carried_forces;
use crate::model::{ComboType, FrameLoad, Id, LoadCase, LoadDir, Model, DOF_NAMES};
use crate::results::{LateralLoad, WindResponse};
use crate::rigid::Ties;
use crate::structure::frame_el::Elem;
use crate::structure::shell_el::ShellEl;
use crate::structure::simplified_slab_el::SimplifiedSlabEl;
use crate::structure::simplified_wall_el::SimplifiedWallEl;
use crate::Error;

/// A load on a DOF restrained automatically counts (and the DOF keeps its equation) when it is above this
/// fraction of the case's largest joint force.
pub(crate) const LOADED_FREE: f64 = 1e-9;

/// The eccentricity overwrites and the exposure widths of the automatic loads at a story or on a diaphragm the model does
/// not have (left over when it was deleted): the loads are made without them. Each as pattern, story and diaphragm.
pub(crate) fn left_over_rows(model: &Model) -> [Vec<String>; 2] {
    let mut rows = [Vec::new(), Vec::new()];
    let mut add = |of: usize, pattern: &Id, story: &Id, diaphragm: &Id| {
        let row = format!("load pattern {pattern}: {story}, {diaphragm}");
        if !model.has_floor(story, diaphragm) && !rows[of].contains(&row) {
            rows[of].push(row);
        }
    };
    for set in model.load_sets() {
        for l in &set.seismic_loads {
            let code = l.code.iter().flat_map(|c| &c.ecc_overrides);
            for o in code.chain(l.spectrum.iter().flat_map(|c| &c.ecc_overrides)) {
                add(0, &l.pattern, &o.story, &o.diaphragm);
            }
        }
        for l in &set.auto_wind {
            for w in &l.code.widths {
                add(1, &l.pattern, &w.story, &w.diaphragm);
            }
        }
    }
    rows
}

/// A member load's resultant: a force through a point with a couple.
#[derive(Debug, Clone, Copy)]
pub struct Resultant {
    /// The frame element it loads.
    pub frame: usize,
    pub at: [f64; 3],
    pub force: [f64; 3],
    pub couple: [f64; 3],
}

/// A load case's loads, kept from building the right-hand side to recovering the forces.
#[derive(Clone)]
pub(crate) struct Loaded {
    pub(crate) id: Id,
    pub(crate) combination: Option<ComboType>,
    /// Joint loads per DOF (node * 6 + d).
    pub(crate) nodal: Vec<f64>,
    pub(crate) elem_loads: Vec<Vec<LocalLoad>>,
    /// The member loads' resultants, for the equilibrium check.
    pub(crate) applied_member: Vec<Resultant>,
    /// Fixed-end forces of each member.
    pub(crate) fixed: Vec<[f64; 12]>,
    /// Each area's loads at its joints (6 per joint; empty without loads), for the story cuts.
    pub(crate) shell_loads: Vec<Vec<f64>>,
    /// The automatic lateral loads per pattern, story and diaphragm, for the results.
    pub(crate) lateral: Vec<crate::results::LateralLoad>,
    /// The KDS wind patterns' response per story, for the results.
    pub(crate) wind_response: Vec<crate::results::WindResponse>,
}

/// What a load case's loads need from the analysis set-up.
pub(crate) struct LoadContext<'a> {
    pub(crate) model: &'a Model,
    pub(crate) elems: &'a [Elem],
    pub(crate) shells: &'a [ShellEl],
    pub(crate) simplified_walls: &'a [SimplifiedWallEl],
    pub(crate) simplified_slabs: &'a [SimplifiedSlabEl],
    pub(crate) node_index: &'a HashMap<&'a Id, usize>,
    pub(crate) element_index: &'a HashMap<&'a Id, usize>,
    pub(crate) area_index: &'a HashMap<&'a Id, usize>,
    pub(crate) inactive: &'static [usize],
    pub(crate) ties: &'a Ties,
    pub(crate) map: &'a DofMap,
    pub(crate) auto_restrained: &'a [bool],
    pub(crate) groups: &'a [crate::diaphragm::Level],
    pub(crate) masses: &'a [[f64; NDF]],
    pub(crate) attached: &'a [bool],
    pub(crate) floor: crate::diaphragm::FloorAt<'a>,
    /// Each mode's period and participation factors (for seismic loads with the period from the modes;
    /// empty before the modal case).
    pub(crate) periods: &'a [(f64, [f64; 6])],
    /// The modal case's modes (a flexible building's wind).
    pub(crate) modes: Option<&'a [crate::wind::DynMode]>,
}

/// A load case's loads (joint loads, member loads and their fixed-end forces, area loads) and its
/// right-hand side on the equations.
pub(crate) fn case_loads(
    cx: &LoadContext,
    case: &LoadCase,
    combination: Option<ComboType>,
    notes: &mut Vec<String>,
) -> Result<(Loaded, Vec<f64>), Error> {
    // Self-weight (the load case's multiplier) becomes ordinary loads.
    let case = &cx.model.with_self_weight(case);
    let mut nodal = vec![0.0f64; cx.model.nodes.len() * NDF];
    user_wind(cx, case, &mut nodal, notes)?;
    let mut lateral = automatic_seismic(cx, case, &mut nodal, notes)?;
    let wind_response = automatic_wind(cx, case, &mut nodal, &mut lateral, notes)?;
    joint_loads(cx, case, &mut nodal)?;
    let shell_loads = area_loads(cx, case, &mut nodal)?;
    let (elem_loads, applied_member) = frame_loads(cx, case)?;
    let fixed = fixed_end_forces(cx.elems, &elem_loads);

    let loaded = Loaded {
        id: case.id.clone(),
        combination,
        nodal,
        elem_loads,
        applied_member,
        fixed,
        shell_loads,
        lateral,
        wind_response,
    };
    let rhs = right_hand_side(cx, &loaded)?;
    Ok((loaded, rhs))
}

fn user_wind(
    cx: &LoadContext,
    case: &LoadCase,
    nodal: &mut [f64],
    notes: &mut Vec<String>,
) -> Result<(), Error> {
    let LoadContext {
        model,
        groups,
        masses,
        attached,
        floor,
        ..
    } = *cx;
    // User wind loads, as joint loads (no joint is added).
    for w in &case.wind_loads {
        let loads = crate::diaphragm::wind_joint_loads(
            model, groups, masses, attached, floor, &case.id, w, notes,
        )?;
        for (n, f) in loads {
            for (d, v) in f.iter().enumerate() {
                nodal[n * NDF + d] += v;
            }
        }
    }
    Ok(())
}

fn automatic_seismic(
    cx: &LoadContext,
    case: &LoadCase,
    nodal: &mut [f64],
    notes: &mut Vec<String>,
) -> Result<Vec<LateralLoad>, Error> {
    let LoadContext {
        model,
        groups,
        masses,
        periods,
        ..
    } = *cx;
    // Automatic seismic loads, as joint loads.
    let mut lateral = Vec::new();
    for sl in &case.seismic_loads {
        let (loads, line, rows) =
            crate::seismic::joint_loads_and_rows(model, groups, masses, periods, sl)?;
        lateral.extend(rows);
        if !notes.contains(&line) {
            notes.push(line);
        }
        for (n, f) in loads {
            for (d, v) in f.iter().enumerate() {
                nodal[n * NDF + d] += v;
            }
        }
    }
    Ok(lateral)
}

fn automatic_wind(
    cx: &LoadContext,
    case: &LoadCase,
    nodal: &mut [f64],
    lateral: &mut Vec<LateralLoad>,
    notes: &mut Vec<String>,
) -> Result<Vec<WindResponse>, Error> {
    let LoadContext {
        model,
        groups,
        masses,
        modes,
        ..
    } = *cx;
    let mut wind_response = Vec::new();
    // Automatic wind loads, as joint loads.
    for aw in &case.auto_wind {
        let dynamics = modes.map(|modes| crate::wind::Dynamics { modes, masses });
        let (loads, line, warning, rows) =
            crate::wind::joint_loads_and_rows(model, groups, aw, dynamics.as_ref())?;
        lateral.extend(rows);
        wind_response.extend(crate::wind::response(model, groups, aw, dynamics.as_ref())?);
        for l in std::iter::once(line).chain(warning) {
            if !notes.contains(&l) {
                notes.push(l);
            }
        }
        for (n, f) in loads {
            for (d, v) in f.iter().enumerate() {
                nodal[n * NDF + d] += v;
            }
        }
    }
    Ok(wind_response)
}

fn joint_loads(cx: &LoadContext, case: &LoadCase, nodal: &mut [f64]) -> Result<(), Error> {
    let LoadContext {
        model,
        node_index,
        inactive,
        ..
    } = *cx;
    // Direct nodal loads.
    for l in &case.node_loads {
        let n = node_index[&l.node];
        for (d, v) in l.as_array().iter().enumerate() {
            if inactive.contains(&d) && *v != 0.0 {
                return Err(Error::Invalid(format!(
                    "load case {}: node {} has an out-of-plane load ({}) in {}",
                    case.id,
                    l.node,
                    crate::model::FORCE_NAMES[d],
                    model.dimension.name()
                )));
            }
            nodal[n * NDF + d] += v;
        }
    }
    Ok(())
}

fn area_loads(
    cx: &LoadContext,
    case: &LoadCase,
    nodal: &mut [f64],
) -> Result<Vec<Vec<f64>>, Error> {
    let LoadContext {
        model,
        shells,
        simplified_walls,
        simplified_slabs,
        area_index,
        inactive,
        ..
    } = *cx;
    // Uniform area loads become corner forces q * int(N dA) (consistent loads); they have the same
    // resultant and moment as the load, so the equilibrium check stays exact.
    let mut shell_loads: Vec<Vec<f64>> = vec![Vec::new(); model.areas.len()];
    if case.area_loads.is_empty() {
        return Ok(shell_loads);
    }
    let by_area: Vec<(u8, usize)> = if simplified_walls.is_empty() && simplified_slabs.is_empty() {
        Vec::new()
    } else {
        let mut map = vec![(0, 0); model.areas.len()];
        for (i, sh) in shells.iter().enumerate() {
            map[sh.area] = (0, i);
        }
        for (i, sw) in simplified_walls.iter().enumerate() {
            map[sw.area] = (1, i);
        }
        for (i, ss) in simplified_slabs.iter().enumerate() {
            map[ss.area] = (2, i);
        }
        map
    };
    for l in &case.area_loads {
        let ai = area_index[&l.area];
        let (ax, nodes, load_arm, kind, idx) = if by_area.is_empty() {
            let sh = &shells[ai];
            (sh.shell.axes, sh.nodes.as_slice(), sh.load_arm, 0, ai)
        } else {
            let (kind, idx) = by_area[ai];
            match kind {
                1 => {
                    let sw = &simplified_walls[idx];
                    (sw.wall.axes, sw.nodes.as_slice(), sw.load_arm, 1, idx)
                }
                2 => {
                    let ss = &simplified_slabs[idx];
                    (ss.slab.axes, ss.nodes.as_slice(), ss.load_arm, 2, idx)
                }
                _ => {
                    let sh = &shells[idx];
                    (sh.shell.axes, sh.nodes.as_slice(), sh.load_arm, 0, idx)
                }
            }
        };
        let q = match l.dir {
            LoadDir::X => [l.q, 0.0, 0.0],
            LoadDir::Y => [0.0, l.q, 0.0],
            LoadDir::Z => [0.0, 0.0, l.q],
            LoadDir::L1 => axes::scale(ax[0], l.q),
            LoadDir::L2 => axes::scale(ax[1], l.q),
            LoadDir::L3 => axes::scale(ax[2], l.q),
        };
        if let Some(d) = inactive
            .iter()
            .find(|&&d| d < 3 && q[d].abs() > 1e-12 * l.q.abs())
        {
            return Err(Error::Invalid(format!(
                "load case {}: area load on {} has an out-of-plane ({}) part in {}",
                case.id,
                l.area,
                ["X", "Y", "Z"][*d],
                model.dimension.name()
            )));
        }
        let corner_forces: Vec<[f64; 3]> = match kind {
            1 => simplified_walls[idx].wall.area_load(q).to_vec(),
            2 => simplified_slabs[idx].slab.area_load(q).to_vec(),
            _ => shells[idx].shell.area_load(q),
        };
        let own = &mut shell_loads[ai];
        own.resize(NDF * nodes.len(), 0.0);
        for (k, f) in corner_forces.iter().enumerate() {
            let n = nodes[k];
            for d in 0..3 {
                nodal[n * NDF + d] += f[d];
                own[k * NDF + d] += f[d];
            }
            // On a mid-plane away from the joints, the load also turns the joint.
            if let Some(e) = load_arm {
                let m = axes::cross(e, *f);
                for d in 0..3 {
                    nodal[n * NDF + 3 + d] += m[d];
                    own[k * NDF + 3 + d] += m[d];
                }
            }
        }
    }
    Ok(shell_loads)
}

fn frame_loads(
    cx: &LoadContext,
    case: &LoadCase,
) -> Result<(Vec<Vec<LocalLoad>>, Vec<Resultant>), Error> {
    let LoadContext {
        model,
        elems,
        element_index,
        inactive,
        ..
    } = *cx;
    // Member loads resolved into local directions.
    let mut elem_loads: Vec<Vec<LocalLoad>> = vec![Vec::new(); elems.len()];
    let mut applied_member = Vec::new();
    for ml in &case.frame_loads {
        let ei = element_index[ml.frame()];
        let el = &elems[ei];
        let xi = el.start;
        let (g, local) = resolve(ml, &el.geo, &el.axes, el.props.l, el.load_scale());
        if let Some(d) = inactive
            .iter()
            .find(|&&d| d < 3 && g[d].abs() > 1e-12 * axes::dot(g, g).sqrt())
        {
            return Err(Error::Invalid(format!(
                "load case {}: member load on element {} has an out-of-plane ({}) part in {}",
                case.id,
                ml.frame(),
                ["X", "Y", "Z"][*d],
                model.dimension.name()
            )));
        }
        elem_loads[ei].extend(local);
        // Resultant, for the equilibrium check: with the load's integrals i0 = sum of w and
        // i1 = sum of s w along the member (s from end i), F = g i0 through end i with the couple
        // e1 x g i1 (about the origin M = xi x g i0 + e1 x g i1).
        let l = el.props.l;
        let s = el.load_scale();
        let (a, b) = match *ml {
            FrameLoad::Uniform { from, to, .. } | FrameLoad::Trapezoidal { from, to, .. } => {
                (from.map_or(0.0, |d| d * s), to.map_or(l, |d| d * s))
            }
            FrameLoad::Point { .. } => (0.0, 0.0),
        };
        let (i0, i1) = match *ml {
            FrameLoad::Uniform { w, .. } => elements::distributed_part(w, w, a, b, 0.0, l),
            FrameLoad::Trapezoidal { w1, w2, .. } => {
                elements::distributed_part(w1, w2, a, b, 0.0, l)
            }
            FrameLoad::Point { p, at, .. } => (p, p * at * s),
        };
        let f = axes::scale(g, i0);
        applied_member.push(Resultant {
            frame: ei,
            at: xi,
            force: f,
            couple: axes::scale(axes::cross(el.axes[0], g), i1),
        });
    }
    Ok((elem_loads, applied_member))
}

fn fixed_end_forces(elems: &[Elem], elem_loads: &[Vec<LocalLoad>]) -> Vec<[f64; 12]> {
    elems
        .iter()
        .zip(elem_loads)
        .map(|(el, loads)| {
            if loads.is_empty() {
                [0.0; 12]
            } else if frame::hinged_inside(&el.props, &el.rel) {
                frame::hinged_fixed_end_forces(&el.props, &el.rel, loads)
            } else {
                frame::fixed_end_forces(&el.props, loads)
            }
        })
        .collect()
}

fn right_hand_side(cx: &LoadContext, loaded: &Loaded) -> Result<Vec<f64>, Error> {
    let LoadContext {
        model,
        elems,
        ties,
        map,
        auto_restrained,
        ..
    } = *cx;
    let forces = carried_forces(elems, ties, loaded, model.nodes.len());
    let largest = forces.total.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let mut rhs = vec![0.0f64; map.n_eq];
    for (kk, &v) in forces.joint.iter().enumerate() {
        match map.eq[kk] {
            Some(e) => rhs[e] = forces.total[kk],
            // A load is kept off automatic restraints before the equations are numbered (the pre-pass in
            // `analyze_run`); one below `LOADED_FREE` of the case's largest force is ignored there and here.
            None if auto_restrained[kk] && v.abs() > LOADED_FREE * largest => {
                return Err(Error::LoadOnUnstiffDof {
                    case: loaded.id.clone(),
                    node: model.nodes[kk / NDF].id.clone(),
                    dof: DOF_NAMES[kk % NDF],
                })
            }
            None => {}
        }
    }
    Ok(rhs)
}
