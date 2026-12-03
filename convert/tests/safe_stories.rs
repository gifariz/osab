//! SAFE export of chosen stories (`--stories`; CONVERTER_PLAN section 5) and its walls: a three-story model,
//! one story or two chosen. Each chosen story's floors and beams, with the columns and walls directly below and
//! above it, their far ends fixed; the rest not written and counted. Walls are chosen by their slope.

use osab_convert::{export, import, safe, ExportError, ExportOptions, Format, ImportOptions};
use osab_solver::model::AreaPropertyType;
use osab_solver::Model;
use serde_json::{json, Value};

/// Stories Base 0, S1 3, S2 6, S3 9 m; four columns a story at the corners of 6 x 6 m; a slab at S1, S2, S3; a
/// wall below S2 along y = 0 (on `wall_section`); a beam at S2 along y = 6 with a load.
fn building(wall_section: &str) -> Model {
    let corners = [(0.0, 0.0), (6.0, 0.0), (6.0, 6.0), (0.0, 6.0)];
    let mut nodes = Vec::new();
    for level in 0..4 {
        for (k, (x, y)) in corners.iter().enumerate() {
            nodes.push(
                json!({ "id": format!("n{level}{k}"), "x": x, "y": y, "z": 3.0 * level as f64 }),
            );
        }
    }
    let mut frames = Vec::new();
    for level in 0..3 {
        for k in 0..4 {
            frames.push(json!({ "id": format!("C{level}{k}"), "type": "frame",
                "nodes": [format!("n{level}{k}"), format!("n{}{k}", level + 1)], "material": "concrete",
                "section": "COL" }));
        }
    }
    frames.push(
        json!({ "id": "B2", "type": "frame", "nodes": ["n22", "n23"], "material": "concrete",
        "section": "COL" }),
    );
    let mut areas = Vec::new();
    let mut area_loads = Vec::new();
    for level in 1..4 {
        let id = format!("F{level}");
        areas.push(json!({ "id": id, "section": "SLAB",
            "nodes": (0..4).map(|k| format!("n{level}{k}")).collect::<Vec<_>>() }));
        area_loads.push(json!({ "area": id, "dir": "Z", "q": -5.0 }));
    }
    areas.push(
        json!({ "id": "W1", "section": wall_section, "nodes": ["n10", "n11", "n21", "n20"] }),
    );
    let model = json!({
        "title": "three stories",
        "units": { "force": "kN", "length": "m" },
        "materials": [{ "id": "concrete", "E": 25e6, "nu": 0.2 }],
        "sections": [{ "id": "COL", "A": 0.16, "I22": 0.002, "I33": 0.002, "J": 0.003, "As2": 0.13,
            "As3": 0.13 }],
        "area_sections": [
            { "id": "SLAB", "type": "shell-thin", "material": "concrete", "thickness": 0.2 },
            { "id": "WALL", "type": "shell-thin", "material": "concrete", "thickness": 0.25 }
        ],
        "stories": [{ "id": "Base", "z": 0.0 }, { "id": "S1", "z": 3.0 }, { "id": "S2", "z": 6.0 },
            { "id": "S3", "z": 9.0 }],
        "nodes": nodes,
        "frames": frames,
        "areas": areas,
        "supports": (0..4).map(|k| json!({ "node": format!("n0{k}"), "fix": "fixed" })).collect::<Vec<_>>(),
        "load_patterns": [{ "id": "DEAD", "type": "dead",
            "area_loads": area_loads,
            "frame_loads": [{ "type": "uniform", "frame": "B2", "dir": "Z", "w": -2.0 }] }],
        "load_cases": [{ "id": "DEAD", "loads": [{ "pattern": "DEAD", "scale": 1.0 }] }]
    });
    serde_json::from_value(model).expect("a model")
}

fn ids<T>(list: &[T], id: impl Fn(&T) -> String) -> Vec<String> {
    let mut v: Vec<String> = list.iter().map(id).collect();
    v.sort();
    v
}

fn count(report: &osab_convert::report::Report, what: &str) -> usize {
    report
        .not_written
        .iter()
        .find(|w| w.what == what)
        .map_or(0, |w| w.count)
}

fn opts(stories: &[&str]) -> ExportOptions {
    ExportOptions {
        stories: stories.iter().map(|s| s.to_string()).collect(),
        ..Default::default()
    }
}

/// The text imports with no unknowns; the model read back has what was written.
fn read_back(model: &Model, o: &ExportOptions) -> Model {
    let e = export(model, Format::Safe, o).expect("an export");
    assert!(e.report.internal.is_empty(), "{:?}", e.report.internal);
    let b = import(&e.text, &ImportOptions::default()).expect("an import");
    assert!(
        b.report.unknown.is_empty(),
        "{}\n{}",
        b.report.text(),
        e.text
    );
    b.model
}

#[test]
fn one_story_with_the_columns_and_walls_below_and_above() {
    let m = building("WALL");
    let o = opts(&["S2"]);
    let (p, report) = safe::export::prepared(&m, &o);
    assert_eq!(
        ids(&p.frames, |f| f.id.0.clone()),
        ["B2", "C10", "C11", "C12", "C13", "C20", "C21", "C22", "C23"]
    );
    assert_eq!(ids(&p.areas, |a| a.id.0.clone()), ["F2", "W1"]);
    // The far ends (S1 and S3) fixed; the base supports go with the base joints.
    let fixed: Vec<String> = ids(&p.supports, |s| s.node.0.clone());
    assert_eq!(
        fixed,
        ["n10", "n11", "n12", "n13", "n30", "n31", "n32", "n33"]
    );
    assert!(p
        .supports
        .iter()
        .all(|s| serde_json::to_value(&s.fix).unwrap() == json!("fixed")));
    // Loads only on what is written.
    let dead = &p.load_patterns[0];
    assert_eq!(ids(&dead.area_loads, |l| l.area.0.clone()), ["F2"]);
    assert_eq!(dead.frame_loads.len(), 1);
    assert_eq!(count(&report, "frames (stories not chosen)"), 4);
    assert_eq!(count(&report, "areas (stories not chosen)"), 2);
    assert_eq!(count(&report, "joints (stories not chosen)"), 4);
    assert_eq!(count(&report, "supports (stories not chosen)"), 4);
    assert_eq!(
        count(&report, "loads (on objects of stories not chosen)"),
        2
    );
    let by_story = report
        .notes
        .iter()
        .find(|n| n.starts_with("not written, by story"))
        .expect("the count by story");
    assert!(
        by_story.contains("Base: 4 joints") && by_story.contains("S1: 4 frames, 1 areas"),
        "{by_story}"
    );
    // The wall (its section has no property type) is a wall by its slope.
    let wall = p.area_sections.iter().find(|s| s.id.0 == "WALL").unwrap();
    assert_eq!(wall.property_type, Some(AreaPropertyType::Wall));
    let back = read_back(&m, &o);
    assert_eq!(back.areas.len(), 2);
    assert_eq!(back.frames.len(), 9);
    assert_eq!(back.supports.len(), 8);
}

#[test]
fn two_stories_in_one_file() {
    let m = building("WALL");
    let (p, report) = safe::export::prepared(&m, &opts(&["S1", "S3"]));
    // Below and above S1, below S3; none above S3. The beam and slab of S2 are not written.
    assert_eq!(p.frames.len(), 12);
    assert!(p.frames.iter().all(|f| f.id.0.starts_with('C')));
    assert_eq!(ids(&p.areas, |a| a.id.0.clone()), ["F1", "F3", "W1"]);
    // The base keeps its supports; S2's joints, the far ends of the columns above S1 and below S3, are fixed.
    assert_eq!(
        ids(&p.supports, |s| s.node.0.clone()),
        ["n00", "n01", "n02", "n03", "n20", "n21", "n22", "n23"]
    );
    assert_eq!(count(&report, "frames (stories not chosen)"), 1);
    assert_eq!(count(&report, "areas (stories not chosen)"), 1);
}

#[test]
fn only_safe_export_validates_the_chosen_stories() {
    let m = building("WALL");
    let options = opts(&["S2", "S9"]);
    assert!(matches!(
        export(&m, Format::Safe, &options),
        Err(ExportError::Story(id)) if id == "S9"
    ));

    let e = export(&m, Format::Etabs, &options).unwrap();
    let back = import(&e.text, &ImportOptions::default()).unwrap().model;
    assert_eq!(
        ids(&back.stories, |s| s.id.0.clone()),
        ["Base", "S1", "S2", "S3"]
    );
    assert_eq!(back.frames.len(), m.frames.len());
    assert_eq!(back.areas.len(), m.areas.len());
}

#[test]
fn etabs_export_reports_ignored_story_selection() {
    let m = building("WALL");
    let all = export(&m, Format::Etabs, &ExportOptions::default()).unwrap();
    let selected = export(&m, Format::Etabs, &opts(&["S1", "S2"])).unwrap();
    assert_eq!(selected.text, all.text);

    let note = "Note: ETABS text export ignores story selection and writes all stories.";
    let report = selected.report.text();
    assert_eq!(
        report.lines().filter(|line| *line == note).count(),
        1,
        "{report}"
    );
    assert!(!all.report.text().contains(note));
}

#[test]
fn walls_by_their_slope_and_a_section_used_by_both() {
    // The wall on the slab's section: the walls get a copy as a wall property.
    let m = building("SLAB");
    let e = export(&m, Format::Safe, &ExportOptions::default()).expect("an export");
    let wall_rows: Vec<&str> = e
        .text
        .lines()
        .skip_while(|l| !l.contains("\"WALL OBJECT CONNECTIVITY\""))
        .skip(1)
        .take_while(|l| !l.trim().is_empty())
        .collect();
    // The program's own name field in this table (measured 2026-11-21).
    assert_eq!(wall_rows.len(), 1, "{}", e.text);
    assert!(
        wall_rows[0].trim_start().starts_with("UniqueName=W1"),
        "{}",
        wall_rows[0]
    );
    assert!(e.text.contains("\"WALL PROPERTY DEFINITIONS - SPECIFIED\""));
    // Read back (the import gives objects new names): the one wall on the copy, the three floors on the slab.
    let back = read_back(&m, &ExportOptions::default());
    let on = |s: &str| back.areas.iter().filter(|a| a.section.0 == s).count();
    assert_eq!((on("SLAB_W"), on("SLAB")), (1, 3));
    let copy: Value = serde_json::to_value(
        back.area_sections
            .iter()
            .find(|s| s.id.0 == "SLAB_W")
            .unwrap(),
    )
    .unwrap();
    assert_eq!(copy["thickness"], json!(0.2));
}
