//! Multi-tower texts (`convert/src/etabs/towers.rs`): towers whose stories are one set import as one model;
//! others are refused with the reason. Generated two-tower texts in the program's layout (the first story line
//! of a tower names it, objects name their story as "tower-story").

use osab_convert::{import, ImportError, ImportOptions};

/// Two towers A and B; `b_stories` are B's story lines (A has L2 at 7 m, L1 at 3.5 m, Base at 0), `b_story`
/// the story B's column and its assigns name, `b_label` the label of B's column.
fn text(b_stories: &str, b_story: &str, b_label: &str) -> String {
    format!(
        r#"$ File towers.e2k: generated, two towers (kN, m)
$ PROGRAM INFORMATION
  PROGRAM  "ETABS"  VERSION "23.3.2"
$ CONTROLS
  UNITS  "KN"  "M"  "C"
$ TOWERS
  TOWER "A"
  TOWER "B"
$ STORIES - IN SEQUENCE FROM TOP - FOR EACH TOWER
  STORY "L2"  HEIGHT 3.5 TOWER "A"
  STORY "L1"  HEIGHT 3.5
  STORY "Base"  ELEV 0
{b_stories}
$ GRIDS
  GRIDSYSTEM "G1"  TOWER "A"  TYPE "CARTESIAN"  BUBBLESIZE 1.25
  GRID "G1"  LABEL "A"  DIR "X"  COORD 0 VISIBLE "Yes"  BUBBLELOC "End"
$ MATERIAL PROPERTIES
  MATERIAL  "C30"    TYPE "Concrete"    WEIGHTPERVOLUME 24
  MATERIAL  "C30"    SYMTYPE "Isotropic"  E 25000000  U 0.2
$ FRAME SECTIONS
  FRAMESECTION  "R"  MATERIAL "C30"  SHAPE "Concrete Rectangular"  D 0.6 B 0.3
$ POINT COORDINATES
  POINT "1"  0 0
  POINT "2"  20 0
$ LINE CONNECTIVITIES
  LINE  "C1"  COLUMN  "1"  "1"  1
  LINE  "{b_label}"  COLUMN  "2"  "2"  1
$ POINT ASSIGNS
  POINTASSIGN  "1"  "A-Base"  RESTRAINT "UX UY UZ RX RY RZ"
  POINTASSIGN  "2"  "B-Base"  RESTRAINT "UX UY UZ RX RY RZ"
$ LINE ASSIGNS
  LINEASSIGN  "C1"  "A-L1"  SECTION "R"
  LINEASSIGN  "C1"  "A-L2"  SECTION "R"
  LINEASSIGN  "{b_label}"  "{b_story}"  SECTION "R"
$ LOAD PATTERNS
  LOADPATTERN "P"  TYPE  "Other"  SELFWEIGHT  0
$ POINT OBJECT LOADS
  POINTLOAD  "2"  "{b_story}"  TYPE "FORCE"  LC "P"  FX 10
$ LOG
  STARTCOMMENTS
generated
  END
$ END OF MODEL FILE
"#
    )
}

const SAME: &str = r#"  STORY "L2"  HEIGHT 3.5 TOWER "B"
  STORY "L1"  HEIGHT 3.5
  STORY "Base"  ELEV 0"#;

#[test]
fn towers_with_the_same_stories_read_as_one_model() {
    let i = import(&text(SAME, "B-L1", "C2"), &ImportOptions::default()).unwrap();
    let m = &i.model;
    assert!(i.report.unknown.is_empty(), "{}", i.report.text());
    let z: Vec<(String, f64)> = m.stories.iter().map(|s| (s.id.0.clone(), s.z)).collect();
    assert_eq!(
        z,
        [("Base".into(), 0.0), ("L1".into(), 3.5), ("L2".into(), 7.0)]
    );
    // Both towers' columns, supports and the load at B's story.
    assert_eq!(m.frames.len(), 3);
    assert_eq!(m.supports.len(), 2);
    let p = &m.load_patterns[0];
    assert_eq!(p.node_loads.len(), 1);
    let at = m
        .nodes
        .iter()
        .find(|n| n.id == p.node_loads[0].node)
        .unwrap();
    assert_eq!((at.x, at.z), (20.0, 3.5));
    assert!(i.report.notes.iter().any(|n| n
        .starts_with("2 towers read as one model: every tower has the same stories (3 stories)")));
}

#[test]
fn towers_with_other_levels_are_merged_by_elevation() {
    // B: one story of 5 m (a level A lacks) and one at A's 7 m under another name.
    let b = r#"  STORY "T2"  HEIGHT 2 TOWER "B"
  STORY "M"  HEIGHT 5
  STORY "Base"  ELEV 0"#;
    let i = import(&text(b, "B-M", "C2"), &ImportOptions::default()).unwrap();
    let z: Vec<(String, f64)> = i
        .model
        .stories
        .iter()
        .map(|s| (s.id.0.clone(), s.z))
        .collect();
    // A's names where A has the level, B's where only B has it.
    assert_eq!(
        z,
        [
            ("Base".into(), 0.0),
            ("L1".into(), 3.5),
            ("M".into(), 5.0),
            ("L2".into(), 7.0)
        ]
    );
    let c2 = i.model.frames.iter().find(|f| {
        f.id.0 != "C1" && {
            let top = i.model.nodes.iter().find(|n| n.id == f.nodes[1]).unwrap();
            top.x == 20.0
        }
    });
    let top = i
        .model
        .nodes
        .iter()
        .find(|n| n.id == c2.unwrap().nodes[1])
        .unwrap();
    assert_eq!(top.z, 5.0);
    assert!(i
        .report
        .notes
        .iter()
        .any(|n| n.contains("their stories merged by elevation (4 stories)")));
}

fn refused(text: &str) -> String {
    match import(text, &ImportOptions::default()) {
        Err(ImportError::Towers(why)) => why,
        Err(e) => panic!("another error: {e}"),
        Ok(i) => panic!("imported:\n{}", i.report.text()),
    }
}

#[test]
fn towers_that_are_not_one_set_are_refused() {
    // A story name at two elevations.
    let b = r#"  STORY "L1"  HEIGHT 5 TOWER "B"
  STORY "Base"  ELEV 0"#;
    assert!(refused(&text(b, "B-L1", "C2")).contains("story L1 lies at two elevations"));
    // Bases at different elevations.
    let b = r#"  STORY "L2"  HEIGHT 3.5 TOWER "B"
  STORY "L1"  HEIGHT 3.5
  STORY "Base"  ELEV -2"#;
    assert!(refused(&text(b, "B-L1", "C2")).contains("bases lie at different elevations"));
    // Both towers' columns named C1 at L1: they would become one frame.
    assert!(refused(&text(SAME, "B-L1", "C1")).contains("1 in line assigns"));
}
