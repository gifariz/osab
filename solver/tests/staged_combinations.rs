//! A combination gets values from a stopped case, never the stop itself.
use osab_solver::results::combine::values;
use osab_solver::{analyze, Model};
use serde_json::json;

#[test]
fn stopped_stages_in_either_order_supply_only_their_values() {
    for save in ["last", "each"] {
        for first in [true, false] {
            for reverse in [true, false] {
                let mut v = json!({
                    "version":5,"on_instability":"stop",
                    "materials":[{"id":"M","E":24e6,"nu":0.25,"weight":25}],
                    "sections":[{"id":"S","A":0.16,"I22":0.002,"I33":0.002,"J":0.003}],
                    "nodes":[{"id":"A"},{"id":"B","z":3},{"id":"C","z":6}],
                    "supports":[{"node":"A","fix":"fixed"},{"node":"C","fix":["rz"]}],
                    "frames":[{"id":"C1","type":"frame","nodes":["A","B"],"material":"M","section":"S"},
                              {"id":"C2","type":"frame","nodes":["B","C"],"material":"M","section":"S"}],
                    "groups":[{"id":"G1","frames":["C1"]},{"id":"G2","frames":["C2"]}],
                    "load_patterns":[{"id":"P","self_weight":1}],
                    "load_cases":[{"id":"BUILD","nonlinear":{"save_stages":save,"stages":[
                        {"name":"L1","add":[{"group":"G1"}],"loads":[{"pattern":"P","on":"added"}]},
                        {"name":"L2","add":[{"group":"G2"}],"loads":[{"pattern":"P","on":"added"}]},
                        {"name":"L3","remove":[{"group":"G1"}]}]}},{"id":"DEAD","loads":[{"pattern":"P"}]}],
                    "load_combinations":[{"id":"U","type":"linear-add","items":[{"case":"BUILD","scale":1.2},{"case":"DEAD","scale":0.5}]}]
                });
                if first {
                    v["supports"][0]["fix"] = json!(["ux", "uy", "uz", "rx", "rz"]);
                    v["supports"][1]["fix"] = json!(["ux", "uy"]);
                }
                if reverse {
                    v["load_cases"].as_array_mut().unwrap().reverse();
                }
                let r = analyze(&Model::from_json(&v.to_string()).unwrap()).unwrap();
                let dead = values(r.cases.iter().find(|c| c.id.0 == "DEAD").unwrap());
                let sums: Vec<_> = r.cases.iter().filter(|c| c.id.0 == "U").collect();
                assert_eq!(sums.len(), if save == "each" { 2 } else { 1 });
                for sum in sums {
                    let part = r
                        .cases
                        .iter()
                        .find(|c| c.id.0 == "BUILD" && c.step == sum.step)
                        .unwrap();
                    let at = if first { "L1" } else { "L3" };
                    assert!(part.stopped.as_ref().is_some_and(|s| s.contains(at)));
                    assert!(sum.stopped.is_none() && sum.stage.is_none());
                    let actual = values(sum);
                    assert_eq!(dead.len(), actual.len());
                    for ((x, y), z) in values(part).iter().zip(&dead).zip(actual) {
                        if first {
                            assert_eq!(*x, 0.);
                        }
                        assert!((z - (1.2 * x + 0.5 * y)).abs() <= 1e-12);
                    }
                }
            }
        }
    }
}
