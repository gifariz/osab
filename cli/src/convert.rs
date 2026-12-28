use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crate::USAGE;

/// Prints the usage and gives the exit code of a usage error.
fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    ExitCode::FAILURE
}

/// `osab import <text model> [-o model.osab] [--report r.json] [--names n.json] [--strict] [--extra x.json]
/// [--force]`. Without `-o` the model goes next to the text (`<name>.osab`); an existing file there is kept
/// unless `--force`.
pub(super) fn convert_import(args: &[String]) -> ExitCode {
    use osab_convert::{import_bytes, ImportError, ImportOptions};
    let (mut input, mut output, mut report_file, mut names_file) = (None, None, None, None);
    let mut opts = ImportOptions::default();
    let mut extra_file: Option<PathBuf> = None;
    let mut force = false;
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" | "--report" | "--names" | "--extra" => {
                let Some(v) = it.next().map(PathBuf::from) else {
                    return usage();
                };
                match a.as_str() {
                    "-o" => output = Some(v),
                    "--report" => report_file = Some(v),
                    "--extra" => extra_file = Some(v),
                    _ => names_file = Some(v),
                }
            }
            "--strict" => opts.strict = true,
            "--crack-setup" => opts.crack_setup = true,
            "--force" => force = true,
            _ if input.is_none() && !a.starts_with('-') => input = Some(PathBuf::from(a)),
            _ => return usage(),
        }
    }
    let Some(input) = input else {
        return usage();
    };
    if let Some(f) = &extra_file {
        let read = std::fs::read_to_string(f)
            .map_err(|e| e.to_string())
            .and_then(|t| osab_convert::extra::Extra::from_json(&t));
        match read {
            Ok(x) => opts.extra = Some(x),
            Err(e) => {
                eprintln!("{}: {e}", f.display());
                return ExitCode::from(2);
            }
        }
    }
    let named = output.is_some();
    let output = output.unwrap_or_else(|| input.with_extension("osab"));
    if !named && !force && output.exists() {
        eprintln!(
            "{} exists: give -o <file>, or --force to write over it",
            output.display()
        );
        return ExitCode::FAILURE;
    }
    let bytes = match std::fs::read(&input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{}: {e}", input.display());
            return ExitCode::FAILURE;
        }
    };
    let imported = match import_bytes(&bytes, &opts) {
        Ok(i) => i,
        Err(ImportError::Strict(i)) => {
            print!("{}", i.report.text());
            eprintln!("--strict: no model written");
            if let Some(f) = &report_file {
                if let Err(e) = write_json(f, &i.report) {
                    eprintln!("{e}");
                }
            }
            return ExitCode::from(if i.report.unknown.is_empty() { 3 } else { 2 });
        }
        Err(e) => {
            eprintln!("{}: {e}", input.display());
            return ExitCode::from(2);
        }
    };
    print!("{}", imported.report.text());
    // The command line's own remedy for sections the text does not give properties of (the app has no extra file).
    if opts.extra.is_none()
        && imported
            .report
            .not_converted
            .iter()
            .any(|d| d.rule == "frame-section.sd" || d.rule == "frame-section.cold-formed")
    {
        println!(
            "Hint: an extra file (--extra, written by checks/convert_extra.py from the model the text came from) gives \
             those sections' properties."
        );
    }
    let written = write_json(&output, &imported.model)
        .and_then(|_| {
            report_file
                .as_ref()
                .map_or(Ok(()), |f| write_json(f, &imported.report))
        })
        .and_then(|_| {
            names_file
                .as_ref()
                .map_or(Ok(()), |f| write_json(f, &imported.report.names))
        });
    match written {
        Ok(()) => {
            println!("Written: {}", output.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

/// `osab export <model.osab> --to e2k|f2k|opensees [-o out] [--stories S1,S2] [--strict]`.
pub(super) fn convert_export(args: &[String]) -> ExitCode {
    use osab_convert::{export, ExportError, ExportOptions, Format};
    let (mut input, mut output, mut format) = (None, None, None);
    let mut opts = ExportOptions::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" | "--to" | "--stories" => {
                let Some(v) = it.next() else {
                    return usage();
                };
                match a.as_str() {
                    "-o" => output = Some(PathBuf::from(v)),
                    "--to" => match Format::named(v) {
                        Some(f) => format = Some(f),
                        None => return usage(),
                    },
                    _ => {
                        opts.stories = v
                            .split(',')
                            .map(|x| x.trim().to_string())
                            .filter(|x| !x.is_empty())
                            .collect()
                    }
                }
            }
            "--strict" => opts.strict = true,
            _ if input.is_none() && !a.starts_with('-') => input = Some(PathBuf::from(a)),
            _ => return usage(),
        }
    }
    let (Some(input), Some(format)) = (input, format) else {
        return usage();
    };
    let model = match std::fs::read_to_string(&input)
        .map_err(|e| e.to_string())
        .and_then(|t| {
            // The objects' labels are kept in the same file; the analysis model does not hold them.
            opts.labels = osab_convert::etabs::labels::Given::from_json(&t).ok();
            // Read as `solve` and `mesh` read it (record files beside it read in): not checked as an analysis
            // model, since openings, areas of more corners and sections given by their shape are the mesh
            // step's to work out.
            osab_engine::records::read_model(&input).map(|(m, _)| m)
        }) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{}: {e}", input.display());
            return ExitCode::FAILURE;
        }
    };
    let exported = match export(&model, format, &opts) {
        Ok(e) => e,
        Err(ExportError::Strict(e)) => {
            print!("{}", e.report.text());
            eprintln!("--strict: no file written");
            return ExitCode::from(3);
        }
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::from(2);
        }
    };
    print!("{}", exported.report.text());
    let output = output.unwrap_or_else(|| input.with_extension(format.extension()));
    match std::fs::write(&output, exported.text) {
        Ok(()) => {
            println!("Written: {}", output.display());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{}: {e}", output.display());
            ExitCode::FAILURE
        }
    }
}

/// Writes a value as indented JSON.
fn write_json<T: serde::Serialize>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string_pretty(value).map_err(|e| e.to_string())?;
    std::fs::write(path, text).map_err(|e| format!("{}: {e}", path.display()))
}
