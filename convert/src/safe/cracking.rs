//! Cracked floors from the SAFE text: the cracking analysis options (the bars of cracked cases), bar sizes and the
//! covers, bar size and inner layer of the concrete slab design preferences (the code the file names).
//! The settings are made only when the file has a short-term cracked case. Unsupported settings are reported.

use std::collections::HashMap;

use osab_solver::cracked::{Bars, InnerLayer};

use super::import::Ctx;
use crate::core::cracking::{linear_cases, Reinforcement, SlabPreferences};
use crate::rules::RowReader;
use crate::text::table::TableFile;
use crate::units::Dim as D;

#[derive(Default)]
struct QuickBars {
    /// The bar size's name; `None` when not given.
    size: Option<String>,
    /// The bar spacing: `None` when not given; `Some(Err(text))` when given but not a number (its text, already
    /// reported with the unknown values); `Some(Ok(spacing))` the value in OSAB units.
    spacing: Option<Result<f64, String>>,
}

impl QuickBars {
    fn resolve(
        &self,
        face: &str,
        line: usize,
        sizes: &HashMap<String, (f64, f64)>,
        problems: &mut Vec<String>,
    ) -> Option<Bars> {
        let bar = self.size.as_ref().and_then(|s| sizes.get(s));
        if bar.is_none() {
            problems.push(match &self.size {
                Some(s) => format!("the {face} bars {s} (a size the file does not define)"),
                None => format!("the {face} bar size is missing"),
            });
        }
        let problem = match &self.spacing {
            Some(Ok(spacing)) if *spacing > 0.0 => {
                return bar.map(|&(_, bar_area)| Bars {
                    bar_area,
                    spacing: *spacing,
                });
            }
            Some(Ok(_)) => "must be greater than zero".to_string(),
            Some(Err(value)) => {
                format!("is not a number (line {line}, found {value:?}; listed with the unknown values)")
            }
            None => "is missing".to_string(),
        };
        problems.push(format!("the {face} bar spacing {problem}"));
        None
    }
}

#[derive(Default)]
pub(super) struct Raw {
    /// Bar sizes by name: diameter and area (OSAB units).
    pub bars: HashMap<String, (f64, f64)>,
    /// The cracking analysis options: reinforcement source, Quick bars (size, spacing), the least ratio.
    pub source: Option<String>,
    top: QuickBars,
    bottom: QuickBars,
    options_line: usize,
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
    let mut bars = |size_field: &str, spacing_field: &str| QuickBars {
        size: row
            .take(size_field)
            .filter(|s| !s.trim().is_empty())
            .map(String::from),
        // A spacing that is not a number is an unknown value, like any other field; the Quick bars then name it.
        spacing: row.try_take_number(spacing_field, units).map(|value| {
            value.map_err(|text| {
                report.unknown(
                    row.row.line,
                    "value",
                    "ANALYSIS OPTIONS - CRACKING ANALYSIS OPTIONS",
                    "",
                    spacing_field,
                    text,
                    "not a number: left out",
                );
                text.to_owned()
            })
        }),
    };
    let top = bars("Top Bar Size", "Top Bar Spacing");
    let bottom = bars("Bottom Bar Size", "Bottom Bar Spacing");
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
    raw.options_line = row.row.line;
    raw.min_ratio = min_ratio;
}

/// The cracking settings, when the model has a short-term cracked case: the least ratio and the Quick bars of
/// the options, the covers, bar size and inner layer of the design preferences of the file's slab design code.
/// Settings it cannot make (no preferences, a bar size the file does not define) leave the cracked cases as the
/// linear sums of their loads, reported.
pub(super) fn finish(ctx: &mut Ctx, file: &TableFile) {
    let raw = std::mem::take(&mut ctx.cracking);
    if !ctx.model.load_cases.iter().any(|c| c.cracked.is_some()) {
        return;
    }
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
    let preferences = SlabPreferences {
        cover_top,
        cover_bottom,
        diameter,
        inner,
    };
    let mut problems: Vec<_> = preferences
        .missing()
        .map(|what| {
            format!(
                "{what} of the concrete design preferences{}",
                code.as_ref().map(|c| format!(" ({c})")).unwrap_or_default()
            )
        })
        .collect();
    let (top, bottom) = if raw.source.as_deref() == Some("Quick") {
        (
            raw.top
                .resolve("top", raw.options_line, &raw.bars, &mut problems),
            raw.bottom
                .resolve("bottom", raw.options_line, &raw.bars, &mut problems),
        )
    } else {
        (None, None)
    };
    if !problems.is_empty() {
        linear_cases(
            &mut ctx.model,
            &mut ctx.report,
            "safe.cracking.settings",
            &format!(
                "short-term cracked cases without their bars: {}",
                problems.join(", ")
            ),
        );
        return;
    }
    if raw.source.as_deref() == Some("User and Designed") {
        ctx.report.note(
            "cracking analysis options, reinforcement source User and Designed: the least tension ratio only \
             (the designed bars of the program that wrote the file come with the cracked set-up)",
        );
    }
    let reinforcement = Reinforcement {
        min_tension_ratio: raw.min_ratio.unwrap_or(0.0018),
        top,
        bottom,
    };
    // Every floor and concrete beam is considered in cracked cases (the file's floor cracking assignments are
    // not used by its own cracked cases): each says so (file format 4).
    if let Some(cracking) = preferences.build(&mut ctx.report, true, Some(reinforcement)) {
        ctx.model.cracking = Some(cracking);
        for a in ctx.model.areas.iter_mut().filter(|a| !a.opening) {
            a.cracking = Some(true);
        }
        for f in ctx
            .model
            .frames
            .iter_mut()
            .filter(|f| !f.section.0.is_empty())
        {
            f.cracking = Some(true);
        }
    }
}
