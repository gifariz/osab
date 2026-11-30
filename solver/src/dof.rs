//! Degree-of-freedom numbering. The joints with equations are put in a fill-reducing order
//! ([`crate::sparse::Pattern`]), so the factor of the stiffness stays sparse; each joint's free DOFs
//! get consecutive equation numbers in that order.

use std::sync::Arc;

use crate::sparse::Pattern;

pub const NDF: usize = 6;

/// What an equation order is made from (see [`DofMap::placed`]).
#[derive(PartialEq)]
struct OrderInputs {
    n_nodes: usize,
    no_equation: Vec<bool>,
    connections: Vec<[usize; 2]>,
    xyz: Option<Vec<[u64; 3]>>,
}

thread_local! {
    /// While a [`ReuseOrders`] guard lives on this thread: the last order made, kept for an analysis with
    /// exactly the same inputs (a cracked case's analyses differ only in the stiffness values).
    static REUSE: std::cell::RefCell<Option<Option<(OrderInputs, DofMap)>>> = const { std::cell::RefCell::new(None) };
}

/// Keeps equation orders for reuse on this thread until dropped (see [`DofMap::placed_reused`]).
pub struct ReuseOrders(());

pub fn reuse_orders() -> ReuseOrders {
    REUSE.with(|r| *r.borrow_mut() = Some(None));
    ReuseOrders(())
}

impl Drop for ReuseOrders {
    fn drop(&mut self) {
        REUSE.with(|r| *r.borrow_mut() = None);
    }
}

#[derive(Clone)]
pub struct DofMap {
    /// Equation number of DOF `node * 6 + d`, or `None` when restrained.
    pub eq: Vec<Option<usize>>,
    pub n_eq: usize,
    /// Where the stiffness and its factor have entries, in these equation numbers.
    pub pattern: Arc<Pattern>,
}

impl DofMap {
    /// `no_equation[node * 6 + d]` (restrained, or carried by another joint); `connections` = pairs of
    /// joints that share an element.
    pub fn new(n_nodes: usize, no_equation: &[bool], connections: &[[usize; 2]]) -> Self {
        Self::placed(n_nodes, no_equation, connections, None)
    }

    /// [`DofMap::new`] with the joints' positions, which the nested dissection order needs
    /// ([`crate::order::set_method`]; without positions, minimum degree).
    /// [`DofMap::placed`], or the order made last with exactly the same inputs while a [`reuse_orders`] guard
    /// lives on this thread (the same order either way).
    pub fn placed_reused(
        n_nodes: usize,
        no_equation: &[bool],
        connections: &[[usize; 2]],
        xyz: Option<&[[f64; 3]]>,
    ) -> Self {
        let active = REUSE.with(|r| r.borrow().is_some());
        if !active {
            return Self::placed(n_nodes, no_equation, connections, xyz);
        }
        let inputs = OrderInputs {
            n_nodes,
            no_equation: no_equation.to_vec(),
            connections: connections.to_vec(),
            xyz: xyz.map(|p| p.iter().map(|q| q.map(f64::to_bits)).collect()),
        };
        let kept = REUSE.with(|r| match &*r.borrow() {
            Some(Some((k, map))) if *k == inputs => Some(map.clone()),
            _ => None,
        });
        if let Some(map) = kept {
            return map;
        }
        let map = Self::placed(n_nodes, no_equation, connections, xyz);
        REUSE.with(|r| {
            if let Some(slot) = r.borrow_mut().as_mut() {
                *slot = Some((inputs, map.clone()));
            }
        });
        map
    }

    pub fn placed(
        n_nodes: usize,
        no_equation: &[bool],
        connections: &[[usize; 2]],
        xyz: Option<&[[f64; 3]]>,
    ) -> Self {
        // The graph of the joints with equations, each weighted by its number of equations.
        let free = |n: usize| (0..NDF).filter(move |&d| !no_equation[n * NDF + d]);
        let mut vertex = vec![None; n_nodes];
        let mut nodes = Vec::new();
        let mut weight = Vec::new();
        for n in 0..n_nodes {
            let w = free(n).count();
            if w > 0 {
                vertex[n] = Some(nodes.len());
                nodes.push(n);
                weight.push(w);
            }
        }
        let mut adj: Vec<Vec<usize>> = vec![Vec::new(); nodes.len()];
        for &[a, b] in connections {
            if let (Some(va), Some(vb)) = (vertex[a], vertex[b]) {
                if va != vb {
                    adj[va].push(vb);
                    adj[vb].push(va);
                }
            }
        }
        for list in &mut adj {
            list.sort_unstable();
            list.dedup();
        }
        let at: Option<Vec<[f64; 3]>> = xyz.map(|xyz| nodes.iter().map(|&n| xyz[n]).collect());
        let pattern = Arc::new(Pattern::chosen(&adj, &weight, at.as_deref()));
        let mut eq = vec![None; n_nodes * NDF];
        for (v, &n) in nodes.iter().enumerate() {
            for (i, d) in free(n).enumerate() {
                eq[n * NDF + d] = Some(pattern.first_equation(v) + i);
            }
        }
        DofMap {
            eq,
            n_eq: pattern.len(),
            pattern,
        }
    }

    /// Node and local DOF index for an equation number.
    pub fn locate(&self, equation: usize) -> (usize, usize) {
        let k = self
            .eq
            .iter()
            .position(|e| *e == Some(equation))
            .expect("valid equation");
        (k / NDF, k % NDF)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_free_dofs_only() {
        let mut restrained = vec![false; 3 * NDF];
        for d in 0..NDF {
            restrained[d] = true; // node 0 fixed
        }
        let map = DofMap::new(3, &restrained, &[[0, 1], [1, 2]]);
        assert_eq!(map.n_eq, 12);
        assert!(map.eq[..NDF].iter().all(|e| e.is_none()));
        let (node, d) = map.locate(map.eq[2 * NDF + 4].unwrap());
        assert_eq!((node, d), (2, 4));
    }

    #[test]
    fn every_equation_once_and_each_joint_together() {
        // A 5 x 4 grid of joints, a few DOFs restrained, one joint with no equation at all.
        let (nx, ny) = (5, 4);
        let mut connections = Vec::new();
        for j in 0..ny {
            for i in 0..nx {
                let n = j * nx + i;
                if i + 1 < nx {
                    connections.push([n, n + 1]);
                }
                if j + 1 < ny {
                    connections.push([n, n + nx]);
                }
            }
        }
        let n_nodes = nx * ny;
        let mut no_equation = vec![false; n_nodes * NDF];
        for d in [0, 2, 4] {
            no_equation[3 * NDF + d] = true;
        }
        for d in 0..NDF {
            no_equation[7 * NDF + d] = true;
        }
        let map = DofMap::new(n_nodes, &no_equation, &connections);
        assert_eq!(map.n_eq, n_nodes * NDF - 3 - NDF);
        let mut seen = vec![false; map.n_eq];
        for n in 0..n_nodes {
            let eqs: Vec<usize> = (0..NDF).filter_map(|d| map.eq[n * NDF + d]).collect();
            for w in eqs.windows(2) {
                assert_eq!(w[1], w[0] + 1);
            }
            for e in eqs {
                assert!(!seen[e]);
                seen[e] = true;
            }
        }
        assert!(seen.iter().all(|s| *s));
    }
}
