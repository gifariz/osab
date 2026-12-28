//! Converter warnings at the top of the report for nonlinear models.

use osab_convert::{import, ImportOptions};

fn base_header() -> &'static str {
    r#"$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "23.3.2"
$ CONTROLS
  UNITS  "KN"  "M"  "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1"  HEIGHT 3
  STORY "Base"  ELEV 0
$ GRIDS
  GRIDSYSTEM "G1"  TYPE "CARTESIAN"  BUBBLESIZE 1.25
  GRID "G1"  LABEL "A"  DIR "X"  COORD 0 VISIBLE "Yes"  BUBBLELOC "End"
  GRID "G1"  LABEL "1"  DIR "Y"  COORD 0 VISIBLE "Yes"  BUBBLELOC "Start"
$ MATERIAL PROPERTIES
  MATERIAL  "C30"    TYPE "Concrete"    WEIGHTPERVOLUME 24
  MATERIAL  "C30"    SYMTYPE "Isotropic"  E 25000000  U 0.2
$ FRAME SECTIONS
  FRAMESECTION  "C"  MATERIAL "C30"  SHAPE "Concrete Rectangular"  D 0.5 B 0.5
"#
}

#[test]
fn nonlinear_model_promotes_two_warnings_first_while_linear_model_gets_none() {
    // Same two warning items: HINGEDAMPINGOPTION "KT" and EXCLUDEHINGES "Yes".
    let shared_options = r#"$ POINT COORDINATES
  POINT "1"  0 0
$ LINE CONNECTIVITIES
  LINE  "C1"  COLUMN  "1"  "1"  1
$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
$ LINE ASSIGNS
  LINEASSIGN  "C1"  "L1"  SECTION "C"
$ ANALYSIS OPTIONS
  MODELHINGESINLINKS "Yes"  HINGEDAMPINGOPTION "KT"
$ ANALYSIS MODEL INFORMATION
  ANALYSISMODELINFO  "Default"    STRUCTUREOPTION "All"    EXCLUDEHINGES "Yes"    ISACTIVEANALYSISMODEL "Yes"
"#;

    // 1. Linear model with those two rules -> zero warnings, rows stay in not_converted.
    let linear_e2k = format!("{}{}$ END OF MODEL FILE\n", base_header(), shared_options);
    let lin = import(&linear_e2k, &ImportOptions::default()).expect("linear import");
    assert!(
        lin.report.warnings.is_empty(),
        "linear model must have no warnings"
    );
    let lin_json = serde_json::to_string(&lin.report).unwrap();
    assert!(
        !lin_json.contains("\"warnings\""),
        "linear report JSON must omit warnings"
    );
    assert!(
        !lin.report.text().contains("WARNINGS"),
        "linear report text must not print WARNINGS"
    );
    let lin_rules: Vec<&str> = lin
        .report
        .not_converted
        .iter()
        .map(|d| d.rule.as_str())
        .collect();
    assert_eq!(
        lin_rules,
        vec!["options.hinges.damping", "analysis-model.exclude-hinges"]
    );

    // 2. Nonlinear model (adds a frame hinge) with the exact same two rules -> both warnings first.
    let nonlinear_e2k = format!(
        r#"{}$ FRAME HINGE PROPERTIES
  HINGE "H1"  BEHAVIOR "Deformation Controlled"  DOF "M3"  TYPE "Moment-Rotation"  HYSTYPE "Kinematic"
  HINGE "H1"  "-E"  -0.02 -20
  HINGE "H1"  "-D"  -0.015 -20
  HINGE "H1"  "-C"  -0.01 -110
  HINGE "H1"  "-B"  0 -100
  HINGE "H1"  "B"  0 100
  HINGE "H1"  "C"  0.01 110
  HINGE "H1"  "D"  0.015 20
  HINGE "H1"  "E"  0.02 20
  HINGE "H1"  MOMENTSFP 1 ROTATIONSFP 1 MOMENTSFN 1 ROTATIONSFN 1
{}$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN "C1"  "L1"  HINGEDISTRTYPE "User Defined"
  HINGEASSIGN "C1"  "L1"  HINGEPROP "H1"  LOCATIONTYPE "RelDist"  RDISTANCE 0.05  LENGTHOWTYPE "None"
$ END OF MODEL FILE
"#,
        base_header(),
        shared_options
    );
    let nl = import(&nonlinear_e2k, &ImportOptions::default()).expect("nonlinear import");
    let warn_rules: Vec<&str> = nl.report.warnings.iter().map(|w| w.rule.as_str()).collect();
    assert_eq!(
        warn_rules,
        vec!["options.hinges.damping", "analysis-model.exclude-hinges"]
    );
    // Underlying not_converted rows remain intact.
    let nl_nc: Vec<&str> = nl
        .report
        .not_converted
        .iter()
        .map(|d| d.rule.as_str())
        .collect();
    assert_eq!(nl_nc, warn_rules);

    // `warnings` must be the first key in report JSON.
    let nl_json = serde_json::to_string(&nl.report).unwrap();
    assert!(
        nl_json.starts_with("{\"warnings\":["),
        "warnings must be first in report JSON: {nl_json}"
    );
    // `WARNINGS (2):` must be printed before `NOT CONVERTED` in report.text().
    let txt = nl.report.text();
    let w_pos = txt.find("WARNINGS (2):").expect("WARNINGS header");
    let nc_pos = txt
        .find("NOT CONVERTED (2):")
        .expect("NOT CONVERTED header");
    assert!(
        w_pos < nc_pos,
        "WARNINGS must precede NOT CONVERTED:\n{txt}"
    );
}

#[test]
fn unused_nonlinear_material_curve_warns_only_on_nonlinear_model() {
    let header_with_curve = r#"$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "23.3.2"
$ CONTROLS
  UNITS  "KN"  "M"  "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1"  HEIGHT 3
  STORY "Base"  ELEV 0
$ GRIDS
  GRIDSYSTEM "G1"  TYPE "CARTESIAN"  BUBBLESIZE 1.25
  GRID "G1"  LABEL "A"  DIR "X"  COORD 0 VISIBLE "Yes"  BUBBLELOC "End"
  GRID "G1"  LABEL "1"  DIR "Y"  COORD 0 VISIBLE "Yes"  BUBBLELOC "Start"
$ MATERIAL PROPERTIES
  MATERIAL  "C30"    TYPE "Concrete"    WEIGHTPERVOLUME 24
  MATERIAL  "C30"    SYMTYPE "Isotropic"  E 25000000  U 0.2
  MATERIAL  "C30"    HYSTYPE "Concrete"  SSTYPE "Mander"  STRAINATFC 0.002  STRAINATULTIMATE 0.005  FINALSLOPE -0.1
$ FRAME SECTIONS
  FRAMESECTION  "C"  MATERIAL "C30"  SHAPE "Concrete Rectangular"  D 0.5 B 0.5
"#;
    let body = r#"$ POINT COORDINATES
  POINT "1"  0 0
$ LINE CONNECTIVITIES
  LINE  "C1"  COLUMN  "1"  "1"  1
$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
$ LINE ASSIGNS
  LINEASSIGN  "C1"  "L1"  SECTION "C"
"#;
    // Linear model: material.nonlinear stays ignored with no warning.
    let lin_e2k = format!("{}{}$ END OF MODEL FILE\n", header_with_curve, body);
    let lin = import(&lin_e2k, &ImportOptions::default()).expect("linear import");
    assert!(lin.report.warnings.is_empty());
    assert!(
        lin.report
            .ignored
            .iter()
            .any(|i| i.rule == "material.nonlinear"),
        "expected material.nonlinear in ignored:\n{}",
        lin.report.text()
    );

    // Nonlinear model (has a frame hinge, no converted fiber wall): material.nonlinear warns!
    let nl_e2k = format!(
        r#"{}$ FRAME HINGE PROPERTIES
  HINGE "H1"  BEHAVIOR "Deformation Controlled"  DOF "M3"  TYPE "Moment-Rotation"  HYSTYPE "Kinematic"
  HINGE "H1"  "-E"  -0.02 -20
  HINGE "H1"  "-D"  -0.015 -20
  HINGE "H1"  "-C"  -0.01 -110
  HINGE "H1"  "-B"  0 -100
  HINGE "H1"  "B"  0 100
  HINGE "H1"  "C"  0.01 110
  HINGE "H1"  "D"  0.015 20
  HINGE "H1"  "E"  0.02 20
  HINGE "H1"  MOMENTSFP 1 ROTATIONSFP 1 MOMENTSFN 1 ROTATIONSFN 1
{}$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN "C1"  "L1"  HINGEDISTRTYPE "User Defined"
  HINGEASSIGN "C1"  "L1"  HINGEPROP "H1"  LOCATIONTYPE "RelDist"  RDISTANCE 0.05  LENGTHOWTYPE "None"
$ END OF MODEL FILE
"#,
        header_with_curve, body
    );
    let nl = import(&nl_e2k, &ImportOptions::default()).expect("nonlinear import");
    assert!(
        nl.report
            .warnings
            .iter()
            .any(|w| w.rule == "material.nonlinear"),
        "expected material.nonlinear warning on nonlinear model: {:?}",
        nl.report.warnings
    );
    // Still present in ignored as well.
    assert!(nl
        .report
        .ignored
        .iter()
        .any(|i| i.rule == "material.nonlinear"));
}

#[test]
fn pivot_eta_and_link_warning_rules_promote_on_nonlinear_model() {
    let e2k = format!(
        r#"{}$ MATERIAL PROPERTIES
  MATERIAL  "M_ETA"  TYPE "Concrete"  WEIGHTPERVOLUME 24
  MATERIAL  "M_ETA"  SYMTYPE "Isotropic"  E 25000000  U 0.2
  MATERIAL  "M_ETA"  HYSTYPE "Pivot"  SSTYPE "Mander"  STRAINATFC 0.002  STRAINATULTIMATE 0.005  FINALSLOPE -0.1  ALPHA1 10  ALPHA2 10  BETA1 0.7  BETA2 0.7  ETA 0.5
  MATERIAL  "S500"   TYPE "Rebar"  WEIGHTPERVOLUME 77
  MATERIAL  "S500"   SYMTYPE "Isotropic"  E 200000000  U 0.3  FY 500000  FU 600000
  MATERIAL  "S500"   HYSTYPE "Kinematic"  SSTYPE "Simple"  STRAINATHARDENING 0.01  STRAINATMAXSTRESS 0.09  STRAINATRUPTURE 0.12  FINALSLOPE -0.1
$ WALL PROPERTIES
  SHELLPROP  "W1"  PROPTYPE "Wall"  MATERIAL "M_ETA"  MODELINGTYPE "ShellThin"  WALLTHICKNESS 0.25
$ LINK PROPERTIES
  LINKPROP  "L_OTHER"  TYPE "DAMPER - EXPONENTIAL"
  LINKPROP  "L_OTHER"  DOF "U1"  KE 1000
  LINKPROP  "L_ETA"  TYPE "MULTILINEAR PLASTIC"
  LINKPROP  "L_ETA"  DOF "U1"  KE 1000  NONLIN "Yes"  HYSTYPE "Pivot"  ALPHA1 10  ALPHA2 10  BETA1 0.7  BETA2 0.7  ETA 0.5
  LINKPROPFORCEDISPL  "L_ETA"  DISPL -0.1  FORCE -100
  LINKPROPFORCEDISPL  "L_ETA"  DISPL 0  FORCE 0
  LINKPROPFORCEDISPL  "L_ETA"  DISPL 0.1  FORCE 100
  LINKPROP  "L_BADCURVE"  TYPE "MULTILINEAR PLASTIC"
  LINKPROP  "L_BADCURVE"  DOF "U1"  KE 1000  NONLIN "Yes"  HYSTYPE "Kinematic"
  LINKPROPFORCEDISPL  "L_BADCURVE"  DISPL 0.1  FORCE 100
$ FRAME HINGE PROPERTIES
  HINGE "H_OK"  BEHAVIOR "Deformation Controlled"  DOF "M3"  TYPE "Moment-Rotation"  HYSTYPE "Kinematic"
  HINGE "H_OK"  "-C"  -0.01 -110
  HINGE "H_OK"  "-B"  0 -100
  HINGE "H_OK"  "B"  0 100
  HINGE "H_OK"  "C"  0.01 110
  HINGE "H_OK"  MOMENTSFP 1 ROTATIONSFP 1 MOMENTSFN 1 ROTATIONSFN 1
  HINGE "H_ETA"  BEHAVIOR "Deformation Controlled"  DOF "M3"  TYPE "Moment-Rotation"  HYSTYPE "Pivot"  ALPHA1 10  ALPHA2 10  BETA1 0.7  BETA2 0.7  ETA 0.5
  HINGE "H_ETA"  "-C"  -0.01 -110
  HINGE "H_ETA"  "-B"  0 -100
  HINGE "H_ETA"  "B"  0 100
  HINGE "H_ETA"  "C"  0.01 110
  HINGE "H_ETA"  MOMENTSFP 1 ROTATIONSFP 1 MOMENTSFN 1 ROTATIONSFN 1
$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  3 0
$ LINE CONNECTIVITIES
  LINE  "C1"  COLUMN  "1"  "1"  1
$ AREA CONNECTIVITIES
  AREA  "W1"  PANEL  4  "1" "2" "2" "1"  0 0 1 1
$ LINK CONNECTIVITIES
  LINK  "LK1"  POINT1 "Base"  "1"  POINT2 "Base"  "2"
  LINK  "LK2"  POINT1 "L1"  "1"  POINT2 "L1"  "2"
  LINK  "LK3"  POINT1 "Base"  "1"  POINT2 "L1"  "2"
$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
$ LINE ASSIGNS
  LINEASSIGN  "C1"  "L1"  SECTION "C"
$ AREA ASSIGNS
  AREAASSIGN  "W1"  "L1"  SECTION "W1"
  AREAWALLHINGEREINF  "W1"  "L1"  WALLHINGEREINFTYPE "UNIFORMREBARPERCENT"  VERTREBARRATIO 0.005  REBARMATFLEXURE "S500"
$ AREA HINGE ASSIGNMENTS
  HINGEAREAASSIGN  "W1"  "L1"  WALLPM3OPTION "Fiber"
$ LINK ASSIGNS
  LINKASSIGN  "LK1"  PROPERTY "L_OTHER"
  LINKASSIGN  "LK2"  PROPERTY "L_ETA"
  LINKASSIGN  "LK3"  PROPERTY "L_BADCURVE"
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN "C1"  "L1"  HINGEDISTRTYPE "User Defined"
  HINGEASSIGN "C1"  "L1"  HINGEPROP "H_OK"  LOCATIONTYPE "RelDist"  RDISTANCE 0.05  LENGTHOWTYPE "None"
  HINGEASSIGN "C1"  "L1"  HINGEPROP "H_ETA"  LOCATIONTYPE "RelDist"  RDISTANCE 0.95  LENGTHOWTYPE "None"
$ END OF MODEL FILE
"#,
        base_header()
    );
    let imported = import(&e2k, &ImportOptions::default()).expect("import");
    let warns: Vec<&str> = imported
        .report
        .warnings
        .iter()
        .map(|w| w.rule.as_str())
        .collect();
    for want in [
        "hinge-prop.pivot.eta",
        "material.nonlinear.pivot.eta",
        "link-prop.pivot.eta",
        "link-prop.plastic.curve",
        "link-prop.type.other",
    ] {
        assert!(
            warns.contains(&want),
            "missing warning {want} in {warns:?}\n{}",
            imported.report.text()
        );
    }
}
