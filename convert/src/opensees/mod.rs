//! OpenSeesPy script export (write-only).
//!
//! Writes the **analysis model** produced by [`osab_mesh::mesh`] as a standalone Python script
//! using `openseespy.opensees`. Anything the exporter does not write is reported in
//! [`Report::not_written`].

mod loads;
mod modal;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

use osab_solver::geometry::area::is_wall_area;
use osab_solver::geometry::axes::{area_axes, local_axes, Axes};
use osab_solver::model::{
    Area, AreaModifiers, AreaSection, AreaSpringProp, Dimension, DrillingStiffness, Fix, FrameKind,
    FrameModifiers, LineSpringProp, LinkKind, Material, Model, Release, Section, ShellType,
    SlabElement, WallElement, WallPoisson, DOF_NAMES,
};

use crate::core::report::Report;
use crate::{ExportError, ExportOptions};
use loads::{frame_props, write_static_cases, FrameInfo};

/// Formats a float in Python syntax.
pub(crate) fn py_f64(v: f64) -> String {
    if v == 0.0 {
        return "0.0".to_string();
    }
    let abs = v.abs();
    if (1e-4..1e9).contains(&abs) {
        let fixed = format!("{v:.12}");
        let trimmed = fixed.trim_end_matches('0');
        if trimmed.ends_with('.') {
            format!("{trimmed}0")
        } else {
            trimmed.to_string()
        }
    } else {
        format!("{v:.12e}")
    }
}

/// Escapes a string as a Python double-quoted string literal.
pub(crate) fn py_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| format!("\"{s}\""))
}

fn add3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(crate) fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn scale3(a: [f64; 3], s: f64) -> [f64; 3] {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub(crate) fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    norm3(sub3(b, a))
}

fn norm3(a: [f64; 3]) -> f64 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}

fn clean_unit(v: [f64; 3]) -> [f64; 3] {
    v.map(|c| if c.abs() < 1e-15 { 0.0 } else { c })
}

/// Integral of each corner's shape function over a 3- or 4-node area element (the corner's
/// tributary area for uniform loads and area springs).
pub(crate) fn corner_area_shares(pts: &[[f64; 3]]) -> Vec<f64> {
    if pts.len() == 3 {
        let a = 0.5 * norm3(cross3(sub3(pts[1], pts[0]), sub3(pts[2], pts[0])));
        return vec![a / 3.0; 3];
    }
    if pts.len() != 4 {
        return vec![0.0; pts.len()];
    }
    let gp = 1.0 / 3.0_f64.sqrt();
    let mut shares = vec![0.0; 4];
    for &xi in &[-gp, gp] {
        for &eta in &[-gp, gp] {
            let n = [
                0.25 * (1.0 - xi) * (1.0 - eta),
                0.25 * (1.0 + xi) * (1.0 - eta),
                0.25 * (1.0 + xi) * (1.0 + eta),
                0.25 * (1.0 - xi) * (1.0 + eta),
            ];
            let dn_dxi = [
                -0.25 * (1.0 - eta),
                0.25 * (1.0 - eta),
                0.25 * (1.0 + eta),
                -0.25 * (1.0 + eta),
            ];
            let dn_deta = [
                -0.25 * (1.0 - xi),
                -0.25 * (1.0 + xi),
                0.25 * (1.0 + xi),
                0.25 * (1.0 - xi),
            ];
            let mut d_xi = [0.0; 3];
            let mut d_eta = [0.0; 3];
            for k in 0..4 {
                d_xi = add3(d_xi, scale3(pts[k], dn_dxi[k]));
                d_eta = add3(d_eta, scale3(pts[k], dn_deta[k]));
            }
            let jac = norm3(cross3(d_xi, d_eta));
            for k in 0..4 {
                shares[k] += n[k] * jac;
            }
        }
    }
    shares
}

/// Whether an [`AreaModifiers`] alters any membrane, bending, or shear stiffness (not just
/// mass/weight).
fn has_stiffness_modifiers(m: &AreaModifiers) -> bool {
    let vals = [m.f11, m.f22, m.f12, m.m11, m.m22, m.m12, m.v13, m.v23];
    vals.iter().any(|&v| (v - 1.0).abs() > 1e-12)
}

/// Whether a 4-node quad is non-planar (warped) beyond geometric tolerance.
fn is_warped_quad(pts: &[[f64; 3]]) -> bool {
    if pts.len() != 4 {
        return false;
    }
    let e1 = sub3(pts[1], pts[0]);
    let e2 = sub3(pts[2], pts[0]);
    let n = cross3(e1, e2);
    let n_len = norm3(n);
    if n_len <= 1e-15 {
        return false;
    }
    let v = sub3(pts[3], pts[0]);
    let dist = (v[0] * n[0] + v[1] * n[1] + v[2] * n[2]).abs() / n_len;
    let diag = dist3(pts[0], pts[2]).max(dist3(pts[1], pts[3])).max(1e-12);
    dist / diag > 1e-4
}

/// Resolves a [`Fix`] into a 6-element boolean restraint mask `[ux, uy, uz, rx, ry, rz]`.
fn fix_mask(fix: &Fix) -> [bool; 6] {
    let mut mask = [false; 6];
    match fix {
        Fix::Preset(p) => match p.to_ascii_lowercase().as_str() {
            "fixed" => mask = [true; 6],
            "pinned" => {
                mask[0] = true;
                mask[1] = true;
                mask[2] = true;
            }
            _ => {}
        },
        Fix::List(dofs) => {
            for d in dofs {
                if let Some(i) = DOF_NAMES.iter().position(|n| n.eq_ignore_ascii_case(d)) {
                    mask[i] = true;
                }
            }
        }
    }
    mask
}

/// `{slave_id: master_id}` for joints joined by rigid links (same master choice as OSAB:
/// first restrained joint in the connected component, else first in node order).
fn rigid_masters(analysis: &Model) -> BTreeMap<String, String> {
    let order: Vec<&str> = analysis.nodes.iter().map(|n| n.id.0.as_str()).collect();
    let mut parent: HashMap<&str, &str> = order.iter().map(|&n| (n, n)).collect();

    fn find<'a>(parent: &HashMap<&'a str, &'a str>, mut x: &'a str) -> &'a str {
        while let Some(&p) = parent.get(x) {
            if p == x {
                break;
            }
            x = p;
        }
        x
    }

    let mut linked: HashSet<&str> = HashSet::new();
    for lk in &analysis.links {
        if lk.kind != LinkKind::Rigid {
            continue;
        }
        let a = lk.nodes[0].0.as_str();
        let b = lk.nodes[1].0.as_str();
        linked.insert(a);
        linked.insert(b);
        let ra = find(&parent, a);
        let rb = find(&parent, b);
        if ra != rb {
            parent.insert(ra, rb);
        }
    }

    let held: HashSet<&str> = analysis
        .supports
        .iter()
        .filter(|s| fix_mask(&s.fix).iter().any(|&b| b))
        .map(|s| s.node.0.as_str())
        .collect();

    let mut groups: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for &n in &order {
        if linked.contains(n) {
            let root = find(&parent, n);
            groups.entry(root).or_default().push(n);
        }
    }

    let mut slaves = BTreeMap::new();
    for members in groups.values() {
        if members.len() <= 1 {
            continue;
        }
        let master = members
            .iter()
            .copied()
            .find(|n| held.contains(n))
            .unwrap_or(members[0]);
        for &m in members {
            if m != master {
                slaves.insert(m.to_string(), master.to_string());
            }
        }
    }
    slaves
}

/// Whether an area's joints cannot move against each other in its plane: all in one rigid diaphragm or one
/// rigid body, or all fully fixed. Its in-plane stiffness then does nothing.
fn moves_as_one(
    area: &Area,
    levels: &[(String, Vec<String>)],
    slaves: &BTreeMap<String, String>,
    fixed: &HashSet<&str>,
) -> bool {
    let all = |test: &dyn Fn(&str) -> bool| area.nodes.iter().all(|n| test(n.0.as_str()));
    let master = |n: &str| slaves.get(n).map_or(n.to_string(), String::clone);
    let first = master(area.nodes[0].0.as_str());
    all(&|n| fixed.contains(n))
        || all(&|n| master(n) == first)
        || levels
            .iter()
            .any(|(m, others)| all(&|n| n == m || others.iter().any(|o| o == n)))
}

/// `[(master_id, slave_ids)]` per rigid diaphragm and story level (OSAB's rule).
fn diaphragm_levels(analysis: &Model) -> Vec<(String, Vec<String>)> {
    let rigid_diaphs: HashSet<&str> = analysis
        .diaphragms
        .iter()
        .filter(|d| !d.semi_rigid)
        .map(|d| d.id.0.as_str())
        .collect();
    if rigid_diaphs.is_empty() {
        return Vec::new();
    }

    let mut of: HashMap<&str, &str> = HashMap::new();
    for n in &analysis.nodes {
        if let Some(d) = &n.diaphragm {
            if rigid_diaphs.contains(d.0.as_str()) {
                of.insert(n.id.0.as_str(), d.0.as_str());
            }
        }
    }
    for a in &analysis.areas {
        if let Some(d) = &a.diaphragm {
            if rigid_diaphs.contains(d.0.as_str()) {
                for n in &a.nodes {
                    of.insert(n.0.as_str(), d.0.as_str());
                }
            }
        }
    }

    let mut stories: Vec<f64> = analysis.stories.iter().map(|s| s.z).collect();
    stories.sort_by(f64::total_cmp);

    let held_lat: HashSet<&str> = analysis
        .supports
        .iter()
        .filter(|s| {
            let m = fix_mask(&s.fix);
            m[0] || m[1] || m[5]
        })
        .map(|s| s.node.0.as_str())
        .collect();

    let mut groups: BTreeMap<(&str, i64), Vec<&str>> = BTreeMap::new();
    for n in &analysis.nodes {
        let Some(&d) = of.get(n.id.0.as_str()) else {
            continue;
        };
        let level = stories
            .iter()
            .copied()
            .find(|&s| s >= n.z - 1e-9)
            .unwrap_or(n.z);
        let level_key = (level * 1e9).round() as i64;
        groups
            .entry((d, level_key))
            .or_default()
            .push(n.id.0.as_str());
    }

    let mut out = Vec::new();
    for members in groups.values() {
        if members.len() <= 1 {
            continue;
        }
        let master = members
            .iter()
            .copied()
            .find(|n| held_lat.contains(n))
            .unwrap_or(members[0]);
        let slaves: Vec<String> = members
            .iter()
            .copied()
            .filter(|&m| m != master)
            .map(str::to_string)
            .collect();
        out.push((master.to_string(), slaves));
    }
    out
}

/// Effective frame section properties after applying section and frame property modifiers.
#[derive(Clone)]
pub(crate) struct EffectiveSection {
    pub a: f64,
    pub as2: f64,
    pub as3: f64,
    pub j: f64,
    pub i22: f64,
    pub i33: f64,
}

/// `m`: the modifiers the frame's stiffness is analysed with ([`Model::stiffness_modifiers`]).
fn modified_section(sec: &Section, m: &FrameModifiers) -> EffectiveSection {
    EffectiveSection {
        a: sec.A * m.A,
        as2: sec.As2 * m.As2,
        as3: sec.As3 * m.As3,
        j: sec.J * m.J,
        i22: sec.I22 * m.I22,
        i33: sec.I33 * m.I33,
    }
}

pub(crate) fn shear_modulus(mat: &Material) -> f64 {
    mat.g
        .unwrap_or_else(|| mat.e / (2.0 * (1.0 + mat.nu.unwrap_or(0.0))))
}

/// Maps a local [`Release`] to a global 0-based DOF index if the member's corresponding local
/// axis aligns with a global axis.
fn release_global_dof(rel: Release, axes: &Axes) -> Option<usize> {
    let (row, rot) = match rel {
        Release::P => (axes[0], false),
        Release::V2 => (axes[1], false),
        Release::V3 => (axes[2], false),
        Release::T => (axes[0], true),
        Release::M2 => (axes[1], true),
        Release::M3 => (axes[2], true),
    };
    let (axis, max_abs) = row
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| a.abs().total_cmp(&b.abs()))?;
    if (max_abs.abs() - 1.0).abs() <= 1e-9 {
        Some(axis + if rot { 3 } else { 0 })
    } else {
        None
    }
}

/// Exports an OSAB [`Model`] (after meshing into its analysis model) to an OpenSeesPy script.
pub fn export(model: &Model, opts: &ExportOptions) -> Result<(String, Report), ExportError> {
    let meshed = osab_mesh::mesh(model).map_err(|e| ExportError::Mesh(e.to_string()))?;
    let expanded_cow = meshed
        .model
        .with_patterns()
        .map_err(|e| ExportError::Mesh(e.to_string()))?;
    let analysis: &Model = expanded_cow.as_ref();

    let mut report = Report::default();
    report.source.format = "opensees".into();
    report.source.program = "OpenSeesPy".into();
    report.source.units = vec![analysis.units.force.clone(), analysis.units.length.clone()];
    if !opts.stories.is_empty() {
        report.note("--stories: for SAFE text export; ignored for OpenSees");
    }

    let force_unit = analysis.units.force.as_str();
    let length_unit = analysis.units.length.as_str();

    let mut out = String::new();
    let _ = writeln!(out, "# OSAB -> OpenSees (OpenSeesPy)");
    let _ = writeln!(out, "# Units: force = {force_unit}, length = {length_unit}");
    let _ = writeln!(out, "import json");
    let _ = writeln!(out, "import math");
    let _ = writeln!(out, "from pathlib import Path");
    let _ = writeln!(out, "import openseespy.opensees as ops");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "UNITS = {{\"force\": {}, \"length\": {}}}",
        py_str(force_unit),
        py_str(length_unit)
    );
    let _ = writeln!(out);

    let mut body = String::new();
    let _ = writeln!(body, "    ops.wipe()");
    let _ = writeln!(body, "    ops.model(\"basic\", \"-ndm\", 3, \"-ndf\", 6)");
    let _ = writeln!(body);

    // Joints of the mesh (analysis) model, 1-based tags, OSAB names in comments.
    let mut node_tags: BTreeMap<String, usize> = BTreeMap::new();
    let mut node_xyz: HashMap<&str, [f64; 3]> = HashMap::new();
    let _ = writeln!(body, "    # Joints");
    for (idx, node) in analysis.nodes.iter().enumerate() {
        let tag = idx + 1;
        node_tags.insert(node.id.0.clone(), tag);
        node_xyz.insert(node.id.0.as_str(), [node.x, node.y, node.z]);
        let _ = writeln!(
            body,
            "    ops.node({tag}, {}, {}, {})  # {}",
            py_f64(node.x),
            py_f64(node.y),
            py_f64(node.z),
            node.id.0
        );
    }
    if !analysis.nodes.is_empty() {
        report.count("nodes", analysis.nodes.len());
    }
    let _ = writeln!(body);

    let mut next_node = analysis.nodes.len() + 1;
    let slaves = rigid_masters(analysis);
    let in_rigid_body: HashSet<&str> = slaves
        .keys()
        .chain(slaves.values())
        .map(String::as_str)
        .collect();
    let mut needs_transformation = !slaves.is_empty();

    // Collect joint springs by node id (global axes).
    let mut joint_springs: BTreeMap<&str, [f64; 6]> = BTreeMap::new();
    for s in &analysis.springs {
        let arr = s.as_array();
        if arr.iter().any(|&v| v > 0.0) {
            let entry = joint_springs.entry(s.node.0.as_str()).or_insert([0.0; 6]);
            for i in 0..6 {
                entry[i] += arr[i];
            }
        }
    }

    let area_secs: HashMap<&str, &AreaSection> = analysis
        .area_sections
        .iter()
        .map(|s| (s.id.0.as_str(), s))
        .collect();

    // Track which nodes have rotational stiffness (frame, non-membrane shell, rigid link) or any attachment.
    let mut framed: HashSet<&str> = HashSet::new();
    let mut attached: HashSet<&str> = HashSet::new();
    for f in &analysis.frames {
        if f.section.is_empty() {
            continue;
        }
        for n in &f.nodes {
            attached.insert(n.0.as_str());
            if f.kind == FrameKind::Frame {
                framed.insert(n.0.as_str());
            }
        }
    }
    for a in &analysis.areas {
        let is_membrane = area_secs
            .get(a.section.0.as_str())
            .is_some_and(|s| s.kind == ShellType::Membrane);
        if is_membrane {
            continue;
        }
        for n in &a.nodes {
            attached.insert(n.0.as_str());
            framed.insert(n.0.as_str());
        }
    }
    for &nid in joint_springs.keys() {
        attached.insert(nid);
    }
    for &nid in &in_rigid_body {
        attached.insert(nid);
        framed.insert(nid);
    }

    // Restraints: dimension-level inactive DOFs (excluding rigid-link slaves), explicit supports,
    // and rotational/unattached DOFs.
    let mut restraints: BTreeMap<usize, [bool; 6]> = BTreeMap::new();
    let inactive = analysis.dimension.inactive();
    if !inactive.is_empty() {
        let mut base = [false; 6];
        for &d in inactive {
            base[d] = true;
        }
        for (nid, &tag) in &node_tags {
            if !slaves.contains_key(nid) {
                restraints.insert(tag, base);
            }
        }
    }
    let mut user_supports: BTreeMap<String, [bool; 6]> = BTreeMap::new();
    for sup in &analysis.supports {
        if let Some(&tag) = node_tags.get(&sup.node.0) {
            let add = fix_mask(&sup.fix);
            let entry = restraints.entry(tag).or_insert([false; 6]);
            let u_entry = user_supports
                .entry(sup.node.0.clone())
                .or_insert([false; 6]);
            for i in 0..6 {
                entry[i] |= add[i];
                u_entry[i] |= add[i];
            }
        }
    }
    for node in &analysis.nodes {
        let tag = node_tags[&node.id.0];
        let nid = node.id.0.as_str();
        if !attached.contains(nid) {
            restraints.insert(tag, [true; 6]);
        } else if !framed.contains(nid) {
            let sp = joint_springs.get(nid).copied().unwrap_or([0.0; 6]);
            let entry = restraints.entry(tag).or_insert([false; 6]);
            for d in 3..6 {
                if sp[d] <= 0.0 {
                    entry[d] = true;
                }
            }
        }
    }

    let _ = writeln!(body, "    # Restraints");
    let mut restrained_count = 0usize;
    for (node, tag) in analysis.nodes.iter().zip(1usize..) {
        if let Some(mask) = restraints.get(&tag) {
            if mask.iter().any(|&b| b) {
                restrained_count += 1;
                let _ = writeln!(
                    body,
                    "    ops.fix({tag}, {}, {}, {}, {}, {}, {})  # {}",
                    usize::from(mask[0]),
                    usize::from(mask[1]),
                    usize::from(mask[2]),
                    usize::from(mask[3]),
                    usize::from(mask[4]),
                    usize::from(mask[5]),
                    node.id.0
                );
            }
        }
    }
    if restrained_count > 0 {
        report.count("supports", restrained_count);
    }
    let _ = writeln!(body);

    // Springs: joint springs (global zeroLength to fixed ground nodes), plus line and area
    // springs lumped at element joints (oriented zeroLength to fixed ground nodes).
    let mut next_ground_node = 900_000usize;
    let mut next_spring_mat = 800_000usize;
    let mut next_spring_ele = 700_000usize;
    let mut spring_count = 0usize;
    let mut spring_grounds: BTreeMap<String, Vec<usize>> = BTreeMap::new();

    let mut emit_zero_length_spring = |buf: &mut String,
                                       nid: &str,
                                       pos: [f64; 3],
                                       stiff: &[(usize, f64)],
                                       orient: Option<([f64; 3], [f64; 3])>,
                                       label: &str| {
        if stiff.is_empty() {
            return;
        }
        let g = next_ground_node;
        next_ground_node += 1;
        spring_grounds.entry(nid.to_string()).or_default().push(g);
        let _ = writeln!(
            buf,
            "    ops.node({g}, {}, {}, {})  # {label} ground",
            py_f64(pos[0]),
            py_f64(pos[1]),
            py_f64(pos[2])
        );
        let _ = writeln!(buf, "    ops.fix({g}, 1, 1, 1, 1, 1, 1)");
        let mut mat_tags = Vec::with_capacity(stiff.len());
        let mut dir_tags = Vec::with_capacity(stiff.len());
        for &(dir, k) in stiff {
            let mt = next_spring_mat;
            next_spring_mat += 1;
            let _ = writeln!(
                buf,
                "    ops.uniaxialMaterial(\"Elastic\", {mt}, {})",
                py_f64(k)
            );
            mat_tags.push(mt.to_string());
            dir_tags.push(dir.to_string());
        }
        let et = next_spring_ele;
        next_spring_ele += 1;
        let orient_str = if let Some((x_vec, y_vec)) = orient {
            let x = clean_unit(x_vec);
            let y = clean_unit(y_vec);
            format!(
                ", \"-orient\", {}, {}, {}, {}, {}, {}",
                py_f64(x[0]),
                py_f64(x[1]),
                py_f64(x[2]),
                py_f64(y[0]),
                py_f64(y[1]),
                py_f64(y[2])
            )
        } else {
            String::new()
        };
        let _ = writeln!(
            buf,
            "    ops.element(\"zeroLength\", {et}, {g}, {}, \"-mat\", {}, \"-dir\", {}{orient_str})  # {label}",
            node_tags[nid],
            mat_tags.join(", "),
            dir_tags.join(", ")
        );
        spring_count += 1;
    };

    let line_spring_props: HashMap<&str, &LineSpringProp> = analysis
        .line_spring_props
        .iter()
        .map(|p| (p.id.0.as_str(), p))
        .collect();
    let area_spring_props: HashMap<&str, &AreaSpringProp> = analysis
        .area_spring_props
        .iter()
        .map(|p| (p.id.0.as_str(), p))
        .collect();

    let has_any_springs = !joint_springs.is_empty()
        || analysis.frames.iter().any(|f| f.line_spring.is_some())
        || analysis.areas.iter().any(|a| a.area_spring.is_some());
    if has_any_springs {
        let _ = writeln!(body, "    # Springs");
        for (&nid, &kv) in &joint_springs {
            let stiff: Vec<(usize, f64)> = kv
                .iter()
                .enumerate()
                .filter(|(_, &k)| k > 0.0)
                .map(|(d, &k)| (d + 1, k))
                .collect();
            emit_zero_length_spring(
                &mut body,
                nid,
                node_xyz[nid],
                &stiff,
                None,
                &format!("spring {nid}"),
            );
        }
        for frame in &analysis.frames {
            let Some(pid) = &frame.line_spring else {
                continue;
            };
            let Some(&prop) = line_spring_props.get(pid.0.as_str()) else {
                continue;
            };
            let xi = node_xyz[frame.nodes[0].0.as_str()];
            let xj = node_xyz[frame.nodes[1].0.as_str()];
            let half = 0.5 * dist3(xi, xj);
            let axes = local_axes(xi, xj, frame.angle);
            let stiff: Vec<(usize, f64)> = [
                (1, prop.u1 * half),
                (2, prop.u2 * half),
                (3, prop.u3 * half),
                (4, prop.r1 * half),
            ]
            .into_iter()
            .filter(|(_, k)| *k > 0.0)
            .collect();
            for n in &frame.nodes {
                emit_zero_length_spring(
                    &mut body,
                    n.0.as_str(),
                    node_xyz[n.0.as_str()],
                    &stiff,
                    Some((axes[0], axes[1])),
                    &format!("line spring {} @ {}", frame.id.0, n.0),
                );
            }
        }
        for area in &analysis.areas {
            let Some(pid) = &area.area_spring else {
                continue;
            };
            let Some(&prop) = area_spring_props.get(pid.0.as_str()) else {
                continue;
            };
            let pts: Vec<[f64; 3]> = area.nodes.iter().map(|n| node_xyz[n.0.as_str()]).collect();
            let shares = corner_area_shares(&pts);
            let axes = area_axes(&pts, area.angle);
            for (n, share) in area.nodes.iter().zip(shares) {
                let stiff: Vec<(usize, f64)> = [
                    (1, prop.u1 * share),
                    (2, prop.u2 * share),
                    (3, prop.u3 * share),
                ]
                .into_iter()
                .filter(|(_, k)| *k > 0.0)
                .collect();
                emit_zero_length_spring(
                    &mut body,
                    n.0.as_str(),
                    node_xyz[n.0.as_str()],
                    &stiff,
                    Some((axes[0], axes[1])),
                    &format!("area spring {} @ {}", area.id.0, n.0),
                );
            }
        }
        let _ = writeln!(body);
    }
    if spring_count > 0 {
        report.count("springs", spring_count);
    }

    // Rigid links.
    if !slaves.is_empty() {
        let _ = writeln!(body, "    # Rigid links");
        for (slave, master) in &slaves {
            let _ = writeln!(
                body,
                "    ops.rigidLink(\"beam\", {}, {})  # {master} -> {slave}",
                node_tags[master], node_tags[slave]
            );
        }
        let _ = writeln!(body);
        report.count("rigid_links", slaves.len());
    }
    let linear_links = analysis
        .links
        .iter()
        .filter(|l| l.kind == LinkKind::Linear)
        .count();
    if linear_links > 0 {
        report.not_written(
            "links (linear)",
            "linear links are not written by OpenSees export",
            linear_links,
        );
    }

    // Rigid diaphragms.
    let diaphragms = diaphragm_levels(analysis);
    if !diaphragms.is_empty() {
        needs_transformation = true;
        let _ = writeln!(body, "    # Rigid diaphragms");
        for (master, members) in &diaphragms {
            let m_tag = node_tags[master];
            let s_tags: Vec<String> = members.iter().map(|s| node_tags[s].to_string()).collect();
            let _ = writeln!(
                body,
                "    ops.rigidDiaphragm(3, {m_tag}, {})  # master {master}",
                s_tags.join(", ")
            );
        }
        let _ = writeln!(body);
        report.count("diaphragms", diaphragms.len());
    }

    // Materials, sections, and frames (with end offsets, insertion points, and end releases).
    let mats: HashMap<&str, &Material> = analysis
        .materials
        .iter()
        .map(|m| (m.id.0.as_str(), m))
        .collect();
    let secs: HashMap<&str, &Section> = analysis
        .sections
        .iter()
        .map(|s| (s.id.0.as_str(), s))
        .collect();
    let all_offsets = analysis.end_offsets();

    let mut frame_infos: Vec<FrameInfo> = Vec::new();
    let mut rigid_zone_links: Vec<(usize, usize, bool, [f64; 3])> = Vec::new();
    let mut written_frames = 0usize;
    let mut nonprismatic_count = 0usize;
    let mut i23_count = 0usize;
    let mut uneven_zone_count = 0usize;
    let mut skewed_release_count = 0usize;

    let _ = writeln!(body, "    # Frames and trusses");
    for (idx, frame) in analysis.frames.iter().enumerate() {
        if frame.section.is_empty() {
            continue;
        }
        let Some(&mat) = mats.get(frame.material.0.as_str()) else {
            continue;
        };
        let Some(&sec) = secs.get(frame.section.0.as_str()) else {
            continue;
        };
        if sec.nonprismatic.is_some() {
            nonprismatic_count += 1;
            continue;
        }
        if sec.I23 != 0.0 {
            i23_count += 1;
        }

        let orig_tag_i = node_tags[&frame.nodes[0].0];
        let orig_tag_j = node_tags[&frame.nodes[1].0];
        let mut tag_i = orig_tag_i;
        let mut tag_j = orig_tag_j;
        let xi = node_xyz[frame.nodes[0].0.as_str()];
        let xj = node_xyz[frame.nodes[1].0.as_str()];
        let len = dist3(xi, xj);
        let axes = local_axes(xi, xj, frame.angle);
        let full = modified_section(sec, &analysis.stiffness_modifiers(frame));
        let mut eff = full.clone();
        let e = mat.e;
        let g = shear_modulus(mat);
        let ele_tag = idx + 1;
        let [oi, oj] = all_offsets[idx];
        // Each end's rigid length in the 1-2 and 1-3 planes, as in the solver: a release in a plane makes
        // the whole offset rigid in it. One element has one rigid length: the longer one.
        let zone = |rels: &[Release], off: f64| {
            let in_plane = |plane: [Release; 2]| {
                if rels.iter().any(|r| plane.contains(r)) {
                    off
                } else {
                    frame.rigid_zone * off
                }
            };
            let z = [
                in_plane([Release::V2, Release::M3]),
                in_plane([Release::V3, Release::M2]),
            ];
            (z[0].max(z[1]), z[0] != z[1])
        };
        let ((ri, uneven_i), (rj, uneven_j)) = if frame.kind == FrameKind::Frame {
            (zone(&frame.releases.i, oi), zone(&frame.releases.j, oj))
        } else {
            ((0.0, false), (0.0, false))
        };
        if (uneven_i || uneven_j) && analysis.dimension != Dimension::TwoD {
            uneven_zone_count += 1;
        }
        let [gi, gj] = analysis.frame_arms(frame, xi, xj).unwrap_or_default();
        let has_ins = norm3(gi) > 1e-12 || norm3(gj) > 1e-12;
        let timo = frame.kind == FrameKind::Frame && (eff.as2 > 0.0 || eff.as3 > 0.0);

        match frame.kind {
            FrameKind::Truss => {
                let _ = writeln!(
                    body,
                    "    ops.uniaxialMaterial(\"Elastic\", {ele_tag}, {})  # {} ({})",
                    py_f64(e),
                    frame.id.0,
                    mat.id.0
                );
                let _ = writeln!(
                    body,
                    "    ops.element(\"Truss\", {ele_tag}, {tag_i}, {tag_j}, {}, {ele_tag})  # {}",
                    py_f64(eff.a),
                    frame.id.0
                );
            }
            FrameKind::Frame => {
                if ri > 0.0 || rj > 0.0 {
                    let scale = ((len - ri - rj) / len).max(1e-9);
                    eff.a *= scale;
                    eff.j *= scale;
                }

                let use_rigid_links_for_ins = has_ins && (timo || ri > 0.0 || rj > 0.0);
                let mut pi = xi;
                let mut pj = xj;
                if ri > 0.0 || (use_rigid_links_for_ins && norm3(gi) > 1e-12) {
                    needs_transformation = true;
                    let arm = if use_rigid_links_for_ins {
                        add3(gi, scale3(axes[0], ri))
                    } else {
                        scale3(axes[0], ri)
                    };
                    pi = add3(xi, arm);
                    let zn = next_node;
                    next_node += 1;
                    let _ = writeln!(
                        body,
                        "    ops.node({zn}, {}, {}, {})  # {} end-i offset",
                        py_f64(pi[0]),
                        py_f64(pi[1]),
                        py_f64(pi[2]),
                        frame.id.0
                    );
                    let _ = writeln!(
                        body,
                        "    ops.rigidLink(\"beam\", {tag_i}, {zn})  # {}",
                        frame.id.0
                    );
                    rigid_zone_links.push((tag_i, ele_tag, true, arm));
                    tag_i = zn;
                }
                if rj > 0.0 || (use_rigid_links_for_ins && norm3(gj) > 1e-12) {
                    needs_transformation = true;
                    let arm = if use_rigid_links_for_ins {
                        add3(gj, scale3(axes[0], -rj))
                    } else {
                        scale3(axes[0], -rj)
                    };
                    pj = add3(xj, arm);
                    let zn = next_node;
                    next_node += 1;
                    let _ = writeln!(
                        body,
                        "    ops.node({zn}, {}, {}, {})  # {} end-j offset",
                        py_f64(pj[0]),
                        py_f64(pj[1]),
                        py_f64(pj[2]),
                        frame.id.0
                    );
                    let _ = writeln!(
                        body,
                        "    ops.rigidLink(\"beam\", {tag_j}, {zn})  # {}",
                        frame.id.0
                    );
                    rigid_zone_links.push((tag_j, ele_tag, false, arm));
                    tag_j = zn;
                }

                let mut rel_flags = String::new();
                if !timo {
                    let code_z = (if frame.releases.i.contains(&Release::M3) {
                        1
                    } else {
                        0
                    }) | (if frame.releases.j.contains(&Release::M3) {
                        2
                    } else {
                        0
                    });
                    let code_y = (if frame.releases.i.contains(&Release::M2) {
                        1
                    } else {
                        0
                    }) | (if frame.releases.j.contains(&Release::M2) {
                        2
                    } else {
                        0
                    });
                    if code_z != 0 {
                        let _ = write!(rel_flags, ", \"-releasez\", {code_z}");
                    }
                    if code_y != 0 {
                        let _ = write!(rel_flags, ", \"-releasey\", {code_y}");
                    }
                }

                let mut apply_equal_dof_releases =
                    |rels: &[Release], end_tag: &mut usize, pos: [f64; 3], end_label: &str| {
                        let other: Vec<Release> = rels
                            .iter()
                            .copied()
                            .filter(|r| timo || !matches!(r, Release::M2 | Release::M3))
                            .collect();
                        if other.is_empty() {
                            return;
                        }
                        let mut released_dofs: Vec<usize> = Vec::new();
                        for r in other {
                            if let Some(d) = release_global_dof(r, &axes) {
                                released_dofs.push(d);
                            } else {
                                skewed_release_count += 1;
                            }
                        }
                        if released_dofs.is_empty() {
                            return;
                        }
                        needs_transformation = true;
                        let rn = next_node;
                        next_node += 1;
                        let _ = writeln!(
                            body,
                            "    ops.node({rn}, {}, {}, {})  # {} {end_label} release",
                            py_f64(pos[0]),
                            py_f64(pos[1]),
                            py_f64(pos[2]),
                            frame.id.0
                        );
                        let kept: Vec<String> = (0..6)
                            .filter(|d| !released_dofs.contains(d))
                            .map(|d| (d + 1).to_string())
                            .collect();
                        let _ = writeln!(
                            body,
                            "    ops.equalDOF({}, {rn}, {})  # {}",
                            *end_tag,
                            kept.join(", "),
                            frame.id.0
                        );
                        *end_tag = rn;
                    };

                apply_equal_dof_releases(&frame.releases.i, &mut tag_i, pi, "end-i");
                apply_equal_dof_releases(&frame.releases.j, &mut tag_j, pj, "end-j");

                let vz = clean_unit(axes[2]);
                if has_ins && !use_rigid_links_for_ins {
                    let _ = writeln!(
                        body,
                        "    ops.geomTransf(\"Linear\", {ele_tag}, {}, {}, {}, \"-jntOffset\", {}, {}, {}, {}, {}, {})  # {}",
                        py_f64(vz[0]),
                        py_f64(vz[1]),
                        py_f64(vz[2]),
                        py_f64(gi[0]),
                        py_f64(gi[1]),
                        py_f64(gi[2]),
                        py_f64(gj[0]),
                        py_f64(gj[1]),
                        py_f64(gj[2]),
                        frame.id.0
                    );
                } else {
                    let _ = writeln!(
                        body,
                        "    ops.geomTransf(\"Linear\", {ele_tag}, {}, {}, {})  # {}",
                        py_f64(vz[0]),
                        py_f64(vz[1]),
                        py_f64(vz[2]),
                        frame.id.0
                    );
                }

                if timo {
                    let avy = if eff.as2 > 0.0 { eff.as2 } else { 1e10 };
                    let avz = if eff.as3 > 0.0 { eff.as3 } else { 1e10 };
                    let _ = writeln!(
                        body,
                        "    ops.element(\"ElasticTimoshenkoBeam\", {ele_tag}, {tag_i}, {tag_j}, {}, {}, {}, {}, {}, {}, {}, {}, {ele_tag})  # {}",
                        py_f64(e),
                        py_f64(g),
                        py_f64(eff.a),
                        py_f64(eff.j),
                        py_f64(eff.i22),
                        py_f64(eff.i33),
                        py_f64(avy),
                        py_f64(avz),
                        frame.id.0
                    );
                } else {
                    let _ = writeln!(
                        body,
                        "    ops.element(\"elasticBeamColumn\", {ele_tag}, {tag_i}, {tag_j}, {}, {}, {}, {}, {}, {}, {ele_tag}{rel_flags})  # {}",
                        py_f64(eff.a),
                        py_f64(e),
                        py_f64(g),
                        py_f64(eff.j),
                        py_f64(eff.i22),
                        py_f64(eff.i33),
                        frame.id.0
                    );
                }
            }
        }

        frame_infos.push(FrameInfo {
            id: frame.id.0.clone(),
            ele_tag,
            tag_i: orig_tag_i,
            tag_j: orig_tag_j,
            kind: frame.kind,
            len,
            axes,
            timo,
            has_insertion: has_ins,
            has_releases: !frame.releases.is_none(),
            offsets: [oi, oj],
            rel: frame.releases.mask(),
            arms: [gi, gj],
            props: frame_props(frame, mat, &full, len, [oi, oj], ri, rj),
        });
        written_frames += 1;
    }

    // Shells (thin and thick on mesh elements; membrane floors omitted so transferred beam loads act).
    let mut shell_sec_tags: BTreeMap<String, usize> = BTreeMap::new();
    let mut written_shells: HashSet<String> = HashSet::new();
    let mut membrane_count = 0usize;
    let mut area_mod_count = 0usize;
    let mut warped_quad_count = 0usize;
    let mut orthotropic_count = 0usize;
    let mut offset_area_count = 0usize;
    let mut simplified_count = 0usize;
    let mut membrane_stiffness_count = 0usize;
    let mut wall_poisson_count = 0usize;
    let mut drilling_off_count = 0usize;
    let mut wall_corners: HashSet<&str> = HashSet::new();
    let mut next_shell_sec = 600_000usize;
    let mut next_shell_ele = 500_000usize;

    if !analysis.areas.is_empty() {
        let levels = diaphragm_levels(analysis);
        let fully_fixed: HashSet<&str> = analysis
            .supports
            .iter()
            .filter(|s| fix_mask(&s.fix).iter().all(|&b| b))
            .map(|s| s.node.0.as_str())
            .collect();
        let mut shell_lines = String::new();
        for area in &analysis.areas {
            let Some(&asec) = area_secs.get(area.section.0.as_str()) else {
                continue;
            };
            let pts: Vec<[f64; 3]> = area.nodes.iter().map(|n| node_xyz[n.0.as_str()]).collect();
            let wall = is_wall_area(&pts, analysis.wall_slope());
            if asec.kind == ShellType::Membrane {
                membrane_count += 1;
                if wall || !moves_as_one(area, &levels, &slaves, &fully_fixed) {
                    membrane_stiffness_count += 1;
                }
                continue;
            }
            let Some(&mat) = mats.get(asec.material.0.as_str()) else {
                continue;
            };
            if wall && analysis.wall_poisson == WallPoisson::Off && mat.poisson() != 0.0 {
                wall_poisson_count += 1;
            }
            if analysis.drilling_stiffness == DrillingStiffness::Off {
                drilling_off_count += 1;
            } else if wall && area.nodes.len() == 4 {
                wall_corners.extend(area.nodes.iter().map(|n| n.0.as_str()));
            }
            if is_warped_quad(&pts) {
                warped_quad_count += 1;
            }
            if mat.orthotropic.is_some() {
                orthotropic_count += 1;
            }
            let axis3 = area_axes(&pts, area.angle)[2];
            if analysis.area_arm(area, axis3).is_some() {
                offset_area_count += 1;
            }
            let simplified = if wall {
                analysis.wall_element == WallElement::Simplified
            } else {
                analysis.slab_element == SlabElement::Simplified
            };
            if simplified {
                simplified_count += 1;
            }
            if has_stiffness_modifiers(&asec.modifiers) || has_stiffness_modifiers(&area.modifiers)
            {
                area_mod_count += 1;
            }
            let sec_tag = if let Some(&t) = shell_sec_tags.get(&asec.id.0) {
                t
            } else {
                let t = next_shell_sec;
                next_shell_sec += 1;
                shell_sec_tags.insert(asec.id.0.clone(), t);
                let nu = mat.poisson();
                let _ = writeln!(
                    shell_lines,
                    "    ops.section(\"ElasticMembranePlateSection\", {t}, {}, {}, {}, 0.0)  # {}",
                    py_f64(mat.e),
                    py_f64(nu),
                    py_f64(asec.thickness),
                    asec.id.0
                );
                t
            };
            let et = next_shell_ele;
            next_shell_ele += 1;
            let n_tags: Vec<String> = area
                .nodes
                .iter()
                .map(|n| node_tags[&n.0].to_string())
                .collect();
            let elem_name = match (asec.kind, area.nodes.len()) {
                (ShellType::ShellThick, 4) => "ShellMITC4",
                (_, 4) => "ShellDKGQ",
                (_, 3) => "ShellDKGT",
                _ => continue,
            };
            let _ = writeln!(
                shell_lines,
                "    ops.element(\"{elem_name}\", {et}, {}, {sec_tag})  # {}",
                n_tags.join(", "),
                area.id.0
            );
            written_shells.insert(area.id.0.clone());
        }
        if !shell_lines.is_empty() {
            let _ = writeln!(body);
            let _ = writeln!(body, "    # Shells");
            body.push_str(&shell_lines);
        }
    }

    if !written_shells.is_empty() {
        report.count("areas", written_shells.len());
        report.note(
            "shells: OpenSees shell elements (ShellDKGQ/ShellDKGT/ShellMITC4) use a different membrane formulation than OSAB",
        );
    }
    let frame_ends: HashSet<&str> = analysis
        .frames
        .iter()
        .filter(|f| !f.section.is_empty())
        .flat_map(|f| f.nodes.iter().map(|n| n.0.as_str()))
        .collect();
    let frames_at_walls = wall_corners.intersection(&frame_ends).count();
    if frames_at_walls > 0 {
        report.note(format!(
            "frames meeting walls: at {frames_at_walls} joint(s) the OpenSees shell holds the frame's rotation in the wall's plane otherwise than OSAB: end moments there are not comparable"
        ));
    }
    if membrane_count > 0 {
        report.note(format!(
            "membrane floors: {membrane_count} membrane area(s) not written as shell elements (OSAB's transferred loads on beams are written)"
        ));
    }
    if area_mod_count > 0 {
        report.not_written(
            "areas[].modifiers",
            "area stiffness modifiers are not written by OpenSees export",
            area_mod_count,
        );
    }
    if warped_quad_count > 0 {
        report.not_written(
            "areas (warped quads)",
            "warped quad shells are not accurately represented by planar OpenSees shells",
            warped_quad_count,
        );
    }

    for (what, why, count) in [
        (
            "materials[].orthotropic",
            "orthotropic shell materials are not written by OpenSees export",
            orthotropic_count,
        ),
        (
            "areas[].insertion",
            "area insertion points that move the stiffness are not written by OpenSees export",
            offset_area_count,
        ),
        (
            "wall_element, slab_element",
            "simplified wall and slab elements are not written by OpenSees export",
            simplified_count,
        ),
        (
            "areas (membrane)",
            "the in-plane stiffness of membrane walls, and of membrane floors not held by one rigid diaphragm, is not written by OpenSees export",
            membrane_stiffness_count,
        ),
        (
            "wall_poisson",
            "walls without Poisson coupling are not written by OpenSees export",
            wall_poisson_count,
        ),
        (
            "drilling_stiffness",
            "shells without drilling stiffness are not written by OpenSees export",
            drilling_off_count,
        ),
    ] {
        if count > 0 {
            report.not_written(what, why, count);
        }
    }
    // A case is written whole or not at all: any stiffness left out leaves out the cases.
    let incomplete = area_mod_count
        + warped_quad_count
        + orthotropic_count
        + offset_area_count
        + simplified_count
        + membrane_stiffness_count
        + wall_poisson_count
        + drilling_off_count
        + nonprismatic_count
        + i23_count
        + skewed_release_count
        + linear_links
        + analysis.edge_constraints.len()
        > 0;

    let constraints_handler = if needs_transformation {
        "Transformation"
    } else {
        "Plain"
    };
    let _ = writeln!(out, "CONSTRAINTS = {}", py_str(constraints_handler));
    let _ = writeln!(out, "NODES = [");
    for (idx, node) in analysis.nodes.iter().enumerate() {
        let _ = writeln!(out, "    ({}, {}),", idx + 1, py_str(&node.id.0));
    }
    let _ = writeln!(out, "]");
    let _ = writeln!(out, "SUPPORTS = {{");
    for (nid, mask) in &user_supports {
        let _ = writeln!(
            out,
            "    {}: [{}, {}, {}, {}, {}, {}],",
            py_str(nid),
            usize::from(mask[0]),
            usize::from(mask[1]),
            usize::from(mask[2]),
            usize::from(mask[3]),
            usize::from(mask[4]),
            usize::from(mask[5])
        );
    }
    let _ = writeln!(out, "}}");
    let _ = writeln!(out, "SPRING_GROUND = {{");
    for (nid, gs) in &spring_grounds {
        let tags: Vec<String> = gs.iter().map(usize::to_string).collect();
        let _ = writeln!(out, "    {}: [{}],", py_str(nid), tags.join(", "));
    }
    let _ = writeln!(out, "}}");
    let _ = writeln!(out, "RIGID_ZONE_LINKS = [");
    for (jtag, etag, is_i, arm) in &rigid_zone_links {
        let _ = writeln!(
            out,
            "    ({jtag}, {etag}, {}, [{}, {}, {}]),",
            if *is_i { "True" } else { "False" },
            py_f64(arm[0]),
            py_f64(arm[1]),
            py_f64(arm[2])
        );
    }
    let _ = writeln!(out, "]");
    let _ = writeln!(out, "FRAMES = [");
    for fi in &frame_infos {
        let kind_str = match fi.kind {
            FrameKind::Frame => "frame",
            FrameKind::Truss => "truss",
        };
        let _ = writeln!(
            out,
            "    ({}, {}, {}),",
            fi.ele_tag,
            py_str(&fi.id),
            py_str(kind_str)
        );
    }
    let _ = writeln!(out, "]");
    let _ = writeln!(out);
    let _ = writeln!(out, "def build_model():");
    out.push_str(&body);
    let _ = writeln!(out);

    let written_cases = write_static_cases(
        &mut out,
        analysis,
        &node_tags,
        &node_xyz,
        &frame_infos,
        &written_shells,
        incomplete,
        &mut report,
    );

    let _ = writeln!(out, "def _cross3(a, b):");
    let _ = writeln!(
        out,
        "    return [a[1]*b[2] - a[2]*b[1], a[2]*b[0] - a[0]*b[2], a[0]*b[1] - a[1]*b[0]]"
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "def collect_static(case_id):");
    let _ = writeln!(out, "    displacements = {{}}");
    let _ = writeln!(out, "    for tag, nid in NODES:");
    let _ = writeln!(out, "        u = ops.nodeDisp(tag)");
    let _ = writeln!(
        out,
        "        displacements[nid] = {{\"ux\": u[0], \"uy\": u[1], \"uz\": u[2], \"rx\": u[3], \"ry\": u[4], \"rz\": u[5]}}"
    );
    let _ = writeln!(out, "    through = {{}}");
    let _ = writeln!(out, "    for jtag, etag, is_i, arm in RIGID_ZONE_LINKS:");
    let _ = writeln!(out, "        gf = ops.eleResponse(etag, \"globalForce\")");
    let _ = writeln!(out, "        f = gf[0:6] if is_i else gf[6:12]");
    let _ = writeln!(out, "        m_arm = _cross3(arm, f[0:3])");
    let _ = writeln!(out, "        cur = through.get(jtag, [0.0]*6)");
    let _ = writeln!(
        out,
        "        through[jtag] = [cur[k] + f[k] + (m_arm[k-3] if k >= 3 else 0.0) for k in range(6)]"
    );
    let _ = writeln!(out, "    reactions = {{}}");
    let _ = writeln!(out, "    for tag, nid in NODES:");
    let _ = writeln!(
        out,
        "        if nid not in SUPPORTS and nid not in SPRING_GROUND:"
    );
    let _ = writeln!(out, "            continue");
    let _ = writeln!(out, "        r_raw = ops.nodeReaction(tag)");
    let _ = writeln!(out, "        t_add = through.get(tag, [0.0]*6)");
    let _ = writeln!(out, "        r = [r_raw[k] + t_add[k] for k in range(6)]");
    let _ = writeln!(
        out,
        "        rg = [sum(ops.nodeReaction(g)[k] for g in SPRING_GROUND.get(nid, [])) for k in range(6)]"
    );
    let _ = writeln!(out, "        sup = SUPPORTS.get(nid, [0]*6)");
    let _ = writeln!(
        out,
        "        vals = [r[k] if sup[k] else (rg[k] if nid in SPRING_GROUND else 0.0) for k in range(6)]"
    );
    let _ = writeln!(
        out,
        "        reactions[nid] = {{\"fx\": vals[0], \"fy\": vals[1], \"fz\": vals[2], \"mx\": vals[3], \"my\": vals[4], \"mz\": vals[5]}}"
    );
    let _ = writeln!(out, "    frame_forces = {{}}");
    let _ = writeln!(out, "    case_fef = FIXED_END.get(case_id, {{}})");
    let _ = writeln!(out, "    for etag, fid, kind in FRAMES:");
    let _ = writeln!(out, "        if kind == \"truss\":");
    let _ = writeln!(
        out,
        "            n = ops.eleResponse(etag, \"axialForce\")[0]"
    );
    let _ = writeln!(
        out,
        "            end = {{\"P\": n, \"V2\": 0.0, \"V3\": 0.0, \"T\": 0.0, \"M2\": 0.0, \"M3\": 0.0}}"
    );
    let _ = writeln!(
        out,
        "            frame_forces[fid] = {{\"i\": dict(end), \"j\": dict(end)}}"
    );
    let _ = writeln!(out, "            continue");
    let _ = writeln!(
        out,
        "        lf = list(ops.eleResponse(etag, \"localForce\"))"
    );
    // From the element's ends to the clear-length ends, where the forces are reported.
    for line in [
        "        si, sj = FACE_ARMS.get(fid, (0.0, 0.0))",
        "        lf[5] -= si*lf[1]",
        "        lf[4] += si*lf[2]",
        "        lf[11] += sj*lf[7]",
        "        lf[10] -= sj*lf[8]",
    ] {
        let _ = writeln!(out, "{line}");
    }
    let _ = writeln!(out, "        fef = case_fef.get(fid)");
    let _ = writeln!(out, "        if fef is not None:");
    let _ = writeln!(out, "            lf = [lf[k] + fef[k] for k in range(12)]");
    let _ = writeln!(
        out,
        "        at_i = {{\"P\": -lf[0], \"V2\": -lf[1], \"V3\": -lf[2], \"T\": -lf[3], \"M2\": lf[4], \"M3\": -lf[5]}}"
    );
    let _ = writeln!(
        out,
        "        at_j = {{\"P\": lf[6], \"V2\": lf[7], \"V3\": lf[8], \"T\": lf[9], \"M2\": -lf[10], \"M3\": lf[11]}}"
    );
    let _ = writeln!(
        out,
        "        frame_forces[fid] = {{\"i\": at_i, \"j\": at_j}}"
    );
    let _ = writeln!(
        out,
        "    return {{\"displacements\": displacements, \"reactions\": reactions, \"frame_forces\": frame_forces}}"
    );
    let _ = writeln!(out);

    if !written_cases.is_empty() {
        let _ = writeln!(out, "def run_static_case(case_id, apply_loads):");
        let _ = writeln!(out, "    build_model()");
        let _ = writeln!(out, "    ops.timeSeries(\"Constant\", 1)");
        let _ = writeln!(out, "    ops.pattern(\"Plain\", 1, 1)");
        let _ = writeln!(out, "    apply_loads()");
        let _ = writeln!(out, "    ops.system(\"BandGeneral\")");
        let _ = writeln!(out, "    ops.numberer(\"RCM\")");
        let _ = writeln!(out, "    ops.constraints(CONSTRAINTS)");
        let _ = writeln!(out, "    ops.integrator(\"LoadControl\", 1.0)");
        let _ = writeln!(out, "    ops.algorithm(\"Linear\")");
        let _ = writeln!(out, "    ops.analysis(\"Static\")");
        let _ = writeln!(out, "    if ops.analyze(1) != 0:");
        let _ = writeln!(
            out,
            "        raise RuntimeError(f\"OpenSees static analysis failed for case {{case_id}}\")"
        );
        let _ = writeln!(out, "    ops.reactions()");
        let _ = writeln!(out, "    return collect_static(case_id)");
        let _ = writeln!(out);
    }

    let modal_plans = modal::plan_modals(analysis, &slaves, &diaphragms, incomplete, &mut report);
    modal::write_modal_section(&mut out, &modal_plans);

    let _ = writeln!(out, "def main():");
    let _ = writeln!(out, "    results = {{\"units\": UNITS, \"cases\": {{}}}}");
    if !written_cases.is_empty() {
        let _ = writeln!(out, "    for _cid, _apply in STATIC_CASES:");
        let _ = writeln!(
            out,
            "        results[\"cases\"][_cid] = run_static_case(_cid, _apply)"
        );
    }
    if !modal_plans.is_empty() {
        let _ = writeln!(out, "    for _mc in MODAL_CASES:");
        let _ = writeln!(
            out,
            "        _mres = run_modal(_mc[\"masses\"], _mc[\"modes\"])"
        );
        let _ = writeln!(out, "        if _mc[\"default\"]:");
        let _ = writeln!(out, "            results[\"modal\"] = _mres");
        let _ = writeln!(out, "        else:");
        let _ = writeln!(
            out,
            "            results.setdefault(\"modal_cases\", {{}})[_mc[\"id\"]] = _mres"
        );
    }
    if written_cases.is_empty() && modal_plans.is_empty() {
        let _ = writeln!(out, "    build_model()");
    }
    let _ = writeln!(
        out,
        "    Path(__file__).with_name(\"results.json\").write_text(json.dumps(results, indent=2) + \"\\n\")"
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "if __name__ == \"__main__\":");
    let _ = writeln!(out, "    main()");

    if !analysis.materials.is_empty() {
        report.count("materials", analysis.materials.len());
    }
    if !analysis.sections.is_empty() {
        report.count("sections", analysis.sections.len());
    }
    if written_frames > 0 {
        report.count("frames", written_frames);
    }
    if nonprismatic_count > 0 {
        report.not_written(
            "sections[].nonprismatic",
            "nonprismatic frame sections are not written by OpenSees export",
            nonprismatic_count,
        );
    }
    if i23_count > 0 {
        report.not_written(
            "sections[].I23",
            "product of inertia I23 is not written by OpenSees export",
            i23_count,
        );
    }
    if uneven_zone_count > 0 {
        report.note(format!(
            "frames: {uneven_zone_count} member(s) released in one bending plane with a partly rigid end zone: the zone is written rigid in both planes"
        ));
    }
    if skewed_release_count > 0 {
        report.not_written(
            "frames[].releases",
            "skewed local releases (not aligned with global axes) are not written by OpenSees export",
            skewed_release_count,
        );
    }

    if !modal_plans.is_empty() {
        report.count("modal", modal_plans.len());
    }
    // Report everything else in the analysis model as not written yet.
    report_not_written(analysis, &mut report);

    Ok((out, report))
}

fn report_not_written(analysis: &Model, report: &mut Report) {
    if !analysis.edge_constraints.is_empty() {
        report.not_written(
            "edge_constraints",
            "edge ties (edge constraints) are not written by OpenSees export",
            analysis.edge_constraints.len(),
        );
    }
    if !analysis.history_cases.is_empty() {
        report.not_written(
            "history_cases",
            "time-history cases are not written by OpenSees export",
            analysis.history_cases.len(),
        );
    }
    if !analysis.spectrum_cases.is_empty() {
        report.not_written(
            "spectrum_cases",
            "response spectrum cases are not written by OpenSees export",
            analysis.spectrum_cases.len(),
        );
    }
    if !analysis.buckling_cases.is_empty() {
        report.not_written(
            "buckling_cases",
            "buckling cases are not written by OpenSees export",
            analysis.buckling_cases.len(),
        );
    }
    if analysis
        .p_delta
        .as_ref()
        .is_some_and(|p| p.method != osab_solver::model::PDeltaMethod::None)
    {
        report.not_written(
            "p_delta",
            "P-Delta analysis is not written by OpenSees export",
            1,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ExportOptions, Format, ImportError, ImportOptions};

    fn sample_model() -> Model {
        serde_json::from_str(
            r#"{
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "M1", "E": 200e6, "nu": 0.3}],
                "sections": [{"id": "S1", "A": 0.01, "I33": 1e-4, "I22": 2e-4, "J": 3e-4}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 0.0, "y": 0.0, "z": 3.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "frames": [{"id": "F1", "type": "frame", "nodes": ["N1", "N2"], "material": "M1", "section": "S1"}],
                "load_cases": [{"id": "DEAD", "node_loads": [{"node": "N2", "fx": 10.0}]}]
            }"#,
        )
        .expect("sample model parses")
    }

    fn py_compile(src: &str, name: &str) {
        let tmp = std::env::temp_dir().join(name);
        std::fs::write(&tmp, src).expect("write temp py");
        let py = ["python", "python3"]
            .into_iter()
            .find(|cmd| {
                std::process::Command::new(cmd)
                    .arg("--version")
                    .output()
                    .is_ok()
            })
            .expect("python available on PATH");
        let status = std::process::Command::new(py)
            .args(["-m", "py_compile", tmp.to_str().unwrap()])
            .status()
            .expect("run py_compile");
        let _ = std::fs::remove_file(&tmp);
        assert!(status.success(), "python -m py_compile failed");
    }

    #[test]
    fn opensees_skeleton_writes_units_joints_restraints_and_compiles() {
        let model = sample_model();
        let exported =
            crate::export(&model, Format::OpenSees, &ExportOptions::default()).expect("export");
        assert!(exported.text.contains("# Units: force = kN, length = m"));
        assert!(exported.text.contains("ops.node(1, 0.0, 0.0, 0.0)  # N1"));
        assert!(exported.text.contains("ops.node(2, 0.0, 0.0, 3.0)  # N2"));
        assert!(exported.text.contains("ops.fix(1, 1, 1, 1, 1, 1, 1)  # N1"));
        assert!(!exported.text.contains("ops.fix(2,"));
        assert!(exported.report.not_written.is_empty());
        py_compile(&exported.text, "osab_opensees_step13_skeleton.py");
    }

    #[test]
    fn opensees_frames_euler_timoshenko_truss_axes_and_modifiers() {
        let model: Model = serde_json::from_str(
            r#"{
                "units": {"force": "kN", "length": "m"},
                "materials": [
                    {"id": "M1", "E": 200e6, "G": 80e6, "nu": 0.25}
                ],
                "sections": [
                    {"id": "EULER", "A": 0.02, "I22": 1e-4, "I33": 2e-4, "J": 5e-5, "modifiers": {"I33": 0.5}},
                    {"id": "TIMO", "A": 0.03, "I22": 1e-4, "I33": 3e-4, "J": 6e-5, "As2": 0.02, "As3": 0.01},
                    {"id": "BAR", "A": 0.005}
                ],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 4.0, "y": 0.0, "z": 0.0},
                    {"id": "N3", "x": 4.0, "y": 0.0, "z": 3.0},
                    {"id": "N4", "x": 0.0, "y": 0.0, "z": 3.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "frames": [
                    {"id": "B1", "type": "frame", "nodes": ["N1", "N2"], "material": "M1", "section": "EULER", "modifiers": {"I33": 0.7}},
                    {"id": "C1", "type": "frame", "nodes": ["N2", "N3"], "material": "M1", "section": "TIMO", "angle": 90.0},
                    {"id": "T1", "type": "truss", "nodes": ["N3", "N4"], "material": "M1", "section": "BAR"}
                ]
            }"#,
        )
        .expect("model parses");

        let exported =
            crate::export(&model, Format::OpenSees, &ExportOptions::default()).expect("export");
        assert!(
            exported
                .text
                .contains("ops.geomTransf(\"Linear\", 1, 0.0, -1.0, 0.0)  # B1"),
            "{}",
            exported.text
        );
        assert!(
            exported.text.contains(
                "ops.element(\"elasticBeamColumn\", 1, 1, 2, 0.02, 200000000.0, 80000000.0, 5.000000000000e-5, 0.0001, 7.000000000000e-5, 1)  # B1"
            ),
            "{}",
            exported.text
        );
        assert!(
            exported
                .text
                .contains("ops.geomTransf(\"Linear\", 2, -1.0, 0.0, 0.0)  # C1"),
            "{}",
            exported.text
        );
        assert!(
            exported.text.contains(
                "ops.element(\"ElasticTimoshenkoBeam\", 2, 2, 3, 200000000.0, 80000000.0, 0.03, 6.000000000000e-5, 0.0001, 0.0003, 0.02, 0.01, 2)  # C1"
            ),
            "{}",
            exported.text
        );
        assert!(
            exported
                .text
                .contains("ops.uniaxialMaterial(\"Elastic\", 3, 200000000.0)  # T1 (M1)"),
            "{}",
            exported.text
        );
        assert!(
            exported
                .text
                .contains("ops.element(\"Truss\", 3, 4, 3, 0.005, 3)  # T1"),
            "{}",
            exported.text
        );
        assert!(
            exported.text.contains("ops.fix(4, 0, 0, 0, 1, 1, 1)  # N4"),
            "{}",
            exported.text
        );
    }

    #[test]
    fn opensees_releases_end_offsets_and_insertion_points() {
        let model: Model = serde_json::from_str(
            r#"{
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "M1", "E": 200e6, "G": 80e6}],
                "sections": [{"id": "S1", "A": 0.02, "I22": 1e-4, "I33": 2e-4, "J": 5e-5, "depth": 0.6, "width": 0.3}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 4.0, "y": 0.0, "z": 0.0},
                    {"id": "N3", "x": 8.0, "y": 0.0, "z": 0.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "frames": [
                    {
                        "id": "B1", "type": "frame", "nodes": ["N1", "N2"],
                        "material": "M1", "section": "S1",
                        "releases": {"i": ["M3", "P"], "j": ["M2"]},
                        "end_offsets": {"i": 0.2, "j": 0.2},
                        "rigid_zone": 1.0
                    },
                    {
                        "id": "B2", "type": "frame", "nodes": ["N2", "N3"],
                        "material": "M1", "section": "S1",
                        "insertion": {"point": 8, "transform": true}
                    }
                ]
            }"#,
        )
        .expect("model parses");

        let exported =
            crate::export(&model, Format::OpenSees, &ExportOptions::default()).expect("export");
        assert!(
            exported
                .text
                .contains("ops.rigidLink(\"beam\", 1, 4)  # B1"),
            "{}",
            exported.text
        );
        assert!(
            exported
                .text
                .contains("ops.rigidLink(\"beam\", 2, 5)  # B1"),
            "{}",
            exported.text
        );
        assert!(
            exported
                .text
                .contains("ops.equalDOF(4, 6, 2, 3, 4, 5, 6)  # B1"),
            "{}",
            exported.text
        );
        assert!(
            exported
                .text
                .contains("\"-releasez\", 1, \"-releasey\", 2)  # B1"),
            "{}",
            exported.text
        );
        assert!(
            exported.text.contains(
                "ops.geomTransf(\"Linear\", 2, 0.0, -1.0, 0.0, \"-jntOffset\", 0.0, 0.0, -0.3, 0.0, 0.0, -0.3)  # B2"
            ),
            "{}",
            exported.text
        );
    }

    #[test]
    fn opensees_springs_rigid_links_and_diaphragms() {
        let model: Model = serde_json::from_str(
            r#"{
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "M1", "E": 30e6, "nu": 0.2}],
                "sections": [{"id": "S1", "A": 0.1, "I22": 1e-3, "I33": 1e-3, "J": 1e-3}],
                "area_sections": [{"id": "SLAB", "type": "shell-thin", "material": "M1", "thickness": 0.2}],
                "line_spring_props": [{"id": "LS1", "u2": 200.0}],
                "area_spring_props": [{"id": "AS1", "u3": 100.0}],
                "diaphragms": [{"id": "D1"}],
                "stories": [{"id": "S1", "z": 3.0}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 4.0, "y": 0.0, "z": 0.0},
                    {"id": "N3", "x": 4.0, "y": 4.0, "z": 0.0},
                    {"id": "N4", "x": 0.0, "y": 4.0, "z": 0.0},
                    {"id": "N5", "x": 0.0, "y": 0.0, "z": 3.0, "diaphragm": "D1"},
                    {"id": "N6", "x": 4.0, "y": 0.0, "z": 3.0, "diaphragm": "D1"}
                ],
                "supports": [{"node": "N2", "fix": "pinned"}],
                "springs": [{"node": "N1", "uz": 500.0}],
                "links": [{"id": "L1", "type": "rigid", "nodes": ["N1", "N2"]}],
                "frames": [
                    {"id": "B1", "type": "frame", "nodes": ["N1", "N2"], "material": "M1", "section": "S1", "line_spring": "LS1"},
                    {"id": "C1", "type": "frame", "nodes": ["N1", "N5"], "material": "M1", "section": "S1"},
                    {"id": "C2", "type": "frame", "nodes": ["N2", "N6"], "material": "M1", "section": "S1"}
                ],
                "areas": [
                    {"id": "A1", "section": "SLAB", "nodes": ["N1", "N2", "N3", "N4"], "mesh": "none", "area_spring": "AS1"}
                ]
            }"#,
        )
        .expect("model parses");

        let exported =
            crate::export(&model, Format::OpenSees, &ExportOptions::default()).expect("export");
        assert!(
            exported
                .text
                .contains("ops.uniaxialMaterial(\"Elastic\", 800000, 500.0)"),
            "{}",
            exported.text
        );
        assert!(
            exported.text.contains("\"-dir\", 3)  # spring N1"),
            "{}",
            exported.text
        );
        assert!(
            exported.text.contains("400.0") && exported.text.contains("# line spring B1 @ N1"),
            "{}",
            exported.text
        );
        assert!(
            exported.text.contains("# area spring A1 @ N1"),
            "{}",
            exported.text
        );
        assert!(
            exported
                .text
                .contains("ops.rigidLink(\"beam\", 2, 1)  # N2 -> N1"),
            "{}",
            exported.text
        );
        assert!(
            exported
                .text
                .contains("ops.rigidDiaphragm(3, 5, 6)  # master N5"),
            "{}",
            exported.text
        );
    }

    #[test]
    fn opensees_loads_patterns_self_weight_fixed_end_and_combinations_note() {
        let model: Model = serde_json::from_str(
            r#"{
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "M1", "E": 200e6, "G": 80e6, "weight": 25.0}],
                "sections": [
                    {"id": "EULER", "A": 0.1, "I22": 1e-3, "I33": 2e-3, "J": 1e-3},
                    {"id": "TIMO", "A": 0.1, "I22": 1e-3, "I33": 2e-3, "J": 1e-3, "As2": 0.08}
                ],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 4.0, "y": 0.0, "z": 0.0},
                    {"id": "N3", "x": 8.0, "y": 0.0, "z": 0.0}
                ],
                "supports": [
                    {"node": "N1", "fix": "fixed"},
                    {"node": "N3", "fix": "fixed"}
                ],
                "frames": [
                    {"id": "B1", "type": "frame", "nodes": ["N1", "N2"], "material": "M1", "section": "EULER"},
                    {"id": "B2", "type": "frame", "nodes": ["N2", "N3"], "material": "M1", "section": "TIMO"}
                ],
                "load_patterns": [
                    {"id": "DL", "type": "dead", "self_weight": 1.0},
                    {"id": "LL", "type": "live", "frame_loads": [
                        {"type": "point", "frame": "B1", "dir": "Z", "p": -10.0, "at": 2.0},
                        {"type": "point", "frame": "B2", "dir": "Z", "p": -20.0, "at": 2.0}
                    ]}
                ],
                "load_cases": [
                    {"id": "LC1", "loads": [{"pattern": "DL", "scale": 1.2}, {"pattern": "LL", "scale": 1.6}]}
                ],
                "load_combinations": [
                    {"id": "COMB1", "type": "linear-add", "items": [{"case": "LC1", "scale": 1.0}]}
                ]
            }"#,
        )
        .expect("model parses");

        let exported =
            crate::export(&model, Format::OpenSees, &ExportOptions::default()).expect("export");
        // Self-weight: 1.2 * 25.0 * 0.1 = 3.0 downward (-Z -> local 2 = -3.0).
        assert!(
            exported
                .text
                .contains("ops.eleLoad(\"-ele\", 1, \"-type\", \"-beamUniform\", -3.0, 0.0, 0.0)"),
            "{}",
            exported.text
        );
        // Point load on Euler beam B1 (1.6 * -10 = -16 at 0.5) goes directly to eleLoad.
        assert!(
            exported.text.contains(
                "ops.eleLoad(\"-ele\", 1, \"-type\", \"-beamPoint\", -16.0, 0.0, 0.5, 0.0)"
            ),
            "{}",
            exported.text
        );
        // Point load on Timoshenko beam B2 (1.6 * -20 = -32 at midspan) becomes equivalent nodal
        // loads + FIXED_END entry for B2.
        assert!(exported.text.contains("\"B2\": ["), "{}", exported.text);
        // Combinations are reported as a note.
        assert!(
            exported
                .report
                .notes
                .iter()
                .any(|n| n.contains("load_combinations")),
            "{:?}",
            exported.report.notes
        );
        py_compile(&exported.text, "osab_opensees_step13_loads.py");
    }

    #[test]
    fn opensees_writes_results_json_by_osab_names() {
        let model = sample_model();
        let exported =
            crate::export(&model, Format::OpenSees, &ExportOptions::default()).expect("export");
        assert!(exported.text.contains("def collect_static(case_id):"));
        assert!(exported.text.contains("\"displacements\": displacements"));
        assert!(exported.text.contains("\"reactions\": reactions"));
        assert!(exported.text.contains("\"frame_forces\": frame_forces"));
        assert!(exported
            .text
            .contains("Path(__file__).with_name(\"results.json\")"));
        assert!(exported.text.contains("(1, \"N1\")"));
        assert!(exported.text.contains("(1, \"F1\", \"frame\")"));
        py_compile(&exported.text, "osab_opensees_step14_results.py");
    }

    #[test]
    fn opensees_shells_thin_thick_membrane_and_area_modifiers() {
        // 1. Thin quad + thick quad + thin tri.
        let model: Model = serde_json::from_str(
            r#"{
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "M1", "E": 30e6, "nu": 0.2}],
                "sections": [],
                "area_sections": [
                    {"id": "THIN", "type": "shell-thin", "material": "M1", "thickness": 0.2},
                    {"id": "THICK", "type": "shell-thick", "material": "M1", "thickness": 0.4}
                ],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 2.0, "y": 0.0, "z": 0.0},
                    {"id": "N3", "x": 2.0, "y": 2.0, "z": 0.0},
                    {"id": "N4", "x": 0.0, "y": 2.0, "z": 0.0},
                    {"id": "N5", "x": 4.0, "y": 0.0, "z": 0.0},
                    {"id": "N6", "x": 4.0, "y": 2.0, "z": 0.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "areas": [
                    {"id": "A1", "section": "THIN", "nodes": ["N1", "N2", "N3", "N4"], "mesh": "none"},
                    {"id": "A2", "section": "THICK", "nodes": ["N2", "N5", "N6", "N3"], "mesh": "none"},
                    {"id": "A3", "section": "THIN", "nodes": ["N1", "N2", "N3"], "mesh": "none"}
                ],
                "load_cases": [{"id": "DL", "area_loads": [{"area": "A1", "dir": "Z", "q": -10.0}]}]
            }"#,
        )
        .expect("model parses");
        let exported =
            crate::export(&model, Format::OpenSees, &ExportOptions::default()).expect("export");
        assert!(
            exported.text.contains("ops.element(\"ShellDKGQ\", 500000"),
            "{}",
            exported.text
        );
        assert!(
            exported.text.contains("ops.element(\"ShellMITC4\", 500001"),
            "{}",
            exported.text
        );
        assert!(
            exported.text.contains("ops.element(\"ShellDKGT\", 500002"),
            "{}",
            exported.text
        );
        assert!(
            exported
                .report
                .notes
                .iter()
                .any(|n| n.contains("membrane formulation")),
            "{:?}",
            exported.report.notes
        );
        // Area load on 2x2 quad (-10 kN/m^2) -> -10 kN at each corner.
        assert!(
            exported
                .text
                .contains("ops.load(1, 0.0, 0.0, -10.0, 0.0, 0.0, 0.0)"),
            "{}",
            exported.text
        );
        py_compile(&exported.text, "osab_opensees_step16_shells.py");

        // 2. Membrane floor: element not written, beam receives transferred load.
        let mem_model: Model = serde_json::from_str(
            r#"{
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "M1", "E": 30e6, "nu": 0.2}],
                "sections": [{"id": "B", "A": 0.1, "I22": 1e-3, "I33": 2e-3, "J": 1e-3}],
                "area_sections": [{"id": "MEM", "type": "membrane", "material": "M1", "thickness": 0.15}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 4.0, "y": 0.0, "z": 0.0},
                    {"id": "N3", "x": 4.0, "y": 4.0, "z": 0.0},
                    {"id": "N4", "x": 0.0, "y": 4.0, "z": 0.0}
                ],
                "supports": [
                    {"node": "N1", "fix": "fixed"},
                    {"node": "N2", "fix": "fixed"},
                    {"node": "N3", "fix": "fixed"},
                    {"node": "N4", "fix": "fixed"}
                ],
                "frames": [
                    {"id": "F1", "type": "frame", "nodes": ["N1", "N2"], "material": "M1", "section": "B"},
                    {"id": "F2", "type": "frame", "nodes": ["N2", "N3"], "material": "M1", "section": "B"},
                    {"id": "F3", "type": "frame", "nodes": ["N3", "N4"], "material": "M1", "section": "B"},
                    {"id": "F4", "type": "frame", "nodes": ["N4", "N1"], "material": "M1", "section": "B"}
                ],
                "areas": [
                    {"id": "FL1", "section": "MEM", "nodes": ["N1", "N2", "N3", "N4"], "mesh": "none"}
                ],
                "load_cases": [{"id": "DL", "area_loads": [{"area": "FL1", "dir": "Z", "q": -10.0}]}]
            }"#,
        )
        .expect("mem model parses");
        let mem_exp =
            crate::export(&mem_model, Format::OpenSees, &ExportOptions::default()).expect("export");
        assert!(!mem_exp.text.contains("ShellDKGQ"), "{}", mem_exp.text);
        assert!(
            mem_exp.text.contains("STATIC_CASES = [\n    (\"DL\""),
            "{}",
            mem_exp.text
        );
        assert!(
            mem_exp.text.contains("FIXED_END = {\n    \"DL\""),
            "{}",
            mem_exp.text
        );

        // 3. Area stiffness modifiers: reported not_written and case left out.
        let mod_model: Model = serde_json::from_str(
            r#"{
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "M1", "E": 30e6, "nu": 0.2}],
                "sections": [],
                "area_sections": [
                    {"id": "THIN", "type": "shell-thin", "material": "M1", "thickness": 0.2, "modifiers": {"m11": 0.25}}
                ],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 2.0, "y": 0.0, "z": 0.0},
                    {"id": "N3", "x": 2.0, "y": 2.0, "z": 0.0},
                    {"id": "N4", "x": 0.0, "y": 2.0, "z": 0.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "areas": [
                    {"id": "A1", "section": "THIN", "nodes": ["N1", "N2", "N3", "N4"], "mesh": "none"}
                ],
                "load_cases": [{"id": "DL", "area_loads": [{"area": "A1", "dir": "Z", "q": -10.0}]}]
            }"#,
        )
        .expect("mod model parses");
        let mod_exp =
            crate::export(&mod_model, Format::OpenSees, &ExportOptions::default()).expect("export");
        assert!(
            mod_exp
                .report
                .not_written
                .iter()
                .any(|r| r.what == "areas[].modifiers"),
            "{:?}",
            mod_exp.report.not_written
        );
        assert!(
            mod_exp.text.contains("STATIC_CASES = []"),
            "{}",
            mod_exp.text
        );
    }

    #[test]
    fn opensees_masses_and_modes_eigen_and_ritz_skip() {
        let model: Model = serde_json::from_str(
            r#"{
                "version": 3,
                "units": {"force": "kN", "length": "m"},
                "dimension": "2D",
                "materials": [{"id": "M1", "E": 200e6, "nu": 0.3, "weight": 0.0}],
                "sections": [{"id": "S1", "A": 0.01, "I33": 1e-4, "I22": 1e-4, "J": 1e-4}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 0.0, "y": 0.0, "z": 3.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "frames": [{"id": "F1", "type": "frame", "section": "S1", "material": "M1", "nodes": ["N1", "N2"]}],
                "masses": [{"node": "N2", "ux": 10.0, "uz": 10.0}],
                "mass_source": {"elements": false, "joint_masses": true, "lateral_only": false, "lump_at_stories": false},
                "modal_cases": [
                    {"id": "MODAL", "modes": 6},
                    {"id": "RITZ1", "type": "ritz", "modes": 3, "starts": [{"accel": "UX"}]}
                ]
            }"#,
        )
        .expect("modal model parses");

        let exported =
            crate::export(&model, Format::OpenSees, &ExportOptions::default()).expect("export");
        assert!(exported.text.contains("ops.mass(tag_by_id[nid], *mv)"));
        assert!(exported
            .text
            .contains("ops.eigen(\"-fullGenLapack\", n_req)"));
        assert!(exported
            .text
            .contains("results.setdefault(\"modal_cases\", {})[_mc[\"id\"]] = _mres"));
        assert!(exported.text.contains("\"modes\": 2,"), "{}", exported.text);
        assert!(
            exported
                .text
                .contains("\"N2\": (10.0, 0.0, 10.0, 0.0, 0.0, 0.0)"),
            "{}",
            exported.text
        );
        assert!(
            exported
                .report
                .not_written
                .iter()
                .any(|r| r.what == "modal (ritz)"),
            "{:?}",
            exported.report.not_written
        );

        py_compile(&exported.text, "osab_opensees_modal_test.py");
    }

    fn assert_not_written(json: &str, expected_what: &str) {
        let model: Model = serde_json::from_str(json).expect("model parses");
        let exported =
            crate::export(&model, Format::OpenSees, &ExportOptions::default()).expect("export");
        assert!(
            exported
                .report
                .not_written
                .iter()
                .any(|r| r.what == expected_what),
            "expected not_written row {expected_what:?}, got {:?}",
            exported.report.not_written
        );
    }

    #[test]
    fn opensees_not_written_edge_ties() {
        // Two adjacent quads with a hanging node on the shared edge trigger mesh edge_constraints.
        assert_not_written(
            r#"{
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "C1", "E": 30e6, "nu": 0.2}],
                "sections": [],
                "area_sections": [{"id": "SLAB", "material": "C1", "thickness": 0.2, "type": "shell-thin"}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 2.0, "y": 0.0, "z": 0.0},
                    {"id": "N3", "x": 2.0, "y": 2.0, "z": 0.0},
                    {"id": "N4", "x": 0.0, "y": 2.0, "z": 0.0},
                    {"id": "N5", "x": 2.0, "y": 1.0, "z": 0.0},
                    {"id": "N6", "x": 4.0, "y": 0.0, "z": 0.0},
                    {"id": "N7", "x": 4.0, "y": 1.0, "z": 0.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "areas": [
                    {"id": "A1", "section": "SLAB", "nodes": ["N1", "N2", "N3", "N4"], "mesh": "none"},
                    {"id": "A2", "section": "SLAB", "nodes": ["N2", "N6", "N7", "N5"], "mesh": "none"}
                ]
            }"#,
            "edge_constraints",
        );
    }

    #[test]
    fn opensees_not_written_p_delta() {
        assert_not_written(
            r#"{
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "M1", "E": 200e6, "nu": 0.3}],
                "sections": [{"id": "S1", "A": 0.01, "I33": 1e-4, "I22": 1e-4, "J": 1e-4}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 0.0, "y": 0.0, "z": 3.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "frames": [{"id": "F1", "type": "frame", "section": "S1", "material": "M1", "nodes": ["N1", "N2"]}],
                "masses": [{"node": "N2", "ux": 10.0}],
                "p_delta": {"method": "mass"}
            }"#,
            "p_delta",
        );
    }

    #[test]
    fn opensees_not_written_nonlinear() {
        assert_not_written(
            r#"{
                "version": 2,
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "M1", "E": 200e6, "nu": 0.3}],
                "sections": [{"id": "S1", "A": 0.01, "I33": 1e-4, "I22": 1e-4, "J": 1e-4}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 0.0, "y": 0.0, "z": 3.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "frames": [{"id": "F1", "type": "frame", "section": "S1", "material": "M1", "nodes": ["N1", "N2"]}],
                "load_cases": [{
                    "id": "NL1",
                    "node_loads": [{"node": "N2", "fx": 10.0}],
                    "nonlinear": {"steps": 2}
                }]
            }"#,
            "load_cases[].nonlinear",
        );
    }

    #[test]
    fn opensees_not_written_staged() {
        assert_not_written(
            r#"{
                "version": 5,
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "M1", "E": 200e6, "nu": 0.3}],
                "sections": [{"id": "S1", "A": 0.01, "I33": 1e-4, "I22": 1e-4, "J": 1e-4}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 0.0, "y": 0.0, "z": 3.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "frames": [{"id": "F1", "type": "frame", "section": "S1", "material": "M1", "nodes": ["N1", "N2"]}],
                "groups": [{"id": "G1", "frames": ["F1"]}],
                "load_patterns": [{"id": "DL", "self_weight": 1.0}],
                "load_cases": [{
                    "id": "STG1",
                    "nonlinear": {"stages": [{"name": "S1", "add": [{"group": "G1"}]}]}
                }]
            }"#,
            "load_cases[].nonlinear.stages",
        );
    }

    #[test]
    fn opensees_not_written_history() {
        assert_not_written(
            r#"{
                "version": 4,
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "M1", "E": 200e6, "nu": 0.3}],
                "sections": [{"id": "S1", "A": 0.01, "I33": 1e-4, "I22": 1e-4, "J": 1e-4}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 0.0, "y": 0.0, "z": 3.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "frames": [{"id": "F1", "type": "frame", "section": "S1", "material": "M1", "nodes": ["N1", "N2"]}],
                "masses": [{"node": "N2", "ux": 10.0}],
                "modal": {"id": "MODAL", "modes": 1},
                "time_functions": [{"id": "FN1", "points": [[0.0, 0.0], [0.1, 1.0], [0.2, 0.0]]}],
                "history_cases": [{
                    "id": "TH1",
                    "type": "modal",
                    "steps": {"count": 10, "dt": 0.01},
                    "loads": [{"accel": "UX", "function": "FN1", "scale": 1.0}]
                }]
            }"#,
            "history_cases",
        );
    }

    #[test]
    fn opensees_not_written_spectrum() {
        assert_not_written(
            r#"{
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "M1", "E": 200e6, "nu": 0.3}],
                "sections": [{"id": "S1", "A": 0.01, "I33": 1e-4, "I22": 1e-4, "J": 1e-4}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 0.0, "y": 0.0, "z": 3.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "frames": [{"id": "F1", "type": "frame", "section": "S1", "material": "M1", "nodes": ["N1", "N2"]}],
                "masses": [{"node": "N2", "ux": 10.0}],
                "modal": {"id": "MODAL", "modes": 1},
                "spectrum_functions": [{"id": "RSF1", "points": [[0.0, 1.0], [1.0, 1.0]]}],
                "spectrum_cases": [{
                    "id": "RS1",
                    "loads": [{"dir": "X", "function": "RSF1", "scale": 1.0}]
                }]
            }"#,
            "spectrum_cases",
        );
    }

    #[test]
    fn opensees_not_written_buckling() {
        assert_not_written(
            r#"{
                "version": 4,
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "M1", "E": 200e6, "nu": 0.3}],
                "sections": [{"id": "S1", "A": 0.01, "I33": 1e-4, "I22": 1e-4, "J": 1e-4}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 0.0, "y": 0.0, "z": 3.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "frames": [{"id": "F1", "type": "frame", "section": "S1", "material": "M1", "nodes": ["N1", "N2"]}],
                "load_patterns": [{"id": "DL", "node_loads": [{"node": "N2", "fz": -100.0}]}],
                "buckling_cases": [{"id": "BUCK1", "modes": 2, "loads": [{"pattern": "DL", "factor": 1.0}]}]
            }"#,
            "buckling_cases",
        );
    }

    #[test]
    fn opensees_not_written_cracked() {
        assert_not_written(
            r#"{
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "C1", "E": 30e6, "nu": 0.2, "fc": 30e3}],
                "sections": [{"id": "S1", "A": 0.12, "I33": 0.0016, "I22": 0.0009, "J": 0.001, "width": 0.3, "depth": 0.4}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 4.0, "y": 0.0, "z": 0.0}
                ],
                "supports": [
                    {"node": "N1", "fix": "pinned"},
                    {"node": "N2", "fix": "roller-x"}
                ],
                "frames": [{"id": "F1", "type": "frame", "section": "S1", "material": "C1", "nodes": ["N1", "N2"]}],
                "load_cases": [{
                    "id": "CR1",
                    "node_loads": [{"node": "N2", "fz": -10.0}],
                    "cracked": {"steps": 1}
                }]
            }"#,
            "load_cases[].cracked",
        );
    }

    #[test]
    fn opensees_not_written_ritz() {
        assert_not_written(
            r#"{
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "M1", "E": 200e6, "nu": 0.3}],
                "sections": [{"id": "S1", "A": 0.01, "I33": 1e-4, "I22": 1e-4, "J": 1e-4}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 0.0, "y": 0.0, "z": 3.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "frames": [{"id": "F1", "type": "frame", "section": "S1", "material": "M1", "nodes": ["N1", "N2"]}],
                "masses": [{"node": "N2", "ux": 10.0}],
                "modal": {"id": "RITZ", "type": "ritz", "modes": 1, "starts": [{"accel": "UX"}]}
            }"#,
            "modal (ritz)",
        );
    }

    #[test]
    fn opensees_released_member_loads_leave_no_moment_at_the_release() {
        // A pinned beam (6 m) with shear areas under 12 per length, and one without them under a triangle
        // 0 to 12: the joints take the reactions of a simple beam, 36 and 36, 12 and 24, and no moment.
        let json = |section: &str, load: &str| {
            format!(
                r#"{{
                "units": {{"force": "kN", "length": "m"}},
                "materials": [{{"id": "M", "E": 2.5e7, "nu": 0.2}}],
                "sections": [
                    {{"id": "TIMO", "A": 0.18, "I22": 1e-3, "I33": 5e-3, "J": 3e-3, "As2": 0.15, "As3": 0.15}},
                    {{"id": "EULER", "A": 0.18, "I22": 1e-3, "I33": 5e-3, "J": 3e-3}}
                ],
                "nodes": [
                    {{"id": "1", "x": 0, "y": 0, "z": 0}}, {{"id": "2", "x": 0, "y": 0, "z": 3}},
                    {{"id": "3", "x": 6, "y": 0, "z": 3}}, {{"id": "4", "x": 6, "y": 0, "z": 0}}
                ],
                "frames": [
                    {{"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "M", "section": "EULER"}},
                    {{"id": "C2", "type": "frame", "nodes": ["4", "3"], "material": "M", "section": "EULER"}},
                    {{"id": "BM", "type": "frame", "nodes": ["2", "3"], "material": "M", "section": "{section}",
                     "releases": {{"i": ["M3"], "j": ["M3"]}}}}
                ],
                "supports": [{{"node": "1", "fix": "fixed"}}, {{"node": "4", "fix": "fixed"}}],
                "load_cases": [{{"id": "G", "frame_loads": [{load}]}}]
            }}"#
            )
        };
        for (section, load, ri, rj) in [
            (
                "TIMO",
                r#"{"type": "uniform", "frame": "BM", "dir": "Z", "w": -12.0}"#,
                36.0,
                36.0,
            ),
            (
                "EULER",
                r#"{"type": "trapezoidal", "frame": "BM", "dir": "Z", "w1": 0.0, "w2": -12.0}"#,
                12.0,
                24.0,
            ),
        ] {
            let model: Model = serde_json::from_str(&json(section, load)).expect("model parses");
            let text = crate::export(&model, Format::OpenSees, &ExportOptions::default())
                .expect("export")
                .text;
            let end = fixed_end(&text, "BM");
            for (k, v) in end.iter().enumerate() {
                let want = [ri, rj][k / 6] * f64::from(u8::from(k % 6 == 1));
                assert!((v - want).abs() < 1e-9, "{section}: {k}: {v} for {want}");
            }
            for (tag, r) in [(2, ri), (3, rj)] {
                let f = joint_load(&text, tag);
                assert!((f[2] + r).abs() < 1e-9 && f[4].abs() < 1e-9, "{f:?}");
            }
        }
    }

    /// The numbers of a member's row in `FIXED_END`.
    fn fixed_end(text: &str, frame: &str) -> Vec<f64> {
        let row = text
            .lines()
            .find_map(|l| l.trim().strip_prefix(&format!("\"{frame}\": [")))
            .expect("a FIXED_END row");
        row.trim_end_matches("],")
            .split(", ")
            .map(|v| v.parse().expect("a number"))
            .collect()
    }

    /// The numbers of the first `ops.load` on a joint.
    fn joint_load(text: &str, tag: usize) -> Vec<f64> {
        let row = text
            .lines()
            .find_map(|l| l.trim().strip_prefix(&format!("ops.load({tag}, ")))
            .expect("a joint load");
        row.trim_end_matches(')')
            .split(", ")
            .map(|v| v.parse().expect("a number"))
            .collect()
    }

    /// A 6 m beam between two fixed joints, 12 per length downwards, with `extra` fields.
    fn fixed_beam(extra: &str) -> String {
        let json = format!(
            r#"{{
            "units": {{"force": "kN", "length": "m"}},
            "materials": [{{"id": "M", "E": 2.5e7, "nu": 0.2, "type": "concrete"}}],
            "sections": [{{"id": "S", "A": 0.18, "I22": 1e-3, "I33": 5e-3, "J": 3e-3, "depth": 0.6, "width": 0.3}}],
            "nodes": [{{"id": "1", "x": 0, "y": 0, "z": 0}}, {{"id": "2", "x": 6, "y": 0, "z": 0}}],
            "supports": [{{"node": "1", "fix": "fixed"}}, {{"node": "2", "fix": "fixed"}}],
            "frames": [{{"id": "B", "type": "frame", "nodes": ["1", "2"], "material": "M", "section": "S"{extra}}}],
            "load_cases": [{{"id": "G", "frame_loads": [{{"type": "uniform", "frame": "B", "dir": "Z", "w": -12.0}}]}}]
        }}"#
        );
        let model: Model = serde_json::from_str(&json).expect("model parses");
        crate::export(&model, Format::OpenSees, &ExportOptions::default())
            .expect("export")
            .text
    }

    #[test]
    fn opensees_end_forces_at_the_clear_length_ends() {
        // Rigid zones of 0.5 m: the clear 5 m beam has wl/2 = 30 and wl2/12 = 25 at its faces; the joint takes
        // 30 + 6 and 25 + 30 x 0.5 + 6 x 0.25.
        let offsets = r#", "end_offsets": {"i": 0.5, "j": 0.5}, "rigid_zone": "#;
        let text = fixed_beam(&format!("{offsets}1.0"));
        let end = fixed_end(&text, "B");
        for (k, want) in [(1, 30.0), (5, 25.0), (7, 30.0), (11, -25.0)] {
            assert!((end[k] - want).abs() < 1e-9, "{k}: {}", end[k]);
        }
        let f = joint_load(&text, 1);
        assert!(
            (f[2] + 36.0).abs() < 1e-9 && (f[4].abs() - 41.5).abs() < 1e-9,
            "{f:?}"
        );
        assert!(text.contains("FACE_ARMS = {\n}"), "{text}");
        // Half rigid: the element ends 0.25 m before the face; its end moments are moved over that way.
        let half = fixed_beam(&format!("{offsets}0.5"));
        assert!(half.contains("    \"B\": (0.25, 0.25),"), "{half}");
        // The 5.5 m between the zones: 33 and 30.25 at their ends, 30 and 30.25 - 33 x 0.25 + 12 x 0.25^2 / 2
        // at the faces.
        let end = fixed_end(&half, "B");
        assert!(
            (end[1] - 30.0).abs() < 1e-9 && (end[5] - 22.375).abs() < 1e-9,
            "{end:?}"
        );
        // Not rigid: 36 and 36 at the joints, 30 and 36 - 36 x 0.5 + 12 x 0.5^2 / 2 at the faces.
        let end = fixed_end(&fixed_beam(&format!("{offsets}0.0")), "B");
        assert!(
            (end[1] - 30.0).abs() < 1e-9 && (end[5] - 19.5).abs() < 1e-9,
            "{end:?}"
        );
    }

    #[test]
    fn opensees_member_loads_reach_the_joints_over_insertion_arms() {
        // The member runs 0.2 m beside its joints (global Y): 36 at each end twists the joints by 7.2.
        let text = fixed_beam(
            r#", "insertion": {"point": 10, "offset_i": [0, 0.2, 0], "offset_j": [0, 0.2, 0], "global": true, "transform": true}"#,
        );
        let f = joint_load(&text, 1);
        assert!(
            (f[2] + 36.0).abs() < 1e-9 && (f[3] + 7.2).abs() < 1e-9,
            "{f:?}"
        );
    }

    #[test]
    fn opensees_takes_the_beam_torsion_factor() {
        let mut model = sample_model();
        model.materials[0].kind = Some(osab_solver::model::MaterialType::Concrete);
        model.nodes[1].x = model.nodes[0].x + 4.0;
        model.nodes[1].z = model.nodes[0].z;
        let j = |m: &Model| -> f64 {
            let text = crate::export(m, Format::OpenSees, &ExportOptions::default())
                .expect("export")
                .text;
            let row = text
                .lines()
                .find(|l| l.contains("ops.element("))
                .expect("an element")
                .to_string();
            row.split(", ")
                .nth(7)
                .expect("J")
                .parse()
                .expect("a number")
        };
        let full = j(&model);
        model.beam_torsion_factor = Some(0.1);
        assert!((j(&model) / full - 0.1).abs() < 1e-12);
    }

    #[test]
    fn opensees_cases_are_written_whole_or_not_at_all() {
        let case = r#""load_cases": [{"id": "G", "node_loads": [{"node": "2", "fz": -1.0}]}]"#;
        let json = |section: &str, extra: &str| {
            format!(
                r#"{{
                "units": {{"force": "kN", "length": "m"}},
                "materials": [{{"id": "M", "E": 2.5e7, "nu": 0.2}}],
                "sections": [{{"id": "S", "A": 0.18, "I22": 1e-3, "I33": 5e-3, "J": 3e-3{section}}}],
                "nodes": [{{"id": "1", "x": 0, "y": 0, "z": 0}}, {{"id": "2", "x": 6, "y": 0, "z": 0}}],
                "supports": [{{"node": "1", "fix": "fixed"}}],
                "frames": [{{"id": "B", "type": "frame", "nodes": ["1", "2"], "material": "M", "section": "S"}}],
                {extra}{case}
            }}"#
            )
        };
        let export = |j: String| {
            let model: Model = serde_json::from_str(&j).expect("model parses");
            crate::export(&model, Format::OpenSees, &ExportOptions::default()).expect("export")
        };
        assert!(export(json("", "")).text.contains("(\"G\", apply_case_0)"));
        for (j, row) in [
            (
                json(r#", "I23": 1e-4"#, ""),
                "load_cases (incomplete model)",
            ),
            (
                json(
                    "",
                    r#""p_delta": {"method": "mass"}, "masses": [{"node": "2", "ux": 1.0}], "#,
                ),
                "load_cases (p_delta)",
            ),
        ] {
            let e = export(j);
            assert!(!e.text.contains("apply_case_0"), "{row}");
            assert!(
                e.report.not_written.iter().any(|r| r.what == row),
                "{row}: {:?}",
                e.report.not_written
            );
        }
    }

    /// A 4 x 3 m area on four joints: a floor at z = 3 on columns, or a wall standing on two fixed joints.
    fn one_area(wall: bool, kind: &str, material: &str, extra: &str) -> crate::Exported {
        let diaphragm = if extra.contains("diaphragms") {
            r#", "diaphragm": "D""#
        } else {
            ""
        };
        let (nodes, supports, frames) = if wall {
            (
                r#"{"id": "1", "x": 0, "y": 0, "z": 0}, {"id": "2", "x": 4, "y": 0, "z": 0},
                   {"id": "3", "x": 4, "y": 0, "z": 3}, {"id": "4", "x": 0, "y": 0, "z": 3}, {"id": "5", "x": 8, "y": 0, "z": 3}"#
                    .to_string(),
                ["1", "2", "5"].to_vec(),
                r#"{"id": "B", "type": "frame", "nodes": ["3", "5"], "material": "M", "section": "S"}"#
                    .to_string(),
            )
        } else {
            let xy = [(0, 0), (4, 0), (4, 3), (0, 3)];
            let top = |i: usize| {
                format!(
                    r#"{{"id": "{}", "x": {}, "y": {}, "z": 3{diaphragm}}}"#,
                    i + 1,
                    xy[i].0,
                    xy[i].1
                )
            };
            let foot = |i: usize| {
                format!(
                    r#"{{"id": "{}", "x": {}, "y": {}, "z": 0}}"#,
                    i + 5,
                    xy[i].0,
                    xy[i].1
                )
            };
            let column = |i: usize| {
                format!(
                    r#"{{"id": "C{i}", "type": "frame", "nodes": ["{}", "{}"], "material": "M", "section": "S"}}"#,
                    i + 5,
                    i + 1
                )
            };
            let join = |f: &dyn Fn(usize) -> String| (0..4).map(f).collect::<Vec<_>>().join(", ");
            (
                format!("{}, {}", join(&top), join(&foot)),
                ["5", "6", "7", "8"].to_vec(),
                join(&column),
            )
        };
        let supports: Vec<String> = supports
            .iter()
            .map(|n| format!(r#"{{"node": "{n}", "fix": "fixed"}}"#))
            .collect();
        let json = format!(
            r#"{{
            "units": {{"force": "kN", "length": "m"}},
            "materials": [{{"id": "M", "E": 2.5e7, {material}}}],
            "sections": [{{"id": "S", "A": 0.18, "I22": 1e-3, "I33": 5e-3, "J": 3e-3}}],
            "area_sections": [{{"id": "W", "type": "{kind}", "material": "M", "thickness": 0.2}}],
            "nodes": [{nodes}],
            "supports": [{}],
            "frames": [{frames}],
            "areas": [{{"id": "A", "section": "W", "nodes": ["1", "2", "3", "4"], "mesh": "none"}}],
            {extra}
            "load_cases": [{{"id": "G", "node_loads": [{{"node": "3", "fx": 1.0}}]}}]
        }}"#,
            supports.join(", ")
        );
        let model: Model = serde_json::from_str(&json).expect("model parses");
        crate::export(&model, Format::OpenSees, &ExportOptions::default()).expect("export")
    }

    #[test]
    fn opensees_leaves_out_cases_that_need_a_membranes_stiffness_or_changed_walls() {
        let nu = r#""nu": 0.2"#;
        let left_out = |e: &crate::Exported, row: Option<&str>| {
            assert_eq!(
                e.text.contains("(\"G\", apply_case_0)"),
                row.is_none(),
                "{row:?}"
            );
            let rows: Vec<&str> = e
                .report
                .not_written
                .iter()
                .map(|r| r.what.as_str())
                .collect();
            match row {
                Some(row) => assert!(rows.contains(&row), "{row}: {rows:?}"),
                None => assert!(rows.is_empty(), "{rows:?}"),
            }
        };
        let rigid = r#""diaphragms": [{"id": "D"}], "#;
        let semi = r#""diaphragms": [{"id": "D", "semi_rigid": true}], "#;
        let poisson = r#""wall_poisson": "off", "#;
        let drilling = r#""drilling_stiffness": "off", "#;
        for (wall, kind, material, extra, row) in [
            (true, "shell-thin", nu, "", None),
            (true, "membrane", nu, "", Some("areas (membrane)")),
            (false, "membrane", nu, "", Some("areas (membrane)")),
            (false, "membrane", nu, semi, Some("areas (membrane)")),
            // The joints of one rigid diaphragm do not move against each other.
            (false, "membrane", nu, rigid, None),
            (true, "shell-thin", nu, poisson, Some("wall_poisson")),
            // Nothing to change: floors keep their material, and a wall without Poisson's ratio.
            (false, "shell-thin", nu, poisson, None),
            (true, "shell-thin", r#""nu": 0.0"#, poisson, None),
            (true, "shell-thin", nu, drilling, Some("drilling_stiffness")),
        ] {
            left_out(&one_area(wall, kind, material, extra), row);
        }
    }

    #[test]
    fn opensees_shells_take_poissons_ratio_from_g_and_name_frames_at_walls() {
        let e = one_area(true, "shell-thin", r#""G": 1e7"#, "");
        let line = e
            .text
            .lines()
            .find(|l| l.contains("ElasticMembranePlateSection"));
        assert!(
            line.is_some_and(|l| l.contains(", 0.25, 0.2, 0.0)")),
            "{line:?}"
        );
        let at_walls = |e: &crate::Exported| {
            e.report
                .notes
                .iter()
                .any(|n| n.starts_with("frames meeting walls: at 1 joint(s)"))
        };
        assert!(at_walls(&e), "{:?}", e.report.notes);
        assert!(!at_walls(&one_area(
            false,
            "shell-thin",
            r#""nu": 0.2"#,
            ""
        )));
    }

    #[test]
    fn opensees_not_written_warped_quads() {
        assert_not_written(
            r#"{
                "units": {"force": "kN", "length": "m"},
                "materials": [{"id": "C1", "E": 30e6, "nu": 0.2}],
                "sections": [],
                "area_sections": [{"id": "SLAB", "material": "C1", "thickness": 0.2, "type": "shell-thin"}],
                "nodes": [
                    {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
                    {"id": "N2", "x": 2.0, "y": 0.0, "z": 0.0},
                    {"id": "N3", "x": 2.0, "y": 2.0, "z": 0.5},
                    {"id": "N4", "x": 0.0, "y": 2.0, "z": 0.0}
                ],
                "supports": [{"node": "N1", "fix": "fixed"}],
                "areas": [
                    {"id": "A1", "section": "SLAB", "nodes": ["N1", "N2", "N3", "N4"], "mesh": "none"}
                ]
            }"#,
            "areas (warped quads)",
        );
    }

    #[test]
    fn opensees_import_is_write_only() {
        let model = sample_model();
        let exported =
            crate::export(&model, Format::OpenSees, &ExportOptions::default()).expect("export");
        let err = crate::import(&exported.text, &ImportOptions::default()).unwrap_err();
        assert!(matches!(err, ImportError::WriteOnly));
        assert_eq!(err.to_string(), "this format is written, not read");
        assert_eq!(Format::named("opensees"), Some(Format::OpenSees));
        assert_eq!(Format::OpenSees.extension(), "py");
    }
}
