//! Header, stories, grids and the definitions: diaphragms, materials, frame sections, slab and wall
//! properties, pier and spandrel names.

use std::collections::HashMap;

use osab_solver::model::{
    AreaPropertyType, BeyondLast, HingeKind, Hysteresis, LawKind, MaterialType, OneSided,
    ShellType, SlabType, Variation, LINK_DIRECTIONS,
};
use osab_solver::Id;
use serde_json::Value;

use super::super::rules::SHELL_MODIFIER_KEYS;
use super::{number, text, word, Out, VERSION};
use crate::core::spring_sides::{point_side, spaced_option};
use crate::text::keyword::Token;

/// Frame section modifier keys, in the order of `FrameModifiers::as_array`.
const SECTION_MODIFIER_KEYS: [&str; 8] = [
    "AMOD", "A2MOD", "A3MOD", "JMOD", "I2MOD", "I3MOD", "MMOD", "WMOD",
];

pub(super) fn program(out: &mut Out) {
    out.section("PROGRAM INFORMATION");
    out.record(
        "PROGRAM",
        vec![text("ETABS"), word("VERSION"), text(VERSION)],
    );
    out.section("CONTROLS");
    let units: Vec<_> = out.report.source.units.iter().map(|u| text(u)).collect();
    out.record("UNITS", units);
    let title = out.m.title.clone();
    let mut titles = title.splitn(2, " / ");
    for key in ["TITLE1", "TITLE2"] {
        if let Some(t) = titles.next().filter(|t| !t.is_empty()) {
            let t = out.quoted(t);
            out.record(key, vec![t]);
        }
    }
    if let Some(t) = out.m.merge_tolerance {
        out.record("PREFERENCE", vec![word("MERGETOL"), number(t)]);
    }
}

pub(super) fn stories(out: &mut Out) {
    out.section("STORIES - IN SEQUENCE FROM TOP");
    let levels = out.levels.clone();
    for i in (0..levels.len()).rev() {
        let name = out.quoted(&levels[i].0 .0);
        let r = if i == 0 {
            vec![name, word("ELEV"), number(levels[0].1)]
        } else {
            vec![name, word("HEIGHT"), number(levels[i].1 - levels[i - 1].1)]
        };
        out.record("STORY", r);
    }
    out.report.count("stories", levels.len());
}

/// The app's grid (the prepared model always has one: the format needs a grid system).
pub(super) fn grids(out: &mut Out) {
    out.section("GRIDS");
    let Some(g) = out.m.gui.as_ref().and_then(|g| g.get("grid")).cloned() else {
        return;
    };
    let bubble = g.get("bubble").and_then(Value::as_f64);
    let systems = g
        .get("systems")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let main_x = g
        .get("x")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let main_y = g
        .get("y")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let main_has_name = g.get("name").and_then(Value::as_str).is_some();
    let write_main =
        systems.is_empty() || main_has_name || !main_x.is_empty() || !main_y.is_empty();

    let mut general_count = g
        .get("general")
        .and_then(Value::as_array)
        .map_or(0, Vec::len);
    let mut story_range_count = 0usize;

    if let Some(planes) = g.get("planes").and_then(Value::as_array) {
        if !planes.is_empty() {
            out.report.not_written(
                "grid.planes",
                "reference planes: no ETABS text spelling checked",
                planes.len(),
            );
        }
    }

    if write_main {
        let name = g
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("G1")
            .to_string();
        write_grid_system(out, &name, 0.0, 0.0, 0.0, bubble, &main_x, &main_y);
    }

    for sys in &systems {
        let name = sys
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("G2")
            .to_string();
        let x0 = sys.get("x0").and_then(Value::as_f64).unwrap_or(0.0);
        let y0 = sys.get("y0").and_then(Value::as_f64).unwrap_or(0.0);
        let rot = sys.get("rotation").and_then(Value::as_f64).unwrap_or(0.0);
        let xs = sys
            .get("x")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let ys = sys
            .get("y")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        write_grid_system(out, &name, x0, y0, rot, bubble, &xs, &ys);
        if sys.get("bottom").and_then(Value::as_str).is_some()
            || sys.get("top").and_then(Value::as_str).is_some()
        {
            story_range_count += 1;
        }
        if let Some(gen_lines) = sys.get("general").and_then(Value::as_array) {
            general_count += gen_lines.len();
        }
    }

    if story_range_count > 0 {
        out.report.not_written(
            "grid.story-range",
            "a grid system's story range: no ETABS text spelling checked",
            story_range_count,
        );
    }
    if general_count > 0 {
        out.report.not_written(
            "grid.general",
            "general grid lines: no ETABS text spelling checked",
            general_count,
        );
    }
}

#[allow(clippy::too_many_arguments)]
fn write_grid_system(
    out: &mut Out,
    name: &str,
    x0: f64,
    y0: f64,
    rot: f64,
    bubble: Option<f64>,
    xs: &[Value],
    ys: &[Value],
) {
    let name_t = out.quoted(name);
    let mut r = vec![name_t, word("TYPE"), text("CARTESIAN")];
    if x0 != 0.0 {
        r.extend([word("UX"), number(x0)]);
    }
    if y0 != 0.0 {
        r.extend([word("UY"), number(y0)]);
    }
    if rot != 0.0 {
        r.extend([word("RZ"), number(rot)]);
    }
    if let Some(b) = bubble {
        r.extend([word("BUBBLESIZE"), number(b)]);
    }
    out.record("GRIDSYSTEM", r);
    for (dir, lines) in [("X", xs), ("Y", ys)] {
        for l in lines {
            let label = l
                .get("label")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let (n, label) = (out.quoted(name), out.quoted(&label));
            let mut r = vec![
                n,
                word("LABEL"),
                label,
                word("DIR"),
                text(dir),
                word("COORD"),
                number(l.get("coord").and_then(Value::as_f64).unwrap_or(0.0)),
                word("VISIBLE"),
                text(if l.get("visible") == Some(&Value::Bool(false)) {
                    "No"
                } else {
                    "Yes"
                }),
            ];
            match l.get("bubble").and_then(Value::as_str) {
                Some("end") => r.extend([word("BUBBLELOC"), text("End")]),
                Some("start") => r.extend([word("BUBBLELOC"), text("Start")]),
                _ => {}
            }
            out.record("GRID", r);
        }
    }
}

pub(super) fn diaphragms(out: &mut Out) {
    out.section("DIAPHRAGM NAMES");
    for d in &out.m.diaphragms.clone() {
        let n = out.quoted(&d.id.0);
        let kind = if d.semi_rigid { "SEMIRIGID" } else { "RIGID" };
        out.record("DIAPHRAGM", vec![n, word("TYPE"), word(kind)]);
    }
    out.report.count("diaphragms", out.m.diaphragms.len());
}

pub(super) fn materials(out: &mut Out) {
    out.section("MATERIAL PROPERTIES");
    for mat in &out.m.materials.clone() {
        let kind = match mat.kind {
            Some(MaterialType::Steel) => "Steel",
            Some(MaterialType::Concrete) => "Concrete",
            _ => "Other",
        };
        let n = out.quoted(&mat.id.0);
        out.record(
            "MATERIAL",
            vec![
                n.clone(),
                word("TYPE"),
                text(kind),
                word("WEIGHTPERVOLUME"),
                number(mat.weight),
            ],
        );
        if let Some(o) = mat.orthotropic {
            // `E1 E2 E3`, `U1 U2 U3` (u12, u13, u23), then `G1 G2 G3` (g12, g13, g23), as the program writes them.
            let mut r = vec![n.clone(), word("SYMTYPE"), text("Orthotropic")];
            for (keys, v) in [(["E1", "E2", "E3"], o.e), (["U1", "U2", "U3"], o.nu)] {
                for (k, v) in keys.into_iter().zip(v) {
                    r.extend([word(k), number(v)]);
                }
            }
            out.record("MATERIAL", r);
            let mut r = vec![n.clone()];
            for (k, v) in ["G1", "G2", "G3"].into_iter().zip(o.g) {
                r.extend([word(k), number(v)]);
            }
            out.record("MATERIAL", r);
        } else {
            let mut r = vec![
                n.clone(),
                word("SYMTYPE"),
                text("Isotropic"),
                word("E"),
                number(mat.e),
            ];
            if let Some(nu) = mat.nu {
                r.extend([word("U"), number(nu)]);
            }
            out.record("MATERIAL", r);
        }
        let mut r = vec![n.clone()];
        for (key, v) in [("FY", mat.fy), ("FU", mat.fu), ("FC", mat.fc)] {
            if let Some(v) = v {
                r.extend([word(key), number(v)]);
            }
        }
        if r.len() > 1 {
            out.record("MATERIAL", r);
        }
        if let Some(t) = &mat.time {
            let active =
                t.aging == Some(true) || t.creep == Some(true) || t.shrinkage == Some(true);
            if active {
                let code = match t.code.as_deref() {
                    Some("ceb-fip-2010") => "CEBFIP2010",
                    _ => "CEBFIP90",
                };
                let mut r = vec![n.clone()];
                if let Some(v) = t.aging {
                    r.extend([
                        word("TIMEDEPENDENTE"),
                        text(if v { "Yes" } else { "No" }),
                        word("MODULUSFACTOR"),
                        number(1.0),
                    ]);
                }
                if let Some(v) = t.creep {
                    r.extend([
                        word("TIMEDEPENDENTCREEP"),
                        text(if v { "Yes" } else { "No" }),
                        word("CREEPFACTOR"),
                        number(1.0),
                    ]);
                }
                if let Some(v) = t.shrinkage {
                    r.extend([
                        word("TIMEDEPENDENTSHRINKAGE"),
                        text(if v { "Yes" } else { "No" }),
                        word("SHRINKAGEFACTOR"),
                        number(1.0),
                    ]);
                }
                r.extend([word("TIMEDEPCONCCODE"), text(code)]);
                let mut unseen = false;
                if let Some(h) = t.humidity {
                    if (h - 0.5).abs() > 1e-9 {
                        r.extend([word("RELHUMIDITY"), number(h * 100.0)]);
                        unseen = true;
                    }
                }
                if let Some(ts) = t.shrinkage_start {
                    if ts.abs() > 1e-9 {
                        r.extend([word("SHRINKSTARTAGE"), number(ts)]);
                        unseen = true;
                    }
                }
                if unseen {
                    out.report.note(format!(
                        "material {} time-dependent parameters: not seen in a text of this code",
                        mat.id
                    ));
                }
                out.record("MATERIAL", r);
            }
        }
        if let Some(nl) = &mat.nonlinear {
            let hyst = match nl.hysteresis {
                osab_solver::model::MaterialRule::Concrete => "Concrete",
                osab_solver::model::MaterialRule::Kinematic => "Kinematic",
                osab_solver::model::MaterialRule::Takeda => "Takeda",
                osab_solver::model::MaterialRule::Pivot => "Pivot",
                osab_solver::model::MaterialRule::Isotropic => "Isotropic",
            };
            let mut r = vec![n.clone(), word("HYSTYPE"), text(hyst)];
            if let Some(ef) = nl.energy_factor {
                r.extend([word("ENERGYDEGFACT"), number(ef)]);
            }
            if let Some(pv) = nl.pivot {
                r.extend([
                    word("ALPHA1"),
                    number(pv.alpha1),
                    word("ALPHA2"),
                    number(pv.alpha2),
                    word("BETA1"),
                    number(pv.beta1),
                    word("BETA2"),
                    number(pv.beta2),
                ]);
                if let Some(eta) = pv.eta {
                    r.extend([word("ETA"), number(eta)]);
                }
            }
            r.extend([word("SSTYPE"), text("User")]);
            if let Some(lims) = &nl.limits {
                for (name, t_key, c_key) in [
                    ("IO", "IOTENSION", "IOCOMPRESSION"),
                    ("LS", "LSTENSION", "LSCOMPRESSION"),
                    ("CP", "CPTENSION", "CPCOMPRESSION"),
                ] {
                    if let Some(sl) = lims.get(&Id(name.to_string())) {
                        if let Some(t) = sl.tension {
                            r.extend([word(t_key), number(t)]);
                        }
                        if let Some(c) = sl.compression {
                            r.extend([word(c_key), number(-c)]);
                        }
                    }
                }
            }
            out.record("MATERIAL", r);
            let f_ref = super::super::wall_fibers::material_f_ref(mat);
            for &[eps, sig] in &nl.points {
                let se = if mat.e > 0.0 && f_ref > 0.0 {
                    eps * mat.e / f_ref
                } else {
                    eps
                };
                let sf = if f_ref > 0.0 { sig / f_ref } else { sig };
                let mut pr = vec![
                    n.clone(),
                    word("STRAIN"),
                    number(se),
                    word("STRESS"),
                    number(sf),
                ];
                if eps == 0.0 && sig == 0.0 {
                    pr.extend([word("POINTID"), text("A")]);
                }
                out.record("MATERIAL", pr);
            }
        }
    }
    out.report.count("materials", out.m.materials.len());
}

/// The bar of cracked floors (the slab design preference's bar size): `REBARDEFINITION "OSAB1" AREA a DIA d`.
pub(super) fn rebar(out: &mut Out) {
    let Some(c) = out.m.cracking.clone() else {
        return;
    };
    out.section("REBAR DEFINITIONS");
    let d = c.bar_diameter;
    out.record(
        "REBARDEFINITION",
        vec![
            text(CRACK_BAR),
            word("AREA"),
            number(std::f64::consts::PI / 4.0 * d * d),
            word("DIA"),
            number(d),
        ],
    );
}

/// The bar size written for cracked floors.
pub(super) const CRACK_BAR: &str = "OSAB1";

/// The material of each frame section: the one its frames use (the prepared model has one per section), or the
/// frames that a stage changes to it, else the model's first.
fn section_materials(out: &Out) -> HashMap<Id, Id> {
    let mut map: HashMap<Id, Id> = HashMap::new();
    for f in &out.m.frames {
        if !f.section.0.is_empty() {
            map.entry(f.section.clone())
                .or_insert_with(|| f.material.clone());
        }
    }
    let first = out
        .m
        .materials
        .first()
        .map(|m| m.id.clone())
        .unwrap_or_default();
    // A nonprismatic section's segment sections are of its material.
    for s in &out.m.sections {
        let (Some(np), Some(mat)) = (&s.nonprismatic, map.get(&s.id).cloned()) else {
            continue;
        };
        for g in &np.segments {
            for id in [&g.start, &g.end] {
                map.entry(id.clone()).or_insert_with(|| mat.clone());
            }
        }
    }
    // A filled or encased section is of its steel (`MATERIAL`), and so is an encased section's core.
    for s in &out.m.sections {
        let Some(steel) = s
            .shape
            .as_ref()
            .and_then(|v| v.get("material"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        map.insert(s.id.clone(), Id(steel.to_string()));
        if s.shape.as_ref().is_some_and(|v| v.get("core").is_some()) {
            map.insert(Id(super::prepare::core_id(&s.id)), Id(steel.to_string()));
        }
    }
    let frames: HashMap<&Id, &Id> = out.m.frames.iter().map(|f| (&f.id, &f.material)).collect();
    for ch in out
        .m
        .load_cases
        .iter()
        .flat_map(|c| c.stages())
        .flat_map(|s| &s.change)
    {
        if let Some(g) = crate::core::stages::group_by_name(out.m, &ch.group) {
            if let Some(mat) = g.frames.iter().filter_map(|f| frames.get(f)).next() {
                map.entry(ch.section.clone())
                    .or_insert_with(|| (*mat).clone());
            }
        }
    }
    for s in &out.m.sections {
        map.entry(s.id.clone()).or_insert_with(|| first.clone());
    }
    map
}

pub(super) fn frame_sections(out: &mut Out) {
    out.section("FRAME SECTIONS");
    let mats = section_materials(out);
    let mut embedded: Vec<(Token, String)> = Vec::new();
    for s in &out.m.sections.clone() {
        let n = out.quoted(&s.id.0);
        // The text gives a nonprismatic section no material and no modifiers (its segments' sections have them).
        if s.nonprismatic.is_some() {
            out.record("FRAMESECTION", vec![n, word("SHAPE"), text("Nonprismatic")]);
            continue;
        }
        let mat = out.quoted(&mats[&s.id].0);
        let mut r = vec![n.clone(), word("MATERIAL"), mat];
        let shape = s.shape.clone().unwrap_or(Value::Null);
        let dim = |k: &str| number(shape.get(k).and_then(Value::as_f64).unwrap_or(0.0));
        match shape.get("type").and_then(Value::as_str) {
            Some("rectangle") => r.extend([
                word("SHAPE"),
                text("Concrete Rectangular"),
                word("D"),
                dim("depth"),
                word("B"),
                dim("width"),
            ]),
            Some("circle") => r.extend([
                word("SHAPE"),
                text("Concrete Circle"),
                word("D"),
                dim("diameter"),
            ]),
            Some("i") => {
                r.extend([
                    word("SHAPE"),
                    text("Steel I/Wide Flange"),
                    word("D"),
                    dim("depth"),
                    word("B"),
                    dim("width"),
                    word("TF"),
                    dim("flange"),
                    word("TW"),
                    dim("web"),
                ]);
                // A bottom flange of its own (missing: the same as the top).
                for (key, field) in [("BB", "bottom_width"), ("TFB", "bottom_flange")] {
                    if let Some(v) = shape.get(field).and_then(Value::as_f64) {
                        r.extend([word(key), number(v)]);
                    }
                }
            }
            Some(kind) if other_shape(&mut r, kind, &shape, out) => {}
            _ => {
                r.extend([word("SHAPE"), text("General")]);
                if let Some(d) = s.depth {
                    r.extend([word("D"), number(d)]);
                }
                if let Some(b) = s.width {
                    r.extend([word("B"), number(b)]);
                }
                r.extend([
                    word("AREA"),
                    number(s.A),
                    word("AS2"),
                    number(s.As2),
                    word("AS3"),
                    number(s.As3),
                    word("I33"),
                    number(s.I33),
                    word("I22"),
                    number(s.I22),
                    word("TORSION"),
                    number(s.J),
                ]);
            }
        }
        if s.stiff_zone {
            r.extend([word("AUTORIGIDZONEAREA"), text("Yes")]);
        }
        if let Some(ns) = s.notional_size {
            r.extend([word("NOTIONALUSERVALUE"), number(ns)]);
        }
        out.record("FRAMESECTION", r);
        if shape.get("core").is_some() {
            embedded.push((n.clone(), super::prepare::core_id(&s.id)));
        }
        let mods = s.modifiers.as_array();
        if mods != [1.0; 8] {
            let mut r = vec![n];
            for (k, v) in SECTION_MODIFIER_KEYS.iter().zip(mods) {
                r.extend([word(k), number(v)]);
            }
            out.record("FRAMESECTION", r);
        }
    }
    // The cores of encased sections, once every section is defined (the program's order).
    for (n, core) in embedded {
        let c = out.quoted(&core);
        out.record("FRAMESECTION", vec![n, word("EMBEDDEDSECTION"), c]);
    }
    out.report.count("frame sections", out.m.sections.len());
}

/// The program's records of the shapes other than rectangle, circle and I:
/// `SHAPE "Steel Channel" D B TF TW` and the others, `DIS` the gap of double shapes, `TWB` the web at
/// the tip of a concrete tee or L (`IGNOREFLANGEAREA "No"`: the whole shape), `T` a pipe's wall, `BB` a
/// trapezoid's bottom, the second material of filled (`FILLMATERIAL`) and encased (`ENCASEMENTMATERIAL`)
/// sections, and an AISC section by its name with `FILE "AISC16"`. False for a shape it does not write.
fn other_shape(r: &mut Vec<Token>, kind: &str, shape: &Value, out: &mut Out) -> bool {
    let dim = |k: &str| number(shape.get(k).and_then(Value::as_f64).unwrap_or(0.0));
    let plates = |r: &mut Vec<Token>| {
        r.extend([
            word("D"),
            dim("depth"),
            word("B"),
            dim("width"),
            word("TF"),
            dim("flange"),
            word("TW"),
            dim("web"),
        ])
    };
    let name = match kind {
        "channel" => "Steel Channel",
        "tee" => "Steel Tee",
        "angle" => "Steel Angle",
        "box" => "Steel Tube",
        "cross" => "Concrete Cross",
        "double_angle" => "Steel Double Angle",
        "double_channel" => "Steel Double Channel",
        "concrete_tee" => "Concrete Tee",
        "concrete_l" => "Concrete L",
        "pipe" => "Steel Pipe",
        "concrete_pipe" => "Concrete Pipe",
        "trapezoid" => "Concrete Trapezoid",
        "filled_tube" => "Filled Steel Tube",
        "filled_pipe" => "Filled Steel Pipe",
        "encased_rectangle" => "Concrete Encasement Rectangle",
        "encased_circle" => "Concrete Encasement Circle",
        "aisc" => {
            let n = shape.get("name").and_then(Value::as_str).unwrap_or("");
            r.extend([word("SHAPE"), text(n), word("FILE"), text("AISC16")]);
            return true;
        }
        _ => return false,
    };
    r.extend([word("SHAPE"), text(name)]);
    let second = |key: &str| {
        shape
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    match kind {
        "channel" | "tee" | "angle" | "box" | "cross" => plates(r),
        "double_angle" | "double_channel" => {
            plates(r);
            r.extend([word("DIS"), dim("gap")]);
        }
        "concrete_tee" | "concrete_l" => {
            plates(r);
            if shape.get("web_tip").is_some() {
                r.extend([word("TWB"), dim("web_tip")]);
            }
            r.extend([word("IGNOREFLANGEAREA"), text("No")]);
        }
        "pipe" | "concrete_pipe" => r.extend([word("D"), dim("diameter"), word("T"), dim("wall")]),
        "trapezoid" => r.extend([
            word("D"),
            dim("depth"),
            word("B"),
            dim("width"),
            word("BB"),
            dim("bottom_width"),
        ]),
        "filled_tube" => {
            plates(r);
            let f = out.quoted(&second("fill"));
            r.extend([word("FILLMATERIAL"), f]);
        }
        "filled_pipe" => {
            r.extend([word("D"), dim("diameter"), word("T"), dim("wall")]);
            let f = out.quoted(&second("fill"));
            r.extend([word("FILLMATERIAL"), f]);
        }
        "encased_rectangle" => {
            r.extend([word("D"), dim("depth"), word("B"), dim("width")]);
            let f = out.quoted(&second("encasement"));
            r.extend([word("ENCASEMENTMATERIAL"), f]);
        }
        "encased_circle" => {
            r.extend([word("D"), dim("diameter")]);
            let f = out.quoted(&second("encasement"));
            r.extend([word("ENCASEMENTMATERIAL"), f]);
        }
        _ => {}
    }
    true
}

/// The segments of nonprismatic sections, from end i: `NONPRISMATICSECTION "n" STARTSEC "a" ENDSEC "b"
/// VLENGTH v | FLENGTH l VARI3 "CUBIC" VARI2 "LINEAR"`.
pub(super) fn nonprismatic_sections(out: &mut Out) {
    let np: Vec<_> = out
        .m
        .sections
        .iter()
        .filter_map(|s| s.nonprismatic.clone().map(|n| (s.id.clone(), n)))
        .collect();
    if np.is_empty() {
        return;
    }
    out.section("NONPRISMATIC SECTIONS");
    let vari = |v: Variation| {
        text(match v {
            Variation::Linear => "LINEAR",
            Variation::Parabolic => "PARABOLIC",
            Variation::Cubic => "CUBIC",
        })
    };
    for (id, n) in np {
        for g in &n.segments {
            let mut r = vec![
                out.quoted(&id.0),
                word("STARTSEC"),
                out.quoted(&g.start.0),
                word("ENDSEC"),
                out.quoted(&g.end.0),
            ];
            match (g.length, g.var_length) {
                (Some(l), _) => r.extend([word("FLENGTH"), number(l)]),
                (None, v) => r.extend([word("VLENGTH"), number(v.unwrap_or(1.0))]),
            }
            r.extend([word("VARI3"), vari(g.ei33), word("VARI2"), vari(g.ei22)]);
            out.record("NONPRISMATICSECTION", r);
        }
    }
}

/// Linear link properties: `LINKPROP "p" TYPE "LINEAR"`, one `DOF "Ux" [FIXED "Yes"] [DJ d]` record per direction
/// used, then the springs' stiffnesses on one record. A shear distance is written on a fixed direction too
/// (the program writes none there; whether it reads one is checked by a round trip).
pub(super) fn link_props(out: &mut Out) {
    if out.m.link_properties.is_empty() {
        return;
    }
    out.section("LINK PROPERTIES");
    for p in &out.m.link_properties.clone() {
        let n = out.quoted(&p.id.0);
        let has_plastic = p.nonlinear.values().any(|law| law.law == LawKind::Plastic);
        let has_multilinear = p
            .nonlinear
            .values()
            .any(|law| law.law == LawKind::Multilinear);
        let axial = p.nonlinear.get("U1");
        let uses_ke = has_plastic || has_multilinear || axial.is_some();
        let kind = match axial.map(|law| law.law) {
            Some(LawKind::Gap) => "GAP",
            Some(LawKind::Hook) => "HOOK",
            Some(LawKind::Plastic) => "MULTILINEAR PLASTIC",
            Some(LawKind::Multilinear) => "MULTILINEAR ELASTIC",
            None if has_plastic => "MULTILINEAR PLASTIC",
            None if has_multilinear => "MULTILINEAR ELASTIC",
            None => "LINEAR",
        };
        out.record("LINKPROP", vec![n.clone(), word("TYPE"), text(kind)]);
        let mut springs = vec![n.clone()];
        for dof in LINK_DIRECTIONS {
            let fixed = p.fixed.iter().any(|d| d == dof);
            let k = p.stiffness.get(dof).copied();
            let dj = match dof {
                "U2" => p.dj2,
                "U3" => p.dj3,
                _ => 0.0,
            };
            let law = p.nonlinear.get(dof);
            if !fixed && k.is_none() && dj == 0.0 && law.is_none() {
                continue;
            }
            let mut r = vec![n.clone(), word("DOF"), text(dof)];
            if fixed {
                r.extend([word("FIXED"), text("Yes")]);
            }
            if dj != 0.0 {
                r.extend([word("DJ"), number(dj)]);
            }
            if let (false, Some(k)) = (fixed, k) {
                if uses_ke {
                    r.extend([word("KE"), number(k)]);
                } else {
                    springs.extend([word(&format!("{dof}STIFF")), number(k)]);
                }
            }
            if let Some(law) = law {
                match law.law {
                    LawKind::Gap | LawKind::Hook => {
                        r.extend([
                            word("NONLIN"),
                            text("Yes"),
                            word("K"),
                            number(law.stiffness),
                            word("OPEN"),
                            number(law.opening),
                        ]);
                    }
                    LawKind::Multilinear => {
                        if dof == "U1" {
                            r.extend([word("NONLIN"), text("Yes")]);
                        } else {
                            out.report.not_written(
                                &format!("link_properties[].nonlinear.{dof}"),
                                "only U1 can have a multilinear elastic law",
                                1,
                            );
                        }
                    }
                    LawKind::Plastic => {
                        r.extend([word("NONLIN"), text("Yes")]);
                        let hyst = match law.hysteresis {
                            Some(Hysteresis::Kinematic) | None => "Kinematic",
                            Some(Hysteresis::Isotropic) => "Isotropic",
                            Some(Hysteresis::Takeda) => "Takeda",
                            Some(Hysteresis::Pivot) => "Pivot",
                        };
                        r.extend([word("HYSTYPE"), text(hyst)]);
                        if law.hysteresis == Some(Hysteresis::Pivot) {
                            if let Some(pv) = &law.pivot {
                                r.extend([
                                    word("ALPHA1"),
                                    number(pv.alpha1),
                                    word("ALPHA2"),
                                    number(pv.alpha2),
                                    word("BETA1"),
                                    number(pv.beta1),
                                    word("BETA2"),
                                    number(pv.beta2),
                                    word("ETA"),
                                    number(pv.eta),
                                ]);
                            }
                        }
                    }
                }
            }
            out.record("LINKPROP", r);
            if let Some(law) = law.filter(|law| {
                law.law == LawKind::Plastic || (law.law == LawKind::Multilinear && dof == "U1")
            }) {
                for &[displacement, force] in &law.points {
                    out.record(
                        "LINKPROPFORCEDISPL",
                        vec![
                            n.clone(),
                            word("DISPL"),
                            number(displacement),
                            word("FORCE"),
                            number(force),
                        ],
                    );
                }
            }
        }
        if springs.len() > 1 {
            out.record("LINKPROP", springs);
        }
    }
    out.report
        .count("link properties", out.m.link_properties.len());
}

pub(super) fn concrete_sections(out: &mut Out) {
    use osab_solver::model::hinges::RuleValue;
    let mut rows: Vec<(String, String, [usize; 2], f64, f64)> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for f in &out.m.frames {
        if seen.contains(&f.section.0) {
            continue;
        }
        let rule = f.hinges.iter().find_map(|h| {
            out.m
                .hinge_rules
                .iter()
                .find(|r| r.id == h.property && r.kind == HingeKind::FiberFrame)
        });
        let Some(r) = rule else {
            continue;
        };
        let Some(rect) = r.section.as_ref().and_then(|s| s.rectangle.as_ref()) else {
            continue;
        };
        let Some(RuleValue::Typed(steel)) = &rect.steel else {
            continue;
        };
        let (Some(cover), Some(bars)) = (rect.cover, rect.bars) else {
            continue;
        };
        let d_bar = (4.0 * bars.area / std::f64::consts::PI).sqrt();
        let clear_cover = cover - 0.5 * d_bar;
        if clear_cover <= 0.0 {
            continue;
        }
        seen.insert(f.section.0.clone());
        rows.push((
            f.section.0.clone(),
            steel.0.clone(),
            bars.count,
            clear_cover,
            bars.area,
        ));
    }
    if rows.is_empty() {
        return;
    }
    out.section("CONCRETE SECTIONS");
    for (sec, steel, [n2, n3], clear_cover, area) in rows {
        let sec_tok = out.quoted(&sec);
        let steel_tok = out.quoted(&steel);
        out.record(
            "CONCRETESECTION",
            vec![
                sec_tok,
                word("LONGBARMATERIAL"),
                steel_tok.clone(),
                word("CONFINEBARMATERIAL"),
                steel_tok,
                word("TYPE"),
                text("Column"),
                word("PATTERN"),
                text(&format!("R-{n2}-{n3}")),
                word("TRANSREINF"),
                text("TIES"),
                word("DESIGNCHECK"),
                text("CHECK"),
                word("COVER"),
                number(clear_cover),
                word("LONGBARAREA"),
                number(area),
            ],
        );
    }
}

pub(super) fn hinge_props(out: &mut Out) {
    let has_ff_rules = out
        .m
        .hinge_rules
        .iter()
        .any(|r| r.kind == HingeKind::FiberFrame);
    let has_written_props = out
        .m
        .hinge_properties
        .iter()
        .any(|p| p.behaviour != osab_solver::model::HingeBehaviour::Capacity);
    if !has_written_props && !has_ff_rules {
        return;
    }
    out.section("FRAME HINGE PROPERTIES");
    let pos_labels_4 = ["B", "C", "D", "E"];
    let neg_labels_4 = ["-B", "-C", "-D", "-E"];
    let pos_labels_5 = ["B", "C", "CD", "D", "E"];
    let neg_labels_5 = ["-B", "-C", "-CD", "-D", "-E"];
    for p in &out.m.hinge_properties {
        if p.behaviour == osab_solver::model::HingeBehaviour::Capacity {
            continue;
        }
        if p.effective_kind() == HingeKind::FiberFrame {
            let n = out.quoted(&p.id.0);
            let mut hdr = vec![
                n.clone(),
                word("DOF"),
                text("FiberPM2M3"),
                word("FROMSECTION"),
                text("No"),
            ];
            if let Some(lp) = p.length {
                hdr.extend([word("HINGELENGTH"), number(lp)]);
            }
            out.record("HINGE", hdr);
            if let Some(sec) = &p.section {
                for f in &sec.fibers {
                    let mat_tok = out.quoted(&f.material.0);
                    out.record(
                        "HINGE",
                        vec![
                            n.clone(),
                            word("FIBERDATA"),
                            word("AREA"),
                            number(f.area),
                            word("COORD2"),
                            number(f.y),
                            word("COORD3"),
                            number(f.z),
                            word("MATERIAL"),
                            mat_tok,
                            word("SSCURVE"),
                            text("SSC1"),
                        ],
                    );
                }
            }
            continue;
        }
        if p.effective_kind() == HingeKind::FiberWall {
            let n = out.quoted(&p.id.0);
            out.record(
                "HINGE",
                vec![
                    n.clone(),
                    word("DOF"),
                    text("FiberPM3"),
                    word("FROMSECTION"),
                    text("No"),
                    word("HINGERELLENGTH"),
                    number(1.0),
                ],
            );
            for f in &p.fibers {
                // ETABS FiberPM3 COORD2 runs along -local 1 of the wall panel.
                let coord2 = if f.x == 0.0 { 0.0 } else { -f.x };
                let mat_tok = out.quoted(&f.material.0);
                out.record(
                    "HINGE",
                    vec![
                        n.clone(),
                        word("FIBERDATA"),
                        word("AREA"),
                        number(f.area),
                        word("COORD2"),
                        number(coord2),
                        word("MATERIAL"),
                        mat_tok,
                        word("SSCURVE"),
                        text("SSC1"),
                    ],
                );
            }
            continue;
        }
        let neg_src = p.negative.as_deref().unwrap_or(&p.points);
        let pos_has_cd = p.points.len() == 5;
        let neg_has_cd = neg_src.len() == 5;
        let has_cd = pos_has_cd || neg_has_cd;
        let n = out.quoted(&p.id.0);
        let kind = match p.kind {
            Some(HingeKind::ForceDeformation) => "Force-Deformation",
            _ => "Moment-Rotation",
        };
        let hyst = match p.hysteresis {
            Hysteresis::Kinematic => "Kinematic",
            Hysteresis::Isotropic => "Isotropic",
            Hysteresis::Takeda => "Takeda",
            Hysteresis::Pivot => "Pivot",
        };
        let mut r = vec![
            n.clone(),
            word("BEHAVIOR"),
            text("Deformation Controlled"),
            word("DOF"),
            text(p.direction.name()),
            word("TYPE"),
            text(kind),
        ];
        if p.beyond_last == BeyondLast::Extrapolate {
            r.extend([word("BEYONDPOINTE"), text("Extrapolate")]);
        }
        if has_cd {
            r.extend([word("CDPOINTSEXPOSED"), text("Yes")]);
        }
        r.extend([word("HYSTYPE"), text(hyst)]);
        if p.hysteresis == Hysteresis::Pivot {
            if let Some(pv) = &p.pivot {
                r.extend([
                    word("ALPHA1"),
                    number(pv.alpha1),
                    word("ALPHA2"),
                    number(pv.alpha2),
                    word("BETA1"),
                    number(pv.beta1),
                    word("BETA2"),
                    number(pv.beta2),
                    word("ETA"),
                    number(pv.eta),
                ]);
            }
        }
        out.record("HINGE", r);

        let neg_labels: &[&str] = if neg_has_cd {
            &neg_labels_5
        } else {
            &neg_labels_4
        };
        let pos_labels: &[&str] = if pos_has_cd {
            &pos_labels_5
        } else {
            &pos_labels_4
        };
        let negate = neg_src.first().is_some_and(|pt| pt[1] >= 0.0);
        for (idx, &[d, f]) in neg_src.iter().enumerate().rev() {
            let label = neg_labels.get(idx).copied().unwrap_or("-E");
            let (nd, nf) = if negate { (-d, -f) } else { (d, f) };
            out.record(
                "HINGE",
                vec![n.clone(), text(label), number(nd), number(nf)],
            );
        }
        for (idx, &[d, f]) in p.points.iter().enumerate() {
            let label = pos_labels.get(idx).copied().unwrap_or("E");
            out.record("HINGE", vec![n.clone(), text(label), number(d), number(f)]);
        }
        let scales = match p.kind {
            Some(HingeKind::ForceDeformation) => ["FORCESFP", "DISPLSFP", "FORCESFN", "DISPLSFN"],
            _ => ["MOMENTSFP", "ROTATIONSFP", "MOMENTSFN", "ROTATIONSFN"],
        };
        out.record(
            "HINGE",
            vec![
                n.clone(),
                word(scales[0]),
                number(1.0),
                word(scales[1]),
                number(1.0),
                word(scales[2]),
                number(1.0),
                word(scales[3]),
                number(1.0),
            ],
        );
        if !p.limits.is_empty() {
            let mut lim = vec![n.clone()];
            for k in ["IO", "LS", "CP"] {
                if let Some(&v) = p.limits.get(k) {
                    lim.extend([word(k), number(v)]);
                }
            }
            for k in ["IO", "LS", "CP"] {
                if let Some(&v) = p.limits.get(k) {
                    lim.extend([word(&format!("-{k}")), number(-v)]);
                }
            }
            if lim.len() > 1 {
                out.record("HINGE", lim);
            }
        }
    }
    let mut ff_rule_count = 0usize;
    for r in &out.m.hinge_rules {
        if r.kind != HingeKind::FiberFrame {
            continue;
        }
        let n = out.quoted(&r.id.0);
        let mut hdr = vec![
            n,
            word("DOF"),
            text("FiberPM2M3"),
            word("FROMSECTION"),
            text("Yes"),
        ];
        if let Some(lp) = r.length {
            hdr.extend([word("HINGELENGTH"), number(lp)]);
        }
        out.record("HINGE", hdr);
        ff_rule_count += 1;
    }
    if !out.m.hinge_properties.is_empty() {
        out.report
            .count("hinge properties", out.m.hinge_properties.len());
    }
    if ff_rule_count > 0 {
        out.report.count("hinge rules", ff_rule_count);
    }
}

/// Point spring properties (name, stiffness UX ... RZ) and the property each joint uses.
pub(super) type PointSprings = (
    Vec<(String, [f64; 6], Option<OneSided>)>,
    HashMap<Id, String>,
);

/// The joint springs as named point spring properties, one per distinct stiffness (`SP1`, `SP2`, ... in joint
/// order), and the name each joint uses. Named, not the text's unnamed `" "` properties: those pair with the joints
/// only by their order in the file.
pub(super) fn point_springs(m: &osab_solver::Model) -> PointSprings {
    let mut props: Vec<(String, [f64; 6], Option<OneSided>)> = Vec::new();
    let mut by_joint = HashMap::new();
    for s in &m.springs {
        let k = s.as_array();
        let side = point_side(s).unwrap_or_default();
        let name = match props.iter().find(|p| p.1 == k && p.2 == side) {
            Some(p) => p.0.clone(),
            None => {
                let name = format!("SP{}", props.len() + 1);
                props.push((name.clone(), k, side));
                name
            }
        };
        by_joint.insert(s.node.clone(), name);
    }
    (props, by_joint)
}

/// Point, line and area spring properties (linear): `POINTSPRING "n" NONLINEARSPECOPTION "QUICK" UX k ... RZ k`
/// with `POINTSPRING "n" NONLINEAROPTION "NONE"` (the program's own two records), `LINESPRING "n" U1 k U2 k U3 k
/// R1 k` per length, `AREASPRING "n" U1 k U2 k U3 k` per area. Zero stiffnesses are left out, but for the point
/// spring's UZ, the line spring's U2 and the area spring's U3: left out, they take the program's nonzero defaults
/// (`super::super::assigns::spring_defaults`).
pub(super) fn springs(out: &mut Out) {
    let (points, _) = point_springs(out.m);
    if !points.is_empty() {
        out.section("POINT SPRING PROPERTIES");
        for (name, k, side) in &points {
            let mut r = vec![text(name), word("NONLINEARSPECOPTION"), text("QUICK")];
            for (key, v) in ["UX", "UY", "UZ", "RX", "RY", "RZ"].iter().zip(k) {
                if *v != 0.0 || *key == "UZ" {
                    r.extend([word(key), number(*v)]);
                }
            }
            out.record("POINTSPRING", r);
            let option = match side {
                Some(OneSided::Compression) => "COMPRESSIONONLY",
                Some(OneSided::Tension) => "TENSIONONLY",
                None => "NONE",
            };
            out.record(
                "POINTSPRING",
                vec![text(name), word("NONLINEAROPTION"), text(option)],
            );
        }
        out.report.count("point spring properties", points.len());
    }
    if !out.m.line_spring_props.is_empty() {
        out.section("LINE SPRING PROPERTIES");
        for p in &out.m.line_spring_props.clone() {
            let mut r = vec![out.quoted(&p.id.0)];
            for (key, v) in [("U1", p.u1), ("U2", p.u2), ("U3", p.u3), ("R1", p.r1)] {
                if v != 0.0 || key == "U2" {
                    r.extend([word(key), number(v)]);
                }
            }
            for (key, direction) in [("NONLINEAROPT2", "u2"), ("NONLINEAROPT3", "u3")] {
                if let Some(&side) = p.one_sided.get(direction) {
                    if side == OneSided::Compression {
                        r.extend([word(key), text(spaced_option(side))]);
                    } else {
                        out.report.not_written(
                            "line_spring_props[].one_sided (tension)",
                            "the text spelling for a tension-only option is unconfirmed; the spring acts both ways",
                            1,
                        );
                    }
                }
            }
            out.record("LINESPRING", r);
        }
        out.report
            .count("line spring properties", out.m.line_spring_props.len());
    }
    if !out.m.area_spring_props.is_empty() {
        out.section("AREA SPRING PROPERTIES");
        for p in &out.m.area_spring_props.clone() {
            let mut r = vec![out.quoted(&p.id.0)];
            for (key, v) in [("U1", p.u1), ("U2", p.u2), ("U3", p.u3)] {
                if v != 0.0 || key == "U3" {
                    r.extend([word(key), number(v)]);
                }
            }
            match p.one_sided.get("u3") {
                Some(OneSided::Compression) => {
                    r.extend([word("NONLINEAROPT3"), text("Compression Only")]);
                }
                Some(OneSided::Tension) => out.report.not_written(
                    "area_spring_props[].one_sided (tension)",
                    "the text spelling for a tension-only option is unconfirmed; the spring acts both ways",
                    1,
                ),
                None => {}
            }
            out.record("AREASPRING", r);
        }
        out.report
            .count("area spring properties", out.m.area_spring_props.len());
    }
}

/// Slab properties in `SLAB PROPERTIES`, decks in `DECK PROPERTIES`, wall properties in `WALL PROPERTIES`.
pub(super) fn shell_props(out: &mut Out) {
    for wall in [false, true] {
        if wall {
            decks(out);
        }
        out.section(if wall {
            "WALL PROPERTIES"
        } else {
            "SLAB PROPERTIES"
        });
        for s in &out.m.area_sections.clone() {
            if (s.property_type == Some(AreaPropertyType::Wall)) != wall || s.deck.is_some() {
                continue;
            }
            let n = out.quoted(&s.id.0);
            let mat = out.quoted(&s.material.0);
            let kind = match s.kind {
                ShellType::ShellThin => "ShellThin",
                ShellType::ShellThick => "ShellThick",
                ShellType::Membrane => "Membrane",
            };
            let mut r = vec![
                n.clone(),
                word("PROPTYPE"),
                text(if wall { "Wall" } else { "Slab" }),
                word("MATERIAL"),
                mat,
                word("MODELINGTYPE"),
                text(kind),
            ];
            if s.one_way {
                r.extend([word("ONEWAYLOADDIST"), text("Yes")]);
            }
            if wall {
                r.extend([word("WALLTHICKNESS"), number(s.thickness)]);
                if s.stiff_zone {
                    r.extend([word("AUTORIGIDZONEAREA"), text("Yes")]);
                }
            } else {
                let slab = match s.slab_type {
                    SlabType::Slab => "Slab",
                    SlabType::Drop => "Drop",
                    SlabType::Stiff => "Stiff",
                };
                r.extend([
                    word("SLABTYPE"),
                    text(slab),
                    word("SLABTHICKNESS"),
                    number(s.thickness),
                ]);
            }
            out.record("SHELLPROP", r);
            let mods = s.modifiers.as_array();
            if mods != [1.0; 10] {
                let mut r = vec![n];
                for (k, v) in SHELL_MODIFIER_KEYS.iter().zip(mods) {
                    r.extend([word(k), number(v)]);
                }
                out.record("SHELLPROP", r);
            }
        }
    }
    out.report
        .count("area properties", out.m.area_sections.len());
}

/// Deck properties as the program writes them: `SHELLPROP "d" PROPTYPE "Deck" DECKTYPE "Filled"|"Unfilled"|"Solid
/// Slab"` with the fill's `CONCMATERIAL` (filled, solid), the `DECKMATERIAL` (filled, unfilled) and the deck's
/// dimensions and unit weight; the modifiers on a record of their own. A deck is a one-way Membrane in OSAB as in
/// the program, so nothing else is written.
fn decks(out: &mut Out) {
    use osab_solver::model::DeckType;
    let decks: Vec<_> = out
        .m
        .area_sections
        .iter()
        .filter(|s| s.deck.is_some())
        .cloned()
        .collect();
    if decks.is_empty() {
        return;
    }
    out.section("DECK PROPERTIES");
    for s in &decks {
        let d = s.deck.as_ref().expect("a deck");
        let n = out.quoted(&s.id.0);
        let kind = match d.kind {
            DeckType::Filled => "Filled",
            DeckType::Unfilled => "Unfilled",
            DeckType::Solid => "Solid Slab",
        };
        let mut r = vec![
            n.clone(),
            word("PROPTYPE"),
            text("Deck"),
            word("DECKTYPE"),
            text(kind),
        ];
        if d.kind != DeckType::Unfilled {
            r.extend([word("CONCMATERIAL"), out.quoted(&s.material.0)]);
        }
        if d.kind != DeckType::Solid {
            r.extend([word("DECKMATERIAL"), out.quoted(&d.steel.0)]);
        }
        let dims: &[(&str, f64)] = match d.kind {
            DeckType::Solid => &[("DECKSLABDEPTH", d.slab_depth)],
            _ => &[
                ("DECKSLABDEPTH", d.slab_depth),
                ("DECKRIBDEPTH", d.rib_depth),
                ("DECKRIBWIDTHTOP", d.rib_width_top),
                ("DECKRIBWIDTHBOTTOM", d.rib_width_bottom),
                ("DECKRIBSPACING", d.rib_spacing),
                ("DECKSHEARTHICKNESS", d.shear_thickness),
                ("DECKUNITWEIGHT", d.unit_weight),
            ],
        };
        for (k, v) in dims {
            if *k == "DECKSLABDEPTH" && d.kind == DeckType::Unfilled {
                continue;
            }
            r.extend([word(k), number(*v)]);
        }
        out.record("SHELLPROP", r);
        let mods = s.modifiers.as_array();
        if mods != [1.0; 10] {
            let mut r = vec![n];
            for (key, v) in SHELL_MODIFIER_KEYS.iter().zip(mods) {
                r.extend([word(key), number(v)]);
            }
            out.record("SHELLPROP", r);
        }
    }
}

pub(super) fn pier_spandrel(out: &mut Out) {
    out.section("PIER/SPANDREL NAMES");
    for p in &out.m.pier_labels.clone() {
        let n = out.quoted(&p.id.0);
        out.record("PIERNAME", vec![n]);
    }
    for s in &out.m.spandrel_labels.clone() {
        let n = out.quoted(&s.id.0);
        let mut r = vec![n];
        if s.multi_story {
            r.extend([word("MULTISTORY"), text("Yes")]);
        }
        out.record("SPANDRELNAME", r);
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::{export, import, ExportOptions, Format, ImportOptions};

    #[test]
    fn etabs_grid_systems_round_trip_and_unwritten_features() {
        let e2k = r#"
$ PROGRAM INFORMATION
  PROGRAM "ETABS" VERSION "23.3.2"
$ CONTROLS
  UNITS "KN" "M" "C"
$ STORIES - IN SEQUENCE FROM TOP
  STORY "L1" HEIGHT 3
  STORY "Base" ELEV 0
$ END OF MODEL FILE
"#;
        let mut m = import(e2k, &ImportOptions::default()).unwrap().model;
        m.gui = Some(json!({
            "grid": {
                "name": "G1",
                "bubble": 1.5,
                "x": [
                    { "label": "A", "coord": 0.0, "bubble": "end" },
                    { "label": "B", "coord": 6.0, "bubble": "end" }
                ],
                "y": [
                    { "label": "1", "coord": 0.0, "bubble": "start" }
                ],
                "general": [
                    { "label": "GL1", "x1": 0.0, "y1": 0.0, "x2": 6.0, "y2": 4.0 }
                ],
                "planes": [
                    { "label": "MEZZ", "z": 1.5 }
                ],
                "stories": [
                    { "label": "Base", "z": 0.0 },
                    { "label": "L1", "z": 3.0 }
                ],
                "systems": [
                    {
                        "name": "G2",
                        "x0": 20.0,
                        "y0": 5.0,
                        "rotation": 30.0,
                        "bottom": "Base",
                        "top": "L1",
                        "x": [ { "label": "A2", "coord": 0.0, "bubble": "end" } ],
                        "y": [ { "label": "1", "coord": 0.0, "bubble": "start" } ]
                    }
                ]
            }
        }));
        let exp = export(&m, Format::Etabs, &ExportOptions::default()).unwrap();
        let nw: Vec<&str> = exp
            .report
            .not_written
            .iter()
            .map(|r| r.what.as_str())
            .collect();
        assert!(nw.contains(&"grid.planes"));
        assert!(nw.contains(&"grid.story-range"));
        assert!(nw.contains(&"grid.general"));

        let imp = import(&exp.text, &ImportOptions::default()).unwrap();
        let grid = &imp.model.gui.as_ref().unwrap()["grid"];
        assert_eq!(grid["name"], "G1");
        let systems = grid["systems"].as_array().unwrap();
        assert_eq!(systems.len(), 1);
        assert_eq!(systems[0]["name"], "G2");
        assert_eq!(systems[0]["x0"], 20.0);
        assert_eq!(systems[0]["y0"], 5.0);
        assert_eq!(systems[0]["rotation"], 30.0);
    }
}
