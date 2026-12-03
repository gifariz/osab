//! Fixed link directions and the forces carried by their constraints.

use crate::elements::link::LinearLink;

impl LinearLink {
    /// The fixed directions as constraint equations over joint DOFs (node * 6 + d, coefficient), with
    /// their direction.
    pub fn constraints(&self) -> Vec<(usize, Vec<(usize, f64)>)> {
        (0..6)
            .filter(|&d| self.fixed[d])
            .map(|d| (d, self.equation(d)))
            .collect()
    }

    /// Direction d's deformation as an equation over joint DOFs.
    fn equation(&self, d: usize) -> Vec<(usize, f64)> {
        (0..12)
            .filter(|&a| self.b[d][a] != 0.0)
            .map(|a| (self.nodes[a / 6] * 6 + a % 6, self.b[d][a]))
            .collect()
    }
}

/// The forces the fixed directions of the links carry (per link, per direction), from `need`: per joint DOF
/// what the elements, springs and links' springs need minus the applied load, which is what the ties, the
/// link constraints and the restraints supply. `order`: (link, direction, index into `taken`) of each
/// equation [`crate::rigid::Ties::constrain`] took, in the order taken. Walking them backwards, each
/// equation's force is read at its dependent DOF (carried to the DOFs independent before it, where no
/// earlier equation acts), then its share is taken off the joints. The force is the link's force in that
/// direction, as a spring's would be (the link applies -Bᵀ f to its joints). An equation that other ties
/// or restraints already held carries none (its share cannot be told apart).
pub fn fixed_forces(
    links: &[LinearLink],
    order: &[(usize, usize, usize)],
    taken: &[crate::rigid::Taken],
    need: &[f64],
) -> Vec<[f64; 6]> {
    let mut out = vec![[0.0; 6]; links.len()];
    if order.is_empty() {
        return out;
    }
    let mut rest = need.to_vec();
    for &(li, d, k) in order.iter().rev() {
        let t = &taken[k];
        let mu = t.followers.iter().map(|&(a, v)| v * rest[a]).sum::<f64>() / t.pivot;
        for (a, c) in links[li].equation(d) {
            rest[a] -= c * mu;
        }
        out[li][d] = -mu;
    }
    out
}
