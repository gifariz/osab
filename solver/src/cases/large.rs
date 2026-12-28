//! Nonlinear static cases with large displacements (`"geometry": "large"`): corotational frames
//! whose axes turn with their chords, with consistent P-Delta over their original length, solved
//! via symmetric-factor + right-preconditioned GMRES inner solves.

use crate::axes;
use crate::cases::first_order::FirstOrder;
use crate::cases::nonlinear_static::{by_steps, Solved, Static};
use crate::cases::pdelta::geometric::mean_axial;
use crate::dof::NDF;
use crate::elements::turned::{self, FrameState};
use crate::elements::{self, frame, FrameGeometric, LocalLoad, Props};
use crate::geometry::turns::{diff_norm, mat_vec, mul, turn, Mat3, ONE};
use crate::loads::frames::resolve;
use crate::loads::rhs::at_joints;
use crate::loads::{case_loads, LoadContext, Loaded};
use crate::model::{
    coords, ComboType, FrameKind, FrameLoad, LinkKind, LoadCase, LoadDir, NonlinearCase, DOF_NAMES,
};
use crate::nonlinear::Factors;
use crate::numerics::inner;
use crate::recovery::Recover;
use crate::results::{CaseResults, Saved, Step};
use crate::rigid::Ties;
use crate::sparse::Factor;
use crate::structure::blocks::Block;
use crate::structure::fibers::FiberLoads;
use crate::structure::frame_el::Elem;
use crate::structure::laws::ComponentState;
use crate::structure::shell_el::ShellEl;
use crate::structure::simplified_slab_el::SimplifiedSlabEl;
use crate::structure::simplified_wall_el::SimplifiedWallEl;
use crate::structure::Structure;
use crate::Error;

/// Inner GMRES solve statistics for the run log.
#[derive(Debug, Default, Clone, Copy)]
pub(crate) struct InnerStats {
    pub(crate) calls: usize,
    pub(crate) total_steps: usize,
    pub(crate) max_steps: usize,
}

/// Corotational state for a nonlinear static case with `"geometry": "large"`, held by [`Static`].
pub(crate) struct LargeState<'a> {
    /// First-order frames with `pd = 0` and `FrameGeometric::Consistent` always.
    base_frames: Vec<Elem>,
    /// True for a truss member or a frame hinged in both bending planes at both ends.
    no_roll: Vec<bool>,
    /// Initial chord vector `end_j0 - end_i0` per frame.
    d0: Vec<[f64; 3]>,
    /// Precomputed `k(pd = 1) - k(pd = 0)` for frames without releases.
    k_pd1_minus_0: Vec<Option<[[f64; 12]; 12]>>,
    /// Precomputed `dN / d(stretch)` per frame (0 when axially released).
    dn_dstretch: Vec<f64>,
    /// Member loads (including self-weight) per frame.
    member_loads: Vec<Vec<FrameLoad>>,
    /// Whether each frame has any global-direction (`X`/`Y`/`Z`) member loads.
    has_fixed_dir_loads: Vec<bool>,
    /// Start fixed-end forces in global axes at the joints (at level 1), per frame.
    start_fef_global: Vec<[f64; 12]>,
    /// First-order area elements (keep P-Delta geometric stiffness).
    shells: &'a [ShellEl],
    simplified_walls: &'a [SimplifiedWallEl],
    simplified_slabs: &'a [SimplifiedSlabEl],

    /// Committed joint rotations (`u_rot`) and rotation matrices (`R`) per joint.
    committed_u_rot: Vec<[f64; 3]>,
    committed_r: Vec<Mat3>,

    /// Trial joint rotations and rotation matrices per joint (reused across trials).
    trial_u_rot: Vec<[f64; 3]>,
    trial_r: Vec<Mat3>,

    /// Per-frame trial kinematics and forces (reused across trials).
    frame_states: Vec<FrameState>,
    frame_n: Vec<f64>,
    frame_f_local: Vec<[f64; 12]>,
    frame_f_turn_local: Vec<[f64; 12]>,
    frame_arms_now: Vec<Option<[[f64; 3]; 2]>>,
    frame_forces_global: Vec<[f64; 12]>,
    /// The turned loads of the level on the members with releases (for their tangent).
    released_loads: Vec<Vec<LocalLoad>>,
    scratch_local_loads: Vec<LocalLoad>,
    scratch_fixed_loads: Vec<LocalLoad>,

    /// Base blocks for `Static::base()`: `0..n_frames` = symmetric frame tangents (rebuilt only in
    /// `build_tangent`), `n_frames..` = area geometric blocks (rebuilt in `evaluate`).
    geo_blocks: Vec<Block>,
    /// Per-frame `D = exact - sym` at the joints, belonging to the currently active factor.
    factor_d: Vec<[[f64; 12]; 12]>,
    /// Inner GMRES solve counts.
    inner_stats: InnerStats,
}

fn is_fixed_dir(ml: &FrameLoad) -> bool {
    let dir = match ml {
        FrameLoad::Uniform { dir, .. }
        | FrameLoad::Trapezoidal { dir, .. }
        | FrameLoad::Point { dir, .. } => *dir,
    };
    matches!(dir, LoadDir::X | LoadDir::Y | LoadDir::Z)
}

fn scale_local_load(ld: LocalLoad, level: f64) -> LocalLoad {
    match ld {
        LocalLoad::Point { dir, p, at } => LocalLoad::Point {
            dir,
            p: level * p,
            at,
        },
        LocalLoad::Distributed {
            dir,
            w1,
            w2,
            from,
            to,
        } => LocalLoad::Distributed {
            dir,
            w1: level * w1,
            w2: level * w2,
            from,
            to,
        },
    }
}

fn fef_for(el: &Elem, loads: &[LocalLoad]) -> [f64; 12] {
    if loads.is_empty() {
        [0.0; 12]
    } else if frame::hinged_inside(&el.props, &el.rel) {
        frame::hinged_fixed_end_forces(&el.props, &el.rel, loads)
    } else {
        frame::fixed_end_forces(&el.props, loads)
    }
}

fn local_k_condensed(el: &Elem) -> [[f64; 12]; 12] {
    if frame::hinged_inside(&el.props, &el.rel) {
        frame::hinged_stiffness(&el.props, &el.rel)
    } else if el.rel.contains(&true) {
        frame::condense(&el.k_full, &[0.0; 12], &el.rel).0
    } else {
        el.k_full
    }
}

impl<'a> LargeState<'a> {
    pub(crate) fn new(
        structure: &'a Structure<'a>,
        first_order: Option<&'a FirstOrder>,
        elems: &[Elem],
        case: &LoadCase,
        loaded: &Loaded,
    ) -> LargeState<'a> {
        let model = structure.model;
        let src_frames = first_order.map_or(structure.frames.as_slice(), |f| f.frames.as_slice());
        let shells = first_order.map_or(structure.shells.as_slice(), |f| f.shells.as_slice());
        let simplified_walls = first_order.map_or(structure.simplified_walls.as_slice(), |f| {
            f.simplified_walls.as_slice()
        });
        let simplified_slabs = first_order.map_or(structure.simplified_slabs.as_slice(), |f| {
            f.simplified_slabs.as_slice()
        });

        let n_nodes = model.nodes.len();
        let n_frames = src_frames.len();
        let n_areas = shells.len() + simplified_walls.len() + simplified_slabs.len();

        let case_sw = model.with_self_weight(case);
        let mut member_loads: Vec<Vec<FrameLoad>> = vec![Vec::new(); n_frames];
        for ml in &case_sw.frame_loads {
            let ei = structure.element_index[ml.frame()];
            member_loads[ei].push(ml.clone());
        }
        let has_fixed_dir_loads: Vec<bool> = member_loads
            .iter()
            .map(|ls| ls.iter().any(is_fixed_dir))
            .collect();

        let mut base_frames = Vec::with_capacity(n_frames);
        let mut no_roll = Vec::with_capacity(n_frames);
        let mut d0 = Vec::with_capacity(n_frames);
        let mut k_pd1_minus_0 = Vec::with_capacity(n_frames);
        let mut dn_dstretch = Vec::with_capacity(n_frames);
        let mut start_fef_global = Vec::with_capacity(n_frames);

        for (i, src) in src_frames.iter().enumerate() {
            let mut el = src.clone();
            el.props.pd = 0.0;
            el.props.geometric_stiffness = FrameGeometric::Consistent;
            el.stiffen();

            let nr = el.props.kind == FrameKind::Truss
                || (el.rel[4] && el.rel[5] && el.rel[10] && el.rel[11]);
            no_roll.push(nr);

            let xi = el.start;
            let xj = match el.arms {
                Some([_, aj]) => axes::add(coords(&model.nodes[el.nodes[1]]), aj),
                None => coords(&model.nodes[el.nodes[1]]),
            };
            d0.push(axes::sub(xj, xi));

            let dk = if !el.rel.contains(&true) {
                let k1 = elements::local_stiffness(&Props {
                    pd: 1.0,
                    ..el.props.clone()
                });
                let diff =
                    std::array::from_fn(|r| std::array::from_fn(|c| k1[r][c] - el.k_full[r][c]));
                Some(diff)
            } else {
                None
            };
            k_pd1_minus_0.push(dk);

            let dn = if el.rel[0] || el.rel[6] {
                0.0
            } else {
                let col6 = std::array::from_fn(|r| el.k_full[r][6]);
                mean_axial(&col6, &[], el.props.l)
            };
            dn_dstretch.push(dn);

            // Just what the right-hand side took off for this member (`elems` made it).
            start_fef_global.push(if member_loads[i].is_empty() {
                [0.0; 12]
            } else {
                at_joints(&elems[i], &loaded.fixed[i])
            });
            base_frames.push(el);
        }

        let dummy_state = FrameState {
            axes: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            length: 1.0,
            stretch: 0.0,
            t_i: [0.0; 3],
            t_j: [0.0; 3],
            no_roll: false,
        };
        let geo_blocks = vec![
            Block {
                nodes: Vec::new(),
                k: Vec::new(),
            };
            n_frames + n_areas
        ];

        LargeState {
            base_frames,
            no_roll,
            d0,
            k_pd1_minus_0,
            dn_dstretch,
            member_loads,
            has_fixed_dir_loads,
            start_fef_global,
            shells,
            simplified_walls,
            simplified_slabs,
            committed_u_rot: vec![[0.0; 3]; n_nodes],
            committed_r: vec![ONE; n_nodes],
            trial_u_rot: vec![[0.0; 3]; n_nodes],
            trial_r: vec![ONE; n_nodes],
            frame_states: vec![dummy_state; n_frames],
            frame_n: vec![0.0; n_frames],
            frame_f_local: vec![[0.0; 12]; n_frames],
            frame_f_turn_local: vec![[0.0; 12]; n_frames],
            frame_arms_now: vec![None; n_frames],
            frame_forces_global: vec![[0.0; 12]; n_frames],
            released_loads: vec![Vec::new(); n_frames],
            scratch_local_loads: Vec::new(),
            scratch_fixed_loads: Vec::new(),
            geo_blocks,
            factor_d: vec![[[0.0; 12]; 12]; n_frames],
            inner_stats: InnerStats::default(),
        }
    }

    pub(crate) fn frame_count(&self) -> usize {
        self.base_frames.len()
    }

    pub(crate) fn blocks(&self) -> &[Block] {
        &self.geo_blocks
    }

    pub(crate) fn committed_rotations(&self) -> &[Mat3] {
        &self.committed_r
    }

    pub(crate) fn inner_stats(&self) -> InnerStats {
        self.inner_stats
    }

    /// Commits the last trial's joint rotations and rotation matrices.
    pub(crate) fn commit(&mut self) {
        self.committed_u_rot.copy_from_slice(&self.trial_u_rot);
        self.committed_r.copy_from_slice(&self.trial_r);
    }

    /// Evaluates all turned frames and area geometric blocks at joint displacements `u` and `level`.
    pub(crate) fn evaluate(&mut self, ties: &Ties, u: &[f64], level: f64) {
        let n_nodes = self.committed_r.len();
        for n in 0..n_nodes {
            let o = n * NDF;
            let ur = [u[o + 3], u[o + 4], u[o + 5]];
            let dr = [
                ur[0] - self.committed_u_rot[n][0],
                ur[1] - self.committed_u_rot[n][1],
                ur[2] - self.committed_u_rot[n][2],
            ];
            self.trial_u_rot[n] = ur;
            self.trial_r[n] = mul(&turn(dr), &self.committed_r[n]);
        }

        let n_frames = self.base_frames.len();
        for i in 0..n_frames {
            let base = &self.base_frames[i];
            let [ni, nj] = base.nodes;
            let ri = self.trial_r[ni];
            let rj = self.trial_r[nj];
            let ui = [u[ni * NDF], u[ni * NDF + 1], u[ni * NDF + 2]];
            let uj = [u[nj * NDF], u[nj * NDF + 1], u[nj * NDF + 2]];

            let (arms_now, du) = match base.arms {
                Some([ai, aj]) => {
                    let ai_now = mat_vec(&ri, ai);
                    let aj_now = mat_vec(&rj, aj);
                    let du = [
                        (uj[0] + aj_now[0] - aj[0]) - (ui[0] + ai_now[0] - ai[0]),
                        (uj[1] + aj_now[1] - aj[1]) - (ui[1] + ai_now[1] - ai[1]),
                        (uj[2] + aj_now[2] - aj[2]) - (ui[2] + ai_now[2] - ai[2]),
                    ];
                    (Some([ai_now, aj_now]), du)
                }
                None => (None, axes::sub(uj, ui)),
            };

            let st = turned::state(
                self.d0[i],
                &base.axes,
                base.props.l,
                du,
                &ri,
                &rj,
                self.no_roll[i],
            );
            let geo_now = turned::turn_axes(&base.axes, &st.axes, &base.geo);

            self.scratch_local_loads.clear();
            self.scratch_fixed_loads.clear();
            let has_loads = !self.member_loads[i].is_empty() && level != 0.0;
            if has_loads {
                let s = base.load_scale();
                let l = base.props.l;
                for ml in &self.member_loads[i] {
                    let (_, locs) = resolve(ml, &geo_now, &st.axes, l, s);
                    let fixed_dir = is_fixed_dir(ml);
                    for ld in locs {
                        let scaled = scale_local_load(ld, level);
                        if fixed_dir {
                            self.scratch_fixed_loads.push(scaled);
                        }
                        self.scratch_local_loads.push(scaled);
                    }
                }
            }

            if base.rel.contains(&true) {
                self.released_loads[i].clone_from(&self.scratch_local_loads);
            }

            let ug_deform = turned::deform_joint_u(&st, arms_now.as_ref());

            // Step 1: N = mean_axial of the element with pd = 0 at v.
            let mut el = base.clone();
            el.axes = st.axes;
            el.geo = geo_now;
            el.arms = arms_now;
            let fef_pd0 = fef_for(&el, &self.scratch_local_loads);
            let (end_pd0, _, _) = el.end_forces_at(ug_deform, &fef_pd0, &self.scratch_local_loads);
            let n_axial = mean_axial(&end_pd0, &self.scratch_local_loads, base.props.l);

            // Step 2: f = k(pd = N) v + FEFs in turned axes.
            let end_total = if n_axial == 0.0 {
                end_pd0
            } else {
                el.props.pd = n_axial;
                if let Some(dk) = &self.k_pd1_minus_0[i] {
                    for r in 0..12 {
                        for c in 0..12 {
                            el.k_full[r][c] = base.k_full[r][c] + n_axial * dk[r][c];
                        }
                    }
                } else {
                    el.k_full = elements::local_stiffness(&el.props);
                }
                let fef_total = if !self.scratch_local_loads.is_empty()
                    && frame::hinged_inside(&el.props, &el.rel)
                {
                    fef_for(&el, &self.scratch_local_loads)
                } else {
                    fef_pd0
                };
                el.end_forces_at(ug_deform, &fef_total, &self.scratch_local_loads)
                    .0
            };

            let f_turn = if self.has_fixed_dir_loads[i] && !self.scratch_fixed_loads.is_empty() {
                let fef_fixed = fef_for(&el, &self.scratch_fixed_loads);
                std::array::from_fn(|a| end_total[a] - fef_fixed[a])
            } else {
                end_total
            };

            let mut fg = axes::vec12_to_global(&st.axes, &end_total);
            if let Some(arms) = &arms_now {
                crate::arms::to_joints(&mut fg, arms);
            }
            if !self.member_loads[i].is_empty() {
                for a in 0..12 {
                    fg[a] -= level * self.start_fef_global[i][a];
                }
            }

            self.frame_states[i] = st;
            self.frame_n[i] = n_axial;
            self.frame_f_local[i] = end_total;
            self.frame_f_turn_local[i] = f_turn;
            self.frame_arms_now[i] = arms_now;
            self.frame_forces_global[i] = fg;
        }

        // Area elements keep P-Delta geometric stiffness at u.
        let n_areas = self.shells.len() + self.simplified_walls.len() + self.simplified_slabs.len();
        if n_areas > 0 {
            let fibers = crate::structure::fibers::FiberLoads::default();
            let area_blocks = crate::cases::pdelta::geometric_blocks(
                &[],
                self.shells,
                self.simplified_walls,
                self.simplified_slabs,
                ties,
                u,
                &[],
                &[],
                &fibers,
                &mut [],
            );
            for (k, blk) in area_blocks.into_iter().enumerate() {
                self.geo_blocks[n_frames + k] = blk;
            }
        }
    }

    /// Adds all frames' global joint forces (carried by `ties`) into `ku`.
    pub(crate) fn add_frame_forces(&self, ties: &Ties, ku: &mut [f64]) {
        for (i, base) in self.base_frames.iter().enumerate() {
            let fg = &self.frame_forces_global[i];
            for (end, &node) in base.nodes.iter().enumerate() {
                let slice = &fg[end * NDF..(end + 1) * NDF];
                for (carrier, f) in ties.carried(node, slice) {
                    let o = carrier * NDF;
                    for d in 0..NDF {
                        ku[o + d] += f[d];
                    }
                }
            }
        }
    }

    /// Builds each frame's symmetric tangent block (for `Static::base()`) and one-sided part
    /// `D = exact - sym` (for the active factor's inner solves). Called ONLY when a tangent is
    /// requested, never during `evaluate`.
    pub(crate) fn build_tangent(&mut self, ties: &Ties) {
        let n_frames = self.base_frames.len();
        for i in 0..n_frames {
            let base = &self.base_frames[i];
            let st = &self.frame_states[i];
            let n_axial = self.frame_n[i];

            let mut el = base.clone();
            el.props.pd = n_axial;
            if let Some(dk) = &self.k_pd1_minus_0[i] {
                for r in 0..12 {
                    for c in 0..12 {
                        el.k_full[r][c] = base.k_full[r][c] + n_axial * dk[r][c];
                    }
                }
            } else if n_axial != 0.0 {
                el.k_full = elements::local_stiffness(&el.props);
            }
            let k_cond = local_k_condensed(&el);

            let dk_dn_v = match &self.k_pd1_minus_0[i] {
                Some(dk) => {
                    let v = turned::local_v(st);
                    Some(std::array::from_fn(|r| {
                        (0..12).map(|c| dk[r][c] * v[c]).sum()
                    }))
                }
                None if self.dn_dstretch[i] != 0.0 => Some(self.released_by_axial(i)),
                None => None,
            };

            let (exact, sym) = turned::tangent(
                st,
                &k_cond,
                &self.frame_f_turn_local[i],
                &self.frame_f_local[i],
                dk_dn_v,
                self.dn_dstretch[i],
                self.frame_arms_now[i].as_ref(),
            );

            let mut d_mat = [[0.0; 12]; 12];
            for r in 0..12 {
                for c in 0..12 {
                    d_mat[r][c] = exact[r][c] - sym[r][c];
                }
            }
            self.factor_d[i] = d_mat;

            let sym_flat: Vec<f64> = sym.iter().flatten().copied().collect();
            self.geo_blocks[i] = Block::carried(&base.nodes, sym_flat, ties);
        }
    }

    /// How the end forces of a member with releases change with its axial force: its released ends and its hinges
    /// at end offsets move with it, so it is taken from the forces at a little more and a little less. Without it
    /// a stiff member needs many small steps.
    fn released_by_axial(&self, i: usize) -> [f64; 12] {
        let st = &self.frame_states[i];
        let loads = &self.released_loads[i];
        let mut el = self.base_frames[i].clone();
        el.axes = st.axes;
        el.arms = self.frame_arms_now[i];
        let u = turned::deform_joint_u(st, el.arms.as_ref());
        let p = &el.props;
        let step = 1e-4 * p.e * p.i22.min(p.i33) / (p.l * p.l);
        if step <= 0.0 {
            return [0.0; 12];
        }
        let mut at = |axial: f64| {
            el.props.pd = axial;
            el.k_full = elements::local_stiffness(&el.props);
            let fef = fef_for(&el, loads);
            el.end_forces_at(u, &fef, loads).0
        };
        let more = at(self.frame_n[i] + step);
        let less = at(self.frame_n[i] - step);
        std::array::from_fn(|a| (more[a] - less[a]) / (2.0 * step))
    }

    /// Applies the active factor's one-sided tangent part `D` to equation vector `z`, writing into `out`.
    pub(crate) fn apply_d(&self, structure: &Structure, z: &[f64], out: &mut [f64]) {
        out.fill(0.0);
        let mut u = vec![0.0f64; structure.model.nodes.len() * NDF];
        for (kk, e) in structure.map.eq.iter().enumerate() {
            if let Some(e) = e {
                u[kk] = z[*e];
            }
        }
        structure.ties.place(&mut u);
        structure.followers.place(&mut u);

        for (i, base) in self.base_frames.iter().enumerate() {
            let d_mat = &self.factor_d[i];
            let [ni, nj] = base.nodes;
            let mut z12 = [0.0; 12];
            for d in 0..6 {
                z12[d] = u[ni * NDF + d];
                z12[6 + d] = u[nj * NDF + d];
            }
            let mut f12 = [0.0; 12];
            for r in 0..12 {
                f12[r] = (0..12).map(|c| d_mat[r][c] * z12[c]).sum();
            }
            for (end, &node) in base.nodes.iter().enumerate() {
                let slice = &f12[end * NDF..(end + 1) * NDF];
                for (carrier, f) in structure.ties.carried(node, slice) {
                    let o = carrier * NDF;
                    for d in 0..NDF {
                        if let Some(eq) = structure.map.eq[o + d] {
                            out[eq] += f[d];
                        }
                    }
                }
            }
        }
    }

    /// Solves `(S + D) x = v` in place using the factorized symmetric part `factors` and `factor_d`.
    pub(crate) fn solve_eq(&mut self, structure: &Structure, factors: &Factors, v: &mut [f64]) {
        let (x, steps) = inner::solve(
            v,
            |q| factors.solve(q),
            |z, out| self.apply_d(structure, z, out),
        );
        v.copy_from_slice(&x);
        self.inner_stats.calls += 1;
        self.inner_stats.total_steps += steps;
        if steps > self.inner_stats.max_steps {
            self.inner_stats.max_steps = steps;
        }
    }
}

fn plural(n: usize, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

/// Emits the large-displacement case notes (element kinds, 3D rotation sum, auto-restrained
/// translations) and inner-solve statistics to the run log.
pub(crate) fn add_notes(
    structure: &Structure,
    case: &LoadCase,
    u_end: &[f64],
    r_end: &[Mat3],
    inner_stats: InnerStats,
    notes: &mut Vec<String>,
) {
    let model = structure.model;
    let n_frames = structure.frames.len();
    let n_areas = model.areas.len();
    let n_links = model
        .links
        .iter()
        .filter(|l| l.kind != LinkKind::Rigid)
        .count();
    let n_rigid_links = model
        .links
        .iter()
        .filter(|l| l.kind == LinkKind::Rigid)
        .count();
    let n_rigid_diaph = model.diaphragms.iter().filter(|d| !d.semi_rigid).count();

    let mut tail = Vec::new();
    if n_areas > 0 {
        let verb = if n_areas == 1 { "keeps" } else { "keep" };
        tail.push(format!(
            "{} {verb} P-Delta",
            plural(n_areas, "area", "areas")
        ));
    }
    let mut small = Vec::new();
    if n_links > 0 {
        small.push(plural(n_links, "link", "links"));
    }
    if n_rigid_diaph > 0 {
        small.push(plural(n_rigid_diaph, "rigid diaphragm", "rigid diaphragms"));
    }
    if n_rigid_links > 0 {
        small.push(plural(n_rigid_links, "rigid link", "rigid links"));
    }
    if !small.is_empty() {
        let joined = if small.len() == 1 {
            small[0].clone()
        } else {
            let last = small.pop().unwrap();
            format!("{} and {last}", small.join(", "))
        };
        let verb = if small.len() == 1 && n_links + n_rigid_diaph + n_rigid_links == 1 {
            "keeps"
        } else {
            "keep"
        };
        tail.push(format!("{joined} {verb} small displacements"));
    }
    let summary = if tail.is_empty() {
        format!(
            "load case {}: large displacements act in {}",
            case.id,
            plural(n_frames, "frame", "frames")
        )
    } else {
        format!(
            "load case {}: large displacements act in {}; {}",
            case.id,
            plural(n_frames, "frame", "frames"),
            tail.join(", ")
        )
    };
    notes.push(summary);

    // 3D rotation-sum note: when any joint's matrix differs from turn(u_rot) by > 1e-6.
    let multi_axis = r_end.iter().enumerate().any(|(n, r)| {
        let ur = [u_end[n * NDF + 3], u_end[n * NDF + 4], u_end[n * NDF + 5]];
        diff_norm(r, &turn(ur)) > 1e-6
    });
    if multi_axis {
        notes.push(format!(
            "load case {}: joints turn about more than one axis: their rotations are the sums of \
             the steps' turns and depend a little on the number of steps",
            case.id
        ));
    }

    // Auto-restrained joint translations note.
    let held: Vec<String> = structure
        .restraints
        .auto_restrained
        .iter()
        .enumerate()
        .filter(|&(kk, &h)| h && kk % NDF < 3)
        .map(|(kk, _)| {
            format!(
                "joint {} {}",
                model.nodes[kk / NDF].id,
                DOF_NAMES[kk % NDF].to_ascii_uppercase()
            )
        })
        .collect();
    if !held.is_empty() {
        let shown: Vec<&str> = held.iter().take(6).map(String::as_str).collect();
        let more = held.len().saturating_sub(6);
        let tail = if more > 0 {
            format!(", and {more} more")
        } else {
            String::new()
        };
        let verb = if held.len() == 1 { "stays" } else { "stay" };
        notes.push(format!(
            "load case {}: {} that nothing held at the start {verb} held ({}{tail})",
            case.id,
            plural(held.len(), "joint translation", "joint translations"),
            shown.join(", ")
        ));
    }

    if inner_stats.calls > 0 {
        let mean = inner_stats.total_steps as f64 / inner_stats.calls as f64;
        structure.log.progress(|| {
            format!(
                "case {}: inner solves {}, steps mean {:.2}, max {}",
                case.id, inner_stats.calls, mean, inner_stats.max_steps
            )
        });
    }
}

/// Solves a nonlinear static case with `"geometry": "large"` step by step, returning the solved
/// path, the final committed joint rotation matrices, and the inner-solve statistics.
#[allow(clippy::too_many_arguments)]
pub(crate) fn solve_large(
    structure: &Structure,
    blocks: &[Block],
    first_order: Option<&FirstOrder>,
    mended: &[usize],
    elems: &[Elem],
    case: &LoadCase,
    nl: &NonlinearCase,
    loaded: &Loaded,
    rhs: &[f64],
    base_factor: &Factor,
    notes: &mut Vec<String>,
) -> (Solved, Vec<Mat3>, InnerStats) {
    let own = first_order.map(|f| f.blocks.as_slice());
    let large = LargeState::new(structure, first_order, elems, case, loaded);
    let mut response = Static::new(
        structure,
        blocks,
        own,
        None,
        rhs,
        None,
        structure.resources,
        mended,
    )
    .with_large(large)
    .with_tolerance(nl.tolerance);
    let mend = structure.model.on_instability == crate::model::OnInstability::Continue;
    let mut factors = Factors::new(base_factor, mend).with_base_mended(mended.to_vec());
    let solved = by_steps(
        structure,
        &mut response,
        &mut factors,
        nl,
        None,
        &case.id,
        rhs,
        notes,
    );
    let r_end = response.large_rotations();
    let inner_stats = response.large_inner_stats();
    add_notes(structure, case, &solved.u, &r_end, inner_stats, notes);
    (solved, r_end, inner_stats)
}

/// Output of running a nonlinear static case with `"geometry": "large"`.
pub(crate) enum LargeRun {
    Single(Box<CaseResults>),
    Steps {
        max: Box<CaseResults>,
        min: Box<CaseResults>,
        steps: Vec<CaseResults>,
    },
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn turned_elements(
    structure: &Structure,
    first_order: Option<&FirstOrder>,
    cx: &LoadContext,
    case: &LoadCase,
    combination: Option<ComboType>,
    u: &[f64],
    rotations: &[Mat3],
    level: f64,
) -> Result<
    (
        Vec<Elem>,
        Vec<FrameState>,
        Vec<ShellEl>,
        Vec<SimplifiedWallEl>,
        Vec<SimplifiedSlabEl>,
        Loaded,
    ),
    Error,
> {
    let model = structure.model;
    let src_frames = first_order.map_or(structure.frames.as_slice(), |f| f.frames.as_slice());
    let base_shells = first_order.map_or(structure.shells.as_slice(), |f| f.shells.as_slice());
    let base_walls = first_order.map_or(structure.simplified_walls.as_slice(), |f| {
        f.simplified_walls.as_slice()
    });
    let base_slabs = first_order.map_or(structure.simplified_slabs.as_slice(), |f| {
        f.simplified_slabs.as_slice()
    });

    let mut turned_frames = Vec::with_capacity(src_frames.len());
    let mut frame_states = Vec::with_capacity(src_frames.len());
    for base in src_frames {
        let [ni, nj] = base.nodes;
        let ri = rotations[ni];
        let rj = rotations[nj];
        let ui = [u[ni * NDF], u[ni * NDF + 1], u[ni * NDF + 2]];
        let uj = [u[nj * NDF], u[nj * NDF + 1], u[nj * NDF + 2]];
        let pi = coords(&model.nodes[ni]);
        let pj = coords(&model.nodes[nj]);
        let (arms_now, end_i_now, d0, du) = match base.arms {
            Some([ai, aj]) => {
                let ai_now = mat_vec(&ri, ai);
                let aj_now = mat_vec(&rj, aj);
                let end_i_now = axes::add(axes::add(pi, ui), ai_now);
                let d0 = axes::sub(axes::add(pj, aj), base.start);
                let du = [
                    (uj[0] + aj_now[0] - aj[0]) - (ui[0] + ai_now[0] - ai[0]),
                    (uj[1] + aj_now[1] - aj[1]) - (ui[1] + ai_now[1] - ai[1]),
                    (uj[2] + aj_now[2] - aj[2]) - (ui[2] + ai_now[2] - ai[2]),
                ];
                (Some([ai_now, aj_now]), end_i_now, d0, du)
            }
            None => (
                None,
                axes::add(pi, ui),
                axes::sub(pj, base.start),
                axes::sub(uj, ui),
            ),
        };
        let nr = base.props.kind == FrameKind::Truss
            || (base.rel[4] && base.rel[5] && base.rel[10] && base.rel[11]);
        let st = turned::state(d0, &base.axes, base.props.l, du, &ri, &rj, nr);
        let geo_now = turned::turn_axes(&base.axes, &st.axes, &base.geo);
        let mut el = base.clone();
        el.props.pd = 0.0;
        el.props.geometric_stiffness = FrameGeometric::Consistent;
        el.axes = st.axes;
        el.geo = geo_now;
        el.arms = arms_now;
        el.start = end_i_now;
        el.stiffen();
        turned_frames.push(el);
        frame_states.push(st);
    }

    let turned_cx = LoadContext {
        elems: &turned_frames,
        ..*cx
    };
    let (mut loaded, _) = case_loads(
        &turned_cx,
        &case.scaled(level),
        combination,
        &mut Vec::new(),
    )?;

    for (i, (el, st)) in turned_frames.iter_mut().zip(&frame_states).enumerate() {
        let ug_deform = turned::deform_joint_u(st, el.arms.as_ref());
        let (end_pd0, _, _) = el.end_forces_at(ug_deform, &loaded.fixed[i], &loaded.elem_loads[i]);
        let n_axial = mean_axial(&end_pd0, &loaded.elem_loads[i], el.props.l);
        if n_axial != 0.0 {
            el.props.pd = n_axial;
            el.stiffen();
            if !loaded.elem_loads[i].is_empty() && frame::hinged_inside(&el.props, &el.rel) {
                loaded.fixed[i] =
                    frame::hinged_fixed_end_forces(&el.props, &el.rel, &loaded.elem_loads[i]);
            }
        }
    }

    let (turned_shells, turned_walls, turned_slabs) =
        if !base_shells.is_empty() || !base_walls.is_empty() || !base_slabs.is_empty() {
            let (_, shells, walls, slabs) = crate::cases::pdelta::with_geometry(
                &FiberLoads::default(),
                &[],
                base_shells,
                base_walls,
                base_slabs,
                u,
                &[],
                &[],
            );
            (shells, walls, slabs)
        } else {
            (Vec::new(), Vec::new(), Vec::new())
        };

    Ok((
        turned_frames,
        frame_states,
        turned_shells,
        turned_walls,
        turned_slabs,
        loaded,
    ))
}

#[allow(clippy::too_many_arguments)]
fn recover_state(
    structure: &Structure,
    first_order: Option<&FirstOrder>,
    cx: &LoadContext,
    recover: &Recover,
    case: &LoadCase,
    combination: Option<ComboType>,
    u: &[f64],
    rotations: &[Mat3],
    level: f64,
    components: &[Option<ComponentState>],
    free: &[f64],
    eq_limit: Option<f64>,
) -> Result<CaseResults, Error> {
    let (turned_frames, frame_states, turned_shells, turned_walls, turned_slabs, l) =
        turned_elements(
            structure,
            first_order,
            cx,
            case,
            combination,
            u,
            rotations,
            level,
        )?;
    let with_el = recover.with_elements(
        &turned_frames,
        &turned_shells,
        &turned_walls,
        &turned_slabs,
        true,
    );
    let with_lg = with_el.with_large(&frame_states);
    let by = with_lg.every_kind();
    let with =
        (!components.is_empty() || !free.is_empty()).then(|| by.with_components(components, free));
    let mut res = with.as_ref().unwrap_or(&by).case(
        case.id.clone(),
        combination,
        u.to_vec(),
        l.nodal,
        l.fixed,
        l.elem_loads,
        l.shell_loads,
        l.applied_member,
        false,
        true,
    );
    if let Some(eq) = res.equilibrium.as_mut() {
        eq.limit = eq_limit;
    }
    Ok(res)
}

/// Solves a nonlinear static case with `"geometry": "large"` and recovers every kind of results
/// for its saved steps (or single end state).
#[allow(clippy::too_many_arguments)]
pub(crate) fn run_large(
    structure: &Structure,
    blocks: &[Block],
    first_order: Option<&FirstOrder>,
    mended: &[usize],
    cx: &LoadContext,
    recover: &Recover,
    case: &LoadCase,
    combination: Option<ComboType>,
    base_factor: &Factor,
    notes: &mut Vec<String>,
) -> Result<LargeRun, Error> {
    let nl = case
        .nonlinear
        .as_ref()
        .expect("large case has nonlinear settings");
    let (loaded0, rhs0) = case_loads(cx, case, combination, notes)?;
    let (mut solved, r_end, _stats) = solve_large(
        structure,
        blocks,
        first_order,
        mended,
        cx.elems,
        case,
        nl,
        &loaded0,
        &rhs0,
        base_factor,
        notes,
    );
    let tolerance = nl.tolerance;
    let eq_limit = crate::recovery::balance::reported_limit(tolerance);
    let free = solved.kept.as_ref().map_or(&[][..], |k| k.free.as_slice());

    if !solved.steps.is_empty() {
        let steps = std::mem::take(&mut solved.steps);
        let stopped = solved.stopped.take();
        let mut full = Vec::with_capacity(steps.len());
        let mut balance = Vec::with_capacity(steps.len());
        for (k, st) in steps.iter().enumerate() {
            let mut every = recover_state(
                structure,
                first_order,
                cx,
                recover,
                case,
                combination,
                &st.u,
                &st.rotations,
                st.level,
                &st.components,
                free,
                eq_limit,
            )?;
            balance.extend(every.equilibrium.as_ref().map(|e| {
                (
                    crate::recovery::balance::beyond_roundoff(
                        e.error_beyond_roundoff,
                        e.residual_beyond_roundoff,
                    ),
                    e.scale,
                )
            }));
            every.level = Some(st.level);
            every.step = Some(Step::Number(k));
            every.saved = Some(Saved::Step { snapshot: true });
            full.push(every);
        }
        if let Some(note) = crate::recovery::balance::steps_warning(&case.id.0, &balance, tolerance)
        {
            notes.push(note);
        }
        let end_level = steps.last().expect("the start is saved").level;
        let (mut max, mut min) = crate::results::combine::bounds_of(&full)?;
        for (c, step) in [(&mut max, Step::Max), (&mut min, Step::Min)] {
            c.step = Some(step);
            c.level = Some(end_level);
            c.saved = Some(Saved::Bounds { count: full.len() });
            c.stopped = stopped.clone();
        }
        Ok(LargeRun::Steps {
            max: Box::new(max),
            min: Box::new(min),
            steps: full,
        })
    } else {
        let mut res = recover_state(
            structure,
            first_order,
            cx,
            recover,
            case,
            combination,
            &solved.u,
            &r_end,
            solved.level,
            &solved.components,
            free,
            eq_limit,
        )?;
        res.level = Some(solved.level);
        res.stopped = solved.stopped;
        Ok(LargeRun::Single(Box::new(res)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::later::RunState;
    use crate::loads::{case_loads, LoadContext};
    use crate::model::Model;
    use crate::run::setup::Setup;
    use crate::timing::Clock;

    fn run_large_case(
        model: &Model,
        case_id: &str,
    ) -> (Solved, Vec<Mat3>, InnerStats, Vec<String>) {
        let (prepared, mut notes) = crate::prepare::prepare(model).unwrap();
        let mut clock = Clock::new();
        let mut setup =
            Setup::build(&prepared, &mut notes, &mut clock, &Default::default(), None).unwrap();
        let system = setup
            .stiffness
            .factorize(
                &mut setup.structure,
                &mut RunState::default(),
                &mut notes,
                &mut clock,
            )
            .unwrap();
        let structure = &setup.structure;
        let model = structure.model;
        let cx = LoadContext {
            model,
            elems: &structure.frames,
            shells: &structure.shells,
            simplified_walls: &structure.simplified_walls,
            simplified_slabs: &structure.simplified_slabs,
            node_index: &structure.node_index,
            element_index: &structure.element_index,
            area_index: &structure.area_index,
            inactive: setup.inactive,
            ties: &structure.ties,
            map: &structure.map,
            auto_restrained: &structure.restraints.auto_restrained,
            groups: &structure.groups,
            masses: &structure.masses,
            attached: &structure.attached,
            floor: &|g, p| structure.floors.at(model, &structure.groups, g, p),
            periods: &[],
            modes: None,
        };
        let case = model
            .load_cases
            .iter()
            .find(|c| c.id.0 == case_id)
            .expect("case");
        let nl = case.nonlinear.as_ref().expect("nonlinear");
        let (loaded, rhs) = case_loads(&cx, case, None, &mut notes).unwrap();
        let mended: Vec<usize> = system.mended().iter().map(|m| m.equation).collect();
        let (solved, r_end, stats) = solve_large(
            structure,
            &setup.stiffness.blocks,
            None,
            &mended,
            &structure.frames,
            case,
            nl,
            &loaded,
            &rhs,
            &system.factor,
            &mut notes,
        );
        (solved, r_end, stats, notes)
    }

    #[allow(clippy::too_many_arguments)]
    fn cantilever_model(
        n: usize,
        length: f64,
        vertical: bool,
        e: f64,
        a: f64,
        i_val: f64,
        j_val: f64,
        load_cases: serde_json::Value,
    ) -> Model {
        let mut nodes = Vec::new();
        let mut frames = Vec::new();
        for k in 0..=n {
            let s = length * (k as f64) / (n as f64);
            let (x, z) = if vertical { (0.0, s) } else { (s, 3.0) };
            nodes.push(serde_json::json!({"id": format!("j{k}"), "x": x, "y": 0.0, "z": z}));
            if k > 0 {
                frames.push(serde_json::json!({
                    "id": format!("f{}", k - 1),
                    "type": "frame",
                    "nodes": [format!("j{}", k - 1), format!("j{k}")],
                    "material": "elastic",
                    "section": "bar"
                }));
            }
        }
        let mut supports = vec![serde_json::json!({"node": "j0", "fix": "fixed"})];
        for k in 1..=n {
            supports.push(serde_json::json!({
                "node": format!("j{k}"),
                "fix": ["uy", "rx", "rz"]
            }));
        }
        let as_val = a * 5.0 / 6.0;
        Model::from_json(
            &serde_json::json!({
                "version": 5,
                "dimension": "3D",
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "elastic", "E": e, "nu": 0.25, "weight": 0.0}],
                "sections": [{
                    "id": "bar",
                    "A": a, "I22": i_val, "I33": i_val, "J": j_val,
                    "As2": as_val, "As3": as_val
                }],
                "nodes": nodes,
                "frames": frames,
                "supports": supports,
                "load_cases": load_cases
            })
            .to_string(),
        )
        .unwrap()
    }

    #[test]
    fn moment_full_circle_and_polygon() {
        let l = 3.0;
        let e = 2e8;
        let i_val = 0.02_f64.powi(4) / 12.0;
        let m_full = 2.0 * std::f64::consts::PI * e * i_val / l;
        let model = cantilever_model(
            16,
            l,
            false,
            e,
            0.0004,
            i_val,
            2.253333333333333e-08,
            serde_json::json!([{
                "id": "MOMENT",
                "node_loads": [{"node": "j16", "my": m_full}],
                "nonlinear": {
                    "geometry": "large",
                    "tolerance": 1e-9,
                    "save": {"min_steps": 80, "max_steps": 320}
                }
            }]),
        );
        let (solved, _, stats, _) = run_large_case(&model, "MOMENT");
        assert!(solved.stopped.is_none(), "{:?}", solved.stopped);
        assert!(stats.max_steps <= 10, "max inner steps {}", stats.max_steps);
        let tip = 16 * NDF;
        let ux = solved.u[tip];
        let uz = solved.u[tip + 2];
        let ry = solved.u[tip + 4];
        assert!((ry - 2.0 * std::f64::consts::PI).abs() < 1e-9, "ry={ry}");
        assert!((ux - (-3.0)).abs() < 1e-9, "ux={ux}");
        assert!(uz.abs() < 1e-9, "uz={uz}");
        // Exact 16-element polygon check at every saved step with a > 0.
        for step in &solved.steps {
            let a = step.u[tip + 4];
            if a.abs() < 1e-12 {
                continue;
            }
            let poly = (a / 32.0) / (a / 32.0).sin();
            let want_x = 3.0 * a.sin() / a * poly - 3.0;
            let want_z = -3.0 * (1.0 - a.cos()) / a * poly;
            assert!(
                (step.u[tip] - want_x).abs() < 1e-8,
                "level {}: ux {} vs {}",
                step.level,
                step.u[tip],
                want_x
            );
            assert!(
                (step.u[tip + 2] - want_z).abs() < 1e-8,
                "level {}: uz {} vs {}",
                step.level,
                step.u[tip + 2],
                want_z
            );
        }
    }

    #[test]
    fn column_above_buckling_without_save_stays_on_stable_branch() {
        let l = 3.0;
        let e = 2e8;
        let i_val = 0.02_f64.powi(4) / 12.0;
        let p_cr = std::f64::consts::PI.powi(2) * e * i_val / (4.0 * l * l);
        let p = 1.25 * p_cr;
        let model = cantilever_model(
            24,
            l,
            true,
            e,
            0.0004,
            i_val,
            2.253333333333333e-08,
            serde_json::json!([{
                "id": "ABOVE",
                "node_loads": [{"node": "j24", "fx": 0.003 * p_cr, "fz": -p}],
                "nonlinear": {"geometry": "large", "tolerance": 1e-9}
            }]),
        );
        let (solved, _, stats, notes) = run_large_case(&model, "ABOVE");
        assert!(solved.stopped.is_none(), "{:?}", solved.stopped);
        assert!(stats.max_steps <= 10, "max inner steps {}", stats.max_steps);
        assert!(
            notes.iter().any(|n| n.contains("null step")),
            "expected null steps in notes: {notes:?}"
        );
    }

    #[test]
    fn snap_through_pushed_and_force11() {
        let model = Model::from_json(
            &serde_json::json!({
                "version": 5,
                "dimension": "3D",
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "elastic", "E": 2e8, "nu": 0.25, "weight": 0.0}],
                "sections": [{
                    "id": "bar",
                    "A": 0.0001, "I22": 8.333333333333335e-10, "I33": 8.333333333333335e-10,
                    "J": 1.408333333333333e-09, "As2": 8.333333333333333e-05, "As3": 8.333333333333333e-05
                }],
                "nodes": [
                    {"id": "j0", "x": -1.0, "y": 0.0, "z": 3.0},
                    {"id": "j1", "x": 0.0, "y": 0.0, "z": 3.1},
                    {"id": "j2", "x": 1.0, "y": 0.0, "z": 3.0}
                ],
                "supports": [
                    {"node": "j0", "fix": "fixed"},
                    {"node": "j1", "fix": ["ux", "uy", "rx", "ry", "rz"]},
                    {"node": "j2", "fix": "fixed"}
                ],
                "frames": [
                    {"id": "f0", "type": "frame", "nodes": ["j0", "j1"], "material": "elastic", "section": "bar",
                     "releases": {"i": ["M2", "M3"], "j": ["M2", "M3"]}},
                    {"id": "f1", "type": "frame", "nodes": ["j1", "j2"], "material": "elastic", "section": "bar",
                     "releases": {"i": ["M2", "M3"], "j": ["M2", "M3"]}}
                ],
                "load_cases": [
                    {
                        "id": "PUSHED",
                        "node_loads": [{"node": "j1", "fz": -1.0}],
                        "nonlinear": {
                            "geometry": "large",
                            "tolerance": 1e-10,
                            "control": {"type": "displacement", "joint": "j1", "dof": "UZ", "target": -0.2},
                            "save": {"min_steps": 100, "max_steps": 400}
                        }
                    },
                    {
                        "id": "FORCE11",
                        "node_loads": [{"node": "j1", "fz": -8.38391818919803}],
                        "nonlinear": {
                            "geometry": "large",
                            "tolerance": 1e-9,
                            "save": {"min_steps": 11, "max_steps": 44}
                        }
                    }
                ]
            })
            .to_string(),
        )
        .unwrap();

        let (pushed, _, _, _) = run_large_case(&model, "PUSHED");
        assert!(pushed.stopped.is_none(), "{:?}", pushed.stopped);
        for &(mon, want) in &[
            (-0.042, 7.621296545538),
            (-0.1, 0.0),
            (-0.158, -7.621296545538),
        ] {
            let step = pushed
                .steps
                .iter()
                .find(|s| (s.monitored - mon).abs() < 1e-8)
                .unwrap_or_else(|| panic!("missing monitored {mon}"));
            assert!(
                (step.level - want).abs() < 1e-9,
                "mon={mon}: got {} vs {want}",
                step.level
            );
        }

        let (force11, _, _, _) = run_large_case(&model, "FORCE11");
        let why = force11.stopped.as_deref().expect("FORCE11 must stop");
        assert!(
            force11.level >= 0.9080 && force11.level <= 0.9090911,
            "level={} why={why}",
            force11.level
        );
        let uz = force11.u[NDF + 2];
        assert!(uz >= -0.0424, "uz={uz} jumped past peak!");
        assert!(
            why.contains("not stable") || why.contains("another branch"),
            "unexpected stop reason: {why}"
        );
    }

    #[test]
    fn cable_stop_passes_check_c_in_80_and_1_step() {
        let model = Model::from_json(
            &serde_json::json!({
                "version": 5,
                "dimension": "3D",
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "elastic", "E": 2e8, "nu": 0.25, "weight": 0.0}],
                "sections": [{
                    "id": "bar",
                    "A": 2.5e-5, "I22": 5.208333333333334e-11, "I33": 5.208333333333334e-11,
                    "J": 8.802083333333333e-11, "As2": 2.0833333333333333e-5, "As3": 2.0833333333333333e-5
                }],
                "nodes": [
                    {"id": "j0", "x": -1.5, "y": 0.0, "z": 3.0},
                    {"id": "j1", "x": 0.0, "y": 0.0, "z": 3.0},
                    {"id": "j2", "x": 1.5, "y": 0.0, "z": 3.0},
                    {"id": "ground", "x": 0.0, "y": 0.0, "z": 2.0}
                ],
                "supports": [
                    {"node": "j0", "fix": ["ux", "uy", "uz", "rx", "rz"]},
                    {"node": "j1", "fix": ["ux", "uy", "rx", "rz"]},
                    {"node": "j2", "fix": ["ux", "uy", "uz", "rx", "rz"]},
                    {"node": "ground", "fix": "fixed"}
                ],
                "frames": [
                    {"id": "f0", "type": "frame", "nodes": ["j0", "j1"], "material": "elastic", "section": "bar"},
                    {"id": "f1", "type": "frame", "nodes": ["j1", "j2"], "material": "elastic", "section": "bar"}
                ],
                "link_properties": [{
                    "id": "stop_prop",
                    "stiffness": {},
                    "nonlinear": {"U1": {"law": "gap", "stiffness": 1e6, "opening": 0.02}}
                }],
                "links": [{
                    "id": "stop",
                    "type": "linear",
                    "nodes": ["ground", "j1"],
                    "property": "stop_prop"
                }],
                "load_cases": [
                    {
                        "id": "STOP",
                        "node_loads": [{"node": "j1", "fz": -0.19}],
                        "nonlinear": {
                            "geometry": "large",
                            "tolerance": 1e-9,
                            "save": {"min_steps": 80, "max_steps": 320}
                        }
                    },
                    {
                        "id": "STOP1",
                        "node_loads": [{"node": "j1", "fz": -0.19}],
                        "nonlinear": {"geometry": "large", "tolerance": 1e-9}
                    }
                ]
            })
            .to_string(),
        )
        .unwrap();

        for cid in ["STOP", "STOP1"] {
            let (solved, _, _, _) = run_large_case(&model, cid);
            assert!(solved.stopped.is_none(), "{cid}: {:?}", solved.stopped);
            assert!(
                (solved.level - 1.0).abs() < 1e-12,
                "{cid}: level={}",
                solved.level
            );
            let uz = solved.u[NDF + 2];
            assert!(
                (uz - (-0.020000176086)).abs() < 1e-6 * 0.02,
                "{cid}: uz={uz}"
            );
        }
    }
}
