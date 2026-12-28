//! Load patterns and loads, analysis options and the mass source, load cases and combinations, the log.

use std::collections::HashMap;

use osab_solver::model::{
    Accel as Direction, AutoLoad, ComboType, ControlKind, Dimension, FloorMesh, FrameLoad,
    Geometry, JointDof, LoadCase, LoadDir, LoadOn, LoadPattern, MeshSetting, ModalType,
    NonlinearCase, PDeltaMethod, PatternType, WindPoint,
};
use osab_solver::seismic::{PeriodKind, SeismicDir, SeismicDirection};
use osab_solver::spectrum::{
    Accel, DirectionalCombination, ModalCombination, SiteClass, SpectrumFunction,
};
use osab_solver::wind::{ExposureFrom, Face, WindCode};
use osab_solver::{Id, Model};

use super::super::loads::{ASCE722_CASES, CT_TYPES, KDS_CT_TYPES};
use super::objects::Placed;
use super::{number, text, word, Out};
use crate::core::stages::is_all_objects_group;
use crate::report::Warning;
use crate::text::format_number;
use crate::text::keyword::Token;

fn pattern_type(t: PatternType) -> &'static str {
    match t {
        PatternType::Dead => "Dead",
        PatternType::SuperDead => "Super Dead",
        PatternType::Live => "Live",
        PatternType::ReducibleLive => "Reducible Live",
        PatternType::RoofLive => "Roof Live",
        PatternType::Snow => "Snow",
        PatternType::Seismic => "Seismic",
        PatternType::Wind => "Wind",
        PatternType::Temperature => "Temperature",
        PatternType::Notional => "Notional",
        _ => "Other",
    }
}

/// The direction word and the sign a value is written with (global Z as gravity, negated).
fn direction(d: LoadDir) -> (&'static str, f64) {
    match d {
        LoadDir::X => ("X", 1.0),
        LoadDir::Y => ("Y", 1.0),
        _ => ("GRAV", -1.0),
    }
}

/// The name of the table spectrum function written for an ASCE 7-22 Method 1 pattern: `<pattern>_RS`, or with a
/// number after it when the model has a spectrum function of that name.
fn lateral_function(m: &osab_solver::Model, p: &LoadPattern) -> String {
    let base = format!("{}_RS", p.id.0);
    let mut name = base.clone();
    let mut k = 1;
    while m.spectrum_functions.iter().any(|f| f.id.0 == name)
        || m.time_functions.iter().any(|f| f.id.0 == name)
    {
        k += 1;
        name = format!("{base}_{k}");
    }
    name
}

/// A spectrum function: a table (`SPECTYPE "USER"`, `TIMEVAL "t v t v ..."`), ASCE 7-16 (`SPECTYPE "ASCE716" SS
/// S1 TL SITECLASS`, the site class unquoted as the program writes it), ASCE 7-22 (`SPECTYPE "ASCE722" DIRECTION
/// "Horizontal" SPECTRUMTYPE "1" SDS SD1 TL SITECLASS`, type "2" with SMS SM1) or KDS 41 17 00:2022 (`SPECTYPE
/// "KOREAN KDS 41 17 00 : 2022" ZONE S SWAVE SITECLASS TL`, S always written: the program follows it).
fn spectrum_function(out: &mut Out, f: &SpectrumFunction) {
    let n = out.quoted(&f.id.0);
    let mut r = vec![
        n.clone(),
        word("FUNCTYPE"),
        text("SPECTRUM"),
        word("DAMPRATIO"),
        number(f.damping),
        word("SPECTYPE"),
    ];
    if let Some(a) = &f.asce7_16 {
        let class = match a.site_class {
            SiteClass::A => "A",
            SiteClass::B => "B",
            SiteClass::C => "C",
            SiteClass::D => "D",
            SiteClass::E => "E",
            SiteClass::F => "F",
        };
        r.extend([
            text("ASCE716"),
            word("SS"),
            number(a.ss),
            word("S1"),
            number(a.s1),
            word("TL"),
            number(a.tl),
            word("SITECLASS"),
            word(class),
        ]);
        out.record("FUNCTION", r);
        return;
    }
    if let Some(a) = &f.asce7_22 {
        let (short, one) = a.short_and_one();
        let (ks, k1) = if a.is_mce() {
            ("SMS", "SM1")
        } else {
            ("SDS", "SD1")
        };
        r.extend([
            text("ASCE722"),
            word("DIRECTION"),
            text("Horizontal"),
            word("SPECTRUMTYPE"),
            text(if a.is_mce() { "2" } else { "1" }),
            word(ks),
            number(short),
            word(k1),
            number(one),
            word("TL"),
            number(a.tl),
            word("SITECLASS"),
            word(a.site_class.as_deref().unwrap_or("D")),
        ]);
        out.record("FUNCTION", r);
        return;
    }
    if let Some(k) = &f.kds41_17_00 {
        if let (Some(s), Some(site)) = (k.ground(), &k.site) {
            // The zone is a label there (the program follows S): S of zone I or II is written with its zone.
            let zone = zone_of(s).unwrap_or("USER");
            r.extend([
                text("KOREAN KDS 41 17 00 : 2022"),
                word("ZONE"),
                word(zone),
                word("S"),
                number(s),
                word("SWAVE"),
                word(if k.deep_stiff_site { "YES" } else { "NO" }),
                word("SITECLASS"),
                word(site),
                word("TL"),
                number(k.tl),
            ]);
            out.record("FUNCTION", r);
            return;
        }
    }
    r.push(text("USER"));
    out.record("FUNCTION", r);
    let values: Vec<String> = f
        .table()
        .iter()
        .flat_map(|q| [format_number(q[0]), format_number(q[1])])
        .collect();
    out.record(
        "FUNCTION",
        vec![n, word("TIMEVAL"), text(&values.join("  "))],
    );
}

/// The KDS seismic zone whose S this is (I 0.22, II 0.14).
pub(crate) fn zone_of(s: f64) -> Option<&'static str> {
    ["I", "II"]
        .into_iter()
        .find(|z| osab_solver::seismic::kds_zone_s(z) == Some(s))
}

pub(super) fn loads(out: &mut Out) {
    let model = out.m;
    let placed_objects = out.placed.take().expect("objects placed");
    functions(out, model);
    load_patterns(out, model);
    lateral(out);
    point_loads(out, model, &placed_objects);
    frame_loads(out, model, &placed_objects);
    shell_load_sets(out, model);
    shell_loads(out, model, &placed_objects);
    out.placed = Some(placed_objects);
}

/// Write model spectrum functions and tabulate the design spectrum of each ASCE 7-22 Method 1 pattern.
fn functions(out: &mut Out, model: &Model) {
    // The design spectra of ASCE 7-22 Method 1 patterns, as table spectrum functions named after the pattern.
    let spectra: Vec<(&LoadPattern, String)> = model
        .load_patterns
        .iter()
        .filter(|pattern| {
            pattern
                .seismic_spectrum
                .as_ref()
                .is_some_and(|seismic| seismic.method == 1)
        })
        .map(|pattern| (pattern, lateral_function(model, pattern)))
        .collect();
    if !spectra.is_empty()
        || !model.spectrum_functions.is_empty()
        || !model.time_functions.is_empty()
    {
        out.section("FUNCTIONS");
        for function in &model.spectrum_functions {
            spectrum_function(out, function);
        }
        out.report
            .count("spectrum functions", model.spectrum_functions.len());
        for (pattern, name) in &spectra {
            let label = out.quoted(name);
            out.record(
                "FUNCTION",
                vec![
                    label.clone(),
                    word("FUNCTYPE"),
                    text("SPECTRUM"),
                    word("DAMPRATIO"),
                    number(0.05),
                    word("SPECTYPE"),
                    text("USER"),
                ],
            );
            let points = &pattern
                .seismic_spectrum
                .as_ref()
                .expect("a spectrum")
                .spectrum;
            let values: Vec<String> = points
                .iter()
                .flat_map(|point| [format_number(point[0]), format_number(point[1])])
                .collect();
            out.record(
                "FUNCTION",
                vec![label, word("TIMEVAL"), text(&values.join("  "))],
            );
        }
        super::time::functions(out);
    }
}

/// Define the load patterns before the later sections refer to them by name.
fn load_patterns(out: &mut Out, model: &Model) {
    out.section("LOAD PATTERNS");
    for pattern in &model.load_patterns {
        let name = out.quoted(&pattern.id.0);
        let mut record = vec![
            name,
            word("TYPE"),
            text(pattern_type(pattern.kind)),
            word("SELFWEIGHT"),
            number(pattern.self_weight),
        ];
        if let Some(notional) = &pattern.notional {
            let base = out.quoted(&notional.pattern.0);
            record.extend([
                word("NOTIONALLOAD"),
                base,
                word("NOTIONALFACTOR"),
                number(notional.ratio),
                word("NOTIONALDIR"),
                text(if notional.dir == osab_solver::model::LoadDir::Y {
                    "Y"
                } else {
                    "X"
                }),
            ]);
        }
        out.record("LOADPATTERN", record);
    }
    out.report.count("load patterns", model.load_patterns.len());
}

/// Write joint forces and moments, omitting step-specific loads because the text applies them to every step.
fn point_loads(out: &mut Out, model: &Model, placed_objects: &Placed) {
    out.section("POINT OBJECT LOADS");
    for pattern in &model.load_patterns {
        for load in &pattern.node_loads {
            if load.step != 0 {
                out.report.not_written(
                    "joint loads of one step of a pattern (the text's joint loads belong to every step)",
                    "the text holds no loads of one step",
                    1,
                );
                continue;
            }
            let Some((name, story)) = placed_objects.point.get(&load.node) else {
                out.report.not_written(
                    "loads (on objects not written)",
                    "their object is not written",
                    1,
                );
                continue;
            };
            let pattern_name = out.quoted(&pattern.id.0);
            let mut record = vec![
                text(name),
                text(out.story(*story)),
                word("TYPE"),
                text("FORCE"),
                word("LC"),
                pattern_name,
            ];
            for (key, value) in [
                ("FX", load.fx),
                ("FY", load.fy),
                ("FZ", load.fz),
                ("MX", load.mx),
                ("MY", load.my),
                ("MZ", load.mz),
            ] {
                if value != 0.0 {
                    record.extend([word(key), number(value)]);
                }
            }
            out.record("POINTLOAD", record);
        }
    }
}

/// Write frame loads using distances relative to the member length because the text takes fractions.
fn frame_loads(out: &mut Out, model: &Model, placed_objects: &Placed) {
    out.section("FRAME OBJECT LOADS");
    let positions: HashMap<&Id, [f64; 3]> = model
        .nodes
        .iter()
        .map(|node| (&node.id, [node.x, node.y, node.z]))
        .collect();
    let frames: HashMap<&Id, usize> = model
        .frames
        .iter()
        .enumerate()
        .map(|(index, frame)| (&frame.id, index))
        .collect();
    for pattern in &model.load_patterns {
        for load in &pattern.frame_loads {
            let frame_id = match load {
                FrameLoad::Uniform { frame, .. }
                | FrameLoad::Trapezoidal { frame, .. }
                | FrameLoad::Point { frame, .. } => frame,
            };
            let placed = frames
                .get(frame_id)
                .filter(|index| !placed_objects.skip_frames.contains(index))
                .and_then(|&index| Some((index, out.labels.frames[index].clone()?)));
            let Some((index, placed)) = placed else {
                out.report.not_written(
                    "loads (on objects not written)",
                    "their object is not written",
                    1,
                );
                continue;
            };
            let frame = &model.frames[index];
            let (start, end) = (positions[&frame.nodes[0]], positions[&frame.nodes[1]]);
            let length = ((end[0] - start[0]).powi(2)
                + (end[1] - start[1]).powi(2)
                + (end[2] - start[2]).powi(2))
            .sqrt();
            let relative = |distance: Option<f64>, default: f64| {
                distance.map_or(default, |distance| distance / length)
            };
            let label = out.quoted(&placed.label);
            let pattern_name = out.quoted(&pattern.id.0);
            let mut record = vec![label, text(out.story(placed.story)), word("TYPE")];
            // The direction fields follow the load type. Gravity uses the opposite sign to global Z.
            let direction_fields = |load_direction: LoadDir| {
                let (name, sign) = direction(load_direction);
                (
                    vec![word("DIR"), text(name), word("LC"), pattern_name.clone()],
                    sign,
                )
            };
            match load {
                FrameLoad::Uniform {
                    dir: load_direction,
                    w: intensity,
                    from,
                    to,
                    ..
                } => {
                    let (fields, sign) = direction_fields(*load_direction);
                    if from.is_none() && to.is_none() {
                        record.push(text("UNIFF"));
                        record.extend(fields);
                        record.extend([word("FVAL"), number(sign * intensity)]);
                    } else {
                        record.push(text("TRAPF"));
                        record.extend(fields);
                        record.extend([
                            word("FSTART"),
                            number(sign * intensity),
                            word("FEND"),
                            number(sign * intensity),
                            word("RDSTART"),
                            number(relative(*from, 0.0)),
                            word("RDEND"),
                            number(relative(*to, 1.0)),
                        ]);
                    }
                }
                FrameLoad::Trapezoidal {
                    dir: load_direction,
                    w1: start_intensity,
                    w2: end_intensity,
                    from,
                    to,
                    ..
                } => {
                    let (fields, sign) = direction_fields(*load_direction);
                    record.push(text("TRAPF"));
                    record.extend(fields);
                    record.extend([
                        word("FSTART"),
                        number(sign * start_intensity),
                        word("FEND"),
                        number(sign * end_intensity),
                        word("RDSTART"),
                        number(relative(*from, 0.0)),
                        word("RDEND"),
                        number(relative(*to, 1.0)),
                    ]);
                }
                FrameLoad::Point {
                    dir: load_direction,
                    p: force,
                    at: distance,
                    ..
                } => {
                    let (fields, sign) = direction_fields(*load_direction);
                    record.push(text("POINTF"));
                    record.extend(fields);
                    record.extend([
                        word("FVAL"),
                        number(sign * force),
                        word("RDIST"),
                        number(distance / length),
                    ]);
                }
            }
            out.record("LINELOAD", record);
        }
    }
}

/// Shell uniform load sets, before the shell loads (the program's order): one record per pattern's pressure.
fn shell_load_sets(out: &mut Out, model: &Model) {
    if !model.shell_load_sets.is_empty() {
        out.section("SHELL UNIFORM LOAD SETS");
        for set in &model.shell_load_sets {
            let name = out.quoted(&set.id.0);
            for load in &set.loads {
                let pattern = out.quoted(&load.pattern.0);
                out.record(
                    "SHELLUNIFORMLOADSET",
                    vec![
                        name.clone(),
                        word("LOADPAT"),
                        pattern,
                        word("VALUE"),
                        number(load.q),
                    ],
                );
            }
        }
        out.report
            .count("shell load sets", model.shell_load_sets.len());
    }
}

/// Write shell set assignments, direct pressures and wind pressure coefficients in that order.
fn shell_loads(out: &mut Out, model: &Model, placed_objects: &Placed) {
    out.section("SHELL OBJECT LOADS");
    let areas: HashMap<&Id, usize> = model
        .areas
        .iter()
        .enumerate()
        .map(|(index, area)| (&area.id, index))
        .collect();
    shell_load_set_assignments(out, model, placed_objects);
    shell_pressures(out, model, placed_objects, &areas);
    shell_wind_pressures(out, model, placed_objects, &areas);
}

/// An area's load set: `AREALOAD "a" "story" TYPE "UNIFLOADSET" "set"` (the program's record).
fn shell_load_set_assignments(out: &mut Out, model: &Model, placed_objects: &Placed) {
    for (index, area) in model.areas.iter().enumerate() {
        let Some(set) = &area.load_set else {
            continue;
        };
        if placed_objects.skip_areas.contains(&index) {
            continue;
        }
        let Some(placed) = out.labels.areas[index].clone() else {
            continue;
        };
        let record = vec![
            out.quoted(&placed.label),
            text(out.story(placed.story)),
            word("TYPE"),
            text("UNIFLOADSET"),
            out.quoted(&set.0),
        ];
        out.record("AREALOAD", record);
    }
}

/// Write uniform pressures with the direction and sign used by the text.
fn shell_pressures(
    out: &mut Out,
    model: &Model,
    placed_objects: &Placed,
    areas: &HashMap<&Id, usize>,
) {
    for pattern in &model.load_patterns {
        for load in &pattern.area_loads {
            let placed = areas
                .get(&load.area)
                .filter(|index| !placed_objects.skip_areas.contains(index))
                .and_then(|&index| out.labels.areas[index].clone());
            let Some(placed) = placed else {
                out.report.not_written(
                    "loads (on objects not written)",
                    "their object is not written",
                    1,
                );
                continue;
            };
            let (direction, sign) = direction(load.dir);
            let label = out.quoted(&placed.label);
            let pattern_name = out.quoted(&pattern.id.0);
            out.record(
                "AREALOAD",
                vec![
                    label,
                    text(out.story(placed.story)),
                    word("TYPE"),
                    text("UNIFF"),
                    word("DIR"),
                    text(direction),
                    word("LC"),
                    pattern_name,
                    word("FVAL"),
                    number(sign * load.q),
                ],
            );
        }
    }
}

/// Wind pressure coefficients of the patterns with exposure from areas.
fn shell_wind_pressures(
    out: &mut Out,
    model: &Model,
    placed_objects: &Placed,
    areas: &HashMap<&Id, usize>,
) {
    for pattern in &model.load_patterns {
        let Some(wind) = pattern
            .wind
            .as_ref()
            .filter(|wind| wind.exposure_from.areas())
        else {
            continue;
        };
        for coefficient in &wind.area_cp {
            let placed = areas
                .get(&coefficient.area)
                .filter(|index| !placed_objects.skip_areas.contains(index))
                .and_then(|&index| out.labels.areas[index].clone());
            let Some(placed) = placed else {
                out.report.not_written(
                    "load_patterns[].wind.area_cp (on areas not written)",
                    "their area is not written",
                    1,
                );
                continue;
            };
            let label = out.quoted(&placed.label);
            let pattern_name = out.quoted(&pattern.id.0);
            let windward = if coefficient.face == Face::Leeward {
                "NO"
            } else {
                "YES"
            };
            out.record(
                "AREALOAD",
                vec![
                    label,
                    text(out.story(placed.story)),
                    word("TYPE"),
                    text("WINDPRESS"),
                    word("WINDWARD"),
                    text(windward),
                    word("LC"),
                    pattern_name,
                    word("CP"),
                    number(coefficient.cp),
                ],
            );
        }
    }
}

/// `DIR "X X+ECC ..."`: a seismic pattern's directions in order; and whether one is eccentric.
fn directions(dir: SeismicDir, eccentricity: i8, steps: &[SeismicDirection]) -> (String, bool) {
    let list: Vec<(SeismicDir, i8)> = if steps.is_empty() {
        vec![(dir, eccentricity)]
    } else {
        steps.iter().map(|s| (s.dir, s.eccentricity)).collect()
    };
    let words: Vec<String> = list
        .iter()
        .map(|&(d, e)| {
            let d = if d == SeismicDir::X { "X" } else { "Y" };
            match e {
                1 => format!("{d}+ECC"),
                -1 => format!("{d}-ECC"),
                _ => d.to_string(),
            }
        })
        .collect();
    (words.join(" "), list.iter().any(|&(_, e)| e != 0))
}

/// `PERIODTYPE ...`: the user's period, or Ct and x by their place in `table` (the prepared model has only those).
fn period(kind: PeriodKind, t: f64, ct: f64, x: f64, table: &[(f64, f64)]) -> Vec<Token> {
    let k = table
        .iter()
        .position(|&(a, b)| (a - ct).abs() < 1e-12 && (b - x).abs() < 1e-12)
        .unwrap_or(0);
    match kind {
        PeriodKind::User => vec![word("PERIODTYPE"), text("USER"), word("USERT"), number(t)],
        PeriodKind::Approximate => vec![
            word("PERIODTYPE"),
            text("APPROXIMATE"),
            word("CTTYPE"),
            number(k as f64),
        ],
        PeriodKind::Program => vec![
            word("PERIODTYPE"),
            text("PROGCALC"),
            word("CTTYPE"),
            number(k as f64),
        ],
    }
}

fn story_keys(top: &Option<Id>, bottom: &Option<Id>) -> Vec<Token> {
    let name = |s: &Option<Id>| text(&s.as_ref().map_or(String::new(), |s| s.0.clone()));
    vec![
        word("TOPSTORY"),
        name(top),
        word("BOTTOMSTORY"),
        name(bottom),
    ]
}

/// A seismic pattern's eccentricity overwrites: `SEISMIC "p" ECCOVERWRITE "story" "diaphragm" e`.
fn overwrites(out: &mut Out, n: &Token, list: &[osab_solver::seismic::EccOverride]) {
    for o in list {
        let (s, d) = (out.quoted(&o.story.0), out.quoted(&o.diaphragm.0));
        out.record(
            "SEISMIC",
            vec![n.clone(), word("ECCOVERWRITE"), s, d, number(o.distance)],
        );
    }
}

/// `SEISMIC` and `WIND` records with their `WINDEXPOSURE`, as the program writes them; the prepared model holds only what they can say ([`super::prepare`]).
fn lateral(out: &mut Out) {
    let m = out.m;
    for p in &m.load_patterns {
        let n = out.quoted(&p.id.0);
        if let Some(c) = &p.seismic {
            let (dirs, ecc) = directions(c.dir, c.eccentricity, &c.directions);
            let mut r = vec![n.clone(), text("ASCE 7-16"), word("DIR"), text(&dirs)];
            if ecc || c.ecc_ratio != 0.05 {
                r.extend([word("ECC"), number(c.ecc_ratio)]);
            }
            r.extend(story_keys(&c.top_story, &c.bottom_story));
            r.extend(period(c.period, c.t, c.ct, c.x, &CT_TYPES));
            let site = c.site.clone().unwrap_or_default();
            r.extend([
                word("R"),
                number(c.r),
                word("OMEGA"),
                number(c.omega),
                word("CD"),
                number(c.cd),
                word("I"),
                number(c.ie),
                word("SITECLASS"),
                text(&site),
                word("Ss"),
                number(c.ss),
                word("S1"),
                number(c.s1),
                word("TL"),
                number(c.tl),
            ]);
            out.record("SEISMIC", r);
            overwrites(out, &n, &c.ecc_overrides);
        }
        if let Some(c) = &p.seismic_spectrum {
            let kds = p.auto == Some(AutoLoad::Kds);
            let (dirs, ecc) = directions(c.dir, c.eccentricity, &c.directions);
            let code = if kds {
                "KDS 41 17 00 : 2022"
            } else {
                "ASCE 7-22"
            };
            let mut r = vec![n.clone(), text(code), word("DIR"), text(&dirs)];
            if ecc || c.ecc_ratio != 0.05 {
                r.extend([word("ECC"), number(c.ecc_ratio)]);
            }
            r.extend(story_keys(&c.top_story, &c.bottom_story));
            let table: &[(f64, f64)] = if kds { &KDS_CT_TYPES } else { &CT_TYPES };
            r.extend(period(c.period, c.t, c.ct, c.x, table));
            let tl = |r: &mut Vec<Token>| {
                if let Some(v) = c.tl {
                    r.extend([word("TL"), number(v)]);
                }
            };
            let values = |r: &mut Vec<Token>, keys: &[(&str, f64)]| {
                for (k, v) in keys {
                    r.extend([word(k), number(*v)]);
                }
            };
            if kds {
                values(
                    &mut r,
                    &[("R", c.r), ("OMEGA", c.omega), ("CD", c.cd), ("I", c.ie)],
                );
                let zone = c.zone.clone().unwrap_or_default();
                let s = match zone.as_str() {
                    "User" => c.s.unwrap_or(0.0),
                    z => osab_solver::seismic::kds_zone_s(z).unwrap_or(0.0),
                };
                let zone = if zone == "User" {
                    "USER".to_string()
                } else {
                    zone
                };
                r.extend([
                    word("SWAVE"),
                    text(if c.deep_stiff_site { "YES" } else { "NO" }),
                    word("SITECLASS"),
                    text(&c.site.clone().unwrap_or_default()),
                    word("ZONE"),
                    text(&zone),
                    word("S"),
                    number(s),
                ]);
                tl(&mut r);
            } else {
                if c.method == 1 {
                    let f = out.quoted(&lateral_function(m, p));
                    r.extend([word("METHODTYPE"), text("1"), word("RSFUNC"), f]);
                } else {
                    r.extend([
                        word("METHODTYPE"),
                        text("2"),
                        word("SITECLASS"),
                        text("DEFAULT"),
                    ]);
                }
                if let Some(v) = c.sds {
                    r.extend([word("Sds"), number(v)]);
                }
                if let Some(v) = c.sd1 {
                    r.extend([word("Sd1"), number(v)]);
                }
                tl(&mut r);
                values(
                    &mut r,
                    &[
                        ("S1", c.s1),
                        ("R", c.r),
                        ("I", c.ie),
                        ("OMEGA", c.omega),
                        ("CD", c.cd),
                    ],
                );
            }
            out.record("SEISMIC", r);
            overwrites(out, &n, &c.ecc_overrides);
        }
        if let Some(w) = &p.wind {
            if p.auto == Some(AutoLoad::KdsWind) {
                kds_wind(out, n.clone(), w);
            } else {
                code_wind(out, n.clone(), p.auto == Some(AutoLoad::Asce722), w);
            }
        }
        match p.auto {
            Some(AutoLoad::UserWind) => {
                let rev = if p.reversible { "Yes" } else { "No" };
                out.record(
                    "WIND",
                    vec![n.clone(), text("User Loads"), word("REVERSIBLE"), text(rev)],
                );
                for l in &p.wind_loads {
                    let mut r = vec![
                        n.clone(),
                        text("USERLOAD"),
                        word("SET"),
                        text(&l.set.max(1).to_string()),
                        text(&l.story.0),
                        text(&l.diaphragm.0),
                    ];
                    for (k, v) in [("FX", l.fx), ("FY", l.fy), ("MZ", l.mz)] {
                        if v != 0.0 {
                            r.extend([word(k), number(v)]);
                        }
                    }
                    r.extend([word("XLOC"), number(l.x), word("YLOC"), number(l.y)]);
                    out.record("WIND", r);
                }
            }
            Some(AutoLoad::UserSeismic) => {
                out.record("SEISMIC", vec![n.clone(), text("User Loads")]);
                for l in &p.wind_loads {
                    let mut r = vec![
                        n.clone(),
                        word("USERLOAD"),
                        word("SET"),
                        number(l.set.max(1) as f64),
                        text(&l.story.0),
                        text(&l.diaphragm.0),
                    ];
                    for (k, v) in [("FX", l.fx), ("FY", l.fy), ("MZ", l.mz)] {
                        if v != 0.0 {
                            r.extend([word(k), number(v)]);
                        }
                    }
                    if p.wind_point == WindPoint::Coordinates {
                        r.extend([word("XLOC"), number(l.x), word("YLOC"), number(l.y)]);
                    } else if l.ecc_ratio > 0.0 {
                        r.extend([word("ECC"), number(l.ecc_ratio)]);
                    }
                    out.record("SEISMIC", r);
                }
            }
            _ => {}
        }
    }
}

/// `WIND "p" "ASCE 7-16" | "ASCE 7-22" ...` and, with exposure from the diaphragms, `WINDEXPOSURE "p" "SET" "1"
/// ANGLE a`. ASCE 7-22 names its case by number: case 2 as `2x(+e1)` or `2x(-e1)` by the sign of e1, case 4 as
/// `4x(+e1, +e2)` or `4x(-e1, -e2)`; the eccentricities keep their signs.
fn code_wind(out: &mut Out, n: Token, asce722: bool, w: &WindCode) {
    let areas = w.exposure_from == ExposureFrom::Areas;
    let edition = if asce722 { "ASCE 7-22" } else { "ASCE 7-16" };
    let mut r = vec![
        n.clone(),
        text(edition),
        word("EXPOSUREFROM"),
        text(if areas { "AREAS" } else { "DIAPHRAGMS" }),
    ];
    if !areas {
        match (w.cp_windward, w.cp_leeward) {
            (Some(a), Some(b)) => {
                r.extend([word("WINDWARDCP"), number(a), word("LEEWARDCP"), number(b)])
            }
            _ => r.extend([word("USERCP"), text("No")]),
        }
    }
    r.extend(story_keys(&w.top_story, &w.bottom_story));
    if w.parapet > 0.0 {
        r.extend([word("PARAPETHEIGHT"), number(w.parapet)]);
    }
    let exposure = match w.exposure {
        osab_solver::wind::Exposure::A => "A",
        osab_solver::wind::Exposure::B => "B",
        osab_solver::wind::Exposure::C => "C",
        osab_solver::wind::Exposure::D => "D",
    };
    r.extend([
        word("SPEED"),
        number(w.speed),
        word("EXPOSURE"),
        text(exposure),
        word("KE"),
        number(w.ke),
        word("KZT"),
        number(w.kzt),
        word("GUSTFACTOR"),
        number(w.gust),
        word("KD"),
        number(w.kd),
    ]);
    if !areas {
        let case = if w.all_cases {
            word("ALL")
        } else if asce722 {
            // The first of the program's numbers for this case and these signs.
            let k = match (w.case, w.e1 < 0.0) {
                (2, true) => 4,
                (4, true) => 10,
                (c, _) => ASCE722_CASES
                    .iter()
                    .position(|&x| x == c)
                    .map_or(1, |i| i + 1),
            };
            number(k as f64)
        } else {
            number(f64::from(w.case))
        };
        r.extend([
            word("CASE"),
            case,
            word("E1"),
            number(w.e1),
            word("E2"),
            number(w.e2),
        ]);
    }
    out.record("WIND", r);
    if !areas {
        out.record(
            "WINDEXPOSURE",
            vec![n, text("SET"), text("1"), word("ANGLE"), number(w.angle)],
        );
    }
}

/// `WIND "p" "KDS 41 12 00:2022" ...` as the program writes it,
/// with `WINDEXPOSURE "p" "SET" "1" ANGLE 0` and `"2" ANGLE 90`: the wind along X or Y by `DIRECTION` (the prepared
/// model has no other angle); `KZT` when it is not 1 (the program reads it, though its own text leaves it out);
/// the along-wind, across-wind and torsional damping in `DRG1`, `DRG2`, `DRG3`; the simplified
/// procedure (`METHODS "S"`, `CE` the program's list position of Ce 1, 1.5 or 2), a high-rise building with its
/// across-wind and torsional loads and scale factors, the user's GD (`GDSOURCE "U"`, `GDUSER`); `RHT`, `XWIDTH`
/// (across the wind) and `YWIDTH` (along it): the user's, or as OSAB's story forces take them, since the program uses
/// them. No pressure coefficients: the program works its own out.
/// The user's beta is not written (the program's text keeps no value: `prepare.rs` says so).
fn kds_wind(out: &mut Out, n: Token, w: &WindCode) {
    let (h, b, d) = osab_solver::wind::kds_dimensions(out.m, w).unwrap_or((0.0, 0.0, 0.0));
    let (h, b, d) = (
        w.height.unwrap_or(h),
        w.width.unwrap_or(b),
        w.depth.unwrap_or(d),
    );
    // Extents across a turned wind carry rounding (5.000000000000001).
    let tidy = |v: f64| (v * 1e9).round() / 1e9;
    let (h, b, d) = (tidy(h), tidy(b), tidy(d));
    let y = (w.angle - 90.0).rem_euclid(360.0) < 1e-6 || (90.0 - w.angle).rem_euclid(360.0) < 1e-6;
    let mut r = vec![
        n.clone(),
        text("KDS 41 12 00:2022"),
        word("EXPOSUREFROM"),
        text(match w.exposure_from {
            ExposureFrom::Diaphragms => "DIAPHRAGMS",
            ExposureFrom::Areas => "AREAS",
            ExposureFrom::Frames => "FRAMES",
            ExposureFrom::AreasAndFrames => "AREASANDFRAMES",
        }),
    ];
    r.extend(story_keys(&w.top_story, &w.bottom_story));
    if w.parapet > 0.0 {
        r.extend([word("PARAPETHEIGHT"), number(w.parapet)]);
    }
    let terrain = match w.exposure {
        osab_solver::wind::Exposure::A => "A",
        osab_solver::wind::Exposure::B => "B",
        osab_solver::wind::Exposure::C => "C",
        osab_solver::wind::Exposure::D => "D",
    };
    r.extend([
        word("DIRECTION"),
        text(if y { "Y" } else { "X" }),
        word("METHODS"),
        text(if w.simplified { "S" } else { "G" }),
        word("SRGIDITY"),
        text(if w.flexible { "F" } else { "R" }),
        word("BLDGCLASS"),
        text(if w.high_rise { "H" } else { "M" }),
        word("V0"),
        number(w.speed),
        word("CE"),
        // The program's list position (prepare.rs keeps only Ce 1, 1.5 and 2 here).
        number(if w.simplified {
            [1.0, 1.5, 2.0].iter().position(|&c| c == w.ce).unwrap_or(0) as f64
        } else {
            0.0
        }),
        word("IW"),
        number(w.importance),
        word("KD"),
        number(w.kd),
    ]);
    if w.kzt != 1.0 {
        r.extend([word("KZT"), number(w.kzt)]);
    }
    r.extend([word("EXPOSURE"), text(terrain)]);
    for (k, on) in [
        ("CONSIDERACROSSWIND", w.across),
        ("CONSIDERTORSIONWIND", w.torsion && w.high_rise),
    ] {
        if on {
            r.extend([word(k), text("Yes")]);
        }
    }
    r.extend([
        word("BETASOURCE"),
        text("P"),
        word("GDSOURCE"),
        text(if w.gd.is_some() { "U" } else { "P" }),
    ]);
    if w.response {
        r.extend([word("WINDRESPONSE"), text("Yes")]);
    }
    r.extend([
        word("DRG1"),
        number(w.damping),
        word("DRG2"),
        number(w.damping_across),
        word("DRG3"),
        number(w.damping_torsion),
    ]);
    for (k, v) in [
        ("DRA1", w.damping_accel),
        ("DRA2", w.damping_accel_across),
        ("DRA3", w.damping_accel_torsion),
    ] {
        r.extend([word(k), number(v)]);
    }
    if let Some(v) = w.solidity {
        r.extend([word("SGRATIO"), number(v)]);
    }
    r.extend([
        word("RHT"),
        number(h),
        word("XWIDTH"),
        number(b),
        word("YWIDTH"),
        number(d),
    ]);
    if w.high_rise {
        r.extend([
            word("SFD"),
            number(w.scale_along),
            word("SFL"),
            number(w.scale_across),
            word("SFT"),
            number(w.scale_torsion),
        ]);
    }
    if let Some(g) = w.gd {
        r.extend([word("GDUSER"), number(g)]);
    }
    for (k, v) in [("NOXUSER", w.frequency_x), ("NOYUSER", w.frequency_y)] {
        if let Some(v) = v {
            r.extend([word(k), number(v)]);
        }
    }
    out.record("WIND", r);
    for (set, angle) in [("1", 0.0), ("2", 90.0)] {
        let own = if y { set == "2" } else { set == "1" };
        if own && !w.widths.is_empty() {
            // The user's exposure widths per story and diaphragm, the set's angle on its first row.
            for (k, e) in w.widths.iter().enumerate() {
                let mut row = vec![n.clone(), text("SET"), text(set)];
                if k == 0 {
                    row.extend([word("ANGLE"), number(angle)]);
                }
                row.extend([
                    word("STORY"),
                    text(&e.story.0),
                    word("DIAPH"),
                    text(&e.diaphragm.0),
                    word("WIDTH"),
                    number(e.width),
                    word("DEPTH"),
                    number(e.depth),
                    word("XLOC"),
                    number(e.x),
                    word("YLOC"),
                    number(e.y),
                ]);
                out.record("WINDEXPOSURE", row);
            }
        } else {
            out.record(
                "WINDEXPOSURE",
                vec![
                    n.clone(),
                    text("SET"),
                    text(set),
                    word("ANGLE"),
                    number(angle),
                ],
            );
        }
    }
}

pub(super) fn options(out: &mut Out) {
    let m = out.m;
    out.section("ANALYSIS OPTIONS");
    let dof = match m.dimension {
        Dimension::TwoD => "UX UZ RY",
        Dimension::Grid | Dimension::Gravity => "UZ RX RY",
        Dimension::ThreeD => "UX UY UZ RX RY RZ",
    };
    out.record("ACTIVEDOF", vec![text(dof)]);
    if m.hinge_properties
        .iter()
        .any(|p| p.effective_kind() != osab_solver::model::HingeKind::FiberWall)
        || !m.hinge_rules.is_empty()
        || m.frames.iter().any(|f| !f.hinges.is_empty())
    {
        out.record(
            "MODELHINGESINLINKS",
            vec![text("Yes"), word("HINGEDAMPINGOPTION"), text("KT")],
        );
    }
    if let Some(MeshSetting::Auto(s)) = &m.mesh {
        let mut r = vec![
            word("MESHTYPE"),
            text(match s.floor {
                FloorMesh::General => "GENERAL",
                FloorMesh::Rectangular => "RECTANGULAR",
            }),
        ];
        if let Some(v) = s.floor_size {
            r.extend([word("FLOORMESHMAXSIZE"), number(v)]);
        }
        if let Some(v) = s.wall_size {
            r.extend([word("WALLMESHMAXSIZE"), number(v)]);
        }
        out.record("AUTOMESHOPTIONS", r);
    }
    // P-Delta: iterative from loads (`TOL`: OSAB's own tolerance, 1e-4 of the loads) or from the mass.
    if let Some(pd) = &m.p_delta {
        match pd.method {
            PDeltaMethod::None => {}
            PDeltaMethod::Mass => out.record("PDELTA", vec![word("METHOD"), text("NONITERATIVE")]),
            PDeltaMethod::Loads => {
                out.record(
                    "PDELTA",
                    vec![word("METHOD"), text("ITERATIVE"), word("TOL"), number(1e-4)],
                );
                for l in &pd.loads {
                    let Some(p) = &l.pattern else {
                        continue;
                    };
                    let p = out.quoted(&p.0);
                    out.record(
                        "PDELTA",
                        vec![word("LOAD"), p, word("FACTOR"), number(l.scale)],
                    );
                }
            }
        }
    }

    out.section("MASS SOURCE");
    let default = osab_solver::model::MassSource::default();
    let sources = if m.mass_sources().is_empty() {
        std::slice::from_ref(&default)
    } else {
        m.mass_sources()
    };
    let yes = |b: bool| text(if b { "Yes" } else { "No" });
    for (i, ms) in sources.iter().enumerate() {
        let name = out.quoted(ms.id.as_ref().map_or("MsSrc1", |id| id.0.as_str()));
        let mut head = vec![
            name.clone(),
            word("INCLUDEELEMENTS"),
            yes(ms.elements),
            word("INCLUDEADDEDMASS"),
            yes(ms.joint_masses),
            word("INCLUDELOADS"),
            yes(!ms.loads.is_empty()),
            word("INCLUDEMOVE"),
            yes(false),
            word("INCLUDELATERALMASS"),
            yes(true),
            word("INCLUDEVERTICALMASS"),
            yes(!ms.lateral_only),
            word("LUMPATSTORIES"),
            yes(ms.lump_at_stories),
        ];
        if i == 0 {
            head.extend([word("ISDEFAULT"), yes(true)]);
        }
        out.record("MASSSOURCE", head);
        for l in &ms.loads {
            let Some(p) = &l.pattern else {
                continue;
            };
            let p = out.quoted(&p.0);
            out.record("MASSSOURCELOAD", vec![name.clone(), p, number(l.scale)]);
        }
    }
}

/// The covers, bar size and inner layer of cracked floors as the concrete slab design preference (ACI 318-14).
pub(super) fn slab_preference(out: &mut Out) {
    let Some(c) = out.m.cracking.clone() else {
        return;
    };
    out.section("CONCRETE SLAB DESIGN PREFERENCES");
    let inner = match c.inner {
        osab_solver::cracked::InnerLayer::One => "A",
        osab_solver::cracked::InnerLayer::Two => "B",
    };
    out.record(
        "CONCRETESLABPREFERENCE",
        vec![
            word("CODE"),
            text("ACI 318-14"),
            word("COVERTOP"),
            number(c.cover_top),
            word("COVERBOT"),
            number(c.cover_bottom),
            word("BARSIZE"),
            text(super::defs::CRACK_BAR),
            word("INNERLAYER"),
            text(inner),
        ],
    );
}

pub(super) fn cases(out: &mut Out) {
    let m = out.m;
    out.section("LOAD CASES");
    // Modal cases in their model order, with each Ritz case's starting loads in order
    // (`TARGETPAR 0`: no target mass participation).
    for c in m.modal_cases() {
        let n = out.quoted(&c.id.0);
        let ritz = c.kind == ModalType::Ritz;
        let init = initial_condition(c.stiffness_from.as_ref(), c.stiffness.is_model());
        let mut head = vec![
            n.clone(),
            word("TYPE"),
            text(if ritz {
                "Modal - Ritz"
            } else {
                "Modal - Eigen"
            }),
            word("INITCOND"),
            out.quoted(init),
        ];
        if let Some(source) = &c.mass_source {
            head.extend([word("MASSSOURCE"), out.quoted(&source.0)]);
        }
        out.record("LOADCASE", head);
        if ritz {
            for st in &c.starts {
                let mut r = vec![n.clone()];
                if let Some(a) = st.accel {
                    let d = match a {
                        Direction::UX => "UX",
                        Direction::UY => "UY",
                        Direction::UZ => "UZ",
                        Direction::RX => "RX",
                        Direction::RY => "RY",
                        Direction::RZ => "RZ",
                    };
                    r.extend([word("ACCEL"), text(d)]);
                } else if let Some(p) = &st.pattern {
                    r.extend([word("LOADPAT"), out.quoted(&p.0)]);
                } else {
                    continue;
                }
                if st.cycles > 0 {
                    r.extend([word("MAXCYC"), number(st.cycles as f64)]);
                }
                r.extend([word("TARGETPAR"), number(0.0)]);
                out.record("LOADCASE", r);
            }
            out.record(
                "LOADCASE",
                vec![
                    n,
                    word("MAXMODES"),
                    number(c.modes as f64),
                    word("MINMODES"),
                    number(1.0),
                ],
            );
        } else {
            out.record(
                "LOADCASE",
                vec![
                    n,
                    word("MAXMODES"),
                    number(c.modes as f64),
                    word("MINMODES"),
                    number(1.0),
                    word("EIGENSHIFTFREQ"),
                    number(0.0),
                    word("EIGENCUTOFF"),
                    number(0.0),
                    word("EIGENTOL"),
                    number(1e-9),
                ],
            );
        }
    }
    if m.has_modal() {
        out.report.count("modal cases", m.modal_cases().len());
    }
    for c in &m.load_cases {
        let n = out.quoted(&c.id.0);
        if let Some(nonlinear) = c.nonlinear.as_ref().filter(|nl| nl.stages.is_some()) {
            staged_case(out, c, &n, nonlinear);
            continue;
        }
        // A short-term cracked case is a nonlinear static case with the program's cracked option.
        let (kind, init) = if let Some(nonlinear) = &c.nonlinear {
            (
                "Nonlinear Static",
                nonlinear
                    .continue_from
                    .as_ref()
                    .map_or("NONE", |id| id.0.as_str()),
            )
        } else if c.cracked.is_some() {
            ("Nonlinear Static", "NONE")
        } else {
            (
                "Linear Static",
                initial_condition(c.stiffness_from.as_ref(), c.stiffness.is_model()),
            )
        };
        let init = out.quoted(init);
        out.record(
            "LOADCASE",
            vec![n.clone(), word("TYPE"), text(kind), word("INITCOND"), init],
        );
        for l in &c.loads {
            let p = out.quoted(&l.pattern.0);
            out.record(
                "LOADCASE",
                vec![n.clone(), word("LOADPAT"), p, word("SF"), number(l.scale)],
            );
        }
        let geometry = match c.nonlinear.as_ref().map(|nonlinear| nonlinear.geometry) {
            Some(Geometry::PDelta) => Some("PDelta"),
            Some(Geometry::Large) => Some("LargeDispl"),
            Some(Geometry::None) | None => None,
        };
        if let Some(geometry) = geometry {
            out.record(
                "LOADCASE",
                vec![n.clone(), word("NLGEOMTYPE"), text(geometry)],
            );
        }
        if let Some(nonlinear) = &c.nonlinear {
            pushover(out, &n, nonlinear);
        }
        if let Some(k) = c.cracked {
            out.record(
                "LOADCASE",
                vec![
                    n.clone(),
                    word("FLOORCRACKTYPE"),
                    text("Short Term"),
                    word("CONVCHECKTYPE"),
                    text("SRSS of Vert Disp"),
                    word("FLOORCRACKRELDISPLTOL"),
                    number(k.tolerance),
                    word("FLOORCRACKMAXITER"),
                    number(k.max_iterations as f64),
                ],
            );
        }
    }
    out.report.count("load cases", m.load_cases.len());
    spectrum_cases(out);
    super::time::cases(out);
    out.section("LOAD COMBINATIONS");
    for c in &m.load_combinations {
        let n = out.quoted(&c.id.0);
        let kind = match c.kind {
            ComboType::LinearAdd => "Linear Add",
            ComboType::Envelope => "Envelope",
            ComboType::Srss => "SRSS",
            ComboType::Mean => {
                out.report
                    .not_written("mean combinations", "the text model has no mean", 1);
                continue;
            }
        };
        out.record("COMBO", vec![n.clone(), word("TYPE"), text(kind)]);
        for it in &c.items {
            let (key, target) = match (&it.case, &it.combo) {
                (Some(c), _) => ("LOADCASE", c),
                (None, Some(c)) => ("LOADCOMBO", c),
                _ => continue,
            };
            let t = out.quoted(&target.0);
            out.record(
                "COMBO",
                vec![n.clone(), word(key), t, word("SF"), number(it.scale)],
            );
        }
    }
    out.report
        .count("load combinations", m.load_combinations.len());
}

fn staged_case(out: &mut Out, c: &LoadCase, n: &Token, nonlinear: &NonlinearCase) {
    let m = out.m;
    let init = nonlinear
        .continue_from
        .as_ref()
        .map_or("NONE", |id| id.0.as_str());
    let init = out.quoted(init);
    out.record(
        "LOADCASE",
        vec![
            n.clone(),
            word("TYPE"),
            text("Nonlinear Static Staged Construction"),
            word("INITCOND"),
            init,
        ],
    );
    let stages = nonlinear.stages.as_deref().unwrap_or(&[]);
    for (si, stage) in stages.iter().enumerate() {
        let sname = stage
            .name
            .clone()
            .unwrap_or_else(|| format!("Stage {}", si + 1));
        let st_tok = out.quoted(&sname);
        let mut hdr = vec![n.clone(), word("STAGE"), st_tok.clone()];
        if stage.days != 0.0 {
            hdr.push(word("DURATION"));
            hdr.push(number(stage.days));
        }
        hdr.push(word("PROVIDEOUTPUT"));
        hdr.push(text("Yes"));
        out.record("LOADCASE", hdr);

        let group_name = |gid: &Id| -> String {
            if m.groups
                .iter()
                .find(|g| &g.id == gid)
                .is_some_and(|g| is_all_objects_group(m, g))
            {
                "All".into()
            } else {
                gid.0.clone()
            }
        };

        for a in &stage.add {
            let gn = out.quoted(&group_name(&a.group));
            let mut rec = vec![
                n.clone(),
                word("STAGE"),
                st_tok.clone(),
                word("OPERATION"),
                text("Add Structure"),
                word("OBJECTTYPE"),
                text("Group"),
                word("OBJECTNAME"),
                gn,
            ];
            if a.age != 0.0 {
                rec.push(word("AGE"));
                rec.push(number(a.age));
            }
            out.record("LOADCASE", rec);
        }
        for r in &stage.remove {
            let gn = out.quoted(&group_name(&r.group));
            out.record(
                "LOADCASE",
                vec![
                    n.clone(),
                    word("STAGE"),
                    st_tok.clone(),
                    word("OPERATION"),
                    text("Remove Structure"),
                    word("OBJECTTYPE"),
                    text("Group"),
                    word("OBJECTNAME"),
                    gn,
                ],
            );
        }
        for ch in &stage.change {
            let gn = out.quoted(&group_name(&ch.group));
            let sec = out.quoted(&ch.section.0);
            out.record(
                "LOADCASE",
                vec![
                    n.clone(),
                    word("STAGE"),
                    st_tok.clone(),
                    word("OPERATION"),
                    text("Change Sections"),
                    word("OBJECTTYPE"),
                    text("Group"),
                    word("OBJECTNAME"),
                    gn,
                    word("SECTIONTYPE"),
                    text("Frame"),
                    word("SECTIONNAME"),
                    sec,
                ],
            );
            if !ch.drop_loads() && crate::core::stages::stage_change_loaded(m, c, si, &ch.group) {
                out.report.warnings.push(Warning {
                    rule: "case.staged.change-keeps-loads".into(),
                    what: format!(
                        "staged section change keeping loads ({} / {} / {})",
                        c.id.0, sname, ch.group.0
                    ),
                    effect: "in the text a change of section takes the loads off the parts; OSAB keeps them".into(),
                    count: 1,
                });
            }
        }
        for ld in &stage.loads {
            let (op, obj) = match &ld.on {
                LoadOn::All | LoadOn::Missing => ("Load Objects", "All".to_string()),
                LoadOn::Added => ("Load Objects If Added", "All".to_string()),
                LoadOn::Group(gid) => ("Load Objects", group_name(gid)),
            };
            let gn = out.quoted(&obj);
            let pat = out.quoted(&ld.pattern.0);
            out.record(
                "LOADCASE",
                vec![
                    n.clone(),
                    word("STAGE"),
                    st_tok.clone(),
                    word("OPERATION"),
                    text(op),
                    word("OBJECTTYPE"),
                    text("Group"),
                    word("OBJECTNAME"),
                    gn,
                    word("LOADTYPE"),
                    text("Load Pattern"),
                    word("LOADNAME"),
                    pat,
                    word("SF"),
                    number(ld.scale),
                ],
            );
        }
    }

    let save_each = nonlinear.save_stages.as_deref() == Some("each");
    let mut wrote_max_time_steps = false;
    if save_each {
        if let Some(steps) = nonlinear.stage_steps.filter(|&s| s > 1) {
            let max_td = nonlinear.time_steps.unwrap_or(steps);
            wrote_max_time_steps = true;
            out.record(
                "LOADCASE",
                vec![
                    n.clone(),
                    word("RESULTSSAVEDSTAGED"),
                    text("TwoOrMoreTimesEachStage"),
                    word("MINSTEPSINSTANTANEOUS"),
                    Token::Number(steps.to_string()),
                    word("MAXSTEPSTIMEDEPENDENT"),
                    Token::Number(max_td.to_string()),
                ],
            );
        } else {
            out.record(
                "LOADCASE",
                vec![n.clone(), word("RESULTSSAVEDSTAGED"), text("EachStageEnd")],
            );
        }
    } else {
        out.record(
            "LOADCASE",
            vec![n.clone(), word("RESULTSSAVEDSTAGED"), text("FinalStageEnd")],
        );
        if nonlinear.stage_steps.is_some() {
            out.report.not_written(
                "load_cases[].nonlinear.stage_steps",
                "stage_steps with save_stages \"last\" has no ETABS text spelling: FinalStageEnd written",
                1,
            );
        }
    }

    if matches!(
        nonlinear.time_effects,
        Some(serde_json::Value::Bool(true) | serde_json::Value::Object(_))
    ) {
        let mut td_rec = vec![n.clone(), word("TIMEDEPMATPROP"), text("Yes")];
        if !wrote_max_time_steps {
            if let Some(ts) = nonlinear.time_steps {
                td_rec.extend([word("MAXSTEPSTIMEDEPENDENT"), Token::Number(ts.to_string())]);
            }
        }
        out.record("LOADCASE", td_rec);
        if nonlinear.frame_creep.as_deref() != Some("end_forces") {
            out.report.note(format!(
                "case {}: ETABS uses end-force frame creep (frame_creep \"end_forces\"), whereas OSAB uses consistent frame creep",
                c.id
            ));
        }
        if nonlinear.time_grid.as_deref() != Some("equal") {
            out.report.note(format!(
                "case {}: ETABS divides each stage into equal time steps (time_grid \"equal\"), whereas OSAB uses a growing time grid",
                c.id
            ));
        }
    }

    if nonlinear.geometry == Geometry::PDelta {
        out.record(
            "LOADCASE",
            vec![n.clone(), word("NLGEOMTYPE"), text("PDelta")],
        );
    }

    // Note when a case built from an automatic construction sequence is written as a staged case.
    let looks_like_auto_seq = !stages.is_empty()
        && stages.iter().enumerate().all(|(si, st)| {
            st.add.len() == 1
                && st.remove.is_empty()
                && st.change.is_empty()
                && st.add[0]
                    .group
                    .0
                    .starts_with(&format!("{} {}: ", c.id.0, si + 1))
                && st.add[0].group.0.contains(" to ")
        });
    if looks_like_auto_seq {
        out.report.note(format!(
            "automatic construction sequence {} is written as a staged construction case",
            c.id.0
        ));
    }
}

fn pushover(out: &mut Out, name: &Token, nonlinear: &NonlinearCase) {
    let mut displacement = false;
    if let Some(control) = &nonlinear.control {
        let dof = match control.dof {
            Some(JointDof::UX) => Some("U1"),
            Some(JointDof::UY) => Some("U2"),
            Some(JointDof::UZ) => Some("U3"),
            _ => None,
        };
        let point = control
            .joint
            .as_ref()
            .and_then(|joint| out.placed.as_ref()?.point.get(joint));
        if let Some((dof, (point, story))) = dof.zip(point) {
            let kind = match control.kind {
                ControlKind::Displacement => "Monitored",
                ControlKind::Conjugate => "Conjugate",
            };
            out.record(
                "LOADCASE",
                vec![
                    name.clone(),
                    word("LOADCONTROL"),
                    text("Displacement"),
                    word("DISPLTYPE"),
                    text(kind),
                    word("MONITOREDDISPL"),
                    text("Joint"),
                    word("DISPLMAG"),
                    number(control.target),
                    word("DOF"),
                    text(dof),
                    word("JOINT"),
                    text(point),
                    text(out.story(*story)),
                ],
            );
            displacement = true;
        } else {
            out.report.not_written(
                "load_cases[].nonlinear.control",
                "only a translational control DOF at a joint in the text has a known spelling",
                1,
            );
        }
    }
    if let Some(save) = &nonlinear.save {
        let mut record = vec![
            name.clone(),
            word("RESULTSSAVED"),
            text("Multiple"),
            word("MINSAVED"),
            Token::Number(save.min_steps.to_string()),
            word("MAXSAVED"),
            Token::Number(save.max_steps.to_string()),
        ];
        if !save.positive_only {
            record.extend([word("POSITIVEONLY"), text("No")]);
        }
        out.record("LOADCASE", record);
    } else if displacement {
        out.record(
            "LOADCASE",
            vec![name.clone(), word("RESULTSSAVED"), text("Final")],
        );
    }
}

pub(super) fn initial_condition(predecessor: Option<&Id>, model_stiffness: bool) -> &str {
    predecessor.map_or(if model_stiffness { "PRESET" } else { "NONE" }, |id| {
        id.0.as_str()
    })
}

/// Response spectrum cases on their selected modal case: `MODALCASE`, one `ACCEL "U1" FUNC "f" SF s [ANGLE a]` record per load (SF an acceleration),
/// `MODECOMBO "SRSS"`/`"ABS"` (CQC: none), `DIRCOMBO "ABS" [DIRSF f]`/`"CQC3"` (SRSS: none; DIRSF 1: none),
/// `MODALDAMPTYPE "Constant" CONSTDAMP d` and `ECCENRATIOTYPICAL e` (0: none).
fn spectrum_cases(out: &mut Out) {
    let m = out.m;
    if !m.has_modal() {
        return;
    }
    for c in &m.spectrum_cases {
        let Some(modal) = m.modal_of(c) else {
            continue;
        };
        let modal = out.quoted(&modal.id.0);
        let n = out.quoted(&c.id.0);
        out.record(
            "LOADCASE",
            vec![
                n.clone(),
                word("TYPE"),
                text("Response Spectrum"),
                word("MODALCASE"),
                modal,
            ],
        );
        for l in &c.loads {
            let dir = match l.dir {
                Accel::X => "U1",
                Accel::Y => "U2",
                Accel::Z => "U3",
            };
            let f = out.quoted(&l.function.0);
            let mut r = vec![
                n.clone(),
                word("ACCEL"),
                text(dir),
                word("FUNC"),
                f,
                word("SF"),
                number(l.scale),
            ];
            if l.angle != 0.0 {
                r.extend([word("ANGLE"), number(l.angle)]);
            }
            out.record("LOADCASE", r);
        }
        match c.modal_combination {
            ModalCombination::Cqc => {}
            ModalCombination::Srss => {
                out.record("LOADCASE", vec![n.clone(), word("MODECOMBO"), text("SRSS")])
            }
            ModalCombination::Absolute => {
                out.record("LOADCASE", vec![n.clone(), word("MODECOMBO"), text("ABS")])
            }
        }
        match c.directional_combination {
            DirectionalCombination::Srss => {}
            DirectionalCombination::Absolute => {
                let mut r = vec![n.clone(), word("DIRCOMBO"), text("ABS")];
                if c.abs_factor != 1.0 {
                    r.extend([word("DIRSF"), number(c.abs_factor)]);
                }
                out.record("LOADCASE", r);
            }
            DirectionalCombination::Cqc3 => {
                out.record("LOADCASE", vec![n.clone(), word("DIRCOMBO"), text("CQC3")])
            }
        }
        out.record(
            "LOADCASE",
            vec![
                n.clone(),
                word("MODALDAMPTYPE"),
                text("Constant"),
                word("CONSTDAMP"),
                number(c.damping),
            ],
        );
        if c.eccentricity != 0.0 {
            out.record(
                "LOADCASE",
                vec![n, word("ECCENRATIOTYPICAL"), number(c.eccentricity)],
            );
        }
    }
    out.report.count("spectrum cases", m.spectrum_cases.len());
}

/// The log section: a text model is read only when it has one.
pub(super) fn log(out: &mut Out) {
    let s = out.section("LOG");
    s.free_text = vec![
        "  STARTCOMMENTS".into(),
        "Written by OSAB".into(),
        "  END".into(),
    ];
}
