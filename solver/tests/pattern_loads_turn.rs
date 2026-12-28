//! An export turns frames given from their upper end; the loads of its load patterns have to turn with them.
use osab_solver::model::FrameLoad;

#[test]
fn a_patterns_point_load_turns_with_its_frame() {
    let m: osab_solver::Model = serde_json::from_str(
        r#"{"version":2,"materials":[{"id":"M","E":1e7,"nu":0.2}],
        "sections":[{"id":"S","A":0.1,"I22":0.001,"I33":0.001,"J":0.001}],
        "nodes":[{"id":"1","x":0,"y":0,"z":0},{"id":"2","x":0,"y":0,"z":4}],
        "frames":[{"id":"F","type":"frame","nodes":["2","1"],"material":"M","section":"S"}],
        "supports":[{"node":"1","fix":"fixed"}],
        "load_patterns":[{"id":"P","type":"other","frame_loads":[{"frame":"F","type":"point","dir":"Y","p":5,"at":1.0}]}],
        "load_cases":[{"id":"C","loads":[{"pattern":"P"}],"frame_loads":[{"frame":"F","type":"point","dir":"Y","p":5,"at":1.0}]}]}"#,
    )
    .unwrap();
    let (t, reversed) = m.oriented();
    assert_eq!(reversed.len(), 1);
    let at = |l: &FrameLoad| match l {
        FrameLoad::Point { at, .. } => format!("{at:?}"),
        _ => panic!(),
    };
    let case = at(&t.load_cases[0].frame_loads[0]);
    let pattern = at(&t.load_patterns[0].frame_loads[0]);
    assert_eq!(case, pattern);
}
