use std::collections::{HashMap, HashSet};

use osab_design::concrete::cracked_section::floor_factors;
use osab_solver::model::cracking::CrackedCase;
use osab_solver::model::{AreaModifiers, FrameModifiers, LoadCase};
use osab_solver::results::CaseResults;
use osab_solver::{Error, Id, Model, Reanalysis, RunOptions};

use super::elements::{beam_points, no_clear_length, Element};

/// How much of the way to the new value a factor moves after each analysis.
pub const STEP: f64 = 0.3;
/// The model with only load case `case` (as a plain linear case), each cracking element's bending
/// modifiers times its factors (a beam's I33).
pub(super) fn one_case(
    model: &Model,
    case: &LoadCase,
    elems: &[Element],
    factors: &[[f64; 2]],
) -> Model {
    let mut m = model.clone();
    let mut c = case.clone();
    c.cracked = None;
    m.load_cases = vec![c];
    m.load_combinations.clear();
    m.spectrum_cases.clear();
    m.buckling_cases.clear();
    m.history_cases.clear();
    m.clear_modal();
    m.not_run.clear();
    let (areas, frames) = modifiers(model, elems, factors);
    for (i, md) in areas {
        m.areas[i].modifiers = md;
    }
    for (i, md) in frames {
        m.frames[i].modifiers = md;
    }
    m
}

type Modifiers = (Vec<(usize, AreaModifiers)>, Vec<(usize, FrameModifiers)>);

pub(super) fn modifiers(model: &Model, elems: &[Element], factors: &[[f64; 2]]) -> Modifiers {
    let mut areas = Vec::new();
    let mut frames = Vec::new();
    for (e, f) in elems.iter().zip(factors) {
        match e {
            Element::Floor { area, .. } => {
                let mut md = model.areas[*area].modifiers;
                md.m11 *= f[0];
                md.m22 *= f[1];
                md.m12 *= (f[0] + f[1]) / 2.0;
                areas.push((*area, md));
            }
            Element::Beam { frame, .. } => {
                let mut md = model.frames[*frame].modifiers;
                md.I33 *= f[0];
                frames.push((*frame, md));
            }
        }
    }
    (areas, frames)
}

/// Largest vertical displacement of any joint.
fn largest_uz(r: &CaseResults) -> f64 {
    r.displacements
        .iter()
        .map(|d| d.values.uz.abs())
        .fold(0.0, f64::max)
}

/// A solved cracked case: its last analysis's results, the factors that analysis used, the number of
/// analyses, whether it converged, and (by story) each story's analyses until it settled.
pub(super) type Solved = (
    CaseResults,
    Vec<[f64; 2]>,
    usize,
    bool,
    Vec<(String, Option<usize>)>,
    Option<(usize, f64, Id)>,
);

/// The story of each cracking element (by story convergence): the story whose level lies nearest the
/// element's mean height; without stories, its height to the millimetre. Returns the stories' names and
/// each element's index into them.
fn story_groups(model: &Model, elems: &[Element]) -> (Vec<String>, Vec<usize>) {
    let z: HashMap<&Id, f64> = model.nodes.iter().map(|n| (&n.id, n.z)).collect();
    let mut names: Vec<String> = Vec::new();
    let mut of = Vec::with_capacity(elems.len());
    for e in elems {
        let zs: Vec<f64> = e
            .nodes(model)
            .iter()
            .filter_map(|n| z.get(n).copied())
            .collect();
        let zm = zs.iter().sum::<f64>() / zs.len().max(1) as f64;
        let name = model
            .stories
            .iter()
            .min_by(|p, q| (p.z - zm).abs().total_cmp(&(q.z - zm).abs()))
            .map(|st| st.id.to_string())
            .unwrap_or_else(|| format!("z = {:.3}", zm));
        let k = match names.iter().position(|x| *x == name) {
            Some(k) => k,
            None => {
                names.push(name);
                names.len() - 1
            }
        };
        of.push(k);
    }
    (names, of)
}

/// Solves one cracked case.
pub(super) fn solve_case(
    options: &RunOptions,
    model: &Model,
    case: &LoadCase,
    opts: &CrackedCase,
    elems: &[Element],
) -> Result<Solved, Error> {
    // Floor elements by their shell element's id, beams by their frame element's (the two may share ids).
    let index: HashMap<&Id, usize> = elems
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, Element::Floor { .. }))
        .map(|(k, e)| (e.id(model), k))
        .collect();
    let beam_index: HashMap<&Id, usize> = elems
        .iter()
        .enumerate()
        .filter(|(_, e)| matches!(e, Element::Beam { .. }))
        .map(|(k, e)| (e.id(model), k))
        .collect();
    // One group (the whole model) or one per story; a group's measure is its largest vertical
    // displacement (whole model), or the spread of vertical displacement over its floors' joints (a
    // story: its floors' own sag, free of the shortening of the columns and walls below).
    let (names, group) = if opts.by_story {
        story_groups(model, elems)
    } else {
        (vec![String::new()], vec![0; elems.len()])
    };
    let mut group_nodes: Vec<HashSet<&Id>> = vec![HashSet::new(); names.len()];
    for (e, &g) in elems.iter().zip(&group) {
        group_nodes[g].extend(e.nodes(model).iter());
    }
    let measure = |r: &CaseResults| -> Vec<f64> {
        if !opts.by_story {
            return vec![largest_uz(r)];
        }
        let mut lo = vec![f64::INFINITY; names.len()];
        let mut hi = vec![f64::NEG_INFINITY; names.len()];
        for d in &r.displacements {
            for (g, nodes) in group_nodes.iter().enumerate() {
                if nodes.contains(&d.node) {
                    lo[g] = lo[g].min(d.values.uz);
                    hi[g] = hi[g].max(d.values.uz);
                }
            }
        }
        lo.iter()
            .zip(&hi)
            .map(|(l, h)| if h >= l { h - l } else { 0.0 })
            .collect()
    };
    // Each element's factors after an analysis: part of the way to the values from its moments (`keep`:
    // elements whose factors stay as they are).
    let tri_quads = model
        .cracking
        .as_ref()
        .is_some_and(|c| c.triangles_as_quads);
    // Once cracked, stays cracked: each direction's most cracked value so far (1: not cracked yet).
    let lowest = std::cell::RefCell::new(vec![[1.0f64; 2]; elems.len()]);
    let next_factors = |r: &CaseResults, factors: &[[f64; 2]], keep: &dyn Fn(usize) -> bool| {
        let mut next = factors.to_vec();
        let mut lowest = lowest.borrow_mut();
        // Each factor moves part of the way to its target.
        let mut step = |e: usize, t: [f64; 2]| {
            for dir in 0..2 {
                // A direction that has cracked never goes back to a stiffer value than its most cracked one: the
                // targets only go down, so the factors settle (no cycle between two states).
                let target = if opts.stay_cracked {
                    lowest[e][dir] = lowest[e][dir].min(t[dir]);
                    lowest[e][dir]
                } else {
                    t[dir]
                };
                next[e][dir] += STEP * (target - next[e][dir]);
            }
        };
        for sh in &r.shells {
            let Some(&e) = index.get(&sh.element) else {
                continue;
            };
            if keep(e) {
                continue;
            }
            let Element::Floor { bottom, top, .. } = &elems[e] else {
                continue;
            };
            // A triangle as a 4-node element with its third corner repeated (`triangles_as_quads`): that
            // corner counts twice in the average.
            let w: Vec<f64> = (0..sh.corners.len())
                .map(|k| {
                    if tri_quads && sh.corners.len() == 3 && k == 2 {
                        2.0
                    } else {
                        1.0
                    }
                })
                .collect();
            let n: f64 = w.iter().sum::<f64>().max(1.0);
            let avg = |f: fn(&osab_solver::results::ShellCorner) -> f64| {
                sh.corners
                    .iter()
                    .zip(&w)
                    .map(|(c, w)| w * f(c))
                    .sum::<f64>()
                    / n
            };
            let t = floor_factors(
                bottom,
                top,
                [avg(|c| c.M11), avg(|c| c.M22)],
                [avg(|c| c.F11), avg(|c| c.F22)],
            );
            step(e, t);
        }
        // A beam: M3 at the middle of its clear length (an element partly inside an end offset with output
        // stations: at its own middle, `beam_points`); a positive M3 puts its bottom (-2) face in tension. A
        // piece wholly inside its end offsets has no clear length and keeps its stiffness.
        for fr in &r.frames {
            let Some(&e) = beam_index.get(&fr.element) else {
                continue;
            };
            if keep(e) || no_clear_length(fr) {
                continue;
            }
            let Element::Beam {
                frame, bottom, top, ..
            } = &elems[e]
            else {
                continue;
            };
            let x = beam_points(fr.length, fr.offsets, model.frames[*frame].output_stations).1;
            let forces = fr.forces_at(x);
            let m3 = forces[5];
            let t = if m3 >= 0.0 { bottom } else { top }.factor_axial(m3, forces[0]);
            step(e, [t, t]);
        }
        next
    };
    // After the last analysis: how many floor elements would still change by the tolerance or more, and the
    // largest change with its element (for the note of a case that did not converge).
    let still_moving = |r: &CaseResults, factors: &[[f64; 2]]| -> (usize, f64, Id) {
        let next = next_factors(r, factors, &|_| false);
        let mut n = 0;
        let mut worst = (0.0f64, 0usize);
        for (e, (a, b)) in next.iter().zip(factors).enumerate() {
            let d = (a[0] - b[0]).abs().max((a[1] - b[1]).abs());
            if d >= opts.tolerance {
                n += 1;
            }
            if d > worst.0 {
                worst = (d, e);
            }
        }
        (n, worst.0, elems[worst.1].id(model).clone())
    };
    // The analyses differ only in the floors' stiffness values: their equation order is made once.
    let (mut inner, _legacy_orders) = options.case_orders();
    // The analyses of the series write nothing to the run log: the case's line says how many there were.
    inner.log = Default::default();
    let mut factors = vec![[1.0, 1.0]; elems.len()];
    let mut previous: Option<Vec<f64>> = None;
    let mut previous_uz: Option<Vec<f64>> = None;
    let mut settled: Vec<Option<usize>> = vec![None; names.len()];
    let max = opts.max_iterations.max(1);
    let m = one_case(model, case, elems, &factors);
    let mut analysis = Reanalysis::new(&m, &inner)?;
    for k in 1..=max {
        let (areas, frames) = modifiers(model, elems, &factors);
        analysis.set_modifiers(&areas, &frames)?;
        let mut got = None;
        analysis.solve(&mut |c| {
            if c.id == case.id {
                got = Some(c);
            }
            Ok(())
        })?;
        let r = got.ok_or_else(|| {
            Error::Invalid(format!(
                "cracked case {}: the analysis gave no results",
                case.id
            ))
        })?;
        // Strict convergence: no floor element's factor would change by `tolerance` or more after this
        // analysis (factors have no units: an absolute change), and no joint's vertical displacement changed
        // by more than the tolerance times the largest vertical displacement since the analysis before.
        if opts.strict {
            let next = next_factors(&r, &factors, &|_| false);
            let change = next
                .iter()
                .zip(&factors)
                .flat_map(|(a, b)| [(a[0] - b[0]).abs(), (a[1] - b[1]).abs()])
                .fold(0.0, f64::max);
            let uz: Vec<f64> = r.displacements.iter().map(|d| d.values.uz).collect();
            let joints = previous_uz.as_ref().is_some_and(|p| {
                let largest = uz.iter().fold(0.0f64, |m, v| m.max(v.abs()));
                let change = uz
                    .iter()
                    .zip(p)
                    .fold(0.0f64, |m, (a, b)| m.max((a - b).abs()));
                change <= opts.tolerance * largest
            });
            let converged = change < opts.tolerance && joints;
            if converged || k == max {
                let moving = (!converged).then(|| still_moving(&r, &factors));
                return Ok((r, factors, k, converged, Vec::new(), moving));
            }
            previous_uz = Some(uz);
            factors = next;
            continue;
        }
        let d = measure(&r);
        if let Some(p) = &previous {
            for g in 0..names.len() {
                if settled[g].is_none() {
                    let ok = if p[g] == 0.0 {
                        d[g] == 0.0
                    } else {
                        (d[g] - p[g]).abs() < opts.tolerance * p[g]
                    };
                    if ok {
                        settled[g] = Some(k);
                    }
                }
            }
        }
        let converged = settled.iter().all(Option::is_some);
        if converged || k == max {
            let stories = if opts.by_story {
                names.iter().cloned().zip(settled.iter().copied()).collect()
            } else {
                Vec::new()
            };
            let moving = (!converged).then(|| still_moving(&r, &factors));
            return Ok((r, factors, k, converged, stories, moving));
        }
        previous = Some(d);
        // A settled story's factors stay as they are.
        factors = next_factors(&r, &factors, &|e| settled[group[e]].is_some());
    }
    unreachable!("the loop returns at its last analysis")
}
