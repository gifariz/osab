//! Assignments of points, lines and areas on a story: `POINTASSIGN`, `LINEASSIGN`, `AREAASSIGN`.

use osab_solver::model::{
    AreaCardinal, AreaInsertion, AreaMesh, AreaMeshWord, AreaModifiers, AreaSpringProp, AutoWord,
    EndOffsets, Fix, FrameInsertion, FrameModifiers, JointMass, LineSpringProp, OneSided,
    OutputStations, Release, Spring, Support,
};
use osab_solver::Id;
use std::collections::HashMap;

use super::import::Ctx;
use super::objects::{is_floor, no_object, story_of};
use super::rules::{AREA_MODIFIER_KEYS, LINE_MODIFIER_KEYS};
use crate::core::import_ctx::factors_from;
use crate::core::spring_sides::{point_sides, spaced_side};
use crate::rules::{Rec, Status};
use crate::units::{Dim, Units};

/// The index of a joint in `model.nodes` (joints are numbered 1, 2, ... in that order).
pub(super) fn node_index(id: &Id) -> usize {
    id.0.parse::<usize>().map(|n| n - 1).unwrap_or(usize::MAX)
}

const DOFS: [&str; 6] = ["UX", "UY", "UZ", "RX", "RY", "RZ"];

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
    if let Some(r) = rec.take_text("RESTRAINT") {
        let mut fix = Vec::new();
        for w in r.split_whitespace() {
            if DOFS.contains(&w) {
                fix.push(w.to_ascii_lowercase());
            } else {
                rec.unknown_value("RESTRAINT", w, &mut ctx.report);
            }
        }
        let fix = match fix.len() {
            6 => Some(Fix::Preset("fixed".into())),
            3 if fix == ["ux", "uy", "uz"] => Some(Fix::Preset("pinned".into())),
            0 => None,
            _ => Some(Fix::List(fix)),
        };
        if let Some(fix) = fix {
            ctx.model.supports.push(Support {
                node: id.clone(),
                fix,
            });
        }
    }
    if let Some(d) = rec.take_text("DIAPH") {
        if ctx.model.diaphragms.iter().any(|x| x.id.0 == d) {
            ctx.model.nodes[node_index(&id)].diaphragm = Some(Id(d.to_string()));
        } else if d == "DISCONNECTED" {
            // Kept out of every diaphragm, whatever its floors say.
            ctx.model.nodes[node_index(&id)].diaphragm = Some(Id("disconnect".into()));
        } else {
            rec.unknown_value("DIAPH", d, &mut ctx.report);
        }
    }
    if let Some(m) = rec.take_yes("INCLUDEINANALYSISMESH", &mut ctx.report) {
        ctx.model.nodes[node_index(&id)].in_mesh = Some(m);
    }
    if let Some(s) = rec.take_text("SPRINGPROP") {
        joint_spring(ctx, rec, &id, s);
    }
    let (units, report) = (&ctx.units, &mut ctx.report);
    let mut num = |k: &str| rec.take_number(k, units, report);
    let (uxuy, uz, rx, ry, rz) = (
        num("MASSUXUY"),
        num("MASSUZ"),
        num("MASSRX"),
        num("MASSRY"),
        num("MASSRZ"),
    );
    if [uxuy, uz, rx, ry, rz].iter().any(|v| v.is_some()) {
        let uxuy = uxuy.unwrap_or(0.0);
        ctx.model.masses.push(JointMass {
            node: id,
            ux: uxuy,
            uy: uxuy,
            uz: uz.unwrap_or(0.0),
            rx: rx.unwrap_or(0.0),
            ry: ry.unwrap_or(0.0),
            rz: rz.unwrap_or(0.0),
        });
    }
}

/// Release words: the end force and the end (false: i, true: j).
fn release(word: &str) -> Option<(Release, bool)> {
    let (force, end) = word.split_at(word.len().checked_sub(1)?);
    let j = match end {
        "I" => false,
        "J" => true,
        _ => return None,
    };
    let r = match force {
        "P" => Release::P,
        "V2" => Release::V2,
        "V3" => Release::V3,
        "T" => Release::T,
        "M2" => Release::M2,
        "M3" => Release::M3,
        _ => return None,
    };
    Some((r, j))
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
    let Some(&fi) = ctx.geo.frames.get(&(label, si)) else {
        no_object(ctx, rec, "line");
        rec.take_all();
        return;
    };
    let fid = ctx.model.frames[fi].id.0.clone();
    rec.object = Some(fid.clone());
    if let Some(ratio) = rec.take_number("REBARRATIOUSER", &ctx.units, &mut ctx.report) {
        ctx.time_dep.line_rebar_ratio.push((fid.clone(), ratio));
    }
    super::cracking::flag(ctx, rec, fi, false);
    // The main record names the section and carries the end offsets; further records of the same frame
    // carry other assignments (joint offsets, cracking) and leave those alone.
    let main = rec.has("SECTION");
    if let Some(s) = rec.take_text("SECTION") {
        if s.eq_ignore_ascii_case("none") {
            // A null frame: no section.
        } else if ctx.uses_held("frame section", s, &fid) {
            ctx.geo.removed_frames.insert(fi);
        } else if let Some(m) = ctx.section_material.get(s).cloned() {
            let f = &mut ctx.model.frames[fi];
            f.section = Id(s.to_string());
            f.material = Id(m);
        } else {
            rec.unknown_value("SECTION", s, &mut ctx.report);
            ctx.geo.removed_frames.insert(fi);
        }
    }
    let (units, report) = (&ctx.units, &mut ctx.report);
    if let Some(a) = rec.take_number("ANG", units, report) {
        ctx.model.frames[fi].angle = a;
    }
    let spacing = rec.take_number("MAXSTASPC", units, report);
    let number = rec.take_number("MINNUMSTA", units, report);
    let stations = match (spacing, number) {
        (Some(s), _) => Some(OutputStations::MaxSpacing(s)),
        (None, Some(n)) if n >= 0.0 && n.fract() == 0.0 => {
            Some(OutputStations::MinNumber(n as usize))
        }
        (None, Some(n)) => {
            rec.unknown_value("MINNUMSTA", &n.to_string(), report);
            None
        }
        // No station setting in a text model: 3 stations; a
        // null frame has no results.
        (None, None) => {
            (!ctx.model.frames[fi].section.0.is_empty()).then_some(OutputStations::MinNumber(3))
        }
    };
    if let Some(s) = stations {
        if !crate::stations_ok(s) {
            rec.unknown_value("MAXSTASPC/MINNUMSTA", &format!("{s:?}"), report);
        } else {
            ctx.model.frames[fi].output_stations = Some(s);
        }
    }
    if let Some(r) = rec.take_text("RELEASE") {
        let f = &mut ctx.model.frames[fi];
        for w in r.split_whitespace() {
            let parts: Vec<(Release, bool)> = if w == "PINNED" {
                vec![
                    (Release::M2, false),
                    (Release::M3, false),
                    (Release::M2, true),
                    (Release::M3, true),
                ]
            } else if let Some(p) = release(w) {
                vec![p]
            } else {
                rec.unknown_value("RELEASE", w, report);
                continue;
            };
            for (rel, j) in parts {
                let end = if j {
                    &mut f.releases.j
                } else {
                    &mut f.releases.i
                };
                if !end.contains(&rel) {
                    end.push(rel);
                }
            }
        }
    }
    let oi = rec.take_number("LENGTHOFFI", units, report);
    let oj = rec.take_number("LENGTHOFFJ", units, report);
    let rz = rec.take_number("RIGIDZONE", units, report);
    let f = &mut ctx.model.frames[fi];
    if main || oi.is_some() || oj.is_some() {
        f.end_offsets = match (oi, oj) {
            // Lengths absent: offsets worked out from the connectivity.
            (None, None) => Some(EndOffsets::Auto(AutoWord::Auto)),
            (Some(i), Some(j)) if i == 0.0 && j == 0.0 => None,
            (i, j) => Some(EndOffsets::Lengths {
                i: i.unwrap_or(0.0),
                j: j.unwrap_or(0.0),
            }),
        };
    }
    if let Some(rz) = rz {
        f.rigid_zone = rz;
    }
    if let Some(m) = factors_from(
        rec,
        units,
        report,
        &LINE_MODIFIER_KEYS,
        f.modifiers.as_array(),
    ) {
        f.modifiers = FrameModifiers::from_array(m);
    }
    insertion(ctx, rec, fi);
    // A line spring (`SPRINGPROP "s"`).
    if let Some(s) = rec.take_text("SPRINGPROP").filter(|s| !s.trim().is_empty()) {
        if ctx.model.line_spring_props.iter().any(|p| p.id.0 == s) {
            ctx.model.frames[fi].line_spring = Some(Id(s.to_string()));
        } else {
            rec.unknown_value("SPRINGPROP", s, &mut ctx.report);
        }
    }
    if let Some(p) = pier_label(ctx, rec, "PIER") {
        ctx.model.frames[fi].pier = Some(p);
    }
    if let Some(s) = pier_label(ctx, rec, "SPANDREL") {
        ctx.model.frames[fi].spandrel = Some(s);
    }
    // Floor meshing along the frame: missing in OSAB = yes.
    if let Some(m) = rec.take_yes("FLOORMESH", &mut ctx.report) {
        ctx.model.frames[fi].in_mesh = (!m).then_some(false);
    }
    rec.choose("SELFWEIGHTOPTION", &mut ctx.report);
    rec.choose("AUTOMESH", &mut ctx.report);
    rec.choose("MESHATINTERSECTIONS", &mut ctx.report);
}

/// A `PIER` or `SPANDREL` key: a name of `PIER/SPANDREL NAMES` (another name is reported as unknown; a blank
/// one is none).
fn pier_label(ctx: &mut Ctx, rec: &mut Rec, key: &str) -> Option<Id> {
    let name = rec.take_text(key).filter(|n| !n.trim().is_empty())?;
    let known = if key == "PIER" {
        ctx.model.pier_labels.iter().any(|p| p.id.0 == name)
    } else {
        ctx.model.spandrel_labels.iter().any(|p| p.id.0 == name)
    };
    if !known {
        rec.unknown_value(key, name, &mut ctx.report);
        return None;
    }
    Some(Id(name.to_string()))
}

const JOINT_OFFSET_KEYS: [[&str; 3]; 2] = [
    ["OFFSETXI", "OFFSETYI", "OFFSETZI"],
    ["OFFSETXJ", "OFFSETYJ", "OFFSETZJ"],
];

/// A frame's insertion point: the cardinal point and the stiffness transform (main record), the joint
/// offsets and their axes (a record of their own). Merged into what earlier records gave.
fn insertion(ctx: &mut Ctx, rec: &mut Rec, fi: usize) {
    let mut ins = ctx.model.frames[fi].insertion.unwrap_or_default();
    if let Some(p) = rec.take_number("CARDINALPT", &ctx.units, &mut ctx.report) {
        // Cardinal points 1 to 11 (10, the centroid, is OSAB's default).
        if p.fract() == 0.0 && (1.0..=11.0).contains(&p) {
            ins.point = p as u8;
        } else {
            rec.unknown_value("CARDINALPT", &p.to_string(), &mut ctx.report);
        }
    }
    if let Some(t) = rec.take_yes("TRANSFORMSTIFF", &mut ctx.report) {
        ins.transform = t;
    }
    // Mirrors about local 2 and 3 (`MIRROR2 "Yes"`).
    if let Some(m) = rec.take_yes("MIRROR2", &mut ctx.report) {
        ins.mirror2 = m;
    }
    if let Some(m) = rec.take_yes("MIRROR3", &mut ctx.report) {
        ins.mirror3 = m;
    }
    // The axes of the joint offsets: LOCAL (1, 2, 3 as X, Y, Z) is the only word seen; another one leaves
    // the offsets out (reported).
    // The program writes `OFFSETSYS LOCAL` for local offsets and nothing for global ones.
    let (axes_known, global) = match rec.has("OFFSETSYS") {
        true => match rec.choose("OFFSETSYS", &mut ctx.report) {
            Some("GLOBAL") => (true, true),
            Some(_) => (true, false),
            None => (false, false),
        },
        false => (true, true),
    };
    let mut offsets = [[0.0; 3]; 2];
    let mut any = false;
    for (end, keys) in JOINT_OFFSET_KEYS.iter().enumerate() {
        for (k, key) in keys.iter().enumerate() {
            if let Some(v) = rec.take_number(key, &ctx.units, &mut ctx.report) {
                offsets[end][k] = v;
                any = true;
            }
        }
    }
    if any && axes_known {
        ins.offset_i = offsets[0];
        ins.offset_j = offsets[1];
        ins.global = global;
    }
    ctx.model.frames[fi].insertion = (ins != FrameInsertion::default()).then_some(ins);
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
    let aid = ctx.model.areas[ai].id.0.clone();
    rec.object = Some(aid.clone());
    if let Some(ratio) = rec.take_number("REBARRATIOUSER", &ctx.units, &mut ctx.report) {
        ctx.time_dep.area_rebar_ratio.push((aid.clone(), ratio));
    }
    super::cracking::flag(ctx, rec, ai, true);
    if let Some(s) = rec.take_text("SECTION") {
        if s.eq_ignore_ascii_case("none") {
            // A null area: no section.
        } else if ctx.uses_held("area section", s, &aid) {
            ctx.geo.removed_areas.insert(ai);
        } else if ctx.area_sections.contains_key(s) {
            ctx.model.areas[ai].section = Id(s.to_string());
        } else {
            rec.unknown_value("SECTION", s, &mut ctx.report);
            ctx.geo.removed_areas.insert(ai);
        }
    }
    if let Some(m) = rec
        .take_text("MATERIALOVERWRITE")
        .filter(|m| !m.trim().is_empty() && !m.eq_ignore_ascii_case("none"))
    {
        if ctx.uses_held("material", m, &aid) {
            // Material held out: leave the area's section material as-is.
        } else if ctx.materials.contains_key(m) {
            ctx.area_material_overwrites.push((ai, m.to_string()));
        } else {
            rec.unknown_value("MATERIALOVERWRITE", m, &mut ctx.report);
        }
    }
    if let Some(d) = rec.take_text("DIAPH") {
        if ctx.model.diaphragms.iter().any(|x| x.id.0 == d) {
            ctx.model.areas[ai].diaphragm = Some(Id(d.to_string()));
        } else {
            rec.unknown_value("DIAPH", d, &mut ctx.report);
        }
    }
    if let Some(o) = rec.take_yes("OPENING", &mut ctx.report) {
        ctx.model.areas[ai].opening = o;
    }
    if let Some(p) = pier_label(ctx, rec, "PIER") {
        ctx.model.areas[ai].pier = Some(p);
    }
    if let Some(s) = pier_label(ctx, rec, "SPANDREL") {
        ctx.model.areas[ai].spandrel = Some(s);
    }
    let floor = is_floor(ctx, ai);
    if rec.has("OBJMESHTYPE") {
        let level = super::objects::is_level(ctx, ai);
        ctx.model.areas[ai].mesh = area_mesh(ctx, rec, &aid, floor, level);
    }
    // Edge constraints: OSAB always ties the joints on an area's edges ("No" is a drop of the value rule).
    rec.choose("LINECONSTRAINT", &mut ctx.report);
    if let Some(add) = rec.take_yes("ADDRESTRAINT", &mut ctx.report) {
        // Missing in OSAB = on for walls, off for floors.
        if add == floor {
            ctx.model.areas[ai].edge_restraints = Some(add);
        }
    }
    let point = match rec.choose("CARDINALPOINT", &mut ctx.report) {
        Some("TOP") => AreaCardinal::Top,
        Some("BOTTOM") => AreaCardinal::Bottom,
        _ => AreaCardinal::Middle,
    };
    let transform = rec.take_yes("TRANSFORMSTIFFNESSFOROFFSETS", &mut ctx.report) == Some(true);
    if point != AreaCardinal::Middle || transform {
        ctx.model.areas[ai].insertion = Some(AreaInsertion { point, transform });
    }
    if let Some(a) = rec.take_number("ANG", &ctx.units, &mut ctx.report) {
        ctx.model.areas[ai].angle = a;
    }
    if let Some(s) = rec.take_text("SPRINGPROP").filter(|s| !s.trim().is_empty()) {
        if ctx.model.area_spring_props.iter().any(|p| p.id.0 == s) {
            ctx.model.areas[ai].area_spring = Some(Id(s.to_string()));
        } else {
            rec.unknown_value("SPRINGPROP", s, &mut ctx.report);
        }
    }
    let modifiers = &mut ctx.model.areas[ai].modifiers;
    if let Some(m) = factors_from(
        rec,
        &ctx.units,
        &mut ctx.report,
        &AREA_MODIFIER_KEYS,
        modifiers.as_array(),
    ) {
        *modifiers = AreaModifiers::from_array(m);
    }
}

/// An area's own mesh option (`OBJMESHTYPE`): `"DEFAULT"` = the model's settings, which mesh only level floors
/// (a wall larger than the wall mesh size takes only the joints framing into it, as OSAB's edge ties do), so on
/// an area that is not level it is one element; `"NOAUTOMESH"` = one
/// element, `"AUTOMESH"` with `MESHVERT 1 MESHHORIZ 1` = one element too (b47); n by m pieces and a floor's own
/// auto mesh (cut at the beams and walls `MESHAT` names) are drops (meshed by the model's settings); a wall's
/// `"AUTOMESH"` without the counts is the model's settings (b54's walls).
fn area_mesh(
    ctx: &mut Ctx,
    rec: &mut Rec,
    aid: &str,
    floor: bool,
    level: bool,
) -> Option<AreaMesh> {
    let mesh = rec.choose("OBJMESHTYPE", &mut ctx.report);
    let h = rec.take_number("MESHHORIZ", &ctx.units, &mut ctx.report);
    let v = rec.take_number("MESHVERT", &ctx.units, &mut ctx.report);
    let mut at = Vec::new();
    while rec.has("MESHAT") {
        if let Some(w) = rec.choose("MESHAT", &mut ctx.report) {
            at.push(w);
        }
    }
    let none = Some(AreaMesh::Word(AreaMeshWord::None));
    match (mesh, h, v) {
        (Some("NOAUTOMESH"), _, _) => none,
        (Some("DEFAULT"), _, _) if !level => none,
        (Some("AUTOMESH"), Some(h), Some(v)) if h == 1.0 && v == 1.0 => none,
        (Some("AUTOMESH"), Some(h), Some(v)) => {
            ctx.report.drop(
                "area.mesh.pieces",
                &format!("OBJMESHTYPE \"AUTOMESH\" {v} by {h}"),
                "an area divided into n by m pieces is not done: meshed by the model's settings",
                Some(aid),
            );
            None
        }
        (Some("AUTOMESH"), _, _) if floor => {
            ctx.report.drop(
                "area.mesh.auto",
                &format!("OBJMESHTYPE \"AUTOMESH\" (at {})", at.join(", ")),
                "a floor's own auto mesh option is not done: meshed by the model's settings",
                Some(aid),
            );
            None
        }
        _ => None,
    }
}

/// The point spring properties of the file.
#[derive(Default)]
pub(super) struct Springs {
    pub named: HashMap<String, SpringDef>,
    pub unnamed: Vec<SpringDef>,
    /// The next unnamed property to give a joint that names `SPRINGPROP " "`.
    pub next: usize,
}

/// `SPRINGPROP "n"` on a joint: its spring, from the named property or (`" "`) the next unnamed one. A file
/// without unnamed properties writes `" "` for no spring.
fn joint_spring(ctx: &mut Ctx, rec: &mut Rec, id: &Id, s: &str) {
    // `" "`: a spring assigned to the joint itself, written in joint order; any other text (`""` too: the
    // program reads every `" "` record of a text as one property and writes it back as `""`)
    // names a property.
    let def = if s == UNNAMED {
        if ctx.springs.unnamed.is_empty() {
            return;
        }
        let d = ctx.springs.unnamed.get(ctx.springs.next).cloned();
        ctx.springs.next += 1;
        d
    } else {
        ctx.springs.named.get(s).cloned()
    };
    let Some(d) = def else {
        rec.unknown_value("SPRINGPROP", s, &mut ctx.report);
        return;
    };
    if let Some((rule, what, effect)) = &d.drop {
        ctx.report.drop(rule, what, effect, Some(&id.0));
    }
    if d.k.iter().any(|v| *v != 0.0) {
        let [ux, uy, uz, rx, ry, rz] = d.k;
        ctx.model.springs.push(Spring {
            node: id.clone(),
            ux,
            uy,
            uz,
            rx,
            ry,
            rz,
            one_sided: point_sides(d.k, d.side.filter(|_| d.drop.is_none())),
        });
    }
}

/// A point spring property: stiffness in global UX ... RZ and, for one OSAB cannot hold (nonlinear, or given
/// by link properties), what the report says when a joint uses it (the joint keeps the linear stiffness).
#[derive(Default, Clone)]
pub(super) struct SpringDef {
    pub k: [f64; 6],
    pub side: Option<OneSided>,
    pub drop: Option<(String, String, String)>,
}

const SPRING_KEYS: [&str; 6] = ["UX", "UY", "UZ", "RX", "RY", "RZ"];

/// The stiffnesses the program gives a spring property whose text leaves them out:
/// a point spring's UZ, a line spring's U2 and an area
/// spring's U3, set by the text's length unit: 200 kN/m, 10 kN/m² and 20000 kN/m³ with metres, centimetres or
/// millimetres, 1 kip/in, 0.001 kip/in² and 0.1 kip/in³ with inches or feet. The other components default to 0.
/// The program's own text leaves these values out when a property has them. In kN and m.
pub(super) fn spring_defaults(units: &Units) -> [f64; 3] {
    let inches = matches!(units.names[1].to_ascii_uppercase().as_str(), "IN" | "FT");
    if !inches {
        return [200.0, 10.0, 20000.0];
    }
    let kip_in = Units::from_names("KIP", "IN", "F").unwrap_or_else(|_| Units::kn_m());
    [
        kip_in.to_osab(1.0, Dim::Spring),
        kip_in.to_osab(0.001, Dim::LineSpring),
        kip_in.to_osab(0.1, Dim::AreaSpring),
    ]
}

/// A new point spring property: zero but for the program's default UZ.
fn new_spring(units: &Units) -> SpringDef {
    let mut d = SpringDef::default();
    d.k[2] = spring_defaults(units)[0];
    d
}

/// The name the program writes for a spring assigned to a joint itself.
const UNNAMED: &str = " ";

/// `POINTSPRING "n" ...`. A named property may take several records. Springs assigned to joints directly are
/// written as unnamed properties (`" "`), one per joint in the order of the joints that name `SPRINGPROP " "`:
/// a record with stiffness (or `NONLINEARSPECOPTION`) starts the next one, a record with only
/// `NONLINEAROPTION` belongs to the one before it. A UZ left out is the program's default ([`spring_defaults`]).
pub(super) fn point_spring(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    let unnamed = name == UNNAMED;
    let starts = SPRING_KEYS.iter().any(|k| rec.has(k)) || rec.has("NONLINEARSPECOPTION");
    let mut def = if unnamed {
        if starts || ctx.springs.unnamed.is_empty() {
            ctx.springs.unnamed.push(new_spring(&ctx.units));
        }
        ctx.springs.unnamed.pop().unwrap_or_default()
    } else {
        ctx.springs
            .named
            .remove(&name)
            .unwrap_or_else(|| new_spring(&ctx.units))
    };
    let label = if unnamed {
        format!("joint spring {}", ctx.springs.unnamed.len() + 1)
    } else {
        format!("point spring {name}")
    };
    for (k, key) in SPRING_KEYS.iter().enumerate() {
        if let Some(v) = rec.take_number(key, &ctx.units, &mut ctx.report) {
            def.k[k] = v;
        }
    }
    let mut nonlinear = |rule: &str, what: String, effect: &str| {
        def.drop = Some((rule.to_string(), what, effect.to_string()));
    };
    if let Some((v, rule)) = rec.option("NONLINEAROPTION") {
        if rule.is_some() {
            def.side = match v.to_ascii_uppercase().as_str() {
                "COMPRESSIONONLY" => Some(OneSided::Compression),
                "TENSIONONLY" => Some(OneSided::Tension),
                _ => None,
            };
        } else {
            nonlinear(
                "point-spring.nonlinear",
                format!("{label} (NONLINEAROPTION \"{v}\")"),
                "nonlinear springs are not analysed: the spring acts both ways with its stiffness",
            );
        }
    }
    if let Some((v, r)) = rec.option("NONLINEARSPECOPTION") {
        match r.map(|r| r.status) {
            Some(Status::Map) => {}
            Some(s) => nonlinear(
                r.map(|r| r.id).unwrap_or_default(),
                format!("{label} (NONLINEARSPECOPTION \"{v}\")"),
                &s.effect().unwrap_or_default(),
            ),
            None => rec.unknown_value("NONLINEARSPECOPTION", v, &mut ctx.report),
        }
    }
    if unnamed {
        ctx.springs.unnamed.push(def);
    } else {
        ctx.springs.named.insert(name, def);
    }
}

/// `AREASPRING "n" U1 U2 U3 [NONLINEAROPT3 "Compression Only"]`: an area spring property (local axes, per
/// area; U3 left out: the program's default, [`spring_defaults`]). Compression-only is reported and the spring
/// kept linear.
pub(super) fn area_spring(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    rec.object = Some(name.clone());
    let i = match ctx
        .model
        .area_spring_props
        .iter()
        .position(|p| p.id.0 == name)
    {
        Some(i) => i,
        None => {
            ctx.model.area_spring_props.push(AreaSpringProp {
                id: Id(name.clone()),
                u3: spring_defaults(&ctx.units)[2],
                ..AreaSpringProp::default()
            });
            ctx.model.area_spring_props.len() - 1
        }
    };
    let (units, report) = (&ctx.units, &mut ctx.report);
    let p = &mut ctx.model.area_spring_props[i];
    if let Some(v) = rec.take_number("U1", units, report) {
        p.u1 = v;
    }
    if let Some(v) = rec.take_number("U2", units, report) {
        p.u2 = v;
    }
    if let Some(v) = rec.take_number("U3", units, report) {
        p.u3 = v;
    }
    if let Some(choice) = rec.choose("NONLINEAROPT3", report) {
        p.one_sided.remove("u3");
        if let Some(side) = spaced_side(choice).filter(|_| p.u3 > 0.0) {
            p.one_sided.insert("u3".into(), side);
        }
    }
    p.one_sided.retain(|_, _| p.u3 > 0.0);
}

/// `LINESPRING "s" U1 k U2 k U3 k R1 k`: a line spring property, stiffness per length along a frame's local axes
/// (records of one name add up; U2 left out: the program's default, [`spring_defaults`]).
pub(super) fn line_spring(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    rec.object = Some(name.clone());
    let i = match ctx
        .model
        .line_spring_props
        .iter()
        .position(|p| p.id.0 == name)
    {
        Some(i) => i,
        None => {
            ctx.model.line_spring_props.push(LineSpringProp {
                id: Id(name.clone()),
                u2: spring_defaults(&ctx.units)[1],
                ..LineSpringProp::default()
            });
            ctx.model.line_spring_props.len() - 1
        }
    };
    let (units, report) = (&ctx.units, &mut ctx.report);
    let p = &mut ctx.model.line_spring_props[i];
    for (key, v) in [
        ("U1", &mut p.u1),
        ("U2", &mut p.u2),
        ("U3", &mut p.u3),
        ("R1", &mut p.r1),
    ] {
        if let Some(x) = rec.take_number(key, units, report) {
            *v = x;
        }
    }
    for (key, direction, stiffness) in
        [("NONLINEAROPT2", "u2", p.u2), ("NONLINEAROPT3", "u3", p.u3)]
    {
        if let Some(choice) = rec.choose(key, report) {
            p.one_sided.remove(direction);
            if let Some(side) = spaced_side(choice).filter(|_| stiffness > 0.0) {
                p.one_sided.insert(direction.into(), side);
            }
        }
        if stiffness <= 0.0 {
            p.one_sided.remove(direction);
        }
    }
}

pub(super) fn user_mesh(ctx: &mut Ctx, rec: &mut Rec) {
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
    let aid = ctx.model.areas[ai].id.0.clone();
    rec.object = Some(aid);
    let entry = ctx.geo.user_meshes.entry(ai).or_default();
    let np = rec.take_number("NUMPOINTS", &ctx.units, &mut ctx.report);
    let nq = rec.take_number("NUMQUADS", &ctx.units, &mut ctx.report);
    if let (Some(p), Some(q)) = (np, nq) {
        if p >= 0.0 && q >= 0.0 && p.fract() == 0.0 && q.fract() == 0.0 {
            entry.sizes = Some([p as usize, q as usize]);
        }
    }
    while let Some(tokens) = rec.take("POINT") {
        if let [i, x, y, z] = tokens.as_slice() {
            if let (Ok(idx), Some(xv), Some(yv), Some(zv)) = (
                i.as_str().parse::<usize>(),
                x.number(),
                y.number(),
                z.number(),
            ) {
                if xv.is_finite() && yv.is_finite() && zv.is_finite() {
                    entry.points.insert(
                        idx,
                        [
                            ctx.units.to_osab(xv, Dim::Length),
                            ctx.units.to_osab(yv, Dim::Length),
                            ctx.units.to_osab(zv, Dim::Length),
                        ],
                    );
                }
            }
        }
    }
    while let Some(tokens) = rec.take("QUAD") {
        if let [i, a, b, c, d] = tokens.as_slice() {
            if let (Ok(idx), Ok(av), Ok(bv), Ok(cv), Ok(dv)) = (
                i.as_str().parse::<usize>(),
                a.as_str().parse::<usize>(),
                b.as_str().parse::<usize>(),
                c.as_str().parse::<usize>(),
                d.as_str().parse::<usize>(),
            ) {
                entry.quads.insert(idx, [av, bv, cv, dv]);
            }
        }
    }
}

pub(super) fn finish_user_meshes(ctx: &mut Ctx) {
    let raw = std::mem::take(&mut ctx.geo.user_meshes);
    for (ai, mesh) in raw {
        if ctx.geo.removed_areas.contains(&ai) {
            continue;
        }
        let aid = ctx.model.areas[ai].id.0.clone();
        let valid = (|| {
            let [np, nq] = mesh.sizes?;
            if np == 0 || nq == 0 || mesh.points.len() != np || mesh.quads.len() != nq {
                return None;
            }
            let mut joints = Vec::with_capacity(np);
            for i in 1..=np {
                joints.push(*mesh.points.get(&i)?);
            }
            let mut elements = Vec::with_capacity(nq);
            for i in 1..=nq {
                let [a, b, c, d] = *mesh.quads.get(&i)?;
                if a == 0 || a > np || b == 0 || b > np || c == 0 || c > np || d == 0 || d > np {
                    return None;
                }
                if d == a {
                    elements.push(vec![a - 1, b - 1, c - 1]);
                } else {
                    elements.push(vec![a - 1, b - 1, c - 1, d - 1]);
                }
            }
            Some(osab_solver::model::UserMesh { joints, elements })
        })();
        if let Some(um) = valid {
            ctx.model.areas[ai].user_mesh = Some(um);
        } else {
            ctx.report.drop(
                "area.user-mesh.incomplete",
                "stored meshes that are not complete",
                "the area is meshed by the model's settings",
                Some(&aid),
            );
        }
    }
}

pub(super) fn check_user_meshes(ctx: &mut Ctx) {
    if !ctx.model.areas.iter().any(|a| a.user_mesh.is_some()) {
        return;
    }
    loop {
        let mut probe = crate::core::on_cracked::probe_of(&ctx.model, Vec::new());
        probe.version = Some(probe.format_needed());
        let Err(err) = osab_mesh::mesh(&probe) else {
            break;
        };
        let msg = err.to_string();
        let body = msg.strip_prefix("invalid model: ").unwrap_or(&msg);
        let Some(rest) = body.strip_prefix("area ") else {
            break;
        };
        let Some((id, tail)) = rest.split_once(": its stored mesh") else {
            break;
        };
        let Some(area) = ctx
            .model
            .areas
            .iter_mut()
            .find(|a| a.id.0 == id && a.user_mesh.is_some())
        else {
            break;
        };
        area.user_mesh = None;
        let reason = format!("its stored mesh{tail}");
        ctx.report.drop(
            "area.user-mesh.solver",
            "stored meshes the mesh step does not take",
            &reason,
            Some(id),
        );
    }
}

/// Apply `MATERIALOVERWRITE "m"` on areas: give each `(section, material)` pair one copy of the section
/// named `"<section> (<material>)"` (or next free name), keeping modifiers and deck. A section with wall
/// reinforcement keeps its own material and reports the reason.
pub(super) fn finish_material_overwrites(ctx: &mut Ctx) {
    let overwrites = std::mem::take(&mut ctx.area_material_overwrites);
    if overwrites.is_empty() {
        return;
    }
    let mut copies: HashMap<(String, String), Id> = HashMap::new();
    let mut applied = 0usize;
    for (ai, mat) in overwrites {
        if ctx.geo.removed_areas.contains(&ai) {
            continue;
        }
        let sec_name = ctx.model.areas[ai].section.0.clone();
        if sec_name.is_empty() {
            continue;
        }
        let Some(&sec_idx) = ctx.area_sections.get(&sec_name) else {
            continue;
        };
        let orig = &ctx.model.area_sections[sec_idx];
        if orig.material.0 == mat {
            continue;
        }
        // Wall bars are read onto the area itself (or as its fiber-wall hinges) with the section's concrete:
        // a copy with another material would leave the fibers on the old one.
        let area = &ctx.model.areas[ai];
        if orig.wall_reinforcement.is_some()
            || area.wall_reinforcement.is_some()
            || !area.hinges.is_empty()
        {
            let aid = ctx.model.areas[ai].id.0.clone();
            ctx.report.drop(
                "area.material-overwrite.wall-reinforcement",
                "MATERIALOVERWRITE on an area whose section has wall reinforcement",
                "a section with wall reinforcement is not copied for a material overwrite: the section's material is kept",
                Some(&aid),
            );
            continue;
        }
        let key = (sec_name.clone(), mat.clone());
        let new_id = if let Some(id) = copies.get(&key) {
            id.clone()
        } else {
            let base = format!("{sec_name} ({mat})");
            let mut candidate = base.clone();
            let mut n = 2usize;
            while ctx.area_sections.contains_key(&candidate) {
                candidate = format!("{base} {n}");
                n += 1;
            }
            let mut copy = orig.clone();
            copy.id = Id(candidate.clone());
            copy.material = Id(mat.clone());
            let new_idx = ctx.model.area_sections.len();
            ctx.model.area_sections.push(copy);
            ctx.area_sections.insert(candidate.clone(), new_idx);
            let id = Id(candidate);
            copies.insert(key, id.clone());
            id
        };
        ctx.model.areas[ai].section = new_id;
        applied += 1;
    }
    if applied > 0 {
        let s = if applied == 1 { "" } else { "s" };
        ctx.report.note(format!(
            "MATERIALOVERWRITE: {applied} area{s} given a section copy with the overwritten material"
        ));
    }
}

#[cfg(test)]
mod tests {
    use crate::{import, ImportOptions};

    #[test]
    fn area_material_overwrite_weight_and_stiffness_by_hand() {
        // Two 2 m x 1 m cantilever slabs (thickness 0.2 m, nu = 0) fixed along x = 0:
        // Slab S uses C30 (E = 20e6 kN/m^2, weight = 20 kN/m^3), modifiers m11 = 0.5, m22 = 0.5, m12 = 0.5.
        // Area F1 keeps S (C30); Area F2 overwrites with C40 (E = 40e6 kN/m^2, weight = 30 kN/m^3).
        // Under self-weight (DEAD):
        //   F1 weight = 2 * 1 * 0.2 * 20 = 8.0 kN
        //   F2 weight = 2 * 1 * 0.2 * 30 = 12.0 kN
        //   Total vertical reaction = 20.0 kN (not 16.0 kN).
        // Under uniform tip load P = 10 kN (5 kN at each tip node, LIVE):
        //   F2 has E_C40 = 2 * E_C30 with the same modifiers, so its tip deflection is half of F1's.
        let e2k = r#"
$ PROGRAM INFORMATION
  PROGRAM "ETABS" VERSION "23.3.2"
$ CONTROLS
  UNITS "KN" "M" "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1" HEIGHT 3
  STORY "Base" ELEV 0
$ MATERIAL PROPERTIES
  MATERIAL "C30" TYPE "Concrete" WEIGHTPERVOLUME 20
  MATERIAL "C30" SYMTYPE "Isotropic" E 20000000 U 0
  MATERIAL "C40" TYPE "Concrete" WEIGHTPERVOLUME 30
  MATERIAL "C40" SYMTYPE "Isotropic" E 40000000 U 0
$ SLAB PROPERTIES
  SHELLPROP "S" PROPTYPE "Slab" MATERIAL "C30" MODELINGTYPE "ShellThin" SLABTYPE "Slab" SLABTHICKNESS 0.2
  SHELLPROP "S" M11MOD 0.5 M22MOD 0.5 M12MOD 0.5
$ POINT COORDINATES
  POINT "1" 0 0
  POINT "2" 2 0
  POINT "3" 2 1
  POINT "4" 0 1
  POINT "5" 0 5
  POINT "6" 2 5
  POINT "7" 2 6
  POINT "8" 0 6
$ AREA CONNECTIVITIES
  AREA "F1" FLOOR 4 "1" "2" "3" "4" 0 0 0 0
  AREA "F2" FLOOR 4 "5" "6" "7" "8" 0 0 0 0
$ POINT ASSIGNS
  POINTASSIGN "1" "L1" RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN "4" "L1" RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN "5" "L1" RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN "8" "L1" RESTRAINT "UX UY UZ RX RY RZ"
$ AREA ASSIGNS
  AREAASSIGN "F1" "L1" SECTION "S" OBJMESHTYPE "NOAUTOMESH"
  AREAASSIGN "F2" "L1" SECTION "S" OBJMESHTYPE "NOAUTOMESH" MATERIALOVERWRITE "C40"
$ LOAD PATTERNS
  LOADPATTERN "DEAD" TYPE "Dead" SELFWEIGHT 1
$ LOAD CASES
  LOADCASE "DEAD" TYPE "Linear Static" INITCOND "PRESET"
  LOADCASE "DEAD" LOADPAT "DEAD" SF 1
$ END OF MODEL FILE
"#;
        let out = import(e2k, &ImportOptions::default()).unwrap();
        let m = &out.model;
        // F2 got copy "S (C40)" with C40 and modifiers preserved.
        let s_copy = m
            .area_sections
            .iter()
            .find(|s| s.id.0 == "S (C40)")
            .unwrap();
        assert_eq!(s_copy.material.0, "C40");
        assert!((s_copy.modifiers.m11 - 0.5).abs() < 1e-12);
        assert!(out
            .report
            .notes
            .iter()
            .any(|n| n.contains("1 area given a section copy")));

        let node_at = |x: f64, y: f64| -> &str {
            &m.nodes
                .iter()
                .find(|n| (n.x - x).abs() < 1e-6 && (n.y - y).abs() < 1e-6)
                .unwrap()
                .id
                .0
        };
        let res = osab_solver::analyze(m).unwrap();
        let dead = res.cases.iter().find(|c| c.id.0 == "DEAD").unwrap();
        let rz_f1: f64 = [(0.0, 0.0), (0.0, 1.0)]
            .iter()
            .map(|&(x, y)| {
                let id = node_at(x, y);
                dead.reactions
                    .iter()
                    .find(|r| r.node.0 == id)
                    .map_or(0.0, |r| r.values.fz)
            })
            .sum();
        let rz_f2: f64 = [(0.0, 5.0), (0.0, 6.0)]
            .iter()
            .map(|&(x, y)| {
                let id = node_at(x, y);
                dead.reactions
                    .iter()
                    .find(|r| r.node.0 == id)
                    .map_or(0.0, |r| r.values.fz)
            })
            .sum();
        assert!((rz_f1 - 8.0).abs() < 1e-6, "rz_f1={rz_f1}");
        assert!((rz_f2 - 12.0).abs() < 1e-6, "rz_f2={rz_f2}");

        let id_f1_tip = node_at(2.0, 0.0);
        let id_f2_tip = node_at(2.0, 5.0);
        let uz_f1 = dead
            .displacements
            .iter()
            .find(|d| d.node.0 == id_f1_tip)
            .unwrap()
            .values
            .uz;
        let uz_f2 = dead
            .displacements
            .iter()
            .find(|d| d.node.0 == id_f2_tip)
            .unwrap()
            .values
            .uz;
        assert!(uz_f1 < 0.0 && uz_f2 < 0.0);
        // F2 has 1.5x weight and 2x E of F1 (same modifiers), so uz_f2 / uz_f1 = 1.5 / 2.0 = 0.75.
        assert!(
            (uz_f2 / uz_f1 - 0.75).abs() < 1e-6,
            "ratio={}",
            uz_f2 / uz_f1
        );
    }

    #[test]
    fn area_material_overwrite_dedup_and_name_collision() {
        let e2k = r#"
$ PROGRAM INFORMATION
  PROGRAM "ETABS" VERSION "23.3.2"
$ CONTROLS
  UNITS "KN" "M" "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1" HEIGHT 3
  STORY "Base" ELEV 0
$ MATERIAL PROPERTIES
  MATERIAL "C30" TYPE "Concrete" WEIGHTPERVOLUME 24
  MATERIAL "C30" SYMTYPE "Isotropic" E 25000000 U 0.2
  MATERIAL "C40" TYPE "Concrete" WEIGHTPERVOLUME 24
  MATERIAL "C40" SYMTYPE "Isotropic" E 30000000 U 0.2
$ SLAB PROPERTIES
  SHELLPROP "S" PROPTYPE "Slab" MATERIAL "C30" MODELINGTYPE "ShellThin" SLABTYPE "Slab" SLABTHICKNESS 0.2
  SHELLPROP "S (C40)" PROPTYPE "Slab" MATERIAL "C30" MODELINGTYPE "ShellThin" SLABTYPE "Slab" SLABTHICKNESS 0.25
$ POINT COORDINATES
  POINT "1" 0 0
  POINT "2" 2 0
  POINT "3" 2 2
  POINT "4" 0 2
  POINT "5" 4 0
  POINT "6" 6 0
  POINT "7" 6 2
  POINT "8" 4 2
$ AREA CONNECTIVITIES
  AREA "F1" FLOOR 4 "1" "2" "3" "4" 0 0 0 0
  AREA "F2" FLOOR 4 "5" "6" "7" "8" 0 0 0 0
$ AREA ASSIGNS
  AREAASSIGN "F1" "L1" SECTION "S" OBJMESHTYPE "NOAUTOMESH" MATERIALOVERWRITE "C40"
  AREAASSIGN "F2" "L1" SECTION "S" OBJMESHTYPE "NOAUTOMESH" MATERIALOVERWRITE "C40"
$ END OF MODEL FILE
"#;
        let out = import(e2k, &ImportOptions::default()).unwrap();
        // Both F1 and F2 share the single copy "S (C40) 2" because "S (C40)" was already taken.
        assert_eq!(out.model.areas[0].section.0, "S (C40) 2");
        assert_eq!(out.model.areas[1].section.0, "S (C40) 2");
        assert_eq!(
            out.model
                .area_sections
                .iter()
                .filter(|s| s.id.0 == "S (C40) 2")
                .count(),
            1
        );
    }
}
