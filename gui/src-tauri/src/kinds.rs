//! One kind of a case's results as the window asks for it:
//! `primary` (displacements, reactions), `frames` (frames then links), `shells`, `stories`
//! (story forces and drifts, joint drifts, the diaphragms' motion at their centres of mass) or `piers`
//! (pier and spandrel forces), made from the results folder's fields and the summary's geometry.
//!
//! Bytes: `OWK1`, the kind's number (1 primary, 2 frames, 3 shells, 4 stories, 5 piers) and 3 zero bytes; a
//! little-endian u64 length and that many bytes of JSON (the kind's small tables: a cracked case's `cracked`
//! factors for primary, none for frames and shells), padded with spaces to a multiple of 8 bytes so the floats start 8-byte aligned; then the
//! 8-byte little-endian floats in the geometry's order: primary UX..RZ of each joint, then FX..MZ of each
//! reaction; frames every frame's and then every link's station count, then the stations of each (x, P, V2,
//! V3, T, M2, M3, ux, uy, uz); shells each corner's F11..V23; stories each joint drift's X, Y. A case whose
//! objects are not the geometry's goes as `OWJ1`, 4 zero bytes and that kind's fields as JSON.

use osab_solver::api::ErrorReport;
use osab_solver::later::Kind;
use serde_json::{json, Map, Value};

use crate::case_codec;

pub const KINDS: [&str; 5] = ["primary", "frames", "shells", "stories", "piers"];

/// The JSON fields `primary` carries beside the joints' numbers: a cracked case's factors, the deformations of the
/// links with a law, the soil pressure under one-sided area springs, component states and fiber wall strains.
const PRIMARY_TABLES: [&str; 6] = [
    "cracked",
    "cracked_beams",
    "link_deformations",
    "soil_pressures",
    "components",
    "fiber_walls",
];

/// The kind's number in the block, from its name.
pub fn number(kind: &str) -> Result<u8, ErrorReport> {
    KINDS
        .iter()
        .position(|k| *k == kind)
        .map(|i| i as u8 + 1)
        .ok_or_else(|| {
            ErrorReport::new(
                "invalid",
                format!("unknown kind of results {kind} (primary, frames, shells, stories, piers)"),
            )
        })
}

fn block(kind: u8, table: &Value, floats: &[f64]) -> Vec<u8> {
    let mut text = if table.is_null() {
        String::new()
    } else {
        table.to_string()
    };
    while text.len() % 8 != 0 {
        text.push(' ');
    }
    let mut out = Vec::with_capacity(16 + text.len() + 8 * floats.len());
    out.extend(b"OWK1");
    out.extend([kind, 0, 0, 0]);
    out.extend((text.len() as u64).to_le_bytes());
    out.extend(text.as_bytes());
    for x in floats {
        out.extend(x.to_le_bytes());
    }
    out
}

fn list(v: &Value, key: &str) -> Vec<Value> {
    v[key].as_array().cloned().unwrap_or_default()
}

fn num(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap_or(f64::NAN)
}

/// The ids of a list's items under `key`, in order.
fn ids(items: &[Value], key: &str) -> Vec<Value> {
    items.iter().map(|x| x[key].clone()).collect()
}

/// The kind's bytes for the window from its JSON fields `v` (and, for `primary`, the case's displacements
/// `u`: UX..RZ of every analysis joint).
pub fn from_value(kind: Kind, v: &Value, u: Option<&[f64]>, geometry: &Value) -> Vec<u8> {
    let n = number(crate::kinds::KINDS[kind as usize]).expect("a kind");
    let as_json = |fields: Map<String, Value>| {
        let mut out = case_codec::JSON.to_vec();
        out.extend(Value::Object(fields).to_string().into_bytes());
        out
    };
    let g = |key: &str| list(geometry, key);
    match kind {
        Kind::Primary => {
            let u = u.unwrap_or(&[]);
            let reactions = list(v, "reactions");
            let joints = g("displacements");
            if joints.len() * 6 != u.len() || ids(&reactions, "node") != g("reactions") {
                let d: Vec<Value> = joints
                    .iter()
                    .zip(u.as_chunks::<6>().0)
                    .map(|(id, x)| json!({"node": id, "ux": x[0], "uy": x[1], "uz": x[2], "rx": x[3], "ry": x[4], "rz": x[5]}))
                    .collect();
                let mut o = Map::new();
                o.insert("displacements".into(), json!(d));
                o.insert("reactions".into(), json!(reactions));
                for k in PRIMARY_TABLES {
                    if let Some(c) = v.get(k) {
                        o.insert(k.into(), c.clone());
                    }
                }
                return as_json(o);
            }
            let mut f = u.to_vec();
            for r in &reactions {
                f.extend(["fx", "fy", "fz", "mx", "my", "mz"].map(|k| num(r, k)));
            }
            let mut t = Map::new();
            for k in PRIMARY_TABLES {
                if let Some(c) = v.get(k) {
                    t.insert(k.into(), c.clone());
                }
            }
            let table = if t.is_empty() {
                Value::Null
            } else {
                Value::Object(t)
            };
            block(n, &table, &f)
        }
        Kind::Frames => {
            let (frames, links) = (list(v, "frames"), list(v, "links"));
            if ids(&frames, "element") != ids(&g("frames"), "element")
                || ids(&links, "element") != ids(&g("links"), "element")
            {
                let mut o = Map::new();
                o.insert("frames".into(), json!(frames));
                o.insert("links".into(), json!(links));
                return as_json(o);
            }
            let all: Vec<&Value> = frames.iter().chain(&links).collect();
            let mut f: Vec<f64> = all
                .iter()
                .map(|e| e["stations"].as_array().map_or(0, Vec::len) as f64)
                .collect();
            for e in all {
                for s in e["stations"].as_array().into_iter().flatten() {
                    f.extend(
                        ["x", "P", "V2", "V3", "T", "M2", "M3", "ux", "uy", "uz"]
                            .map(|k| num(s, k)),
                    );
                }
            }
            block(n, &Value::Null, &f)
        }
        Kind::Shells => {
            let shells = list(v, "shells");
            let corner_ids = |s: &[Value]| -> Vec<Vec<Value>> {
                s.iter()
                    .map(|e| {
                        e["corners"]
                            .as_array()
                            .map(|c| {
                                c.iter()
                                    .map(|k| {
                                        if k.is_object() {
                                            k["node"].clone()
                                        } else {
                                            k.clone()
                                        }
                                    })
                                    .collect()
                            })
                            .unwrap_or_default()
                    })
                    .collect()
            };
            if ids(&shells, "element") != ids(&g("shells"), "element")
                || corner_ids(&shells) != corner_ids(&g("shells"))
            {
                let mut o = Map::new();
                o.insert("shells".into(), json!(shells));
                return as_json(o);
            }
            let mut f = Vec::new();
            for s in &shells {
                for c in s["corners"].as_array().into_iter().flatten() {
                    f.extend(osab_solver::results::SHELL_NAMES.map(|k| num(c, k)));
                }
            }
            block(n, &Value::Null, &f)
        }
        Kind::Stories => {
            let drifts = list(v, "joint_drifts");
            let table = json!({
                "story_forces": v.get("story_forces").cloned().unwrap_or(json!([])),
                "story_drifts": v.get("story_drifts").cloned().unwrap_or(json!([])),
                "diaphragm_cm": v.get("diaphragm_cm").cloned().unwrap_or(json!([])),
                "diaphragm_accelerations": v.get("diaphragm_accelerations").cloned().unwrap_or(json!([])),
            });
            let key = |d: &Value| (d["story"].clone(), d["node"].clone(), d["below"].clone());
            let same = drifts.len() == g("joint_drifts").len()
                && drifts
                    .iter()
                    .zip(&g("joint_drifts"))
                    .all(|(a, b)| key(a) == key(b));
            if !same {
                let mut o = table.as_object().cloned().unwrap_or_default();
                o.insert("joint_drifts".into(), json!(drifts));
                return as_json(o);
            }
            let f: Vec<f64> = drifts
                .iter()
                .flat_map(|d| [0, 1].map(|i| d["drift"][i].as_f64().unwrap_or(f64::NAN)))
                .collect();
            block(n, &table, &f)
        }
        Kind::Piers => block(
            n,
            &json!({
                "pier_forces": v.get("pier_forces").cloned().unwrap_or(json!([])),
                "spandrel_forces": v.get("spandrel_forces").cloned().unwrap_or(json!([])),
            }),
            &[],
        ),
    }
}

#[cfg(test)]
pub mod tests {
    use osab_solver::results::CaseResults;
    use serde_json::{json, Value};

    /// The JSON part and the floats of a block.
    pub fn parts(b: &[u8]) -> (u8, Value, Vec<f64>) {
        assert_eq!(&b[..4], b"OWK1");
        assert_eq!(&b[5..8], &[0, 0, 0]);
        let n = u64::from_le_bytes(b[8..16].try_into().unwrap()) as usize;
        assert_eq!(n % 8, 0, "floats 8-byte aligned");
        let text = std::str::from_utf8(&b[16..16 + n]).unwrap().trim_end();
        let table = if text.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(text).unwrap()
        };
        let floats = b[16 + n..]
            .as_chunks::<8>()
            .0
            .iter()
            .map(|x| f64::from_le_bytes(*x))
            .collect();
        (b[4], table, floats)
    }

    #[test]
    fn primary_carries_link_deformations_and_soil_pressures() {
        let geometry = json!({ "displacements": ["1"], "reactions": [] });
        let v = json!({
            "reactions": [],
            "link_deformations": [{ "element": "K1", "u": [0.002, 0.0, 0.0, 0.0, 0.0, 0.0] }],
            "soil_pressures": [{ "element": "E1", "node": "1", "pressure": -12.5 }],
        });
        let u = [0.0, 0.0, -0.001, 0.0, 0.0, 0.0];
        let (kind, table, floats) = parts(&super::from_value(
            super::Kind::Primary,
            &v,
            Some(&u),
            &geometry,
        ));
        assert_eq!(kind, 1);
        assert_eq!(table["link_deformations"], v["link_deformations"]);
        assert_eq!(table["soil_pressures"], v["soil_pressures"]);
        assert_eq!(floats, u);
    }

    /// What each kind's block must hold, straight from the solver's case.
    pub fn expected(c: &CaseResults, kind: &str) -> (Value, Vec<f64>) {
        let mut f = Vec::new();
        match kind {
            "primary" => {
                for d in &c.displacements {
                    f.extend(d.values.as_array());
                }
                for r in &c.reactions {
                    f.extend(r.values.as_array());
                }
                let mut t = serde_json::Map::new();
                if !c.cracked.is_empty() {
                    t.insert("cracked".into(), json!(c.cracked));
                }
                if !c.link_deformations.is_empty() {
                    t.insert("link_deformations".into(), json!(c.link_deformations));
                }
                if !c.soil_pressures.is_empty() {
                    t.insert("soil_pressures".into(), json!(c.soil_pressures));
                }
                let table = if t.is_empty() {
                    Value::Null
                } else {
                    Value::Object(t)
                };
                (table, f)
            }
            "frames" => {
                let all: Vec<_> = c.frames.iter().chain(&c.links).collect();
                f.extend(all.iter().map(|e| e.stations.len() as f64));
                for e in all {
                    for s in &e.stations {
                        f.extend([s.x, s.P, s.V2, s.V3, s.T, s.M2, s.M3, s.ux, s.uy, s.uz]);
                    }
                }
                (Value::Null, f)
            }
            "shells" => {
                for s in &c.shells {
                    for k in &s.corners {
                        f.extend(k.as_array());
                    }
                }
                (Value::Null, f)
            }
            "stories" => {
                for d in &c.joint_drifts {
                    f.extend(d.drift);
                }
                (
                    json!({"story_forces": c.story_forces, "story_drifts": c.story_drifts, "diaphragm_cm": c.diaphragm_cm, "diaphragm_accelerations": c.diaphragm_accelerations}),
                    f,
                )
            }
            _ => (
                json!({"pier_forces": c.pier_forces, "spandrel_forces": c.spandrel_forces}),
                f,
            ),
        }
    }
}
