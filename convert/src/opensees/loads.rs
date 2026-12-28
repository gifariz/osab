//! Linear static load cases, load patterns, self-weight, and member loads for OpenSeesPy export.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use osab_solver::elements::{frame as frame_el, FrameGeometric, LocalLoad, Props};
use osab_solver::geometry::axes::{area_axes, Axes};
use osab_solver::model::{
    Frame, FrameKind, FrameLoad, LoadCase, LoadDir, Material, Model, PDeltaMethod,
};

use crate::core::report::Report;
use crate::opensees::{
    corner_area_shares, cross3, py_f64, py_str, shear_modulus, EffectiveSection,
};

/// Metadata for each exported frame needed to emit loads and fixed-end force corrections.
pub(crate) struct FrameInfo {
    pub id: String,
    pub ele_tag: usize,
    pub tag_i: usize,
    pub tag_j: usize,
    pub kind: FrameKind,
    pub len: f64,
    pub axes: Axes,
    pub timo: bool,
    pub has_insertion: bool,
    pub has_releases: bool,
    pub offsets: [f64; 2],
    /// Released end forces (local DOFs of ends i and j).
    pub rel: [bool; 12],
    /// Insertion-point arms from the joints to the member's ends (global).
    pub arms: [[f64; 3]; 2],
    pub props: Props,
}

/// Resolves a [`LoadDir`] and scalar magnitude into `[f1, f2, f3]` in the frame's local axes.
fn load_in_local(dir: LoadDir, val: f64, axes: &Axes) -> [f64; 3] {
    match dir {
        LoadDir::X => [axes[0][0] * val, axes[1][0] * val, axes[2][0] * val],
        LoadDir::Y => [axes[0][1] * val, axes[1][1] * val, axes[2][1] * val],
        LoadDir::Z => [axes[0][2] * val, axes[1][2] * val, axes[2][2] * val],
        LoadDir::L1 => [val, 0.0, 0.0],
        LoadDir::L2 => [0.0, val, 0.0],
        LoadDir::L3 => [0.0, 0.0, val],
    }
}

/// Transforms a 6-component local force vector `[f1, f2, f3, m1, m2, m3]` to global axes.
fn local_to_global6(f: &[f64], axes: &Axes) -> [f64; 6] {
    let mut g = [0.0; 6];
    for c in 0..3 {
        g[c] = axes[0][c] * f[0] + axes[1][c] * f[1] + axes[2][c] * f[2];
        g[3 + c] = axes[0][c] * f[3] + axes[1][c] * f[4] + axes[2][c] * f[5];
    }
    g
}

/// Builds a [`Props`] struct for `fixed_end_forces`.
pub(crate) fn frame_props(
    frame: &Frame,
    mat: &Material,
    eff: &EffectiveSection,
    len: f64,
    offsets: [f64; 2],
    ri: f64,
    rj: f64,
) -> Props {
    Props {
        kind: frame.kind,
        e: mat.e,
        g: shear_modulus(mat),
        a: eff.a,
        i22: eff.i22,
        i33: eff.i33,
        j: eff.j,
        as2: eff.as2,
        as3: eff.as3,
        l: len,
        ri,
        rj,
        ri3: ri,
        rj3: rj,
        oi: offsets[0],
        oj: offsets[1],
        pd: 0.0,
        geometric_stiffness: FrameGeometric::Consistent,
        profile: None,
        x0: 0.0,
    }
}

/// Resolves a [`LoadDir`] and scalar magnitude into `[fx, fy, fz]` in global axes using `axes`
/// for local directions.
fn load_in_global(dir: LoadDir, val: f64, axes: &Axes) -> [f64; 3] {
    match dir {
        LoadDir::X => [val, 0.0, 0.0],
        LoadDir::Y => [0.0, val, 0.0],
        LoadDir::Z => [0.0, 0.0, val],
        LoadDir::L1 => [axes[0][0] * val, axes[0][1] * val, axes[0][2] * val],
        LoadDir::L2 => [axes[1][0] * val, axes[1][1] * val, axes[1][2] * val],
        LoadDir::L3 => [axes[2][0] * val, axes[2][1] * val, axes[2][2] * val],
    }
}

/// Emits linear static load cases, self-weight, member loads, equivalent nodal loads (with
/// `FIXED_END` table), and the `run_static_case` driver. Returns the list of exported case IDs.
#[allow(clippy::too_many_arguments)]
pub(crate) fn write_static_cases(
    out: &mut String,
    expanded: &Model,
    node_tags: &BTreeMap<String, usize>,
    node_xyz: &HashMap<&str, [f64; 3]>,
    frames: &[FrameInfo],
    written_shells: &HashSet<String>,
    incomplete: bool,
    report: &mut Report,
) -> Vec<String> {
    if !expanded.load_combinations.is_empty() {
        report.note(format!(
            "load_combinations: {} load combination(s) not written (combine exported case results instead)",
            expanded.load_combinations.len()
        ));
    }

    let not_run: HashSet<&str> = expanded.not_run.iter().map(|id| id.0.as_str()).collect();
    let frame_map: HashMap<&str, &FrameInfo> = frames.iter().map(|f| (f.id.as_str(), f)).collect();

    let mut nonlinear_count = 0usize;
    let mut staged_count = 0usize;
    let mut cracked_count = 0usize;
    let mut stiffness_from_count = 0usize;
    let mut lateral_auto_count = 0usize;
    let mut incomplete_cases = 0usize;
    let mut p_delta_cases = 0usize;
    let p_delta = expanded
        .p_delta
        .as_ref()
        .is_some_and(|p| p.method != PDeltaMethod::None);

    let mut eligible: Vec<&LoadCase> = Vec::new();
    for case in &expanded.load_cases {
        if not_run.contains(case.id.0.as_str()) {
            continue;
        }
        if let Some(nl) = &case.nonlinear {
            if nl.stages.is_some() {
                staged_count += 1;
            } else {
                nonlinear_count += 1;
            }
            continue;
        }
        if case.cracked.is_some() {
            cracked_count += 1;
            continue;
        }
        if case.stiffness_from.is_some() {
            stiffness_from_count += 1;
            continue;
        }
        if !case.wind_loads.is_empty()
            || !case.seismic_loads.is_empty()
            || !case.auto_wind.is_empty()
        {
            lateral_auto_count += 1;
            continue;
        }
        if incomplete {
            incomplete_cases += 1;
            continue;
        }
        if p_delta && case.stiffness.is_model() {
            p_delta_cases += 1;
            continue;
        }
        eligible.push(case);
    }

    if nonlinear_count > 0 {
        report.not_written(
            "load_cases[].nonlinear",
            "nonlinear static cases are not written by OpenSees export",
            nonlinear_count,
        );
    }
    if staged_count > 0 {
        report.not_written(
            "load_cases[].nonlinear.stages",
            "staged construction cases are not written by OpenSees export",
            staged_count,
        );
    }
    if cracked_count > 0 {
        report.not_written(
            "load_cases[].cracked",
            "cracked cases are not written by OpenSees export",
            cracked_count,
        );
    }
    if stiffness_from_count > 0 {
        report.not_written(
            "load_cases[].stiffness_from",
            "cases using stiffness from a nonlinear case are not written by OpenSees export",
            stiffness_from_count,
        );
    }
    if lateral_auto_count > 0 {
        report.not_written(
            "load_cases[].auto_lateral",
            "automatic wind/seismic loads are not written by OpenSees export",
            lateral_auto_count,
        );
    }
    if incomplete_cases > 0 {
        report.not_written(
            "load_cases (incomplete model)",
            "cases left out because a part of the model's stiffness is not written",
            incomplete_cases,
        );
    }
    if p_delta_cases > 0 {
        report.not_written(
            "load_cases (p_delta)",
            "cases left out because the model's P-Delta stiffness is not written",
            p_delta_cases,
        );
    }

    let mut fixed_end_all: BTreeMap<String, BTreeMap<String, [f64; 12]>> = BTreeMap::new();
    let mut written_cases: Vec<String> = Vec::new();

    if eligible.is_empty() {
        let _ = writeln!(out, "FIXED_END = {{}}");
        let _ = writeln!(out, "FACE_ARMS = {{}}");
        let _ = writeln!(out, "STATIC_CASES = []");
        return written_cases;
    }

    let _ = writeln!(out, "# Linear static load cases");
    for (ci, case) in eligible.iter().enumerate() {
        let fn_name = format!("apply_case_{ci}");
        let mut nodal: BTreeMap<usize, [f64; 6]> = BTreeMap::new();
        let mut ele_loads: Vec<String> = Vec::new();
        let mut case_fef: BTreeMap<String, [f64; 12]> = BTreeMap::new();

        // The case with its self-weight written out as loads, as the solver does.
        let case = &expanded.with_self_weight(case);

        // 1. Direct joint loads.
        for nl in &case.node_loads {
            if let Some(&tag) = node_tags.get(&nl.node.0) {
                let arr = nl.as_array();
                let entry = nodal.entry(tag).or_insert([0.0; 6]);
                for k in 0..6 {
                    entry[k] += arr[k];
                }
            }
        }

        // 1b. Area loads (and shell self-weight) on written shell elements as consistent corner forces.
        let area_by_id: HashMap<&str, &osab_solver::model::Area> = expanded
            .areas
            .iter()
            .map(|a| (a.id.0.as_str(), a))
            .collect();
        for al in &case.area_loads {
            if !written_shells.contains(&al.area.0) {
                continue;
            }
            let Some(&area) = area_by_id.get(al.area.0.as_str()) else {
                continue;
            };
            let pts: Vec<[f64; 3]> = area.nodes.iter().map(|n| node_xyz[n.0.as_str()]).collect();
            let axes = area_axes(&pts, area.angle);
            let qg = load_in_global(al.dir, al.q, &axes);
            let shares = corner_area_shares(&pts);
            for (n, share) in area.nodes.iter().zip(shares) {
                if let Some(&tag) = node_tags.get(&n.0) {
                    let entry = nodal.entry(tag).or_insert([0.0; 6]);
                    entry[0] += qg[0] * share;
                    entry[1] += qg[1] * share;
                    entry[2] += qg[2] * share;
                }
            }
        }

        // 2. Emit member loads directly on elements that take them, else as equivalent nodal
        //    loads with their fixed-end forces recorded in FIXED_END.
        for fl in &case.frame_loads {
            let Some(&fi) = frame_map.get(fl.frame().0.as_str()) else {
                continue;
            };
            let len = fi.len;
            // With end offsets the forces are reported at the faces: the loads on the offsets are known there
            // only through FIXED_END.
            let direct_ok = fi.kind == FrameKind::Frame
                && fi.offsets.iter().all(|o| *o <= 0.0)
                && !fi.has_insertion;
            match fl {
                FrameLoad::Uniform {
                    dir, w, from, to, ..
                } => {
                    let lo = from.unwrap_or(0.0);
                    let hi = to.unwrap_or(len);
                    let full = lo <= 1e-12 * len && hi >= len * (1.0 - 1e-12);
                    let loc = load_in_local(*dir, *w, &fi.axes);
                    // elasticBeamColumn takes full and partial beamUniform;
                    // ElasticTimoshenkoBeam takes full beamUniform (partial goes to equivalent nodal). A
                    // released member keeps only the full uniform load on the element.
                    if direct_ok
                        && (full || !fi.timo && !fi.has_releases)
                        && !(fi.timo && fi.has_releases)
                    {
                        if full {
                            ele_loads.push(format!(
                                "    ops.eleLoad(\"-ele\", {}, \"-type\", \"-beamUniform\", {}, {}, {})",
                                fi.ele_tag,
                                py_f64(loc[1]),
                                py_f64(loc[2]),
                                py_f64(loc[0])
                            ));
                        } else {
                            ele_loads.push(format!(
                                "    ops.eleLoad(\"-ele\", {}, \"-type\", \"-beamUniform\", {}, {}, {}, {}, {})",
                                fi.ele_tag,
                                py_f64(loc[1]),
                                py_f64(loc[2]),
                                py_f64(loc[0]),
                                py_f64(lo / len),
                                py_f64(hi / len)
                            ));
                        }
                    } else {
                        let mut local_loads = Vec::new();
                        for (d, &val) in loc.iter().enumerate() {
                            if val != 0.0 {
                                local_loads.push(LocalLoad::Distributed {
                                    dir: d,
                                    w1: val,
                                    w2: val,
                                    from: lo,
                                    to: hi,
                                });
                            }
                        }
                        add_equivalent_nodal(fi, &local_loads, &mut nodal, &mut case_fef);
                    }
                }
                FrameLoad::Point { dir, p, at, .. } => {
                    let loc = load_in_local(*dir, *p, &fi.axes);
                    if direct_ok
                        && !fi.timo
                        && !fi.has_releases
                        && *at > 1e-12 * len
                        && *at < len * (1.0 - 1e-12)
                    {
                        ele_loads.push(format!(
                            "    ops.eleLoad(\"-ele\", {}, \"-type\", \"-beamPoint\", {}, {}, {}, {})",
                            fi.ele_tag,
                            py_f64(loc[1]),
                            py_f64(loc[2]),
                            py_f64(*at / len),
                            py_f64(loc[0])
                        ));
                    } else {
                        let mut local_loads = Vec::new();
                        for (d, &val) in loc.iter().enumerate() {
                            if val != 0.0 {
                                local_loads.push(LocalLoad::Point {
                                    dir: d,
                                    p: val,
                                    at: *at,
                                });
                            }
                        }
                        add_equivalent_nodal(fi, &local_loads, &mut nodal, &mut case_fef);
                    }
                }
                FrameLoad::Trapezoidal {
                    dir,
                    w1,
                    w2,
                    from,
                    to,
                    ..
                } => {
                    let lo = from.unwrap_or(0.0);
                    let hi = to.unwrap_or(len);
                    let l1 = load_in_local(*dir, *w1, &fi.axes);
                    let l2 = load_in_local(*dir, *w2, &fi.axes);
                    let mut local_loads = Vec::new();
                    for d in 0..3 {
                        if l1[d] != 0.0 || l2[d] != 0.0 {
                            local_loads.push(LocalLoad::Distributed {
                                dir: d,
                                w1: l1[d],
                                w2: l2[d],
                                from: lo,
                                to: hi,
                            });
                        }
                    }
                    add_equivalent_nodal(fi, &local_loads, &mut nodal, &mut case_fef);
                }
            }
        }

        let _ = writeln!(out, "def {fn_name}():  # {}", case.id.0);
        if nodal.is_empty() && ele_loads.is_empty() {
            let _ = writeln!(out, "    pass");
        } else {
            for (tag, f) in &nodal {
                if f.iter().any(|&v| v.abs() > 1e-15) {
                    let _ = writeln!(
                        out,
                        "    ops.load({tag}, {}, {}, {}, {}, {}, {})",
                        py_f64(f[0]),
                        py_f64(f[1]),
                        py_f64(f[2]),
                        py_f64(f[3]),
                        py_f64(f[4]),
                        py_f64(f[5])
                    );
                }
            }
            for line in &ele_loads {
                let _ = writeln!(out, "{line}");
            }
        }
        let _ = writeln!(out);

        if !case_fef.is_empty() {
            fixed_end_all.insert(case.id.0.clone(), case_fef);
        }
        written_cases.push(case.id.0.clone());
    }

    // Emit FIXED_END dictionary (local fixed-end forces to add to element localForce).
    let _ = writeln!(out, "FIXED_END = {{");
    for (cid, map) in &fixed_end_all {
        let _ = writeln!(out, "    {}: {{", py_str(cid));
        for (fid, fef) in map {
            let vals: Vec<String> = fef.iter().map(|&v| py_f64(v)).collect();
            let _ = writeln!(out, "        {}: [{}],", py_str(fid), vals.join(", "));
        }
        let _ = writeln!(out, "    }},");
    }
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);

    // Members whose element ends before the clear-length end (a zone not fully rigid): the way between.
    let _ = writeln!(out, "FACE_ARMS = {{");
    for fi in frames {
        let arms = [fi.offsets[0] - fi.props.ri, fi.offsets[1] - fi.props.rj];
        if fi.kind == FrameKind::Frame && arms.iter().any(|a| *a > 0.0) {
            let _ = writeln!(
                out,
                "    {}: ({}, {}),",
                py_str(&fi.id),
                py_f64(arms[0]),
                py_f64(arms[1])
            );
        }
    }
    let _ = writeln!(out, "}}");
    let _ = writeln!(out);

    let _ = writeln!(out, "STATIC_CASES = [");
    for (ci, cid) in written_cases.iter().enumerate() {
        let _ = writeln!(out, "    ({}, apply_case_{ci}),", py_str(cid));
    }
    let _ = writeln!(out, "]");
    let _ = writeln!(out);

    if !written_cases.is_empty() {
        report.count("load_cases", written_cases.len());
    }
    written_cases
}

fn add_equivalent_nodal(
    fi: &FrameInfo,
    local_loads: &[LocalLoad],
    nodal: &mut BTreeMap<usize, [f64; 6]>,
    case_fef: &mut BTreeMap<String, [f64; 12]>,
) {
    if local_loads.is_empty() {
        return;
    }
    let fef = if fi.kind == FrameKind::Truss {
        // Truss: lump axial/transverse loads by statics to ends (no moments).
        let mut f = [0.0; 12];
        let l = fi.len;
        for &ld in local_loads {
            match ld {
                LocalLoad::Point { dir, p, at } => {
                    f[dir] -= p * (l - at) / l;
                    f[6 + dir] -= p * at / l;
                }
                LocalLoad::Distributed {
                    dir,
                    w1,
                    w2,
                    from,
                    to,
                } => {
                    let dl = to - from;
                    let total = 0.5 * (w1 + w2) * dl;
                    let xc = if (w1 + w2).abs() > 1e-15 {
                        from + dl * (w1 + 2.0 * w2) / (3.0 * (w1 + w2))
                    } else {
                        0.5 * (from + to)
                    };
                    f[dir] -= total * (l - xc) / l;
                    f[6 + dir] -= total * xc / l;
                }
            }
        }
        f
    } else {
        member_fixed_end_forces(fi, local_loads)
    };

    // Equivalent nodal loads are -fef transformed to global coordinates, moved from the member's ends
    // to the joints over the insertion-point arms.
    let to_joint = |f: &[f64], arm: [f64; 3]| {
        let mut g = local_to_global6(f, &fi.axes);
        let m = cross3(arm, [g[0], g[1], g[2]]);
        for (slot, v) in g[3..].iter_mut().zip(m) {
            *slot += v;
        }
        g
    };
    let gi = to_joint(&fef[0..6], fi.arms[0]);
    let gj = to_joint(&fef[6..12], fi.arms[1]);
    let ei = nodal.entry(fi.tag_i).or_insert([0.0; 6]);
    for (slot, &v) in ei.iter_mut().zip(&gi) {
        *slot -= v;
    }
    let ej = nodal.entry(fi.tag_j).or_insert([0.0; 6]);
    for (slot, &v) in ej.iter_mut().zip(&gj) {
        *slot -= v;
    }
    let at_faces = if fi.kind == FrameKind::Truss {
        fef
    } else {
        forces_at_faces(&fef, local_loads, fi.len, fi.offsets)
    };
    let entry = case_fef.entry(fi.id.clone()).or_insert([0.0; 12]);
    for k in 0..12 {
        entry[k] += at_faces[k];
    }
}

/// Fixed-end forces at the joints of a member with its end releases: zero in the released components, the
/// rest carried by the held ones.
fn member_fixed_end_forces(fi: &FrameInfo, loads: &[LocalLoad]) -> [f64; 12] {
    if !fi.rel.contains(&true) {
        return frame_el::fixed_end_forces(&fi.props, loads);
    }
    if frame_el::hinged_inside(&fi.props, &fi.rel) {
        return frame_el::hinged_fixed_end_forces(&fi.props, &fi.rel, loads);
    }
    frame_el::condense(
        &frame_el::local_stiffness(&fi.props),
        &frame_el::fixed_end_forces(&fi.props, loads),
        &fi.rel,
    )
    .1
}

/// Moves end forces from the joints to the clear-length ends (`offsets` from the joints), where the member's
/// forces are reported, with the loads on the end offsets.
fn forces_at_faces(f: &[f64; 12], loads: &[LocalLoad], len: f64, offsets: [f64; 2]) -> [f64; 12] {
    let mut out = *f;
    // Sign of the way from the joint to the face along local 1, per end.
    for (base, off, way) in [(0, offsets[0], 1.0), (6, offsets[1], -1.0)] {
        if off <= 0.0 {
            continue;
        }
        let face = if base == 0 { off } else { len - off };
        out[base + 5] -= way * off * f[base + 1];
        out[base + 4] += way * off * f[base + 2];
        for ld in loads {
            // Resultant of the load between the joint and the face, and its distance from the face.
            let (dir, r, arm) = match *ld {
                LocalLoad::Point { dir, p, at } => {
                    let inside = if base == 0 { at < face } else { at > face };
                    if !inside {
                        continue;
                    }
                    (dir, p, (face - at).abs())
                }
                LocalLoad::Distributed {
                    dir,
                    w1,
                    w2,
                    from,
                    to,
                } => {
                    let (a, b) = if base == 0 {
                        (from, to.min(face))
                    } else {
                        (from.max(face), to)
                    };
                    if b <= a {
                        continue;
                    }
                    let w = |x: f64| w1 + (w2 - w1) * (x - from) / (to - from);
                    let (wa, wb) = (w(a), w(b));
                    let r = 0.5 * (wa + wb) * (b - a);
                    // First moment about a.
                    let m = (b - a) * (b - a) * (wa + 2.0 * wb) / 6.0;
                    let about_face = (r * (face - a) - m) * way;
                    (dir, r, if r == 0.0 { 0.0 } else { about_face / r })
                }
            };
            out[base + dir] += r;
            match dir {
                1 => out[base + 5] -= way * arm * r,
                2 => out[base + 4] += way * arm * r,
                _ => {}
            }
        }
    }
    out
}
