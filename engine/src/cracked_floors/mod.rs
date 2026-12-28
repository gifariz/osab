//! Short-term cracked floors: load cases whose floor slabs lose bending stiffness where they crack.
//!
//! A cracked case is solved as a sequence of linear analyses. Every floor shell element carries two bending
//! factors, one per local direction, starting at 1. After each analysis each factor moves 30% of the way
//! towards the cracked-section value given by the element's moment in that analysis; the case stops when the
//! largest vertical displacement changes by less than the tolerance (relative), or after the most analyses
//! allowed. The case's results are those of its last analysis (the rules
//! and where they come from are listed in docs/SOURCES.md).
//!
//! The cracked-section value of one direction, per unit width, with h the thickness, d the depth of the bars
//! in tension (bottom bars for a positive moment, top bars for a negative one), As their area (at least the
//! minimum ratio x h) and n = Es / Ec:
//! - the uncracked transformed section counts the bars as (n - 1) As; its inertia I_ut and the distance y_t
//!   from its centroid to the tension face give the cracking moment Mcr = fr I_ut / y_t;
//! - the cracked section (concrete in compression, bars as n As) has inertia I_cr;
//! - |M| <= Mcr: factor 1 (the gross section);
//! - |M| > Mcr: zeta = 1 - (Mcr / M)^2, 1 / I_e = zeta / I_cr + (1 - zeta) / I_ut, factor min(1, I_e / I_g).
//!
//! M is the average of the element's corner moments M11 (direction 1) or M22 (direction 2); the twisting
//! moment plays no part. The section counts as cracked when |M| + N I_ut / (y_t A_ut) > Mcr, N the average
//! in-plane force per unit width in that direction (tension positive) and A_ut the uncracked transformed
//! section's area: its tension-face stress M y_t / I_ut + N / A_ut reaching fr; the cracked value then
//! follows M alone. The element is analysed with m11 and m22 times these factors and m12 times their
//! mean. Direction 1 bars are the outer layer (d = h - cover - bar / 2), direction 2 bars the inner one
//! (d = h - cover - 3 bar / 2), unless the settings swap them. With designed bars, the other face's designed
//! bars of the same direction count as compression bars at their layer's depth: (n - 1) A's in the uncracked
//! and in the cracked transformed section (given bars on the other face do not count).

mod case;
mod combos;
mod dependents;
mod design;
mod elements;
mod rigid_vertical;
mod together;

use std::collections::{HashMap, HashSet};

use osab_solver::model::LoadCase;
use osab_solver::results::CaseResults;
use osab_solver::{Error, Id, Model, Results, RunOptions};

use combos::{cracked_combos, linear_add, others_run, plan_combos, CRACKED_ONLY};
use design::{design_floors, design_parts, with_sources};
use elements::{elements, BEAM_FACE_RATIO};
use rigid_vertical::rigid_vertical;
use together::solve_all;

pub use together::set_side_by_side;

/// Pascals per psi.
const PSI: f64 = 6894.757293168361;

/// Makes one kind of results of a model's cases again from what its run stored
/// ([`osab_solver::replay`]). A model with cracked cases replays the run of its other cases, which come
/// first in the run's order: a cracked case's results, and those of the combinations using it, are all
/// made at the run (with its cracked stiffness) and never replayed.
pub fn replay(
    model: &Model,
    replay: osab_solver::later::Replay,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<(), Error> {
    if !model.runs_a_cracked_case() {
        return osab_solver::replay(model, replay, out);
    }
    let expanded = model.with_patterns()?;
    let model = &*expanded;
    let named = model.named_by_running();
    let cases: Vec<&LoadCase> = model
        .load_cases
        .iter()
        .filter(|c| {
            c.cracked.is_some() && (!model.not_run.contains(&c.id) || named.contains(&c.id))
        })
        .collect();
    let rest = others_run(model, &cases);
    // The folder's `modes` holds the full model's first running modal case, and `other_modes` holds
    // the rest. When `others_run` drops dependent modal cases, align `modes` and `other_modes` to
    // `rest`'s own modal cases so a dependent first modal case cannot be fed into an uncracked
    // spectrum case.
    let (rest_run, _) = rest.for_run()?;
    let rest_other_modes: Vec<(Id, Vec<osab_solver::later::ModeState>)> = replay
        .other_modes
        .iter()
        .filter(|(id, _)| model.on_cracked(id).is_none())
        .cloned()
        .collect();
    let rest_modes: &[osab_solver::later::ModeState] = match rest_run.first_modal() {
        None => &[],
        Some(first) => rest_other_modes
            .iter()
            .find(|(id, _)| id == &first.id)
            .map(|(_, s)| s.as_slice())
            .unwrap_or(replay.modes),
    };
    let rest_replay = osab_solver::later::Replay {
        modes: rest_modes,
        other_modes: &rest_other_modes,
        ..replay
    };
    osab_solver::replay(&rest, rest_replay, &mut |c| {
        if c.id.0 == CRACKED_ONLY {
            Ok(())
        } else {
            out(c)
        }
    })
}

/// Collects an analysis of an already meshed model, including its cracked cases.
pub fn analyze(model: &Model) -> Result<Results, Error> {
    let mut cases = Vec::new();
    let mut result = analyze_each(model, &mut |case| {
        cases.push(case);
        Ok(())
    })?;
    result.cases = cases;
    Ok(result)
}

/// The analysis of a model with cracked cases (see the module notes); the same as
/// [`osab_solver::analyze_each`] when it has none. The other cases are analysed as usual, with the
/// cracked cases and the combinations using them set not to run; each cracked case is then solved, and
/// the combinations using it are worked out from their parts' results (Linear Add only).
pub fn analyze_each(
    model: &Model,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, Error> {
    analyze_with(model, &RunOptions::from_setters(), out)
}

/// Streams an analysis, including its cracked cases, with the supplied run settings. The cases this version
/// does not analyse are left out first (`osab_solver::leaving_out_not_analysed`), so neither the cracked
/// cases' combinations nor the other cases' run meet them.
pub fn analyze_with(
    model: &Model,
    options: &RunOptions,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, Error> {
    osab_solver::leaving_out_not_analysed(model, |m| analyze_all(m, options, out))
}

/// [`analyze_with`] for a model whose cases this version analyses.
fn analyze_all(
    model: &Model,
    options: &RunOptions,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, Error> {
    if !model.runs_a_cracked_case() {
        return osab_solver::analyze_with(model, options, out);
    }
    // The patterns written into the cases (with the beam design's live part cases, see `live_part_cases`).
    let expanded = model.with_patterns()?;
    let model = &*expanded;
    let settings = model.cracking.clone().ok_or_else(|| {
        Error::Invalid(
            "a cracked load case needs the model's cracking settings (`cracking`: covers and bar size)"
                .into(),
        )
    })?;
    let named = model.named_by_running();
    let cases: Vec<&LoadCase> = model
        .load_cases
        .iter()
        .filter(|c| {
            c.cracked.is_some() && (!model.not_run.contains(&c.id) || named.contains(&c.id))
        })
        .collect();
    let cracked: HashSet<&Id> = cases.iter().map(|c| &c.id).collect();
    let mut combos = cracked_combos(model, &cracked);
    // Those with a case that does not run have no results; the run's note names them.
    let unsolved = model.unsolved_combinations();
    combos.retain(|c| !unsolved.contains(&c.id));
    let combo_plan = plan_combos(model, &combos)?;
    if let Some(d) = &settings.designed {
        let _ = design_parts(model, d)?;
    }
    // Post-run combinations that are not in `not_run` (plus any nested combo they need).
    let after_combos = {
        let mut active: HashSet<&Id> = combo_plan
            .after
            .iter()
            .filter(|c| !model.not_run.contains(&c.id))
            .map(|c| &c.id)
            .collect();
        loop {
            let before = active.len();
            for c in &combo_plan.after {
                if !active.contains(&c.id) {
                    continue;
                }
                for i in &c.items {
                    if let Some(id) = &i.combo {
                        if combo_plan.after.iter().any(|x| &x.id == id) {
                            active.insert(id);
                        }
                    }
                }
            }
            if active.len() == before {
                break;
            }
        }
        combo_plan
            .after
            .iter()
            .copied()
            .filter(|c| active.contains(&c.id))
            .collect::<Vec<_>>()
    };
    // Results the post-run combinations need, kept from the earlier runs.
    let mut needed: HashSet<Id> = HashSet::new();
    for c in &after_combos {
        for i in &c.items {
            if let Some(id) = i.case.as_ref().or(i.combo.as_ref()) {
                needed.insert(id.clone());
            }
        }
    }
    // Rigid vertical elements: the cracked cases and their slab design on a model whose columns, braces and
    // walls do not shorten (the other cases and the dependents run as modelled).
    let raw_model = model;
    let stiffened;
    let stiff = if settings.rigid_vertical {
        stiffened = rigid_vertical(model);
        &stiffened
    } else {
        model
    };
    let mut design_notes: Vec<String> = Vec::new();
    let mut slab_design = None;
    let mut beam_design = None;
    // Designed bars: the slab design of the floors first (its own analysis of the design combinations).
    let (designed, designed_beams) = match &settings.designed {
        Some(d) => {
            let (floors, _, _, _) = elements(stiff, &settings, None, None)?;
            let (steel, beams) = design_floors(options, stiff, &settings, d, &floors)?;
            let combos = d
                .combos
                .iter()
                .map(|c| c.to_string())
                .collect::<Vec<_>>()
                .join(", ");
            design_notes.push(format!(
                "Cracked cases: floor bars from the slab design ({} floor elements, combinations {combos})",
                steel.len(),
            ));
            let (_, design_cases) = design_parts(stiff, d)?;
            let design_cases = with_sources(stiff, design_cases);
            let floor_areas: HashSet<&Id> = floors
                .iter()
                .filter_map(|e| match e {
                    elements::Element::Floor { area, .. } => Some(&stiff.areas[*area].id),
                    _ => None,
                })
                .collect();
            let beam_frames: HashSet<&Id> = floors
                .iter()
                .filter_map(|e| match e {
                    elements::Element::Beam { frame, .. } => Some(&stiff.frames[*frame].id),
                    _ => None,
                })
                .collect();
            for c in &stiff.load_cases {
                if !design_cases.contains(&c.id) {
                    continue;
                }
                let stages = c.stages();
                if stages.is_empty() {
                    continue;
                }
                let mut changed_areas: HashSet<&Id> = HashSet::new();
                let mut changed_beams: HashSet<&Id> = HashSet::new();
                for stage in stages {
                    let Some(parts) = &stage.parts else {
                        continue;
                    };
                    for (ch, part) in stage.change.iter().zip(&parts.change) {
                        if stiff.area_section(&ch.section).is_some() {
                            for id in &part.areas {
                                if floor_areas.contains(id) {
                                    changed_areas.insert(id);
                                }
                            }
                        }
                        if !beam_frames.is_empty() && stiff.section(&ch.section).is_some() {
                            for id in &part.frames {
                                if beam_frames.contains(id) {
                                    changed_beams.insert(id);
                                }
                            }
                        }
                    }
                }
                if !changed_areas.is_empty() {
                    let n = changed_areas.len();
                    design_notes.push(format!(
                        "Warning: slab design: a stage of {} changes the section of {n} {}; their bars are designed with the section the model gives them",
                        c.id,
                        if n == 1 { "area" } else { "areas" },
                    ));
                }
                if !changed_beams.is_empty() {
                    let n = changed_beams.len();
                    design_notes.push(format!(
                        "Warning: slab design: a stage of {} changes the section of {n} {}; their bars are designed with the section the model gives them",
                        c.id,
                        if n == 1 { "beam" } else { "beams" },
                    ));
                }
            }
            if !beams.is_empty() {
                design_notes.push(format!(
                    "Cracked cases: beam bars from the beam design at the middle of each beam element's clear part, or at the output station nearest the middle of an element partly inside an end offset when its frame has output stations ({} beam elements, combinations {combos}; pattern live load factor {})",
                    beams.len(),
                    d.pattern_live_factor,
                ));
                let failed: Vec<String> = beams
                    .iter()
                    .filter_map(|b| b.failed.as_ref().map(|w| format!("{} ({w})", b.element)))
                    .collect();
                if !failed.is_empty() {
                    design_notes.push(format!(
                        "Warning: cracked cases: {} beam element{} cannot carry the forces of every design combination (bars from the others; a face left without bars cracks with {} x b x h): {}{}",
                        failed.len(),
                        if failed.len() == 1 { "" } else { "s" },
                        BEAM_FACE_RATIO,
                        failed.iter().take(20).cloned().collect::<Vec<_>>().join(", "),
                        if failed.len() > 20 {
                            format!(" and {} more", failed.len() - 20)
                        } else {
                            String::new()
                        }
                    ));
                }
            }
            slab_design = Some(steel.clone());
            beam_design = Some(beams.clone());
            (
                Some(
                    steel
                        .into_iter()
                        .map(|s| (s.element.clone(), s))
                        .collect::<HashMap<_, _>>(),
                ),
                Some(
                    beams
                        .into_iter()
                        .map(|b| (b.element.clone(), b))
                        .collect::<HashMap<_, _>>(),
                ),
            )
        }
        None => (None, None),
    };
    let mut kept: HashMap<Id, CaseResults> = HashMap::new();
    let rest = others_run(model, &cases);
    let empty = Id(CRACKED_ONLY.to_string());
    let asked = match &options.at_run {
        osab_solver::Setting::Live => osab_solver::later::at_run(),
        osab_solver::Setting::Value(kinds) => kinds.clone(),
    };
    let all_asked = osab_solver::later::Kind::ALL
        .iter()
        .all(|k| asked.contains(k));
    let mut results = if !after_combos.is_empty() && !all_asked {
        options.with_all_results(|full_opts| {
            osab_solver::analyze_with(&rest, full_opts, &mut |mut c| {
                if c.id == empty {
                    return Ok(());
                }
                if c.step.is_none() && needed.contains(&c.id) {
                    kept.insert(c.id.clone(), c.clone());
                }
                if !asked.contains(&osab_solver::later::Kind::Frames) {
                    c.frames.clear();
                }
                if !asked.contains(&osab_solver::later::Kind::Shells) {
                    c.shells.clear();
                }
                if !asked.contains(&osab_solver::later::Kind::Stories) {
                    c.joint_drifts.clear();
                    c.story_drifts.clear();
                    c.story_forces.clear();
                    c.diaphragm_cm.clear();
                    c.diaphragm_accelerations.clear();
                }
                if !asked.contains(&osab_solver::later::Kind::Piers) {
                    c.pier_forces.clear();
                    c.spandrel_forces.clear();
                }
                out(c)
            })
        })?
    } else {
        osab_solver::analyze_with(&rest, options, &mut |c| {
            if c.id == empty {
                return Ok(());
            }
            if c.step.is_none() && needed.contains(&c.id) {
                kept.insert(c.id.clone(), c.clone());
            }
            out(c)
        })?
    };
    let ran_cracked: Vec<String> = cases
        .iter()
        .filter(|c| model.not_run.contains(&c.id))
        .map(|c| c.id.to_string())
        .collect();
    if !ran_cracked.is_empty() {
        let note = format!(
            "Load cases set not to run that run for the cases that continue them or take their stiffness: {}",
            ran_cracked.join(", ")
        );
        if !results.notes.contains(&note) {
            results.notes.push(note);
        }
    }
    let model = stiff;
    results.notes.extend(design_notes);
    if let Some(steel) = slab_design {
        results.slab_design = steel;
    }
    if let Some(beams) = beam_design {
        results.beam_design = beams;
    }
    let (elems, left_out, beams_left_out, not_considered) =
        elements(model, &settings, designed.as_ref(), designed_beams.as_ref())?;
    if elems.is_empty() && not_considered > 0 {
        let what = if settings.crack_beams {
            "floors and beams"
        } else {
            "floors"
        };
        return Err(Error::Invalid(format!(
            "cracked cases: none of the {what} is considered in cracking ({not_considered} could crack). Select the              {what} that should crack and set Assign > Floor / Beam Cracking to Yes (in a model file:              \"cracking\": true on those areas and frames)"
        )));
    }
    if elems.is_empty() {
        return Err(Error::Invalid(format!(
            "cracked cases: no floor or beam can crack (cracking needs horizontal concrete shell floors, or with crack_beams horizontal rectangular concrete beams, whose material has type concrete and f'c){}",
            if left_out.is_empty() {
                String::new()
            } else {
                format!("; materials without them: {}", left_out.join(", "))
            }
        )));
    }
    if !left_out.is_empty() {
        results.notes.push(format!(
            "Warning: floors{} of material {} keep their full stiffness in cracked cases (no concrete type or no f'c; orthotropic materials do not crack)",
            if settings.crack_beams { " and beams" } else { "" },
            left_out.join(", ")
        ));
    }
    if !beams_left_out.is_empty() {
        results.notes.push(format!(
            "Warning: beams of section {} keep their full stiffness in cracked cases (not a rectangle)",
            beams_left_out.join(", ")
        ));
    }
    let mut ends = HashMap::new();
    // The factors need each analysis's shell forces, and results worked out later from displacements
    // would use the uncracked stiffness: a cracked case's results are all made at the run.
    options.with_all_results(|options| {
        solve_all(
            options,
            model,
            &cases,
            &elems,
            &settings,
            &needed,
            &mut kept,
            &mut ends,
            &mut results,
            out,
        )
    })?;
    dependents::run_dependents(
        options,
        raw_model,
        &cases,
        &elems,
        &ends,
        &combo_plan.in_dep_run,
        &needed,
        &mut kept,
        &mut results,
        out,
    )?;
    // Combinations using cracked cases or mixing dependents with other cases, each after the
    // combinations it uses (model order otherwise).
    let mut done: HashSet<Id> = HashSet::new();
    while done.len() < after_combos.len() {
        let before = done.len();
        for c in &after_combos {
            if done.contains(&c.id) {
                continue;
            }
            let ready = c.items.iter().all(|i| match (&i.case, &i.combo) {
                (_, Some(id)) => !after_combos.iter().any(|x| &x.id == id) || done.contains(id),
                _ => true,
            });
            if !ready {
                continue;
            }
            let r = linear_add(c, &kept)?;
            kept.insert(c.id.clone(), r.clone());
            done.insert(c.id.clone());
            out(r)?;
        }
        if done.len() == before {
            return Err(Error::Invalid(
                "combinations using cracked cases refer to each other in a loop".into(),
            ));
        }
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn others_run_leaves_station_cases_empty_without_dependents() {
        let model: Model = serde_json::from_value(json!({
            "version": 3,
            "materials": [{"id": "C", "E": 30000.0, "nu": 0.2, "fc": 30.0}],
            "sections": [],
            "frames": [],
            "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.2}],
            "nodes": [
                {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0, "restraints": [true, true, true, true, true, true]},
                {"id": "2", "x": 4.0, "y": 0.0, "z": 0.0, "restraints": [true, true, true, true, true, true]},
                {"id": "3", "x": 4.0, "y": 4.0, "z": 0.0, "restraints": [true, true, true, true, true, true]},
                {"id": "4", "x": 0.0, "y": 4.0, "z": 0.0, "restraints": [true, true, true, true, true, true]}
            ],
            "areas": [{"id": "A1", "nodes": ["1", "2", "3", "4"], "section": "S"}],
            "load_patterns": [{"id": "D", "type": "dead"}],
            "load_cases": [
                {"id": "OTHER", "loads": [{"pattern": "D", "scale": 1.0}]},
                {"id": "CR", "cracked": {}, "loads": [{"pattern": "D", "scale": 1.0}]}
            ]
        }))
        .unwrap();
        let cases: Vec<&LoadCase> = model
            .load_cases
            .iter()
            .filter(|c| c.cracked.is_some())
            .collect();
        let rest = others_run(&model, &cases);
        assert!(rest.station_cases.is_empty());
    }
}
