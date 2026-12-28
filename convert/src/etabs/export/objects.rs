//! Plan objects once per label (a plan point per joint label, a connectivity record per line and area label)
//! and each object's assignments on its story.

use std::collections::{HashMap, HashSet};

use osab_solver::model::{AreaCardinal, AreaMesh, EndOffsets, Fix, OutputStations, Release};
use osab_solver::{Id, Model};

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
    let link_at: HashMap<&Id, usize> = m
        .links
        .iter()
        .enumerate()
        .map(|(k, l)| (&l.id, k))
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
        for id in &g.links {
            if let Some(Some(name)) = link_at.get(id).and_then(|&k| pl.links.get(k)) {
                let r = vec![n.clone(), word("LINK"), out.quoted(name)];
                out.record("GROUP", r);
            }
        }
    }
    out.report.count("groups", m.groups.len());
    out.placed = Some(pl);
}

pub(super) fn assigns(out: &mut Out) {
    let placed_objects = out.placed.take().expect("objects placed");
    let model = out.m;

    point_assignments(out, model, &placed_objects);
    line_assignments(out, model, &placed_objects);
    hinge_assignments(out, model, &placed_objects);
    hinge_overwrites(out, model, &placed_objects);
    area_assignments(out, model, &placed_objects);
    area_hinge_assignments(out, model, &placed_objects);
    link_assignments(out, model, &placed_objects);
    out.placed = Some(placed_objects);
}

fn hinge_assignments(out: &mut Out, model: &Model, placed_objects: &Placed) {
    if model.frames.iter().all(|f| f.hinges.is_empty()) {
        return;
    }
    out.section("FRAME HINGE ASSIGNMENTS");
    for (index, frame) in model.frames.iter().enumerate() {
        if frame.hinges.is_empty() || placed_objects.skip_frames.contains(&index) {
            continue;
        }
        let Some(placed) = out.labels.frames[index].clone() else {
            continue;
        };
        let label = out.quoted(&placed.label);
        let story_name = out.story(placed.story).to_string();
        out.record(
            "HINGEASSIGN",
            vec![
                label.clone(),
                text(&story_name),
                word("HINGEDISTRTYPE"),
                text("User Defined"),
            ],
        );
        for h in &frame.hinges {
            let prop = out.quoted(&h.property.0);
            out.record(
                "HINGEASSIGN",
                vec![
                    label.clone(),
                    text(&story_name),
                    word("HINGEPROP"),
                    prop,
                    word("LOCATIONTYPE"),
                    text("RelDist"),
                    word("RDISTANCE"),
                    number(h.at),
                    word("LENGTHOWTYPE"),
                    text("None"),
                    word("SAVEINDIVFIBER"),
                    text("No"),
                ],
            );
        }
    }
}

fn hinge_overwrites(out: &mut Out, model: &Model, placed_objects: &Placed) {
    let bending_props: HashMap<&Id, Option<&osab_solver::model::hinges::NegativeLimit>> = model
        .hinge_properties
        .iter()
        .filter(|p| {
            !matches!(
                p.effective_kind(),
                osab_solver::model::HingeKind::FiberWall
                    | osab_solver::model::HingeKind::FiberFrame
            ) && matches!(
                p.direction,
                osab_solver::model::HingeDirection::M2 | osab_solver::model::HingeDirection::M3
            )
        })
        .map(|p| (&p.id, p.negative_limit.as_ref()))
        .collect();
    let mut rows: Vec<(usize, Option<&osab_solver::model::hinges::NegativeLimit>)> = Vec::new();
    for (index, frame) in model.frames.iter().enumerate() {
        if frame.hinges.is_empty() || placed_objects.skip_frames.contains(&index) {
            continue;
        }
        if out.labels.frames[index].is_none() {
            continue;
        }
        if let Some(nl) = frame
            .hinges
            .iter()
            .find_map(|h| bending_props.get(&h.property).copied())
        {
            rows.push((index, nl));
        }
    }
    if rows.is_empty() {
        return;
    }
    out.section("FRAME HINGE OVERWRITES");
    for (index, nl) in rows {
        let placed = out.labels.frames[index].clone().expect("placed frame");
        let label = out.quoted(&placed.label);
        let story_name = out.story(placed.story).to_string();
        let (subdivide, rel_len, ratio) = match nl {
            Some(limit) => match limit.relative_length {
                Some(rl) => ("Yes", rl, limit.ratio),
                None => ("No", 0.02, limit.ratio),
            },
            None => ("No", 0.02, 0.0),
        };
        out.record(
            "HINGEOVERWRITE",
            vec![
                label,
                text(&story_name),
                word("AUTOSUBDIVIDE"),
                text(subdivide),
                word("AUTOSUBDIVIDERELLENGTH"),
                number(rel_len),
                word("AUTOSUBDIVIDEHINGELENOW"),
                text("No"),
                word("DONOTDROPLOAD"),
                text("No"),
                word("LIMITINGNEGSTIFFRATIO"),
                number(ratio),
            ],
        );
    }
}

/// Write joint restraints, springs, diaphragm and mass on the placed points.
fn point_assignments(out: &mut Out, model: &Model, placed_objects: &Placed) {
    out.section("POINT ASSIGNS");
    let supports: HashMap<&Id, &Fix> = model
        .supports
        .iter()
        .map(|support| (&support.node, &support.fix))
        .collect();
    let masses: HashMap<&Id, _> = model.masses.iter().map(|mass| (&mass.node, mass)).collect();
    let (_, springs) = super::defs::point_springs(model);
    for node in &model.nodes {
        let Some((name, story)) = placed_objects.point.get(&node.id) else {
            continue;
        };
        let mut record = vec![text(name), text(out.story(*story))];
        if let Some(support) = supports.get(&node.id) {
            let support = osab_solver::model::Support {
                node: node.id.clone(),
                fix: (*support).clone(),
            };
            let fixed = support.restraints().unwrap_or([false; 6]);
            let words: Vec<&str> = (0..6)
                .filter(|&index| fixed[index])
                .map(|index| DOFS[index])
                .collect();
            record.extend([word("RESTRAINT"), text(&words.join(" "))]);
        }
        if let Some(spring) = springs.get(&node.id) {
            record.extend([word("SPRINGPROP"), text(spring)]);
        }
        // Only "Yes": no is the default (OSAB's and the program's), and the program reads a text's "No" as a
        // special joint (`USERJOINT "Yes"`).
        if node.in_mesh == Some(true) {
            record.extend([word("INCLUDEINANALYSISMESH"), text("Yes")]);
        }
        if let Some(diaphragm) = &node.diaphragm {
            // OSAB's "disconnect" (kept out of every diaphragm) is the text's DISCONNECTED.
            let diaphragm = if diaphragm.0 == "disconnect" {
                "DISCONNECTED"
            } else {
                diaphragm.0.as_str()
            };
            record.extend([word("DIAPH"), text(diaphragm)]);
        }
        if let Some(mass) = masses.get(&node.id) {
            for (key, value) in [
                ("MASSUXUY", mass.ux),
                ("MASSUZ", mass.uz),
                ("MASSRX", mass.rx),
                ("MASSRY", mass.ry),
                ("MASSRZ", mass.rz),
            ] {
                if value != 0.0 {
                    record.extend([word(key), number(value)]);
                }
            }
        }
        if record.len() > 2 {
            out.record("POINTASSIGN", record);
        }
    }
}

/// Write a frame assignment, followed by its cracking and joint offset records.
fn line_assignments(out: &mut Out, model: &Model, placed_objects: &Placed) {
    out.section("LINE ASSIGNS");
    let resolved_areas: HashMap<Id, f64> = osab_mesh::section::resolve(model)
        .ok()
        .map(|m| m.sections.iter().map(|s| (s.id.clone(), s.A)).collect())
        .unwrap_or_default();
    for (index, frame) in model.frames.iter().enumerate() {
        if placed_objects.skip_frames.contains(&index) {
            continue;
        }
        let Some(placed) = out.labels.frames[index].clone() else {
            continue;
        };
        let label = out.quoted(&placed.label);
        let section = if frame.section.0.is_empty() {
            text("None")
        } else {
            out.quoted(&frame.section.0)
        };
        let mut record = vec![
            label,
            text(out.story(placed.story)),
            word("SECTION"),
            section,
        ];
        if frame.angle != 0.0 {
            record.extend([word("ANG"), number(frame.angle)]);
        }
        let words: Vec<String> = frame
            .releases
            .i
            .iter()
            .map(|release| format!("{}I", release_word(*release)))
            .chain(
                frame
                    .releases
                    .j
                    .iter()
                    .map(|release| format!("{}J", release_word(*release))),
            )
            .collect();
        if !words.is_empty() {
            record.extend([word("RELEASE"), text(&words.join(" "))]);
        }
        match frame.end_offsets {
            Some(EndOffsets::Auto(_)) => {}
            Some(EndOffsets::Lengths {
                i: start_offset,
                j: end_offset,
            }) => record.extend([
                word("LENGTHOFFI"),
                number(start_offset),
                word("LENGTHOFFJ"),
                number(end_offset),
            ]),
            None => record.extend([
                word("LENGTHOFFI"),
                number(0.0),
                word("LENGTHOFFJ"),
                number(0.0),
            ]),
        }
        if frame.rigid_zone != 0.0 {
            record.extend([word("RIGIDZONE"), number(frame.rigid_zone)]);
        }
        // Output stations (the prepared model gives every frame with a section its own or OSAB's default).
        match frame.output_stations {
            Some(OutputStations::MaxSpacing(spacing)) => {
                record.extend([word("MAXSTASPC"), number(spacing)])
            }
            Some(OutputStations::MinNumber(count)) => {
                record.extend([word("MINNUMSTA"), number(count as f64)])
            }
            None => {}
        }
        if let Some(spring) = &frame.line_spring {
            record.extend([word("SPRINGPROP"), out.quoted(&spring.0)]);
        }
        let modifiers = frame.modifiers.as_array();
        if modifiers != [1.0; 8] {
            for (key, value) in LINE_MODIFIER_KEYS.iter().zip(modifiers) {
                record.extend([word(key), number(value)]);
            }
        }
        // The insertion point as the program writes it: `CARDINALPT` (10, the centroid: none), the mirrors,
        // `TRANSFORMSTIFF`; the joint offsets on a record of their own, `OFFSETSYS LOCAL` for local ones.
        let insertion = frame.insertion.unwrap_or_default();
        if insertion.point != 10 {
            record.extend([word("CARDINALPT"), number(f64::from(insertion.point))]);
        }
        if insertion.mirror2 {
            record.extend([word("MIRROR2"), text("Yes")]);
        }
        if insertion.mirror3 {
            record.extend([word("MIRROR3"), text("Yes")]);
        }
        if insertion.transform {
            record.extend([word("TRANSFORMSTIFF"), text("Yes")]);
        }
        if let Some(pier) = &frame.pier {
            record.extend([word("PIER"), out.quoted(&pier.0)]);
        }
        if let Some(spandrel) = &frame.spandrel {
            record.extend([word("SPANDREL"), out.quoted(&spandrel.0)]);
        }
        if frame.in_mesh == Some(false) {
            record.extend([word("FLOORMESH"), text("No")]);
        }
        if !model.is_beam(frame) {
            if let Some(sec) = model.sections.iter().find(|s| s.id == frame.section) {
                if let Some(area) = sec.reinforcement.as_ref().and_then(|rf| rf.area) {
                    let gross_a = resolved_areas
                        .get(&sec.id)
                        .copied()
                        .filter(|&a| a > 0.0)
                        .unwrap_or(sec.A);
                    if gross_a > 0.0 && area >= 0.0 && area.is_finite() {
                        record.extend([word("REBARRATIOUSER"), number(area / gross_a)]);
                    }
                }
            }
        }
        out.record("LINEASSIGN", record);
        // Cracked cases crack the beams marked so (a record of its own, as the program writes it).
        if model.cracking.is_some()
            && frame.cracking == Some(true)
            && !frame.section.0.is_empty()
            && model.is_beam(frame)
        {
            let record = vec![
                out.quoted(&placed.label),
                text(out.story(placed.story)),
                word("CONSIDERFLOORCRACKING"),
                text("Yes"),
            ];
            out.record("LINEASSIGN", record);
        }
        if insertion.offset_i != [0.0; 3] || insertion.offset_j != [0.0; 3] {
            let mut offsets = vec![out.quoted(&placed.label), text(out.story(placed.story))];
            for (keys, values) in [
                (["OFFSETXI", "OFFSETYI", "OFFSETZI"], insertion.offset_i),
                (["OFFSETXJ", "OFFSETYJ", "OFFSETZJ"], insertion.offset_j),
            ] {
                for (key, value) in keys.iter().zip(values) {
                    if value != 0.0 {
                        offsets.extend([word(key), number(value)]);
                    }
                }
            }
            if !insertion.global {
                offsets.extend([word("OFFSETSYS"), word("LOCAL")]);
            }
            out.record("LINEASSIGN", offsets);
        }
    }
}

/// Write opening markers and the assignments of the other placed areas.
fn area_assignments(out: &mut Out, model: &Model, placed_objects: &Placed) {
    out.section("AREA ASSIGNS");
    for (index, area) in model.areas.iter().enumerate() {
        if placed_objects.skip_areas.contains(&index) {
            continue;
        }
        let Some(placed) = out.labels.areas[index].clone() else {
            continue;
        };
        let label = out.quoted(&placed.label);
        if area.opening {
            // An opening: `OPENING "Yes"` and nothing else (the program's own record).
            out.record(
                "AREAASSIGN",
                vec![
                    label,
                    text(out.story(placed.story)),
                    word("OPENING"),
                    text("Yes"),
                ],
            );
            continue;
        }
        let section = if area.section.0.is_empty() {
            text("None")
        } else {
            out.quoted(&area.section.0)
        };
        let mut record = vec![
            label,
            text(out.story(placed.story)),
            word("SECTION"),
            section,
        ];
        if let Some(diaphragm) = &area.diaphragm {
            record.extend([word("DIAPH"), text(&diaphragm.0)]);
        }
        if let Some(pier) = &area.pier {
            record.extend([word("PIER"), out.quoted(&pier.0)]);
        }
        if let Some(spandrel) = &area.spandrel {
            record.extend([word("SPANDREL"), out.quoted(&spandrel.0)]);
        }
        if let Some(spring) = &area.area_spring {
            record.extend([word("SPRINGPROP"), out.quoted(&spring.0)]);
        }
        // Floors: the model's settings (`DEFAULT`) or one element (`NOAUTOMESH`). Walls (labelled W): the model's
        // wall mesh size is the program's Auto Rectangular wall mesh (`AUTOMESH` without counts, as its text writes
        // b54's walls), one element is `AUTOMESH` 1 by 1; the program's `DEFAULT` meshes walls otherwise.
        let wall = placed.label.starts_with('W');
        match (&area.mesh, wall) {
            (Some(AreaMesh::Word(_)), false) => {
                record.extend([word("OBJMESHTYPE"), text("NOAUTOMESH")])
            }
            (Some(AreaMesh::Word(_)), true) => record.extend([
                word("OBJMESHTYPE"),
                text("AUTOMESH"),
                word("MESHVERT"),
                number(1.0),
                word("MESHHORIZ"),
                number(1.0),
            ]),
            (_, false) => record.extend([word("OBJMESHTYPE"), text("DEFAULT")]),
            (_, true) => record.extend([word("OBJMESHTYPE"), text("AUTOMESH")]),
        }
        if let Some(add_restraints) = area.edge_restraints {
            record.extend([
                word("ADDRESTRAINT"),
                text(if add_restraints { "Yes" } else { "No" }),
            ]);
        }
        if let Some(insertion) = &area.insertion {
            let point = match insertion.point {
                AreaCardinal::Top => "TOP",
                AreaCardinal::Middle => "MIDDLE",
                AreaCardinal::Bottom => "BOTTOM",
            };
            record.extend([word("CARDINALPOINT"), text(point)]);
            record.extend([
                word("TRANSFORMSTIFFNESSFOROFFSETS"),
                text(if insertion.transform { "Yes" } else { "No" }),
            ]);
        }
        if area.angle != 0.0 {
            record.extend([word("ANG"), number(area.angle)]);
        }
        let modifiers = area.modifiers.as_array();
        if modifiers != [1.0; 10] {
            for (key, value) in AREA_MODIFIER_KEYS.iter().zip(modifiers) {
                record.extend([word(key), number(value)]);
            }
        }
        if let Some(v) = area.creep_reinforcement.as_ref().and_then(|cr| cr.vertical) {
            record.extend([word("REBARRATIOUSER"), number(v)]);
        }
        out.record("AREAASSIGN", record);
        if let Some(um) = &area.user_mesh {
            let hdr = vec![
                out.quoted(&placed.label),
                text(out.story(placed.story)),
                word("NUMPOINTS"),
                number(um.joints.len() as f64),
                word("NUMQUADS"),
                number(um.elements.len() as f64),
            ];
            out.record("AREAUSERMESH", hdr);
            for (idx, p) in um.joints.iter().enumerate() {
                let rec = vec![
                    out.quoted(&placed.label),
                    text(out.story(placed.story)),
                    word("POINT"),
                    number((idx + 1) as f64),
                    number(p[0]),
                    number(p[1]),
                    number(p[2]),
                ];
                out.record("AREAUSERMESH", rec);
            }
            for (idx, el) in um.elements.iter().enumerate() {
                if el.len() < 3 {
                    continue;
                }
                let a = (el[0] + 1) as f64;
                let b = (el[1] + 1) as f64;
                let c = (el[2] + 1) as f64;
                let d = (*el.get(3).unwrap_or(&el[0]) + 1) as f64;
                let rec = vec![
                    out.quoted(&placed.label),
                    text(out.story(placed.story)),
                    word("QUAD"),
                    number((idx + 1) as f64),
                    number(a),
                    number(b),
                    number(c),
                    number(d),
                ];
                out.record("AREAUSERMESH", rec);
            }
        }
        // Cracked cases crack the floors marked so.
        let floor = model.area_section(&area.section).is_some_and(|section| {
            section.property_type != Some(osab_solver::model::AreaPropertyType::Wall)
        });
        if model.cracking.is_some() && area.cracking == Some(true) && floor {
            let record = vec![
                out.quoted(&placed.label),
                text(out.story(placed.story)),
                word("CONSIDERFLOORCRACKING"),
                text("Yes"),
            ];
            out.record("AREAASSIGN", record);
        }
        let horz_ratio = area.hinges.iter().find_map(|h| {
            model
                .hinge_property(&h.property)
                .filter(|p| {
                    p.behaviour == osab_solver::model::HingeBehaviour::Capacity
                        && p.capacity.is_none()
                })
                .and_then(|p| p.horizontal)
        });
        if let Some(wr) = &area.wall_reinforcement {
            if let (Some(vert), Some(steel)) = (wr.vertical, &wr.steel) {
                let label = out.quoted(&placed.label);
                let story = text(out.story(placed.story));
                let steel_tok = out.quoted(&steel.0);
                let mut rec = vec![
                    label,
                    story,
                    word("WALLHINGEREINFTYPE"),
                    text("UNIFORMREBARPERCENT"),
                    word("VERTREBARRATIO"),
                    number(vert),
                ];
                if let Some(h) = horz_ratio {
                    rec.extend([word("HORZREBARRATIO"), number(h)]);
                }
                rec.extend([word("REBARMATFLEXURE"), steel_tok]);
                out.record("AREAWALLHINGEREINF", rec);
            }
        } else if let Some(h) = horz_ratio {
            let label = out.quoted(&placed.label);
            let story = text(out.story(placed.story));
            out.record(
                "AREAWALLHINGEREINF",
                vec![label, story, word("HORZREBARRATIO"), number(h)],
            );
        }
    }
}

/// Fiber wall hinge assignments (`AREA HINGE ASSIGNMENTS`).
fn area_hinge_assignments(out: &mut Out, model: &Model, placed_objects: &Placed) {
    let any = model.areas.iter().any(|a| {
        a.wall_reinforcement.is_some()
            || a.hinges.iter().any(|h| {
                model
                    .hinge_property(&h.property)
                    .is_some_and(|p| p.effective_kind() == osab_solver::model::HingeKind::FiberWall)
            })
    });
    if !any {
        return;
    }
    out.section("AREA HINGE ASSIGNMENTS");
    for (index, area) in model.areas.iter().enumerate() {
        if placed_objects.skip_areas.contains(&index) {
            continue;
        }
        let Some(placed) = out.labels.areas[index].clone() else {
            continue;
        };
        if let Some(h) = area.hinges.iter().find(|h| {
            model
                .hinge_property(&h.property)
                .is_some_and(|p| p.effective_kind() == osab_solver::model::HingeKind::FiberWall)
        }) {
            let label = out.quoted(&placed.label);
            let story = text(out.story(placed.story));
            let prop = out.quoted(&h.property.0);
            out.record(
                "HINGEAREAASSIGN",
                vec![
                    label,
                    story,
                    word("HINGEPROP"),
                    prop,
                    word("SAVEINDIVFIBER"),
                    text("No"),
                ],
            );
            continue;
        }
        if area.wall_reinforcement.is_none() {
            continue;
        }
        let label = out.quoted(&placed.label);
        let story = text(out.story(placed.story));
        out.record(
            "HINGEAREAASSIGN",
            vec![
                label,
                story,
                word("AUTOHINGETYPE"),
                text("ASCE41-13"),
                word("TABLEITEM"),
                text("Concrete Shear Wall - Flexural"),
                word("WALLPM3OPTION"),
                text("Fiber"),
                word("WALLACCEPTANCE"),
                text("Fiber Strain"),
            ],
        );
    }
}

/// Links: the property and the angle of local 2 and 3 about 1.
fn link_assignments(out: &mut Out, model: &Model, placed_objects: &Placed) {
    if placed_objects.links.iter().any(Option::is_some) {
        out.section("LINK ASSIGNS");
    }
    for (index, link) in model.links.iter().enumerate() {
        let Some(name) = placed_objects.links.get(index).cloned().flatten() else {
            continue;
        };
        let mut record = vec![out.quoted(&name)];
        if let Some(property) = &link.property {
            record.extend([word("PROPERTY"), out.quoted(&property.0)]);
        }
        if link.angle != 0.0 {
            record.extend([word("ANG"), number(link.angle)]);
        }
        out.record("LINKASSIGN", record);
    }
}
