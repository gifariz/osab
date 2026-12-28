//! `osab`, the command line: runs a model without the app, and serves the checks and benchmarks.
//!
//! Each command has its own module here and calls the crates below it:
//!
//! ```text
//! osab solve     solve.rs    osab_engine::run_each_with: the mesh step (osab_mesh), then the solver
//!                            (osab_solver); results per object, case by case
//! osab results   results.rs  osab_engine::store: the results folder, kinds worked out when asked
//! osab mesh      mesh.rs     osab_mesh::mesh: the mesh step only
//! osab bench     bench.rs    osab_engine::run_with and osab_solver::bench: every benchmark against its
//!                            reference results
//! osab api       api.rs      osab_engine::commands::call: the app's JSON commands
//! osab import    convert.rs  osab_convert: a text model into an OSAB model
//! osab export    convert.rs  osab_convert: an OSAB model as a text model
//! ```
//!
//! The commands and their options:
//!
//! ```text
//! osab solve <model.osab> [-o results.json] [--only parts] [--timing] [--log [file.log]] [--threads N]
//!            [--memory GB] [--force] [--order md|nd|auto] [--side-by-side N] [--histories-at-once N]
//!     Meshes and solves a model, prints a summary and writes the results (compact JSON) case by case.
//!     The cases are put into the file behind its head once the run ends, a copy of them all; a results
//!     folder (below) needs no such copy, which is quicker for a large model.
//!     --only: the parts of each case to write, comma-separated, of displacements, reactions, frames,
//!       links, shells, stories, piers (pier and spandrel forces); frames, shells, stories and piers
//!       not named are not worked out at all.
//!     --timing: the time of each phase.
//!     --log: writes the run log as the run goes: the header, each phase
//!       and case as it ends, the notes, the conditioning section; while a case runs, a line per substep of a
//!       nonlinear direct history and per step of a nonlinear static case (with why a substep failed), each
//!       on disk as it is written. Into the file given (a name ending in .log), else beside the model, under
//!       its name with the extension .log. No result changes.
//!     --threads: threads for the solver, 0 = one per core (the default).
//!     --memory: the free memory to plan with, in GB, instead of what the system reports.
//!     --force: go on even when the analysis will not fit in that memory.
//!     --order: the equation order (md: minimum degree; nd: nested dissection; auto, the default: both,
//!       the one with less work).
//!     --side-by-side: cracked cases solved at once, 0 = as many as the memory allows (the default),
//!       1 = one at a time.
//!     --restart-every MIN: interval between history restart points in a results folder.
//!     --resume: use matching history points. Ctrl-C requests a stop.
//!     --histories-at-once: independent direct histories, 0 = as memory allows (default),
//!       1 = one at a time, N = at most N.
//! osab solve <model.osab> -o <name>.results [--only parts] ...
//!     The same, into a results folder (format 8): primary results (and the kinds --only names) at the
//!     run, the rest worked out when asked (`osab results`).
//!     --add: the folder of an earlier run of the same structure is added to: only the cases whose
//!       fingerprint changed run again, with what they need; the others keep their results (an edit
//!       outside the cases: a full run).
//! osab results <name>.results list
//!     The cases and the kinds stored.
//! osab results <name>.results get --case ID [--step max|min|N] --kind K [-o file]
//!     A kind of a case as JSON (primary, frames, shells, stories, piers): stored, or worked out and
//!     stored.
//! osab results <name>.results history --case ID [-o file.csv]   (a case with steps: steps and histories)
//! osab results <name>.results make --kind K [--cases all|A,B]
//!     Works out and stores a kind, no output (all, the default: every case).
//! osab results <name>.results acceptance [-o file.json]
//!     Works out (or reads) acceptance ratios for named checks and components with limits.
//! osab results <name>.results delete-derived
//!     Deletes the stored kinds except primary.
//! osab mesh <model.osab> [-o analysis.json] [--timing] [--estimate [--threads N] [--memory GB]
//!           [--order md|nd|auto] [--histories-at-once N]]
//!     The mesh step only: prints a summary and writes the analysis model (joints, elements, frame
//!     pieces). --estimate: the memory the analysis will need and how it will be run, without running it.
//! osab bench [benchmarks-dir] [--threads N] [--order md|nd|auto]
//!     Compares all benchmarks with their reference results.
//! osab api <command>
//!     A JSON model on stdin -> {"ok": ...} or {"error": ...} on stdout, the same replies as the app's
//!     solver. The commands are `osab_engine::commands::COMMANDS` (analyze, mesh, orient, spectrum,
//!     section, section_list, stiff_zones, estimate).
//! osab import <model.e2k|.$et|.f2k|.$sf> [-o model.osab] [--report r.json] [--names n.json] [--strict]
//!             [--crack-setup] [--extra x.json] [--force]
//!     A text model (.e2k, .$et, .f2k or .$sf) into an OSAB model, and prints the report (unknown and
//!     not converted first). --extra reads the JSON saved by checks/convert_extra.py from the source
//!     model (generated lateral loads, code spectra, section properties). --force allows overwriting
//!     the default output file (<name>.osab beside the text model).
//!     The import exits with 0 on success. It returns 2 if the text model is not recognised, its units
//!     are unknown, or --strict finds unknowns, and 3 if --strict finds items not converted.
//! osab export <model.osab> --to e2k|f2k|opensees [-o out] [--stories S1,S2] [--strict]
//!     An OSAB model as a text model; prints what was not written (exit 3 with --strict when anything
//!     was not).
//! ```

mod api;
mod bench;
mod convert;
mod interrupt;
mod mesh;
mod results;
mod solve;

use std::process::ExitCode;

use osab_solver::{RunOptions, Setting};

fn histories(value: Option<&String>) -> Result<usize, String> {
    value.and_then(|v| v.parse().ok()).ok_or_else(|| {
        "--histories-at-once needs a number of cases (0: as the memory allows)".into()
    })
}

/// Printed (on stderr) when the command line cannot be read.
const USAGE: &str = "usage:\n  osab solve <model.osab> [-o results.json | -o name.results [--add]] [--only parts] [--timing] [--log [file.log]] [--threads N] [--memory GB] [--force] [--order md|nd|auto] [--side-by-side N] [--histories-at-once N] [--restart-every MIN] [--resume]\n    (Ctrl-C requests a stop at a converged substep)\n    (a results folder, -o name.results, needs no final copy of the cases: quicker for a large model)\n  osab results <name.results> list | get --case ID [--step max|min|N] --kind K [-o file] | history --case ID [-o file.csv] | make --kind K [--cases all|A,B] | acceptance [-o file] | delete-derived\n  osab mesh <model.osab> [-o analysis.json] [--timing] [--estimate [--threads N] [--memory GB] [--order md|nd|auto] [--histories-at-once N]]\n  osab bench [benchmarks-dir] [--threads N] [--order md|nd|auto]\n  osab import <model.e2k|.$et|.f2k|.$sf> [-o model.osab] [--report r.json] [--names n.json] [--strict] [--crack-setup] [--extra x.json] [--force]\n  osab export <model.osab> --to e2k|f2k|opensees [-o out] [--stories S1,S2] [--strict]";

/// Reads the value of `--memory` (GB, `12` or `12G`): the free memory the solver plans with, in bytes.
fn memory(value: Option<&String>) -> Result<u64, String> {
    let gb = value
        .and_then(|v| v.trim_end_matches(['G', 'g']).parse::<f64>().ok())
        .filter(|v| *v > 0.0)
        .ok_or(USAGE)?;
    Ok((gb * 1024.0 * 1024.0 * 1024.0) as u64)
}

/// Reads the value of `--order` (`md`: minimum degree; `nd`: nested dissection; `auto`, the default:
/// both, the one with less work).
fn order(value: Option<&String>) -> Result<osab_solver::order::Method, String> {
    use osab_solver::order::Method;
    match value.map(String::as_str) {
        Some("md") => Ok(Method::MinimumDegree),
        Some("nd") => Ok(Method::NestedDissection),
        Some("auto") => Ok(Method::Smaller),
        _ => Err(USAGE.to_string()),
    }
}

/// Reads the value of `--threads` (0: one per core), sets it for the whole process and returns the number
/// of threads the solver uses.
fn threads(value: Option<&String>) -> Result<usize, String> {
    let count = value.and_then(|v| v.parse::<usize>().ok()).ok_or(USAGE)?;
    // The process setting too: the mesher's section properties factorize with it.
    osab_solver::parallel::set_threads(count);
    Ok(osab_solver::parallel::thread_count(count))
}

// With the `mem-profile` feature, every allocation is counted, so `osab solve --timing` can tell the most
// memory in use (cli/Cargo.toml).
#[cfg(feature = "mem-profile")]
mod mem;

#[cfg(feature = "mem-profile")]
#[global_allocator]
static COUNTING: mem::Counting = mem::Counting;

/// Reads the command and hands its arguments to its module. Errors are printed on stderr with a failing
/// exit code; `import` and `export` choose their own exit codes.
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(feature = "mem-profile")]
    let _ = osab_solver::timing::MEMORY.set(mem::probe);
    // One thread per core unless --threads says otherwise (the results do not depend on it).
    osab_solver::parallel::set_threads(0);
    let cores = osab_solver::parallel::thread_count(0);
    let mut options = RunOptions::default();
    options.resources.threads = Setting::Value(cores);
    let result = match args.first().map(String::as_str) {
        Some("import") => return convert::convert_import(&args[1..]),
        Some("export") => return convert::convert_export(&args[1..]),
        Some("solve") => {
            interrupt::listen(&mut options).and_then(|()| solve::solve(&args[1..], options))
        }
        Some("mesh") => mesh::mesh(&args[1..], options),
        Some("bench") => bench::run_bench(&args[1..], options),
        Some("results") => results::results(&args[1..]),
        Some("api") => api::run_api(&args[1..]),
        _ => Err(USAGE.to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}
