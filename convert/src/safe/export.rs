//! OSAB model -> SAFE text (CONVERTER_PLAN.md, sections 5 and 7).
//!
//! First [`prepared`] makes the model this exporter writes: frames in the end order, loads held by cases moved
//! into patterns, and everything the tables cannot take yet taken out and reported as **not written** (with
//! the task that will write it). The writers then write that model completely, in the model's own units, so
//! importing the text gives it back (`convert/tests/roundtrip.rs`, object by object, by position). Tables come
//! in alphabetical order as the program writes them, without GUIDs. The objects keep their OSAB ids as unique
//! names; every joint row carries `"Is Auto Point"=No IsSpecial=No` (without them the program skips the row and
//! everything on that joint: SOURCES, *SAFE text models*).
//!
//! Written (task S2): materials, frame sections (rectangles, circles, I shapes, general), slab and wall
//! properties, points, frames (beams, braces and columns by their slope), floors and walls (by their slope),
//! restraints, the section, end offset and angle assignments, load patterns with their joint, distributed frame and uniform
//! area loads in global directions, linear static cases and combinations. The whole model, or the chosen
//! stories (`--stories`, [`stories`]): several levels go into one file, which the program analyses together.

use std::collections::{HashMap, HashSet};

use osab_solver::model::{
    AreaCardinal, AreaLoad, AreaMesh, AreaMeshWord, AreaPropertyType, ComboType, DeckType,
    EndOffsets, Fix, FloorMesh, FrameKind, FrameLoad, LoadDir, MaterialType, MeshSetting, MeshWord,
    OutputStations, PatternType, ShellType, SlabType,
};
use osab_solver::{Id, Model};
use serde_json::{json, Value};

use super::rules::{FRAME_MODIFIERS, SHELL_MODIFIERS, UNUSED_FLOOR_CRACKING};
use crate::etabs::export::{
    cases_into_patterns, keep_fields, reason, self_weight_as_modifiers, springs,
};
use crate::etabs::labels::frame_prefix;
use crate::report::Report;
use crate::text::format_number;
use crate::text::table::{self, Row, Table, TableFile};
use crate::ExportOptions;

/// The version written in `PROGRAM CONTROL` (the one the fixtures are checked with).
pub const VERSION: &str = "23.3.2";

/// The model's top-level parts this exporter writes; the round-trip tests compare exactly these.
pub const WRITTEN: &[&str] = &[
    "version",
    "title",
    "units",
    "materials",
    "sections",
    "area_sections",
    "nodes",
    "frames",
    "areas",
    "supports",
    "load_patterns",
    "load_cases",
    "load_combinations",
    "mesh",
    "springs",
    "line_spring_props",
    "area_spring_props",
    "cracking",
    "beam_torsion_factor",
];

/// The joint directions in the restraint table's order.
const DOFS: [&str; 6] = ["UX", "UY", "UZ", "RX", "RY", "RZ"];

/// Units the program's `CurrUnits` knows: force, length, temperature.
fn units_text(m: &Model) -> Option<String> {
    let force = match m.units.force.to_ascii_lowercase().as_str() {
        "kn" => "kN",
        "n" => "N",
        "kip" => "kip",
        "lb" => "lb",
        "tonf" => "tonf",
        "kgf" => "kgf",
        _ => return None,
    };
    let (length, temp) = match m.units.length.to_ascii_lowercase().as_str() {
        "m" => ("m", "C"),
        "mm" => ("mm", "C"),
        "cm" => ("cm", "C"),
        "in" => ("in", "F"),
        "ft" => ("ft", "F"),
        _ => return None,
    };
    Some(format!("{force}, {length}, {temp}"))
}

/// The model the exporter writes and the report so far.
pub fn prepared(model: &Model, opts: &ExportOptions) -> (Model, Report) {
    let mut report = Report::default();
    let (mut m, _) = model.oriented();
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
    top_level(&mut m, &mut report);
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

/// The tables of cracked floors (none without cracking settings): the cracking options (Quick bars, or User and
/// Designed with the least ratio), the bar sizes they and the design preferences name, the preferences of
/// [`CRACK_CODE`] (covers, bar size, inner layer). With a slab design, write its preferences, rebar material,
/// floor overrides and strength combinations.
fn cracking_tables(
    m: &Model,
    general: &mut Rows,
    mech: &mut Rows,
    report: &mut Report,
) -> Vec<(&'static str, Rows)> {
    let Some(c) = &m.cracking else {
        return Vec::new();
    };
    let mut out: Vec<(&'static str, Rows)> = Vec::new();
    let inch = 0.0254 / m.units.metres();
    // Bar sizes, by diameter: the preferences' bar and the Quick bars (a diameter from each one's area).
    let mut sizes: Vec<(String, f64, f64)> = Vec::new();
    let mut size = |d: f64, a: f64| -> String {
        if let Some(s) = sizes
            .iter()
            .find(|s| (s.1 - d).abs() <= 1e-9 * d && (s.2 - a).abs() <= 1e-9 * a)
        {
            return s.0.clone();
        }
        let mut name = bar_name(d, inch);
        let base = name.clone();
        let mut k = 1;
        while sizes.iter().any(|s| s.0 == name) {
            k += 1;
            name = format!("{base}_{k}");
        }
        sizes.push((name.clone(), d, a));
        name
    };
    let pref_bar = size(
        c.bar_diameter,
        std::f64::consts::PI / 4.0 * c.bar_diameter.powi(2),
    );
    let quick = |b: &osab_solver::cracked::Bars, size: &mut dyn FnMut(f64, f64) -> String| {
        let d = (4.0 * b.bar_area / std::f64::consts::PI).sqrt();
        (size(d, b.bar_area), b.spacing)
    };
    let mut options = Rows::new();
    let mut r = Vec::new();
    match (&c.top, &c.bottom) {
        (Some(t), Some(b)) => {
            let (ts, tsp) = quick(t, &mut size);
            let (bs, bsp) = quick(b, &mut size);
            r.extend([
                ("Reinforcement Source", "Quick".to_string()),
                ("Top Bar Size", ts),
                ("Top Bar Spacing", number(tsp)),
                ("Bottom Bar Size", bs),
                ("Bottom Bar Spacing", number(bsp)),
            ]);
        }
        _ => r.push(("Reinforcement Source", "User and Designed".to_string())),
    }
    r.extend([
        ("Minimum Tension Ratio", number(c.min_tension_ratio)),
        ("Minimum Compression Ratio", "0".to_string()),
    ]);
    options.push(r);
    out.push(("ANALYSIS OPTIONS - CRACKING ANALYSIS OPTIONS", options));
    let mut bars = Rows::new();
    for (name, d, a) in &sizes {
        bars.push(vec![
            ("Name", name.clone()),
            ("Diameter", number(*d)),
            ("Area", number(*a)),
        ]);
    }
    out.push(("REINFORCING BAR SIZES", bars));
    let inner = match c.inner {
        osab_solver::cracked::InnerLayer::One => "Layer A",
        osab_solver::cracked::InnerLayer::Two => "Layer B",
    };
    let mut pref = vec![
        ("CoverTop", number(c.cover_top)),
        ("CoverBot", number(c.cover_bottom)),
        ("BarSize", pref_bar),
        ("InnerLayer", inner.to_string()),
    ];
    // The slab design's own values, else the program's defaults (its text reports every field left out).
    let mut design: Option<(f64, bool, f64)> = None;
    if let Some(d) = &c.designed {
        let mut floors = m
            .areas
            .iter()
            .filter(|a| {
                !a.opening
                    && m.area_section(&a.section)
                        .is_some_and(|s| s.property_type != Some(AreaPropertyType::Wall))
            })
            .peekable();
        let unsupported = if c.top.is_some() {
            Some("the text model takes one reinforcement source: the Quick bars are written")
        } else if floors.peek().is_none() {
            Some("the text model's slab design requires a floor")
        } else if d.combos.is_empty()
            || d.combos
                .iter()
                .any(|id| !m.load_combinations.iter().any(|combo| &combo.id == id))
        {
            Some("the text model's slab design requires named load combinations")
        } else {
            None
        };
        if let Some(reason) = unsupported {
            report.not_written("cracking.designed", reason, 1);
        } else {
            if c.crack_beams && m.frames.iter().any(|f| !f.section.0.is_empty()) {
                report.not_written(
                    "cracking.designed (beam bars)",
                    "the text carries the slab design assignments only",
                    1,
                );
            }
            design = Some((d.phi, d.ignore_beneficial_axial, d.pattern_live_factor));

            let mut material = REBAR.to_string();
            let mut suffix = 1;
            while m
                .materials
                .iter()
                .any(|mat| mat.id.0.eq_ignore_ascii_case(&material))
            {
                suffix += 1;
                material = format!("{REBAR}_{suffix}");
            }
            let es = REBAR_E_KN_M2 * 1000.0 / m.units.newtons() * m.units.metres().powi(2);
            general.push(vec![
                ("Material", material.clone()),
                ("Type", "Rebar".into()),
                ("SymType", "Uniaxial".into()),
            ]);
            mech.push(vec![
                ("Material", material.clone()),
                ("DensityType", "Weight".into()),
                ("UnitWeight", "0".into()),
                ("E1", number(es)),
                ("A1", "0".into()),
            ]);
            let fu = 1.5 * d.fy;
            let mut rebar = Rows::new();
            rebar.push(vec![
                ("Material", material.clone()),
                ("Fy", number(d.fy)),
                ("Fu", number(fu)),
                ("Fye", number(1.1 * d.fy)),
                ("Fue", number(1.1 * fu)),
                ("SSCurveOpt", "Simple".into()),
                ("SSHysType", "Kinematic".into()),
                ("SHard", "0.01".into()),
                ("SCap", "0.09".into()),
                ("FinalSlope", "-0.1".into()),
            ]);
            out.push(("MATERIAL PROPERTIES - REBAR DATA", rebar));

            let mut over = Rows::new();
            for a in floors {
                over.push(vec![
                    ("Unique Name", a.id.0.clone()),
                    ("Rebar Material", material.clone()),
                    ("Cover Specification Type", "From Preferences".into()),
                    ("LLRF", "1".into()),
                    ("Design?", "Yes".into()),
                    ("Ignote PT?", "No".into()),
                ]);
            }
            out.push((
                "CONCRETE SLAB DESIGN OVERWRITES - FINITE ELEMENT BASED",
                over,
            ));
            let mut combos = Rows::new();
            for id in &d.combos {
                combos.push(vec![
                    ("Combo Type", "Strength".into()),
                    ("Combo Name", id.0.clone()),
                ]);
            }
            out.push(("CONCRETE SLAB DESIGN LOAD COMBINATION DATA", combos));
        }
    }
    let (phi, ignore_pu, pattern) = design.unwrap_or((0.9, true, 0.75));
    // The row requires the defaults for fields outside the slab flexure design.
    pref.extend([
        ("PhiTen", number(phi)),
        ("PhiComp", "0.65".into()),
        ("PhiShear", "0.75".into()),
        ("Ignore Pu?", yes(ignore_pu).into()),
        ("Pattern Live Load Factor", number(pattern)),
        ("PTCGSTop", number(inch)),
        ("PTCGSBotExt", number(1.75 * inch)),
        ("PTCGSBotInt", number(inch)),
        ("SlabType", "Two Way".into()),
        ("Cover Beam Top", number(1.5 * inch)),
        ("Cover Beam Bottom", number(1.5 * inch)),
        ("PTCGS Beam Top", number(2.0 * inch)),
        ("PTCGS Beam Bottom", number(2.0 * inch)),
        ("UserStress", "No".into()),
        ("InitConcRat", "0.8".into()),
    ]);
    let mut p = Rows::new();
    p.push(pref);
    out.push(("CONCRETE DESIGN PREFERENCES - ACI 318-14", p));
    out
}

/// A bar size's name by its diameter: whole millimetres ("16"), else eighths of an inch ("#5"), else the
/// millimetres to one decimal ("9.5"); `inch` is an inch in the model's length unit.
fn bar_name(d: f64, inch: f64) -> String {
    let mm = d / inch * 25.4;
    let eighths = d / inch * 8.0;
    if (mm - mm.round()).abs() <= 0.01 * mm.max(1.0) / 10.0 && mm.round() >= 1.0 {
        format!("{}", mm.round())
    } else if (eighths - eighths.round()).abs() <= 0.002 * eighths && eighths.round() >= 2.0 {
        format!("#{}", eighths.round())
    } else {
        format!("{:.1}", mm)
    }
}

const REBAR: &str = "OSAB_REBAR";

/// Bars of 29,000 ksi in kN/m2: the modulus the program's cracked cases use for every bar.
const REBAR_E_KN_M2: f64 = 199_947_961.501_882_5;

/// The design code whose preferences carry the covers, bar size and inner layer of cracked floors (the one
/// OSAB's cracked rules were measured with).
const CRACK_CODE: &str = "ACI 318-14";

/// Cracked cases without settings are written as the linear sum of their loads. Floor and frame
/// exclusions are reported because the cracking analysis does not use them.
fn cracking(m: &mut Model, report: &mut Report) {
    let floor_exclusions = m
        .areas
        .iter_mut()
        .filter_map(|a| a.cracking.take())
        .filter(|&included| !included)
        .count();
    let frame_exclusions = m
        .frames
        .iter_mut()
        .filter_map(|f| f.cracking.take())
        .filter(|&included| !included)
        .count();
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
        let n = m
            .load_cases
            .iter_mut()
            .filter_map(|c| c.cracked.take())
            .count();
        report.not_written(
            "load_cases[].cracked (no cracking settings: written as linear cases)",
            &reason("S3"),
            n,
        );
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

/// The chosen stories (`--stories`; CONVERTER_PLAN section 5): each story's floors, beams and null objects at its
/// level, with the columns, braces and walls directly below and above it (attached at the level, on one side of
/// it); their far ends get fixed supports where they have none. Everything else is not written, counted by kind
/// and story (an object's story: the highest at or below its top). Several stories go into one file: the
/// program analyses every level of it together (measured 2026-11-21, SAFE 23.3.2: two slabs on columns, and a
/// slab with columns below and above, gave OSAB's reactions and deflections).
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
    springs(m);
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
        report.not_written(&key, &reason("S2"), n);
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
fn shape_kind(s: &osab_solver::model::Section) -> Option<&'static str> {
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
    // whatever the transform option says (measured 2026-11-22: b62's members and floors with the transform give
    // the results of those without it), so the transform is not written; an area keeps only its cardinal point.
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
    // The program keeps no joint that no frame or area uses (measured 2026-11-21: it drops it with its
    // restraint and loads).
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
            // A sloping area on a slab property: the program ignores its "No Auto Mesh" (measured 2026-11-21).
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
fn fixed(fix: &Fix) -> Option<Vec<String>> {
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
        &["id", "loads", "cracked"],
        &[],
        json!({ "id": "x" }),
        report,
    );
    let patterns: HashSet<Id> = m.load_patterns.iter().map(|p| p.id.clone()).collect();
    for c in &mut m.load_cases {
        c.loads.retain(|l| patterns.contains(&l.pattern));
    }
    // Combinations naming something left out go too, until none does.
    loop {
        let names: HashSet<Id> = m
            .load_cases
            .iter()
            .map(|c| c.id.clone())
            .chain(m.load_combinations.iter().map(|c| c.id.clone()))
            .collect();
        let before = m.load_combinations.len();
        m.load_combinations.retain(|c| {
            c.items.iter().all(|i| {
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

fn number(v: f64) -> String {
    format_number(v)
}

fn yes(v: bool) -> &'static str {
    if v {
        "Yes"
    } else {
        "No"
    }
}

/// The rows of one table, by field and value.
struct Rows(Vec<Vec<(String, String)>>);

impl Rows {
    fn new() -> Rows {
        Rows(Vec::new())
    }

    fn push(&mut self, fields: Vec<(&str, String)>) {
        self.0.push(
            fields
                .into_iter()
                .map(|(k, v)| (k.to_string(), v))
                .collect(),
        );
    }
}

pub fn export(model: &Model, opts: &ExportOptions) -> (String, Report) {
    let (m, mut report) = prepared(model, opts);
    crate::notes::safe_walls(&m, &mut report);
    report.source.format = "safe-text".into();
    report.source.program = "SAFE".into();
    report.source.version = VERSION.into();
    let units = units_text(&m).unwrap_or_else(|| "kN, m, C".into());
    report.source.units = units.split(", ").map(str::to_string).collect();
    report.source.encoding = "UTF-8".into();

    let mut tables: Vec<(&str, Rows)> = Vec::new();
    let mut add = |name: &'static str, rows: Rows| {
        if !rows.0.is_empty() {
            tables.push((name, rows));
        }
    };

    // Definitions.
    let mut general = Rows::new();
    let mut mech = Rows::new();
    let mut conc = Rows::new();
    let mut steel = Rows::new();
    // The program's default thermal coefficients (per degree of the text's temperature unit: C with metres,
    // F with inches): OSAB has no temperature loads and keeps none, so a coefficient read from a text is not
    // given back.
    let fahrenheit = units.ends_with('F');
    let thermal = |kind: &str| -> String {
        match (kind, fahrenheit) {
            ("Concrete", false) => "9.9E-06",
            ("Concrete", true) => "5.5E-06",
            ("Steel", false) => "1.17E-05",
            ("Steel", true) => "6.5E-06",
            _ => "0",
        }
        .into()
    };
    for mat in &m.materials {
        let kind = match mat.kind {
            Some(MaterialType::Concrete) => "Concrete",
            Some(MaterialType::Steel) => "Steel",
            _ => "Other",
        };
        let id = mat.id.0.clone();
        let sym = if mat.orthotropic.is_some() {
            "Orthotropic"
        } else {
            "Isotropic"
        };
        general.push(vec![
            ("Material", id.clone()),
            ("Type", kind.into()),
            ("SymType", sym.into()),
        ]);
        let mut r = vec![
            ("Material", id.clone()),
            ("DensityType", "Weight".into()),
            ("UnitWeight", number(mat.weight)),
        ];
        if let Some(o) = mat.orthotropic {
            // The program's fields (`checks/safe_orthotropic_text.cs`); a thermal coefficient per axis.
            for (k, v) in ["E1", "E2", "E3"].into_iter().zip(o.e) {
                r.push((k, number(v)));
            }
            for (k, v) in ["G12", "G13", "G23"].into_iter().zip(o.g) {
                r.push((k, number(v)));
            }
            for (k, v) in ["U12", "U13", "U23"].into_iter().zip(o.nu) {
                r.push((k, number(v)));
            }
            r.extend([
                ("A1", thermal(kind)),
                ("A2", thermal(kind)),
                ("A3", thermal(kind)),
            ]);
        } else {
            r.push(("E1", number(mat.e)));
            r.push(("A1", thermal(kind)));
            if let Some(nu) = mat.nu {
                r.push(("U12", number(nu)));
            }
        }
        mech.push(r);
        if kind == "Concrete" {
            let mut r = vec![("Material", id.clone())];
            if let Some(fc) = mat.fc {
                r.push(("Fc", number(fc)));
            }
            r.push(("LtWtConc", "No".into()));
            match mat.fr {
                Some(fr) => r.extend([("IsUserFr", "Yes".into()), ("UserFr", number(fr))]),
                None => r.push(("IsUserFr", "No".into())),
            }
            // The program's defaults for its nonlinear stress-strain curve, which OSAB does not use.
            r.extend([
                ("SSCurveOpt", "Mander".into()),
                ("SSHysType", "Concrete".into()),
                ("SFc", "0.00221914".into()),
                ("SCap", "0.005".into()),
                ("FinalSlope", "-0.1".into()),
                ("FAngle", "0".into()),
                ("DAngle", "0".into()),
            ]);
            conc.push(r);
        }
        if kind == "Steel" && (mat.fy.is_some() || mat.fu.is_some()) {
            let mut r = vec![("Material", id.clone())];
            if let Some(v) = mat.fy {
                r.push(("Fy", number(v)));
            }
            if let Some(v) = mat.fu {
                r.push(("Fu", number(v)));
            }
            steel.push(r);
        }
    }
    report.count("materials", m.materials.len());

    let section_material: HashMap<&Id, &Id> = m
        .frames
        .iter()
        .filter(|f| !f.section.0.is_empty())
        .map(|f| (&f.section, &f.material))
        .collect();
    let first_material = m
        .materials
        .first()
        .map(|x| x.id.clone())
        .unwrap_or_default();
    let (mut rect, mut circle, mut isec, mut gen_sections) =
        (Rows::new(), Rows::new(), Rows::new(), Rows::new());
    for s in &m.sections {
        let shape = s.shape.clone().unwrap_or(Value::Null);
        let dim = |k: &str| number(shape.get(k).and_then(Value::as_f64).unwrap_or(0.0));
        let material = section_material
            .get(&s.id)
            .map_or(first_material.0.clone(), |x| x.0.clone());
        let mut r = vec![("Name", s.id.0.clone()), ("Material", material)];
        let kind = shape_kind(s);
        match kind {
            Some("general") => {
                if let Some(d) = s.depth {
                    r.push(("Depth", number(d)));
                }
                if let Some(b) = s.width {
                    r.push(("Width", number(b)));
                }
                r.extend([
                    ("Area", number(s.A)),
                    ("As2", number(s.As2)),
                    ("As3", number(s.As3)),
                    ("I33", number(s.I33)),
                    ("I22", number(s.I22)),
                    ("I23", number(s.I23)),
                    ("J", number(s.J)),
                    ("Section Type", "Column".into()),
                ]);
            }
            Some("circle") => r.extend([
                ("From File?", "No".into()),
                ("Diameter", dim("diameter")),
                ("Rigid Zone?", yes(s.stiff_zone).into()),
                ("Column Drop Panel?", "No".into()),
                ("Include Column Capital?", "No".into()),
                ("Notional Size Type", "Auto".into()),
                ("Notional Auto Factor", "1".into()),
            ]),
            Some("i") => {
                let bottom = |k: &str, top: &str| {
                    number(
                        shape
                            .get(k)
                            .or_else(|| shape.get(top))
                            .and_then(Value::as_f64)
                            .unwrap_or(0.0),
                    )
                };
                r.extend([
                    ("From File?", "No".into()),
                    ("Total Depth", dim("depth")),
                    ("Top Flange Width", dim("width")),
                    ("Top Flange Thickness", dim("flange")),
                    ("Web Thickness", dim("web")),
                    ("Bottom Flange Width", bottom("bottom_width", "width")),
                    ("Bottom Flange Thickness", bottom("bottom_flange", "flange")),
                    ("Fillet Radius", "0".into()),
                ]);
            }
            _ => r.extend([
                ("From File?", "No".into()),
                ("Depth", dim("depth")),
                ("Width", dim("width")),
                ("Rigid Zone?", yes(s.stiff_zone).into()),
                ("Column Drop Panel?", "No".into()),
                ("Include Column Capital?", "No".into()),
                ("Notional Size Type", "Auto".into()),
                ("Notional Auto Factor", "1".into()),
                // A column section needs no bar materials (a beam section without them is skipped by the program).
                ("Section Type", "Column".into()),
            ]),
        }
        for (k, v) in FRAME_MODIFIERS.iter().zip(s.modifiers.as_array()) {
            r.push((k, number(v)));
        }
        match kind {
            Some("general") => gen_sections.push(r),
            Some("circle") => circle.push(r),
            Some("i") => isec.push(r),
            _ => rect.push(r),
        }
    }
    report.count("frame sections", m.sections.len());

    let mut slabs = Rows::new();
    let mut walls = Rows::new();
    let mut decks = Rows::new();
    let walled: HashSet<&Id> = m
        .area_sections
        .iter()
        .filter(|s| s.property_type == Some(AreaPropertyType::Wall))
        .map(|s| &s.id)
        .collect();
    for s in &m.area_sections {
        if let Some(d) = &s.deck {
            decks.push(deck_row(s, d));
            continue;
        }
        let kind = match s.kind {
            ShellType::ShellThin => "Shell-Thin",
            ShellType::ShellThick => "Shell-Thick",
            ShellType::Membrane => "Membrane",
        };
        let mut r = vec![("Name", s.id.0.clone()), ("Modeling Type", kind.into())];
        let wall = walled.contains(&s.id);
        if wall {
            r.extend([
                ("Material", s.material.0.clone()),
                ("Wall Thickness", number(s.thickness)),
                ("Include Auto Rigid Zone?", yes(s.stiff_zone).into()),
            ]);
        } else {
            let t = match s.slab_type {
                SlabType::Slab => "Slab",
                SlabType::Drop => "Drop",
                SlabType::Stiff => "Stiff",
            };
            r.extend([
                ("Property Type", t.into()),
                ("Material", s.material.0.clone()),
                ("Slab Thickness", number(s.thickness)),
                ("Notional Size Type", "Auto".into()),
                ("Notional Auto Factor", "1".into()),
            ]);
        }
        for (k, v) in SHELL_MODIFIERS.iter().zip(s.modifiers.as_array()) {
            r.push((k, number(v)));
        }
        if wall {
            walls.push(r);
        } else {
            r.extend([
                ("Orthotropic?", "No".into()),
                ("One Way Load Distribution?", yes(s.one_way).into()),
            ]);
            slabs.push(r);
        }
    }
    report.count("area sections", m.area_sections.len());
    let deck_ids: HashSet<&Id> = m
        .area_sections
        .iter()
        .filter(|s| s.deck.is_some())
        .map(|s| &s.id)
        .collect();

    // Objects.
    let pos: HashMap<&Id, [f64; 3]> = m.nodes.iter().map(|n| (&n.id, [n.x, n.y, n.z])).collect();
    let mut points = Rows::new();
    for n in &m.nodes {
        points.push(vec![
            ("UniqueName", n.id.0.clone()),
            ("Is Auto Point", "No".into()),
            ("IsSpecial", "No".into()),
            ("X", number(n.x)),
            ("Y", number(n.y)),
            ("Z", number(n.z)),
        ]);
    }
    report.count("joints", m.nodes.len());
    let lim = m.angle_limits();
    let (mut beams, mut braces, mut columns, mut null_lines) =
        (Rows::new(), Rows::new(), Rows::new(), Rows::new());
    let mut frame_sections = Rows::new();
    let mut frame_axes = Rows::new();
    let mut frame_stations = Rows::new();
    let mut frame_offsets = Rows::new();
    for f in &m.frames {
        let row = vec![
            ("Unique Name", f.id.0.clone()),
            ("UniquePtI", f.nodes[0].0.clone()),
            ("UniquePtJ", f.nodes[1].0.clone()),
        ];
        if f.section.0.is_empty() {
            null_lines.push(row);
        } else {
            let (a, b) = (pos[&f.nodes[0]], pos[&f.nodes[1]]);
            match frame_prefix(a, b, lim.column, lim.beam_floor) {
                "C" => columns.push(row),
                "B" => beams.push(row),
                _ => braces.push(row),
            }
            frame_sections.push(vec![
                ("UniqueName", f.id.0.clone()),
                ("Auto Select List", "N.A.".into()),
                ("Section Property", f.section.0.clone()),
            ]);
        }
        // Every frame: the program's default is automatic end offsets, OSAB's none.
        let (option, i, j) = match f.end_offsets {
            Some(EndOffsets::Auto(_)) => ("Auto", 0.0, 0.0),
            Some(EndOffsets::Lengths { i, j }) => ("User", i, j),
            None => ("User", 0.0, 0.0),
        };
        frame_offsets.push(vec![
            ("UniqueName", f.id.0.clone()),
            ("Offset Option", option.into()),
            ("Offset I", number(i)),
            ("Offset J", number(j)),
            ("Rigid Factor", number(f.rigid_zone)),
            ("Self Weight Option", "Auto".into()),
        ]);
        if f.angle != 0.0 {
            frame_axes.push(vec![
                ("UniqueName", f.id.0.clone()),
                ("Angle", number(f.angle)),
            ]);
        }
        // Output stations; none given: the program's default.
        match f.output_stations {
            Some(OutputStations::MaxSpacing(d)) => frame_stations.push(vec![
                ("UniqueName", f.id.0.clone()),
                ("Station Option", "Max Spacing".into()),
                ("Max Spacing", number(d)),
            ]),
            Some(OutputStations::MinNumber(n)) => frame_stations.push(vec![
                ("UniqueName", f.id.0.clone()),
                ("Station Option", "Min Stations".into()),
                ("Min Stations", n.to_string()),
            ]),
            None => {}
        }
    }
    report.count("frames", m.frames.len());
    let (mut floors, mut wall_objects, mut null_areas) = (Rows::new(), Rows::new(), Rows::new());
    let mut area_sections = Rows::new();
    let mut area_axes = Rows::new();
    for a in &m.areas {
        if a.angle != 0.0 {
            area_axes.push(vec![
                ("UniqueName", a.id.0.clone()),
                ("Angle", number(a.angle)),
            ]);
        }
        // Four corners a row; more continue on rows with the same name. The wall table names it `UniqueName`
        // (measured 2026-11-21: with "Unique Name" the program skips the wall), the others "Unique Name".
        let name = if !a.section.0.is_empty() && walled.contains(&a.section) {
            "UniqueName"
        } else {
            "Unique Name"
        };
        let mut rows = Vec::new();
        for chunk in a.nodes.chunks(4) {
            let mut r = vec![(name, a.id.0.clone())];
            for (k, n) in chunk.iter().enumerate() {
                r.push((PT[k], n.0.clone()));
            }
            rows.push(r);
        }
        // An opening is a floor object with no property, of type Opening (the program's own rows, measured
        // 2026-11-22 with checks/safe_opening_text.cs).
        let target = if a.opening {
            &mut floors
        } else if a.section.0.is_empty() {
            &mut null_areas
        } else if walled.contains(&a.section) {
            &mut wall_objects
        } else {
            &mut floors
        };
        for r in rows {
            target.push(r);
        }
        if a.opening {
            area_sections.push(vec![
                ("UniqueName", a.id.0.clone()),
                ("Section Property", "None".into()),
                ("Property Type", "Opening".into()),
            ]);
        } else if !a.section.0.is_empty() {
            let t = if walled.contains(&a.section) {
                "Wall"
            } else if deck_ids.contains(&a.section) {
                "Deck"
            } else {
                "Slab"
            };
            area_sections.push(vec![
                ("UniqueName", a.id.0.clone()),
                ("Section Property", a.section.0.clone()),
                ("Property Type", t.into()),
            ]);
        }
    }
    report.count("areas", m.areas.len());

    // Every floor and wall: its mesh option and edge restraints ("Add Restraints", which the program reads
    // only with the option; missing in OSAB = on for walls, off for floors, by the slope).
    let (mut floor_mesh, mut wall_mesh) = (Rows::new(), Rows::new());
    let limit = lim.beam_floor;
    for a in &m.areas {
        if a.section.0.is_empty() {
            continue;
        }
        let pts: Vec<[f64; 3]> = a.nodes.iter().filter_map(|n| pos.get(n).copied()).collect();
        let edges = a
            .edge_restraints
            .unwrap_or(!super::objects::flat(&pts, limit));
        if walled.contains(&a.section) {
            wall_mesh.push(vec![
                ("UniqueName", a.id.0.clone()),
                ("Mesh Option", "Auto Rectangular".into()),
                ("Add Restraints", yes(edges).into()),
            ]);
        } else {
            let option = if a.mesh.is_some() {
                "No Auto Mesh"
            } else {
                "Default"
            };
            floor_mesh.push(vec![
                ("UniqueName", a.id.0.clone()),
                ("Mesh Option", option.into()),
                ("Add Restraints", yes(edges).into()),
            ]);
        }
    }
    let (mut mesh_floors, mut mesh_walls) = (Rows::new(), Rows::new());
    if let Some(MeshSetting::Auto(s)) = &m.mesh {
        let mut r = vec![(
            "Mesh Option",
            match s.floor {
                FloorMesh::General => "General",
                FloorMesh::Rectangular => "Rectangular",
            }
            .to_string(),
        )];
        // OSAB's floor mesh is localized and merges joints (the import's reading); the program warns of a
        // Rectangular row without the two fields (measured 2026-11-21).
        if s.floor == FloorMesh::Rectangular {
            r.push(("Use Localized Meshing", "Yes".into()));
            r.push(("Merge Joints", "Yes".into()));
        }
        if let Some(v) = s.floor_size {
            r.push(("Maximum Mesh Size", number(v)));
        }
        mesh_floors.push(r);
        if let Some(v) = s.wall_size {
            mesh_walls.push(vec![("Maximum Mesh Size", number(v))]);
        }
    }

    // Springs: point spring properties one per distinct stiffness (`SP1`, ...), with the program's spellings and
    // every field written (its text leaves nothing out).
    let (mut point_props, mut joint_springs) = (Rows::new(), Rows::new());
    let mut named: Vec<([f64; 6], String)> = Vec::new();
    for s in &m.springs {
        let k = s.as_array();
        let name = match named.iter().find(|n| n.0 == k) {
            Some(n) => n.1.clone(),
            None => {
                let name = format!("SP{}", named.len() + 1);
                named.push((k, name.clone()));
                let mut r = vec![("Name", name.clone())];
                for (key, v) in [
                    "Stiffness UX",
                    "Stiffness UY",
                    "Stiffness UZ",
                    "Stiffness RX",
                    "Stiffness RY",
                    "Stiffness RZ",
                ]
                .iter()
                .zip(k)
                {
                    r.push((key, number(v)));
                }
                r.push(("Nonlinearity Specification", "Quick".into()));
                r.push(("Nonlinear Option", "None (Linear)".into()));
                point_props.push(r);
                name
            }
        };
        joint_springs.push(vec![("UniqueName", s.node.0.clone()), ("SpringProp", name)]);
    }
    let mut line_props = Rows::new();
    for p in &m.line_spring_props {
        line_props.push(vec![
            ("Name", p.id.0.clone()),
            ("Stiffness Option", "User".into()),
            ("Vertical Stffness", number(p.u2)),
            ("Rotational Stffness", number(p.r1)),
            ("Nonlinear Option", "None (Linear)".into()),
        ]);
    }
    let mut frame_springs = Rows::new();
    for f in &m.frames {
        if let Some(s) = &f.line_spring {
            frame_springs.push(vec![
                ("UniqueName", f.id.0.clone()),
                ("Spring Property", s.0.clone()),
            ]);
        }
    }
    let mut area_props = Rows::new();
    for p in &m.area_spring_props {
        area_props.push(vec![
            ("Name", p.id.0.clone()),
            ("Stiffness Option", "User".into()),
            ("Stiffnes U1", number(p.u1)),
            ("Stiffnes U2", number(p.u2)),
            ("Stiffnes U3", number(p.u3)),
            ("Nonlinear Option for U3", "None".into()),
        ]);
    }
    let mut area_springs = Rows::new();
    for a in &m.areas {
        if let Some(s) = &a.area_spring {
            area_springs.push(vec![
                ("UniqueName", a.id.0.clone()),
                ("Spring Property", s.0.clone()),
            ]);
        }
    }

    // Insertion points: a frame's cardinal point (`"8 (Top Center)"`, the import reads the number), mirrors,
    // stiffness transform and joint offsets; an area's cardinal point only (the table has no transform).
    const CARDINAL: [&str; 11] = [
        "Bottom Left",
        "Bottom Center",
        "Bottom Right",
        "Middle Left",
        "Middle Center",
        "Middle Right",
        "Top Left",
        "Top Center",
        "Top Right",
        "Centroid",
        "Shear Center",
    ];
    let mut frame_insertion = Rows::new();
    for f in &m.frames {
        let Some(ins) = &f.insertion else {
            continue;
        };
        let k = usize::from(ins.point.clamp(1, 11)) - 1;
        let mut r = vec![
            ("UniqueName", f.id.0.clone()),
            ("Cardinal Point", format!("{} ({})", k + 1, CARDINAL[k])),
            ("Mirror2", yes(ins.mirror2).into()),
            ("Mirror3", yes(ins.mirror3).into()),
            ("No Transform Stiffness", yes(!ins.transform).into()),
            (
                "Offset CSys",
                if ins.global { "Global" } else { "Local" }.into(),
            ),
        ];
        for (key, v) in ["XI", "YI", "ZI"].iter().zip(ins.offset_i) {
            r.push((key, number(v)));
        }
        for (key, v) in ["XJ", "YJ", "ZJ"].iter().zip(ins.offset_j) {
            r.push((key, number(v)));
        }
        frame_insertion.push(r);
    }
    let mut area_insertion = Rows::new();
    for a in &m.areas {
        let Some(ins) = &a.insertion else {
            continue;
        };
        let point = match ins.point {
            AreaCardinal::Top => "Top",
            AreaCardinal::Middle => "Middle",
            AreaCardinal::Bottom => "Bottom",
        };
        area_insertion.push(vec![
            ("UniqueName", a.id.0.clone()),
            ("Cardinal Point", point.into()),
        ]);
    }

    let mut restraints = Rows::new();
    for s in &m.supports {
        let l = fixed(&s.fix).unwrap_or_default();
        let mut r = vec![("UniqueName", s.node.0.clone())];
        for d in DOFS {
            r.push((d, yes(l.contains(&d.to_ascii_lowercase())).into()));
        }
        restraints.push(r);
    }

    // Loads.
    let mut patterns = Rows::new();
    let (mut joint_loads, mut frame_loads, mut area_loads) =
        (Rows::new(), Rows::new(), Rows::new());
    for p in &m.load_patterns {
        let kind = match p.kind {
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
        };
        patterns.push(vec![
            ("Name", p.id.0.clone()),
            ("Is Auto Load", "No".into()),
            ("Type", kind.into()),
            ("Self Weight Multiplier", number(p.self_weight)),
        ]);
        for l in &p.node_loads {
            joint_loads.push(vec![
                ("UniqueName", l.node.0.clone()),
                ("Load Pattern", p.id.0.clone()),
                ("FX", number(l.fx)),
                ("FY", number(l.fy)),
                ("FZ", number(l.fz)),
                ("MX", number(l.mx)),
                ("MY", number(l.my)),
                ("MZ", number(l.mz)),
                ("X Dimension", "0".into()),
                ("Y Dimension", "0".into()),
            ]);
        }
        for l in &p.frame_loads {
            let (frame, dir, wa, wb, from, to) = match l {
                FrameLoad::Uniform {
                    frame,
                    dir,
                    w,
                    from,
                    to,
                } => (frame, *dir, *w, *w, *from, *to),
                FrameLoad::Trapezoidal {
                    frame,
                    dir,
                    w1,
                    w2,
                    from,
                    to,
                } => (frame, *dir, *w1, *w2, *from, *to),
                FrameLoad::Point { .. } => continue,
            };
            let (word, sign) = direction(dir);
            let mut r = vec![
                ("UniqueName", frame.0.clone()),
                ("Load Pattern", p.id.0.clone()),
                ("Load Type", "Force".into()),
                ("Direction", word.into()),
            ];
            match (from, to) {
                (Some(a), Some(b)) => r.extend([
                    ("Distance Type", "Absolute".into()),
                    ("Absolute Distance A", number(a)),
                    ("Absolute Distance B", number(b)),
                ]),
                _ => r.extend([
                    ("Distance Type", "Relative".into()),
                    ("Relative Distance A", "0".into()),
                    ("Relative Distance B", "1".into()),
                ]),
            }
            r.extend([
                ("Force A", number(sign * wa)),
                ("Force B", number(sign * wb)),
            ]);
            frame_loads.push(r);
        }
        for l in &p.area_loads {
            let (word, sign) = direction(l.dir);
            area_loads.push(vec![
                ("UniqueName", l.area.0.clone()),
                ("Load Pattern", p.id.0.clone()),
                ("Direction", word.into()),
                ("Load", number(sign * l.q)),
            ]);
        }
    }
    report.count("patterns", m.load_patterns.len());

    let mut cases = Rows::new();
    let mut nonlinear = Rows::new();
    for c in m.load_cases.iter().filter(|c| c.cracked.is_some()) {
        let k = c.cracked.expect("a cracked case");
        // A short-term cracked case: the program's own fields of one (its text, 2026-11-22).
        let head = [
            ("Name", c.id.0.clone()),
            ("Mass Source", "Previous".to_string()),
            ("Initial Condition", "Unstressed".to_string()),
        ];
        let tail = [
            ("Geometric Nonlinearity", "None".to_string()),
            ("Results Type", "Final State".to_string()),
            ("Cracked Option", "Short Term".to_string()),
            (
                "Convergence Check Type",
                "SRSS of Vertical Displacements".to_string(),
            ),
            ("Displ Tolerance", number(k.tolerance)),
            ("Max Iterations", k.max_iterations.to_string()),
        ];
        let loads: Vec<(String, f64)> = if c.loads.is_empty() {
            vec![(String::new(), 0.0)]
        } else {
            c.loads
                .iter()
                .map(|l| (l.pattern.0.clone(), l.scale))
                .collect()
        };
        for (pattern, scale) in loads {
            let mut r = head.to_vec();
            if !pattern.is_empty() {
                r.extend([
                    ("Load Type", "Load".into()),
                    ("Load Name", pattern),
                    ("Load SF", number(scale)),
                ]);
            }
            r.extend(tail.iter().cloned());
            nonlinear.push(r);
        }
    }
    for c in m.load_cases.iter().filter(|c| c.cracked.is_none()) {
        let head = [
            ("Name", c.id.0.clone()),
            ("Exclude Group", "None".to_string()),
            ("Initial Condition", "Unstressed".to_string()),
        ];
        if c.loads.is_empty() {
            cases.push(head.to_vec());
        }
        for l in &c.loads {
            let mut r = head.to_vec();
            r.extend([
                ("Load Type", "Load".into()),
                ("Load Name", l.pattern.0.clone()),
                ("Load SF", number(l.scale)),
            ]);
            cases.push(r);
        }
    }
    report.count("cases", m.load_cases.len());
    let mut combos = Rows::new();
    for c in &m.load_combinations {
        let kind = match c.kind {
            ComboType::LinearAdd => "Linear Add",
            ComboType::Envelope => "Envelope",
            ComboType::Srss => "SRSS",
        };
        for (k, item) in c.items.iter().enumerate() {
            let target = item.case.as_ref().or(item.combo.as_ref());
            let mut r = vec![("Name", c.id.0.clone())];
            if k == 0 {
                r.extend([("Type", kind.into()), ("Is Auto", "No".into())]);
            }
            r.extend([
                ("Load Name", target.map_or(String::new(), |t| t.0.clone())),
                ("SF", number(item.scale)),
            ]);
            combos.push(r);
        }
        if c.items.is_empty() {
            combos.push(vec![
                ("Name", c.id.0.clone()),
                ("Type", kind.into()),
                ("Is Auto", "No".into()),
            ]);
        }
    }
    report.count("combinations", m.load_combinations.len());

    // The title as the project name (OSAB's choice of the program's project information items).
    let mut project = Rows::new();
    if !m.title.trim().is_empty() {
        project.push(vec![("Project Name", clean(&m.title, &mut report))]);
    }
    let mut control = Rows::new();
    let mut c = vec![
        ("ProgramName", "SAFE".into()),
        ("Version", VERSION.into()),
        ("CurrUnits", units),
    ];
    let crack = cracking_tables(&m, &mut general, &mut mech, &mut report);
    if !crack.is_empty() {
        c.push(("ConcSlbCode", CRACK_CODE.into()));
    }
    control.push(c);

    add(
        "ANALYSIS OPTIONS - AUTOMATIC MESH SETTINGS FOR FLOORS",
        mesh_floors,
    );
    add(
        "ANALYSIS OPTIONS - AUTOMATIC RECTANGULAR MESH OPTIONS FOR WALLS",
        mesh_walls,
    );
    add("AREA ASSIGNMENTS - AREA SPRINGS", area_springs);
    add("AREA ASSIGNMENTS - FLOOR AUTO MESH OPTIONS", floor_mesh);
    add("AREA ASSIGNMENTS - INSERTION POINT", area_insertion);
    add("AREA ASSIGNMENTS - LOCAL AXES", area_axes);
    add("AREA ASSIGNMENTS - SECTION PROPERTIES", area_sections);
    add("AREA ASSIGNMENTS - WALL AUTO MESH OPTIONS", wall_mesh);
    add("AREA LOAD ASSIGNMENTS - UNIFORM", area_loads);
    add("BEAM OBJECT CONNECTIVITY", beams);
    add("BRACE OBJECT CONNECTIVITY", braces);
    add("COLUMN OBJECT CONNECTIVITY", columns);
    add("DECK PROPERTY DEFINITIONS", decks);
    add("FLOOR OBJECT CONNECTIVITY", floors);
    add("FRAME ASSIGNMENTS - END LENGTH OFFSETS", frame_offsets);
    add("FRAME ASSIGNMENTS - INSERTION POINT", frame_insertion);
    add("FRAME ASSIGNMENTS - LINE SPRINGS", frame_springs);
    add("FRAME ASSIGNMENTS - LOCAL AXES", frame_axes);
    add("FRAME ASSIGNMENTS - OUTPUT STATIONS", frame_stations);
    add("FRAME ASSIGNMENTS - SECTION PROPERTIES", frame_sections);
    add("FRAME LOADS ASSIGNMENTS - DISTRIBUTED", frame_loads);
    add(
        "FRAME SECTION PROPERTY DEFINITIONS - CONCRETE CIRCLE",
        circle,
    );
    add(
        "FRAME SECTION PROPERTY DEFINITIONS - CONCRETE RECTANGULAR",
        rect,
    );
    add("FRAME SECTION PROPERTY DEFINITIONS - GENERAL", gen_sections);
    add(
        "FRAME SECTION PROPERTY DEFINITIONS - STEEL I/WIDE FLANGE",
        isec,
    );
    add("JOINT ASSIGNMENTS - RESTRAINTS", restraints);
    add("JOINT ASSIGNMENTS - SPRINGS", joint_springs);
    add("JOINT LOADS ASSIGNMENTS - FORCE", joint_loads);
    add("LOAD CASE DEFINITIONS - LINEAR STATIC", cases);
    add("LOAD COMBINATION DEFINITIONS", combos);
    add("LOAD PATTERN DEFINITIONS", patterns);
    add("MATERIAL PROPERTIES - BASIC MECHANICAL PROPERTIES", mech);
    add("MATERIAL PROPERTIES - CONCRETE DATA", conc);
    add("MATERIAL PROPERTIES - GENERAL", general);
    add("MATERIAL PROPERTIES - STEEL DATA", steel);
    add("NULL AREA OBJECT CONNECTIVITY", null_areas);
    add("NULL LINE OBJECT CONNECTIVITY", null_lines);
    add("POINT OBJECT CONNECTIVITY", points);
    add("PROGRAM CONTROL", control);
    add("PROJECT INFORMATION", project);
    add("SLAB PROPERTY DEFINITIONS", slabs);
    add("SPRING PROPERTY DEFINITIONS - AREA SPRINGS", area_props);
    add("SPRING PROPERTY DEFINITIONS - LINE SPRINGS", line_props);
    add("SPRING PROPERTY DEFINITIONS - POINT SPRINGS", point_props);
    add("WALL OBJECT CONNECTIVITY", wall_objects);
    add("WALL PROPERTY DEFINITIONS - SPECIFIED", walls);
    add("LOAD CASE DEFINITIONS - NONLINEAR STATIC", nonlinear);
    for (name, rows) in crack {
        add(name, rows);
    }
    // The program's order: by table name.
    tables.sort_by_key(|t| t.0);

    let mut file = TableFile {
        end: true,
        ..TableFile::default()
    };
    for (name, rows) in tables {
        let mut t = Table::new(name);
        for r in rows.0 {
            let fields: Vec<(&str, &str)> =
                r.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
            t.rows.push(Row::new(&fields));
        }
        file.tables.push(t);
    }
    (table::write(&file), report)
}

/// A title as one field value: the table text has no way to write a double quote or a line break inside one,
/// so they become a single quote and a space, with a note.
fn clean(s: &str, report: &mut Report) -> String {
    if s.contains(['"', '\n', '\r']) {
        let c = s.replace('"', "'").replace(['\n', '\r'], " ");
        report.note(format!(
            "\"{s}\" written as \"{c}\" (no quotes or line breaks inside a field)"
        ));
        return c;
    }
    s.to_string()
}

/// A deck property's row, as the program writes it (measured, `checks/safe_title_deck.cs`): the fill's
/// `"Slab Material"` and `"Slab Depth"` for a filled or solid slab deck, the `"Deck Material"` and the ribs,
/// shear thickness and unit weight for a filled or unfilled one; then the modifiers. The shear studs are
/// design data (OSAB has none): not written, the program reads a deck without them (measured).
fn deck_row(
    s: &osab_solver::model::AreaSection,
    d: &osab_solver::model::Deck,
) -> Vec<(&'static str, String)> {
    let kind = match d.kind {
        DeckType::Filled => "Filled",
        DeckType::Unfilled => "Unfilled",
        DeckType::Solid => "Solid Slab",
    };
    let mut r = vec![("Name", s.id.0.clone()), ("Deck Type", kind.into())];
    if d.kind != DeckType::Unfilled {
        r.extend([
            ("Slab Material", s.material.0.clone()),
            ("Slab Depth", number(d.slab_depth)),
        ]);
    }
    if d.kind != DeckType::Solid {
        r.extend([
            ("Deck Material", d.steel.0.clone()),
            ("Rib Depth", number(d.rib_depth)),
            ("Rib Width Top", number(d.rib_width_top)),
            ("Rib Width Bottom", number(d.rib_width_bottom)),
            ("Rib Spacing", number(d.rib_spacing)),
            ("Deck Shear Thickness", number(d.shear_thickness)),
            ("Deck Unit Weight", number(d.unit_weight)),
        ]);
    }
    for (k, v) in SHELL_MODIFIERS.iter().zip(s.modifiers.as_array()) {
        r.push((k, number(v)));
    }
    r
}

/// The corner fields of an area row.
const PT: [&str; 4] = ["UniquePt1", "UniquePt2", "UniquePt3", "UniquePt4"];

/// A load's direction word and the sign its value gets: gravity acts down (-Z); the program writes a +Z load as
/// gravity with the value negated, and X and Y as `Global-X`, `Global-Y` (measured 2026-11-21).
fn direction(dir: LoadDir) -> (&'static str, f64) {
    match dir {
        LoadDir::X => ("Global-X", 1.0),
        LoadDir::Y => ("Global-Y", 1.0),
        _ => ("Gravity", -1.0),
    }
}
