//! Whole-height hinges, even with a stored subdivision.
use serde_json::json;

#[test]
fn one_element_and_edge_ties() {
    let mut v = json!({"version":5,"edge_ties":"off",
        "materials":[{"id":"C","E":30000000,"nu":0.2,"nonlinear":{"hysteresis":"concrete","points":[[-0.002,-30000],[0,0],[0.0001,3000]]}},
        {"id":"S","E":200000000,"nu":0.3,"nonlinear":{"hysteresis":"kinematic","points":[[-0.002,-400000],[0,0],[0.002,400000]]}}],
        "sections":[],"area_sections":[{"id":"W","type":"shell-thin","material":"C","thickness":0.25,
        "wall_reinforcement":{"vertical":0.01,"concrete":"C","steel":"S"}}],
        "nodes":[{"id":1},{"id":2,"x":2},{"id":3,"x":2,"z":3},{"id":4,"z":3},{"id":5,"x":1,"z":3}],
        "areas":[{"id":"pier","section":"W","nodes":[1,2,3,4],"mesh":{"size":0.25}}]});
    for i in 0..3 {
        if i == 1 {
            v["areas"][0]["wall_reinforcement"] = json!({"vertical":0.02});
            v["areas"][0]["user_mesh"] =
                json!({"joints":[[0,0,0],[2,0,0],[2,0,3],[0,0,3]],"elements":[[0,1,2],[0,2,3]]});
        }
        if i == 2 {
            v["areas"][0]["wall_reinforcement"] =
                v["area_sections"][0]["wall_reinforcement"].take();
        }
        let m = osab_mesh::mesh(&serde_json::from_value(v.clone()).unwrap())
            .unwrap()
            .model;
        m.validate().unwrap();
        assert_eq!(m.areas.len(), 1);
        assert_eq!(m.areas[0].id.0, "pier");
        assert_eq!(m.edge_constraints.len(), 1);
        assert_eq!(m.edge_constraints[0].node.0, "5");
        if i == 1 {
            assert_eq!(
                m.areas[0].wall_reinforcement.as_ref().unwrap().vertical,
                Some(0.02)
            );
        }
    }
    v["areas"][0]["nodes"] = json!([1, 2, 3]);
    let err = osab_mesh::mesh(&serde_json::from_value(v).unwrap())
        .err()
        .unwrap()
        .to_string();
    assert!(err.contains("pier") && err.contains("rectangle"), "{err}");
}
