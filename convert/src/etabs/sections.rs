//! Definitions: diaphragms, pier and spandrel names, materials, frame sections, slab, deck and wall
//! properties. A definition OSAB cannot hold yet is held back ([`Ctx::hold`]) and reported with the objects
//! that use it.

use osab_solver::model::{
    AreaModifiers, AreaSection, Deck, DeckType, Diaphragm, FrameModifiers, Material, MaterialType,
    Nonprismatic, NonprismaticSegment, Orthotropic, PierLabel, Section, SlabType, SpandrelLabel,
    Variation,
};
use osab_solver::Id;
use serde_json::json;

use super::import::Ctx;
use super::rules::SHELL_MODIFIER_KEYS;
use crate::core::import_ctx::{factors, factors_from};
use crate::core::units::Units;
use crate::rules::{Rec, Status};
use crate::Report;

/// `DIAPHRAGM`, `PIERNAME`, `SPANDRELNAME`.
pub(super) fn names(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let id = Id(rec.pos_text(0).unwrap_or("").to_string());
    match rec.rule.id {
        "diaphragm" => {
            let semi_rigid = rec.choose("TYPE", &mut ctx.report) == Some("SEMIRIGID");
            ctx.model.diaphragms.push(Diaphragm { id, semi_rigid });
        }
        "pier-name" => ctx.model.pier_labels.push(PierLabel { id, color: None }),
        _ => {
            let multi_story = rec.take_yes("MULTISTORY", &mut ctx.report) == Some(true);
            ctx.model.spandrel_labels.push(SpandrelLabel {
                id,
                multi_story,
                color: None,
            })
        }
    }
}

/// `MATERIAL` records (several per material).
pub(super) fn material(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    if ctx.is_held("material", &name) {
        rec.take_all();
        return;
    }
    let i = *ctx.materials.entry(name.clone()).or_insert_with(|| {
        ctx.model.materials.push(Material {
            time: None,
            id: Id(name.clone()),
            e: 0.0,
            g: None,
            nu: None,
            weight: 0.0,
            kind: None,
            fy: None,
            fu: None,
            fc: None,
            fr: None,
            orthotropic: None,
            nonlinear: None,
        });
        ctx.model.materials.len() - 1
    });
    if let Some(v) = rec.take_text("TIMEDEPENDENTE") {
        ctx.time_dep.mat_keys.push(name.clone());
        let yes = v.eq_ignore_ascii_case("Yes");
        ctx.time_dep.mats.entry(name.clone()).or_default().aging = Some(yes);
        if yes {
            ctx.time_dep.mat_active.insert(name.clone());
        }
    }
    if let Some(v) = rec.take_number("MODULUSFACTOR", &ctx.units, &mut ctx.report) {
        ctx.time_dep.mat_keys.push(name.clone());
        ctx.time_dep
            .mats
            .entry(name.clone())
            .or_default()
            .modulus_factor = Some(v);
    }
    if let Some(v) = rec.take_text("TIMEDEPENDENTCREEP") {
        ctx.time_dep.mat_keys.push(name.clone());
        let yes = v.eq_ignore_ascii_case("Yes");
        ctx.time_dep.mats.entry(name.clone()).or_default().creep = Some(yes);
        if yes {
            ctx.time_dep.mat_active.insert(name.clone());
        }
    }
    if let Some(v) = rec.take_number("CREEPFACTOR", &ctx.units, &mut ctx.report) {
        ctx.time_dep.mat_keys.push(name.clone());
        ctx.time_dep
            .mats
            .entry(name.clone())
            .or_default()
            .creep_factor = Some(v);
    }
    if let Some(v) = rec.take_text("TIMEDEPENDENTSHRINKAGE") {
        ctx.time_dep.mat_keys.push(name.clone());
        let yes = v.eq_ignore_ascii_case("Yes");
        ctx.time_dep.mats.entry(name.clone()).or_default().shrinkage = Some(yes);
        if yes {
            ctx.time_dep.mat_active.insert(name.clone());
        }
    }
    if let Some(v) = rec.take_number("SHRINKAGEFACTOR", &ctx.units, &mut ctx.report) {
        ctx.time_dep.mat_keys.push(name.clone());
        ctx.time_dep
            .mats
            .entry(name.clone())
            .or_default()
            .shrinkage_factor = Some(v);
    }
    if let Some(v) = rec.take_text("TIMEDEPCONCCODE") {
        ctx.time_dep.mat_keys.push(name.clone());
        ctx.time_dep.mats.entry(name.clone()).or_default().code = Some(v.to_string());
    }
    if let Some(v) = rec.take_number("RELHUMIDITY", &ctx.units, &mut ctx.report) {
        ctx.time_dep.mat_keys.push(name.clone());
        ctx.time_dep.mats.entry(name.clone()).or_default().humidity = Some(v);
    }
    if let Some(v) = rec.take_number("SHRINKSTARTAGE", &ctx.units, &mut ctx.report) {
        ctx.time_dep.mat_keys.push(name.clone());
        ctx.time_dep
            .mats
            .entry(name.clone())
            .or_default()
            .shrinkage_start = Some(v);
    }
    if let Some(t) = rec.choose("TYPE", &mut ctx.report) {
        ctx.model.materials[i].kind = Some(match t {
            "Concrete" => MaterialType::Concrete,
            "Steel" | "Rebar" | "Tendon" | "ColdFormed" => MaterialType::Steel,
            _ => MaterialType::Other,
        });
    }
    if let Some((v, rule)) = rec.option("SYMTYPE") {
        match rule.map(|r| r.status) {
            // Bars and tendons: no Poisson's ratio in the file; OSAB needs one.
            Some(Status::Map) if v == "Uniaxial" => ctx.model.materials[i].nu = Some(0.0),
            // The moduli follow (`E1`...`G3`); a value left out is 0.
            Some(Status::Map) if v == "Orthotropic" => {
                ctx.model.materials[i].orthotropic = Some(Orthotropic {
                    e: [0.0; 3],
                    nu: [0.0; 3],
                    g: [0.0; 3],
                })
            }
            Some(Status::Map) => {}
            Some(s) => {
                let r = rule.unwrap();
                ctx.hold(
                    "material",
                    &name,
                    r.id,
                    format!("material {name} (SYMTYPE \"{v}\")"),
                    s.effect().unwrap_or_default(),
                );
                rec.take_all();
                return;
            }
            None => rec.unknown_value("SYMTYPE", v, &mut ctx.report),
        }
    }
    let (units, report) = (&ctx.units, &mut ctx.report);
    let m = &mut ctx.model.materials[i];
    if let Some(w) = rec.take_number("WEIGHTPERVOLUME", units, report) {
        m.weight = w;
    }
    if let Some(e) = rec.take_number("E", units, report) {
        m.e = e;
    }
    if let Some(nu) = rec.take_number("U", units, report) {
        m.nu = Some(nu);
    }
    for (k, key) in ["E1", "E2", "E3", "U1", "U2", "U3", "G1", "G2", "G3"]
        .into_iter()
        .enumerate()
    {
        let Some(v) = rec.take_number(key, units, report) else {
            continue;
        };
        if let Some(o) = &mut m.orthotropic {
            [&mut o.e, &mut o.nu, &mut o.g][k / 3][k % 3] = v;
        }
    }
    crate::orthotropic_main_values(m);
    // Strengths written as 0: none given.
    if let Some(v) = rec.take_number("FY", units, report).filter(|v| *v > 0.0) {
        m.fy = Some(v);
    }
    if let Some(v) = rec.take_number("FU", units, report).filter(|v| *v > 0.0) {
        m.fu = Some(v);
    }
    if let Some(v) = rec.take_number("FC", units, report).filter(|v| *v > 0.0) {
        m.fc = Some(v);
    }
    super::wall_fibers::material_keys(ctx, rec, &name);
}

/// The shapes OSAB cannot hold whose properties the extra file can give (section designer, cold-formed).
const EXTRA_SHAPES: [&str; 2] = ["frame-section.sd", "frame-section.cold-formed"];

/// A section OSAB cannot hold whose properties the extra file gives ([`crate::extra`]): a general section with
/// them (A, As2, As3, J, I22, I33 and I23), its material, modifiers and stiff zone from the text, its depth and
/// width when the text gives them. `false` when the file has none (or its material is left out).
fn from_extra(ctx: &mut Ctx, rec: &mut Rec, name: &str, material: &str, what: &str) -> bool {
    let Some(e) = ctx.extra.as_ref().and_then(|x| x.section(name)).cloned() else {
        return false;
    };
    if ctx.is_held("material", material) {
        return false;
    }
    // No area: the program itself has no properties for it (a section designer section without shapes):
    // left out as without the file, with a note.
    if e.a.is_nan() || e.a <= 0.0 {
        ctx.report.note(format!(
            "{what}: the extra file gives it no properties (area {}; a section designer section without shapes): \
             left out as without the file",
            e.a
        ));
        return false;
    }
    rec.object = Some(name.to_string());
    let mut s: Section = serde_json::from_value(json!({ "id": name })).expect("a section");
    s.A = e.a;
    s.As2 = e.as2;
    s.As3 = e.as3;
    s.J = e.j;
    s.I22 = e.i22;
    s.I33 = e.i33;
    s.I23 = e.i23;
    let (units, report) = (&ctx.units, &mut ctx.report);
    s.depth = rec.take_number("D", units, report).filter(|v| *v > 0.0);
    s.width = rec.take_number("B", units, report).filter(|v| *v > 0.0);
    if let Some(z) = rec.take_yes("AUTORIGIDZONEAREA", &mut ctx.report) {
        s.stiff_zone = z;
    }
    update_frame_modifiers(rec, &ctx.units, &mut ctx.report, &mut s);
    // The shape's own dimensions (thickness, radius, lip, ...): the properties stand for them.
    rec.take_all();
    ctx.report.note(format!(
        "{what}: a general section with the properties of the extra file (A, As2, As3, J, I22, I33, I23)"
    ));
    // Its weight: A is transformed to the base material, so a section of several materials (steel in concrete)
    // weighs the file's weight per length, each part with its own material's weight.
    let base = ctx
        .materials
        .get(material)
        .map_or(0.0, |&i| ctx.model.materials[i].weight)
        * e.a;
    if let Some(w) = e.weight.filter(|w| w.is_finite() && *w >= 0.0) {
        if (w - base).abs() > 1e-6 * w.max(base) {
            s.self_weight = Some(w);
            ctx.report.note(format!(
                "{what}: its weight per length {w} from the extra file (the material's weight times A gives {base})"
            ));
        }
    }
    ctx.section_material
        .insert(name.to_string(), material.to_string());
    ctx.sections
        .insert(name.to_string(), ctx.model.sections.len());
    ctx.model.sections.push(s);
    true
}

/// `FRAMESECTION`: a definition (with `MATERIAL` and `SHAPE`), the embedded section of an encased one, or
/// the section's modifiers.
pub(super) fn frame_section(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    if let Some(val) = rec.take_number("NOTIONALUSERVALUE", &ctx.units, &mut ctx.report) {
        ctx.time_dep.frame_notional.push((name.clone(), val));
    }
    if rec.has("EMBEDDEDSECTION") && !rec.has("SHAPE") {
        embedded(ctx, rec, &name);
        return;
    }
    let continuation = !rec.has("MATERIAL") && !rec.has("SHAPE");
    // Modifiers of an encased section still waiting for its embedded section.
    if let Some((s, _)) = ctx.encased.get_mut(&name).filter(|_| continuation) {
        update_frame_modifiers(rec, &ctx.units, &mut ctx.report, s);
        return;
    }
    if ctx.is_held("frame section", &name) {
        rec.take_all();
        return;
    }
    if continuation {
        if let Some(&i) = ctx.sections.get(&name) {
            update_frame_modifiers(rec, &ctx.units, &mut ctx.report, &mut ctx.model.sections[i]);
        } else if factors(rec, &ctx.units, &mut ctx.report, &MODIFIER_KEYS).is_some() {
            ctx.report.unknown(
                rec.record.line,
                "value",
                rec.section,
                &rec.record.keyword,
                "",
                &name,
                "modifiers of a section the file does not define: left out",
            );
        }
        return;
    }
    let material = rec.take_text("MATERIAL").unwrap_or("").to_string();
    if rec.has("FILE") {
        ctx.catalogue = rec.take_text("FILE").map(str::to_string);
    }
    let hold = |ctx: &mut Ctx, rec: &mut Rec, rule: &str, what: String, effect: String| {
        ctx.hold("frame section", &name, rule, what, effect);
        rec.take_all();
    };
    if let Some(j) = rec.take_text("JOISTSHAPE") {
        let what = format!("frame section {name} (joist {j})");
        let effect = "joists are not analysed: the frames using it are left out".to_string();
        return hold(ctx, rec, "frame-section.joist", what, effect);
    }
    let mut catalogue = None;
    let shape = match rec.option("SHAPE") {
        Some((v, Some(r))) if r.status == Status::Map => v,
        Some((v, Some(r))) => {
            let what = format!("frame section {name} (SHAPE \"{v}\")");
            if EXTRA_SHAPES.contains(&r.id) && from_extra(ctx, rec, &name, &material, &what) {
                return;
            }
            let effect = r.status.effect().unwrap_or_default();
            return hold(ctx, rec, r.id, what, effect);
        }
        // A catalogue section: its shape is a name in the catalogue the last FILE key named.
        Some((v, None)) if ctx.catalogue.is_some() => {
            let file = ctx.catalogue.clone().unwrap_or_default();
            match catalogue_shape(ctx, &file, v) {
                Some(s) => {
                    catalogue = Some(s);
                    "catalogue"
                }
                None if from_extra(
                    ctx,
                    rec,
                    &name,
                    &material,
                    &format!("frame section {name} (catalogue {file} {v})"),
                ) =>
                {
                    return;
                }
                None if file.to_ascii_lowercase().starts_with("aisc") => {
                    let what = format!("frame section {name} (catalogue {file} {v})");
                    let effect = "a catalogue section not in OSAB's AISC list: the frames using it are left out"
                        .to_string();
                    return hold(ctx, rec, "frame-section.catalogue.missing", what, effect);
                }
                None => {
                    let what = format!("frame section {name} (catalogue {file} {v})");
                    let effect = "a catalogue other than AISC's: the frames using it are left out"
                        .to_string();
                    return hold(ctx, rec, "frame-section.catalogue.other", what, effect);
                }
            }
        }
        Some((v, None)) => {
            rec.unknown_value("SHAPE", v, &mut ctx.report);
            let what = format!("frame section {name} (SHAPE \"{v}\")");
            let effect =
                "a shape the converter does not know: the frames using it are left out".to_string();
            return hold(ctx, rec, "frame-section.shape.unknown", what, effect);
        }
        None => "General",
    };
    let fill = rec
        .take_text("FILLMATERIAL")
        .or_else(|| rec.take_text("ENCASEMENTMATERIAL"))
        .map(str::to_string);
    for m in std::iter::once(&material).chain(fill.as_ref()) {
        if let Some(h) = ctx.held.definitions.get(&("material", m.clone())) {
            let (rule, what, effect) = (h.rule.clone(), h.what.clone(), h.effect.clone());
            return hold(ctx, rec, &rule, what, effect);
        }
    }
    rec.object = Some(name.clone());
    rec.choose("IGNOREFLANGEAREA", &mut ctx.report);
    let mut s: Section = serde_json::from_value(json!({ "id": name })).expect("a section");
    if shape == "General" {
        let (units, report) = (&ctx.units, &mut ctx.report);
        let mut num = |k: &str| rec.take_number(k, units, report);
        s.A = num("AREA").unwrap_or(0.0);
        s.As2 = num("AS2").unwrap_or(0.0);
        s.As3 = num("AS3").unwrap_or(0.0);
        s.I33 = num("I33").unwrap_or(0.0);
        s.I22 = num("I22").unwrap_or(0.0);
        s.I23 = num("I23").unwrap_or(0.0);
        s.J = num("TORSION").unwrap_or(0.0);
        // Depth and width written as 0: none given.
        s.depth = num("D").filter(|v| *v > 0.0);
        s.width = num("B").filter(|v| *v > 0.0);
    } else if let Some(c) = catalogue {
        s.shape = Some(c);
    } else if shape == "Nonprismatic" {
        // Its segments come with NONPRISMATIC SECTIONS; held back until a first one is read.
        s.nonprismatic = Some(Nonprismatic {
            segments: Vec::new(),
        });
        ctx.hold(
            "frame section",
            &name,
            "nonprismatic.no-segments",
            format!("nonprismatic frame section {name} without segments"),
            "the frames using it are left out".into(),
        );
        ctx.sections.insert(name, ctx.model.sections.len());
        ctx.model.sections.push(s);
        return;
    } else {
        match shape_of(ctx, rec, shape, &material, fill.as_deref()) {
            Ok(v) => s.shape = Some(v),
            Err(missing) => {
                let what = format!("frame section {name} (SHAPE \"{shape}\" without {missing})");
                let effect =
                    "a shape without its dimensions: the frames using it are left out".to_string();
                return hold(ctx, rec, "frame-section.shape.incomplete", what, effect);
            }
        }
        if rec
            .take_number("R", &ctx.units, &mut ctx.report)
            .is_some_and(|r| r > 0.0)
        {
            ctx.report.drop(
                "frame-section.fillet",
                "frame sections with a root fillet radius (R)",
                "root fillets are not drawn: the section's numbers are those of the shape without them",
                Some(&name),
            );
        }
    }
    if let Some(z) = rec.take_yes("AUTORIGIDZONEAREA", &mut ctx.report) {
        s.stiff_zone = z;
    }
    update_frame_modifiers(rec, &ctx.units, &mut ctx.report, &mut s);
    if shape.starts_with("Concrete Encasement") {
        // Complete once its embedded section is read (a record of its own, after the definitions).
        let what = format!("frame section {name} (SHAPE \"{shape}\" without its embedded section)");
        ctx.hold(
            "frame section",
            &name,
            "frame-section.encased.core",
            what,
            "an encased section whose embedded I section is not given: the frames using it are left out"
                .into(),
        );
        ctx.encased.insert(name, (s, material));
        return;
    }
    ctx.section_material.insert(name.clone(), material);
    ctx.sections.insert(name, ctx.model.sections.len());
    ctx.model.sections.push(s);
}

/// `NONPRISMATICSECTION "n" STARTSEC "a" ENDSEC "b" VLENGTH v | FLENGTH l VARI3 "CUBIC" VARI2 "LINEAR"`: the next
/// segment of the nonprismatic section `n`, from end i. Its two sections must be prismatic ones of the file, of
/// one material (the frames on `n` take it); otherwise the section is held back with its frames.
pub(super) fn nonprismatic(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    let Some(&i) = ctx.sections.get(&name) else {
        rec.unknown_value("", &name, &mut ctx.report);
        rec.take_all();
        return;
    };
    if ctx.model.sections[i].nonprismatic.is_none() {
        rec.unknown_value("", &name, &mut ctx.report);
        rec.take_all();
        return;
    }
    rec.object = Some(name.clone());
    let start = rec.take_text("STARTSEC").unwrap_or("").to_string();
    let end = rec.take_text("ENDSEC").unwrap_or("").to_string();
    let (units, report) = (&ctx.units, &mut ctx.report);
    let var_length = rec.take_number("VLENGTH", units, report);
    let length = rec.take_number("FLENGTH", units, report);
    let mut variation = |key: &str| match rec.choose(key, &mut ctx.report) {
        Some("PARABOLIC") => Variation::Parabolic,
        Some("CUBIC") => Variation::Cubic,
        _ => Variation::Linear,
    };
    let (ei33, ei22) = (variation("VARI3"), variation("VARI2"));
    let prismatic = |ctx: &Ctx, s: &str| {
        ctx.sections
            .get(s)
            .is_some_and(|&k| ctx.model.sections[k].nonprismatic.is_none())
            .then(|| ctx.section_material.get(s).cloned())
            .flatten()
    };
    let problem = match (prismatic(ctx, &start), prismatic(ctx, &end)) {
        (Some(a), Some(b)) if a == b => match ctx.section_material.get(&name) {
            Some(m) if *m != a => Some("its segments' sections are of different materials"),
            _ => {
                ctx.section_material.insert(name.clone(), a);
                None
            }
        },
        (Some(_), Some(_)) => Some("a segment's two sections are of different materials"),
        _ => Some("a segment names a section that is not a prismatic one of the file"),
    };
    let held = ctx
        .held
        .definitions
        .get(&("frame section", name.clone()))
        .map(|h| h.rule.clone());
    if let Some(why) = problem {
        ctx.held
            .definitions
            .remove(&("frame section", name.clone()));
        ctx.hold(
            "frame section",
            &name,
            "nonprismatic.sections",
            format!("nonprismatic frame section {name} ({why})"),
            "the frames using it are left out".into(),
        );
        return;
    }
    match held.as_deref() {
        Some("nonprismatic.no-segments") => {
            ctx.held
                .definitions
                .remove(&("frame section", name.clone()));
        }
        Some(_) => return,
        None => {}
    }
    let (length, var_length) = match (length, var_length) {
        (Some(l), _) => (Some(l), None),
        (None, v) => (None, Some(v.unwrap_or(1.0))),
    };
    if let Some(np) = ctx.model.sections[i].nonprismatic.as_mut() {
        np.segments.push(NonprismaticSegment {
            start: Id(start),
            end: Id(end),
            length,
            var_length,
            ei33,
            ei22,
        });
    }
}

/// After every record: nonprismatic sections held back (no segments, or a segment the model cannot take) leave
/// the model; their frames were left out with them.
pub(super) fn finish_nonprismatic(ctx: &mut Ctx) {
    let held = &ctx.held.definitions;
    ctx.model.sections.retain(|s| {
        s.nonprismatic.is_none() || !held.contains_key(&("frame section", s.id.0.clone()))
    });
}

/// A shape's dimension keys (all length): `Err(key)` names the first required one missing or not above 0.
fn shape_of(
    ctx: &mut Ctx,
    rec: &mut Rec,
    shape: &str,
    material: &str,
    fill: Option<&str>,
) -> Result<serde_json::Value, &'static str> {
    let (units, report) = (&ctx.units, &mut ctx.report);
    let mut opt = |k: &str| rec.take_number(k, units, report).filter(|v| *v > 0.0);
    let mut need = |k: &'static str| -> Result<f64, &'static str> {
        let v = opt(k);
        v.ok_or(k)
    };
    let fill = || fill.map(str::to_string).ok_or("its second material");
    Ok(match shape {
        "Concrete Rectangular" | "Steel Plate" => {
            json!({ "type": "rectangle", "depth": need("D")?, "width": need("B")? })
        }
        "Concrete Circle" | "Steel Rod" => json!({ "type": "circle", "diameter": need("D")? }),
        "Steel I/Wide Flange" => {
            let mut v = json!({ "type": "i", "depth": need("D")?, "width": need("B")?,
                                "flange": need("TF")?, "web": need("TW")? });
            if let Ok(b) = need("BB") {
                v["bottom_width"] = json!(b);
            }
            if let Ok(t) = need("TFB") {
                v["bottom_flange"] = json!(t);
            }
            v
        }
        "Steel Channel" | "Steel Tee" | "Steel Angle" | "Steel Tube" | "Concrete Box"
        | "Concrete Cross" => {
            let kind = match shape {
                "Steel Channel" => "channel",
                "Steel Tee" => "tee",
                "Steel Angle" => "angle",
                "Concrete Cross" => "cross",
                _ => "box",
            };
            json!({ "type": kind, "depth": need("D")?, "width": need("B")?, "flange": need("TF")?,
                    "web": need("TW")? })
        }
        "Steel Double Angle" | "Steel Double Channel" => {
            let kind = if shape == "Steel Double Angle" {
                "double_angle"
            } else {
                "double_channel"
            };
            let (d, b, tf, tw) = (need("D")?, need("B")?, need("TF")?, need("TW")?);
            json!({ "type": kind, "depth": d, "width": b, "flange": tf, "web": tw,
                    "gap": need("DIS").unwrap_or(0.0) })
        }
        "Concrete Tee" | "Concrete L" => {
            let kind = if shape == "Concrete Tee" {
                "concrete_tee"
            } else {
                "concrete_l"
            };
            let (d, b, tf, tw) = (need("D")?, need("B")?, need("TF")?, need("TW")?);
            let mut v = json!({ "type": kind, "depth": d, "width": b, "flange": tf, "web": tw });
            if let Ok(t) = need("TWB") {
                v["web_tip"] = json!(t);
            }
            v
        }
        "Steel Pipe" | "Concrete Pipe" => {
            let kind = if shape == "Steel Pipe" {
                "pipe"
            } else {
                "concrete_pipe"
            };
            json!({ "type": kind, "diameter": need("D")?, "wall": need("T")? })
        }
        "Concrete Trapezoid" => {
            json!({ "type": "trapezoid", "depth": need("D")?, "width": need("B")?,
                    "bottom_width": need("BB")? })
        }
        "Filled Steel Tube" => {
            json!({ "type": "filled_tube", "depth": need("D")?, "width": need("B")?, "flange": need("TF")?,
                    "web": need("TW")?, "material": material, "fill": fill()? })
        }
        "Filled Steel Pipe" => {
            json!({ "type": "filled_pipe", "diameter": need("D")?, "wall": need("T")?,
                    "material": material, "fill": fill()? })
        }
        "Concrete Encasement Rectangle" => {
            json!({ "type": "encased_rectangle", "depth": need("D")?, "width": need("B")?,
                    "material": material, "encasement": fill()? })
        }
        "Concrete Encasement Circle" => {
            json!({ "type": "encased_circle", "diameter": need("D")?, "material": material,
                    "encasement": fill()? })
        }
        _ => return Err("a shape rule"),
    })
}

/// A catalogue section: an AISC catalogue (any edition) whose name OSAB's AISC list (v16.0) holds. The
/// first one of a file is noted (the list's numbers stand for the other editions).
fn catalogue_shape(ctx: &mut Ctx, file: &str, name: &str) -> Option<serde_json::Value> {
    if !file.to_ascii_lowercase().starts_with("aisc") {
        return None;
    }
    let s = osab_mesh::aisc::find(name)?;
    if !ctx.catalogue_noted {
        ctx.catalogue_noted = true;
        ctx.report.note(format!(
            "catalogue sections ({file}) take their numbers from OSAB's AISC Shapes Database v16.0 list"
        ));
    }
    Some(json!({ "type": "aisc", "name": s.name }))
}

/// `FRAMESECTION "s" EMBEDDEDSECTION "c"`: the steel I section inside an encased section; the section is
/// complete with it (else it stays held back and its frames are left out).
fn embedded(ctx: &mut Ctx, rec: &mut Rec, name: &str) {
    let core_name = rec.take_text("EMBEDDEDSECTION").unwrap_or("").to_string();
    let Some((mut s, material)) = ctx.encased.remove(name) else {
        rec.take_all();
        return;
    };
    update_frame_modifiers(rec, &ctx.units, &mut ctx.report, &mut s);
    rec.take_all();
    let core = ctx
        .sections
        .get(&core_name)
        .and_then(|&i| ctx.model.sections[i].shape.clone())
        .filter(|c| c["type"] == "i");
    let Some(core) = core else {
        if let Some(h) = ctx
            .held
            .definitions
            .get_mut(&("frame section", name.to_string()))
        {
            h.what = format!("frame section {name} (embedded section {core_name}: not an I shape)");
        }
        return;
    };
    if let Some(shape) = s.shape.as_mut() {
        shape["core"] = core;
    }
    ctx.held
        .definitions
        .remove(&("frame section", name.to_string()));
    ctx.section_material.insert(name.to_string(), material);
    ctx.sections
        .insert(name.to_string(), ctx.model.sections.len());
    ctx.model.sections.push(s);
}

const MODIFIER_KEYS: [&str; 8] = [
    "AMOD", "A2MOD", "A3MOD", "JMOD", "I2MOD", "I3MOD", "MMOD", "WMOD",
];

fn update_frame_modifiers(
    rec: &mut Rec,
    units: &Units,
    report: &mut Report,
    section: &mut Section,
) {
    let current = section.modifiers.as_array();
    if let Some(m) = factors_from(rec, units, report, &MODIFIER_KEYS, current) {
        section.modifiers = FrameModifiers::from_array(m);
    }
}

/// `SHELLPROP` in the slab, deck and wall sections: a definition or its modifiers.
pub(super) fn shell_prop(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    if ctx.is_held("area section", &name) {
        rec.take_all();
        return;
    }
    if rec
        .take_number("NOTIONALUSERVALUE", &ctx.units, &mut ctx.report)
        .is_some()
    {
        ctx.time_dep.shell_notional.push(name.clone());
    }
    if rec.rule.id == "deck-prop" && (rec.has("PROPTYPE") || rec.has("DECKTYPE")) {
        deck(ctx, rec, &name);
        return;
    }
    if !rec.has("PROPTYPE") && !rec.has("MATERIAL") {
        if let Some(&i) = ctx.area_sections.get(&name) {
            let modifiers = &mut ctx.model.area_sections[i].modifiers;
            if let Some(m) = factors_from(
                rec,
                &ctx.units,
                &mut ctx.report,
                &SHELL_MODIFIER_KEYS,
                modifiers.as_array(),
            ) {
                *modifiers = AreaModifiers::from_array(m);
            }
        } else if factors(rec, &ctx.units, &mut ctx.report, &SHELL_MODIFIER_KEYS).is_some() {
            ctx.report.unknown(
                rec.record.line,
                "value",
                rec.section,
                &rec.record.keyword,
                "",
                &name,
                "modifiers of a property the file does not define: left out",
            );
        }
        return;
    }
    let property_type = match rec.choose("PROPTYPE", &mut ctx.report) {
        Some("Wall") => "wall",
        _ => "slab",
    };
    let material = rec.take_text("MATERIAL").unwrap_or("").to_string();
    let mut kind = "shell-thin";
    if let Some((v, rule)) = rec.option("MODELINGTYPE") {
        match rule {
            Some(r) if r.status == Status::Map => {
                kind = match v {
                    "ShellThick" => "shell-thick",
                    "Membrane" => "membrane",
                    _ => "shell-thin",
                }
            }
            Some(r) => {
                let what = format!("area property {name} (MODELINGTYPE \"{v}\")");
                ctx.hold(
                    "area section",
                    &name,
                    r.id,
                    what,
                    r.status.effect().unwrap_or_default(),
                );
                rec.take_all();
                return;
            }
            None => rec.unknown_value("MODELINGTYPE", v, &mut ctx.report),
        }
    }
    let mut slab_type = "slab";
    if let Some((v, rule)) = rec.option("SLABTYPE") {
        match rule {
            Some(r) if r.status == Status::Map => slab_type = v,
            Some(r) => {
                let what = format!("area property {name} (SLABTYPE \"{v}\")");
                ctx.hold(
                    "area section",
                    &name,
                    r.id,
                    what,
                    r.status.effect().unwrap_or_default(),
                );
                rec.take_all();
                return;
            }
            None => rec.unknown_value("SLABTYPE", v, &mut ctx.report),
        }
    }
    if let Some(h) = ctx.held.definitions.get(&("material", material.clone())) {
        let (rule, what, effect) = (h.rule.clone(), h.what.clone(), h.effect.clone());
        ctx.hold("area section", &name, &rule, what, effect);
        rec.take_all();
        return;
    }
    let thickness = rec
        .take_number("SLABTHICKNESS", &ctx.units, &mut ctx.report)
        .or_else(|| rec.take_number("WALLTHICKNESS", &ctx.units, &mut ctx.report))
        .unwrap_or(0.0);
    let one_way = rec.take_yes("ONEWAYLOADDIST", &mut ctx.report) == Some(true);
    let stiff_zone = rec.take_yes("AUTORIGIDZONEAREA", &mut ctx.report) == Some(true);
    let mut s: AreaSection = serde_json::from_value(json!({
        "id": name,
        "type": kind,
        "material": material,
        "thickness": thickness,
        "property_type": property_type,
        "slab_type": slab_type.to_ascii_lowercase(),
    }))
    .expect("an area section");
    s.stiff_zone = stiff_zone;
    if one_way {
        if kind == "membrane" {
            s.one_way = true;
        } else {
            ctx.report.note(format!(
                "area property {name}: one-way load distribution applies to membranes only: not used"
            ));
        }
    }
    if let Some(m) = factors(rec, &ctx.units, &mut ctx.report, &SHELL_MODIFIER_KEYS) {
        s.modifiers = AreaModifiers::from_array(m);
    }
    ctx.area_sections
        .insert(name, ctx.model.area_sections.len());
    ctx.model.area_sections.push(s);
}

pub(super) fn finish_shell_modifiers(ctx: &mut Ctx) {
    // Compare the complete set of factors after reading all rows. OSAB applies the fixed values itself.
    for s in &mut ctx.model.area_sections {
        if s.slab_type == SlabType::Stiff && s.modifiers == AreaModifiers::STIFF {
            s.modifiers = AreaModifiers::default();
        }
    }
}

/// A deck property: always a one-way Membrane floor (OSAB's deck rule); its material is the fill's concrete
/// (the steel deck's for an unfilled one, which names no concrete), its thickness the total depth.
fn deck(ctx: &mut Ctx, rec: &mut Rec, name: &str) {
    rec.choose("PROPTYPE", &mut ctx.report);
    let kind = match rec.option("DECKTYPE") {
        Some(("Unfilled", Some(_))) => DeckType::Unfilled,
        Some(("Solid Slab", Some(_))) => DeckType::Solid,
        Some((v, None)) => {
            rec.unknown_value("DECKTYPE", v, &mut ctx.report);
            ctx.hold(
                "area section",
                name,
                "deck-prop.unknown",
                format!("deck property {name} (DECKTYPE \"{v}\")"),
                "a deck type the converter does not know: the areas using it are left out".into(),
            );
            rec.take_all();
            return;
        }
        _ => DeckType::Filled,
    };
    let conc = rec.take_text("CONCMATERIAL").map(str::to_string);
    let steel = rec.take_text("DECKMATERIAL").map(str::to_string);
    let material = conc.clone().or_else(|| steel.clone()).unwrap_or_default();
    let steel = steel.or(conc).unwrap_or_default();
    for m in [&material, &steel] {
        if let Some(h) = ctx.held.definitions.get(&("material", m.clone())) {
            let (rule, what, effect) = (h.rule.clone(), h.what.clone(), h.effect.clone());
            ctx.hold("area section", name, &rule, what, effect);
            rec.take_all();
            return;
        }
    }
    let (units, report) = (&ctx.units, &mut ctx.report);
    let mut num = |k: &str| rec.take_number(k, units, report).unwrap_or(0.0);
    let d = Deck {
        kind,
        steel: Id(steel),
        slab_depth: num("DECKSLABDEPTH"),
        rib_depth: num("DECKRIBDEPTH"),
        rib_width_top: num("DECKRIBWIDTHTOP"),
        rib_width_bottom: num("DECKRIBWIDTHBOTTOM"),
        rib_spacing: num("DECKRIBSPACING"),
        shear_thickness: num("DECKSHEARTHICKNESS"),
        unit_weight: num("DECKUNITWEIGHT"),
    };
    let mut s: AreaSection = serde_json::from_value(json!({
        "id": name,
        "type": "membrane",
        "material": material,
        "thickness": d.total_depth(),
        "property_type": "deck",
        "one_way": true,
    }))
    .expect("a deck section");
    s.deck = Some(d);
    if let Some(m) = factors(rec, &ctx.units, &mut ctx.report, &SHELL_MODIFIER_KEYS) {
        s.modifiers = AreaModifiers::from_array(m);
    }
    ctx.area_sections
        .insert(name.to_string(), ctx.model.area_sections.len());
    ctx.model.area_sections.push(s);
}

/// Column longitudinal reinforcement from `CONCRETE SECTIONS` (`CONCRETESECTION ... TYPE "Column"`),
/// used by fiber-frame hinges (`FROMSECTION "Yes"` and `Parametric Concrete PM2M3`).
#[derive(Debug, Clone)]
pub(super) struct ConcreteColumnBars {
    pub steel: String,
    pub count: [usize; 2],
    pub bar_area: f64,
    pub cover_center: f64,
}

fn parse_rect_bar_pattern(pattern: &str) -> Option<[usize; 2]> {
    let rest = pattern.strip_prefix("R-")?;
    let mut parts = rest.split('-');
    let n2: usize = parts.next()?.parse().ok()?;
    let n3: usize = parts.next()?.parse().ok()?;
    if parts.next().is_some() || n2 < 2 || n3 < 2 {
        return None;
    }
    Some([n2, n3])
}

/// `CONCRETESECTION` in `CONCRETE SECTIONS`.
pub(super) fn concrete_section(ctx: &mut Ctx, rec: &mut Rec) {
    rec.used(1);
    let name = rec.pos_text(0).unwrap_or("").to_string();
    let kind = rec.choose("TYPE", &mut ctx.report);
    let steel = rec.take_text("LONGBARMATERIAL").map(str::to_string);
    let pattern = rec.take_text("PATTERN").map(str::to_string);
    let (units, report) = (&ctx.units, &mut ctx.report);
    let cover = rec.take_number("COVER", units, report);
    let bar_area = rec.take_number("LONGBARAREA", units, report);
    let confine_area = rec.take_number("CONFINEBARAREA", units, report);

    if kind != Some("Column") {
        return;
    }
    let Some(steel) = steel.filter(|s| !s.is_empty()) else {
        return;
    };
    let Some(count) = pattern.as_deref().and_then(parse_rect_bar_pattern) else {
        return;
    };
    let Some(bar_area) = bar_area.filter(|&a| a > 0.0 && a.is_finite()) else {
        return;
    };
    let Some(clear_cover) = cover.filter(|&c| c > 0.0 && c.is_finite()) else {
        return;
    };
    let d_bar = (4.0 * bar_area / std::f64::consts::PI).sqrt();
    let d_tie = confine_area
        .filter(|&a| a > 0.0 && a.is_finite())
        .map_or(0.0, |a| (4.0 * a / std::f64::consts::PI).sqrt());
    let cover_center = clear_cover + d_tie + 0.5 * d_bar;
    ctx.concrete_sections.insert(
        name,
        ConcreteColumnBars {
            steel,
            count,
            bar_area,
            cover_center,
        },
    );
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::core::import_ctx::Held;
    use crate::report::Report;
    use crate::rules::Rec;
    use crate::text::keyword::parse;
    use crate::units::Units;

    #[test]
    fn material_time_dependent_raw_keys_are_parsed() {
        let text = r#"
$ MATERIAL PROPERTIES
  MATERIAL "C30" TYPE "Concrete" WEIGHTPERVOLUME 2.4e-5
  MATERIAL "C30" SYMTYPE "Isotropic" E 30000 U 0.2
  MATERIAL "C30" FC 30
  MATERIAL "C30" TIMEDEPENDENTE "Yes" MODULUSFACTOR 1 TIMEDEPENDENTCREEP "Yes" CREEPFACTOR 1.2 TIMEDEPENDENTSHRINKAGE "No" SHRINKAGEFACTOR 0.8 TIMEDEPCONCCODE "CEBFIP2010" RELHUMIDITY 65 SHRINKSTARTAGE 7
"#;
        let file = parse(text);
        let mat_rule = super::super::rules::KEYWORDS
            .iter()
            .find(|r| r.section == "MATERIAL PROPERTIES" && r.keyword == "MATERIAL")
            .unwrap();
        let mut ctx = Ctx {
            report: Report::default(),
            model: crate::empty_model(),
            titles: Vec::new(),
            stories: Vec::new(),
            story_index: HashMap::new(),
            stories_built: false,
            geo: super::super::objects::Geometry::default(),
            held: Held::new(true),
            section_material: HashMap::new(),
            concrete_sections: HashMap::new(),
            sections: HashMap::new(),
            area_sections: HashMap::new(),
            materials: HashMap::new(),
            patterns: HashMap::new(),
            catalogue: None,
            catalogue_noted: false,
            encased: HashMap::new(),
            springs: super::super::assigns::Springs::default(),
            cases: super::super::cases::Cases::new(&file),
            gauges: super::super::gauges::Gauges::default(),
            hinges: super::super::hinges::Hinges::default(),
            wall_fibers: super::super::wall_fibers::WallFibers::default(),
            cracking: super::super::cracking::Raw::default(),
            kds_widths: Vec::new(),
            options: super::super::options::Options::default(),
            time_dep: super::super::staged::TimeDepRaw::default(),
            area_material_overwrites: Vec::new(),
            no_length: HashMap::new(),
            extra: None,
            tower_stories: HashMap::new(),
            extra_patterns: Vec::new(),
            units: Units::from_names("N", "MM", "C").unwrap(),
        };
        for rec in &file.sections[0].records {
            let mut r = Rec::new(rec, "MATERIAL PROPERTIES", mat_rule);
            material(&mut ctx, &mut r);
            r.finish(&mut ctx.report);
        }
        let raw = ctx.time_dep.mats.get("C30").expect("raw time entry");
        assert_eq!(raw.code.as_deref(), Some("CEBFIP2010"));
        assert_eq!(raw.aging, Some(true));
        assert_eq!(raw.creep, Some(true));
        assert_eq!(raw.shrinkage, Some(false));
        assert_eq!(raw.modulus_factor, Some(1.0));
        assert_eq!(raw.creep_factor, Some(1.2));
        assert_eq!(raw.shrinkage_factor, Some(0.8));
        assert_eq!(raw.humidity, Some(65.0));
        assert_eq!(raw.shrinkage_start, Some(7.0));
        assert!(ctx.model.materials[0].time.is_none());
        assert!(ctx.report.not_converted.is_empty());
    }
}
