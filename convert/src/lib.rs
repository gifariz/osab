//! OSAB's converter: ETABS text models (`.e2k`, `.$et`) and SAFE text models (`.f2k`, `.$sf`) to and from
//! the OSAB model. Text in, model and report out (and back): the library reads no files, so the command
//! line, the desktop app and the web demo share it.
//!
//! Nothing is left out silently: whatever the rules do not know is listed
//! in the [`Report`] as unknown, whatever OSAB cannot hold as not converted (or, on export, not written).

pub mod api;
mod core;
pub mod etabs;
mod format;
pub mod opensees;
pub mod safe;

use std::fmt;

use osab_solver::Model;

use crate::core::notes;
pub use crate::core::{report, rules, text, units};
pub use etabs::extra;
use format::{TextFormat, FORMATS};
pub use report::Report;

/// A text model format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// ETABS text: a keyword file.
    Etabs,
    /// SAFE text: a table file.
    Safe,
    /// OpenSeesPy script: written only.
    OpenSees,
}

impl Format {
    /// From a command-line name: `etabs` or `safe`.
    pub fn named(name: &str) -> Option<Format> {
        FORMATS
            .iter()
            .find(|format| {
                format
                    .names()
                    .iter()
                    .any(|alias| alias.eq_ignore_ascii_case(name))
            })
            .map(|format| format.kind())
    }

    /// The extension of exported files.
    pub fn extension(self) -> &'static str {
        self.implementation().extension()
    }

    fn implementation(self) -> &'static dyn TextFormat {
        FORMATS
            .iter()
            .copied()
            .find(|format| format.kind() == self)
            .expect("every Format has a text format implementation")
    }
}

/// The layout of a text, from its first section or table line (the file name plays no part).
pub fn detect(text: &str) -> Option<Format> {
    detect_format(text).map(|format| format.kind())
}

fn detect_format(text: &str) -> Option<&'static dyn TextFormat> {
    // The first decisive line wins, even if a later line matches an earlier format.
    for line in text.lines() {
        let line = line.trim_start();
        if let Some(format) = FORMATS.iter().copied().find(|f| f.recognizes_line(line)) {
            return Some(format);
        }
    }
    None
}

#[derive(Debug, Clone, Default)]
pub struct ImportOptions {
    /// Unknowns and not-converted items stop the import ([`ImportError::Strict`]).
    pub strict: bool,
    /// ETABS text: the cracked cases set up as floors analysed on their own in the slab program
    /// ([`etabs`]'s cracked set-up: every change is a note of the report). Off: the model is what the text says.
    pub crack_setup: bool,
    /// ETABS text: the extra file read from the model through the program's API ([`extra`]): generated
    /// lateral loads, code spectra and section properties the text does not hold.
    pub extra: Option<extra::Extra>,
}

#[derive(Debug, Clone)]
pub struct Imported {
    pub model: Model,
    pub report: Report,
}

#[derive(Debug)]
pub enum ImportError {
    /// Neither a keyword file nor a table file of a known program.
    NotATextModel,
    /// A text model of another program.
    Program(String),
    /// Units the converter does not know: no number could be converted right.
    Units(String),
    /// A multi-tower text whose towers' stories cannot be read as one set of stories (OSAB has no towers).
    Towers(String),
    /// A format that can be exported but not imported.
    WriteOnly,
    /// `strict` and something unknown or not converted; the result is kept for the report.
    Strict(Box<Imported>),
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImportError::NotATextModel => write!(f, "not an ETABS or SAFE text model"),
            ImportError::Program(p) => write!(f, "a text model of another program ({p})"),
            ImportError::Units(u) => write!(f, "units: {u}"),
            ImportError::Towers(t) => write!(f, "towers: {t}"),
            ImportError::WriteOnly => write!(f, "this format is written, not read"),
            ImportError::Strict(i) => write!(
                f,
                "strict: {} unknown and {} not converted",
                i.report.unknown.len(),
                i.report.not_converted.len()
            ),
        }
    }
}

impl std::error::Error for ImportError {}

/// Imports a text model.
pub fn import(text: &str, opts: &ImportOptions) -> Result<Imported, ImportError> {
    import_decoded(text, text::Encoding::Utf8, opts)
}

/// Imports a text model from its bytes (UTF-8, else Windows-1252; the report says which).
pub fn import_bytes(bytes: &[u8], opts: &ImportOptions) -> Result<Imported, ImportError> {
    let (text, encoding) = text::decode(bytes);
    import_decoded(&text, encoding, opts)
}

fn import_decoded(
    text: &str,
    encoding: text::Encoding,
    opts: &ImportOptions,
) -> Result<Imported, ImportError> {
    let format = detect_format(text).ok_or(ImportError::NotATextModel)?;
    let (model, mut report) = format.import(text, opts)?;
    report.source.encoding = encoding.name().into();
    if opts.crack_setup && report.source.format == "safe-text" {
        report.note(
            "--crack-setup: for ETABS text models (a SAFE text model's cracked cases are read as they are): nothing set",
        );
    }
    if opts.extra.is_some() && report.source.format == "safe-text" {
        report.note("--extra: for ETABS text models (a SAFE text model takes none): not used");
    }
    notes::misaligned_null_lines(&model, &mut report);
    if report.source.format == "safe-text" {
        notes::safe_walls(&model, &mut report);
    }
    let imported = Imported { model, report };
    if opts.strict
        && (!imported.report.unknown.is_empty() || !imported.report.not_converted.is_empty())
    {
        return Err(ImportError::Strict(Box::new(imported)));
    }
    Ok(imported)
}

#[derive(Debug, Clone, Default)]
pub struct ExportOptions {
    /// Stories to include in SAFE text. An empty list writes all stories. ETABS text exports report a
    /// nonempty selection as ignored.
    pub stories: Vec<String>,
    /// Anything not written stops the export ([`ExportError::Strict`]).
    pub strict: bool,
    /// ETABS: the objects' labels, read from the same model file ([`etabs::labels::Given::from_json`]); none:
    /// worked out by the label rule.
    pub labels: Option<etabs::labels::Given>,
}

#[derive(Debug, Clone)]
pub struct Exported {
    pub text: String,
    pub report: Report,
}

#[derive(Debug)]
pub enum ExportError {
    /// A story selected for SAFE text export does not exist.
    Story(String),
    /// Meshing the model into its analysis model failed.
    Mesh(String),
    /// `strict` and something not written; the result is kept for the report.
    Strict(Box<Exported>),
}

impl fmt::Display for ExportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ExportError::Story(s) => write!(f, "the model has no story {s}"),
            ExportError::Mesh(m) => write!(f, "mesh: {m}"),
            ExportError::Strict(e) => write!(
                f,
                "strict: {} kinds of data not written",
                e.report.not_written.len()
            ),
        }
    }
}

impl std::error::Error for ExportError {}

/// Exports a model as a text model.
pub fn export(
    model: &Model,
    format: Format,
    opts: &ExportOptions,
) -> Result<Exported, ExportError> {
    let (text, report) = format.implementation().export(model, opts)?;
    let exported = Exported { text, report };
    if opts.strict && !exported.report.not_written.is_empty() {
        return Err(ExportError::Strict(Box::new(exported)));
    }
    Ok(exported)
}

/// A model with nothing in it.
pub(crate) fn empty_model() -> Model {
    serde_json::from_str(r#"{"materials": [], "sections": [], "nodes": []}"#)
        .expect("the empty model reads")
}

/// An orthotropic material's `E`, `G` and `nu` are its e1, g12 and u12 (the model's rule).
pub(crate) fn orthotropic_main_values(m: &mut osab_solver::model::Material) {
    if let Some(o) = m.orthotropic {
        m.e = o.e[0];
        m.g = Some(o.g[0]);
        m.nu = Some(o.nu[0]);
    }
}

/// Orthotropic materials OSAB cannot take (a modulus 0 or left out, no stable compliance, or a deck's
/// material): each is taken as isotropic with its e1, u12 and g12, and reported under `rule`.
pub(crate) fn incomplete_orthotropic(model: &mut Model, report: &mut Report, rule: &str) {
    let decks: std::collections::HashSet<String> = model
        .area_sections
        .iter()
        .filter_map(|s| {
            s.deck
                .as_ref()
                .map(|d| [s.material.0.clone(), d.steel.0.clone()])
        })
        .flatten()
        .collect();
    for m in &mut model.materials {
        let Some(o) = m.orthotropic else {
            continue;
        };
        let problem = match o.problem() {
            Some(p) => p,
            None if decks.contains(&m.id.0) => "a deck's material",
            None => continue,
        };
        m.orthotropic = None;
        if m.g.is_some_and(|g| g <= 0.0) {
            m.g = None;
        }
        report.drop(
            rule,
            &format!("orthotropic material {} ({problem})", m.id.0),
            "taken as isotropic with E1, U12 and G12",
            Some(&m.id.0),
        );
    }
}

/// Every frame with a section given its output stations: its own, else OSAB's default
/// (`Model::default_output_stations`), so an export writes them out (a text model without
/// them means 3 stations, whatever the frame).
pub(crate) fn fill_output_stations(m: &mut osab_solver::Model) {
    let joint: std::collections::HashMap<&osab_solver::Id, &osab_solver::model::Node> =
        m.nodes.iter().map(|n| (&n.id, n)).collect();
    let filled: Vec<Option<osab_solver::model::OutputStations>> = m
        .frames
        .iter()
        .map(|f| {
            f.output_stations.or_else(|| {
                let (a, b) = (joint.get(&f.nodes[0])?, joint.get(&f.nodes[1])?);
                (!f.section.0.is_empty()).then(|| m.default_output_stations(a, b))
            })
        })
        .collect();
    for (f, s) in m.frames.iter_mut().zip(filled) {
        f.output_stations = s;
    }
}

/// Output stations the model takes: a spacing above 0, a number of 1 or more.
pub(crate) fn stations_ok(s: osab_solver::model::OutputStations) -> bool {
    match s {
        osab_solver::model::OutputStations::MaxSpacing(d) => d.is_finite() && d > 0.0,
        osab_solver::model::OutputStations::MinNumber(n) => n >= 1,
    }
}

/// The concrete beams (by the angle limits) whose section's torsion modifier is 1: those the slab program
/// analyses with its own beam torsion factor of 0.1 (`Model::stiffness_modifiers` with `beam_torsion_factor`).
/// A cardinal point's mirror image about local 2: the box's left and right columns swapped (1 and 3, 4 and 6,
/// 7 and 9); the middle column, the centroid and the shear centre stay.
pub(crate) fn mirror_point(p: u8) -> u8 {
    match p {
        1 | 4 | 7 => p + 2,
        3 | 6 | 9 => p - 2,
        _ => p,
    }
}

pub(crate) fn beams_at_full_torsion(m: &Model) -> usize {
    m.frames
        .iter()
        .filter(|f| {
            m.section(&f.section).is_some_and(|s| s.modifiers.J == 1.0)
                && m.material(&f.material)
                    .is_some_and(|x| x.kind == Some(osab_solver::model::MaterialType::Concrete))
                && m.is_beam(f)
        })
        .count()
}
