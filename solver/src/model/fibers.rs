//! Uniform vertical wall reinforcement and the uniaxial fibers of a rectangular section.

use super::{Area, AreaSection, Id, Material, MaterialRule, Model};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WallReinforcement {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vertical: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concrete: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steel: Option<Id>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fibers: Option<FiberCounts>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bars_out_of_concrete: Option<bool>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FiberCounts {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub concrete: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub steel: Option<usize>,
}

enum FiberLayout<'a> {
    Even {
        concrete: &'a Material,
        steel: &'a Material,
        nc: usize,
        ns: usize,
        ratio: f64,
        subtract: bool,
    },
    Listed {
        width: f64,
        fibers: Vec<Fiber<'a>>,
    },
}

pub struct FiberSection<'a> {
    layout: FiberLayout<'a>,
}

/// Distance from the centre (positive along the horizontal wall axis), area and material.
#[derive(Clone, Copy)]
pub struct Fiber<'a> {
    pub x: f64,
    pub area: f64,
    pub material: &'a Material,
    pub steel: bool,
}

impl Area {
    pub fn reinforced(&self, section: &AreaSection) -> bool {
        self.wall_reinforcement.is_some() || section.wall_reinforcement.is_some()
    }

    /// The object is checked before meshing as well as on the analysis model.
    pub fn check_fiber_shape(&self, p: &[[f64; 3]], slope: f64) -> Result<(), String> {
        let fail = |why: &str| Err(format!("area {}: wall_reinforcement {why}", self.id));
        if self.opening || self.is_null() || !crate::area::is_wall_area(p, slope) {
            return fail("needs a wall");
        }
        if crate::area::rectangle_problem(p, "wall").is_some() {
            return fail("needs a flat rectangle");
        }
        let tol = 1e-9 * crate::area::size(p);
        let vertical = |a: [f64; 3], b: [f64; 3]| (a[0] - b[0]).hypot(a[1] - b[1]) <= tol;
        if !(0..2).any(|i| {
            let [a, b, c, d] = std::array::from_fn(|k| p[(k + i) % 4]);
            (a[2] - b[2]).abs() <= tol
                && (c[2] - d[2]).abs() <= tol
                && vertical(a, d)
                && vertical(b, c)
        }) {
            return fail("needs a vertical rectangle with horizontal top and bottom edges");
        }
        Ok(())
    }
}

impl Model {
    /// Resolve each field separately, including each count. A missing type is
    /// inferred from the stress rule, as for an individual material.
    pub fn fiber_section(
        &self,
        section: &AreaSection,
        assignment: Option<&WallReinforcement>,
    ) -> Result<FiberSection<'_>, String> {
        let empty = WallReinforcement::default();
        let a = assignment.unwrap_or(&empty);
        let s = section.wall_reinforcement.as_ref().unwrap_or(&empty);
        let material = |id: Option<&Id>, kind: &str| {
            let id = id.ok_or_else(|| format!("give the {kind} material"))?;
            let m = self
                .material(id)
                .ok_or_else(|| format!("unknown {kind} material {id}"))?;
            let n = m
                .nonlinear
                .as_ref()
                .ok_or_else(|| format!("{kind} material {id} needs nonlinear points"))?;
            if (n.hysteresis == MaterialRule::Concrete) != (kind == "concrete") {
                return Err(format!("{kind} material {id} has the wrong hysteresis"));
            }
            Ok(m)
        };
        let concrete = material(a.concrete.as_ref().or(s.concrete.as_ref()), "concrete")?;
        let steel = material(a.steel.as_ref().or(s.steel.as_ref()), "steel")?;
        let ratio = a
            .vertical
            .or(s.vertical)
            .ok_or("give the vertical steel ratio")?;
        if !(ratio > 0. && ratio < 1.) {
            return Err("vertical steel ratio must be between 0 and 1".into());
        }
        let (f, g) = (a.fibers.unwrap_or_default(), s.fibers.unwrap_or_default());
        let nc = f.concrete.or(g.concrete).unwrap_or(7);
        let ns = f.steel.or(g.steel).unwrap_or(6);
        if nc == 0 || ns == 0 || nc.max(ns) < 2 || nc.checked_add(ns).is_none() {
            return Err("give positive concrete and steel fiber counts with at least two distinct positions".into());
        }
        Ok(FiberSection {
            layout: FiberLayout::Even {
                concrete,
                steel,
                nc,
                ns,
                ratio,
                subtract: a
                    .bars_out_of_concrete
                    .or(s.bars_out_of_concrete)
                    .unwrap_or(true),
            },
        })
    }

    /// Validates and builds a [`FiberSection`] from a resolved hinge-library fiber-wall entry.
    pub fn fiber_section_from_resolved(
        &self,
        r: &super::ResolvedFiberWall,
    ) -> Result<FiberSection<'_>, String> {
        match r {
            super::ResolvedFiberWall::Even {
                vertical,
                strips,
                concrete: concrete_id,
                steel: steel_id,
                bars_out_of_concrete,
                ..
            } => {
                let material = |id: &Id, kind: &str| {
                    let m = self
                        .material(id)
                        .ok_or_else(|| format!("unknown {kind} material {id}"))?;
                    let n = m
                        .nonlinear
                        .as_ref()
                        .ok_or_else(|| format!("{kind} material {id} needs nonlinear points"))?;
                    if (n.hysteresis == MaterialRule::Concrete) != (kind == "concrete") {
                        return Err(format!("{kind} material {id} has the wrong hysteresis"));
                    }
                    Ok(m)
                };
                let concrete = material(concrete_id, "concrete")?;
                let steel = material(steel_id, "steel")?;
                if !(*vertical > 0. && *vertical < 1.) {
                    return Err("vertical steel ratio must be between 0 and 1".into());
                }
                let nc = strips.concrete.unwrap_or(7);
                let ns = strips.steel.unwrap_or(6);
                if nc == 0 || ns == 0 || nc.max(ns) < 2 || nc.checked_add(ns).is_none() {
                    return Err(
                        "give positive concrete and steel fiber counts with at least two distinct positions"
                            .into(),
                    );
                }
                Ok(FiberSection {
                    layout: FiberLayout::Even {
                        concrete,
                        steel,
                        nc,
                        ns,
                        ratio: *vertical,
                        subtract: *bars_out_of_concrete,
                    },
                })
            }
            super::ResolvedFiberWall::Listed { width, fibers } => {
                if !(*width > 0. && width.is_finite()) {
                    return Err("width must be > 0".into());
                }
                if fibers.is_empty() {
                    return Err("give at least one fiber".into());
                }
                let half = 0.5 * *width;
                let x_tol = 1e-9 * width.max(1.0);
                let mut concrete_mat: Option<&Id> = None;
                let mut steel_mat: Option<&Id> = None;
                let mut x_min = f64::INFINITY;
                let mut x_max = f64::NEG_INFINITY;
                let mut resolved = Vec::with_capacity(fibers.len());
                for (i, f) in fibers.iter().enumerate() {
                    if !f.x.is_finite() {
                        return Err(format!("fiber {}: x must be finite", i + 1));
                    }
                    if !(f.area > 0. && f.area.is_finite()) {
                        return Err(format!("fiber {}: area must be > 0", i + 1));
                    }
                    if f.x.abs() > half + x_tol {
                        return Err(format!(
                            "fiber {} at x={} is outside wall width {} ([-{}, +{}])",
                            i + 1,
                            f.x,
                            width,
                            half,
                            half
                        ));
                    }
                    let m = self.material(&f.material).ok_or_else(|| {
                        format!("fiber {}: unknown material {}", i + 1, f.material)
                    })?;
                    let n = m.nonlinear.as_ref().ok_or_else(|| {
                        format!(
                            "fiber {}: material {} needs nonlinear points",
                            i + 1,
                            f.material
                        )
                    })?;
                    let steel = n.hysteresis != MaterialRule::Concrete;
                    if steel {
                        if let Some(prev) = steel_mat {
                            if prev != &m.id {
                                return Err(
                                    "listed wall with two steel materials: not built yet".into()
                                );
                            }
                        } else {
                            steel_mat = Some(&m.id);
                        }
                    } else if let Some(prev) = concrete_mat {
                        if prev != &m.id {
                            return Err(
                                "listed wall with two concrete materials: not built yet".into()
                            );
                        }
                    } else {
                        concrete_mat = Some(&m.id);
                    }
                    x_min = x_min.min(f.x);
                    x_max = x_max.max(f.x);
                    resolved.push(Fiber {
                        x: f.x,
                        area: f.area,
                        material: m,
                        steel,
                    });
                }
                if (x_max - x_min) <= 1e-12 * width.max(1.0) {
                    return Err(
                        "listed wall needs fibers at at least two distinct x positions".into(),
                    );
                }
                Ok(FiberSection {
                    layout: FiberLayout::Listed {
                        width: *width,
                        fibers: resolved,
                    },
                })
            }
        }
    }

    /// Resolves the effective fiber section and thickness for a wall area, checking legacy
    /// `wall_reinforcement` first and then library `fiber-wall` backbone assignments.
    pub fn wall_fiber_section(
        &self,
        area: &Area,
        section: &AreaSection,
    ) -> Result<Option<(FiberSection<'_>, f64)>, String> {
        if area.reinforced(section) {
            return self
                .fiber_section(section, area.wall_reinforcement.as_ref())
                .map(|fs| Some((fs, section.thickness)));
        }
        for h in self.effective_area_hinges(area, section) {
            let Some(entry) = self.hinge_entry(&h.property) else {
                continue;
            };
            if entry.kind() == super::HingeKind::FiberWall && !entry.is_capacity() {
                let resolved = self.resolve_fiber_wall_entry(entry, section)?;
                let fs = self.fiber_section_from_resolved(&resolved)?;
                let thickness = match &resolved {
                    super::ResolvedFiberWall::Even { thickness, .. } => *thickness,
                    super::ResolvedFiberWall::Listed { .. } => section.thickness,
                };
                return Ok(Some((fs, thickness)));
            }
        }
        Ok(None)
    }
}

impl<'a> FiberSection<'a> {
    /// Total concrete fiber area for a listed layout (`None` for even strips).
    pub fn concrete_area(&self) -> Option<f64> {
        match &self.layout {
            FiberLayout::Even { .. } => None,
            FiberLayout::Listed { fibers, .. } => {
                let sum: f64 = fibers.iter().filter(|f| !f.steel).map(|f| f.area).sum();
                (sum > 0.0).then_some(sum)
            }
        }
    }

    /// Checks that a listed layout's declared width matches the wall panel width (within 0.1%).
    pub fn check_panel_width(&self, panel_width: f64) -> Result<(), String> {
        if let FiberLayout::Listed { width, .. } = &self.layout {
            let tol = 1e-3 * width.max(panel_width);
            if (panel_width - width).abs() > tol {
                return Err(format!(
                    "listed fiber-wall width {width} does not match panel width {panel_width}"
                ));
            }
        }
        Ok(())
    }

    /// Full thickness, concrete first, then steel for even strips; explicit listed fibers as given.
    /// With one more concrete strip than bars, split the end cell between the two edges.
    /// Otherwise both materials have uniform strips centred on their respective cells.
    pub fn fibers(&self, width: f64, thickness: f64) -> impl Iterator<Item = Fiber<'a>> + '_ {
        let out: Vec<Fiber<'a>> = match &self.layout {
            FiberLayout::Even {
                concrete,
                steel,
                nc,
                ns,
                ratio,
                subtract,
            } => {
                let gross = width * thickness;
                let ac = gross * if *subtract { 1. - *ratio } else { 1. };
                let (nc, ns) = (*nc, *ns);
                let stagger = nc == ns + 1;
                let cells = if stagger { ns } else { nc } as f64;
                let mut v = Vec::with_capacity(nc + ns);
                for i in 0..nc {
                    let end = stagger && (i == 0 || i == nc - 1);
                    let offset = if end { 0.25 } else { 0. };
                    let x = (i as f64 - 0.5 * (nc - 1) as f64
                        + if i == 0 { offset } else { -offset })
                        * width
                        / cells;
                    v.push(Fiber {
                        x,
                        area: ac / cells * if end { 0.5 } else { 1. },
                        material: concrete,
                        steel: false,
                    });
                }
                for i in 0..ns {
                    v.push(Fiber {
                        x: (i as f64 - 0.5 * (ns - 1) as f64) * width / ns as f64,
                        area: gross * *ratio / ns as f64,
                        material: steel,
                        steel: true,
                    });
                }
                v
            }
            FiberLayout::Listed { fibers, .. } => fibers.clone(),
        };
        out.into_iter()
    }
}
