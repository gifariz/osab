//! Frame hinge properties (`FRAME HINGE PROPERTIES`) and assignments (`FRAME HINGE ASSIGNMENTS`).

use std::collections::{BTreeMap, HashMap, HashSet};

use osab_solver::model::hinges::{
    FiberFrameBars, FiberFrameRectRule, FiberFrameSection, FiberFrameSectionRule, ListedFrameFiber,
    ListedWallFiber, NegativeLimit, RuleSource, RuleValue,
};
use osab_solver::model::history::FiberDamping;
use osab_solver::model::{
    BeyondLast, FrameHinge, HingeBehaviour, HingeDirection, HingeKind, HingeProperty,
    HingeRelative, HingeRule, Hysteresis, Model, PivotParams,
};
use osab_solver::Id;

use super::import::Ctx;
use super::objects::{no_object, story_of};
use super::sections::ConcreteColumnBars;
use crate::rules::Rec;

#[derive(Clone, Copy)]
enum Place {
    Share(f64),
    FromI(f64),
    FromJ(f64),
}

#[derive(Default)]
pub(super) struct Hinges {
    order: Vec<String>,
    props: HashMap<String, RawHingeProp>,
    fiber_order: Vec<String>,
    fiber_props: HashMap<String, RawFiberProp>,
    fiber_frame_order: Vec<String>,
    fiber_frame_props: HashMap<String, RawFiberFrameProp>,
    assigns: Vec<(usize, String, Place)>,
    fiber_frame_assigns: Vec<(usize, String, Place)>,
    nbc_order: Vec<usize>,
    nbc_assigns: HashMap<usize, RawNbcAssign>,
    overwrites: HashMap<usize, Option<NegativeLimit>>,
}

pub(super) struct RawFiberProp {
    pub(super) fibers: Vec<ListedWallFiber>,
}

pub(super) struct RawFiberFrameProp {
    pub(super) is_parametric: bool,
    pub(super) from_section: bool,
    pub(super) abs_length: Option<f64>,
    pub(super) rel_length: Option<f64>,
    pub(super) fibers: Vec<ListedFrameFiber>,
}

#[derive(Default)]
struct RawNbcAssign {
    len_rel: Option<f64>,
    len_abs: Option<f64>,
    prop: Option<String>,
}

impl Hinges {
    pub(super) fn take_fiber_props(&mut self) -> Vec<(String, RawFiberProp)> {
        let order = std::mem::take(&mut self.fiber_order);
        let mut map = std::mem::take(&mut self.fiber_props);
        let mut out = Vec::with_capacity(order.len());
        for name in order {
            if let Some(prop) = map.remove(&name) {
                out.push((name, prop));
            }
        }
        out
    }

    /// Materials referenced by listed fiber-frame hinges or valid from-section concrete columns,
    /// so `wall_fibers::finish` builds their nonlinear curves before `finish_fiber_frames`.
    pub(super) fn fiber_frame_materials(
        &self,
        model: &Model,
        concrete_sections: &HashMap<String, ConcreteColumnBars>,
    ) -> HashSet<String> {
        let mut mats = HashSet::new();
        let unique_param = unique_parametric_name(&self.fiber_frame_order, &self.fiber_frame_props);
        for p in self.fiber_frame_props.values() {
            for f in &p.fibers {
                mats.insert(f.material.0.clone());
            }
        }
        let mut collect_frame = |fi: usize, prop_name: &str| {
            let resolved = if self.fiber_frame_props.contains_key(prop_name) {
                prop_name
            } else if let Some(u) = unique_param {
                u
            } else {
                return;
            };
            let Some(raw) = self.fiber_frame_props.get(resolved) else {
                return;
            };
            if !raw.from_section {
                return;
            }
            let Some(frame) = model.frames.get(fi) else {
                return;
            };
            if rect_section_dims(model, &frame.section).is_none() {
                return;
            }
            let Some(bars) = concrete_sections.get(&frame.section.0) else {
                return;
            };
            mats.insert(frame.material.0.clone());
            mats.insert(bars.steel.clone());
        };
        for &(fi, ref prop_name, _) in &self.fiber_frame_assigns {
            collect_frame(fi, prop_name);
        }
        for &fi in &self.nbc_order {
            if let Some(nbc) = self.nbc_assigns.get(&fi) {
                if let Some(prop) = nbc.prop.as_deref() {
                    collect_frame(fi, prop);
                }
            }
        }
        mats
    }
}

fn unique_parametric_name<'a>(
    order: &'a [String],
    props: &HashMap<String, RawFiberFrameProp>,
) -> Option<&'a str> {
    let mut found: Option<&'a str> = None;
    for name in order {
        if props.get(name).is_some_and(|p| p.is_parametric) {
            if found.is_some() {
                return None;
            }
            found = Some(name.as_str());
        }
    }
    found
}

fn rect_section_dims(model: &Model, sec_id: &Id) -> Option<(f64, f64)> {
    let sec = model.sections.iter().find(|s| &s.id == sec_id)?;
    let obj = sec.shape.as_ref()?.as_object()?;
    if obj.get("type")?.as_str()? != "rectangle" {
        return None;
    }
    let b = obj.get("width")?.as_f64()?;
    let h = obj.get("depth")?.as_f64()?;
    (b > 0.0 && h > 0.0 && b.is_finite() && h.is_finite()).then_some((b, h))
}

/// ETABS default negative-stiffness limit when a frame has no `HINGEOVERWRITE` record.
pub(super) const DEFAULT_NEG_LIMIT: NegativeLimit = NegativeLimit {
    ratio: 0.1,
    relative_length: Some(0.02),
};

struct RawHingeProp {
    kind: Option<HingeKind>,
    direction: Option<HingeDirection>,
    beyond_last: BeyondLast,
    hysteresis: Hysteresis,
    cd_exposed: bool,
    pivot: PivotRaw,
    pos: BTreeMap<usize, [f64; 2]>,
    neg: BTreeMap<usize, [f64; 2]>,
    moment_sfp: Option<f64>,
    moment_sfn: Option<f64>,
    rot_sfp: Option<f64>,
    rot_sfn: Option<f64>,
    force_sfp: Option<f64>,
    force_sfn: Option<f64>,
    disp_sfp: Option<f64>,
    disp_sfn: Option<f64>,
    limits: BTreeMap<String, f64>,
    neg_limits: BTreeMap<String, f64>,
}

#[derive(Default)]
struct PivotRaw {
    alpha1: Option<f64>,
    alpha2: Option<f64>,
    beta1: Option<f64>,
    beta2: Option<f64>,
    eta: Option<f64>,
}

impl RawHingeProp {
    fn new() -> Self {
        Self {
            kind: None,
            direction: None,
            // ETABS omits BEYONDPOINTE when "Drops to Zero" is selected.
            beyond_last: BeyondLast::Zero,
            // ETABS omits HYSTYPE when Isotropic is selected.
            hysteresis: Hysteresis::Isotropic,
            cd_exposed: false,
            pivot: PivotRaw::default(),
            pos: BTreeMap::new(),
            neg: BTreeMap::new(),
            moment_sfp: None,
            moment_sfn: None,
            rot_sfp: None,
            rot_sfn: None,
            force_sfp: None,
            force_sfn: None,
            disp_sfp: None,
            disp_sfn: None,
            limits: BTreeMap::new(),
            neg_limits: BTreeMap::new(),
        }
    }
}

fn point_slot(label: &str) -> Option<(bool, usize)> {
    match label {
        "B" => Some((true, 0)),
        "C" => Some((true, 1)),
        "CD" => Some((true, 2)),
        "D" => Some((true, 3)),
        "E" => Some((true, 4)),
        "-B" => Some((false, 0)),
        "-C" => Some((false, 1)),
        "-CD" => Some((false, 2)),
        "-D" => Some((false, 3)),
        "-E" => Some((false, 4)),
        _ => None,
    }
}

pub(super) fn property(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    rec.object = Some(name.clone());
    if ctx.is_held("hinge property", &name) {
        rec.take_all();
        return;
    }

    if rec.take("FIBERDATA").is_some() {
        let (units, report) = (&ctx.units, &mut ctx.report);
        let area = rec.take_number("AREA", units, report);
        let coord2 = rec.take_number("COORD2", units, report);
        let coord3 = rec.take_number("COORD3", units, report);
        let mat = rec.take_text("MATERIAL").map(|s| s.to_string());
        if let (Some(area), Some(coord2), Some(mat)) = (area, coord2, mat) {
            if let Some(ff) = ctx.hinges.fiber_frame_props.get_mut(&name) {
                // FiberPM2M3 COORD2 runs along +local 2 (y) and COORD3 along +local 3 (z).
                ff.fibers.push(ListedFrameFiber {
                    y: coord2,
                    z: coord3.unwrap_or(0.0),
                    area,
                    material: Id(mat),
                });
            } else {
                if !ctx.hinges.fiber_props.contains_key(&name) {
                    ctx.hinges.fiber_order.push(name.clone());
                    ctx.hinges
                        .fiber_props
                        .insert(name.clone(), RawFiberProp { fibers: Vec::new() });
                }
                // ETABS FiberPM3 COORD2 runs along -local 1 of the wall panel.
                let x = if coord2 == 0.0 { 0.0 } else { -coord2 };
                ctx.hinges
                    .fiber_props
                    .get_mut(&name)
                    .expect("fiber prop")
                    .fibers
                    .push(ListedWallFiber {
                        x,
                        area,
                        material: Id(mat),
                    });
            }
        }
        return;
    }

    // Continuation record for a FiberPM2M3 or Parametric Concrete PM2M3 property (e.g. backbone/
    // surface/degradation lines without DOF).
    if !rec.has("DOF") && ctx.hinges.fiber_frame_props.contains_key(&name) {
        let (units, report) = (&ctx.units, &mut ctx.report);
        let abs_len = rec
            .take_number("HINGELENGTH", units, report)
            .filter(|&v| v > 0.0 && v.is_finite());
        let rel_len = rec
            .take_number("HINGERELLENGTH", units, report)
            .filter(|&v| v > 0.0 && v.is_finite());
        if let Some(ff) = ctx.hinges.fiber_frame_props.get_mut(&name) {
            if abs_len.is_some() {
                ff.abs_length = abs_len;
            }
            if rel_len.is_some() {
                ff.rel_length = rel_len;
            }
        }
        return;
    }

    if !ctx.hinges.props.contains_key(&name) {
        ctx.hinges.order.push(name.clone());
        ctx.hinges.props.insert(name.clone(), RawHingeProp::new());
    }

    if let Some((pos_side, slot)) = rec.pos_text(1).and_then(point_slot) {
        if let (Some(d), Some(f)) = (
            rec.pos.get(2).and_then(|t| t.number()),
            rec.pos.get(3).and_then(|t| t.number()),
        ) {
            rec.used(4);
            let p = ctx.hinges.props.get_mut(&name).expect("hinge prop");
            if pos_side {
                p.pos.insert(slot, [d, f]);
            } else {
                p.neg.insert(slot, [d, f]);
            }
        }
    }

    if rec.has("BEHAVIOR") && rec.choose_or_drop("BEHAVIOR", &mut ctx.report).is_none() {
        ctx.hold(
            "hinge property",
            &name,
            "hinge-prop.behavior.force",
            format!("hinge property {name}: force-controlled behavior"),
            "force-controlled hinges are not converted: the hinges using it are left out".into(),
        );
        rec.take_all();
        return;
    }

    if rec.has("DOF") {
        let dof = rec.choose_or_drop("DOF", &mut ctx.report);
        if dof == Some("FiberPM3") {
            // Move this name from frame hinge props to fiber-wall props.
            ctx.hinges.props.remove(&name);
            ctx.hinges.order.retain(|n| n != &name);
            if rec.has("FROMSECTION") && rec.choose("FROMSECTION", &mut ctx.report) == Some("Yes") {
                ctx.report.drop(
                    "hinge-prop.fiber.from-section.yes",
                    "FROMSECTION \"Yes\"",
                    "auto fiber wall hinges from section are not converted: define explicit fiber data",
                    Some(&name),
                );
                ctx.hold(
                    "hinge property",
                    &name,
                    "hinge-prop.fiber.from-section.yes",
                    format!("hinge property {name}: FROMSECTION Yes"),
                    "auto fiber wall hinges from section are not converted: define explicit fiber data"
                        .into(),
                );
                rec.take_all();
                return;
            }
            let rel_len = rec.take_number("HINGERELLENGTH", &ctx.units, &mut ctx.report);
            if let Some(rl) = rel_len.filter(|&v| (v - 1.0).abs() > 1e-6) {
                ctx.report.note(format!(
                    "hinge property {name}: HINGERELLENGTH {rl} (OSAB integrates fibers over the full wall panel height)"
                ));
            }
            if !ctx.hinges.fiber_props.contains_key(&name) {
                ctx.hinges.fiber_order.push(name.clone());
                ctx.hinges
                    .fiber_props
                    .insert(name.clone(), RawFiberProp { fibers: Vec::new() });
            }
            return;
        }
        if dof == Some("FiberPM2M3") || dof == Some("Parametric Concrete PM2M3") {
            let is_parametric = dof == Some("Parametric Concrete PM2M3");
            ctx.hinges.props.remove(&name);
            ctx.hinges.order.retain(|n| n != &name);
            let from_section = if is_parametric {
                if rec.has("TYPE") {
                    rec.choose("TYPE", &mut ctx.report);
                }
                true
            } else {
                rec.choose("FROMSECTION", &mut ctx.report) == Some("Yes")
            };
            let (units, report) = (&ctx.units, &mut ctx.report);
            let abs_length = rec
                .take_number("HINGELENGTH", units, report)
                .filter(|&v| v > 0.0 && v.is_finite());
            let rel_length = rec
                .take_number("HINGERELLENGTH", units, report)
                .filter(|&v| v > 0.0 && v.is_finite());
            if !ctx.hinges.fiber_frame_props.contains_key(&name) {
                ctx.hinges.fiber_frame_order.push(name.clone());
                ctx.hinges.fiber_frame_props.insert(
                    name.clone(),
                    RawFiberFrameProp {
                        is_parametric,
                        from_section,
                        abs_length,
                        rel_length,
                        fibers: Vec::new(),
                    },
                );
            }
            return;
        }
        let dir = match dof {
            Some("P") => Some(HingeDirection::P),
            Some("V2") => Some(HingeDirection::V2),
            Some("V3") => Some(HingeDirection::V3),
            Some("T") => Some(HingeDirection::T),
            Some("M2") => Some(HingeDirection::M2),
            Some("M3") => Some(HingeDirection::M3),
            _ => None,
        };
        let Some(dir) = dir else {
            ctx.hold(
                "hinge property",
                &name,
                "hinge-prop.dof.interacting",
                format!("hinge property {name}: interacting P-M DOF"),
                "interacting P-M hinges are not converted: the hinges using it are left out".into(),
            );
            rec.take_all();
            return;
        };
        ctx.hinges
            .props
            .get_mut(&name)
            .expect("hinge prop")
            .direction = Some(dir);
    }

    if rec.has("TYPE") {
        let kind = match rec.choose_or_drop("TYPE", &mut ctx.report) {
            Some("Moment-Rotation") => Some(HingeKind::MomentRotation),
            Some("Force-Deformation") => Some(HingeKind::ForceDeformation),
            _ => None,
        };
        let Some(kind) = kind else {
            ctx.hold(
                "hinge property",
                &name,
                "hinge-prop.type.curvature",
                format!("hinge property {name}: moment-curvature type"),
                "moment-curvature hinges are not converted: the hinges using it are left out"
                    .into(),
            );
            rec.take_all();
            return;
        };
        ctx.hinges.props.get_mut(&name).expect("hinge prop").kind = Some(kind);
    }

    if rec.has("BEYONDPOINTE") {
        if let Some(beyond) = rec.choose("BEYONDPOINTE", &mut ctx.report) {
            let b = match beyond {
                "Extrapolate" => BeyondLast::Extrapolate,
                _ => BeyondLast::Zero,
            };
            ctx.hinges
                .props
                .get_mut(&name)
                .expect("hinge prop")
                .beyond_last = b;
        }
    }

    if rec.has("CDPOINTSEXPOSED") {
        if let Some(exposed) = rec.choose("CDPOINTSEXPOSED", &mut ctx.report) {
            ctx.hinges
                .props
                .get_mut(&name)
                .expect("hinge prop")
                .cd_exposed = exposed.eq_ignore_ascii_case("Yes");
        }
    }

    if rec.has("HYSTYPE") {
        let hyst = match rec.choose_or_drop("HYSTYPE", &mut ctx.report) {
            Some("Kinematic") => Some(Hysteresis::Kinematic),
            Some("Takeda") => Some(Hysteresis::Takeda),
            Some("Pivot") => Some(Hysteresis::Pivot),
            Some("Isotropic") => Some(Hysteresis::Isotropic),
            _ => None,
        };
        let Some(hyst) = hyst else {
            ctx.hold(
                "hinge property",
                &name,
                "hinge-prop.hysteresis.other",
                format!("hinge property {name}: unsupported hysteresis type"),
                "only kinematic, Takeda, pivot and isotropic hinge hysteresis rules are converted"
                    .into(),
            );
            rec.take_all();
            return;
        };
        let prop = ctx.hinges.props.get_mut(&name).expect("hinge prop");
        prop.hysteresis = hyst;
    }

    let (units, report) = (&ctx.units, &mut ctx.report);
    let alpha1 = rec.take_number("ALPHA1", units, report);
    let alpha2 = rec.take_number("ALPHA2", units, report);
    let beta1 = rec.take_number("BETA1", units, report);
    let beta2 = rec.take_number("BETA2", units, report);
    let eta = rec.take_number("ETA", units, report);
    if let Some(e) = eta.filter(|&v| v != 0.0) {
        ctx.report.drop(
            "hinge-prop.pivot.eta",
            &format!("hinge property {name}: pivot ETA {e}"),
            "OSAB pivot hysteresis only takes eta 0: the hinges using it are left out",
            Some(&name),
        );
        ctx.hold(
            "hinge property",
            &name,
            "hinge-prop.pivot.eta",
            format!("hinge property {name}: pivot ETA {e}"),
            "OSAB pivot hysteresis only takes eta 0: the hinges using it are left out".into(),
        );
        rec.take_all();
        return;
    }

    let (units, report) = (&ctx.units, &mut ctx.report);
    let msfp = rec.take_number("MOMENTSFP", units, report);
    let msfn = rec.take_number("MOMENTSFN", units, report);
    let rsfp = rec.take_number("ROTATIONSFP", units, report);
    let rsfn = rec.take_number("ROTATIONSFN", units, report);
    let fsfp = rec.take_number("FORCESFP", units, report);
    let fsfn = rec.take_number("FORCESFN", units, report);
    let dsfp = rec.take_number("DISPLSFP", units, report);
    let dsfn = rec.take_number("DISPLSFN", units, report);

    let io = rec.take_number("IO", units, report);
    let ls = rec.take_number("LS", units, report);
    let cp = rec.take_number("CP", units, report);
    let neg_io = rec.take_number("-IO", units, report);
    let neg_ls = rec.take_number("-LS", units, report);
    let neg_cp = rec.take_number("-CP", units, report);

    let p = ctx.hinges.props.get_mut(&name).expect("hinge prop");
    p.pivot.alpha1 = alpha1.or(p.pivot.alpha1);
    p.pivot.alpha2 = alpha2.or(p.pivot.alpha2);
    p.pivot.beta1 = beta1.or(p.pivot.beta1);
    p.pivot.beta2 = beta2.or(p.pivot.beta2);
    p.pivot.eta = eta.or(p.pivot.eta);
    p.moment_sfp = msfp.or(p.moment_sfp);
    p.moment_sfn = msfn.or(p.moment_sfn);
    p.rot_sfp = rsfp.or(p.rot_sfp);
    p.rot_sfn = rsfn.or(p.rot_sfn);
    p.force_sfp = fsfp.or(p.force_sfp);
    p.force_sfn = fsfn.or(p.force_sfn);
    p.disp_sfp = dsfp.or(p.disp_sfp);
    p.disp_sfn = dsfn.or(p.disp_sfn);
    for (k, v) in [("IO", io), ("LS", ls), ("CP", cp)] {
        if let Some(val) = v.filter(|&x| x > 0.0) {
            p.limits.insert(k.to_string(), val);
        }
    }
    for (k, v) in [("IO", neg_io), ("LS", neg_ls), ("CP", neg_cp)] {
        if let Some(val) = v.filter(|&x| x != 0.0) {
            p.neg_limits.insert(k.to_string(), val.abs());
        }
    }
}

pub(super) fn assign(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(2);
    let Some(si) = story_of(ctx, rec) else {
        rec.take_all();
        return;
    };
    let label = rec.pos_text(0).unwrap_or("").to_string();
    let story = ctx.model.stories[si].id.0.clone();
    let Some(&fi) = ctx.geo.frames.get(&(label.clone(), si)) else {
        no_object(ctx, rec, "line");
        rec.take_all();
        return;
    };
    let fid = ctx.model.frames[fi].id.0.clone();
    rec.object = Some(fid.clone());

    if rec.has("HINGEDISTRTYPE") {
        let Some((val, rule)) = rec.option("HINGEDISTRTYPE") else {
            rec.take_all();
            return;
        };
        if val.eq_ignore_ascii_case("Nonlinear Beam Column") {
            let len_type = rec.choose("HINGELENTYPE", &mut ctx.report);
            let (units, report) = (&ctx.units, &mut ctx.report);
            let len_rel = rec
                .take_number("HINGELENREL", units, report)
                .filter(|&v| v > 0.0 && v.is_finite());
            let len_abs = rec
                .take_number("HINGELENABS", units, report)
                .filter(|&v| v > 0.0 && v.is_finite());
            let prop = rec.take_text("HINGEPROP").map(str::to_string);
            if !ctx.hinges.nbc_assigns.contains_key(&fi) {
                ctx.hinges.nbc_order.push(fi);
            }
            let entry = ctx.hinges.nbc_assigns.entry(fi).or_default();
            match len_type {
                Some("Abs") => entry.len_abs = len_abs,
                _ => {
                    if len_rel.is_some() {
                        entry.len_rel = len_rel;
                    }
                    if len_abs.is_some() {
                        entry.len_abs = len_abs;
                    }
                }
            }
            if prop.is_some() {
                entry.prop = prop;
            }
            return;
        }
        match rule.map(|r| r.status) {
            Some(crate::rules::Status::Map) => {}
            Some(crate::rules::Status::Ignore(reason)) => {
                ctx.report.ignore(rule.unwrap().id, reason, 1);
                rec.take_all();
                return;
            }
            Some(s) => {
                let what = format!("HINGEDISTRTYPE \"{val}\"");
                let effect = s.effect().unwrap_or_default();
                ctx.report
                    .drop(rule.unwrap().id, &what, &effect, Some(&fid));
                rec.take_all();
                return;
            }
            None => {
                rec.unknown_value_dropped("HINGEDISTRTYPE", val, &mut ctx.report);
                rec.take_all();
                return;
            }
        }
    }
    let loc = if rec.has("LOCATIONTYPE") {
        let Some(v) = rec.choose_or_drop("LOCATIONTYPE", &mut ctx.report) else {
            rec.take_all();
            return;
        };
        Some(v.to_string())
    } else {
        None
    };
    let prop = rec.take_text("HINGEPROP").map(str::to_string);
    let place = match loc.as_deref() {
        Some("IEndOffset") => rec
            .take_number("DISTANCE", &ctx.units, &mut ctx.report)
            .map(Place::FromI),
        Some("JEndOffset") => rec
            .take_number("DISTANCE", &ctx.units, &mut ctx.report)
            .map(Place::FromJ),
        _ => rec
            .take_number("RDISTANCE", &ctx.units, &mut ctx.report)
            .map(Place::Share),
    };
    rec.choose("LENGTHOWTYPE", &mut ctx.report);
    match (prop, place) {
        (Some(prop_name), Some(place)) => {
            if !ctx.uses_held("hinge property", &prop_name, &fid) {
                ctx.hinges.assigns.push((fi, prop_name, place));
            }
        }
        (Some(prop_name), None) => {
            if let Some(nbc) = ctx.hinges.nbc_assigns.get_mut(&fi) {
                nbc.prop = Some(prop_name);
            } else {
                ctx.report.drop(
                    "hinge-assign.no-distance",
                    &format!("frame {label} ({story}) hinge {prop_name}"),
                    "a hinge assignment without a distance: left out",
                    Some(&fid),
                );
            }
        }
        (None, _) => {}
    }
}

pub(super) fn overwrite(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(2);
    let Some(si) = story_of(ctx, rec) else {
        rec.take_all();
        return;
    };
    let label = rec.pos_text(0).unwrap_or("").to_string();
    let Some(&fi) = ctx.geo.frames.get(&(label, si)) else {
        no_object(ctx, rec, "line");
        rec.take_all();
        return;
    };
    let fid = ctx.model.frames[fi].id.0.clone();
    rec.object = Some(fid);

    let subdivide = rec
        .take_yes("AUTOSUBDIVIDE", &mut ctx.report)
        .unwrap_or(true);
    let rel_len = rec
        .take_number("AUTOSUBDIVIDERELLENGTH", &ctx.units, &mut ctx.report)
        .unwrap_or(0.02);
    rec.choose("AUTOSUBDIVIDEHINGELENOW", &mut ctx.report);
    rec.choose("DONOTDROPLOAD", &mut ctx.report);
    let ratio = rec
        .take_number("LIMITINGNEGSTIFFRATIO", &ctx.units, &mut ctx.report)
        .unwrap_or(0.1);

    let neg_limit = if ratio > 0.0 && ratio.is_finite() {
        let relative_length = if subdivide && rel_len > 0.0 && rel_len <= 1.0 && rel_len.is_finite()
        {
            Some(rel_len)
        } else {
            None
        };
        Some(NegativeLimit {
            ratio,
            relative_length,
        })
    } else {
        None
    };
    ctx.hinges.overwrites.insert(fi, neg_limit);
}

fn neg_limit_eq(a: &Option<NegativeLimit>, b: &Option<NegativeLimit>) -> bool {
    match (a, b) {
        (None, None) => true,
        (Some(x), Some(y)) => {
            (x.ratio - y.ratio).abs() <= 1e-12 * x.ratio.max(y.ratio).max(1.0)
                && match (x.relative_length, y.relative_length) {
                    (None, None) => true,
                    (Some(rx), Some(ry)) => (rx - ry).abs() <= 1e-12 * rx.max(ry).max(1.0),
                    _ => false,
                }
        }
        _ => false,
    }
}

pub(super) fn finish(ctx: &mut Ctx) {
    let order = std::mem::take(&mut ctx.hinges.order);
    let mut props = std::mem::take(&mut ctx.hinges.props);
    let assigns = std::mem::take(&mut ctx.hinges.assigns);
    let overwrites = std::mem::take(&mut ctx.hinges.overwrites);
    let mut built = HashMap::new();

    for name in order {
        if ctx.is_held("hinge property", &name) {
            continue;
        }
        let Some(mut raw) = props.remove(&name) else {
            continue;
        };
        let Some(direction) = raw.direction else {
            ctx.report.drop(
                "hinge-prop.incomplete",
                &format!("hinge property {name} without a valid DOF"),
                "left out",
                Some(&name),
            );
            continue;
        };
        let (f_pos, d_pos, f_neg, d_neg) = match raw.kind {
            Some(HingeKind::ForceDeformation) => (
                raw.force_sfp.unwrap_or(1.0),
                raw.disp_sfp.unwrap_or(1.0),
                raw.force_sfn.or(raw.force_sfp).unwrap_or(1.0),
                raw.disp_sfn.or(raw.disp_sfp).unwrap_or(1.0),
            ),
            _ => (
                raw.moment_sfp.unwrap_or(1.0),
                raw.rot_sfp.unwrap_or(1.0),
                raw.moment_sfn.or(raw.moment_sfp).unwrap_or(1.0),
                raw.rot_sfn.or(raw.rot_sfp).unwrap_or(1.0),
            ),
        };
        let dropped_cd = if raw.cd_exposed {
            false
        } else {
            raw.pos.remove(&2).is_some() | raw.neg.remove(&2).is_some()
        };
        let points: Vec<[f64; 2]> = raw
            .pos
            .values()
            .map(|&[d, f]| [d * d_pos, f * f_pos])
            .collect();
        if points.len() < 2 {
            ctx.report.drop(
                "hinge-prop.incomplete",
                &format!("hinge property {name} needs at least two positive points"),
                "left out",
                Some(&name),
            );
            continue;
        }
        let neg_pts: Vec<[f64; 2]> = raw
            .neg
            .values()
            .map(|&[d, f]| [-d * d_neg, -f * f_neg])
            .collect();
        let negative = if neg_pts.len() >= 2 && neg_pts != points {
            Some(neg_pts)
        } else {
            None
        };
        let pivot = if raw.hysteresis == Hysteresis::Pivot {
            match (
                raw.pivot.alpha1,
                raw.pivot.alpha2,
                raw.pivot.beta1,
                raw.pivot.beta2,
            ) {
                (Some(alpha1), Some(alpha2), Some(beta1), Some(beta2)) => Some(PivotParams {
                    alpha1,
                    alpha2,
                    beta1,
                    beta2,
                    eta: 0.0,
                }),
                _ => {
                    ctx.report.drop(
                        "hinge-prop.pivot.incomplete",
                        &format!("hinge property {name}: pivot hysteresis without all four alpha/beta parameters"),
                        "left out",
                        Some(&name),
                    );
                    continue;
                }
            }
        } else {
            None
        };
        let limits: BTreeMap<String, f64> = raw
            .limits
            .into_iter()
            .map(|(k, v)| (k, v * d_pos))
            .collect();
        if dropped_cd {
            ctx.report.drop(
                super::rules::HINGE_CD_POINT.0,
                &format!(
                    "hinge property {name}: CD/-CD backbone point with CDPOINTSEXPOSED not Yes"
                ),
                super::rules::HINGE_CD_POINT.1,
                Some(&name),
            );
        }
        let asym: Vec<&str> = ["IO", "LS", "CP"]
            .into_iter()
            .filter(|&k| {
                raw.neg_limits.get(k).is_some_and(|&nv| {
                    let neg_scaled = nv * d_neg;
                    match limits.get(k) {
                        Some(&pos_scaled) => {
                            (neg_scaled - pos_scaled).abs()
                                > 1e-9 * pos_scaled.max(neg_scaled).max(1.0)
                        }
                        None => true,
                    }
                })
            })
            .collect();
        if !asym.is_empty() {
            ctx.report.drop(
                super::rules::HINGE_LIMITS_ASYMMETRIC.0,
                &format!(
                    "hinge property {name}: negative deformation limits ({}) differ from positive limits",
                    asym.join(", ")
                ),
                super::rules::HINGE_LIMITS_ASYMMETRIC.1,
                Some(&name),
            );
        }
        let is_bending = matches!(direction, HingeDirection::M2 | HingeDirection::M3);
        let negative_limit = if is_bending {
            let mut chosen: Option<Option<NegativeLimit>> = None;
            let mut conflicted = false;
            for &(fi, ref prop_name, _) in &assigns {
                if prop_name != &name {
                    continue;
                }
                let eff = overwrites
                    .get(&fi)
                    .cloned()
                    .unwrap_or(Some(DEFAULT_NEG_LIMIT));
                match &chosen {
                    None => chosen = Some(eff),
                    Some(prev) if !neg_limit_eq(prev, &eff) => {
                        conflicted = true;
                    }
                    _ => {}
                }
            }
            if conflicted {
                ctx.report.drop(
                    super::rules::HINGE_OVERWRITE_CONFLICT.0,
                    &format!(
                        "hinge property {name}: frames using it have different negative-stiffness overwrites"
                    ),
                    super::rules::HINGE_OVERWRITE_CONFLICT.1,
                    Some(&name),
                );
            }
            chosen.unwrap_or(Some(DEFAULT_NEG_LIMIT))
        } else {
            None
        };
        built.insert(name.clone(), ());
        ctx.model.hinge_properties.push(HingeProperty {
            id: Id(name),
            kind: raw.kind,
            direction,
            relative: HingeRelative::default(),
            yield_values: None,
            points,
            negative,
            beyond_last: raw.beyond_last,
            hysteresis: raw.hysteresis,
            pivot,
            negative_limit,
            limits,
            ..HingeProperty::default()
        });
    }

    let mut offsets: Option<HashMap<Id, [f64; 2]>> = None;
    for (fi, prop_name, place) in assigns {
        if built.contains_key(&prop_name) {
            if ctx.geo.removed_frames.contains(&fi) {
                continue;
            }
            match share(ctx, &mut offsets, fi, place) {
                Ok(at) => ctx.model.frames[fi].hinges.push(FrameHinge {
                    property: Id(prop_name),
                    at,
                    yield_values: None,
                }),
                Err(fid) => ctx.report.drop(
                    "hinge-assign.outside",
                    "hinges outside the clear length of their frame",
                    "left out",
                    Some(&fid),
                ),
            }
        } else if ctx.hinges.fiber_frame_props.contains_key(&prop_name) {
            ctx.hinges.fiber_frame_assigns.push((fi, prop_name, place));
        }
    }

    if !ctx.model.hinge_properties.is_empty() {
        ctx.report
            .count("hinge properties", ctx.model.hinge_properties.len());
    }
}

/// Resolve `FiberPM2M3` and `Parametric Concrete PM2M3` column hinges after `wall_fibers::finish`
/// has populated nonlinear curves on all referenced materials.
pub(super) fn finish_fiber_frames(ctx: &mut Ctx) {
    let order = std::mem::take(&mut ctx.hinges.fiber_frame_order);
    let mut props = std::mem::take(&mut ctx.hinges.fiber_frame_props);
    let user_assigns = std::mem::take(&mut ctx.hinges.fiber_frame_assigns);
    let nbc_order = std::mem::take(&mut ctx.hinges.nbc_order);
    let mut nbc_assigns = std::mem::take(&mut ctx.hinges.nbc_assigns);

    if order.is_empty() && user_assigns.is_empty() && nbc_order.is_empty() {
        return;
    }

    let node_pos: HashMap<Id, [f64; 3]> = ctx
        .model
        .nodes
        .iter()
        .map(|n| (n.id.clone(), [n.x, n.y, n.z]))
        .collect();
    let frame_len = |model: &Model, fi: usize| -> Option<f64> {
        let f = model.frames.get(fi)?;
        let a = node_pos.get(&f.nodes[0])?;
        let b = node_pos.get(&f.nodes[1])?;
        let d = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
        (d > 0.0 && d.is_finite()).then_some(d)
    };
    let mat_has_nonlinear = |model: &Model, mat_id: &str| -> bool {
        model
            .materials
            .iter()
            .find(|m| m.id.0 == mat_id)
            .is_some_and(|m| m.nonlinear.is_some())
    };

    let unique_param = unique_parametric_name(&order, &props).map(str::to_string);

    // Collect all candidate assignments per property: (frame_idx, at, override_abs_length).
    let mut offsets: Option<HashMap<Id, [f64; 2]>> = None;
    let mut by_prop: HashMap<String, Vec<(usize, f64, Option<f64>)>> = HashMap::new();
    for (fi, prop_name, place) in user_assigns {
        if ctx.geo.removed_frames.contains(&fi) {
            continue;
        }
        match share(ctx, &mut offsets, fi, place) {
            Ok(at) => by_prop.entry(prop_name).or_default().push((fi, at, None)),
            Err(fid) => ctx.report.drop(
                "hinge-assign.outside",
                "hinges outside the clear length of their frame",
                "left out",
                Some(&fid),
            ),
        }
    }

    let mut fallback_notes: BTreeMap<(String, String), usize> = BTreeMap::new();
    for fi in nbc_order {
        if ctx.geo.removed_frames.contains(&fi) {
            continue;
        }
        let Some(nbc) = nbc_assigns.remove(&fi) else {
            continue;
        };
        let fid = ctx.model.frames[fi].id.0.clone();
        let Some(raw_prop) = nbc.prop else {
            ctx.report.drop(
                "hinge-assign.unknown-prop",
                &format!("frame {fid}: Nonlinear Beam Column without HINGEPROP"),
                "no hinge property named: column stays elastic",
                Some(&fid),
            );
            continue;
        };
        let resolved_prop = if props.contains_key(&raw_prop) {
            raw_prop
        } else if let Some(ref u) = unique_param {
            *fallback_notes.entry((raw_prop, u.clone())).or_default() += 1;
            u.clone()
        } else {
            ctx.report.drop(
                "hinge-assign.unknown-prop",
                &format!("frame {fid}: hinge property {raw_prop} not found"),
                "unknown hinge property: column stays elastic",
                Some(&fid),
            );
            continue;
        };
        let Some(len) = frame_len(&ctx.model, fi) else {
            continue;
        };
        let (lp, r) = if let Some(rel) = nbc.len_rel.filter(|&v| v > 0.0 && v < 1.0) {
            (rel * len, rel)
        } else if let Some(abs) = nbc.len_abs.filter(|&v| v > 0.0 && v < len) {
            (abs, abs / len)
        } else {
            ctx.report.drop(
                "hinge-prop.fiber-frame.no-length",
                &format!("frame {fid}: Nonlinear Beam Column missing valid hinge length"),
                "no valid hinge length: column stays elastic",
                Some(&fid),
            );
            continue;
        };
        let at1 = 0.5 * r;
        let at2 = 1.0 - 0.5 * r;
        let list = by_prop.entry(resolved_prop).or_default();
        list.push((fi, at1, Some(lp)));
        list.push((fi, at2, Some(lp)));
    }
    for ((raw_p, resolved_p), count) in fallback_notes {
        let noun = if count == 1 { "column" } else { "columns" };
        ctx.report.note(format!(
            "Nonlinear Beam Column hinge property {raw_p} not defined by name; resolved to unique parametric column hinge {resolved_p} on {count} {noun}"
        ));
    }

    let mut used_ids: HashSet<String> = ctx
        .model
        .hinge_properties
        .iter()
        .map(|p| p.id.0.clone())
        .chain(ctx.model.hinge_rules.iter().map(|r| r.id.0.clone()))
        .collect();
    let mut added_props = 0usize;
    let mut added_rules = 0usize;
    let mut any_fiber_frame_assigned = false;

    for name in order {
        if ctx.is_held("hinge property", &name) {
            continue;
        }
        let Some(raw) = props.remove(&name) else {
            continue;
        };
        let assigns = by_prop.remove(&name).unwrap_or_default();

        if !raw.from_section {
            // Listed FiberPM2M3 property.
            if raw.fibers.is_empty() {
                continue;
            }
            let missing_curve = raw
                .fibers
                .iter()
                .find(|f| !mat_has_nonlinear(&ctx.model, &f.material.0))
                .map(|f| f.material.0.clone());
            if let Some(mat_name) = missing_curve {
                if assigns.is_empty() {
                    ctx.report.drop(
                        "hinge-prop.fiber-frame.no-curve",
                        &format!(
                            "fiber-frame hinge {name}: material {mat_name} has no nonlinear curve"
                        ),
                        "no hinge is made; columns stay elastic",
                        Some(&name),
                    );
                } else {
                    let mut seen = HashSet::new();
                    for &(fi, _, _) in &assigns {
                        if seen.insert(fi) {
                            let fid = ctx.model.frames[fi].id.0.clone();
                            ctx.report.drop(
                                "hinge-prop.fiber-frame.no-curve",
                                &format!("fiber-frame hinge {name}: material {mat_name} has no nonlinear curve"),
                                "no hinge is made; column stays elastic",
                                Some(&fid),
                            );
                        }
                    }
                }
                continue;
            }

            if assigns.is_empty() {
                if let Some(lp) = raw.abs_length {
                    let prop_id = unique_id(&mut used_ids, &name, "L");
                    ctx.model.hinge_properties.push(HingeProperty {
                        id: Id(prop_id),
                        kind: Some(HingeKind::FiberFrame),
                        behaviour: HingeBehaviour::Backbone,
                        actions: vec![HingeDirection::P, HingeDirection::M2, HingeDirection::M3],
                        length: Some(lp),
                        section: Some(FiberFrameSection {
                            rectangle: None,
                            fibers: raw.fibers,
                        }),
                        ..HingeProperty::default()
                    });
                    added_props += 1;
                }
                continue;
            }

            // Group assigned frames by distinct hinge length (within 0.1%).
            let mut groups: Vec<(f64, Vec<(usize, f64)>)> = Vec::new();
            for (fi, at, override_lp) in assigns {
                let fid = ctx.model.frames[fi].id.0.clone();
                let lp = override_lp.or(raw.abs_length).or_else(|| {
                    raw.rel_length
                        .and_then(|r| frame_len(&ctx.model, fi).map(|l| r * l))
                });
                let Some(lp) = lp.filter(|&v| v > 0.0 && v.is_finite()) else {
                    ctx.report.drop(
                        "hinge-prop.fiber-frame.no-length",
                        &format!("fiber-frame hinge {name}: no hinge length"),
                        "no hinge is made; column stays elastic",
                        Some(&fid),
                    );
                    continue;
                };
                if let Some((_, list)) = groups
                    .iter_mut()
                    .find(|(gl, _)| (lp - *gl).abs() <= 1e-3 * gl.max(lp))
                {
                    list.push((fi, at));
                } else {
                    groups.push((lp, vec![(fi, at)]));
                }
            }

            for (gi, (lp, list)) in groups.into_iter().enumerate() {
                let prop_id = if gi == 0 && !used_ids.contains(&name) {
                    used_ids.insert(name.clone());
                    name.clone()
                } else {
                    unique_id(&mut used_ids, &name, "L")
                };
                ctx.model.hinge_properties.push(HingeProperty {
                    id: Id(prop_id.clone()),
                    kind: Some(HingeKind::FiberFrame),
                    behaviour: HingeBehaviour::Backbone,
                    actions: vec![HingeDirection::P, HingeDirection::M2, HingeDirection::M3],
                    length: Some(lp),
                    section: Some(FiberFrameSection {
                        rectangle: None,
                        fibers: raw.fibers.clone(),
                    }),
                    ..HingeProperty::default()
                });
                added_props += 1;
                for (fi, at) in list {
                    ctx.model.frames[fi].hinges.push(FrameHinge {
                        property: Id(prop_id.clone()),
                        at,
                        yield_values: None,
                    });
                    any_fiber_frame_assigned = true;
                }
            }
            continue;
        }

        // From-section FiberPM2M3 or Parametric Concrete PM2M3: build HingeRule(s) with
        // {"from": "section"} for b, h, concrete and typed steel, cover, bars, bars_out_of_concrete: true.
        struct RuleGroup {
            lp: f64,
            bars: ConcreteColumnBars,
            assigns: Vec<(usize, f64)>,
        }
        let mut groups: Vec<RuleGroup> = Vec::new();
        let mut rejected_frames: HashSet<usize> = HashSet::new();
        let mut converted_frames: HashSet<usize> = HashSet::new();

        for (fi, at, override_lp) in assigns {
            if rejected_frames.contains(&fi) {
                continue;
            }
            let fid = ctx.model.frames[fi].id.0.clone();
            let sec_id = ctx.model.frames[fi].section.clone();
            let conc_id = ctx.model.frames[fi].material.0.clone();

            let Some((b, h)) = rect_section_dims(&ctx.model, &sec_id) else {
                rejected_frames.insert(fi);
                ctx.report.drop(
                    "hinge-prop.fiber-frame.no-section",
                    &format!(
                        "fiber-frame hinge {name}: section {} is not a rectangle with column bars",
                        sec_id.0
                    ),
                    "no hinge is made; column stays elastic",
                    Some(&fid),
                );
                continue;
            };
            let Some(bars) = ctx.concrete_sections.get(&sec_id.0).cloned() else {
                rejected_frames.insert(fi);
                ctx.report.drop(
                    "hinge-prop.fiber-frame.no-section",
                    &format!(
                        "fiber-frame hinge {name}: section {} has no rectangular column bar layout",
                        sec_id.0
                    ),
                    "no hinge is made; column stays elastic",
                    Some(&fid),
                );
                continue;
            };
            if 2.0 * bars.cover_center >= b.min(h) {
                rejected_frames.insert(fi);
                ctx.report.drop(
                    "hinge-prop.fiber-frame.no-section",
                    &format!(
                        "fiber-frame hinge {name}: bar cover exceeds half of section {}",
                        sec_id.0
                    ),
                    "no hinge is made; column stays elastic",
                    Some(&fid),
                );
                continue;
            }
            if !mat_has_nonlinear(&ctx.model, &conc_id) {
                rejected_frames.insert(fi);
                ctx.report.drop(
                    "hinge-prop.fiber-frame.no-curve",
                    &format!("fiber-frame hinge {name}: concrete material {conc_id} has no nonlinear curve"),
                    "no hinge is made; column stays elastic",
                    Some(&fid),
                );
                continue;
            }
            if !mat_has_nonlinear(&ctx.model, &bars.steel) {
                rejected_frames.insert(fi);
                ctx.report.drop(
                    "hinge-prop.fiber-frame.no-curve",
                    &format!(
                        "fiber-frame hinge {name}: rebar material {} has no nonlinear curve",
                        bars.steel
                    ),
                    "no hinge is made; column stays elastic",
                    Some(&fid),
                );
                continue;
            }
            let lp = override_lp.or(raw.abs_length).or_else(|| {
                raw.rel_length
                    .and_then(|r| frame_len(&ctx.model, fi).map(|l| r * l))
            });
            let Some(lp) = lp.filter(|&v| v > 0.0 && v.is_finite()) else {
                rejected_frames.insert(fi);
                ctx.report.drop(
                    "hinge-prop.fiber-frame.no-length",
                    &format!("fiber-frame hinge {name}: no hinge length"),
                    "no hinge is made; column stays elastic",
                    Some(&fid),
                );
                continue;
            };

            converted_frames.insert(fi);
            if let Some(g) = groups.iter_mut().find(|g| {
                (lp - g.lp).abs() <= 1e-3 * g.lp.max(lp)
                    && g.bars.steel == bars.steel
                    && g.bars.count == bars.count
                    && (g.bars.bar_area - bars.bar_area).abs()
                        <= 1e-6 * g.bars.bar_area.max(bars.bar_area)
                    && (g.bars.cover_center - bars.cover_center).abs()
                        <= 1e-6 * g.bars.cover_center.max(bars.cover_center)
            }) {
                g.assigns.push((fi, at));
            } else {
                groups.push(RuleGroup {
                    lp,
                    bars,
                    assigns: vec![(fi, at)],
                });
            }
        }

        for (gi, g) in groups.into_iter().enumerate() {
            let rule_id = if gi == 0 && !used_ids.contains(&name) {
                used_ids.insert(name.clone());
                name.clone()
            } else {
                unique_id(&mut used_ids, &name, "L")
            };
            ctx.model.hinge_rules.push(HingeRule {
                id: Id(rule_id.clone()),
                kind: HingeKind::FiberFrame,
                behaviour: HingeBehaviour::Backbone,
                direction: None,
                capacity: None,
                over: None,
                horizontal: None,
                layout: None,
                thickness: None,
                vertical: None,
                strips: None,
                concrete: None,
                steel: None,
                bars_out_of_concrete: None,
                actions: vec![HingeDirection::P, HingeDirection::M2, HingeDirection::M3],
                length: Some(g.lp),
                section: Some(FiberFrameSectionRule {
                    rectangle: Some(FiberFrameRectRule {
                        b: Some(RuleValue::From(RuleSource {
                            from: "section".into(),
                        })),
                        h: Some(RuleValue::From(RuleSource {
                            from: "section".into(),
                        })),
                        concrete: Some(RuleValue::From(RuleSource {
                            from: "section".into(),
                        })),
                        steel: Some(RuleValue::Typed(Id(g.bars.steel))),
                        cover: Some(g.bars.cover_center),
                        bars: Some(FiberFrameBars {
                            area: g.bars.bar_area,
                            count: g.bars.count,
                        }),
                        fibers: None,
                        bars_out_of_concrete: Some(true),
                    }),
                    fibers: Vec::new(),
                }),
            });
            added_rules += 1;
            for (fi, at) in g.assigns {
                ctx.model.frames[fi].hinges.push(FrameHinge {
                    property: Id(rule_id.clone()),
                    at,
                    yield_values: None,
                });
                any_fiber_frame_assigned = true;
            }
        }

        if raw.is_parametric && !converted_frames.is_empty() {
            ctx.report.warn(
                "hinge-prop.parametric-pmm",
                &format!("parametric column hinge {name}"),
                "made from the section's fibers; its own strengths, backbone and degradation are not used",
                converted_frames.len(),
            );
        }
    }

    if added_props > 0 {
        ctx.report.count("hinge properties", added_props);
    }
    if added_rules > 0 {
        ctx.report.count("hinge rules", added_rules);
    }

    // Fiber-frame hinge damping (F3e):
    // - With explicit `"KO"` (initial stiffness), write `"fibers": "initial"` on every nonlinear
    //   direct history that has Rayleigh damping because a missing choice defaults to tangent
    //   stiffness for fiber-frame hinges (wall fibers keep their initial default either way).
    // - `"KT"`, `"K0"` (digit zero, read as `"KT"` by the source), and a missing option
    //   leave `fibers` omitted, and note only if a history explicitly overrides `fibers` to
    //   `"initial"`.
    if any_fiber_frame_assigned {
        if ctx.options.hinge_damping.as_deref() == Some("KO") {
            for c in &mut ctx.model.history_cases {
                if c.nonlinear.unwrap_or(false)
                    && c.kind == osab_solver::model::history::HistoryType::Direct
                {
                    if let Some(r) = c.damping.as_mut().and_then(|d| d.rayleigh.as_mut()) {
                        r.fibers = Some(FiberDamping::Initial);
                    }
                }
            }
        } else if matches!(
            ctx.options.hinge_damping.as_deref(),
            None | Some("KT") | Some("K0")
        ) {
            let non_tangent = non_tangent_fiber_frame_histories(&ctx.model);
            if !non_tangent.is_empty() {
                let list = if non_tangent.len() <= 5 {
                    non_tangent.join(", ")
                } else {
                    format!(
                        "{}, ... ({} cases)",
                        non_tangent[..5].join(", "),
                        non_tangent.len()
                    )
                };
                ctx.report.note(format!(
                    "fiber-frame hinges: source damps hinges with tangent stiffness, while history {list} sets damping.rayleigh.fibers to \"initial\""
                ));
            }
        }
    }
}

fn non_tangent_fiber_frame_histories(model: &Model) -> Vec<String> {
    model
        .history_cases
        .iter()
        .filter(|c| c.nonlinear.unwrap_or(false))
        .filter(|c| {
            c.damping
                .as_ref()
                .and_then(|d| d.rayleigh.as_ref())
                .is_some_and(|r| matches!(r.fibers, Some(FiberDamping::Initial)))
        })
        .map(|c| c.id.0.clone())
        .collect()
}

fn unique_id(used: &mut HashSet<String>, base: &str, tag: &str) -> String {
    if !used.contains(base) {
        used.insert(base.to_string());
        return base.to_string();
    }
    let mut n = 2usize;
    loop {
        let cand = format!("{base}_{tag}{n}");
        if !used.contains(&cand) {
            used.insert(cand.clone());
            return cand;
        }
        n += 1;
    }
}

fn share(
    ctx: &Ctx,
    offsets: &mut Option<HashMap<Id, [f64; 2]>>,
    fi: usize,
    place: Place,
) -> Result<f64, String> {
    let f = &ctx.model.frames[fi];
    let fid = f.id.0.clone();
    let d = match place {
        Place::Share(at) => return Ok(at),
        Place::FromI(d) => (true, d),
        Place::FromJ(d) => (false, d),
    };
    let map = offsets.get_or_insert_with(|| {
        let mut clone = ctx.model.clone();
        if !ctx.geo.removed_frames.is_empty() {
            let mut k = 0usize;
            clone.frames.retain(|_| {
                let keep = !ctx.geo.removed_frames.contains(&k);
                k += 1;
                keep
            });
        }
        let resolved =
            osab_mesh::section::resolve(&clone).unwrap_or(std::borrow::Cow::Borrowed(&clone));
        let offs = resolved.end_offsets();
        resolved
            .frames
            .iter()
            .zip(offs)
            .map(|(fr, o)| (fr.id.clone(), o))
            .collect()
    });
    let a = ctx.model.nodes.iter().find(|n| n.id == f.nodes[0]);
    let b = ctx.model.nodes.iter().find(|n| n.id == f.nodes[1]);
    let (Some(a), Some(b)) = (a, b) else {
        return Err(fid);
    };
    let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2) + (b.z - a.z).powi(2)).sqrt();
    let [ei, ej] = map.get(&f.id).copied().unwrap_or([0.0, 0.0]);
    let clear = len - ei - ej;
    if !clear.is_finite() || clear <= 0.0 {
        return Err(fid);
    }
    let raw = if d.0 { d.1 / clear } else { 1.0 - d.1 / clear };
    if !raw.is_finite() || !(-1e-9..=1.0 + 1e-9).contains(&raw) {
        return Err(fid);
    }
    Ok(raw.clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model_with_fiber_damping(fibers: Option<&str>) -> Model {
        let mut rayleigh = serde_json::json!({
            "mass": 0.1,
            "stiffness": 0.001
        });
        if let Some(f) = fibers {
            rayleigh["fibers"] = serde_json::json!(f);
        }
        let json = serde_json::json!({
            "version": 5,
            "materials": [],
            "sections": [],
            "nodes": [],
            "history_cases": [{
                "id": "EQ1",
                "type": "direct",
                "nonlinear": true,
                "loads": [],
                "steps": { "count": 10, "dt": 0.01 },
                "damping": { "rayleigh": rayleigh }
            }]
        });
        serde_json::from_value(json).unwrap()
    }

    #[test]
    fn fiber_frame_damping_note_triggers_only_for_explicit_initial() {
        assert!(non_tangent_fiber_frame_histories(&model_with_fiber_damping(None)).is_empty());
        assert!(
            non_tangent_fiber_frame_histories(&model_with_fiber_damping(Some("tangent")))
                .is_empty()
        );
        assert_eq!(
            non_tangent_fiber_frame_histories(&model_with_fiber_damping(Some("initial"))),
            vec!["EQ1".to_string()]
        );
    }
}
