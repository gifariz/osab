//! Automatic stiff zones (docs/elements/STIFF_ZONE.md): a column or wall section with `stiff_zone` gets a
//! Stiff area in the floor at its top, added to the objects before meshing. The overlap rule of the mesh
//! step then gives the zone the floor's elements under it (an object inside another wins, else Stiff over
//! Drop over Slab), so the floor's own weight stops there while its loads still act on its whole area.
//!
//! - Over a column (a vertical frame, at its upper joint): the section's box, depth along local 2 by width
//!   along local 3, placed by the insertion point (cardinal point, mirrors, the joint offset at that end);
//!   a round section (`circle` shape) a square of the same area.
//! - Over a wall (at its top edge): a rectangle along the edge, the wall's length by its thickness,
//!   centred on the wall's plane, not lengthened at the ends (zones overlap at corners and junctions).
//! - Only where the column's top joint, or the middle (else an end) of the wall's top edge, lies on a
//!   floor at that level; columns and walls above a floor get none.
//! - Section: the floor's (the thickest floor there, then the first), as slab type Stiff (bending x 100,
//!   no weight or mass), id `<floor section>~stiff`. The area keeps the floor's diaphragm, insertion
//!   point and area spring; it carries no loads.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use osab_solver::axes::Axes;
use osab_solver::model::{
    Area, AreaMesh, AreaModifiers, AreaPropertyType, Frame, FrameInsertion, Id, Node, Section,
    SlabType,
};
use osab_solver::{Error, Model};

use crate::geom::{self, P2};

type Vec3 = [f64; 3];

struct Floor {
    area: usize,
    z: f64,
    corners: Vec<P2>,
    thickness: f64,
    ccw: bool,
}

/// What a zone sits over, with that object's id (ids are unique within each kind only, so the kind is kept).
enum ZoneSource {
    /// A column frame.
    Column(Id),
    /// A wall area.
    Wall(Id),
}

struct Zone {
    /// The object the zone sits over.
    source: ZoneSource,
    floor: usize,
    corners: [P2; 4],
}

/// The model with its automatic stiff zones added as areas (`<object>~stiff`), their corner joints and
/// their Stiff sections, as the mesh step meshes it; frame sections made from a shape get their numbers.
pub fn with_stiff_zones(model: &Model) -> Result<Model, Error> {
    let resolved = crate::section::resolve(model)?;
    let (zoned, _) = add(&resolved)?;
    Ok(zoned.into_owned())
}

/// The model with its automatic stiff zones as areas (unchanged when no section asks for them), and a
/// note saying what was added.
pub(crate) fn add(model: &Model) -> Result<(Cow<'_, Model>, Option<String>), Error> {
    let columns: HashSet<&Id> = model
        .sections
        .iter()
        .filter(|s| s.stiff_zone)
        .map(|s| &s.id)
        .collect();
    let walls: HashSet<&Id> = model
        .area_sections
        .iter()
        .filter(|s| s.stiff_zone)
        .map(|s| &s.id)
        .collect();
    if columns.is_empty() && walls.is_empty() {
        return Ok((Cow::Borrowed(model), None));
    }
    let xyz: HashMap<&Id, Vec3> = model
        .nodes
        .iter()
        .map(|n| (&n.id, [n.x, n.y, n.z]))
        .collect();
    let all: Vec<Vec3> = xyz.values().copied().collect();
    let tol = crate::build::model_tol(&all);
    let at = |id: &Id| {
        xyz.get(id)
            .copied()
            .ok_or_else(|| Error::Invalid(format!("unknown node {id}")))
    };
    let floors = flat_floors(model, &at, tol)?;

    // The zones: over each column, then over each wall, where a floor is at its top.
    let mut zones: Vec<Zone> = Vec::new();
    let mut none: Vec<String> = Vec::new();
    for f in model.frames.iter().filter(|f| columns.contains(&f.section)) {
        let Some((top, corners)) = column_box(model, f, &at, tol)? else {
            continue; // not a column
        };
        match floor_at(&floors, [top[0], top[1]], top[2], tol) {
            Some(fl) => zones.push(Zone {
                source: ZoneSource::Column(f.id.clone()),
                floor: fl,
                corners,
            }),
            None => none.push(f.id.to_string()),
        }
    }
    for w in model.areas.iter().filter(|a| walls.contains(&a.section)) {
        if w.opening {
            continue;
        }
        let Some((a, b, zmax)) = wall_top_edge(w, &at, tol)? else {
            continue;
        };
        let t = model
            .area_section(&w.section)
            .map_or(0.0, |s| s.analysed().1);
        let mid = [0.5 * (a[0] + b[0]), 0.5 * (a[1] + b[1])];
        match floor_at(&floors, mid, zmax, tol)
            .or_else(|| floor_at(&floors, a, zmax, tol))
            .or_else(|| floor_at(&floors, b, zmax, tol))
        {
            Some(fl) => zones.push(Zone {
                source: ZoneSource::Wall(w.id.clone()),
                floor: fl,
                corners: band_along(a, b, t),
            }),
            None => none.push(w.id.to_string()),
        }
    }

    // The zones as areas, with their corner joints and Stiff sections.
    let mut m = model.clone();
    let mut taken: HashSet<String> = model
        .areas
        .iter()
        .map(|a| a.id.0.clone())
        .chain(model.frames.iter().map(|f| f.id.0.clone()))
        .chain(model.links.iter().map(|l| l.id.0.clone()))
        .collect();
    let mut node_ids: HashSet<String> = model.nodes.iter().map(|n| n.id.0.clone()).collect();
    let mut made_sections: HashMap<Id, Id> = HashMap::new();
    let (mut over_columns, mut over_walls) = (0, 0);
    for z in &zones {
        let source_id = match &z.source {
            ZoneSource::Column(id) => {
                over_columns += 1;
                id
            }
            ZoneSource::Wall(id) => {
                over_walls += 1;
                id
            }
        };
        let fl = &floors[z.floor];
        let floor = &model.areas[fl.area];
        let section = stiff_section(model, &mut m, &floor.section, &mut made_sections);
        let id = unique(&mut taken, format!("{source_id}~stiff"));
        let mut corners = z.corners.to_vec();
        if (geom::area(&corners) > 0.0) != fl.ccw {
            corners.reverse();
        }
        let nodes = corner_joints(&mut m, &corners, fl.z, &id, &mut node_ids, tol);
        let mut area = floor.clone();
        area.id = Id(id);
        area.nodes = nodes;
        area.section = section;
        area.angle = 0.0;
        area.mesh = None::<AreaMesh>;
        area.user_mesh = None;
        area.modifiers = AreaModifiers::default();
        area.edge_restraints = None;
        area.pier = None;
        area.spandrel = None;
        m.areas.push(area);
    }
    let mut note = format!(
        "Automatic stiff zones: {over_columns} over columns, {over_walls} over walls (areas named <object>~stiff)"
    );
    if !none.is_empty() {
        note.push_str(&format!(
            "; none where no floor is at the top: {}",
            none.join(", ")
        ));
    }
    Ok((Cow::Owned(m), Some(note)))
}

/// The model's flat horizontal floors (not openings, null areas, walls or decks; at least three corners
/// at one level and a non-zero area).
fn flat_floors(
    model: &Model,
    at: &impl Fn(&Id) -> Result<Vec3, Error>,
    tol: f64,
) -> Result<Vec<Floor>, Error> {
    let mut floors = Vec::new();
    for (i, a) in model.areas.iter().enumerate() {
        if a.opening || a.section.is_empty() {
            continue;
        }
        let Some(sec) = model.area_section(&a.section) else {
            continue;
        };
        if matches!(
            sec.property_type,
            Some(AreaPropertyType::Wall | AreaPropertyType::Deck)
        ) || sec.deck.is_some()
        {
            continue;
        }
        let p: Vec<Vec3> = a.nodes.iter().map(at).collect::<Result<_, _>>()?;
        if p.len() < 3 || p.iter().any(|q| (q[2] - p[0][2]).abs() > tol) {
            continue;
        }
        let corners: Vec<P2> = p.iter().map(|q| [q[0], q[1]]).collect();
        let signed = geom::area(&corners);
        if signed.abs() <= tol * tol {
            continue;
        }
        floors.push(Floor {
            area: i,
            z: p[0][2],
            corners,
            thickness: sec.analysed().1,
            ccw: signed > 0.0,
        });
    }
    Ok(floors)
}

/// The floor a point lies on: the thickest one there, then the first.
fn floor_at(floors: &[Floor], p: P2, z: f64, tol: f64) -> Option<usize> {
    let mut best: Option<usize> = None;
    for (k, f) in floors.iter().enumerate() {
        if (f.z - z).abs() <= tol
            && geom::inside(p, &f.corners, tol)
            && best.is_none_or(|b| f.thickness > floors[b].thickness)
        {
            best = Some(k);
        }
    }
    best
}

/// A column's top joint and the plan corners of its section's box there (a round section as a square
/// of the same area), placed by the insertion point; none when the frame is not a vertical column.
fn column_box(
    model: &Model,
    f: &Frame,
    at: &impl Fn(&Id) -> Result<Vec3, Error>,
    tol: f64,
) -> Result<Option<(Vec3, [P2; 4])>, Error> {
    let (a, b) = (at(&f.nodes[0])?, at(&f.nodes[1])?);
    let d = osab_solver::axes::sub(b, a);
    let len = osab_solver::axes::dot(d, d).sqrt();
    if len <= tol || (d[0] * d[0] + d[1] * d[1]).sqrt() >= 1e-3 * len {
        return Ok(None); // not a column
    }
    let sec = model
        .section(&f.section)
        .ok_or_else(|| Error::Invalid(format!("frame {}: unknown section", f.id)))?;
    let round = sec
        .shape
        .as_ref()
        .and_then(|s| s.get("type"))
        .and_then(|t| t.as_str())
        == Some("circle");
    let (depth, width) = match (sec.depth, sec.width) {
        (Some(d), Some(w)) if d > 0.0 && w > 0.0 => (d, w),
        (Some(d), _) if round && d > 0.0 => (d, d),
        _ => return Err(no_size_error(sec)),
    };
    let ax = osab_solver::axes::local_axes(a, b, f.angle);
    let top_is_j = b[2] > a[2];
    let top = if top_is_j { b } else { a };
    // From the top joint to the middle of the section's box.
    let mut centre = top;
    let mut sides = [depth, width];
    if round {
        let s = depth * std::f64::consts::PI.sqrt() / 2.0;
        sides = [s, s];
    }
    if let Some(ins) = &f.insertion {
        centre = inserted_centre(ins, sec, centre, top_is_j, ax, depth, width);
    }
    let corner = |s2: f64, s3: f64| -> P2 {
        [
            centre[0] + s2 * sides[0] / 2.0 * ax[1][0] + s3 * sides[1] / 2.0 * ax[2][0],
            centre[1] + s2 * sides[0] / 2.0 * ax[1][1] + s3 * sides[1] / 2.0 * ax[2][1],
        ]
    };
    Ok(Some((
        top,
        [
            corner(-1.0, -1.0),
            corner(1.0, -1.0),
            corner(1.0, 1.0),
            corner(-1.0, 1.0),
        ],
    )))
}

/// The error for a column section with no size to give its stiff zone.
fn no_size_error(sec: &Section) -> Error {
    Error::Invalid(format!(
        "section {}: an automatic stiff zone needs the section's depth and width (or a shape)",
        sec.id
    ))
}

/// The middle of a column's section box: `centre` (the top joint) moved by the joint offset at the top
/// end and from the cardinal point to the box's middle (mirrors applied to the centroid's offset).
fn inserted_centre(
    ins: &FrameInsertion,
    sec: &Section,
    centre: Vec3,
    top_is_j: bool,
    ax: Axes,
    depth: f64,
    width: f64,
) -> Vec3 {
    let o = if top_is_j { ins.offset_j } else { ins.offset_i };
    let joint: Vec3 = if ins.global {
        o
    } else {
        std::array::from_fn(|k| o[0] * ax[0][k] + o[1] * ax[1][k] + o[2] * ax[2][k])
    };
    let mut c = sec.centroid_offset.unwrap_or([0.0; 2]);
    let [d2, d3] = ins.centroid_from_point(depth, width, c, sec.shear_centre_offset.unwrap_or(c));
    if ins.mirror3 {
        c[0] = -c[0];
    }
    if ins.mirror2 {
        c[1] = -c[1];
    }
    let (m2, m3) = (d2 - c[0], d3 - c[1]);
    std::array::from_fn(|k| centre[k] + joint[k] + m2 * ax[1][k] + m3 * ax[2][k])
}

/// A wall's top edge in plan (the two top corners farthest apart) and its level; none for a flat area
/// (a floor) or a top edge of no length.
fn wall_top_edge(
    w: &Area,
    at: &impl Fn(&Id) -> Result<Vec3, Error>,
    tol: f64,
) -> Result<Option<(P2, P2, f64)>, Error> {
    let p: Vec<Vec3> = w.nodes.iter().map(at).collect::<Result<_, _>>()?;
    let zmax = p.iter().map(|q| q[2]).fold(f64::NEG_INFINITY, f64::max);
    let zmin = p.iter().map(|q| q[2]).fold(f64::INFINITY, f64::min);
    if zmax - zmin <= tol {
        return Ok(None); // a floor
    }
    let tops: Vec<P2> = p
        .iter()
        .filter(|q| q[2] >= zmax - tol)
        .map(|q| [q[0], q[1]])
        .collect();
    // The top edge: the two top corners farthest apart.
    let mut edge: Option<(P2, P2)> = None;
    for i in 0..tops.len() {
        for j in i + 1..tops.len() {
            if edge.is_none_or(|(a, b)| geom::dist(tops[i], tops[j]) > geom::dist(a, b)) {
                edge = Some((tops[i], tops[j]));
            }
        }
    }
    let Some((a, b)) = edge.filter(|(a, b)| geom::dist(*a, *b) > tol) else {
        return Ok(None);
    };
    Ok(Some((a, b, zmax)))
}

/// The corners of a rectangle along the line from `a` to `b`, `t` wide and centred on it, not
/// lengthened at the ends.
fn band_along(a: P2, b: P2, t: f64) -> [P2; 4] {
    let l = geom::dist(a, b);
    let n = [-(b[1] - a[1]) / l * t / 2.0, (b[0] - a[0]) / l * t / 2.0];
    [
        [a[0] - n[0], a[1] - n[1]],
        [b[0] - n[0], b[1] - n[1]],
        [b[0] + n[0], b[1] + n[1]],
        [a[0] + n[0], a[1] + n[1]],
    ]
}

/// `base` if it is not taken yet, else `base2`, `base3` and so on (the first free one), now marked as taken.
fn unique(taken: &mut HashSet<String>, base: String) -> String {
    let mut id = base.clone();
    let mut k = 1;
    while taken.contains(&id) {
        k += 1;
        id = format!("{base}{k}");
    }
    taken.insert(id.clone());
    id
}

/// The id of the Stiff section made from a floor's section (`<floor section>~stiff`, numbered when that
/// id is taken), made and added to `m` the first time it is asked for.
fn stiff_section(
    model: &Model,
    m: &mut Model,
    floor_section: &Id,
    made_sections: &mut HashMap<Id, Id>,
) -> Id {
    match made_sections.get(floor_section) {
        Some(id) => id.clone(),
        None => {
            let mut s = model
                .area_section(floor_section)
                .expect("floor section")
                .clone();
            let base = format!("{}~stiff", s.id);
            let mut id = base.clone();
            let mut k = 1;
            while m.area_sections.iter().any(|x| x.id.0 == id) {
                k += 1;
                id = format!("{base}{k}");
            }
            s.id = Id(id);
            s.slab_type = SlabType::Stiff;
            s.property_type = Some(AreaPropertyType::Slab);
            s.modifiers = AreaModifiers::default();
            s.one_way = false;
            s.stiff_zone = false;
            made_sections.insert(floor_section.clone(), s.id.clone());
            let id = s.id.clone();
            m.area_sections.push(s);
            id
        }
    }
}

/// The joints at a zone's corners at level `z`: a joint of `m` already there, else a new one
/// `<zone>:k` (numbered on when that id is taken) added to `m`.
fn corner_joints(
    m: &mut Model,
    corners: &[P2],
    z: f64,
    id: &str,
    node_ids: &mut HashSet<String>,
    tol: f64,
) -> Vec<Id> {
    let mut nodes = Vec::new();
    for (k, c) in corners.iter().enumerate() {
        let existing = m.nodes.iter().find(|n| {
            (n.x - c[0]).abs() <= tol && (n.y - c[1]).abs() <= tol && (n.z - z).abs() <= tol
        });
        let nid = match existing {
            Some(n) => n.id.clone(),
            None => {
                let nid = Id(unique(node_ids, format!("{id}:{}", k + 1)));
                m.nodes.push(Node {
                    id: nid.clone(),
                    x: c[0],
                    y: c[1],
                    z,
                    in_mesh: None,
                    diaphragm: None,
                });
                nid
            }
        };
        nodes.push(nid);
    }
    nodes
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model(section: &str, top: [f64; 3]) -> Model {
        let text = format!(
            r#"{{"units": {{"force": "kN", "length": "m"}},
            "materials": [{{"id": "c", "E": 25000000, "nu": 0.2}}],
            "sections": [{section}],
            "area_sections": [{{"id": "S", "type": "shell-thin", "material": "c", "thickness": 0.2}}],
            "nodes": [{{"id": "1", "x": 0, "y": 0, "z": 0}}, {{"id": "2", "x": 6, "y": 0, "z": 0}},
                      {{"id": "3", "x": 6, "y": 6, "z": 0}}, {{"id": "4", "x": 0, "y": 6, "z": 0}},
                      {{"id": "b", "x": 3, "y": 3, "z": -3}}, {{"id": "t", "x": {}, "y": {}, "z": {}}}],
            "frames": [{{"id": "C", "type": "frame", "nodes": ["b", "t"], "material": "c", "section": "K"}}],
            "areas": [{{"id": "F", "nodes": ["1", "2", "3", "4"], "section": "S"}}],
            "supports": [{{"node": "b", "fix": "fixed"}}]}}"#,
            top[0], top[1], top[2]
        );
        serde_json::from_str(&text).unwrap()
    }

    #[test]
    fn a_zone_needs_the_section_size() {
        let m = model(
            r#"{"id": "K", "A": 0.24, "I22": 1, "I33": 1, "J": 1, "stiff_zone": true}"#,
            [3.0, 3.0, 0.0],
        );
        let e = with_stiff_zones(&m).unwrap_err().to_string();
        assert!(e.contains("depth and width"), "{e}");
    }

    #[test]
    fn only_columns_ending_on_a_floor_get_one() {
        let sec = r#"{"id": "K", "shape": {"type": "rectangle", "depth": 0.6, "width": 0.4}, "stiff_zone": true}"#;
        let column = with_stiff_zones(&model(sec, [3.0, 3.0, 0.0])).unwrap();
        let zone = column.areas.iter().find(|a| a.id.0 == "C~stiff").unwrap();
        assert_eq!(zone.section.0, "S~stiff");
        let s = column.area_section(&zone.section).unwrap();
        assert_eq!((s.slab_type, s.thickness), (SlabType::Stiff, 0.2));
        // A sloped frame is no column; a column ending above the floor finds no floor.
        for top in [[4.0, 3.0, 0.0], [3.0, 3.0, 1.0]] {
            let m = with_stiff_zones(&model(sec, top)).unwrap();
            assert!(m.areas.iter().all(|a| !a.id.0.ends_with("~stiff")));
        }
    }

    #[test]
    fn a_column_and_wall_with_the_same_id_are_counted_by_kind() {
        let mut m = model(
            r#"{"id": "K", "A": 0.375, "I22": 1, "I33": 1, "J": 1, "depth": 0.75, "width": 0.5, "stiff_zone": true}"#,
            [3.0, 3.0, 0.0],
        );
        m.nodes.extend(
            serde_json::from_str::<Vec<Node>>(
                r#"[{"id": "w1", "x": 0, "y": 0, "z": -3}, {"id": "w2", "x": 6, "y": 0, "z": -3}]"#,
            )
            .unwrap(),
        );
        m.area_sections.push(
            serde_json::from_str(
                r#"{"id": "W", "type": "shell-thin", "material": "c", "thickness": 0.25, "property_type": "wall", "stiff_zone": true}"#,
            )
            .unwrap(),
        );
        m.areas.push(
            serde_json::from_str(r#"{"id": "C", "nodes": ["w1", "w2", "2", "1"], "section": "W"}"#)
                .unwrap(),
        );

        let (_, note) = add(&m).unwrap();
        assert_eq!(
            note.as_deref(),
            Some(
                "Automatic stiff zones: 1 over columns, 1 over walls (areas named <object>~stiff)"
            )
        );
    }
}
