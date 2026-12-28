//! Acceptance results stored in a results folder (`acceptance.json`): derived on demand from the
//! stored primary/stories/piers/frames kinds and end-step snapshots, then cached in the folder.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use osab_design::acceptance::{
    self, AcceptanceResults, CaseData, FrameForceData, LinkForceData, PierForceData,
};
use osab_solver::later::Kind;
use osab_solver::model::acceptance::ForceTarget;
use osab_solver::model::{AcceptanceAt, AcceptanceQuantity, CapacityOver, Id};
use osab_solver::results::{ComponentValues, FiberWallValues, Mesher, StoryDrift};
use serde::Deserialize;

use super::format::io;
use super::{get_with_mesher, snapshot_kind, Coordinate, Stored, Worker};

#[derive(Deserialize)]
#[allow(non_snake_case)]
struct StoredStation {
    #[serde(default)]
    x: f64,
    #[serde(default)]
    P: f64,
    #[serde(default)]
    V2: f64,
    #[serde(default)]
    V3: f64,
    #[serde(default)]
    T: f64,
    #[serde(default)]
    M2: f64,
    #[serde(default)]
    M3: f64,
}

#[derive(Deserialize)]
struct StoredElement {
    element: Id,
    #[serde(default)]
    length: f64,
    #[serde(default)]
    stations: Vec<StoredStation>,
}

/// Number of the rules behind a stored acceptance.json: one more whenever a rule changes; another number or none is derived again.
const RULES: u64 = 4;

fn cached(cache: &Path) -> Result<Option<AcceptanceResults>, String> {
    if !cache.is_file() {
        return Ok(None);
    }
    let text = std::fs::read_to_string(cache).map_err(|e| io("read", cache, e))?;
    let value: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("{}: {e}", cache.display()))?;
    if value["rules"].as_u64() != Some(RULES) {
        return Ok(None);
    }
    serde_json::from_value(value)
        .map(Some)
        .map_err(|e| format!("{}: {e}", cache.display()))
}

fn parse_links(val: &serde_json::Value, id: &str) -> Result<Vec<LinkForceData>, String> {
    let raw: Vec<StoredElement> = val
        .get("links")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| format!("case {id}: links: {e}"))?
        .unwrap_or_default();
    Ok(raw
        .into_iter()
        .filter_map(|l| {
            let s = l.stations.first()?;
            Some(LinkForceData {
                element: l.element,
                forces: [s.P, s.V2, s.V3, s.T, s.M2, s.M3],
            })
        })
        .collect())
}

fn parse_frames(val: &serde_json::Value, id: &str) -> Result<Vec<FrameForceData>, String> {
    let raw: Vec<StoredElement> = val
        .get("frames")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| format!("case {id}: frames: {e}"))?
        .unwrap_or_default();
    Ok(raw
        .into_iter()
        .map(|f| FrameForceData {
            element: f.element,
            length: f.length,
            station_x: f.stations.iter().map(|s| s.x).collect(),
            stations: f
                .stations
                .into_iter()
                .map(|s| [s.P, s.V2, s.V3, s.T, s.M2, s.M3])
                .collect(),
        })
        .collect())
}

fn parse_piers(val: &serde_json::Value, id: &str) -> Result<Vec<PierForceData>, String> {
    val.get("pier_forces")
        .cloned()
        .map(serde_json::from_value)
        .transpose()
        .map_err(|e| format!("case {id}: pier_forces: {e}"))
        .map(Option::unwrap_or_default)
}

/// Returns the acceptance results for `stored` (reading cached `acceptance.json` when present, else
/// deriving from the stored results and writing `acceptance.json` when the model has acceptance checks
/// or component limits).
pub fn acceptance(stored: &mut Stored) -> Result<AcceptanceResults, String> {
    acceptance_with_mesher(stored, &osab_mesh::StandardMesher)
}

/// [`acceptance`] using `mesher`.
pub fn acceptance_with_mesher(
    stored: &mut Stored,
    mesher: &dyn Mesher,
) -> Result<AcceptanceResults, String> {
    let cache = stored.dir().join("acceptance.json");
    if let Some(hit) = cached(&cache)? {
        return Ok(hit);
    }

    let model = stored.model()?;
    evaluate_stored(stored, &model, mesher, true)
}

/// Evaluates acceptance on `stored` against `model` (used when limits or checks were edited
/// without re-running the analysis). When `use_cache` is true and `acceptance.json` exists,
/// reads it; otherwise computes from the stored results and writes `acceptance.json` when
/// `write_cache` is true and the model has acceptance inputs.
pub fn acceptance_for_model(
    stored: &mut Stored,
    model: &osab_solver::Model,
    use_cache: bool,
    write_cache: bool,
) -> Result<AcceptanceResults, String> {
    let cache = stored.dir().join("acceptance.json");
    if use_cache {
        if let Some(hit) = cached(&cache)? {
            return Ok(hit);
        }
    }
    evaluate_stored(stored, model, &osab_mesh::StandardMesher, write_cache)
}

fn evaluate_stored(
    stored: &mut Stored,
    model: &osab_solver::Model,
    mesher: &dyn Mesher,
    write_cache: bool,
) -> Result<AcceptanceResults, String> {
    let cache = stored.dir().join("acceptance.json");
    let hinge_targets =
        crate::acceptance::hinge_targets(mesher, model).map_err(|e| e.to_string())?;

    // Identify cases referenced by drift / residual-drift / force checks so we only derive extra kinds where needed.
    let mut drift_cases: HashSet<String> = HashSet::new();
    let mut residual_cases: HashSet<String> = HashSet::new();
    let mut pier_cases: HashSet<String> = HashSet::new();
    let mut frame_cases: HashSet<String> = HashSet::new();
    let mut gravity_end_cases: HashSet<String> = HashSet::new();
    if let Some(acc) = &model.acceptance {
        for check in &acc.checks {
            let Some(combo) = model.load_combinations.iter().find(|c| c.id == check.over) else {
                continue;
            };
            match check.quantity {
                AcceptanceQuantity::StoryDrift => {
                    for item in &combo.items {
                        if let Some(case_id) = item.case.as_ref().or(item.combo.as_ref()) {
                            if check.at == Some(AcceptanceAt::End) {
                                residual_cases.insert(case_id.0.clone());
                            } else {
                                drift_cases.insert(case_id.0.clone());
                            }
                        }
                    }
                }
                AcceptanceQuantity::Force => {
                    let has_piers = !check.piers.is_empty();
                    let has_frames = check
                        .targets
                        .iter()
                        .any(|t| matches!(t, ForceTarget::Frame { .. }));
                    for item in &combo.items {
                        let Some(case_id) = item.case.as_ref().or(item.combo.as_ref()) else {
                            continue;
                        };
                        if has_piers {
                            pier_cases.insert(case_id.0.clone());
                        }
                        if has_frames {
                            frame_cases.insert(case_id.0.clone());
                        }
                        if let Some(cf) = model
                            .history_cases
                            .iter()
                            .find(|h| h.id == *case_id)
                            .and_then(|h| h.continue_from.as_ref())
                        {
                            gravity_end_cases.insert(cf.0.clone());
                            if has_piers {
                                pier_cases.insert(cf.0.clone());
                            }
                            if has_frames {
                                frame_cases.insert(cf.0.clone());
                            }
                        }
                    }
                }
                AcceptanceQuantity::Capacity => {
                    let has_piers = model.areas.iter().any(|a| {
                        model.area_section(&a.section).is_some_and(|s| {
                            model.effective_area_hinges(a, s).iter().any(|h| {
                                model.hinge_entry(&h.property).is_some_and(|e| {
                                    e.is_capacity() && e.over() == CapacityOver::Pier
                                })
                            })
                        })
                    });
                    let has_frames = model.frames.iter().any(|f| {
                        f.hinges.iter().any(|h| {
                            model
                                .hinge_entry(&h.property)
                                .is_some_and(|e| e.is_capacity())
                        })
                    });
                    for item in &combo.items {
                        let Some(case_id) = item.case.as_ref().or(item.combo.as_ref()) else {
                            continue;
                        };
                        if has_piers {
                            pier_cases.insert(case_id.0.clone());
                        }
                        if has_frames {
                            frame_cases.insert(case_id.0.clone());
                        }
                        if let Some(cf) = model
                            .history_cases
                            .iter()
                            .find(|h| h.id == *case_id)
                            .and_then(|h| h.continue_from.as_ref())
                        {
                            gravity_end_cases.insert(cf.0.clone());
                            if has_piers {
                                pier_cases.insert(cf.0.clone());
                            }
                            if has_frames {
                                frame_cases.insert(cf.0.clone());
                            }
                        }
                    }
                }
                AcceptanceQuantity::Components => {}
            }
        }
    }

    let history_counts: HashMap<String, usize> = model
        .history_cases
        .iter()
        .map(|h| (h.id.0.clone(), h.steps.count))
        .collect();

    // Group entries in `stored.cases()` by case id.
    let n_entries = stored.cases().len();
    let mut order: Vec<String> = Vec::new();
    let mut by_id: HashMap<String, Vec<usize>> = HashMap::new();
    for i in 0..n_entries {
        let id = stored.cases()[i].id.clone();
        if !by_id.contains_key(&id) {
            order.push(id.clone());
        }
        by_id.entry(id).or_default().push(i);
    }

    let carried_map = stored
        .summary()
        .ok()
        .and_then(|s| s.get("notes").and_then(|v| v.as_array()).cloned())
        .map(|arr| {
            let notes: Vec<String> = arr
                .into_iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect();
            acceptance::parse_carried_notes(&notes)
        })
        .unwrap_or_default();

    let mut worker: Option<Worker> = None;
    let mut cases: Vec<CaseData> = Vec::with_capacity(order.len());

    for id in order {
        let indices = &by_id[&id];
        let first = &stored.cases()[indices[0]];
        let is_combination = first.combination.is_some();
        let mut cd = CaseData {
            id: Id(id.clone()),
            is_combination,
            finished: true,
            carried: carried_map.get(&Id(id.clone())).copied(),
            ..Default::default()
        };

        // Check step table if present (use the first entry that has steps).
        let step_entry = indices
            .iter()
            .copied()
            .find(|&i| stored.cases()[i].steps.is_some());
        let mut step_rows = Vec::new();
        let mut step_coord = None;
        if let Some(si) = step_entry {
            step_coord = stored.cases()[si].steps.as_ref().map(|s| s.coordinate);
            step_rows = stored.steps(si)?;
            if step_coord == Some(Coordinate::Time) {
                cd.step_times = step_rows.iter().map(|r| r.time).collect();
            }
            if let Some(&expected) = history_counts.get(&id) {
                let reached = step_rows.len().saturating_sub(1);
                if reached < expected {
                    cd.finished = false;
                }
            }
        }

        let mut has_single_entry = false;
        for &i in indices {
            let entry = &stored.cases()[i];
            if let Some(reason) = &entry.stopped {
                cd.finished = false;
                cd.stopped = Some(reason.clone());
            } else if entry.step.is_none() && entry.steps.is_none() {
                if let Some(l) = entry.level.filter(|l| *l < 1.0) {
                    cd.finished = false;
                    cd.stopped = Some(format!("at load level {l:.4}"));
                }
            }
            let step_str = entry.step.as_ref().and_then(|v| v.as_str());
            let is_min = step_str == Some("min");
            let is_max_or_single = step_str.is_none() || step_str == Some("max");
            if step_str.is_none() {
                has_single_entry = true;
            }
            if !is_min && !is_max_or_single {
                continue;
            }

            // Primary kind -> components, fiber walls, and link forces (for non-combination cases).
            if !is_combination {
                let prim = get_with_mesher(mesher, stored, i, Kind::Primary)?;
                let comps: Vec<ComponentValues> = prim
                    .get("components")
                    .cloned()
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(|e| format!("case {id}: components: {e}"))?
                    .unwrap_or_default();
                let fibers: Vec<FiberWallValues> = prim
                    .get("fiber_walls")
                    .cloned()
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(|e| format!("case {id}: fiber_walls: {e}"))?
                    .unwrap_or_default();
                let links = parse_links(&prim, &id)?;
                if is_min {
                    cd.components_min = comps;
                    cd.fiber_walls_min = fibers;
                    cd.link_forces_min = links;
                } else {
                    cd.components_max = comps;
                    cd.fiber_walls_max = fibers;
                    cd.link_forces_max = links;
                }
            }

            // Stories kind -> peak story drifts (when referenced by a peak drift check).
            if drift_cases.contains(&id) {
                let st = get_with_mesher(mesher, stored, i, Kind::Stories)?;
                let drifts: Vec<StoryDrift> = st
                    .get("story_drifts")
                    .cloned()
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(|e| format!("case {id}: story_drifts: {e}"))?
                    .unwrap_or_default();
                if is_min {
                    cd.story_drifts_min = drifts;
                } else {
                    cd.story_drifts_max = drifts;
                }
            }

            // Piers kind -> pier forces (when referenced by a force check with `piers`).
            if pier_cases.contains(&id) {
                let pr = get_with_mesher(mesher, stored, i, Kind::Piers)?;
                let piers = parse_piers(&pr, &id)?;
                if is_min {
                    cd.pier_forces_min = piers;
                } else {
                    cd.pier_forces_max = piers;
                }
            }

            // Frames kind -> frame station forces (when referenced by a force check with frame targets).
            if frame_cases.contains(&id) {
                let fr = get_with_mesher(mesher, stored, i, Kind::Frames)?;
                let frames = parse_frames(&fr, &id)?;
                if is_min {
                    cd.frame_forces_min = frames;
                } else {
                    cd.frame_forces_max = frames;
                }
            }
        }

        if !cd.finished {
            if let Some(last) = step_rows.last() {
                cd.step_reached = Some(last.number as usize);
                if step_coord == Some(Coordinate::Time) {
                    cd.time_reached = Some(last.time);
                }
            }
        } else {
            let need_residual = residual_cases.contains(&id);
            let need_grav_end = gravity_end_cases.contains(&id) && !has_single_entry;
            if need_residual || need_grav_end {
                if let Some(si) = step_entry {
                    let last_step = history_counts
                        .get(&id)
                        .copied()
                        .or_else(|| step_rows.last().map(|r| r.number as usize));
                    let snap_indices: Vec<(usize, usize)> = step_rows
                        .iter()
                        .enumerate()
                        .filter(|(_, r)| r.snapshot())
                        .enumerate()
                        .map(|(k, (row_idx, _))| (k, row_idx))
                        .collect();
                    if let Some(&(snap_k, row_idx)) = snap_indices.last() {
                        let row = step_rows[row_idx];
                        if last_step == Some(row.number as usize) {
                            let mut load_snap = |kind: Kind| -> Result<serde_json::Value, String> {
                                if let Some(v) = stored.snapshot_block(si, snap_k, kind)? {
                                    Ok(v)
                                } else {
                                    if worker.is_none() {
                                        worker =
                                            Some(Worker::start(model.clone(), stored.run_state()?));
                                    }
                                    snapshot_kind(
                                        stored,
                                        worker.as_ref().expect("opened"),
                                        si,
                                        snap_k,
                                        kind,
                                    )
                                }
                            };
                            if need_residual {
                                let val = load_snap(Kind::Stories)?;
                                let drifts: Vec<StoryDrift> = val
                                    .get("story_drifts")
                                    .cloned()
                                    .map(serde_json::from_value)
                                    .transpose()
                                    .map_err(|e| format!("case {id}: residual story_drifts: {e}"))?
                                    .unwrap_or_default();
                                let time =
                                    (step_coord == Some(Coordinate::Time)).then_some(row.time);
                                cd.end_story_drifts = Some((row.number as usize, time, drifts));
                            }
                            if need_grav_end {
                                let prim = load_snap(Kind::Primary)?;
                                cd.end_link_forces = Some(parse_links(&prim, &id)?);
                                if pier_cases.contains(&id) {
                                    let pr = load_snap(Kind::Piers)?;
                                    cd.end_pier_forces = Some(parse_piers(&pr, &id)?);
                                }
                                if frame_cases.contains(&id) {
                                    let fr = load_snap(Kind::Frames)?;
                                    cd.end_frame_forces = Some(parse_frames(&fr, &id)?);
                                }
                            }
                        }
                    }
                }
            }
        }

        cases.push(cd);
    }

    let result = acceptance::evaluate(model, &hinge_targets, cases)?;
    stored.still_there()?;
    if write_cache && acceptance::has_acceptance_inputs(model) {
        let tmp = stored.dir().join("acceptance.json.tmp");
        let mut value = serde_json::to_value(&result).expect("acceptance json");
        value["rules"] = RULES.into();
        let text = serde_json::to_string_pretty(&value).expect("acceptance json");
        std::fs::write(&tmp, text).map_err(|e| io("write", &tmp, e))?;
        super::again(|| std::fs::rename(&tmp, &cache)).map_err(|e| io("write", &cache, e))?;
    }
    Ok(result)
}
