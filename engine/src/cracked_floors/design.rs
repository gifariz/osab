use std::collections::{HashMap, HashSet};

use osab_design::concrete::flexure::{BeamFlexure, Flexure};
use osab_design::concrete::wood_armer::{axial_forces, wood_armer};
use osab_solver::cracked::live_part_id;
use osab_solver::model::cracking::{Cracking, InnerLayer, SlabDesign};
use osab_solver::model::{ComboType, LoadCombination};
use osab_solver::results::{DesignedBeam, DesignedSteel, ElementResults, ShellResults};
use osab_solver::{Error, Id, Model, RunOptions};

use super::elements::{
    beam_geometry, beam_points, frame_objects, no_clear_length, piece_forces, stress_unit, Element,
    FrameObject,
};
use super::PSI;

/// The pattern live load variant's M3 for the piece `frame` at `x` (its results' station) of a design
/// combination with moment `m3` there: `None` where the combination's live part (`live`, by frame) does not bend
/// the frame object the hogging way at both ends of its clear length; otherwise `m3` less the live part's moment
/// plus the pattern live load factor `plf` times the live part's moment less a straight line (the live part as on
/// a simply supported span: the adjacent spans unloaded). The line runs over a group of the object's pieces,
/// between the live part's values where the group starts and ends: a group ends at the object's end and after
/// each piece whose live part hogs at its end, falls along it, and does not fall further into the next piece (an
/// equal value, as across a joint with nothing else on it, ends the group too). An object with a free end (a
/// cantilever) has no simply supported part: its variant is `m3` less the live part's moment.
#[allow(clippy::too_many_arguments)]
fn pattern_variant(
    model: &Model,
    object: &FrameObject,
    frame: usize,
    r: &ElementResults,
    x: f64,
    m3: f64,
    live: &HashMap<&Id, &ElementResults>,
    plf: f64,
) -> Option<f64> {
    let f = &model.frames[frame];
    let mine = live.get(&f.id)?;
    // The clear length's ends along the object (from its end i): the end offsets of its first and last piece.
    let own_offsets = |i: usize| -> Option<[f64; 2]> {
        let g = &model.frames[i];
        let q = live.get(&g.id)?;
        Some(if q.nodes[0] == g.nodes[0] {
            q.offsets
        } else {
            [q.offsets[1], q.offsets[0]]
        })
    };
    let (&(first, _, _), &(last, _, _)) = (object.pieces.first()?, object.pieces.last()?);
    let start = own_offsets(first)?[0];
    let end = object.length - own_offsets(last)?[1];
    let tiny = 1e-9 * object.length.max(1.0);
    if end <= start + tiny {
        return None;
    }
    // Each piece's part of the clear length along the object and the live part's M3 at its two ends.
    let mut parts = Vec::with_capacity(object.pieces.len());
    for &(i, p0, len) in &object.pieces {
        let (s0, s1) = (p0.max(start), (p0 + len).min(end));
        if s1 <= s0 + tiny {
            continue;
        }
        let g = &model.frames[i];
        let q = live.get(&g.id)?;
        parts.push((
            i,
            s0,
            s1,
            piece_forces(g, q, s0 - p0)[5],
            piece_forces(g, q, s1 - p0)[5],
        ));
    }
    let (ma, mb) = (parts.first()?.3, parts.last()?.4);
    // Rounding, on the scale of the live part's moments along the object.
    let eps = 1e-9
        * parts
            .iter()
            .fold(0.0f64, |a, p| a.max(p.3.abs()).max(p.4.abs()));
    // Hogging at both ends: at most a rounding error above zero (a free or pinned end has none).
    if ma > eps || mb > eps {
        return None;
    }
    let ml = mine.forces_at(x)[5];
    if object.free_end {
        return Some(m3 - ml);
    }
    // The design station along the object.
    let p0 = object.pieces.iter().find(|(i, _, _)| *i == frame)?.1;
    let own = if r.nodes[0] == f.nodes[0] {
        x
    } else {
        r.length - x
    };
    let s = p0 + own;
    // The group holding the piece, and the line over it.
    let (mut from, mut held) = ((parts[0].1, ma), false);
    for (k, &(i, _, s1, m0, m1)) in parts.iter().enumerate() {
        held |= i == frame;
        let closes = parts
            .get(k + 1)
            .is_none_or(|next| m1 <= eps && m1 < m0 - eps && next.3 >= m1 - eps);
        if !closes {
            continue;
        }
        if held {
            let (s0, v0) = from;
            let line = v0 + (m1 - v0) * ((s - s0) / (s1 - s0)).clamp(0.0, 1.0);
            return Some(m3 - ml + plf * (ml - line));
        }
        from = (s1, m1);
    }
    None
}

/// The combinations (and the combinations they use) and the load cases under them for a slab design.
pub(super) fn design_parts<'a>(
    model: &'a Model,
    d: &SlabDesign,
) -> Result<(Vec<&'a LoadCombination>, HashSet<&'a Id>), Error> {
    let mut combos: Vec<&'a LoadCombination> = Vec::new();
    let mut cases: HashSet<&'a Id> = HashSet::new();
    let mut todo: Vec<&Id> = d.combos.iter().collect();
    while let Some(id) = todo.pop() {
        if let Some(c) = model.load_combinations.iter().find(|c| &c.id == id) {
            if c.kind != ComboType::LinearAdd {
                return Err(Error::Invalid(format!(
                    "slab design: combination {id} must be Linear Add"
                )));
            }
            if !combos.iter().any(|x| x.id == c.id) {
                combos.push(c);
                for i in &c.items {
                    if let Some(x) = &i.case {
                        todo.push(x);
                    }
                    if let Some(x) = &i.combo {
                        todo.push(x);
                    }
                }
            }
        } else if let Some(c) = model.load_cases.iter().find(|c| &c.id == id) {
            if model.has_steps(&c.id) {
                return Err(Error::Invalid(format!(
                    "slab design: load case {} saves several steps, a combination of the design takes one value: save its last step only",
                    c.id
                )));
            }
            cases.insert(&c.id);
        } else {
            return Err(Error::Invalid(format!(
                "slab design: no load case or combination {id}"
            )));
        }
    }
    Ok((combos, cases))
}

/// `cases` together with every load case they take their stiffness from, transitively.
pub(super) fn with_sources<'a>(model: &'a Model, mut cases: HashSet<&'a Id>) -> HashSet<&'a Id> {
    loop {
        let added: Vec<&'a Id> = model
            .load_cases
            .iter()
            .filter(|c| cases.contains(&c.id))
            .filter_map(Model::case_source)
            .filter(|src| !cases.contains(src))
            .collect();
        if added.is_empty() {
            break;
        }
        cases.extend(added);
    }
    cases
}

/// The slab design of the floor elements (see [`osab_design::concrete`]): the design combinations analysed in a
/// model of their own (the linear cases they use, every result made at the run), then each floor element's
/// bars from its corners' forces.
#[allow(clippy::needless_range_loop)]
pub(super) fn design_floors(
    options: &RunOptions,
    model: &Model,
    settings: &Cracking,
    d: &SlabDesign,
    floors: &[Element],
) -> Result<(Vec<DesignedSteel>, Vec<DesignedBeam>), Error> {
    let (combos, mut cases) = design_parts(model, d)?;
    // The beam design's pattern live load: each design combination's live part, a load case of its own made
    // when the patterns were written into the cases (`live_part_cases`).
    let live_parts: HashMap<&Id, Id> = if settings.crack_beams {
        d.combos
            .iter()
            .map(|id| (id, live_part_id(id)))
            .filter(|(_, case)| model.load_cases.iter().any(|c| &c.id == case))
            .collect()
    } else {
        HashMap::new()
    };
    let mut own: HashSet<Id> = cases
        .iter()
        .map(|id| (*id).clone())
        .chain(live_parts.values().cloned())
        .collect();
    // A case also carries the loads of the case it continues (listed earlier), so that one must reach its end
    // too; a case that only lends its stiffness need not.
    for c in model.load_cases.iter().rev() {
        let before = c.nonlinear.as_ref().and_then(|n| n.continue_from.as_ref());
        if let Some(before) = before.filter(|_| own.contains(&c.id)) {
            own.insert(before.clone());
        }
    }
    for c in &model.load_cases {
        if live_parts.values().any(|x| x == &c.id) {
            cases.insert(&c.id);
        }
    }
    let cases = with_sources(model, cases);
    let mut m = model.clone();
    m.load_cases.retain(|c| cases.contains(&c.id));
    if let Some(c) = m.load_cases.iter().find(|c| c.cracked.is_some()) {
        return Err(Error::Invalid(format!(
            "slab design: load case {} is cracked; the design uses linear cases",
            c.id
        )));
    }
    m.load_combinations = combos.into_iter().cloned().collect();
    m.spectrum_cases.clear();
    m.buckling_cases.clear();
    m.history_cases.clear();
    m.clear_modal();
    m.not_run.clear();
    let mut shells: HashMap<Id, Vec<ShellResults>> = HashMap::new();
    let mut frames: HashMap<Id, Vec<ElementResults>> = HashMap::new();
    let mut wanted: HashSet<&Id> = d.combos.iter().collect();
    wanted.extend(live_parts.values());
    let mut stopped: Option<(Id, String)> = None;
    // The design's own analysis writes nothing to the run log.
    let mut quiet = options.clone();
    quiet.log = Default::default();
    quiet.with_all_results(|options| {
        osab_solver::analyze_with(&m, options, &mut |c| {
            if own.contains(&c.id) {
                let short = c
                    .level
                    .filter(|l| *l < 1.0)
                    .map(|l| format!("at load level {l:.4}"));
                if let Some(why) = c.stopped.clone().or(short) {
                    stopped.get_or_insert_with(|| (c.id.clone(), why));
                }
            }
            if c.step.is_none() && wanted.contains(&c.id) {
                shells.insert(c.id.clone(), c.shells);
                frames.insert(c.id.clone(), c.frames);
            }
            Ok(())
        })
    })?;
    if let Some((id, why)) = stopped {
        return Err(Error::Invalid(
            if let Some(reason) = osab_solver::results::combine::not_run_why(Some(why.as_str())) {
                format!(
                    "slab design: load case {id} was not run ({reason}): bars would come from a part of its loads; to see its results, set the cracked cases not to run"
                )
            } else {
                format!(
                    "slab design: load case {id} stopped ({why}): bars would come from a part of its loads; to see its results, set the cracked cases not to run"
                )
            },
        ));
    }
    let unit = stress_unit(model);
    let psi = PSI / unit;
    let es = settings.rebar_e.unwrap_or(29.0e6 * PSI / unit);
    let index: HashMap<&Id, usize> = floors
        .iter()
        .enumerate()
        .map(|(k, e)| (e.id(model), k))
        .collect();
    let mut out: Vec<DesignedSteel> = floors
        .iter()
        .map(|e| DesignedSteel {
            element: e.id(model).clone(),
            bottom: [0.0; 2],
            top: [0.0; 2],
            as_compression: [[0.0; 2]; 2],
        })
        .collect();
    for id in &d.combos {
        let Some(list) = shells.get(id) else {
            return Err(Error::Invalid(format!(
                "slab design: combination {id} gave no shell forces"
            )));
        };
        for sh in list {
            let Some(&k) = index.get(&sh.element) else {
                continue;
            };
            let Element::Floor { area, .. } = floors[k] else {
                continue;
            };
            let a = &model.areas[area];
            let Some(sec) = model.area_section(&a.section) else {
                continue;
            };
            let (mat_id, h) = sec.analysed();
            let Some(mat) = model.material(mat_id) else {
                continue;
            };
            let Some(fc) = mat.fc else {
                continue;
            };
            let db = settings.bar_diameter;
            let inner = |dir: usize| match settings.inner {
                InnerLayer::One => dir == 0,
                InnerLayer::Two => dir == 1,
            };
            let depth =
                |cover: f64, dir: usize| h - cover - db / 2.0 - if inner(dir) { db } else { 0.0 };
            let flex = |top: bool, dir: usize| {
                let (cover, other) = if top {
                    (settings.cover_top, settings.cover_bottom)
                } else {
                    (settings.cover_bottom, settings.cover_top)
                };
                Flexure {
                    b: 1.0,
                    h,
                    d: depth(cover, dir),
                    // The compression bars: the other face's bars of the same direction, at their own layer.
                    dc: h - depth(other, dir),
                    fc,
                    fy: d.fy,
                    es,
                    phi: d.phi,
                    psi,
                }
            };
            // Each corner once (a triangle's three corners equally, unlike the cracking's element moment). A
            // corner's face steel: its own tension bars or the compression bars the other face's design needs
            // there, the larger.
            let wsum = (sh.corners.len() as f64).max(1.0);
            let mut sum = [[0.0f64; 2]; 2];
            let mut sum_c = [[0.0f64; 2]; 2];
            for c in &sh.corners {
                let (bot, top) = wood_armer(c.M11, c.M22, c.M12);
                let axial = axial_forces(c.F11, c.F22, c.F12);
                for dir in 0..2 {
                    // The corner's axial design force in this direction (tension positive) as the axial force
                    // (compression positive), beneficial compression left out when asked.
                    let mut pu = -axial[dir];
                    if d.ignore_beneficial_axial && pu > 0.0 {
                        pu = 0.0;
                    }
                    let (fb, ft) = (flex(false, dir), flex(true, dir));
                    let (b_t, b_c) = fb.bars(bot[dir], pu);
                    let (t_t, t_c) = ft.bars(top[dir], pu);
                    // Bars for an in-plane tension without a compression block do not count as the other
                    // face's compression bars.
                    let no_block =
                        |f: &Flexure, mu: f64| pu < 0.0 && mu + pu * (f.d - f.h / 2.0) <= 0.0;
                    let b_k = if no_block(&fb, bot[dir]) { 0.0 } else { b_t };
                    let t_k = if no_block(&ft, top[dir]) { 0.0 } else { t_t };
                    sum[0][dir] += b_t.max(t_c);
                    sum[1][dir] += t_t.max(b_c);
                    sum_c[0][dir] += b_k.max(t_c);
                    sum_c[1][dir] += t_k.max(b_c);
                }
            }
            for dir in 0..2 {
                out[k].bottom[dir] = out[k].bottom[dir].max(sum[0][dir] / wsum);
                out[k].top[dir] = out[k].top[dir].max(sum[1][dir] / wsum);
                for f in 0..2 {
                    out[k].as_compression[f][dir] =
                        out[k].as_compression[f][dir].max(sum_c[f][dir] / wsum);
                }
            }
        }
    }
    // The beams: designed at the middle of the clear length (where their cracking takes the moment; an element
    // partly inside an end offset with output stations: see `beam_points`), each face
    // the largest over the combinations the section can carry (a combination it cannot is left out and named).
    let objects = frame_objects(model);
    // Each live part case's results by frame.
    let live_cases: HashMap<&Id, HashMap<&Id, &ElementResults>> = live_parts
        .iter()
        .filter_map(|(combo, case)| {
            let by_frame = frames.get(case)?.iter().map(|r| (&r.element, r)).collect();
            Some((*combo, by_frame))
        })
        .collect();
    let mut beams = Vec::new();
    for e in floors {
        let Element::Beam { frame, .. } = e else {
            continue;
        };
        let f = &model.frames[*frame];
        let Some((b, h, cover_top, cover_bottom, fc)) = beam_geometry(model, settings, f) else {
            continue;
        };
        let flex = BeamFlexure {
            b,
            h,
            cover_top,
            cover_bottom,
            fc,
            fy: d.fy,
            es,
            phi: d.phi,
            psi,
        };
        // A piece wholly inside its end offsets has no clear length: nothing to design there.
        let without = d.combos.iter().find_map(|id| {
            frames
                .get(id)
                .and_then(|list| list.iter().find(|r| r.element == f.id))
        });
        if without.is_some_and(no_clear_length) {
            continue;
        }
        let mut top = 0.0f64;
        let mut bottom = 0.0f64;
        let mut failed = None;
        for id in &d.combos {
            let Some(r) = frames
                .get(id)
                .and_then(|list| list.iter().find(|r| r.element == f.id))
            else {
                continue;
            };
            let x = beam_points(r.length, r.offsets, f.output_stations).0;
            let forces = r.forces_at(x);
            let mut moments = vec![forces[5]];
            // Pattern live load: where the combination's live part bends the frame object the hogging way at both
            // ends of its clear length, the beam is also designed for the combination with that live part replaced
            // by the pattern live load factor times its moment as on a simply supported span (the axial force stays
            // the combination's).
            if let (Some(live), Some(object)) = (live_cases.get(id), objects.get(frame)) {
                if let Some(m3) = pattern_variant(
                    model,
                    object,
                    *frame,
                    r,
                    x,
                    forces[5],
                    live,
                    d.pattern_live_factor,
                ) {
                    moments.push(m3);
                }
            }
            for m3 in moments {
                match flex.bars(m3, forces[0]) {
                    Ok([t, bo]) => {
                        top = top.max(t);
                        bottom = bottom.max(bo);
                    }
                    Err(why) => failed = failed.or(Some(why)),
                }
            }
        }
        beams.push(DesignedBeam {
            element: f.id.clone(),
            top,
            bottom,
            failed,
        });
    }
    out.retain(|s| {
        index
            .get(&s.element)
            .is_some_and(|&k| matches!(floors[k], Element::Floor { .. }))
    });
    Ok((out, beams))
}
