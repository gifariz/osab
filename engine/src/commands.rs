//! JSON entry points of the run step, shared by the desktop app (Tauri commands), `osab api` and the
//! browser build (`web/`), so all three answer alike. Errors come back as data (the solver's
//! `ErrorReport`), never as a failed call.
//!
//! [`call`] takes a command name and a model as JSON text and gives the reply as JSON text; the
//! `*_value` functions behind it take the model as a `serde_json::Value` and give a typed reply, for
//! callers that hold the JSON already.

use serde::Serialize;

pub use osab_mesh::section::{section_list, section_value, SectionProps};
pub use osab_solver::api::{
    orient_value, record_spectrum_value, spectrum_value, Oriented, RecordSpectrum, SpectrumPoints,
};
use osab_solver::api::{reply, ErrorReport};
use osab_solver::results::{CaseResults, MeshInfo};
use osab_solver::{Error, Model, Results};

/// The commands of [`call`].
pub const COMMANDS: [&str; 9] = [
    "analyze",
    "mesh",
    "orient",
    "spectrum",
    "record_spectrum",
    "section",
    "section_list",
    "stiff_zones",
    "estimate",
];

/// Runs one app command on a model given as JSON text and returns the reply as JSON text,
/// `{"ok": ...}` or `{"error": ...}` (see [`reply`]). The commands:
///
/// - `analyze`: mesh, check and solve; `max_joints` stops it on bigger analysis models (the browser
///   demo's size limit).
/// - `mesh`: the analysis mesh only.
/// - `orient`: the frames' end order.
/// - `spectrum`: a spectrum function's points; the input is the function.
/// - `record_spectrum`: a record's response spectrum; the input is
///   `{functions: [one or a pair], rule: "maximum-direction" | "srss", damping, periods}`.
/// - `section`: a section shape's properties and outline; the input is `{shape, materials, length}`.
/// - `section_list`: the steel list's names and types; any input.
/// - `stiff_zones`: the automatic stiff zones' outlines.
/// - `estimate`: the memory an analysis needs, before the run.
///
/// Used by `osab api` and the browser build, so both answer alike.
pub fn call(command: &str, input: &str, max_joints: Option<usize>) -> String {
    call_logged(
        command,
        input,
        max_joints,
        &osab_solver::log::RunLog::default(),
    )
}

/// [`call`] with `analyze` writing the run log to `log` (the browser build keeps it for its download); the
/// reply is the same.
pub fn call_logged(
    command: &str,
    input: &str,
    max_joints: Option<usize>,
    log: &osab_solver::log::RunLog,
) -> String {
    if command == "analyze" && log.is_on() {
        let model = serde_json::from_str(input).map_err(|e| ErrorReport::from(Error::Json(e)));
        return reply(model.and_then(|m: serde_json::Value| {
            let model: Model = serde_json::from_value(m).map_err(Error::Json)?;
            let mut options = osab_solver::RunOptions::from_setters();
            options.log = log.clone();
            Ok(crate::run_with(
                &osab_mesh::StandardMesher,
                &model,
                max_joints,
                &options,
            )?)
        }));
    }
    let model = serde_json::from_str(input).map_err(|e| ErrorReport::from(Error::Json(e)));
    match command {
        "analyze" => reply(model.and_then(|m| analyze_value_limited(m, max_joints))),
        "mesh" => reply(model.and_then(mesh_value)),
        "orient" => reply(model.and_then(orient_value)),
        "spectrum" => reply(model.and_then(spectrum_value)),
        "record_spectrum" => reply(model.and_then(record_spectrum_value)),
        "section" => reply(model.and_then(section_value)),
        "section_list" => reply(Ok(section_list())),
        "stiff_zones" => reply(model.and_then(stiff_zones_value)),
        "estimate" => reply(model.and_then(estimate_value)),
        _ => reply::<()>(Err(ErrorReport::new(
            "invalid",
            format!("unknown command {command:?}"),
        ))),
    }
}

/// Meshes, checks and analyses a model given as JSON.
pub fn analyze_value(model: serde_json::Value) -> Result<Results, ErrorReport> {
    analyze_value_limited(model, None)
}

/// [`analyze_value`] with the size limit of [`crate::run_limited`].
pub fn analyze_value_limited(
    model: serde_json::Value,
    max_joints: Option<usize>,
) -> Result<Results, ErrorReport> {
    let model: Model = serde_json::from_value(model).map_err(Error::Json)?;
    Ok(crate::run_limited(&model, max_joints)?)
}

/// Parses a model JSON string without pre-validating shape-derived section properties, runs it with `log`,
/// and returns the [`Results`] directly (used by `osab-web` so it can keep `Results` in memory for `acceptance`).
pub fn analyze_json_logged(
    input: &str,
    max_joints: Option<usize>,
    log: &osab_solver::log::RunLog,
) -> Result<Results, ErrorReport> {
    let model: Model = serde_json::from_str(input).map_err(Error::Json)?;
    Ok(crate::run_logged(&model, max_joints, log)?)
}

/// Evaluates [`crate::acceptance::acceptance`] from a combined `{ model, results }` JSON payload
/// (used by `osab-web` so the browser worker holds the single copy of `Results`).
pub fn acceptance_pair_json(
    input: &str,
) -> Result<osab_design::acceptance::AcceptanceResults, ErrorReport> {
    Ok(crate::acceptance::acceptance_from_json_pair(input)?)
}

/// [`analyze_value_limited`] handing each case's results to `out` as soon as they are known (see
/// [`crate::run_each`]); returns the rest, `cases` empty.
pub fn analyze_value_each(
    model: serde_json::Value,
    max_joints: Option<usize>,
    out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
) -> Result<Results, ErrorReport> {
    let model: Model = serde_json::from_value(model).map_err(Error::Json)?;
    Ok(crate::run_each(&model, max_joints, out)?)
}

/// The analysis mesh only (for showing it before a run), with the mesh step's notes.
#[derive(Debug, Clone, Serialize)]
pub struct MeshView {
    /// The mesh step's notes.
    pub notes: Vec<String>,
    /// The joints the mesh step made, and each shell element and frame piece with its object.
    pub mesh: MeshInfo,
}

/// Meshes a model given as JSON with the standard mesher, without solving it.
pub fn mesh_value(model: serde_json::Value) -> Result<MeshView, ErrorReport> {
    let model: Model = serde_json::from_value(model).map_err(Error::Json)?;
    let meshed = crate::mesh_drawn(&osab_mesh::StandardMesher, &model)?;
    Ok(MeshView {
        notes: meshed.notes,
        mesh: meshed.info,
    })
}

/// The memory an analysis of the model needs, before the run (`osab mesh --estimate`), in GB.
#[derive(Debug, Clone, Serialize)]
pub struct MemoryEstimate {
    /// The number of equations (unknown displacements) of the analysis model.
    pub equations: usize,
    /// The most the run holds at once, with the plan it would take.
    pub needed: f64,
    /// The stiffness factor.
    pub factor: f64,
    /// Free memory now (None where it is not known, e.g. in a browser).
    pub free: Option<f64>,
    /// Whether the run fits in the memory it may use.
    pub fits: bool,
    /// How the run would save memory (fewer cases at a time, fewer threads), or none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// Meshes a model given as JSON and estimates the memory its analysis needs, without running it. A model
/// too big for the free memory is an answer too (`fits` false), not an error.
pub fn estimate_value(model: serde_json::Value) -> Result<MemoryEstimate, ErrorReport> {
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let model: Model = serde_json::from_value(model).map_err(Error::Json)?;
    let meshed = crate::mesh_drawn(&osab_mesh::StandardMesher, &model)?;
    match osab_solver::estimate(&meshed.model) {
        Ok(estimate) => {
            // The cases' phase, with the combinations' parts kept in memory up to the plan's allowance
            // (the rest goes to a temporary file).
            let held =
                estimate.need.cases_phase() + estimate.need.parts.min(estimate.plan.part_allowance);
            Ok(MemoryEstimate {
                equations: estimate.equations,
                needed: estimate.need.fixed().max(held) as f64 / GB,
                factor: estimate.need.factor as f64 / GB,
                free: estimate.free.map(|bytes| bytes as f64 / GB),
                fits: true,
                note: estimate.note(),
            })
        }
        Err(Error::TooBigForMemory {
            needed,
            free,
            factor,
            equations,
            ..
        }) => Ok(MemoryEstimate {
            equations,
            needed,
            factor,
            free: Some(free),
            fits: false,
            note: None,
        }),
        Err(error) => Err(error.into()),
    }
}

/// An automatic stiff zone to draw: the column or wall it sits on and its corners.
#[derive(Debug, Clone, Serialize)]
pub struct StiffZone {
    /// The column or wall.
    pub of: osab_solver::Id,
    /// The zone's corners (x, y, z), in the order of the area the mesh step adds for it.
    pub corners: Vec<[f64; 3]>,
}

/// The automatic stiff zones the mesh step adds (`sections[].stiff_zone`, `area_sections[].stiff_zone`).
pub fn stiff_zones_value(model: serde_json::Value) -> Result<Vec<StiffZone>, ErrorReport> {
    let model: Model = serde_json::from_value(model).map_err(Error::Json)?;
    if !model.sections.iter().any(|s| s.stiff_zone)
        && !model.area_sections.iter().any(|s| s.stiff_zone)
    {
        return Ok(Vec::new());
    }
    // The model with the stiff zones added as areas (named `<object>~stiff`); the areas not in the
    // model before are the zones.
    let zoned = osab_mesh::stiff_zone::with_stiff_zones(&model)?;
    let at: std::collections::HashMap<&str, [f64; 3]> = zoned
        .nodes
        .iter()
        .map(|n| (n.id.0.as_str(), [n.x, n.y, n.z]))
        .collect();
    let before: std::collections::HashSet<&str> =
        model.areas.iter().map(|a| a.id.0.as_str()).collect();
    Ok(zoned
        .areas
        .iter()
        .filter(|a| !before.contains(a.id.0.as_str()))
        .filter_map(|a| {
            let of = a.id.0.strip_suffix("~stiff")?;
            Some(StiffZone {
                of: osab_solver::Id(of.to_string()),
                corners: a
                    .nodes
                    .iter()
                    .filter_map(|n| at.get(n.0.as_str()).copied())
                    .collect(),
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn slab(extra: serde_json::Value) -> serde_json::Value {
        let mut m = json!({
            "materials": [{"id": "C", "E": 25e6, "nu": 0.2}],
            "sections": [],
            "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.2}],
            "nodes": [{"id": "1"}, {"id": "2", "x": 5}, {"id": "3", "x": 5, "y": 4}, {"id": "4", "y": 4}],
            "areas": [{"id": "F1", "nodes": ["1", "2", "3", "4"], "section": "S"}],
            "supports": [{"node": "1", "fix": "fixed"}, {"node": "2", "fix": "fixed"},
                         {"node": "3", "fix": "fixed"}, {"node": "4", "fix": "fixed"}],
            "load_cases": [{"id": "Q", "area_loads": [{"area": "F1", "dir": "Z", "q": -10}]}]
        });
        for (k, v) in extra.as_object().unwrap() {
            m[k] = v.clone();
        }
        m
    }

    #[test]
    fn default_mesh_is_an_equal_grid_and_results_name_the_area() {
        let r = analyze_value(slab(json!({}))).unwrap();
        // 5 x 4 m at 1.25 m: 4 x 4 elements.
        let mesh = r.mesh.as_ref().unwrap();
        assert_eq!(mesh.shells.len(), 16);
        assert_eq!(mesh.joints.len(), 21);
        let c = &r.cases[0];
        assert_eq!(c.shells.len(), 16);
        assert!(c
            .shells
            .iter()
            .all(|s| s.area.0 == "F1" && s.element.0.starts_with("F1-")));
        // The four supports carry the whole load.
        let fz: f64 = c.reactions.iter().map(|r| r.values.fz).sum();
        assert!((fz - 200.0).abs() < 1e-9, "{fz}");
        let v = mesh_value(slab(json!({}))).unwrap();
        assert_eq!(v.mesh.shells.len(), 16);
    }

    #[test]
    fn mesh_off_keeps_one_element() {
        let r = analyze_value(slab(json!({"mesh": "off"}))).unwrap();
        assert!(r.mesh.is_none());
        assert_eq!(r.cases[0].shells.len(), 1);
        assert_eq!(r.cases[0].shells[0].element.0, "F1");
    }

    #[test]
    fn call_replies_ok_or_error_and_applies_the_size_limit() {
        let text = slab(json!({})).to_string();
        let ok: serde_json::Value = serde_json::from_str(&call("analyze", &text, None)).unwrap();
        assert_eq!(ok["ok"]["mesh"]["joints"].as_array().unwrap().len(), 21);
        // 4 corner joints + 21 mesh joints = 25 analysis joints: a limit of 25 solves, 24 stops
        // before the solve.
        assert!(call("analyze", &text, Some(25)).starts_with("{\"ok\":"));
        let big: serde_json::Value =
            serde_json::from_str(&call("analyze", &text, Some(24))).unwrap();
        assert_eq!(big["error"]["kind"], "too_big");
        assert_eq!(
            (
                big["error"]["joints"].as_u64(),
                big["error"]["limit"].as_u64()
            ),
            (Some(25), Some(24))
        );
        // The limit is for runs only; the mesh view and orient still work.
        assert!(call("mesh", &text, Some(24)).starts_with("{\"ok\":"));
        assert!(call("orient", &text, Some(24)).starts_with("{\"ok\":"));
        let err = |command: &str, input: &str| -> serde_json::Value {
            serde_json::from_str::<serde_json::Value>(&call(command, input, None)).unwrap()["error"]
                ["kind"]
                .clone()
        };
        assert_eq!(err("analyze", "{"), "json");
        assert_eq!(err("solve", &text), "invalid");
    }

    #[test]
    fn stiff_zones_give_the_column_box() {
        let m = json!({
            "materials": [{"id": "c", "E": 25e6, "nu": 0.2}],
            "sections": [{"id": "K", "shape": {"type": "rectangle", "depth": 0.6, "width": 0.4}, "stiff_zone": true}],
            "area_sections": [{"id": "S", "type": "shell-thin", "material": "c", "thickness": 0.2}],
            "nodes": [{"id": "1"}, {"id": "2", "x": 6}, {"id": "3", "x": 6, "y": 6}, {"id": "4", "y": 6},
                      {"id": "b", "x": 3, "y": 3, "z": -3}, {"id": "t", "x": 3, "y": 3}],
            "frames": [{"id": "C", "type": "frame", "nodes": ["b", "t"], "material": "c", "section": "K"}],
            "areas": [{"id": "F", "nodes": ["1", "2", "3", "4"], "section": "S"}],
            "supports": [{"node": "b", "fix": "fixed"}]
        });
        let z = stiff_zones_value(m.clone()).unwrap();
        assert_eq!(z.len(), 1);
        assert_eq!(z[0].of.0, "C");
        let (mut xs, mut ys): (Vec<f64>, Vec<f64>) =
            z[0].corners.iter().map(|p| (p[0], p[1])).unzip();
        xs.sort_by(f64::total_cmp);
        ys.sort_by(f64::total_cmp);
        let span = |v: &[f64]| v[v.len() - 1] - v[0];
        let mut spans = [span(&xs), span(&ys)];
        spans.sort_by(f64::total_cmp);
        assert!(
            (spans[0] - 0.4).abs() < 1e-9 && (spans[1] - 0.6).abs() < 1e-9,
            "{spans:?}"
        );
        assert!(z[0].corners.iter().all(|p| p[2] == 0.0));
        let mut off = m;
        off["sections"][0]["stiff_zone"] = json!(false);
        assert!(stiff_zones_value(off).unwrap().is_empty());
        let reply = call("stiff_zones", "{}", None);
        assert!(reply.starts_with("{\"error\""), "{reply}");
    }

    #[test]
    fn estimate_gives_the_equations_and_the_memory() {
        let m = slab(json!({}));
        let e = estimate_value(m.clone()).unwrap();
        assert!(
            e.equations > 0 && e.needed > 0.0 && e.factor > 0.0 && e.fits,
            "{e:?}"
        );
        let reply = call("estimate", &m.to_string(), None);
        assert!(reply.starts_with("{\"ok\""), "{reply}");
    }
}
