use std::collections::{HashMap, HashSet};

use osab_solver::model::{
    AreaCardinal, AreaLoad, AreaMesh, AreaMeshWord, AreaPropertyType, DeckType, EndOffsets, Fix,
    FrameKind, FrameLoad, LoadDir, MaterialType, MeshSetting, MeshWord, PatternType, ShellType,
    SlabType,
};
use osab_solver::{Id, Model};
use serde_json::{json, Value};

use super::super::rules::UNUSED_FLOOR_CRACKING;
use super::defs::REBAR_E_KN_M2;
use super::{units_text, DOFS, WRITTEN};
use crate::core::export_prep::{
    cases_into_patterns, drawing_only_offsets, keep_fields, object_frame_mass, reason,
    self_weight_as_modifiers, springs,
};
use crate::core::spring_sides::point_side;
use crate::etabs::labels::frame_prefix;
use crate::report::Report;
use crate::ExportOptions;

/// The model the exporter writes and the report so far.
pub fn prepared(model: &Model, opts: &ExportOptions) -> (Model, Report) {
    let mut report = Report::default();
    // Cracking marks as file format 4 has them (an older file's unmarked floors and beams marked considered).
    let (mut m, _) = model.with_explicit_cracking().oriented();
    crate::fill_output_stations(&mut m);
    if units_text(&m).is_none() {
        report.note(format!(
            "units {}, {}: not units of the text model: written as kN, m without converting",
            m.units.force, m.units.length
        ));
        m.units.force = "kN".into();
        m.units.length = "m".into();
    }
    cases_into_patterns(&mut m, &mut report);
    stories(&mut m, opts, &mut report);
    drawing_only_offsets(&mut m, &mut report);
    object_frame_mass(&mut m, &mut report);
    w4_limits(&m, &mut report);
    grid(&mut m, &mut report);
    top_level(&mut m, &mut report);
    let mass_loads = m.mass_sources.iter().map(|source| source.loads.len()).sum();
    if mass_loads > 0 {
        report.not_written(
            "mass_sources[].loads",
            "the text has no known fields for a mass source's load patterns and factors",
            mass_loads,
        );
        for source in &mut m.mass_sources {
            source.loads.clear();
        }
    }
    materials(&mut m, &mut report);
    sections(&mut m, &mut report);
    area_sections(&mut m, &mut report);
    objects(&mut m, &mut report);
    mesh(&mut m, &mut report);
    supports(&mut m, &mut report);
    safe_springs(&mut m, &mut report);
    loads(&mut m, &mut report);
    cases(&mut m, &mut report);
    cracking(&mut m, &mut report);
    torsion(&m, &mut report);
    (m, report)
}

/// The program analyses concrete beams whose torsion modifier is 1 with 0.1 of their torsion whatever the text
/// says (its own rule, docs/SOURCES.md): a model with another beam torsion factor, or none, is analysed so there.
fn torsion(m: &Model, report: &mut Report) {
    if m.beam_torsion_factor == Some(0.1) {
        return;
    }
    let n = crate::beams_at_full_torsion(m);
    if n > 0 {
        let k = m
            .beam_torsion_factor
            .map_or("none".to_string(), |k| k.to_string());
        report.note(format!(
            "{n} concrete beams whose torsion modifier is 1: the program that reads this text analyses them with 0.1 of their torsion \
             (the model's beam torsion factor: {k})"
        ));
    }
}

/// Cracked cases without settings are written as the linear sum of their loads. Floors and beams left out of
/// cracking (not marked `true`) are reported because the cracking analysis does not use the marks: it cracks
/// them all.
fn cracking(m: &mut Model, report: &mut Report) {
    let floor = |m: &Model, a: &osab_solver::model::Area| {
        !a.opening
            && m.area_section(&a.section).is_some_and(|s| {
                s.property_type != Some(osab_solver::model::AreaPropertyType::Wall)
            })
    };
    let floor_exclusions = m
        .areas
        .iter()
        .filter(|a| a.cracking != Some(true) && floor(m, a))
        .count();
    let frame_exclusions = m
        .frames
        .iter()
        .filter(|f| f.cracking != Some(true) && !f.section.0.is_empty() && m.is_beam(f))
        .count();
    m.areas.iter_mut().for_each(|a| a.cracking = None);
    m.frames.iter_mut().for_each(|f| f.cracking = None);
    let has = m.load_cases.iter().any(|c| c.cracked.is_some());
    // Exclusions matter only to cracked cases: without one they are dropped silently.
    if has {
        for (field, count) in [
            ("areas[].cracking", floor_exclusions),
            ("frames[].cracking", frame_exclusions),
        ] {
            if count > 0 {
                report.not_written(field, UNUSED_FLOOR_CRACKING, count);
            }
        }
    }

    if !has {
        if m.cracking.take().is_some() {
            report.note("cracking settings without a cracked case: not written");
        }
        return;
    }
    let Some(c) = m.cracking.as_mut() else {
        let linear: HashSet<Id> = (m.load_cases.iter_mut())
            .filter_map(|c| c.cracked.take().map(|_| c.id.clone()))
            .collect();
        report.not_written(
            "load_cases[].cracked (no cracking settings: written as linear cases)",
            &reason("S3"),
            linear.len(),
        );
        // A linear case has no stiffness to give.
        let n = (m.load_cases.iter_mut())
            .filter_map(|c| c.stiffness_from.take_if(|id| linear.contains(id)))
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
    let gone: Vec<&str> = [
        ("by_story", std::mem::take(&mut c.by_story)),
        ("strict", std::mem::take(&mut c.strict)),
        ("stay_cracked", std::mem::take(&mut c.stay_cracked)),
        (
            "triangles_as_quads",
            std::mem::take(&mut c.triangles_as_quads),
        ),
        ("rigid_vertical", std::mem::take(&mut c.rigid_vertical)),
        ("beam_cover_top", c.beam_cover_top.take().is_some()),
        ("beam_cover_bottom", c.beam_cover_bottom.take().is_some()),
    ]
    .into_iter()
    .filter_map(|(k, v)| v.then_some(k))
    .collect();
    if !gone.is_empty() {
        report.not_written(
            &format!("cracking ({})", gone.join(", ")),
            "OSAB's own settings: the text model has none",
            1,
        );
    }
    let es = REBAR_E_KN_M2 * 1000.0 / m.units.newtons() * m.units.metres().powi(2);
    if c.rebar_e.take().is_some_and(|e| (e - es).abs() > 1e-6 * es) {
        report.not_written(
            "cracking.rebar_E",
            "the cracked cases of the program that reads this text take 29,000 ksi for the bars",
            1,
        );
    }
    if c.top.is_some() != c.bottom.is_some() {
        c.top = None;
        c.bottom = None;
        report.not_written(
            "cracking.top/bottom (bars on one face only)",
            "the text model gives bars on both faces or none (the least ratio)",
            1,
        );
    }
    if !c.crack_beams && m.frames.iter().any(|f| !f.section.0.is_empty()) {
        report.not_written(
            "cracking.crack_beams",
            "the cracked cases of the program that reads this text crack every concrete beam",
            1,
        );
    }
}

/// The chosen stories (`--stories`): each story's floors, beams and null objects at its
/// level, with the columns, braces and walls directly below and above it (attached at the level, on one side of
/// it); their far ends get fixed supports where they have none. Everything else is not written, counted by kind
/// and story (an object's story: the highest at or below its top). Several stories go into one file: the
/// program analyses every level of it together.
fn stories(m: &mut Model, opts: &ExportOptions, report: &mut Report) {
    if opts.stories.is_empty() {
        return;
    }
    let mut levels: Vec<(f64, Id)> = m.stories.iter().map(|s| (s.z, s.id.clone())).collect();
    levels.sort_by(|a, b| a.0.total_cmp(&b.0));
    let pos: HashMap<Id, [f64; 3]> = m
        .nodes
        .iter()
        .map(|n| (n.id.clone(), [n.x, n.y, n.z]))
        .collect();
    // Joints read from a file share their story's height; a little more for rounding.
    let span = match (levels.first(), levels.last()) {
        (Some(a), Some(b)) => (b.0 - a.0).abs().max(1.0),
        _ => 1.0,
    };
    let tol = 1e-6 * span;
    let chosen: Vec<f64> = levels
        .iter()
        .filter(|l| opts.stories.iter().any(|s| s == &l.1 .0))
        .map(|l| l.0)
        .collect();
    let at = |z: f64, c: f64| (z - c).abs() <= tol;
    let zs = |ids: &[Id]| -> Vec<f64> {
        ids.iter()
            .filter_map(|n| pos.get(n).map(|p| p[2]))
            .collect()
    };
    // Every joint at one chosen level.
    let level_object =
        |z: &[f64]| !z.is_empty() && chosen.iter().any(|&c| z.iter().all(|&p| at(p, c)));
    // Attached at a chosen level and wholly below or above it.
    let hanging = |z: &[f64]| {
        chosen.iter().any(|&c| {
            z.iter().any(|&p| at(p, c))
                && (z.iter().all(|&p| p <= c + tol) || z.iter().all(|&p| p >= c - tol))
        })
    };
    let story_of = |z: &[f64]| -> String {
        let top = z.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        levels
            .iter()
            .rev()
            .find(|l| l.0 <= top + tol)
            .or(levels.first())
            .map_or(String::new(), |l| l.1 .0.clone())
    };
    let lim = m.angle_limits();
    let mut gone: Vec<(&str, String)> = Vec::new();
    let mut kept_frames = Vec::new();
    for f in std::mem::take(&mut m.frames) {
        let z = zs(&f.nodes);
        let upright = match (pos.get(&f.nodes[0]), pos.get(&f.nodes[1])) {
            (Some(&a), Some(&b)) => frame_prefix(a, b, lim.column, lim.beam_floor) != "B",
            _ => false,
        };
        if level_object(&z) || (upright && !f.section.0.is_empty() && hanging(&z)) {
            kept_frames.push(f);
        } else {
            gone.push(("frames", story_of(&z)));
        }
    }
    m.frames = kept_frames;
    let limit = lim.beam_floor;
    let mut kept_areas = Vec::new();
    for a in std::mem::take(&mut m.areas) {
        let z = zs(&a.nodes);
        let pts: Vec<[f64; 3]> = a.nodes.iter().filter_map(|n| pos.get(n).copied()).collect();
        let wall = !super::objects::flat(&pts, limit);
        if level_object(&z) || (wall && !a.section.0.is_empty() && hanging(&z)) {
            kept_areas.push(a);
        } else {
            gone.push(("areas", story_of(&z)));
        }
    }
    m.areas = kept_areas;
    let used: HashSet<Id> = m
        .frames
        .iter()
        .flat_map(|f| f.nodes.iter().cloned())
        .chain(m.areas.iter().flat_map(|a| a.nodes.iter().cloned()))
        .collect();
    for n in &m.nodes {
        if !used.contains(&n.id) {
            gone.push(("joints", story_of(&[n.z])));
        }
    }
    m.nodes.retain(|n| used.contains(&n.id));
    let supports = m.supports.len();
    m.supports.retain(|s| used.contains(&s.node));
    let supports = supports - m.supports.len();
    // Loads on what is left out go with it.
    let frames: HashSet<&Id> = m.frames.iter().map(|f| &f.id).collect();
    let areas: HashSet<&Id> = m.areas.iter().map(|a| &a.id).collect();
    let mut loads = 0;
    for p in &mut m.load_patterns {
        let n = p.node_loads.len() + p.frame_loads.len() + p.area_loads.len();
        p.node_loads.retain(|l| used.contains(&l.node));
        p.frame_loads.retain(|l| frames.contains(l.frame()));
        p.area_loads.retain(|l| areas.contains(&l.area));
        loads += n - p.node_loads.len() - p.frame_loads.len() - p.area_loads.len();
    }
    // The far ends of the columns, braces and walls below and above: fixed where they have no support.
    let held: HashSet<Id> = m.supports.iter().map(|s| s.node.clone()).collect();
    let mut far = 0;
    for n in &m.nodes {
        if !chosen.iter().any(|&c| at(n.z, c)) && !held.contains(&n.id) {
            m.supports.push(osab_solver::model::Support {
                node: n.id.clone(),
                fix: Fix::Preset("fixed".into()),
            });
            far += 1;
        }
    }
    let why = "on a story not chosen";
    let mut by_story: Vec<(String, Vec<(&str, usize)>)> = Vec::new();
    for (kind, story) in &gone {
        let i = match by_story.iter().position(|(s, _)| s == story) {
            Some(i) => i,
            None => {
                by_story.push((story.clone(), Vec::new()));
                by_story.len() - 1
            }
        };
        let row = &mut by_story[i].1;
        match row.iter_mut().find(|(k, _)| k == kind) {
            Some(r) => r.1 += 1,
            None => row.push((kind, 1)),
        }
    }
    for kind in ["frames", "areas", "joints"] {
        let n = gone.iter().filter(|(k, _)| *k == kind).count();
        if n > 0 {
            report.not_written(&format!("{kind} (stories not chosen)"), why, n);
        }
    }
    if supports > 0 {
        report.not_written("supports (stories not chosen)", why, supports);
    }
    if loads > 0 {
        report.not_written("loads (on objects of stories not chosen)", why, loads);
    }
    if !by_story.is_empty() {
        let list: Vec<String> = by_story
            .iter()
            .map(|(s, row)| {
                let parts: Vec<String> = row.iter().map(|(k, n)| format!("{n} {k}")).collect();
                format!("{s}: {}", parts.join(", "))
            })
            .collect();
        report.note(format!("not written, by story: {}", list.join("; ")));
    }
    report.note(format!(
        "stories written: {}; {far} far ends of the columns, braces and walls below and above fixed",
        opts.stories.join(", ")
    ));
}

/// Springs: joint springs one per joint; a line spring holds a vertical and a rotational stiffness in the
/// program (`"Vertical Stffness"`, `"Rotational Stffness"`, its spellings): the frame's U2 and R1, so U1 and U3
/// are not written, nor a line spring on a frame that is not level (its local 2 is not vertical).
fn safe_springs(m: &mut Model, report: &mut Report) {
    springs(m, report);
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
    let lateral = m
        .line_spring_props
        .iter()
        .filter(|p| p.u1 != 0.0 || p.u3 != 0.0)
        .count();
    if lateral > 0 {
        report.not_written(
            "line_spring_props[].u1, u3",
            "the line springs of the program that reads this text are vertical and rotational only",
            lateral,
        );
        for p in &mut m.line_spring_props {
            p.u1 = 0.0;
            p.u3 = 0.0;
            if p.one_sided.remove("u3").is_some() {
                report.not_written(
                    "line_spring_props[].one_sided.u3",
                    "the text has only a vertical translational line spring",
                    1,
                );
            }
        }
    }
    let z: HashMap<Id, f64> = m.nodes.iter().map(|n| (n.id.clone(), n.z)).collect();
    let mut sloped = 0;
    for f in &mut m.frames {
        if f.line_spring.is_some() && (z[&f.nodes[0]] - z[&f.nodes[1]]).abs() > 1e-9 {
            f.line_spring = None;
            sloped += 1;
        }
    }
    if sloped > 0 {
        report.not_written(
            "frames[].line_spring (frames not level)",
            "the line springs of the program that reads this text act vertically",
            sloped,
        );
    }
}

/// Top-level parts the exporter does not write: reported and taken out.
fn w4_limits(m: &Model, report: &mut Report) {
    let mat_extra: usize = m
        .materials
        .iter()
        .filter_map(|mat| mat.nonlinear.as_ref().and_then(|nl| nl.limits.as_ref()))
        .flat_map(|lims| lims.keys())
        .filter(|k| !matches!(k.0.as_str(), "IO" | "LS" | "CP"))
        .count();
    if mat_extra > 0 {
        report.not_written(
            "materials[].nonlinear.limits",
            "SAFE text has no material strain limits",
            mat_extra,
        );
    }
    let hinge_extra: usize = m
        .hinge_properties
        .iter()
        .flat_map(|hp| hp.limits.keys())
        .filter(|k| !matches!(k.as_str(), "IO" | "LS" | "CP"))
        .count();
    if hinge_extra > 0 {
        report.not_written(
            "hinge_properties[].limits",
            "SAFE text has no hinge limits",
            hinge_extra,
        );
    }
    for lp in &m.link_properties {
        for (dof, law) in &lp.nonlinear {
            if law.limits.is_empty() {
                continue;
            }
            let extra = law
                .limits
                .keys()
                .filter(|k| !matches!(k.as_str(), "IO" | "LS" | "CP"))
                .count();
            if extra > 0 {
                report.not_written(
                    &format!("link_properties[].nonlinear.{dof}.limits (other than IO, LS and CP)"),
                    "SAFE text has no link deformation limits",
                    extra,
                );
            }
            let standard = law.limits.len() - extra;
            if standard > 0 {
                report.not_written(
                    &format!("link_properties[].nonlinear.{dof}.limits"),
                    "SAFE text has no plastic link deformation limits",
                    standard,
                );
            }
        }
    }
}

fn grid(m: &mut Model, report: &mut Report) {
    let Some(gui) = m.gui.take() else {
        return;
    };
    let other: Vec<&String> = gui
        .as_object()
        .map(|o| o.keys().filter(|k| *k != "grid").collect())
        .unwrap_or_default();
    if !other.is_empty() {
        report.not_written("gui (views and app settings)", &reason(""), other.len());
    }
    if let Some(g) = gui.get("grid").cloned() {
        m.gui = Some(json!({ "grid": g }));
    }
}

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
    let keys: Vec<String> = v.keys().cloned().collect();
    let mut changed = false;
    for key in keys {
        if WRITTEN.contains(&key.as_str()) || empty.get(&key) == v.get(&key) {
            continue;
        }
        let n = v[&key].as_array().map_or(1, Vec::len);
        let why = match key.as_str() {
            "acceptance" => "the text has no acceptance checks".into(),
            "limit_states" => "the text has no limit states".into(),
            "modal_cases" => "the text has no modal case definitions".into(),
            "time_functions" => "the table text has no known time function table".into(),
            "history_cases" => "the table text has no known history case tables".into(),
            "buckling_cases" => "the table text has no known buckling case tables".into(),
            "ground_motions" | "record_sets" => "the table text has no known record tables".into(),
            "wall_element" | "slab_element" => {
                "OSAB-only element formulation setting: the text has no key for it".into()
            }
            _ => reason("S2"),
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
            Err(e) => report
                .internal
                .push(format!("the model could not be read back: {e}")),
        }
    }
}

fn materials(m: &mut Model, report: &mut Report) {
    // An orthotropic material is written with its moduli (its G is g12, kept).
    for mat in m.materials.iter_mut().filter(|x| x.orthotropic.is_some()) {
        mat.g = None;
    }
    keep_fields(
        &mut m.materials,
        "materials",
        &[
            "id",
            "E",
            "nu",
            "weight",
            "type",
            "fc",
            "fy",
            "fu",
            "orthotropic",
        ],
        &[("fr", "S2"), ("G", "S2")],
        json!({ "id": "x", "E": 1, "weight": 0 }),
        report,
    );
    for mat in &mut m.materials {
        if let Some(o) = mat.orthotropic {
            mat.g = Some(o.g[0]);
        }
        // The text has a type for every material.
        if mat.kind.is_none() {
            mat.kind = Some(MaterialType::Other);
        }
        // Strengths: only those of the material's type are written, and only above 0.
        let concrete = mat.kind == Some(MaterialType::Concrete);
        let steel = mat.kind == Some(MaterialType::Steel);
        if !concrete || mat.fc.is_some_and(|v| v <= 0.0) {
            mat.fc = None;
        }
        if !steel {
            mat.fy = None;
            mat.fu = None;
        }
        mat.fy = mat.fy.filter(|v| *v > 0.0);
        mat.fu = mat.fu.filter(|v| *v > 0.0);
    }
}

/// The shape a section is written as: `rectangle`, `circle` and `i` by their tables, `general` (no shape, its
/// properties) by its own; none for the rest.
pub(super) fn shape_kind(s: &osab_solver::model::Section) -> Option<&'static str> {
    if s.nonprismatic.is_some() {
        return None;
    }
    match s
        .shape
        .as_ref()
        .map(|v| v.get("type").and_then(Value::as_str))
    {
        None => (s.A > 0.0).then_some("general"),
        Some(Some("rectangle")) => Some("rectangle"),
        Some(Some("circle")) => Some("circle"),
        Some(Some("i")) => Some("i"),
        _ => None,
    }
}

/// Rectangles, circles, I shapes and general sections (the tables the import reads); a section of another
/// shape (catalogue, channel, ..., nonprismatic) is not written, with its frames. A section used with two
/// materials is written again for the second.
fn sections(m: &mut Model, report: &mut Report) {
    self_weight_as_modifiers(m, report);
    let gone: HashSet<Id> = m
        .sections
        .iter()
        .filter(|s| shape_kind(s).is_none())
        .map(|s| s.id.clone())
        .collect();
    if !gone.is_empty() {
        report.not_written(
            "sections (shapes the text does not take yet)",
            &reason("S2"),
            gone.len(),
        );
        let n = m
            .frames
            .iter()
            .filter(|f| gone.contains(&f.section))
            .count();
        if n > 0 {
            report.not_written("frames (on sections not written)", &reason("S2"), n);
        }
        m.sections.retain(|s| !gone.contains(&s.id));
        m.frames.retain(|f| !gone.contains(&f.section));
    }
    keep_fields(
        &mut m.sections,
        "sections",
        &[
            "id",
            "shape",
            "modifiers",
            "stiff_zone",
            "A",
            "As2",
            "As3",
            "I33",
            "I22",
            "I23",
            "J",
            "depth",
            "width",
        ],
        &[],
        json!({ "id": "x" }),
        report,
    );
    for s in &mut m.sections {
        let kind = shape_kind(s);
        // Only the shape's dimensions.
        if let Some(Value::Object(shape)) = &mut s.shape {
            let keep: &[&str] = match kind {
                Some("circle") => &["type", "diameter"],
                Some("i") => &[
                    "type",
                    "depth",
                    "width",
                    "flange",
                    "web",
                    "bottom_width",
                    "bottom_flange",
                ],
                _ => &["type", "depth", "width"],
            };
            shape.retain(|k, _| keep.contains(&k.as_str()));
        }
        // A shape's properties come from its dimensions; a general section's depth and width only label it.
        if kind != Some("general") {
            s.A = 0.0;
            s.As2 = 0.0;
            s.As3 = 0.0;
            s.I33 = 0.0;
            s.I22 = 0.0;
            s.I23 = 0.0;
            s.J = 0.0;
            s.depth = None;
            s.width = None;
        }
        // The text has a rigid zone for rectangles and circles only.
        if !matches!(kind, Some("rectangle") | Some("circle")) {
            s.stiff_zone = false;
        }
    }
    // One material per section: the text gives the section its material.
    let mut names: HashSet<String> = m.sections.iter().map(|s| s.id.0.clone()).collect();
    let mut first: HashMap<Id, Id> = HashMap::new();
    let mut copies: HashMap<(Id, Id), Id> = HashMap::new();
    let mut added = Vec::new();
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
}

/// Slab, deck and wall properties. A deck is a floor's property only: walls on one are not written.
fn area_sections(m: &mut Model, report: &mut Report) {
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
        json!({ "id": "x", "material": "m", "thickness": 0.1 }),
        report,
    );
    // A floor or a wall by its slope (the import's test), whatever its section's property type; each on a
    // property of its own kind (the program skips a wall object on a slab property). A section used by floors
    // and walls is written twice, the walls' copy named `<id>_W`.
    let pos: HashMap<Id, [f64; 3]> = m
        .nodes
        .iter()
        .map(|n| (n.id.clone(), [n.x, n.y, n.z]))
        .collect();
    let limit = m.angle_limits().beam_floor;
    let is_wall: Vec<bool> = m
        .areas
        .iter()
        .map(|a| {
            let pts: Vec<[f64; 3]> = a.nodes.iter().filter_map(|n| pos.get(n).copied()).collect();
            !super::objects::flat(&pts, limit)
        })
        .collect();
    let decks: HashSet<Id> = m
        .area_sections
        .iter()
        .filter(|s| s.deck.is_some())
        .map(|s| s.id.clone())
        .collect();
    let on_deck = |a: &osab_solver::model::Area, w: bool| w && decks.contains(&a.section);
    let walls_on_decks = m
        .areas
        .iter()
        .zip(&is_wall)
        .filter(|(a, &w)| on_deck(a, w))
        .count();
    let is_wall: Vec<bool> = if walls_on_decks > 0 {
        report.not_written(
            "areas (walls on deck sections)",
            "a deck is a floor's property in the program that reads this text",
            walls_on_decks,
        );
        let keep: Vec<bool> = m
            .areas
            .iter()
            .zip(&is_wall)
            .map(|(a, &w)| !on_deck(a, w))
            .collect();
        let mut k = keep.iter();
        m.areas.retain(|_| *k.next().expect("one flag per area"));
        is_wall
            .into_iter()
            .zip(keep)
            .filter(|p| p.1)
            .map(|p| p.0)
            .collect()
    } else {
        is_wall
    };
    let (mut wall_use, mut floor_use) = (HashSet::new(), HashSet::new());
    for (a, &w) in m.areas.iter().zip(&is_wall) {
        if !a.section.0.is_empty() {
            if w {
                wall_use.insert(a.section.clone());
            } else {
                floor_use.insert(a.section.clone());
            }
        }
    }
    let mut names: HashSet<Id> = m.area_sections.iter().map(|s| s.id.clone()).collect();
    let mut copies = Vec::new();
    let mut copy_of: HashMap<Id, Id> = HashMap::new();
    for s in &mut m.area_sections {
        if let Some(d) = &mut s.deck {
            // The text holds an unfilled deck's steel only and a solid slab deck's fill only (the other material
            // plays no part in either).
            match d.kind {
                DeckType::Unfilled => s.material = d.steel.clone(),
                DeckType::Solid => d.steel = s.material.clone(),
                DeckType::Filled => {}
            }
            s.property_type = Some(AreaPropertyType::Deck);
            continue;
        }
        let wall = match (wall_use.contains(&s.id), floor_use.contains(&s.id)) {
            (true, false) => true,
            (false, true) => false,
            (true, true) => {
                let mut id = Id(format!("{}_W", s.id.0));
                while names.contains(&id) {
                    id = Id(format!("{}_W", id.0));
                }
                names.insert(id.clone());
                let mut c = s.clone();
                c.id = id.clone();
                c.property_type = Some(AreaPropertyType::Wall);
                copies.push(c);
                copy_of.insert(s.id.clone(), id);
                false
            }
            (false, false) => s.property_type == Some(AreaPropertyType::Wall),
        };
        s.property_type = Some(if wall {
            AreaPropertyType::Wall
        } else {
            AreaPropertyType::Slab
        });
    }
    if !copies.is_empty() {
        let list: Vec<String> = copy_of.iter().map(|(a, b)| format!("{a} as {b}")).collect();
        report.note(format!(
            "area sections used by floors and walls written twice, the walls' copy apart: {}",
            list.join(", ")
        ));
        m.area_sections.extend(copies);
        for (a, &w) in m.areas.iter_mut().zip(&is_wall) {
            if let (true, Some(c)) = (w, copy_of.get(&a.section)) {
                a.section = c.clone();
            }
        }
    }
    for s in m.area_sections.iter_mut().filter(|s| s.deck.is_none()) {
        let wall = s.property_type == Some(AreaPropertyType::Wall);
        s.property_type = Some(if wall {
            AreaPropertyType::Wall
        } else {
            AreaPropertyType::Slab
        });
        if wall {
            s.slab_type = SlabType::Slab;
            s.one_way = false;
        } else {
            s.stiff_zone = false;
            // One-way load distribution: membranes only (the import's rule).
            if s.kind != ShellType::Membrane {
                s.one_way = false;
            }
        }
    }
}

/// Joints, frames and areas: the fields the tables hold. Trusses are not written (the program has none).
fn objects(m: &mut Model, report: &mut Report) {
    keep_fields(
        &mut m.nodes,
        "nodes",
        &["id", "x", "y", "z"],
        &[],
        json!({ "id": "x" }),
        report,
    );
    let trusses = m
        .frames
        .iter()
        .filter(|f| f.kind == FrameKind::Truss)
        .count();
    if trusses > 0 {
        report.not_written("frames (trusses)", &reason("S2"), trusses);
        m.frames.retain(|f| f.kind != FrameKind::Truss);
    }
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
            "end_offsets",
            "rigid_zone",
            "line_spring",
            "insertion",
            "output_stations",
            "cracking",
        ],
        &[],
        json!({ "id": "x", "type": "frame", "nodes": ["a", "b"] }),
        report,
    );
    keep_fields(
        &mut m.areas,
        "areas",
        &[
            "id",
            "nodes",
            "section",
            "mesh",
            "edge_restraints",
            "area_spring",
            "opening",
            "insertion",
            "angle",
            "cracking",
        ],
        &[],
        json!({ "id": "x", "nodes": ["a", "b", "c"] }),
        report,
    );
    // Insertion points: the program's analysis keeps a frame's and a floor's stiffness at its axis or mid-plane
    // whatever the transform option says,
    // so the transform is not written; an area keeps only its cardinal point.
    let mut transformed = 0;
    for f in &mut m.frames {
        if let Some(ins) = &mut f.insertion {
            if ins.transform {
                ins.transform = false;
                transformed += 1;
            }
        }
    }
    for a in &mut m.areas {
        if let Some(ins) = &mut a.insertion {
            if ins.transform {
                ins.transform = false;
                transformed += 1;
            }
            if ins.point == AreaCardinal::Middle {
                a.insertion = None;
            }
        }
    }
    if transformed > 0 {
        report.not_written(
            "insertion transform (frames and areas)",
            "the analysis of the program that reads this text keeps the stiffness at the axis or mid-plane",
            transformed,
        );
    }
    // End offsets of length 0 are none (the import's reading).
    for f in &mut m.frames {
        if let Some(EndOffsets::Lengths { i, j }) = f.end_offsets {
            if i == 0.0 && j == 0.0 {
                f.end_offsets = None;
            }
        }
    }
    // The program keeps no joint that no frame or area uses.
    let used: HashSet<Id> = m
        .frames
        .iter()
        .flat_map(|f| f.nodes.iter().cloned())
        .chain(m.areas.iter().flat_map(|a| a.nodes.iter().cloned()))
        .collect();
    let n = m.nodes.iter().filter(|x| !used.contains(&x.id)).count();
    if n > 0 {
        report.not_written(
            "nodes (no frame or area attached)",
            "the program that reads this text keeps no joint without an object: left out with its support and loads",
            n,
        );
        m.nodes.retain(|x| used.contains(&x.id));
        m.supports.retain(|s| used.contains(&s.node));
    }
}

/// The mesh: the settings for floors and walls as they are; "off" (every area one element) as a floor's
/// "No Auto Mesh", the same thing. A wall cannot be kept from meshing, nor an area given its own size, in the
/// text: those are not written.
fn mesh(m: &mut Model, report: &mut Report) {
    let walled: HashSet<Id> = m
        .area_sections
        .iter()
        .filter(|s| s.property_type == Some(AreaPropertyType::Wall))
        .map(|s| s.id.clone())
        .collect();
    let off = m.mesh == Some(MeshSetting::Word(MeshWord::Off));
    if off {
        m.mesh = None;
    }
    if let Some(MeshSetting::Auto(s)) = &mut m.mesh {
        if !s.refine {
            report.not_written("mesh.refine", &reason(""), 1);
            s.refine = true;
        }
    }
    // Edge restraints: missing = on for walls, off for floors, by the slope (the import's test).
    let pos: HashMap<Id, [f64; 3]> = m
        .nodes
        .iter()
        .map(|n| (n.id.clone(), [n.x, n.y, n.z]))
        .collect();
    let limit = m.angle_limits().beam_floor;
    let mut null_edges = 0;
    for a in &mut m.areas {
        let pts: Vec<[f64; 3]> = a.nodes.iter().filter_map(|n| pos.get(n).copied()).collect();
        let wall_like = !super::objects::flat(&pts, limit);
        if a.edge_restraints == Some(wall_like) {
            a.edge_restraints = None;
        }
        if a.section.0.is_empty() && a.edge_restraints.is_some() {
            null_edges += 1;
            a.edge_restraints = None;
        }
    }
    if null_edges > 0 {
        report.not_written(
            "areas[].edge_restraints (null areas)",
            &reason("S2"),
            null_edges,
        );
    }
    let (mut walls, mut sized) = (0, 0);
    for a in &mut m.areas {
        if off {
            a.mesh = Some(AreaMesh::Word(AreaMeshWord::None));
        }
        match a.mesh {
            Some(AreaMesh::Size { .. }) => {
                sized += 1;
                a.mesh = None;
            }
            Some(AreaMesh::Word(_)) if a.section.0.is_empty() || walled.contains(&a.section) => {
                walls += 1;
                a.mesh = None;
            }
            // A sloping area on a slab property: the program ignores its "No Auto Mesh".
            Some(AreaMesh::Word(_))
                if {
                    let pts: Vec<[f64; 3]> =
                        a.nodes.iter().filter_map(|n| pos.get(n).copied()).collect();
                    !super::objects::flat(&pts, limit)
                } =>
            {
                walls += 1;
                a.mesh = None;
            }
            _ => {}
        }
    }
    if walls > 0 {
        report.not_written(
            "areas[].mesh (walls, sloping floors or null areas kept as one element)",
            &reason("S2"),
            walls,
        );
    }
    if sized > 0 {
        report.not_written("areas[].mesh (element sizes)", &reason("S2"), sized);
    }
}

/// The direction names a support gives, in the table's order.
pub(super) fn fixed(fix: &Fix) -> Option<Vec<String>> {
    match fix {
        Fix::Preset(p) if p == "fixed" => {
            Some(DOFS.iter().map(|d| d.to_ascii_lowercase()).collect())
        }
        Fix::Preset(p) if p == "pinned" => Some(vec!["ux".into(), "uy".into(), "uz".into()]),
        Fix::Preset(p) if p == "free" => Some(Vec::new()),
        Fix::Preset(_) => None,
        Fix::List(l) => {
            let l: Vec<String> = l.iter().map(|d| d.to_ascii_lowercase()).collect();
            Some(
                DOFS.iter()
                    .map(|d| d.to_ascii_lowercase())
                    .filter(|d| l.contains(d))
                    .collect(),
            )
        }
    }
}

/// Supports as the import gives them back: all six directions `fixed`, the three translations `pinned`, else
/// the list in the table's order; a support restraining nothing is none.
fn supports(m: &mut Model, report: &mut Report) {
    let mut unknown = 0;
    let mut out = Vec::new();
    for s in &m.supports {
        let Some(l) = fixed(&s.fix) else {
            unknown += 1;
            continue;
        };
        let fix = match l.len() {
            0 => continue,
            6 => Fix::Preset("fixed".into()),
            3 if l == ["ux", "uy", "uz"] => Fix::Preset("pinned".into()),
            _ => Fix::List(l),
        };
        out.push(osab_solver::model::Support {
            node: s.node.clone(),
            fix,
        });
    }
    if unknown > 0 {
        report.not_written("supports (unknown preset)", &reason(""), unknown);
    }
    m.supports = out;
}

/// Global directions only; Z written as gravity (the value negated).
fn global(dir: LoadDir) -> bool {
    matches!(dir, LoadDir::X | LoadDir::Y | LoadDir::Z)
}

fn loads(m: &mut Model, report: &mut Report) {
    let p = m.nodes.iter().map(|n| (n.id.clone(), [n.x, n.y, n.z]));
    let pos: HashMap<Id, [f64; 3]> = p.collect();
    let len: HashMap<Id, f64> = m
        .frames
        .iter()
        .filter_map(|f| {
            let (a, b) = (pos.get(&f.nodes[0])?, pos.get(&f.nodes[1])?);
            Some((
                f.id.clone(),
                ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt(),
            ))
        })
        .collect();
    let areas: HashSet<Id> = m.areas.iter().map(|a| a.id.clone()).collect();
    let nodes: HashSet<Id> = pos.keys().cloned().collect();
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
        ],
        &[],
        json!({ "id": "x" }),
        report,
    );
    let (mut point, mut local, mut orphan) = (0, 0, 0);
    for p in &mut m.load_patterns {
        if p.kind == PatternType::Hydrostatic || p.kind == PatternType::Construction {
            report.note(format!(
                "load pattern {}: its type has no word in the text: written as Other",
                p.id
            ));
            p.kind = PatternType::Other;
        }
        p.node_loads.retain(|l| {
            let keep = nodes.contains(&l.node);
            orphan += usize::from(!keep);
            keep
        });
        let mut frame_loads = Vec::new();
        for l in std::mem::take(&mut p.frame_loads) {
            let Some(&n) = len.get(l.frame()) else {
                orphan += 1;
                continue;
            };
            let whole = |from: Option<f64>, to: Option<f64>| {
                let (a, b) = (from.unwrap_or(0.0), to.unwrap_or(n));
                if a.abs() <= 1e-9 * n && (b - n).abs() <= 1e-9 * n {
                    (None, None)
                } else {
                    (Some(a), Some(b))
                }
            };
            match l {
                FrameLoad::Point { .. } => point += 1,
                FrameLoad::Uniform { dir, .. } | FrameLoad::Trapezoidal { dir, .. }
                    if !global(dir) =>
                {
                    local += 1
                }
                FrameLoad::Uniform {
                    frame,
                    dir,
                    w,
                    from,
                    to,
                } => {
                    let (from, to) = whole(from, to);
                    frame_loads.push(FrameLoad::Uniform {
                        frame,
                        dir,
                        w,
                        from,
                        to,
                    });
                }
                FrameLoad::Trapezoidal {
                    frame,
                    dir,
                    w1,
                    w2,
                    from,
                    to,
                } => {
                    let (from, to) = whole(from, to);
                    frame_loads.push(if w1 == w2 {
                        FrameLoad::Uniform {
                            frame,
                            dir,
                            w: w1,
                            from,
                            to,
                        }
                    } else {
                        FrameLoad::Trapezoidal {
                            frame,
                            dir,
                            w1,
                            w2,
                            from,
                            to,
                        }
                    });
                }
            }
        }
        p.frame_loads = frame_loads;
        let mut area_loads: Vec<AreaLoad> = Vec::new();
        for l in std::mem::take(&mut p.area_loads) {
            if !areas.contains(&l.area) {
                orphan += 1;
            } else if !global(l.dir) {
                local += 1;
            } else {
                area_loads.push(l);
            }
        }
        p.area_loads = area_loads;
    }
    if point > 0 {
        report.not_written("frame point loads", &reason("S2"), point);
    }
    if local > 0 {
        report.not_written("loads in local directions", &reason("S2"), local);
    }
    if orphan > 0 {
        report.not_written("loads on objects not written", &reason("S2"), orphan);
    }
}

fn cases(m: &mut Model, report: &mut Report) {
    keep_fields(
        &mut m.load_cases,
        "load_cases",
        &["id", "loads", "cracked", "nonlinear", "stiffness_from"],
        &[],
        json!({ "id": "x" }),
        report,
    );
    let mut dropped_staged = 0usize;
    m.load_cases.retain(|c| {
        if c.nonlinear
            .as_ref()
            .and_then(|n| n.stages.as_ref())
            .is_some()
        {
            dropped_staged += 1;
            false
        } else {
            true
        }
    });
    if dropped_staged > 0 {
        report.not_written(
            "load_cases[].nonlinear.stages",
            "SAFE text has no known staged construction spelling: case and its combinations not written",
            dropped_staged,
        );
    }
    let patterns: HashSet<Id> = m.load_patterns.iter().map(|p| p.id.clone()).collect();
    let (mut controls, mut save, mut events, mut tolerance, mut iterations) = (0, 0, 0, 0, 0);
    let mut max_steps = 0;
    for c in &mut m.load_cases {
        c.loads.retain(|l| patterns.contains(&l.pattern));
        if let Some(nonlinear) = &mut c.nonlinear {
            controls += usize::from(nonlinear.control.take().is_some());
            save += usize::from(nonlinear.save.take().is_some());
            events += usize::from(nonlinear.events.take().is_some());
            tolerance += usize::from(nonlinear.tolerance.take().is_some());
            iterations += usize::from(nonlinear.iterations.take().is_some());
            max_steps += usize::from(nonlinear.max_steps.take().is_some());
        }
    }
    if controls > 0 {
        report.not_written(
            "load_cases[].nonlinear.control",
            "SAFE text has no known displacement-control fields",
            controls,
        );
    }
    if save > 0 {
        report.not_written(
            "load_cases[].nonlinear.save",
            "SAFE text has no verified multiple-state result option",
            save,
        );
    }
    if events > 0 {
        report.not_written(
            "load_cases[].nonlinear.events",
            "SAFE text has no key for disabling event-to-event stepping",
            events,
        );
    }
    if tolerance > 0 {
        report.not_written(
            "load_cases[].nonlinear.tolerance",
            "SAFE text import does not read static nonlinear convergence tolerance",
            tolerance,
        );
    }
    if iterations > 0 {
        report.not_written(
            "load_cases[].nonlinear.iterations",
            "SAFE text import does not read static nonlinear iteration limits",
            iterations,
        );
    }
    if max_steps > 0 {
        report.not_written(
            "load_cases[].nonlinear.max_steps",
            "SAFE text import does not read a limit on the steps of a static nonlinear case",
            max_steps,
        );
    }
    // Combinations naming something left out go too, until none does.
    loop {
        let names: HashSet<Id> = m
            .load_cases
            .iter()
            .map(|c| c.id.clone())
            .chain(
                m.load_combinations
                    .iter()
                    .filter(|c| c.kind != osab_solver::model::ComboType::Mean)
                    .map(|c| c.id.clone()),
            )
            .collect();
        let before = m.load_combinations.len();
        m.load_combinations.retain(|c| {
            c.kind == osab_solver::model::ComboType::Mean
                || c.items.iter().all(|i| {
                    i.case
                        .as_ref()
                        .or(i.combo.as_ref())
                        .is_some_and(|n| names.contains(n))
                })
        });
        let n = before - m.load_combinations.len();
        if n == 0 {
            break;
        }
        report.not_written(
            "load_combinations (naming cases not written)",
            &reason("S2"),
            n,
        );
    }
}
