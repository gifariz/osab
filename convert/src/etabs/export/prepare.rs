//! The model the exporter writes: the given model with what the text or the rules cannot hold yet taken out
//! (reported as not written, naming the task that will write it) and every value in the form the importer gives
//! back, so that importing the text returns exactly this model.

use std::collections::{HashMap, HashSet};

use osab_solver::axes::{area_axes, local_axes, Vec3};
use osab_solver::model::{
    AreaCardinal, AreaLoad, AreaMesh, AreaMeshWord, AreaPropertyType, Dimension, EndOffsets, Fix,
    FloorMesh, FrameKind, FrameLoad, JointMass, LoadDir, LoadPattern, MaterialType, MeshSetting,
    MeshSettings, MeshWord, Nonprismatic, NonprismaticSegment, PatternLoad, PatternType, Release,
    ShellType, SlabType, Spring, Story, Support, DOF_NAMES,
};
use osab_solver::model::{AutoLoad, MassLoad, ModalType, PDeltaMethod, WindPoint, WindSemiRigid};
use osab_solver::seismic::PeriodKind;
use osab_solver::{Id, Model};
use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::{json, Value};

use super::super::labels::{self, area_prefix, frame_prefix, Given};
use super::WRITTEN;
use crate::report::Report;
use crate::units::Units;
use crate::ExportOptions;

/// Top-level parts not written, with the task that will write them ("" when the format has no such data).
const LATER: &[(&str, &str)] = &[];

pub(crate) fn reason(task: &str) -> String {
    if task.is_empty() {
        "the text model has no such data".into()
    } else {
        "not written yet".into()
    }
}

/// Lists kept index-aligned with the model's: drops the items `keep` refuses from both.
fn retain<T>(list: &mut Vec<T>, given: &mut Vec<Option<String>>, mut keep: impl FnMut(&T) -> bool) {
    let flags: Vec<bool> = list.iter().map(&mut keep).collect();
    let mut k = 0;
    list.retain(|_| {
        k += 1;
        flags[k - 1]
    });
    if given.len() == flags.len() {
        let mut k = 0;
        given.retain(|_| {
            k += 1;
            flags[k - 1]
        });
    }
}

/// Takes the fields outside `allowed` off every item, reporting each kind of field (once per item holding a
/// value other than the default, `minimal` deserialised).
pub(crate) fn keep_fields<T: Serialize + DeserializeOwned>(
    list: &mut [T],
    part: &str,
    allowed: &[&str],
    tasks: &[(&str, &str)],
    minimal: Value,
    report: &mut Report,
) {
    let defaults: serde_json::Map<String, Value> = serde_json::from_value::<T>(minimal)
        .ok()
        .and_then(|d| serde_json::to_value(d).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    for item in list.iter_mut() {
        let Ok(Value::Object(mut v)) = serde_json::to_value(&*item) else {
            continue;
        };
        let extra: Vec<String> = v
            .iter()
            .filter(|(k, val)| !allowed.contains(&k.as_str()) && defaults.get(*k) != Some(*val))
            .map(|(k, _)| k.clone())
            .collect();
        if extra.is_empty() {
            continue;
        }
        for k in &extra {
            let task = tasks.iter().find(|t| t.0 == k).map_or("", |t| t.1);
            report.not_written(&format!("{part}[].{k}"), &reason(task), 1);
            match defaults.get(k) {
                Some(d) => v.insert(k.clone(), d.clone()),
                None => v.remove(k),
            };
        }
        if let Ok(back) = serde_json::from_value(Value::Object(v)) {
            *item = back;
        }
    }
}

fn pos(m: &Model) -> HashMap<Id, Vec3> {
    m.nodes
        .iter()
        .map(|n| (n.id.clone(), [n.x, n.y, n.z]))
        .collect()
}

/// The model the exporter writes, its labels (index-aligned) and the report so far.
pub fn prepared(model: &Model, opts: &ExportOptions) -> (Model, Given, Report) {
    let mut report = Report::default();
    let (mut m, reversed) = model.oriented();
    let mut given = match &opts.labels {
        Some(g)
            if g.nodes.len() == m.nodes.len()
                && g.frames.len() == m.frames.len()
                && g.links.len() == m.links.len()
                && g.areas.len() == m.areas.len() =>
        {
            g.clone()
        }
        Some(_) => {
            report
                .note("the labels given do not match the model's objects: labels worked out anew");
            Given::none(&m)
        }
        None => Given::none(&m),
    };
    if !reversed.is_empty() {
        report.note(format!(
            "{} frames given against the usual end order (end i lower, then at lower X, then at lower Y) are written in that order, their angle, releases, offsets and loads converted",
            reversed.len()
        ));
    }
    units(&m, &mut report);
    top_level(&mut m, &mut report);
    rigid_links(&mut m, &mut report);
    if m.links.is_empty() {
        given.links.clear();
    }
    cases_into_patterns(&mut m, &mut report);
    object_fields(&mut m, &mut report);
    trusses(&mut m, &mut report);
    mesh(&mut m, &mut report);
    materials(&mut m, &mut report);
    sections(&mut m, &mut given, &mut report);
    area_sections(&mut m, &mut given, &mut report);
    frames_and_areas(&mut m);
    duplicates(&mut m, &mut given, &mut report);
    orphan_loads(&mut m, &mut report);
    loads(&mut m, &mut report);
    supports_and_masses(&mut m, &mut report);
    mass_source(&mut m);
    p_delta(&mut m);
    spectrum_functions(&mut m, &mut report);
    dimension(&mut m);
    combinations(&mut m, &mut report);
    springs(&mut m);
    unused_joints(&mut m, &mut given, &mut report);
    modal(&mut m, &mut report);
    let story_z: HashMap<Id, f64> = m.stories.iter().map(|s| (s.id.clone(), s.z)).collect();
    stories(&mut m, &mut report);
    lateral(&mut m, &story_z, &mut report);
    grid(&mut m, &mut report);
    groups(&mut m, &mut report);
    cracking(&mut m, &mut report);
    (m, given, report)
}

/// The modal case: Eigen (`LOADCASE "Modal" TYPE "Modal - Eigen"`, `MAXMODES`) or Ritz with its starting loads
/// (`ACCEL "UX"` or `LOADPAT "p"`, each with its `MAXCYC`). A Ritz start on a pattern the export does not write
/// is taken off.
fn modal(m: &mut Model, report: &mut Report) {
    let patterns: HashSet<&Id> = m.load_patterns.iter().map(|p| &p.id).collect();
    let Some(c) = &mut m.modal else {
        return;
    };
    if c.kind != ModalType::Ritz {
        return;
    }
    let n = c.starts.len();
    c.starts
        .retain(|s| s.accel.is_some() || s.pattern.as_ref().is_some_and(|p| patterns.contains(p)));
    if c.starts.len() < n {
        report.not_written(
            "modal.starts (patterns not written)",
            &reason(""),
            n - c.starts.len(),
        );
    }
}

/// Loads named by case (files without patterns): after [`cases_into_patterns`] every case's loads are patterns
/// with scale factors, so a case times `scale` is those patterns times their factors times `scale`.
fn by_patterns(cases: &[osab_solver::model::LoadCase], loads: &mut Vec<MassLoad>) {
    let by_case: HashMap<&Id, &osab_solver::model::LoadCase> =
        cases.iter().map(|c| (&c.id, c)).collect();
    let mut out = Vec::new();
    for l in loads.drain(..) {
        match (&l.pattern, &l.case) {
            (None, Some(c)) => {
                if let Some(c) = by_case.get(c) {
                    out.extend(c.loads.iter().map(|p| MassLoad {
                        pattern: Some(p.pattern.clone()),
                        case: None,
                        scale: p.scale * l.scale,
                        loads: None,
                    }));
                }
            }
            _ => out.push(MassLoad { loads: None, ..l }),
        }
    }
    *loads = out;
}

/// P-Delta: written as the program's options (`PDELTA METHOD`, `PDELTA LOAD "p" FACTOR f`); loads named by case
/// become their patterns; no method: nothing written.
fn p_delta(m: &mut Model) {
    if m.p_delta
        .as_ref()
        .is_some_and(|p| p.method == PDeltaMethod::None)
    {
        m.p_delta = None;
    }
    let cases = m.load_cases.clone();
    if let Some(p) = &mut m.p_delta {
        by_patterns(&cases, &mut p.loads);
    }
}

/// Spectrum functions: tables as they are; an ASCE 7-16 spectrum as the program's own (`SPECTYPE "ASCE716"`),
/// but one with site coefficients given (`fa`, `fv`) as its points: the program's text shows no such values
/// (measured 2026-11-21). ASCE 7-22 and KDS 41 17 00 spectra as the program's own, except a KDS one with SDS and
/// SD1 given, or with a TL other than 5 s (the program takes 5 s, reading no TL from a text, measured 2026-11-26):
/// those as their points. A function no spectrum case uses is not written (the import reads only the
/// functions cases use).
fn spectrum_functions(m: &mut Model, report: &mut Report) {
    let used: HashSet<Id> = m
        .spectrum_cases
        .iter()
        .flat_map(|c| c.loads.iter().map(|l| l.function.clone()))
        .collect();
    let all = m.spectrum_functions.len();
    m.spectrum_functions.retain(|f| used.contains(&f.id));
    if m.spectrum_functions.len() < all {
        report.not_written(
            "spectrum_functions (used by no spectrum case)",
            "the import reads only the functions cases use",
            all - m.spectrum_functions.len(),
        );
    }
    let mut n = 0;
    for f in &mut m.spectrum_functions {
        if f.asce7_16
            .as_ref()
            .is_some_and(|a| a.fa.is_some() || a.fv.is_some())
        {
            f.points = f.table();
            f.asce7_16 = None;
            n += 1;
        }
    }
    if n > 0 {
        report.note(format!(
            "{n} ASCE 7-16 spectrum functions with site coefficients given are written as their points"
        ));
    }
    // As the text holds them: an ASCE 7-22 site class (no effect) D when missing, a KDS zone as its S.
    for f in &mut m.spectrum_functions {
        if let Some(a) = &mut f.asce7_22 {
            a.site_class.get_or_insert_with(|| "D".to_string());
        }
        if let Some(k) = &mut f.kds41_17_00 {
            if k.s.is_none() && k.sds.is_none() {
                k.s = k.ground();
                k.zone = None;
            }
        }
    }
    let mut n = 0;
    for f in &mut m.spectrum_functions {
        if f.kds41_17_00
            .as_ref()
            .is_some_and(|k| k.sds.is_some() || k.tl != 5.0)
        {
            f.points = f.table();
            f.kds41_17_00 = None;
            n += 1;
        }
    }
    if n > 0 {
        report.note(format!(
            "{n} KDS spectrum functions with SDS and SD1 given, or with a TL other than 5 s, are written as their points"
        ));
    }
}

/// The automatic lateral loads the text holds (the import's records, measured in the program's texts of the
/// lateral probes, 2026-11-20); the others are not written (their pattern keeps its other loads). Story names
/// follow the levels written (`story_z`: the model's before [`stories`]); missing story limits are written as the
/// top story and the base (their meaning).
/// Renames the stories of eccentricity overwrites to the levels written; those at no written level are left out.
/// Gives how many were left out.
fn rename_overwrites(
    list: &mut Vec<osab_solver::seismic::EccOverride>,
    rename: &dyn Fn(&Id) -> Option<Id>,
) -> usize {
    let before = list.len();
    list.retain_mut(|o| match rename(&o.story) {
        Some(s) => {
            o.story = s;
            true
        }
        None => false,
    });
    before - list.len()
}

fn lateral(m: &mut Model, story_z: &HashMap<Id, f64>, report: &mut Report) {
    use super::super::loads::{CT_TYPES, KDS_CT_TYPES};
    let levels: Vec<(Id, f64)> = m.stories.iter().map(|s| (s.id.clone(), s.z)).collect();
    let rename = |id: &Id| -> Option<Id> {
        let z = *story_z.get(id)?;
        levels
            .iter()
            .find(|l| (l.1 - z).abs() < 1e-6)
            .map(|l| l.0.clone())
    };
    let (top, base) = match (levels.last(), levels.first()) {
        (Some(t), Some(b)) => (t.0.clone(), b.0.clone()),
        _ => (Id::default(), Id::default()),
    };
    let story = |s: &Option<Id>, default: &Id| -> Option<Id> {
        match s {
            Some(id) => rename(id),
            None => Some(default.clone()),
        }
    };
    let in_table = |table: &[(f64, f64)], ct: f64, x: f64| {
        table
            .iter()
            .any(|&(a, b)| (a - ct).abs() < 1e-12 && (b - x).abs() < 1e-12)
    };
    let modal = m.modal.is_some();
    let areas: HashSet<Id> = m.areas.iter().map(|a| a.id.clone()).collect();
    let diaphragms: HashSet<Id> = m.diaphragms.iter().map(|d| d.id.clone()).collect();
    let semi_rigid: HashSet<Id> = m
        .diaphragms
        .iter()
        .filter(|d| d.semi_rigid)
        .map(|d| d.id.clone())
        .collect();
    let mut kds_tl = Vec::new();
    let mut overwrites_left = 0;
    for p in &mut m.load_patterns {
        // Why the pattern's automatic loads are not written, if they are not.
        let mut why: Option<&str> = None;
        if let Some(c) = &mut p.seismic {
            let (t, b) = (story(&c.top_story, &top), story(&c.bottom_story, &base));
            if t.is_none() || b.is_none() {
                why = Some("seismic loads between stories not written");
            } else if c.fa.is_some() || c.fv.is_some() {
                why = Some("seismic loads with the user's site coefficients Fa, Fv");
            } else if c.period != PeriodKind::User && !in_table(&CT_TYPES, c.ct, c.x) {
                why = Some("seismic loads with Ct and x not one of the four of the program that reads this text");
            } else if c.period == PeriodKind::Program && !modal {
                why =
                    Some("seismic loads with the period from the modes, and no modal case written");
            }
            c.top_story = t;
            c.bottom_story = b;
            overwrites_left += rename_overwrites(&mut c.ecc_overrides, &rename);
        }
        if let Some(c) = &mut p.seismic_spectrum {
            let kds = p.auto == Some(AutoLoad::Kds);
            if kds && c.tl != Some(5.0) {
                kds_tl.push(p.id.0.clone());
            }
            let (t, b) = (story(&c.top_story, &top), story(&c.bottom_story, &base));
            let table: &[(f64, f64)] = if kds { &KDS_CT_TYPES } else { &CT_TYPES };
            if t.is_none() || b.is_none() {
                why = Some("seismic loads between stories not written");
            } else if kds && (c.zone.is_none() || c.site.is_none()) {
                why = Some("KDS 41 17 00 seismic loads with SDS and SD1 given (the text takes a zone and site class)");
            } else if c.period != PeriodKind::User && !in_table(table, c.ct, c.x) {
                why = Some("seismic loads with Ct and x the text cannot name");
            } else if c.period == PeriodKind::Program && !modal {
                why =
                    Some("seismic loads with the period from the modes, and no modal case written");
            }
            c.top_story = t;
            c.bottom_story = b;
            overwrites_left += rename_overwrites(&mut c.ecc_overrides, &rename);
        }
        if let Some(w) = &mut p.wind {
            let asce722 = p.auto == Some(AutoLoad::Asce722);
            let (t, b) = (story(&w.top_story, &top), story(&w.bottom_story, &base));
            let kds = p.auto == Some(AutoLoad::KdsWind);
            let along = |a: f64| {
                let d = (w.angle - a).rem_euclid(360.0);
                d.min(360.0 - d) < 1e-9
            };
            if t.is_none() || b.is_none() {
                why = Some("wind loads between stories not written");
            } else if kds && !(along(0.0) || along(90.0)) {
                why = Some(
                    "KDS 41 12 00 wind at an angle other than 0 or 90 degrees (the text has the X and Y directions)",
                );
            } else if kds && w.flexible && w.gd.is_none() && !modal {
                why = Some("KDS 41 12 00 wind on a flexible building, and no modal case written");
            } else if kds && w.high_rise && (w.across || w.torsion) && !modal {
                why = Some("KDS 41 12 00 high-rise across-wind or torsional wind, and no modal case written");
            } else if kds && w.simplified && ![1.0, 1.5, 2.0].contains(&w.ce) {
                why = Some("KDS 41 12 00 simplified wind with a Ce other than 1, 1.5 or 2 (the list of the program that reads this text)");
            } else if !kds && !w.widths.is_empty() {
                why = Some(
                    "wind loads with the user's exposure widths (the ETABS text keeps one of them)",
                );
            } else if asce722 && w.cp_windward.is_some() {
                why = Some(
                    "ASCE 7-22 wind loads with the user's pressure coefficients (the ETABS text keeps one pair)",
                );
            } else if asce722 && w.case == 4 && !w.all_cases && w.e1 * w.e2 < 0.0 {
                why = Some("ASCE 7-22 wind load case 4 with eccentricities of opposite signs (no case of the program that reads this text)");
            }
            w.top_story = t;
            w.bottom_story = b;
            let n = w.area_cp.len();
            w.area_cp.retain(|c| areas.contains(&c.area));
            if w.area_cp.len() < n {
                report.not_written(
                    "load_patterns[].wind.area_cp (on areas not written)",
                    "their area is not written",
                    n - w.area_cp.len(),
                );
            }
        }
        if matches!(p.auto, Some(AutoLoad::UserWind | AutoLoad::UserSeismic)) {
            let mut kept = Vec::new();
            for mut l in std::mem::take(&mut p.wind_loads) {
                match rename(&l.story) {
                    Some(s) if diaphragms.contains(&l.diaphragm) => {
                        l.story = s;
                        kept.push(l);
                    }
                    _ => report.not_written(
                        "load_patterns[].wind_loads (at a story or diaphragm not written)",
                        "their story or diaphragm is not written",
                        1,
                    ),
                }
            }
            p.wind_loads = kept;
            // The text's reading (the import's): user wind loads at their coordinates, user seismic loads at
            // the centre of mass or at their coordinates, on a semi-rigid floor at its joint nearest the centre
            // of mass. Another rule would move the loads: the pattern's automatic loads are not written then.
            let on_semi_rigid = p
                .wind_loads
                .iter()
                .any(|l| semi_rigid.contains(&l.diaphragm));
            if p.auto == Some(AutoLoad::UserWind) && p.wind_point != WindPoint::Coordinates {
                why = Some("user wind loads at the centre of mass (the text has them at their coordinates)");
            } else if on_semi_rigid && p.wind_semi_rigid != WindSemiRigid::NearestJoint {
                why = Some(
                    "user wind or seismic loads on a semi-rigid floor not at its joint nearest the centre of mass",
                );
            } else if p.wind_semi_rigid != WindSemiRigid::NearestJoint {
                // Rigid floors only: no effect.
                p.wind_semi_rigid = WindSemiRigid::NearestJoint;
            }
            if p.auto == Some(AutoLoad::UserSeismic) && p.wind_point == WindPoint::Coordinates {
                for l in &mut p.wind_loads {
                    l.ecc_ratio = 0.0;
                }
            }
        }
        if p.auto != Some(AutoLoad::UserWind) && p.reversible {
            report.not_written(
                "load_patterns[].reversible (not user wind loads)",
                &reason(""),
                1,
            );
            p.reversible = false;
        }
        if let Some(why) = why {
            report.not_written(
                &format!("load_patterns[].auto ({why})"),
                "the pattern keeps its other loads",
                1,
            );
            p.auto = None;
            p.seismic = None;
            p.seismic_spectrum = None;
            p.wind = None;
            p.wind_loads.clear();
            p.wind_point = WindPoint::default();
            p.wind_semi_rigid = WindSemiRigid::default();
            p.reversible = false;
        }
    }
    // KDS 41 12 00 wind: the text holds the height and widths, and the program uses them (measured 2026-11-26: a
    // width of 7 for 5 changed the gust factor, widths of 0 gave no loads); the writer works them out like the
    // story forces do. A pattern without an exposed diaphragm level of some width (OSAB gives it no loads) has none
    // to write: with widths of 0 the program's loads are NaN.
    let unexposed: Vec<usize> = m
        .load_patterns
        .iter()
        .enumerate()
        .filter(|(_, p)| {
            p.auto == Some(AutoLoad::KdsWind)
                && p.wind.as_ref().is_some_and(|w| {
                    !matches!(osab_solver::wind::kds_dimensions(m, w),
                            Some((h, b, _)) if h > 0.0 && b > 0.0)
                })
        })
        .map(|(i, _)| i)
        .collect();
    for i in unexposed {
        let p = &mut m.load_patterns[i];
        report.not_written(
            "load_patterns[].auto (KDS 41 12 00 wind loads without a diaphragm level of some width in range: the \
             text needs the building's height and widths)",
            "the pattern keeps its other loads",
            1,
        );
        p.auto = None;
        p.wind = None;
    }
    if overwrites_left > 0 {
        report.not_written(
            "load_patterns[].seismic ecc_overrides (at a level no story is written at)",
            "the text names the story of each overwrite",
            overwrites_left,
        );
    }
    if !kds_tl.is_empty() {
        report.note(format!(
            "KDS 41 17 00 seismic patterns with TL other than 5 s ({}): TL is written, but the program that reads this text does not read \
             it from a text and takes 5 s (measured 2026-11-21)",
            kds_tl.join(", ")
        ));
    }
    // KDS 41 12 00 wind settings the program's text or loads keep otherwise (AUTO_WIND_KDS_STUDY.md, probes kh, kh2).
    let kds_wind: Vec<(&str, &osab_solver::wind::WindCode)> = m
        .load_patterns
        .iter()
        .filter(|p| p.auto == Some(AutoLoad::KdsWind))
        .filter_map(|p| p.wind.as_ref().map(|w| (p.id.0.as_str(), w)))
        .collect();
    let along_y = |w: &osab_solver::wind::WindCode| {
        let d = (w.angle - 90.0).rem_euclid(360.0);
        d.min(360.0 - d) < 1e-9
    };
    for (what, pick) in [
        (
            "KDS 41 12 00 wind patterns with the user's mode shape exponent (the ETABS text keeps no value: written \
             as that program's own)",
            &(|w: &osab_solver::wind::WindCode| w.beta.is_some()) as &dyn Fn(&osab_solver::wind::WindCode) -> bool,
        ),
        (
            "KDS 41 12 00 simplified wind along Y (the program that reads this text gives it no loads, measured 2026-11-26)",
            &|w: &osab_solver::wind::WindCode| w.simplified && along_y(w),
        ),
        (
            "KDS 41 12 00 simplified wind with Ce 1 or 1.5 (the program that reads this text takes its list's position, 0 or 1, for Ce, \
             measured 2026-11-26)",
            &|w: &osab_solver::wind::WindCode| w.simplified && w.ce < 2.0,
        ),
        (
            "KDS 41 12 00 high-rise wind along Y (the program that reads this text reads such a pattern as a wind along X, measured \
             2026-11-26)",
            &|w: &osab_solver::wind::WindCode| w.high_rise && along_y(w),
        ),
    ] {
        let names: Vec<&str> = kds_wind
            .iter()
            .filter(|(_, w)| pick(w))
            .map(|(n, _)| *n)
            .collect();
        if !names.is_empty() {
            report.note(format!("{what}: {}", names.join(", ")));
        }
    }
}

fn units(m: &Model, report: &mut Report) {
    let (f, l) = (
        m.units.force.to_ascii_uppercase(),
        m.units.length.to_ascii_uppercase(),
    );
    if Units::from_names(&f, &l, "C").is_ok() {
        report.source.units = vec![f, l, "C".into()];
    } else {
        report.note(format!(
            "units {}, {}: not units of the text model: written as KN, M without converting",
            m.units.force, m.units.length
        ));
        report.source.units = vec!["KN".into(), "M".into(), "C".into()];
    }
}

/// Top-level parts the exporter does not write: reported and taken out.
fn top_level(m: &mut Model, report: &mut Report) {
    let (Ok(Value::Object(mut v)), Ok(Value::Object(empty))) = (
        serde_json::to_value(&*m),
        serde_json::to_value(crate::empty_model()),
    ) else {
        report
            .internal
            .push("the model could not be written as JSON".into());
        return;
    };
    let mut changed = false;
    let keys: Vec<String> = v.keys().cloned().collect();
    for key in keys {
        if WRITTEN.contains(&key.as_str()) || empty.get(&key) == v.get(&key) {
            continue;
        }
        let n = v[&key].as_array().map_or(1, Vec::len);
        let task = LATER.iter().find(|t| t.0 == key).map_or("", |t| t.1);
        report.not_written(&key, &reason(task), n);
        match empty.get(&key) {
            Some(e) => v.insert(key, e.clone()),
            None => v.remove(&key),
        };
        changed = true;
    }
    if changed {
        match serde_json::from_value(Value::Object(v)) {
            Ok(back) => *m = back,
            Err(e) => report.internal.push(format!("top-level parts: {e}")),
        }
    }
}

/// Rigid links: the text has no rigid link (a linear property fixed in every direction is the nearest), so they
/// are not written yet.
/// Rigid links: written as linear links of one property with all six directions fixed (`RIGID`, or with a
/// number after it when the model has a link property of that name), the program's two-joint rigid link: zero
/// deformation in every direction is the same rigid-body motion.
fn rigid_links(m: &mut Model, report: &mut Report) {
    use osab_solver::model::{LinkKind, LinkProperty, LINK_DIRECTIONS};
    let n = m.links.iter().filter(|l| l.kind == LinkKind::Rigid).count();
    if n == 0 {
        return;
    }
    let mut name = "RIGID".to_string();
    let mut k = 1;
    while m.link_properties.iter().any(|p| p.id.0 == name) {
        k += 1;
        name = format!("RIGID_{k}");
    }
    m.link_properties.push(LinkProperty {
        id: Id(name.clone()),
        fixed: LINK_DIRECTIONS.iter().map(|d| d.to_string()).collect(),
        stiffness: Default::default(),
        dj2: 0.0,
        dj3: 0.0,
    });
    for l in &mut m.links {
        if l.kind == LinkKind::Rigid {
            l.kind = LinkKind::Linear;
            l.property = Some(Id(name.clone()));
            l.angle = 0.0;
        }
    }
    report.note(format!(
        "{n} rigid links written as links of the property {name}, all six directions fixed"
    ));
}

/// Loads held by a case itself (older files) become a load pattern of the case's name, used by the case.
pub(crate) fn cases_into_patterns(m: &mut Model, report: &mut Report) {
    let mut names: HashSet<String> = m.load_patterns.iter().map(|p| p.id.0.clone()).collect();
    let mut n = 0;
    for c in &mut m.load_cases {
        if c.node_loads.is_empty()
            && c.frame_loads.is_empty()
            && c.area_loads.is_empty()
            && c.self_weight == 0.0
        {
            continue;
        }
        let mut id = c.id.0.clone();
        let mut k = 1;
        while names.contains(&id) {
            k += 1;
            id = format!("{}_{k}", c.id.0);
        }
        names.insert(id.clone());
        let mut p: LoadPattern =
            serde_json::from_value(json!({ "id": id, "type": "other" })).expect("a pattern");
        p.self_weight = c.self_weight;
        p.node_loads = std::mem::take(&mut c.node_loads);
        p.frame_loads = std::mem::take(&mut c.frame_loads);
        p.area_loads = std::mem::take(&mut c.area_loads);
        c.self_weight = 0.0;
        c.loads.push(PatternLoad {
            pattern: Id(id),
            scale: 1.0,
        });
        m.load_patterns.push(p);
        n += 1;
    }
    if n > 0 {
        report.note(format!(
            "{n} load cases hold their loads themselves: each written as a load pattern of its name (type Other) used by the case"
        ));
    }
}

/// Fields of joints, frames, areas and the definitions the exporter does not write: reported and taken off.
/// Frames on sections of shapes not written and areas on decks go whole.
fn object_fields(m: &mut Model, report: &mut Report) {
    // A joint's mesh flag: no is the default.
    for n in &mut m.nodes {
        if n.in_mesh == Some(false) {
            n.in_mesh = None;
        }
    }
    keep_fields(
        &mut m.nodes,
        "nodes",
        &["id", "x", "y", "z", "diaphragm", "in_mesh"],
        &[],
        json!({ "id": "x" }),
        report,
    );
    keep_fields(
        &mut m.frames,
        "frames",
        &[
            "id",
            "type",
            "nodes",
            "material",
            "section",
            "angle",
            "modifiers",
            "releases",
            "end_offsets",
            "rigid_zone",
            "nonprismatic_part",
            "line_spring",
            "insertion",
            "pier",
            "spandrel",
            "in_mesh",
            "output_stations",
            "cracking",
        ],
        &[],
        json!({ "id": "x", "type": "frame", "nodes": ["a", "b"] }),
        report,
    );
    let sized = m
        .areas
        .iter()
        .filter(|a| matches!(a.mesh, Some(AreaMesh::Size { .. })))
        .count();
    if sized > 0 {
        report.not_written("areas[].mesh (element sizes)", &reason("G3"), sized);
        for a in &mut m.areas {
            if matches!(a.mesh, Some(AreaMesh::Size { .. })) {
                a.mesh = None;
            }
        }
    }
    keep_fields(
        &mut m.areas,
        "areas",
        &[
            "id",
            "nodes",
            "section",
            "angle",
            "mesh",
            "edge_restraints",
            "modifiers",
            "diaphragm",
            "insertion",
            "area_spring",
            "opening",
            "pier",
            "spandrel",
            "load_set",
            "cracking",
        ],
        &[],
        json!({ "id": "x", "nodes": [] }),
        report,
    );
    keep_fields(
        &mut m.load_patterns,
        "load_patterns",
        &[
            "id",
            "type",
            "self_weight",
            "node_loads",
            "frame_loads",
            "area_loads",
            "auto",
            "seismic",
            "seismic_spectrum",
            "wind",
            "wind_loads",
            "wind_point",
            "wind_semi_rigid",
            "reversible",
            "notional",
        ],
        &[],
        json!({ "id": "x" }),
        report,
    );
    keep_fields(
        &mut m.load_cases,
        "load_cases",
        &["id", "loads", "cracked"],
        &[
            ("wind_loads", "G9"),
            ("seismic_loads", "G9"),
            ("auto_wind", "G9"),
            ("mass_loads", "G7"),
        ],
        json!({ "id": "x" }),
        report,
    );
    keep_fields(
        &mut m.pier_labels,
        "pier_labels",
        &["id"],
        &[],
        json!({ "id": "x" }),
        report,
    );
    keep_fields(
        &mut m.spandrel_labels,
        "spandrel_labels",
        &["id", "multi_story"],
        &[],
        json!({ "id": "x" }),
        report,
    );
}

/// Truss members: frames with moments released at both ends and torsion at end i (axial force only).
fn trusses(m: &mut Model, report: &mut Report) {
    let mut n = 0;
    let mut truss_ids: HashSet<Id> = HashSet::new();
    let mut truss_sections: HashSet<Id> = HashSet::new();
    for f in &mut m.frames {
        if f.kind != FrameKind::Truss {
            continue;
        }
        truss_ids.insert(f.id.clone());
        truss_sections.insert(f.section.clone());
        f.kind = FrameKind::Frame;
        for (end, rels) in [
            (
                &mut f.releases.i,
                [Release::T, Release::M2, Release::M3].as_slice(),
            ),
            (&mut f.releases.j, [Release::M2, Release::M3].as_slice()),
        ] {
            for r in rels {
                if !end.contains(r) {
                    end.push(*r);
                }
            }
        }
        n += 1;
    }
    if n > 0 {
        report.note(format!(
            "{n} truss members written as frames with M2 and M3 released at both ends and T at end i"
        ));
    }
    // A frame needs bending and torsion constants; a truss section may have none. Released at both ends they
    // carry nothing, so those of a square of the section's area are written.
    let frame_used: HashSet<Id> = model_frames_not_truss(m, &truss_ids);
    for s in &mut m.sections {
        if !truss_sections.contains(&s.id) || frame_used.contains(&s.id) {
            continue;
        }
        if s.I22 > 0.0 && s.I33 > 0.0 && s.J > 0.0 {
            continue;
        }
        let i = s.A * s.A / 12.0;
        for v in [&mut s.I22, &mut s.I33] {
            if *v <= 0.0 {
                *v = i;
            }
        }
        if s.J <= 0.0 {
            // A square of side a: J = 0.1406 a^4.
            s.J = 0.1406 * s.A * s.A;
        }
        report.note(format!(
            "frame section {}: used by truss members only, written with the bending and torsion constants of a square of its area (released at the ends, they carry nothing)",
            s.id
        ));
    }
}

/// Sections used by frames that are not among `trusses`.
fn model_frames_not_truss(m: &Model, trusses: &HashSet<Id>) -> HashSet<Id> {
    m.frames
        .iter()
        .filter(|f| !trusses.contains(&f.id))
        .map(|f| f.section.clone())
        .collect()
}

/// The mesh settings as the text gives them back: "off" as no mesh on every area, missing as the defaults.
fn mesh(m: &mut Model, report: &mut Report) {
    if matches!(m.mesh, Some(MeshSetting::Word(MeshWord::Off))) {
        for a in &mut m.areas {
            a.mesh = Some(AreaMesh::Word(AreaMeshWord::None));
        }
        m.mesh = None;
        if !m.areas.is_empty() {
            report.note("mesh \"off\": every area written with no mesh (one element each)");
        }
    }
    let size = 1.25 / m.units.metres();
    let mut s = match m.mesh.take() {
        Some(MeshSetting::Auto(s)) => s,
        _ => MeshSettings {
            floor: FloorMesh::General,
            floor_size: None,
            wall_size: None,
            refine: true,
        },
    };
    s.floor_size = Some(s.floor_size.unwrap_or(size));
    s.wall_size = Some(s.wall_size.unwrap_or(size));
    if !s.refine {
        report.not_written("mesh.refine", &reason(""), 1);
        s.refine = true;
    }
    m.mesh = Some(MeshSetting::Auto(s));
}

/// Cracked cases and their settings: the text has no cracking options (the program's least ratio 0.0018 and no
/// given bars hold), so given bars, another least ratio, designed bars and OSAB's own settings are reported as not
/// written; a cracked case without settings is written as the linear sum of its loads. Without `crack_beams` no
/// frame is marked for cracking.
pub(super) fn cracking(m: &mut Model, report: &mut Report) {
    if !m.load_cases.iter().any(|c| c.cracked.is_some()) {
        if m.cracking.take().is_some() {
            report.note("cracking settings without a cracked case: not written");
        }
        m.areas.iter_mut().for_each(|a| a.cracking = None);
        m.frames.iter_mut().for_each(|f| f.cracking = None);
        return;
    }
    let Some(c) = m.cracking.as_mut() else {
        let n = m
            .load_cases
            .iter_mut()
            .filter_map(|c| c.cracked.take())
            .count();
        report.not_written(
            "load_cases[].cracked (no cracking settings: written as linear cases)",
            &reason(""),
            n,
        );
        return;
    };
    let mut n = 0;
    for k in m.load_cases.iter_mut().filter_map(|c| c.cracked.as_mut()) {
        if k.by_story || k.strict || k.stay_cracked {
            n += 1;
        }
        (k.by_story, k.strict, k.stay_cracked) = (false, false, false);
    }
    if n > 0 {
        report.not_written(
            "load_cases[].cracked (by_story, strict, stay_cracked)",
            "the text model has one convergence check, on the largest vertical displacement",
            n,
        );
    }
    // Bars of 29,000 ksi in the model's units: the modulus the program's cracked cases use.
    let es = 199_947_961.501_882_5 * 1000.0 / m.units.newtons() * m.units.metres().powi(2);
    let gone: Vec<&str> = [
        (
            "top and bottom bars",
            c.top.take().is_some() | c.bottom.take().is_some(),
        ),
        (
            "min_tension_ratio",
            (c.min_tension_ratio - 0.0018).abs() > 1e-12,
        ),
        ("designed", c.designed.take().is_some()),
        (
            "rebar_E",
            c.rebar_e.take().is_some_and(|e| (e - es).abs() > 1e-6 * es),
        ),
        ("by_story", std::mem::take(&mut c.by_story)),
        ("strict", std::mem::take(&mut c.strict)),
        ("stay_cracked", std::mem::take(&mut c.stay_cracked)),
        (
            "triangles_as_quads",
            std::mem::take(&mut c.triangles_as_quads),
        ),
        ("rigid_vertical", std::mem::take(&mut c.rigid_vertical)),
        (
            "beam covers",
            c.beam_cover_top.take().is_some() | c.beam_cover_bottom.take().is_some(),
        ),
    ]
    .into_iter()
    .filter_map(|(k, v)| v.then_some(k))
    .collect();
    c.min_tension_ratio = 0.0018;
    if !gone.is_empty() {
        report.not_written(
            &format!("cracking ({})", gone.join(", ")),
            "the text model has no cracking options: the least ratio 0.0018 of the program that reads this text and no given bars",
            1,
        );
    }
    if !c.crack_beams {
        for f in &mut m.frames {
            f.cracking = Some(false);
        }
    }
}

fn materials(m: &mut Model, report: &mut Report) {
    for mat in &mut m.materials {
        if mat.kind.is_none() {
            mat.kind = Some(MaterialType::Other);
        }
        // An orthotropic material is written with its moduli (its G is g12).
        if let Some(g) = mat.g.take_if(|_| mat.orthotropic.is_none()) {
            match mat.nu {
                None if g > 0.0 => {
                    mat.nu = Some(mat.e / (2.0 * g) - 1.0);
                    report.note(format!(
                        "material {}: G written as Poisson's ratio E/2G - 1 (the text model works G out from E and the ratio)",
                        mat.id
                    ));
                }
                Some(nu) if (mat.e / (2.0 * (1.0 + nu)) - g).abs() > 1e-9 * g.abs() => report
                    .not_written(
                        "materials[].G",
                        "the text model works G out from E and Poisson's ratio",
                        1,
                    ),
                _ => {}
            }
        }
        for s in [&mut mat.fy, &mut mat.fu, &mut mat.fc] {
            if s.is_some_and(|v| v <= 0.0) {
                *s = None;
            }
        }
        if mat.fr.take().is_some() {
            report.not_written("materials[].fr", &reason(""), 1);
        }
    }
}

/// An angle mirrored about local 2 inside its shape: the text has the plain angle and mirrors its frames
/// (`MIRROR2`), which mirrors the section's stiffness with it, as OSAB's frame mirror does (measured 2026-11-25:
/// the program's frame mirror turns the angle's coupling as OSAB's mirrored shape does). The frame mirror also
/// mirrors the box of the cardinal points, so a point off the middle column is written as its mirror image (1
/// and 3, 4 and 6, 7 and 9 swapped). A frame mirrored itself on such an angle is mirrored twice: written on the
/// plain angle without the mirror, its point's mirror image.
fn mirrored_angles(m: &mut Model, report: &mut Report) {
    let ids: HashSet<Id> = m
        .sections
        .iter_mut()
        .filter_map(|s| {
            let shape = s.shape.as_mut()?.as_object_mut()?;
            let angle = shape.get("type").and_then(Value::as_str) == Some("angle");
            let mirrored = shape.get("mirror2").and_then(Value::as_bool) == Some(true);
            (angle && mirrored).then(|| {
                shape.remove("mirror2");
                s.id.clone()
            })
        })
        .collect();
    if ids.is_empty() {
        return;
    }
    let mut written = 0;
    for f in m.frames.iter_mut().filter(|f| ids.contains(&f.section)) {
        let mut ins = f.insertion.unwrap_or_default();
        ins.point = crate::mirror_point(ins.point);
        ins.mirror2 = !ins.mirror2;
        f.insertion = Some(ins);
        written += 1;
    }
    if written > 0 {
        report.note(format!(
            "{written} frames on angle sections mirrored about local 2 ({}): written on the plain angle with the frame \
             mirror turned (the program that reads this text mirrors the section with the frame)",
            {
                let mut v: Vec<&str> = ids.iter().map(|i| i.0.as_str()).collect();
                v.sort();
                v.join(", ")
            }
        ));
    }
}

/// A section's own weight per length (`self_weight`, a section of several materials) as its weight and mass
/// modifiers, which the text holds: times w / (the material's weight x A), the material its frames use (directly
/// or through a nonprismatic section's segments). OSAB weighs a frame and lumps its mass from the same number, so
/// both modifiers take the factor. A section whose frames use materials of different weights takes the first's,
/// with a note; one with no material weight or no area cannot carry it and is reported.
pub(crate) fn self_weight_as_modifiers(m: &mut Model, report: &mut Report) {
    let weight_of = |id: &Id| m.material(id).map(|x| x.weight);
    let mut uses: HashMap<Id, Vec<f64>> = HashMap::new();
    for f in &m.frames {
        let Some(w) = weight_of(&f.material) else {
            continue;
        };
        let mut on = vec![f.section.clone()];
        if let Some(np) = m.section(&f.section).and_then(|s| s.nonprismatic.as_ref()) {
            for g in &np.segments {
                on.push(g.start.clone());
                on.push(g.end.clone());
            }
        }
        for id in on {
            uses.entry(id).or_default().push(w);
        }
    }
    let mut lost = 0;
    for s in &mut m.sections {
        let Some(own) = s.self_weight.take() else {
            continue;
        };
        let weights = uses.get(&s.id).cloned().unwrap_or_default();
        let Some(&w) = weights.first() else {
            continue;
        };
        if w * s.A <= 0.0 {
            lost += 1;
            continue;
        }
        if weights.iter().any(|x| (x - w).abs() > 1e-9 * w) {
            report.note(format!(
                "frame section {}: its own weight per length written for its first frames' material; its frames \
                 of a material of another weight weigh by that material instead",
                s.id
            ));
        }
        let k = own / (w * s.A);
        s.modifiers.weight *= k;
        s.modifiers.mass *= k;
    }
    if lost > 0 {
        report.not_written(
            "frame sections' own weight (a section with no area or no material weight)",
            "the text gives a section's weight only as a factor on its material's weight times its area",
            lost,
        );
    }
}

/// Frame sections: shapes the text holds (rectangle, circle, I), the rest by their numbers or not written; one
/// section per material (the text gives a section its material, OSAB gives it to the frame).
fn sections(m: &mut Model, given: &mut Given, report: &mut Report) {
    self_weight_as_modifiers(m, report);
    let mut gone: HashSet<Id> = HashSet::new();
    for s in &mut m.sections {
        if s.nonprismatic.is_some() {
            continue;
        }
        let kind = s
            .shape
            .as_ref()
            .and_then(|v| v.get("type"))
            .and_then(|t| t.as_str())
            .map(str::to_string);
        let flag = |k: &str| {
            s.shape
                .as_ref()
                .and_then(|v| v.get(k))
                .and_then(|m| m.as_bool())
                .unwrap_or(false)
        };
        let (mirror, mirror3) = (flag("mirror"), flag("mirror3"));
        match kind.as_deref() {
            // A shape mirrored inside it: the text's shapes are not (an angle mirrored about local 2 is written
            // as the angle with its frames mirrored, below).
            Some(k @ ("channel" | "tee" | "angle" | "double_angle" | "double_channel"))
                if mirror || mirror3 =>
            {
                report.not_written(
                    &format!("sections (shape \"{k}\" mirrored inside it)"),
                    "the text's shapes are not mirrored; only a frame is (an angle about local 2 aside)",
                    1,
                );
                gone.insert(s.id.clone());
            }
            // The program's own shapes (`SHAPE "Steel Channel"` and the others; AISC names with their `FILE`).
            None
            | Some("rectangle")
            | Some("circle")
            | Some("i")
            | Some("channel")
            | Some("tee")
            | Some("box")
            | Some("cross")
            | Some("double_angle")
            | Some("double_channel")
            | Some("concrete_tee")
            | Some("concrete_l")
            | Some("pipe")
            | Some("concrete_pipe")
            | Some("trapezoid")
            | Some("filled_tube")
            | Some("filled_pipe")
            | Some("encased_rectangle")
            | Some("encased_circle")
            | Some("aisc") => {}
            Some("angle") => {}
            Some(other) if s.A > 0.0 => {
                report.note(format!(
                    "frame section {}: shape \"{other}\" written as a General section with its numbers",
                    s.id
                ));
                s.shape = None;
            }
            Some(other) => {
                report.not_written(&format!("sections (shape \"{other}\")"), &reason("G4"), 1);
                gone.insert(s.id.clone());
            }
        }
    }
    keep_fields(
        &mut m.sections,
        "sections",
        &[
            "id",
            "A",
            "I22",
            "I33",
            "J",
            "As2",
            "As3",
            "modifiers",
            "depth",
            "width",
            "shape",
            "nonprismatic",
            "stiff_zone",
        ],
        &[
            ("I23", "G4"),
            ("centroid_offset", "G4"),
            ("shear_centre_offset", "G4"),
            ("beam_bars", "S3"),
        ],
        json!({ "id": "x" }),
        report,
    );
    mirrored_angles(m, report);
    if !gone.is_empty() {
        let n = m
            .frames
            .iter()
            .filter(|f| gone.contains(&f.section))
            .count();
        if n > 0 {
            report.not_written("frames (on sections not written)", &reason("G4"), n);
        }
        m.sections.retain(|s| !gone.contains(&s.id));
        retain(&mut m.frames, &mut given.frames, |f| {
            !gone.contains(&f.section)
        });
    }
    encased_cores(m);
    nonprismatic_frames(m, given, report);
    // One section per material.
    let mut names: HashSet<String> = m.sections.iter().map(|s| s.id.0.clone()).collect();
    let mut first: HashMap<Id, Id> = HashMap::new(); // section -> its material
    let mut copies: HashMap<(Id, Id), Id> = HashMap::new();
    let mut added = Vec::new();
    let np: HashSet<Id> = m
        .sections
        .iter()
        .filter(|s| s.nonprismatic.is_some())
        .map(|s| s.id.clone())
        .collect();
    let mut np_second = HashSet::new();
    for f in &mut m.frames {
        if f.section.0.is_empty() {
            f.material = Id::default();
            continue;
        }
        let mat = first
            .entry(f.section.clone())
            .or_insert_with(|| f.material.clone());
        if *mat == f.material {
            continue;
        }
        // A nonprismatic section's segments are of its first material (the text gives it no material of its
        // own): a frame on it of another material cannot be written.
        if np.contains(&f.section) {
            np_second.insert(f.id.clone());
            continue;
        }
        let key = (f.section.clone(), f.material.clone());
        let id = copies.entry(key).or_insert_with(|| {
            let mut name = format!("{}_{}", f.section, f.material);
            let mut k = 1;
            while names.contains(&name) {
                k += 1;
                name = format!("{}_{}_{k}", f.section, f.material);
            }
            names.insert(name.clone());
            report.note(format!(
                "frame section {} is used with materials {} and {}: written again as {name} for the second",
                f.section, mat, f.material
            ));
            added.push((f.section.clone(), Id(name.clone())));
            Id(name)
        });
        f.section = id.clone();
    }
    for (from, to) in added {
        if let Some(s) = m.sections.iter().find(|s| s.id == from).cloned() {
            m.sections.push(osab_solver::model::Section { id: to, ..s });
        }
    }
    if !np_second.is_empty() {
        report.not_written(
            "frames (on a nonprismatic section with a second material)",
            &reason("G4"),
            np_second.len(),
        );
        retain(&mut m.frames, &mut given.frames, |f| {
            !np_second.contains(&f.id)
        });
    }
}

/// Frames on nonprismatic sections: one given against the end order carries its variation backwards
/// (`nonprismatic_part` from 1 to 0) and gets a copy of its section with the segments in the other order; one
/// carrying only a part of a variation (the mesh step's pieces) gets a section of its part ([`piece_sections`]),
/// when its clear length is its share of the object's (end offsets only where the object has them); else it is
/// left out.
fn nonprismatic_frames(m: &mut Model, given: &mut Given, report: &mut Report) {
    let np: HashMap<Id, osab_solver::model::Section> = m
        .sections
        .iter()
        .filter(|s| s.nonprismatic.is_some())
        .map(|s| (s.id.clone(), s.clone()))
        .collect();
    let mut names: HashSet<String> = m.sections.iter().map(|s| s.id.0.clone()).collect();
    let mut copies: HashMap<Id, Id> = HashMap::new();
    let mut added = Vec::new();
    let mut pieces = HashSet::new();
    // The sections' numbers and the frames' end offsets (automatic ones worked out), for the pieces.
    let has_piece = m.frames.iter().any(|f| {
        np.contains_key(&f.section)
            && f.nonprismatic_part.is_some_and(|p| {
                p.length != 0.0 || !matches!((p.from, p.to), (0.0, 1.0) | (1.0, 0.0))
            })
    });
    let res = has_piece
        .then(|| osab_mesh::section::resolve(m).ok().map(|c| c.into_owned()))
        .flatten();
    let offsets = res.as_ref().map(Model::end_offsets).unwrap_or_default();
    let nodes: HashMap<Id, [f64; 3]> = m
        .nodes
        .iter()
        .map(|n| (n.id.clone(), [n.x, n.y, n.z]))
        .collect();
    let mut parts: HashMap<(Id, Id, [u64; 3]), Id> = HashMap::new();
    let mut cut = 0;
    for (k, f) in m.frames.iter_mut().enumerate() {
        let Some(s) = np.get(&f.section) else {
            f.nonprismatic_part = None;
            continue;
        };
        let Some(p) = f.nonprismatic_part.take() else {
            continue;
        };
        let whole = p.from == 0.0 && p.to == 1.0;
        let backwards = p.from == 1.0 && p.to == 0.0;
        if p.length != 0.0 || !(whole || backwards) {
            let clear = match (
                nodes.get(&f.nodes[0]),
                nodes.get(&f.nodes[1]),
                offsets.get(k),
            ) {
                (Some(a), Some(b), Some(o)) => {
                    let l = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2))
                        .sqrt();
                    l - o[0] - o[1]
                }
                _ => f64::NAN,
            };
            let share = (p.to - p.from).abs() * p.length;
            let fits = (clear - share).abs() <= 1e-9 * p.length.max(clear);
            let key = (
                f.section.clone(),
                f.material.clone(),
                [p.from.to_bits(), p.to.to_bits(), p.length.to_bits()],
            );
            let id = match (parts.get(&key), &res) {
                // A clear length not known (NaN) or not the share: not written.
                _ if !fits => None,
                (Some(id), _) => Some(id.clone()),
                (None, Some(res)) => {
                    let mut k = 1;
                    let mut name = format!("{}_P1", s.id);
                    while names
                        .iter()
                        .any(|n| *n == name || n.starts_with(&format!("{name}_")))
                    {
                        k += 1;
                        name = format!("{}_P{k}", s.id);
                    }
                    piece_sections(res, s, p, &f.material, &name).map(|secs| {
                        names.extend(secs.iter().map(|x| x.id.0.clone()));
                        added.extend(secs);
                        parts.insert(key, Id(name.clone()));
                        Id(name)
                    })
                }
                (None, None) => None,
            };
            match id {
                Some(id) => {
                    f.section = id;
                    cut += 1;
                }
                None => {
                    f.nonprismatic_part = Some(p);
                    pieces.insert(f.id.clone());
                }
            }
            continue;
        }
        if whole {
            continue;
        }
        let id = copies.entry(f.section.clone()).or_insert_with(|| {
            let mut name = format!("{}_R", s.id);
            let mut k = 1;
            while names.contains(&name) {
                k += 1;
                name = format!("{}_R{k}", s.id);
            }
            names.insert(name.clone());
            let segments = s
                .nonprismatic
                .iter()
                .flat_map(|n| n.segments.iter().rev())
                .map(|g| NonprismaticSegment {
                    start: g.end.clone(),
                    end: g.start.clone(),
                    ..g.clone()
                })
                .collect();
            report.note(format!(
                "nonprismatic section {}: frames given against the end order use {name}, its segments in the other order",
                s.id
            ));
            added.push(osab_solver::model::Section {
                id: Id(name.clone()),
                nonprismatic: Some(Nonprismatic { segments }),
                ..s.clone()
            });
            Id(name)
        });
        f.section = id.clone();
    }
    m.sections.extend(added);
    if cut > 0 {
        report.note(format!(
            "{cut} frames carrying a part of a nonprismatic variation: each written on a nonprismatic section of \
             its part (<section>_P<n>), the object's segments cut there; a cut inside a segment ends on a General \
             section of the numbers there (its shape and design data not carried)"
        ));
    }
    if !pieces.is_empty() {
        report.not_written(
            "frames (pieces of a nonprismatic variation, nonprismatic_part)",
            &reason(""),
            pieces.len(),
        );
        retain(&mut m.frames, &mut given.frames, |f| {
            !pieces.contains(&f.id)
        });
    }
}

/// The section of a piece of a nonprismatic variation (a frame's `nonprismatic_part` of its object's clear length
/// `p.length`): a nonprismatic section of the object's segments cut to the part, each share a variable length; a
/// cut inside a segment ends on a General section of the numbers there by the analysis's rule (A, J and the shear
/// areas linear, the n-th root of each I linear, each end section's modifiers in its numbers; the weight and mass
/// per length linear, by the General section's weight and mass modifiers), so the piece analyses as the part it
/// carried. `res`: the model with its sections' numbers worked out. None when the part cannot be cut (no length,
/// outside the object, a section with a product of inertia).
fn piece_sections(
    res: &Model,
    s: &osab_solver::model::Section,
    p: osab_solver::model::NonprismaticPart,
    material: &Id,
    name: &str,
) -> Option<Vec<osab_solver::model::Section>> {
    use osab_solver::model::Section;
    let np = res.section(&s.id)?.nonprismatic.as_ref()?;
    let total = p.length;
    let (lo, hi) = (p.from.min(p.to) * total, p.from.max(p.to) * total);
    let tol = 1e-9 * total;
    if total <= 0.0 || lo < -tol || hi > total + tol || hi - lo <= tol {
        return None;
    }
    let weight = res.material(material).map_or(0.0, |m| m.weight);
    let segs = res.nonprismatic_segments(np, total);
    let mut out: Vec<Section> = Vec::new();
    let mut segments = Vec::new();
    for (g, &(a, b, x0, x1, _, _)) in np.segments.iter().zip(&segs) {
        let (c0, c1) = (x0.max(lo), x1.min(hi));
        if c1 - c0 <= tol {
            continue;
        }
        if a.I23 != 0.0 || b.I23 != 0.0 {
            return None;
        }
        // The numbers at share t of this segment.
        let mut at = |t: f64| -> Id {
            if t <= 1e-12 {
                return a.id.clone();
            }
            if t >= 1.0 - 1e-12 {
                return b.id.clone();
            }
            let (ka, kb) = (&a.modifiers, &b.modifiers);
            let lin = |u: f64, v: f64| u + t * (v - u);
            let root = |u: f64, v: f64, n: u8| {
                let n = f64::from(n);
                lin(u.powf(1.0 / n), v.powf(1.0 / n)).powf(n)
            };
            let per_length = |x: &Section, k: f64| x.self_weight.unwrap_or(weight * x.A) * k;
            let area = lin(a.A * ka.A, b.A * kb.A);
            let base = weight * area;
            let factor = |wa: f64, wb: f64| if base > 0.0 { lin(wa, wb) / base } else { 1.0 };
            let id = Id(format!("{name}_{}", out.len() + 1));
            let modifiers = osab_solver::model::FrameModifiers {
                weight: factor(per_length(a, ka.weight), per_length(b, kb.weight)),
                mass: factor(per_length(a, ka.mass), per_length(b, kb.mass)),
                ..Default::default()
            };
            out.push(Section {
                id: id.clone(),
                A: area,
                J: lin(a.J * ka.J, b.J * kb.J),
                As2: lin(a.As2 * ka.As2, b.As2 * kb.As2),
                As3: lin(a.As3 * ka.As3, b.As3 * kb.As3),
                I33: root(a.I33 * ka.I33, b.I33 * kb.I33, g.ei33.power()),
                I22: root(a.I22 * ka.I22, b.I22 * kb.I22, g.ei22.power()),
                I23: 0.0,
                modifiers,
                depth: a.depth.zip(b.depth).map(|(u, v)| lin(u, v)),
                width: a.width.zip(b.width).map(|(u, v)| lin(u, v)),
                centroid_offset: None,
                shear_centre_offset: None,
                self_weight: None,
                shape: None,
                stiff_zone: false,
                beam_bars: None,
                nonprismatic: None,
            });
            id
        };
        let len = x1 - x0;
        let (start, end) = (at((c0 - x0) / len), at((c1 - x0) / len));
        segments.push(NonprismaticSegment {
            start,
            end,
            length: None,
            var_length: Some((c1 - c0) / (hi - lo)),
            ..g.clone()
        });
    }
    // A part given backwards runs from the object's end j.
    if p.from > p.to {
        segments = segments
            .into_iter()
            .rev()
            .map(|g| NonprismaticSegment {
                start: g.end.clone(),
                end: g.start.clone(),
                ..g
            })
            .collect();
    }
    out.insert(
        0,
        Section {
            id: Id(name.to_string()),
            nonprismatic: Some(Nonprismatic { segments }),
            ..s.clone()
        },
    );
    Some(out)
}

fn area_sections(m: &mut Model, given: &mut Given, report: &mut Report) {
    // The text holds what each deck kind uses: an unfilled deck only its steel (no fill: the section's material
    // is the steel, as the analysis takes it), a solid one only its concrete (no deck steel, no deck weight).
    let mut solid_weight = 0;
    for s in &mut m.area_sections {
        let Some(d) = &mut s.deck else {
            continue;
        };
        match d.kind {
            osab_solver::model::DeckType::Unfilled => s.material = d.steel.clone(),
            osab_solver::model::DeckType::Solid => {
                d.steel = s.material.clone();
                if d.unit_weight != 0.0 {
                    d.unit_weight = 0.0;
                    solid_weight += 1;
                }
            }
            osab_solver::model::DeckType::Filled => {}
        }
    }
    if solid_weight > 0 {
        report.not_written(
            "area_sections[].deck.unit_weight (solid slab decks)",
            &reason(""),
            solid_weight,
        );
    }
    // Decks are written with their deck data; a deck property without it cannot be.
    let decks: HashSet<Id> = m
        .area_sections
        .iter()
        .filter(|s| s.deck.is_none() && s.property_type == Some(AreaPropertyType::Deck))
        .map(|s| s.id.clone())
        .collect();
    if !decks.is_empty() {
        report.not_written(
            "area_sections (decks without deck data)",
            &reason(""),
            decks.len(),
        );
        let n = m
            .areas
            .iter()
            .filter(|a| decks.contains(&a.section))
            .count();
        if n > 0 {
            report.not_written("areas (on decks without deck data)", &reason(""), n);
        }
        m.area_sections.retain(|s| !decks.contains(&s.id));
        retain(&mut m.areas, &mut given.areas, |a| {
            !decks.contains(&a.section)
        });
    }
    keep_fields(
        &mut m.area_sections,
        "area_sections",
        &[
            "id",
            "type",
            "material",
            "thickness",
            "property_type",
            "slab_type",
            "modifiers",
            "one_way",
            "stiff_zone",
            "deck",
        ],
        &[],
        json!({ "id": "x", "type": "shell-thin", "material": "m", "thickness": 0.0 }),
        report,
    );
    // Wall or slab: as given, else walls when every area using it is a wall.
    let p = pos(m);
    let lim = m.angle_limits();
    let wall = |ids: &[Id]| {
        let pts: Option<Vec<Vec3>> = ids.iter().map(|id| p.get(id).copied()).collect();
        pts.is_some_and(|pts| area_prefix(&pts, lim.beam_floor) == "W")
    };
    let mut walls: HashMap<Id, bool> = HashMap::new();
    for a in &m.areas {
        let w = wall(&a.nodes);
        *walls.entry(a.section.clone()).or_insert(true) &= w;
    }
    for s in &mut m.area_sections {
        if s.property_type.is_none() {
            s.property_type = Some(if walls.get(&s.id) == Some(&true) {
                AreaPropertyType::Wall
            } else {
                AreaPropertyType::Slab
            });
        }
        if s.property_type == Some(AreaPropertyType::Wall) {
            s.slab_type = SlabType::Slab;
        }
        if s.one_way && s.kind != ShellType::Membrane {
            report.note(format!(
                "area property {}: one-way load distribution applies to membranes only: not written",
                s.id
            ));
            s.one_way = false;
        }
        if s.slab_type == SlabType::Stiff && s.modifiers == osab_solver::model::AreaModifiers::STIFF
        {
            s.modifiers = Default::default();
        }
    }
}

/// Values in the form the text gives back.
fn frames_and_areas(m: &mut Model) {
    for f in &mut m.frames {
        if let Some(EndOffsets::Lengths { i, j }) = f.end_offsets {
            if i == 0.0 && j == 0.0 {
                f.end_offsets = None;
            }
        }
        for end in [&mut f.releases.i, &mut f.releases.j] {
            let mut seen = Vec::new();
            end.retain(|r| {
                let new = !seen.contains(r);
                seen.push(*r);
                new
            });
        }
    }
    let p = pos(m);
    let lim = m.angle_limits();
    for a in &mut m.areas {
        let pts: Option<Vec<Vec3>> = a.nodes.iter().map(|id| p.get(id).copied()).collect();
        let floor = pts.is_some_and(|pts| area_prefix(&pts, lim.beam_floor) == "F");
        // Missing = on for walls, off for floors.
        if a.edge_restraints == Some(!floor) {
            a.edge_restraints = None;
        }
        if let Some(ins) = &a.insertion {
            if ins.point == AreaCardinal::Middle && !ins.transform {
                a.insertion = None;
            }
        }
    }
}

/// Loads: local directions as global components, Z kept (written as gravity), ranges and equal ends in the
/// form the text gives back; pattern types the text lacks as Other.
fn loads(m: &mut Model, report: &mut Report) {
    let p = pos(m);
    let frames: HashMap<Id, (Vec3, Vec3, f64)> = m
        .frames
        .iter()
        .filter_map(|f| {
            Some((
                f.id.clone(),
                (*p.get(&f.nodes[0])?, *p.get(&f.nodes[1])?, f.angle),
            ))
        })
        .collect();
    let areas: HashMap<Id, (Vec<Vec3>, f64)> = m
        .areas
        .iter()
        .filter_map(|a| {
            let pts: Option<Vec<Vec3>> = a.nodes.iter().map(|id| p.get(id).copied()).collect();
            Some((a.id.clone(), (pts?, a.angle)))
        })
        .collect();
    let (mut local, mut kinds) = (0, 0);
    let global = [LoadDir::X, LoadDir::Y, LoadDir::Z];
    let axis = |d: LoadDir| match d {
        LoadDir::L1 => Some(0),
        LoadDir::L2 => Some(1),
        LoadDir::L3 => Some(2),
        _ => None,
    };
    for pat in &mut m.load_patterns {
        if matches!(
            pat.kind,
            PatternType::Hydrostatic | PatternType::Construction
        ) {
            pat.kind = PatternType::Other;
            kinds += 1;
        }
        let mut out = Vec::new();
        for l in std::mem::take(&mut pat.frame_loads) {
            let (frame, dir) = match &l {
                FrameLoad::Uniform { frame, dir, .. }
                | FrameLoad::Trapezoidal { frame, dir, .. }
                | FrameLoad::Point { frame, dir, .. } => (frame.clone(), *dir),
            };
            let Some(&(a, b, angle)) = frames.get(&frame) else {
                continue;
            };
            let len =
                ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
            let pieces: Vec<(LoadDir, f64)> = match axis(dir) {
                None => vec![(dir, 1.0)],
                Some(k) => {
                    local += 1;
                    let e = local_axes(a, b, angle)[k];
                    let big = e.iter().fold(0.0_f64, |s, v| s.max(v.abs()));
                    (0..3)
                        .filter(|&c| e[c].abs() > 1e-12 * big)
                        .map(|c| (global[c], e[c]))
                        .collect()
                }
            };
            for (d, f) in pieces {
                let mut l = l.clone();
                match &mut l {
                    FrameLoad::Uniform {
                        dir, w, from, to, ..
                    } => {
                        *dir = d;
                        *w *= f;
                        range(from, to, len);
                    }
                    FrameLoad::Trapezoidal {
                        dir,
                        w1,
                        w2,
                        from,
                        to,
                        frame,
                    } => {
                        *dir = d;
                        *w1 *= f;
                        *w2 *= f;
                        range(from, to, len);
                        if w1 == w2 {
                            l = FrameLoad::Uniform {
                                frame: frame.clone(),
                                dir: d,
                                w: *w1,
                                from: *from,
                                to: *to,
                            };
                        }
                    }
                    FrameLoad::Point { dir, p, .. } => {
                        *dir = d;
                        *p *= f;
                    }
                }
                out.push(l);
            }
        }
        pat.frame_loads = out;
        let mut out = Vec::new();
        for l in std::mem::take(&mut pat.area_loads) {
            match axis(l.dir) {
                None => out.push(l),
                Some(k) => {
                    let Some((pts, angle)) = areas.get(&l.area) else {
                        continue;
                    };
                    local += 1;
                    let e = area_axes(pts, *angle)[k];
                    let big = e.iter().fold(0.0_f64, |s, v| s.max(v.abs()));
                    for c in (0..3).filter(|&c| e[c].abs() > 1e-12 * big) {
                        out.push(AreaLoad {
                            area: l.area.clone(),
                            dir: global[c],
                            q: l.q * e[c],
                        });
                    }
                }
            }
        }
        pat.area_loads = out;
    }
    if local > 0 {
        report.note(format!(
            "{local} loads in local directions written as their global X, Y and Z parts"
        ));
    }
    if kinds > 0 {
        report.note(format!(
            "{kinds} load patterns of a type the text model lacks (hydrostatic, construction) written as Other"
        ));
    }
}

/// A load range as the text gives it back: none when it covers the whole frame.
fn range(from: &mut Option<f64>, to: &mut Option<f64>, len: f64) {
    if from.is_none() && to.is_none() {
        return;
    }
    let (a, b) = (from.unwrap_or(0.0), to.unwrap_or(len));
    if a == 0.0 && (b - len).abs() <= 1e-12 * len.max(1.0) {
        *from = None;
        *to = None;
    } else {
        *from = Some(a);
        *to = Some(b);
    }
}

/// One support and one mass per joint (the text assigns a joint once per story), restraints in the text's
/// words.
fn supports_and_masses(m: &mut Model, report: &mut Report) {
    let mut order: Vec<Id> = Vec::new();
    let mut fixed: HashMap<Id, [bool; 6]> = HashMap::new();
    for s in &m.supports {
        let Ok(r) = s.restraints() else {
            report.not_written("supports (unknown preset)", &reason(""), 1);
            continue;
        };
        let e = fixed.entry(s.node.clone()).or_insert_with(|| {
            order.push(s.node.clone());
            [false; 6]
        });
        for k in 0..6 {
            e[k] |= r[k];
        }
    }
    m.supports = order
        .into_iter()
        .filter_map(|node| {
            let r = fixed[&node];
            let n = r.iter().filter(|v| **v).count();
            let fix = match n {
                0 => return None,
                6 => Fix::Preset("fixed".into()),
                3 if r[..3] == [true; 3] => Fix::Preset("pinned".into()),
                _ => Fix::List(
                    (0..6)
                        .filter(|&k| r[k])
                        .map(|k| DOF_NAMES[k].to_string())
                        .collect(),
                ),
            };
            Some(Support { node, fix })
        })
        .collect();
    let mut order: Vec<Id> = Vec::new();
    let mut sum: HashMap<Id, JointMass> = HashMap::new();
    for j in &m.masses {
        let e = sum.entry(j.node.clone()).or_insert_with(|| {
            order.push(j.node.clone());
            JointMass {
                node: j.node.clone(),
                ux: 0.0,
                uy: 0.0,
                uz: 0.0,
                rx: 0.0,
                ry: 0.0,
                rz: 0.0,
            }
        });
        e.ux += j.ux;
        e.uy += j.uy;
        e.uz += j.uz;
        e.rx += j.rx;
        e.ry += j.ry;
        e.rz += j.rz;
    }
    // The text holds one mass for UX and UY (`MASSUXUY`); a joint whose two differ is written with its UX for
    // both, its UY reported as not written (the program's own text of such a joint has no mass at all).
    let mut differ = 0;
    m.masses = order
        .into_iter()
        .map(|n| {
            let mut j = sum.remove(&n).expect("a mass");
            if j.ux != j.uy {
                differ += 1;
                j.uy = j.ux;
            }
            j
        })
        .collect();
    if differ > 0 {
        report.not_written(
            "masses[].uy (not equal to ux)",
            "the text has one mass for UX and UY: written as UX",
            differ,
        );
    }
}

fn mass_source(m: &mut Model) {
    let cases = m.load_cases.clone();
    let Some(ms) = &mut m.mass_source else {
        return;
    };
    // Loads named by case: their patterns (the program's mass source names patterns).
    by_patterns(&cases, &mut ms.loads);
    if ms.elements
        && ms.joint_masses
        && ms.loads.is_empty()
        && ms.lateral_only
        && ms.lump_at_stories
    {
        m.mass_source = None;
    }
}

/// Combinations of cases or combinations not written are not written either.
fn combinations(m: &mut Model, report: &mut Report) {
    let cases: HashSet<Id> = m
        .load_cases
        .iter()
        .map(|c| c.id.clone())
        .chain(m.spectrum_cases.iter().map(|c| c.id.clone()))
        .collect();
    loop {
        let combos: HashSet<Id> = m.load_combinations.iter().map(|c| c.id.clone()).collect();
        let n = m.load_combinations.len();
        m.load_combinations.retain(|c| {
            c.items.iter().all(|it| match (&it.case, &it.combo) {
                (Some(x), _) => cases.contains(x),
                (None, Some(x)) => combos.contains(x),
                _ => true,
            })
        });
        if m.load_combinations.len() == n {
            break;
        }
        report.not_written(
            "load_combinations (of cases not written)",
            &reason("G8"),
            n - m.load_combinations.len(),
        );
    }
}

/// Grid and gravity models are told apart by their joints' heights when read back.
fn dimension(m: &mut Model) {
    if matches!(m.dimension, Dimension::Grid | Dimension::Gravity) {
        let z0 = m.nodes.first().map(|n| n.z).unwrap_or(0.0);
        let flat = m.nodes.iter().all(|n| (n.z - z0).abs() < 1e-9);
        m.dimension = if flat {
            Dimension::Grid
        } else {
            Dimension::Gravity
        };
    }
}

/// A second frame on the same joints is not written: the reference program keeps one of two identical lines on
/// a story (E0, `e0_identical_on_story`). Two areas on the same corners are both kept (its text of the
/// `area-assign` fixture: a floor and a null area), so areas are written as they are.
fn duplicates(m: &mut Model, given: &mut Given, report: &mut Report) {
    let mut seen: HashSet<Vec<Id>> = HashSet::new();
    let n = m.frames.len();
    // `retain` asks once per frame, in order, so `seen` keeps the first of each.
    retain(&mut m.frames, &mut given.frames, |f| {
        seen.insert(f.nodes.to_vec())
    });
    if m.frames.len() < n {
        report.not_written(
            "frames (a second frame on the same joints: the program that reads this text keeps one)",
            &reason(""),
            n - m.frames.len(),
        );
    }
}

/// Loads on joints, frames or areas not written go with them.
fn orphan_loads(m: &mut Model, report: &mut Report) {
    let nodes: HashSet<&Id> = m.nodes.iter().map(|n| &n.id).collect();
    let frames: HashSet<&Id> = m.frames.iter().map(|f| &f.id).collect();
    let areas: HashSet<&Id> = m.areas.iter().map(|a| &a.id).collect();
    let mut n = 0;
    for p in &mut m.load_patterns {
        let before = p.node_loads.len() + p.frame_loads.len() + p.area_loads.len();
        p.node_loads.retain(|l| nodes.contains(&l.node));
        p.frame_loads.retain(|l| match l {
            FrameLoad::Uniform { frame, .. }
            | FrameLoad::Trapezoidal { frame, .. }
            | FrameLoad::Point { frame, .. } => frames.contains(frame),
        });
        p.area_loads.retain(|l| areas.contains(&l.area));
        n += before - (p.node_loads.len() + p.frame_loads.len() + p.area_loads.len());
    }
    if n > 0 {
        report.not_written(
            "loads (on objects not written)",
            "their object is not written",
            n,
        );
    }
}

/// The steel core of an encased section is a section of its own in the text (`EMBEDDEDSECTION "c"`, defined
/// before): `<section>_CORE`, as the import reads it back.
fn encased_cores(m: &mut Model) {
    let mut cores = Vec::new();
    for s in &m.sections {
        let Some(core) = s.shape.as_ref().and_then(|v| v.get("core")) else {
            continue;
        };
        cores.push(
            json!({ "id": core_id(&s.id), "A": 0.0, "As2": 0.0, "As3": 0.0, "I22": 0.0,
                           "I33": 0.0, "J": 0.0, "shape": core }),
        );
    }
    for c in cores {
        if let Ok(s) = serde_json::from_value(c) {
            m.sections.push(s);
        }
    }
}

/// The name of an encased section's core section.
pub(super) fn core_id(section: &Id) -> String {
    format!("{}_CORE", section.0)
}

/// Groups keep the members the export writes (joints, frames and areas of the prepared model); links in groups
/// and a group's colour are not written. A group named All (any case) is not written either: the program has its
/// own group of every object by that name and drops a text's (measured 2026-11-21, the groups fixture).
fn groups(m: &mut Model, report: &mut Report) {
    let all = m.groups.len();
    m.groups.retain(|g| !g.id.0.eq_ignore_ascii_case("all"));
    if m.groups.len() < all {
        report.not_written(
            "groups (named All)",
            "the group of every object that the program that reads this text makes itself",
            all - m.groups.len(),
        );
    }
    let nodes: HashSet<Id> = m.nodes.iter().map(|n| n.id.clone()).collect();
    let frames: HashSet<Id> = m.frames.iter().map(|f| f.id.clone()).collect();
    let areas: HashSet<Id> = m.areas.iter().map(|a| a.id.clone()).collect();
    let (mut links, mut colours) = (0, 0);
    for g in &mut m.groups {
        g.nodes.retain(|id| nodes.contains(id));
        g.frames.retain(|id| frames.contains(id));
        g.areas.retain(|id| areas.contains(id));
        links += g.links.len();
        g.links.clear();
        colours += usize::from(g.color.take().is_some());
    }
    if links > 0 {
        report.not_written("groups[].links", &reason("G10"), links);
    }
    if colours > 0 {
        report.not_written("groups[].color", &reason(""), colours);
    }
}

/// Joint springs: one per joint (several on a joint added up), on joints the model has, with some stiffness.
pub(crate) fn springs(m: &mut Model) {
    let nodes: HashSet<&Id> = m.nodes.iter().map(|n| &n.id).collect();
    let mut merged: Vec<Spring> = Vec::new();
    let mut at: HashMap<Id, usize> = HashMap::new();
    for s in &m.springs {
        if !nodes.contains(&s.node) {
            continue;
        }
        let k = *at.entry(s.node.clone()).or_insert_with(|| {
            merged.push(Spring {
                node: s.node.clone(),
                ..Spring::default()
            });
            merged.len() - 1
        });
        let t = &mut merged[k];
        t.ux += s.ux;
        t.uy += s.uy;
        t.uz += s.uz;
        t.rx += s.rx;
        t.ry += s.ry;
        t.rz += s.rz;
    }
    merged.retain(|s| s.as_array().iter().any(|v| *v != 0.0));
    m.springs = merged;
}

/// Joints with nothing attached, assigned or loaded are not written (the text has no such joints).
fn unused_joints(m: &mut Model, given: &mut Given, report: &mut Report) {
    let mut used: HashSet<Id> = HashSet::new();
    used.extend(m.frames.iter().flat_map(|f| f.nodes.iter().cloned()));
    used.extend(m.areas.iter().flat_map(|a| a.nodes.iter().cloned()));
    used.extend(m.links.iter().flat_map(|l| l.nodes.iter().cloned()));
    used.extend(m.supports.iter().map(|s| s.node.clone()));
    used.extend(m.masses.iter().map(|s| s.node.clone()));
    used.extend(m.springs.iter().map(|s| s.node.clone()));
    used.extend(
        m.load_patterns
            .iter()
            .flat_map(|p| p.node_loads.iter().map(|l| l.node.clone())),
    );
    used.extend(
        m.nodes
            .iter()
            .filter(|n| n.diaphragm.is_some())
            .map(|n| n.id.clone()),
    );
    let n = m.nodes.iter().filter(|x| !used.contains(&x.id)).count();
    if n > 0 {
        report.not_written(
            "nodes (nothing attached, assigned or loaded)",
            &reason(""),
            n,
        );
        retain(&mut m.nodes, &mut given.nodes, |x| used.contains(&x.id));
    }
}

/// Stories: the model's (or the app's grid's), else one per height of a floor, beam or column end (the base
/// the lowest), named Base, Story1, Story2, ...
fn stories(m: &mut Model, report: &mut Report) {
    let levels = labels::story_levels(m);
    if !levels.is_empty() {
        m.stories = levels.into_iter().map(|(id, z)| Story { id, z }).collect();
        return;
    }
    let p = pos(m);
    let lim = m.angle_limits();
    let mut zs: Vec<f64> = Vec::new();
    for f in &m.frames {
        let (Some(a), Some(b)) = (p.get(&f.nodes[0]), p.get(&f.nodes[1])) else {
            continue;
        };
        if frame_prefix(*a, *b, lim.column, lim.beam_floor) != "D" {
            zs.extend([a[2], b[2]]);
        }
    }
    for a in &m.areas {
        let pts: Option<Vec<Vec3>> = a.nodes.iter().map(|id| p.get(id).copied()).collect();
        if let Some(pts) = pts.filter(|pts| area_prefix(pts, lim.beam_floor) == "F") {
            zs.extend(pts.iter().map(|q| q[2]));
        }
    }
    if zs.is_empty() {
        zs = m.nodes.iter().map(|n| n.z).collect();
    }
    zs.sort_by(f64::total_cmp);
    let mut levels: Vec<f64> = Vec::new();
    for z in zs {
        if levels.last().is_none_or(|l| z - l > 1e-6) {
            levels.push(z);
        }
    }
    if levels.is_empty() {
        levels.push(0.0);
    }
    m.stories = levels
        .iter()
        .enumerate()
        .map(|(k, &z)| Story {
            id: Id(if k == 0 {
                "Base".into()
            } else {
                format!("Story{k}")
            }),
            z,
        })
        .collect();
    report.note(format!(
        "the model has no stories: {} levels written from the heights of its floors, beams and column ends",
        m.stories.len()
    ));
}

/// The app's grid as the text gives it back (a first cartesian system; one line each way when the model has
/// no grid), with the stories.
fn grid(m: &mut Model, report: &mut Report) {
    let gui = m.gui.take().unwrap_or_else(|| json!({}));
    let other: Vec<&String> = gui
        .as_object()
        .map(|o| o.keys().filter(|k| *k != "grid").collect())
        .unwrap_or_default();
    if !other.is_empty() {
        report.not_written("gui (views and app settings)", &reason(""), other.len());
    }
    let (x0, y0) = m
        .nodes
        .iter()
        .fold(None, |acc: Option<(f64, f64)>, n| {
            Some(acc.map_or((n.x, n.y), |(x, y)| (x.min(n.x), y.min(n.y))))
        })
        .unwrap_or((0.0, 0.0));
    let g = gui.get("grid").cloned().unwrap_or(Value::Null);
    let line = |l: &Value| {
        let mut out = json!({
            "label": l.get("label").and_then(Value::as_str).unwrap_or(""),
            "coord": l.get("coord").and_then(Value::as_f64).unwrap_or(0.0),
        });
        if l.get("visible") == Some(&json!(false)) {
            out["visible"] = json!(false);
        }
        if let Some(b) = l.get("bubble").and_then(Value::as_str) {
            if matches!(b, "end" | "start") {
                out["bubble"] = json!(b);
            }
        }
        out
    };
    let lines = |dir: &str| -> Vec<Value> {
        g.get(dir)
            .and_then(Value::as_array)
            .map(|a| a.iter().map(line).collect())
            .unwrap_or_default()
    };
    let (mut x, mut y) = (lines("x"), lines("y"));
    if x.is_empty() {
        x.push(json!({ "label": "A", "coord": x0, "bubble": "end" }));
    }
    if y.is_empty() {
        y.push(json!({ "label": "1", "coord": y0, "bubble": "start" }));
    }
    let name = g.get("name").and_then(Value::as_str).unwrap_or("G1");
    let stories: Vec<Value> = m
        .stories
        .iter()
        .map(|s| json!({ "label": s.id.0, "z": s.z }))
        .collect();
    // Always a bubble size (the program's default 1.25 m when the model gives none): without one, the program
    // opens nothing of a file in which an area has a diaphragm (measured 2026-11-21, ETABS 23.3.2).
    let bubble = g
        .get("bubble")
        .and_then(Value::as_f64)
        .unwrap_or(1.25 / m.units.metres());
    let grid = json!({ "name": name, "x": x, "y": y, "stories": stories, "bubble": bubble });
    m.gui = Some(json!({ "grid": grid }));
}
