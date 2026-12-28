//! Static load cases and combinations. Settings repeat across the rows of a case. Cases with unsupported
//! geometry or excluded groups and their dependent combinations are reported and left out.

use std::collections::{HashMap, HashSet};

use osab_solver::cracked::CrackedCase;
use osab_solver::model::{
    ComboItem, ComboType, Geometry, LoadCase, LoadCombination, NonlinearCase, PatternLoad,
};
use osab_solver::Id;

use super::import::Ctx;
use crate::core::cases::{order_static_cases, p_delta_geometry};
use crate::rules::RowReader;
use crate::text::table::TableFile;

pub(super) struct RawCombo {
    pub name: String,
    pub kind: Option<ComboType>,
    /// Left out: its type is not converted.
    pub left: bool,
    /// (the case or combination named, scale).
    pub items: Vec<(String, f64)>,
}

#[derive(Default)]
pub(super) struct Cases {
    /// Cases left out (their type or start is not converted): their further rows are taken whole.
    pub left: HashSet<String>,
    pub index: HashMap<String, usize>,
    cracked_names: HashSet<String>,
    pub combos: Vec<RawCombo>,
    pub combo_index: HashMap<String, usize>,
}

impl Cases {
    pub(super) fn new(file: &TableFile) -> Self {
        let cracked_names = file
            .tables
            .iter()
            .filter(|t| {
                t.name
                    .eq_ignore_ascii_case("LOAD CASE DEFINITIONS - NONLINEAR STATIC")
            })
            .flat_map(|t| &t.rows)
            .filter(|r| matches!(r.get("Cracked Option"), Some("Short Term" | "Long Term")))
            .filter_map(|r| r.get("Name").map(str::to_string))
            .collect();
        Self {
            cracked_names,
            ..Self::default()
        }
    }
}

/// `LOAD CASE DEFINITIONS - LINEAR STATIC`.
pub(super) fn case(ctx: &mut Ctx, row: &mut RowReader) {
    let name = row.take("Name").unwrap_or("").to_string();
    row.object = Some(name.clone());
    if ctx.cases.left.contains(&name) {
        row.take_all();
        return;
    }
    let ci = match ctx.cases.index.get(&name) {
        Some(&ci) => {
            // Its further rows repeat the case's settings.
            row.take("Initial Condition");
            row.take("Nonlinear Case");
            row.take("Exclude Group");
            ci
        }
        None => {
            let mut start = initial(row, &mut ctx.report);
            if start
                .as_ref()
                .is_ok_and(|id| id.as_ref().is_some_and(|id| id.0 == "None"))
            {
                let (rule, effect) = super::rules::LINEAR_CASE_CRACKED_INITIAL;
                ctx.report.drop(
                    rule,
                    "Initial Condition \"Nonlinear Case\"",
                    effect,
                    Some(&name),
                );
                start = Err(());
            }
            let group = row.take("Exclude Group").unwrap_or("None");
            if group != "None" {
                ctx.report.drop(
                    "safe.case.exclude-group",
                    &format!("cases that exclude a group ({group})"),
                    "the case is left out",
                    Some(&name),
                );
            }
            let Ok(stiffness_from) = start else {
                ctx.cases.left.insert(name);
                row.take_all();
                return;
            };
            if group != "None" {
                ctx.cases.left.insert(name);
                row.take_all();
                return;
            }
            ctx.cases
                .index
                .insert(name.clone(), ctx.model.load_cases.len());
            ctx.model.load_cases.push(LoadCase {
                id: Id(name.clone()),
                stiffness_from,
                ..Default::default()
            });
            ctx.model.load_cases.len() - 1
        }
    };
    let load = row
        .has("Load Type")
        .then(|| row.choose("Load Type", &mut ctx.report));
    let pattern = row.take("Load Name").unwrap_or("").to_string();
    let scale = row
        .take_number("Load SF", &ctx.units, &mut ctx.report)
        .unwrap_or(1.0);
    match load {
        // An acceleration load (reported by its value rule) or a load type not known.
        Some(None) => {}
        _ if pattern.is_empty() => {}
        _ if ctx.patterns.contains_key(&pattern) => {
            ctx.model.load_cases[ci].loads.push(PatternLoad {
                pattern: Id(pattern),
                scale,
            })
        }
        _ => ctx.missing(row, "Load Name", &pattern, "load pattern"),
    }
}

fn initial(row: &mut RowReader, report: &mut crate::Report) -> Result<Option<Id>, ()> {
    let has_initial = row.has("Initial Condition");
    let init = row.choose("Initial Condition", report);
    let named = row.take("Nonlinear Case");
    match (has_initial, init) {
        (_, Some("Nonlinear Case")) => Ok(Some(Id(named.unwrap_or("").to_string()))),
        // There is no model-wide stiffness preset in these tables. For a linear case, an unstressed
        // start is the model stiffness. For a nonlinear case, it starts from zero.
        (false, _) | (_, Some("Unstressed")) => Ok(None),
        _ => Err(()),
    }
}

/// `LOAD CASE DEFINITIONS - NONLINEAR STATIC`: one row per load, the case's settings on each.
pub(super) fn nonlinear(ctx: &mut Ctx, row: &mut RowReader) {
    let name = row.take("Name").unwrap_or("").to_string();
    row.object = Some(name.clone());
    if ctx.cases.left.contains(&name) {
        row.take_all();
        return;
    }
    let ci = match ctx.cases.index.get(&name) {
        Some(&ci) => {
            // Its further rows repeat the case's settings.
            for k in [
                "Initial Condition",
                "Nonlinear Case",
                "Geometric Nonlinearity",
                "Cracked Option",
                "Convergence Check Type",
                "Displ Tolerance",
                "Max Iterations",
            ] {
                row.take(k);
            }
            ci
        }
        None => {
            let report = &mut ctx.report;
            let start = initial(row, report);
            let has_geometry = row.has("Geometric Nonlinearity");
            let geometry = row.choose("Geometric Nonlinearity", report);
            let Ok(continue_from) = start else {
                ctx.cases.left.insert(name);
                row.take_all();
                return;
            };
            if has_geometry && geometry.is_none() {
                ctx.cases.left.insert(name);
                row.take_all();
                return;
            }
            let has_cracked_option = row.has("Cracked Option");
            let crack_type = row.choose("Cracked Option", report);
            let short = crack_type == Some("Short Term");
            let general = !has_cracked_option || crack_type == Some("None");
            if !general && continue_from.is_some() {
                let (rule, effect) = super::rules::CRACKED_CASE_INITIAL;
                report.drop(
                    rule,
                    "Initial Condition \"Nonlinear Case\"",
                    effect,
                    Some(&name),
                );
                ctx.cases.left.insert(name);
                row.take_all();
                return;
            }
            let geometry = match geometry {
                Some(value @ ("P-Delta" | "P-Delta plus Large Displacements")) => p_delta_geometry(
                    report,
                    &name,
                    value == "P-Delta plus Large Displacements",
                    general,
                    true,
                ),
                _ => Geometry::None,
            };
            if general {
                crate::core::cases::nonlinear_settings(
                    report,
                    &name,
                    [
                        ("Max Total Steps", row.row.get("Max Total Steps"), 200.0),
                        ("Max Null Steps", row.row.get("Max Null Steps"), 50.0),
                        ("Max CS Iterations", row.row.get("Max CS Iterations"), 10.0),
                        ("Max NR Iterations", row.row.get("Max NR Iterations"), 40.0),
                        (
                            "Iteration Tolerance",
                            row.row.get("Iteration Tolerance"),
                            1e-4,
                        ),
                    ],
                    None,
                );
            }
            row.choose("Convergence Check Type", report);
            let tol = row.take_number("Displ Tolerance", &ctx.units, report);
            let most = row.take_number("Max Iterations", &ctx.units, report);
            let cracked = short.then(|| CrackedCase {
                tolerance: tol.unwrap_or(0.005),
                max_iterations: most.map_or(30, |n| n.max(1.0) as usize),
                by_story: false,
                strict: false,
                stay_cracked: false,
            });
            ctx.cases
                .index
                .insert(name.clone(), ctx.model.load_cases.len());
            ctx.model.load_cases.push(LoadCase {
                id: Id(name.clone()),
                cracked,
                nonlinear: general.then_some(NonlinearCase {
                    continue_from,
                    geometry,
                    ..Default::default()
                }),
                ..Default::default()
            });
            ctx.model.load_cases.len() - 1
        }
    };
    row.cracked_controls = ctx.cases.cracked_names.contains(&name);
    let load = row
        .has("Load Type")
        .then(|| row.choose("Load Type", &mut ctx.report));
    let pattern = row.take("Load Name").unwrap_or("").to_string();
    let scale = row
        .take_number("Load SF", &ctx.units, &mut ctx.report)
        .unwrap_or(1.0);
    match load {
        // An acceleration load (reported by its value rule) or a load type not known.
        Some(None) => {}
        _ if pattern.is_empty() => {}
        _ if ctx.patterns.contains_key(&pattern) => {
            ctx.model.load_cases[ci].loads.push(PatternLoad {
                pattern: Id(pattern),
                scale,
            })
        }
        _ => ctx.missing(row, "Load Name", &pattern, "load pattern"),
    }
}

/// `LOAD COMBINATION DEFINITIONS`.
pub(super) fn combo(ctx: &mut Ctx, row: &mut RowReader) {
    let name = row.take("Name").unwrap_or("").to_string();
    row.object = Some(name.clone());
    let i = match ctx.cases.combo_index.get(&name) {
        Some(&i) => i,
        None => {
            ctx.cases
                .combo_index
                .insert(name.clone(), ctx.cases.combos.len());
            ctx.cases.combos.push(RawCombo {
                name: name.clone(),
                kind: None,
                left: false,
                items: Vec::new(),
            });
            ctx.cases.combos.len() - 1
        }
    };
    if row.has("Type") {
        match row.choose("Type", &mut ctx.report) {
            Some("Linear Add") => ctx.cases.combos[i].kind = Some(ComboType::LinearAdd),
            Some("Envelope") => ctx.cases.combos[i].kind = Some(ComboType::Envelope),
            Some("SRSS") => ctx.cases.combos[i].kind = Some(ComboType::Srss),
            _ => ctx.cases.combos[i].left = true,
        }
    }
    if let Some(target) = row.take("Load Name") {
        let scale = row
            .take_number("SF", &ctx.units, &mut ctx.report)
            .unwrap_or(1.0);
        ctx.cases.combos[i].items.push((target.to_string(), scale));
    }
}

/// Combinations: an item names a combination when one has that name, else a case. Those naming something
/// left out (or not in the file) are left out too and reported; the rest go into the model in the file's
/// order.
pub(super) fn finish(ctx: &mut Ctx) {
    order_static_cases(&mut ctx.model, &mut ctx.report);
    crate::core::on_cracked::finish(&mut ctx.model, &mut ctx.report);
    let runs: HashSet<&str> = ctx
        .model
        .load_cases
        .iter()
        .map(|case| case.id.0.as_str())
        .collect();
    let combos = std::mem::take(&mut ctx.cases.combos);
    let names: HashSet<&str> = combos.iter().map(|c| c.name.as_str()).collect();
    let mut left: HashSet<&str> = combos
        .iter()
        .filter(|c| c.left || c.kind.is_none())
        .map(|c| c.name.as_str())
        .collect();
    for c in combos.iter().filter(|c| !c.left && c.kind.is_none()) {
        ctx.report
            .note(format!("combination {} has no type: left out", c.name));
    }
    loop {
        let more: Vec<&str> = combos
            .iter()
            .filter(|c| !left.contains(c.name.as_str()))
            .filter(|c| {
                c.items.iter().any(|(t, _)| {
                    if names.contains(t.as_str()) {
                        left.contains(t.as_str())
                    } else {
                        !runs.contains(t.as_str())
                    }
                })
            })
            .map(|c| c.name.as_str())
            .collect();
        if more.is_empty() {
            break;
        }
        for c in more {
            ctx.report.drop(
                "safe.combo.uses-left-out",
                "combinations of a case or combination left out",
                "left out",
                Some(c),
            );
            left.insert(c);
        }
    }
    for c in &combos {
        if left.contains(c.name.as_str()) {
            continue;
        }
        if c.items.is_empty() {
            ctx.report
                .note(format!("combination {} has no items: left out", c.name));
            continue;
        }
        ctx.model.load_combinations.push(LoadCombination {
            id: Id(c.name.clone()),
            kind: c.kind.expect("a combination with a type"),
            of: None,
            items: c
                .items
                .iter()
                .map(|(t, scale)| {
                    let is_combo = names.contains(t.as_str());
                    ComboItem {
                        case: (!is_combo).then(|| Id(t.clone())),
                        combo: is_combo.then(|| Id(t.clone())),
                        scale: *scale,
                    }
                })
                .collect(),
        });
    }
    crate::core::on_cracked::combinations(&mut ctx.model, &mut ctx.report);
}
