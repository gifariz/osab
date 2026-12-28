//! A linear modal history case's modal coordinates: its loads as functions
//! of time (a ground motion's pair, one acceleration, a pattern times a function), each mode's load, the time
//! grid, each mode's damping, and each mode integrated exactly.
//!
//! - A ground acceleration along the direction `e` (the spectrum loads' `direction()`, so a history and a
//!   spectrum case turn alike) loads mode i with **minus** its participation along `e` times the acceleration;
//!   a pattern p with phi_i^T p.
//! - A ground motion is its `h1` along the load's direction (X turned by `angle`) and its `h2` at 90 degrees to
//!   it, each times the load's scale, the motion's `unit` and its `scale`.
//! - A Ritz case's static mode (a starting load on coordinates without mass, at unit stiffness) follows its
//!   load: its coordinate is psi^T p(t), its response psi (psi^T p) / (psi^T K psi) f(t) at every step;
//!   it has no rate or acceleration of its own (0 kept). A mode with an eigenvalue of 0 or less (not a
//!   static one) refuses the case, named.
//! - The notes: the share of each direction's mass the modes carry (a warning under 90 %), an output step longer
//!   than a function's step, a case that ends before its functions.

use super::damping;
use super::function::{Curve, Signal};
use super::grid::grid;
use super::modal::{integrate, Mode, Motion};
use crate::model::history::HistoryCase;
use crate::model::spectrum::{Accel, SpectrumLoad};
use crate::model::{Id, Model};
use crate::results::ModalResults;

/// A history case's modal coordinates at its output samples.
#[derive(Debug, Clone)]
pub(crate) struct Coordinates {
    /// The output samples' times: `k x dt`, k = 0 to count.
    pub(crate) times: Vec<f64>,
    /// The modes used: their place in the modal case's modes.
    pub(crate) modes: Vec<usize>,
    /// Per mode used: q, its rate and its acceleration at the samples.
    pub(crate) motion: Vec<Motion>,
    pub(crate) notes: Vec<String>,
}

/// One load as the modes see it: a ground acceleration along a direction, or a pattern's loads on every joint
/// DOF (`joint_loads`, given by the caller in the case's load order), with its function of time.
enum Source {
    Ground([f64; 3]),
    Pattern(usize),
}

/// What a modal history case works out before integrating: its time grid, the modes used, each mode's
/// frequency and damping (None for a static Ritz mode), each mode's load just after and just before every
/// time of the grid, and the shared notes.
pub(crate) struct ModalSetup {
    pub(crate) times: Vec<f64>,
    pub(crate) output: Vec<usize>,
    pub(crate) modes: Vec<usize>,
    pub(crate) mode_info: Vec<Option<Mode>>,
    pub(crate) after: Vec<Vec<f64>>,
    pub(crate) before: Vec<Vec<f64>>,
    pub(crate) notes: Vec<String>,
}

/// Prepares the grid, modes, per-mode loads and shared notes for a modal history (linear or fast).
pub(crate) fn prepare(
    model: &Model,
    case: &HistoryCase,
    modal: &ModalResults,
    pattern_loads: &[Option<Vec<f64>>],
) -> Result<ModalSetup, String> {
    let what = format!("history case {}", case.id);
    let curve = |id: &Id| -> Result<Curve, String> {
        let f = model
            .time_functions
            .iter()
            .find(|f| &f.id == id)
            .ok_or_else(|| format!("{what}: unknown time function {id}"))?;
        Curve::of(f).ok_or_else(|| match &f.file {
            Some(file) => format!(
                "{what}: time function {id}: its record file {file} was not read (see the notes)"
            ),
            None => format!("{what}: time function {id} has no values"),
        })
    };
    // The loads as (where they act, their function of time).
    let mut sources: Vec<(Source, Signal)> = Vec::new();
    for (i, l) in case.loads.iter().enumerate() {
        let signal = |curve: Curve, scale: f64| Signal::of(model, case, l, curve, scale);
        let direction = |dir: Accel| {
            SpectrumLoad {
                dir,
                function: Id(String::new()),
                scale: 0.0,
                angle: l.angle,
            }
            .direction()
        };
        if let Some(m) = &l.motion {
            let motion = model
                .ground_motions
                .iter()
                .find(|x| &x.id == m)
                .ok_or_else(|| format!("{what}: unknown ground motion {m}"))?;
            let scale = l.scale * motion.unit * motion.scale;
            sources.push((
                Source::Ground(direction(Accel::X)),
                signal(curve(&motion.h1)?, scale),
            ));
            if let Some(h2) = &motion.h2 {
                sources.push((
                    Source::Ground(direction(Accel::Y)),
                    signal(curve(h2)?, scale),
                ));
            }
        } else if let (Some(dir), Some(f)) = (l.dir, &l.function) {
            sources.push((Source::Ground(direction(dir)), signal(curve(f)?, l.scale)));
        } else if let Some(f) = &l.function {
            if pattern_loads.get(i).is_none_or(|p| p.is_none()) {
                return Err(format!("{what}: a pattern load without its loads"));
            }
            sources.push((Source::Pattern(i), signal(curve(f)?, l.scale)));
        }
    }
    // The modes used.
    let mut modes = Vec::new();
    for (i, md) in modal.modes.iter().enumerate() {
        if md.static_mode {
            modes.push(i);
            continue;
        }
        if !(md.eigenvalue > 0.0) {
            return Err(format!(
                "{what}: mode {} of modal case {} has an eigenvalue of {:.4e}: the structure is not stable on its \
                 stiffness",
                md.mode, modal.id, md.eigenvalue
            ));
        }
        modes.push(i);
    }
    if modes.is_empty() {
        return Err(format!(
            "{what}: modal case {} has no modes with mass",
            modal.id
        ));
    }
    let steps = case.steps;
    let g = grid(
        steps.count,
        steps.dt,
        sources
            .iter()
            .flat_map(|(_, s)| s.knots())
            .collect::<Vec<_>>(),
    );
    // Each load's value just after and just before each time of the grid.
    let values: Vec<(Vec<f64>, Vec<f64>)> = sources
        .iter()
        .map(|(_, s)| {
            (
                g.times.iter().map(|t| s.at(*t, true)).collect(),
                g.times.iter().map(|t| s.at(*t, false)).collect(),
            )
        })
        .collect();
    let numbered: Vec<(usize, f64)> = modes
        .iter()
        .filter(|&&i| !modal.modes[i].static_mode)
        .map(|&i| (modal.modes[i].mode, modal.modes[i].eigenvalue.sqrt()))
        .collect();
    let mut zetas = damping::ratios(case.damping.as_ref(), &numbered).into_iter();
    let mut mode_info = Vec::with_capacity(modes.len());
    let mut after = Vec::with_capacity(modes.len());
    let mut before = Vec::with_capacity(modes.len());
    for &i in &modes {
        let md = &modal.modes[i];
        // The mode's factor on each load.
        let factors: Vec<f64> = sources
            .iter()
            .map(|(src, _)| match src {
                Source::Ground(e) => -(0..3).map(|d| md.participation[d] * e[d]).sum::<f64>(),
                Source::Pattern(k) => {
                    let p = pattern_loads[*k].as_ref().expect("checked above");
                    md.shape
                        .iter()
                        .enumerate()
                        .map(|(n, s)| {
                            s.values
                                .as_array()
                                .iter()
                                .zip(&p[n * 6..n * 6 + 6])
                                .map(|(a, b)| a * b)
                                .sum::<f64>()
                        })
                        .sum()
                }
            })
            .collect();
        let load = |as_after: bool| -> Vec<f64> {
            (0..g.times.len())
                .map(|k| {
                    factors
                        .iter()
                        .zip(&values)
                        .map(|(f, v)| f * if as_after { v.0[k] } else { v.1[k] })
                        .sum()
                })
                .collect()
        };
        after.push(load(true));
        before.push(load(false));
        if md.static_mode {
            mode_info.push(None);
        } else {
            let zeta = zetas.next().expect("a ratio per finite mode");
            // sqrt(eigenvalue): the circular frequency as the modal case makes it (a replay's modes keep the
            // eigenvalue only).
            mode_info.push(Some(Mode {
                omega: md.eigenvalue.sqrt(),
                zeta,
            }));
        }
    }
    // The notes.
    let mut notes = Vec::new();
    let end = steps.count as f64 * steps.dt;
    for (_, s) in &sources {
        let h = s.smallest_step();
        if steps.dt > h * (1.0 + 1e-9) {
            notes.push(format!(
                "Warning: {what}: its output step {} is longer than its functions' step {h}: peaks between the \
                 samples are missed",
                steps.dt
            ));
            break;
        }
    }
    if let Some(last) = sources
        .iter()
        .map(|(_, s)| s.end())
        .fold(None, |a: Option<f64>, e| Some(a.map_or(e, |a| a.max(e))))
    {
        if end < last * (1.0 - 1e-9) {
            notes.push(format!(
                "Warning: {what}: it ends at {end} s, before its functions end at {last} s"
            ));
        }
    }
    for (d, name) in ["UX", "UY", "UZ"].iter().enumerate() {
        let along = sources.iter().any(|(src, _)| match src {
            Source::Ground(e) => e[d].abs() > 1e-12,
            Source::Pattern(_) => false,
        });
        if !along {
            continue;
        }
        let carried = modes
            .iter()
            .map(|&i| modal.modes[i].mass_ratio[d])
            .sum::<f64>()
            * 100.0;
        notes.push(format!(
            "{}history case {}: its modes carry {carried:.1} % of the mass along {name}{}",
            if carried < 90.0 { "Warning: " } else { "" },
            case.id,
            if carried < 90.0 {
                " (below 90 %: more modes, or Ritz vectors started from its directions)"
            } else {
                ""
            }
        ));
    }
    Ok(ModalSetup {
        times: g.times,
        output: g.output,
        modes,
        mode_info,
        after,
        before,
        notes,
    })
}

/// The modal coordinates of history case `case` of `model` on the modes of `modal`; `pattern_loads`: for each of
/// the case's loads in order, a pattern load's loads on every joint DOF (joints x 6), None for the others.
pub(crate) fn coordinates(
    model: &Model,
    case: &HistoryCase,
    modal: &ModalResults,
    pattern_loads: &[Option<Vec<f64>>],
) -> Result<Coordinates, String> {
    let what = format!("history case {}", case.id);
    let setup = prepare(model, case, modal, pattern_loads)?;
    let periodic = case.start == crate::model::history::HistoryStart::Periodic;
    let mut motion = Vec::with_capacity(setup.modes.len());
    for (idx, &i) in setup.modes.iter().enumerate() {
        let md = &modal.modes[i];
        let after = &setup.after[idx];
        let before = &setup.before[idx];
        let Some(m) = setup.mode_info[idx] else {
            // Its load's share at each output sample (just after it: the start's value at 0).
            let q: Vec<f64> = setup
                .output
                .iter()
                .map(|&k| if k == 0 { after[k] } else { before[k] })
                .collect();
            let n = q.len();
            motion.push(Motion {
                q,
                rate: vec![0.0; n],
                acceleration: vec![0.0; n],
            });
            continue;
        };
        motion.push(
            integrate(m, &setup.times, &setup.output, after, before, periodic)
                .map_err(|e| format!("{what}: mode {}: {e}", md.mode))?,
        );
    }
    Ok(Coordinates {
        times: setup.output.iter().map(|&k| setup.times[k]).collect(),
        modes: setup.modes,
        motion,
        notes: setup.notes,
    })
}
