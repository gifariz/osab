//! F5: CD/-CD hinge point import, round-trip export, and nonlinear cantilever pushover test.

use osab_convert::{export, import, ExportOptions, Format, ImportOptions};
use osab_solver::Model;
use serde_json::json;

const B1_E2K: &str = r#"$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "23.3.2"
$ CONTROLS
  UNITS  "N"  "MM"  "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1"  HEIGHT 3000
  STORY "Base"  ELEV 0
$ GRIDS
  GRIDSYSTEM "G1"  TYPE "CARTESIAN"  BUBBLESIZE 1250
  GRID "G1"  LABEL "A"  DIR "X"  COORD 0 VISIBLE "Yes"  BUBBLELOC "End"
  GRID "G1"  LABEL "1"  DIR "Y"  COORD 0 VISIBLE "Yes"  BUBBLELOC "Start"
$ MATERIAL PROPERTIES
  MATERIAL  "C30"    TYPE "Concrete"    WEIGHTPERVOLUME 2.4e-05
  MATERIAL  "C30"    SYMTYPE "Isotropic"  E 25000  U 0.2
$ FRAME SECTIONS
  FRAMESECTION  "B"  MATERIAL "C30"  SHAPE "Concrete Rectangular"  D 500 B 300
$ FRAME HINGE PROPERTIES
  HINGE "B1"  BEHAVIOR "Deformation Controlled"  DOF "M3"  TYPE "Moment-Rotation"  CDPOINTSEXPOSED "Yes"
  HINGE "B1"  "-E"  -0.017 -0.2
  HINGE "B1"  "-D"  -0.009 -0.2
  HINGE "B1"  "-CD"  -0.00705 -1.1
  HINGE "B1"  "-C"  -0.00697 -1.1
  HINGE "B1"  "-B"  0 -1
  HINGE "B1"  "B"  0 1
  HINGE "B1"  "C"  0.00697 1.1
  HINGE "B1"  "CD"  0.00705 1.1
  HINGE "B1"  "D"  0.009 0.2
  HINGE "B1"  "E"  0.017 0.2
  HINGE "B1"  MOMENTSFP 412700000 ROTATIONSFP 1 MOMENTSFN 412700000 ROTATIONSFN 1
  HINGE "B1"  IO 0.004 LS 0.006 CP 0.007 -IO -0.004 -LS -0.006 -CP -0.007
$ POINT COORDINATES
  POINT "1"  0 0
$ LINE CONNECTIVITIES
  LINE  "C1"  COLUMN  "1"  "1"  1
$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
$ LINE ASSIGNS
  LINEASSIGN  "C1"  "L1"  SECTION "B"
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN "C1"  "L1"  HINGEDISTRTYPE "User Defined"
  HINGEASSIGN "C1"  "L1"  HINGEPROP "B1"  LOCATIONTYPE "RelDist"  RDISTANCE 0.02  LENGTHOWTYPE "None"
$ END OF MODEL FILE
"#;

#[test]
fn b1_imports_five_points_and_round_trips() {
    let imported = import(B1_E2K, &ImportOptions::default()).expect("import B1");
    assert!(
        imported.report.unknown.is_empty(),
        "unknown: {}",
        imported.report.text()
    );
    assert!(
        !imported
            .report
            .not_converted
            .iter()
            .any(|d| d.rule == "hinge-prop.cd-point"),
        "kept CD point must not emit hinge-prop.cd-point: {}",
        imported.report.text()
    );

    let b1 = imported
        .model
        .hinge_properties
        .iter()
        .find(|p| p.id.0 == "B1")
        .expect("B1 hinge property");
    assert_eq!(b1.points.len(), 5, "positive side must have 5 points");
    assert!(
        b1.negative.is_none(),
        "symmetric 5-point negative side collapses to None"
    );

    // Source units N, mm convert to kN, m: MOMENTSFP 412700000 N*mm = 412.7 kN*m.
    let expected = [
        [0.0, 412.7],
        [0.00697, 453.97],
        [0.00705, 453.97],
        [0.009, 82.54],
        [0.017, 82.54],
    ];
    for (got, want) in b1.points.iter().zip(expected.iter()) {
        assert!(
            (got[0] - want[0]).abs() < 1e-12 && (got[1] - want[1]).abs() < 1e-9,
            "got {got:?}, want {want:?}"
        );
    }

    // Export -> must write CDPOINTSEXPOSED "Yes", "CD", and "-CD" with no not_written.
    let exported =
        export(&imported.model, Format::Etabs, &ExportOptions::default()).expect("export B1");
    assert!(
        exported.report.not_written.is_empty(),
        "B1 export not_written: {:?}",
        exported.report.not_written
    );
    assert!(
        exported.text.contains("CDPOINTSEXPOSED  \"Yes\""),
        "exported text missing CDPOINTSEXPOSED Yes:\n{}",
        exported.text
    );
    assert!(
        exported.text.contains("\"CD\"") && exported.text.contains("\"-CD\""),
        "exported text missing CD/-CD records:\n{}",
        exported.text
    );

    // Re-import -> equal hinge property.
    let reimported = import(&exported.text, &ImportOptions::default()).expect("reimport B1");
    let b1_again = reimported
        .model
        .hinge_properties
        .iter()
        .find(|p| p.id.0 == "B1")
        .expect("reimported B1");
    assert_eq!(b1_again.points.len(), 5);
    assert_eq!(b1_again.negative, b1.negative);
    for (a, b) in b1.points.iter().zip(b1_again.points.iter()) {
        assert!(
            (a[0] - b[0]).abs() < 1e-12 && (a[1] - b[1]).abs() < 1e-9,
            "round-trip mismatch: {a:?} vs {b:?}"
        );
    }
}

#[test]
fn four_point_hinge_exports_without_cd_flag_or_record() {
    let json = r#"{
        "version": 5,
        "units": { "force": "kN", "length": "m" },
        "stories": [{ "id": "Base", "z": 0 }, { "id": "L1", "z": 3 }],
        "materials": [{ "id": "C30", "type": "concrete", "E": 25000000, "nu": 0.2, "weight": 24 }],
        "sections": [{ "id": "C", "A": 0.25, "I22": 0.0052, "I33": 0.0052, "J": 0.0088 }],
        "nodes": [
            { "id": "1", "x": 0, "y": 0, "z": 0 },
            { "id": "2", "x": 0, "y": 0, "z": 3 }
        ],
        "frames": [{ "id": "F1", "type": "frame", "nodes": ["1", "2"], "section": "C", "material": "C30" }],
        "hinge_properties": [{
            "id": "H4",
            "type": "moment-rotation",
            "direction": "M3",
            "points": [[0, 100], [0.01, 110], [0.02, 20], [0.04, 20]],
            "beyond_last": "zero",
            "hysteresis": "kinematic"
        }]
    }"#;
    let m = Model::from_json(json).expect("valid model");
    let exported = export(&m, Format::Etabs, &ExportOptions::default()).expect("export H4");
    assert!(exported.report.not_written.is_empty());
    assert!(
        !exported.text.contains("CDPOINTSEXPOSED"),
        "4-point hinge must not emit CDPOINTSEXPOSED:\n{}",
        exported.text
    );
    assert!(
        !exported.text.contains("\"CD\"") && !exported.text.contains("\"-CD\""),
        "4-point hinge must not emit CD/-CD:\n{}",
        exported.text
    );
}

#[test]
fn five_point_hinge_with_out_of_envelope_cd_reports_not_written() {
    let json = r#"{
        "version": 5,
        "units": { "force": "kN", "length": "m" },
        "stories": [{ "id": "Base", "z": 0 }, { "id": "L1", "z": 3 }],
        "materials": [{ "id": "C30", "type": "concrete", "E": 25000000, "nu": 0.2, "weight": 24 }],
        "sections": [{ "id": "C", "A": 0.25, "I22": 0.0052, "I33": 0.0052, "J": 0.0088 }],
        "nodes": [
            { "id": "1", "x": 0, "y": 0, "z": 0 },
            { "id": "2", "x": 0, "y": 0, "z": 3 }
        ],
        "frames": [{ "id": "F1", "type": "frame", "nodes": ["1", "2"], "section": "C", "material": "C30" }],
        "hinge_properties": [{
            "id": "H5_RISE",
            "type": "moment-rotation",
            "direction": "M3",
            "points": [[0, 100], [0.01, 110], [0.02, 130], [0.03, 20], [0.05, 20]],
            "beyond_last": "zero",
            "hysteresis": "kinematic"
        }]
    }"#;
    let m = Model::from_json(json).expect("valid model");
    let exported = export(&m, Format::Etabs, &ExportOptions::default()).expect("export H5_RISE");
    assert!(
        exported
            .report
            .not_written
            .iter()
            .any(|n| n.what == "hinge_properties[].points (5-point CD force outside C..D)"),
        "expected not_written for CD force above C: {:?}",
        exported.report.not_written
    );
}

#[test]
fn cantilever_with_imported_b1_follows_flat_c_cd_and_falls_at_cd() {
    let imported = import(B1_E2K, &ImportOptions::default()).expect("import B1");
    let b1 = imported
        .model
        .hinge_properties
        .into_iter()
        .find(|p| p.id.0 == "B1")
        .expect("B1 hinge");

    let mut v = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "limit_states": [{"id": "IO"}, {"id": "LS"}, {"id": "CP"}],
        "materials": [{"id": "C30", "E": 25000000.0, "nu": 0.2}],
        "sections": [{
            "id": "B",
            "A": 0.30,
            "I22": 0.005,
            "I33": 0.01,
            "J": 0.005,
            "As2": 0.25,
            "As3": 0.25
        }],
        "nodes": [
            {"id": "1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "2", "x": 0.0, "y": 0.0, "z": 1.0}
        ],
        "supports": [{"node": "1", "fix": "fixed"}],
        "hinge_properties": [serde_json::to_value(&b1).unwrap()],
        "frames": [{
            "id": "C1",
            "type": "frame",
            "nodes": ["1", "2"],
            "material": "C30",
            "section": "B",
            "hinges": [{"property": "B1", "at": 0.0}]
        }],
        "monitors": [
            {"id": "h_m3", "frame": "C1", "hinge": 0, "measure": "force.M3"},
            {"id": "h_r3", "frame": "C1", "hinge": 0, "measure": "deformation.R3"}
        ],
        "load_patterns": [{
            "id": "LAT",
            "node_loads": [{"node": "2", "fx": 1.0}]
        }],
        "load_cases": [{
            "id": "PUSH",
            "loads": [{"pattern": "LAT"}],
            "nonlinear": {
                "control": {"type": "displacement", "joint": "2", "dof": "UX", "target": 0.015},
                "save": {"min_steps": 150, "max_steps": 400}
            }
        }]
    });
    // Ensure clean model construction and solve.
    let model = Model::from_json(&v.take().to_string()).expect("valid cantilever model");
    let res = osab_engine::run(&model).expect("solver must accept flat C-CD segment");
    let cs = &res.case_steps[0];

    let m_c = 453.97_f64;
    let r_c = 0.00697_f64;
    let r_cd = 0.00705_f64;
    let r_d = 0.009_f64;
    let m_d = 82.54_f64;

    // Collect (r3, m3) points along the pushover.
    let pts: Vec<(f64, f64)> = cs.history.iter().map(|row| (row[1], row[0])).collect();
    assert!(
        pts.iter().any(|&(r, _)| r > r_d),
        "pushover did not pass D ({r_d}); max r3 = {:?}",
        pts.iter().map(|p| p.0).fold(0.0_f64, f64::max)
    );

    // 1. Check points on the C-CD plateau (between C and CD): bending hinges apply
    // k_flat = 1e-4 * E * I / L (= 25 kN*m/rad here) to zero-slope backbone segments.
    let k_flat = 1e-4 * 25_000_000.0 * 0.01 / 1.0;
    let m_cd = m_c + k_flat * (r_cd - r_c);
    let plateau: Vec<(f64, f64)> = pts
        .iter()
        .copied()
        .filter(|&(r, _)| r >= r_c - 1e-9 && r <= r_cd + 1e-9)
        .collect();
    assert!(
        !plateau.is_empty(),
        "expected saved/event steps on C-CD plateau [{r_c}, {r_cd}]"
    );
    for (r, m) in &plateau {
        let want = m_c + k_flat * (r - r_c).max(0.0);
        assert!(
            (m - want).abs() < 1e-6,
            "at r={r:.6} between C and CD, expected M={want:.6}, got {m:.6}"
        );
    }

    // 2. Check points on the falling CD-D branch: moment follows the line from (r_cd, m_cd) to (r_d, m_d),
    // NOT from (r_c, m_c) to (r_d, m_d).
    let slope_cd_d = (m_d - m_cd) / (r_d - r_cd);
    let falling: Vec<(f64, f64)> = pts
        .iter()
        .copied()
        .filter(|&(r, _)| r > r_cd + 1e-5 && r < r_d - 1e-5)
        .collect();
    assert!(
        !falling.is_empty(),
        "expected saved steps on falling CD-D branch"
    );
    for (r, m) in &falling {
        let want = m_cd + slope_cd_d * (r - r_cd);
        assert!(
            (m - want).abs() < 1e-2,
            "at r={r:.6} on CD-D branch, expected M={want:.4} (falling from CD), got {m:.4}"
        );
    }
}
