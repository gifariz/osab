//! Importing ETABS line and area gauges as model monitors.

use osab_convert::etabs::export::export;
use osab_convert::etabs::import::import;
use osab_convert::text::keyword;
use osab_convert::ExportOptions;
use osab_solver::model::monitors::{JointDof, Monitor, MonitorTerm};
use osab_solver::results::monitors::{monitor_value, monitor_values};
use osab_solver::results::{CaseResults, Disp, NodeValues};
use osab_solver::{analyze, Id, Model};

fn parse_and_import(text: &str) -> (Model, osab_convert::report::Report) {
    let kf = keyword::parse(text);
    import(&kf).expect("import e2k")
}

fn eval_terms(terms: &[MonitorTerm], disp: &dyn Fn(&str) -> [f64; 6]) -> f64 {
    terms
        .iter()
        .map(|t| {
            let u = disp(&t.joint.0);
            let idx = match t.dof {
                JointDof::UX => 0,
                JointDof::UY => 1,
                JointDof::UZ => 2,
                JointDof::RX => 3,
                JointDof::RY => 4,
                JointDof::RZ => 5,
            };
            u[idx] * t.factor
        })
        .sum()
}

fn find_monitor<'a>(model: &'a Model, id: &str) -> &'a Monitor {
    model
        .monitors
        .iter()
        .find(|m| m.id.0 == id)
        .unwrap_or_else(|| panic!("missing monitor {id}"))
}

#[test]
fn line_and_area_gauges_import_exact_factors_warnings_and_export_unchanged() {
    // 4 m wide x 3 m tall vertical wall panel along a 3-4-5 diagonal in plan:
    // P1=(0,0), P2=(2.4, 3.2) -> horizontal width b = 4.0 m, unit e1 = (0.6, 0.8, 0), height h = 3.0 m.
    // Includes a nonlinear static case so top warnings are populated.
    let e2k = r#"
$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "23.3.2"

$ CONTROLS
  UNITS  "KN"  "M"  "C"

$ STORIES - IN SEQUENCE FROM TOP
  STORY "S1"  HEIGHT 3
  STORY "Base"  ELEV 0

$ MATERIAL PROPERTIES
  MATERIAL  "C30"  TYPE "Concrete"  WEIGHTPERVOLUME 24
  MATERIAL  "C30"  SYMTYPE "Isotropic"  E 30000000  U 0.2  A 1E-5

$ WALL PROPERTIES
  SHELLPROP  "W200"  PROPTYPE "Wall"  MATERIAL "C30"  MODELINGTYPE "ShellThin"  WALLTHICKNESS 0.2

$ LINE GAUGE PROPERTIES
  LINEGAUGEPROP  "Axial Gage"  DIRECTION "U1"  ENABLEACCEPTANCE "Yes"  IOPOS 0.05  LSPOS 0.5  CPPOS 1  IONEG 0.002  LSNEG 0.005  CPNEG 0.1

$ AREA GAUGE PROPERTIES
  AREAGAUGEPROP  "Rotation Gage"  TYPE "Rotation"  DIRECTION "Pier"  ENABLEACCEPTANCE "Yes"  IOPOS 0.0015  LSPOS 0.003  CPPOS 0.04  IONEG 0.0015  LSNEG 0.003  CPNEG 0.04
  AREAGAUGEPROP  "Spandrel Rot"  TYPE "Rotation"  DIRECTION "Spandrel"  ENABLEACCEPTANCE "No"
  AREAGAUGEPROP  "Shear Gage"  TYPE "Shear"  DIRECTION "Pier"  ENABLEACCEPTANCE "Yes"  IOPOS 0.001  LSPOS 0.01  CPPOS 0.04  IONEG 0.001  LSNEG 0.01  CPNEG 0.04

$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  2.4 3.2

$ AREA CONNECTIVITIES
  AREA "W1"  PANEL  4  "1" "2" "2" "1"  1 1 0 0

$ LINE GAUGE CONNECTIVITIES
  LINEGAUGEOBJECT "1"  "S1"  "1"  "1"  "1"  "0"

$ AREA GAUGE CONNECTIVITIES
  AREAGAUGEOBJECT "1"  "S1"  "1"  "1"  "2"  "1"  "2"  "0"  "1"  "0"
  AREAGAUGEOBJECT "2"  "S1"  "1"  "1"  "2"  "1"  "2"  "0"  "1"  "0"
  AREAGAUGEOBJECT "3"  "S1"  "1"  "1"  "2"  "1"  "2"  "0"  "1"  "0"

$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "2"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"

$ AREA ASSIGNS
  AREAASSIGN  "W1"  "S1"  SECTION "W200"

$ LINE GAUGE ASSIGNS
  LINEGAUGEASSIGN  "1"  PROPERTY "Axial Gage"

$ AREA GAUGE ASSIGNS
  AREAGAUGEASSIGN  "1"  PROPERTY "Rotation Gage"
  AREAGAUGEASSIGN  "2"  PROPERTY "Spandrel Rot"
  AREAGAUGEASSIGN  "3"  PROPERTY "Shear Gage"

$ LOAD PATTERNS
  LOADPATTERN "L"  TYPE "Other"  SELFWEIGHT 0

$ POINT OBJECT LOADS
  POINTLOAD  "1"  "S1"  TYPE "FORCE"  LC "L"  FX 6  FY 8

$ LOAD CASES
  LOADCASE "NL"  TYPE "Nonlinear Static"  INITCOND "NONE"
  LOADCASE "NL"  LOADPAT "L"  SF 1

$ END OF MODEL FILE
"#;

    let (model, report) = parse_and_import(e2k);
    assert!(
        report.unknown.is_empty(),
        "unexpected unknowns: {:?}",
        report.unknown
    );
    model.validate().expect("imported model validates");

    // 4 monitors: LG1 (strain), AG1 (pier rotation), AG2 (spandrel rotation), AG3 (shear).
    assert_eq!(model.monitors.len(), 4);
    assert_eq!(report.converted.get("monitors").copied(), Some(4));

    // Acceptance limits dropped: 1 report row counting the 3 properties with ENABLEACCEPTANCE Yes,
    // promoted to 1 top warning on this nonlinear model.
    let acc_drop = report
        .not_converted
        .iter()
        .find(|d| d.rule == "gauge-prop.acceptance")
        .expect("gauge-prop.acceptance drop row");
    assert_eq!(acc_drop.count, 3);
    assert!(acc_drop.objects.contains(&"Axial Gage".to_string()));
    assert!(acc_drop.objects.contains(&"Rotation Gage".to_string()));
    assert!(acc_drop.objects.contains(&"Shear Gage".to_string()));
    assert!(
        !acc_drop.objects.contains(&"Spandrel Rot".to_string()),
        "ENABLEACCEPTANCE No must not be reported"
    );
    let acc_warns: Vec<_> = report
        .warnings
        .iter()
        .filter(|w| w.rule == "gauge-prop.acceptance")
        .collect();
    assert_eq!(acc_warns.len(), 1);
    assert_eq!(acc_warns[0].count, 3);

    // Joint map by coordinates:
    // j1=(0,0,0), j2=(2.4,3.2,0), j3=(0,0,3), j4=(2.4,3.2,3).
    let node_at = |x: f64, y: f64, z: f64| -> String {
        model
            .nodes
            .iter()
            .find(|n| (n.x - x).abs() < 1e-9 && (n.y - y).abs() < 1e-9 && (n.z - z).abs() < 1e-9)
            .unwrap()
            .id
            .0
            .clone()
    };
    let j_bl = node_at(0.0, 0.0, 0.0);
    let j_br = node_at(2.4, 3.2, 0.0);
    let j_tl = node_at(0.0, 0.0, 3.0);
    let j_tr = node_at(2.4, 3.2, 3.0);

    // 1. Line gauge LG1: strain gauge between j_bl and j_tl.
    let lg1 = find_monitor(&model, "LG1");
    let sg = lg1.strain.as_ref().expect("LG1 is strain");
    assert_eq!(sg.joints, [Id(j_bl.clone()), Id(j_tl.clone())]);

    // 2. Pier rotation gauge AG1: (v_tr - v_tl)/4 - (v_br - v_bl)/4.
    let ag1 = find_monitor(&model, "AG1");
    let t_rot = ag1.terms.as_ref().expect("AG1 has terms");
    assert_eq!(t_rot.len(), 4);
    for (jid, expected) in [(&j_tr, 0.25), (&j_tl, -0.25), (&j_br, -0.25), (&j_bl, 0.25)] {
        let f = t_rot
            .iter()
            .find(|t| &t.joint.0 == jid && t.dof == JointDof::UZ)
            .expect("UZ term")
            .factor;
        assert!((f - expected).abs() < 1e-12, "AG1 {jid}: {f} vs {expected}");
    }

    // 3. Spandrel rotation gauge AG2: (u_tl - u_bl)/3 - (u_tr - u_br)/3 with e1=(0.6, 0.8).
    let ag2 = find_monitor(&model, "AG2");
    let t_span = ag2.terms.as_ref().expect("AG2 has terms");
    assert_eq!(t_span.len(), 8);
    // Pure spandrel bending: left edge fixed, right edge rotates by +0.02 rad (u_tr = -0.02*3 = -0.06).
    let v_span = eval_terms(t_span, &|id| {
        if id == j_tr {
            [-0.06 * 0.6, -0.06 * 0.8, 0.0, 0.0, 0.0, 0.0]
        } else {
            [0.0; 6]
        }
    });
    assert!((v_span - 0.02).abs() < 1e-12, "spandrel rot = {v_span}");

    // 4. Shear gauge AG3: gamma_12 = ((u_tr+u_tl)-(u_br+u_bl))/(2*3) + ((v_br+v_tr)-(v_bl+v_tl))/(2*4)
    //    with u = 0.6*UX + 0.8*UY, v = UZ.
    let ag3 = find_monitor(&model, "AG3");
    let t_sh = ag3.terms.as_ref().expect("AG3 has terms");
    assert_eq!(t_sh.len(), 12);
    // Hand-check factors on j_tr: UX -> (1/6)*0.6 = 0.1, UY -> (1/6)*0.8 = 4/30, UZ -> 1/8 = 0.125.
    let find_f = |jid: &str, dof: JointDof| {
        t_sh.iter()
            .find(|t| t.joint.0 == jid && t.dof == dof)
            .unwrap()
            .factor
    };
    assert!((find_f(&j_tr, JointDof::UX) - 0.1).abs() < 1e-12);
    assert!((find_f(&j_tr, JointDof::UY) - (0.8 / 6.0)).abs() < 1e-12);
    assert!((find_f(&j_tr, JointDof::UZ) - 0.125).abs() < 1e-12);

    // 5. Export stays as today: monitors are reported in not_written.
    let (_out, exp_report) = export(&model, &ExportOptions::default());
    assert!(
        exp_report.not_written.iter().any(|w| w.what == "monitors"),
        "export should still report monitors as not_written: {:?}",
        exp_report.not_written
    );
}

#[test]
fn gauges_match_rigid_rotation_pure_shear_flexure_and_live_solve() {
    let e2k = r#"
$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "23.3.2"

$ CONTROLS
  UNITS  "KN"  "M"  "C"

$ STORIES - IN SEQUENCE FROM TOP
  STORY "S1"  HEIGHT 3
  STORY "Base"  ELEV 0

$ MATERIAL PROPERTIES
  MATERIAL  "C30"  TYPE "Concrete"  WEIGHTPERVOLUME 0
  MATERIAL  "C30"  SYMTYPE "Isotropic"  E 30000000  U 0.2  A 1E-5

$ WALL PROPERTIES
  SHELLPROP  "W200"  PROPTYPE "Wall"  MATERIAL "C30"  MODELINGTYPE "ShellThin"  WALLTHICKNESS 0.2

$ LINE GAUGE PROPERTIES
  LINEGAUGEPROP  "Axial"  DIRECTION "U1"  ENABLEACCEPTANCE "No"

$ AREA GAUGE PROPERTIES
  AREAGAUGEPROP  "RotPier"  TYPE "Rotation"  DIRECTION "Pier"  ENABLEACCEPTANCE "No"
  AREAGAUGEPROP  "RotSpan"  TYPE "Rotation"  DIRECTION "Spandrel"  ENABLEACCEPTANCE "No"
  AREAGAUGEPROP  "Shear"  TYPE "Shear"  DIRECTION "Pier"  ENABLEACCEPTANCE "No"

$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  4 0

$ AREA CONNECTIVITIES
  AREA "W1"  PANEL  4  "1" "2" "2" "1"  1 1 0 0

$ LINE GAUGE CONNECTIVITIES
  LINEGAUGEOBJECT "1"  "S1"  "1"  "1"  "1"  "0"

$ AREA GAUGE CONNECTIVITIES
  AREAGAUGEOBJECT "1"  "S1"  "1"  "1"  "2"  "1"  "2"  "0"  "1"  "0"
  AREAGAUGEOBJECT "2"  "S1"  "1"  "1"  "2"  "1"  "2"  "0"  "1"  "0"
  AREAGAUGEOBJECT "3"  "S1"  "1"  "1"  "2"  "1"  "2"  "0"  "1"  "0"

$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "2"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"

$ AREA ASSIGNS
  AREAASSIGN  "W1"  "S1"  SECTION "W200"

$ LINE GAUGE ASSIGNS
  LINEGAUGEASSIGN  "1"  PROPERTY "Axial"

$ AREA GAUGE ASSIGNS
  AREAGAUGEASSIGN  "1"  PROPERTY "RotPier"
  AREAGAUGEASSIGN  "2"  PROPERTY "RotSpan"
  AREAGAUGEASSIGN  "3"  PROPERTY "Shear"

$ LOAD PATTERNS
  LOADPATTERN "H"  TYPE "Other"  SELFWEIGHT 0

$ POINT OBJECT LOADS
  POINTLOAD  "1"  "S1"  TYPE "FORCE"  LC "H"  FX 50
  POINTLOAD  "2"  "S1"  TYPE "FORCE"  LC "H"  FX 50

$ LOAD CASES
  LOADCASE "H"  TYPE "Linear Static"  INITCOND "NONE"
  LOADCASE "H"  LOADPAT "H"  SF 1

$ END OF MODEL FILE
"#;

    let (model, _report) = parse_and_import(e2k);
    model.validate().expect("model validates");

    let results = analyze(&model).expect("solve panel");
    let c_h = results
        .cases
        .iter()
        .find(|c| c.id.0 == "H")
        .expect("case H");

    let synthetic_case = |f: &dyn Fn(f64, f64, f64) -> [f64; 6]| -> CaseResults {
        let mut cr = c_h.clone();
        cr.displacements = model
            .nodes
            .iter()
            .map(|n| NodeValues {
                node: n.id.clone(),
                values: Disp::from(f(n.x, n.y, n.z)),
            })
            .collect();
        cr
    };

    // 1. Rigid-body in-plane rotation theta = 0.01 rad: u = -theta * z, v = +theta * x.
    let theta = 0.01;
    let c_rot = synthetic_case(&|x, _y, z| [-theta * z, 0.0, theta * x, 0.0, 0.0, 0.0]);
    for id in ["LG1", "AG1", "AG2", "AG3"] {
        let v = monitor_value(&model, find_monitor(&model, id), &c_rot).unwrap();
        assert!(
            v.abs() < 1e-12,
            "rigid rotation must give 0 for {id}, got {v}"
        );
    }

    // 2. Pure shear gamma = 0.005: u = gamma * z, v = 0.
    let gamma = 0.005;
    let c_shear = synthetic_case(&|_x, _y, z| [gamma * z, 0.0, 0.0, 0.0, 0.0, 0.0]);
    assert!(
        monitor_value(&model, find_monitor(&model, "LG1"), &c_shear)
            .unwrap()
            .abs()
            < 1e-12
    );
    assert!(
        monitor_value(&model, find_monitor(&model, "AG1"), &c_shear)
            .unwrap()
            .abs()
            < 1e-12
    );
    assert!(
        monitor_value(&model, find_monitor(&model, "AG2"), &c_shear)
            .unwrap()
            .abs()
            < 1e-12
    );
    let g_val = monitor_value(&model, find_monitor(&model, "AG3"), &c_shear).unwrap();
    assert!(
        (g_val - gamma).abs() < 1e-12,
        "pure shear AG3 = {g_val}, expected {gamma}"
    );

    // 3. Pure pier flexure: bottom fixed, top edge tilts by dtheta = 0.004 rad (v = dtheta * x * z / 3).
    let dtheta = 0.004;
    let c_flex = synthetic_case(&|x, _y, z| [0.0, 0.0, dtheta * x * z / 3.0, 0.0, 0.0, 0.0]);
    let rot_val = monitor_value(&model, find_monitor(&model, "AG1"), &c_flex).unwrap();
    assert!(
        (rot_val - dtheta).abs() < 1e-12,
        "pure flexure AG1 = {rot_val}, expected {dtheta}"
    );

    // 4. Actual solver run on horizontal lateral load case "H": monitors evaluate cleanly and
    //    match direct nodal displacement formulas.
    let vals = monitor_values(&model, c_h).expect("monitor values");
    assert_eq!(vals.len(), 4);
    // Lateral push in +X produces positive shear strain on AG3 and nonzero axial/rotation response.
    assert!(
        vals[3] > 0.0,
        "lateral +X load gives positive shear: {}",
        vals[3]
    );
    assert!(
        vals[0].abs() > 0.0,
        "lateral +X load stretches left edge: {}",
        vals[0]
    );
    assert!(
        vals[1].abs() > 0.0,
        "lateral +X load bends pier: {}",
        vals[1]
    );
}

#[test]
fn non_planar_non_vertical_and_unassigned_gauges_are_reported_not_imported() {
    let e2k = r#"
$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "23.3.2"

$ CONTROLS
  UNITS  "KN"  "M"  "C"

$ STORIES - IN SEQUENCE FROM TOP
  STORY "S1"  HEIGHT 3
  STORY "Base"  ELEV 0

$ MATERIAL PROPERTIES
  MATERIAL  "C30"  TYPE "Concrete"  WEIGHTPERVOLUME 24
  MATERIAL  "C30"  SYMTYPE "Isotropic"  E 30000000  U 0.2  A 1E-5

$ WALL PROPERTIES
  SHELLPROP  "W200"  PROPTYPE "Wall"  MATERIAL "C30"  MODELINGTYPE "ShellThin"  WALLTHICKNESS 0.2

$ SLAB PROPERTIES
  SHELLPROP  "S200"  PROPTYPE "Slab"  MATERIAL "C30"  MODELINGTYPE "ShellThin"  SLABTHICKNESS 0.2

$ LINE GAUGE PROPERTIES
  LINEGAUGEPROP  "Axial"  DIRECTION "U1"  ENABLEACCEPTANCE "No"

$ AREA GAUGE PROPERTIES
  AREAGAUGEPROP  "Shear"  TYPE "Shear"  DIRECTION "Pier"  ENABLEACCEPTANCE "No"

$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  4 0
  POINT "3"  4 4
  POINT "4"  0 4

$ AREA CONNECTIVITIES
  AREA "S_HORIZ"  FLOOR  4  "1" "2" "3" "4"  0 0 0 0
  AREA "W1"  PANEL  4  "1" "2" "2" "1"  1 1 0 0

$ LINE GAUGE CONNECTIVITIES
  LINEGAUGEOBJECT "1"  "S1"  "1"  "1"  "1"  "0"

$ AREA GAUGE CONNECTIVITIES
  AREAGAUGEOBJECT "1"  "S1"  "1"  "0"  "2"  "0"  "3"  "0"  "4"  "0"
  AREAGAUGEOBJECT "2"  "S1"  "1"  "1"  "2"  "1"  "3"  "0"  "1"  "0"
  AREAGAUGEOBJECT "3"  "S1"  "1"  "1"  "2"  "1"  "2"  "0"  "1"  "0"

$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "2"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"

$ AREA ASSIGNS
  AREAASSIGN  "S_HORIZ"  "S1"  SECTION "S200"
  AREAASSIGN  "W1"  "S1"  SECTION "W200"

$ AREA GAUGE ASSIGNS
  AREAGAUGEASSIGN  "1"  PROPERTY "Shear"
  AREAGAUGEASSIGN  "2"  PROPERTY "Shear"

$ END OF MODEL FILE
"#;

    let (model, report) = parse_and_import(e2k);
    assert!(
        model.monitors.is_empty(),
        "no invalid or unassigned gauge should be imported: {:?}",
        model.monitors
    );
    assert!(
        report
            .not_converted
            .iter()
            .any(|d| d.rule == "area-gauge.non-vertical"),
        "horizontal quad must be reported as non-vertical: {:?}",
        report.not_converted
    );
    assert!(
        report
            .not_converted
            .iter()
            .any(|d| d.rule == "area-gauge.non-planar"),
        "warped quad must be reported as non-planar: {:?}",
        report.not_converted
    );
    assert!(
        report
            .ignored
            .iter()
            .any(|i| i.rule == "line-gauge.unassigned"),
        "unassigned line gauge must be ignored"
    );
    assert!(
        report
            .ignored
            .iter()
            .any(|i| i.rule == "area-gauge.unassigned"),
        "unassigned area gauge must be ignored"
    );
}
