//! Integration tests for `"wall_element": "simplified"`:
//! - geometric stiffness (P-Delta top-sway amplification against a stiffness-matched shell wall),
//! - frame-to-wall corner springs,
//! - rectangular-wall-only validation,
//! - format 5 serialization and untouched round-trip for models without the key.

use osab_solver::{analyze, Model};

fn cantilever_wall_model(e: f64, simplified: bool, p_axial: Option<f64>) -> Model {
    let wall_key = if simplified {
        r#","version": 5, "wall_element": "simplified""#
    } else {
        ""
    };
    let pdelta = match p_axial {
        Some(p) => format!(
            r#","p_delta": {{"method": "loads", "loads": [{{"case": "G", "scale": 1.0}}]}}
               ,"load_cases": [
                   {{"id": "G", "node_loads": [{{"node": "3", "fz": {half}}}, {{"node": "4", "fz": {half}}}]}},
                   {{"id": "H", "node_loads": [{{"node": "3", "fx": 50.0}}, {{"node": "4", "fx": 50.0}}]}}
               ]"#,
            half = -0.5 * p
        ),
        None => r#","load_cases": [
                   {"id": "H", "node_loads": [{"node": "3", "fx": 50.0}, {"node": "4", "fx": 50.0}]}
               ]"#
        .to_string(),
    };
    let json = format!(
        r#"{{
            "materials": [{{"id": "C", "E": {e}, "nu": 0.2}}],
            "sections": [],
            "area_sections": [{{"id": "W", "type": "shell-thin", "material": "C", "thickness": 0.25}}],
            "nodes": [
                {{"id": "1", "x": 0.0, "y": 0.0, "z": 0.0}},
                {{"id": "2", "x": 2.0, "y": 0.0, "z": 0.0}},
                {{"id": "3", "x": 2.0, "y": 0.0, "z": 3.0}},
                {{"id": "4", "x": 0.0, "y": 0.0, "z": 3.0}}
            ],
            "areas": [{{"id": "W1", "nodes": ["1", "2", "3", "4"], "section": "W"}}],
            "supports": [
                {{"node": "1", "fix": "fixed"}},
                {{"node": "2", "fix": "fixed"}}
            ]
            {wall_key}
            {pdelta}
        }}"#
    );
    Model::from_json(&json).unwrap()
}

fn top_ux(res: &osab_solver::Results, case_id: &str) -> f64 {
    let case = res.cases.iter().find(|c| c.id.0 == case_id).unwrap();
    let u3 = case
        .displacements
        .iter()
        .find(|d| d.node.0 == "3")
        .unwrap()
        .values
        .ux;
    let u4 = case
        .displacements
        .iter()
        .find(|d| d.node.0 == "4")
        .unwrap()
        .values
        .ux;
    0.5 * (u3 + u4)
}

#[test]
fn pdelta_top_sway_amplification_matches_equal_stiffness_shell_wall() {
    // Cantilever wall 2.0 x 3.0 x 0.25 m, 1 element.
    // Match first-order lateral stiffness between simplified wall and shell wall by scaling shell E.
    let e_simp = 30e6;
    let r_simp_1 = analyze(&cantilever_wall_model(e_simp, true, None)).unwrap();
    let u_simp_1 = top_ux(&r_simp_1, "H");

    let r_shell_ref = analyze(&cantilever_wall_model(e_simp, false, None)).unwrap();
    let u_shell_ref = top_ux(&r_shell_ref, "H");
    let e_shell = e_simp * (u_shell_ref / u_simp_1);

    let r_shell_1 = analyze(&cantilever_wall_model(e_shell, false, None)).unwrap();
    let u_shell_1 = top_ux(&r_shell_1, "H");
    assert!(
        ((u_shell_1 - u_simp_1) / u_simp_1).abs() < 1e-12,
        "first-order sway mismatch: simp={u_simp_1:.9e}, shell={u_shell_1:.9e}"
    );

    // Find the elastic buckling load of the simplified wall under 1000 kN axial compression
    // via a buckling case, then apply half that buckling load in P-Delta.
    let mut b_model: serde_json::Value =
        serde_json::to_value(cantilever_wall_model(e_simp, true, None)).unwrap();
    b_model["load_patterns"] = serde_json::json!([
        {"id": "G", "node_loads": [{"node": "3", "fz": -500.0}, {"node": "4", "fz": -500.0}]}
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

    let r_simp_pd = analyze(&cantilever_wall_model(e_simp, true, Some(p_half))).unwrap();
    let r_shell_pd = analyze(&cantilever_wall_model(e_shell, false, Some(p_half))).unwrap();
    let amp_simp = top_ux(&r_simp_pd, "H") / u_simp_1;
    let amp_shell = top_ux(&r_shell_pd, "H") / u_shell_1;
    let rel = (amp_simp - amp_shell).abs() / amp_shell;
    println!(
        "P-Delta test: u1_simp={u_simp_1:.9e}, E_shell={e_shell:.3}, P_cr={p_cr:.3}, P_half={p_half:.3}, amp_simp={amp_simp:.6}, amp_shell={amp_shell:.6}, rel={rel:.3e}"
    );
    assert!(
        rel < 1e-3,
        "P-Delta amplification mismatch: simp={amp_simp:.6}, shell={amp_shell:.6}, rel={rel:.3e} (P_cr={p_cr:.2})"
    );
}

#[test]
fn non_rectangular_and_triangular_walls_are_refused_by_name() {
    let skew_json = r#"{
        "version": 5,
        "wall_element": "simplified",
        "materials": [{"id": "C", "E": 30e6, "nu": 0.2}],
        "sections": [],
        "area_sections": [{"id": "W", "type": "shell-thin", "material": "C", "thickness": 0.25}],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 2.0, "y": 0.0, "z": 0.0},
            {"id": "3", "x": 2.2, "y": 0.0, "z": 3.0},
            {"id": "4", "x": 0.0, "y": 0.0, "z": 3.0}
        ],
        "areas": [{"id": "W_SKEW", "nodes": ["1", "2", "3", "4"], "section": "W"}],
        "supports": [{"node": "1", "fix": "fixed"}, {"node": "2", "fix": "fixed"}],
        "load_cases": [{"id": "L", "node_loads": [{"node": "3", "fx": 10.0}]}]
    }"#;
    let err = Model::from_json(skew_json).unwrap_err().to_string();
    assert!(
        err.contains("W_SKEW"),
        "expected area id W_SKEW in error, got: {err}"
    );

    let tri_json = r#"{
        "version": 5,
        "wall_element": "simplified",
        "materials": [{"id": "C", "E": 30e6, "nu": 0.2}],
        "sections": [],
        "area_sections": [{"id": "W", "type": "shell-thin", "material": "C", "thickness": 0.25}],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 2.0, "y": 0.0, "z": 0.0},
            {"id": "3", "x": 0.0, "y": 0.0, "z": 3.0}
        ],
        "areas": [{"id": "W_TRI", "nodes": ["1", "2", "3"], "section": "W"}],
        "supports": [{"node": "1", "fix": "fixed"}, {"node": "2", "fix": "fixed"}],
        "load_cases": [{"id": "L", "node_loads": [{"node": "3", "fx": 10.0}]}]
    }"#;
    let err = Model::from_json(tri_json).unwrap_err().to_string();
    assert!(
        err.contains("W_TRI"),
        "expected area id W_TRI in error, got: {err}"
    );

    // A triangular horizontal floor slab is untouched by wall_element: simplified.
    let floor_tri_json = r#"{
        "version": 5,
        "wall_element": "simplified",
        "materials": [{"id": "C", "E": 30e6, "nu": 0.2}],
        "sections": [],
        "area_sections": [{"id": "S", "type": "shell-thin", "material": "C", "thickness": 0.2}],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 2.0, "y": 0.0, "z": 0.0},
            {"id": "3", "x": 0.0, "y": 2.0, "z": 0.0}
        ],
        "areas": [{"id": "S_TRI", "nodes": ["1", "2", "3"], "section": "S"}],
        "supports": [
            {"node": "1", "fix": "fixed"},
            {"node": "2", "fix": "fixed"},
            {"node": "3", "fix": "pinned"}
        ],
        "load_cases": [{"id": "L", "node_loads": [{"node": "3", "fz": -10.0}]}]
    }"#;
    assert!(analyze(&Model::from_json(floor_tri_json).unwrap()).is_ok());
}

#[test]
fn format_5_versioning_and_old_model_round_trip() {
    let old = cantilever_wall_model(30e6, false, None);
    assert_eq!(old.format_needed(), 1);
    let old_json = serde_json::to_string_pretty(&old).unwrap();
    let old_val: serde_json::Value = serde_json::from_str(&old_json).unwrap();
    assert!(
        old_val.get("wall_element").is_none(),
        "default wall_element must be omitted on write"
    );
    // Round-trip keeps exact bytes.
    let old2 = serde_json::to_string_pretty(&Model::from_json(&old_json).unwrap()).unwrap();
    assert_eq!(old_json, old2);

    let simp = cantilever_wall_model(30e6, true, None);
    assert_eq!(simp.format_needed(), 5);
    let simp_json = serde_json::to_string_pretty(&simp).unwrap();
    let simp_val: serde_json::Value = serde_json::from_str(&simp_json).unwrap();
    assert_eq!(simp_val["version"].as_u64(), Some(5));
    assert_eq!(simp_val["wall_element"].as_str(), Some("simplified"));

    // Simplified wall without version 5 is refused by check.
    let missing_ver = simp_json.replace(r#""version": 5,"#, "");
    let err = Model::from_json(&missing_ver).unwrap_err().to_string();
    assert!(
        err.contains("wall_element") && err.contains("format 5"),
        "expected format 5 error, got: {err}"
    );
}
