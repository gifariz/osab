//! Isotropic hysteresis on frame hinges and multilinear plastic links, and
//! `negative_limit` on bending frame hinges via `$ FRAME HINGE OVERWRITES`.

use osab_convert::{export, import, ExportOptions, Format, ImportOptions};
use osab_solver::model::hinges::NegativeLimit;
use osab_solver::model::{Hysteresis, LawKind};

fn parse_e2k(text: &str) -> osab_convert::Imported {
    import(text, &ImportOptions::default()).expect("import")
}

const BASE_HEADER: &str = r#"$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "23.3.1"
$ CONTROLS
  UNITS  "KN"  "M"  "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1"  HEIGHT 3
  STORY "Base"  ELEV 0
$ GRIDS
  GRIDSYSTEM "G1"  TYPE "CARTESIAN"  BUBBLESIZE 1.25
  GRID "G1"  LABEL "A"  DIR "X"  COORD 0 VISIBLE "Yes"  BUBBLELOC "End"
  GRID "G1"  LABEL "B"  DIR "X"  COORD 4 VISIBLE "Yes"  BUBBLELOC "End"
  GRID "G1"  LABEL "1"  DIR "Y"  COORD 0 VISIBLE "Yes"  BUBBLELOC "Start"
$ MATERIAL PROPERTIES
  MATERIAL  "C30"    TYPE "Concrete"    WEIGHTPERVOLUME 24
  MATERIAL  "C30"    SYMTYPE "Isotropic"  E 25000000  U 0.2
$ FRAME SECTIONS
  FRAMESECTION  "C"  MATERIAL "C30"  SHAPE "Concrete Rectangular"  D 0.5 B 0.5
"#;

#[test]
fn f4_isotropic_frame_hinges_and_plastic_links_import_and_roundtrip() {
    let e2k = format!(
        r#"{BASE_HEADER}$ LINK PROPERTIES
  LINKPROP  "L_ISO"  TYPE "MULTILINEAR PLASTIC"
  LINKPROP  "L_ISO"  DOF "U1"  KE 1000  NONLIN "Yes"  HYSTYPE "Isotropic"
  LINKPROPFORCEDISPL  "L_ISO"  DISPL -0.02  FORCE -100
  LINKPROPFORCEDISPL  "L_ISO"  DISPL 0  FORCE 0
  LINKPROPFORCEDISPL  "L_ISO"  DISPL 0.02  FORCE 100
$ FRAME HINGE PROPERTIES
  HINGE "H_ISO_EXP"  BEHAVIOR "Deformation Controlled"  DOF "M3"  TYPE "Moment-Rotation"  BEYONDPOINTE "Zero"  HYSTYPE "Isotropic"
  HINGE "H_ISO_EXP"  "-C"  -0.02 -30
  HINGE "H_ISO_EXP"  "-B"  0 -20
  HINGE "H_ISO_EXP"  "B"  0 20
  HINGE "H_ISO_EXP"  "C"  0.02 30
  HINGE "H_ISO_EXP"  MOMENTSFP 1 ROTATIONSFP 1 MOMENTSFN 1 ROTATIONSFN 1
  HINGE "H_ISO_OMIT"  BEHAVIOR "Deformation Controlled"  DOF "M2"  TYPE "Moment-Rotation"  BEYONDPOINTE "Zero"
  HINGE "H_ISO_OMIT"  "-C"  -0.02 -30
  HINGE "H_ISO_OMIT"  "-B"  0 -20
  HINGE "H_ISO_OMIT"  "B"  0 20
  HINGE "H_ISO_OMIT"  "C"  0.02 30
  HINGE "H_ISO_OMIT"  MOMENTSFP 1 ROTATIONSFP 1 MOMENTSFN 1 ROTATIONSFN 1
  HINGE "H_AXIAL"  BEHAVIOR "Deformation Controlled"  DOF "P"  TYPE "Force-Deformation"  BEYONDPOINTE "Zero"  HYSTYPE "Isotropic"
  HINGE "H_AXIAL"  "-C"  -0.05 -50
  HINGE "H_AXIAL"  "-B"  0 -40
  HINGE "H_AXIAL"  "B"  0 40
  HINGE "H_AXIAL"  "C"  0.05 50
  HINGE "H_AXIAL"  FORCESFP 1 DISPLSFP 1 FORCESFN 1 DISPLSFN 1
$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  4 0
$ LINE CONNECTIVITIES
  LINE  "C1"  COLUMN  "1"  "1"  1
  LINE  "C2"  COLUMN  "2"  "2"  1
$ LINK CONNECTIVITIES
  LINK  "LK1"  POINT1  "L1"  "1"  POINT2  "L1"  "2"
$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "2"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
$ LINE ASSIGNS
  LINEASSIGN  "C1"  "L1"  SECTION "C"
  LINEASSIGN  "C2"  "L1"  SECTION "C"
$ LINK ASSIGNS
  LINKASSIGN  "LK1"  PROPERTY "L_ISO"
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN "C1"  "L1"  HINGEDISTRTYPE "User Defined"
  HINGEASSIGN "C1"  "L1"  HINGEPROP "H_ISO_EXP"  LOCATIONTYPE "RelDist"  RDISTANCE 0.05  LENGTHOWTYPE "None"
  HINGEASSIGN "C1"  "L1"  HINGEPROP "H_AXIAL"  LOCATIONTYPE "RelDist"  RDISTANCE 0.5  LENGTHOWTYPE "None"
  HINGEASSIGN "C2"  "L1"  HINGEDISTRTYPE "User Defined"
  HINGEASSIGN "C2"  "L1"  HINGEPROP "H_ISO_OMIT"  LOCATIONTYPE "RelDist"  RDISTANCE 0.05  LENGTHOWTYPE "None"
$ END OF MODEL FILE
"#
    );
    let imp = parse_e2k(&e2k);
    assert!(imp.report.unknown.is_empty(), "{}", imp.report.text());
    assert!(
        imp.report.not_converted.is_empty(),
        "no drops expected: {}",
        imp.report.text()
    );

    let lp = imp
        .model
        .link_properties
        .iter()
        .find(|p| p.id.0 == "L_ISO")
        .expect("L_ISO link property");
    let law = lp.nonlinear.get("U1").expect("U1 plastic law");
    assert_eq!(law.law, LawKind::Plastic);
    assert_eq!(law.hysteresis, Some(Hysteresis::Isotropic));

    let h_exp = imp
        .model
        .hinge_properties
        .iter()
        .find(|p| p.id.0 == "H_ISO_EXP")
        .expect("H_ISO_EXP");
    assert_eq!(h_exp.hysteresis, Hysteresis::Isotropic);
    assert_eq!(
        h_exp.negative_limit,
        Some(NegativeLimit {
            ratio: 0.1,
            relative_length: Some(0.02),
        }),
        "omitted FRAME HINGE OVERWRITES defaults to 0.1 / 0.02 on bending hinges"
    );

    let h_omit = imp
        .model
        .hinge_properties
        .iter()
        .find(|p| p.id.0 == "H_ISO_OMIT")
        .expect("H_ISO_OMIT");
    assert_eq!(h_omit.hysteresis, Hysteresis::Isotropic);
    assert_eq!(
        h_omit.negative_limit,
        Some(NegativeLimit {
            ratio: 0.1,
            relative_length: Some(0.02),
        })
    );

    let h_axial = imp
        .model
        .hinge_properties
        .iter()
        .find(|p| p.id.0 == "H_AXIAL")
        .expect("H_AXIAL");
    assert_eq!(h_axial.hysteresis, Hysteresis::Isotropic);
    assert_eq!(
        h_axial.negative_limit, None,
        "axial hinge must not get negative_limit"
    );

    let exp = export(&imp.model, Format::Etabs, &ExportOptions::default()).expect("export");
    assert!(
        !exp.report
            .not_written
            .iter()
            .any(|nw| nw.what.contains("isotropic") || nw.what.contains("negative_limit")),
        "unexpected not_written: {:?}",
        exp.report.not_written
    );
    let re = parse_e2k(&exp.text);
    assert!(re.report.unknown.is_empty(), "{}", re.report.text());
    assert_eq!(re.model.hinge_properties, imp.model.hinge_properties);
    let re_lp = re
        .model
        .link_properties
        .iter()
        .find(|p| p.id.0 == "L_ISO")
        .expect("re-imported L_ISO");
    assert_eq!(
        re_lp.nonlinear.get("U1").unwrap().hysteresis,
        Some(Hysteresis::Isotropic)
    );
}

#[test]
fn f6_hinge_overwrites_subdivide_no_zero_and_roundtrip() {
    let e2k = format!(
        r#"{BASE_HEADER}$ FRAME HINGE PROPERTIES
  HINGE "H_SUB"  BEHAVIOR "Deformation Controlled"  DOF "M3"  TYPE "Moment-Rotation"  BEYONDPOINTE "Zero"  HYSTYPE "Isotropic"
  HINGE "H_SUB"  "-C"  -0.02 -30
  HINGE "H_SUB"  "-B"  0 -20
  HINGE "H_SUB"  "B"  0 20
  HINGE "H_SUB"  "C"  0.02 30
  HINGE "H_SUB"  MOMENTSFP 1 ROTATIONSFP 1 MOMENTSFN 1 ROTATIONSFN 1
  HINGE "H_NOSUB"  BEHAVIOR "Deformation Controlled"  DOF "M3"  TYPE "Moment-Rotation"  BEYONDPOINTE "Zero"  HYSTYPE "Kinematic"
  HINGE "H_NOSUB"  "-C"  -0.02 -30
  HINGE "H_NOSUB"  "-B"  0 -20
  HINGE "H_NOSUB"  "B"  0 20
  HINGE "H_NOSUB"  "C"  0.02 30
  HINGE "H_NOSUB"  MOMENTSFP 1 ROTATIONSFP 1 MOMENTSFN 1 ROTATIONSFN 1
  HINGE "H_NONE"  BEHAVIOR "Deformation Controlled"  DOF "M3"  TYPE "Moment-Rotation"  BEYONDPOINTE "Zero"  HYSTYPE "Takeda"
  HINGE "H_NONE"  "-C"  -0.02 -30
  HINGE "H_NONE"  "-B"  0 -20
  HINGE "H_NONE"  "B"  0 20
  HINGE "H_NONE"  "C"  0.02 30
  HINGE "H_NONE"  MOMENTSFP 1 ROTATIONSFP 1 MOMENTSFN 1 ROTATIONSFN 1
$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  4 0
  POINT "3"  8 0
$ LINE CONNECTIVITIES
  LINE  "C1"  COLUMN  "1"  "1"  1
  LINE  "C2"  COLUMN  "2"  "2"  1
  LINE  "C3"  COLUMN  "3"  "3"  1
$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "2"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "3"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
$ LINE ASSIGNS
  LINEASSIGN  "C1"  "L1"  SECTION "C"
  LINEASSIGN  "C2"  "L1"  SECTION "C"
  LINEASSIGN  "C3"  "L1"  SECTION "C"
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN "C1"  "L1"  HINGEDISTRTYPE "User Defined"
  HINGEASSIGN "C1"  "L1"  HINGEPROP "H_SUB"  LOCATIONTYPE "RelDist"  RDISTANCE 0.05  LENGTHOWTYPE "None"
  HINGEASSIGN "C2"  "L1"  HINGEDISTRTYPE "User Defined"
  HINGEASSIGN "C2"  "L1"  HINGEPROP "H_NOSUB"  LOCATIONTYPE "RelDist"  RDISTANCE 0.05  LENGTHOWTYPE "None"
  HINGEASSIGN "C3"  "L1"  HINGEDISTRTYPE "User Defined"
  HINGEASSIGN "C3"  "L1"  HINGEPROP "H_NONE"  LOCATIONTYPE "RelDist"  RDISTANCE 0.05  LENGTHOWTYPE "None"
$ FRAME HINGE OVERWRITES
  HINGEOVERWRITE "C1"  "L1"  AUTOSUBDIVIDE "Yes"  AUTOSUBDIVIDERELLENGTH 0.05  AUTOSUBDIVIDEHINGELENOW "No"  DONOTDROPLOAD "No"  LIMITINGNEGSTIFFRATIO 0.2
  HINGEOVERWRITE "C2"  "L1"  AUTOSUBDIVIDE "No"  AUTOSUBDIVIDERELLENGTH 0.02  AUTOSUBDIVIDEHINGELENOW "No"  DONOTDROPLOAD "No"  LIMITINGNEGSTIFFRATIO 0.15
  HINGEOVERWRITE "C3"  "L1"  AUTOSUBDIVIDE "No"  AUTOSUBDIVIDERELLENGTH 0.02  AUTOSUBDIVIDEHINGELENOW "No"  DONOTDROPLOAD "No"  LIMITINGNEGSTIFFRATIO 0
$ END OF MODEL FILE
"#
    );
    let imp = parse_e2k(&e2k);
    assert!(imp.report.unknown.is_empty(), "{}", imp.report.text());
    assert!(imp.report.not_converted.is_empty(), "{}", imp.report.text());

    let prop = |id: &str| {
        imp.model
            .hinge_properties
            .iter()
            .find(|p| p.id.0 == id)
            .unwrap()
    };
    assert_eq!(
        prop("H_SUB").negative_limit,
        Some(NegativeLimit {
            ratio: 0.2,
            relative_length: Some(0.05),
        })
    );
    assert_eq!(
        prop("H_NOSUB").negative_limit,
        Some(NegativeLimit {
            ratio: 0.15,
            relative_length: None,
        })
    );
    assert_eq!(prop("H_NONE").negative_limit, None);

    let exp = export(&imp.model, Format::Etabs, &ExportOptions::default()).expect("export");
    assert!(exp.text.contains("$ FRAME HINGE OVERWRITES"));
    let re = parse_e2k(&exp.text);
    assert!(re.report.unknown.is_empty(), "{}", re.report.text());
    assert_eq!(re.model.hinge_properties, imp.model.hinge_properties);
}

#[test]
fn f6_conflicting_overwrites_on_shared_property_warns_and_keeps_first() {
    let e2k = format!(
        r#"{BASE_HEADER}$ FRAME HINGE PROPERTIES
  HINGE "H_SHARED"  BEHAVIOR "Deformation Controlled"  DOF "M3"  TYPE "Moment-Rotation"  BEYONDPOINTE "Zero"  HYSTYPE "Isotropic"
  HINGE "H_SHARED"  "-C"  -0.02 -30
  HINGE "H_SHARED"  "-B"  0 -20
  HINGE "H_SHARED"  "B"  0 20
  HINGE "H_SHARED"  "C"  0.02 30
  HINGE "H_SHARED"  MOMENTSFP 1 ROTATIONSFP 1 MOMENTSFN 1 ROTATIONSFN 1
$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  4 0
$ LINE CONNECTIVITIES
  LINE  "C1"  COLUMN  "1"  "1"  1
  LINE  "C2"  COLUMN  "2"  "2"  1
$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "2"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
$ LINE ASSIGNS
  LINEASSIGN  "C1"  "L1"  SECTION "C"
  LINEASSIGN  "C2"  "L1"  SECTION "C"
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN "C1"  "L1"  HINGEDISTRTYPE "User Defined"
  HINGEASSIGN "C1"  "L1"  HINGEPROP "H_SHARED"  LOCATIONTYPE "RelDist"  RDISTANCE 0.05  LENGTHOWTYPE "None"
  HINGEASSIGN "C2"  "L1"  HINGEDISTRTYPE "User Defined"
  HINGEASSIGN "C2"  "L1"  HINGEPROP "H_SHARED"  LOCATIONTYPE "RelDist"  RDISTANCE 0.05  LENGTHOWTYPE "None"
$ FRAME HINGE OVERWRITES
  HINGEOVERWRITE "C1"  "L1"  AUTOSUBDIVIDE "Yes"  AUTOSUBDIVIDERELLENGTH 0.02  AUTOSUBDIVIDEHINGELENOW "No"  DONOTDROPLOAD "No"  LIMITINGNEGSTIFFRATIO 0.1
  HINGEOVERWRITE "C2"  "L1"  AUTOSUBDIVIDE "Yes"  AUTOSUBDIVIDERELLENGTH 0.05  AUTOSUBDIVIDEHINGELENOW "No"  DONOTDROPLOAD "No"  LIMITINGNEGSTIFFRATIO 0.25
$ END OF MODEL FILE
"#
    );
    let imp = parse_e2k(&e2k);
    assert!(imp.report.unknown.is_empty(), "{}", imp.report.text());
    let prop = imp
        .model
        .hinge_properties
        .iter()
        .find(|p| p.id.0 == "H_SHARED")
        .unwrap();
    assert_eq!(
        prop.negative_limit,
        Some(NegativeLimit {
            ratio: 0.1,
            relative_length: Some(0.02),
        }),
        "first frame's overwrite must be kept on conflict"
    );
    assert!(
        imp.report
            .not_converted
            .iter()
            .any(|d| d.rule == "hinge-overwrite.conflict"),
        "conflict must be reported in not_converted: {}",
        imp.report.text()
    );
    assert!(
        imp.report
            .warnings
            .iter()
            .any(|w| w.rule == "hinge-overwrite.conflict"),
        "conflict must promote to warnings on nonlinear models: {:?}",
        imp.report.warnings
    );
}
