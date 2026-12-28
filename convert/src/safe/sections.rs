//! Definitions: materials (spread over several tables), concrete rectangular frame sections, slab and wall
//! properties. A definition OSAB cannot hold is held back ([`Ctx::hold`]) and reported with the objects that
//! use it.

use osab_solver::model::{
    AreaModifiers, AreaSection, Deck, DeckType, FrameModifiers, Material, MaterialType,
    Orthotropic, ShellType, SlabType,
};
use osab_solver::Id;
use serde_json::json;

use super::import::Ctx;
use super::rules::{FRAME_MODIFIERS, SHELL_MODIFIERS};
use crate::core::import_ctx::factors;
use crate::rules::{RowReader, Status};

/// Standard gravity in m/s²: a weight per volume over it is a mass per volume (kN, m: t/m³).
const G: f64 = 9.80665;

/// Two values read from the file agree (the program writes about 5 to 8 significant digits).
fn agree(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-4 * a.abs().max(b.abs())
}

/// The material a row names, made on first use.
fn material_index(ctx: &mut Ctx, name: &str) -> usize {
    *ctx.materials.entry(name.to_string()).or_insert_with(|| {
        ctx.model.materials.push(Material {
            time: None,
            id: Id(name.to_string()),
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
    })
}

/// The `MATERIAL PROPERTIES - ...` tables.
pub(super) fn material(ctx: &mut Ctx, row: &mut RowReader) {
    let name = row.take("Material").unwrap_or("").to_string();
    row.object = Some(name.clone());
    if ctx.is_held("material", &name) {
        row.take_all();
        return;
    }
    let i = material_index(ctx, &name);
    match row.rule.id {
        "safe.material" => {
            if let Some(t) = row.choose("Type", &mut ctx.report) {
                ctx.model.materials[i].kind = Some(match t {
                    "Concrete" => MaterialType::Concrete,
                    "Steel" | "Rebar" | "Tendon" | "ColdFormed" => MaterialType::Steel,
                    _ => MaterialType::Other,
                });
            }
            if let Some((v, rule)) = row.option("SymType") {
                match rule.map(|r| r.status) {
                    // Bars and tendons: no Poisson's ratio in the file; OSAB needs one.
                    Some(Status::Map) if v == "Uniaxial" => ctx.model.materials[i].nu = Some(0.0),
                    // The moduli come with the mechanical properties (the next table); one left out is 0.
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
                            format!("material {name} (SymType {v})"),
                            s.effect().unwrap_or_default(),
                        );
                        row.take_all();
                    }
                    None => row.unknown_value("SymType", v, &mut ctx.report),
                }
            }
        }
        "safe.material.mechanical" => {
            let (units, report) = (&ctx.units, &mut ctx.report);
            let e = row.take_number("E1", units, report);
            let nu = row.take_number("U12", units, report);
            let g = row.take_number("G12", units, report);
            let w = row.take_number("UnitWeight", units, report);
            let mass = row.take_number("UnitMass", units, report);
            row.choose("DensityType", report);
            let more: Vec<Option<f64>> = ["E2", "E3", "U13", "U23", "G13", "G23"]
                .into_iter()
                .map(|k| row.take_number(k, units, report))
                .collect();
            let m = &mut ctx.model.materials[i];
            if let Some(o) = &mut m.orthotropic {
                let v = |x: Option<f64>| x.unwrap_or(0.0);
                o.e = [v(e), v(more[0]), v(more[1])];
                o.nu = [v(nu), v(more[2]), v(more[3])];
                o.g = [v(g), v(more[4]), v(more[5])];
                crate::orthotropic_main_values(m);
            }
            let ortho = m.orthotropic.is_some();
            if let Some(e) = e {
                m.e = e;
            }
            if let Some(nu) = nu {
                m.nu = Some(nu);
            }
            if let Some(w) = w {
                m.weight = w;
            }
            // G (of an isotropic material) and the mass follow from E, nu and the weight in OSAB: a file whose
            // values differ is reported.
            let (e, nu, w) = (m.e, m.nu.unwrap_or(0.0), m.weight);
            let g = g.filter(|_| !ortho);
            if let Some(g) = g.filter(|g| *g > 0.0 && !agree(*g, e / (2.0 * (1.0 + nu)))) {
                ctx.report.drop(
                    "safe.material.shear-modulus",
                    &format!("G12 {g} that is not E / 2(1 + nu)"),
                    "OSAB works the shear modulus out from E and nu",
                    Some(&name),
                );
            }
            if let Some(mass) = mass.filter(|m| !agree(*m, w / G)) {
                ctx.report.drop(
                    "safe.material.unit-mass",
                    &format!("UnitMass {mass} that is not UnitWeight / g"),
                    "OSAB takes the mass from the weight: the material's mass is its weight / g",
                    Some(&name),
                );
            }
        }
        "safe.material.concrete" => {
            let (units, report) = (&ctx.units, &mut ctx.report);
            let fc = row.take_number("Fc", units, report);
            let user = row.take_yes("IsUserFr", report);
            let fr = row.take_number("UserFr", units, report);
            row.choose("LtWtConc", report);
            let m = &mut ctx.model.materials[i];
            if let Some(fc) = fc.filter(|v| *v > 0.0) {
                m.fc = Some(fc);
            }
            if user == Some(true) {
                m.fr = fr.filter(|v| *v > 0.0);
            }
        }
        _ => {
            let (units, report) = (&ctx.units, &mut ctx.report);
            let fy = row.take_number("Fy", units, report);
            let fu = row.take_number("Fu", units, report);
            let m = &mut ctx.model.materials[i];
            // Strengths written as 0: none given.
            if let Some(v) = fy.filter(|v| *v > 0.0) {
                m.fy = Some(v);
            }
            if let Some(v) = fu.filter(|v| *v > 0.0) {
                m.fu = Some(v);
            }
        }
    }
}

/// Holds a definition when an option field has a dropped value; `true` when it did (the row is taken).
fn hold_on(
    ctx: &mut Ctx,
    row: &mut RowReader,
    kind: &'static str,
    name: &str,
    field: &str,
) -> Option<&'static str> {
    let (v, rule) = row.option(field)?;
    match rule {
        Some(r) if r.status == Status::Map => Some(r.value),
        Some(r) => {
            ctx.hold(
                kind,
                name,
                r.id,
                format!("{kind} {name} ({field} {v})"),
                r.status.effect().unwrap_or_default(),
            );
            row.take_all();
            None
        }
        None => {
            row.unknown_value(field, v, &mut ctx.report);
            None
        }
    }
}

/// `FRAME SECTION PROPERTY DEFINITIONS - CONCRETE RECTANGULAR`, `- CONCRETE CIRCLE`, `- STEEL I/WIDE FLANGE`
/// (shapes) and `- GENERAL` (properties).
pub(super) fn frame_section(ctx: &mut Ctx, row: &mut RowReader) {
    let name = row.take("Name").unwrap_or("").to_string();
    let material = row.take("Material").unwrap_or("").to_string();
    row.object = Some(name.clone());
    for field in ["Column Drop Panel?", "Include Column Capital?"] {
        if row.has(field) {
            hold_on(ctx, row, "frame section", &name, field);
        }
        if ctx.is_held("frame section", &name) {
            return;
        }
    }
    if ctx.hold_with_material("frame section", &name, &material) {
        row.take_all();
        return;
    }
    let table = row.rule.id;
    let (units, report) = (&ctx.units, &mut ctx.report);
    let mut num = |f: &str| row.take_number(f, units, report);
    let mut fillet = 0.0;
    let mut offsets = false;
    let section = match table {
        "safe.frame-section.general" => {
            let mut v = |f: &str| num(f).unwrap_or(0.0);
            let (a, as2, as3, i33, i22, i23, j) = (
                v("Area"),
                v("As2"),
                v("As3"),
                v("I33"),
                v("I22"),
                v("I23"),
                v("J"),
            );
            let (d, b) = (v("Depth"), v("Width"));
            // Every offset field is read (a short-circuit would leave some untaken).
            let offs: Vec<f64> = ["CG Offset3", "CG Offset2", "SC Offset3", "SC Offset2"]
                .iter()
                .map(|f| v(f))
                .collect();
            offsets = offs.iter().any(|o| *o != 0.0);
            let mut s = json!({ "id": name, "A": a, "As2": as2, "As3": as3, "I33": i33, "I22": i22, "I23": i23,
                "J": j });
            if d > 0.0 {
                s["depth"] = json!(d);
            }
            if b > 0.0 {
                s["width"] = json!(b);
            }
            s
        }
        "safe.frame-section.circle" => {
            let d = num("Diameter").unwrap_or(0.0);
            json!({ "id": name, "shape": { "type": "circle", "diameter": d } })
        }
        "safe.frame-section.i" => {
            let mut v = |f: &str| num(f).unwrap_or(0.0);
            let (d, b, tf, tw) = (
                v("Total Depth"),
                v("Top Flange Width"),
                v("Top Flange Thickness"),
                v("Web Thickness"),
            );
            let (bb, tfb) = (v("Bottom Flange Width"), v("Bottom Flange Thickness"));
            fillet = v("Fillet Radius");
            let mut shape = json!({ "type": "i", "depth": d, "width": b, "flange": tf, "web": tw });
            // A bottom flange of its own (the same as the top: none written).
            if bb > 0.0 && bb != b {
                shape["bottom_width"] = json!(bb);
            }
            if tfb > 0.0 && tfb != tf {
                shape["bottom_flange"] = json!(tfb);
            }
            json!({ "id": name, "shape": shape })
        }
        _ => {
            let depth = num("Depth").unwrap_or(0.0);
            let width = num("Width").unwrap_or(0.0);
            json!({ "id": name, "shape": { "type": "rectangle", "depth": depth, "width": width } })
        }
    };
    let stiff_zone = row.take_yes("Rigid Zone?", &mut ctx.report) == Some(true);
    let mut s: osab_solver::model::Section = serde_json::from_value(section).expect("a section");
    s.stiff_zone = stiff_zone;
    if fillet > 0.0 {
        ctx.report.drop(
            "safe.frame-section.fillet",
            "frame sections with a root fillet radius",
            "root fillets are not drawn: the section's numbers are those of the shape without them",
            Some(&name),
        );
    }
    if offsets {
        ctx.report.drop(
            "safe.frame-section.offsets",
            "general frame sections with a centroid or shear centre offset",
            "the offsets are left out (the section acts at its centre)",
            Some(&name),
        );
    }
    if let Some(m) = factors(row, &ctx.units, &mut ctx.report, &FRAME_MODIFIERS) {
        s.modifiers = FrameModifiers::from_array(m);
    }
    ctx.section_material.insert(name.clone(), material);
    ctx.sections.insert(name, ctx.model.sections.len());
    ctx.model.sections.push(s);
}

/// `SLAB PROPERTY DEFINITIONS` and `WALL PROPERTY DEFINITIONS - SPECIFIED`.
pub(super) fn shell_prop(ctx: &mut Ctx, row: &mut RowReader) {
    let wall = row.rule.id == "safe.wall";
    let name = row.take("Name").unwrap_or("").to_string();
    let material = row.take("Material").unwrap_or("").to_string();
    let kind = match hold_on(ctx, row, "area section", &name, "Modeling Type") {
        Some("Shell-Thick") => "shell-thick",
        Some("Membrane") => "membrane",
        _ => "shell-thin",
    };
    if ctx.is_held("area section", &name) {
        return;
    }
    let mut slab_type = "slab";
    if !wall {
        if let Some(t) = hold_on(ctx, row, "area section", &name, "Property Type") {
            slab_type = match t {
                "Drop" => "drop",
                "Stiff" => "stiff",
                "Mat" | "Footing" => {
                    ctx.report.note(format!(
                        "slab property {name}: property type {t} analysed as a slab"
                    ));
                    "slab"
                }
                _ => "slab",
            };
        }
        if row.has("Orthotropic?") {
            hold_on(ctx, row, "area section", &name, "Orthotropic?");
        }
        if ctx.is_held("area section", &name) {
            return;
        }
    }
    if ctx.hold_with_material("area section", &name, &material) {
        row.take_all();
        return;
    }
    let thickness_field = if wall {
        "Wall Thickness"
    } else {
        "Slab Thickness"
    };
    let thickness = row
        .take_number(thickness_field, &ctx.units, &mut ctx.report)
        .unwrap_or(0.0);
    let stiff_zone =
        wall && row.take_yes("Include Auto Rigid Zone?", &mut ctx.report) == Some(true);
    let mut s: AreaSection = serde_json::from_value(json!({
        "id": name,
        "type": kind,
        "material": material,
        "thickness": thickness,
        "property_type": if wall { "wall" } else { "slab" },
        "slab_type": slab_type,
    }))
    .expect("an area section");
    s.stiff_zone = stiff_zone;
    // One-way load distribution (SAFE 23.3.2 writes it on every slab): membranes only.
    if !wall && row.take_yes("One Way Load Distribution?", &mut ctx.report) == Some(true) {
        if s.kind == ShellType::Membrane {
            s.one_way = true;
        } else {
            ctx.report.note(format!(
                "slab property {}: one-way load distribution applies to membranes only: not used",
                s.id
            ));
        }
    }
    if let Some(m) = factors(row, &ctx.units, &mut ctx.report, &SHELL_MODIFIERS) {
        s.modifiers = AreaModifiers::from_array(m);
    }
    // A Stiff slab: OSAB uses its fixed stiff factors in place of the section's modifiers; the file writes
    // the bending factor 100 there.
    if s.slab_type == SlabType::Stiff {
        let (a, b) = (s.modifiers.as_array(), AreaModifiers::STIFF.as_array());
        if a[..8] != b[..8] && s.modifiers != AreaModifiers::default() {
            ctx.report.note(format!(
                "slab property {name}: a Stiff slab's own modifiers are not used (OSAB applies the fixed stiff factors)"
            ));
        }
        s.modifiers = AreaModifiers::default();
    }
    ctx.area_sections
        .insert(name, ctx.model.area_sections.len());
    ctx.model.area_sections.push(s);
}

/// `DECK PROPERTY DEFINITIONS`: always a one-way Membrane floor (OSAB's deck rule, as the text import of the
/// other format); its material is the fill's concrete (the steel deck's for an unfilled one, which names no
/// slab material), its thickness the total depth.
pub(super) fn deck(ctx: &mut Ctx, row: &mut RowReader) {
    let name = row.take("Name").unwrap_or("").to_string();
    let kind = match hold_on(ctx, row, "area section", &name, "Deck Type") {
        Some("Unfilled") => DeckType::Unfilled,
        Some("Solid Slab") => DeckType::Solid,
        Some(_) => DeckType::Filled,
        None => {
            if !ctx.is_held("area section", &name) {
                ctx.hold(
                    "area section",
                    &name,
                    "safe.deck.type",
                    format!("deck property {name} (no known Deck Type)"),
                    "a deck type the converter does not know: the areas using it are left out"
                        .into(),
                );
            }
            row.take_all();
            return;
        }
    };
    let conc = row.take("Slab Material").map(str::to_string);
    let steel = row.take("Deck Material").map(str::to_string);
    let material = conc.clone().or_else(|| steel.clone()).unwrap_or_default();
    let steel = steel.or(conc).unwrap_or_default();
    if ctx.hold_with_material("area section", &name, &material)
        || ctx.hold_with_material("area section", &name, &steel)
    {
        row.take_all();
        return;
    }
    let (units, report) = (&ctx.units, &mut ctx.report);
    let mut num = |k: &str| row.take_number(k, units, report).unwrap_or(0.0);
    let d = Deck {
        kind,
        steel: Id(steel),
        slab_depth: num("Slab Depth"),
        rib_depth: num("Rib Depth"),
        rib_width_top: num("Rib Width Top"),
        rib_width_bottom: num("Rib Width Bottom"),
        rib_spacing: num("Rib Spacing"),
        shear_thickness: num("Deck Shear Thickness"),
        unit_weight: num("Deck Unit Weight"),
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
    if let Some(m) = factors(row, &ctx.units, &mut ctx.report, &SHELL_MODIFIERS) {
        s.modifiers = AreaModifiers::from_array(m);
    }
    ctx.area_sections
        .insert(name, ctx.model.area_sections.len());
    ctx.model.area_sections.push(s);
}
