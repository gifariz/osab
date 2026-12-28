//! Checks of the nonlinear fields (file format 2): gap and hook laws on links, one-sided springs, nonlinear
//! static cases and cases on a nonlinear case's stiffness. They run after every other check, so a model
//! without these fields gives the same first message as before.

use super::{bad, unique, Index};
use crate::model::monitors::Measure;
use crate::model::{
    FrameKind, HingeProperty, Hysteresis, Id, LawKind, LinkLaw, LoadCase, LoadPattern, Model,
    NonlinearCase, OneSided, LAW_DIRECTIONS, LINK_DIRECTIONS, ONE_SIDED_AREA, ONE_SIDED_JOINT,
    ONE_SIDED_LINE,
};
use crate::Error;
use std::collections::{BTreeMap, HashSet};

/// "ux, uy and uz", "u2 and u3", "u3".
fn listed(names: &[&str]) -> String {
    match names {
        [] => String::new(),
        [one] => (*one).to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// One spring's (or spring property's) one-sided directions: each one this version accepts, with a
/// stiffness above 0. `what` names the spring for messages; `stiffness` gives a direction's stiffness
/// (None for a direction the spring does not have).
fn check_one_sided(
    what: &str,
    one_sided: &BTreeMap<String, OneSided>,
    accepted: &[&str],
    stiffness: impl Fn(&str) -> Option<f64>,
) -> Result<(), Error> {
    for name in one_sided.keys() {
        let Some(k) = stiffness(name) else {
            return bad(format!(
                "{what}: one-sided {name} is not a direction of this spring"
            ));
        };
        if !accepted.contains(&name.as_str()) {
            return bad(format!(
                "{what}: {name} cannot be one-sided: this version takes one-sided {}",
                listed(accepted)
            ));
        }
        // Spring stiffnesses are numbers of 0 or more (checked before).
        if k <= 0.0 {
            return bad(format!(
                "{what}: one-sided {name} needs a stiffness above 0 in {name}"
            ));
        }
    }
    Ok(())
}

/// A multilinear elastic law's points: two or more, finite, deformations strictly increasing, one at (0, 0).
fn check_points(property: &Id, name: &str, points: &[[f64; 2]]) -> Result<(), Error> {
    let what = format!("link property {property}: the {name} multilinear law");
    if points.len() < 2 {
        return bad(format!("{what} needs two points or more"));
    }
    if points.iter().flatten().any(|x| !x.is_finite()) {
        return bad(format!("{what}: its points must be numbers"));
    }
    if points.windows(2).any(|w| w[1][0] <= w[0][0]) {
        return bad(format!(
            "{what}: the deformations of its points must increase from one point to the next"
        ));
    }
    if !points.iter().any(|p| p[0] == 0.0 && p[1] == 0.0) {
        return bad(format!(
            "{what} needs a point at (0, 0): no force without deformation"
        ));
    }
    Ok(())
}

/// A plastic law (file format 5): a hysteresis rule (a pivot's numbers given, positive, eta 0), no stiffness
/// or opening, and a backbone: points of both signs through (0, 0), deformations increasing, each force on
/// its side's sign or zero, the first point off zero on each side with a force (the laws' module asks the same).
fn check_plastic(property: &Id, name: &str, law: &LinkLaw) -> Result<(), Error> {
    let what = format!("link property {property}: the {name} plastic law");
    let Some(rule) = law.hysteresis else {
        return bad(format!(
            "{what} needs its hysteresis: kinematic, isotropic, takeda or pivot"
        ));
    };
    match (rule, law.pivot) {
        (Hysteresis::Pivot, None) => {
            return bad(format!(
                "{what} needs its pivot numbers (alpha1, alpha2, beta1, beta2)"
            ))
        }
        (Hysteresis::Pivot, Some(p)) => {
            if [p.alpha1, p.alpha2, p.beta1, p.beta2]
                .iter()
                .any(|v| !(v.is_finite() && *v > 0.0))
            {
                return bad(format!(
                    "{what}: its pivot alphas and betas must be numbers above 0"
                ));
            }
            if p.eta != 0.0 {
                return bad(format!(
                    "{what}: pivot eta {} is not taken: this version takes eta 0 only",
                    p.eta
                ));
            }
        }
        (_, Some(_)) => {
            return bad(format!(
                "{what} has pivot numbers: only the pivot hysteresis has them"
            ))
        }
        (_, None) => {}
    }
    let mesh_hinge = property.0.starts_with("~hinge");
    if (!mesh_hinge && law.stiffness != 0.0) || law.opening != 0.0 {
        return bad(format!(
            "{what} has a stiffness or opening: a plastic law has points only (its linear stiffness is the \
             direction's stiffness)"
        ));
    }
    let points = &law.points;
    if points.iter().flatten().any(|x| !x.is_finite()) {
        return bad(format!("{what}: its points must be numbers"));
    }
    if points.windows(2).any(|w| w[1][0] <= w[0][0]) {
        return bad(format!(
            "{what}: the deformations of its points must increase from one point to the next"
        ));
    }
    let Some(zero) = points.iter().position(|p| p[0] == 0.0 && p[1] == 0.0) else {
        return bad(format!(
            "{what} needs a point at (0, 0): no force without deformation"
        ));
    };
    if zero == 0 || zero + 1 == points.len() {
        return bad(format!(
            "{what} needs points on both sides of (0, 0) (a negative and a positive deformation)"
        ));
    }
    if points[..zero].iter().any(|p| p[1] > 0.0) || points[zero + 1..].iter().any(|p| p[1] < 0.0) {
        return bad(format!(
            "{what}: a force on the other side's sign (negative deformations take forces of 0 or less, \
             positive ones 0 or more)"
        ));
    }
    if points[zero - 1][1] == 0.0 || points[zero + 1][1] == 0.0 {
        return bad(format!(
            "{what}: the first point on each side of (0, 0) needs a force"
        ));
    }
    Ok(())
}

/// One side of a hinge property's B-C-D-E points: at least two points (B and C), finite, B's
/// deformation read as 0, deformations non-decreasing (C strictly past B), forces >= 0 with B > 0.
/// A vertical drop (same deformation as the previous point) must fall downward and leave room for the
/// next point past its `1e-3` width.
fn check_hinge_side(
    id: &Id,
    side: &str,
    raw: &[[f64; 2]],
    allow_negative: bool,
) -> Result<(), Error> {
    let what = format!("hinge property {id}: {side}");
    if raw.len() < 2 {
        return bad(format!("{what} needs at least two points (B and C)"));
    }
    if raw.iter().flatten().any(|v| !v.is_finite()) {
        return bad(format!("{what}: points must be numbers"));
    }
    // Negative side may be given as positive magnitudes (like `points`) or as signed negative values.
    let negate = allow_negative && raw[0][1] < 0.0;
    let pts: Vec<[f64; 2]> = if negate {
        if raw.iter().any(|p| p[0] > 0.0 || p[1] > 0.0) {
            return bad(format!(
                "{what}: mixed signs (give magnitudes >= 0, or all negative values)"
            ));
        }
        raw.iter().map(|p| [-p[0], -p[1]]).collect()
    } else {
        if raw.iter().any(|p| p[0] < 0.0 || p[1] < 0.0) {
            return bad(format!("{what}: deformations and forces must be 0 or more"));
        }
        raw.to_vec()
    };
    if pts[0][1] <= 0.0 {
        return bad(format!("{what}: point B must have a force above 0"));
    }
    if pts[1][0] <= 0.0 {
        return bad(format!(
            "{what}: point C must have a plastic deformation above 0"
        ));
    }
    // An absolute B deformation is read as 0; check subsequent points from there.
    let mut prev_d = 0.0;
    let mut prev_f = pts[0][1];
    let mut just_dropped = false;
    for (k, p) in pts.iter().enumerate().skip(1) {
        if p[0] < prev_d {
            return bad(format!(
                "{what}: deformations must not decrease (point {} at {} is below {})",
                k + 1,
                p[0],
                prev_d
            ));
        }
        if p[0] == prev_d {
            if just_dropped {
                return bad(format!(
                    "{what}: two vertical drops at the same deformation ({})",
                    p[0]
                ));
            }
            if !(p[1] < prev_f) {
                return bad(format!(
                    "{what}: a vertical drop at {} must fall to a lower force (got {} from {})",
                    p[0], p[1], prev_f
                ));
            }
            just_dropped = true;
            prev_f = p[1];
        } else {
            if just_dropped && p[0] <= prev_d * (1.0 + 1e-3) {
                return bad(format!(
                    "{what}: point after vertical drop at {} must be past {}",
                    prev_d,
                    prev_d * (1.0 + 1e-3)
                ));
            }
            just_dropped = false;
            prev_d = p[0];
            prev_f = p[1];
        }
    }
    Ok(())
}

/// A nonlinear static case's fields beyond a4's: none unknown, `tolerance` (above 0; part C3) and
/// `iterations` (each 1 or more; part C2).
fn check_settled_static(case: &Id, nl: &NonlinearCase) -> Result<(), Error> {
    let what = format!("load case {case}");
    if let Some(name) = nl.other.keys().next() {
        return bad(format!("{what}: unknown field {name} in nonlinear"));
    }
    if nl.tolerance.is_some_and(|t| !(t.is_finite() && t > 0.0)) {
        return bad(format!("{what}: nonlinear.tolerance must be above 0"));
    }
    if let Some(problem) = nl
        .iterations
        .as_ref()
        .and_then(|it| it.malformed("nonlinear.iterations", false))
    {
        return bad(format!("{what}: {problem}"));
    }
    Ok(())
}

fn check_hinge_yield(what: &str, y: crate::model::HingeYield) -> Result<(), Error> {
    if let Some(m) = y.moment {
        if !(m.is_finite() && m > 0.0) {
            return bad(format!("{what}: yield moment must be a number above 0"));
        }
    }
    if let Some(r) = y.rotation {
        if !(r.is_finite() && r > 0.0) {
            return bad(format!("{what}: yield rotation must be a number above 0"));
        }
    }
    Ok(())
}

fn check_unbuilt_hinge(
    what: &str,
    kind: crate::model::HingeKind,
    behaviour: crate::model::HingeBehaviour,
    _layout: Option<crate::model::FiberWallLayout>,
) -> Result<(), Error> {
    use crate::model::{HingeBehaviour, HingeKind};
    match (kind, behaviour) {
        (HingeKind::FiberFrame, HingeBehaviour::Capacity) => {
            bad(format!("{what}: fiber-frame capacity: not built yet"))
        }
        (HingeKind::PMM, HingeBehaviour::Backbone) => {
            bad(format!("{what}: p-m-m backbone: not built yet"))
        }
        (HingeKind::PMM, HingeBehaviour::Capacity) => {
            bad(format!("{what}: p-m-m capacity: not built yet"))
        }
        (HingeKind::FiberWall, HingeBehaviour::Capacity) => {
            bad(format!("{what}: fiber-wall capacity: not built yet"))
        }
        _ => Ok(()),
    }
}

fn check_capacity_value(
    what: &str,
    cap: Option<&crate::model::CapacityValue>,
    has_horizontal: bool,
) -> Result<(), Error> {
    use crate::model::RuleValue;
    match cap {
        None if has_horizontal => Ok(()),
        None => bad(format!("{what}: capacity-only hinge needs \"capacity\"")),
        Some(RuleValue::From(src)) => {
            bad(format!("{what}: capacity from {}: not built yet", src.from))
        }
        Some(RuleValue::Typed(v)) => {
            if !(v.is_finite() && *v > 0.0) {
                bad(format!("{what}: capacity must be a number above 0"))
            } else {
                Ok(())
            }
        }
    }
}

fn check_hinge_property(model: &Model, p: &HingeProperty) -> Result<(), Error> {
    use crate::model::{HingeBehaviour, HingeKind};
    let what = format!("hinge property {}", p.id);
    let kind = p.effective_kind();
    check_unbuilt_hinge(&what, kind, p.behaviour, p.layout)?;

    if kind == HingeKind::FiberFrame {
        let resolved = model
            .resolve_fiber_frame_entry(crate::model::HingeEntry::Property(p), None)
            .map_err(|why| Error::Invalid(format!("{what}: {why}")))?;
        for (i, fib) in resolved.fibers.iter().enumerate() {
            let mat = model.material(&fib.material).ok_or_else(|| {
                Error::Invalid(format!("{what}: unknown material {}", fib.material))
            })?;
            let nl = mat.nonlinear.as_ref().ok_or_else(|| {
                Error::Invalid(format!(
                    "{what}: fiber {}: material {} needs nonlinear points",
                    i + 1,
                    fib.material
                ))
            })?;
            nl.fiber_law(resolved.length, fib.area)
                .map_err(|why| Error::Invalid(format!("{what}: fiber {}: {why}", i + 1)))?;
        }
        return Ok(());
    }

    if kind == HingeKind::FiberWall {
        let dummy_sec = crate::model::AreaSection {
            id: Id::default(),
            kind: crate::model::ShellType::ShellThin,
            material: Id::default(),
            thickness: 1.0,
            property_type: None,
            slab_type: crate::model::SlabType::Slab,
            modifiers: crate::model::AreaModifiers::default(),
            one_way: false,
            deck: None,
            stiff_zone: false,
            wall_reinforcement: None,
            creep_reinforcement: None,
            hinges: Vec::new(),
        };
        let resolved = model
            .resolve_fiber_wall_entry(crate::model::HingeEntry::Property(p), &dummy_sec)
            .map_err(|why| Error::Invalid(format!("{what}: {why}")))?;
        model
            .fiber_section_from_resolved(&resolved)
            .map_err(|why| Error::Invalid(format!("{what}: {why}")))?;
        return Ok(());
    }

    if !p.has_direction {
        return bad(format!("{what}: give a direction"));
    }

    if p.behaviour == HingeBehaviour::Capacity {
        if let Some(h) = p.horizontal {
            if !(h.is_finite() && (0.0..1.0).contains(&h)) {
                return bad(format!("{what}: horizontal steel ratio must be in [0, 1)"));
            }
        }
        check_capacity_value(&what, p.capacity.as_ref(), p.horizontal.is_some())?;
        return Ok(());
    }

    check_hinge_side(&p.id, "points", &p.points, false)?;
    if let Some(neg) = &p.negative {
        check_hinge_side(&p.id, "negative", neg, true)?;
    }
    if let Some(y) = p.yield_values {
        check_hinge_yield(&what, y)?;
    }
    match (p.hysteresis, p.pivot) {
        (Hysteresis::Pivot, None) => {
            return bad(format!(
                "{what} needs its pivot numbers (alpha1, alpha2, beta1, beta2)"
            ));
        }
        (Hysteresis::Pivot, Some(pv)) => {
            if [pv.alpha1, pv.alpha2, pv.beta1, pv.beta2]
                .iter()
                .any(|v| !(v.is_finite() && *v > 0.0))
            {
                return bad(format!(
                    "{what}: its pivot alphas and betas must be numbers above 0"
                ));
            }
            if pv.eta != 0.0 {
                return bad(format!(
                    "{what}: pivot eta {} is not taken: this version takes eta 0 only",
                    pv.eta
                ));
            }
        }
        (_, Some(_)) => {
            return bad(format!(
                "{what} has pivot numbers: only the pivot hysteresis has them"
            ));
        }
        (_, None) => {}
    }
    if let Some(nl) = p.negative_limit {
        if !matches!(
            p.direction,
            crate::model::HingeDirection::M2 | crate::model::HingeDirection::M3
        ) {
            return bad(format!(
                "{what}: negative_limit is only supported on M2 and M3 hinges"
            ));
        }
        if !(nl.ratio.is_finite() && nl.ratio > 0.0) {
            return bad(format!(
                "{what}: negative_limit.ratio must be a number above 0"
            ));
        }
        if let Some(r) = nl.relative_length {
            if !(r.is_finite() && r > 0.0 && r <= 1.0) {
                return bad(format!(
                    "{what}: negative_limit.relative_length must be in (0, 1]"
                ));
            }
        }
    }
    for (name, &v) in &p.limits {
        if !(v.is_finite() && v > 0.0) {
            return bad(format!("{what}: limit {name} must be a number above 0"));
        }
    }
    Ok(())
}

fn check_rule_source(what: &str, field: &str, src: &str, allow_section: bool) -> Result<(), Error> {
    match src {
        "section" if allow_section => Ok(()),
        "section" => bad(format!("{what}: {field} cannot come from section")),
        "rebar" | "design" => bad(format!("{what}: from {src}: not built yet")),
        other => bad(format!("{what}: unknown source \"{other}\"")),
    }
}

fn check_hinge_rule(model: &Model, r: &crate::model::HingeRule) -> Result<(), Error> {
    use crate::model::{HingeBehaviour, HingeKind, RuleValue};
    let what = format!("hinge rule {}", r.id);
    check_unbuilt_hinge(&what, r.kind, r.behaviour, r.layout)?;

    if let Some(RuleValue::From(src)) = &r.horizontal {
        check_rule_source(&what, "horizontal", &src.from, false)?;
    } else if let Some(RuleValue::Typed(h)) = &r.horizontal {
        if !(h.is_finite() && (0.0..1.0).contains(h)) {
            return bad(format!("{what}: horizontal steel ratio must be in [0, 1)"));
        }
    }

    if r.kind == HingeKind::FiberFrame {
        let len = r
            .length
            .ok_or_else(|| Error::Invalid(format!("{what}: give the fiber-frame hinge length")))?;
        if !(len > 0.0 && len.is_finite()) {
            return bad(format!("{what}: fiber-frame length must be > 0"));
        }
        let sec = r
            .section
            .as_ref()
            .ok_or_else(|| Error::Invalid(format!("{what}: give the fiber-frame section")))?;
        if sec.rectangle.is_none() && sec.fibers.is_empty() {
            return bad(format!(
                "{what}: fiber-frame section needs either rectangle or fibers"
            ));
        }
        if sec.rectangle.is_some() && !sec.fibers.is_empty() {
            return bad(format!(
                "{what}: fiber-frame section cannot carry both rectangle and fibers"
            ));
        }
        if let Some(rr) = &sec.rectangle {
            if let Some(RuleValue::From(src)) = &rr.b {
                check_rule_source(&what, "b", &src.from, true)?;
            }
            if let Some(RuleValue::From(src)) = &rr.h {
                check_rule_source(&what, "h", &src.from, true)?;
            }
            if let Some(RuleValue::From(src)) = &rr.concrete {
                check_rule_source(&what, "concrete", &src.from, true)?;
            }
            if let Some(RuleValue::From(src)) = &rr.steel {
                check_rule_source(&what, "steel", &src.from, false)?;
            }
        }
        return Ok(());
    }

    if r.kind == HingeKind::FiberWall {
        if r.layout == Some(crate::model::FiberWallLayout::Listed) {
            return bad(format!(
                "{what}: fiber-wall listed layout: use hinge_properties, not hinge_rules"
            ));
        }
        if let Some(RuleValue::From(src)) = &r.thickness {
            check_rule_source(&what, "thickness", &src.from, true)?;
        } else if let Some(RuleValue::Typed(t)) = &r.thickness {
            if !(t.is_finite() && *t > 0.0) {
                return bad(format!("{what}: thickness must be > 0"));
            }
        }
        match &r.vertical {
            None => return bad(format!("{what}: give the vertical steel ratio")),
            Some(RuleValue::From(src)) => check_rule_source(&what, "vertical", &src.from, false)?,
            Some(RuleValue::Typed(v)) => {
                if !(*v > 0.0 && *v < 1.0) {
                    return bad(format!(
                        "{what}: vertical steel ratio must be between 0 and 1"
                    ));
                }
            }
        }
        match &r.concrete {
            None => return bad(format!("{what}: give the concrete material")),
            Some(RuleValue::From(src)) => check_rule_source(&what, "concrete", &src.from, true)?,
            Some(RuleValue::Typed(id)) => {
                let Some(m) = model.material(id) else {
                    return bad(format!("{what}: unknown concrete material {id}"));
                };
                let Some(nl) = &m.nonlinear else {
                    return bad(format!(
                        "{what}: concrete material {id} needs nonlinear points"
                    ));
                };
                if nl.hysteresis != crate::model::MaterialRule::Concrete {
                    return bad(format!(
                        "{what}: concrete material {id} has the wrong hysteresis"
                    ));
                }
            }
        }
        match &r.steel {
            None => return bad(format!("{what}: give the steel material")),
            Some(RuleValue::From(src)) => check_rule_source(&what, "steel", &src.from, false)?,
            Some(RuleValue::Typed(id)) => {
                let Some(m) = model.material(id) else {
                    return bad(format!("{what}: unknown steel material {id}"));
                };
                let Some(nl) = &m.nonlinear else {
                    return bad(format!(
                        "{what}: steel material {id} needs nonlinear points"
                    ));
                };
                if nl.hysteresis == crate::model::MaterialRule::Concrete {
                    return bad(format!(
                        "{what}: steel material {id} has the wrong hysteresis"
                    ));
                }
            }
        }
        let strips = r.strips.unwrap_or_default();
        let nc = strips.concrete.unwrap_or(7);
        let ns = strips.steel.unwrap_or(6);
        if nc == 0 || ns == 0 || nc.max(ns) < 2 || nc.checked_add(ns).is_none() {
            return bad(format!(
                "{what}: give positive concrete and steel fiber counts with at least two distinct positions"
            ));
        }
        return Ok(());
    }

    if r.kind.is_single() {
        if r.direction.is_none() {
            return bad(format!("{what}: give a direction"));
        }
        if r.behaviour == HingeBehaviour::Capacity {
            check_capacity_value(&what, r.capacity.as_ref(), false)?;
            return Ok(());
        }
        return bad(format!("{what}: single backbone rule: not built yet"));
    }
    Ok(())
}

fn shared_actions(
    a: &[crate::model::HingeDirection],
    b: &[crate::model::HingeDirection],
) -> Vec<&'static str> {
    a.iter()
        .filter(|d| b.contains(d))
        .map(|d| d.name())
        .collect()
}

impl Model {
    fn check_hinges(&self) -> Result<(), Error> {
        self.check_hinges_of(None)
    }

    /// The rules of [`Model::check_hinges`] for the capacity-only hinges that stand on a frame or a wall, and for what
    /// shares a member with them; the other hinges are checked with the analysis model.
    pub(super) fn check_capacity_hinges(&self) -> Result<(), Error> {
        let on_frames = self.frames.iter().flat_map(|f| &f.hinges);
        let mut ids: HashSet<&Id> = on_frames.map(|h| &h.property).collect();
        for a in &self.areas {
            if let Some(section) = self.area_section(&a.section) {
                ids.extend(
                    self.effective_area_hinges(a, section)
                        .iter()
                        .map(|h| &h.property),
                );
            }
        }
        ids.retain(|id| self.hinge_entry(id).is_some_and(|e| e.is_capacity()));
        self.check_hinges_of(Some(&ids))
    }

    /// `only`: the hinges to look at (none: all).
    fn check_hinges_of(&self, only: Option<&HashSet<&Id>>) -> Result<(), Error> {
        use crate::model::{coords, CapacityOver, HingeDirection, HingeEntry, HingeKind};
        let asked = |id: &Id| only.is_none_or(|ids| ids.contains(id));
        let all = only.is_none();
        let properties = || self.hinge_properties.iter().filter(|p| asked(&p.id));
        let hinge_rules = || self.hinge_rules.iter().filter(|r| asked(&r.id));
        let props = unique("hinge property", properties().map(|p| (&p.id, p)))?;
        let rules = unique("hinge rule", hinge_rules().map(|r| (&r.id, r)))?;
        for r in hinge_rules() {
            if props.contains_key(&r.id) {
                return bad(format!(
                    "duplicate hinge id {} (in both hinge_properties and hinge_rules)",
                    r.id
                ));
            }
        }
        for p in properties() {
            check_hinge_property(self, p)?;
        }
        for r in hinge_rules() {
            check_hinge_rule(self, r)?;
        }

        // Frame hinge assignments.
        for f in &self.frames {
            if !f.hinges.iter().any(|h| asked(&h.property)) {
                continue;
            }
            if f.kind == FrameKind::Truss {
                return bad(format!("frame {}: a truss cannot have hinges", f.id));
            }
            if f.is_null() {
                return bad(format!("frame {}: a null frame cannot have hinges", f.id));
            }
            let mut fiber_frame_len = 0.0f64;
            for (idx, h) in f.hinges.iter().enumerate() {
                let Some(entry) = self.hinge_entry(&h.property) else {
                    return bad(format!(
                        "frame {}: unknown hinge property {}",
                        f.id, h.property
                    ));
                };
                if entry.kind() == HingeKind::FiberWall {
                    return bad(format!(
                        "frame {}: hinge {} is a fiber-wall hinge and cannot be assigned to a frame",
                        f.id, h.property
                    ));
                }
                if entry.is_capacity() {
                    if entry.over() == CapacityOver::Pier {
                        return bad(format!(
                            "frame {}: hinge {} has over \"pier\", which is only for walls",
                            f.id, h.property
                        ));
                    }
                    if let Some(at) = h.at_pos() {
                        if !(at.is_finite() && (0.0..=1.0).contains(&at)) {
                            return bad(format!(
                                "frame {}: hinge {} at {} must be between 0 and 1",
                                f.id, h.property, at
                            ));
                        }
                    }
                } else if all {
                    let Some(at) = h.at_pos() else {
                        return bad(format!(
                            "frame {}: backbone hinge {} needs \"at\" between 0 and 1",
                            f.id, h.property
                        ));
                    };
                    if !(at.is_finite() && (0.0..=1.0).contains(&at)) {
                        return bad(format!(
                            "frame {}: hinge {} at {} must be between 0 and 1",
                            f.id, h.property, at
                        ));
                    }
                    if entry.kind() == HingeKind::FiberFrame {
                        let resolved =
                            self.resolve_fiber_frame_entry(entry, Some(f))
                                .map_err(|why| {
                                    Error::Invalid(format!(
                                        "frame {}: hinge {} at {}: {why}",
                                        f.id, h.property, at
                                    ))
                                })?;
                        for (fi, fib) in resolved.fibers.iter().enumerate() {
                            let mat = self.material(&fib.material).ok_or_else(|| {
                                Error::Invalid(format!(
                                    "frame {}: hinge {}: unknown material {}",
                                    f.id, h.property, fib.material
                                ))
                            })?;
                            let nl = mat.nonlinear.as_ref().ok_or_else(|| {
                                Error::Invalid(format!(
                                    "frame {}: hinge {}: fiber {}: material {} needs nonlinear points",
                                    f.id,
                                    h.property,
                                    fi + 1,
                                    fib.material
                                ))
                            })?;
                            nl.fiber_law(resolved.length, fib.area).map_err(|why| {
                                Error::Invalid(format!(
                                    "frame {}: hinge {}: fiber {}: {why}",
                                    f.id,
                                    h.property,
                                    fi + 1
                                ))
                            })?;
                        }
                        for &act in &resolved.actions {
                            let rel = act.release();
                            if at <= 1e-12 && f.releases.i.contains(&rel) {
                                return bad(format!(
                                    "frame {}: hinge {} ({}) at end i is in a released direction",
                                    f.id,
                                    h.property,
                                    act.name()
                                ));
                            }
                            if at >= 1.0 - 1e-12 && f.releases.j.contains(&rel) {
                                return bad(format!(
                                    "frame {}: hinge {} ({}) at end j is in a released direction",
                                    f.id,
                                    h.property,
                                    act.name()
                                ));
                            }
                        }
                        fiber_frame_len += resolved.length;
                    } else if let HingeEntry::Property(prop) = entry {
                        if let Some(y) = h.yield_values {
                            check_hinge_yield(
                                &format!("frame {}: hinge {} at {}", f.id, h.property, at),
                                y,
                            )?;
                        }
                        if prop.relative.moment
                            && prop.effective_yield_moment(h.yield_values).is_none()
                        {
                            return bad(format!(
                                "frame {}: hinge property {} has relative moment without a yield moment",
                                f.id, prop.id
                            ));
                        }
                        if prop.relative.rotation
                            && prop.effective_yield_rotation(h.yield_values).is_none()
                        {
                            return bad(format!(
                                "frame {}: hinge property {} has relative rotation without a yield rotation",
                                f.id, prop.id
                            ));
                        }
                        let rel = prop.direction.release();
                        if at <= 1e-12 && f.releases.i.contains(&rel) {
                            return bad(format!(
                                "frame {}: hinge {} ({}) at end i is in a released direction",
                                f.id,
                                prop.id,
                                prop.direction.name()
                            ));
                        }
                        if at >= 1.0 - 1e-12 && f.releases.j.contains(&rel) {
                            return bad(format!(
                                "frame {}: hinge {} ({}) at end j is in a released direction",
                                f.id,
                                prop.id,
                                prop.direction.name()
                            ));
                        }
                    }
                }

                let my_actions = entry.claimed_actions();
                for other in &f.hinges[..idx] {
                    let Some(oe) = self.hinge_entry(&other.property) else {
                        continue;
                    };
                    let overlap = shared_actions(&oe.claimed_actions(), &my_actions);
                    if overlap.is_empty() {
                        continue;
                    }
                    let joined = overlap.join(", ");
                    if !entry.is_capacity() && !oe.is_capacity() {
                        if !all {
                            continue;
                        }
                        if let (Some(a1), Some(a2)) = (other.at_pos(), h.at_pos()) {
                            if (a1 - a2).abs() <= 1e-9 {
                                if overlap.len() == 1
                                    && entry.kind().is_single()
                                    && oe.kind().is_single()
                                {
                                    return bad(format!(
                                        "frame {}: two {} hinges at the same place (at {})",
                                        f.id, overlap[0], a2
                                    ));
                                }
                                return bad(format!(
                                    "frame {} at {}: `{}` and `{}` both claim {}",
                                    f.id, a2, other.property, h.property, joined
                                ));
                            }
                        }
                    } else if entry.is_capacity() != oe.is_capacity() {
                        return bad(format!(
                            "frame {}: `{}` and `{}` both claim {}",
                            f.id, other.property, h.property, joined
                        ));
                    } else {
                        // Both capacity-only: conflict if either is whole-member or at same place.
                        let same_place = match (other.at_pos(), h.at_pos()) {
                            (Some(a1), Some(a2)) => (a1 - a2).abs() <= 1e-9,
                            _ => true,
                        };
                        if same_place {
                            return bad(format!(
                                "frame {}: `{}` and `{}` both claim {}",
                                f.id, other.property, h.property, joined
                            ));
                        }
                    }
                }
            }
            if fiber_frame_len > 0.0 {
                if let (Some(ni), Some(nj)) = (self.node(&f.nodes[0]), self.node(&f.nodes[1])) {
                    let full_len = crate::model::length(ni, nj);
                    let off = match f.end_offsets {
                        Some(crate::model::EndOffsets::Lengths { i, j }) => [i, j],
                        _ => [0.0, 0.0],
                    };
                    let clear_len = full_len - off[0] - off[1];
                    if fiber_frame_len > clear_len + 1e-9 * clear_len.max(1.0) {
                        return bad(format!(
                            "frame {}: total fiber-frame hinge length ({fiber_frame_len}) exceeds clear length ({clear_len})",
                            f.id
                        ));
                    }
                }
            }
        }

        // Validate wall hinge list entries on area sections (even if unused by any area).
        let check_wall_entry = |who: &str,
                                h: &crate::model::AreaHinge|
         -> Result<HingeEntry<'_>, Error> {
            let Some(entry) = self.hinge_entry(&h.property) else {
                return Err(Error::Invalid(format!(
                    "{who}: unknown hinge {}",
                    h.property
                )));
            };
            match entry.kind() {
                HingeKind::FiberWall => {
                    if h.at.is_some() {
                        return Err(Error::Invalid(format!(
                            "{who}: fiber-wall hinge {} cannot have \"at\"",
                            h.property
                        )));
                    }
                }
                k if k.is_single() => {
                    if !entry.is_capacity() {
                        return Err(Error::Invalid(format!(
                            "{who}: hinge {}: wall backbone: not built yet",
                            h.property
                        )));
                    }
                    let actions = entry.claimed_actions();
                    if actions.iter().any(|d| !d.is_wall_action()) {
                        return Err(Error::Invalid(format!(
                            "{who}: hinge {} direction {} is not a wall in-plane action (use P, V2 or M3)",
                            h.property,
                            actions[0].name()
                        )));
                    }
                }
                _ => {
                    return Err(Error::Invalid(format!(
                        "{who}: hinge {} cannot be assigned to a wall",
                        h.property
                    )));
                }
            }
            Ok(entry)
        };

        for s in &self.area_sections {
            for h in s.hinges.iter().filter(|h| asked(&h.property)) {
                let entry = check_wall_entry(&format!("area section {}", s.id), h)?;
                if entry.kind() == HingeKind::FiberWall && !entry.is_capacity() {
                    let resolved = self.resolve_fiber_wall_entry(entry, s).map_err(|why| {
                        Error::Invalid(format!(
                            "area section {}: hinge {}: {why}",
                            s.id, h.property
                        ))
                    })?;
                    self.fiber_section_from_resolved(&resolved).map_err(|why| {
                        Error::Invalid(format!(
                            "area section {}: hinge {}: {why}",
                            s.id, h.property
                        ))
                    })?;
                }
            }
        }

        // Area hinge assignments + action claim conflicts + pier consistency.
        // Group walls by (pier, story).
        let mut pier_groups: std::collections::BTreeMap<(String, String), Vec<usize>> =
            std::collections::BTreeMap::new();
        let story_of_z = |top_z: f64| -> String {
            if self.stories.is_empty() {
                return format!("z={top_z}");
            }
            let tol = 1e-3 / self.units.metres();
            for st in &self.stories {
                if st.z >= top_z - tol {
                    return st.id.0.clone();
                }
            }
            self.stories
                .last()
                .map(|s| s.id.0.clone())
                .unwrap_or_else(|| format!("z={top_z}"))
        };

        for (ai, a) in self.areas.iter().enumerate() {
            let Some(section) = self.area_section(&a.section) else {
                continue;
            };
            let pts: Vec<[f64; 3]> = a
                .nodes
                .iter()
                .filter_map(|id| self.node(id).map(coords))
                .collect();
            let is_wall = pts.len() >= 3
                && !a.opening
                && !a.is_null()
                && crate::area::is_wall_area(&pts, self.wall_slope());
            if is_wall {
                if let Some(pier) = &a.pier {
                    let top_z = pts.iter().map(|p| p[2]).fold(f64::NEG_INFINITY, f64::max);
                    pier_groups
                        .entry((pier.0.clone(), story_of_z(top_z)))
                        .or_default()
                        .push(ai);
                }
            }

            let effective = self.effective_area_hinges(a, section);
            if !effective.iter().any(|h| asked(&h.property)) {
                continue;
            }
            if !is_wall {
                return bad(format!(
                    "area {}: hinge {} needs a wall",
                    a.id, effective[0].property
                ));
            }
            for (idx, h) in effective.iter().enumerate() {
                let entry = check_wall_entry(&format!("area {}", a.id), h)?;
                if entry.is_capacity() && entry.over() == CapacityOver::Pier && a.pier.is_none() {
                    return bad(format!(
                        "area {}: hinge {} has over \"pier\" but area has no pier label",
                        a.id, h.property
                    ));
                }
                if all && entry.kind() == HingeKind::FiberWall && !entry.is_capacity() {
                    a.check_fiber_shape(&pts, self.wall_slope())
                        .map_err(Error::Invalid)?;
                    let resolved =
                        self.resolve_fiber_wall_entry(entry, section)
                            .map_err(|why| {
                                Error::Invalid(format!(
                                    "area {}: hinge {}: {why}",
                                    a.id, h.property
                                ))
                            })?;
                    let fsec = self.fiber_section_from_resolved(&resolved).map_err(|why| {
                        Error::Invalid(format!("area {}: hinge {}: {why}", a.id, h.property))
                    })?;
                    let axis = crate::axes::area_axes(&pts, 0.0)[0];
                    let centre = crate::axes::scale(crate::axes::add(pts[0], pts[2]), 0.5);
                    let panel_width =
                        crate::axes::dot(crate::axes::sub(pts[0], centre), axis).abs() * 2.0;
                    fsec.check_panel_width(panel_width).map_err(|why| {
                        Error::Invalid(format!("area {}: hinge {}: {why}", a.id, h.property))
                    })?;
                }
                let is_data_only = |e: crate::model::HingeEntry<'_>| -> bool {
                    let has_cap = match e {
                        crate::model::HingeEntry::Property(p) => p.capacity.is_some(),
                        crate::model::HingeEntry::Rule(r) => r.capacity.is_some(),
                    };
                    e.is_capacity() && !has_cap
                };
                if !is_data_only(entry) {
                    let my_actions = entry.claimed_actions();
                    for other in &effective[..idx] {
                        let Some(oe) = self.hinge_entry(&other.property) else {
                            continue;
                        };
                        if is_data_only(oe) {
                            continue;
                        }
                        let overlap = shared_actions(&oe.claimed_actions(), &my_actions);
                        if overlap.is_empty() {
                            continue;
                        }
                        let conflict = if !entry.is_capacity() || !oe.is_capacity() {
                            true
                        } else {
                            other.at == h.at || other.at.is_none() || h.at.is_none()
                        };
                        if conflict {
                            return bad(format!(
                                "area {}: `{}` and `{}` both claim {}",
                                a.id,
                                other.property,
                                h.property,
                                overlap.join(", ")
                            ));
                        }
                    }
                }
            }
        }

        // Every wall of a pier at a story must carry the same pier-level capacity entry.
        for ((pier, story), members) in &pier_groups {
            for dir in [HingeDirection::P, HingeDirection::V2, HingeDirection::M3] {
                let mut first: Option<(&Id, &Id)> = None; // (area_id, property_id)
                let mut missing: Option<&Id> = None;
                for &ai in members {
                    let a = &self.areas[ai];
                    let Some(sec) = self.area_section(&a.section) else {
                        continue;
                    };
                    let found = self.effective_area_hinges(a, sec).iter().find_map(|h| {
                        let e = self.hinge_entry(&h.property)?;
                        let has_cap = match e {
                            crate::model::HingeEntry::Property(p) => p.capacity.is_some(),
                            crate::model::HingeEntry::Rule(r) => r.capacity.is_some(),
                        };
                        (e.is_capacity()
                            && has_cap
                            && e.over() == CapacityOver::Pier
                            && e.claimed_actions().contains(&dir))
                        .then_some(&h.property)
                    });
                    match (first, found) {
                        (None, Some(pid)) => {
                            first = Some((&a.id, pid));
                            if let Some(m_id) = missing {
                                return bad(format!(
                                    "pier {pier} at {story}: wall {m_id} carries no {} capacity",
                                    dir.name()
                                ));
                            }
                        }
                        (Some((a1, p1)), Some(p2)) if p1 != p2 => {
                            return bad(format!(
                                "pier {pier} at {story}: walls {a1} and {} carry different {} capacities",
                                a.id,
                                dir.name()
                            ));
                        }
                        (Some(_), None) => {
                            return bad(format!(
                                "pier {pier} at {story}: wall {} carries no {} capacity",
                                a.id,
                                dir.name()
                            ));
                        }
                        (None, None) if missing.is_none() => {
                            missing = Some(&a.id);
                        }
                        _ => {}
                    }
                }
            }
        }
        let _ = rules;
        Ok(())
    }

    pub(super) fn check_nonlinear(&self, patterns: &Index<'_, LoadPattern>) -> Result<(), Error> {
        for p in &self.link_properties {
            for (name, law) in &p.nonlinear {
                if !law.static_stops.is_empty() && !p.id.0.starts_with("~hinge") {
                    return bad(format!(
                        "link property {}: static_stops is reserved for mesh-made frame hinges",
                        p.id
                    ));
                }
                if law.law == LawKind::Plastic {
                    if !LINK_DIRECTIONS.contains(&name.as_str()) {
                        return bad(format!(
                            "link property {}: unknown direction {name} (use U1, U2, U3, R1, R2 or R3)",
                            p.id
                        ));
                    }
                    if p.fixed.contains(name) {
                        return bad(format!(
                            "link property {}: {name} is fixed and has a plastic law",
                            p.id
                        ));
                    }
                    check_plastic(&p.id, name, law)?;
                    continue;
                }
                if law.hysteresis.is_some() || law.pivot.is_some() {
                    return bad(format!(
                        "link property {}: the {name} law has a hysteresis: only a plastic law has one",
                        p.id
                    ));
                }
                let multilinear = law.law == LawKind::Multilinear;
                let what = if multilinear {
                    "multilinear"
                } else {
                    "gap or hook"
                };
                if !LINK_DIRECTIONS.contains(&name.as_str()) {
                    return bad(format!(
                        "link property {}: unknown direction {name} (use U1, U2, U3, R1, R2 or R3)",
                        p.id
                    ));
                }
                if !LAW_DIRECTIONS.contains(&name.as_str()) {
                    return bad(format!(
                        "link property {}: {name} cannot have a {what} law: this version takes laws on {} only",
                        p.id,
                        listed(&LAW_DIRECTIONS)
                    ));
                }
                if p.fixed.contains(name) {
                    return bad(format!(
                        "link property {}: {name} is fixed and has a {what} law",
                        p.id
                    ));
                }
                if multilinear {
                    check_points(&p.id, name, &law.points)?;
                    continue;
                }
                if !law.points.is_empty() {
                    return bad(format!(
                        "link property {}: the {name} law has points: only a multilinear law has them",
                        p.id
                    ));
                }
                if !(law.stiffness.is_finite() && law.stiffness > 0.0) {
                    return bad(format!(
                        "link property {}: the {name} law's stiffness must be above 0",
                        p.id
                    ));
                }
                if !(law.opening.is_finite() && law.opening >= 0.0) {
                    return bad(format!(
                        "link property {}: the {name} law's opening must be 0 or more",
                        p.id
                    ));
                }
            }
        }
        for l in &self.links {
            if l.id.0.starts_with("~hinge") {
                continue;
            }
            if let Some(p) = l.property.as_ref().and_then(|id| self.link_property(id)) {
                if p.nonlinear.values().any(|law| !law.static_stops.is_empty()) {
                    return bad(format!(
                        "link {}: static_stops is reserved for mesh-made frame hinges",
                        l.id
                    ));
                }
            }
        }
        for s in &self.springs {
            let k = s.as_array();
            check_one_sided(
                &format!("spring at joint {}", s.node),
                &s.one_sided,
                &ONE_SIDED_JOINT,
                |name| {
                    crate::model::DOF_NAMES
                        .iter()
                        .position(|d| *d == name)
                        .map(|i| k[i])
                },
            )?;
        }
        for p in &self.line_spring_props {
            check_one_sided(
                &format!("line spring property {}", p.id),
                &p.one_sided,
                &ONE_SIDED_LINE,
                |name| match name {
                    "u1" => Some(p.u1),
                    "u2" => Some(p.u2),
                    "u3" => Some(p.u3),
                    "r1" => Some(p.r1),
                    _ => None,
                },
            )?;
        }
        for p in &self.area_spring_props {
            check_one_sided(
                &format!("area spring property {}", p.id),
                &p.one_sided,
                &ONE_SIDED_AREA,
                |name| match name {
                    "u1" => Some(p.u1),
                    "u2" => Some(p.u2),
                    "u3" => Some(p.u3),
                    _ => None,
                },
            )?;
        }
        self.check_hinges()?;
        self.check_nonlinear_cases(patterns)
    }

    /// Nonlinear static cases and the cases that name one: a named case is a nonlinear static case listed
    /// earlier (so the model's order is a valid order to solve them in).
    fn check_nonlinear_cases(&self, patterns: &Index<'_, LoadPattern>) -> Result<(), Error> {
        self.check_large_cases()?;
        let nonlinear: HashSet<&crate::model::Id> = self
            .load_cases
            .iter()
            .filter(|c| c.nonlinear.is_some())
            .map(|c| &c.id)
            .collect();
        let mut before = HashSet::new();
        for c in &self.load_cases {
            let names = c
                .nonlinear
                .as_ref()
                .and_then(|n| n.continue_from.as_ref())
                .map(|id| ("continue_from", id))
                .into_iter()
                .chain(c.stiffness_from.as_ref().map(|id| ("stiffness_from", id)));
            if let Some(nl) = &c.nonlinear {
                check_settled_static(&c.id, nl)?;
                if nl.max_steps == Some(0) {
                    return bad(format!("load case {}: max_steps must be 1 or more", c.id));
                }
                if c.stiffness_from.is_some() {
                    return bad(format!(
                        "load case {}: a nonlinear static case cannot take its stiffness from another case (stiffness_from); it may continue from one (continue_from)",
                        c.id
                    ));
                }
                if c.cracked.is_some() {
                    return bad(format!(
                        "load case {}: a nonlinear static case cannot be a cracked case",
                        c.id
                    ));
                }
                self.check_control(c)?;
                for l in &c.loads {
                    let steps = patterns.get(&l.pattern).map_or(1, |p| p.steps());
                    if steps > 1 {
                        return bad(format!(
                            "load case {}: a nonlinear static case cannot apply the multi-step load pattern {} ({steps} steps)",
                            c.id, l.pattern
                        ));
                    }
                }
            }
            if c.cracked.is_some() && c.stiffness_from.is_some() {
                return bad(format!(
                    "load case {}: a cracked case cannot take its stiffness from another case (stiffness_from)",
                    c.id
                ));
            }
            for (field, id) in names {
                if self.is_history(id) {
                    return bad(format!(
                        "load case {}: {field} names {id}, which is a history case (a case cannot continue or take its stiffness from a direct history)",
                        c.id
                    ));
                }
                let Some(target) = self.load_cases.iter().find(|o| &o.id == id) else {
                    return bad(format!(
                        "load case {}: {field}: unknown load case {id}",
                        c.id
                    ));
                };
                if field == "stiffness_from" && target.cracked.is_some() {
                    if let Some(p) = target
                        .loads
                        .iter()
                        .find(|l| patterns.get(&l.pattern).map_or(1, |p| p.steps()) > 1)
                    {
                        return bad(format!(
                            "load case {}: stiffness_from names {id}, a cracked case with several steps (load pattern {})",
                            c.id, p.pattern
                        ));
                    }
                    let auto_needs_modes = c
                        .loads
                        .iter()
                        .any(|l| patterns.get(&l.pattern).is_some_and(|p| p.needs_modes()))
                        || c.auto_loads_need_modes();
                    if auto_needs_modes {
                        return bad(format!(
                            "load case {}: its automatic loads take their periods from the modes: not built on a cracked case's stiffness",
                            c.id
                        ));
                    }
                    continue;
                }
                if !nonlinear.contains(id) {
                    return bad(format!(
                        "load case {}: {field} names {id}, which is not a nonlinear static case",
                        c.id
                    ));
                }
                if !before.contains(id) {
                    return bad(format!(
                        "load case {}: {field} names {id}, which must be listed before it",
                        c.id
                    ));
                }
            }
            before.insert(&c.id);
        }
        Ok(())
    }

    /// A nonlinear static case's control and saving.
    fn check_control(&self, c: &LoadCase) -> Result<(), Error> {
        let Some(n) = &c.nonlinear else {
            return Ok(());
        };
        if let Some(control) = &n.control {
            let what = format!("load case {}: its displacement control", c.id);
            match (&control.joint, control.dof, &control.monitor) {
                (Some(j), Some(_), None) => {
                    if !self.nodes.iter().any(|x| &x.id == j) {
                        return bad(format!("{what}: unknown joint {j}"));
                    }
                }
                (None, None, Some(m)) => {
                    let Some(monitor) = self.monitors.iter().find(|x| &x.id == m) else {
                        return bad(format!("{what}: unknown monitor {m}"));
                    };
                    if !matches!(
                        monitor.measure(),
                        Ok(Measure::Joint(..)) | Ok(Measure::Terms(_)) | Ok(Measure::Fiber(..))
                    ) {
                        return bad(format!(
                            "{what}: monitor {m} is not a displacement (a joint's, or a sum of joint \
                             displacements times factors)"
                        ));
                    }
                }
                _ => return bad(format!("{what}: give a joint and its dof, or a monitor")),
            }
            if !control.target.is_finite() {
                return bad(format!("{what}: the target must be a number"));
            }
            if control.target == 0.0 {
                return bad(format!(
                    "{what}: the target must not be 0 (it is the change of the monitored displacement from the \
                     case's start)"
                ));
            }
        }
        if let Some(save) = &n.save {
            if save.min_steps == 0 {
                return bad(format!(
                    "load case {}: it must save at least one step (min_steps)",
                    c.id
                ));
            }
            if save.max_steps < save.min_steps {
                return bad(format!(
                    "load case {}: max_steps ({}) is below min_steps ({})",
                    c.id, save.max_steps, save.min_steps
                ));
            }
        }
        Ok(())
    }
}
