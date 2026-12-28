//! ETABS text -> OSAB model.
//!
//! Sections are read in the format's own order ([`rules::SECTIONS`]), whatever the file's, so
//! that definitions come before the objects that use them and objects before their loads. Every section
//! is looked up in the rules: unknown sections and keywords are left out and reported; ignored and dropped
//! ones are counted; `Map` records go to their handler, which reads them through [`Rec`] so that every
//! key it does not take is reported. Objects get OSAB's own new-object names:
//! the plan objects and their story assignments are numbered once, before the first
//! assignment is read ([`objects::number`]).

use std::collections::{HashMap, HashSet};

use osab_solver::model::Story;
use osab_solver::{Id, Model};

use super::{
    assigns, cases, cracking, gauges, hinges, loads, objects, options, rules, sections, staged,
    wall_fibers,
};
use crate::core::import_ctx::{drive, report_bad_lines, Held, RuleGroup, RuleRecord};
use crate::extra::Extra;
use crate::report::Report;
use crate::rules::{Rec, Status};
use crate::text::keyword::{KeywordFile, Record};
use crate::units::Units;
use crate::ImportError;

/// A story as the file lists it (from the top).
pub(super) struct RawStory {
    pub name: String,
    pub height: Option<f64>,
    pub elev: Option<f64>,
}

/// What the handlers build.
pub(super) struct Ctx {
    pub units: Units,
    pub report: Report,
    pub model: Model,
    pub titles: Vec<String>,
    pub stories: Vec<RawStory>,
    /// Story name -> index, the base 0 (set once the stories are read).
    pub story_index: HashMap<String, usize>,
    pub stories_built: bool,
    pub geo: objects::Geometry,
    pub held: Held,
    /// Frame section -> its material.
    pub section_material: HashMap<String, String>,
    /// Concrete column section bars from `CONCRETE SECTIONS`.
    pub concrete_sections: HashMap<String, sections::ConcreteColumnBars>,
    pub sections: HashMap<String, usize>,
    pub area_sections: HashMap<String, usize>,
    pub materials: HashMap<String, usize>,
    pub patterns: HashMap<String, usize>,
    /// The section catalogue named by the last `FILE` key: it holds for the frame sections after it.
    pub catalogue: Option<String>,
    /// The catalogue note was given.
    pub catalogue_noted: bool,
    /// Encased sections waiting for their embedded section (and their material).
    pub encased: HashMap<String, (osab_solver::model::Section, String)>,
    /// Point spring properties, named and unnamed (springs assigned to joints directly).
    pub springs: assigns::Springs,
    pub cases: cases::Cases,
    pub gauges: gauges::Gauges,
    pub hinges: hinges::Hinges,
    pub wall_fibers: wall_fibers::WallFibers,
    pub options: options::Options,
    pub cracking: cracking::Raw,
    pub time_dep: staged::TimeDepRaw,
    /// Areas with `MATERIALOVERWRITE "m"`: `(area_index, material_name)`.
    pub area_material_overwrites: Vec<(usize, String)>,
    /// KDS 41 12 00 wind patterns' widths in the text (`XWIDTH`, `YWIDTH`), by pattern index: compared with
    /// OSAB's at the end.
    pub kds_widths: Vec<(usize, f64, f64, Option<f64>)>,
    /// The extra file (`--extra`): what the text does not hold, from the program's API.
    pub extra: Option<Extra>,
    /// Patterns whose automatic loads come from the extra file (by index), placed at the end.
    pub extra_patterns: Vec<usize>,
    /// A multi-tower text's `"tower-story"` names and the story each is read as ([`super::towers`]).
    pub tower_stories: HashMap<String, String>,
    /// The extra file's distributed frame loads over no length, by (frame label, story, pattern): their sizes,
    /// taken as the text's whole-span rows that match them are left out.
    pub no_length: HashMap<(String, String, String), Vec<f64>>,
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
        self.held.hold(kind, name, rule, what, effect);
    }

    pub fn is_held(&self, kind: &'static str, name: &str) -> bool {
        self.held.is_held(kind, name)
    }

    /// An object uses a definition: when the definition is held, the object is reported with it and
    /// `true` comes back (the caller leaves the object out).
    pub fn uses_held(&mut self, kind: &'static str, name: &str, object: &str) -> bool {
        self.held.uses_held(kind, name, object, &mut self.report)
    }
}

fn find<'a>(file: &'a KeywordFile, section: &str, keyword: &str) -> Option<&'a Record> {
    file.section(section)?
        .records
        .iter()
        .find(|r| r.keyword == keyword)
}

pub fn import(file: &KeywordFile) -> Result<(Model, Report), ImportError> {
    import_with(file, false)
}

/// [`import`], with the cracked set-up ([`super::crack_setup`]) when `crack_setup`.
pub fn import_with(file: &KeywordFile, crack_setup: bool) -> Result<(Model, Report), ImportError> {
    import_full(file, crack_setup, None)
}

/// [`import_with`], with the extra file read from the model through the program's API ([`crate::extra`]).
pub fn import_full(
    file: &KeywordFile,
    crack_setup: bool,
    extra: Option<&Extra>,
) -> Result<(Model, Report), ImportError> {
    // A multi-tower text is read as one tower when its towers' stories are one set (else refused).
    let towers = super::towers::one_tower(file)?;
    let file = towers.as_ref().map_or(file, |(f, _, _)| f);
    let program = find(file, "PROGRAM INFORMATION", "PROGRAM").ok_or(ImportError::NotATextModel)?;
    let name = program.tokens.first().map(|t| t.as_str()).unwrap_or("");
    if name != "ETABS" {
        return Err(ImportError::Program(name.to_string()));
    }
    let version = program
        .tokens
        .windows(2)
        .find(|w| w[0].as_str() == "VERSION")
        .map(|w| w[1].as_str().to_string())
        .unwrap_or_default();
    let units = find(file, "CONTROLS", "UNITS")
        .ok_or_else(|| ImportError::Units("the file has no UNITS record".into()))?;
    let names: Vec<&str> = units.tokens.iter().map(|t| t.as_str()).collect();
    let units = match names.as_slice() {
        [f, l, t, ..] => Units::from_names(f, l, t).map_err(ImportError::Units)?,
        _ => {
            return Err(ImportError::Units(format!(
                "UNITS {}: not force, length, temperature",
                names.join(" ")
            )))
        }
    };

    let mut ctx = Ctx {
        report: Report::default(),
        model: crate::empty_model(),
        titles: Vec::new(),
        stories: Vec::new(),
        story_index: HashMap::new(),
        stories_built: false,
        geo: objects::Geometry::default(),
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
        springs: assigns::Springs::default(),
        cases: cases::Cases::new(file),
        gauges: gauges::Gauges::default(),
        hinges: hinges::Hinges::default(),
        wall_fibers: wall_fibers::WallFibers::default(),
        cracking: cracking::Raw::default(),
        kds_widths: Vec::new(),
        options: options::Options::default(),
        time_dep: staged::TimeDepRaw::default(),
        area_material_overwrites: Vec::new(),
        no_length: extra
            .map(|e| {
                let mut m: HashMap<(String, String, String), Vec<f64>> = HashMap::new();
                for l in &e.frame_loads_no_length {
                    m.entry((l.frame.clone(), l.story.clone(), l.pattern.clone()))
                        .or_default()
                        .push(l.value.abs());
                }
                m
            })
            .unwrap_or_default(),
        extra: extra.cloned(),
        tower_stories: towers
            .as_ref()
            .map(|(_, _, n)| n.clone())
            .unwrap_or_default(),
        extra_patterns: Vec::new(),
        units,
    };
    let src = &mut ctx.report.source;
    src.format = "etabs-text".into();
    src.program = "ETABS".into();
    src.version = version;
    src.units = ctx.units.names.to_vec();
    src.saved = file.header.clone();
    for n in towers.iter().flat_map(|(_, notes, _)| notes) {
        ctx.report.note(n.clone());
    }

    let mut order: Vec<_> = file.sections.iter().collect();
    order.sort_by_key(|s| rules::rank(&s.name));
    let stories_rank = rules::rank("STORIES - IN SEQUENCE FROM TOP");
    // Objects are numbered before the first section that names them by label and story (groups come
    // before the assignments); numbering reads the file itself.
    let assigns_rank = rules::rank("GROUPS");
    drive::<Rec<'_>, _, _>(&mut ctx, order, |ctx, s| {
        let rank = rules::rank(&s.name);
        if rank > stories_rank && !ctx.stories_built {
            build_stories(ctx);
        }
        if rank >= assigns_rank && !ctx.geo.numbered {
            objects::number(ctx, file);
        }
        RuleGroup {
            name: &s.name,
            line: s.line,
            entries: &s.records,
            free_text_count: s.free_text.len(),
            rule: rules::section(&s.name).map(|rule| (rule.id, rule.status, ())),
        }
    });
    if !ctx.stories_built {
        build_stories(&mut ctx);
    }
    if !ctx.geo.numbered {
        objects::number(&mut ctx, file);
    }
    report_bad_lines(&mut ctx.report, &file.bad_lines);
    sections::finish_shell_modifiers(&mut ctx);
    cases::remove_unsupported_static(&mut ctx);
    cracking::finish(&mut ctx, file);
    finish(&mut ctx);
    if crack_setup {
        super::crack_setup::apply(&mut ctx.model, &mut ctx.report, file, &ctx.units);
    }

    let mut model = ctx.model;
    model.version = Some(model.format_needed());
    model.title = ctx.titles.join(" / ");
    ctx.report.populate_warnings(&model, rules::warns);
    Ok((model, ctx.report))
}

impl<'a> RuleRecord<'a, Ctx> for Rec<'a> {
    type Entry = Record;
    type GroupRule = ();

    const GROUP_KIND: &'static str = "section";
    const ENTRY_PLURAL: &'static str = "records";

    fn report(ctx: &mut Ctx) -> &mut Report {
        &mut ctx.report
    }

    /// One record of a `Map` section, by its keyword rule.
    fn read(report: &mut Report, section: &'a str, _: (), r: &'a Record) -> Option<Self> {
        let Some(rule) = rules::keyword(section, &r.keyword) else {
            report.unknown(
                r.line,
                "keyword",
                section,
                &r.keyword,
                "",
                "",
                "record left out",
            );
            return None;
        };
        match rule.status {
            Status::Ignore(reason) => report.ignore(rule.id, reason, 1),
            Status::Drop(_) | Status::Later(_) => {
                let effect = rule.status.effect().unwrap_or_default();
                report.drop(rule.id, &r.keyword, &effect, None);
            }
            Status::Map => return Some(Rec::new(r, section, rule)),
        }
        None
    }

    fn handle(&mut self, ctx: &mut Ctx) {
        handle(ctx, self);
    }

    fn finish(self, report: &mut Report) {
        Rec::finish(self, report);
    }

    fn take_number(&mut self, key: &str, units: &Units, report: &mut Report) -> Option<f64> {
        Rec::take_number(self, key, units, report)
    }
}

/// The handlers, by rule id. A rule id with `Map` status and no arm here is an internal error.
fn handle(ctx: &mut Ctx, rec: &mut Rec) {
    match rec.rule.id {
        "program.program" => {
            rec.used(1);
            rec.take_text("VERSION");
        }
        "controls.units" => rec.used(3),
        "controls.title" => {
            rec.used(1);
            if let Some(t) = rec.pos_text(0).filter(|t| !t.trim().is_empty()) {
                ctx.titles.push(t.to_string());
            }
        }
        "controls.preference" => {
            // The merge tolerance: joints less than a tenth of it off an area edge are tied to it.
            if let Some(t) = rec
                .take_number("MERGETOL", &ctx.units, &mut ctx.report)
                .filter(|t| *t > 0.0 && t.is_finite())
            {
                ctx.model.merge_tolerance = Some(t);
            }
        }
        "story" => {
            rec.used(1);
            let name = rec.pos_text(0).unwrap_or("").to_string();
            let height = rec.take_number("HEIGHT", &ctx.units, &mut ctx.report);
            let elev = rec.take_number("ELEV", &ctx.units, &mut ctx.report);
            ctx.stories.push(RawStory { name, height, elev });
        }
        "grid-system" | "grid" => options::grid(ctx, rec),
        "diaphragm" | "pier-name" | "spandrel-name" => sections::names(ctx, rec),
        "material" => sections::material(ctx, rec),
        "frame-section" => sections::frame_section(ctx, rec),
        "concrete-section" => sections::concrete_section(ctx, rec),
        "shell-prop" | "deck-prop" => sections::shell_prop(ctx, rec),
        "point" | "line" | "area" => objects::connectivity(ctx, rec),
        "group" => objects::group(ctx, rec),
        "link-prop" => objects::link_property(ctx, rec),
        "link-prop.points" => objects::link_point(ctx, rec),
        "nonprismatic" => sections::nonprismatic(ctx, rec),
        "hinge-prop" => hinges::property(ctx, rec),
        "hinge-assign" => hinges::assign(ctx, rec),
        "hinge-overwrite" => hinges::overwrite(ctx, rec),
        "area-hinge-assign" => wall_fibers::area_hinge_assign(ctx, rec),
        "area-wall-reinf" => wall_fibers::area_wall_reinf(ctx, rec),
        "link" => objects::link(ctx, rec),
        "link-assign" => objects::link_assign(ctx, rec),
        "line-gauge-prop" => gauges::line_prop(ctx, rec),
        "area-gauge-prop" => gauges::area_prop(ctx, rec),
        "line-gauge" => gauges::line_object(ctx, rec),
        "area-gauge" => gauges::area_object(ctx, rec),
        "line-gauge-assign" => gauges::line_assign(ctx, rec),
        "area-gauge-assign" => gauges::area_assign(ctx, rec),
        "point-spring" => assigns::point_spring(ctx, rec),
        "area-spring" => assigns::area_spring(ctx, rec),
        "line-spring" => assigns::line_spring(ctx, rec),
        "point-assign" => assigns::point(ctx, rec),
        "line-assign" => assigns::line(ctx, rec),
        "area-assign" => assigns::area(ctx, rec),
        "area.user-mesh" => assigns::user_mesh(ctx, rec),
        "pattern" => loads::pattern(ctx, rec),
        "point-load" => loads::point(ctx, rec),
        "line-load" => loads::line(ctx, rec),
        "area-load" => loads::area(ctx, rec),
        "load-set" => loads::load_set(ctx, rec),
        "pattern.seismic" => loads::seismic(ctx, rec),
        "pattern.wind" => loads::wind(ctx, rec),
        "pattern.wind.exposure" => loads::wind_exposure(ctx, rec),
        "options.active-dof" | "options.mesh" | "options.p-delta" | "options.hinges" => {
            options::analysis(ctx, rec)
        }
        "mass-source" | "mass-source.load" => options::mass_source(ctx, rec),
        "analysis-model" => options::analysis_model(ctx, rec),
        "function" => cases::function(ctx, rec),
        "case" => cases::case(ctx, rec),
        "case.auto-construction" => staged::auto_construction(ctx, rec),
        "combo" => cases::combo(ctx, rec),
        id => ctx.report.internal.push(format!(
            "line {}: rule {id} has no handler",
            rec.record.line
        )),
    }
}

/// Stories are listed from the top; the last is the base with its elevation, the others with their heights.
fn build_stories(ctx: &mut Ctx) {
    ctx.stories_built = true;
    let Some(base) = ctx.stories.last() else {
        return;
    };
    let mut z = base.elev.unwrap_or_else(|| {
        ctx.report
            .note(format!("story {} has no elevation: 0 used", base.name));
        0.0
    });
    let mut stories = vec![Story {
        id: Id(base.name.clone()),
        z,
    }];
    for s in ctx.stories.iter().rev().skip(1) {
        z = match (s.height, s.elev) {
            (Some(h), _) => z + h,
            (None, Some(e)) => e,
            (None, None) => {
                ctx.report.note(format!(
                    "story {} has neither height nor elevation: height 0 used",
                    s.name
                ));
                z
            }
        };
        stories.push(Story {
            id: Id(s.name.clone()),
            z,
        });
    }
    ctx.story_index = stories
        .iter()
        .enumerate()
        .map(|(i, s)| (s.id.0.clone(), i))
        .collect();
    ctx.report.count("stories", stories.len());
    ctx.model.stories = stories;
}

/// After every record: what needs the whole file (combinations that name left-out cases, held definitions no
/// object used, materials left out, the options that act on the whole model), and the counts.
fn finish(ctx: &mut Ctx) {
    options::finish(ctx);
    cases::finish(ctx);
    loads::finish(ctx);
    // After the code patterns' own checks: what they leave out is known.
    loads::extra_loads(ctx);
    objects::finish_links(ctx);
    gauges::finish(ctx);
    hinges::finish(ctx);
    wall_fibers::finish(ctx);
    assigns::finish_material_overwrites(ctx);
    hinges::finish_fiber_frames(ctx);
    sections::finish_nonprismatic(ctx);
    crate::incomplete_orthotropic(
        &mut ctx.model,
        &mut ctx.report,
        "material.orthotropic.moduli",
    );
    // Frame sections left out with their frames, each by name (one report line counts the frames of every
    // section of its kind together).
    let sections: Vec<String> = ctx
        .held
        .definitions
        .iter()
        .filter(|((kind, _), h)| *kind == "frame section" && h.objects > 0)
        .map(|((_, name), h)| {
            let s = if h.objects == 1 { "" } else { "s" };
            format!("{name} ({} frame{s})", h.objects)
        })
        .collect();
    if !sections.is_empty() {
        ctx.report.note(format!(
            "frame sections left out with the frames on them: {}; the model may not run without those frames",
            sections.join(", ")
        ));
    }
    assigns::finish_user_meshes(ctx);
    // Frames and areas left out with their section, and their names.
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
        objects::groups_without(ctx, &gone);
        let (nf, na) = (ctx.model.frames.len(), ctx.model.areas.len());
        ctx.report.converted.insert("frames".into(), nf);
        ctx.report.converted.insert("areas".into(), na);
        ctx.report.converted.retain(|_, n| *n > 0);
    }
    let held_materials: HashSet<String> = ctx
        .held
        .definitions
        .keys()
        .filter(|(k, _)| *k == "material")
        .map(|(_, n)| n.clone())
        .collect();
    ctx.model
        .materials
        .retain(|m| !held_materials.contains(&m.id.0));
    assigns::check_user_meshes(ctx);
    staged::finish(ctx);
    staged::finish_time_effects(ctx);
    crate::core::on_cracked::finish(&mut ctx.model, &mut ctx.report);
    super::history::fast_refused(ctx);
    crate::core::cases::finish_large_cases(&mut ctx.model, &mut ctx.report);
    cases::finish_combos(ctx);
    crate::core::populate_limit_states(&mut ctx.model, &mut ctx.report);
    let unused: Vec<String> = ctx
        .held
        .definitions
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
        ("materials", m.materials.len()),
        ("frame sections", m.sections.len()),
        ("area sections", m.area_sections.len()),
        ("diaphragms", m.diaphragms.len()),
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
