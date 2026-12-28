use super::*;
use serde_json::json;

mod diagnose;
mod factor;
mod linear;
mod modal_damping;
mod record;
mod run;
mod search;
mod sources;
mod start;
mod stepper;

/// Guided 4 m column with a parallel horizontal link from fixed anchor `(-1, 0, 4)` to `roof (0, 0, 4)`.
fn column_with_link_model(
    link_prop: serde_json::Value,
    functions: serde_json::Value,
    history_cases: serde_json::Value,
) -> Model {
    let e = 25_000_000.0_f64;
    let nu = 0.2_f64;
    let g = e / (2.0 * (1.0 + nu));
    let l = 4.0_f64;
    let i_sec = 0.2_f64.powi(4) / 12.0;
    let k_f_ref = 620.5321683876093_f64;
    let a_s = l / (g * (1.0 / k_f_ref - l.powi(3) / (12.0 * e * i_sec)));
    Model::from_json(
        &json!({
            "version": 5,
            "materials": [{"id": "C", "E": e, "nu": nu, "weight": 0.0}],
            "sections": [{"id": "S", "A": 0.04, "I22": i_sec, "I33": i_sec,
                          "As2": a_s, "As3": a_s, "J": 0.0001}],
            "nodes": [
                {"id": "base", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "roof", "x": 0.0, "y": 0.0, "z": l},
                {"id": "anchor", "x": -1.0, "y": 0.0, "z": l}
            ],
            "frames": [{"id": "col", "type": "frame", "nodes": ["base", "roof"], "material": "C", "section": "S"}],
            "link_properties": [link_prop],
            "links": [{"id": "L1", "type": "linear", "nodes": ["anchor", "roof"], "property": "LP"}],
            "supports": [
                {"node": "base", "fix": "fixed"},
                {"node": "anchor", "fix": "fixed"},
                {"node": "roof", "fix": ["uy", "uz", "rx", "ry", "rz"]}
            ],
            "masses": [{"node": "roof", "ux": 20.0}],
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": true, "lump_at_stories": false},
            "monitors": [
                {"id": "roof_ux", "joint": "roof", "dof": "UX"},
                {"id": "link_f", "link": "L1", "measure": "force.P"}
            ],
            "load_cases": [],
            "time_functions": functions,
            "history_cases": history_cases
        })
        .to_string(),
    )
    .unwrap()
}

/// A kinematic or Takeda plastic link on the guided column: 2000 kN/m to 20 kN at 0.01 m,
/// 1000 kN/m on to 50 kN at 0.04 m.
fn plastic_link(hysteresis: &str) -> serde_json::Value {
    json!({
        "id": "LP",
        "stiffness": {"U1": 1500.0},
        "nonlinear": {
            "U1": {
                "law": "plastic",
                "points": [[-0.04, -50.0], [-0.01, -20.0], [0.0, 0.0], [0.01, 20.0], [0.04, 50.0]],
                "hysteresis": hysteresis
            }
        }
    })
}

/// A sine of period 0.8 s under a half-sine envelope over 4 s, sampled at 0.01 s.
fn enveloped_sine() -> serde_json::Value {
    let points: Vec<[f64; 2]> = (0..=400)
        .map(|k| {
            let t = k as f64 * 0.01;
            let env = (std::f64::consts::PI * t / 4.0).sin();
            [t, env * (2.0 * std::f64::consts::PI * t / 0.8).sin()]
        })
        .collect();
    json!([{"id": "HARM", "points": points}])
}

/// Steps the history case `case_id` of `model` one substep of its output step at a time, with
/// no halving: a substep that fails ends the run. Returns each substep's iterations (`None`
/// for the failed one) and evaluations, the case's counts and the calls of `trial` counted
/// apart from their kind.
fn step_by_step(
    model: &Model,
    case_id: &str,
) -> (Vec<(Option<usize>, Evaluations)>, LineSearchCounts, usize) {
    use crate::prepare::prepare;
    use crate::run::setup::Setup;
    use crate::timing::Clock;

    let (prepared, _) = prepare(model).unwrap();
    let mut clock = Clock::new();
    let mut notes = Vec::new();
    let options = crate::RunOptions::from_setters();
    let setup = Setup::build(&prepared, &mut notes, &mut clock, &options, None).unwrap();
    let case = prepared
        .history_cases
        .iter()
        .find(|c| c.id.0 == case_id)
        .expect("case id");
    let what = format!("history case {}", case.id);
    let masses = direct_masses(&setup.structure, case).unwrap();
    let (sources, _) =
        build_sources(&setup.structure, case, &masses, setup.inactive, &what).unwrap();
    let (mut stepper, _) = build_nonlinear_direct(
        &setup.structure,
        &setup.stiffness.blocks,
        setup.first_order.as_ref(),
        &[],
        case,
        &masses,
        None,
        64 * 1024 * 1024,
        None,
        setup.structure.resources,
        &what,
    )
    .unwrap();
    let n_eq = setup.structure.map.n_eq;
    let mut state = NonlinearState::rest(n_eq, setup.structure.laws.as_ref());
    let dt = case.steps.dt;
    let mut substeps = Vec::new();
    for k in 0..case.steps.count {
        let q0 = eval_load(&sources, n_eq, k as f64 * dt, true);
        let q1 = eval_load(&sources, n_eq, (k + 1) as f64 * dt, false);
        let done = stepper.advance(dt, &q0, &q1, &mut state, &what).unwrap();
        substeps.push((done.as_ref().ok().copied(), stepper.substep_evaluations()));
        if done.is_err() {
            break;
        }
    }
    (
        substeps,
        stepper.line_search_counts(),
        stepper.trial_calls.get(),
    )
}

/// A run log that keeps its lines (progress lines on or off), and those lines.
fn kept_log(
    progress: bool,
) -> (
    crate::log::RunLog,
    std::sync::Arc<std::sync::Mutex<Vec<String>>>,
) {
    let lines = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = lines.clone();
    let log = crate::log::RunLog::new(Box::new(move |l: &str| {
        sink.lock().unwrap().push(l.to_string());
    }));
    (if progress { log.with_progress() } else { log }, lines)
}

/// Runs `model` with the run log `log`: the results with their cases, and as JSON.
fn run_with_log(model: &Model, log: crate::log::RunLog) -> (crate::Results, String) {
    let mut options = crate::RunOptions::from_setters();
    options.log = log;
    let mut cases = Vec::new();
    let mut results = crate::analyze_with(model, &options, &mut |c| {
        cases.push(c);
        Ok(())
    })
    .unwrap();
    results.cases = cases;
    let json = serde_json::to_string(&results).unwrap();
    (results, json)
}

/// What `run_spans` counted.
struct Spans {
    factorizations: usize,
    reasons: FactorReasons,
    halvings: usize,
    substeps: usize,
    stopped: Option<String>,
    factor_bytes: usize,
    factor_entries: usize,
}

/// Runs the history case `case_id` of `model` over its grid as the case runner steps it (substeps
/// halved on failure), with at most `max_iter` Newton iterations a substep and the smallest substep
/// `h_min` when given, on a structure whose run log is `log`.
fn run_spans(
    model: &Model,
    case_id: &str,
    max_iter: Option<usize>,
    h_min: Option<f64>,
    log: crate::log::RunLog,
) -> Spans {
    use crate::prepare::prepare;
    use crate::run::setup::Setup;
    use crate::timing::Clock;

    let (prepared, _) = prepare(model).unwrap();
    let mut clock = Clock::new();
    let mut notes = Vec::new();
    let mut options = crate::RunOptions::from_setters();
    options.log = log;
    let setup = Setup::build(&prepared, &mut notes, &mut clock, &options, None).unwrap();
    let case = prepared
        .history_cases
        .iter()
        .find(|c| c.id.0 == case_id)
        .expect("case id");
    let what = format!("history case {}", case.id);
    let masses = direct_masses(&setup.structure, case).unwrap();
    let (sources, _) =
        build_sources(&setup.structure, case, &masses, setup.inactive, &what).unwrap();
    let (mut stepper, _) = build_nonlinear_direct(
        &setup.structure,
        &setup.stiffness.blocks,
        setup.first_order.as_ref(),
        &[],
        case,
        &masses,
        None,
        64 * 1024 * 1024,
        None,
        setup.structure.resources,
        &what,
    )
    .unwrap();
    if let Some(m) = max_iter {
        stepper.max_iter = m;
    }
    let steps = case.steps;
    let (default_min, h_max) = case.substep_bounds();
    let h_min = h_min.unwrap_or(default_min);
    let g = grid(
        steps.count,
        steps.dt,
        sources
            .iter()
            .flat_map(|s| s.signal.knots())
            .collect::<Vec<_>>(),
    );
    let mut state = NonlinearState::rest(setup.structure.map.n_eq, setup.structure.laws.as_ref());
    let mut h_cur = h_max;
    let mut stopped = None;
    for j in 1..g.times.len() {
        if let Err(reason) = stepper
            .advance_span(
                g.times[j - 1],
                g.times[j],
                steps.dt,
                h_max,
                h_min,
                &mut h_cur,
                &sources,
                None,
                &mut state,
                &what,
            )
            .unwrap()
        {
            stopped = Some(reason);
            break;
        }
    }
    Spans {
        factorizations: stepper.factorizations,
        reasons: stepper.reasons,
        halvings: stepper.halvings,
        substeps: stepper.substeps,
        stopped,
        factor_bytes: stepper.factor_bytes,
        factor_entries: stepper.k_fixed.pattern().factor_entries(),
    }
}

/// The yielding link on a ramp (2000 kN/m to 20 kN), 100 output steps of 0.01 s, the smallest
/// substep `min`.
fn ramp_model(min: f64) -> Model {
    let ramp = json!([{"id": "RAMP", "points": [[0.0, 0.0], [0.5, 5.0], [1.0, 5.0]]}]);
    column_with_link_model(
        plastic_link("kinematic"),
        ramp,
        json!([{
            "id": "RAMP",
            "type": "direct",
            "nonlinear": true,
            "loads": [{"dir": "X", "function": "RAMP", "scale": 1.0}],
            "steps": {"count": 100, "dt": 0.01},
            "substeps": {"min": min}
        }]),
    )
}

/// The yielding link under the enveloped sine (200 substeps, no halving).
fn yielding_model() -> Model {
    column_with_link_model(
        plastic_link("kinematic"),
        enveloped_sine(),
        json!([{
            "id": "YIELDING",
            "type": "direct",
            "nonlinear": true,
            "loads": [{"dir": "X", "function": "HARM", "scale": 4.0}],
            "steps": {"count": 200, "dt": 0.01}
        }]),
    )
}

/// The number in `line` just before `tag` ("200 substeps" -> 200 for " substeps").
fn count_before(line: &str, tag: &str) -> usize {
    let at = line
        .find(tag)
        .unwrap_or_else(|| panic!("{tag:?} in {line}"));
    line[..at]
        .rsplit(|c: char| !c.is_ascii_digit())
        .next()
        .unwrap()
        .parse()
        .unwrap_or_else(|_| panic!("a count before {tag:?} in {line}"))
}

/// The guided column (20 t, 620.5 kN/m) with a link whose multilinear law falls from the
/// origin (-20,000 kN/m to -200 kN at 0.01 m, then 2,000 kN/m), pushed by a constant 100 kN from rest
/// (output steps of 0.1 s, the smallest substep 0.0125 s), the history's own fields `fields` added. At
/// 0.1 s the falling segment beats the inertia (20 x 4 / 0.1^2 = 8,000 kN/m): the start is the lowest
/// unbalance of every move, so Newton finds no new lowest; at 0.05 s (32,000 kN/m) the step converges.
fn stall_model(fields: serde_json::Value) -> Model {
    let mut case = json!({
        "id": "STALL",
        "type": "direct",
        "nonlinear": true,
        "loads": [{"dir": "X", "function": "CONST", "scale": -5.0}],
        "steps": {"count": 2, "dt": 0.1},
        "substeps": {"min": 0.0125}
    });
    for (k, v) in fields.as_object().unwrap() {
        case[k] = v.clone();
    }
    column_with_link_model(
        json!({
            "id": "LP",
            "stiffness": {"U1": 2000.0},
            "nonlinear": {"U1": {"law": "multilinear",
                "points": [[-1.0, -2000.0], [0.0, 0.0], [0.01, -200.0], [1.0, 1780.0]]}}
        }),
        json!([{"id": "CONST", "points": [[0.0, 1.0], [1.0, 1.0]]}]),
        json!([case]),
    )
}

/// The summary line of history case `id` and the progress lines of its substeps when `model`
/// runs with progress on.
fn summary_and_progress(model: &Model, id: &str) -> (String, Vec<String>, String) {
    let (log, lines) = kept_log(true);
    let (results, json) = run_with_log(model, log);
    let summary = results
        .notes
        .iter()
        .find(|l| l.starts_with(&format!("history case {id}: direct nonlinear")))
        .expect("the summary line")
        .clone();
    let progress = lines
        .lock()
        .unwrap()
        .iter()
        .filter(|l| l.starts_with(&format!("history case {id}: t ")))
        .cloned()
        .collect();
    (summary, progress, json)
}

/// Each of the first `misses` full moves leaves 1.25 times the applied force out of balance,
/// with even larger residuals at the half moves. The next reaches the rising branch's
/// equilibrium. An early stall would lose the entire step (no smaller step allowed).
fn recovery_model(misses: i32, iterations: serde_json::Value) -> Model {
    let mass = 20.0;
    let load = 5.0 * mass;
    let background = 620.5321683876093 + 400.0 * mass;
    // Coordinates in units of one Newton move and the applied load. Subtract
    // column stiffness and inertia so the combined restoring force follows y.
    let point = |x: f64, y: f64| [x * 1e-4, y * load - x * 1e-4 * background];
    let mut points = vec![point(-1., -1.), point(0., 0.), point(0.1, 0.1)];
    for j in 1..=misses {
        let x = f64::from(j);
        points.extend([
            point(x - 0.5, -0.5),
            point(x - 0.1, -0.375),
            point(x + 0.1, -0.125),
        ]);
    }
    points.push(point(f64::from(misses) + 2., 2.25));
    column_with_link_model(
        json!({"id":"LP", "stiffness":{"U1": load / 1e-4 - background},
            "nonlinear":{"U1":{"law":"multilinear", "points":points}}}),
        json!([{"id":"F","points":[[0.,1.],[1.,1.]]}]),
        json!([{"id":"RECOVER","type":"direct","nonlinear":true,
            "loads":[{"dir":"X","function":"F","scale":-5.}],
            "steps":{"count":1,"dt":0.1},"substeps":{"min":0.1},
            "iterations":iterations,"line_search":{"trials":1}}]),
    )
}

/// C4b's model: the yielding kinematic link on the guided column under the enveloped sine (4 s), as one
/// history ONE, and in two pieces: A, its first 2 s, and B continuing A with the rest of the record less its
/// value at 2 s (A's load at its end is carried); each with `damping`, B with `damping_b`.
fn pieces_model(damping: serde_json::Value, damping_b: serde_json::Value) -> Model {
    let f = |k: usize| {
        let t = k as f64 * 0.01;
        (std::f64::consts::PI * t / 4.0).sin() * (2.0 * std::f64::consts::PI * t / 0.8).sin()
    };
    let whole: Vec<[f64; 2]> = (0..=400).map(|k| [k as f64 * 0.01, f(k)]).collect();
    let rest: Vec<[f64; 2]> = (0..=200)
        .map(|k| [k as f64 * 0.01, f(200 + k) - f(200)])
        .collect();
    let case = |id: &str, function: &str, count: usize, damping: &serde_json::Value| {
        let mut c = json!({
            "id": id, "type": "direct", "nonlinear": true,
            "loads": [{"dir": "X", "function": function, "scale": 4.0}],
            "steps": {"count": count, "dt": 0.01}
        });
        if !damping.is_null() {
            c["damping"] = damping.clone();
        }
        c
    };
    let mut b = case("B", "REST", 200, &damping_b);
    b["continue_from"] = json!("A");
    column_with_link_model(
        plastic_link("kinematic"),
        json!([{"id": "WHOLE", "points": whole}, {"id": "REST", "points": rest}]),
        json!([
            case("ONE", "WHOLE", 400, &damping),
            case("A", "WHOLE", 200, &damping),
            b
        ]),
    )
}

/// The history rows of case `id` (monitors roof_ux and link_f at each output step) and its summary line.
fn rows_of(results: &crate::Results, id: &str) -> (Vec<Vec<f64>>, String) {
    let head = results
        .cases
        .iter()
        .find(|c| c.id.0 == id && c.history.is_some())
        .expect("the history's head");
    let summary = results
        .notes
        .iter()
        .find(|l| l.starts_with(&format!("history case {id}: direct nonlinear")))
        .expect("the summary line")
        .clone();
    (head.history.as_ref().unwrap().history.clone(), summary)
}

/// The number after `tag` in `line` ("error -1.2e-9" -> -1.2e-9 for "error ").
fn number_after(line: &str, tag: &str) -> f64 {
    let at = line
        .find(tag)
        .unwrap_or_else(|| panic!("{tag:?} in {line}"))
        + tag.len();
    line[at..]
        .split([',', ' ', ')', ';'])
        .next()
        .unwrap()
        .parse()
        .unwrap_or_else(|_| panic!("a number after {tag:?} in {line}"))
}

/// The guided column with `link` under the enveloped sine (scale `scale`), 200 output steps of 0.01 s, the
/// history's own fields `fields` added.
fn k0_model(link: serde_json::Value, scale: f64, fields: serde_json::Value) -> Model {
    let mut case = json!({
        "id": "K0", "type": "direct", "nonlinear": true,
        "loads": [{"dir": "X", "function": "HARM", "scale": scale}],
        "steps": {"count": 200, "dt": 0.01}
    });
    for (k, v) in fields.as_object().unwrap() {
        case[k] = v.clone();
    }
    column_with_link_model(link, enveloped_sine(), json!([case]))
}
