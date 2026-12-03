//! Assignments of points, lines and areas on a story: `POINTASSIGN`, `LINEASSIGN`, `AREAASSIGN`.

use osab_solver::model::{
    AreaCardinal, AreaInsertion, AreaMesh, AreaMeshWord, AreaModifiers, AreaSpringProp, AutoWord,
    EndOffsets, Fix, FrameInsertion, FrameModifiers, JointMass, LineSpringProp, OutputStations,
    Release, Spring, Support,
};
use osab_solver::Id;
use std::collections::HashMap;

use super::import::Ctx;
use super::objects::{is_floor, no_object, story_of};
use super::rules::{AREA_MODIFIER_KEYS, LINE_MODIFIER_KEYS};
use crate::core::import_ctx::factors;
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
        (None, None) => None,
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
    if let Some(m) = factors(rec, &ctx.units, &mut ctx.report, &LINE_MODIFIER_KEYS) {
        ctx.model.frames[fi].modifiers = FrameModifiers::from_array(m);
    }
    insertion(ctx, rec, fi);
    // A line spring (`SPRINGPROP "s"`, measured 2026-11-20).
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
    // Mirrors about local 2 and 3 (`MIRROR2 "Yes"`, measured 2026-11-20).
    if let Some(m) = rec.take_yes("MIRROR2", &mut ctx.report) {
        ins.mirror2 = m;
    }
    if let Some(m) = rec.take_yes("MIRROR3", &mut ctx.report) {
        ins.mirror3 = m;
    }
    // The axes of the joint offsets: LOCAL (1, 2, 3 as X, Y, Z) is the only word seen; another one leaves
    // the offsets out (reported).
    // The program writes `OFFSETSYS LOCAL` for local offsets and nothing for global ones (measured 2026-11-20:
    // a record given `OFFSETSYS GLOBAL` came back without the key).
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
    if let Some(m) = factors(rec, &ctx.units, &mut ctx.report, &AREA_MODIFIER_KEYS) {
        ctx.model.areas[ai].modifiers = AreaModifiers::from_array(m);
    }
}

/// An area's own mesh option (`OBJMESHTYPE`): `"DEFAULT"` = the model's settings, which mesh only level floors
/// (measured 2026-11-28, `checks/etabs_default_mesh.cs`: an area at 19 to 90 degrees, a wall too, stays one
/// element; a level floor is meshed; a wall larger than the wall mesh size takes only the joints framing into it,
/// as OSAB's edge ties do, measured 2026-11-27), so on an area that is not level it is one element; `"NOAUTOMESH"` = one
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
    // program reads every `" "` record of a text as one property and writes it back as `""`, measured
    // 2026-11-20) names a property.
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
        });
    }
}

/// A point spring property: stiffness in global UX ... RZ and, for one OSAB cannot hold (nonlinear, or given
/// by link properties), what the report says when a joint uses it (the joint keeps the linear stiffness).
#[derive(Default, Clone)]
pub(super) struct SpringDef {
    pub k: [f64; 6],
    pub drop: Option<(String, String, String)>,
}

const SPRING_KEYS: [&str; 6] = ["UX", "UY", "UZ", "RX", "RY", "RZ"];

/// The stiffnesses the program gives a spring property whose text leaves them out (measured 2026-11-21 in texts
/// of 13 unit pairs, `checks/etabs_spring_defaults.cs`): a point spring's UZ, a line spring's U2 and an area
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
    if let Some((v, _)) = rec.option("NONLINEAROPTION") {
        if v != "NONE" {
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
    rec.choose("NONLINEAROPT3", &mut ctx.report);
}

/// `LINESPRING "s" U1 k U2 k U3 k R1 k`: a line spring property, stiffness per length along a frame's local axes
/// (records of one name add up; measured 2026-11-20; U2 left out: the program's default, [`spring_defaults`]).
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
    rec.choose("NONLINEAROPT2", &mut ctx.report);
    rec.choose("NONLINEAROPT3", &mut ctx.report);
}
