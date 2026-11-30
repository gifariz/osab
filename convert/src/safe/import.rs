//! SAFE text -> OSAB model.
//!
//! Tables are read in the order of [`rules::TABLES`] (definitions, objects, assignments, loads, cases),
//! whatever the file's order: the program writes them alphabetically, so assignments and loads would
//! otherwise come before the objects they name. Every table and field is looked up in the rules: unknown
//! ones are left out and reported; `Map` rows go to their handler through [`RowReader`], which reports every
//! field the handler does not take. Objects get OSAB's own new-object names (CONVERTER_PLAN.md, section 5):
//! joints `1, 2, ...` in the order of the point table, frames `M1, ...` (beams, then braces, then columns,
//! each in its table's order), areas `A1, ...` (floors, then walls); the report's name table gives each
//! object's unique name in the file.

use std::collections::{BTreeMap, HashMap, HashSet};

use osab_solver::model::MODEL_FORMAT;
use osab_solver::Model;

use super::{assigns, cases, cracking, loads, objects, options, rules, sections};
use crate::report::Report;
use crate::rules::{RowReader, Status};
use crate::text::table::TableFile;
use crate::units::Units;
use crate::ImportError;

/// A definition left out (a material, section or slab property OSAB cannot hold): reported as not
/// converted with the objects that use it, or as ignored when none does.
pub(super) struct Held {
    pub rule: String,
    pub what: String,
    pub effect: String,
    pub used: bool,
}

/// What the handlers build.
pub(super) struct Ctx {
    pub units: Units,
    pub report: Report,
    pub model: Model,
    /// Definitions left out, by kind ("material", "frame section", "area section") and name.
    pub held: BTreeMap<(&'static str, String), Held>,
    pub materials: HashMap<String, usize>,
    pub sections: HashMap<String, usize>,
    /// Frame section -> its material.
    pub section_material: HashMap<String, String>,
    pub area_sections: HashMap<String, usize>,
    pub patterns: HashMap<String, usize>,
    pub load_sets: HashMap<String, usize>,
    /// Point spring properties: stiffness UX ... RZ, in kN and m.
    pub point_springs: HashMap<String, [f64; 6]>,
    pub geo: objects::Geometry,
    pub cases: cases::Cases,
    pub options: options::Options,
    pub cracking: cracking::Raw,
}

impl Ctx {
    pub fn hold(
        &mut self,
        kind: &'static str,
        name: &str,
        rule: &str,
        what: String,
        effect: String,
    ) {
        self.held.entry((kind, name.to_string())).or_insert(Held {
            rule: rule.to_string(),
            what,
            effect,
            used: false,
        });
    }

    pub fn is_held(&self, kind: &'static str, name: &str) -> bool {
        self.held.contains_key(&(kind, name.to_string()))
    }

    /// Holds a definition because its material is held; `true` when it is.
    pub fn hold_with_material(&mut self, kind: &'static str, name: &str, material: &str) -> bool {
        let Some(h) = self.held.get(&("material", material.to_string())) else {
            return false;
        };
        let (rule, what, effect) = (h.rule.clone(), h.what.clone(), h.effect.clone());
        self.hold(kind, name, &rule, what, effect);
        true
    }

    /// An object uses a definition: when the definition is held, the object is reported with it and
    /// `true` comes back (the caller leaves the object out).
    pub fn uses_held(&mut self, kind: &'static str, name: &str, object: &str) -> bool {
        let Some(h) = self.held.get_mut(&(kind, name.to_string())) else {
            return false;
        };
        h.used = true;
        let (rule, what, effect) = (h.rule.clone(), h.what.clone(), h.effect.clone());
        self.report.drop(&rule, &what, &effect, Some(object));
        true
    }

    /// Reads factor fields into an array (1 where a field is missing); `None` when none is there.
    pub fn factors<const N: usize>(
        &mut self,
        row: &mut RowReader,
        fields: &[&str; N],
    ) -> Option<[f64; N]> {
        let mut out = [1.0; N];
        let mut any = false;
        for (k, f) in fields.iter().enumerate() {
            if let Some(v) = row.take_number(f, &self.units, &mut self.report) {
                out[k] = v;
                any = true;
            }
        }
        any.then_some(out)
    }

    /// A named thing the row refers to that the file does not define: reported, the row's purpose left out.
    pub fn missing(&mut self, row: &RowReader, field: &str, value: &str, what: &str) {
        self.report.unknown(
            row.row.line,
            "value",
            row.table,
            "",
            field,
            value,
            &format!("names no {what} in the file: left out"),
        );
    }
}

pub fn import(file: &TableFile) -> Result<(Model, Report), ImportError> {
    let control = file
        .table("PROGRAM CONTROL")
        .and_then(|t| t.rows.first())
        .ok_or(ImportError::NotATextModel)?;
    let program = control.get("ProgramName").unwrap_or("");
    if program != "SAFE" {
        return Err(ImportError::Program(program.to_string()));
    }
    let list = control
        .get("CurrUnits")
        .ok_or_else(|| ImportError::Units("PROGRAM CONTROL has no CurrUnits".into()))?;
    let units = Units::from_list(list).map_err(ImportError::Units)?;

    let mut ctx = Ctx {
        report: Report::default(),
        model: crate::empty_model(),
        units,
        held: BTreeMap::new(),
        materials: HashMap::new(),
        sections: HashMap::new(),
        section_material: HashMap::new(),
        area_sections: HashMap::new(),
        patterns: HashMap::new(),
        load_sets: HashMap::new(),
        point_springs: HashMap::new(),
        geo: objects::Geometry::default(),
        cases: cases::Cases::default(),
        options: options::Options::default(),
        cracking: cracking::Raw::default(),
    };
    let src = &mut ctx.report.source;
    src.format = "safe-text".into();
    src.program = "SAFE".into();
    src.version = control.get("Version").unwrap_or("").to_string();
    src.units = ctx.units.names.to_vec();
    src.saved = file.header.clone();

    let mut order: Vec<_> = file.tables.iter().collect();
    order.sort_by_key(|t| rules::rank(&t.name));
    let objects_rank = rules::rank("WALL OBJECT CONNECTIVITY");
    for t in order {
        if rules::rank(&t.name) > objects_rank && !ctx.geo.built {
            objects::build(&mut ctx);
        }
        let Some(rule) = rules::table(&t.name) else {
            let effect = format!("its {} rows left out", t.rows.len());
            ctx.report
                .unknown(t.line, "table", &t.name, "", "", "", &effect);
            continue;
        };
        match rule.status {
            Status::Ignore(reason) => ctx.report.ignore(rule.id, reason, t.rows.len().max(1)),
            Status::Drop(_) | Status::Later(_) => {
                let effect = rule.status.effect().unwrap_or_default();
                for _ in 0..t.rows.len().max(1) {
                    ctx.report.drop(rule.id, &t.name, &effect, None);
                }
                if rule.id == "safe.case.nonlinear" {
                    for r in &t.rows {
                        if let Some(n) = r.get("Name") {
                            ctx.cases.left.insert(n.to_string());
                        }
                    }
                }
            }
            Status::Map => {
                for r in &t.rows {
                    let mut row = RowReader::new(r, &t.name, rule, rules::COMMON);
                    handle(&mut ctx, &mut row);
                    row.finish(&mut ctx.report);
                }
            }
        }
    }
    if !ctx.geo.built {
        objects::build(&mut ctx);
    }
    for b in &file.bad_lines {
        ctx.report.unknown(
            b.line,
            "line",
            &b.text,
            "",
            "",
            "",
            &format!("{}: left out", b.message),
        );
    }
    if !file.end {
        ctx.report
            .note("the file has no END TABLE DATA line: it may be cut short");
    }
    cracking::finish(&mut ctx, file);
    finish(&mut ctx);
    // The program analyses concrete beams whose torsion modifier is 1 with 0.1 of their torsion (its own rule,
    // docs/SOURCES.md): the model gets OSAB's beam torsion factor for it.
    let n = crate::beams_at_full_torsion(&ctx.model);
    if n > 0 && ctx.model.beam_torsion_factor.is_none() {
        ctx.model.beam_torsion_factor = Some(0.1);
        ctx.report.note(format!(
            "beam torsion factor 0.1: the program that wrote the file analyses concrete beams whose torsion modifier is 1 with 0.1 of \
             their torsion ({n} beams)"
        ));
    }
    let mut model = ctx.model;
    model.version = Some(MODEL_FORMAT);
    Ok((model, ctx.report))
}

/// The handlers, by table rule id.
fn handle(ctx: &mut Ctx, row: &mut RowReader) {
    match row.rule.id {
        "safe.program-control" => {
            row.take("ProgramName");
            row.take("Version");
            row.take("CurrUnits");
        }
        "safe.tolerance" | "safe.modeling-options" => options::options(ctx, row),
        "safe.grid" | "safe.grid-line" => options::grid(ctx, row),
        "safe.material"
        | "safe.material.mechanical"
        | "safe.material.concrete"
        | "safe.material.steel" => sections::material(ctx, row),
        "safe.frame-section"
        | "safe.frame-section.general"
        | "safe.frame-section.circle"
        | "safe.frame-section.i" => sections::frame_section(ctx, row),
        "safe.slab" | "safe.wall" => sections::shell_prop(ctx, row),
        "safe.deck" => sections::deck(ctx, row),
        "safe.project-info" => {
            if let Some(t) = row.take("Project Name").filter(|t| !t.trim().is_empty()) {
                ctx.model.title = t.to_string();
            }
        }
        "safe.point" | "safe.frame" | "safe.area" => objects::connectivity(ctx, row),
        "safe.group" => options::group(ctx, row),
        "safe.restraint" => assigns::restraint(ctx, row),
        "safe.spring.point" | "safe.spring.line" | "safe.spring.area" => {
            assigns::spring_prop(ctx, row)
        }
        "safe.spring.assign" => assigns::spring_assign(ctx, row),
        "safe.frame.section"
        | "safe.frame.offsets"
        | "safe.frame.insertion"
        | "safe.frame.angle"
        | "safe.frame.auto-mesh"
        | "safe.frame.stations" => assigns::frame(ctx, row),
        "safe.area.section"
        | "safe.area.floor-mesh"
        | "safe.area.wall-mesh"
        | "safe.area.edge-constraint"
        | "safe.area.insertion"
        | "safe.area.angle"
        | "safe.area.modifiers" => assigns::area(ctx, row),
        "safe.pattern" => loads::pattern(ctx, row),
        "safe.load-set" => loads::load_set(ctx, row),
        "safe.joint-load" => loads::joint(ctx, row),
        "safe.frame-load" => loads::frame(ctx, row),
        "safe.area-load" | "safe.area-load-set" => loads::area(ctx, row),
        "safe.case" => cases::case(ctx, row),
        "safe.case.nonlinear" => cases::nonlinear(ctx, row),
        "safe.bar-sizes" => cracking::bar_size(ctx, row),
        "safe.cracking-options" => cracking::options(ctx, row),
        "safe.combo" => cases::combo(ctx, row),
        "safe.mass-source" => options::mass_source(ctx, row),
        "safe.mesh.floor" | "safe.mesh.wall" => options::mesh(ctx, row),
        id => ctx.report.internal.push(format!(
            "line {}: table rule {id} has no handler",
            row.row.line
        )),
    }
}

/// After every table: combinations, frames and areas left out with their definitions, held definitions no
/// object used, materials left out, the options that act on the whole model, and the counts.
fn finish(ctx: &mut Ctx) {
    cases::finish(ctx);
    options::finish(ctx);
    crate::incomplete_orthotropic(
        &mut ctx.model,
        &mut ctx.report,
        "safe.material.orthotropic.moduli",
    );
    let (rf, ra) = (&ctx.geo.removed_frames, &ctx.geo.removed_areas);
    if !rf.is_empty() || !ra.is_empty() {
        let gone: HashSet<String> = rf
            .iter()
            .map(|&i| ctx.model.frames[i].id.0.clone())
            .chain(ra.iter().map(|&i| ctx.model.areas[i].id.0.clone()))
            .collect();
        let mut k = 0;
        ctx.model.frames.retain(|_| {
            k += 1;
            !rf.contains(&(k - 1))
        });
        let mut k = 0;
        ctx.model.areas.retain(|_| {
            k += 1;
            !ra.contains(&(k - 1))
        });
        ctx.report.names.retain(|n| !gone.contains(&n.id));
    }
    let held_materials: HashSet<String> = ctx
        .held
        .keys()
        .filter(|(k, _)| *k == "material")
        .map(|(_, n)| n.clone())
        .collect();
    ctx.model
        .materials
        .retain(|m| !held_materials.contains(&m.id.0));
    let unused: Vec<String> = ctx
        .held
        .values()
        .filter(|h| !h.used)
        .map(|h| h.rule.clone())
        .collect();
    for rule in unused {
        ctx.report.ignore(
            &format!("{rule}.unused"),
            "a definition left out that no object uses: no effect",
            1,
        );
    }
    let m = &ctx.model;
    let counts = [
        ("stories", m.stories.len()),
        ("joints", m.nodes.len()),
        ("frames", m.frames.len()),
        ("areas", m.areas.len()),
        ("materials", m.materials.len()),
        ("frame sections", m.sections.len()),
        ("area sections", m.area_sections.len()),
        ("patterns", m.load_patterns.len()),
        ("cases", m.load_cases.len()),
        ("combinations", m.load_combinations.len()),
    ];
    for (k, n) in counts {
        if n > 0 {
            ctx.report.count(k, n);
        }
    }
}
