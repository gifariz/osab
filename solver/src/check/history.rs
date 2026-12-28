//! Checks of the time fields: time functions, ground motions,
//! record sets, history cases, buckling cases and the `mean` combination. They run after every other check, so a
//! model without these fields gives the same first message as before.

use super::{bad, Index};
use crate::model::history::{
    Columns, HistoryCase, HistoryStart, HistoryType, Integration, ModalDamping, OnNoBalance,
    Proportional, RayleighDamping, TimeFunction,
};
use crate::model::{ComboType, Id, LoadPattern, Model};
use crate::Error;
use std::collections::HashSet;

fn finite(v: f64) -> bool {
    v.is_finite()
}

impl Model {
    pub(super) fn check_history(&self, patterns: &Index<'_, LoadPattern>) -> Result<(), Error> {
        self.check_time_functions()?;
        self.check_large_history()?;
        let functions: HashSet<&Id> = self.time_functions.iter().map(|f| &f.id).collect();
        let mut motions = HashSet::new();
        for m in &self.ground_motions {
            let what = format!("ground motion {}", m.id);
            if !motions.insert(&m.id) {
                return bad(format!("{what}: two ground motions have this name"));
            }
            for f in std::iter::once(&m.h1).chain(&m.h2) {
                if !functions.contains(f) {
                    return bad(format!("{what}: unknown time function {f}"));
                }
            }
            if !(finite(m.unit) && m.unit > 0.0) {
                return bad(format!("{what}: its unit must be above 0"));
            }
            if !finite(m.scale) {
                return bad(format!("{what}: its scale must be a number"));
            }
        }
        // One name over every kind of case: the lists of today check their own; the new ones against all.
        let mut others: HashSet<&Id> = self.load_cases.iter().map(|c| &c.id).collect();
        others.extend(self.load_combinations.iter().map(|c| &c.id));
        others.extend(self.spectrum_cases.iter().map(|c| &c.id));
        others.extend(self.modal_cases().iter().map(|c| &c.id));
        let mut own = HashSet::new();
        let new_ids = self
            .history_cases
            .iter()
            .map(|c| ("history case", &c.id))
            .chain(self.buckling_cases.iter().map(|c| ("buckling case", &c.id)));
        for (kind, id) in new_ids {
            if !own.insert(id) {
                return bad(format!(
                    "{kind} {id}: two history or buckling cases have this name"
                ));
            }
            if others.contains(id) {
                return bad(format!(
                    "{kind} {id}: a load case, combination, modal or spectrum case has the same name"
                ));
            }
        }
        for c in &self.history_cases {
            self.check_history_case(c, patterns, &functions, &motions)?;
        }
        for c in &self.buckling_cases {
            let what = format!("buckling case {}", c.id);
            if c.loads.is_empty() {
                return bad(format!("{what}: it needs loads"));
            }
            for l in &c.loads {
                if c.expanded.is_none() && !patterns.contains_key(&l.pattern) {
                    return bad(format!("{what}: unknown load pattern {}", l.pattern));
                }
                if !finite(l.scale) {
                    return bad(format!("{what}: scale factors must be numbers"));
                }
            }
            if c.modes == 0 {
                return bad(format!("{what}: it needs at least one mode"));
            }
            if let Some(id) = &c.stiffness_from {
                if !c.stiffness.is_model() {
                    return bad(format!(
                        "{what}: stiffness_from and an unstressed stiffness exclude each other"
                    ));
                }
                if self.is_history(id) {
                    return bad(format!(
                        "{what}: stiffness_from names {id}, which is a history case (a case cannot take its stiffness from a direct history)"
                    ));
                }
                let target = self.load_cases.iter().find(|x| &x.id == id);
                if let Some(tc) = target.filter(|x| x.cracked.is_some()) {
                    if let Some(p) = tc
                        .loads
                        .iter()
                        .find(|l| patterns.get(&l.pattern).map_or(1, |p| p.steps()) > 1)
                    {
                        return bad(format!(
                            "{what}: stiffness_from names {id}, a cracked case with several steps (load pattern {})",
                            p.pattern
                        ));
                    }
                } else if !target.is_some_and(|x| x.nonlinear.is_some()) {
                    return bad(format!(
                        "{what}: stiffness_from names {id}, which is not a nonlinear static case"
                    ));
                }
            }
        }
        for c in &self.load_combinations {
            // Its parts are taken with every kind of result for a case with steps; a spectrum or history case's
            // results have the run's kinds only.
            if self.takes_steps(&c.id) {
                if let Some(id) = self.takes_spectrum_or_history(&c.id) {
                    return bad(format!(
                        "load combination {}: it takes a case with steps and {id}, a spectrum or history case: a \
                         combination cannot take both",
                        c.id
                    ));
                }
            }
            match (c.kind, c.of) {
                (ComboType::Mean, None) => {
                    return bad(format!(
                        "load combination {}: a mean needs \"of\": \"peaks\" (each part's peak size) or \"extremes\" (the maxima and the minima apart)",
                        c.id
                    ))
                }
                (ComboType::Mean, Some(_)) | (_, None) => {}
                (_, Some(_)) => {
                    return bad(format!(
                        "load combination {}: \"of\" is only for a mean",
                        c.id
                    ))
                }
            }
        }
        let mut sets = HashSet::new();
        for s in &self.record_sets {
            let what = format!("record set {}", s.id);
            if !sets.insert(&s.id) {
                return bad(format!("{what}: two record sets have this name"));
            }
            if s.motions.is_empty() {
                return bad(format!("{what}: it needs ground motions"));
            }
            if let Some(m) = s.motions.iter().find(|m| !motions.contains(m)) {
                return bad(format!("{what}: unknown ground motion {m}"));
            }
            if !self
                .spectrum_functions
                .iter()
                .any(|f| f.id == s.target.function)
            {
                return bad(format!(
                    "{what}: its target names {}, which is not a spectrum function",
                    s.target.function
                ));
            }
            if !(finite(s.target.scale) && finite(s.damping) && s.damping >= 0.0) {
                return bad(format!(
                    "{what}: the target's scale must be a number and the damping 0 or more"
                ));
            }
            let [a, b] = s.periods;
            if !(finite(a) && finite(b) && a > 0.0 && b > a) {
                return bad(format!(
                    "{what}: its periods are a range from above 0 to a larger one"
                ));
            }
            if !(finite(s.ratio) && s.ratio > 0.0) {
                return bad(format!("{what}: its ratio must be above 0"));
            }
            if let Some(m) = &s.mean {
                if !self
                    .load_combinations
                    .iter()
                    .any(|c| &c.id == m && c.kind == ComboType::Mean)
                {
                    return bad(format!("{what}: {m} is not a mean combination"));
                }
            }
        }
        Ok(())
    }

    fn check_time_functions(&self) -> Result<(), Error> {
        let mut ids = HashSet::new();
        for f in &self.time_functions {
            let what = format!("time function {}", f.id);
            if !ids.insert(&f.id) {
                return bad(format!("{what}: two time functions have this name"));
            }
            check_function(f, &what)?;
        }
        Ok(())
    }

    fn check_history_case(
        &self,
        c: &HistoryCase,
        patterns: &Index<'_, LoadPattern>,
        functions: &HashSet<&Id>,
        motions: &HashSet<&Id>,
    ) -> Result<(), Error> {
        let what = format!("history case {}", c.id);
        if c.kind == HistoryType::Modal {
            for (present, name) in [
                (c.continue_from.is_some(), "continue_from"),
                (c.integration.is_some(), "integration"),
                (c.geometry.is_some(), "geometry"),
                (c.mass_source.is_some(), "mass_source"),
                (c.factor.is_some(), "factor"),
                (c.iterations.is_some(), "iterations"),
                (c.line_search.is_some(), "line_search"),
                (c.on_no_balance.is_some(), "on_no_balance"),
                (c.first_value.is_some(), "first_value"),
            ] {
                if present {
                    return bad(format!(
                        "{what}: {name} is for a history by direct integration, not for a modal history"
                    ));
                }
            }
        }
        self.check_fast_history(c)?;
        if let Some(name) = c.other.keys().next() {
            return bad(format!("{what}: unknown field {name}"));
        }
        if c.kind == HistoryType::Direct {
            if c.start != HistoryStart::Rest {
                return bad(format!(
                    "{what}: periodic start is for a modal history, not for direct integration"
                ));
            }
            if let Some(ms) = &c.mass_source {
                if !self
                    .mass_sources()
                    .iter()
                    .any(|s| s.id.as_ref() == Some(ms))
                {
                    return bad(format!("{what}: unknown mass source {ms}"));
                }
            }
            if let Some(id) = &c.continue_from {
                if let Some(at) = self.history_cases.iter().position(|h| &h.id == id) {
                    // A nonlinear direct history that runs before it in this run (C4b); a state kept across
                    // runs (`state.bin`) is not built.
                    let source = &self.history_cases[at];
                    if !(source.kind == HistoryType::Direct && source.is_nonlinear()) {
                        return bad(format!(
                            "{what}: continue_from names {id}, a history case that is not a nonlinear direct \
                             history (a history continues a nonlinear static case or a nonlinear direct history)"
                        ));
                    }
                    let here = self
                        .history_cases
                        .iter()
                        .position(|h| h.id == c.id)
                        .unwrap_or(0);
                    if at >= here {
                        return bad(format!(
                            "{what}: continue_from names {id}, which does not come before it (a history continues \
                             a history that runs before it in this run, in the model's order)"
                        ));
                    }
                    // (A history case cannot be set not to run: `not_run` names load, modal and spectrum
                    // cases only, so the source always runs in this run.)
                    if c.geometry.is_some() && c.geometry != source.geometry {
                        return bad(format!(
                            "{what}: geometry differs from {id}'s, which it keeps (a history continuing a \
                             history keeps its P-Delta stiffness: leave geometry out)"
                        ));
                    }
                } else if !self
                    .load_cases
                    .iter()
                    .any(|x| &x.id == id && x.nonlinear.is_some())
                {
                    return bad(format!(
                        "{what}: continue_from names {id}, which is not a nonlinear static case"
                    ));
                }
                if !c.is_nonlinear() {
                    return bad(format!(
                        "{what}: continue_from requires a nonlinear direct history (nonlinear: true)"
                    ));
                }
            }
            if c.first_value.is_some() && !c.continues_history(self) {
                return bad(format!(
                    "{what}: first_value is for a history that continues another history (from rest or after a \
                     static case the functions act as written)"
                ));
            }
            if c.geometry == Some(crate::model::Geometry::PDelta) {
                if !c.is_nonlinear() {
                    return bad(format!(
                        "{what}: geometry \"p-delta\" requires a nonlinear direct history (nonlinear: true)"
                    ));
                }
                // From rest (C4b): the model's P-Delta stiffness from its P-Delta loads, held constant.
                if c.continue_from.is_none()
                    && !self.p_delta.as_ref().is_some_and(|p| {
                        p.method == crate::model::PDeltaMethod::Loads && !p.loads.is_empty()
                    })
                {
                    return bad(format!(
                        "{what}: geometry \"p-delta\" from rest takes the model's P-Delta loads, and the model \
                         has none (p_delta with method \"loads\")"
                    ));
                }
            }
            if let Some(integ) = c.integration {
                match integ {
                    Integration::Newmark { gamma, beta } => {
                        if let Some(g) = gamma {
                            if !(finite(g) && g >= 0.5) {
                                return bad(format!("{what}: Newmark gamma must be 0.5 or more"));
                            }
                        }
                        if let Some(b) = beta {
                            if !(finite(b) && b > 0.0) {
                                return bad(format!("{what}: Newmark beta must be above 0"));
                            }
                        }
                    }
                    Integration::Hht { alpha } => {
                        if !(finite(alpha) && (-1.0 / 3.0 - 1e-12..=0.0).contains(&alpha)) {
                            return bad(format!("{what}: HHT alpha must be between -1/3 and 0"));
                        }
                    }
                }
            }
            if let Some(tol) = c.tolerance {
                if !(finite(tol) && tol > 0.0) {
                    return bad(format!("{what}: tolerance must be above 0"));
                }
            }
            check_solution_control(c, &what)?;
        }
        if c.uses_modal() {
            let mc = match &c.modal {
                Some(id) => match self.modal_case(id) {
                    Some(mc) => mc,
                    None => return bad(format!("{what}: unknown modal case {id}")),
                },
                None => match self.first_modal() {
                    Some(mc) => mc,
                    None => return bad(format!("{what}: the model has no modal case")),
                },
            };
            if let Some(cr) = self.on_cracked(&mc.id) {
                return bad(format!(
                    "{what}: its modal case {} takes its stiffness from the cracked case {cr}: not built yet",
                    mc.id
                ));
            }
            if c.kind == HistoryType::Direct
                && !self.same_mass_source(mc.mass_source.as_ref(), c.mass_source.as_ref())
            {
                return bad(format!(
                    "{what}: modal case {} uses a different mass source than this direct history",
                    mc.id
                ));
            }
        }
        if c.loads.is_empty() {
            return bad(format!("{what}: it needs loads"));
        }
        for l in &c.loads {
            match (&l.motion, &l.dir, &l.pattern) {
                (Some(m), None, None) => {
                    if !motions.contains(m) {
                        return bad(format!("{what}: unknown ground motion {m}"));
                    }
                    if l.function.is_some() {
                        return bad(format!(
                            "{what}: a ground motion load takes its functions from the motion (no function)"
                        ));
                    }
                }
                (None, Some(_), None) | (None, None, Some(_)) => {
                    if let Some(p) = &l.pattern {
                        if l.loads.is_none() && !patterns.contains_key(p) {
                            return bad(format!("{what}: unknown load pattern {p}"));
                        }
                    }
                    match &l.function {
                        None => {
                            return bad(format!(
                                "{what}: an acceleration or a pattern load needs its time function"
                            ))
                        }
                        Some(f) if !functions.contains(f) => {
                            return bad(format!("{what}: unknown time function {f}"))
                        }
                        Some(_) => {}
                    }
                }
                _ => {
                    return bad(format!(
                        "{what}: each load is one of a ground motion (motion), an acceleration (dir) or a load pattern (pattern)"
                    ))
                }
            }
            if !(finite(l.scale) && finite(l.angle) && finite(l.arrival)) {
                return bad(format!("{what}: scale, angle and arrival must be numbers"));
            }
            if !(finite(l.time_factor) && l.time_factor > 0.0) {
                return bad(format!("{what}: a time factor must be above 0"));
            }
        }
        if c.steps.count == 0 || !(finite(c.steps.dt) && c.steps.dt > 0.0) {
            return bad(format!(
                "{what}: its steps need a count of 1 or more and a step above 0"
            ));
        }
        if let Some(sub) = c.substeps {
            if let Some(max) = sub.max {
                if !(finite(max) && max > 0.0) {
                    return bad(format!("{what}: substeps.max must be above 0"));
                }
            }
            if let Some(min) = sub.min {
                if !(finite(min) && min > 0.0) {
                    return bad(format!("{what}: substeps.min must be above 0"));
                }
            }
            let max = sub.max.unwrap_or(c.steps.dt);
            if let Some(min) = sub.min {
                if min > max {
                    return bad(format!(
                        "{what}: substeps.min ({min}) cannot exceed substeps.max ({max})"
                    ));
                }
            }
        }
        if let Some(d) = &c.damping {
            if c.kind == HistoryType::Modal && d.rayleigh.is_some() {
                if d.rayleigh
                    .as_ref()
                    .is_some_and(|r| r.period_ratios.is_some() || r.mode.is_some())
                {
                    return bad(format!(
                        "{what}: damping.rayleigh.period_ratios is for a direct history, not for a modal history"
                    ));
                }
                return bad(format!(
                    "{what}: damping rayleigh is not for a modal history (by mode: \"modal\")"
                ));
            }
            if let Some(name) = d.other.keys().next() {
                return bad(format!(
                    "{what}: damping {name} is not for a {} history{}",
                    if c.kind == HistoryType::Modal {
                        "modal"
                    } else {
                        "direct"
                    },
                    if c.kind == HistoryType::Modal {
                        " (by mode: \"modal\")"
                    } else {
                        ""
                    }
                ));
            }
            if let Some(r) = &d.rayleigh {
                check_rayleigh_damping(r, c, &what)?;
            }
            if let Some(m) = &d.modal {
                check_modal_damping(m, c.kind, &what)?;
            }
        }
        if let Some(o) = &c.output {
            if c.kind == HistoryType::Modal && (o.envelopes.is_some() || o.histories.is_some()) {
                return bad(format!(
                    "{what}: output envelopes and histories are for a history by direct integration, not for a modal history"
                ));
            }
            if o.histories.is_some() {
                return bad(format!("{what}: output.histories is not supported"));
            }
            if let Some(envs) = &o.envelopes {
                for env in envs {
                    if !matches!(
                        env.as_str(),
                        "primary" | "frames" | "shells" | "stories" | "piers" | "components"
                    ) {
                        return bad(format!("{what}: unknown output envelope {env}"));
                    }
                }
            }
            if let Some(s) = &o.snapshots {
                if let Some(m) = s
                    .at_peak_of
                    .iter()
                    .find(|m| !self.monitors.iter().any(|x| &x.id == *m))
                {
                    return bad(format!("{what}: snapshots: unknown monitor {m}"));
                }
                if c.kind == HistoryType::Modal {
                    if let Some(m) = s.at_peak_of.iter().find(|m| {
                        self.monitors
                            .iter()
                            .find(|x| &x.id == *m)
                            .is_some_and(|x| x.is_kinematic())
                    }) {
                        return bad(format!(
                            "{what}: snapshots: monitor {m} is a joint velocity or acceleration monitor, which is only available on direct-integration history cases"
                        ));
                    }
                }
                if s.times.iter().any(|t| !(finite(*t) && *t >= 0.0)) {
                    return bad(format!("{what}: snapshot times must be 0 or more"));
                }
            }
        }
        Ok(())
    }
}

/// A direct history's settled solution-control fields: `factor`, `iterations`,
/// `line_search` and `on_no_balance`, on a nonlinear direct history only.
fn check_solution_control(c: &HistoryCase, what: &str) -> Result<(), Error> {
    if c.iterations
        .as_ref()
        .is_some_and(|it| it.constant.is_some() || it.other.contains_key("constant"))
    {
        return bad(format!("{what}: iterations.constant is for static cases. A history decides for itself when to make a new matrix"));
    }
    if !c.is_nonlinear() {
        for (present, name) in [
            (c.factor.is_some(), "factor"),
            (c.iterations.is_some(), "iterations"),
            (c.line_search.is_some(), "line_search"),
            (c.on_no_balance.is_some(), "on_no_balance"),
        ] {
            if present {
                return bad(format!(
                    "{what}: {name} requires a nonlinear direct history (nonlinear: true)"
                ));
            }
        }
        return Ok(());
    }
    if let Some(it) = &c.iterations {
        if let Some(problem) = it.malformed("iterations", true) {
            return bad(format!("{what}: {problem}"));
        }
    }
    if let Some(ls) = &c.line_search {
        if let Some((name, value)) = ls.other.iter().next() {
            match name.as_str() {
                "tolerance" if value == "off" => {
                    return bad(format!(
                        "{what}: line_search.tolerance cannot be \"off\": nonlinear direct histories always use the work line search (default 0.1)"
                    ))
                }
                "tolerance" => {
                    return bad(format!(
                        "{what}: line_search.tolerance must be a number in (0, 1)"
                    ))
                }
                "trials" => {
                    return bad(format!(
                        "{what}: line_search.trials must be a whole number of 1 or more"
                    ))
                }
                _ => return bad(format!("{what}: unknown field {name} in line_search")),
            }
        }
        if ls.trials.is_some_and(|n| n < 1) {
            return bad(format!("{what}: line_search.trials must be 1 or more"));
        }
        if ls
            .tolerance
            .is_some_and(|t| !(finite(t) && t > 0.0 && t < 1.0))
        {
            return bad(format!(
                "{what}: line_search.tolerance must be above 0 and below 1"
            ));
        }
    }
    if let Some(OnNoBalance::Carry(carry)) = &c.on_no_balance {
        if let Some(name) = carry.other.keys().next() {
            return bad(format!("{what}: unknown field {name} in on_no_balance"));
        }
        if !(finite(carry.limit) && carry.limit > 0.0) {
            return bad(format!("{what}: on_no_balance.limit must be above 0"));
        }
        if carry.in_a_row < 1 {
            return bad(format!("{what}: on_no_balance.in_a_row must be 1 or more"));
        }
    }
    Ok(())
}

/// A function's own fields: exactly one of `values`, `points` or `file` (a file's copy in `values` or `points`
/// as its columns say); the step where the values are at equal steps; points' times never going back.
pub(crate) fn check_function(f: &TimeFunction, what: &str) -> Result<(), Error> {
    let has_values = !f.values.is_empty();
    let has_points = !f.points.is_empty();
    // A sine wave: nothing else, and its numbers in range.
    if let Some(s) = &f.sine {
        if has_values
            || has_points
            || f.file.is_some()
            || f.dt.is_some()
            || f.skip != 0
            || f.columns.is_some()
            || f.count.is_some()
        {
            return bad(format!(
                "{what}: give one of values (at equal steps), points (time, value), a file or a sine wave"
            ));
        }
        if !(finite(s.period) && s.period > 0.0 && finite(s.cycles) && s.cycles > 0.0) {
            return bad(format!(
                "{what}: a sine wave's period and cycles are above 0"
            ));
        }
        if s.steps_per_cycle < 8 {
            return bad(format!("{what}: a sine wave has 8 steps per cycle or more"));
        }
        if !(finite(s.amplitude)
            && finite(s.phase)
            && finite(s.start)
            && finite(s.ramp_cycles)
            && s.ramp_cycles >= 0.0)
        {
            return bad(format!(
                "{what}: a sine wave's amplitude, phase and start are numbers and its ramp cycles 0 or more"
            ));
        }
        return Ok(());
    }
    let equal_steps = match &f.file {
        Some(path) => {
            if path.is_empty() || path.contains('\\') || path.starts_with('/') || path.contains(':')
            {
                return bad(format!(
                    "{what}: its file is a path relative to the model's folder, with forward slashes"
                ));
            }
            match f.columns {
                None => {
                    return bad(format!(
                        "{what}: a record file needs its columns: \"values\" or \"time-value\""
                    ))
                }
                Some(Columns::Values) if has_points => {
                    return bad(format!(
                        "{what}: a copy of values at equal steps is in values"
                    ))
                }
                Some(Columns::TimeValue) if has_values => {
                    return bad(format!("{what}: a copy of time-value pairs is in points"))
                }
                Some(c) => c == Columns::Values,
            }
        }
        None => {
            if f.skip != 0 || f.columns.is_some() || f.count.is_some() {
                return bad(format!(
                    "{what}: skip, columns and count are for a record file"
                ));
            }
            match (has_values, has_points) {
                (true, false) => true,
                (false, true) => false,
                _ => {
                    return bad(format!(
                    "{what}: give one of values (at equal steps), points (time, value), a file or a sine wave"
                ))
                }
            }
        }
    };
    match (equal_steps, f.dt) {
        (true, Some(dt)) if finite(dt) && dt > 0.0 => {}
        (true, _) => return bad(format!("{what}: values at equal steps need dt above 0")),
        (false, Some(_)) => return bad(format!("{what}: dt is for values at equal steps")),
        (false, None) => {}
    }
    if f.values.iter().any(|v| !v.is_finite()) || f.points.iter().flatten().any(|v| !v.is_finite())
    {
        return bad(format!("{what}: its values must be numbers"));
    }
    if f.points.windows(2).any(|w| w[1][0] < w[0][0]) {
        return bad(format!(
            "{what}: the times of its points never go back (a jump: two points at one time)"
        ));
    }
    if f.count == Some(0) {
        return bad(format!("{what}: count must be 1 or more"));
    }
    Ok(())
}

/// Damping by mode: exactly one form, ratios 0 or more, the tables' periods or frequencies above 0 and
/// increasing, the overrides' modes from 1, and optional `max_frequency` (Hz > 0, direct histories only).
fn check_modal_damping(m: &ModalDamping, kind: HistoryType, what: &str) -> Result<(), Error> {
    if let Some(cap) = m.max_frequency {
        if kind == HistoryType::Modal {
            return bad(format!("{what}: max_frequency: direct histories only"));
        }
        if !(finite(cap) && cap > 0.0) {
            return bad(format!(
                "{what}: damping.modal.max_frequency must be finite and above 0"
            ));
        }
    }
    let forms = usize::from(m.ratio.is_some())
        + usize::from(!m.by_period.is_empty())
        + usize::from(!m.by_frequency.is_empty())
        + usize::from(m.proportional.is_some());
    if forms != 1 {
        return bad(format!(
            "{what}: modal damping is exactly one of ratio, by_period, by_frequency or proportional"
        ));
    }
    let ratio_ok = |r: f64| finite(r) && r >= 0.0;
    if m.ratio.is_some_and(|r| !ratio_ok(r)) {
        return bad(format!("{what}: damping ratios are 0 or more"));
    }
    for table in [&m.by_period, &m.by_frequency] {
        if table
            .iter()
            .any(|p| !(finite(p[0]) && p[0] > 0.0 && ratio_ok(p[1])))
            || table.windows(2).any(|w| w[1][0] <= w[0][0])
        {
            return bad(format!(
                "{what}: a damping table has periods or frequencies above 0, increasing, and ratios 0 or more"
            ));
        }
    }
    if let Some(p) = &m.proportional {
        check_proportional(p, what)?;
    }
    if m.overrides
        .iter()
        .any(|o| o.mode == 0 || !ratio_ok(o.ratio))
    {
        return bad(format!(
            "{what}: a damping override names a mode from 1 and a ratio of 0 or more"
        ));
    }
    Ok(())
}

/// Checks Rayleigh damping on a direct history: either `period_ratios` (with `ratios`, optional `mode >= 1`,
/// and required `modal` case) or standard [`check_proportional`].
fn check_rayleigh_damping(r: &RayleighDamping, c: &HistoryCase, what: &str) -> Result<(), Error> {
    if let Some([r1, r2]) = r.period_ratios {
        let p = &r.proportional;
        if p.periods.is_some()
            || p.frequencies.is_some()
            || p.mass.is_some()
            || p.stiffness.is_some()
        {
            return bad(format!(
                "{what}: damping.rayleigh.period_ratios cannot be combined with periods, frequencies, mass or stiffness"
            ));
        }
        let Some([z1, z2]) = p.ratios else {
            return bad(format!(
                "{what}: damping.rayleigh.period_ratios requires ratios"
            ));
        };
        if !(finite(r1) && finite(r2) && r1 > 0.0 && r2 > 0.0 && r1 != r2) {
            return bad(format!(
                "{what}: damping.rayleigh.period_ratios needs two distinct finite values above 0"
            ));
        }
        if !(finite(z1) && z1 >= 0.0 && finite(z2) && z2 >= 0.0) {
            return bad(format!(
                "{what}: damping.rayleigh.ratios must be finite and 0 or more"
            ));
        }
        if r.mode == Some(0) {
            return bad(format!("{what}: damping.rayleigh.mode must be 1 or more"));
        }
        if c.modal.is_none() {
            return bad(format!(
                "{what}: damping.rayleigh.period_ratios requires modal to name a modal case"
            ));
        }
        return Ok(());
    }
    if r.mode.is_some() {
        return bad(format!(
            "{what}: damping.rayleigh.mode requires period_ratios"
        ));
    }
    check_proportional(&r.proportional, what)
}

/// Checks proportional (Rayleigh) damping: mass and stiffness directly (0 or more), or two ratios (0 or more) at
/// two distinct positive periods or frequencies.
fn check_proportional(p: &Proportional, what: &str) -> Result<(), Error> {
    let ratio_ok = |r: f64| finite(r) && r >= 0.0;
    let direct = p.mass.is_some() || p.stiffness.is_some();
    let fitted = p.ratios.is_some() || p.periods.is_some() || p.frequencies.is_some();
    let ok = match (direct, fitted) {
        (true, false) => [p.mass, p.stiffness]
            .into_iter()
            .flatten()
            .all(|c| finite(c) && c >= 0.0),
        (false, true) => {
            let at = match (p.periods, p.frequencies) {
                (Some(a), None) | (None, Some(a)) => Some(a),
                _ => None,
            };
            matches!((at, p.ratios), (Some([a, b]), Some([r, s]))
                if finite(a) && finite(b) && a > 0.0 && b > 0.0 && a != b && ratio_ok(r) && ratio_ok(s))
        }
        _ => false,
    };
    if !ok {
        return bad(format!(
            "{what}: proportional damping is mass and stiffness (0 or more), or two ratios at two periods or two frequencies"
        ));
    }
    Ok(())
}
