//! Cracked floors from the SAFE text: the cracking analysis options (the bars of cracked cases), bar sizes and the
//! covers, bar size and inner layer of the concrete slab design preferences (the code the file names).
//! The settings are made only when the file has a short-term cracked case. Unsupported settings are reported.

use std::collections::HashMap;

use osab_solver::cracked::{Bars, Cracking, InnerLayer};

use super::import::Ctx;
use crate::rules::RowReader;
use crate::text::table::TableFile;
use crate::units::Dim as D;

#[derive(Default)]
pub(super) struct Raw {
    /// Bar sizes by name: diameter and area (OSAB units).
    pub bars: HashMap<String, (f64, f64)>,
    /// The cracking analysis options: reinforcement source, Quick bars (size, spacing), the least ratio.
    pub source: Option<String>,
    pub top: Option<(String, f64)>,
    pub bottom: Option<(String, f64)>,
    pub min_ratio: Option<f64>,
}

/// `REINFORCING BAR SIZES`.
pub(super) fn bar_size(ctx: &mut Ctx, row: &mut RowReader) {
    let name = row.take("Name").unwrap_or("").to_string();
    let d = row.take_number("Diameter", &ctx.units, &mut ctx.report);
    let a = row.take_number("Area", &ctx.units, &mut ctx.report);
    if let (Some(d), Some(a)) = (d, a) {
        ctx.cracking.bars.insert(name, (d, a));
    }
}

/// `ANALYSIS OPTIONS - CRACKING ANALYSIS OPTIONS`.
pub(super) fn options(ctx: &mut Ctx, row: &mut RowReader) {
    let (units, report) = (&ctx.units, &mut ctx.report);
    let source = row.choose("Reinforcement Source", report).map(String::from);
    let bars = |row: &mut RowReader, report: &mut crate::Report, size: &str, spacing: &str| {
        let s = row.take(size).map(String::from);
        let d = row.take_number(spacing, units, report);
        s.zip(d)
    };
    let top = bars(row, report, "Top Bar Size", "Top Bar Spacing");
    let bottom = bars(row, report, "Bottom Bar Size", "Bottom Bar Spacing");
    let min_ratio = row.take_number("Minimum Tension Ratio", units, report);
    if let Some(c) = row
        .take_number("Minimum Compression Ratio", units, report)
        .filter(|c| *c != 0.0)
    {
        report.drop(
            "safe.cracking-options.compression",
            &format!("a least compression bar ratio {c}"),
            "OSAB counts no compression bars from a least ratio",
            None,
        );
    }
    let raw = &mut ctx.cracking;
    raw.source = source;
    raw.top = top;
    raw.bottom = bottom;
    raw.min_ratio = min_ratio;
}

/// The cracking settings, when the model has a short-term cracked case: the least ratio and the Quick bars of
/// the options, the covers, bar size and inner layer of the design preferences of the file's slab design code.
/// Settings it cannot make (no preferences, a bar size the file does not define) leave the cracked cases as the
/// linear sums of their loads, reported.
pub(super) fn finish(ctx: &mut Ctx, file: &TableFile) {
    if !ctx.model.load_cases.iter().any(|c| c.cracked.is_some()) {
        return;
    }
    let raw = std::mem::take(&mut ctx.cracking);
    let mut missing: Vec<String> = Vec::new();
    let code = file
        .table("PROGRAM CONTROL")
        .and_then(|t| t.rows.first())
        .and_then(|r| r.get("ConcSlbCode"))
        .map(String::from);
    let pref = code.as_ref().and_then(|c| {
        file.table(&format!(
            "CONCRETE DESIGN PREFERENCES - {}",
            c.to_uppercase()
        ))
        .and_then(|t| t.rows.first())
    });
    let number = |key: &str, dim: D| -> Option<f64> {
        pref.and_then(|r| r.get(key))
            .and_then(|v| v.parse::<f64>().ok())
            .map(|v| ctx.units.to_osab(v, dim))
    };
    let (cover_top, cover_bottom) = (number("CoverTop", D::Length), number("CoverBot", D::Length));
    let size = pref.and_then(|r| r.get("BarSize")).map(String::from);
    let diameter = size.as_ref().and_then(|s| raw.bars.get(s)).map(|b| b.0);
    let inner = match pref.and_then(|r| r.get("InnerLayer")) {
        Some("Layer A") => InnerLayer::One,
        _ => InnerLayer::Two,
    };
    for (what, v) in [
        ("the top cover", cover_top),
        ("the bottom cover", cover_bottom),
        ("the bar size", diameter),
    ] {
        if v.is_none() {
            missing.push(format!(
                "{what} of the concrete design preferences{}",
                code.as_ref().map(|c| format!(" ({c})")).unwrap_or_default()
            ));
        }
    }
    let mut quick = |b: &Option<(String, f64)>, face: &str| -> Option<Bars> {
        let (s, spacing) = b.as_ref()?;
        match raw.bars.get(s) {
            Some(&(_, area)) if *spacing > 0.0 => Some(Bars {
                bar_area: area,
                spacing: *spacing,
            }),
            _ => {
                missing.push(format!(
                    "the {face} bars {s} (a size the file does not define)"
                ));
                None
            }
        }
    };
    let (top, bottom) = if raw.source.as_deref() == Some("Quick") {
        (quick(&raw.top, "top"), quick(&raw.bottom, "bottom"))
    } else {
        (None, None)
    };
    if !missing.is_empty() {
        let cases: Vec<String> = ctx
            .model
            .load_cases
            .iter_mut()
            .filter_map(|c| c.cracked.take().map(|_| c.id.0.clone()))
            .collect();
        for c in &cases {
            ctx.report.drop(
                "safe.cracking.settings",
                &format!(
                    "short-term cracked cases without their bars: {}",
                    missing.join(", ")
                ),
                "the case is the linear sum of its loads",
                Some(c),
            );
        }
        return;
    }
    if raw.source.as_deref() == Some("User and Designed") {
        ctx.report.note(
            "cracking analysis options, reinforcement source User and Designed: the least tension ratio only \
             (the designed bars of the program that wrote the file come with the cracked set-up)",
        );
    }
    let settings = serde_json::json!({
        "min_tension_ratio": raw.min_ratio.unwrap_or(0.0018),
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
    // Concrete beams are considered in cracked cases.
    c.crack_beams = true;
    c.top = top;
    c.bottom = bottom;
    ctx.model.cracking = Some(c);
}
