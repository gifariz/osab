//! Where the extra file's generated loads go when neither the row nor its story names one diaphragm (the real
//! model 07: two towers' floors on one merged story, D1 and D2, 819 rows a step left out), and the text's own
//! joint loads beside them on wind patterns (07's winds 7-11 % over). Generated text in the program's layout.

use osab_convert::extra::Extra;
use osab_convert::{import, ImportOptions, Imported};

const TEXT: &str = r#"$ File extra_places.e2k: generated (kN, m)
$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "23.3.2"
$ CONTROLS
  UNITS  "KN"  "M"  "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1"  HEIGHT 3
  STORY "Base"  ELEV 0
$ DIAPHRAGM NAMES
  DIAPHRAGM "D1"    TYPE RIGID
  DIAPHRAGM "D2"    TYPE RIGID
$ MATERIAL PROPERTIES
  MATERIAL  "C30"    TYPE "Concrete"    WEIGHTPERVOLUME 24
  MATERIAL  "C30"    SYMTYPE "Isotropic"  E 25000000  U 0.2
$ FRAME SECTIONS
  FRAMESECTION  "R"  MATERIAL "C30"  SHAPE "Concrete Rectangular"  D 0.5 B 0.5
$ SLAB PROPERTIES
  SHELLPROP  "SLAB"  PROPTYPE  "Slab"  MATERIAL "C30"  MODELINGTYPE "ShellThin"  SLABTYPE "Slab"  SLABTHICKNESS 0.2
$ WALL PROPERTIES
  SHELLPROP  "WALL"  PROPTYPE  "Wall"  MATERIAL "C30"  MODELINGTYPE "ShellThin"  WALLTHICKNESS 0.2
$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  6 0
  POINT "3"  6 6
  POINT "4"  0 6
  POINT "5"  10 0
  POINT "6"  16 0
  POINT "7"  16 6
  POINT "8"  10 6
$ LINE CONNECTIVITIES
  LINE  "C1"  COLUMN  "1"  "1"  1
  LINE  "C2"  COLUMN  "2"  "2"  1
  LINE  "C3"  COLUMN  "3"  "3"  1
  LINE  "C4"  COLUMN  "4"  "4"  1
  LINE  "C5"  COLUMN  "5"  "5"  1
  LINE  "C6"  COLUMN  "6"  "6"  1
  LINE  "C7"  COLUMN  "7"  "7"  1
  LINE  "C8"  COLUMN  "8"  "8"  1
$ AREA CONNECTIVITIES
  AREA "W1"  PANEL  4  "2"  "5"  "5"  "2"  1  1  0  0
  AREA "F1"  FLOOR  4  "1"  "2"  "3"  "4"  0  0  0  0
  AREA "F2"  FLOOR  4  "5"  "6"  "7"  "8"  0  0  0  0
$ POINT ASSIGNS
  POINTASSIGN  "1"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "2"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "3"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "4"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "5"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "6"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "7"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "8"  "Base"  RESTRAINT "UX UY UZ RX RY RZ"
$ LINE ASSIGNS
  LINEASSIGN  "C1"  "L1"  SECTION "R"
  LINEASSIGN  "C2"  "L1"  SECTION "R"
  LINEASSIGN  "C3"  "L1"  SECTION "R"
  LINEASSIGN  "C4"  "L1"  SECTION "R"
  LINEASSIGN  "C5"  "L1"  SECTION "R"
  LINEASSIGN  "C6"  "L1"  SECTION "R"
  LINEASSIGN  "C7"  "L1"  SECTION "R"
  LINEASSIGN  "C8"  "L1"  SECTION "R"
$ AREA ASSIGNS
  AREAASSIGN  "F1"  "L1"  SECTION "SLAB"  DIAPH  "D1"
  AREAASSIGN  "F2"  "L1"  SECTION "SLAB"  DIAPH  "D2"
  AREAASSIGN  "W1"  "L1"  SECTION "WALL"
$ LOAD PATTERNS
  LOADPATTERN "E"  TYPE  "Seismic"  SELFWEIGHT  0
  LOADPATTERN "W"  TYPE  "Wind"  SELFWEIGHT  0
  LOADPATTERN "WS"  TYPE  "Wind"  SELFWEIGHT  0
  SEISMIC "E"  "IS1893 2002"    DIR "X"  TOPSTORY "L1"    BOTTOMSTORY "Base"   PERIODTYPE "USER"   USERT 0.65  Z 0.24  I 1  S "II"    R 5
  WIND "W"  "EUROCODE1 2005"  EXPOSUREFROM "DIAPHRAGMS"    WINDWARDCP 0.8  LEEWARDCP 0.5  TOPSTORY "L1"  BOTTOMSTORY "Base"  VB 28  TERRAIN "II"    ORO 1  K11 1  CSCD 1  RHO 1.25
  WIND "WS"  "EUROCODE1 2005"  EXPOSUREFROM "DIAPHRAGMS"    WINDWARDCP 0.8  LEEWARDCP 0.5  TOPSTORY "L1"  BOTTOMSTORY "Base"  VB 28  TERRAIN "II"    ORO 1  K11 1  CSCD 1  RHO 1.25
$ POINT OBJECT LOADS
  POINTLOAD  "3"  "L1"  TYPE "FORCE"  LC "W"  FX 10  MY 4
  POINTLOAD  "4"  "L1"  TYPE "FORCE"  LC "W"  FX 6
  POINTLOAD  "3"  "L1"  TYPE "FORCE"  LC "WS"  FX 10  MY 4
$ LOAD CASES
  LOADCASE "E"  TYPE  "Linear Static"  INITCOND  "NONE"
  LOADCASE "E"  LOADPAT  "E"  SF  1
  LOADCASE "W"  TYPE  "Linear Static"  INITCOND  "NONE"
  LOADCASE "W"  LOADPAT  "W"  SF  1
  LOADCASE "WS"  TYPE  "Linear Static"  INITCOND  "NONE"
  LOADCASE "WS"  LOADPAT  "WS"  SF  1
$ LOG
  STARTCOMMENTS
generated
  END
$ END OF MODEL FILE
"#;

/// The extra file: on E, a load inside floor F1 (D1), one inside F2 (D2), one on F1's edge, one on the wall's top
/// between joints 2 and 5 (a third of the way); on W (one step), the text's joint load at 3 held in the
/// generated loads (as in 07) and a generated load at 4 that is not the text's; on WS (two steps) a generated
/// load per step.
const EXTRA: &str = r#"{"format": "osab-extra", "version": 1, "units": "kN m", "patterns": [
  {"name": "E", "type": "Seismic", "code": "IS1893 2002", "steps": 1, "loads": [
    {"step": 1, "story": "L1", "x": 3, "y": 3, "z": 3, "fx": 10},
    {"step": 1, "story": "L1", "x": 13, "y": 3, "z": 3, "fx": 20},
    {"step": 1, "story": "L1", "x": 6, "y": 3, "z": 3, "fx": 1},
    {"step": 1, "story": "L1", "x": 7.3333333333333333, "y": 0, "z": 3, "fx": 3, "fy": 6}]},
  {"name": "W", "type": "Wind", "code": "EUROCODE1 2005", "steps": 1, "loads": [
    {"step": 1, "joint": "3", "story": "L1", "x": 6, "y": 6, "z": 3, "fx": 10, "my": 4},
    {"step": 1, "joint": "4", "story": "L1", "x": 0, "y": 6, "z": 3, "fx": 5},
    {"step": 1, "joint": "1", "story": "L1", "x": 0, "y": 0, "z": 3, "fx": 2}]},
  {"name": "WS", "type": "Wind", "code": "EUROCODE1 2005", "steps": 2, "loads": [
    {"step": 1, "joint": "1", "story": "L1", "x": 0, "y": 0, "z": 3, "fx": 2},
    {"step": 2, "joint": "1", "story": "L1", "x": 0, "y": 0, "z": 3, "fy": 3}]}]}"#;

fn imported() -> Imported {
    let i = import(
        TEXT,
        &ImportOptions {
            extra: Some(Extra::from_json(EXTRA).unwrap()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(i.report.unknown.is_empty(), "{}", i.report.text());
    i
}

fn base(i: &Imported, case: &str, step: Option<usize>) -> [f64; 6] {
    let r = osab_engine::run(&i.model).unwrap_or_else(|e| panic!("{e}"));
    r.case_step(
        &osab_solver::Id(case.into()),
        step.map(osab_solver::results::Step::Number),
    )
    .unwrap()
    .base_reaction
    .unwrap()
}

/// A story of two diaphragms: a load inside a floor (or on its edge) goes to that floor's diaphragm; one at a
/// point of no floor on an edge between two joints of the story (a wall's mesh point at the floor's height) is
/// shared to the edge's ends by distance. None is left out, and the base reaction is the loads' sum.
#[test]
fn generated_loads_on_a_story_of_two_diaphragms_go_to_the_floor_under_them() {
    let i = imported();
    assert!(
        !i.report
            .not_converted
            .iter()
            .any(|d| d.rule == "extra.load.unplaced"),
        "{}",
        i.report.text()
    );
    let p = i
        .model
        .load_patterns
        .iter()
        .find(|p| p.id.0 == "E")
        .unwrap();
    let on = |d: &str| -> f64 {
        p.wind_loads
            .iter()
            .filter(|w| w.diaphragm.0 == d)
            .map(|w| w.fx)
            .sum()
    };
    assert_eq!((on("D1"), on("D2")), (11.0, 20.0));
    // The wall's: 2/3 at joint 2, 1/3 at joint 5, each with the same share of both components.
    let mut shares: Vec<(f64, f64)> = p.node_loads.iter().map(|l| (l.fx, l.fy)).collect();
    shares.sort_by(|a, b| a.0.total_cmp(&b.0));
    assert_eq!(p.node_loads.len(), 2);
    assert!((shares[0].0 - 1.0).abs() < 1e-12 && (shares[0].1 - 2.0).abs() < 1e-12);
    assert!((shares[1].0 - 2.0).abs() < 1e-12 && (shares[1].1 - 4.0).abs() < 1e-12);
    let r = base(&i, "E", None);
    assert!(
        (r[0] + 34.0).abs() < 1e-9 && (r[1] + 6.0).abs() < 1e-9,
        "{r:?}"
    );
}

/// The text's own joint loads on wind patterns: on a single-step one, a load the generated loads hold already
/// (the same values at the same joint) is left out once, and one they do not hold is kept; on one of several
/// steps all are left out (the program applies none: 07's 12-step winds).
#[test]
fn the_texts_own_joint_loads_on_wind_patterns() {
    let i = imported();
    let p = |id: &str| i.model.load_patterns.iter().find(|p| p.id.0 == id).unwrap();
    // W: the generated 10 at 3, 5 at 4 and 2 at 1, and the text's 6 at 4; its 10 at 3 is held already.
    let r = base(&i, "W", None);
    assert!((r[0] + 23.0).abs() < 1e-9, "{r:?}");
    assert_eq!(p("W").node_loads.len(), 4);
    assert!(i
        .report
        .ignored
        .iter()
        .any(|g| g.rule == "extra.own-loads.in-rows" && g.count == 1));
    // WS: only the generated loads, step by step.
    assert!(p("WS").node_loads.iter().all(|l| l.step > 0));
    assert!(i
        .report
        .not_converted
        .iter()
        .any(|d| d.rule == "extra.wind.own-loads" && d.objects.iter().any(|o| o == "WS")));
    assert!((base(&i, "WS", Some(1))[0] + 2.0).abs() < 1e-9);
    assert!((base(&i, "WS", Some(2))[1] + 3.0).abs() < 1e-9);
}
