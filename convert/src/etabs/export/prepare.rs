//! The model the exporter writes: the given model with what the text or the rules cannot hold yet taken out
//! (reported as not written, naming the task that will write it) and every value in the form the importer gives
//! back, so that importing the text returns exactly this model.

use std::collections::{HashMap, HashSet};

use osab_solver::axes::{add, area_axes, dot, local_axes, scale, sub, Vec3};
use osab_solver::model::{
    AreaCardinal, AreaLoad, AreaMesh, AreaMeshWord, AreaPropertyType, Dimension, EndOffsets, Fix,
    FloorMesh, FrameKind, FrameLoad, JointMass, LoadDir, MaterialPivot, MaterialRule, MaterialType,
    Measure, MeshSetting, MeshSettings, MeshWord, Nonprismatic, NonprismaticSegment, PatternType,
    Release, ShellType, SlabType, Story, Support, DOF_NAMES,
};
use osab_solver::model::{
    AutoLoad, LoadPattern, MassLoad, ModalType, PDeltaMethod, WindPoint, WindSemiRigid,
};
use osab_solver::seismic::PeriodKind;
use osab_solver::{Id, Model};
use serde_json::{json, Value};

use super::super::labels::{self, area_prefix, frame_prefix, Given};
use super::WRITTEN;
use crate::core::export_prep::{
    cases_into_patterns, drawing_only_offsets, keep_fields, object_frame_mass, reason,
    self_weight_as_modifiers, springs,
};
use crate::core::spring_sides::point_side;
use crate::core::stages::{is_all_objects_group, name_for_listed_all, rename_group_in_stages};
use crate::report::Report;
use crate::units::Units;
use crate::ExportOptions;

/// Top-level parts not written, with the task that will write them ("" when the format has no such data).
const LATER: &[(&str, &str)] = &[];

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

fn pos(m: &Model) -> HashMap<Id, Vec3> {
    m.nodes
        .iter()
        .map(|n| (n.id.clone(), [n.x, n.y, n.z]))
        .collect()
}

/// The model the exporter writes, its labels (index-aligned) and the report so far.
pub fn prepared(model: &Model, opts: &ExportOptions) -> (Model, Given, Report) {
    let mut report = Report::default();
    // Cracking marks as file format 4 has them (an older file's unmarked floors and beams marked considered).
    let (mut m, reversed) = model.with_explicit_cracking().oriented();
    crate::fill_output_stations(&mut m);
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
    let has_fiber_walls = m.areas.iter().any(|a| {
        m.area_section(&a.section)
            .is_some_and(|s| m.area_has_fiber_wall(a, s))
    });
    for case in &mut m.load_cases {
        if let Some(nl) = &mut case.nonlinear {
            if has_fiber_walls && nl.stages.is_none() {
                nl.events = Some(osab_solver::model::Events::Off);
            } else if nl.events.take().is_some() {
                report.not_written(
                    "load_cases[].nonlinear.events",
                    "the text has no key for disabling event-to-event stepping",
                    1,
                );
            }
            if nl.tolerance.take().is_some() {
                report.not_written(
                    "load_cases[].nonlinear.tolerance",
                    "the text import does not read static nonlinear convergence tolerance",
                    1,
                );
            }
            if nl.iterations.take().is_some() {
                report.not_written(
                    "load_cases[].nonlinear.iterations",
                    "the text import does not read static nonlinear iteration limits",
                    1,
                );
            }
            if nl.max_steps.take().is_some() {
                report.not_written(
                    "load_cases[].nonlinear.max_steps",
                    "the text import does not read a limit on the steps of a static nonlinear case",
                    1,
                );
            }
            let td_active = matches!(nl.time_effects, Some(Value::Bool(true) | Value::Object(_)));
            if !td_active {
                nl.time_effects = None;
                nl.time_steps = None;
                nl.time_grid = None;
                nl.frame_creep = None;
            }
            if let Some(control) = &mut nl.control {
                if let Some(monitor) = control
                    .monitor
                    .as_ref()
                    .and_then(|id| m.monitors.iter().find(|m| &m.id == id))
                {
                    if let Ok(Measure::Joint(joint, dof)) = monitor.measure() {
                        control.joint = Some(joint.clone());
                        control.dof = Some(dof);
                        control.monitor = None;
                    }
                }
            }
        }
    }
    drawing_only_offsets(&mut m, &mut report);
    object_frame_mass(&mut m, &mut report);
    top_level(&mut m, &mut report);
    rigid_links(&mut m, &mut report);
    {
        let at = pos(&m);
        let mut zero = 0;
        retain(&mut m.links, &mut given.links, |l| {
            let (Some(a), Some(b)) = (at.get(&l.nodes[0]), at.get(&l.nodes[1])) else {
                return false;
            };
            let len =
                ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
            if len < 1e-9 {
                zero += 1;
                false
            } else {
                true
            }
        });
        if zero > 0 {
            report.not_written(
                "links (zero-length)",
                "ETABS text has no direction key for zero-length two-joint links",
                zero,
            );
        }
    }
    if m.links.is_empty() {
        given.links.clear();
    }
    cases_into_patterns(&mut m, &mut report);
    object_fields(&mut m, &mut report);
    trusses(&mut m, &mut report);
    mesh(&mut m, &mut report);
    materials(&mut m, &mut report);
    limit_states(&mut m, &mut report);
    sections(&mut m, &mut given, &mut report);
    area_sections(&mut m, &mut given, &mut report);
    frames_and_areas(&mut m);
    duplicates(&mut m, &mut given, &mut report);
    orphan_loads(&mut m, &mut report);
    loads(&mut m, &mut report);
    supports_and_masses(&mut m, &mut report);
    mass_source(&mut m);
    p_delta(&mut m, &mut report);
    spectrum_functions(&mut m, &mut report);
    super::time::prepare_functions(&mut m, &mut report);
    super::time::prepare_cases(&mut m, &mut report);
    dimension(&mut m);
    staged_cases(&mut m, &mut report);
    combinations(&mut m, &mut report);
    springs(&mut m, &mut report);
    for spring in &mut m.springs {
        if point_side(spring).is_err() {
            report.not_written(
                "springs[].one_sided (point spring directions)",
                "the text uses one option for all active translations; the spring acts both ways",
                1,
            );
            spring.one_sided.clear();
        }
    }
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

/// Modal cases: Eigen (`LOADCASE "Modal" TYPE "Modal - Eigen"`, `MAXMODES`) or Ritz with its starting loads
/// (`ACCEL "UX"` or `LOADPAT "p"`, each with its `MAXCYC`). A Ritz start on a pattern the export does not write
/// is taken off.
fn modal(m: &mut Model, report: &mut Report) {
    let patterns: HashSet<&Id> = m.load_patterns.iter().map(|p| &p.id).collect();
    let mut removed = 0;
    for c in m.modal.iter_mut().chain(&mut m.modal_cases) {
        if c.kind == ModalType::Ritz {
            let n = c.starts.len();
            c.starts.retain(|s| {
                s.accel.is_some() || s.pattern.as_ref().is_some_and(|p| patterns.contains(p))
            });
            removed += n - c.starts.len();
        }
    }
    if removed > 0 {
        report.not_written("modal.starts (patterns not written)", &reason(""), removed);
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
/// become their patterns; no method: nothing written. The text has no chord-only geometric stiffness: the
/// consistent one is written, and the report says so.
fn p_delta(m: &mut Model, report: &mut Report) {
    if let Some(p) = m
        .p_delta
        .as_mut()
        .filter(|p| p.geometric_stiffness == osab_solver::model::GeometricStiffness::ChordOnly)
    {
        p.geometric_stiffness = Default::default();
        report.not_written(
            "p_delta.geometric_stiffness (chord only)",
            "the text has no such option; the frames' geometric stiffness is the consistent one there",
            1,
        );
    }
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
/// but one with site coefficients given (`fa`, `fv`) as its points: the program's text shows no such values.
/// ASCE 7-22 and KDS 41 17 00 spectra as the program's own, except a KDS one with SDS and
/// SD1 given, or with a TL other than 5 s (the program takes 5 s, reading no TL from a text):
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

/// The automatic lateral loads the text holds (the import's records);
/// the others are not written (their pattern keeps its other loads). Story names
/// follow the levels written (`story_z`: the model's before [`stories`]); missing story limits are written as the
/// top story and the base (their meaning).
fn lateral(model: &mut Model, story_z: &HashMap<Id, f64>, report: &mut Report) {
    use super::super::loads::{CT_TYPES, KDS_CT_TYPES};
    let levels: Vec<(Id, f64)> = model
        .stories
        .iter()
        .map(|story| (story.id.clone(), story.z))
        .collect();
    let rename = |id: &Id| -> Option<Id> {
        let height = *story_z.get(id)?;
        levels
            .iter()
            .find(|level| (level.1 - height).abs() < 1e-6)
            .map(|level| level.0.clone())
    };
    let (top, base) = match (levels.last(), levels.first()) {
        (Some(top), Some(base)) => (top.0.clone(), base.0.clone()),
        _ => (Id::default(), Id::default()),
    };
    let story = |story: &Option<Id>, default: &Id| -> Option<Id> {
        match story {
            Some(id) => rename(id),
            None => Some(default.clone()),
        }
    };
    let in_table = |table: &[(f64, f64)], ct: f64, x: f64| {
        table.iter().any(|&(table_ct, table_x)| {
            (table_ct - ct).abs() < 1e-12 && (table_x - x).abs() < 1e-12
        })
    };
    let has_modal = model.has_modal();
    let areas: HashSet<Id> = model.areas.iter().map(|area| area.id.clone()).collect();
    let diaphragms: HashSet<Id> = model
        .diaphragms
        .iter()
        .map(|diaphragm| diaphragm.id.clone())
        .collect();
    let semi_rigid: HashSet<Id> = model
        .diaphragms
        .iter()
        .filter(|diaphragm| diaphragm.semi_rigid)
        .map(|diaphragm| diaphragm.id.clone())
        .collect();
    let mut nondefault_kds_periods = Vec::new();
    let mut omitted_overwrites = 0;
    for pattern in &mut model.load_patterns {
        // Why the pattern's automatic loads are not written, if they are not.
        // A later check's reason replaces an earlier one.
        let mut rejection: Option<&str> = None;
        // Resolve the stories and check the supported settings for each seismic method.
        if let Some(seismic) = &mut pattern.seismic {
            let (top_story, bottom_story) = (
                story(&seismic.top_story, &top),
                story(&seismic.bottom_story, &base),
            );
            if top_story.is_none() || bottom_story.is_none() {
                rejection = Some("seismic loads between stories not written");
            } else if seismic.fa.is_some() || seismic.fv.is_some() {
                rejection = Some("seismic loads with the user's site coefficients Fa, Fv");
            } else if seismic.period != PeriodKind::User
                && !in_table(&CT_TYPES, seismic.ct, seismic.x)
            {
                rejection = Some("seismic loads with Ct and x not one of the four of the program that reads this text");
            } else if seismic.period == PeriodKind::Program && !has_modal {
                rejection =
                    Some("seismic loads with the period from the modes, and no modal case written");
            }
            seismic.top_story = top_story;
            seismic.bottom_story = bottom_story;
            omitted_overwrites += rename_overwrites(&mut seismic.ecc_overrides, &rename);
        }
        if let Some(seismic) = &mut pattern.seismic_spectrum {
            let kds = pattern.auto == Some(AutoLoad::Kds);
            if kds && seismic.tl != Some(5.0) {
                nondefault_kds_periods.push(pattern.id.0.clone());
            }
            let (top_story, bottom_story) = (
                story(&seismic.top_story, &top),
                story(&seismic.bottom_story, &base),
            );
            let table: &[(f64, f64)] = if kds { &KDS_CT_TYPES } else { &CT_TYPES };
            if top_story.is_none() || bottom_story.is_none() {
                rejection = Some("seismic loads between stories not written");
            } else if kds && (seismic.zone.is_none() || seismic.site.is_none()) {
                rejection = Some("KDS 41 17 00 seismic loads with SDS and SD1 given (the text takes a zone and site class)");
            } else if seismic.period != PeriodKind::User && !in_table(table, seismic.ct, seismic.x)
            {
                rejection = Some("seismic loads with Ct and x the text cannot name");
            } else if seismic.period == PeriodKind::Program && !has_modal {
                rejection =
                    Some("seismic loads with the period from the modes, and no modal case written");
            }
            seismic.top_story = top_story;
            seismic.bottom_story = bottom_story;
            omitted_overwrites += rename_overwrites(&mut seismic.ecc_overrides, &rename);
        }
        prepare_automatic_wind(
            pattern,
            &story,
            (&top, &base),
            has_modal,
            &areas,
            report,
            &mut rejection,
        );
        prepare_user_lateral_loads(
            pattern,
            &rename,
            &diaphragms,
            &semi_rigid,
            report,
            &mut rejection,
        );
        if pattern.auto != Some(AutoLoad::UserWind) && pattern.reversible {
            report.not_written(
                "load_patterns[].reversible (not user wind loads)",
                &reason(""),
                1,
            );
            pattern.reversible = false;
        }
        if let Some(why) = rejection {
            report.not_written(
                &format!("load_patterns[].auto ({why})"),
                "the pattern keeps its other loads",
                1,
            );
            pattern.auto = None;
            pattern.seismic = None;
            pattern.seismic_spectrum = None;
            pattern.wind = None;
            pattern.wind_loads.clear();
            pattern.wind_point = WindPoint::default();
            pattern.wind_semi_rigid = WindSemiRigid::default();
            pattern.reversible = false;
        }
    }
    drop_unexposed_kds_wind(model, report);
    if omitted_overwrites > 0 {
        report.not_written(
            "load_patterns[].seismic ecc_overrides (at a level no story is written at)",
            "the text names the story of each overwrite",
            omitted_overwrites,
        );
    }
    if !nondefault_kds_periods.is_empty() {
        report.note(format!(
            "KDS 41 17 00 seismic patterns with TL other than 5 s ({}): TL is written, but the program that reads this text does not read \
             it from a text and takes 5 s",
            nondefault_kds_periods.join(", ")
        ));
    }
    report_kds_wind_settings(model, report);
}

/// Check the wind settings the text can hold and keep pressure coefficients for areas written.
fn prepare_automatic_wind(
    pattern: &mut LoadPattern,
    story: &dyn Fn(&Option<Id>, &Id) -> Option<Id>,
    (top, base): (&Id, &Id),
    has_modal: bool,
    areas: &HashSet<Id>,
    report: &mut Report,
    rejection: &mut Option<&'static str>,
) {
    if let Some(wind) = &mut pattern.wind {
        let asce722 = pattern.auto == Some(AutoLoad::Asce722);
        let (top_story, bottom_story) =
            (story(&wind.top_story, top), story(&wind.bottom_story, base));
        let kds = pattern.auto == Some(AutoLoad::KdsWind);
        let along = |axis: f64| {
            let difference = (wind.angle - axis).rem_euclid(360.0);
            difference.min(360.0 - difference) < 1e-9
        };
        if top_story.is_none() || bottom_story.is_none() {
            *rejection = Some("wind loads between stories not written");
        } else if kds && !(along(0.0) || along(90.0)) {
            *rejection = Some(
                "KDS 41 12 00 wind at an angle other than 0 or 90 degrees (the text has the X and Y directions)",
            );
        } else if kds && wind.flexible && wind.gd.is_none() && !has_modal {
            *rejection =
                Some("KDS 41 12 00 wind on a flexible building, and no modal case written");
        } else if kds && wind.high_rise && (wind.across || wind.torsion) && !has_modal {
            *rejection = Some(
                "KDS 41 12 00 high-rise across-wind or torsional wind, and no modal case written",
            );
        } else if kds && wind.simplified && ![1.0, 1.5, 2.0].contains(&wind.ce) {
            *rejection = Some("KDS 41 12 00 simplified wind with a Ce other than 1, 1.5 or 2 (the list of the program that reads this text)");
        } else if !kds && !wind.widths.is_empty() {
            *rejection = Some(
                "wind loads with the user's exposure widths (the ETABS text keeps one of them)",
            );
        } else if asce722 && wind.cp_windward.is_some() {
            *rejection = Some(
                "ASCE 7-22 wind loads with the user's pressure coefficients (the ETABS text keeps one pair)",
            );
        } else if asce722 && wind.case == 4 && !wind.all_cases && wind.e1 * wind.e2 < 0.0 {
            *rejection = Some("ASCE 7-22 wind load case 4 with eccentricities of opposite signs (no case of the program that reads this text)");
        }
        wind.top_story = top_story;
        wind.bottom_story = bottom_story;
        let before = wind.area_cp.len();
        wind.area_cp
            .retain(|coefficient| areas.contains(&coefficient.area));
        if wind.area_cp.len() < before {
            report.not_written(
                "load_patterns[].wind.area_cp (on areas not written)",
                "their area is not written",
                before - wind.area_cp.len(),
            );
        }
    }
}

/// Keep user wind and seismic loads whose stories, diaphragms and placement rules can be written.
fn prepare_user_lateral_loads(
    pattern: &mut LoadPattern,
    rename: &dyn Fn(&Id) -> Option<Id>,
    diaphragms: &HashSet<Id>,
    semi_rigid: &HashSet<Id>,
    report: &mut Report,
    rejection: &mut Option<&'static str>,
) {
    if matches!(
        pattern.auto,
        Some(AutoLoad::UserWind | AutoLoad::UserSeismic)
    ) {
        let mut kept = Vec::new();
        for mut load in std::mem::take(&mut pattern.wind_loads) {
            match rename(&load.story) {
                Some(story) if diaphragms.contains(&load.diaphragm) => {
                    load.story = story;
                    kept.push(load);
                }
                _ => report.not_written(
                    "load_patterns[].wind_loads (at a story or diaphragm not written)",
                    "their story or diaphragm is not written",
                    1,
                ),
            }
        }
        pattern.wind_loads = kept;
        // The text's reading (the import's): user wind loads at their coordinates, user seismic loads at
        // the centre of mass or at their coordinates, on a semi-rigid floor at its joint nearest the centre
        // of mass. Another rule would move the loads: the pattern's automatic loads are not written then.
        let on_semi_rigid = pattern
            .wind_loads
            .iter()
            .any(|load| semi_rigid.contains(&load.diaphragm));
        if pattern.auto == Some(AutoLoad::UserWind) && pattern.wind_point != WindPoint::Coordinates
        {
            *rejection = Some(
                "user wind loads at the centre of mass (the text has them at their coordinates)",
            );
        } else if on_semi_rigid && pattern.wind_semi_rigid != WindSemiRigid::NearestJoint {
            *rejection = Some(
                "user wind or seismic loads on a semi-rigid floor not at its joint nearest the centre of mass",
            );
        } else if pattern.wind_semi_rigid != WindSemiRigid::NearestJoint {
            // Rigid floors only: no effect.
            pattern.wind_semi_rigid = WindSemiRigid::NearestJoint;
        }
        if pattern.auto == Some(AutoLoad::UserSeismic)
            && pattern.wind_point == WindPoint::Coordinates
        {
            for load in &mut pattern.wind_loads {
                load.ecc_ratio = 0.0;
            }
        }
    }
}

/// KDS 41 12 00 wind: the text holds the height and widths, and the program uses them;
/// the writer works them out like the
/// story forces do. A pattern without an exposed diaphragm level of some width (OSAB gives it no loads) has none
/// to write: with widths of 0 the program's loads are NaN.
fn drop_unexposed_kds_wind(model: &mut Model, report: &mut Report) {
    let unexposed: Vec<usize> = model
        .load_patterns
        .iter()
        .enumerate()
        .filter(|(_, pattern)| {
            pattern.auto == Some(AutoLoad::KdsWind)
                && pattern.wind.as_ref().is_some_and(|wind| {
                    !matches!(osab_solver::wind::kds_dimensions(model, wind),
                            Some((height, width, _)) if height > 0.0 && width > 0.0)
                })
        })
        .map(|(index, _)| index)
        .collect();
    for index in unexposed {
        let pattern = &mut model.load_patterns[index];
        report.not_written(
            "load_patterns[].auto (KDS 41 12 00 wind loads without a diaphragm level of some width in range: the \
             text needs the building's height and widths)",
            "the pattern keeps its other loads",
            1,
        );
        pattern.auto = None;
        pattern.wind = None;
    }
}

/// KDS 41 12 00 wind settings the program's text or loads keep otherwise.
fn report_kds_wind_settings(model: &Model, report: &mut Report) {
    let kds_wind: Vec<(&str, &osab_solver::wind::WindCode)> = model
        .load_patterns
        .iter()
        .filter(|pattern| pattern.auto == Some(AutoLoad::KdsWind))
        .filter_map(|pattern| {
            pattern
                .wind
                .as_ref()
                .map(|wind| (pattern.id.0.as_str(), wind))
        })
        .collect();
    let along_y = |wind: &osab_solver::wind::WindCode| {
        let difference = (wind.angle - 90.0).rem_euclid(360.0);
        difference.min(360.0 - difference) < 1e-9
    };
    for (what, matches_setting) in [
        (
            "KDS 41 12 00 wind patterns with the user's mode shape exponent (the ETABS text keeps no value: written \
             as that program's own)",
            &(|wind: &osab_solver::wind::WindCode| wind.beta.is_some()) as &dyn Fn(&osab_solver::wind::WindCode) -> bool,
        ),
        (
            "KDS 41 12 00 simplified wind along Y (the program that reads this text gives it no loads)",
            &|wind: &osab_solver::wind::WindCode| wind.simplified && along_y(wind),
        ),
        (
            "KDS 41 12 00 simplified wind with Ce 1 or 1.5 (the program that reads this text takes its list's position, 0 or 1, for \
             Ce)",
            &|wind: &osab_solver::wind::WindCode| wind.simplified && wind.ce < 2.0,
        ),
        (
            "KDS 41 12 00 high-rise wind along Y (the program that reads this text reads such a pattern as a wind along \
             X)",
            &|wind: &osab_solver::wind::WindCode| wind.high_rise && along_y(wind),
        ),
    ] {
        let names: Vec<&str> = kds_wind
            .iter()
            .filter(|(_, wind)| matches_setting(wind))
            .map(|(name, _)| *name)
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
        let why = match key.as_str() {
            "acceptance" => "the text has no acceptance checks".into(),
            "wall_element" | "slab_element" => {
                "OSAB-only element formulation setting: the text has no key for it".into()
            }
            _ => reason(task),
        };
        report.not_written(&key, &why, n);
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
        nonlinear: Default::default(),
        fiber_hinge: None,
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
            "hinges",
        ],
        &[],
        json!({ "id": "x", "type": "frame", "nodes": ["a", "b"] }),
        report,
    );
    let mut hinge_yields = 0;
    for f in &mut m.frames {
        for h in &mut f.hinges {
            if h.yield_values.take().is_some() {
                hinge_yields += 1;
            }
        }
    }
    if hinge_yields > 0 {
        report.not_written(
            "frames[].hinges[].yield",
            "the text has no per-assignment hinge yield override",
            hinge_yields,
        );
    }
    // Lower library fiber-wall hinges (rules and even/listed definitions) into explicit listed
    // FiberPM3 properties (one per generated entry and width) and drop capacity-only hinges.
    prepare_library_hinges(m, report);

    let assigned_hinges: HashSet<&Id> = m
        .frames
        .iter()
        .flat_map(|f| f.hinges.iter().map(|h| &h.property))
        .collect();
    let prop_neg_limit: HashMap<
        &Id,
        (
            osab_solver::model::HingeDirection,
            Option<osab_solver::model::hinges::NegativeLimit>,
        ),
    > = m
        .hinge_properties
        .iter()
        .map(|p| (&p.id, (p.direction, p.negative_limit)))
        .collect();
    let mut frame_neg_conflicts = 0usize;
    for f in &m.frames {
        let mut first: Option<Option<osab_solver::model::hinges::NegativeLimit>> = None;
        for h in &f.hinges {
            let Some((dir, nl)) = prop_neg_limit.get(&h.property) else {
                continue;
            };
            if !matches!(
                dir,
                osab_solver::model::HingeDirection::M2 | osab_solver::model::HingeDirection::M3
            ) {
                continue;
            }
            match &first {
                None => first = Some(*nl),
                Some(prev) if prev != nl => {
                    frame_neg_conflicts += 1;
                    break;
                }
                _ => {}
            }
        }
    }
    if frame_neg_conflicts > 0 {
        report.not_written(
            "frames[].hinges (conflicting negative_limit)",
            "ETABS holds one hinge overwrite per frame: first bending hinge's negative limit written",
            frame_neg_conflicts,
        );
    }
    let default_neg = Some(osab_solver::model::hinges::NegativeLimit {
        ratio: 0.1,
        relative_length: Some(0.02),
    });
    let mut unassigned_neg = 0usize;
    for p in &m.hinge_properties {
        if matches!(
            p.direction,
            osab_solver::model::HingeDirection::M2 | osab_solver::model::HingeDirection::M3
        ) && !assigned_hinges.contains(&p.id)
            && p.negative_limit.is_some()
            && p.negative_limit != default_neg
        {
            unassigned_neg += 1;
        }
    }
    if unassigned_neg > 0 {
        report.not_written(
            "hinge_properties[].negative_limit (unassigned)",
            "ETABS writes hinge negative-stiffness limits per frame, not on unassigned properties",
            unassigned_neg,
        );
    }
    for p in &mut m.hinge_properties {
        if p.behaviour == osab_solver::model::HingeBehaviour::Capacity
            || matches!(
                p.effective_kind(),
                osab_solver::model::HingeKind::FiberWall
                    | osab_solver::model::HingeKind::FiberFrame
            )
        {
            continue;
        }
        if p.kind.is_none() {
            p.kind = Some(osab_solver::model::HingeKind::MomentRotation);
        }
        if let Some(pv) = &mut p.pivot {
            if pv.eta != 0.0 {
                report.not_written(
                    "hinge_properties[].pivot.eta",
                    "OSAB pivot hysteresis only takes eta 0",
                    1,
                );
                pv.eta = 0.0;
            }
        }
        if p.relative.moment || p.relative.rotation {
            let f_scale = if p.relative.moment {
                p.yield_values.and_then(|y| y.moment)
            } else {
                Some(1.0)
            };
            let d_scale = if p.relative.rotation {
                p.yield_values.and_then(|y| y.rotation)
            } else {
                Some(1.0)
            };
            if let (Some(fs), Some(ds)) = (f_scale, d_scale) {
                for pt in &mut p.points {
                    pt[0] *= ds;
                    pt[1] *= fs;
                }
                if let Some(neg) = &mut p.negative {
                    for pt in neg {
                        pt[0] *= ds;
                        pt[1] *= fs;
                    }
                }
                if p.relative.rotation {
                    for v in p.limits.values_mut() {
                        *v *= ds;
                    }
                }
            } else {
                report.not_written(
                    "hinge_properties[].relative",
                    "relative hinge property without yield values: written unscaled",
                    1,
                );
            }
            p.relative = Default::default();
            p.yield_values = None;
        } else if p.yield_values.take().is_some() {
            report.not_written(
                "hinge_properties[].yield",
                "unused yield values on an absolute hinge property",
                1,
            );
        }
        let extra: Vec<String> = p
            .limits
            .keys()
            .filter(|k| !matches!(k.as_str(), "IO" | "LS" | "CP"))
            .cloned()
            .collect();
        if !extra.is_empty() {
            report.not_written(
                "hinge_properties[].limits",
                "ETABS text only holds IO, LS and CP hinge limits",
                extra.len(),
            );
            for k in extra {
                p.limits.remove(&k);
            }
        }
        if p.points.len() > 5 {
            report.not_written(
                "hinge_properties[].points (beyond 5 points)",
                "ETABS text holds at most 5 backbone points (B, C, CD, D, E) per side: extra points not written",
                p.points.len() - 5,
            );
            p.points.truncate(5);
        }
        if let Some(neg) = &mut p.negative {
            if neg.len() > 5 {
                report.not_written(
                    "hinge_properties[].negative (beyond 5 points)",
                    "ETABS text holds at most 5 backbone points (-B, -C, -CD, -D, -E) per side: extra points not written",
                    neg.len() - 5,
                );
                neg.truncate(5);
            }
        }
        let cd_shape_bad = |pts: &[[f64; 2]]| -> bool {
            if pts.len() != 5 {
                return false;
            }
            let fc = pts[1][1].abs();
            let fcd = pts[2][1].abs();
            let fd = pts[3][1].abs();
            let tol = 1e-9 * fc.max(fd).max(1.0);
            fcd > fc + tol || fcd < fd - tol
        };
        let pos_has_cd = p.points.len() == 5;
        let neg_has_cd = p
            .negative
            .as_deref()
            .map_or(pos_has_cd, |neg| neg.len() == 5);
        if pos_has_cd != neg_has_cd {
            report.not_written(
                "hinge_properties[].points (5-point asymmetric slots)",
                "ETABS CDPOINTSEXPOSED applies to both sides, while only one side has 5 points",
                1,
            );
        }
        if cd_shape_bad(&p.points) || p.negative.as_deref().is_some_and(cd_shape_bad) {
            report.not_written(
                "hinge_properties[].points (5-point CD force outside C..D)",
                "ETABS CD slot sits between C and D forces: written to CD slot anyway",
                1,
            );
        }
    }
    for p in &mut m.link_properties {
        for (dof, law) in &mut p.nonlinear {
            if law.law == osab_solver::model::LawKind::Plastic {
                if let Some(pv) = &mut law.pivot {
                    if pv.eta != 0.0 {
                        report.not_written(
                            &format!("link_properties[].nonlinear.{dof}.pivot.eta"),
                            "OSAB pivot hysteresis only takes eta 0",
                            1,
                        );
                        pv.eta = 0.0;
                    }
                }
            }
            if !law.limits.is_empty() {
                let extra: Vec<String> = law
                    .limits
                    .keys()
                    .filter(|k| !matches!(k.as_str(), "IO" | "LS" | "CP"))
                    .cloned()
                    .collect();
                if !extra.is_empty() {
                    report.not_written(
                        &format!(
                            "link_properties[].nonlinear.{dof}.limits (other than IO, LS and CP)"
                        ),
                        "ETABS text only holds IO, LS and CP limits, and has no link deformation limits",
                        extra.len(),
                    );
                    for k in extra {
                        law.limits.remove(&k);
                    }
                }
                if !law.limits.is_empty() {
                    report.not_written(
                        &format!("link_properties[].nonlinear.{dof}.limits"),
                        "ETABS text has no plastic link deformation limits",
                        law.limits.len(),
                    );
                    law.limits.clear();
                }
            }
        }
    }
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
            "user_mesh",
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
            "wall_reinforcement",
            "creep_reinforcement",
            "hinges",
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
        &[
            "id",
            "loads",
            "cracked",
            "nonlinear",
            "stiffness_from",
            "stiffness",
        ],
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
        let linear: HashSet<Id> = (m.load_cases.iter_mut())
            .filter_map(|c| c.cracked.take().map(|_| c.id.clone()))
            .collect();
        report.not_written(
            "load_cases[].cracked (no cracking settings: written as linear cases)",
            &reason(""),
            linear.len(),
        );
        // A linear case has no stiffness to give.
        let n = (m.load_cases.iter_mut().map(|c| &mut c.stiffness_from))
            .chain(m.modal.iter_mut().map(|c| &mut c.stiffness_from))
            .chain(m.modal_cases.iter_mut().map(|c| &mut c.stiffness_from))
            .chain(m.buckling_cases.iter_mut().map(|c| &mut c.stiffness_from))
            .filter_map(|from| from.take_if(|id| linear.contains(id)))
            .count();
        if n > 0 {
            report.not_written(
                "stiffness_from (a cracked case written as a linear one)",
                "the cases on its stiffness are written on the model's",
                n,
            );
        }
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
            f.cracking = None;
        }
    }
}

fn materials(m: &mut Model, report: &mut Report) {
    for mat in &mut m.materials {
        if let Some(t) = mat.time.as_mut() {
            let active =
                t.aging == Some(true) || t.creep == Some(true) || t.shrinkage == Some(true);
            if !active {
                mat.time = None;
            } else {
                match t.code.as_deref() {
                    None | Some("ceb-fip-90") | Some("ceb-fip-2010") => {}
                    Some(_) => {
                        report.not_written(
                            "materials[].time.code",
                            "the text supports CEBFIP90 and CEBFIP2010",
                            1,
                        );
                        mat.time = None;
                    }
                }
                if let Some(t) = mat.time.as_mut() {
                    if t.code.is_none() {
                        t.code = Some("ceb-fip-90".to_string());
                    }
                    if t.humidity.is_some_and(|h| (h - 0.5).abs() <= 1e-9) {
                        t.humidity = None;
                    }
                    if t.shrinkage_start.is_some_and(|ts| ts.abs() <= 1e-9) {
                        t.shrinkage_start = None;
                    }
                    if t.cement_s.take().is_some_and(|s| (s - 0.25).abs() > 1e-9) {
                        report.not_written(
                            "materials[].time.cement_s",
                            "the text has no key for cement_s",
                            1,
                        );
                    }
                    if t.shrinkage_coefficient
                        .take()
                        .is_some_and(|sc| (sc - 5.0).abs() > 1e-9)
                    {
                        report.not_written(
                            "materials[].time.shrinkage_coefficient",
                            "the text has no key for shrinkage_coefficient",
                            1,
                        );
                    }
                }
            }
        }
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
        if let Some(nl) = mat.nonlinear.as_mut() {
            if nl.from.take().is_some() {
                report.not_written(
                    "materials[].nonlinear.from",
                    "material curves are written as explicit user points; generator inputs are not written",
                    1,
                );
            }
            if nl.hysteresis != MaterialRule::Concrete && nl.energy_factor.take().is_some() {
                report.not_written(
                    "materials[].nonlinear.energy_factor",
                    "ENERGYDEGFACT applies only to Concrete hysteresis",
                    1,
                );
            }
            if nl.hysteresis == MaterialRule::Pivot {
                let pv = nl.pivot.get_or_insert(MaterialPivot {
                    alpha1: super::super::wall_fibers::DEFAULT_PIVOT_ALPHA,
                    alpha2: super::super::wall_fibers::DEFAULT_PIVOT_ALPHA,
                    beta1: super::super::wall_fibers::DEFAULT_PIVOT_BETA,
                    beta2: super::super::wall_fibers::DEFAULT_PIVOT_BETA,
                    eta: None,
                });
                if pv.eta.is_some_and(|e| e != 0.0) {
                    report.not_written(
                        "materials[].nonlinear.pivot.eta",
                        "OSAB pivot hysteresis only takes eta 0",
                        1,
                    );
                    pv.eta = Some(0.0);
                }
            } else if nl.pivot.take().is_some() {
                report.not_written(
                    "materials[].nonlinear.pivot",
                    "pivot parameters apply only to Pivot hysteresis",
                    1,
                );
            }
            if let Some(lims) = nl.limits.as_mut() {
                let extra: Vec<Id> = lims
                    .keys()
                    .filter(|k| !matches!(k.0.as_str(), "IO" | "LS" | "CP"))
                    .cloned()
                    .collect();
                if !extra.is_empty() {
                    report.not_written(
                        "materials[].nonlinear.limits",
                        "ETABS text only holds IO, LS and CP strain limits",
                        extra.len(),
                    );
                    for k in extra {
                        lims.remove(&k);
                    }
                }
                for sl in lims.values_mut() {
                    if sl.tension.is_some_and(|v| v <= 0.0) {
                        sl.tension = None;
                        report.not_written(
                            "materials[].nonlinear.limits.tension",
                            "ETABS tension strain limits must be positive",
                            1,
                        );
                    }
                    if sl.compression.is_some_and(|v| v >= 0.0) {
                        sl.compression = None;
                        report.not_written(
                            "materials[].nonlinear.limits.compression",
                            "ETABS compression strain limits must be negative in OSAB",
                            1,
                        );
                    }
                }
                lims.retain(|_, sl| sl.tension.is_some() || sl.compression.is_some());
                if lims.is_empty() {
                    nl.limits = None;
                }
            }
            nl.points.sort_by(|a, b| a[0].total_cmp(&b[0]));
            if nl.points.len() < 2 {
                report.not_written(
                    "materials[].nonlinear",
                    "a user material curve needs at least 2 points",
                    1,
                );
                mat.nonlinear = None;
            }
        }
    }
}

fn limit_states(m: &mut Model, report: &mut Report) {
    let extra = m
        .limit_states
        .iter()
        .filter(|ls| !matches!(ls.id.0.as_str(), "IO" | "LS" | "CP"))
        .count();
    if extra > 0 {
        report.not_written(
            "limit_states",
            "ETABS text only holds IO, LS and CP limit states",
            extra,
        );
    }
    let mut used: HashSet<&str> = HashSet::new();
    for mat in &m.materials {
        if let Some(lims) = mat.nonlinear.as_ref().and_then(|nl| nl.limits.as_ref()) {
            for k in lims.keys() {
                used.insert(k.0.as_str());
            }
        }
    }
    for hp in &m.hinge_properties {
        for k in hp.limits.keys() {
            used.insert(k.as_str());
        }
    }
    let unused = m
        .limit_states
        .iter()
        .filter(|ls| {
            matches!(ls.id.0.as_str(), "IO" | "LS" | "CP") && !used.contains(ls.id.0.as_str())
        })
        .count();
    if unused > 0 {
        report.not_written(
            "limit_states (without material or hinge limits)",
            "ETABS text only carries IO, LS and CP through material and hinge limits",
            unused,
        );
    }
    m.limit_states = ["IO", "LS", "CP"]
        .into_iter()
        .filter(|name| used.contains(name))
        .map(|name| osab_solver::model::LimitState {
            id: Id(name.to_string()),
        })
        .collect();
}

/// An angle mirrored about local 2 inside its shape: the text has the plain angle and mirrors its frames
/// (`MIRROR2`), which mirrors the section's stiffness with it, as OSAB's frame mirror does.
/// The frame mirror also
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

/// Frame sections: shapes the text holds (rectangle, circle, I), the rest by their numbers or not written; one
/// section per material (the text gives a section its material, OSAB gives it to the frame).
fn sections(m: &mut Model, given: &mut Given, report: &mut Report) {
    self_weight_as_modifiers(m, report);
    let es_29000_ksi =
        199_947_978.795_957_62 * 1000.0 / m.units.newtons() * m.units.metres().powi(2);
    let non_beam_secs: HashSet<Id> = m
        .frames
        .iter()
        .filter(|f| !m.is_beam(f))
        .map(|f| f.section.clone())
        .collect();
    let mut gone: HashSet<Id> = HashSet::new();
    for s in &mut m.sections {
        if let Some(rf) = s.reinforcement.as_mut() {
            if let Some(e) = rf.e.take() {
                if ((e - es_29000_ksi).abs() / es_29000_ksi) > 1e-4 {
                    report.not_written(
                        "sections[].reinforcement.E",
                        "REBARRATIOUSER has no bar modulus key (uses 29,000 ksi)",
                        1,
                    );
                }
            }
            if rf.area.is_none() || !non_beam_secs.contains(&s.id) {
                if rf.area.is_some() {
                    report.not_written(
                        "sections[].reinforcement",
                        "REBARRATIOUSER applies only to non-beam frame lines",
                        1,
                    );
                }
                s.reinforcement = None;
            }
        }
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
            "reinforcement",
            "notional_size",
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
                notional_size: None,
                reinforcement: None,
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
    // Propagate area_sections[].wall_reinforcement and creep_reinforcement to areas.
    let mut sec_reinf = HashMap::new();
    let mut sec_creep_reinf = HashMap::new();
    let mut sec_mat = HashMap::new();
    for s in &mut m.area_sections {
        sec_mat.insert(s.id.clone(), s.material.clone());
        if let Some(wr) = s.wall_reinforcement.take() {
            sec_reinf.insert(s.id.clone(), wr);
        }
        if let Some(cr) = s.creep_reinforcement.take() {
            sec_creep_reinf.insert(s.id.clone(), cr);
        }
    }
    let es_29000_ksi =
        199_947_978.795_957_62 * 1000.0 / m.units.newtons() * m.units.metres().powi(2);
    for a in &mut m.areas {
        if a.creep_reinforcement.is_none() {
            if let Some(cr) = sec_creep_reinf.get(&a.section) {
                a.creep_reinforcement = Some(cr.clone());
            }
        }
        if let Some(cr) = a.creep_reinforcement.as_mut() {
            if let Some(h) = cr.horizontal.take() {
                if (h - 0.0025).abs() > 1e-9 {
                    report.not_written(
                        "areas[].creep_reinforcement.horizontal",
                        "ETABS writes one wall rebar ratio (vertical); horizontal != 0.0025 is not written",
                        1,
                    );
                }
            }
            if let Some(e) = cr.e.take() {
                if (e - es_29000_ksi).abs() > 1e-3 * es_29000_ksi {
                    report.not_written(
                        "areas[].creep_reinforcement.E",
                        "ETABS wall creep reinforcement uses 29000 ksi steel modulus",
                        1,
                    );
                }
            }
        }
        if a.wall_reinforcement.is_none() {
            if let Some(wr) = sec_reinf.get(&a.section) {
                a.wall_reinforcement = Some(wr.clone());
            }
        }
        let Some(wr) = a.wall_reinforcement.as_mut() else {
            continue;
        };
        if wr.fibers.take().is_some() {
            report.not_written(
                "areas[].wall_reinforcement.fibers",
                "the text has no key for wall fiber counts",
                1,
            );
        }
        if let Some(bars) = wr.bars_out_of_concrete.take() {
            if !bars {
                report.not_written(
                    "areas[].wall_reinforcement.bars_out_of_concrete",
                    "ETABS wall fiber hinge always subtracts rebar area from concrete",
                    1,
                );
            }
        }
        let section_material = sec_mat.get(&a.section).cloned();
        if let (Some(c), Some(sm)) = (&wr.concrete, &section_material) {
            if c != sm {
                report.not_written(
                    "areas[].wall_reinforcement.concrete",
                    "ETABS wall fiber hinge uses the wall section's material",
                    1,
                );
            }
        }
        wr.concrete = section_material;
        let ok = wr.vertical.is_some_and(|v| v > 0.0)
            && wr.steel.as_ref().is_some_and(|s| !s.0.is_empty())
            && wr.concrete.as_ref().is_some_and(|c| !c.0.is_empty());
        if !ok {
            report.not_written(
                "areas[].wall_reinforcement",
                "ETABS uniform wall reinforcement requires vertical ratio, steel material and wall concrete material",
                1,
            );
            a.wall_reinforcement = None;
        }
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
    // Loads named by case: their patterns (the program's mass source names patterns).
    for ms in m.mass_sources_mut() {
        by_patterns(&cases, &mut ms.loads);
    }
    if m.mass_source.as_ref().is_some_and(|ms| {
        ms.elements
            && ms.joint_masses
            && ms.loads.is_empty()
            && ms.lateral_only
            && ms.lump_at_stories
    }) {
        m.mass_source = None;
    }
}

/// Staged cases are written whole or not at all: omit any case with an area section change or an
/// unknown stage field so its combinations are pruned with it.
fn staged_cases(m: &mut Model, report: &mut Report) {
    let frame_sections: HashSet<Id> = m.sections.iter().map(|s| s.id.clone()).collect();
    let area_sections: HashSet<Id> = m.area_sections.iter().map(|s| s.id.clone()).collect();
    let materials: HashMap<Id, Id> = m
        .frames
        .iter()
        .filter(|f| !f.section.0.is_empty())
        .map(|f| (f.id.clone(), f.material.clone()))
        .collect();
    // The text gives a section its material: the one of the frames on it, or of the frames a stage changes to it.
    let mut section_material: HashMap<Id, Id> = m
        .frames
        .iter()
        .filter(|f| !f.section.0.is_empty())
        .map(|f| (f.section.clone(), f.material.clone()))
        .collect();
    let mut dropped_area = 0usize;
    let mut dropped_unknown = 0usize;
    let mut dropped_material = 0usize;
    let mut cases = std::mem::take(&mut m.load_cases);
    cases.retain(|c| {
        let Some(stages) = c.nonlinear.as_ref().and_then(|n| n.stages.as_ref()) else {
            return true;
        };
        let has_unknown = stages.iter().any(|st| {
            !st.other.is_empty()
                || st.add.iter().any(|a| !a.other.is_empty())
                || st.remove.iter().any(|r| !r.other.is_empty())
                || st.change.iter().any(|ch| !ch.other.is_empty())
                || st.loads.iter().any(|l| !l.other.is_empty())
        });
        if has_unknown {
            dropped_unknown += 1;
            return false;
        }
        let has_area_change = stages.iter().any(|st| {
            st.change.iter().any(|ch| {
                crate::core::stages::group_by_name(m, &ch.group)
                    .is_some_and(|g| !g.areas.is_empty())
                    || area_sections.contains(&ch.section)
                    || !frame_sections.contains(&ch.section)
            })
        });
        if has_area_change {
            dropped_area += 1;
            return false;
        }
        let mut with_case = section_material.clone();
        for ch in stages.iter().flat_map(|st| &st.change) {
            if let Some(g) = crate::core::stages::group_by_name(m, &ch.group) {
                for mat in g.frames.iter().filter_map(|f| materials.get(f)) {
                    if with_case
                        .entry(ch.section.clone())
                        .or_insert_with(|| mat.clone())
                        != mat
                    {
                        dropped_material += 1;
                        return false;
                    }
                }
            }
        }
        section_material = with_case;
        true
    });
    m.load_cases = cases;
    if dropped_material > 0 {
        report.not_written(
            "load_cases[].nonlinear.stages[].change (material)",
            "the text gives a section its material: a stage changes frames to a section that is written with another material: case and its combinations not written",
            dropped_material,
        );
    }
    if dropped_unknown > 0 {
        report.not_written(
            "load_cases[].nonlinear.stages (unknown field)",
            "ETABS text export does not know a field on this stage: case and its combinations not written",
            dropped_unknown,
        );
    }
    if dropped_area > 0 {
        report.not_written(
            "load_cases[].nonlinear.stages[].change (area)",
            "ETABS text export has no spelling for an area section change: case and its combinations not written",
            dropped_area,
        );
    }
}

/// Combinations of cases or combinations not written are not written either.
fn combinations(m: &mut Model, report: &mut Report) {
    let cases: HashSet<Id> = m
        .load_cases
        .iter()
        .map(|c| c.id.clone())
        .chain(m.spectrum_cases.iter().map(|c| c.id.clone()))
        .chain(m.history_cases.iter().map(|c| c.id.clone()))
        .collect();
    loop {
        let combos: HashSet<Id> = m
            .load_combinations
            .iter()
            .filter(|c| c.kind != osab_solver::model::ComboType::Mean)
            .map(|c| c.id.clone())
            .collect();
        let n = m.load_combinations.len();
        m.load_combinations.retain(|c| {
            c.kind == osab_solver::model::ComboType::Mean
                || c.items.iter().all(|it| match (&it.case, &it.combo) {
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

/// A second frame on the same joints is not written: the format keeps one of two identical lines on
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

/// Groups keep the members the export writes (joints, frames, links and areas of the prepared model);
/// a group's colour is not written. The program has its own group of every object named All (any case) and drops
/// a text's: a group of that name that holds every object is not
/// written, any other one gets another name, in the stages too.
fn groups(m: &mut Model, report: &mut Report) {
    let named: Vec<Id> = (m.groups.iter().map(|g| &g.id))
        .filter(|id| id.0.eq_ignore_ascii_case("all"))
        .cloned()
        .collect();
    for id in named {
        let k = m.groups.iter().position(|g| g.id == id).unwrap();
        if is_all_objects_group(m, &m.groups[k]) {
            m.groups.remove(k);
            rename_group_in_stages(m, &id, &Id::from("All"));
            report.not_written(
                "groups (named All)",
                "the group of every object that the program that reads this text makes itself",
                1,
            );
        } else {
            let name = name_for_listed_all(m);
            report.note(format!(
                "group {id} is written as \"{name}\": in the text, All is the group of every object"
            ));
            rename_group_in_stages(m, &id, &name);
            m.groups[k].id = name;
        }
    }
    let nodes: HashSet<Id> = m.nodes.iter().map(|n| n.id.clone()).collect();
    let frames: HashSet<Id> = m.frames.iter().map(|f| f.id.clone()).collect();
    let areas: HashSet<Id> = m.areas.iter().map(|a| a.id.clone()).collect();
    let links: HashSet<Id> = m.links.iter().map(|l| l.id.clone()).collect();
    let mut colours = 0;
    for g in &mut m.groups {
        g.nodes.retain(|id| nodes.contains(id));
        g.frames.retain(|id| frames.contains(id));
        g.areas.retain(|id| areas.contains(id));
        g.links.retain(|id| links.contains(id));
        colours += usize::from(g.color.take().is_some());
    }
    if colours > 0 {
        report.not_written("groups[].color", &reason(""), colours);
    }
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
        m.load_cases
            .iter()
            .filter_map(|c| c.nonlinear.as_ref()?.control.as_ref()?.joint.clone()),
    );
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
    let lines_of = |obj: &Value, dir: &str| -> Vec<Value> {
        obj.get(dir)
            .and_then(Value::as_array)
            .map(|a| a.iter().map(line).collect())
            .unwrap_or_default()
    };
    let systems: Vec<Value> = g
        .get("systems")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .map(|s| {
                    let mut out = json!({
                        "name": s.get("name").and_then(Value::as_str).unwrap_or("G2"),
                        "x": lines_of(s, "x"),
                        "y": lines_of(s, "y"),
                    });
                    for k in ["x0", "y0", "rotation"] {
                        if let Some(v) = s.get(k).and_then(Value::as_f64).filter(|v| *v != 0.0) {
                            out[k] = json!(v);
                        }
                    }
                    for k in ["bottom", "top"] {
                        if let Some(v) = s.get(k).and_then(Value::as_str) {
                            out[k] = json!(v);
                        }
                    }
                    if let Some(gen) = s.get("general").and_then(Value::as_array) {
                        if !gen.is_empty() {
                            out["general"] = json!(gen);
                        }
                    }
                    out
                })
                .collect()
        })
        .unwrap_or_default();
    let (mut x, mut y) = (lines_of(&g, "x"), lines_of(&g, "y"));
    if systems.is_empty() {
        if x.is_empty() {
            x.push(json!({ "label": "A", "coord": x0, "bubble": "end" }));
        }
        if y.is_empty() {
            y.push(json!({ "label": "1", "coord": y0, "bubble": "start" }));
        }
    }
    let stories: Vec<Value> = m
        .stories
        .iter()
        .map(|s| json!({ "label": s.id.0, "z": s.z }))
        .collect();
    // Always a bubble size (the program's default 1.25 m when the model gives none): without one, the program
    // opens nothing of a file in which an area has a diaphragm.
    let bubble = g
        .get("bubble")
        .and_then(Value::as_f64)
        .unwrap_or(1.25 / m.units.metres());
    let mut grid = json!({ "x": x, "y": y, "stories": stories, "bubble": bubble });
    if let Some(name) = g.get("name").and_then(Value::as_str) {
        grid["name"] = json!(name);
    } else if systems.is_empty() {
        grid["name"] = json!("G1");
    }
    if !systems.is_empty() {
        grid["systems"] = json!(systems);
    }
    if let Some(gen) = g.get("general").and_then(Value::as_array) {
        if !gen.is_empty() {
            grid["general"] = json!(gen);
        }
    }
    if let Some(planes) = g.get("planes").and_then(Value::as_array) {
        if !planes.is_empty() {
            grid["planes"] = json!(planes);
        }
    }
    m.gui = Some(json!({ "grid": grid }));
}

/// Lower library fiber-wall hinges (rules and even/listed definitions) into explicit listed
/// `FiberPM3` properties (one per generated entry and width) and strip capacity-only hinges.
fn prepare_library_hinges(m: &mut Model, report: &mut Report) {
    use osab_solver::model::hinges::shortest_f64;
    use osab_solver::model::{
        AreaHinge, FiberWallLayout, HingeBehaviour, HingeDirection, HingeKind, HingeProperty,
        ListedWallFiber, ResolvedFiberWall,
    };

    // 1. Keep data-only V2 horizontal wall reinforcement entries assigned to walls (F2),
    //    and strip all other capacity-only entries (acceptance checks, not ETABS deformation hinges).
    let is_data_only_horz = |p: &HingeProperty| -> bool {
        p.behaviour == HingeBehaviour::Capacity
            && p.effective_kind().is_single()
            && p.direction == HingeDirection::V2
            && p.capacity.is_none()
            && p.horizontal.is_some()
    };
    let horz_ratio_by_id: HashMap<Id, f64> = m
        .hinge_properties
        .iter()
        .filter(|p| is_data_only_horz(p))
        .filter_map(|p| p.horizontal.map(|h| (p.id.clone(), h)))
        .collect();
    let mut area_horz: HashMap<usize, f64> = HashMap::new();
    let mut assigned_horz_ids: HashSet<Id> = HashSet::new();
    for (ai, a) in m.areas.iter().enumerate() {
        let Some(section) = m.area_section(&a.section) else {
            continue;
        };
        for h in m.effective_area_hinges(a, section) {
            if let Some(&ratio) = horz_ratio_by_id.get(&h.property) {
                area_horz.entry(ai).or_insert(ratio);
                assigned_horz_ids.insert(h.property.clone());
            }
        }
    }

    let mut cap_ids: HashSet<Id> = HashSet::new();
    let mut stripped_cap_count = 0usize;
    for p in &m.hinge_properties {
        if p.behaviour == HingeBehaviour::Capacity {
            cap_ids.insert(p.id.clone());
            if !assigned_horz_ids.contains(&p.id) {
                stripped_cap_count += 1;
            }
        }
    }
    for r in &m.hinge_rules {
        if r.behaviour == HingeBehaviour::Capacity {
            cap_ids.insert(r.id.clone());
            stripped_cap_count += 1;
        }
    }
    if stripped_cap_count > 0 {
        report.not_written(
            "hinge_properties (capacity-only)",
            "capacity-only hinges are OSAB acceptance checks and are not written to ETABS text",
            stripped_cap_count,
        );
    }
    if !cap_ids.is_empty() {
        m.hinge_properties.retain(|p| !cap_ids.contains(&p.id));
        m.hinge_rules.retain(|r| !cap_ids.contains(&r.id));
        for f in &mut m.frames {
            f.hinges.retain(|h| !cap_ids.contains(&h.property));
        }
        for a in &mut m.areas {
            a.hinges.retain(|h| !cap_ids.contains(&h.property));
        }
        for s in &mut m.area_sections {
            s.hinges.retain(|h| !cap_ids.contains(&h.property));
        }
    }

    // 2. Resolve library fiber-wall assignments on areas and area sections.
    let at = pos(m);
    let panel_width_of = |a: &osab_solver::model::Area| -> Option<f64> {
        if a.nodes.len() < 4 {
            return None;
        }
        let pts: Vec<Vec3> = a
            .nodes
            .iter()
            .filter_map(|id| at.get(id).copied())
            .collect();
        if pts.len() < 4 {
            return None;
        }
        let axis = area_axes(&pts, 0.0)[0];
        let centre = scale(add(pts[0], pts[2]), 0.5);
        let w = dot(sub(pts[0], centre), axis).abs() * 2.0;
        (w > 0.0 && w.is_finite()).then_some(w)
    };

    // Plan exported listed properties for each (entry_id, width) from Even definitions/rules.
    let mut even_keys: HashMap<(String, i64), (String, f64, Vec<ListedWallFiber>)> = HashMap::new();
    let mut even_key_order: Vec<(String, i64)> = Vec::new();
    let mut even_entry_widths: HashMap<String, Vec<i64>> = HashMap::new();
    enum AreaFiberTarget {
        Listed(Id),
        Even((String, i64)),
    }
    let mut area_assignments: Vec<(usize, AreaFiberTarget)> = Vec::new();
    let mut used_ids: HashSet<String> = m.hinge_properties.iter().map(|p| p.id.0.clone()).collect();

    for (ai, a) in m.areas.iter().enumerate() {
        let Some(section) = m.area_section(&a.section) else {
            continue;
        };
        let eff = m.effective_area_hinges(a, section);
        let Some(h) = eff.iter().find(|h| {
            m.hinge_entry(&h.property)
                .is_some_and(|e| e.kind() == HingeKind::FiberWall && !e.is_capacity())
        }) else {
            continue;
        };
        let Some(entry) = m.hinge_entry(&h.property) else {
            continue;
        };
        let Ok(resolved) = m.resolve_fiber_wall_entry(entry, section) else {
            continue;
        };
        match resolved {
            ResolvedFiberWall::Listed { .. } => {
                area_assignments.push((ai, AreaFiberTarget::Listed(h.property.clone())));
            }
            ResolvedFiberWall::Even { thickness, .. } => {
                let Some(w) = panel_width_of(a) else {
                    continue;
                };
                let Ok(fsec) = m.fiber_section_from_resolved(&resolved) else {
                    continue;
                };
                let w_key = (w * 1e6).round() as i64;
                let key = (h.property.0.clone(), w_key);
                if !even_keys.contains_key(&key) {
                    let fibers: Vec<ListedWallFiber> = fsec
                        .fibers(w, thickness)
                        .map(|f| ListedWallFiber {
                            x: f.x,
                            area: f.area,
                            material: f.material.id.clone(),
                        })
                        .collect();
                    even_keys.insert(key.clone(), (h.property.0.clone(), w, fibers));
                    even_key_order.push(key.clone());
                    let widths = even_entry_widths.entry(h.property.0.clone()).or_default();
                    if !widths.contains(&w_key) {
                        widths.push(w_key);
                    }
                }
                area_assignments.push((ai, AreaFiberTarget::Even(key)));
            }
        }
    }

    // Remove Even FiberWall properties from hinge_properties (they are replaced by Listed ones).
    let mut dropped_unassigned_even = 0usize;
    m.hinge_properties.retain(|p| {
        if p.effective_kind() == HingeKind::FiberWall
            && p.layout.unwrap_or_default() == FiberWallLayout::Even
        {
            if !even_entry_widths.contains_key(&p.id.0) {
                dropped_unassigned_even += 1;
            }
            used_ids.remove(&p.id.0);
            return false;
        }
        true
    });
    if dropped_unassigned_even > 0 {
        report.not_written(
            "hinge_properties (unassigned even fiber-wall)",
            "ETABS FiberPM3 requires explicit fiber areas and positions from a wall panel's width",
            dropped_unassigned_even,
        );
    }

    // Assign export property names for each (entry_id, w_key) and emit Listed HingeProperty entries.
    let mut key_to_id: HashMap<(String, i64), Id> = HashMap::new();
    for key in even_key_order {
        let (base, w, fibers) = even_keys.remove(&key).expect("even key");
        let multi = even_entry_widths.get(&base).is_some_and(|ws| ws.len() > 1);
        let prop_id = if !multi && !used_ids.contains(&base) {
            base.clone()
        } else {
            let mut idx = 1usize;
            loop {
                let cand = format!("{base}_w{idx}");
                if !used_ids.contains(&cand) {
                    break cand;
                }
                idx += 1;
            }
        };
        used_ids.insert(prop_id.clone());
        m.hinge_properties.push(HingeProperty {
            id: Id(prop_id.clone()),
            kind: Some(HingeKind::FiberWall),
            behaviour: HingeBehaviour::Backbone,
            layout: Some(FiberWallLayout::Listed),
            width: Some(w),
            fibers,
            ..HingeProperty::default()
        });
        key_to_id.insert(key, Id(prop_id));
    }

    // Apply lowered FiberWall assignments to areas and clear area_sections[].hinges.
    for s in &mut m.area_sections {
        s.hinges.clear();
    }
    for (ai, target) in area_assignments {
        let prop_id = match target {
            AreaFiberTarget::Listed(id) => id,
            AreaFiberTarget::Even(k) => key_to_id.get(&k).cloned().expect("key_to_id"),
        };
        m.areas[ai].hinges = vec![AreaHinge {
            property: prop_id,
            at: None,
        }];
    }

    // Re-attach canonical data-only V2 horizontal wall reinforcement entries (F2) for export & round-trip.
    if !area_horz.is_empty() {
        let mut horz_order: Vec<(usize, f64)> = area_horz.into_iter().collect();
        horz_order.sort_by_key(|(ai, _)| *ai);
        let mut horz_props: HashMap<u64, Id> = HashMap::new();
        for (ai, h) in horz_order {
            let prop_id = horz_props
                .entry(h.to_bits())
                .or_insert_with(|| {
                    let base = format!("WALL-V2-HORZ-{}", shortest_f64(h));
                    let mut cand = base.clone();
                    let mut k = 2usize;
                    while !used_ids.insert(cand.clone()) {
                        cand = format!("{base}-{k}");
                        k += 1;
                    }
                    let id = Id(cand);
                    m.hinge_properties.push(HingeProperty {
                        id: id.clone(),
                        kind: Some(HingeKind::Single),
                        behaviour: HingeBehaviour::Capacity,
                        direction: HingeDirection::V2,
                        has_direction: true,
                        horizontal: Some(h),
                        capacity: None,
                        ..HingeProperty::default()
                    });
                    id
                })
                .clone();
            m.areas[ai].hinges.push(AreaHinge {
                property: prop_id,
                at: None,
            });
        }
    }

    // 3. Lower or keep FiberFrame definitions and rules.
    use osab_solver::model::hinges::{
        FiberFrameBars, FiberFrameSection, ListedFrameFiber, RuleSource, RuleValue,
    };

    // Lower rectangular FiberFrame HingeProperties to listed fibers so exact fibers round-trip.
    let rect_ff_lowered: Vec<(usize, Vec<ListedFrameFiber>)> = m
        .hinge_properties
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            if p.effective_kind() != HingeKind::FiberFrame {
                return None;
            }
            p.section.as_ref()?.rectangle.as_ref()?;
            let entry = osab_solver::model::hinges::HingeEntry::Property(p);
            let resolved = m.resolve_fiber_frame_entry(entry, None).ok()?;
            let fibers = resolved
                .fibers
                .into_iter()
                .map(|f| ListedFrameFiber {
                    y: f.y,
                    z: f.z,
                    area: f.area,
                    material: f.material,
                })
                .collect();
            Some((i, fibers))
        })
        .collect();
    for (i, fibers) in rect_ff_lowered {
        m.hinge_properties[i].section = Some(FiberFrameSection {
            rectangle: None,
            fibers,
        });
    }

    // Track concrete section bar layouts already claimed by kept FROMSECTION "Yes" FiberFrame rules.
    let mut section_bars: HashMap<Id, (Id, f64, FiberFrameBars)> = HashMap::new();
    let mut kept_ff_rules: Vec<osab_solver::model::HingeRule> = Vec::new();
    let mut ff_rule_reassignments: Vec<(usize, usize, Id)> = Vec::new();
    let mut new_ff_props: Vec<HingeProperty> = Vec::new();
    let mut unassigned_ff_rules = 0usize;
    let mut other_rules = 0usize;

    let rules_snapshot = m.hinge_rules.clone();
    for r in rules_snapshot {
        if r.kind == HingeKind::FiberWall {
            continue;
        }
        if r.kind != HingeKind::FiberFrame {
            other_rules += 1;
            continue;
        }
        let Some(lp) = r.length.filter(|&v| v > 0.0 && v.is_finite()) else {
            other_rules += 1;
            continue;
        };
        let Some(sec_rule) = r.section.as_ref() else {
            other_rules += 1;
            continue;
        };
        // Listed FiberFrame rule -> lower directly to a listed FiberFrame HingeProperty.
        if !sec_rule.fibers.is_empty() && sec_rule.rectangle.is_none() {
            new_ff_props.push(HingeProperty {
                id: r.id.clone(),
                kind: Some(HingeKind::FiberFrame),
                behaviour: HingeBehaviour::Backbone,
                actions: vec![
                    osab_solver::model::HingeDirection::P,
                    osab_solver::model::HingeDirection::M2,
                    osab_solver::model::HingeDirection::M3,
                ],
                length: Some(lp),
                section: Some(FiberFrameSection {
                    rectangle: None,
                    fibers: sec_rule.fibers.clone(),
                }),
                ..HingeProperty::default()
            });
            continue;
        }

        // Rectangular FiberFrame rule: find all frames referencing it.
        let assigned_frames: Vec<(usize, usize)> = m
            .frames
            .iter()
            .enumerate()
            .flat_map(|(fi, f)| {
                f.hinges
                    .iter()
                    .enumerate()
                    .filter(|(_, h)| h.property == r.id)
                    .map(move |(hi, _)| (fi, hi))
            })
            .collect();
        if assigned_frames.is_empty() {
            unassigned_ff_rules += 1;
            continue;
        }

        // Check whether this rule can be kept as FROMSECTION "Yes" + CONCRETESECTION.
        let can_keep_from_section = (|| -> Option<(Id, f64, FiberFrameBars, Vec<Id>)> {
            let rect = sec_rule.rectangle.as_ref()?;
            if rect.fibers.is_some() || rect.bars_out_of_concrete == Some(false) {
                return None;
            }
            let steel = match rect.steel.as_ref()? {
                RuleValue::Typed(id) => id.clone(),
                RuleValue::From(_) => return None,
            };
            let cover = rect.cover?;
            let bars = rect.bars?;
            let d_bar = (4.0 * bars.area / std::f64::consts::PI).sqrt();
            if cover - 0.5 * d_bar <= 0.0 {
                return None;
            }
            let mut secs = Vec::new();
            for &(fi, _) in &assigned_frames {
                let f = &m.frames[fi];
                let s = m.sections.iter().find(|s| s.id == f.section)?;
                let obj = s.shape.as_ref()?.as_object()?;
                if obj.get("type")?.as_str()? != "rectangle" {
                    return None;
                }
                let sb = obj.get("width")?.as_f64()?;
                let sh = obj.get("depth")?.as_f64()?;
                if let Some(RuleValue::Typed(b)) = &rect.b {
                    if (b - sb).abs() > 1e-6 * sb.max(1.0) {
                        return None;
                    }
                }
                if let Some(RuleValue::Typed(h)) = &rect.h {
                    if (h - sh).abs() > 1e-6 * sh.max(1.0) {
                        return None;
                    }
                }
                if let Some(RuleValue::Typed(c)) = &rect.concrete {
                    if c != &f.material {
                        return None;
                    }
                }
                if let Some((prev_steel, prev_cov, prev_bars)) = section_bars.get(&f.section) {
                    if prev_steel != &steel
                        || (prev_cov - cover).abs() > 1e-6 * prev_cov.max(1.0)
                        || prev_bars.count != bars.count
                        || (prev_bars.area - bars.area).abs() > 1e-6 * prev_bars.area.max(1e-9)
                    {
                        return None;
                    }
                }
                if !secs.contains(&f.section) {
                    secs.push(f.section.clone());
                }
            }
            Some((steel, cover, bars, secs))
        })();

        if let Some((steel, cover, bars, secs)) = can_keep_from_section {
            for sid in secs {
                section_bars.insert(sid, (steel.clone(), cover, bars));
            }
            let mut kept = r.clone();
            if let Some(rect) = kept.section.as_mut().and_then(|s| s.rectangle.as_mut()) {
                rect.b = Some(RuleValue::From(RuleSource {
                    from: "section".into(),
                }));
                rect.h = Some(RuleValue::From(RuleSource {
                    from: "section".into(),
                }));
                rect.concrete = Some(RuleValue::From(RuleSource {
                    from: "section".into(),
                }));
                rect.bars_out_of_concrete = Some(true);
            }
            kept_ff_rules.push(kept);
            continue;
        }

        // Otherwise lower each assigned frame to a listed FiberFrame property.
        let mut by_sec: Vec<(Id, Id)> = Vec::new();
        for &(fi, hi) in &assigned_frames {
            let f = &m.frames[fi];
            if let Some((_, pid)) = by_sec.iter().find(|(sid, _)| sid == &f.section) {
                ff_rule_reassignments.push((fi, hi, pid.clone()));
                continue;
            }
            let entry = osab_solver::model::hinges::HingeEntry::Rule(&r);
            let Ok(resolved) = m.resolve_fiber_frame_entry(entry, Some(f)) else {
                continue;
            };
            let prop_id = if by_sec.is_empty() && !used_ids.contains(&r.id.0) {
                r.id.0.clone()
            } else {
                let mut idx = 1usize;
                loop {
                    let cand = format!("{}_s{idx}", r.id.0);
                    if !used_ids.contains(&cand) {
                        break cand;
                    }
                    idx += 1;
                }
            };
            used_ids.insert(prop_id.clone());
            let fibers = resolved
                .fibers
                .into_iter()
                .map(|rf| ListedFrameFiber {
                    y: rf.y,
                    z: rf.z,
                    area: rf.area,
                    material: rf.material,
                })
                .collect();
            new_ff_props.push(HingeProperty {
                id: Id(prop_id.clone()),
                kind: Some(HingeKind::FiberFrame),
                behaviour: HingeBehaviour::Backbone,
                actions: vec![
                    osab_solver::model::HingeDirection::P,
                    osab_solver::model::HingeDirection::M2,
                    osab_solver::model::HingeDirection::M3,
                ],
                length: Some(resolved.length),
                section: Some(FiberFrameSection {
                    rectangle: None,
                    fibers,
                }),
                ..HingeProperty::default()
            });
            by_sec.push((f.section.clone(), Id(prop_id.clone())));
            ff_rule_reassignments.push((fi, hi, Id(prop_id)));
        }
    }

    m.hinge_properties.extend(new_ff_props);
    for (fi, hi, pid) in ff_rule_reassignments {
        m.frames[fi].hinges[hi].property = pid;
    }
    if unassigned_ff_rules > 0 {
        report.not_written(
            "hinge_rules (unassigned fiber-frame)",
            "a from-section fiber-frame hinge rule needs an assigned frame to write section bars",
            unassigned_ff_rules,
        );
    }
    if other_rules > 0 {
        report.not_written(
            "hinge_rules",
            "only fiber-wall and fiber-frame hinge rules are written to ETABS text",
            other_rules,
        );
    }
    m.hinge_rules = kept_ff_rules;
}

#[cfg(test)]
mod tests {
    use super::materials;
    use crate::Report;
    use osab_solver::Model;

    fn timed_material(cement_s: f64, shrinkage_coefficient: f64) -> Model {
        let json = format!(
            r#"{{
                "version": 5,
                "nodes": [],
                "materials": [{{
                    "id": "C40",
                    "type": "concrete",
                    "E": 30e9,
                    "fc": 40e6,
                    "time": {{
                        "code": "ceb-fip-90",
                        "aging": true,
                        "creep": true,
                        "shrinkage": true,
                        "cement_s": {cement_s},
                        "shrinkage_coefficient": {shrinkage_coefficient}
                    }}
                }}],
                "sections": [],
                "frames": [],
                "load_patterns": [],
                "load_cases": []
            }}"#
        );
        serde_json::from_str(&json).expect("valid test model json")
    }

    #[test]
    fn cement_s_and_shrinkage_coefficient_reported_only_when_non_default() {
        let mut default_model = timed_material(0.25, 5.0);
        let mut default_report = Report::default();
        materials(&mut default_model, &mut default_report);
        assert!(
            !default_report
                .not_written
                .iter()
                .any(|r| r.what == "materials[].time.cement_s"
                    || r.what == "materials[].time.shrinkage_coefficient"),
            "default cement_s and shrinkage_coefficient should not be reported: {:?}",
            default_report.not_written
        );
        let t = default_model.materials[0].time.as_ref().unwrap();
        assert!(t.cement_s.is_none() && t.shrinkage_coefficient.is_none());

        let mut custom_model = timed_material(0.20, 8.0);
        let mut custom_report = Report::default();
        materials(&mut custom_model, &mut custom_report);
        assert!(
            custom_report
                .not_written
                .iter()
                .any(|r| r.what == "materials[].time.cement_s" && r.count == 1),
            "non-default cement_s should be reported: {:?}",
            custom_report.not_written
        );
        assert!(
            custom_report
                .not_written
                .iter()
                .any(|r| r.what == "materials[].time.shrinkage_coefficient" && r.count == 1),
            "non-default shrinkage_coefficient should be reported: {:?}",
            custom_report.not_written
        );
        let t = custom_model.materials[0].time.as_ref().unwrap();
        assert!(t.cement_s.is_none() && t.shrinkage_coefficient.is_none());
    }
}
