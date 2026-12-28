//! Results-folder, fingerprint, and combination tests for large-displacement nonlinear static cases.

use osab_engine::store::fingerprints;
use osab_solver::results::Step;
use osab_solver::Model;
use serde_json::{json, Value};

#[test]
fn large_geometry_changes_case_fingerprint() {
    let make = |geom: &str| {
        let v = json!({
            "version": 5,
            "nodes": [
                {"id": "n1", "x": 0.0, "y": 0.0, "z": 0.0},
                {"id": "n2", "x": 3.0, "y": 0.0, "z": 0.0}
            ],
            "supports": [{"node": "n1", "fix": "fixed"}],
            "materials": [{"id": "m1", "E": 200e6, "nu": 0.3}],
            "sections": [{"id": "s1", "A": 4e-4, "I22": 1.3333e-8, "I33": 1.3333e-8, "J": 2.25e-8}],
            "frames": [{"id": "f1", "type": "frame", "nodes": ["n1", "n2"], "material": "m1", "section": "s1"}],
            "load_patterns": [
                {"id": "P", "type": "dead", "node_loads": [{"node": "n2", "my": 1.0}]}
            ],
            "load_cases": [
                {"id": "LIN", "loads": [{"pattern": "P", "scale": 1.0}]},
                {
                    "id": "L",
                    "loads": [{"pattern": "P", "scale": 1.0}],
                    "nonlinear": {"geometry": geom}
                }
            ]
        });
        Model::from_json(&v.to_string()).unwrap()
    };

    let f_none = fingerprints(&make("none"));
    let f_pd = fingerprints(&make("p-delta"));
    let f_large = fingerprints(&make("large"));
    assert_ne!(f_none.cases.get("L"), f_large.cases.get("L"));
    assert_ne!(f_pd.cases.get("L"), f_large.cases.get("L"));
    assert_eq!(f_none.cases.get("LIN"), f_large.cases.get("LIN"));
}

#[test]
fn large_case_in_linear_add_and_envelope_combinations() {
    let n = 8usize;
    let l_tot = 3.0_f64;
    let e = 200e6_f64;
    let i33 = 1e-5_f64;
    let m_tip = 0.5 * e * i33 / l_tot;
    let nodes: Vec<Value> = (0..=n)
        .map(|k| json!({"id": format!("j{k}"), "x": l_tot * k as f64 / n as f64, "y": 0.0, "z": 0.0}))
        .collect();
    let frames: Vec<Value> = (0..n)
        .map(|k| {
            json!({
                "id": format!("f{k}"),
                "type": "frame",
                "nodes": [format!("j{k}"), format!("j{}", k + 1)],
                "material": "M",
                "section": "S"
            })
        })
        .collect();
    let v = json!({
        "version": 5,
        "materials": [{"id": "M", "E": e, "nu": 0.3}],
        "sections": [{"id": "S", "A": 1e-2, "I22": i33, "I33": i33, "J": 1e-5}],
        "nodes": nodes,
        "supports": [{"node": "j0", "fix": "fixed"}],
        "frames": frames,
        "load_patterns": [
            {"id": "P", "type": "dead", "node_loads": [{"node": format!("j{n}"), "my": m_tip}]},
            {"id": "Q", "type": "live", "node_loads": [{"node": format!("j{n}"), "fz": -0.5}]}
        ],
        "load_cases": [
            {"id": "LIN", "loads": [{"pattern": "Q", "scale": 1.0}]},
            {"id": "L1", "loads": [{"pattern": "P", "scale": 1.0}], "nonlinear": {"geometry": "large"}},
            {"id": "L2", "loads": [{"pattern": "P", "scale": 0.6}], "nonlinear": {"geometry": "large"}}
        ],
        "load_combinations": [
            {
                "id": "ADD",
                "type": "linear-add",
                "items": [
                    {"case": "L1", "scale": 1.2},
                    {"case": "LIN", "scale": 1.0}
                ]
            },
            {
                "id": "ENV",
                "type": "envelope",
                "items": [
                    {"case": "L1", "scale": 1.0},
                    {"case": "L2", "scale": 1.0}
                ]
            }
        ]
    });
    let model = Model::from_json(&v.to_string()).unwrap();
    let res = osab_engine::run(&model).unwrap();

    let lin = res.cases.iter().find(|c| c.id.0 == "LIN").unwrap();
    let l1 = res.cases.iter().find(|c| c.id.0 == "L1").unwrap();
    let l2 = res.cases.iter().find(|c| c.id.0 == "L2").unwrap();
    let add = res.cases.iter().find(|c| c.id.0 == "ADD").unwrap();
    let env_max = res
        .cases
        .iter()
        .find(|c| c.id.0 == "ENV" && c.step == Some(Step::Max))
        .unwrap();
    let env_min = res
        .cases
        .iter()
        .find(|c| c.id.0 == "ENV" && c.step == Some(Step::Min))
        .unwrap();

    // Linear Add: 1.2 L1 + LIN on displacements, reactions, and frame station forces.
    for ((a, b), c) in l1
        .displacements
        .iter()
        .zip(&lin.displacements)
        .zip(&add.displacements)
    {
        for ((va, vb), vc) in a
            .values
            .as_array()
            .into_iter()
            .zip(b.values.as_array())
            .zip(c.values.as_array())
        {
            assert!((vc - (1.2 * va + vb)).abs() <= 1e-12 * (1.0 + vc.abs()));
        }
    }
    for ((a, b), c) in l1.reactions.iter().zip(&lin.reactions).zip(&add.reactions) {
        for ((va, vb), vc) in a
            .values
            .as_array()
            .into_iter()
            .zip(b.values.as_array())
            .zip(c.values.as_array())
        {
            assert!((vc - (1.2 * va + vb)).abs() <= 1e-12 * (1.0 + vc.abs()));
        }
    }
    for ((fa, fb), fc) in l1.frames.iter().zip(&lin.frames).zip(&add.frames) {
        for ((sa, sb), sc) in fa.stations.iter().zip(&fb.stations).zip(&fc.stations) {
            for ((va, vb), vc) in [sa.P, sa.V2, sa.V3, sa.T, sa.M2, sa.M3]
                .into_iter()
                .zip([sb.P, sb.V2, sb.V3, sb.T, sb.M2, sb.M3])
                .zip([sc.P, sc.V2, sc.V3, sc.T, sc.M2, sc.M3])
            {
                assert!((vc - (1.2 * va + vb)).abs() <= 1e-11 * (1.0 + vc.abs()));
            }
        }
    }

    // Envelope of L1 and L2: Max and Min on displacements and frame station forces.
    for (((a, b), hi), lo) in l1
        .displacements
        .iter()
        .zip(&l2.displacements)
        .zip(&env_max.displacements)
        .zip(&env_min.displacements)
    {
        for (((va, vb), vhi), vlo) in a
            .values
            .as_array()
            .into_iter()
            .zip(b.values.as_array())
            .zip(hi.values.as_array())
            .zip(lo.values.as_array())
        {
            assert!((vhi - va.max(vb)).abs() <= 1e-12);
            assert!((vlo - va.min(vb)).abs() <= 1e-12);
        }
    }
    for (((fa, fb), fhi), flo) in l1
        .frames
        .iter()
        .zip(&l2.frames)
        .zip(&env_max.frames)
        .zip(&env_min.frames)
    {
        for (((sa, sb), shi), slo) in fa
            .stations
            .iter()
            .zip(&fb.stations)
            .zip(&fhi.stations)
            .zip(&flo.stations)
        {
            for (((va, vb), vhi), vlo) in [sa.P, sa.V2, sa.V3, sa.T, sa.M2, sa.M3]
                .into_iter()
                .zip([sb.P, sb.V2, sb.V3, sb.T, sb.M2, sb.M3])
                .zip([shi.P, shi.V2, shi.V3, shi.T, shi.M2, shi.M3])
                .zip([slo.P, slo.V2, slo.V3, slo.T, slo.M2, slo.M3])
            {
                assert!((vhi - va.max(vb)).abs() <= 1e-11);
                assert!((vlo - va.min(vb)).abs() <= 1e-11);
            }
        }
    }
}
