//! Load patterns, shell uniform load sets and the loads on joints, frames and areas.

use osab_solver::model::{
    AreaLoad, FrameLoad, LoadDir, LoadPattern, NodeLoad, SetLoad, ShellLoadSet,
};
use osab_solver::Id;
use serde_json::json;

use super::import::Ctx;
use super::objects::{area_normal, frame_delta, object_of};
use crate::core::projected;
use crate::rules::RowReader;

/// `LOAD PATTERN DEFINITIONS`.
pub(super) fn pattern(ctx: &mut Ctx, row: &mut RowReader) {
    let name = row.take("Name").unwrap_or("").to_string();
    row.object = Some(name.clone());
    let kind = match row.choose("Type", &mut ctx.report) {
        Some("Dead") => "dead",
        Some("Super Dead") => "super-dead",
        Some("Live") => "live",
        Some("Reducible Live") => "reducible-live",
        Some("Roof Live") => "roof-live",
        Some("Snow") => "snow",
        Some("Seismic") => "seismic",
        Some("Wind") => "wind",
        Some("Temperature") => "temperature",
        Some("Notional") => "notional",
        _ => "other",
    };
    row.choose("Is Auto Load", &mut ctx.report);
    let mut p: LoadPattern =
        serde_json::from_value(json!({ "id": name, "type": kind })).expect("a pattern");
    if let Some(sw) = row.take_number("Self Weight Multiplier", &ctx.units, &mut ctx.report) {
        p.self_weight = sw;
    }
    if ctx.patterns.contains_key(&name) {
        ctx.report.unknown(
            row.row.line,
            "value",
            row.table,
            "",
            "Name",
            &name,
            "a pattern named twice: the second left out",
        );
        return;
    }
    ctx.patterns.insert(name, ctx.model.load_patterns.len());
    ctx.model.load_patterns.push(p);
}

/// The pattern a load names (`Load Pattern`), reported when the file has none of that name.
fn pattern_of(ctx: &mut Ctx, row: &mut RowReader) -> Option<usize> {
    let name = row.take("Load Pattern").unwrap_or("");
    let i = ctx.patterns.get(name).copied();
    if i.is_none() {
        ctx.missing(row, "Load Pattern", name, "load pattern");
    }
    i
}

/// `SHELL UNIFORM LOAD SETS`: one row per set and pattern.
pub(super) fn load_set(ctx: &mut Ctx, row: &mut RowReader) {
    let name = row.take("Name").unwrap_or("").to_string();
    let pattern = pattern_of(ctx, row);
    let q = row
        .take_number("Load Value", &ctx.units, &mut ctx.report)
        .unwrap_or(0.0);
    let i = *ctx.load_sets.entry(name.clone()).or_insert_with(|| {
        ctx.model.shell_load_sets.push(ShellLoadSet {
            id: Id(name),
            loads: Vec::new(),
        });
        ctx.model.shell_load_sets.len() - 1
    });
    if let Some(p) = pattern {
        let pattern = ctx.model.load_patterns[p].id.clone();
        ctx.model.shell_load_sets[i]
            .loads
            .push(SetLoad { pattern, q });
    }
}

/// `JOINT LOADS ASSIGNMENTS - FORCE`.
pub(super) fn joint(ctx: &mut Ctx, row: &mut RowReader) {
    let Some(k) = object_of(ctx, row, "point") else {
        return;
    };
    let node = ctx.model.nodes[k].id.clone();
    row.object = Some(node.0.clone());
    let Some(pi) = pattern_of(ctx, row) else {
        row.take_all();
        return;
    };
    let (units, report) = (&ctx.units, &mut ctx.report);
    let mut v = |f: &str| row.take_number(f, units, report).unwrap_or(0.0);
    let load = NodeLoad {
        node: node.clone(),
        fx: v("FX"),
        fy: v("FY"),
        fz: v("FZ"),
        mx: v("MX"),
        my: v("MY"),
        mz: v("MZ"),
        step: 0,
    };
    let (dx, dy) = (v("X Dimension"), v("Y Dimension"));
    if dx != 0.0 || dy != 0.0 {
        ctx.report.drop(
            "safe.joint-load.patch",
            "joint loads spread over a patch (X or Y Dimension not 0)",
            "the load is left out",
            Some(&node.0),
        );
        return;
    }
    ctx.model.load_patterns[pi].node_loads.push(load);
}

/// The direction of a load, the sign its value gets (Gravity acts down: -Z), and for a projected direction,
/// the global axis (0 X, 1 Y, 2 Z) whose plane the load is given on.
fn direction(
    ctx: &mut Ctx,
    row: &mut RowReader,
    field: &str,
) -> Option<(LoadDir, f64, Option<usize>)> {
    match row.choose(field, &mut ctx.report)? {
        "Gravity" => Some((LoadDir::Z, -1.0, None)),
        "Global-X" => Some((LoadDir::X, 1.0, None)),
        "Global-Y" => Some((LoadDir::Y, 1.0, None)),
        "Global-X Proj" => Some((LoadDir::X, 1.0, Some(0))),
        "Global-Y Proj" => Some((LoadDir::Y, 1.0, Some(1))),
        "Gravity Proj" => Some((LoadDir::Z, -1.0, Some(2))),
        _ => None,
    }
}

/// A loaded object left out (its section held or unknown): its loads go with it.
fn on_removed(ctx: &mut Ctx, row: &mut RowReader, object: &str) {
    ctx.report.drop(
        "safe.load.object-left-out",
        "loads on objects left out",
        "left out with their object",
        Some(object),
    );
    row.take_all();
}

/// `FRAME LOADS ASSIGNMENTS - DISTRIBUTED`.
pub(super) fn frame(ctx: &mut Ctx, row: &mut RowReader) {
    let Some(fi) = object_of(ctx, row, "frame") else {
        return;
    };
    let frame = ctx.model.frames[fi].id.clone();
    if ctx.geo.removed_frames.contains(&fi) {
        on_removed(ctx, row, &frame.0);
        return;
    }
    row.object = Some(frame.0.clone());
    let pattern = pattern_of(ctx, row);
    let force = row.choose("Load Type", &mut ctx.report) == Some("Force");
    let dir = direction(ctx, row, "Direction");
    let (Some(pi), true, Some((dir, sign, proj))) = (pattern, force, dir) else {
        row.take_all();
        return;
    };
    let (d, len) = frame_delta(ctx, fi);
    let sign_w = sign * projected::frame_factor(d, len, proj);
    let (units, report) = (&ctx.units, &mut ctx.report);
    let relative = row.choose("Distance Type", report) != Some("Absolute");
    let ra = row.take_number("Relative Distance A", units, report);
    let rb = row.take_number("Relative Distance B", units, report);
    let aa = row.take_number("Absolute Distance A", units, report);
    let ab = row.take_number("Absolute Distance B", units, report);
    let wa = row.take_number("Force A", units, report).unwrap_or(0.0);
    let wb = row.take_number("Force B", units, report).unwrap_or(0.0);
    let (a, b) = if relative {
        (ra.unwrap_or(0.0) * len, rb.unwrap_or(1.0) * len)
    } else {
        (aa.unwrap_or(0.0), ab.unwrap_or(len))
    };
    let whole = a.abs() <= 1e-9 * len && (b - len).abs() <= 1e-9 * len;
    let (from, to) = if whole {
        (None, None)
    } else {
        (Some(a), Some(b))
    };
    let load = if wa == wb {
        FrameLoad::Uniform {
            frame,
            dir,
            w: sign_w * wa,
            from,
            to,
        }
    } else {
        FrameLoad::Trapezoidal {
            frame,
            dir,
            w1: sign_w * wa,
            w2: sign_w * wb,
            from,
            to,
        }
    };
    ctx.model.load_patterns[pi].frame_loads.push(load);
}

/// `AREA LOAD ASSIGNMENTS - UNIFORM` and `- UNIFORM LOAD SETS`.
pub(super) fn area(ctx: &mut Ctx, row: &mut RowReader) {
    let Some(ai) = object_of(ctx, row, "area") else {
        return;
    };
    let area = ctx.model.areas[ai].id.clone();
    if ctx.geo.removed_areas.contains(&ai) {
        on_removed(ctx, row, &area.0);
        return;
    }
    row.object = Some(area.0.clone());
    if row.rule.id == "safe.area-load-set" {
        let set = row.take("Load Set").unwrap_or("").to_string();
        if ctx.load_sets.contains_key(&set) {
            ctx.model.areas[ai].load_set = Some(Id(set));
        } else {
            ctx.missing(row, "Load Set", &set, "shell uniform load set");
        }
        return;
    }
    let pattern = pattern_of(ctx, row);
    let field = if row.has("Direction") {
        "Direction"
    } else {
        "Dir"
    };
    let dir = direction(ctx, row, field);
    let (Some(pi), Some((dir, sign, proj))) = (pattern, dir) else {
        row.take_all();
        return;
    };
    let per_area = projected::area_factor(area_normal(ctx, ai), proj);
    let q = row
        .take_number("Load", &ctx.units, &mut ctx.report)
        .unwrap_or(0.0);
    ctx.model.load_patterns[pi].area_loads.push(AreaLoad {
        area,
        dir,
        q: sign * per_area * q,
    });
}

#[cfg(test)]
mod tests {
    use osab_solver::model::FrameLoad;

    use crate::{import, ImportOptions};

    #[test]
    fn safe_projected_loads_frame_30_deg_and_area_45_deg() {
        // Frame M1 from (0,0,0) to (sqrt(3), 0, 1): inclined 30 deg from horizontal, length 2.
        //   Gravity Proj (w=10) -> -10 * cos(30) = -5 * sqrt(3)
        //   Global-X Proj (w=10) -> 10 * sin(30) = 5
        //   Global-Y Proj (w=10) -> 10 * 1 = 10
        // Area A1 tilted 45 deg: (0,0,0), (1,0,1), (1,1,1), (0,1,0), unit normal (-1/sqrt(2), 0, 1/sqrt(2)).
        //   Gravity Proj (q=10) -> -10 / sqrt(2)
        //   Global-X Proj (q=10) -> 10 / sqrt(2)
        //   Global-Y Proj (q=10) -> 0
        let f2k = r#"
TABLE:  "POINT OBJECT CONNECTIVITY"
   UniqueName=1   "Is Auto Point"=No   IsSpecial=No   X=0   Y=0   Z=0
   UniqueName=2   "Is Auto Point"=No   IsSpecial=No   X=1.7320508075688772   Y=0   Z=1
   UniqueName=3   "Is Auto Point"=No   IsSpecial=No   X=1   Y=0   Z=1
   UniqueName=4   "Is Auto Point"=No   IsSpecial=No   X=1   Y=1   Z=1
   UniqueName=5   "Is Auto Point"=No   IsSpecial=No   X=0   Y=1   Z=0

TABLE:  "BEAM OBJECT CONNECTIVITY"
   "Unique Name"=1   UniquePtI=1   UniquePtJ=2

TABLE:  "FLOOR OBJECT CONNECTIVITY"
   "Unique Name"=1   UniquePt1=1   UniquePt2=3   UniquePt3=4   UniquePt4=5

TABLE:  "LOAD PATTERN DEFINITIONS"
   Name=P   "Is Auto Load"=No   Type=Live   "Self Weight Multiplier"=0

TABLE:  "FRAME LOADS ASSIGNMENTS - DISTRIBUTED"
   UniqueName=1   "Load Pattern"=P   "Load Type"=Force   Direction="Gravity Proj"   "Distance Type"=Relative   "Relative Distance A"=0   "Relative Distance B"=1   "Force A"=10   "Force B"=10
   UniqueName=1   "Load Pattern"=P   "Load Type"=Force   Direction="Global-X Proj"   "Distance Type"=Relative   "Relative Distance A"=0   "Relative Distance B"=1   "Force A"=10   "Force B"=10
   UniqueName=1   "Load Pattern"=P   "Load Type"=Force   Direction="Global-Y Proj"   "Distance Type"=Relative   "Relative Distance A"=0   "Relative Distance B"=1   "Force A"=10   "Force B"=10

TABLE:  "AREA LOAD ASSIGNMENTS - UNIFORM"
   UniqueName=1   "Load Pattern"=P   Direction="Gravity Proj"   Load=10
   UniqueName=1   "Load Pattern"=P   Direction="Global-X Proj"   Load=10
   UniqueName=1   "Load Pattern"=P   Direction="Global-Y Proj"   Load=10

TABLE:  "PROGRAM CONTROL"
   ProgramName=SAFE   Version=23.3.2   CurrUnits="kN, m, C"

END TABLE DATA
"#;
        let out = import(f2k, &ImportOptions::default()).unwrap();
        let pat = &out.model.load_patterns[0];
        let ws: Vec<f64> = pat
            .frame_loads
            .iter()
            .map(|l| match l {
                FrameLoad::Uniform { w, .. } => *w,
                _ => panic!("expected uniform"),
            })
            .collect();
        assert!((ws[0] - (-5.0 * 3.0_f64.sqrt())).abs() < 1e-10);
        assert!((ws[1] - 5.0).abs() < 1e-10);
        assert!((ws[2] - 10.0).abs() < 1e-10);

        let qs: Vec<f64> = pat.area_loads.iter().map(|l| l.q).collect();
        let s2 = 2.0_f64.sqrt();
        assert!((qs[0] - (-10.0 / s2)).abs() < 1e-10);
        assert!((qs[1] - (10.0 / s2)).abs() < 1e-10);
        assert!(qs[2].abs() < 1e-10);
    }
}
