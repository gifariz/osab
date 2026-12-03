//! Load combinations. A Linear Add of load cases and one-valued combinations is one
//! linear static case with the scaled loads (`as_linear_case`), solved like any other case. Every other
//! combination has a maximum and a minimum, worked out value by value from its parts ([`Order`]). An SRSS
//! combination is the square root of the sum of its parts' squares, as +R (max) and -R (min); a part with
//! a maximum and a minimum counts with the larger size of the two. A response spectrum case is a part
//! with two values, +R and -R (its results are sizes without a sign).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::ops::Range;

use super::parts::{Key, Store};
use crate::axes;
use crate::elements::{self, Props, Side};
use crate::model::{ComboType, Id, LoadCase, LoadCombination, Model};
use crate::results::{station_layout, CaseResults, ElementResults, Step};
use crate::Error;

/// Frame stations without point loads (the solver's default).
pub const STATIONS: usize = 11;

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

/// True when a combination has one value per result: a Linear Add of one-valued parts.
pub fn is_single(model: &Model, c: &LoadCombination) -> bool {
    c.kind == ComboType::LinearAdd
        && c.items.iter().all(|it| match (&it.combo, &it.case) {
            (Some(id), _) => is_single(model, combo(model, id)),
            (None, Some(id)) => !model.is_spectrum(id),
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
/// joint drifts, the diaphragms' motion at their centres of mass, story forces (last: the spectrum's
/// eccentricity finds them there).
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
    for f in &r.story_forces {
        v.extend(f.top);
        v.extend(f.bottom);
    }
    v
}

/// `template` with its values replaced by `v` (same order as [`values`]).
pub fn with_values(template: &CaseResults, v: &[f64]) -> CaseResults {
    let mut r = template.clone();
    // A combination applies no loads of its own, nor has a spectrum part's accelerations.
    r.lateral_loads.clear();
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
        for s in &mut e.stations {
            for x in [
                &mut s.P, &mut s.V2, &mut s.V3, &mut s.T, &mut s.M2, &mut s.M3, &mut s.ux,
                &mut s.uy, &mut s.uz,
            ] {
                *x = next();
            }
        }
    }
    for sh in &mut r.shells {
        for c in &mut sh.corners {
            let a: [f64; 8] = std::array::from_fn(|_| next());
            *c = crate::results::ShellCorner::new(c.node.clone(), a);
        }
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
    for f in &mut r.story_forces {
        f.top = std::array::from_fn(|_| next());
        f.bottom = std::array::from_fn(|_| next());
    }
    r.story_drifts = crate::story::story_drifts(&r.joint_drifts);
    r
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

/// Where frames have point loads inside them, per frame (model order) with any: the positions,
/// sorted, each once. A combination's stations are equally spaced plus both sides of these.
type Points = BTreeMap<usize, Vec<f64>>;

fn layout(er: &ElementResults, points: Option<&Vec<f64>>) -> Vec<(f64, Side)> {
    station_layout(
        er.offsets[0],
        er.length - er.offsets[1],
        points.cloned().unwrap_or_default(),
        STATIONS,
    )
}

/// A result's frames at the stations of `points`.
fn restationed(r: &CaseResults, props: &[Props], points: &Points) -> Vec<ElementResults> {
    r.frames
        .iter()
        .enumerate()
        .map(|(e, er)| restation(er, &props[e], &layout(er, points.get(&e))))
        .collect()
}

/// Adds a part's values, times `s`, to a combination's maximum and minimum so far. `hi` is the
/// part's maximum and `lo(k)` its minimum (the same value for a part with one value).
fn fold<L: Fn(usize) -> f64>(
    kind: ComboType,
    s: f64,
    max: &mut [f64],
    min: &mut [f64],
    hi: &[f64],
    lo: L,
) {
    // A negative factor turns the part's minimum into the larger value.
    let pair = |k: usize| {
        if s >= 0.0 {
            (s * hi[k], s * lo(k))
        } else {
            (s * lo(k), s * hi[k])
        }
    };
    match kind {
        ComboType::LinearAdd => {
            for k in 0..hi.len() {
                let (a, b) = pair(k);
                max[k] += a;
                min[k] += b;
            }
        }
        ComboType::Envelope => {
            for k in 0..hi.len() {
                let (a, b) = pair(k);
                max[k] = max[k].max(a);
                min[k] = min[k].min(b);
            }
        }
        ComboType::Srss => {
            for k in 0..hi.len() {
                let (a, b) = pair(k);
                let r = a.abs().max(b.abs());
                max[k] += r * r;
            }
        }
    }
}

/// A combination with a maximum and a minimum worked out on the values `range` of its parts at layout
/// `si`: its items in order, each nested combination with a maximum and a minimum worked out in its
/// place and then taken like a part. The same operations on each value, in the same order, whatever the
/// range.
fn work_out(
    model: &Model,
    store: &mut Store,
    si: usize,
    c: &LoadCombination,
    range: Range<usize>,
) -> Result<(Vec<f64>, Vec<f64>), Error> {
    let n = range.len();
    // For SRSS, `max` collects the sum of squares until the end.
    let (mut max, mut min) = match c.kind {
        ComboType::Envelope => (vec![f64::NEG_INFINITY; n], vec![f64::INFINITY; n]),
        _ => (vec![0.0; n], vec![0.0; n]),
    };
    for it in &c.items {
        let (kind, s) = (c.kind, it.scale);
        let (id, spectrum) = match (&it.case, &it.combo) {
            (Some(id), _) => (id, model.is_spectrum(id)),
            (None, Some(id)) => {
                let sub = combo(model, id);
                if !is_single(model, sub) {
                    let (hi, lo) = work_out(model, store, si, sub, range.clone())?;
                    fold(kind, s, &mut max, &mut min, &hi, |k| lo[k]);
                    continue;
                }
                (id, false)
            }
            (None, None) => continue,
        };
        store.with_piece(&(si, id.clone()), range.clone(), |v| {
            if spectrum {
                fold(kind, s, &mut max, &mut min, v, |k| -v[k]);
            } else {
                fold(kind, s, &mut max, &mut min, v, |k| v[k]);
            }
        })?;
    }
    if c.kind == ComboType::Srss {
        for (hi, lo) in max.iter_mut().zip(&mut min) {
            *hi = hi.sqrt();
            *lo = -*hi;
        }
    }
    Ok((max, min))
}

/// One entry of the results' order: a load case or one-valued combination (solved as a case), or a
/// combination with a maximum and a minimum (`model.load_combinations[k]`).
enum Next {
    Solved(Id),
    Bounds(usize),
}

/// The station layouts of the combinations with a maximum and a minimum: each layout's stations, the
/// layout of each such combination (by its place in the model), how many combinations each layout has,
/// for each part the layouts it is wanted at, and how many times each layout's combinations take each
/// part.
struct Layouts {
    stations: Vec<Points>,
    layout_of: Vec<Option<usize>>,
    left: Vec<usize>,
    wanted: HashMap<Id, Vec<usize>>,
    uses: HashMap<Key, usize>,
}

fn layouts(model: &Model, points: &HashMap<Id, Vec<(usize, f64)>>) -> Layouts {
    let mut stations: Vec<Points> = Vec::new();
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
        // Its stations: both sides of any part's point loads.
        let mut own = Points::new();
        for (e, x) in ids.iter().filter_map(|id| points.get(*id)).flatten() {
            own.entry(*e).or_default().push(*x);
        }
        for at in own.values_mut() {
            at.sort_by(|a, b| a.total_cmp(b));
            at.dedup();
        }
        let si = stations.iter().position(|p| *p == own).unwrap_or_else(|| {
            stations.push(own);
            left.push(0);
            stations.len() - 1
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
        stations,
        layout_of,
        left,
        wanted,
        uses,
    }
}

/// The station layouts of the combinations with a maximum and a minimum, and the part vectors their
/// store can hold (each part once per layout it is wanted at). `points`: as for [`Order::new`].
pub(crate) fn stored_parts(
    model: &Model,
    points: &HashMap<Id, Vec<(usize, f64)>>,
) -> (usize, usize) {
    let l = layouts(model, points);
    (l.stations.len(), l.uses.len())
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
    /// The station layouts of the combinations with a maximum and a minimum (most share one).
    stations: Vec<Points>,
    /// The layout of each such combination, by its place in the model.
    layout_of: Vec<Option<usize>>,
    /// Per layout: the frame of its combinations' results (made from the first part solved, the same
    /// for every part), the number of values of a result, and the combinations still to hand on.
    templates: Vec<Option<CaseResults>>,
    values: Vec<usize>,
    left: Vec<usize>,
    /// For each part not solved yet, the layouts its values are wanted at.
    wanted: HashMap<Id, Vec<usize>>,
    /// How many times the combinations of a layout take each part.
    uses: HashMap<Key, usize>,
    store: Store,
    /// The first result frame of each layout, as text (checked against every later one).
    #[cfg(debug_assertions)]
    frames: HashMap<usize, String>,
}

impl<'a> Order<'a> {
    /// `points`: for the load cases and one-valued combinations with point loads inside frames,
    /// the frame (model order) and position of each. `allowance`: bytes of parts' values kept in
    /// memory; the rest goes to a temporary file.
    pub fn new(
        model: &'a Model,
        props: &'a [Props],
        points: &HashMap<Id, Vec<(usize, f64)>>,
        allowance: u64,
    ) -> Self {
        Self::with_memory(model, props, points, allowance, &Default::default())
    }

    pub(crate) fn with_memory(
        model: &'a Model,
        props: &'a [Props],
        points: &HashMap<Id, Vec<(usize, f64)>>,
        allowance: u64,
        memory: &crate::memory::MemoryOptions,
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
            } else {
                Next::Bounds(k)
            });
        }
        let Layouts {
            stations,
            layout_of,
            left,
            wanted,
            uses,
        } = layouts(model, points);
        Order {
            model,
            props,
            order,
            at: 0,
            waiting: HashMap::new(),
            templates: vec![None; stations.len()],
            values: vec![0; stations.len()],
            stations,
            layout_of,
            left,
            wanted,
            uses,
            store: Store::new(allowance, memory.clone()),
            #[cfg(debug_assertions)]
            frames: HashMap::new(),
        }
    }

    /// The load cases and one-valued combinations in the order to solve them, for the results to be
    /// handed on in their order without waiting: each at its turn (`false`: for [`Order::push`]); one
    /// that is part of a combination with a maximum and a minimum listed before it also ahead of that
    /// combination (`true`: for [`Order::ahead`]).
    pub fn plan(&self) -> Vec<(Id, bool)> {
        let mut seen: HashSet<&Id> = HashSet::new();
        let mut plan = Vec::new();
        for next in &self.order {
            match next {
                Next::Solved(id) => {
                    if !self.model.is_spectrum(id) {
                        seen.insert(id);
                        plan.push((id.clone(), false));
                    }
                }
                Next::Bounds(k) => {
                    let mut ids = Vec::new();
                    leaves(self.model, &self.model.load_combinations[*k], &mut ids);
                    for id in ids {
                        if !self.model.is_spectrum(id) && seen.insert(id) {
                            plan.push((id.clone(), true));
                        }
                    }
                }
            }
        }
        plan
    }

    /// Puts a solved case's values into the store for the combinations with a maximum and a minimum
    /// it is part of (once: a case solved ahead and again at its turn counts the first time).
    fn take_part(&mut self, case: &CaseResults) -> Result<(), Error> {
        let Some(layouts) = self.wanted.remove(&case.id) else {
            return Ok(());
        };
        for si in layouts {
            let frames = restationed(case, self.props, &self.stations[si]);
            let v = values_with(case, &frames);
            self.values[si] = v.len();
            if self.templates[si].is_none() {
                let mut r = case.clone();
                r.frames = frames;
                self.templates[si] = Some(envelope_template(&r));
            } else {
                #[cfg(debug_assertions)]
                {
                    let mut r = case.clone();
                    r.frames = frames;
                    let text = frame_text(&envelope_template(&r));
                    let first = self.frames.entry(si).or_insert_with(|| {
                        frame_text(self.templates[si].as_ref().expect("a template"))
                    });
                    assert!(
                        *first == text,
                        "case {} has another result frame than its layout's first",
                        case.id
                    );
                    FRAMES_COMPARED.with(|n| n.set(n.get() + 1));
                }
            }
            let key = (si, case.id.clone());
            let uses = self.uses[&key];
            self.store.put(key, v, uses)?;
        }
        Ok(())
    }

    /// Takes a case solved ahead of its turn (see [`Order::plan`]): only its values are used.
    pub fn ahead(&mut self, case: &CaseResults) -> Result<(), Error> {
        let mut clock = crate::timing::Clock::new();
        self.take_part(case)?;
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
        let piece = self.store.options.fold_piece();
        let (mut max, mut min) = (Vec::with_capacity(n), Vec::with_capacity(n));
        let mut start = 0;
        while start < n {
            let end = (start + piece).min(n);
            let (hi, lo) = work_out(self.model, &mut self.store, si, c, start..end)?;
            max.extend(hi);
            min.extend(lo);
            start = end;
        }
        for key in &keys {
            self.store.used(key);
        }
        let template = self.templates[si]
            .as_ref()
            .expect("the first part's result");
        let step = |v: Vec<f64>, step: Step| {
            let mut r = with_values(template, &v);
            r.id = c.id.clone();
            r.combination = Some(c.kind);
            r.spectrum = false;
            r.step = Some(step);
            r
        };
        let both = [step(max, Step::Max), step(min, Step::Min)];
        self.left[si] -= 1;
        if self.left[si] == 0 {
            self.templates[si] = None;
        }
        Ok(Some(both))
    }

    /// Takes a solved case and hands on every result that is now next in order.
    pub fn push(
        &mut self,
        case: CaseResults,
        out: &mut dyn FnMut(CaseResults) -> Result<(), Error>,
    ) -> Result<(), Error> {
        let mut clock = crate::timing::Clock::new();
        self.take_part(&case)?;
        self.waiting.insert(case.id.clone(), case);
        while let Some(next) = self.order.get(self.at) {
            match next {
                Next::Solved(id) => match self.waiting.remove(id) {
                    Some(c) => {
                        clock.lap("combinations: ordering and bounds");
                        out(c)?;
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
            }
            self.at += 1;
        }
        clock.lap("combinations: ordering and bounds");
        Ok(())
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
}
