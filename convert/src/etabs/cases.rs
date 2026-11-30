//! Load cases, the modal case, response spectrum cases with their functions, and load combinations.
//!
//! Linear static cases, modal cases (Eigen and Ritz) and response spectrum cases are converted; a case of
//! another type is left out and reported. OSAB has one modal case: the one most spectrum cases use (the first
//! that converts when none does), the others are left out with the spectrum cases on them. Every
//! combination that uses a case or combination left out is left out too.

use std::collections::{HashMap, HashSet};

use osab_solver::model::{
    Accel as Direction, ComboItem, ComboType, LoadCase, LoadCombination, ModalCase, ModalType,
    PatternLoad, RitzStart,
};
use osab_solver::spectrum::{
    Accel, Asce716, Asce722, DirectionalCombination, Kds41, ModalCombination, SiteClass,
    SpectrumCase, SpectrumFunction, SpectrumLoad,
};
use osab_solver::Id;

use super::import::Ctx;
use crate::rules::Rec;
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
    Modal(usize),
    Spectrum(usize),
}

struct RawSpectrum {
    case: SpectrumCase,
    /// The modal case it runs on (`MODALCASE`).
    modal: String,
    /// False when a function it uses is left out (reported then).
    ok: bool,
}

#[derive(Default)]
pub(super) struct Cases {
    /// Cases left out (their type is not converted): their further records are taken whole.
    pub left: HashSet<String>,
    kinds: HashMap<String, Kind>,
    modals: Vec<ModalCase>,
    spectra: Vec<RawSpectrum>,
    /// Spectrum functions (table ones), in the file's order.
    functions: Vec<SpectrumFunction>,
    /// Functions of other kinds (history, power spectral density, steady state, a code spectrum): their
    /// further records are taken whole.
    other_functions: HashSet<String>,
    /// Spectrum functions read from a file the text only names.
    from_file: HashSet<String>,
    pub combos: Vec<RawCombo>,
    pub combo_index: HashMap<String, usize>,
}

impl Cases {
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
    if rec.has("FUNCTYPE") {
        if rec.choose("FUNCTYPE", &mut ctx.report) != Some("SPECTRUM") {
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
            // spectrum, SMS and SM1), measured 2026-11-26 in the program's texts.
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
            // gives a function of zeros there, measured 2026-11-26), so the zone is not kept.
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

pub(super) fn case(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    rec.object = Some(name.clone());
    if ctx.cases.left.contains(&name) {
        rec.take_all();
        return;
    }
    if rec.has("TYPE") {
        let ty = rec.choose("TYPE", &mut ctx.report);
        let modal = |kind| ModalCase {
            id: Id(name.clone()),
            modes: 12,
            kind,
            starts: Vec::new(),
        };
        let c = &mut ctx.cases;
        if !c.kinds.contains_key(&name) {
            let kind = match ty {
                Some("Linear Static") | Some("Nonlinear Static") => {
                    ctx.model.load_cases.push(LoadCase {
                        id: Id(name.clone()),
                        ..Default::default()
                    });
                    Kind::Static(ctx.model.load_cases.len() - 1)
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
                        },
                        modal: String::new(),
                        ok: true,
                    });
                    Kind::Spectrum(c.spectra.len() - 1)
                }
                _ => {
                    c.left.insert(name);
                    rec.take_all();
                    return;
                }
            };
            c.kinds.insert(name.clone(), kind);
        }
        start(ctx, rec, &name);
    }
    match ctx.cases.kinds.get(&name).copied() {
        Some(Kind::Static(i)) => {
            super::cracking::case(ctx, rec, i);
            static_loads(ctx, rec, i)
        }
        Some(Kind::Modal(i)) => modal(ctx, rec, i),
        Some(Kind::Spectrum(i)) => spectrum(ctx, rec, i),
        None => {
            // A case with no TYPE record before.
            rec.unknown_value("LOADCASE", &name, &mut ctx.report);
            rec.take_all();
        }
    }
}

/// The start of a case: `INITCOND` and `MASSSOURCE`. `"PRESET"` runs on the P-Delta stiffness when the
/// model has P-Delta, `"NONE"` on the unstressed stiffness (measured on modal cases, b70_ritz); OSAB puts
/// every case on the P-Delta stiffness, so a `"NONE"` case under P-Delta is reported. A case naming a mass
/// source other than the default is reported: OSAB has one mass source.
fn start(ctx: &mut Ctx, rec: &mut Rec, name: &str) {
    let init = rec.choose("INITCOND", &mut ctx.report);
    if init == Some("NONE") && ctx.model.p_delta.is_some() {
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
    if m == "Previous" {
        return;
    }
    if ctx.options.default_source() == Some(m) {
        return;
    }
    if ctx.options.has_source(m) {
        ctx.report.drop(
            "case.mass-source.other",
            &format!("MASSSOURCE \"{m}\""),
            "OSAB has one mass source: the default one used",
            Some(name),
        );
    } else {
        rec.unknown_value("MASSSOURCE", m, &mut ctx.report);
    }
}

/// `LOADPAT "pat" SF f` of a linear static case; an acceleration load is reported.
fn static_loads(ctx: &mut Ctx, rec: &mut Rec, ci: usize) {
    // A nonlinear static case names a modal case on its type's line (`MODALCASE "Modal"`, measured in the
    // program's text, study S1): it has no effect on a static case's own loads.
    rec.take_text("MODALCASE");
    // Its P-Delta (`NLGEOMTYPE "PDelta"`): reported by its rule, the case stays linear.
    rec.choose("NLGEOMTYPE", &mut ctx.report);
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
        ctx.cases.modals[mi].modes = n.max(0.0).round() as usize;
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
    let ritz = ctx.cases.modals[mi].kind == ModalType::Ritz;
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
            let Some(v) = rec.choose("ACCEL", &mut ctx.report) else {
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
            ctx.cases.modals[mi].starts.push(start);
        }
    }
    rec.end_groups();
}

/// A response spectrum case's records: `MODALCASE`, its accelerations (`ACCEL "U1"` with `FUNC` and `SF`,
/// an acceleration), `MODECOMBO` (missing: CQC), `DIRCOMBO` (missing: SRSS) with `DIRSF` (the absolute rule's
/// factor, missing: 1), `MODALDAMPTYPE "Constant"` with `CONSTDAMP`, and `ECCENRATIOTYPICAL`.
fn spectrum(ctx: &mut Ctx, rec: &mut Rec, si: usize) {
    if let Some(m) = rec.take_text("MODALCASE") {
        ctx.cases.spectra[si].modal = m.to_string();
    }
    // FUNC, SF and ANGLE belong to the ACCEL before them.
    rec.group_by(&["ACCEL"]);
    while rec.has("ACCEL") {
        let dir = match rec.choose("ACCEL", &mut ctx.report) {
            Some("U1") => Some(Accel::X),
            Some("U2") => Some(Accel::Y),
            Some("U3") => Some(Accel::Z),
            Some(v) => {
                rec.unknown_value("ACCEL", v, &mut ctx.report);
                None
            }
            None => None,
        };
        let function = rec.take_text("FUNC").map(str::to_string);
        let scale = rec
            .take_number_as("SF", Dim::Accel, &ctx.units, &mut ctx.report)
            .unwrap_or(1.0);
        let angle = rec
            .take_number("ANGLE", &ctx.units, &mut ctx.report)
            .unwrap_or(0.0);
        let name = ctx.cases.spectra[si].case.id.0.clone();
        // No function: what the program writes for a load whose function it did not read (measured
        // 2026-11-20); the load adds nothing.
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
    rec.choose("MODALDAMPTYPE", report);
    if let Some(d) = rec.take_number("CONSTDAMP", &ctx.units, report) {
        c.damping = d;
    }
    if let Some(e) = rec.take_number("ECCENRATIOTYPICAL", &ctx.units, report) {
        // The program takes the ratio's size: -0.05 gives the results of 0.05 (measured 2026-11-27).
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

/// The modal case kept, the spectrum cases on it with the functions they use, then the combinations:
/// those naming a case or combination left out (or not in the file) are left out too and reported; the
/// rest go into the model in the file's order.
pub(super) fn finish(ctx: &mut Ctx) {
    let modals = std::mem::take(&mut ctx.cases.modals);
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
    // The program reads no TL of a KDS function from a text: it takes 5 s (measured 2026-11-26, twice).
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
    // The modal case: the one most spectrum cases use, else the first that converts.
    let converts =
        |m: &ModalCase| m.modes > 0 && (m.kind == ModalType::Eigen || !m.starts.is_empty());
    let uses = |m: &ModalCase| spectra.iter().filter(|s| s.ok && s.modal == m.id.0).count();
    let mut kept: Option<&ModalCase> = None;
    for m in modals.iter().filter(|m| converts(m)) {
        if kept.is_none_or(|k| uses(m) > uses(k)) {
            kept = Some(m);
        }
    }
    for m in &modals {
        if !converts(m) {
            let (what, effect) = if m.modes == 0 {
                ("a modal case with no modes", "left out")
            } else {
                (
                    "a Ritz case without starting loads",
                    "it gives no vectors: left out",
                )
            };
            ctx.report
                .drop("case.modal.empty", what, effect, Some(&m.id.0));
        } else if kept.is_some_and(|k| k.id != m.id) {
            ctx.report.drop(
                "case.modal.more",
                "modal cases besides the one kept",
                "OSAB has one modal case (the one most spectrum cases use): left out with its spectrum cases",
                Some(&m.id.0),
            );
        }
    }
    ctx.model.modal = kept.cloned();
    // Spectrum cases on the modal case kept.
    let mut runs: HashSet<String> = ctx
        .model
        .load_cases
        .iter()
        .map(|c| c.id.0.clone())
        .collect();
    let mut used: HashSet<String> = HashSet::new();
    for s in spectra {
        if !s.ok {
            continue; // reported with what it uses
        }
        if kept.map(|k| k.id.0.as_str()) != Some(s.modal.as_str()) {
            ctx.report.drop(
                "case.spectrum.modal",
                "response spectrum cases on a modal case left out",
                "left out",
                Some(&s.case.id.0),
            );
            continue;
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
    let unused = functions.iter().filter(|f| !used.contains(&f.id.0)).count();
    if unused > 0 {
        ctx.report.ignore(
            "function.unused",
            "a spectrum function no converted case uses: no effect",
            unused,
        );
    }
    ctx.model.spectrum_functions = functions
        .into_iter()
        .filter(|f| used.contains(&f.id.0))
        .collect();
    for (k, n) in [
        ("modal cases", usize::from(ctx.model.modal.is_some())),
        ("spectrum cases", ctx.model.spectrum_cases.len()),
        ("spectrum functions", ctx.model.spectrum_functions.len()),
    ] {
        if n > 0 {
            ctx.report.count(k, n);
        }
    }
    combos(ctx, &runs);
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
