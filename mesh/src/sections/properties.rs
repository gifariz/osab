use serde::Serialize;

use osab_solver::{Error, Id};

use super::outline::{bounds, geometry, outline, region_bounds, Region, CIRCLE_SIDES};
use super::torsion::{face_torsion, region_torsion};
use super::{bad, Shape};
use crate::geom::P2;

/// Strips the shear areas are integrated over.
const STRIPS: usize = 50;

/// Strips for shapes with circles (integrated exactly).
const FINE_STRIPS: usize = 4000;

/// Empty strips between two parts beyond which the shear area is the whole area.
const GAP_STRIPS: usize = 6;

/// What a shape gives the solver, and its outline for drawing.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[allow(non_snake_case)]
pub struct SectionProps {
    pub A: f64,
    pub I22: f64,
    pub I33: f64,
    pub I23: f64,
    pub J: f64,
    pub As2: f64,
    pub As3: f64,
    /// The box: depth along local 2, width along 3.
    pub depth: f64,
    pub width: f64,
    /// The centroid from the middle of the box, along local 2 and 3.
    pub centroid_offset: [f64; 2],
    /// Self weight per length of a composite section (each material's area times its weight).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub self_weight: Option<f64>,
    /// The outline to draw: the steel (or only) material's polygons, then the fill's (composite), each a
    /// list of polygons in [h, v] from the box's middle (holes clockwise).
    pub outline: Vec<Vec<P2>>,
    /// A list section's plain shape (its dimensions in the model's unit), for drawing it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub like: Option<Shape>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fill_outline: Vec<Vec<P2>>,
}

// ---- Area integrals ----

/// ∫ 1, ∫ h, ∫ v, ∫ h², ∫ v², ∫ h v over a region (signed polygons and circles).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct Moments {
    pub(super) a: f64,
    sh: f64,
    sv: f64,
    hh: f64,
    vv: f64,
    hv: f64,
}

impl Moments {
    fn add(&mut self, o: &Moments, f: f64) {
        self.a += f * o.a;
        self.sh += f * o.sh;
        self.sv += f * o.sv;
        self.hh += f * o.hh;
        self.vv += f * o.vv;
        self.hv += f * o.hv;
    }
}

pub(super) fn poly_moments(p: &[P2]) -> Moments {
    let mut m = Moments::default();
    for k in 0..p.len() {
        let [x0, y0] = p[k];
        let [x1, y1] = p[(k + 1) % p.len()];
        let c = x0 * y1 - x1 * y0;
        m.a += c / 2.0;
        m.sh += (x0 + x1) * c / 6.0;
        m.sv += (y0 + y1) * c / 6.0;
        m.hh += (x0 * x0 + x0 * x1 + x1 * x1) * c / 12.0;
        m.vv += (y0 * y0 + y0 * y1 + y1 * y1) * c / 12.0;
        m.hv += (x0 * y1 + 2.0 * x0 * y0 + 2.0 * x1 * y1 + x1 * y0) * c / 24.0;
    }
    m
}

fn region_moments(r: &Region) -> Moments {
    let mut m = Moments::default();
    for p in &r.polys {
        m.add(&poly_moments(p), 1.0);
    }
    for &([ch, cv], rad, sign) in &r.circles {
        let a = std::f64::consts::PI * rad * rad;
        let i0 = a * rad * rad / 4.0;
        m.add(
            &Moments {
                a,
                sh: a * ch,
                sv: a * cv,
                hh: i0 + a * ch * ch,
                vv: i0 + a * cv * cv,
                hv: a * ch * cv,
            },
            sign,
        );
    }
    m
}

// ---- Shear areas ----

/// The polygon clipped to `lo <= p[axis] <= hi`.
fn clip(p: &[P2], axis: usize, lo: f64, hi: f64) -> Vec<P2> {
    let half = |poly: Vec<P2>, keep: &dyn Fn(P2) -> bool, at: f64| -> Vec<P2> {
        let mut out = Vec::new();
        for k in 0..poly.len() {
            let (a, b) = (poly[k], poly[(k + 1) % poly.len()]);
            let (ia, ib) = (keep(a), keep(b));
            if ia {
                out.push(a);
            }
            if ia != ib {
                let t = (at - a[axis]) / (b[axis] - a[axis]);
                out.push([a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]);
            }
        }
        out
    };
    let p = half(p.to_vec(), &|q: P2| q[axis] >= lo, lo);
    if p.is_empty() {
        return p;
    }
    half(p, &|q: P2| q[axis] <= hi, hi)
}

/// Area of a circle (centre coordinate `c` along the axis, radius `r`) below `t` along that axis.
fn circle_below(c: f64, r: f64, t: f64) -> f64 {
    let d = (t - c).clamp(-r, r);
    r * r * ((d / r).asin() + std::f64::consts::FRAC_PI_2) + d * (r * r - d * d).sqrt()
}

/// The area of `r` (times `f`) between `lo` and `hi` along `axis` (0: h, 1: v).
fn band_area(r: &Region, axis: usize, lo: f64, hi: f64) -> f64 {
    let polys: f64 = r
        .polys
        .iter()
        .map(|p| {
            let q = clip(p, axis, lo, hi);
            if q.len() < 3 {
                0.0
            } else {
                poly_moments(&q).a
            }
        })
        .sum();
    let circles: f64 = r
        .circles
        .iter()
        .map(|&(c, rad, sign)| {
            sign * (circle_below(c[axis], rad, hi) - circle_below(c[axis], rad, lo))
        })
        .sum();
    polys + circles
}

/// The shear area for shear along `axis` (1: v, As2; 0: h, As3) of regions with factors: 50 strips
/// across the box, each with the area of the shape in it (widths averaged over the strip), and As =
/// I² / ∫ Q²/b of those strips, integrated exactly. A shape with circles is integrated exactly (fine
/// strips): a thin pipe gives A/2, a circle 0.9 A. Two parts more than `GAP_STRIPS` strips apart (a double
/// angle or channel with a wide gap) give the whole area.
fn shear_area(regions: &[(&Region, f64)], axis: usize, lo: f64, hi: f64) -> f64 {
    let round = regions.iter().any(|(r, _)| !r.circles.is_empty());
    let n = if round { FINE_STRIPS } else { STRIPS };
    let step = (hi - lo) / n as f64;
    let all: Vec<(f64, f64, f64)> = (0..n)
        .map(|i| {
            let (a, b) = (lo + i as f64 * step, lo + (i + 1) as f64 * step);
            let area: f64 = regions
                .iter()
                .map(|(r, f)| f * band_area(r, axis, a, b))
                .sum();
            (a, b, area / step)
        })
        .collect();
    let full = |s: &(f64, f64, f64)| s.2 > 1e-12 * step;
    let (first, last) = (all.iter().position(full), all.iter().rposition(full));
    if let (false, Some(i0), Some(i1)) = (round, first, last) {
        let mut run = 0;
        for s in &all[i0..=i1] {
            run = if full(s) { 0 } else { run + 1 };
            if run > GAP_STRIPS {
                return all.iter().map(|s| s.2 * step).sum();
            }
        }
    }
    let strips: Vec<(f64, f64, f64)> = all.into_iter().filter(full).collect();
    let area: f64 = strips.iter().map(|(a, b, w)| (b - a) * w).sum();
    let yc = strips
        .iter()
        .map(|(a, b, w)| (b * b - a * a) / 2.0 * w)
        .sum::<f64>()
        / area;
    let inertia: f64 = strips
        .iter()
        .map(|(a, b, w)| w * ((b - yc).powi(3) - (a - yc).powi(3)) / 3.0)
        .sum();
    // Q(y) from the low side; between strips Q is continuous, inside a strip quadratic in y.
    const G3: [(f64, f64); 3] = [
        (-0.774_596_669_241_483_4, 5.0 / 9.0),
        (0.0, 8.0 / 9.0),
        (0.774_596_669_241_483_4, 5.0 / 9.0),
    ];
    let mut q0 = 0.0;
    let mut integral = 0.0;
    // Across empty strips (two parts apart) Q stays and nothing is added.
    for &(a, b, w) in &strips {
        let q = |y: f64| q0 + w * ((y - yc).powi(2) - (a - yc).powi(2)) / 2.0;
        let (m, h) = ((a + b) / 2.0, (b - a) / 2.0);
        integral += G3
            .iter()
            .map(|(x, wt)| wt * q(m + x * h).powi(2))
            .sum::<f64>()
            * h
            / w;
        q0 = q(b);
    }
    inertia * inertia / integral
}

/// The material values a composite shape needs: E, G and weight per volume, by material id.
pub type MaterialValues<'a> = &'a dyn Fn(&Id) -> Option<(f64, f64, f64)>;

/// A shape's properties, lengths in metres. `material` gives E, G and weight of the materials a
/// composite shape names.
pub fn properties(s: &Shape, material: MaterialValues) -> Result<SectionProps, Error> {
    properties_in(s, material, 1.0)
}

/// A shape's properties in a model whose length unit is `metres` m (a list section's table is in metres;
/// other shapes are given in the model's unit).
pub fn properties_in(
    s: &Shape,
    material: MaterialValues,
    metres: f64,
) -> Result<SectionProps, Error> {
    if let Shape::Aisc { name, .. } = s {
        return list_properties(name, metres);
    }
    let g = geometry(s)?;
    // Factors of the fill: Ec/Es (A, I, shear areas) and Gc/Gs (J); the weights.
    let (n_e, n_g, weights) = match &g.materials {
        Some((m, fill)) => {
            let (es, gs, ws) = material(m).ok_or_else(|| bad(format!("unknown material {m}")))?;
            let (ec, gc, wc) =
                material(fill).ok_or_else(|| bad(format!("unknown material {fill}")))?;
            if !(es > 0.0 && gs > 0.0) {
                return Err(bad(format!("material {m}: E and G must be > 0")));
            }
            (ec / es, gc / gs, Some((ws, wc)))
        }
        None => (0.0, 0.0, None),
    };
    let mut regions: Vec<(&Region, f64)> = vec![(&g.main, 1.0)];
    if let Some(f) = &g.fill {
        regions.push((f, n_e));
    }
    let mut m = Moments::default();
    for (r, f) in &regions {
        m.add(&region_moments(r), *f);
    }
    if !(m.a > 0.0) {
        return Err(bad("the section has no area"));
    }
    let (hc, vc) = (m.sh / m.a, m.sv / m.a);
    let i33 = m.vv - m.a * vc * vc;
    let i22 = m.hh - m.a * hc * hc;
    let mut i23 = m.hv - m.a * hc * vc;
    if i23.abs() <= 1e-12 * (i22 * i33).sqrt() {
        i23 = 0.0;
    }
    let (lo, hi) = {
        let (mut lo, mut hi) = region_bounds(&g.main);
        if let Some(f) = &g.fill {
            let (l2, h2) = region_bounds(f);
            for d in 0..2 {
                lo[d] = lo[d].min(l2[d]);
                hi[d] = hi[d].max(h2[d]);
            }
        }
        (lo, hi)
    };
    let (as2, as3) = match (g.ring, &g.fill) {
        // A pipe: As = A 3(1 + m²) / 4(1 + m + m²), m = inner / outer radius (A/2 thin, 3A/4 with a
        // pinhole).
        (Some((r, ri)), None) => {
            let m = ri / r;
            let a = region_moments(&g.main).a;
            let s = a * 3.0 * (1.0 + m * m) / (4.0 * (1.0 + m + m * m));
            (s, s)
        }
        _ => (
            shear_area(&regions, 1, lo[1], hi[1]),
            shear_area(&regions, 0, lo[0], hi[0]),
        ),
    };
    let main_j = match (&g.bonded, g.thin_pipe) {
        (Some((outer, line, inside_fill)), _) => {
            let (fi, fo) = if *inside_fill { (n_g, 1.0) } else { (1.0, n_g) };
            let factor = |p: P2| {
                if crate::geom::inside(p, line, 0.0) {
                    fi
                } else {
                    fo
                }
            };
            let (blo, bhi) = bounds(std::slice::from_ref(outer));
            let span = (bhi[0] - blo[0]).max(bhi[1] - blo[1]);
            // The steel walls get about one quadratic element across; the concrete sets the size.
            let size = g.thin.max(span / 40.0);
            face_torsion(outer, &[], std::slice::from_ref(line), &factor, size)?
        }
        (None, thin_pipe) => match thin_pipe {
            Some((r, ri)) => {
                let s = std::f64::consts::TAU / CIRCLE_SIDES as f64;
                let polygon =
                    CIRCLE_SIDES as f64 * s.sin() * (2.0 + s.cos()) / (6.0 * std::f64::consts::PI);
                polygon * std::f64::consts::PI / 2.0 * (r.powi(4) - ri.powi(4))
            }
            None => region_torsion(&g.main, g.thin)?,
        },
    };
    let self_weight = weights.map(|(ws, wc)| {
        ws * region_moments(&g.main).a + g.fill.as_ref().map_or(0.0, |f| wc * region_moments(f).a)
    });
    let mid = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
    Ok(SectionProps {
        A: m.a,
        I22: i22,
        I33: i33,
        I23: i23,
        J: main_j,
        As2: as2,
        As3: as3,
        depth: hi[1] - lo[1],
        width: hi[0] - lo[0],
        centroid_offset: [vc - mid[1], hc - mid[0]],
        self_weight,
        outline: outline(&g.main),
        fill_outline: g.fill.as_ref().map(outline).unwrap_or_default(),
        like: None,
    })
}

/// A list section in the model's unit (`metres` m per unit).
fn list_properties(name: &str, metres: f64) -> Result<SectionProps, Error> {
    let shape = crate::aisc::find(name)
        .ok_or_else(|| bad(format!("{name} is not in the steel section list")))?;
    let p = crate::aisc::properties(shape).map_err(bad)?;
    let k = 1.0 / metres;
    let like = scaled(&p.like, k);
    let g = geometry(&like)?;
    let (lo, hi) = region_bounds(&g.main);
    Ok(SectionProps {
        A: p.A * k * k,
        I22: p.I22 * k.powi(4),
        I33: p.I33 * k.powi(4),
        I23: p.I23 * k.powi(4),
        J: p.J * k.powi(4),
        As2: p.As2 * k * k,
        As3: p.As3 * k * k,
        depth: hi[1] - lo[1],
        width: hi[0] - lo[0],
        centroid_offset: [p.centroid[0] * k, p.centroid[1] * k],
        self_weight: None,
        outline: outline(&g.main),
        fill_outline: Vec::new(),
        like: Some(like),
    })
}

/// A plain shape with its lengths times `k`.
fn scaled(s: &Shape, k: f64) -> Shape {
    let mut v = serde_json::to_value(s).expect("shape serializes");
    if let Some(o) = v.as_object_mut() {
        for (key, x) in o.iter_mut() {
            if key != "type" {
                if let Some(f) = x.as_f64() {
                    *x = (f * k).into();
                }
            }
        }
    }
    serde_json::from_value(v).expect("scaled shape")
}
