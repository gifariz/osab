//! Plan objects once per label (a plan point per joint label, a connectivity record per line and area label)
//! and each object's assignments on its story.

use std::collections::{HashMap, HashSet};

use osab_solver::model::{AreaCardinal, AreaMesh, EndOffsets, Fix, OutputStations, Release};
use osab_solver::Id;

use super::super::rules::{AREA_MODIFIER_KEYS, LINE_MODIFIER_KEYS};
use super::{number, text, word, Out};
use crate::report::Name;

/// A plan point's name: the joint label's number (`J12` -> `12`).
fn point_name(label: &str) -> String {
    label
        .trim_start_matches(|c: char| c.is_ascii_alphabetic())
        .to_string()
}

/// What the writers need of the objects: each joint's point name and story, the frames and areas left out
/// because their label's connectivity does not fit them.
pub(super) struct Placed {
    pub point: HashMap<Id, (String, usize)>,
    pub skip_frames: HashSet<usize>,
    pub skip_areas: HashSet<usize>,
    /// Each link's name in the text (none when an end has no point).
    pub links: Vec<Option<String>>,
}

pub(super) fn placed(out: &Out) -> Placed {
    let mut point = HashMap::new();
    for (k, n) in out.m.nodes.iter().enumerate() {
        if let Some(p) = &out.labels.nodes[k] {
            point.insert(n.id.clone(), (point_name(&p.label), p.story));
        }
    }
    Placed {
        point,
        skip_frames: HashSet::new(),
        skip_areas: HashSet::new(),
        links: Vec::new(),
    }
}

/// `POINT`, `LINE` and `AREA` records.
pub(super) fn connectivity(out: &mut Out) {
    let mut pl = placed(out);
    out.section("POINT COORDINATES");
    let mut written: HashSet<String> = HashSet::new();
    for (k, n) in out.m.nodes.clone().iter().enumerate() {
        let Some(p) = out.labels.nodes[k].clone() else {
            continue;
        };
        let name = point_name(&p.label);
        if !written.insert(name.clone()) {
            continue;
        }
        let dz = out.levels.get(p.story).map_or(0.0, |l| l.1) - n.z;
        let mut r = vec![text(&name), number(n.x), number(n.y)];
        if dz != 0.0 {
            r.push(number(dz));
        }
        out.record("POINT", r);
        out.report.names.push(Name {
            kind: "joint".into(),
            id: n.id.0.clone(),
            label: name.clone(),
            story: Some(out.story(p.story).to_string()),
        });
    }

    out.section("LINE CONNECTIVITIES");
    let mut lines: HashMap<String, (String, String, usize)> = HashMap::new();
    for (k, f) in out.m.frames.clone().iter().enumerate() {
        let Some(p) = out.labels.frames[k].clone() else {
            pl.skip_frames.insert(k);
            continue;
        };
        let (Some((pi, si)), Some((pj, sj))) = (
            pl.point.get(&f.nodes[0]).cloned(),
            pl.point.get(&f.nodes[1]).cloned(),
        ) else {
            pl.skip_frames.insert(k);
            continue;
        };
        if sj != p.story || si > p.story {
            out.report.internal.push(format!(
                "frame {}: its ends are not on its story and below it",
                f.id
            ));
            pl.skip_frames.insert(k);
            continue;
        }
        let geometry = (pi, pj, p.story - si);
        match lines.get(&p.label) {
            Some(g) if *g == geometry => {}
            Some(_) => {
                out.report.note(format!(
                    "frame {}: its joints are not those of the other frames labelled {}: not written",
                    f.id, p.label
                ));
                out.report.not_written(
                    "frames (label geometry)",
                    "joints differ from the label's",
                    1,
                );
                pl.skip_frames.insert(k);
                continue;
            }
            None => {
                let kind = match p.label.chars().next() {
                    Some('C') => "COLUMN",
                    Some('B') => "BEAM",
                    _ => "BRACE",
                };
                let label = out.quoted(&p.label);
                out.record(
                    "LINE",
                    vec![
                        label,
                        word(kind),
                        text(&geometry.0),
                        text(&geometry.1),
                        number(geometry.2 as f64),
                    ],
                );
                lines.insert(p.label.clone(), geometry);
            }
        }
        out.report.names.push(Name {
            kind: "frame".into(),
            id: f.id.0.clone(),
            label: p.label.clone(),
            story: Some(out.story(p.story).to_string()),
        });
    }

    out.section("AREA CONNECTIVITIES");
    let mut areas: HashMap<String, (Vec<String>, Vec<usize>)> = HashMap::new();
    for (k, a) in out.m.areas.clone().iter().enumerate() {
        let Some(p) = out.labels.areas[k].clone() else {
            pl.skip_areas.insert(k);
            continue;
        };
        let corners: Option<Vec<(String, usize)>> =
            a.nodes.iter().map(|id| pl.point.get(id).cloned()).collect();
        let Some(corners) = corners.filter(|c| c.iter().all(|(_, s)| *s <= p.story)) else {
            pl.skip_areas.insert(k);
            continue;
        };
        let geometry: (Vec<String>, Vec<usize>) = (
            corners.iter().map(|c| c.0.clone()).collect(),
            corners.iter().map(|c| p.story - c.1).collect(),
        );
        match areas.get(&p.label) {
            Some(g) if *g == geometry => {}
            Some(_) => {
                out.report.note(format!(
                    "area {}: its corners are not those of the other areas labelled {}: not written",
                    a.id, p.label
                ));
                out.report.not_written(
                    "areas (label geometry)",
                    "corners differ from the label's",
                    1,
                );
                pl.skip_areas.insert(k);
                continue;
            }
            None => {
                let kind = if p.label.starts_with('W') {
                    "PANEL"
                } else {
                    "FLOOR"
                };
                let label = out.quoted(&p.label);
                let mut r = vec![label, word(kind), number(geometry.0.len() as f64)];
                r.extend(geometry.0.iter().map(|c| text(c)));
                r.extend(geometry.1.iter().map(|b| number(*b as f64)));
                out.record("AREA", r);
                areas.insert(p.label.clone(), geometry);
            }
        }
        out.report.names.push(Name {
            kind: "area".into(),
            id: a.id.0.clone(),
            label: p.label.clone(),
            story: Some(out.story(p.story).to_string()),
        });
    }
    // Links: each once, by its label (unique: a label met again gets a number), with the story and point of
    // each end in the model's end order.
    if !out.m.links.is_empty() {
        out.section("LINK CONNECTIVITIES");
    }
    let mut used: HashSet<String> = HashSet::new();
    for (k, l) in out.m.links.clone().iter().enumerate() {
        let (Some((pi, si)), Some((pj, sj))) = (
            pl.point.get(&l.nodes[0]).cloned(),
            pl.point.get(&l.nodes[1]).cloned(),
        ) else {
            out.report
                .internal
                .push(format!("link {}: an end has no point", l.id));
            pl.links.push(None);
            continue;
        };
        let base = out.labels.links[k]
            .as_ref()
            .map_or_else(|| l.id.0.clone(), |p| p.label.clone());
        let mut name = base.clone();
        let mut n = 1;
        while !used.insert(name.clone()) {
            n += 1;
            name = format!("{base}-{n}");
        }
        let r = vec![
            out.quoted(&name),
            word("POINT1"),
            text(out.story(si)),
            text(&pi),
            word("POINT2"),
            text(out.story(sj)),
            text(&pj),
        ];
        out.record("LINK", r);
        out.report.names.push(Name {
            kind: "link".into(),
            id: l.id.0.clone(),
            label: name.clone(),
            story: Some(out.story(sj).to_string()),
        });
        pl.links.push(Some(name));
    }
    out.report.count("joints", out.m.nodes.len());
    out.report
        .count("frames", out.m.frames.len() - pl.skip_frames.len());
    out.report
        .count("areas", out.m.areas.len() - pl.skip_areas.len());
    let links = pl.links.iter().filter(|n| n.is_some()).count();
    if links > 0 {
        out.report.count("links", links);
    }
    out.placed = Some(pl);
}

const DOFS: [&str; 6] = ["UX", "UY", "UZ", "RX", "RY", "RZ"];

fn release_word(r: Release) -> &'static str {
    match r {
        Release::P => "P",
        Release::V2 => "V2",
        Release::V3 => "V3",
        Release::T => "T",
        Release::M2 => "M2",
        Release::M3 => "M3",
    }
}

/// Groups, as the program writes them after the connectivities: `GROUP "g"`, then `GROUP "g" POINT "p" "story"`,
/// `LINE "l" "story"` or `AREA "a" "story"` per member (an object not written is not a member).
pub(super) fn groups(out: &mut Out) {
    let m = out.m;
    if m.groups.is_empty() {
        return;
    }
    let pl = out.placed.take().expect("objects placed");
    let frame_at: HashMap<&Id, usize> = m
        .frames
        .iter()
        .enumerate()
        .map(|(k, f)| (&f.id, k))
        .collect();
    let area_at: HashMap<&Id, usize> = m
        .areas
        .iter()
        .enumerate()
        .map(|(k, a)| (&a.id, k))
        .collect();
    out.section("GROUPS");
    for g in &m.groups {
        let n = out.quoted(&g.id.0);
        out.record("GROUP", vec![n.clone()]);
        for id in &g.nodes {
            if let Some((name, story)) = pl.point.get(id) {
                let r = vec![
                    n.clone(),
                    word("POINT"),
                    text(name),
                    text(out.story(*story)),
                ];
                out.record("GROUP", r);
            }
        }
        for id in &g.frames {
            let Some(&k) = frame_at.get(id) else {
                continue;
            };
            if pl.skip_frames.contains(&k) {
                continue;
            }
            if let Some(p) = out.labels.frames[k].clone() {
                let r = vec![
                    n.clone(),
                    word("LINE"),
                    out.quoted(&p.label),
                    text(out.story(p.story)),
                ];
                out.record("GROUP", r);
            }
        }
        for id in &g.areas {
            let Some(&k) = area_at.get(id) else {
                continue;
            };
            if pl.skip_areas.contains(&k) {
                continue;
            }
            if let Some(p) = out.labels.areas[k].clone() {
                let r = vec![
                    n.clone(),
                    word("AREA"),
                    out.quoted(&p.label),
                    text(out.story(p.story)),
                ];
                out.record("GROUP", r);
            }
        }
    }
    out.report.count("groups", m.groups.len());
    out.placed = Some(pl);
}

pub(super) fn assigns(out: &mut Out) {
    let pl = out.placed.take().expect("objects placed");
    let m = out.m;

    out.section("POINT ASSIGNS");
    let supports: HashMap<&Id, &Fix> = m.supports.iter().map(|s| (&s.node, &s.fix)).collect();
    let masses: HashMap<&Id, _> = m.masses.iter().map(|j| (&j.node, j)).collect();
    let (_, springs) = super::defs::point_springs(m);
    for n in &m.nodes {
        let Some((name, story)) = pl.point.get(&n.id) else {
            continue;
        };
        let mut r = vec![text(name), text(out.story(*story))];
        if let Some(s) = supports.get(&n.id) {
            let s = osab_solver::model::Support {
                node: n.id.clone(),
                fix: (*s).clone(),
            };
            let fixed = s.restraints().unwrap_or([false; 6]);
            let words: Vec<&str> = (0..6).filter(|&k| fixed[k]).map(|k| DOFS[k]).collect();
            r.extend([word("RESTRAINT"), text(&words.join(" "))]);
        }
        if let Some(s) = springs.get(&n.id) {
            r.extend([word("SPRINGPROP"), text(s)]);
        }
        // Only "Yes": no is the default (OSAB's and the program's), and the program reads a text's "No" as a
        // special joint (`USERJOINT "Yes"`, measured 2026-11-21).
        if n.in_mesh == Some(true) {
            r.extend([word("INCLUDEINANALYSISMESH"), text("Yes")]);
        }
        if let Some(d) = &n.diaphragm {
            // OSAB's "disconnect" (kept out of every diaphragm) is the text's DISCONNECTED.
            let d = if d.0 == "disconnect" {
                "DISCONNECTED"
            } else {
                d.0.as_str()
            };
            r.extend([word("DIAPH"), text(d)]);
        }
        if let Some(j) = masses.get(&n.id) {
            for (key, v) in [
                ("MASSUXUY", j.ux),
                ("MASSUZ", j.uz),
                ("MASSRX", j.rx),
                ("MASSRY", j.ry),
                ("MASSRZ", j.rz),
            ] {
                if v != 0.0 {
                    r.extend([word(key), number(v)]);
                }
            }
        }
        if r.len() > 2 {
            out.record("POINTASSIGN", r);
        }
    }

    out.section("LINE ASSIGNS");
    for (k, f) in m.frames.iter().enumerate() {
        if pl.skip_frames.contains(&k) {
            continue;
        }
        let Some(p) = out.labels.frames[k].clone() else {
            continue;
        };
        let label = out.quoted(&p.label);
        let section = if f.section.0.is_empty() {
            text("None")
        } else {
            out.quoted(&f.section.0)
        };
        let mut r = vec![label, text(out.story(p.story)), word("SECTION"), section];
        if f.angle != 0.0 {
            r.extend([word("ANG"), number(f.angle)]);
        }
        let words: Vec<String> = f
            .releases
            .i
            .iter()
            .map(|x| format!("{}I", release_word(*x)))
            .chain(
                f.releases
                    .j
                    .iter()
                    .map(|x| format!("{}J", release_word(*x))),
            )
            .collect();
        if !words.is_empty() {
            r.extend([word("RELEASE"), text(&words.join(" "))]);
        }
        match f.end_offsets {
            Some(EndOffsets::Auto(_)) => {}
            Some(EndOffsets::Lengths { i, j }) => {
                r.extend([word("LENGTHOFFI"), number(i), word("LENGTHOFFJ"), number(j)])
            }
            None => r.extend([
                word("LENGTHOFFI"),
                number(0.0),
                word("LENGTHOFFJ"),
                number(0.0),
            ]),
        }
        if f.rigid_zone != 0.0 {
            r.extend([word("RIGIDZONE"), number(f.rigid_zone)]);
        }
        // Output stations; none given: the program's default.
        match f.output_stations {
            Some(OutputStations::MaxSpacing(d)) => r.extend([word("MAXSTASPC"), number(d)]),
            Some(OutputStations::MinNumber(n)) => r.extend([word("MINNUMSTA"), number(n as f64)]),
            None => {}
        }
        if let Some(s) = &f.line_spring {
            r.extend([word("SPRINGPROP"), out.quoted(&s.0)]);
        }
        let mods = f.modifiers.as_array();
        if mods != [1.0; 8] {
            for (key, v) in LINE_MODIFIER_KEYS.iter().zip(mods) {
                r.extend([word(key), number(v)]);
            }
        }
        // The insertion point as the program writes it: `CARDINALPT` (10, the centroid: none), the mirrors,
        // `TRANSFORMSTIFF`; the joint offsets on a record of their own, `OFFSETSYS LOCAL` for local ones.
        let ins = f.insertion.unwrap_or_default();
        if ins.point != 10 {
            r.extend([word("CARDINALPT"), number(f64::from(ins.point))]);
        }
        if ins.mirror2 {
            r.extend([word("MIRROR2"), text("Yes")]);
        }
        if ins.mirror3 {
            r.extend([word("MIRROR3"), text("Yes")]);
        }
        if ins.transform {
            r.extend([word("TRANSFORMSTIFF"), text("Yes")]);
        }
        if let Some(p) = &f.pier {
            r.extend([word("PIER"), out.quoted(&p.0)]);
        }
        if let Some(s) = &f.spandrel {
            r.extend([word("SPANDREL"), out.quoted(&s.0)]);
        }
        if f.in_mesh == Some(false) {
            r.extend([word("FLOORMESH"), text("No")]);
        }
        out.record("LINEASSIGN", r);
        // Cracked cases crack the beams marked so (a record of its own, as the program writes it).
        if m.cracking.is_some()
            && f.cracking != Some(false)
            && !f.section.0.is_empty()
            && m.is_beam(f)
        {
            let r = vec![
                out.quoted(&p.label),
                text(out.story(p.story)),
                word("CONSIDERFLOORCRACKING"),
                text("Yes"),
            ];
            out.record("LINEASSIGN", r);
        }
        if ins.offset_i != [0.0; 3] || ins.offset_j != [0.0; 3] {
            let mut o = vec![out.quoted(&p.label), text(out.story(p.story))];
            for (keys, v) in [
                (["OFFSETXI", "OFFSETYI", "OFFSETZI"], ins.offset_i),
                (["OFFSETXJ", "OFFSETYJ", "OFFSETZJ"], ins.offset_j),
            ] {
                for (key, x) in keys.iter().zip(v) {
                    if x != 0.0 {
                        o.extend([word(key), number(x)]);
                    }
                }
            }
            if !ins.global {
                o.extend([word("OFFSETSYS"), word("LOCAL")]);
            }
            out.record("LINEASSIGN", o);
        }
    }

    out.section("AREA ASSIGNS");
    for (k, a) in m.areas.iter().enumerate() {
        if pl.skip_areas.contains(&k) {
            continue;
        }
        let Some(p) = out.labels.areas[k].clone() else {
            continue;
        };
        let label = out.quoted(&p.label);
        if a.opening {
            // An opening: `OPENING "Yes"` and nothing else (the program's own record).
            out.record(
                "AREAASSIGN",
                vec![
                    label,
                    text(out.story(p.story)),
                    word("OPENING"),
                    text("Yes"),
                ],
            );
            continue;
        }
        let section = if a.section.0.is_empty() {
            text("None")
        } else {
            out.quoted(&a.section.0)
        };
        let mut r = vec![label, text(out.story(p.story)), word("SECTION"), section];
        if let Some(d) = &a.diaphragm {
            r.extend([word("DIAPH"), text(&d.0)]);
        }
        if let Some(pier) = &a.pier {
            r.extend([word("PIER"), out.quoted(&pier.0)]);
        }
        if let Some(s) = &a.spandrel {
            r.extend([word("SPANDREL"), out.quoted(&s.0)]);
        }
        if let Some(s) = &a.area_spring {
            r.extend([word("SPRINGPROP"), out.quoted(&s.0)]);
        }
        // Floors: the model's settings (`DEFAULT`) or one element (`NOAUTOMESH`). Walls (labelled W): the model's
        // wall mesh size is the program's Auto Rectangular wall mesh (`AUTOMESH` without counts, as its text writes
        // b54's walls), one element is `AUTOMESH` 1 by 1; the program's `DEFAULT` meshes walls otherwise.
        let wall = p.label.starts_with('W');
        match (&a.mesh, wall) {
            (Some(AreaMesh::Word(_)), false) => r.extend([word("OBJMESHTYPE"), text("NOAUTOMESH")]),
            (Some(AreaMesh::Word(_)), true) => r.extend([
                word("OBJMESHTYPE"),
                text("AUTOMESH"),
                word("MESHVERT"),
                number(1.0),
                word("MESHHORIZ"),
                number(1.0),
            ]),
            (_, false) => r.extend([word("OBJMESHTYPE"), text("DEFAULT")]),
            (_, true) => r.extend([word("OBJMESHTYPE"), text("AUTOMESH")]),
        }
        if let Some(add) = a.edge_restraints {
            r.extend([word("ADDRESTRAINT"), text(if add { "Yes" } else { "No" })]);
        }
        if let Some(ins) = &a.insertion {
            let point = match ins.point {
                AreaCardinal::Top => "TOP",
                AreaCardinal::Middle => "MIDDLE",
                AreaCardinal::Bottom => "BOTTOM",
            };
            r.extend([word("CARDINALPOINT"), text(point)]);
            r.extend([
                word("TRANSFORMSTIFFNESSFOROFFSETS"),
                text(if ins.transform { "Yes" } else { "No" }),
            ]);
        }
        if a.angle != 0.0 {
            r.extend([word("ANG"), number(a.angle)]);
        }
        let mods = a.modifiers.as_array();
        if mods != [1.0; 10] {
            for (key, v) in AREA_MODIFIER_KEYS.iter().zip(mods) {
                r.extend([word(key), number(v)]);
            }
        }
        out.record("AREAASSIGN", r);
        // Cracked cases crack the floors marked so.
        let floor = m
            .area_section(&a.section)
            .is_some_and(|s| s.property_type != Some(osab_solver::model::AreaPropertyType::Wall));
        if m.cracking.is_some() && a.cracking != Some(false) && floor {
            let r = vec![
                out.quoted(&p.label),
                text(out.story(p.story)),
                word("CONSIDERFLOORCRACKING"),
                text("Yes"),
            ];
            out.record("AREAASSIGN", r);
        }
    }
    // Links: the property and the angle of local 2 and 3 about 1.
    if pl.links.iter().any(Option::is_some) {
        out.section("LINK ASSIGNS");
    }
    for (k, l) in m.links.iter().enumerate() {
        let Some(name) = pl.links.get(k).cloned().flatten() else {
            continue;
        };
        let mut r = vec![out.quoted(&name)];
        if let Some(p) = &l.property {
            r.extend([word("PROPERTY"), out.quoted(&p.0)]);
        }
        if l.angle != 0.0 {
            r.extend([word("ANG"), number(l.angle)]);
        }
        out.record("LINKASSIGN", r);
    }
    out.placed = Some(pl);
}
