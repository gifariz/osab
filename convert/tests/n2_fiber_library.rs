//! The converter in library form — listed `FiberPM3` wall hinge properties,
//! `HINGEAREAASSIGN` `HINGEPROP`, `COORD2` sign flip (`x = -COORD2`), and export of library
//! `fiber-wall` rules/definitions (one `FiberPM3` property per generated entry and width).

use osab_convert::{export, import, ExportOptions, Format, ImportOptions};
use osab_solver::model::{
    AreaHinge, Events, FiberWallLayout, HingeBehaviour, HingeDirection, HingeKind, HingeProperty,
    HingeRule, RuleValue,
};
use osab_solver::{Id, Model};

const TWO_LISTED_PROPS: &str = r#"$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "23.3.1"
$ CONTROLS
  UNITS  "KN"  "M"  "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1"  HEIGHT 3
  STORY "Base"  ELEV 0
$ GRIDS
  GRIDSYSTEM "G1"  TYPE "CARTESIAN"  BUBBLESIZE 1.25
  GRID "G1"  LABEL "A"  DIR "X"  COORD 0 VISIBLE "Yes"  BUBBLELOC "End"
  GRID "G1"  LABEL "B"  DIR "X"  COORD 3 VISIBLE "Yes"  BUBBLELOC "End"
  GRID "G1"  LABEL "C"  DIR "X"  COORD 5 VISIBLE "Yes"  BUBBLELOC "End"
  GRID "G1"  LABEL "1"  DIR "Y"  COORD 0 VISIBLE "Yes"  BUBBLELOC "Start"
$ MATERIAL PROPERTIES
  MATERIAL  "C24"    TYPE "Concrete"    WEIGHTPERVOLUME 24
  MATERIAL  "C24"    SYMTYPE "Isotropic"  E 24000000  U 0.2
  MATERIAL  "C24"    FC 24000
  MATERIAL  "C24"    HYSTYPE "Concrete"  SSTYPE "Mander"  ENERGYDEGFACT 0  STRAINATFC 0.002  STRAINATULTIMATE 0.004  FINALSLOPE -0.1
  MATERIAL  "SD500"  TYPE "Rebar"       WEIGHTPERVOLUME 77
  MATERIAL  "SD500"  SYMTYPE "Isotropic"  E 200000000  U 0.3
  MATERIAL  "SD500"  FY 500000  FU 600000
  MATERIAL  "SD500"  HYSTYPE "Kinematic"  SSTYPE "Simple"  STRAINATHARDENING 0.01  STRAINATULTIMATE 0.09  FINALSLOPE -0.1
$ WALL PROPERTIES
  SHELLPROP  "W250"  PROPTYPE "Wall"  MATERIAL "C24"  MODELINGTYPE "ShellThin"  WALLTHICKNESS 0.25
$ FRAME HINGE PROPERTIES
  HINGE "FW_SYM"  DOF "FiberPM3"  FROMSECTION "No"  HINGERELLENGTH 1
  HINGE "FW_SYM"  FIBERDATA AREA 0.375 COORD2 -0.75 MATERIAL "C24"  SSCURVE "SSC1"
  HINGE "FW_SYM"  FIBERDATA AREA 0.375 COORD2 0.75 MATERIAL "C24"  SSCURVE "SSC1"
  HINGE "FW_SYM"  FIBERDATA AREA 0.001 COORD2 -1.25 MATERIAL "SD500"  SSCURVE "SSC1"
  HINGE "FW_SYM"  FIBERDATA AREA 0.001 COORD2 1.25 MATERIAL "SD500"  SSCURVE "SSC1"
  HINGE "FW_ASYM"  DOF "FiberPM3"  FROMSECTION "No"  HINGERELLENGTH 1
  HINGE "FW_ASYM"  FIBERDATA AREA 0.25 COORD2 -0.5 MATERIAL "C24"  SSCURVE "SSC1"
  HINGE "FW_ASYM"  FIBERDATA AREA 0.25 COORD2 0.5 MATERIAL "C24"  SSCURVE "SSC1"
  HINGE "FW_ASYM"  FIBERDATA AREA 0.002 COORD2 0.8 MATERIAL "SD500"  SSCURVE "SSC1"
$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  3 0
  POINT "3"  5 0
$ AREA CONNECTIVITIES
  AREA "W1"  PANEL  4  "1"  "2"  "2"  "1"  0  0  1  1
  AREA "W2"  PANEL  4  "2"  "3"  "3"  "2"  0  0  1  1
$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "2"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "3"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
$ AREA ASSIGNS
  AREAASSIGN  "W1"  "L1"  SECTION "W250"
  AREAASSIGN  "W2"  "L1"  SECTION "W250"
$ AREA HINGE ASSIGNMENTS
  HINGEAREAASSIGN "W1"  "L1"  HINGEPROP "FW_SYM"  SAVEINDIVFIBER "No"
  HINGEAREAASSIGN "W2"  "L1"  HINGEPROP "FW_ASYM"  SAVEINDIVFIBER "No"
$ LOAD PATTERNS
  LOADPATTERN "DEAD"  TYPE "Dead"  SELFWEIGHT 1
$ LOAD CASES
  LOADCASE "G_NL"  TYPE "Nonlinear Static"  INITCOND "NONE"
  LOADCASE "G_NL"  LOADPAT "DEAD"  SF 1
$ END OF MODEL FILE
"#;

#[test]
fn two_listed_fiber_properties_import_validate_and_roundtrip_equal() {
    let imp = import(TWO_LISTED_PROPS, &ImportOptions::default()).expect("import");
    let model = imp.model;
    assert!(
        imp.report.not_converted.is_empty(),
        "unexpected drops: {}",
        imp.report.text()
    );
    model.validate().expect("imported model validates");

    // Both listed properties imported with exact widths, COORD2 -> -x sign flip, and C1 events off.
    assert_eq!(model.hinge_properties.len(), 2);
    let sym = model.hinge_property(&Id("FW_SYM".into())).expect("FW_SYM");
    assert_eq!(sym.effective_kind(), HingeKind::FiberWall);
    assert_eq!(sym.layout, Some(FiberWallLayout::Listed));
    assert!((sym.width.unwrap() - 3.0).abs() < 1e-12);
    assert_eq!(sym.fibers.len(), 4);

    let asym = model
        .hinge_property(&Id("FW_ASYM".into()))
        .expect("FW_ASYM");
    assert_eq!(asym.effective_kind(), HingeKind::FiberWall);
    assert_eq!(asym.layout, Some(FiberWallLayout::Listed));
    assert!((asym.width.unwrap() - 2.0).abs() < 1e-12);
    assert_eq!(asym.fibers.len(), 3);
    // COORD2 = +0.8 -> x = -0.8.
    assert!((asym.fibers[2].x - (-0.8)).abs() < 1e-12);
    assert!((asym.fibers[2].area - 0.002).abs() < 1e-12);
    assert_eq!(asym.fibers[2].material.0, "SD500");

    // Both materials got nonlinear curves and C1 turned events off on G_NL.
    assert!(model
        .material(&Id("C24".into()))
        .unwrap()
        .nonlinear
        .is_some());
    assert!(model
        .material(&Id("SD500".into()))
        .unwrap()
        .nonlinear
        .is_some());
    assert_eq!(
        model.load_cases[0].nonlinear.as_ref().unwrap().events,
        Some(Events::Off)
    );

    // Export -> re-import gives identical listed properties and wall assignments.
    let exp = export(&model, Format::Etabs, &ExportOptions::default()).expect("export");
    let unexpected: Vec<_> = exp
        .report
        .not_written
        .iter()
        .filter(|i| i.what != "materials[].nonlinear.from")
        .collect();
    assert!(
        unexpected.is_empty(),
        "unexpected not_written: {}",
        exp.report.text()
    );
    assert!(exp.text.contains("\"FiberPM3\""));
    assert!(exp.text.contains("HINGEPROP") && exp.text.contains("\"FW_SYM\""));
    assert!(exp.text.contains("HINGEPROP") && exp.text.contains("\"FW_ASYM\""));

    let back_imp = import(&exp.text, &ImportOptions::default()).expect("re-import");
    let back = back_imp.model;
    assert!(
        back_imp.report.not_converted.is_empty(),
        "unexpected re-import drops: {}",
        back_imp.report.text()
    );
    back.validate().expect("re-imported model validates");

    assert_eq!(back.hinge_properties.len(), 2);
    for id in ["FW_SYM", "FW_ASYM"] {
        let p0 = model.hinge_property(&Id(id.into())).unwrap();
        let p1 = back.hinge_property(&Id(id.into())).unwrap();
        assert!((p0.width.unwrap() - p1.width.unwrap()).abs() < 1e-9);
        assert_eq!(p0.fibers.len(), p1.fibers.len());
        for (f0, f1) in p0.fibers.iter().zip(p1.fibers.iter()) {
            assert!((f0.x - f1.x).abs() < 1e-9);
            assert!((f0.area - f1.area).abs() < 1e-9);
            assert_eq!(f0.material, f1.material);
        }
    }
    assert_eq!(back.areas.len(), 2);
    assert_eq!(back.areas[0].hinges.len(), 1);
    assert_eq!(back.areas[1].hinges.len(), 1);
}

#[test]
fn library_even_rule_exports_one_fiber_pm3_per_generated_entry_and_width_and_strips_capacity() {
    let mut model = import(TWO_LISTED_PROPS, &ImportOptions::default())
        .expect("import")
        .model;

    // Replace listed properties with a single library Even rule on the area section,
    // plus a capacity-only V2 entry that must be stripped cleanly on export.
    model.hinge_properties.clear();
    model.hinge_properties.push(HingeProperty {
        id: Id("SH-1000".into()),
        kind: Some(HingeKind::Single),
        behaviour: HingeBehaviour::Capacity,
        direction: HingeDirection::V2,
        has_direction: true,
        capacity: Some(RuleValue::Typed(1000.0)),
        ..HingeProperty::default()
    });
    let rule: HingeRule = serde_json::from_str(
        r#"{
            "id": "W250/fibers",
            "type": "fiber-wall",
            "thickness": { "from": "section" },
            "vertical": 0.003,
            "concrete": { "from": "section" },
            "steel": "SD500"
        }"#,
    )
    .expect("rule json");
    model.hinge_rules.push(rule);
    for a in &mut model.areas {
        a.hinges.clear();
    }
    model.area_sections[0].hinges = vec![AreaHinge {
        property: Id("W250/fibers".into()),
        at: None,
    }];
    model.validate().expect("library rule model validates");

    // Export writes two FiberPM3 properties (one for width 3.0 m, one for width 2.0 m)
    // and reports capacity-only hinge as not_written.
    let exp = export(&model, Format::Etabs, &ExportOptions::default()).expect("export");
    assert!(
        exp.report
            .not_written
            .iter()
            .any(|i| i.what == "hinge_properties (capacity-only)"),
        "expected capacity-only not_written: {}",
        exp.report.text()
    );

    let back_imp = import(&exp.text, &ImportOptions::default()).expect("re-import");
    let back = back_imp.model;
    assert!(
        back_imp.report.not_converted.is_empty(),
        "unexpected re-import drops: {}",
        back_imp.report.text()
    );
    back.validate().expect("re-imported model validates");
    // Two distinct widths (3.0 m and 2.0 m) -> two listed FiberPM3 properties, one per wall.
    assert_eq!(back.hinge_properties.len(), 2);
    assert!(back
        .hinge_properties
        .iter()
        .all(|p| p.effective_kind() == HingeKind::FiberWall
            && p.layout == Some(FiberWallLayout::Listed)));
    let widths: Vec<f64> = back
        .hinge_properties
        .iter()
        .map(|p| p.width.unwrap())
        .collect();
    assert!(widths.iter().any(|&w| (w - 3.0).abs() < 1e-6));
    assert!(widths.iter().any(|&w| (w - 2.0).abs() < 1e-6));
    assert!(back.areas.iter().all(|a| a.hinges.len() == 1));
    assert!(Model::validate(&back).is_ok());
}
