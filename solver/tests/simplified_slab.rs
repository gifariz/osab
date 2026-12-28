//! Integration tests for `"slab_element": "simplified"`:
//! - geometric stiffness (P-Delta midspan deflection amplification of a plate strip against a stiffness-matched shell slab),
//! - area spring and corner beam on a simplified slab's corner,
//! - rectangular-floor-only validation (skewed and triangular floors refused by area id),
//! - format 5 serialization and untouched round-trip for models without the key,
//! - twisting moments and shears of two plates against the shell on a finer mesh.

use osab_solver::{analyze, Model};

fn plate_strip_model(e: f64, simplified: bool, p_axial: Option<f64>) -> Model {
    let slab_key = if simplified {
        r#","version": 5, "slab_element": "simplified""#
    } else {
        ""
    };
    let pdelta = match p_axial {
        Some(p) => format!(
            r#","p_delta": {{"method": "loads", "loads": [{{"case": "G", "scale": 1.0}}]}}
               ,"load_cases": [
                   {{"id": "G", "node_loads": [{{"node": "n4_0", "fx": {half}}}, {{"node": "n4_1", "fx": {half}}}]}},
                   {{"id": "Q", "node_loads": [{{"node": "n2_0", "fz": -5.0}}, {{"node": "n2_1", "fz": -5.0}}]}}
               ]"#,
            half = -0.5 * p
        ),
        None => r#","load_cases": [
                   {"id": "Q", "node_loads": [{"node": "n2_0", "fz": -5.0}, {"node": "n2_1", "fz": -5.0}]}
               ]"#
        .to_string(),
    };
    let mut nodes = Vec::new();
    for iy in 0..=1 {
        for ix in 0..=4 {
            nodes.push(format!(
                r#"{{"id": "n{ix}_{iy}", "x": {x}, "y": {y}, "z": 0.0}}"#,
                x = ix as f64,
                y = iy as f64
            ));
        }
    }
    let mut areas = Vec::new();
    for ix in 0..4 {
        areas.push(format!(
            r#"{{"id": "S{ix}", "nodes": ["n{ix}_0", "n{nx}_0", "n{nx}_1", "n{ix}_1"], "section": "S"}}"#,
            nx = ix + 1
        ));
    }
    let json = format!(
        r#"{{
            "mesh": "off",
            "drilling_stiffness": "off",
            "materials": [{{"id": "C", "E": {e}, "nu": 0.2}}],
            "sections": [],
            "area_sections": [{{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.25}}],
            "nodes": [{nodes}],
            "areas": [{areas}],
            "supports": [
                {{"node": "n0_0", "fix": ["ux", "uy", "uz", "rx"]}},
                {{"node": "n0_1", "fix": ["ux", "uy", "uz", "rx"]}},
                {{"node": "n4_0", "fix": ["uy", "uz", "rx"]}},
                {{"node": "n4_1", "fix": ["uy", "uz", "rx"]}}
            ]
            {slab_key}
            {pdelta}
        }}"#,
        nodes = nodes.join(","),
        areas = areas.join(",")
    );
    Model::from_json(&json).unwrap()
}

fn midspan_uz(res: &osab_solver::Results, case_id: &str) -> f64 {
    let case = res.cases.iter().find(|c| c.id.0 == case_id).unwrap();
    let u0 = case
        .displacements
        .iter()
        .find(|d| d.node.0 == "n2_0")
        .unwrap()
        .values
        .uz;
    let u1 = case
        .displacements
        .iter()
        .find(|d| d.node.0 == "n2_1")
        .unwrap()
        .values
        .uz;
    0.5 * (u0 + u1)
}

#[test]
fn pdelta_plate_strip_amplification_matches_equal_stiffness_shell_slab() {
    // 4.0 x 1.0 x 0.25 m simply supported plate strip (4 elements).
    // Match first-order midspan deflection between simplified slab and shell slab by scaling shell E.
    let e_simp = 30e6;
    let r_simp_1 = analyze(&plate_strip_model(e_simp, true, None)).unwrap();
    let u_simp_1 = midspan_uz(&r_simp_1, "Q");

    let r_shell_ref = analyze(&plate_strip_model(e_simp, false, None)).unwrap();
    let u_shell_ref = midspan_uz(&r_shell_ref, "Q");
    let e_shell = e_simp * (u_shell_ref / u_simp_1);

    let r_shell_1 = analyze(&plate_strip_model(e_shell, false, None)).unwrap();
    let u_shell_1 = midspan_uz(&r_shell_1, "Q");
    assert!(
        ((u_shell_1 - u_simp_1) / u_simp_1).abs() < 1e-12,
        "first-order deflection mismatch: simp={u_simp_1:.9e}, shell={u_shell_1:.9e}"
    );

    // Find the elastic buckling load of the simplified slab strip under 1000 kN axial compression
    // via a buckling case, then apply half that buckling load in P-Delta.
    let mut b_model: serde_json::Value =
        serde_json::to_value(plate_strip_model(e_simp, true, None)).unwrap();
    b_model["load_patterns"] = serde_json::json!([
        {"id": "G", "node_loads": [{"node": "n4_0", "fx": -500.0}, {"node": "n4_1", "fx": -500.0}]}
    ]);
    b_model["buckling_cases"] = serde_json::json!([
        {"id": "B", "modes": 2, "loads": [{"pattern": "G", "scale": 1.0}]}
    ]);
    let b_res = analyze(&Model::from_json(&b_model.to_string()).unwrap()).unwrap();
    let p_cr = 1000.0
        * b_res.buckling[0]
            .modes
            .iter()
            .map(|m| m.factor)
            .find(|&f| f > 0.0)
            .expect("positive buckling factor");
    let p_half = 0.5 * p_cr;

    let r_simp_pd = analyze(&plate_strip_model(e_simp, true, Some(p_half))).unwrap();
    let r_shell_pd = analyze(&plate_strip_model(e_shell, false, Some(p_half))).unwrap();
    let amp_simp = midspan_uz(&r_simp_pd, "Q") / u_simp_1;
    let amp_shell = midspan_uz(&r_shell_pd, "Q") / u_shell_1;
    let rel = (amp_simp - amp_shell).abs() / amp_shell;
    println!(
        "Slab P-Delta test: u1_simp={u_simp_1:.9e}, E_shell={e_shell:.3}, P_cr={p_cr:.3}, P_half={p_half:.3}, amp_simp={amp_simp:.6}, amp_shell={amp_shell:.6}, rel={rel:.3e}"
    );
    assert!(
        rel < 1e-3,
        "P-Delta amplification mismatch: simp={amp_simp:.6}, shell={amp_shell:.6}, rel={rel:.3e} (P_cr={p_cr:.2})"
    );
}

/// A simply supported plate under 10 kPa on its first `loaded` columns of elements: M12, V13 and V23 at joint
/// (i, j), the mean of the elements there.
struct Plate {
    size: [f64; 2],
    thickness: f64,
    nu: f64,
}

impl Plate {
    fn joint_means(&self, n: [usize; 2], loaded: usize, element: &str) -> Vec<Vec<[f64; 3]>> {
        let id = |i: usize, j: usize| format!("{i}_{j}");
        let (mut nodes, mut supports, mut areas, mut loads) = (vec![], vec![], vec![], vec![]);
        for j in 0..=n[1] {
            for i in 0..=n[0] {
                nodes.push(
                    serde_json::json!({"id": id(i, j), "x": self.size[0] * i as f64 / n[0] as f64,
                    "y": self.size[1] * j as f64 / n[1] as f64}),
                );
                let mut fix = vec!["ux", "uy", "rz"];
                let (end, side) = (i == 0 || i == n[0], j == 0 || j == n[1]);
                fix.extend((end || side).then_some("uz"));
                fix.extend(end.then_some("rx"));
                fix.extend(side.then_some("ry"));
                supports.push(serde_json::json!({"node": id(i, j), "fix": fix}));
                if i < n[0] && j < n[1] {
                    areas.push(serde_json::json!({"id": id(i, j), "section": "S",
                        "nodes": [id(i, j), id(i + 1, j), id(i + 1, j + 1), id(i, j + 1)]}));
                    if i < loaded {
                        loads.push(serde_json::json!({"area": id(i, j), "dir": "Z", "q": -10.0}));
                    }
                }
            }
        }
        let model = serde_json::json!({
            "version": 5, "mesh": "off", "drilling_stiffness": "off", "edge_ties": "off", "slab_element": element,
            "materials": [{"id": "C", "E": 30e6, "nu": self.nu}], "sections": [],
            "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": self.thickness}],
            "nodes": nodes, "supports": supports, "areas": areas, "load_cases": [{"id": "Q", "area_loads": loads}]
        });
        let result = analyze(&Model::from_json(&model.to_string()).unwrap()).unwrap();
        let mut sum = vec![vec![[0.0; 3]; n[1] + 1]; n[0] + 1];
        let mut count = vec![vec![0.0; n[1] + 1]; n[0] + 1];
        for c in result.cases[0].shells.iter().flat_map(|s| &s.corners) {
            let (i, j) = c.node.0.split_once('_').unwrap();
            let (i, j): (usize, usize) = (i.parse().unwrap(), j.parse().unwrap());
            for (s, v) in sum[i][j].iter_mut().zip([c.M12, c.V13, c.V23]) {
                *s += v;
            }
            count[i][j] += 1.0;
        }
        for (s, c) in sum.iter_mut().flatten().zip(count.iter().flatten()) {
            *s = s.map(|v| v / c);
        }
        sum
    }
}

/// Against the shell on a mesh twice as fine, the largest difference at a joint over the shell's largest value: M12
/// within 5 %, V13 and V23 within 25 % (limits set on the first plate, before the second was run).
#[test]
fn twisting_moments_and_shears_of_two_plates_follow_the_shell() {
    let first = Plate {
        size: [4.0, 3.0],
        thickness: 0.2,
        nu: 0.2,
    };
    let second = Plate {
        size: [6.0, 4.0],
        thickness: 0.25,
        nu: 0.3,
    };
    for (plate, n, loaded) in [(first, [8, 8], 8), (second, [12, 8], 6)] {
        let own = plate.joint_means(n, loaded, "simplified");
        let fine = plate.joint_means([2 * n[0], 2 * n[1]], 2 * loaded, "shell");
        for (c, (name, limit)) in [("M12", 0.05), ("V13", 0.25), ("V23", 0.25)]
            .into_iter()
            .enumerate()
        {
            let (mut most, mut largest) = (0.0f64, 0.0f64);
            for (i, column) in own.iter().enumerate() {
                for (j, v) in column.iter().enumerate() {
                    most = most.max((v[c] - fine[2 * i][2 * j][c]).abs());
                    largest = largest.max(fine[2 * i][2 * j][c].abs());
                }
            }
            assert!(most < limit * largest, "{name}: {most} of {largest}");
        }
    }
}

#[test]
fn corner_area_spring_and_beam_match_shell_slab() {
    let build = |simplified: bool| {
        let slab_key = if simplified {
            r#","version": 5, "slab_element": "simplified""#
        } else {
            r#","version": 2"#
        };
        let json = format!(
            r#"{{
                "mesh": "off",
                "drilling_stiffness": "off",
                "materials": [{{"id": "C", "E": 30e6, "nu": 0.2}}],
                "sections": [
                    {{"id": "B", "A": 0.12, "I22": 9e-4, "I33": 1.6e-3, "J": 5e-4, "As2": 0.1, "As3": 0.1}}
                ],
                "area_sections": [{{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.25}}],
                "area_spring_props": [{{"id": "AS", "u3": 1000.0, "one_sided": {{"u3": "compression"}}}}],
                "line_spring_props": [{{"id": "LS", "u2": 500.0}}],
                "nodes": [
                    {{"id": "1", "x": 0.0, "y": 0.0, "z": 0.0}},
                    {{"id": "2", "x": 2.0, "y": 0.0, "z": 0.0}},
                    {{"id": "3", "x": 2.0, "y": 2.0, "z": 0.0}},
                    {{"id": "4", "x": 0.0, "y": 2.0, "z": 0.0}},
                    {{"id": "5", "x": 2.0, "y": 0.0, "z": -3.0}}
                ],
                "frames": [
                    {{"id": "COL", "type": "frame", "nodes": ["5", "2"], "material": "C", "section": "B"}},
                    {{"id": "BM", "type": "frame", "nodes": ["1", "2"], "material": "C", "section": "B", "line_spring": "LS"}}
                ],
                "areas": [
                    {{"id": "S1", "nodes": ["1", "2", "3", "4"], "section": "S", "area_spring": "AS"}}
                ],
                "supports": [
                    {{"node": "1", "fix": ["ux", "uy"]}},
                    {{"node": "5", "fix": "fixed"}}
                ],
                "load_cases": [
                    {{"id": "G", "area_loads": [{{"area": "S1", "dir": "Z", "q": -10.0}}]}}
                ]
                {slab_key}
            }}"#
        );
        Model::from_json(&json).unwrap()
    };

    let r_shell = analyze(&build(false)).unwrap();
    let r_simp = analyze(&build(true)).unwrap();
    let c_shell = &r_shell.cases[0];
    let c_simp = &r_simp.cases[0];

    // With column & line spring, corner soil pressures are non-empty, keep the same order,
    // and are all engaged in compression (exact stiffness match is checked in springs::tests
    // and in pure_spring below, since 1-element DKQ vs P6b bending differs on the free corner).
    assert!(
        !c_shell.soil_pressures.is_empty(),
        "expected non-empty soil pressures"
    );
    assert_eq!(c_shell.soil_pressures.len(), c_simp.soil_pressures.len());
    for (a, b) in c_shell
        .soil_pressures
        .iter()
        .zip(c_simp.soil_pressures.iter())
    {
        assert_eq!(a.element, b.element);
        assert_eq!(a.node, b.node);
        assert!(
            a.pressure < 0.0 && b.pressure < 0.0,
            "expected compressive soil pressure at {}.{}: shell={}, simp={}",
            a.element,
            a.node,
            a.pressure,
            b.pressure
        );
    }

    // Pure area-spring rigid translation check (without column): exact match on uz and soil pressures.
    let pure_spring = |simplified: bool| {
        let slab_key = if simplified {
            r#","version": 5, "slab_element": "simplified""#
        } else {
            r#","version": 2"#
        };
        let json = format!(
            r#"{{
                "mesh": "off",
                "drilling_stiffness": "off",
                "materials": [{{"id": "C", "E": 30e6, "nu": 0.2}}],
                "sections": [],
                "area_sections": [{{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.25}}],
                "area_spring_props": [{{"id": "AS", "u3": 1000.0, "one_sided": {{"u3": "compression"}}}}],
                "nodes": [
                    {{"id": "1", "x": 0.0, "y": 0.0, "z": 0.0}},
                    {{"id": "2", "x": 2.0, "y": 0.0, "z": 0.0}},
                    {{"id": "3", "x": 2.0, "y": 2.0, "z": 0.0}},
                    {{"id": "4", "x": 0.0, "y": 2.0, "z": 0.0}}
                ],
                "areas": [
                    {{"id": "S1", "nodes": ["1", "2", "3", "4"], "section": "S", "area_spring": "AS"}}
                ],
                "supports": [
                    {{"node": "1", "fix": ["ux", "uy", "rz"]}},
                    {{"node": "2", "fix": ["uy"]}}
                ],
                "load_cases": [
                    {{"id": "G", "area_loads": [{{"area": "S1", "dir": "Z", "q": -10.0}}]}}
                ]
                {slab_key}
            }}"#
        );
        analyze(&Model::from_json(&json).unwrap()).unwrap()
    };
    let p_shell = pure_spring(false);
    let p_simp = pure_spring(true);
    assert_eq!(p_shell.cases[0].soil_pressures.len(), 4);
    assert_eq!(
        p_shell.cases[0].soil_pressures.len(),
        p_simp.cases[0].soil_pressures.len()
    );
    for (a, b) in p_shell.cases[0]
        .soil_pressures
        .iter()
        .zip(&p_simp.cases[0].soil_pressures)
    {
        assert_eq!(a.element, b.element);
        assert_eq!(a.node, b.node);
        assert!((a.pressure - b.pressure).abs() < 1e-9);
        assert!((a.pressure - (-10.0)).abs() < 1e-9);
    }
    for d in &p_simp.cases[0].displacements {
        let ds = p_shell.cases[0]
            .displacements
            .iter()
            .find(|x| x.node == d.node)
            .unwrap();
        assert!(
            (d.values.uz - ds.values.uz).abs() < 1e-9,
            "uz mismatch at {}: simp={}, shell={}",
            d.node,
            d.values.uz,
            ds.values.uz
        );
        assert!(
            (d.values.uz - (-0.01)).abs() < 1e-9,
            "expected -0.01 at {}, got {}",
            d.node,
            d.values.uz
        );
    }
}

#[test]
fn non_rectangular_and_triangular_floors_are_refused_by_name() {
    let skew_json = r#"{
        "version": 5,
        "slab_element": "simplified",
        "materials": [{"id": "C", "E": 30e6, "nu": 0.2}],
        "sections": [],
        "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.25}],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 2.0, "y": 0.0, "z": 0.0},
            {"id": "3", "x": 2.2, "y": 2.0, "z": 0.0},
            {"id": "4", "x": 0.0, "y": 2.0, "z": 0.0}
        ],
        "areas": [{"id": "S_SKEW", "nodes": ["1", "2", "3", "4"], "section": "S"}],
        "supports": [{"node": "1", "fix": "fixed"}, {"node": "2", "fix": "fixed"}],
        "load_cases": [{"id": "L", "node_loads": [{"node": "3", "fz": -10.0}]}]
    }"#;
    let err = Model::from_json(skew_json).unwrap_err().to_string();
    assert!(
        err.contains("S_SKEW"),
        "expected area id S_SKEW in error, got: {err}"
    );
    // What helps: the mesh and the axes first, digits only with the General mesh.
    assert!(
        err.contains(
            "set the floor mesh to Rectangular and turn the floors' local axes along their edges"
        ) && err.contains("with the General mesh give the coordinates with at least 9 digits"),
        "{err}"
    );

    let tri_json = r#"{
        "version": 5,
        "slab_element": "simplified",
        "materials": [{"id": "C", "E": 30e6, "nu": 0.2}],
        "sections": [],
        "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.25}],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 2.0, "y": 0.0, "z": 0.0},
            {"id": "3", "x": 0.0, "y": 2.0, "z": 0.0}
        ],
        "areas": [{"id": "S_TRI", "nodes": ["1", "2", "3"], "section": "S"}],
        "supports": [{"node": "1", "fix": "fixed"}, {"node": "2", "fix": "fixed"}],
        "load_cases": [{"id": "L", "node_loads": [{"node": "3", "fz": -10.0}]}]
    }"#;
    let err = Model::from_json(tri_json).unwrap_err().to_string();
    assert!(
        err.contains("S_TRI"),
        "expected area id S_TRI in error, got: {err}"
    );

    // A triangular vertical wall is untouched by slab_element: simplified.
    let wall_tri_json = r#"{
        "version": 5,
        "slab_element": "simplified",
        "materials": [{"id": "C", "E": 30e6, "nu": 0.2}],
        "sections": [],
        "area_sections": [{"id": "W", "type": "shell-thin", "material": "C", "thickness": 0.25}],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 2.0, "y": 0.0, "z": 0.0},
            {"id": "3", "x": 0.0, "y": 0.0, "z": 3.0}
        ],
        "areas": [{"id": "W_TRI", "nodes": ["1", "2", "3"], "section": "W"}],
        "supports": [
            {"node": "1", "fix": "fixed"},
            {"node": "2", "fix": "fixed"},
            {"node": "3", "fix": "pinned"}
        ],
        "load_cases": [{"id": "L", "node_loads": [{"node": "3", "fx": 10.0}]}]
    }"#;
    assert!(analyze(&Model::from_json(wall_tri_json).unwrap()).is_ok());
}

#[test]
fn format_5_versioning_and_old_model_round_trip() {
    let old = plate_strip_model(30e6, false, None);
    assert_eq!(old.format_needed(), 1);
    let old_json = serde_json::to_string_pretty(&old).unwrap();
    let old_val: serde_json::Value = serde_json::from_str(&old_json).unwrap();
    assert!(
        old_val.get("slab_element").is_none(),
        "default slab_element must be omitted on write"
    );
    // Round-trip keeps exact bytes.
    let old2 = serde_json::to_string_pretty(&Model::from_json(&old_json).unwrap()).unwrap();
    assert_eq!(old_json, old2);

    let simp = plate_strip_model(30e6, true, None);
    assert_eq!(simp.format_needed(), 5);
    let simp_json = serde_json::to_string_pretty(&simp).unwrap();
    let simp_val: serde_json::Value = serde_json::from_str(&simp_json).unwrap();
    assert_eq!(simp_val["version"].as_u64(), Some(5));
    assert_eq!(simp_val["slab_element"].as_str(), Some("simplified"));

    // Simplified slab without version 5 is refused by check.
    let missing_ver = simp_json.replace(r#""version": 5,"#, "");
    let err = Model::from_json(&missing_ver).unwrap_err().to_string();
    assert!(
        err.contains("slab_element") && err.contains("format 5"),
        "expected format 5 error, got: {err}"
    );
}

#[test]
fn direct_history_rayleigh_stiffness_damping_decays_simplified_slab() {
    let run_strip = |simplified: bool, a1: f64| -> f64 {
        let mut nodes = Vec::new();
        let mut supports = Vec::new();
        let mut masses = Vec::new();
        for ix in 0..=4 {
            for iy in 0..=1 {
                let id = format!("n{ix}_{iy}");
                nodes.push(serde_json::json!({
                    "id": id,
                    "x": ix as f64,
                    "y": iy as f64,
                    "z": 0.0
                }));
                if ix == 0 {
                    supports.push(serde_json::json!({"node": id, "fix": "fixed"}));
                } else {
                    masses.push(serde_json::json!({"node": id, "uz": 0.3}));
                }
            }
        }
        let mut areas = Vec::new();
        for ix in 0..4 {
            areas.push(serde_json::json!({
                "id": format!("e{ix}"),
                "nodes": [
                    format!("n{ix}_0"),
                    format!("n{}_0", ix + 1),
                    format!("n{}_1", ix + 1),
                    format!("n{ix}_1")
                ],
                "section": "S",
                "type": "floor"
            }));
        }
        let mut val = serde_json::json!({
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "mesh": "off",
            "drilling_stiffness": "off",
            "materials": [{"id": "C", "E": 30_000_000.0, "nu": 0.2, "weight": 0.0}],
            "sections": [],
            "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.25}],
            "nodes": nodes,
            "frames": [],
            "areas": areas,
            "supports": supports,
            "masses": masses,
            "mass_source": {"elements": false, "joint_masses": true, "lateral_only": false, "lump_at_stories": false},
            "monitors": [{"id": "tip_uz", "joint": "n4_0", "dof": "UZ"}],
            "load_cases": [],
            "time_functions": [{
                "id": "PULSE",
                "points": [[0.0, 0.0], [0.01, 1.0], [0.02, 0.0], [1.5, 0.0]]
            }],
            "history_cases": [{
                "id": "DH",
                "type": "direct",
                "nonlinear": false,
                "loads": [{"dir": "Z", "function": "PULSE", "scale": 1.0}],
                "steps": {"count": 600, "dt": 0.002},
                "integration": {"method": "newmark"},
                "damping": {"rayleigh": {"mass": 0.0, "stiffness": a1}}
            }]
        });
        if simplified {
            val["slab_element"] = serde_json::json!("simplified");
        }
        let m = Model::from_json(&val.to_string()).unwrap();
        let res = analyze(&m).unwrap();
        let head = res
            .cases
            .iter()
            .find(|c| c.id.0 == "DH" && c.history.is_some())
            .expect("DH history head");
        let hist = &head.history.as_ref().unwrap().history;
        let q3 = (hist.len() * 3) / 4;
        hist[q3..]
            .iter()
            .map(|row| row[0].abs())
            .fold(0.0_f64, f64::max)
    };

    let shell_damped = run_strip(false, 0.01);
    let simp_damped = run_strip(true, 0.01);
    let simp_undamped = run_strip(true, 0.0);

    eprintln!(
        "direct_history_rayleigh: shell(a1=0.01)={shell_damped:.6e}, simp(a1=0.01)={simp_damped:.6e}, simp(a1=0)={simp_undamped:.6e}"
    );
    assert!(
        simp_undamped > 1e-4,
        "expected undamped simplified slab to keep vibrating, got {simp_undamped:.6e}"
    );
    assert!(
        simp_damped < 1e-6 && simp_damped < 1e-3 * simp_undamped,
        "expected stiffness-damped simplified slab to decay, got simp_damped={simp_damped:.6e}, simp_undamped={simp_undamped:.6e}"
    );
    assert!(
        shell_damped < 1e-6,
        "expected stiffness-damped shell slab to decay, got {shell_damped:.6e}"
    );
}

#[test]
fn b59_wsf_semi_rigid_floor_wind_finds_simplified_slab() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../tests/benchmarks/b59_diaphragm_centres/model.json");
    let raw = std::fs::read_to_string(&path).expect("read b59 model");
    let mut val: serde_json::Value = serde_json::from_str(&raw).unwrap();
    val["version"] = serde_json::json!(5);
    val["slab_element"] = serde_json::json!("simplified");
    let m = Model::from_json(&val.to_string()).unwrap();
    let res = analyze(&m).unwrap();
    for note in &res.notes {
        assert!(
            !note.contains("lies on no floor element of the diaphragm"),
            "unexpected missing-floor note on simplified slab b59: {note}"
        );
    }
    let wsf = res
        .cases
        .iter()
        .find(|c| c.id.0 == "WSF")
        .expect("WSF case in b59");
    assert!(
        !wsf.displacements.is_empty(),
        "WSF case must produce displacements"
    );
}
