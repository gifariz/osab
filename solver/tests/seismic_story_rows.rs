//! Code seismic loads given as user story rows (docs/phases/AUTO_LATERAL_STUDY.md, *Story rows for codes OSAB does
//! not have*): a code pattern's joint loads summed per story and diaphragm (Fx, Fy and Mz about a stated point, as
//! the converter reads the reference program's generated loads), plus the loads on joints in no diaphragm as joint
//! loads, give the code pattern's results again: on rigid diaphragms with any rule (statics through the
//! constraint), on semi-rigid ones with `"wind_semi_rigid": "mass-moments"` (by mass, the moment at the joints).
//! The other semi-rigid rules put the eccentricity moment elsewhere and differ.

use osab_solver::model::LoadPattern;
use osab_solver::seismic::{joint_loads, SeismicLoad};
use osab_solver::{analyze, Model, Results};
use serde_json::{json, Value};

/// Tower A (8 x 5 m, columns at x 0, 4, 8 and y 0, 5, two stories, diaphragm DA), tower B (4 x 4 m, one story,
/// DB) and joint E at Story1 on a 3 m cantilever from tower A, in no diaphragm. Joint masses only, unequal and
/// not the same in X and Y at some joints. Code patterns: X, X + e (0.05), Y - e (0.1).
fn building(semi_rigid: bool) -> Value {
    let (mut nodes, mut frames, mut supports, mut masses) = (vec![], vec![], vec![], vec![]);
    let mut col = |id: String, x: f64, y: f64, levels: &[(usize, f64, &str)], k: usize| {
        nodes.push(json!({"id": format!("{id}0"), "x": x, "y": y, "z": 0}));
        supports.push(json!({"node": format!("{id}0"), "fix": "fixed"}));
        let mut below = format!("{id}0");
        for &(s, z, d) in levels {
            let top = format!("{id}{s}");
            nodes.push(json!({"id": top, "x": x, "y": y, "z": z, "diaphragm": d}));
            frames.push(json!({"id": format!("C{top}"), "type": "frame", "nodes": [below, top], "material": "S",
                               "section": format!("S{}", k % 3)}));
            let (mx, my) = (2.0 + (k + s) as f64 * 0.7, 2.0 + (k * s) as f64 * 0.4);
            masses.push(json!({"node": top, "ux": mx, "uy": my, "uz": mx}));
            below = top;
        }
    };
    let a = [(1, 3.5, "DA"), (2, 6.5, "DA")];
    let mut k = 0;
    for (xi, x) in [0.0, 4.0, 8.0].iter().enumerate() {
        for (yi, y) in [0.0, 5.0].iter().enumerate() {
            col(format!("A{xi}{yi}"), *x, *y, &a, k);
            k += 1;
        }
    }
    for (xi, x) in [14.0, 18.0].iter().enumerate() {
        for (yi, y) in [0.0, 4.0].iter().enumerate() {
            col(format!("B{xi}{yi}"), *x, *y, &[(1, 3.5, "DB")], k);
            k += 1;
        }
    }
    let mut beam = |id: String, i: String, j: String| {
        frames.push(
            json!({"id": id, "type": "frame", "nodes": [i, j], "material": "S", "section": "BM"}),
        );
    };
    for s in 1..=2 {
        for yi in 0..2 {
            for xi in 0..2 {
                beam(
                    format!("BX{xi}{yi}{s}"),
                    format!("A{xi}{yi}{s}"),
                    format!("A{}{yi}{s}", xi + 1),
                );
            }
        }
        for xi in 0..3 {
            beam(
                format!("BY{xi}{s}"),
                format!("A{xi}0{s}"),
                format!("A{xi}1{s}"),
            );
        }
    }
    beam("BB0".into(), "B001".into(), "B101".into());
    beam("BB1".into(), "B011".into(), "B111".into());
    beam("BB2".into(), "B001".into(), "B011".into());
    beam("BB3".into(), "B101".into(), "B111".into());
    nodes.push(json!({"id": "E", "x": 11.0, "y": 5.0, "z": 3.5}));
    masses.push(json!({"node": "E", "ux": 1.5, "uy": 1.5, "uz": 1.5}));
    beam("BE".into(), "A211".into(), "E".into());
    let sections: Vec<Value> = (0..3)
        .map(|k| json!({"id": format!("S{k}"), "A": 0.25, "I22": 5e-3 * (k + 1) as f64, "I33": 4e-3 * (k + 2) as f64,
                        "J": 6e-3}))
        .chain([json!({"id": "BM", "A": 0.15, "I22": 1.1e-3, "I33": 3.1e-3, "J": 2.8e-3})])
        .collect();
    let code = |dir: &str, ecc: i8, ratio: f64| {
        json!({"dir": dir, "eccentricity": ecc, "ecc_ratio": ratio, "period": "user", "t": 1.0, "ss": 1.0, "s1": 0.4,
               "tl": 8, "site": "D", "r": 8, "ie": 1})
    };
    let patterns = [
        ("EX", code("X", 0, 0.05)),
        ("EXP", code("X", 1, 0.05)),
        ("EYN", code("Y", -1, 0.1)),
    ];
    json!({
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "S", "E": 25e6, "nu": 0.2}], "sections": sections,
        "nodes": nodes, "frames": frames, "supports": supports, "masses": masses,
        "mass_source": {"elements": false, "joint_masses": true},
        "diaphragms": [{"id": "DA", "semi_rigid": semi_rigid}, {"id": "DB", "semi_rigid": semi_rigid}],
        "stories": [{"id": "Base", "z": 0}, {"id": "Story1", "z": 3.5}, {"id": "Story2", "z": 6.5}],
        "load_patterns": patterns.iter()
            .map(|(id, c)| json!({"id": id, "type": "seismic", "auto": "asce7-16", "seismic": c}))
            .collect::<Vec<_>>(),
    })
}

/// The building with, for every code pattern P, a pattern `P~rows`: P's joint loads summed per story and
/// diaphragm about the point (1, -2) as user seismic rows (`rule` on semi-rigid diaphragms), the loads on joints
/// in no diaphragm as joint loads. One load case per pattern.
fn with_twins(semi_rigid: bool, rule: &str) -> Value {
    let mut m = building(semi_rigid);
    let model = Model::from_json(&m.to_string()).unwrap();
    let groups = osab_solver::diaphragm::groups(&model).unwrap();
    let masses = osab_solver::mass::lumped(&model, &|_, _| Vec::new());
    let (px, py) = (1.0, -2.0);
    let mut twins = Vec::new();
    for p in &model.load_patterns {
        let load = SeismicLoad {
            pattern: p.id.clone(),
            code: p.seismic.clone(),
            spectrum: None,
            scale: 1.0,
            step: 0,
        };
        let (loads, _) = joint_loads(&model, &groups, &masses, &[], &load).unwrap();
        let mut rows: Vec<(usize, [f64; 3])> = Vec::new();
        let mut node_loads = Vec::new();
        for (j, f) in loads {
            let n = &model.nodes[j];
            match groups
                .iter()
                .position(|g| g.joints.contains(&j) || g.mass_only.contains(&j))
            {
                Some(gi) => {
                    let mz = f[5] + (n.x - px) * f[1] - (n.y - py) * f[0];
                    match rows.iter_mut().find(|r| r.0 == gi) {
                        Some(r) => {
                            r.1[0] += f[0];
                            r.1[1] += f[1];
                            r.1[2] += mz;
                        }
                        None => rows.push((gi, [f[0], f[1], mz])),
                    }
                }
                None => node_loads.push(json!({"node": n.id, "fx": f[0], "fy": f[1], "mz": f[5]})),
            }
        }
        assert!(!node_loads.is_empty(), "joint E takes its share");
        let rows: Vec<Value> = rows
            .iter()
            .map(|(gi, [fx, fy, mz])| {
                json!({"story": groups[*gi].story, "diaphragm": groups[*gi].diaphragm, "fx": fx, "fy": fy, "mz": mz,
                       "x": px, "y": py})
            })
            .collect();
        let twin: LoadPattern = serde_json::from_value(json!({
            "id": format!("{}~rows", p.id), "type": "seismic", "auto": "user-seismic", "wind_point": "coordinates",
            "wind_semi_rigid": rule, "wind_loads": rows, "node_loads": node_loads}))
        .unwrap();
        twins.push(twin);
    }
    let all = m["load_patterns"].as_array_mut().unwrap();
    for t in twins {
        all.push(serde_json::to_value(t).unwrap());
    }
    let cases: Vec<Value> = all
        .iter()
        .map(|p| json!({"id": p["id"], "loads": [{"pattern": p["id"]}]}))
        .collect();
    m["load_cases"] = json!(cases);
    m
}

/// The largest difference of any displacement between each code case and its twin, relative to the case's largest
/// displacement.
fn largest_differences(r: &Results) -> Vec<(String, f64)> {
    ["EX", "EXP", "EYN"]
        .iter()
        .map(|p| {
            let (a, b) = (
                r.case(&(*p).into()).unwrap(),
                r.case(&format!("{p}~rows").as_str().into()).unwrap(),
            );
            let scale = a
                .displacements
                .iter()
                .flat_map(|d| d.values.as_array())
                .fold(0.0f64, |m, v| m.max(v.abs()));
            assert!(scale > 1e-6, "{p} moves the building");
            let diff = a
                .displacements
                .iter()
                .flat_map(|d| {
                    let (u, v) = (
                        d.values.as_array(),
                        b.displacement(&d.node).unwrap().as_array(),
                    );
                    (0..6).map(move |k| (u[k] - v[k]).abs())
                })
                .fold(0.0f64, f64::max);
            (p.to_string(), diff / scale)
        })
        .collect()
}

fn run(m: &Value) -> Results {
    let r = analyze(&Model::from_json(&m.to_string()).unwrap()).unwrap();
    for c in &r.cases {
        assert!(c.equilibrium_ok(), "{}", c.id);
    }
    r
}

#[test]
fn code_story_rows_give_the_code_pattern_on_rigid_diaphragms() {
    for rule in ["floor", "mass", "nearest-joint", "mass-moments"] {
        for (p, d) in largest_differences(&run(&with_twins(false, rule))) {
            assert!(d < 1e-9, "{rule} {p}: {d:e}");
        }
    }
}

#[test]
fn code_story_rows_give_the_code_pattern_on_semi_rigid_diaphragms_by_mass_with_joint_moments() {
    for (p, d) in largest_differences(&run(&with_twins(true, "mass-moments"))) {
        assert!(d < 1e-9, "{p}: {d:e}");
    }
    // Spread as a rigid floor's inertia forces: the forces are the same, the eccentricity moment is not.
    for (p, d) in largest_differences(&run(&with_twins(true, "mass"))) {
        if p == "EX" {
            assert!(d < 1e-9, "mass {p}: {d:e}");
        } else {
            assert!(d > 1e-3, "mass {p}: {d:e}");
        }
    }
}

#[test]
fn a_row_with_both_forces_shares_its_moment_by_the_force_shares() {
    // Fx, Fy and Mz at (1, 2) on tower A's Story2 (semi-rigid; its joints' X and Y masses differ): each joint
    // takes Fx m_X / M_X, Fy m_Y / M_Y and the moment about the centre of mass times
    // (|Fx| m_X / M_X + |Fy| m_Y / M_Y) / (|Fx| + |Fy|); the loads add up to the row about its point.
    let (fx, fy, mz, px, py) = (10.0, -6.0, 4.0, 1.0, 2.0);
    let mut m = building(true);
    m["load_patterns"] = json!([{"id": "R", "type": "seismic", "auto": "user-seismic",
                                  "wind_point": "coordinates", "wind_semi_rigid": "mass-moments",
                                  "wind_loads": [{"story": "Story2", "diaphragm": "DA", "fx": fx, "fy": fy,
                                                  "mz": mz, "x": px, "y": py}]}]);
    let model = Model::from_json(&m.to_string()).unwrap();
    let groups = osab_solver::diaphragm::groups(&model).unwrap();
    let masses = osab_solver::mass::lumped(&model, &|_, _| Vec::new());
    let g = groups
        .iter()
        .find(|g| g.story == "Story2" && g.diaphragm.0 == "DA")
        .unwrap();
    let w = osab_solver::model::WindLoad {
        point: osab_solver::model::WindPoint::Coordinates,
        semi_rigid: osab_solver::model::WindSemiRigid::MassMoments,
        ..model.load_patterns[0].wind_loads[0].clone()
    };
    let (mx, my, xc, yc) = osab_solver::diaphragm::centre_of_mass(&model, g, &masses);
    let (xc, yc) = (xc.unwrap(), yc.unwrap());
    assert!(
        g.joints.iter().any(|&j| masses[j][0] != masses[j][1]),
        "unequal X and Y masses"
    );
    let torsion = mz + (px - xc) * fy - (py - yc) * fx;
    let attached = vec![true; model.nodes.len()];
    let mut notes = Vec::new();
    let loads = osab_solver::diaphragm::wind_joint_loads(
        &model,
        &groups,
        &masses,
        &attached,
        &|_, _| None,
        &"R".into(),
        &w,
        &mut notes,
    )
    .unwrap();
    assert_eq!(loads.len(), 6);
    let close = |a: f64, b: f64| (a - b).abs() < 1e-12 * (1.0 + b.abs());
    let (mut sx, mut sy, mut sm) = (0.0, 0.0, 0.0);
    for (j, f) in &loads {
        let (ax, ay) = (masses[*j][0] / mx, masses[*j][1] / my);
        let share = (fx.abs() * ax + fy.abs() * ay) / (fx.abs() + fy.abs());
        assert!(close(f[0], fx * ax) && close(f[1], fy * ay), "{j}: {f:?}");
        assert!(
            close(f[5], torsion * share),
            "{j}: {} against {}",
            f[5],
            torsion * share
        );
        let n = &model.nodes[*j];
        sx += f[0];
        sy += f[1];
        sm += f[5] + (n.x - px) * f[1] - (n.y - py) * f[0];
    }
    assert!(
        close(sx, fx) && close(sy, fy) && close(sm, mz),
        "{sx} {sy} {sm}"
    );
}

#[test]
fn a_row_without_force_spreads_its_moment_by_mass() {
    // A pure moment at the centre of mass of tower A's Story2 (semi-rigid): each joint takes the moment times its
    // share of the mass in X and Y together, and no force.
    let mut m = building(true);
    m["load_patterns"] = json!([{"id": "M", "type": "seismic", "auto": "user-seismic",
                                  "wind_semi_rigid": "mass-moments",
                                  "wind_loads": [{"story": "Story2", "diaphragm": "DA", "mz": 12.0}]}]);
    let model = Model::from_json(&m.to_string()).unwrap();
    let groups = osab_solver::diaphragm::groups(&model).unwrap();
    let masses = osab_solver::mass::lumped(&model, &|_, _| Vec::new());
    let g = groups.iter().find(|g| g.story == "Story2").unwrap();
    let w = &model.load_patterns[0].wind_loads[0];
    let w = osab_solver::model::WindLoad {
        semi_rigid: osab_solver::model::WindSemiRigid::MassMoments,
        ..w.clone()
    };
    let mut notes = Vec::new();
    let attached = vec![true; model.nodes.len()];
    let loads = osab_solver::diaphragm::wind_joint_loads(
        &model,
        &groups,
        &masses,
        &attached,
        &|_, _| None,
        &"M".into(),
        &w,
        &mut notes,
    )
    .unwrap();
    let total: f64 = g.joints.iter().map(|&j| masses[j][0] + masses[j][1]).sum();
    assert_eq!(loads.len(), 6);
    for (j, f) in &loads {
        assert!(f[0] == 0.0 && f[1] == 0.0);
        assert!((f[5] - 12.0 * (masses[*j][0] + masses[*j][1]) / total).abs() < 1e-12);
    }
    assert!((loads.iter().map(|l| l.1[5]).sum::<f64>() - 12.0).abs() < 1e-12);
}

#[test]
fn a_code_pattern_reports_its_loads_per_story_and_diaphragm() {
    // The results' lateral loads of each code case, per story and diaphragm: the same forces and moments as the
    // code's joint loads summed there (the twins' rows, about their point (1, -2)), on rigid and semi-rigid
    // diaphragms; joint E, in no diaphragm, a row of its own; the user rows' cases none.
    let close = |a: f64, b: f64| (a - b).abs() < 1e-9 * (1.0 + b.abs());
    for semi in [false, true] {
        let m = with_twins(semi, "mass-moments");
        let r = run(&m);
        let patterns = m["load_patterns"].as_array().unwrap();
        for p in ["EX", "EXP", "EYN"] {
            let rows = &r.case(&p.into()).unwrap().lateral_loads;
            let twin = patterns
                .iter()
                .find(|t| t["id"] == format!("{p}~rows").as_str())
                .unwrap();
            let wind_rows = twin["wind_loads"].as_array().unwrap();
            for w in wind_rows {
                let row = rows
                    .iter()
                    .find(|l| {
                        l.story.0 == w["story"].as_str().unwrap()
                            && l.diaphragm.as_ref().map(|d| d.0.as_str()) == w["diaphragm"].as_str()
                    })
                    .unwrap_or_else(|| panic!("{p}: no row for {w}"));
                let num = |k: &str| w[k].as_f64().unwrap_or(0.0);
                assert!(
                    close(row.fx, num("fx")) && close(row.fy, num("fy")),
                    "{p} {w}: {row:?}"
                );
                let mz = row.mz + (row.x - 1.0) * row.fy - (row.y + 2.0) * row.fx;
                assert!(close(mz, num("mz")), "{p} {w}: {mz} {row:?}");
            }
            let free: Vec<_> = rows.iter().filter(|l| l.diaphragm.is_none()).collect();
            let e = &twin["node_loads"][0];
            assert!(
                free.len() == 1 && free[0].story.0 == "Story1",
                "{p}: {free:?}"
            );
            assert!(close(free[0].fx, e["fx"].as_f64().unwrap_or(0.0)) && close(free[0].mz, 0.0));
            assert!((free[0].x - 11.0).abs() < 1e-12 && (free[0].y - 5.0).abs() < 1e-12);
            assert_eq!(rows.len(), wind_rows.len() + 1, "{p}");
            assert!(r
                .case(&format!("{p}~rows").as_str().into())
                .unwrap()
                .lateral_loads
                .is_empty());
        }
    }
}
