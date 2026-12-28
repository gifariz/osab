use super::{bad, unique, Index};
use crate::model::{
    length, Dimension, EndOffsets, Frame, FrameKind, LinkKind, Material, Model, Node,
    OutputStations, Release, Section, LINK_DIRECTIONS,
};
use crate::Error;

impl Model {
    pub(super) fn check_nodes_and_sections(&self) -> Result<(), Error> {
        for n in &self.nodes {
            if !(n.x.is_finite() && n.y.is_finite() && n.z.is_finite()) {
                return bad(format!("node {}: coordinates must be numbers", n.id));
            }
        }
        if self.dimension == Dimension::TwoD {
            // The plane frame lies in the X-Z plane: every node needs the same Y.
            let y0 = self.nodes.first().map_or(0.0, |n| n.y);
            let size = self
                .nodes
                .iter()
                .fold(1.0f64, |m, n| m.max(n.x.abs()).max(n.z.abs()));
            if let Some(n) = self.nodes.iter().find(|n| (n.y - y0).abs() > 1e-9 * size) {
                return bad(format!(
                    "node {}: a 2D model must lie in the X-Z plane (all nodes need the same y; found {} and {})",
                    n.id, y0, n.y
                ));
            }
        }
        if self.dimension == Dimension::Grid {
            // The plane grid lies in an X-Y plane: every node needs the same Z.
            let z0 = self.nodes.first().map_or(0.0, |n| n.z);
            let size = self
                .nodes
                .iter()
                .fold(1.0f64, |m, n| m.max(n.x.abs()).max(n.y.abs()));
            if let Some(n) = self.nodes.iter().find(|n| (n.z - z0).abs() > 1e-9 * size) {
                return bad(format!(
                    "node {}: a plane grid model must lie in one X-Y plane (all nodes need the same z; found {} and {})",
                    n.id, z0, n.z
                ));
            }
        }

        for m in &self.materials {
            if let Some(n) = &m.nonlinear {
                use crate::model::{MaterialRule, MaterialType};
                let concrete = n.hysteresis == MaterialRule::Concrete;
                if m.kind.is_some_and(|kind| {
                    kind != if concrete {
                        MaterialType::Concrete
                    } else {
                        MaterialType::Steel
                    }
                }) {
                    return bad(format!(
                        "material {}: {:?} hysteresis needs {} material",
                        m.id,
                        n.hysteresis,
                        if concrete { "concrete" } else { "steel" }
                    ));
                }
                if let Some(limits) = &n.limits {
                    for (state, l) in limits {
                        if l.compression.is_none() && l.tension.is_none()
                            || l.compression.is_some_and(|x| !x.is_finite() || x >= 0.0)
                            || l.tension.is_some_and(|x| !x.is_finite() || x <= 0.0)
                        {
                            return bad(format!("material {}: limits for {state} need negative compression or positive tension",m.id));
                        }
                    }
                }
                if let Err(why) = n.fiber_law(1.0, 1.0) {
                    return bad(format!("material {}: nonlinear: {why}", m.id));
                }
            }
            if !(m.e > 0.0) {
                return bad(format!("material {}: E must be > 0", m.id));
            }
            if !(m.shear_modulus() > 0.0) {
                return bad(format!("material {}: give G or nu (G must be > 0)", m.id));
            }
            if !(m.weight.is_finite() && m.weight >= 0.0) {
                return bad(format!("material {}: weight must be a number >= 0", m.id));
            }
            if let Some(o) = &m.orthotropic {
                if let Some(p) = o.problem() {
                    return bad(format!("material {}: {p}", m.id));
                }
                let same = |a: f64, b: f64| (a - b).abs() <= 1e-12 * b.abs();
                if !same(m.e, o.e[0])
                    || m.g.is_some_and(|g| !same(g, o.g[0]))
                    || m.nu.is_some_and(|nu| !same(nu, o.nu[0]))
                {
                    return bad(format!(
                        "material {}: E, G and nu of an orthotropic material are its e1, g12 and u12 (give them equal, or leave them out)",
                        m.id
                    ));
                }
            }
        }
        for s in &self.sections {
            if let Some(np) = &s.nonprismatic {
                if let Some(why) = self.nonprismatic_problem(np) {
                    return bad(format!("section {}: {why}", s.id));
                }
                continue;
            }
            if !(s.A > 0.0) {
                return bad(format!("section {}: A must be > 0", s.id));
            }
            if s.As2 < 0.0 || s.As3 < 0.0 {
                return bad(format!("section {}: shear areas cannot be negative", s.id));
            }
            if !s.I23.is_finite() || (s.I23 != 0.0 && !(s.I23 * s.I23 < s.I22 * s.I33)) {
                return bad(format!(
                    "section {}: I23 squared must be less than I22 x I33",
                    s.id
                ));
            }
            if s.self_weight.is_some_and(|w| !(w.is_finite() && w >= 0.0)) {
                return bad(format!(
                    "section {}: self_weight must be a number >= 0",
                    s.id
                ));
            }
            if let Some(p) = s.modifiers.problem() {
                return bad(format!("section {}: {p}", s.id));
            }
        }
        Ok(())
    }
    pub(super) fn check_frames(
        &self,
        nodes: &Index<'_, Node>,
        materials: &Index<'_, Material>,
        sections: &Index<'_, Section>,
    ) -> Result<(), Error> {
        for e in &self.frames {
            let (Some(ni), Some(nj)) = (nodes.get(&e.nodes[0]), nodes.get(&e.nodes[1])) else {
                return bad(format!("frame {}: unknown node", e.id));
            };
            if !materials.contains_key(&e.material) {
                return bad(format!("frame {}: unknown material {}", e.id, e.material));
            }
            if !e.angle.is_finite() {
                return bad(format!("frame {}: angle must be a number", e.id));
            }
            if let Some(p) = &e.line_spring {
                if !self.line_spring_props.iter().any(|x| &x.id == p) {
                    return bad(format!("frame {}: unknown line spring property {p}", e.id));
                }
            }
            if let Some(ins) = &e.insertion {
                if !(1..=11).contains(&ins.point) {
                    return bad(format!("frame {}: insertion point must be 1 to 11", e.id));
                }
                if !ins
                    .offset_i
                    .iter()
                    .chain(&ins.offset_j)
                    .all(|v| v.is_finite())
                {
                    return bad(format!("frame {}: joint offsets must be numbers", e.id));
                }
            }
            let Some(sec) = sections.get(&e.section) else {
                return bad(format!("frame {}: unknown section {}", e.id, e.section));
            };
            if sec.nonprismatic.is_some() && e.kind != FrameKind::Frame {
                return bad(format!(
                    "frame {}: a truss cannot have the nonprismatic section {}",
                    e.id, e.section
                ));
            }
            if let Some(p) = &e.nonprismatic_part {
                let ok = |v: f64| v.is_finite() && (0.0..=1.0).contains(&v);
                if sec.nonprismatic.is_none()
                    || !(ok(p.from) && ok(p.to) && p.length.is_finite() && p.length >= 0.0)
                {
                    return bad(format!(
                        "frame {}: nonprismatic_part needs a nonprismatic section, from and to between 0 and 1 and a length >= 0",
                        e.id
                    ));
                }
            }
            if e.kind == FrameKind::Frame
                && sec.nonprismatic.is_none()
                && !(sec.I22 > 0.0 && sec.I33 > 0.0 && sec.J > 0.0)
            {
                return bad(format!(
                    "frame {}: frame sections need I22, I33 and J > 0",
                    e.id
                ));
            }
            if length(ni, nj) < 1e-9 {
                return bad(format!("frame {}: zero length", e.id));
            }
            // A member with a product of inertia bends about its principal axes: an end may release
            // both shears or neither, both moments or neither (the same in any axes).
            if e.kind == FrameKind::Frame && sec.I23 != 0.0 {
                for end in [&e.releases.i, &e.releases.j] {
                    let has = |r: Release| end.contains(&r);
                    if has(Release::V2) != has(Release::V3) || has(Release::M2) != has(Release::M3)
                    {
                        return bad(format!(
                            "frame {}: section {} has a product of inertia (I23): release both V2 and V3 or neither, both M2 and M3 or neither",
                            e.id, e.section
                        ));
                    }
                }
            }
            if let Some(p) = e.modifiers.problem() {
                return bad(format!("frame {}: {p}", e.id));
            }
            if let Some(p) = e.output_stations.and_then(OutputStations::problem) {
                return bad(format!("frame {}: output stations: {p}", e.id));
            }
            if !(0.0..=1.0).contains(&e.rigid_zone) {
                return bad(format!(
                    "frame {}: the rigid-zone factor must be between 0 and 1",
                    e.id
                ));
            }
            if let Some(EndOffsets::Lengths { i, j }) = e.end_offsets {
                if !(i.is_finite() && j.is_finite() && i >= 0.0 && j >= 0.0) {
                    return bad(format!("frame {}: end offsets must be numbers >= 0", e.id));
                }
                if i + j > length(ni, nj) * (1.0 + 1e-12) {
                    return bad(format!(
                        "frame {}: end offsets {i} + {j} leave no clear length",
                        e.id
                    ));
                }
            }
            // Releases that leave the member a mechanism of its own (`Releases::instability`) are taken: the member
            // carries nothing in that component (the element's condensation); a
            // joint that nothing else holds then is the structure's instability, found as such.
            if !e.releases.is_none() && e.kind == FrameKind::Truss {
                return bad(format!(
                    "frame {}: a truss is already pinned; releases are for frames",
                    e.id
                ));
            }
        }
        Ok(())
    }
    pub(super) fn check_supports_and_springs(&self, nodes: &Index<'_, Node>) -> Result<(), Error> {
        for s in &self.supports {
            if !nodes.contains_key(&s.node) {
                return bad(format!("support: unknown node {}", s.node));
            }
            s.restraints()?;
        }
        let mut sprung = std::collections::HashSet::new();
        for s in &self.springs {
            if !nodes.contains_key(&s.node) {
                return bad(format!("spring: unknown node {}", s.node));
            }
            if !sprung.insert(&s.node) {
                return bad(format!(
                    "node {} has more than one spring entry (give all six values in one)",
                    s.node
                ));
            }
            if !s.as_array().iter().all(|k| k.is_finite() && *k >= 0.0) {
                return bad(format!(
                    "spring at node {}: stiffness values must be numbers >= 0",
                    s.node
                ));
            }
        }
        for (what, props) in [
            (
                "line spring",
                self.line_spring_props
                    .iter()
                    .map(|p| (&p.id, [p.u1, p.u2, p.u3, p.r1]))
                    .collect::<Vec<_>>(),
            ),
            (
                "area spring",
                self.area_spring_props
                    .iter()
                    .map(|p| (&p.id, [p.u1, p.u2, p.u3, 0.0]))
                    .collect(),
            ),
        ] {
            let mut seen = std::collections::HashSet::new();
            for (id, k) in props {
                if !seen.insert(id) {
                    return bad(format!("{what} property {id} is given twice"));
                }
                if !k.iter().all(|v| v.is_finite() && *v >= 0.0) {
                    return bad(format!(
                        "{what} property {id}: stiffness values must be numbers >= 0"
                    ));
                }
            }
        }
        for a in &self.areas {
            if let Some(p) = &a.area_spring {
                if !self.area_spring_props.iter().any(|x| &x.id == p) {
                    return bad(format!("area {}: unknown area spring property {p}", a.id));
                }
            }
        }
        Ok(())
    }
    pub(super) fn check_links(
        &self,
        frames: &Index<'_, Frame>,
        nodes: &Index<'_, Node>,
    ) -> Result<(), Error> {
        unique("link", self.links.iter().map(|l| (&l.id, l)))?;
        let link_props = unique(
            "link property",
            self.link_properties.iter().map(|p| (&p.id, p)),
        )?;
        for p in &self.link_properties {
            for name in p.fixed.iter().chain(p.stiffness.keys()) {
                if !LINK_DIRECTIONS.contains(&name.as_str()) {
                    return bad(format!(
                        "link property {}: unknown direction {name} (use U1, U2, U3, R1, R2 or R3)",
                        p.id
                    ));
                }
            }
            for (name, k) in &p.stiffness {
                if p.fixed.contains(name) {
                    return bad(format!(
                        "link property {}: {name} is fixed and has a stiffness",
                        p.id
                    ));
                }
                if !k.is_finite() || *k < 0.0 {
                    return bad(format!(
                        "link property {}: stiffness {name} must be zero or more",
                        p.id
                    ));
                }
            }
            if !(p.dj2.is_finite() && p.dj3.is_finite()) {
                return bad(format!(
                    "link property {}: dj2 and dj3 must be numbers",
                    p.id
                ));
            }
        }
        for l in &self.links {
            if frames.contains_key(&l.id) {
                return bad(format!("link {}: a frame already has this id", l.id));
            }
            match (l.kind, &l.property) {
                (LinkKind::Linear, None) => {
                    return bad(format!("link {}: a linear link needs a property", l.id));
                }
                (LinkKind::Linear, Some(p)) if !link_props.contains_key(p) => {
                    return bad(format!("link {}: unknown link property {p}", l.id));
                }
                (LinkKind::Rigid, Some(_)) => {
                    return bad(format!(
                        "link {}: a rigid link has no property (use type \"linear\")",
                        l.id
                    ));
                }
                _ => {}
            }
            if !l.angle.is_finite() {
                return bad(format!("link {}: the angle must be a number", l.id));
            }
            let (Some(ni), Some(nj)) = (nodes.get(&l.nodes[0]), nodes.get(&l.nodes[1])) else {
                return bad(format!("link {}: unknown node", l.id));
            };
            let len = length(ni, nj);
            match (len < 1e-9, l.direction) {
                (true, None) => {
                    return bad(format!(
                        "link {}: both ends are at the same point (use one joint instead)",
                        l.id
                    ));
                }
                (false, Some(_)) => {
                    return bad(format!(
                        "link {}: direction is allowed only when both ends are at the same point",
                        l.id
                    ));
                }
                (true, Some(d)) => {
                    if l.kind != LinkKind::Linear {
                        return bad(format!(
                            "link {}: a rigid link cannot have coincident ends",
                            l.id
                        ));
                    }
                    if l.nodes[0] == l.nodes[1] {
                        return bad(format!(
                            "link {}: both ends are the same joint {}",
                            l.id, l.nodes[0]
                        ));
                    }
                    let mag = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                    if !(mag.is_finite() && mag > 1e-12) {
                        return bad(format!(
                            "link {}: direction must be a non-zero finite vector",
                            l.id
                        ));
                    }
                }
                (false, None) => {}
            }
        }
        Ok(())
    }
}
