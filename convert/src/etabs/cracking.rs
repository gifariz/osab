//! Cracked floors from the ETABS text: a nonlinear static case's cracked option (`FLOORCRACKTYPE`), the frames and
//! floors marked `CONSIDERFLOORCRACKING "Yes"`, and the covers, bar size and inner layer of the concrete slab design
//! preference (`CONCRETESLABPREFERENCE`, the bar size by `REBARDEFINITION`). The text has no cracking options: the
//! program's defaults hold (the least ratio 0.0018 and no given bars; measured 2026-11-22: options set through the
//! program are not in its text and come back as the defaults).

use std::collections::HashMap;

use osab_solver::cracked::{CrackedCase, Cracking, InnerLayer};

use super::import::Ctx;
use crate::rules::Rec;
use crate::text::keyword::{KeywordFile, Token};
use crate::units::Dim as D;

#[derive(Default)]
pub(super) struct Raw {
    /// Frames and areas (by index) with `CONSIDERFLOORCRACKING`: yes or no.
    pub frames: HashMap<usize, bool>,
    pub areas: HashMap<usize, bool>,
}

/// `CONSIDERFLOORCRACKING` on a frame's (`area` false) or an area's assignment.
pub(super) fn flag(ctx: &mut Ctx, rec: &mut Rec, i: usize, area: bool) {
    if let Some(v) = rec.choose("CONSIDERFLOORCRACKING", &mut ctx.report) {
        let map = if area {
            &mut ctx.cracking.areas
        } else {
            &mut ctx.cracking.frames
        };
        map.insert(i, v == "Yes");
    }
}

/// A nonlinear static case's cracked option, tolerance and most analyses.
pub(super) fn case(ctx: &mut Ctx, rec: &mut Rec, ci: usize) {
    if !rec.has("FLOORCRACKTYPE") {
        return;
    }
    let (units, report) = (&ctx.units, &mut ctx.report);
    let short = rec.choose("FLOORCRACKTYPE", report) == Some("Short Term");
    rec.choose("CONVCHECKTYPE", report);
    let tol = rec.take_number("FLOORCRACKRELDISPLTOL", units, report);
    let most = rec.take_number("FLOORCRACKMAXITER", units, report);
    ctx.model.load_cases[ci].cracked = short.then(|| CrackedCase {
        tolerance: tol.unwrap_or(0.005),
        max_iterations: most.map_or(30, |n| n.max(1.0) as usize),
        by_story: false,
        strict: false,
        stay_cracked: false,
    });
}

/// The value after `key` in a record's tokens.
fn value<'a>(tokens: &'a [Token], key: &str) -> Option<&'a Token> {
    tokens
        .iter()
        .position(|t| t.is_word() && t.as_str() == key)
        .and_then(|i| tokens.get(i + 1))
}

/// Only floors and frames marked `"Yes"` participate in cracking. Short-term cases with no marked objects
/// or missing bar settings are imported as linear sums of their loads and reported.
pub(super) fn finish(ctx: &mut Ctx, file: &KeywordFile) {
    if !ctx.model.load_cases.iter().any(|c| c.cracked.is_some()) {
        return;
    }
    let raw = std::mem::take(&mut ctx.cracking);
    let beams = raw.frames.values().any(|&marked| marked);
    for (i, area) in ctx.model.areas.iter_mut().enumerate() {
        if raw.areas.get(&i) != Some(&true) {
            area.cracking = Some(false);
        }
    }
    if !beams && !raw.areas.values().any(|&marked| marked) {
        for case in &mut ctx.model.load_cases {
            if case.cracked.take().is_some() {
                ctx.report.drop(
                    "etabs.cracking.unmarked",
                    "short-term cracked case without any marked floor or frame",
                    "the case is the linear sum of its loads",
                    Some(&case.id.0),
                );
            }
        }
        return;
    }

    let records = |section: &str, keyword: &str| -> Vec<Vec<Token>> {
        file.section(section)
            .map(|s| {
                s.records
                    .iter()
                    .filter(|r| r.keyword == keyword)
                    .map(|r| r.tokens.clone())
                    .collect()
            })
            .unwrap_or_default()
    };
    let units = &ctx.units;
    let bars: HashMap<String, f64> = records("REBAR DEFINITIONS", "REBARDEFINITION")
        .iter()
        .filter_map(|t| {
            let name = t.first()?.as_str().to_string();
            let d = value(t, "DIA")?.number()?;
            Some((name, units.to_osab(d, D::Length)))
        })
        .collect();
    let pref: Vec<Token> = records("CONCRETE SLAB DESIGN PREFERENCES", "CONCRETESLABPREFERENCE")
        .into_iter()
        .flatten()
        .collect();
    let length = |key: &str| {
        value(&pref, key)
            .and_then(Token::number)
            .map(|v| units.to_osab(v, D::Length))
    };
    let (cover_top, cover_bottom) = (length("COVERTOP"), length("COVERBOT"));
    let size = value(&pref, "BARSIZE").map(|t| t.as_str().to_string());
    let diameter = size.as_ref().and_then(|s| bars.get(s)).copied();
    let inner = match value(&pref, "INNERLAYER").map(Token::as_str) {
        Some("A") => InnerLayer::One,
        _ => InnerLayer::Two,
    };
    let missing: Vec<&str> = [
        ("the top cover", cover_top),
        ("the bottom cover", cover_bottom),
        ("the bar size", diameter),
    ]
    .into_iter()
    .filter_map(|(w, v)| v.is_none().then_some(w))
    .collect();
    if !missing.is_empty() {
        let cases: Vec<String> = ctx
            .model
            .load_cases
            .iter_mut()
            .filter_map(|c| c.cracked.take().map(|_| c.id.0.clone()))
            .collect();
        for c in &cases {
            ctx.report.drop(
                "etabs.cracking.settings",
                &format!(
                    "short-term cracked cases without their bars: {} of the concrete slab design preference",
                    missing.join(", ")
                ),
                "the case is the linear sum of its loads",
                Some(c),
            );
        }
        return;
    }
    let settings = serde_json::json!({
        "cover_top": cover_top,
        "cover_bottom": cover_bottom,
        "bar_diameter": diameter,
    });
    let Ok(mut c) = serde_json::from_value::<Cracking>(settings) else {
        ctx.report
            .internal
            .push("the cracking settings could not be made".into());
        return;
    };
    c.inner = inner;
    c.crack_beams = beams;
    if beams {
        for (k, f) in ctx.model.frames.iter_mut().enumerate() {
            if raw.frames.get(&k) != Some(&true) && !f.section.0.is_empty() {
                f.cracking = Some(false);
            }
        }
    }
    ctx.model.cracking = Some(c);
}
