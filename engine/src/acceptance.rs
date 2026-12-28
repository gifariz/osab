//! Engine-side acceptance helpers: ensuring residual-drift and continued-history cases keep their
//! last step as a snapshot, and evaluating [`AcceptanceResults`] from an in-memory [`Results`].

use std::collections::{BTreeMap, HashMap};

use osab_design::acceptance::{
    self, AcceptanceResults, CaseData, FrameForceData, HingeTarget, LinkForceData, PierForceData,
};
use osab_solver::model::history::HistoryType;
use osab_solver::model::{AcceptanceAt, AcceptanceQuantity, Id, Model};
use osab_solver::results::{
    ComponentValues, ElementResults, FiberWallValues, Mesher, PierForce, Results, Step, StoryDrift,
};
use osab_solver::Error;

fn map_pier_forces(rows: &[PierForce]) -> Vec<PierForceData> {
    rows.iter()
        .map(|p| PierForceData {
            story: p.story.clone(),
            pier: p.pier.clone(),
            top: p.top,
            bottom: p.bottom,
        })
        .collect()
}

fn map_link_forces(rows: &[ElementResults]) -> Vec<LinkForceData> {
    rows.iter()
        .filter_map(|l| {
            let s = l.stations.first()?;
            Some(LinkForceData {
                element: l.element.clone(),
                forces: [s.P, s.V2, s.V3, s.T, s.M2, s.M3],
            })
        })
        .collect()
}

fn map_frame_forces(rows: &[ElementResults]) -> Vec<FrameForceData> {
    rows.iter()
        .map(|f| FrameForceData {
            element: f.element.clone(),
            length: f.length,
            station_x: f.stations.iter().map(|s| s.x).collect(),
            stations: f
                .stations
                .iter()
                .map(|s| [s.P, s.V2, s.V3, s.T, s.M2, s.M3])
                .collect(),
        })
        .collect()
}

/// For any direct history named by a residual-drift acceptance check (`quantity: "story_drift"`,
/// `at: "end"`) or continued by a force check's records, ensures its last output step is included in
/// `output.snapshots.times` on the analysis model so the solver keeps that snapshot without knowing
/// about acceptance.
pub(crate) fn ensure_residual_snapshots(drawn: &Model, analysis: &mut Model) {
    // Acceptance was checked on `drawn` before meshing (`mesh_drawn`), and the mesher strips
    // capacity-only hinges from `analysis`. Clear `analysis.acceptance` so the solver runs
    // without knowing about acceptance.
    analysis.acceptance = None;
    let Some(acc) = &drawn.acceptance else {
        return;
    };
    let mut need_end: Vec<&Id> = Vec::new();
    for check in &acc.checks {
        let Some(combo) = drawn.load_combinations.iter().find(|c| c.id == check.over) else {
            continue;
        };
        if check.quantity == AcceptanceQuantity::StoryDrift && check.at == Some(AcceptanceAt::End) {
            for item in &combo.items {
                if let Some(case_id) = item.case.as_ref() {
                    if !need_end.contains(&case_id) {
                        need_end.push(case_id);
                    }
                }
            }
        } else if matches!(
            check.quantity,
            AcceptanceQuantity::Force | AcceptanceQuantity::Capacity
        ) {
            for item in &combo.items {
                if let Some(case_id) = item.case.as_ref() {
                    if let Some(cf) = drawn
                        .history_cases
                        .iter()
                        .find(|h| h.id == *case_id)
                        .and_then(|h| h.continue_from.as_ref())
                    {
                        if !need_end.contains(&cf) {
                            need_end.push(cf);
                        }
                    }
                }
            }
        }
    }
    if need_end.is_empty() {
        return;
    }
    for hc in &mut analysis.history_cases {
        if hc.kind != HistoryType::Direct || !need_end.contains(&&hc.id) {
            continue;
        }
        let end_step = hc.steps.count;
        let end_time = end_step as f64 * hc.steps.dt;
        let snaps = hc
            .output
            .get_or_insert_with(Default::default)
            .snapshots
            .get_or_insert_with(Default::default);
        let already = snaps
            .times
            .iter()
            .any(|t| ((t / hc.steps.dt).round() as usize).min(end_step) == end_step);
        if !already {
            snaps.times.push(end_time);
        }
    }
}

/// The hinges a check may name, by their links in the analysis model. The model's checks must pass their rules
/// ([`Model::check_drawn_acceptance`]) before anything is worked out from them.
pub(crate) fn hinge_targets(
    mesher: &dyn Mesher,
    model: &Model,
) -> Result<BTreeMap<Id, HingeTarget>, Error> {
    model.check_drawn_acceptance()?;
    let hinge_links = if model.hinge_properties.is_empty() {
        BTreeMap::new()
    } else {
        mesher.mesh(model)?.hinge_links
    };
    Ok(acceptance::resolve_hinge_targets(model, &hinge_links))
}

/// Evaluates acceptance checks for `model` from an in-memory [`Results`] using [`osab_mesh::StandardMesher`].
pub fn acceptance(model: &Model, results: &Results) -> Result<AcceptanceResults, Error> {
    acceptance_with(&osab_mesh::StandardMesher, model, results)
}

/// Evaluates acceptance checks for `model` from an in-memory [`Results`] using `mesher`.
pub fn acceptance_with(
    mesher: &dyn Mesher,
    model: &Model,
    results: &Results,
) -> Result<AcceptanceResults, Error> {
    let hinge_targets = hinge_targets(mesher, model)?;

    let history_counts: HashMap<&Id, usize> = model
        .history_cases
        .iter()
        .map(|h| (&h.id, h.steps.count))
        .collect();
    let step_table: HashMap<&Id, &osab_solver::results::CaseSteps> =
        results.case_steps.iter().map(|s| (&s.case, s)).collect();
    let carried_map = acceptance::parse_carried_notes(&results.notes);

    let mut order: Vec<Id> = Vec::new();
    let mut map: HashMap<Id, CaseData> = HashMap::new();

    for c in &results.cases {
        let entry = map.entry(c.id.clone()).or_insert_with(|| {
            order.push(c.id.clone());
            let times = step_table
                .get(&c.id)
                .filter(|st| st.coordinate == "time")
                .map(|st| st.rows.iter().map(|r| r.time).collect())
                .unwrap_or_default();
            CaseData {
                id: c.id.clone(),
                is_combination: c.combination.is_some(),
                finished: true,
                carried: carried_map.get(&c.id).copied(),
                step_times: times,
                ..Default::default()
            }
        });
        if let Some(reason) = &c.stopped {
            entry.finished = false;
            entry.stopped = Some(reason.clone());
        } else if c.step.is_none() {
            if let Some(l) = c.level.filter(|l| *l < 1.0) {
                entry.finished = false;
                entry.stopped = Some(format!("at load level {l:.4}"));
            }
        }
        match c.step {
            None | Some(Step::Max) => {
                entry.components_max = c.components.clone();
                entry.fiber_walls_max = c.fiber_walls.clone();
                entry.story_drifts_max = c.story_drifts.clone();
                entry.pier_forces_max = map_pier_forces(&c.pier_forces);
                entry.link_forces_max = map_link_forces(&c.links);
                entry.frame_forces_max = map_frame_forces(&c.frames);
            }
            Some(Step::Min) => {
                entry.components_min = c.components.clone();
                entry.fiber_walls_min = c.fiber_walls.clone();
                entry.story_drifts_min = c.story_drifts.clone();
                entry.pier_forces_min = map_pier_forces(&c.pier_forces);
                entry.link_forces_min = map_link_forces(&c.links);
                entry.frame_forces_min = map_frame_forces(&c.frames);
            }
            Some(Step::Number(n)) => {
                let last_step = history_counts.get(&c.id).copied().or_else(|| {
                    step_table
                        .get(&c.id)
                        .and_then(|st| st.rows.last())
                        .map(|r| r.number as usize)
                });
                if last_step == Some(n) {
                    let time = entry.step_times.get(n).copied();
                    entry.end_story_drifts = Some((n, time, c.story_drifts.clone()));
                    entry.end_pier_forces = Some(map_pier_forces(&c.pier_forces));
                    entry.end_link_forces = Some(map_link_forces(&c.links));
                    entry.end_frame_forces = Some(map_frame_forces(&c.frames));
                }
            }
        }
    }

    // Check history step completion and record step_reached / time_reached for unfinished cases.
    for id in &order {
        let entry = map.get_mut(id).expect("inserted");
        if let Some(st) = step_table.get(id) {
            if let Some(&expected_steps) = history_counts.get(id) {
                let reached_steps = st.rows.len().saturating_sub(1);
                if reached_steps < expected_steps {
                    entry.finished = false;
                }
            }
            if !entry.finished {
                if let Some(last) = st.rows.last() {
                    entry.step_reached = Some(last.number as usize);
                    if st.coordinate == "time" {
                        entry.time_reached = Some(last.time);
                    }
                }
            }
        }
    }

    let cases: Vec<CaseData> = order.into_iter().filter_map(|id| map.remove(&id)).collect();
    acceptance::evaluate(model, &hinge_targets, cases).map_err(Error::Invalid)
}

struct JsonStep(Step);

impl<'de> serde::Deserialize<'de> for JsonStep {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct Visitor;
        impl<'de> serde::de::Visitor<'de> for Visitor {
            type Value = JsonStep;
            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a step number, \"max\", or \"min\"")
            }
            fn visit_u64<E: serde::de::Error>(self, v: u64) -> Result<Self::Value, E> {
                Ok(JsonStep(Step::Number(v as usize)))
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Self::Value, E> {
                match v {
                    "max" => Ok(JsonStep(Step::Max)),
                    "min" => Ok(JsonStep(Step::Min)),
                    other => Err(E::unknown_variant(other, &["max", "min"])),
                }
            }
        }
        d.deserialize_any(Visitor)
    }
}

#[derive(serde::Deserialize)]
#[allow(non_snake_case)]
struct JsonStation {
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

#[derive(serde::Deserialize)]
struct JsonElementResults {
    element: Id,
    #[serde(default)]
    length: f64,
    #[serde(default)]
    stations: Vec<JsonStation>,
}

#[derive(serde::Deserialize)]
struct JsonCase {
    id: Id,
    #[serde(default)]
    combination: Option<osab_solver::model::ComboType>,
    #[serde(default)]
    stopped: Option<String>,
    #[serde(default)]
    level: Option<f64>,
    #[serde(default)]
    step: Option<JsonStep>,
    #[serde(default)]
    components: Vec<ComponentValues>,
    #[serde(default)]
    fiber_walls: Vec<FiberWallValues>,
    #[serde(default)]
    story_drifts: Vec<StoryDrift>,
    #[serde(default)]
    pier_forces: Vec<PierForceData>,
    #[serde(default)]
    links: Vec<JsonElementResults>,
    #[serde(default)]
    frames: Vec<JsonElementResults>,
}

#[derive(serde::Deserialize)]
struct JsonStepRecord {
    number: u32,
    #[serde(default)]
    time: f64,
}

#[derive(serde::Deserialize)]
struct JsonCaseSteps {
    case: Id,
    coordinate: String,
    #[serde(default)]
    rows: Vec<JsonStepRecord>,
}

#[derive(serde::Deserialize)]
struct JsonResults {
    #[serde(default)]
    cases: Vec<JsonCase>,
    #[serde(default)]
    case_steps: Vec<JsonCaseSteps>,
    #[serde(default)]
    notes: Vec<String>,
}

fn map_json_links(rows: &[JsonElementResults]) -> Vec<LinkForceData> {
    rows.iter()
        .filter_map(|l| {
            let s = l.stations.first()?;
            Some(LinkForceData {
                element: l.element.clone(),
                forces: [s.P, s.V2, s.V3, s.T, s.M2, s.M3],
            })
        })
        .collect()
}

fn map_json_frames(rows: &[JsonElementResults]) -> Vec<FrameForceData> {
    rows.iter()
        .map(|f| FrameForceData {
            element: f.element.clone(),
            length: f.length,
            station_x: f.stations.iter().map(|s| s.x).collect(),
            stations: f
                .stations
                .iter()
                .map(|s| [s.P, s.V2, s.V3, s.T, s.M2, s.M3])
                .collect(),
        })
        .collect()
}

/// Evaluates acceptance checks from a combined `{ model, results }` JSON payload (used by `osab-web`
/// so the browser worker holds the single copy of `Results`).
pub fn acceptance_from_json_pair(input: &str) -> Result<AcceptanceResults, Error> {
    #[derive(serde::Deserialize)]
    struct Input {
        model: Model,
        results: JsonResults,
    }
    let req: Input = serde_json::from_str(input).map_err(Error::Json)?;
    let hinge_targets = hinge_targets(&osab_mesh::StandardMesher, &req.model)?;

    let history_counts: HashMap<&Id, usize> = req
        .model
        .history_cases
        .iter()
        .map(|h| (&h.id, h.steps.count))
        .collect();
    let step_table: HashMap<&Id, &JsonCaseSteps> = req
        .results
        .case_steps
        .iter()
        .map(|s| (&s.case, s))
        .collect();
    let carried_map = acceptance::parse_carried_notes(&req.results.notes);

    let mut order: Vec<Id> = Vec::new();
    let mut map: HashMap<Id, CaseData> = HashMap::new();

    for c in req.results.cases {
        let entry = map.entry(c.id.clone()).or_insert_with(|| {
            order.push(c.id.clone());
            let times = step_table
                .get(&c.id)
                .filter(|st| st.coordinate == "time")
                .map(|st| st.rows.iter().map(|r| r.time).collect())
                .unwrap_or_default();
            CaseData {
                id: c.id.clone(),
                is_combination: c.combination.is_some(),
                finished: true,
                carried: carried_map.get(&c.id).copied(),
                step_times: times,
                ..Default::default()
            }
        });
        if let Some(reason) = c.stopped {
            entry.finished = false;
            entry.stopped = Some(reason);
        } else if c.step.is_none() {
            if let Some(l) = c.level.filter(|l| *l < 1.0) {
                entry.finished = false;
                entry.stopped = Some(format!("at load level {l:.4}"));
            }
        }
        match c.step.map(|s| s.0) {
            None | Some(Step::Max) => {
                entry.components_max = c.components;
                entry.fiber_walls_max = c.fiber_walls;
                entry.story_drifts_max = c.story_drifts;
                entry.pier_forces_max = c.pier_forces;
                entry.link_forces_max = map_json_links(&c.links);
                entry.frame_forces_max = map_json_frames(&c.frames);
            }
            Some(Step::Min) => {
                entry.components_min = c.components;
                entry.fiber_walls_min = c.fiber_walls;
                entry.story_drifts_min = c.story_drifts;
                entry.pier_forces_min = c.pier_forces;
                entry.link_forces_min = map_json_links(&c.links);
                entry.frame_forces_min = map_json_frames(&c.frames);
            }
            Some(Step::Number(n)) => {
                let last_step = history_counts.get(&c.id).copied().or_else(|| {
                    step_table
                        .get(&c.id)
                        .and_then(|st| st.rows.last())
                        .map(|r| r.number as usize)
                });
                if last_step == Some(n) {
                    let time = entry.step_times.get(n).copied();
                    entry.end_story_drifts = Some((n, time, c.story_drifts));
                    entry.end_pier_forces = Some(c.pier_forces);
                    entry.end_link_forces = Some(map_json_links(&c.links));
                    entry.end_frame_forces = Some(map_json_frames(&c.frames));
                }
            }
        }
    }

    for id in &order {
        let entry = map.get_mut(id).expect("inserted");
        if let Some(st) = step_table.get(id) {
            if let Some(&expected_steps) = history_counts.get(id) {
                let reached_steps = st.rows.len().saturating_sub(1);
                if reached_steps < expected_steps {
                    entry.finished = false;
                }
            }
            if !entry.finished {
                if let Some(last) = st.rows.last() {
                    entry.step_reached = Some(last.number as usize);
                    if st.coordinate == "time" {
                        entry.time_reached = Some(last.time);
                    }
                }
            }
        }
    }

    let cases: Vec<CaseData> = order.into_iter().filter_map(|id| map.remove(&id)).collect();
    acceptance::evaluate(&req.model, &hinge_targets, cases).map_err(Error::Invalid)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acceptance_from_json_pair_refuses_unknown_text_step() {
        let model = serde_json::json!({
            "units": { "force": "kN", "length": "m" },
            "materials": [],
            "sections": [],
            "nodes": [{ "id": "1", "x": 0, "y": 0, "z": 0 }]
        });
        // Confirm the model itself parses cleanly so the error below comes from `step`.
        serde_json::from_value::<osab_solver::Model>(model.clone())
            .expect("fixture model must be valid");
        let payload = serde_json::json!({
            "model": model,
            "results": {
                "cases": [{ "id": "TH1", "step": "bogus" }],
                "case_steps": []
            }
        });
        let err = acceptance_from_json_pair(&payload.to_string()).unwrap_err();
        match err {
            Error::Json(e) => {
                let msg = e.to_string();
                assert!(
                    msg.contains("bogus") && msg.contains("max") && msg.contains("min"),
                    "expected unknown step error naming \"bogus\" and \"max\"/\"min\", got: {msg}"
                );
            }
            other => panic!("expected Error::Json for unknown step, got {other:?}"),
        }
    }
}
