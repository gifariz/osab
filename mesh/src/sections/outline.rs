use osab_solver::{Error, Id};

use super::{bad, Shape};
use crate::geom::P2;

/// One region of a shape: polygons (counterclockwise; holes clockwise) and circles (a negative `sign`
/// for a hole), of one material.
#[derive(Debug, Clone, Default)]
pub(super) struct Region {
    pub(super) polys: Vec<Vec<P2>>,
    pub(super) circles: Vec<(P2, f64, f64)>,
}

/// Sides of the polygon a circle becomes for the torsion constant.
pub(super) const CIRCLE_SIDES: usize = 24;

fn rect(h0: f64, h1: f64, v0: f64, v1: f64) -> Vec<P2> {
    vec![[h0, v0], [h1, v0], [h1, v1], [h0, v1]]
}

/// The polygon mirrored (h -> -h when `h`, v -> -v when `v`), kept counterclockwise.
fn mirrored(p: Vec<P2>, h: bool, v: bool) -> Vec<P2> {
    let mut q: Vec<P2> = p
        .into_iter()
        .map(|[a, b]| [if h { -a } else { a }, if v { -b } else { b }])
        .collect();
    if h != v {
        q.reverse();
    }
    q
}

fn positive(what: &str, vals: &[f64]) -> Result<(), Error> {
    if vals.iter().all(|v| v.is_finite() && *v > 0.0) {
        Ok(())
    } else {
        Err(bad(format!("{what}: dimensions must be > 0")))
    }
}

/// The I-section outline (box `width` = the wider flange).
fn i_outline(d: f64, bt: f64, tft: f64, tw: f64, bb: f64, tfb: f64) -> Vec<P2> {
    let (y0, y1) = (-d / 2.0, d / 2.0);
    vec![
        [-bb / 2.0, y0],
        [bb / 2.0, y0],
        [bb / 2.0, y0 + tfb],
        [tw / 2.0, y0 + tfb],
        [tw / 2.0, y1 - tft],
        [bt / 2.0, y1 - tft],
        [bt / 2.0, y1],
        [-bt / 2.0, y1],
        [-bt / 2.0, y1 - tft],
        [-tw / 2.0, y1 - tft],
        [-tw / 2.0, y0 + tfb],
        [-bb / 2.0, y0 + tfb],
    ]
}

/// The I-section's dimensions [depth, top width, top flange, web, bottom width, bottom flange].
fn i_dims(s: &Shape) -> Result<[f64; 6], Error> {
    match s {
        Shape::I {
            depth,
            width,
            flange,
            web,
            bottom_width,
            bottom_flange,
        } => {
            let d = [
                *depth,
                *width,
                *flange,
                *web,
                bottom_width.unwrap_or(*width),
                bottom_flange.unwrap_or(*flange),
            ];
            positive("I-section", &d)?;
            if d[2] + d[5] >= d[0] {
                return Err(bad("I-section: the flanges must be thinner than the depth"));
            }
            if d[3] > d[1].min(d[4]) {
                return Err(bad("I-section: the web must be no wider than the flanges"));
            }
            Ok(d)
        }
        Shape::Aisc { name, .. } => {
            match crate::aisc::find(name).and_then(|l| crate::aisc::properties(l).ok()) {
                Some(crate::aisc::ListProps {
                    like: like @ Shape::I { .. },
                    ..
                }) => i_dims(&like),
                _ => Err(bad("an encased section's core must be an I-section")),
            }
        }
        _ => Err(bad("an encased section's core must be an I-section")),
    }
}

/// The shape's material regions: the main (steel, or the only) material, and the fill (composite), with
/// the thickness that sets the torsion mesh.
pub(super) struct Geometry {
    pub(super) main: Region,
    pub(super) fill: Option<Region>,
    /// The thinnest part, for the torsion mesh.
    pub(super) thin: f64,
    /// Main material and fill material of a composite shape.
    pub(super) materials: Option<(Id, Id)>,
    /// A steel pipe: J is the polar moment of the 24-sided ring.
    pub(super) thin_pipe: Option<(f64, f64)>,
    /// A pipe (steel or concrete): outer and inner radius, for its shear area.
    pub(super) ring: Option<(f64, f64)>,
    /// A composite shape's torsion: the outline of both materials, the line between them, and whether
    /// the inside of that line is the fill (filled sections) or the steel (encased).
    pub(super) bonded: Option<(Vec<P2>, Vec<P2>, bool)>,
}

/// The shape's material regions, checked: each kind of shape is built by its own helper below.
pub(super) fn geometry(s: &Shape) -> Result<Geometry, Error> {
    match s {
        Shape::Rectangle { depth, width } => rectangle_geometry(*depth, *width),
        Shape::I { .. } => i_geometry(s),
        Shape::Channel {
            depth,
            width,
            flange,
            web,
            mirror,
        } => channel_geometry(*depth, *width, *flange, *web, *mirror),
        Shape::Tee {
            depth,
            width,
            flange,
            web,
            mirror,
        } => tee_geometry(*depth, *width, *flange, *web, *mirror),
        Shape::Angle {
            depth,
            width,
            flange,
            web,
            mirror2,
            mirror3,
        } => angle_geometry(*depth, *width, *flange, *web, *mirror2, *mirror3),
        Shape::DoubleAngle {
            depth,
            width,
            flange,
            web,
            gap,
            mirror,
        } => double_angle_geometry(*depth, *width, *flange, *web, *gap, *mirror),
        Shape::DoubleChannel {
            depth,
            width,
            flange,
            web,
            gap,
        } => double_channel_geometry(*depth, *width, *flange, *web, *gap),
        Shape::Box {
            depth,
            width,
            flange,
            web,
        } => box_geometry(*depth, *width, *flange, *web),
        Shape::Pipe { diameter, wall } | Shape::ConcretePipe { diameter, wall } => {
            pipe_geometry(*diameter, *wall, matches!(s, Shape::Pipe { .. }))
        }
        Shape::Circle { diameter } => circle_geometry(*diameter),
        Shape::ConcreteTee {
            depth,
            width,
            flange,
            web,
            web_tip,
            mirror,
        } => concrete_tee_geometry(*depth, *width, *flange, *web, *web_tip, *mirror),
        Shape::ConcreteL {
            depth,
            width,
            flange,
            web,
            web_tip,
            mirror2,
            mirror3,
        } => concrete_l_geometry(*depth, *width, *flange, *web, *web_tip, *mirror2, *mirror3),
        Shape::Cross {
            depth,
            width,
            flange,
            web,
        } => cross_geometry(*depth, *width, *flange, *web),
        Shape::Trapezoid {
            depth,
            width,
            bottom_width,
        } => trapezoid_geometry(*depth, *width, *bottom_width),
        Shape::FilledTube {
            depth,
            width,
            flange,
            web,
            material,
            fill,
        } => filled_tube_geometry(*depth, *width, *flange, *web, material, fill),
        Shape::FilledPipe {
            diameter,
            wall,
            material,
            fill,
        } => filled_pipe_geometry(*diameter, *wall, material, fill),
        Shape::EncasedRectangle {
            depth,
            width,
            core,
            material,
            encasement,
        } => encased_rectangle_geometry(*depth, *width, core, material, encasement),
        Shape::Aisc { .. } => Err(bad("a list section has no geometry of its own")),
        Shape::EncasedCircle {
            diameter,
            core,
            material,
            encasement,
        } => encased_circle_geometry(*diameter, core, material, encasement),
    }
}

/// A shape of one material made of these polygons, `thin` its thinnest part.
fn single_material(polys: Vec<Vec<P2>>, thin: f64) -> Geometry {
    Geometry {
        main: Region {
            polys,
            circles: Vec::new(),
        },
        fill: None,
        thin,
        materials: None,
        thin_pipe: None,
        ring: None,
        bonded: None,
    }
}

/// A solid rectangle, centred.
fn rectangle_geometry(depth: f64, width: f64) -> Result<Geometry, Error> {
    positive("rectangle", &[depth, width])?;
    Ok(single_material(
        vec![rect(-width / 2.0, width / 2.0, -depth / 2.0, depth / 2.0)],
        depth.min(width),
    ))
}

/// An I-section.
fn i_geometry(s: &Shape) -> Result<Geometry, Error> {
    let [d, bt, tft, tw, bb, tfb] = i_dims(s)?;
    Ok(single_material(
        vec![i_outline(d, bt, tft, tw, bb, tfb)],
        tft.min(tw).min(tfb),
    ))
}

/// A channel: web on the +3 side, flanges towards -3 (`mirror`: the other way).
fn channel_geometry(d: f64, b: f64, tf: f64, tw: f64, mirror: bool) -> Result<Geometry, Error> {
    positive("channel", &[d, b, tf, tw])?;
    if 2.0 * tf >= d || tw >= b {
        return Err(bad("channel: the flanges or the web are too thick"));
    }
    let (h0, h1, y0, y1) = (-b / 2.0, b / 2.0, -d / 2.0, d / 2.0);
    let points = vec![
        [h0, y0],
        [h1, y0],
        [h1, y1],
        [h0, y1],
        [h0, y1 - tf],
        [h1 - tw, y1 - tf],
        [h1 - tw, y0 + tf],
        [h0, y0 + tf],
    ];
    Ok(single_material(
        vec![mirrored(points, mirror, false)],
        tf.min(tw),
    ))
}

/// A tee: flange at the top (`mirror`: at the bottom).
fn tee_geometry(d: f64, b: f64, tf: f64, tw: f64, mirror: bool) -> Result<Geometry, Error> {
    positive("tee", &[d, b, tf, tw])?;
    if tf >= d || tw > b {
        return Err(bad("tee: the flange or the web is too thick"));
    }
    let (y0, y1) = (-d / 2.0, d / 2.0);
    let points = vec![
        [-tw / 2.0, y0],
        [tw / 2.0, y0],
        [tw / 2.0, y1 - tf],
        [b / 2.0, y1 - tf],
        [b / 2.0, y1],
        [-b / 2.0, y1],
        [-b / 2.0, y1 - tf],
        [-tw / 2.0, y1 - tf],
    ];
    Ok(single_material(
        vec![mirrored(points, false, mirror)],
        tf.min(tw),
    ))
}

/// An angle (its vertical leg of one thickness), mirrored about local 2 and/or local 3.
fn angle_geometry(
    d: f64,
    b: f64,
    tf: f64,
    tw: f64,
    mirror2: bool,
    mirror3: bool,
) -> Result<Geometry, Error> {
    positive("angle", &[d, b, tf, tw])?;
    if tf >= d || tw >= b {
        return Err(bad("angle: the legs are too thick"));
    }
    Ok(single_material(
        vec![mirrored(angle_outline(d, b, tf, tw, tw), mirror2, mirror3)],
        tf.min(tw),
    ))
}

/// Two angles back to back `gap` apart (one outline when they touch).
fn double_angle_geometry(
    d: f64,
    b: f64,
    tf: f64,
    tw: f64,
    gap: f64,
    mirror: bool,
) -> Result<Geometry, Error> {
    positive("double angle", &[d, b, tf, tw])?;
    let leg = (b - gap) / 2.0;
    if !(gap >= 0.0) || tf >= d || tw >= leg {
        return Err(bad(
            "double angle: the legs are too thick or the gap too wide",
        ));
    }
    // The right angle: vertical leg at the gap, horizontal leg at the top, outwards.
    let (y0, y1, g) = (-d / 2.0, d / 2.0, gap / 2.0);
    let right = vec![
        [g, y0],
        [g + tw, y0],
        [g + tw, y1 - tf],
        [b / 2.0, y1 - tf],
        [b / 2.0, y1],
        [g, y1],
    ];
    let left = mirrored(right.clone(), true, false);
    let polys = if gap > 0.0 {
        vec![
            mirrored(right, false, mirror),
            mirrored(left, false, mirror),
        ]
    } else {
        // Touching: one outline.
        let points = vec![
            [-tw, y0],
            [tw, y0],
            [tw, y1 - tf],
            [b / 2.0, y1 - tf],
            [b / 2.0, y1],
            [-b / 2.0, y1],
            [-b / 2.0, y1 - tf],
            [-tw, y1 - tf],
        ];
        vec![mirrored(points, false, mirror)]
    };
    Ok(single_material(polys, tf.min(tw)))
}

/// Two channels back to back `gap` apart (one I-like outline when they touch).
fn double_channel_geometry(d: f64, b: f64, tf: f64, tw: f64, gap: f64) -> Result<Geometry, Error> {
    positive("double channel", &[d, b, tf, tw])?;
    let leg = (b - gap) / 2.0;
    if !(gap >= 0.0) || 2.0 * tf >= d || tw >= leg {
        return Err(bad(
            "double channel: the parts are too thick or the gap too wide",
        ));
    }
    let (y0, y1, g) = (-d / 2.0, d / 2.0, gap / 2.0);
    let right = vec![
        [g, y0],
        [b / 2.0, y0],
        [b / 2.0, y0 + tf],
        [g + tw, y0 + tf],
        [g + tw, y1 - tf],
        [b / 2.0, y1 - tf],
        [b / 2.0, y1],
        [g, y1],
    ];
    let polys = if gap > 0.0 {
        let left = mirrored(right.clone(), true, false);
        vec![right, left]
    } else {
        vec![i_like_double_channel(d, b, tf, tw)]
    };
    Ok(single_material(polys, tf.min(tw)))
}

/// A box: the outer rectangle and the inner one as a clockwise hole.
fn box_geometry(d: f64, b: f64, tf: f64, tw: f64) -> Result<Geometry, Error> {
    positive("box", &[d, b, tf, tw])?;
    if 2.0 * tf >= d || 2.0 * tw >= b {
        return Err(bad("box: the walls are too thick"));
    }
    let mut hole = rect(-b / 2.0 + tw, b / 2.0 - tw, -d / 2.0 + tf, d / 2.0 - tf);
    hole.reverse();
    Ok(single_material(
        vec![rect(-b / 2.0, b / 2.0, -d / 2.0, d / 2.0), hole],
        tf.min(tw),
    ))
}

/// A pipe as two circles (`steel`: a steel pipe, whose J is the thin-wall polar moment).
fn pipe_geometry(diameter: f64, wall: f64, steel: bool) -> Result<Geometry, Error> {
    positive("pipe", &[diameter, wall])?;
    if 2.0 * wall >= diameter {
        return Err(bad("pipe: the wall is too thick"));
    }
    let (r, ri) = (diameter / 2.0, diameter / 2.0 - wall);
    Ok(Geometry {
        main: Region {
            polys: Vec::new(),
            circles: vec![([0.0, 0.0], r, 1.0), ([0.0, 0.0], ri, -1.0)],
        },
        fill: None,
        thin: wall,
        materials: None,
        thin_pipe: steel.then_some((r, ri)),
        ring: Some((r, ri)),
        bonded: None,
    })
}

/// A solid circle.
fn circle_geometry(diameter: f64) -> Result<Geometry, Error> {
    positive("circle", &[diameter])?;
    Ok(Geometry {
        main: Region {
            polys: Vec::new(),
            circles: vec![([0.0, 0.0], diameter / 2.0, 1.0)],
        },
        fill: None,
        thin: diameter,
        materials: None,
        thin_pipe: None,
        ring: None,
        bonded: None,
    })
}

/// A concrete tee whose web tapers from `twf` at the flange to `web_tip` at its tip.
fn concrete_tee_geometry(
    d: f64,
    b: f64,
    tf: f64,
    twf: f64,
    web_tip: Option<f64>,
    mirror: bool,
) -> Result<Geometry, Error> {
    let twt = web_tip.unwrap_or(twf);
    positive("concrete tee", &[d, b, tf, twf, twt])?;
    if tf >= d || twf.max(twt) > b {
        return Err(bad("concrete tee: the flange or the web is too thick"));
    }
    let (y0, y1) = (-d / 2.0, d / 2.0);
    let points = vec![
        [-twt / 2.0, y0],
        [twt / 2.0, y0],
        [twf / 2.0, y1 - tf],
        [b / 2.0, y1 - tf],
        [b / 2.0, y1],
        [-b / 2.0, y1],
        [-b / 2.0, y1 - tf],
        [-twf / 2.0, y1 - tf],
    ];
    Ok(single_material(
        vec![mirrored(points, false, mirror)],
        tf.min(twt).min(twf),
    ))
}

/// A concrete L whose vertical leg tapers from `twc` at the corner to `web_tip` at its tip.
fn concrete_l_geometry(
    d: f64,
    b: f64,
    tf: f64,
    twc: f64,
    web_tip: Option<f64>,
    mirror2: bool,
    mirror3: bool,
) -> Result<Geometry, Error> {
    let twt = web_tip.unwrap_or(twc);
    positive("concrete L", &[d, b, tf, twc, twt])?;
    if tf >= d || twc.max(twt) >= b {
        return Err(bad("concrete L: the legs are too thick"));
    }
    Ok(single_material(
        vec![mirrored(
            angle_outline(d, b, tf, twc, twt),
            mirror2,
            mirror3,
        )],
        tf.min(twc).min(twt),
    ))
}

/// A cross: a horizontal bar `b` x `tf` and a vertical bar `d` x `tw`, both centred.
fn cross_geometry(d: f64, b: f64, tf: f64, tw: f64) -> Result<Geometry, Error> {
    positive("cross", &[d, b, tf, tw])?;
    if tf >= d || tw >= b {
        return Err(bad("cross: the bars are too thick"));
    }
    // Half the width and depth, and half the vertical (web) and horizontal (flange) bar thickness.
    let (h, v, a, c) = (b / 2.0, d / 2.0, tw / 2.0, tf / 2.0);
    let points = vec![
        [-a, -v],
        [a, -v],
        [a, -c],
        [h, -c],
        [h, c],
        [a, c],
        [a, v],
        [-a, v],
        [-a, c],
        [-h, c],
        [-h, -c],
        [-a, -c],
    ];
    Ok(single_material(vec![points], tf.min(tw)))
}

/// A trapezoid: `b` wide at the top, `bb` at the bottom.
fn trapezoid_geometry(d: f64, b: f64, bb: f64) -> Result<Geometry, Error> {
    positive("trapezoid", &[d, b, bb])?;
    let points = vec![
        [-bb / 2.0, -d / 2.0],
        [bb / 2.0, -d / 2.0],
        [b / 2.0, d / 2.0],
        [-b / 2.0, d / 2.0],
    ];
    Ok(single_material(vec![points], d.min(b.min(bb))))
}

/// A concrete-filled box: the steel box, and its inside as the fill.
fn filled_tube_geometry(
    d: f64,
    b: f64,
    tf: f64,
    tw: f64,
    material: &Id,
    fill: &Id,
) -> Result<Geometry, Error> {
    let mut g = geometry(&Shape::Box {
        depth: d,
        width: b,
        flange: tf,
        web: tw,
    })?;
    let core = rect(-b / 2.0 + tw, b / 2.0 - tw, -d / 2.0 + tf, d / 2.0 - tf);
    g.fill = Some(Region {
        polys: vec![core.clone()],
        circles: Vec::new(),
    });
    g.materials = Some((material.clone(), fill.clone()));
    g.bonded = Some((rect(-b / 2.0, b / 2.0, -d / 2.0, d / 2.0), core, true));
    Ok(g)
}

/// A concrete-filled pipe: the steel ring and the core, each circle as a 32-sided polygon.
fn filled_pipe_geometry(
    diameter: f64,
    wall: f64,
    material: &Id,
    fill: &Id,
) -> Result<Geometry, Error> {
    positive("filled pipe", &[diameter, wall])?;
    if 2.0 * wall >= diameter {
        return Err(bad("filled pipe: the wall is too thick"));
    }
    // Every circle of a filled pipe counts as the inscribed 32-sided polygon.
    let outer = sided([0.0, 0.0], diameter / 2.0, 32);
    let core = sided([0.0, 0.0], diameter / 2.0 - wall, 32);
    let mut hole = core.clone();
    hole.reverse();
    Ok(Geometry {
        main: Region {
            polys: vec![outer.clone(), hole],
            circles: Vec::new(),
        },
        fill: Some(Region {
            polys: vec![core.clone()],
            circles: Vec::new(),
        }),
        thin: wall,
        materials: Some((material.clone(), fill.clone())),
        thin_pipe: None,
        ring: None,
        bonded: Some((outer, core, true)),
    })
}

/// A steel I-section in a concrete rectangle: the steel, and the concrete around it.
fn encased_rectangle_geometry(
    d: f64,
    b: f64,
    core: &Shape,
    material: &Id,
    encasement: &Id,
) -> Result<Geometry, Error> {
    positive("encased rectangle", &[d, b])?;
    let [cd, bt, tft, tw, bb, tfb] = i_dims(core)?;
    if cd >= d || bt.max(bb) >= b {
        return Err(bad("encased rectangle: the I-section must fit inside"));
    }
    let steel = i_outline(cd, bt, tft, tw, bb, tfb);
    let steel_line = steel.clone();
    let outer = rect(-b / 2.0, b / 2.0, -d / 2.0, d / 2.0);
    let mut hole = steel.clone();
    hole.reverse();
    Ok(Geometry {
        main: Region {
            polys: vec![steel],
            circles: Vec::new(),
        },
        fill: Some(Region {
            polys: vec![outer.clone(), hole],
            circles: Vec::new(),
        }),
        thin: tft.min(tw).min(tfb),
        materials: Some((material.clone(), encasement.clone())),
        thin_pipe: None,
        ring: None,
        bonded: Some((outer, steel_line, false)),
    })
}

/// A steel I-section in a concrete circle: the steel, and the concrete around it.
fn encased_circle_geometry(
    diameter: f64,
    core: &Shape,
    material: &Id,
    encasement: &Id,
) -> Result<Geometry, Error> {
    positive("encased circle", &[diameter])?;
    let [cd, bt, tft, tw, bb, tfb] = i_dims(core)?;
    // The distance from the centre to a flange tip.
    let corner = |w: f64| ((cd / 2.0).powi(2) + (w / 2.0).powi(2)).sqrt();
    if corner(bt).max(corner(bb)) >= diameter / 2.0 {
        return Err(bad("encased circle: the I-section must fit inside"));
    }
    let steel = i_outline(cd, bt, tft, tw, bb, tfb);
    let steel_line = steel.clone();
    // The concrete circle counts as the 24-sided polygon in every property.
    let outer = polygon([0.0, 0.0], diameter / 2.0);
    let mut hole = steel.clone();
    hole.reverse();
    Ok(Geometry {
        main: Region {
            polys: vec![steel],
            circles: Vec::new(),
        },
        fill: Some(Region {
            polys: vec![outer.clone(), hole],
            circles: Vec::new(),
        }),
        thin: tft.min(tw).min(tfb),
        materials: Some((material.clone(), encasement.clone())),
        thin_pipe: None,
        ring: None,
        bonded: Some((outer, steel_line, false)),
    })
}

/// An angle (or concrete L) outline: horizontal leg at the bottom, vertical leg on the +3 side, its
/// inner face from `twc` thick at the corner to `twt` at the tip.
fn angle_outline(d: f64, b: f64, tf: f64, twc: f64, twt: f64) -> Vec<P2> {
    let (h0, h1, y0, y1) = (-b / 2.0, b / 2.0, -d / 2.0, d / 2.0);
    vec![
        [h0, y0],
        [h1, y0],
        [h1, y1],
        [h1 - twt, y1],
        [h1 - twc, y0 + tf],
        [h0, y0 + tf],
    ]
}

/// Two channels back to back with no gap: one outline (webs together).
fn i_like_double_channel(d: f64, b: f64, tf: f64, tw: f64) -> Vec<P2> {
    i_outline(d, b, tf, 2.0 * tw, b, tf)
}

/// The inscribed 24-sided polygon of a circle (counterclockwise, a corner on the +h axis).
fn polygon(c: P2, rad: f64) -> Vec<P2> {
    sided(c, rad, CIRCLE_SIDES)
}

/// The inscribed polygon of `n` sides of a circle (counterclockwise, a corner on the +h axis).
fn sided(c: P2, rad: f64, n: usize) -> Vec<P2> {
    (0..n)
        .map(|k| {
            let t = std::f64::consts::TAU * k as f64 / n as f64;
            [c[0] + rad * t.cos(), c[1] + rad * t.sin()]
        })
        .collect()
}

pub(super) fn bounds(polys: &[Vec<P2>]) -> (P2, P2) {
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for p in polys {
        for q in p {
            for d in 0..2 {
                lo[d] = lo[d].min(q[d]);
                hi[d] = hi[d].max(q[d]);
            }
        }
    }
    (lo, hi)
}

pub(super) fn region_bounds(r: &Region) -> (P2, P2) {
    let (mut lo, mut hi) = bounds(&r.polys);
    for &(c, rad, sign) in &r.circles {
        if sign > 0.0 {
            for d in 0..2 {
                lo[d] = lo[d].min(c[d] - rad);
                hi[d] = hi[d].max(c[d] + rad);
            }
        }
    }
    (lo, hi)
}

/// The outline polygons of a region for drawing (circles as 48-sided polygons).
pub(super) fn outline(r: &Region) -> Vec<Vec<P2>> {
    let mut out = r.polys.clone();
    for &(c, rad, sign) in &r.circles {
        let mut p: Vec<P2> = (0..48)
            .map(|k| {
                let t = std::f64::consts::TAU * k as f64 / 48.0;
                [c[0] + rad * t.cos(), c[1] + rad * t.sin()]
            })
            .collect();
        if sign < 0.0 {
            p.reverse();
        }
        out.push(p);
    }
    out
}
