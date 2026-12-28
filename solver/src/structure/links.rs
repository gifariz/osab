//! Connect model links to their analysis joints.

use crate::axes;
use crate::elements::link::{deformation_matrix, fiber_turns, LinearLink};
use crate::model::{coords, length, Id, LinkKind, Model};
use std::collections::HashMap;

/// The linear links of a model.
pub fn linear_links(model: &Model, node_index: &HashMap<&Id, usize>) -> Vec<LinearLink> {
    model
        .links
        .iter()
        .enumerate()
        .filter(|(_, l)| l.kind == LinkKind::Linear)
        .map(|(index, l)| {
            let p = model
                .link_property(l.property.as_ref().expect("validated"))
                .expect("validated");
            let (fixed, mut k) = p.directions();
            let mut coupled = [0.0; 3];
            if let Some(fh) = &p.fiber_hinge {
                let has_m2 = fh.actions.contains(&crate::model::HingeDirection::M2);
                let has_m3 = fh.actions.contains(&crate::model::HingeDirection::M3);
                let (mut ea, mut ei2, mut ei3) = (0.0, 0.0, 0.0);
                let mut sizes = [0.0; 3];
                for f in &fh.fibers {
                    let e = model.material(&f.material).expect("checked material").e;
                    let kf = e * f.area / fh.length;
                    ea += kf;
                    if has_m2 {
                        ei2 += kf * f.z * f.z;
                    }
                    if has_m3 {
                        ei3 += kf * f.y * f.y;
                    }
                    let [r2, r3] = fiber_turns(f.y, f.z);
                    let (r2, r3) = (if has_m2 { r2 } else { 0.0 }, if has_m3 { r3 } else { 0.0 });
                    for (i, part) in [kf * r2, kf * r3, kf * r2 * r3].into_iter().enumerate() {
                        coupled[i] += part;
                        sizes[i] += part.abs();
                    }
                }
                // A section with the same fibers on both sides couples nothing: round-off is no coupling.
                for (c, size) in coupled.iter_mut().zip(sizes) {
                    if c.abs() <= 1e-12 * size {
                        *c = 0.0;
                    }
                }
                k[0] = ea;
                if has_m2 {
                    k[4] = ei2;
                }
                if has_m3 {
                    k[5] = ei3;
                }
            }
            let (i, j) = (node_index[&l.nodes[0]], node_index[&l.nodes[1]]);
            let (ni, nj) = (&model.nodes[i], &model.nodes[j]);
            let (ax, len) = match l.direction {
                Some(d) => (axes::local_axes_from_dir(d, l.angle), 0.0),
                None => (
                    axes::local_axes(coords(ni), coords(nj), l.angle),
                    length(ni, nj),
                ),
            };
            LinearLink {
                index,
                nodes: [i, j],
                axes: ax,
                length: len,
                fixed,
                k,
                coupled,
                damped: !l.id.0.starts_with("~hinge") || p.fiber_hinge.is_some(),
                b: deformation_matrix(&ax, len, p.dj2, p.dj3),
            }
        })
        .collect()
}
