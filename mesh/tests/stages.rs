use osab_solver::Model;
use serde_json::{json, Value};
fn drawn() -> Value {
    json!({
    "version":5,"materials":[{"id":"M","E":24000000,"nu":0.25,"weight":25}],
    "sections":[{"id":"S","A":0.16,"I22":0.002,"I33":0.002,"J":0.003}],
    "area_sections":[{"id":"F","type":"shell-thin","material":"M","thickness":0.2}],
    "nodes":[{"id":"1"},{"id":"2","x":2},{"id":"3","x":2,"y":2},{"id":"4","y":2}],
    "frames":[{"id":"B","type":"frame","nodes":["1","2"],"material":"M","section":"S"}],
    "areas":[{"id":"A","nodes":["1","2","3","4"],"section":"F","mesh":{"size":1.0}}],
    "groups":[{"id":"G","frames":["B"]},{"id":"H","areas":["A"]}],
    "load_patterns":[{"id":"P","self_weight":1,"node_loads":[{"node":"1","fx":2}],"frame_loads":[{"type":"point","frame":"B","at":0.25,"dir":"Z","p":2}],"area_loads":[{"area":"A","dir":"Z","q":3}]}],
    "load_cases":[{"id":"BUILD","nonlinear":{"stages":[
    {"name":"L1","add":[{"group":"G"}],"loads":[{"pattern":"P","scale":0.5,"on":{"group":"G"}}]},
    {"name":"L2","add":[{"group":"H"}],"loads":[{"pattern":"P","on":"added"}]}]}}]
    })
}
fn mesh(v: Value) -> Result<Model, String> {
    let m: Model = serde_json::from_value(v).unwrap();
    osab_mesh::mesh(&m)
        .map(|m| m.model)
        .map_err(|e| e.to_string())
}
#[test]
fn pieces_and_filtered_loads() {
    let m = mesh(drawn()).unwrap();
    m.validate().unwrap();
    let json = osab_solver::api::model_to_json(&m);
    let read = Model::from_json(&json).unwrap();
    assert_eq!(
        osab_solver::api::model_to_json(&read.with_patterns().unwrap()),
        json
    );
    let stages = read.load_cases[0].stages();
    let p = stages[0].parts.as_ref().unwrap();
    assert_eq!(p.add[0].frames.len(), 2);
    assert_eq!(p.loads[0].as_ref().unwrap(), &p.add[0]);
    assert_eq!(stages[1].parts.as_ref().unwrap().add[0].areas.len(), 4);
    let loads: Vec<_> = read.stage_loads().collect();
    assert_eq!(loads[0].joints[0].fx, 1.);
    assert_eq!(loads[0].loads.frame_loads.len(), 1);
    assert!(loads[0].loads.area_loads.is_empty());
    assert_eq!(loads[1].loads.area_loads.len(), 4);
    assert!(loads[1].loads.frame_loads.is_empty());
}
fn refuses(v: Value, words: &str) {
    let e = mesh(v).expect_err("mesh should refuse");
    assert!(e.contains(words), "{e} expected {words}")
}
#[test]
fn unsupported_transfer() {
    let mut v = drawn();
    v["sections"][0]["stiff_zone"] = json!(true);
    refuses(v, "stages with automatic stiff zones: not built yet");
    let mut v = drawn();
    v["frames"][0]["section"] = json!("");
    refuses(v, "stage L1: pattern P loads frame B, which has no section");
    let mut v = drawn();
    v["areas"][0]["section"] = json!("");
    refuses(v, "stage L1: pattern P loads area A, which has no section");
    let mut v = drawn();
    v["nodes"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"7","x":5}));
    v["load_patterns"][0]["node_loads"][0]["node"] = json!("7");
    refuses(
        v,
        "stage L1: pattern P loads joint 7, which nothing is connected to",
    );
    let mut v = drawn();
    v["area_sections"][0]["type"] = json!("membrane");
    v["load_cases"][0]["nonlinear"]["stages"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name":"L3","remove":[{"group":"H"}]}));
    refuses(
        v.clone(),
        "stage L3: floor A hands its load to its beams and joints: removing it is not built yet",
    );
    v["load_cases"][0]["nonlinear"]["stages"][0]["add"] = json!([]);
    refuses(
        v,
        "stage L2: floor A carries its load to beam B, which is not there",
    )
}
#[test]
fn fixed_links() {
    let mut v = drawn();
    v["links"] = json!([{"id":"K1","type":"rigid","nodes":["1","2"]}]);
    refuses(
        v.clone(),
        "stage L1: link K1 ties joints 1 and 2 before it is added",
    );
    v["groups"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"K","links":["K1"]}));
    let s = &mut v["load_cases"][0]["nonlinear"]["stages"];
    s[0]["add"]
        .as_array_mut()
        .unwrap()
        .push(json!({"group":"K"}));
    s[1]["remove"] = json!([{"group":"K"}]);
    refuses(
        v,
        "stage L2: link K1 ties joints 1 and 2 after it is removed",
    )
}

#[test]
fn overlap() {
    let mut v = drawn();
    let mut a = v["areas"][0].clone();
    a["id"] = json!("A2");
    v["areas"].as_array_mut().unwrap().push(a);
    refuses(v, "overlap and are not there in the same stages")
}

#[test]
fn reversed_and_split() {
    let mut v = drawn();
    v["areas"] = json!([]);
    v["groups"][1] = json!({"id":"H","frames":["B"]});
    v["load_cases"][0]["nonlinear"]["stages"]
        .as_array_mut()
        .unwrap()
        .truncate(1);
    v["nodes"] = json!([{"id":"1"},{"id":"2","x":3},{"id":"3","x":1,"in_mesh":true},{"id":"4","x":2,"in_mesh":true}]);
    v["load_patterns"][0]["area_loads"] = json!([]);
    v["load_patterns"][0]["frame_loads"]
        .as_array_mut()
        .unwrap()
        .push(json!({"type":"uniform","frame":"B","w":5,"from":0.5,"to":2.25,"dir":"Z"}));
    let forward = mesh(v.clone()).unwrap();
    v["frames"][0]["nodes"] = json!(["2", "1"]);
    let loads = &mut v["load_patterns"][0]["frame_loads"];
    loads[0]["at"] = json!(2.75);
    loads[1]["from"] = json!(0.75);
    loads[1]["to"] = json!(2.5);
    let reversed = mesh(v).unwrap();
    assert_eq!(
        forward.load_cases[0].stages()[0]
            .parts
            .as_ref()
            .unwrap()
            .add[0]
            .frames
            .len(),
        3
    );
    assert_eq!(forward.stage_loads().next(), reversed.stage_loads().next())
}

#[test]
fn cut_floor_and_split_frame_self_weight_and_membrane_floor_transfer() {
    // Remark 8 + Test 22: a Shell floor cut into 4 elements and a frame cut into 2 pieces weigh
    // accurately through mesh + solver; a Membrane floor added in stage 2 on stage-1 beams/columns
    // adds its exact weight to the base reaction.
    let make = |area_type: &str| {
        json!({
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "materials": [{"id": "M", "E": 24e6, "nu": 0.25, "weight": 25.0}],
            "sections": [{"id": "S", "A": 0.16, "I22": 0.002, "I33": 0.002, "J": 0.003}],
            "area_sections": [{"id": "F", "type": area_type, "material": "M", "thickness": 0.2}],
            "nodes": [
                {"id": "B1", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "B2", "x": 2.0, "y": 0.0, "z": 0.0},
                {"id": "B3", "x": 2.0, "y": 2.0, "z": 0.0},
                {"id": "B4", "x": 0.0, "y": 2.0, "z": 0.0},
                {"id": "T1", "x": 0.0, "y": 0.0, "z": 3.0},
                {"id": "T2", "x": 2.0, "y": 0.0, "z": 3.0},
                {"id": "T3", "x": 2.0, "y": 2.0, "z": 3.0},
                {"id": "T4", "x": 0.0, "y": 2.0, "z": 3.0}
            ],
            "supports": [
                {"node": "B1", "fix": "fixed"},
                {"node": "B2", "fix": "fixed"},
                {"node": "B3", "fix": "fixed"},
                {"node": "B4", "fix": "fixed"}
            ],
            "frames": [
                {"id": "C1", "type": "frame", "nodes": ["B1", "T1"], "material": "M", "section": "S"},
                {"id": "C2", "type": "frame", "nodes": ["B2", "T2"], "material": "M", "section": "S"},
                {"id": "C3", "type": "frame", "nodes": ["B3", "T3"], "material": "M", "section": "S"},
                {"id": "C4", "type": "frame", "nodes": ["B4", "T4"], "material": "M", "section": "S"},
                {"id": "BM1", "type": "frame", "nodes": ["T1", "T2"], "material": "M", "section": "S"},
                {"id": "BM2", "type": "frame", "nodes": ["T2", "T3"], "material": "M", "section": "S"},
                {"id": "BM3", "type": "frame", "nodes": ["T3", "T4"], "material": "M", "section": "S"},
                {"id": "BM4", "type": "frame", "nodes": ["T4", "T1"], "material": "M", "section": "S"}
            ],
            "areas": [{"id": "SLAB", "nodes": ["T1", "T2", "T3", "T4"], "section": "F", "mesh": {"size": 1.0}}],
            "groups": [
                {"id": "FRAME", "frames": ["C1", "C2", "C3", "C4", "BM1", "BM2", "BM3", "BM4"]},
                {"id": "FLOOR", "areas": ["SLAB"]}
            ],
            "load_patterns": [{"id": "SW", "self_weight": 1.0}],
            "load_cases": [{
                "id": "BUILD",
                "nonlinear": {
                    "stages": [
                        {"name": "S1", "add": [{"group": "FRAME"}], "loads": [{"pattern": "SW", "on": "added"}]},
                        {"name": "S2", "add": [{"group": "FLOOR"}], "loads": [{"pattern": "SW", "on": "added"}]}
                    ]
                }
            }]
        })
    };
    // With or without beams, every corner is already there when the floor arrives.
    for beams in [false, true] {
        let mut v = make("membrane");
        if !beams {
            v["frames"].as_array_mut().unwrap().truncate(4);
            v["groups"][0]["frames"].as_array_mut().unwrap().truncate(4);
        }
        v["load_cases"][0]["nonlinear"]["save_stages"] = json!("each");
        let res = osab_solver::analyze(&mesh(v).unwrap()).unwrap();
        let vertical = |i: usize| {
            res.cases[i]
                .reactions
                .iter()
                .map(|r| r.values.fz)
                .sum::<f64>()
        };
        assert!((vertical(0) - if beams { 80. } else { 48. }).abs() <= 1e-11);
        assert!((vertical(1) - vertical(0) - 20.).abs() <= 1e-11);
    }
    // Frame weight: 4 cols * (3 * 0.16 * 25 = 12) + 4 beams * (2 * 0.16 * 25 = 8) = 80 kN.
    // Floor weight: 2 * 2 * 0.2 * 25 = 20 kN. Total = 100 kN.
    for kind in ["shell-thin", "membrane"] {
        let am = mesh(make(kind)).unwrap();
        if kind == "shell-thin" {
            assert_eq!(am.areas.len(), 4);
            assert!(am.frames.len() > 8, "beams split by floor mesh");
        }
        let res = osab_solver::analyze(&am).unwrap();
        let rz: f64 = res.cases[0].reactions.iter().map(|r| r.values.fz).sum();
        assert!(
            (rz - 100.0).abs() <= 1e-9,
            "{kind}: expected total base reaction 100.0, got {rz}"
        );
        assert!(res.cases[0].equilibrium.as_ref().unwrap().is_ok());
    }
}

#[test]
fn never_built_note_counts_drawn_objects_not_mesh_elements() {
    let m = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "M", "E": 24e6, "nu": 0.25, "weight": 0.0}],
        "sections": [{"id": "S", "A": 0.16, "I22": 0.002, "I33": 0.002, "J": 0.003}],
        "area_sections": [{"id": "F", "type": "shell-thin", "material": "M", "thickness": 0.2}],
        "nodes": [
            {"id": "B1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "B2", "x": 2.0, "y": 0.0, "z": 0.0},
            {"id": "B3", "x": 2.0, "y": 2.0, "z": 0.0},
            {"id": "B4", "x": 0.0, "y": 2.0, "z": 0.0},
            {"id": "T1", "x": 0.0, "y": 0.0, "z": 3.0},
            {"id": "T2", "x": 2.0, "y": 0.0, "z": 3.0},
            {"id": "T3", "x": 2.0, "y": 2.0, "z": 3.0},
            {"id": "T4", "x": 0.0, "y": 2.0, "z": 3.0}
        ],
        "supports": [
            {"node": "B1", "fix": "fixed"},
            {"node": "B2", "fix": "fixed"},
            {"node": "B3", "fix": "fixed"},
            {"node": "B4", "fix": "fixed"}
        ],
        "frames": [
            {"id": "C1", "type": "frame", "nodes": ["B1", "T1"], "material": "M", "section": "S"},
            {"id": "C2", "type": "frame", "nodes": ["B2", "T2"], "material": "M", "section": "S"},
            {"id": "C3", "type": "frame", "nodes": ["B3", "T3"], "material": "M", "section": "S"},
            {"id": "C4", "type": "frame", "nodes": ["B4", "T4"], "material": "M", "section": "S"},
            {"id": "BM1", "type": "frame", "nodes": ["T1", "T2"], "material": "M", "section": "S"},
            {"id": "BM2", "type": "frame", "nodes": ["T2", "T3"], "material": "M", "section": "S"},
            {"id": "BM3", "type": "frame", "nodes": ["T3", "T4"], "material": "M", "section": "S"},
            {"id": "BM4", "type": "frame", "nodes": ["T4", "T1"], "material": "M", "section": "S"}
        ],
        "areas": [{"id": "SLAB", "nodes": ["T1", "T2", "T3", "T4"], "section": "F", "mesh": {"size": 1.0}}],
        "groups": [{"id": "BUILT", "frames": ["C1", "C2", "C3", "C4", "BM2", "BM3", "BM4"]}],
        "load_cases": [{
            "id": "BUILD",
            "nonlinear": {"stages": [{"name": "S1", "add": [{"group": "BUILT"}]}]}
        }]
    });
    let am = mesh(m).unwrap();
    assert_eq!(am.areas.len(), 4);
    assert!(am.frames.len() > 8, "BM1 split into multiple pieces");
    let res = osab_solver::analyze(&am).unwrap();
    let note = res
        .notes
        .iter()
        .find(|n| n.contains("objects are in no stage"))
        .expect("never-built note");
    assert!(
        note.contains("2 objects are in no stage and are never there (frame BM1, area SLAB)"),
        "expected 2 drawn objects, got: {note}"
    );
}

#[test]
fn change_drop_refuses_membrane_floor() {
    let m = json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "M", "E": 24e6, "nu": 0.25, "weight": 25.0}],
        "sections": [{"id": "S", "A": 0.16, "I22": 0.002, "I33": 0.002, "J": 0.003}],
        "area_sections": [
            {"id": "F1", "type": "membrane", "material": "M", "thickness": 0.15},
            {"id": "F2", "type": "membrane", "material": "M", "thickness": 0.25}
        ],
        "nodes": [
            {"id": "B1", "x": 0.0, "y": 0.0, "z": 0.0},
            {"id": "B2", "x": 2.0, "y": 0.0, "z": 0.0},
            {"id": "B3", "x": 2.0, "y": 2.0, "z": 0.0},
            {"id": "B4", "x": 0.0, "y": 2.0, "z": 0.0},
            {"id": "T1", "x": 0.0, "y": 0.0, "z": 3.0},
            {"id": "T2", "x": 2.0, "y": 0.0, "z": 3.0},
            {"id": "T3", "x": 2.0, "y": 2.0, "z": 3.0},
            {"id": "T4", "x": 0.0, "y": 2.0, "z": 3.0}
        ],
        "supports": [
            {"node": "B1", "fix": "fixed"},
            {"node": "B2", "fix": "fixed"},
            {"node": "B3", "fix": "fixed"},
            {"node": "B4", "fix": "fixed"}
        ],
        "frames": [
            {"id": "C1", "type": "frame", "nodes": ["B1", "T1"], "material": "M", "section": "S"},
            {"id": "C2", "type": "frame", "nodes": ["B2", "T2"], "material": "M", "section": "S"},
            {"id": "C3", "type": "frame", "nodes": ["B3", "T3"], "material": "M", "section": "S"},
            {"id": "C4", "type": "frame", "nodes": ["B4", "T4"], "material": "M", "section": "S"},
            {"id": "BM1", "type": "frame", "nodes": ["T1", "T2"], "material": "M", "section": "S"},
            {"id": "BM2", "type": "frame", "nodes": ["T2", "T3"], "material": "M", "section": "S"},
            {"id": "BM3", "type": "frame", "nodes": ["T3", "T4"], "material": "M", "section": "S"},
            {"id": "BM4", "type": "frame", "nodes": ["T4", "T1"], "material": "M", "section": "S"}
        ],
        "areas": [{"id": "SLAB", "nodes": ["T1", "T2", "T3", "T4"], "section": "F1"}],
        "groups": [
            {"id": "ALL", "frames": ["C1", "C2", "C3", "C4", "BM1", "BM2", "BM3", "BM4"], "areas": ["SLAB"]},
            {"id": "FLOOR", "areas": ["SLAB"]}
        ],
        "load_cases": [{
            "id": "BUILD",
            "nonlinear": {
                "stages": [
                    {"name": "S1", "add": [{"group": "ALL"}]},
                    {"name": "S2", "change": [{"group": "FLOOR", "section": "F2", "loads": "drop"}]}
                ]
            }
        }]
    });
    let err = mesh(m).unwrap_err().to_string();
    assert!(
        err.contains(
            "load case BUILD: stage S2: floor SLAB hands its load to its beams and joints: dropping its loads is not built yet"
        ),
        "unexpected error: {err}"
    );
}

#[test]
fn group_all_through_mesh_matches_twin_bit_for_bit() {
    let build = |groups: Value, group_name: &str| {
        json!({
            "version": 5,
            "units": {"force": "kN", "length": "m"},
            "materials": [{"id": "M", "E": 24e6, "nu": 0.25, "weight": 25.0}],
            "sections": [{"id": "S", "A": 0.16, "I22": 0.002, "I33": 0.002, "J": 0.003}],
            "area_sections": [
                {"id": "W", "type": "shell-thin", "material": "M", "thickness": 0.2},
                {"id": "F", "type": "shell-thin", "material": "M", "thickness": 0.15}
            ],
            "link_properties": [{"id": "LP", "stiffness": {"U1": 10000.0}}],
            "nodes": [
                {"id": "B1", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "B2", "x": 2.0, "y": 0.0, "z": 0.0},
                {"id": "B3", "x": 2.0, "y": 2.0, "z": 0.0},
                {"id": "B4", "x": 0.0, "y": 2.0, "z": 0.0},
                {"id": "T1", "x": 0.0, "y": 0.0, "z": 3.0},
                {"id": "T2", "x": 2.0, "y": 0.0, "z": 3.0},
                {"id": "T3", "x": 2.0, "y": 2.0, "z": 3.0},
                {"id": "T4", "x": 0.0, "y": 2.0, "z": 3.0},
                {"id": "A1", "x": 3.0, "y": 0.0, "z": 3.0}
            ],
            "supports": [
                {"node": "B1", "fix": "fixed"},
                {"node": "B2", "fix": "fixed"},
                {"node": "B3", "fix": "fixed"},
                {"node": "B4", "fix": "fixed"},
                {"node": "A1", "fix": "fixed"}
            ],
            "frames": [
                {"id": "C1", "type": "frame", "nodes": ["B1", "T1"], "material": "M", "section": "S"},
                {"id": "C2", "type": "frame", "nodes": ["B2", "T2"], "material": "M", "section": "S"},
                {"id": "C3", "type": "frame", "nodes": ["B3", "T3"], "material": "M", "section": "S"},
                {"id": "C4", "type": "frame", "nodes": ["B4", "T4"], "material": "M", "section": "S"},
                {"id": "BM1", "type": "frame", "nodes": ["T1", "T2"], "material": "M", "section": "S"},
                {"id": "N1", "type": "frame", "nodes": ["T1", "T3"]}
            ],
            "areas": [
                {"id": "WALL", "nodes": ["B1", "B2", "T2", "T1"], "section": "W", "mesh": {"size": 1.0}},
                {"id": "FLOOR", "nodes": ["T1", "T2", "T3", "T4"], "section": "F", "mesh": {"size": 1.0}}
            ],
            "links": [
                {"id": "K1", "type": "linear", "nodes": ["T2", "A1"], "property": "LP"}
            ],
            "groups": groups,
            "load_patterns": [
                {"id": "P", "self_weight": 1.0, "node_loads": [{"node": "T1", "fx": 10.0}]}
            ],
            "load_cases": [{
                "id": "BUILD",
                "nonlinear": {
                    "save_stages": "each",
                    "stages": [
                        {"name": "S1", "add": [{"group": group_name}]},
                        {"name": "S2", "loads": [{"pattern": "P", "on": {"group": group_name}}]},
                        {"name": "S3", "remove": [{"group": group_name}]}
                    ]
                }
            }]
        })
    };

    let m_all = mesh(build(json!([]), "All")).unwrap();
    let m_twin = mesh(build(
        json!([{
            "id": "EVERY",
            "nodes": ["B1", "B2", "B3", "B4", "T1", "T2", "T3", "T4", "A1"],
            "frames": ["C1", "C2", "C3", "C4", "BM1", "N1"],
            "areas": ["WALL", "FLOOR"],
            "links": ["K1"]
        }]),
        "EVERY",
    ))
    .unwrap();
    let r_all = osab_solver::analyze(&m_all).unwrap();
    let r_twin = osab_solver::analyze(&m_twin).unwrap();
    assert_eq!(
        serde_json::to_string(&r_all.cases).unwrap(),
        serde_json::to_string(&r_twin.cases).unwrap()
    );
    let snaps: Vec<_> = r_all.cases.iter().filter(|c| c.stage.is_some()).collect();
    assert_eq!(snaps.len(), 3);
    assert!(snaps[1].reactions.iter().any(|r| r.values.fz.abs() > 1.0));
    assert!(snaps[2]
        .displacements
        .iter()
        .all(|d| d.values.as_array().iter().all(|&x| x == 0.0)));
    assert!(snaps[2]
        .reactions
        .iter()
        .all(|r| r.values.as_array().iter().all(|&x| x == 0.0)));
    assert!(snaps[2].equilibrium.as_ref().unwrap().is_ok());
}
