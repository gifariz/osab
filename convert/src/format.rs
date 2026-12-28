//! The text formats the converter reads and writes, behind one trait.
//!
//! Each format implements `TextFormat`; `FORMATS` lists them, and the public `Format` enum
//! (`lib.rs`) reaches every format through that list. docs/EXTENDING.md, section 4, lists the other
//! places a new format touches.

use osab_solver::Model;

use crate::{
    etabs, opensees, safe, text, ExportError, ExportOptions, Format, ImportError, ImportOptions,
    Report,
};

/// One text format: how to recognize, read and write it.
///
/// The trait is private to the crate, so it can change with the converter. Every token read is
/// accounted for in the `Report`: unknown items listed as unknown with their line, known but
/// unsupported ones as not converted, and on export every field not written with its reason.
pub(crate) trait TextFormat {
    /// Its variant of the public `Format` enum.
    fn kind(&self) -> Format;
    /// The names the command line accepts after `--to` (matched without regard to case).
    fn names(&self) -> &'static [&'static str];
    /// The extension an export gets.
    fn extension(&self) -> &'static str;
    /// Whether `line` decides that a file is in this format. The caller strips the line's leading
    /// whitespace first.
    fn recognizes_line(&self, line: &str) -> bool;
    /// Text to a model, and the report of what was read.
    fn import(&self, text: &str, opts: &ImportOptions) -> Result<(Model, Report), ImportError>;
    /// A model to text, and the report of what was written.
    fn export(&self, model: &Model, opts: &ExportOptions) -> Result<(String, Report), ExportError>;
}

/// Every format, in detection order: each line of a file is tried against the formats in this
/// order, and the first format that recognizes a line wins. A format whose deciding line is more
/// specific goes earlier.
pub(crate) const FORMATS: &[&dyn TextFormat] = &[&Safe, &Etabs, &OpenSees];

/// The SAFE text model (.f2k): tables, each starting with a `TABLE:` line.
struct Safe;

impl TextFormat for Safe {
    fn kind(&self) -> Format {
        Format::Safe
    }

    fn names(&self) -> &'static [&'static str] {
        &["safe", "f2k"]
    }

    fn extension(&self) -> &'static str {
        "f2k"
    }

    fn recognizes_line(&self, line: &str) -> bool {
        line.starts_with("TABLE:")
    }

    fn import(&self, text: &str, _opts: &ImportOptions) -> Result<(Model, Report), ImportError> {
        safe::import::import(&text::table::parse(text))
    }

    fn export(&self, model: &Model, opts: &ExportOptions) -> Result<(String, Report), ExportError> {
        // Every story the options name must be one of the model's.
        if let Some(id) = opts
            .stories
            .iter()
            .find(|id| !model.stories.iter().any(|story| &story.id.0 == *id))
        {
            return Err(ExportError::Story(id.clone()));
        }
        Ok(safe::export::export(model, opts))
    }
}

/// The ETABS text model (.e2k): keyword lines, with `$` section headings.
struct Etabs;

impl TextFormat for Etabs {
    fn kind(&self) -> Format {
        Format::Etabs
    }

    fn names(&self) -> &'static [&'static str] {
        &["etabs", "e2k"]
    }

    fn extension(&self) -> &'static str {
        "e2k"
    }

    fn recognizes_line(&self, line: &str) -> bool {
        // `$ File` followed by more text is the file's header line, not a section, so it does not
        // decide (the keyword reader reads it the same way); `$ File` alone is a section.
        line.strip_prefix('$')
            .is_some_and(|rest| !rest.trim().starts_with("File "))
    }

    fn import(&self, text: &str, opts: &ImportOptions) -> Result<(Model, Report), ImportError> {
        etabs::import::import_full(
            &text::keyword::parse(text),
            opts.crack_setup,
            opts.extra.as_ref(),
        )
    }

    fn export(&self, model: &Model, opts: &ExportOptions) -> Result<(String, Report), ExportError> {
        Ok(etabs::export::export(model, opts))
    }
}

/// An OpenSeesPy script (.py): written only.
struct OpenSees;

impl TextFormat for OpenSees {
    fn kind(&self) -> Format {
        Format::OpenSees
    }

    fn names(&self) -> &'static [&'static str] {
        &["opensees", "py"]
    }

    fn extension(&self) -> &'static str {
        "py"
    }

    fn recognizes_line(&self, line: &str) -> bool {
        line.starts_with("# OSAB -> OpenSees") || line.starts_with("import openseespy.opensees")
    }

    fn import(&self, _text: &str, _opts: &ImportOptions) -> Result<(Model, Report), ImportError> {
        Err(ImportError::WriteOnly)
    }

    fn export(&self, model: &Model, opts: &ExportOptions) -> Result<(String, Report), ExportError> {
        opensees::export(model, opts)
    }
}
