use crate::model::{
    length, Area, AreaLoad, AreaSection, Frame, FrameKind, FrameLoad, Id, LoadCase, LoadDir, Model,
    Node, NodeLoad,
};
use std::collections::HashMap;

impl Model {
    /// Self-weight of a frame per unit length: material weight x A x weight modifiers (the A
    /// modifier does not change the weight). 0 for a null frame.
    pub fn frame_weight(&self, f: &Frame) -> f64 {
        match (self.material(&f.material), self.section(&f.section)) {
            (Some(m), Some(s)) => {
                s.self_weight.unwrap_or(m.weight * s.A) * self.frame_modifiers(f).weight
            }
            _ => 0.0,
        }
    }
    /// Self-weight of an area per unit area: material weight x thickness x weight modifiers (a Stiff
    /// section weighs nothing). 0 for a null area or an opening.
    pub fn area_weight(&self, a: &Area) -> f64 {
        self.area_section(&a.section).map_or(0.0, |s| {
            self.section_weight(s) * self.area_modifiers(a).weight
        })
    }
    /// An area section's weight per unit area: material weight x thickness; a deck's concrete (fill weight
    /// x concrete per area) plus the steel deck's unit weight.
    pub fn section_weight(&self, s: &AreaSection) -> f64 {
        let w = self.material(&s.material).map_or(0.0, |m| m.weight);
        match &s.deck {
            Some(d) => w * d.concrete_per_area() + d.unit_weight,
            None => w * s.thickness,
        }
    }
    /// `case` with its self-weight written out as loads (and its multiplier set to 0): a uniform load
    /// along -Z on every frame (a truss: half its weight at each end joint) and on every area, scaled
    /// by the case's multiplier, the self-weight multiplier of the load case.
    pub fn with_self_weight(&self, case: &LoadCase) -> LoadCase {
        let mut c = case.clone();
        let s = c.self_weight;
        c.self_weight = 0.0;
        if s != 0.0 {
            self.add_gravity(&mut c, s, false);
        }
        c
    }
    /// The structure's own weight (or, with `mass`, its mass times g: the mass modifiers instead of the
    /// weight modifiers) as loads along -Z, scaled by `s`, added to `c`. The rules of
    /// [`Model::with_self_weight`]; element mass is lumped from these loads.
    pub fn add_gravity(&self, c: &mut LoadCase, s: f64, mass: bool) {
        self.add_gravity_filtered(c, s, mass, |_| true, |_| true);
    }

    /// [`Model::add_gravity`] restricted to frames matching `frame_ok` and areas matching `area_ok`
    /// (by index in `self.frames` / `self.areas`).
    pub(crate) fn add_gravity_filtered(
        &self,
        c: &mut LoadCase,
        s: f64,
        mass: bool,
        frame_ok: impl Fn(usize) -> bool,
        area_ok: impl Fn(usize) -> bool,
    ) {
        let nodes: HashMap<&Id, &Node> = self.nodes.iter().map(|n| (&n.id, n)).collect();
        let offsets = self.end_offsets();
        for (fi, (f, off)) in self.frames.iter().zip(&offsets).enumerate() {
            if !frame_ok(fi) {
                continue;
            }
            let (a, b) = (nodes[&f.nodes[0]], nodes[&f.nodes[1]]);
            if let Some(parts) = self.nonprismatic_weights(f, length(a, b), *off, mass) {
                // Beams weigh over their clear length, columns and braces over the whole (as prismatic);
                // their mass is over the clear length for every nonprismatic frame.
                let clear = (mass || self.is_beam_between(a, b)) && (off[0] > 0.0 || off[1] > 0.0);
                let (lo, hi) = (off[0], length(a, b) - off[1]);
                for (x0, x1, w0, w1) in parts {
                    let (x0c, x1c) = if clear {
                        (x0.max(lo), x1.min(hi))
                    } else {
                        (x0, x1)
                    };
                    if x1c <= x0c || (w0 == 0.0 && w1 == 0.0) {
                        continue;
                    }
                    let at = |x: f64| w0 + (w1 - w0) * (x - x0) / (x1 - x0);
                    c.frame_loads.push(FrameLoad::Trapezoidal {
                        frame: f.id.clone(),
                        dir: LoadDir::Z,
                        w1: -s * at(x0c),
                        w2: -s * at(x1c),
                        from: Some(x0c),
                        to: Some(x1c),
                    });
                }
                continue;
            }
            let w = s * if mass {
                self.frame_mass_weight(f)
            } else {
                self.frame_weight(f)
            };
            if w == 0.0 {
                continue;
            }
            if f.kind == FrameKind::Truss {
                let half = -w * length(nodes[&f.nodes[0]], nodes[&f.nodes[1]]) / 2.0;
                for n in &f.nodes {
                    c.node_loads.push(NodeLoad {
                        node: n.clone(),
                        fz: half,
                        ..Default::default()
                    });
                }
            } else {
                // Auto offsets: beams weigh over their clear length, columns and braces over
                // the whole length.
                let (a, b) = (nodes[&f.nodes[0]], nodes[&f.nodes[1]]);
                let clear = self.is_beam_between(a, b) && (off[0] > 0.0 || off[1] > 0.0);
                let l = length(a, b);
                c.frame_loads.push(FrameLoad::Uniform {
                    frame: f.id.clone(),
                    dir: LoadDir::Z,
                    w: -w,
                    from: clear.then_some(off[0]),
                    to: clear.then_some(l - off[1]),
                });
            }
        }
        for (ai, a) in self.areas.iter().enumerate() {
            if !area_ok(ai) {
                continue;
            }
            let q = s * if mass {
                self.area_mass_weight(a)
            } else {
                self.area_weight(a)
            };
            if q != 0.0 {
                c.area_loads.push(AreaLoad {
                    area: a.id.clone(),
                    dir: LoadDir::Z,
                    q: -q,
                });
            }
        }
    }
    /// A frame's mass per unit length times g: material weight x A x mass modifiers.
    pub fn frame_mass_weight(&self, f: &Frame) -> f64 {
        match (self.material(&f.material), self.section(&f.section)) {
            (Some(m), Some(s)) => {
                s.self_weight.unwrap_or(m.weight * s.A) * self.frame_modifiers(f).mass
            }
            _ => 0.0,
        }
    }
    /// An area's mass per unit area times g: its section's weight per area x mass modifiers.
    pub fn area_mass_weight(&self, a: &Area) -> f64 {
        self.area_section(&a.section).map_or(0.0, |s| {
            self.section_weight(s) * self.area_modifiers(a).mass
        })
    }
}
