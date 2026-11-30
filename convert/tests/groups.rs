//! Repeated groups in one record pair by place, not by order: a group that lacks a key does not take the next
//! group's (`Rec::group_by`). Covers a static case's `LOADPAT ... SF`, a Ritz case's starts with `MAXCYC` (one
//! start not read), and a combination's items.

use osab_convert::{import, ImportOptions};
use serde_json::{json, Value};

const TEXT: &str = r#"$ File groups.e2k
$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "23.3.2"
$ CONTROLS
  UNITS  "KN"  "M"  "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1"  HEIGHT 3
  STORY "Base"  ELEV 0
$ LOAD PATTERNS
  LOADPATTERN "A"  TYPE  "Dead"  SELFWEIGHT  1
  LOADPATTERN "B"  TYPE  "Live"  SELFWEIGHT  0
$ LOAD CASES
  LOADCASE "S"  TYPE  "Linear Static"  INITCOND  "PRESET"
  LOADCASE "S"  LOADPAT  "A"  LOADPAT  "B"  SF  2
  LOADCASE "R"  TYPE  "Modal - Ritz"  MAXMODES  4
  LOADCASE "R"  ACCEL  "UQ"  MAXCYC  3  ACCEL  "UX"  MAXCYC  5  LOADPAT  "A"  MAXCYC  7
$ LOAD COMBINATIONS
  COMBO "C"  TYPE "Linear Add"
  COMBO "C"  LOADCASE "S"  LOADCASE "S"  SF 1.5
$ LOG
  STARTCOMMENTS
groups
  END
$ END OF MODEL FILE
"#;

#[test]
fn a_group_without_a_key_does_not_take_the_next_groups() {
    let i = import(TEXT, &ImportOptions::default()).unwrap();
    assert!(i.report.internal.is_empty(), "{:?}", i.report.internal);
    // The one unknown: the start "UQ" (its MAXCYC goes with it).
    assert_eq!(i.report.unknown.len(), 1, "{}", i.report.text());
    let m: Value = serde_json::to_value(&i.model).unwrap();
    assert_eq!(
        m["load_cases"][0]["loads"],
        json!([{ "pattern": "A", "scale": 1.0 }, { "pattern": "B", "scale": 2.0 }])
    );
    assert_eq!(
        m["modal"]["starts"],
        json!([{ "accel": "UX", "cycles": 5 }, { "pattern": "A", "cycles": 7 }])
    );
    assert_eq!(
        m["load_combinations"][0]["items"],
        json!([{ "case": "S", "scale": 1.0 }, { "case": "S", "scale": 1.5 }])
    );
}
