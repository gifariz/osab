use super::{bad, Index};
use crate::model::{
    coords, Area, AreaPropertyType, AreaSection, Frame, Id, Material, Model, Node, ShellType,
};
use crate::Error;

impl Model {
    pub(super) fn check_area_sections(&self, materials: &Index<'_, Material>) -> Result<(), Error> {
        for s in &self.area_sections {
            if !materials.contains_key(&s.material) {
                return bad(format!(
                    "area section {}: unknown material {}",
                    s.id, s.material
                ));
            }
            let is_deck = s.property_type == Some(AreaPropertyType::Deck);
            if is_deck != s.deck.is_some() {
                return bad(format!(
                    "area section {}: a deck section needs both the Deck property type and its deck data",
                    s.id
                ));
            }
            if let Some(d) = &s.deck {
                if let Some(p) = d.problem(s.kind, s.one_way) {
                    return bad(format!("area section {}: {p}", s.id));
                }
                if !materials.contains_key(&d.steel) {
                    return bad(format!(
                        "area section {}: unknown deck material {}",
                        s.id, d.steel
                    ));
                }
            } else if !(s.thickness > 0.0 && s.thickness.is_finite()) {
                return bad(format!("area section {}: thickness must be > 0", s.id));
            }
            let mat = materials[s.analysed().0];
            if let Some(d) = &s.deck {
                let ortho = |id: &Id| materials.get(id).is_some_and(|m| m.orthotropic.is_some());
                if ortho(&s.material) || ortho(&d.steel) {
                    return bad(format!(
                        "area section {}: a deck's materials cannot be orthotropic",
                        s.id
                    ));
                }
            }
            let nu = mat.poisson();
            if mat.orthotropic.is_none() && !(nu > -1.0 && nu < 0.5) {
                return bad(format!(
                    "area section {}: material {} needs a Poisson's ratio between -1 and 0.5 (give nu)",
                    s.id, mat.id
                ));
            }
            if let Some(p) = s.modifiers.problem() {
                return bad(format!("area section {}: {p}", s.id));
            }
            if s.one_way && s.kind != ShellType::Membrane {
                return bad(format!(
                    "area section {}: one-way load distribution needs the Membrane type",
                    s.id
                ));
            }
        }
        Ok(())
    }
    pub(super) fn check_areas(
        &self,
        nodes: &Index<'_, Node>,
        frames: &Index<'_, Frame>,
        areas: &Index<'_, Area>,
        area_sections: &Index<'_, AreaSection>,
    ) -> Result<(), Error> {
        for a in &self.areas {
            if frames.contains_key(&a.id) || self.links.iter().any(|l| l.id == a.id) {
                return bad(format!(
                    "area {}: a frame or link already has this id",
                    a.id
                ));
            }
            if a.opening {
                return bad(format!(
                    "area {}: openings are cut out by the mesh step (turn meshing on)",
                    a.id
                ));
            }
            if a.nodes.len() != 4 && a.nodes.len() != 3 {
                return bad(format!(
                    "area {}: give 3 or 4 corner joints (or turn meshing on for more corners)",
                    a.id
                ));
            }
            let mut pts = Vec::with_capacity(4);
            for (k, id) in a.nodes.iter().enumerate() {
                let Some(n) = nodes.get(id) else {
                    return bad(format!("area {}: unknown node {}", a.id, id));
                };
                if a.nodes[..k].contains(id) {
                    return bad(format!("area {}: joint {} is used twice", a.id, id));
                }
                pts.push(coords(n));
            }
            if !area_sections.contains_key(&a.section) {
                return bad(format!("area {}: unknown area section {}", a.id, a.section));
            }
            if !a.angle.is_finite() {
                return bad(format!("area {}: angle must be a number", a.id));
            }
            if let Some(p) = a.modifiers.problem() {
                return bad(format!("area {}: {p}", a.id));
            }
            if let Some(problem) = crate::area::shape_problem(&pts) {
                return bad(format!("area {}: {problem}", a.id));
            }
        }
        for ec in &self.edge_constraints {
            let Some(a) = areas.get(&ec.area) else {
                return bad(format!("edge constraint: unknown area {}", ec.area));
            };
            let n = a.nodes.len();
            let consecutive = (0..n).any(|k| {
                let (p, q) = (&a.nodes[k], &a.nodes[(k + 1) % n]);
                (p == &ec.edge[0] && q == &ec.edge[1]) || (p == &ec.edge[1] && q == &ec.edge[0])
            });
            if !consecutive {
                return bad(format!(
                    "edge constraint on area {}: joints {} and {} are not the ends of one of its edges",
                    ec.area, ec.edge[0], ec.edge[1]
                ));
            }
            let Some(m) = nodes.get(&ec.node) else {
                return bad(format!(
                    "edge constraint on area {}: unknown node {}",
                    ec.area, ec.node
                ));
            };
            let (pa, pb, pm) = (
                coords(nodes[&ec.edge[0]]),
                coords(nodes[&ec.edge[1]]),
                coords(m),
            );
            let d = crate::axes::sub(pb, pa);
            let len2 = crate::axes::dot(d, d);
            let f = crate::axes::dot(crate::axes::sub(pm, pa), d) / len2;
            let off = crate::axes::sub(pm, crate::axes::add(pa, crate::axes::scale(d, f)));
            if !(f > 1e-9 && f < 1.0 - 1e-9) || crate::axes::dot(off, off).sqrt() > self.edge_tie()
            {
                return bad(format!(
                    "edge constraint on area {}: joint {} does not lie inside the edge {}-{}",
                    ec.area, ec.node, ec.edge[0], ec.edge[1]
                ));
            }
        }
        crate::rigid::Bodies::new(self)?;
        Ok(())
    }
}
