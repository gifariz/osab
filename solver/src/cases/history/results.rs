//! The results of history cases.
//!
//! - The modes' results at unit amplitude (`cases::unit_modes`, the spectrum cases' block) times the modal
//!   coordinates give every value at every sample. The case's **maximum and minimum** are their extremes over
//!   the samples, for the run's kinds only; the replay makes any other kind again the same way. Threads share the
//!   values; each value sums its modes in mode order, so the bits do not depend on the thread count.
//! - **Histories:** a monitor that is one value (a joint's displacement, a base reaction, a link's measure, a
//!   strain gauge, a generalized displacement) is that value's row of the modes times q; a story drift monitor
//!   takes the story's joint drifts at every sample, then the largest by size.
//! - **Snapshots** at the peaks of the named monitors and at the given times (the nearest sample): the
//!   displacements sum the mode shapes times q, recovered as a case.
//! - Handed on in one piece: a head with the step table, the histories and the modal coordinates
//!   ([`HistoryRecord`]); then the snapshots; then the maximum and the minimum. Never a result per sample. In a
//!   replay, the maximum and minimum only.
//!
//! A pattern load: its equivalent joint loads (joint loads, and the fixed-end forces of loads inside members and
//! areas, self-weight included) load the modes; its own field at no displacement (the members' fixed-end forces,
//! the loads at supported joints) is added to every result times its function's value, a column beside the
//! modes whose coordinate is f(t). Automatic wind and seismic loads are refused.

use super::fast::{run_fast, FastOutput};
use super::function::{Curve, Signal};
use super::run::{coordinates, prepare, Coordinates};

type FastSnap<'a> = (&'a [Option<ComponentState>], &'a [f64], &'a [Vec<f64>]);
use crate::cases::modal::OtherModal;
use crate::cases::unit_modes::{unit_modes, UnitModes};
use crate::cases::{Cases, ContinuedHistory, Displacements};
use crate::combine;
use crate::dof::NDF;
use crate::loads::{case_loads, LoadContext};
use crate::model::cases::ModalCase;
use crate::model::history::{HistoryCase, HistoryType};
use crate::model::monitors::{LinkMeasure, Measure};
use crate::model::{Id, LoadCase, LINK_DIRECTIONS};
use crate::recovery::history::Kinds;
use crate::results::monitors::{
    history_columns, history_columns_without_kinematics, is_kinematic, monitor_value,
    omitted_kinematic_notes,
};
use crate::results::{
    CaseResults, ComponentValues, HistoryRecord, ModalResults, Saved, Step, StepRecord,
};
use crate::run::history_together::{
    history_side_by_side, run_side_by_side, DirectCaseOutput, HistoryCaseSink, HistorySink,
};
use crate::structure::laws::{ComponentState, Laws, Owner};
use crate::structure::Structure;
use crate::Error;
use std::collections::HashMap;
use std::sync::atomic::AtomicBool;

/// The loads' context of a history case's pattern loads (the model's frames and shells; no periods: automatic
/// loads are refused).
fn load_context<'a>(
    structure: &'a Structure,
    inactive: &'static [usize],
    floor: crate::diaphragm::FloorAt<'a>,
) -> LoadContext<'a> {
    LoadContext {
        model: structure.model,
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
        floor,
        periods: &[],
        modes: None,
    }
}

/// Load `i` of a history case as a function of time.
fn signal(model: &crate::model::Model, case: &HistoryCase, i: usize) -> Result<Signal, Error> {
    let l = &case.loads[i];
    let f = l.function.as_ref().ok_or_else(|| {
        Error::Invalid(format!(
            "history case {}: a load without its function",
            case.id
        ))
    })?;
    let curve = model
        .time_functions
        .iter()
        .find(|x| &x.id == f)
        .and_then(Curve::of)
        .ok_or_else(|| Error::Invalid(format!("history case {}: time function {f}", case.id)))?;
    Ok(Signal::of(model, case, l, curve, l.scale))
}

/// Refuses a pattern load's automatic wind and seismic loads (they need the modes and periods of a load case).
fn plain_loads(what: &str, pattern: &Id, lc: &LoadCase) -> Result<(), Error> {
    if lc.wind_loads.is_empty() && lc.seismic_loads.is_empty() && lc.auto_wind.is_empty() {
        return Ok(());
    }
    Err(Error::Invalid(format!(
        "{what}: pattern {pattern} has automatic wind or seismic loads: a history case does not take them"
    )))
}

/// A column beside the modes: a pattern load's field at no displacement (`values`, as the modes') and its
/// coordinate at each sample (the load's function).
pub(crate) struct Field {
    values: Vec<f64>,
    at: Vec<f64>,
}

/// Each value's largest and smallest over the samples: value p at sample k is the sum over the modes, in their
/// order, of `by_value[p m + i] q[k m + i]`, then over the `fields` in theirs, then over any sparse extra link
/// columns; on `threads` threads, the values shared among them.
fn extremes(
    by_value: &[f64],
    q: &[f64],
    m: usize,
    fields: &[Field],
    extra_by_value: &[Vec<(usize, f64)>],
    extra_at: &[Vec<f64>],
    threads: usize,
) -> (Vec<f64>, Vec<f64>) {
    let n = by_value.len() / m;
    let samples = q.len() / m;
    if samples == 0 {
        return (vec![0.0; n], vec![0.0; n]);
    }
    let mut hi = vec![0.0f64; n];
    let mut lo = vec![0.0f64; n];
    let work = |from: usize, hi: &mut [f64], lo: &mut [f64]| {
        for (j, (h, l)) in hi.iter_mut().zip(lo.iter_mut()).enumerate() {
            let idx = from + j;
            let row = &by_value[idx * m..(idx + 1) * m];
            let extras = extra_by_value.get(idx).map_or(&[][..], Vec::as_slice);
            let (mut a, mut b) = (f64::NEG_INFINITY, f64::INFINITY);
            for k in 0..samples {
                let mut v: f64 = row
                    .iter()
                    .zip(&q[k * m..k * m + m])
                    .map(|(x, y)| x * y)
                    .sum();
                for f in fields {
                    v += f.values[idx] * f.at[k];
                }
                for &(ci, coef) in extras {
                    v += coef * extra_at[ci][k];
                }
                a = a.max(v);
                b = b.min(v);
            }
            *h = a;
            *l = b;
        }
    };
    let t = threads.clamp(1, n.max(1));
    // One thread (the browser build's): no thread started.
    if t == 1 {
        work(0, &mut hi, &mut lo);
        return (hi, lo);
    }
    let per = n.div_ceil(t).max(1);
    std::thread::scope(|s| {
        for ((h, l), from) in hi
            .chunks_mut(per)
            .zip(lo.chunks_mut(per))
            .zip((0..n).step_by(per))
        {
            s.spawn(move || work(from, h, l));
        }
    });
    (hi, lo)
}

/// Governing max/min component rows for laws with memory across saved samples (`steps`:
/// `[deformation, force, plastic, tangent]`).
fn component_bounds(
    laws: &Laws,
    structure: &Structure,
    states: &[Vec<Option<ComponentState>>],
) -> (Vec<ComponentValues>, Vec<ComponentValues>) {
    let model = structure.model;
    let mut hi: Vec<ComponentValues> = Vec::new();
    let mut lo: Vec<ComponentValues> = Vec::new();
    let mut hi_steps: Vec<[usize; 4]> = Vec::new();
    let mut lo_steps: Vec<[usize; 4]> = Vec::new();
    for (k, sample) in states.iter().enumerate() {
        let rows: Vec<ComponentValues> = laws
            .components
            .iter()
            .zip(sample)
            .filter_map(|(c, s)| {
                let (Owner::Link(li), Some(s)) = (c.owner, s) else {
                    return None;
                };
                Some(ComponentValues {
                    element: model.links[structure.linear_links[li].index].id.clone(),
                    direction: LINK_DIRECTIONS[c.direction].to_string(),
                    deformation: s.deformation,
                    force: s.force,
                    plastic: s.plastic,
                    tangent: s.tangent,
                    branch: s.branch,
                    steps: None,
                })
            })
            .collect();
        if rows.is_empty() {
            continue;
        }
        if hi.is_empty() {
            hi = rows.clone();
            lo = rows;
            hi_steps = vec![[k; 4]; hi.len()];
            lo_steps = vec![[k; 4]; lo.len()];
            continue;
        }
        for (i, c) in rows.iter().enumerate() {
            let vals = [c.deformation, c.force, c.plastic, c.tangent];
            let mut hi_arr = [hi[i].deformation, hi[i].force, hi[i].plastic, hi[i].tangent];
            let mut lo_arr = [lo[i].deformation, lo[i].force, lo[i].plastic, lo[i].tangent];
            for v in 0..4 {
                if vals[v] > hi_arr[v] {
                    hi_arr[v] = vals[v];
                    hi_steps[i][v] = k;
                }
                if vals[v] < lo_arr[v] {
                    lo_arr[v] = vals[v];
                    lo_steps[i][v] = k;
                }
            }
            [hi[i].deformation, hi[i].force, hi[i].plastic, hi[i].tangent] = hi_arr;
            [lo[i].deformation, lo[i].force, lo[i].plastic, lo[i].tangent] = lo_arr;
        }
    }
    for (c, steps) in hi.iter_mut().zip(hi_steps) {
        c.steps = Some(steps);
    }
    for (c, steps) in lo.iter_mut().zip(lo_steps) {
        c.steps = Some(steps);
    }
    (hi, lo)
}

/// Share (%) of each law direction's static response `b^T K^-1 b` held by `modal`'s modes.
fn static_share_note(
    case_id: &Id,
    structure: &Structure,
    laws: &Laws,
    modal: &ModalResults,
    modes: &[usize],
    phi: &[f64],
    factor: &crate::sparse::Factor,
) -> Option<String> {
    let model = structure.model;
    let nl = laws.components.len();
    if nl == 0 {
        return None;
    }
    let mut shares: Vec<(f64, String)> = Vec::with_capacity(nl);
    for (i, c) in laws.components.iter().enumerate() {
        let Owner::Link(li) = c.owner else {
            continue;
        };
        let id = &model.links[structure.linear_links[li].index].id;
        let label = format!("link {id} ({})", LINK_DIRECTIONS[c.direction]);
        let mut p = vec![0.0f64; structure.map.n_eq];
        for &(dof, coef) in &c.b {
            let node = dof / NDF;
            let mut f = [0.0f64; NDF];
            f[dof % NDF] = coef;
            for (master, fc) in structure.ties.carried(node, &f) {
                for (a, &v) in fc.iter().enumerate() {
                    if let Some(eq) = structure.map.eq[master * NDF + a] {
                        p[eq] += v;
                    }
                }
            }
        }
        let mut x = p.clone();
        factor.solve(&mut x);
        let energy: f64 = p.iter().zip(&x).map(|(a, b)| a * b).sum();
        let reached: f64 = modes
            .iter()
            .enumerate()
            .map(|(n, &mi)| {
                let val = phi[n * nl + i];
                let md = &modal.modes[mi];
                if md.static_mode {
                    val * val
                } else {
                    val * val / md.eigenvalue
                }
            })
            .sum();
        let pct = if energy > 0.0 {
            100.0 * reached / energy
        } else {
            100.0
        };
        shares.push((pct, label));
    }
    if shares.is_empty() {
        return None;
    }
    shares.sort_by(|a, b| a.0.total_cmp(&b.0));
    let low: Vec<&(f64, String)> = shares.iter().filter(|(pct, _)| *pct < 95.0).collect();
    if low.len() == 1 {
        let (pct, label) = low[0];
        Some(format!(
            "Warning: history case {case_id}: its modes hold only {pct:.1} % of what {label} does to the structure at rest: the link's force may be far off (take more modes, or Ritz vectors started from a load at the link's joints)"
        ))
    } else if low.len() > 1 {
        let shown: Vec<String> = low
            .iter()
            .take(5)
            .map(|(pct, label)| format!("{label} ({pct:.1} %)"))
            .collect();
        let tail = if low.len() > 5 {
            format!(", and {} others", low.len() - 5)
        } else {
            String::new()
        };
        Some(format!(
            "Warning: history case {case_id}: its modes hold under 95 % of what these links do to the structure at rest ({}{tail}): the links' forces may be far off (take more modes, or Ritz vectors started from a load at the link's joints)",
            shown.join(", ")
        ))
    } else {
        let (pct, label) = &shares[0];
        Some(format!(
            "history case {case_id}: its modes hold at least {pct:.1} % of what the links do to the structure at rest (lowest: {label})"
        ))
    }
}

/// What a history needs of each monitor: its row of the modes, a plastic deformation read directly
/// from the committed component states, or (a story drift) the rows of the story's joint drifts in
/// its direction.
enum Probe {
    Fiber {
        edges: [Vec<(usize, f64)>; 2],
        modes: [Vec<f64>; 2],
        compression: bool,
    },
    Plastic(usize),
    Value(Vec<f64>),
    StoryDrift(Vec<Vec<f64>>),
}

/// Stop before a modal case or one that needs a state from this stretch.
fn direct_stretch(cases: &[&HistoryCase]) -> usize {
    let mut ids = std::collections::HashSet::new();
    for (i, case) in cases.iter().enumerate() {
        if case.kind != HistoryType::Direct
            || case
                .continue_from
                .as_ref()
                .is_some_and(|id| ids.contains(id))
        {
            return i;
        }
        ids.insert(&case.id);
    }
    cases.len()
}

impl Cases<'_> {
    /// The history cases, handed on before every other case, each on its modal case's modes (or integrated
    /// directly for `type: "direct"`).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn history(
        &mut self,
        first: Option<&OtherModal>,
        others: &[OtherModal],
        woodbury_limit: usize,
        histories_at_once: usize,
        history_sink: Option<&dyn HistorySink>,
        stop: &std::sync::atomic::AtomicBool,
        select: &dyn Fn(&HistoryCase) -> bool,
        continued: &HashMap<Id, ContinuedHistory>,
        skipped: &HashMap<Id, String>,
    ) -> Result<(), Error> {
        let structure = self.recover.structure;
        let model = structure.model;
        let replay = matches!(self.displacements, Displacements::Stored(_));
        let mut cache: Option<(Id, bool, ModalResults, UnitModes)> = None;
        let direct_modal = |case: &HistoryCase| -> Result<Option<&ModalResults>, Error> {
            let what = format!("history case {}", case.id);
            Ok(if case.uses_modal() {
                let mc = match &case.modal {
                    Some(id) => model.modal_case(id),
                    None => model.first_modal(),
                }
                .ok_or_else(|| Error::Invalid(format!("{what}: the model has no modal case")))?;
                let run = if Some(&mc.id) == model.first_modal().map(|f| &f.id) {
                    first
                } else {
                    others.iter().find(|o| o.id == mc.id)
                };
                Some(run.and_then(|o| o.results.as_ref()).ok_or_else(|| {
                    Error::Invalid(format!("{what}: its modal case {} has no modes", mc.id))
                })?)
            } else {
                // Optional modal results for the short-period substep warning when the default modal
                // case shares the same mass source.
                model
                    .first_modal()
                    .filter(|mc| {
                        model.same_mass_source(mc.mass_source.as_ref(), case.mass_source.as_ref())
                    })
                    .and(first)
                    .and_then(|o| o.results.as_ref())
            })
        };
        let selected: Vec<_> = model
            .history_cases
            .iter()
            .filter(|case| select(case))
            .collect();
        let mut pos = 0;
        let mut end = 0;
        while pos < selected.len() {
            let case = selected[pos];
            if !replay && pos >= end && case.kind == HistoryType::Direct {
                end = pos
                    + direct_stretch(&selected[pos..]).min(
                        selected[pos..]
                            .iter()
                            .take_while(|c| !skipped.contains_key(&c.id))
                            .count(),
                    );
                let batch = &selected[pos..end];
                if batch.len() > 1 {
                    let plan = history_side_by_side(
                        structure,
                        batch,
                        |case| {
                            direct_modal(case)
                                .ok()
                                .flatten()
                                .map_or(0, |m| m.modes.len())
                        },
                        woodbury_limit,
                        histories_at_once,
                    );
                    if plan.side_by_side > 1 {
                        let Displacements::Solve(factor) = self.displacements else {
                            unreachable!()
                        };
                        let resources = plan.case_resources(structure.resources);
                        let log = &structure.log;
                        let runs = super::direct::Runs {
                            first,
                            others,
                            continued,
                        };
                        // Reserve case folders in release order before dispatching workers.
                        let cols = history_sink.map(|_| history_columns(model));
                        type ReservedStream = (
                            Box<dyn HistoryCaseSink>,
                            Option<crate::run::history_together::HistoryRestart>,
                        );
                        let reserved: Vec<std::sync::Mutex<Option<ReservedStream>>> =
                            match (history_sink, cols.as_deref()) {
                                (Some(sink), Some(cols)) => batch
                                    .iter()
                                    .map(|c| {
                                        sink.begin(&c.id.0, cols)
                                            .map(Some)
                                            .map(std::sync::Mutex::new)
                                    })
                                    .collect::<Result<_, _>>()?,
                                _ => Vec::new(),
                            };
                        // Before dispatch: lines captured by a worker appear only on release.
                        let kinds: Vec<_> = batch
                            .iter()
                            .map(|case| {
                                super::direct::log_folder_size(structure, case);
                                Kinds::for_run(case, &self.order)
                            })
                            .collect();
                        run_side_by_side(
                            batch.len(),
                            plan.side_by_side,
                            |i| {
                                let _limits = resources.expose_limits();
                                let case = batch[i];
                                let stream = reserved.get(i).and_then(|slot| {
                                    slot.lock().unwrap_or_else(|e| e.into_inner()).take()
                                });
                                // Report a missing modal case at its own place in the release order.
                                let modal = direct_modal(case)?;
                                DirectCaseOutput::collect(log, |notes, clock, out, deliver| {
                                    let mut worker = Cases {
                                        end_points: self.end_points,
                                        displacements: Displacements::Solve(factor),
                                        blocks: self.blocks,
                                        mended: self.mended,
                                        first_order: self.first_order,
                                        unstressed: self.unstressed,
                                        recover: self.recover,
                                        n_nodes: self.n_nodes,
                                        inactive: self.inactive,
                                        order: combine::Order::empty(model),
                                        out,
                                        notes,
                                        clock,
                                        buckled: Vec::new(),
                                    };
                                    let resolved = super::damping::resolve_rayleigh(
                                        case,
                                        modal,
                                        worker.notes,
                                    )?;
                                    super::damping::note_modal_frequency_cap(
                                        &resolved,
                                        modal,
                                        worker.notes,
                                    );
                                    let limit = plan.damping_limit(
                                        woodbury_limit,
                                        structure.map.n_eq,
                                        modal.map_or(0, |m| m.modes.len()),
                                    );
                                    super::direct::run_direct_case(
                                        &mut worker,
                                        &resolved,
                                        kinds[i],
                                        modal,
                                        limit,
                                        continued.get(&case.id),
                                        &runs,
                                        stream,
                                        stop,
                                        deliver,
                                    )
                                })
                            },
                            |i, mut buf| {
                                let case = batch[i];
                                if kinds[i] != Kinds::envelopes(case) {
                                    // Bounds needed by combinations travel with the worker
                                    // until its turn. Publish just the requested fields.
                                    let (max, min) = if let Some((_, max, min)) = &mut buf.streamed
                                    {
                                        (max, min)
                                    } else {
                                        let (hi, lo) = buf.bounds.expect("buffered bounds");
                                        let [max, min] = buf
                                            .results
                                            .get_disjoint_mut([hi, lo])
                                            .expect("distinct bounds");
                                        (max, min)
                                    };
                                    super::direct::take_direct_bounds(
                                        &mut self.order,
                                        case,
                                        max,
                                        min,
                                    )?;
                                    return buf.release_to_sinks(
                                        |_, _| Ok(()),
                                        self.out,
                                        history_sink,
                                        self.notes,
                                        log,
                                        crate::timing::phase,
                                    );
                                }
                                buf.release_to(
                                    &mut self.order,
                                    self.out,
                                    history_sink,
                                    self.notes,
                                    log,
                                )
                            },
                        )?;
                        *self.clock = crate::timing::Clock::new();
                        pos = end;
                        continue;
                    }
                }
            }
            pos += 1;
            let what = format!("history case {}", case.id);
            if case.kind == HistoryType::Direct {
                let why = skipped.get(&case.id);
                if replay || why.is_some() {
                    // Direct histories store all kinds on disk (`stored = true`); during a folder replay
                    // for other cases, hand zero bounds with the replay's own result layout to the
                    // combination tracker so combinations waiting on this case match every other part's
                    // frame without re-integrating (the folder writer skips storing them because they are
                    // marked `made_by_run`).
                    let all = why.map(|_| self.recover.every_kind());
                    let base = all.as_ref().unwrap_or(self.recover).case(
                        case.id.clone(),
                        None,
                        vec![0.0; self.n_nodes * NDF],
                        vec![0.0; self.n_nodes * NDF],
                        vec![[0.0; 12]; structure.frames.len()],
                        vec![Vec::new(); structure.frames.len()],
                        vec![Vec::new(); model.areas.len()],
                        Vec::new(),
                        false,
                        false,
                    );
                    let mut max = combine::envelope_template(&base);
                    max.step = Some(Step::Max);
                    max.saved = Some(Saved::Bounds {
                        count: if why.is_some() {
                            0
                        } else {
                            case.steps.count + 1
                        },
                    });
                    if let Some(why) = why {
                        self.notes.push(crate::cases::staged::not_run_warning(
                            model,
                            "history case",
                            &case.id,
                            why,
                        ));
                        max.stopped = Some(format!("{}{why}", combine::NOT_RUN_PREFIX));
                    }
                    let mut min = max.clone();
                    min.step = Some(Step::Min);
                    self.order.take_bounds(&max, &min)?;
                    (self.out)(max)?;
                    (self.out)(min)?;
                    continue;
                }
                let modal_ref = direct_modal(case)?;
                let resolved = super::damping::resolve_rayleigh(case, modal_ref, self.notes)?;
                super::damping::note_modal_frequency_cap(&resolved, modal_ref, self.notes);
                let stream = match history_sink {
                    Some(sink) => Some(sink.begin(&case.id.0, &history_columns(model))?),
                    None => None,
                };
                let mut deliver = |s: Box<dyn HistoryCaseSink>, max, min| {
                    let sink = history_sink.expect("streamed case requires a history sink");
                    sink.finish(s, max, min)
                };
                super::direct::log_folder_size(structure, case);
                let kinds = Kinds::for_run(case, &self.order);
                super::direct::run_direct_case(
                    self,
                    &resolved,
                    kinds,
                    modal_ref,
                    woodbury_limit,
                    continued.get(&case.id),
                    &super::direct::Runs {
                        first,
                        others,
                        continued,
                    },
                    stream,
                    stop,
                    &mut deliver,
                )?;
                continue;
            }
            let mc = match &case.modal {
                Some(id) => model.modal_case(id),
                None => model.first_modal(),
            }
            .ok_or_else(|| Error::Invalid(format!("{what}: the model has no modal case")))?;
            let run = if Some(&mc.id) == model.first_modal().map(|f| &f.id) {
                first
            } else {
                others.iter().find(|o| o.id == mc.id)
            };
            let Some(modal) = run.and_then(|o| o.results.as_ref()) else {
                return Err(Error::Invalid(format!(
                    "{what}: its modal case {} has no modes",
                    mc.id
                )));
            };
            let masses = run.expect("modal results").masses(structure);
            // The modes (a Ritz case's static modes too: they follow their loads), the modes' results at unit
            // amplitude (once per modal case and kind set).
            let every = self.order.every_kind(&case.id);
            if cache
                .as_ref()
                .is_none_or(|(id, all, ..)| *id != mc.id || *all != every)
            {
                drop(cache.take());
                let finite = ModalResults {
                    id: modal.id.clone(),
                    modes: modal.modes.to_vec(),
                    masses: Vec::new(),
                    free_mass: modal.free_mass,
                    centre_of_mass: modal.centre_of_mass,
                    load_participation: Vec::new(),
                };
                if finite.modes.iter().all(|md| md.static_mode) {
                    return Err(Error::Invalid(format!(
                        "{what}: modal case {} has no modes with mass",
                        mc.id
                    )));
                }
                let drift = model.monitors.iter().any(|m| m.story_drift.is_some());
                let all_recover = every.then(|| self.recover.every_kind());
                let rec = all_recover.as_ref().unwrap_or(self.recover);
                let unit = unit_modes(rec, &finite, drift, self.n_nodes, masses);
                cache = Some((mc.id.clone(), every, finite, unit));
            }
            let (_, _, finite, unit) = cache.as_ref().expect("made above");
            self.history_case(case, mc, finite, unit, every, masses, stop)?;
        }
        Ok(())
    }

    /// A free joint load excites the modes. Its force in a link, like that
    /// in a frame, comes from the modes alone. Cancel the direct nodal term
    /// at a dependent DOF too, whichever end the constraint eliminated.
    /// A load that reaches a restraint still contributes its own field.
    fn modal_link_forces(
        &self,
        modal: &ModalResults,
        masses: &[[f64; NDF]],
        q: &[f64],
        nodal: &[f64],
    ) -> Vec<f64> {
        let mut forces = self.recover.tied_mass(masses, |k| {
            -modal
                .modes
                .iter()
                .zip(q)
                .filter(|(md, _)| !md.static_mode)
                .map(|(md, x)| md.eigenvalue * x * md.shape[k / NDF].values.as_array()[k % NDF])
                .sum::<f64>()
        });
        let s = self.recover.structure;
        for (k, &p) in nodal.iter().enumerate() {
            if p == 0.0 || s.ties.own[k] {
                continue;
            }
            if let Some(parts) = &s.ties.parts[k / NDF] {
                if parts.iter().all(|(n, t)| {
                    t[k % NDF]
                        .iter()
                        .enumerate()
                        .all(|(d, &x)| x == 0.0 || s.map.eq[n * NDF + d].is_some())
                }) {
                    forces[k] += p;
                }
            }
        }
        forces
    }

    #[allow(clippy::too_many_arguments)]
    fn history_case(
        &mut self,
        case: &HistoryCase,
        mc: &ModalCase,
        modal: &ModalResults,
        unit: &UnitModes,
        every: bool,
        masses: &[[f64; NDF]],
        stop: &AtomicBool,
    ) -> Result<(), Error> {
        let recover = self.recover;
        let all_recover = every.then(|| recover.every_kind());
        let field_recover = all_recover.as_ref().unwrap_or(recover);
        let structure = recover.structure;
        let model = structure.model;
        let what = format!("history case {}", case.id);
        let n_nodes = self.n_nodes;
        let floor =
            |g: &crate::diaphragm::Level, p| structure.floors.at(model, &structure.groups, g, p);
        let cx = load_context(structure, self.inactive, &floor);
        let drift = model.monitors.iter().any(|m| m.story_drift.is_some());
        // Each pattern load's equivalent joint loads on every DOF (for the modes), and its field at no
        // displacement at unit function value (a column beside the modes).
        let mut pattern_loads: Vec<Option<Vec<f64>>> = Vec::with_capacity(case.loads.len());
        let mut fields: Vec<(usize, Vec<f64>)> = Vec::new();
        for (i, l) in case.loads.iter().enumerate() {
            match (&l.pattern, &l.loads) {
                (Some(p), Some(lc)) => {
                    plain_loads(&what, p, lc)?;
                    let (ld, rhs) = case_loads(&cx, lc, None, &mut Vec::new())?;
                    let mut pd = vec![0.0f64; n_nodes * NDF];
                    for (kk, e) in structure.map.eq.iter().enumerate() {
                        if let Some(e) = e {
                            pd[kk] = rhs[*e];
                        }
                    }
                    let inertia = self.modal_link_forces(modal, masses, &[], &ld.nodal);
                    pattern_loads.push(Some(pd));
                    let r0 = field_recover.with_inertia(&inertia).case(
                        case.id.clone(),
                        None,
                        vec![0.0f64; n_nodes * NDF],
                        ld.nodal,
                        ld.fixed,
                        ld.elem_loads,
                        ld.shell_loads,
                        ld.applied_member,
                        drift,
                        false,
                    );
                    let v = combine::values(&r0);
                    // A field that is zero everywhere (joint loads on free joints only) adds nothing.
                    if v.iter().any(|x| *x != 0.0) {
                        fields.push((i, v));
                    }
                }
                (Some(p), None) => {
                    return Err(Error::Invalid(format!("{what}: unknown load pattern {p}")))
                }
                _ => pattern_loads.push(None),
            }
        }
        let (c, fast): (Coordinates, Option<FastOutput>) = if case.is_fast() {
            let laws = structure.laws.as_ref().ok_or_else(|| {
                Error::Invalid(format!("{what}: the model has no nonlinear link laws"))
            })?;
            let setup = prepare(model, case, modal, &pattern_loads).map_err(Error::Invalid)?;
            let mut out = run_fast(setup, modal, structure, laws, case, stop)?;
            let coords = std::mem::replace(
                &mut out.coordinates,
                Coordinates {
                    times: Vec::new(),
                    modes: Vec::new(),
                    motion: Vec::new(),
                    notes: Vec::new(),
                },
            );
            (coords, Some(out))
        } else {
            let coords = coordinates(model, case, modal, &pattern_loads).map_err(Error::Invalid)?;
            (coords, None)
        };
        let replay = matches!(self.displacements, Displacements::Stored(_));
        let m = unit.m;
        debug_assert_eq!(m, c.modes.len());
        let samples = c.times.len();
        if !replay {
            self.notes.extend(c.notes.iter().cloned());
            let values = unit.by_value.len() / m.max(1);
            self.notes.push(format!(
                "history case {}: {} samples, {m} modes, {values} values at unit amplitude ({:.1} MB)",
                case.id,
                samples,
                (unit.by_value.len() * 8) as f64 / 1e6
            ));
            if let Some(fast) = &fast {
                let laws = structure.laws.as_ref().expect("checked above");
                self.notes.push(format!(
                    "history case {}: {} output steps, {} substeps ({} halvings), {} evaluations of the links",
                    case.id,
                    samples.saturating_sub(1),
                    fast.substeps,
                    fast.halvings,
                    fast.evaluations
                ));
                if fast.small_unfollowed > 0 {
                    let (h_min, _) = case.substep_bounds();
                    let worst = if fast.worst_ratio >= 10.0 {
                        format!("{:.0}", fast.worst_ratio)
                    } else {
                        format!("{:.1}", fast.worst_ratio)
                    };
                    self.notes.push(format!(
                        "Warning: history case {}: {} of {} substeps at the smallest size ({h_min:.2e} s) do not follow the links' forces closely (the worst is {worst} times over the limit): lower substeps.min",
                        case.id, fast.small_unfollowed, fast.substeps
                    ));
                }
                if let Some(reason) = &fast.stopped {
                    self.notes
                        .push(format!("Warning: history case {}: {reason}", case.id));
                }
                if let Displacements::Solve(factor) = self.displacements {
                    if mc.stiffness_from.is_none() && mc.stiffness.is_model() {
                        if let Some(note) = static_share_note(
                            &case.id, structure, laws, modal, &c.modes, &fast.phi, factor,
                        ) {
                            self.notes.push(note);
                        }
                    }
                }
            }
        }
        // q sample by sample.
        let mut q = vec![0.0f64; samples * m];
        for (i, mo) in c.motion.iter().enumerate() {
            for k in 0..samples {
                q[k * m + i] = mo.q[k];
            }
        }
        // The fields' coordinates: each load's function at the samples (just after the start, just before the
        // others).
        let fields: Vec<Field> = fields
            .into_iter()
            .map(|(i, values)| {
                let s = signal(model, case, i)?;
                let at = c
                    .times
                    .iter()
                    .enumerate()
                    .map(|(k, t)| s.at(*t, k == 0))
                    .collect();
                Ok(Field { values, at })
            })
            .collect::<Result<_, Error>>()?;
        // Sparse extra-force columns for active nonlinear link directions (omitted when s_i == 0 everywhere).
        let n_vals = unit.by_value.len() / m.max(1);
        let mut extra_by_value: Vec<Vec<(usize, f64)>> = Vec::new();
        let mut extra_at: Vec<Vec<f64>> = Vec::new();
        let mut extra_results: Vec<CaseResults> = Vec::new();
        let mut extra_inertia: Vec<Vec<f64>> = Vec::new();
        if let Some(fast) = &fast {
            let laws = structure.laws.as_ref().expect("checked above");
            let nl = laws.components.len();
            let mode_u: Vec<Vec<f64>> = c
                .modes
                .iter()
                .map(|&mi| {
                    let md = &modal.modes[mi];
                    if md.static_mode {
                        return Vec::new();
                    }
                    let mut u = vec![0.0f64; n_nodes * NDF];
                    for (j, d) in md.shape.iter().enumerate() {
                        u[j * NDF..j * NDF + NDF].copy_from_slice(&d.values.as_array());
                    }
                    structure.followers.place(&mut u);
                    u
                })
                .collect();
            extra_inertia = (0..nl)
                .map(|i| {
                    field_recover.tied_mass(masses, |k| {
                        let mut sum = 0.0;
                        for (n, u_n) in mode_u.iter().enumerate() {
                            if !u_n.is_empty() {
                                sum += u_n[k] * fast.phi[n * nl + i];
                            }
                        }
                        -sum
                    })
                })
                .collect();
            for (i, comp) in laws.components.iter().enumerate() {
                if !(0..samples).any(|k| fast.extra[k * nl + i] != 0.0) {
                    continue;
                }
                let Owner::Link(li) = comp.owner else {
                    unreachable!("checked: fast modal acts on links only");
                };
                let r_extra = field_recover.with_inertia(&extra_inertia[i]).link_extra(
                    case.id.clone(),
                    li,
                    comp.direction,
                    drift,
                );
                let v = combine::values(&r_extra);
                let ci = extra_at.len();
                if extra_by_value.is_empty() {
                    extra_by_value.resize_with(n_vals, Vec::new);
                }
                for (p, &val) in v.iter().enumerate() {
                    if val != 0.0 {
                        extra_by_value[p].push((ci, val));
                    }
                }
                extra_at.push((0..samples).map(|k| fast.extra[k * nl + i]).collect());
                if !replay {
                    extra_results.push(r_extra);
                }
            }
        }
        let (hi, lo) = extremes(
            &unit.by_value,
            &q,
            m,
            &fields,
            &extra_by_value,
            &extra_at,
            structure.resources.threads(),
        );
        let (comp_hi, comp_lo) = match &fast {
            Some(fast) => {
                let laws = structure.laws.as_ref().expect("checked above");
                component_bounds(laws, structure, &fast.states)
            }
            None => (Vec::new(), Vec::new()),
        };
        let stopped_msg = fast.as_ref().and_then(|f| f.stopped.clone());
        let stories_at_run = recover.at_run.contains(&crate::later::Kind::Stories);
        let bound = |v: &[f64], step: Step, keep_all: bool, comps: Vec<ComponentValues>| {
            let mut r = combine::with_values(&unit.template, v);
            r.id = case.id.clone();
            r.step = Some(step);
            r.saved = Some(Saved::Bounds { count: samples });
            r.components = comps;
            r.stopped = stopped_msg.clone();
            if !keep_all && !stories_at_run {
                r.joint_drifts.clear();
                r.story_drifts.clear();
                r.story_forces.clear();
                r.diaphragm_cm.clear();
            }
            r
        };
        let (max, min) = if every {
            let max_full = bound(&hi, Step::Max, true, comp_hi);
            let min_full = bound(&lo, Step::Min, true, comp_lo);
            drop((hi, lo));
            let mut max = max_full.clone();
            let mut min = min_full.clone();
            recover.keep_run_kinds(&mut max, false);
            recover.keep_run_kinds(&mut min, false);
            self.order
                .take_bounds_full(&max, &min, Some((&max_full, &min_full)))?;
            (max, min)
        } else {
            let (max, min) = (
                bound(&hi, Step::Max, false, comp_hi),
                bound(&lo, Step::Min, false, comp_lo),
            );
            drop((hi, lo));
            // A part of the combinations that take it.
            self.order.take_bounds(&max, &min)?;
            (max, min)
        };
        self.clock.lap("history: maximum and minimum");
        if replay {
            (self.out)(max)?;
            return (self.out)(min);
        }
        // The histories: each non-kinematic monitor's probe from the modes' results, one mode at a time.
        let active_monitors: Vec<&crate::model::Monitor> = model
            .monitors
            .iter()
            .filter(|mo| !is_kinematic(mo))
            .collect();
        self.notes.extend(omitted_kinematic_notes(
            model,
            "Modal history case",
            &case.id,
        ));
        let plastic_dir = |lm: LinkMeasure| -> Option<usize> {
            match lm {
                LinkMeasure::PlasticU1 => Some(0),
                LinkMeasure::PlasticU2 => Some(1),
                LinkMeasure::PlasticU3 => Some(2),
                LinkMeasure::PlasticR1 => Some(3),
                LinkMeasure::PlasticR2 => Some(4),
                LinkMeasure::PlasticR3 => Some(5),
                _ => None,
            }
        };
        let mut probes: Vec<Probe> = active_monitors
            .iter()
            .map(|mo| match mo.measure() {
                Ok(Measure::Fiber(w, measure)) => Probe::Fiber {
                    edges: structure.fiber_edges(w, measure.steel()),
                    modes: std::array::from_fn(|_| Vec::with_capacity(m)),
                    compression: measure.compression(),
                },
                Ok(Measure::Link(link_id, lm)) if fast.is_some() && plastic_dir(lm).is_some() => {
                    let d = plastic_dir(lm).unwrap();
                    let laws = structure.laws.as_ref().expect("checked above");
                    let found = laws.components.iter().position(|comp| {
                        let Owner::Link(li) = comp.owner else {
                            return false;
                        };
                        &model.links[structure.linear_links[li].index].id == link_id
                            && comp.direction == d
                    });
                    if let Some(ci) = found {
                        if fast
                            .as_ref()
                            .and_then(|f| f.states.first())
                            .and_then(|s| s.get(ci))
                            .is_some_and(Option::is_some)
                        {
                            Probe::Plastic(ci)
                        } else {
                            Probe::Value(Vec::with_capacity(m))
                        }
                    } else {
                        Probe::Value(Vec::with_capacity(m))
                    }
                }
                Ok(Measure::StoryDrift(_)) => Probe::StoryDrift(Vec::new()),
                _ => Probe::Value(Vec::with_capacity(m)),
            })
            .collect();
        // The modes' columns, then the fields', then any active link extra-force columns.
        for i in 0..m + fields.len() + extra_results.len() {
            let owned;
            let r: &CaseResults = if i < m {
                let col: Vec<f64> = (0..n_vals).map(|p| unit.by_value[p * m + i]).collect();
                owned = combine::with_values(&unit.template, &col);
                &owned
            } else if i < m + fields.len() {
                owned = combine::with_values(&unit.template, &fields[i - m].values);
                &owned
            } else {
                &extra_results[i - m - fields.len()]
            };
            for (mo, probe) in active_monitors.iter().zip(&mut probes) {
                match probe {
                    Probe::Plastic(_) => {}
                    Probe::Fiber { edges, modes, .. } => {
                        for (edge, row) in edges.iter().zip(modes) {
                            let mut strain = 0.;
                            for &(i, b) in edge {
                                let node = &model.nodes[i / NDF].id;
                                let d = r
                                    .displacements
                                    .iter()
                                    .find(|d| &d.node == node)
                                    .expect("mode joint");
                                strain += d.values.as_array()[i % NDF] * b;
                            }
                            row.push(strain);
                        }
                    }
                    Probe::Value(row) => row.push(
                        monitor_value(model, mo, r)
                            .map_err(|e| Error::Invalid(format!("{what}: {e}")))?,
                    ),
                    Probe::StoryDrift(rows) => {
                        let Ok(Measure::StoryDrift(s)) = mo.measure() else {
                            unreachable!("a story drift monitor")
                        };
                        let d = match s.direction {
                            crate::model::monitors::PlanDirection::X => 0,
                            crate::model::monitors::PlanDirection::Y => 1,
                        };
                        let joints: Vec<f64> = r
                            .joint_drifts
                            .iter()
                            .filter(|j| j.story == s.story.0)
                            .map(|j| j.drift[d])
                            .collect();
                        if joints.is_empty() {
                            return Err(Error::Invalid(format!(
                                "{what}: monitor {}: story {} has no joint drifts",
                                mo.id, s.story
                            )));
                        }
                        if rows.is_empty() {
                            rows.resize(joints.len(), Vec::with_capacity(m));
                        }
                        for (row, v) in rows.iter_mut().zip(joints) {
                            row.push(v);
                        }
                    }
                }
            }
        }
        let dot = |row: &[f64], k: usize| -> f64 {
            let modes: f64 = row[..m]
                .iter()
                .zip(&q[k * m..k * m + m])
                .map(|(a, b)| a * b)
                .sum();
            let v = row[m..m + fields.len()]
                .iter()
                .zip(&fields)
                .fold(modes, |v, (a, f)| v + a * f.at[k]);
            row[m + fields.len()..]
                .iter()
                .zip(&extra_at)
                .fold(v, |v, (a, s)| v + a * s[k])
        };
        let history: Vec<Vec<f64>> = (0..samples)
            .map(|k| {
                probes
                    .iter()
                    .map(|p| match p {
                        // Take the extreme after superposing both signed edge strains.
                        Probe::Fiber {
                            modes, compression, ..
                        } => {
                            let a = dot(&modes[0], k);
                            let b = dot(&modes[1], k);
                            if *compression {
                                a.min(b).min(0.)
                            } else {
                                a.max(b).max(0.)
                            }
                        }
                        Probe::Plastic(ci) => fast
                            .as_ref()
                            .and_then(|f| f.states.get(k))
                            .and_then(|s| s.get(*ci))
                            .and_then(|s| *s)
                            .map_or(0.0, |st| st.plastic),
                        Probe::Value(row) => dot(row, k),
                        Probe::StoryDrift(rows) => {
                            rows.iter().map(|row| dot(row, k).abs()).fold(0.0, f64::max)
                        }
                    })
                    .collect()
            })
            .collect();
        // The snapshots: the samples of the named monitors' peaks and of the given times.
        let mut snapshots: Vec<usize> = Vec::new();
        if samples > 0 {
            if let Some(s) = case.output.as_ref().and_then(|o| o.snapshots.as_ref()) {
                for id in &s.at_peak_of {
                    let j = active_monitors
                        .iter()
                        .position(|x| &x.id == id)
                        .expect("checked: a non-kinematic monitor");
                    let k = (0..samples)
                        .max_by(|a, b| history[*a][j].abs().total_cmp(&history[*b][j].abs()))
                        .unwrap_or(0);
                    snapshots.push(k);
                }
                for t in &s.times {
                    snapshots.push(((t / case.steps.dt).round() as usize).min(samples - 1));
                }
            }
        }
        snapshots.sort_unstable();
        snapshots.dedup();
        let rows: Vec<StepRecord> = c
            .times
            .iter()
            .enumerate()
            .map(|(k, t)| StepRecord {
                number: k as u32,
                flags: u32::from(snapshots.binary_search(&k).is_ok()),
                level: 0.0,
                time: *t,
                stage: 0,
                substep: 0,
            })
            .collect();
        let per_sample = |f: &dyn Fn(&super::modal::Motion) -> &Vec<f64>| -> Vec<f64> {
            let mut out = vec![0.0f64; samples * m];
            for (i, mo) in c.motion.iter().enumerate() {
                for k in 0..samples {
                    out[k * m + i] = f(mo)[k];
                }
            }
            out
        };
        let record = HistoryRecord {
            rows,
            columns: history_columns_without_kinematics(model),
            history,
            modes: modal.modes.iter().map(|md| md.mode).collect(),
            rate: per_sample(&|mo| &mo.rate),
            acceleration: per_sample(&|mo| &mo.acceleration),
            q: q.clone(),
        };
        let mut head = CaseResults::empty(case.id.clone(), None);
        head.saved = Some(Saved::History);
        head.history = Some(Box::new(record));
        self.clock.lap("history: histories");
        (self.out)(head)?;
        let nl = structure.laws.as_ref().map_or(0, |l| l.components.len());
        for &k in &snapshots {
            let fast_snap = fast.as_ref().map(|f| {
                (
                    f.states[k].as_slice(),
                    &f.extra[k * nl..(k + 1) * nl],
                    extra_inertia.as_slice(),
                )
            });
            let r = self.history_snapshot(
                case,
                modal,
                unit,
                &c,
                &pattern_loads,
                &q,
                k,
                masses,
                fast_snap,
            )?;
            (self.out)(r)?;
        }
        self.clock.lap("history: snapshots");
        (self.out)(max)?;
        (self.out)(min)
    }

    /// The results at sample k of a history case: the displacements the mode shapes times q, its pattern
    /// loads at that time.
    #[allow(clippy::too_many_arguments)]
    fn history_snapshot(
        &mut self,
        case: &HistoryCase,
        modal: &ModalResults,
        unit: &UnitModes,
        c: &Coordinates,
        pattern_loads: &[Option<Vec<f64>>],
        q: &[f64],
        k: usize,
        masses: &[[f64; NDF]],
        fast_snap: Option<FastSnap<'_>>,
    ) -> Result<CaseResults, Error> {
        let recover = self.recover;
        let structure = recover.structure;
        let model = structure.model;
        let n = self.n_nodes;
        let m = unit.m;
        let mut u = vec![0.0f64; n * NDF];
        for (i, md) in modal.modes.iter().enumerate() {
            let qi = q[k * m + i];
            for (j, d) in md.shape.iter().enumerate() {
                for (x, s) in u[j * NDF..j * NDF + NDF]
                    .iter_mut()
                    .zip(d.values.as_array())
                {
                    *x += qi * s;
                }
            }
        }
        structure.followers.place(&mut u);
        let t = c.times[k];
        // Its pattern loads at that time (the members' own field with them).
        let mut lc = LoadCase {
            id: case.id.clone(),
            ..Default::default()
        };
        for (i, l) in case.loads.iter().enumerate() {
            let (Some(_), Some(loads)) = (&pattern_loads[i], &l.loads) else {
                continue;
            };
            lc.add(loads, signal(model, case, i)?.at(t, k == 0));
        }
        let floor =
            |g: &crate::diaphragm::Level, p| structure.floors.at(model, &structure.groups, g, p);
        let cx = load_context(structure, self.inactive, &floor);
        let (ld, _) = case_loads(&cx, &lc, None, &mut Vec::new())?;
        let mut inertia = self.modal_link_forces(modal, masses, &q[k * m..(k + 1) * m], &ld.nodal);
        let mut r = if let Some((states_k, s_k, extra_inertia)) = fast_snap {
            for (&si, ei) in s_k.iter().zip(extra_inertia) {
                if si != 0.0 {
                    for (x, &v) in inertia.iter_mut().zip(ei) {
                        *x += si * v;
                    }
                }
            }
            let all_rec = recover.every_kind();
            all_rec
                .with_components(states_k, &[])
                .with_inertia(&inertia)
                .case(
                    case.id.clone(),
                    None,
                    u,
                    ld.nodal,
                    ld.fixed,
                    ld.elem_loads,
                    ld.shell_loads,
                    ld.applied_member,
                    false,
                    true,
                )
        } else {
            recover.with_inertia(&inertia).case(
                case.id.clone(),
                None,
                u,
                ld.nodal,
                ld.fixed,
                ld.elem_loads,
                ld.shell_loads,
                ld.applied_member,
                false,
                false,
            )
        };
        // Truncated modes do not supply the full free-joint equation.
        r.equilibrium = None;
        r.step = Some(Step::Number(k));
        r.saved = Some(Saved::Step { snapshot: true });
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn direct_stretches_stop_before_a_dependent_history_or_modal_case() {
        let direct = |id: &str, source: Option<&str>| -> HistoryCase {
            serde_json::from_value(serde_json::json!({
                "id": id, "type": "direct", "continue_from": source,
                "loads": [], "steps": {"count": 1, "dt": 0.01}
            }))
            .unwrap()
        };
        let a = direct("A", Some("gravity"));
        let b = direct("B", Some("gravity"));
        let c = direct("C", Some("A"));
        let d = direct("D", Some("B"));
        let mut modal = direct("M", None);
        modal.kind = HistoryType::Modal;
        let cases = [&a, &b, &c, &d, &modal, &a];
        assert_eq!(direct_stretch(&cases), 2);
        assert_eq!(direct_stretch(&cases[2..]), 2);
        assert_eq!(direct_stretch(&cases[4..]), 0);
        assert_eq!(direct_stretch(&cases[5..]), 1);
    }

    #[test]
    fn the_extremes_do_not_depend_on_the_threads() {
        // Values and coordinates of many sizes: one thread and many give the same bits.
        let m = 7;
        let mut x = 0.123456789f64;
        let mut next = || {
            x = (x * 9301.0 + 0.49297).fract();
            (x - 0.5) * 10f64.powi((x * 12.0) as i32 - 6)
        };
        let by_value: Vec<f64> = (0..997 * m).map(|_| next()).collect();
        let q: Vec<f64> = (0..301 * m).map(|_| next()).collect();
        // A pattern load's field beside the modes.
        let fields = [Field {
            values: (0..997).map(|_| next()).collect(),
            at: (0..301).map(|_| next()).collect(),
        }];
        let one = extremes(&by_value, &q, m, &fields, &[], &[], 1);
        for t in [2, 3, 8, 16] {
            let many = extremes(&by_value, &q, m, &fields, &[], &[], t);
            assert!(
                one.0
                    .iter()
                    .zip(&many.0)
                    .all(|(a, b)| a.to_bits() == b.to_bits()),
                "{t}"
            );
            assert!(
                one.1
                    .iter()
                    .zip(&many.1)
                    .all(|(a, b)| a.to_bits() == b.to_bits()),
                "{t}"
            );
        }
    }
}
