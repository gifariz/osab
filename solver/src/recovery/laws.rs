//! The results of the parts with a law: the deformations of links
//! with a law and the soil pressure under one-sided area springs. Only such links and springs give rows, so a
//! model without them has none.

use crate::elements::link::LinearLink;
use crate::model::{Model, OneSided};
use crate::results::{LinkDeformation, SoilPressure};
use crate::structure::shell_el::ShellEl;
use crate::structure::simplified_slab_el::SimplifiedSlabEl;
use crate::structure::simplified_wall_el::SimplifiedWallEl;
use crate::structure::stage::StageView;

const NDF: usize = 6;

/// Each link with a law (a nonlinear direction in its property), in the order of the linear links: its six
/// deformations in its local axes, δ = B u (U1 U2 U3 R1 R2 R3, end j against end i; U1 the one its law reads,
/// positive in tension).
pub(crate) fn link_deformations(
    model: &Model,
    links: &[LinearLink],
    u: &[f64],
    stage: Option<&StageView>,
) -> Vec<LinkDeformation> {
    links
        .iter()
        .enumerate()
        .filter_map(|(li, l)| {
            let link = &model.links[l.index];
            let p = link
                .property
                .as_ref()
                .and_then(|id| model.link_property(id))?;
            if p.nonlinear.is_empty() {
                return None;
            }
            if let Some(view) = stage {
                if !view.link_present(l.index) {
                    return Some(LinkDeformation {
                        element: link.id.clone(),
                        u: [0.0; 6],
                    });
                }
                let ue = view.link_u(li, &l.nodes, u);
                return Some(LinkDeformation {
                    element: link.id.clone(),
                    u: std::array::from_fn(|d| (0..12).map(|a| l.b[d][a] * ue[a]).sum()),
                });
            }
            let ue = l.ends(u);
            Some(LinkDeformation {
                element: link.id.clone(),
                u: std::array::from_fn(|d| (0..12).map(|a| l.b[d][a] * ue[a]).sum()),
            })
        })
        .collect()
}

/// Each shell element whose area spring is one-sided along its local 3, each corner joint in the element's
/// order: the pressure k u₃ (u₃ the joint's displacement along the element's local 3) where the spring is
/// engaged (a compression-only spring where u₃ < 0, a tension-only one where u₃ > 0) and 0 where it is not.
pub(crate) fn soil_pressures(
    model: &Model,
    shells: &[ShellEl],
    simplified_walls: &[SimplifiedWallEl],
    simplified_slabs: &[SimplifiedSlabEl],
    u: &[f64],
    stage: Option<&StageView>,
) -> Vec<SoilPressure> {
    let mut out = Vec::new();
    let mut push = |ai: usize, nodes: &[usize], e: [f64; 3]| {
        let a = &model.areas[ai];
        let Some(p) = a
            .area_spring
            .as_ref()
            .and_then(|id| model.area_spring_props.iter().find(|x| &x.id == id))
        else {
            return;
        };
        let Some(&sided) = p.one_sided.get("u3") else {
            return;
        };
        for &n in nodes {
            if let Some(view) = stage {
                if !view.area_present(ai) {
                    out.push(SoilPressure {
                        element: a.id.clone(),
                        node: model.nodes[n].id.clone(),
                        pressure: 0.0,
                    });
                    continue;
                }
                let joint = view.area_spring_u(n, ai, u).unwrap_or([0.0; NDF]);
                let u3: f64 = (0..3).map(|d| joint[d] * e[d]).sum();
                let engaged = match sided {
                    OneSided::Compression => u3 < 0.0,
                    OneSided::Tension => u3 > 0.0,
                };
                out.push(SoilPressure {
                    element: a.id.clone(),
                    node: model.nodes[n].id.clone(),
                    pressure: if engaged { p.u3 * u3 } else { 0.0 },
                });
                continue;
            }
            let joint = &u[n * NDF..(n + 1) * NDF];
            let u3: f64 = (0..3).map(|d| joint[d] * e[d]).sum();
            let engaged = match sided {
                OneSided::Compression => u3 < 0.0,
                OneSided::Tension => u3 > 0.0,
            };
            out.push(SoilPressure {
                element: a.id.clone(),
                node: model.nodes[n].id.clone(),
                pressure: if engaged { p.u3 * u3 } else { 0.0 },
            });
        }
    };
    for sh in shells {
        push(sh.area, &sh.nodes, sh.shell.axes[2]);
    }
    for sw in simplified_walls {
        push(sw.area, &sw.nodes, sw.wall.axes[2]);
    }
    for ss in simplified_slabs {
        push(ss.area, &ss.nodes, ss.slab.axes[2]);
    }
    out
}
