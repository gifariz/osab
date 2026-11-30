//! The app's calls (the desktop app's commands and the web module): a text model in, the model and its report
//! out; a model out, the text and its report. Errors come back as data, with the kinds "not_text_model" (the
//! file is no text model this crate reads), "import" (another program's text, units it cannot read), "export"
//! (a story the model lacks, an unknown format) and "json" (the model could not be read).

use osab_solver::api::ErrorReport;
use osab_solver::Model;
use serde::{Deserialize, Serialize};

use osab_mesh::api::reply;

use crate::{ExportError, ExportOptions, Format, ImportError, ImportOptions, Report};

/// An imported model with its report.
#[derive(Debug, Serialize)]
pub struct ImportReply {
    pub model: Model,
    pub report: Report,
}

/// What to export: the model as the app saves it (its labels with it), the format ("etabs" or "safe") and, for
/// the slab format, the stories to write (none: all).
#[derive(Debug, Deserialize)]
pub struct ExportRequest {
    pub model: serde_json::Value,
    pub format: String,
    #[serde(default)]
    pub stories: Vec<String>,
}

/// An exported text with its report.
#[derive(Debug, Serialize)]
pub struct ExportReply {
    pub text: String,
    pub report: Report,
}

/// Reads a text model's bytes (any encoding the reader knows).
pub fn import_text_model(bytes: &[u8]) -> Result<ImportReply, ErrorReport> {
    match crate::import_bytes(bytes, &ImportOptions::default()) {
        Ok(i) => Ok(ImportReply {
            model: i.model,
            report: i.report,
        }),
        Err(ImportError::NotATextModel) => Err(ErrorReport::new(
            "not_text_model",
            ImportError::NotATextModel.to_string(),
        )),
        Err(e) => Err(ErrorReport::new("import", e.to_string())),
    }
}

/// Writes a model as a text model.
pub fn export_text_model(request: ExportRequest) -> Result<ExportReply, ErrorReport> {
    let format = Format::named(&request.format).ok_or_else(|| {
        ErrorReport::new("export", format!("unknown format {:?}", request.format))
    })?;
    // The objects' labels are kept in the model's file; the analysis model does not hold them.
    let labels = crate::etabs::labels::Given::from_json(&request.model.to_string()).ok();
    let model: Model = serde_json::from_value(request.model)
        .map_err(|e| ErrorReport::new("json", e.to_string()))?;
    let opts = ExportOptions {
        stories: request.stories,
        labels,
        ..Default::default()
    };
    match crate::export(&model, format, &opts) {
        Ok(e) => Ok(ExportReply {
            text: e.text,
            report: e.report,
        }),
        Err(ExportError::Strict(e)) => Ok(ExportReply {
            text: e.text,
            report: e.report,
        }),
        Err(e) => Err(ErrorReport::new("export", e.to_string())),
    }
}

/// The web module's calls: "import" (the input is the text model's bytes) and "export" (an [`ExportRequest`] as
/// JSON). `None` for any other command. The reply is `{"ok": ...}` or `{"error": report}`.
pub fn call(command: &str, input: &[u8]) -> Option<String> {
    match command {
        "import" => Some(reply(import_text_model(input))),
        "export" => Some(reply(
            serde_json::from_slice::<ExportRequest>(input)
                .map_err(|e| ErrorReport::new("json", e.to_string()))
                .and_then(export_text_model),
        )),
        _ => None,
    }
}
