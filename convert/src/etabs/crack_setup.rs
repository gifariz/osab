//! The cracked set-up (`ImportOptions::crack_setup`, `osab import --crack-setup`; opt-in): an ETABS text model's
//! cracked cases set up as floors analysed on their own in the slab program, by the rules of the API converter:
//! - slab properties' and floor objects' bending modifiers m11, m22, m12 set to 1 (the cracking works their
//!   stiffness out);
//! - convergence by story, rigid vertical elements, cracking concrete beams (every frame with a section
//!   considered, whatever its own mark), beam torsion factor 0.1;
//! - sections used by beams only: bending modifiers I22, I33 set to 1 and the beam bar covers of the concrete
//!   beam section (`CONCRETESECTION ... TYPE "Beam" COVERTOP COVERBOTTOM`);
//! - designed bars: the slab design combinations (`COMBO ... DESIGN "Slab" COMBOTYPE "Strength"`, else the
//!   concrete frame design ones) that are Linear Add of linear cases, the rebar of the concrete beam sections
//!   (the most used; else the first rebar material) and its fy, the slab preference's tension phi and ignored Pu, the frame
//!   preference's pattern live load factor.
//!
//! Every change is a note of the report, with its count; a plain import changes nothing.

use std::collections::{HashMap, HashSet};

use osab_solver::cracked::{BeamBars, SlabDesign};
use osab_solver::model::AreaPropertyType;
use osab_solver::{Id, Model};

use crate::report::Report;
use crate::text::keyword::{KeywordFile, Token};
use crate::units::{Dim as D, Units};

fn value<'a>(tokens: &'a [Token], key: &str) -> Option<&'a Token> {
    tokens
        .iter()
        .position(|t| t.is_word() && t.as_str() == key)
        .and_then(|i| tokens.get(i + 1))
}

fn records<'a>(
    file: &'a KeywordFile,
    section: &str,
    keyword: &'a str,
) -> impl Iterator<Item = &'a [Token]> {
    file.section(section)
        .into_iter()
        .flat_map(|s| s.records.iter())
        .filter(move |r| r.keyword == keyword)
        .map(|r| r.tokens.as_slice())
}

/// Applies the set-up to an imported model (`units`: the file's).
pub(super) fn apply(m: &mut Model, report: &mut Report, file: &KeywordFile, units: &Units) {
    let note = |report: &mut Report, what: String| report.note(format!("--crack-setup: {what}"));
    if !m.load_cases.iter().any(|c| c.cracked.is_some()) || m.cracking.is_none() {
        note(
            report,
            "the model has no cracked case with its settings: nothing set".into(),
        );
        return;
    }
    // Slab properties' and floor objects' bending modifiers.
    let slabs: HashSet<Id> = m
        .area_sections
        .iter()
        .filter(|s| s.deck.is_none() && s.property_type != Some(AreaPropertyType::Wall))
        .map(|s| s.id.clone())
        .collect();
    let mut n = 0;
    for s in m.area_sections.iter_mut().filter(|s| slabs.contains(&s.id)) {
        let k = &mut s.modifiers;
        if (k.m11, k.m22, k.m12) != (1.0, 1.0, 1.0) {
            (k.m11, k.m22, k.m12) = (1.0, 1.0, 1.0);
            n += 1;
        }
    }
    if n > 0 {
        note(
            report,
            format!("slab properties' bending modifiers m11, m22, m12 set to 1 ({n})"),
        );
    }
    let mut n = 0;
    for a in m.areas.iter_mut().filter(|a| slabs.contains(&a.section)) {
        let k = &mut a.modifiers;
        if (k.m11, k.m22, k.m12) != (1.0, 1.0, 1.0) {
            (k.m11, k.m22, k.m12) = (1.0, 1.0, 1.0);
            n += 1;
        }
    }
    if n > 0 {
        note(
            report,
            format!("floor objects' own bending modifiers m11, m22, m12 set to 1 ({n})"),
        );
    }
    // Frames: beams and the rest by the angle limits.
    let (mut beam_secs, mut other_secs) = (HashSet::new(), HashSet::new());
    for f in m.frames.iter().filter(|f| !f.section.0.is_empty()) {
        if m.is_beam(f) {
            beam_secs.insert(f.section.clone());
        } else {
            other_secs.insert(f.section.clone());
        }
    }
    // Every frame with a section considered (the analysis cracks the concrete beams among them); the beams
    // that were not marked are counted.
    let mut marks = 0;
    for k in 0..m.frames.len() {
        if m.frames[k].section.0.is_empty() {
            continue;
        }
        if m.frames[k].cracking != Some(true) && m.is_beam(&m.frames[k]) {
            marks += 1;
        }
        m.frames[k].cracking = Some(true);
    }
    let c = m.cracking.as_mut().expect("cracking settings");
    c.by_story = true;
    c.rigid_vertical = true;
    c.crack_beams = true;
    m.beam_torsion_factor = Some(0.1);
    note(
        report,
        "convergence by story, rigid vertical elements, cracking concrete beams, beam torsion factor 0.1".into(),
    );
    if marks > 0 {
        note(
            report,
            format!(
                "frames not marked for cracking considered: every concrete beam cracks ({marks})"
            ),
        );
    }
    // Concrete beam sections: covers and the longitudinal bars' material.
    let mut covers: HashMap<String, (f64, f64)> = HashMap::new();
    let mut rebar_of: HashMap<String, String> = HashMap::new();
    for t in records(file, "CONCRETE SECTIONS", "CONCRETESECTION") {
        let Some(name) = t.first().map(|x| x.as_str().to_string()) else {
            continue;
        };
        if value(t, "TYPE").map(Token::as_str) != Some("Beam") {
            continue;
        }
        let len = |k: &str| {
            value(t, k)
                .and_then(Token::number)
                .map(|v| units.to_osab(v, D::Length))
        };
        if let (Some(a), Some(b)) = (len("COVERTOP"), len("COVERBOTTOM")) {
            covers.insert(name.clone(), (a, b));
        }
        if let Some(r) = value(t, "LONGBARMATERIAL") {
            rebar_of.insert(name, r.as_str().to_string());
        }
    }
    let (mut bars, mut bent, mut kept) = (0, 0, Vec::new());
    for s in m.sections.iter_mut().filter(|s| beam_secs.contains(&s.id)) {
        if let Some(&(top, bottom)) = covers.get(&s.id.0) {
            s.beam_bars = Some(BeamBars {
                cover_top: top,
                cover_bottom: bottom,
                top: 0.0,
                bottom: 0.0,
            });
            bars += 1;
        }
        let k = &mut s.modifiers;
        if (k.I22, k.I33) != (1.0, 1.0) {
            if other_secs.contains(&s.id) {
                kept.push(s.id.0.clone());
            } else {
                (k.I22, k.I33) = (1.0, 1.0);
                bent += 1;
            }
        }
    }
    if bars > 0 {
        note(
            report,
            format!("beam sections' bar covers from their concrete beam sections ({bars})"),
        );
    }
    if bent > 0 {
        note(
            report,
            format!("beam sections' bending modifiers I22, I33 set to 1 ({bent})"),
        );
    }
    if !kept.is_empty() {
        note(
            report,
            format!(
                "sections used by beams and columns, bending modifiers kept: {}",
                kept.join(", ")
            ),
        );
    }
    designed(m, report, file, &rebar_of);
}

/// The designed bars of the set-up (see the module notes).
fn designed(
    m: &mut Model,
    report: &mut Report,
    file: &KeywordFile,
    rebar_of: &HashMap<String, String>,
) {
    let note = |report: &mut Report, what: String| report.note(format!("--crack-setup: {what}"));
    let design = |kind: &str| -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for t in records(file, "LOAD COMBINATIONS", "COMBO") {
            if value(t, "DESIGN").map(Token::as_str) == Some(kind)
                && value(t, "COMBOTYPE").map(Token::as_str) == Some("Strength")
            {
                let name = t
                    .first()
                    .map(|x| x.as_str().to_string())
                    .unwrap_or_default();
                if !out.contains(&name) {
                    out.push(name);
                }
            }
        }
        out
    };
    let mut names = design("Slab");
    if names.is_empty() {
        names = design("Concrete");
    }
    let cases: HashMap<&str, bool> = m
        .load_cases
        .iter()
        .map(|c| (c.id.0.as_str(), c.cracked.is_none()))
        .collect();
    let combos: HashMap<&str, &osab_solver::model::LoadCombination> = m
        .load_combinations
        .iter()
        .map(|c| (c.id.0.as_str(), c))
        .collect();
    fn linear(
        i: &str,
        depth: usize,
        cases: &HashMap<&str, bool>,
        combos: &HashMap<&str, &osab_solver::model::LoadCombination>,
    ) -> bool {
        if depth > 20 {
            return false;
        }
        if let Some(&l) = cases.get(i) {
            return l;
        }
        combos.get(i).is_some_and(|c| {
            c.kind == osab_solver::model::ComboType::LinearAdd
                && c.items.iter().all(|it| {
                    it.case
                        .as_ref()
                        .or(it.combo.as_ref())
                        .is_some_and(|x| linear(&x.0, depth + 1, cases, combos))
                })
        })
    }
    let (usable, left): (Vec<String>, Vec<String>) = names
        .into_iter()
        .partition(|n| linear(n, 0, &cases, &combos));
    if !left.is_empty() {
        note(
            report,
            format!(
                "design combinations left out (not Linear Add of linear cases): {}",
                left.join(", ")
            ),
        );
    }
    if usable.is_empty() {
        note(
            report,
            "no design combination OSAB can design with: no designed bars".into(),
        );
        return;
    }
    // The rebar: the concrete beam sections' longitudinal bars (the most used), else the first rebar material.
    let rebars: Vec<String> = records(file, "MATERIAL PROPERTIES", "MATERIAL")
        .filter(|t| value(t, "TYPE").map(Token::as_str) == Some("Rebar"))
        .filter_map(|t| t.first().map(|x| x.as_str().to_string()))
        .collect();
    let mut picks: Vec<&String> = rebar_of.values().filter(|r| rebars.contains(r)).collect();
    picks.sort();
    let mat = picks
        .iter()
        .max_by_key(|r| picks.iter().filter(|x| x == r).count())
        .map(|r| (*r).clone())
        .or_else(|| rebars.first().cloned());
    let Some((mat, fy)) = mat.and_then(|r| {
        m.materials
            .iter()
            .find(|x| x.id.0 == r)
            .and_then(|x| x.fy)
            .map(|fy| (r, fy))
    }) else {
        note(
            report,
            "no rebar material with a yield strength: no designed bars".into(),
        );
        return;
    };
    let pref: Vec<Token> = records(
        file,
        "CONCRETE SLAB DESIGN PREFERENCES",
        "CONCRETESLABPREFERENCE",
    )
    .flatten()
    .cloned()
    .collect();
    let phi = pref
        .iter()
        .position(|t| t.is_word() && t.as_str().starts_with("PHITEN"))
        .and_then(|i| pref.get(i + 1))
        .and_then(Token::number)
        .unwrap_or(0.9);
    let ignore = value(&pref, "IGNOREBENEFICIALPUINSLABDESIGN").map(Token::as_str) == Some("YES");
    let frame: Vec<Token> = records(file, "CONCRETE DESIGN PREFERENCES", "CONCRETEPREFERENCE")
        .flatten()
        .cloned()
        .collect();
    let pattern = value(&frame, "PATTERNLLF")
        .and_then(Token::number)
        .unwrap_or(0.75);
    let n = usable.len();
    m.cracking.as_mut().expect("cracking settings").designed = Some(SlabDesign {
        combos: usable.into_iter().map(Id).collect(),
        fy,
        phi,
        ignore_beneficial_axial: ignore,
        pattern_live_factor: pattern,
    });
    note(
        report,
        format!("designed bars from {n} design combinations, rebar {mat}"),
    );
}
