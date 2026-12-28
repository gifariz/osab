use std::collections::{HashMap, HashSet};

use osab_solver::model::Geometry;
use osab_solver::{Id, Model};

use crate::Report;

use crate::rules::{
    DEPENDENCY_CYCLE, DEPENDENCY_MISSING, DEPENDENCY_TYPE, GEOMETRY_LARGE_DISPLACEMENT,
    GEOMETRY_UNUSED, NONLINEAR_STEPS,
};

/// Reports explicit settings that differ from the nonlinear static defaults.
pub(crate) fn nonlinear_settings(
    report: &mut Report,
    case: &str,
    limits: [(&str, Option<&str>, f64); 5],
    scheme: Option<(&str, &str)>,
) {
    let changes: Vec<_> = limits
        .into_iter()
        .filter_map(|(key, value, default)| {
            let value = value?;
            (value.parse::<f64>().ok() != Some(default)).then_some((key, value))
        })
        .chain(scheme)
        .map(|(key, value)| format!("{key} {value}"))
        .collect();
    if !changes.is_empty() {
        report.drop(
            "case.nonlinear.solver-settings",
            "nondefault nonlinear solution settings",
            "the case uses OSAB's nonlinear solution settings",
            Some(case),
        );
        report.note(format!("case {case}: {} not carried", changes.join(", ")));
    }
}

/// Put the marked default first and omit a single source when it matches the model defaults.
pub(crate) fn finish_mass_sources(model: &mut Model, default: usize) {
    if !model.mass_sources.is_empty() {
        model.mass_sources[..=default].rotate_right(1);
    }
    model.tidy_case_set();
    if model.mass_source.as_ref().is_some_and(|ms| {
        ms.elements
            && ms.joint_masses
            && ms.loads.is_empty()
            && ms.lateral_only
            && ms.lump_at_stories
    }) {
        model.mass_source = None;
    }
}

/// Maps a known P-Delta or large-displacement option, with one report entry for any omitted part.
pub(crate) fn p_delta_geometry(
    report: &mut Report,
    case: &str,
    large_displacements: bool,
    nonlinear: bool,
    allow_large: bool,
) -> Geometry {
    if !nonlinear {
        let (rule, effect) = GEOMETRY_UNUSED;
        report.drop(rule, "case geometric nonlinearity", effect, Some(case));
        return Geometry::None;
    }
    if large_displacements {
        if allow_large {
            return Geometry::Large;
        }
        let (rule, effect) = GEOMETRY_LARGE_DISPLACEMENT;
        report.drop(rule, "case large displacements", effect, Some(case));
    }
    Geometry::PDelta
}

/// Downgrades large-displacement static cases that the solver cannot run as `Geometry::Large`
/// back to `Geometry::PDelta` with a report entry and reason.
pub(crate) fn finish_large_cases(model: &mut Model, report: &mut Report) {
    if !model.load_cases.iter().any(|c| {
        c.nonlinear
            .as_ref()
            .is_some_and(|n| n.geometry == Geometry::Large)
    }) {
        return;
    }

    let mut dependents: HashMap<Id, Vec<String>> = HashMap::new();
    for c in &model.load_cases {
        if let Some(id) = c.nonlinear.as_ref().and_then(|n| n.continue_from.as_ref()) {
            dependents
                .entry(id.clone())
                .or_default()
                .push(format!("load case {} continues from it", c.id));
        }
        if let Some(id) = c.stiffness_from.as_ref() {
            dependents
                .entry(id.clone())
                .or_default()
                .push(format!("load case {} uses its stiffness", c.id));
        }
    }
    for mc in model.modal_cases() {
        if let Some(id) = mc.stiffness_from.as_ref() {
            dependents
                .entry(id.clone())
                .or_default()
                .push(format!("modal case {} uses its stiffness", mc.id));
        }
    }
    for bc in &model.buckling_cases {
        if let Some(id) = bc.stiffness_from.as_ref() {
            dependents
                .entry(id.clone())
                .or_default()
                .push(format!("buckling case {} uses its stiffness", bc.id));
        }
    }
    for hc in &model.history_cases {
        if let Some(id) = hc.continue_from.as_ref() {
            dependents
                .entry(id.clone())
                .or_default()
                .push(format!("history case {} continues from it", hc.id));
        }
    }

    let (rule, effect) = GEOMETRY_LARGE_DISPLACEMENT;
    let mut downgraded: Vec<(String, String)> = Vec::new();
    for c in &mut model.load_cases {
        let Some(n) = c.nonlinear.as_mut() else {
            continue;
        };
        if n.geometry != Geometry::Large {
            continue;
        }
        let mut reasons = Vec::new();
        if let Some(prev) = &n.continue_from {
            reasons.push(format!("continues from {prev}"));
        }
        if let Some(deps) = dependents.get(&c.id) {
            reasons.extend(deps.iter().cloned());
        }
        if !reasons.is_empty() {
            n.geometry = Geometry::PDelta;
            downgraded.push((c.id.0.clone(), reasons.join("; ")));
        }
    }

    // Ask the solver for each remaining large-displacement case alone with the model's hinges,
    // fiber walls, and P-Delta settings, rather than duplicating its refusal list here.
    if model.load_cases.iter().any(|c| {
        c.nonlinear
            .as_ref()
            .is_some_and(|n| n.geometry == Geometry::Large)
    }) {
        let mut base = super::on_cracked::probe_of(model, Vec::new());
        base.modal_cases = model.modal_cases().to_vec();
        for c in &mut base.modal_cases {
            c.stiffness_from = None;
        }
        if let Ok(resolved) = osab_mesh::section::resolve(&base) {
            let base = resolved.into_owned();
            for c in &mut model.load_cases {
                let is_large = c
                    .nonlinear
                    .as_ref()
                    .is_some_and(|n| n.geometry == Geometry::Large);
                if !is_large {
                    continue;
                }
                let mut probe = base.clone();
                probe.load_cases.push(c.clone());
                probe.version = Some(probe.format_needed());
                if let Err(err) = probe.validate() {
                    if let Some(n) = probe.load_cases[0].nonlinear.as_mut() {
                        n.geometry = Geometry::PDelta;
                    }
                    probe.version = Some(probe.format_needed());
                    if probe.validate().is_ok() {
                        if let Some(n) = c.nonlinear.as_mut() {
                            n.geometry = Geometry::PDelta;
                        }
                        let msg = err.to_string();
                        let prefix = format!("load case {}: ", c.id);
                        let reason = msg.strip_prefix(&prefix).unwrap_or(&msg).to_string();
                        downgraded.push((c.id.0.clone(), reason));
                    }
                }
            }
        }
    }

    if !downgraded.is_empty() {
        let same_reason = downgraded.iter().all(|(_, r)| r == &downgraded[0].1);
        let summary = if same_reason {
            downgraded[0].1.clone()
        } else {
            downgraded
                .iter()
                .map(|(id, r)| format!("{id} ({r})"))
                .collect::<Vec<_>>()
                .join("; ")
        };
        let full_effect = format!("{effect}: {summary}");
        for (id, why) in &downgraded {
            report.drop(rule, "case large displacements", &full_effect, Some(id));
            report.note(format!(
                "case {id}: large displacements run as P-Delta ({why})"
            ));
        }
    }

    let large_count = model
        .load_cases
        .iter()
        .filter(|c| {
            c.nonlinear
                .as_ref()
                .is_some_and(|n| n.geometry == Geometry::Large)
        })
        .count();
    if large_count > 0 && !model.areas.is_empty() {
        report.warn(
            "case.geometry.large-displacement.areas",
            "large displacements",
            "the frames take them, areas keep P-Delta",
            large_count,
        );
    }
}

#[derive(Clone, Copy)]
enum State {
    New,
    Visiting,
    Kept,
    Dropped,
}

/// Emit each requested case after its predecessor. Follow one dependency chain at a time, so
/// unrelated cases retain their file order and long chains do not grow the call stack.
pub(crate) fn order_static_cases(model: &mut Model, report: &mut Report) {
    if !model
        .load_cases
        .iter()
        .any(|c| c.nonlinear.is_some() || c.stiffness_from.is_some())
    {
        return;
    }
    let cases = std::mem::take(&mut model.load_cases);
    let names: HashMap<_, _> = cases.iter().enumerate().map(|(i, c)| (&c.id, i)).collect();
    let multistep: HashSet<_> = model
        .load_patterns
        .iter()
        .filter(|p| p.steps() > 1)
        .map(|p| &p.id)
        .collect();
    let mut states = vec![State::New; cases.len()];
    let mut order = Vec::with_capacity(cases.len());
    let mut path: Vec<usize> = Vec::new();
    for start in 0..cases.len() {
        let mut i = start;
        let keep = loop {
            let c = &cases[i];
            match states[i] {
                State::Kept => break true,
                State::Dropped => break false,
                State::Visiting => {
                    let cycle = path
                        .iter()
                        .position(|&member| member == i)
                        .expect("visiting case is on the path");
                    for member in path.drain(cycle..) {
                        states[member] = State::Dropped;
                        let (rule, effect) = DEPENDENCY_CYCLE;
                        report.drop(
                            rule,
                            "nonlinear static case dependencies",
                            effect,
                            Some(&cases[member].id.0),
                        );
                    }
                    break false;
                }
                State::New => {}
            }
            let nonlinear = c.nonlinear.as_ref();
            if let Some(load) =
                nonlinear.and_then(|_| c.loads.iter().find(|l| multistep.contains(&l.pattern)))
            {
                let (rule, effect) = NONLINEAR_STEPS;
                report.drop(
                    rule,
                    "nonlinear static cases with multi-step loads",
                    effect,
                    Some(&c.id.0),
                );
                report.note(format!(
                    "case {} applies the multi-step load pattern {}",
                    c.id, load.pattern
                ));
                states[i] = State::Dropped;
                break false;
            }
            let dependency = nonlinear
                .and_then(|n| n.continue_from.as_ref())
                .or(c.stiffness_from.as_ref());
            let Some(dependency) = dependency else {
                states[i] = State::Kept;
                order.push(i);
                break true;
            };
            let problem = match names.get(dependency).copied() {
                Some(next) if cases[next].nonlinear.is_some() => {
                    states[i] = State::Visiting;
                    path.push(i);
                    i = next;
                    continue;
                }
                // A cracked case gives its stiffness from any place in the list.
                Some(next)
                    if cases[next].cracked.is_some()
                        && nonlinear.is_none()
                        && c.cracked.is_none() =>
                {
                    states[i] = State::Kept;
                    order.push(i);
                    break true;
                }
                Some(_) => DEPENDENCY_TYPE,
                None => DEPENDENCY_MISSING,
            };
            drop_dependency(report, &c.id, dependency, problem);
            states[i] = State::Dropped;
            break false;
        };
        for member in path.drain(..).rev() {
            if keep {
                states[member] = State::Kept;
                order.push(member);
            } else {
                let c = &cases[member];
                let dependency = c
                    .nonlinear
                    .as_ref()
                    .and_then(|n| n.continue_from.as_ref())
                    .or(c.stiffness_from.as_ref())
                    .expect("case on a dependency path");
                drop_dependency(report, &c.id, dependency, DEPENDENCY_MISSING);
                states[member] = State::Dropped;
            }
        }
    }
    let mut cases: Vec<_> = cases.into_iter().map(Some).collect();
    model.load_cases = order
        .into_iter()
        .map(|i| cases[i].take().expect("a case is emitted once"))
        .collect();
}

fn drop_dependency(report: &mut Report, case: &Id, dependency: &Id, (rule, effect): (&str, &str)) {
    report.drop(
        rule,
        "static case initial conditions",
        effect,
        Some(&case.0),
    );
    if dependency.0.is_empty() {
        report.note(format!("case {case} has no named initial case"));
    } else {
        report.note(format!("case {case} names initial case {dependency}"));
    }
}
