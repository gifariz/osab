//! Floors, walls and beams that touch in the drawing, turned in plan, their coordinates rounded to 0.1 mm: every place
//! where two of them touch is one joint, or tied, whatever the element. What lies further apart, up to 2 mm, is named.

use std::collections::{HashMap, HashSet};

use osab_solver::axes::Vec3;
use osab_solver::model::coords;
use osab_solver::results::Meshed;
use osab_solver::Model;
use serde_json::{json, Value};

type P = [f64; 2];

/// Every turn is tried: which ones came apart before is a matter of the rounding.
const TURNS: std::ops::Range<u32> = 1..90;

const FIRST: [P; 4] = [[0.0, 0.0], [8.0, 0.0], [8.0, 6.0], [0.0, 6.0]];
const BESIDE: [P; 4] = [[8.0, 0.0], [14.0, 0.0], [14.0, 4.0], [8.0, 4.0]];
/// Its edges end on the first one's side.
const ON_THE_SIDE: [P; 4] = [[8.0, 1.0], [14.0, 1.0], [14.0, 5.0], [8.0, 5.0]];

/// Floors 3 m up on columns at their corners, walls below and beams in the floor; turned, in metres (scale 1) or
/// millimetres (1000), the coordinates rounded to so many digits. Elements of 1 m.
struct Drawing<'a> {
    floors: &'a [[P; 4]],
    walls: &'a [[P; 2]],
    beams: &'a [[P; 2]],
}

impl Drawing<'_> {
    fn model(&self, turn: f64, scale: f64, digits: i32) -> Model {
        let (s, c) = turn.to_radians().sin_cos();
        let f = 10f64.powi(digits);
        let round = |v: f64| (v * scale * f).round() / f;
        let mut nodes: Vec<(P, f64)> = Vec::new();
        let mut joint = |p: P, z: f64| {
            let k = nodes.iter().position(|n| *n == (p, z)).unwrap_or_else(|| {
                nodes.push((p, z));
                nodes.len() - 1
            });
            format!("n{k}")
        };
        let mut areas: Vec<Value> = Vec::new();
        let mut frames: Vec<Value> = Vec::new();
        for (k, f) in self.floors.iter().enumerate() {
            let ids: Vec<String> = f.iter().map(|p| joint(*p, 3.0)).collect();
            areas.push(json!({"id": format!("F{}", k + 1), "nodes": ids, "section": "S"}));
            for (i, p) in f.iter().enumerate() {
                frames.push(json!({"id": format!("C{}-{i}", k + 1), "type": "frame", "section": "C", "material": "M",
                    "nodes": [joint(*p, 0.0), joint(*p, 3.0)]}));
            }
        }
        for (k, [a, b]) in self.walls.iter().enumerate() {
            let ids = [
                joint(*a, 0.0),
                joint(*b, 0.0),
                joint(*b, 3.0),
                joint(*a, 3.0),
            ];
            areas.push(json!({"id": format!("W{}", k + 1), "nodes": ids, "section": "S"}));
        }
        for (k, [a, b]) in self.beams.iter().enumerate() {
            frames.push(
                json!({"id": format!("B{}", k + 1), "type": "frame", "section": "C", "material": "M",
                "nodes": [joint(*a, 3.0), joint(*b, 3.0)]}),
            );
        }
        // Two columns drawn on the same corner are one.
        let mut seen = HashSet::new();
        frames.retain(|f| seen.insert(f["nodes"].to_string()));
        serde_json::from_value(json!({
            "version": 5,
            "units": {"force": "kN", "length": if scale == 1.0 { "m" } else { "mm" }},
            "materials": [{"id": "M", "E": 25e6 / scale / scale, "nu": 0.2}],
            "sections": [{"id": "C", "shape": {"type": "rectangle", "depth": 0.4 * scale, "width": 0.4 * scale}}],
            "area_sections": [{"id": "S", "type": "shell-thin", "material": "M", "thickness": 0.2 * scale}],
            "nodes": nodes.iter().enumerate().map(|(k, (p, z))| json!({"id": format!("n{k}"),
                "x": round(p[0] * c - p[1] * s), "y": round(p[0] * s + p[1] * c), "z": z * scale})).collect::<Vec<_>>(),
            "supports": nodes.iter().enumerate().filter(|(_, n)| n.1 == 0.0)
                .map(|(k, _)| json!({"node": format!("n{k}"), "fix": "fixed"})).collect::<Vec<_>>(),
            "frames": frames, "areas": areas,
            "mesh": {"floor_size": scale, "wall_size": scale},
            "load_cases": [{"id": "D", "area_loads": [{"area": "F1", "dir": "Z", "q": -5.0 / scale / scale}]}],
        }))
        .unwrap()
    }
}

/// Joints of elements closer than 2 mm to another joint, or to the edge of a shell element between its corners, with
/// neither a rigid link nor an edge constraint: counted here from the analysis model alone.
fn apart(m: &Meshed) -> Vec<String> {
    let m = &m.model;
    let near = 2.0 * m.units.frame_join();
    let at: HashMap<&str, Vec3> = m
        .nodes
        .iter()
        .map(|n| (n.id.0.as_str(), coords(n)))
        .collect();
    let mut used: Vec<&str> = (m.areas.iter().flat_map(|a| &a.nodes))
        .chain(m.frames.iter().flat_map(|f| &f.nodes))
        .map(|id| id.0.as_str())
        .collect();
    used.sort_unstable();
    used.dedup();
    let linked: HashSet<[&str; 2]> = m
        .links
        .iter()
        .flat_map(|l| {
            let [a, b] = [l.nodes[0].0.as_str(), l.nodes[1].0.as_str()];
            [[a, b], [b, a]]
        })
        .collect();
    let held: HashSet<&str> = (m.edge_constraints.iter())
        .map(|e| e.node.0.as_str())
        .collect();
    let sub = |a: Vec3, b: Vec3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: Vec3, b: Vec3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let mut out = Vec::new();
    for (k, a) in used.iter().enumerate() {
        for b in &used[k + 1..] {
            let d = sub(at[a], at[b]);
            if dot(d, d).sqrt() < near
                && !linked.contains(&[*a, *b])
                && !held.contains(a)
                && !held.contains(b)
            {
                out.push(format!("{a} and {b}"));
            }
        }
    }
    for e in &m.areas {
        let ids: Vec<&str> = e.nodes.iter().map(|id| id.0.as_str()).collect();
        for k in 0..ids.len() {
            let (a, b) = (at[ids[k]], at[ids[(k + 1) % ids.len()]]);
            let d = sub(b, a);
            let len = dot(d, d).sqrt();
            for j in used
                .iter()
                .filter(|j| !ids.contains(j) && !held.contains(*j))
            {
                let r = sub(at[j], a);
                let t = dot(r, d) / len;
                let off = (dot(r, r) - t * t).max(0.0).sqrt();
                if off < near && t > near && t < len - near {
                    out.push(format!("{j} and an edge of {}", e.id));
                }
            }
        }
    }
    out
}

fn holds_together(what: &str, d: &Drawing) {
    for (scale, digits) in [(1.0, 4), (1000.0, 1)] {
        let mut bad = Vec::new();
        for turn in TURNS {
            let m = d.model(f64::from(turn), scale, digits);
            let got = osab_mesh::mesh(&m).unwrap();
            let loose = apart(&got);
            if !loose.is_empty() {
                bad.push(format!("{turn}: {}", loose.join(", ")));
            }
            got.model.validate().unwrap();
            for n in &m.nodes {
                let same = got.model.nodes.iter().find(|x| x.id == n.id).unwrap();
                assert_eq!(
                    (n.x, n.y, n.z),
                    (same.x, same.y, same.z),
                    "{what}: joint {}",
                    n.id
                );
            }
        }
        assert!(
            bad.is_empty(),
            "{what}, scale {scale}: apart at {} turns: {bad:?}",
            bad.len()
        );
    }
}

#[test]
fn two_floors_side_by_side() {
    holds_together(
        "two floors",
        &Drawing {
            floors: &[FIRST, BESIDE],
            walls: &[],
            beams: &[],
        },
    );
}

#[test]
fn a_wall_on_the_common_edge() {
    holds_together(
        "a wall",
        &Drawing {
            floors: &[FIRST, BESIDE],
            walls: &[[[8.0, 0.7], [8.0, 3.1]]],
            beams: &[],
        },
    );
}

#[test]
fn a_beam_along_the_common_edge() {
    for beam in [[[8.0, 0.0], [8.0, 6.0]], [[8.0, 0.7], [8.0, 3.1]]] {
        holds_together(
            "a beam",
            &Drawing {
                floors: &[FIRST, BESIDE],
                walls: &[],
                beams: &[beam],
            },
        );
    }
}

#[test]
fn a_floor_whose_edges_end_on_the_side_of_another() {
    holds_together(
        "a floor on the side",
        &Drawing {
            floors: &[FIRST, ON_THE_SIDE],
            walls: &[],
            beams: &[],
        },
    );
}

/// Two floors with joints of their own at the common edge, a tenth of a millimetre and less apart: one point of the mesh.
/// The columns stand on the second floor's joints, the elements use the first one's: a rigid link carries the floor on
/// them. Joints the drawing links itself stay as they are.
#[test]
fn joints_drawn_almost_at_one_place() {
    for (gap, linked) in [(1e-5, false), (5e-5, false), (1.2e-4, false), (5e-5, true)] {
        let mut m = serde_json::to_value(
            Drawing {
                floors: &[FIRST, [[8.0, 0.0], [14.0, 0.0], [14.0, 6.0], [8.0, 6.0]]],
                walls: &[],
                beams: &[],
            }
            .model(0.0, 1.0, 5),
        )
        .unwrap();
        let mut nodes = m["nodes"].as_array().unwrap().clone();
        let corner = |y: f64| {
            nodes
                .iter()
                .find(|n| n["x"] == 8.0 && n["y"] == y && n["z"] == 3.0)
                .unwrap()["id"]
                .clone()
        };
        let (low, high) = (corner(0.0), corner(6.0));
        for (id, y) in [("low", 0.0), ("high", 6.0)] {
            nodes.push(json!({"id": id, "x": 8.0 + gap, "y": y, "z": 3.0}));
        }
        m["nodes"] = json!(nodes);
        // The second floor and the columns take the new joints.
        let other = |v: &mut Value| {
            for id in v["nodes"].as_array_mut().unwrap() {
                if *id == low {
                    *id = json!("low");
                } else if *id == high {
                    *id = json!("high");
                }
            }
        };
        other(&mut m["areas"][1]);
        m["frames"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .for_each(other);
        if linked {
            m["link_properties"] = json!([{"id": "K", "stiffness": {"U1": 1.0}}]);
            m["links"] = json!([
                {"id": "a", "type": "linear", "property": "K", "nodes": [low, "low"]},
                {"id": "b", "type": "linear", "property": "K", "nodes": [high, "high"]},
            ]);
        }
        let got = osab_mesh::mesh(&serde_json::from_value(m).unwrap()).unwrap();
        got.model.validate().unwrap();
        let ties = got
            .model
            .links
            .iter()
            .filter(|l| l.id.0.starts_with("~tie"))
            .count();
        assert_eq!(ties, if linked { 0 } else { 2 }, "gap {gap}");
        assert_eq!(apart(&got), Vec::<String>::new(), "gap {gap}");
        let by_elements =
            |id: &str| (got.model.areas.iter()).any(|a| a.nodes.iter().any(|n| n.0 == id));
        assert!(!by_elements("low") && !by_elements("high"), "gap {gap}");
    }
}

fn named(m: &Meshed) -> Option<&str> {
    (m.notes.iter())
        .map(String::as_str)
        .find(|n| n.starts_with("Warning: floors, walls or frames lie closer than 2 mm"))
}

/// Coordinates rounded to 1 mm put joints up to 1.4 mm apart: what is neither one joint nor tied is named, and nothing
/// is named where nothing lies apart.
#[test]
fn what_stays_apart_is_named() {
    let all: [Drawing; 4] = [
        Drawing {
            floors: &[FIRST, BESIDE],
            walls: &[],
            beams: &[],
        },
        Drawing {
            floors: &[FIRST, BESIDE],
            walls: &[[[8.0, 0.7], [8.0, 3.1]]],
            beams: &[],
        },
        Drawing {
            floors: &[FIRST, BESIDE],
            walls: &[],
            beams: &[[[8.0, 0.7], [8.0, 3.1]]],
        },
        Drawing {
            floors: &[FIRST, ON_THE_SIDE],
            walls: &[],
            beams: &[],
        },
    ];
    let mut some = 0;
    for (k, d) in all.iter().enumerate() {
        for (scale, digits) in [(1.0, 3), (1000.0, 0)] {
            for turn in TURNS.step_by(4) {
                let got = osab_mesh::mesh(&d.model(f64::from(turn), scale, digits)).unwrap();
                let loose = apart(&got);
                assert_eq!(
                    named(&got).is_some(),
                    !loose.is_empty(),
                    "drawing {k}, scale {scale}, turn {turn}: {loose:?}, {:?}",
                    got.notes
                );
                some += usize::from(!loose.is_empty());
            }
        }
    }
    assert!(some > 0);
}

/// The analysis model's joints as given, columns under all of them but `loose`; frames and areas as given.
fn small(joints: &[(&str, [f64; 3])], frames: &[(&str, [&str; 2])], areas: Value) -> Model {
    serde_json::from_value(json!({
        "version": 5,
        "units": {"force": "kN", "length": "m"},
        "materials": [{"id": "M", "E": 25e6, "nu": 0.2}],
        "sections": [{"id": "C", "shape": {"type": "rectangle", "depth": 0.4, "width": 0.4}}],
        "area_sections": [{"id": "S", "type": "shell-thin", "material": "M", "thickness": 0.2}],
        "link_properties": [{"id": "K", "stiffness": {"U1": 1.0}}],
        "nodes": joints.iter().map(|(id, p)| json!({"id": id, "x": p[0], "y": p[1], "z": p[2]})).collect::<Vec<_>>(),
        "supports": joints.iter().filter(|(_, p)| p[2] == 0.0).map(|(id, _)| json!({"node": id, "fix": "fixed"})).collect::<Vec<_>>(),
        "frames": frames.iter().map(|(id, n)| json!({"id": id, "type": "frame", "section": "C", "material": "M", "nodes": n})).collect::<Vec<_>>(),
        "areas": areas,
        "mesh": {"floor_size": 1.0, "wall_size": 1.0},
        "load_cases": [{"id": "D"}],
    }))
    .unwrap()
}

const HOW: &str = "To connect them, move the one joint onto the other with Edit > Move, which makes one joint of the two, or give both objects the same coordinates";

/// Frames: a beam's end beside a column's top, at it to the last digit, and beside another beam's line.
#[test]
fn frames_that_stay_apart_are_named() {
    let beam = |x: f64| {
        small(
            &[
                ("1", [0.0, 0.0, 0.0]),
                ("2", [0.0, 0.0, 3.0]),
                ("3", [x, 0.0, 3.0]),
                ("4", [5.0, 0.0, 3.0]),
                ("5", [5.0, 0.0, 0.0]),
            ],
            &[("C1", ["1", "2"]), ("B1", ["3", "4"]), ("C2", ["5", "4"])],
            json!([]),
        )
    };
    let text = |off: &str, x: &str| {
        format!("Warning: floors, walls or frames lie closer than 2 mm to each other at 1 place and are not connected there: joint 3 of B1 is {off} from joint 2 of C1, at ({x}, 0, 3). {HOW}")
    };
    let note = |m: &Model| named(&osab_mesh::mesh(m).unwrap()).map(str::to_string);
    assert_eq!(note(&beam(0.0015)), Some(text("1.5 mm", "0.0015")));
    assert_eq!(note(&beam(0.0)), Some(text("0 mm", "0")));
    // Nearer than the distance for one point: tied; further than 2 mm: two places.
    assert_eq!(note(&beam(0.0001)), None);
    assert_eq!(note(&beam(0.0025)), None);
    // Joined by a link of the drawing.
    let mut linked = beam(0.0015);
    linked.links = serde_json::from_value(
        json!([{"id": "L", "type": "linear", "property": "K", "nodes": ["2", "3"]}]),
    )
    .unwrap();
    assert_eq!(note(&linked), None);

    // A cantilever ending 1.4 mm off the line of a beam of 1.6 m (its share of the length is 1.1 mm).
    let side = small(
        &[
            ("1", [0.0, 0.0, 0.0]),
            ("2", [1.6, 0.0, 0.0]),
            ("3", [0.8, 0.0014, 0.0]),
            ("4", [0.8, 2.0, 0.0]),
        ],
        &[("B1", ["1", "2"]), ("B2", ["3", "4"])],
        json!([]),
    );
    assert_eq!(
        note(&side),
        Some(format!("Warning: floors, walls or frames lie closer than 2 mm to each other at 1 place and are not connected there: joint 3 of B2 is 1.4 mm from the line of B1, at (0.8, 0.0014, 0). {HOW}"))
    );
}

/// Floors and walls: two floors with their own joints, and a wall under a floor's edge, 1.5 mm apart.
#[test]
fn floors_and_walls_that_stay_apart_are_named() {
    let m = small(
        &[
            ("1", [0.0, 0.0, 3.0]),
            ("2", [4.0, 0.0, 3.0]),
            ("3", [4.0, 4.0, 3.0]),
            ("4", [0.0, 4.0, 3.0]),
            ("5", [4.0015, 0.0, 3.0]),
            ("6", [8.0, 0.0, 3.0]),
            ("7", [8.0, 4.0, 3.0]),
            ("8", [4.0015, 4.0, 3.0]),
            ("9", [0.0, -0.0012, 0.0]),
            ("10", [4.0, -0.0012, 0.0]),
            ("11", [4.0, -0.0012, 3.0]),
            ("12", [0.0, -0.0012, 3.0]),
        ],
        &[],
        json!([
            {"id": "F1", "nodes": ["1", "2", "3", "4"], "section": "S"},
            {"id": "F2", "nodes": ["5", "6", "7", "8"], "section": "S"},
            {"id": "W1", "nodes": ["9", "10", "11", "12"], "section": "S"},
        ]),
    );
    let got = osab_mesh::mesh(&m).unwrap();
    // Five joints of each floor's edge, five of the wall's, and the wall's corner beside the second floor's.
    assert_eq!(
        named(&got),
        Some(format!("Warning: floors, walls or frames lie closer than 2 mm to each other at 11 places and are not connected there; the first one: joint 5 of F2 is 1.5 mm from joint 2 of F1, at (4.0015, 0, 3). {HOW}").as_str())
    );
}

/// Two floors whose edges nearly meet leave a strip a fraction of a millimetre wide between their lines: it stops no mesh
/// ("the face is too thin to mesh").
#[test]
fn a_strip_between_floors_stops_no_mesh() {
    let d = Drawing {
        floors: &[
            [[0.0, 0.0], [5.0, 0.0], [5.0, 8.2], [0.0, 8.2]],
            [[5.0, -0.2], [12.1, -0.2], [12.1, 5.9], [5.0, 5.9]],
        ],
        walls: &[],
        beams: &[],
    };
    let got = osab_mesh::mesh(&d.model(73.3, 1.0, 3)).unwrap();
    assert!(named(&got).is_some(), "{:?}", got.notes);
}

/// The Rectangular mesh, its lines along the floors' own edges or turned from them, coordinates rounded to 0.1 mm and to
/// 1 mm: strips between a mesh line and an edge that nearly meet stop no mesh, no part of a floor is lost, and nothing
/// lies apart unnamed.
#[test]
fn mesh_lines_beside_edges_lose_no_floor() {
    let pair = [FIRST, BESIDE];
    let deep = [
        [[0.0, -1.1], [9.0, -1.1], [9.0, 9.5], [0.0, 9.5]],
        [[9.0, 0.0], [14.4, 0.0], [14.4, 6.4], [9.0, 6.4]],
    ];
    let mut bad = Vec::new();
    for (digits, along, floors, area) in [
        (4, Some(0), &pair, 72.0),
        (4, None, &pair, 72.0),
        (3, Some(0), &pair, 72.0),
        (3, None, &pair, 72.0),
        (4, Some(-15), &deep, 129.96),
    ] {
        let d = Drawing {
            floors,
            walls: &[],
            beams: &[],
        };
        for turn in TURNS {
            let mut m = serde_json::to_value(d.model(f64::from(turn), 1.0, digits)).unwrap();
            m["mesh"]["floor"] = json!("rectangular");
            for a in m["areas"].as_array_mut().unwrap() {
                a["angle"] = json!(along.map_or(0, |by| turn as i32 + by));
            }
            let what = format!("{digits} digits, lines {along:?}, turn {turn}");
            let got = match osab_mesh::mesh(&serde_json::from_value(m).unwrap()) {
                Ok(got) => got,
                Err(e) => {
                    bad.push(format!("{what}: {e}"));
                    continue;
                }
            };
            got.model.validate().unwrap();
            let at: HashMap<&str, Vec3> = (got.model.nodes.iter())
                .map(|n| (n.id.0.as_str(), coords(n)))
                .collect();
            let size = |a: &osab_solver::model::Area| {
                let p: Vec<Vec3> = a.nodes.iter().map(|id| at[id.0.as_str()]).collect();
                let twice = |k: usize| {
                    let (a, b) = (p[k], p[(k + 1) % p.len()]);
                    a[0] * b[1] - b[0] * a[1]
                };
                0.5 * (0..p.len()).map(twice).sum::<f64>().abs()
            };
            // With lines along the edges and 0.1 mm, right-angled floors give rectangles only.
            if (digits, along) == (4, Some(0)) {
                let other = |a: &&osab_solver::model::Area| {
                    let p: Vec<Vec3> = a.nodes.iter().map(|id| at[id.0.as_str()]).collect();
                    osab_solver::area::rectangle_problem(&p, "slab").is_some()
                };
                let other = got.model.areas.iter().filter(other).count();
                if other > 0 {
                    bad.push(format!("{what}: {other} not rectangles"));
                }
            }
            // The floors' sides are up to 1.4 mm off.
            let meshed: f64 = got.model.areas.iter().map(size).sum();
            if (meshed - area).abs() > 0.03 {
                bad.push(format!("{what}: {meshed} m2 of {area}"));
            }
            // Two corners of one element are not apart, however short its side.
            let one = |pair: &String| {
                pair.split_once(" and ").is_some_and(|(a, b)| {
                    let on =
                        |e: &osab_solver::model::Area, id: &str| e.nodes.iter().any(|n| n.0 == id);
                    got.model.areas.iter().any(|e| on(e, a) && on(e, b))
                })
            };
            // Lines at 1 degree to an edge leave mesh joints of one floor beside its own elements' edges, with exact
            // coordinates too: not counted here.
            let loose = apart(&got).iter().filter(|p| !one(p)).count();
            if along.is_some() && loose > 0 && (digits == 4 || named(&got).is_none()) {
                bad.push(format!("{what}: {loose} places apart"));
            }
        }
    }
    assert!(bad.is_empty(), "{}: {bad:?}", bad.len());
}
