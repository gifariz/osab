//! Time function, modal history and buckling records in keyword text models.

use std::collections::HashSet;

use osab_solver::model::cases::Geometry;
use osab_solver::model::history::{
    FactorPolicy, FirstValue, HingeDamping, HistoryStart, HistoryType, Integration, ModalDamping,
    Proportional,
};
use osab_solver::spectrum::Accel;
use osab_solver::Model;

use super::writes::initial_condition;
use super::{number, text, word, Out, Token};
use crate::report::Report;
use crate::text::format_number;

/// TIMEVAL holds explicit times. A record file's inline copy can use the same representation.
pub(super) fn prepare_functions(m: &mut Model, report: &mut Report) {
    m.time_functions.retain_mut(|f| {
        if m.spectrum_functions.iter().any(|s| s.id == f.id) {
            report.not_written("time_functions", "a spectrum function has the same name", 1);
            return false;
        }
        // A sine wave: written as its samples (the text's user function of explicit times).
        if let Some(sine) = f.sine.take() {
            f.points = sine.points();
            report.note(format!(
                "time function {}: a sine wave, written as its {} samples",
                f.id,
                f.points.len()
            ));
        }
        if f.file.take().is_some() {
            report.not_written(
                "time_functions[].file",
                "no file-backed time function layout was verified for this text",
                1,
            );
            f.skip = 0;
            f.columns = None;
            f.count = None;
        }
        if let Some(dt) = f.dt.take() {
            f.points = std::mem::take(&mut f.values)
                .into_iter()
                .enumerate()
                .map(|(i, value)| [i as f64 * dt, value])
                .collect();
        }
        if f.points.is_empty() {
            report.not_written("time_functions", "there are no inline samples to write", 1);
            return false;
        }
        true
    });
}

pub(super) fn functions(out: &mut Out) {
    for f in &out.m.time_functions {
        let name = out.quoted(&f.id.0);
        out.record(
            "FUNCTION",
            vec![
                name.clone(),
                word("FUNCTYPE"),
                text("HISTORY"),
                word("HISTTYPE"),
                text("USER"),
            ],
        );
        for batch in f.points.chunks(8) {
            let values: Vec<_> = batch.iter().flatten().map(|&v| format_number(v)).collect();
            out.record(
                "FUNCTION",
                vec![name.clone(), word("TIMEVAL"), text(&values.join("  "))],
            );
        }
    }
    if !out.m.time_functions.is_empty() {
        out.report
            .count("time functions", out.m.time_functions.len());
    }
}

pub(super) fn prepare_cases(m: &mut Model, report: &mut Report) {
    let modal = m
        .modal_cases()
        .iter()
        .map(|c| c.id.clone())
        .collect::<Vec<_>>();
    let patterns: HashSet<_> = m.load_patterns.iter().map(|p| &p.id).collect();
    let functions: HashSet<_> = m.time_functions.iter().map(|f| &f.id).collect();
    let nl_static: HashSet<_> = m
        .load_cases
        .iter()
        .filter(|c| c.nonlinear.is_some())
        .map(|c| c.id.clone())
        .collect();
    let mass_sources: HashSet<_> = m
        .mass_sources()
        .iter()
        .filter_map(|ms| ms.id.clone())
        .collect();
    let has_frame_hinges = m.frames.iter().any(|f| !f.hinges.is_empty());
    let mut nl_direct = HashSet::new();
    m.history_cases.retain_mut(|c| {
        let is_direct = c.kind == HistoryType::Direct;
        let needs_modal = !is_direct || c.damping.as_ref().is_some_and(|d| d.modal.is_some());
        if needs_modal && c.modal.is_none() {
            c.modal = modal.first().cloned();
        }
        let reason = if !c.other.is_empty() {
            "unknown history case fields have no verified text layout"
        } else if !is_direct
            && (c.continue_from.is_some() || c.integration.is_some() || c.geometry.is_some())
        {
            "modal history cases do not carry continuation or direct-integration fields"
        } else if is_direct
            && c.continue_from
                .as_ref()
                .is_some_and(|id| !nl_static.contains(id) && !nl_direct.contains(id))
        {
            "the nonlinear static or direct history case it continues from was left out"
        } else if needs_modal && c.modal.as_ref().is_none_or(|id| !modal.contains(id)) {
            "the modal case was left out"
        } else if c.loads.iter().any(|l| l.motion.is_some()) {
            "paired ground motions have no verified text layout"
        } else if c
            .loads
            .iter()
            .any(|l| l.function.as_ref().is_none_or(|id| !functions.contains(id)))
        {
            "a time function was left out"
        } else if c.loads.is_empty()
            || c.loads
                .iter()
                .any(|l| l.pattern.as_ref().is_some_and(|id| !patterns.contains(id)))
        {
            "a history case needs loads on written patterns or ground accelerations"
        } else {
            if let Some(ms) = &c.mass_source {
                if !mass_sources.contains(ms) || mass_sources.len() <= 1 {
                    if !mass_sources.contains(ms) {
                        report.not_written(
                            "history_cases[].mass_source",
                            "the mass source was left out",
                            1,
                        );
                    }
                    c.mass_source = None;
                }
            }
            if let Some(damping) = &mut c.damping {
                if !damping.other.is_empty() {
                    report.not_written(
                        "history_cases[].damping",
                        "unknown damping fields have no verified text layout",
                        1,
                    );
                    damping.other.clear();
                }
                if let Some(r) = &mut damping.rayleigh {
                    if r.fibers.take().is_some() {
                        report.not_written(
                            "history_cases[].damping.rayleigh.fibers",
                            "OSAB-only fiber damping option: the text has no key for it",
                            1,
                        );
                    }
                    if is_direct
                        && has_frame_hinges
                        && HingeDamping::is_undamped(&r.hinges)
                        && osab_solver::damping::has_stiffness_part(r)
                    {
                        report.not_written(
                            &format!("history case {} (undamped frame hinges)", c.id),
                            "the text has no way to leave frame hinges out of Rayleigh damping",
                            1,
                        );
                    }
                    r.hinges = None;
                }
            }
            if c.output.take().is_some() {
                report.not_written(
                    "history_cases[].output",
                    "history snapshot and output selections have no verified text layout",
                    1,
                );
            }
            if c.on_no_balance.take().is_some() {
                report.not_written(
                    "history_cases[].on_no_balance",
                    "OSAB-only non-convergence carry policy has no text key",
                    1,
                );
            }
            // Taking the first values as balanced is what the text means: only the other choice is lost.
            if c.first_value.take() == Some(FirstValue::Applied) {
                report.not_written(
                    "history_cases[].first_value",
                    "applying a continued history's first function values has no text key",
                    1,
                );
            }
            if c.factor == Some(FactorPolicy::Exact) {
                c.factor = None;
            }
            if let Some(it) = &mut c.iterations {
                if it.stall.take().is_some() {
                    report.not_written(
                        "history_cases[].iterations.stall",
                        "OSAB-only stall iteration count has no text key",
                        1,
                    );
                }
            }
            if !is_direct && c.nonlinear == Some(false) {
                c.nonlinear = None;
            }
            if is_direct && c.nonlinear == Some(true) {
                nl_direct.insert(c.id.clone());
            }
            return true;
        };
        report.not_written(&format!("history case {}", c.id), reason, 1);
        false
    });
    m.buckling_cases.retain(|c| {
        let reason = if c.loads.is_empty() || c.loads.iter().any(|l| !patterns.contains(&l.pattern))
        {
            "the buckling case needs written load patterns"
        } else if c.stiffness_from.as_ref().is_some_and(|id| {
            !m.load_cases
                .iter()
                .any(|s| &s.id == id && (s.nonlinear.is_some() || s.cracked.is_some()))
        }) {
            "the case it starts from was left out"
        } else {
            return true;
        };
        report.not_written(&format!("buckling case {}", c.id), reason, 1);
        false
    });
}

pub(super) fn cases(out: &mut Out) {
    for c in &out.m.history_cases {
        let n = out.quoted(&c.id.0);
        if c.kind == HistoryType::Direct {
            let ty = if c.nonlinear == Some(true) {
                "Nonlinear Direct Integration History"
            } else {
                "Linear Direct Integration History"
            };
            let init = c.continue_from.as_ref().map_or("NONE", |id| id.0.as_str());
            let mut head = vec![
                n.clone(),
                word("TYPE"),
                text(ty),
                word("INITCOND"),
                out.quoted(init),
            ];
            if let Some(ms) = &c.mass_source {
                head.extend([word("MASSSOURCE"), out.quoted(&ms.0)]);
            }
            if let Some(modal) = &c.modal {
                head.extend([word("MODALCASE"), out.quoted(&modal.0)]);
            }
            if let Some(geom) = c.geometry {
                let g = match geom {
                    Geometry::None => "None",
                    Geometry::PDelta => "PDelta",
                    Geometry::Large => "LargeDispl",
                };
                head.extend([word("NLGEOMTYPE"), text(g)]);
            }
            out.record("LOADCASE", head);
        } else {
            let modal = out.quoted(&c.modal.as_ref().expect("prepared modal case").0);
            let mut head = vec![
                n.clone(),
                word("TYPE"),
                text(if c.nonlinear == Some(true) {
                    "Nonlinear Modal History (FNA)"
                } else {
                    "Linear Modal History"
                }),
            ];
            if c.nonlinear == Some(true) {
                head.extend([word("INITCOND"), text("NONE")]);
            }
            head.extend([word("MODALCASE"), modal]);
            out.record("LOADCASE", head);
        }
        for l in &c.loads {
            let (key, target) = match (&l.dir, &l.pattern) {
                (Some(dir), _) => (
                    "ACCEL",
                    text(match dir {
                        Accel::X => "U1",
                        Accel::Y => "U2",
                        Accel::Z => "U3",
                    }),
                ),
                (None, Some(pattern)) => ("LOADPAT", out.quoted(&pattern.0)),
                (None, None) => continue,
            };
            let f = out.quoted(&l.function.as_ref().expect("prepared time function").0);
            let mut r = vec![
                n.clone(),
                word(key),
                target,
                word("FUNC"),
                f,
                word("SF"),
                number(l.scale),
            ];
            if l.time_factor != 1.0 {
                r.extend([word("TIMEFACT"), number(l.time_factor)]);
            }
            if l.arrival != 0.0 {
                r.extend([word("ARRIVALTIME"), number(l.arrival)]);
            }
            if l.angle != 0.0 {
                r.extend([word("ANGLE"), number(l.angle)]);
            }
            out.record("LOADCASE", r);
        }
        let mut grid = vec![n.clone()];
        if c.start == HistoryStart::Periodic {
            grid.extend([word("MOTIONTYPE"), text("Periodic")]);
        }
        grid.extend([
            word("NUMBEROUTPUTSTEPS"),
            Token::Number(c.steps.count.to_string()),
            word("OUTPUTSTEPSIZE"),
            number(c.steps.dt),
        ]);
        out.record("LOADCASE", grid);
        if c.kind == HistoryType::Direct {
            if let Some(integ) = c.integration {
                let mut r = vec![n.clone(), word("TIMEINTTYPE")];
                match integ {
                    Integration::Newmark { gamma, beta } => {
                        r.push(text("Newmark"));
                        if let Some(g) = gamma {
                            r.extend([word("GAMMA"), number(g)]);
                        }
                        if let Some(b) = beta {
                            r.extend([word("BETA"), number(b)]);
                        }
                    }
                    Integration::Hht { alpha } => {
                        r.extend([text("HilberHughesTaylor"), word("ALPHA"), number(alpha)]);
                    }
                }
                out.record("LOADCASE", r);
            }
            if c.factor == Some(FactorPolicy::Kept)
                || c.iterations.as_ref().is_some_and(|it| it.newton.is_some())
                || c.line_search.is_some()
            {
                let mut r = vec![n.clone()];
                if c.factor == Some(FactorPolicy::Kept) {
                    r.extend([word("SOLUTIONSCHEME"), text("Iterative Only")]);
                }
                if let Some(nr) = c.iterations.as_ref().and_then(|it| it.newton) {
                    r.extend([word("MAXITERNR"), Token::Number(nr.to_string())]);
                }
                if let Some(ls) = &c.line_search {
                    r.extend([word("USELINESEARCH"), text("Yes")]);
                    if let Some(tr) = ls.trials {
                        r.extend([word("LINESEARCHMAXITER"), Token::Number(tr.to_string())]);
                    }
                    if let Some(tol) = ls.tolerance {
                        r.extend([word("LINESEARCHTOL"), number(tol)]);
                    }
                }
                out.record("LOADCASE", r);
            }
            if let Some(d) = c.damping.as_ref().and_then(|d| d.modal.as_ref()) {
                damping(out, &n, d);
            } else {
                out.record(
                    "LOADCASE",
                    vec![n.clone(), word("MODALDAMPTYPE"), text("None")],
                );
            }
            if let Some(r) = c.damping.as_ref().and_then(|d| d.rayleigh.as_ref()) {
                rayleigh(out, &n, r);
            }
        } else if let Some(d) = c.damping.as_ref().and_then(|d| d.modal.as_ref()) {
            damping(out, &n, d);
        }
        if c.substeps.is_some() || c.tolerance.is_some() {
            let mut r = vec![n.clone()];
            if let Some(sub) = &c.substeps {
                if let Some(max) = sub.max {
                    r.extend([word("MAXSUBSTEPSIZE"), number(max)]);
                }
                if let Some(min) = sub.min {
                    r.extend([word("MINSUBSTEPSIZE"), number(min)]);
                }
            }
            if let Some(tol) = c.tolerance {
                let key = if c.kind == HistoryType::Modal {
                    "FORCECONVTOL"
                } else {
                    "ITERCONVTOL"
                };
                r.extend([word(key), number(tol)]);
            }
            out.record("LOADCASE", r);
        }
    }
    for c in &out.m.buckling_cases {
        let n = out.quoted(&c.id.0);
        let init = out.quoted(initial_condition(
            c.stiffness_from.as_ref(),
            c.stiffness.is_model(),
        ));
        out.record(
            "LOADCASE",
            vec![
                n.clone(),
                word("TYPE"),
                text("Buckling"),
                word("INITCOND"),
                init,
            ],
        );
        for l in &c.loads {
            let p = out.quoted(&l.pattern.0);
            out.record(
                "LOADCASE",
                vec![n.clone(), word("LOADPAT"), p, word("SF"), number(l.scale)],
            );
        }
        out.record(
            "LOADCASE",
            vec![
                n,
                word("NUMBUCKLINGMODES"),
                Token::Number(c.modes.to_string()),
            ],
        );
    }
    for (kind, n) in [
        ("history cases", out.m.history_cases.len()),
        ("buckling cases", out.m.buckling_cases.len()),
    ] {
        if n > 0 {
            out.report.count(kind, n);
        }
    }
}

fn damping(out: &mut Out, n: &Token, d: &ModalDamping) {
    if let Some(ratio) = d.ratio {
        out.record(
            "LOADCASE",
            vec![
                n.clone(),
                word("MODALDAMPTYPE"),
                text("Constant"),
                word("CONSTDAMP"),
                number(ratio),
            ],
        );
    }
    for (kind, key, table) in [
        ("InterpolatedPeriod", "INTERPOLATEDPERIOD", &d.by_period),
        (
            "InterpolatedFrequency",
            "INTERPOLATEDFREQUENCY",
            &d.by_frequency,
        ),
    ] {
        if !table.is_empty() {
            out.record(
                "LOADCASE",
                vec![n.clone(), word("MODALDAMPTYPE"), text(kind)],
            );
        }
        for &[at, ratio] in table {
            out.record(
                "LOADCASE",
                vec![
                    n.clone(),
                    word(key),
                    number(at),
                    word("INTERPOLATEDDAMPING"),
                    number(ratio),
                ],
            );
        }
    }
    if let Some(p) = &d.proportional {
        proportional(out, n, p);
    }
    for o in &d.overrides {
        out.record(
            "LOADCASE",
            vec![
                n.clone(),
                word("MODALOVERRIDEMODE"),
                Token::Number(o.mode.to_string()),
                word("MODALOVERRIDEDAMPING"),
                number(o.ratio),
            ],
        );
    }
    if let Some(freq) = d.max_frequency {
        out.record(
            "LOADCASE",
            vec![
                n.clone(),
                word("CONSIDERMAXMODALFREQ"),
                text("Yes"),
                word("MAXCONSIDEREDMODALFREQ"),
                number(freq),
            ],
        );
    }
}

fn proportional(out: &mut Out, n: &Token, p: &Proportional) {
    let mut r = vec![n.clone(), word("MODALDAMPTYPE")];
    if let (Some([a, b]), Some([r1, r2])) = (p.periods.or(p.frequencies), p.ratios) {
        let (kind, k1, k2) = if p.periods.is_some() {
            ("ProportionalPeriod", "T1", "T2")
        } else {
            ("ProportionalFrequency", "F1", "F2")
        };
        r.extend([
            text(kind),
            word(k1),
            number(a),
            word("DAMP1"),
            number(r1),
            word(k2),
            number(b),
            word("DAMP2"),
            number(r2),
        ]);
    } else {
        r.push(text("ProportionalDirect"));
        for (key, value) in [("MASSCOEFF", p.mass), ("STIFFCOEFF", p.stiffness)] {
            if let Some(v) = value {
                r.extend([word(key), number(v)]);
            }
        }
    }
    out.record("LOADCASE", r);
}

fn rayleigh(out: &mut Out, n: &Token, ray: &osab_solver::model::history::RayleighDamping) {
    let mut r = vec![n.clone(), word("PRODAMPTYPE")];
    if let (Some([r1, r2]), Some([d1, d2])) = (ray.period_ratios, ray.proportional.ratios) {
        r.extend([
            text("Period"),
            word("SPECIFYBYRATIO"),
            text("Yes"),
            word("MODEFORRATIO"),
            Token::Number(ray.mode.unwrap_or(1).to_string()),
            word("T1"),
            number(r1),
            word("DAMP1"),
            number(d1),
            word("T2"),
            number(r2),
            word("DAMP2"),
            number(d2),
        ]);
        out.record("LOADCASE", r);
        return;
    }
    let p = &ray.proportional;
    if let (Some([a, b]), Some([r1, r2])) = (p.periods.or(p.frequencies), p.ratios) {
        let (kind, k1, k2) = if p.periods.is_some() {
            ("Period", "T1", "T2")
        } else {
            ("Frequency", "F1", "F2")
        };
        r.extend([
            text(kind),
            word(k1),
            number(a),
            word("DAMP1"),
            number(r1),
            word(k2),
            number(b),
            word("DAMP2"),
            number(r2),
        ]);
    } else {
        r.push(text("Direct"));
        for (key, value) in [("MASSCOEFF", p.mass), ("STIFFCOEFF", p.stiffness)] {
            if let Some(v) = value {
                r.extend([word(key), number(v)]);
            }
        }
    }
    out.record("LOADCASE", r);
}
