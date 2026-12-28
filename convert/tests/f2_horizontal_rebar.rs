//! HORZREBARRATIO on walls imports as a data-only V2 capacity entry (one per distinct
//! ratio, assigned beside the wall's fiber hinge), reports a plain note without warning, and
//! round-trips through ETABS text export.

use osab_convert::{export, import, ExportOptions, Format, ImportOptions};
use osab_solver::model::{HingeBehaviour, HingeDirection, HingeKind};

const F2_WALL_HORZ: &str = r#"$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "23.3.2"

$ CONTROLS
  UNITS  "KN"  "M"  "C"

$ STORIES - IN SEQUENCE FROM TOP
  STORY "L2"  HEIGHT 3
  STORY "L1"  HEIGHT 3
  STORY "Base"  ELEV 0

$ MATERIAL PROPERTIES
  MATERIAL  "C30"  TYPE "Concrete"  WEIGHTPERVOLUME 0
  MATERIAL  "C30"  SYMTYPE "Isotropic"  E 30000000  U 0.2
  MATERIAL  "C30"  FC 30000
  MATERIAL  "C30"  HYSTYPE "Concrete"  ENERGYDEGFACT 0  SSTYPE "Mander"  STRAINATFC 0.002 STRAINATULTIMATE 0.006 FINALSLOPE -0.1
  MATERIAL  "R400"  TYPE "Rebar"  WEIGHTPERVOLUME 0
  MATERIAL  "R400"  SYMTYPE "Uniaxial"  E 200000000
  MATERIAL  "R400"  FY 400000  FU 520000
  MATERIAL  "R400"  HYSTYPE "Kinematic"  SSTYPE "Simple"  STRAINATHARDENING 0.01 STRAINATULTIMATE 0.09 FINALSLOPE -0.1

$ WALL PROPERTIES
  SHELLPROP  "W250"  PROPTYPE  "Wall"  MATERIAL "C30"  MODELINGTYPE "ShellThin"  WALLTHICKNESS 0.25

$ FRAME HINGE PROPERTIES
  HINGE  "FW1"  DOF "FiberPM3"
  HINGE  "FW1"  FIBERDATA  COORD2 -0.5  AREA 0.25  MATERIAL "C30"
  HINGE  "FW1"  FIBERDATA  COORD2  0.5  AREA 0.25  MATERIAL "C30"
  HINGE  "FW1"  FIBERDATA  COORD2 -0.8  AREA 0.001 MATERIAL "R400"
  HINGE  "FW1"  FIBERDATA  COORD2  0.8  AREA 0.001 MATERIAL "R400"

$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  2 0
  POINT "3"  4 0

$ AREA CONNECTIVITIES
  AREA "W1"  PANEL  4 "1" "2" "2" "1"  0 0 1 1
  AREA "W2"  PANEL  4 "2" "3" "3" "2"  0 0 1 1

$ AREA ASSIGNS
  AREAASSIGN  "W1"  "L1"  SECTION "W250"  OBJMESHTYPE "NOAUTOMESH"
  AREAASSIGN  "W1"  "L2"  SECTION "W250"  OBJMESHTYPE "NOAUTOMESH"
  AREAASSIGN  "W2"  "L1"  SECTION "W250"  OBJMESHTYPE "NOAUTOMESH"
  AREAWALLHINGEREINF  "W1"  "L1"  HORZREBARRATIO 0.0025
  AREAWALLHINGEREINF  "W1"  "L2"  HORZREBARRATIO 0.0025
  AREAWALLHINGEREINF  "W2"  "L1"  HORZREBARRATIO 0.004

$ AREA HINGE ASSIGNMENTS
  HINGEAREAASSIGN "W1"  "L1"  HINGEPROP "FW1"  SAVEINDIVFIBER "No"
  HINGEAREAASSIGN "W1"  "L2"  HINGEPROP "FW1"  SAVEINDIVFIBER "No"
  HINGEAREAASSIGN "W2"  "L1"  HINGEPROP "FW1"  SAVEINDIVFIBER "No"

$ END OF MODEL FILE
"#;

#[test]
fn f2_horz_rebar_ratio_imports_deduplicated_data_only_v2_and_round_trips() {
    let imported = import(F2_WALL_HORZ, &ImportOptions::default()).expect("import F2");
    assert!(
        imported.report.unknown.is_empty(),
        "unexpected unknowns:\n{}",
        imported.report.text()
    );
    assert!(
        imported.report.warnings.is_empty(),
        "HORZREBARRATIO must not warn:\n{}",
        imported.report.text()
    );
    assert!(
        !imported
            .report
            .not_converted
            .iter()
            .any(|d| d.rule == "area-wall-reinf.shear"),
        "HORZREBARRATIO must not drop as area-wall-reinf.shear:\n{}",
        imported.report.text()
    );
    assert!(
        imported
            .report
            .notes
            .iter()
            .any(|n| n.contains("HORZREBARRATIO")
                && n.contains("kept as data")
                && !n.contains("V2 entry")
                && !n.contains("data-only")),
        "expected plain report note for HORZREBARRATIO kept as data:\n{}",
        imported.report.text()
    );

    let m = &imported.model;
    // Mesh and validate cleanly.
    let meshed = osab_mesh::mesh(m).expect("mesh imported F2 model");
    meshed.model.validate().expect("validate meshed F2 model");

    // One data-only V2 entry per distinct ratio (0.0025 and 0.004 -> 2 entries), beside FW1.
    let horz_props: Vec<_> = m
        .hinge_properties
        .iter()
        .filter(|p| p.behaviour == HingeBehaviour::Capacity)
        .collect();
    assert_eq!(
        horz_props.len(),
        2,
        "expected 2 distinct horizontal ratio entries, got: {horz_props:?}"
    );
    for p in &horz_props {
        assert_eq!(p.effective_kind(), HingeKind::Single);
        assert_eq!(p.direction, HingeDirection::V2);
        assert!(p.capacity.is_none());
        assert!(p.horizontal.is_some());
    }
    assert_eq!(horz_props[0].horizontal, Some(0.0025));
    assert_eq!(horz_props[1].horizontal, Some(0.004));

    // Every wall carries both FW1 and its data-only V2 entry.
    assert_eq!(m.areas.len(), 3);
    for a in &m.areas {
        assert_eq!(
            a.hinges.len(),
            2,
            "area {} must have fiber hinge + data-only V2 entry",
            a.id
        );
        assert_eq!(a.hinges[0].property.0, "FW1");
    }
    // Two walls with 0.0025 share the same property id; one wall has 0.004.
    let n_0025 = m
        .areas
        .iter()
        .filter(|a| a.hinges[1].property.0 == "WALL-V2-HORZ-0.0025")
        .count();
    let n_004 = m
        .areas
        .iter()
        .filter(|a| a.hinges[1].property.0 == "WALL-V2-HORZ-0.004")
        .count();
    assert_eq!(n_0025, 2);
    assert_eq!(n_004, 1);

    // Export writes HORZREBARRATIO back and does not list it in not_written.
    let exported = export(m, Format::Etabs, &ExportOptions::default()).expect("export F2");
    assert!(
        !exported
            .report
            .not_written
            .iter()
            .any(|nw| nw.what.contains("capacity")),
        "data-only horizontal V2 must not be reported in not_written:\n{}",
        exported.report.text()
    );
    assert!(
        exported.text.contains("HORZREBARRATIO  0.0025")
            && exported.text.contains("HORZREBARRATIO  0.004"),
        "exported text must contain HORZREBARRATIO:\n{}",
        exported.text
    );

    // Re-import matches the prepared model's horizontal entries and assignments.
    let re = import(&exported.text, &ImportOptions::default()).expect("reimport F2");
    assert!(
        !re.report
            .warnings
            .iter()
            .any(|w| w.what.contains("HORZREBARRATIO") || w.rule.contains("area-wall-reinf")),
        "re-import must not warn on HORZREBARRATIO:\n{}",
        re.report.text()
    );
    let re_horz: Vec<f64> = re
        .model
        .hinge_properties
        .iter()
        .filter(|p| p.behaviour == HingeBehaviour::Capacity)
        .filter_map(|p| p.horizontal)
        .collect();
    assert_eq!(re_horz, vec![0.0025, 0.004]);
    for a in &re.model.areas {
        assert_eq!(a.hinges.len(), 2);
    }
}
