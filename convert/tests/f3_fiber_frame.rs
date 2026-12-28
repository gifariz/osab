//! FiberPM2M3 and Parametric Concrete PM2M3 column hinges — import, warnings, refusals,
//! Nonlinear Beam Column placement, damping note, and ETABS text round-trip.

use osab_convert::{export, import, ExportOptions, Format, ImportOptions, Report};
use osab_solver::model::hinges::{
    FiberFrameBars, FiberFrameRect, FiberFrameSection, RuleSource, RuleValue,
};
use osab_solver::model::{HingeBehaviour, HingeDirection, HingeKind, HingeProperty};
use osab_solver::{Id, Model};

fn import_etabs(text: &str) -> Result<(Model, Report), osab_convert::ImportError> {
    import(text, &ImportOptions::default()).map(|i| (i.model, i.report))
}

fn validate_model(model: &Model) {
    osab_mesh::mesh(model).expect("model meshes and validates");
}

fn export_etabs(model: &Model, opts: &ExportOptions) -> (String, Report) {
    let e = export(model, Format::Etabs, opts).expect("export etabs");
    (e.text, e.report)
}

const HEADER: &str = r#"$ File test.e2k: F3 fixture (kN, m)
$ PROGRAM INFORMATION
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
"#;

const NL_MATERIALS: &str = r#"$ MATERIAL PROPERTIES
  MATERIAL  "C24"    TYPE "Concrete"    WEIGHTPERVOLUME 24
  MATERIAL  "C24"    SYMTYPE "Isotropic"  E 24000000  U 0.2
  MATERIAL  "C24"    FC 24000
  MATERIAL  "C24"    HYSTYPE "Concrete"  SSTYPE "Mander"  ENERGYDEGFACT 0  STRAINATFC 0.002  STRAINATULTIMATE 0.004  FINALSLOPE -0.1
  MATERIAL  "SD500"  TYPE "Rebar"       WEIGHTPERVOLUME 77
  MATERIAL  "SD500"  SYMTYPE "Isotropic"  E 200000000  U 0.3
  MATERIAL  "SD500"  FY 500000  FU 600000
  MATERIAL  "SD500"  HYSTYPE "Kinematic"  SSTYPE "Simple"  STRAINATHARDENING 0.01  STRAINATULTIMATE 0.09  FINALSLOPE -0.1
"#;

const RECT_COL_SEC: &str = r#"$ FRAME SECTIONS
  FRAMESECTION  "C500"  MATERIAL "C24"  SHAPE "Concrete Rectangular"  D 0.5  B 0.5
$ CONCRETE SECTIONS
  CONCRETESECTION  "C500"  LONGBARMATERIAL "SD500"  CONFINEBARMATERIAL "SD500"  TYPE "Column"  PATTERN "R-5-3"  TRANSREINF "TIES"  DESIGNCHECK "CHECK"  COVER 0.04  LONGBARAREA 0.000314159265359  CONFINEBARAREA 0.00007853981634
"#;

const ONE_COL_GEO: &str = r#"$ POINT COORDINATES
  POINT "1"  0 0
$ LINE CONNECTIVITIES
  LINE "C1"  COLUMN  "1"  "1"  1
$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
$ LINE ASSIGNS
  LINEASSIGN  "C1"  "L1"  SECTION "C500"
"#;

#[test]
fn f3a_listed_fiber_pm2m3_imports_validates_and_roundtrips() {
    let text = format!(
        "{HEADER}{NL_MATERIALS}{RECT_COL_SEC}\
$ FRAME HINGE PROPERTIES
  HINGE \"FF_LIST\"  DOF \"FiberPM2M3\"  FROMSECTION \"No\"  HINGELENGTH 0.25
  HINGE \"FF_LIST\"  FIBERDATA AREA 0.125 COORD2 0.125 COORD3 0.125 MATERIAL \"C24\"  SSCURVE \"SSC1\"
  HINGE \"FF_LIST\"  FIBERDATA AREA 0.125 COORD2 -0.125 COORD3 -0.125 MATERIAL \"C24\"  SSCURVE \"SSC1\"
  HINGE \"FF_LIST\"  FIBERDATA AREA 0.0004 COORD2 0.19 COORD3 -0.19 MATERIAL \"SD500\"  SSCURVE \"SSC1\"
  HINGE \"FF_LIST\"  FIBERDATA AREA 0.0004 COORD2 -0.19 COORD3 0.19 MATERIAL \"SD500\"  SSCURVE \"SSC1\"
{ONE_COL_GEO}\
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN \"C1\"  \"L1\"  HINGEDISTRTYPE \"User Defined\"
  HINGEASSIGN \"C1\"  \"L1\"  HINGEPROP \"FF_LIST\"  LOCATIONTYPE \"RelDist\"  RDISTANCE 0.05  LENGTHOWTYPE \"None\"
$ END OF MODEL FILE
"
    );
    let (model, report) = import_etabs(&text).expect("import listed FiberPM2M3");
    assert!(
        report.internal.is_empty(),
        "internal: {:?}",
        report.internal
    );
    assert!(report.unknown.is_empty(), "unknown: {:?}", report.unknown);
    assert!(
        report.warnings.is_empty(),
        "warnings: {:?}",
        report.warnings
    );
    validate_model(&model);

    assert_eq!(model.hinge_properties.len(), 1);
    let hp = &model.hinge_properties[0];
    assert_eq!(hp.effective_kind(), HingeKind::FiberFrame);
    assert_eq!(hp.length, Some(0.25));
    assert_eq!(
        hp.actions,
        vec![HingeDirection::P, HingeDirection::M2, HingeDirection::M3]
    );
    let fibers = &hp.section.as_ref().expect("section").fibers;
    assert_eq!(fibers.len(), 4);
    // Signs: y = +COORD2, z = +COORD3.
    assert!((fibers[2].y - 0.19).abs() < 1e-12);
    assert!((fibers[2].z - (-0.19)).abs() < 1e-12);
    assert_eq!(model.frames[0].hinges.len(), 1);
    assert!((model.frames[0].hinges[0].at - 0.05).abs() < 1e-12);

    // Round-trip through ETABS text export and re-import.
    let (exported, exp_report) = export_etabs(&model, &ExportOptions::default());
    assert!(
        exp_report
            .not_written
            .iter()
            .all(|w| w.what == "materials[].nonlinear.from"),
        "not_written: {:?}",
        exp_report.not_written
    );
    let (reimported, re_report) = import_etabs(&exported).expect("reimport listed FiberPM2M3");
    assert!(
        re_report.unknown.is_empty(),
        "unknown: {:?}",
        re_report.unknown
    );
    validate_model(&reimported);
    assert_eq!(reimported.hinge_properties.len(), 1);
    let hp2 = &reimported.hinge_properties[0];
    assert_eq!(hp2.length, hp.length);
    assert_eq!(
        hp2.section.as_ref().unwrap().fibers.len(),
        hp.section.as_ref().unwrap().fibers.len()
    );
    for (a, b) in hp
        .section
        .as_ref()
        .unwrap()
        .fibers
        .iter()
        .zip(hp2.section.as_ref().unwrap().fibers.iter())
    {
        assert!((a.y - b.y).abs() < 1e-9);
        assert!((a.z - b.z).abs() < 1e-9);
        assert!((a.area - b.area).abs() < 1e-9);
        assert_eq!(a.material, b.material);
    }
}

#[test]
fn f3a_from_section_and_relative_lengths_import_and_roundtrip() {
    let text = format!(
        "$ File test.e2k: two story heights with relative hinge length (kN, m)
$ PROGRAM INFORMATION
  PROGRAM  \"ETABS\"  VERSION \"23.3.1\"
$ CONTROLS
  UNITS  \"KN\"  \"M\"  \"C\"
$ STORIES - IN SEQUENCE FROM TOP
  STORY \"L2\"  HEIGHT 4
  STORY \"L1\"  HEIGHT 3
  STORY \"Base\"  ELEV 0
$ GRIDS
  GRIDSYSTEM \"G1\"  TYPE \"CARTESIAN\"  BUBBLESIZE 1.25
  GRID \"G1\"  LABEL \"A\"  DIR \"X\"  COORD 0 VISIBLE \"Yes\"  BUBBLELOC \"End\"
  GRID \"G1\"  LABEL \"1\"  DIR \"Y\"  COORD 0 VISIBLE \"Yes\"  BUBBLELOC \"Start\"
{NL_MATERIALS}{RECT_COL_SEC}\
$ FRAME HINGE PROPERTIES
  HINGE \"FPMM\"  DOF \"FiberPM2M3\"  FROMSECTION \"Yes\"  HINGERELLENGTH 0.1
$ POINT COORDINATES
  POINT \"1\"  0 0
$ LINE CONNECTIVITIES
  LINE \"C1\"  COLUMN  \"1\"  \"1\"  1
$ POINT ASSIGNS
  POINTASSIGN  \"1\"  \"Base\"  RESTRAINT \"UX UY UZ RX RY RZ\"
$ LINE ASSIGNS
  LINEASSIGN  \"C1\"  \"L1\"  SECTION \"C500\"
  LINEASSIGN  \"C1\"  \"L2\"  SECTION \"C500\"
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN \"C1\"  \"L1\"  HINGEDISTRTYPE \"User Defined\"
  HINGEASSIGN \"C1\"  \"L1\"  HINGEPROP \"FPMM\"  LOCATIONTYPE \"RelDist\"  RDISTANCE 0.05  LENGTHOWTYPE \"None\"
  HINGEASSIGN \"C1\"  \"L2\"  HINGEDISTRTYPE \"User Defined\"
  HINGEASSIGN \"C1\"  \"L2\"  HINGEPROP \"FPMM\"  LOCATIONTYPE \"RelDist\"  RDISTANCE 0.05  LENGTHOWTYPE \"None\"
$ END OF MODEL FILE
"
    );
    let (model, report) = import_etabs(&text).expect("import FROMSECTION Yes");
    assert!(
        report.internal.is_empty(),
        "internal: {:?}",
        report.internal
    );
    assert!(report.unknown.is_empty(), "unknown: {:?}", report.unknown);
    assert!(
        report.warnings.is_empty(),
        "warnings: {:?}",
        report.warnings
    );
    validate_model(&model);

    // Two distinct column lengths (3 m -> 0.3 m, 4 m -> 0.4 m) => two hinge rules.
    assert_eq!(model.hinge_rules.len(), 2);
    let mut lengths: Vec<f64> = model.hinge_rules.iter().filter_map(|r| r.length).collect();
    lengths.sort_by(|a, b| a.total_cmp(b));
    assert!((lengths[0] - 0.3).abs() < 1e-9);
    assert!((lengths[1] - 0.4).abs() < 1e-9);

    let r0 = &model.hinge_rules[0];
    let rect = r0
        .section
        .as_ref()
        .and_then(|s| s.rectangle.as_ref())
        .expect("rectangle rule");
    let from_sec_f64: Option<RuleValue<f64>> = Some(RuleValue::From(RuleSource {
        from: "section".into(),
    }));
    let from_sec_id: Option<RuleValue<Id>> = Some(RuleValue::From(RuleSource {
        from: "section".into(),
    }));
    assert_eq!(rect.b, from_sec_f64);
    assert_eq!(rect.h, from_sec_f64);
    assert_eq!(rect.concrete, from_sec_id);
    assert_eq!(rect.steel, Some(RuleValue::Typed(Id("SD500".into()))));
    assert_eq!(rect.bars_out_of_concrete, Some(true));
    assert_eq!(rect.bars.unwrap().count, [5, 3]);
    // 0.04 clear + 0.01 tie + 0.01 half bar = 0.06 m centerline cover.
    assert!((rect.cover.unwrap() - 0.06).abs() < 1e-6);

    // Round-trip through ETABS text export and re-import.
    let (exported, exp_report) = export_etabs(&model, &ExportOptions::default());
    assert!(
        exp_report
            .not_written
            .iter()
            .all(|w| w.what == "materials[].nonlinear.from"),
        "not_written: {:?}",
        exp_report.not_written
    );
    assert!(exported.contains("CONCRETESECTION"));
    assert!(exported.contains("FROMSECTION") && exported.contains("\"Yes\""));
    let (reimported, re_report) = import_etabs(&exported).expect("reimport FROMSECTION Yes");
    assert!(
        re_report.unknown.is_empty(),
        "unknown: {:?}",
        re_report.unknown
    );
    validate_model(&reimported);
    assert_eq!(reimported.hinge_rules.len(), 2);
    let rect2 = reimported.hinge_rules[0]
        .section
        .as_ref()
        .and_then(|s| s.rectangle.as_ref())
        .expect("rectangle rule");
    assert!((rect2.cover.unwrap() - 0.06).abs() < 1e-6);
    assert_eq!(rect2.bars.unwrap().count, [5, 3]);
}

#[test]
fn f3b_d_parametric_column_hinge_and_nonlinear_beam_column_warn_and_roundtrip() {
    let text = format!(
        "{HEADER}{NL_MATERIALS}{RECT_COL_SEC}\
$ FRAME HINGE PROPERTIES
  HINGE \"C1\"  DOF \"Parametric Concrete PM2M3\"  TYPE \"Moment-Rotation\"
  HINGE \"C1\"  USEYIELDFORCEASSF \"Yes\"  FORCESFTENSION 1000  FORCESFCOMPRESSION 2000  CURVESHAPE \"Bilinear\"
$ POINT COORDINATES
  POINT \"1\"  0 0
  POINT \"2\"  4 0
$ LINE CONNECTIVITIES
  LINE \"C1\"  COLUMN  \"1\"  \"1\"  1
  LINE \"C2\"  COLUMN  \"2\"  \"2\"  1
$ POINT ASSIGNS
  POINTASSIGN  \"1\"  \"Base\"  RESTRAINT \"UX UY UZ RX RY RZ\"
  POINTASSIGN  \"2\"  \"Base\"  RESTRAINT \"UX UY UZ RX RY RZ\"
$ LINE ASSIGNS
  LINEASSIGN  \"C1\"  \"L1\"  SECTION \"C500\"
  LINEASSIGN  \"C2\"  \"L1\"  SECTION \"C500\"
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN \"C1\"  \"L1\"  HINGEDISTRTYPE \"Nonlinear Beam Column\"  HINGELENTYPE \"Rel\"  HINGELENREL 0.02
  HINGEASSIGN \"C1\"  \"L1\"  HINGEPROP \"W43H10\"  SAVEINDIVFIBER \"No\"
  HINGEASSIGN \"C2\"  \"L1\"  HINGEDISTRTYPE \"Nonlinear Beam Column\"  HINGELENTYPE \"Rel\"  HINGELENREL 0.02
  HINGEASSIGN \"C2\"  \"L1\"  HINGEPROP \"W43H10\"  SAVEINDIVFIBER \"No\"
$ END OF MODEL FILE
"
    );
    let (model, report) = import_etabs(&text).expect("import parametric PM2M3");
    assert!(
        report.internal.is_empty(),
        "internal: {:?}",
        report.internal
    );
    assert!(report.unknown.is_empty(), "unknown: {:?}", report.unknown);
    validate_model(&model);

    // Top-level warning must be present with exact wording and column count (2).
    assert!(!report.warnings.is_empty());
    let w = &report.warnings[0];
    assert_eq!(w.rule, "hinge-prop.parametric-pmm");
    assert_eq!(
        w.effect,
        "made from the section's fibers; its own strengths, backbone and degradation are not used"
    );
    assert_eq!(w.count, 2);

    // Nonlinear Beam Column with HINGELENREL 0.02 on 3 m columns => 2 hinges at 0.01 and 0.99, length 0.06 m.
    assert_eq!(model.hinge_rules.len(), 1);
    assert!((model.hinge_rules[0].length.unwrap() - 0.06).abs() < 1e-12);
    for f in &model.frames {
        assert_eq!(f.hinges.len(), 2);
        assert!((f.hinges[0].at - 0.01).abs() < 1e-12);
        assert!((f.hinges[1].at - 0.99).abs() < 1e-12);
    }

    // Round-trip: exported as FROMSECTION "Yes" + User Defined at 0.01 and 0.99.
    let (exported, exp_report) = export_etabs(&model, &ExportOptions::default());
    assert!(
        exp_report
            .not_written
            .iter()
            .all(|w| w.what == "materials[].nonlinear.from"),
        "not_written: {:?}",
        exp_report.not_written
    );
    let (reimported, _) = import_etabs(&exported).expect("reimport");
    validate_model(&reimported);
    assert_eq!(reimported.hinge_rules.len(), 1);
    assert!((reimported.hinge_rules[0].length.unwrap() - 0.06).abs() < 1e-12);
    for f in &reimported.frames {
        assert_eq!(f.hinges.len(), 2);
        assert!((f.hinges[0].at - 0.01).abs() < 1e-12);
        assert!((f.hinges[1].at - 0.99).abs() < 1e-12);
    }
}

#[test]
fn f3c_refusals_leave_columns_elastic_with_warnings() {
    // 1. Non-rectangle section (Concrete Circle)
    let text_circ = format!(
        "{HEADER}{NL_MATERIALS}\
$ FRAME SECTIONS
  FRAMESECTION  \"CC500\"  MATERIAL \"C24\"  SHAPE \"Concrete Circle\"  D 0.5
$ FRAME HINGE PROPERTIES
  HINGE \"FPMM\"  DOF \"FiberPM2M3\"  FROMSECTION \"Yes\"  HINGELENGTH 0.25
$ POINT COORDINATES
  POINT \"1\"  0 0
$ LINE CONNECTIVITIES
  LINE \"C1\"  COLUMN  \"1\"  \"1\"  1
$ POINT ASSIGNS
  POINTASSIGN  \"1\"  \"Base\"  RESTRAINT \"UX UY UZ RX RY RZ\"
$ LINE ASSIGNS
  LINEASSIGN  \"C1\"  \"L1\"  SECTION \"CC500\"
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN \"C1\"  \"L1\"  HINGEDISTRTYPE \"User Defined\"
  HINGEASSIGN \"C1\"  \"L1\"  HINGEPROP \"FPMM\"  LOCATIONTYPE \"RelDist\"  RDISTANCE 0.05  LENGTHOWTYPE \"None\"
$ END OF MODEL FILE
"
    );
    let (m1, r1) = import_etabs(&text_circ).expect("import circle");
    assert!(m1.hinge_rules.is_empty());
    assert!(m1.frames[0].hinges.is_empty());
    assert!(r1
        .not_converted
        .iter()
        .any(|d| d.rule == "hinge-prop.fiber-frame.no-section"));

    // 2. Rectangle section without CONCRETESECTION bars
    let text_nobars = format!(
        "{HEADER}{NL_MATERIALS}\
$ FRAME SECTIONS
  FRAMESECTION  \"C500\"  MATERIAL \"C24\"  SHAPE \"Concrete Rectangular\"  D 0.5  B 0.5
$ FRAME HINGE PROPERTIES
  HINGE \"FPMM\"  DOF \"FiberPM2M3\"  FROMSECTION \"Yes\"  HINGELENGTH 0.25
{ONE_COL_GEO}\
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN \"C1\"  \"L1\"  HINGEDISTRTYPE \"User Defined\"
  HINGEASSIGN \"C1\"  \"L1\"  HINGEPROP \"FPMM\"  LOCATIONTYPE \"RelDist\"  RDISTANCE 0.05  LENGTHOWTYPE \"None\"
$ END OF MODEL FILE
"
    );
    let (m2, r2) = import_etabs(&text_nobars).expect("import no bars");
    assert!(m2.hinge_rules.is_empty());
    assert!(m2.frames[0].hinges.is_empty());
    assert!(r2
        .not_converted
        .iter()
        .any(|d| d.rule == "hinge-prop.fiber-frame.no-section"));

    // 3. Concrete material without nonlinear curve (rebar has nonlinear curve)
    let text_nocurve = format!(
        "{HEADER}\
$ MATERIAL PROPERTIES
  MATERIAL  \"C24\"    TYPE \"Concrete\"    WEIGHTPERVOLUME 24
  MATERIAL  \"C24\"    SYMTYPE \"Isotropic\"  E 24000000  U 0.2
  MATERIAL  \"C24\"    FC 24000
  MATERIAL  \"SD500\"  TYPE \"Rebar\"       WEIGHTPERVOLUME 77
  MATERIAL  \"SD500\"  SYMTYPE \"Isotropic\"  E 200000000  U 0.3
  MATERIAL  \"SD500\"  FY 500000  FU 600000
  MATERIAL  \"SD500\"  HYSTYPE \"Kinematic\"  SSTYPE \"Simple\"  STRAINATHARDENING 0.01  STRAINATULTIMATE 0.09  FINALSLOPE -0.1
{RECT_COL_SEC}\
$ FRAME HINGE PROPERTIES
  HINGE \"FPMM\"  DOF \"FiberPM2M3\"  FROMSECTION \"Yes\"  HINGELENGTH 0.25
{ONE_COL_GEO}\
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN \"C1\"  \"L1\"  HINGEDISTRTYPE \"User Defined\"
  HINGEASSIGN \"C1\"  \"L1\"  HINGEPROP \"FPMM\"  LOCATIONTYPE \"RelDist\"  RDISTANCE 0.05  LENGTHOWTYPE \"None\"
$ END OF MODEL FILE
"
    );
    let (m3, r3) = import_etabs(&text_nocurve).expect("import no curve");
    assert!(m3.hinge_rules.is_empty());
    assert!(m3.frames[0].hinges.is_empty());
    assert!(r3
        .not_converted
        .iter()
        .any(|d| d.rule == "hinge-prop.fiber-frame.no-curve"));
    assert!(r3
        .warnings
        .iter()
        .any(|w| w.rule == "hinge-prop.fiber-frame.no-curve"));

    // 4. Listed FiberPM2M3 with material lacking nonlinear curve
    let text_listed_nocurve = format!(
        "{HEADER}\
$ MATERIAL PROPERTIES
  MATERIAL  \"C24\"    TYPE \"Concrete\"    WEIGHTPERVOLUME 24
  MATERIAL  \"C24\"    SYMTYPE \"Isotropic\"  E 24000000  U 0.2
  MATERIAL  \"C24\"    FC 24000
{RECT_COL_SEC}\
$ FRAME HINGE PROPERTIES
  HINGE \"FF_LIST\"  DOF \"FiberPM2M3\"  FROMSECTION \"No\"  HINGELENGTH 0.25
  HINGE \"FF_LIST\"  FIBERDATA AREA 0.125 COORD2 0.125 COORD3 0.125 MATERIAL \"C24\"  SSCURVE \"SSC1\"
{ONE_COL_GEO}\
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN \"C1\"  \"L1\"  HINGEDISTRTYPE \"User Defined\"
  HINGEASSIGN \"C1\"  \"L1\"  HINGEPROP \"FF_LIST\"  LOCATIONTYPE \"RelDist\"  RDISTANCE 0.05  LENGTHOWTYPE \"None\"
$ END OF MODEL FILE
"
    );
    let (m4, r4) = import_etabs(&text_listed_nocurve).expect("import listed no curve");
    assert!(m4.hinge_properties.is_empty());
    assert!(m4.frames[0].hinges.is_empty());
    assert!(r4
        .not_converted
        .iter()
        .any(|d| d.rule == "hinge-prop.fiber-frame.no-curve"));
}

#[test]
fn f3e_damping_note_when_source_uses_tangent_and_history_does_not() {
    let make = |opt_line: &str| {
        format!(
            "{HEADER}{NL_MATERIALS}{RECT_COL_SEC}\
$ FRAME HINGE PROPERTIES
  HINGE \"FPMM\"  DOF \"FiberPM2M3\"  FROMSECTION \"Yes\"  HINGELENGTH 0.25
{ONE_COL_GEO}\
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN \"C1\"  \"L1\"  HINGEDISTRTYPE \"User Defined\"
  HINGEASSIGN \"C1\"  \"L1\"  HINGEPROP \"FPMM\"  LOCATIONTYPE \"RelDist\"  RDISTANCE 0.05  LENGTHOWTYPE \"None\"
$ ANALYSIS OPTIONS
  {opt_line}
$ FUNCTIONS
  FUNCTION \"RAMP\"  FUNCTYPE \"HISTORY\"  HISTTYPE \"USER\"
  FUNCTION \"RAMP\"  TIMEVAL \"0 0 1 1\"
$ LOAD CASES
  LOADCASE \"EQ1\"  TYPE \"Nonlinear Direct Integration History\"  INITCOND \"NONE\"
  LOADCASE \"EQ1\"  NUMBEROUTPUTSTEPS 10  OUTPUTSTEPSIZE 0.01
  LOADCASE \"EQ1\"  PRODAMPTYPE \"Direct\"  MASSCOEFF 0.1  STIFFCOEFF 0.001
  LOADCASE \"EQ1\"  ACCEL \"U1\"  FUNC \"RAMP\"  SF 1
$ END OF MODEL FILE
"
        )
    };
    let fibers_of = |m: &osab_solver::model::Model| {
        m.history_cases[0]
            .damping
            .as_ref()
            .and_then(|d| d.rayleigh.as_ref())
            .and_then(|r| r.fibers)
    };

    // "KO" (initial stiffness) writes "fibers": "initial" and emits no damping note.
    let (m_ko, r_ko) = import_etabs(&make(
        "MODELHINGESINLINKS \"Yes\"  HINGEDAMPINGOPTION \"KO\"",
    ))
    .expect("import KO");
    assert_eq!(
        fibers_of(&m_ko),
        Some(osab_solver::model::history::FiberDamping::Initial)
    );
    assert!(
        !r_ko
            .notes
            .iter()
            .any(|n| n.contains("damping.rayleigh.fibers")),
        "unexpected tangent damping note for KO: {:?}",
        r_ko.notes
    );

    // "KT", "K0" (digit zero, read as "KT" by source), and missing option leave `fibers` omitted
    // and emit no damping note (missing fibers defaults to tangent for fiber-frame hinges).
    for (label, opt_line) in [
        (
            "KT",
            "MODELHINGESINLINKS \"Yes\"  HINGEDAMPINGOPTION \"KT\"",
        ),
        (
            "K0",
            "MODELHINGESINLINKS \"Yes\"  HINGEDAMPINGOPTION \"K0\"",
        ),
        ("missing", "MODELHINGESINLINKS \"Yes\""),
    ] {
        let (m, r) = import_etabs(&make(opt_line)).expect(label);
        assert_eq!(
            fibers_of(&m),
            None,
            "{label}: expected damping.rayleigh.fibers to remain omitted"
        );
        assert!(
            !r.notes
                .iter()
                .any(|n| n.contains("damping.rayleigh.fibers")),
            "{label}: unexpected damping note: {:?}",
            r.notes
        );
    }
}

#[test]
fn f3f_export_lowers_custom_rect_fiber_frame_to_listed_fibers() {
    let text = format!("{HEADER}{NL_MATERIALS}{RECT_COL_SEC}{ONE_COL_GEO}$ END OF MODEL FILE\n");
    let (mut model, _) = import_etabs(&text).expect("base model");
    // Give C24 and SD500 nonlinear curves by importing a small listed hinge first, or directly via JSON.
    let text_with_nl = format!(
        "{HEADER}{NL_MATERIALS}{RECT_COL_SEC}\
$ FRAME HINGE PROPERTIES
  HINGE \"FPMM\"  DOF \"FiberPM2M3\"  FROMSECTION \"Yes\"  HINGELENGTH 0.25
{ONE_COL_GEO}\
$ FRAME HINGE ASSIGNMENTS
  HINGEASSIGN \"C1\"  \"L1\"  HINGEDISTRTYPE \"User Defined\"
  HINGEASSIGN \"C1\"  \"L1\"  HINGEPROP \"FPMM\"  LOCATIONTYPE \"RelDist\"  RDISTANCE 0.05  LENGTHOWTYPE \"None\"
$ END OF MODEL FILE
"
    );
    let (nl_model, _) = import_etabs(&text_with_nl).expect("nl model");
    model.materials = nl_model.materials;
    model.hinge_properties.push(HingeProperty {
        id: Id("CUSTOM_FF".into()),
        kind: Some(HingeKind::FiberFrame),
        behaviour: HingeBehaviour::Backbone,
        actions: vec![HingeDirection::P, HingeDirection::M2, HingeDirection::M3],
        length: Some(0.25),
        section: Some(FiberFrameSection {
            rectangle: Some(FiberFrameRect {
                b: 0.5,
                h: 0.5,
                concrete: Id("C24".into()),
                steel: Id("SD500".into()),
                cover: 0.06,
                bars: FiberFrameBars {
                    area: 3.14159265359e-4,
                    count: [4, 4],
                },
                fibers: Some([4, 4]),
                bars_out_of_concrete: Some(false),
            }),
            fibers: Vec::new(),
        }),
        ..HingeProperty::default()
    });
    model.frames[0].hinges.push(osab_solver::model::FrameHinge {
        property: Id("CUSTOM_FF".into()),
        at: 0.05,
        yield_values: None,
    });
    model.version = Some(model.format_needed());
    validate_model(&model);

    let (exported, exp_report) = export_etabs(&model, &ExportOptions::default());
    assert!(
        exp_report
            .not_written
            .iter()
            .all(|w| w.what == "materials[].nonlinear.from"),
        "not_written: {:?}",
        exp_report.not_written
    );
    assert!(exported.contains("FROMSECTION") && exported.contains("\"No\""));
    assert!(exported.contains("FIBERDATA"));
    let (reimported, _) = import_etabs(&exported).expect("reimport lowered custom rect");
    validate_model(&reimported);
    // 4x4 concrete + 12 steel bars = 28 fibers
    assert_eq!(
        reimported.hinge_properties[0]
            .section
            .as_ref()
            .unwrap()
            .fibers
            .len(),
        28
    );
}
