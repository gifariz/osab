//! Time functions, modal histories and buckling cases in keyword text models.

use std::collections::HashSet;

use osab_solver::model::cases::{Geometry, Iterations};
use osab_solver::model::history::{
    BucklingCase, Columns, FactorPolicy, HistoryCase, HistoryDamping, HistoryLoad, HistoryStart,
    HistoryType, Integration, LineSearch, ModalDamping, ModeRatio, OutputSteps, Proportional,
    RayleighDamping, Substeps, TimeFunction,
};
use osab_solver::model::{CaseStiffness, PatternLoad};
use osab_solver::Id;

use super::cases::dynamic_accel;
use super::import::Ctx;
use crate::core::cases::p_delta_geometry;
use crate::rules::Rec;
use crate::units::{Dim, Units};
use crate::Report;

/// A user or file-backed history function. Inline `TIMEVAL` records populate `points`;
/// `FILE` references keep the function (and its history cases) with `file` metadata and report
/// that the external record file must be supplied beside the model.
pub(super) fn function(ctx: &mut Ctx, rec: &mut Rec, name: &str) -> bool {
    let has_file = rec.has("FILE");
    let func_type = rec.take_text("FUNCTYPE");
    let hist_type = rec.take_text("HISTTYPE");
    if func_type.is_some() || has_file {
        if let Some(kind) = hist_type {
            if kind != "USER" && kind != "FILE" {
                drop_function(
                    ctx,
                    rec,
                    "function.history.kind",
                    "only inline time-value or file records have a known layout",
                );
                return false;
            }
        } else if !has_file {
            drop_function(
                ctx,
                rec,
                "function.history.kind",
                "only inline time-value or file records have a known layout",
            );
            return false;
        }
        ctx.cases
            .time_functions
            .entry(name.to_string())
            .or_insert_with(|| {
                let i = ctx.model.time_functions.len();
                ctx.model.time_functions.push(TimeFunction {
                    id: Id(name.to_string()),
                    ..Default::default()
                });
                i
            });
    }
    let Some(&idx) = ctx.cases.time_functions.get(name) else {
        rec.take_all();
        return false;
    };
    let f = &mut ctx.model.time_functions[idx];
    if let Some(path) = rec.take_text("FILE") {
        let normalized = path.replace('\\', "/");
        f.file = Some(normalized.clone());
        let header = rec
            .take_number("HEADERLINES", &ctx.units, &mut ctx.report)
            .filter(|&v| v >= 0.0 && v.fract() == 0.0)
            .map(|v| v as usize)
            .unwrap_or(0);
        f.skip = header;
        let datatype = rec.take_text("DATATYPE");
        let is_values = datatype
            .is_some_and(|d| d.eq_ignore_ascii_case("VALUE") || d.eq_ignore_ascii_case("VALUES"));
        f.columns = Some(if is_values {
            Columns::Values
        } else {
            Columns::TimeValue
        });
        if let Some(dt) = rec
            .take_number("TIMEINT", &ctx.units, &mut ctx.report)
            .filter(|&v| v > 0.0)
        {
            f.dt = Some(dt);
        }
        let _ = rec.take_text("FORMAT");
        let _ = rec.take_number("PREFIXCHARS", &ctx.units, &mut ctx.report);
        let _ = rec.take_number("POINTSPERLINE", &ctx.units, &mut ctx.report);
        ctx.report.drop(
            super::rules::FUNCTION_HISTORY_FILE.0,
            &format!("time function {name} references external file \"{normalized}\""),
            "kept by path; supply the record file beside the model before running",
            Some(name),
        );
    }
    while let Some(s) = rec.take_text("TIMEVAL") {
        let numbers: Result<Vec<f64>, _> = s.split_whitespace().map(str::parse).collect();
        match numbers {
            Ok(n) if n.len() % 2 == 0 && n.iter().all(|v| v.is_finite()) => {
                f.points.extend_from_slice(n.as_chunks::<2>().0);
            }
            _ => {
                drop_function(
                    ctx,
                    rec,
                    "function.history.points",
                    "TIMEVAL needs pairs of finite numbers",
                );
                return false;
            }
        }
    }
    true
}

fn drop_function(ctx: &mut Ctx, rec: &mut Rec, rule: &str, why: &str) {
    ctx.report
        .drop(rule, "time function", why, rec.object.as_deref());
    rec.take_all();
}

pub(super) struct RawHistory {
    case: HistoryCase,
    damping_type: Option<String>,
    rayleigh_type: Option<String>,
    damping: ModalDamping,
    rayleigh: Option<Proportional>,
    rayleigh_by_ratio: bool,
    rayleigh_ratio_mode: Option<usize>,
    consider_max_modal_freq: bool,
    max_modal_freq: Option<f64>,
    max_iter_cs: Option<usize>,
    max_iter_nr: Option<usize>,
    use_line_search: Option<bool>,
    line_search_trials: Option<usize>,
    line_search_tol: Option<f64>,
    line_search_step_fact: Option<f64>,
    unread: bool,
}

impl RawHistory {
    pub(super) fn new(name: &str, kind: HistoryType, nonlinear: Option<bool>) -> Self {
        Self {
            case: HistoryCase {
                id: Id(name.to_string()),
                kind,
                nonlinear,
                method: None,
                continue_from: None,
                mass_source: None,
                modal: None,
                geometry: None,
                loads: Vec::new(),
                steps: OutputSteps {
                    count: 100,
                    dt: 0.1,
                },
                integration: None,
                substeps: None,
                tolerance: None,
                factor: None,
                iterations: None,
                line_search: None,
                on_no_balance: None,
                first_value: None,
                start: HistoryStart::Rest,
                damping: None,
                output: None,
                other: Default::default(),
            },
            damping_type: None,
            rayleigh_type: None,
            damping: ModalDamping::default(),
            rayleigh: None,
            rayleigh_by_ratio: false,
            rayleigh_ratio_mode: None,
            consider_max_modal_freq: false,
            max_modal_freq: None,
            max_iter_cs: None,
            max_iter_nr: None,
            use_line_search: None,
            line_search_trials: None,
            line_search_tol: None,
            line_search_step_fact: None,
            unread: false,
        }
    }
}

pub(super) fn history_case(ctx: &mut Ctx, rec: &mut Rec, i: usize) {
    let is_direct = ctx.cases.histories[i].case.kind == HistoryType::Direct;
    if is_direct {
        if let Some(initial) = rec.take_text("INITCOND") {
            if initial == "NONE" {
                ctx.cases.histories[i].case.continue_from = None;
            } else {
                ctx.cases.histories[i].case.continue_from = Some(Id(initial.to_string()));
            }
        }
        if let Some(ms) = rec.take_text("MASSSOURCE") {
            if ms != "Previous" {
                if !ctx.options.has_source(ms) {
                    rec.unknown_value("MASSSOURCE", ms, &mut ctx.report);
                } else if ctx.options.sources.len() > 1 {
                    ctx.cases.histories[i].case.mass_source = Some(Id(ms.to_string()));
                }
            }
        }
        if rec.has("NLGEOMTYPE") {
            let name = ctx.cases.histories[i].case.id.0.clone();
            match rec.choose("NLGEOMTYPE", &mut ctx.report) {
                Some(value @ ("PDelta" | "LargeDispl")) => {
                    ctx.cases.histories[i].case.geometry = Some(p_delta_geometry(
                        &mut ctx.report,
                        &name,
                        value == "LargeDispl",
                        true,
                        false,
                    ));
                }
                Some("None") => {
                    ctx.cases.histories[i].case.geometry = Some(Geometry::None);
                }
                _ => {}
            }
        }
    } else if let Some(initial) = rec.take_text("INITCOND").filter(|v| *v != "NONE") {
        ctx.report.drop(
            "case.history.initial",
            "modal history starting from a specified stiffness or case",
            "the model's history cases only have rest and periodic starts",
            Some(&ctx.cases.histories[i].case.id.0),
        );
        ctx.report.note(format!(
            "history case {}: INITCOND {initial:?}",
            ctx.cases.histories[i].case.id
        ));
        ctx.cases.histories[i].unread = true;
    }
    let h = &mut ctx.cases.histories[i];
    let report = &mut ctx.report;
    if h.unread {
        rec.take_all();
        return;
    }
    if let Err(reason) = read_history(h, rec, &ctx.units, report) {
        report.drop(reason.0, reason.1, "left out", Some(&h.case.id.0));
        h.unread = true;
        rec.take_all();
    }
}

type Problem = (&'static str, &'static str);
const GRID: Problem = (
    "case.history.grid",
    "modal history with an invalid output grid",
);
const LOAD: Problem = ("case.history.load", "modal history with an unreadable load");
const DAMPING: Problem = (
    "case.history.damping",
    "modal history with unreadable damping",
);
const START: Problem = (
    "case.history.start",
    "modal history with an unreadable motion type",
);

fn read_history(
    h: &mut RawHistory,
    rec: &mut Rec,
    units: &Units,
    report: &mut Report,
) -> Result<(), Problem> {
    if let Some(modal) = rec.take_text("MODALCASE") {
        h.case.modal = Some(Id(modal.to_string()));
    }
    if rec.has("MOTIONTYPE") {
        h.case.start = match rec.choose_or_drop("MOTIONTYPE", report) {
            Some("Periodic") => HistoryStart::Periodic,
            _ => return Err(START),
        };
    }
    if rec.has("NUMBEROUTPUTSTEPS") {
        h.case.steps.count = count(rec, "NUMBEROUTPUTSTEPS", units, report).ok_or(GRID)?;
    }
    if rec.has("OUTPUTSTEPSIZE") {
        h.case.steps.dt = rec
            .take_number("OUTPUTSTEPSIZE", units, report)
            .filter(|&dt| dt > 0.0)
            .ok_or(GRID)?;
    }
    if rec.has("MODALDAMPTYPE") {
        h.damping_type = Some(
            rec.choose("MODALDAMPTYPE", report)
                .ok_or(DAMPING)?
                .to_string(),
        );
    }
    if rec.has("PRODAMPTYPE") {
        h.rayleigh_type = Some(
            rec.choose("PRODAMPTYPE", report)
                .ok_or(DAMPING)?
                .to_string(),
        );
    }
    read_damping(h, rec, units, report).ok_or(DAMPING)?;
    if rec.has("TIMEINTTYPE") {
        match rec.choose("TIMEINTTYPE", report) {
            Some("Newmark") => {
                let gamma = rec.take_number("GAMMA", units, report);
                let beta = rec.take_number("BETA", units, report);
                h.case.integration = Some(Integration::Newmark { gamma, beta });
            }
            Some("HilberHughesTaylor") => {
                let _ = rec.take_number("GAMMA", units, report);
                let _ = rec.take_number("BETA", units, report);
                let alpha = rec.take_number("ALPHA", units, report).unwrap_or(0.0);
                h.case.integration = Some(Integration::Hht { alpha });
            }
            _ => {
                // Unsupported integration type (Wilson, Collocation, ChungHulbert): already dropped by rule,
                // defaults to Newmark average acceleration.
                rec.take("GAMMA");
                rec.take("BETA");
                rec.take("ALPHA");
            }
        }
    }
    let max_sub = rec.take_number("MAXSUBSTEPSIZE", units, report);
    let min_sub = rec.take_number("MINSUBSTEPSIZE", units, report);
    let (max_sub, min_sub) = if h.case.kind == HistoryType::Modal {
        (max_sub.filter(|v| *v > 0.0), min_sub.filter(|v| *v > 0.0))
    } else {
        (max_sub, min_sub)
    };
    if max_sub.is_some() || min_sub.is_some() {
        let sub = h.case.substeps.get_or_insert_with(Substeps::default);
        if max_sub.is_some() {
            sub.max = max_sub;
        }
        if min_sub.is_some() {
            sub.min = min_sub;
        }
    }
    if let Some(tol) = rec
        .take_number("ITERCONVTOL", units, report)
        .filter(|&v| v > 0.0)
    {
        h.case.tolerance = Some(tol);
    }
    if h.case.kind == HistoryType::Modal {
        if let Some(tol) = rec
            .take_number("FORCECONVTOL", units, report)
            .filter(|&v| v > 0.0)
        {
            h.case.tolerance = Some(tol);
        }
    }
    if h.case.kind == HistoryType::Direct && h.case.nonlinear == Some(true) {
        if let Some(scheme) = rec.take_text("SOLUTIONSCHEME") {
            if scheme.eq_ignore_ascii_case("Iterative Only") {
                h.case.factor = Some(FactorPolicy::Kept);
            }
        }
        if let Some(n) = rec
            .take_number("MAXITERCS", units, report)
            .filter(|&v| v >= 1.0 && v.fract() == 0.0)
        {
            h.max_iter_cs = Some(n as usize);
        }
        if let Some(n) = rec
            .take_number("MAXITERNR", units, report)
            .filter(|&v| v >= 1.0 && v.fract() == 0.0)
        {
            h.max_iter_nr = Some(n as usize);
        }
        if let Some(use_ls) = rec.take_yes("USELINESEARCH", report) {
            h.use_line_search = Some(use_ls);
        }
        if let Some(n) = rec
            .take_number("LINESEARCHMAXITER", units, report)
            .filter(|&v| v >= 1.0 && v.fract() == 0.0)
        {
            h.line_search_trials = Some(n as usize);
        }
        if let Some(tol) = rec
            .take_number("LINESEARCHTOL", units, report)
            .filter(|&v| v > 0.0 && v < 1.0)
        {
            h.line_search_tol = Some(tol);
        }
        if let Some(sf) = rec
            .take_number("LINESEARCHSTEPFACT", units, report)
            .filter(|&v| v.is_finite())
        {
            h.line_search_step_fact = Some(sf);
        }
    }

    // Each load's function and factors belong to the ACCEL or LOADPAT that opens its group.
    let groups: Vec<_> = rec
        .pairs()
        .map(|(key, _)| key)
        .filter(|&key| matches!(key, "ACCEL" | "LOADPAT"))
        .collect();
    rec.group_by(&["ACCEL", "LOADPAT"]);
    for key in groups {
        let mut load = HistoryLoad::default();
        let dim = if key == "ACCEL" {
            load.dir = Some(dynamic_accel(rec, report).ok_or(LOAD)?);
            Dim::Accel
        } else {
            load.pattern = Some(Id(rec.take_text(key).ok_or(LOAD)?.to_string()));
            Dim::None
        };
        load.function = Some(Id(rec.take_text("FUNC").ok_or(LOAD)?.to_string()));
        load.scale = units.to_osab(
            optional_number(rec, "SF", 1.0, units, report).ok_or(LOAD)?,
            dim,
        );
        load.arrival = optional_number(rec, "ARRIVALTIME", 0.0, units, report).ok_or(LOAD)?;
        load.time_factor = optional_number(rec, "TIMEFACT", 1.0, units, report)
            .filter(|&value| value > 0.0)
            .ok_or(LOAD)?;
        load.angle = optional_number(rec, "ANGLE", 0.0, units, report).ok_or(LOAD)?;
        h.case.loads.push(load);
    }
    rec.end_groups();
    Ok(())
}

fn optional_number(
    rec: &mut Rec,
    key: &str,
    default: f64,
    units: &Units,
    report: &mut Report,
) -> Option<f64> {
    // During a load group a later group's value must not replace this group's default.
    let Some(tokens) = rec.take(key) else {
        return Some(default);
    };
    let token = tokens.first()?;
    let Some(value) = token.number().filter(|v| v.is_finite()) else {
        rec.unknown_value(key, token.as_str(), report);
        return None;
    };
    Some(units.to_osab(value, rec.rule.key(key)?.dim?))
}

fn count(rec: &mut Rec, key: &str, units: &Units, report: &mut Report) -> Option<usize> {
    let raw = rec.take_number(key, units, report)?;
    (raw >= 1.0 && raw < usize::MAX as f64 && raw.fract() == 0.0).then_some(raw as usize)
}

/// Each damping table record adds a pair. The proportional form carries either coefficients or a two-point fit.
fn read_damping(
    h: &mut RawHistory,
    rec: &mut Rec,
    units: &Units,
    report: &mut Report,
) -> Option<()> {
    let d = &mut h.damping;
    let is_direct = h.case.kind == HistoryType::Direct;
    let mut n = |key| {
        rec.take_number(key, units, report)
            .filter(|v| v.is_finite())
    };
    if let Some(ratio) = n("CONSTDAMP") {
        d.ratio = Some(ratio);
    }
    if let Some(period) = n("INTERPOLATEDPERIOD") {
        d.by_period.push([period, n("INTERPOLATEDDAMPING")?]);
    }
    if let Some(frequency) = n("INTERPOLATEDFREQUENCY") {
        d.by_frequency.push([frequency, n("INTERPOLATEDDAMPING")?]);
    }
    let (mass, stiffness) = (n("MASSCOEFF"), n("STIFFCOEFF"));
    if mass.is_some() || stiffness.is_some() {
        let p = if is_direct {
            h.rayleigh.get_or_insert_with(Proportional::default)
        } else {
            d.proportional.get_or_insert_with(Proportional::default)
        };
        p.mass = mass.or(p.mass);
        p.stiffness = stiffness.or(p.stiffness);
    }
    if let Some(first) = n("T1") {
        let p = if is_direct {
            h.rayleigh.get_or_insert_with(Proportional::default)
        } else {
            d.proportional.get_or_insert_with(Proportional::default)
        };
        p.periods = Some([first, n("T2")?]);
        p.ratios = Some([n("DAMP1")?, n("DAMP2")?]);
    }
    if let Some(first) = n("F1") {
        let p = if is_direct {
            h.rayleigh.get_or_insert_with(Proportional::default)
        } else {
            d.proportional.get_or_insert_with(Proportional::default)
        };
        p.frequencies = Some([first, n("F2")?]);
        p.ratios = Some([n("DAMP1")?, n("DAMP2")?]);
    }
    if rec.has("SPECIFYBYRATIO") && rec.choose("SPECIFYBYRATIO", report) == Some("Yes") {
        h.rayleigh_by_ratio = true;
    }
    if rec.has("MODEFORRATIO") {
        h.rayleigh_ratio_mode = count(rec, "MODEFORRATIO", units, report);
    }
    if rec.has("CONSIDERMAXMODALFREQ") && rec.choose("CONSIDERMAXMODALFREQ", report) == Some("Yes")
    {
        h.consider_max_modal_freq = true;
    }
    if let Some(freq) = rec
        .take_number("MAXCONSIDEREDMODALFREQ", units, report)
        .filter(|v| v.is_finite())
    {
        h.max_modal_freq = Some(freq);
    }
    if rec.has("MODALOVERRIDEMODE") {
        let mode = count(rec, "MODALOVERRIDEMODE", units, report)?;
        let ratio = rec.take_number("MODALOVERRIDEDAMPING", units, report)?;
        d.overrides.push(ModeRatio { mode, ratio });
    }
    Some(())
}

pub(super) struct RawBuckling {
    pub(super) case: BucklingCase,
    unread: bool,
}

impl RawBuckling {
    pub(super) fn new(name: &str) -> Self {
        Self {
            case: BucklingCase {
                id: Id(name.to_string()),
                loads: Vec::new(),
                modes: 6,
                stiffness_from: None,
                stiffness: CaseStiffness::Model,
                expanded: None,
            },
            unread: false,
        }
    }
}

pub(super) fn buckling_case(ctx: &mut Ctx, rec: &mut Rec, i: usize) {
    let b = &mut ctx.cases.buckling[i];
    let report = &mut ctx.report;
    let units = &ctx.units;
    if let Some(init) = rec.take_text("INITCOND") {
        b.case.stiffness = if init == "NONE" {
            CaseStiffness::Unstressed
        } else {
            CaseStiffness::Model
        };
        b.case.stiffness_from = (!matches!(init, "NONE" | "PRESET")).then(|| Id(init.to_string()));
    }
    if rec.has("NUMBUCKLINGMODES") {
        if let Some(modes) = count(rec, "NUMBUCKLINGMODES", units, report) {
            b.case.modes = modes;
        } else {
            b.unread = true;
        }
    }
    if rec.has("ACCEL") {
        b.unread = true;
        rec.take_all();
        return;
    }
    rec.group_by(&["LOADPAT"]);
    while let Some(p) = rec.take_text("LOADPAT") {
        if let Some(scale) = optional_number(rec, "SF", 1.0, units, report) {
            b.case.loads.push(PatternLoad {
                pattern: Id(p.to_string()),
                scale,
            });
        } else {
            b.unread = true;
        }
    }
    rec.end_groups();
    if rec.take_number("EIGENTOL", units, report).is_some() {
        report.ignore(
            "case.buckling.tolerance",
            "the model has no buckling eigenvalue tolerance field",
            1,
        );
    }
}

pub(super) fn finish_cases(ctx: &mut Ctx) {
    let m = &mut ctx.model;
    let functions: HashSet<_> = m.time_functions.iter().map(|f| &f.id).collect();
    let modal = m.modal_cases();
    type DampingDrop = (&'static str, String, &'static str);
    let mut pending: Vec<(RawHistory, Vec<DampingDrop>)> = Vec::new();
    for mut h in std::mem::take(&mut ctx.cases.histories) {
        if h.unread {
            continue;
        }
        let is_direct = h.case.kind == HistoryType::Direct;
        let is_nl_direct = is_direct && h.case.nonlinear == Some(true);
        let mut damping_drops = Vec::new();
        let bad_damping = !finish_damping(&mut h, &mut damping_drops);
        if is_direct
            && h.case.modal.is_none()
            && h.case
                .damping
                .as_ref()
                .and_then(|d| d.rayleigh.as_ref())
                .is_some_and(|r| r.period_ratios.is_some())
        {
            h.case.modal = modal.first().map(|mc| mc.id.clone());
        }
        if is_nl_direct {
            let newton = h.max_iter_nr.map(|n| n as i64);
            if newton.is_some() {
                h.case.iterations = Some(Iterations {
                    constant: None,
                    newton,
                    stall: None,
                    other: Default::default(),
                });
            }
            if h.use_line_search == Some(true)
                || (h.use_line_search != Some(false)
                    && (h.line_search_trials.is_some() || h.line_search_tol.is_some()))
            {
                h.case.line_search = Some(LineSearch {
                    trials: h.line_search_trials.map(|n| n as i64),
                    tolerance: h.line_search_tol,
                    other: Default::default(),
                });
                if let Some(sf) = h.line_search_step_fact {
                    damping_drops.push((
                        super::rules::HISTORY_LINE_SEARCH_STEP_FACTOR.0,
                        format!("line search step factor {sf}"),
                        "OSAB uses secant/bisection line search without a step-factor multiplier",
                    ));
                }
            }
        }
        let c = &h.case;
        let needs_modal = !is_direct || c.uses_modal();
        let problem = if c.loads.is_empty()
            || c.loads.iter().any(|l| {
                l.function.as_ref().is_none_or(|f| !functions.contains(f))
                    || l.pattern
                        .as_ref()
                        .is_some_and(|p| !ctx.patterns.contains_key(&p.0))
            }) {
            Some((
                "case.history.loads",
                "history case without loads or using a function or pattern left out",
            ))
        } else if needs_modal
            && (modal.is_empty()
                || c.modal
                    .as_ref()
                    .is_some_and(|id| !modal.iter().any(|m| &m.id == id)))
        {
            Some((
                "case.history.modal",
                "history case using a modal case left out",
            ))
        } else if bad_damping {
            Some(DAMPING)
        } else {
            None
        };
        if let Some((rule, what)) = problem {
            ctx.report.drop(rule, what, "left out", Some(&h.case.id.0));
        } else {
            pending.push((h, damping_drops));
        }
    }

    // Resolve `continue_from` in dependency order: a direct history may continue a nonlinear static
    // case or an earlier accepted nonlinear direct history.
    let mut accepted_nl_direct: HashSet<Id> = HashSet::new();
    let mut histories = Vec::new();
    loop {
        let mut next_pending = Vec::new();
        let mut progressed = false;
        for (h, drops) in pending {
            let is_direct = h.case.kind == HistoryType::Direct;
            let ready = !is_direct
                || h.case.continue_from.as_ref().is_none_or(|id| {
                    m.load_cases
                        .iter()
                        .any(|case| &case.id == id && case.nonlinear.is_some())
                        || accepted_nl_direct.contains(id)
                });
            if ready {
                progressed = true;
                // The report groups by rule. Keep distinct counts with their own cases.
                if let Some(n) = h.max_iter_cs {
                    ctx.report.drop(
                        &format!("case.history.iterations.constant.{n}"),
                        &format!("MAXITERCS {n}"),
                        "not used. The constant-stiffness iteration count is for static cases. A history decides for itself when to make a new matrix",
                        Some(&h.case.id.0),
                    );
                }
                for (rule, what, effect) in drops {
                    ctx.report.drop(rule, &what, effect, Some(&h.case.id.0));
                }
                if is_direct && h.case.nonlinear == Some(true) && h.case.tolerance.is_none() {
                    ctx.report.drop(
                        super::rules::HISTORY_TOLERANCE_DEFAULT.0,
                        "nonlinear direct history: ITERCONVTOL omitted",
                        "OSAB uses 1e-5",
                        Some(&h.case.id.0),
                    );
                }
                if is_direct && h.case.nonlinear == Some(true) {
                    accepted_nl_direct.insert(h.case.id.clone());
                }
                histories.push(h.case);
            } else {
                next_pending.push((h, drops));
            }
        }
        pending = next_pending;
        if !progressed || pending.is_empty() {
            break;
        }
    }
    for (h, _) in pending {
        ctx.report.drop(
            "case.history.initial",
            "direct history continuing from a nonlinear static or direct history case left out",
            "left out",
            Some(&h.case.id.0),
        );
    }
    m.history_cases = histories;

    for b in std::mem::take(&mut ctx.cases.buckling) {
        let c = b.case;
        if b.unread
            || c.loads.is_empty()
            || c.loads
                .iter()
                .any(|l| !ctx.patterns.contains_key(&l.pattern.0))
        {
            ctx.report.drop(
                "case.buckling.loads",
                "buckling case without usable pattern loads or modes",
                "left out",
                Some(&c.id.0),
            );
        } else if c.stiffness_from.as_ref().is_some_and(|id| {
            !m.load_cases
                .iter()
                .any(|case| &case.id == id && (case.nonlinear.is_some() || case.cracked.is_some()))
        }) {
            ctx.report.drop(
                "case.buckling.initial",
                "buckling case using a nonlinear static or cracked case left out",
                "left out",
                Some(&c.id.0),
            );
        } else {
            m.buckling_cases.push(c);
        }
    }
    for (kind, n) in [
        ("history cases", m.history_cases.len()),
        ("buckling cases", m.buckling_cases.len()),
    ] {
        if n > 0 {
            ctx.report.count(kind, n);
        }
    }
}

fn finish_damping(
    h: &mut RawHistory,
    drops: &mut Vec<(&'static str, String, &'static str)>,
) -> bool {
    if h.case.kind == HistoryType::Direct {
        let modal = if h.damping_type.as_deref() == Some("None") {
            None
        } else {
            let d = &mut h.damping;
            let has_modal = d.ratio.is_some()
                || !d.by_period.is_empty()
                || !d.by_frequency.is_empty()
                || d.proportional.is_some()
                || !d.overrides.is_empty()
                || h.damping_type.is_some();
            if !has_modal {
                None
            } else {
                let form = match (
                    d.ratio,
                    d.by_period.is_empty(),
                    d.by_frequency.is_empty(),
                    &d.proportional,
                ) {
                    (Some(_), true, true, None) => "Constant",
                    (None, false, true, None) => "InterpolatedPeriod",
                    (None, true, false, None) => "InterpolatedFrequency",
                    _ => return false,
                };
                if h.damping_type.as_deref().is_some_and(|kind| kind != form) {
                    return false;
                }
                if h.consider_max_modal_freq {
                    if let Some(f) = h.max_modal_freq.filter(|v| v.is_finite() && *v > 0.0) {
                        d.max_frequency = Some(f);
                    } else {
                        drops.push((
                            super::rules::MODAL_DAMPING_MAX_FREQ.0,
                            "modal damping frequency cap".to_string(),
                            super::rules::MODAL_DAMPING_MAX_FREQ.1,
                        ));
                    }
                }
                Some(std::mem::take(d))
            }
        };
        let rayleigh = if let Some(p) = h.rayleigh.take() {
            let form = match (p.periods, p.frequencies, p.mass.or(p.stiffness)) {
                (Some(_), None, None) => "Period",
                (None, Some(_), None) => "Frequency",
                (None, None, Some(_)) => "Direct",
                _ => return false,
            };
            if h.rayleigh_type.as_deref().is_some_and(|kind| kind != form) {
                return false;
            }
            if h.rayleigh_by_ratio && form == "Period" {
                Some(RayleighDamping {
                    proportional: Proportional {
                        ratios: p.ratios,
                        ..Default::default()
                    },
                    period_ratios: p.periods,
                    mode: Some(h.rayleigh_ratio_mode.unwrap_or(1)),
                    fibers: None,
                    // Omitted on import and write: initial segment damping.
                    hinges: None,
                })
            } else if h.rayleigh_by_ratio && form == "Frequency" {
                let mode = h.rayleigh_ratio_mode.unwrap_or(1);
                let [r1, r2] = p.frequencies.expect("frequency ratios");
                drops.push((
                    super::rules::RAYLEIGH_PERIOD_RATIO.0,
                    format!(
                        "Rayleigh frequencies given as ratios of mode {mode}'s frequency ({r1}, {r2})"
                    ),
                    "not converted; the case has no Rayleigh damping",
                ));
                None
            } else {
                Some(RayleighDamping {
                    proportional: p,
                    period_ratios: None,
                    mode: None,
                    fibers: None,
                    // Omitted on import and write: initial segment damping.
                    hinges: None,
                })
            }
        } else {
            None
        };
        if modal.is_some() || rayleigh.is_some() {
            h.case.damping = Some(HistoryDamping {
                modal,
                rayleigh,
                ..Default::default()
            });
        }
        return true;
    }

    let d = &mut h.damping;
    if h.rayleigh_by_ratio {
        if let Some((kind_plural, kind_single, [r1, r2])) = d.proportional.as_ref().and_then(|p| {
            p.periods
                .map(|v| ("periods", "period", v))
                .or_else(|| p.frequencies.map(|v| ("frequencies", "frequency", v)))
        }) {
            d.proportional = None;
            let mode = h.rayleigh_ratio_mode.unwrap_or(1);
            drops.push((
                super::rules::RAYLEIGH_PERIOD_RATIO.0,
                format!(
                    "Rayleigh {kind_plural} given as ratios of mode {mode}'s {kind_single} ({r1}, {r2})"
                ),
                "not converted; the case has no proportional modal damping",
            ));
            if !d.overrides.is_empty() {
                h.case.damping = Some(HistoryDamping {
                    modal: Some(std::mem::take(d)),
                    ..Default::default()
                });
            }
            return true;
        }
    }
    let form = match (
        d.ratio,
        d.by_period.is_empty(),
        d.by_frequency.is_empty(),
        &d.proportional,
    ) {
        (Some(_), true, true, None) => "Constant",
        (None, false, true, None) => "InterpolatedPeriod",
        (None, true, false, None) => "InterpolatedFrequency",
        (None, true, true, Some(p)) => match (p.periods, p.frequencies, p.mass.or(p.stiffness)) {
            (Some(_), None, None) => "ProportionalPeriod",
            (None, Some(_), None) => "ProportionalFrequency",
            (None, None, Some(_)) => "ProportionalDirect",
            _ => return false,
        },
        (None, true, true, None) => {
            if h.damping_type.is_none() && d.overrides.is_empty() {
                return true;
            }
            d.ratio = Some(0.05);
            "Constant"
        }
        _ => return false,
    };
    if h.damping_type.as_deref().is_some_and(|kind| kind != form) {
        return false;
    }
    if h.consider_max_modal_freq {
        let what = match h.max_modal_freq {
            Some(f) => format!("modal damping frequency cap ({f} Hz)"),
            None => "modal damping frequency cap".to_string(),
        };
        drops.push((
            super::rules::MODAL_DAMPING_MAX_FREQ.0,
            what,
            super::rules::MODAL_DAMPING_MAX_FREQ.1,
        ));
    }
    h.case.damping = Some(HistoryDamping {
        modal: Some(std::mem::take(d)),
        ..Default::default()
    });
    true
}

/// Fast modal histories that the solver refuses are left out with its reason. When no link used by
/// the model has a nonlinear law, each fast modal history becomes a linear modal history with a
/// note.
pub(super) fn fast_refused(ctx: &mut Ctx) {
    let has_fast = ctx
        .model
        .history_cases
        .iter()
        .any(|h| h.kind == HistoryType::Modal && h.nonlinear == Some(true));
    if !has_fast {
        return;
    }

    let any_link_law = ctx.model.links.iter().any(|link| {
        ctx.model
            .link_properties
            .iter()
            .find(|p| Some(&p.id) == link.property.as_ref())
            .is_some_and(|p| !p.nonlinear.is_empty())
    });
    if !any_link_law {
        for h in &mut ctx.model.history_cases {
            if h.kind == HistoryType::Modal && h.nonlinear == Some(true) {
                h.nonlinear = None;
                h.substeps = None;
                h.tolerance = None;
                h.method = None;
                ctx.report.note(format!(
                    "history case {}: no link has a law: it is the linear modal history",
                    h.id
                ));
            }
        }
        return;
    }

    let mut base = crate::core::on_cracked::probe_of(&ctx.model, ctx.model.load_cases.clone());
    base.modal_cases = ctx.model.modal_cases().to_vec();
    let Ok(resolved) = osab_mesh::section::resolve(&base) else {
        return;
    };
    let mut base = resolved.into_owned();
    base.version = Some(base.format_needed());
    if base.validate().is_err() {
        return;
    }

    for h in std::mem::take(&mut ctx.model.history_cases) {
        if h.kind == HistoryType::Modal && h.nonlinear == Some(true) {
            let mut probe = base.clone();
            probe.history_cases.push(h.clone());
            probe.version = Some(probe.format_needed());
            if let Err(err) = probe.validate() {
                let reason = err.to_string();
                ctx.report.drop(
                    "case.history.fast.solver",
                    "fast modal histories",
                    &reason,
                    Some(&h.id.0),
                );
                continue;
            }
        }
        ctx.model.history_cases.push(h);
    }
}
