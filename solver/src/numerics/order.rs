//! Fill-reducing order of the joints for the sparse LDLᵀ factorization, and its symbolic analysis.
//!
//! Every joint carries several equations (up to 6), and its equations share one sparsity pattern, so the
//! order and the structure of the factor are worked out on the joint graph, each joint weighted by its
//! number of equations:
//! - approximate minimum degree on the quotient graph (Amestoy, Davis and Duff 1996; Davis, *Direct
//!   Methods for Sparse Linear Systems*, ch. 7), with supervariables, mass elimination and element
//!   absorption; joints of very high degree go last (George and Liu 1989);
//! - the elimination tree (Liu 1986, 1990) and its postorder, which leaves the fill unchanged;
//! - the factor's column structure by merging the children's structures up the tree, and supernodes:
//!   chains of joints whose columns share their structure below the diagonal block (Liu, Ng and Peyton
//!   1993), merged with a small parent when few zeros are added (Ashcraft and Grimes 1989).

use std::cmp::Reverse;
use std::collections::BinaryHeap;

const NONE: usize = usize::MAX;

/// The order in which to eliminate the vertices of a graph (`adj`: neighbours of each vertex, no self
/// loops, both directions listed) whose vertex `i` carries `weight[i]` >= 1 equations.
pub fn minimum_degree(adj: &[Vec<usize>], weight: &[usize]) -> Vec<usize> {
    #[derive(Clone, Copy, PartialEq)]
    enum State {
        Var,
        Elem,
        Gone,
    }
    let n = adj.len();
    let mut state = vec![State::Var; n];
    // Vertices of very high degree (e.g. the master joint of a rigid floor) are ordered last.
    let dense = 16.max((10.0 * (n as f64).sqrt()) as usize);
    let mut last = Vec::new();
    for i in 0..n {
        if adj[i].len() > dense {
            state[i] = State::Gone;
            last.push(i);
        }
    }
    let mut nv: Vec<usize> = weight.to_vec();
    let mut members: Vec<Vec<usize>> = (0..n).map(|i| vec![i]).collect();
    let mut a: Vec<Vec<usize>> = adj
        .iter()
        .map(|l| {
            l.iter()
                .copied()
                .filter(|&j| state[j] == State::Var)
                .collect()
        })
        .collect();
    let mut e: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut le: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut deg: Vec<usize> = (0..n).map(|i| a[i].iter().map(|&j| nv[j]).sum()).collect();
    let mut remaining: usize = (0..n)
        .filter(|&i| state[i] == State::Var)
        .map(|i| nv[i])
        .sum();
    let mut heap: BinaryHeap<Reverse<(usize, usize)>> = (0..n)
        .filter(|&i| state[i] == State::Var)
        .map(|i| Reverse((deg[i], i)))
        .collect();
    let mut mark = vec![0usize; n];
    let mut stamp = 0usize;
    let mut w = vec![0isize; n];
    let mut wmark = vec![0usize; n];
    let mut order = Vec::with_capacity(n);

    while let Some(Reverse((d, p))) = heap.pop() {
        if state[p] != State::Var || d != deg[p] {
            continue;
        }
        // The new element p: its variables Lp are p's variables and those of the elements it absorbs.
        stamp += 1;
        mark[p] = stamp;
        let mut lp = Vec::new();
        for &el in &e[p] {
            if state[el] != State::Elem {
                continue;
            }
            for &v in &le[el] {
                if state[v] == State::Var && mark[v] != stamp {
                    mark[v] = stamp;
                    lp.push(v);
                }
            }
            state[el] = State::Gone;
            le[el] = Vec::new();
        }
        for &v in &a[p] {
            if state[v] == State::Var && mark[v] != stamp {
                mark[v] = stamp;
                lp.push(v);
            }
        }
        a[p] = Vec::new();
        e[p] = Vec::new();
        state[p] = State::Elem;
        order.extend_from_slice(&members[p]);
        remaining -= nv[p];
        nv[p] = 0;
        // Lp's variables now reach each other through p.
        for &i in &lp {
            e[i].retain(|&x| state[x] == State::Elem);
            e[i].push(p);
            a[i].retain(|&j| state[j] == State::Var && mark[j] != stamp);
        }
        // w(e) = weight of Le outside Lp, for every other element next to Lp; an element inside Lp is
        // absorbed into p.
        let mut touched = Vec::new();
        for &i in &lp {
            for &el in &e[i] {
                if el == p {
                    continue;
                }
                if wmark[el] != stamp {
                    wmark[el] = stamp;
                    le[el].retain(|&v| state[v] == State::Var);
                    w[el] = le[el].iter().map(|&v| nv[v] as isize).sum();
                    touched.push(el);
                }
                w[el] -= nv[i] as isize;
            }
        }
        for &el in &touched {
            if w[el] == 0 {
                state[el] = State::Gone;
                le[el] = Vec::new();
            }
        }
        // Supervariables: variables of Lp with the same elements and variables are merged.
        let mut keyed: Vec<(u64, usize)> = lp
            .iter()
            .map(|&i| {
                e[i].retain(|&x| state[x] == State::Elem);
                e[i].sort_unstable();
                a[i].sort_unstable();
                let h = e[i]
                    .iter()
                    .chain(&a[i])
                    .fold(0u64, |h, &x| h.wrapping_add(x as u64 + 1));
                (h, i)
            })
            .collect();
        keyed.sort_unstable();
        let mut g = 0;
        while g < keyed.len() {
            let mut end = g + 1;
            while end < keyed.len() && keyed[end].0 == keyed[g].0 {
                end += 1;
            }
            for x in g..end {
                let i = keyed[x].1;
                if state[i] != State::Var {
                    continue;
                }
                for y in x + 1..end {
                    let j = keyed[y].1;
                    if state[j] == State::Var && e[i] == e[j] && a[i] == a[j] {
                        nv[i] += nv[j];
                        nv[j] = 0;
                        let mj = std::mem::take(&mut members[j]);
                        members[i].extend(mj);
                        deg[i] = deg[i].saturating_sub(nv[i]);
                        state[j] = State::Gone;
                        a[j] = Vec::new();
                        e[j] = Vec::new();
                    }
                }
            }
            g = end;
        }
        // Mass elimination: a variable reached only through p goes with p.
        let mut kept = Vec::with_capacity(lp.len());
        for &i in &lp {
            if state[i] != State::Var {
                continue;
            }
            if a[i].is_empty() && e[i].len() == 1 {
                order.extend_from_slice(&members[i]);
                remaining -= nv[i];
                nv[i] = 0;
                state[i] = State::Gone;
                e[i] = Vec::new();
            } else {
                kept.push(i);
            }
        }
        // Approximate external degrees of Lp's variables.
        let lpw: usize = kept.iter().map(|&v| nv[v]).sum();
        for &i in &kept {
            let ext_a: usize = a[i]
                .iter()
                .filter(|&&j| state[j] == State::Var)
                .map(|&j| nv[j])
                .sum();
            let ext_e: isize = e[i]
                .iter()
                .filter(|&&x| x != p && state[x] == State::Elem)
                .map(|&x| w[x])
                .sum();
            let own = lpw - nv[i];
            let bound = ext_a + ext_e.max(0) as usize + own;
            let d = (remaining - nv[i]).min(deg[i] + own).min(bound);
            deg[i] = d;
            heap.push(Reverse((d, i)));
        }
        le[p] = kept;
    }
    order.extend(last);
    order
}

/// The symbolic factorization on the joint graph: the final order (a postorder of the elimination tree
/// with each supernode's joints together), the supernodes as ranges of positions, and the positions
/// below each supernode's diagonal block that its columns reach.
#[derive(Debug, Clone)]
pub struct Symbolic {
    /// Vertex at each position (the elimination order).
    pub order: Vec<usize>,
    /// Supernode `s` holds the positions `start[s]..start[s + 1]`.
    pub start: Vec<usize>,
    /// Positions below supernode `s`'s diagonal block that its columns reach, ascending.
    pub rows: Vec<Vec<usize>>,
    /// Parent supernode in the elimination tree (`None` at a root).
    pub parent: Vec<Option<usize>>,
}

/// When a child supernode may be merged into its parent: always while the merged block has at most
/// `small` columns (equations), otherwise while its zeros stay below `fraction` of its entries.
#[derive(Debug, Clone, Copy)]
pub struct Relax {
    pub small: usize,
    pub fraction: f64,
}

impl Relax {
    pub const NONE: Relax = Relax {
        small: 0,
        fraction: 0.0,
    };

    fn allows(&self, k: usize, zeros: usize, entries: usize) -> bool {
        k <= self.small || (zeros as f64) <= self.fraction * entries as f64
    }
}

/// A supernode while they are merged: its vertices in order (as positions of the first postorder), the
/// weight of its columns and of the rows below them, and the zeros merging has put into its block.
#[derive(Clone, Default)]
struct Group {
    cols: Vec<usize>,
    k: usize,
    m: usize,
    zeros: usize,
}

impl Symbolic {
    /// `order` is any elimination order of the graph (e.g. [`minimum_degree`]); it becomes a postorder
    /// of its elimination tree with each supernode's joints together, which keeps the fill but for the
    /// zeros that merging small supernodes adds (`relax`).
    pub fn new(adj: &[Vec<usize>], weight: &[usize], order: &[usize], relax: Relax) -> Symbolic {
        let n = adj.len();
        let mut pos = vec![NONE; n];
        for (k, &v) in order.iter().enumerate() {
            pos[v] = k;
        }
        let tree = etree(adj, order, &pos);
        let post = postorder(&tree);
        let mut renumber = vec![0; n];
        for (k, &old) in post.iter().enumerate() {
            renumber[old] = k;
        }
        let order: Vec<usize> = post.iter().map(|&k| order[k]).collect();
        for (k, &v) in order.iter().enumerate() {
            pos[v] = k;
        }
        let mut parent = vec![NONE; n];
        for (old, &p) in tree.iter().enumerate() {
            if p != NONE {
                parent[renumber[old]] = renumber[p];
            }
        }
        let mut children = vec![0usize; n];
        for &p in &parent {
            if p != NONE {
                children[p] += 1;
            }
        }
        // Column structures (positions below each joint): the graph's own, merged with the children's,
        // whose first entry is the parent itself; only their lengths are kept. A joint continues the
        // supernode of the joint before it when it is that joint's parent with no other child and their
        // structures match.
        let wt = |k: usize| weight[order[k]];
        let mut pending: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut cols: Vec<Vec<usize>> = vec![Vec::new(); n];
        let mut len = vec![0usize; n];
        let mut wlen = vec![0usize; n];
        let mut first = Vec::new();
        for k in 0..n {
            let mut s: Vec<usize> = adj[order[k]]
                .iter()
                .map(|&v| pos[v])
                .filter(|&i| i > k)
                .collect();
            s.sort_unstable();
            s.dedup();
            for c in std::mem::take(&mut pending[k]) {
                let cs = std::mem::take(&mut cols[c]);
                s = merge(&s, &cs[1..]);
            }
            len[k] = s.len();
            wlen[k] = s.iter().map(|&i| wt(i)).sum();
            let chained =
                k > 0 && parent[k - 1] == k && children[k] == 1 && len[k - 1] == len[k] + 1;
            if !chained {
                first.push(k);
            }
            if parent[k] != NONE {
                pending[parent[k]].push(k);
            }
            cols[k] = s;
        }
        drop(cols);
        // Fundamental supernodes and their tree.
        let ns = first.len();
        let mut group_of = vec![0usize; n];
        let mut groups: Vec<Group> = (0..ns)
            .map(|s| {
                let end = if s + 1 < ns { first[s + 1] } else { n };
                for k in first[s]..end {
                    group_of[k] = s;
                }
                Group {
                    cols: (first[s]..end).collect(),
                    k: (first[s]..end).map(wt).sum(),
                    m: wlen[end - 1],
                    zeros: 0,
                }
            })
            .collect();
        let mut sparent: Vec<usize> = (0..ns)
            .map(|s| {
                let last = first.get(s + 1).copied().unwrap_or(n) - 1;
                if parent[last] == NONE {
                    NONE
                } else {
                    group_of[parent[last]]
                }
            })
            .collect();
        // Small supernodes merge into their parent (children first): the child's columns go in front
        // of the parent's and take the parent's rows, which adds zeros to the child's columns.
        let mut kids: Vec<Vec<usize>> = vec![Vec::new(); ns];
        for s in 0..ns {
            if sparent[s] != NONE {
                kids[sparent[s]].push(s);
            }
        }
        let mut alive = vec![true; ns];
        for p in 0..ns {
            let mut merged_cols: Vec<usize> = Vec::new();
            let mut i = 0;
            while i < kids[p].len() {
                let c = kids[p][i];
                i += 1;
                let (gc, gp) = (&groups[c], &groups[p]);
                let added = gc.k * (gp.k + gp.m).saturating_sub(gc.m);
                let k = gc.k + gp.k;
                let entries = k * (k + 1) / 2 + k * gp.m;
                let zeros = gc.zeros + gp.zeros + added;
                if !relax.allows(k, zeros, entries) {
                    continue;
                }
                let gc = std::mem::take(&mut groups[c]);
                alive[c] = false;
                merged_cols.extend(gc.cols);
                groups[p].k = k;
                groups[p].zeros = zeros;
                // The merged child's children become the parent's (and may merge in their turn).
                let grand = std::mem::take(&mut kids[c]);
                for &g in &grand {
                    sparent[g] = p;
                }
                kids[p].extend(grand);
            }
            if !merged_cols.is_empty() {
                merged_cols.append(&mut groups[p].cols);
                groups[p].cols = merged_cols;
            }
        }
        // The final order: a postorder of the merged tree, each supernode's columns after its subtrees.
        let live: Vec<usize> = (0..ns).filter(|&s| alive[s]).collect();
        let mut index = vec![NONE; ns];
        for (i, &s) in live.iter().enumerate() {
            index[s] = i;
        }
        let tparent: Vec<usize> = live
            .iter()
            .map(|&s| {
                if sparent[s] == NONE {
                    NONE
                } else {
                    index[sparent[s]]
                }
            })
            .collect();
        let spost = postorder(&tparent);
        let mut final_order = Vec::with_capacity(n);
        let mut start = Vec::with_capacity(live.len() + 1);
        let mut snew = vec![0usize; live.len()];
        for (i, &t) in spost.iter().enumerate() {
            snew[t] = i;
            start.push(final_order.len());
            final_order.extend(groups[live[t]].cols.iter().map(|&k| order[k]));
        }
        start.push(n);
        let order = final_order;
        for (k, &v) in order.iter().enumerate() {
            pos[v] = k;
        }
        let sparent: Vec<Option<usize>> = spost
            .iter()
            .map(|&t| (tparent[t] != NONE).then(|| snew[tparent[t]]))
            .collect();
        // Rows below each supernode: its joints' neighbours beyond it and its children's rows beyond it.
        let nsup = start.len() - 1;
        let mut rows: Vec<Vec<usize>> = vec![Vec::new(); nsup];
        let mut pending: Vec<Vec<usize>> = vec![Vec::new(); nsup];
        for s in 0..nsup {
            let last = start[s + 1] - 1;
            let mut r: Vec<usize> = (start[s]..=last)
                .flat_map(|k| adj[order[k]].iter().map(|&v| pos[v]))
                .filter(|&i| i > last)
                .collect();
            r.sort_unstable();
            r.dedup();
            for c in std::mem::take(&mut pending[s]) {
                let beyond: Vec<usize> = rows[c].iter().copied().filter(|&i| i > last).collect();
                r = merge(&r, &beyond);
            }
            if let Some(p) = sparent[s] {
                pending[p].push(s);
            }
            rows[s] = r;
        }
        Symbolic {
            order,
            start,
            rows,
            parent: sparent,
        }
    }

    /// Entries of the factor and multiply-add pairs of the factorization, counting equations (`weight`
    /// of each vertex).
    pub fn cost(&self, weight: &[usize]) -> (usize, f64) {
        let mut entries = 0;
        let mut ops = 0.0;
        for s in 0..self.rows.len() {
            let k: usize = (self.start[s]..self.start[s + 1])
                .map(|i| weight[self.order[i]])
                .sum();
            let m: usize = self.rows[s].iter().map(|&i| weight[self.order[i]]).sum();
            entries += k * (k + 1) / 2 + k * m;
            for t in 0..k {
                let c = (k - 1 - t + m) as f64;
                ops += c * c / 2.0;
            }
        }
        (entries, ops)
    }
}

/// Elimination tree of the graph in the order `order` (`pos` = position of each vertex): the parent
/// position of every position, `NONE` at roots.
fn etree(adj: &[Vec<usize>], order: &[usize], pos: &[usize]) -> Vec<usize> {
    let n = order.len();
    let mut parent = vec![NONE; n];
    let mut anc = vec![NONE; n];
    for k in 0..n {
        for &v in &adj[order[k]] {
            let mut r = pos[v];
            if r >= k {
                continue;
            }
            while anc[r] != NONE && anc[r] != k {
                let t = anc[r];
                anc[r] = k;
                r = t;
            }
            if anc[r] == NONE {
                anc[r] = k;
                parent[r] = k;
            }
        }
    }
    parent
}

/// Postorder of a forest given by parents (`NONE` at roots): children in ascending order.
fn postorder(parent: &[usize]) -> Vec<usize> {
    let n = parent.len();
    let mut head = vec![NONE; n];
    let mut next = vec![NONE; n];
    for k in (0..n).rev() {
        if parent[k] != NONE {
            next[k] = head[parent[k]];
            head[parent[k]] = k;
        }
    }
    let mut out = Vec::with_capacity(n);
    let mut stack = Vec::new();
    for root in (0..n).filter(|&k| parent[k] == NONE) {
        stack.push(root);
        while let Some(&top) = stack.last() {
            let c = head[top];
            if c == NONE {
                stack.pop();
                out.push(top);
            } else {
                head[top] = next[c];
                stack.push(c);
            }
        }
    }
    out
}

/// Union of two ascending lists.
fn merge(a: &[usize], b: &[usize]) -> Vec<usize> {
    let mut out = Vec::with_capacity(a.len() + b.len());
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => {
                out.push(a[i]);
                i += 1;
            }
            std::cmp::Ordering::Greater => {
                out.push(b[j]);
                j += 1;
            }
            std::cmp::Ordering::Equal => {
                out.push(a[i]);
                i += 1;
                j += 1;
            }
        }
    }
    out.extend_from_slice(&a[i..]);
    out.extend_from_slice(&b[j..]);
    out
}

/// The fill-reducing order of the analysis. The results differ only by rounding; the choice depends on
/// the model alone (its joints, their positions and connections), never on the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    MinimumDegree,
    NestedDissection,
    /// Both, and the one whose factorization takes fewer operations.
    Smaller,
}

static METHOD: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(2);

/// Chooses the order for the analyses that follow ([`Method::Smaller`] unless set).
pub fn set_method(m: Method) {
    let k = match m {
        Method::MinimumDegree => 0,
        Method::NestedDissection => 1,
        Method::Smaller => 2,
    };
    METHOD.store(k, std::sync::atomic::Ordering::Relaxed);
}

pub fn method() -> Method {
    match METHOD.load(std::sync::atomic::Ordering::Relaxed) {
        0 => Method::MinimumDegree,
        1 => Method::NestedDissection,
        _ => Method::Smaller,
    }
}

/// Pieces of at most this many vertices are ordered by minimum degree.
const LEAF: usize = 256;

/// A nested dissection order (George 1973; George and Liu, *Computer Solution of Large Sparse Positive
/// Definite Systems*, 1981, ch. 8) from the vertices' positions `xyz`: a piece of the graph is cut by a
/// plane across X, Y or Z; the vertices on one side of the cut that have neighbours on the other (the
/// separator) are ordered last, and each side is ordered the same way, down to pieces of [`LEAF`]
/// vertices, ordered by [`minimum_degree`]. Of all cuts between two distinct coordinates that leave each
/// side at least a quarter of the piece's equations, the one with the fewest separator equations is taken
/// (closest to the middle when equal), found for every cut of an axis in one sweep. Vertices of very high
/// degree go last, as in [`minimum_degree`].
pub fn nested_dissection(adj: &[Vec<usize>], weight: &[usize], xyz: &[[f64; 3]]) -> Vec<usize> {
    let n = adj.len();
    let dense_degree = 16.max((10.0 * (n as f64).sqrt()) as usize);
    let dense: Vec<bool> = adj.iter().map(|l| l.len() > dense_degree).collect();
    let mut nd = Dissection {
        adj,
        weight,
        xyz,
        inside: vec![false; n],
        group: vec![0; n],
        local: vec![NONE; n],
        out: Vec::with_capacity(n),
    };
    let all: Vec<usize> = (0..n).filter(|&v| !dense[v]).collect();
    nd.dissect(all);
    nd.out.extend((0..n).filter(|&v| dense[v]));
    nd.out
}

struct Dissection<'a> {
    adj: &'a [Vec<usize>],
    weight: &'a [usize],
    xyz: &'a [[f64; 3]],
    /// Scratch: in the piece being cut; the group of equal coordinates; the index in a leaf.
    inside: Vec<bool>,
    group: Vec<usize>,
    local: Vec<usize>,
    out: Vec<usize>,
}

/// A cut of a piece: the axis, the first group on the far side, the separator's side (`true`: the
/// near side's vertices with far neighbours) and its equations, and how far from the middle it is.
#[derive(Clone, Copy)]
struct Cut {
    axis: usize,
    at: usize,
    near: bool,
    separator: usize,
    off_middle: usize,
}

impl Dissection<'_> {
    fn dissect(&mut self, piece: Vec<usize>) {
        if piece.len() <= LEAF {
            return self.leaf(&piece);
        }
        for &v in &piece {
            self.inside[v] = true;
        }
        let mut best: Option<Cut> = None;
        for axis in 0..3 {
            if let Some(cut) = self.best_cut(&piece, axis) {
                let better = best
                    .is_none_or(|b| (cut.separator, cut.off_middle) < (b.separator, b.off_middle));
                if better {
                    best = Some(cut);
                }
            }
        }
        let Some(cut) = best else {
            for &v in &piece {
                self.inside[v] = false;
            }
            return self.leaf(&piece);
        };
        // The groups of the chosen axis again (the last axis tried overwrote them).
        self.groups(&piece, cut.axis);
        let far = |g: usize| g >= cut.at;
        let (mut near_side, mut far_side, mut separator) = (Vec::new(), Vec::new(), Vec::new());
        for &v in &piece {
            let on_far = far(self.group[v]);
            let crosses = self.adj[v]
                .iter()
                .any(|&u| self.inside[u] && far(self.group[u]) != on_far);
            if crosses && on_far != cut.near {
                separator.push(v);
            } else if on_far {
                far_side.push(v);
            } else {
                near_side.push(v);
            }
        }
        for &v in &piece {
            self.inside[v] = false;
        }
        drop(piece);
        self.dissect(near_side);
        self.dissect(far_side);
        self.out.extend(separator);
    }

    /// Numbers the groups of equal coordinates along `axis` of the vertices of `piece` (ascending);
    /// returns the number of groups and the vertices sorted.
    fn groups(&mut self, piece: &[usize], axis: usize) -> usize {
        let mut sorted = piece.to_vec();
        sorted.sort_unstable_by(|&a, &b| self.xyz[a][axis].total_cmp(&self.xyz[b][axis]));
        let lo = self.xyz[sorted[0]][axis];
        let hi = self.xyz[*sorted.last().expect("a vertex")][axis];
        let tol = 1e-9 * (hi - lo).abs().max(1.0);
        let mut g = 0;
        let mut prev = lo;
        for &v in &sorted {
            let x = self.xyz[v][axis];
            if x - prev > tol {
                g += 1;
            }
            prev = x;
            self.group[v] = g;
        }
        g + 1
    }

    /// The best cut across `axis`, if the piece has two distinct coordinates there.
    fn best_cut(&mut self, piece: &[usize], axis: usize) -> Option<Cut> {
        let groups = self.groups(piece, axis);
        if groups < 2 {
            return None;
        }
        // A cut `at` g puts groups < g on the near side. Vertex v of group a counts in the near-side
        // separator of the cuts a < g <= (its farthest neighbour's group), and in the far-side separator
        // of the cuts (its nearest neighbour's group) < g <= a.
        let mut near = vec![0i64; groups + 1];
        let mut far = vec![0i64; groups + 1];
        let mut in_group = vec![0usize; groups];
        for &v in piece {
            let a = self.group[v];
            let w = self.weight[v];
            in_group[a] += w;
            let (mut lo, mut hi) = (a, a);
            for &u in &self.adj[v] {
                if self.inside[u] {
                    lo = lo.min(self.group[u]);
                    hi = hi.max(self.group[u]);
                }
            }
            if hi > a {
                near[a + 1] += w as i64;
                near[hi + 1] -= w as i64;
            }
            if lo < a {
                far[lo + 1] += w as i64;
                far[a + 1] -= w as i64;
            }
        }
        let total: usize = in_group.iter().sum();
        let (mut sep_near, mut sep_far, mut before) = (0i64, 0i64, 0usize);
        let mut best: Option<Cut> = None;
        let mut fallback: Option<Cut> = None;
        for g in 1..groups {
            sep_near += near[g];
            sep_far += far[g];
            before += in_group[g - 1];
            let (separator, side) = if sep_near <= sep_far {
                (sep_near as usize, true)
            } else {
                (sep_far as usize, false)
            };
            let cut = Cut {
                axis,
                at: g,
                near: side,
                separator,
                off_middle: (2 * before).abs_diff(total),
            };
            if 4 * before >= total && 4 * (total - before) >= total {
                if best
                    .is_none_or(|b| (cut.separator, cut.off_middle) < (b.separator, b.off_middle))
                {
                    best = Some(cut);
                }
            } else if fallback.is_none_or(|b| cut.off_middle < b.off_middle) {
                fallback = Some(cut);
            }
        }
        best.or(fallback)
    }

    /// Orders a small piece by minimum degree on the graph inside it.
    fn leaf(&mut self, piece: &[usize]) {
        for (k, &v) in piece.iter().enumerate() {
            self.local[v] = k;
        }
        let adj: Vec<Vec<usize>> = piece
            .iter()
            .map(|&v| {
                self.adj[v]
                    .iter()
                    .filter_map(|&u| (self.local[u] != NONE).then_some(self.local[u]))
                    .collect()
            })
            .collect();
        let weight: Vec<usize> = piece.iter().map(|&v| self.weight[v]).collect();
        let order = minimum_degree(&adj, &weight);
        for &v in piece {
            self.local[v] = NONE;
        }
        self.out.extend(order.into_iter().map(|k| piece[k]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A grid of `nx` x `ny` vertices joined like 4-node elements (each to its 8 neighbours).
    fn grid(nx: usize, ny: usize) -> Vec<Vec<usize>> {
        let id = |i: usize, j: usize| i * ny + j;
        let mut adj = vec![Vec::new(); nx * ny];
        for i in 0..nx {
            for j in 0..ny {
                for (di, dj) in [
                    (-1i64, -1i64),
                    (-1, 0),
                    (-1, 1),
                    (0, -1),
                    (0, 1),
                    (1, -1),
                    (1, 0),
                    (1, 1),
                ] {
                    let (a, b) = (i as i64 + di, j as i64 + dj);
                    if a >= 0 && b >= 0 && (a as usize) < nx && (b as usize) < ny {
                        adj[id(i, j)].push(id(a as usize, b as usize));
                    }
                }
            }
        }
        adj
    }

    /// The structure below each column of the factor, by eliminating one vertex at a time (dense sets).
    fn brute_structure(adj: &[Vec<usize>], order: &[usize]) -> Vec<Vec<usize>> {
        let n = adj.len();
        let mut pos = vec![0; n];
        for (k, &v) in order.iter().enumerate() {
            pos[v] = k;
        }
        let mut set: Vec<std::collections::BTreeSet<usize>> = (0..n)
            .map(|k| {
                adj[order[k]]
                    .iter()
                    .map(|&v| pos[v])
                    .filter(|&i| i > k)
                    .collect()
            })
            .collect();
        for k in 0..n {
            let s: Vec<usize> = set[k].iter().copied().collect();
            if let Some(&p) = s.first() {
                for &i in &s[1..] {
                    set[p].insert(i);
                }
            }
        }
        set.into_iter().map(|s| s.into_iter().collect()).collect()
    }

    /// A box of `nx` x `ny` x `nz` vertices joined like 8-node bricks (each to its 26 neighbours), and
    /// their positions.
    fn bricks(nx: usize, ny: usize, nz: usize) -> (Vec<Vec<usize>>, Vec<[f64; 3]>) {
        let id = |i: usize, j: usize, k: usize| (i * ny + j) * nz + k;
        let mut adj = vec![Vec::new(); nx * ny * nz];
        let mut xyz = vec![[0.0; 3]; nx * ny * nz];
        for i in 0..nx {
            for j in 0..ny {
                for k in 0..nz {
                    xyz[id(i, j, k)] = [i as f64, j as f64, k as f64];
                    for d in 0..27 {
                        let (a, b, c) = (
                            i as i64 + d / 9 - 1,
                            j as i64 + (d / 3) % 3 - 1,
                            k as i64 + d % 3 - 1,
                        );
                        if d != 13
                            && (0..nx as i64).contains(&a)
                            && (0..ny as i64).contains(&b)
                            && (0..nz as i64).contains(&c)
                        {
                            adj[id(i, j, k)].push(id(a as usize, b as usize, c as usize));
                        }
                    }
                }
            }
        }
        (adj, xyz)
    }

    #[test]
    fn nested_dissection_is_a_permutation_with_less_work_than_minimum_degree_on_a_solid() {
        let (adj, xyz) = bricks(24, 24, 24);
        let one = vec![1; adj.len()];
        let order = nested_dissection(&adj, &one, &xyz);
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..adj.len()).collect::<Vec<_>>());
        let nd = Symbolic::new(&adj, &one, &order, Relax::NONE).cost(&one);
        let md = Symbolic::new(&adj, &one, &minimum_degree(&adj, &one), Relax::NONE).cost(&one);
        eprintln!("bricks: nested dissection {nd:?}, minimum degree {md:?}");
        assert!(
            nd.1 < md.1,
            "nested dissection {nd:?}, minimum degree {md:?}"
        );
        // A flat grid with every vertex at the same height, and a joint joined to all (goes last).
        let mut adj = grid(60, 50);
        let n = adj.len();
        for (v, list) in adj.iter_mut().enumerate() {
            list.push(n);
            let _ = v;
        }
        adj.push((0..n).collect());
        let xyz: Vec<[f64; 3]> = (0..=n)
            .map(|v| [(v / 50) as f64, (v % 50) as f64, 0.0])
            .collect();
        let order = nested_dissection(&adj, &vec![6; n + 1], &xyz);
        assert_eq!(order.last(), Some(&n));
        let mut sorted = order;
        sorted.sort_unstable();
        assert_eq!(sorted, (0..=n).collect::<Vec<_>>());
    }

    #[test]
    fn minimum_degree_is_a_permutation_with_less_fill_than_the_natural_order() {
        let adj = grid(40, 30);
        let w = vec![6; adj.len()];
        let order = minimum_degree(&adj, &w);
        let mut sorted = order.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, (0..adj.len()).collect::<Vec<_>>());
        let natural: Vec<usize> = (0..adj.len()).collect();
        let fill = |o: &[usize]| brute_structure(&adj, o).iter().map(Vec::len).sum::<usize>();
        let (md, nat) = (fill(&order), fill(&natural));
        assert!(md * 10 < nat * 7, "minimum degree {md}, natural {nat}");
        // `cost` counts the same entries (with the diagonal) when no supernodes are merged.
        let one = vec![1; adj.len()];
        let sym = Symbolic::new(&adj, &one, &order, Relax::NONE);
        assert_eq!(sym.cost(&one).0, md + adj.len());
        // On a larger grid the gain grows (banded fill grows faster than minimum degree's).
        let adj = grid(150, 150);
        let one = vec![1; adj.len()];
        let natural: Vec<usize> = (0..adj.len()).collect();
        let md = Symbolic::new(&adj, &one, &minimum_degree(&adj, &one), Relax::NONE).cost(&one);
        let nat = Symbolic::new(&adj, &one, &natural, Relax::NONE).cost(&one);
        assert!(md.0 * 3 < nat.0 && md.1 * 4.0 < nat.1, "{md:?} vs {nat:?}");
    }

    #[test]
    fn supernodes_hold_every_column_structure() {
        // Each column's structure (by brute force, in the final order) lies inside its supernode's
        // columns after it and the supernode's rows; with no merging it is exactly that.
        for relax in [
            Relax::NONE,
            Relax {
                small: 12,
                fraction: 0.2,
            },
        ] {
            let mut adj = grid(9, 7);
            // A vertex joined to many others (a rigid floor's master joint) and an isolated one.
            let hub = adj.len();
            adj.push((0..hub).step_by(3).collect());
            for v in (0..hub).step_by(3) {
                adj[v].push(hub);
            }
            adj.push(Vec::new());
            let w: Vec<usize> = (0..adj.len()).map(|i| 1 + i % 6).collect();
            let order = minimum_degree(&adj, &w);
            let sym = Symbolic::new(&adj, &w, &order, relax);
            let truth = brute_structure(&adj, &sym.order);
            let n = adj.len();
            assert_eq!(*sym.start.last().unwrap(), n);
            for s in 0..sym.rows.len() {
                let (a, b) = (sym.start[s], sym.start[s + 1]);
                for k in a..b {
                    let mut claimed: Vec<usize> = (k + 1..b).collect();
                    claimed.extend(&sym.rows[s]);
                    assert!(truth[k].iter().all(|i| claimed.contains(i)), "column {k}");
                    if relax.small == 0 {
                        assert_eq!(truth[k], claimed, "column {k}");
                    }
                }
                // The parent supernode holds the first row.
                if let Some(&r) = sym.rows[s].first() {
                    let p = sym.parent[s].expect("a parent");
                    assert!(sym.start[p] <= r && r < sym.start[p + 1]);
                }
            }
        }
    }
}
