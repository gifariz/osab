//! Modal analysis and lumped joint masses for the OpenSeesPy export (Step 17).
//!
//! Computes OSAB's lumped joint masses via [`osab_solver::mass::lumped_with`], emits
//! `ops.mass(...)` for nonzero joint masses, runs `ops.eigen("-fullGenLapack", n_modes)`,
//! scales mode shapes to unit modal mass, and writes periods and shapes into
//! `results.json["modal"]` (and `results.json["modal_cases"]` when named modal cases exist).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use osab_solver::model::{ModalCase, ModalType, Model, PDeltaMethod};

use super::{corner_area_shares, py_f64, py_str};
use crate::report::Report;

/// One modal case planned for OpenSeesPy export.
pub(crate) struct ModalPlan {
    pub id: String,
    pub is_default: bool,
    pub modes: usize,
    pub max_modes: usize,
    pub masses: Vec<(String, [f64; 6])>,
}

/// Plans all supported eigen modal cases in `expanded` (already expanded with `with_patterns()`).
/// Unsupported modal cases (Ritz vectors, nonlinear tangent stiffness, P-Delta, a
/// model written without a part of its stiffness)
/// are recorded in `report` as `not_written` and skipped.
pub(crate) fn plan_modals(
    expanded: &Model,
    rigid_link_slaves: &BTreeMap<String, String>,
    diaphragms: &[(String, Vec<String>)],
    incomplete: bool,
    report: &mut Report,
) -> Vec<ModalPlan> {
    let mut cases: Vec<(&ModalCase, bool)> = Vec::new();
    if let Some(mc) = &expanded.modal {
        cases.push((mc, true));
    }
    for mc in &expanded.modal_cases {
        cases.push((mc, false));
    }
    if cases.is_empty() {
        return Vec::new();
    }

    let inactive = expanded.dimension.inactive();
    let mut base_fix = [false; 6];
    for &d in inactive {
        base_fix[d] = true;
    }
    let mut restraints: HashMap<&str, [bool; 6]> = expanded
        .nodes
        .iter()
        .map(|n| (n.id.0.as_str(), base_fix))
        .collect();
    for sup in &expanded.supports {
        if let (Some(f), Ok(mask)) = (restraints.get_mut(sup.node.0.as_str()), sup.restraints()) {
            for d in 0..6 {
                f[d] |= mask[d];
            }
        }
    }

    let mut diaphragm_slaves: HashMap<&str, &str> = HashMap::new();
    for (master, slaves) in diaphragms {
        for s in slaves {
            diaphragm_slaves.insert(s.as_str(), master.as_str());
        }
    }

    let node_coords: HashMap<&str, [f64; 3]> = expanded
        .nodes
        .iter()
        .map(|n| (n.id.0.as_str(), [n.x, n.y, n.z]))
        .collect();

    let area_corners = |ai: usize, qz: f64| -> Vec<f64> {
        let a = &expanded.areas[ai];
        let pts: Vec<[f64; 3]> = a
            .nodes
            .iter()
            .filter_map(|nid| node_coords.get(nid.0.as_str()).copied())
            .collect();
        if pts.len() != a.nodes.len() {
            return vec![0.0; a.nodes.len()];
        }
        corner_area_shares(&pts)
            .into_iter()
            .map(|share| share * qz)
            .collect()
    };

    let has_p_delta = expanded
        .p_delta
        .as_ref()
        .is_some_and(|p| p.method != PDeltaMethod::None);

    let mut plans = Vec::new();
    let mut ritz_count = 0usize;
    let mut stiff_from_count = 0usize;
    let mut incomplete_skip = 0usize;
    let mut pdelta_skip = 0usize;

    for (mc, is_default) in cases {
        if mc.kind == ModalType::Ritz {
            ritz_count += 1;
            continue;
        }
        if mc.stiffness_from.is_some() {
            stiff_from_count += 1;
            continue;
        }
        if incomplete {
            incomplete_skip += 1;
            continue;
        }
        if has_p_delta && mc.stiffness.is_model() {
            pdelta_skip += 1;
            continue;
        }

        let src = expanded
            .mass_source_of(mc)
            .unwrap_or_else(|| expanded.default_mass_source());
        let lumped = osab_solver::mass::lumped_with(expanded, &src, &area_corners);

        let mut masses = Vec::new();
        for (node, mv) in expanded.nodes.iter().zip(lumped.iter()) {
            if mv.iter().any(|&v| v > 0.0) {
                masses.push((node.id.0.clone(), *mv));
            }
        }

        let max_modes =
            count_free_mass_dofs(&masses, &restraints, rigid_link_slaves, &diaphragm_slaves);
        if max_modes == 0 {
            continue;
        }

        plans.push(ModalPlan {
            id: mc.id.0.clone(),
            is_default,
            modes: mc.modes.min(max_modes),
            max_modes,
            masses,
        });
    }

    if ritz_count > 0 {
        report.not_written(
            "modal (ritz)",
            "Ritz-vector modal analysis is not written by OpenSees export",
            ritz_count,
        );
    }
    if stiff_from_count > 0 {
        report.not_written(
            "modal (stiffness_from)",
            "modal analysis starting from a nonlinear case tangent stiffness is not written by OpenSees export",
            stiff_from_count,
        );
    }
    if incomplete_skip > 0 {
        report.not_written(
            "modal (incomplete model)",
            "modal analysis left out because a part of the model's stiffness is not written",
            incomplete_skip,
        );
    }
    if pdelta_skip > 0 {
        report.not_written(
            "modal (p_delta)",
            "modal analysis omitted because P-Delta geometric stiffness is not written by OpenSees export",
            pdelta_skip,
        );
    }

    plans
}

/// Counts an upper bound on independent free mass DOFs so `ops.eigen` does not request more
/// modes than the system has active mass DOFs.
fn count_free_mass_dofs(
    masses: &[(String, [f64; 6])],
    restraints: &HashMap<&str, [bool; 6]>,
    rigid_link_slaves: &BTreeMap<String, String>,
    diaphragm_slaves: &HashMap<&str, &str>,
) -> usize {
    let mut active_dofs: HashSet<(String, usize)> = HashSet::new();
    for (nid, mv) in masses {
        if let Some(master) = rigid_link_slaves.get(nid) {
            if mv.iter().any(|&v| v > 0.0) {
                let mfix = restraints
                    .get(master.as_str())
                    .copied()
                    .unwrap_or([false; 6]);
                for (d, &fixed) in mfix.iter().enumerate() {
                    if !fixed {
                        active_dofs.insert((master.clone(), d));
                    }
                }
            }
            continue;
        }
        let nfix = restraints.get(nid.as_str()).copied().unwrap_or([false; 6]);
        if let Some(&master) = diaphragm_slaves.get(nid.as_str()) {
            if mv[0] > 0.0 || mv[1] > 0.0 || mv[5] > 0.0 {
                let mfix = restraints.get(master).copied().unwrap_or([false; 6]);
                for d in [0usize, 1, 5] {
                    if !mfix[d] {
                        active_dofs.insert((master.to_string(), d));
                    }
                }
            }
            for d in [2usize, 3, 4] {
                if mv[d] > 0.0 && !nfix[d] {
                    active_dofs.insert((nid.clone(), d));
                }
            }
            continue;
        }
        for (d, &m) in mv.iter().enumerate() {
            if m > 0.0 && !nfix[d] {
                active_dofs.insert((nid.clone(), d));
            }
        }
    }
    active_dofs.len()
}

/// Emits Python data and `run_modal(masses, n_modes)` for all planned modal cases.
pub(crate) fn write_modal_section(out: &mut String, plans: &[ModalPlan]) {
    if plans.is_empty() {
        return;
    }

    let _ = writeln!(
        out,
        "# Lumped joint masses per modal case (UX, UY, UZ, RX, RY, RZ)"
    );
    let _ = writeln!(out, "MODAL_CASES = [");
    for plan in plans {
        let _ = writeln!(out, "    {{");
        let _ = writeln!(out, "        \"id\": {},", py_str(&plan.id));
        let _ = writeln!(
            out,
            "        \"default\": {},",
            if plan.is_default { "True" } else { "False" }
        );
        let _ = writeln!(out, "        \"modes\": {},", plan.modes);
        let _ = writeln!(out, "        \"max_modes\": {},", plan.max_modes);
        let _ = writeln!(out, "        \"masses\": {{");
        for (nid, mv) in &plan.masses {
            let _ = writeln!(
                out,
                "            {}: ({}, {}, {}, {}, {}, {}),",
                py_str(nid),
                py_f64(mv[0]),
                py_f64(mv[1]),
                py_f64(mv[2]),
                py_f64(mv[3]),
                py_f64(mv[4]),
                py_f64(mv[5]),
            );
        }
        let _ = writeln!(out, "        }},");
        let _ = writeln!(out, "    }},");
    }
    let _ = writeln!(out, "]");
    let _ = writeln!(out);
    let _ = writeln!(out, "def run_modal(masses, n_modes):");
    let _ = writeln!(out, "    build_model()");
    let _ = writeln!(out, "    tag_by_id = {{nid: tag for tag, nid in NODES}}");
    let _ = writeln!(out, "    for nid, mv in masses.items():");
    let _ = writeln!(out, "        if any(mv):");
    let _ = writeln!(out, "            ops.mass(tag_by_id[nid], *mv)");
    let _ = writeln!(out, "    ops.constraints(CONSTRAINTS)");
    let _ = writeln!(out, "    ops.numberer(\"RCM\")");
    let _ = writeln!(out, "    ops.system(\"BandGeneral\")");
    let _ = writeln!(out, "    lam = []");
    let _ = writeln!(out, "    n_req = n_modes");
    let _ = writeln!(out, "    while n_req >= 1:");
    let _ = writeln!(out, "        try:");
    let _ = writeln!(
        out,
        "            res = ops.eigen(\"-fullGenLapack\", n_req)"
    );
    let _ = writeln!(out, "            if isinstance(res, (int, float)):");
    let _ = writeln!(out, "                res = [res]");
    let _ = writeln!(
        out,
        "            if res and all(math.isfinite(x) and x > 0.0 for x in res):"
    );
    let _ = writeln!(out, "                lam = list(res)");
    let _ = writeln!(out, "                break");
    let _ = writeln!(out, "        except Exception:");
    let _ = writeln!(out, "            pass");
    let _ = writeln!(out, "        n_req -= 1");
    let _ = writeln!(out, "    modes = []");
    let _ = writeln!(out, "    for k, ev in enumerate(lam, start=1):");
    let _ = writeln!(out, "        period = 2.0 * math.pi / math.sqrt(ev)");
    let _ = writeln!(
        out,
        "        phi = {{nid: list(ops.nodeEigenvector(tag, k)) for tag, nid in NODES}}"
    );
    let _ = writeln!(
        out,
        "        gen = sum(masses[nid][d] * phi[nid][d] ** 2 for nid in masses for d in range(6))"
    );
    let _ = writeln!(out, "        if gen > 0.0:");
    let _ = writeln!(out, "            s = math.sqrt(gen)");
    let _ = writeln!(
        out,
        "            phi = {{nid: [v / s for v in vec] for nid, vec in phi.items()}}"
    );
    let _ = writeln!(out, "        modes.append({{");
    let _ = writeln!(out, "            \"mode\": k,");
    let _ = writeln!(out, "            \"period\": period,");
    let _ = writeln!(
        out,
        "            \"frequency\": 1.0 / period if period > 0.0 else 0.0,"
    );
    let _ = writeln!(out, "            \"shapes\": {{");
    let _ = writeln!(
        out,
        "                nid: {{\"ux\": v[0], \"uy\": v[1], \"uz\": v[2], \"rx\": v[3], \"ry\": v[4], \"rz\": v[5]}}"
    );
    let _ = writeln!(out, "                for nid, v in phi.items()");
    let _ = writeln!(out, "            }},");
    let _ = writeln!(out, "        }})");
    let _ = writeln!(out, "    return {{\"modes\": modes}}");
    let _ = writeln!(out);
}
