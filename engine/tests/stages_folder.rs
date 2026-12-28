//! A staged case in the results folder (S1-J): every kind is made and stored at the run, `u.bin`
//! holds the shown displacements, reading every kind back matches the run's values, and replaying
//! a linear case beside it skips solving stages.

use osab_engine::store::{self as folder, Stored};
use osab_solver::later::Kind;
use osab_solver::{Error, Model};
use serde_json::json;

fn wall_and_link_model() -> Model {
    Model::from_json(
        &json!({
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "materials": [{"id": "C", "E": 24e6, "nu": 0.25, "weight": 0.0}],
            "sections": [{"id": "BM", "A": 0.12, "I22": 0.0009, "I33": 0.0016, "J": 0.0012, "As2": 0.1, "As3": 0.1}],
            "area_sections": [{"id": "W", "type": "shell-thin", "material": "C", "thickness": 0.25}],
            "link_properties": [{"id": "LK", "stiffness": {"U1": 10000.0}}],
            "nodes": [
                {"id": "BEAMBASE", "x": -3.0, "y": 0.0, "z": 3.0},
                {"id": "WALLMID", "x": 0.0, "y": 0.0, "z": 3.0},
                {"id": "W1", "x": 0.0, "y": -2.0, "z": 0.0},
                {"id": "W2", "x": 0.0, "y": 2.0, "z": 0.0},
                {"id": "W3", "x": 0.0, "y": 2.0, "z": 3.0},
                {"id": "W4", "x": 0.0, "y": -2.0, "z": 3.0},
                {"id": "LBASE", "x": 3.0, "y": 0.0, "z": 3.0}
            ],
            "supports": [
                {"node": "BEAMBASE", "fix": "fixed"},
                {"node": "W1", "fix": "fixed"},
                {"node": "W2", "fix": "fixed"},
                {"node": "LBASE", "fix": "fixed"}
            ],
            "frames": [{"id": "B1", "type": "frame", "nodes": ["BEAMBASE", "WALLMID"], "material": "C", "section": "BM"}],
            "areas": [{"id": "W1", "nodes": ["W1", "W2", "W3", "W4"], "section": "W"}],
            "links": [{"id": "K1", "type": "linear", "nodes": ["WALLMID", "LBASE"], "property": "LK"}],
            "groups": [
                {"id": "ARM", "frames": ["B1"]},
                {"id": "LATE", "areas": ["W1"], "links": ["K1"]}
            ],
            "load_patterns": [{"id": "P", "node_loads": [{"node": "WALLMID", "fz": -10.0, "fx": 5.0}]}],
            "load_cases": [
                {
                    "id": "BUILD",
                    "nonlinear": {
                        "stages": [
                            {"name": "ARM", "add": [{"group": "ARM"}], "loads": [{"pattern": "P", "on": "all"}]},
                            {"name": "WALL", "add": [{"group": "LATE"}]},
                            {"name": "RELOAD", "loads": [{"pattern": "P", "on": "all"}]}
                        ]
                    }
                },
                {"id": "LIN", "loads": [{"pattern": "P"}]}
            ]
        })
        .to_string(),
    )
    .unwrap()
}

#[test]
fn staged_case_stores_every_kind_and_reads_back_identical() {
    let model = wall_and_link_model();
    let dir = std::env::temp_dir().join(format!("osab_staged_s1j_{}.results", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);

    osab_solver::later::set_at_run(&[]);
    let mut w = folder::RunWriter::create(&dir, &model).unwrap();
    let rest = osab_engine::run_each(&model, None, &mut |c| w.case(&c).map_err(Error::Invalid));
    osab_solver::later::reset_at_run();
    w.finish(&model, rest.unwrap()).unwrap();

    let memory = osab_engine::run(&model).unwrap();
    let want = memory.cases.iter().find(|c| c.id.0 == "BUILD").unwrap();

    let mut stored = Stored::open(&dir).unwrap();
    let build = stored.cases().iter().position(|e| e.id == "BUILD").unwrap();
    let lin = stored.cases().iter().position(|e| e.id == "LIN").unwrap();

    // Every kind of BUILD was stored at the run even though at_run was empty.
    for kind in [Kind::Frames, Kind::Shells, Kind::Stories, Kind::Piers] {
        assert!(stored.stored(build, kind), "BUILD must store {kind:?}");
    }
    assert!(!stored.stored(lin, Kind::Frames));

    let primary = folder::get(&mut stored, build, Kind::Primary).unwrap();
    let frames = folder::get(&mut stored, build, Kind::Frames).unwrap();
    let shells = folder::get(&mut stored, build, Kind::Shells).unwrap();
    let stories = folder::get(&mut stored, build, Kind::Stories).unwrap();
    let piers = folder::get(&mut stored, build, Kind::Piers).unwrap();

    assert_eq!(
        primary["displacements"],
        serde_json::to_value(&want.displacements).unwrap()
    );
    assert_eq!(
        primary["reactions"],
        serde_json::to_value(&want.reactions).unwrap()
    );
    assert_eq!(primary["links"], serde_json::to_value(&want.links).unwrap());
    assert_eq!(
        frames["frames"],
        serde_json::to_value(&want.frames).unwrap()
    );
    assert_eq!(
        shells["shells"],
        serde_json::to_value(&want.shells).unwrap()
    );
    assert_eq!(
        stories["story_forces"],
        serde_json::to_value(&want.story_forces).unwrap()
    );
    assert_eq!(
        piers["pier_forces"],
        serde_json::to_value(&want.pier_forces).unwrap()
    );

    // Asking for LIN's frames triggers a folder replay; BUILD's placeholder lets replay succeed.
    let lin_frames = folder::get(&mut stored, lin, Kind::Frames).unwrap();
    let want_lin = memory.cases.iter().find(|c| c.id.0 == "LIN").unwrap();
    assert_eq!(
        lin_frames["frames"],
        serde_json::to_value(&want_lin.frames).unwrap()
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stages_are_named_in_memory_and_in_the_folder_and_feed_bounds() {
    use osab_solver::results::Step;
    let mut input = serde_json::to_value(wall_and_link_model()).unwrap();
    let n = &mut input["load_cases"][0]["nonlinear"];
    n["save_stages"] = json!("each");
    n["stage_steps"] = json!(4);
    input["load_combinations"] =
        json!([{"id":"ENV","type":"envelope","items":[{"case":"BUILD","scale":2.0}]}]);
    let model = Model::from_json(&input.to_string()).unwrap();
    let memory = osab_engine::run(&model).unwrap();
    let table = &memory.case_steps[0];
    assert_eq!(table.coordinate, "stage");
    assert_eq!(table.stages, ["ARM", "WALL", "RELOAD"]);
    assert_eq!(table.rows.len(), 15);
    let dir =
        std::env::temp_dir().join(format!("osab_staged_steps_{}.results", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut w = folder::RunWriter::create(&dir, &model).unwrap();
    let rest =
        osab_engine::run_each(&model, None, &mut |c| w.case(&c).map_err(Error::Invalid)).unwrap();
    w.finish(&model, rest).unwrap();
    let mut stored = Stored::open(&dir).unwrap();
    let index = stored.entry("BUILD", Some("max")).unwrap();
    let entry = &stored.cases()[index];
    assert_eq!(
        entry.steps.as_ref().unwrap().coordinate,
        folder::Coordinate::Stage
    );
    assert_eq!(entry.stage_names, table.stages);
    assert_eq!(entry.name(), "BUILD (max)");
    let labels = dir
        .join(&entry.steps.as_ref().unwrap().folder)
        .join("steps.json");
    let rows = stored.steps(index).unwrap();
    assert_eq!(rows.len(), 15);
    for (i, row) in rows.iter().enumerate() {
        let mark = &table.rows[i];
        assert_eq!(
            (row.number, row.stage, row.substep, row.level, row.time),
            (mark.number, mark.stage, mark.substep, mark.level, 0.0)
        );
        assert_eq!(
            (row.stage, row.substep),
            ((i / 5 + 1) as u32, (i % 5) as u32)
        );
        let c = memory
            .cases
            .iter()
            .find(|c| c.id.0 == "BUILD" && c.step == Some(Step::Number(i)))
            .unwrap();
        let block = stored
            .snapshot_block(index, i, Kind::Frames)
            .unwrap()
            .unwrap();
        assert_eq!(block["frames"], json!(c.frames));
        let primary = stored
            .snapshot_block(index, i, Kind::Primary)
            .unwrap()
            .unwrap();
        assert_eq!(primary["reactions"], json!(c.reactions));
        assert_eq!(
            stored.snapshot(index, i).unwrap(),
            c.displacements
                .iter()
                .flat_map(|d| d.values.as_array())
                .collect::<Vec<_>>()
        );
        assert!(c.equilibrium.as_ref().unwrap().is_ok());
    }
    for step in [Step::Max, Step::Min] {
        let get = |id: &str| {
            memory
                .cases
                .iter()
                .find(|c| c.id.0 == id && c.step == Some(step))
                .unwrap()
        };
        assert!(get("ENV").stage.is_none());
        let tip = |id: &str| {
            get(id)
                .displacements
                .iter()
                .find(|d| d.node.0 == "WALLMID")
                .unwrap()
                .values
                .uz
        };
        assert_eq!(tip("ENV"), 2. * tip("BUILD"));
        if step == Step::Max {
            assert_eq!(tip("ENV"), 0.);
        } else {
            assert!(tip("ENV") < 0.);
        }
    }
    osab_engine::acceptance::acceptance(&model, &memory).unwrap();
    folder::acceptance(&mut stored).unwrap();
    for damaged in [true, false] {
        if damaged {
            std::fs::write(&labels, b"{").unwrap();
        } else {
            std::fs::remove_file(&labels).unwrap();
        }
        let fallback = Stored::open(&dir).unwrap();
        assert_eq!(
            fallback.cases()[index].stage_names,
            ["stage 1", "stage 2", "stage 3"]
        );
        assert_eq!(fallback.steps(index).unwrap(), rows);
        assert_eq!(
            fallback.snapshot(index, 4).unwrap(),
            stored.snapshot(index, 4).unwrap()
        );
    }
    drop(stored);
    std::fs::remove_dir_all(dir).unwrap();
}
