//! Load patterns and loads, analysis options and the mass source, load cases and combinations, the log.

use std::collections::HashMap;

use osab_solver::model::{
    Accel as Direction, AutoLoad, ComboType, Dimension, FloorMesh, FrameLoad, LoadDir, LoadPattern,
    MeshSetting, ModalType, PDeltaMethod, PatternType, WindPoint,
};
use osab_solver::seismic::{PeriodKind, SeismicDir, SeismicDirection};
use osab_solver::spectrum::{
    Accel, DirectionalCombination, ModalCombination, SiteClass, SpectrumFunction,
};
use osab_solver::wind::{ExposureFrom, Face, WindCode};
use osab_solver::Id;

use super::super::loads::{ASCE722_CASES, CT_TYPES, KDS_CT_TYPES};
use super::{number, text, word, Out};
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
    while m.spectrum_functions.iter().any(|f| f.id.0 == name) {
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
    let m = out.m;
    let pl = out.placed.take().expect("objects placed");
    // The design spectra of ASCE 7-22 Method 1 patterns, as table spectrum functions named after the pattern.
    let spectra: Vec<(&LoadPattern, String)> = m
        .load_patterns
        .iter()
        .filter(|p| p.seismic_spectrum.as_ref().is_some_and(|c| c.method == 1))
        .map(|p| (p, lateral_function(m, p)))
        .collect();
    if !spectra.is_empty() || !m.spectrum_functions.is_empty() {
        out.section("FUNCTIONS");
        for f in &m.spectrum_functions {
            spectrum_function(out, f);
        }
        out.report
            .count("spectrum functions", m.spectrum_functions.len());
        for (p, name) in &spectra {
            let n = out.quoted(name);
            out.record(
                "FUNCTION",
                vec![
                    n.clone(),
                    word("FUNCTYPE"),
                    text("SPECTRUM"),
                    word("DAMPRATIO"),
                    number(0.05),
                    word("SPECTYPE"),
                    text("USER"),
                ],
            );
            let points = &p.seismic_spectrum.as_ref().expect("a spectrum").spectrum;
            let values: Vec<String> = points
                .iter()
                .flat_map(|q| [format_number(q[0]), format_number(q[1])])
                .collect();
            out.record(
                "FUNCTION",
                vec![n, word("TIMEVAL"), text(&values.join("  "))],
            );
        }
    }
    out.section("LOAD PATTERNS");
    for p in &m.load_patterns {
        let n = out.quoted(&p.id.0);
        let mut r = vec![
            n,
            word("TYPE"),
            text(pattern_type(p.kind)),
            word("SELFWEIGHT"),
            number(p.self_weight),
        ];
        if let Some(nl) = &p.notional {
            let base = out.quoted(&nl.pattern.0);
            r.extend([
                word("NOTIONALLOAD"),
                base,
                word("NOTIONALFACTOR"),
                number(nl.ratio),
                word("NOTIONALDIR"),
                text(if nl.dir == osab_solver::model::LoadDir::Y {
                    "Y"
                } else {
                    "X"
                }),
            ]);
        }
        out.record("LOADPATTERN", r);
    }
    out.report.count("load patterns", m.load_patterns.len());
    lateral(out);

    out.section("POINT OBJECT LOADS");
    for p in &m.load_patterns {
        for l in &p.node_loads {
            if l.step != 0 {
                out.report.not_written(
                    "joint loads of one step of a pattern (the text's joint loads belong to every step)",
                    "the text holds no loads of one step",
                    1,
                );
                continue;
            }
            let Some((name, story)) = pl.point.get(&l.node) else {
                out.report.not_written(
                    "loads (on objects not written)",
                    "their object is not written",
                    1,
                );
                continue;
            };
            let lc = out.quoted(&p.id.0);
            let mut r = vec![
                text(name),
                text(out.story(*story)),
                word("TYPE"),
                text("FORCE"),
                word("LC"),
                lc,
            ];
            for (key, v) in [
                ("FX", l.fx),
                ("FY", l.fy),
                ("FZ", l.fz),
                ("MX", l.mx),
                ("MY", l.my),
                ("MZ", l.mz),
            ] {
                if v != 0.0 {
                    r.extend([word(key), number(v)]);
                }
            }
            out.record("POINTLOAD", r);
        }
    }

    out.section("FRAME OBJECT LOADS");
    let pos: HashMap<&Id, [f64; 3]> = m.nodes.iter().map(|n| (&n.id, [n.x, n.y, n.z])).collect();
    let frames: HashMap<&Id, usize> = m
        .frames
        .iter()
        .enumerate()
        .map(|(k, f)| (&f.id, k))
        .collect();
    for p in &m.load_patterns {
        for l in &p.frame_loads {
            let frame = match l {
                FrameLoad::Uniform { frame, .. }
                | FrameLoad::Trapezoidal { frame, .. }
                | FrameLoad::Point { frame, .. } => frame,
            };
            let placed = frames
                .get(frame)
                .filter(|k| !pl.skip_frames.contains(k))
                .and_then(|&k| Some((k, out.labels.frames[k].clone()?)));
            let Some((k, placed)) = placed else {
                out.report.not_written(
                    "loads (on objects not written)",
                    "their object is not written",
                    1,
                );
                continue;
            };
            let f = &m.frames[k];
            let (a, b) = (pos[&f.nodes[0]], pos[&f.nodes[1]]);
            let len =
                ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
            let rel = |v: Option<f64>, d: f64| v.map_or(d, |v| v / len);
            let label = out.quoted(&placed.label);
            let lc = out.quoted(&p.id.0);
            let mut r = vec![label, text(out.story(placed.story)), word("TYPE")];
            let tail = |dir: LoadDir| {
                let (d, sign) = direction(dir);
                (vec![word("DIR"), text(d), word("LC"), lc.clone()], sign)
            };
            match l {
                FrameLoad::Uniform {
                    dir, w, from, to, ..
                } => {
                    let (t, s) = tail(*dir);
                    if from.is_none() && to.is_none() {
                        r.push(text("UNIFF"));
                        r.extend(t);
                        r.extend([word("FVAL"), number(s * w)]);
                    } else {
                        r.push(text("TRAPF"));
                        r.extend(t);
                        r.extend([
                            word("FSTART"),
                            number(s * w),
                            word("FEND"),
                            number(s * w),
                            word("RDSTART"),
                            number(rel(*from, 0.0)),
                            word("RDEND"),
                            number(rel(*to, 1.0)),
                        ]);
                    }
                }
                FrameLoad::Trapezoidal {
                    dir,
                    w1,
                    w2,
                    from,
                    to,
                    ..
                } => {
                    let (t, s) = tail(*dir);
                    r.push(text("TRAPF"));
                    r.extend(t);
                    r.extend([
                        word("FSTART"),
                        number(s * w1),
                        word("FEND"),
                        number(s * w2),
                        word("RDSTART"),
                        number(rel(*from, 0.0)),
                        word("RDEND"),
                        number(rel(*to, 1.0)),
                    ]);
                }
                FrameLoad::Point { dir, p: v, at, .. } => {
                    let (t, s) = tail(*dir);
                    r.push(text("POINTF"));
                    r.extend(t);
                    r.extend([word("FVAL"), number(s * v), word("RDIST"), number(at / len)]);
                }
            }
            out.record("LINELOAD", r);
        }
    }

    // Shell uniform load sets, before the shell loads (the program's order): one record per pattern's pressure.
    if !m.shell_load_sets.is_empty() {
        out.section("SHELL UNIFORM LOAD SETS");
        for s in &m.shell_load_sets {
            let n = out.quoted(&s.id.0);
            for l in &s.loads {
                let p = out.quoted(&l.pattern.0);
                out.record(
                    "SHELLUNIFORMLOADSET",
                    vec![n.clone(), word("LOADPAT"), p, word("VALUE"), number(l.q)],
                );
            }
        }
        out.report.count("shell load sets", m.shell_load_sets.len());
    }
    out.section("SHELL OBJECT LOADS");
    let areas: HashMap<&Id, usize> = m
        .areas
        .iter()
        .enumerate()
        .map(|(k, a)| (&a.id, k))
        .collect();
    // An area's load set: `AREALOAD "a" "story" TYPE "UNIFLOADSET" "set"` (the program's record, measured
    // 2026-11-21 with checks/etabs_load_set.cs).
    for (k, a) in m.areas.iter().enumerate() {
        let Some(set) = &a.load_set else {
            continue;
        };
        if pl.skip_areas.contains(&k) {
            continue;
        }
        let Some(placed) = out.labels.areas[k].clone() else {
            continue;
        };
        let r = vec![
            out.quoted(&placed.label),
            text(out.story(placed.story)),
            word("TYPE"),
            text("UNIFLOADSET"),
            out.quoted(&set.0),
        ];
        out.record("AREALOAD", r);
    }
    for p in &m.load_patterns {
        for l in &p.area_loads {
            let placed = areas
                .get(&l.area)
                .filter(|k| !pl.skip_areas.contains(k))
                .and_then(|&k| out.labels.areas[k].clone());
            let Some(placed) = placed else {
                out.report.not_written(
                    "loads (on objects not written)",
                    "their object is not written",
                    1,
                );
                continue;
            };
            let (d, s) = direction(l.dir);
            let label = out.quoted(&placed.label);
            let lc = out.quoted(&p.id.0);
            out.record(
                "AREALOAD",
                vec![
                    label,
                    text(out.story(placed.story)),
                    word("TYPE"),
                    text("UNIFF"),
                    word("DIR"),
                    text(d),
                    word("LC"),
                    lc,
                    word("FVAL"),
                    number(s * l.q),
                ],
            );
        }
    }
    // Wind pressure coefficients of the patterns with exposure from areas.
    for p in &m.load_patterns {
        let Some(w) = p.wind.as_ref().filter(|w| w.exposure_from.areas()) else {
            continue;
        };
        for c in &w.area_cp {
            let placed = areas
                .get(&c.area)
                .filter(|k| !pl.skip_areas.contains(k))
                .and_then(|&k| out.labels.areas[k].clone());
            let Some(placed) = placed else {
                out.report.not_written(
                    "load_patterns[].wind.area_cp (on areas not written)",
                    "their area is not written",
                    1,
                );
                continue;
            };
            let label = out.quoted(&placed.label);
            let lc = out.quoted(&p.id.0);
            let windward = if c.face == Face::Leeward { "NO" } else { "YES" };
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
                    lc,
                    word("CP"),
                    number(c.cp),
                ],
            );
        }
    }
    out.placed = Some(pl);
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

/// `SEISMIC` and `WIND` records with their `WINDEXPOSURE`, as the program writes them (the lateral probes'
/// texts, 2026-11-20); the prepared model holds only what they can say ([`super::prepare`]).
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

/// `WIND "p" "KDS 41 12 00:2022" ...` as the program writes it (the KDS wind probes' texts, AUTO_WIND_KDS_STUDY.md)
/// with `WINDEXPOSURE "p" "SET" "1" ANGLE 0` and `"2" ANGLE 90`: the wind along X or Y by `DIRECTION` (the prepared
/// model has no other angle); `KZT` when it is not 1 (the program reads it, though its own text leaves it out:
/// measured 2026-11-26); the along-wind, across-wind and torsional damping in `DRG1`, `DRG2`, `DRG3`; the simplified
/// procedure (`METHODS "S"`, `CE` the program's list position of Ce 1, 1.5 or 2), a high-rise building with its
/// across-wind and torsional loads and scale factors, the user's GD (`GDSOURCE "U"`, `GDUSER`); `RHT`, `XWIDTH`
/// (across the wind) and `YWIDTH` (along it): the user's, or as OSAB's story forces take them, since the program uses
/// them. No pressure coefficients: the program works its own out (measured: none written, or others, gave the same).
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
            // The user's exposure widths per story and diaphragm, the set's angle on its first row (study S7).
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
    let ms = m.mass_source.clone().unwrap_or_default_source();
    let yes = |b: bool| text(if b { "Yes" } else { "No" });
    out.record(
        "MASSSOURCE",
        vec![
            text("MsSrc1"),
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
            word("ISDEFAULT"),
            yes(true),
        ],
    );
    for l in &ms.loads {
        let Some(p) = &l.pattern else {
            continue;
        };
        let p = out.quoted(&p.0);
        out.record("MASSSOURCELOAD", vec![text("MsSrc1"), p, number(l.scale)]);
    }
}

/// The default mass source when the model gives none.
trait DefaultSource {
    fn unwrap_or_default_source(self) -> osab_solver::model::MassSource;
}

impl DefaultSource for Option<osab_solver::model::MassSource> {
    fn unwrap_or_default_source(self) -> osab_solver::model::MassSource {
        self.unwrap_or(osab_solver::model::MassSource {
            elements: true,
            joint_masses: true,
            loads: Vec::new(),
            lateral_only: true,
            lump_at_stories: true,
        })
    }
}

/// The covers, bar size and inner layer of cracked floors as the concrete slab design preference (ACI 318-14,
/// the code OSAB's cracked rules were measured with).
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
    // The modal case, as the program writes it: Eigen, or Ritz with its starting loads in order (each with its
    // cycle limit; `TARGETPAR 0`: no target mass participation).
    if let Some(c) = &m.modal {
        let n = out.quoted(&c.id.0);
        let ritz = c.kind == ModalType::Ritz;
        out.record(
            "LOADCASE",
            vec![
                n.clone(),
                word("TYPE"),
                text(if ritz {
                    "Modal - Ritz"
                } else {
                    "Modal - Eigen"
                }),
                word("INITCOND"),
                text("PRESET"),
            ],
        );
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
        out.report.count("modal cases", 1);
    }
    for c in &m.load_cases {
        let n = out.quoted(&c.id.0);
        // A short-term cracked case is a nonlinear static case with the program's cracked option (its text,
        // 2026-11-22).
        let (kind, init) = match c.cracked {
            Some(_) => ("Nonlinear Static", "NONE"),
            None => ("Linear Static", "PRESET"),
        };
        out.record(
            "LOADCASE",
            vec![
                n.clone(),
                word("TYPE"),
                text(kind),
                word("INITCOND"),
                text(init),
            ],
        );
        for l in &c.loads {
            let p = out.quoted(&l.pattern.0);
            out.record(
                "LOADCASE",
                vec![n.clone(), word("LOADPAT"), p, word("SF"), number(l.scale)],
            );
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
    out.section("LOAD COMBINATIONS");
    for c in &m.load_combinations {
        let n = out.quoted(&c.id.0);
        let kind = match c.kind {
            ComboType::LinearAdd => "Linear Add",
            ComboType::Envelope => "Envelope",
            ComboType::Srss => "SRSS",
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

/// Response spectrum cases on the modal case, as the program writes them (measured 2026-11-21 in its texts of
/// b63 and b64): `MODALCASE`, one `ACCEL "U1" FUNC "f" SF s [ANGLE a]` record per load (SF an acceleration),
/// `MODECOMBO "SRSS"`/`"ABS"` (CQC: none), `DIRCOMBO "ABS" [DIRSF f]`/`"CQC3"` (SRSS: none; DIRSF 1: none),
/// `MODALDAMPTYPE "Constant" CONSTDAMP d` and `ECCENRATIOTYPICAL e` (0: none).
fn spectrum_cases(out: &mut Out) {
    let m = out.m;
    let Some(modal) = &m.modal else {
        return;
    };
    let modal = out.quoted(&modal.id.0);
    for c in &m.spectrum_cases {
        let n = out.quoted(&c.id.0);
        out.record(
            "LOADCASE",
            vec![
                n.clone(),
                word("TYPE"),
                text("Response Spectrum"),
                word("MODALCASE"),
                modal.clone(),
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

/// The log section: the reference program reads a text model only when it has one.
pub(super) fn log(out: &mut Out) {
    let s = out.section("LOG");
    s.free_text = vec![
        "  STARTCOMMENTS".into(),
        "Written by OSAB".into(),
        "  END".into(),
    ];
}
