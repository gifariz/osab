//! The frame element of the analysis: its stiffness, its rigid ends and its principal axes.

use std::collections::HashMap;

use crate::axes::{self, Axes};
use crate::dof::NDF;
use crate::elements::{self, frame, LocalLoad, Props};
use crate::model::{coords, length, Frame, Id, Model, Release};

#[derive(Clone)]
pub(crate) struct Elem {
    pub(crate) nodes: [usize; 2],
    /// The axes the element is analysed in: the frame's local axes, or for a section with a product of
    /// inertia (I23) its principal axes, turned by `turn` (radians) about local 1.
    pub(crate) axes: Axes,
    /// The frame's local axes (member loads in local 2 and 3, results).
    pub(crate) geo: Axes,
    pub(crate) turn: f64,
    pub(crate) props: Props,
    /// Local stiffness without end releases (for recovering the released end displacements).
    pub(crate) k_full: [[f64; 12]; 12],
    /// Released local DOFs (end releases), all false for most frames.
    pub(crate) rel: [bool; 12],
    /// Global stiffness at the joints, with the released DOFs condensed out.
    pub(crate) k_global: [[f64; 12]; 12],
    /// Rigid arms from the joints to the element's ends (an insertion point that changes the stiffness).
    pub(crate) arms: Option<[[f64; 3]; 2]>,
    /// Where the element starts (end i: its joint plus the arm).
    pub(crate) start: [f64; 3],
    /// The frame's length between its joints (the drawn frame).
    pub(crate) drawn: f64,
}

impl Elem {
    /// Scale all elastic rigidities from the reference element, including condensed releases.
    pub(crate) fn scaled(&self, share: f64) -> Self {
        let mut out = self.clone();
        out.props.e *= share;
        out.props.g *= share;
        for x in out.k_full.iter_mut().chain(&mut out.k_global).flatten() {
            *x *= share
        }
        out
    }

    /// Extension, twist and rotations relative to the chord in the principal axes.
    /// End releases are part of the element, so use the joint motion before condensation.
    pub(crate) fn deformations(&self, mut u: [f64; 12]) -> [f64; 6] {
        if let Some(arms) = &self.arms {
            crate::arms::to_ends(&mut u, arms)
        }
        let v = axes::vec12_to_local(&self.axes, &u);
        let y = -(v[8] - v[2]) / self.props.l;
        let z = (v[7] - v[1]) / self.props.l;
        [
            v[6] - v[0],
            v[9] - v[3],
            v[4] - y,
            v[5] - z,
            v[10] - y,
            v[11] - z,
        ]
    }

    /// End forces through the unreleased flexibility without shear.
    /// The caller converts the current-modulus strain to its E28 value.
    pub(crate) fn end_deformations(
        &self,
        u: [f64; 12],
        fixed: &[f64; 12],
        loads: &[LocalLoad],
    ) -> [f64; 6] {
        let (f, _, _) = self.end_forces_at(u, fixed, loads);
        let mut d = [0.; 6];
        d[0] = (f[6] - f[0]) * 0.5 * self.props.l / (self.props.e * self.props.a);
        d[1] = self.deformations(u)[1];
        let k = frame::local_stiffness(&Props {
            as2: 0.,
            as3: 0.,
            pd: 0.,
            ..self.props.clone()
        });
        for i in [4, 5] {
            let j = i + 6;
            let det = k[i][i] * k[j][j] - k[i][j] * k[j][i];
            if det > 0. {
                d[i - 2] = (k[j][j] * f[i] - k[i][j] * f[j]) / det;
                d[i] = (k[i][i] * f[j] - k[j][i] * f[i]) / det;
            }
        }
        d
    }

    /// One representative with the first end fixed in translation and no chord rotation.
    pub(crate) fn own_motion(&self, d: &[f64]) -> [f64; 12] {
        let mut v = [0.; 12];
        v[6] = d[0];
        if d.len() > 1 {
            v[9] = d[1];
            v[4..6].copy_from_slice(&d[2..4]);
            v[10..12].copy_from_slice(&d[4..6])
        }
        let mut u = axes::vec12_to_global(&self.axes, &v);
        if let Some(arms) = &self.arms {
            crate::arms::from_ends(&mut u, arms)
        }
        u
    }

    /// A member load's distances (along the drawn frame, from joint i) to distances along the element: the
    /// same share of each, so a load at a share of the drawn frame acts at that share of the element. They
    /// differ only when an insertion point's joint offsets change the length between the element's ends
    /// (offsets that differ at the two ends, or along local 1); a distributed load keeps its value per
    /// length of the element.
    pub(crate) fn load_scale(&self) -> f64 {
        let l = self.props.l;
        if self.arms.is_none() || (l - self.drawn).abs() <= 1e-12 * self.drawn {
            1.0
        } else {
            l / self.drawn
        }
    }

    /// Sets `k_full` and `k_global` from the element's properties (its P-Delta axial force included).
    pub(crate) fn stiffen(&mut self) {
        self.k_full = elements::local_stiffness(&self.props);
        self.k_global = self.global_stiffness(&self.props);
    }

    /// The stiffness at the joints (global axes, released DOFs condensed) for the properties `props`.
    pub(crate) fn global_stiffness(&self, props: &Props) -> [[f64; 12]; 12] {
        let rel = &self.rel;
        // Releases act at the clear-length ends: inside the member when it has end offsets.
        let k_local = if frame::hinged_inside(props, rel) {
            frame::hinged_stiffness(props, rel)
        } else if rel.contains(&true) {
            frame::condense(&elements::local_stiffness(props), &[0.0; 12], rel).0
        } else {
            elements::local_stiffness(props)
        };
        let mut k_global = axes::mat12_to_global(&self.axes, &k_local);
        if let Some(arms) = &self.arms {
            let flat: Vec<f64> = k_global.iter().flatten().copied().collect();
            let k = crate::arms::stiffness(&flat, arms);
            k_global = std::array::from_fn(|r| std::array::from_fn(|c| k[r * 12 + c]));
        }
        k_global
    }

    /// Local end forces (nodes on the element) and local end displacements (released DOFs filled) from
    /// the joint displacements `u`, the fixed-end forces `fef` and the member loads; and the hinges
    /// inside the member.
    pub(crate) fn end_forces(
        &self,
        u: &[f64],
        fef: &[f64; 12],
        loads: &[LocalLoad],
    ) -> ([f64; 12], [f64; 12], frame::Hinges) {
        let mut ug = [0.0; 12];
        for a in 0..12 {
            ug[a] = u[self.nodes[a / NDF] * NDF + a % NDF];
        }
        self.end_forces_at(ug, fef, loads)
    }
    pub(crate) fn end_forces_at(
        &self,
        mut ug: [f64; 12],
        fef: &[f64; 12],
        loads: &[LocalLoad],
    ) -> ([f64; 12], [f64; 12], frame::Hinges) {
        if let Some(arms) = &self.arms {
            crate::arms::to_ends(&mut ug, arms);
        }
        let mut ul = axes::vec12_to_local(&self.axes, &ug);
        let mut hinges = frame::Hinges::default();
        let mut end = *fef;
        if frame::hinged_inside(&self.props, &self.rel) {
            (end, hinges) = frame::hinged_end_forces(&self.props, &self.rel, loads, &ul);
        } else {
            if self.rel.contains(&true) {
                if self.props.pd != 0.0 && frame::bending_release(&self.rel) {
                    let plain = frame::local_stiffness(&Props {
                        pd: 0.0,
                        as2: 0.0,
                        as3: 0.0,
                        ..self.props.clone()
                    });
                    let mut shape = ul;
                    frame::released_displacements(&plain, &[0.0; 12], &self.rel, &mut shape);
                    hinges.shape_ends = Some(shape);
                }
                frame::released_displacements(&self.k_full, fef, &self.rel, &mut ul);
            }
            for a in 0..12 {
                end[a] += (0..12).map(|b| self.k_full[a][b] * ul[b]).sum::<f64>();
            }
            for (e, r) in end.iter_mut().zip(&self.rel) {
                if *r {
                    *e = 0.0; // zero by construction; drop the round-off
                }
            }
        }
        (end, ul, hinges)
    }
}

/// For a piece of length `l` of which rigid ends leave only a sliver of `free` length flexible: how many times
/// stiffer than its section it bends and shears over its whole length instead, so that it turns as the sliver would
/// (docs/SOURCES.md). Rigid ends on such a sliver would make it stiffer still sideways, by the square of `l / free`,
/// and take most digits of the solution. A sliver is less than a hundredth of the section's radius of gyration `r`
/// and a tenth of the piece; it counts as at least a thousandth of `r`. None: the rigid ends stay.
fn sliver(l: f64, free: f64, r: f64) -> Option<f64> {
    let r = if r.is_finite() { r } else { l };
    (free < (0.01 * r).min(0.1 * l)).then(|| l / free.max((1e-3 * r).min(0.1 * l)))
}

/// Scale on rigid lengths so that at least a thousandth of a member stays flexible.
pub(crate) fn rigid_cap(off: &[f64; 2], l: f64, rz: [f64; 2]) -> f64 {
    let rigid = rz[0] * off[0] + rz[1] * off[1];
    if rigid > 0.999 * l {
        0.999 * l / rigid
    } else {
        1.0
    }
}

/// Bending of a section with a product of inertia I23: its principal axes are local 2-3 turned by
/// `turn` about local 1 (tan 2 turn = 2 I23 / (I33 - I22), within 45 degrees), with the principal
/// moments of inertia. The shear areas turn with them as flexibilities (1/As), leaving out the coupling
/// term: shear deformation is small next to bending in such members.
pub(crate) struct Principal {
    pub(crate) i33: f64,
    pub(crate) i22: f64,
    pub(crate) as2: f64,
    pub(crate) as3: f64,
    pub(crate) turn: f64,
}

impl Principal {
    pub(crate) fn of(i33: f64, i22: f64, i23: f64, as2: f64, as3: f64) -> Principal {
        if i23 == 0.0 {
            return Principal {
                i33,
                i22,
                as2,
                as3,
                turn: 0.0,
            };
        }
        let turn = if i33 == i22 {
            std::f64::consts::FRAC_PI_4.copysign(i23)
        } else {
            0.5 * (2.0 * i23 / (i33 - i22)).atan()
        };
        let (s, c) = turn.sin_cos();
        let flex = |a: f64| if a > 0.0 { 1.0 / a } else { 0.0 };
        let area = |f: f64| if f > 0.0 { 1.0 / f } else { 0.0 };
        let (f2, f3) = (flex(as2), flex(as3));
        Principal {
            i33: i33 * c * c + i22 * s * s + 2.0 * i23 * s * c,
            i22: i33 * s * s + i22 * c * c - 2.0 * i23 * s * c,
            as2: area(c * c * f2 + s * s * f3),
            as3: area(s * s * f2 + c * c * f3),
            turn,
        }
    }
}

/// Local axes 2 and 3 turned by `turn` (radians) about local 1.
pub(crate) fn turned(ax: &Axes, turn: f64) -> Axes {
    if turn == 0.0 {
        return *ax;
    }
    let (s, c) = turn.sin_cos();
    let mix =
        |a: [f64; 3], b: [f64; 3], p: f64, q: f64| std::array::from_fn(|k| p * a[k] + q * b[k]);
    [ax[0], mix(ax[1], ax[2], c, s), mix(ax[1], ax[2], -s, c)]
}

/// The frame element of frame `e` (end length offsets `off`): its properties, axes and stiffness.
pub(crate) fn frame_element(
    model: &Model,
    e: &Frame,
    off: &[f64; 2],
    node_index: &HashMap<&Id, usize>,
) -> Elem {
    let ni = node_index[&e.nodes[0]];
    let nj = node_index[&e.nodes[1]];
    let (a, b) = (&model.nodes[ni], &model.nodes[nj]);
    let mat = model.material(&e.material).unwrap();
    let sec = model.section(&e.section).unwrap();
    // Property modifiers: the section's times the frame's own (a beam's torsion modifier of 1 replaced
    // by the model's beam torsion factor when it has one).
    let m = model.stiffness_modifiers(e);
    // Rigid-zone factor of each end in each bending plane: a release makes the whole offset at
    // its end rigid in its own plane (V2 or M3: the 1-2 plane; V3 or M2: the 1-3 plane), P and T
    // change nothing (the hinge sits at the clear-length end, the offset behind it does
    // not bend; B48 D, B54, B55).
    let zone = |plane: [Release; 2]| {
        [&e.releases.i, &e.releases.j].map(|r| {
            if r.iter().any(|x| plane.contains(x)) {
                1.0
            } else {
                e.rigid_zone
            }
        })
    };
    let (z12, z13) = (
        zone([Release::V2, Release::M3]),
        zone([Release::V3, Release::M2]),
    );
    // An insertion point that changes the stiffness: the element runs between the section's
    // centroids, tied to the joints by rigid arms.
    let arms = model.frame_arms(e, coords(a), coords(b));
    let ends = match arms {
        Some([ai, aj]) => [axes::add(coords(a), ai), axes::add(coords(b), aj)],
        None => [coords(a), coords(b)],
    };
    let d = axes::sub(ends[1], ends[0]);
    let l = axes::dot(d, d).sqrt();
    // A frame mirrored about one local axis (2 or 3, not both) mirrors its section: the product of
    // inertia changes sign, and the member bends about the mirrored principal axes.
    let mirrored = e.insertion.is_some_and(|i| i.mirror2 != i.mirror3);
    let i23 = if mirrored { -sec.I23 } else { sec.I23 };
    let bend = Principal::of(
        sec.I33 * m.I33,
        sec.I22 * m.I22,
        i23 * (m.I22 * m.I33).sqrt(),
        sec.As2 * m.As2,
        sec.As3 * m.As3,
    );
    let (ev, gv) = (mat.e, mat.shear_modulus());
    // A nonprismatic section: its rigidities along the element, and those at its middle as the
    // scalar properties (they give its P-Delta geometric stiffness).
    let profile = model.nonprismatic_profile(e, l, *off, &m, ev, gv);
    let (sa, sj, bend) = match &profile {
        Some(pr) => {
            let r = pr.at(l / 2.0);
            let bend = Principal {
                i22: r.ei22 / ev,
                i33: r.ei33 / ev,
                as2: r.gas2 / gv,
                as3: r.gas3 / gv,
                turn: 0.0,
            };
            (r.ea / ev, r.gj / gv, bend)
        }
        None => (sec.A * m.A, sec.J * m.J, bend),
    };
    // A piece the mesh step cut inside a rigid zone (at a joint on it, or beside a hinge at the clear length's end)
    // bends over its whole length, many times stiffer (`sliver`). With a release at its end the hinge sits inside it:
    // the rigid ends stay.
    let (mut z12, mut z13, mut bend, mut profile) = (z12, z13, bend, profile);
    if !frame::bending_release(&e.releases.mask()) {
        let r = (sec.I33.max(sec.I22) / sec.A).sqrt();
        let by = |z: [f64; 2]| sliver(l, l - z[0] * off[0] - z[1] * off[1], r);
        let (by33, by22) = (by(z12), by(z13));
        if let Some(k) = by33 {
            z12 = [0.0; 2];
            bend.i33 *= k;
            bend.as2 *= k;
        }
        if let Some(k) = by22 {
            z13 = [0.0; 2];
            bend.i22 *= k;
            bend.as3 *= k;
        }
        if let (Some(p), true) = (&mut profile, by33.or(by22).is_some()) {
            p.stiffen([by33.unwrap_or(1.0), by22.unwrap_or(1.0)]);
        }
    }
    let props = Props {
        kind: e.kind,
        e: ev,
        g: gv,
        a: sa,
        i22: bend.i22,
        i33: bend.i33,
        j: sj,
        as2: bend.as2,
        as3: bend.as3,
        l,
        // A piece with a release wholly inside a rigid zone keeps a sliver of flexible length, so its
        // stiffness stays finite.
        ri: z12[0] * off[0] * rigid_cap(off, l, z12),
        rj: z12[1] * off[1] * rigid_cap(off, l, z12),
        ri3: z13[0] * off[0] * rigid_cap(off, l, z13),
        rj3: z13[1] * off[1] * rigid_cap(off, l, z13),
        oi: off[0],
        oj: off[1],
        pd: 0.0,
        geometric_stiffness: match model
            .p_delta
            .as_ref()
            .map(|p| p.geometric_stiffness)
            .unwrap_or_default()
        {
            crate::model::GeometricStiffness::Consistent => elements::FrameGeometric::Consistent,
            crate::model::GeometricStiffness::ChordOnly => elements::FrameGeometric::ChordOnly,
            crate::model::GeometricStiffness::ChordJointToJoint => {
                elements::FrameGeometric::ChordJointToJoint
            }
        },
        profile: profile.map(std::sync::Arc::new),
        x0: 0.0,
    };
    let geo = axes::local_axes(ends[0], ends[1], e.angle);
    let mut el = Elem {
        nodes: [ni, nj],
        axes: turned(&geo, bend.turn),
        geo,
        turn: bend.turn,
        props,
        k_full: [[0.0; 12]; 12],
        rel: e.releases.mask(),
        k_global: [[0.0; 12]; 12],
        arms,
        start: ends[0],
        drawn: length(a, b),
    };
    el.stiffen();
    el
}
