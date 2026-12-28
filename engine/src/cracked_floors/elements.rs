use std::collections::HashMap;

use osab_design::concrete::cracked_section::Section;
use osab_solver::model::cracking::{Bars, BeamBars, Cracking, InnerLayer};
use osab_solver::model::{OutputStations, ShellType};
use osab_solver::results::{DesignedBeam, DesignedSteel};
use osab_solver::{Error, Id, Model};

use super::PSI;

/// A frame object as the analysis has it: its pieces (frames of the model, in order from the object's end
/// i, each pointing the same way) with the distance of each piece's end i from the object's and the piece's
/// length, the object's length, and whether one of its ends is free (nothing else at that joint: no other
/// element, support or spring).
pub(super) struct FrameObject {
    pub(super) pieces: Vec<(usize, f64, f64)>,
    pub(super) length: f64,
    pub(super) free_end: bool,
}

/// The frame objects of the model's frames: a frame the mesh step split, from its pieces (`object`); any
/// other frame on its own. Keyed by each piece's index.
pub(super) fn frame_objects(model: &Model) -> HashMap<usize, std::rc::Rc<FrameObject>> {
    let nodes: HashMap<&Id, [f64; 3]> = model
        .nodes
        .iter()
        .map(|n| (&n.id, [n.x, n.y, n.z]))
        .collect();
    let length =
        |f: &osab_solver::model::Frame| match (nodes.get(&f.nodes[0]), nodes.get(&f.nodes[1])) {
            (Some(a), Some(b)) => {
                ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt()
            }
            _ => 0.0,
        };
    // How many elements, supports and springs each joint has.
    let mut uses: HashMap<&Id, usize> = HashMap::new();
    let joints = model
        .frames
        .iter()
        .flat_map(|f| f.nodes.iter())
        .chain(model.areas.iter().flat_map(|a| a.nodes.iter()))
        .chain(model.links.iter().flat_map(|l| l.nodes.iter()))
        .chain(model.supports.iter().map(|s| &s.node))
        .chain(model.springs.iter().map(|s| &s.node));
    for n in joints {
        *uses.entry(n).or_default() += 1;
    }
    let mut groups: Vec<(Id, Vec<usize>)> = Vec::new();
    let mut at: HashMap<Id, usize> = HashMap::new();
    for (i, f) in model.frames.iter().enumerate() {
        let key = f.object.clone().unwrap_or_else(|| f.id.clone());
        match at.get(&key) {
            Some(&g) => groups[g].1.push(i),
            None => {
                at.insert(key.clone(), groups.len());
                groups.push((key, vec![i]));
            }
        }
    }
    let mut out = HashMap::new();
    for (_, list) in groups {
        let mut s = 0.0;
        let mut pieces = Vec::new();
        for &i in &list {
            let len = length(&model.frames[i]);
            pieces.push((i, s, len));
            s += len;
        }
        let (first, last) = (&model.frames[list[0]], &model.frames[list[list.len() - 1]]);
        let free_end = [&first.nodes[0], &last.nodes[1]]
            .iter()
            .any(|n| uses.get(*n).copied().unwrap_or(0) <= 1);
        let o = std::rc::Rc::new(FrameObject {
            pieces,
            length: s,
            free_end,
        });
        for &i in &list {
            out.insert(i, o.clone());
        }
    }
    out
}

/// A piece's results at `s` from the piece's own end i (results run from the analysed end i).
pub(super) fn piece_forces(
    f: &osab_solver::model::Frame,
    r: &osab_solver::results::ElementResults,
    s: f64,
) -> [f64; 6] {
    if r.nodes[0] == f.nodes[0] {
        r.forces_at(s)
    } else {
        r.forces_at(r.length - s)
    }
}

/// Where a beam element is designed and where its cracking takes its moment (along it from its end i): both at
/// the middle of its clear part; for an element partly inside an end offset whose frame has output stations,
/// the bars from the output station nearest the element's own middle and the moment at the element's middle,
/// inside the offset if it falls there. Two stations equally near the middle: the clear part's middle.
pub(super) fn beam_points(
    length: f64,
    offsets: [f64; 2],
    stations: Option<OutputStations>,
) -> (f64, f64) {
    let (a, b) = (offsets[0], length - offsets[1]);
    let clear_middle = offsets[0] + (length - offsets[0] - offsets[1]) / 2.0;
    let tol = 1e-9 * length.max(1.0);
    let partly = offsets[0] > tol || offsets[1] > tol;
    let Some(st) = stations.filter(|_| partly && b - a > tol) else {
        return (clear_middle, clear_middle);
    };
    let middle = length / 2.0;
    let mut best = (a, (a - middle).abs());
    let mut tie = false;
    for x in st.stations(a, b).into_iter().skip(1) {
        let d = (x - middle).abs();
        if d < best.1 - tol {
            best = (x, d);
            tie = false;
        } else if d <= best.1 + tol {
            tie = true;
        }
    }
    if tie {
        return (clear_middle, clear_middle);
    }
    (best.0, middle)
}

/// Whether a frame's end offsets cover all of it (no clear length).
pub(super) fn no_clear_length(r: &osab_solver::results::ElementResults) -> bool {
    r.length - r.offsets[0] - r.offsets[1] <= 1e-9 * r.length.max(1.0)
}

/// The bar area of a beam face that has none of its own, as a ratio of the gross section (b h).
pub(super) const BEAM_FACE_RATIO: f64 = 0.0033;

/// A cracking element: a floor shell element with two factors (local directions 1 and 2) or a beam frame
/// element with one (on I33; both entries of its factor pair carry it).
#[derive(Debug, Clone, Copy)]
pub(super) enum Element {
    /// Index into the model's areas, and the four sections: (direction 1, direction 2) x (bottom bars,
    /// top bars).
    Floor {
        area: usize,
        bottom: [Section; 2],
        top: [Section; 2],
    },
    /// Index into the model's frames, and the sections with the bottom (-2 face) and with the top (+2 face)
    /// bars in tension.
    Beam {
        frame: usize,
        bottom: Section,
        top: Section,
    },
}

impl Element {
    /// The element's id (an area's or a frame's).
    pub(super) fn id<'a>(&self, model: &'a Model) -> &'a Id {
        match self {
            Element::Floor { area, .. } => &model.areas[*area].id,
            Element::Beam { frame, .. } => &model.frames[*frame].id,
        }
    }

    /// The element's joints.
    pub(super) fn nodes<'a>(&self, model: &'a Model) -> &'a [Id] {
        match self {
            Element::Floor { area, .. } => &model.areas[*area].nodes,
            Element::Beam { frame, .. } => &model.frames[*frame].nodes,
        }
    }
}

/// A cracking beam's width, depth, covers to its top and bottom bars and f'c (as [`elements`] takes them).
pub(super) fn beam_geometry(
    model: &Model,
    settings: &Cracking,
    f: &osab_solver::model::Frame,
) -> Option<(f64, f64, f64, f64, f64)> {
    let sec = model.section(&f.section)?;
    let fc = model.material(&f.material)?.fc?;
    let s = sec.shape.as_ref()?;
    if s.get("type")?.as_str()? != "rectangle" {
        return None;
    }
    let (b, h) = (s.get("width")?.as_f64()?, s.get("depth")?.as_f64()?);
    let default_cover = 0.06 / model.units.metres();
    let (ct, cb) = match &sec.beam_bars {
        Some(x) => (x.cover_top, x.cover_bottom),
        None => (
            settings.beam_cover_top.unwrap_or(default_cover),
            settings.beam_cover_bottom.unwrap_or(default_cover),
        ),
    };
    Some((b, h, ct, cb, fc))
}

/// The model's stress unit in pascals.
pub(super) fn stress_unit(model: &Model) -> f64 {
    model.units.newtons() / model.units.metres().powi(2)
}

/// What [`elements`] gives: the cracking elements, the materials of floors and beams left out for having no
/// concrete type or no f'c, and the sections of beams left out (not a rectangle).
/// The elements that crack, the materials and the beam sections left out (noted), and how many floors and beams
/// could crack but are not considered (`cracking` not set to yes).
type Elements = (Vec<Element>, Vec<String>, Vec<String>, usize);

/// The elements that crack: horizontal (within the floor angle limit) Shell-Thin or Shell-Thick areas of a
/// concrete section with f'c, other than Stiff ones, their section values from `settings`; with
/// `crack_beams`, also horizontal frames of a concrete material with f'c and a rectangular section, their
/// bars from the section's `beam_bars` or the settings' beam covers, a face without an area of its own with
/// `BEAM_FACE_RATIO` x b x h.
pub(super) fn elements(
    model: &Model,
    settings: &Cracking,
    designed: Option<&HashMap<Id, DesignedSteel>>,
    designed_beams: Option<&HashMap<Id, DesignedBeam>>,
) -> Result<Elements, Error> {
    let unit = stress_unit(model);
    let es = settings.rebar_e.unwrap_or(29.0e6 * PSI / unit);
    let nodes: HashMap<&Id, [f64; 3]> = model
        .nodes
        .iter()
        .map(|n| (&n.id, [n.x, n.y, n.z]))
        .collect();
    let limit = model.angle_limits().beam_floor;
    let mut out = Vec::new();
    let mut left_out: Vec<String> = Vec::new();
    let mut not_considered = 0;
    for (i, a) in model.areas.iter().enumerate() {
        let Some(sec) = model.area_section(&a.section) else {
            continue;
        };
        if !matches!(sec.kind, ShellType::ShellThin | ShellType::ShellThick)
            || sec.slab_kind() == osab_solver::model::SlabType::Stiff
            || sec.deck.is_some()
        {
            continue;
        }
        let (mat_id, h) = sec.analysed();
        let Some(mat) = model.material(mat_id) else {
            continue;
        };
        // Steel or other materials never crack; concrete (or a material of no type) without f'c is
        // reported, since its floors then keep their full stiffness.
        if matches!(
            mat.kind,
            Some(osab_solver::model::MaterialType::Steel)
                | Some(osab_solver::model::MaterialType::Other)
        ) {
            continue;
        }
        // Slope of the area's plane from its first three corners.
        let p: Vec<[f64; 3]> = a
            .nodes
            .iter()
            .filter_map(|n| nodes.get(n).copied())
            .collect();
        if p.len() < 3 {
            continue;
        }
        let u = [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]];
        let v = [p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]];
        let nrm = [
            u[1] * v[2] - u[2] * v[1],
            u[2] * v[0] - u[0] * v[2],
            u[0] * v[1] - u[1] * v[0],
        ];
        let horiz = (nrm[0] * nrm[0] + nrm[1] * nrm[1]).sqrt();
        if horiz.atan2(nrm[2].abs()).to_degrees() > limit + 1e-9 {
            continue;
        }
        // A floor that could crack, left at its full stiffness unless it is considered.
        if !model.area_considered_in_cracking(a) {
            not_considered += 1;
            continue;
        }
        // Orthotropic materials do not crack: their floors keep their stiffness (noted).
        if mat.orthotropic.is_some() {
            let tag = format!("{} (orthotropic)", mat.id);
            if !left_out.contains(&tag) {
                left_out.push(tag);
            }
            continue;
        }
        let (Some(osab_solver::model::MaterialType::Concrete), Some(fc)) = (mat.kind, mat.fc)
        else {
            if !left_out.contains(&mat.id.to_string()) {
                left_out.push(mat.id.to_string());
            }
            continue;
        };
        let fr = mat
            .fr
            .unwrap_or_else(|| 4.0 * (fc * unit / PSI).sqrt() * PSI / unit);
        let n = es / mat.e;
        let min_as = settings.min_tension_ratio * h;
        let area_of = |b: &Option<Bars>| b.map_or(0.0, |b| b.bar_area / b.spacing).max(min_as);
        let db = settings.bar_diameter;
        // Depth from the compression face of the outer and inner layer.
        let depth = |cover: f64, inner: bool| h - cover - db / 2.0 - if inner { db } else { 0.0 };
        let inner = |dir: usize| match settings.inner {
            InnerLayer::One => dir == 0,
            InnerLayer::Two => dir == 1,
        };
        // A face's bars per direction: the given bars and the least ratio, or more where the slab design asks.
        // The other face's designed bars of the same direction count as compression bars, at their own layer
        // (given bars do not).
        let own = designed.and_then(|d| d.get(&a.id));
        let make = |cover: f64, other_cover: f64, bars: &Option<Bars>, top: bool| {
            let as_ = area_of(bars);
            [0, 1].map(|dir| {
                let need = own.map_or(0.0, |d| if top { d.top[dir] } else { d.bottom[dir] });
                let comp = own.map_or(0.0, |d| d.as_compression[if top { 0 } else { 1 }][dir]);
                let d = depth(cover, inner(dir));
                if comp > 0.0 {
                    let dc = h - depth(other_cover, inner(dir));
                    Section::beam(1.0, h, as_.max(need), d, comp, dc, n, fr)
                } else {
                    Section::new(h, d, as_.max(need), n, fr)
                }
            })
        };
        if h <= 0.0 || db < 0.0 {
            return Err(Error::Invalid(format!(
                "cracking: area {} has no thickness for its bars",
                a.id
            )));
        }
        out.push(Element::Floor {
            area: i,
            bottom: make(
                settings.cover_bottom,
                settings.cover_top,
                &settings.bottom,
                false,
            ),
            top: make(
                settings.cover_top,
                settings.cover_bottom,
                &settings.top,
                true,
            ),
        });
    }
    let mut beams_left_out: Vec<String> = Vec::new();
    if settings.crack_beams {
        for (i, f) in model.frames.iter().enumerate() {
            if f.kind != osab_solver::model::FrameKind::Frame {
                continue;
            }
            let Some(sec) = model.section(&f.section) else {
                continue;
            };
            let Some(mat) = model.material(&f.material) else {
                continue;
            };
            if matches!(
                mat.kind,
                Some(osab_solver::model::MaterialType::Steel)
                    | Some(osab_solver::model::MaterialType::Other)
            ) {
                continue;
            }
            // Horizontal: the line between its joints within the floor angle limit.
            let (Some(a), Some(b)) = (nodes.get(&f.nodes[0]), nodes.get(&f.nodes[1])) else {
                continue;
            };
            let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
            let run = (d[0] * d[0] + d[1] * d[1]).sqrt();
            if d[2].abs().atan2(run).to_degrees() > limit + 1e-9 {
                continue;
            }
            if !model.frame_considered_in_cracking(f) {
                not_considered += 1;
                continue;
            }
            if mat.orthotropic.is_some() {
                let tag = format!("{} (orthotropic)", mat.id);
                if !left_out.contains(&tag) {
                    left_out.push(tag);
                }
                continue;
            }
            let (Some(osab_solver::model::MaterialType::Concrete), Some(fc)) = (mat.kind, mat.fc)
            else {
                if !left_out.contains(&mat.id.to_string()) {
                    left_out.push(mat.id.to_string());
                }
                continue;
            };
            let rect = sec.shape.as_ref().and_then(|s| {
                (s.get("type")?.as_str()? == "rectangle")
                    .then(|| Some((s.get("width")?.as_f64()?, s.get("depth")?.as_f64()?)))?
            });
            // 60 mm in the model's length unit.
            let default_cover = 0.06 / model.units.metres();
            let bars = sec.beam_bars.unwrap_or(BeamBars {
                cover_top: settings.beam_cover_top.unwrap_or(default_cover),
                cover_bottom: settings.beam_cover_bottom.unwrap_or(default_cover),
                top: 0.0,
                bottom: 0.0,
            });
            let Some((b, h)) = rect else {
                if !beams_left_out.contains(&sec.id.to_string()) {
                    beams_left_out.push(sec.id.to_string());
                }
                continue;
            };
            if b <= 0.0 || h <= 0.0 {
                return Err(Error::Invalid(format!(
                    "cracking: section {} has no size",
                    sec.id
                )));
            }
            let fr = mat
                .fr
                .unwrap_or_else(|| 4.0 * (fc * unit / PSI).sqrt() * PSI / unit);
            let n = es / mat.e;
            // A face's bars: with designed beams the design's (the given bars play no part), otherwise the given
            // bars; a face left without bars has BEAM_FACE_RATIO x b h. Tension bars at least the least ratio of
            // the gross section; the other face's bars in compression.
            let face = |a: f64| if a > 0.0 { a } else { BEAM_FACE_RATIO * b * h };
            let (top_as, bottom_as) = match designed_beams {
                Some(d) => {
                    let own = d.get(&f.id);
                    (
                        face(own.map_or(0.0, |x| x.top)),
                        face(own.map_or(0.0, |x| x.bottom)),
                    )
                }
                None => (face(bars.top), face(bars.bottom)),
            };
            let min_as = settings.min_tension_ratio * b * h;
            out.push(Element::Beam {
                frame: i,
                bottom: Section::beam(
                    b,
                    h,
                    bottom_as.max(min_as),
                    h - bars.cover_bottom,
                    top_as,
                    bars.cover_top,
                    n,
                    fr,
                ),
                top: Section::beam(
                    b,
                    h,
                    top_as.max(min_as),
                    h - bars.cover_top,
                    bottom_as,
                    bars.cover_bottom,
                    n,
                    fr,
                ),
            });
        }
    }
    Ok((out, left_out, beams_left_out, not_considered))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beam_points_of_elements_partly_inside_an_end_offset() {
        // No spacing, or no offset: the clear part's middle for both.
        assert_eq!(beam_points(24.0, [12.0, 0.0], None), (18.0, 18.0));
        assert_eq!(
            beam_points(24.0, [0.0, 0.0], Some(OutputStations::MaxSpacing(10.0))),
            (12.0, 12.0)
        );
        // Stations 12 and 24; the element's middle is the station at 12.
        assert_eq!(
            beam_points(24.0, [12.0, 0.0], Some(OutputStations::MaxSpacing(12.0))),
            (12.0, 12.0)
        );
        // Offset 6: stations 6, 15, 24: bars at 15, moment at 12; offset 18: stations 18
        // and 24: bars at 18, moment at 12, inside the offset.
        assert_eq!(
            beam_points(24.0, [6.0, 0.0], Some(OutputStations::MaxSpacing(12.0))),
            (15.0, 12.0)
        );
        assert_eq!(
            beam_points(24.0, [18.0, 0.0], Some(OutputStations::MaxSpacing(12.0))),
            (18.0, 12.0)
        );
        // The same at spacing 5: stations 6, 10.5, 15, 19.5, 24: bars at 10.5.
        let (x, m) = beam_points(24.0, [6.0, 0.0], Some(OutputStations::MaxSpacing(5.0)));
        assert!((x - 10.5).abs() < 1e-12 && m == 12.0);
        // The same at end j (an element drawn the other way).
        let (x, m) = beam_points(24.0, [0.0, 6.0], Some(OutputStations::MaxSpacing(5.0)));
        assert!((x - 13.5).abs() < 1e-12 && m == 12.0);
        // Two stations equally near the middle (offsets 3 and 3 at spacing 6: stations 3, 9, 15, 21): the clear
        // part's middle for both.
        assert_eq!(
            beam_points(24.0, [3.0, 3.0], Some(OutputStations::MaxSpacing(6.0))),
            (12.0, 12.0)
        );
        // A clear part shorter than the spacing: its two ends are the stations.
        assert_eq!(
            beam_points(24.0, [20.0, 0.0], Some(OutputStations::MaxSpacing(12.0))),
            (20.0, 12.0)
        );
        // At least 4 stations: the clear part 6..24 gives 6, 12, 18, 24: the element's middle is one.
        assert_eq!(
            beam_points(24.0, [6.0, 0.0], Some(OutputStations::MinNumber(4))),
            (12.0, 12.0)
        );
    }

    #[test]
    fn output_stations_divide_the_clear_part() {
        let s = OutputStations::MaxSpacing(5.0).stations(6.0, 24.0);
        assert_eq!(s.len(), 5);
        assert!((s[1] - 10.5).abs() < 1e-12 && s[4] == 24.0);
        assert_eq!(
            OutputStations::MaxSpacing(12.0).stations(0.0, 24.0),
            [0.0, 12.0, 24.0]
        );
        assert_eq!(
            OutputStations::MaxSpacing(30.0).stations(0.0, 24.0),
            [0.0, 24.0]
        );
        assert_eq!(
            OutputStations::MinNumber(3).stations(0.0, 24.0),
            [0.0, 12.0, 24.0]
        );
        assert_eq!(
            OutputStations::MinNumber(1).stations(0.0, 24.0),
            [0.0, 24.0]
        );
    }
}
