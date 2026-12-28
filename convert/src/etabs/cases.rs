//! Load cases, modal cases, response spectrum cases with their functions, and load combinations.
//!
//! Linear and nonlinear static, modal (Eigen and Ritz), spectrum, modal history and buckling cases are converted.
//! Other case types are left out and reported. The first usable modal case is the default.
//! Every combination that uses a case or combination left out is left out too.

use std::collections::{HashMap, HashSet};

use osab_solver::model::history::{HistoryType, TimeFunction};
use osab_solver::model::{
    Accel as Direction, CaseControl, CaseStiffness, ComboItem, ComboType, ControlKind, JointDof,
    LoadCase, LoadCombination, ModalCase, ModalType, NonlinearCase, PatternLoad, RitzStart,
    SaveSteps,
};
use osab_solver::spectrum::{
    Accel, Asce716, Asce722, DirectionalCombination, Kds41, ModalCombination, SiteClass,
    SpectrumCase, SpectrumFunction, SpectrumLoad,
};
use osab_solver::Id;

use super::import::Ctx;
use crate::core::cases::{order_static_cases, p_delta_geometry};
use crate::rules::Rec;
use crate::text::keyword::KeywordFile;
use crate::units::Dim;

pub(super) struct RawCombo {
    pub name: String,
    pub kind: Option<ComboType>,
    /// Left out: its type is not converted.
    pub left: bool,
    /// (a combination, its name, scale).
    pub items: Vec<(bool, String, f64)>,
}

/// What a converted case is, by name: its index in its own list.
#[derive(Clone, Copy)]
enum Kind {
    Static(usize),
    Staged(usize),
    Modal(usize),
    Spectrum(usize),
    History(usize),
    Buckling(usize),
}

struct RawModal {
    case: ModalCase,
    /// Location of the INITCOND reference, checked once the static cases are known.
    initial_line: usize,
}

struct RawSpectrum {
    case: SpectrumCase,
    /// False when a function it uses is left out (reported then).
    ok: bool,
}

#[derive(Default)]
pub(super) struct Cases {
    /// Cases left out (their type is not converted): their further records are taken whole.
    pub left: HashSet<String>,
    kinds: HashMap<String, Kind>,
    cracked_names: HashSet<String>,
    modals: Vec<RawModal>,
    spectra: Vec<RawSpectrum>,
    pub(super) histories: Vec<super::history::RawHistory>,
    pub(super) buckling: Vec<super::history::RawBuckling>,
    pub(super) staged: Vec<super::staged::RawStaged>,
    pub(super) auto_construction: Option<super::staged::RawAutoConstruction>,
    /// Spectrum functions (table ones), in the file's order.
    functions: Vec<SpectrumFunction>,
    pub(super) time_functions: HashMap<String, usize>,
    has_history_loads: bool,
    referenced_time_functions: HashSet<String>,
    unused_time_functions: usize,
    empty_time_cases: HashSet<String>,
    /// Functions left out: their further records are taken whole.
    other_functions: HashSet<String>,
    /// Spectrum functions read from a file the text only names.
    from_file: HashSet<String>,
    pub combos: Vec<RawCombo>,
    pub combo_index: HashMap<String, usize>,
}

impl Cases {
    pub(super) fn new(file: &KeywordFile) -> Self {
        let rows = file
            .sections
            .iter()
            .filter(|s| s.name == "LOAD CASES")
            .flat_map(|s| &s.records)
            .filter(|r| r.keyword == "LOADCASE");
        let rule = super::rules::keyword("LOAD CASES", "LOADCASE").expect("the load case rule");
        let mut cases = Self::default();
        let (mut histories, mut buckling) = (HashSet::new(), HashSet::new());
        let (mut history_loads, mut pattern_loads) = (HashSet::new(), HashSet::new());
        let mut function_refs = Vec::new();
        for row in rows {
            let rec = Rec::new(row, "LOAD CASES", rule);
            let name = rec.pos_text(0).unwrap_or("");
            if row.tokens.windows(2).any(|w| {
                w[0].is_word()
                    && w[0].as_str() == "FLOORCRACKTYPE"
                    && matches!(w[1].as_str(), "Short Term" | "Long Term")
            }) {
                cases.cracked_names.insert(name.to_string());
            }
            match rec.peek_text("TYPE") {
                Some(
                    "Linear Modal History"
                    | "Nonlinear Modal History (FNA)"
                    | "Linear Direct Integration History"
                    | "Nonlinear Direct Integration History",
                ) => histories.insert(name),
                Some("Buckling") => buckling.insert(name),
                _ => false,
            };
            if rec.has("LOADPAT") {
                pattern_loads.insert(name);
            }
            if rec.has("ACCEL") || rec.has("LOADPAT") {
                history_loads.insert(name);
                function_refs.extend(rec.pairs().filter_map(|(key, values)| {
                    let value = values.first()?;
                    (key == "FUNC").then(|| (name, value.as_str()))
                }));
            }
        }
        cases.has_history_loads = !histories.is_disjoint(&history_loads);
        cases.empty_time_cases = histories
            .difference(&history_loads)
            .chain(buckling.difference(&pattern_loads))
            .map(|&name| name.to_string())
            .collect();
        cases.referenced_time_functions = function_refs
            .into_iter()
            .filter(|(name, _)| histories.contains(name))
            .map(|(_, function)| function.to_string())
            .collect();
        cases
    }

    /// The points of a spectrum function read so far (a seismic pattern's design spectrum): its table, or an
    /// ASCE 7-16 function's points.
    pub fn spectrum_points(&self, name: &str) -> Option<Vec<[f64; 2]>> {
        self.functions
            .iter()
            .find(|f| f.id.0 == name)
            .map(|f| f.table())
    }
}

/// `FUNCTION "f" FUNCTYPE ... ` and `FUNCTION "f" TIMEVAL "t v t v ..."` (several records add up). Table
/// spectra (`SPECTYPE "USER"`), ASCE 7-16 (`"ASCE716"`), horizontal ASCE 7-22 (`"ASCE722"`) and KDS 41 17 00:2022
/// spectra (`"KOREAN KDS 41 17 00 : 2022"`) are kept; the others are held, so the cases using them are reported.
pub(super) fn function(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    rec.object = Some(name.clone());
    if ctx.cases.other_functions.contains(&name) {
        rec.take_all();
        return;
    }
    if rec.peek_text("FUNCTYPE") == Some("HISTORY")
        && !ctx.cases.referenced_time_functions.contains(&name)
    {
        if ctx.cases.has_history_loads {
            ctx.cases.unused_time_functions += 1;
        } else {
            ctx.report
                .ignore("function.other", super::rules::OTHER_FUNCTION, 1);
        }
        ctx.cases.other_functions.insert(name);
        rec.take_all();
        return;
    }
    if rec.peek_text("FUNCTYPE") == Some("HISTORY") || ctx.cases.time_functions.contains_key(&name)
    {
        if !super::history::function(ctx, rec, &name) {
            ctx.cases.other_functions.insert(name);
        }
        return;
    }
    if rec.has("FUNCTYPE") {
        if rec.choose_or_drop("FUNCTYPE", &mut ctx.report) != Some("SPECTRUM") {
            ctx.cases.other_functions.insert(name);
            rec.take_all();
            return;
        }
        let damping = rec
            .take_number("DAMPRATIO", &ctx.units, &mut ctx.report)
            .unwrap_or(0.05);
        let mut asce = None;
        let (mut a22, mut kds) = (None, None);
        match rec.option("SPECTYPE") {
            Some(("USER", _)) | None => {}
            // `DIRECTION "Horizontal" SPECTRUMTYPE "1" SDS s SD1 s TL t SITECLASS D` (type "2": the MCER
            // spectrum, SMS and SM1).
            Some(("ASCE722", _)) => {
                if let Some((d, _)) = rec.option("DIRECTION") {
                    if d != "Horizontal" {
                        ctx.hold(
                            "function",
                            &name,
                            "function.spectrum.vertical",
                            format!("spectrum function {name}: an ASCE 7-22 {d} spectrum"),
                            "a spectrum OSAB does not read yet: the case is left out".to_string(),
                        );
                        ctx.cases.other_functions.insert(name);
                        rec.take_all();
                        return;
                    }
                }
                let (units, report) = (&ctx.units, &mut ctx.report);
                let mce = rec.choose("SPECTRUMTYPE", report) == Some("2");
                let (sds, sd1, sms, sm1) = (
                    rec.take_number("SDS", units, report),
                    rec.take_number("SD1", units, report),
                    rec.take_number("SMS", units, report),
                    rec.take_number("SM1", units, report),
                );
                let tl = rec.take_number("TL", units, report).unwrap_or(0.0);
                let site_class = rec.choose("SITECLASS", report).map(String::from);
                a22 = Some(if mce {
                    Asce722 {
                        sms: Some(sms.unwrap_or(0.0)),
                        sm1: Some(sm1.unwrap_or(0.0)),
                        tl,
                        site_class,
                        ..Default::default()
                    }
                } else {
                    Asce722 {
                        sds: Some(sds.unwrap_or(0.0)),
                        sd1: Some(sd1.unwrap_or(0.0)),
                        tl,
                        site_class,
                        ..Default::default()
                    }
                });
            }
            // `ZONE I S s SWAVE NO SITECLASS S4 TL t`: the spectrum follows S as written (a zone alone with S 0
            // gives a function of zeros there), so the zone is not kept.
            Some(("KOREAN KDS 41 17 00 : 2022", _)) => {
                let (units, report) = (&ctx.units, &mut ctx.report);
                rec.choose("ZONE", report);
                let s = rec.take_number("S", units, report).unwrap_or(0.0);
                let deep = rec.take_yes("SWAVE", report).unwrap_or(false);
                let site = rec.choose("SITECLASS", report).map(String::from);
                // TL is read but set to 5 s in `finish` (the program's).
                let tl = rec.take_number("TL", units, report).unwrap_or(5.0);
                kds = Some(Kds41 {
                    s: Some(s),
                    site,
                    deep_stiff_site: deep,
                    tl,
                    ..Default::default()
                });
            }
            Some(("ASCE716", _)) => {
                let (units, report) = (&ctx.units, &mut ctx.report);
                let ss = rec.take_number("SS", units, report).unwrap_or(0.0);
                let s1 = rec.take_number("S1", units, report).unwrap_or(0.0);
                let tl = rec.take_number("TL", units, report).unwrap_or(0.0);
                let site_class = match rec.choose("SITECLASS", report) {
                    Some("A") => SiteClass::A,
                    Some("B") => SiteClass::B,
                    Some("C") => SiteClass::C,
                    Some("E") => SiteClass::E,
                    _ => SiteClass::D,
                };
                asce = Some(Asce716 {
                    ss,
                    s1,
                    tl,
                    site_class,
                    fa: None,
                    fv: None,
                });
            }
            Some((v, _)) if ctx.extra.as_ref().and_then(|e| e.function(&name)).is_some() => {
                // A code spectrum the extra file gives as points (read from the program, the ordinates
                // before any case scale).
                let v = v.to_string();
                rec.take_all();
                let points = ctx
                    .extra
                    .as_ref()
                    .and_then(|e| e.function(&name))
                    .map(|f| f.points.clone())
                    .unwrap_or_default();
                ctx.report.note(format!(
                    "spectrum function {name} (SPECTYPE \"{v}\"): its {} points from the extra file",
                    points.len()
                ));
                if !ctx.cases.functions.iter().any(|f| f.id.0 == name) {
                    ctx.cases.functions.push(SpectrumFunction {
                        id: Id(name.clone()),
                        damping,
                        points,
                        asce7_16: None,
                        asce7_22: None,
                        kds41_17_00: None,
                    });
                }
                return;
            }
            Some((v, _)) => {
                rec.unknown_value("SPECTYPE", v, &mut ctx.report);
                ctx.hold(
                    "function",
                    &name,
                    "function.spectrum.other",
                    format!("spectrum function {name}: SPECTYPE \"{v}\""),
                    "a spectrum OSAB does not read yet: the case is left out".to_string(),
                );
                ctx.cases.other_functions.insert(name);
                rec.take_all();
                return;
            }
        }
        if !ctx.cases.functions.iter().any(|f| f.id.0 == name) {
            ctx.cases.functions.push(SpectrumFunction {
                id: Id(name.clone()),
                damping,
                points: Vec::new(),
                asce7_16: asce,
                asce7_22: a22,
                kds41_17_00: kds,
            });
        }
    }
    // A spectrum read from a file the text only names (`FILE "f" DATATYPE "..."`): its points are not in the
    // text (the extra file gives them).
    if rec.take_text("FILE").is_some() {
        rec.take_text("DATATYPE");
        ctx.cases.from_file.insert(name.clone());
    }
    let Some(f) = ctx.cases.functions.iter_mut().find(|f| f.id.0 == name) else {
        // Values of a function not defined before.
        rec.unknown_value("FUNCTION", &name, &mut ctx.report);
        rec.take_all();
        return;
    };
    while let Some(v) = rec.take_text("TIMEVAL") {
        let numbers: Option<Vec<f64>> = v.split_whitespace().map(|t| t.parse().ok()).collect();
        match numbers {
            Some(n) if n.len() % 2 == 0 => f.points.extend(n.chunks(2).map(|p| [p[0], p[1]])),
            _ => rec.unknown_value("TIMEVAL", v, &mut ctx.report),
        }
    }
}

fn validate_time_functions(ctx: &mut Ctx) {
    ctx.model.time_functions.retain(|f: &TimeFunction| {
        if ctx.cases.other_functions.contains(&f.id.0) {
            return false;
        }
        if (f.points.is_empty() && f.file.is_none())
            || f.points.windows(2).any(|w| w[1][0] < w[0][0])
        {
            ctx.report.drop(
                "function.history.points",
                "time function with missing points or times that go back",
                "left out",
                Some(&f.id.0),
            );
            return false;
        }
        true
    });
}

pub(super) fn case(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    rec.object = Some(name.clone());
    rec.cracked_controls = ctx.cases.cracked_names.contains(&name);
    if ctx.cases.left.contains(&name) {
        rec.take_all();
        return;
    }
    if rec.has("TYPE") {
        let ty = rec.choose("TYPE", &mut ctx.report);
        // Empty history and buckling definitions retain the report from before their loads were supported.
        if ctx.cases.empty_time_cases.contains(&name) {
            let drop = match ty {
                Some(
                    t @ ("Linear Modal History"
                    | "Nonlinear Modal History (FNA)"
                    | "Linear Direct Integration History"
                    | "Nonlinear Direct Integration History"),
                ) => Some((
                    "case.history",
                    format!("TYPE \"{t}\""),
                    "time history cases are not analysed: the case and its combinations are left out",
                )),
                Some("Buckling") => Some((
                    "case.buckling",
                    "TYPE \"Buckling\"".to_string(),
                    "buckling cases are not analysed: the case is left out",
                )),
                _ => None,
            };
            if let Some((rule, what, effect)) = drop {
                ctx.report.drop(rule, &what, effect, Some(&name));
                ctx.cases.left.insert(name);
                rec.take_all();
                return;
            }
        }
        let modal = |kind| RawModal {
            case: ModalCase {
                id: Id(name.clone()),
                modes: 12,
                kind,
                starts: Vec::new(),
                mass_source: None,
                stiffness_from: None,
                stiffness: CaseStiffness::Model,
            },
            initial_line: rec.record.line,
        };
        let c = &mut ctx.cases;
        if !c.kinds.contains_key(&name) {
            let kind = match ty {
                Some("Linear Static") | Some("Nonlinear Static") => {
                    ctx.model.load_cases.push(LoadCase {
                        id: Id(name.clone()),
                        nonlinear: (ty == Some("Nonlinear Static")).then(NonlinearCase::default),
                        ..Default::default()
                    });
                    Kind::Static(ctx.model.load_cases.len() - 1)
                }
                Some("Nonlinear Static Staged Construction")
                | Some("Nonlinear Staged Construction") => {
                    ctx.model.load_cases.push(LoadCase {
                        id: Id(name.clone()),
                        nonlinear: Some(NonlinearCase::default()),
                        ..Default::default()
                    });
                    c.staged.push(super::staged::RawStaged::new(name.clone()));
                    Kind::Staged(c.staged.len() - 1)
                }
                Some("Modal - Eigen") => {
                    c.modals.push(modal(ModalType::Eigen));
                    Kind::Modal(c.modals.len() - 1)
                }
                Some("Modal - Ritz") => {
                    c.modals.push(modal(ModalType::Ritz));
                    Kind::Modal(c.modals.len() - 1)
                }
                Some("Response Spectrum") => {
                    c.spectra.push(RawSpectrum {
                        case: SpectrumCase {
                            id: Id(name.clone()),
                            loads: Vec::new(),
                            damping: 0.05,
                            modal_combination: ModalCombination::Cqc,
                            directional_combination: Default::default(),
                            abs_factor: 1.0,
                            eccentricity: 0.0,
                            modal: None,
                        },
                        ok: true,
                    });
                    Kind::Spectrum(c.spectra.len() - 1)
                }
                Some("Linear Modal History") => {
                    c.histories.push(super::history::RawHistory::new(
                        &name,
                        HistoryType::Modal,
                        None,
                    ));
                    Kind::History(c.histories.len() - 1)
                }
                Some("Nonlinear Modal History (FNA)") => {
                    c.histories.push(super::history::RawHistory::new(
                        &name,
                        HistoryType::Modal,
                        Some(true),
                    ));
                    Kind::History(c.histories.len() - 1)
                }
                Some("Linear Direct Integration History") => {
                    c.histories.push(super::history::RawHistory::new(
                        &name,
                        HistoryType::Direct,
                        Some(false),
                    ));
                    Kind::History(c.histories.len() - 1)
                }
                Some("Nonlinear Direct Integration History") => {
                    c.histories.push(super::history::RawHistory::new(
                        &name,
                        HistoryType::Direct,
                        Some(true),
                    ));
                    Kind::History(c.histories.len() - 1)
                }
                Some("Buckling") => {
                    c.buckling.push(super::history::RawBuckling::new(&name));
                    Kind::Buckling(c.buckling.len() - 1)
                }
                _ => {
                    c.left.insert(name);
                    rec.take_all();
                    return;
                }
            };
            c.kinds.insert(name.clone(), kind);
        }
        start(ctx, rec, &name, ctx.cases.kinds[&name]);
    }
    match ctx.cases.kinds.get(&name).copied() {
        Some(Kind::Static(i)) => {
            super::cracking::case(ctx, rec, i);
            if ctx.model.load_cases[i].nonlinear.is_some() && !rec.cracked_controls {
                pushover(ctx, rec, i, &name);
            }
            static_loads(ctx, rec, i)
        }
        Some(Kind::Staged(i)) => super::staged::record(ctx, rec, i),
        Some(Kind::Modal(i)) => modal(ctx, rec, i),
        Some(Kind::Spectrum(i)) => spectrum(ctx, rec, i),
        Some(Kind::History(i)) => super::history::history_case(ctx, rec, i),
        Some(Kind::Buckling(i)) => super::history::buckling_case(ctx, rec, i),
        None => {
            // A case with no TYPE record before.
            rec.unknown_value("LOADCASE", &name, &mut ctx.report);
            rec.take_all();
        }
    }
}

/// Full load and final-state saving already have the model's defaults. A displacement-controlled
/// case with no explicit saved steps uses the model's implicit path settings.
fn pushover(ctx: &mut Ctx, rec: &mut Rec, ci: usize, name: &str) {
    match rec.peek_text("LOADCONTROL") {
        None => {}
        Some("Full") => ctx.model.load_cases[ci].nonlinear.as_mut().unwrap().control = None,
        Some(application) => {
            rec.take_text("LOADCONTROL");
            let control = displacement_control(ctx, rec, application);
            match control {
                Ok(control) => {
                    ctx.model.load_cases[ci].nonlinear.as_mut().unwrap().control = Some(control)
                }
                Err(reason) => ctx.report.drop(
                    "case.nonlinear.control",
                    "nonlinear displacement control",
                    reason,
                    Some(name),
                ),
            }
        }
    }
    match rec.peek_text("RESULTSSAVED") {
        Some("Multiple") => {
            let save = saved_steps(rec, &ctx.units, &mut ctx.report);
            if let Some(save) = save {
                ctx.model.load_cases[ci].nonlinear.as_mut().unwrap().save = Some(save);
            } else {
                ctx.report.drop(
                    "case.nonlinear.save",
                    "multiple saved states",
                    "multiple states require valid step counts and a positive-only option",
                    Some(name),
                );
            }
        }
        Some("Final") => {
            let nonlinear = ctx.model.load_cases[ci].nonlinear.as_mut().unwrap();
            nonlinear.save = None;
            if nonlinear.control.is_some() {
                rec.take_text("RESULTSSAVED");
            }
        }
        _ => {}
    }

    let scheme = rec.peek_text("SOLUTIONSCHEME");
    let changed_scheme = scheme.filter(|&value| value != "Iterative Events");
    crate::core::cases::nonlinear_settings(
        &mut ctx.report,
        name,
        [
            ("MAXTOTALSTEPS", rec.peek_text("MAXTOTALSTEPS"), 200.0),
            ("MAXNULLSTEPS", rec.peek_text("MAXNULLSTEPS"), 50.0),
            ("MAXITERCS", rec.peek_text("MAXITERCS"), 10.0),
            ("MAXITERNR", rec.peek_text("MAXITERNR"), 40.0),
            ("ITERCONVTOL", rec.peek_text("ITERCONVTOL"), 1e-4),
        ],
        changed_scheme.map(|value| ("SOLUTIONSCHEME", value)),
    );
}

fn displacement_control(
    ctx: &mut Ctx,
    rec: &mut Rec,
    application: &str,
) -> Result<CaseControl, &'static str> {
    let kind = rec.take_text("DISPLTYPE");
    let measure = rec.take_text("MONITOREDDISPL");
    let target = rec.take_number_as("DISPLMAG", Dim::Length, &ctx.units, &mut ctx.report);
    let dof = rec.take_text("DOF");
    let label = rec.take("JOINT");
    if application != "Displacement" {
        return Err("the load application is unrecognized; the case uses load control");
    }
    let kind = match kind {
        Some("Monitored") => ControlKind::Displacement,
        Some("Conjugate") => ControlKind::Conjugate,
        _ => {
            return Err("the displacement control type is unrecognized; the case uses load control")
        }
    };
    if measure != Some("Joint") {
        return Err("only joint displacement has a known text mapping; the case uses load control");
    }
    let dof = match dof {
        Some("U1") => JointDof::UX,
        Some("U2") => JointDof::UY,
        Some("U3") => JointDof::UZ,
        _ => return Err(
            "only translational control DOFs have a known text mapping; the case uses load control",
        ),
    };
    let joint = label.as_deref().and_then(|tokens| match tokens {
        [point, story] => ctx
            .story_index
            .get(story.as_str())
            .and_then(|&si| ctx.geo.joints.get(&(point.as_str().to_string(), si))),
        _ => None,
    });
    let (Some(joint), Some(target)) = (joint, target.filter(|t| t.is_finite())) else {
        return Err("the monitored joint or signed target is missing or invalid; the case uses load control");
    };
    // The target is an increment from the case's start, including when the case continues another one.
    Ok(CaseControl {
        kind,
        joint: Some(joint.clone()),
        dof: Some(dof),
        monitor: None,
        target,
    })
}

fn saved_steps(
    rec: &mut Rec,
    units: &crate::units::Units,
    report: &mut crate::Report,
) -> Option<SaveSteps> {
    rec.take_text("RESULTSSAVED");
    let limits = ["MINSAVED", "MAXSAVED"].map(|key| {
        rec.take_number(key, units, report)
            .filter(|n| *n >= 1.0 && *n < usize::MAX as f64 && n.fract() == 0.0)
            .map(|n| n as usize)
    });
    let positive_only = if rec.has("POSITIVEONLY") {
        rec.take_yes("POSITIVEONLY", report)
    } else {
        // Positive increments only is the text's default for multiple states.
        Some(true)
    };
    match (limits, positive_only) {
        ([Some(min_steps), Some(max_steps)], Some(positive_only)) if max_steps >= min_steps => {
            Some(SaveSteps {
                min_steps,
                max_steps,
                positive_only,
            })
        }
        _ => None,
    }
}

/// Read the starting stiffness of a linear static or modal case and the continuation of a nonlinear
/// static case. A modal case can also select a different mass source.
fn start(ctx: &mut Ctx, rec: &mut Rec, name: &str, kind: Kind) {
    if matches!(kind, Kind::History(_) | Kind::Buckling(_)) {
        return;
    }
    let init = rec.take_text("INITCOND");
    let predecessor = init.filter(|v| !matches!(*v, "NONE" | "PRESET"));
    let stiffness = if init == Some("NONE") {
        CaseStiffness::Unstressed
    } else {
        CaseStiffness::Model
    };
    let supports_unstressed = match kind {
        Kind::Static(i) => {
            let c = &mut ctx.model.load_cases[i];
            let predecessor = predecessor.map(|id| Id(id.to_string()));
            if let Some(n) = &mut c.nonlinear {
                if predecessor.is_some() {
                    n.continue_from = predecessor;
                }
                false
            } else {
                c.stiffness_from = predecessor;
                c.stiffness = stiffness;
                true
            }
        }
        Kind::Staged(i) => {
            let staged = &mut ctx.cases.staged[i];
            staged.continue_from = predecessor.map(|id| Id(id.to_string()));
            // Its place among the load cases is after the case it starts from (`order_static_cases`).
            let n = ctx
                .model
                .load_cases
                .iter_mut()
                .find(|c| c.id.0 == staged.name)
                .and_then(|c| c.nonlinear.as_mut());
            if let Some(n) = n {
                n.continue_from = staged.continue_from.clone();
            }
            true
        }
        Kind::Modal(i) => {
            let m = &mut ctx.cases.modals[i];
            m.case.stiffness = stiffness;
            m.case.stiffness_from = predecessor.map(|id| Id(id.to_string()));
            m.initial_line = rec.record.line;
            true
        }
        Kind::Spectrum(_) => {
            if let Some(predecessor) = predecessor {
                rec.unknown_value("INITCOND", predecessor, &mut ctx.report);
            }
            false
        }
        Kind::History(_) | Kind::Buckling(_) => unreachable!(),
    };
    if !supports_unstressed && stiffness == CaseStiffness::Unstressed && ctx.model.p_delta.is_some()
    {
        ctx.report.drop(
            "case.unstressed",
            "INITCOND \"NONE\" under P-Delta",
            "the case runs on the P-Delta stiffness, not the unstressed one",
            Some(name),
        );
    }
    let Some(m) = rec.take_text("MASSSOURCE") else {
        return;
    };
    // A nonlinear case's mass "from the previous case" (the program's own spelling): no effect on a static case.
    if m == "Previous" && matches!(kind, Kind::Static(_) | Kind::Staged(_)) {
        return;
    }
    if !ctx.options.has_source(m) {
        rec.unknown_value("MASSSOURCE", m, &mut ctx.report);
        return;
    }
    match kind {
        Kind::Modal(i) if ctx.options.sources.len() > 1 => {
            ctx.cases.modals[i].case.mass_source = Some(Id(m.to_string()));
        }
        _ => {}
    }
}

/// `LOADPAT "pat" SF f` of a linear static case; an acceleration load is reported.
fn static_loads(ctx: &mut Ctx, rec: &mut Rec, ci: usize) {
    // A nonlinear static case names a modal case on its type's line (`MODALCASE "Modal"`):
    // it has no effect on a static case's own loads.
    rec.take_text("MODALCASE");
    if rec.has("NLGEOMTYPE") {
        let case = &mut ctx.model.load_cases[ci];
        match rec.choose("NLGEOMTYPE", &mut ctx.report) {
            Some(value @ ("PDelta" | "LargeDispl")) => {
                // The cracked option may be on a later record of this case.
                let geometry = p_delta_geometry(
                    &mut ctx.report,
                    &case.id.0,
                    value == "LargeDispl",
                    case.nonlinear.is_some() && !rec.cracked_controls,
                    true,
                );
                if let Some(nonlinear) = &mut case.nonlinear {
                    nonlinear.geometry = geometry;
                }
            }
            Some(_) => {}
            None => {
                ctx.cases.left.insert(case.id.0.clone());
            }
        }
    }
    // Each SF belongs to the ACCEL or LOADPAT before it.
    rec.group_by(&["ACCEL", "LOADPAT"]);
    if let Some(dir) = rec.take_text("ACCEL") {
        rec.take_number("SF", &ctx.units, &mut ctx.report);
        ctx.report.drop(
            "case.accel.static",
            &format!("ACCEL \"{dir}\" in a linear static case"),
            "acceleration loads in a linear static case are not applied",
            rec.object.as_deref(),
        );
    }
    while rec.has("LOADPAT") {
        let p = rec.take_text("LOADPAT").unwrap_or("").to_string();
        let scale = rec
            .take_number("SF", &ctx.units, &mut ctx.report)
            .unwrap_or(1.0);
        if ctx.patterns.contains_key(&p) {
            ctx.model.load_cases[ci].loads.push(PatternLoad {
                pattern: Id(p),
                scale,
            });
        } else {
            rec.unknown_value("LOADPAT", &p, &mut ctx.report);
        }
    }
    rec.end_groups();
}

/// A modal case's records: `MAXMODES`, the Eigen shift and cut-off (reported when not 0), and a Ritz case's
/// starting loads in order (`ACCEL "UX"` or `LOADPAT "pat"`, each with its `MAXCYC`).
fn modal(ctx: &mut Ctx, rec: &mut Rec, mi: usize) {
    let report = &mut ctx.report;
    if let Some(n) = rec.take_number("MAXMODES", &ctx.units, report) {
        ctx.cases.modals[mi].case.modes = n.max(0.0).round() as usize;
    }
    for key in ["EIGENSHIFTFREQ", "EIGENCUTOFF"] {
        if let Some(v) = rec
            .take_number(key, &ctx.units, report)
            .filter(|v| *v != 0.0)
        {
            report.drop(
                "case.modal.shift",
                &format!("{key} {v}"),
                "the modes are found from the lowest frequency up, with no shift or cut-off",
                rec.object.as_deref(),
            );
        }
    }
    let ritz = ctx.cases.modals[mi].case.kind == ModalType::Ritz;
    // Each MAXCYC belongs to the start (ACCEL or LOADPAT) before it.
    rec.group_by(&["ACCEL", "LOADPAT"]);
    loop {
        let mut start = RitzStart {
            accel: None,
            pattern: None,
            cycles: 0,
            loads: None,
        };
        if rec.has("ACCEL") {
            let Some(v) = rec.choose_or_drop("ACCEL", &mut ctx.report) else {
                // A start not read: its own cycles go with it.
                rec.take_number("MAXCYC", &ctx.units, &mut ctx.report);
                continue;
            };
            start.accel = match v {
                "UX" => Some(Direction::UX),
                "UY" => Some(Direction::UY),
                "UZ" => Some(Direction::UZ),
                "RX" => Some(Direction::RX),
                "RY" => Some(Direction::RY),
                "RZ" => Some(Direction::RZ),
                _ => {
                    rec.unknown_value("ACCEL", v, &mut ctx.report);
                    None
                }
            };
        } else if rec.has("LOADPAT") {
            let p = rec.take_text("LOADPAT").unwrap_or("");
            if ctx.patterns.contains_key(p) {
                start.pattern = Some(Id(p.to_string()));
            } else {
                rec.unknown_value("LOADPAT", p, &mut ctx.report);
            }
        } else {
            break;
        }
        if let Some(n) = rec.take_number("MAXCYC", &ctx.units, &mut ctx.report) {
            start.cycles = n.max(0.0).round() as usize;
        }
        if !ritz {
            // A starting load on an Eigen case: not used by the program either.
            ctx.report.ignore(
                "case.modal.eigen-start",
                "a starting load on an Eigen case: not used",
                1,
            );
        } else if start.accel.is_some() || start.pattern.is_some() {
            ctx.cases.modals[mi].case.starts.push(start);
        }
    }
    rec.end_groups();
}

/// A response spectrum case's records: `MODALCASE`, its accelerations (`ACCEL "U1"` with `FUNC` and `SF`,
/// an acceleration), `MODECOMBO` (missing: CQC), `DIRCOMBO` (missing: SRSS) with `DIRSF` (the absolute rule's
/// factor, missing: 1), `MODALDAMPTYPE "Constant"` with `CONSTDAMP`, and `ECCENRATIOTYPICAL`.
fn spectrum(ctx: &mut Ctx, rec: &mut Rec, si: usize) {
    if let Some(m) = rec.take_text("MODALCASE") {
        ctx.cases.spectra[si].case.modal = Some(Id(m.to_string()));
    }
    // FUNC, SF and ANGLE belong to the ACCEL before them.
    rec.group_by(&["ACCEL"]);
    while rec.has("ACCEL") {
        let dir = dynamic_accel(rec, &mut ctx.report);
        let function = rec.take_text("FUNC").map(str::to_string);
        let scale = rec
            .take_number_as("SF", Dim::Accel, &ctx.units, &mut ctx.report)
            .unwrap_or(1.0);
        let angle = rec
            .take_number("ANGLE", &ctx.units, &mut ctx.report)
            .unwrap_or(0.0);
        let name = ctx.cases.spectra[si].case.id.0.clone();
        // No function: what the program writes for a load whose function it did not read;
        // the load adds nothing.
        let Some(function) = function else {
            ctx.report.drop(
                "case.spectrum.no-function",
                "response spectrum loads without a function",
                "the load is left out (it adds nothing)",
                Some(&name),
            );
            continue;
        };
        let known = ctx.cases.functions.iter().any(|f| f.id.0 == function);
        let mut unread = dir.is_none();
        if !known {
            if !ctx.uses_held("function", &function, &name) {
                rec.unknown_value("FUNC", &function, &mut ctx.report);
                unread = true;
            }
            ctx.cases.spectra[si].ok = false;
        }
        if unread {
            // An unknown direction or function (reported as unknown): the case cannot run as given.
            ctx.report.drop(
                "case.spectrum.unread",
                "response spectrum cases with an acceleration direction or function not read",
                "left out",
                Some(&name),
            );
        }
        let Some(dir) = dir else {
            ctx.cases.spectra[si].ok = false;
            continue;
        };
        ctx.cases.spectra[si].case.loads.push(SpectrumLoad {
            dir,
            function: Id(function),
            scale,
            angle,
        });
    }
    rec.end_groups();
    let report = &mut ctx.report;
    let c = &mut ctx.cases.spectra[si].case;
    match rec.choose("MODECOMBO", report) {
        Some("SRSS") => c.modal_combination = ModalCombination::Srss,
        Some("ABS") => c.modal_combination = ModalCombination::Absolute,
        _ => {}
    }
    match rec.choose("DIRCOMBO", report) {
        Some("ABS") => c.directional_combination = DirectionalCombination::Absolute,
        Some("CQC3") => c.directional_combination = DirectionalCombination::Cqc3,
        _ => {}
    }
    if let Some(f) = rec.take_number("DIRSF", &ctx.units, report) {
        c.abs_factor = f;
    }
    if let Some(kind) = rec
        .choose("MODALDAMPTYPE", report)
        .filter(|v| *v != "Constant")
    {
        rec.unknown_value("MODALDAMPTYPE", kind, report);
    }
    if let Some(d) = rec.take_number("CONSTDAMP", &ctx.units, report) {
        c.damping = d;
    }
    if let Some(e) = rec.take_number("ECCENRATIOTYPICAL", &ctx.units, report) {
        // The program takes the ratio's size: -0.05 gives the results of 0.05.
        c.eccentricity = e.abs();
        if e < 0.0 {
            let id = c.id.0.clone();
            ctx.report.note(format!(
                "spectrum case {id}: eccentricity ratio {e} read as {}: the program that wrote the file takes its size",
                e.abs()
            ));
        }
    }
}

pub(super) fn dynamic_accel(rec: &mut Rec, report: &mut crate::Report) -> Option<Accel> {
    match rec.choose_or_drop("ACCEL", report)? {
        "U1" => Some(Accel::X),
        "U2" => Some(Accel::Y),
        "U3" => Some(Accel::Z),
        v => {
            rec.unknown_value_dropped("ACCEL", v, report);
            None
        }
    }
}

pub(super) fn combo(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    rec.object = Some(name.clone());
    let i = match ctx.cases.combo_index.get(&name) {
        Some(&i) => i,
        None => {
            ctx.cases
                .combo_index
                .insert(name.clone(), ctx.cases.combos.len());
            ctx.cases.combos.push(RawCombo {
                name: name.clone(),
                kind: None,
                left: false,
                items: Vec::new(),
            });
            ctx.cases.combos.len() - 1
        }
    };
    // One mode of a modal case (`MODENUMBER`): reported by its rule; the combination is left out.
    if rec.has("MODENUMBER") {
        ctx.cases.combos[i].left = true;
    }
    if rec.has("TYPE") {
        match rec.choose("TYPE", &mut ctx.report) {
            Some("Linear Add") => ctx.cases.combos[i].kind = Some(ComboType::LinearAdd),
            Some("Envelope") => ctx.cases.combos[i].kind = Some(ComboType::Envelope),
            Some("SRSS") => ctx.cases.combos[i].kind = Some(ComboType::Srss),
            _ => ctx.cases.combos[i].left = true,
        }
    }
    // Each SF belongs to the LOADCASE or LOADCOMBO before it.
    rec.group_by(&["LOADCASE", "LOADCOMBO"]);
    loop {
        let (is_combo, target) = if rec.has("LOADCASE") {
            (false, rec.take_text("LOADCASE"))
        } else if rec.has("LOADCOMBO") {
            (true, rec.take_text("LOADCOMBO"))
        } else {
            break;
        };
        let scale = rec
            .take_number("SF", &ctx.units, &mut ctx.report)
            .unwrap_or(1.0);
        ctx.cases.combos[i]
            .items
            .push((is_combo, target.unwrap_or("").to_string(), scale));
    }
    rec.end_groups();
}

/// Cracked cases that the import makes linear: the modal and buckling cases on their stiffness are on the model's.
pub(super) fn not_on_cracked(ctx: &mut Ctx, linear: &[Id]) {
    let modals = (ctx.cases.modals.iter_mut()).map(|m| (&m.case.id, &mut m.case.stiffness_from));
    let buckling =
        (ctx.cases.buckling.iter_mut()).map(|b| (&b.case.id, &mut b.case.stiffness_from));
    for (id, from) in modals.chain(buckling) {
        if let Some(cracked) = from.take_if(|from| linear.contains(from)) {
            ctx.report
                .note(crate::core::cracking::on_the_models_stiffness(id, &cracked));
        }
    }
}

pub(super) fn remove_unsupported_static(ctx: &mut Ctx) {
    ctx.model
        .load_cases
        .retain(|case| !ctx.cases.left.contains(&case.id.0));
}

/// Modal cases, spectrum cases with the functions they use, then combinations:
/// those naming a case or combination left out (or not in the file) are left out too and reported; the
/// rest go into the model in the file's order.
pub(super) fn finish(ctx: &mut Ctx) {
    validate_time_functions(ctx);
    let mut spectra = std::mem::take(&mut ctx.cases.spectra);
    // Functions OSAB cannot hold as given (a table without points or with periods not increasing, a code
    // spectrum without its values, such as a KDS one with S 0), with the cases using them.
    let mut functions = std::mem::take(&mut ctx.cases.functions);
    // A function from a file the text only names: the extra file's points (the program's own values).
    for f in functions
        .iter_mut()
        .filter(|f| f.points.is_empty() && ctx.cases.from_file.contains(&f.id.0))
    {
        let Some(e) = ctx.extra.as_ref().and_then(|x| x.function(&f.id.0)) else {
            continue;
        };
        f.points = e.points.clone();
        let zero = f.points.iter().all(|p| p[1] == 0.0);
        ctx.report.note(if zero {
            format!(
                "spectrum function {} (read from a file): the extra file's {} points are all zero: the program that wrote the file has \
                 no values for it (its file is not at hand there), so its cases carry no load, as they do there",
                f.id, f.points.len()
            )
        } else {
            format!(
                "spectrum function {} (read from a file): its {} points from the extra file",
                f.id,
                f.points.len()
            )
        });
    }
    // The program reads no TL of a KDS function from a text: it takes 5 s.
    let mut moved = 0;
    for k in functions.iter_mut().filter_map(|f| f.kds41_17_00.as_mut()) {
        if k.tl != 5.0 {
            k.tl = 5.0;
            moved += 1;
        }
    }
    if moved > 0 {
        ctx.report.note(format!(
            "{moved} KDS spectrum functions take TL 5 s, not the TL written: the program that wrote the file does not read it from a text"
        ));
    }
    let bad: HashSet<String> = functions
        .iter()
        .filter(|f| match &f.asce7_16 {
            Some(a) => !(a.ss > 0.0 && a.s1 > 0.0 && a.tl > 0.0),
            None if f.is_code() => {
                osab_solver::spectrum::validate(std::slice::from_ref(*f), &[], false, &|_| false)
                    .is_err()
            }
            None => f.points.is_empty() || f.points.windows(2).any(|w| w[1][0] <= w[0][0]),
        })
        .map(|f| f.id.0.clone())
        .collect();
    for f in functions.iter().filter(|f| bad.contains(&f.id.0)) {
        ctx.report.drop(
            "function.spectrum.points",
            "spectrum functions without points or with periods that do not increase (or a code spectrum without its values, such as S 0)",
            "left out with the cases using them",
            Some(&f.id.0),
        );
    }
    functions.retain(|f| !bad.contains(&f.id.0));
    for s in spectra.iter_mut().filter(|s| s.ok) {
        if s.case.loads.iter().any(|l| bad.contains(&l.function.0)) {
            s.ok = false;
            ctx.report.drop(
                "case.spectrum.function",
                "response spectrum cases using a function left out",
                "left out",
                Some(&s.case.id.0),
            );
        }
    }
    order_static_cases(&mut ctx.model, &mut ctx.report);
    finish_modals(ctx);
    let first = ctx.model.first_modal().map(|m| m.id.clone());
    let mut runs: HashSet<String> = ctx
        .model
        .load_cases
        .iter()
        .map(|c| c.id.0.clone())
        .collect();
    let mut used: HashSet<String> = HashSet::new();
    for mut s in spectra {
        if !s.ok {
            continue; // reported with what it uses
        }
        if ctx.model.modal_of(&s.case).is_none() {
            ctx.report.drop(
                "case.spectrum.modal",
                "response spectrum cases on a modal case left out",
                "left out",
                Some(&s.case.id.0),
            );
            continue;
        }
        if s.case.modal == first {
            s.case.modal = None;
        }
        if s.case.loads.is_empty() {
            ctx.report.note(format!(
                "response spectrum case {} has no accelerations: left out",
                s.case.id
            ));
            continue;
        }
        used.extend(s.case.loads.iter().map(|l| l.function.0.clone()));
        runs.insert(s.case.id.0.clone());
        ctx.model.spectrum_cases.push(s.case);
    }
    let unused_spectra = functions.iter().filter(|f| !used.contains(&f.id.0)).count();
    ctx.model.spectrum_functions = functions
        .into_iter()
        .filter(|f| used.contains(&f.id.0))
        .collect();
    super::history::finish_cases(ctx);
    retain_used_time_functions(ctx, unused_spectra);
}

/// After staged cases are resolved and validated: settle load combinations and case counts.
pub(super) fn finish_combos(ctx: &mut Ctx) {
    let mut runs: HashSet<String> = ctx
        .model
        .load_cases
        .iter()
        .map(|c| c.id.0.clone())
        .collect();
    runs.extend(ctx.model.spectrum_cases.iter().map(|c| c.id.0.clone()));
    runs.extend(ctx.model.history_cases.iter().map(|c| c.id.0.clone()));
    combos(ctx, &runs);
    crate::core::on_cracked::combinations(&mut ctx.model, &mut ctx.report);
    ctx.model.tidy_case_set();
    for (k, n) in [
        ("modal cases", ctx.model.modal_cases().len()),
        ("spectrum cases", ctx.model.spectrum_cases.len()),
        ("spectrum functions", ctx.model.spectrum_functions.len()),
    ] {
        if n > 0 {
            ctx.report.count(k, n);
        }
    }
}

fn retain_used_time_functions(ctx: &mut Ctx, unused_spectra: usize) {
    let used: HashSet<_> = ctx
        .model
        .history_cases
        .iter()
        .flat_map(|case| &case.loads)
        .filter_map(|load| load.function.as_ref())
        .collect();
    let read = ctx.model.time_functions.len();
    ctx.model.time_functions.retain(|f| used.contains(&f.id));
    let kept = ctx.model.time_functions.len();
    let unused_time = ctx.cases.unused_time_functions + read - kept;
    let reason = match (unused_spectra > 0, unused_time > 0) {
        (true, true) => "a spectrum or time function no converted case uses: no effect",
        (true, false) => "a spectrum function no converted case uses: no effect",
        (false, true) => "a time function no converted case uses: no effect",
        (false, false) => "",
    };
    if unused_spectra + unused_time > 0 {
        ctx.report
            .ignore("function.unused", reason, unused_spectra + unused_time);
    }
    if kept > 0 {
        ctx.report.count("time functions", kept);
    }
}

fn finish_modals(ctx: &mut Ctx) {
    let model = &mut ctx.model;
    if model.p_delta.is_none() {
        for c in &mut model.load_cases {
            c.stiffness = CaseStiffness::Model;
        }
    }
    let gives_stiffness: HashSet<_> = model
        .load_cases
        .iter()
        .filter(|c| c.nonlinear.is_some() || c.cracked.is_some())
        .map(|c| &c.id)
        .collect();
    for RawModal {
        mut case,
        initial_line,
    } in std::mem::take(&mut ctx.cases.modals)
    {
        if let Some(id) = &case.stiffness_from {
            if !gives_stiffness.contains(id) && ctx.cases.cracked_names.contains(&id.0) {
                ctx.report.drop(
                    "case.modal.initial",
                    "modal cases starting from a long-term cracked case",
                    "that case is the linear sum of its loads here: left out",
                    Some(&case.id.0),
                );
                continue;
            }
            if !gives_stiffness.contains(id) {
                ctx.report.unknown(
                    initial_line,
                    "value",
                    "LOAD CASES",
                    "LOADCASE",
                    "INITCOND",
                    &id.0,
                    "default used",
                );
                case.stiffness_from = None;
            }
        }
        if case.modes == 0 {
            ctx.report.drop(
                "case.modal.empty",
                "a modal case with no modes",
                "left out",
                Some(&case.id.0),
            );
        } else if case.kind == ModalType::Ritz && case.starts.is_empty() {
            ctx.report.drop(
                "case.modal.empty",
                "a Ritz case without starting loads",
                "it gives no vectors: left out",
                Some(&case.id.0),
            );
        } else {
            if model.p_delta.is_none() {
                case.stiffness = CaseStiffness::Model;
            }
            model.modal_cases.push(case);
        }
    }
    // A lone modal case using the default source needs no mass source reference.
    if let ([case], Some(default)) = (&mut model.modal_cases[..], model.mass_sources.first()) {
        if case.mass_source == default.id {
            case.mass_source = None;
        }
    }
}

fn combos(ctx: &mut Ctx, runs: &HashSet<String>) {
    let combos = std::mem::take(&mut ctx.cases.combos);
    let mut left: HashSet<&str> = combos
        .iter()
        .filter(|c| c.left || c.kind.is_none())
        .map(|c| c.name.as_str())
        .collect();
    for c in combos.iter().filter(|c| !c.left && c.kind.is_none()) {
        ctx.report
            .note(format!("combination {} has no type: left out", c.name));
    }
    let names: HashSet<&str> = combos.iter().map(|c| c.name.as_str()).collect();
    loop {
        let more: Vec<&str> = combos
            .iter()
            .filter(|c| !left.contains(c.name.as_str()))
            .filter(|c| {
                c.items.iter().any(|(is_combo, t, _)| {
                    if *is_combo {
                        !names.contains(t.as_str()) || left.contains(t.as_str())
                    } else {
                        !runs.contains(t)
                    }
                })
            })
            .map(|c| c.name.as_str())
            .collect();
        if more.is_empty() {
            break;
        }
        for c in more {
            ctx.report.drop(
                "combo.uses-left-out",
                "combinations of a case or combination left out",
                "left out",
                Some(c),
            );
            left.insert(c);
        }
    }
    for c in &combos {
        if left.contains(c.name.as_str()) {
            continue;
        }
        if c.items.is_empty() {
            ctx.report
                .note(format!("combination {} has no items: left out", c.name));
            continue;
        }
        ctx.model.load_combinations.push(LoadCombination {
            id: Id(c.name.clone()),
            kind: c.kind.expect("a combination with a type"),
            of: None,
            items: c
                .items
                .iter()
                .map(|(is_combo, t, scale)| ComboItem {
                    case: (!is_combo).then(|| Id(t.clone())),
                    combo: is_combo.then(|| Id(t.clone())),
                    scale: *scale,
                })
                .collect(),
        });
    }
}
