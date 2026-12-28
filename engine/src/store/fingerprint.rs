//! Per-case fingerprints: for a model and each of its cases, a
//! fingerprint of everything that case's results depend on, so a folder opened for an edited model can tell
//! which of its cases still hold.
//!
//! - **The structure**: the analysis input without the case lists (load cases, combinations, spectrum cases,
//!   the modal cases), the mass sources, the load patterns, the shell load sets, the spectrum functions and the
//!   title; with the default mass source (the run-wide users of mass take it), the patterns and cases it and
//!   P-Delta name, and where every pattern's and case's frame point loads are (every case's frame stations take
//!   them), and whether the mesh step adds hinge damping segments (a direct history's choice that changes every
//!   case's mesh). Any edit there changes every case.
//! - **A case**: the structure's fingerprint, the case's own definition, the definitions of the load patterns it
//!   applies (a notional pattern with the pattern it follows, and the shell load set rows of each), and the
//!   fingerprints of the cases it needs: a load case the cases it continues or takes its stiffness from, and the
//!   first modal case when its automatic loads take the modes; a load case with steps takes the monitors too (it
//!   stores their histories, and one may control it); a cracked case with designed bars every definition its
//!   design combinations rest on; a combination its items; a spectrum case its
//!   modal case (the one it names, else the first), its functions, and every load pattern and load case (its
//!   frame stations take every load case's point loads); a modal case its mass source (with the patterns it
//!   takes), the patterns its Ritz vectors start from and the case whose end tangent it is solved on.
//!   A history case: its definition, the ground motions it names (their
//!   unit, scale and functions), the time functions it uses with their values (a record file's as read), the
//!   patterns it applies, the monitors (its histories' columns) and its modal case's fingerprint. A buckling
//!   case: its definition, its patterns and the case it takes its stiffness from.
//! - Nothing else: the app's data, the cases set not to run, the title, the monitors (but for history cases and
//!   load cases with steps), the record sets, the file's format number and the order of the lists change no result.
//!
//! The fingerprints are worked out from a model, never stored: a results folder holds its model
//! (`model.json`), so its cases' fingerprints come from there ([`super::Stored::kept`]).

use std::collections::{BTreeMap, HashMap, HashSet};

use osab_solver::model::LoadPattern;
use osab_solver::{Id, Model};
use serde::Serialize;

/// The fingerprints of a model: its structure's and each case's (load cases, combinations, spectrum cases
/// and the modal case, by id), 16 lowercase hexadecimal digits each.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fingerprints {
    pub structure: String,
    pub cases: BTreeMap<String, String>,
    /// What each case needs from the run (the cases its fingerprint takes in), by id.
    pub needs: BTreeMap<String, Vec<String>>,
}

/// FNV-1a over texts, each closed by a zero byte (so the parts cannot run into each other).
struct Hash(u64);

impl Hash {
    fn new() -> Hash {
        Hash(0xcbf2_9ce4_8422_2325)
    }

    fn text(&mut self, s: &str) -> &mut Hash {
        for b in s.bytes().chain([0]) {
            self.0 ^= u64::from(b);
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
        self
    }

    fn hex(&self) -> String {
        format!("{:016x}", self.0)
    }
}

fn json<T: Serialize>(v: &T) -> String {
    serde_json::to_string(v).expect("model parts serialize")
}

/// The model as its results depend on it: the app's data and the cases set not to run cleared (as for
/// [`super::model_hash`]).
pub fn analysis_input(model: &Model) -> Model {
    let mut m = model.clone();
    m.gui = None;
    m.not_run.clear();
    // The scaling tool's settings: they change no result.
    m.record_sets.clear();
    for material in &mut m.materials {
        if let Some(n) = &mut material.nonlinear {
            n.from = None;
            n.limits = None;
        }
    }
    // Acceptance settings and component limits: they change no analysis result.
    m.limit_states.clear();
    m.acceptance = None;
    for p in &mut m.link_properties {
        for l in p.nonlinear.values_mut() {
            l.limits.clear();
        }
    }
    for p in &mut m.hinge_properties {
        p.limits.clear();
    }
    m.strip_capacity_hinges();
    m
}

/// What a case is in the model.
enum Case<'a> {
    Load(&'a osab_solver::model::LoadCase),
    Combination(&'a osab_solver::model::LoadCombination),
    Spectrum(&'a osab_solver::model::spectrum::SpectrumCase),
    Modal(&'a osab_solver::model::ModalCase),
    History(&'a osab_solver::model::history::HistoryCase),
    Buckling(&'a osab_solver::model::history::BucklingCase),
}

struct Work<'a> {
    model: &'a Model,
    structure: String,
    cases: HashMap<&'a str, Case<'a>>,
    patterns: HashMap<&'a str, &'a LoadPattern>,
    /// The model's automatic loads take the modes (wind of a flexible building, seismic with the period
    /// from the modes).
    modes_needed: bool,
    done: HashMap<String, String>,
    busy: HashSet<String>,
}

impl<'a> Work<'a> {
    /// A pattern's text: its definition, the pattern a notional load follows, its shell load set rows.
    fn pattern(&self, id: &Id, h: &mut Hash, seen: &mut Vec<String>) {
        if seen.contains(&id.0) {
            return;
        }
        seen.push(id.0.clone());
        let Some(p) = self.patterns.get(id.0.as_str()) else {
            h.text("no pattern").text(&id.0);
            return;
        };
        h.text("pattern").text(&json(p));
        for set in &self.model.shell_load_sets {
            for row in set.loads.iter().filter(|l| l.pattern == *id) {
                h.text("set").text(&set.id.0).text(&json(row));
            }
        }
        if let Some(n) = &p.notional {
            self.pattern(&n.pattern.clone(), h, seen);
        }
    }

    /// Whether a pattern makes automatic loads that take the modes.
    fn takes_modes(&self, id: &Id) -> bool {
        self.modes_needed
            && self.patterns.get(id.0.as_str()).is_some_and(|p| {
                p.auto.is_some()
                    || p.seismic.is_some()
                    || p.wind.is_some()
                    || p.seismic_spectrum.is_some()
            })
    }

    /// The first modal case: the one the run-wide users of the modes take (periods of automatic loads).
    fn modal_id(&self) -> Option<Id> {
        self.model.first_modal().map(|m| m.id.clone())
    }

    /// The cases a case needs from the run: a load case the cases it continues or takes its stiffness from,
    /// and the first modal case when its automatic loads take the modes; a combination its items; a spectrum
    /// case its modal case (named, else the first); a modal case the case whose end tangent it is solved on.
    fn needs(&self, id: &str) -> Vec<Id> {
        let mut needs = Vec::new();
        match self.cases.get(id) {
            None => {}
            Some(Case::Load(c)) => {
                needs.extend(c.nonlinear.as_ref().and_then(|n| n.continue_from.clone()));
                needs.extend(c.stiffness_from.clone());
                if c.loads.iter().any(|l| self.takes_modes(&l.pattern))
                    || c.stage_patterns().any(|id| self.takes_modes(id))
                {
                    needs.extend(self.modal_id());
                }
            }
            Some(Case::Combination(c)) => {
                for it in &c.items {
                    needs.extend(it.case.clone().or_else(|| it.combo.clone()));
                }
            }
            Some(Case::Spectrum(c)) => needs.extend(c.modal.clone().or_else(|| self.modal_id())),
            Some(Case::Modal(c)) => needs.extend(c.stiffness_from.clone()),
            Some(Case::History(c)) => {
                if c.uses_modal() {
                    needs.extend(c.modal.clone().or_else(|| self.modal_id()));
                }
                if let Some(id) = &c.continue_from {
                    needs.push(id.clone());
                }
            }
            Some(Case::Buckling(c)) => needs.extend(c.stiffness_from.clone()),
        }
        needs
    }

    /// What a case itself says: its definition and those of the patterns, functions, motions and mass sources it
    /// names (a case the model lacks counts by its name).
    fn own(&self, id: &str, h: &mut Hash) {
        let mut seen = Vec::new();
        match self.cases.get(id) {
            None => {
                h.text("no case").text(id);
            }
            Some(Case::Load(c)) => {
                h.text("load case").text(&json(c));
                for l in &c.loads {
                    self.pattern(&l.pattern, h, &mut seen);
                }
                for id in c.stage_patterns() {
                    self.pattern(id, h, &mut seen)
                }
                // The monitors' histories over its steps, and the monitor that controls it.
                if c.nonlinear.as_ref().is_some_and(|n| n.has_steps()) {
                    h.text("monitors").text(&json(&self.model.monitors));
                }
            }
            Some(Case::Combination(c)) => {
                h.text("combination").text(&json(c));
            }
            Some(Case::Spectrum(c)) => {
                h.text("spectrum case").text(&json(c));
                for l in &c.loads {
                    match self
                        .model
                        .spectrum_functions
                        .iter()
                        .find(|f| f.id == l.function)
                    {
                        Some(f) => h.text("function").text(&json(f)),
                        None => h.text("no function").text(&l.function.0),
                    };
                }
                // Its frame stations take every load case's point loads (in the order of their ids: the
                // order of the lists changes no result).
                let mut patterns: Vec<&LoadPattern> = self.model.load_patterns.iter().collect();
                patterns.sort_by(|a, b| a.id.0.cmp(&b.id.0));
                for p in patterns {
                    h.text("pattern").text(&json(p));
                }
                let mut cases: Vec<_> = self.model.load_cases.iter().collect();
                cases.sort_by(|a, b| a.id.0.cmp(&b.id.0));
                for c in cases {
                    h.text("load case").text(&json(c));
                }
            }
            Some(Case::History(c)) => {
                h.text("history case").text(&json(c));
                let function = |h: &mut Hash, id: &Id| {
                    match self.model.time_functions.iter().find(|f| f.id == *id) {
                        Some(f) => h.text("function").text(&json(f)),
                        None => h.text("no function").text(&id.0),
                    };
                };
                for l in &c.loads {
                    if let Some(m) = &l.motion {
                        match self.model.ground_motions.iter().find(|x| x.id == *m) {
                            Some(x) => {
                                h.text("motion").text(&json(x));
                                for f in std::iter::once(&x.h1).chain(&x.h2) {
                                    function(h, f);
                                }
                            }
                            None => {
                                h.text("no motion").text(&m.0);
                            }
                        }
                    }
                    if let Some(f) = &l.function {
                        function(h, f);
                    }
                    if let Some(p) = &l.pattern {
                        self.pattern(p, h, &mut seen);
                    }
                }
                if c.mass_source.is_some() {
                    match self.model.mass_source_by_id(c.mass_source.as_ref()) {
                        Some(source) => mass_source(self.model, &source, h),
                        None => {
                            h.text("no mass source");
                        }
                    }
                }
                // Its histories' columns.
                h.text("monitors").text(&json(&self.model.monitors));
            }
            Some(Case::Buckling(c)) => {
                h.text("buckling case").text(&json(c));
                for l in &c.loads {
                    self.pattern(&l.pattern, h, &mut seen);
                }
            }
            Some(Case::Modal(c)) => {
                h.text("modal case").text(&json(c));
                for s in &c.starts {
                    if let Some(p) = &s.pattern {
                        self.pattern(p, h, &mut seen);
                    }
                }
                // Its mass source (the default one is part of the structure too) and the case whose end
                // tangent it is solved on.
                match self.model.mass_source_of(c) {
                    Some(source) => mass_source(self.model, &source, h),
                    None => {
                        h.text("no mass source");
                    }
                }
            }
        }
    }

    /// The definitions a slab design rests on: its combinations' and, one after the other, those of every case they
    /// need. They count by what they say, not by their fingerprints, so a cracked case among them makes no cycle.
    fn design(&self, combos: &[Id], h: &mut Hash) {
        let mut reached: Vec<Id> = combos.to_vec();
        let mut i = 0;
        while i < reached.len() {
            let id = reached[i].clone();
            h.text("design").text(&id.0);
            self.own(&id.0, h);
            for n in self.needs(&id.0) {
                if !reached.contains(&n) {
                    reached.push(n);
                }
            }
            i += 1;
        }
    }

    /// A case's fingerprint (a case it names that the model lacks counts by its name).
    fn case(&mut self, id: &str) -> String {
        if let Some(f) = self.done.get(id) {
            return f.clone();
        }
        // A cycle (a model that does not validate): the name stands for the case.
        if !self.busy.insert(id.to_string()) {
            return Hash::new().text("cycle").text(id).hex();
        }
        let mut h = Hash::new();
        h.text(&self.structure);
        let needs = self.needs(id);
        self.own(id, &mut h);
        if let Some(Case::Load(c)) = self.cases.get(id) {
            let design = self
                .model
                .cracking
                .as_ref()
                .and_then(|c| c.designed.as_ref());
            if let (Some(_), Some(d)) = (&c.cracked, design) {
                self.design(&d.combos, &mut h);
            }
        }
        for n in needs {
            let f = self.case(&n.0);
            h.text("needs").text(&n.0).text(&f);
        }
        let f = h.hex();
        self.busy.remove(id);
        self.done.insert(id.to_string(), f.clone());
        f
    }
}

/// A mass source's definition and the patterns and cases it takes loads from.
fn mass_source(model: &Model, source: &osab_solver::model::MassSource, h: &mut Hash) {
    h.text("mass source").text(&json(source));
    named_loads(model, &source.loads, h);
}

/// The structure's text: the analysis input without the case lists (the modal cases among them), the mass
/// sources, the patterns, the shell load sets, the spectrum functions and the title; then the default mass
/// source (the run-wide users of mass take it: P-Delta from the mass, the centres of mass, the automatic
/// seismic loads) and the patterns and cases it and P-Delta name.
fn structure(model: &Model) -> String {
    let mut m = analysis_input(model);
    m.title.clear();
    m.load_cases.clear();
    m.load_combinations.clear();
    m.spectrum_cases.clear();
    m.modal = None;
    m.modal_cases.clear();
    m.mass_source = None;
    m.mass_sources.clear();
    m.load_patterns.clear();
    m.shell_load_sets.clear();
    m.spectrum_functions.clear();
    // Monitors: the cases that store their histories take them in their own.
    m.monitors.clear();
    // The time lists: each history or buckling case takes what it uses in its own.
    m.time_functions.clear();
    m.ground_motions.clear();
    m.history_cases.clear();
    m.buckling_cases.clear();
    // Nor does the file's format number.
    m.version = None;
    let mut h = Hash::new();
    // Fingerprints take what each object gets (its lowered hinges and fibers), so a model in its
    // legacy form and in its library form share the same structure and case fingerprints.
    lowered_hinges(&m, &mut h);
    m.hinge_properties.clear();
    m.hinge_rules.clear();
    for f in &mut m.frames {
        f.hinges.clear();
    }
    for a in &mut m.areas {
        a.hinges.clear();
        a.wall_reinforcement = None;
    }
    for s in &mut m.area_sections {
        s.hinges.clear();
        s.wall_reinforcement = None;
    }
    h.text(&osab_solver::api::model_to_json(&m));
    mass_source(model, &model.default_mass_source(), &mut h);
    if let Some(p) = &model.p_delta {
        named_loads(model, &p.loads, &mut h);
    }
    point_loads(model, &mut h);
    // The mesh step adds frame stations around bending hinges when a direct history damps them at their
    // initial segment stiffness, so every case's mesh takes that choice.
    if osab_mesh::hinge_damping_segments(model) {
        h.text("hinge damping segments");
    }
    h.hex()
}

/// What each object gets from the hinge library (and legacy `wall_reinforcement` / `"moment-rotation"`):
/// canonicalized frame hinges and resolved fiber-wall layouts, independent of property/rule names.
fn lowered_hinges(model: &Model, h: &mut Hash) {
    h.text("frame hinges");
    for f in &model.frames {
        if f.hinges.is_empty() {
            continue;
        }
        h.text("frame").text(&f.id.0);
        for fh in &f.hinges {
            h.text(&format!("{:e}", fh.at));
            h.text(&json(&fh.yield_values));
            if let Some(p) = model.hinge_property(&fh.property) {
                let mut norm = p.clone();
                norm.id = Id(String::new());
                norm.limits.clear();
                norm.kind = Some(p.effective_kind());
                h.text(&json(&norm));
            } else if let Some(rule) = model.hinge_rule(&fh.property) {
                let mut norm = rule.clone();
                norm.id = Id(String::new());
                h.text("rule").text(&json(&norm));
            } else {
                h.text("missing hinge").text(&fh.property.0);
            }
        }
    }
    h.text("wall fibers");
    for a in &model.areas {
        let Some(sec) = model.area_section(&a.section) else {
            continue;
        };
        match model.wall_fiber_section(a, sec) {
            Ok(Some((fs, thickness))) => {
                h.text("area").text(&a.id.0).text(&format!("{thickness:e}"));
                for fib in fs.fibers(1.0, thickness) {
                    h.text(&format!("{:e}", fib.x))
                        .text(&format!("{:e}", fib.area))
                        .text(&fib.material.id.0)
                        .text(if fib.steel { "s" } else { "c" });
                }
            }
            Ok(None) => {}
            Err(e) => {
                h.text("area fiber err").text(&a.id.0).text(&e);
            }
        }
    }
}

/// Where the frames' point loads are, in every pattern and case: every case's frame stations take them all
/// (`the solver's `recovery::stations``), so moving one changes every case's frame results. Their sizes and
/// directions change only the cases that apply them (each case takes its own loads).
fn point_loads(model: &Model, h: &mut Hash) {
    use osab_solver::model::FrameLoad;
    let history = model
        .history_cases
        .iter()
        .flat_map(|c| &c.loads)
        .filter_map(|l| l.loads.as_deref())
        .flat_map(|c| &c.frame_loads);
    let mut at: Vec<String> = model
        .load_patterns
        .iter()
        .flat_map(|p| &p.frame_loads)
        .chain(model.load_cases.iter().flat_map(|c| &c.frame_loads))
        .chain(history)
        .filter_map(|l| match l {
            FrameLoad::Point { frame, at, .. } => Some(format!("{} {at:e}", frame.0)),
            _ => None,
        })
        .collect();
    at.sort();
    at.dedup();
    h.text("point loads");
    for a in &at {
        h.text(a);
    }
}

/// The patterns and cases a list of mass loads names.
fn named_loads(model: &Model, loads: &[osab_solver::model::MassLoad], h: &mut Hash) {
    for l in loads {
        if let Some(p) = &l.pattern {
            match model.load_patterns.iter().find(|x| x.id == *p) {
                Some(x) => h.text("pattern").text(&json(x)),
                None => h.text("no pattern").text(&p.0),
            };
            for set in &model.shell_load_sets {
                for row in set.loads.iter().filter(|r| r.pattern == *p) {
                    h.text("set").text(&set.id.0).text(&json(row));
                }
            }
        }
        if let Some(c) = &l.case {
            match model.load_cases.iter().find(|x| x.id == *c) {
                Some(x) => h.text("load case").text(&json(x)),
                None => h.text("no case").text(&c.0),
            };
        }
    }
}

/// The fingerprints of a model's structure and of each of its cases.
pub fn fingerprints(model: &Model) -> Fingerprints {
    let mut cases: HashMap<&str, Case> = HashMap::new();
    for c in &model.load_cases {
        cases.insert(&c.id.0, Case::Load(c));
    }
    for c in &model.load_combinations {
        cases.insert(&c.id.0, Case::Combination(c));
    }
    for c in &model.spectrum_cases {
        cases.insert(&c.id.0, Case::Spectrum(c));
    }
    for c in model.modal_cases() {
        cases.insert(&c.id.0, Case::Modal(c));
    }
    for c in &model.history_cases {
        cases.insert(&c.id.0, Case::History(c));
    }
    for c in &model.buckling_cases {
        cases.insert(&c.id.0, Case::Buckling(c));
    }
    let ids: Vec<&str> = cases.keys().copied().collect();
    let mut work = Work {
        model,
        structure: structure(model),
        cases,
        patterns: model
            .load_patterns
            .iter()
            .map(|p| (p.id.0.as_str(), p))
            .collect(),
        modes_needed: osab_solver::wind::needs_modes(model)
            || osab_solver::seismic::needs_modes(model),
        done: HashMap::new(),
        busy: HashSet::new(),
    };
    let mut out = BTreeMap::new();
    let mut needs = BTreeMap::new();
    for id in ids {
        let f = work.case(id);
        out.insert(id.to_string(), f);
        needs.insert(
            id.to_string(),
            work.needs(id).into_iter().map(|n| n.0).collect(),
        );
    }
    Fingerprints {
        structure: work.structure,
        cases: out,
        needs,
    }
}
