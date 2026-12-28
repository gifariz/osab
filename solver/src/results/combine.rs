//! Load combinations. A Linear Add of load cases and one-valued combinations is one
//! linear static case with the scaled loads (`as_linear_case`), solved like any other case; one that names a
//! nonlinear static case (directly or through another combination) is added from its parts' results value by
//! value instead ([`adds_results`]: a law applied to a sum is not the sum of the laws). Every other
//! combination has a maximum and a minimum, worked out value by value from its parts ([`Order`]). An SRSS
//! combination is the square root of the sum of its parts' squares, as +R (max) and -R (min); a part with
//! a maximum and a minimum counts with the larger size of the two. A response spectrum case is a part
//! with two values, +R and -R (its results are sizes without a sign); a history case and a load case with
//! steps are parts with their own maximum and minimum. A mean is the
//! mean of its parts: of their peaks (each part's larger size of its two values, shown as +R and -R) or of
//! their extremes (the maxima and, apart, the minima); its story drifts are the mean of its parts' story
//! drifts, each part's the larger of its two values'.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use super::parts::{Kept, Key, Pieces, Store};
use crate::axes;
use crate::elements::{self, Props, Side};
use crate::model::cases::MeanOf;
use crate::model::{ComboItem, ComboType, Id, LoadCase, LoadCombination, Model};
use crate::numerics::resources::Resources;
use crate::results::{CaseResults, ElementResults, Step};
use crate::Error;

/// Prefix of `CaseResults::stopped` for cases and combinations that were not run (their values are
/// all zero; combinations taking such a part carry no partial sum).
pub const NOT_RUN_PREFIX: &str = "not run: ";

/// If `stopped` marks a result that was not run, returns the reason after [`NOT_RUN_PREFIX`].
pub fn not_run_why(stopped: Option<&str>) -> Option<&str> {
    stopped.and_then(|s| s.strip_prefix(NOT_RUN_PREFIX))
}

fn combo<'a>(model: &'a Model, id: &Id) -> &'a LoadCombination {
    model
        .load_combinations
        .iter()
        .find(|c| &c.id == id)
        .expect("validated combination id")
}

fn case<'a>(model: &'a Model, id: &Id) -> &'a LoadCase {
    model
        .load_cases
        .iter()
        .find(|c| &c.id == id)
        .expect("validated case id")
}

/// How a part's values are kept: one vector (a load case, a one-valued combination), the sizes of a spectrum
/// case (its maximum +v, its minimum -v), or a maximum and a minimum of their own (a history case, a load case
/// with steps), kept side by side value by value.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PartKind {
    One,
    Spectrum,
    Pair,
}

fn has_steps(model: &Model, id: &Id) -> bool {
    model.has_steps(id)
}

fn part_kind(model: &Model, id: &Id) -> PartKind {
    if model.is_spectrum(id) {
        PartKind::Spectrum
    } else if model.is_history(id) || has_steps(model, id) {
        PartKind::Pair
    } else {
        PartKind::One
    }
}

/// Whether the case `id` has a maximum and a minimum (a spectrum case, a history case, a load case with steps).
/// A combination has them when it is not one-valued (not [`is_single`] nor [`adds_results`]).
pub fn has_bounds(model: &Model, id: &Id) -> bool {
    part_kind(model, id) != PartKind::One
}

/// Whether a case is not solved by the plan of the load cases (a spectrum or a history case: handed on before
/// them).
fn solved_apart(model: &Model, id: &Id) -> bool {
    model.is_spectrum(id) || model.is_history(id)
}

/// Whether a combination takes a load case with steps (directly or through others): its results are made by
/// the run and kept, as the case's are (they cannot be made again from displacements).
pub fn takes_steps(model: &Model, id: &Id) -> bool {
    model.takes_steps(id)
}

/// True when a combination is solved as one linear case: a Linear Add of one-valued parts, none of them a
/// nonlinear static case (directly or through another combination).
pub fn is_single(model: &Model, c: &LoadCombination) -> bool {
    c.kind == ComboType::LinearAdd
        && c.items.iter().all(|it| match (&it.combo, &it.case) {
            (Some(id), _) => is_single(model, combo(model, id)),
            (None, Some(id)) => !has_bounds(model, id) && !is_nonlinear(model, id),
            (None, None) => true,
        })
}

/// Whether `id` names a nonlinear static case (or a case on one's stiffness).
fn is_nonlinear(model: &Model, id: &Id) -> bool {
    model
        .load_cases
        .iter()
        .any(|c| &c.id == id && (c.nonlinear.is_some() || c.stiffness_from.is_some()))
}

/// True when a combination has one value per result but is added from its parts' results (not solved as
/// one case): a Linear Add of one-valued parts that names a nonlinear static case.
pub fn adds_results(model: &Model, c: &LoadCombination) -> bool {
    !is_single(model, c)
        && c.kind == ComboType::LinearAdd
        && c.items.iter().all(|it| match (&it.combo, &it.case) {
            (Some(id), _) => {
                let sub = combo(model, id);
                is_single(model, sub) || adds_results(model, sub)
            }
            (None, Some(id)) => !has_bounds(model, id),
            (None, None) => true,
        })
}

/// The load case a one-valued combination equals: every part's loads, scaled (nested scale factors
/// multiply). None for combinations with a maximum and a minimum.
pub fn as_linear_case(model: &Model, c: &LoadCombination) -> Option<LoadCase> {
    if !is_single(model, c) {
        return None;
    }
    fn add(model: &Model, c: &LoadCombination, s: f64, out: &mut LoadCase) {
        for it in &c.items {
            match (&it.case, &it.combo) {
                (Some(id), _) => out.add(case(model, id), s * it.scale),
                (None, Some(id)) => add(model, combo(model, id), s * it.scale, out),
                (None, None) => {}
            }
        }
    }
    let mut out = LoadCase {
        id: c.id.clone(),
        ..Default::default()
    };
    add(model, c, 1.0, &mut out);
    Some(out)
}

/// Load cases and one-valued combinations a combination is made of (directly or through others).
fn leaves<'a>(model: &'a Model, c: &'a LoadCombination, out: &mut Vec<&'a Id>) {
    for it in &c.items {
        let (id, nested) = match (&it.case, &it.combo) {
            (Some(id), _) => (id, None),
            (None, Some(id)) => {
                let sub = combo(model, id);
                (id, (!is_single(model, sub)).then_some(sub))
            }
            (None, None) => continue,
        };
        match nested {
            Some(sub) => leaves(model, sub, out),
            None if !out.contains(&id) => out.push(id),
            None => {}
        }
    }
}

/// Every value of a result in a fixed order: joint displacements, reactions, frame and link stations
/// (P V2 V3 T M2 M3 ux uy uz), shell corners (F11 … V23), pier and spandrel forces, the base reaction,
/// joint drifts, the diaphragms' motion at their centres of mass, the deformations of the links with a law,
/// the soil pressures, story forces (last: the spectrum's eccentricity finds them there).
pub fn values(r: &CaseResults) -> Vec<f64> {
    values_with(r, &r.frames)
}

/// [`values`] with `frames` in place of the result's own frames (the same frames at other stations).
fn values_with(r: &CaseResults, frames: &[ElementResults]) -> Vec<f64> {
    let mut v = Vec::new();
    for d in &r.displacements {
        v.extend(d.values.as_array());
    }
    for f in &r.reactions {
        v.extend(f.values.as_array());
    }
    for e in frames.iter().chain(&r.links) {
        for s in &e.stations {
            v.extend([s.P, s.V2, s.V3, s.T, s.M2, s.M3, s.ux, s.uy, s.uz]);
        }
    }
    for sh in &r.shells {
        for c in &sh.corners {
            v.extend(c.as_array());
        }
    }
    for p in &r.pier_forces {
        v.extend(p.top);
        v.extend(p.bottom);
    }
    for s in &r.spandrel_forces {
        v.extend(s.left);
        v.extend(s.right);
    }
    if let Some(b) = r.base_reaction {
        v.extend(b);
    }
    for j in &r.joint_drifts {
        v.extend(j.drift);
    }
    for d in &r.diaphragm_cm {
        v.extend(d.u);
    }
    for l in &r.link_deformations {
        v.extend(l.u);
    }
    for p in &r.soil_pressures {
        v.push(p.pressure);
    }
    for f in &r.story_forces {
        v.extend(f.top);
        v.extend(f.bottom);
    }
    v
}

/// `template` with its values replaced by `v` (same order as [`values`]).
pub fn with_values(template: &CaseResults, v: &[f64]) -> CaseResults {
    let mut r = template.clone();
    // A combination applies no loads of its own, nor has a spectrum part's accelerations, nor a law's memory.
    r.lateral_loads.clear();
    r.components.clear();
    r.fiber_walls.clear();
    r.wind_response.clear();
    r.diaphragm_accelerations.clear();
    let mut it = v.iter().copied();
    let mut next = || it.next().expect("as many values as the template");
    for d in &mut r.displacements {
        d.values = std::array::from_fn::<f64, 6, _>(|_| next()).into();
    }
    for f in &mut r.reactions {
        f.values = std::array::from_fn::<f64, 6, _>(|_| next()).into();
    }
    for e in r.frames.iter_mut().chain(r.links.iter_mut()) {
        fill_element(e, &mut next);
    }
    for sh in &mut r.shells {
        fill_shell(sh, &mut next);
    }
    for p in &mut r.pier_forces {
        p.top = std::array::from_fn(|_| next());
        p.bottom = std::array::from_fn(|_| next());
    }
    for s in &mut r.spandrel_forces {
        s.left = std::array::from_fn(|_| next());
        s.right = std::array::from_fn(|_| next());
    }
    if let Some(b) = &mut r.base_reaction {
        *b = std::array::from_fn(|_| next());
    }
    for j in &mut r.joint_drifts {
        j.drift = std::array::from_fn(|_| next());
    }
    for d in &mut r.diaphragm_cm {
        d.u = std::array::from_fn(|_| next());
    }
    for l in &mut r.link_deformations {
        l.u = std::array::from_fn(|_| next());
    }
    for p in &mut r.soil_pressures {
        p.pressure = next();
    }
    for f in &mut r.story_forces {
        f.top = std::array::from_fn(|_| next());
        f.bottom = std::array::from_fn(|_| next());
    }
    r.story_drifts = crate::story::story_drifts(&r.joint_drifts);
    r
}

/// A frame's or a link's values at its stations, in the order of [`values`].
fn fill_element(e: &mut ElementResults, next: &mut impl FnMut() -> f64) {
    for s in &mut e.stations {
        for x in [
            &mut s.P, &mut s.V2, &mut s.V3, &mut s.T, &mut s.M2, &mut s.M3, &mut s.ux, &mut s.uy,
            &mut s.uz,
        ] {
            *x = next();
        }
    }
}

/// A shell's values at its corners, in the order of [`values`].
fn fill_shell(sh: &mut crate::results::ShellResults, next: &mut impl FnMut() -> f64) {
    for c in &mut sh.corners {
        let a: [f64; 8] = std::array::from_fn(|_| next());
        *c = crate::results::ShellCorner::new(c.node.clone(), a);
    }
}

/// [`with_values`] of a template whose frames and shells are kept apart (`rest` holds none): each frame and
/// each shell made alone on the run's threads, the rest as [`with_values`] makes it. The same result.
fn with_values_on(
    resources: &Resources,
    rest: &CaseResults,
    frames: &[ElementResults],
    shells: &[crate::results::ShellResults],
    v: &[f64],
) -> CaseResults {
    // Where each frame's and each shell's values start among `v` (see [`values`]).
    let mut at = 6 * (rest.displacements.len() + rest.reactions.len());
    let frames_start = at;
    let frame_at: Vec<usize> = frames
        .iter()
        .map(|e| {
            let a = at;
            at += 9 * e.stations.len();
            a
        })
        .collect();
    let frames_end = at;
    at += 9 * rest.links.iter().map(|e| e.stations.len()).sum::<usize>();
    let links_end = at;
    let shell_at: Vec<usize> = shells
        .iter()
        .map(|sh| {
            let a = at;
            at += 8 * sh.corners.len();
            a
        })
        .collect();
    let shells_end = at;
    let one = |a: usize| {
        let mut it = v[a..].iter().copied();
        move || it.next().expect("as many values as the template")
    };
    let index: Vec<usize> = (0..frames.len()).collect();
    let made_frames = resources.map_in_blocks(&index, crate::parallel::BLOCK, |&i| {
        let mut e = frames[i].clone();
        fill_element(&mut e, &mut one(frame_at[i]));
        e
    });
    let index: Vec<usize> = (0..shells.len()).collect();
    let made_shells = resources.map_in_blocks(&index, crate::parallel::BLOCK, |&i| {
        let mut sh = shells[i].clone();
        fill_shell(&mut sh, &mut one(shell_at[i]));
        sh
    });
    let mut w =
        Vec::with_capacity(v.len() - (shells_end - links_end) - (frames_end - frames_start));
    w.extend_from_slice(&v[..frames_start]);
    w.extend_from_slice(&v[frames_end..links_end]);
    w.extend_from_slice(&v[shells_end..]);
    let mut r = with_values(rest, &w);
    r.frames = made_frames;
    r.shells = made_shells;
    r
}

/// The maximum and the minimum, value by value, over `results` (a case's saved steps, one station layout).
pub(crate) fn bounds_of(results: &[CaseResults]) -> Result<(CaseResults, CaseResults), Error> {
    let first = results.first().expect("a saved step");
    let mut hi = values(first);
    let mut lo = hi.clone();
    for r in &results[1..] {
        let v = values(r);
        if v.len() != hi.len() {
            return Err(Error::Invalid(format!(
                "case {}: its saved steps have different result layouts",
                r.id
            )));
        }
        for ((h, l), x) in hi.iter_mut().zip(lo.iter_mut()).zip(v) {
            *h = h.max(x);
            *l = l.min(x);
        }
    }
    let template = envelope_template(results.last().expect("a saved step"));
    let (mut max, mut min) = (with_values(&template, &hi), with_values(&template, &lo));
    // Laws with memory: each value's largest and smallest over the saved steps, with the step it comes from (the
    // first that reaches it).
    let last = results.last().expect("a saved step");
    for (bound, larger) in [(&mut max, true), (&mut min, false)] {
        bound.components = last.components.clone();
        for (k, r) in results.iter().enumerate() {
            super::FiberWallValues::bound(&mut bound.fiber_walls, &r.fiber_walls, k, larger);
        }
        for (i, c) in bound.components.iter_mut().enumerate() {
            let mut best = [f64::NAN; 4];
            let mut at = [0usize; 4];
            for (k, r) in results.iter().enumerate() {
                let x = &r.components[i];
                for (v, value) in [x.deformation, x.force, x.plastic, x.tangent]
                    .into_iter()
                    .enumerate()
                {
                    let better = if larger {
                        value > best[v]
                    } else {
                        value < best[v]
                    };
                    if best[v].is_nan() || better {
                        best[v] = value;
                        at[v] = k;
                    }
                }
            }
            [c.deformation, c.force, c.plastic, c.tangent] = best;
            c.steps = Some(at);
        }
    }
    Ok((max, min))
}

/// A result made into the frame of an envelope: values only at the stations (no end forces, loads or
/// displacements at hinges to evaluate elsewhere), no equilibrium check.
pub fn envelope_template(r: &CaseResults) -> CaseResults {
    let mut t = r.clone();
    for er in t.frames.iter_mut().chain(t.links.iter_mut()) {
        er.enveloped = true;
        er.loads.clear();
        er.end_forces = [0.0; 12];
        er.end_displacements = [0.0; 12];
        // Where the member has hinges and how long its pieces are stays; what they moved by in this case
        // goes with the other values.
        er.hinges = elements::frame::Hinges {
            inside: er.hinges.inside,
            pieces: er.hinges.pieces,
            ..Default::default()
        };
        er.pdelta = None;
    }
    t.equilibrium = None;
    t.lateral_loads.clear();
    t.wind_response.clear();
    t.stage = None;
    t.stopped = None;
    t.level = None;
    t
}

/// The frame of a result made into an envelope (ids, station positions, axes: everything but the
/// values), as text. Every case of a station layout has the same frame, so one result's frame serves
/// all the combinations of that layout.
#[cfg(debug_assertions)]
fn frame_text(template: &CaseResults) -> String {
    let mut f = with_values(template, &vec![0.0; values(template).len()]);
    f.id = Id(String::new());
    f.spectrum = false;
    f.combination = None;
    format!("{f:?}")
}

#[cfg(debug_assertions)]
thread_local! {
    /// How many results were found to have the frame of their layout's first result (for tests).
    pub(crate) static FRAMES_COMPARED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// A frame's results evaluated at other stations (forces exactly, deflections from the member's own
/// end displacements and loads); an envelope's values are taken from its own stations (it has one at
/// every position asked for).
fn restation(er: &ElementResults, props: &Props, at: &[(f64, Side)]) -> ElementResults {
    let mut out = er.clone();
    if er.enveloped {
        let tol = 1e-9 * er.length.max(1.0);
        out.stations = at
            .iter()
            .map(|&(x, side)| {
                let mut near = er.stations.iter().filter(|s| (s.x - x).abs() <= tol);
                let s = match side {
                    Side::Left => near.next(),
                    Side::Right => near.next_back(),
                };
                let mut s = *s.expect("an envelope has a station at every combination station");
                s.x = x;
                s
            })
            .collect();
        return out;
    }
    out.set_stations(at);
    let xs: Vec<f64> = at.iter().map(|a| a.0).collect();
    let disp = elements::local_displacements(
        props,
        &er.end_displacements,
        &er.end_forces,
        &er.loads,
        &er.hinges,
        &xs,
    );
    for (s, d) in out.stations.iter_mut().zip(disp) {
        [s.ux, s.uy, s.uz] = axes::to_global(&er.axes, d);
    }
    out
}

/// The parts of a combination in the order they are worked through, a part used twice named twice:
/// load cases and one-valued combinations, those of its combinations with a maximum and a minimum
/// in their place.
fn parts_in_turn<'a>(model: &'a Model, c: &'a LoadCombination, out: &mut Vec<&'a Id>) {
    for it in &c.items {
        match (&it.case, &it.combo) {
            (Some(id), _) => out.push(id),
            (None, Some(id)) => {
                let sub = combo(model, id);
                if is_single(model, sub) {
                    out.push(id);
                } else {
                    parts_in_turn(model, sub, out);
                }
            }
            (None, None) => {}
        }
    }
}

/// A result's frames at the frames' output stations `stations` (`crate::recovery::stations`): each frame
/// alone, on the run's threads, in the frames' order. Every case's frames are worked out at those stations,
/// so a frame already there is taken as it is.
fn restationed(
    resources: &Resources,
    r: &CaseResults,
    props: &[Props],
    stations: &[Vec<(f64, Side)>],
) -> Vec<ElementResults> {
    let at: Vec<usize> = (0..r.frames.len()).collect();
    resources.map_in_blocks(&at, crate::parallel::BLOCK, |&e| {
        let er = &r.frames[e];
        let want = &stations[e];
        let tol = 1e-9 * er.length.max(1.0);
        let there = er.stations.len() == want.len()
            && er
                .stations
                .iter()
                .zip(want)
                .all(|(s, w)| (s.x - w.0).abs() <= tol);
        if there {
            er.clone()
        } else {
            restation(er, &props[e], want)
        }
    })
}

/// A part's values on a range, read where they are kept: the k-th value's maximum and minimum.
#[derive(Clone, Copy)]
enum View<'a> {
    /// One value each: the maximum and the minimum alike.
    One(&'a [f64]),
    /// A spectrum's sizes: the minimum is the size negated.
    Spectrum(&'a [f64]),
    /// Each value's maximum and minimum one after the other.
    Pair(&'a [f64]),
    /// The maxima and the minima apart (a nested combination worked out).
    Bounds(&'a [f64], &'a [f64]),
}

/// Adds a part's values, times `s`, to a combination's maximum and minimum so far, value by value.
fn fold(kind: ComboType, of: Option<MeanOf>, s: f64, max: &mut [f64], min: &mut [f64], part: View) {
    let n = max.len();
    match part {
        View::One(v) => {
            let v = &v[..n];
            fold_with(kind, of, s, max, min, |k| v[k], |k| v[k])
        }
        View::Spectrum(v) => {
            let v = &v[..n];
            fold_with(kind, of, s, max, min, |k| v[k], |k| -v[k])
        }
        View::Pair(v) => {
            let v = &v[..2 * n];
            fold_with(kind, of, s, max, min, |k| v[2 * k], |k| v[2 * k + 1])
        }
        View::Bounds(hi, lo) => {
            let (hi, lo) = (&hi[..n], &lo[..n]);
            fold_with(kind, of, s, max, min, |k| hi[k], |k| lo[k])
        }
    }
}

/// [`fold`] of a part whose `k`-th maximum is `hi(k)` and minimum `lo(k)`.
#[inline(always)]
fn fold_with(
    kind: ComboType,
    of: Option<MeanOf>,
    s: f64,
    max: &mut [f64],
    min: &mut [f64],
    hi: impl Fn(usize) -> f64,
    lo: impl Fn(usize) -> f64,
) {
    let min = &mut min[..max.len()];
    // A negative factor turns the part's minimum into the larger value.
    let pair = |k: usize| {
        if s >= 0.0 {
            (s * hi(k), s * lo(k))
        } else {
            (s * lo(k), s * hi(k))
        }
    };
    match (kind, of) {
        (ComboType::LinearAdd, _) | (ComboType::Mean, Some(MeanOf::Extremes)) => {
            for k in 0..max.len() {
                let (a, b) = pair(k);
                max[k] += a;
                min[k] += b;
            }
        }
        (ComboType::Envelope, _) => {
            for k in 0..max.len() {
                let (a, b) = pair(k);
                max[k] = max[k].max(a);
                min[k] = min[k].min(b);
            }
        }
        (ComboType::Srss, _) => {
            for k in 0..max.len() {
                let (a, b) = pair(k);
                let r = a.abs().max(b.abs());
                max[k] += r * r;
            }
        }
        (ComboType::Mean, _) => {
            // The peaks: each part's larger size.
            for k in 0..max.len() {
                let (a, b) = pair(k);
                max[k] += a.abs().max(b.abs());
            }
        }
    }
}

/// A maximum and a minimum, value by value.
type Bounds = (Vec<f64>, Vec<f64>);

/// Values of a combination a thread works out at least: below that, starting it costs more than it saves.
const FOLD_MIN: usize = 16_384;

/// The values `range` of a stored part as its maximum and its minimum.
fn stored_piece(
    store: &mut impl Pieces,
    key: &Key,
    kind: PartKind,
    range: Range<usize>,
) -> Result<(Vec<f64>, Vec<f64>), Error> {
    match kind {
        PartKind::One => store.with_piece(key, range, |v| (v.to_vec(), v.to_vec())),
        PartKind::Spectrum => {
            store.with_piece(key, range, |v| (v.to_vec(), v.iter().map(|x| -x).collect()))
        }
        PartKind::Pair => store.with_piece(key, 2 * range.start..2 * range.end, |v| {
            (
                v.iter().step_by(2).copied().collect(),
                v.iter().skip(1).step_by(2).copied().collect(),
            )
        }),
    }
}

/// An item of a combination on the values `range` at layout `si`, as a maximum and a minimum: a stored part's,
/// or a nested combination with a maximum and a minimum worked out in its place. None for an empty item.
fn item_piece(
    model: &Model,
    store: &mut impl Pieces,
    si: usize,
    it: &ComboItem,
    range: Range<usize>,
) -> Result<Option<Bounds>, Error> {
    let (id, kind) = match (&it.case, &it.combo) {
        (Some(id), _) => (id, part_kind(model, id)),
        (None, Some(id)) => {
            let sub = combo(model, id);
            if !is_single(model, sub) {
                return work_out(model, store, si, sub, range).map(Some);
            }
            (id, PartKind::One)
        }
        (None, None) => return Ok(None),
    };
    stored_piece(store, &(si, id.clone()), kind, range).map(Some)
}

/// A combination with a maximum and a minimum worked out on the values `range` of its parts at layout
/// `si`: its items in order, each nested combination with a maximum and a minimum worked out in its
/// place and then taken like a part. The same operations on each value, in the same order, whatever the
/// range.
fn work_out(
    model: &Model,
    store: &mut impl Pieces,
    si: usize,
    c: &LoadCombination,
    range: Range<usize>,
) -> Result<(Vec<f64>, Vec<f64>), Error> {
    let (mut max, mut min) = (vec![0.0; range.len()], vec![0.0; range.len()]);
    work_out_into(model, store, si, c, range, &mut max, &mut min)?;
    Ok((max, min))
}

/// [`work_out`] into `max` and `min` (as long as `range`): each stored part folded where it is kept, with no
/// copy of its values.
fn work_out_into(
    model: &Model,
    store: &mut impl Pieces,
    si: usize,
    c: &LoadCombination,
    range: Range<usize>,
    max: &mut [f64],
    min: &mut [f64],
) -> Result<(), Error> {
    // For SRSS, `max` collects the sum of squares until the end; for a mean of peaks, the sum of the peaks.
    match c.kind {
        ComboType::Envelope => {
            max.fill(f64::NEG_INFINITY);
            min.fill(f64::INFINITY);
        }
        _ => {
            max.fill(0.0);
            min.fill(0.0);
        }
    }
    let mut parts = 0usize;
    for it in &c.items {
        let (id, kind) = match (&it.case, &it.combo) {
            (Some(id), _) => (id, part_kind(model, id)),
            (None, Some(id)) => {
                let sub = combo(model, id);
                if !is_single(model, sub) {
                    let (hi, lo) = work_out(model, store, si, sub, range.clone())?;
                    fold(c.kind, c.of, it.scale, max, min, View::Bounds(&hi, &lo));
                    parts += 1;
                    continue;
                }
                (id, PartKind::One)
            }
            (None, None) => continue,
        };
        let values = match kind {
            PartKind::Pair => 2 * range.start..2 * range.end,
            _ => range.clone(),
        };
        store.with_piece(&(si, id.clone()), values, |v| {
            let part = match kind {
                PartKind::One => View::One(v),
                PartKind::Spectrum => View::Spectrum(v),
                PartKind::Pair => View::Pair(v),
            };
            fold(c.kind, c.of, it.scale, max, min, part)
        })?;
        parts += 1;
    }
    match (c.kind, c.of) {
        (ComboType::Srss, _) => {
            for (hi, lo) in max.iter_mut().zip(min.iter_mut()) {
                *hi = hi.sqrt();
                *lo = -*hi;
            }
        }
        (ComboType::Mean, of) => {
            let n = parts.max(1) as f64;
            for (hi, lo) in max.iter_mut().zip(min.iter_mut()) {
                *hi /= n;
                *lo = match of {
                    Some(MeanOf::Extremes) => *lo / n,
                    _ => -*hi,
                };
            }
        }
        _ => {}
    }
    Ok(())
}

/// Where the joint drifts are among a result's values (see [`values`]).
fn joint_drift_range(r: &CaseResults) -> Range<usize> {
    let stations: usize = r
        .frames
        .iter()
        .chain(&r.links)
        .map(|e| e.stations.len())
        .sum();
    let corners: usize = r.shells.iter().map(|sh| sh.corners.len()).sum();
    let start = 6 * (r.displacements.len() + r.reactions.len())
        + 9 * stations
        + 8 * corners
        + 12 * (r.pier_forces.len() + r.spandrel_forces.len())
        + if r.base_reaction.is_some() { 6 } else { 0 };
    let per = r.joint_drifts.first().map_or(0, |j| j.drift.len());
    start..start + per * r.joint_drifts.len()
}

/// A mean's story drifts at layout `si` (`template` the layout's result frame): per story and direction, the
/// mean over its items of the item's story drift (the larger of its maximum's and its minimum's), times the
/// size of its factor; the joint named is the one of the largest item's.
fn mean_story_drifts(
    model: &Model,
    store: &mut impl Pieces,
    si: usize,
    c: &LoadCombination,
    template: &CaseResults,
) -> Result<Vec<crate::results::StoryDrift>, Error> {
    let range = joint_drift_range(template);
    let per = template.joint_drifts.first().map_or(0, |j| j.drift.len());
    let drifts_of = |v: &[f64]| {
        let mut joints = template.joint_drifts.clone();
        for (j, d) in joints.iter_mut().zip(v.chunks(per.max(1))) {
            j.drift.copy_from_slice(d);
        }
        crate::story::story_drifts(&joints)
    };
    let mut out: Vec<crate::results::StoryDrift> = Vec::new();
    let mut largest: Vec<f64> = Vec::new();
    let mut parts = 0usize;
    for it in &c.items {
        let Some((hi, lo)) = item_piece(model, store, si, it, range.clone())? else {
            continue;
        };
        parts += 1;
        let (a, b) = (drifts_of(&hi), drifts_of(&lo));
        if out.is_empty() {
            out = a.clone();
            for s in &mut out {
                s.drift = 0.0;
            }
            largest = vec![f64::NEG_INFINITY; out.len()];
        }
        for (k, (x, y)) in a.into_iter().zip(b).enumerate() {
            let one = if y.drift > x.drift { y } else { x };
            let d = it.scale.abs() * one.drift;
            out[k].drift += d;
            if d > largest[k] {
                largest[k] = d;
                out[k].node = one.node;
            }
        }
    }
    let n = parts.max(1) as f64;
    for s in &mut out {
        s.drift /= n;
    }
    Ok(out)
}

/// One entry of the results' order: a load case or one-valued combination (solved as a case), a
/// combination with a maximum and a minimum (`model.load_combinations[k]`), or a one-valued combination added
/// from its parts' results (see [`adds_results`]).
enum Next {
    Solved(Id),
    Bounds(usize),
    Added(usize),
}

/// The layouts of the combinations with a maximum and a minimum (all at the frames' output stations; two
/// layouts at most: with and without every kind of result), the layout of each such combination (by its
/// place in the model), how many combinations each layout has, for each part the layouts it is wanted at,
/// and how many times each layout's combinations take each part.
struct Layouts {
    /// Per layout: its combinations take a case with steps or a direct history, so every part is taken
    /// with every kind of result (those bounds are made over every kind by the run and kept; see
    /// [`takes_steps`] and [`Model::takes_direct_history`]).
    every: Vec<bool>,
    layout_of: Vec<Option<usize>>,
    left: Vec<usize>,
    wanted: HashMap<Id, Vec<usize>>,
    uses: HashMap<Key, usize>,
}

fn layouts(model: &Model, replay: bool) -> Layouts {
    let mut every: Vec<bool> = Vec::new();
    let mut layout_of = Vec::with_capacity(model.load_combinations.len());
    let mut left: Vec<usize> = Vec::new();
    let mut wanted: HashMap<Id, Vec<usize>> = HashMap::new();
    let mut uses: HashMap<Key, usize> = HashMap::new();
    for c in &model.load_combinations {
        if is_single(model, c) {
            layout_of.push(None);
            continue;
        }
        let mut ids = Vec::new();
        leaves(model, c, &mut ids);
        // During a folder replay only one derived kind is requested; combinations that take a case with
        // steps, a direct history or a memory case were already stored by the run, so every part stays on
        // the replay's kinds and shares one layout.
        let all = !replay
            && (takes_steps(model, &c.id)
                || model.takes_direct_history(&c.id)
                || model.takes_memory_case(&c.id));
        let si = (0..every.len())
            .find(|&k| every[k] == all)
            .unwrap_or_else(|| {
                every.push(all);
                left.push(0);
                every.len() - 1
            });
        left[si] += 1;
        for id in &ids {
            let at = wanted.entry((*id).clone()).or_default();
            if !at.contains(&si) {
                at.push(si);
            }
        }
        let mut turns = Vec::new();
        parts_in_turn(model, c, &mut turns);
        for id in turns {
            *uses.entry((si, id.clone())).or_default() += 1;
        }
        layout_of.push(Some(si));
    }
    Layouts {
        every,
        layout_of,
        left,
        wanted,
        uses,
    }
}

/// The station layouts of the combinations with a maximum and a minimum, and the part vectors their
/// store can hold (each part once per layout it is wanted at).
pub(crate) fn stored_parts(model: &Model) -> (usize, usize) {
    let l = layouts(model, false);
    // A part with a maximum and a minimum of its own keeps two vectors.
    let vectors = l
        .uses
        .keys()
        .map(|(_, id)| match part_kind(model, id) {
            PartKind::Pair => 2,
            _ => 1,
        })
        .sum();
    (l.every.len(), vectors)
}

/// Hands the results on in their order (load cases, spectrum cases, then combinations in model order, those with a
/// maximum and a minimum as max then min) while the cases come from the solver one by one.
///
/// A combination with a maximum and a minimum is worked out at its turn from a part store
/// (`crate::parts`): each part's values go into the store when the part is solved and stay until the
/// last combination that takes them has been worked out, in memory up to an allowance and beyond it in a
/// temporary file. A combination is worked out a piece of the values at a time ([`work_out`]), so it
/// needs little memory whatever its number of parts. A part listed after such a combination is solved
/// ahead for it ([`Order::plan`], [`Order::ahead`]) and again at its own turn, so its results do not wait.
/// Only response spectrum cases, which come before the load cases are solved, wait for their turn.
pub struct Order<'a> {
    model: &'a Model,
    props: &'a [Props],
    order: Vec<Next>,
    at: usize,
    waiting: HashMap<Id, CaseResults>,
    /// The results handed on before and after a case with steps' result (its saved steps; its minimum).
    with: HashMap<Id, (Vec<CaseResults>, Vec<CaseResults>)>,
    /// Each frame's output stations: every combination's frames are worked out there.
    stations: &'a [Vec<(f64, Side)>],
    /// Per layout: its parts are taken with every kind of result (see [`Layouts`]).
    every: Vec<bool>,
    /// The layout of each such combination, by its place in the model.
    layout_of: Vec<Option<usize>>,
    /// Per layout: the frame of its combinations' results (made from the first part solved, the same
    /// for every part), the number of values of a result, and the combinations still to hand on.
    templates: Vec<Option<CaseResults>>,
    values: Vec<usize>,
    left: Vec<usize>,
    /// For each part not solved yet, the layouts its values are wanted at.
    wanted: HashMap<Id, Vec<usize>>,
    /// Parts that were not run (their `stopped` begins with [`NOT_RUN_PREFIX`]): id -> why.
    not_run: HashMap<Id, String>,
    /// How many times the combinations of a layout take each part.
    uses: HashMap<Key, usize>,
    store: Store,
    /// The run's threads, for the work on each frame alone.
    resources: Resources,
    /// The first result frame of each layout, as text (checked against every later one).
    #[cfg(debug_assertions)]
    frames: HashMap<usize, String>,
}

impl<'a> Order<'a> {
    /// `stations`: each frame's output stations (`crate::recovery::stations`). `allowance`: bytes of parts'
    /// values kept in memory; the rest goes to a temporary file.
    pub fn new(
        model: &'a Model,
        props: &'a [Props],
        stations: &'a [Vec<(f64, Side)>],
        allowance: u64,
    ) -> Self {
        Self::with_memory(
            model,
            props,
            stations,
            allowance,
            &Default::default(),
            Resources::default(),
            false,
        )
    }

    pub(crate) fn with_memory(
        model: &'a Model,
        props: &'a [Props],
        stations: &'a [Vec<(f64, Side)>],
        allowance: u64,
        memory: &crate::memory::MemoryOptions,
        resources: Resources,
        replay: bool,
    ) -> Self {
        let mut order: Vec<Next> = model
            .load_cases
            .iter()
            .map(|c| &c.id)
            .chain(model.spectrum_cases.iter().map(|c| &c.id))
            .map(|id| Next::Solved(id.clone()))
            .collect();
        for (k, c) in model.load_combinations.iter().enumerate() {
            order.push(if is_single(model, c) {
                Next::Solved(c.id.clone())
            } else if adds_results(model, c) {
                Next::Added(k)
            } else {
                Next::Bounds(k)
            });
        }
        let Layouts {
            every,
            layout_of,
            left,
            wanted,
            uses,
        } = layouts(model, replay);
        Order {
            props,
            order,
            templates: vec![None; every.len()],
            values: vec![0; every.len()],
            stations,
            every,
            layout_of,
            left,
            wanted,
            uses,
            store: Store::new(allowance, memory.clone()),
            resources,
            ..Self::empty(model)
        }
    }

    /// A buffered case leaves its bounds for the run's order to take at release.
    pub(crate) fn empty(model: &'a Model) -> Self {
        Self {
            model,
            props: &[],
            order: Vec::new(),
            at: 0,
            waiting: HashMap::new(),
            with: HashMap::new(),
            templates: Vec::new(),
            values: Vec::new(),
            stations: &[],
            every: Vec::new(),
            layout_of: Vec::new(),
            left: Vec::new(),
            wanted: HashMap::new(),
            not_run: HashMap::new(),
            uses: HashMap::new(),
            store: Store::new(0, Default::default()),
            resources: Resources::default(),
            #[cfg(debug_assertions)]
            frames: HashMap::new(),
        }
    }

    /// The load cases and one-valued combinations in the order to solve them, for the results to be
    /// handed on in their order without waiting: each at its turn (`false`: for [`Order::push`]); one
    /// that is part of a combination worked out from its parts listed before it also ahead of that
    /// combination (`true`: for [`Order::ahead`]). A nonlinear static case is solved once: when a
    /// combination listed before it needs it, there (`false`: its results wait for their turn).
    pub fn plan(&self) -> Vec<(Id, bool)> {
        let mut seen: HashSet<&Id> = HashSet::new();
        let mut plan = Vec::new();
        for next in &self.order {
            match next {
                Next::Solved(id) => {
                    if solved_apart(self.model, id) {
                        continue;
                    }
                    let again = !seen.insert(id);
                    if !(again && is_nonlinear(self.model, id)) {
                        plan.push((id.clone(), false));
                    }
                }
                Next::Bounds(k) | Next::Added(k) => {
                    let mut ids = Vec::new();
                    leaves(self.model, &self.model.load_combinations[*k], &mut ids);
                    for id in ids {
                        if !solved_apart(self.model, id) && seen.insert(id) {
                            plan.push((id.clone(), !is_nonlinear(self.model, id)));
                        }
                    }
                }
            }
        }
        plan
    }

    /// Records `id -> why` when a part's `stopped` marks it as not run (before `wanted.remove`).
    fn note_not_run(&mut self, id: &Id, stopped: Option<&str>) {
        if let Some(why) = not_run_why(stopped) {
            self.not_run
                .entry(id.clone())
                .or_insert_with(|| why.to_owned());
        }
    }

    /// Puts a solved case's values into the store for the combinations with a maximum and a minimum
    /// it is part of (once: a case solved ahead and again at its turn counts the first time); `full`: the case
    /// with every kind of result, for the layouts that take every kind ([`Order::every_kind`]). A case with
    /// steps comes here only in a replay, as one result (its parts are then made again but not kept: such
    /// combinations are made by the run, see [`takes_steps`]).
    fn take_part(&mut self, case: &CaseResults, full: Option<&CaseResults>) -> Result<(), Error> {
        self.note_not_run(&case.id, case.stopped.as_deref());
        let Some(layouts) = self.wanted.remove(&case.id) else {
            return Ok(());
        };
        let pair = part_kind(self.model, &case.id) == PartKind::Pair;
        for si in layouts {
            let case = match full {
                Some(full) if self.every[si] => full,
                _ => case,
            };
            let restation = crate::timing::Span::new("combinations: parts restationed");
            let frames = restationed(&self.resources, case, self.props, self.stations);
            let v = values_with(case, &frames);
            // The part as a result: only made when the layout's frame needs it.
            let r = || CaseResults {
                frames,
                ..case.clone()
            };
            drop(restation);
            let _store = crate::timing::Span::new("combinations: parts stored");
            if pair {
                self.put_pair(si, &case.id, r, v.clone(), v)?;
            } else {
                self.put(si, &case.id, r, v)?;
            }
        }
        Ok(())
    }

    /// Whether case `id` is taken by a combination that takes a case with steps or a direct history: it is
    /// then made with every kind of result for it ([`Order::push_full`], [`Order::take_bounds_full`]).
    pub(crate) fn every_kind(&self, id: &Id) -> bool {
        self.wanted
            .get(id)
            .is_some_and(|at| at.iter().any(|&si| self.every[si]))
    }

    /// Checks a part's result frame against its layout's (the first part's makes it) and keeps the part
    /// `id`; `r`: the part as a result at the layout's stations, made only when its frame is needed.
    fn put(
        &mut self,
        si: usize,
        id: &Id,
        r: impl FnOnce() -> CaseResults,
        v: Vec<f64>,
    ) -> Result<(), Error> {
        self.values[si] = v.len();
        self.frame_of(si, r);
        let key = (si, id.clone());
        let uses = self.uses[&key];
        self.store.put(key, v, uses)
    }

    /// [`Order::put`] of a part with a maximum and a minimum: the two kept side by side, value by value.
    fn put_pair(
        &mut self,
        si: usize,
        id: &Id,
        r: impl FnOnce() -> CaseResults,
        hi: Vec<f64>,
        lo: Vec<f64>,
    ) -> Result<(), Error> {
        if hi.len() != lo.len() {
            return Err(Error::Invalid(format!(
                "case {id}: its maximum and minimum have different result layouts"
            )));
        }
        // Its frame as a one-valued result's.
        let one = || CaseResults {
            step: None,
            stage: None,
            saved: None,
            stopped: None,
            history: None,
            spectrum: false,
            combination: None,
            from_parts: false,
            ..r()
        };
        self.values[si] = hi.len();
        self.frame_of(si, one);
        let v: Vec<f64> = hi.iter().zip(&lo).flat_map(|(a, b)| [*a, *b]).collect();
        let key = (si, id.clone());
        let uses = self.uses[&key];
        self.store.put(key, v, uses)
    }

    /// The layout's result frame: made from its first part (`r`: the part at the layout's stations, made only
    /// here); in a debug build every later part's frame is checked against it.
    fn frame_of(&mut self, si: usize, r: impl FnOnce() -> CaseResults) {
        if self.templates[si].is_none() {
            self.templates[si] = Some(envelope_template(&r()));
        } else {
            #[cfg(not(debug_assertions))]
            drop(r);
            #[cfg(debug_assertions)]
            {
                let r = r();
                let text = frame_text(&envelope_template(&r));
                let first = self.frames.entry(si).or_insert_with(|| {
                    frame_text(self.templates[si].as_ref().expect("a template"))
                });
                assert!(
                    *first == text,
                    "case {} has another result frame than its layout's first",
                    r.id
                );
                FRAMES_COMPARED.with(|n| n.set(n.get() + 1));
            }
        }
    }

    /// Takes a part with a maximum and a minimum of its own made apart from the cases (a history case's): only
    /// its values are used; its results are handed on by the caller.
    pub(crate) fn take_bounds(
        &mut self,
        max: &CaseResults,
        min: &CaseResults,
    ) -> Result<(), Error> {
        self.take_bounds_full(max, min, None)
    }

    /// [`Order::take_bounds`] of a part made with every kind (`full`) too, for the layouts that take every
    /// kind ([`Order::every_kind`]).
    pub(crate) fn take_bounds_full(
        &mut self,
        max: &CaseResults,
        min: &CaseResults,
        full: Option<(&CaseResults, &CaseResults)>,
    ) -> Result<(), Error> {
        self.note_not_run(&max.id, max.stopped.as_deref());
        let Some(layouts) = self.wanted.remove(&max.id) else {
            return Ok(());
        };
        for si in layouts {
            let (max, min) = match full {
                Some(full) if self.every[si] => full,
                _ => (max, min),
            };
            let hi_frames = restationed(&self.resources, max, self.props, self.stations);
            let lo_frames = restationed(&self.resources, min, self.props, self.stations);
            let hi = values_with(max, &hi_frames);
            let lo = values_with(min, &lo_frames);
            let r = || CaseResults {
                frames: hi_frames,
                ..max.clone()
            };
            self.put_pair(si, &max.id, r, hi, lo)?;
        }
        Ok(())
    }

    /// Takes a case with steps' saved steps (every kind of each): per layout, its maximum and minimum over them
    /// at the layout's stations (each step's frames evaluated there, so a part's point loads elsewhere find
    /// their stations). Its results are handed on with [`Order::push_with`].
    pub(crate) fn take_steps(&mut self, id: &Id, steps: &[CaseResults]) -> Result<(), Error> {
        if let Some(last) = steps.last() {
            self.note_not_run(id, last.stopped.as_deref());
        }
        let Some(layouts) = self.wanted.remove(id) else {
            return Ok(());
        };
        let Some(last) = steps.last() else {
            return Err(Error::Invalid(format!("case {id}: no saved step")));
        };
        for si in layouts {
            let (mut hi, mut lo): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
            let mut frames = Vec::new();
            for (k, st) in steps.iter().enumerate() {
                frames = restationed(&self.resources, st, self.props, self.stations);
                let v = values_with(st, &frames);
                if k == 0 {
                    hi = v.clone();
                    lo = v;
                    continue;
                }
                if v.len() != hi.len() {
                    return Err(Error::Invalid(format!(
                        "case {id}: its saved steps have different result layouts"
                    )));
                }
                for ((h, l), x) in hi.iter_mut().zip(lo.iter_mut()).zip(v) {
                    *h = h.max(x);
                    *l = l.min(x);
                }
            }
            let r = || CaseResults {
                frames,
                ..last.clone()
            };
            self.put_pair(si, id, r, hi, lo)?;
        }
        Ok(())
    }

    /// Takes a case solved ahead of its turn (see [`Order::plan`]): only its values are used.
    pub fn ahead(&mut self, case: &CaseResults) -> Result<(), Error> {
        self.ahead_full(case, None)
    }

    /// [`Order::ahead`] of a case made with every kind (`full`) too.
    pub(crate) fn ahead_full(
        &mut self,
        case: &CaseResults,
        full: Option<&CaseResults>,
    ) -> Result<(), Error> {
        let mut clock = crate::timing::Clock::new();
        self.take_part(case, full)?;
        clock.lap("combinations: ordering and bounds");
        Ok(())
    }

    /// Works out combination `k` (with a maximum and a minimum) if all its parts are in: its maximum
    /// and minimum as results.
    fn bounds(&mut self, k: usize) -> Result<Option<[CaseResults; 2]>, Error> {
        let c = &self.model.load_combinations[k];
        let si = self.layout_of[k].expect("a combination with a maximum and a minimum");
        let mut turns = Vec::new();
        parts_in_turn(self.model, c, &mut turns);
        let keys: Vec<Key> = turns.into_iter().map(|id| (si, id.clone())).collect();
        if !keys.iter().all(|key| self.store.has(key)) {
            return Ok(None);
        }
        let n = self.values[si];
        let mut leaf_ids = Vec::new();
        leaves(self.model, c, &mut leaf_ids);
        let not_run_stopped = leaf_ids.into_iter().find_map(|id| {
            self.not_run
                .get(id)
                .map(|why| format!("{NOT_RUN_PREFIX}it takes {id} ({why})"))
        });
        let (mut max, mut min) = (vec![0.0; n], vec![0.0; n]);
        let drifts = if not_run_stopped.is_some() {
            None
        } else {
            let piece = self.store.options.fold_piece();
            let folds = crate::timing::Span::new("combinations: folds");
            // With every part in memory, a piece's values are cut among the threads: each value is worked out
            // alone, by the same operations in the same order (see `work_out`), into its own place.
            let kept = keys.iter().all(|key| self.store.kept(key).is_some());
            let mut start = 0;
            while start < n {
                let end = (start + piece).min(n);
                let (hi, lo) = (&mut max[start..end], &mut min[start..end]);
                if kept {
                    let (model, store) = (self.model, &self.store);
                    for r in self
                        .resources
                        .map_pieces(hi, lo, FOLD_MIN, |first, hi, lo| {
                            let at = start + first;
                            work_out_into(model, &mut Kept(store), si, c, at..at + hi.len(), hi, lo)
                        })
                    {
                        r?;
                    }
                } else {
                    work_out_into(self.model, &mut self.store, si, c, start..end, hi, lo)?;
                }
                start = end;
            }
            drop(folds);
            let template = self.templates[si]
                .as_ref()
                .expect("the first part's result");
            if c.kind == ComboType::Mean && !template.joint_drifts.is_empty() {
                Some(mean_story_drifts(
                    self.model,
                    &mut self.store,
                    si,
                    c,
                    template,
                )?)
            } else {
                None
            }
        };
        for key in &keys {
            self.store.used(key);
        }
        // The template's frames and shells apart while the results are made (each made alone on the threads).
        let mut template = self.templates[si].take().expect("the first part's result");
        let frames = std::mem::take(&mut template.frames);
        let shells = std::mem::take(&mut template.shells);
        let resources = self.resources;
        let step = |v: Vec<f64>, step: Step| {
            let mut r = with_values_on(&resources, &template, &frames, &shells, &v);
            r.id = c.id.clone();
            r.combination = Some(c.kind);
            r.spectrum = false;
            r.step = Some(step);
            if let Some(d) = &drifts {
                r.story_drifts = d.clone();
            }
            if let Some(s) = &not_run_stopped {
                r.stopped = Some(s.clone());
            }
            r
        };
        let both = {
            let _results = crate::timing::Span::new("combinations: results from values");
            [step(max, Step::Max), step(min, Step::Min)]
        };
        template.frames = frames;
        template.shells = shells;
        self.left[si] -= 1;
        if self.left[si] > 0 {
            self.templates[si] = Some(template);
        }
        Ok(Some(both))
    }

    /// Takes a solved case and hands on every result that is now next in order.
    pub fn push(
        &mut self,
        case: CaseResults,
        out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.push_full(case, None, out)
    }

    /// [`Order::push`] of a case made with every kind (`full`) too, for the combinations that take a case with
    /// steps; `case` (with the run's kinds) is handed on.
    pub(crate) fn push_full(
        &mut self,
        case: CaseResults,
        full: Option<&CaseResults>,
        out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut clock = crate::timing::Clock::new();
        self.take_part(&case, full)?;
        self.waiting.insert(case.id.clone(), case);
        self.hand_on(out, &mut clock)
    }

    /// Hands on every result that is next in order and ready (after the last case, the combinations of parts
    /// handed on apart: history cases).
    pub(crate) fn flush(
        &mut self,
        out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut clock = crate::timing::Clock::new();
        self.hand_on(out, &mut clock)
    }

    fn hand_on(
        &mut self,
        out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
        clock: &mut crate::timing::Clock,
    ) -> Result<(), Error> {
        while let Some(next) = self.order.get(self.at) {
            match next {
                Next::Solved(id) => match self.waiting.remove(id) {
                    Some(c) => {
                        clock.lap("combinations: ordering and bounds");
                        match self.with.remove(id) {
                            Some((before, after)) => {
                                for b in before {
                                    out(b)?;
                                }
                                out(c)?;
                                for a in after {
                                    out(a)?;
                                }
                            }
                            None => out(c)?,
                        }
                        clock.lap("results: output callback");
                    }
                    None => break,
                },
                &Next::Bounds(k) => {
                    let Some([hi, lo]) = self.bounds(k)? else {
                        break;
                    };
                    clock.lap("combinations: ordering and bounds");
                    out(hi)?;
                    out(lo)?;
                    clock.lap("results: output callback");
                }
                &Next::Added(k) => {
                    // One value: the sum (its maximum and minimum are the same).
                    let Some([mut sum, _]) = self.bounds(k)? else {
                        break;
                    };
                    sum.step = None;
                    sum.from_parts = true;
                    out(sum)?;
                }
            }
            self.at += 1;
        }
        clock.lap("combinations: ordering and bounds");
        Ok(())
    }

    /// [`Order::push`] of a case with steps' maximum, its saved steps handed on before it and its minimum
    /// after it.
    pub fn push_with(
        &mut self,
        case: CaseResults,
        before: Vec<CaseResults>,
        after: Vec<CaseResults>,
        out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
    ) -> Result<(), Error> {
        self.with.insert(case.id.clone(), (before, after));
        self.push(case, out)
    }

    /// Whether every result has been handed on.
    pub fn done(&self) -> bool {
        self.at == self.order.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The benchmark models with a combination with a maximum and a minimum.
    #[cfg(debug_assertions)]
    pub(crate) fn models_with_bounds() -> Vec<(String, Model)> {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests/benchmarks");
        let mut out = Vec::new();
        for entry in std::fs::read_dir(&dir).expect("benchmark folder") {
            let path = entry.expect("entry").path().join("model.json");
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            // Models with areas to mesh are left out (the solver alone cannot read them).
            let Ok(model) = Model::from_json(&text) else {
                continue;
            };
            if model
                .load_combinations
                .iter()
                .any(|c| !is_single(&model, c))
            {
                out.push((path.display().to_string(), model));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// Every case of a station layout has the same result frame (ids, positions, axes): the frame of
    /// a combination's results can be made from any of them.
    #[test]
    #[cfg(debug_assertions)]
    fn every_case_of_a_layout_has_the_same_result_frame() {
        let models = models_with_bounds();
        assert!(models.len() >= 5, "benchmark models with combinations");
        for (name, model) in models {
            let before = FRAMES_COMPARED.with(|n| n.get());
            crate::analyze(&model).unwrap_or_else(|e| panic!("{name}: {e}"));
            let compared = FRAMES_COMPARED.with(|n| n.get()) - before;
            assert!(compared > 0, "{name}: no frames compared");
            eprintln!("{name}: {compared} frames compared");
        }
    }

    /// A beam whose releases act at its clear-length ends (end offsets) keeps what its hinges moved by in
    /// each case, for its deflections; that is a value, not part of the frame. An envelope of a load
    /// case, a one-valued combination of a combination and another load case: every part has the first
    /// part's frame, and the envelope is the largest and smallest of its parts.
    #[test]
    #[cfg(debug_assertions)]
    fn hinges_inside_a_member_move_with_the_values_not_the_frame() {
        let model = Model::from_json(
            &serde_json::json!({
                "materials": [{"id": "S", "E": 200e6, "nu": 0.3}],
                "sections": [{"id": "R", "A": 0.01, "I22": 2e-4, "I33": 2e-4, "J": 1e-4}],
                "nodes": [{"id": "1"}, {"id": "2", "x": 6.0}],
                "frames": [{"id": "B", "type": "frame", "nodes": ["1", "2"], "material": "S",
                            "section": "R", "end_offsets": {"i": 0.5, "j": 0.5},
                            "releases": {"i": ["M2", "M3"], "j": ["M2", "M3"]}}],
                "supports": [{"node": "1", "fix": "fixed"}, {"node": "2", "fix": "fixed"}],
                "load_cases": [
                    {"id": "A", "frame_loads": [{"type": "uniform", "frame": "B", "dir": "Z", "w": -10.0}]},
                    {"id": "C", "frame_loads": [{"type": "uniform", "frame": "B", "dir": "Z", "w": 4.0}]}
                ],
                "load_combinations": [
                    {"id": "AC", "type": "linear-add", "items": [{"case": "A", "scale": 1.0}, {"case": "C", "scale": 2.0}]},
                    {"id": "F", "type": "linear-add", "items": [{"combo": "AC", "scale": 1.4}]},
                    {"id": "ENV", "type": "envelope",
                     "items": [{"case": "A", "scale": 1.0}, {"combo": "F", "scale": 1.0}, {"case": "C", "scale": 1.0}]}
                ]
            })
            .to_string(),
        )
        .expect("model");
        let before = FRAMES_COMPARED.with(|n| n.get());
        let r = crate::analyze(&model).expect("analysis");
        assert_eq!(FRAMES_COMPARED.with(|n| n.get()) - before, 2);
        let mid = |id: &str, step: Option<Step>| {
            let c = r
                .cases
                .iter()
                .find(|c| c.id.0 == id && c.step == step)
                .expect("a result");
            let s = c.frames[0]
                .stations
                .iter()
                .find(|s| (s.x - 3.0).abs() < 1e-9)
                .expect("a station at midspan");
            (s.M3, s.uz)
        };
        let parts = [mid("A", None), mid("F", None), mid("C", None)];
        let (hi, lo) = (mid("ENV", Some(Step::Max)), mid("ENV", Some(Step::Min)));
        assert_eq!(hi.0, parts.iter().map(|p| p.0).fold(f64::MIN, f64::max));
        assert_eq!(lo.0, parts.iter().map(|p| p.0).fold(f64::MAX, f64::min));
        assert_eq!(hi.1, parts.iter().map(|p| p.1).fold(f64::MIN, f64::max));
        assert_eq!(lo.1, parts.iter().map(|p| p.1).fold(f64::MAX, f64::min));
    }

    #[test]
    fn a_mean_of_peaks_and_of_extremes() {
        // Three parts with a maximum and a minimum; the second at a factor of -2 (its minimum becomes the larger).
        let parts = [(3.0, -1.0), (0.5, -4.0), (2.0, 1.5)];
        let scales = [1.0, -2.0, 1.0];
        let run = |of: MeanOf| {
            let (mut max, mut min) = (vec![0.0], vec![0.0]);
            for ((hi, lo), s) in parts.iter().zip(scales) {
                fold(
                    ComboType::Mean,
                    Some(of),
                    s,
                    &mut max,
                    &mut min,
                    View::Bounds(&[*hi], &[*lo]),
                );
            }
            (max[0], min[0])
        };
        // Peaks: the sum of the larger sizes, 3 + 8 + 2 (divided by the count in `work_out`).
        assert_eq!(run(MeanOf::Peaks).0, 13.0);
        // Extremes: the maxima 3 + 8 + 2 and, apart, the minima -1 - 1 + 1.5.
        assert_eq!(run(MeanOf::Extremes), (13.0, -0.5));
    }

    /// The order the load cases are solved in, as it was before history cases (spectrum cases left out):
    /// a model without history cases keeps it, entry for entry.
    fn plan_before_history_cases(model: &Model) -> Vec<(Id, bool)> {
        let mut seen: HashSet<&Id> = HashSet::new();
        let mut plan = Vec::new();
        let solved = model
            .load_cases
            .iter()
            .map(|c| &c.id)
            .chain(model.spectrum_cases.iter().map(|c| &c.id));
        for id in solved {
            if model.is_spectrum(id) {
                continue;
            }
            let again = !seen.insert(id);
            if !(again && is_nonlinear(model, id)) {
                plan.push((id.clone(), false));
            }
        }
        for c in &model.load_combinations {
            if is_single(model, c) {
                let again = !seen.insert(&c.id);
                if !(again && is_nonlinear(model, &c.id)) {
                    plan.push((c.id.clone(), false));
                }
                continue;
            }
            let mut ids = Vec::new();
            leaves(model, c, &mut ids);
            for id in ids {
                if !model.is_spectrum(id) && seen.insert(id) {
                    plan.push((id.clone(), !is_nonlinear(model, id)));
                }
            }
        }
        plan
    }

    #[test]
    fn a_model_without_history_cases_keeps_its_plan() {
        let mut checked = 0;
        let roots = ["../tests/benchmarks"];
        for root in roots {
            let mut dirs = vec![std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(root)];
            while let Some(dir) = dirs.pop() {
                for entry in std::fs::read_dir(&dir).expect("a folder") {
                    let path = entry.expect("entry").path();
                    if path.is_dir() {
                        dirs.push(path);
                        continue;
                    }
                    if path.file_name().is_none_or(|n| n != "model.json") {
                        continue;
                    }
                    let Ok(model) =
                        Model::from_json(&std::fs::read_to_string(&path).expect("the model"))
                    else {
                        continue;
                    };
                    if !model.history_cases.is_empty() {
                        continue;
                    }
                    let order = Order::new(&model, &[], &[], 0);
                    assert_eq!(
                        order.plan(),
                        plan_before_history_cases(&model),
                        "{}",
                        path.display()
                    );
                    checked += 1;
                }
            }
        }
        assert!(checked > 50, "models: {checked}");
    }
}
