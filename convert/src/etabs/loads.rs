//! Load patterns and the loads on joints, frames and areas.

use osab_solver::model::{
    AreaLoad, AutoLoad, FrameLoad, LoadDir, LoadPattern, NodeLoad, PatternType, SetLoad,
    ShellLoadSet, WindLoad, WindPoint, WindSemiRigid,
};
use osab_solver::seismic::{
    PeriodKind, SeismicCode, SeismicDir, SeismicDirection, SpectrumCode, SpectrumSeismic,
};
use osab_solver::wind::{AreaCp, Exposure, ExposureFrom, Face, WindCode, WindStandard};
use osab_solver::Id;
use serde_json::json;

use super::assigns::node_index;
use super::import::Ctx;
use super::objects::{area_normal, no_object, story_of};
use crate::rules::Rec;
use crate::units::Dim;

pub(super) fn pattern(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    rec.object = Some(name.clone());
    let kind = match rec.choose("TYPE", &mut ctx.report) {
        Some("Dead") => "dead",
        Some("Super Dead") => "super-dead",
        Some("Live") => "live",
        Some("Reducible Live") => "reducible-live",
        Some("Roof Live") => "roof-live",
        Some("Snow") => "snow",
        Some("Seismic") => "seismic",
        Some("Wind") => "wind",
        Some("Temperature") => "temperature",
        Some("Notional") => "notional",
        _ => "other",
    };
    let mut p: LoadPattern =
        serde_json::from_value(json!({ "id": name, "type": kind })).expect("a pattern");
    if let Some(sw) = rec.take_number("SELFWEIGHT", &ctx.units, &mut ctx.report) {
        p.self_weight = sw;
    }
    if let Some(base) = rec.take_text("NOTIONALLOAD").map(str::to_string) {
        let ratio = rec
            .take_number("NOTIONALFACTOR", &ctx.units, &mut ctx.report)
            .unwrap_or(0.0);
        let dir = match rec.choose("NOTIONALDIR", &mut ctx.report) {
            Some("Y") => LoadDir::Y,
            _ => LoadDir::X,
        };
        p.notional = Some(osab_solver::model::Notional {
            pattern: Id(base),
            ratio,
            dir,
        });
    }
    ctx.patterns.insert(name, ctx.model.load_patterns.len());
    ctx.model.load_patterns.push(p);
}

/// The pattern a load names (`LC`), reported when there is none of that name.
fn pattern_of(ctx: &mut Ctx, rec: &mut Rec) -> Option<usize> {
    let lc = rec.take_text("LC").unwrap_or("");
    let i = ctx.patterns.get(lc).copied();
    if i.is_none() {
        rec.unknown_value("LC", lc, &mut ctx.report);
    }
    i
}

/// The direction of a load, the sign its value gets (`GRAV` acts down: -Z) and, for a projected direction,
/// the global axis (0 X, 1 Y, 2 Z) whose plane the load is given on.
fn direction(ctx: &mut Ctx, rec: &mut Rec) -> Option<(LoadDir, f64, Option<usize>)> {
    match rec.choose_or_drop("DIR", &mut ctx.report)? {
        "GRAV" => Some((LoadDir::Z, -1.0, None)),
        "X" => Some((LoadDir::X, 1.0, None)),
        "Y" => Some((LoadDir::Y, 1.0, None)),
        "Z" => Some((LoadDir::Z, 1.0, None)),
        "1" => Some((LoadDir::L1, 1.0, None)),
        "2" => Some((LoadDir::L2, 1.0, None)),
        "3" => Some((LoadDir::L3, 1.0, None)),
        "XPROJ" => Some((LoadDir::X, 1.0, Some(0))),
        "YPROJ" => Some((LoadDir::Y, 1.0, Some(1))),
        "GRAVPROJ" => Some((LoadDir::Z, -1.0, Some(2))),
        _ => None,
    }
}

pub(super) fn point(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(2);
    let Some(si) = story_of(ctx, rec) else {
        rec.take_all();
        return;
    };
    let label = rec.pos_text(0).unwrap_or("").to_string();
    let Some(id) = ctx.geo.joints.get(&(label, si)).cloned() else {
        no_object(ctx, rec, "point");
        rec.take_all();
        return;
    };
    rec.object = Some(id.0.clone());
    if rec.choose_or_drop("TYPE", &mut ctx.report) != Some("FORCE") {
        rec.take_all();
        return;
    }
    let Some(pi) = pattern_of(ctx, rec) else {
        rec.take_all();
        return;
    };
    let (units, report) = (&ctx.units, &mut ctx.report);
    let mut v = |k: &str| rec.take_number(k, units, report).unwrap_or(0.0);
    let load = NodeLoad {
        node: id,
        fx: v("FX"),
        fy: v("FY"),
        fz: v("FZ"),
        mx: v("MX"),
        my: v("MY"),
        mz: v("MZ"),
        step: 0,
    };
    ctx.model.load_patterns[pi].node_loads.push(load);
}

/// A loaded object left out (its section held or unknown): its loads go with it.
fn on_removed(ctx: &mut Ctx, rec: &mut Rec, object: &str) {
    ctx.report.drop(
        "load.object-left-out",
        "loads on objects left out",
        "left out with their object",
        Some(object),
    );
    rec.take_all();
}

pub(super) fn line(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(2);
    let Some(si) = story_of(ctx, rec) else {
        rec.take_all();
        return;
    };
    let label = rec.pos_text(0).unwrap_or("").to_string();
    if ctx.geo.not_frames.contains(&(label.clone(), si)) {
        rec.take_all();
        return;
    }
    let Some(&fi) = ctx.geo.frames.get(&(label.clone(), si)) else {
        no_object(ctx, rec, "line");
        rec.take_all();
        return;
    };
    let frame = ctx.model.frames[fi].id.clone();
    if ctx.geo.removed_frames.contains(&fi) {
        on_removed(ctx, rec, &frame.0);
        return;
    }
    rec.object = Some(frame.0.clone());
    let Some(kind) = rec.choose_or_drop("TYPE", &mut ctx.report) else {
        rec.take_all();
        return;
    };
    let dir = direction(ctx, rec);
    let pattern = pattern_of(ctx, rec);
    let (Some((dir, sign, projected)), Some(pi)) = (dir, pattern) else {
        rec.take_all();
        return;
    };
    let [a, b] = &ctx.model.frames[fi].nodes;
    let (a, b) = (
        &ctx.model.nodes[node_index(a)],
        &ctx.model.nodes[node_index(b)],
    );
    let d = [b.x - a.x, b.y - a.y, b.z - a.z];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    // A projected load is per length of the frame's projection on the plane at right angles to its direction:
    // per length of the frame, times the projected length over the length. A point force is not per length.
    let per_length = crate::core::projected::frame_factor(d, len, projected);
    let sign_w = sign * per_length;
    let (units, report) = (&ctx.units, &mut ctx.report);
    let range = |s: Option<f64>, e: Option<f64>| {
        let (s, e) = (s.unwrap_or(0.0), e.unwrap_or(1.0));
        if s == 0.0 && e == 1.0 {
            (None, None)
        } else {
            (Some(s * len), Some(e * len))
        }
    };
    let load = match kind {
        "UNIFF" => {
            let w = rec.take_number("FVAL", units, report).unwrap_or(0.0);
            let (from, to) = range(
                rec.take_number("RDSTART", units, report),
                rec.take_number("RDEND", units, report),
            );
            FrameLoad::Uniform {
                frame,
                dir,
                w: sign_w * w,
                from,
                to,
            }
        }
        "TRAPF" => {
            let w1 = rec.take_number("FSTART", units, report).unwrap_or(0.0);
            let w2 = rec.take_number("FEND", units, report).unwrap_or(0.0);
            let (from, to) = range(
                rec.take_number("RDSTART", units, report),
                rec.take_number("RDEND", units, report),
            );
            if w1 == w2 {
                FrameLoad::Uniform {
                    frame,
                    dir,
                    w: sign_w * w1,
                    from,
                    to,
                }
            } else {
                FrameLoad::Trapezoidal {
                    frame,
                    dir,
                    w1: sign_w * w1,
                    w2: sign_w * w2,
                    from,
                    to,
                }
            }
        }
        _ => {
            let p = rec
                .take_number_as("FVAL", Dim::Force, units, report)
                .unwrap_or(0.0);
            let at = rec.take_number("RDIST", units, report).unwrap_or(0.0) * len;
            FrameLoad::Point {
                frame,
                dir,
                p: sign * p,
                at,
            }
        }
    };
    // A whole-span uniform load the model holds over no length (the extra file says which; its text writes them
    // alike): no load, as in the program.
    if let FrameLoad::Uniform {
        w,
        from: None,
        to: None,
        ..
    } = &load
    {
        let key = (
            label.clone(),
            ctx.model.stories[si].id.0.clone(),
            ctx.model.load_patterns[pi].id.0.clone(),
        );
        if let Some(sizes) = ctx.no_length.get_mut(&key) {
            let w = w.abs();
            if let Some(k) = sizes
                .iter()
                .position(|v| (v - w).abs() <= 1e-6 * v.abs().max(w))
            {
                sizes.swap_remove(k);
                ctx.report.ignore(
                    "line-load.no-length.extra",
                    "whole-span frame loads of the text the model holds over no length (the extra file): no load",
                    1,
                );
                return;
            }
        }
    }
    // A distributed load over no length (`RDSTART` equal to `RDEND`) carries nothing.
    if let FrameLoad::Uniform {
        from: Some(a),
        to: Some(b),
        ..
    }
    | FrameLoad::Trapezoidal {
        from: Some(a),
        to: Some(b),
        ..
    } = &load
    {
        if a == b {
            ctx.report.ignore(
                "line-load.no-length",
                "distributed frame loads over no length (the same start and end): no load",
                1,
            );
            return;
        }
    }
    ctx.model.load_patterns[pi].frame_loads.push(load);
}

pub(super) fn area(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(2);
    let Some(si) = story_of(ctx, rec) else {
        rec.take_all();
        return;
    };
    let label = rec.pos_text(0).unwrap_or("").to_string();
    let Some(&ai) = ctx.geo.areas_on.get(&(label, si)) else {
        no_object(ctx, rec, "area");
        rec.take_all();
        return;
    };
    let area = ctx.model.areas[ai].id.clone();
    if ctx.geo.removed_areas.contains(&ai) {
        on_removed(ctx, rec, &area.0);
        return;
    }
    rec.object = Some(area.0.clone());
    let Some(kind) = rec.choose_or_drop("TYPE", &mut ctx.report) else {
        rec.take_all();
        return;
    };
    if kind == "WINDPRESS" {
        wind_pressure(ctx, rec, ai);
        return;
    }
    if kind == "UNIFLOADSET" {
        // The set's name is the value after the type.
        let name = rec
            .take("")
            .and_then(|v| v.first().map(|t| t.as_str().to_string()))
            .unwrap_or_default();
        if ctx.model.shell_load_sets.iter().any(|s| s.id.0 == name) {
            ctx.model.areas[ai].load_set = Some(Id(name));
        } else {
            rec.unknown_value("UNIFLOADSET", &name, &mut ctx.report);
        }
        return;
    }
    let dir = direction(ctx, rec);
    let pattern = pattern_of(ctx, rec);
    let (Some((dir, sign, projected)), Some(pi)) = (dir, pattern) else {
        rec.take_all();
        return;
    };
    // A projected load is per area of the area's projection on the plane at right angles to its direction:
    // per area of the area, times the normal's part along that direction.
    let per_area = crate::core::projected::area_factor(area_normal(ctx, ai), projected);
    let q = rec
        .take_number("FVAL", &ctx.units, &mut ctx.report)
        .unwrap_or(0.0);
    ctx.model.load_patterns[pi].area_loads.push(AreaLoad {
        area: Id(area.0),
        dir,
        q: sign * per_area * q,
    });
}

/// `SHELLUNIFORMLOADSET "set" LOADPAT "pat" VALUE q`: one pattern's downward pressure in a shell load set.
pub(super) fn load_set(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    rec.object = Some(name.clone());
    let pattern = rec.take_text("LOADPAT").unwrap_or("").to_string();
    let q = rec
        .take_number("VALUE", &ctx.units, &mut ctx.report)
        .unwrap_or(0.0);
    if !ctx.patterns.contains_key(&pattern) {
        rec.unknown_value("LOADPAT", &pattern, &mut ctx.report);
        return;
    }
    let i = match ctx
        .model
        .shell_load_sets
        .iter()
        .position(|s| s.id.0 == name)
    {
        Some(i) => i,
        None => {
            ctx.model.shell_load_sets.push(ShellLoadSet {
                id: Id(name),
                loads: Vec::new(),
            });
            ctx.model.shell_load_sets.len() - 1
        }
    };
    ctx.model.shell_load_sets[i].loads.push(SetLoad {
        pattern: Id(pattern),
        q,
    });
}

/// Ct and x of the approximate period by `CTTYPE` (0 to 3), Ct for hn in feet (ASCE 7-16 and 7-22).
pub(super) const CT_TYPES: [(f64, f64); 4] =
    [(0.028, 0.8), (0.016, 0.9), (0.03, 0.75), (0.02, 0.75)];

/// KDS 41 17 00: Ct and x by `CTTYPE`, Ct for hn in metres (`0.0466; 0.9` is
/// written as `CTTYPE 0`; only this pair is read).
pub(super) const KDS_CT_TYPES: [(f64, f64); 1] = [(0.0466, 0.9)];

/// The pattern a lateral load record names (its first positional token).
fn lateral_pattern(ctx: &mut Ctx, rec: &mut Rec) -> Option<usize> {
    let name = rec.pos_text(0).unwrap_or("");
    let i = ctx.patterns.get(name).copied();
    if i.is_none() {
        unknown_here(ctx, rec, "", name, "no such load pattern: record left out");
    }
    i
}

fn unknown_here(ctx: &mut Ctx, rec: &Rec, key: &str, value: &str, effect: &str) {
    ctx.report.unknown(
        rec.record.line,
        "value",
        rec.section,
        &rec.record.keyword,
        key,
        value,
        effect,
    );
}

/// `DIR "X X+ECC X-ECC ..."`: a seismic pattern's directions in the order written, one step each.
fn seismic_directions(
    ctx: &mut Ctx,
    rec: &mut Rec,
    why: &mut Vec<String>,
) -> Vec<SeismicDirection> {
    let dirs = rec.take_text("DIR").unwrap_or("");
    let mut directions = Vec::new();
    let mut unknown = false;
    for d in dirs.split_whitespace() {
        let (dir, eccentricity) = match d {
            "X" => (SeismicDir::X, 0),
            "X+ECC" => (SeismicDir::X, 1),
            "X-ECC" => (SeismicDir::X, -1),
            "Y" => (SeismicDir::Y, 0),
            "Y+ECC" => (SeismicDir::Y, 1),
            "Y-ECC" => (SeismicDir::Y, -1),
            _ => {
                unknown_here(
                    ctx,
                    rec,
                    "DIR",
                    d,
                    "the pattern's automatic loads are left out",
                );
                why.push(String::new());
                unknown = true;
                continue;
            }
        };
        directions.push(SeismicDirection { dir, eccentricity });
    }
    if directions.is_empty() && !unknown {
        unknown_here(
            ctx,
            rec,
            "DIR",
            dirs,
            "the pattern's automatic loads are left out",
        );
        why.push(String::new());
    }
    directions
}

/// `TOPSTORY` or `BOTTOMSTORY` of a lateral pattern: a story of the file.
fn lateral_story(ctx: &mut Ctx, rec: &mut Rec, key: &str, why: &mut Vec<String>) -> Option<Id> {
    let s = rec.take_text(key)?;
    if ctx.story_index.contains_key(s) {
        Some(Id(s.to_string()))
    } else {
        unknown_here(
            ctx,
            rec,
            key,
            s,
            "no such story: the pattern's automatic loads are left out",
        );
        why.push(String::new());
        None
    }
}

/// A seismic pattern's period: from the modes (`PROGCALC`) or approximate (`APPROXIMATE`), Ct and x by
/// `CTTYPE` from `table`, or the user's (`USER` with `USERT t`, seconds).
/// Gives the kind, t, Ct and x.
fn seismic_period(
    ctx: &mut Ctx,
    rec: &mut Rec,
    table: &[(f64, f64)],
    why: &mut Vec<String>,
) -> (PeriodKind, f64, f64, f64) {
    let ct_type = rec.take_number("CTTYPE", &ctx.units, &mut ctx.report);
    let user_t = rec.take_number("USERT", &ctx.units, &mut ctx.report);
    let ct_x = |why: &mut Vec<String>| {
        ct_type
            .filter(|t| t.fract() == 0.0 && *t >= 0.0)
            .and_then(|t| table.get(t as usize).copied())
            .unwrap_or_else(|| {
                let given = ct_type.map_or("no CTTYPE".to_string(), |t| format!("CTTYPE {t}"));
                why.push(match table.len() {
                    1 => format!("{given}: only 0 is read for this code"),
                    n => format!("{given}: not 0 to {}", n - 1),
                });
                (0.0, 0.0)
            })
    };
    match rec.option("PERIODTYPE") {
        Some(("PROGCALC", _)) => {
            let (ct, x) = ct_x(why);
            (PeriodKind::Program, 0.0, ct, x)
        }
        Some(("APPROXIMATE", _)) => {
            let (ct, x) = ct_x(why);
            (PeriodKind::Approximate, 0.0, ct, x)
        }
        Some(("USER", _)) => {
            let t = user_t.filter(|t| *t > 0.0).unwrap_or_else(|| {
                why.push("PERIODTYPE \"USER\" without USERT".into());
                0.0
            });
            (PeriodKind::User, t, 0.0, 0.0)
        }
        // None written: the program wrote none for a period option it did not read.
        None => {
            why.push("no PERIODTYPE".into());
            (PeriodKind::Program, 0.0, 0.0, 0.0)
        }
        Some((v, _)) => {
            unknown_here(
                ctx,
                rec,
                "PERIODTYPE",
                v,
                "a period option not read yet: the pattern's automatic loads are left out",
            );
            why.push(String::new());
            (PeriodKind::Program, 0.0, 0.0, 0.0)
        }
    }
}

/// Reports a lateral pattern's automatic loads as left out: the reasons as a note, the unknowns already given.
fn left_out(ctx: &mut Ctx, name: &str, what: &str, why: Vec<String>) {
    let reasons: Vec<String> = why.into_iter().filter(|w| !w.is_empty()).collect();
    if !reasons.is_empty() {
        ctx.report.note(format!(
            "pattern {name}: {what} left out: {}",
            reasons.join("; ")
        ));
    }
}

/// `SEISMIC "p" "<code>" ...`: a seismic pattern's automatic loads. ASCE 7-16, ASCE 7-22 and KDS 41 17 00 are
/// read, and user seismic loads; another code is reported as not converted, and the pattern keeps only its other
/// loads.
/// `SEISMIC "p" ECCOVERWRITE "story" "diaphragm" e`: an eccentricity overwrite (a length) of the pattern's code
/// settings read before.
fn ecc_overwrite(ctx: &mut Ctx, rec: &mut Rec, pi: usize) {
    let tokens = rec.take("ECCOVERWRITE").unwrap_or_default();
    let (story, diaphragm, e) = match tokens.as_slice() {
        [s, d, e, ..] => (s.as_str(), d.as_str(), e.number()),
        _ => ("", "", None),
    };
    let Some(e) = e.filter(|_| ctx.story_index.contains_key(story)) else {
        unknown_here(
            ctx,
            rec,
            "ECCOVERWRITE",
            story,
            "an eccentricity overwrite without a known story, diaphragm and length: left out",
        );
        return;
    };
    let o = osab_solver::seismic::EccOverride {
        story: Id(story.to_string()),
        diaphragm: Id(diaphragm.to_string()),
        distance: ctx.units.to_osab(e, Dim::Length),
    };
    let p = &mut ctx.model.load_patterns[pi];
    if let Some(s) = &mut p.seismic {
        s.ecc_overrides.push(o);
    } else if let Some(s) = &mut p.seismic_spectrum {
        s.ecc_overrides.push(o);
    }
}

pub(super) fn seismic(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(2);
    let Some(pi) = lateral_pattern(ctx, rec) else {
        rec.take_all();
        return;
    };
    let name = ctx.model.load_patterns[pi].id.0.clone();
    rec.object = Some(name.clone());
    if rec.has("ECCOVERWRITE") {
        ecc_overwrite(ctx, rec, pi);
        return;
    }
    let code = rec.pos_text(1).unwrap_or("");
    if code == "User Loads" || rec.has("USERLOAD") {
        user_seismic(ctx, rec, pi);
        return;
    }
    let spectrum = match code {
        "ASCE 7-16" => None,
        "ASCE 7-22" => Some(AutoLoad::Asce722),
        "KDS 41 17 00 : 2022" => Some(AutoLoad::Kds),
        _ if from_extra(ctx, pi, PatternType::Seismic) => {
            rec.take_all();
            return;
        }
        _ => {
            ctx.report.drop(
                "pattern.seismic.code",
                &format!("automatic seismic loads \"{code}\""),
                "only ASCE 7-16, ASCE 7-22, KDS 41 17 00 and user seismic loads are converted: the pattern has \
                 no automatic loads",
                Some(&name),
            );
            rec.take_all();
            return;
        }
    };
    if ctx.model.load_patterns[pi].kind != PatternType::Seismic {
        unknown_here(
            ctx,
            rec,
            "",
            &name,
            "automatic seismic loads on a pattern that is not of type Seismic: left out",
        );
        rec.take_all();
        return;
    }
    if let Some(auto) = spectrum {
        spectrum_seismic(ctx, rec, pi, auto);
        return;
    }
    let mut why: Vec<String> = Vec::new();
    let directions = seismic_directions(ctx, rec, &mut why);
    let (units, report) = (&ctx.units, &mut ctx.report);
    let mut num = |k: &str| rec.take_number(k, units, report);
    let ecc_ratio = num("ECC").unwrap_or(0.05);
    let r = num("R");
    let omega = num("OMEGA").unwrap_or(0.0);
    let cd = num("CD").unwrap_or(0.0);
    let ie = num("I");
    let ss = num("Ss");
    let s1 = num("S1");
    let tl = num("TL");
    let site = rec
        .choose("SITECLASS", &mut ctx.report)
        .filter(|s| ["A", "B", "C", "D", "E"].contains(s))
        .map(str::to_string);
    let top_story = lateral_story(ctx, rec, "TOPSTORY", &mut why);
    let bottom_story = lateral_story(ctx, rec, "BOTTOMSTORY", &mut why);
    let (period, t, ct, x) = seismic_period(ctx, rec, &CT_TYPES, &mut why);
    if site.is_none() {
        why.push("no site class A to E".into());
    }
    let missing: Vec<&str> = [("R", r), ("I", ie), ("Ss", ss), ("S1", s1), ("TL", tl)]
        .iter()
        .filter(|(_, v)| v.is_none())
        .map(|(k, _)| *k)
        .collect();
    if !missing.is_empty() {
        why.push(format!("{} missing", missing.join(", ")));
    }
    let (dir, eccentricity) = match directions.as_slice() {
        [one] => (one.dir, one.eccentricity),
        _ => (SeismicDir::X, 0),
    };
    let code = SeismicCode {
        ecc_overrides: Vec::new(),
        dir,
        eccentricity,
        directions: if directions.len() > 1 {
            directions
        } else {
            Vec::new()
        },
        ecc_ratio,
        period,
        t,
        ct,
        x,
        ss: ss.unwrap_or(0.0),
        s1: s1.unwrap_or(0.0),
        tl: tl.unwrap_or(0.0),
        site,
        fa: None,
        fv: None,
        r: r.unwrap_or(0.0),
        omega,
        cd,
        ie: ie.unwrap_or(0.0),
        top_story,
        bottom_story,
    };
    if why.is_empty() {
        if let Err(e) = code.check(&ctx.model, &name) {
            why.push(e);
        }
    }
    if !why.is_empty() {
        left_out(ctx, &name, "ASCE 7-16 seismic loads", why);
        ctx.report.drop(
            "pattern.seismic.settings",
            "ASCE 7-16 seismic settings OSAB cannot read (the unknowns and notes say which)",
            "the pattern has no automatic loads",
            Some(&name),
        );
        return;
    }
    let p = &mut ctx.model.load_patterns[pi];
    p.auto = Some(AutoLoad::Asce716);
    p.seismic = Some(code);
}

/// `SEISMIC "p" "ASCE 7-22" ...` and `SEISMIC "p" "KDS 41 17 00 : 2022" ...`:
/// the equivalent lateral forces from a design spectrum. ASCE 7-22: `METHODTYPE "2"` with `Sds`,
/// `Sd1`, `S1` and `TL` (the site class has no effect then), or `"1"` with the spectrum function `RSFUNC` (its
/// points), `Sds` and `S1`. KDS: the seismic zone (its S), the site class S1 to S5, `SWAVE` and `TL`.
fn spectrum_seismic(ctx: &mut Ctx, rec: &mut Rec, pi: usize, auto: AutoLoad) {
    let name = ctx.model.load_patterns[pi].id.0.clone();
    let kds = auto == AutoLoad::Kds;
    let what = if kds {
        "KDS 41 17 00 seismic loads"
    } else {
        "ASCE 7-22 seismic loads"
    };
    let mut why: Vec<String> = Vec::new();
    let directions = seismic_directions(ctx, rec, &mut why);
    let (units, report) = (&ctx.units, &mut ctx.report);
    let mut num = |k: &str| rec.take_number(k, units, report);
    let ecc_ratio = num("ECC").unwrap_or(0.05);
    let (r, ie) = (num("R"), num("I"));
    let (omega, cd) = (num("OMEGA").unwrap_or(0.0), num("CD").unwrap_or(0.0));
    let (sds, sd1, s1, tl) = (num("Sds"), num("Sd1"), num("S1"), num("TL"));
    // KDS: the zone's S is used (the program ignores the S written with zone I or II); zone
    // "USER" takes the written S.
    let s_value = num("S");
    let method = rec
        .choose("METHODTYPE", &mut ctx.report)
        .map(str::to_string);
    let site = rec.choose("SITECLASS", &mut ctx.report).map(str::to_string);
    let zone = rec.choose("ZONE", &mut ctx.report).map(str::to_string);
    let deep_stiff_site = rec.choose("SWAVE", &mut ctx.report) == Some("YES");
    let function = rec.take_text("RSFUNC").map(str::to_string);
    let top_story = lateral_story(ctx, rec, "TOPSTORY", &mut why);
    let bottom_story = lateral_story(ctx, rec, "BOTTOMSTORY", &mut why);
    let table: &[(f64, f64)] = if kds { &KDS_CT_TYPES } else { &CT_TYPES };
    let (period, t, ct, x) = seismic_period(ctx, rec, table, &mut why);
    let mut spectrum = Vec::new();
    let method = match (kds, method.as_deref()) {
        (true, _) | (false, Some("2")) => 2,
        (false, Some(_)) => {
            let f = function.unwrap_or_default();
            match ctx.cases.spectrum_points(&f) {
                Some(points) => spectrum = points,
                None => why.push(format!("RSFUNC \"{f}\": no spectrum function of that name")),
            }
            1
        }
        (false, None) => {
            why.push("no METHODTYPE 1 or 2".into());
            2
        }
    };
    let mut need = vec![("R", r), ("I", ie)];
    match (kds, method) {
        (true, _) => need.push(("TL", tl)),
        (false, 2) => need.extend([("Sds", sds), ("Sd1", sd1), ("TL", tl)]),
        _ => need.push(("Sds", sds)),
    }
    let missing: Vec<&str> = need
        .iter()
        .filter(|(_, v)| v.is_none())
        .map(|(k, _)| *k)
        .collect();
    if !missing.is_empty() {
        why.push(format!("{} missing", missing.join(", ")));
    }
    let site = if kds {
        let s = site.filter(|s| ["S1", "S2", "S3", "S4", "S5"].contains(&s.as_str()));
        if s.is_none() {
            why.push("no site class S1 to S5".into());
        }
        if zone.is_none() {
            why.push("no seismic zone I, II or USER".into());
        }
        s
    } else {
        None
    };
    let (dir, eccentricity) = match directions.as_slice() {
        [one] => (one.dir, one.eccentricity),
        _ => (SeismicDir::X, 0),
    };
    let mut code = SpectrumSeismic {
        ecc_overrides: Vec::new(),
        dir,
        eccentricity,
        directions: if directions.len() > 1 {
            directions
        } else {
            Vec::new()
        },
        ecc_ratio,
        period,
        t,
        ct,
        x,
        method,
        sds: if kds { None } else { sds },
        sd1: if kds { None } else { sd1 },
        s1: if kds { 0.0 } else { s1.unwrap_or(0.0) },
        tl,
        spectrum,
        s: if kds && zone.as_deref() == Some("USER") {
            s_value
        } else {
            None
        },
        zone: if kds {
            zone.map(|z| if z == "USER" { "User".to_string() } else { z })
        } else {
            None
        },
        site,
        deep_stiff_site: kds && deep_stiff_site,
        r: r.unwrap_or(0.0),
        ie: ie.unwrap_or(0.0),
        omega,
        cd,
        top_story,
        bottom_story,
        code: if kds {
            SpectrumCode::Kds
        } else {
            SpectrumCode::Asce722
        },
    };
    if why.is_empty() {
        if let Err(e) = code.check(&ctx.model, &name) {
            why.push(e);
        }
    }
    if !why.is_empty() {
        left_out(ctx, &name, what, why);
        ctx.report.drop(
            "pattern.seismic.settings",
            &format!("{what}: settings OSAB cannot read (the unknowns and notes say which)"),
            "the pattern has no automatic loads",
            Some(&name),
        );
        return;
    }
    // The code follows from the pattern's `auto` (the model keeps it there).
    code.code = SpectrumCode::default();
    let p = &mut ctx.model.load_patterns[pi];
    p.auto = Some(auto);
    p.seismic_spectrum = Some(code);
}

/// User seismic loads: `SEISMIC "p" "User Loads"`, then rows `SEISMIC "p" USERLOAD SET n "story" "diaphragm" FX FY
/// MZ` with `ECC e` (at the diaphragm's centre of mass, the eccentricity a ratio of its width) or `XLOC x YLOC y`
/// (at that point). A pattern's rows all act at the centre of mass or all at
/// points: the first row decides, a row of the other kind is reported and left out.
fn user_seismic(ctx: &mut Ctx, rec: &mut Rec, pi: usize) {
    let name = ctx.model.load_patterns[pi].id.0.clone();
    if ctx.model.load_patterns[pi].kind != PatternType::Seismic {
        unknown_here(
            ctx,
            rec,
            "",
            &name,
            "user seismic loads on a pattern that is not of type Seismic: left out",
        );
        rec.take_all();
        return;
    }
    if ctx.model.load_patterns[pi].auto.is_none() {
        let p = &mut ctx.model.load_patterns[pi];
        p.auto = Some(AutoLoad::UserSeismic);
        p.wind_semi_rigid = WindSemiRigid::NearestJoint;
    }
    if !rec.has("USERLOAD") {
        return;
    }
    rec.take("USERLOAD");
    let set = rec.take("SET").unwrap_or_default();
    let text = |k: usize| set.get(k).map(|t| t.as_str()).unwrap_or("");
    let (set_no, story, diaphragm) = (text(0), text(1), text(2));
    let at_point = rec.has("XLOC") || rec.has("YLOC");
    let (units, report) = (&ctx.units, &mut ctx.report);
    let mut num = |k: &str| rec.take_number(k, units, report).unwrap_or(0.0);
    let (fx, fy, mz, x, y, ecc) = (
        num("FX"),
        num("FY"),
        num("MZ"),
        num("XLOC"),
        num("YLOC"),
        num("ECC"),
    );
    let Ok(set_no) = set_no.parse::<usize>() else {
        unknown_here(
            ctx,
            rec,
            "SET",
            set_no,
            "not a load set number: row left out",
        );
        return;
    };
    if !ctx.story_index.contains_key(story) {
        unknown_here(ctx, rec, "SET", story, "no such story: row left out");
        return;
    }
    if !ctx.model.diaphragms.iter().any(|d| d.id.0 == diaphragm) {
        unknown_here(
            ctx,
            rec,
            "SET",
            diaphragm,
            "no such diaphragm: row left out",
        );
        return;
    }
    // The analysis applies a row's eccentricity only when its ratio is above zero: a negative one is reported.
    let ecc = if ecc < 0.0 && !at_point {
        ctx.report.drop(
            "pattern.seismic.user.negative-ecc",
            "user seismic rows with a negative eccentricity ratio",
            "the eccentricity is left out (the row acts at the centre of mass)",
            Some(&name),
        );
        0.0
    } else {
        ecc
    };
    let p = &mut ctx.model.load_patterns[pi];
    let point = if at_point {
        WindPoint::Coordinates
    } else {
        WindPoint::CentreOfMass
    };
    if p.wind_loads.is_empty() {
        p.wind_point = point;
    } else if p.wind_point != point {
        ctx.report.drop(
            "pattern.seismic.user.mixed",
            "user seismic rows at a point in a pattern whose rows act at the centre of mass (or the other way)",
            "the row is left out",
            Some(&name),
        );
        return;
    }
    p.wind_loads.push(WindLoad {
        story: Id(story.to_string()),
        diaphragm: Id(diaphragm.to_string()),
        fx,
        fy,
        mz,
        x,
        y,
        ecc_ratio: if at_point { 0.0 } else { ecc },
        set: set_no,
        ..Default::default()
    });
}

/// `WIND "p" "User Loads" REVERSIBLE "Yes"` (a pattern's user wind loads) and its rows
/// `WIND "p" "USERLOAD" SET "n" "story" "diaphragm" FX FY MZ XLOC YLOC`: the story forces act at (x, y), on a
/// semi-rigid diaphragm tied to its joint nearest the centre of mass (the program's rule). ASCE 7-16 and 7-22
/// wind loads: [`code_wind`]; other codes are reported as not converted.
pub(super) fn wind(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(2);
    let Some(pi) = lateral_pattern(ctx, rec) else {
        rec.take_all();
        return;
    };
    let name = ctx.model.load_patterns[pi].id.0.clone();
    rec.object = Some(name.clone());
    let code = rec.pos_text(1).unwrap_or("");
    match code {
        "User Loads" | "USERLOAD" => {}
        "ASCE 7-16" => {
            code_wind(ctx, rec, pi, AutoLoad::Asce716);
            return;
        }
        "ASCE 7-22" => {
            code_wind(ctx, rec, pi, AutoLoad::Asce722);
            return;
        }
        "KDS 41 12 00:2022" => {
            kds_wind(ctx, rec, pi);
            return;
        }
        _ if from_extra(ctx, pi, PatternType::Wind) => {
            rec.take_all();
            return;
        }
        _ => {
            ctx.report.drop(
                "pattern.wind.code",
                &format!("automatic wind loads \"{code}\""),
                "only ASCE 7-16, ASCE 7-22, KDS 41 12 00 and user wind loads are converted: the pattern has no \
                 automatic loads",
                Some(&name),
            );
            rec.take_all();
            return;
        }
    }
    if ctx.model.load_patterns[pi].kind != PatternType::Wind {
        unknown_here(
            ctx,
            rec,
            "",
            &name,
            "user wind loads on a pattern that is not of type Wind: left out",
        );
        rec.take_all();
        return;
    }
    {
        let p = &mut ctx.model.load_patterns[pi];
        p.auto = Some(AutoLoad::UserWind);
        p.wind_point = WindPoint::Coordinates;
        p.wind_semi_rigid = WindSemiRigid::NearestJoint;
    }
    if code == "User Loads" {
        if let Some(r) = rec.take_yes("REVERSIBLE", &mut ctx.report) {
            ctx.model.load_patterns[pi].reversible = r;
        }
        return;
    }
    let set = rec.take("SET").unwrap_or_default();
    let text = |k: usize| set.get(k).map(|t| t.as_str()).unwrap_or("");
    let (set_no, story, diaphragm) = (text(0), text(1), text(2));
    let (units, report) = (&ctx.units, &mut ctx.report);
    let mut num = |k: &str| rec.take_number(k, units, report).unwrap_or(0.0);
    let (fx, fy, mz, x, y) = (num("FX"), num("FY"), num("MZ"), num("XLOC"), num("YLOC"));
    let Ok(set_no) = set_no.parse::<usize>() else {
        unknown_here(
            ctx,
            rec,
            "SET",
            set_no,
            "not a load set number: row left out",
        );
        return;
    };
    if !ctx.story_index.contains_key(story) {
        unknown_here(ctx, rec, "SET", story, "no such story: row left out");
        return;
    }
    if !ctx.model.diaphragms.iter().any(|d| d.id.0 == diaphragm) {
        unknown_here(
            ctx,
            rec,
            "SET",
            diaphragm,
            "no such diaphragm: row left out",
        );
        return;
    }
    ctx.model.load_patterns[pi].wind_loads.push(WindLoad {
        story: Id(story.to_string()),
        diaphragm: Id(diaphragm.to_string()),
        fx,
        fy,
        mz,
        x,
        y,
        set: set_no,
        ..Default::default()
    });
}

/// The ASCE 7-22 case numbers 1 to 12 (`1x`, `1y`, `2x(+e1)`, `2x(-e1)`, `2y(+e1)`, `2y(-e1)`, `3x`, `3y`, then the
/// four of case 4) as the load case 1 to 4: the signs are in E1 and E2, and a `y` case acts along the pattern's
/// angle like its `x` one.
pub(super) const ASCE722_CASES: [u8; 12] = [1, 1, 2, 2, 2, 2, 3, 3, 4, 4, 4, 4];

/// `WIND "p" "ASCE 7-16" | "ASCE 7-22" EXPOSUREFROM "DIAPHRAGMS" | "AREAS" ...`:
/// `USERCP "No"` or `WINDWARDCP`, `LEEWARDCP`; `TOPSTORY`, `BOTTOMSTORY`, `PARAPETHEIGHT`,
/// `SPEED` (mph), `EXPOSURE`, `KE`, `KZT`, `GUSTFACTOR`, `KD`, and with exposure from the diaphragms `CASE` (a
/// number or `ALL`), `E1`, `E2`. The angle follows in `WINDEXPOSURE`, the areas' coefficients in `AREALOAD ...
/// TYPE "WINDPRESS"`; the settings are checked once those are read ([`finish`]). ASCE 7-22 wind with the user's
/// pressure coefficients is left out: its text keeps one pair, not the two the pattern has.
fn code_wind(ctx: &mut Ctx, rec: &mut Rec, pi: usize, auto: AutoLoad) {
    let name = ctx.model.load_patterns[pi].id.0.clone();
    let edition = if auto == AutoLoad::Asce722 {
        "ASCE 7-22"
    } else {
        "ASCE 7-16"
    };
    if ctx.model.load_patterns[pi].kind != PatternType::Wind {
        unknown_here(
            ctx,
            rec,
            "",
            &name,
            "automatic wind loads on a pattern that is not of type Wind: left out",
        );
        rec.take_all();
        return;
    }
    let mut why: Vec<String> = Vec::new();
    let exposure_from = match rec.choose("EXPOSUREFROM", &mut ctx.report) {
        Some("AREAS") => ExposureFrom::Areas,
        Some(_) => ExposureFrom::Diaphragms,
        None => {
            why.push("no EXPOSUREFROM \"DIAPHRAGMS\" or \"AREAS\"".into());
            ExposureFrom::Diaphragms
        }
    };
    let _ = rec.choose("USERCP", &mut ctx.report);
    let (units, report) = (&ctx.units, &mut ctx.report);
    let mut num = |k: &str| rec.take_number(k, units, report);
    let (cp_windward, cp_leeward) = (num("WINDWARDCP"), num("LEEWARDCP"));
    let parapet = num("PARAPETHEIGHT").unwrap_or(0.0);
    let speed = num("SPEED");
    let (ke, kzt, gust, kd) = (num("KE"), num("KZT"), num("GUSTFACTOR"), num("KD"));
    let (e1, e2) = (num("E1"), num("E2"));
    let exposure = match rec.choose("EXPOSURE", &mut ctx.report) {
        Some("B") => Exposure::B,
        Some("C") => Exposure::C,
        Some("D") => Exposure::D,
        // Terrain A is KDS 41 12 00's.
        Some(v) => {
            unknown_here(
                ctx,
                rec,
                "EXPOSURE",
                v,
                "not an exposure category of ASCE 7: the pattern's automatic loads are left out",
            );
            why.push(String::new());
            Exposure::C
        }
        None => {
            why.push("no exposure category B, C or D".into());
            Exposure::C
        }
    };
    let case = rec.take_text("CASE");
    let top_story = lateral_story(ctx, rec, "TOPSTORY", &mut why);
    let bottom_story = lateral_story(ctx, rec, "BOTTOMSTORY", &mut why);
    let (case, all_cases) = match (exposure_from, case) {
        (ExposureFrom::Areas, None) => (1, false),
        (_, Some("ALL")) => (1, true),
        (_, Some(c)) => match (auto, c.parse::<usize>()) {
            (AutoLoad::Asce722, Ok(n @ 1..=12)) => (ASCE722_CASES[n - 1], false),
            (AutoLoad::Asce716, Ok(n @ 1..=4)) => (n as u8, false),
            _ => {
                unknown_here(
                    ctx,
                    rec,
                    "CASE",
                    c,
                    "the pattern's automatic loads are left out",
                );
                why.push(String::new());
                (1, false)
            }
        },
        (_, None) => {
            why.push("no CASE".into());
            (1, false)
        }
    };
    if auto == AutoLoad::Asce722 && (cp_windward.is_some() || cp_leeward.is_some()) {
        ctx.report.drop(
            "pattern.wind.user-cp",
            "ASCE 7-22 wind loads with the user's pressure coefficients",
            "the text keeps one pair, not the pattern's two: the pattern has no automatic loads",
            Some(&name),
        );
        return;
    }
    let missing: Vec<&str> = [
        ("SPEED", speed),
        ("KE", ke),
        ("KZT", kzt),
        ("GUSTFACTOR", gust),
        ("KD", kd),
    ]
    .iter()
    .filter(|(_, v)| v.is_none())
    .map(|(k, _)| *k)
    .collect();
    if !missing.is_empty() {
        why.push(format!("{} missing", missing.join(", ")));
    }
    if !why.is_empty() {
        left_out(ctx, &name, &format!("{edition} wind loads"), why);
        ctx.report.drop(
            "pattern.wind.settings",
            &format!("{edition} wind settings OSAB cannot read (the unknowns and notes say which)"),
            "the pattern has no automatic loads",
            Some(&name),
        );
        return;
    }
    let code = WindCode {
        angle: 0.0,
        case,
        e1: e1.unwrap_or(0.15),
        e2: e2.unwrap_or(0.15),
        all_cases,
        speed: speed.unwrap_or(0.0),
        exposure,
        kzt: kzt.unwrap_or(1.0),
        ke: ke.unwrap_or(1.0),
        gust: gust.unwrap_or(0.85),
        kd: kd.unwrap_or(0.85),
        importance: 1.0,
        flexible: false,
        damping: 0.01,
        top_story,
        bottom_story,
        parapet,
        cp_windward,
        cp_leeward,
        cp_windward_second: None,
        cp_leeward_second: None,
        widths: Vec::new(),
        exposure_from,
        area_cp: Vec::new(),
        standard: WindStandard::default(),
        ..WindCode::default()
    };
    let p = &mut ctx.model.load_patterns[pi];
    p.auto = Some(auto);
    p.wind = Some(code);
}

/// The note that names the KDS 41 12 00 wind patterns read without `KZT`.
const NO_KZT: &str =
    "KDS 41 12 00 wind patterns without KZT (the ETABS text leaves Kzt out), read with Kzt 1:";

/// `WIND "p" "KDS 41 12 00:2022" EXPOSUREFROM "DIAPHRAGMS" ... TOPSTORY BOTTOMSTORY [PARAPETHEIGHT] DIRECTION "X" |
/// "Y" METHODS "G" SRGIDITY "R" | "F" BLDGCLASS "M" V0 CE IW KD [KZT] EXPOSURE "A" to "D" BETASOURCE "P" GDSOURCE
/// "P" DRG1 DRG2 DRG3 DRA1 DRA2 DRA3 RHT XWIDTH YWIDTH`:
/// the wind along X or Y (angle 0 or 90; the `WINDEXPOSURE` sets' angles
/// are always 0 and 90), the along-wind, across-wind and torsional damping in `DRG1`, `DRG2`, `DRG3`, `KZT` when
/// written (the program's own text leaves it out); the simplified procedure (`METHODS "S"`, `CE` the program's list
/// position: 0, 1, 2 for 1, 1.5, 2), a high-rise building (`BLDGCLASS "H"`) with `CONSIDERACROSSWIND`,
/// `CONSIDERTORSIONWIND` and the scale factors `SFD`, `SFL`, `SFT`, the user's GD (`GDSOURCE "U"`, `GDUSER`) and beta
/// (`BETASOURCE "U"`, `BETAUSER` when written: the program's own text has none), the user's height, widths and
/// frequencies (`RHUSER`, `XWUSER`, `YWUSER`, `NOXUSER`, `NOYUSER`; `RHT`, `XWIDTH`, `YWIDTH` where they differ from OSAB's own, see `kds_widths`). The
/// pressure coefficients are the program's results: OSAB works them out.
fn kds_wind(ctx: &mut Ctx, rec: &mut Rec, pattern_index: usize) {
    let name = ctx.model.load_patterns[pattern_index].id.0.clone();
    if ctx.model.load_patterns[pattern_index].kind != PatternType::Wind {
        unknown_here(
            ctx,
            rec,
            "",
            &name,
            "automatic wind loads on a pattern that is not of type Wind: left out",
        );
        rec.take_all();
        return;
    }
    let mut reasons: Vec<String> = Vec::new();
    let exposure_from = kds_wind_exposure_source(ctx, rec, &mut reasons);
    let simplified = kds_wind_switch(rec, &mut reasons, "METHODS", "G", "S");
    let high_rise = kds_wind_switch(rec, &mut reasons, "BLDGCLASS", "M", "H");
    let uses_user_exponent = kds_wind_switch(rec, &mut reasons, "BETASOURCE", "P", "U");
    let uses_user_gust = kds_wind_switch(rec, &mut reasons, "GDSOURCE", "P", "U");

    let (angle, flexible) = kds_wind_axis_and_rigidity(ctx, rec, &mut reasons);

    // The optional response flags are set only by a Yes value.
    let yes = |rec: &mut Rec, key: &str| {
        rec.take_text(key)
            .is_some_and(|value| value.eq_ignore_ascii_case("yes"))
    };
    let (across, torsion) = (
        yes(rec, "CONSIDERACROSSWIND"),
        yes(rec, "CONSIDERTORSIONWIND"),
    );
    let wind_response = yes(rec, "WINDRESPONSE");
    // Read the numeric fields in order because reading them can add to the report.
    let (units, report) = (&ctx.units, &mut ctx.report);
    let mut read_number = |key: &str| rec.take_number(key, units, report);
    for key in ["WINDWARDCP", "LEEWARDCP"] {
        let _ = read_number(key);
    }
    let ce_index = read_number("CE");
    let solidity = read_number("SGRATIO");
    let reference_height = read_number("RHT");
    let scales = (read_number("SFD"), read_number("SFL"), read_number("SFT"));
    let widths = (read_number("XWIDTH"), read_number("YWIDTH"));
    // The user's height and widths.
    let user_dimensions = (
        read_number("RHUSER"),
        read_number("XWUSER"),
        read_number("YWUSER"),
    );
    let frequencies = (read_number("NOXUSER"), read_number("NOYUSER"));
    let (gd, beta) = (read_number("GDUSER"), read_number("BETAUSER"));
    let parapet = read_number("PARAPETHEIGHT").unwrap_or(0.0);
    let (speed, importance, kd, kzt) = (
        read_number("V0"),
        read_number("IW"),
        read_number("KD"),
        read_number("KZT"),
    );
    let damping = read_number("DRG1");
    let (damping_across, damping_torsion) = (read_number("DRG2"), read_number("DRG3"));
    let acceleration_damping = [
        read_number("DRA1"),
        read_number("DRA2"),
        read_number("DRA3"),
    ];
    let ce = match (simplified, ce_index) {
        (false, _) => 1.0,
        (true, Some(index)) if [0.0, 1.0, 2.0].contains(&index) => [1.0, 1.5, 2.0][index as usize],
        (true, value) => {
            reasons.push(format!("CE {v:?}: not the list's 0, 1 or 2", v = value));
            1.0
        }
    };
    if uses_user_gust && gd.is_none() {
        reasons.push("GDSOURCE \"U\" without GDUSER".into());
    }
    if uses_user_exponent && beta.is_none() {
        ctx.report.note(format!(
            "pattern {name}: the user's mode shape exponent (BETASOURCE \"U\") has no value in the text (the program that wrote the file \
             writes none): OSAB works it out from the modal case"
        ));
    }
    let exposure = kds_wind_terrain(ctx, rec, &mut reasons);
    let top_story = lateral_story(ctx, rec, "TOPSTORY", &mut reasons);
    let bottom_story = lateral_story(ctx, rec, "BOTTOMSTORY", &mut reasons);
    let missing: Vec<&str> = [("V0", speed), ("IW", importance), ("KD", kd)]
        .iter()
        .filter(|(_, value)| value.is_none())
        .map(|(key, _)| *key)
        .collect();
    if !missing.is_empty() {
        reasons.push(format!("{} missing", missing.join(", ")));
    }
    if flexible && damping.is_none() {
        reasons.push("a flexible building without DRG1".into());
    }
    if !reasons.is_empty() {
        left_out(ctx, &name, "KDS 41 12 00 wind loads", reasons);
        ctx.report.drop(
            "pattern.wind.kds.settings",
            "KDS 41 12 00 wind settings OSAB cannot read (the unknowns and notes say which)",
            "the pattern has no automatic loads",
            Some(&name),
        );
        return;
    }
    report_kds_wind_defaults(
        ctx,
        &name,
        wind_response,
        acceleration_damping,
        simplified,
        ce,
        kzt,
    );
    // Assemble and attach the wind code only after the required fields have been checked.
    let wind_code = WindCode {
        angle,
        case: 1,
        e1: 0.15,
        e2: 0.15,
        all_cases: false,
        speed: speed.unwrap_or(0.0),
        exposure,
        kzt: kzt.unwrap_or(1.0),
        ke: 1.0,
        gust: 0.85,
        kd: kd.unwrap_or(1.0),
        importance: importance.unwrap_or(1.0),
        flexible: flexible && !simplified,
        damping: if flexible {
            damping.unwrap_or(0.01)
        } else {
            0.01
        },
        high_rise: high_rise && !simplified,
        across: across && !simplified,
        torsion: torsion && high_rise && !simplified,
        damping_across: damping_across.unwrap_or(0.01),
        damping_torsion: damping_torsion.unwrap_or(0.01),
        solidity: solidity.filter(|_| exposure_from.frames()),
        response: wind_response,
        damping_accel: acceleration_damping[0].unwrap_or(0.01),
        damping_accel_across: acceleration_damping[1].unwrap_or(0.01),
        damping_accel_torsion: acceleration_damping[2].unwrap_or(0.01),
        scale_along: if high_rise {
            scales.0.unwrap_or(1.0)
        } else {
            1.0
        },
        scale_across: if high_rise {
            scales.1.unwrap_or(1.0)
        } else {
            1.0
        },
        scale_torsion: if high_rise {
            scales.2.unwrap_or(1.0)
        } else {
            1.0
        },
        simplified,
        ce,
        gd: gd.filter(|_| uses_user_gust && !simplified),
        beta: beta.filter(|_| uses_user_exponent),
        height: user_dimensions.0,
        width: user_dimensions.1,
        depth: user_dimensions.2,
        frequency_x: frequencies.0,
        frequency_y: frequencies.1,
        top_story,
        bottom_story,
        parapet,
        cp_windward: None,
        cp_leeward: None,
        cp_windward_second: None,
        cp_leeward_second: None,
        widths: Vec::new(),
        exposure_from,
        area_cp: Vec::new(),
        standard: WindStandard::default(),
    };
    let pattern = &mut ctx.model.load_patterns[pattern_index];
    pattern.auto = Some(AutoLoad::KdsWind);
    pattern.wind = Some(wind_code);
    if let (Some(width), Some(depth)) = widths {
        ctx.kds_widths
            .push((pattern_index, width, depth, reference_height));
    }
}

/// Read where the wind takes its exposure from and record missing or unsupported choices.
fn kds_wind_exposure_source(
    ctx: &mut Ctx,
    rec: &mut Rec,
    reasons: &mut Vec<String>,
) -> ExposureFrom {
    match rec.choose("EXPOSUREFROM", &mut ctx.report) {
        Some("DIAPHRAGMS") => ExposureFrom::Diaphragms,
        Some("AREAS") => ExposureFrom::Areas,
        Some("FRAMES") => ExposureFrom::Frames,
        Some("AREASANDFRAMES") => ExposureFrom::AreasAndFrames,
        Some(value) => {
            reasons.push(format!(
                "exposure from {} (not built for KDS 41 12 00)",
                value.to_lowercase()
            ));
            ExposureFrom::Diaphragms
        }
        None => {
            reasons.push("no EXPOSUREFROM \"DIAPHRAGMS\" or \"AREAS\"".into());
            ExposureFrom::Diaphragms
        }
    }
}

/// A setting of two values: (the first's, the second's) flag; another value is said in the note.
fn kds_wind_switch(
    rec: &mut Rec,
    reasons: &mut Vec<String>,
    key: &str,
    first: &str,
    second: &str,
) -> bool {
    match rec.take_text(key) {
        Some(value) if value == first => false,
        Some(value) if value == second => true,
        Some(value) => {
            reasons.push(format!(
                "{key} \"{v}\": not {a} or {b}",
                v = value,
                a = first,
                b = second
            ));
            false
        }
        None => {
            reasons.push(format!("no {key}"));
            false
        }
    }
}

/// Resolve the wind axis and flexibility because the text uses two choices for each.
fn kds_wind_axis_and_rigidity(
    ctx: &mut Ctx,
    rec: &mut Rec,
    reasons: &mut Vec<String>,
) -> (f64, bool) {
    let angle = match rec.take_text("DIRECTION") {
        Some("X") => 0.0,
        Some("Y") => 90.0,
        Some(value) => {
            unknown_here(
                ctx,
                rec,
                "DIRECTION",
                value,
                "the pattern's automatic loads are left out",
            );
            reasons.push(String::new());
            0.0
        }
        None => {
            reasons.push("no DIRECTION".into());
            0.0
        }
    };
    let flexible = match rec.take_text("SRGIDITY") {
        Some("R") => false,
        Some("F") => true,
        Some(value) => {
            unknown_here(
                ctx,
                rec,
                "SRGIDITY",
                value,
                "the pattern's automatic loads are left out",
            );
            reasons.push(String::new());
            false
        }
        None => {
            reasons.push("no SRGIDITY".into());
            false
        }
    };
    (angle, flexible)
}

/// Read the terrain class and record a rejection reason when the class is missing.
fn kds_wind_terrain(ctx: &mut Ctx, rec: &mut Rec, reasons: &mut Vec<String>) -> Exposure {
    match rec.choose("EXPOSURE", &mut ctx.report) {
        Some("A") => Exposure::A,
        Some("B") => Exposure::B,
        Some("C") => Exposure::C,
        Some("D") => Exposure::D,
        _ => {
            reasons.push("no terrain A, B, C or D".into());
            Exposure::C
        }
    }
}

/// Report the damping, simplified exposure and topographic defaults of a valid pattern.
fn report_kds_wind_defaults(
    ctx: &mut Ctx,
    name: &str,
    wind_response: bool,
    acceleration_damping: [Option<f64>; 3],
    simplified: bool,
    ce: f64,
    kzt: Option<f64>,
) {
    if !wind_response
        && acceleration_damping
            .iter()
            .flatten()
            .any(|&damping| damping != 0.01)
    {
        ctx.report.ignore(
            "pattern.wind.kds.damping",
            "the damping ratios for the peak acceleration (DRA1 to DRA3) without the wind response: no effect",
            1,
        );
    }
    if simplified && ce == 1.0 {
        ctx.report.note(format!(
            "pattern {name}: KDS 41 12 00 simplified wind with Ce 1 (CE 0 in the text): the program that wrote the file gives it no loads \
             (it takes the list's position for Ce); OSAB uses Ce 1"
        ));
    }
    if kzt.is_none() {
        match ctx
            .report
            .notes
            .iter_mut()
            .find(|note| note.starts_with(NO_KZT))
        {
            Some(note) => note.push_str(&format!(", {name}")),
            None => ctx.report.note(format!("{NO_KZT} {name}")),
        }
    }
}

/// `WINDEXPOSURE "p" "SET" "1" ANGLE a`: a code wind pattern's angle (the first set; another is reported).
/// User wind loads write `WINDEXPOSURE "p" ANGLE a` and do not use it. A record with the user's exposure widths
/// leaves the pattern's automatic loads out: the program writes one width of them.
pub(super) fn wind_exposure(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(3);
    let Some(pi) = lateral_pattern(ctx, rec) else {
        rec.take_all();
        return;
    };
    let name = ctx.model.load_patterns[pi].id.0.clone();
    rec.object = Some(name.clone());
    if ctx.model.load_patterns[pi].auto == Some(AutoLoad::KdsWind) {
        kds_exposure(ctx, rec, pi);
        return;
    }
    if rec.has("WIDTH") || rec.has("STORY") {
        rec.take_all();
        let p = &mut ctx.model.load_patterns[pi];
        if p.wind.take().is_some() {
            p.auto = None;
            ctx.report.drop(
                "pattern.wind.widths",
                "wind loads with the user's exposure widths",
                "the text keeps one width of them: the \
                 pattern has no automatic loads",
                Some(&name),
            );
        }
        return;
    }
    let angle = rec.take_number("ANGLE", &ctx.units, &mut ctx.report);
    let set = (rec.pos_text(1) == Some("SET")).then(|| rec.pos_text(2).unwrap_or(""));
    let p = &mut ctx.model.load_patterns[pi];
    match (&mut p.wind, set) {
        (Some(w), Some("1")) => w.angle = angle.unwrap_or(0.0),
        (Some(_), _) => ctx.report.drop(
            "pattern.wind.sets",
            "wind exposure sets after the first",
            "only the first set's angle is read: the others are left out",
            Some(&name),
        ),
        (None, _) => ctx.report.ignore(
            "pattern.wind.exposure",
            "the exposure of user wind loads (or of code wind loads left out): no effect",
            1,
        ),
    }
}

/// A KDS 41 12 00 wind pattern's `WINDEXPOSURE "p" "SET" "1" | "2" [ANGLE a] [STORY "s" DIAPH "d" WIDTH w DEPTH d
/// XLOC x YLOC y]`: the sets are written at 0 and 90 degrees (the wind's direction is its
/// `DIRECTION`); the rows of the set at the wind's own angle (set 1 for X, 2 for Y) are the user's exposure widths
/// per story and diaphragm, the other set's rows have no effect.
fn kds_exposure(ctx: &mut Ctx, rec: &mut Rec, pi: usize) {
    let set = rec.pos_text(2).unwrap_or("").to_string();
    let _ = rec.take_number("ANGLE", &ctx.units, &mut ctx.report);
    if !rec.has("STORY") {
        rec.take_all();
        ctx.report.ignore(
            "pattern.wind.kds.exposure",
            "the exposure sets of KDS 41 12 00 wind (written at 0 and 90 degrees: the wind's direction is its \
             DIRECTION)",
            1,
        );
        return;
    }
    let story = rec.take_text("STORY");
    let diaphragm = rec.take_text("DIAPH");
    let (units, report) = (&ctx.units, &mut ctx.report);
    let mut num = |k: &str| rec.take_number(k, units, report);
    let (width, depth, x, y) = (num("WIDTH"), num("DEPTH"), num("XLOC"), num("YLOC"));
    rec.take_all();
    let p = &mut ctx.model.load_patterns[pi];
    let Some(w) = p.wind.as_mut() else {
        return;
    };
    let own = if (w.angle - 90.0).abs() < 1e-6 {
        "2"
    } else {
        "1"
    };
    if set != own {
        ctx.report.ignore(
            "pattern.wind.kds.exposure-other",
            "KDS 41 12 00 exposure widths of the set at the other angle: no effect",
            1,
        );
        return;
    }
    match (story, diaphragm, width, depth) {
        (Some(s), Some(d), Some(width), Some(depth)) => {
            w.widths.push(osab_solver::wind::ExposureWidth {
                story: Id(s.to_string()),
                diaphragm: Id(d.to_string()),
                width,
                depth,
                x: x.unwrap_or(0.0),
                y: y.unwrap_or(0.0),
            })
        }
        _ => {
            let pattern = p.id.0.clone();
            ctx.report.drop(
                "pattern.wind.kds.widths",
                "a KDS 41 12 00 exposure width without its story, diaphragm, width or depth",
                "left out",
                Some(&pattern),
            );
        }
    }
}

/// `AREALOAD "a" "story" TYPE "WINDPRESS" WINDWARD "YES" | "NO" LC "p" CP c`: the area's pressure coefficient in a
/// code wind pattern with exposure from areas (windward: q at each corner's height; leeward: qh).
fn wind_pressure(ctx: &mut Ctx, rec: &mut Rec, ai: usize) {
    let Some(pi) = pattern_of(ctx, rec) else {
        rec.take_all();
        return;
    };
    let face = match rec.choose("WINDWARD", &mut ctx.report) {
        Some("NO") => Face::Leeward,
        _ => Face::Windward,
    };
    let cp = rec
        .take_number("CP", &ctx.units, &mut ctx.report)
        .unwrap_or(0.0);
    let area = ctx.model.areas[ai].id.clone();
    let p = &mut ctx.model.load_patterns[pi];
    match &mut p.wind {
        Some(w) if w.exposure_from.areas() => w.area_cp.push(AreaCp { area, cp, face }),
        // The extra file's generated loads of the pattern stand for its pressures.
        _ if ctx.extra_patterns.contains(&pi) => ctx.report.ignore(
            "area-load.wind.extra",
            "wind pressure coefficients of a pattern whose generated loads come from the extra file",
            1,
        ),
        _ => {
            let pattern = p.id.0.clone();
            ctx.report.drop(
                "area-load.wind.no-pattern",
                "wind pressure coefficients of a pattern without automatic wind loads from areas",
                "left out (the pattern's automatic loads were left out, or it has none from areas)",
                Some(&pattern),
            );
        }
    }
}

/// After every record: a seismic pattern whose period comes from the modes needs the modal case; without
/// one (none in the file, or not converted) its automatic loads are left out and reported.
/// A pattern of a code OSAB does not build whose generated loads the extra file holds: they are placed at the
/// end ([`extra_loads`]). The pattern must be of the extra's kind (Seismic or Wind) and the file must hold some
/// of its loads (none, as after a run that did not finish: the pattern is dropped as without the file).
fn from_extra(ctx: &mut Ctx, pi: usize, kind: PatternType) -> bool {
    let p = &ctx.model.load_patterns[pi];
    let kind_name = if kind == PatternType::Seismic {
        "Seismic"
    } else {
        "Wind"
    };
    let given = ctx
        .extra
        .as_ref()
        .and_then(|e| e.pattern(&p.id.0))
        .is_some_and(|e| e.kind == kind_name && p.kind == kind && !e.loads.is_empty());
    if given && !ctx.extra_patterns.contains(&pi) {
        ctx.extra_patterns.push(pi);
    }
    given
}

/// The generated loads of the extra file's patterns ([`crate::extra::pattern_loads`]): joint loads at text
/// joints (single-step patterns), else user story loads at their points (the pattern then `user-seismic` or
/// `user-wind`, at coordinates, into the floor on a semi-rigid diaphragm). The text's own joint loads on a
/// seismic pattern or a wind of several steps are left out: the program does not apply
/// them. On a single-step wind it does; the generated loads then hold them in some models and not in others: a text joint load
/// equal to a generated one at its joint is left out as held already.
/// A pattern of a code OSAB builds whose settings the import left out in part or whole (a drop of a
/// `pattern.seismic.*` or `pattern.wind.*` rule on it, or its wind pressure coefficients): with the extra file's
/// loads for it, those stand for OSAB's own (the drops taken back, a note naming the pattern and what was left
/// out). Without the extra file the pattern stays as the import made it.
fn inexact_patterns(ctx: &mut Ctx, extra: &crate::extra::Extra) {
    let left = |r: &str| {
        ((r.starts_with("pattern.seismic.") || r.starts_with("pattern.wind."))
            && !r.ends_with(".code")
            && !r.starts_with("pattern.seismic.user"))
            || r == "area-load.wind.no-pattern"
    };
    let mut taken: Vec<(usize, Vec<String>)> = Vec::new();
    for (pi, p) in ctx.model.load_patterns.iter().enumerate() {
        let kind = match p.kind {
            PatternType::Seismic => "Seismic",
            PatternType::Wind => "Wind",
            _ => continue,
        };
        if ctx.extra_patterns.contains(&pi)
            || !extra
                .pattern(&p.id.0)
                .is_some_and(|e| e.kind == kind && !e.loads.is_empty())
        {
            continue;
        }
        let rules = ctx.report.drops_on(&p.id.0, left);
        if !rules.is_empty() {
            taken.push((pi, rules));
        }
    }
    for (pi, rules) in taken {
        let p = &mut ctx.model.load_patterns[pi];
        let name = p.id.0.clone();
        p.auto = None;
        p.seismic = None;
        p.seismic_spectrum = None;
        p.wind = None;
        p.wind_loads.clear();
        let what: Vec<String> = rules
            .iter()
            .map(|r| {
                let w = ctx
                    .report
                    .not_converted
                    .iter()
                    .find(|d| &d.rule == r)
                    .map_or(String::new(), |d| d.what.clone());
                format!("{w} [{r}]")
            })
            .collect();
        for r in &rules {
            ctx.report.undrop(r, &name);
        }
        ctx.report.note(format!(
            "pattern {name}: OSAB's own loads would leave out {}: the extra file's generated loads stand for them",
            what.join("; ")
        ));
        ctx.extra_patterns.push(pi);
    }
}

/// Two joint loads at the same joint with the same six values (to round-off of the larger).
fn same_load(a: &osab_solver::model::NodeLoad, b: &osab_solver::model::NodeLoad) -> bool {
    let u = [a.fx, a.fy, a.fz, a.mx, a.my, a.mz];
    let v = [b.fx, b.fy, b.fz, b.mx, b.my, b.mz];
    let peak = u.iter().chain(&v).fold(0.0_f64, |m, x| m.max(x.abs()));
    a.node == b.node && peak > 0.0 && u.iter().zip(&v).all(|(x, y)| (x - y).abs() <= 1e-9 * peak)
}

pub(super) fn extra_loads(ctx: &mut Ctx) {
    let Some(mut extra) = ctx.extra.take() else {
        return;
    };

    rename_extra_stories(ctx, &mut extra);
    inexact_patterns(ctx, &extra);
    let placed = place_extra_loads(ctx, &extra);
    for (pattern_index, extra_pattern, placed) in placed {
        apply_extra_loads(ctx, pattern_index, extra_pattern, placed);
    }
    report_unused_extra_patterns(ctx, &extra);
    ctx.extra = Some(extra);
}

/// A multi-tower model: the program names the stories "tower-story", read as the merged story.
fn rename_extra_stories(ctx: &Ctx, extra: &mut crate::extra::Extra) {
    if !ctx.tower_stories.is_empty() {
        for load in extra
            .patterns
            .iter_mut()
            .flat_map(|pattern| pattern.loads.iter_mut())
        {
            if let Some(names) = load.story.as_mut().and_then(|story| {
                ctx.tower_stories
                    .get(story.as_str())
                    .map(|merged| (story, merged))
            }) {
                *names.0 = names.1.clone();
            }
        }
    }
}

/// Place each selected pattern using the model geometry before appending loads to it.
fn place_extra_loads<'a>(
    ctx: &Ctx,
    extra: &'a crate::extra::Extra,
) -> Vec<(usize, &'a crate::extra::Pattern, crate::extra::Placed)> {
    let model = &ctx.model;
    let index: std::collections::HashMap<&Id, usize> = model
        .nodes
        .iter()
        .enumerate()
        .map(|(index, node)| (&node.id, index))
        .collect();
    // A joint's diaphragm: its own, else a floor's through it.
    // Of several such floors, the first in the model's order.
    let mut diaphragms_by_joint: std::collections::HashMap<&Id, &Id> =
        std::collections::HashMap::new();
    for area in &model.areas {
        if let Some(diaphragm) = &area.diaphragm {
            for node in &area.nodes {
                diaphragms_by_joint.entry(node).or_insert(diaphragm);
            }
        }
    }
    let diaphragm_of = |id: &Id| {
        model.nodes[index[id]].diaphragm.clone().or_else(|| {
            diaphragms_by_joint
                .get(id)
                .map(|diaphragm| (*diaphragm).clone())
        })
    };
    let tolerance = osab_solver::diaphragm::tolerance(model);
    let story_z = |story: &str| {
        model
            .stories
            .iter()
            .find(|level| level.id.0 == story)
            .map(|level| level.z)
    };
    let joint = |label: &str, story: &str| {
        let story_index = *ctx.story_index.get(story)?;
        let id = ctx.geo.joints.get(&(label.to_string(), story_index))?;
        let node = &model.nodes[*index.get(id)?];
        Some(crate::extra::Joint {
            node: id.clone(),
            diaphragm: diaphragm_of(id),
            x: node.x,
            y: node.y,
        })
    };
    let diaphragms = |story: &str| {
        let Some(z) = story_z(story) else {
            return Vec::new();
        };
        let mut diaphragms: Vec<Id> = Vec::new();
        for node in model
            .nodes
            .iter()
            .filter(|node| (node.z - z).abs() <= tolerance)
        {
            if let Some(diaphragm) = diaphragm_of(&node.id) {
                if !diaphragms.contains(&diaphragm) {
                    diaphragms.push(diaphragm);
                }
            }
        }
        diaphragms
    };
    // What lies at a point of a story: a level floor (not an opening) of one diaphragm with the point inside it
    // or on its edge; else an area's edge or a frame between two joints at the story through the point.
    let at_story_height = |id: &Id, z: f64| (model.nodes[index[id]].z - z).abs() <= tolerance;
    let coordinates = |id: &Id| (model.nodes[index[id]].x, model.nodes[index[id]].y);
    // Where (x, y) lies on the segment from start to end: its fraction from start, when within the tolerance of it.
    let on_segment = |(x, y): (f64, f64), start: (f64, f64), end: (f64, f64)| {
        let (delta_x, delta_y) = (end.0 - start.0, end.1 - start.1);
        let squared_length = delta_x * delta_x + delta_y * delta_y;
        if squared_length <= tolerance * tolerance {
            return None;
        }
        let fraction =
            (((x - start.0) * delta_x + (y - start.1) * delta_y) / squared_length).clamp(0.0, 1.0);
        ((x - start.0 - fraction * delta_x).hypot(y - start.1 - fraction * delta_y) <= tolerance)
            .then_some(fraction)
    };
    let under = |story: &str, x: f64, y: f64| {
        use crate::extra::Under;
        let Some(z) = story_z(story) else {
            return Under::Nothing;
        };
        let mut covering_diaphragms: Vec<&Id> = Vec::new();
        for area in model
            .areas
            .iter()
            .filter(|area| !area.opening && area.nodes.len() >= 3)
        {
            let Some(diaphragm) = &area.diaphragm else {
                continue;
            };
            if !area.nodes.iter().all(|node| at_story_height(node, z)) {
                continue;
            }
            let polygon: Vec<(f64, f64)> = area.nodes.iter().map(coordinates).collect();
            let mut inside = false;
            let mut on_edge = false;
            for (index, &start) in polygon.iter().enumerate() {
                let end = polygon[(index + 1) % polygon.len()];
                on_edge |= on_segment((x, y), start, end).is_some();
                if (start.1 > y) != (end.1 > y)
                    && x < (end.0 - start.0) * (y - start.1) / (end.1 - start.1) + start.0
                {
                    inside = !inside;
                }
            }
            if (inside || on_edge) && !covering_diaphragms.contains(&diaphragm) {
                covering_diaphragms.push(diaphragm);
            }
        }
        if let [diaphragm] = covering_diaphragms.as_slice() {
            return Under::Floor((*diaphragm).clone());
        }
        if !covering_diaphragms.is_empty() {
            return Under::Nothing;
        }
        let edges = model
            .areas
            .iter()
            .filter(|area| !area.opening)
            .flat_map(|area| {
                (0..area.nodes.len()).map(|index| {
                    (
                        &area.nodes[index],
                        &area.nodes[(index + 1) % area.nodes.len()],
                    )
                })
            })
            .chain(
                model
                    .frames
                    .iter()
                    .map(|frame| (&frame.nodes[0], &frame.nodes[1])),
            );
        for (start, end) in edges {
            if at_story_height(start, z) && at_story_height(end, z) {
                if let Some(fraction) = on_segment((x, y), coordinates(start), coordinates(end)) {
                    return Under::Edge(start.clone(), end.clone(), fraction);
                }
            }
        }
        Under::Nothing
    };
    ctx.extra_patterns
        .iter()
        .filter_map(|&pattern_index| {
            let extra_pattern = extra.pattern(&model.load_patterns[pattern_index].id.0)?;
            Some((
                pattern_index,
                extra_pattern,
                crate::extra::pattern_loads(extra_pattern, &joint, &diaphragms, &under),
            ))
        })
        .collect()
}

/// Reconcile the text loads with the placed loads before adding them to their pattern.
fn apply_extra_loads(
    ctx: &mut Ctx,
    pattern_index: usize,
    extra_pattern: &crate::extra::Pattern,
    placed: crate::extra::Placed,
) {
    let pattern = &mut ctx.model.load_patterns[pattern_index];
    let name = pattern.id.0.clone();
    let kind = if pattern.kind == PatternType::Seismic {
        "seismic"
    } else {
        "wind"
    };
    if pattern.kind == PatternType::Seismic && !pattern.node_loads.is_empty() {
        pattern.node_loads.clear();
        ctx.report.drop(
            "extra.seismic.own-loads",
            "joint loads of the text on a seismic pattern whose loads come from the extra file",
            "left out: the program that wrote the file does not apply them",
            Some(&name),
        );
    }
    // A wind of several steps: the program applies none of the text's joint loads either (the real model
    // 07: each step's base reactions are the generated loads alone).
    if pattern.kind == PatternType::Wind
        && extra_pattern.steps > 1
        && !pattern.node_loads.is_empty()
    {
        pattern.node_loads.clear();
        ctx.report.drop(
            "extra.wind.own-loads",
            "joint loads of the text on a wind pattern of several steps whose loads come from the extra file",
            "left out: the program that wrote the file does not apply them",
            Some(&name),
        );
    }
    // A single-step pattern: the generated loads may hold the text's own joint loads already (the same six
    // values at the same joint, a real model); those copies of the text are left out.
    if extra_pattern.steps <= 1 && !pattern.node_loads.is_empty() {
        let mut used = vec![false; placed.node_loads.len()];
        let before = pattern.node_loads.len();
        pattern.node_loads.retain(|load| {
            let matching_index = placed
                .node_loads
                .iter()
                .enumerate()
                .position(|(index, generated)| !used[index] && same_load(load, generated));
            if let Some(index) = matching_index {
                used[index] = true;
            }
            matching_index.is_none()
        });
        let count = before - pattern.node_loads.len();
        if count > 0 {
            ctx.report.ignore(
                "extra.own-loads.in-rows",
                "joint loads of the text that the extra file's generated loads hold already",
                count,
            );
            ctx.report.note(format!(
                "pattern {name}: {n} joint load(s) of the text left out: the extra file's generated loads \
                 hold them already (the same values at the same joint)",
                    n = count
            ));
        }
    }
    if pattern.frame_loads.len() + pattern.area_loads.len() > 0
        && (pattern.kind == PatternType::Seismic || extra_pattern.steps > 1)
    {
        ctx.report.note(format!(
            "pattern {name}: its frame and area loads in the text are kept beside the extra file's \
             loads (the program that wrote the file does not apply its joint loads)"
        ));
    }
    let (joints, stories) = (placed.node_loads.len(), placed.story_loads.len());
    pattern.node_loads.extend(placed.node_loads);
    if stories > 0 {
        pattern.auto = Some(if pattern.kind == PatternType::Seismic {
            AutoLoad::UserSeismic
        } else {
            AutoLoad::UserWind
        });
        pattern.wind_point = WindPoint::Coordinates;
        pattern.wind_semi_rigid = WindSemiRigid::Floor;
        pattern.wind_loads.extend(placed.story_loads);
    }
    ctx.report.note(format!(
        "pattern {name}: the automatic {kind} loads \"{}\" from the extra \
         file: {} step(s), {joints} joint loads, {stories} story loads at their points",
        extra_pattern.code, extra_pattern.steps
    ));
    for load in &placed.left {
        ctx.report.drop(
            "extra.load.unplaced",
            "generated loads of the extra file that fit no joint or story load",
            "left out (the notes say which)",
            Some(&name),
        );
        ctx.report.note(format!(
            "pattern {name}: a generated load left out: {l}",
            l = load
        ));
    }
}

/// The extra's patterns not used, by reason: OSAB builds their loads itself; their automatic loads were left
/// out for another reason (the notes and drops say which); the text has no such pattern; the file holds none.
/// The last reason (the file holds none) is checked first.
fn report_unused_extra_patterns(ctx: &mut Ctx, extra: &crate::extra::Extra) {
    let mut names_by_reason: [Vec<&str>; 4] = Default::default();
    for extra_pattern in &extra.patterns {
        let index = ctx
            .model
            .load_patterns
            .iter()
            .position(|pattern| pattern.id.0 == extra_pattern.name);
        if index.is_some_and(|pattern_index| ctx.extra_patterns.contains(&pattern_index)) {
            continue;
        }
        let reason_index = match index.map(|pattern_index| &ctx.model.load_patterns[pattern_index])
        {
            _ if extra_pattern.loads.is_empty() => 3,
            Some(pattern) if pattern.auto.is_some() => 0,
            Some(_) => 1,
            None => 2,
        };
        names_by_reason[reason_index].push(extra_pattern.name.as_str());
    }
    let reasons = [
        "OSAB builds their loads itself",
        "their automatic loads are left out (the notes say why)",
        "the text has no such pattern",
        "the file holds no loads of theirs",
    ];
    for (names, reason) in names_by_reason.iter().zip(reasons) {
        if !names.is_empty() {
            ctx.report.note(format!(
                "extra file: the generated loads of {} not used: {reason}",
                names.join(", ")
            ));
        }
    }
}

pub(super) fn finish(ctx: &mut Ctx) {
    // A notional load must follow a pattern of the file that is not notional itself.
    let bad: Vec<usize> = (0..ctx.model.load_patterns.len())
        .filter(|&i| {
            ctx.model.load_patterns[i]
                .notional
                .as_ref()
                .is_some_and(|n| {
                    !ctx.model
                        .load_patterns
                        .iter()
                        .any(|b| b.id == n.pattern && b.notional.is_none())
                })
        })
        .collect();
    for i in bad {
        let p = &mut ctx.model.load_patterns[i];
        p.notional = None;
        let name = p.id.0.clone();
        ctx.report.drop(
            "pattern.notional.base",
            "notional loads of a pattern the file does not define (or one notional itself)",
            "the pattern has no notional load",
            Some(&name),
        );
    }
    // Code wind loads, now with their angle and areas.
    let failed: Vec<(usize, String)> = ctx
        .model
        .load_patterns
        .iter()
        .enumerate()
        .filter_map(|(i, p)| {
            let mut c = p.wind.clone()?;
            c.standard = match p.auto {
                Some(AutoLoad::Asce722) => WindStandard::Asce722,
                Some(AutoLoad::KdsWind) => WindStandard::Kds41,
                _ => WindStandard::Asce716,
            };
            c.check(&ctx.model, &p.id.0).err().map(|e| (i, e))
        })
        .collect();
    for (i, e) in failed {
        let p = &mut ctx.model.load_patterns[i];
        p.auto = None;
        p.wind = None;
        let name = p.id.0.clone();
        ctx.report
            .note(format!("pattern {name}: wind loads left out: {e}"));
        ctx.report.drop(
            "pattern.wind.settings",
            "wind settings OSAB cannot read (the notes say which)",
            "the pattern has no automatic loads",
            Some(&name),
        );
    }
    kds_widths(ctx);
    if ctx.model.has_modal() {
        return;
    }
    for p in &mut ctx.model.load_patterns {
        if p.seismic_spectrum
            .as_ref()
            .is_some_and(|c| c.period == PeriodKind::Program)
        {
            p.auto = None;
            p.seismic_spectrum = None;
            ctx.report.drop(
                "pattern.seismic.no-modal",
                "seismic loads with the period from the modes, and no modal case in the model",
                "the period needs the modal case (not in the file, or not converted): the pattern has no \
                 automatic loads",
                Some(&p.id.0),
            );
            continue;
        }
        let program = p
            .seismic
            .as_ref()
            .is_some_and(|c| c.period == PeriodKind::Program);
        if !program {
            continue;
        }
        p.auto = None;
        if let Some(c) = p.seismic.take() {
            ctx.report.note(format!(
                "pattern {}: ASCE 7-16 seismic settings read but left out (no modal case): {}",
                p.id,
                settings_text(&c)
            ));
        }
        ctx.report.drop(
            "pattern.seismic.no-modal",
            "ASCE 7-16 seismic loads with the period from the modes, and no modal case in the model",
            "the period needs the modal case (not in the file, or not converted): the pattern has no automatic loads",
            Some(&p.id.0),
        );
    }
}

/// KDS 41 12 00 wind: the text's widths and height where they differ from OSAB's own (the stories' and diaphragms')
/// become the user's (`width`, `depth`, `height`), with a note: the program uses them (a typed height its across-wind and torsional loads).
/// Widths
/// of 0 (a pattern written from the program's table) are noted: the program gives no loads, OSAB uses its own.
fn kds_widths(ctx: &mut Ctx) {
    for (i, xw, yw, rht) in std::mem::take(&mut ctx.kds_widths) {
        let p = &ctx.model.load_patterns[i];
        let Some(w) = p
            .wind
            .as_ref()
            .filter(|_| p.auto == Some(AutoLoad::KdsWind))
        else {
            continue;
        };
        let near = |a: f64, b: f64| (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0);
        let (h, b, d) = osab_solver::wind::kds_dimensions(&ctx.model, w).unwrap_or((0.0, 0.0, 0.0));
        let name = p.id.0.clone();
        if xw <= 0.0 || yw <= 0.0 {
            ctx.report.note(format!(
                "pattern {name}: the text's KDS 41 12 00 widths are 0 (XWIDTH {xw}, YWIDTH {yw}): the program that wrote the file gives no \
                 loads; OSAB uses the diaphragms' ({b}, {d})"
            ));
            continue;
        }
        // The text's height and widths are the program's (typed in its window or its own): where they differ from
        // OSAB's, they are the user's (the program uses them in the coefficients).
        let set_widths = !(near(xw, b) && near(yw, d));
        let set_height = rht.is_some_and(|r| r > 0.0 && !near(r, h));
        let mut taken = Vec::new();
        if let Some(w) = ctx.model.load_patterns[i].wind.as_mut() {
            if set_widths && w.width.is_none() && w.depth.is_none() {
                w.width = Some(xw);
                w.depth = Some(yw);
                taken.push(format!(
                    "widths XWIDTH {xw}, YWIDTH {yw} (OSAB's own {b}, {d})"
                ));
            }
            if set_height && w.height.is_none() {
                w.height = rht;
                taken.push(format!(
                    "height RHT {} (OSAB's own {h})",
                    rht.unwrap_or(0.0)
                ));
            }
        }
        if !taken.is_empty() {
            ctx.report.note(format!(
                "pattern {name}: the text's KDS 41 12 00 {} read as the user's",
                taken.join(" and ")
            ));
        }
    }
}

/// An ASCE 7-16 seismic pattern's settings in a line, for the report.
fn settings_text(c: &SeismicCode) -> String {
    let dir = |d: SeismicDir, e: i8| {
        let d = if d == SeismicDir::X { "X" } else { "Y" };
        match e {
            1 => format!("{d}+ECC"),
            -1 => format!("{d}-ECC"),
            _ => d.to_string(),
        }
    };
    let dirs: Vec<String> = if c.directions.is_empty() {
        vec![dir(c.dir, c.eccentricity)]
    } else {
        c.directions
            .iter()
            .map(|d| dir(d.dir, d.eccentricity))
            .collect()
    };
    let story = |s: &Option<Id>| s.as_ref().map_or("-".to_string(), |s| s.0.clone());
    format!(
        "{}; ECC {}; Ct {}, x {}; R {}, OMEGA {}, CD {}, I {}; site {}, Ss {}, S1 {}, TL {}; stories {} to {}",
        dirs.join(" "),
        c.ecc_ratio,
        c.ct,
        c.x,
        c.r,
        c.omega,
        c.cd,
        c.ie,
        c.site.as_deref().unwrap_or("-"),
        c.ss,
        c.s1,
        c.tl,
        story(&c.bottom_story),
        story(&c.top_story)
    )
}
