//! Plan objects and their stories.
//!
//! The file gives plan points (`POINT "p" x y [dz]`), lines and areas between plan points with story
//! offsets, and puts an object on a story by assigning it there. A joint is a plan point on a story, at the
//! story's height less `dz`. Once the connectivities are read, [`number`] finds every object (a line or area
//! with an assignment on a story, a point with an assignment or a load there, and the ends and corners of
//! those) and gives each OSAB's new-object name: joints `1, 2, ...`, frames `M1, ...`, areas `A1, ...`, from
//! the base story up and, within a story, in the file's order. The report's name table says which label and
//! story each came from.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use osab_solver::model::{
    Area, Frame, Group, Hysteresis, LawKind, Link, LinkKind, LinkLaw, LinkProperty, Node,
    PivotParams,
};
use osab_solver::Id;
use serde_json::json;

use super::import::Ctx;
use super::rules::{MULTILINEAR_CURVE, MULTILINEAR_DIRECTION};
use crate::report::Name;
use crate::rules::{Rec, Status};
use crate::text::keyword::KeywordFile;
use crate::units::Dim;

pub(super) struct PlanPoint {
    pub x: f64,
    pub y: f64,
    /// How far below its story the point lies (negative: above).
    pub dz: f64,
    /// Its place in the file.
    pub order: usize,
}

pub(super) struct RawLine {
    pub label: String,
    /// COLUMN, BEAM, BRACE (a frame), LINK (a link, not converted yet) or another word (read as a frame).
    pub kind: String,
    pub i: String,
    pub j: String,
    /// End i lies this many stories below the story of the assignment.
    pub below: usize,
}

pub(super) struct RawArea {
    pub label: String,
    pub points: Vec<String>,
    /// Corner m lies `below[m]` stories below the story of the assignment.
    pub below: Vec<usize>,
}

#[derive(Default)]
pub(super) struct RawMesh {
    pub points: std::collections::BTreeMap<usize, [f64; 3]>,
    pub quads: std::collections::BTreeMap<usize, [usize; 4]>,
    pub sizes: Option<[usize; 2]>,
}

#[derive(Default)]
pub(super) struct Geometry {
    pub points: HashMap<String, PlanPoint>,
    pub lines: Vec<RawLine>,
    pub line_index: HashMap<String, usize>,
    pub areas: Vec<RawArea>,
    pub area_index: HashMap<String, usize>,
    pub numbered: bool,
    /// (plan point, story index) -> joint id.
    pub joints: HashMap<(String, usize), Id>,
    /// (line label, story index) -> index in `model.frames`.
    pub frames: HashMap<(String, usize), usize>,
    /// (area label, story index) -> index in `model.areas`.
    pub areas_on: HashMap<(String, usize), usize>,
    /// Stored meshes (`AREAUSERMESH`), keyed by index in `model.areas`.
    pub user_meshes: std::collections::BTreeMap<usize, RawMesh>,
    /// Links on a story (not converted yet), reported once.
    pub not_frames: HashSet<(String, usize)>,
    /// Frames and areas left out after numbering (their section is held or unknown), by index.
    pub removed_frames: HashSet<usize>,
    pub removed_areas: HashSet<usize>,
    /// Link name -> index in `model.links`.
    pub links: HashMap<String, usize>,
    /// Links left out with a property held back (already reported with it).
    pub removed_links: HashSet<String>,
    /// Groups that lost at least one member during import or cleanup.
    pub groups_lost_member: BTreeSet<String>,
    /// Nonlinear property types, declared separately from their direction records.
    link_laws: HashMap<String, LawKind>,
    /// Last active DOF seen on each link property (for `LINKPROPFORCEDISPL` records).
    link_last_dof: HashMap<String, String>,
}

const FRAME_KINDS: [&str; 3] = ["COLUMN", "BEAM", "BRACE"];

/// The type word of a link line.
const LINK: &str = "LINK";

/// `POINT`, `LINE` and `AREA` records.
pub(super) fn connectivity(ctx: &mut Ctx, rec: &mut Rec) {
    let units = ctx.units.clone();
    let label = rec.pos_text(0).unwrap_or("").to_string();
    match rec.rule.id {
        "point" => {
            let n = rec.pos.len().min(4);
            rec.used(n);
            let (Some(x), Some(y)) = (
                rec.pos_number(1, Dim::Length, &units),
                rec.pos_number(2, Dim::Length, &units),
            ) else {
                bad(ctx, rec, "a point needs x and y: left out");
                return;
            };
            let dz = rec.pos_number(3, Dim::Length, &units).unwrap_or(0.0);
            let order = ctx.geo.points.len();
            ctx.geo.points.insert(label, PlanPoint { x, y, dz, order });
        }
        "line" => {
            rec.used(5);
            let below = rec.pos.get(4).and_then(|t| t.number());
            let (Some(kind), Some(i), Some(j), Some(below)) =
                (rec.pos_text(1), rec.pos_text(2), rec.pos_text(3), below)
            else {
                bad(
                    ctx,
                    rec,
                    "a line needs a type, two points and a story offset: left out",
                );
                return;
            };
            if !FRAME_KINDS.contains(&kind) && kind != LINK {
                // The type word is not used on import (OSAB works the type out from the angle limits).
                ctx.report.unknown(
                    rec.record.line,
                    "value",
                    rec.section,
                    &rec.record.keyword,
                    "",
                    kind,
                    "a line type word not known: read as a frame",
                );
            }
            let line = RawLine {
                label: label.clone(),
                kind: kind.to_string(),
                i: i.to_string(),
                j: j.to_string(),
                below: below.max(0.0) as usize,
            };
            ctx.geo.line_index.insert(label, ctx.geo.lines.len());
            ctx.geo.lines.push(line);
        }
        _ => {
            let k = rec
                .pos
                .get(2)
                .and_then(|t| t.number())
                .unwrap_or(0.0)
                .max(0.0) as usize;
            rec.used(3 + 2 * k);
            if k < 3 || rec.pos.len() < 3 + 2 * k {
                bad(
                    ctx,
                    rec,
                    "an area needs at least 3 corners and their story offsets: left out",
                );
                return;
            }
            let points = (0..k)
                .map(|m| rec.pos_text(3 + m).unwrap_or("").to_string())
                .collect();
            let below = (0..k)
                .map(|m| {
                    rec.pos
                        .get(3 + k + m)
                        .and_then(|t| t.number())
                        .unwrap_or(0.0)
                        .max(0.0) as usize
                })
                .collect();
            ctx.geo
                .area_index
                .insert(label.clone(), ctx.geo.areas.len());
            ctx.geo.areas.push(RawArea {
                label,
                points,
                below,
            });
        }
    }
}

fn bad(ctx: &mut Ctx, rec: &Rec, effect: &str) {
    let values: Vec<&str> = rec.pos.iter().map(|t| t.as_str()).collect();
    ctx.report.unknown(
        rec.record.line,
        "value",
        rec.section,
        &rec.record.keyword,
        "",
        &values.join(" "),
        effect,
    );
}

/// The first two positional tokens of the records of a section: (label, story).
fn label_story<'a>(file: &'a KeywordFile, section: &str, keyword: &str) -> Vec<(&'a str, &'a str)> {
    let Some(s) = file.section(section) else {
        return Vec::new();
    };
    s.records
        .iter()
        .filter(|r| r.keyword == keyword)
        .filter_map(|r| Some((r.tokens.first()?.as_str(), r.tokens.get(1)?.as_str())))
        .collect()
}

/// The records `LINK "k" POINT1 "story" "p" POINT2 "story" "p"`: the name and the (story, point) of each end.
fn link_records(file: &KeywordFile) -> Vec<(&str, [(&str, &str); 2])> {
    let Some(s) = file.section("LINK CONNECTIVITIES") else {
        return Vec::new();
    };
    s.records
        .iter()
        .filter(|r| r.keyword == "LINK")
        .filter_map(|r| {
            let t = &r.tokens;
            let end = |key: &str| {
                let k = t.iter().position(|x| x.is_word() && x.as_str() == key)?;
                Some((t.get(k + 1)?.as_str(), t.get(k + 2)?.as_str()))
            };
            Some((t.first()?.as_str(), [end("POINT1")?, end("POINT2")?]))
        })
        .collect()
}

/// `LINK` records: read with the numbering ([`number`]).
pub(super) fn link(_ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    rec.take_all();
}

/// `LINKASSIGN "k" PROPERTY "p" [ANG a]`: the link's property and the angle of its local 2 and 3 about 1.
pub(super) fn link_assign(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    let Some(&k) = ctx.geo.links.get(&name) else {
        rec.unknown_value("", &name, &mut ctx.report);
        rec.take_all();
        return;
    };
    let id = ctx.model.links[k].id.0.clone();
    rec.object = Some(id.clone());
    // An unnamed property (" ", the program's own spelling for a link without one) is none.
    if let Some(p) = rec.take_text("PROPERTY").filter(|p| !p.trim().is_empty()) {
        if ctx.uses_held("link property", p, &id) {
            ctx.model.links[k].property = None;
            ctx.geo.removed_links.insert(id.clone());
        } else if ctx.model.link_properties.iter().any(|q| q.id.0 == p) {
            ctx.model.links[k].property = Some(Id(p.to_string()));
        } else {
            rec.unknown_value("PROPERTY", p, &mut ctx.report);
        }
    }
    if let Some(a) = rec.take_number("ANG", &ctx.units, &mut ctx.report) {
        ctx.model.links[k].angle = a;
    }
}

/// After every record: links without a property (none assigned, or one left out), links whose two joints are at
/// one point and properties with a negative stiffness are left out and reported (the analysis refuses them).
pub(super) fn finish_links(ctx: &mut Ctx) {
    let bad: HashSet<String> = ctx
        .model
        .link_properties
        .iter()
        .filter(|p| p.stiffness.values().any(|k| *k < 0.0))
        .map(|p| p.id.0.clone())
        .collect();
    for p in &bad {
        ctx.report.drop(
            "link-prop.negative",
            "link properties with a negative stiffness",
            "the analysis refuses them: left out with their links",
            Some(p),
        );
    }
    ctx.model.link_properties.retain(|p| !bad.contains(&p.id.0));
    // The text writes no `DJ` on a fixed direction, so a property fixed in U2 or U3 comes without the shear
    // distance it may hold: 0 (the shear at end j) is used, and the moment the link passes can differ.
    for p in &ctx.model.link_properties {
        let lost = |dof: &str, dj: f64| p.fixed.iter().any(|d| d == dof) && dj == 0.0;
        if lost("U2", p.dj2) || lost("U3", p.dj3) {
            ctx.report.drop(
                "link-prop.fixed-shear-distance",
                "link properties fixed in U2 or U3",
                "the shear distance of a fixed direction is not in the text; 0 is used",
                Some(&p.id.0),
            );
        }
    }
    let at: HashMap<&Id, [f64; 3]> = ctx
        .model
        .nodes
        .iter()
        .map(|n| (&n.id, [n.x, n.y, n.z]))
        .collect();
    let mut gone: HashSet<String> = HashSet::new();
    for l in &ctx.model.links {
        if ctx.geo.removed_links.contains(&l.id.0) {
            gone.insert(l.id.0.clone());
            continue;
        }
        let usable = l.property.as_ref().is_some_and(|p| !bad.contains(&p.0));
        let why = if !usable {
            Some(("link.no-property", "links without a property they can use"))
        } else {
            let (a, b) = (at[&l.nodes[0]], at[&l.nodes[1]]);
            let len =
                ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
            (len < 1e-9).then_some((
                "link.zero-length",
                "links whose two joints are at one point",
            ))
        };
        if let Some((rule, what)) = why {
            ctx.report.drop(
                rule,
                what,
                "the analysis refuses them: left out",
                Some(&l.id.0),
            );
            gone.insert(l.id.0.clone());
        }
    }
    if !gone.is_empty() {
        ctx.model.links.retain(|l| !gone.contains(&l.id.0));
        ctx.report
            .names
            .retain(|n| !(n.kind == "link" && gone.contains(&n.id)));
        groups_without(ctx, &gone);
    }
    if !ctx.model.links.is_empty() {
        ctx.report.count("links", ctx.model.links.len());
    }
}

/// Finds and numbers every object (see the module notes). Lines and areas whose ends or corners fall below
/// the base, or that name points the file does not have, are left out and reported here; assignments that
/// name no object are reported by their handlers.
pub(super) fn number(ctx: &mut Ctx, file: &KeywordFile) {
    finish_link_properties(ctx);
    ctx.geo.numbered = true;
    let story_names: Vec<String> = ctx.model.stories.iter().map(|s| s.id.0.clone()).collect();
    let story_z: Vec<f64> = ctx.model.stories.iter().map(|s| s.z).collect();

    // Lines and areas on their stories, in (story, file order).
    let mut line_on: BTreeSet<(usize, usize)> = BTreeSet::new();
    for (l, s) in label_story(file, "LINE ASSIGNS", "LINEASSIGN") {
        if let (Some(&li), Some(&si)) = (ctx.geo.line_index.get(l), ctx.story_index.get(s)) {
            line_on.insert((si, li));
        }
    }
    let mut area_on: BTreeSet<(usize, usize)> = BTreeSet::new();
    for (a, s) in label_story(file, "AREA ASSIGNS", "AREAASSIGN") {
        if let (Some(&ai), Some(&si)) = (ctx.geo.area_index.get(a), ctx.story_index.get(s)) {
            area_on.insert((si, ai));
        }
    }

    // Joints: ends, corners, assigned and loaded points. An object naming a point the file lacks is left
    // out (and makes no joints).
    let mut joint_keys: BTreeSet<(usize, usize, String)> = BTreeSet::new();
    let mut missing: BTreeSet<String> = BTreeSet::new();
    let geo = &ctx.geo;
    let mut known = |p: &str| -> bool {
        let ok = geo.points.contains_key(p);
        if !ok {
            missing.insert(p.to_string());
        }
        ok
    };
    let mut frames_on = Vec::new();
    for &(si, li) in &line_on {
        let l = &geo.lines[li];
        if l.below > si {
            ctx.report.note(format!(
                "line {} on story {}: its end lies below the base: left out",
                l.label, story_names[si]
            ));
            continue;
        }
        if known(&l.i) & known(&l.j) {
            frames_on.push((si, li));
        }
    }
    let mut areas_on = Vec::new();
    for &(si, ai) in &area_on {
        let a = &geo.areas[ai];
        if a.below.iter().any(|&b| b > si) {
            ctx.report.note(format!(
                "area {} on story {}: a corner lies below the base: left out",
                a.label, story_names[si]
            ));
            continue;
        }
        if a.points.iter().filter(|p| !known(p)).count() == 0 {
            areas_on.push((si, ai));
        }
    }
    let mut key = |p: &str, si: usize| {
        if let Some(pt) = geo.points.get(p) {
            joint_keys.insert((si, pt.order, p.to_string()));
        }
    };
    for &(si, li) in &frames_on {
        let l = &geo.lines[li];
        key(&l.i, si - l.below);
        key(&l.j, si);
    }
    for &(si, ai) in &areas_on {
        let a = &geo.areas[ai];
        for (p, &b) in a.points.iter().zip(&a.below) {
            key(p, si - b);
        }
    }
    // Links: `LINK "k" POINT1 "story" "p" POINT2 "story" "p"`; their ends are joints too.
    let mut links_raw: Vec<(String, [(String, usize); 2])> = Vec::new();
    for (name, ends) in link_records(file) {
        let at =
            |(story, p): &(&str, &str)| ctx.story_index.get(*story).map(|&si| (p.to_string(), si));
        match (at(&ends[0]), at(&ends[1])) {
            (Some(a), Some(b)) => {
                if known(&a.0) & known(&b.0) {
                    links_raw.push((name.to_string(), [a, b]));
                }
            }
            _ => ctx.report.note(format!(
                "link {name}: an end names a story the file does not have: left out"
            )),
        }
    }
    for (_, ends) in &links_raw {
        for (p, si) in ends {
            key(p, *si);
        }
    }
    for (section, keyword) in [
        ("POINT ASSIGNS", "POINTASSIGN"),
        ("POINT OBJECT LOADS", "POINTLOAD"),
    ] {
        for (p, s) in label_story(file, section, keyword) {
            if let Some(&si) = ctx.story_index.get(s) {
                key(p, si);
            }
        }
    }
    for section in file.sections.iter().filter(|s| s.name == "LOAD CASES") {
        let rule = super::rules::keyword("LOAD CASES", "LOADCASE").expect("load case rule");
        for record in section.records.iter().filter(|r| r.keyword == "LOADCASE") {
            let mut rec = Rec::new(record, &section.name, rule);
            if rec.peek_text("LOADCONTROL") == Some("Displacement")
                && rec.peek_text("MONITOREDDISPL") == Some("Joint")
                && matches!(rec.peek_text("DOF"), Some("U1" | "U2" | "U3"))
            {
                if let Some([point, story]) = rec.take("JOINT").as_deref() {
                    if let Some(&si) = ctx.story_index.get(story.as_str()) {
                        key(point.as_str(), si);
                    }
                }
            }
        }
    }
    for p in &missing {
        ctx.report.unknown(
            0,
            "value",
            "POINT COORDINATES",
            "POINT",
            "",
            p,
            "a line or area names a point the file does not define: the object is left out",
        );
    }

    // Number them.
    for (n, (si, _, p)) in joint_keys.iter().enumerate() {
        let id = Id((n + 1).to_string());
        let pt = &ctx.geo.points[p];
        ctx.model.nodes.push(Node {
            id: id.clone(),
            x: pt.x,
            y: pt.y,
            z: story_z[*si] - pt.dz,
            in_mesh: None,
            diaphragm: None,
        });
        ctx.report.names.push(Name {
            kind: "joint".into(),
            id: id.0.clone(),
            label: p.clone(),
            story: Some(story_names[*si].clone()),
        });
        ctx.geo.joints.insert((p.clone(), *si), id);
    }
    // Links in the file's order, K1, K2, ...; their property and angle come with LINKASSIGN.
    for (name, [a, b]) in &links_raw {
        let id = format!("K{}", ctx.model.links.len() + 1);
        let nodes = [ctx.geo.joints[a].clone(), ctx.geo.joints[b].clone()];
        ctx.report.names.push(Name {
            kind: "link".into(),
            id: id.clone(),
            label: name.clone(),
            story: Some(story_names[b.1].clone()),
        });
        ctx.geo.links.insert(name.clone(), ctx.model.links.len());
        ctx.model.links.push(Link {
            id: Id(id),
            kind: LinkKind::Linear,
            nodes,
            property: None,
            angle: 0.0,
            direction: None,
        });
    }
    let mut n_frames = 0;
    for &(si, li) in &frames_on {
        let l = &ctx.geo.lines[li];
        if l.kind == LINK {
            ctx.geo.not_frames.insert((l.label.clone(), si));
            ctx.report.drop(
                "line.not-frame",
                "LINE records of kind LINK (the program that wrote the file writes links in LINK CONNECTIVITIES and does not read this kind word)",
                "left out",
                Some(&format!("{}@{}", l.label, story_names[si])),
            );
            continue;
        }
        n_frames += 1;
        let id = format!("M{n_frames}");
        let ji = ctx.geo.joints[&(l.i.clone(), si - l.below)].clone();
        let jj = ctx.geo.joints[&(l.j.clone(), si)].clone();
        let frame: Frame = serde_json::from_value(json!({
            "id": id, "type": "frame", "nodes": [ji, jj]
        }))
        .expect("a frame");
        ctx.report.names.push(Name {
            kind: "frame".into(),
            id: id.clone(),
            label: l.label.clone(),
            story: Some(story_names[si].clone()),
        });
        ctx.geo
            .frames
            .insert((l.label.clone(), si), ctx.model.frames.len());
        ctx.model.frames.push(frame);
    }
    for (n, &(si, ai)) in areas_on.iter().enumerate() {
        let a = &ctx.geo.areas[ai];
        let id = format!("A{}", n + 1);
        let nodes: Vec<Id> = a
            .points
            .iter()
            .zip(&a.below)
            .map(|(p, &b)| ctx.geo.joints[&(p.clone(), si - b)].clone())
            .collect();
        let area: Area =
            serde_json::from_value(json!({ "id": id, "nodes": nodes })).expect("an area");
        ctx.report.names.push(Name {
            kind: "area".into(),
            id: id.clone(),
            label: a.label.clone(),
            story: Some(story_names[si].clone()),
        });
        ctx.geo
            .areas_on
            .insert((a.label.clone(), si), ctx.model.areas.len());
        ctx.model.areas.push(area);
    }

    let unassigned_lines = ctx.geo.lines.len()
        - line_on
            .iter()
            .map(|(_, li)| li)
            .collect::<HashSet<_>>()
            .len();
    if unassigned_lines > 0 {
        ctx.report.ignore(
            "line.unassigned",
            "a line on no story (no assignment): not in the model",
            unassigned_lines,
        );
    }
    let unassigned_areas = ctx.geo.areas.len()
        - area_on
            .iter()
            .map(|(_, ai)| ai)
            .collect::<HashSet<_>>()
            .len();
    if unassigned_areas > 0 {
        ctx.report.ignore(
            "area.unassigned",
            "an area on no story (no assignment): not in the model",
            unassigned_areas,
        );
    }
    let counts = [
        ("joints", ctx.model.nodes.len()),
        ("frames", ctx.model.frames.len()),
        ("areas", ctx.model.areas.len()),
    ];
    for (k, n) in counts {
        if n > 0 {
            ctx.report.count(k, n);
        }
    }
}

/// The story index of a record's second positional token, reported when the story is unknown.
pub(super) fn story_of(ctx: &mut Ctx, rec: &Rec) -> Option<usize> {
    let s = rec.pos_text(1).unwrap_or("");
    let si = ctx.story_index.get(s).copied();
    if si.is_none() {
        ctx.report.unknown(
            rec.record.line,
            "value",
            rec.section,
            &rec.record.keyword,
            "",
            s,
            "no such story: record left out",
        );
    }
    si
}

/// Reports a record naming an object that is not in the model, once per record.
pub(super) fn no_object(ctx: &mut Ctx, rec: &Rec, what: &str) {
    let label = rec.pos_text(0).unwrap_or("");
    let story = rec.pos_text(1).unwrap_or("");
    ctx.report.unknown(
        rec.record.line,
        "value",
        rec.section,
        &rec.record.keyword,
        "",
        &format!("{label} {story}"),
        &format!("names no {what} on that story: record left out"),
    );
}

/// The unit normal of an area (Newell's, from its corners; +Z for an area without one).
pub(super) fn area_normal(ctx: &Ctx, area: usize) -> [f64; 3] {
    let nodes: HashMap<&Id, &Node> = ctx.model.nodes.iter().map(|n| (&n.id, n)).collect();
    let pts: Vec<[f64; 3]> = ctx.model.areas[area]
        .nodes
        .iter()
        .filter_map(|id| nodes.get(id).map(|n| [n.x, n.y, n.z]))
        .collect();
    let mut n = [0.0; 3];
    for k in 0..pts.len() {
        let (a, b) = (pts[k], pts[(k + 1) % pts.len()]);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if len == 0.0 {
        return [0.0, 0.0, 1.0];
    }
    [n[0] / len, n[1] / len, n[2] / len]
}

/// Whether an area is level: its corners' heights within 1 mm of each other.
pub(super) fn is_level(ctx: &Ctx, area: usize) -> bool {
    let z: Vec<f64> = ctx.model.areas[area]
        .nodes
        .iter()
        .filter_map(|id| ctx.model.nodes.iter().find(|n| &n.id == id).map(|n| n.z))
        .collect();
    let (lo, hi) = z
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), &v| {
            (a.min(v), b.max(v))
        });
    hi - lo <= 1e-3 / ctx.model.units.metres()
}

/// Whether an area is a floor by OSAB's angle limit (it slopes less than 20 degrees), from its corners.
pub(super) fn is_floor(ctx: &Ctx, area: usize) -> bool {
    let n = area_normal(ctx, area);
    let slope = n[2].abs().clamp(-1.0, 1.0).acos().to_degrees();
    let limit = ctx.model.angle_limits.map(|a| a.beam_floor).unwrap_or(20.0);
    slope < limit
}

/// `GROUP "g"` (a group) and `GROUP "g" POINT|LINE|AREA "label" "story"` (one member). Read once the objects
/// are numbered; members left out with their object are taken out of the group at the end of the import.
pub(super) fn group(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    let gi = match ctx.model.groups.iter().position(|g| g.id.0 == name) {
        Some(i) => i,
        None => {
            ctx.model.groups.push(Group {
                id: Id(name.clone()),
                color: None,
                nodes: Vec::new(),
                frames: Vec::new(),
                links: Vec::new(),
                areas: Vec::new(),
            });
            ctx.model.groups.len() - 1
        }
    };
    for kind in ["POINT", "LINE", "AREA"] {
        while let Some(v) = rec.take(kind) {
            let label = v
                .first()
                .map(|t| t.as_str().to_string())
                .unwrap_or_default();
            let story = v.get(1).map(|t| t.as_str()).unwrap_or("");
            let Some(&si) = ctx.story_index.get(story) else {
                member_left_out(ctx, &name);
                continue;
            };
            let key = (label, si);
            let geo = &ctx.geo;
            let member = match kind {
                "POINT" => geo.joints.get(&key).map(|id| (0, id.clone())),
                "LINE" => geo
                    .frames
                    .get(&key)
                    .map(|&i| (1, ctx.model.frames[i].id.clone())),
                _ => geo
                    .areas_on
                    .get(&key)
                    .map(|&i| (2, ctx.model.areas[i].id.clone())),
            };
            let g = &mut ctx.model.groups[gi];
            match member {
                Some((0, id)) => g.nodes.push(id),
                Some((1, id)) => g.frames.push(id),
                Some((_, id)) => g.areas.push(id),
                None => member_left_out(ctx, &name),
            }
        }
    }
    while let Some(v) = rec.take("LINK") {
        let label = v
            .first()
            .map(|t| t.as_str().to_string())
            .unwrap_or_default();
        let member = ctx
            .geo
            .links
            .get(&label)
            .map(|&k| ctx.model.links[k].id.clone());
        match member {
            Some(id) => ctx.model.groups[gi].links.push(id),
            None => member_left_out(ctx, &name),
        }
    }
}

fn member_left_out(ctx: &mut Ctx, group: &str) {
    ctx.geo.groups_lost_member.insert(group.to_string());
    ctx.report.drop(
        "group.member-left-out",
        "group members that are not in the model (an object left out, or no such object on that story)",
        "left out of the group",
        Some(group),
    );
}

/// Takes the objects left out at the end of the import out of the groups.
pub(super) fn groups_without(ctx: &mut Ctx, gone: &HashSet<String>) {
    for g in &mut ctx.model.groups {
        let before = g.frames.len() + g.areas.len() + g.links.len();
        g.frames.retain(|id| !gone.contains(&id.0));
        g.areas.retain(|id| !gone.contains(&id.0));
        g.links.retain(|id| !gone.contains(&id.0));
        if g.frames.len() + g.areas.len() + g.links.len() < before {
            ctx.geo.groups_lost_member.insert(g.id.0.clone());
        }
    }
}

/// `LINKPROP "k" TYPE "LINEAR"` (a link property), `LINKPROP "k" DOF "U1" [FIXED "Yes"]` (a direction used,
/// fixed or a spring) and `LINKPROP "k" U1STIFF k` (its stiffness). A property of another type is held back
/// (reported with the links that use it). A direction not named is free.
pub(super) fn link_property(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    if ctx.is_held("link property", &name) {
        rec.take_all();
        return;
    }
    if let Some((kind, rule)) = rec.option("TYPE") {
        match kind.to_ascii_uppercase().as_str() {
            "GAP" => {
                ctx.geo.link_laws.insert(name.clone(), LawKind::Gap);
            }
            "HOOK" => {
                ctx.geo.link_laws.insert(name.clone(), LawKind::Hook);
            }
            "MULTILINEAR ELASTIC" => {
                ctx.geo.link_laws.insert(name.clone(), LawKind::Multilinear);
            }
            "MULTILINEAR PLASTIC" => {
                ctx.geo.link_laws.insert(name.clone(), LawKind::Plastic);
            }
            _ if matches!(rule.map(|r| r.status), Some(Status::Map)) => {}
            _ => {
                hold_link_property(ctx, &name, kind, None);
                rec.take_all();
                return;
            }
        }
    }
    let law = ctx.geo.link_laws.get(&name).copied();
    let i = match ctx
        .model
        .link_properties
        .iter()
        .position(|p| p.id.0 == name)
    {
        Some(i) => i,
        None => {
            ctx.model.link_properties.push(LinkProperty {
                id: Id(name.clone()),
                fixed: Vec::new(),
                stiffness: BTreeMap::new(),
                dj2: 0.0,
                dj3: 0.0,
                nonlinear: BTreeMap::new(),
                fiber_hinge: None,
            });
            ctx.model.link_properties.len() - 1
        }
    };
    for (key, dof) in [
        ("U1STIFF", "U1"),
        ("U2STIFF", "U2"),
        ("U3STIFF", "U3"),
        ("R1STIFF", "R1"),
        ("R2STIFF", "R2"),
        ("R3STIFF", "R3"),
    ] {
        if let Some(k) = rec.take_number(key, &ctx.units, &mut ctx.report) {
            // A fixed direction has no stiffness.
            let p = &mut ctx.model.link_properties[i];
            if !p.fixed.iter().any(|d| d == dof) {
                p.stiffness.insert(dof.to_string(), k);
            }
        }
    }
    let Some(dof) = rec.choose_or_drop("DOF", &mut ctx.report) else {
        return;
    };
    ctx.geo.link_last_dof.insert(name.clone(), dof.to_string());
    let fixed = rec.take_yes("FIXED", &mut ctx.report) == Some(true);
    let dj = rec.take_number("DJ", &ctx.units, &mut ctx.report);
    if let Some(law) = law {
        let dim = if dof.starts_with('U') {
            Dim::Spring
        } else {
            Dim::RotSpring
        };
        let effective = rec.take_number_as("KE", dim, &ctx.units, &mut ctx.report);
        let nonlinear = rec.choose("NONLIN", &mut ctx.report).is_some();
        let multilinear = matches!(law, LawKind::Multilinear | LawKind::Plastic);
        let hystype = if law == LawKind::Plastic {
            rec.choose("HYSTYPE", &mut ctx.report)
        } else {
            None
        };
        let pivot_nums = if law == LawKind::Plastic {
            (
                rec.take_number("ALPHA1", &ctx.units, &mut ctx.report),
                rec.take_number("ALPHA2", &ctx.units, &mut ctx.report),
                rec.take_number("BETA1", &ctx.units, &mut ctx.report),
                rec.take_number("BETA2", &ctx.units, &mut ctx.report),
                rec.take_number("ETA", &ctx.units, &mut ctx.report),
            )
        } else {
            (None, None, None, None, None)
        };
        let (stiffness, opening) = if multilinear {
            (None, None)
        } else {
            (
                rec.take_number_as("K", dim, &ctx.units, &mut ctx.report),
                rec.take_number("OPEN", &ctx.units, &mut ctx.report),
            )
        };
        if nonlinear {
            let kind = match law {
                LawKind::Gap => "GAP",
                LawKind::Hook => "HOOK",
                LawKind::Multilinear => "MULTILINEAR ELASTIC",
                LawKind::Plastic => "MULTILINEAR PLASTIC",
            };
            if law != LawKind::Plastic && dof != "U1" {
                hold_link_property(ctx, &name, kind, Some(dof));
                ctx.report
                    .note(format!("link property {name}: {kind} law in {dof}"));
                return;
            }
            if law == LawKind::Plastic && !fixed {
                let hys = match hystype {
                    Some("Kinematic") => Some(Hysteresis::Kinematic),
                    Some("Takeda") => Some(Hysteresis::Takeda),
                    Some("Pivot") => Some(Hysteresis::Pivot),
                    Some("Isotropic") => Some(Hysteresis::Isotropic),
                    _ => None,
                };
                let pivot = match hys {
                    Some(Hysteresis::Pivot) => match pivot_nums {
                        (Some(alpha1), Some(alpha2), Some(beta1), Some(beta2), eta)
                            if alpha1.is_finite()
                                && alpha1 > 0.0
                                && alpha2.is_finite()
                                && alpha2 > 0.0
                                && beta1.is_finite()
                                && beta1 > 0.0
                                && beta2.is_finite()
                                && beta2 > 0.0 =>
                        {
                            if let Some(e) = eta.filter(|e| *e != 0.0) {
                                ctx.report.drop(
                                    "link-prop.pivot.eta",
                                    "pivot hysteresis with eta != 0",
                                    &format!("only eta = 0 is supported (got {e}); eta = 0 used"),
                                    Some(&name),
                                );
                            }
                            Some(PivotParams {
                                alpha1,
                                alpha2,
                                beta1,
                                beta2,
                                eta: 0.0,
                            })
                        }
                        _ => {
                            hold_link_property(ctx, &name, kind, None);
                            return;
                        }
                    },
                    Some(_) => None,
                    None => {
                        hold_link_property(ctx, &name, kind, None);
                        return;
                    }
                };
                ctx.model.link_properties[i]
                    .nonlinear
                    .entry(dof.to_string())
                    .or_insert(LinkLaw {
                        law,
                        stiffness: 0.0,
                        opening: 0.0,
                        points: Vec::new(),
                        hysteresis: hys,
                        pivot,
                        static_stops: Vec::new(),
                        limits: Default::default(),
                    });
            } else if law == LawKind::Multilinear && !fixed {
                ctx.model.link_properties[i]
                    .nonlinear
                    .entry(dof.to_string())
                    .or_insert(LinkLaw {
                        law,
                        stiffness: 0.0,
                        opening: 0.0,
                        points: Vec::new(),
                        hysteresis: None,
                        pivot: None,
                        static_stops: Vec::new(),
                        limits: Default::default(),
                    });
            } else {
                match (stiffness, opening) {
                    (Some(stiffness), Some(opening))
                        if !fixed
                            && stiffness.is_finite()
                            && stiffness > 0.0
                            && opening.is_finite()
                            && opening >= 0.0 =>
                    {
                        ctx.model.link_properties[i].nonlinear.insert(
                            dof.to_string(),
                            LinkLaw {
                                law,
                                stiffness,
                                opening,
                                points: Vec::new(),
                                hysteresis: None,
                                pivot: None,
                                static_stops: Vec::new(),
                                limits: Default::default(),
                            },
                        );
                    }
                    _ => {
                        hold_link_property(ctx, &name, kind, None);
                        return;
                    }
                }
            }
        }
        if let Some(k) = effective.filter(|_| !fixed) {
            ctx.model.link_properties[i]
                .stiffness
                .insert(dof.to_string(), k);
        }
    }
    let p = &mut ctx.model.link_properties[i];
    match (dof, dj) {
        ("U2", Some(d)) => p.dj2 = d,
        ("U3", Some(d)) => p.dj3 = d,
        _ => {}
    }
    if fixed && !p.fixed.iter().any(|d| d == dof) {
        p.fixed.push(dof.to_string());
        p.stiffness.remove(dof);
    }
}

/// The point records follow the nonlinear direction record and keep their order.
pub(super) fn link_point(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("");
    let Some(kind) = ctx.geo.link_laws.get(name).copied() else {
        ctx.report.unknown(
            rec.record.line,
            "keyword",
            "LINK PROPERTIES",
            "LINKPROPFORCEDISPL",
            "",
            "",
            "record left out",
        );
        rec.take_all();
        return;
    };
    if !matches!(kind, LawKind::Multilinear | LawKind::Plastic) {
        ctx.report.unknown(
            rec.record.line,
            "keyword",
            "LINK PROPERTIES",
            "LINKPROPFORCEDISPL",
            "",
            "",
            "record left out",
        );
        rec.take_all();
        return;
    }
    if ctx.is_held("link property", name) {
        rec.take_all();
        return;
    }
    let dof = ctx
        .geo
        .link_last_dof
        .get(name)
        .map(String::as_str)
        .unwrap_or("U1");
    let (disp_dim, force_dim) = if dof.starts_with('U') {
        (Dim::Length, Dim::Force)
    } else {
        (Dim::None, Dim::Moment)
    };
    let point = (
        rec.take_number_as("DISPL", disp_dim, &ctx.units, &mut ctx.report),
        rec.take_number_as("FORCE", force_dim, &ctx.units, &mut ctx.report),
    );
    let law = ctx
        .model
        .link_properties
        .iter_mut()
        .find(|p| p.id.0 == name)
        .and_then(|p| p.nonlinear.get_mut(dof));
    if let (Some(law), (Some(d), Some(f))) = (law, point) {
        law.points.push([d, f]);
    } else {
        let kind_str = if kind == LawKind::Plastic {
            "MULTILINEAR PLASTIC"
        } else {
            "MULTILINEAR ELASTIC"
        };
        hold_link_property(ctx, name, kind_str, None);
    }
}

fn hold_link_property(ctx: &mut Ctx, name: &str, kind: &str, direction: Option<&str>) {
    let upper = kind.to_ascii_uppercase();
    let (rule, effect) = match (upper.as_str(), direction) {
        ("HOOK" | "GAP", Some(direction)) => (
            super::rules::LINK_LAW_DIRECTION.0,
            format!("{} ({direction})", super::rules::LINK_LAW_DIRECTION.1),
        ),
        ("HOOK", _) => (
            "link-prop.type.hook",
            "a hook link (tension only) is nonlinear and OSAB analyses linear models (with P-Delta): \
             the links using it are left out, so what they brace or hold is not held".into(),
        ),
        ("GAP", _) => (
            "link-prop.type.gap",
            "a gap link (compression only) is nonlinear and OSAB analyses linear models (with \
             P-Delta): the links using it are left out, so what they brace or hold is not held".into(),
        ),
        ("MULTILINEAR ELASTIC", Some(direction)) => (
            MULTILINEAR_DIRECTION.0,
            format!("{} ({direction})", MULTILINEAR_DIRECTION.1),
        ),
        ("MULTILINEAR ELASTIC", None) => (
            MULTILINEAR_CURVE.0,
            MULTILINEAR_CURVE.1.into(),
        ),
        ("MULTILINEAR PLASTIC", None) => (
            "link-prop.plastic.curve",
            "plastic link properties need a valid hysteresis rule and backbone curve".into(),
        ),
        _ => (
            "link-prop.type.other",
            "only linear link properties are converted: the links using it are left out".into(),
        ),
    };
    ctx.hold(
        "link property",
        name,
        rule,
        format!("link properties of type \"{kind}\""),
        effect,
    );
}

/// Held properties are reported with the link assignments, or as unused if no link names them.
fn finish_link_properties(ctx: &mut Ctx) {
    let valid_curve = |law: &LinkLaw| {
        law.points.len() >= 2
            && law.points.contains(&[0.0, 0.0])
            && law.points.iter().flatten().all(|v| v.is_finite())
            && law.points.windows(2).all(|w| w[0][0] < w[1][0])
    };
    for p in std::mem::take(&mut ctx.model.link_properties) {
        let name = &p.id.0;
        let bad = match ctx.geo.link_laws.get(name) {
            Some(LawKind::Plastic) => {
                p.nonlinear.is_empty()
                    || p.nonlinear.iter().any(|(dof, law)| {
                        p.fixed.iter().any(|d| d == dof)
                            || law.law != LawKind::Plastic
                            || !valid_curve(law)
                    })
            }
            Some(_) => {
                p.fixed.iter().any(|d| d == "U1")
                    || p.nonlinear
                        .get("U1")
                        .is_none_or(|law| law.law == LawKind::Multilinear && !valid_curve(law))
            }
            None => false,
        };
        if bad {
            let law = ctx.geo.link_laws[name];
            let kind = match law {
                LawKind::Gap => "GAP",
                LawKind::Hook => "HOOK",
                LawKind::Multilinear => "MULTILINEAR ELASTIC",
                LawKind::Plastic => "MULTILINEAR PLASTIC",
            };
            hold_link_property(ctx, name, kind, None);
        }
        if !ctx.is_held("link property", name) {
            ctx.model.link_properties.push(p);
        }
    }
}
