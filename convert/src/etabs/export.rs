//! OSAB model -> ETABS text.
//!
//! First [`prepared`] makes the model this exporter writes: frames and links in the end order, stories when
//! the model has none, loads held by cases moved into patterns, local-direction loads as global components, and
//! everything the format or the rules cannot write yet taken out and reported as **not written** (with the task
//! that will write it). The writers then write that model completely, so importing the text gives it back
//! (`convert/tests/export.rs` checks this, object by object, by position). Objects are written once per label
//! (`labels::for_export`): a plan point per joint label, one connectivity record per line or area label, each
//! object's assignments and loads on its story.
//!
//! Every file has a `$ LOG` section and a `$ GRIDS` section with a grid system (without them the
//! file opens as the format's default template), writes global Z loads as `GRAV` with the value negated (there
//! is no `"Z"` direction word), and marks its mass source `ISDEFAULT "Yes"` (SOURCES, *Converter: ETABS text
//! models*).

mod defs;
mod objects;
mod prepare;
mod time;
mod writes;

use osab_solver::{Id, Model};

pub use prepare::prepared;

use super::labels::{self, Labels};
use crate::report::Report;
use crate::text::format_number;
use crate::text::keyword::{self, KeywordFile, Record, Section, Token};
use crate::ExportOptions;

/// The version written in `PROGRAM INFORMATION` (the one the fixtures are checked with).
pub const VERSION: &str = "23.3.1";

/// The model's top-level parts this exporter writes (the rest is reported as not written).
pub const WRITTEN: &[&str] = &[
    "version",
    "cracking",
    "title",
    "dimension",
    "units",
    "materials",
    "sections",
    "nodes",
    "frames",
    "supports",
    "load_patterns",
    "load_cases",
    "load_combinations",
    "area_sections",
    "areas",
    "mesh",
    "masses",
    "mass_source",
    "mass_sources",
    "diaphragms",
    "stories",
    "pier_labels",
    "spandrel_labels",
    "links",
    "link_properties",
    "hinge_properties",
    "hinge_rules",
    "limit_states",
    "groups",
    "shell_load_sets",
    "springs",
    "line_spring_props",
    "area_spring_props",
    "modal",
    "modal_cases",
    "p_delta",
    "spectrum_functions",
    "spectrum_cases",
    "time_functions",
    "history_cases",
    "buckling_cases",
    "merge_tolerance",
    "gui",
];

fn text(s: &str) -> Token {
    Token::Text(s.to_string())
}

fn word(s: &str) -> Token {
    Token::Word(s.to_string())
}

fn number(v: f64) -> Token {
    Token::Number(format_number(v))
}

/// A name or title as quoted text: the format has no way to write a double quote or a line break inside one,
/// so they become a single quote and a space, with a note.
fn clean(s: &str, report: &mut Report) -> Token {
    if s.contains(['"', '\n', '\r']) {
        let c = s.replace('"', "'").replace(['\n', '\r'], " ");
        report.note(format!(
            "\"{s}\" written as \"{c}\" (no quotes or line breaks inside quoted text)"
        ));
        return Token::Text(c);
    }
    text(s)
}

/// The writers' state: the prepared model, its labels and story levels, the report and the file.
struct Out<'a> {
    m: &'a Model,
    labels: Labels,
    /// Story names and levels, base first.
    levels: Vec<(Id, f64)>,
    report: Report,
    file: KeywordFile,
    /// Set by [`objects::connectivity`] for the writers after it.
    placed: Option<objects::Placed>,
}

impl Out<'_> {
    fn section(&mut self, name: &str) -> &mut Section {
        self.file.sections.push(Section::new(name));
        self.file.sections.last_mut().expect("a section")
    }

    fn record(&mut self, keyword: &str, tokens: Vec<Token>) {
        self.file
            .sections
            .last_mut()
            .expect("a section")
            .records
            .push(Record::new(keyword, tokens));
    }

    fn quoted(&mut self, s: &str) -> Token {
        clean(s, &mut self.report)
    }

    /// The name of a story by index.
    fn story(&self, k: usize) -> &str {
        self.levels.get(k).map_or("", |l| l.0 .0.as_str())
    }
}

pub fn export(model: &Model, opts: &ExportOptions) -> (String, Report) {
    let (m, given, mut report) = prepared(model, opts);
    report.source.format = "etabs-text".into();
    report.source.program = "ETABS".into();
    report.source.version = VERSION.into();
    report.source.encoding = "UTF-8".into();
    if !opts.stories.is_empty() {
        report.note("ETABS text export ignores story selection and writes all stories.");
    }
    let (labels, notes) = labels::for_export(&m, &given);
    // Objects written with another label: up to three as notes, more counted in one (the list in the saved
    // report).
    let (relabelled, other): (Vec<String>, Vec<String>) =
        notes.into_iter().partition(|n| n.contains(" written as "));
    for n in other {
        report.note(n);
    }
    if relabelled.len() > 3 {
        report.note(format!(
            "{} objects written with another label than their own: their joints come in another order than the \
             other objects of their label (the list is in the saved report)",
            relabelled.len()
        ));
        report.relabelled = relabelled;
    } else {
        for n in relabelled {
            report.note(n);
        }
    }
    let levels = labels::story_levels(&m);
    let mut out = Out {
        m: &m,
        labels,
        levels,
        report,
        file: KeywordFile::default(),
        placed: None,
    };
    defs::program(&mut out);
    defs::stories(&mut out);
    defs::grids(&mut out);
    defs::diaphragms(&mut out);
    defs::materials(&mut out);
    defs::rebar(&mut out);
    defs::frame_sections(&mut out);
    defs::nonprismatic_sections(&mut out);
    defs::concrete_sections(&mut out);
    defs::shell_props(&mut out);
    defs::link_props(&mut out);
    defs::hinge_props(&mut out);
    defs::springs(&mut out);
    defs::pier_spandrel(&mut out);
    objects::connectivity(&mut out);
    objects::groups(&mut out);
    objects::assigns(&mut out);
    writes::loads(&mut out);
    writes::options(&mut out);
    writes::cases(&mut out);
    writes::slab_preference(&mut out);
    writes::log(&mut out);
    out.section("END OF MODEL FILE");
    let Out { file, report, .. } = out;
    (keyword::write(&file), report)
}
