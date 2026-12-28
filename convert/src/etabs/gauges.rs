//! Line and area strain/deformation gauges imported as model monitors.
//!
//! - Line gauges (`LINEGAUGEPROP` with `DIRECTION "U1"`, `LINEGAUGEOBJECT`, `LINEGAUGEASSIGN`)
//!   become `strain` monitors between their two end joints.
//! - Vertical planar quad area gauges (`AREAGAUGEPROP` with `TYPE "Rotation"` or `"Shear"` and
//!   `DIRECTION "Pier"` or `"Spandrel"`, `AREAGAUGEOBJECT`, `AREAGAUGEASSIGN`) become `terms`
//!   (generalized-displacement) monitors on their four corner joints:
//!   - `Shear`: engineering shear strain at the quad center from bilinear Q4 shape-function
//!     derivatives in the quad's vertical plane.
//!   - `Rotation` (`Pier`): relative flexural rotation between top and bottom edges from
//!     vertical corner displacements `(v_tr - v_tl)/b_top - (v_br - v_bl)/b_bot`.
//!   - `Rotation` (`Spandrel`): relative flexural rotation between left and right edges from
//!     in-plane horizontal corner displacements `(u_lt - u_lb)/h_left - (u_rt - u_rb)/h_right`.
//! - Non-planar, non-vertical, or degenerate quads are reported and not imported.
//! - Acceptance limits on gauge properties are reported per property (promoted to a single top
//!   warning on nonlinear models) and not imported.

use std::collections::{HashMap, HashSet};

use osab_solver::model::monitors::{JointDof, Monitor, MonitorTerm, StrainGauge};
use osab_solver::Id;

use super::import::Ctx;
use crate::report::Name;
use crate::rules::Rec;

const ACCEPTANCE_KEYS: [&str; 6] = ["IOPOS", "LSPOS", "CPPOS", "IONEG", "LSNEG", "CPNEG"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LineGaugeDir {
    U1,
    Unsupported,
}

struct LineGaugeProp {
    direction: LineGaugeDir,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AreaGaugeKind {
    Rotation,
    Shear,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AreaGaugeDir {
    Pier,
    Spandrel,
    Unsupported,
}

struct AreaGaugeProp {
    kind: AreaGaugeKind,
    direction: AreaGaugeDir,
}

struct RawLineGauge {
    id: String,
    story: String,
    story_idx: usize,
    pt1: String,
    below1: usize,
    pt2: String,
    below2: usize,
}

struct RawAreaGauge {
    id: String,
    story: String,
    story_idx: usize,
    corners: [(String, usize); 4],
}

#[derive(Default)]
pub(super) struct Gauges {
    line_props: HashMap<String, LineGaugeProp>,
    area_props: HashMap<String, AreaGaugeProp>,
    line_objects: Vec<RawLineGauge>,
    line_ids: HashSet<String>,
    area_objects: Vec<RawAreaGauge>,
    area_ids: HashSet<String>,
    line_assigns: HashMap<String, String>,
    area_assigns: HashMap<String, String>,
}

fn empty_monitor(id: Id) -> Monitor {
    Monitor {
        id,
        joint: None,
        dof: None,
        story_drift: None,
        base: None,
        link: None,
        wall: None,
        frame: None,
        hinge: None,
        measure: None,
        strain: None,
        terms: None,
    }
}

fn check_acceptance_limits(ctx: &mut Ctx, rec: &mut Rec, prop_name: &str) {
    let enable = rec.take_text("ENABLEACCEPTANCE");
    let mut has_limit = false;
    for k in ACCEPTANCE_KEYS {
        if rec.take(k).is_some() {
            has_limit = true;
        }
    }
    let enabled = matches!(enable, Some("Yes")) || (enable.is_none() && has_limit);
    if enabled {
        ctx.report.drop(
            "gauge-prop.acceptance",
            "gauge acceptance limits",
            "left out; the gauge is converted as a monitor without acceptance limits",
            Some(prop_name),
        );
    }
}

/// `LINEGAUGEPROP` record in `LINE GAUGE PROPERTIES`.
pub(super) fn line_prop(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let Some(name) = rec.pos_text(0).map(str::to_string) else {
        ctx.report.unknown(
            rec.record.line,
            "value",
            rec.section,
            &rec.record.keyword,
            "",
            "",
            "a line gauge property needs a name: left out",
        );
        return;
    };
    let dir = match rec.take_text("DIRECTION") {
        None | Some("U1") => LineGaugeDir::U1,
        Some(other) => {
            ctx.report.drop(
                "line-gauge-prop.direction.other",
                &format!("line gauge direction {other}"),
                "only axial direction U1 is converted; gauges using this property are left out",
                Some(&name),
            );
            LineGaugeDir::Unsupported
        }
    };
    check_acceptance_limits(ctx, rec, &name);
    ctx.gauges
        .line_props
        .insert(name, LineGaugeProp { direction: dir });
}

/// `AREAGAUGEPROP` record in `AREA GAUGE PROPERTIES`.
pub(super) fn area_prop(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let Some(name) = rec.pos_text(0).map(str::to_string) else {
        ctx.report.unknown(
            rec.record.line,
            "value",
            rec.section,
            &rec.record.keyword,
            "",
            "",
            "an area gauge property needs a name: left out",
        );
        return;
    };
    let kind = match rec.take_text("TYPE") {
        Some("Rotation") => AreaGaugeKind::Rotation,
        Some("Shear") => AreaGaugeKind::Shear,
        Some(other) => {
            ctx.report.drop(
                "area-gauge-prop.type.other",
                &format!("area gauge type {other}"),
                "only Rotation and Shear area gauges are converted; gauges using this property are left out",
                Some(&name),
            );
            AreaGaugeKind::Unsupported
        }
        None => AreaGaugeKind::Unsupported,
    };
    let direction = match rec.take_text("DIRECTION") {
        None | Some("Pier") => AreaGaugeDir::Pier,
        Some("Spandrel") => AreaGaugeDir::Spandrel,
        Some(other) => {
            ctx.report.drop(
                "area-gauge-prop.direction.other",
                &format!("area gauge direction {other}"),
                "only Pier and Spandrel directions are converted; gauges using this property are left out",
                Some(&name),
            );
            AreaGaugeDir::Unsupported
        }
    };
    check_acceptance_limits(ctx, rec, &name);
    ctx.gauges
        .area_props
        .insert(name, AreaGaugeProp { kind, direction });
}

fn parse_below(rec: &Rec, idx: usize) -> Option<usize> {
    if let Some(s) = rec.pos_text(idx) {
        if let Ok(n) = s.parse::<usize>() {
            return Some(n);
        }
    }
    let v = rec.pos.get(idx)?.number()?;
    if v < 0.0 || v.fract().abs() > 1e-9 {
        return None;
    }
    Some(v.round() as usize)
}

/// `LINEGAUGEOBJECT` record in `LINE GAUGE CONNECTIVITIES`.
pub(super) fn line_object(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(6);
    let (Some(id), Some(story), Some(pt1), Some(b1), Some(pt2), Some(b2)) = (
        rec.pos_text(0).map(str::to_string),
        rec.pos_text(1).map(str::to_string),
        rec.pos_text(2).map(str::to_string),
        parse_below(rec, 3),
        rec.pos_text(4).map(str::to_string),
        parse_below(rec, 5),
    ) else {
        ctx.report.unknown(
            rec.record.line,
            "value",
            rec.section,
            &rec.record.keyword,
            "",
            "",
            "a line gauge needs id, story, and two (point, levels below) pairs: left out",
        );
        return;
    };
    let Some(&story_idx) = ctx.story_index.get(&story) else {
        ctx.report.unknown(
            rec.record.line,
            "value",
            rec.section,
            &rec.record.keyword,
            "",
            &story,
            "no such story: record left out",
        );
        return;
    };
    if b1 > story_idx || b2 > story_idx {
        ctx.report.drop(
            "line-gauge.story-offset",
            "line gauge end below base story",
            "left out",
            Some(&id),
        );
        return;
    }
    ctx.gauges.line_ids.insert(id.clone());
    ctx.gauges.line_objects.push(RawLineGauge {
        id,
        story,
        story_idx,
        pt1,
        below1: b1,
        pt2,
        below2: b2,
    });
}

/// `AREAGAUGEOBJECT` record in `AREA GAUGE CONNECTIVITIES`.
pub(super) fn area_object(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(10);
    let (Some(id), Some(story)) = (
        rec.pos_text(0).map(str::to_string),
        rec.pos_text(1).map(str::to_string),
    ) else {
        ctx.report.unknown(
            rec.record.line,
            "value",
            rec.section,
            &rec.record.keyword,
            "",
            "",
            "an area gauge needs id, story, and four (point, levels below) pairs: left out",
        );
        return;
    };
    let mut corners = Vec::with_capacity(4);
    for k in 0..4 {
        let (Some(pt), Some(b)) = (
            rec.pos_text(2 + 2 * k).map(str::to_string),
            parse_below(rec, 3 + 2 * k),
        ) else {
            ctx.report.unknown(
                rec.record.line,
                "value",
                rec.section,
                &rec.record.keyword,
                "",
                &id,
                "an area gauge needs four (point, levels below) pairs: left out",
            );
            return;
        };
        corners.push((pt, b));
    }
    let Some(&story_idx) = ctx.story_index.get(&story) else {
        ctx.report.unknown(
            rec.record.line,
            "value",
            rec.section,
            &rec.record.keyword,
            "",
            &story,
            "no such story: record left out",
        );
        return;
    };
    if corners.iter().any(|(_, b)| *b > story_idx) {
        ctx.report.drop(
            "area-gauge.story-offset",
            "area gauge corner below base story",
            "left out",
            Some(&id),
        );
        return;
    }
    let corners: [(String, usize); 4] = corners.try_into().expect("4 corners");
    ctx.gauges.area_ids.insert(id.clone());
    ctx.gauges.area_objects.push(RawAreaGauge {
        id,
        story,
        story_idx,
        corners,
    });
}

/// `LINEGAUGEASSIGN` record in `LINE GAUGE ASSIGNS`.
pub(super) fn line_assign(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let Some(id) = rec.pos_text(0).map(str::to_string) else {
        return;
    };
    let Some(prop) = rec.take_text("PROPERTY") else {
        return;
    };
    if !ctx.gauges.line_ids.contains(&id) {
        ctx.report.unknown(
            rec.record.line,
            "value",
            rec.section,
            &rec.record.keyword,
            "",
            &id,
            "names no line gauge: record left out",
        );
        return;
    }
    ctx.gauges.line_assigns.insert(id, prop.to_string());
}

/// `AREAGAUGEASSIGN` record in `AREA GAUGE ASSIGNS`.
pub(super) fn area_assign(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let Some(id) = rec.pos_text(0).map(str::to_string) else {
        return;
    };
    let Some(prop) = rec.take_text("PROPERTY") else {
        return;
    };
    if !ctx.gauges.area_ids.contains(&id) {
        ctx.report.unknown(
            rec.record.line,
            "value",
            rec.section,
            &rec.record.keyword,
            "",
            &id,
            "names no area gauge: record left out",
        );
        return;
    }
    ctx.gauges.area_assigns.insert(id, prop.to_string());
}

fn unique_monitor_id(prefix: &str, raw_id: &str, used: &mut HashSet<String>) -> Id {
    let base = format!("{prefix}{raw_id}");
    if used.insert(base.clone()) {
        return Id(base);
    }
    let mut k = 2usize;
    loop {
        let candidate = format!("{base}_{k}");
        if used.insert(candidate.clone()) {
            return Id(candidate);
        }
        k += 1;
    }
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm3(a: [f64; 3]) -> f64 {
    dot3(a, a).sqrt()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QuadError {
    Degenerate,
    NonPlanar,
    NonVertical,
}

struct VerticalQuad {
    /// Horizontal in-plane unit vector `(e1x, e1y, 0)`.
    e1: [f64; 3],
    /// Local 2D coordinates `(x, y)` of the 4 corners, with `x` along `e1` and `y` along `+Z`.
    xy: [[f64; 2]; 4],
    scale: f64,
}

fn classify_vertical_quad(pts: &[[f64; 3]; 4]) -> Result<VerticalQuad, QuadError> {
    let mut scale = 0.0_f64;
    for k in 0..4 {
        let e = norm3(sub3(pts[(k + 1) % 4], pts[k]));
        if e > scale {
            scale = e;
        }
    }
    if scale < 1e-9 {
        return Err(QuadError::Degenerate);
    }
    let c = cross3(sub3(pts[2], pts[0]), sub3(pts[3], pts[1]));
    let c_len = norm3(c);
    if c_len < 1e-6 * scale * scale {
        return Err(QuadError::Degenerate);
    }
    let n = [c[0] / c_len, c[1] / c_len, c[2] / c_len];
    let pc = [
        0.25 * (pts[0][0] + pts[1][0] + pts[2][0] + pts[3][0]),
        0.25 * (pts[0][1] + pts[1][1] + pts[2][1] + pts[3][1]),
        0.25 * (pts[0][2] + pts[1][2] + pts[2][2] + pts[3][2]),
    ];
    for p in pts {
        if dot3(sub3(*p, pc), n).abs() > 1e-4 * scale {
            return Err(QuadError::NonPlanar);
        }
    }
    if n[2].abs() > 1e-4 {
        return Err(QuadError::NonVertical);
    }
    // Horizontal in-plane unit vector e1 = normalize(e2 x n) where e2 = (0, 0, 1).
    let h_len = (n[0] * n[0] + n[1] * n[1]).sqrt();
    if h_len < 1e-9 {
        return Err(QuadError::NonVertical);
    }
    let e1 = [-n[1] / h_len, n[0] / h_len, 0.0];
    let mut xy = [[0.0; 2]; 4];
    for k in 0..4 {
        let d = sub3(pts[k], pc);
        xy[k] = [dot3(d, e1), d[2]];
    }
    Ok(VerticalQuad { e1, xy, scale })
}

fn push_term(terms: &mut Vec<MonitorTerm>, joint: &Id, dof: JointDof, factor: f64) {
    if factor.abs() > 1e-15 {
        terms.push(MonitorTerm {
            joint: joint.clone(),
            dof,
            factor,
        });
    }
}

fn push_in_plane_horizontal(terms: &mut Vec<MonitorTerm>, joint: &Id, e1: [f64; 3], weight: f64) {
    push_term(terms, joint, JointDof::UX, weight * e1[0]);
    push_term(terms, joint, JointDof::UY, weight * e1[1]);
}

/// Bilinear Q4 engineering shear strain `gamma_12 = du/dy + dv/dx` at the quad center `(0, 0)`.
fn shear_terms(quad: &VerticalQuad, joints: &[Id; 4]) -> Result<Vec<MonitorTerm>, QuadError> {
    const DNR: [f64; 4] = [-0.25, 0.25, 0.25, -0.25];
    const DNS: [f64; 4] = [-0.25, -0.25, 0.25, 0.25];
    let (mut j11, mut j12, mut j21, mut j22) = (0.0, 0.0, 0.0, 0.0);
    for k in 0..4 {
        let [x, y] = quad.xy[k];
        j11 += DNR[k] * x;
        j12 += DNR[k] * y;
        j21 += DNS[k] * x;
        j22 += DNS[k] * y;
    }
    let det = j11 * j22 - j12 * j21;
    if det.abs() < 1e-9 * quad.scale * quad.scale {
        return Err(QuadError::Degenerate);
    }
    let mut terms = Vec::with_capacity(12);
    for k in 0..4 {
        let dnx = (j22 * DNR[k] - j12 * DNS[k]) / det;
        let dny = (-j21 * DNR[k] + j11 * DNS[k]) / det;
        push_in_plane_horizontal(&mut terms, &joints[k], quad.e1, dny);
        push_term(&mut terms, &joints[k], JointDof::UZ, dnx);
    }
    if terms.is_empty() {
        return Err(QuadError::Degenerate);
    }
    Ok(terms)
}

/// Relative flexural rotation of a vertical quad:
/// - `Pier`: `(v_tr - v_tl) / b_top - (v_br - v_bl) / b_bot`
/// - `Spandrel`: `(u_lt - u_lb) / h_left - (u_rt - u_rb) / h_right`
fn rotation_terms(
    quad: &VerticalQuad,
    joints: &[Id; 4],
    dir: AreaGaugeDir,
) -> Result<Vec<MonitorTerm>, QuadError> {
    let mut idx = [0usize, 1, 2, 3];
    match dir {
        AreaGaugeDir::Pier => {
            idx.sort_by(|&a, &b| quad.xy[a][1].total_cmp(&quad.xy[b][1]));
            let (mut b0, mut b1) = (idx[0], idx[1]);
            if quad.xy[b0][0] > quad.xy[b1][0] {
                std::mem::swap(&mut b0, &mut b1);
            }
            let (mut t0, mut t1) = (idx[2], idx[3]);
            if quad.xy[t0][0] > quad.xy[t1][0] {
                std::mem::swap(&mut t0, &mut t1);
            }
            let b_bot = quad.xy[b1][0] - quad.xy[b0][0];
            let b_top = quad.xy[t1][0] - quad.xy[t0][0];
            let h_sep = quad.xy[t0][1].min(quad.xy[t1][1]) - quad.xy[b0][1].max(quad.xy[b1][1]);
            if b_bot <= 1e-6 * quad.scale
                || b_top <= 1e-6 * quad.scale
                || h_sep <= 1e-6 * quad.scale
            {
                return Err(QuadError::Degenerate);
            }
            let mut terms = Vec::with_capacity(4);
            push_term(&mut terms, &joints[t1], JointDof::UZ, 1.0 / b_top);
            push_term(&mut terms, &joints[t0], JointDof::UZ, -1.0 / b_top);
            push_term(&mut terms, &joints[b1], JointDof::UZ, -1.0 / b_bot);
            push_term(&mut terms, &joints[b0], JointDof::UZ, 1.0 / b_bot);
            Ok(terms)
        }
        AreaGaugeDir::Spandrel => {
            idx.sort_by(|&a, &b| quad.xy[a][0].total_cmp(&quad.xy[b][0]));
            let (mut l0, mut l1) = (idx[0], idx[1]);
            if quad.xy[l0][1] > quad.xy[l1][1] {
                std::mem::swap(&mut l0, &mut l1);
            }
            let (mut r0, mut r1) = (idx[2], idx[3]);
            if quad.xy[r0][1] > quad.xy[r1][1] {
                std::mem::swap(&mut r0, &mut r1);
            }
            let h_left = quad.xy[l1][1] - quad.xy[l0][1];
            let h_right = quad.xy[r1][1] - quad.xy[r0][1];
            let b_sep = quad.xy[r0][0].min(quad.xy[r1][0]) - quad.xy[l0][0].max(quad.xy[l1][0]);
            if h_left <= 1e-6 * quad.scale
                || h_right <= 1e-6 * quad.scale
                || b_sep <= 1e-6 * quad.scale
            {
                return Err(QuadError::Degenerate);
            }
            let mut terms = Vec::with_capacity(8);
            push_in_plane_horizontal(&mut terms, &joints[l1], quad.e1, 1.0 / h_left);
            push_in_plane_horizontal(&mut terms, &joints[l0], quad.e1, -1.0 / h_left);
            push_in_plane_horizontal(&mut terms, &joints[r1], quad.e1, -1.0 / h_right);
            push_in_plane_horizontal(&mut terms, &joints[r0], quad.e1, 1.0 / h_right);
            Ok(terms)
        }
        AreaGaugeDir::Unsupported => Err(QuadError::Degenerate),
    }
}

/// Converts all assigned line and area gauges into `model.monitors`.
pub(super) fn finish(ctx: &mut Ctx) {
    if ctx.gauges.line_objects.is_empty() && ctx.gauges.area_objects.is_empty() {
        return;
    }

    let coords: HashMap<Id, [f64; 3]> = ctx
        .model
        .nodes
        .iter()
        .map(|n| (n.id.clone(), [n.x, n.y, n.z]))
        .collect();
    let mut used_ids: HashSet<String> = ctx.model.monitors.iter().map(|m| m.id.0.clone()).collect();
    let mut added = 0usize;

    let line_objects = std::mem::take(&mut ctx.gauges.line_objects);
    for g in line_objects {
        let Some(prop_name) = ctx.gauges.line_assigns.get(&g.id).cloned() else {
            ctx.report.ignore(
                "line-gauge.unassigned",
                "a line gauge with no property assignment: not in the model",
                1,
            );
            continue;
        };
        let Some(prop) = ctx.gauges.line_props.get(&prop_name) else {
            ctx.report.drop(
                "line-gauge.unknown-prop",
                "line gauge naming an unknown property",
                "left out",
                Some(&g.id),
            );
            continue;
        };
        if prop.direction != LineGaugeDir::U1 {
            continue;
        }
        let s1 = g.story_idx - g.below1;
        let s2 = g.story_idx - g.below2;
        let (Some(j1), Some(j2)) = (
            ctx.geo.joints.get(&(g.pt1.clone(), s1)).cloned(),
            ctx.geo.joints.get(&(g.pt2.clone(), s2)).cloned(),
        ) else {
            ctx.report.drop(
                "line-gauge.missing-joint",
                "line gauge referencing a point not on any structural object",
                "left out",
                Some(&g.id),
            );
            continue;
        };
        let (Some(&p1), Some(&p2)) = (coords.get(&j1), coords.get(&j2)) else {
            continue;
        };
        if j1 == j2 || norm3(sub3(p2, p1)) < 1e-9 {
            ctx.report.drop(
                "line-gauge.degenerate",
                "zero-length line gauge",
                "left out",
                Some(&g.id),
            );
            continue;
        }
        let id = unique_monitor_id("LG", &g.id, &mut used_ids);
        let mut mon = empty_monitor(id.clone());
        mon.strain = Some(StrainGauge { joints: [j1, j2] });
        ctx.model.monitors.push(mon);
        ctx.report.names.push(Name {
            kind: "line gauge".into(),
            id: id.0,
            label: g.id,
            story: Some(g.story),
        });
        added += 1;
    }

    let area_objects = std::mem::take(&mut ctx.gauges.area_objects);
    for g in area_objects {
        let Some(prop_name) = ctx.gauges.area_assigns.get(&g.id).cloned() else {
            ctx.report.ignore(
                "area-gauge.unassigned",
                "an area gauge with no property assignment: not in the model",
                1,
            );
            continue;
        };
        let Some(prop) = ctx.gauges.area_props.get(&prop_name) else {
            ctx.report.drop(
                "area-gauge.unknown-prop",
                "area gauge naming an unknown property",
                "left out",
                Some(&g.id),
            );
            continue;
        };
        let (kind, dir) = (prop.kind, prop.direction);
        if kind == AreaGaugeKind::Unsupported || dir == AreaGaugeDir::Unsupported {
            continue;
        }
        let mut joints_vec = Vec::with_capacity(4);
        let mut pts_vec = Vec::with_capacity(4);
        let mut missing = false;
        for (pt, b) in &g.corners {
            let s = g.story_idx - *b;
            let Some(jid) = ctx.geo.joints.get(&(pt.clone(), s)).cloned() else {
                missing = true;
                break;
            };
            let Some(&p) = coords.get(&jid) else {
                missing = true;
                break;
            };
            joints_vec.push(jid);
            pts_vec.push(p);
        }
        if missing {
            ctx.report.drop(
                "area-gauge.missing-joint",
                "area gauge referencing a point not on any structural object",
                "left out",
                Some(&g.id),
            );
            continue;
        }
        let joints: [Id; 4] = joints_vec.try_into().expect("4 joints");
        let pts: [[f64; 3]; 4] = pts_vec.try_into().expect("4 points");
        let quad = match classify_vertical_quad(&pts) {
            Ok(q) => q,
            Err(QuadError::NonPlanar) => {
                ctx.report.drop(
                    "area-gauge.non-planar",
                    "non-planar area gauge quad",
                    "left out; only vertical planar quads are converted",
                    Some(&g.id),
                );
                continue;
            }
            Err(QuadError::NonVertical) => {
                ctx.report.drop(
                    "area-gauge.non-vertical",
                    "non-vertical area gauge quad",
                    "left out; only vertical planar quads are converted",
                    Some(&g.id),
                );
                continue;
            }
            Err(QuadError::Degenerate) => {
                ctx.report.drop(
                    "area-gauge.degenerate",
                    "degenerate area gauge quad",
                    "left out",
                    Some(&g.id),
                );
                continue;
            }
        };
        let terms = match kind {
            AreaGaugeKind::Shear => shear_terms(&quad, &joints),
            AreaGaugeKind::Rotation => rotation_terms(&quad, &joints, dir),
            AreaGaugeKind::Unsupported => continue,
        };
        let Ok(terms) = terms else {
            ctx.report.drop(
                "area-gauge.degenerate",
                "degenerate area gauge quad",
                "left out",
                Some(&g.id),
            );
            continue;
        };
        let id = unique_monitor_id("AG", &g.id, &mut used_ids);
        let mut mon = empty_monitor(id.clone());
        mon.terms = Some(terms);
        ctx.model.monitors.push(mon);
        ctx.report.names.push(Name {
            kind: "area gauge".into(),
            id: id.0,
            label: g.id,
            story: Some(g.story),
        });
        added += 1;
    }

    if added > 0 {
        ctx.report.count("monitors", added);
    }
}
