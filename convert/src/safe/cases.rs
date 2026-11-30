//! Linear static load cases and load combinations. A case or combination spreads over several rows with the
//! same name (a combination's type only on its first). A case that starts from a nonlinear case or excludes a
//! group is left out and reported, and so is every combination that uses a case or combination left out (or
//! one the file does not define). A nonlinear static case is a short-term cracked case or, without a cracked
//! option, the linear sum of its loads; one that continues another case or has geometric nonlinearity is
//! left out, a long-term one is the linear sum of its loads, both reported.

use std::collections::{HashMap, HashSet};

use osab_solver::cracked::CrackedCase;
use osab_solver::model::{ComboItem, ComboType, LoadCase, LoadCombination, PatternLoad};
use osab_solver::Id;

use super::import::Ctx;
use crate::rules::RowReader;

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
    pub combos: Vec<RawCombo>,
    pub combo_index: HashMap<String, usize>,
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
            row.take("Exclude Group");
            ci
        }
        None => {
            let start = row.has("Initial Condition");
            let unstressed =
                !start || row.choose("Initial Condition", &mut ctx.report) == Some("Unstressed");
            let group = row.take("Exclude Group").unwrap_or("None");
            if group != "None" {
                ctx.report.drop(
                    "safe.case.exclude-group",
                    &format!("cases that exclude a group ({group})"),
                    "the case is left out",
                    Some(&name),
                );
            }
            if !unstressed || group != "None" {
                ctx.cases.left.insert(name);
                row.take_all();
                return;
            }
            ctx.cases
                .index
                .insert(name.clone(), ctx.model.load_cases.len());
            ctx.model.load_cases.push(LoadCase {
                id: Id(name.clone()),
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
            let start = !row.has("Initial Condition")
                || row.choose("Initial Condition", report) == Some("Unstressed");
            let linear = !row.has("Geometric Nonlinearity")
                || row.choose("Geometric Nonlinearity", report) == Some("None");
            if !start || !linear {
                ctx.cases.left.insert(name);
                row.take_all();
                return;
            }
            let short = row.choose("Cracked Option", report) == Some("Short Term");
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
                        !ctx.cases.index.contains_key(t)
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
}
