//! Forces in the rigid links, as member results.

use crate::axes;
use crate::dof::NDF;
use crate::elements::frame;
use crate::elements::link::{LawForces, LinearLink};
use crate::model::{coords, length, Model};
use crate::results::ElementResults;
use crate::rigid::Bodies;
use crate::structure::stage::{BlockBase, StageView};

/// A link's stations: equally spaced along it, its ends included (its forces are constant or linear).
const STATIONS: usize = 11;

/// Forces in the rigid links, as member results (P, V2, V3, T, M2, M3 at stations; no loads along a
/// link). Links form trees, so the force in a link is what the part of the body beyond it needs:
/// `need` (member and spring forces minus applied loads) summed over that part and moved to the link.
#[allow(clippy::too_many_arguments)]
pub(crate) fn link_results(
    model: &Model,
    bodies: &Bodies,
    linear: &[crate::links::LinearLink],
    fixed: &[[f64; 6]],
    need: &[f64],
    u: &[f64],
    disp_u: &[f64],
    stage: Option<(&StageView, BlockBase<'_>)>,
    law: &[(usize, LawForces)],
) -> Vec<ElementResults> {
    let x = |n: usize| coords(&model.nodes[n]);
    let mut acc: Vec<[f64; 6]> = need
        .chunks(NDF)
        .map(|c| c.try_into().expect("6 values"))
        .collect();
    let mut out: Vec<Option<ElementResults>> = vec![None; model.links.len()];
    let mut law = law.iter().peekable();
    for (li, (l, f)) in linear.iter().zip(fixed).enumerate() {
        let forces = law
            .next_if(|(i, _)| *i == li)
            .map_or([None; 6], |(_, x)| *x);
        if let Some((view, base)) = stage {
            if !view.link_present(l.index) {
                let mut er = l.results_at(model, [0.0; 12], &[0.0; 6], STATIONS, &[None; 6]);
                er.end_forces = [0.0; 12];
                er.end_displacements = [0.0; 12];
                out[l.index] = Some(er);
            } else if let Some(b) = view.link_block_index(li) {
                let ue: [f64; 12] = view
                    .element_u(b, &l.nodes, base.block(b), u)
                    .try_into()
                    .expect("two joints");
                out[l.index] = Some(l.results_at(model, ue, f, STATIONS, &forces));
            } else {
                let ue = view.link_u(li, &l.nodes, u);
                out[l.index] = Some(l.results_at(model, ue, f, STATIONS, &forces));
            }
        } else {
            out[l.index] = Some(l.results_with(model, u, f, STATIONS, &forces));
        }
    }
    debug_assert!(law.next().is_none(), "law forces out of link order");
    // Children before parents, so `acc[n]` holds the whole part beyond node n.
    for &(n, li, p) in bodies.tree.iter().rev() {
        let l = &model.links[li];
        let child_is_i = model.nodes[n].id == l.nodes[0];
        if stage.is_some_and(|(v, _)| !v.link_present(li) && !l.id.0.starts_with("~tie")) {
            let (i, j) = if child_is_i { (n, p) } else { (p, n) };
            let ax = axes::local_axes(x(i), x(j), 0.0);
            let length = length(&model.nodes[i], &model.nodes[j]);
            let mut er = ElementResults {
                element: l.id.clone(),
                nodes: l.nodes.clone(),
                length,
                offsets: [0.0; 2],
                axes: ax,
                stations: Vec::new(),
                end_forces: [0.0; 12],
                loads: Vec::new(),
                end_displacements: [0.0; 12],
                hinges: frame::Hinges::default(),
                enveloped: false,
                pieces: Vec::new(),
                pdelta: None,
            };
            er.make_stations(STATIONS);
            out[li] = Some(er);
            continue;
        }
        let f = [acc[n][0], acc[n][1], acc[n][2]];
        let m = [acc[n][3], acc[n][4], acc[n][5]];
        // The link acts on node n with (f, m). On the link: (-f, -m) at n, and at p the force f with
        // the moment that balances the link; the same pair carries the part over to p.
        let mp = axes::add(m, axes::cross(axes::sub(x(n), x(p)), f));
        for d in 0..3 {
            acc[p][d] += f[d];
            acc[p][d + 3] += mp[d];
        }
        let at_n = [-f[0], -f[1], -f[2], -m[0], -m[1], -m[2]];
        let at_p = [f[0], f[1], f[2], mp[0], mp[1], mp[2]];
        let ((i, gi), (j, gj)) = if child_is_i {
            ((n, at_n), (p, at_p))
        } else {
            ((p, at_p), (n, at_n))
        };
        let mut g = [0.0; 12];
        g[..6].copy_from_slice(&gi);
        g[6..].copy_from_slice(&gj);
        let ax = axes::local_axes(x(i), x(j), 0.0);
        let length = length(&model.nodes[i], &model.nodes[j]);
        let mut er = ElementResults {
            element: l.id.clone(),
            nodes: l.nodes.clone(),
            length,
            offsets: [0.0; 2],
            axes: ax,
            stations: Vec::new(),
            end_forces: axes::vec12_to_local(&ax, &g),
            loads: Vec::new(),
            end_displacements: [0.0; 12],
            hinges: frame::Hinges::default(),
            enveloped: false,
            pieces: Vec::new(),
            pdelta: None,
        };
        er.make_stations(STATIONS);
        // A rigid link moves without deforming: translations vary linearly along it.
        for s in &mut er.stations {
            let t = s.x / length;
            let lerp =
                |d: usize| disp_u[i * NDF + d] + t * (disp_u[j * NDF + d] - disp_u[i * NDF + d]);
            [s.ux, s.uy, s.uz] = [lerp(0), lerp(1), lerp(2)];
        }
        out[li] = Some(er);
    }
    out.into_iter()
        .map(|e| e.expect("every link is linear or in a rigid-body tree"))
        .collect()
}
impl LinearLink {
    /// Member results (P, V2, V3, T, M2, M3 at stations) from the springs' forces and the fixed
    /// directions' forces `fixed` (per direction; zero where not fixed).
    pub fn results(
        &self,
        model: &Model,
        u: &[f64],
        fixed: &[f64; 6],
        stations: usize,
    ) -> ElementResults {
        self.results_with(model, u, fixed, stations, &[None; 6])
    }

    fn results_with(
        &self,
        model: &Model,
        u: &[f64],
        fixed: &[f64; 6],
        stations: usize,
        law: &LawForces,
    ) -> ElementResults {
        self.results_at(model, self.ends(u), fixed, stations, law)
    }
    pub(super) fn results_at(
        &self,
        model: &Model,
        ue: [f64; 12],
        fixed: &[f64; 6],
        stations: usize,
        law: &LawForces,
    ) -> ElementResults {
        let l = &model.links[self.index];
        let springs = self.spring_forces(&ue, law);
        let f: [f64; 6] = std::array::from_fn(|d| springs[d] + fixed[d]);
        let g: [f64; 12] = std::array::from_fn(|a| (0..6).map(|d| self.b[d][a] * f[d]).sum());

        let mut er = ElementResults {
            element: l.id.clone(),
            nodes: l.nodes.clone(),
            length: self.length,
            offsets: [0.0; 2],
            axes: self.axes,
            stations: Vec::new(),
            end_forces: axes::vec12_to_local(&self.axes, &g),
            loads: Vec::new(),
            end_displacements: axes::vec12_to_local(&self.axes, &ue),
            hinges: crate::elements::frame::Hinges::default(),
            enveloped: false,
            pieces: Vec::new(),
            pdelta: None,
        };
        er.make_stations(stations);
        for s in &mut er.stations {
            let t = if self.length > 0.0 {
                s.x / self.length
            } else {
                0.0
            };
            let lerp = |d: usize| ue[d] + t * (ue[6 + d] - ue[d]);
            [s.ux, s.uy, s.uz] = [lerp(0), lerp(1), lerp(2)];
        }
        er
    }
}
