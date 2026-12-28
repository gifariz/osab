//! W3b converter fields: nonlinear material curves (parametric Mander/Simple, User points,
//! hysteresis, energy_factor, pivot, limits) and fiber wall reinforcement (`HINGEAREAASSIGN`,
//! `AREAWALLHINGEREINF`), in ETABS (`.e2k`) and SAFE (`.f2k`) import and export.

use std::collections::BTreeMap;

use osab_convert::{etabs, export, import, ExportOptions, Format, ImportOptions};
use osab_solver::model::{
    FiberCounts, MaterialPivot, MaterialRule, NonlinearMaterial, StrainLimits, WallReinforcement,
};
use osab_solver::{Id, Model};

fn import_e2k(text: &str) -> (Model, osab_convert::Report) {
    let out = import(text, &ImportOptions::default()).expect("import e2k");
    assert!(
        out.report.internal.is_empty(),
        "internal errors: {:?}",
        out.report.internal
    );
    (out.model, out.report)
}

fn assert_close(a: f64, b: f64, tol: f64, label: &str) {
    assert!(
        (a - b).abs() <= tol,
        "{label}: got {a}, expected {b} (diff {})",
        (a - b).abs()
    );
}

const FIBER_WALL: &str = r#"
$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "22.7.0"

$ CONTROLS
  UNITS  "N"  "MM"  "C"

$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1"  HEIGHT 3000
  STORY "Base"  ELEV 0

$ MATERIAL PROPERTIES
  MATERIAL  "C30"  TYPE "Concrete"  WEIGHTPERVOLUME 0
  MATERIAL  "C30"  SYMTYPE "Isotropic"  E 30000  U 0.2
  MATERIAL  "C30"  FC 30
  MATERIAL  "C30"  HYSTYPE "Concrete"  ENERGYDEGFACT 0  SSTYPE "Mander"  STRAINATFC 0.002 STRAINATULTIMATE 0.006 FINALSLOPE -0.1 IOTENSION 0.01 LSTENSION 0.02 CPTENSION 0.05 IOCOMPRESSION 0.003 LSCOMPRESSION 0.005 CPCOMPRESSION 0.006
  MATERIAL  "R400"  TYPE "Rebar"  WEIGHTPERVOLUME 0
  MATERIAL  "R400"  SYMTYPE "Uniaxial"  E 200000
  MATERIAL  "R400"  FY 400  FU 520
  MATERIAL  "R400"  HYSTYPE "Kinematic"  SSTYPE "Simple"  STRAINATHARDENING 0.01 STRAINATULTIMATE 0.09 FINALSLOPE -0.1 IOTENSION 0.01 LSTENSION 0.02 CPTENSION 0.05 IOCOMPRESSION 0.005 LSCOMPRESSION 0.01 CPCOMPRESSION 0.02

$ WALL PROPERTIES
  SHELLPROP  "W250"  PROPTYPE  "Wall"  MATERIAL "C30"  MODELINGTYPE "ShellThin"  WALLTHICKNESS 250

$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  2000 0

$ AREA CONNECTIVITIES
  AREA "W1"  PANEL  4 "1" "2" "2" "1"  0 0 1 1

$ AREA ASSIGNS
  AREAASSIGN  "W1"  "L1"  SECTION "W250"  OBJMESHTYPE "NOAUTOMESH"
  AREAWALLHINGEREINF  "W1"  "L1"  WALLHINGEREINFTYPE "UNIFORMREBARPERCENT"  VERTREBARRATIO 0.01 HORZREBARRATIO 0.0025 REBARMATFLEXURE "R400"  REBARMATSHEAR "R400"

$ AREA HINGE ASSIGNMENTS
  HINGEAREAASSIGN "W1"  "L1"  AUTOHINGETYPE "ASCE41-13"  TABLEITEM "Concrete Shear Wall - Flexural"  WALLPM3OPTION "Fiber"  WALLACCEPTANCE "Fiber Strain"

$ END OF MODEL FILE
"#;

#[test]
fn mander_and_simple_knots_and_wall_reinforcement() {
    let (model, report) = import_e2k(FIBER_WALL);
    assert!(report.unknown.is_empty(), "unknowns: {:?}", report.unknown);
    assert!(
        report
            .not_converted
            .iter()
            .any(|d| d.rule == "area-wall-reinf.shear"),
        "expected HORZREBARRATIO/REBARMATSHEAR reported"
    );

    // Wall fiber hinge + data-only V2 horizontal shear reinforcement entry in areas[].hinges.
    assert_eq!(model.areas.len(), 1);
    assert!(
        model.areas[0].wall_reinforcement.is_none(),
        "wall with HORZREBARRATIO uses library hinges rather than wall_reinforcement"
    );
    assert_eq!(model.areas[0].hinges.len(), 2);
    let fw = model
        .hinge_property(&model.areas[0].hinges[0].property)
        .expect("fiber-wall hinge property");
    assert_eq!(fw.vertical, Some(0.01));
    assert_eq!(fw.concrete.as_ref().map(|id| id.0.as_str()), Some("C30"));
    assert_eq!(fw.steel.as_ref().map(|id| id.0.as_str()), Some("R400"));
    let horz = model
        .hinge_property(&model.areas[0].hinges[1].property)
        .expect("horizontal V2 data-only entry");
    assert_eq!(horz.behaviour, osab_solver::model::HingeBehaviour::Capacity);
    assert_eq!(horz.direction, osab_solver::model::HingeDirection::V2);
    assert_eq!(horz.horizontal, Some(0.0025));
    assert!(horz.capacity.is_none());

    // C30: the knots of Mander's curve by hand (kN/m^2).
    let c30 = model
        .materials
        .iter()
        .find(|m| m.id.0 == "C30")
        .expect("C30");
    let nl = c30.nonlinear.as_ref().expect("C30 nonlinear");
    assert_eq!(nl.hysteresis, MaterialRule::Concrete);
    assert_eq!(nl.energy_factor, Some(0.0));
    let expected_c30 = [
        [-0.006, -18000.0],
        [-0.002, -30000.0],
        [-0.0014, -28187.919463087248],
        [-0.0008, -20689.655172413794],
        [-0.0002, -6000.0],
        [0.0, 0.0],
        [0.0001136999117180396, 3410.997351541188],
        [0.0012506990288984356, 0.0],
    ];
    assert_eq!(nl.points.len(), expected_c30.len());
    for (i, (&got, &exp)) in nl.points.iter().zip(&expected_c30).enumerate() {
        assert_close(got[0], exp[0], 1e-12, &format!("C30 eps[{i}]"));
        assert_close(got[1], exp[1], 1e-6, &format!("C30 sig[{i}]"));
    }
    let from = nl.from.as_ref().expect("C30 from");
    assert_eq!(from.get("curve").and_then(|v| v.as_str()), Some("mander"));
    let lims = nl.limits.as_ref().expect("C30 limits");
    assert_eq!(lims[&Id("IO".into())].compression, Some(-0.003));
    assert_eq!(lims[&Id("IO".into())].tension, Some(0.01));
    assert_eq!(lims[&Id("CP".into())].compression, Some(-0.006));
    assert_eq!(lims[&Id("CP".into())].tension, Some(0.05));

    // R400: the knots of the simple steel curve by hand (kN/m^2).
    let r400 = model
        .materials
        .iter()
        .find(|m| m.id.0 == "R400")
        .expect("R400");
    let nl = r400.nonlinear.as_ref().expect("R400 nonlinear");
    assert_eq!(nl.hysteresis, MaterialRule::Kinematic);
    assert_eq!(nl.points.len(), 11);
    assert_close(nl.points[5][0], 0.0, 1e-15, "R400 origin eps");
    assert_close(nl.points[6][0], 0.002, 1e-12, "R400 yield eps");
    assert_close(nl.points[6][1], 400000.0, 1e-6, "R400 yield sig");
    assert_close(
        nl.points[7][0],
        0.01 + (1.0 / 9.0) * 0.08,
        1e-12,
        "R400 p1 eps",
    );
    assert_close(nl.points[7][1], 440000.0, 1e-6, "R400 p1 sig");
    assert_close(
        nl.points[8][0],
        0.01 + (4.0 / 9.0) * 0.08,
        1e-12,
        "R400 p2 eps",
    );
    assert_close(nl.points[8][1], 480000.0, 1e-6, "R400 p2 sig");
    assert_close(nl.points[9][0], 0.09, 1e-12, "R400 ult eps");
    assert_close(nl.points[9][1], 520000.0, 1e-6, "R400 ult sig");
    assert_close(nl.points[10][0], 0.108, 1e-12, "R400 fall eps");
    assert_close(nl.points[10][1], 160000.0, 1e-6, "R400 fall sig");
    // Symmetric negative branch.
    for i in 0..5 {
        assert_close(
            nl.points[i][0],
            -nl.points[10 - i][0],
            1e-12,
            &format!("R400 sym eps[{i}]"),
        );
        assert_close(
            nl.points[i][1],
            -nl.points[10 - i][1],
            1e-6,
            &format!("R400 sym sig[{i}]"),
        );
    }
}

#[test]
fn hysteresis_variants_and_unsupported_curves() {
    // Pivot defaults, Takeda, Isotropic, Concrete energy_factor 0.5, Degrading, BRB Hardening, an SSTYPE the reader does not know.
    let text = r#"
$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "22.7.0"
$ CONTROLS
  UNITS  "N"  "MM"  "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1"  HEIGHT 3000
  STORY "Base"  ELEV 0
$ MATERIAL PROPERTIES
  MATERIAL  "C_05"  TYPE "Concrete"  WEIGHTPERVOLUME 0
  MATERIAL  "C_05"  SYMTYPE "Isotropic"  E 30000  U 0.2
  MATERIAL  "C_05"  FC 30
  MATERIAL  "C_05"  HYSTYPE "Concrete"  ENERGYDEGFACT 0.5  SSTYPE "Mander"  STRAINATFC 0.002 STRAINATULTIMATE 0.006 FINALSLOPE -0.1
  MATERIAL  "R_PIV"  TYPE "Rebar"  WEIGHTPERVOLUME 0
  MATERIAL  "R_PIV"  SYMTYPE "Uniaxial"  E 200000
  MATERIAL  "R_PIV"  FY 400  FU 520
  MATERIAL  "R_PIV"  HYSTYPE "Pivot"  SSTYPE "Simple"  STRAINATHARDENING 0.01 STRAINATULTIMATE 0.09 FINALSLOPE -0.1
  MATERIAL  "R_TAK"  TYPE "Rebar"  WEIGHTPERVOLUME 0
  MATERIAL  "R_TAK"  SYMTYPE "Uniaxial"  E 200000
  MATERIAL  "R_TAK"  FY 400  FU 520
  MATERIAL  "R_TAK"  HYSTYPE "Takeda"  SSTYPE "User"
  MATERIAL  "R_TAK"  STRAIN -1 STRESS -1
  MATERIAL  "R_TAK"  STRAIN 0 STRESS 0 POINTID "A"
  MATERIAL  "R_TAK"  STRAIN 1 STRESS 1
  MATERIAL  "R_ISO"  TYPE "Rebar"  WEIGHTPERVOLUME 0
  MATERIAL  "R_ISO"  SYMTYPE "Uniaxial"  E 200000
  MATERIAL  "R_ISO"  FY 400  FU 520
  MATERIAL  "R_ISO"  HYSTYPE "Isotropic"  SSTYPE "User"
  MATERIAL  "R_ISO"  STRAIN -1 STRESS -1
  MATERIAL  "R_ISO"  STRAIN 0 STRESS 0 POINTID "A"
  MATERIAL  "R_ISO"  STRAIN 1 STRESS 1
  MATERIAL  "R_BRB"  TYPE "Rebar"  WEIGHTPERVOLUME 0
  MATERIAL  "R_BRB"  SYMTYPE "Uniaxial"  E 200000
  MATERIAL  "R_BRB"  FY 400  FU 520
  MATERIAL  "R_BRB"  HYSTYPE "BRB Hardening"  SSTYPE "User"
  MATERIAL  "R_BRB"  STRAIN -1 STRESS -1
  MATERIAL  "R_BRB"  STRAIN 1 STRESS 1
  MATERIAL  "R_PARK"  TYPE "Rebar"  WEIGHTPERVOLUME 0
  MATERIAL  "R_PARK"  SYMTYPE "Uniaxial"  E 200000
  MATERIAL  "R_PARK"  FY 400  FU 520
  MATERIAL  "R_PARK"  HYSTYPE "Kinematic"  SSTYPE "Park"  STRAINATHARDENING 0.01 STRAINATULTIMATE 0.09 FINALSLOPE -0.1
  MATERIAL  "R_UNUSED"  TYPE "Rebar"  WEIGHTPERVOLUME 0
  MATERIAL  "R_UNUSED"  SYMTYPE "Uniaxial"  E 200000
  MATERIAL  "R_UNUSED"  FY 400  FU 520
  MATERIAL  "R_UNUSED"  HYSTYPE "Kinematic"  SSTYPE "User"
  MATERIAL  "R_UNUSED"  STRAIN -1 STRESS -1
  MATERIAL  "R_UNUSED"  STRAIN 0 STRESS 0 POINTID "A"
  MATERIAL  "R_UNUSED"  STRAIN 1 STRESS 1
$ WALL PROPERTIES
  SHELLPROP  "W250"  PROPTYPE  "Wall"  MATERIAL "C_05"  MODELINGTYPE "ShellThin"  WALLTHICKNESS 250
$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  2000 0
  POINT "3"  4000 0
  POINT "4"  6000 0
  POINT "5"  8000 0
  POINT "6"  10000 0
$ AREA CONNECTIVITIES
  AREA "W1"  PANEL  4 "1" "2" "2" "1"  0 0 1 1
  AREA "W2"  PANEL  4 "2" "3" "3" "2"  0 0 1 1
  AREA "W3"  PANEL  4 "3" "4" "4" "3"  0 0 1 1
  AREA "W4"  PANEL  4 "4" "5" "5" "4"  0 0 1 1
  AREA "W5"  PANEL  4 "5" "6" "6" "5"  0 0 1 1
$ AREA ASSIGNS
  AREAASSIGN  "W1"  "L1"  SECTION "W250"  OBJMESHTYPE "NOAUTOMESH"
  AREAASSIGN  "W2"  "L1"  SECTION "W250"  OBJMESHTYPE "NOAUTOMESH"
  AREAASSIGN  "W3"  "L1"  SECTION "W250"  OBJMESHTYPE "NOAUTOMESH"
  AREAASSIGN  "W4"  "L1"  SECTION "W250"  OBJMESHTYPE "NOAUTOMESH"
  AREAASSIGN  "W5"  "L1"  SECTION "W250"  OBJMESHTYPE "NOAUTOMESH"
  AREAWALLHINGEREINF  "W1"  "L1"  WALLHINGEREINFTYPE "UNIFORMREBARPERCENT"  VERTREBARRATIO 0.01 REBARMATFLEXURE "R_PIV"
  AREAWALLHINGEREINF  "W2"  "L1"  WALLHINGEREINFTYPE "UNIFORMREBARPERCENT"  VERTREBARRATIO 0.01 REBARMATFLEXURE "R_PARK"
  AREAWALLHINGEREINF  "W3"  "L1"  WALLHINGEREINFTYPE "UNIFORMREBARPERCENT"  VERTREBARRATIO 0.01 REBARMATFLEXURE "R_TAK"
  AREAWALLHINGEREINF  "W4"  "L1"  WALLHINGEREINFTYPE "UNIFORMREBARPERCENT"  VERTREBARRATIO 0.01 REBARMATFLEXURE "R_ISO"
  AREAWALLHINGEREINF  "W5"  "L1"  WALLHINGEREINFTYPE "UNIFORMREBARPERCENT"  VERTREBARRATIO 0.01 REBARMATFLEXURE "R_BRB"
$ AREA HINGE ASSIGNMENTS
  HINGEAREAASSIGN "W1"  "L1"  WALLPM3OPTION "Fiber"
  HINGEAREAASSIGN "W2"  "L1"  WALLPM3OPTION "Fiber"
  HINGEAREAASSIGN "W3"  "L1"  WALLPM3OPTION "Fiber"
  HINGEAREAASSIGN "W4"  "L1"  WALLPM3OPTION "Fiber"
  HINGEAREAASSIGN "W5"  "L1"  WALLPM3OPTION "Fiber"
$ END OF MODEL FILE
"#;
    let (model, report) = import_e2k(text);
    assert!(report.unknown.is_empty(), "unknowns: {:?}", report.unknown);

    let c05 = model.material(&Id("C_05".into())).unwrap();
    assert_eq!(c05.nonlinear.as_ref().unwrap().energy_factor, Some(0.5));

    let piv = model
        .material(&Id("R_PIV".into()))
        .unwrap()
        .nonlinear
        .as_ref()
        .unwrap();
    assert_eq!(piv.hysteresis, MaterialRule::Pivot);
    let pv = piv.pivot.unwrap();
    assert_eq!(pv.alpha1, 10.0);
    assert_eq!(pv.alpha2, 10.0);
    assert_eq!(pv.beta1, 0.7);
    assert_eq!(pv.beta2, 0.7);
    assert_eq!(pv.eta, None);

    assert_eq!(
        model
            .material(&Id("R_TAK".into()))
            .unwrap()
            .nonlinear
            .as_ref()
            .unwrap()
            .hysteresis,
        MaterialRule::Takeda
    );
    assert_eq!(
        model
            .material(&Id("R_ISO".into()))
            .unwrap()
            .nonlinear
            .as_ref()
            .unwrap()
            .hysteresis,
        MaterialRule::Isotropic
    );
    assert!(model
        .material(&Id("R_BRB".into()))
        .unwrap()
        .nonlinear
        .is_none());
    assert!(model
        .material(&Id("R_PARK".into()))
        .unwrap()
        .nonlinear
        .is_none());
    assert!(model
        .material(&Id("R_UNUSED".into()))
        .unwrap()
        .nonlinear
        .is_none());
    assert!(report
        .ignored
        .iter()
        .any(|i| i.rule == "material.nonlinear"));
    assert!(report
        .not_converted
        .iter()
        .any(|d| d.rule == "material.nonlinear.hysteresis.unsupported"
            && d.what.contains("BRB Hardening")));
    assert!(report
        .not_converted
        .iter()
        .any(|d| d.rule == "material.nonlinear.curve.unsupported" && d.what.contains("Park")));
}

#[test]
fn user_curve_scaling() {
    let text = r#"
$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "22.7.0"
$ CONTROLS
  UNITS  "N"  "MM"  "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1"  HEIGHT 3000
  STORY "Base"  ELEV 0
$ MATERIAL PROPERTIES
  MATERIAL  "C_USER"  TYPE "Concrete"  WEIGHTPERVOLUME 0
  MATERIAL  "C_USER"  SYMTYPE "Isotropic"  E 30000  U 0.2
  MATERIAL  "C_USER"  FC 30
  MATERIAL  "C_USER"  HYSTYPE "Concrete"  ENERGYDEGFACT 0  SSTYPE "User"
  MATERIAL  "C_USER"  STRAIN -8 STRESS -0.45
  MATERIAL  "C_USER"  STRAIN -3 STRESS -1.1
  MATERIAL  "C_USER"  STRAIN -1.2 STRESS -0.85
  MATERIAL  "C_USER"  STRAIN 0 STRESS 0 POINTID "A"
  MATERIAL  "C_USER"  STRAIN 0.1 STRESS 0.1
  MATERIAL  "C_USER"  STRAIN 1 STRESS 0
  MATERIAL  "R400"  TYPE "Rebar"  WEIGHTPERVOLUME 0
  MATERIAL  "R400"  SYMTYPE "Uniaxial"  E 200000
  MATERIAL  "R400"  FY 400  FU 520
  MATERIAL  "R400"  HYSTYPE "Kinematic"  SSTYPE "Simple"  STRAINATHARDENING 0.01 STRAINATULTIMATE 0.09 FINALSLOPE -0.1
$ WALL PROPERTIES
  SHELLPROP  "W250"  PROPTYPE  "Wall"  MATERIAL "C_USER"  MODELINGTYPE "ShellThin"  WALLTHICKNESS 250
$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  2000 0
$ AREA CONNECTIVITIES
  AREA "W1"  PANEL  4 "1" "2" "2" "1"  0 0 1 1
$ AREA ASSIGNS
  AREAASSIGN  "W1"  "L1"  SECTION "W250"  OBJMESHTYPE "NOAUTOMESH"
  AREAWALLHINGEREINF  "W1"  "L1"  WALLHINGEREINFTYPE "UNIFORMREBARPERCENT"  VERTREBARRATIO 0.01 REBARMATFLEXURE "R400"
$ AREA HINGE ASSIGNMENTS
  HINGEAREAASSIGN "W1"  "L1"  WALLPM3OPTION "Fiber"
$ END OF MODEL FILE
"#;
    let (model, report) = import_e2k(text);
    assert!(report.unknown.is_empty(), "unknowns: {:?}", report.unknown);
    let nl = model
        .material(&Id("C_USER".into()))
        .unwrap()
        .nonlinear
        .as_ref()
        .expect("C_USER nonlinear");
    assert!(nl.from.is_none());
    let expected = [
        [-0.008, -13500.0],
        [-0.003, -33000.0],
        [-0.0012, -25500.0],
        [0.0, 0.0],
        [0.0001, 3000.0],
        [0.001, 0.0],
    ];
    assert_eq!(nl.points.len(), expected.len());
    for (i, (&got, &exp)) in nl.points.iter().zip(&expected).enumerate() {
        assert_close(got[0], exp[0], 1e-12, &format!("user eps[{i}]"));
        assert_close(got[1], exp[1], 1e-6, &format!("user sig[{i}]"));
    }
}

#[test]
fn etabs_roundtrip_w3b_fields_and_not_written() {
    let text = FIBER_WALL.replace(" HORZREBARRATIO 0.0025", "");
    let (mut model, _) = import_e2k(&text);

    // Add unwritable W3b fields to verify not_written reporting and clean round-trip.
    let area = &mut model.areas[0];
    let wr = area.wall_reinforcement.as_mut().unwrap();
    wr.fibers = Some(FiberCounts {
        concrete: Some(9),
        steel: Some(8),
    });
    wr.bars_out_of_concrete = Some(false);
    // Add an extra limit key outside IO/LS/CP.
    let c30 = model
        .materials
        .iter_mut()
        .find(|m| m.id.0 == "C30")
        .unwrap();
    c30.nonlinear
        .as_mut()
        .unwrap()
        .limits
        .as_mut()
        .unwrap()
        .insert(
            Id("DL".into()),
            StrainLimits {
                compression: Some(-0.002),
                tension: Some(0.005),
            },
        );

    let (prepared, _, prep_report) = etabs::export::prepared(&model, &ExportOptions::default());
    let not_written: Vec<&str> = prep_report
        .not_written
        .iter()
        .map(|n| n.what.as_str())
        .collect();
    assert!(
        not_written.contains(&"areas[].wall_reinforcement.fibers"),
        "not_written: {not_written:?}"
    );
    assert!(
        not_written.contains(&"areas[].wall_reinforcement.bars_out_of_concrete"),
        "not_written: {not_written:?}"
    );
    assert!(
        not_written.contains(&"materials[].nonlinear.from"),
        "not_written: {not_written:?}"
    );
    assert!(
        not_written.contains(&"materials[].nonlinear.limits"),
        "not_written: {not_written:?}"
    );

    let exported = export(&model, Format::Etabs, &ExportOptions::default()).expect("export e2k");
    let (back, back_report) = import_e2k(&exported.text);
    assert!(
        back_report.unknown.is_empty(),
        "roundtrip unknowns: {:?}",
        back_report.unknown
    );
    assert!(
        back_report.not_converted.is_empty(),
        "roundtrip drops: {:?}",
        back_report.not_converted
    );

    // Check C30 and R400 nonlinear fields round-tripped identically.
    for id in ["C30", "R400"] {
        let p_nl = prepared
            .material(&Id(id.into()))
            .unwrap()
            .nonlinear
            .as_ref()
            .unwrap();
        let b_nl = back
            .material(&Id(id.into()))
            .unwrap()
            .nonlinear
            .as_ref()
            .unwrap();
        assert_eq!(b_nl.hysteresis, p_nl.hysteresis);
        assert_eq!(b_nl.energy_factor, p_nl.energy_factor);
        assert_eq!(b_nl.points.len(), p_nl.points.len());
        for (i, (&bp, &pp)) in b_nl.points.iter().zip(&p_nl.points).enumerate() {
            assert_close(bp[0], pp[0], 1e-11, &format!("{id} rt eps[{i}]"));
            assert_close(bp[1], pp[1], 1e-4, &format!("{id} rt sig[{i}]"));
        }
        assert_eq!(
            serde_json::to_value(&b_nl.limits).unwrap(),
            serde_json::to_value(&p_nl.limits).unwrap()
        );
    }

    // Check wall_reinforcement round-tripped.
    let p_wr = prepared.areas[0].wall_reinforcement.as_ref().unwrap();
    let b_wr = back.areas[0].wall_reinforcement.as_ref().unwrap();
    assert_eq!(b_wr.vertical, p_wr.vertical);
    assert_eq!(b_wr.concrete, p_wr.concrete);
    assert_eq!(b_wr.steel, p_wr.steel);
}

#[test]
fn etabs_section_wall_reinforcement_and_pivot_roundtrip() {
    let text = FIBER_WALL.replace(" HORZREBARRATIO 0.0025", "");
    let (mut model, _) = import_e2k(&text);
    // Move wall_reinforcement onto area_section and switch R400 to Pivot with explicit params.
    let wr = model.areas[0].wall_reinforcement.take().unwrap();
    model.area_sections[0].wall_reinforcement = Some(wr);
    let r400 = model
        .materials
        .iter_mut()
        .find(|m| m.id.0 == "R400")
        .unwrap();
    let nl = r400.nonlinear.as_mut().unwrap();
    nl.hysteresis = MaterialRule::Pivot;
    nl.pivot = Some(MaterialPivot {
        alpha1: 6.0,
        alpha2: 8.0,
        beta1: 0.5,
        beta2: 0.6,
        eta: Some(0.0),
    });

    let exported = export(&model, Format::Etabs, &ExportOptions::default()).expect("export e2k");
    let (back, back_report) = import_e2k(&exported.text);
    assert!(back_report.unknown.is_empty());
    assert!(back.areas[0].wall_reinforcement.is_some());
    let b_r400 = back
        .material(&Id("R400".into()))
        .unwrap()
        .nonlinear
        .as_ref()
        .unwrap();
    assert_eq!(b_r400.hysteresis, MaterialRule::Pivot);
    let pv = b_r400.pivot.unwrap();
    assert_eq!(pv.alpha1, 6.0);
    assert_eq!(pv.alpha2, 8.0);
    assert_eq!(pv.beta1, 0.5);
    assert_eq!(pv.beta2, 0.6);
    assert_eq!(pv.eta, Some(0.0));
}

#[test]
fn safe_export_reports_w3b_fields_not_written() {
    let text = FIBER_WALL.replace(" HORZREBARRATIO 0.0025", "");
    let (mut model, _) = import_e2k(&text);
    model.area_sections[0].wall_reinforcement = Some(WallReinforcement {
        vertical: Some(0.01),
        concrete: Some(Id("C30".into())),
        steel: Some(Id("R400".into())),
        fibers: None,
        bars_out_of_concrete: None,
    });
    // Also ensure a material with explicit limits + nonlinear is present.
    let mut lims = BTreeMap::new();
    lims.insert(
        Id("IO".into()),
        StrainLimits {
            compression: Some(-0.003),
            tension: Some(0.01),
        },
    );
    model.materials[0].nonlinear = Some(NonlinearMaterial {
        points: vec![[-0.002, -30000.0], [0.0, 0.0], [0.001, 0.0]],
        from: None,
        hysteresis: MaterialRule::Concrete,
        energy_factor: Some(0.0),
        pivot: None,
        limits: Some(lims),
    });

    let exported = export(&model, Format::Safe, &ExportOptions::default()).expect("export f2k");
    let fields: Vec<&str> = exported
        .report
        .not_written
        .iter()
        .map(|n| n.what.as_str())
        .collect();
    assert!(
        fields.contains(&"materials[].nonlinear"),
        "SAFE not_written: {fields:?}"
    );
    assert!(
        fields.contains(&"area_sections[].wall_reinforcement"),
        "SAFE not_written: {fields:?}"
    );
    assert!(
        fields.contains(&"areas[].wall_reinforcement"),
        "SAFE not_written: {fields:?}"
    );
}

fn mander_e2k(fc: f64, e: f64, eps0: f64, eps_u: f64, final_slope: f64) -> String {
    format!(
        r#"$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "22.7.0"
$ CONTROLS
  UNITS  "N"  "MM"  "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1"  HEIGHT 3000
  STORY "Base"  ELEV 0
$ MATERIAL PROPERTIES
  MATERIAL  "C_TEST"  TYPE "Concrete"  WEIGHTPERVOLUME 0
  MATERIAL  "C_TEST"  SYMTYPE "Isotropic"  E {e}  U 0.2
  MATERIAL  "C_TEST"  FC {fc}
  MATERIAL  "C_TEST"  HYSTYPE "Concrete"  ENERGYDEGFACT 0  SSTYPE "Mander"  STRAINATFC {eps0} STRAINATULTIMATE {eps_u} FINALSLOPE {final_slope}
  MATERIAL  "R400"  TYPE "Rebar"  WEIGHTPERVOLUME 0
  MATERIAL  "R400"  SYMTYPE "Uniaxial"  E 200000
  MATERIAL  "R400"  FY 400  FU 520
  MATERIAL  "R400"  HYSTYPE "Kinematic"  SSTYPE "Simple"  STRAINATHARDENING 0.01 STRAINATULTIMATE 0.09 FINALSLOPE -0.1
$ WALL PROPERTIES
  SHELLPROP  "W250"  PROPTYPE  "Wall"  MATERIAL "C_TEST"  MODELINGTYPE "ShellThin"  WALLTHICKNESS 250
$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  2000 0
$ AREA CONNECTIVITIES
  AREA "W1"  PANEL  4 "1" "2" "2" "1"  0 0 1 1
$ AREA ASSIGNS
  AREAASSIGN  "W1"  "L1"  SECTION "W250"  OBJMESHTYPE "NOAUTOMESH"
  AREAWALLHINGEREINF  "W1"  "L1"  WALLHINGEREINFTYPE "UNIFORMREBARPERCENT"  VERTREBARRATIO 0.01 REBARMATFLEXURE "R400"
$ AREA HINGE ASSIGNMENTS
  HINGEAREAASSIGN "W1"  "L1"  WALLPM3OPTION "Fiber"
$ END OF MODEL FILE
"#
    )
}

#[test]
fn mander_four_concretes_and_tension_slope() {
    // The knots by Mander's formula, worked out by a separate script (MPa).
    type ManderCase<'a> = (&'a str, f64, f64, f64, f64, f64, &'a [[f64; 2]]);
    let concretes: &[ManderCase<'_>] = &[
        (
            "p1_fc28_e26",
            28.0,
            26000.0,
            0.002,
            0.006,
            -0.1,
            &[
                [-0.0118346938, -0.02800000],
                [-0.0060000000, -15.19820387],
                [-0.0040000000, -21.45019263],
                [-0.0020000000, -28.00000000],
                [-0.0014051282, -26.11560767],
                [-0.0008102564, -18.79250380],
                [-0.0002153846, -5.60000000],
                [0.0, 0.0],
                [0.0001267437, 3.29533651],
                [0.0013941808, 0.0],
            ],
        ),
        (
            "p2_c30_u005_s02",
            30.0,
            30000.0,
            0.002,
            0.005,
            -0.2,
            &[
                [-0.0084432759, -0.03000000],
                [-0.0050000000, -20.68965517],
                [-0.0035000000, -25.84615385],
                [-0.0020000000, -30.00000000],
                [-0.0014000000, -28.18791946],
                [-0.0008000000, -20.68965517],
                [-0.0002000000, -6.00000000],
                [0.0, 0.0],
                [0.0001136999, 3.41099735],
                [0.0012506990, 0.0],
            ],
        ),
        (
            "p3_fc28_e32",
            28.0,
            32000.0,
            0.002,
            0.006,
            -0.1,
            &[
                [-0.0119525980, -0.02800000],
                [-0.0060000000, -19.07631355],
                [-0.0040000000, -23.66564873],
                [-0.0020000000, -28.00000000],
                [-0.0013916667, -26.59076527],
                [-0.0007833333, -20.16776756],
                [-0.0001750000, -5.60000000],
                [0.0, 0.0],
                [0.0001029793, 3.29533651],
                [0.0011327719, 0.0],
            ],
        ),
        (
            "p4_fc35_e25_e0025_u008_s015",
            35.0,
            25000.0,
            0.0025,
            0.008,
            -0.15,
            &[
                [-0.0124169451, -0.03500000],
                [-0.0080000000, -16.59854411],
                [-0.0052500000, -25.03766051],
                [-0.0025000000, -35.00000000],
                [-0.0017600000, -32.49952285],
                [-0.0010200000, -23.13084793],
                [-0.0002800000, -7.00000000],
                [0.0, 0.0],
                [0.0001473719, 3.68429823],
                [0.0016210912, 0.0],
            ],
        ),
    ];

    for &(label, fc, e, eps0, eps_u, final_slope, expected_mpa) in concretes {
        let text = mander_e2k(fc, e, eps0, eps_u, final_slope);
        let (model, report) = import_e2k(&text);
        assert!(report.unknown.is_empty(), "{label}: {:?}", report.unknown);
        let nl = model
            .material(&Id("C_TEST".into()))
            .unwrap()
            .nonlinear
            .as_ref()
            .expect("nonlinear");
        assert_eq!(nl.points.len(), expected_mpa.len(), "{label} point count");
        for (i, (&got, &exp)) in nl.points.iter().zip(expected_mpa).enumerate() {
            // Table values are rounded to 1e-10 strain and 1e-8 MPa; check within 1e-9 strain and 1e-6 MPa (1e-3 kPa).
            assert_close(got[0], exp[0], 1e-9, &format!("{label} eps[{i}]"));
            assert_close(
                got[1] / 1000.0,
                exp[1],
                1e-6,
                &format!("{label} sig[{i}] MPa"),
            );
        }
        // Verify tension falling slope is always -0.1 * E regardless of FINALSLOPE (notably p2 with -0.2).
        let n = nl.points.len();
        let t1 = nl.points[n - 2];
        let t2 = nl.points[n - 1];
        let t_slope_mpa = ((t2[1] - t1[1]) / (t2[0] - t1[0])) / 1000.0;
        assert_close(
            t_slope_mpa,
            -0.1 * e,
            1e-6,
            &format!("{label} tension slope"),
        );
    }
}
