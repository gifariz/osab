//! Frame loads the reference program accepts that OSAB's model check refused (the real model 13A: distributed
//! loads with `RDSTART 1 RDEND 1`, over no length). Generated text in the program's layout.

use osab_convert::{import, ImportOptions};

const TEXT: &str = r#"$ File frame_loads.e2k: generated (kN, m)
$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "23.3.2"
$ CONTROLS
  UNITS  "KN"  "M"  "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1"  HEIGHT 3
  STORY "Base"  ELEV 0
$ MATERIAL PROPERTIES
  MATERIAL  "C30"    TYPE "Concrete"    WEIGHTPERVOLUME 24
  MATERIAL  "C30"    SYMTYPE "Isotropic"  E 25000000  U 0.2
$ FRAME SECTIONS
  FRAMESECTION  "R"  MATERIAL "C30"  SHAPE "Concrete Rectangular"  D 0.6 B 0.3
$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  6 0
$ LINE CONNECTIVITIES
  LINE  "C1"  COLUMN  "1"  "1"  1
  LINE  "C2"  COLUMN  "2"  "2"  1
  LINE  "B1"  BEAM  "1"  "2"  0
$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "2"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
$ LINE ASSIGNS
  LINEASSIGN  "C1"  "L1"  SECTION "R"
  LINEASSIGN  "C2"  "L1"  SECTION "R"
  LINEASSIGN  "B1"  "L1"  SECTION "R"
$ LOAD PATTERNS
  LOADPATTERN "DEAD"  TYPE  "Dead"  SELFWEIGHT  0
$ FRAME OBJECT LOADS
  LINELOAD  "B1"  "L1"  TYPE "TRAPF"  DIR "GRAV"  LC "DEAD"  FSTART 10  FEND 10  RDSTART 0  RDEND 1
  LINELOAD  "B1"  "L1"  TYPE "TRAPF"  DIR "GRAV"  LC "DEAD"  FSTART 10  FEND 10  RDSTART 1  RDEND 1
  LINELOAD  "B1"  "L1"  TYPE "UNIFF"  DIR "GRAV"  LC "DEAD"  FVAL 4  RDSTART 0.5  RDEND 0.5
$ LOAD CASES
  LOADCASE "DEAD"  TYPE  "Linear Static"  INITCOND  "NONE"
  LOADCASE "DEAD"  LOADPAT  "DEAD"  SF  1
$ LOG
  STARTCOMMENTS
generated
  END
$ END OF MODEL FILE
"#;

#[test]
fn a_distributed_load_over_no_length_carries_nothing() {
    let i = import(TEXT, &ImportOptions::default()).unwrap();
    assert!(i.report.unknown.is_empty(), "{}", i.report.text());
    let p = &i.model.load_patterns[0];
    assert_eq!(p.frame_loads.len(), 1, "{:?}", p.frame_loads);
    let ignored = i
        .report
        .ignored
        .iter()
        .find(|g| g.rule == "line-load.no-length")
        .expect("counted");
    assert_eq!(ignored.count, 2);
    // The model runs, and carries the one load: 10 kN/m over 6 m.
    let r = osab_engine::run(&i.model).unwrap_or_else(|e| panic!("{e}"));
    let fz = r.cases[0].base_reaction.unwrap()[2];
    assert!((fz - 60.0).abs() < 1e-9, "{fz}");
}

/// A whole-span uniform load the model holds over no length: the program's text writes it as any whole-span load
/// (the real model 13: 2,826 of 3,035 distributed loads, one pattern carrying 34 times the program's load), and
/// only the extra file tells them apart (`frame_loads_no_length`). The rows it names are left out; another of the
/// same frame and pattern with another value stays.
#[test]
fn a_load_the_model_holds_over_no_length_is_left_out() {
    let text = TEXT.replace(
        r#"  LINELOAD  "B1"  "L1"  TYPE "TRAPF"  DIR "GRAV"  LC "DEAD"  FSTART 10  FEND 10  RDSTART 1  RDEND 1"#,
        r#"  LINELOAD  "B1"  "L1"  TYPE "UNIFF"  DIR "GRAV"  LC "DEAD"  FVAL 7
  LINELOAD  "B1"  "L1"  TYPE "UNIFF"  DIR "GRAV"  LC "DEAD"  FVAL 3"#,
    );
    let extra = osab_convert::extra::Extra::from_json(
        r#"{"format": "osab-extra", "version": 1, "units": "kN m", "frame_loads_no_length": [
            {"frame": "B1 ", "story": "L1", "pattern": "DEAD", "value": 7.0},
            {"frame": "B1", "story": "L1", "pattern": "DEAD", "value": 5.0}]}"#,
    )
    .unwrap();
    let with = import(
        &text,
        &ImportOptions {
            extra: Some(extra),
            ..Default::default()
        },
    )
    .unwrap();
    let without = import(&text, &ImportOptions::default()).unwrap();
    // Without the file: the whole-span loads 10, 7 and 3 (the 0.5-0.5 one carries nothing).
    let fz = |i: &osab_convert::Imported| {
        osab_engine::run(&i.model).unwrap().cases[0]
            .base_reaction
            .unwrap()[2]
    };
    assert!((fz(&without) - 6.0 * (10.0 + 7.0 + 3.0)).abs() < 1e-9);
    // With it: the 7 kN/m one goes (the 5 kN/m entry matches no row).
    assert!((fz(&with) - 6.0 * (10.0 + 3.0)).abs() < 1e-9);
    assert!(with
        .report
        .ignored
        .iter()
        .any(|g| g.rule == "line-load.no-length.extra" && g.count == 1));
}
