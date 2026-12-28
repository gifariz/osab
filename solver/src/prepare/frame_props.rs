use crate::model::{
    coords, Area, AreaCardinal, AreaModifiers, Frame, FrameModifiers, InsertionOffsets, Material,
    MaterialType, Model, Node, Nonprismatic, NonprismaticPart, NonprismaticSegment, Section,
    SlabType,
};

impl Material {
    /// The elastic material a shell element takes, in its local axes (the material axes).
    pub fn shell(&self) -> crate::elements::shell::ShellMaterial {
        use crate::elements::shell::ShellMaterial;
        match &self.orthotropic {
            Some(o) => ShellMaterial::Orthotropic {
                e1: o.e[0],
                e2: o.e[1],
                u12: o.nu[0],
                g12: o.g[0],
                g13: o.g[1],
                g23: o.g[2],
            },
            None => ShellMaterial::Isotropic {
                e: self.e,
                nu: self.poisson(),
            },
        }
    }
}

impl Model {
    /// A nonprismatic section's segments over a clear length `total`: (start section, end section, from,
    /// to, n33, n22), from and to along the clear length. Absolute lengths as given (scaled down in
    /// proportion when they exceed it); the rest shared by the variable lengths (a segment with neither
    /// is variable with 1). Without variable segments the absolute ones are scaled to fill it.
    pub fn nonprismatic_segments(
        &self,
        np: &Nonprismatic,
        total: f64,
    ) -> Vec<(&Section, &Section, f64, f64, u8, u8)> {
        let var = |g: &NonprismaticSegment| match (g.length, g.var_length) {
            (Some(_), _) => None,
            (None, v) => Some(v.unwrap_or(1.0)),
        };
        let abs: f64 = np.segments.iter().filter_map(|g| g.length).sum();
        let vars: f64 = np.segments.iter().filter_map(var).sum();
        let (abs_scale, left) = if abs > total || (vars <= 0.0 && abs > 0.0) {
            (total / abs, 0.0)
        } else {
            (1.0, total - abs)
        };
        let mut x = 0.0;
        np.segments
            .iter()
            .filter_map(|g| {
                let len = match var(g) {
                    None => g.length.unwrap_or(0.0) * abs_scale,
                    Some(v) if vars > 0.0 => left * v / vars,
                    Some(_) => 0.0,
                };
                let (s, e) = (self.section(&g.start)?, self.section(&g.end)?);
                let out = (s, e, x, x + len, g.ei33.power(), g.ei22.power());
                x += len;
                Some(out)
            })
            .collect()
    }
    /// A nonprismatic frame's rigidities along its element (length `l`, end length offsets `off`): the
    /// segments over the clear length (or the frame's part of its object's), constant inside the offsets
    /// (the first segment's start section at i, the last's end section at j). Each section's own
    /// modifiers times the frame's `m`; E and G the material's. None for a prismatic section.
    pub fn nonprismatic_profile(
        &self,
        f: &Frame,
        l: f64,
        off: [f64; 2],
        m: &FrameModifiers,
        e: f64,
        g: f64,
    ) -> Option<crate::elements::profile::Profile> {
        use crate::elements::profile::{Profile, Rigidity, Stretch};
        let np = self.section(&f.section)?.nonprismatic.as_ref()?;
        let clear = (l - off[0] - off[1]).max(0.0);
        let part = self.nonprismatic_part(f, clear);
        let segs = self.nonprismatic_segments(np, part.length);
        let rig = |s: &Section| {
            let k = s.modifiers.times(m);
            Rigidity {
                ea: e * s.A * k.A,
                gj: g * s.J * k.J,
                ei33: e * s.I33 * k.I33,
                ei22: e * s.I22 * k.I22,
                gas2: g * s.As2 * k.As2,
                gas3: g * s.As3 * k.As3,
            }
        };
        // The object's variation along its clear length (xi from 0 to part.length).
        let object: Vec<Stretch> = segs
            .iter()
            .map(|&(s, en, a, b, n33, n22)| Stretch {
                x0: a,
                x1: b,
                r0: rig(s),
                r1: rig(en),
                n33,
                n22,
            })
            .collect();
        let whole = Profile { stretches: object };
        let (xi0, xi1) = (part.from * part.length, part.to * part.length);
        let at = |xi: f64| whole.at(xi);
        let flat = |x0: f64, x1: f64, r: Rigidity| Stretch {
            x0,
            x1,
            r0: r,
            r1: r,
            n33: 1,
            n22: 1,
        };
        let mut out = Vec::new();
        if off[0] > 0.0 {
            out.push(flat(0.0, off[0], at(xi0)));
        }
        if clear > 0.0 && xi1 != xi0 {
            // xi to x on the element: x = off[0] + (xi - xi0) / (xi1 - xi0) clear (backwards when xi1 < xi0).
            let to_x = |xi: f64| off[0] + (xi - xi0) / (xi1 - xi0) * clear;
            let (lo, hi) = (xi0.min(xi1), xi0.max(xi1));
            let mut mid = Vec::new();
            for s in &whole.stretches {
                let (a, b) = (s.x0.max(lo), s.x1.min(hi));
                if b > a {
                    let (xa, xb) = (to_x(a), to_x(b));
                    let (x0, x1, r0, r1) = if xa <= xb {
                        (xa, xb, s.at(a), s.at(b))
                    } else {
                        (xb, xa, s.at(b), s.at(a))
                    };
                    mid.push(Stretch {
                        x0,
                        x1,
                        r0,
                        r1,
                        n33: s.n33,
                        n22: s.n22,
                    });
                }
            }
            mid.sort_by(|p, q| p.x0.total_cmp(&q.x0));
            out.extend(mid);
        } else if clear > 0.0 {
            out.push(flat(off[0], l - off[1], at(xi0)));
        }
        if off[1] > 0.0 {
            out.push(flat(l - off[1], l, at(xi1)));
        }
        if out.is_empty() {
            out.push(flat(0.0, l, at(xi0)));
        }
        Some(Profile { stretches: out })
    }
    /// A nonprismatic frame's weight (or mass times g, with `mass`) per length along it, as stretches
    /// (from, to, value at from, value at to) along the drawn frame: linear in each segment (the end
    /// sections' weight per length: their own `self_weight`, else the material's weight times A, times
    /// their weight or mass modifiers), constant inside the end offsets; times the frame's own modifier.
    /// None for a prismatic section.
    pub(super) fn nonprismatic_weights(
        &self,
        f: &Frame,
        l: f64,
        off: [f64; 2],
        mass: bool,
    ) -> Option<Vec<(f64, f64, f64, f64)>> {
        let np = self.section(&f.section)?.nonprismatic.as_ref()?;
        let mat = self.material(&f.material)?;
        let clear = (l - off[0] - off[1]).max(0.0);
        let part = self.nonprismatic_part(f, clear);
        let own = if mass {
            f.modifiers.mass
        } else {
            f.modifiers.weight
        };
        let per = |s: &Section| {
            s.self_weight.unwrap_or(mat.weight * s.A)
                * if mass {
                    s.modifiers.mass
                } else {
                    s.modifiers.weight
                }
                * own
        };
        let segs = self.nonprismatic_segments(np, part.length);
        let at = |xi: f64| -> f64 {
            let s = segs
                .iter()
                .find(|s| xi < s.3)
                .or(segs.last())
                .expect("segments");
            let t = if s.3 > s.2 {
                ((xi - s.2) / (s.3 - s.2)).clamp(0.0, 1.0)
            } else {
                0.0
            };
            per(s.0) + t * (per(s.1) - per(s.0))
        };
        let (xi0, xi1) = (part.from * part.length, part.to * part.length);
        let mut out = Vec::new();
        if off[0] > 0.0 {
            out.push((0.0, off[0], at(xi0), at(xi0)));
        }
        if clear > 0.0 && xi1 != xi0 {
            let to_x = |xi: f64| off[0] + (xi - xi0) / (xi1 - xi0) * clear;
            let (lo, hi) = (xi0.min(xi1), xi0.max(xi1));
            let mut mid = Vec::new();
            for s in &segs {
                let (a, b) = (s.2.max(lo), s.3.min(hi));
                if b > a {
                    let t = |xi: f64| {
                        if s.3 > s.2 {
                            (xi - s.2) / (s.3 - s.2)
                        } else {
                            0.0
                        }
                    };
                    let w = |xi: f64| per(s.0) + t(xi) * (per(s.1) - per(s.0));
                    let (xa, xb) = (to_x(a), to_x(b));
                    mid.push(if xa <= xb {
                        (xa, xb, w(a), w(b))
                    } else {
                        (xb, xa, w(b), w(a))
                    });
                }
            }
            mid.sort_by(|p, q| p.0.total_cmp(&q.0));
            out.extend(mid);
        } else if clear > 0.0 {
            out.push((off[0], l - off[1], at(xi0), at(xi0)));
        }
        if off[1] > 0.0 {
            out.push((l - off[1], l, at(xi1), at(xi1)));
        }
        Some(out)
    }
    /// The depth and width of a frame's section at its end `end` (0: joint i, 1: joint j): a nonprismatic
    /// section's first segment's start section at i, its last segment's end section at j.
    pub fn section_dims_at(&self, f: &Frame, end: usize) -> (f64, f64) {
        let Some(sec) = self.section(&f.section) else {
            return (0.0, 0.0);
        };
        let dims = |s: &Section| (s.depth.unwrap_or(0.0), s.width.unwrap_or(0.0));
        let Some(np) = &sec.nonprismatic else {
            return dims(sec);
        };
        let first = np
            .segments
            .first()
            .and_then(|g| self.section(&g.start))
            .map(dims);
        let last = np
            .segments
            .last()
            .and_then(|g| self.section(&g.end))
            .map(dims);
        let (Some(i), Some(j)) = (first, last) else {
            return (0.0, 0.0);
        };
        // The share of the variation at this end (a piece's ends on the line between the object's ends;
        // a reversed frame's joint i at the object's end j).
        let p = f.nonprismatic_part;
        let t = match end {
            0 => p.map_or(0.0, |p| p.from),
            _ => p.map_or(1.0, |p| p.to),
        };
        (i.0 + t * (j.0 - i.0), i.1 + t * (j.1 - i.1))
    }
    /// A nonprismatic frame's part of its variation (missing: the whole of it), its length 0 read as the
    /// frame's own clear length `clear`.
    pub(crate) fn nonprismatic_part(&self, f: &Frame, clear: f64) -> NonprismaticPart {
        let p = f.nonprismatic_part.unwrap_or(NonprismaticPart {
            from: 0.0,
            to: 1.0,
            length: clear,
        });
        NonprismaticPart {
            length: if p.length > 0.0 { p.length } else { clear },
            ..p
        }
    }
    /// Whether a frame is a beam by the model's angle limits (sloping less than the floor limit).
    pub fn is_beam(&self, f: &Frame) -> bool {
        let (Some(a), Some(b)) = (self.node(&f.nodes[0]), self.node(&f.nodes[1])) else {
            return false;
        };
        self.is_beam_between(a, b)
    }
    /// Whether a frame from `a` to `b` is a beam by the model's angle limits.
    pub(crate) fn is_beam_between(&self, a: &Node, b: &Node) -> bool {
        let (a, b) = (coords(a), coords(b));
        let h = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        (b[2] - a[2]).abs().atan2(h).to_degrees() <= self.angle_limits().beam_floor + 1e-9
    }
    /// Rigid arms of a frame whose insertion point changes its stiffness: from joint i and joint j
    /// (at `a` and `b`) to the element's ends (the section's centroid), global. None: the element runs
    /// between the joints (no insertion point, or one that moves the drawing only).
    pub fn frame_arms(&self, f: &Frame, a: [f64; 3], b: [f64; 3]) -> Option<[[f64; 3]; 2]> {
        let ins = f
            .insertion
            .as_ref()
            .filter(|i| i.transform && self.insertion_offsets == InsertionOffsets::AsAssigned)?;
        let sec = self.section(&f.section)?;
        let ax = crate::axes::local_axes(a, b, f.angle);
        let centroid = sec.centroid_offset.unwrap_or([0.0; 2]);
        // The cardinal point's offset from the centroid at each end: a nonprismatic section's end
        // sections at its two ends (a piece of one: on the line between them, by its part).
        let d_at = |end: usize| {
            let (depth, width) = self.section_dims_at(f, end);
            ins.centroid_from_point(
                depth,
                width,
                centroid,
                sec.shear_centre_offset.unwrap_or(centroid),
            )
        };
        let arm = |o: [f64; 3], end: usize| -> [f64; 3] {
            let [d2, d3] = d_at(end);
            let joint = if ins.global {
                o
            } else {
                std::array::from_fn(|k| o[0] * ax[0][k] + o[1] * ax[1][k] + o[2] * ax[2][k])
            };
            std::array::from_fn(|k| joint[k] + d2 * ax[1][k] + d3 * ax[2][k])
        };
        let arms = [arm(ins.offset_i, 0), arm(ins.offset_j, 1)];
        arms.iter().flatten().any(|v| *v != 0.0).then_some(arms)
    }
    /// Rigid arm of an area whose insertion point changes its stiffness: from each joint to the
    /// shell's mid-plane (along local 3 `axis3`), global. None: the mid-plane is the plane of the joints.
    pub fn area_arm(&self, a: &Area, axis3: [f64; 3]) -> Option<[f64; 3]> {
        let ins = a
            .insertion
            .filter(|i| i.transform && self.insertion_offsets == InsertionOffsets::AsAssigned)?;
        let t = self.area_section(&a.section)?.thickness;
        let s = match ins.point {
            AreaCardinal::Top => -0.5,
            AreaCardinal::Middle => return None,
            AreaCardinal::Bottom => 0.5,
        };
        Some(axis3.map(|v| s * t * v))
    }
    /// The property modifiers a frame is analysed with: its section's times its own.
    pub fn frame_modifiers(&self, f: &Frame) -> FrameModifiers {
        self.section(&f.section)
            .filter(|s| s.nonprismatic.is_none())
            .map_or(FrameModifiers::default(), |s| s.modifiers)
            .times(&f.modifiers)
    }
    /// The property modifiers a frame's stiffness is analysed with: [`Self::frame_modifiers`]; with the model's
    /// `beam_torsion_factor`, a concrete beam whose section's torsion modifier is 1 takes that factor times its
    /// own torsion modifier.
    pub fn stiffness_modifiers(&self, f: &Frame) -> FrameModifiers {
        let mut m = self.frame_modifiers(f);
        if let Some(k) = self.beam_torsion_factor {
            let section_j = self.section(&f.section).map_or(1.0, |s| s.modifiers.J);
            let concrete = self
                .material(&f.material)
                .is_some_and(|x| x.kind == Some(MaterialType::Concrete));
            if section_j == 1.0 && concrete && self.is_beam(f) {
                m.J = k * f.modifiers.J;
            }
        }
        m
    }
    /// The run's notes on the beam torsion factor, when the model has one: how many beams take it, and a warning
    /// naming the materials without a type whose beams keep their torsion as given.
    pub fn beam_torsion_notes(&self) -> Vec<String> {
        let Some(k) = self.beam_torsion_factor else {
            return Vec::new();
        };
        let (mut taking, mut untyped_beams) = (0usize, 0usize);
        let mut untyped: Vec<&str> = Vec::new();
        for f in &self.frames {
            let section_j = self.section(&f.section).map_or(1.0, |s| s.modifiers.J);
            if section_j != 1.0 || !self.is_beam(f) {
                continue;
            }
            match self.material(&f.material).map(|m| m.kind) {
                Some(Some(MaterialType::Concrete)) => taking += 1,
                Some(None) => {
                    untyped_beams += 1;
                    if !untyped.contains(&f.material.0.as_str()) {
                        untyped.push(f.material.0.as_str());
                    }
                }
                _ => {}
            }
        }
        let mut notes = vec![format!(
            "Beam torsion factor {k}: taken by {taking} concrete beams (section torsion modifier 1)"
        )];
        if untyped_beams > 0 {
            notes.push(format!(
                "Warning: beam torsion factor: {untyped_beams} beams of materials without a type keep their torsion as given ({}); give the material the type concrete for the factor",
                untyped.join(", ")
            ));
        }
        notes
    }
    /// The property modifiers an area is analysed with: its section's (fixed values for a Stiff
    /// section) times its own.
    pub fn area_modifiers(&self, a: &Area) -> AreaModifiers {
        self.area_section(&a.section)
            .map_or(AreaModifiers::default(), |s| match s.slab_kind() {
                SlabType::Stiff => AreaModifiers::STIFF,
                _ => s.modifiers,
            })
            .times(&a.modifiers)
    }
}
