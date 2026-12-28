//! Nonlinear material curves (`MATERIAL` stress-strain, hysteresis, limits) and fiber wall hinge
//! assignments (`HINGEAREAASSIGN` and `AREAWALLHINGEREINF`).

use std::collections::{BTreeMap, HashMap, HashSet};

use osab_solver::axes::{add, area_axes, dot, scale, sub};
use osab_solver::model::hinges::shortest_f64;
use osab_solver::model::{
    AreaHinge, Events, FiberWallLayout, HingeBehaviour, HingeDirection, HingeKind, HingeProperty,
    Material, MaterialPivot, MaterialRule, MaterialType, NonlinearMaterial, StrainLimits,
    WallReinforcement,
};
use osab_solver::Id;
use serde_json::{json, Map, Value};

use super::import::Ctx;
use super::objects::{no_object, story_of};
use crate::rules::Rec;

/// psi -> kPa factor (kPa per psi), matching the concrete tension peak `ft = 7.5 * sqrt(f'c_psi)` psi.
const KPA_PER_PSI: f64 = 6.894_757_293_168;

/// The Pivot parameters of a material whose text leaves them out.
pub(crate) const DEFAULT_PIVOT_ALPHA: f64 = 10.0;
pub(crate) const DEFAULT_PIVOT_BETA: f64 = 0.7;

#[derive(Default)]
pub(super) struct WallFibers {
    materials: HashMap<String, RawMaterialNonlinear>,
    /// Area indices assigned a fiber wall hinge (`HINGEAREAASSIGN ... WALLPM3OPTION "Fiber"`).
    hinges: HashSet<usize>,
    /// Area indices assigned a named `FiberPM3` hinge property (`HINGEAREAASSIGN ... HINGEPROP "..."`).
    named_hinges: HashMap<usize, String>,
    /// Area indices with `AREAWALLHINGEREINF` records.
    reinf: HashMap<usize, RawWallReinf>,
}

#[derive(Default)]
struct RawMaterialNonlinear {
    has_any: bool,
    hyst_type: Option<String>,
    ss_type: Option<String>,
    energy_factor: Option<f64>,
    strain_at_fc: Option<f64>,
    strain_at_ultimate: Option<f64>,
    strain_at_hardening: Option<f64>,
    strain_at_max_stress: Option<f64>,
    strain_at_rupture: Option<f64>,
    final_slope: Option<f64>,
    alpha1: Option<f64>,
    alpha2: Option<f64>,
    beta1: Option<f64>,
    beta2: Option<f64>,
    eta: Option<f64>,
    io_t: Option<f64>,
    ls_t: Option<f64>,
    cp_t: Option<f64>,
    io_c: Option<f64>,
    ls_c: Option<f64>,
    cp_c: Option<f64>,
    /// Raw `(STRAIN, STRESS)` user curve records before scaling by `(f_ref / E, f_ref)`.
    raw_points: Vec<[f64; 2]>,
}

#[derive(Default)]
struct RawWallReinf {
    uniform: bool,
    specified: bool,
    vertical: Option<f64>,
    horizontal: Option<f64>,
    steel: Option<String>,
}

/// Reference stress `f_ref` used to scale ETABS user stress-strain records:
/// `strain = STRAIN * (f_ref / E)` and `stress = STRESS * f_ref`.
pub(crate) fn material_f_ref(mat: &Material) -> f64 {
    match mat.kind {
        Some(MaterialType::Concrete) => mat.fc.filter(|&v| v > 0.0).unwrap_or(mat.e),
        Some(MaterialType::Steel) => mat.fy.filter(|&v| v > 0.0).unwrap_or(mat.e),
        _ => mat.fc.or(mat.fy).filter(|&v| v > 0.0).unwrap_or(mat.e),
    }
}

/// Read nonlinear curve, hysteresis, pivot and limit keys from a `MATERIAL` record.
pub(super) fn material_keys(ctx: &mut Ctx, rec: &mut Rec, name: &str) {
    let hyst = rec.option("HYSTYPE").map(|(v, _)| v.to_string());
    let ss = rec.option("SSTYPE").map(|(v, _)| v.to_string());

    let (units, report) = (&ctx.units, &mut ctx.report);
    let energy = rec.take_number("ENERGYDEGFACT", units, report);
    let strain_fc = rec.take_number("STRAINATFC", units, report);
    let strain_ult = rec.take_number("STRAINATULTIMATE", units, report);
    let strain_hard = rec.take_number("STRAINATHARDENING", units, report);
    let strain_max = rec.take_number("STRAINATMAXSTRESS", units, report);
    let strain_rup = rec.take_number("STRAINATRUPTURE", units, report);
    let final_slope = rec.take_number("FINALSLOPE", units, report);

    let alpha1 = rec.take_number("ALPHA1", units, report);
    let alpha2 = rec.take_number("ALPHA2", units, report);
    let beta1 = rec.take_number("BETA1", units, report);
    let beta2 = rec.take_number("BETA2", units, report);
    let eta = rec.take_number("ETA", units, report);

    let io_t = rec.take_number("IOTENSION", units, report);
    let ls_t = rec.take_number("LSTENSION", units, report);
    let cp_t = rec.take_number("CPTENSION", units, report);
    let io_c = rec.take_number("IOCOMPRESSION", units, report);
    let ls_c = rec.take_number("LSCOMPRESSION", units, report);
    let cp_c = rec.take_number("CPCOMPRESSION", units, report);

    let strain = rec.take_number("STRAIN", units, report);
    let stress = rec.take_number("STRESS", units, report);
    let point_id = rec.take_text("POINTID").is_some();

    let any = hyst.is_some()
        || ss.is_some()
        || energy.is_some()
        || strain_fc.is_some()
        || strain_ult.is_some()
        || strain_hard.is_some()
        || strain_max.is_some()
        || strain_rup.is_some()
        || final_slope.is_some()
        || alpha1.is_some()
        || alpha2.is_some()
        || beta1.is_some()
        || beta2.is_some()
        || eta.is_some()
        || io_t.is_some()
        || ls_t.is_some()
        || cp_t.is_some()
        || io_c.is_some()
        || ls_c.is_some()
        || cp_c.is_some()
        || strain.is_some()
        || stress.is_some()
        || point_id;
    if !any {
        return;
    }

    let entry = ctx
        .wall_fibers
        .materials
        .entry(name.to_string())
        .or_default();
    entry.has_any = true;
    if let Some(v) = hyst {
        entry.hyst_type = Some(v);
    }
    if let Some(v) = ss {
        entry.ss_type = Some(v);
    }
    if let Some(v) = energy {
        entry.energy_factor = Some(v);
    }
    if let Some(v) = strain_fc {
        entry.strain_at_fc = Some(v);
    }
    if let Some(v) = strain_ult {
        entry.strain_at_ultimate = Some(v);
    }
    if let Some(v) = strain_hard {
        entry.strain_at_hardening = Some(v);
    }
    if let Some(v) = strain_max {
        entry.strain_at_max_stress = Some(v);
    }
    if let Some(v) = strain_rup {
        entry.strain_at_rupture = Some(v);
    }
    if let Some(v) = final_slope {
        entry.final_slope = Some(v);
    }
    if let Some(v) = alpha1 {
        entry.alpha1 = Some(v);
    }
    if let Some(v) = alpha2 {
        entry.alpha2 = Some(v);
    }
    if let Some(v) = beta1 {
        entry.beta1 = Some(v);
    }
    if let Some(v) = beta2 {
        entry.beta2 = Some(v);
    }
    if let Some(v) = eta {
        entry.eta = Some(v);
    }
    if let Some(v) = io_t {
        entry.io_t = Some(v);
    }
    if let Some(v) = ls_t {
        entry.ls_t = Some(v);
    }
    if let Some(v) = cp_t {
        entry.cp_t = Some(v);
    }
    if let Some(v) = io_c {
        entry.io_c = Some(v);
    }
    if let Some(v) = ls_c {
        entry.ls_c = Some(v);
    }
    if let Some(v) = cp_c {
        entry.cp_c = Some(v);
    }
    if let (Some(e), Some(s)) = (strain, stress) {
        entry.raw_points.push([e, s]);
    }
}

/// `HINGEAREAASSIGN` in `AREA HINGE ASSIGNMENTS`.
pub(super) fn area_hinge_assign(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(2);
    let Some(si) = story_of(ctx, rec) else {
        rec.take_all();
        return;
    };
    let label = rec.pos_text(0).unwrap_or("").to_string();
    let Some(&ai) = ctx.geo.areas_on.get(&(label, si)) else {
        no_object(ctx, rec, "area");
        rec.take_all();
        return;
    };
    let aid = ctx.model.areas[ai].id.0.clone();
    rec.object = Some(aid);
    if let Some(prop) = rec.take_text("HINGEPROP").map(|s| s.to_string()) {
        ctx.wall_fibers.named_hinges.insert(ai, prop);
    } else if rec.has("WALLPM3OPTION")
        && rec.choose("WALLPM3OPTION", &mut ctx.report) == Some("Fiber")
    {
        ctx.wall_fibers.hinges.insert(ai);
    }
}

/// `AREAWALLHINGEREINF` in `AREA ASSIGNS`.
pub(super) fn area_wall_reinf(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(2);
    let Some(si) = story_of(ctx, rec) else {
        rec.take_all();
        return;
    };
    let label = rec.pos_text(0).unwrap_or("").to_string();
    let Some(&ai) = ctx.geo.areas_on.get(&(label, si)) else {
        no_object(ctx, rec, "area");
        rec.take_all();
        return;
    };
    let aid = ctx.model.areas[ai].id.0.clone();
    rec.object = Some(aid);

    let mut reinf_type: Option<&str> = None;
    if rec.has("WALLHINGEREINFTYPE") {
        let chosen = rec.choose("WALLHINGEREINFTYPE", &mut ctx.report);
        reinf_type = chosen;
    }
    let vert = rec.take_number("VERTREBARRATIO", &ctx.units, &mut ctx.report);
    let horz = rec.take_number("HORZREBARRATIO", &ctx.units, &mut ctx.report);
    let steel = rec.take_text("REBARMATFLEXURE").map(|s| s.to_string());

    let entry = ctx.wall_fibers.reinf.entry(ai).or_default();
    match reinf_type {
        Some("UNIFORMREBARPERCENT") => entry.uniform = true,
        None if rec
            .record
            .tokens
            .iter()
            .any(|t| t.as_str() == "SPECIFIEDREBARLAYOUT") =>
        {
            entry.specified = true;
        }
        _ => {}
    }
    if let Some(v) = vert {
        entry.vertical = Some(v);
    }
    if let Some(h) = horz {
        entry.horizontal = Some(h);
    }
    if let Some(s) = steel {
        entry.steel = Some(s);
    }
}

/// Resolve fiber wall reinforcement on areas and nonlinear curves on materials.
pub(super) fn finish(ctx: &mut Ctx) {
    let mut wall_materials: HashSet<String> = HashSet::new();

    // 0. Attach named `FiberPM3` listed-fiber properties and assignments (`HINGEAREAASSIGN ... HINGEPROP`).
    let fiber_props = ctx.hinges.take_fiber_props();
    let named_hinges = std::mem::take(&mut ctx.wall_fibers.named_hinges);
    if !fiber_props.is_empty() || !named_hinges.is_empty() {
        let node_pos: HashMap<Id, [f64; 3]> = ctx
            .model
            .nodes
            .iter()
            .map(|n| (n.id.clone(), [n.x, n.y, n.z]))
            .collect();
        let area_widths: Vec<Option<f64>> = ctx
            .model
            .areas
            .iter()
            .map(|a| {
                if a.nodes.len() < 4 {
                    return None;
                }
                let pts: Vec<[f64; 3]> = a
                    .nodes
                    .iter()
                    .filter_map(|id| node_pos.get(id).copied())
                    .collect();
                if pts.len() < 4 {
                    return None;
                }
                let axis = area_axes(&pts, 0.0)[0];
                let centre = scale(add(pts[0], pts[2]), 0.5);
                let w = dot(sub(pts[0], centre), axis).abs() * 2.0;
                (w > 0.0 && w.is_finite()).then_some(w)
            })
            .collect();

        let mut assigned_by_prop: HashMap<String, Vec<usize>> = HashMap::new();
        let mut sorted_named: Vec<(usize, String)> = named_hinges.into_iter().collect();
        sorted_named.sort_by_key(|(ai, _)| *ai);
        for (ai, prop_name) in sorted_named {
            if ctx.geo.removed_areas.contains(&ai) || ctx.is_held("hinge property", &prop_name) {
                continue;
            }
            assigned_by_prop.entry(prop_name).or_default().push(ai);
        }

        let mut used_ids: HashSet<String> = ctx
            .model
            .hinge_properties
            .iter()
            .map(|p| p.id.0.clone())
            .collect();
        let mut added_fiber_props = 0usize;

        for (name, raw) in fiber_props {
            if ctx.is_held("hinge property", &name) || raw.fibers.is_empty() {
                continue;
            }
            let areas = assigned_by_prop.remove(&name).unwrap_or_default();
            let mut missing_mat = false;
            for f in &raw.fibers {
                if ctx.uses_held("material", &f.material.0, &name)
                    || !ctx.materials.contains_key(&f.material.0)
                {
                    missing_mat = true;
                    break;
                }
            }
            if missing_mat {
                continue;
            }

            if areas.is_empty() {
                let max_abs_x = raw.fibers.iter().map(|f| f.x.abs()).fold(0.0_f64, f64::max);
                if max_abs_x <= 0.0 {
                    continue;
                }
                for f in &raw.fibers {
                    wall_materials.insert(f.material.0.clone());
                }
                used_ids.insert(name.clone());
                ctx.model.hinge_properties.push(HingeProperty {
                    id: Id(name),
                    kind: Some(HingeKind::FiberWall),
                    behaviour: HingeBehaviour::Backbone,
                    layout: Some(FiberWallLayout::Listed),
                    width: Some(2.0 * max_abs_x),
                    fibers: raw.fibers,
                    ..HingeProperty::default()
                });
                added_fiber_props += 1;
                continue;
            }

            // Group assigned areas by panel width within 0.1% so every wall passes width validation.
            let mut width_groups: Vec<(f64, Vec<usize>)> = Vec::new();
            for ai in areas {
                let Some(w) = area_widths.get(ai).copied().flatten() else {
                    continue;
                };
                if let Some((_, list)) = width_groups
                    .iter_mut()
                    .find(|(gw, _)| (w - *gw).abs() <= 1e-3 * gw.max(w))
                {
                    list.push(ai);
                } else {
                    width_groups.push((w, vec![ai]));
                }
            }
            for (gi, (w, group_areas)) in width_groups.into_iter().enumerate() {
                let prop_id = if gi == 0 && !used_ids.contains(&name) {
                    name.clone()
                } else {
                    let mut suffix = gi + 1;
                    loop {
                        let cand = format!("{name}_w{suffix}");
                        if !used_ids.contains(&cand) {
                            break cand;
                        }
                        suffix += 1;
                    }
                };
                used_ids.insert(prop_id.clone());
                for f in &raw.fibers {
                    wall_materials.insert(f.material.0.clone());
                }
                ctx.model.hinge_properties.push(HingeProperty {
                    id: Id(prop_id.clone()),
                    kind: Some(HingeKind::FiberWall),
                    behaviour: HingeBehaviour::Backbone,
                    layout: Some(FiberWallLayout::Listed),
                    width: Some(w),
                    fibers: raw.fibers.clone(),
                    ..HingeProperty::default()
                });
                added_fiber_props += 1;
                for ai in group_areas {
                    ctx.model.areas[ai].hinges.push(AreaHinge {
                        property: Id(prop_id.clone()),
                        at: None,
                    });
                }
            }
        }
        if added_fiber_props > 0 {
            ctx.report.count("hinge properties", added_fiber_props);
        }
    }

    // 1. Attach wall_reinforcement (or Even FiberWall hinge when paired with HORZREBARRATIO)
    //    and data-only V2 horizontal shear reinforcement entries (F2).
    let mut reinf_entries: Vec<(usize, RawWallReinf)> = std::mem::take(&mut ctx.wall_fibers.reinf)
        .into_iter()
        .collect();
    reinf_entries.sort_by_key(|(ai, _)| *ai);

    let mut used_ids: HashSet<String> = ctx
        .model
        .hinge_properties
        .iter()
        .map(|p| p.id.0.clone())
        .collect();
    let mut even_wall_props: HashMap<(u64, u64, String, String), Id> = HashMap::new();
    let mut horz_props: HashMap<u64, Id> = HashMap::new();
    let mut added_reinf_props = 0usize;
    let mut horz_wall_count = 0usize;

    for (ai, raw) in reinf_entries {
        if ctx.geo.removed_areas.contains(&ai) {
            continue;
        }
        let valid_horz = raw
            .horizontal
            .filter(|&h| h.is_finite() && (0.0..1.0).contains(&h));

        if !raw.specified
            && raw.uniform
            && ctx.model.areas[ai].hinges.is_empty()
            && ctx.wall_fibers.hinges.contains(&ai)
        {
            let aid = ctx.model.areas[ai].id.0.clone();
            let sec_id = ctx.model.areas[ai].section.clone();
            let sec_info = ctx
                .model
                .area_section(&sec_id)
                .map(|s| (s.material.clone(), s.thickness));
            if let Some((conc_id, thickness)) = sec_info.filter(|(c, _)| !c.0.is_empty()) {
                if let Some(steel) = raw.steel.as_ref().filter(|s| !s.is_empty()) {
                    if !ctx.uses_held("material", steel, &aid) && ctx.materials.contains_key(steel)
                    {
                        if let Some(vert) = raw.vertical.filter(|&v| v > 0.0) {
                            wall_materials.insert(conc_id.0.clone());
                            wall_materials.insert(steel.clone());
                            if valid_horz.is_some() {
                                // An area cannot carry both wall_reinforcement and hinges; use an
                                // Even FiberWall hinge property so the data-only V2 entry sits
                                // beside it in areas[].hinges.
                                let key = (
                                    thickness.to_bits(),
                                    vert.to_bits(),
                                    conc_id.0.clone(),
                                    steel.clone(),
                                );
                                let prop_id = even_wall_props
                                    .entry(key)
                                    .or_insert_with(|| {
                                        let base = format!("WALL-FIBER-{}", shortest_f64(vert));
                                        let mut cand = base.clone();
                                        let mut k = 2usize;
                                        while !used_ids.insert(cand.clone()) {
                                            cand = format!("{base}-{k}");
                                            k += 1;
                                        }
                                        let id = Id(cand);
                                        ctx.model.hinge_properties.push(HingeProperty {
                                            id: id.clone(),
                                            kind: Some(HingeKind::FiberWall),
                                            behaviour: HingeBehaviour::Backbone,
                                            layout: Some(FiberWallLayout::Even),
                                            thickness: Some(thickness),
                                            vertical: Some(vert),
                                            concrete: Some(conc_id.clone()),
                                            steel: Some(Id(steel.clone())),
                                            ..HingeProperty::default()
                                        });
                                        added_reinf_props += 1;
                                        id
                                    })
                                    .clone();
                                ctx.model.areas[ai].hinges.push(AreaHinge {
                                    property: prop_id,
                                    at: None,
                                });
                            } else {
                                ctx.model.areas[ai].wall_reinforcement = Some(WallReinforcement {
                                    vertical: Some(vert),
                                    concrete: Some(conc_id),
                                    steel: Some(Id(steel.clone())),
                                    fibers: None,
                                    bars_out_of_concrete: None,
                                });
                            }
                        }
                    }
                }
            }
        }

        // F2: HORZREBARRATIO -> capacity-only V2 data-only entry (one per distinct ratio).
        if let Some(h) = valid_horz {
            let prop_id = horz_props
                .entry(h.to_bits())
                .or_insert_with(|| {
                    let base = format!("WALL-V2-HORZ-{}", shortest_f64(h));
                    let mut cand = base.clone();
                    let mut k = 2usize;
                    while !used_ids.insert(cand.clone()) {
                        cand = format!("{base}-{k}");
                        k += 1;
                    }
                    let id = Id(cand);
                    ctx.model.hinge_properties.push(HingeProperty {
                        id: id.clone(),
                        kind: Some(HingeKind::Single),
                        behaviour: HingeBehaviour::Capacity,
                        direction: HingeDirection::V2,
                        has_direction: true,
                        horizontal: Some(h),
                        capacity: None,
                        ..HingeProperty::default()
                    });
                    added_reinf_props += 1;
                    id
                })
                .clone();
            ctx.model.areas[ai].hinges.push(AreaHinge {
                property: prop_id,
                at: None,
            });
            horz_wall_count += 1;
        }
    }
    if added_reinf_props > 0 {
        ctx.report.count("hinge properties", added_reinf_props);
    }
    if horz_wall_count > 0 {
        let n_ratios = horz_props.len();
        ctx.report.note(format!(
            "HORZREBARRATIO: the horizontal bar {} of {} wall{} {} kept as data ({} value{}); no check is made from it",
            if horz_wall_count == 1 { "ratio" } else { "ratios" },
            horz_wall_count,
            if horz_wall_count == 1 { "" } else { "s" },
            if horz_wall_count == 1 { "is" } else { "are" },
            n_ratios,
            if n_ratios == 1 { "" } else { "s" },
        ));
    }

    // 2. Build NonlinearMaterial for materials referenced by fiber walls or fiber-frame hinges.
    wall_materials.extend(
        ctx.hinges
            .fiber_frame_materials(&ctx.model, &ctx.concrete_sections),
    );
    let raw_mats = std::mem::take(&mut ctx.wall_fibers.materials);
    for mat in &mut ctx.model.materials {
        let Some(raw) = raw_mats.get(&mat.id.0).filter(|r| r.has_any) else {
            continue;
        };
        if !wall_materials.contains(&mat.id.0) {
            ctx.report.ignore(
                "material.nonlinear",
                "nonlinear material curve on a material with no fiber wall: not converted",
                1,
            );
            continue;
        }

        let name = mat.id.0.clone();
        let Some(hyst) = resolve_hysteresis(raw, mat.kind, &name, &mut ctx.report) else {
            continue;
        };
        let pivot = if hyst == MaterialRule::Pivot {
            if let Some(e) = raw.eta.filter(|&v| v != 0.0) {
                ctx.report.drop(
                    "material.nonlinear.pivot.eta",
                    &format!("material {name}: pivot ETA {e}"),
                    "OSAB pivot hysteresis only takes eta 0: material nonlinear curve left out",
                    Some(&name),
                );
                continue;
            }
            Some(MaterialPivot {
                alpha1: raw.alpha1.unwrap_or(DEFAULT_PIVOT_ALPHA),
                alpha2: raw.alpha2.unwrap_or(DEFAULT_PIVOT_ALPHA),
                beta1: raw.beta1.unwrap_or(DEFAULT_PIVOT_BETA),
                beta2: raw.beta2.unwrap_or(DEFAULT_PIVOT_BETA),
                eta: raw.eta,
            })
        } else {
            None
        };
        let energy_factor = if hyst == MaterialRule::Concrete {
            raw.energy_factor
        } else {
            None
        };

        let Some((points, from)) = resolve_curve(raw, mat, &name, &mut ctx.report) else {
            continue;
        };
        let limits = resolve_limits(raw);

        mat.nonlinear = Some(NonlinearMaterial {
            points,
            from,
            hysteresis: hyst,
            energy_factor,
            pivot,
            limits,
        });
    }

    // 3. Turn events off on every nonlinear static case when the model has fiber walls (C1).
    let has_fiber_walls = ctx.model.areas.iter().any(|a| {
        ctx.model
            .area_section(&a.section)
            .is_some_and(|s| ctx.model.area_has_fiber_wall(a, s))
    });
    if has_fiber_walls {
        let mut count = 0usize;
        for case in &mut ctx.model.load_cases {
            if let Some(nl) = case.nonlinear.as_mut() {
                nl.events = Some(Events::Off);
                count += 1;
            }
        }
        if count > 0 {
            let noun = if count == 1 { "case" } else { "cases" };
            ctx.report.note(format!(
                "fiber walls present: events turned off on {count} nonlinear static {noun}"
            ));
        }
    }
}

fn resolve_hysteresis(
    raw: &RawMaterialNonlinear,
    kind: Option<MaterialType>,
    name: &str,
    report: &mut crate::report::Report,
) -> Option<MaterialRule> {
    match raw.hyst_type.as_deref() {
        Some("Concrete") => Some(MaterialRule::Concrete),
        Some("Kinematic") => Some(MaterialRule::Kinematic),
        Some("Takeda") => Some(MaterialRule::Takeda),
        Some("Isotropic") => Some(MaterialRule::Isotropic),
        Some("Pivot") => Some(MaterialRule::Pivot),
        Some(other) => {
            report.drop(
                "material.nonlinear.hysteresis.unsupported",
                &format!("material {name} (HYSTYPE \"{other}\")"),
                &format!(
                    "{other} material hysteresis is not supported by OSAB: material nonlinear curve left out"
                ),
                Some(name),
            );
            None
        }
        None => Some(match kind {
            Some(MaterialType::Concrete) => MaterialRule::Concrete,
            _ => MaterialRule::Kinematic,
        }),
    }
}

type CurvePoints = (Vec<[f64; 2]>, Option<Map<String, Value>>);

fn resolve_curve(
    raw: &RawMaterialNonlinear,
    mat: &Material,
    name: &str,
    report: &mut crate::report::Report,
) -> Option<CurvePoints> {
    match raw.ss_type.as_deref() {
        Some("User") => {
            if raw.raw_points.len() < 2 || mat.e <= 0.0 {
                report.drop(
                    "material.nonlinear.points.incomplete",
                    &format!("material {name}: user curve has fewer than 2 points"),
                    "user material curve is incomplete: material nonlinear curve left out",
                    Some(name),
                );
                return None;
            }
            let f_ref = material_f_ref(mat);
            let e_scale = f_ref / mat.e;
            let mut pts: Vec<[f64; 2]> = raw
                .raw_points
                .iter()
                .map(|&[se, sf]| [se * e_scale, sf * f_ref])
                .collect();
            pts.sort_by(|a, b| a[0].total_cmp(&b[0]));
            Some((pts, None))
        }
        Some("Mander") => mander_concrete(raw, mat, name, report),
        Some("Simple") => simple_steel(raw, mat, name, report),
        Some(other) => {
            report.drop(
                "material.nonlinear.curve.unsupported",
                &format!("material {name} (SSTYPE \"{other}\")"),
                &format!("curve type {other} is not known: material nonlinear curve left out"),
                Some(name),
            );
            None
        }
        None => {
            report.drop(
                "material.nonlinear.curve.unsupported",
                &format!("material {name}: missing SSTYPE"),
                "material has no stress-strain curve type: material nonlinear curve left out",
                Some(name),
            );
            None
        }
    }
}

/// The unconfined Mander concrete stress-strain curve.
fn mander_concrete(
    raw: &RawMaterialNonlinear,
    mat: &Material,
    name: &str,
    report: &mut crate::report::Report,
) -> Option<CurvePoints> {
    let e = mat.e;
    let fc = mat.fc.filter(|&v| v > 0.0);
    let eps0 = raw.strain_at_fc.filter(|&v| v > 0.0);
    let eps_u = raw.strain_at_ultimate.filter(|&v| v > 0.0);
    let (Some(fc), Some(eps0), Some(eps_u)) = (fc, eps0, eps_u) else {
        report.drop(
            "material.nonlinear.curve.unsupported",
            &format!("material {name}: Mander concrete missing fc, STRAINATFC or STRAINATULTIMATE"),
            "incomplete Mander concrete parameters: material nonlinear curve left out",
            Some(name),
        );
        return None;
    };
    let e_sec = fc / eps0;
    if e <= e_sec || eps_u <= eps0 {
        report.drop(
            "material.nonlinear.curve.unsupported",
            &format!("material {name}: invalid Mander concrete parameters"),
            "invalid Mander concrete parameters: material nonlinear curve left out",
            Some(name),
        );
        return None;
    }
    let final_slope = raw.final_slope.unwrap_or(-0.1);
    let sf = if final_slope.abs() > 0.0 {
        final_slope.abs()
    } else {
        0.1
    };

    let r = e / (e - e_sec);
    let f_mander = |eps: f64| -> f64 {
        let x = eps / eps0;
        fc * (x * r) / (r - 1.0 + x.powf(r))
    };

    // Compression knots (negative, from 0 outward): K1..K4, optional K5, K6, optional K7.
    let eps1 = 0.2 * fc / e;
    let s1 = -0.2 * fc;
    let eps2 = eps1 + (eps0 - eps1) / 3.0;
    let s2 = -f_mander(eps2);
    let eps3 = eps1 + 2.0 * (eps0 - eps1) / 3.0;
    let s3 = -f_mander(eps3);
    let s4 = -fc;
    let eps5 = 0.5 * (eps0 + eps_u);
    let s5 = -f_mander(eps5);
    let s6 = -f_mander(eps_u);

    let keep_k5 = (s5 - 0.5 * (s4 + s6)).abs() > 1e-9 * fc;
    let (prev_eps, prev_s) = if keep_k5 { (eps5, s5) } else { (eps0, s4) };
    let slope_to_k6 = (s6 - prev_s) / (-eps_u - (-prev_eps));
    let target_fall = -sf * e;
    let s7 = -0.001 * fc;
    let keep_k7 = s6 < s7 && ((slope_to_k6 - target_fall) / (sf * e)).abs() > 1e-9;

    // Tension knots: peak ft = 7.5 * sqrt(fc_psi) psi, falling slope always -0.1 * E.
    let ft = 7.5 * (fc * KPA_PER_PSI).sqrt();
    let eps_cr = ft / e;
    let eps_t0 = 11.0 * ft / e;

    let mut points = Vec::with_capacity(10);
    if keep_k7 {
        let eps7 = eps_u + (-s6 - 0.001 * fc) / (sf * e);
        points.push([-eps7, s7]);
    }
    points.push([-eps_u, s6]);
    if keep_k5 {
        points.push([-eps5, s5]);
    }
    points.push([-eps0, s4]);
    points.push([-eps3, s3]);
    points.push([-eps2, s2]);
    points.push([-eps1, s1]);
    points.push([0.0, 0.0]);
    points.push([eps_cr, ft]);
    points.push([eps_t0, 0.0]);

    let mut from = Map::new();
    from.insert("curve".into(), json!("mander"));
    from.insert("fc".into(), json!(fc));
    from.insert("strain_at_fc".into(), json!(eps0));
    from.insert("strain_at_ultimate".into(), json!(eps_u));
    from.insert("final_slope".into(), json!(final_slope));
    Some((points, Some(from)))
}

/// The Simple rebar/steel stress-strain curve, 11 knots.
fn simple_steel(
    raw: &RawMaterialNonlinear,
    mat: &Material,
    name: &str,
    report: &mut crate::report::Report,
) -> Option<CurvePoints> {
    let e = mat.e;
    let fy = mat.fy.filter(|&v| v > 0.0);
    let eps_sh = raw.strain_at_hardening.filter(|&v| v > 0.0);
    let is_structural_steel = raw.strain_at_max_stress.is_some() || raw.strain_at_rupture.is_some();
    let eps_u = raw
        .strain_at_ultimate
        .or(raw.strain_at_max_stress)
        .filter(|&v| v > 0.0);
    let (Some(fy), Some(eps_sh), Some(eps_u)) = (fy, eps_sh, eps_u) else {
        report.drop(
            "material.nonlinear.curve.unsupported",
            &format!(
                "material {name}: Simple steel missing fy, STRAINATHARDENING or ultimate strain"
            ),
            "incomplete Simple steel parameters: material nonlinear curve left out",
            Some(name),
        );
        return None;
    };
    let fu = mat.fu.filter(|&v| v >= fy).unwrap_or(fy);
    let eps_y = fy / e;
    if e <= 0.0 || eps_sh <= eps_y || eps_u <= eps_sh {
        report.drop(
            "material.nonlinear.curve.unsupported",
            &format!("material {name}: invalid Simple steel parameters"),
            "invalid Simple steel parameters: material nonlinear curve left out",
            Some(name),
        );
        return None;
    }
    let final_slope = raw.final_slope.unwrap_or(-0.1);
    let sf = if final_slope.abs() > 0.0 {
        final_slope.abs()
    } else {
        0.1
    };
    let eps_r = if is_structural_steel {
        raw.strain_at_rupture
            .filter(|&v| v > eps_u)
            .unwrap_or(1.2 * eps_u)
    } else {
        1.2 * eps_u
    };

    let t1 = 1.0 / 3.0;
    let t2 = 2.0 / 3.0;
    let p1 = [eps_sh + t1 * t1 * (eps_u - eps_sh), fy + t1 * (fu - fy)];
    let p2 = [eps_sh + t2 * t2 * (eps_u - eps_sh), fy + t2 * (fu - fy)];
    let p_ult = [eps_u, fu];
    let s_rup = (fu - sf * e * (eps_r - eps_u)).max(0.001 * fu);
    let p_rup = [eps_r, s_rup];

    let pos = [[eps_y, fy], p1, p2, p_ult, p_rup];
    let mut points = Vec::with_capacity(11);
    for &[eps, sig] in pos.iter().rev() {
        points.push([-eps, -sig]);
    }
    points.push([0.0, 0.0]);
    points.extend_from_slice(&pos);

    let mut from = Map::new();
    from.insert("curve".into(), json!("simple"));
    from.insert("fy".into(), json!(fy));
    from.insert("fu".into(), json!(fu));
    from.insert("strain_at_hardening".into(), json!(eps_sh));
    if is_structural_steel {
        from.insert("strain_at_max_stress".into(), json!(eps_u));
        from.insert("strain_at_rupture".into(), json!(eps_r));
    } else {
        from.insert("strain_at_ultimate".into(), json!(eps_u));
    }
    from.insert("final_slope".into(), json!(final_slope));
    Some((points, Some(from)))
}

fn resolve_limits(raw: &RawMaterialNonlinear) -> Option<BTreeMap<Id, StrainLimits>> {
    let mut map = BTreeMap::new();
    for (name, t, c) in [
        ("IO", raw.io_t, raw.io_c),
        ("LS", raw.ls_t, raw.ls_c),
        ("CP", raw.cp_t, raw.cp_c),
    ] {
        let tension = t.filter(|&v| v > 0.0);
        let compression = c.filter(|&v| v > 0.0).map(|v| -v);
        if tension.is_some() || compression.is_some() {
            map.insert(
                Id(name.to_string()),
                StrainLimits {
                    compression,
                    tension,
                },
            );
        }
    }
    (!map.is_empty()).then_some(map)
}
