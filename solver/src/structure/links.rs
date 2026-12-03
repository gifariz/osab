//! Connect model links to their analysis joints.

use crate::axes;
use crate::elements::link::{deformation_matrix, LinearLink};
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
            let (fixed, k) = p.directions();
            let (i, j) = (node_index[&l.nodes[0]], node_index[&l.nodes[1]]);
            let (ni, nj) = (&model.nodes[i], &model.nodes[j]);
            let ax = axes::local_axes(coords(ni), coords(nj), l.angle);
            let len = length(ni, nj);
            LinearLink {
                index,
                nodes: [i, j],
                axes: ax,
                length: len,
                fixed,
                k,
                b: deformation_matrix(&ax, len, p.dj2, p.dj3),
            }
        })
        .collect()
}
