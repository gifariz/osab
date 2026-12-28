//! Staged construction with nonlinear components and P-Delta.

use osab_solver::results::{CaseResults, Step};
use osab_solver::{analyze, Model};
use serde_json::{json, Value};

fn near(got: f64, want: f64, rel: f64, label: &str) {
    let tol = (rel * want.abs()).max(1e-12);
    assert!(
        (got - want).abs() <= tol,
        "{label}: got {got:.15e}, want {want:.15e} (diff {:.3e}, tol {tol:.3e})",
        (got - want).abs()
    );
}

fn disp(case: &CaseResults, node: &str) -> [f64; 6] {
    case.displacements
        .iter()
        .find(|d| d.node.0 == node)
        .unwrap_or_else(|| panic!("missing node {node}"))
        .values
        .as_array()
}

fn react(case: &CaseResults, node: &str) -> [f64; 6] {
    case.reactions
        .iter()
        .find(|r| r.node.0 == node)
        .unwrap_or_else(|| panic!("missing reaction {node}"))
        .values
        .as_array()
}

fn link_p(case: &CaseResults, id: &str) -> f64 {
    case.links
        .iter()
        .find(|l| l.element.0 == id)
        .unwrap_or_else(|| panic!("missing link {id}"))
        .stations[0]
        .P
}

fn link_u1(case: &CaseResults, id: &str) -> f64 {
    case.link_deformations
        .iter()
        .find(|l| l.element.0 == id)
        .unwrap_or_else(|| panic!("missing link deformation {id}"))
        .u[0]
}

fn soil(case: &CaseResults, area: &str, node: &str) -> f64 {
    case.soil_pressures
        .iter()
        .find(|s| s.element.0 == area && s.node.0 == node)
        .unwrap_or_else(|| panic!("missing soil pressure {area}@{node}"))
        .pressure
}

/// Tests 4 & 5: bar of 80,000 kN/m with 40 kN compression; add gap of 160,000 kN/m (opening 0.001 m)
/// beside it; 100 kN more; then remove the gap. Also checks an unloaded add stage moves <= 1e-12.
#[test]
fn test_4_and_5_late_gap_and_removal() {
    // Bar (EA/L = 80,000 kN/m: E = 8e6, A = 0.01, L = 1.0) and gap link in parallel along +X
    // between fixed node 1 (x=0) and free node 2 (x=1, UX free only).
    // Compression load is in -X at node 2 so u_2 < 0 and gap d = u_2 - u_1 < 0 closes at -0.001 m.
    let v = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "M", "E": 8.0e6, "nu": 0.25}],
        "sections": [{"id": "BAR", "A": 0.01, "I22": 1e-4, "I33": 1e-4, "J": 1e-4}],
        "link_properties": [{
            "id": "GAP",
            "stiffness": {"U1": 160000.0},
            "nonlinear": {"U1": {"law": "gap", "stiffness": 160000.0, "opening": 0.001}}
        }],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 1.0, "y": 0.0, "z": 0.0}
        ],
        "supports": [
            {"node": "1", "fix": "fixed"},
            {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
        ],
        "frames": [
            {"id": "B1", "type": "truss", "nodes": ["1", "2"], "material": "M", "section": "BAR"}
        ],
        "links": [
            {"id": "G1", "type": "linear", "nodes": ["1", "2"], "property": "GAP"}
        ],
        "groups": [
            {"id": "BAR_G", "frames": ["B1"]},
            {"id": "GAP_G", "links": ["G1"]}
        ],
        "load_patterns": [
            {"id": "P40", "node_loads": [{"node": "2", "fx": -40.0}]},
            {"id": "P80", "node_loads": [{"node": "2", "fx": -80.0}]},
            {"id": "P20", "node_loads": [{"node": "2", "fx": -20.0}]},
            {"id": "P100", "node_loads": [{"node": "2", "fx": -100.0}]}
        ],
        "load_cases": [
            {
                "id": "BUILD",
                "nonlinear": {
                    "save_stages": "each",
                    "tolerance": 1e-11,
                    "stages": [
                        {"name": "S1", "add": [{"group": "BAR_G"}], "loads": [{"pattern": "P40", "on": "all"}]},
                        {"name": "S2_ADD", "add": [{"group": "GAP_G"}]},
                        {"name": "S3_TOUCH", "loads": [{"pattern": "P80", "on": "all"}]},
                        {"name": "S4_END", "loads": [{"pattern": "P20", "on": "all"}]},
                        {"name": "S5_REM", "remove": [{"group": "GAP_G"}]}
                    ]
                }
            },
            {
                "id": "ONE_PUSH",
                "nonlinear": {
                    "save_stages": "each",
                    "stages": [
                        {"name": "S1", "add": [{"group": "BAR_G"}], "loads": [{"pattern": "P40", "on": "all"}]},
                        {"name": "S2", "add": [{"group": "GAP_G"}], "loads": [{"pattern": "P100", "on": "all"}]},
                        {"name": "S3", "remove": [{"group": "GAP_G"}]}
                    ]
                }
            }
        ]
    });

    let m = Model::from_json(&v.to_string()).unwrap();
    let r = osab_solver::analyze(&m).unwrap();
    let snaps: Vec<_> = r
        .cases
        .iter()
        .filter(|c| c.id.0 == "BUILD" && c.stage.is_some())
        .collect();
    assert_eq!(snaps.len(), 5);

    // S1: 40 kN on bar alone -> ux = -5e-4 m, bar P = -40 kN, gap = 0.
    near(disp(snaps[0], "2")[0], -5.0e-4, 1e-9, "S1 ux");
    near(snaps[0].frames[0].stations[0].P, -40.0, 1e-9, "S1 bar P");
    near(link_p(snaps[0], "G1"), 0.0, 1e-12, "S1 gap P");
    near(link_u1(snaps[0], "G1"), 0.0, 1e-12, "S1 gap u1");
    assert!(snaps[0].equilibrium.as_ref().unwrap().is_ok());

    // S2_ADD: adding gap without load changes nothing (<= 1e-12).
    near(disp(snaps[1], "2")[0], -5.0e-4, 1e-12, "S2 ux");
    near(link_p(snaps[1], "G1"), 0.0, 1e-12, "S2 gap P");
    near(link_u1(snaps[1], "G1"), 0.0, 1e-12, "S2 gap u1");
    assert!(snaps[1].equilibrium.as_ref().unwrap().is_ok());

    // S3_TOUCH: 80 kN more (120 kN total): ux = -0.0015 m (gap moved -0.001 m, just touching, force 0).
    near(disp(snaps[2], "2")[0], -0.0015, 1e-9, "S3 ux");
    near(snaps[2].frames[0].stations[0].P, -120.0, 1e-9, "S3 bar P");
    near(link_p(snaps[2], "G1"), 0.0, 1e-12, "S3 gap P");
    near(link_u1(snaps[2], "G1"), -0.001, 1e-9, "S3 gap u1");
    assert!(snaps[2].equilibrium.as_ref().unwrap().is_ok());

    // S4_END: 20 kN more (140 kN total): ux = -0.0015 - 20/240000 = -0.0015833333333333333 m,
    // bar P = -126.66666666666667 kN, gap P = -13.333333333333334 kN.
    let ux_end = -0.0015 - 20.0 / 240_000.0;
    let bar_end = -120.0 - 20.0 / 3.0;
    let gap_end = -40.0 / 3.0;
    near(disp(snaps[3], "2")[0], ux_end, 1e-9, "S4 ux");
    near(snaps[3].frames[0].stations[0].P, bar_end, 1e-9, "S4 bar P");
    near(link_p(snaps[3], "G1"), gap_end, 1e-9, "S4 gap P");
    near(
        link_u1(snaps[3], "G1"),
        ux_end - (-5.0e-4),
        1e-9,
        "S4 gap u1",
    );
    near(react(snaps[3], "1")[0], 140.0, 1e-9, "S4 reaction FX");
    assert!(snaps[3].equilibrium.as_ref().unwrap().is_ok());

    // Test 5 (S5_REM): gap removed -> ux = -0.00175 m, bar P = -140 kN, gap P = 0.
    near(disp(snaps[4], "2")[0], -0.00175, 1e-9, "S5 ux");
    near(snaps[4].frames[0].stations[0].P, -140.0, 1e-9, "S5 bar P");
    near(link_p(snaps[4], "G1"), 0.0, 1e-12, "S5 gap P");
    near(link_u1(snaps[4], "G1"), 0.0, 1e-12, "S5 gap u1");
    near(react(snaps[4], "1")[0], 140.0, 1e-9, "S5 reaction FX");
    assert!(snaps[4].equilibrium.as_ref().unwrap().is_ok());

    // ONE_PUSH (add gap and apply full 100 kN in one stage): exact same end and post-removal values.
    let push: Vec<_> = r
        .cases
        .iter()
        .filter(|c| c.id.0 == "ONE_PUSH" && c.stage.is_some())
        .collect();
    assert_eq!(push.len(), 3);
    near(disp(push[1], "2")[0], ux_end, 1e-9, "ONE_PUSH S2 ux");
    near(
        push[1].frames[0].stations[0].P,
        bar_end,
        1e-9,
        "ONE_PUSH S2 bar P",
    );
    near(link_p(push[1], "G1"), gap_end, 1e-9, "ONE_PUSH S2 gap P");
    near(disp(push[2], "2")[0], -0.00175, 1e-9, "ONE_PUSH S3 ux");
    near(
        push[2].frames[0].stations[0].P,
        -140.0,
        1e-9,
        "ONE_PUSH S3 bar P",
    );
    assert!(push[1].equilibrium.as_ref().unwrap().is_ok());
    assert!(push[2].equilibrium.as_ref().unwrap().is_ok());
}

/// Test 11: a mat of two parts on compression-only area springs, the second part added late:
/// each spring's force and soil pressure count from its own start, including simultaneous
/// compression on part 1 and lift-off on part 2 at the shared joints.
#[test]
fn test_11_two_part_mat_on_compression_only_springs() {
    // Two 2 m x 2 m square slabs: SLAB1 (1,2,3,4) and SLAB2 (2,5,6,3), area spring u3 = 4000 kN/m^3
    // compression-only -> each corner share has k = 4000 * (4/4) = 4000 kN/m.
    // All 6 joints restrained in UX, UY, RX, RY, RZ (only UZ free).
    // Stage 1: add SLAB1, -40 kN at 1,2,3,4 -> uz = -0.01 m at 1..4; SLAB1 pressure = -40 kN/m^2.
    // Stage 2: add SLAB2 (no load) -> SLAB2 starts at (-0.01, 0, 0, -0.01); nothing moves, SLAB2 pressure = 0.
    // Stage 3: -20 kN at 1,4,5,6 and -40 kN at 2,3 -> rigid move dw = -0.005 m everywhere (zero bending!):
    //   SLAB1 at -0.015 m (pressure -60 kN/m^2, 60 kN/corner),
    //   SLAB2 at dw = -0.005 m (pressure -20 kN/m^2, 20 kN/corner),
    //   reactions: 60 at 1,4; 80 at 2,3; 20 at 5,6.
    // Stage 4: unload by +20 at 5,6, +40 at 2,3, +20 at 1,4, plus +10 upward at 1,2,3,4 (total +30 at 1,4, +50 at 2,3, +20 at 5,6):
    //   SLAB2 lifts off at all 4 corners (dw = +0.0025 m above its start -> pressure 0.0, force 0.0!),
    //   SLAB1 stays in compression at uz = -0.0075 m (pressure -30 kN/m^2, reactions 30 at 1..4, 0 at 5,6)!
    let v = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "C", "E": 24e6, "nu": 0.0}],
        "sections": [],
        "area_sections": [{"id": "MAT", "type": "shell-thin", "material": "C", "thickness": 0.5}],
        "area_spring_props": [{
            "id": "SOIL",
            "u3": 4000.0,
            "one_sided": {"u3": "compression"}
        }],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 2.0, "y": 0.0, "z": 0.0},
            {"id": "3", "x": 2.0, "y": 2.0, "z": 0.0},
            {"id": "4", "x": 0.0, "y": 2.0, "z": 0.0},
            {"id": "5", "x": 4.0, "y": 0.0, "z": 0.0},
            {"id": "6", "x": 4.0, "y": 2.0, "z": 0.0}
        ],
        "supports": [
            {"node": "1", "fix": ["ux", "uy", "rx", "ry", "rz"]},
            {"node": "2", "fix": ["ux", "uy", "rx", "ry", "rz"]},
            {"node": "3", "fix": ["ux", "uy", "rx", "ry", "rz"]},
            {"node": "4", "fix": ["ux", "uy", "rx", "ry", "rz"]},
            {"node": "5", "fix": ["ux", "uy", "rx", "ry", "rz"]},
            {"node": "6", "fix": ["ux", "uy", "rx", "ry", "rz"]}
        ],
        "frames": [],
        "areas": [
            {"id": "SLAB1", "nodes": ["1", "2", "3", "4"], "section": "MAT", "area_spring": "SOIL"},
            {"id": "SLAB2", "nodes": ["2", "5", "6", "3"], "section": "MAT", "area_spring": "SOIL"}
        ],
        "groups": [
            {"id": "G1", "areas": ["SLAB1"]},
            {"id": "G2", "areas": ["SLAB2"]}
        ],
        "load_patterns": [
            {"id": "L1", "node_loads": [
                {"node": "1", "fz": -40.0}, {"node": "2", "fz": -40.0},
                {"node": "3", "fz": -40.0}, {"node": "4", "fz": -40.0}
            ]},
            {"id": "L3", "node_loads": [
                {"node": "1", "fz": -20.0}, {"node": "2", "fz": -40.0},
                {"node": "3", "fz": -40.0}, {"node": "4", "fz": -20.0},
                {"node": "5", "fz": -20.0}, {"node": "6", "fz": -20.0}
            ]},
            {"id": "L4", "node_loads": [
                {"node": "1", "fz": 30.0}, {"node": "2", "fz": 50.0},
                {"node": "3", "fz": 50.0}, {"node": "4", "fz": 30.0},
                {"node": "5", "fz": 20.0}, {"node": "6", "fz": 20.0}
            ]}
        ],
        "load_cases": [{
            "id": "BUILD",
            "nonlinear": {
                "save_stages": "each",
                "stages": [
                    {"name": "S1", "add": [{"group": "G1"}], "loads": [{"pattern": "L1", "on": "all"}]},
                    {"name": "S2", "add": [{"group": "G2"}]},
                    {"name": "S3", "loads": [{"pattern": "L3", "on": "all"}]},
                    {"name": "S4", "loads": [{"pattern": "L4", "on": "all"}]}
                ]
            }
        }]
    });

    let r = osab_solver::analyze(&Model::from_json(&v.to_string()).unwrap()).unwrap();
    let s: Vec<_> = r.cases.iter().filter(|c| c.stage.is_some()).collect();
    assert_eq!(s.len(), 4);
    for (k, c) in s.iter().enumerate() {
        assert!(
            c.equilibrium.as_ref().unwrap().is_ok(),
            "stage {k} equilibrium"
        );
    }

    // S1: SLAB1 at -0.01 m, pressure -40; SLAB2 absent (pressure 0).
    for n in ["1", "2", "3", "4"] {
        near(disp(s[0], n)[2], -0.01, 1e-9, &format!("S1 uz {n}"));
        near(
            soil(s[0], "SLAB1", n),
            -40.0,
            1e-9,
            &format!("S1 soil1 {n}"),
        );
        near(react(s[0], n)[2], 40.0, 1e-9, &format!("S1 rz {n}"));
    }
    for n in ["2", "5", "6", "3"] {
        near(soil(s[0], "SLAB2", n), 0.0, 1e-12, &format!("S1 soil2 {n}"));
    }

    // S2: SLAB2 added free of stress.
    for n in ["2", "5", "6", "3"] {
        near(soil(s[1], "SLAB2", n), 0.0, 1e-12, &format!("S2 soil2 {n}"));
    }
    for n in ["1", "2", "3", "4"] {
        near(
            soil(s[1], "SLAB1", n),
            -40.0,
            1e-9,
            &format!("S2 soil1 {n}"),
        );
    }

    // S3: rigid settlement dw = -0.005 m -> SLAB1 at -60, SLAB2 at -20.
    for n in ["1", "2", "3", "4"] {
        near(disp(s[2], n)[2], -0.015, 1e-9, &format!("S3 uz {n}"));
        near(
            soil(s[2], "SLAB1", n),
            -60.0,
            1e-9,
            &format!("S3 soil1 {n}"),
        );
    }
    for n in ["2", "5", "6", "3"] {
        near(
            soil(s[2], "SLAB2", n),
            -20.0,
            1e-9,
            &format!("S3 soil2 {n}"),
        );
    }
    near(react(s[2], "1")[2], 60.0, 1e-9, "S3 rz 1");
    near(react(s[2], "2")[2], 80.0, 1e-9, "S3 rz 2");
    near(react(s[2], "3")[2], 80.0, 1e-9, "S3 rz 3");
    near(react(s[2], "5")[2], 20.0, 1e-9, "S3 rz 5");

    // S4: SLAB2 lifts off (pressure 0 at all 4 corners, including shared joints 2 and 3!)
    // while SLAB1 stays compressed at -30 kN/m^2!
    for n in ["1", "2", "3", "4"] {
        near(disp(s[3], n)[2], -0.0075, 1e-9, &format!("S4 uz {n}"));
        near(
            soil(s[3], "SLAB1", n),
            -30.0,
            1e-9,
            &format!("S4 soil1 {n}"),
        );
        near(react(s[3], n)[2], 30.0, 1e-9, &format!("S4 rz {n}"));
    }
    for n in ["2", "5", "6", "3"] {
        near(soil(s[3], "SLAB2", n), 0.0, 1e-12, &format!("S4 soil2 {n}"));
    }
    near(react(s[3], "5")[2], 0.0, 1e-12, "S4 rz 5");
    near(react(s[3], "6")[2], 0.0, 1e-12, "S4 rz 6");
}

/// Test 22: a joint with a compression-only area spring, a line spring and a point spring,
/// one of them coming in late and one going out: forces, tangent and balance by hand in every stage.
#[test]
fn test_22_joint_with_point_line_and_area_springs_staged() {
    // Joint J1 (0,0,0) free in UZ only; all other joints fixed.
    // - Point spring at J1: uz = 10,000 kN/m (compression-only).
    // - Truss B1 (J1 -> J2 at (2,0,0), length 2 m): line spring LS with u2 = 4,000 kN/m^2
    //   (compression-only along local 2 = +Z), share at J1 = 4,000 * 2 / 2 = 4,000 kN/m.
    // - Membrane A1 (J1-J2-J3-J4, 2 m x 2 m in X-Y): area spring AS with u3 = 6,000 kN/m^3
    //   (compression-only along local 3 = +Z), share at J1 = 6,000 * 1 = 6,000 kN/m.
    // Neither the horizontal truss nor the X-Y membrane adds UZ stiffness, so every stage value is
    // exact from the spring shares alone:
    // - Stage 1 (B1, -28 kN): k = 14,000, uz = -0.002 m; point = 20 kN, line = 8 kN, react = 28 kN.
    // - Stage 2 (+A1 from -0.002 m, -40 kN): k = 20,000, duz = -0.002 m, uz = -0.004 m;
    //   point = 40 kN, line = 16 kN, area = 12 kN (pressure -12 kN/m^2), react = 68 kN.
    // - Stage 3 (-B1): 10,000*(-uz) + 6,000*(-uz - 0.002) = 68 => uz = -0.005 m;
    //   point = 50 kN, area = 18 kN (pressure -18 kN/m^2), react = 68 kN.
    // - Stage 4 (+52 kN, net -16 kN): uz = -0.0016 m > -0.002 m, area lifts off (pressure 0);
    //   point = 16 kN, react = 16 kN.
    let v = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "M", "E": 24e6, "nu": 0.25}],
        "sections": [{"id": "T", "A": 0.01, "I22": 1e-4, "I33": 1e-4, "J": 1e-4}],
        "area_sections": [{"id": "MEM", "type": "membrane", "material": "M", "thickness": 0.1}],
        "line_spring_props": [{"id": "LS", "u2": 4000.0, "one_sided": {"u2": "compression"}}],
        "area_spring_props": [{"id": "AS", "u3": 6000.0, "one_sided": {"u3": "compression"}}],
        "nodes": [
            {"id": "J1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "J2", "x": 2.0, "y": 0.0, "z": 0.0},
            {"id": "J3", "x": 2.0, "y": 2.0, "z": 0.0},
            {"id": "J4", "x": 0.0, "y": 2.0, "z": 0.0}
        ],
        "supports": [
            {"node": "J1", "fix": ["ux", "uy", "rx", "ry", "rz"]},
            {"node": "J2", "fix": "fixed"},
            {"node": "J3", "fix": "fixed"},
            {"node": "J4", "fix": "fixed"}
        ],
        "springs": [
            {"node": "J1", "uz": 10000.0, "one_sided": {"uz": "compression"}}
        ],
        "frames": [
            {"id": "B1", "type": "truss", "nodes": ["J1", "J2"], "material": "M", "section": "T", "line_spring": "LS"}
        ],
        "areas": [
            {"id": "A1", "nodes": ["J1", "J2", "J3", "J4"], "section": "MEM", "area_spring": "AS"}
        ],
        "groups": [
            {"id": "G_LINE", "frames": ["B1"]},
            {"id": "G_AREA", "areas": ["A1"]}
        ],
        "load_patterns": [
            {"id": "P28", "node_loads": [{"node": "J1", "fz": -28.0}]},
            {"id": "P40", "node_loads": [{"node": "J1", "fz": -40.0}]},
            {"id": "U52", "node_loads": [{"node": "J1", "fz": 52.0}]}
        ],
        "load_cases": [{
            "id": "BUILD",
            "nonlinear": {
                "save_stages": "each",
                "stages": [
                    {"name": "S1", "add": [{"group": "G_LINE"}], "loads": [{"pattern": "P28", "on": "all"}]},
                    {"name": "S2", "add": [{"group": "G_AREA"}], "loads": [{"pattern": "P40", "on": "all"}]},
                    {"name": "S3", "remove": [{"group": "G_LINE"}]},
                    {"name": "S4", "loads": [{"pattern": "U52", "on": "all"}]}
                ]
            }
        }]
    });

    let r = osab_solver::analyze(&Model::from_json(&v.to_string()).unwrap()).unwrap();
    let s: Vec<_> = r.cases.iter().filter(|c| c.stage.is_some()).collect();
    assert_eq!(s.len(), 4);
    for (k, c) in s.iter().enumerate() {
        assert!(c.equilibrium.as_ref().unwrap().is_ok(), "stage {k} balance");
    }

    near(disp(s[0], "J1")[2], -0.002, 1e-9, "S1 uz");
    near(react(s[0], "J1")[2], 28.0, 1e-9, "S1 rz");
    near(soil(s[0], "A1", "J1"), 0.0, 1e-12, "S1 area soil");

    near(disp(s[1], "J1")[2], -0.004, 1e-9, "S2 uz");
    near(react(s[1], "J1")[2], 68.0, 1e-9, "S2 rz");
    near(soil(s[1], "A1", "J1"), -12.0, 1e-9, "S2 area soil");

    near(disp(s[2], "J1")[2], -0.005, 1e-9, "S3 uz");
    near(react(s[2], "J1")[2], 68.0, 1e-9, "S3 rz");
    near(soil(s[2], "A1", "J1"), -18.0, 1e-9, "S3 area soil");

    near(disp(s[3], "J1")[2], -0.0016, 1e-9, "S4 uz");
    near(react(s[3], "J1")[2], 16.0, 1e-9, "S4 rz");
    near(
        soil(s[3], "A1", "J1"),
        0.0,
        1e-12,
        "S4 area soil lifted off",
    );
}

/// Test 13b (S1-A test b): a stage with a gap closing inside it whose first attempt fails and is
/// halved ends as with `stage_steps` 4, to 1e-9.
#[test]
fn test_13b_halved_gap_stage_matches_stage_steps_4() {
    // Two-stage model where stage 2 closes a gap with `stage_steps: 1` vs `stage_steps: 4`,
    // including a coupled gap/spring transition and lift-off prevention via halving.
    // Rigid beam J0(0) - J1(1) - J2(2) with:
    //   - J0: compression-only spring S0 (k = 10,000)
    //   - J1: compression-only spring S1 (k = 10,000)
    //   - J2: gap link G2 (opening = 0.002 m, k = 200,000, k_lin = 0)
    // Stage 1: add beam + S0/S1, -40 kN at J1 -> u = -0.002 m everywhere.
    // Stage 2: add G2, load -120 kN at J2 -> closes G2 and lifts off S0!
    // Check both `stage_steps: 1` and `stage_steps: 4` give the exact same end to 1e-9.
    let make = |steps: usize| -> Value {
        json!({
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "materials": [{"id": "M", "E": 24e6, "nu": 0.25}],
            "sections": [{"id": "RIG", "A": 0.5, "I22": 0.05, "I33": 0.05, "J": 0.05}],
            "link_properties": [{
                "id": "GAP",
                "nonlinear": {"U1": {"law": "gap", "stiffness": 200000.0, "opening": 0.002}}
            }],
            "nodes": [
                {"id": "J0", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "J1", "x": 1.0, "y": 0.0, "z": 0.0},
                {"id": "J2", "x": 2.0, "y": 0.0, "z": 0.0},
                {"id": "A2", "x": 2.0, "y": 0.0, "z": -1.0}
            ],
            "supports": [
                {"node": "J0", "fix": ["ux", "uy", "rx", "rz"]},
                {"node": "J1", "fix": ["ux", "uy", "rx", "rz"]},
                {"node": "J2", "fix": ["ux", "uy", "rx", "rz"]},
                {"node": "A2", "fix": "fixed"}
            ],
            "springs": [
                {"node": "J0", "uz": 10000.0, "one_sided": {"uz": "compression"}},
                {"node": "J1", "uz": 10000.0, "one_sided": {"uz": "compression"}}
            ],
            "frames": [
                {"id": "F1", "type": "frame", "nodes": ["J0", "J1"], "material": "M", "section": "RIG"},
                {"id": "F2", "type": "frame", "nodes": ["J1", "J2"], "material": "M", "section": "RIG"}
            ],
            "links": [
                {"id": "G2", "type": "linear", "nodes": ["A2", "J2"], "property": "GAP"}
            ],
            "groups": [
                {"id": "BEAM", "frames": ["F1", "F2"]},
                {"id": "STOP", "links": ["G2"]}
            ],
            "load_patterns": [
                {"id": "P1", "node_loads": [{"node": "J1", "fz": -40.0}]},
                {"id": "P2", "node_loads": [{"node": "J2", "fz": -120.0}]}
            ],
            "load_cases": [{
                "id": "BUILD",
                "nonlinear": {
                    "stage_steps": steps,
                    "stages": [
                        {"name": "S1", "add": [{"group": "BEAM"}], "loads": [{"pattern": "P1", "on": "all"}]},
                        {"name": "S2", "add": [{"group": "STOP"}], "loads": [{"pattern": "P2", "on": "all"}]}
                    ]
                }
            }]
        })
    };

    let r1 = osab_solver::analyze(&Model::from_json(&make(1).to_string()).unwrap()).unwrap();
    let r4 = osab_solver::analyze(&Model::from_json(&make(4).to_string()).unwrap()).unwrap();
    let (c1, c4) = (&r1.cases[0], &r4.cases[0]);
    assert!(c1.stopped.is_none());
    assert!(c4.stopped.is_none());
    assert!(c1.equilibrium.as_ref().unwrap().is_ok());
    assert!(c4.equilibrium.as_ref().unwrap().is_ok());
    for n in ["J0", "J1", "J2"] {
        for d in 0..6 {
            near(
                disp(c1, n)[d],
                disp(c4, n)[d],
                1e-9,
                &format!("13b disp {n}[{d}]"),
            );
        }
    }
    near(link_p(c1, "G2"), link_p(c4, "G2"), 1e-9, "13b gap force");
    assert!(link_p(c1, "G2") < -50.0, "gap must be closed");
    assert!(disp(c1, "J0")[2] > 0.0, "S0 must have lifted off");
}

fn component<'a>(
    case: &'a CaseResults,
    element: &str,
    direction: &str,
) -> &'a osab_solver::results::ComponentValues {
    case.components
        .iter()
        .find(|c| c.element.0 == element && c.direction == direction)
        .unwrap_or_else(|| panic!("missing component {element}.{direction}"))
}

/// Tests 6, 7, 8: linear link 2,000 kN/m with 40 kN (0.02 m); add kinematic plastic link beside it,
/// 50 kN more -> 0.0333333333333 m, plastic link 0.0133333333333 m / 23.3333333333 kN / plastic
/// 0.00166666666667 m, linear 66.6666666667 kN; remove linear link -> plastic 90 kN at 0.08 m own,
/// joint at 0.1 m. Checked with events on/off and stage_steps 1, 4, 16.
#[test]
fn test_6_7_8_late_plastic_link_removal_events_and_steps() {
    let make = |events: &str, stage_steps: usize| -> Value {
        json!({
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "materials": [],
            "sections": [],
            "frames": [],
            "link_properties": [
                {"id": "LIN", "stiffness": {"U1": 2000.0}},
                {
                    "id": "PL",
                    "stiffness": {"U1": 2000.0},
                    "nonlinear": {
                        "U1": {
                            "law": "plastic",
                            "hysteresis": "kinematic",
                            "points": [
                                [-0.04, -50.0],
                                [-0.01, -20.0],
                                [0.0, 0.0],
                                [0.01, 20.0],
                                [0.04, 50.0]
                            ]
                        }
                    }
                }
            ],
            "nodes": [
                {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "2", "x": 1.0, "y": 0.0, "z": 0.0}
            ],
            "supports": [
                {"node": "1", "fix": "fixed"},
                {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
            ],
            "links": [
                {"id": "L1", "type": "linear", "nodes": ["1", "2"], "property": "LIN"},
                {"id": "P1", "type": "linear", "nodes": ["1", "2"], "property": "PL"}
            ],
            "groups": [
                {"id": "G_LIN", "links": ["L1"]},
                {"id": "G_PL", "links": ["P1"]}
            ],
            "load_patterns": [
                {"id": "F40", "node_loads": [{"node": "2", "fx": 40.0}]},
                {"id": "F50", "node_loads": [{"node": "2", "fx": 50.0}]}
            ],
            "load_cases": [{
                "id": "BUILD",
                "nonlinear": {
                    "save_stages": "each",
                    "stage_steps": stage_steps,
                    "events": events,
                    "stages": [
                        {"name": "S1", "add": [{"group": "G_LIN"}], "loads": [{"pattern": "F40", "on": "all"}]},
                        {"name": "S2", "add": [{"group": "G_PL"}], "loads": [{"pattern": "F50", "on": "all"}]},
                        {"name": "S3", "remove": [{"group": "G_LIN"}]}
                    ]
                }
            }]
        })
    };

    for events in ["on", "off"] {
        for steps in [1usize, 4, 16] {
            let tag = format!("events={events},steps={steps}");
            let r =
                osab_solver::analyze(&Model::from_json(&make(events, steps).to_string()).unwrap())
                    .unwrap();
            let stage_end = |num: u32| -> &CaseResults {
                r.cases
                    .iter()
                    .rev()
                    .find(|c| c.stage.as_ref().is_some_and(|st| st.number == num))
                    .unwrap_or_else(|| panic!("{tag}: missing stage {num}"))
            };
            let s1 = stage_end(1);
            let s2 = stage_end(2);
            let s3 = stage_end(3);
            for (k, c) in [s1, s2, s3].iter().enumerate() {
                assert!(c.stopped.is_none(), "{tag} stage {}", k + 1);
                assert!(
                    c.equilibrium.as_ref().unwrap().is_ok(),
                    "{tag} stage {} eq",
                    k + 1
                );
            }

            // Stage 1: linear link alone at 0.02 m, plastic link absent -> zeros.
            near(disp(s1, "2")[0], 0.02, 1e-9, &format!("{tag} S1 ux"));
            near(link_p(s1, "L1"), 40.0, 1e-9, &format!("{tag} S1 L1 P"));
            near(link_p(s1, "P1"), 0.0, 1e-12, &format!("{tag} S1 P1 P"));
            let c1 = component(s1, "P1", "U1");
            near(c1.deformation, 0.0, 1e-12, &format!("{tag} S1 P1 def"));
            near(c1.force, 0.0, 1e-12, &format!("{tag} S1 P1 force"));
            near(c1.plastic, 0.0, 1e-12, &format!("{tag} S1 P1 plastic"));

            // Test 6 (Stage 2): ux = 1/30 m, plastic own = 1/75 m, force = 70/3 kN,
            // plastic part = 1/600 m, linear = 200/3 kN.
            near(disp(s2, "2")[0], 1.0 / 30.0, 1e-9, &format!("{tag} S2 ux"));
            near(
                link_p(s2, "L1"),
                200.0 / 3.0,
                1e-9,
                &format!("{tag} S2 L1 P"),
            );
            near(
                link_p(s2, "P1"),
                70.0 / 3.0,
                1e-9,
                &format!("{tag} S2 P1 P"),
            );
            let c2 = component(s2, "P1", "U1");
            near(
                c2.deformation,
                1.0 / 75.0,
                1e-9,
                &format!("{tag} S2 P1 def"),
            );
            near(c2.force, 70.0 / 3.0, 1e-9, &format!("{tag} S2 P1 force"));
            near(
                c2.plastic,
                1.0 / 600.0,
                1e-9,
                &format!("{tag} S2 P1 plastic"),
            );

            // Test 7 (Stage 3): linear link removed -> plastic carries 90 kN at 0.08 m own, joint 0.1 m.
            near(disp(s3, "2")[0], 0.1, 1e-9, &format!("{tag} S3 ux"));
            near(link_p(s3, "L1"), 0.0, 1e-12, &format!("{tag} S3 L1 P"));
            near(link_p(s3, "P1"), 90.0, 1e-9, &format!("{tag} S3 P1 P"));
            let c3 = component(s3, "P1", "U1");
            near(c3.deformation, 0.08, 1e-9, &format!("{tag} S3 P1 def"));
            near(c3.force, 90.0, 1e-9, &format!("{tag} S3 P1 force"));
            near(c3.plastic, 0.035, 1e-9, &format!("{tag} S3 P1 plastic"));
            near(react(s3, "1")[0], -90.0, 1e-9, &format!("{tag} S3 rx"));
        }
    }
}

/// Test 10: a fiber wall (nu = 0) added on top of a loaded one: every fiber 0 after adding;
/// below cracking the later increment equals the same model with elastic walls to 1e-9.
#[test]
fn test_10_late_fiber_wall_on_loaded_wall() {
    let make = |with_fibers: bool| -> Value {
        let mut wall_sec = json!({
            "id": "WSEC",
            "type": "shell-thin",
            "thickness": 0.25,
            "material": "CONC",
            "property_type": "wall"
        });
        if with_fibers {
            wall_sec["wall_reinforcement"] = json!({
                "vertical": 0.01,
                "concrete": "CONC",
                "steel": "STEEL",
                "fibers": {"concrete": 5, "steel": 4},
                "bars_out_of_concrete": true
            });
        }
        let mut materials = vec![json!({
            "id": "CONC",
            "E": 30e6,
            "nu": 0.0,
            "nonlinear": {
                "points": [[-0.002, -60000.0], [0.0, 0.0], [0.0002, 6000.0], [0.001, 0.0]],
                "hysteresis": "concrete",
                "energy_factor": 0.0
            }
        })];
        if with_fibers {
            materials.push(json!({
                "id": "STEEL",
                "E": 30e6,
                "nu": 0.0,
                "nonlinear": {
                    "points": [[-0.002, -60000.0], [0.0, 0.0], [0.002, 60000.0]],
                    "hysteresis": "kinematic"
                }
            }));
        }
        // Notice: with E_steel == E_conc == 30e6 and bars_out_of_concrete == true, the elastic
        // uncracked vertical stiffness equals the plain elastic shell (E = 30e6, nu = 0)!
        json!({
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "materials": materials,
            "sections": [],
            "frames": [],
            "area_sections": [wall_sec],
            "nodes": [
                {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "2", "x": 2.0, "y": 0.0, "z": 0.0},
                {"id": "3", "x": 0.0, "y": 0.0, "z": 3.0},
                {"id": "4", "x": 2.0, "y": 0.0, "z": 3.0},
                {"id": "5", "x": 0.0, "y": 0.0, "z": 6.0},
                {"id": "6", "x": 2.0, "y": 0.0, "z": 6.0}
            ],
            "supports": [
                {"node": "1", "fix": "fixed"},
                {"node": "2", "fix": "fixed"}
            ],
            "areas": [
                {"id": "W1", "nodes": ["1", "2", "4", "3"], "section": "WSEC"},
                {"id": "W2", "nodes": ["3", "4", "6", "5"], "section": "WSEC"}
            ],
            "groups": [
                {"id": "G1", "areas": ["W1"]},
                {"id": "G2", "areas": ["W2"]}
            ],
            "load_patterns": [
                {"id": "L1", "node_loads": [
                    {"node": "3", "fx": 50.0, "fz": -400.0},
                    {"node": "4", "fx": 50.0, "fz": -400.0}
                ]},
                {"id": "L3_V", "node_loads": [
                    {"node": "5", "fz": -150.0},
                    {"node": "6", "fz": -150.0}
                ]},
                {"id": "L3_M", "node_loads": [
                    {"node": "5", "fx": 20.0},
                    {"node": "6", "fx": 20.0}
                ]}
            ],
            "load_cases": [
                {
                    "id": "BUILD",
                    "nonlinear": {
                        "save_stages": "each",
                        "stages": [
                            {"name": "S1", "add": [{"group": "G1"}], "loads": [{"pattern": "L1", "on": "all"}]},
                            {"name": "S2_ADD", "add": [{"group": "G2"}]},
                            {"name": "S3_VERT", "loads": [{"pattern": "L3_V", "on": "all"}]},
                            {"name": "S4_LAT", "loads": [{"pattern": "L3_M", "on": "all"}]}
                        ]
                    }
                },
                {
                    "id": "LIN_INC",
                    "loads": [
                        {"pattern": "L3_V", "scale": 1.0},
                        {"pattern": "L3_M", "scale": 1.0}
                    ]
                }
            ]
        })
    };

    let rf = osab_solver::analyze(&Model::from_json(&make(true).to_string()).unwrap()).unwrap();
    let re = osab_solver::analyze(&Model::from_json(&make(false).to_string()).unwrap()).unwrap();
    let sf: Vec<_> = rf
        .cases
        .iter()
        .filter(|c| c.id.0 == "BUILD" && c.stage.is_some())
        .collect();
    let se: Vec<_> = re
        .cases
        .iter()
        .filter(|c| c.id.0 == "BUILD" && c.stage.is_some())
        .collect();
    let lin_inc = rf.cases.iter().find(|c| c.id.0 == "LIN_INC").unwrap();
    assert_eq!(sf.len(), 4);
    assert_eq!(se.len(), 4);
    for (k, c) in sf.iter().enumerate() {
        assert!(c.equilibrium.as_ref().unwrap().is_ok(), "fiber stage {k}");
    }

    // S1: W2 absent -> every W2 fiber component and W2 wall summary is 0.
    let w2_s1 = sf[0]
        .fiber_walls
        .iter()
        .find(|w| w.element.0 == "W2")
        .unwrap();
    near(w2_s1.axial, 0.0, 1e-12, "S1 W2 axial");
    near(w2_s1.moment, 0.0, 1e-12, "S1 W2 moment");
    for cv in sf[0].components.iter().filter(|c| c.element.0 == "W2") {
        near(cv.force, 0.0, 1e-12, "S1 W2 fiber force");
        near(cv.deformation, 0.0, 1e-12, "S1 W2 fiber def");
    }

    // S2_ADD: W2 added with no load -> every fiber of W2 is 0 (1e-12), W1 unchanged!
    let w2_s2 = sf[1]
        .fiber_walls
        .iter()
        .find(|w| w.element.0 == "W2")
        .unwrap();
    near(w2_s2.axial, 0.0, 1e-12, "S2 W2 axial");
    near(w2_s2.moment, 0.0, 1e-12, "S2 W2 moment");
    let w2_fibers: Vec<_> = sf[1]
        .components
        .iter()
        .filter(|c| c.element.0 == "W2")
        .collect();
    assert_eq!(w2_fibers.len(), 9);
    for cv in w2_fibers {
        near(cv.force, 0.0, 1e-12, "S2 W2 fiber force");
        near(cv.deformation, 0.0, 1e-12, "S2 W2 fiber def");
    }

    // S3_VERT: vertical increment (S3 - S2) matches plain elastic shell walls (without fibers!) to 1e-9!
    for n in ["3", "4", "5", "6"] {
        let df_u = disp(sf[2], n);
        let df_prev = disp(sf[1], n);
        let de_u = disp(se[2], n);
        let de_prev = disp(se[1], n);
        for d in [0usize, 2, 4] {
            near(
                df_u[d] - df_prev[d],
                de_u[d] - de_prev[d],
                1e-9,
                &format!("S3 plain elastic inc disp {n}[{d}]"),
            );
        }
    }

    // S4_LAT: combined vertical + lateral increment (S4 - S2), below cracking, matches the linear
    // elastic response of the same walls to 1e-9!
    for n in ["3", "4", "5", "6"] {
        let df_u = disp(sf[3], n);
        let df_prev = disp(sf[1], n);
        let dl_u = disp(lin_inc, n);
        for d in [0usize, 2, 4] {
            near(
                df_u[d] - df_prev[d],
                dl_u[d],
                1e-9,
                &format!("S4 linear elastic inc disp {n}[{d}]"),
            );
        }
    }
    let w2_s4 = sf[3]
        .fiber_walls
        .iter()
        .find(|w| w.element.0 == "W2")
        .unwrap();
    near(w2_s4.axial, -300.0, 1e-9, "S4 W2 axial");
    near(w2_s4.moment, -60.0, 1e-9, "S4 W2 mid-height moment");
}

/// Test 14: a stage that halves its steps ends as one that does not, to 1e-9, memory too.
#[test]
fn test_14_halved_stage_matches_unhalved_with_memory() {
    // Plastic link with sharp softening/hardening corners and `events: "off"`, `iterations: {newton: 1}`
    // so stage_steps=1 forces halving on the yielding step, compared against stage_steps=16 (no halving).
    let make = |stage_steps: usize, newton: usize| -> Value {
        json!({
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "materials": [],
            "sections": [],
            "frames": [],
            "link_properties": [
                {"id": "LIN", "stiffness": {"U1": 1000.0}},
                {
                    "id": "PL",
                    "stiffness": {"U1": 4000.0},
                    "nonlinear": {
                        "U1": {
                            "law": "plastic",
                            "hysteresis": "kinematic",
                            "points": [
                                [-0.04, -55.0],
                                [-0.02, -45.0],
                                [-0.01, -40.0],
                                [0.0, 0.0],
                                [0.01, 40.0],
                                [0.02, 45.0],
                                [0.04, 55.0]
                            ]
                        }
                    }
                }
            ],
            "nodes": [
                {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "2", "x": 1.0, "y": 0.0, "z": 0.0}
            ],
            "supports": [
                {"node": "1", "fix": "fixed"},
                {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
            ],
            "links": [
                {"id": "L1", "type": "linear", "nodes": ["1", "2"], "property": "LIN"},
                {"id": "P1", "type": "linear", "nodes": ["1", "2"], "property": "PL"}
            ],
            "groups": [
                {"id": "G1", "links": ["L1"]},
                {"id": "G2", "links": ["P1"]}
            ],
            "load_patterns": [
                {"id": "F1", "node_loads": [{"node": "2", "fx": 10.0}]},
                {"id": "F2", "node_loads": [{"node": "2", "fx": 70.0}]}
            ],
            "load_cases": [{
                "id": "BUILD",
                "nonlinear": {
                    "stage_steps": stage_steps,
                    "events": "off",
                    "iterations": {"newton": newton, "stall": 4},
                    "stages": [
                        {"name": "S1", "add": [{"group": "G1"}], "loads": [{"pattern": "F1", "on": "all"}]},
                        {"name": "S2", "add": [{"group": "G2"}], "loads": [{"pattern": "F2", "on": "all"}]}
                    ]
                }
            }]
        })
    };

    // newton=1 with events=off forces step halving when crossing yield; newton=40 with stage_steps=16 does not.
    let r_half = osab_solver::analyze(&Model::from_json(&make(1, 1).to_string()).unwrap()).unwrap();
    let r_ref =
        osab_solver::analyze(&Model::from_json(&make(16, 40).to_string()).unwrap()).unwrap();
    let (ch, cr) = (&r_half.cases[0], &r_ref.cases[0]);
    assert!(ch.stopped.is_none());
    assert!(cr.stopped.is_none());
    assert!(ch.equilibrium.as_ref().unwrap().is_ok());
    assert!(cr.equilibrium.as_ref().unwrap().is_ok());
    near(disp(ch, "2")[0], disp(cr, "2")[0], 1e-9, "14 ux");
    near(link_p(ch, "P1"), link_p(cr, "P1"), 1e-9, "14 P1 force");
    let mh = component(ch, "P1", "U1");
    let mr = component(cr, "P1", "U1");
    near(mh.deformation, mr.deformation, 1e-9, "14 def");
    near(mh.force, mr.force, 1e-9, "14 force");
    near(mh.plastic, mr.plastic, 1e-9, "14 plastic");
    near(mh.tangent, mr.tangent, 1e-9, "14 tangent");
    assert_eq!(mh.branch, mr.branch, "14 branch");
    assert!(mh.plastic > 0.005, "must have yielded");
}

/// Test 16: a plastic link removed and added again starts with fresh memory and 0 force.
#[test]
fn test_16_plastic_link_removed_and_added_again_starts_fresh() {
    let v = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [],
        "sections": [],
        "frames": [],
        "link_properties": [
            {"id": "LIN", "stiffness": {"U1": 2000.0}},
            {
                "id": "PL",
                "stiffness": {"U1": 2000.0},
                "nonlinear": {
                    "U1": {
                        "law": "plastic",
                        "hysteresis": "kinematic",
                        "points": [[-0.04, -50.0], [-0.01, -20.0], [0.0, 0.0], [0.01, 20.0], [0.04, 50.0]]
                    }
                }
            }
        ],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 1.0, "y": 0.0, "z": 0.0}
        ],
        "supports": [
            {"node": "1", "fix": "fixed"},
            {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
        ],
        "links": [
            {"id": "L1", "type": "linear", "nodes": ["1", "2"], "property": "LIN"},
            {"id": "P1", "type": "linear", "nodes": ["1", "2"], "property": "PL"}
        ],
        "groups": [
            {"id": "G_LIN", "links": ["L1"]},
            {"id": "G_PL", "links": ["P1"]}
        ],
        "load_patterns": [
            {"id": "F80", "node_loads": [{"node": "2", "fx": 80.0}]},
            {"id": "F20", "node_loads": [{"node": "2", "fx": 20.0}]}
        ],
        "load_cases": [{
            "id": "BUILD",
            "nonlinear": {
                "save_stages": "each",
                "stages": [
                    {"name": "S1", "add": [{"group": "G_LIN"}, {"group": "G_PL"}], "loads": [{"pattern": "F80", "on": "all"}]},
                    {"name": "S2_REM", "remove": [{"group": "G_PL"}]},
                    {"name": "S3_READD", "add": [{"group": "G_PL"}]},
                    {"name": "S4_LOAD", "loads": [{"pattern": "F20", "on": "all"}]}
                ]
            }
        }]
    });

    let r = osab_solver::analyze(&Model::from_json(&v.to_string()).unwrap()).unwrap();
    let s: Vec<_> = r.cases.iter().filter(|c| c.stage.is_some()).collect();
    assert_eq!(s.len(), 4);
    for (k, c) in s.iter().enumerate() {
        assert!(c.equilibrium.as_ref().unwrap().is_ok(), "stage {k}");
    }
    // S1: P1 yielded strongly (plastic > 0).
    let c1 = component(s[0], "P1", "U1");
    assert!(c1.plastic > 0.005, "S1 yielded");
    // S2_REM: P1 removed -> L1 carries all 80 kN at ux = 0.04 m; P1 shows 0.
    near(disp(s[1], "2")[0], 0.04, 1e-9, "S2 ux");
    near(component(s[1], "P1", "U1").force, 0.0, 1e-12, "S2 P1 force");
    near(
        component(s[1], "P1", "U1").plastic,
        0.0,
        1e-12,
        "S2 P1 plastic",
    );
    // S3_READD: P1 added again -> fresh memory (plastic 0), force 0, ux stays 0.04 m.
    near(disp(s[2], "2")[0], 0.04, 1e-12, "S3 ux");
    let c3 = component(s[2], "P1", "U1");
    near(c3.deformation, 0.0, 1e-12, "S3 P1 def");
    near(c3.force, 0.0, 1e-12, "S3 P1 force");
    near(c3.plastic, 0.0, 1e-12, "S3 P1 plastic");
    near(c3.tangent, 2000.0, 1e-9, "S3 P1 fresh elastic tangent");
    // S4_LOAD: +20 kN shared equally (both at elastic k=2000 -> du = 0.005 m, below yield 0.01 m!).
    near(disp(s[3], "2")[0], 0.045, 1e-9, "S4 ux");
    let c4 = component(s[3], "P1", "U1");
    near(c4.deformation, 0.005, 1e-9, "S4 P1 def");
    near(c4.force, 10.0, 1e-9, "S4 P1 force");
    near(
        c4.plastic,
        0.0,
        1e-12,
        "S4 P1 still elastic after fresh restart",
    );
}

/// Test 19: each kind of component (gap, hook, multilinear, plastic link, fiber wall, one-sided
/// point/line/area springs) in a staged model with its lists reversed -> equal to 1e-10.
#[test]
fn test_19_reversed_lists_all_components() {
    let v = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [
            {"id": "EL", "E": 30e6, "nu": 0.0},
            {
                "id": "CONC",
                "E": 30e6,
                "nu": 0.0,
                "nonlinear": {
                    "points": [[-0.002, -30000.0], [0.0, 0.0], [0.0002, 3000.0], [0.001, 0.0]],
                    "hysteresis": "concrete",
                    "energy_factor": 0.0
                }
            },
            {
                "id": "STEEL",
                "E": 200e6,
                "nu": 0.0,
                "nonlinear": {
                    "points": [[-0.002, -400000.0], [0.0, 0.0], [0.002, 400000.0]],
                    "hysteresis": "kinematic"
                }
            }
        ],
        "sections": [{"id": "B", "A": 0.1, "I22": 1e-3, "I33": 1e-3, "J": 1e-3}],
        "area_sections": [
            {
                "id": "FW",
                "type": "shell-thin",
                "thickness": 0.2,
                "material": "CONC",
                "property_type": "wall",
                "wall_reinforcement": {
                    "vertical": 0.01,
                    "concrete": "CONC",
                    "steel": "STEEL",
                    "fibers": {"concrete": 4, "steel": 2},
                    "bars_out_of_concrete": true
                }
            },
            {"id": "MEM", "type": "membrane", "thickness": 0.1, "material": "EL"}
        ],
        "line_spring_props": [{"id": "LS", "u2": 2000.0, "one_sided": {"u2": "compression"}}],
        "area_spring_props": [{"id": "AS", "u3": 3000.0, "one_sided": {"u3": "compression"}}],
        "link_properties": [
            {"id": "LIN", "stiffness": {"U1": 2000.0}},
            {"id": "PGAP", "stiffness": {"U1": 4000.0}, "nonlinear": {"U1": {"law": "gap", "stiffness": 4000.0, "opening": 0.001}}},
            {"id": "PHOOK", "stiffness": {"U1": 4000.0}, "nonlinear": {"U1": {"law": "hook", "stiffness": 4000.0, "opening": 0.001}}},
            {"id": "PMULT", "stiffness": {"U1": 2000.0}, "nonlinear": {"U1": {"law": "multilinear", "points": [[-0.02, -30.0], [-0.01, -20.0], [0.0, 0.0], [0.01, 20.0], [0.02, 30.0]]}}},
            {"id": "PPL", "stiffness": {"U1": 2000.0}, "nonlinear": {"U1": {"law": "plastic", "hysteresis": "kinematic", "points": [[-0.04, -50.0], [-0.01, -20.0], [0.0, 0.0], [0.01, 20.0], [0.04, 50.0]]}}}
        ],
        "nodes": [
            {"id": "G1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "G2", "x": 1.0, "y": 0.0, "z": 0.0},
            {"id": "H1", "x": 0.0, "y": 5.0, "z": 0.0},
            {"id": "H2", "x": 1.0, "y": 5.0, "z": 0.0},
            {"id": "M1", "x": 0.0, "y": 10.0, "z": 0.0},
            {"id": "M2", "x": 1.0, "y": 10.0, "z": 0.0},
            {"id": "P1", "x": 0.0, "y": 15.0, "z": 0.0},
            {"id": "P2", "x": 1.0, "y": 15.0, "z": 0.0},
            {"id": "W1", "x": 10.0, "y": 0.0, "z": 0.0},
            {"id": "W2", "x": 12.0, "y": 0.0, "z": 0.0},
            {"id": "W3", "x": 10.0, "y": 0.0, "z": 3.0},
            {"id": "W4", "x": 12.0, "y": 0.0, "z": 3.0},
            {"id": "W5", "x": 10.0, "y": 0.0, "z": 6.0},
            {"id": "W6", "x": 12.0, "y": 0.0, "z": 6.0},
            {"id": "S1", "x": 20.0, "y": 0.0, "z": 0.0},
            {"id": "S2", "x": 22.0, "y": 0.0, "z": 0.0},
            {"id": "S3", "x": 22.0, "y": 2.0, "z": 0.0},
            {"id": "S4", "x": 20.0, "y": 2.0, "z": 0.0}
        ],
        "supports": [
            {"node": "G1", "fix": "fixed"}, {"node": "G2", "fix": ["uy", "uz", "rx", "ry", "rz"]},
            {"node": "H1", "fix": "fixed"}, {"node": "H2", "fix": ["uy", "uz", "rx", "ry", "rz"]},
            {"node": "M1", "fix": "fixed"}, {"node": "M2", "fix": ["uy", "uz", "rx", "ry", "rz"]},
            {"node": "P1", "fix": "fixed"}, {"node": "P2", "fix": ["uy", "uz", "rx", "ry", "rz"]},
            {"node": "W1", "fix": "fixed"}, {"node": "W2", "fix": "fixed"},
            {"node": "S1", "fix": ["ux", "uy", "rx", "ry", "rz"]},
            {"node": "S2", "fix": "fixed"}, {"node": "S3", "fix": "fixed"}, {"node": "S4", "fix": "fixed"}
        ],
        "springs": [{"node": "S1", "uz": 5000.0, "one_sided": {"uz": "compression"}}],
        "frames": [
            {"id": "BM", "type": "truss", "nodes": ["S1", "S2"], "material": "EL", "section": "B", "line_spring": "LS"}
        ],
        "areas": [
            {"id": "WA1", "nodes": ["W1", "W2", "W4", "W3"], "section": "FW"},
            {"id": "WA2", "nodes": ["W3", "W4", "W6", "W5"], "section": "FW"},
            {"id": "MAT", "nodes": ["S1", "S2", "S3", "S4"], "section": "MEM", "area_spring": "AS"}
        ],
        "links": [
            {"id": "LG0", "type": "linear", "nodes": ["G1", "G2"], "property": "LIN"},
            {"id": "LG1", "type": "linear", "nodes": ["G1", "G2"], "property": "PGAP"},
            {"id": "LH0", "type": "linear", "nodes": ["H1", "H2"], "property": "LIN"},
            {"id": "LH1", "type": "linear", "nodes": ["H1", "H2"], "property": "PHOOK"},
            {"id": "LM0", "type": "linear", "nodes": ["M1", "M2"], "property": "LIN"},
            {"id": "LM1", "type": "linear", "nodes": ["M1", "M2"], "property": "PMULT"},
            {"id": "LP0", "type": "linear", "nodes": ["P1", "P2"], "property": "LIN"},
            {"id": "LP1", "type": "linear", "nodes": ["P1", "P2"], "property": "PPL"}
        ],
        "groups": [
            {"id": "FIRST", "frames": ["BM"], "areas": ["WA1"], "links": ["LG0", "LH0", "LM0", "LP0"]},
            {"id": "LATE", "areas": ["WA2", "MAT"], "links": ["LG1", "LH1", "LM1", "LP1"]}
        ],
        "load_patterns": [
            {"id": "L1", "node_loads": [
                {"node": "G2", "fx": -5.0}, {"node": "H2", "fx": 5.0},
                {"node": "M2", "fx": 10.0}, {"node": "P2", "fx": 40.0},
                {"node": "W3", "fx": 20.0, "fz": -200.0}, {"node": "W4", "fx": 20.0, "fz": -200.0},
                {"node": "S1", "fz": -14.0}
            ]},
            {"id": "L2", "node_loads": [
                {"node": "G2", "fx": -20.0}, {"node": "H2", "fx": 20.0},
                {"node": "M2", "fx": 40.0}, {"node": "P2", "fx": 50.0},
                {"node": "W5", "fx": 40.0, "fz": -150.0}, {"node": "W6", "fx": 40.0, "fz": -150.0},
                {"node": "S1", "fz": -20.0}
            ]}
        ],
        "load_cases": [{
            "id": "BUILD",
            "nonlinear": {
                "stages": [
                    {"name": "S1", "add": [{"group": "FIRST"}], "loads": [{"pattern": "L1", "on": "all"}]},
                    {"name": "S2", "add": [{"group": "LATE"}], "loads": [{"pattern": "L2", "on": "all"}]}
                ]
            }
        }]
    });

    let m_fwd = Model::from_json(&v.to_string()).unwrap();
    let mut m_rev = m_fwd.clone();
    m_rev.nodes.reverse();
    m_rev.frames.reverse();
    m_rev.areas.reverse();
    m_rev.links.reverse();

    let rf = osab_solver::analyze(&m_fwd).unwrap().cases.remove(0);
    let rr = osab_solver::analyze(&m_rev).unwrap().cases.remove(0);
    assert!(rf.equilibrium.as_ref().unwrap().is_ok());
    assert!(rr.equilibrium.as_ref().unwrap().is_ok());

    for d in &rf.displacements {
        let o = rr.displacements.iter().find(|x| x.node == d.node).unwrap();
        for (k, (&a, &b)) in d
            .values
            .as_array()
            .iter()
            .zip(o.values.as_array().iter())
            .enumerate()
        {
            near(a, b, 1e-10, &format!("19 disp {}[{k}]", d.node));
        }
    }
    for c in &rf.components {
        let o = rr
            .components
            .iter()
            .find(|x| x.element == c.element && x.direction == c.direction)
            .unwrap();
        near(
            c.deformation,
            o.deformation,
            1e-10,
            &format!("19 comp {} def", c.element),
        );
        near(
            c.force,
            o.force,
            1e-10,
            &format!("19 comp {} force", c.element),
        );
        near(
            c.plastic,
            o.plastic,
            1e-10,
            &format!("19 comp {} plastic", c.element),
        );
    }
    for s in &rf.soil_pressures {
        let o = rr
            .soil_pressures
            .iter()
            .find(|x| x.element == s.element && x.node == s.node)
            .unwrap();
        near(
            s.pressure,
            o.pressure,
            1e-10,
            &format!("19 soil {}@{}", s.element, s.node),
        );
    }
}

/// Builds the 12-element, 3 m cantilever of tests 2, 3 and 12c (0.25 m segments, 0.2 x 0.2 m,
/// E = 24e6 kN/m^2, nu = 0.25) with optional second identical section (`COL2`) and optional extra
/// upper 12 elements (z = 3..6 m).
fn cantilever_model(
    n_elems: usize,
    geometry: Option<&str>,
    stages: Value,
    extra_patterns: Vec<Value>,
) -> Value {
    let mut nodes = Vec::with_capacity(n_elems + 1);
    for i in 0..=n_elems {
        nodes.push(json!({"id": format!("H{i}"), "x": 0.0, "y": 0.0, "z": 0.25 * i as f64}));
    }
    let mut frames = Vec::with_capacity(n_elems);
    for i in 0..n_elems {
        frames.push(json!({
            "id": format!("C{}", i + 1),
            "type": "frame",
            "nodes": [format!("H{i}"), format!("H{}", i + 1)],
            "material": "EL",
            "section": "COL"
        }));
    }
    let lower_half: Vec<String> = (1..=n_elems / 2).map(|i| format!("C{i}")).collect();
    let upper_half: Vec<String> = ((n_elems / 2 + 1)..=n_elems)
        .map(|i| format!("C{i}"))
        .collect();
    let col_sec = |id: &str| {
        json!({
            "id": id,
            "A": 0.04000000000000001,
            "I22": 0.00013333333333333337,
            "I33": 0.00013333333333333337,
            "J": 0.0002253333333333334,
            "depth": 0.2,
            "width": 0.2,
            "As2": 0.03333333333333334,
            "As3": 0.03333333333333334
        })
    };
    let mut nl = json!({
        "save_stages": "each",
        "stages": stages
    });
    if let Some(g) = geometry {
        nl["geometry"] = json!(g);
    }
    json!({
        "version": 5,
        "dimension": "2D",
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "EL", "E": 24e6, "nu": 0.25, "weight": 0.0}],
        "sections": [col_sec("COL"), col_sec("COL2")],
        "nodes": nodes,
        "supports": [{"node": "H0", "fix": "fixed"}],
        "frames": frames,
        "groups": [
            {"id": "LOWER", "frames": lower_half},
            {"id": "UPPER", "frames": upper_half}
        ],
        "load_patterns": extra_patterns,
        "load_cases": [{"id": "BUILD", "nonlinear": nl}]
    })
}

/// Tests 2 & 3: cantilever (12 elements of 0.25 m, 0.2 x 0.2, E 24e6, nu 0.25).
/// Stage 1: add All with 300 kN down at the top. Stage 2: 1 kN in +X at the top.
/// Checked with geometry "p-delta" (Test 2) and without P-Delta (Test 3).
#[test]
fn test_2_and_3_cantilever_with_and_without_pdelta() {
    let patterns = vec![
        json!({"id": "AX", "node_loads": [{"node": "H12", "fz": -300.0}]}),
        json!({"id": "LAT", "node_loads": [{"node": "H12", "fx": 1.0}]}),
    ];
    let stages = json!([
        {"name": "S1_AX", "add": [{"group": "All"}], "loads": [{"pattern": "AX", "on": "all"}]},
        {"name": "S2_LAT", "loads": [{"pattern": "LAT", "on": "all"}]}
    ]);

    // Test 2: with P-Delta.
    let v_pd = cantilever_model(12, Some("p-delta"), stages.clone(), patterns.clone());
    let r_pd = osab_solver::analyze(&Model::from_json(&v_pd.to_string()).unwrap()).unwrap();
    let s_pd: Vec<_> = r_pd.cases.iter().filter(|c| c.stage.is_some()).collect();
    assert_eq!(s_pd.len(), 2);
    for (k, c) in s_pd.iter().enumerate() {
        assert!(c.stopped.is_none(), "pd stage {k}");
        assert!(c.equilibrium.as_ref().unwrap().is_ok(), "pd stage {k} eq");
    }
    let end_pd = s_pd[1];
    near(
        disp(end_pd, "H12")[0],
        0.004_273_760_216,
        1e-7,
        "Test 2 ux top",
    );
    near(disp(end_pd, "H12")[2], -9.375e-4, 1e-9, "Test 2 uz top");
    near(react(end_pd, "H0")[0], -1.0, 1e-9, "Test 2 base FX");
    near(
        react(end_pd, "H0")[4],
        -4.282_128_064_88,
        1e-7,
        "Test 2 base MY",
    );
    // Global statics: -MY = 1 * 3 + 300 * ux_top.
    near(
        -react(end_pd, "H0")[4],
        3.0 + 300.0 * disp(end_pd, "H12")[0],
        1e-9,
        "Test 2 statics",
    );

    // Test 3: without P-Delta.
    let v_no = cantilever_model(12, None, stages, patterns);
    let r_no = osab_solver::analyze(&Model::from_json(&v_no.to_string()).unwrap()).unwrap();
    let s_no: Vec<_> = r_no.cases.iter().filter(|c| c.stage.is_some()).collect();
    assert_eq!(s_no.len(), 2);
    assert!(s_no[1].equilibrium.as_ref().unwrap().is_ok());
    near(
        disp(s_no[1], "H12")[0],
        0.002_821_875,
        1e-8,
        "Test 3 ux top",
    );
    near(react(s_no[1], "H0")[4], -3.0, 1e-9, "Test 3 base MY");
}

/// Test 12: P-Delta on two 3 m columns (12 elements each): 1 kN in +X at top of lower column,
/// then add upper 3 m column (zero force), then 100 kN down at new top.
/// Base moment = 1 * 3 + 100 * (ux_mid_at_add + shown_ux_top) to 1e-9.
#[test]
fn test_12_pdelta_two_stacked_columns() {
    let patterns = vec![
        json!({"id": "LAT", "node_loads": [{"node": "H12", "fx": 1.0}]}),
        json!({"id": "TOP_AX", "node_loads": [{"node": "H24", "fz": -100.0}]}),
    ];
    let stages = json!([
        {"name": "S1", "add": [{"group": "LOWER"}], "loads": [{"pattern": "LAT", "on": "all"}]},
        {"name": "S2_ADD", "add": [{"group": "UPPER"}]},
        {"name": "S3_AX", "loads": [{"pattern": "TOP_AX", "on": "all"}]}
    ]);
    let v = cantilever_model(24, Some("p-delta"), stages, patterns);
    let r = osab_solver::analyze(&Model::from_json(&v.to_string()).unwrap()).unwrap();
    let s: Vec<_> = r.cases.iter().filter(|c| c.stage.is_some()).collect();
    assert_eq!(s.len(), 3);
    for (k, c) in s.iter().enumerate() {
        assert!(c.stopped.is_none(), "stage {k}");
        assert!(c.equilibrium.as_ref().unwrap().is_ok(), "stage {k} eq");
    }

    // After adding upper column (S2_ADD): upper elements have zero end forces and H12 did not move.
    let ux_mid_add = disp(s[0], "H12")[0];
    near(disp(s[1], "H12")[0], ux_mid_add, 1e-12, "S2 H12 unchanged");
    near(disp(s[1], "H24")[0], 0.0, 1e-12, "S2 H24 shown 0");
    for f in s[1].frames.iter().skip(12) {
        for &val in &f.end_forces {
            near(val, 0.0, 1e-12, &format!("S2 upper {} force", f.element));
        }
    }

    // End of S3_AX: base moment = 1 * 3 + 100 * (ux_mid_at_add + shown_ux_top) to 1e-9.
    let ux_top_shown = disp(s[2], "H24")[0];
    let want_my = -(3.0 + 100.0 * (ux_mid_add + ux_top_shown));
    near(react(s[2], "H0")[4], want_my, 1e-9, "Test 12 base MY");
    near(react(s[2], "H0")[0], -1.0, 1e-9, "Test 12 base FX");
    near(react(s[2], "H0")[2], 100.0, 1e-9, "Test 12 base FZ");
}

/// Test 12b: cantilever of Test 2 after both loads, its section changed to an identical section:
/// base moment = 3 + 300 * ux_top_end (lean goes on counting; only elastic part resets).
/// Checks both base reaction MY and the reported base element end moment.
#[test]
fn test_12b_pdelta_section_change_keeps_lean() {
    let patterns = vec![
        json!({"id": "AX", "node_loads": [{"node": "H12", "fz": -300.0}]}),
        json!({"id": "LAT", "node_loads": [{"node": "H12", "fx": 1.0}]}),
    ];
    let stages = json!([
        {"name": "S1_AX", "add": [{"group": "All"}], "loads": [{"pattern": "AX", "on": "all"}]},
        {"name": "S2_LAT", "loads": [{"pattern": "LAT", "on": "all"}]},
        {"name": "S3_CHG", "change": [{"group": "All", "section": "COL2"}]}
    ]);
    let v = cantilever_model(12, Some("p-delta"), stages, patterns);
    let r = osab_solver::analyze(&Model::from_json(&v.to_string()).unwrap()).unwrap();
    let s: Vec<_> = r.cases.iter().filter(|c| c.stage.is_some()).collect();
    assert_eq!(s.len(), 3);
    for (k, c) in s.iter().enumerate() {
        assert!(c.stopped.is_none(), "stage {k}");
        assert!(c.equilibrium.as_ref().unwrap().is_ok(), "stage {k} eq");
    }

    let ux_s2 = disp(s[1], "H12")[0];
    let ux_s3 = disp(s[2], "H12")[0];
    assert!(
        ux_s3 > ux_s2 * 1.5,
        "after section change the lean carries on and elastic part settles anew: s2={ux_s2}, s3={ux_s3}"
    );
    let want_m_base = 3.0 + 300.0 * ux_s3;
    near(-react(s[2], "H0")[4], want_m_base, 1e-9, "Test 12b base MY");
    near(react(s[2], "H0")[0], -1.0, 1e-9, "Test 12b base FX");
    near(react(s[2], "H0")[2], 300.0, 1e-9, "Test 12b base FZ");

    // Check the reported base element (C1) end moment at station 0 matches the base reaction moment.
    let c1 = s[2].frames.iter().find(|f| f.element.0 == "C1").unwrap();
    let m_elem = c1.stations[0].M2.abs().max(c1.stations[0].M3.abs());
    near(m_elem, want_m_base, 1e-9, "Test 12b C1 base end moment");
}

/// Test 12c (the numbers worked out by a separate script with the same element): cantilever of Test 2
/// (12 elements of 0.25 m), geometry p-delta,
/// lower 6 with 10 kN +X at z=1.5 (and once more with 100 kN down at z=1.5), add upper 6 (no load),
/// 300 kN down at top. Checks all target numbers to 1e-7 relative and global statics to 1e-9.
#[test]
fn test_12c_late_column_pdelta() {
    let run_case = |with_100: bool| -> Vec<CaseResults> {
        let mut l1_loads = vec![json!({"node": "H6", "fx": 10.0})];
        if with_100 {
            l1_loads.push(json!({"node": "H6", "fz": -100.0}));
        }
        let patterns = vec![
            json!({"id": "L1", "node_loads": l1_loads}),
            json!({"id": "L3", "node_loads": [{"node": "H12", "fz": -300.0}]}),
        ];
        let stages = json!([
            {"name": "S1", "add": [{"group": "LOWER"}], "loads": [{"pattern": "L1", "on": "all"}]},
            {"name": "S2", "add": [{"group": "UPPER"}]},
            {"name": "S3", "loads": [{"pattern": "L3", "on": "all"}]}
        ]);
        let v = cantilever_model(12, Some("p-delta"), stages, patterns);
        let r = osab_solver::analyze(&Model::from_json(&v.to_string()).unwrap()).unwrap();
        r.cases.into_iter().filter(|c| c.stage.is_some()).collect()
    };

    // Case 1: without 100 kN.
    let s_no = run_case(false);
    assert_eq!(s_no.len(), 3);
    for (k, c) in s_no.iter().enumerate() {
        assert!(c.equilibrium.as_ref().unwrap().is_ok(), "12c-no s{k} eq");
        near(react(c, "H0")[0], -10.0, 1e-9, &format!("12c-no s{k} FX"));
    }
    near(disp(&s_no[0], "H6")[0], 0.0035625, 1e-7, "12c-no S1 ux6");
    near(react(&s_no[0], "H0")[4], -15.0, 1e-7, "12c-no S1 MY");
    near(disp(&s_no[1], "H6")[0], 0.0035625, 1e-12, "12c-no S2 ux6");
    near(disp(&s_no[1], "H12")[0], 0.0, 1e-12, "12c-no S2 ux12");
    near(react(&s_no[1], "H0")[4], -15.0, 1e-12, "12c-no S2 MY");
    let ux6_s2 = disp(&s_no[1], "H6")[0];
    let ux6_s3 = disp(&s_no[2], "H6")[0];
    let ux12_s3 = disp(&s_no[2], "H12")[0];
    let my_s3 = react(&s_no[2], "H0")[4];
    near(ux6_s3, 0.003979133995, 1e-7, "12c-no S3 ux6");
    near(ux12_s3, 0.001148741051, 1e-7, "12c-no S3 ux12");
    near(my_s3, -16.41337232, 1e-7, "12c-no S3 MY");
    near(
        -my_s3,
        15.0 + 300.0 * (ux6_s2 + ux12_s3),
        1e-9,
        "12c-no S3 statics",
    );

    // Case 2: with 100 kN down at z = 1.5 in stage 1.
    let s_w = run_case(true);
    assert_eq!(s_w.len(), 3);
    for (k, c) in s_w.iter().enumerate() {
        assert!(c.equilibrium.as_ref().unwrap().is_ok(), "12c-w s{k} eq");
        near(react(c, "H0")[0], -10.0, 1e-9, &format!("12c-w s{k} FX"));
    }
    near(disp(&s_w[0], "H6")[0], 0.00366658265, 1e-7, "12c-w S1 ux6");
    near(react(&s_w[0], "H0")[4], -15.36665827, 1e-7, "12c-w S1 MY");
    near(
        disp(&s_w[1], "H6")[0],
        disp(&s_w[0], "H6")[0],
        1e-12,
        "12c-w S2 ux6",
    );
    near(disp(&s_w[1], "H12")[0], 0.0, 1e-12, "12c-w S2 ux12");
    let ux6_w2 = disp(&s_w[1], "H6")[0];
    let ux6_w3 = disp(&s_w[2], "H6")[0];
    let ux12_w3 = disp(&s_w[2], "H12")[0];
    let my_w3 = react(&s_w[2], "H0")[4];
    near(ux6_w3, 0.004113357783, 1e-7, "12c-w S3 ux6");
    near(ux12_w3, 0.001232137302, 1e-7, "12c-w S3 ux12");
    near(my_w3, -16.88095176, 1e-7, "12c-w S3 MY");
    near(
        -my_w3,
        15.0 + 300.0 * (ux6_w2 + ux12_w3) + 100.0 * ux6_w3,
        1e-9,
        "12c-w S3 statics",
    );
}

/// Test 15: a late member under P-Delta whose stage has no load moves nothing (1e-12 relative).
#[test]
fn test_15_late_member_under_pdelta_no_load_moves_nothing() {
    // Loaded frame (columns C1, C2 + beam B1) with P-Delta under gravity and lateral load;
    // Stage 2 adds a late diagonal brace D1 between moved joints (N1 -> N4) with no load.
    let v = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "M", "E": 25e6, "nu": 0.2}],
        "sections": [{"id": "S", "A": 0.16, "I22": 2e-3, "I33": 2e-3, "J": 3e-3}],
        "nodes": [
            {"id": "N1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "N2", "x": 4.0, "y": 0.0, "z": 0.0},
            {"id": "N3", "x": 0.0, "y": 0.0, "z": 3.0},
            {"id": "N4", "x": 4.0, "y": 0.0, "z": 3.0}
        ],
        "supports": [
            {"node": "N1", "fix": "fixed"},
            {"node": "N2", "fix": "fixed"}
        ],
        "frames": [
            {"id": "C1", "type": "frame", "nodes": ["N1", "N3"], "material": "M", "section": "S"},
            {"id": "C2", "type": "frame", "nodes": ["N2", "N4"], "material": "M", "section": "S"},
            {"id": "B1", "type": "frame", "nodes": ["N3", "N4"], "material": "M", "section": "S"},
            {"id": "D1", "type": "frame", "nodes": ["N1", "N4"], "material": "M", "section": "S"}
        ],
        "groups": [
            {"id": "PORTAL", "frames": ["C1", "C2", "B1"]},
            {"id": "BRACE", "frames": ["D1"]}
        ],
        "load_patterns": [
            {"id": "L1", "node_loads": [
                {"node": "N3", "fx": 50.0, "fz": -300.0},
                {"node": "N4", "fx": 50.0, "fz": -300.0}
            ]}
        ],
        "load_cases": [{
            "id": "BUILD",
            "nonlinear": {
                "geometry": "p-delta",
                "save_stages": "each",
                "stages": [
                    {"name": "S1", "add": [{"group": "PORTAL"}], "loads": [{"pattern": "L1", "on": "all"}]},
                    {"name": "S2_ADD", "add": [{"group": "BRACE"}]}
                ]
            }
        }]
    });
    let r = osab_solver::analyze(&Model::from_json(&v.to_string()).unwrap()).unwrap();
    let s: Vec<_> = r.cases.iter().filter(|c| c.stage.is_some()).collect();
    assert_eq!(s.len(), 2);
    assert!(s[0].equilibrium.as_ref().unwrap().is_ok());
    assert!(s[1].equilibrium.as_ref().unwrap().is_ok());
    for n in ["N3", "N4"] {
        let u1 = disp(s[0], n);
        let u2 = disp(s[1], n);
        for d in 0..6 {
            near(u2[d], u1[d], 1e-12, &format!("Test 15 disp {n}[{d}]"));
        }
    }
    let d1 = s[1].frames.iter().find(|f| f.element.0 == "D1").unwrap();
    for (k, &val) in d1.end_forces.iter().enumerate() {
        assert!(
            val.abs() <= 1e-8 * 600.0,
            "Test 15 D1 end_force[{k}]: got {val:.3e}"
        );
    }
}

/// Appends an independent edge-tie assembly (wall + edge beam + edge_constraint, at x = 100 m) to a
/// 3D model, added in stage 1 and loaded in every stage, to exercise `StageView::origin` translation.
fn add_independent_edge_tie(mut v: Value) -> Value {
    v["dimension"] = json!("3D");
    if v.get("materials").is_none() || v["materials"].as_array().unwrap().is_empty() {
        v["materials"] = json!([]);
    }
    v["materials"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "ET_M", "E": 30e6, "nu": 0.2}));
    if v.get("sections").is_none() {
        v["sections"] = json!([]);
    }
    v["sections"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "ET_B", "A": 0.12, "I22": 1e-3, "I33": 1e-3, "J": 1e-3}));
    if v.get("area_sections").is_none() {
        v["area_sections"] = json!([]);
    }
    v["area_sections"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id": "ET_W", "type": "shell-thin", "material": "ET_M", "thickness": 0.2}));
    for n in [
        json!({"id": "ET1", "x": 100.0, "y": 0.0, "z": 0.0}),
        json!({"id": "ET2", "x": 102.0, "y": 0.0, "z": 0.0}),
        json!({"id": "ET3", "x": 100.0, "y": 0.0, "z": 3.0}),
        json!({"id": "ET4", "x": 102.0, "y": 0.0, "z": 3.0}),
        json!({"id": "ET5", "x": 101.0, "y": 0.0, "z": 3.0}),
    ] {
        v["nodes"].as_array_mut().unwrap().push(n);
    }
    for s in [
        json!({"node": "ET1", "fix": "fixed"}),
        json!({"node": "ET2", "fix": "fixed"}),
    ] {
        v["supports"].as_array_mut().unwrap().push(s);
    }
    if v.get("frames").is_none() {
        v["frames"] = json!([]);
    }
    v["frames"].as_array_mut().unwrap().push(json!({
        "id": "ET_BM",
        "type": "frame",
        "nodes": ["ET3", "ET5"],
        "material": "ET_M",
        "section": "ET_B"
    }));
    if v.get("areas").is_none() {
        v["areas"] = json!([]);
    }
    v["areas"].as_array_mut().unwrap().push(json!({
        "id": "ET_WALL",
        "nodes": ["ET1", "ET2", "ET4", "ET3"],
        "section": "ET_W"
    }));
    v["edge_constraints"] = json!([
        {"node": "ET5", "area": "ET_WALL", "edge": ["ET3", "ET4"], "position": 0.5}
    ]);
    if v.get("groups").is_none() {
        v["groups"] = json!([]);
    }
    v["groups"].as_array_mut().unwrap().push(json!({
        "id": "ET_GRP",
        "frames": ["ET_BM"],
        "areas": ["ET_WALL"]
    }));
    v["load_patterns"].as_array_mut().unwrap().push(json!({
        "id": "ET_P",
        "node_loads": [{"node": "ET5", "fx": 5.0, "fz": -10.0}]
    }));
    for lc in v["load_cases"].as_array_mut().unwrap() {
        if let Some(stages) = lc
            .get_mut("nonlinear")
            .and_then(|n| n.get_mut("stages"))
            .and_then(|s| s.as_array_mut())
        {
            for (idx, st) in stages.iter_mut().enumerate() {
                if idx == 0 {
                    if st.get("add").is_none() {
                        st["add"] = json!([]);
                    }
                    st["add"]
                        .as_array_mut()
                        .unwrap()
                        .push(json!({"group": "ET_GRP"}));
                }
                if st.get("loads").is_none() {
                    st["loads"] = json!([]);
                }
                st["loads"]
                    .as_array_mut()
                    .unwrap()
                    .push(json!({"pattern": "ET_P", "on": {"group": "ET_GRP"}}));
            }
        }
    }
    v
}

/// Compares every stage snapshot of `with_et` against `plain` for all nodes, links, frames,
/// components and fiber walls of `plain`, to 1e-9, and checks equilibrium of every saved step.
fn assert_matches_with_edge_tie(tag: &str, plain_v: Value) {
    let plain_m = Model::from_json(&plain_v.to_string()).unwrap();
    let et_v = add_independent_edge_tie(plain_v);
    let et_m = Model::from_json(&et_v.to_string()).unwrap();
    let r_plain = osab_solver::analyze(&plain_m).unwrap();
    let r_et = osab_solver::analyze(&et_m).unwrap();

    let sp: Vec<_> = r_plain.cases.iter().filter(|c| c.stage.is_some()).collect();
    let se: Vec<_> = r_et.cases.iter().filter(|c| c.stage.is_some()).collect();
    assert_eq!(sp.len(), se.len(), "{tag}: stage count");
    for (k, (cp, ce)) in sp.iter().zip(&se).enumerate() {
        assert!(
            cp.equilibrium.as_ref().unwrap().is_ok(),
            "{tag} plain s{k} eq"
        );
        assert!(ce.equilibrium.as_ref().unwrap().is_ok(), "{tag} et s{k} eq");
        for dp in &cp.displacements {
            let de = ce.displacements.iter().find(|d| d.node == dp.node).unwrap();
            for (d, (&a, &b)) in dp
                .values
                .as_array()
                .iter()
                .zip(de.values.as_array().iter())
                .enumerate()
            {
                near(b, a, 1e-9, &format!("{tag} s{k} disp {}[{d}]", dp.node));
            }
        }
        for rp in &cp.reactions {
            let re = ce.reactions.iter().find(|r| r.node == rp.node).unwrap();
            for (d, (&a, &b)) in rp
                .values
                .as_array()
                .iter()
                .zip(re.values.as_array().iter())
                .enumerate()
            {
                near(b, a, 1e-9, &format!("{tag} s{k} react {}[{d}]", rp.node));
            }
        }
        for lp in &cp.links {
            let le = ce.links.iter().find(|l| l.element == lp.element).unwrap();
            near(
                le.stations[0].P,
                lp.stations[0].P,
                1e-9,
                &format!("{tag} s{k} link {} P", lp.element),
            );
        }
        for cvp in &cp.components {
            let cve = ce
                .components
                .iter()
                .find(|c| c.element == cvp.element && c.direction == cvp.direction)
                .unwrap();
            near(
                cve.deformation,
                cvp.deformation,
                1e-9,
                &format!("{tag} s{k} comp {} def", cvp.element),
            );
            near(
                cve.force,
                cvp.force,
                1e-9,
                &format!("{tag} s{k} comp {} force", cvp.element),
            );
            near(
                cve.plastic,
                cvp.plastic,
                1e-9,
                &format!("{tag} s{k} comp {} plastic", cvp.element),
            );
        }
        for fwp in &cp.fiber_walls {
            let fwe = ce
                .fiber_walls
                .iter()
                .find(|w| w.element == fwp.element)
                .unwrap();
            near(fwe.axial, fwp.axial, 1e-9, &format!("{tag} s{k} fw axial"));
            near(
                fwe.moment,
                fwp.moment,
                1e-9,
                &format!("{tag} s{k} fw moment"),
            );
        }
    }
}

/// Test 21: translated `origin` (with an independent edge-tie wall + beam present from stage 1 and
/// loaded in every stage) on Tests 4, 6, 10 and 12c matches without it to 1e-9 and closes balance.
#[test]
fn test_21_translated_origin_matches_plain_for_tests_4_6_10_12c() {
    // Test 4 + 5 model.
    let v4 = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "M", "E": 8.0e6, "nu": 0.25}],
        "sections": [{"id": "BAR", "A": 0.01, "I22": 1e-4, "I33": 1e-4, "J": 1e-4}],
        "link_properties": [{
            "id": "GAP",
            "stiffness": {"U1": 160000.0},
            "nonlinear": {"U1": {"law": "gap", "stiffness": 160000.0, "opening": 0.001}}
        }],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 1.0, "y": 0.0, "z": 0.0}
        ],
        "supports": [
            {"node": "1", "fix": "fixed"},
            {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
        ],
        "frames": [
            {"id": "B1", "type": "truss", "nodes": ["1", "2"], "material": "M", "section": "BAR"}
        ],
        "links": [
            {"id": "G1", "type": "linear", "nodes": ["1", "2"], "property": "GAP"}
        ],
        "groups": [
            {"id": "BAR_G", "frames": ["B1"]},
            {"id": "GAP_G", "links": ["G1"]}
        ],
        "load_patterns": [
            {"id": "P40", "node_loads": [{"node": "2", "fx": -40.0}]},
            {"id": "P100", "node_loads": [{"node": "2", "fx": -100.0}]}
        ],
        "load_cases": [{
            "id": "BUILD",
            "nonlinear": {
                "save_stages": "each",
                "stages": [
                    {"name": "S1", "add": [{"group": "BAR_G"}], "loads": [{"pattern": "P40", "on": "all"}]},
                    {"name": "S2", "add": [{"group": "GAP_G"}], "loads": [{"pattern": "P100", "on": "all"}]},
                    {"name": "S3", "remove": [{"group": "GAP_G"}]}
                ]
            }
        }]
    });
    assert_matches_with_edge_tie("T21_4", v4);

    // Test 6 + 7 model.
    let v6 = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [],
        "sections": [],
        "frames": [],
        "link_properties": [
            {"id": "LIN", "stiffness": {"U1": 2000.0}},
            {
                "id": "PL",
                "stiffness": {"U1": 2000.0},
                "nonlinear": {
                    "U1": {
                        "law": "plastic",
                        "hysteresis": "kinematic",
                        "points": [[-0.04, -50.0], [-0.01, -20.0], [0.0, 0.0], [0.01, 20.0], [0.04, 50.0]]
                    }
                }
            }
        ],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 1.0, "y": 0.0, "z": 0.0}
        ],
        "supports": [
            {"node": "1", "fix": "fixed"},
            {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
        ],
        "links": [
            {"id": "L1", "type": "linear", "nodes": ["1", "2"], "property": "LIN"},
            {"id": "P1", "type": "linear", "nodes": ["1", "2"], "property": "PL"}
        ],
        "groups": [
            {"id": "G_LIN", "links": ["L1"]},
            {"id": "G_PL", "links": ["P1"]}
        ],
        "load_patterns": [
            {"id": "F40", "node_loads": [{"node": "2", "fx": 40.0}]},
            {"id": "F50", "node_loads": [{"node": "2", "fx": 50.0}]}
        ],
        "load_cases": [{
            "id": "BUILD",
            "nonlinear": {
                "save_stages": "each",
                "stages": [
                    {"name": "S1", "add": [{"group": "G_LIN"}], "loads": [{"pattern": "F40", "on": "all"}]},
                    {"name": "S2", "add": [{"group": "G_PL"}], "loads": [{"pattern": "F50", "on": "all"}]},
                    {"name": "S3", "remove": [{"group": "G_LIN"}]}
                ]
            }
        }]
    });
    assert_matches_with_edge_tie("T21_6", v6);

    // Test 10 model (fiber wall added on loaded wall).
    let v10 = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [
            {
                "id": "CONC",
                "E": 30e6,
                "nu": 0.0,
                "nonlinear": {
                    "points": [[-0.002, -60000.0], [0.0, 0.0], [0.0002, 6000.0], [0.001, 0.0]],
                    "hysteresis": "concrete",
                    "energy_factor": 0.0
                }
            },
            {
                "id": "STEEL",
                "E": 30e6,
                "nu": 0.0,
                "nonlinear": {
                    "points": [[-0.002, -60000.0], [0.0, 0.0], [0.002, 60000.0]],
                    "hysteresis": "kinematic"
                }
            }
        ],
        "sections": [],
        "frames": [],
        "area_sections": [{
            "id": "WSEC",
            "type": "shell-thin",
            "thickness": 0.25,
            "material": "CONC",
            "property_type": "wall",
            "wall_reinforcement": {
                "vertical": 0.01,
                "concrete": "CONC",
                "steel": "STEEL",
                "fibers": {"concrete": 5, "steel": 4},
                "bars_out_of_concrete": true
            }
        }],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 2.0, "y": 0.0, "z": 0.0},
            {"id": "3", "x": 0.0, "y": 0.0, "z": 3.0},
            {"id": "4", "x": 2.0, "y": 0.0, "z": 3.0},
            {"id": "5", "x": 0.0, "y": 0.0, "z": 6.0},
            {"id": "6", "x": 2.0, "y": 0.0, "z": 6.0}
        ],
        "supports": [
            {"node": "1", "fix": "fixed"},
            {"node": "2", "fix": "fixed"}
        ],
        "areas": [
            {"id": "W1", "nodes": ["1", "2", "4", "3"], "section": "WSEC"},
            {"id": "W2", "nodes": ["3", "4", "6", "5"], "section": "WSEC"}
        ],
        "groups": [
            {"id": "G1", "areas": ["W1"]},
            {"id": "G2", "areas": ["W2"]}
        ],
        "load_patterns": [
            {"id": "L1", "node_loads": [
                {"node": "3", "fx": 50.0, "fz": -400.0},
                {"node": "4", "fx": 50.0, "fz": -400.0}
            ]},
            {"id": "L3", "node_loads": [
                {"node": "5", "fx": 20.0, "fz": -150.0},
                {"node": "6", "fx": 20.0, "fz": -150.0}
            ]}
        ],
        "load_cases": [{
            "id": "BUILD",
            "nonlinear": {
                "save_stages": "each",
                "stages": [
                    {"name": "S1", "add": [{"group": "G1"}], "loads": [{"pattern": "L1", "on": "all"}]},
                    {"name": "S2_ADD", "add": [{"group": "G2"}]},
                    {"name": "S3_LOAD", "loads": [{"pattern": "L3", "on": "all"}]}
                ]
            }
        }]
    });
    assert_matches_with_edge_tie("T21_10", v10);

    // Test 12c (with 100 kN) model in 3D (so the independent 3D edge-tie wall shares the model).
    let mut v12c = cantilever_model(
        12,
        Some("p-delta"),
        json!([
            {"name": "S1", "add": [{"group": "LOWER"}], "loads": [{"pattern": "L1", "on": {"group": "LOWER"}}]},
            {"name": "S2", "add": [{"group": "UPPER"}]},
            {"name": "S3", "loads": [{"pattern": "L3", "on": {"group": "UPPER"}}]}
        ]),
        vec![
            json!({"id": "L1", "node_loads": [{"node": "H6", "fx": 10.0, "fz": -100.0}]}),
            json!({"id": "L3", "node_loads": [{"node": "H12", "fz": -300.0}]}),
        ],
    );
    v12c["dimension"] = json!("3D");
    assert_matches_with_edge_tie("T21_12c", v12c);
}

/// Test 17 and Commit 5 notes:
/// (a) Every saved step passes the equilibrium check; absent plastic link, gap link, fiber wall,
///     and one-sided area spring show exact zeros in stage 1, and `Step::Max`/`Step::Min` bounds
///     include those zeros.
/// (b) `PAST_C` warning is emitted once per staged case even when multiple stages are past C.
/// (c) Dropped-loads notes across multiple change stages are gathered into one note per case.
#[test]
fn test_17_absent_zeros_bounds_past_c_and_dropped_notes() {
    use osab_solver::results::Step;

    // (a) Absent components show exact zeros in stage 1; bounds include those zeros.
    let v_abs = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [
            {"id": "M", "E": 30e6, "nu": 0.0},
            {
                "id": "CONC",
                "E": 30e6,
                "nu": 0.0,
                "nonlinear": {
                    "points": [[-0.002, -60000.0], [0.0, 0.0], [0.0002, 6000.0], [0.001, 0.0]],
                    "hysteresis": "concrete",
                    "energy_factor": 0.0
                }
            },
            {
                "id": "STEEL",
                "E": 30e6,
                "nu": 0.0,
                "nonlinear": {
                    "points": [[-0.002, -60000.0], [0.0, 0.0], [0.002, 60000.0]],
                    "hysteresis": "kinematic"
                }
            }
        ],
        "sections": [{"id": "COL", "A": 0.16, "I22": 2e-3, "I33": 2e-3, "J": 3e-3}],
        "area_sections": [
            {
                "id": "WSEC",
                "type": "shell-thin",
                "thickness": 0.25,
                "material": "CONC",
                "property_type": "wall",
                "wall_reinforcement": {
                    "vertical": 0.01,
                    "concrete": "CONC",
                    "steel": "STEEL",
                    "fibers": {"concrete": 5, "steel": 4},
                    "bars_out_of_concrete": true
                }
            },
            {"id": "MSEC", "type": "shell-thin", "thickness": 0.4, "material": "M"}
        ],
        "area_spring_props": [
            {"id": "SOIL", "u3": 10000.0, "one_sided": {"u3": "compression"}}
        ],
        "link_properties": [
            {"id": "LIN", "stiffness": {"U1": 2000.0}},
            {
                "id": "PL",
                "stiffness": {"U1": 2000.0},
                "nonlinear": {
                    "U1": {
                        "law": "plastic",
                        "hysteresis": "kinematic",
                        "points": [[-0.04, -50.0], [-0.01, -20.0], [0.0, 0.0], [0.01, 20.0], [0.04, 50.0]]
                    }
                }
            },
            {
                "id": "GP",
                "stiffness": {"U1": 10000.0},
                "nonlinear": {"U1": {"law": "gap", "stiffness": 10000.0, "opening": 0.001}}
            }
        ],
        "nodes": [
            {"id": "B1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "B2", "x": 1.0, "y": 0.0, "z": 0.0},
            {"id": "W1", "x": 10.0, "y": 0.0, "z": 0.0},
            {"id": "W2", "x": 12.0, "y": 0.0, "z": 0.0},
            {"id": "W3", "x": 10.0, "y": 0.0, "z": 3.0},
            {"id": "W4", "x": 12.0, "y": 0.0, "z": 3.0},
            {"id": "M1", "x": 20.0, "y": 0.0, "z": 0.0},
            {"id": "M2", "x": 22.0, "y": 0.0, "z": 0.0},
            {"id": "M3", "x": 22.0, "y": 2.0, "z": 0.0},
            {"id": "M4", "x": 20.0, "y": 2.0, "z": 0.0}
        ],
        "supports": [
            {"node": "B1", "fix": "fixed"},
            {"node": "B2", "fix": ["uy", "uz", "rx", "ry", "rz"]},
            {"node": "W1", "fix": "fixed"},
            {"node": "W2", "fix": "fixed"},
            {"node": "M1", "fix": ["ux", "uy", "rz"]},
            {"node": "M2", "fix": ["ux", "uy", "rz"]},
            {"node": "M3", "fix": ["ux", "uy", "rz"]},
            {"node": "M4", "fix": ["ux", "uy", "rz"]}
        ],
        "links": [
            {"id": "LLIN", "type": "linear", "nodes": ["B1", "B2"], "property": "LIN"},
            {"id": "LPL", "type": "linear", "nodes": ["B1", "B2"], "property": "PL"},
            {"id": "LGAP", "type": "linear", "nodes": ["B1", "B2"], "property": "GP"}
        ],
        "areas": [
            {"id": "WALL", "nodes": ["W1", "W2", "W4", "W3"], "section": "WSEC"},
            {"id": "MAT", "nodes": ["M1", "M2", "M3", "M4"], "section": "MSEC", "area_spring": "SOIL"}
        ],
        "groups": [
            {"id": "EARLY", "links": ["LLIN"]},
            {"id": "LATE", "links": ["LPL", "LGAP"], "areas": ["WALL", "MAT"]}
        ],
        "load_patterns": [
            {"id": "P1", "node_loads": [{"node": "B2", "fx": 20.0}]},
            {
                "id": "P2",
                "node_loads": [
                    {"node": "B2", "fx": 40.0},
                    {"node": "W3", "fz": -200.0},
                    {"node": "W4", "fz": -200.0},
                    {"node": "M1", "fz": -50.0},
                    {"node": "M2", "fz": -50.0},
                    {"node": "M3", "fz": -50.0},
                    {"node": "M4", "fz": -50.0}
                ]
            }
        ],
        "load_cases": [{
            "id": "BUILD",
            "nonlinear": {
                "save_stages": "each",
                "stages": [
                    {"name": "S1", "add": [{"group": "EARLY"}], "loads": [{"pattern": "P1", "on": "all"}]},
                    {"name": "S2", "add": [{"group": "LATE"}], "loads": [{"pattern": "P2", "on": "all"}]}
                ]
            }
        }]
    });
    let r_abs = osab_solver::analyze(&Model::from_json(&v_abs.to_string()).unwrap()).unwrap();
    let snaps: Vec<_> = r_abs.cases.iter().filter(|c| c.stage.is_some()).collect();
    assert_eq!(snaps.len(), 2);
    for (k, c) in snaps.iter().enumerate() {
        assert!(c.equilibrium.as_ref().unwrap().is_ok(), "S{k} equilibrium");
    }

    // Stage 1: LPL, LGAP, WALL, MAT are all absent -> exact 0.0 in every component/wall/link/soil row.
    assert!(!snaps[0].components.is_empty());
    for cv in &snaps[0].components {
        assert_eq!(
            cv.deformation, 0.0,
            "S1 absent component {} def",
            cv.element
        );
        assert_eq!(cv.force, 0.0, "S1 absent component {} force", cv.element);
        assert_eq!(
            cv.plastic, 0.0,
            "S1 absent component {} plastic",
            cv.element
        );
        assert_eq!(
            cv.tangent, 0.0,
            "S1 absent component {} tangent",
            cv.element
        );
        assert_eq!(cv.branch, 0, "S1 absent component {} branch", cv.element);
    }
    assert_eq!(snaps[0].fiber_walls.len(), 1);
    let fw0 = &snaps[0].fiber_walls[0];
    assert_eq!(fw0.axial, 0.0);
    assert_eq!(fw0.moment, 0.0);
    assert_eq!(fw0.concrete_compression, 0.0);
    assert_eq!(fw0.concrete_tension, 0.0);
    assert_eq!(fw0.steel_compression, 0.0);
    assert_eq!(fw0.steel_tension, 0.0);
    for ld in &snaps[0].link_deformations {
        assert_eq!(ld.u, [0.0; 6], "S1 absent link_deformation {}", ld.element);
    }
    for sp in &snaps[0].soil_pressures {
        assert_eq!(sp.pressure, 0.0, "S1 absent soil_pressure {}", sp.node);
    }

    // Bounds over saved steps include Stage 1's zeros.
    let c_max = r_abs
        .cases
        .iter()
        .find(|c| c.id.0 == "BUILD" && c.step == Some(Step::Max))
        .unwrap();
    let c_min = r_abs
        .cases
        .iter()
        .find(|c| c.id.0 == "BUILD" && c.step == Some(Step::Min))
        .unwrap();
    let pl_s2 = snaps[1]
        .components
        .iter()
        .find(|c| c.element.0 == "LPL")
        .unwrap();
    assert!(pl_s2.force > 0.0 && pl_s2.deformation > 0.0);
    let pl_max = c_max
        .components
        .iter()
        .find(|c| c.element.0 == "LPL")
        .unwrap();
    let pl_min = c_min
        .components
        .iter()
        .find(|c| c.element.0 == "LPL")
        .unwrap();
    assert_eq!(pl_max.force, pl_s2.force);
    assert_eq!(pl_min.force, 0.0);
    assert_eq!(pl_min.deformation, 0.0);
    assert_eq!(pl_min.steps.unwrap()[0], 0);
    assert_eq!(pl_min.steps.unwrap()[1], 0);

    let fw_s2 = &snaps[1].fiber_walls[0];
    assert!(fw_s2.axial < 0.0 && fw_s2.concrete_compression < 0.0);
    assert_eq!(c_max.fiber_walls[0].axial, 0.0);
    assert_eq!(c_max.fiber_walls[0].concrete_compression, 0.0);
    assert_eq!(c_max.fiber_walls[0].steps.unwrap()[0], 0);
    assert_eq!(c_min.fiber_walls[0].axial, fw_s2.axial);
    assert_eq!(
        c_min.fiber_walls[0].concrete_compression,
        fw_s2.concrete_compression
    );
    assert_eq!(c_min.fiber_walls[0].steps.unwrap()[0], 1);

    for sp in &c_max.soil_pressures {
        assert_eq!(sp.pressure, 0.0, "Max soil pressure includes absent 0");
    }
    for sp in &c_min.soil_pressures {
        assert!(sp.pressure < 0.0, "Min soil pressure has S2 compression");
    }

    // (b) PAST_C warning emitted once per staged case even when two stages are past C.
    let v_past_c = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [],
        "sections": [],
        "link_properties": [
            {"id": "LIN", "stiffness": {"U1": 5000.0}},
            {
                "id": "DROP",
                "stiffness": {"U1": 2000.0},
                "nonlinear": {
                    "U1": {
                        "law": "plastic",
                        "hysteresis": "kinematic",
                        "points": [[-0.02, -15.0], [-0.01, -25.0], [0.0, 0.0], [0.01, 20.0], [0.02, 10.0]]
                    }
                }
            }
        ],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 1.0, "y": 0.0, "z": 0.0}
        ],
        "supports": [
            {"node": "1", "fix": "fixed"},
            {"node": "2", "fix": ["uy", "uz", "rx", "ry", "rz"]}
        ],
        "links": [
            {"id": "L1", "type": "linear", "nodes": ["1", "2"], "property": "LIN"},
            {"id": "L2", "type": "linear", "nodes": ["1", "2"], "property": "DROP"}
        ],
        "load_patterns": [
            {"id": "F1", "node_loads": [{"node": "2", "fx": 90.0}]},
            {"id": "F2", "node_loads": [{"node": "2", "fx": 20.0}]}
        ],
        "load_cases": [{
            "id": "PC",
            "nonlinear": {
                "save_stages": "each",
                "stages": [
                    {"name": "S1", "add": [{"group": "All"}], "loads": [{"pattern": "F1", "on": "all"}]},
                    {"name": "S2", "loads": [{"pattern": "F2", "on": "all"}]}
                ]
            }
        }]
    });
    let r_pc = osab_solver::analyze(&Model::from_json(&v_past_c.to_string()).unwrap()).unwrap();
    let pc_notes: Vec<_> = r_pc.notes.iter().filter(|n| n.contains("past C")).collect();
    assert_eq!(
        pc_notes.len(),
        1,
        "expected exactly one PAST_C note across two past-C stages, got {:?}",
        r_pc.notes
    );

    // (c) Dropped-loads notes across two change stages are gathered into one note per case.
    let v_drop = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "M", "E": 24e6, "nu": 0.25, "weight": 25.0}],
        "sections": [
            {"id": "S1", "A": 0.16, "I22": 2e-3, "I33": 2e-3, "J": 3e-3},
            {"id": "S2", "A": 0.32, "I22": 4e-3, "I33": 4e-3, "J": 6e-3}
        ],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 0.0, "y": 0.0, "z": 3.0},
            {"id": "3", "x": 0.0, "y": 0.0, "z": 6.0}
        ],
        "supports": [{"node": "1", "fix": "fixed"}],
        "frames": [
            {"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "M", "section": "S1"},
            {"id": "C2", "type": "frame", "nodes": ["2", "3"], "material": "M", "section": "S1"}
        ],
        "groups": [
            {"id": "G1", "frames": ["C1"]},
            {"id": "G2", "frames": ["C2"]}
        ],
        "load_patterns": [{"id": "SW", "self_weight": 1.0}],
        "load_cases": [{
            "id": "BUILD",
            "nonlinear": {
                "stages": [
                    {"name": "S1", "add": [{"group": "All"}], "loads": [{"pattern": "SW", "on": "all"}]},
                    {"name": "S2", "change": [{"group": "G1", "section": "S2", "loads": "drop"}]},
                    {"name": "S3", "change": [{"group": "G2", "section": "S2", "loads": "drop"}]}
                ]
            }
        }]
    });
    let r_drop = osab_solver::analyze(&Model::from_json(&v_drop.to_string()).unwrap()).unwrap();
    let drop_notes: Vec<_> = r_drop
        .notes
        .iter()
        .filter(|n| n.contains("drops the loads"))
        .collect();
    assert_eq!(
        drop_notes,
        vec!["Staged case BUILD: drops the loads on 2 changed elements across 2 stages (S2 (1), S3 (1))"],
        "unexpected drop notes: {:?}",
        r_drop.notes
    );
}

/// A stage changes the section of a beam and a column under load: along every member the displacements shown go
/// on from those before, and their ends are those of its joints, in every stage, with a release and with P-Delta.
#[test]
fn a_member_with_a_new_section_stays_at_its_joints() {
    for geometry in ["none", "p-delta"] {
        for releases in [json!({}), json!({"j": ["M3"]})] {
            let model = Model::from_json(
                &json!({
                    "version": 5,
                    "materials": [{"id": "C", "E": 30e6, "nu": 0.2}],
                    "sections": [
                        {"id": "THIN", "A": 0.09, "I22": 6.75e-4, "I33": 6.75e-4, "J": 1e-3},
                        {"id": "THICK", "A": 0.16, "I22": 2.1e-3, "I33": 2.1e-3, "J": 3e-3}
                    ],
                    "nodes": [{"id": "1"}, {"id": "2", "z": 3.0}, {"id": "3", "x": 6.0, "z": 3.0}, {"id": "4", "x": 6.0}],
                    "frames": [
                        {"id": "C1", "type": "frame", "nodes": ["1", "2"], "material": "C", "section": "THIN"},
                        {"id": "B", "type": "frame", "nodes": ["2", "3"], "material": "C", "section": "THIN", "releases": releases},
                        {"id": "C2", "type": "frame", "nodes": ["4", "3"], "material": "C", "section": "THIN"}
                    ],
                    "groups": [{"id": "NEW", "frames": ["B", "C1"]}],
                    "supports": [{"node": "1", "fix": "fixed"}, {"node": "4", "fix": "fixed"}],
                    "load_patterns": [{"id": "W",
                        "node_loads": [{"node": "2", "fx": 50.0, "fy": 20.0, "fz": -300.0}],
                        "frame_loads": [{"type": "uniform", "frame": "B", "dir": "Z", "w": -20.0}]}],
                    "load_cases": [{"id": "BUILD", "nonlinear": {"geometry": geometry, "save_stages": "each", "stages": [
                        {"add": [{"group": "All"}], "loads": [{"pattern": "W", "on": "all"}]},
                        {"change": [{"group": "NEW", "section": "THICK"}]},
                        {"loads": [{"pattern": "W", "on": "all", "scale": 0.5}]}
                    ]}}]
                })
                .to_string(),
            )
            .unwrap();
            let results = analyze(&model).unwrap();
            let stages: Vec<_> = results
                .cases
                .iter()
                .filter(|c| matches!(c.step, Some(Step::Number(_))))
                .collect();
            assert_eq!(stages.len(), 3);
            for c in &stages {
                for f in &c.frames {
                    let ends = [f.stations.first().unwrap(), f.stations.last().unwrap()];
                    for (s, node) in ends.iter().zip(&f.nodes) {
                        let d = &c
                            .displacements
                            .iter()
                            .find(|d| d.node == *node)
                            .unwrap()
                            .values;
                        for (shown, joint) in [(s.ux, d.ux), (s.uy, d.uy), (s.uz, d.uz)] {
                            assert!(
                                (shown - joint).abs() < 1e-12,
                                "{geometry} {releases} stage {:?} {}: {shown} at joint {node} {joint}",
                                c.stage.as_ref().map(|s| s.number),
                                f.element
                            );
                        }
                    }
                }
            }
        }
    }
}
