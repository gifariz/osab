use std::collections::{HashMap, HashSet};

use osab_solver::model::{AreaPropertyType, DeckType, MaterialType, ShellType, SlabType};
use osab_solver::{Id, Model};
use serde_json::Value;

use super::super::rules::{FRAME_MODIFIERS, SHELL_MODIFIERS};
use super::prepare::shape_kind;
use super::{number, yes, Rows};
use crate::report::Report;

pub(super) struct Definitions {
    pub(super) general: Rows,
    pub(super) mech: Rows,
    pub(super) conc: Rows,
    pub(super) steel: Rows,
    pub(super) rect: Rows,
    pub(super) circle: Rows,
    pub(super) isec: Rows,
    pub(super) gen_sections: Rows,
    pub(super) slabs: Rows,
    pub(super) walls: Rows,
    pub(super) decks: Rows,
}

pub(super) fn definitions<'a>(
    m: &'a Model,
    units: &str,
    report: &mut Report,
) -> (Definitions, HashSet<&'a Id>, HashSet<&'a Id>) {
    // Definitions.
    let mut general = Rows::new();
    let mut mech = Rows::new();
    let mut conc = Rows::new();
    let mut steel = Rows::new();
    // The program's default thermal coefficients (per degree of the text's temperature unit: C with metres,
    // F with inches): OSAB has no temperature loads and keeps none, so a coefficient read from a text is not
    // given back.
    let fahrenheit = units.ends_with('F');
    let thermal = |kind: &str| -> String {
        match (kind, fahrenheit) {
            ("Concrete", false) => "9.9E-06",
            ("Concrete", true) => "5.5E-06",
            ("Steel", false) => "1.17E-05",
            ("Steel", true) => "6.5E-06",
            _ => "0",
        }
        .into()
    };
    for mat in &m.materials {
        let kind = match mat.kind {
            Some(MaterialType::Concrete) => "Concrete",
            Some(MaterialType::Steel) => "Steel",
            _ => "Other",
        };
        let id = mat.id.0.clone();
        let sym = if mat.orthotropic.is_some() {
            "Orthotropic"
        } else {
            "Isotropic"
        };
        general.push(vec![
            ("Material", id.clone()),
            ("Type", kind.into()),
            ("SymType", sym.into()),
        ]);
        let mut r = vec![
            ("Material", id.clone()),
            ("DensityType", "Weight".into()),
            ("UnitWeight", number(mat.weight)),
        ];
        if let Some(o) = mat.orthotropic {
            // The program's fields (`checks/safe_orthotropic_text.cs`); a thermal coefficient per axis.
            for (k, v) in ["E1", "E2", "E3"].into_iter().zip(o.e) {
                r.push((k, number(v)));
            }
            for (k, v) in ["G12", "G13", "G23"].into_iter().zip(o.g) {
                r.push((k, number(v)));
            }
            for (k, v) in ["U12", "U13", "U23"].into_iter().zip(o.nu) {
                r.push((k, number(v)));
            }
            r.extend([
                ("A1", thermal(kind)),
                ("A2", thermal(kind)),
                ("A3", thermal(kind)),
            ]);
        } else {
            r.push(("E1", number(mat.e)));
            r.push(("A1", thermal(kind)));
            if let Some(nu) = mat.nu {
                r.push(("U12", number(nu)));
            }
        }
        mech.push(r);
        if kind == "Concrete" {
            let mut r = vec![("Material", id.clone())];
            if let Some(fc) = mat.fc {
                r.push(("Fc", number(fc)));
            }
            r.push(("LtWtConc", "No".into()));
            match mat.fr {
                Some(fr) => r.extend([("IsUserFr", "Yes".into()), ("UserFr", number(fr))]),
                None => r.push(("IsUserFr", "No".into())),
            }
            // The program's defaults for its nonlinear stress-strain curve, which OSAB does not use.
            r.extend([
                ("SSCurveOpt", "Mander".into()),
                ("SSHysType", "Concrete".into()),
                ("SFc", "0.00221914".into()),
                ("SCap", "0.005".into()),
                ("FinalSlope", "-0.1".into()),
                ("FAngle", "0".into()),
                ("DAngle", "0".into()),
            ]);
            conc.push(r);
        }
        if kind == "Steel" && (mat.fy.is_some() || mat.fu.is_some()) {
            let mut r = vec![("Material", id.clone())];
            if let Some(v) = mat.fy {
                r.push(("Fy", number(v)));
            }
            if let Some(v) = mat.fu {
                r.push(("Fu", number(v)));
            }
            steel.push(r);
        }
    }
    report.count("materials", m.materials.len());

    let section_material: HashMap<&Id, &Id> = m
        .frames
        .iter()
        .filter(|f| !f.section.0.is_empty())
        .map(|f| (&f.section, &f.material))
        .collect();
    let first_material = m
        .materials
        .first()
        .map(|x| x.id.clone())
        .unwrap_or_default();
    let (mut rect, mut circle, mut isec, mut gen_sections) =
        (Rows::new(), Rows::new(), Rows::new(), Rows::new());
    for s in &m.sections {
        let shape = s.shape.clone().unwrap_or(Value::Null);
        let dim = |k: &str| number(shape.get(k).and_then(Value::as_f64).unwrap_or(0.0));
        let material = section_material
            .get(&s.id)
            .map_or(first_material.0.clone(), |x| x.0.clone());
        let mut r = vec![("Name", s.id.0.clone()), ("Material", material)];
        let kind = shape_kind(s);
        match kind {
            Some("general") => {
                if let Some(d) = s.depth {
                    r.push(("Depth", number(d)));
                }
                if let Some(b) = s.width {
                    r.push(("Width", number(b)));
                }
                r.extend([
                    ("Area", number(s.A)),
                    ("As2", number(s.As2)),
                    ("As3", number(s.As3)),
                    ("I33", number(s.I33)),
                    ("I22", number(s.I22)),
                    ("I23", number(s.I23)),
                    ("J", number(s.J)),
                    ("Section Type", "Column".into()),
                ]);
            }
            Some("circle") => r.extend([
                ("From File?", "No".into()),
                ("Diameter", dim("diameter")),
                ("Rigid Zone?", yes(s.stiff_zone).into()),
                ("Column Drop Panel?", "No".into()),
                ("Include Column Capital?", "No".into()),
                ("Notional Size Type", "Auto".into()),
                ("Notional Auto Factor", "1".into()),
            ]),
            Some("i") => {
                let bottom = |k: &str, top: &str| {
                    number(
                        shape
                            .get(k)
                            .or_else(|| shape.get(top))
                            .and_then(Value::as_f64)
                            .unwrap_or(0.0),
                    )
                };
                r.extend([
                    ("From File?", "No".into()),
                    ("Total Depth", dim("depth")),
                    ("Top Flange Width", dim("width")),
                    ("Top Flange Thickness", dim("flange")),
                    ("Web Thickness", dim("web")),
                    ("Bottom Flange Width", bottom("bottom_width", "width")),
                    ("Bottom Flange Thickness", bottom("bottom_flange", "flange")),
                    ("Fillet Radius", "0".into()),
                ]);
            }
            _ => r.extend([
                ("From File?", "No".into()),
                ("Depth", dim("depth")),
                ("Width", dim("width")),
                ("Rigid Zone?", yes(s.stiff_zone).into()),
                ("Column Drop Panel?", "No".into()),
                ("Include Column Capital?", "No".into()),
                ("Notional Size Type", "Auto".into()),
                ("Notional Auto Factor", "1".into()),
                // A column section needs no bar materials (a beam section without them is skipped by the program).
                ("Section Type", "Column".into()),
            ]),
        }
        for (k, v) in FRAME_MODIFIERS.iter().zip(s.modifiers.as_array()) {
            r.push((k, number(v)));
        }
        match kind {
            Some("general") => gen_sections.push(r),
            Some("circle") => circle.push(r),
            Some("i") => isec.push(r),
            _ => rect.push(r),
        }
    }
    report.count("frame sections", m.sections.len());

    let mut slabs = Rows::new();
    let mut walls = Rows::new();
    let mut decks = Rows::new();
    let walled: HashSet<&Id> = m
        .area_sections
        .iter()
        .filter(|s| s.property_type == Some(AreaPropertyType::Wall))
        .map(|s| &s.id)
        .collect();
    for s in &m.area_sections {
        if let Some(d) = &s.deck {
            decks.push(deck_row(s, d));
            continue;
        }
        let kind = match s.kind {
            ShellType::ShellThin => "Shell-Thin",
            ShellType::ShellThick => "Shell-Thick",
            ShellType::Membrane => "Membrane",
        };
        let mut r = vec![("Name", s.id.0.clone()), ("Modeling Type", kind.into())];
        let wall = walled.contains(&s.id);
        if wall {
            r.extend([
                ("Material", s.material.0.clone()),
                ("Wall Thickness", number(s.thickness)),
                ("Include Auto Rigid Zone?", yes(s.stiff_zone).into()),
            ]);
        } else {
            let t = match s.slab_type {
                SlabType::Slab => "Slab",
                SlabType::Drop => "Drop",
                SlabType::Stiff => "Stiff",
            };
            r.extend([
                ("Property Type", t.into()),
                ("Material", s.material.0.clone()),
                ("Slab Thickness", number(s.thickness)),
                ("Notional Size Type", "Auto".into()),
                ("Notional Auto Factor", "1".into()),
            ]);
        }
        for (k, v) in SHELL_MODIFIERS.iter().zip(s.modifiers.as_array()) {
            r.push((k, number(v)));
        }
        if wall {
            walls.push(r);
        } else {
            r.extend([
                ("Orthotropic?", "No".into()),
                ("One Way Load Distribution?", yes(s.one_way).into()),
            ]);
            slabs.push(r);
        }
    }
    report.count("area sections", m.area_sections.len());
    let deck_ids: HashSet<&Id> = m
        .area_sections
        .iter()
        .filter(|s| s.deck.is_some())
        .map(|s| &s.id)
        .collect();

    (
        Definitions {
            general,
            mech,
            conc,
            steel,
            rect,
            circle,
            isec,
            gen_sections,
            slabs,
            walls,
            decks,
        },
        walled,
        deck_ids,
    )
}

/// The tables of cracked floors (none without cracking settings): the cracking options (Quick bars, or User and
/// Designed with the least ratio), the bar sizes they and the design preferences name, the preferences of
/// [`CRACK_CODE`] (covers, bar size, inner layer). With a slab design, write its preferences, rebar material,
/// floor overrides and strength combinations.
pub(super) fn cracking_tables(
    m: &Model,
    general: &mut Rows,
    mech: &mut Rows,
    report: &mut Report,
) -> Vec<(&'static str, Rows)> {
    let Some(c) = &m.cracking else {
        return Vec::new();
    };
    let mut out: Vec<(&'static str, Rows)> = Vec::new();
    let inch = 0.0254 / m.units.metres();
    // Bar sizes, by diameter: the preferences' bar and the Quick bars (a diameter from each one's area).
    let mut sizes: Vec<(String, f64, f64)> = Vec::new();
    let mut size = |d: f64, a: f64| -> String {
        if let Some(s) = sizes
            .iter()
            .find(|s| (s.1 - d).abs() <= 1e-9 * d && (s.2 - a).abs() <= 1e-9 * a)
        {
            return s.0.clone();
        }
        let mut name = bar_name(d, inch);
        let base = name.clone();
        let mut k = 1;
        while sizes.iter().any(|s| s.0 == name) {
            k += 1;
            name = format!("{base}_{k}");
        }
        sizes.push((name.clone(), d, a));
        name
    };
    let pref_bar = size(
        c.bar_diameter,
        std::f64::consts::PI / 4.0 * c.bar_diameter.powi(2),
    );
    let quick = |b: &osab_solver::cracked::Bars, size: &mut dyn FnMut(f64, f64) -> String| {
        let d = (4.0 * b.bar_area / std::f64::consts::PI).sqrt();
        (size(d, b.bar_area), b.spacing)
    };
    let mut options = Rows::new();
    let mut r = Vec::new();
    match (&c.top, &c.bottom) {
        (Some(t), Some(b)) => {
            let (ts, tsp) = quick(t, &mut size);
            let (bs, bsp) = quick(b, &mut size);
            r.extend([
                ("Reinforcement Source", "Quick".to_string()),
                ("Top Bar Size", ts),
                ("Top Bar Spacing", number(tsp)),
                ("Bottom Bar Size", bs),
                ("Bottom Bar Spacing", number(bsp)),
            ]);
        }
        _ => r.push(("Reinforcement Source", "User and Designed".to_string())),
    }
    r.extend([
        ("Minimum Tension Ratio", number(c.min_tension_ratio)),
        ("Minimum Compression Ratio", "0".to_string()),
    ]);
    options.push(r);
    out.push(("ANALYSIS OPTIONS - CRACKING ANALYSIS OPTIONS", options));
    let mut bars = Rows::new();
    for (name, d, a) in &sizes {
        bars.push(vec![
            ("Name", name.clone()),
            ("Diameter", number(*d)),
            ("Area", number(*a)),
        ]);
    }
    out.push(("REINFORCING BAR SIZES", bars));
    let inner = match c.inner {
        osab_solver::cracked::InnerLayer::One => "Layer A",
        osab_solver::cracked::InnerLayer::Two => "Layer B",
    };
    let mut pref = vec![
        ("CoverTop", number(c.cover_top)),
        ("CoverBot", number(c.cover_bottom)),
        ("BarSize", pref_bar),
        ("InnerLayer", inner.to_string()),
    ];
    // The slab design's own values, else the program's defaults (its text reports every field left out).
    let mut design: Option<(f64, bool, f64)> = None;
    if let Some(d) = &c.designed {
        let mut floors = m
            .areas
            .iter()
            .filter(|a| {
                !a.opening
                    && m.area_section(&a.section)
                        .is_some_and(|s| s.property_type != Some(AreaPropertyType::Wall))
            })
            .peekable();
        let unsupported = if c.top.is_some() {
            Some("the text model takes one reinforcement source: the Quick bars are written")
        } else if floors.peek().is_none() {
            Some("the text model's slab design requires a floor")
        } else if d.combos.is_empty()
            || d.combos
                .iter()
                .any(|id| !m.load_combinations.iter().any(|combo| &combo.id == id))
        {
            Some("the text model's slab design requires named load combinations")
        } else {
            None
        };
        if let Some(reason) = unsupported {
            report.not_written("cracking.designed", reason, 1);
        } else {
            if c.crack_beams && m.frames.iter().any(|f| !f.section.0.is_empty()) {
                report.not_written(
                    "cracking.designed (beam bars)",
                    "the text carries the slab design assignments only",
                    1,
                );
            }
            design = Some((d.phi, d.ignore_beneficial_axial, d.pattern_live_factor));

            let mut material = REBAR.to_string();
            let mut suffix = 1;
            while m
                .materials
                .iter()
                .any(|mat| mat.id.0.eq_ignore_ascii_case(&material))
            {
                suffix += 1;
                material = format!("{REBAR}_{suffix}");
            }
            let es = REBAR_E_KN_M2 * 1000.0 / m.units.newtons() * m.units.metres().powi(2);
            general.push(vec![
                ("Material", material.clone()),
                ("Type", "Rebar".into()),
                ("SymType", "Uniaxial".into()),
            ]);
            mech.push(vec![
                ("Material", material.clone()),
                ("DensityType", "Weight".into()),
                ("UnitWeight", "0".into()),
                ("E1", number(es)),
                ("A1", "0".into()),
            ]);
            let fu = 1.5 * d.fy;
            let mut rebar = Rows::new();
            rebar.push(vec![
                ("Material", material.clone()),
                ("Fy", number(d.fy)),
                ("Fu", number(fu)),
                ("Fye", number(1.1 * d.fy)),
                ("Fue", number(1.1 * fu)),
                ("SSCurveOpt", "Simple".into()),
                ("SSHysType", "Kinematic".into()),
                ("SHard", "0.01".into()),
                ("SCap", "0.09".into()),
                ("FinalSlope", "-0.1".into()),
            ]);
            out.push(("MATERIAL PROPERTIES - REBAR DATA", rebar));

            let mut over = Rows::new();
            for a in floors {
                over.push(vec![
                    ("Unique Name", a.id.0.clone()),
                    ("Rebar Material", material.clone()),
                    ("Cover Specification Type", "From Preferences".into()),
                    ("LLRF", "1".into()),
                    ("Design?", "Yes".into()),
                    ("Ignote PT?", "No".into()),
                ]);
            }
            out.push((
                "CONCRETE SLAB DESIGN OVERWRITES - FINITE ELEMENT BASED",
                over,
            ));
            let mut combos = Rows::new();
            for id in &d.combos {
                combos.push(vec![
                    ("Combo Type", "Strength".into()),
                    ("Combo Name", id.0.clone()),
                ]);
            }
            out.push(("CONCRETE SLAB DESIGN LOAD COMBINATION DATA", combos));
        }
    }
    let (phi, ignore_pu, pattern) = design.unwrap_or((0.9, true, 0.75));
    // The row requires the defaults for fields outside the slab flexure design.
    pref.extend([
        ("PhiTen", number(phi)),
        ("PhiComp", "0.65".into()),
        ("PhiShear", "0.75".into()),
        ("Ignore Pu?", yes(ignore_pu).into()),
        ("Pattern Live Load Factor", number(pattern)),
        ("PTCGSTop", number(inch)),
        ("PTCGSBotExt", number(1.75 * inch)),
        ("PTCGSBotInt", number(inch)),
        ("SlabType", "Two Way".into()),
        ("Cover Beam Top", number(1.5 * inch)),
        ("Cover Beam Bottom", number(1.5 * inch)),
        ("PTCGS Beam Top", number(2.0 * inch)),
        ("PTCGS Beam Bottom", number(2.0 * inch)),
        ("UserStress", "No".into()),
        ("InitConcRat", "0.8".into()),
    ]);
    let mut p = Rows::new();
    p.push(pref);
    out.push(("CONCRETE DESIGN PREFERENCES - ACI 318-14", p));
    out
}

/// A bar size's name by its diameter: whole millimetres ("16"), else eighths of an inch ("#5"), else the
/// millimetres to one decimal ("9.5"); `inch` is an inch in the model's length unit.
fn bar_name(d: f64, inch: f64) -> String {
    let mm = d / inch * 25.4;
    let eighths = d / inch * 8.0;
    if (mm - mm.round()).abs() <= 0.01 * mm.max(1.0) / 10.0 && mm.round() >= 1.0 {
        format!("{}", mm.round())
    } else if (eighths - eighths.round()).abs() <= 0.002 * eighths && eighths.round() >= 2.0 {
        format!("#{}", eighths.round())
    } else {
        format!("{:.1}", mm)
    }
}

const REBAR: &str = "OSAB_REBAR";

/// Bars of 29,000 ksi in kN/m2: the modulus the program's cracked cases use for every bar.
pub(super) const REBAR_E_KN_M2: f64 = 199_947_961.501_882_5;

/// The design code whose preferences carry the covers, bar size and inner layer of cracked floors (the one
/// OSAB's cracked rules were measured with).
pub(super) const CRACK_CODE: &str = "ACI 318-14";

/// A deck property's row, as the program writes it (measured, `checks/safe_title_deck.cs`): the fill's
/// `"Slab Material"` and `"Slab Depth"` for a filled or solid slab deck, the `"Deck Material"` and the ribs,
/// shear thickness and unit weight for a filled or unfilled one; then the modifiers. The shear studs are
/// design data (OSAB has none): not written, the program reads a deck without them (measured).
fn deck_row(
    s: &osab_solver::model::AreaSection,
    d: &osab_solver::model::Deck,
) -> Vec<(&'static str, String)> {
    let kind = match d.kind {
        DeckType::Filled => "Filled",
        DeckType::Unfilled => "Unfilled",
        DeckType::Solid => "Solid Slab",
    };
    let mut r = vec![("Name", s.id.0.clone()), ("Deck Type", kind.into())];
    if d.kind != DeckType::Unfilled {
        r.extend([
            ("Slab Material", s.material.0.clone()),
            ("Slab Depth", number(d.slab_depth)),
        ]);
    }
    if d.kind != DeckType::Solid {
        r.extend([
            ("Deck Material", d.steel.0.clone()),
            ("Rib Depth", number(d.rib_depth)),
            ("Rib Width Top", number(d.rib_width_top)),
            ("Rib Width Bottom", number(d.rib_width_bottom)),
            ("Rib Spacing", number(d.rib_spacing)),
            ("Deck Shear Thickness", number(d.shear_thickness)),
            ("Deck Unit Weight", number(d.unit_weight)),
        ]);
    }
    for (k, v) in SHELL_MODIFIERS.iter().zip(s.modifiers.as_array()) {
        r.push((k, number(v)));
    }
    r
}
